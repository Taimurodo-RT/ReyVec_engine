//! Файл объёмной сцены (этап 7.5): материалы, лампы и предметы сцены «3D» в тексте RON.
//! Песочница следит за файлом (`scenes/3d/space.rspace`): сохранил — сцена сразу обновилась,
//! ошибся — на панели строка с ошибкой, а в окне остаётся прошлая сцена.
//!
//! Формы предметов — те же деревья [`Shape3`] (решение 0018). Материалы называются
//! словами: предмет пишет `material: "слизь"`, а номер в списке подставляет движок.
//! Движение (покачивание, круг, вращение) записано данными и считается на каждый кадр
//! ([`SpaceFile::frame`]).

/// Файл набора блоков (Кб.1): за ним следит песочница, как за моделью.
pub use reyvec_blocks::is_kit_file;
use std::path::Path;

use glam::{Vec2, Vec3};
use reyvec_frame::{ButtonMode, Signal, WireAction};
use serde::Deserialize;

use reyvec_sdf::brick3d::{Brick, BrickRef};
pub use reyvec_sdf::material_file::{Color3, MaterialEntry};
use reyvec_sdf::mesh3d::{Mesh3, triangle_limit};
use reyvec_sdf::shape3d::{
    Bob, Circle, Lamp3, MAX_MATERIALS, Material3, Shape3, compile_parts, motion_offset, rotation,
};

/// Встроенный пример: тот же текст, что `scenes/3d/space.rspace` в папке проекта.
pub const EXAMPLE: &str = include_str!("../../../scenes/3d/space.rspace");

/// Лампа в файле. `bulb` — радиус светящегося шарика на месте лампы (0 — без шарика).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampEntry {
    pub at: [f32; 3],
    pub color: Color3,
    pub power: f32,
    pub range: f32,
    #[serde(default)]
    pub bulb: f32,
    #[serde(default)]
    pub bob: Bob,
    #[serde(default)]
    pub circle: Circle,
}

impl ObjectEntry {
    /// Поведения предмета (ЛА.2): из `behaviours` или старого `script`.
    pub fn behaviour_list(&self) -> Result<Vec<reyvec_frame::Behaviour>, String> {
        reyvec_frame::behaviours_of(self.script.as_ref(), &self.behaviours)
    }

    /// Есть ли у предмета скрипт (старый `script` или поведения).
    pub fn has_script(&self) -> bool {
        self.script.is_some() || !self.behaviours.is_empty()
    }
}

/// На какую точку крепления какого предмета встаёт деталь (Фб.4).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnSocket {
    /// Имя предмета, у модели которого есть точка.
    pub object: String,
    /// Имя точки в `sockets` файла модели.
    pub socket: String,
}

/// Предмет: форма, её материал, место, поворот (градусы вокруг X, Y, Z) и движение.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectEntry {
    #[serde(default)]
    pub name: String,
    pub material: String,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default)]
    pub turn: [f32; 3],
    pub shape: Shape3,
    #[serde(default)]
    pub bob: Bob,
    #[serde(default)]
    pub circle: Circle,
    #[serde(default)]
    pub spin: [f32; 3],
    /// Тело физики (9.15): предмет падает, катится и отлетает от взрыва. Форма
    /// столкновения берётся из формы предмета.
    #[serde(default)]
    pub body: Option<BodyEntry>,
    /// Кнопка (9.17б): `(mode: Push)` — нажать E, глядя на неё; `Switch` — E включает и
    /// выключает; `Plate` — нажимная плита: нажата, пока на ней стоит человечек или
    /// лежит тело.
    #[serde(default)]
    pub button: Option<Button3Entry>,
    /// Дверь (9.17б): открытая сдвигается на `by` метров за `time` секунд.
    #[serde(default)]
    pub door: Option<Door3Entry>,
    /// Провода (9.17б), как в 2D: `(on: Pressed, to: "дверь", do: Open, after: 0.5)`.
    #[serde(default)]
    pub wires: Vec<Wire3Entry>,
    /// Лента конвейера (9.18): то, что лежит сверху, едет со скоростью `speed` м/с по
    /// направлению `dir` (в мире, вдоль земли). Провода `Start`, `Stop`, `Toggle`.
    #[serde(default)]
    pub belt: Option<Belt3Entry>,
    /// Мотор (9.18): предмет крутится на `spin` градусов в секунду вокруг X, Y, Z и
    /// толкает тела. Провода `Start`, `Stop`, `Toggle`.
    #[serde(default)]
    pub motor: Option<Motor3Entry>,
    /// Шарнир (9.18) у тела: висит на оси `axis` через точку `at` (сдвиг от места
    /// предмета) — калитка, маятник, заслонка.
    #[serde(default)]
    pub hinge: Option<Hinge3Entry>,
    /// Скрипт Luau (10.4): путь от папки сцены, как в 2D. `update(me, hero, dt)` каждый
    /// шаг логики, `on_signal(me, имя, от кого)` — от провода `do: Signal`.
    #[serde(default)]
    pub script: Option<String>,
    /// Поведения (ЛА.2), как у предмета листа: `behaviours: [(file: "…", params: {…})]`;
    /// старое `script` читается как список из одного.
    #[serde(default)]
    pub behaviours: Vec<reyvec_frame::Behaviour>,
    /// Связи с сюжетом (С.2в), как у предмета листа: условие сюжета стало верным —
    /// дверь открывается (`do: Open`), лента или мотор включается (`do: Start`)…
    #[serde(default)]
    pub story: Vec<reyvec_frame::StoryLink>,
    /// Свойства предмета (С.2д), как у предмета листа: скрипты читают их в `me.props`,
    /// меняют `scene.set`. `props: {"цена": 5, "имя": "ящик"}`.
    #[serde(default)]
    pub props: std::collections::BTreeMap<String, reyvec_frame::Prop>,
    /// Метки предмета (С.2д): `me.tags.метка`, `scene.tagged("метка")`.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Деталь на точке крепления (Фб.4): `on: (object: "дом", socket: "дверь")` — предмет
    /// встаёт на точку `sockets` модели предмета «дом», а его `at` и `turn` — сдвиг и
    /// поворот от точки. Предмет с точкой должен стоять на месте (без `bob`, `circle`,
    /// `spin` и тела): деталь за ним не едет.
    #[serde(default)]
    pub on: Option<OnSocket>,
    /// Пятна (Мт.8): кровь, грязь, сажа, вода на сплошном материале предмета,
    /// `stains: [(at: (0.2, 0.1, 0.0), size: 0.15, kind: Blood)]`. Пятно лежит в осях
    /// детали, на которую легло, и едет вместе с предметом.
    #[serde(default)]
    pub stains: Vec<reyvec_sdf::solid_material::StainEntry>,
    /// Дырки от пуль (Мт.9): `holes: [(at: (0.1, 0.1, 0.0), size: 0.02)]` — выемка с
    /// рваными краями и подпалиной; `cheap: true` — только тёмный след.
    #[serde(default)]
    pub holes: Vec<reyvec_sdf::stains::HoleEntry>,
    /// Деталь уровня из блоков (Кб.2): видна, но в мире столкновений её нет — там
    /// слитые коробки [`SpaceScene::solids`]. В файле не пишется.
    #[serde(skip)]
    pub ghost: bool,
    /// Образец для скриптов (С.6г): `scene.spawn("имя", x, y, z, vx, vy, vz)` бросает в
    /// мир новое такое же тело. Нужны `name` и `body`. Сам образец в мире не виден.
    #[serde(default)]
    pub spawn: Option<Spawn3Entry>,
    /// Враг или NPC объёма (Жн.26): ходит сам по сетке навигации, в обход ящиков и
    /// стен. `(act: Follow, speed: 1.4, keep: 1.2, sees: 8.0)` — идёт к герою, когда тот
    /// ближе `sees` м, и встаёт в `keep` м от него; `Patrol` — обходит точки `points`;
    /// `Flee` — убегает от героя.
    #[serde(default)]
    pub npc: Option<Npc3Entry>,
    /// «Место» объёма (Жн.5 в 3D): герой рядом — внизу «E — {say}», E — сигнал `Used`
    /// по имени предмета и надпись `look`. `once` — только один раз.
    #[serde(default)]
    pub spot: Option<Spot3Entry>,
    /// Арена объёма (Жн.17 в 3D): коробка `size` вокруг места предмета. Герой вошёл —
    /// встают двери `doors`, выходят враги первой волны `waves`; волна разбита —
    /// следующая; последняя — двери прячутся, видны награды `reward`. `pick` — награда
    /// одна на выбор (награды — «Места»: E у одной, остальные пропадают).
    #[serde(default)]
    pub arena: Option<Arena3Entry>,
    /// Зона объёма: коробка `size` вокруг места предмета. Герой вошёл — сигнал
    /// `Entered`, вышел — `Left` (провода на них, как у листа). `finish` — уровень
    /// пройден; `checkpoint` — после падения герой встаёт здесь (сигнал `Reached`);
    /// `damage` — пока герой внутри, ранит его (ловушка).
    #[serde(default)]
    pub zone: Option<Zone3Entry>,
    /// Переходы состояний по «Месту» (Сс.4): у предмета-ссылки `Use` со `spot` —
    /// следующие состояния модели. E у предмета — он прячется, виден предмет в
    /// следующем состоянии; после последнего — снова первый. При чтении каждое состояние
    /// встаёт отдельным предметом «<имя> · <состояние>» в конец списка, спрятанным.
    #[serde(default)]
    pub states: Vec<String>,
    /// Спрятан с начала (копия состояния Сс.4). В файле не пишется.
    #[serde(skip)]
    pub start_hidden: bool,
}

/// Зона объёма: коробка вокруг места предмета, что делает герой внутри.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Zone3Entry {
    pub size: [f32; 3],
    pub finish: bool,
    pub checkpoint: bool,
    pub damage: u32,
}

impl Default for Zone3Entry {
    fn default() -> Self {
        Self {
            size: [2.0; 3],
            finish: false,
            checkpoint: false,
            damage: 0,
        }
    }
}

/// Арена объёма (Жн.17 в 3D).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Arena3Entry {
    pub size: [f32; 3],
    pub waves: Vec<Vec<String>>,
    pub doors: Vec<String>,
    pub reward: Vec<String>,
    pub pick: bool,
}

/// «Место» объёма (Жн.5 в 3D).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Spot3Entry {
    pub say: String,
    pub look: String,
    pub once: bool,
    /// Как близко подойти, м.
    pub reach: f32,
    /// Вещь из таблицы предметов (Жн.5 в 3D): действие кладёт её игроку — `item.<id>`
    /// в памяти игры на 1 больше. Пусто — ничего не даёт.
    pub item: String,
}

impl Default for Spot3Entry {
    fn default() -> Self {
        Self {
            say: "осмотреть".into(),
            look: String::new(),
            once: false,
            reach: 1.6,
            item: String::new(),
        }
    }
}

/// Что делает враг или NPC объёма (Жн.26), как деталь `steer` листа.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Npc3Act {
    #[default]
    Follow,
    Patrol,
    Flee,
}

/// Враг или NPC объёма (Жн.26).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Npc3Entry {
    pub act: Npc3Act,
    pub speed: f32,
    pub keep: f32,
    pub sees: f32,
    pub points: Vec<[f32; 3]>,
    /// Сколько ударов героя выдерживает (Жн.16 в 3D); 0 — не бьётся.
    pub health: u32,
    /// Бьёт героя, подойдя вплотную (раз в секунду); 0 — не бьёт.
    pub damage: u32,
    /// Лазает (Жн.26): влезает на уступ до такой высоты, м, и по лестницам-предметам
    /// (метка `"лестница"`); путь по сетке идёт через них. 0 — не лазает.
    pub climb: f32,
}

impl Default for Npc3Entry {
    fn default() -> Self {
        Self {
            act: Npc3Act::Follow,
            speed: 1.4,
            keep: 1.2,
            sees: 8.0,
            points: Vec::new(),
            health: 0,
            damage: 0,
            climb: 0.0,
        }
    }
}

/// Запас тел образца (С.6г): одновременно живёт не больше `max` (дальше скрипт берёт
/// самое старое), тело исчезает через `life` секунд.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Spawn3Entry {
    pub max: usize,
    pub life: f32,
}

impl Default for Spawn3Entry {
    fn default() -> Self {
        Self { max: 8, life: 6.0 }
    }
}

/// Запас тел одного образца в списке предметов сцены (С.6г): `count` копий подряд с
/// номера `first`, сразу за предметами файла.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPool {
    pub name: String,
    /// Номер предмета-образца.
    pub sample: usize,
    pub first: usize,
    pub count: usize,
    pub life: f32,
}

/// Лента конвейера 3D.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Belt3Entry {
    pub speed: f32,
    pub dir: [f32; 3],
    pub on: bool,
}

impl Default for Belt3Entry {
    fn default() -> Self {
        Self {
            speed: 1.0,
            dir: [1.0, 0.0, 0.0],
            on: true,
        }
    }
}

/// Мотор 3D: градусы в секунду вокруг X, Y, Z и включён ли с начала.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Motor3Entry {
    pub spin: [f32; 3],
    pub on: bool,
}

impl Default for Motor3Entry {
    fn default() -> Self {
        Self {
            spin: [0.0, 90.0, 0.0],
            on: true,
        }
    }
}

/// Шарнир тела 3D: точка оси (сдвиг от места предмета, в мире) и направление оси.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Hinge3Entry {
    pub at: [f32; 3],
    pub axis: [f32; 3],
}

impl Default for Hinge3Entry {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            axis: [0.0, 1.0, 0.0],
        }
    }
}

/// Кнопка 3D (9.17б): режим — те же слова, что на листе (шаг С.2). `Push` — E даёт
/// `Pressed`; `Switch` — E по очереди `Pressed` и `Released`; `Plate` — нажимная плита.
/// В объёме по умолчанию `Push`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Button3Entry {
    pub mode: ButtonMode,
}

impl Default for Button3Entry {
    fn default() -> Self {
        Self {
            mode: ButtonMode::Push,
        }
    }
}

/// Дверь 3D: насколько сдвигается открытая, за сколько секунд, открыта ли с начала.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Door3Entry {
    pub by: [f32; 3],
    pub time: f32,
    pub open: bool,
}

impl Default for Door3Entry {
    fn default() -> Self {
        Self {
            by: [0.0, 2.0, 0.0],
            time: 0.8,
            open: false,
        }
    }
}

/// Сигналы, которые в объёме бывают: слова те же, что на листе (шаг С.0,
/// `docs/world-merge.md`), остальные чтение файла 3D не принимает.
const SIGNALS3: [Signal; 9] = [
    Signal::Entered,
    Signal::Left,
    Signal::Reached,
    Signal::Pressed,
    Signal::Released,
    Signal::Opened,
    Signal::Closed,
    Signal::Used,
    Signal::Broken,
];

/// Действия проводов, которые в объёме бывают.
const ACTIONS3: [WireAction; 8] = [
    WireAction::Open,
    WireAction::Close,
    WireAction::Toggle,
    WireAction::Start,
    WireAction::Stop,
    WireAction::Signal,
    WireAction::Show,
    WireAction::Hide,
];

/// Провод: сигнал `on` этого предмета делает `do` с предметом `to` через `after` секунд.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire3Entry {
    pub on: Signal,
    pub to: String,
    #[serde(rename = "do")]
    pub action: WireAction,
    #[serde(default)]
    pub after: f32,
}

/// Тело физики предмета (9.15): плотность, кг/м³ (вода — 1000, дерево — 300…700),
/// трение (0 — лёд, 1 — резина) и упругость (0 — не отскакивает, 1 — мяч).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BodyEntry {
    pub density: f32,
    pub friction: f32,
    pub bounce: f32,
}

impl Default for BodyEntry {
    fn default() -> Self {
        Self {
            density: 300.0,
            friction: 0.6,
            bounce: 0.1,
        }
    }
}

/// Кнопки, двери и провода предмета (9.17б): понятные ошибки вместо тихо не работающей
/// логики.
fn check_logic(o: &ObjectEntry, label: &str, all: &[ObjectEntry]) -> Result<(), String> {
    if let Some(z) = &o.zone
        && !z.size.iter().all(|v| v.is_finite() && *v > 0.0)
    {
        return Err(format!("{label}: zone: size — три размера больше нуля"));
    }
    if let Some(a) = &o.arena {
        if !a.size.iter().all(|v| v.is_finite() && *v > 0.0) {
            return Err(format!("{label}: arena: size — три размера больше нуля"));
        }
        let find = |n: &String| all.iter().filter(|t| t.name == *n).count();
        for n in a.waves.iter().flatten() {
            if !all.iter().any(|t| t.name == *n && t.npc.is_some()) {
                return Err(format!(
                    "{label}: arena: в волне «{n}» — нужен враг (npc) с таким именем"
                ));
            }
        }
        for n in a.doors.iter().chain(&a.reward) {
            if find(n) == 0 {
                return Err(format!("{label}: arena: предмета «{n}» нет"));
            }
        }
        if a.pick
            && !a
                .reward
                .iter()
                .all(|n| all.iter().any(|t| t.name == *n && t.spot.is_some()))
        {
            return Err(format!(
                "{label}: arena: pick — награды берут E, у каждой нужен spot"
            ));
        }
    }
    o.behaviour_list().map_err(|m| format!("{label}: {m}"))?;
    let kinds = [
        o.button.is_some(),
        o.door.is_some(),
        o.belt.is_some(),
        o.motor.is_some(),
    ];
    let part = kinds.iter().any(|&k| k);
    if kinds.iter().filter(|&&k| k).count() > 1 {
        return Err(format!(
            "{label}: предмет — что-то одно: кнопка, дверь, лента или мотор"
        ));
    }
    if let Some(h) = o.hinge {
        if o.body.is_none() {
            return Err(format!(
                "{label}: шарнир (hinge) бывает только у тела (body)"
            ));
        }
        if !h.at.iter().chain(&h.axis).all(|v| v.is_finite()) || h.axis.iter().all(|v| *v == 0.0) {
            return Err(format!("{label}: hinge: at и axis — числа, ось не нулевая"));
        }
    }
    if let Some(b) = o.belt
        && (!b.speed.is_finite()
            || b.dir.iter().any(|v| !v.is_finite())
            || b.dir[0] == 0.0 && b.dir[2] == 0.0)
    {
        return Err(format!(
            "{label}: belt: speed — число, dir — направление вдоль земли (x или z не ноль)"
        ));
    }
    if let Some(m) = o.motor
        && m.spin.iter().any(|v| !v.is_finite())
    {
        return Err(format!("{label}: motor: spin — числа"));
    }
    if part && o.body.is_some() {
        return Err(format!(
            "{label}: кнопка, дверь, лента или мотор не бывает телом физики (body)"
        ));
    }
    if part && moves(&o.bob, &o.circle, &o.spin) {
        return Err(format!(
            "{label}: у кнопки, двери, ленты и мотора не бывает bob, circle, spin"
        ));
    }
    if part && matches!(o.shape, Shape3::Plane { .. }) {
        return Err(format!(
            "{label}: плоскость не бывает кнопкой, дверью, лентой или мотором"
        ));
    }
    if let Some(d) = o.door
        && !(d.time.is_finite() && d.time > 0.0 && d.by.iter().all(|v| v.is_finite()))
    {
        return Err(format!("{label}: door: time больше нуля, by — числа"));
    }
    for (i, l) in o.story.iter().enumerate() {
        let here = format!("{label}: story, связь {}", i + 1);
        if l.when.trim().is_empty() {
            return Err(format!("{here}: пустое условие when"));
        }
        for a in std::iter::once(l.action).chain(l.otherwise) {
            let ok = match a {
                WireAction::Open | WireAction::Close => o.door.is_some(),
                WireAction::Start | WireAction::Stop => o.belt.is_some() || o.motor.is_some(),
                WireAction::Toggle => o.door.is_some() || o.belt.is_some() || o.motor.is_some(),
                _ => false,
            };
            if !ok {
                return Err(format!(
                    "{here}: {a:?} — в объёме двери понимают Open, Close, Toggle; ленты и \
                     моторы — Start, Stop, Toggle"
                ));
            }
        }
    }
    for w in &o.wires {
        if !SIGNALS3.contains(&w.on) {
            return Err(format!(
                "{label}: провод на {:?} — в 3D пока есть Pressed, Released, Opened, Closed, Used, \
                 Broken, Entered, Left, Reached",
                w.on
            ));
        }
        // Провод за границу объёма (С.2, `лист/имя`): цель и её действия проверяет лист,
        // когда придёт письмо.
        let far = reyvec_frame::split_name(&w.to).0.is_some();
        if !far && !ACTIONS3.contains(&w.action) {
            return Err(format!(
                "{label}: провод do: {:?} — в 3D пока есть Open, Close, Toggle, Start, Stop, Signal, Show, Hide",
                w.action
            ));
        }
        let from_ok = match w.on {
            Signal::Pressed | Signal::Released => o.button.is_some(),
            Signal::Used => o.spot.is_some(),
            Signal::Broken => o.npc.is_some(),
            Signal::Entered | Signal::Left => o.zone.is_some(),
            Signal::Reached => o.zone.as_ref().is_some_and(|z| z.checkpoint),
            _ => o.door.is_some(),
        };
        if !from_ok {
            let need = match w.on {
                Signal::Pressed | Signal::Released => "button",
                Signal::Used => "spot",
                Signal::Broken => "npc",
                Signal::Entered | Signal::Left => "zone",
                Signal::Reached => "zone с checkpoint: true",
                _ => "door",
            };
            return Err(format!(
                "{label}: провод на {:?}, а у предмета нет {need}",
                w.on
            ));
        }
        if !(w.after.is_finite() && w.after >= 0.0) {
            return Err(format!("{label}: провод: after не меньше нуля"));
        }
        if far {
            continue;
        }
        let targets: Vec<&ObjectEntry> = all.iter().filter(|t| t.name == w.to).collect();
        match targets.as_slice() {
            [] => {
                return Err(format!(
                    "{label}: провод к «{}» — такого предмета нет",
                    w.to
                ));
            }
            [t] if w.action == WireAction::Signal && !t.has_script() => {
                return Err(format!(
                    "{label}: провод Signal к «{}» — у него нет скрипта (script)",
                    w.to
                ));
            }
            // Показать и спрятать (Жн.27) можно любой предмет.
            [_] if matches!(w.action, WireAction::Show | WireAction::Hide) => {}
            [t] if w.action != WireAction::Signal
                && t.door.is_none()
                && t.belt.is_none()
                && t.motor.is_none() =>
            {
                return Err(format!(
                    "{label}: провод к «{}» — это не дверь, не лента и не мотор (скрипту — do: Signal)",
                    w.to
                ));
            }
            [t] if t.door.is_some() && matches!(w.action, WireAction::Start | WireAction::Stop) => {
                return Err(format!(
                    "{label}: провод к двери «{}» — Open, Close или Toggle",
                    w.to
                ));
            }
            [t] if t.door.is_none() && matches!(w.action, WireAction::Open | WireAction::Close) => {
                return Err(format!(
                    "{label}: провод к «{}» — у ленты и мотора Start, Stop или Toggle",
                    w.to
                ));
            }
            [_] => {}
            _ => {
                return Err(format!(
                    "{label}: провод к «{}» — предметов с таким именем несколько",
                    w.to
                ));
            }
        }
    }
    Ok(())
}

/// Где предмет с телом сейчас (9.15): номер предмета в файле, место и поворот
/// (градусы вокруг X, Y, Z, как `turn`). `still` — тело улеглось и спит (9.16): кадр
/// считает его неподвижным, и оно уходит в готовое (кэши сетки, солнца и теней).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectPlace {
    pub object: usize,
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub still: bool,
}

/// Что мир игры (`reyvec-scene`, `Game3d`) отдаёт к кадру сцены «3D» (шаг Д.3в): места
/// тел и деталей на время кадра, правки земли из скриптов с прошлого кадра (графика
/// повторяет их у себя) и последняя карта верха текущей воды (10.20).
#[derive(Clone, Debug, Default)]
pub struct SpaceMotion {
    pub places: Vec<ObjectPlace>,
    /// Номера предметов файла, которые скрипт спрятал (С.6, `scene.hide`): кадр их не
    /// рисует ([`SpaceFrame::remove_objects`]).
    pub hidden: Vec<usize>,
    /// Тряска камеры сейчас (С.6в, `scene.shake`): размах, м.
    pub shake: f32,
    pub terrain_edits: Vec<reyvec_terrain::TerrainEdit>,
    /// Правки сеток блоков из скриптов (Кб.8): рисование повторяет их у себя
    /// ([`SpaceScene::edit_blocks`]).
    pub block_edits: Vec<crate::block_world::BlockEdit>,
    /// Следы из скриптов с прошлого кадра (Мт.8/9, `scene.hole`, `scene.stain`):
    /// графика кладёт их на предметы ([`SpaceScene::mark`]).
    pub marks: Vec<SpaceMark>,
    pub flow: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
    /// Модели, которые ведёт мир (Жн.25: герой-модель со скелетом): место и поза.
    pub meshes: Vec<MeshPlace>,
    /// Номера ламп файла, которых сейчас нет в игре (Ур.13б: их часть далеко от героя).
    pub hidden_lamps: Vec<usize>,
}

/// След на предмете из скрипта (Мт.8/9): дырка или пятно в точке мира `at` на предмете
/// файла номер `object`, поперечником `size` (м).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpaceMark {
    pub object: usize,
    pub at: [f32; 3],
    pub size: f32,
    pub kind: MarkKind,
}

/// Что за след.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkKind {
    /// Дырка от пули: выемка с подпалиной; `cheap` — только тёмный след.
    Hole { cheap: bool },
    /// Пятно: кровь, грязь, сажа, вода, подпалина; `amount` — густота 0…1.
    Stain {
        kind: reyvec_sdf::solid_material::StainKind,
        amount: f32,
    },
}

/// Сколько настоящих дырок (выемок) на ходу получает один предмет; дальше — дешёвые
/// следы: каждая выемка — ещё одно вычитание в форме.
pub const MAX_MARK_HOLES: usize = 24;

/// Модель сцены, которую ведёт мир игры (Жн.25): где стоит (`at`), как повёрнута (`turn`,
/// градусы, как [`ObjectPlace::turn`]), какая анимация (`clip`, номер в скелете модели;
/// `None` — поза покоя) и в какой её момент (`time`, с). Сразу после смены анимации
/// прошлая (`from` в момент `from_time`) ещё видна с весом `fade` (от 1 к 0): переход
/// плавный, а не рывком.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshPlace {
    pub mesh: usize,
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub clip: Option<usize>,
    pub time: f32,
    pub from: Option<usize>,
    pub from_time: f32,
    pub fade: f32,
}

/// Файл объёмной сцены как он записан.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpaceFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub materials: Vec<MaterialEntry>,
    #[serde(default)]
    pub lamps: Vec<LampEntry>,
    #[serde(default)]
    pub objects: Vec<ObjectEntry>,
    /// Полигональные модели (7.6ж).
    #[serde(default)]
    pub meshes: Vec<MeshEntry>,
    /// Откуда камера смотрит при открытии файла и по R (без него — вид по умолчанию).
    #[serde(default)]
    pub camera: Option<CameraEntry>,
    /// Сетка отсева (7.6е): `false` выключает её для сравнения замеров.
    #[serde(default = "yes")]
    pub culling: bool,
    /// Отсев по взгляду (7.6к): в кадр идут только объекты, видимые камерой или
    /// бросающие тень в кадр. `false` выключает его для сравнения замеров.
    #[serde(default = "yes")]
    pub view_culling: bool,
    /// Лучи глаза вычислительным шейдером (7.6м, быстрее пиксельного на RTX 5080:
    /// реймарчинг 0.26 мс вместо 0.45). `false` — пиксельным, для сравнения.
    #[serde(default = "yes")]
    pub compute: bool,
    /// Дальность дымки, м: на этом расстоянии даль уходит в цвет неба на 63 %, на
    /// полутора — на 90 %. Без поля — [`HAZE`] (сцены размером с комнату или цех); у
    /// большого мира её ставят больше (8.10), иначе город тонет в дымке.
    #[serde(default = "haze")]
    pub haze: f32,
    /// Акустика сцены (Зф.2): эхо и глухота звуков игры, как у листа —
    /// `acoustics: "cave"` или `(like: "hall", echo: 0.5)`. Без поля — открытое место.
    #[serde(default)]
    pub acoustics: Option<reyvec_frame::AcousticsDesc>,
    /// Зоны акустики (Зф.2): коробка `at`, `size` и акустика, пока глаза человечка
    /// внутри (пещера в скале, зал в замке). Под водой звуки глухие сами.
    #[serde(default)]
    pub sound_zones: Vec<SoundZoneEntry>,
    /// Земля картой высот (10.13).
    #[serde(default)]
    pub terrain: Option<TerrainEntry>,
    /// Растительность (Ур.11): копии одного вида (ель, куст, камень) по местам, как
    /// Foliage у Unreal. При чтении каждая копия встаёт предметом в конец списка.
    #[serde(default)]
    pub foliage: Vec<FoliageEntry>,
    /// Сплайны (Ур.12): кривая по точкам, вдоль неё — ряд копий (столбы, фонари), полосы
    /// (дорога, жерди забора) или ничего (путь). При чтении всё вдоль встаёт предметами в
    /// конец списка, после растительности.
    #[serde(default)]
    pub splines: Vec<SplineEntry>,
    /// Части уровня (Ур.13): другие файлы сцены, вставленные со сдвигом и поворотом — общий
    /// кусок (дом, мост, лагерь) правится один раз и меняется во всех уровнях.
    #[serde(default)]
    pub parts: Vec<PartEntry>,
    /// Уровни из блоков (Кб.1, `docs/roadmap/bloki.md`): сетка замысла по этажам и набор
    /// `.rkit` с деталями и правилами подстановки. При чтении каждая поставленная деталь
    /// встаёт предметом в конец списка, после растительности и сплайнов.
    #[serde(default)]
    pub blocks: Vec<reyvec_blocks::BlocksEntry>,
    /// Зоны с кистями (Кс.2, Кс.3, Кс.7): `zones: [(name, brush, points | around, seed,
    /// years)]` — движок заполняет зону вещами по правилам файла кисти `.rbrush`. При
    /// чтении каждая вещь встаёт предметом «<зона> · <номер>» в конец списка.
    #[serde(default)]
    pub zones: Vec<crate::brush::ZoneEntry>,
    /// Картинки зон (Кс.6): `zone_maps: [(image: "карта.png", size: (20, 16), colors:
    /// [(color: (255, 0, 0), brush: "brushes/sklad.rbrush")])]` — PNG чистыми цветами, каждый
    /// цвет — кисть; пятна цвета становятся зонами (прямоугольниками) в конце `zones`.
    #[serde(default)]
    pub zone_maps: Vec<crate::brush::ZoneMapEntry>,
    /// Файлы наборов, прочитанные для `blocks` (за ними следят, как за моделями).
    #[serde(skip)]
    pub kit_files: Vec<std::path::PathBuf>,
    /// Твёрдые тела уровня из блоков (Кб.2): слитые коробки и пандусы вместо деталей.
    #[serde(skip)]
    pub block_solids: Vec<crate::block_solids::Solid>,
    /// Сетки блоков самой сцены (Кб.8): их можно менять в игре.
    #[serde(skip)]
    pub block_world: crate::block_world::BlockWorld,
    /// Части с подгрузкой (Ур.13б): где лежат их предметы и лампы, заполняет
    /// [`SpaceFile::expand_parts`].
    #[serde(skip)]
    pub streams: Vec<StreamPart>,
    /// Герой от третьего лица (Жн.23): сцена открывается сразу ходьбой, камера за плечом.
    #[serde(default)]
    pub hero: Option<Hero3Entry>,
    /// Камеры уровня (Кам.1): стоят в сцене предметами без формы. В зоне камеры или по
    /// просьбе скрипта (`scene.camera("имя")`) кадр показывает она.
    #[serde(default)]
    pub cameras: Vec<Camera3Entry>,
    /// Название сцены для игрока (как `title` сцены 2D): сверху экрана у героя 3D.
    #[serde(default)]
    pub title: Option<String>,
    /// Эффекты прямо в мире (Эф.3): огонь, портал, щит из библиотеки эффектов.
    #[serde(default)]
    pub effects: Vec<crate::effects::EffectEntry>,
    /// Эта сцена — комната за окном (ФИ.2, [`crate::interiors`]): коробка и проём окна.
    #[serde(default)]
    pub room: Option<crate::interiors::RoomEntry>,
    /// Окна с интерьером (ФИ.2): стекло, за которым видна комната из другого файла сцены.
    #[serde(default)]
    pub interiors: Vec<crate::interiors::InteriorEntry>,
}

/// Земля картой высот в файле (10.13): какая земля (`land`), её материалы по высоте и
/// наклону (`layers`, первый подходящий) и пятна материала кистью (`paint`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainEntry {
    pub land: reyvec_terrain::HeightDesc,
    pub layers: Vec<TerrainLayerEntry>,
    #[serde(default)]
    pub paint: Vec<TerrainPaintEntry>,
    /// Лепка кистью (Ур.10, редактор уровней): мазки «поднять, опустить, сгладить,
    /// выровнять» по порядку, после эрозии и до пятен материала.
    #[serde(default)]
    pub sculpt: Vec<TerrainSculptEntry>,
    /// Вырезы (10.18): пещеры, туннели, навесы — пустоты под картой высот.
    #[serde(default)]
    pub cuts: Vec<reyvec_terrain::Cut>,
    /// Вода с волнами (10.19): уровень, материал, ветер, высота и длина волн. Берег — где
    /// земля выше воды; за краем карты вода тянется до горизонта.
    #[serde(default)]
    pub water: Option<reyvec_terrain::SeaDesc>,
    /// Текущая вода (10.20): родники, реки, пруды высотным полем над землёй.
    #[serde(default)]
    pub flow: Option<reyvec_terrain::FlowDesc>,
    /// Эрозия (10.23): при сборке мира дождь размывает склоны, режет русла и намывает
    /// песок в низинах.
    #[serde(default)]
    pub erosion: Option<reyvec_terrain::ErosionDesc>,
}

