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
use reyvec_game::debug_view::{DebugKind, DebugLines, Line3};
use reyvec_game::physics3d::{Body3D, BodyId3, Physics3D, Shape3D, WalkerId, WalkerSize};
use reyvec_sdf::Shape3;
use reyvec_sdf::shape_mesh::{MeshSettings, mesh_program};
use reyvec_space::space_file::ObjectEntry;
use reyvec_space::{Button3Mode, ObjectPlace, Signal3, SpaceScene, Wire3Action};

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
    /// Кнопки и двери (9.17б).
    parts: Vec<Part>,
    /// Провода: от детали, на сигнал, к детали или скрипту, что сделать, через сколько
    /// секунд.
    wires: Vec<(usize, Signal3, Target, Wire3Action, f32)>,
    /// Отложенные провода: сколько осталось секунд, к детали, что сделать.
    /// Отложенные провода: сколько осталось секунд, куда, что сделать, от какой детали
    /// и на какой сигнал (для скрипта).
    pending: Vec<(f32, Target, Wire3Action, usize, Signal3)>,
    /// Скрипты Luau предметов (10.4); `None` — в сцене их нет.
    scripts: Option<scripts::ScriptSys>,
    events: Vec<Event3>,
    /// Сколько ещё секунд провод светится в отладочном показе (9.19), по номеру провода.
    flash: Vec<f32>,
    /// Сколько неподвижных частей мира и сколько из них — сетки треугольников.
    fixed: usize,
    meshes: usize,
    /// Куски земли в мире (10.16), по номеру куска.
    ground_keys: Vec<usize>,
    /// Своя копия карты высот (10.17): правки земли перестраивают её задетые куски.
    terrain: Option<reyvec_terrain::HeightMap>,
    /// Правки земли из скриптов, ещё не отданные рисованию.
    terrain_edits: Vec<reyvec_terrain::TerrainEdit>,
    /// Текущая вода над землёй (10.20) и её последняя карта для лучей.
    flow: Option<crate::space_flow::Flow>,
    flow_surface: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
    /// Шагов воды с прошлой карты для лучей.
    flow_steps: u32,
    /// Вода с волнами (10.19) — для плавучести (10.22) — и её часы, с.
    sea: Option<reyvec_terrain::Sea>,
    water_time: f32,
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

/// Форма подвижного тела (или тела логики) из формы предмета: простые части вместе,
/// иначе выпуклая оболочка сетки. Сдвиг и поворот формы в теле.
fn body_shape(shape: &Shape3) -> Result<(Shape3D, Vec3, Quat), String> {
    Ok(match pieces(shape) {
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
            let (points, _) = mesh(shape)?;
            let step = points.len().div_ceil(HULL_POINTS).max(1);
            let hull = points.iter().step_by(step).map(|p| p.to_array()).collect();
            (Shape3D::Convex(hull), Vec3::ZERO, Quat::IDENTITY)
        }
    })
}

#[path = "space_scripts.rs"]
mod scripts;

/// Куда идёт провод: к детали (номер в `parts`) или к скрипту предмета (номер в
/// списке скриптов, 10.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Part(usize),
    Script(usize),
}

/// Кнопка или дверь 3D (9.17б).
#[derive(Clone, Debug)]
enum PartKind {
    Button {
        mode: Button3Mode,
        pressed: bool,
    },
    Door {
        home: Vec3,
        by: Vec3,
        time: f32,
        /// Насколько открыта: 0 — закрыта, 1 — открыта.
        amount: f32,
        /// Куда едет: открываться или закрываться.
        opening: bool,
    },
    /// Лента (9.18): скорость груза, когда включена.
    Belt {
        velocity: Vec3,
        on: bool,
    },
    /// Мотор (9.18): где стоит, градусы в секунду и нынешний поворот.
    Motor {
        home: Vec3,
        spin: Vec3,
        turn: Vec3,
        on: bool,
    },
}

/// Предмет-деталь логики: номер предмета, тело, что это.
#[derive(Clone, Debug)]
struct Part {
    object: usize,
    name: String,
    turn: [f32; 3],
    id: BodyId3,
    kind: PartKind,
}

impl Part {
    /// Место и поворот для кадра — у тех, кто двигается (дверь, мотор).
    fn place(&self) -> Option<(Vec3, [f32; 3])> {
        match self.kind {
            PartKind::Door {
                home, by, amount, ..
            } => Some((home + by * amount, self.turn)),
            PartKind::Motor { home, turn, .. } => Some((home, turn.to_array())),
            PartKind::Button { .. } | PartKind::Belt { .. } => None,
        }
    }

    /// Состояние для подписи отладочного показа.
    fn state(&self) -> &'static str {
        match self.kind {
            PartKind::Button { pressed: true, .. } => "нажата",
            PartKind::Button { .. } => "отпущена",
            PartKind::Door { amount, .. } if amount >= 1.0 => "открыта",
            PartKind::Door { amount, .. } if amount <= 0.0 => "закрыта",
            PartKind::Door { opening: true, .. } => "открывается",
            PartKind::Door { .. } => "закрывается",
            PartKind::Belt { on: true, .. } => "едет",
            PartKind::Belt { .. } => "стоит",
            PartKind::Motor { on: true, .. } => "крутится",
            PartKind::Motor { .. } => "стоит",
        }
    }

    fn moving(&self) -> bool {
        match self.kind {
            PartKind::Door {
                amount, opening, ..
            } => (opening && amount < 1.0) || (!opening && amount > 0.0),
            PartKind::Motor { spin, on, .. } => on && spin != Vec3::ZERO,
            PartKind::Button { .. } | PartKind::Belt { .. } => false,
        }
    }
}

/// Сигнал детали логики 3D: имя предмета и что случилось (для подсказок и проверок).
#[derive(Clone, Debug, PartialEq)]
pub struct Event3 {
    pub name: String,
    pub signal: Signal3,
}

/// Сколько секунд провод светится после сигнала в отладочном показе (9.19).
pub const WIRE_FLASH: f32 = 1.0;

/// Отладочный показ сцены «3D» (9.19): отрезки физики и проводов, подписи деталей.
#[derive(Clone, Debug, Default)]
pub struct SpaceDebug {
    pub lines: DebugLines<Line3>,
    /// Над деталью логики: где (м) и что написать — имя и состояние.
    pub labels: Vec<([f32; 3], String)>,
}

/// Как далеко дотягивается E (9.17б), м от глаз.
pub const REACH: f32 = 2.5;

