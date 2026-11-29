//! Физика в 3D на `rapier3d` (9.15): твёрдые тела — коробки, бочки, шары, выпуклые
//! оболочки — и неподвижный мир (пол, стены, стеллажи как сетка треугольников).
//!
//! Как и [`crate::physics`] для 2D, это единственное место, где движок говорит с Rapier:
//! свои типы и номера вместо ручек, единицы — метры и секунды, повороты — кватернионы
//! `[x, y, z, w]`. Rapier собирается из своей копии в `third_party` (решение 0015).
//!
//! Шаг физики ровный, 1/60 секунды ([`STEP`]): [`Physics3D::advance`] копит время кадра
//! и делает столько шагов, сколько набежало (не больше [`MAX_STEPS`] за кадр, чтобы
//! долгий кадр не тянул за собой ещё более долгий). Где тело между шагами, кадр берёт
//! в последнем шаге — плавности хватает при 60 кадрах и больше.

use std::time::Instant;

use rapier3d::prelude::*;

/// Ровный шаг физики, секунды.
pub const STEP: f32 = 1.0 / 60.0;
/// Больше стольких шагов за кадр не делаем: физика отстанет, но кадр не развалится.
pub const MAX_STEPS: u32 = 4;

/// Форма столкновения.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape3D {
    /// Шар радиусом `r` с серединой в начале координат.
    Ball { r: f32 },
    /// Коробка с половинами сторон `half`.
    Cuboid { half: [f32; 3] },
    /// Цилиндр вдоль Y: половина высоты и радиус.
    Cylinder { half_height: f32, r: f32 },
    /// Капсула вдоль Y: половина отрезка (без полусфер) и радиус.
    Capsule { half_height: f32, r: f32 },
    /// Выпуклая оболочка точек.
    Convex(Vec<[f32; 3]>),
    /// Сетка треугольников — только для неподвижного.
    Mesh {
        vertices: Vec<[f32; 3]>,
        triangles: Vec<[u32; 3]>,
    },
    /// Бесконечная плоскость `normal · p = offset` (пол) — только для неподвижного.
    Plane { normal: [f32; 3], offset: f32 },
    /// Несколько простых форм вместе: форма, сдвиг и поворот `[x, y, z, w]` каждой.
    Compound(Vec<(Shape3D, [f32; 3], [f32; 4])>),
}

impl Shape3D {
    fn shared(&self) -> Result<SharedShape, String> {
        let v = |p: [f32; 3]| Vector::new(p[0], p[1], p[2]);
        Ok(match self {
            Self::Ball { r } => SharedShape::ball(r.max(1e-3)),
            Self::Cuboid { half } => {
                SharedShape::cuboid(half[0].max(1e-3), half[1].max(1e-3), half[2].max(1e-3))
            }
            Self::Cylinder { half_height, r } => {
                SharedShape::cylinder(half_height.max(1e-3), r.max(1e-3))
            }
            Self::Capsule { half_height, r } => {
                SharedShape::capsule_y(half_height.max(0.0), r.max(1e-3))
            }
            Self::Convex(points) => {
                let pts: Vec<Vector> = points.iter().map(|p| v(*p)).collect();
                SharedShape::convex_hull(&pts).ok_or_else(|| {
                    "выпуклая оболочка не строится (точки в одной плоскости?)".to_string()
                })?
            }
            Self::Mesh {
                vertices,
                triangles,
            } => {
                let pts: Vec<Vector> = vertices.iter().map(|p| v(*p)).collect();
                SharedShape::trimesh(pts, triangles.clone())
                    .map_err(|e| format!("сетка столкновений: {e}"))?
            }
            Self::Plane { normal, .. } => {
                SharedShape::halfspace(v(*normal).normalize_or(Vector::Y))
            }
            Self::Compound(parts) => {
                let mut out = Vec::with_capacity(parts.len());
                for (shape, at, rot) in parts {
                    if !shape.can_move() {
                        return Err("в составной форме — только простые формы".into());
                    }
                    out.push((Physics3D::pose(*at, *rot), shape.shared()?));
                }
                if out.is_empty() {
                    return Err("составная форма без частей".into());
                }
                SharedShape::compound(out)
            }
        })
    }

    fn collider(&self) -> Result<ColliderBuilder, String> {
        let b = ColliderBuilder::new(self.shared()?);
        Ok(match self {
            // Полупространство проходит через начало координат: сдвигаем на offset.
            Self::Plane { normal, offset } => {
                let n = Vector::new(normal[0], normal[1], normal[2]).normalize_or(Vector::Y);
                b.translation(n * *offset)
            }
            _ => b,
        })
    }

    /// Можно ли телу с такой формой двигаться.
    pub fn can_move(&self) -> bool {
        !matches!(self, Self::Mesh { .. } | Self::Plane { .. })
    }
}

