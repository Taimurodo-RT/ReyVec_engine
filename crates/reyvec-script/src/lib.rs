//! Скрипты поведения на Luau (6.9): враги и предметы.
//!
//! Скрипт — файл `.luau` с функцией `update(me, hero, dt)`. Её зовут на каждом шаге
//! логики (60 раз в секунду) для каждого предмета с этим скриптом. `me` — таблица
//! предмета: в ней движок пишет, где предмет и что с ним (`x`, `y`, `vx`, `vy`,
//! `on_ground`, `wall`, `hp`, `alive`, `touching`, `time`), а скрипт пишет, что делать
//! (`move` от -1 до 1, `jump`, `hidden`, `collected`). Свои поля скрипт тоже может
//! хранить в `me`: таблица у каждого предмета своя и живёт, пока живёт мир. `hero` —
//! только для чтения: где герой и бьёт ли он.
//!
//! Правка на лету: [`Scripts::reload_changed`] смотрит время изменения файлов и
//! перечитывает изменённые. Состояние предметов (`me`) при этом остаётся. Ошибка в
//! скрипте не роняет игру: старая версия скрипта продолжает работать (или предмет
//! стоит, если старой нет), а текст ошибки со строкой виден на панели.
//!
//! Защита: скрипты в песочнице Luau (нет доступа к файлам и системе, общие таблицы
//! только для чтения), у каждого файла свои глобальные имена, на вызов — не больше
//! [`CALL_BUDGET_TICKS`] проверок Luau и не дольше [`CALL_BACKSTOP_MS`] по часам
//! (вечный цикл обрывается), на всё — не больше [`MEMORY_LIMIT`] байт.
//!
//! Повтор (Дт.3): `math.random` идёт от постоянного семени [`RANDOM_SEED`], таблица `os`
//! пустая (нет часов). Предел по часам срабатывает только у зависшего скрипта (секунда на
//! вызов); обычный предел — счёт проверок, он одинаков на любом ПК.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime};

use mlua::{Function, Lua, RegistryKey, Table, VmState};
/// Значение для скриптов и из них: да/нет, целое, дробное, строка.
pub use reyvec_story::Value;

pub mod catalog;
pub use catalog::{Field, Func};
mod data;
pub mod graph;
pub mod graph_more;
mod params;
pub mod progress;
pub use params::{Declared, ParamDecl, ParamKind, ParamProblem, resolve as resolve_params};
pub use progress::{Layer, Progress, SharedProgress, lock as lock_progress};
mod scene;
mod screen;
pub use scene::{
    InputView, LightFn, Mark, Ray3Fn, Ray3Hit, RayFn, RayHit, SCENE_FUNCS, STAIN_KINDS,
    SceneCommand, SceneView, SharedView, ViewItem,
};
pub use screen::{
    MAX_LIST, SCREEN_HANDLERS, ScreenCall, ScreenData, ScreenWrite, SharedScreen,
    lock as lock_screen,
};
mod story;
mod trace;
pub use story::{
    Answer, Heard, KEEP, LiveTalk, NPC_FUNCS, QUEST_FUNCS, STORY_FUNCS, Screen, SharedStory,
    StoryHost, lock as lock_story, talk_waits, talking,
};
pub use trace::NodeHit;

/// Сколько раз один вызов скрипта может пройти проверку Luau (она стоит на каждом обороте
/// цикла и вызове функции), прежде чем его оборвут. Счёт, а не часы: раньше предел был
/// 5 мс по часам, и вызов, который система на миг остановила (загруженный процессор,
/// рывок), обрывался, а скрипт выключался до правки файла — монетки замирали, и один и
/// тот же шаг логики давал разное. Миллион проверок — десятки миллисекунд счёта: обычный
/// скрипт тратит сотни, вечный цикл обрывается быстро и одинаково на любом компьютере.
pub const CALL_BUDGET_TICKS: u64 = 1_000_000;
/// Запасной предел вызова по часам. Проверка Luau не стоит внутри встроенных функций
/// (`string.rep`, `table.concat`…): цикл из таких вызовов тратит проверку на оборот, а
/// оборот — миллисекунды, и по счёту его не оборвать за разумное время. Секунда — далеко
/// за любой остановкой потока системой, поэтому обычные вызовы по часам не обрываются.
pub const CALL_BACKSTOP_MS: u64 = 1000;

/// Семя `math.random` у скриптов (Дт.3): один и тот же ряд чисел при каждом запуске.
pub const RANDOM_SEED: i32 = 24_301;
/// Память всех скриптов вместе.
pub const MEMORY_LIMIT: usize = 64 << 20;

/// Поля `me` (прежнее имя; описаны в каталоге, [`catalog::ME`]).
pub const ME_FIELDS: &[Field] = catalog::ME;

/// Поля `hero` (прежнее имя; [`catalog::HERO`]).
pub const HERO_FIELDS: &[Field] = catalog::HERO;

/// Значение свойства предмета для скрипта (9.8).
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    Flag(bool),
    Number(f64),
    Text(String),
}

/// Номер загруженного скрипта.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScriptId(usize);

/// Что движок сообщает скрипту о предмете.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActorIn {
    pub x: f64,
    pub y: f64,
    /// Третья ось (10.4): в 3D-сцене; в 2D — 0.
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub on_ground: bool,
    /// Стена сбоку: -1 слева, 1 справа, 0 нет.
    pub wall: f64,
    /// Обрыв у ног (Дм.2): -1 слева, 1 справа, 0 нет. Обрыв с обеих сторон — в ту
    /// сторону, куда предмет идёт. В воздухе 0.
    pub edge: f64,
    /// Путь к `go_x`, `go_y` (Дм.2): пришёл; пути нет.
    pub arrived: bool,
    pub no_path: bool,
    /// Куда смотрит (Дм.3): -1 влево, 1 вправо. Скрипт может записать, чтобы повернуться.
    pub face: f64,
    pub hp: u32,
    pub alive: bool,
    /// Касается героя.
    pub touching: bool,
    /// Время сцены, секунды.
    pub time: f64,
}

/// Где герой (для скрипта).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeroIn {
    pub x: f64,
    pub y: f64,
    /// Третья ось (10.4): в 3D-сцене; в 2D — 0.
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub striking: bool,
}

/// Что скрипт решил.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActorOut {
    /// Бег: от -1 (влево) до 1 (вправо), доля наибольшей скорости.
    pub move_x: f64,
    pub jump: bool,
    pub hidden: bool,
    /// Подобран (предмет): движок один раз даёт событие «подобрал».
    pub collected: bool,
    /// Куда идти по платформам (Дм.2, `me.go_x`, `me.go_y`): движок сам бежит и прыгает.
    pub go: Option<[f64; 2]>,
    /// Летун вверх-вниз (Дм.3, `me.move_y`): от -1 до 1, доля скорости.
    pub move_y: f64,
    /// Повернуться (Дм.3): записанное `me.face`, если отличается от данного.
    pub face: Option<f64>,
    /// Ранить героя на столько на этом шаге (Дм.3, `me.hurt_hero`), 0 — нет.
    pub hurt_hero: u32,
    /// Место после вызова (скрипт предмета может его поменять).
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
}

/// Предмет со скриптом: его таблица `me`.
pub struct Actor {
    script: ScriptId,
    me: RegistryKey,
    /// Номер предмета у скриптов (для уснувших в `wait` и имени в сигналах).
    key: u64,
}

/// Что случилось с предметом (9.10): скрипт узнаёт об этом в своей функции, если она
/// есть — `on_touch(me, hero)`, `on_enter(me, hero)`, `on_leave(me, hero)`,
/// `on_signal(me, имя, от кого)`.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptEvent {
    /// Герой начал касаться предмета.
    Touch,
    /// Герой вошёл в зону предмета.
    Enter,
    /// Герой вышел из зоны.
    Leave,
    /// Сигнал: провод с `do: Signal` (имя — сигнал провода, `Pressed`…) или
    /// `scene.signal` другого скрипта.
    Signal { name: String, from: String },
}

impl ScriptEvent {
    /// Имя функции-обработчика.
    pub fn handler(&self) -> &'static str {
        match self {
            Self::Touch => "on_touch",
            Self::Enter => "on_enter",
            Self::Leave => "on_leave",
            Self::Signal { .. } => "on_signal",
        }
    }
}

/// Обработчики событий (прежнее имя; [`catalog::HANDLERS`]).
pub const HANDLERS: &[Func] = catalog::HANDLERS;

/// Скрипт, уснувший в `wait()`: чей, когда проснуться, его поток Luau и от `update` ли
/// он (пока спит `update`, новый не начинается).
struct Sleeper {
    actor: u64,
    wake: f64,
    thread: RegistryKey,
    update: bool,
    file: usize,
}

/// Сколько уснувших скриптов может ждать сразу (защита от обработчика, который
/// засыпает на каждом шаге и копится).
pub const MAX_SLEEPERS: usize = 4096;

impl Actor {
    pub fn script(&self) -> ScriptId {
        self.script
    }
}

struct ScriptFile {
    path: PathBuf,
    /// Имя для сообщений: имя файла.
    name: String,
    modified: Option<SystemTime>,
    update: Option<Function>,
    /// Глобальные имена файла: здесь карточка «Скрипт» сюжета ищет свою функцию.
    env: Option<Table>,
    error: Option<String>,
    /// Набор функций без `update` (например, действия кнопок интерфейса, И.3б).
    module: bool,
    /// Что файл объявил в `params { }` и `emits { }` (ЛА.2).
    declared: Declared,
    /// Файл узлов `.rlogic` (ЛВ.1): из какого узла вышла каждая строка Luau, чтобы
    /// ошибка Luau показала узел, а не строку текста, которого автор не видел.
    nodes: Option<Arc<NodeMap>>,
    /// Скрипт экрана (ЛЭ.2): своё `ui` с `ui.on_*` и таблица `screen`.
    screen: bool,
    /// Обработчики `ui.on_*` скрипта экрана: вид → имя → функция.
    handlers: Option<Table>,
}