/// Слой земли: материал файла там, где высота от `above` до `below`, а наклон (градусы)
/// от `slope.0` до `slope.1`. Без полей — везде.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainLayerEntry {
    pub material: String,
    #[serde(default)]
    pub above: Option<f32>,
    #[serde(default)]
    pub below: Option<f32>,
    #[serde(default = "any_slope")]
    pub slope: [f32; 2],
}

fn any_slope() -> [f32; 2] {
    [0.0, 90.0]
}

/// Вид растительности (Ур.11): имя вида, материал, форма одной копии и места копий.
/// Форма — источник вида, его можно заменить: простая форма, модель `Use(model: …)`,
/// позже — дерево генератора. Место копии — `(x, y, z, поворот вокруг Y в градусах,
/// размер)`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoliageEntry {
    pub name: String,
    #[serde(default)]
    pub material: String,
    pub shape: Shape3,
    #[serde(default)]
    pub items: Vec<[f32; 5]>,
}

impl FoliageEntry {
    /// Копии вида предметами сцены: «ель 1», «ель 2»…
    fn objects(&self, sample: &ObjectEntry) -> Vec<ObjectEntry> {
        self.items
            .iter()
            .enumerate()
            .map(|(i, &[x, y, z, turn, scale])| {
                let mut o = sample.clone();
                o.name = format!("{} {}", self.name, i + 1);
                o.material.clone_from(&self.material);
                o.at = [x, y, z];
                o.turn = [0.0, turn, 0.0];
                o.shape = Shape3::Move {
                    at: [0.0; 3],
                    turn: [0.0; 3],
                    scale: if scale > 0.0 { scale } else { 1.0 },
                    shape: Box::new(self.shape.clone()),
                };
                o
            })
            .collect()
    }
}

/// Часть уровня (Ур.13, как подуровень у Unreal): файл сцены `file` (путь от папки этого
/// уровня) встаёт в точку `at`, повёрнутый на `turn` градусов вокруг вертикали. Из части
/// берутся предметы (с растительностью и сплайнами), лампы и недостающие материалы; её
/// земля, камера, герой и небо — нет.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartEntry {
    pub file: String,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default)]
    pub turn: f32,
    /// Подгрузка по ходу игры (Ур.13б): часть есть в игре, только пока герой ближе этого
    /// (м, по земле от `at`); 0 — всегда. Ушёл дальше — её предметы не рисуются и ни с
    /// чем не сталкиваются, а тела остаются, где были.
    #[serde(default)]
    pub stream: f32,
}

/// Часть уровня с подгрузкой (Ур.13б): середина и радиус, номера её предметов и ламп.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamPart {
    pub center: [f32; 3],
    pub radius: f32,
    pub objects: std::ops::Range<usize>,
    pub lamps: std::ops::Range<usize>,
}

impl StreamPart {
    /// Части пора быть в игре, если герой в `eye`: ближе радиуса; уже в игре — до
    /// радиуса с запасом (10 % и 5 м), чтобы на краю она не мигала.
    pub fn wanted(&self, eye: Vec3, now_in: bool) -> bool {
        let d = Vec3::new(eye.x - self.center[0], 0.0, eye.z - self.center[2]).length();
        let r = if now_in {
            self.radius * 1.1 + 5.0
        } else {
            self.radius
        };
        d <= r
    }
}

/// Материал красных кубов «нет правила» (Кб.1).
pub const NO_RULE: &str = "блоки: нет правила";

/// Глубже частей в частях не заходим: файл, вставленный сам в себя, иначе не кончится.
const MAX_PART_DEPTH: usize = 8;

/// Пустой предмет-образец для копий (растительность, сплайны).
pub(crate) fn sample_object() -> Result<ObjectEntry, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str("(material: \"\", shape: Sphere(radius: 1.0))")
        .map_err(|e| e.to_string())
}

impl SpaceFile {
    /// Зоны с кистями (Кс.2): вещи кисти — предметы в конце списка. Файл кисти — от
    /// папки сцены; за ним следят, как за набором блоков.
    fn expand_zones(&mut self, dir: Option<&Path>) -> Result<(), String> {
        for (mi, m) in std::mem::take(&mut self.zone_maps).into_iter().enumerate() {
            let label = format!("картинка зон {} ({})", mi + 1, m.image);
            let path = match dir {
                Some(d) => d.join(&m.image),
                None => std::path::PathBuf::from(&m.image),
            };
            let img = image::open(&path)
                .map_err(|e| format!("{label}: {e}"))?
                .to_rgb8();
            let (w, h) = (img.width() as usize, img.height() as usize);
            let zones = m
                .zones_from_pixels(w, h, img.as_raw())
                .map_err(|e| format!("{label}: {e}"))?;
            self.kit_files.push(path);
            self.zones.extend(zones);
        }
        let zones = std::mem::take(&mut self.zones);
        for (zi, z) in zones.iter().enumerate() {
            let label = format!("зона {} («{}»)", zi + 1, z.name);
            let path = match dir {
                Some(d) => d.join(&z.brush),
                None => std::path::PathBuf::from(&z.brush),
            };
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{label}: {e}"))?;
            let brush: crate::brush::BrushFile = ron::Options::default()
                .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
                .from_str(&text)
                .map_err(|e| format!("{label}: {}: {e}", z.brush))?;
            let placed = crate::brush::place(&brush, z).map_err(|e| format!("{label}: {e}"))?;
            self.kit_files.push(path);
            for m in brush.materials {
                if !self.materials.iter().any(|h| h.name == m.name) {
                    self.materials.push(m);
                }
            }
            let sample = sample_object()?;
            for (k, p) in placed.into_iter().enumerate() {
                let mut o = sample.clone();
                o.name = format!("{} · {}", z.name, k + 1);
                // Модели красятся своими материалами: предмету хватит первого материала сцены.
                o.material = if p.material.is_empty() {
                    self.materials
                        .first()
                        .map(|m| m.name.clone())
                        .unwrap_or_default()
                } else {
                    p.material
                };
                o.at = p.at;
                o.turn = [0.0, p.turn, 0.0];
                o.shape = p.shape;
                self.objects.push(o);
            }
        }
        Ok(())
    }

    /// Переходы состояний (Сс.4): предмет с `states` и его копии в каждом состоянии,
    /// связанные проводами по кругу — `Used` прячет этот и показывает следующий.
    fn expand_states(&mut self) -> Result<(), String> {
        let count = self.objects.len();
        for i in 0..count {
            if self.objects[i].states.is_empty() {
                continue;
            }
            let label = object_label(&self.objects[i], i);
            let o = &mut self.objects[i];
            if !matches!(o.shape, Shape3::Use { .. }) {
                return Err(format!(
                    "{label}: states — только у ссылки на модель Use(...)"
                ));
            }
            if o.spot.is_none() {
                return Err(format!(
                    "{label}: states переключает «Место» — нужен spot: (say: \"открыть\")"
                ));
            }
            if o.name.is_empty() {
                return Err(format!("{label}: у предмета с states нужно имя"));
            }
            if o.body.is_some() || o.on.is_some() {
                return Err(format!(
                    "{label}: states пока только у неподвижного предмета (без body и on)"
                ));
            }
            let states = std::mem::take(&mut o.states);
            let base = o.clone();
            let names: Vec<String> = std::iter::once(base.name.clone())
                .chain(states.iter().map(|s| format!("{} · {s}", base.name)))
                .collect();
            let link = |o: &mut ObjectEntry, k: usize| {
                let next = &names[(k + 1) % names.len()];
                o.wires.push(Wire3Entry {
                    on: Signal::Used,
                    to: names[k].clone(),
                    action: WireAction::Hide,
                    after: 0.0,
                });
                o.wires.push(Wire3Entry {
                    on: Signal::Used,
                    to: next.clone(),
                    action: WireAction::Show,
                    after: 0.0,
                });
            };
            link(&mut self.objects[i], 0);
            for (k, state) in states.iter().enumerate() {
                let mut copy = base.clone();
                copy.name = names[k + 1].clone();
                copy.start_hidden = true;
                if let Shape3::Use { state: s, .. } = &mut copy.shape {
                    *s = state.clone();
                }
                link(&mut copy, k + 1);
                self.objects.push(copy);
            }
        }
        Ok(())
    }

    /// Копии растительности и всё вдоль сплайнов — предметы в конце списка (номера
    /// предметов из файла не сдвигаются). `ground` — земля для сплайнов «по земле».
    fn expand_copies(&mut self, ground: Option<&reyvec_terrain::HeightMap>) -> Result<(), String> {
        if self.foliage.is_empty() && self.splines.is_empty() {
            return Ok(());
        }
        let sample = sample_object()?;
        let foliage = std::mem::take(&mut self.foliage);
        for f in &foliage {
            self.objects.extend(f.objects(&sample));
        }
        let splines = std::mem::take(&mut self.splines);
        for s in &splines {
            self.objects.extend(s.objects(&sample, ground));
        }
        Ok(())
    }

    /// Раскладывает сетки блоков (Кб.1): читает набор, правила ставят детали в клетки,
    /// каждая деталь — предмет («блоки: стена-рука 3·0·1»). Клетка, к которой не подошло
    /// ни одно правило, — красный куб: набор не дописан. `keep` (Кб.8, сетки самой сцены):
    /// сетки остаются в `block_world`, их предметы сцена ставит в самый конец списка —
    /// скрипт может менять клетки, не сдвигая номера других предметов. Без `keep`
    /// (части уровня) предметы встают в конец списка сразу.
    fn expand_blocks(&mut self, dir: Option<&Path>, keep: bool) -> Result<(), String> {
        let blocks = std::mem::take(&mut self.blocks);
        for (bi, b) in blocks.iter().enumerate() {
            let label = format!("блоки {} («{}»)", bi + 1, b.kit);
            let (grid, path) = crate::block_world::BlockGrid::load(b, dir, &label)?;
            self.kit_files.push(path);
            for m in grid.materials() {
                if !self.materials.iter().any(|h| h.name == m.name) {
                    self.materials.push(m.clone());
                }
            }
            // Красный куб: материал есть всегда, когда сетка может поменяться в игре.
            let missing = grid.objects.iter().any(|o| o.material == NO_RULE);
            if (missing || keep) && !self.materials.iter().any(|m| m.name == NO_RULE) {
                let mut m: MaterialEntry =
                    ron::from_str("(name: \"\", color: (0.9, 0.08, 0.06), glow: 0.6)")
                        .map_err(|e| e.to_string())?;
                m.name = NO_RULE.into();
                self.materials.push(m);
            }
            if keep {
                self.block_world.grids.push(grid);
            } else {
                self.objects.extend(grid.objects.iter().cloned());
                self.block_solids.extend(grid.solids.iter().cloned());
            }
        }
        Ok(())
    }

    /// Вставляет части (Ур.13): их предметы и лампы — в конец списков, со сдвигом и
    /// поворотом части; материалы, которых здесь нет, — в конец материалов. `chain` — файлы
    /// по пути сюда (часть не вставляет саму себя).
    fn expand_parts(
        &mut self,
        dir: Option<&Path>,
        chain: &mut Vec<std::path::PathBuf>,
    ) -> Result<(), String> {
        let parts = std::mem::take(&mut self.parts);
        for p in &parts {
            let Some(dir) = dir else {
                return Err(format!(
                    "часть «{}»: у уровня нет папки, файл не найти",
                    p.file
                ));
            };
            let path = dir.join(&p.file);
            let key = path.canonicalize().unwrap_or_else(|_| path.clone());
            if chain.contains(&key) || chain.len() >= MAX_PART_DEPTH {
                return Err(format!("часть «{}» вставлена сама в себя", p.file));
            }
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("часть «{}»: {e}", p.file))?;
            let mut part: SpaceFile = ron::Options::default()
                .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
                .from_str(&text)
                .map_err(|e| format!("часть «{}»: {e}", p.file))?;
            if part.format != "reyvec-space" {
                return Err(format!("часть «{}»: это не файл сцены 3D", p.file));
            }
            chain.push(key);
            part.expand_parts(path.parent(), chain)?;
            chain.pop();
            part.expand_copies(None)?;
            part.expand_blocks(path.parent(), false)?;
            self.kit_files.append(&mut part.kit_files);
            let (objects_from, lamps_from) = (self.objects.len(), self.lamps.len());
            for m in part.materials {
                if !self.materials.iter().any(|h| h.name == m.name) {
                    self.materials.push(m);
                }
            }
            let rot = glam::Quat::from_rotation_y(p.turn.to_radians());
            let place = |at: [f32; 3]| (Vec3::from(p.at) + rot * Vec3::from(at)).to_array();
            for mut o in part.objects {
                o.at = place(o.at);
                o.turn[1] += p.turn;
                self.objects.push(o);
            }
            for mut l in part.lamps {
                l.at = place(l.at);
                self.lamps.push(l);
            }
            for mut sd in part.block_solids {
                sd.at = place(sd.at);
                sd.turn[1] += p.turn;
                self.block_solids.push(sd);
            }
            if p.stream > 0.0 && p.stream.is_finite() {
                self.streams.push(StreamPart {
                    center: p.at,
                    radius: p.stream,
                    objects: objects_from..self.objects.len(),
                    lamps: lamps_from..self.lamps.len(),
                });
            }
        }
        Ok(())
    }
}

/// Сплайн (Ур.12, как Spline у Unreal): кривая Катмулла — Рома через точки `points`;
/// `closed` — замкнута. `ground` — всё вдоль стоит на земле (высота по карте высот после
/// лепки), иначе — на кривой. Что вдоль — список `along`; пустой — просто путь.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplineEntry {
    pub name: String,
    #[serde(default)]
    pub material: String,
    pub points: Vec<[f32; 3]>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub ground: bool,
    #[serde(default)]
    pub along: Vec<SplineAlong>,
}

/// Что стоит вдоль сплайна.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum SplineAlong {
    /// Копии формы `shape` через каждые `step` м, повёрнутые вдоль кривой (столбы забора,
    /// фонари, ряд деревьев). `lift` — выше кривой на столько.
    Row {
        shape: Shape3,
        step: f32,
        #[serde(default)]
        lift: f32,
    },
    /// Полоса: коробки шириной `width` и высотой `height` от точки к точке кривой через
    /// `step` м (дорога, стена, жердь забора). Середина полосы — на `lift` выше кривой.
    Strip {
        width: f32,
        height: f32,
        #[serde(default = "one")]
        step: f32,
        #[serde(default)]
        lift: f32,
    },
}

fn one() -> f32 {
    1.0
}

impl SplineEntry {
    /// Точки кривой через каждые `step` м по длине (не реже точки на сегмент): место и
    /// направление.
    pub fn samples(&self, step: f32) -> Vec<(Vec3, Vec3)> {
        let pts: Vec<Vec3> = self.points.iter().map(|p| Vec3::from(*p)).collect();
        let n = pts.len();
        if n < 2 {
            return pts.iter().map(|p| (*p, Vec3::X)).collect();
        }
        let segs = if self.closed { n } else { n - 1 };
        let at = |i: isize| -> Vec3 {
            if self.closed {
                pts[i.rem_euclid(n as isize) as usize]
            } else {
                pts[i.clamp(0, n as isize - 1) as usize]
            }
        };
        // Плотная ломаная по кривой.
        let mut dense = Vec::with_capacity(segs * 16 + 1);
        for s in 0..segs as isize {
            let (p0, p1, p2, p3) = (at(s - 1), at(s), at(s + 1), at(s + 2));
            for k in 0..16 {
                let t = k as f32 / 16.0;
                let (t2, t3) = (t * t, t * t * t);
                dense.push(
                    0.5 * (2.0 * p1
                        + (p2 - p0) * t
                        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3),
                );
            }
        }
        dense.push(at(segs as isize));
        // Шаги по длине.
        let step = step.max(0.05);
        let mut out = vec![dense[0]];
        let mut left = step;
        for w in dense.windows(2) {
            let (mut a, b) = (w[0], w[1]);
            let mut len = a.distance(b);
            while len >= left {
                a = a.lerp(b, left / len);
                out.push(a);
                len = a.distance(b);
                left = step;
            }
            left -= len;
        }
        if out
            .last()
            .is_some_and(|l| l.distance(*dense.last().unwrap()) > step * 0.3)
        {
            out.push(*dense.last().unwrap());
        }
        let m = out.len();
        (0..m)
            .map(|i| {
                let a = out[i.saturating_sub(1)];
                let b = out[(i + 1).min(m - 1)];
                (out[i], (b - a).normalize_or(Vec3::X))
            })
            .collect()
    }

    /// Всё вдоль предметами сцены: «забор 1», «забор 2»… `ground` — высота земли.
    fn objects(
        &self,
        sample: &ObjectEntry,
        ground: Option<&reyvec_terrain::HeightMap>,
    ) -> Vec<ObjectEntry> {
        let on_ground = |p: Vec3| match ground.filter(|_| self.ground) {
            Some(map) => Vec3::new(p.x, map.height(p.x, p.z), p.z),
            None => p,
        };
        let mut out = Vec::new();
        let mut put = |at: Vec3, turn: [f32; 3], shape: Shape3| {
            let mut o = sample.clone();
            o.name = format!("{} {}", self.name, out.len() + 1);
            o.material.clone_from(&self.material);
            o.at = at.to_array();
            o.turn = turn;
            o.shape = shape;
            out.push(o);
        };
        for a in &self.along {
            match a {
                SplineAlong::Row { shape, step, lift } => {
                    for (p, d) in self.samples(*step) {
                        let p = on_ground(p) + Vec3::Y * *lift;
                        let yaw = d.x.atan2(d.z).to_degrees();
                        put(p, [0.0, yaw, 0.0], shape.clone());
                    }
                }
                SplineAlong::Strip {
                    width,
                    height,
                    step,
                    lift,
                } => {
                    let pts: Vec<Vec3> = self
                        .samples(*step)
                        .into_iter()
                        .map(|(p, _)| on_ground(p) + Vec3::Y * *lift)
                        .collect();
                    for w in pts.windows(2) {
                        let d = w[1] - w[0];
                        let len = d.length();
                        if len < 1e-4 {
                            continue;
                        }
                        let flat = d.x.hypot(d.z);
                        let yaw = d.x.atan2(d.z).to_degrees();
                        let pitch = -d.y.atan2(flat).to_degrees();
                        put(
                            (w[0] + w[1]) * 0.5,
                            [pitch, yaw, 0.0],
                            // Чуть длиннее, чтобы на изгибах не было щелей.
                            Shape3::Box {
                                size: [*width, *height, len + width.min(*height) * 0.5],
                                round: 0.0,
                            },
                        );
                    }
                }
            }
        }
        out
    }
}

/// Мазок лепки земли (Ур.10): кисть `brush` радиуса `radius` силой `strength` прошла
/// по точкам `points` (x, z). У «выровнять» — до высоты `height`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainSculptEntry {
    pub brush: SculptBrush,
    pub radius: f32,
    pub strength: f32,
    #[serde(default)]
    pub height: f32,
    pub points: Vec<[f32; 2]>,
}

/// Кисть лепки земли в файле.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum SculptBrush {
    Raise,
    Lower,
    Smooth,
    Flatten,
}

impl TerrainSculptEntry {
    /// Правки карты высот этого мазка по порядку точек.
    pub fn edits(&self) -> impl Iterator<Item = reyvec_terrain::TerrainEdit> + '_ {
        let brush = match self.brush {
            SculptBrush::Raise => reyvec_terrain::Brush::Raise,
            SculptBrush::Lower => reyvec_terrain::Brush::Lower,
            SculptBrush::Smooth => reyvec_terrain::Brush::Smooth,
            SculptBrush::Flatten => reyvec_terrain::Brush::Flatten,
        };
        self.points
            .iter()
            .map(move |p| reyvec_terrain::TerrainEdit::Brush {
                brush,
                at: [p[0], self.height, p[1]],
                radius: self.radius,
                strength: self.strength,
            })
    }
}

/// Пятно материала кистью: круг радиуса `radius` вокруг (x, z) берёт слой с этим
/// материалом, что бы ни говорили высота и наклон (дорога, поляна).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainPaintEntry {
    pub at: [f32; 2],
    pub radius: f32,
    pub material: String,
}

/// Земля по рецепту `model` (Фб.8): файл `models/<model>.rrecipe` генератора «местность».
fn land_recipe(
    dir: Option<&Path>,
    model: &str,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<reyvec_sdf::recipe::land::Land, String> {
    use reyvec_sdf::recipe::{RecipeFile, land};
    let path = reyvec_sdf::shape_model::recipe_path(dir.unwrap_or(Path::new(".")), model)
        .map_err(|e| format!("земля: {e}"))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("земля: рецепт «{model}» ({}): {e}", path.display()))?;
    files.push(path);
    let recipe = RecipeFile::parse(&text).map_err(|e| format!("земля, рецепт «{model}»: {e}"))?;
    if recipe.generator != land::NAME {
        return Err(format!(
            "земля, рецепт «{model}»: генератор «{}», а земле нужен «{}»",
            recipe.generator,
            land::NAME
        ));
    }
    let values = recipe
        .values()
        .map_err(|e| format!("земля, рецепт «{model}»: {e}"))?;
    Ok(land::Land::new(recipe.seed, &values))
}

/// Сколько слов буфера сцены отдать земле (10.14): буфер держит 2 млн слов на всё. Карта
/// крупнее берёт каждую вторую точку (шаг вдвое), пока не влезет.
pub const TERRAIN_WORDS: usize = 1 << 20;

/// Земля сцены: карта высот и её раздел для лучей видеокарты.
#[derive(Clone, Debug, PartialEq)]
struct SceneTerrain {
    map: reyvec_terrain::HeightMap,
    rays: std::sync::Arc<reyvec_terrain::TerrainRays>,
    /// Текущая вода (10.20): описание, номер материала и уровень моря.
    flow: Option<(reyvec_terrain::FlowDesc, u32, Option<f32>)>,
}

impl SceneTerrain {
    /// `dir` — папка файла сцены (у земли по рецепту, Фб.8, рецепт лежит в её `models`);
    /// прочитанный рецепт ложится в `files`, чтобы правка его перечитывала сцену.
    fn new(
        entry: &TerrainEntry,
        file_materials: &[MaterialEntry],
        dir: Option<&Path>,
        files: &mut Vec<std::path::PathBuf>,
    ) -> Result<Self, String> {
        if entry.layers.is_empty() {
            return Err("земля: нужен хотя бы один слой (layers)".into());
        }
        let mut layer_materials = Vec::new();
        let mut rules = Vec::new();
        for (i, l) in entry.layers.iter().enumerate() {
            let Some(m) = file_materials.iter().position(|e| e.name == l.material) else {
                return Err(format!(
                    "земля, слой {}: нет материала «{}» (есть: {})",
                    i + 1,
                    l.material,
                    names(file_materials)
                ));
            };
            layer_materials.push(m as u32);
            rules.push(reyvec_terrain::LayerRule {
                above: l.above.unwrap_or(f32::NEG_INFINITY),
                below: l.below.unwrap_or(f32::INFINITY),
                slope: l.slope,
            });
        }
        let mut map = reyvec_terrain::HeightMap::new(&entry.land, rules)
            .map_err(|e| format!("земля: {e}"))?;
        if let reyvec_terrain::HeightShape::Recipe { model } = &entry.land.shape {
            let land = land_recipe(dir, model, files)?;
            map.fill(|x, z| land.height(x, z));
        }
        if let Some(e) = &entry.erosion {
            let sand = match &e.sand {
                Some(name) => Some(
                    entry
                        .layers
                        .iter()
                        .position(|l| &l.material == name)
                        .ok_or_else(|| format!("эрозия: материала «{name}» нет среди слоёв"))?,
                ),
                None => None,
            };
            reyvec_terrain::erode(&mut map, e, sand, entry.water.as_ref().map(|w| w.level))?;
        }
        // Почвы (Мт.5) показывают слои по глубине под нетронутой поверхностью: она — как
        // земля была до лепки кистью (эрозия — природа, лепка — раскоп).
        let soil = layer_materials.iter().any(|&m| {
            file_materials[m as usize]
                .solid
                .as_ref()
                .is_some_and(|s| s.source == reyvec_sdf::solid_material::SolidSource::Earth)
        });
        let untouched = soil.then(|| map.clone());
        for s in &entry.sculpt {
            for edit in s.edits() {
                map.apply(&edit);
            }
        }
        for (i, p) in entry.paint.iter().enumerate() {
            let Some(layer) = entry.layers.iter().position(|l| l.material == p.material) else {
                return Err(format!(
                    "земля, пятно {}: материала «{}» нет среди слоёв",
                    i + 1,
                    p.material
                ));
            };
            map.paint(p.at[0], p.at[1], p.radius, Some(layer));
        }
        for (i, c) in entry.cuts.iter().enumerate() {
            map.add_cut(*c)
                .map_err(|e| format!("земля, вырез {}: {e}", i + 1))?;
        }
        map.take_dirty();
        let mut rays = match &untouched {
            Some(u) => reyvec_terrain::TerrainRays::with_untouched(
                &map,
                u,
                &layer_materials,
                TERRAIN_WORDS,
            ),
            None => reyvec_terrain::TerrainRays::new(&map, &layer_materials, TERRAIN_WORDS),
        };
        if let Some(w) = &entry.water {
            let Some(m) = file_materials.iter().position(|e| e.name == w.material) else {
                return Err(format!(
                    "вода: нет материала «{}» (есть: {})",
                    w.material,
                    names(file_materials)
                ));
            };
            let sea = reyvec_terrain::Sea::new(w)?;
            rays.set_sea(Some(&sea), m as u32);
        }
        let flow = match &entry.flow {
            Some(f) => {
                let Some(m) = file_materials.iter().position(|e| e.name == f.material) else {
                    return Err(format!(
                        "текущая вода: нет материала «{}» (есть: {})",
                        f.material,
                        names(file_materials)
                    ));
                };
                Some((f.clone(), m as u32, entry.water.as_ref().map(|w| w.level)))
            }
            None => None,
        };
        let rays = std::sync::Arc::new(rays);
        Ok(Self { map, rays, flow })
    }
}

/// Дальность дымки по умолчанию, м (как было всегда: `exp(-0.00025 · t²)`).
pub const HAZE: f32 = 63.2456;

fn haze() -> f32 {
    HAZE
}

fn yes() -> bool {
    true
}

/// Камера сцены в файле: где глаз и куда смотрит.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraEntry {
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
}

/// Камера уровня (Кам.1): стоит в `eye` и смотрит на `look_at`, угол обзора `fov`
/// (градусы по вертикали; 0 — как у игры, 60°). Пока герой в коробке `zone`, кадр
/// показывает эта камера (неподвижный угол, как в старых приключенческих играх), вышел —
/// снова камера за плечом. `follow: true` — камера стоит на месте, но поворачивается
/// за героем. `blend` — сколько секунд кадр плавно переходит к ней и обратно (0 — сразу).
/// Скрипт включает камеру по имени: `scene.camera("у ворот", 1.5)`, `scene.camera()` —
/// обратно к герою.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Camera3Entry {
    pub name: String,
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
    pub fov: f32,
    pub zone: Option<CameraBox>,
    pub follow: bool,
    pub blend: f32,
}

impl Default for Camera3Entry {
    fn default() -> Self {
        Self {
            name: String::new(),
            eye: [0.0, 2.0, 6.0],
            look_at: [0.0, 1.0, 0.0],
            fov: 0.0,
            zone: None,
            follow: false,
            blend: 0.6,
        }
    }
}

/// Коробка зоны камеры: середина `at` и размеры `size`, метры.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraBox {
    pub at: [f32; 3],
    pub size: [f32; 3],
}

impl CameraBox {
    /// Точка в коробке (края входят).
    pub fn contains(&self, p: [f32; 3]) -> bool {
        (0..3).all(|i| (p[i] - self.at[i]).abs() <= self.size[i] * 0.5)
    }

    /// Объём: из нескольких зон, где стоит герой, выигрывает самая маленькая.
    pub fn volume(&self) -> f32 {
        self.size.iter().product()
    }
}

impl Camera3Entry {
    /// Угол обзора по вертикали, радианы (0 в файле — как у игры).
    pub fn fov_y(&self) -> f32 {
        if self.fov > 0.0 {
            self.fov.to_radians()
        } else {
            reyvec_sdf::camera3d::DEFAULT_FOV_Y
        }
    }
}

/// Камеры уровня (Кам.1): имена есть и не повторяются, числа конечные, глаз не на месте
/// взгляда, зона с размерами больше нуля, угол обзора от 10° до 120°.
fn check_cameras(cameras: &[Camera3Entry]) -> Result<(), String> {
    for (i, c) in cameras.iter().enumerate() {
        let label = if c.name.is_empty() {
            format!("камера №{}", i + 1)
        } else {
            format!("камера «{}»", c.name)
        };
        if c.name.trim().is_empty() {
            return Err(format!(
                "{label}: нужно имя (name) — по нему её включает скрипт"
            ));
        }
        if cameras[..i].iter().any(|o| o.name == c.name) {
            return Err(format!("{label}: такое имя уже есть у другой камеры"));
        }
        let fin = |v: &[f32; 3]| v.iter().all(|x| x.is_finite());
        if !fin(&c.eye) || !fin(&c.look_at) {
            return Err(format!("{label}: eye и look_at — три числа"));
        }
        if Vec3::from(c.eye).distance(Vec3::from(c.look_at)) < 1e-3 {
            return Err(format!(
                "{label}: look_at совпадает с eye — некуда смотреть"
            ));
        }
        if c.fov != 0.0 && !(10.0..=120.0).contains(&c.fov) {
            return Err(format!(
                "{label}: fov — от 10 до 120 градусов (0 — как у игры)"
            ));
        }
        if !(c.blend.is_finite() && (0.0..=10.0).contains(&c.blend)) {
            return Err(format!("{label}: blend — от 0 до 10 секунд"));
        }
        if let Some(z) = &c.zone
            && !(fin(&z.at) && z.size.iter().all(|v| v.is_finite() && *v > 0.0))
        {
            return Err(format!("{label}: zone: size — три размера больше нуля"));
        }
    }
    Ok(())
}

/// Герой 3D от третьего лица (Жн.23): где стоят его ноги при открытии сцены, какой
/// предмет сцены — его тело (`body`: имя; предмет едет за героем и не мешает ему
/// ходить), как далеко камера (`distance`, м) и на какой высоте над ногами она
/// смотрит (`height`, м). Колесо мыши приближает от `near` до `far`. `climb` — до
/// уступа какой высоты над ногами герой дотягивается и влезает (Жн.24, 0 — не лазает).
/// Предмет с меткой `"лестница"` (коробка) — лестница: у неё «вперёд» ведёт вверх.
/// `limbs` — руки и ноги отдельными предметами (Жн.25): на ходу качаются, в прыжке и
/// на уступе встают в позу; тело `body` на ходу чуть подпрыгивает. `air_jumps` —
/// прыжки в воздухе. `dash` — сколько секунд длится рывок (клавиша X, 12 м/с; 0 — нет).
/// `locked` — какие умения закрыты, пока их не откроет память игры, как у героя 2D
/// (Жн.24): `"ledge"` (уступы), `"double_jump"` (прыжки в воздухе), `"dash"` (рывок);
/// уровни выше первого у прыжка в воздухе дают ещё прыжок, у рывка — рывок длиннее.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Hero3Entry {
    pub at: [f32; 3],
    pub body: String,
    pub distance: f32,
    pub height: f32,
    pub near: f32,
    pub far: f32,
    pub climb: f32,
    pub air_jumps: u32,
    pub dash: f32,
    pub locked: Vec<String>,
    /// Зоны камеры (Жн.15 в 3D): в коробке зоны камера за плечом встаёт на свои
    /// расстояние и высоту (в тесной комнате — ближе, на поляне — дальше).
    pub zones: Vec<CameraZone3>,
    /// Оружие героя (Жн.16 в 3D): строка таблицы предметов `predmety` с уроном
    /// `uron` и длиной удара `dlina` (м). Пусто — урон 1 и 1,8 м.
    pub weapon: String,
    pub limbs: Vec<Limb3Entry>,
    /// Герой — модель со скелетом (Жн.25): модель сцены `mesh` едет за героем, а
    /// анимации файла играют по тому, что он делает.
    pub model: HeroModel3,
    /// Здоровье героя (Жн.16 в 3D): сколько ударов врагов выдержит; 0 — неуязвим.
    /// Кончилось — герой снова в `at`, здоровье полное.
    pub health: u32,
}

/// Зона акустики (Зф.2): коробка с серединой `at` и размерами `size`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundZoneEntry {
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub acoustics: reyvec_frame::AcousticsDesc,
}

/// Зона акустики готовой сцены: коробка и что в ней слышно.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundZone3 {
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub acoustics: reyvec_frame::Acoustics,
}

impl SoundZone3 {
    fn contains(&self, p: [f32; 3]) -> bool {
        (0..3).all(|i| (p[i] - self.at[i]).abs() <= self.size[i] * 0.5)
    }

    /// Что слышно там, где уши `ear`: самая маленькая из зон `zones`, где они, иначе
    /// `base` (акустика сцены).
    pub fn pick(
        zones: &[Self],
        ear: [f32; 3],
        base: reyvec_frame::Acoustics,
    ) -> reyvec_frame::Acoustics {
        zones
            .iter()
            .filter(|z| z.contains(ear))
            .min_by(|a, b| {
                let v = |z: &Self| z.size.iter().product::<f32>();
                v(a).total_cmp(&v(b))
            })
            .map_or(base, |z| z.acoustics)
    }
}

/// Зона камеры героя 3D (Жн.15): коробка с серединой `at` и размерами `size`, в ней
/// камера за плечом на `distance` м и смотрит на высоте `height` м над ногами.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraZone3 {
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub distance: f32,
    pub height: f32,
}

impl CameraZone3 {
    fn contains(&self, p: [f32; 3]) -> bool {
        (0..3).all(|i| (p[i] - self.at[i]).abs() <= self.size[i] * 0.5)
    }
}

impl Hero3Entry {
    /// Расстояние и высота камеры, когда ноги героя в `feet` (Жн.15): самая маленькая
    /// зона, где он стоит, иначе свои `distance` и `height`.
    pub fn camera_at(&self, feet: [f32; 3]) -> (f32, f32) {
        self.zones
            .iter()
            .filter(|z| z.contains(feet))
            .min_by(|a, b| {
                let v = |z: &CameraZone3| z.size.iter().product::<f32>();
                v(a).total_cmp(&v(b))
            })
            .map_or((self.distance, self.height), |z| (z.distance, z.height))
    }
}

