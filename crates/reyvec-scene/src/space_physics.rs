//! Физика объёмной сцены «3D» (9.15): предметы с `body` в файле сцены падают, катятся
//! и отлетают от взрыва, остальное — неподвижный мир, о который они бьются.
//!
//! Форма столкновения берётся из формы предмета один раз, при чтении сцены:
//! - шар, коробка, цилиндр и капсула (под любыми сдвигами, поворотами, объединениями,
//!   зеркалами и повторами, без масштаба) — те же простые формы физики, точно: стеллаж
//!   модели склада — 59 коробок и цилиндров; у тела они вместе (составная форма);
//! - плоскость — бесконечный пол;
//! - всё остальное (модели, выдавливания, сложные деревья) — сетка формы (та же, что у
//!   режима «треугольники», только крупнее): у тела — выпуклая оболочка её вершин, у
//!   неподвижного — сама сетка треугольников.
//!
//! Неподвижный мир строится, только если в сцене есть тела: большим сценам без физики
//! он ничего не стоит. Предметы с движением из файла (bob, circle, spin) и полигональные
//! модели (glTF) телам пока не мешают — они для физики пустое место.

use glam::{EulerRot, Mat3, Quat, Vec3};
use reyvec_game::physics3d::{Body3D, BodyId3, Physics3D, Shape3D, WalkerId, WalkerSize};
use reyvec_sdf::shape_mesh::{MeshSettings, mesh_program};
use reyvec_sdf::space_file::ObjectEntry;
use reyvec_sdf::{ObjectPlace, Shape3, SpaceScene};

/// Тяжесть, м/с².
pub const GRAVITY: f32 = 9.81;

/// Глаза человечка над ступнями, м (рост 1,75).
pub const EYE_HEIGHT: f32 = 1.62;

/// Насколько мелко строить сетку столкновений: крупнее, чем для рисования.
const COLLISION_MESH: MeshSettings = MeshSettings {
    max_cell: 0.05,
    min_cells: 10,
    max_samples: 400_000,
    max_error: 0.01,
};

/// Сколько вершин сетки берёт выпуклая оболочка тела (остальные прорежены).
const HULL_POINTS: usize = 256;

/// Раз в столько шагов физики (полсекунды) уснувшие тела уходят в неподвижное (9.16).
/// Каждый такой уход — пересборка готового у рисования (сетка, кэш солнца, тени), и
/// после взрыва тела засыпают вразнобой: пачкой выходит одна пересборка вместо
/// десятка. Проснувшееся тело возвращается в движущиеся сразу — оно уже едет.
pub const SETTLE_STEPS: u64 = 30;

/// Физика сцены «3D».
pub struct SpacePhysics {
    world: Physics3D,
    /// Предмет файла → его тело.
    bodies: Vec<(usize, BodyId3)>,
    /// Тело улеглось: рисование держит его неподвижным (9.16). По номеру в `bodies`.
    settled: Vec<bool>,
    /// Сколько раз набор улёгшихся менялся (столько пересборок готового у рисования).
    changes: u64,
    /// Человечек, если ходим (9.17).
    walker: Option<WalkerId>,
    /// Сколько неподвижных частей мира и сколько из них — сетки треугольников.
    fixed: usize,
    meshes: usize,
}

/// Поворот `turn` (градусы вокруг X, Y, Z, как у формы: сначала X, потом Y, потом Z).
fn quat(turn: [f32; 3]) -> Quat {
    let [x, y, z] = turn.map(f32::to_radians);
    Quat::from_euler(EulerRot::ZYX, z, y, x)
}