/// Карта строк Luau, собранного из узлов: строка (с 1) → узел и его название.
#[derive(Debug, Default)]
struct NodeMap {
    lines: Vec<Option<u32>>,
    titles: std::collections::BTreeMap<u32, String>,
}

impl NodeMap {
    fn of(g: &graph::Graph) -> Self {
        Self {
            lines: Vec::new(),
            titles: g
                .nodes
                .iter()
                .filter_map(|n| Some((n.id, graph::spec(&n.kind)?.title)))
                .collect(),
        }
    }

    /// «узел 7 «Если»».
    fn node(&self, id: u32) -> String {
        match self.titles.get(&id) {
            Some(t) => format!("узел {id} «{t}»"),
            None => format!("узел {id}"),
        }
    }

    /// Ошибка Luau `имя:строка: текст` → `имя, узел N «…»: текст`.
    fn locate(&self, name: &str, text: String) -> String {
        let Some(rest) = text.strip_prefix(name).and_then(|r| r.strip_prefix(':')) else {
            return text;
        };
        let Some((line, tail)) = rest.split_once(':') else {
            return text;
        };
        let node = line
            .parse::<usize>()
            .ok()
            .and_then(|l| self.lines.get(l.checked_sub(1)?).copied().flatten());
        match node {
            Some(id) => format!("{name}, {}:{tail}", self.node(id)),
            None => text,
        }
    }
}

/// Расширение файла узлов (ЛВ.1): его скрипт — Luau, собранный из графа.
pub const NODES_EXT: &str = "rlogic";

fn is_nodes(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(NODES_EXT))
}

/// Куда команды из Luau (`ui.close()`) складываются для игры: имя и значения.
pub type CommandSink = Arc<std::sync::Mutex<Vec<(String, Vec<Value>)>>>;

/// Все скрипты мира.
/// Сколько закончивших потоков держать про запас.
const SPARE_THREADS: usize = 16;

pub struct Scripts {
    lua: Lua,
    files: Vec<ScriptFile>,
    /// Сколько проверок Luau осталось текущему вызову (0 — вызова нет, не обрывать).
    remaining: Arc<AtomicU64>,
    /// Запасной предел текущего вызова: наносекунды от `epoch`.
    deadline: Arc<AtomicU64>,
    epoch: Instant,
    /// Сколько раз перечитаны файлы (для панели и тестов).
    pub reloads: u32,
    /// Сюжет игры для `story.*` и `quest.*` (Сю.5).
    story: Option<SharedStory>,
    /// Виды блоков персонажей из данных (Бл.1), если данные есть.
    block_kinds: Option<std::collections::BTreeMap<String, Vec<reyvec_data::Column>>>,
    /// Сцена для `scene.*` (9.10).
    view: SharedView,
    sleepers: Vec<Sleeper>,
    next_actor: u64,
    names: std::collections::HashMap<u64, String>,
    /// Закончившие потоки для повторного вызова `update` (9.20): новый поток на каждый
    /// вызов стоил заметную долю шага.
    spare: Vec<mlua::Thread>,
    /// Таблица `hero` для `update`, одна на шаг (9.20), с теми данными, из которых собрана.
    hero_cache: Option<(HeroIn, Table)>,
    /// Ключи полей `me` и `hero` строками Luau, созданными один раз (9.20).
    keys: Option<Keys>,
    /// Идёт проход одного предмета (ЛА.2): все его поведения тратят один запас
    /// времени, вызовы не заводят его заново.
    object: bool,
    /// Значения уровня не того вида (ЛА.2): «предмет, файл: параметр…». Видны в
    /// [`Self::errors`] рядом с ошибками файлов.
    level_errors: Vec<String>,
    /// Данные скрипта экрана (ЛЭ.2): записи `screen.*` хозяину и данные игры для `ui.get`.
    screen: SharedScreen,
    /// Что скрипт экрана записал в `screen` (для чтения); общая для правок файла.
    screen_shadow: Option<Table>,
    /// След узлов включён (Ил.3): файлы `.rlogic` собраны с вызовами `__h`.
    trace: bool,
    /// Срабатывания узлов, пока их не забрал редактор (Ил.3).
    hits: trace::Hits,
    /// Память игры (Жн.1): `progress`, `run`, `profile`.
    progress: SharedProgress,
}

/// Имена полей, которые движок пишет и читает каждый шаг у каждого предмета. Строка
/// Luau из `&str` каждый раз ищется в таблице строк; готовая — нет.
struct Keys {
    x: mlua::LuaString,
    y: mlua::LuaString,
    z: mlua::LuaString,
    vx: mlua::LuaString,
    vy: mlua::LuaString,
    vz: mlua::LuaString,
    on_ground: mlua::LuaString,
    wall: mlua::LuaString,
    edge: mlua::LuaString,
    arrived: mlua::LuaString,
    no_path: mlua::LuaString,
    go_x: mlua::LuaString,
    go_y: mlua::LuaString,
    face: mlua::LuaString,
    move_y: mlua::LuaString,
    hurt_hero: mlua::LuaString,
    hp: mlua::LuaString,
    alive: mlua::LuaString,
    touching: mlua::LuaString,
    time: mlua::LuaString,
    jump: mlua::LuaString,
    moving: mlua::LuaString,
    hidden: mlua::LuaString,
    collected: mlua::LuaString,
}

impl Keys {
    fn new(lua: &Lua) -> mlua::Result<Self> {
        let k = |name: &str| lua.create_string(name);
        Ok(Self {
            x: k("x")?,
            y: k("y")?,
            z: k("z")?,
            vx: k("vx")?,
            vy: k("vy")?,
            vz: k("vz")?,
            on_ground: k("on_ground")?,
            wall: k("wall")?,
            edge: k("edge")?,
            arrived: k("arrived")?,
            no_path: k("no_path")?,
            go_x: k("go_x")?,
            go_y: k("go_y")?,
            face: k("face")?,
            move_y: k("move_y")?,
            hurt_hero: k("hurt_hero")?,
            hp: k("hp")?,
            alive: k("alive")?,
            touching: k("touching")?,
            time: k("time")?,
            jump: k("jump")?,
            moving: k("move")?,
            hidden: k("hidden")?,
            collected: k("collected")?,
        })
    }
}

impl Default for Scripts {
    fn default() -> Self {
        Self::new()
    }
}

impl Scripts {
    pub fn new() -> Self {
        let lua = Lua::new();
        // Повтор мира (Дт.3): Luau сам засевает `math.random` временем и адресом в памяти,
        // а `os.time`/`os.clock`/`os.date` смотрят на часы. Тогда одинаковые нажатия
        // давали бы разный мир. Случайность — от постоянного семени, часов у скриптов нет
        // (время сцены — `me.time`).
        if let Err(e) = lua
            .load(format!(
                "math.randomseed({RANDOM_SEED}) os = table.freeze({{}})"
            ))
            .set_name("=повтор")
            .exec()
        {
            tracing::warn!("семя случайности скриптов: {e}");
        }
        if let Err(e) = lua.sandbox(true) {
            tracing::warn!("песочница Luau: {e}");
        }
        let _ = lua.set_memory_limit(MEMORY_LIMIT);
        let remaining = Arc::new(AtomicU64::new(0));
        let deadline = Arc::new(AtomicU64::new(0));
        let epoch = Instant::now();
        let (r, d) = (Arc::clone(&remaining), Arc::clone(&deadline));
        lua.set_interrupt(move |_| {
            let left = r.load(Ordering::Relaxed);
            if left == 0 {
                return Ok(VmState::Continue);
            }
            // Часы — раз в 256 проверок: спрашивать время на каждой стоило заметно (9.20).
            if left == 1
                || (left % 256 == 0
                    && epoch.elapsed().as_nanos() as u64 > d.load(Ordering::Relaxed))
            {
                return Err(mlua::Error::runtime(
                    "скрипт думает слишком долго (вечный цикл?): вызов оборван",
                ));
            }
            r.store(left - 1, Ordering::Relaxed);
            Ok(VmState::Continue)
        });
        // seconds(…), number(…), flag(…)… для `params { }` (ЛА.2).
        if let Err(e) = params::install_kinds(&lua) {
            tracing::warn!("params для скриптов: {e}");
        }
        let view = SharedView::default();
        if let Err(e) = scene::install(&lua, &view) {
            tracing::warn!("scene для скриптов: {e}");
        }
        // wait(секунды): поток скрипта засыпает, движок будит его по времени сцены.
        let wait = lua
            .load(
                "return function(s) \
                 if type(s) ~= 'number' or s ~= s then error('wait: нужно число секунд', 2) end \
                 return coroutine.yield(s) end",
            )
            .set_name("=wait")
            .eval::<Function>()
            .and_then(|f| lua.globals().raw_set("wait", f));
        if let Err(e) = wait {
            tracing::warn!("wait для скриптов: {e}");
        }
        // ease("out_back", t): общая плавность движка (reyvec-ease), те же имена, что в .rui.
        let ease = lua
            .create_function(|_, (name, t): (String, f64)| {
                let Some(e) = reyvec_ease::Ease::parse(&name) else {
                    return Err(mlua::Error::runtime(format!(
                        "ease: незнакомая плавность «{name}». Известны: {}",
                        reyvec_ease::names().join(", ")
                    )));
                };
                Ok(if t.is_nan() { 0.0 } else { e.at_f64(t) })
            })
            .and_then(|f| lua.globals().raw_set("ease", f));
        if let Err(e) = ease {
            tracing::warn!("ease для скриптов: {e}");
        }
        let keys = Keys::new(&lua)
            .map_err(|e| tracing::warn!("ключи полей скриптов: {e}"))
            .ok();
        let hits = trace::Hits::default();
        if let Err(e) = trace::install(&lua, &hits) {
            tracing::warn!("след узлов: {e}");
        }
        let progress = SharedProgress::default();
        if let Err(e) = progress::install(&lua, &progress) {
            tracing::warn!("память игры для скриптов: {e}");
        }
        Self {
            lua,
            files: Vec::new(),
            remaining,
            deadline,
            epoch,
            reloads: 0,
            story: None,
            block_kinds: None,
            view,
            sleepers: Vec::new(),
            next_actor: 1,
            names: std::collections::HashMap::new(),
            spare: Vec::new(),
            hero_cache: None,
            keys,
            object: false,
            level_errors: Vec::new(),
            screen: SharedScreen::default(),
            screen_shadow: None,
            trace: false,
            hits,
            progress,
        }
    }

