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

use glam::{Mat3, Quat, Vec3};
use reyvec_frame::{Signal, WireAction};
use reyvec_game::physics3d::{Body3D, BodyId3, Physics3D, Shape3D, WalkerId, WalkerSize};
use reyvec_sdf::Shape3;
use reyvec_sdf::shape_mesh::MeshSettings;
use reyvec_space::space_file::MeshSolidShape;
use reyvec_space::{ObjectPlace, SpaceScene};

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
/// Больше точек на одну оболочку модели из файла не берётся (С.9п): у «Оболочки» всей
/// модели их сотни тысяч, а форма от каждой сотой почти не меняется.
const MODEL_HULL_POINTS: usize = 4096;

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
    /// Предмет файла → его неподвижные части мира (у формы из простых частей их
    /// несколько): по ним `scene.hide` убирает предмет из мира (С.6).
    fixed_of: Vec<(usize, BodyId3)>,
    /// Спрятан ли предмет скриптом (С.6), по номеру в файле.
    hidden: Vec<bool>,
    /// Части уровня с подгрузкой (Ур.13б) и есть ли каждая сейчас в игре.
    streams: Vec<(reyvec_space::StreamPart, bool)>,
    /// Предмет вне игры: его часть далеко от героя (Ур.13б). По номеру в файле.
    out_far: Vec<bool>,
    /// Лампа вне игры (Ур.13б).
    far_lamps: Vec<bool>,
    /// Номер формы шарика каждой лампы в кадре.
    bulb_shapes: Vec<Option<usize>>,
    /// Тело улеглось: рисование держит его неподвижным (9.16). По номеру в `bodies`.
    settled: Vec<bool>,
    /// Сколько раз набор улёгшихся менялся (столько пересборок готового у рисования).
    changes: u64,
    /// Человечек, если ходим (9.17).
    walker: Option<WalkerId>,
    /// Предмет-тело героя от третьего лица (Жн.23): едет за человечком, в мире
    /// столкновений его нет.
    hero_body: Option<usize>,
    /// Куда герой смотрит (по последнему движению), радианы вокруг Y.
    heading: f32,
    /// Руки и ноги героя (Жн.25): предмет и как он качается.
    hero_limbs: Vec<(usize, reyvec_space::Limb3Entry)>,
    /// Герой-модель со скелетом (Жн.25): модель и её анимации.
    hero_model: Option<HeroModel>,
    /// Сколько секунд мир шагает: часы анимаций героя-модели.
    clock: f32,
    /// Переход анимаций героя-модели (Жн.25).
    hero_anim: HeroAnim,
    /// Фаза шага героя, радианы; скорость прошлого шага, м/с; где были ноги.
    stride: f32,
    stride_speed: f32,
    last_feet: Option<Vec3>,
    /// Рост и умения человечка: у героя от третьего лица он лазает (Жн.24).
    walker_size: WalkerSize,
    /// Умения героя из файла (Жн.24): что закрыто и чего сколько, когда открыто.
    hero_abilities: Option<HeroAbilities>,
    /// Удар героя (Жн.16 в 3D): урон и длина, м — из оружия `hero.weapon` или как есть.
    weapon: (u32, f32),
    /// Память игры, когда скриптов в сцене нет.
    own_memory: reyvec_script::SharedProgress,
    /// Лестницы (Жн.24): коробки предметов с меткой «лестница», низ и верх.
    ladders: Vec<(Vec3, Vec3)>,
    /// Враги и NPC объёма (Жн.26) и сетка, по которой они ходят (строится после
    /// первого шага: до него лучи мира не видят).
    npcs: Vec<Npc>,
    /// Враги арен, которые ждут своей волны (Жн.17 в 3D).
    sleepers: Vec<Npc>,
    /// Арены (Жн.17 в 3D).
    arenas: Vec<arena::Arena>,
    /// Зоны объёма: финиш, флажки, ловушки и просто зоны с проводами.
    zones: Vec<zones::Zone>,
    nav: Option<crate::nav3d::NavGrid>,
    /// Где предметы сцены (без плоскостей): по ним границы сетки навигации.
    nav_bounds: Option<([f32; 2], [f32; 2], f32)>,
    /// Удар героя (Жн.16 в 3D): сколько секунд ему ещё идти.
    strike: f32,
    /// «Места» объёма (Жн.5 в 3D): имя предмета, где стоит, что делать; `None` —
    /// место с `once` уже использовано.
    spots: Vec<(String, Vec3, Option<reyvec_space::Spot3Entry>)>,
    /// Здоровье героя: сейчас, полное (0 — неуязвим), где он встаёт снова, и сколько
    /// секунд его не бьют после удара.
    hero_health: (u32, u32),
    hero_home: [f32; 3],
    hero_safe: f32,
    /// Кнопки и двери (9.17б).
    parts: Vec<Part>,
    /// Провода: от предмета (номер в файле), на сигнал, куда, что сделать, через сколько
    /// секунд.
    wires: Vec<(usize, Signal, Target, WireAction, f32)>,
    /// Отложенные провода: сколько осталось секунд, к детали, что сделать.
    /// Отложенные провода: сколько осталось секунд, куда, что сделать, от какой детали
    /// и на какой сигнал (для скрипта).
    pending: Vec<(f32, Target, WireAction, usize, Signal)>,
    /// Провода за границу объёма (С.2): часть мира и имя предмета в ней, по номеру в
    /// [`Target::Far`].
    far: Vec<(String, String)>,
    /// Ящик объёма на почте частей мира (С.2); `None` — объём играет один.
    mail: Option<crate::bridge::Mailbox>,
    /// Связи деталей с сюжетом (С.2в).
    story_links: Vec<parts::StoryLink3>,
    /// Имена предметов файла по номеру (для сохранения, С.2г).
    names: Vec<String>,
    /// Свой сюжет (папка `story/` рядом со сценой или выше), когда объём играет без
    /// листа. С листом объём берёт сюжет листа с почты.
    own_story: Option<reyvec_script::SharedStory>,
    /// Скрипты Luau предметов (10.4); `None` — в сцене их нет.
    scripts: Option<scripts::ScriptSys>,
    events: Vec<Event3>,
    /// Звуки из скриптов (С.6в, `scene.sound`), ещё не взятые программой.
    cues: Vec<crate::GameEvent>,
    /// Запасы тел образцов (С.6г) и возраст каждой копии, с (`None` — свободна).
    pools: Vec<(reyvec_space::SpawnPool, Vec<Option<f32>>)>,
    /// Тряска камеры из скрипта (С.6в): размах (м), на сколько секунд и сколько осталось.
    shake: [f32; 3],
    /// Камера уровня, которую включил скрипт (Кам.1, `scene.camera`): имя и время
    /// перехода (`None` — как у камеры). `None` — решает зона или камера героя.
    shot: Option<(String, Option<f32>)>,
    /// Акустика от скрипта (`scene.acoustics`, Зф.2); `None` — как в файле сцены.
    acoustics: Option<reyvec_frame::Acoustics>,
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
    /// Сетки блоков сцены (Кб.8): своя копия, их твёрдые тела в мире и правки для
    /// рисования.
    blocks: reyvec_space::block_world::BlockWorld,
    block_bodies: Vec<BodyId3>,
    block_edits: Vec<reyvec_space::block_world::BlockEdit>,
    /// Следы из скриптов (Мт.8/9), ещё не отданные рисованию.
    marks: Vec<reyvec_space::SpaceMark>,
    /// Текущая вода над землёй (10.20) и её последняя карта для лучей.
    flow: Option<crate::space_flow::Flow>,
    flow_surface: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
    /// Шагов воды с прошлой карты для лучей.
    flow_steps: u32,
    /// Вода с волнами (10.19) — для плавучести (10.22) — и её часы, с.
    sea: Option<reyvec_terrain::Sea>,
    water_time: f32,
    /// Лист в объёме (С.3): ему уходит сечение, и номер неподвижного мира, с которого
    /// оно нарезано.
    sheet: Option<SheetSide>,
}