/// Обратно: кватернион в градусы `turn`.
fn turn_of(q: Quat) -> [f32; 3] {
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

fn xyzw(q: Quat) -> [f32; 4] {
    [q.x, q.y, q.z, q.w]
}

/// Больше простых частей на предмет не раскладываем: дальше — сетка.
const MAX_PIECES: usize = 256;

/// Форма предмета, разложенная на простые формы физики: форма, где она внутри предмета
/// и как повёрнута. `None` — в дереве есть то, что так не раскладывается (вычитание,
/// плавное слияние, выдавливание, конус, масштаб…): тогда берётся сетка.
///
/// Зеркало (`Mirror`) отражает части: шар, коробка, цилиндр и капсула симметричны,
/// поэтому отражённая часть — та же форма в отражённом месте с поворотом без отражения.
/// Тор (обруч бочки) — цилиндр шириной в его внешний радиус и высотой в толщину.
fn pieces(shape: &Shape3) -> Option<Vec<(Shape3D, Vec3, Quat)>> {
    fn walk(s: &Shape3, m: Mat3, at: Vec3, out: &mut Vec<(Shape3D, Vec3, Quat)>) -> bool {
        if out.len() > MAX_PIECES {
            return false;
        }
        let leaf = match s {
            Shape3::Paint { shape, .. } => return walk(shape, m, at, out),
            Shape3::Move {
                at: a,
                turn,
                scale,
                shape,
            } => {
                if (scale - 1.0).abs() > 1e-4 {
                    return false;
                }
                let r = reyvec_sdf::shape3d::rotation(*turn);
                return walk(shape, m * r, at + m * Vec3::from(*a), out);
            }
            Shape3::Union { shapes, smooth } if *smooth == 0.0 => {
                return shapes.iter().all(|c| walk(c, m, at, out));
            }
            Shape3::Mirror {
                axis,
                smooth,
                shape,
            } if *smooth == 0.0 => {
                let flip = Mat3::from_cols(
                    axis.reflect(Vec3::X),
                    axis.reflect(Vec3::Y),
                    axis.reflect(Vec3::Z),
                );
                return walk(shape, m, at, out) && walk(shape, m * flip, at, out);
            }
            Shape3::Repeat {
                count,
                step,
                smooth,
                shape,
            } if *smooth == 0.0 => {
                return (0..*count)
                    .all(|k| walk(shape, m, at + m * (Vec3::from(*step) * k as f32), out));
            }
            Shape3::Sphere { radius } => Shape3D::Ball { r: *radius },
            Shape3::Box { size, .. } => Shape3D::Cuboid {
                half: size.map(|v| v * 0.5),
            },
            Shape3::Cylinder { height, radius, .. } => Shape3D::Cylinder {
                half_height: height * 0.5,
                r: *radius,
            },
            Shape3::Capsule { height, radius } => Shape3D::Capsule {
                half_height: height * 0.5,
                r: *radius,
            },
            Shape3::Torus { radius, thickness } => Shape3D::Cylinder {
                half_height: *thickness,
                r: radius + thickness,
            },
            _ => return false,
        };
        // Отражённая часть: убираем отражение по X — симметричная форма его не заметит.
        let proper = if m.determinant() < 0.0 {
            m * Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0))
        } else {
            m
        };
        out.push((leaf, at, Quat::from_mat3(&proper).normalize()));
        true
    }
    let mut out = Vec::new();
    (walk(shape, Mat3::IDENTITY, Vec3::ZERO, &mut out) && !out.is_empty()).then_some(out)
}

/// Сетка формы в её координатах: вершины и треугольники.
fn mesh(shape: &Shape3) -> Result<(Vec<Vec3>, Vec<[u32; 3]>), String> {
    let program = reyvec_sdf::shape3d::compile(shape).map_err(|e| e.to_string())?;
    let m = mesh_program(&program, &COLLISION_MESH)
        .ok_or_else(|| "у формы нет поверхности для сетки столкновений".to_string())?;
    let triangles = m
        .indices
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .collect();
    Ok((m.positions, triangles))
}

fn label(o: &ObjectEntry, i: usize) -> String {
    if o.name.is_empty() {
        format!("предмет {}", i + 1)
    } else {
        format!("предмет «{}»", o.name)
    }
}

impl SpacePhysics {
    /// Физика сцены, если в ней есть предметы с `body`; без них — `None`.
    pub fn new(scene: &SpaceScene) -> Result<Option<Self>, String> {
        if !scene.has_bodies() {
            return Ok(None);
        }
        Self::build(scene).map(Some)
    }