    /// Память игры (Жн.1): общая копия, её ведут скрипты и игра (сохранение, профиль).
    pub fn progress(&self) -> &SharedProgress {
        &self.progress
    }

    /// Даёт скриптам уже идущую память игры `host`: новый уровень помнит то же, что
    /// прошлый.
    pub fn share_progress(&mut self, host: SharedProgress) {
        if std::sync::Arc::ptr_eq(&self.progress, &host) {
            return;
        }
        if let Err(e) = progress::install(&self.lua, &host) {
            tracing::warn!("память игры для скриптов: {e}");
        }
        if let Some(s) = &self.story {
            story::lock(s).progress = Some(host.clone());
        }
        self.progress = host;
        // У таблицы `hero` новая метатаблица с функциями умений.
        self.hero_cache = None;
    }

    /// Вид сцены для `scene.*` (9.10): движок кладёт в него предметы и забирает команды.
    pub fn view(&self) -> &SharedView {
        &self.view
    }

    /// Имя и номер предмета скрипта (`me.name`, `me.id`): от кого сигналы
    /// `scene.signal`, и `me` можно передать в функции `scene`.
    pub fn set_actor_name(&mut self, actor: &Actor, name: &str, id: u64) {
        self.names.insert(actor.key, name.to_owned());
        let set = || -> mlua::Result<()> {
            let me: Table = self.lua.registry_value(&actor.me)?;
            me.raw_set("name", name)?;
            me.raw_set("id", id as f64)
        };
        if let Err(e) = set() {
            tracing::warn!("скрипт: имя предмета не положено: {e}");
        }
    }

    /// Сколько скриптов спит в `wait()`.
    pub fn sleeping(&self) -> usize {
        self.sleepers.len()
    }

    /// Даёт скриптам сюжет: таблицы `story` и `quest`. Возвращает общую копию — её ведёт
    /// игра (разговор, сохранение). Вызывать до загрузки скриптов не обязательно: таблицы
    /// видны всем скриптам сразу.
    pub fn set_story(&mut self, story: reyvec_story::Story) -> SharedStory {
        let mut h = StoryHost::new(story);
        h.block_kinds = self.block_kinds.clone();
        h.progress = Some(self.progress.clone());
        let host = Arc::new(std::sync::Mutex::new(h));
        if let Err(e) = story::install(&self.lua, &host) {
            tracing::warn!("сюжет для скриптов: {e}");
        }
        self.story = Some(Arc::clone(&host));
        host
    }

    /// Даёт скриптам уже идущий сюжет `host` (С.2д): объём мира и лист видят одни и те
    /// же переменные и задания.
    pub fn share_story(&mut self, host: SharedStory) {
        if self.story.as_ref().is_some_and(|s| Arc::ptr_eq(s, &host)) {
            return;
        }
        if let Err(e) = story::install(&self.lua, &host) {
            tracing::warn!("сюжет для скриптов: {e}");
        }
        story::lock(&host).progress = Some(self.progress.clone());
        self.story = Some(host);
    }

    /// Таблицы данных игры для `data.*` (Д.3): кладутся один раз, только на чтение.
    pub fn set_data(&mut self, data: &reyvec_data::Data) {
        if let Err(e) = data::install(&self.lua, data) {
            tracing::warn!("данные для скриптов: {e}");
        }
        // Виды блоков персонажей (Бл.1) — таблицы из папки `data/bloki`.
        let kinds = data
            .tables
            .iter()
            .filter(|(id, _)| data.file(id).starts_with("bloki/"))
            .map(|(id, t)| (id.clone(), t.columns.clone()))
            .collect();
        self.block_kinds = Some(kinds);
        if let Some(host) = &self.story {
            story::lock(host).block_kinds = self.block_kinds.clone();
        }
    }

    /// Сюжет, если он есть.
    pub fn story(&self) -> Option<&SharedStory> {
        self.story.as_ref()
    }

    /// Шаг сюжета (Сю.7): ведёт начатый разговор ([`StoryHost::advance`]) и зовёт функции
    /// скриптов, которые просят карточки «Скрипт».
    pub fn story_step(&mut self, dt: f32) {
        let Some(host) = self.story.clone() else {
            return;
        };
        let mut dt = dt;
        // Предел: сюжет, который зовёт функции по кругу без реплик.
        for _ in 0..16 {
            let Some((func, args)) = story::lock(&host).advance(dt) else {
                return;
            };
            dt = 0.0;
            if let Err(e) = self.call_story(&func, &args) {
                story::lock(&host).problem(e);
            }
        }
    }

    /// Зовёт функцию `func` из первого скрипта, где она есть (карточка «Скрипт» сюжета).
    pub fn call_story(&mut self, func: &str, args: &[Value]) -> Result<(), String> {
        if !self.has_function(func) {
            return Err(format!(
                "карточка «Скрипт»: ни в одном скрипте нет функции {func}()"
            ));
        }
        self.call(func, args)
    }

    /// Есть ли функция `func` в каком-нибудь скрипте.
    pub fn has_function(&self, func: &str) -> bool {
        self.files.iter().any(|f| {
            f.env
                .as_ref()
                .and_then(|env| env.raw_get::<Option<Function>>(func).ok().flatten())
                .is_some()
        })
    }