/// Рука или нога героя 3D (Жн.25): предмет `body` в тех же координатах, что тело
/// героя (ноги в нуле, лицом к +Z), качается вокруг оси X через `pivot` (плечо,
/// бедро): на ходу на `swing` градусов вперёд-назад со сдвигом `phase` (доля шага:
/// у левой ноги 0, у правой 0.5, руки наоборот), в воздухе стоит на `jump`, на
/// уступе и лестнице — на `climb` градусов.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limb3Entry {
    pub body: String,
    pub pivot: [f32; 3],
    pub swing: f32,
    pub phase: f32,
    pub jump: f32,
    pub climb: f32,
    /// Поза удара (Жн.16 в 3D), градусы: рука взлетает к ней и возвращается.
    pub strike: f32,
}

impl Default for Limb3Entry {
    fn default() -> Self {
        Self {
            body: String::new(),
            pivot: [0.0, 0.8, 0.0],
            swing: 30.0,
            phase: 0.0,
            jump: -20.0,
            climb: -150.0,
            strike: 0.0,
        }
    }
}

impl Default for Hero3Entry {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            body: String::new(),
            distance: 4.0,
            height: 1.5,
            near: 1.5,
            far: 9.0,
            climb: 1.6,
            air_jumps: 0,
            dash: 0.0,
            locked: Vec::new(),
            zones: Vec::new(),
            weapon: String::new(),
            limbs: Vec::new(),
            model: HeroModel3::default(),
            health: 0,
        }
    }
}

/// Герой-модель со скелетом (Жн.25): какая модель сцены (`mesh`, имя из `meshes`) и
/// какие анимации её файла играют: стоит (`idle`), идёт (`walk`, один круг анимации —
/// полный шаг левой и правой, шаги идут с землёй, а не с часами), в воздухе (`air`), на
/// уступе и лестнице (`climb`), удар (`strike`, за время удара — один раз). Пустое имя —
/// вместо него `idle`. Пустой `mesh` — героя-модели нет.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct HeroModel3 {
    pub mesh: String,
    pub idle: String,
    pub walk: String,
    pub air: String,
    pub climb: String,
    pub strike: String,
}

/// Полигональная модель (7.6ж): многогранник, материал, место, поворот, движение.
/// `shadow: false` — без тени (заменителя SDF нет). У модели из файла (`Model`, 8.14)
/// материал можно не писать: тогда цвета берутся из материалов файла.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshEntry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default)]
    pub turn: [f32; 3],
    pub mesh: Mesh3,
    #[serde(default)]
    pub bob: Bob,
    #[serde(default)]
    pub circle: Circle,
    #[serde(default)]
    pub spin: [f32; 3],
    #[serde(default = "yes")]
    pub shadow: bool,
    /// В руке (И.7г): `at` и `turn` — от камеры (x вправо, y вверх, −z — куда она
    /// смотрит), модель ездит вместе с ней и показывается, когда её достали
    /// ([`SpaceScene::set_hand`]). Тени у неё нет.
    #[serde(default)]
    pub held: bool,
    /// Модель со скелетом (Жн.25): какая анимация файла играет по кругу (`play:
    /// "Walk"`). Пусто — модель стоит в позе покоя. Тень — от позы покоя.
    #[serde(default)]
    pub play: String,
    /// Твёрдая ли модель (С.9п): по умолчанию — формами столкновений из файла (узлы
    /// `UCX_…`), если они там есть. Твёрдой бывает только неподвижная модель без скелета.
    #[serde(default)]
    pub solid: MeshSolid,
    /// Во сколько раз дальше модель держит подробную версию (С.9у): 2 — упрощённые
    /// включаются вдвое дальше (важная модель, на неё смотрят), 0.5 — вдвое ближе
    /// (мелочь вокруг). Работает, если в файле есть дальние версии.
    #[serde(default = "one")]
    pub far: f32,
}

/// Чем модель сталкивается (С.9п).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MeshSolid {
    /// Формы столкновений из файла (узлы `UCX_…`), а если их нет — ничем.
    #[default]
    Auto,
    /// Не твёрдая: сквозь неё проходят.
    None,
    /// Коробка по краям модели.
    Box,
    /// Выпуклая оболочка всей модели.
    Hull,
    /// Сами треугольники модели (точно, но дороже всего).
    Mesh,
}

/// Форма столкновений модели в её координатах (размер уже учтён).
#[derive(Clone, Debug, PartialEq)]
pub enum MeshSolidShape {
    /// Выпуклые оболочки точек: у каждого списка своя.
    Hulls(Vec<Vec<Vec3>>),
    /// Коробка от `lo` до `hi`.
    Box { lo: Vec3, hi: Vec3 },
    /// Треугольники.
    Mesh {
        vertices: Vec<Vec3>,
        triangles: Vec<[u32; 3]>,
    },
}

/// Твёрдая модель сцены (С.9п): где стоит, как повёрнута (градусы, как у модели) и чем
/// сталкивается.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshSolidPlace {
    pub mesh: usize,
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub shape: std::sync::Arc<MeshSolidShape>,
}

/// Упрощённые версии модели (С.9п): где в общих частях лежит каждая подробность
/// (`levels[0]` — полная модель, дальше `_LOD1`…) и шар модели, по которому
/// подробность выбирается от расстояния до глаза.
#[derive(Clone, Debug, PartialEq)]
struct MeshLods {
    levels: Vec<(usize, usize)>,
    center: Vec3,
    radius: f32,
}

/// Какая подробность модели видна (С.9п): 0 — полная. Видимый размер — радиус шара
/// модели, делённый на расстояние: каждый раз, как он вдвое меньше прошлой границы
/// (первая — [`LOD_SIZE`]), — следующая версия, сколько их есть.
pub fn lod_for(radius: f32, distance: f32, levels: usize) -> usize {
    if levels <= 1 || radius <= 0.0 {
        return 0;
    }
    let size = radius / distance.max(1e-3);
    let mut k = 0;
    let mut edge = LOD_SIZE;
    while k + 1 < levels && size < edge {
        k += 1;
        edge *= 0.5;
    }
    k
}

/// Видимый размер (радиус / расстояние), меньше которого модель показывается первой
/// упрощённой версией: модель радиусом 1 м — дальше 10 м, второй — дальше 20 м.
pub const LOD_SIZE: f32 = 0.1;

/// Модель со скелетом в сцене (Жн.25): скелет, играющая анимация и части с привязкой к
/// костям (в том же порядке, что части [`SceneMesh::parts`]).
#[derive(Clone, Debug, PartialEq)]
struct MeshPose {
    skeleton: std::sync::Arc<reyvec_sdf::model3d::Skeleton>,
    /// Анимация из `play`; `None` — поза покоя.
    clip: Option<usize>,
    parts: Vec<reyvec_sdf::model3d::ModelPart>,
}

/// Модель в один момент: треугольники в мире и номер материала.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshFrame {
    pub triangles: Vec<[Vec3; 3]>,
    pub material: u32,
    /// Нормали вершин тех же треугольников (в мире, 8.14б). Пусто — грани плоские.
    pub normals: Vec<[Vec3; 3]>,
    /// Точки текстуры вершин тех же треугольников (8.14б2). Пусто — без текстуры.
    pub uvs: Vec<[Vec2; 3]>,
}

/// Модель сцены, готовая к кадрам: части по материалам (номер материала и треугольники в
/// координатах модели) и заменители для теней.
#[derive(Clone, Debug, PartialEq)]
struct SceneMesh {
    entry: MeshEntry,
    /// Части по материалам в координатах модели.
    parts: Vec<MeshFrame>,
    /// Те же части для видеокарты (С.9е), если форма модели не меняется (модель из
    /// файла без скелета): кадр даёт ей только место ([`ModelPlace`]), а не треугольники.
    /// Одинаковые модели сцены делят одни части.
    shared: Option<SharedParts>,
    /// Заменители из плоскостей граней выпуклых кусков (7.6ж, 8.14) — для сравнения с
    /// кирпичом и для моделей, у которых кирпича нет.
    proxies: Vec<Shape3>,
    /// «Кирпич поля» модели (8.15): один заменитель на всю модель.
    brick: Option<Shape3>,
    /// Середина верха модели в её координатах (И.9б: значок над станком).
    top: Vec3,
    /// Скелет и анимация (Жн.25).
    pose: Option<MeshPose>,
    /// Купы листвы (Фб.2в): сетки подробностью 1, 2, 3 — три части одних общих частей
    /// (на видеокарту грузятся один раз, кадр выбирает часть, [`ModelPlace::only`]) —
    /// и середина куп в координатах модели: по ней подробность от расстояния до глаза.
    lod: Option<(SharedParts, Vec3)>,
    /// Упрощённые версии модели из файла (С.9п): лежат в тех же общих частях
    /// [`SceneMesh::shared`] после полной.
    lods: Option<MeshLods>,
    /// Форма столкновений (С.9п), если модель твёрдая.
    solid: Option<std::sync::Arc<MeshSolidShape>>,
}

/// Экран интерфейса в мире (И.7): какой экран `ui/<ui>.rui`, в картинку какого размера и
/// какая текстура сцены (номер в [`SpaceScene::textures`] плюс 1, как
/// `Material3::texture`) его показывает.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldScreen {
    /// Экран `ui/<ui>.rui`.
    pub ui: String,
    /// Имя живого экрана (данные, прокрутка, нажатия): у каждого экрана в мире своё —
    /// `ui`, `ui#2`…; у общих (`shared`) — `ui`. По нему игра держит экраны, а видеокарта
    /// кладёт картинку на стекло. Файл по имени — [`screen_file`].
    pub key: String,
    /// Один экран на все общие с тем же `ui`.
    pub shared: bool,
    pub pixels: [u32; 2],
    pub texture: u32,
    /// Номер модели экрана в сцене: где он стоит и как повёрнут (для мыши, И.7б).
    mesh: usize,
    /// Ширина и высота экрана, м.
    size: [f32; 2],
    /// Середина стекла в координатах модели (у монитора — перед корпусом).
    center: Vec3,
}

/// Куда в экран интерфейса в мире смотрит луч (И.7б).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenHit {
    /// Номер экрана в [`SpaceScene::screens`].
    pub screen: usize,
    /// Точка на картинке экрана: (0, 0) — левый верхний угол, (1, 1) — правый нижний.
    pub uv: [f32; 2],
    /// Расстояние от начала луча, м.
    pub distance: f32,
}

/// Где стоит экран в мире и куда смотрит (И.7в).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenFace {
    /// Середина экрана.
    pub center: Vec3,
    /// Куда смотрит лицо экрана (длина 1).
    pub normal: Vec3,
    /// Верх экрана (длина 1).
    pub up: Vec3,
    /// Ширина и высота, м.
    pub size: [f32; 2],
}

/// Дальше луч мыши экраны в мире не ищет, м.
const SCREEN_REACH: f32 = 200.0;

/// Больше точек по стороне у картинки экрана в мире не бывает.
pub const MAX_SCREEN_PIXELS: u32 = 2048;

/// Корпус монитора без своего материала: тёмный пластик (линейный цвет, как #1B1D22).
const MONITOR_BODY: [f32; 3] = [0.0109, 0.0123, 0.0159];
/// Стекло выключенного монитора (без экрана).
const MONITOR_OFF: [f32; 3] = [0.004, 0.0045, 0.006];

/// Экран интерфейса в мире (И.7а, монитор — тоже): тёмная заглушка-картинка, запись в
/// [`SpaceScene::screens`] и материал «картинка экрана». Возвращает номер материала.
fn world_screen(
    textures: &mut Vec<std::sync::Arc<reyvec_sdf::model3d::ModelTexture>>,
    screens: &mut Vec<WorldScreen>,
    materials: &mut Vec<Material3>,
    (ui, size, pixels, glow, shared): (&str, [f32; 2], [u32; 2], f32, bool),
    mesh: usize,
    center: Vec3,
) -> u32 {
    let pixels = if pixels == [0, 0] {
        let k = 1024.0 / size[0].max(size[1]);
        [
            (size[0] * k).round().max(1.0) as u32,
            (size[1] * k).round().max(1.0) as u32,
        ]
    } else {
        pixels.map(|p| p.clamp(1, MAX_SCREEN_PIXELS))
    };
    // Заглушка: тёмный экран, пока картинки нет.
    textures.push(std::sync::Arc::new(reyvec_sdf::model3d::ModelTexture {
        image: usize::MAX - screens.len(),
        width: 1,
        height: 1,
        levels: vec![vec![6, 7, 9, 255]],
        linear: false,
        coverage: None,
    }));
    let texture = textures.len() as u32;
    let key = screen_key(screens, ui, shared);
    screens.push(WorldScreen {
        ui: ui.to_owned(),
        key,
        shared,
        pixels,
        texture,
        mesh,
        size,
        center,
    });
    materials.push(Material3 {
        texture,
        ..plain_material([1.0; 3], glow.max(0.0), 0.0, 0.0)
    });
    materials.len() as u32 - 1
}

/// Имя живого экрана для нового экрана в мире `ui`. Общие (`shared`) — просто `ui`:
/// один экран на всех. Свой — `ui` у первого, если общего с тем же `ui` нет, дальше
/// `ui#2`, `ui#3`… по порядку в файле. Так второй монитор не сбивает первый: тот
/// остаётся `ui`, пока стоит в файле раньше.
fn screen_key(screens: &mut [WorldScreen], ui: &str, shared: bool) -> String {
    if shared {
        // Общий появился после своего, который занял `ui`: свой уступает имя.
        let taken: Vec<String> = screens.iter().map(|s| s.key.clone()).collect();
        if let Some(own) = screens.iter_mut().find(|s| !s.shared && s.key == ui) {
            own.key = (2..)
                .map(|n| format!("{ui}#{n}"))
                .find(|k| !taken.contains(k))
                .unwrap_or_default();
        }
        return ui.to_owned();
    }
    let taken = |k: &str| screens.iter().any(|s| s.key == k);
    if !taken(ui) {
        return ui.to_owned();
    }
    (2..)
        .map(|n| format!("{ui}#{n}"))
        .find(|k| !taken(k))
        .unwrap_or_default()
}

/// Файл живого экрана по его имени ([`WorldScreen::key`]): `menu#2` → `menu`.
pub fn screen_file(key: &str) -> &str {
    key.rsplit_once('#').map_or(key, |(ui, n)| {
        if n.bytes().all(|b| b.is_ascii_digit()) && !n.is_empty() {
            ui
        } else {
            key
        }
    })
}

/// Материал без сетки, текстуры и твёрдости: цвет (линейный), свечение, блеск,
/// шероховатость.
fn plain_material(color: [f32; 3], glow: f32, shine: f32, rough: f32) -> Material3 {
    Material3 {
        color,
        glow,
        grid: false,
        texture: 0,
        shine,
        rough,
        bulb: false,
        solid: None,
        maps: Default::default(),
    }
}

/// Сцена, готовая к кадрам: материалы по номерам, лампы и предметы с номерами материалов.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceScene {
    pub materials: Vec<Material3>,
    lamps: Vec<LampEntry>,
    /// Цвет каждой лампы (линейный).
    lamp_colors: Vec<[f32; 3]>,
    /// Номер материала шарика каждой лампы (если шарик есть).
    bulbs: Vec<Option<u32>>,
    objects: Vec<ObjectEntry>,
    /// Запасы тел образцов (С.6г).
    pools: Vec<SpawnPool>,
    /// Части уровня с подгрузкой (Ур.13б).
    streams: Vec<StreamPart>,
    object_materials: Vec<u32>,
    meshes: Vec<SceneMesh>,
    /// Заметки о чтении файла для журнала (например, у каких кусков моделей нет тени).
    pub notes: Vec<String>,
    /// Текстуры цвета моделей (8.14б2): на них ссылаются материалы (`Material3::texture`).
    pub textures: Vec<std::sync::Arc<reyvec_sdf::model3d::ModelTexture>>,
    /// Экраны интерфейса в мире (И.7): у каждого своя текстура в [`Self::textures`] —
    /// заглушка, вместо которой видеокарта ставит картинку экрана.
    pub screens: Vec<WorldScreen>,
    /// Кирпичи поля моделей (8.15): видеокарта загружает их картинки и ставит номера
    /// ([`reyvec_sdf::brick3d::Brick::set_texture`]). Одна модель одного размера — один кирпич.
    pub bricks: Vec<BrickRef>,
    /// Тени моделей от плоскостей граней, как до 8.15 (для сравнения на панели); обычно
    /// (false) — от кирпичей поля.
    pub plane_shadows: bool,
    /// Модели из файлов собираются в кадре треугольниками, как до С.9е (для сравнения);
    /// обычно (false) неподвижные по форме лежат на видеокарте и кадр даёт только места.
    pub models_per_frame: bool,
    /// Камера из файла (если записана).
    pub camera: Option<CameraEntry>,
    /// Сетка отсева выключена в файле (`culling: false`).
    pub culling_off: bool,
    /// Отсев по взгляду выключен в файле (`view_culling: false`).
    pub view_culling_off: bool,
    /// Лучи глаза вычислительным шейдером (7.6м; `compute: false` — пиксельным).
    pub compute: bool,
    /// Дальность дымки, м ([`SpaceFile::haze`]).
    pub haze: f32,
    /// Акустика сцены и её зоны (Зф.2).
    pub acoustics: reyvec_frame::Acoustics,
    pub sound_zones: Vec<SoundZone3>,
    /// Файлы моделей форм (М.0), которые сцена прочитала.
    pub model_files: Vec<std::path::PathBuf>,
    /// Имена материалов файла по номерам, вместе с материалами моделей форм
    /// («модель/материал»); без материалов glTF и лампочек.
    pub material_names: Vec<String>,
    /// Где камера и насколько достано то, что в руке (И.7г).
    pub(crate) hand: Hand,
    /// Папка файла сцены: от неё пути скриптов (10.4).
    pub dir: Option<std::path::PathBuf>,
    /// Земля картой высот (10.13).
    terrain: Option<SceneTerrain>,
    /// Герой от третьего лица (Жн.23).
    pub hero: Option<Hero3Entry>,
    /// Камеры уровня (Кам.1).
    pub cameras: Vec<Camera3Entry>,
    /// Название для игрока.
    pub title: Option<String>,
    /// Модели, которые ведёт мир игры (Жн.25), до следующего кадра.
    mesh_places: Vec<MeshPlace>,
    /// Невидимые формы только для тени (Фб.2в: тень кроны дерева из рецепта): номер
    /// предмета, за которым они ездят, и форма в его координатах.
    shadow_shapes: Vec<(usize, Shape3)>,
    /// Твёрдые тела уровня из блоков (Кб.2): их детали — предметы с `ghost`.
    solids: Vec<crate::block_solids::Solid>,
    /// Сетки блоков сцены (Кб.8): предметы с `blocks_first` до конца, твёрдые тела с
    /// `solids_first` до конца.
    blocks: crate::block_world::BlockWorld,
    blocks_first: usize,
    solids_first: usize,
    /// Где глаз для подробности куп листвы (Фб.2в); `None` — подробность из файла.
    view: Option<Vec3>,
    /// Копии материалов, которые сделали следы на ходу ([`Self::mark`]): каждая — одной
    /// детали, следующий след на ней меняет её на месте.
    mark_copies: Vec<u32>,
    /// Сколько выемок на ходу у каждого предмета (по номеру предмета).
    mark_holes: Vec<usize>,
    /// Эффекты прямо в мире (Эф.3) с прочитанными файлами.
    pub effects: Vec<crate::effects::SceneEffect>,
    /// Комната за окном и окна с интерьером (ФИ.2) — как в файле.
    pub room: Option<crate::interiors::RoomEntry>,
    pub interiors: Vec<crate::interiors::Interior>,
}

/// Камера и руки для моделей «в руке» (И.7г, [`MeshEntry::held`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    /// Где глаз.
    pub eye: Vec3,
    /// Поворот камеры: столбцы — вправо, вверх, назад (от того, куда она смотрит).
    pub turn: glam::Mat3,
    /// 0 — убрано вниз, за кадр; 1 — в руке.
    pub lift: f32,
    /// 0 — в руке; 1 — экран в руке поднесён к лицу и занимает почти весь кадр.
    pub face: f32,
    /// Ширина кадра, делённая на высоту: от неё — как близко подносить к лицу.
    pub aspect: f32,
}

impl Default for Hand {
    fn default() -> Self {
        Self {
            eye: Vec3::ZERO,
            turn: glam::Mat3::IDENTITY,
            lift: 0.0,
            face: 0.0,
            aspect: 16.0 / 9.0,
        }
    }
}

/// Насколько ниже места в руке уезжает убранное, м: за нижний край кадра.
const HAND_DROP: f32 = 0.9;

/// Части модели для видеокарты и шары частей (С.9е).
type SharedParts = (
    std::sync::Arc<Vec<MeshFrame>>,
    std::sync::Arc<Vec<(Vec3, f32)>>,
);

/// Шар, в котором лежат треугольники `tris`: середина рамки и расстояние до дальней
/// вершины. Пусто — нулевой шар в начале координат.
fn sphere_of(tris: &[[Vec3; 3]]) -> (Vec3, f32) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for v in tris.iter().flatten() {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if lo.x > hi.x {
        return (Vec3::ZERO, 0.0);
    }
    let c = (lo + hi) * 0.5;
    let r = tris
        .iter()
        .flatten()
        .map(|v| v.distance_squared(c))
        .fold(0.0f32, f32::max)
        .sqrt();
    (c, r)
}

/// Модель кадра, треугольники которой лежат на видеокарте (С.9е): её части в
/// координатах модели (одни на все кадры и на все такие же модели) и место.
#[derive(Clone, Debug)]
pub struct ModelPlace {
    pub parts: std::sync::Arc<Vec<MeshFrame>>,
    /// Шар каждой части в координатах модели (середина, радиус): посчитан при загрузке.
    pub bounds: std::sync::Arc<Vec<(Vec3, f32)>>,
    /// Поворот (без увеличения: размер уже в частях).
    pub rot: glam::Mat3,
    pub at: Vec3,
    /// Рисовать только части с номерами от первого до второго, не включая его (Фб.2в:
    /// купы листвы — три подробности в одних частях, кадр выбирает одну; С.9п: упрощённые
    /// версии модели из файла). `None` — все части.
    pub only: Option<(usize, usize)>,
}

impl PartialEq for ModelPlace {
    /// Части сравниваются по адресу: сравнивать сотни тысяч треугольников каждый кадр —
    /// то самое, от чего ушли.
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.parts, &other.parts)
            && self.rot == other.rot
            && self.at == other.at
            && self.only == other.only
    }
}

impl ModelPlace {
    /// Шар части `k` в мире (середина, радиус).
    pub fn part_sphere(&self, k: usize) -> Option<(Vec3, f32)> {
        if self.only.is_some_and(|(a, b)| k < a || k >= b) {
            return None;
        }
        let &(c, r) = self.bounds.get(k)?;
        Some((self.at + self.rot * c, r))
    }

    /// Части в мире — для тех, кому нужны сами треугольники на процессоре (луч до
    /// экрана, зеркала, тесты). Каждый кадр так не делается.
    pub fn world(&self) -> impl Iterator<Item = MeshFrame> + '_ {
        let only = self.only;
        self.parts
            .iter()
            .enumerate()
            .filter(move |(k, _)| only.is_none_or(|(a, b)| (a..b).contains(k)))
            .map(|(_, p)| MeshFrame {
                triangles: p
                    .triangles
                    .iter()
                    .map(|t| t.map(|v| self.at + self.rot * v))
                    .collect(),
                material: p.material,
                normals: p.normals.iter().map(|t| t.map(|n| self.rot * n)).collect(),
                uvs: p.uvs.clone(),
            })
    }
}

/// Что сцена «3D» рисует в один момент.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceFrame {
    pub shapes: Vec<Shape3>,
    pub lamps: Vec<Lamp3>,
    /// Полигональные модели и их заменители для теней (7.6ж): треугольники в мире,
    /// собранные в этом кадре.
    pub meshes: Vec<MeshFrame>,
    /// Модели, треугольники которых уже на видеокарте (С.9е): только места.
    pub models: Vec<ModelPlace>,
    pub proxies: Vec<Shape3>,
    /// По одному на `proxies`: заменитель ли это модели, чьи треугольники лежат на
    /// видеокарте (`models`). Тени моделей через RT-ядра (Тр.1б) такие заменители
    /// убирают: тень дают сами треугольники. Пусто — таких нет.
    pub proxy_on_gpu: Vec<bool>,
    /// Светящиеся предметы без теней (2.5D-вид, 7.9б): глаз их видит, тени и затенение
    /// в углах — нет.
    pub glows: Vec<Shape3>,
    /// Неподвижен ли предмет (8.8б): по одному на `shapes`, потом по одному на `proxies`.
    /// Пусто — не известно (всё считается движущимся). Неподвижное сетка отсева
    /// раскладывает один раз ([`reyvec_sdf::grid3d::GridCache`]).
    pub still: Vec<bool>,
    /// Земля картой высот для лучей (10.14): раздел сцены для видеокарты, один на все кадры.
    pub terrain: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
    /// Текущая вода (10.20): карта верха воды для лучей от потока логики (её ставит
    /// рисование, сцена сама не знает).
    pub flow: Option<std::sync::Arc<reyvec_terrain::TerrainRays>>,
}

/// Свечение шарика лампы: ярче 1, чтобы вокруг был ореол.
const BULB_GLOW: f32 = 4.0;

/// Середина верха модели: по рамке всех её треугольников. Пустая модель — начало
/// координат.
fn model_top(parts: &[MeshFrame]) -> Vec3 {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for v in parts.iter().flat_map(|p| &p.triangles).flatten() {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if lo.x > hi.x {
        return Vec3::ZERO;
    }
    Vec3::new((lo.x + hi.x) * 0.5, hi.y, (lo.z + hi.z) * 0.5)
}

/// Модель сцены для интерфейса над ней (И.9б): имя из файла и середина её верха в мире.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTop {
    pub name: String,
    pub top: Vec3,
}

/// Отрезок луча ближе этого к концу не проверяется: точка значка может касаться самой
/// модели.
const CLEAR_END: f32 = 0.05;

/// Насколько выше точки значка второй луч [`Sight::mark_seen`].
const MARK_SPAN: f32 = 0.35;

/// Что загораживает значки кадра (И.9б): формы кадра и заменители моделей для теней с
/// шарами, в которых они целиком. Шары считаются один раз на кадр, а не на луч.
/// Треугольники моделей не проверяются: значку точности заменителя хватает, а так
/// быстрее. Светящееся без теней ([`SpaceFrame::glows`]) не загораживает.
pub struct Sight<'a> {
    shapes: Vec<(&'a Shape3, Option<(Vec3, f32)>)>,
}

impl SpaceFrame {
    /// Все модели кадра треугольниками в мире: собранные в кадре ([`Self::meshes`]),
    /// потом модели с видеокарты ([`Self::models`]). Для процессора — дорого у больших
    /// моделей, каждый кадр не звать.
    pub fn world_meshes(&self) -> Vec<MeshFrame> {
        let mut out = self.meshes.clone();
        for m in &self.models {
            out.extend(m.world());
        }
        out
    }

    /// Что загораживает значки этого кадра (И.9б).
    pub fn sight(&self) -> Sight<'_> {
        Sight {
            shapes: self
                .shapes
                .iter()
                .chain(&self.proxies)
                .map(|s| (s, s.bounds()))
                .collect(),
        }
    }
}

impl Sight<'_> {
    /// Виден ли значок в точке `point` из точки камеры `eye`: виден, если до камеры
    /// доходит луч из самой точки или из точки чуть выше. Так тонкая труба, прошедшая
    /// ровно перед точкой, значок не прячет, а стена и колонна — прячут.
    pub fn mark_seen(&self, point: Vec3, eye: Vec3) -> bool {
        self.clear_between(point, eye) || self.clear_between(point + Vec3::Y * MARK_SPAN, eye)
    }

    /// Ничто не встаёт между точками `from` и `to`.
    pub fn clear_between(&self, from: Vec3, to: Vec3) -> bool {
        let span = to - from;
        let reach = span.length() - CLEAR_END;
        if reach <= 0.0 {
            return true;
        }
        let dir = span / span.length();
        // Сначала шары, в которых формы целиком: до отрезка дотягиваются немногие.
        let near: Vec<&(&Shape3, Option<(Vec3, f32)>)> = self
            .shapes
            .iter()
            .filter(|(_, b)| match b {
                Some((c, r)) => {
                    let t = (*c - from).dot(dir).clamp(0.0, reach);
                    (from + dir * t).distance_squared(*c) <= r * r
                }
                None => true,
            })
            .collect();
        if near.is_empty() {
            return true;
        }
        let mut t = 0.0;
        for _ in 0..128 {
            if t >= reach {
                return true;
            }
            let p = from + dir * t;
            let d = Self::nearest(&near, p);
            if d < 0.002 {
                return false;
            }
            t += d;
        }
        // Шагов не хватило (луч скользит вдоль стены) — считаем видимым.
        true
    }

    /// Шаг луча из точки `p`: наименьшее расстояние до форм `near`. Форма, до чьего шара
    /// дальше уже найденного, не считается: до неё самой не ближе, чем до шара, и шаг
    /// остаётся безопасным. В Bistro (1296 моделей) на луч приходятся десятки больших
    /// форм, и полный перебор на каждом шаге стоил 4 мс процессора на 16 лучей (5080);
    /// в контейнере на сцене из 1300 моделей 200 лучей — 81 мс → 27 мс.
    fn nearest(near: &[&(&Shape3, Option<(Vec3, f32)>)], p: Vec3) -> f32 {
        let mut best = f32::INFINITY;
        for (s, b) in near {
            if let Some((c, r)) = b
                && p.distance(*c) - r >= best
            {
                continue;
            }
            best = best.min(s.distance(p));
        }
        best
    }
}

/// Двигается ли предмет с такими покачиванием, кругом и вращением.
/// Ошибка «нет такой анимации» со списком тех, что есть.
fn no_clip(label: &str, name: &str, skeleton: &reyvec_sdf::model3d::Skeleton) -> String {
    let list: Vec<&str> = skeleton.clips.iter().map(|c| c.name.as_str()).collect();
    format!("{label}: нет анимации «{name}» (есть: {})", list.join(", "))
}

/// Форма столкновений модели (С.9п) по её `solid`: из файла (`Auto`), коробка, оболочка
/// или сами треугольники. Движущаяся модель и модель со скелетом твёрдыми не бывают —
/// если просили, в заметки идёт почему.
fn mesh_solid(
    m: &MeshEntry,
    parts: &[MeshFrame],
    hulls: Vec<Vec<Vec3>>,
    still_shape: bool,
    label: &str,
    notes: &mut Vec<String>,
) -> Option<std::sync::Arc<MeshSolidShape>> {
    let points = || {
        parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten().copied())
    };
    let shape = match m.solid {
        MeshSolid::None => return None,
        MeshSolid::Auto if hulls.is_empty() => return None,
        MeshSolid::Auto => MeshSolidShape::Hulls(hulls),
        MeshSolid::Box => {
            let lo = points().fold(Vec3::splat(f32::MAX), Vec3::min);
            let hi = points().fold(Vec3::splat(f32::MIN), Vec3::max);
            if !(lo.cmple(hi).all()) {
                return None;
            }
            MeshSolidShape::Box { lo, hi }
        }
        MeshSolid::Hull => MeshSolidShape::Hulls(vec![points().collect()]),
        MeshSolid::Mesh => {
            let vertices: Vec<Vec3> = points().collect();
            let triangles = (0..vertices.len() as u32 / 3)
                .map(|t| [3 * t, 3 * t + 1, 3 * t + 2])
                .collect();
            MeshSolidShape::Mesh {
                vertices,
                triangles,
            }
        }
    };
    if !still_shape || m.held || moves(&m.bob, &m.circle, &m.spin) {
        notes.push(format!(
            "{label}: твёрдой бывает только неподвижная модель без скелета — столкновений нет"
        ));
        return None;
    }
    Some(std::sync::Arc::new(shape))
}

/// Ставит детали с `on` на точки крепления (Фб.4). Деталь может стоять на детали: порядок
/// — от тех, кто стоит сам, к тем, кто на них; круг из `on` — ошибка.
fn place_on_sockets(
    objects: &mut [ObjectEntry],
    uses: &[Option<(String, std::collections::BTreeMap<String, f32>)>],
    resolver: &reyvec_sdf::shape_model::Resolver,
    meshes: &[MeshEntry],
    dir: Option<&Path>,
) -> Result<(), String> {
    let mut placed: Vec<bool> = objects.iter().map(|o| o.on.is_none()).collect();
    loop {
        let mut progress = false;
        let mut waiting = None;
        for i in 0..objects.len() {
            if placed[i] {
                continue;
            }
            let label = object_label(&objects[i], i);
            let on = objects[i]
                .on
                .clone()
                .expect("не поставлен — значит, есть on");
            // Предмет с точками: другой предмет сцены (модель `Use`) или модель glTF из
            // `meshes` с узлами `SOCKET_<имя>`.
            let (parent_at, parent_turn, model, sockets) = match objects
                .iter()
                .position(|o| o.name == on.object)
            {
                Some(p) => {
                    if p == i {
                        return Err(format!("{label}: on: предмет не встанет сам на себя"));
                    }
                    if !placed[p] {
                        waiting = Some(label);
                        continue;
                    }
                    let parent = &objects[p];
                    if moves(&parent.bob, &parent.circle, &parent.spin) || parent.body.is_some() {
                        return Err(still_only(&label, &on.object));
                    }
                    let (model, params) = uses[p].as_ref().ok_or_else(|| {
                        format!(
                            "{label}: on: у «{}» форма не Use(model: ...) — точек \
                                 крепления нет",
                            on.object
                        )
                    })?;
                    let sockets = resolver
                        .sockets_with(model, params)
                        .cloned()
                        .unwrap_or_default();
                    let model = model.clone();
                    (parent.at, parent.turn, model, sockets)
                }
                None => {
                    let Some(m) = meshes.iter().find(|m| m.name == on.object) else {
                        return Err(format!("{label}: on: предмета «{}» нет в сцене", on.object));
                    };
                    let Mesh3::Model { file, scale } = &m.mesh else {
                        return Err(format!(
                            "{label}: on: «{}» — не модель из файла glTF, точек \
                                 крепления нет",
                            on.object
                        ));
                    };
                    if moves(&m.bob, &m.circle, &m.spin) || m.held {
                        return Err(still_only(&label, &on.object));
                    }
                    let sockets = gltf_sockets(dir, file, *scale)
                        .map_err(|e| format!("{label}: on: «{}»: {e}", on.object))?;
                    (m.at, m.turn, file.clone(), sockets)
                }
            };
            let Some(socket) = sockets.get(&on.socket) else {
                let names: Vec<&str> = sockets.keys().map(String::as_str).collect();
                return Err(format!(
                    "{label}: on: у модели «{model}» нет точки «{}» (есть: {})",
                    on.socket,
                    if names.is_empty() {
                        "никаких".to_string()
                    } else {
                        names.join(", ")
                    }
                ));
            };
            let (at, turn) = socket.place(parent_at, parent_turn, objects[i].at, objects[i].turn);
            objects[i].at = at;
            objects[i].turn = turn;
            placed[i] = true;
            progress = true;
        }
        match (progress, waiting) {
            (_, None) => return Ok(()),
            (true, Some(_)) => {}
            (false, Some(label)) => {
                return Err(format!("{label}: on: детали стоят друг на друге по кругу"));
            }
        }
    }
}