/// Масса героя листа в объёме, кг (С.3в): ею он толкает тела 3D.
pub const SHEET_HERO_MASS: f32 = 70.0;
/// Толщина пластины героя листа в объёме (поперёк листа), м: тела, которые лист режет
/// хоть краем, её задевают.
pub const SHEET_PLATE_DEPTH: f32 = 0.6;
/// На столько (м) пластина больше героя: упавшее на неё тело при ударе вдавливается на
/// несколько сантиметров (касания Rapier мягкие), но в прямоугольник героя не входит и
/// не сталкивает его. Цена — лежащее на герое висит над ним на 8 см (2 см листа).
const SHEET_PLATE_MARGIN: f32 = 0.08;
/// Дальше этого (м) за шаг пластина не едет, а переставляется.
const SHEET_PLATE_JUMP: f32 = 0.5;

/// Сторона объёма в связи с листом (С.3).
struct SheetSide {
    link: crate::SheetLink,
    sheet: reyvec_frame::Sheet,
    /// Номер места листа в связи, для которого взят `sheet` (С.7г).
    place: u64,
    /// Номер неподвижного мира, с которого нарезано сечение.
    version: u64,
    /// Пластины героев листа (С.3в), по героям.
    plates: Vec<(BodyId3, [f32; 3])>,
    /// Кусок сечения → его тело (куда идут толчки героя).
    bodies: std::collections::HashMap<u64, BodyId3>,
}

/// Урон и длина удара героя 3D (Жн.16): строка `hero.weapon` таблицы предметов
/// проекта, её `uron` и `dlina`; нет оружия или столбца — 1 и [`STRIKE_REACH`].
fn hero_weapon(scene: &SpaceScene) -> (u32, f32) {
    let base = (1, STRIKE_REACH);
    let Some(id) = scene
        .hero
        .as_ref()
        .map(|h| h.weapon.trim())
        .filter(|w| !w.is_empty())
    else {
        return base;
    };
    let items = scene
        .dir
        .as_deref()
        .map(crate::project_items)
        .unwrap_or_default();
    let Some(w) = items.iter().find(|i| i.id == id).and_then(|i| i.weapon) else {
        tracing::warn!("Герой 3D: оружия «{id}» нет в таблице предметов");
        return base;
    };
    (
        if w.damage > 0 { w.damage } else { base.0 },
        if w.reach > 0.0 {
            w.reach as f32
        } else {
            base.1
        },
    )
}

/// Умения героя 3D (Жн.24): сколько чего у него в файле и что закрыто до памяти игры.
#[derive(Clone, Debug)]
struct HeroAbilities {
    ledge: f32,
    air_jumps: u32,
    dash: f32,
    locked: Vec<String>,
}

impl HeroAbilities {
    /// Уступ и прыжки в воздухе сейчас: закрытое — 0, уровни прыжка в воздухе выше
    /// первого — ещё прыжок (как `abilities::upgrade` у героя 2D).
    fn limits(&self, memory: &reyvec_script::Progress) -> (f32, u32) {
        let shut = |name: &str| {
            self.locked.iter().any(|l| l == name) && !crate::abilities::unlocked(memory, name)
        };
        let ledge = if shut("ledge") { 0.0 } else { self.ledge };
        let air = if shut("double_jump") || self.air_jumps == 0 {
            0
        } else {
            self.air_jumps + crate::abilities::level(memory, "double_jump").saturating_sub(1)
        };
        (ledge, air)
    }

    /// Длина рывка сейчас, секунды: закрыт — 0; уровни выше первого — длиннее, как
    /// `abilities::upgrade` у героя 2D.
    fn dash(&self, memory: &reyvec_script::Progress) -> f32 {
        let shut =
            self.locked.iter().any(|l| l == "dash") && !crate::abilities::unlocked(memory, "dash");
        if shut || self.dash <= 0.0 {
            return 0.0;
        }
        let up = crate::abilities::level(memory, "dash").saturating_sub(1) as f32;
        self.dash * (1.0 + crate::abilities::DASH_PER_LEVEL as f32 * up)
    }
}

#[path = "space_parts.rs"]
mod parts;
#[path = "space_shapes.rs"]
mod shapes;

#[path = "space_scripts.rs"]
mod scripts;

#[path = "space_save.rs"]
mod save;

#[path = "space_arena.rs"]
mod arena;

#[path = "space_zones.rs"]
mod zones;

#[path = "space_dug.rs"]
mod dug;
pub use save::{Body3State, Part3State, SpaceSave};

pub use parts::{Event3, REACH, SpaceDebug, WIRE_FLASH};
use parts::{Part, PartKind, Target};
use shapes::*;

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

/// Имя героя в сигналах (удар врага — `Touched`, здоровье кончилось — `Broken`).
pub const HERO_NAME: &str = "герой";
/// Имя в событиях 3D, когда герой дошёл до зоны-финиша: уровень пройден.
pub const LEVEL_DONE: &str = "уровень пройден";
/// Сколько секунд героя не бьют после удара.
const HERO_SAFE: f32 = 1.0;

/// Удар героя 3D: сколько секунд идёт, как далеко достаёт, м.
pub const STRIKE_TIME: f32 = 0.3;
pub const STRIKE_REACH: f32 = 1.8;
/// Сколько секунд и как быстро (м/с) пятится задетый.
const STAGGER_TIME: f32 = 0.35;
const KNOCK_SPEED: f32 = 4.0;

/// У лестницы ли ступни `feet` тела радиуса `radius` (Жн.24): ниже её верха, капсула
/// касается коробки.
fn at_ladder(ladders: &[(Vec3, Vec3)], feet: [f32; 3], radius: f32) -> bool {
    let r = radius + 0.15;
    ladders.iter().any(|(lo, hi)| {
        feet[0] > lo.x - r
            && feet[0] < hi.x + r
            && feet[2] > lo.z - r
            && feet[2] < hi.z + r
            && feet[1] > lo.y - 0.3
            && feet[1] < hi.y - 0.05
    })
}

/// Враг или NPC объёма (Жн.26).
struct Npc {
    name: String,
    /// Сколько ударов ещё выдержит.
    health: u32,
    /// Отброс после удара: секунды и скорость.
    stagger: f32,
    knock: Vec3,
    object: usize,
    /// Где стоит в файле: здесь просыпается на арене (Жн.17 в 3D).
    home: [f32; 3],
    walker: WalkerId,
    entry: reyvec_space::Npc3Entry,
    /// Точки пути по сетке; ближайшая — первая.
    path: Vec<Vec3>,
    /// Через сколько секунд пересчитать путь.
    repath: f32,
    heading: f32,
    /// Номер точки обхода.
    patrol: usize,
}

impl Npc {
    /// Куда идти сейчас; `None` — стоять.
    fn goal(&mut self, feet: Vec3, hero: Option<Vec3>) -> Option<Vec3> {
        use reyvec_space::Npc3Act;
        let e = &self.entry;
        match e.act {
            Npc3Act::Follow => {
                let h = hero?;
                let d = (h - feet).with_y(0.0).length();
                (d < e.sees && d > e.keep).then_some(h)
            }
            Npc3Act::Flee => {
                let h = hero?;
                let away = (feet - h).with_y(0.0);
                (away.length() < e.sees)
                    .then(|| feet + away.normalize_or(Vec3::X) * (e.sees - away.length() + 1.0))
            }
            Npc3Act::Patrol => {
                if e.points.is_empty() {
                    return None;
                }
                let p = Vec3::from(e.points[self.patrol % e.points.len()]);
                if (p - feet).with_y(0.0).length() < 0.3 {
                    self.patrol = (self.patrol + 1) % e.points.len();
                    self.path.clear();
                }
                Some(Vec3::from(e.points[self.patrol % e.points.len()]))
            }
        }
    }
}