/// Вода в точке: текущая (10.20), иначе с волнами (10.19) в момент `time`.
fn water_at(
    flow: Option<&crate::space_flow::Flow>,
    sea: Option<&reyvec_terrain::Sea>,
    time: f32,
    at: [f32; 3],
) -> Option<(f32, [f32; 3])> {
    if let Some(s) = flow.and_then(|f| f.sample(at)) {
        return Some((s.surface, s.flow));
    }
    let top = sea?.height(at[0], at[2], time, 0.0);
    (at[1] < top).then_some((top, [0.0; 3]))
}

/// Через сколько шагов воды собирать её карту для лучей.
const FLOW_EVERY: u32 = 2;

impl SpacePhysics {
    /// Физика сцены, если в ней есть предметы с `body`; без них — `None`.
    pub fn new(scene: &SpaceScene) -> Result<Option<Self>, String> {
        if !scene.has_bodies()
            && scene.flow().is_none()
            && scene.terrain_rays().and_then(|r| r.sea()).is_none()
        {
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
            parts: Vec::new(),
            wires: Vec::new(),
            pending: Vec::new(),
            scripts: None,
            flash: Vec::new(),
            events: Vec::new(),
            fixed: 0,
            meshes: 0,
            ground_keys: Vec::new(),
            terrain: None,
            terrain_edits: Vec::new(),
            flow: None,
            flow_surface: None,
            flow_steps: 0,
            sea: scene.terrain_rays().and_then(|r| r.sea()),
            water_time: 0.0,
        };
        for (i, o) in scene.objects().iter().enumerate() {
            let here = |e: String| format!("{}: {e}", label(o, i));
            let at = Vec3::from(o.at);
            let rot = quat(o.turn);
            if let Some(b) = o.body {
                let (shape, local_at, local_rot) = body_shape(&o.shape).map_err(here)?;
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
                if let Some(h) = o.hinge {
                    out.world
                        .add_hinge(id, (at + Vec3::from(h.at)).to_array(), h.axis)
                        .map_err(here)?;
                }
                out.bodies.push((i, id));
                continue;
            }
            if o.button.is_some() || o.door.is_some() || o.belt.is_some() || o.motor.is_some() {
                let (shape, local_at, local_rot) = body_shape(&o.shape).map_err(here)?;
                let door = o.door.map(|d| (d, Vec3::from(d.by)));
                let start = match door {
                    Some((d, by)) if d.open => at + by,
                    _ => at,
                };
                let id = out
                    .world
                    .add_part(
                        &shape,
                        (local_at.to_array(), xyzw(local_rot)),
                        start.to_array(),
                        xyzw(rot),
                        door.is_some() || o.motor.is_some(),
                    )
                    .map_err(here)?;
                let kind = if let Some(b) = o.button {
                    PartKind::Button {
                        mode: b.mode,
                        pressed: false,
                    }
                } else if let Some((d, by)) = door {
                    PartKind::Door {
                        home: at,
                        by,
                        time: d.time,
                        amount: if d.open { 1.0 } else { 0.0 },
                        opening: d.open,
                    }
                } else if let Some(b) = o.belt {
                    let dir = Vec3::new(b.dir[0], 0.0, b.dir[2]).normalize_or_zero();
                    let velocity = dir * b.speed;
                    if b.on {
                        out.world.set_belt(id, velocity.to_array());
                    }
                    PartKind::Belt { velocity, on: b.on }
                } else if let Some(m) = o.motor {
                    PartKind::Motor {
                        home: at,
                        spin: Vec3::from(m.spin),
                        turn: Vec3::from(o.turn),
                        on: m.on,
                    }
                } else {
                    unreachable!()
                };
                out.parts.push(Part {
                    object: i,
                    name: o.name.clone(),
                    turn: o.turn,
                    id,
                    kind,
                });
                continue;
            }
            // Предмет со скриптом (10.4) скрипт может двигать: для физики он, как и
            // движущиеся по файлу, пустое место.
            let moving = o.bob.period != 0.0
                || o.circle.period != 0.0
                || o.spin != [0.0; 3]
                || o.script.is_some();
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
        // Земля картой высот (10.16): кусок — неподвижная карта высот Rapier.
        if let Some(map) = scene.terrain() {
            let [cx, cz] = map.chunks();
            for j in 0..cz {
                for i in 0..cx {
                    out.set_ground_chunk(map, i, j)?;
                }
            }
            out.terrain = Some(map.clone());
            if let Some((desc, material, sea)) = scene.flow() {
                let mut flow = crate::space_flow::Flow::new(desc, map, material, sea)?;
                out.flow_surface = Some(flow.surface());
                out.flow = Some(flow);
            }
        }
        out.scripts = scripts::ScriptSys::new(scene, &out);
        // Провода: от детали к двери, ленте, мотору или скрипту (имена проверил файл).
        for (k, part) in out.parts.iter().enumerate() {
            for w in &scene.objects()[part.object].wires {
                let target = if w.action == Wire3Action::Signal {
                    out.scripts
                        .as_ref()
                        .and_then(|s| s.by_name(&w.to))
                        .map(Target::Script)
                } else {
                    out.parts
                        .iter()
                        .position(|p| p.name == w.to)
                        .map(Target::Part)
                };
                if let Some(t) = target {
                    out.wires.push((k, w.on, t, w.action, w.after));
                }
            }
        }
        Ok(out)
    }

    /// Логика кадра (9.17б): плиты, отложенные провода, двери.
    fn logic(&mut self, dt: f32) {
        for f in &mut self.flash {
            *f = (*f - dt).max(0.0);
        }
        for k in 0..self.parts.len() {
            if let PartKind::Button {
                mode: Button3Mode::Plate,
                pressed,
            } = self.parts[k].kind
            {
                let on = self.world.anything_on(self.parts[k].id);
                if on != pressed {
                    self.parts[k].kind = PartKind::Button {
                        mode: Button3Mode::Plate,
                        pressed: on,
                    };
                    self.signal(
                        k,
                        if on {
                            Signal3::Pressed
                        } else {
                            Signal3::Released
                        },
                    );
                }
            }
        }
        let mut due = Vec::new();
        self.pending
            .retain_mut(|(left, target, action, from, signal)| {
                *left -= dt;
                if *left <= 0.0 {
                    due.push((*target, *action, *from, *signal));
                    false
                } else {
                    true
                }
            });
        for (target, action, from, signal) in due {
            self.act(target, action, from, signal);
        }
        for part in &mut self.parts {
            if let PartKind::Motor {
                home,
                spin,
                turn,
                on: true,
            } = &mut part.kind
                && *spin != Vec3::ZERO
            {
                // Градусы держим в пределах круга: за долгую игру не растут.
                *turn = (*turn + *spin * dt).map(|a| a.rem_euclid(360.0));
                let (at, t) = (*home, *turn);
                self.world
                    .move_kinematic_turned(part.id, at.to_array(), xyzw(quat(t.to_array())));
            }
        }
        for k in 0..self.parts.len() {
            let part = &mut self.parts[k];
            let PartKind::Door {
                time,
                amount,
                opening,
                ..
            } = &mut part.kind
            else {
                continue;
            };
            let was = *amount;
            let step = dt / time.max(1e-3);
            *amount = if *opening {
                (*amount + step).min(1.0)
            } else {
                (*amount - step).max(0.0)
            };
            if *amount == was {
                continue;
            }
            let done = match (*opening, *amount) {
                (true, a) if a >= 1.0 => Some(Signal3::Opened),
                (false, a) if a <= 0.0 => Some(Signal3::Closed),
                _ => None,
            };
            if let Some((at, _)) = part.place() {
                let id = part.id;
                self.world.move_kinematic(id, at.to_array());
            }
            if let Some(signal) = done {
                self.signal(k, signal);
            }
        }
        self.run_scripts(dt);
    }

    /// Деталь `k` подала сигнал: провода с него.
    fn signal(&mut self, k: usize, signal: Signal3) {
        self.events.push(Event3 {
            name: self.parts[k].name.clone(),
            signal,
        });
        self.flash.resize(self.wires.len(), 0.0);
        let wires: Vec<_> = self
            .wires
            .iter()
            .enumerate()
            .filter(|(_, w)| w.0 == k && w.1 == signal)
            .map(|(n, w)| (n, w.2, w.3, w.4))
            .collect();
        for (n, target, action, after) in wires {
            self.flash[n] = WIRE_FLASH;
            if after > 0.0 {
                self.pending.push((after, target, action, k, signal));
            } else {
                self.act(target, action, k, signal);
            }
        }
    }

    /// Провод делает `action` с деталью или скриптом `target`.
    fn act(&mut self, target: Target, action: Wire3Action, from: usize, signal: Signal3) {
        let target = match target {
            Target::Part(k) => k,
            Target::Script(k) => {
                let from = self.parts[from].name.clone();
                if let Some(s) = self.scripts.as_mut() {
                    s.send(k, &format!("{signal:?}"), &from);
                }
                return;
            }
        };
        let id = self.parts[target].id;
        let switch = |on: bool| match action {
            Wire3Action::Open | Wire3Action::Start => true,
            Wire3Action::Close | Wire3Action::Stop => false,
            // Других действий в объёме нет: их не принимает чтение файла.
            _ => !on,
        };
        match &mut self.parts[target].kind {
            PartKind::Door { opening, .. } => *opening = switch(*opening),
            PartKind::Belt { velocity, on } => {
                *on = switch(*on);
                let v = if *on { *velocity } else { Vec3::ZERO };
                self.world.set_belt(id, v.to_array());
            }
            PartKind::Motor { on, .. } => *on = switch(*on),
            PartKind::Button { .. } => {}
        }
    }

    /// E (9.17б): нажать кнопку, на которую смотрят глаза `eye` по `dir`, не дальше
    /// [`REACH`]. Возвращает имя нажатой кнопки; плиту рукой не нажать.
    pub fn press(&mut self, eye: [f32; 3], dir: [f32; 3]) -> Option<String> {
        let (id, _) = self.world.cast_ray(eye, dir, REACH)?;
        let k = self.parts.iter().position(|p| p.id == id)?;
        let PartKind::Button { mode, pressed } = self.parts[k].kind else {
            return None;
        };
        let signal = match mode {
            Button3Mode::Plate => return None,
            Button3Mode::Push => Signal3::Pressed,
            Button3Mode::Switch if pressed => Signal3::Released,
            Button3Mode::Switch => Signal3::Pressed,
        };
        if mode == Button3Mode::Switch {
            self.parts[k].kind = PartKind::Button {
                mode,
                pressed: !pressed,
            };
        }
        self.signal(k, signal);
        Some(self.parts[k].name.clone())
    }

    /// Отладочный показ (9.19): формы тел ближе `radius` к `eye`, касания, человечек,
    /// провода логики (только что сработавший светится [`WIRE_FLASH`] секунд) и
    /// подписи деталей с их состоянием.
    pub fn debug_view(&self, eye: [f32; 3], radius: f32) -> SpaceDebug {
        let mut lines = self.world.debug_lines(eye, radius);
        let at = |k: usize| self.world.place(self.parts[k].id).map(|(p, _)| p);
        for (n, w) in self.wires.iter().enumerate() {
            let to = match w.2 {
                Target::Part(k) => at(k),
                Target::Script(k) => self.scripts.as_ref().and_then(|s| {
                    let object = s.object_of(k)?;
                    Some(self.object_now(object).0.to_array())
                }),
            };
            let (Some(a), Some(b)) = (at(w.0), to) else {
                continue;
            };
            let live = self.flash.get(n).is_some_and(|&f| f > 0.0);
            lines.lines.push(Line3 {
                a,
                b,
                kind: if live {
                    DebugKind::WireLive
                } else {
                    DebugKind::Wire
                },
            });
        }
        let labels = self
            .parts
            .iter()
            .enumerate()
            .filter_map(|(k, p)| {
                let a = at(k)?;
                let near = Vec3::from_array(a).distance(Vec3::from_array(eye)) <= radius;
                near.then(|| {
                    (
                        [a[0], a[1] + 0.25, a[2]],
                        format!("{}: {}", p.name, p.state()),
                    )
                })
            })
            .collect();
        SpaceDebug { lines, labels }
    }

    /// Сигналы деталей с прошлого вызова.
    pub fn take_events(&mut self) -> Vec<Event3> {
        std::mem::take(&mut self.events)
    }

    /// Кусок земли (cx, cz) заново по карте (10.16; правка земли перестраивает только
    /// свои куски).
    pub fn set_ground_chunk(
        &mut self,
        map: &reyvec_terrain::HeightMap,
        cx: usize,
        cz: usize,
    ) -> Result<(), String> {
        let (heights, points, center, size) = map.chunk_field(cx, cz);
        if points[0] < 2 || points[1] < 2 {
            return Ok(());
        }
        let key = cz * map.chunks()[0] + cx;
        let fresh = !self.ground_keys.contains(&key);
        // Вырезы (10.18): вход в пещеру — убранные ячейки, стенки — сетка.
        let cuts = map.chunk_cuts(cx, cz);
        let mut parts = vec![Shape3D::HeightField {
            heights,
            points,
            size,
            holes: cuts.as_ref().map(|c| c.holes.clone()).unwrap_or_default(),
        }];
        if let Some(c) = cuts
            && !c.triangles.is_empty()
        {
            parts.push(Shape3D::Mesh {
                vertices: c
                    .vertices
                    .iter()
                    .map(|v| [v[0] - center[0], v[1], v[2] - center[1]])
                    .collect(),
                triangles: c.triangles,
            });
        }
        self.world
            .set_ground_parts(key, &parts, [center[0], 0.0, center[1]])
            .map_err(|e| format!("земля, кусок ({cx}, {cz}): {e}"))?;
        if fresh {
            self.ground_keys.push(key);
            self.fixed += 1;
        }
        Ok(())
    }

    /// Правка земли (10.17): своя копия карты и задетые куски мира столкновений (тела на
    /// них просыпаются). Возвращает, изменилась ли земля; земли нет — `false`.
    pub fn edit_terrain(&mut self, edit: &reyvec_terrain::TerrainEdit) -> Result<bool, String> {
        let Some(mut map) = self.terrain.take() else {
            return Ok(false);
        };
        let changed = map.apply(edit) > 0;
        let per_row = map.chunks()[0];
        let mut out = Ok(changed);
        for c in map.take_dirty() {
            if let Err(e) = self.set_ground_chunk(&map, c % per_row, c / per_row) {
                out = Err(e);
            }
        }
        if changed && let Some(f) = &mut self.flow {
            f.set_ground(&map);
        }
        self.terrain = Some(map);
        out
    }

    /// Вода в точке (10.22): поверхность над ней и течение — текущая вода, иначе вода с
    /// волнами. `None` — точка не в воде.
    pub fn water_at(&self, at: [f32; 3]) -> Option<(f32, [f32; 3])> {
        water_at(self.flow.as_ref(), self.sea.as_ref(), self.water_time, at)
    }

    /// Вода толкает тела и держит человечка (10.22).
    fn water_step(&mut self, dt: f32) {
        if self.sea.is_none() && self.flow.is_none() {
            return;
        }
        self.water_time += dt;
        let (flow, sea, time) = (self.flow.as_ref(), self.sea.as_ref(), self.water_time);
        let water = |p: [f32; 3]| water_at(flow, sea, time, p);
        self.world.float(&water, dt);
        if let Some(id) = self.walker
            && let Some((feet, _)) = self.world.walker_feet(id)
        {
            let here = water([feet[0], feet[1] + 0.05, feet[2]]);
            self.world
                .set_walker_water(id, here.map(|(top, f)| (top - feet[1], f)));
        }
    }

    /// Текущая вода (10.20), если есть.
    pub fn flow(&self) -> Option<&crate::space_flow::Flow> {
        self.flow.as_ref()
    }

    /// Последняя карта верха текущей воды для лучей.
    pub fn flow_surface(&self) -> Option<std::sync::Arc<reyvec_terrain::TerrainRays>> {
        self.flow_surface.clone()
    }

    /// Правки земли, сделанные скриптами с прошлого вопроса: рисование применяет их к
    /// своей карте.
    pub fn take_terrain_edits(&mut self) -> Vec<reyvec_terrain::TerrainEdit> {
        std::mem::take(&mut self.terrain_edits)
    }

    /// Высота земли над (x, z) по своей копии карты (`None` — земли нет).
    pub fn terrain_height(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain.as_ref().map(|m| m.height(x, z))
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
        self.logic(dt);
        self.water_step(dt);
        let before = self.world.steps();
        let n = self.world.advance(dt);
        self.settle(before / SETTLE_STEPS != self.world.steps() / SETTLE_STEPS);
        if let Some(f) = &mut self.flow {
            f.step(dt);
            // Карта для лучей — через шаг (30 раз в секунду): её сборка — доли
            // миллисекунды на 64 тысячи клеток.
            self.flow_steps += 1;
            if self.flow_steps >= FLOW_EVERY {
                self.flow_steps = 0;
                self.flow_surface = Some(f.surface());
            }
        }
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
            .chain(self.parts.iter().filter_map(|p| {
                let (at, turn) = p.place()?;
                Some(ObjectPlace {
                    object: p.object,
                    at: at.to_array(),
                    turn,
                    still: !p.moving(),
                })
            }))
            .chain(self.scripts.iter().flat_map(|s| s.places()))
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
            scripts: self.scripts.as_ref().map_or(0, |s| s.stats().0),
            script_ms: self.scripts.as_ref().map_or(0.0, |s| s.stats().1),
        }
    }