    /// Имена функций всех скриптов (для подсказок в ошибках).
    pub fn functions(&self) -> Vec<String> {
        let mut out = Vec::new();
        for env in self.files.iter().filter_map(|f| f.env.as_ref()) {
            for (k, v) in env.pairs::<String, mlua::Value>().flatten() {
                if v.is_function() && !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        out.sort();
        out
    }

    /// Зовёт функцию `func` из первого скрипта, где она есть, с пределом работы.
    pub fn call(&mut self, func: &str, args: &[Value]) -> Result<(), String> {
        let found = self.files.iter().enumerate().find_map(|(i, f)| {
            let env = f.env.as_ref()?;
            let fun = env.raw_get::<Option<Function>>(func).ok().flatten()?;
            Some((i, fun))
        });
        let Some((file, fun)) = found else {
            return Err(format!("ни в одном скрипте нет функции {func}()"));
        };
        let args = args
            .iter()
            .map(|v| story::to_lua(&self.lua, v))
            .collect::<mlua::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        self.arm();
        let called = fun.call::<()>(mlua::MultiValue::from_iter(args));
        self.disarm();
        called.map_err(|e| self.file_error(file, &e))
    }

    /// Загружает скрипт из файла (один и тот же файл — один раз). Ошибка не мешает:
    /// она в [`Self::errors`], а предметы с этим скриптом стоят.
    pub fn load(&mut self, path: &Path) -> ScriptId {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return ScriptId(i);
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        self.files
            .push(ScriptFile::new(path.to_path_buf(), name, false, false));
        let i = self.files.len() - 1;
        self.compile(i);
        ScriptId(i)
    }

    /// Загружает набор функций без `update` (действия кнопок интерфейса, И.3б); правка
    /// файла видна после [`Self::reload_changed`].
    pub fn load_module(&mut self, path: &Path) -> ScriptId {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return ScriptId(i);
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        self.files
            .push(ScriptFile::new(path.to_path_buf(), name, true, false));
        let i = self.files.len() - 1;
        self.compile(i);
        ScriptId(i)
    }

    /// Набор функций из текста (встроенный пример, тесты).
    pub fn load_module_text(&mut self, name: &str, source: &str) -> ScriptId {
        self.files
            .push(ScriptFile::new(PathBuf::new(), name.into(), true, false));
        let i = self.files.len() - 1;
        self.compile_source(i, source);
        ScriptId(i)
    }

    /// Таблица `table` с функциями `names`: вызов `table.name(значения)` в Luau кладёт
    /// полное имя (`ui.close`) и значения в `sink`, а выполняет их игра (как команды консоли). Значения —
    /// да/нет, числа и строки.
    pub fn add_commands(&mut self, table: &str, names: &[&str], sink: &CommandSink) {
        let made = (|| -> mlua::Result<()> {
            let t = self.lua.create_table()?;
            for name in names {
                let sink = Arc::clone(sink);
                let full = format!("{table}.{name}");
                t.set(
                    *name,
                    self.lua
                        .create_function(move |_, args: mlua::MultiValue| {
                            let mut vals = Vec::new();
                            for a in args {
                                vals.push(match a {
                                    mlua::Value::Boolean(b) => Value::Bool(b),
                                    mlua::Value::Integer(i) => Value::Int(i),
                                    mlua::Value::Number(n) => Value::Float(n),
                                    mlua::Value::String(s) => Value::Text(s.to_string_lossy()),
                                    other => {
                                        return Err(mlua::Error::runtime(format!(
                                            "{full}: можно передать да/нет, число или строку, а здесь {}",
                                            other.type_name()
                                        )));
                                    }
                                });
                            }
                            if let Ok(mut q) = sink.lock() {
                                q.push((full.clone(), vals));
                            }
                            Ok(())
                        })?,
                )?;
            }
            t.set_readonly(true);
            self.lua.globals().raw_set(table, t)
        })();
        if let Err(e) = made {
            tracing::warn!("команды {table} для скриптов: {e}");
        }
    }

    /// Загружает скрипт из текста (для тестов и встроенных скриптов): без файла, без
    /// правки на лету.
    pub fn load_text(&mut self, name: &str, source: &str) -> ScriptId {
        self.files
            .push(ScriptFile::new(PathBuf::new(), name.into(), false, false));
        let i = self.files.len() - 1;
        self.compile_source(i, source);
        ScriptId(i)
    }

    fn compile(&mut self, i: usize) {
        // Уснувшие обработчики прежней версии экрана бросаются (ЛЭ.2).
        if self.files[i].screen {
            self.sleepers.retain(|s| s.file != i);
        }
        let f = &mut self.files[i];
        f.modified = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
        match std::fs::read_to_string(&f.path) {
            Ok(source) if is_nodes(&f.path) => self.compile_nodes(i, &source),
            Ok(source) => self.compile_source(i, &source),
            Err(e) => {
                f.error = Some(format!("{}: не прочитать файл: {e}", f.path.display()));
            }
        }
    }

    /// Файл узлов (ЛВ.1): граф → Luau → как обычный скрипт. Граф с ошибками не
    /// собирается; прежняя версия, если была, работает дальше, как у Luau.
    fn compile_nodes(&mut self, i: usize, source: &str) {
        let name = self.files[i].name.clone();
        let built = graph::parse(source).map_err(|e| vec![e]).and_then(|g| {
            let mut map = NodeMap::of(&g);
            let luau = if self.trace {
                graph::to_luau_traced(&g)
            } else {
                graph::to_luau(&g)
            };
            match luau {
                Ok(luau) => {
                    map.lines = luau.lines;
                    Ok((map, luau.text))
                }
                Err(errors) => Err(errors
                    .into_iter()
                    .map(|e| match e.node {
                        Some(id) => format!("{}: {}", map.node(id), e.text),
                        None => e.text,
                    })
                    .collect()),
            }
        });
        match built {
            Ok((map, text)) => {
                let text = if self.trace {
                    trace::traced(&name, &map.lines, &text)
                } else {
                    text
                };
                self.files[i].nodes = Some(Arc::new(map));
                self.compile_source(i, &text);
            }
            Err(errors) => {
                let text = format!("{name}: {}", errors.join("; "));
                tracing::warn!("скрипт: {text}");
                self.files[i].error = Some(text);
            }
        }
    }

    /// Текст ошибки файла `i`: у файла узлов — с узлом вместо строки Luau.
    fn file_error(&self, i: usize, e: &mlua::Error) -> String {
        let f = &self.files[i];
        let text = named(&f.name, e);
        match &f.nodes {
            Some(map) => map.locate(&f.name, text),
            None => text,
        }
    }

    fn compile_source(&mut self, i: usize, source: &str) {
        let name = self.files[i].name.clone();
        let module = self.files[i].module;
        let is_screen = self.files[i].screen;
        let declared = Arc::new(std::sync::Mutex::new(Declared::default()));
        let result = (|| -> mlua::Result<(Option<Function>, Table, Option<Table>)> {
            let env = self.lua.create_table()?;
            let meta = self.lua.create_table()?;
            meta.raw_set("__index", self.lua.globals())?;
            env.set_metatable(Some(meta))?;
            // `params`/`emits` (ЛА.2) — только на время верха файла: потом их в файле нет,
            // ни в списке функций, ни лишним шагом поиска имён каждый вызов.
            params::install_decl(&self.lua, &env, &declared)?;
            let handlers = if is_screen {
                let shadow = match &self.screen_shadow {
                    Some(t) => t.clone(),
                    None => {
                        let t = self.lua.create_table()?;
                        self.screen_shadow = Some(t.clone());
                        t
                    }
                };
                Some(screen::install(&self.lua, &env, &self.screen, &shadow)?)
            } else {
                None
            };
            let ours: Vec<(&str, mlua::Value)> = catalog::PER_FILE
                .iter()
                .map(|n| (*n, env.raw_get(*n).unwrap_or(mlua::Value::Nil)))
                .collect();
            self.arm();
            let run = self
                .lua
                .load(source)
                .set_name(format!("={name}"))
                .set_environment(env.clone())
                .exec();
            self.disarm();
            for (n, f) in &ours {
                // Своё `params` скрипта (переопределил) не трогаем.
                if env.raw_get::<mlua::Value>(*n)? == *f {
                    env.raw_set(*n, mlua::Value::Nil)?;
                }
            }
            run?;
            let update = env.get::<Option<Function>>("update")?;
            if update.is_none() && !module {
                return Err(mlua::Error::runtime("нет функции update(me, hero, dt)"));
            }
            Ok((update, env, handlers))
        })();
        let f = &mut self.files[i];
        match result {
            Ok((update, env, handlers)) => {
                f.update = update;
                f.handlers = handlers;
                f.env = Some(env);
                f.error = None;
                f.declared = declared.lock().map(|d| d.clone()).unwrap_or_default();
            }
            Err(e) => {
                // Старая версия (если была) продолжает работать.
                let text = match &f.nodes {
                    Some(map) => map.locate(&name, named(&name, &e)),
                    None => named(&name, &e),
                };
                tracing::warn!("скрипт: {text}");
                f.error = Some(text);
            }
        }
    }

    fn arm(&self) {
        let limit = self.epoch.elapsed().as_nanos() as u64 + CALL_BACKSTOP_MS * 1_000_000;
        self.deadline.store(limit, Ordering::Relaxed);
        self.remaining.store(CALL_BUDGET_TICKS, Ordering::Relaxed);
    }

    fn disarm(&self) {
        self.remaining.store(0, Ordering::Relaxed);
    }

    /// Перечитывает изменённые файлы. Возвращает, сколько перечитано.
    pub fn reload_changed(&mut self) -> usize {
        let mut n = 0;
        for i in 0..self.files.len() {
            let f = &self.files[i];
            if f.path.as_os_str().is_empty() {
                continue;
            }
            let now = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
            if now != f.modified {
                tracing::info!("скрипт {} изменён: перечитываю", f.name);
                self.compile(i);
                n += 1;
            }
        }
        self.reloads += n as u32;
        n
    }

    /// Новый предмет со скриптом `script`. Свойства и метки пустые, их кладёт
    /// [`Self::set_props`]; параметры — умолчания из `params { }`, значения уровня
    /// кладёт [`Self::set_params`].
    pub fn actor(&mut self, script: ScriptId) -> Option<Actor> {
        let props = self.lua.create_table().ok()?;
        let tags = self.lua.create_table().ok()?;
        self.actor_with(script, props, tags)
    }

    /// Ещё одно поведение того же предмета (ЛА.2): своя таблица `me` (свои поля
    /// скрипта), а `me.props` и `me.tags` — те же, что у `first`. Поля движка (место,
    /// `touching`…) движок пишет всем поведениям предмета одинаково.
    pub fn actor_beside(&mut self, script: ScriptId, first: &Actor) -> Option<Actor> {
        let me: Table = self.lua.registry_value(&first.me).ok()?;
        let props: Table = me.raw_get("props").ok()?;
        let tags: Table = me.raw_get("tags").ok()?;
        let a = self.actor_with(script, props, tags)?;
        // Имя предмета для сигналов — то же.
        if let Some(n) = self.names.get(&first.key).cloned() {
            self.names.insert(a.key, n);
        }
        Some(a)
    }

    fn actor_with(&mut self, script: ScriptId, props: Table, tags: Table) -> Option<Actor> {
        let me = self.lua.create_table().ok()?;
        me.raw_set("props", props).ok()?;
        me.raw_set("tags", tags).ok()?;
        let me = self.lua.create_registry_value(me).ok()?;
        let key = self.next_actor;
        self.next_actor += 1;
        let actor = Actor { script, me, key };
        let _ = self.set_params(&actor, &[]);
        Some(actor)
    }

    /// Что объявил скрипт: параметры и сигналы (ЛА.2).
    pub fn declared(&self, script: ScriptId) -> Option<&Declared> {
        self.files.get(script.0).map(|f| &f.declared)
    }

    /// Параметры поведения из уровня (ЛА.2): `me.params` — умолчания скрипта, поверх —
    /// значения уровня подходящего вида; только для чтения. Лишний ключ — предупреждение,
    /// не тот вид — ошибка (значение не берётся); их возвращает вызов.
    pub fn set_params(
        &mut self,
        actor: &Actor,
        level: &[(String, PropValue)],
    ) -> Vec<ParamProblem> {
        let decls = self
            .files
            .get(actor.script.0)
            .map(|f| f.declared.params.as_slice())
            .unwrap_or_default();
        let (values, problems) = params::resolve(decls, level);
        let set = || -> mlua::Result<()> {
            let me: Table = self.lua.registry_value(&actor.me)?;
            let t = self.lua.create_table()?;
            for (k, v) in &values {
                t.raw_set(k.as_str(), params::prop_to_lua(&self.lua, v)?)?;
            }
            t.set_readonly(true);
            me.raw_set("params", t)
        };
        if let Err(e) = set() {
            tracing::warn!("скрипт: параметры не положены: {e}");
        }
        // Не тот вид — не ошибка загрузки уровня (уровень не трогали, поменяли скрипт):
        // значение по умолчанию и строка в ошибках скриптов, её видно на экране.
        let file = self
            .files
            .get(actor.script.0)
            .map_or("?", |f| f.name.as_str());
        let who = self.names.get(&actor.key).map_or("предмет", String::as_str);
        let new: Vec<String> = problems
            .iter()
            .filter(|p| p.is_error())
            .map(|p| format!("{who}, {file}: {p} — взято значение по умолчанию"))
            .collect();
        for e in new {
            tracing::warn!("скрипт: {e}");
            if !self.level_errors.contains(&e) {
                self.level_errors.push(e);
            }
        }
        problems
    }

    /// Свойства и метки предмета из файла сцены (9.8): `me.props.имя` — значение,
    /// `me.tags.метка` — `true`. Скрипт может их менять, движок их больше не трогает.
    pub fn set_props(&self, actor: &Actor, props: &[(String, PropValue)], tags: &[String]) {
        let set = || -> mlua::Result<()> {
            // Таблицы меняются на месте: их делят все поведения предмета (ЛА.2).
            let me: Table = self.lua.registry_value(&actor.me)?;
            let p: Table = me.raw_get("props")?;
            p.clear()?;
            for (k, v) in props {
                match v {
                    PropValue::Flag(b) => p.raw_set(k.as_str(), *b)?,
                    PropValue::Number(n) => p.raw_set(k.as_str(), *n)?,
                    PropValue::Text(t) => p.raw_set(k.as_str(), t.as_str())?,
                }
            }
            let t: Table = me.raw_get("tags")?;
            t.clear()?;
            for tag in tags {
                t.raw_set(tag.as_str(), true)?;
            }
            Ok(())
        };
        if let Err(e) = set() {
            tracing::warn!("скрипт: свойства не положены: {e}");
        }
    }

    /// Свои простые поля `me` (9.12, сохранение): да/нет, числа и строки, кроме полей
    /// движка (`ME_FIELDS`), `props` и `tags`. Таблицы и функции не сохраняются.
    pub fn state(&self, actor: &Actor) -> Vec<(String, PropValue)> {
        let Ok(me) = self.lua.registry_value::<Table>(&actor.me) else {
            return Vec::new();
        };
        let engine = |k: &str| {
            k == "props" || k == "tags" || k == "params" || ME_FIELDS.iter().any(|f| f.name == k)
        };
        let mut out = Vec::new();
        for (k, v) in me.pairs::<mlua::Value, mlua::Value>().flatten() {
            let mlua::Value::String(k) = k else { continue };
            let Ok(k) = k.to_str().map(|k| k.to_string()) else {
                continue;
            };
            if engine(&k) {
                continue;
            }
            let v = match v {
                mlua::Value::Boolean(b) => PropValue::Flag(b),
                mlua::Value::Integer(n) => PropValue::Number(n as f64),
                mlua::Value::Number(n) => PropValue::Number(n),
                mlua::Value::String(t) => match t.to_str() {
                    Ok(t) => PropValue::Text(t.to_string()),
                    Err(_) => continue,
                },
                _ => continue,
            };
            out.push((k, v));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Кладёт сохранённые поля в `me` (9.12): свои простые поля, которых нет в
    /// сохранении, стираются, уснувшие в `wait` потоки предмета забываются — скрипт
    /// продолжает с `update`.
    pub fn set_state(&mut self, actor: &Actor, state: &[(String, PropValue)]) {
        let old = self.state(actor);
        let set = || -> mlua::Result<()> {
            let me: Table = self.lua.registry_value(&actor.me)?;
            for (k, _) in &old {
                me.raw_set(k.as_str(), mlua::Value::Nil)?;
            }
            for (k, v) in state {
                match v {
                    PropValue::Flag(b) => me.raw_set(k.as_str(), *b)?,
                    PropValue::Number(n) => me.raw_set(k.as_str(), *n)?,
                    PropValue::Text(t) => me.raw_set(k.as_str(), t.as_str())?,
                }
            }
            Ok(())
        };
        if let Err(e) = set() {
            tracing::warn!("скрипт: сохранение не положено: {e}");
        }
        let mut k = 0;
        while k < self.sleepers.len() {
            if self.sleepers[k].actor == actor.key {
                let s = self.sleepers.remove(k);
                let _ = self.lua.remove_registry_value(s.thread);
            } else {
                k += 1;
            }
        }
    }

    /// Шаг скрипта для предмета: проснувшиеся после `wait()` продолжают, потом
    /// `update` (если он сам не спит).
    pub fn run(&mut self, actor: &Actor, input: &ActorIn, hero: &HeroIn, dt: f64) -> ActorOut {
        let i = actor.script.0;
        let result = (|| -> mlua::Result<Option<ActorOut>> {
            let me: Table = self.lua.registry_value(&actor.me)?;
            let k = self
                .keys
                .as_ref()
                .ok_or_else(|| mlua::Error::runtime("нет ключей полей"))?;
            // Поля пишет движок, а не скрипт: их число не растёт, поэтому потолок памяти
            // (MEMORY_LIMIT) на время записи снимается. С потолком mlua оборачивает каждую
            // запись в защищённый вызов с новым замыканием Luau — это было около половины
            // шага сцены со 200 скриптами.
            let _ = self.lua.set_memory_limit(0);
            let wrote = (|| -> mlua::Result<()> {
                me.raw_set(&k.x, input.x)?;
                me.raw_set(&k.y, input.y)?;
                me.raw_set(&k.z, input.z)?;
                me.raw_set(&k.vx, input.vx)?;
                me.raw_set(&k.vy, input.vy)?;
                me.raw_set(&k.vz, input.vz)?;
                me.raw_set(&k.on_ground, input.on_ground)?;
                me.raw_set(&k.wall, input.wall)?;
                me.raw_set(&k.edge, input.edge)?;
                me.raw_set(&k.arrived, input.arrived)?;
                me.raw_set(&k.no_path, input.no_path)?;
                me.raw_set(&k.face, input.face)?;
                me.raw_set(&k.hurt_hero, 0)?;
                me.raw_set(&k.hp, input.hp)?;
                me.raw_set(&k.alive, input.alive)?;
                me.raw_set(&k.touching, input.touching)?;
                me.raw_set(&k.time, input.time)?;
                me.raw_set(&k.jump, false)?;
                Ok(())
            })();
            let _ = self.lua.set_memory_limit(MEMORY_LIMIT);
            wrote?;
            self.wake(actor, input.time);
            let asleep = self
                .sleepers
                .iter()
                .any(|s| s.actor == actor.key && s.update);
            let update = self.files[i].update.clone();
            if !asleep && let Some(update) = update {
                let h = self.step_hero(hero)?;
                let thread = match self.spare.pop() {
                    Some(t) => {
                        t.reset(update)?;
                        t
                    }
                    None => self.lua.create_thread(update)?,
                };
                self.resume(actor, i, thread, (me.clone(), h, dt), input.time, true)?;
            } else if update.is_none() && !asleep {
                return Ok(None);
            }
            // Что здесь читается из `me`, описано в ME_FIELDS (подсказки редактора).
            let k = self
                .keys
                .as_ref()
                .ok_or_else(|| mlua::Error::runtime("нет ключей полей"))?;
            let num = |k: &mlua::LuaString| me.raw_get::<Option<f64>>(k).map(|v| v.unwrap_or(0.0));
            let flag =
                |k: &mlua::LuaString| me.raw_get::<Option<bool>>(k).map(|v| v.unwrap_or(false));
            Ok(Some(ActorOut {
                move_x: num(&k.moving)?.clamp(-1.0, 1.0),
                move_y: num(&k.move_y)?.clamp(-1.0, 1.0),
                face: me
                    .raw_get::<Option<f64>>(&k.face)?
                    .filter(|f| f.is_finite() && *f != 0.0)
                    .map(f64::signum)
                    .filter(|f| *f != input.face),
                hurt_hero: num(&k.hurt_hero)?.round().clamp(0.0, 100.0) as u32,
                jump: flag(&k.jump)?,
                hidden: flag(&k.hidden)?,
                collected: flag(&k.collected)?,
                go: match (
                    me.raw_get::<Option<f64>>(&k.go_x)?,
                    me.raw_get::<Option<f64>>(&k.go_y)?,
                ) {
                    (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some([x, y]),
                    _ => None,
                },
                x: me.raw_get(&k.x)?,
                y: me.raw_get(&k.y)?,
                z: me.raw_get(&k.z)?,
            }))
        })();
        match result {
            Ok(out) => out.unwrap_or_default(),
            Err(e) => {
                self.fail(i, &e, true);
                ActorOut::default()
            }
        }
    }

    /// Шаг предмета с несколькими поведениями (ЛА.2): события, потом `update` каждого
    /// по порядку списка, все — из одного запаса времени на предмет. Поведение видит, куда
    /// предмет сдвинули поведения перед ним. Ошибка одного не останавливает остальные
    /// (кроме исчерпанного запаса: он общий). Что решили: бег — последнее ненулевое,
    /// прыжок, «спрятан» и «подобран» — если решило любое, место — последнее сдвинувшее.
    pub fn step_object(
        &mut self,
        actors: &[Actor],
        events: &[ScriptEvent],
        input: &ActorIn,
        hero: &HeroIn,
        dt: f64,
    ) -> ActorOut {
        if let [one] = actors {
            for ev in events {
                self.event(one, ev, hero, input.time);
            }
            return self.run(one, input, hero, dt);
        }
        self.arm();
        self.object = true;
        for a in actors {
            for ev in events {
                self.event(a, ev, hero, input.time);
            }
        }
        let mut input = *input;
        let mut out = ActorOut::default();
        for a in actors {
            let got = self.run(a, &input, hero, dt);
            if got.move_x != 0.0 {
                out.move_x = got.move_x;
            }
            out.jump |= got.jump;
            out.hidden |= got.hidden;
            out.collected |= got.collected;
            if got.go.is_some() {
                out.go = got.go;
            }
            if got.move_y != 0.0 {
                out.move_y = got.move_y;
            }
            if let Some(f) = got.face {
                input.face = f;
                out.face = Some(f);
            }
            out.hurt_hero = out.hurt_hero.max(got.hurt_hero);
            let moved = |v: Option<f64>, was: f64| v.filter(|v| *v != was);
            if let Some(x) = moved(got.x, input.x) {
                input.x = x;
                out.x = Some(x);
            }
            if let Some(y) = moved(got.y, input.y) {
                input.y = y;
                out.y = Some(y);
            }
            if let Some(z) = moved(got.z, input.z) {
                input.z = z;
                out.z = Some(z);
            }
        }
        self.object = false;
        self.disarm();
        // Никто не сдвинул — место прежнее (как у одного поведения).
        out.x = out.x.or(Some(input.x));
        out.y = out.y.or(Some(input.y));
        out.z = out.z.or(Some(input.z));
        out
    }

    /// Событие с предметом (9.10): его обработчик (`on_touch`…), если он есть в скрипте.
    /// Обработчик может уснуть в `wait()` и продолжится потом, в [`Self::run`].
    pub fn event(&mut self, actor: &Actor, event: &ScriptEvent, hero: &HeroIn, time: f64) {
        let i = actor.script.0;
        let Some(fun) = self.files[i].env.as_ref().and_then(|env| {
            env.raw_get::<Option<Function>>(event.handler())
                .ok()
                .flatten()
        }) else {
            return;
        };
        let result = (|| -> mlua::Result<()> {
            let me: Table = self.lua.registry_value(&actor.me)?;
            let thread = self.lua.create_thread(fun)?;
            match event {
                ScriptEvent::Signal { name, from } => self.resume(
                    actor,
                    i,
                    thread,
                    (me, name.as_str(), from.as_str()),
                    time,
                    false,
                ),
                _ => {
                    let h = self.hero_table(hero)?;
                    self.resume(actor, i, thread, (me, h), time, false)
                }
            }
        })();
        if let Err(e) = result {
            // Обработчик зовётся редко: скрипт остаётся включённым.
            self.fail(i, &e, false);
        }
    }

    /// Таблица `hero` для `update`: одна на всех, пока герой тот же (обычно весь шаг).
    /// Если скрипт поменял в ней x или y, следующий получит свежую копию.
    /// Поля сверяются готовыми строками ([`Keys`]): строка из `&str` на каждый предмет
    /// стоила десятую часть шага сцены со 200 скриптами.
    fn step_hero(&mut self, hero: &HeroIn) -> mlua::Result<Table> {
        let k = self
            .keys
            .as_ref()
            .ok_or_else(|| mlua::Error::runtime("нет ключей полей"))?;
        if let Some((was, t)) = &self.hero_cache
            && was == hero
            && t.raw_get::<f64>(&k.x)? == hero.x
            && t.raw_get::<f64>(&k.y)? == hero.y
            && t.raw_get::<f64>(&k.z)? == hero.z
        {
            return Ok(t.clone());
        }
        let t = self.hero_table(hero)?;
        self.hero_cache = Some((*hero, t.clone()));
        Ok(t)
    }

    fn hero_table(&self, hero: &HeroIn) -> mlua::Result<Table> {
        let h = self.lua.create_table()?;
        h.raw_set("x", hero.x)?;
        h.raw_set("y", hero.y)?;
        h.raw_set("z", hero.z)?;
        h.raw_set("vx", hero.vx)?;
        h.raw_set("vy", hero.vy)?;
        h.raw_set("vz", hero.vz)?;
        h.raw_set("striking", hero.striking)?;
        // Умения (Жн.3): `hero:give("dash")` и `hero.give(hero, …)` — из метатаблицы.
        if let Ok(meta) = self.lua.named_registry_value::<Table>(progress::HERO_META) {
            h.set_metatable(Some(meta))?;
        }
        Ok(h)
    }

    /// Ведёт поток скрипта до конца или до `wait()`; уснувший запоминается.
    fn resume(
        &mut self,
        actor: &Actor,
        file: usize,
        thread: mlua::Thread,
        args: impl mlua::IntoLuaMulti,
        now: f64,
        update: bool,
    ) -> mlua::Result<()> {
        if let Some(name) = self.names.get(&actor.key) {
            let mut view = scene::lock(&self.view);
            if view.current != *name {
                view.current.clear();
                view.current.push_str(name);
            }
        }
        if !self.object {
            self.arm();
        }
        let got = thread.resume::<Option<f64>>(args);
        if !self.object {
            self.disarm();
        }
        let secs = got?;
        if thread.status() == mlua::thread::ThreadStatus::Finished {
            if self.spare.len() < SPARE_THREADS {
                self.spare.push(thread);
            }
            return Ok(());
        }
        if thread.status() == mlua::thread::ThreadStatus::Resumable {
            if self.sleepers.len() >= MAX_SLEEPERS {
                return Err(mlua::Error::runtime(format!(
                    "wait: уснувших скриптов больше {MAX_SLEEPERS}"
                )));
            }
            let thread = self.lua.create_registry_value(thread)?;
            self.sleepers.push(Sleeper {
                actor: actor.key,
                wake: now + secs.unwrap_or(0.0).max(0.0),
                thread,
                update,
                file,
            });
        }
        Ok(())
    }

    /// Будит уснувшие потоки предмета, чьё время пришло (по порядку засыпания). Уснувший
    /// снова ждёт хотя бы до следующего шага.
    fn wake(&mut self, actor: &Actor, now: f64) {
        let mut due = Vec::new();
        let mut k = 0;
        while k < self.sleepers.len() {
            if self.sleepers[k].actor == actor.key && self.sleepers[k].wake <= now {
                due.push(self.sleepers.remove(k));
            } else {
                k += 1;
            }
        }
        for s in due {
            let thread = self.lua.registry_value::<mlua::Thread>(&s.thread);
            let _ = self.lua.remove_registry_value(s.thread);
            let result = thread.and_then(|t| self.resume(actor, s.file, t, (), now, s.update));
            if let Err(e) = result {
                self.fail(s.file, &e, s.update);
            }
        }
    }

    fn fail(&mut self, i: usize, e: &mlua::Error, disable: bool) {
        let text = self.file_error(i, e);
        let f = &mut self.files[i];
        tracing::warn!("скрипт: {text}");
        // Сломанный update выключается до правки файла: иначе ошибка 60 раз в секунду.
        if disable {
            f.update = None;
        }
        f.error = Some(text);
    }

    /// Ошибки скриптов (по одной на файл).
    /// Ошибка скрипта предмета `actor` (Л.7: подпись у предмета в редакторе).
    pub fn error_of(&self, actor: &Actor) -> Option<&str> {
        self.files.get(actor.script.0)?.error.as_deref()
    }

    pub fn errors(&self) -> Vec<String> {
        self.files
            .iter()
            .filter_map(|f| f.error.clone())
            .chain(self.level_errors.iter().cloned())
            .collect()
    }

    /// Сколько скриптов загружено.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Память скриптов, байт.
    pub fn memory(&self) -> usize {
        self.lua.used_memory()
    }
}

/// Ошибка с именем файла впереди (Luau обычно уже пишет «файл:строка:»).
fn named(name: &str, e: &mlua::Error) -> String {
    let text = short(e);
    if text.starts_with(name) {
        text
    } else {
        format!("{name}: {text}")
    }
}

/// Ошибка Luau одной строкой: без стека вызовов.
fn short(e: &mlua::Error) -> String {
    let text = match e {
        mlua::Error::CallbackError { cause, .. } => return short(cause),
        other => other.to_string(),
    };
    text.lines()
        .next()
        .unwrap_or("")
        .trim_start_matches("runtime error: ")
        .trim_start_matches("syntax error: ")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALKER: &str = r#"
        -- Идёт к герою, у стены прыгает; считает свои шаги в me.
        function update(me, hero, dt)
            me.steps = (me.steps or 0) + 1
            if hero.x > me.x then me.move = 1 else me.move = -1 end
            if me.wall ~= 0 and me.on_ground then me.jump = true end
            if me.touching then me.collected = true; me.hidden = true end
        end
    "#;

    /// `ease(имя, t)` в Luau — та же кривая, что у интерфейса, и понятная ошибка на опечатку.
    #[test]
    fn ease_in_scripts() {
        let s = Scripts::new();
        let v: f64 = s.lua.load("return ease('out_back', 0.8)").eval().unwrap();
        assert_eq!(v, reyvec_ease::Ease::OutBack.at_f64(0.8));
        let v: f64 = s
            .lua
            .load("return ease('easeInOutCubic', 0.25)")
            .eval()
            .unwrap();
        assert_eq!(v, 0.0625);
        let err = s
            .lua
            .load("return ease('bouncy', 0.5)")
            .eval::<f64>()
            .unwrap_err();
        assert!(err.to_string().contains("незнакомая плавность"), "{err}");
    }

    fn input() -> ActorIn {
        ActorIn {
            on_ground: true,
            alive: true,
            hp: 3,
            ..ActorIn::default()
        }
    }

    /// Всё, что движок кладёт в `me` и `hero`, описано в ME_FIELDS и HERO_FIELDS, а
    /// описанное, что даёт движок, действительно приходит.
    #[test]
    fn described_fields_match_engine() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "fields.luau",
            r#"
            function update(me, hero, dt)
                local a, b = {}, {}
                for k in pairs(me) do table.insert(a, k) end
                for k in pairs(hero) do table.insert(b, k) end
                table.sort(a)
                table.sort(b)
                error("me=" .. table.concat(a, ",") .. ";hero=" .. table.concat(b, ",") .. ";")
            end
            "#,
        );
        let actor = s.actor(id).unwrap();
        s.set_actor_name(&actor, "предмет", 1);
        s.run(&actor, &input(), &HeroIn::default(), 0.016);
        let err = s.errors().join("");
        let list = |key: &str| -> Vec<String> {
            let at = err.find(key).unwrap() + key.len();
            let end = at + err[at..].find(';').unwrap();
            err[at..end].split(',').map(str::to_owned).collect()
        };
        let named = |fields: &[Field]| -> Vec<&str> { fields.iter().map(|f| f.name).collect() };
        for k in list("me=") {
            assert!(
                named(ME_FIELDS).contains(&k.as_str()),
                "поле me.{k} не описано в ME_FIELDS"
            );
        }
        for f in ME_FIELDS.iter().filter(|f| !f.by_script) {
            assert!(
                list("me=").contains(&f.name.to_owned()),
                "me.{} не приходит",
                f.name
            );
        }
        let hero = list("hero=");
        let mut described: Vec<String> = HERO_FIELDS
            .iter()
            .filter(|f| f.kind == catalog::Kind::Field)
            .map(|f| f.name.to_owned())
            .collect();
        described.sort();
        assert_eq!(hero, described);
    }

    #[test]
    fn script_reads_props_and_tags() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "props.luau",
            r##"
            function update(me, hero, dt)
                if me.tags["дверь"] and me.props.damage == 2 and me.props["цвет"] == "#ff0000" then
                    me.hidden = me.props["открыта"]
                end
            end
            "##,
        );
        let a = s.actor(id).unwrap();
        let props = [
            ("damage".to_owned(), PropValue::Number(2.0)),
            ("цвет".to_owned(), PropValue::Text("#ff0000".into())),
            ("открыта".to_owned(), PropValue::Flag(true)),
        ];
        s.set_props(&a, &props, &["дверь".to_owned()]);
        let out = s.run(&a, &input(), &HeroIn::default(), 0.016);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert!(out.hidden);
    }

    #[test]
    fn script_decides_and_keeps_its_own_state() {
        let mut s = Scripts::new();
        let id = s.load_text("walker.luau", WALKER);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let a = s.actor(id).unwrap();
        let b = s.actor(id).unwrap();
        let hero = HeroIn {
            x: 1.0,
            ..HeroIn::default()
        };
        let out = s.run(&a, &input(), &hero, 1.0 / 60.0);
        assert_eq!(out.move_x, 1.0);
        assert!(!out.jump && !out.hidden);
        let walled = ActorIn {
            wall: 1.0,
            x: 2.0,
            touching: true,
            ..input()
        };
        let out = s.run(&a, &walled, &hero, 1.0 / 60.0);
        assert_eq!(out.move_x, -1.0);
        assert!(out.jump && out.collected && out.hidden);
        // jump сбрасывается каждый шаг, свои поля — у каждого предмета свои.
        let out = s.run(&a, &input(), &hero, 1.0 / 60.0);
        assert!(!out.jump);
        s.run(&b, &input(), &hero, 1.0 / 60.0);
        let steps = |x: &Actor| {
            s.lua
                .registry_value::<Table>(&x.me)
                .unwrap()
                .get::<u32>("steps")
                .unwrap()
        };
        assert_eq!((steps(&a), steps(&b)), (3, 1));
    }

    #[test]
    fn errors_name_the_file_and_line_and_do_not_stop_the_game() {
        let mut s = Scripts::new();
        let bad = s.load_text(
            "bad.luau",
            "function update(me, hero, dt)\n  me.move = = 1\nend",
        );
        let e = s.errors();
        assert!(e[0].starts_with("bad.luau:2"), "{e:?}");
        let a = s.actor(bad).unwrap();
        assert_eq!(
            s.run(&a, &input(), &HeroIn::default(), 0.016),
            ActorOut::default()
        );
        let mut s = Scripts::new();
        let runtime = s.load_text(
            "oops.luau",
            "function update(me, hero, dt)\n  local t = nil\n  me.move = t.x\nend",
        );
        let a = s.actor(runtime).unwrap();
        s.run(&a, &input(), &HeroIn::default(), 0.016);
        let e = s.errors();
        assert!(e[0].starts_with("oops.luau:3"), "{e:?}");
        let mut s = Scripts::new();
        s.load_text("none.luau", "local x = 1");
        assert!(
            s.errors()[0].contains("нет функции update"),
            "{:?}",
            s.errors()
        );
    }

    #[test]
    fn endless_loop_is_cut_and_sandbox_has_no_files() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "loop.luau",
            "function update(me, hero, dt) while true do end end",
        );
        let a = s.actor(id).unwrap();
        let started = Instant::now();
        s.run(&a, &input(), &HeroIn::default(), 0.016);
        let took = started.elapsed();
        eprintln!("вечный цикл оборван через {took:?}");
        // Обрыв считается проверками, не часами: предел по времени — только от зависания.
        assert!(took.as_secs() < 10, "{took:?}");
        assert!(s.errors()[0].contains("оборван"), "{:?}", s.errors());
        // Цикл из тяжёлых встроенных вызовов (проверка Luau — раз на оборот) обрывает
        // запасной предел по часам.
        let mut s = Scripts::new();
        let id = s.load_text(
            "rep.luau",
            "function update(me) while true do local x = string.rep('x', 100000) end end",
        );
        let a = s.actor(id).unwrap();
        let started = Instant::now();
        s.run(&a, &input(), &HeroIn::default(), 0.016);
        let took = started.elapsed();
        eprintln!("цикл встроенных вызовов оборван через {took:?}");
        assert!(took.as_secs() < 10, "{took:?}");
        assert!(s.errors()[0].contains("оборван"), "{:?}", s.errors());
        let mut s = Scripts::new();
        s.load_text(
            "io.luau",
            "local f = io.open('x') function update(me, hero, dt) end",
        );
        assert!(!s.errors().is_empty(), "в песочнице нет io");
        // Глобальные имена у каждого файла свои.
        let mut s = Scripts::new();
        let a = s.load_text(
            "a.luau",
            "speed = 1 function update(me) me.move = speed end",
        );
        let b = s.load_text("b.luau", "function update(me) me.move = speed or 0.5 end");
        let (aa, bb) = (s.actor(a).unwrap(), s.actor(b).unwrap());
        assert_eq!(s.run(&aa, &input(), &HeroIn::default(), 0.0).move_x, 1.0);
        assert_eq!(s.run(&bb, &input(), &HeroIn::default(), 0.0).move_x, 0.5);
    }

    /// Движок пишет поля `me` без потолка памяти (так быстрее), но скрипт после этого
    /// снова упирается в потолок: жадный скрипт обрывается ошибкой памяти, а не съедает
    /// всю память игры.
    #[test]
    fn memory_limit_still_stops_a_greedy_script() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "greedy.luau",
            "local keep = {} function update(me) for i = 1, 1e9 do keep[i] = string.rep('x', 4096) .. i end end",
        );
        let a = s.actor(id).unwrap();
        s.run(&a, &input(), &HeroIn::default(), 0.016);
        let e = s.errors();
        assert!(
            e.first()
                .is_some_and(|e| e.contains("memory") || e.contains("памят")),
            "{e:?}"
        );
        assert!(s.memory() < MEMORY_LIMIT + (1 << 20), "{}", s.memory());
        // Запись полей кончилась ошибкой (скрипт заморозил `me`): потолок всё равно
        // вернулся, и жадный обработчик касания (он идёт без записи полей) обрывается.
        let mut s = Scripts::new();
        let frozen = s.load_text("frozen.luau", "function update(me) table.freeze(me) end");
        let greedy = s.load_text(
            "greedy.luau",
            "local keep = {} function update(me) end function on_touch(me) for i = 1, 1e9 do keep[i] = string.rep('x', 4096) .. i end end",
        );
        let (f, g) = (s.actor(frozen).unwrap(), s.actor(greedy).unwrap());
        s.run(&f, &input(), &HeroIn::default(), 0.016);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        s.run(&f, &input(), &HeroIn::default(), 0.016);
        assert!(
            s.errors()
                .first()
                .is_some_and(|e| e.contains("read-only") || e.contains("readonly")),
            "{:?}",
            s.errors()
        );
        s.event(&g, &ScriptEvent::Touch, &HeroIn::default(), 0.0);
        assert!(
            s.errors()
                .iter()
                .any(|e| e.contains("memory") || e.contains("памят")),
            "{:?}",
            s.errors()
        );
        assert!(s.memory() < MEMORY_LIMIT + (1 << 20), "{}", s.memory());
    }

    /// Предел вызова считается проверками Luau, а не часами (CI 2026-11-11: под нагрузкой
    /// вызов монетки обрывался по 5 мс, скрипт выключался, и кадры одной сцены
    /// расходились). Долгий, но конечный счёт не обрывается, сколько бы он ни шёл по
    /// часам; ровно столько же оборотов — всегда одинаково.
    /// Дт.3: случайность скриптов одна и та же при каждом запуске, часов у скриптов нет.
    #[test]
    fn random_is_seeded_and_there_is_no_clock() {
        let roll = || {
            let mut s = Scripts::new();
            let id = s.load_text(
                "dice.luau",
                "function update(me) me.move = math.random() end",
            );
            let a = s.actor(id).unwrap();
            (0..5)
                .map(|_| s.run(&a, &input(), &HeroIn::default(), 0.016).move_x)
                .collect::<Vec<f64>>()
        };
        let first = roll();
        assert_eq!(first, roll());
        assert!(first.windows(2).any(|w| w[0] != w[1]), "{first:?}");
        let mut s = Scripts::new();
        let id = s.load_text(
            "clock.luau",
            "function update(me) me.move = if os.clock == nil and os.time == nil then 1 else 0 end",
        );
        let a = s.actor(id).unwrap();
        assert_eq!(
            s.run(&a, &input(), &HeroIn::default(), 0.0).move_x,
            1.0,
            "{:?}",
            s.errors()
        );
    }

    #[test]
    fn call_budget_counts_work_not_time() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "busy.luau",
            "function update(me, hero, dt) local n = 0 for i = 1, 200000 do n = n + i end me.move = 1 end",
        );
        let a = s.actor(id).unwrap();
        for _ in 0..3 {
            let out = s.run(&a, &input(), &HeroIn::default(), 0.016);
            assert_eq!(out.move_x, 1.0, "{:?}", s.errors());
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// ЛВ.1: файл узлов `.rlogic` загружается как скрипт, правка подхватывается на лету,
    /// а ошибки — и графа, и Luau во время игры — называют узел, а не строку.
    #[test]
    fn nodes_file_runs_and_its_errors_name_the_node() {
        let dir = std::env::temp_dir().join(format!("reyvec-nodes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("walk.rlogic");
        let graph = |nodes: &str, wires: &str| {
            format!("(format: \"reyvec-logic\", version: 1, nodes: [{nodes}], wires: [{wires}])")
        };
        std::fs::write(
            &path,
            graph(
                r#"(id: 1, kind: "handlers.update"),
                   (id: 2, kind: "set.me", args: {"name": "move", "value": 0.25})"#,
                r#"(from: (1, "next"), to: (2, "in"))"#,
            ),
        )
        .unwrap();
        let mut s = Scripts::new();
        let id = s.load(&path);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let a = s.actor(id).unwrap();
        let run = |s: &mut Scripts| s.run(&a, &input(), &HeroIn::default(), 0.0).move_x;
        assert_eq!(run(&mut s), 0.25);
        let touch = |text: String, secs: u64| {
            std::fs::write(&path, text).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::now() + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        // Ошибка во время игры: сравнение пустого поля с числом — на узле «Если».
        touch(
            graph(
                r#"(id: 1, kind: "handlers.update"),
                   (id: 2, kind: "flow.if"),
                   (id: 3, kind: "value.compare", args: {"op": "<", "b": 1.0}),
                   (id: 4, kind: "value.me", args: {"name": "nothing"}),
                   (id: 5, kind: "set.me", args: {"name": "move", "value": 0.5})"#,
                r#"(from: (1, "next"), to: (2, "in")),
                   (from: (3, "value"), to: (2, "condition")),
                   (from: (4, "value"), to: (3, "a")),
                   (from: (2, "then"), to: (5, "in"))"#,
            ),
            5,
        );
        assert_eq!(s.reload_changed(), 1);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        run(&mut s);
        let e = s.errors();
        assert!(e[0].starts_with("walk.rlogic, узел 2 «Если»:"), "{e:?}");
        // Ошибка графа: файл не собирается, работает прежняя версия, в ошибке — узел.
        touch(
            graph(
                r#"(id: 1, kind: "handlers.update"),
                   (id: 9, kind: "нет.такого")"#,
                "",
            ),
            10,
        );
        assert_eq!(s.reload_changed(), 1);
        let e = s.errors();
        assert!(
            e[0].starts_with("walk.rlogic: узел 9") && e[0].contains("нет.такого"),
            "{e:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edited_file_is_picked_up_and_broken_edit_keeps_the_old_one() {
        let dir = std::env::temp_dir().join(format!("reyvec-script-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("slime.luau");
        std::fs::write(&path, "function update(me) me.move = 0.25 end").unwrap();
        let mut s = Scripts::new();
        let id = s.load(&path);
        let a = s.actor(id).unwrap();
        let run = |s: &mut Scripts| s.run(&a, &input(), &HeroIn::default(), 0.0).move_x;
        assert_eq!(run(&mut s), 0.25);
        assert_eq!(s.reload_changed(), 0);
        // Время файла меняется не чаще раза в секунду на некоторых системах: ставим сами.
        let touch = |text: &str, secs: u64| {
            std::fs::write(&path, text).unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(SystemTime::now() + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        touch("function update(me) me.move = -0.5 end", 5);
        assert_eq!(s.reload_changed(), 1);
        assert_eq!(run(&mut s), -0.5);
        touch("function update(me) me.move = end", 10);
        assert_eq!(s.reload_changed(), 1);
        assert_eq!(run(&mut s), -0.5, "сломанная правка — работает прежний");
        assert!(
            s.errors()[0].starts_with("slime.luau:1"),
            "{:?}",
            s.errors()
        );
        assert_eq!(s.reloads, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modules_call_functions_and_send_commands() {
        let mut s = Scripts::new();
        let sink = CommandSink::default();
        s.add_commands("ui", &["close", "log"], &sink);
        s.load_module_text(
            "demo.luau",
            "function new_game(n)\n ui.log(\"новая\", n + 1)\n ui.close()\nend",
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert!(s.has_function("new_game"));
        assert_eq!(s.functions(), ["new_game"]);
        s.call("new_game", &[Value::Int(2)]).unwrap();
        let got = std::mem::take(&mut *sink.lock().unwrap());
        assert_eq!(
            got,
            [
                (
                    "ui.log".to_owned(),
                    vec![Value::Text("новая".into()), Value::Int(3)]
                ),
                ("ui.close".to_owned(), vec![])
            ]
        );
        let e = s.call("old_game", &[]).unwrap_err();
        assert!(e.contains("old_game"), "{e}");
        s.load_module_text("bad.luau", "function f() ui.nope() end");
        let e = s.call("f", &[]).unwrap_err();
        assert!(e.contains("bad.luau"), "{e}");
    }

    #[test]
    fn wait_pauses_update_and_handlers() {
        let mut s = Scripts::new();
        let id = s.load_text(
            "wait.luau",
            r#"
            function update(me, hero, dt)
                me.calls = (me.calls or 0) + 1
                wait(1.0)
                me.after = me.time
            end
            function on_touch(me, hero)
                me.touched = me.time
                wait(0.5)
                me.later = me.time
            end
            "#,
        );
        let a = s.actor(id).unwrap();
        let at = |t: f64| ActorIn { time: t, ..input() };
        let get = |s: &Scripts, k: &str| -> Option<f64> {
            s.lua
                .registry_value::<Table>(&a.me)
                .unwrap()
                .raw_get(k)
                .unwrap()
        };
        let hero = HeroIn::default();
        s.run(&a, &at(0.0), &hero, 0.1);
        s.event(&a, &ScriptEvent::Touch, &hero, 0.0);
        assert_eq!(s.sleeping(), 2);
        for k in 1..=10 {
            s.run(&a, &at(k as f64 * 0.1), &hero, 0.1);
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        // update спал секунду: позвали дважды (в 0 и после пробуждения в 1.0).
        assert_eq!(get(&s, "calls"), Some(2.0));
        assert!((get(&s, "after").unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(get(&s, "touched"), Some(0.0));
        assert!((get(&s, "later").unwrap() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn scene_reads_view_and_queues_commands() {
        let mut s = Scripts::new();
        scene::lock(s.view()).set_items(vec![
            ViewItem {
                id: 7,
                name: "дверь".into(),
                tags: vec!["выход".into()],
                props: [("damage".to_string(), PropValue::Number(2.0))].into(),
                at: [1.0, 2.0],
                door: true,
                ..ViewItem::default()
            },
            ViewItem {
                id: 9,
                name: "ящик".into(),
                body: true,
                ..ViewItem::default()
            },
        ]);
        let id = s.load_text(
            "scene.luau",
            r#"
            function update(me, hero, dt)
                local d = scene.find("дверь")
                me.x_of = d.x
                me.n = #scene.tagged("выход")
                me.dmg = scene.get(d, "damage")
                me.none = scene.find("нет") == nil
                scene.set("дверь", "damage", 0)
                me.dmg2 = scene.get(d, "damage")
                scene.open(d)
                scene.hide("ящик")
                scene.push("ящик", 1, 2)
                scene.signal(d, "привет")
                local ok, e = pcall(scene.open, "ящик")
                me.err = tostring(e)
            end
            "#,
        );
        let a = s.actor(id).unwrap();
        s.set_actor_name(&a, "рычаг", 3);
        s.run(&a, &input(), &HeroIn::default(), 0.1);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let me: Table = s.lua.registry_value(&a.me).unwrap();
        assert_eq!(me.raw_get::<f64>("x_of").unwrap(), 1.0);
        assert_eq!(me.raw_get::<f64>("n").unwrap(), 1.0);
        assert_eq!(me.raw_get::<f64>("dmg").unwrap(), 2.0);
        assert_eq!(me.raw_get::<f64>("dmg2").unwrap(), 0.0);
        assert!(me.raw_get::<bool>("none").unwrap());
        assert!(me.raw_get::<String>("err").unwrap().contains("не дверь"));
        let cmds = scene::lock(s.view()).take_commands();
        assert_eq!(
            cmds,
            [
                SceneCommand::Set {
                    id: 7,
                    key: "damage".into(),
                    value: Some(PropValue::Number(0.0))
                },
                SceneCommand::Door {
                    id: 7,
                    open: Some(true)
                },
                SceneCommand::Show {
                    id: 9,
                    shown: false
                },
                SceneCommand::Push {
                    id: 9,
                    vel: [1.0, 2.0, 0.0]
                },
                SceneCommand::Signal {
                    id: 7,
                    name: "привет".into(),
                    from: "рычаг".into()
                },
            ]
        );
    }
}
