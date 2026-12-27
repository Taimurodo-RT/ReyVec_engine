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

use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::parry::bounding_volume::{Aabb, BoundingVolume};
use rapier3d::parry::shape::{Capsule, Cuboid};
use rapier3d::prelude::*;

mod debug;
mod section;

pub use section::SectionPiece;

/// Ровный шаг физики, секунды.
pub const STEP: f32 = 1.0 / 60.0;
/// Больше стольких шагов за кадр не делаем: физика отстанет, но кадр не развалится.
pub const MAX_STEPS: u32 = 4;

/// Плотность воды, кг/м³ (10.22).
pub const WATER_DENSITY_3D: f32 = 1000.0;
/// Сетка точек тела для доли в воде, по стороне.
const FLOAT_GRID_3D: usize = 4;
/// Как быстро вода гасит скорость относительно течения (1/с, у целиком погружённого),
/// вверх-вниз сильнее (качка успокаивается), и вращение.
const WATER_DRAG_3D: f32 = 1.5;
const WATER_HEAVE_DRAG_3D: f32 = 4.0;
const WATER_SPIN_DRAG_3D: f32 = 3.0;
/// Человечек плывёт, когда вода выше этой доли роста; держится так, что вода на этой
/// доле; плывёт в столько раз медленнее, чем идёт.
const SWIM_DEPTH: f32 = 0.6;
const SWIM_FLOAT: f32 = 0.72;
const SWIM_SPEED: f32 = 0.6;
/// «Время койота» (Жн.24): столько секунд после края ещё можно прыгнуть.
pub const COYOTE: f32 = 0.12;
/// Прыжок, нажатый за столько секунд до земли, срабатывает при касании (Жн.24).
pub const JUMP_BUFFER: f32 = 0.12;
/// За столько секунд человечек влезает на уступ (Жн.24).
pub const CLIMB_TIME: f32 = 0.45;
/// Скорость по лестнице вверх и вниз, м/с (Жн.24).
pub const LADDER_SPEED: f32 = 2.0;
/// Уступ ниже этого (м над ступнями) — просто ступенька или прыжок, не лазание.
const LEDGE_LOW: f32 = 0.45;
/// Край выше стольких метров над ступнями человечек в воздухе не влезает сразу, а
/// повисает на нём (Жн.24).
pub const HANG_ABOVE: f32 = 1.2;
/// Как быстро человечек идёт вдоль края на руках, м/с.
pub const HANG_SPEED: f32 = 1.0;
/// Скорость рывка человечка, м/с (Жн.24, как рывок героя 2D): за 0,2 с — 2,4 м.
pub const DASH_SPEED: f32 = 12.0;
/// Сколько секунд после рывка новый не начинается.
pub const DASH_COOL: f32 = 0.35;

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
    /// Карта высот (10.16) — только для неподвижного: `points` точек по x и z, высоты
    /// строками по z (`heights[j · points[0] + i]`), серединой в начале координат, размер
    /// `size` (x, z). Ячейка делится диагональю (i, j)–(i+1, j+1), как земля у видеокарты.
    HeightField {
        heights: Vec<f32>,
        points: [usize; 2],
        size: [f32; 2],
        /// Убранные ячейки (10.18, вход в пещеру), строками по z; пусто — все на месте.
        holes: Vec<bool>,
    },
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
            Self::HeightField {
                heights,
                points: [nx, nz],
                size,
                holes,
            } => {
                use rapier3d::parry::shape::{HeightField, HeightFieldCellStatus};
                use rapier3d::parry::utils::Array2;
                let (nx, nz) = (*nx, *nz);
                if nx < 2 || nz < 2 || heights.len() != nx * nz {
                    return Err(format!(
                        "карта высот {nx} × {nz} точек, а высот {}",
                        heights.len()
                    ));
                }
                // Rapier: строки — z, столбцы — x, хранение по столбцам.
                let mut data = vec![0.0; nx * nz];
                for j in 0..nz {
                    for i in 0..nx {
                        data[j + i * nz] = heights[j * nx + i];
                    }
                }
                let mut field = HeightField::new(
                    Array2::new(nz, nx, data),
                    Vector::new(size[0].max(1e-3), 1.0, size[1].max(1e-3)),
                );
                // Диагональ (x, z)–(x+1, z+1): у Rapier это «зигзаг».
                for j in 0..nz - 1 {
                    for i in 0..nx - 1 {
                        let mut status = HeightFieldCellStatus::ZIGZAG_SUBDIVISION;
                        if holes.get(j * (nx - 1) + i).copied().unwrap_or(false) {
                            status |= HeightFieldCellStatus::CELL_REMOVED;
                        }
                        field.set_cell_status(j, i, status);
                    }
                }
                SharedShape::new(field)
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
        !matches!(
            self,
            Self::Mesh { .. } | Self::Plane { .. } | Self::HeightField { .. }
        )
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

/// Человечек (9.17): размеры и сила ходьбы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkerSize {
    /// Рост, м (капсула от ступней до макушки).
    pub height: f32,
    /// Радиус капсулы, м.
    pub radius: f32,
    /// Масса, кг: насколько сильно он толкает тела.
    pub mass: f32,
    /// Скорость прыжка вверх, м/с (1 м/с ≈ 5 см прыжка, 4,4 м/с ≈ 1 м).
    pub jump: f32,
    /// Через ступеньку какой высоты перешагивает, м.
    pub step: f32,
    /// До уступа какой высоты над ступнями дотягивается и влезает на него, м
    /// (Жн.24); 0 — не лазает.
    pub ledge: f32,
    /// Сколько раз прыгает ещё раз в воздухе (Жн.24, умение «прыжок в воздухе» как у
    /// героя 2D); 0 — нет.
    pub air_jumps: u32,
    /// Сколько секунд длится рывок (Жн.24); 0 — нет рывка. В воздухе — один до земли.
    pub dash: f32,
}

impl Default for WalkerSize {
    fn default() -> Self {
        Self {
            height: 1.75,
            radius: 0.3,
            mass: 80.0,
            jump: 4.2,
            step: 0.25,
            ledge: 0.0,
            air_jumps: 0,
            dash: 0.0,
        }
    }
}

/// Номер человечка в мире физики.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WalkerId(usize);

/// Человечек: кинематическое тело-капсула, которое двигает контроллер ходьбы Rapier
/// (`KinematicCharacterController`): скользит вдоль стен, перешагивает ступеньки,
/// держится земли на спуске. Подвижные тела, в которые он упирается, получают толчок
/// по его массе; падающий ящик ложится ему на голову, как на любое неподвижное.
struct Walker {
    body: RigidBodyHandle,
    size: WalkerSize,
    /// Скорость вдоль земли, которую просит игрок, м/с.
    wish: Vector,
    /// Скорость по вертикали (прыжок и падение), м/с.
    fall: f32,
    /// Прыгнуть в ближайший шаг, если стоит на земле.
    jump: bool,
    grounded: bool,
    /// Лента под ногами везёт со скоростью (9.18), м/с; на шаг.
    carried: Vector,
    /// Вода у ног (10.22): насколько поверхность выше ступней, м, и течение; на шаг.
    water: Option<(f32, Vector)>,
    /// Сколько секунд он в воздухе (для «времени койота», Жн.24).
    air: f32,
    /// Сколько ещё секунд ждёт нажатый прыжок (Жн.24).
    buffered: f32,
    /// Влезает на уступ (Жн.24): откуда, куда (середина капсулы) и сколько уже секунд.
    climb: Option<(Vector, Vector, f32)>,
    /// Стоит у лестницы (Жн.24); на шаг.
    ladder: bool,
    /// Сколько прыжков в воздухе ещё осталось до земли.
    air_left: u32,
    /// Висит на краю (Жн.24): куда стена (вдоль земли, единичный) и высота края.
    hang: Option<(Vector, f32)>,
    /// Рывок (Жн.24): скорость вдоль земли и сколько секунд ещё.
    dash: Option<(Vector, f32)>,
    /// Сколько секунд до нового рывка; рывок в воздухе уже был.
    dash_cool: f32,
    air_dashed: bool,
}