/// Герой-модель (Жн.25): номер модели сцены и анимации (номер в скелете и длина, с):
/// стоит, идёт, в воздухе, лезет, бьёт.
#[derive(Clone, Copy, Debug)]
struct HeroModel {
    mesh: usize,
    idle: Option<(usize, f32)>,
    walk: Option<(usize, f32)>,
    air: Option<(usize, f32)>,
    climb: Option<(usize, f32)>,
    strike: Option<(usize, f32)>,
}

impl HeroModel {
    fn of(scene: &SpaceScene) -> Option<Self> {
        let m = &scene.hero.as_ref()?.model;
        let mesh = scene.mesh_index(&m.mesh)?;
        let clip = |name: &str| scene.mesh_clip(mesh, name);
        let idle = clip(&m.idle);
        let or_idle = |name: &str| clip(name).or(idle);
        Some(Self {
            mesh,
            idle,
            walk: or_idle(&m.walk),
            air: or_idle(&m.air),
            climb: or_idle(&m.climb),
            strike: clip(&m.strike),
        })
    }

    /// Анимация и её момент для движения `m` в момент `clock` мира: шаги идут с
    /// землёй (полный круг анимации ходьбы — полный шаг), удар — один раз за удар.
    fn clip(&self, m: &HeroMotion, clock: f32) -> (Option<usize>, f32) {
        let at = |c: Option<(usize, f32)>, t: f32| (c.map(|c| c.0), t);
        if m.strike > 0.0
            && let Some((k, len)) = self.strike
        {
            return (Some(k), (1.0 - m.strike) * len);
        }
        if m.climbing {
            return at(self.climb, clock);
        }
        if !m.grounded {
            return at(self.air, clock);
        }
        if m.speed > 0.3
            && let Some((k, len)) = self.walk
        {
            return (
                Some(k),
                (m.stride / std::f32::consts::TAU).rem_euclid(1.0) * len,
            );
        }
        at(self.idle, clock)
    }
}

/// Переход анимаций героя-модели (Жн.25): какая играет и её момент на прошлом шаге,
/// с какой перешли и в каком её моменте, сколько перехода осталось, с.
#[derive(Clone, Copy, Debug, Default)]
struct HeroAnim {
    clip: Option<usize>,
    time: f32,
    from: Option<usize>,
    from_time: f32,
    left: f32,
}

/// Сколько длится переход между анимациями героя-модели, с (Жн.25).
const ANIM_FADE: f32 = 0.15;

/// Длина полного шага героя (левая и правая нога), м (Жн.25).
const STRIDE: f32 = 1.3;

/// Как движется герой 3D в этот миг (Жн.25).
#[derive(Clone, Copy, Debug)]
pub struct HeroMotion {
    pub feet: Vec3,
    pub heading: f32,
    /// Фаза шага, радианы.
    pub stride: f32,
    /// Скорость по земле, м/с.
    pub speed: f32,
    pub grounded: bool,
    pub climbing: bool,
    /// Удар (Жн.16 в 3D): сколько его осталось, от 1 (только начался) до 0.
    pub strike: f32,
}

/// Поза героя 3D: где тело и как повёрнуто; руки и ноги — [`HeroPose::limb`].
#[derive(Clone, Copy, Debug)]
pub struct HeroPose {
    pub body: Vec3,
    pub turn: Quat,
    motion: HeroMotion,
}

/// Поза героя по движению (Жн.25): на ходу тело чуть подпрыгивает дважды за шаг.
pub fn hero_pose(m: HeroMotion) -> HeroPose {
    let walk = if m.grounded && !m.climbing {
        (m.speed / 1.6).min(1.0)
    } else {
        0.0
    };
    let bob = m.stride.sin().abs() * 0.04 * walk;
    HeroPose {
        body: m.feet + Vec3::Y * bob,
        turn: Quat::from_rotation_y(m.heading),
        motion: m,
    }
}