/// Подвижное тело: форма, плотность (кг/м³), трение, упругость.
#[derive(Clone, Debug, PartialEq)]
pub struct Body3D {
    pub shape: Shape3D,
    /// Где форма в теле: сдвиг и поворот `[x, y, z, w]` от места тела.
    pub local: ([f32; 3], [f32; 4]),
    pub density: f32,
    pub friction: f32,
    pub bounce: f32,
}

impl Body3D {
    pub fn new(shape: Shape3D) -> Self {
        Self {
            shape,
            local: ([0.0; 3], [0.0, 0.0, 0.0, 1.0]),
            density: 300.0,
            friction: 0.6,
            bounce: 0.1,
        }
    }
}

/// Номер тела в мире физики.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyId3(RigidBodyHandle);

/// Мир физики 3D.
pub struct Physics3D {
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    soft_bodies: SoftBodySet,
    pipeline: PhysicsPipeline,
    broad: BroadPhaseBvh,
    narrow: NarrowPhase,
    islands: IslandManager,
    ccd: CCDSolver,
    params: IntegrationParameters,
    gravity: Vector,
    /// Подвижные тела по порядку добавления.
    moving: Vec<RigidBodyHandle>,
    /// Время, ещё не отшагнутое (меньше шага).
    left: f32,
    steps: u64,
    step_ms: f64,
}

impl Physics3D {
    /// Мир с тяжестью `gravity`, м/с², вниз по Y.
    pub fn new(gravity: f32) -> Self {
        let params = IntegrationParameters {
            dt: STEP,
            ..IntegrationParameters::default()
        };
        Self {
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            soft_bodies: SoftBodySet::new(),
            pipeline: PhysicsPipeline::new(),
            broad: BroadPhaseBvh::new(),
            narrow: NarrowPhase::new(),
            islands: IslandManager::new(),
            ccd: CCDSolver::new(),
            params,
            gravity: Vector::new(0.0, -gravity, 0.0),
            moving: Vec::new(),
            left: 0.0,
            steps: 0,
            step_ms: 0.0,
        }
    }

    fn pose(at: [f32; 3], rot: [f32; 4]) -> Pose {
        let q = Rotation::from_xyzw(rot[0], rot[1], rot[2], rot[3]).normalize();
        Pose::from_parts(Vector::new(at[0], at[1], at[2]), q)
    }

    /// Неподвижная часть мира (пол, стена, стеллаж) в `at` с поворотом `rot`.
    pub fn add_fixed(
        &mut self,
        shape: &Shape3D,
        at: [f32; 3],
        rot: [f32; 4],
    ) -> Result<(), String> {
        let c = shape.collider()?.friction(0.7).build();
        let h = self
            .bodies
            .insert(RigidBodyBuilder::fixed().pose(Self::pose(at, rot)).build());
        self.colliders.insert_with_parent(c, h, &mut self.bodies);
        Ok(())
    }

    /// Подвижное тело в `at` с поворотом `rot`. Сетка и плоскость двигаться не могут.
    pub fn add_body(&mut self, d: &Body3D, at: [f32; 3], rot: [f32; 4]) -> Result<BodyId3, String> {
        if !d.shape.can_move() {
            return Err("сетка и плоскость бывают только неподвижными".into());
        }
        let c = d
            .shape
            .collider()?
            .position(Self::pose(d.local.0, d.local.1))
            .density(d.density.max(1.0))
            .friction(d.friction.max(0.0))
            .restitution(d.bounce.clamp(0.0, 1.0))
            .build();
        let body = RigidBodyBuilder::dynamic()
            .pose(Self::pose(at, rot))
            .linear_damping(0.05)
            .angular_damping(0.1)
            .build();
        let h = self.bodies.insert(body);
        self.colliders.insert_with_parent(c, h, &mut self.bodies);
        self.moving.push(h);
        Ok(BodyId3(h))
    }

    /// Сколько подвижных тел.
    pub fn len(&self) -> usize {
        self.moving.len()
    }

    pub fn is_empty(&self) -> bool {
        self.moving.is_empty()
    }