/// Деталь на точке движущегося предмета: пока нельзя.
fn still_only(label: &str, object: &str) -> String {
    format!(
        "{label}: on: «{object}» движется или падает, а детали на точках пока \
         ставятся только на неподвижные предметы"
    )
}

/// Точки крепления модели glTF `file` (узлы `SOCKET_<имя>`) с размером из сцены и из
/// записки импорта, как у самой модели.
fn gltf_sockets(
    dir: Option<&Path>,
    file: &str,
    scale: f32,
) -> Result<std::collections::BTreeMap<String, reyvec_sdf::shape_model::Socket>, String> {
    let full = reyvec_files::path_of(dir, file);
    let note = model_settings(&full)?;
    let z_up = note.up == reyvec_files::import::Up::Z;
    let data = std::fs::read(&full).map_err(|e| format!("файл {}: {e}", full.display()))?;
    reyvec_sdf::model3d::sockets_from_bytes(&data, scale * note.scale, z_up)
}

fn moves(bob: &Bob, circle: &Circle, spin: &[f32; 3]) -> bool {
    bob.period != 0.0 && bob.by != [0.0; 3]
        || circle.period != 0.0 && circle.radius != [0.0; 2]
        || spin.iter().any(|&s| s != 0.0)
}

impl SpaceScene {
    /// Читает текст файла; пути к моделям glTF — от рабочей папки. Ошибка — строка для
    /// человека (где и что не так).
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::parse_in(text, None)
    }

    /// Читает текст файла; пути к моделям glTF — от папки `dir` (папки файла сцены).
    pub fn parse_in(text: &str, dir: Option<&Path>) -> Result<Self, String> {
        Self::parse_with(text, dir, None)
    }

    /// Как [`Self::parse_in`], но файлы моделей `.rshape` берутся из хранилища (Ар.4а):
    /// модель, которая не менялась на диске, не разбирается заново.
    pub fn parse_with(
        text: &str,
        dir: Option<&Path>,
        assets: Option<&reyvec_assets::Assets>,
    ) -> Result<Self, String> {
        // `body: ()` без `Some(…)` (9.15); `Some(…)`, как у камеры, тоже читается.
        let mut file: SpaceFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| e.to_string())?;
        if file.format != "reyvec-space" {
            return Err(format!(
                "format: \"{}\", а нужен \"reyvec-space\"",
                file.format
            ));
        }
        if file.version != 1 {
            return Err(format!(
                "version: {}, а движок знает только 1",
                file.version
            ));
        }
        // Земля — до предметов: сплайны «по земле» (Ур.12) ставят всё на её высоту. Её
        // материалы — из файла сцены (модели дописывают свои в конец, номера не сдвигаются).
        let mut land_files = Vec::new();
        let terrain = file
            .terrain
            .as_ref()
            .map(|t| SceneTerrain::new(t, &file.materials, dir, &mut land_files))
            .transpose()?;
        // Растительность (Ур.11) и сплайны (Ур.12): копии — предметы в конце списка (номера
        // предметов из файла не сдвигаются). Потом части уровня (Ур.13) — за ними.
        file.expand_copies(terrain.as_ref().map(|t| &t.map))?;
        file.expand_blocks(dir, true)?;
        file.expand_parts(dir, &mut Vec::new())?;
        file.expand_zones(dir)?;
        file.expand_states()?;
        let streams = std::mem::take(&mut file.streams);
        // Модели (М.0): ссылки Use раскрываются в деревья, их материалы ложатся в конец
        // списка материалов сцены.
        // Рецепт, который и есть вся форма предмета, может построить ещё сетки и формы для
        // тени (Фб.2в: листва деревьев): они встают рядом с предметом.
        let uses: Vec<Option<(String, std::collections::BTreeMap<String, f32>)>> = file
            .objects
            .iter()
            .map(|o| match &o.shape {
                Shape3::Use { model, params, .. } => Some((model.clone(), params.clone())),
                _ => None,
            })
            .collect();
        let mut resolver = reyvec_sdf::shape_model::Resolver::new(dir, &mut file.materials);
        if let Some(assets) = assets {
            resolver = resolver.with_assets(assets);
        }
        for (i, o) in file.objects.iter_mut().enumerate() {
            let label = object_label(o, i);
            resolver
                .resolve(&mut o.shape)
                .map_err(|e| format!("{label}: {e}"))?;
        }
        for g in &mut file.block_world.grids {
            g.resolve(|s| resolver.resolve(s))?;
        }
        place_on_sockets(&mut file.objects, &uses, &resolver, &file.meshes, dir)?;
        let extras: Vec<(usize, reyvec_sdf::shape_model::RecipeExtras)> = uses
            .iter()
            .enumerate()
            .filter_map(|(i, u)| {
                let (model, params) = u.as_ref()?;
                Some((i, resolver.extras(model, params)?.clone()))
            })
            .collect();
        let mut model_files = resolver.files;
        // Наборы блоков (Кб.1): правка `.rkit` перечитывает сцену, как правка модели.
        model_files.append(&mut file.kit_files);
        model_files.append(&mut land_files);
        let mut shadow_shapes: Vec<(usize, Shape3)> = Vec::new();
        for (i, e) in extras {
            let o = &file.objects[i];
            for (k, m) in e.meshes.into_iter().enumerate() {
                let material = file
                    .materials
                    .get(m.material as usize)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                file.meshes.push(MeshEntry {
                    name: format!("{} · сетка {}", object_label(o, i), k + 1),
                    material,
                    at: o.at,
                    turn: o.turn,
                    mesh: m.mesh,
                    bob: o.bob,
                    circle: o.circle,
                    spin: o.spin,
                    shadow: false,
                    held: false,
                    play: String::new(),
                    solid: MeshSolid::None,
                    far: 1.0,
                });
            }
            if !e.shadows.is_empty() {
                shadow_shapes.push((
                    i,
                    Shape3::Union {
                        shapes: e.shadows,
                        smooth: 0.0,
                    },
                ));
            }
        }
        // Образцы (С.6г): копии образца встают в конец списка предметов — их видят и
        // физика, и рисование; пока скрипт копию не бросил, она спрятана.
        check_cameras(&file.cameras)?;
        if let Some(h) = &file.hero {
            if !h.body.is_empty() && !file.objects.iter().any(|o| o.name == h.body) {
                return Err(format!(
                    "герой (hero): нет предмета «{}» для тела (body)",
                    h.body
                ));
            }
            if !h.model.mesh.is_empty() && !file.meshes.iter().any(|m| m.name == h.model.mesh) {
                return Err(format!(
                    "герой (hero): нет модели «{}» (model: (mesh)) среди meshes",
                    h.model.mesh
                ));
            }
            for l in &h.limbs {
                if !file.objects.iter().any(|o| o.name == l.body) {
                    return Err(format!(
                        "герой (hero): нет предмета «{}» для руки или ноги (limbs)",
                        l.body
                    ));
                }
            }
            let ok = |v: f32| v.is_finite() && v > 0.0;
            if !(ok(h.distance) && ok(h.near) && ok(h.far) && h.near <= h.far) {
                return Err(
                    "герой (hero): distance, near и far — больше нуля, near не больше far"
                        .to_owned(),
                );
            }
        }
        let mut pools: Vec<SpawnPool> = Vec::new();
        for i in 0..file.objects.len() {
            let o = &file.objects[i];
            let Some(spawn) = o.spawn else { continue };
            let label = object_label(o, i);
            if o.name.is_empty() || o.body.is_none() {
                return Err(format!(
                    "{label}: образцу (spawn) нужны имя (name) и тело (body)"
                ));
            }
            if o.button.is_some()
                || o.door.is_some()
                || o.belt.is_some()
                || o.motor.is_some()
                || o.hinge.is_some()
                || o.has_script()
                || !o.wires.is_empty()
                || !o.story.is_empty()
            {
                return Err(format!(
                    "{label}: образец (spawn) — просто тело: без кнопки, двери, ленты, мотора, шарнира, проводов и скрипта"
                ));
            }
            if !(1..=64).contains(&spawn.max)
                || !(spawn.life.is_finite() && (0.1..=3600.0).contains(&spawn.life))
            {
                return Err(format!(
                    "{label}: spawn: max от 1 до 64, life от 0.1 до 3600 секунд"
                ));
            }
            let mut copy = o.clone();
            copy.name = String::new();
            copy.spawn = None;
            copy.props.clear();
            copy.tags.clear();
            pools.push(SpawnPool {
                name: o.name.clone(),
                sample: i,
                first: file.objects.len(),
                count: spawn.max,
                life: spawn.life,
            });
            file.objects.extend(std::iter::repeat_n(copy, spawn.max));
        }
        // Сетки блоков сцены (Кб.8) — в самом конце: правка клетки в игре меняет только
        // хвост списка, номера остальных предметов не сдвигаются.
        let blocks_first = file.objects.len();
        let solids_first = file.block_solids.len();
        file.objects.extend(file.block_world.objects().cloned());
        file.block_solids.extend(file.block_world.solids().cloned());
        // Глина (М.9) — кирпичи в формах предметов: их картинки грузит видеокарта.
        let mut bricks: Vec<BrickRef> = Vec::new();
        for o in &file.objects {
            collect_bricks(&o.shape, &mut bricks);
        }
        let material_names: Vec<String> = file.materials.iter().map(|m| m.name.clone()).collect();
        let mut materials = Vec::new();
        for m in &file.materials {
            if file.materials.iter().filter(|o| o.name == m.name).count() > 1 {
                return Err(format!("материал «{}» записан дважды", m.name));
            }
            materials.push(Material3 {
                color: m
                    .color
                    .linear()
                    .map_err(|e| format!("материал «{}»: {e}", m.name))?,
                glow: m.glow,
                grid: m.grid,
                texture: 0,
                shine: m.shine,
                rough: m.rough,
                bulb: false,
                solid: m
                    .solid
                    .as_ref()
                    .map(|s| s.resolve())
                    .transpose()
                    .map_err(|e| format!("материал «{}»: {e}", m.name))?,
                maps: Default::default(),
            });
        }
        let mut object_materials = Vec::new();
        for (i, o) in file.objects.iter().enumerate() {
            let label = object_label(o, i);
            let Some(index) = file.materials.iter().position(|m| m.name == o.material) else {
                return Err(format!(
                    "{label}: нет материала «{}» (есть: {})",
                    o.material,
                    names(&file.materials)
                ));
            };
            object_materials.push(index as u32);
            // Проверка — так, как форму соберёт кадр: тяжёлая модель из жёстко сложенных
            // деталей (нагрузочные модели IsoClay, С.0) целиком больше предела слов, но
            // рисуется деталями-предметами.
            compile_parts(&o.shape).map_err(|e| format!("{label}: {e}"))?;
            if let Some(b) = o.body {
                if !(b.density.is_finite() && (1.0..=50_000.0).contains(&b.density)) {
                    return Err(format!(
                        "{label}: body: density {} — нужно от 1 до 50000 кг/м³",
                        b.density
                    ));
                }
                if !(b.friction.is_finite() && (0.0..=2.0).contains(&b.friction))
                    || !(b.bounce.is_finite() && (0.0..=1.0).contains(&b.bounce))
                {
                    return Err(format!(
                        "{label}: body: friction от 0 до 2, bounce от 0 до 1"
                    ));
                }
                if matches!(o.shape, Shape3::Plane { .. }) {
                    return Err(format!("{label}: у плоскости не бывает тела"));
                }
                if moves(&o.bob, &o.circle, &o.spin) {
                    return Err(format!(
                        "{label}: у предмета с телом движение задаёт физика, а не bob, circle, spin"
                    ));
                }
            }
            check_logic(o, &label, &file.objects)?;
        }
        // Пятна (Мт.8) и дырки (Мт.9): детали с ними получают свои копии материалов.
        for (i, o) in file.objects.iter_mut().enumerate() {
            if o.stains.is_empty() && o.holes.is_empty() {
                continue;
            }
            let label = object_label(o, i);
            o.shape = reyvec_sdf::stains::place_stains(
                &o.shape,
                object_materials[i],
                &mut materials,
                &o.stains,
            )
            .and_then(|s| {
                reyvec_sdf::stains::place_holes(&s, object_materials[i], &mut materials, &o.holes)
            })
            .map_err(|e| format!("{label}: {e}"))?;
        }
        let mut meshes = Vec::new();
        let mut notes = Vec::new();
        let mut textures = Vec::new();
        let mut texture_keys: Vec<(std::path::PathBuf, usize, bool)> = Vec::new();
        let mut model_materials: std::collections::HashMap<String, Vec<(String, u32)>> =
            std::collections::HashMap::new();
        let mut screens: Vec<WorldScreen> = Vec::new();
        let mut brick_keys: Vec<String> = Vec::new();
        let mut shared_keys: Vec<(String, SharedParts)> = Vec::new();
        // Кирпичи моделей — после кирпичей глины: номер ключа + `clay_bricks`.
        let clay_bricks = bricks.len();
        // Каждый файл модели читается один раз, сколько бы копий ни стояло в сцене, и все
        // файлы — сразу на нескольких ядрах (вместе с заменителями теней и кирпичом поля).
        let preloaded = preload_models(&file.meshes, dir);
        let mut first_use = std::collections::HashSet::new();
        for (i, m) in file.meshes.iter().enumerate() {
            let label = if m.name.is_empty() {
                format!("модель {}", i + 1)
            } else {
                format!("модель «{}»", m.name)
            };
            let material = if m.material.is_empty() {
                None
            } else {
                let Some(index) = file.materials.iter().position(|e| e.name == m.material) else {
                    return Err(format!(
                        "{label}: нет материала «{}» (есть: {})",
                        m.material,
                        names(&file.materials)
                    ));
                };
                Some(index as u32)
            };
            // Ключ кирпича: та же модель того же размера — тот же кирпич.
            let brick_key = match &m.mesh {
                Mesh3::Model { file: path, scale } => {
                    model_key(dir, path, *scale).map_err(|e| format!("{label}: {e}"))?
                }
                mesh => format!("{mesh:?}"),
            };
            let mut pose = None;
            // Упрощённые версии и формы столкновений из файла (С.9п).
            let mut file_lods: Vec<Vec<MeshFrame>> = Vec::new();
            let mut file_hulls: Vec<Vec<Vec3>> = Vec::new();
            let (parts, proxies) = match &m.mesh {
                Mesh3::Model { file: path, .. } => {
                    let full = reyvec_files::path_of(dir, path);
                    // Настройки импорта (записка `.rset` рядом с файлом): размер из
                    // сцены умножается на размер из записки, `up: z` ставит модель на ноги.
                    let pre = match preloaded.get(&brick_key) {
                        Some(Ok(pre)) => pre.clone(),
                        Some(Err(e)) => return Err(format!("{label}: {e}")),
                        None => return Err(format!("{label}: модель не прочитана")),
                    };
                    let first_copy = first_use.insert(brick_key.clone());
                    let model = &*pre.model;
                    if !m.play.is_empty() && model.skeleton.is_none() {
                        return Err(format!(
                            "{label}: в файле нет скелета, анимацию «{}» (play) играть нечем",
                            m.play
                        ));
                    }
                    if let Some(skeleton) = &model.skeleton {
                        let clip = if m.play.is_empty() {
                            None
                        } else {
                            Some(
                                skeleton
                                    .clip(&m.play)
                                    .ok_or_else(|| no_clip(&label, &m.play, skeleton))?,
                            )
                        };
                        pose = Some(MeshPose {
                            skeleton: skeleton.clone(),
                            clip,
                            parts: model.parts.clone(),
                        });
                    }
                    // Материал части по имени: у упрощённых версий и у всех копий
                    // одного файла те же самые — сто одинаковых стульев берут одни
                    // материалы, а не сто наборов.
                    let made = model_materials.entry(brick_key.clone()).or_default();
                    let mut frame = |part: reyvec_sdf::model3d::ModelPart| -> MeshFrame {
                        // Текстура: одна картинка одного файла — одна на сцену, сколько бы
                        // моделей её ни брали.
                        let mut scene_texture = |t: usize| {
                            let t = &model.textures[t];
                            let key = (full.clone(), t.image, t.linear);
                            match texture_keys.iter().position(|k| *k == key) {
                                Some(at) => at as u32 + 1,
                                None => {
                                    texture_keys.push(key);
                                    textures.push(t.clone());
                                    textures.len() as u32
                                }
                            }
                        };
                        let texture = part.texture.map(&mut scene_texture);
                        let normal_map = part.normal_map.map(&mut scene_texture);
                        let mr_map = part.mr_map.map(&mut scene_texture);
                        let emissive_map = part.emissive_map.map(&mut scene_texture);
                        let seen = made.iter().find(|(n, _)| *n == part.material).map(|m| m.1);
                        // Мт.4а: материал glTF с именем сплошного материала сцены берёт
                        // его (так у одной модели разные сплошные материалы по
                        // треугольникам). Простые материалы сцены с тем же именем — нет:
                        // иначе сменился бы вид старых сцен.
                        let named = file
                            .materials
                            .iter()
                            .position(|e| {
                                !part.material.is_empty()
                                    && e.name == part.material
                                    && e.solid.is_some()
                            })
                            .map(|at| at as u32);
                        let index = match (material, seen, named) {
                            (Some(index), _, _) => index,
                            (None, Some(index), _) => index,
                            (None, None, Some(index)) => index,
                            (None, None, None) => {
                                // Мт.4а: `matter:oak,burn=0.3` — сплошной материал прямо
                                // из файла (кисть IsoClay).
                                let solid = match reyvec_sdf::solid_material::entry_from_model_name(
                                    &part.material,
                                ) {
                                    None => None,
                                    Some(Ok(e)) => e.resolve().ok(),
                                    Some(Err(e)) => {
                                        notes.push(format!(
                                            "{label}: материал «{}»: {e}",
                                            part.material
                                        ));
                                        None
                                    }
                                };
                                materials.push(Material3 {
                                    solid,
                                    ..model_material(
                                        &part,
                                        texture,
                                        normal_map,
                                        mr_map,
                                        emissive_map,
                                    )
                                });
                                materials.len() as u32 - 1
                            }
                        };
                        if (part.texture.is_some() || part.normal_map.is_some())
                            && material.is_some()
                            && seen.is_none()
                        {
                            notes.push(format!(
                                "{label}: у материала «{}» есть текстура, но задан свой материал — \
                                 текстура не рисуется",
                                part.material
                            ));
                        }
                        if seen.is_none() {
                            made.push((part.material.clone(), index));
                        }
                        MeshFrame {
                            triangles: part.triangles,
                            material: index,
                            normals: part.normals,
                            uvs: if material.is_some() {
                                Vec::new()
                            } else {
                                part.uvs
                            },
                        }
                    };
                    let parts: Vec<MeshFrame> =
                        model.parts.iter().cloned().map(&mut frame).collect();
                    file_lods = model
                        .lods
                        .iter()
                        .map(|l| l.iter().cloned().map(&mut frame).collect())
                        .collect();
                    file_hulls = model.hulls.clone();
                    let (proxies, skipped) = if m.shadow {
                        let (proxies, skipped) = &*pre.proxies;
                        (proxies.clone(), *skipped)
                    } else {
                        (Vec::new(), 0)
                    };
                    // Одна строка на файл, а не на каждую копию.
                    if skipped > 0 && first_copy {
                        notes.push(format!(
                            "{label}: {skipped} кусков без тени (невыпуклые, плоские или больше {})",
                            reyvec_sdf::model3d::MAX_PROXIES
                        ));
                    }
                    (parts, proxies)
                }
                Mesh3::Screen {
                    ui,
                    size,
                    pixels,
                    glow,
                    shared,
                } => {
                    if material.is_some() {
                        return Err(format!(
                            "{label}: у экрана свой материал — картинка экрана, material не пишется"
                        ));
                    }
                    if ui.is_empty() || !(size[0] > 0.0 && size[1] > 0.0) {
                        return Err(format!(
                            "{label}: экран — Screen(ui: \"phone\", size: (ширина, высота))"
                        ));
                    }
                    let glass = world_screen(
                        &mut textures,
                        &mut screens,
                        &mut materials,
                        (ui, *size, *pixels, *glow, *shared),
                        meshes.len(),
                        Vec3::ZERO,
                    );
                    (
                        vec![MeshFrame {
                            triangles: m.mesh.triangles(),
                            material: glass,
                            normals: Vec::new(),
                            uvs: m.mesh.screen_uvs(),
                        }],
                        Vec::new(),
                    )
                }
                Mesh3::Monitor {
                    ui,
                    size,
                    pixels,
                    glow,
                    shared,
                    ..
                } => {
                    if !(size[0] > 0.0 && size[1] > 0.0) {
                        return Err(format!(
                            "{label}: монитор — Monitor(ui: \"main\", size: (ширина, высота))"
                        ));
                    }
                    // Корпус — материал модели, без него тёмный пластик.
                    let body = material.unwrap_or_else(|| {
                        materials.push(plain_material(MONITOR_BODY, 0.0, 0.3, 0.4));
                        materials.len() as u32 - 1
                    });
                    let center = m.mesh.screen_glass().map_or(Vec3::ZERO, |g| g.0);
                    let glass = if ui.is_empty() {
                        // Выключенный монитор: тёмное стекло с бликом.
                        materials.push(plain_material(MONITOR_OFF, 0.0, 0.5, 0.1));
                        materials.len() as u32 - 1
                    } else {
                        world_screen(
                            &mut textures,
                            &mut screens,
                            &mut materials,
                            (ui, *size, *pixels, *glow, *shared),
                            meshes.len(),
                            center,
                        )
                    };
                    let proxies = if m.shadow {
                        vec![m.mesh.shadow_proxy()]
                    } else {
                        Vec::new()
                    };
                    (
                        vec![
                            MeshFrame {
                                triangles: m.mesh.triangles(),
                                material: body,
                                ..MeshFrame::default()
                            },
                            MeshFrame {
                                triangles: m.mesh.glass_triangles(),
                                material: glass,
                                normals: Vec::new(),
                                uvs: m.mesh.screen_uvs(),
                            },
                        ],
                        proxies,
                    )
                }
                Mesh3::Clumps { detail, .. } => {
                    let Some(index) = material else {
                        return Err(format!("{label}: нужен материал (material: \"…\")"));
                    };
                    // Купы (Фб.2в): гладкие нормали; ближе — подробнее (`frame_with`).
                    let (triangles, normals) = m.mesh.clumps_at(*detail).unwrap_or_default();
                    let proxies = if m.shadow {
                        vec![m.mesh.shadow_proxy()]
                    } else {
                        Vec::new()
                    };
                    (
                        vec![MeshFrame {
                            triangles,
                            material: index,
                            normals,
                            uvs: Vec::new(),
                        }],
                        proxies,
                    )
                }
                mesh => {
                    let Some(index) = material else {
                        return Err(format!("{label}: нужен материал (material: \"…\")"));
                    };
                    let proxies = if m.shadow {
                        vec![mesh.shadow_proxy()]
                    } else {
                        Vec::new()
                    };
                    (
                        vec![MeshFrame {
                            triangles: mesh.triangles(),
                            material: index,
                            ..MeshFrame::default()
                        }],
                        proxies,
                    )
                }
            };
            let count: usize = parts.iter().map(|p| p.triangles.len()).sum();
            // Модель из файла без скелета лежит на видеокарте (С.9е): ей предел больше.
            let resident = matches!(m.mesh, Mesh3::Model { .. }) && pose.is_none();
            let limit = triangle_limit(!resident);
            if count > limit {
                return Err(format!(
                    "{label}: {count} граней, больше {limit} не бывает{}",
                    if resident {
                        ""
                    } else {
                        " у модели со скелетом"
                    }
                ));
            }
            // Экран плоский: тени у него нет (у плоского нет «внутри»).
            let brick = if m.shadow && !m.held && !matches!(m.mesh, Mesh3::Screen { .. }) {
                let made = match brick_keys.iter().position(|k| *k == brick_key) {
                    Some(at) => Some(bricks[clay_bricks + at].clone()),
                    None => {
                        // У монитора кирпич — по корпусу: стекло плоское, «внутри» у него нет.
                        let closed = match m.mesh {
                            Mesh3::Monitor { .. } => &parts[..1],
                            _ => &parts[..],
                        };
                        // Стекло (Мк.3) тени не бросает: свет сквозь него проходит.
                        let all: Vec<[Vec3; 3]> = closed
                            .iter()
                            .filter(|p| {
                                materials
                                    .get(p.material as usize)
                                    .is_none_or(|m| m.maps.glass.is_none())
                            })
                            .flat_map(|p| p.triangles.iter().copied())
                            .collect();
                        let (brick, open) = match preloaded.get(&brick_key) {
                            Some(Ok(pre)) if matches!(m.mesh, Mesh3::Model { .. }) => {
                                (pre.brick.0.clone().map(BrickRef), pre.brick.1)
                            }
                            _ => {
                                let (brick, open) = Brick::bake(&all);
                                (brick.map(|b| BrickRef(std::sync::Arc::new(b))), open)
                            }
                        };
                        if open > 0 {
                            notes.push(format!(
                                "{label}: {open} незамкнутых кусков без тени (у них нет «внутри»)"
                            ));
                        }
                        brick.inspect(|b| {
                            brick_keys.push(brick_key.clone());
                            bricks.push(b.clone());
                        })
                    }
                };
                made.map(|brick| Shape3::Brick { brick })
            } else {
                None
            };
            let top = model_top(&parts);
            // Одна и та же модель с тем же материалом — одни треугольники на видеокарте.
            let shared = resident.then(|| {
                let key = format!("{brick_key}|{}", m.material);
                match shared_keys.iter().find(|(k, _)| *k == key) {
                    Some((_, p)) => p.clone(),
                    None => {
                        // Упрощённые версии (С.9п) — после полной, в тех же частях: смена
                        // подробности не перестраивает буфер видеокарты.
                        let mut all = parts.clone();
                        all.extend(file_lods.iter().flatten().cloned());
                        let bounds = all.iter().map(|p| sphere_of(&p.triangles)).collect();
                        let p = (std::sync::Arc::new(all), std::sync::Arc::new(bounds));
                        shared_keys.push((key, p.clone()));
                        p
                    }
                }
            });
            let lod = match (&m.mesh, parts.first()) {
                (Mesh3::Clumps { spheres, .. }, Some(first)) if !spheres.is_empty() => {
                    let frames = (1..=3)
                        .map(|d| {
                            let (triangles, normals) = m.mesh.clumps_at(d).unwrap_or_default();
                            MeshFrame {
                                triangles,
                                material: first.material,
                                normals,
                                uvs: Vec::new(),
                            }
                        })
                        .collect();
                    let sum: Vec3 = spheres.iter().map(|s| Vec3::new(s[0], s[1], s[2])).sum();
                    let frames: Vec<MeshFrame> = frames;
                    let bounds = frames.iter().map(|p| sphere_of(&p.triangles)).collect();
                    let shared = (std::sync::Arc::new(frames), std::sync::Arc::new(bounds));
                    Some((shared, sum / spheres.len() as f32))
                }
                _ => None,
            };
            let lods = (resident && !file_lods.is_empty()).then(|| {
                let mut levels = vec![(0, parts.len())];
                for l in &file_lods {
                    let start = levels.last().map_or(0, |r| r.1);
                    levels.push((start, start + l.len()));
                }
                let (center, radius) = sphere_of(
                    &parts
                        .iter()
                        .flat_map(|p| p.triangles.iter().copied())
                        .collect::<Vec<_>>(),
                );
                MeshLods {
                    levels,
                    center,
                    radius,
                }
            });
            let solid = mesh_solid(m, &parts, file_hulls, pose.is_none(), &label, &mut notes);
            meshes.push(SceneMesh {
                entry: m.clone(),
                shared,
                parts,
                proxies,
                brick,
                top,
                pose,
                lod,
                lods,
                solid,
            });
        }
        let mut lamp_colors = Vec::new();
        let mut bulbs = Vec::new();
        for (i, l) in file.lamps.iter().enumerate() {
            let color = l
                .color
                .linear()
                .map_err(|e| format!("лампа {}: {e}", i + 1))?;
            lamp_colors.push(color);
            bulbs.push((l.bulb > 0.0).then(|| {
                materials.push(Material3 {
                    color,
                    glow: BULB_GLOW,
                    grid: false,
                    texture: 0,
                    shine: 0.0,
                    rough: 0.0,
                    bulb: true,
                    solid: None,
                    maps: Default::default(),
                });
                materials.len() as u32 - 1
            }));
        }
        if materials.len() > MAX_MATERIALS {
            return Err(format!(
                "материалов (с лампочками) {}, больше {MAX_MATERIALS} не бывает",
                materials.len()
            ));
        }
        let acoustics = match &file.acoustics {
            Some(a) => a.resolve().map_err(|e| format!("acoustics: {e}"))?,
            None => reyvec_frame::Acoustics::OPEN,
        };
        let sound_zones = file
            .sound_zones
            .iter()
            .enumerate()
            .map(|(i, z)| {
                Ok(SoundZone3 {
                    at: z.at,
                    size: z.size.map(f32::abs),
                    acoustics: z
                        .acoustics
                        .resolve()
                        .map_err(|e| format!("sound_zones[{i}]: {e}"))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        // Эффекты прямо в мире (Эф.3): файлы читаются сейчас, правка файла перечитывает
        // сцену, как правка модели.
        let mut effects = Vec::with_capacity(file.effects.len());
        for (i, e) in file.effects.iter().enumerate() {
            let label = if e.name.is_empty() {
                format!("эффект {}", i + 1)
            } else {
                format!("эффект «{}»", e.name)
            };
            let mut fx = crate::effects::SceneEffect::load(e, dir, &label)?;
            if !e.on.is_empty() {
                let Some(k) = file.objects.iter().position(|o| o.name == e.on) else {
                    return Err(format!(
                        "{label}: on: \"{}\" — нет предмета с таким именем",
                        e.on
                    ));
                };
                fx.object = Some(k);
            }
            if !model_files.contains(&fx.file) {
                model_files.push(fx.file.clone());
            }
            effects.push(fx);
        }
        // Окна с интерьером (ФИ.2): файлы комнат читаются сейчас, как эффекты.
        let interiors =
            crate::interiors::load(std::mem::take(&mut file.interiors), dir, &mut model_files)?;
        let mut scene = Self {
            materials,
            lamps: file.lamps,
            lamp_colors,
            bulbs,
            objects: file.objects,
            pools,
            streams,
            object_materials,
            meshes,
            notes,
            textures,
            screens,
            bricks,
            plane_shadows: false,
            models_per_frame: false,
            camera: file.camera,
            hero: file.hero,
            cameras: file.cameras,
            title: file.title,
            culling_off: !file.culling,
            view_culling_off: !file.view_culling,
            compute: file.compute,
            haze: if file.haze.is_finite() {
                file.haze.clamp(5.0, 5000.0)
            } else {
                HAZE
            },
            acoustics,
            sound_zones,
            model_files,
            material_names,
            hand: Hand::default(),
            dir: dir.map(Path::to_path_buf),
            terrain,
            mesh_places: Vec::new(),
            shadow_shapes,
            solids: std::mem::take(&mut file.block_solids),
            blocks: std::mem::take(&mut file.block_world),
            blocks_first,
            solids_first,
            view: None,
            mark_copies: Vec::new(),
            mark_holes: Vec::new(),
            effects,
            room: file.room.take(),
            interiors,
        };
        scene.check_hero_model()?;
        scene.hero_idle();
        Ok(scene)
    }

    /// Модель героя без `play` стоит в позе `idle`, а не в позе покоя (Т-поза): так
    /// её видно и в снимке, и там, где логика героя не идёт. Когда идёт — позу ведёт
    /// мир ([`Self::set_mesh_places`]), это ничего не меняет.
    fn hero_idle(&mut self) {
        let Some(h) = &self.hero else { return };
        let Some(k) = self.mesh_index(&h.model.mesh) else {
            return;
        };
        let idle = h.model.idle.clone();
        if let Some(pose) = &mut self.meshes[k].pose
            && pose.clip.is_none()
            && !idle.is_empty()
        {
            pose.clip = pose.skeleton.clip(&idle);
        }
    }

    /// Герой-модель (Жн.25): у модели есть скелет и все названные анимации.
    fn check_hero_model(&self) -> Result<(), String> {
        let Some(h) = &self.hero else { return Ok(()) };
        let m = &h.model;
        let Some(k) = self.mesh_index(&m.mesh) else {
            return Ok(());
        };
        let Some(pose) = &self.meshes[k].pose else {
            return Err(format!(
                "герой (hero): у модели «{}» нет скелета — анимации играть нечем",
                m.mesh
            ));
        };
        let label = format!("герой (hero), модель «{}»", m.mesh);
        for name in [&m.idle, &m.walk, &m.air, &m.climb, &m.strike] {
            if !name.is_empty() && pose.skeleton.clip(name).is_none() {
                return Err(no_clip(&label, name, &pose.skeleton));
            }
        }
        Ok(())
    }

    /// Номер модели сцены по имени.
    pub fn mesh_index(&self, name: &str) -> Option<usize> {
        self.meshes.iter().position(|m| m.entry.name == name)
    }

    /// Анимация `name` модели `mesh` (Жн.25): номер в скелете и длина, с.
    pub fn mesh_clip(&self, mesh: usize, name: &str) -> Option<(usize, f32)> {
        let pose = self.meshes.get(mesh)?.pose.as_ref()?;
        let k = pose.skeleton.clip(name)?;
        Some((k, pose.skeleton.clips[k].length))
    }

    /// Места и позы моделей, которые ведёт мир (Жн.25), для следующих кадров.
    pub fn set_mesh_places(&mut self, places: &[MeshPlace]) {
        places.clone_into(&mut self.mesh_places);
    }

    /// Земля картой высот (10.13): высота, наклон и материал в точке.
    pub fn terrain(&self) -> Option<&reyvec_terrain::HeightMap> {
        self.terrain.as_ref().map(|t| &t.map)
    }

    /// Текущая вода (10.20): описание, номер материала воды и уровень моря (вода у моря
    /// уходит в него).
    pub fn flow(&self) -> Option<(&reyvec_terrain::FlowDesc, u32, Option<f32>)> {
        let (d, m, sea) = self.terrain.as_ref()?.flow.as_ref()?;
        Some((d, *m, *sea))
    }

    /// Земля для лучей (10.14): раздел для видеокарты и тот же луч на процессоре.
    pub fn terrain_rays(&self) -> Option<&reyvec_terrain::TerrainRays> {
        self.terrain.as_ref().map(|t| &*t.rays)
    }

    /// Земля сцены картой высот (10.13), если есть.
    pub fn terrain_map(&self) -> Option<&reyvec_terrain::HeightMap> {
        self.terrain.as_ref().map(|t| &t.map)
    }

    /// Правка земли (10.17): карта и её раздел для лучей (переписываются только задетые
    /// куски; кадры, уже взявшие старый раздел, держат свою копию). Возвращает, изменилась
    /// ли земля.
    pub fn edit_terrain(&mut self, edit: &reyvec_terrain::TerrainEdit) -> bool {
        let Some(t) = self.terrain.as_mut() else {
            return false;
        };
        if t.map.apply(edit) == 0 {
            return false;
        }
        let dirty = t.map.take_dirty();
        std::sync::Arc::make_mut(&mut t.rays).update(&t.map, &dirty);
        true
    }

    /// Правка сетки блоков из скрипта (Кб.8): клетка меняет метку, детали сетки
    /// раскладываются заново — меняется только хвост списка предметов (детали сеток) и
    /// твёрдые тела сеток. `Ok(false)` — ничего не поменялось.
    pub fn edit_blocks(&mut self, edit: &crate::block_world::BlockEdit) -> Result<bool, String> {
        if self.blocks.apply(edit)?.is_none() {
            return Ok(false);
        }
        let names = &self.material_names;
        let mut materials = Vec::with_capacity(self.blocks.object_count());
        for o in self.blocks.objects() {
            let Some(m) = names.iter().position(|n| *n == o.material) else {
                return Err(format!("{}: нет материала «{}»", o.name, o.material));
            };
            materials.push(m as u32);
        }
        self.objects.truncate(self.blocks_first);
        self.objects.extend(self.blocks.objects().cloned());
        self.object_materials.truncate(self.blocks_first);
        self.object_materials.extend(materials);
        self.solids.truncate(self.solids_first);
        self.solids.extend(self.blocks.solids().cloned());
        Ok(true)
    }

    /// Сетки блоков сцены (Кб.8): копия для потока физики.
    pub fn block_world(&self) -> &crate::block_world::BlockWorld {
        &self.blocks
    }

    /// С какого номера идут твёрдые тела сеток сцены в [`Self::solids`].
    pub fn block_solids_first(&self) -> usize {
        self.solids_first
    }

    /// След из скрипта (Мт.8/9) на предмет: точка мира — в оси предмета по его месту
    /// сейчас (`places` — места тел и деталей кадра, иначе место из файла с движением на
    /// время `time`), дальше как пятна и дырки файла ([`reyvec_sdf::stains`]). Новые копии
    /// материалов запоминаются, следующий след на той же детали меняет копию на месте:
    /// стрельба не плодит материалы. Больше [`MAX_MARK_HOLES`] выемок на предмете — след
    /// дешёвый. Ошибка — понятным текстом (предмета нет, материал не сплошной).
    pub fn mark(&mut self, m: &SpaceMark, time: f32, places: &[ObjectPlace]) -> Result<(), String> {
        let Some(o) = self.objects.get(m.object) else {
            return Err(format!("след: предмета номер {} нет", m.object));
        };
        if !(m.size.is_finite() && m.size > 0.0) || m.at.iter().any(|v| !v.is_finite()) {
            return Err("след: место — числа, размер больше 0".into());
        }
        let (at, turn) = match places.iter().find(|p| p.object == m.object) {
            Some(p) => (Vec3::from(p.at), p.turn),
            None => (
                Vec3::from(o.at) + motion_offset(&o.bob, &o.circle, time),
                [0, 1, 2].map(|i| o.turn[i] + o.spin[i] * time),
            ),
        };
        let local = (rotation(turn).transpose() * (Vec3::from(m.at) - at)).to_array();
        let material = self.object_materials[m.object];
        let before = self.materials.len();
        let copies = &self.mark_copies;
        let own = |k: u32| copies.contains(&k);
        if self.mark_holes.len() < self.objects.len() {
            self.mark_holes.resize(self.objects.len(), 0);
        }
        let (shape, _) = match m.kind {
            MarkKind::Hole { cheap } => {
                let cheap = cheap || self.mark_holes[m.object] >= MAX_MARK_HOLES;
                let hole = reyvec_sdf::stains::HoleEntry {
                    at: local,
                    size: m.size,
                    cheap,
                    seed: (self.materials.len() as u32).wrapping_mul(0x9e37_79b1) ^ 7,
                };
                let r = reyvec_sdf::stains::place_holes_with(
                    &o.shape,
                    material,
                    &mut self.materials,
                    &[hole],
                    &own,
                )?;
                if !cheap {
                    self.mark_holes[m.object] += 1;
                }
                r
            }
            MarkKind::Stain { kind, amount } => {
                let stain = reyvec_sdf::solid_material::StainEntry {
                    at: local,
                    size: m.size,
                    kind,
                    amount,
                    seed: (self.materials.len() as u32).wrapping_mul(0x85eb_ca77) ^ 3,
                };
                reyvec_sdf::stains::place_stains_with(
                    &o.shape,
                    material,
                    &mut self.materials,
                    &[stain],
                    &own,
                )?
            }
        };
        if self.materials.len() > MAX_MATERIALS {
            self.materials.truncate(before);
            return Err(format!("след: материалов больше {MAX_MATERIALS} не бывает"));
        }
        self.mark_copies
            .extend((before..self.materials.len()).map(|k| k as u32));
        self.objects[m.object].shape = shape;
        Ok(())
    }

    /// Сколько предметов в сцене (без шариков ламп).
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Камера при открытии сцены и по R: из файла или вид по умолчанию.
    pub fn home_camera(&self) -> reyvec_sdf::Camera3D {
        self.camera.map_or_else(reyvec_sdf::Camera3D::default, |c| {
            reyvec_sdf::Camera3D::looking_at(Vec3::from(c.eye), Vec3::from(c.look_at))
        })
    }

    /// Сколько предметов и моделей движется (покачивание, круг, вращение; 8.7).
    pub fn moving_count(&self) -> usize {
        self.objects
            .iter()
            .filter(|o| {
                moves(&o.bob, &o.circle, &o.spin)
                    || matches!(o.shape, Shape3::Animate { .. })
                    || o.body.is_some()
                    || o.door.is_some()
                    || o.motor.is_some()
            })
            .count()
            + self
                .meshes
                .iter()
                .filter(|m| {
                    m.entry.held
                        || m.pose.as_ref().is_some_and(|p| p.clip.is_some())
                        || moves(&m.entry.bob, &m.entry.circle, &m.entry.spin)
                })
                .count()
    }

    /// Твёрдые модели сцены (С.9п): неподвижные модели с формой столкновений.
    pub fn mesh_solids(&self) -> Vec<MeshSolidPlace> {
        self.meshes
            .iter()
            .enumerate()
            .filter_map(|(k, m)| {
                Some(MeshSolidPlace {
                    mesh: k,
                    at: m.entry.at,
                    turn: m.entry.turn,
                    shape: m.solid.clone()?,
                })
            })
            .collect()
    }

    /// Сколько полигональных моделей в сцене.
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// Меняются ли формы кадра ([`SpaceFrame::shapes`]) во времени сами
    /// ([`Shape3::morphs`], 8.20е): по одному на форму, шарики ламп — нет. Сетки для
    /// режима «треугольники» строятся один раз, поэтому такие формы остаются лучам.
    pub fn morphing(&self) -> Vec<bool> {
        let mut out: Vec<bool> = self.objects.iter().map(|o| o.shape.morphs()).collect();
        out.extend(self.bulbs.iter().flatten().map(|_| false));
        out
    }

    /// Предметы сцены, как в файле (формы моделей раскрыты).
    pub fn objects(&self) -> &[ObjectEntry] {
        &self.objects
    }

    /// Твёрдые тела уровня из блоков (Кб.2): слитые коробки и пандусы. Детали, за
    /// которых они стоят, — предметы с `ghost`: физика их пропускает.
    pub fn solids(&self) -> &[crate::block_solids::Solid] {
        &self.solids
    }

    /// Запасы тел образцов (С.6г): копии образцов в конце списка предметов.
    pub fn spawn_pools(&self) -> &[SpawnPool] {
        &self.pools
    }

    /// Части уровня с подгрузкой по ходу игры (Ур.13б).
    pub fn streams(&self) -> &[StreamPart] {
        &self.streams
    }

    /// Номер формы шарика каждой лампы в кадре (шарики идут после предметов), `None` —
    /// у лампы нет шарика.
    pub fn bulb_shapes(&self) -> Vec<Option<usize>> {
        let mut next = self.objects.len();
        self.bulbs
            .iter()
            .map(|b| {
                b.map(|_| {
                    next += 1;
                    next - 1
                })
            })
            .collect()
    }

    /// Есть ли в сцене предметы с телом физики (9.15) или кнопки и двери (9.17б).
    pub fn has_bodies(&self) -> bool {
        self.objects.iter().any(|o| {
            o.body.is_some()
                || o.npc.is_some()
                || o.button.is_some()
                || o.door.is_some()
                || o.belt.is_some()
                || o.motor.is_some()
                || o.has_script()
        })
    }

    /// Предметы и лампы в момент `time` (секунды).
    pub fn frame(&self, time: f32) -> SpaceFrame {
        self.frame_with(time, &[])
    }

    /// Предметы, спрятанные с начала (копии состояний Сс.4): кадр без логики игры
    /// (редактор, снимок) их не показывает.
    pub fn start_hidden(&self) -> Vec<usize> {
        (0..self.objects.len())
            .filter(|&i| self.objects[i].start_hidden)
            .collect()
    }

    /// Кадр, в котором предметы с телом стоят там, где их держит физика (`places`, 9.15).
    /// Предмет с телом неподвижен, только пока его место говорит `still` (тело спит,
    /// 9.16); без места — движущийся.
    /// Где в момент `time` предметы, за которыми едут эффекты (Эф.3б): по одному на
    /// [`Self::effects`], `None` — эффект стоит сам. Место тела — из `places` (как у
    /// [`Self::frame_with`]), иначе — из файла с покачиванием, кругом и вращением.
    pub fn effect_poses(
        &self,
        time: f32,
        places: &[ObjectPlace],
    ) -> Vec<Option<(Vec3, glam::Mat3)>> {
        self.effects
            .iter()
            .map(|fx| {
                let i = fx.object?;
                let o = self.objects.get(i)?;
                if let Some(p) = places.iter().find(|p| p.object == i) {
                    return Some((Vec3::from(p.at), rotation(p.turn)));
                }
                let at = Vec3::from(o.at) + motion_offset(&o.bob, &o.circle, time);
                let turn = [0, 1, 2].map(|k| o.turn[k] + o.spin[k] * time);
                Some((at, rotation(turn)))
            })
            .collect()
    }

    pub fn frame_with(&self, time: f32, places: &[ObjectPlace]) -> SpaceFrame {
        // Место каждого предмета одним проходом: тел бывает сотни.
        let mut place_of: Vec<Option<&ObjectPlace>> = vec![None; self.objects.len()];
        for p in places {
            if let Some(slot) = place_of.get_mut(p.object) {
                *slot = Some(p);
            }
        }
        let mut still: Vec<bool> = self
            .objects
            .iter()
            .enumerate()
            .map(|(i, o)| {
                // Форма, части которой движутся внутри (8.20е), тоже не неподвижна.
                // Тело без места (физики нет) — движется; дверь без места — стоит.
                let body_still = place_of[i].map_or(o.body.is_none(), |p| p.still);
                !moves(&o.bob, &o.circle, &o.spin)
                    && !matches!(o.shape, Shape3::Animate { .. })
                    && !o.shape.morphs()
                    && body_still
            })
            .collect();
        let mut shapes: Vec<Shape3> = self
            .objects
            .iter()
            .zip(&self.object_materials)
            .enumerate()
            .map(|(i, (o, &material))| {
                if let Some(p) = place_of[i] {
                    return o.shape.at_time(time).placed(p.at, p.turn).paint(material);
                }
                let at = Vec3::from(o.at) + motion_offset(&o.bob, &o.circle, time);
                let turn = [0, 1, 2].map(|i| o.turn[i] + o.spin[i] * time);
                o.shape
                    .at_time(time)
                    .placed(at.to_array(), turn)
                    .paint(material)
            })
            .collect();
        let mut lamps = Vec::new();
        for ((l, &color), bulb) in self.lamps.iter().zip(&self.lamp_colors).zip(&self.bulbs) {
            let at = (Vec3::from(l.at) + motion_offset(&l.bob, &l.circle, time)).to_array();
            lamps.push(Lamp3 {
                at,
                color,
                power: l.power,
                range: l.range,
            });
            if let Some(material) = bulb {
                shapes.push(Shape3::Sphere { radius: l.bulb }.at(at).paint(*material));
                still.push(!moves(&l.bob, &l.circle, &[0.0; 3]));
            }
        }
        let mut meshes = Vec::new();
        let mut models = Vec::new();
        let mut proxies = Vec::new();
        let mut proxy_on_gpu = Vec::new();
        let shapes_count = still.len();
        for (index, mesh) in self.meshes.iter().enumerate() {
            let m = &mesh.entry;
            // Модель, которую ведёт мир (Жн.25: герой): его место, поворот и анимация.
            let led = self.mesh_places.iter().find(|p| p.mesh == index);
            let playing = mesh.pose.as_ref().is_some_and(|p| p.clip.is_some());
            let mesh_still =
                !moves(&m.bob, &m.circle, &m.spin) && !m.held && !playing && led.is_none();
            let (turn, (at, r)) = match led {
                Some(p) => (p.turn, (Vec3::from(p.at), rotation(p.turn))),
                None => (
                    [0, 1, 2].map(|i| m.turn[i] + m.spin[i] * time),
                    self.mesh_place(m, time),
                ),
            };
            // Скелет (Жн.25): части в позе кадра.
            let bones = mesh.pose.as_ref().and_then(|p| match led {
                Some(l) if l.fade > 0.0 => Some(p.skeleton.blended(
                    (l.from, l.from_time),
                    (l.clip, l.time),
                    l.fade,
                )),
                Some(l) => Some(p.skeleton.matrices(l.clip, l.time)),
                None => p.clip.map(|c| p.skeleton.matrices(Some(c), time)),
            });
            let shared = mesh.shared.as_ref().filter(|_| !self.models_per_frame);
            // Упрощённая версия (С.9п) по видимому размеру модели; без глаза — полная.
            let level = match (&mesh.lods, self.view) {
                (Some(l), Some(eye)) => {
                    // Своя дальность модели: шар будто больше — версии дальше.
                    let far = mesh.entry.far.clamp(0.01, 100.0);
                    let far = if far.is_finite() { far } else { 1.0 };
                    let distance = eye.distance(at + r * l.center);
                    let k = lod_for(l.radius * far, distance, l.levels.len());
                    Some(l.levels[k])
                }
                (Some(l), None) => Some(l.levels[0]),
                _ => None,
            };
            if let Some((parts, bounds)) = shared {
                models.push(ModelPlace {
                    parts: std::sync::Arc::clone(parts),
                    bounds: std::sync::Arc::clone(bounds),
                    rot: r,
                    at,
                    only: level,
                });
            }
            // Купы листвы (Фб.2в): подробность по расстоянию от глаза до середины куп.
            // Все три лежат на видеокарте, кадр даёт только место и номер части; без глаза —
            // подробность из файла.
            let near = mesh.lod.as_ref().map(|((frames, bounds), center)| {
                let d = match (self.view, &m.mesh) {
                    (Some(eye), _) => Mesh3::clumps_detail_for(eye.distance(at + r * *center)),
                    (None, Mesh3::Clumps { detail, .. }) => *detail,
                    _ => 2,
                };
                let k = (d.clamp(1, 3) - 1) as usize;
                if !self.models_per_frame {
                    models.push(ModelPlace {
                        parts: std::sync::Arc::clone(frames),
                        bounds: std::sync::Arc::clone(bounds),
                        rot: r,
                        at,
                        only: Some((k, k + 1)),
                    });
                }
                std::slice::from_ref(&frames[k])
            });
            let resident = shared.is_some() || (near.is_some() && !self.models_per_frame);
            // На процессоре (models_per_frame) — та же подробность из общих частей.
            let far = level
                .filter(|(a, _)| *a > 0)
                .zip(mesh.shared.as_ref())
                .map(|((a, b), (all, _))| &all[a..b]);
            let parts = near.or(far).unwrap_or(&mesh.parts);
            for (k, part) in parts.iter().enumerate().filter(|_| !resident) {
                let posed =
                    mesh.pose.as_ref().zip(bones.as_ref()).and_then(|(p, b)| {
                        Some(reyvec_sdf::model3d::pose_part(p.parts.get(k)?, b))
                    });
                let (tris, normals) = match &posed {
                    Some((t, n)) => (t.as_slice(), n.as_slice()),
                    None => (part.triangles.as_slice(), part.normals.as_slice()),
                };
                meshes.push(MeshFrame {
                    triangles: tris.iter().map(|t| t.map(|v| at + r * v)).collect(),
                    material: part.material,
                    normals: normals.iter().map(|t| t.map(|n| r * n)).collect(),
                    uvs: part.uvs.clone(),
                });
            }
            match &mesh.brick {
                // В руке — без тени: поворот там не углами, а камерой.
                _ if m.held => {}
                Some(brick) if !self.plane_shadows => {
                    proxies.push(brick.clone().placed(at.to_array(), turn));
                }
                // Много оболочек (листва, Bistro: до 32 на модель) — одной формой: пока
                // предметов сцены меньше предела, сборка программ всё равно делит её на
                // детали, как раньше, а сверх предела модель остаётся одним предметом,
                // а не выпадает из кадра («растения»: 4834 из 4096, 2026-12-27).
                _ if mesh.proxies.len() >= reyvec_sdf::shape3d::SPLIT_MIN_PARTS => {
                    proxies.push(
                        Shape3::Union {
                            shapes: mesh.proxies.clone(),
                            smooth: 0.0,
                        }
                        .placed(at.to_array(), turn),
                    );
                }
                _ => proxies.extend(
                    mesh.proxies
                        .iter()
                        .map(|p| p.clone().placed(at.to_array(), turn)),
                ),
            }
            still.resize(shapes_count + proxies.len(), mesh_still);
            proxy_on_gpu.resize(proxies.len(), resident);
        }
        // Тени крон (Фб.2в): невидимые формы едут за своим предметом.
        for (i, shadow) in &self.shadow_shapes {
            let Some(o) = self.objects.get(*i) else {
                continue;
            };
            let placed = match place_of[*i] {
                Some(p) => shadow.clone().placed(p.at, p.turn),
                None => {
                    let at = Vec3::from(o.at) + motion_offset(&o.bob, &o.circle, time);
                    let turn = [0, 1, 2].map(|k| o.turn[k] + o.spin[k] * time);
                    shadow.clone().placed(at.to_array(), turn)
                }
            };
            proxies.push(placed);
            still.push(still[*i]);
        }
        proxy_on_gpu.resize(proxies.len(), false);
        SpaceFrame {
            shapes,
            lamps,
            meshes,
            models,
            proxies,
            proxy_on_gpu,
            glows: Vec::new(),
            still,
            terrain: self.terrain.as_ref().map(|t| t.rays.clone()),
            flow: None,
        }
    }
}

impl SpaceScene {
    /// Экран интерфейса в мире, в который первым упирается луч из `origin` по `dir`
    /// (длины 1) в момент `time` (И.7б: мышь по экрану). Экран виден только спереди
    /// (со стороны +z модели). Если раньше экрана луч упирается в другой предмет или
    /// модель, попадания нет: через стену кнопки не нажимаются.
    pub fn screen_at(&self, time: f32, origin: Vec3, dir: Vec3) -> Option<ScreenHit> {
        if self.screens.is_empty() {
            return None;
        }
        let mut best: Option<ScreenHit> = None;
        for (i, s) in self.screens.iter().enumerate() {
            let Some((at, r)) = self.screen_place(i, time) else {
                continue;
            };
            // Луч в координатах экрана: экран лежит в z = 0 и смотрит в +z.
            let o = r.transpose() * (origin - at);
            let d = r.transpose() * dir;
            if d.z >= -1e-6 || o.z <= 0.0 {
                continue;
            }
            let t = -o.z / d.z;
            if t > SCREEN_REACH || best.is_some_and(|b| b.distance <= t) {
                continue;
            }
            let p = o + d * t;
            let (w, h) = (s.size[0], s.size[1]);
            let uv = [(p.x + w * 0.5) / w, (h * 0.5 - p.y) / h];
            if (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]) {
                best = Some(ScreenHit {
                    screen: i,
                    uv,
                    distance: t,
                });
            }
        }
        let hit = best?;
        let own = self.screens[hit.screen].mesh;
        (!self.blocked(time, origin, dir, hit.distance, own)).then_some(hit)
    }

    /// Модели сцены и середины их верха в момент `time` (И.9б): над ними игра вешает
    /// значки. Модели «в руке» не в счёт.
    pub fn model_tops(&self, time: f32) -> Vec<ModelTop> {
        self.model_tops_named(time, "")
    }

    /// [`Self::model_tops`] только у моделей, чьё имя начинается с `prefix`.
    pub fn model_tops_named(&self, time: f32, prefix: &str) -> Vec<ModelTop> {
        self.meshes
            .iter()
            .filter(|m| !m.entry.held && m.entry.name.starts_with(prefix))
            .map(|m| {
                let (at, r) = self.mesh_place(&m.entry, time);
                ModelTop {
                    name: m.entry.name.clone(),
                    top: at + r * m.top,
                }
            })
            .collect()
    }

    /// Середина экрана `screen` и его поворот в момент `time`.
    fn screen_place(&self, screen: usize, time: f32) -> Option<(Vec3, glam::Mat3)> {
        let s = self.screens.get(screen)?;
        let e = &self.meshes.get(s.mesh)?.entry;
        // Убранное в карман мышь не находит.
        if e.held && self.hand.lift <= 0.0 {
            return None;
        }
        let (at, r) = self.mesh_place(e, time);
        Some((at + r * s.center, r))
    }

    /// Где модель в момент `time` и как повёрнута (в мире).
    fn mesh_place(&self, e: &MeshEntry, time: f32) -> (Vec3, glam::Mat3) {
        let at = Vec3::from(e.at) + motion_offset(&e.bob, &e.circle, time);
        let r = rotation([0, 1, 2].map(|k| e.turn[k] + e.spin[k] * time));
        if !e.held {
            return (at, r);
        }
        let h = &self.hand;
        // Поднести к лицу: всё, что в руке, поворачивается и едет вместе так, чтобы
        // первый экран в руке встал прямо перед глазом.
        let (mut at, mut r) = (at, r);
        if h.face > 0.0
            && let Some((c, rs, size)) = self.held_screen(time)
        {
            let tall = size[1].max(size[0] / h.aspect.max(1e-3)) / 0.88;
            let near = Vec3::new(
                0.0,
                0.0,
                -tall * 0.5 / (reyvec_sdf::camera3d::DEFAULT_FOV_Y * 0.5).tan(),
            );
            let k = h.face.min(1.0);
            let q = glam::Quat::IDENTITY.slerp(glam::Quat::from_mat3(&rs.transpose()), k);
            at = q * (at - c) + c.lerp(near, k);
            r = glam::Mat3::from_quat(q) * r;
        }
        at.y -= (1.0 - h.lift.clamp(0.0, 1.0)) * HAND_DROP;
        (h.eye + h.turn * at, h.turn * r)
    }

    /// Первый экран в руке: середина и поворот от камеры, размер.
    fn held_screen(&self, time: f32) -> Option<(Vec3, glam::Mat3, [f32; 2])> {
        self.screens.iter().find_map(|s| {
            let e = &self.meshes[s.mesh].entry;
            e.held.then(|| {
                let at = Vec3::from(e.at) + motion_offset(&e.bob, &e.circle, time);
                let r = rotation([0, 1, 2].map(|k| e.turn[k] + e.spin[k] * time));
                (at + r * s.center, r, s.size)
            })
        })
    }

    /// Где камера и насколько достано то, что в руке (И.7г): со следующего
    /// [`Self::frame`] модели «в руке» стоят от неё.
    pub fn set_hand(&mut self, hand: Hand) {
        self.hand = hand;
    }

    /// Где глаз (Фб.2в): купы листвы ближе к нему строятся подробнее
    /// ([`Mesh3::clumps_detail_for`]). Без вызова — подробность, записанная в сетке.
    pub fn set_view(&mut self, eye: Vec3) {
        self.view = Some(eye);
    }

    /// Есть ли в сцене экран «в руке» (И.7г).
    pub fn has_held_screen(&self) -> bool {
        self.held_screen(0.0).is_some()
    }

    /// Где экран `screen` в момент `time` (И.7в, «поднести к лицу»).
    pub fn screen_face(&self, screen: usize, time: f32) -> Option<ScreenFace> {
        let (center, r) = self.screen_place(screen, time)?;
        Some(ScreenFace {
            center,
            normal: r * Vec3::Z,
            up: r * Vec3::Y,
            size: self.screens[screen].size,
        })
    }

    /// Упирается ли луч во что-нибудь, кроме модели `skip`, ближе `reach` (чуть ближе:
    /// корпус за экраном не в счёт).
    fn blocked(&self, time: f32, origin: Vec3, dir: Vec3, reach: f32, skip: usize) -> bool {
        let reach = reach - 0.002;
        let frame = self.frame(time);
        // Модели: честное пересечение с треугольниками (экраны — тоже модели).
        let (mut part, mut model) = (0, 0);
        for (n, mesh) in self.meshes.iter().enumerate() {
            // Модель на видеокарте (С.9е) — свой список мест, по порядку моделей.
            let parts: Vec<MeshFrame> = if mesh.shared.is_some() && !self.models_per_frame {
                model += 1;
                if n == skip {
                    continue;
                }
                frame.models[model - 1].world().collect()
            } else {
                part += mesh.parts.len();
                if n == skip {
                    continue;
                }
                frame.meshes[part - mesh.parts.len()..part].to_vec()
            };
            let hit = parts
                .iter()
                .flat_map(|p| &p.triangles)
                .any(|t| ray_triangle(origin, dir, t).is_some_and(|d| d > 0.0 && d < reach));
            if hit {
                return true;
            }
        }
        // Формы SDF: шаги по расстоянию до ближайшей формы.
        if frame.shapes.is_empty() {
            return false;
        }
        let mut t = 0.0;
        for _ in 0..256 {
            if t >= reach {
                return false;
            }
            let p = origin + dir * t;
            let d = frame
                .shapes
                .iter()
                .map(|s| s.distance(p))
                .fold(f32::INFINITY, f32::min);
            if d < 0.001 {
                return true;
            }
            t += d;
        }
        false
    }
}

/// Пересечение луча с треугольником (Мёллер — Трумбор): расстояние вдоль луча.
fn ray_triangle(origin: Vec3, dir: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = origin - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

impl SpaceFrame {
    /// Убирает из кадра свет ламп с номерами `lamps` (Ур.13б: их часть далеко).
    pub fn remove_lamps(&mut self, lamps: &[usize]) {
        if lamps.is_empty() {
            return;
        }
        let mut i = 0;
        self.lamps.retain(|_| {
            i += 1;
            !lamps.contains(&(i - 1))
        });
    }

    /// Убирает из кадра формы предметов с номерами `objects` (С.6: спрятанное
    /// скриптом): ни глаз, ни тени их не видят. Звать сразу после
    /// [`SpaceScene::frame_with`], пока формы идут в порядке предметов файла. Какие
    /// формы убраны — в ответе (по старым номерам), чтобы тот, кто держит что-то на
    /// каждую форму, убрал то же.
    pub fn remove_objects(&mut self, objects: &[usize]) -> Vec<bool> {
        let mut gone = vec![false; self.shapes.len()];
        for &o in objects {
            if let Some(g) = gone.get_mut(o) {
                *g = true;
            }
        }
        if !gone.iter().any(|&g| g) {
            return gone;
        }
        if self.still.len() == self.shapes.len() + self.proxies.len() {
            let mut i = 0;
            self.still.retain(|_| {
                i += 1;
                !gone.get(i - 1).copied().unwrap_or(false)
            });
        } else {
            self.still.clear();
        }
        let mut i = 0;
        self.shapes.retain(|_| {
            i += 1;
            !gone[i - 1]
        });
        gone
    }

    /// Формы с `hide[i] == true` глаз больше не видит (8.20б): их рисуют сетки, а тени и
    /// затенение в углах по-прежнему считаются по формам — они переходят в заменители
    /// (`proxies`, только тени). Флаги неподвижности переезжают вместе с ними.
    pub fn hide_from_eye(&mut self, hide: &[bool]) {
        if !hide.iter().any(|&h| h) {
            return;
        }
        let hidden = |i: usize| hide.get(i).copied().unwrap_or(false);
        let with_still = self.still.len() == self.shapes.len() + self.proxies.len();
        let (shapes, proxies) = (self.shapes.len(), self.proxies.len());
        let mut kept = Vec::with_capacity(shapes);
        let mut moved = Vec::new();
        let mut still_kept = Vec::new();
        let mut still_moved = Vec::new();
        for (i, shape) in std::mem::take(&mut self.shapes).into_iter().enumerate() {
            let still = with_still && self.still[i];
            if hidden(i) {
                moved.push(shape);
                still_moved.push(still);
            } else {
                kept.push(shape);
                still_kept.push(still);
            }
        }
        // Ушедшие формы — сразу за оставшимися, до прежних заменителей (моделей): номер
        // предмета тот же, что у лучей, а от него зависит случайное число детали
        // сплошного материала (`part_key`). Иначе с моделью в сцене рисунок у всех досок
        // в «треугольниках» был другим, чем лучами.
        self.shapes = kept;
        if self.proxy_on_gpu.len() == proxies {
            let mut on_gpu = vec![false; moved.len()];
            on_gpu.append(&mut self.proxy_on_gpu);
            self.proxy_on_gpu = on_gpu;
        }
        moved.append(&mut self.proxies);
        self.proxies = moved;
        if with_still {
            let old_proxies = self.still[shapes..shapes + proxies].to_vec();
            self.still = still_kept;
            self.still.extend(still_moved);
            self.still.extend(old_proxies);
        }
    }
}

fn object_label(o: &ObjectEntry, i: usize) -> String {
    if o.name.is_empty() {
        format!("предмет {}", i + 1)
    } else {
        format!("предмет «{}»", o.name)
    }
}

fn names(materials: &[MaterialEntry]) -> String {
    let list: Vec<_> = materials.iter().map(|m| format!("«{}»", m.name)).collect();
    if list.is_empty() {
        "ни одного".into()
    } else {
        list.join(", ")
    }
}

/// Кирпичи в форме (глина М.9 после чтения сцены), каждый один раз.
fn collect_bricks(shape: &Shape3, out: &mut Vec<BrickRef>) {
    match shape {
        Shape3::Brick { brick } => {
            if !out.contains(brick) {
                out.push(brick.clone());
            }
        }
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter().for_each(|s| collect_bricks(s, out));
        }
        Shape3::Subtract { base, cut, .. } => {
            collect_bricks(base, out);
            cut.iter().for_each(|s| collect_bricks(s, out));
        }
        Shape3::Move { shape, .. }
        | Shape3::Paint { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => collect_bricks(shape, out),
        Shape3::Stack { edits } => edits.iter().for_each(|e| collect_bricks(&e.shape, out)),
        _ => {}
    }
}

/// Настройки импорта файла модели: записка `.rset` рядом с ним, без записки — умолчания.
/// Модель из файла, прочитанная один раз на сцену: сама модель, её заменители теней
/// (выпуклые куски и сколько осталось без тени) и кирпич поля для теней.
#[derive(Clone)]
struct Preloaded {
    model: std::sync::Arc<reyvec_sdf::model3d::Model>,
    proxies: std::sync::Arc<(Vec<Shape3>, usize)>,
    brick: std::sync::Arc<(Option<std::sync::Arc<Brick>>, usize)>,
}

/// Ключ модели из файла: путь, размер из сцены, размер и ось «вверх» из записки `.rset`.
/// Тот же ключ — та же модель, тот же кирпич и те же треугольники на видеокарте.
fn model_key(dir: Option<&Path>, path: &str, scale: f32) -> Result<String, String> {
    let full = reyvec_files::path_of(dir, path);
    let note = model_settings(&full)?;
    Ok(format!(
        "{}|{}|{}|{:?}",
        full.display(),
        scale.to_bits(),
        note.scale.to_bits(),
        note.up
    ))
}

/// Читает все разные модели из файлов сцены параллельно (по ядрам процессора): разбор
/// glTF, картинки с уменьшенными копиями, заменители теней и кирпич поля. Раньше это
/// делалось по очереди и заново для каждой копии — сцена из 1000 предметов на 200
/// моделях читалась под минуту. Ошибка файла — строка без имени модели сцены (его
/// добавляет цикл по моделям).
fn preload_models(
    meshes: &[MeshEntry],
    dir: Option<&Path>,
) -> std::collections::HashMap<String, Result<Preloaded, String>> {
    use reyvec_sdf::model3d::{Model, load_turned};
    use std::sync::Arc;
    // Задача — один ключ (файл + размер); файл — один на все размеры.
    let mut jobs: Vec<(String, usize, f32)> = Vec::new();
    let mut files: Vec<(std::path::PathBuf, bool)> = Vec::new();
    let mut out = std::collections::HashMap::new();
    for m in meshes {
        let Mesh3::Model { file: path, scale } = &m.mesh else {
            continue;
        };
        let key = match model_key(dir, path, *scale) {
            Ok(key) => key,
            // Ошибку записки покажет цикл по моделям (он считает ключ заново).
            Err(_) => continue,
        };
        if out.contains_key(&key) || jobs.iter().any(|j| j.0 == key) {
            continue;
        }
        let full = reyvec_files::path_of(dir, path);
        let note = match model_settings(&full) {
            Ok(note) => note,
            Err(e) => {
                out.insert(key, Err(e));
                continue;
            }
        };
        let file = (full, note.up == reyvec_files::import::Up::Z);
        let at = match files.iter().position(|f| *f == file) {
            Some(at) => at,
            None => {
                files.push(file);
                files.len() - 1
            }
        };
        jobs.push((key, at, *scale * note.scale));
    }
    // Большие файлы — первыми, чтобы самая долгая работа не досталась последней.
    let size = |f: &(std::path::PathBuf, bool)| std::fs::metadata(&f.0).map_or(0, |m| m.len());
    let mut order: Vec<usize> = (0..jobs.len()).collect();
    order.sort_by_key(|&j| std::cmp::Reverse(size(&files[jobs[j].1])));
    let jobs: Vec<(String, usize, f32)> = order.into_iter().map(|j| jobs[j].clone()).collect();
    // Ход загрузки: файл и каждый его размер — по шагу.
    LOAD_DONE.store(0, std::sync::atomic::Ordering::Relaxed);
    LOAD_TOTAL.store(
        files.len() + jobs.len(),
        std::sync::atomic::Ordering::Relaxed,
    );
    let step = || {
        LOAD_DONE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    };
    // Шаг 1: каждый файл читается один раз, в размере 1 (картинки, разбор .glb).
    let read: Vec<Result<Arc<Model>, String>> = in_parallel(&files, |(full, z_up)| {
        let model = load_turned(full, 1.0, *z_up).map(Arc::new);
        step();
        model
    });
    // Шаг 2: для каждого размера — свои треугольники, тени-оболочки и кирпич поля.
    let done = in_parallel(&jobs, |(_, at, scale)| {
        let (full, z_up) = &files[*at];
        let base = read[*at].clone()?;
        let model = if *scale == 1.0 {
            base
        } else if base.skeleton.is_some() {
            // Скелет хранит размер в костях и клипах: такой файл читается заново.
            Arc::new(load_turned(full, *scale, *z_up)?)
        } else {
            Arc::new(scaled(&base, *scale))
        };
        let all: Vec<[Vec3; 3]> = model
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().copied())
            .collect();
        // Оболочки для теней и кирпич поля — две независимые работы: у большой
        // модели каждая идёт секунды, поэтому параллельно.
        // Готовые — из кэша на диске (вторая загрузка той же модели).
        let ((brick, open), proxies) = reyvec_sdf::bake_cache::baked(&all, || {
            std::thread::scope(|scope| {
                let proxies = scope.spawn(|| reyvec_sdf::model3d::convex_proxies(&all));
                let brick = Brick::bake(&all);
                (brick, proxies.join().expect("поток оболочек"))
            })
        });
        step();
        Ok(Preloaded {
            model,
            proxies: Arc::new(proxies),
            brick: Arc::new((brick.map(Arc::new), open)),
        })
    });
    out.extend(jobs.into_iter().map(|j| j.0).zip(done));
    out
}

/// Сколько моделей из файлов уже готово и сколько всего у сцены, которая сейчас
/// читается ([`SpaceScene::parse_in`]): окно показывает это, пока идёт загрузка.
/// Общее на программу — если читаются две сцены сразу, числа у последней начатой.
pub fn load_progress() -> (usize, usize) {
    use std::sync::atomic::Ordering;
    (
        LOAD_DONE.load(Ordering::Relaxed),
        LOAD_TOTAL.load(Ordering::Relaxed),
    )
}

static LOAD_DONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static LOAD_TOTAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Модель без скелета в другом размере: все точки умножаются на `s` (нормали и
/// текстуры те же — размер одинаков по всем осям).
fn scaled(model: &reyvec_sdf::model3d::Model, s: f32) -> reyvec_sdf::model3d::Model {
    let part = |p: &reyvec_sdf::model3d::ModelPart| {
        let mut p = p.clone();
        for t in &mut p.triangles {
            *t = t.map(|v| v * s);
        }
        p
    };
    reyvec_sdf::model3d::Model {
        parts: model.parts.iter().map(part).collect(),
        lods: model
            .lods
            .iter()
            .map(|l| l.iter().map(part).collect())
            .collect(),
        hulls: model
            .hulls
            .iter()
            .map(|h| h.iter().map(|v| *v * s).collect())
            .collect(),
        // Точки для деталей (SOCKET_): место растёт с размером, поворот тот же.
        sockets: model
            .sockets
            .iter()
            .map(|(name, socket)| {
                let mut socket = *socket;
                socket.at = socket.at.map(|x| x * s);
                (name.clone(), socket)
            })
            .collect(),
        ..model.clone()
    }
}

/// `f` для каждого элемента на всех ядрах процессора; ответы — в том же порядке.
fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 32)
        .min(items.len().max(1));
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        mine.push((i, f(item)));
                    }
                    mine
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("поток чтения моделей"))
            .collect()
    });
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