    /// Физика сцены всегда, даже без тел: чтобы ходить по ней человечком (9.17).
    pub fn build(scene: &SpaceScene) -> Result<Self, String> {
        let mut out = Self {
            world: Physics3D::new(GRAVITY),
            bodies: Vec::new(),
            settled: Vec::new(),
            changes: 0,
            walker: None,
            fixed: 0,
            meshes: 0,
        };
        for (i, o) in scene.objects().iter().enumerate() {
            let here = |e: String| format!("{}: {e}", label(o, i));
            let at = Vec3::from(o.at);
            let rot = quat(o.turn);
            if let Some(b) = o.body {
                let (shape, local_at, local_rot) = match pieces(&o.shape) {
                    Some(mut p) if p.len() == 1 => p.remove(0),
                    Some(p) => (
                        Shape3D::Compound(
                            p.into_iter()
                                .map(|(s, a, r)| (s, a.to_array(), xyzw(r)))
                                .collect(),
                        ),
                        Vec3::ZERO,
                        Quat::IDENTITY,
                    ),
                    None => {
                        let (points, _) = mesh(&o.shape).map_err(here)?;
                        let step = points.len().div_ceil(HULL_POINTS).max(1);
                        let hull = points.iter().step_by(step).map(|p| p.to_array()).collect();
                        (Shape3D::Convex(hull), Vec3::ZERO, Quat::IDENTITY)
                    }
                };
                let d = Body3D {
                    shape,
                    local: (local_at.to_array(), xyzw(local_rot)),
                    density: b.density,
                    friction: b.friction,
                    bounce: b.bounce,
                };
                let id = out
                    .world
                    .add_body(&d, at.to_array(), xyzw(rot))
                    .map_err(here)?;
                out.bodies.push((i, id));
                continue;
            }
            let moving = o.bob.period != 0.0 || o.circle.period != 0.0 || o.spin != [0.0; 3];
            if moving || o.shape.morphs() || matches!(o.shape, Shape3::Animate { .. }) {
                continue;
            }
            if let Shape3::Plane { normal, offset } = o.shape {
                // Плоскость в месте предмета: нормаль поворачивается, точка на ней сдвигается.
                let n = (rot * Vec3::from(normal)).normalize_or(Vec3::Y);
                let offset = offset + n.dot(at);
                out.world.add_fixed(
                    &Shape3D::Plane {
                        normal: n.to_array(),
                        offset,
                    },
                    [0.0; 3],
                    xyzw(Quat::IDENTITY),
                )?;
                out.fixed += 1;
                continue;
            }
            if let Some(parts) = pieces(&o.shape) {
                for (shape, local_at, local_rot) in parts {
                    let world_at = at + rot * local_at;
                    out.world
                        .add_fixed(&shape, world_at.to_array(), xyzw(rot * local_rot))
                        .map_err(here)?;
                    out.fixed += 1;
                }
                continue;
            }
            let (points, triangles) = mesh(&o.shape).map_err(here)?;
            let m = Mat3::from_quat(rot);
            let vertices = points.iter().map(|p| (at + m * *p).to_array()).collect();
            out.world
                .add_fixed(
                    &Shape3D::Mesh {
                        vertices,
                        triangles,
                    },
                    [0.0; 3],
                    xyzw(Quat::IDENTITY),
                )
                .map_err(here)?;
            out.fixed += 1;
            out.meshes += 1;
        }
        Ok(out)
    }

    /// Встать человечком (9.17) так, чтобы глаза были в `eye`; дальше он падает на то,
    /// что под ним. Уже стоит — переставить.
    pub fn start_walk(&mut self, eye: [f32; 3]) {
        self.stop_walk();
        let feet = [eye[0], eye[1] - EYE_HEIGHT, eye[2]];
        self.walker = Some(self.world.add_walker(feet, WalkerSize::default()));
    }

    /// Убрать человечка.
    pub fn stop_walk(&mut self) {
        if let Some(id) = self.walker.take() {
            self.world.remove_walker(id);
        }
    }

    /// Ходит ли человечек.
    pub fn walking(&self) -> bool {
        self.walker.is_some()
    }

    /// Куда идти (м/с вдоль земли) и прыгнуть ли.
    pub fn walk(&mut self, wish: [f32; 3], jump: bool) {
        if let Some(id) = self.walker {
            self.world.walk(id, wish, jump);
        }
    }

    /// Где глаза человечка и стоит ли он на земле.
    pub fn walker_eye(&self) -> Option<([f32; 3], bool)> {
        let (feet, grounded) = self.world.walker_feet(self.walker?)?;
        Some(([feet[0], feet[1] + EYE_HEIGHT, feet[2]], grounded))
    }