    /// Прибавляет время кадра `dt` и делает набежавшие шаги. Возвращает, сколько.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if self.moving.is_empty() {
            return 0;
        }
        self.left = (self.left + dt.max(0.0)).min(STEP * MAX_STEPS as f32);
        let mut n = 0;
        let start = Instant::now();
        while self.left >= STEP && n < MAX_STEPS {
            self.step();
            self.left -= STEP;
            n += 1;
        }
        if n > 0 {
            self.step_ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
        }
        n
    }

    /// Один шаг [`STEP`].
    pub fn step(&mut self) {
        self.pipeline.step(
            self.gravity,
            &self.params,
            &mut self.islands,
            &mut self.broad,
            &mut self.narrow,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.soft_bodies,
            &mut self.ccd,
            &(),
            &(),
        );
        self.steps += 1;
    }

    /// Где тело и как повёрнуто (`[x, y, z, w]`).
    pub fn place(&self, id: BodyId3) -> Option<([f32; 3], [f32; 4])> {
        let b = self.bodies.get(id.0)?;
        let t = b.translation();
        let r = b.rotation();
        Some(([t.x, t.y, t.z], [r.x, r.y, r.z, r.w]))
    }

    /// Скорость тела, м/с.
    pub fn velocity(&self, id: BodyId3) -> Option<[f32; 3]> {
        let v = self.bodies.get(id.0)?.linvel();
        Some([v.x, v.y, v.z])
    }

    /// Спит ли тело (лежит и не двигается — физика его не считает).
    pub fn sleeping(&self, id: BodyId3) -> bool {
        self.bodies.get(id.0).is_none_or(|b| b.is_sleeping())
    }

    /// Сколько подвижных тел не спит.
    pub fn awake(&self) -> usize {
        self.moving
            .iter()
            .filter(|h| self.bodies.get(**h).is_some_and(|b| !b.is_sleeping()))
            .count()
    }

    /// Взрыв в `at`: тела ближе `radius` получают скорость от середины взрыва и немного
    /// вверх, до `speed` м/с в самой середине и ноль на краю, и закрутку.
    pub fn blast(&mut self, at: [f32; 3], radius: f32, speed: f32) -> usize {
        let center = Vector::new(at[0], at[1], at[2]);
        let mut hit = 0;
        for h in &self.moving {
            let Some(b) = self.bodies.get_mut(*h) else {
                continue;
            };
            let d = b.translation() - center;
            let len = d.length();
            if len >= radius {
                continue;
            }
            // Взрыв ещё и подбрасывает: без этого ящик, которого толкнули к бортику
            // полки, просто упирается в него.
            let away = if len > 1e-4 { d / len } else { Vector::Y };
            let dir = (away + Vector::Y * 0.5).normalize_or(Vector::Y);
            let k = (1.0 - len / radius) * speed;
            b.set_linvel(b.linvel() + dir * k, true);
            let spin = Vector::new(dir.z, 0.3, -dir.x) * k * 2.0;
            b.set_angvel(b.angvel() + spin, true);
            hit += 1;
        }
        hit
    }

    /// Сколько шагов сделано с начала.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Сколько миллисекунд занял последний шаг.
    pub fn step_ms(&self) -> f64 {
        self.step_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    fn floor(w: &mut Physics3D) {
        w.add_fixed(
            &Shape3D::Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 0.0,
            },
            [0.0; 3],
            NO_TURN,
        )
        .unwrap();
    }

    #[test]
    fn box_falls_onto_the_floor_and_falls_asleep() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let b = w
            .add_body(
                &Body3D::new(Shape3D::Cuboid { half: [0.2; 3] }),
                [0.0, 2.0, 0.0],
                NO_TURN,
            )
            .unwrap();
        for _ in 0..240 {
            w.advance(STEP);
        }
        let (at, _) = w.place(b).unwrap();
        assert!((at[1] - 0.2).abs() < 0.02, "лежит на полу: {at:?}");
        assert!(w.sleeping(b), "уснул");
        assert_eq!(w.awake(), 0);
    }

    #[test]
    fn mesh_floor_holds_a_ball_and_blast_throws_it() {
        let mut w = Physics3D::new(9.81);
        // Пол сеткой: квадрат 4×4 из двух треугольников.
        w.add_fixed(
            &Shape3D::Mesh {
                vertices: vec![
                    [-2.0, 0.0, -2.0],
                    [2.0, 0.0, -2.0],
                    [2.0, 0.0, 2.0],
                    [-2.0, 0.0, 2.0],
                ],
                triangles: vec![[0, 2, 1], [0, 3, 2]],
            },
            [0.0; 3],
            NO_TURN,
        )
        .unwrap();
        let ball = w
            .add_body(
                &Body3D::new(Shape3D::Ball { r: 0.1 }),
                [0.5, 0.5, 0.0],
                NO_TURN,
            )
            .unwrap();
        for _ in 0..120 {
            w.step();
        }
        let (at, _) = w.place(ball).unwrap();
        assert!((at[1] - 0.1).abs() < 0.02, "{at:?}");
        assert_eq!(w.blast([0.0, 0.0, 0.0], 2.0, 6.0), 1);
        let v = w.velocity(ball).unwrap();
        assert!(v[0] > 1.0 && v[1] > 0.5, "отлетел от взрыва: {v:?}");
    }

    #[test]
    fn mesh_cannot_move_and_long_frames_are_capped() {
        let mut w = Physics3D::new(9.81);
        let mesh = Shape3D::Mesh {
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
        };
        assert!(w.add_body(&Body3D::new(mesh), [0.0; 3], NO_TURN).is_err());
        w.add_body(&Body3D::new(Shape3D::Ball { r: 0.1 }), [0.0; 3], NO_TURN)
            .unwrap();
        // Кадр в секунду — не больше MAX_STEPS шагов.
        assert_eq!(w.advance(1.0), MAX_STEPS);
    }
}