impl HeroPose {
    /// Где рука или нога и как повёрнута: качание вокруг оси X через `pivot`.
    pub fn limb(&self, l: &reyvec_space::Limb3Entry) -> (Vec3, Quat) {
        let m = self.motion;
        let deg = if m.climbing {
            l.climb
        } else if !m.grounded {
            l.jump
        } else {
            let walk = (m.speed / 1.6).min(1.0);
            (m.stride + l.phase * std::f32::consts::TAU).sin() * l.swing * walk
        };
        // Удар: рука взлетает к позе `strike` и возвращается (полволны синуса).
        let deg = if m.strike > 0.0 && l.strike != 0.0 {
            let k = (std::f32::consts::PI * (1.0 - m.strike)).sin();
            deg + (l.strike - deg) * k
        } else {
            deg
        };
        let swing = Quat::from_rotation_x(deg.to_radians());
        let pivot = Vec3::from(l.pivot);
        let at = self.body + self.turn * (pivot - swing * pivot);
        (at, self.turn * swing)
    }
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
            hero_body: scene
                .hero
                .as_ref()
                .and_then(|h| scene.objects().iter().position(|o| o.name == h.body)),
            heading: 0.0,
            hero_limbs: scene
                .hero
                .iter()
                .flat_map(|h| h.limbs.iter())
                .filter_map(|l| {
                    let i = scene.objects().iter().position(|o| o.name == l.body)?;
                    Some((i, l.clone()))
                })
                .collect(),
            hero_model: HeroModel::of(scene),
            clock: 0.0,
            hero_anim: HeroAnim::default(),
            stride: 0.0,
            stride_speed: 0.0,
            last_feet: None,
            walker_size: WalkerSize {
                ledge: scene.hero.as_ref().map_or(0.0, |h| h.climb.max(0.0)),
                air_jumps: scene.hero.as_ref().map_or(0, |h| h.air_jumps),
                dash: scene.hero.as_ref().map_or(0.0, |h| h.dash.max(0.0)),
                ..WalkerSize::default()
            },
            own_memory: Default::default(),
            weapon: hero_weapon(scene),
            hero_abilities: scene.hero.as_ref().map(|h| HeroAbilities {
                ledge: h.climb.max(0.0),
                air_jumps: h.air_jumps,
                dash: h.dash.max(0.0),
                locked: h.locked.clone(),
            }),
            ladders: scene
                .objects()
                .iter()
                .filter(|o| o.tags.iter().any(|t| t == "лестница"))
                .filter_map(|o| match o.shape {
                    Shape3::Box { size, .. } => {
                        let half = Vec3::from(size) * 0.5;
                        Some((Vec3::from(o.at) - half, Vec3::from(o.at) + half))
                    }
                    _ => None,
                })
                .collect(),
            npcs: Vec::new(),
            sleepers: Vec::new(),
            arenas: Vec::new(),
            zones: Vec::new(),
            spots: scene
                .objects()
                .iter()
                .filter_map(|o| Some((o.name.clone(), Vec3::from(o.at), Some(o.spot.clone()?))))
                .collect(),
            strike: 0.0,
            hero_health: scene.hero.as_ref().map_or((0, 0), |h| (h.health, h.health)),
            hero_home: scene.hero.as_ref().map_or([0.0; 3], |h| h.at),
            hero_safe: 0.0,
            nav: None,
            nav_bounds: None,
            parts: Vec::new(),
            wires: Vec::new(),
            pending: Vec::new(),
            far: Vec::new(),
            mail: None,
            story_links: Vec::new(),
            names: scene.objects().iter().map(|o| o.name.clone()).collect(),
            own_story: None,
            scripts: None,
            flash: Vec::new(),
            events: Vec::new(),
            cues: Vec::new(),
            pools: Vec::new(),
            shake: [0.0; 3],
            shot: None,
            acoustics: None,
            fixed: 0,
            meshes: 0,
            ground_keys: Vec::new(),
            terrain: None,
            terrain_edits: Vec::new(),
            blocks: scene.block_world().clone(),
            block_bodies: Vec::new(),
            block_edits: Vec::new(),
            marks: Vec::new(),
            flow: None,
            flow_surface: None,
            flow_steps: 0,
            sea: scene.terrain_rays().and_then(|r| r.sea()),
            water_time: 0.0,
            sheet: None,
            fixed_of: Vec::new(),
            hidden: vec![false; scene.objects().len()],
            streams: scene.streams().iter().map(|s| (s.clone(), true)).collect(),
            out_far: vec![false; scene.objects().len()],
            far_lamps: vec![false; scene.bulb_shapes().len()],
            bulb_shapes: scene.bulb_shapes(),
        };
        for (i, o) in scene.objects().iter().enumerate() {
            let here = |e: String| format!("{}: {e}", label(o, i));
            let at = Vec3::from(o.at);
            let rot = quat(o.turn);
            if !matches!(o.shape, Shape3::Plane { .. }) {
                let b =
                    out.nav_bounds
                        .get_or_insert(([o.at[0], o.at[2]], [o.at[0], o.at[2]], o.at[1]));
                b.0 = [b.0[0].min(o.at[0]), b.0[1].min(o.at[2])];
                b.1 = [b.1[0].max(o.at[0]), b.1[1].max(o.at[2])];
                b.2 = b.2.max(o.at[1]);
            }
            if let Some(npc) = &o.npc {
                // Враг или NPC (Жн.26): свой человечек, предмет едет за ним.
                let walker = out.world.add_walker(
                    o.at,
                    WalkerSize {
                        ledge: npc.climb.max(0.0),
                        ..WalkerSize::default()
                    },
                );
                out.npcs.push(Npc {
                    name: o.name.clone(),
                    health: npc.health,
                    stagger: 0.0,
                    knock: Vec3::ZERO,
                    object: i,
                    home: o.at,
                    walker,
                    entry: npc.clone(),
                    path: Vec::new(),
                    repath: 0.0,
                    heading: o.turn[1].to_radians(),
                    patrol: 0,
                });
                continue;
            }
            if out.hero_body == Some(i) || out.hero_limbs.iter().any(|(k, _)| *k == i) {
                // Тело героя (Жн.23) едет за человечком: в мире столкновений его нет.
                continue;
            }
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
                || o.has_script();
            if moving || o.shape.morphs() || matches!(o.shape, Shape3::Animate { .. }) {
                continue;
            }
            if o.ghost {
                // Деталь уровня из блоков (Кб.2): за неё стоят слитые коробки ниже.
                continue;
            }
            if let Shape3::Plane { normal, offset } = o.shape {
                // Плоскость в месте предмета: нормаль поворачивается, точка на ней сдвигается.
                let n = (rot * Vec3::from(normal)).normalize_or(Vec3::Y);
                let offset = offset + n.dot(at);
                let id = out.world.add_fixed(
                    &Shape3D::Plane {
                        normal: n.to_array(),
                        offset,
                    },
                    [0.0; 3],
                    xyzw(Quat::IDENTITY),
                )?;
                out.fixed_of.push((i, id));
                out.fixed += 1;
                continue;
            }
            if let Some(parts) = pieces(&o.shape) {
                for (shape, local_at, local_rot) in parts {
                    let world_at = at + rot * local_at;
                    let id = out
                        .world
                        .add_fixed(&shape, world_at.to_array(), xyzw(rot * local_rot))
                        .map_err(here)?;
                    out.fixed_of.push((i, id));
                    out.fixed += 1;
                }
                continue;
            }
            let (points, triangles) = mesh(&o.shape).map_err(here)?;
            let m = Mat3::from_quat(rot);
            let vertices = points.iter().map(|p| (at + m * *p).to_array()).collect();
            let id = out
                .world
                .add_fixed(
                    &Shape3D::Mesh {
                        vertices,
                        triangles,
                    },
                    [0.0; 3],
                    xyzw(Quat::IDENTITY),
                )
                .map_err(here)?;
            out.fixed_of.push((i, id));
            out.fixed += 1;
            out.meshes += 1;
        }
        // Уровень из блоков (Кб.2): слитые коробки и пандусы вместо деталей. Тела сеток
        // самой сцены (Кб.8) помнятся: скрипт может перестроить сетку.
        let first = scene.block_solids_first();
        for (k, sd) in scene.solids().iter().enumerate() {
            let ids = add_solid(&mut out.world, sd, k, &mut out.meshes)?;
            out.fixed += ids.len();
            if k >= first {
                out.block_bodies.extend(ids);
            }
        }
        // Твёрдые модели из файлов (С.9п): оболочки из файла, коробка или сетка.
        for sp in scene.mesh_solids() {
            let here = |e: String| format!("модель {}: {e}", sp.mesh + 1);
            let at = Vec3::from(sp.at);
            let rot = quat(sp.turn);
            let m = Mat3::from_quat(rot);
            let shapes: Vec<(Shape3D, Vec3, Quat)> = match sp.shape.as_ref() {
                MeshSolidShape::Hulls(hulls) => hulls
                    .iter()
                    .map(|h| {
                        let step = h.len().div_ceil(MODEL_HULL_POINTS).max(1);
                        let points = h.iter().step_by(step).map(|p| p.to_array()).collect();
                        (Shape3D::Convex(points), at, rot)
                    })
                    .collect(),
                MeshSolidShape::Box { lo, hi } => vec![(
                    Shape3D::Cuboid {
                        half: ((*hi - *lo) * 0.5).to_array(),
                    },
                    at + m * ((*lo + *hi) * 0.5),
                    rot,
                )],
                MeshSolidShape::Mesh {
                    vertices,
                    triangles,
                } => {
                    out.meshes += 1;
                    vec![(
                        Shape3D::Mesh {
                            vertices: vertices.iter().map(|p| (at + m * *p).to_array()).collect(),
                            triangles: triangles.clone(),
                        },
                        Vec3::ZERO,
                        Quat::IDENTITY,
                    )]
                }
            };
            for (shape, place, turn) in shapes {
                out.world
                    .add_fixed(&shape, place.to_array(), xyzw(turn))
                    .map_err(here)?;
                out.fixed += 1;
            }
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
        out.hide_pools(scene);
        out.build_arenas(scene);
        out.build_zones(scene);
        out.scripts = scripts::ScriptSys::new(scene, &out);
        out.load_story(scene);
        // Провода: от предмета к двери, ленте, мотору, скрипту или любому предмету
        // (показать, спрятать; имена проверил файл).
        for (k, o) in scene.objects().iter().enumerate() {
            for w in &o.wires {
                let target = if let (Some(sheet), name) = reyvec_frame::split_name(&w.to) {
                    // За границу объёма (С.2): цель найдёт та часть мира.
                    out.far.push((sheet.to_owned(), name.to_owned()));
                    Some(Target::Far(out.far.len() - 1))
                } else if matches!(w.action, WireAction::Show | WireAction::Hide) {
                    out.names
                        .iter()
                        .position(|n| *n == w.to)
                        .map(Target::Object)
                } else if w.action == WireAction::Signal {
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
        // Копии состояний (Сс.4) ждут своей очереди спрятанными.
        for (i, o) in scene.objects().iter().enumerate() {
            if o.start_hidden {
                out.set_hidden(i, true);
            }
        }
        Ok(out)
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
        self.publish_sheet(false);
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

    /// Правка сетки блоков (Кб.8, `scene.place` / `scene.remove`): своя копия сеток
    /// раскладывается заново, твёрдые тела сеток заменяются; рисование возьмёт правку из
    /// очереди ([`Self::take_block_edits`]). `Ok(false)` — ничего не поменялось.
    pub fn edit_blocks(
        &mut self,
        edit: &reyvec_space::block_world::BlockEdit,
    ) -> Result<bool, String> {
        if self.blocks.apply(edit)?.is_none() {
            return Ok(false);
        }
        for id in self.block_bodies.drain(..) {
            self.world.remove_fixed(id);
            self.fixed = self.fixed.saturating_sub(1);
        }
        let mut meshes = 0;
        let solids: Vec<_> = self.blocks.solids().cloned().collect();
        for (k, sd) in solids.iter().enumerate() {
            let ids = add_solid(&mut self.world, sd, k, &mut meshes)?;
            self.fixed += ids.len();
            self.block_bodies.extend(ids);
        }
        self.block_edits.push(edit.clone());
        Ok(true)
    }

    /// Правки сеток блоков с прошлого раза — рисованию (Кб.8).
    pub fn take_block_edits(&mut self) -> Vec<reyvec_space::block_world::BlockEdit> {
        std::mem::take(&mut self.block_edits)
    }

    /// Следы на предметах (Мт.8/9) из скриптов с прошлого вопроса: форма у физики та же
    /// (дырка мелкая), рисование кладёт их на свои предметы.
    pub fn take_marks(&mut self) -> Vec<reyvec_space::SpaceMark> {
        std::mem::take(&mut self.marks)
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
        self.walker = Some(self.world.add_walker(feet, self.walker_size));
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

    fn on_ladder(&self, id: WalkerId, radius: f32) -> bool {
        self.world
            .walker_feet(id)
            .is_some_and(|(feet, _)| at_ladder(&self.ladders, feet, radius))
    }

    /// Куда идти (м/с вдоль земли) и прыгнуть ли.
    pub fn walk(&mut self, wish: [f32; 3], jump: bool) {
        if let Some(id) = self.walker {
            let on_ladder = self.on_ladder(id, self.walker_size.radius);
            self.world.set_walker_ladder(id, on_ladder);
            // Умения героя (Жн.24): закрытые ждут памяти игры, как у героя 2D.
            if let Some(hero) = &self.hero_abilities {
                let memory = self.memory();
                let memory = reyvec_script::lock_progress(&memory);
                let (ledge, air) = hero.limits(&memory);
                self.world.set_walker_abilities(id, ledge, air);
                self.world.set_walker_dash(id, hero.dash(&memory));
            }
            // Шаг героя (Жн.25): фаза растёт с пройденным по земле.
            if let Some((feet, _)) = self.world.walker_feet(id) {
                let feet = Vec3::from(feet);
                let moved = self
                    .last_feet
                    .map_or(0.0, |l| Vec3::new(feet.x - l.x, 0.0, feet.z - l.z).length());
                self.last_feet = Some(feet);
                self.stride_speed = moved / reyvec_game::physics3d::STEP;
                self.stride =
                    (self.stride + moved / STRIDE * std::f32::consts::TAU) % std::f32::consts::TAU;
            }
            self.world.walk(id, wish, jump);
            if wish[0].hypot(wish[2]) > 0.1 {
                self.heading = wish[0].atan2(wish[2]);
            }
        }
    }

    /// Рывок героя 3D (Жн.24) туда, куда он смотрит; `false` — рывка нет (закрыт,
    /// только что был, уже был в воздухе).
    pub fn dash(&mut self) -> bool {
        let Some(id) = self.walker else {
            return false;
        };
        let dir = [self.heading.sin(), 0.0, self.heading.cos()];
        self.world.dash_walker(id, dir)
    }

    /// Рвётся ли герой 3D сейчас.
    pub fn dashing(&self) -> bool {
        self.walker.is_some_and(|id| self.world.walker_dashing(id))
    }

    /// Камера за плечом героя (Жн.23): сколько метров свободно от `from` по `dir` (не
    /// дальше `max`) — луч от головы к камере отодвигает её от стен.
    pub fn boom(&self, from: [f32; 3], dir: [f32; 3], max: f32) -> f32 {
        self.world
            .ray_hit(from, dir, max)
            .map_or(max, |(_, d, _)| d.min(max))
    }

    /// Где глаза человечка и стоит ли он на земле.
    pub fn walker_eye(&self) -> Option<([f32; 3], bool)> {
        let (feet, grounded) = self.world.walker_feet(self.walker?)?;
        Some(([feet[0], feet[1] + EYE_HEIGHT, feet[2]], grounded))
    }

    /// Лист стоит в объёме (С.3): сечение мира уходит ему сейчас и после каждого шага.
    pub fn set_sheet(&mut self, link: Option<crate::SheetLink>) {
        self.sheet = link.map(|link| SheetSide {
            sheet: link.sheet(),
            place: link.place(),
            link,
            version: u64::MAX,
            plates: Vec::new(),
            bodies: std::collections::HashMap::new(),
        });
        self.publish_sheet(true);
    }

    /// Связь перешла на другой лист уровня (С.7г): сечение режется заново по нему.
    /// Зовётся потоком объёма на каждом проходе.
    pub fn follow_sheet(&mut self) {
        let Some(side) = &mut self.sheet else {
            return;
        };
        let place = side.link.place();
        if place != side.place {
            side.place = place;
            side.sheet = side.link.sheet();
            side.version = u64::MAX;
            self.publish_sheet(true);
        }
    }

    /// Сечение листом: тела — если `moved`, неподвижное — если оно поменялось.
    fn publish_sheet(&mut self, moved: bool) {
        let Some(side) = &mut self.sheet else {
            return;
        };
        let now = self.world.still_version();
        if side.version != now {
            side.version = now;
            side.link
                .set_still(side.place, self.world.section_still(&side.sheet));
        }
        if moved {
            let pieces = self.world.section_moving(&side.sheet);
            side.bodies = pieces
                .iter()
                .filter_map(|p| Some((p.key, p.body?)))
                .collect();
            side.link.set_moving(pieces);
        }
    }

    /// Что лист сделал с объёмом (С.3в): герои встают пластинами, их толчки разгоняют
    /// тела вдоль листа.
    fn sheet_input(&mut self) {
        let Some(side) = &mut self.sheet else {
            return;
        };
        let input = side.link.take_input();
        let scale = side.sheet.scale;
        // У листа со сгибами (С.7) пластина героя стоит на его куске листа и повёрнута,
        // как этот кусок.
        let parts = side.sheet.parts();
        let part_of = |x: f32| {
            parts
                .iter()
                .find(|p| x <= p.to)
                .map_or(&parts[0].sheet, |p| &p.sheet)
        };
        let pose = |b: &reyvec_game::Aabb| {
            let c = b.center();
            let part = part_of(c[0] as f32);
            let rot = part.place().rotation();
            let at = part
                .to_space(glam::Vec2::new(c[0] as f32, c[1] as f32), 0.0)
                .to_array();
            (at, [rot.x, rot.y, rot.z, rot.w])
        };
        while side.plates.len() < input.heroes.len() {
            let b = input.heroes[side.plates.len()];
            let half = [
                (b.max[0] - b.min[0]) as f32 * 0.5 * scale + SHEET_PLATE_MARGIN,
                (b.max[1] - b.min[1]) as f32 * 0.5 * scale + SHEET_PLATE_MARGIN,
                SHEET_PLATE_DEPTH * 0.5,
            ];
            let (at, turn) = pose(&b);
            side.plates.push((self.world.add_plate(half, at, turn), at));
        }
        for (k, (plate, last)) in side.plates.iter_mut().enumerate() {
            // Героя больше нет — пластина уходит далеко вниз.
            let (at, turn) = input
                .heroes
                .get(k)
                .map_or(([0.0, -1.0e4, 0.0], [0.0, 0.0, 0.0, 1.0]), &pose);
            let jump = glam::Vec3::from(at).distance(glam::Vec3::from(*last));
            if jump > SHEET_PLATE_JUMP {
                // Герой появился на новом месте (возрождение): без удара по пути.
                self.world.teleport_kinematic(*plate, at, turn);
            } else {
                self.world.move_kinematic_turned(*plate, at, turn);
            }
            *last = at;
        }
        for (key, speed) in input.pushes {
            if let Some(&body) = side.bodies.get(&key) {
                // Толчок — вдоль того куска листа, на котором тело сейчас.
                let x = self
                    .world
                    .place(body)
                    .map_or(0.0, |(at, _)| side.sheet.to_sheet(glam::Vec3::from(at)).0.x);
                let along = (part_of(x).place().rotation() * glam::Vec3::X).to_array();
                self.world.push_along(
                    body,
                    along,
                    speed as f32 * scale,
                    SHEET_HERO_MASS,
                    6.0 * scale,
                    reyvec_game::physics3d::STEP,
                );
            }
        }
    }

    /// Прошло `dt` секунд кадра: набежавшие шаги физики.
    pub fn advance(&mut self, dt: f32) -> u32 {
        self.clock += dt;
        // Удар идёт и в сцене без врагов (раньше часы удара шли в шаге врагов: без них
        // герой бил один раз за игру).
        self.strike = (self.strike - dt).max(0.0);
        self.hero_anim_step(dt);
        self.npcs_step(dt);
        self.arenas_step();
        self.zones_step();
        self.age_spawned(dt);
        self.shake[2] = (self.shake[2] - dt).max(0.0);
        self.logic(dt);
        self.water_step(dt);
        self.sheet_input();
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
        self.publish_sheet(n > 0);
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

    /// Спрятать предмет `object` (номер в файле) или показать снова (С.6, `scene.hide` и
    /// `scene.show`): спрятанный не рисуется и ни с чем не сталкивается — ни как тело,
    /// ни как деталь, ни как стена. Его логика (дверь, кнопка, скрипт) идёт дальше.
    pub fn set_hidden(&mut self, object: usize, hidden: bool) {
        let Some(slot) = self.hidden.get_mut(object) else {
            return;
        };
        if *slot == hidden {
            return;
        }
        *slot = hidden;
        self.sync_enabled(object);
    }

    /// Тела и части предмета `object` в мире столкновений, только если его не спрятал
    /// скрипт и его часть уровня в игре.
    fn sync_enabled(&mut self, object: usize) {
        let off = self.hidden.get(object).copied().unwrap_or(false)
            || self.out_far.get(object).copied().unwrap_or(false);
        let ids = self
            .bodies
            .iter()
            .chain(&self.fixed_of)
            .filter(|(o, _)| *o == object)
            .map(|&(_, id)| id)
            .chain(
                self.parts
                    .iter()
                    .filter(|p| p.object == object)
                    .map(|p| p.id),
            )
            .collect::<Vec<_>>();
        for id in ids {
            self.world.set_enabled(id, !off);
        }
    }

    /// Подгрузка частей уровня (Ур.13б): части ближе своего радиуса к герою (человечку)
    /// в игре, дальние убираются — не рисуются и ни с чем не сталкиваются, а их тела
    /// остаются, где были, и вернутся оттуда же. Без героя в игре все части. `true` —
    /// набор частей поменялся.
    pub fn stream_parts(&mut self) -> bool {
        let eye = self.walker_eye().map(|(e, _)| Vec3::from(e));
        let mut changed = Vec::new();
        for (k, (part, now_in)) in self.streams.iter_mut().enumerate() {
            let want = eye.is_none_or(|e| part.wanted(e, *now_in));
            if want != *now_in {
                *now_in = want;
                changed.push(k);
            }
        }
        for &k in &changed {
            let (part, now_in) = self.streams[k].clone();
            for o in part.objects.clone() {
                if let Some(f) = self.out_far.get_mut(o) {
                    *f = !now_in;
                }
                self.sync_enabled(o);
            }
            for l in part.lamps.clone() {
                if let Some(f) = self.far_lamps.get_mut(l) {
                    *f = !now_in;
                }
            }
        }
        !changed.is_empty()
    }

    /// Номера ламп, которых нет в игре (Ур.13б) — для кадра.
    pub fn hidden_lamps(&self) -> Vec<usize> {
        (0..self.far_lamps.len())
            .filter(|&i| self.far_lamps[i])
            .collect()
    }

    /// Предмет в игре: его часть уровня рядом с героем (Ур.13б).
    pub fn is_near(&self, object: usize) -> bool {
        !self.out_far.get(object).copied().unwrap_or(false)
    }

    /// Образцы (С.6г): сам образец и его копии спрятаны, пока скрипт их не бросит.
    fn hide_pools(&mut self, scene: &SpaceScene) {
        for pool in scene.spawn_pools() {
            self.set_hidden(pool.sample, true);
            for k in 0..pool.count {
                self.set_hidden(pool.first + k, true);
            }
            self.pools.push((pool.clone(), vec![None; pool.count]));
        }
    }

    /// `scene.spawn` в объёме (С.6г): свободная копия образца `name` (нет свободной —
    /// самая старая) встаёт в `at` со скоростью `vel`. `false` — нет такого образца.
    pub fn spawn(&mut self, name: &str, at: [f32; 3], vel: [f32; 3]) -> bool {
        let Some(p) = self.pools.iter().position(|(pool, _)| pool.name == name) else {
            return false;
        };
        let ages = &self.pools[p].1;
        let k = ages.iter().position(Option::is_none).unwrap_or_else(|| {
            let mut oldest = 0;
            for (i, age) in ages.iter().enumerate() {
                if age > &ages[oldest] {
                    oldest = i;
                }
            }
            oldest
        });
        let object = self.pools[p].0.first + k;
        self.pools[p].1[k] = Some(0.0);
        self.set_hidden(object, false);
        if let Some(&(_, id)) = self.bodies.iter().find(|(o, _)| *o == object) {
            self.world
                .set_body(id, at, [0.0, 0.0, 0.0, 1.0], vel, [0.0; 3]);
        }
        true
    }

    /// После загрузки сохранения (С.6г): видимые копии образцов живут свой срок заново,
    /// спрятанные свободны.
    pub(super) fn sync_pools(&mut self) {
        for p in 0..self.pools.len() {
            for k in 0..self.pools[p].1.len() {
                let shown = !self.is_hidden(self.pools[p].0.first + k);
                self.pools[p].1[k] = shown.then_some(0.0);
            }
        }
    }

    /// Брошенные тела стареют и исчезают через `life` секунд образца.
    fn age_spawned(&mut self, dt: f32) {
        let mut gone = Vec::new();
        for (pool, ages) in &mut self.pools {
            for (k, slot) in ages.iter_mut().enumerate() {
                if let Some(age) = slot {
                    *age += dt;
                    if *age >= pool.life {
                        *slot = None;
                        gone.push(pool.first + k);
                    }
                }
            }
        }
        for object in gone {
            self.set_hidden(object, true);
        }
    }

    /// Спрятан ли предмет `object`.
    pub fn is_hidden(&self, object: usize) -> bool {
        self.hidden.get(object).copied().unwrap_or(false)
    }

    /// Камера уровня, которую включил скрипт (Кам.1): имя и время перехода.
    pub fn shot(&self) -> Option<(String, Option<f32>)> {
        self.shot.clone()
    }

    /// Акустика, которую выбрал скрипт (Зф.2); `None` — как в файле сцены.
    pub fn script_acoustics(&self) -> Option<reyvec_frame::Acoustics> {
        self.acoustics
    }

    /// Тряска камеры сейчас (С.6в): размах в метрах, затухает к концу срока.
    pub fn shake(&self) -> f32 {
        let [power, time, left] = self.shake;
        if time > 0.0 { power * left / time } else { 0.0 }
    }

    /// Звуки из скриптов с прошлого вызова (С.6в).
    pub fn take_cues(&mut self) -> Vec<crate::GameEvent> {
        std::mem::take(&mut self.cues)
    }

    /// Номера спрятанных предметов — для кадра ([`reyvec_space::SpaceMotion::hidden`]).
    pub fn hidden(&self) -> Vec<usize> {
        // И предметы дальних частей уровня (Ур.13б), и шарики их ламп.
        let lamps = self
            .bulb_shapes
            .iter()
            .zip(&self.far_lamps)
            .filter_map(|(b, &far)| b.filter(|_| far));
        (0..self.hidden.len())
            .filter(|&i| self.hidden[i] || self.out_far[i])
            .chain(lamps)
            .collect()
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
            .chain(self.hero_place())
            .chain(self.npc_places())
            .collect()
    }

    /// Враги и NPC (Жн.26): куда идти по сетке навигации; путь пересчитывается
    /// дважды в секунду.
    fn npcs_step(&mut self, dt: f32) {
        if self.npcs.is_empty() {
            return;
        }
        if self.nav.is_none() && self.world.steps() > 0 {
            let (lo, hi, top) = self.nav_bounds.unwrap_or(([-10.0; 2], [10.0; 2], 2.0));
            let m = 4.0;
            let climb = self.npcs.iter().map(|n| n.entry.climb).fold(0.0, f32::max);
            let mut nav = crate::nav3d::NavGrid::build(
                &self.world,
                crate::nav3d::NavSettings {
                    lo: [lo[0] - m, lo[1] - m],
                    hi: [hi[0] + m, hi[1] + m],
                    top: top + 6.0,
                    cell: 0.2,
                    radius: WalkerSize::default().radius + 0.05,
                    tall: 1.6,
                    step: WalkerSize::default().step,
                    climb,
                },
            );
            // Лестницы-предметы (Жн.26): переход от пола у низа к полу у верха.
            if climb > 0.0 {
                for (lo, hi) in &self.ladders {
                    let mid = (*lo + *hi) * 0.5;
                    nav.link(Vec3::new(mid.x, lo.y, mid.z), Vec3::new(mid.x, hi.y, mid.z));
                }
            }
            self.nav = Some(nav);
        }
        self.hero_safe = (self.hero_safe - dt).max(0.0);
        let mut hurt = 0;
        let hero = self
            .walker
            .and_then(|id| self.world.walker_feet(id))
            .map(|(f, _)| Vec3::from(f));
        for n in &mut self.npcs {
            let Some((feet, _)) = self.world.walker_feet(n.walker) else {
                continue;
            };
            // Удар отбросил (Жн.16 в 3D): пятится, не думая, куда шёл.
            if n.stagger > 0.0 {
                let k = n.stagger / STAGGER_TIME;
                n.stagger = (n.stagger - dt).max(0.0);
                self.world.walk(n.walker, (n.knock * k).to_array(), false);
                n.repath = 0.0;
                continue;
            }
            let feet = Vec3::from(feet);
            if n.entry.climb > 0.0 {
                let ladder =
                    at_ladder(&self.ladders, feet.to_array(), WalkerSize::default().radius);
                self.world.set_walker_ladder(n.walker, ladder);
            }
            // Враг вплотную бьёт героя (Жн.16 в 3D).
            if n.entry.damage > 0
                && let Some(h) = hero
                && (h - feet).with_y(0.0).length() < n.entry.keep.max(0.6) + 0.35
            {
                hurt = hurt.max(n.entry.damage);
            }
            let goal = n.goal(feet, hero);
            n.repath -= dt;
            if n.repath <= 0.0 || n.path.is_empty() != goal.is_none() {
                n.repath = 0.5;
                n.path = match (goal, &self.nav) {
                    (Some(g), Some(nav)) => nav.path(feet, g).unwrap_or_default(),
                    (Some(g), None) => vec![g],
                    _ => Vec::new(),
                };
            }
            while n
                .path
                .first()
                .is_some_and(|p| (*p - feet).with_y(0.0).length() < 0.15)
            {
                n.path.remove(0);
            }
            let wish = match n.path.first() {
                Some(p) if goal.is_some() => {
                    let d = (*p - feet).with_y(0.0);
                    let last = n.path.len() == 1;
                    let slow = if last {
                        (d.length() / 0.4).min(1.0)
                    } else {
                        1.0
                    };
                    d.normalize_or_zero() * n.entry.speed * slow
                }
                _ => Vec3::ZERO,
            };
            if wish.length() > 0.1 {
                n.heading = wish.x.atan2(wish.z);
            }
            self.world.walk(n.walker, wish.to_array(), false);
        }
        self.hurt_hero(hurt);
    }

    /// Удар героя (Жн.16 в 3D): враги (`npc.health` больше нуля) перед ним ближе
    /// [`STRIKE_REACH`] теряют удар и отлетают; у кого здоровье кончилось — пропадает
    /// (сигнал `Broken`, задетым — `Touched`). Пока идёт прошлый удар, новый не
    /// начинается. Сколько задело.
    pub fn strike(&mut self) -> usize {
        let Some((feet, _)) = self.walker.and_then(|id| self.world.walker_feet(id)) else {
            return 0;
        };
        if self.strike > 0.0 {
            return 0;
        }
        self.strike = STRIKE_TIME;
        let feet = Vec3::from(feet);
        let ahead = Vec3::new(self.heading.sin(), 0.0, self.heading.cos());
        let mut hit = 0;
        let mut gone = Vec::new();
        for (k, n) in self.npcs.iter_mut().enumerate() {
            if n.entry.health == 0 || n.health == 0 {
                continue;
            }
            let Some((at, _)) = self.world.walker_feet(n.walker) else {
                continue;
            };
            let d = (Vec3::from(at) - feet).with_y(0.0);
            if d.length() > self.weapon.1 || d.normalize_or_zero().dot(ahead) < 0.3 {
                continue;
            }
            hit += 1;
            n.health = n.health.saturating_sub(self.weapon.0);
            n.stagger = STAGGER_TIME;
            n.knock = d.normalize_or(ahead) * KNOCK_SPEED;
            let signal = if n.health == 0 {
                gone.push(k);
                Signal::Broken
            } else {
                Signal::Touched
            };
            self.events.push(Event3 {
                name: n.name.clone(),
                signal,
            });
        }
        for k in gone.into_iter().rev() {
            let n = self.npcs.remove(k);
            self.world.remove_walker(n.walker);
            self.set_hidden(n.object, true);
            self.fire(n.object, Signal::Broken);
        }
        hit
    }

    /// Удар врага по герою: здоровье меньше, сигнал «герой» `Touched`; кончилось — герой
    /// снова в начале с полным здоровьем, сигнал «герой» `Broken`.
    fn hurt_hero(&mut self, damage: u32) {
        let (now, full) = self.hero_health;
        if damage == 0 || full == 0 || self.hero_safe > 0.0 || self.walker.is_none() {
            return;
        }
        self.hero_safe = HERO_SAFE;
        let left = now.saturating_sub(damage);
        let signal = if left == 0 {
            let h = self.hero_home;
            self.start_walk([h[0], h[1] + EYE_HEIGHT, h[2]]);
            self.hero_health.0 = full;
            self.arenas_reset();
            Signal::Broken
        } else {
            self.hero_health.0 = left;
            Signal::Touched
        };
        self.events.push(Event3 {
            name: HERO_NAME.into(),
            signal,
        });
    }

    /// Ближайшее к герою «Место» (Жн.5 в 3D), до которого он дотягивается: номер.
    fn near_spot_index(&self) -> Option<usize> {
        let (feet, _) = self.walker.and_then(|id| self.world.walker_feet(id))?;
        let feet = Vec3::from(feet);
        self.spots
            .iter()
            .enumerate()
            .filter_map(|(k, (name, at, s))| {
                // Спрятанное «Место» (награда арены до победы) не трогают.
                let hidden = self
                    .names
                    .iter()
                    .position(|n| n == name)
                    .is_some_and(|o| self.is_hidden(o));
                let d = (*at - feet).with_y(0.0).length();
                s.as_ref()
                    .filter(|s| d <= s.reach && !hidden)
                    .map(|_| (k, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    /// Что сделать у «Места» рядом с героем (`say`); `None` — рядом мест нет.
    pub fn near_spot(&self) -> Option<String> {
        let k = self.near_spot_index()?;
        self.spots[k].2.as_ref().map(|s| s.say.clone())
    }

    /// E у «Места» рядом с героем: сигнал `Used` по имени предмета; имя и надпись `look`.
    pub fn use_spot(&mut self) -> Option<(String, String)> {
        let k = self.near_spot_index()?;
        let (name, _, spot) = &mut self.spots[k];
        let look = spot.as_ref()?.look.clone();
        let item = spot.as_ref().map(|s| s.item.trim().to_owned());
        if spot.as_ref().is_some_and(|s| s.once) {
            *spot = None;
        }
        let name = name.clone();
        if let Some(id) = item.filter(|i| !i.is_empty()) {
            let memory = self.memory();
            let mut memory = reyvec_script::lock_progress(&memory);
            let _ = memory.add(
                reyvec_script::Layer::Game,
                &reyvec_data::items::memory_key(&id),
                1.0,
            );
        }
        self.events.push(Event3 {
            name: name.clone(),
            signal: Signal::Used,
        });
        if let Some(o) = self.names.iter().position(|n| *n == name) {
            self.fire(o, Signal::Used);
            self.arena_picked(o);
        }
        Some((name, look))
    }

    /// Память игры сцены (Жн.1 в 3D): скриптов, если они есть, иначе своя.
    pub fn memory(&self) -> reyvec_script::SharedProgress {
        self.scripts
            .as_ref()
            .map_or_else(|| self.own_memory.clone(), |s| s.progress().clone())
    }

    /// Здоровье героя 3D: сейчас и полное; `None` — герой неуязвим.
    pub fn hero_health(&self) -> Option<(u32, u32)> {
        (self.hero_health.1 > 0).then_some(self.hero_health)
    }

    /// Предметы врагов и NPC там, где их человечки, лицом по ходу.
    fn npc_places(&self) -> Vec<ObjectPlace> {
        self.npcs
            .iter()
            .filter_map(|n| {
                let (feet, _) = self.world.walker_feet(n.walker)?;
                Some(ObjectPlace {
                    object: n.object,
                    at: feet,
                    turn: [0.0, n.heading.to_degrees(), 0.0],
                    still: false,
                })
            })
            .collect()
    }

    /// Сетка навигации (Жн.26), если уже построена.
    pub fn nav(&self) -> Option<&crate::nav3d::NavGrid> {
        self.nav.as_ref()
    }

    /// Где ноги врага или NPC с этим номером предмета (Жн.26).
    pub fn npc_feet(&self, object: usize) -> Option<[f32; 3]> {
        let n = self.npcs.iter().find(|n| n.object == object)?;
        self.world.walker_feet(n.walker).map(|(f, _)| f)
    }

    /// Тело героя (Жн.23) там, где ноги человечка, лицом туда, куда он шёл; руки и
    /// ноги (Жн.25) качаются на ходу и встают в позу в прыжке и на уступе.
    fn hero_place(&self) -> Vec<ObjectPlace> {
        let Some(motion) = self.hero_motion() else {
            return Vec::new();
        };
        let pose = hero_pose(motion);
        let mut out = Vec::new();
        if let Some(object) = self.hero_body {
            out.push(ObjectPlace {
                object,
                at: pose.body.to_array(),
                turn: turn_of(pose.turn),
                still: false,
            });
        }
        for (object, limb) in &self.hero_limbs {
            let (at, q) = pose.limb(limb);
            out.push(ObjectPlace {
                object: *object,
                at: at.to_array(),
                turn: turn_of(q),
                still: false,
            });
        }
        out
    }

    /// Как движется герой сейчас (Жн.25), если он ходит.
    fn hero_motion(&self) -> Option<HeroMotion> {
        let id = self.walker?;
        let (feet, grounded) = self.world.walker_feet(id)?;
        Some(HeroMotion {
            feet: Vec3::from(feet),
            heading: self.heading,
            stride: self.stride,
            speed: self.stride_speed,
            grounded,
            climbing: self.world.walker_climbing(id),
            strike: self.strike / STRIKE_TIME,
        })
    }

    /// Модели, которые ведёт мир (Жн.25): герой-модель стоит у ног человечка лицом по
    /// ходу и играет анимацию того, что он делает. Не ходит — модели нет в списке, она
    /// стоит, где записана.
    pub fn mesh_places(&self) -> Vec<reyvec_space::MeshPlace> {
        let (Some(model), Some(m)) = (self.hero_model, self.hero_motion()) else {
            return Vec::new();
        };
        let (clip, time) = model.clip(&m, self.clock);
        let a = self.hero_anim;
        vec![reyvec_space::MeshPlace {
            mesh: model.mesh,
            at: m.feet.to_array(),
            turn: turn_of(Quat::from_rotation_y(m.heading)),
            clip,
            time,
            from: a.from,
            from_time: a.from_time,
            fade: (a.left / ANIM_FADE).clamp(0.0, 1.0),
        }]
    }

    /// Смена анимации героя-модели (Жн.25): прошлая застывает в своём моменте и за
    /// [`ANIM_FADE`] уступает новой.
    fn hero_anim_step(&mut self, dt: f32) {
        let (Some(model), Some(m)) = (self.hero_model, self.hero_motion()) else {
            return;
        };
        let (clip, time) = model.clip(&m, self.clock);
        let a = &mut self.hero_anim;
        if clip != a.clip {
            a.from = a.clip;
            a.from_time = a.time;
            a.left = ANIM_FADE;
        } else {
            a.left = (a.left - dt).max(0.0);
        }
        a.clip = clip;
        a.time = time;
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
#[path = "space_physics_tests.rs"]
mod tests;

/// Твёрдое тело сетки блоков (Кб.2) в мир столкновений: коробки и простые формы — как
/// есть, остальное — сеткой. Ответ — неподвижные части мира, что встали.
fn add_solid(
    world: &mut Physics3D,
    sd: &reyvec_space::block_solids::Solid,
    k: usize,
    meshes: &mut usize,
) -> Result<Vec<BodyId3>, String> {
    let here = |e: String| format!("блоки, тело {}: {e}", k + 1);
    let at = Vec3::from(sd.at);
    let rot = quat(sd.turn);
    if let Some(parts) = pieces(&sd.shape) {
        let mut ids = Vec::new();
        for (shape, local_at, local_rot) in parts {
            ids.push(
                world
                    .add_fixed(
                        &shape,
                        (at + rot * local_at).to_array(),
                        xyzw(rot * local_rot),
                    )
                    .map_err(here)?,
            );
        }
        return Ok(ids);
    }
    let (points, triangles) = mesh(&sd.shape).map_err(here)?;
    let m = Mat3::from_quat(rot);
    let vertices = points.iter().map(|p| (at + m * *p).to_array()).collect();
    let id = world
        .add_fixed(
            &Shape3D::Mesh {
                vertices,
                triangles,
            },
            [0.0; 3],
            xyzw(Quat::IDENTITY),
        )
        .map_err(here)?;
    *meshes += 1;
    Ok(vec![id])
}