    /// Прошло `dt` секунд кадра: набежавшие шаги физики.
    pub fn advance(&mut self, dt: f32) -> u32 {
        let before = self.world.steps();
        let n = self.world.advance(dt);
        self.settle(before / SETTLE_STEPS != self.world.steps() / SETTLE_STEPS);
        n
    }

    /// Проснувшиеся — сразу из улёгшихся; уснувшие — в улёгшиеся, только если `tick`.
    fn settle(&mut self, tick: bool) {
        self.settled.resize(self.bodies.len(), false);
        let mut changed = false;
        for (k, &(_, id)) in self.bodies.iter().enumerate() {
            let asleep = self.world.sleeping(id);
            let now = if asleep {
                self.settled[k] || tick
            } else {
                false
            };
            changed |= now != self.settled[k];
            self.settled[k] = now;
        }
        self.changes += u64::from(changed);
    }

    /// Где сейчас предметы с телом — для [`SpaceScene::frame_with`].
    pub fn places(&self) -> Vec<ObjectPlace> {
        self.bodies
            .iter()
            .enumerate()
            .filter_map(|(k, &(object, id))| {
                let (at, r) = self.world.place(id)?;
                let q = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
                Some(ObjectPlace {
                    object,
                    at,
                    turn: turn_of(q),
                    still: self.settled.get(k).copied().unwrap_or(false),
                })
            })
            .collect()
    }

    /// Взрыв в `at`: тела ближе `radius` метров разлетаются. Возвращает, сколько задело.
    pub fn blast(&mut self, at: [f32; 3], radius: f32, speed: f32) -> usize {
        let hit = self.world.blast(at, radius, speed);
        // Задетые проснулись: в этом же кадре они уже движущиеся.
        self.settle(false);
        hit
    }

    /// Для панели: тел, не спит, улеглось (и сколько раз это менялось), неподвижных частей (из них сеток), мс на шаг.
    pub fn stats(&self) -> SpacePhysicsStats {
        SpacePhysicsStats {
            bodies: self.bodies.len(),
            awake: self.world.awake(),
            settled: self.settled.iter().filter(|&&s| s).count(),
            changes: self.changes,
            fixed: self.fixed,
            meshes: self.meshes,
            step_ms: self.world.step_ms(),
        }
    }

    /// Мир физики (для проверок).
    pub fn world(&self) -> &Physics3D {
        &self.world
    }
}