fn model_settings(file: &Path) -> Result<reyvec_files::import::MeshSettings, String> {
    use reyvec_files::import::{ImportSettings, MeshSettings, settings_of};
    Ok(match settings_of(file)? {
        Some(ImportSettings::Mesh(m)) => m,
        _ => MeshSettings::default(),
    })
}

/// Материал части модели из файла (Мк.1, Мк.2): цвет, текстура цвета, вырез, карта
/// нормалей, картинки шероховатости с металлом и свечения, блеск и свечение. `texture`,
/// `normal`, `mr`, `emissive` — номера в `SpaceScene::textures` плюс 1.
fn model_material(
    part: &reyvec_sdf::model3d::ModelPart,
    texture: Option<u32>,
    normal: Option<u32>,
    mr: Option<u32>,
    emissive: Option<u32>,
) -> Material3 {
    Material3 {
        color: part.color,
        // Свечение моделей — своим цветом (maps.emissive), а не долей цвета.
        glow: 0.0,
        grid: false,
        texture: texture.unwrap_or(0),
        // Блеск — самый большой у точек части: проход отражений считает только там, где
        // он не ноль, а доля отражения точки берётся по картинке.
        shine: part.shine,
        rough: part.rough,
        bulb: false,
        solid: None,
        maps: reyvec_sdf::shape3d::MaterialMaps {
            cutout: part.cutout.unwrap_or(0.0),
            normal: normal.unwrap_or(0),
            mr: mr.unwrap_or(0),
            emissive_map: emissive.unwrap_or(0),
            emissive: part.emissive,
            metal: part.metal,
            glass: part.glass,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Жн.15 в 3D: в зоне камера на своём расстоянии, в зоне внутри зоны — на меньшей
    /// зоны, вне зон — как у героя.
    /// Кам.3: уровень-меню демо читается, и у него есть камера для кадра за меню.
    #[test]
    fn demo_menu_level_reads_with_a_camera() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/scenes/menyu.rspace"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let scene = SpaceScene::parse_in(&text, Path::new(path).parent()).unwrap();
        assert!(scene.hero.is_none(), "за меню героя нет");
        assert_eq!(scene.cameras.first().map(|c| c.name.as_str()), Some("меню"));
    }

    #[test]
    fn level_cameras_are_read_and_checked() {
        let scene = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
            cameras: [
                (name: "у ворот", eye: (8.0, 3.0, 0.0), look_at: (0.0, 1.0, 0.0), fov: 40.0,
                 zone: (at: (6.0, 1.0, 0.0), size: (4.0, 3.0, 4.0)), blend: 1.2),
                (name: "башня", eye: (0.0, 12.0, 0.0), look_at: (0.0, 0.0, 1.0), follow: true),
            ],
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [])"#,
        )
        .unwrap();
        assert_eq!(scene.cameras.len(), 2);
        let gate = &scene.cameras[0];
        assert!((gate.fov_y() - 40f32.to_radians()).abs() < 1e-6);
        assert!(gate.zone.unwrap().contains([7.0, 0.5, 1.0]));
        assert!(!gate.zone.unwrap().contains([9.0, 0.5, 1.0]));
        assert!(scene.cameras[1].follow);
        assert_eq!(scene.cameras[1].blend, 0.6, "переход по умолчанию");
        let bad = |cams: &str| {
            SpaceScene::parse(&format!(
                r#"(format: "reyvec-space", version: 1, cameras: [{cams}],
                materials: [(name: "м", color: (0.5, 0.5, 0.5))], objects: [])"#
            ))
            .unwrap_err()
        };
        assert!(bad(r#"(eye: (1.0, 1.0, 1.0))"#).contains("нужно имя"));
        let twice = bad(r#"(name: "а", eye: (1.0, 1.0, 1.0)), (name: "а", eye: (2.0, 1.0, 1.0))"#);
        assert!(twice.contains("уже есть"), "{twice}");
        assert!(
            bad(r#"(name: "а", eye: (0.0, 1.0, 0.0), look_at: (0.0, 1.0, 0.0))"#)
                .contains("некуда смотреть")
        );
        assert!(bad(r#"(name: "а", fov: 170.0)"#).contains("fov"));
        assert!(
            bad(r#"(name: "а", zone: (at: (0.0, 0.0, 0.0), size: (1.0, 0.0, 1.0)))"#)
                .contains("zone")
        );
    }

    /// Зф.2: акустика сцены и её зоны из файла: в туннеле «Холмов» гулко, в гроте —
    /// своя, снаружи — открытое место; ошибка в имени заготовки — ошибка файла.
    #[test]
    fn sound_zones_of_the_hills() {
        use reyvec_frame::Acoustics;
        let text = include_str!("../../../scenes/3d/hills.rspace");
        let file: SpaceFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .unwrap();
        assert_eq!(file.sound_zones.len(), 2);
        let zones: Vec<SoundZone3> = file
            .sound_zones
            .iter()
            .map(|z| SoundZone3 {
                at: z.at,
                size: z.size,
                acoustics: z.acoustics.resolve().unwrap(),
            })
            .collect();
        let pick = |p| SoundZone3::pick(&zones, p, Acoustics::OPEN);
        let tunnel = pick([-10.0, 14.0, 8.0]);
        assert_eq!((tunnel.echo, tunnel.time), (Acoustics::CAVE.echo, 2.5));
        let grotto = pick([0.0, 17.0, 20.0]);
        assert_eq!((grotto.echo, grotto.room), (0.35, Acoustics::ROOM.room));
        assert_eq!(pick([0.0, 40.0, -50.0]), Acoustics::OPEN);

        let bad = SpaceScene::parse_in(
            r#"(format: "reyvec-space", version: 1, acoustics: "болото")"#,
            None,
        )
        .unwrap_err();
        assert!(bad.contains("acoustics") && bad.contains("болото"), "{bad}");
        let bad = SpaceScene::parse_in(
            r#"(format: "reyvec-space", version: 1,
                sound_zones: [(at: (0, 0, 0), size: (1, 1, 1), acoustics: "болото")])"#,
            None,
        )
        .unwrap_err();
        assert!(bad.contains("sound_zones[0]"), "{bad}");
        let ok = SpaceScene::parse_in(
            r#"(format: "reyvec-space", version: 1, acoustics: "hall")"#,
            None,
        )
        .unwrap();
        assert_eq!(ok.acoustics, Acoustics::HALL);
    }

    #[test]
    fn hero_camera_follows_the_smallest_zone() {
        let scene = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
            hero: (distance: 5.0, height: 1.5, zones: [
                (at: (0.0, 1.0, 0.0), size: (10.0, 4.0, 10.0), distance: 3.0, height: 1.4),
                (at: (2.0, 1.0, 0.0), size: (2.0, 4.0, 2.0), distance: 1.8, height: 1.3),
            ]),
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [])"#,
        )
        .unwrap();
        let h = scene.hero.as_ref().unwrap();
        assert_eq!(h.camera_at([20.0, 0.0, 0.0]), (5.0, 1.5));
        assert_eq!(h.camera_at([-3.0, 0.0, 0.0]), (3.0, 1.4));
        assert_eq!(h.camera_at([2.2, 0.0, 0.3]), (1.8, 1.3));
    }

    #[test]
    fn example_reads_and_moves() {
        let scene = SpaceScene::parse(EXAMPLE).unwrap();
        assert!(scene.object_count() >= 7);
        let a = scene.frame(0.0);
        let b = scene.frame(1.0);
        assert_eq!(a.shapes.len(), b.shapes.len());
        assert_eq!(a.lamps.len(), 2);
        assert_ne!(a.lamps[0].at, b.lamps[0].at, "тёплая лампа летает по кругу");
        assert_eq!(a.lamps[1].at, b.lamps[1].at, "холодная висит");
        for s in &b.shapes {
            assert!(reyvec_sdf::shape3d::compile(s).is_ok());
        }
    }

    /// Экран в мире (И.7): плоский прямоугольник со своей текстурой-заглушкой,
    /// светящимся материалом и точками картинки у вершин; без тени.
    #[test]
    fn screen_mesh_gets_its_own_texture() {
        let text = r#"(
            format: "reyvec-space",
            version: 1,
            materials: [(name: "пол", color: (0.2, 0.2, 0.2))],
            lamps: [],
            objects: [],
            meshes: [
                (name: "телефон", mesh: Screen(ui: "phone", size: (0.07, 0.15)), at: (0.0, 1.0, 0.0)),
                (name: "табло", mesh: Screen(ui: "board", size: (2.0, 1.0), pixels: (640, 320), glow: 0.5)),
            ],
        )"#;
        let scene = SpaceScene::parse(text).unwrap();
        assert_eq!(scene.screens.len(), 2);
        assert_eq!(scene.screens[0].ui, "phone");
        // Без pixels — 1024 по длинной стороне.
        assert_eq!(scene.screens[0].pixels, [478, 1024]);
        assert_eq!(scene.screens[1].pixels, [640, 320]);
        assert_eq!(scene.textures.len(), 2);
        let m = scene.materials[scene.materials.len() - 1];
        assert_eq!((m.texture, m.glow), (2, 0.5));
        let frame = scene.frame(0.0);
        assert_eq!(frame.meshes[0].triangles.len(), 2);
        assert_eq!(frame.meshes[0].uvs.len(), 2);
        assert!(scene.bricks.is_empty(), "у плоского экрана нет тени");
        let bad = text.replace(
            "mesh: Screen(ui: \"board\"",
            "material: \"пол\", mesh: Screen(ui: \"board\"",
        );
        assert!(
            SpaceScene::parse(&bad)
                .unwrap_err()
                .contains("свой материал")
        );
    }

    /// Монитор — заготовка уровня: корпус тёмным пластиком (с тенью), стекло с экраном
    /// перед ним; мышь попадает в середину экрана, корпус ей не мешает. Повёрнутый
    /// монитор поворачивает и стекло. Без `ui` — выключенный, экрана нет.
    #[test]
    fn monitor_shows_its_screen_on_glass() {
        let text = r#"(
            format: "reyvec-space",
            version: 1,
            materials: [],
            lamps: [],
            objects: [],
            meshes: [
                (name: "монитор", at: (0.0, 0.8, 0.0), mesh: Monitor(ui: "main")),
            ],
        )"#;
        let scene = SpaceScene::parse(text).unwrap();
        assert_eq!(scene.screens.len(), 1);
        assert_eq!(scene.screens[0].ui, "main");
        assert_eq!(scene.screens[0].pixels, [1024, 580]);
        let frame = scene.frame(0.0);
        assert_eq!(frame.meshes.len(), 2, "корпус и стекло");
        assert_eq!(frame.meshes[1].uvs.len(), 2);
        assert_eq!(scene.bricks.len(), 1, "тень — от корпуса");
        let (glass, _) = Mesh3::Monitor {
            ui: "main".into(),
            size: [0.6, 0.34],
            pixels: [0, 0],
            glow: 1.0,
            stand: true,
            shared: false,
        }
        .screen_glass()
        .unwrap();
        let mid = Vec3::new(0.0, 0.8, 0.0) + glass;
        let eye = mid + Vec3::Z * 2.0;
        let hit = scene.screen_at(0.0, eye, Vec3::NEG_Z).unwrap();
        assert!((hit.uv[0] - 0.5).abs() < 1e-3 && (hit.uv[1] - 0.5).abs() < 1e-3);
        let face = scene.screen_face(0, 0.0).unwrap();
        assert!(face.center.distance(mid) < 1e-4);
        // Повёрнут на 90° вокруг y: лицом к +x.
        let turned = SpaceScene::parse(
            &text.replace("mesh: Monitor", "turn: (0.0, 90.0, 0.0), mesh: Monitor"),
        )
        .unwrap();
        let face = turned.screen_face(0, 0.0).unwrap();
        assert!(face.normal.distance(Vec3::X) < 1e-4, "{face:?}");
        let hit = turned
            .screen_at(0.0, face.center + Vec3::X * 2.0, Vec3::NEG_X)
            .unwrap();
        assert!((hit.uv[0] - 0.5).abs() < 1e-3);
        // Выключенный монитор.
        let off = SpaceScene::parse(&text.replace("Monitor(ui: \"main\")", "Monitor()")).unwrap();
        assert!(off.screens.is_empty());
        assert_eq!(off.frame(0.0).meshes.len(), 2);
    }

    /// У каждого экрана в мире свой живой экран: два монитора с одним `ui` — `menu` и
    /// `menu#2` (файл один), общие (`shared`) — один `menu` на всех; свой, стоящий
    /// раньше общего, уступает ему имя.
    #[test]
    fn each_screen_lives_its_own_life_unless_shared() {
        let scene = |meshes: &str| {
            let text = format!(
                r#"(format: "reyvec-space", version: 1, materials: [], lamps: [], objects: [],
                meshes: [{meshes}])"#
            );
            let s = SpaceScene::parse(&text).unwrap();
            s.screens.iter().map(|w| w.key.clone()).collect::<Vec<_>>()
        };
        let own = scene(
            r#"(mesh: Monitor(ui: "menu")), (mesh: Monitor(ui: "menu")),
            (mesh: Screen(ui: "menu", size: (1.0, 1.0))), (mesh: Monitor(ui: "hud"))"#,
        );
        assert_eq!(own, ["menu", "menu#2", "menu#3", "hud"]);
        assert!(own.iter().all(|k| screen_file(k) == "menu" || k == "hud"));
        let shared = scene(
            r#"(mesh: Monitor(ui: "menu", shared: true)), (mesh: Monitor(ui: "menu", shared: true)),
            (mesh: Monitor(ui: "menu"))"#,
        );
        assert_eq!(shared, ["menu", "menu", "menu#2"]);
        let late =
            scene(r#"(mesh: Monitor(ui: "menu")), (mesh: Monitor(ui: "menu", shared: true))"#);
        assert_eq!(late, ["menu#2", "menu"]);
        assert_eq!(screen_file("menu/main#12"), "menu/main");
        assert_eq!(screen_file("a#b"), "a#b");
    }

    /// Луч мыши находит точку на экране в мире (И.7б), а сквозь стену — нет.
    #[test]
    fn ray_finds_the_point_on_a_screen() {
        let text = r#"(
            format: "reyvec-space",
            version: 1,
            materials: [(name: "камень", color: (0.5, 0.5, 0.5))],
            lamps: [],
            objects: [],
            meshes: [
                (name: "табло", at: (0.0, 1.0, 0.0), mesh: Screen(ui: "board", size: (2.0, 1.0))),
            ],
        )"#;
        let scene = SpaceScene::parse(text).unwrap();
        let eye = Vec3::new(0.0, 1.0, 3.0);
        // В середину.
        let hit = scene.screen_at(0.0, eye, Vec3::NEG_Z).unwrap();
        assert_eq!(hit.screen, 0);
        assert!((hit.uv[0] - 0.5).abs() < 1e-4 && (hit.uv[1] - 0.5).abs() < 1e-4);
        assert!((hit.distance - 3.0).abs() < 1e-4);
        // В левый верхний угол: x −0.9, y +0.4 от середины.
        let to = Vec3::new(-0.9, 1.4, 0.0);
        let hit = scene.screen_at(0.0, eye, (to - eye).normalize()).unwrap();
        assert!((hit.uv[0] - 0.05).abs() < 1e-3 && (hit.uv[1] - 0.1).abs() < 1e-3);
        // Мимо и сзади.
        assert!(scene.screen_at(0.0, eye, Vec3::Z).is_none());
        let to = Vec3::new(1.5, 1.0, 0.0);
        assert!(scene.screen_at(0.0, eye, (to - eye).normalize()).is_none());
        let back = Vec3::new(0.0, 1.0, -3.0);
        assert!(
            scene.screen_at(0.0, back, Vec3::Z).is_none(),
            "сзади экран не нажимается"
        );
        // Стена из формы SDF и стена-модель между глазом и экраном.
        for wall in [
            r#"objects: [(name: "стена", material: "камень", at: (0.0, 1.0, 1.5), shape: Box(size: (3.0, 3.0, 0.1)))],"#,
            r#"objects: [], meshes: [(name: "стена", material: "камень", at: (0.0, 1.0, 1.5), mesh: Block(size: (3.0, 3.0, 0.1))),"#,
        ] {
            let walled = if wall.contains("meshes") {
                text.replace("objects: [],\n            meshes: [", wall)
            } else {
                text.replace("objects: [],", wall)
            };
            let scene = SpaceScene::parse(&walled).unwrap();
            assert!(scene.screen_at(0.0, eye, Vec3::NEG_Z).is_none(), "{wall}");
        }
    }

    /// Телефон в руке (И.7г): едет с камерой, убирается за кадр, подносится к лицу.
    #[test]
    fn held_phone_follows_the_camera() {
        let text = r#"(
            format: "reyvec-space",
            version: 1,
            materials: [(name: "корпус", color: (0.1, 0.1, 0.1))],
            lamps: [],
            objects: [],
            meshes: [
                (name: "телефон", material: "корпус", held: true, at: (0.3, -0.2, -0.607),
                    turn: (0.0, -15.0, 0.0), mesh: Block(size: (0.08, 0.16, 0.01))),
                (name: "экран", held: true, at: (0.3, -0.2, -0.6), turn: (0.0, -15.0, 0.0),
                    mesh: Screen(ui: "phone", size: (0.07, 0.15))),
            ],
        )"#;
        let mut scene = SpaceScene::parse(text).unwrap();
        assert!(scene.has_held_screen());
        assert!(scene.bricks.is_empty(), "в руке — без тени");
        let camera =
            reyvec_sdf::Camera3D::looking_at(Vec3::new(2.0, 1.6, 3.0), Vec3::new(0.0, 1.6, 0.0));
        let hand = |lift, face| Hand {
            eye: camera.eye,
            turn: glam::Mat3::from_cols(camera.right(), camera.up(), -camera.forward()),
            lift,
            face,
            aspect: 16.0 / 9.0,
        };
        let middle = |scene: &SpaceScene| {
            let (o, d) = camera.ray([0.0, 0.0], 16.0 / 9.0);
            scene.screen_at(0.0, o, d)
        };
        // Убран: мышь его не находит.
        scene.set_hand(hand(0.0, 0.0));
        assert!(scene.screen_face(0, 0.0).is_none());
        // В руке: справа внизу от середины кадра.
        scene.set_hand(hand(1.0, 0.0));
        let face = scene.screen_face(0, 0.0).unwrap();
        let p = camera.project(face.center, 16.0 / 9.0).unwrap();
        assert!(p.x > 0.2 && p.y < -0.2, "{p}");
        assert!(middle(&scene).is_none());
        assert!(
            !scene.frame(0.0).still.iter().any(|&s| s),
            "в руке не стоит на месте"
        );
        // У лица: экран посередине и смотрит в глаз.
        scene.set_hand(hand(1.0, 1.0));
        let face = scene.screen_face(0, 0.0).unwrap();
        let p = camera.project(face.center, 16.0 / 9.0).unwrap();
        assert!(p.x.abs() < 1e-3 && p.y.abs() < 1e-3, "{p}");
        assert!(face.normal.dot(-camera.forward()) > 0.999);
        let hit = middle(&scene).unwrap();
        assert!((hit.uv[0] - 0.5).abs() < 1e-3 && (hit.uv[1] - 0.5).abs() < 1e-3);
        // Корпус едет вместе с экраном и остаётся за ним: экран не заслонён.
        let frame = scene.frame(0.0);
        let body = frame.meshes[0]
            .triangles
            .iter()
            .flatten()
            .fold(Vec3::ZERO, |a, v| a + *v)
            / 36.0;
        assert!((body - face.center).dot(face.normal) < 0.0);
    }

    /// Сцена «почвы» (Мт.5, `scenes/3d/earth.rspace`): земля с почвами хранит
    /// нетронутые высоты — до лепки траншеи; у земли без почв копии нет.
    #[test]
    fn earth_example_keeps_untouched_heights() {
        let text = include_str!("../../../scenes/3d/earth.rspace");
        let scene = SpaceScene::parse(text).unwrap();
        let rays = scene.terrain_rays().unwrap();
        let map = scene.terrain().unwrap();
        for x in [-14.0, 0.0, 7.0, 21.0] {
            let now = rays.height(x, 0.0);
            let was = rays.untouched_height(x, 0.0);
            assert!((now + 2.0).abs() < 0.05, "дно траншеи на −2 м: {now}");
            assert!(
                was > -0.8 && was - now > 1.2,
                "до траншеи {was}, теперь {now}"
            );
            assert_eq!(map.height(x, 0.0), now);
        }
        // Вдали от траншеи — та же земля.
        assert_eq!(rays.untouched_height(0.0, 20.0), rays.height(0.0, 20.0));
        let plain = SpaceScene::parse(include_str!("../../../scenes/3d/hills.rspace")).unwrap();
        let hills = plain.terrain_rays().unwrap();
        assert_eq!(hills.untouched_height(0.0, 0.0), hills.height(0.0, 0.0));
    }

    /// Сцена «материалы» (0028, `scenes/3d/materials.rspace`): у каждого предмета свой
    /// сплошной материал в осях детали (Мт.2: размер — размер детали); ошибка в имени —
    /// понятный текст.
    #[test]
    fn materials_example_reads_solids() {
        let text = include_str!("../../../scenes/3d/materials.rspace");
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let solids = scene.materials.iter().filter(|m| m.solid.is_some()).count();
        assert_eq!(solids, scene.materials.len());
        // Ящик, покрашенный кистью IsoClay (Мт.4а): материалы взяты из файла модели.
        assert!(
            scene
                .materials
                .iter()
                .any(|m| m.solid.is_some_and(|s| s.burn == 0.7))
        );
        assert!(
            scene
                .materials
                .iter()
                .any(|m| m.solid.is_some_and(|s| s.wet == 1.0))
        );
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
        let board = scene.materials[1].solid.unwrap();
        assert_eq!(board.on, reyvec_sdf::solid_material::SolidOn::Part);
        assert_eq!(board.center, [0.0; 3]);
        assert_eq!(board.half, [0.0; 3]);
        let bad = text.replace("\"oak\"", "\"дубок\"");
        let err = SpaceScene::parse(&bad).unwrap_err().to_string();
        assert!(err.contains("дуб") && err.contains("дубок"), "{err}");
    }

    /// Пример экранов в мире (И.7а, `scenes/3d/screens.rspace`): телефон и табло.
    #[test]
    fn screens_example_reads() {
        let text = include_str!("../../../scenes/3d/screens.rspace");
        let mut scene = SpaceScene::parse(text).unwrap();
        let names: Vec<&str> = scene.screens.iter().map(|s| s.ui.as_str()).collect();
        assert_eq!(names, ["phone", "demo", "menu", "phone"]);
        assert_eq!(scene.screens[0].pixels, [540, 1170]);
        // Телефон в руке (И.7г) от камеры сцены: виден и не заслонён своим корпусом.
        assert!(scene.has_held_screen());
        let camera = scene.home_camera();
        for face in [0.0, 1.0] {
            scene.set_hand(Hand {
                eye: camera.eye,
                turn: glam::Mat3::from_cols(camera.right(), camera.up(), -camera.forward()),
                lift: 1.0,
                face,
                aspect: 16.0 / 9.0,
            });
            let held = scene.screen_face(3, 0.0).unwrap();
            let p = camera.project(held.center, 16.0 / 9.0).unwrap();
            assert!(p.x.abs() < 1.0 && p.y.abs() < 1.0, "в кадре: {p}");
            let dir = (held.center - camera.eye).normalize();
            let hit = scene.screen_at(0.0, camera.eye, dir).unwrap();
            assert_eq!(hit.screen, 3);
        }
        // Монитор на столе (заготовка уровня): виден с камеры сцены, мышь в его середину
        // попадает в экран, а не в корпус и не в стол.
        let camera = scene.home_camera();
        scene.set_hand(Hand::default());
        let mid = scene.screen_face(2, 0.0).unwrap().center;
        let p = camera.project(mid, 16.0 / 9.0).unwrap();
        assert!(p.x.abs() < 1.0 && p.y.abs() < 1.0, "монитор в кадре: {p}");
        let hit = scene
            .screen_at(0.0, camera.eye, (mid - camera.eye).normalize())
            .unwrap();
        assert_eq!(hit.screen, 2);
    }

    /// Опечатка в имени настройки — ошибка с её именем, а не тихий пропуск (так
    /// `compute: true` в старой сборке не выглядит включённым).
    #[test]
    fn unknown_keys_are_errors() {
        let text = EXAMPLE.replacen("version: 1,", "version: 1,\n    computе: true,", 1);
        let err = SpaceScene::parse(&text).unwrap_err();
        assert!(err.contains("computе"), "{err}");
        let text = EXAMPLE.replacen("version: 1,", "version: 1,\n    compute: false,", 1);
        assert!(!SpaceScene::parse(&text).unwrap().compute);
        // По умолчанию лучи вычислительным шейдером: обновление (update.bat) затирает
        // правки в файлах сцен, и строка `compute: true` пропадала.
        assert!(SpaceScene::parse(EXAMPLE).unwrap().compute);
    }

    /// Буфер геометрии различает MAX_MATERIALS материалов (7.20б): файл с большим числом —
    /// понятная ошибка, а не тихо слитые цвета.
    #[test]
    fn too_many_materials_is_an_error() {
        let list = |n: usize| {
            (0..n)
                .map(|i| format!(r##"(name: "м{i}", color: "#808080")"##))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let file = |n: usize| {
            format!(
                r##"(format: "reyvec-space", version: 1, materials: [{}])"##,
                list(n)
            )
        };
        assert!(SpaceScene::parse(&file(MAX_MATERIALS)).is_ok());
        let err = SpaceScene::parse(&file(MAX_MATERIALS + 1)).unwrap_err();
        assert!(err.contains(&MAX_MATERIALS.to_string()), "{err}");
    }

    #[test]
    fn hex_colors_are_srgb() {
        let c = Color3::Hex("#ff8000".into()).linear().unwrap();
        assert_eq!(c[0], 1.0);
        assert!((c[1] - 0.2158).abs() < 1e-3);
        assert_eq!(c[2], 0.0);
        assert!(Color3::Hex("#ff80".into()).linear().is_err());
        assert_eq!(
            Color3::Linear([0.1, 0.2, 0.3]).linear().unwrap(),
            [0.1, 0.2, 0.3]
        );
    }

    #[test]
    fn errors_say_what_is_wrong() {
        let bad = |text: &str| SpaceScene::parse(text).unwrap_err();
        let head = r##"(format: "reyvec-space", version: 1, materials: [(name: "камень", color: "#888888")], "##;
        let e = bad(&format!(
            r##"{head} objects: [(name: "шар", material: "глина", shape: Sphere(radius: 1.0))])"##
        ));
        assert!(
            e.contains("«шар»") && e.contains("«глина»") && e.contains("«камень»"),
            "{e}"
        );
        let e = bad(r##"(format: "reyvec-scene", version: 1)"##);
        assert!(e.contains("reyvec-space"), "{e}");
        let e = bad(&format!(
            r##"{head} objects: [(material: "камень", shape: Sphere(radius: ))])"##
        ));
        assert!(!e.is_empty());
    }

    #[test]
    fn animate_inside_a_shape_moves_only_that_part() {
        let s = Shape3::Union {
            smooth: 0.0,
            shapes: vec![
                Shape3::Sphere { radius: 0.5 },
                Shape3::Animate {
                    bob: Bob {
                        by: [2.0, 0.0, 0.0],
                        period: 4.0,
                    },
                    circle: Circle::default(),
                    spin: [0.0; 3],
                    shape: Box::new(Shape3::Sphere { radius: 0.5 }.at([0.0, 3.0, 0.0])),
                },
            ],
        };
        // Через четверть периода вторая сфера сдвинута на 2 по X.
        let t1 = s.at_time(1.0);
        assert!(t1.distance(Vec3::new(2.0, 3.0, 0.0)) < -0.49);
        assert!(t1.distance(Vec3::ZERO) < -0.49, "первая на месте");
        assert!(
            s.distance(Vec3::new(0.0, 3.0, 0.0)) < -0.49,
            "без времени — момент 0"
        );
    }

    /// Меняется во времени (8.20е) только форма, у которой часть движется внутри операции:
    /// в примере сцены «3D» — слизь. Движение целиком (`bob`, `spin`) — не меняется.
    #[test]
    fn only_shapes_with_moving_parts_morph() {
        let text = include_str!("../../../scenes/3d/space.rspace");
        let scene = SpaceScene::parse_in(text, None).expect("сцена");
        let morphing = scene.morphing();
        let frame = scene.frame(0.0);
        assert_eq!(morphing.len(), frame.shapes.len());
        let names: Vec<&str> = scene
            .objects
            .iter()
            .zip(&morphing)
            .filter(|(_, m)| **m)
            .map(|(o, _)| o.name.as_str())
            .collect();
        assert_eq!(names, ["слизь"]);
        let lone = Shape3::Animate {
            bob: Bob {
                by: [1.0, 0.0, 0.0],
                period: 2.0,
            },
            circle: Circle::default(),
            spin: [0.0; 3],
            shape: Box::new(Shape3::Sphere { radius: 0.5 }),
        };
        assert!(!lone.morphs(), "движение целиком");
        let cut = Shape3::Subtract {
            base: Box::new(Shape3::Sphere { radius: 1.0 }),
            cut: vec![lone],
            smooth: 0.0,
        };
        assert!(cut.morphs(), "движется вырез");
    }

    #[test]
    fn recipes_scene_builds_fences_from_recipes() {
        // Фб.1: заборы сцены «рецепты» строит генератор по файлам .rrecipe.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/recipes.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        // Три рецепта, каждый читается один раз, хоть старый забор стоит трижды.
        assert_eq!(scene.model_files.len(), 3);
        // Земля и по 5 материалов на рецепт (столбы, поперечины, три оттенка досок).
        assert_eq!(scene.material_names.len(), 1 + 3 * 5);
        assert!(
            scene
                .material_names
                .iter()
                .any(|n| n == "фабрика/забор-сад/доски")
        );
        let frame = scene.frame(0.0);
        // Земля и пять заборов; у трёх копий старого забора разное число случайности,
        // поэтому все шесть форм разные.
        assert_eq!(frame.shapes.len(), 6);
        for (i, a) in frame.shapes.iter().enumerate() {
            for b in &frame.shapes[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// Фб.4: деталь встаёт и на точку модели glTF (узел `SOCKET_<имя>`), с поворотом
    /// модели; незнакомая точка — ошибка со списком.
    #[test]
    fn details_stand_on_sockets_of_gltf_models() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("sockets.rspace")).unwrap();
        let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
        let find = |n: &str| {
            scene
                .objects()
                .iter()
                .find(|o| o.name == n)
                .unwrap_or_else(|| panic!("нет «{n}»"))
        };
        // Ящик в (0.3, 0, 3.0), повёрнут на 20°; узел ящика на 0,35, верх — ещё на 0,35.
        let pipe = find("труба 3");
        assert!(
            (Vec3::from(pipe.at) - Vec3::new(0.3, 0.7, 3.0)).length() < 1e-4,
            "{:?}",
            pipe.at
        );
        assert!((pipe.turn[1] - 20.0).abs() < 1e-3, "{:?}", pipe.turn);
        let lamp = find("фонарь 3");
        // Ящик на 20° и точка на 90°: фонарь смотрит туда же, куда поворот на 110° по Y
        // (углы могут записаться и иначе, например (180, 70, 180)).
        let r = reyvec_sdf::shape3d::rotation(lamp.turn);
        let want = glam::Mat3::from_rotation_y(110f32.to_radians());
        assert!(
            (r * Vec3::Z - want * Vec3::Z).length() < 1e-4,
            "{:?}",
            lamp.turn
        );
        assert!((r * Vec3::Y - Vec3::Y).length() < 1e-4, "{:?}", lamp.turn);
        let wrong = text.replace("socket: \"бок\"", "socket: \"низ\"");
        let e = SpaceScene::parse_in(&wrong, Some(&dir)).unwrap_err();
        assert!(
            e.contains("нет точки «низ»") && e.contains("бок, верх"),
            "{e}"
        );
    }

    #[test]
    fn details_stand_on_sockets_of_recipes() {
        // Фб.5: генератор «дом» отдаёт точки вместе с формой, они зависят от ручок.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("houses.rspace")).unwrap();
        let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
        let door = scene
            .objects()
            .iter()
            .find(|o| o.name == "дом 2: дверь")
            .unwrap();
        // Дом в (0, 0, −1), глубина 5: фасад на z = 1,5, ниша двери на 8 см глубже.
        assert!(
            (Vec3::from(door.at) - Vec3::new(0.0, 0.0, 1.42)).length() < 1e-4,
            "{:?}",
            door.at
        );
        // Без окон у дома нет и точек окон.
        let no_windows = text.replace(
            "Use(model: \"фабрика/дом-вальма\")",
            "Use(model: \"фабрика/дом-вальма\", params: {\"окна\": 0.0})",
        );
        let e = SpaceScene::parse_in(&no_windows, Some(&dir)).unwrap_err();
        assert!(e.contains("нет точки «окно 1.1»"), "{e}");
    }

    #[test]
    fn details_stand_on_the_sockets_of_their_model() {
        // Фб.4: дверь встаёт на точку «дверь» домика и поворачивается вместе с ним;
        // сдвиг детали считается от точки.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/sockets.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let get = |name: &str| scene.objects().iter().find(|o| o.name == name).unwrap();
        let near = |a: [f32; 3], b: [f32; 3]| (Vec3::from(a) - Vec3::from(b)).length() < 1e-3;
        // Домик стоит прямо в (−3.2, 0, 0): дверь — ровно на точке (0, 0, 1.42).
        assert!(
            near(get("дверь").at, [-3.2, 0.0, 1.42]),
            "{:?}",
            get("дверь").at
        );
        assert!(near(get("дверь").turn, [0.0, 0.0, 0.0]));
        // Второй повёрнут на −35°: дверь повёрнута так же и стоит на повёрнутой точке.
        let house = get("дом 2");
        let door = get("дверь 2");
        let expect = Vec3::from(house.at)
            + reyvec_sdf::shape3d::rotation(house.turn) * Vec3::new(0.0, 0.0, 1.42);
        assert!(
            near(door.at, expect.to_array()),
            "{:?} vs {expect}",
            door.at
        );
        assert!((door.turn[1] + 35.0).abs() < 1e-3, "{:?}", door.turn);
        // Труба 2 поднята на 0.3 м от точки.
        assert!((get("труба 2").at[1] - (3.65 + 0.3)).abs() < 1e-3);
    }

    #[test]
    fn roman_kaykit_assets_load() {
        // Ассеты Романа (2026-12-27): герои KayKit со скелетом и набор «подземелье».
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let heroes =
            SpaceScene::parse_in(include_str!("../../../scenes/3d/geroi.rspace"), Some(dir))
                .unwrap();
        assert_eq!(heroes.mesh_count(), 7);
        let dungeon = SpaceScene::parse_in(
            include_str!("../../../scenes/3d/podzemelie.rspace"),
            Some(dir),
        )
        .unwrap();
        // 25 деталей рядами, 24 плитки пола и ряд из 6 стен.
        assert_eq!(dungeon.mesh_count(), 25 + 24 + 6);
    }

    #[test]
    fn zones_are_filled_by_their_brushes() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("brushes.rspace")).unwrap();
        let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
        let count = |zone: &str| {
            let head = format!("{zone} · ");
            scene
                .objects()
                .iter()
                .filter(|o| o.name.starts_with(&head))
                .count()
        };
        let (new, old, fire) = (count("склад"), count("склад через 30 лет"), count("пожар"));
        assert!(new >= 14, "стеллажи и шкафы: {new}");
        assert!(old > new, "через 30 лет мусора больше: {old} против {new}");
        assert!(fire > 3, "{fire}");
        // Кисть — файл, за которым следят.
        assert!(
            scene
                .model_files
                .iter()
                .any(|f| f.ends_with("brushes/sklad.rbrush"))
        );
        // Неизвестная кисть — ошибка с именем зоны.
        let bad = text.replace("brushes/pozhar.rbrush", "brushes/net.rbrush");
        let e = SpaceScene::parse_in(&bad, Some(&dir)).unwrap_err();
        assert!(e.contains("«пожар»"), "{e}");
    }

    #[test]
    fn states_become_hidden_copies_linked_by_wires() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/scenes/vitrina");
        let text = std::fs::read_to_string(dir.join("bashnya-1.rspace")).unwrap();
        let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
        let objects = scene.objects();
        let find = |n: &str| objects.iter().position(|o| o.name == n).unwrap();
        let first = find("шкаф");
        assert!(!objects[first].start_hidden);
        let names = ["шкаф · открыт", "шкаф · пустой", "шкаф · заполненный"];
        for n in names {
            let o = &objects[find(n)];
            assert!(o.start_hidden, "{n}");
            assert!(o.spot.is_some(), "{n}");
        }
        // Провода по кругу: закрыт → открыт → … → заполненный → закрыт.
        let next = |k: usize| {
            objects[k]
                .wires
                .iter()
                .find(|w| w.action == WireAction::Show)
                .map(|w| w.to.clone())
                .unwrap()
        };
        assert_eq!(next(first), "шкаф · открыт");
        assert_eq!(next(find("шкаф · заполненный")), "шкаф");
        // Ошибки: states без «Места», не у модели.
        let bad = |obj: &str| {
            let t = format!(
                "(format: \"reyvec-space\", version: 1, materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], objects: [{obj}])"
            );
            SpaceScene::parse_in(&t, Some(&dir)).unwrap_err()
        };
        let e = bad(
            r#"(name: "ш", material: "м", shape: Use(model: "мебель/шкаф"), states: ["открыт"])"#,
        );
        assert!(e.contains("spot"), "{e}");
        let e = bad(
            r#"(name: "ш", material: "м", shape: Sphere(radius: 1.0), spot: (say: "x"), states: ["a"])"#,
        );
        assert!(e.contains("Use"), "{e}");
    }

    #[test]
    fn one_cabinet_file_gives_four_states() {
        // Сс.1: шкаф закрыт, «открыт» (ручка дверцы), «пустой» (банок нет),
        // «заполненный» (на точках полок слитки) — из одного файла модели.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/states.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let d = |name: &str, p: [f32; 3]| {
            let o = scene.objects().iter().find(|o| o.name == name).unwrap();
            o.shape.distance(Vec3::from(p))
        };
        let door = [0.3, 1.3, 0.315];
        let jar = [0.0, 0.15, 0.05];
        let ingot = [-0.18, 1.035, 0.0];
        assert!(d("шкаф закрыт", door) < 0.005, "дверца закрыта");
        assert!(d("шкаф открыт", door) > 0.01, "дверца открыта");
        assert!(d("шкаф закрыт", jar) < 0.0 && d("шкаф открыт", jar) < 0.0);
        assert!(d("шкаф пустой", jar) > 0.03, "в пустом банок нет");
        assert!(d("шкаф открыт", ingot) > 0.005, "без слитков");
        assert!(d("шкаф заполненный", ingot) < 0.005, "слиток на полке");
        assert!(d("шкаф заполненный", jar) < 0.0, "банки на месте");
        // Сс.2: износ — тот же шкаф минус выбоины.
        for name in ["шкаф потёртый", "шкаф побитый", "шкаф разбит"]
        {
            let o = scene.objects().iter().find(|o| o.name == name).unwrap();
            assert!(
                matches!(&o.shape, Shape3::Subtract { cut, .. } if !cut.is_empty()),
                "{name}"
            );
        }
        // Сс.3: у обгоревшего свои, тёмные копии материалов модели.
        fn paints(s: &Shape3, out: &mut Vec<u32>) {
            match s {
                Shape3::Paint { material, shape } => {
                    out.push(*material);
                    paints(shape, out);
                }
                Shape3::Union { shapes, .. } => shapes.iter().for_each(|s| paints(s, out)),
                Shape3::Subtract { base, cut, .. } => {
                    paints(base, out);
                    cut.iter().for_each(|s| paints(s, out));
                }
                Shape3::Move { shape, .. }
                | Shape3::Repeat { shape, .. }
                | Shape3::Mirror { shape, .. } => paints(shape, out),
                _ => {}
            }
        }
        let used = |name: &str| {
            let o = scene.objects().iter().find(|o| o.name == name).unwrap();
            let mut m = Vec::new();
            paints(&o.shape, &mut m);
            m
        };
        let bright = |m: &u32| {
            scene.materials[*m as usize]
                .color
                .into_iter()
                .fold(0.0, f32::max)
        };
        let burnt = used("шкаф обгорел");
        assert!(
            burnt.len() >= 3 && burnt.iter().all(|m| bright(m) < 0.1),
            "{burnt:?}"
        );
        let whole = used("шкаф заполненный");
        assert!(whole.iter().any(|m| bright(m) > 0.2));
        assert!(
            burnt.iter().all(|m| !whole.contains(m)),
            "копии, а не те же"
        );
    }

    #[test]
    fn wrong_state_says_which_ones_exist() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let e = SpaceScene::parse_in(
            r#"(format: "reyvec-space", version: 1, materials: [(name: "м", color: (1, 1, 1))],
                objects: [(material: "м", shape: Use(model: "мебель/шкаф", state: "сломан"))])"#,
            Some(dir),
        )
        .unwrap_err();
        assert!(
            e.contains("нет состояния «сломан», есть: заполненный, открыт, пустой"),
            "{e}"
        );
    }

    #[test]
    fn wrong_socket_says_which_ones_exist() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let scene = |objects: &str| {
            SpaceScene::parse_in(
                &format!(
                    "(format: \"reyvec-space\", version: 1, materials: [(name: \"м\", color: (0.5, 0.5, 0.5))], objects: [{objects}])"
                ),
                Some(dir),
            )
        };
        let house = "(name: \"дом\", material: \"м\", shape: Use(model: \"детали/домик\")),";
        let err = scene(&format!(
            "{house} (name: \"д\", material: \"м\", on: (object: \"дом\", socket: \"крыльцо\"), shape: Sphere(radius: 0.1))"
        ))
        .unwrap_err();
        assert!(
            err.contains("нет точки «крыльцо»") && err.contains("дверь"),
            "{err}"
        );
        let err = scene(
            "(name: \"а\", material: \"м\", on: (object: \"б\", socket: \"x\"), shape: Sphere(radius: 0.1)), \
             (name: \"б\", material: \"м\", on: (object: \"а\", socket: \"x\"), shape: Sphere(radius: 0.1))",
        )
        .unwrap_err();
        assert!(err.contains("по кругу"), "{err}");
        let err = scene(&format!(
            "{house} (name: \"д\", material: \"м\", on: (object: \"нет\", socket: \"дверь\"), shape: Sphere(radius: 0.1))"
        ))
        .unwrap_err();
        assert!(err.contains("предмета «нет» нет"), "{err}");
    }

    #[test]
    fn second_kit_turns_the_warehouse_into_a_mine() {
        // Кб.9: тот же уровень с другим набором — те же детали в тех же клетках (имена
        // деталей у наборов общие), другие формы и материалы.
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let parse = |text: &str| SpaceScene::parse_in(text, Some(dir)).unwrap();
        let store = parse(include_str!("../../../scenes/3d/blocks.rspace"));
        let mine = parse(include_str!("../../../scenes/3d/blocks-shakhta.rspace"));
        let blocks = |s: &SpaceScene| {
            let mut v: Vec<String> = s
                .objects()
                .iter()
                .filter(|o| o.name.starts_with("блоки: "))
                .map(|o| o.name.clone())
                .collect();
            v.sort();
            v
        };
        assert_eq!(blocks(&store), blocks(&mine));
        assert!(
            !blocks(&mine)
                .iter()
                .any(|n| n.starts_with("блоки: нет правила"))
        );
        let material = |s: &SpaceScene, name: &str| {
            let o = s
                .objects()
                .iter()
                .find(|o| o.name.starts_with(name))
                .unwrap();
            o.material.clone()
        };
        assert_eq!(material(&store, "блоки: плита "), "бетон-светлый");
        assert_eq!(material(&mine, "блоки: плита "), "доски");
        assert_eq!(material(&mine, "блоки: опора "), "дерево-тёмное");
        // Физика так же сливает детали в коробки: доски с щелями идут плитой, тел
        // намного меньше, чем деталей.
        let pieces = blocks(&mine).len();
        assert!(
            mine.solids().len() * 2 < pieces,
            "{} тел на {pieces} деталей",
            mine.solids().len()
        );
    }

    #[test]
    fn blocks_scene_builds_a_warehouse_from_letters() {
        // Кб.1: склад сцены «блоки» собирают правила набора из букв по этажам.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/blocks.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let names: Vec<&str> = scene.objects().iter().map(|o| o.name.as_str()).collect();
        let count = |prefix: &str| names.iter().filter(|n| n.starts_with(prefix)).count();
        assert_eq!(count("блоки: нет правила"), 0, "все клетки нашли правило");
        // Столбы стены — сами на четырёх углах; проём и окна — тоже «стенка», поэтому
        // рядом с ними стена прямая. Опоры (P) — две внутри.
        // Четыре опоры внутри и две под мостиком (x = 15 и 18, Кб.7: каждая третья).
        assert_eq!(count("блоки: опора "), 6);
        let props: Vec<_> = scene
            .objects
            .iter()
            .filter(|o| o.name.starts_with("блоки: опора ") && o.name.ends_with("·1·3"))
            .collect();
        assert_eq!(props.len(), 2, "опоры мостика");
        assert!(
            props.iter().all(|o| o.at[1].abs() < 1e-4),
            "опора мостика стоит на земле"
        );
        assert_eq!(count("блоки: стена-столб "), 8);
        // Проём внизу и проём на мостик на втором этаже.
        assert_eq!(count("блоки: перемычка "), 2);
        assert_eq!(count("блоки: стекло "), 10);
        // Газон по углам (Кб.7в): островок из 16 клеток — 6 внешних углов, два
        // внутренних (выемки), края и середины; бордюр на каждом краю и угле.
        let lawn = [
            "газон-угол ",
            "газон-выемка ",
            "газон-край ",
            "газон-середина ",
            "газон-накрест ",
        ]
        .map(|p| count(&format!("блоки: {p}")));
        assert_eq!(lawn, [6, 2, 10, 8, 0]);
        assert_eq!(count("блоки: бордюр-"), 6 + 2 + 10);
        // Лестницы — четыре клетки S, марш один на ряд, смотрит «вперёд» (−z), к полу
        // этажом выше: без поворота.
        let flights: Vec<&ObjectEntry> = scene
            .objects
            .iter()
            .filter(|o| o.name.starts_with("блоки: марш "))
            .collect();
        assert_eq!(flights.len(), 2);
        assert!(flights.iter().all(|o| o.turn[1].rem_euclid(360.0) == 0.0));
        assert!(flights.iter().any(|o| o.name.ends_with(" 6·0·3")));
        assert!(flights.iter().any(|o| o.name.ends_with(" 9·1·3")));
        // Под лестницей второго этажа плиты есть, под лестницей первого — нет (земля).
        for z in 3..7 {
            assert!(
                names.contains(&format!("блоки: плита 9·1·{z}").as_str())
                    || names.contains(&format!("блоки: плита-тёмная 9·1·{z}").as_str())
            );
        }
        assert!(
            !names
                .iter()
                .any(|n| n.ends_with(" 6·0·5") && n.contains("плита"))
        );
        // Окна в боковых стенах повёрнуты вдоль z, в передней и задней — вдоль x.
        let turns: Vec<f32> = scene
            .objects
            .iter()
            .filter(|o| o.name.starts_with("блоки: стекло "))
            .map(|o| o.turn[1].rem_euclid(180.0))
            .collect();
        // Боковых окон три: правое окно второго этажа стало проёмом на мостик.
        assert_eq!(turns.iter().filter(|t| **t == 90.0).count(), 3, "{turns:?}");
        let light = count("блоки: плита ");
        let dark = count("блоки: плита-тёмная ");
        assert!(
            dark > 0 && dark < light,
            "{dark} тёмных из {}",
            light + dark
        );
        // Перила: по краям крыши и у дыры над лестницей, но не у выхода лестниц и не
        // на первом этаже.
        let rails: Vec<&ObjectEntry> = scene
            .objects
            .iter()
            .filter(|o| o.name.starts_with("блоки: перила "))
            .collect();
        assert!(!rails.is_empty());
        assert!(
            rails.iter().all(|o| !o.name.contains("·0·")),
            "на первом этаже перил нет"
        );
        for exit in ["6·1·2", "9·2·2"] {
            assert!(
                !rails
                    .iter()
                    .any(|o| o.name.ends_with(exit) && o.turn[1].rem_euclid(360.0) == 180.0),
                "у выхода лестницы {exit} перил нет"
            );
        }
        assert!(rails.iter().any(|o| o.name.ends_with("8·2·2")));
        // Физика (Кб.2): детали — призраки, в мир столкновений идут слитые коробки и два
        // пандуса. Коробок много меньше, чем деталей (с мостиком, Кб.7: 111 тел; деталей
        // 406, а с рядами Кб.7б — 365: мостик и прямые перила — по детали на ряд).
        let ghosts = scene.objects.iter().filter(|o| o.ghost).count();
        let solids = scene.solids();
        let ramps = solids
            .iter()
            .filter(|s| !matches!(s.shape, Shape3::Box { .. }))
            .count();
        assert_eq!(ramps, 2, "пандусы лестниц");
        // Кб.7б: мостик — один настил на весь ряд из шести клеток.
        assert_eq!(count("блоки: мостик "), 1);
        assert!(
            solids.len() * 3 < ghosts,
            "{} тел на {ghosts} деталей",
            solids.len()
        );
        assert!(
            !scene
                .objects
                .iter()
                .any(|o| o.ghost && !o.name.starts_with("блоки: "))
        );
        // Набор — следимый файл, как модели: правка правил перестраивает склад.
        assert!(
            scene
                .model_files
                .iter()
                .any(|f| f.to_string_lossy().ends_with("бетонный-склад.rkit"))
        );
        assert!(scene.material_names.iter().any(|n| n == "стекло"));
    }

    #[test]
    fn blocks_without_a_rule_show_a_red_cube() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/blocks.rspace").replacen(
            "\"#...........#\"",
            "\"#....D......#\"",
            1,
        );
        let scene = SpaceScene::parse_in(&text, Some(dir)).unwrap();
        let red: Vec<&ObjectEntry> = scene
            .objects
            .iter()
            .filter(|o| o.material == NO_RULE)
            .collect();
        assert_eq!(
            red.len(),
            1,
            "проём посреди пола, без стен по бокам — правила нет"
        );
        assert_eq!(red[0].name, "блоки: нет правила 5·0·1");
    }

    #[test]
    fn trees_scene_grows_trees_from_recipes() {
        // Фб.2: деревья сцены «деревья» строит генератор «дерево» по файлам .rrecipe.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/trees.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        // Пять пород и осенний клён; дуб и ель стоят по два раза, а читаются один раз.
        assert_eq!(scene.model_files.len(), 6);
        // Трава и по 4 материала на рецепт (кора и три оттенка листвы).
        assert_eq!(scene.material_names.len(), 1 + 6 * 4);
        assert!(
            scene
                .material_names
                .iter()
                .any(|n| n == "фабрика/берёза/кора")
        );
        let frame = scene.frame(0.0);
        // Трава и девять деревьев, все формы разные.
        assert_eq!(frame.shapes.len(), 10);
        for (i, a) in frame.shapes.iter().enumerate() {
            for b in &frame.shapes[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn tree_leaves_are_meshes_with_crown_shadows_and_near_detail() {
        // Фб.2в: листва деревьев (рецепт версии 3) — сетки рядом с деревом; у переднего
        // ряда тень кроны (невидимые шары), у дуба 2 и осеннего клёна — нет.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/trees.rspace");
        let mut scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let of = |scene: &SpaceScene, tree: &str| -> Vec<usize> {
            (0..scene.meshes.len())
                .filter(|&k| {
                    scene.meshes[k]
                        .entry
                        .name
                        .starts_with(&format!("предмет «{tree}»"))
                })
                .collect()
        };
        let oak = of(&scene, "дуб");
        assert!(!oak.is_empty(), "у дуба нет сеток листвы");
        assert!(oak.iter().all(|&k| !scene.meshes[k].entry.shadow));
        assert!(of(&scene, "сухое").is_empty(), "у голого дерева листвы нет");
        let shadowed: Vec<usize> = scene.shadow_shapes.iter().map(|(i, _)| *i).collect();
        let index = |name: &str| scene.objects.iter().position(|o| o.name == name).unwrap();
        assert!(shadowed.contains(&index("дуб")));
        assert!(!shadowed.contains(&index("дуб 2")));
        assert!(!shadowed.contains(&index("клён осенний")));
        let far = scene.frame(0.0);
        assert_eq!(
            far.proxies.len(),
            shadowed.len(),
            "тени крон — среди невидимых форм"
        );
        // Купы лежат на видеокарте (как модели из файлов): кадр несёт только места.
        assert!(
            far.meshes.is_empty(),
            "листва не перекладывается каждый кадр"
        );
        let triangles = |f: &SpaceFrame| {
            f.models
                .iter()
                .flat_map(ModelPlace::world)
                .map(|m| m.triangles.len())
                .sum::<usize>()
        };
        // Глаз у самого дуба: его купы подробнее, чем без глаза (подробность из файла).
        scene.set_view(Vec3::new(-2.0, 4.0, 5.0));
        let near = scene.frame(0.0);
        assert!(triangles(&near) > triangles(&far));
        scene.set_view(Vec3::new(0.0, 4.0, 200.0));
        assert!(triangles(&scene.frame(0.0)) < triangles(&far));
        for m in near.models.iter().flat_map(ModelPlace::world) {
            assert_eq!(
                m.normals.len(),
                m.triangles.len(),
                "купы с гладкими нормалями"
            );
        }
        // Две подробности одной сетки — одни и те же части: на видеокарте ничего не
        // перегружается, когда глаз подходит ближе.
        let parts = |f: &SpaceFrame| {
            f.models
                .iter()
                .map(|m| std::sync::Arc::as_ptr(&m.parts) as usize)
                .collect::<Vec<_>>()
        };
        assert_eq!(parts(&near), parts(&far));
    }

    #[test]
    fn models_scene_reads_gltf() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/models.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        assert_eq!(scene.mesh_count(), 4);
        // 4 материала сцены, 4 — из файла станка (первая модель без material), 1 — доски
        // ящика, 2 лампочки.
        assert_eq!(scene.materials.len(), 11);
        // Текстура досок ящика (8.14б2) — одна на сцену, на неё ссылается материал досок.
        assert_eq!(scene.textures.len(), 1);
        let boards: Vec<_> = scene.materials.iter().filter(|m| m.texture != 0).collect();
        assert_eq!(boards.len(), 1);
        assert_eq!(boards[0].texture, 1);
        let orange = scene
            .materials
            .iter()
            .position(|m| m.color == [0.80, 0.30, 0.05]);
        assert!(orange.is_some(), "цвет корпуса из файла");
        let frame = scene.frame(0.0);
        // Коробка — встроенный многогранник, собирается в кадре; станок, малый станок и
        // ящик — модели из файлов, их треугольники на видеокарте (С.9е), кадр даёт места.
        assert_eq!(frame.meshes.len(), 1);
        assert_eq!(frame.models.len(), 3);
        // Станок — 4 части по материалам, малый станок — тоже 4 (все «золото»), ящик — 1.
        let all = frame.world_meshes();
        assert_eq!(all.len(), 10);
        let all = &all[1..];
        // У ящика точки текстуры, у остальных нет.
        assert_eq!(all[8].uvs.len(), 12);
        assert!(all[..8].iter().all(|m| m.uvs.is_empty()));
        let gold = 1;
        assert!(all[4..8].iter().all(|m| m.material == gold));
        // Станок и малый станок разного размера — части разные; кадры делят те же части.
        assert!(!std::sync::Arc::ptr_eq(
            &frame.models[0].parts,
            &frame.models[1].parts
        ));
        assert!(std::sync::Arc::ptr_eq(
            &frame.models[0].parts,
            &scene.frame(1.0).models[0].parts
        ));
        // Тени (8.15): по кирпичу поля на модель — станок, малый станок (другой размер —
        // свой кирпич), ящик и коробка.
        assert_eq!(frame.proxies.len(), 4);
        assert_eq!(scene.bricks.len(), 4);
        // Кирпич станка: середина корпуса в тени-заменителе, точка над корпусом — нет.
        let machine = &frame.proxies[0];
        let world = |v: Vec3| reyvec_sdf::shape3d::rotation([0.0, -20.0, 0.0]) * v;
        assert!(machine.distance(world(Vec3::new(-0.25, 0.6, 0.0))) < 0.0);
        assert!(machine.distance(world(Vec3::new(-0.25, 1.05, 0.0))) > 0.0);
        // Как до 8.15: 6 кусков станка, 6 малого, ящик и коробка.
        let mut planes = scene.clone();
        planes.plane_shadows = true;
        assert_eq!(planes.frame(0.0).proxies.len(), 14);
        // Малый станок вдвое меньше: верх дымохода на 1.5 × 0.5.
        let top = all[4..8]
            .iter()
            .flat_map(|m| m.triangles.iter().flatten())
            .map(|v| v.y)
            .fold(0.0, f32::max);
        assert!((top - 0.75).abs() < 1e-4, "{top}");
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    }

    /// Мт.4а: материал модели с именем сплошного материала сцены берёт его, без своего
    /// `material` у модели.
    #[test]
    fn model_material_named_like_a_scene_material_takes_it() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = r##"(format: "reyvec-space", version: 1,
            materials: [(name: "доски", color: "#9a6a3a", solid: (matter: "pine", wet: 0.5))],
            meshes: [(name: "ящик", mesh: Model(file: "models/crate.glb"))])"##;
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        // Свой материал модели не появился: все её треугольники — материала сцены 0.
        assert_eq!(scene.materials.len(), 1, "{:?}", scene.materials);
        assert_eq!(scene.materials[0].solid.map(|s| s.wet), Some(0.5));
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    }

    /// С.9п: дальние версии из файла (`_LOD1`, `_LOD2`) лежат в тех же частях после
    /// полной, кадр выбирает версию по видимому размеру; формы `UCX_` делают модель
    /// твёрдой, а движущуюся — нет.
    #[test]
    fn file_lods_and_solids() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = r#"(format: "reyvec-space", version: 1,
            meshes: [
                (name: "станок", mesh: Model(file: "models/machine-lod.glb")),
                (name: "крутится", at: (3.0, 0.0, 0.0), spin: (0.0, 30.0, 0.0),
                    mesh: Model(file: "models/machine-lod.glb")),
                (name: "коробкой", at: (-3.0, 0.0, 0.0), solid: Box,
                    mesh: Model(file: "models/machine.glb")),
                (name: "сквозь", at: (0.0, 0.0, 3.0), solid: None,
                    mesh: Model(file: "models/machine-lod.glb")),
            ],
        )"#;
        let mut scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let triangles = |f: &SpaceFrame| {
            f.models
                .iter()
                .take(1)
                .flat_map(ModelPlace::world)
                .map(|m| m.triangles.len())
                .sum::<usize>()
        };
        let full = triangles(&scene.frame(0.0));
        assert_eq!(full, 212, "без глаза — полная модель");
        scene.set_view(Vec3::new(0.0, 1.0, 2.0));
        let near = scene.frame(0.0);
        assert_eq!(triangles(&near), full);
        scene.set_view(Vec3::new(0.0, 1.0, 16.0));
        let mid = scene.frame(0.0);
        assert!(triangles(&mid) < full, "{}", triangles(&mid));
        scene.set_view(Vec3::new(0.0, 1.0, 60.0));
        let far = scene.frame(0.0);
        assert!(triangles(&far) < triangles(&mid), "{}", triangles(&far));
        // Части те же: на видеокарте ничего не перегружается.
        assert!(std::sync::Arc::ptr_eq(
            &near.models[0].parts,
            &far.models[0].parts
        ));
        // На процессоре — та же версия.
        let mut cpu = scene.clone();
        cpu.models_per_frame = true;
        let per_frame: usize = cpu
            .frame(0.0)
            .meshes
            .iter()
            .take(4)
            .map(|m| m.triangles.len())
            .sum();
        assert_eq!(per_frame, triangles(&far));
        // Твёрдые: станок (формы из файла) и станок коробкой; крутящийся — нет.
        let solids = scene.mesh_solids();
        assert_eq!(solids.iter().map(|s| s.mesh).collect::<Vec<_>>(), [0, 2]);
        let MeshSolidShape::Hulls(h) = solids[0].shape.as_ref() else {
            panic!("у станка из файла — оболочки");
        };
        assert_eq!(h.len(), 6);
        let MeshSolidShape::Box { lo, hi } = solids[1].shape.as_ref() else {
            panic!("коробкой");
        };
        assert!((hi.y - 1.5).abs() < 1e-4 && lo.y.abs() < 1e-4, "{lo} {hi}");
        assert!(
            scene.notes.iter().any(|n| n.contains("крутится")),
            "{:?}",
            scene.notes
        );
        // Своя дальность: «важный» станок держит подробную версию там, где обычный уже
        // упрощён, «мелочь» упрощается раньше.
        let text = r#"(format: "reyvec-space", version: 1,
            meshes: [
                (name: "обычный", mesh: Model(file: "models/machine-lod.glb")),
                (name: "важный", far: 4.0, mesh: Model(file: "models/machine-lod.glb")),
                (name: "мелочь", far: 0.25, mesh: Model(file: "models/machine-lod.glb")),
            ],
        )"#;
        let mut three = SpaceScene::parse_in(text, Some(dir)).unwrap();
        three.set_view(Vec3::new(0.0, 1.0, 16.0));
        let f = three.frame(0.0);
        let count = |k: usize| -> usize {
            f.models
                .iter()
                .skip(k)
                .take(1)
                .flat_map(ModelPlace::world)
                .map(|m| m.triangles.len())
                .sum()
        };
        assert!(count(0) < 212, "обычный уже упрощён: {}", count(0));
        assert_eq!(count(1), 212, "важный ещё полный");
        assert!(
            count(2) < count(0),
            "мелочь проще: {} {}",
            count(2),
            count(0)
        );
        assert_eq!(lod_for(1.0, 5.0, 3), 0);
        assert_eq!(lod_for(1.0, 15.0, 3), 1);
        assert_eq!(lod_for(1.0, 50.0, 3), 2);
        assert_eq!(lod_for(1.0, 50.0, 1), 0);
    }

    #[test]
    fn same_model_shares_parts_on_gpu() {
        // С.9е: два одинаковых ящика — одни части (одни треугольники на видеокарте), у
        // каждого своё место; ящик в руке поворачивается вместе с местом.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = r#"(format: "reyvec-space", version: 1,
            meshes: [
                (name: "ящик 1", at: (0.0, 0.0, 0.0), mesh: Model(file: "models/crate.glb")),
                (name: "ящик 2", at: (2.0, 0.0, 0.0), turn: (0.0, 90.0, 0.0),
                    mesh: Model(file: "models/crate.glb")),
            ],
        )"#;
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let frame = scene.frame(0.0);
        assert!(frame.meshes.is_empty());
        let [a, b] = &frame.models[..] else {
            panic!("{}", frame.models.len());
        };
        assert!(std::sync::Arc::ptr_eq(&a.parts, &b.parts));
        assert_eq!(b.at, Vec3::new(2.0, 0.0, 0.0));
        // Шар части в мире — там же, где её треугольники.
        let world: Vec<MeshFrame> = b.world().collect();
        let (c, r) = b.part_sphere(0).unwrap();
        assert!(
            world[0]
                .triangles
                .iter()
                .flatten()
                .all(|v| v.distance(c) <= r + 1e-4)
        );
    }

    #[test]
    fn factory_scene_has_thousand_objects() {
        // Сцена-нагрузка 8.7: больше 1000 предметов, 96 станков с одним общим кирпичом
        // поля, часть движется; в кадре все объекты помещаются в предел шейдера.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/factory.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        assert!(scene.object_count() >= 1000, "{}", scene.object_count());
        assert_eq!(scene.mesh_count(), 96);
        // Конвейер, вентилятор, стеллаж и погрузчик — модели форм (М.0).
        assert_eq!(scene.model_files.len(), 4, "{:?}", scene.model_files);
        assert_eq!(
            scene.bricks.len(),
            1,
            "одна модель одного размера — один кирпич"
        );
        assert!(scene.moving_count() > 300, "{}", scene.moving_count());
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
        let frame = scene.frame(1.0);
        assert_eq!(frame.proxies.len(), 96);
        let total = frame.shapes.len() + frame.proxies.len() + frame.glows.len();
        assert!(
            total > 1000 && total <= reyvec_sdf::shape3d::MAX_OBJECTS,
            "{total}"
        );
    }

    #[test]
    fn factory_machines_have_tops_and_walls_hide_them() {
        // И.9б: над каждым станком — точка его верха; из камеры сцены сверху видно почти
        // все, а из-за стены цеха — ни одного.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/factory.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let tops = scene.model_tops(1.0);
        assert_eq!(tops.len(), 96);
        assert!(tops.iter().all(|m| m.name.starts_with("станок")));
        // По началу имени: только станки первого ряда, остальным ни точек, ни лучей.
        let row: Vec<_> = scene.model_tops_named(1.0, "станок 1-");
        assert!(!row.is_empty() && row.len() < tops.len());
        assert!(row.iter().all(|m| m.name.starts_with("станок 1-")));
        assert!(scene.model_tops_named(1.0, "нет таких").is_empty());
        let first = &tops[0];
        assert_eq!(first.name, "станок 1-1");
        assert!(
            first.top.y > 0.5 && first.top.y < 3.0,
            "верх станка {:?}",
            first.top
        );
        assert!((first.top.x - -22.9).abs() < 1.0, "{:?}", first.top);
        let frame = scene.frame(1.0);
        let sight = frame.sight();
        let lift = Vec3::Y * 0.45;
        let started = std::time::Instant::now();
        let eye = Vec3::new(0.0, 22.0, 30.0);
        let seen = tops
            .iter()
            .filter(|m| sight.mark_seen(m.top + lift, eye))
            .count();
        let took = started.elapsed();
        assert!(seen > 80, "сверху видно {seen} из 96");
        // Глаз у пола далеко за стеной цеха: стена загораживает всё.
        let behind = Vec3::new(0.0, 0.5, 40.0);
        let through = tops
            .iter()
            .filter(|m| sight.mark_seen(m.top + lift, behind))
            .count();
        eprintln!("значки: видно {seen}, из-за стены {through}, 96 лучей за {took:?}");
        assert!(through < 10, "из-за стены видно {through}");
    }

    #[test]
    fn clear_between_skips_far_shapes_with_the_same_answer() {
        // Сетка ящиков и шаров: у них расстояние точное, поэтому отброс по шарам даёт
        // тот же шаг, что полный перебор, и тот же ответ на каждом луче.
        let mut objects = String::new();
        for i in 0..12 {
            for j in 0..12 {
                let (x, z) = (i as f32 * 1.7 - 10.0, j as f32 * 1.3 - 8.0);
                let shape = if (i + j) % 2 == 0 {
                    "Box(size: (0.8, 1.6, 0.5))".to_string()
                } else {
                    "Sphere(radius: 0.45)".to_string()
                };
                objects.push_str(&format!(
                    "(name: \"п{i}_{j}\", material: \"камень\", at: ({x}, 0.8, {z}), shape: {shape}),\n"
                ));
            }
        }
        let scene = SpaceScene::parse(&format!(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "камень", color: (0.5, 0.5, 0.5))], objects: [{objects}])"#
        ))
        .unwrap();
        let frame = scene.frame(0.0);
        let sight = frame.sight();
        // Полный перебор на каждом шаге — как было до отброса.
        let full = |from: Vec3, to: Vec3| {
            let span = to - from;
            let reach = span.length() - CLEAR_END;
            let dir = span / span.length();
            let mut t = 0.0;
            for _ in 0..128 {
                if t >= reach {
                    return true;
                }
                let p = from + dir * t;
                let d = sight
                    .shapes
                    .iter()
                    .map(|(s, _)| s.distance(p))
                    .fold(f32::INFINITY, f32::min);
                if d < 0.002 {
                    return false;
                }
                t += d;
            }
            true
        };
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let (mut hidden, mut seen) = (0, 0);
        for _ in 0..400 {
            let from = Vec3::new(rnd() * 22.0 - 11.0, rnd() * 2.5, rnd() * 18.0 - 9.0);
            let to = Vec3::new(rnd() * 22.0 - 11.0, 0.5 + rnd() * 3.0, rnd() * 18.0 - 9.0);
            let fast = sight.clear_between(from, to);
            assert_eq!(fast, full(from, to), "луч {from} → {to}");
            if fast {
                seen += 1;
            } else {
                hidden += 1;
            }
        }
        assert!(hidden > 50 && seen > 50, "видно {seen}, закрыто {hidden}");
    }

    #[test]
    fn clear_between_sees_around_and_not_through_a_wall() {
        let scene = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "камень", color: (0.5, 0.5, 0.5))], objects: [
                (name: "стена", material: "камень", at: (0.0, 1.0, 0.0), shape: Box(size: (4.0, 2.0, 0.2))),
            ])"#,
        )
        .unwrap();
        let frame = scene.frame(0.0);
        let frame = frame.sight();
        let a = Vec3::new(0.0, 1.0, -3.0);
        assert!(!frame.clear_between(a, Vec3::new(0.0, 1.0, 3.0)));
        assert!(frame.clear_between(a, Vec3::new(0.0, 5.0, -1.0)));
        // Над стеной луч проходит.
        assert!(frame.clear_between(Vec3::new(0.0, 2.5, -3.0), Vec3::new(0.0, 2.5, 3.0)));
    }

    #[test]
    fn forge_scene_reads_shape_models() {
        // М.0б: кузница из моделей форм с конусом, зеркалом и повтором.
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/forge.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        // Шесть моделей и файл глины заготовки (М.9): её кирпич грузит видеокарта.
        assert_eq!(scene.model_files.len(), 7, "{:?}", scene.model_files);
        assert_eq!(scene.bricks.len(), 1);
        assert!(
            scene
                .material_names
                .iter()
                .any(|n| n == "кузница/наковальня/железо")
        );
        for shape in &scene.frame(0.0).shapes {
            reyvec_sdf::shape3d::compile(shape).unwrap();
        }
    }

    #[test]
    fn warehouse_racks_skip_far_parts() {
        // М.1: стеллаж из 59 деталей; границы частей не меняют расстояние и материал,
        // но возле стеллажа считается меньше деталей.
        use reyvec_sdf::shape3d::compile_with;
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/warehouse.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let frame = scene.frame(0.0);
        assert_eq!(frame.shapes.len(), 9);
        let rack = &frame.shapes[1];
        let plain = compile_with(rack, false).unwrap();
        let fast = compile_with(rack, true).unwrap();
        let all = plain.distance_counted(glam::Vec3::ZERO).1;
        assert_eq!(all, 59);
        let (mut sum, mut n) = (0usize, 0usize);
        for x in -30..=30 {
            for y in 0..=24 {
                for z in -8..=8 {
                    let p =
                        glam::Vec3::new(x as f32 * 0.1 - 3.3, y as f32 * 0.1, z as f32 * 0.1 - 1.2);
                    let (a, b) = (plain.distance(p), fast.distance(p));
                    assert!(
                        (a.0 - b.0).abs() <= 1e-5 * a.0.abs().max(1.0),
                        "{p}: {a:?} {b:?}"
                    );
                    assert_eq!(a.1, b.1, "{p}: материал");
                    sum += fast.distance_counted(p).1;
                    n += 1;
                }
            }
        }
        let mean = sum as f32 / n as f32;
        eprintln!("стеллаж: в среднем {mean:.1} деталей из {all}");
        assert!(mean < all as f32 * 0.35, "в среднем {mean} из {all}");
    }

    #[test]
    fn warehouse_rack_splits_into_parts() {
        // Стеллаж делится на 59 деталей-предметов: наименьшее из деталей — то же
        // расстояние и тот же материал, что у целой формы; каждая деталь внутри своих шара
        // и коробки (по ним сетка отсева решает, где деталь не нужна).
        use reyvec_sdf::shape3d::compile_with;
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = include_str!("../../../scenes/3d/warehouse.rspace");
        let scene = SpaceScene::parse_in(text, Some(dir)).unwrap();
        let frame = scene.frame(0.0);
        // Стеллаж 5 повёрнут на 180°.
        for rack in [&frame.shapes[1], &frame.shapes[5]] {
            let whole = compile_with(rack, false).unwrap();
            let parts = compile_parts(rack).unwrap();
            assert_eq!(parts.len(), 59);
            let center = rack.bounds().unwrap().0;
            for x in -30..=30 {
                for y in 0..=24 {
                    for z in -8..=8 {
                        let p = center
                            + glam::Vec3::new(x as f32 * 0.1, y as f32 * 0.1 - 1.2, z as f32 * 0.1);
                        let want = whole.distance(p);
                        let mut best = (f32::MAX, 0);
                        for part in &parts {
                            let d = part.distance(p);
                            if d.0 < best.0 {
                                best = d;
                            }
                            let (c, r) = part.bounds.unwrap();
                            assert!(d.0 >= p.distance(c) - r - 1e-4, "{p}: шар детали");
                            let (lo, hi) = part.bounds_box.unwrap();
                            let outside = (lo - p).max(p - hi).max(glam::Vec3::ZERO).length();
                            assert!(
                                outside == 0.0 || d.0 >= outside - 1e-4,
                                "{p}: коробка детали"
                            );
                        }
                        assert!(
                            (want.0 - best.0).abs() <= 1e-5 * want.0.abs().max(1.0),
                            "{p}: {want:?} {best:?}"
                        );
                        if want.0 < 0.05 {
                            assert_eq!(want.1, best.1, "{p}: материал");
                        }
                    }
                }
            }
        }
        // Пол (одна плоскость) и лёгкие формы не делятся.
        assert_eq!(compile_parts(&frame.shapes[0]).unwrap().len(), 1);
    }

    #[test]
    fn model_errors_say_what_is_wrong() {
        let scene = |meshes: &str| {
            format!(
                r#"(format: "reyvec-space", version: 1,
                    materials: [(name: "м", color: (1.0, 1.0, 1.0))], meshes: [{meshes}])"#
            )
        };
        let e = SpaceScene::parse(&scene(r#"(name: "к", mesh: Block(size: (1.0, 1.0, 1.0)))"#))
            .unwrap_err();
        assert!(e.contains("модель «к»") && e.contains("материал"), "{e}");
        let e = SpaceScene::parse_in(
            &scene(r#"(name: "нет", mesh: Model(file: "нет.glb"))"#),
            Some(Path::new("/нет/папки")),
        )
        .unwrap_err();
        assert!(e.contains("модель «нет»") && e.contains("нет.glb"), "{e}");
    }

    /// Жн.25: модель со скелетом играет анимацию `play` — кадры в разные моменты
    /// разные, без `play` модель стоит; чужое имя анимации — ошибка со списком.
    #[test]
    fn skinned_model_plays_its_clip() {
        let dir = std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli"
        ));
        let scene = |play: &str| {
            SpaceScene::parse_in(
                &format!(
                    r#"(format: "reyvec-space", version: 1,
                    meshes: [(name: "страж", mesh: Model(file: "strazh.glb"), play: "{play}")])"#
                ),
                Some(&dir),
            )
        };
        let walk = scene("Walk").unwrap();
        let tris = |s: &SpaceScene, t: f32| -> Vec<[Vec3; 3]> {
            s.frame(t)
                .meshes
                .iter()
                .flat_map(|m| m.triangles.clone())
                .collect()
        };
        assert_ne!(tris(&walk, 0.0), tris(&walk, 0.25));
        assert_eq!(tris(&walk, 0.25), tris(&walk, 1.25));
        assert!(walk.frame(0.0).still.iter().all(|s| !s));
        let rest = scene("").unwrap();
        assert_eq!(tris(&rest, 0.0), tris(&rest, 0.25));
        let e = scene("Бег").unwrap_err();
        assert!(e.contains("Бег") && e.contains("Idle, Walk, Wave"), "{e}");
    }

    /// Герой-модель без `play` в кадре без логики играет `idle`, а не стоит в Т-позе.
    #[test]
    fn hero_model_stands_in_idle() {
        let dir = std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli"
        ));
        let scene = |idle: &str| {
            SpaceScene::parse_in(
                &format!(
                    r#"(format: "reyvec-space", version: 1,
                    hero: Some((at: (0.0, 0.0, 0.0), model: (mesh: "страж", idle: "{idle}"))),
                    meshes: [(name: "страж", mesh: Model(file: "strazh.glb"))])"#
                ),
                Some(&dir),
            )
            .unwrap()
        };
        let tris = |s: &SpaceScene, t: f32| -> Vec<[Vec3; 3]> {
            s.frame(t)
                .meshes
                .iter()
                .flat_map(|m| m.triangles.clone())
                .collect()
        };
        let rest = scene("");
        let idle = scene("Wave");
        assert_ne!(tris(&rest, 0.25), tris(&idle, 0.25));
        assert_ne!(tris(&idle, 0.0), tris(&idle, 0.25));
    }

    /// Настройки импорта модели (записка `.rset`) читает загрузчик сцены.
    #[test]
    fn model_import_note_is_read_with_the_scene() {
        use reyvec_files::import::{ImportSettings, MeshSettings, Up, note_path, write_settings};
        let dir = std::env::temp_dir().join(format!("reyvec-space-rset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("machine.glb");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scenes/3d/models/machine.glb"
            ),
            &file,
        )
        .unwrap();
        let text = r#"(format: "reyvec-space", version: 1,
            meshes: [(name: "станок", mesh: Model(file: "machine.glb"))])"#;
        let plain = SpaceScene::parse_in(text, Some(&dir)).unwrap();
        let tall = MeshSettings {
            scale: 2.0,
            up: Up::Z,
        };
        assert_eq!(model_settings(&file), Ok(MeshSettings::default()));
        write_settings(&file, &ImportSettings::Mesh(tall)).unwrap();
        assert_eq!(model_settings(&file), Ok(tall));
        let turned = SpaceScene::parse_in(text, Some(&dir)).unwrap();
        assert_eq!(turned.mesh_count(), plain.mesh_count());
        // Записка с ошибкой — ошибка сцены с именем модели и записки.
        std::fs::write(note_path(&file), "(scale: -1.0)").unwrap();
        let e = SpaceScene::parse_in(text, Some(&dir)).unwrap_err();
        assert!(
            e.contains("модель «станок»") && e.contains("machine.glb.rset"),
            "{e}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Спрятанные от глаза формы переходят в заменители вместе со своими флагами
    /// неподвижности; остальное — на месте и по порядку.
    /// Спрятанное скриптом (С.6) уходит из кадра совсем, флаги — вместе с ним.
    #[test]
    fn removed_objects_leave_the_frame() {
        let ball = |r: f32| Shape3::Sphere { radius: r };
        let mut frame = SpaceFrame {
            shapes: vec![ball(1.0), ball(2.0), ball(3.0)],
            lamps: Vec::new(),
            meshes: Vec::new(),
            models: Vec::new(),
            proxies: vec![ball(9.0)],
            proxy_on_gpu: Vec::new(),
            glows: Vec::new(),
            still: vec![true, false, true, false],
            terrain: None,
            flow: None,
        };
        assert!(frame.remove_objects(&[]).iter().all(|g| !g));
        assert_eq!(frame.shapes.len(), 3);
        let gone = frame.remove_objects(&[1, 99]);
        assert_eq!(gone, vec![false, true, false]);
        assert_eq!(frame.shapes, vec![ball(1.0), ball(3.0)]);
        assert_eq!(frame.proxies, vec![ball(9.0)]);
        assert_eq!(frame.still, vec![true, true, false]);
    }

    #[test]
    fn hidden_shapes_become_proxies() {
        let ball = |r: f32| Shape3::Sphere { radius: r };
        let mut frame = SpaceFrame {
            shapes: vec![ball(1.0), ball(2.0), ball(3.0)],
            lamps: Vec::new(),
            meshes: Vec::new(),
            models: Vec::new(),
            proxies: vec![ball(9.0)],
            proxy_on_gpu: Vec::new(),
            glows: Vec::new(),
            still: vec![true, false, true, false],
            terrain: None,
            flow: None,
        };
        frame.hide_from_eye(&[false, true, true]);
        assert_eq!(frame.shapes, vec![ball(1.0)]);
        assert_eq!(frame.proxies, vec![ball(2.0), ball(3.0), ball(9.0)]);
        assert_eq!(frame.still, vec![true, false, true, false]);
    }

    #[test]
    fn terrain_edit_reaches_the_rays_and_a_new_frame() {
        let text = include_str!("../../../scenes/3d/hills.rspace");
        let mut scene = SpaceScene::parse(text).unwrap();
        let before = scene.frame(0.0).terrain.expect("земля");
        let y = scene.terrain().unwrap().height(-30.0, 10.0);
        let crater = reyvec_terrain::TerrainEdit::Crater {
            at: [-30.0, 10.0],
            radius: 3.0,
            depth: 1.5,
        };
        assert!(scene.edit_terrain(&crater));
        let after = scene.frame(0.0).terrain.expect("земля");
        assert!(
            !std::sync::Arc::ptr_eq(&before, &after),
            "кадр видит новую землю"
        );
        assert_eq!(before.height(-30.0, 10.0), y, "старый кадр не тронут");
        assert!((after.height(-30.0, 10.0) - (y - 1.5)).abs() < 1e-4);
        assert_eq!(
            scene.terrain().unwrap().height(-30.0, 10.0),
            after.height(-30.0, 10.0)
        );
        // Сцена без земли правку не берёт.
        let mut empty = SpaceScene::parse(EXAMPLE).unwrap();
        assert!(!empty.edit_terrain(&crater));
    }

    /// Ур.11: вид растительности даёт столько предметов, сколько у него мест, — после
    /// предметов файла, с поворотом и размером каждой копии.
    /// Ур.13: часть уровня из другого файла встаёт со сдвигом и поворотом, её материалы
    /// дописываются, часть в самой себе — ошибка, а не зависание.
    #[test]
    fn parts_bring_objects_from_other_files() {
        let dir = std::env::temp_dir().join(format!("reyvec-parts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("куски")).unwrap();
        std::fs::write(
            dir.join("куски/дом.rspace"),
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "кирпич", color: (0.6, 0.3, 0.2))],
                lamps: [(at: (0.0, 3.0, 0.0), color: (1.0, 0.9, 0.8), power: 2.0, range: 6.0)],
                objects: [(name: "стена", material: "кирпич", at: (2.0, 1.0, 0.0), shape: Box(size: (0.2, 2.0, 4.0)))])"#,
        )
        .unwrap();
        let level = r#"(format: "reyvec-space", version: 1,
            materials: [(name: "пол", color: (0.3, 0.3, 0.3))],
            parts: [(file: "куски/дом.rspace", at: (10.0, 0.0, 0.0), turn: 90.0),
                    (file: "куски/дом.rspace", at: (-10.0, 0.0, 0.0))],
            objects: [(name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))])"#;
        let s = SpaceScene::parse_in(level, Some(&dir)).unwrap();
        let walls: Vec<_> = s.objects().iter().filter(|o| o.name == "стена").collect();
        assert_eq!(walls.len(), 2, "дом вставлен дважды");
        // Повёрнутый на 90°: x = 2 уходит в z = −2.
        let a = Vec3::from(walls[0].at);
        assert!(a.distance(Vec3::new(10.0, 1.0, -2.0)) < 1e-4, "{a}");
        assert!((walls[0].turn[1] - 90.0).abs() < 1e-4);
        assert!(Vec3::from(walls[1].at).distance(Vec3::new(-8.0, 1.0, 0.0)) < 1e-4);
        assert_eq!(s.objects()[0].name, "пол", "предметы файла — первые");
        // Сам в себя — ошибка.
        std::fs::write(
            dir.join("петля.rspace"),
            r#"(format: "reyvec-space", version: 1, parts: [(file: "петля.rspace")], objects: [])"#,
        )
        .unwrap();
        let looped =
            r#"(format: "reyvec-space", version: 1, parts: [(file: "петля.rspace")], objects: [])"#;
        let e = SpaceScene::parse_in(looped, Some(&dir)).unwrap_err();
        assert!(e.contains("сама в себя"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ур.12: забор вдоль кривой — столбы через 2 м, жердь полосой; по земле — на её
    /// высоте. Кривая проходит через свои точки.
    #[test]
    fn spline_fence_follows_the_curve_and_the_ground() {
        let text = r#"(format: "reyvec-space", version: 1,
            materials: [(name: "дерево", color: (0.5, 0.35, 0.2)), (name: "трава", color: (0.3, 0.5, 0.2))],
            terrain: (land: (chunks: (2, 2), shape: Flat(height: 1.5)), layers: [(material: "трава")]),
            splines: [(name: "забор", material: "дерево", ground: true,
                points: [(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.0, 0.0, 10.0)],
                along: [Row(shape: Box(size: (0.2, 1.2, 0.2)), step: 2.0, lift: 0.6),
                        Strip(width: 0.08, height: 0.12, step: 1.0, lift: 1.0)])],
            objects: [])"#;
        let s = SpaceScene::parse(text).unwrap();
        let objs = s.objects();
        let posts: Vec<_> = objs
            .iter()
            .filter(|o| matches!(o.shape, Shape3::Box { size, .. } if size[1] > 1.0))
            .collect();
        let rails: Vec<_> = objs
            .iter()
            .filter(|o| matches!(o.shape, Shape3::Box { size, .. } if size[1] < 0.2))
            .collect();
        // Кривая длиннее ломаной в 20 м чуть-чуть: столбов 11–12.
        assert!((11..=13).contains(&posts.len()), "столбов {}", posts.len());
        assert_eq!(posts[0].name, "забор 1");
        assert!(rails.len() >= 19, "жердей {}", rails.len());
        for p in &posts {
            assert!(
                (p.at[1] - 2.1).abs() < 1e-4,
                "столб на земле 1,5 + 0,6: {:?}",
                p.at
            );
        }
        // Первый столб — в первой точке, повёрнут вдоль +X (рыскание 90°).
        assert!(Vec3::from(posts[0].at).distance(Vec3::new(0.0, 2.1, 0.0)) < 1e-3);
        assert!(
            (posts[0].turn[1] - 90.0).abs() < 10.0,
            "{:?}",
            posts[0].turn
        );
        // Средняя точка — на кривой, последняя — в конце.
        let entry = SplineEntry {
            name: "к".into(),
            material: String::new(),
            points: vec![[0.0; 3], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]],
            closed: false,
            ground: false,
            along: Vec::new(),
        };
        let samples = entry.samples(0.5);
        assert!(
            samples
                .iter()
                .any(|(p, _)| p.distance(Vec3::new(10.0, 0.0, 0.0)) < 0.3)
        );
        assert!(
            samples
                .last()
                .unwrap()
                .0
                .distance(Vec3::new(10.0, 0.0, 10.0))
                < 1e-3
        );
        // Жердь повёрнута вдоль своего куска: её длинная ось Z смотрит от точки к точке.
        let r = rails[0];
        let dir = reyvec_sdf::shape3d::rotation(r.turn) * Vec3::Z;
        let next = Vec3::from(rails[1].at) - Vec3::from(r.at);
        assert!(dir.dot(next.normalize()) > 0.95, "{dir} {next}");
    }

    #[test]
    fn foliage_items_become_objects_after_the_file_objects() {
        let text = EXAMPLE.replacen(
            "\n    objects:",
            "\n    foliage: [(name: \"ель\", material: \"пол\", \
             shape: Cone(height: 3.0, bottom: 1.0), \
             items: [(1.0, 0.0, 2.0, 45.0, 1.5), (4.0, 0.0, 4.0, 0.0, 1.0)])],\n    objects:",
            1,
        );
        let plain = SpaceScene::parse(EXAMPLE).unwrap();
        let scene = SpaceScene::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let n = plain.object_count();
        assert_eq!(scene.object_count(), n + 2);
        let frame = scene.frame(0.0);
        assert_eq!(frame.shapes.len(), plain.frame(0.0).shapes.len() + 2);
        assert_eq!(scene.objects[n].name, "ель 1");
        assert_eq!(scene.objects[n].turn, [0.0, 45.0, 0.0]);
        assert!(matches!(scene.objects[n].shape, Shape3::Move { scale, .. } if scale == 1.5));
    }

    /// Ур.10: мазки лепки из файла лепят землю при чтении — так же, как те же правки по
    /// одной у готовой сцены (редактор показывает мазок сразу, файл даёт то же).
    #[test]
    fn sculpt_strokes_shape_the_terrain_like_live_edits() {
        let text = include_str!("../../../scenes/3d/hills.rspace");
        let stroke = "sculpt: [(brush: Raise, radius: 4.0, strength: 2.0, \
                      points: [(-30.0, 10.0), (-29.0, 10.5)]), \
                      (brush: Flatten, radius: 3.0, strength: 1.0, height: 12.0, \
                      points: [(40.0, -40.0)])],\n        paint: [";
        let sculpted = text.replacen("\n        paint: [", &format!("\n        {stroke}"), 1);
        let from_file = SpaceScene::parse(&sculpted).unwrap();
        let mut live = SpaceScene::parse(text).unwrap();
        let entry: TerrainSculptEntry = ron::from_str(
            "(brush: Raise, radius: 4.0, strength: 2.0, points: [(-30.0, 10.0), (-29.0, 10.5)])",
        )
        .unwrap();
        let flat: TerrainSculptEntry = ron::from_str(
            "(brush: Flatten, radius: 3.0, strength: 1.0, height: 12.0, points: [(40.0, -40.0)])",
        )
        .unwrap();
        let y0 = live.terrain().unwrap().height(-30.0, 10.0);
        for e in entry.edits().chain(flat.edits()) {
            live.edit_terrain(&e);
        }
        let (a, b) = (from_file.terrain().unwrap(), live.terrain().unwrap());
        for (x, z) in [(-30.0, 10.0), (-29.5, 10.2), (40.0, -40.0), (0.0, 0.0)] {
            assert!((a.height(x, z) - b.height(x, z)).abs() < 1e-4, "({x}, {z})");
        }
        assert!(a.height(-30.0, 10.0) > y0 + 1.5, "холм поднялся");
        let flat = a.height(40.0, -40.0);
        assert!((flat - 12.0).abs() < 1e-3, "выровнено до 12 м: {flat}");
    }

    /// 10.23: «Долина» размыта дождём при сборке: склоны изрезаны, низины засыпаны
    /// песком, без строки `erosion` — та же земля без размыва.
    #[test]
    fn valley_is_eroded_on_load() {
        let text = include_str!("../../../scenes/3d/valley.rspace");
        let plain: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("erosion:"))
            .collect::<Vec<_>>()
            .join("\n");
        let eroded = SpaceScene::parse(text).unwrap();
        let raw = SpaceScene::parse(&plain).unwrap();
        let (a, b) = (eroded.terrain().unwrap(), raw.terrain().unwrap());
        let [w, h] = a.points();
        let (mut lower, mut higher, mut sand) = (0, 0, 0);
        let sand_layer = 0;
        for j in (0..h).step_by(4) {
            for i in (0..w).step_by(4) {
                let d = a.point(i as isize, j as isize) - b.point(i as isize, j as isize);
                lower += usize::from(d < -0.05);
                higher += usize::from(d > 0.05);
                sand += usize::from(a.mask(i, j) == sand_layer as u8 + 1);
            }
        }
        let n = (w / 4) * (h / 4);
        assert!(
            lower > n / 10 && higher > n / 10,
            "ниже {lower}, выше {higher} из {n}"
        );
        assert!(sand > n / 50, "песка {sand} из {n}");
        // Песок — материал земли там, где намыло.
        let bad = text.replace("sand: \"песок\"", "sand: \"глина\"");
        let err = SpaceScene::parse(&bad).unwrap_err();
        assert!(err.contains("глина"), "{err}");
    }

    /// Фб.8: земля по рецепту «местность» берёт высоты у генератора; рецепт — в списке
    /// файлов сцены (его правка перечитывает сцену); чужой генератор — понятная ошибка.
    #[test]
    fn land_recipe_fills_the_terrain() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("mestnost.rspace")).unwrap();
        let scene = SpaceScene::parse_in(&text, Some(&dir)).unwrap();
        let map = scene.terrain().expect("земля");
        // Остров: посередине суша над водой, у края карты — дно под водой.
        assert!(map.height(0.0, 0.0) > 3.0, "{}", map.height(0.0, 0.0));
        assert!(map.height(-120.0, -120.0) < 0.0);
        assert!(
            scene
                .model_files
                .iter()
                .any(|p| p.ends_with("местность/остров.rrecipe")),
            "{:?}",
            scene.model_files
        );
        let wrong = text.replace("местность/остров", "фабрика/дуб");
        let e = SpaceScene::parse_in(&wrong, Some(&dir)).unwrap_err();
        assert!(e.contains("генератор «дерево»"), "{e}");
    }

    #[test]
    fn hills_scene_has_terrain_by_layers_and_objects_on_it() {
        let text = include_str!("../../../scenes/3d/hills.rspace");
        let scene = SpaceScene::parse(text).unwrap();
        let map = scene.terrain().expect("земля");
        assert_eq!(map.size(), [256.0, 256.0]);
        let frame = scene.frame(0.0);
        // Земля идёт в кадр разделом для лучей (10.14), а не треугольниками.
        assert!(frame.meshes.is_empty());
        let rays = frame.terrain.as_deref().expect("земля в кадре");
        assert_eq!(rays.stride, 1);
        assert!(rays.words.len() < TERRAIN_WORDS);
        // Материалы на виде сверху: все пять слоёв где-то видны.
        let names = &scene.material_names;
        let mut used = std::collections::BTreeSet::new();
        for j in 0..64 {
            for i in 0..64 {
                let (x, z) = (-126.0 + i as f32 * 4.0, -126.0 + j as f32 * 4.0);
                let hit = rays
                    .hit([x, 100.0, z], [0.0, -1.0, 0.0], 200.0)
                    .expect("сверху земля");
                used.insert(names[hit.material as usize].as_str());
            }
        }
        for want in ["трава", "камень", "снег", "песок", "дорога"] {
            assert!(used.contains(want), "нет «{want}»: {used:?}");
        }
        // Вода (10.19): низины залиты (сверху вода), вершины сухие, за краем карты — море.
        let mut wet = 0;
        for j in 0..64 {
            for i in 0..64 {
                let (x, z) = (-126.0 + i as f32 * 4.0, -126.0 + j as f32 * 4.0);
                let hit = rays
                    .hit_with_sea([x, 100.0, z], [0.0, -1.0, 0.0], 200.0, 0.0)
                    .unwrap();
                wet += usize::from(names[hit.material as usize] == "вода");
            }
        }
        eprintln!("вода в {wet} точках из 4096");
        assert!(wet > 40 && wet < 2000, "воды {wet} из 4096");
        let sea = rays
            .hit_with_sea([200.0, 30.0, 0.0], [0.99, -0.14, 0.0], 3000.0, 0.0)
            .unwrap();
        assert_eq!(names[sea.material as usize], "вода");
        // Башня стоит на вершине, валуны — на склонах.
        let file: SpaceFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .unwrap();
        for o in &file.objects {
            let half = match &o.shape {
                Shape3::Box { size, .. } if o.name == "башня" => size[1] * 0.5,
                Shape3::Sphere { radius } => *radius,
                _ => continue,
            };
            let ground = map.height(o.at[0], o.at[2]);
            let bottom = o.at[1] - half;
            // Низ не висит над землёй, середина не ушла под неё (валун врос, башня — на
            // 20 см в склон).
            assert!(
                bottom <= ground + 0.1 && ground < o.at[1],
                "«{}» низ {bottom}, земля {ground}",
                o.name
            );
        }
        // Дорога кистью: на ней материал дороги, хотя по правилам там трава или камень.
        assert_eq!(map.layer(-45.0, -35.0), 4);
    }
}

/// Кс.6: сцена «карта цветами» читается, картинка даёт склады и пожар.
#[test]
fn zone_map_scene_fills_from_the_picture() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/brush-map.rspace");
    let text = std::fs::read_to_string(&path).unwrap();
    let scene = SpaceScene::parse_in(&text, path.parent()).unwrap();
    let names: Vec<&str> = scene.objects().iter().map(|o| o.name.as_str()).collect();
    assert!(
        names.iter().filter(|n| n.starts_with("склад ")).count() > 10,
        "{names:?}"
    );
    assert!(names.iter().any(|n| n.starts_with("пожар ")), "{names:?}");
}