    /// Ошибки скриптов (10.4), для проверок и панели.
    pub fn script_errors(&self) -> Vec<String> {
        self.scripts.as_ref().map_or_else(Vec::new, |s| s.errors())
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
    /// Предметов со скриптом (10.4) и сглаженное время скриптов за шаг, мс.
    pub scripts: usize,
    pub script_ms: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_space::ObjectPlace;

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

    /// 10.16: земля картой высот твёрдая. Бочки скатываются по склону и лежат на земле,
    /// человечек идёт по холмам, ноги у земли.
    #[test]
    fn barrels_roll_down_the_hills_and_the_walker_climbs_them() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("hills.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let map = s.terrain().unwrap().clone();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().fixed, 16 + 6, "16 кусков земли и 6 предметов");
        let names = ["бочка 1", "бочка 2", "бочка 3"];
        let start: Vec<ObjectPlace> = names.iter().map(|n| place_of(&p, &s, n)).collect();
        for _ in 0..(8 * 60) {
            p.advance(1.0 / 60.0);
        }
        for (name, was) in names.iter().zip(&start) {
            let now = place_of(&p, &s, name);
            let ground = map.height(now.at[0], now.at[2]);
            assert!(
                now.at[1] < was.at[1] - 0.4,
                "«{name}» не скатилась: {was:?} → {now:?}"
            );
            // Лежит на земле: середина над землёй на радиус (с запасом на наклон и кочки).
            assert!(
                (now.at[1] - ground - 0.3).abs() < 0.25,
                "«{name}» не на земле: {now:?}, земля {ground}"
            );
        }
        // Земля физики — та же, что у лучей: луч вниз встречает её на высоте карты, в
        // том числе на стыках кусков (64 м) и посреди ячеек по обе стороны диагонали.
        for (x, z) in [
            (-50.3, 40.7),
            (70.1, -60.2),
            (-0.0, 64.0),
            (64.0, 10.13),
            (33.31, 77.72),
        ] {
            let (_, t) = p
                .world()
                .cast_ray([x, 100.0, z], [0.0, -1.0, 0.0], 200.0)
                .unwrap();
            let h = map.height(x, z);
            assert!(
                (100.0 - t - h).abs() < 2e-3,
                "({x}, {z}): физика {}, карта {h}",
                100.0 - t
            );
        }
        // Человечек: встал над склоном, упал на землю и прошёл 20 м по холмам (в стороне от
        // туннеля 10.18: по z = 10 он заходит в его вход).
        let feet = |p: &SpacePhysics| {
            let (eye, _) = p.walker_eye().unwrap();
            [eye[0], eye[1] - EYE_HEIGHT, eye[2]]
        };
        p.start_walk([-40.0, map.height(-40.0, -10.0) + 3.0, -10.0]);
        for _ in 0..90 {
            p.walk([0.0; 3], false);
            p.advance(1.0 / 60.0);
        }
        let f = feet(&p);
        assert!(
            (f[1] - map.height(f[0], f[2])).abs() < 0.15,
            "не стоит на земле: {f:?}"
        );
        walk_to(&mut p, [-20.0, -10.0], 14.0);
        let f = feet(&p);
        assert!(f[0] > -24.0, "не дошёл: {f:?}");
        assert!(
            (f[1] - map.height(f[0], f[2])).abs() < 0.2,
            "ноги не у земли: {f:?}"
        );
    }

    /// Ручей «Холмов» (10.20): родник льёт, вода стекает вниз по склону; карта для
    /// лучей видит воду над землёй, а правка земли меняет дно воды.
    #[test]
    fn hills_spring_runs_downhill_and_reaches_the_rays() {
        let scene = SpaceScene::parse(include_str!("../../../scenes/3d/hills.ron")).unwrap();
        let mut p = SpacePhysics::new(&scene).unwrap().unwrap();
        let map = scene.terrain().unwrap().clone();
        assert_eq!(p.flow().map(|f| f.wet()), Some(0));
        for _ in 0..300 {
            p.advance(1.0 / 60.0);
        }
        let f = p.flow().unwrap();
        assert!(f.wet() > 20, "мокрых клеток {}", f.wet());
        // Бочки в озере (10.22) держатся у поверхности.
        let i = scene
            .objects()
            .iter()
            .position(|o| o.name == "бочка 4")
            .unwrap();
        let barrel = p.places().into_iter().find(|q| q.object == i).unwrap();
        assert!(
            (barrel.at[1] - 2.5).abs() < 0.5,
            "бочка в озере: {barrel:?}"
        );
        let spring = [-8.0, 40.0];
        let ground = map.height(spring[0], spring[1]);
        let s = f
            .sample([spring[0], ground, spring[1]])
            .expect("вода у родника");
        assert!(s.surface > ground);
        // Лучи: сверху над родником — вода материалом «вода», в стороне — земля.
        let rays = scene.terrain_rays().unwrap();
        let surface = p.flow_surface().unwrap();
        let names = &scene.material_names;
        let down = |x: f32, z: f32| {
            rays.hit_with_water(Some(&surface), [x, 80.0, z], [0.0, -1.0, 0.0], 200.0, 0.0)
                .unwrap()
        };
        let hit = down(spring[0], spring[1]);
        assert_eq!(names[hit.material as usize], "вода");
        assert!(80.0 - hit.t > ground);
        let dry = down(-100.0, -100.0);
        assert_ne!(names[dry.material as usize], "вода");
        // Яма у родника: дно воды опустилось вместе с землёй.
        p.edit_terrain(&reyvec_terrain::TerrainEdit::Crater {
            at: spring,
            radius: 3.0,
            depth: 1.5,
        })
        .unwrap();
        let k = {
            let size = p.flow().unwrap().pipes().size();
            let [ox, oz] = map.origin();
            ((spring[1] - oz).round() as usize) * size[0] + (spring[0] - ox).round() as usize
        };
        let bottom = p.flow().unwrap().pipes().ground()[k];
        assert!(
            (bottom - (ground - 1.5)).abs() < 0.05,
            "дно {bottom}, земля {ground}"
        );
    }

    /// 10.22: лёгкая бочка всплывает и держится у поверхности, тяжёлый камень тонет,
    /// человечек в глубокой воде плывёт — голова над водой.
    #[test]
    fn light_bodies_float_heavy_ones_sink_and_the_walker_swims() {
        let s = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5)), (name: "вода", color: (0.1, 0.3, 0.4))],
                terrain: (
                    land: (chunks: (1, 1), shape: Flat(height: 0.0)),
                    layers: [(material: "м")],
                    water: (level: 3.0, material: "вода", height: 0.05, length: 6.0),
                ),
                objects: [
                    (name: "бочка", material: "м", at: (-5.0, 1.0, 0.0), turn: (0.0, 0.0, 90.0),
                        shape: Cylinder(height: 0.8, radius: 0.3, round: 0.03), body: (density: 400.0)),
                    (name: "камень", material: "м", at: (5.0, 2.5, 0.0),
                        shape: Box(size: (0.4, 0.4, 0.4)), body: (density: 2500.0)),
                ])"#,
        )
        .unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        p.start_walk([0.0, 1.0 + EYE_HEIGHT, 10.0]);
        run(&mut p, 8.0);
        let places = p.places();
        let barrel = places.iter().find(|q| q.object == 0).unwrap();
        let stone = places.iter().find(|q| q.object == 1).unwrap();
        // Бочка (радиус 0,3, плотность 0,4 воды) сидит в воде чуть меньше чем наполовину.
        assert!(
            (barrel.at[1] - 3.0).abs() < 0.2,
            "бочка не у поверхности: {barrel:?}"
        );
        assert!(stone.at[1] < 0.5, "камень не утонул: {stone:?}");
        assert!(p.water_at([0.0, 1.0, 0.0]).is_some());
        assert!(p.water_at([0.0, 4.0, 0.0]).is_none());
        // Человечек всплыл: глаза над водой, но не выпрыгнул из неё.
        let (eye, _) = p.walker_eye().unwrap();
        assert!(eye[1] > 3.0 && eye[1] < 4.0, "глаза {eye:?}");
        // И плывёт, куда велят.
        for _ in 0..120 {
            p.walk([1.6, 0.0, 0.0], false);
            p.advance(1.0 / 60.0);
        }
        let (moved, _) = p.walker_eye().unwrap();
        assert!(moved[0] > 1.0, "не плывёт: {moved:?}");
        assert!(moved[1] > 3.0, "утонул: {moved:?}");
    }

    fn door_room() -> SpaceScene {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("door-room.ron")).unwrap();
        SpaceScene::parse_in(&text, Some(dir)).unwrap()
    }

    fn place_of(p: &SpacePhysics, s: &SpaceScene, name: &str) -> ObjectPlace {
        let i = s.objects().iter().position(|o| o.name == name).unwrap();
        *p.places().iter().find(|q| q.object == i).unwrap()
    }

    fn walk_to(p: &mut SpacePhysics, target: [f32; 2], seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            let (eye, _) = p.walker_eye().unwrap();
            let d = Vec3::new(target[0] - eye[0], 0.0, target[1] - eye[2]);
            let wish = if d.length() > 0.05 {
                d.normalize() * 1.6
            } else {
                Vec3::ZERO
            };
            p.walk(wish.to_array(), false);
            p.advance(1.0 / 60.0);
        }
    }

    /// 9.17б: кнопка открывает дверь, человечек проходит, плита держит вторую дверь,
    /// пока на ней стоят, и закрывает её, когда ушли.
    #[test]
    fn button_opens_the_door_and_the_plate_holds_the_second_one() {
        let s = door_room();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        p.start_walk([0.0, EYE_HEIGHT, 1.2]);
        run(&mut p, 0.5);
        let shut = place_of(&p, &s, "дверь 1");
        assert!(shut.still, "закрытая дверь стоит — в неподвижном");
        // Сквозь закрытую дверь не пройти.
        walk_to(&mut p, [0.0, -1.0], 2.0);
        let (eye, _) = p.walker_eye().unwrap();
        assert!(eye[2] > 0.3, "дверь держит: {eye:?}");
        // Кнопка левее двери на высоте 1,2: смотрим на неё и жмём E.
        let to_button = Vec3::new(-0.95, 1.2, 0.13) - Vec3::from(eye);
        assert_eq!(
            p.press(eye, to_button.to_array()).as_deref(),
            Some("кнопка 1")
        );
        // Мимо кнопки (в стену) — ничего.
        assert_eq!(p.press(eye, [1.0, -0.2, -1.0]), None);
        run(&mut p, 0.4);
        assert!(!place_of(&p, &s, "дверь 1").still, "едет — движется");
        run(&mut p, 0.6);
        let open = place_of(&p, &s, "дверь 1");
        assert!(
            (open.at[0] - 1.22).abs() < 1e-3 && open.still,
            "открыта: {open:?}"
        );
        let events = p.take_events();
        assert!(events.contains(&Event3 {
            name: "кнопка 1".into(),
            signal: Signal3::Pressed
        }));
        assert!(events.contains(&Event3 {
            name: "дверь 1".into(),
            signal: Signal3::Opened
        }));
        // Проходим к плите и встаём на неё: вторая дверь открывается.
        walk_to(&mut p, [0.0, -1.5], 2.0);
        walk_to(&mut p, [-1.6, -2.2], 2.5);
        run(&mut p, 1.0);
        let d2 = place_of(&p, &s, "дверь 2");
        assert!(
            (d2.at[0] + 1.22).abs() < 1e-3,
            "вторая открыта, пока стоим: {d2:?}"
        );
        // Уходим — через полсекунды и ещё 0,6 с хода закрыта.
        walk_to(&mut p, [0.0, -2.5], 2.0);
        run(&mut p, 1.5);
        let d2 = place_of(&p, &s, "дверь 2");
        assert!(d2.at[0].abs() < 1e-3, "закрылась: {d2:?}");
        let events = p.take_events();
        assert!(events.contains(&Event3 {
            name: "плита".into(),
            signal: Signal3::Released
        }));
    }

    #[test]
    fn a_body_on_the_plate_keeps_it_pressed_and_switch_toggles() {
        let s = scene(
            r#"(name: "плита", material: "м", at: (0.0, 0.02, 0.0), shape: Box(size: (0.8, 0.04, 0.8)),
                   button: (mode: Plate), wires: [(on: Pressed, to: "дверь", do: Open), (on: Released, to: "дверь", do: Close)]),
               (name: "ящик", material: "м", at: (0.0, 0.6, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ()),
               (name: "дверь", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)), door: (by: (0.0, 2.0, 0.0), time: 0.5)),
               (name: "свет", material: "м", at: (5.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
                   button: (mode: Switch), wires: [(on: Pressed, to: "дверь", do: Close)])"#,
        );
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        run(&mut p, 2.0);
        assert!(
            (place_of(&p, &s, "дверь").at[1] - 3.0).abs() < 1e-3,
            "ящик на плите"
        );
        // Переключатель: первый E — Pressed (закрыть), второй — Released (провода нет).
        assert_eq!(
            p.press([5.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
            Some("свет")
        );
        assert_eq!(
            p.press([5.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
            Some("свет")
        );
        let e: Vec<Signal3> = p
            .take_events()
            .into_iter()
            .filter(|e| e.name == "свет")
            .map(|e| e.signal)
            .collect();
        assert_eq!(e, vec![Signal3::Pressed, Signal3::Released]);
        // Далеко (3 м) — не дотянуться; плиту рукой не нажать.
        assert_eq!(p.press([5.0, 1.0, 3.5], [0.0, 0.0, -1.0]), None);
        assert_eq!(p.press([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]), None);
    }

    /// 9.18: лента роняет коробки в ящик, кнопка её останавливает, мотор крутит
    /// Скрипты 3D (10.4): кнопка шлёт сигнал сторожу проводом `do: Signal`, сторож
    /// открывает ворота, включает ленту и подбрасывает мячи; метка двигается скриптом;
    /// плита подбрасывает ящик, когда рядом человечек.
    #[test]
    fn tunnel_through_the_hill_has_floor_roof_and_open_entrance() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("hills.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let map = s.terrain().unwrap().clone();
        assert_eq!(map.cuts().len(), 2);
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().fixed, 16 + 6, "куски с вырезами — тоже по телу");
        p.advance(1.0 / 60.0);
        let cast = |p: &SpacePhysics, from: [f32; 3], dir: [f32; 3]| {
            p.world().cast_ray(from, dir, 100.0).map(|(_, t)| t)
        };
        // Над туннелем земля целая: луч сверху — на поверхности карты.
        let top = cast(&p, [0.0, 60.0, 8.0], [0.0, -1.0, 0.0]).unwrap();
        assert!((60.0 - top - map.height(0.0, 8.0)).abs() < 2e-3);
        // В туннеле: пол и свод на радиусе от оси (сетка — с шагом 25 см).
        let axis = 15.5 + (11.5 - 15.5) * 30.0 / 58.0;
        let floor = cast(&p, [0.0, axis, 8.0], [0.0, -1.0, 0.0]).unwrap();
        let roof = cast(&p, [0.0, axis, 8.0], [0.0, 1.0, 0.0]).unwrap();
        assert!((floor - 2.5).abs() < 0.12, "пол {floor}");
        assert!((roof - 2.5).abs() < 0.12, "свод {roof}");
        let wall = cast(&p, [0.0, axis, 8.0], [0.0, 0.0, 1.0]).unwrap();
        assert!((wall - 2.5).abs() < 0.12, "стена {wall}");
        // Вход на западе: сверху луч проходит сквозь убранную поверхность до пола.
        let at = -30.5;
        let ground = map.height(at, 8.0);
        let down = cast(&p, [at, 40.0, 8.0], [0.0, -1.0, 0.0]).unwrap();
        assert!(
            40.0 - down < ground - 1.0,
            "вход открыт: {} против {ground}",
            40.0 - down
        );
        // Грот: под навесом пусто, навес над ним держит.
        let under = cast(&p, [0.0, 17.0, 19.0], [0.0, 1.0, 0.0]).unwrap();
        assert!((under - 2.0).abs() < 0.12, "свод грота {under}");
    }

    #[test]
    fn terrain_edits_rebuild_ground_and_scripts_dig() {
        let dir = std::env::temp_dir().join(format!("reyvec-dig3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("dig.luau"),
            "local done = false\nfunction update(me, hero, dt)\n  if not done then\n    scene.dig(4, 2, 0, 1.5)\n    scene.fill(-4, 2, 0, 1)\n    done = true\n  end\nend\n",
        )
        .unwrap();
        let text = r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            terrain: (land: (chunks: (2, 1), shape: Flat(height: 2.0)), layers: [(material: "м")]),
            objects: [
                (name: "копатель", material: "м", at: (0.0, 6.0, 0.0),
                 shape: Sphere(radius: 0.2), script: "dig.luau"),
                // Мир столкновений шагает, только когда в нём есть тело.
                (name: "мяч", material: "м", at: (30.0, 3.0, 0.0), shape: Sphere(radius: 0.3),
                 body: ()),
            ])"#;
        let s = SpaceScene::parse_in(text, Some(&dir)).unwrap();
        let mut p = SpacePhysics::build(&s).unwrap();
        let down = |p: &SpacePhysics, x: f32, z: f32| {
            let (_, t) = p
                .world()
                .cast_ray([x, 10.0, z], [0.0, -1.0, 0.0], 20.0)
                .unwrap();
            10.0 - t
        };
        // Скрипт: яма шаром и горка; физика их видит, рисованию уходят обе правки.
        run(&mut p, 0.1);
        assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
        let edits = p.take_terrain_edits();
        assert_eq!(edits.len(), 2, "{edits:?}");
        assert!(
            (down(&p, 4.0, 0.0) - 0.5).abs() < 2e-3,
            "{}",
            down(&p, 4.0, 0.0)
        );
        assert!(
            (down(&p, -4.0, 0.0) - 3.0).abs() < 2e-3,
            "{}",
            down(&p, -4.0, 0.0)
        );
        assert_eq!(p.terrain_height(4.0, 0.0), Some(0.5));
        assert!((down(&p, 10.0, 0.0) - 2.0).abs() < 1e-3, "дальше ямы ровно");
        // Правка от рисования: воронка на стыке кусков (x = 0) перестраивает оба.
        let crater = reyvec_terrain::TerrainEdit::Crater {
            at: [0.0, 0.0],
            radius: 2.0,
            depth: 1.0,
        };
        assert_eq!(p.edit_terrain(&crater), Ok(true));
        assert!(
            p.take_terrain_edits().is_empty(),
            "правка рисования назад не идёт"
        );
        for x in [-0.6, 0.0, 0.6] {
            let want = p.terrain_height(x, 0.3).unwrap();
            assert!(want < 1.9);
            assert!((down(&p, x, 0.3) - want).abs() < 2e-3, "x {x}");
        }
        assert_eq!(p.stats().fixed, 2, "куски заменены, а не добавлены");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scripts_drive_the_3d_room() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("script-room.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        run(&mut p, 0.5);
        assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
        assert_eq!(p.stats().scripts, 3);
        // Метка плавает: её место — от скрипта.
        let y0 = place_of(&p, &s, "метка").at[1];
        run(&mut p, 0.4);
        let y1 = place_of(&p, &s, "метка").at[1];
        assert!((y1 - y0).abs() > 1e-3, "метка двигается: {y0} → {y1}");
        // Кнопка: сигнал сторожу. Ворота открываются, мячи взлетают через секунду.
        assert_eq!(
            p.press([3.0, 1.2, -1.0], [1.0, 0.0, 0.0]).as_deref(),
            Some("кнопка")
        );
        let mut top: f32 = 0.0;
        for _ in 0..120 {
            run(&mut p, 1.0 / 60.0);
            top = top.max(place_of(&p, &s, "мяч 1").at[1]);
        }
        assert!(
            place_of(&p, &s, "ворота").at[0] > 1.3,
            "ворота открыты: {:?}",
            place_of(&p, &s, "ворота").at
        );
        assert!(top > 1.0, "мяч подбросило: выше всего {top}");
        let m = place_of(&p, &s, "метка").at[1];
        assert!(m < 1.75, "метка опустилась у открытых ворот: {m}");
        // Плита: человечек встаёт рядом — ящик взлетает.
        p.start_walk([-2.2, 1.62, -1.0]);
        let mut crate_top: f32 = 0.0;
        for _ in 0..90 {
            run(&mut p, 1.0 / 60.0);
            crate_top = crate_top.max(place_of(&p, &s, "ящик").at[1]);
        }
        assert!(
            crate_top > 0.6,
            "ящик подбросило: выше всего {crate_top}, ошибки {:?}, человечек {:?}",
            p.script_errors(),
            p.walker_eye()
        );
        assert!(p.script_errors().is_empty(), "{:?}", p.script_errors());
    }

    /// Нагрузка 3D (10.3): 300 тел падают в яму, мешалки ворошат кучу — тела не
    /// засыпают, никто не вылетает сквозь пол и борта.
    #[test]
    fn stress_pit_keeps_300_bodies_moving() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("physics-stress.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        assert_eq!(p.stats().bodies, 300);
        run(&mut p, 10.0);
        let st = p.stats();
        assert!(
            st.awake >= 150,
            "мешалки держат кучу в движении: не спят {}",
            st.awake
        );
        let bodies: Vec<usize> = s
            .objects()
            .iter()
            .enumerate()
            .filter(|(_, o)| o.body.is_some())
            .map(|(k, _)| k)
            .collect();
        for q in p.places().iter().filter(|q| bodies.contains(&q.object)) {
            assert!(q.at[1] > 0.0, "тело под полом: {:?}", q.at);
            assert!(
                q.at[0].abs() < 4.2 && q.at[2].abs() < 4.2,
                "тело вылетело из ямы: {:?}",
                q.at
            );
        }
        eprintln!(
            "нагрузка 3D: не спят {}, шаг {:.2} мс",
            st.awake, st.step_ms
        );
    }

    /// мешалку, калитка поворачивается на петлях.
    #[test]
    fn conveyor_drops_boxes_into_the_crate() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("conveyor.ron")).unwrap();
        let s = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        let boxes: Vec<usize> = (1..=8)
            .map(|k| {
                s.objects()
                    .iter()
                    .position(|o| o.name == format!("коробка {k}"))
                    .unwrap()
            })
            .collect();
        let in_crate = |p: &SpacePhysics| {
            boxes
                .iter()
                .filter(|&&o| {
                    let at = p.places().iter().find(|q| q.object == o).unwrap().at;
                    (2.05..3.8).contains(&at[0]) && at[2].abs() < 0.55 && at[1] < 0.7
                })
                .count()
        };
        // Кнопка: стоп. За 2 с коробки не сдвигаются.
        run(&mut p, 1.0);
        let before = place_of(&p, &s, "коробка 8").at[0];
        assert_eq!(
            p.press([-3.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
            Some("кнопка ленты")
        );
        run(&mut p, 2.0);
        let stopped = place_of(&p, &s, "коробка 8").at[0];
        assert!(
            (stopped - before).abs() < 0.15,
            "лента стоит (доезжает по инерции): {before} → {stopped}"
        );
        // Ещё раз — поехала: за 10 с все коробки в ящике.
        p.press([-3.0, 1.0, 2.0], [0.0, 0.0, -1.0]);
        let turn0 = place_of(&p, &s, "мешалка").turn;
        run(&mut p, 10.0);
        let n = in_crate(&p);
        assert!(n >= 7, "в ящике {n} из 8");
        // Мешалка крутится (движущаяся), мячи разлетелись.
        let mixer = place_of(&p, &s, "мешалка");
        assert!(!mixer.still);
        assert!(
            (mixer.turn[1] - turn0[1]).abs() > 1.0,
            "{turn0:?} → {mixer:?}"
        );
        // Калитка: толкнули сбоку — повернулась, но петли на месте.
        let gate = s
            .objects()
            .iter()
            .position(|o| o.name == "калитка")
            .unwrap();
        let k = p.bodies.iter().position(|&(o, _)| o == gate).unwrap();
        let id = p.bodies[k].1;
        p.blast([-1.8, 0.6, -1.0], 1.5, 4.0);
        run(&mut p, 1.5);
        let at = p.world.place(id).unwrap().0;
        let hinge = Vec3::new(-2.4, 0.56, -1.6);
        let d = Vec3::new(at[0], 0.56, at[2]).distance(hinge);
        assert!((d - 0.4).abs() < 0.05, "держится на петлях: {at:?}");
        assert!(
            Vec3::from(at).distance(Vec3::new(-2.0, 0.56, -1.6)) > 0.1,
            "повернулась: {at:?}"
        );
    }

    #[test]
    fn wire_mistakes_are_named() {
        let head = r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (0.5, 0.5, 0.5))], objects: ["#;
        let bad = |objects: &str| SpaceScene::parse(&format!("{head}{objects}])")).unwrap_err();
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "нет", do: Open)])"#,
        );
        assert!(e.contains("такого предмета нет"), "{e}");
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Open)])"#,
        );
        assert!(e.contains("это не дверь"), "{e}");
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), wires: [(on: Pressed, to: "к", do: Open)])"#,
        );
        assert!(e.contains("нет button"), "{e}");
        let e =
            bad(r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), door: (), body: ())"#);
        assert!(e.contains("не бывает телом"), "{e}");
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Signal)])"#,
        );
        assert!(e.contains("нет скрипта"), "{e}");
        // Слова логики общие с 2D (С.0), но объём пока умеет не все.
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Touched, to: "к", do: Open)])"#,
        );
        assert!(e.contains("в 3D пока есть Pressed"), "{e}");
        let e = bad(
            r#"(name: "к", material: "м", shape: Sphere(radius: 0.1), button: (), wires: [(on: Pressed, to: "к", do: Hide)])"#,
        );
        assert!(e.contains("в 3D пока есть Open"), "{e}");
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

    #[test]
    fn debug_view_lights_the_wire_and_names_states() {
        let s = scene(
            r#"(name: "свет", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
                   button: (mode: Switch), wires: [(on: Pressed, to: "дверь", do: Open)]),
               (name: "дверь", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)), door: (by: (0.0, 2.0, 0.0), time: 0.5)),
               (name: "ящик", material: "м", at: (1.0, 0.5, 0.0), shape: Box(size: (0.3, 0.3, 0.3)), body: ())"#,
        );
        let mut p = SpacePhysics::new(&s).unwrap().unwrap();
        run(&mut p, 0.1);
        let eye = [0.0, 1.0, 2.0];
        let v = p.debug_view(eye, 20.0);
        assert_eq!(v.lines.count(DebugKind::Wire), 1, "провод молчит");
        assert_eq!(v.lines.count(DebugKind::WireLive), 0);
        assert!(v.lines.count(DebugKind::Moving) + v.lines.count(DebugKind::Asleep) >= 12);
        assert!(v.lines.count(DebugKind::Kinematic) >= 12, "дверь");
        assert!(
            v.labels.iter().any(|(_, t)| t == "дверь: закрыта"),
            "{:?}",
            v.labels
        );
        assert!(v.labels.iter().any(|(_, t)| t == "свет: отпущена"));
        assert_eq!(p.press(eye, [0.0, 0.0, -1.0]).as_deref(), Some("свет"));
        run(&mut p, 0.1);
        let v = p.debug_view(eye, 20.0);
        assert_eq!(v.lines.count(DebugKind::WireLive), 1, "сигнал прошёл");
        assert!(
            v.labels.iter().any(|(_, t)| t == "дверь: открывается"),
            "{:?}",
            v.labels
        );
        assert!(v.labels.iter().any(|(_, t)| t == "свет: нажата"));
        // Через секунду провод гаснет.
        run(&mut p, 1.2);
        let v = p.debug_view(eye, 20.0);
        assert_eq!(v.lines.count(DebugKind::WireLive), 0);
        assert!(v.labels.iter().any(|(_, t)| t == "дверь: открыта"));
    }
}