/// Числа физики сцены «3D» для панели.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpacePhysicsStats {
    pub bodies: usize,
    pub awake: usize,
    /// Улёгшихся: рисуются как неподвижные (9.16).
    pub settled: usize,
    /// Сколько раз набор улёгшихся менялся.
    pub changes: u64,
    pub fixed: usize,
    pub meshes: usize,
    pub step_ms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(objects: &str) -> SpaceScene {
        let text = format!(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                objects: [
                    (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                    {objects}
                ])"#
        );
        SpaceScene::parse(&text).unwrap()
    }

    fn run(p: &mut SpacePhysics, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            p.advance(1.0 / 60.0);
        }
    }

    #[test]
    fn turn_survives_the_round_trip() {
        for turn in [[10.0, 20.0, 30.0], [0.0, 90.0, 0.0], [-45.0, 0.0, 170.0]] {
            let back = turn_of(quat(turn));
            let a = quat(turn);
            let b = quat(back);
            assert!(a.dot(b).abs() > 0.9999, "{turn:?} → {back:?}");
            // Тот же поворот, что у формы.
            let m = reyvec_sdf::shape3d::rotation(turn);
            let v = Vec3::new(0.3, -0.7, 0.2);
            assert!((m * v - a * v).length() < 1e-5);
        }
    }

    #[test]
    fn scene_without_bodies_has_no_physics() {
        let s = scene(
            r#"(name: "куб", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (1.0, 1.0, 1.0)))"#,
        );
        assert!(SpacePhysics::new(&s).unwrap().is_none());
    }

    #[test]
    fn box_falls_on_a_table_and_ball_rolls_off_a_slope() {
        let s = scene(
            r#"(name: "стол", material: "м", at: (0.0, 0.5, 0.0), shape: Box(size: (1.0, 0.1, 1.0))),
               (name: "ящик", material: "м", at: (0.0, 2.0, 0.0), turn: (0.0, 30.0, 0.0),
                   shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
               (name: "горка", material: "м", at: (3.0, 0.5, 0.0), turn: (0.0, 0.0, 20.0),
                   shape: Box(size: (2.0, 0.1, 1.0))),
               (name: "шар", material: "м", at: (3.4, 1.2, 0.0), shape: Sphere(radius: 0.1),
                   body: (density: 1000.0, bounce: 0.0))"#,
        );
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().bodies, 2);
        assert_eq!(p.stats().fixed, 3);
        assert_eq!(p.stats().meshes, 0);
        run(&mut p, 3.0);
        let places = p.places();
        let crate_place = places.iter().find(|q| q.object == 2).unwrap();
        // На столе: верх стола 0,55, половина ящика 0,15.
        assert!((crate_place.at[1] - 0.7).abs() < 0.02, "{crate_place:?}");
        assert!(
            (crate_place.turn[1] - 30.0).abs() < 1.0,
            "лёг ровно: {crate_place:?}"
        );
        // Шар скатился по горке влево и лежит на полу.
        let ball = places.iter().find(|q| q.object == 4).unwrap();
        assert!(ball.at[0] < 2.2, "{ball:?}");
        assert!(ball.at[1] < 0.2, "{ball:?}");
        // Кадр рисует их на новых местах; пока тело не улеглось, оно движущееся.
        let mut moving = places.clone();
        for q in &mut moving {
            q.still = false;
        }
        let frame = s.frame_with(3.0, &moving);
        assert!(!frame.still[2] && !frame.still[4] && frame.still[1]);
        let frame = s.frame_with(3.0, &places);
        assert_eq!(frame.shapes[2], s.frame_with(3.0, &moving).shapes[2]);
    }

    #[test]
    fn model_shapes_become_hulls_and_meshes() {
        // Труба — выдавленный круг с дыркой: сложная форма, у тела — оболочка, у
        // неподвижного — сетка.
        let ring = r#"Subtract(base: Cylinder(height: 0.2, radius: 0.3), cut: [Cylinder(height: 0.4, radius: 0.2)])"#;
        let s = scene(&format!(
            r#"(name: "кольцо внизу", material: "м", at: (0.0, 0.1, 0.0), shape: {ring}),
               (name: "кольцо сверху", material: "м", at: (0.0, 1.0, 0.0), shape: {ring}, body: ())"#
        ));
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().meshes, 1);
        run(&mut p, 3.0);
        let top = p.places()[0];
        // Оболочка верхнего кольца — сплошной диск: ложится на нижнее кольцо (верх 0,2).
        assert!((top.at[1] - 0.3).abs() < 0.03, "{top:?}");
        assert_eq!(p.stats().awake, 0, "уснули");
    }

    #[test]
    fn warehouse_rack_splits_into_simple_parts() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/warehouse.ron"
        ))
        .unwrap();
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let rack = &s.objects()[1].shape;
        let parts = pieces(rack).expect("стеллаж раскладывается");
        assert_eq!(parts.len(), 59, "деталей стеллажа");
        // Зеркальные стойки: четыре по углам, на ±0,95 и ±0,27.
        let posts: Vec<Vec3> = parts
            .iter()
            .filter(|(s, _, _)| matches!(s, Shape3D::Cuboid { half } if half[1] > 1.0))
            .map(|p| p.1)
            .collect();
        assert_eq!(posts.len(), 4);
        for p in posts {
            assert!(
                (p.x.abs() - 0.95).abs() < 1e-4 && (p.z.abs() - 0.27).abs() < 1e-4,
                "{p}"
            );
        }
    }

    #[test]
    fn crate_lands_on_the_model_rack_shelf() {
        // Стеллаж модели — неподвижный, из простых частей; ящик падает на его верх.
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                (name: "стеллаж", material: "м", shape: Use(model: "склад/стеллаж")),
                (name: "ящик", material: "м", at: (0.2, 2.6, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
            ])"#;
        let s = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().meshes, 0);
        assert_eq!(p.stats().fixed, 60);
        run(&mut p, 2.0);
        let at = p.places()[0].at;
        // На верхней полке стоят ящики модели: верх 2,29 + 0,17 = 2,46; половина
        // нашего ящика 0,15.
        assert!((at[1] - 2.61).abs() < 0.02, "{at:?}");
    }

    /// Сцена склада с физикой: на полках стоит, от взрыва падает (проверка 9.15).
    #[test]
    fn warehouse_crates_stay_on_shelves_until_the_blast() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("warehouse-physics.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        let st = p.stats();
        assert_eq!(st.bodies, 36);
        assert_eq!(st.meshes, 0);
        eprintln!("неподвижных частей: {}", st.fixed);
        let start = p.places();
        run(&mut p, 3.0);
        let rested = p.places();
        for (a, b) in start.iter().zip(&rested) {
            let d = Vec3::from(a.at).distance(Vec3::from(b.at));
            assert!(d < 0.05, "предмет {} уехал на {d}: {a:?} → {b:?}", a.object);
        }
        assert_eq!(p.stats().awake, 0, "всё уснуло на полках");
        // Взрыв перед первым стеллажом на высоте второй полки, как Y в песочнице.
        let hit = p.blast([-1.1, 1.3, -0.4], 2.0, 8.0);
        assert!(hit >= 10, "{hit}");
        run(&mut p, 4.0);
        // Упал: на пол или на полку ниже (на 0,3 м и больше).
        let fallen = p
            .places()
            .iter()
            .zip(&rested)
            .filter(|(now, was)| was.at[1] - now.at[1] > 0.3)
            .count();
        assert!(fallen >= 8, "со стеллажа упало {fallen}");
        eprintln!("упало {fallen}, шаг {:.3} мс", p.stats().step_ms);
    }

    /// 9.16: улёгшиеся тела кадр считает неподвижными, задетые взрывом — сразу
    /// движущимися; засыпают они пачками, и рисованию не приходится пересобирать
    /// готовое каждый кадр.
    #[test]
    fn warehouse_bodies_settle_into_the_still_world_in_batches() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("warehouse-physics.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        let body_objects: Vec<usize> = p.bodies.iter().map(|&(o, _)| o).collect();
        let still_bodies = |p: &SpacePhysics, time: f32| {
            let frame = s.frame_with(time, &p.places());
            body_objects.iter().filter(|&&o| frame.still[o]).count()
        };
        assert_eq!(still_bodies(&p, 0.0), 0, "в начале все движутся");
        run(&mut p, 3.0);
        assert_eq!(p.stats().settled, 36);
        assert_eq!(still_bodies(&p, 3.0), 36, "улеглись — в неподвижном");
        let before = p.stats().changes;
        assert!(before <= 6, "в начале легли за {before} пересборок");
        let hit = p.blast([-1.1, 1.3, -0.4], 2.0, 8.0);
        assert_eq!(still_bodies(&p, 3.0), 36 - hit, "задетые — сразу движутся");
        // Каждый кадр, пока всё летит и укладывается, считаем смены набора неподвижных.
        let mut frames = 0;
        let mut last = Vec::new();
        let mut flips = 0;
        for k in 0..(10 * 60) {
            p.advance(1.0 / 60.0);
            let frame = s.frame_with(3.0 + k as f32 / 60.0, &p.places());
            if frame.still != last {
                flips += 1;
                last = frame.still;
            }
            frames += 1;
        }
        let st = p.stats();
        eprintln!(
            "после взрыва: смен неподвижного {flips} за {frames} кадров, улеглось {} из {}",
            st.settled, st.bodies
        );
        assert!(
            st.awake <= 3,
            "за 10 с почти всё уснуло: не спят {}",
            st.awake
        );
        assert_eq!(st.settled, st.bodies - st.awake);
        // Тело засыпает в одном из мест, раз в полсекунды: смен не больше, чем таких мест
        // за 10 с, плюс пробуждения от толчков. Каждый кадр было бы 600.
        assert!(flips <= 40, "смен неподвижного {flips}");
        // Улёгшееся место не дрожит: те же неподвижные формы — готовое годится (катящиеся
        // ещё мячи — движущиеся).
        let a = s.frame_with(20.0, &p.places());
        p.advance(1.0 / 60.0);
        let b = s.frame_with(20.0, &p.places());
        assert_eq!(a.still, b.still);
        let same = (0..a.shapes.len()).all(|i| !a.still[i] || a.shapes[i] == b.shapes[i]);
        assert!(same, "неподвижное сдвинулось");
    }

    /// 9.17: человечек ходит по складу, толкает мяч и упирается в стеллаж.
    #[test]
    fn walker_walks_the_warehouse_pushes_a_ball_and_stops_at_the_rack() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("warehouse-physics.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        // Глаза на 2,5 м над полом: человечек падает и встаёт.
        p.start_walk([0.0, 2.5, 2.5]);
        assert!(p.walking());
        run(&mut p, 1.0);
        let (eye, grounded) = p.walker_eye().unwrap();
        assert!(
            grounded && (eye[1] - EYE_HEIGHT).abs() < 0.03,
            "стоит на полу: {eye:?}"
        );
        // Мяч 2 стоит на пути (0; 0,8).
        let ball = p
            .bodies
            .iter()
            .position(|&(o, _)| s.objects()[o].name == "мяч 2")
            .unwrap();
        let ball_at = |p: &SpacePhysics| p.places()[ball].at;
        let before = ball_at(&p);
        for _ in 0..(4 * 60) {
            p.walk([0.0, 0.0, -1.5], false);
            p.advance(1.0 / 60.0);
        }
        let (eye, _) = p.walker_eye().unwrap();
        let after = ball_at(&p);
        assert!(
            Vec3::from(after).distance(Vec3::from(before)) > 0.3,
            "мяч толкнули: {before:?} → {after:?}"
        );
        // Полки стеллажа — от z = −1,3 до −0,7: дальше −0,4 человечек не проходит.
        assert!(eye[2] > -0.45 && eye[2] < 0.0, "упёрся в стеллаж: {eye:?}");
        assert!(
            (eye[1] - EYE_HEIGHT).abs() < 0.05,
            "не залез на полку: {eye:?}"
        );
        p.stop_walk();
        assert!(p.walker_eye().is_none());
    }

    #[test]
    fn scene_without_bodies_can_still_be_walked() {
        let s = scene(
            r#"(name: "ступень", material: "м", at: (1.5, 0.1, 0.0), shape: Box(size: (1.0, 0.2, 2.0)))"#,
        );
        assert!(SpacePhysics::new(&s).unwrap().is_none());
        let mut p = SpacePhysics::build(&s).unwrap();
        p.start_walk([0.0, EYE_HEIGHT, 0.0]);
        for _ in 0..90 {
            p.walk([1.5, 0.0, 0.0], false);
            p.advance(1.0 / 60.0);
        }
        let (eye, _) = p.walker_eye().unwrap();
        assert!(
            (eye[1] - EYE_HEIGHT - 0.2).abs() < 0.05,
            "поднялся на ступень: {eye:?}"
        );
    }

    #[test]
    fn blast_wakes_the_pile() {
        let s = scene(
            r#"(name: "a", material: "м", at: (0.0, 0.15, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
               (name: "b", material: "м", at: (0.0, 0.45, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ())"#,
        );
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        run(&mut p, 3.0);
        assert_eq!(p.stats().awake, 0);
        assert_eq!(p.blast([0.5, 0.2, 0.0], 2.0, 6.0), 2);
        run(&mut p, 0.3);
        let moved = p.places().iter().all(|q| q.at[0] < -0.2);
        assert!(moved, "{:?}", p.places());
    }

    #[test]
    fn bad_bodies_are_named() {
        let head = r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (0.5, 0.5, 0.5))], objects: ["#;
        let e = SpaceScene::parse(&format!(
            r#"{head}(name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0), body: ())])"#
        ))
        .unwrap_err();
        assert!(e.contains("«пол»") && e.contains("плоскости"), "{e}");
        let e = SpaceScene::parse(&format!(
            r#"{head}(name: "ящик", material: "м", shape: Sphere(radius: 0.1), spin: (0.0, 10.0, 0.0), body: ())])"#
        ))
        .unwrap_err();
        assert!(e.contains("движение задаёт физика"), "{e}");
        let e = SpaceScene::parse(&format!(
            r#"{head}(name: "ящик", material: "м", shape: Sphere(radius: 0.1), body: (density: 0.0))])"#
        ))
        .unwrap_err();
        assert!(e.contains("density"), "{e}");
    }
}