impl Walker {
    fn shape(size: &WalkerSize) -> Capsule {
        let half = (size.height * 0.5 - size.radius).max(0.0);
        Capsule::new_y(half, size.radius)
    }
}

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
    walkers: Vec<Option<Walker>>,
    /// Ленты (9.18): тело и скорость, с которой оно везёт лежащее на нём.
    belts: Vec<(RigidBodyHandle, Vector)>,
    /// Тел логики (двери, кнопки): с ними мир шагает, даже без подвижных тел.
    kinematic: usize,
    /// Куски земли (10.16): номер куска → неподвижное тело с его картой высот.
    ground: std::collections::HashMap<usize, RigidBodyHandle>,
    /// Меняется с неподвижным миром: сечение листом режется заново (С.3).
    still_version: u64,
    /// Какую версию неподвижного мира уже видело дерево поиска (лучи): в мире, где
    /// ничто не движется, шагов нет, и дерево обновляет один шаг после правки.
    tree_version: u64,
    /// Пластины героев листа (С.3в): их сечение листу не нужно — это сам герой.
    plates: Vec<RigidBodyHandle>,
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
            walkers: Vec::new(),
            belts: Vec::new(),
            kinematic: 0,
            ground: std::collections::HashMap::new(),
            still_version: 0,
            tree_version: u64::MAX,
            plates: Vec::new(),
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
    ) -> Result<BodyId3, String> {
        let c = shape.collider()?.friction(0.7).build();
        let h = self
            .bodies
            .insert(RigidBodyBuilder::fixed().pose(Self::pose(at, rot)).build());
        self.colliders.insert_with_parent(c, h, &mut self.bodies);
        self.still_version += 1;
        Ok(BodyId3(h))
    }

    /// Убрать неподвижную часть насовсем (Кб.8: сетка блоков перестроилась). Подвижные
    /// тела будятся — вдруг они на ней лежали.
    pub fn remove_fixed(&mut self, id: BodyId3) {
        if self
            .bodies
            .remove(
                id.0,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.soft_bodies,
                true,
            )
            .is_none()
        {
            return;
        }
        self.still_version += 1;
        for &h in &self.moving {
            if let Some(b) = self.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }

    /// Убрать тело или неподвижную часть из мира (`on` — нет) или вернуть (С.6:
    /// `scene.hide` и `scene.show` скриптов). Убранное ни с чем не сталкивается, луч и
    /// сечение листом его не видят; подвижные тела будятся — вдруг они на нём лежали.
    pub fn set_enabled(&mut self, id: BodyId3, on: bool) {
        let Some(b) = self.bodies.get_mut(id.0) else {
            return;
        };
        if b.is_enabled() == on {
            return;
        }
        b.set_enabled(on);
        self.still_version += 1;
        for &h in &self.moving {
            if let Some(b) = self.bodies.get_mut(h) {
                b.wake_up(true);
            }
        }
    }

    /// Кусок земли номер `key` (10.16): форма `shape` (обычно [`Shape3D::HeightField`])
    /// серединой в `at`. Кусок с этим номером уже есть — заменяется (правка земли
    /// перестраивает только свои куски); `None` — убирается. Спящие тела рядом будятся,
    /// чтобы упасть в новую яму.
    pub fn set_ground(
        &mut self,
        key: usize,
        shape: Option<&Shape3D>,
        at: [f32; 3],
    ) -> Result<(), String> {
        self.set_ground_parts(key, shape.map(std::slice::from_ref).unwrap_or(&[]), at)
    }

    /// Кусок земли из нескольких форм на одном неподвижном теле (10.18: карта высот с
    /// убранными ячейками и сетка стенок пещеры). Пустой список — кусок убирается.
    pub fn set_ground_parts(
        &mut self,
        key: usize,
        shapes: &[Shape3D],
        at: [f32; 3],
    ) -> Result<(), String> {
        self.still_version += 1;
        if let Some(old) = self.ground.remove(&key) {
            self.bodies.remove(
                old,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.soft_bodies,
                true,
            );
            for &h in &self.moving {
                if let Some(b) = self.bodies.get_mut(h) {
                    b.wake_up(true);
                }
            }
        }
        if shapes.is_empty() {
            return Ok(());
        }
        let colliders = shapes
            .iter()
            .map(|s| Ok(s.collider()?.friction(0.8).build()))
            .collect::<Result<Vec<_>, String>>()?;
        let h = self.bodies.insert(
            RigidBodyBuilder::fixed()
                .pose(Self::pose(at, [0.0, 0.0, 0.0, 1.0]))
                .build(),
        );
        for c in colliders {
            self.colliders.insert_with_parent(c, h, &mut self.bodies);
        }
        self.ground.insert(key, h);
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

    /// Тело детали логики (9.17б). `moves` — дверь: её двигает не физика, а логика
    /// ([`Self::move_kinematic`]), подвижные тела о неё бьются. Без `moves` — кнопка или
    /// плита: неподвижная, но со своим номером (на что нажали, что на ней лежит).
    /// Неподвижное не кинематическое нарочно: контроллер ходьбы Rapier везёт человечка
    /// вместе с кинематической опорой, и со стоящей опоры он бы не сошёл.
    pub fn add_part(
        &mut self,
        shape: &Shape3D,
        local: ([f32; 3], [f32; 4]),
        at: [f32; 3],
        rot: [f32; 4],
        moves: bool,
    ) -> Result<BodyId3, String> {
        if !shape.can_move() {
            return Err("сетка и плоскость бывают только неподвижными".into());
        }
        let c = shape
            .collider()?
            .position(Self::pose(local.0, local.1))
            .friction(0.7)
            .build();
        let b = if moves {
            self.kinematic += 1;
            RigidBodyBuilder::kinematic_position_based()
        } else {
            self.still_version += 1;
            RigidBodyBuilder::fixed()
        };
        let h = self.bodies.insert(b.pose(Self::pose(at, rot)).build());
        self.colliders.insert_with_parent(c, h, &mut self.bodies);
        Ok(BodyId3(h))
    }

    /// Куда встанет тело логики к концу следующего шага.
    pub fn move_kinematic(&mut self, id: BodyId3, at: [f32; 3]) {
        if let Some(b) = self.bodies.get_mut(id.0) {
            b.set_next_kinematic_translation(Vector::new(at[0], at[1], at[2]));
        }
    }

    /// Первое тело на луче из `from` по `dir` не дальше `max` метров (человечки не в
    /// счёт): номер и расстояние. Неподвижное мира без номера тоже заслоняет — `None`.
    pub fn cast_ray(&self, from: [f32; 3], dir: [f32; 3], max: f32) -> Option<(BodyId3, f32)> {
        let mut filter = QueryFilter::default().exclude_sensors();
        let walkers: Vec<RigidBodyHandle> = self.walkers.iter().flatten().map(|w| w.body).collect();
        let skip =
            |_: ColliderHandle, c: &Collider| c.parent().is_none_or(|p| !walkers.contains(&p));
        filter = filter.predicate(&skip);
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        let d = Vector::new(dir[0], dir[1], dir[2]).normalize_or(Vector::Z);
        let ray = Ray::new(Vector::new(from[0], from[1], from[2]), d);
        let (collider, toi) = queries.cast_ray(&ray, max, true)?;
        let parent = self.colliders.get(collider)?.parent()?;
        Some((BodyId3(parent), toi))
    }

    /// Луч для скриптов (С.6б): первое твёрдое на луче из `from` по `dir` не дальше `max`
    /// метров (человечки не в счёт). Отвечает и про неподвижное без номера (земля):
    /// тело (если есть), расстояние и нормаль поверхности.
    pub fn ray_hit(
        &self,
        from: [f32; 3],
        dir: [f32; 3],
        max: f32,
    ) -> Option<(Option<BodyId3>, f32, [f32; 3])> {
        let mut filter = QueryFilter::default().exclude_sensors();
        let walkers: Vec<RigidBodyHandle> = self.walkers.iter().flatten().map(|w| w.body).collect();
        let skip =
            |_: ColliderHandle, c: &Collider| c.parent().is_none_or(|p| !walkers.contains(&p));
        filter = filter.predicate(&skip);
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        let d = Vector::new(dir[0], dir[1], dir[2]).normalize_or(Vector::Z);
        let ray = Ray::new(Vector::new(from[0], from[1], from[2]), d);
        let (collider, hit) = queries.cast_ray_and_get_normal(&ray, max, true)?;
        let body = self.colliders.get(collider)?.parent().map(BodyId3);
        let n = hit.normal;
        Some((body, hit.time_of_impact, [n.x, n.y, n.z]))
    }

    /// Все полы под точкой (Жн.26, этажи): луч вниз проходит сквозь тела и отдаёт
    /// высоты верхних граней (нормаль смотрит вверх), сверху вниз, не больше `limit`.
    pub fn floors_below(&self, from: [f32; 3], max: f32, limit: usize) -> Vec<f32> {
        let filter = QueryFilter::default().exclude_sensors();
        let walkers: Vec<RigidBodyHandle> = self.walkers.iter().flatten().map(|w| w.body).collect();
        let skip =
            |_: ColliderHandle, c: &Collider| c.parent().is_none_or(|p| !walkers.contains(&p));
        let filter = filter.predicate(&skip);
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        let mut out = Vec::new();
        let mut y = from[1];
        let bottom = from[1] - max;
        // Каждый проход — новая грань: вход в тело сверху или выход снизу.
        for _ in 0..limit * 4 {
            let ray = Ray::new(Vector::new(from[0], y, from[2]), Vector::NEG_Y);
            let Some((_, hit)) = queries.cast_ray_and_get_normal(&ray, y - bottom, false) else {
                break;
            };
            let at = y - hit.time_of_impact;
            if hit.normal.y > 0.7 {
                out.push(at);
                if out.len() >= limit {
                    break;
                }
            }
            y = at - 1e-3;
        }
        out
    }

    /// Стоит ли что-то подвижное (тело или человечек) на теле `id` (9.17б: нажимная
    /// плита): ищет в тонком слое над верхом его коробки.
    pub fn anything_on(&self, id: BodyId3) -> bool {
        !self.on_top(id.0).is_empty()
    }

    /// Подвижные тела и человечки в слое 12 см над верхом коробки тела `h`.
    fn on_top(&self, h: RigidBodyHandle) -> Vec<RigidBodyHandle> {
        let Some(body) = self.bodies.get(h) else {
            return Vec::new();
        };
        let mut aabb: Option<Aabb> = None;
        for &c in body.colliders() {
            if let Some(c) = self.colliders.get(c) {
                let b = c.compute_aabb();
                aabb = Some(aabb.map_or(b, |a| a.merged(&b)));
            }
        }
        let Some(aabb) = aabb else {
            return Vec::new();
        };
        let half = Vector::new(
            ((aabb.maxs.x - aabb.mins.x) * 0.5 - 0.02).max(0.01),
            0.06,
            ((aabb.maxs.z - aabb.mins.z) * 0.5 - 0.02).max(0.01),
        );
        let center = Vector::new(
            (aabb.mins.x + aabb.maxs.x) * 0.5,
            aabb.maxs.y + 0.06,
            (aabb.mins.z + aabb.maxs.z) * 0.5,
        );
        let slab = Cuboid::new(half);
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .exclude_rigid_body(h),
        );
        let mut out: Vec<RigidBodyHandle> = queries
            .intersect_shape(Pose::from_translation(center), &slab)
            .filter_map(|(_, c)| c.parent())
            .filter(|p| {
                self.bodies.get(*p).is_some_and(|b| b.is_dynamic())
                    || self.walkers.iter().flatten().any(|w| w.body == *p)
            })
            .collect();
        out.sort_unstable_by_key(|h| h.into_raw_parts());
        out.dedup();
        out
    }

    /// Поставить тело логики сразу с поворотом (9.18: мотор крутит).
    pub fn move_kinematic_turned(&mut self, id: BodyId3, at: [f32; 3], rot: [f32; 4]) {
        if let Some(b) = self.bodies.get_mut(id.0) {
            b.set_next_kinematic_position(Self::pose(at, rot));
        }
    }

    /// Пластина героя листа (С.3в): кинематическая коробка с половинами сторон `half`.
    /// Тела объёма о неё бьются и на ней лежат, как на герое; в сечение листа она не идёт
    /// (на листе герой — это сам герой).
    pub fn add_plate(&mut self, half: [f32; 3], at: [f32; 3], rot: [f32; 4]) -> BodyId3 {
        let c = ColliderBuilder::cuboid(half[0].max(1e-3), half[1].max(1e-3), half[2].max(1e-3))
            .friction(0.7)
            .build();
        let h = self.bodies.insert(
            RigidBodyBuilder::kinematic_position_based()
                .pose(Self::pose(at, rot))
                .build(),
        );
        self.colliders.insert_with_parent(c, h, &mut self.bodies);
        self.kinematic += 1;
        self.plates.push(h);
        BodyId3(h)
    }

    /// Переставить тело логики сразу, без пути: тела, мимо которых оно «пролетело», не
    /// получают удара (герой листа появился на новом месте).
    pub fn teleport_kinematic(&mut self, id: BodyId3, at: [f32; 3], rot: [f32; 4]) {
        if let Some(b) = self.bodies.get_mut(id.0) {
            let pose = Self::pose(at, rot);
            b.set_position(pose, true);
            b.set_next_kinematic_position(pose);
        }
    }

    /// Толчок героя листа (С.3в): тело разгоняется вдоль `dir` (единичный) к скорости
    /// `speed` (м/с) тем медленнее, чем тяжелее толкающего (`pusher`, кг), — как тела 2D
    /// под героем (`Physics::push`). `accel` — разгон при равных массах, м/с².
    pub fn push_along(
        &mut self,
        id: BodyId3,
        dir: [f32; 3],
        speed: f32,
        pusher: f32,
        accel: f32,
        dt: f32,
    ) {
        let Some(b) = self.bodies.get_mut(id.0) else {
            return;
        };
        if !b.is_dynamic() {
            return;
        }
        let dir = Vector::new(dir[0], dir[1], dir[2]);
        let mass = b.mass().max(1e-6);
        let share = pusher / (pusher + mass);
        let target = (speed * (share.clamp(0.05, 0.95) * 1.6)).clamp(-speed.abs(), speed.abs());
        let vel = b.linvel();
        let cur = vel.dot(dir);
        let towards = (target > 0.0 && cur < target) || (target < 0.0 && cur > target);
        if !towards {
            return;
        }
        let a = accel * share * 2.0;
        let dv = (target - cur).clamp(-a * dt, a * dt);
        b.set_linvel(vel + dir * dv, true);
    }

    /// Лента (9.18): всё подвижное, что лежит на теле `id`, едет со скоростью `velocity`
    /// (м/с, вдоль земли). Ноль — лента стоит.
    pub fn set_belt(&mut self, id: BodyId3, velocity: [f32; 3]) {
        let v = Vector::new(velocity[0], 0.0, velocity[2]);
        match self.belts.iter_mut().find(|(h, _)| *h == id.0) {
            Some(b) => b.1 = v,
            None => self.belts.push((id.0, v)),
        }
    }

    /// Шарнир (9.18): подвижное тело `id` висит на оси `axis` через точку мира `point`
    /// (калитка, маятник, заслонка).
    pub fn add_hinge(
        &mut self,
        id: BodyId3,
        point: [f32; 3],
        axis: [f32; 3],
    ) -> Result<(), String> {
        let body = self.bodies.get(id.0).ok_or("нет такого тела")?;
        let p = Vector::new(point[0], point[1], point[2]);
        let local = body.position().inverse_transform_point(p);
        let axis_world = Vector::new(axis[0], axis[1], axis[2]).normalize_or(Vector::Y);
        let local_axis = body.rotation().inverse() * axis_world;
        // Ось у шарнира одна на оба тела: опору ставим с тем же поворотом, что у тела.
        let anchor = self.bodies.insert(
            RigidBodyBuilder::fixed()
                .pose(Pose::from_parts(p, *body.rotation()))
                .build(),
        );
        let joint = RevoluteJointBuilder::new(local_axis)
            .local_anchor1(Vector::ZERO)
            .local_anchor2(local);
        self.impulse_joints.insert(anchor, id.0, joint, true);
        Ok(())
    }

    /// Ленты везут то, что на них лежит: скорость вдоль земли тянется к скорости ленты.
    fn belts_step(&mut self) {
        for k in 0..self.belts.len() {
            let (h, v) = self.belts[k];
            if v == Vector::ZERO {
                continue;
            }
            for top in self.on_top(h) {
                if let Some(w) = self.walkers.iter_mut().flatten().find(|w| w.body == top) {
                    w.carried += v;
                    continue;
                }
                // Скорость вдоль ленты ставится ровно: трение о неподвижное тело ленты
                // иначе тормозило бы груз (с половиной разницы за шаг — на 20 % медленнее).
                if let Some(b) = self.bodies.get_mut(top) {
                    let now = b.linvel();
                    b.set_linvel(Vector::new(v.x, now.y, v.z), true);
                }
            }
        }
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
        if self.moving.is_empty() && self.kinematic == 0 && self.walkers.iter().all(Option::is_none)
        {
            if self.tree_version != self.still_version {
                self.step();
            }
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
        self.belts_step();
        for k in 0..self.walkers.len() {
            self.walk_step(k);
        }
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
        self.tree_version = self.still_version;
    }

    /// Вода на время `dt` (10.22, как `Physics::float` в 2D): `water(точка)` — где
    /// поверхность над точкой и течение, если точка в воде. Тело проверяется в точках
    /// сетки 4 × 4 × 4 по своей форме: доля точек под водой — доля объёма в воде (точка
    /// отвечает за слой своей высоты, поэтому доля меняется плавно). Выталкивающая сила
    /// `WATER_DENSITY_3D · объём в воде · тяжесть` — толчком в середине погружённых
    /// точек (тяжёлая часть уходит вниз), скорость тянется к течению, вращение гаснет.
    /// Плотность тел в кг/м³: дерево (400–700) плавает, камень и металл тонут. Звать
    /// перед [`Self::advance`]. Возвращает, сколько тел в воде.
    pub fn float(&mut self, water: &dyn Fn([f32; 3]) -> Option<(f32, [f32; 3])>, dt: f32) -> usize {
        let g = -self.gravity.y;
        let mut wet = 0;
        for &h in &self.moving {
            let Some(b) = self.bodies.get(h) else {
                continue;
            };
            if !b.is_dynamic() {
                continue;
            }
            let (mut inside, mut under, mut volume) = (0usize, 0.0f32, 0.0f32);
            let (mut center, mut flow) = (Vector::ZERO, Vector::ZERO);
            for &c in b.colliders() {
                let Some(col) = self.colliders.get(c) else {
                    continue;
                };
                if col.is_sensor() {
                    continue;
                }
                volume += col.mass() / col.density().max(1e-6);
                let a = col.shape().compute_local_aabb();
                let size = a.maxs - a.mins;
                // Слой точки по высоте: от меньшей стороны, чтобы повёрнутое тело не
                // считало воду ступеньками.
                let hy = size.min_element() * 0.5 / FLOAT_GRID_3D as f32;
                let t = |k: usize| (k as f32 + 0.5) / FLOAT_GRID_3D as f32;
                for iz in 0..FLOAT_GRID_3D {
                    for iy in 0..FLOAT_GRID_3D {
                        for ix in 0..FLOAT_GRID_3D {
                            let local = a.mins + size * Vector::new(t(ix), t(iy), t(iz));
                            if !col.shape().contains_local_point(local) {
                                continue;
                            }
                            let q = col.position().transform_point(local);
                            inside += 1;
                            let low = q - Vector::new(0.0, hy, 0.0);
                            if let Some((surface, f)) = water([low.x, low.y, low.z]) {
                                let k = ((surface - low.y) / (2.0 * hy).max(1e-6)).clamp(0.0, 1.0);
                                under += k;
                                center += q * k;
                                flow += Vector::new(f[0], f[1], f[2]) * k;
                            }
                        }
                    }
                }
            }
            if under <= 1e-4 || inside == 0 {
                continue;
            }
            wet += 1;
            let part = under / inside as f32;
            center /= under;
            flow /= under;
            let Some(b) = self.bodies.get_mut(h) else {
                continue;
            };
            let lift = WATER_DENSITY_3D * volume * part * g * b.gravity_scale();
            // Уснувший на воде спит дальше, если вода его не поднимет и не несёт.
            if b.is_sleeping()
                && lift <= 1.05 * b.mass() * g * b.gravity_scale()
                && flow.length() < 0.05
            {
                continue;
            }
            b.apply_impulse_at_point(Vector::new(0.0, lift * dt, 0.0), center, true);
            let rel = flow - b.linvel();
            let kx = (WATER_DRAG_3D * part * dt).min(1.0);
            let ky = (WATER_HEAVE_DRAG_3D * part * dt).min(1.0);
            let vel = b.linvel() + Vector::new(rel.x * kx, rel.y * ky, rel.z * kx);
            b.set_linvel(vel, true);
            let w = b.angvel() * (1.0 - (WATER_SPIN_DRAG_3D * part * dt).min(1.0));
            b.set_angvel(w, true);
        }
        wet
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

    /// Вращение тела, рад/с (для сохранения, С.2г).
    pub fn spin(&self, id: BodyId3) -> Option<[f32; 3]> {
        let w = self.bodies.get(id.0)?.angvel();
        Some([w.x, w.y, w.z])
    }

    /// Поставить подвижное тело на место с поворотом `rot` (`[x, y, z, w]`), скоростью
    /// `vel` и вращением `spin` и разбудить (загрузка сохранения, С.2г).
    pub fn set_body(
        &mut self,
        id: BodyId3,
        at: [f32; 3],
        rot: [f32; 4],
        vel: [f32; 3],
        spin: [f32; 3],
    ) {
        if let Some(b) = self.bodies.get_mut(id.0)
            && b.is_dynamic()
        {
            b.set_position(Self::pose(at, rot), true);
            b.set_linvel(Vector::new(vel[0], vel[1], vel[2]), true);
            b.set_angvel(Vector::new(spin[0], spin[1], spin[2]), true);
        }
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

    /// Толкнуть тело (10.4, `scene.push` скрипта): прибавить скорость `dv` м/с и разбудить.
    pub fn push(&mut self, id: BodyId3, dv: [f32; 3]) {
        if let Some(b) = self.bodies.get_mut(id.0)
            && b.is_dynamic()
        {
            b.set_linvel(b.linvel() + Vector::new(dv[0], dv[1], dv[2]), true);
        }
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

    /// Человечек ступнями в `feet`.
    pub fn add_walker(&mut self, feet: [f32; 3], size: WalkerSize) -> WalkerId {
        let center = Vector::new(feet[0], feet[1] + size.height * 0.5, feet[2]);
        let body = self.bodies.insert(
            RigidBodyBuilder::kinematic_position_based()
                .translation(center)
                .build(),
        );
        let c = ColliderBuilder::new(SharedShape::new(Walker::shape(&size)))
            .friction(0.0)
            .build();
        self.colliders.insert_with_parent(c, body, &mut self.bodies);
        self.walkers.push(Some(Walker {
            body,
            size,
            wish: Vector::ZERO,
            fall: 0.0,
            jump: false,
            grounded: false,
            carried: Vector::ZERO,
            water: None,
            air: 0.0,
            buffered: 0.0,
            climb: None,
            ladder: false,
            air_left: 0,
            hang: None,
            dash: None,
            dash_cool: 0.0,
            air_dashed: false,
        }));
        WalkerId(self.walkers.len() - 1)
    }

    /// Убрать человечка из мира.
    pub fn remove_walker(&mut self, id: WalkerId) {
        if let Some(w) = self.walkers.get_mut(id.0).and_then(Option::take) {
            self.bodies.remove(
                w.body,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulse_joints,
                &mut self.multibody_joints,
                &mut self.soft_bodies,
                true,
            );
        }
    }

    /// Куда человечек хочет идти: скорость вдоль земли `wish` (м/с, Y не важен) и
    /// прыжок. Держится, пока не скажут другое; прыжок — один раз, когда стоит.
    /// Вода у человечка (10.22): поверхность на `depth` м выше ступней и течение `flow`
    /// (`None` — сухо). Глубже 0,6 роста он плывёт: держит голову над водой, тонет и
    /// всплывает плавно, идёт медленнее, течение его несёт. Звать каждый шаг логики.
    pub fn set_walker_water(&mut self, id: WalkerId, water: Option<(f32, [f32; 3])>) {
        if let Some(Some(w)) = self.walkers.get_mut(id.0) {
            w.water = water.map(|(d, f)| (d, Vector::new(f[0], f[1], f[2])));
        }
    }

    /// Плывёт ли человечек (вода выше 0,6 роста).
    pub fn walker_swimming(&self, id: WalkerId) -> bool {
        self.walkers
            .get(id.0)
            .and_then(Option::as_ref)
            .is_some_and(|w| w.water.is_some_and(|(d, _)| d > SWIM_DEPTH * w.size.height))
    }

    pub fn walk(&mut self, id: WalkerId, wish: [f32; 3], jump: bool) {
        if let Some(Some(w)) = self.walkers.get_mut(id.0) {
            w.wish = Vector::new(wish[0], 0.0, wish[2]);
            w.jump |= jump;
            if jump {
                w.buffered = JUMP_BUFFER;
            }
        }
    }

    /// Умения человечка на ходу (Жн.24): высота уступа, на который влезает (0 — не
    /// лазает), и прыжки в воздухе. Так открываются умения героя по ходу игры.
    pub fn set_walker_abilities(&mut self, id: WalkerId, ledge: f32, air_jumps: u32) {
        if let Some(Some(w)) = self.walkers.get_mut(id.0) {
            w.size.ledge = ledge;
            w.size.air_jumps = air_jumps;
            w.air_left = w.air_left.min(air_jumps);
        }
    }

    /// Длина рывка человечка в секундах (Жн.24); 0 — рывка нет (умение закрыто).
    pub fn set_walker_dash(&mut self, id: WalkerId, time: f32) {
        if let Some(Some(w)) = self.walkers.get_mut(id.0) {
            w.size.dash = time.max(0.0);
        }
    }

    /// Рывок человечка (Жн.24) по `dir` вдоль земли: `DASH_SPEED` м/с на `dash` секунд,
    /// без падения. Нет умения, рывок только что был, уже был в воздухе, висит, лезет
    /// или плывёт — `false`.
    pub fn dash_walker(&mut self, id: WalkerId, dir: [f32; 3]) -> bool {
        let Some(Some(w)) = self.walkers.get_mut(id.0) else {
            return false;
        };
        let flat = Vector::new(dir[0], 0.0, dir[2]);
        let swim = w.water.is_some_and(|(d, _)| d > SWIM_DEPTH * w.size.height);
        if w.size.dash <= 0.0
            || w.dash_cool > 0.0
            || w.dash.is_some()
            || (!w.grounded && w.air_dashed)
            || w.climb.is_some()
            || w.hang.is_some()
            || swim
            || flat.length() < 1e-3
        {
            return false;
        }
        w.dash = Some((flat.normalize() * DASH_SPEED, w.size.dash));
        w.air_dashed |= !w.grounded;
        true
    }

    /// Рвётся ли человечек сейчас (Жн.24).
    pub fn walker_dashing(&self, id: WalkerId) -> bool {
        self.walkers
            .get(id.0)
            .and_then(Option::as_ref)
            .is_some_and(|w| w.dash.is_some())
    }

    /// Человечек у лестницы (Жн.24): пока `true`, идти вперёд — лезть вверх, без
    /// падения; прыжок отпускает лестницу. Звать каждый шаг логики.
    pub fn set_walker_ladder(&mut self, id: WalkerId, on: bool) {
        if let Some(Some(w)) = self.walkers.get_mut(id.0) {
            w.ladder = on;
        }
    }

    /// Влезает ли человечек на уступ или висит на краю сейчас (Жн.24).
    pub fn walker_climbing(&self, id: WalkerId) -> bool {
        self.walkers
            .get(id.0)
            .and_then(Option::as_ref)
            .is_some_and(|w| w.climb.is_some() || w.hang.is_some())
    }

    /// Висит ли человечек на краю (Жн.24).
    pub fn walker_hanging(&self, id: WalkerId) -> bool {
        self.walkers
            .get(id.0)
            .and_then(Option::as_ref)
            .is_some_and(|w| w.hang.is_some())
    }

    /// Где ступни человечка и стоит ли он на земле.
    pub fn walker_feet(&self, id: WalkerId) -> Option<([f32; 3], bool)> {
        let w = self.walkers.get(id.0)?.as_ref()?;
        let t = self.bodies.get(w.body)?.translation();
        Some(([t.x, t.y - w.size.height * 0.5, t.z], w.grounded))
    }

    /// Шаг человечка `k` до шага мира: контроллер ходьбы двигает капсулу по миру и
    /// толкает подвижные тела, в которые она упёрлась.
    fn walk_step(&mut self, k: usize) {
        let Some(w) = self.walkers[k].as_mut() else {
            return;
        };
        let Some(body) = self.bodies.get(w.body) else {
            return;
        };
        let pos = *body.position();
        let shape = Walker::shape(&w.size);
        // Влезает на уступ (Жн.24): сначала вверх, потом вперёд; контроллер не нужен.
        if let Some((from, to, t)) = w.climb {
            let t = t + STEP;
            let k = (t / CLIMB_TIME).min(1.0);
            let up = (k / 0.6).min(1.0);
            let fwd = ((k - 0.4) / 0.6).clamp(0.0, 1.0);
            let at = Vector::new(
                from.x + (to.x - from.x) * fwd,
                from.y + (to.y - from.y) * up,
                from.z + (to.z - from.z) * fwd,
            );
            w.climb = (k < 1.0).then_some((from, to, t));
            w.fall = 0.0;
            w.jump = false;
            w.buffered = 0.0;
            w.grounded = k >= 1.0;
            w.air = 0.0;
            let body = w.body;
            if let Some(b) = self.bodies.get_mut(body) {
                b.set_next_kinematic_translation(at);
            }
            return;
        }
        if w.hang.is_some() {
            self.hang_step(k, pos.translation);
            return;
        }
        let mut wish = w.wish;
        let swim = w.water.filter(|&(d, _)| d > SWIM_DEPTH * w.size.height);
        if let Some((depth, flow)) = swim {
            // Плывёт: вертикальная скорость тянется к месту, где голова над водой; прыжок —
            // толчок вверх, чтобы выбраться на берег.
            let target = ((depth - SWIM_FLOAT * w.size.height) * 2.0).clamp(-2.0, 2.0);
            w.fall += (target - w.fall) * (6.0 * STEP).min(1.0);
            if w.jump {
                w.fall = w.fall.max(0.7 * w.size.jump);
            }
            wish = wish * SWIM_SPEED + flow;
        } else if w.ladder {
            // У лестницы (Жн.24): вперёд — вверх, назад — вниз, стоит — висит; прыжок
            // отпускает её.
            if w.jump {
                w.fall = w.size.jump * 0.7;
                w.ladder = false;
            } else {
                w.fall = if wish.length() > 0.1 {
                    LADDER_SPEED
                } else {
                    0.0
                };
            }
            w.buffered = 0.0;
        } else {
            // «Время койота» и запомненный прыжок (Жн.24): прыжок срабатывает и чуть
            // после края, и если нажат чуть раньше касания.
            if w.grounded {
                w.air_left = w.size.air_jumps;
                w.air_dashed = false;
            }
            if w.buffered > 0.0 && (w.grounded || w.air < COYOTE) && w.fall <= 0.0 {
                w.fall = w.size.jump;
                w.grounded = false;
                w.buffered = 0.0;
                w.air = COYOTE;
            } else if w.jump && !w.grounded && w.air >= COYOTE && w.air_left > 0 {
                // Прыжок в воздухе (Жн.24): новое нажатие, не запомненное.
                w.air_left -= 1;
                w.fall = w.size.jump;
                w.buffered = 0.0;
            }
            w.fall = (w.fall + self.gravity.y * STEP).max(-50.0);
            // Рывок (Жн.24): скорость рывка вместо ходьбы, по вертикали не падает.
            if let Some((speed, left)) = w.dash {
                wish = speed;
                w.fall = 0.0;
                let left = left - STEP;
                w.dash = (left > 0.0).then_some((speed, left));
                if w.dash.is_none() {
                    w.dash_cool = DASH_COOL;
                }
            }
        }
        w.dash_cool = (w.dash_cool - STEP).max(0.0);
        w.jump = false;
        w.buffered = (w.buffered - STEP).max(0.0);
        let desired = (wish + w.carried) * STEP + Vector::Y * (w.fall * STEP);
        w.carried = Vector::ZERO;
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.01),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(w.size.step),
                min_width: CharacterLength::Absolute(w.size.radius * 0.5),
                include_dynamic_bodies: false,
            }),
            max_slope_climb_angle: 45f32.to_radians(),
            min_slope_slide_angle: 50f32.to_radians(),
            snap_to_ground: Some(CharacterLength::Absolute(0.1)),
            ..KinematicCharacterController::default()
        };
        let filter = QueryFilter::default()
            .exclude_rigid_body(w.body)
            .exclude_sensors();
        let mut hits = Vec::new();
        let moved = {
            let queries = self.broad.as_query_pipeline(
                self.narrow.query_dispatcher(),
                &self.bodies,
                &self.colliders,
                filter,
            );
            if desired.length_squared() < 1e-12 {
                // Висит на лестнице (Жн.24): с нулевым сдвигом контроллер Rapier
                // поднимает капсулу ступенькой в пустоте, поэтому не зовём его.
                rapier3d::control::EffectiveCharacterMovement {
                    translation: Vector::ZERO,
                    grounded: w.grounded,
                    is_sliding_down_slope: false,
                }
            } else {
                controller.move_shape(STEP, &queries, &shape, &pos, desired, |c| hits.push(c))
            }
        };
        w.grounded = moved.grounded;
        w.air = if moved.grounded { 0.0 } else { w.air + STEP };
        // Стоит — падение кончилось; упёрся головой — прыжок тоже.
        if (moved.grounded && w.fall < 0.0)
            || (w.fall > 0.0 && moved.translation.y < desired.y * 0.5)
        {
            w.fall = 0.0;
        }
        let body = w.body;
        let mass = w.size.mass;
        if let Some(b) = self.bodies.get_mut(body) {
            b.set_next_kinematic_translation(pos.translation + moved.translation);
        }
        {
            let mut queries = self.broad.as_query_pipeline_mut(
                self.narrow.query_dispatcher(),
                &mut self.bodies,
                &mut self.colliders,
                filter,
            );
            controller.solve_character_collision_impulses(STEP, &mut queries, &shape, mass, &hits);
        }
        self.ledge_check(k, pos.translation + moved.translation);
        self.platform_check(k, pos.translation + moved.translation);
    }

    /// Уступ впереди (Жн.24): человечек в воздухе или у стены идёт к ней, край стены
    /// выше `LEDGE_LOW` и не выше `size.ledge` над ступнями, сверху есть место — он
    /// начинает влезать.
    fn ledge_check(&mut self, k: usize, center: Vector) {
        let Some(w) = self.walkers[k].as_ref() else {
            return;
        };
        let size = w.size;
        if size.ledge <= LEDGE_LOW || w.wish.length() < 0.1 || w.ladder || w.climb.is_some() {
            return;
        }
        let dir = w.wish.normalize();
        let feet = center.y - size.height * 0.5;
        let filter = QueryFilter::default()
            .exclude_rigid_body(w.body)
            .exclude_sensors();
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        // Стена прямо перед грудью.
        let chest = Vector::new(center.x, feet + LEDGE_LOW.max(size.height * 0.4), center.z);
        let reach = size.radius + 0.25;
        let Some((_, wall)) = queries.cast_ray(&Ray::new(chest, dir), reach, true) else {
            return;
        };
        // Край: луч сверху вниз сразу за стеной.
        let over = chest + dir * (wall + size.radius * 0.8);
        let top_from = Vector::new(over.x, feet + size.ledge + 0.05, over.z);
        let drop = size.ledge + 0.05 - LEDGE_LOW;
        let Some((_, down)) = queries.cast_ray(&Ray::new(top_from, -Vector::Y), drop, true) else {
            return;
        };
        if down < 0.02 {
            return;
        }
        let top = top_from.y - down;
        // Над краем есть место для всего роста.
        let stand = Vector::new(over.x, top + 0.02, over.z);
        if queries
            .cast_ray(&Ray::new(stand, Vector::Y), size.height, true)
            .is_some()
        {
            return;
        }
        let to = Vector::new(over.x, top + size.height * 0.5 + 0.02, over.z);
        let airborne = !w.grounded;
        if let Some(w) = self.walkers[k].as_mut() {
            if airborne && top - feet > HANG_ABOVE {
                // Высокий край в прыжке: повиснуть на руках, а не влезть сразу.
                w.hang = Some((dir, top));
                w.fall = 0.0;
                w.air_left = w.size.air_jumps;
            } else {
                w.climb = Some((center, to, 0.0));
            }
        }
    }

    /// Шаг на краю (Жн.24): вперёд к стене или прыжок — влезть, назад — отпустить,
    /// вбок — идти вдоль края, пока край есть. Капсула висит: макушка у края.
    fn hang_step(&mut self, k: usize, center: Vector) {
        let Some(w) = self.walkers[k].as_ref() else {
            return;
        };
        let Some((dir, top)) = w.hang else { return };
        let size = w.size;
        let (wish, jump, body) = (w.wish, w.jump, w.body);
        let ahead = wish.dot(dir);
        let filter = QueryFilter::default()
            .exclude_rigid_body(body)
            .exclude_sensors();
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        // Край в точке `c` (середина капсулы): стена впереди и верх за ней на высоте `top`.
        let edge = |c: Vector| -> Option<f32> {
            let chest = Vector::new(c.x, top - 0.15, c.z);
            let (_, wall) = queries.cast_ray(&Ray::new(chest, dir), size.radius + 0.35, true)?;
            let over = chest + dir * (wall + size.radius * 0.8);
            let from = Vector::new(over.x, top + 0.3, over.z);
            let (_, down) = queries.cast_ray(&Ray::new(from, -Vector::Y), 0.6, true)?;
            let y = from.y - down;
            ((y - top).abs() < 0.12).then_some(wall)
        };
        let mut next = Vector::new(center.x, top - size.height * 0.5 + 0.1, center.z);
        let mut state = Some((dir, top));
        let mut climb = None;
        if jump || ahead > 0.5 {
            // Влезть: та же дуга, что у уступа.
            if let Some(wall) = edge(center) {
                let over = Vector::new(center.x, 0.0, center.z) + dir * (wall + size.radius * 1.8);
                climb = Some((
                    center,
                    Vector::new(over.x, top + size.height * 0.5 + 0.02, over.z),
                ));
            }
            state = None;
        } else if ahead < -0.5 {
            state = None;
        } else {
            let side = wish - dir * ahead;
            if side.length() > 0.1 {
                let step = side.normalize() * HANG_SPEED * STEP;
                let moved = next + step;
                if edge(moved).is_some() {
                    next = moved;
                }
            }
        }
        let Some(w) = self.walkers[k].as_mut() else {
            return;
        };
        w.hang = state;
        w.jump = false;
        w.buffered = 0.0;
        w.fall = 0.0;
        w.grounded = false;
        w.air = COYOTE;
        if let Some((from, to)) = climb {
            w.climb = Some((from, to, 0.0));
            return;
        }
        if state.is_some()
            && let Some(b) = self.bodies.get_mut(body)
        {
            b.set_next_kinematic_translation(next);
        }
    }

    /// Стоит на движущейся детали (Жн.24): следующий шаг она везёт его со своей
    /// скоростью в точке под ногами (лифт, качели, вращающийся круг).
    fn platform_check(&mut self, k: usize, center: Vector) {
        let Some(w) = self.walkers[k].as_ref() else {
            return;
        };
        if !w.grounded {
            return;
        }
        let half = w.size.height * 0.5;
        let filter = QueryFilter::default()
            .exclude_rigid_body(w.body)
            .exclude_sensors();
        let queries = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        let Some((c, toi)) = queries.cast_ray(&Ray::new(center, -Vector::Y), half + 0.15, true)
        else {
            return;
        };
        let Some(b) = self
            .colliders
            .get(c)
            .and_then(|c| c.parent())
            .and_then(|p| self.bodies.get(p))
        else {
            return;
        };
        if !b.is_kinematic() {
            return;
        }
        let v = b.velocity_at_point(center - Vector::Y * toi);
        if let Some(w) = self.walkers[k].as_mut() {
            w.carried += Vector::new(v.x, 0.0, v.z);
            if v.y > 0.0 {
                w.fall = w.fall.max(v.y);
            }
        }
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

    /// 10.22: ящик легче воды всплывает к поверхности, течение уносит его.
    #[test]
    fn water_lifts_a_light_box_and_the_current_carries_it() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let mut d = Body3D::new(Shape3D::Cuboid { half: [0.25; 3] });
        d.density = 500.0;
        let b = w.add_body(&d, [0.0, 0.3, 0.0], NO_TURN).unwrap();
        let water = |p: [f32; 3]| (p[1] < 2.0).then_some((2.0, [0.5, 0.0, 0.0]));
        for _ in 0..360 {
            w.float(&water, STEP);
            w.advance(STEP);
        }
        let (at, _) = w.place(b).unwrap();
        // Половина ящика в воде: середина на уровне воды.
        assert!((at[1] - 2.0).abs() < 0.1, "всплыл: {at:?}");
        assert!(at[0] > 1.5, "течение унесло: {at:?}");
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

    fn boxed(w: &mut Physics3D, at: [f32; 3], half: [f32; 3]) {
        w.add_fixed(&Shape3D::Cuboid { half }, at, NO_TURN).unwrap();
    }

    fn walk_for(w: &mut Physics3D, id: WalkerId, wish: [f32; 3], seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            w.walk(id, wish, false);
            w.step();
        }
    }

    #[test]
    fn walker_stands_walks_and_stops_at_a_wall() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        // Стена поперёк пути на x = 3.
        boxed(&mut w, [3.2, 1.0, 0.0], [0.2, 1.0, 2.0]);
        let id = w.add_walker([0.0, 0.5, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [0.0; 3], 1.0);
        let (feet, grounded) = w.walker_feet(id).unwrap();
        assert!(grounded, "стоит");
        assert!(feet[1].abs() < 0.03, "упал на пол: {feet:?}");
        walk_for(&mut w, id, [1.5, 0.0, 0.0], 1.0);
        let (feet, _) = w.walker_feet(id).unwrap();
        assert!((feet[0] - 1.5).abs() < 0.1, "прошёл 1,5 м: {feet:?}");
        walk_for(&mut w, id, [1.5, 0.0, 0.0], 3.0);
        let (feet, _) = w.walker_feet(id).unwrap();
        // Стена с x = 3, радиус 0,3: дальше 2,7 не пройти.
        assert!(feet[0] < 2.72 && feet[0] > 2.6, "упёрся в стену: {feet:?}");
    }

    #[test]
    fn walker_climbs_a_step_but_not_a_crate_and_jumps() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        // Ступенька 20 см и дальше — ящик в 60 см.
        boxed(&mut w, [2.5, 0.1, 0.0], [1.0, 0.1, 2.0]);
        boxed(&mut w, [4.0, 0.3, 0.0], [0.5, 0.3, 2.0]);
        let id = w.add_walker([0.0, 0.0, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [1.5, 0.0, 0.0], 2.5);
        let (feet, _) = w.walker_feet(id).unwrap();
        assert!((feet[1] - 0.2).abs() < 0.05, "на ступеньке: {feet:?}");
        assert!(feet[0] > 2.6 && feet[0] < 3.25, "у ящика: {feet:?}");
        // Прыжок: вверх почти на метр и обратно на ступеньку.
        let mut top = feet[1];
        w.walk(id, [0.0; 3], true);
        for _ in 0..90 {
            w.step();
            top = top.max(w.walker_feet(id).unwrap().0[1]);
        }
        assert!(top > 0.95 && top < 1.3, "прыгнул до {top}");
        let (feet, grounded) = w.walker_feet(id).unwrap();
        assert!(
            grounded && (feet[1] - 0.2).abs() < 0.05,
            "приземлился: {feet:?}"
        );
    }

    fn climber() -> WalkerSize {
        WalkerSize {
            ledge: 1.6,
            ..WalkerSize::default()
        }
    }

    /// Жн.24: прыжок в воздухе — столько, сколько `air_jumps`; без умения второй
    /// прыжок не срабатывает, на земле прыжки возвращаются.
    #[test]
    fn walker_jumps_again_in_the_air_when_he_can() {
        let peak = |air_jumps: u32, presses: usize| {
            let mut w = Physics3D::new(9.81);
            floor(&mut w);
            let id = w.add_walker([0.0, 0.0, 0.0], WalkerSize::default());
            walk_for(&mut w, id, [0.0; 3], 0.3);
            w.set_walker_abilities(id, 0.0, air_jumps);
            let mut top = 0.0f32;
            for i in 0..90 {
                // Прыжок с земли и ещё нажатия каждые 0,25 с в воздухе.
                let press = i % 15 == 0 && i / 15 < presses;
                w.walk(id, [0.0; 3], press);
                w.step();
                top = top.max(w.walker_feet(id).unwrap().0[1]);
            }
            top
        };
        let one = peak(0, 3);
        assert!(one > 0.5 && one < 1.3, "без умения — один прыжок: {one}");
        let two = peak(1, 3);
        assert!(two > one + 0.4, "второй прыжок выше: {one} → {two}");
        let three = peak(2, 3);
        assert!(three > two + 0.3, "два в воздухе: {two} → {three}");
    }

    /// Жн.24: рывок уносит дальше ходьбы и не падает; без умения рывка нет; в воздухе —
    /// один до земли, на земле снова можно после паузы.
    #[test]
    fn walker_dashes_once_in_the_air_and_again_on_the_ground() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let id = w.add_walker([0.0, 0.0, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [0.0; 3], 0.3);
        assert!(!w.dash_walker(id, [1.0, 0.0, 0.0]), "без умения рывка нет");
        w.set_walker_dash(id, 0.2);
        let x0 = w.walker_feet(id).unwrap().0[0];
        assert!(w.dash_walker(id, [1.0, 0.0, 0.0]));
        assert!(!w.dash_walker(id, [1.0, 0.0, 0.0]), "второй сразу — нет");
        walk_for(&mut w, id, [0.0; 3], 0.5);
        let moved = w.walker_feet(id).unwrap().0[0] - x0;
        assert!(moved > 2.0 && moved < 3.0, "рывок на ~2,4 м: {moved}");
        assert!(!w.walker_dashing(id));
        // В воздухе: прыжок, рывок держит высоту, второго нет; на земле — снова.
        w.walk(id, [0.0; 3], true);
        for _ in 0..12 {
            w.step();
        }
        let y = w.walker_feet(id).unwrap().0[1];
        assert!(y > 0.3, "в воздухе: {y}");
        assert!(w.dash_walker(id, [0.0, 0.0, 1.0]));
        for _ in 0..6 {
            w.walk(id, [0.0; 3], false);
            w.step();
        }
        let (at, ground) = w.walker_feet(id).unwrap();
        assert!(
            !ground && (at[1] - y).abs() < 0.05,
            "высота держится: {y} → {}",
            at[1]
        );
        walk_for(&mut w, id, [0.0; 3], 0.3);
        assert!(
            !w.dash_walker(id, [0.0, 0.0, 1.0]),
            "второй в воздухе — нет"
        );
        walk_for(&mut w, id, [0.0; 3], 1.5);
        assert!(w.walker_feet(id).unwrap().1, "приземлился");
        assert!(w.dash_walker(id, [0.0, 0.0, 1.0]), "на земле снова можно");
    }

    /// Жн.24: прыжок срабатывает чуть после края («время койота») и если нажат чуть
    /// раньше касания земли.
    #[test]
    fn walker_jumps_after_the_edge_and_remembers_an_early_jump() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        boxed(&mut w, [0.0, 0.5, 0.0], [1.0, 0.5, 1.0]);
        let id = w.add_walker([0.0, 1.0, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [0.0; 3], 0.3);
        // Сошёл с края: ещё 4 шага в воздухе — и прыжок.
        let mut off = 0;
        for _ in 0..120 {
            w.walk(id, [3.0, 0.0, 0.0], false);
            w.step();
            if !w.walker_feet(id).unwrap().1 {
                off += 1;
                if off == 4 {
                    break;
                }
            }
        }
        assert_eq!(off, 4, "сошёл с края");
        let start = w.walker_feet(id).unwrap().0[1];
        w.walk(id, [3.0, 0.0, 0.0], true);
        let mut top = start;
        for _ in 0..20 {
            w.step();
            top = top.max(w.walker_feet(id).unwrap().0[1]);
        }
        assert!(top > start + 0.4, "прыгнул после края: {start} → {top}");
        // Падает; прыжок нажат за 0,1 с до земли — прыгает, едва коснувшись.
        walk_for(&mut w, id, [0.0; 3], 2.0);
        let low = w.walker_feet(id).unwrap().0[1];
        let id2 = w.add_walker([4.0, 1.2, 0.0], WalkerSize::default());
        let mut pressed = false;
        let mut top = 0.0f32;
        let mut landed = false;
        for _ in 0..120 {
            let (feet, grounded) = w.walker_feet(id2).unwrap();
            if !pressed && feet[1] < 0.25 && !grounded {
                w.walk(id2, [0.0; 3], true);
                pressed = true;
            }
            w.step();
            let (feet, grounded) = w.walker_feet(id2).unwrap();
            landed |= pressed && grounded;
            if landed {
                top = top.max(feet[1]);
            }
        }
        assert!(pressed && low < 0.05);
        assert!(top > 0.5, "запомненный прыжок: до {top}");
    }

    /// Жн.24: уступ в 1,3 м — влезает; без умения лазать упирается.
    #[test]
    fn walker_climbs_a_ledge_only_when_he_can() {
        for (size, climbs) in [(climber(), true), (WalkerSize::default(), false)] {
            let mut w = Physics3D::new(9.81);
            floor(&mut w);
            boxed(&mut w, [2.5, 0.65, 0.0], [1.0, 0.65, 2.0]);
            let id = w.add_walker([0.0, 0.0, 0.0], size);
            let mut climbed = false;
            for _ in 0..150 {
                // Влез — стоит на уступе.
                let go = if climbed && !w.walker_climbing(id) {
                    0.0
                } else {
                    2.0
                };
                w.walk(id, [go, 0.0, 0.0], false);
                w.step();
                climbed |= w.walker_climbing(id);
            }
            let (feet, grounded) = w.walker_feet(id).unwrap();
            assert_eq!(climbed, climbs);
            if climbs {
                assert!(
                    grounded && (feet[1] - 1.3).abs() < 0.06,
                    "наверху: {feet:?}"
                );
                assert!(feet[0] > 1.6, "на уступе: {feet:?}");
            } else {
                assert!(feet[1] < 0.05 && feet[0] < 1.3, "внизу у стены: {feet:?}");
            }
        }
    }

    /// Жн.24: высокий край в прыжке — человечек повисает на нём, идёт вдоль края на
    /// руках (дальше края не уходит), вперёд — влезает; назад — отпускает край.
    #[test]
    fn walker_hangs_on_a_high_edge_and_moves_along_it() {
        let setup = || {
            let mut w = Physics3D::new(9.81);
            floor(&mut w);
            // Стена 2,3 м: x от 1,0, вдоль z от -2 до 2.
            boxed(&mut w, [2.0, 1.15, 0.0], [1.0, 1.15, 2.0]);
            let id = w.add_walker([0.3, 0.0, 0.0], climber());
            walk_for(&mut w, id, [0.0; 3], 0.3);
            w.walk(id, [2.0, 0.0, 0.0], true);
            for _ in 0..60 {
                w.walk(id, [2.0, 0.0, 0.0], false);
                w.step();
                if w.walker_hanging(id) {
                    break;
                }
            }
            (w, id)
        };
        let (mut w, id) = setup();
        assert!(w.walker_hanging(id), "повис");
        walk_for(&mut w, id, [0.0; 3], 1.0);
        let (feet, grounded) = w.walker_feet(id).unwrap();
        assert!(!grounded && feet[1] > 0.6, "висит, не падает: {feet:?}");
        // Вдоль края — к концу стены, но не дальше.
        walk_for(&mut w, id, [0.0, 0.0, 1.0], 4.0);
        let (side, _) = w.walker_feet(id).unwrap();
        assert!(w.walker_hanging(id), "всё ещё висит");
        assert!(
            side[2] > 1.2 && side[2] < 2.1,
            "дошёл до конца края: {side:?}"
        );
        assert!((side[1] - feet[1]).abs() < 0.02, "на той же высоте");
        // Вперёд — наверх.
        walk_for(&mut w, id, [1.0, 0.0, 0.0], 1.0);
        walk_for(&mut w, id, [0.0; 3], 0.3);
        let (up, grounded) = w.walker_feet(id).unwrap();
        assert!(grounded && (up[1] - 2.3).abs() < 0.06, "наверху: {up:?}");
        // Назад — отпустил и упал.
        let (mut w, id) = setup();
        walk_for(&mut w, id, [-1.0, 0.0, 0.0], 1.0);
        let (down, grounded) = w.walker_feet(id).unwrap();
        assert!(
            !w.walker_hanging(id) && grounded && down[1] < 0.05,
            "{down:?}"
        );
    }

    /// Жн.24: у лестницы вперёд — вверх, отпустил — висит; без лестницы падает.
    #[test]
    fn walker_climbs_a_ladder() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let id = w.add_walker([0.0, 0.0, 0.0], WalkerSize::default());
        for _ in 0..60 {
            w.set_walker_ladder(id, true);
            w.walk(id, [0.0, 0.0, -1.0], false);
            w.step();
        }
        let y = w.walker_feet(id).unwrap().0[1];
        assert!((y - LADDER_SPEED).abs() < 0.2, "за секунду вверх на {y}");
        for _ in 0..30 {
            w.set_walker_ladder(id, true);
            w.walk(id, [0.0; 3], false);
            w.step();
        }
        let hold = w.walker_feet(id).unwrap().0[1];
        assert!((hold - y).abs() < 0.05, "висит: {y} → {hold}");
        for _ in 0..60 {
            w.set_walker_ladder(id, false);
            w.step();
        }
        assert!(w.walker_feet(id).unwrap().0[1] < 0.05, "без лестницы упал");
    }

    /// Жн.24: движущаяся площадка везёт стоящего на ней ровно со своей скоростью.
    #[test]
    fn moving_platform_carries_the_walker() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let lift = w
            .add_part(
                &Shape3D::Cuboid {
                    half: [1.0, 0.1, 1.0],
                },
                ([0.0; 3], NO_TURN),
                [0.0, 0.5, 0.0],
                NO_TURN,
                true,
            )
            .unwrap();
        let id = w.add_walker([0.0, 0.6, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [0.0; 3], 0.3);
        let x0 = w.walker_feet(id).unwrap().0[0];
        for i in 1..=60 {
            w.move_kinematic(lift, [i as f32 / 60.0, 0.5, 0.0]);
            w.walk(id, [0.0; 3], false);
            w.step();
        }
        let (feet, grounded) = w.walker_feet(id).unwrap();
        assert!(grounded, "стоит на площадке");
        assert!(
            (feet[0] - x0 - 1.0).abs() < 0.12,
            "уехал на метр: {x0} → {feet:?}"
        );
    }

    #[test]
    fn walker_pushes_a_barrel() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let barrel = w
            .add_body(
                &Body3D {
                    density: 100.0,
                    ..Body3D::new(Shape3D::Cylinder {
                        half_height: 0.4,
                        r: 0.3,
                    })
                },
                [1.5, 0.4, 0.0],
                NO_TURN,
            )
            .unwrap();
        let id = w.add_walker([0.0, 0.0, 0.0], WalkerSize::default());
        walk_for(&mut w, id, [1.5, 0.0, 0.0], 3.0);
        let (at, _) = w.place(barrel).unwrap();
        let (feet, _) = w.walker_feet(id).unwrap();
        assert!(at[0] > 3.0, "бочка уехала: {at:?}");
        assert!(feet[0] > 2.0 && feet[0] < at[0], "идёт за ней: {feet:?}");
        w.remove_walker(id);
        assert!(w.walker_feet(id).is_none());
    }

    #[test]
    fn belt_carries_a_box_and_the_walker() {
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let belt = w
            .add_part(
                &Shape3D::Cuboid {
                    half: [3.0, 0.1, 0.4],
                },
                ([0.0; 3], NO_TURN),
                [0.0, 0.5, 0.0],
                NO_TURN,
                false,
            )
            .unwrap();
        let crate_id = w
            .add_body(
                &Body3D::new(Shape3D::Cuboid { half: [0.15; 3] }),
                [-2.0, 0.8, 0.0],
                NO_TURN,
            )
            .unwrap();
        for _ in 0..60 {
            w.step();
        }
        w.set_belt(belt, [1.0, 0.0, 0.0]);
        for _ in 0..120 {
            w.step();
        }
        let (at, _) = w.place(crate_id).unwrap();
        assert!((at[0] - 0.0).abs() < 0.25, "проехал 2 м за 2 с: {at:?}");
        // Дальше конца ленты (x = 3) — падает на пол.
        for _ in 0..300 {
            w.step();
        }
        let (at, _) = w.place(crate_id).unwrap();
        assert!(at[0] > 3.0 && at[1] < 0.3, "съехал с ленты на пол: {at:?}");
        // Человечек стоит на ленте и едет.
        let man = w.add_walker([-2.0, 0.65, 0.0], WalkerSize::default());
        walk_for(&mut w, man, [0.0; 3], 1.0);
        let (feet, _) = w.walker_feet(man).unwrap();
        assert!(feet[0] > -1.3, "лента везёт человечка: {feet:?}");
    }

    #[test]
    fn hinged_flap_swings_down() {
        let mut w = Physics3D::new(9.81);
        // Заслонка 1 × 0,05 × 0,5 вбок от оси Z в (0, 2, 0): падает и висит вниз.
        let flap = w
            .add_body(
                &Body3D::new(Shape3D::Cuboid {
                    half: [0.5, 0.025, 0.25],
                }),
                [0.5, 2.0, 0.0],
                NO_TURN,
            )
            .unwrap();
        w.add_hinge(flap, [0.0, 2.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
        let mut low = f32::MAX;
        for _ in 0..240 {
            w.step();
            low = low.min(w.place(flap).unwrap().0[1]);
        }
        let (at, _) = w.place(flap).unwrap();
        assert!(low < 1.6, "качнулась вниз: {low}");
        let d = ((at[0]).powi(2) + (at[1] - 2.0).powi(2)).sqrt();
        assert!((d - 0.5).abs() < 0.03, "держится на оси: {at:?}");
        assert!(at[2].abs() < 0.01);
    }

    #[test]
    fn debug_view_shows_shapes_contacts_and_skips_far_bodies() {
        use crate::debug_view::DebugKind;
        let mut w = Physics3D::new(9.81);
        floor(&mut w);
        let shape = Body3D::new(Shape3D::Cuboid { half: [0.2; 3] });
        let near = w.add_body(&shape, [0.0, 0.2, 0.0], NO_TURN).unwrap();
        w.add_body(&shape, [50.0, 0.2, 0.0], NO_TURN).unwrap();
        w.add_walker([2.0, 0.0, 0.0], WalkerSize::default());
        for _ in 0..5 {
            w.advance(STEP);
        }
        let view = w.debug_lines([0.0, 1.5, 3.0], 20.0);
        // Коробка — 12 рёбер, движется (ещё не уснула), касается пола.
        assert_eq!(view.count(DebugKind::Moving), 12, "{view:?}");
        assert!(view.count(DebugKind::Contact) > 0);
        assert!(view.count(DebugKind::Fixed) > 0, "пол виден");
        assert!(view.count(DebugKind::Walker) > 0, "человечек виден");
        assert_eq!(view.dropped, 1, "дальняя коробка не показана");
        // Коробка уснула — тот же вид «уснуло».
        for _ in 0..300 {
            w.advance(STEP);
        }
        assert!(w.sleeping(near));
        let view = w.debug_lines([0.0, 1.5, 3.0], 20.0);
        assert_eq!(view.count(DebugKind::Asleep), 12);
    }
}
