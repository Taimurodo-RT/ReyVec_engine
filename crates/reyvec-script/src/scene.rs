//! Таблица `scene` для скриптов (9.10): найти предмет по имени или метке, прочитать и
//! поменять его свойства, открыть дверь, показать и спрятать, толкнуть тело, подать
//! сигнал другому скрипту.
//!
//! Скрипт не трогает мир сцены напрямую: читает он вид [`SceneView`], который движок
//! обновляет перед шагом скриптов, а всё, что меняет, складывается командами
//! ([`SceneCommand`]) — их выполняет движок после шага. Поэтому функции `scene` можно
//! держать в своих переменных и звать хоть после `wait()`: они живут, пока живёт мир.
//!
//! Предмет в Luau — таблица `{ id, name, x, y }` на момент вызова. Функции принимают её
//! или просто имя предмета строкой.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use mlua::{Lua, Table, Value as Lv};

use crate::PropValue;

/// Предмет сцены, каким его видят скрипты.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewItem {
    /// Номер (сущность мира).
    pub id: u64,
    pub name: String,
    pub tags: Vec<String>,
    pub props: BTreeMap<String, PropValue>,
    /// Где предмет, метры.
    pub at: [f64; 2],
    /// Третья ось (10.4): в 3D-сцене; в 2D — 0.
    pub z: f64,
    /// Есть ли у предмета дверь (`door`), тело физики (`body`), скрипт.
    pub door: bool,
    /// Ездит по пути (`path`, Ил.8в): `scene.go` и `scene.halt`. В объёме — лента и мотор.
    pub rides: bool,
    pub body: bool,
    pub scripted: bool,
    pub hidden: bool,
}

/// Что скрипт просит сделать с предметом `id`.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneCommand {
    /// Поменять свойство (встроенные — `damage`, `burns`, `hidden`, `grab` — действуют
    /// сразу).
    Set {
        id: u64,
        key: String,
        value: Option<PropValue>,
    },
    /// Дверь: открыть (`Some(true)`), закрыть (`Some(false)`) или переключить (`None`).
    Door { id: u64, open: Option<bool> },
    /// Платформа по пути (Ил.8в): поехать (`true`) или встать, где была (`false`).
    Ride { id: u64, run: bool },
    /// Показать или спрятать.
    Show { id: u64, shown: bool },
    /// Толкнуть тело: добавить скорость (в 2D третья ось не действует).
    Push { id: u64, vel: [f64; 3] },
    /// Сигнал скрипту предмета: его `on_signal(me, name, from)`.
    Signal { id: u64, name: String, from: String },
    /// Новое тело образца выброса `name` (`spawn` в файле сцены).
    Spawn {
        name: String,
        at: [f64; 2],
        vel: [f64; 2],
    },
    /// Снаряд (Дм.3, `scene.shoot`): летит прямо со скоростью `vel`, ранит героя
    /// касанием на `damage`, гаснет о твёрдое, о героя или через 3 секунды.
    Shoot {
        at: [f64; 2],
        vel: [f64; 2],
        damage: u32,
    },
    /// То же в объёме (С.6г): место и скорость по трём осям.
    Spawn3 {
        name: String,
        at: [f64; 3],
        vel: [f64; 3],
    },
    /// Клетка сетки блоков в объёме (Кб.8, `scene.place` / `scene.remove`): точка мира и
    /// метка (имя или буква; `None` — убрать). Соседние детали перестраиваются сами.
    Block { at: [f64; 3], label: Option<String> },
    /// Звук и (или) частицы готового отклика `cue`.
    Cue {
        cue: String,
        at: [f64; 2],
        power: f64,
        dir: f64,
        sound: bool,
        burst: bool,
    },
    /// Перейти на другой уровень (Пр.2): файл уровня от папки проекта и имя предмета,
    /// у которого герой появится (пусто — на точке появления уровня).
    Travel { level: String, point: String },
    /// Сменить музыку уровня (Зв.3): файл от папки сцены; `None` — встроенная музыка.
    Music { file: Option<String> },
    /// Сменить акустику места (Зф.1): заготовка (`"cave"`) и поправки чисел; всё `None` —
    /// вернуть акустику из файла уровня.
    Acoustics {
        like: Option<String>,
        echo: Option<f64>,
        room: Option<f64>,
        time: Option<f64>,
        muffle: Option<f64>,
    },
    /// Тряска камеры: размах и длительность.
    Shake { power: f64, time: f64 },
    /// Камера уровня (Кам.1): показывать кадр камерой `name` (`None` — обратно к герою),
    /// переход за `time` секунд (`None` — как записано у камеры).
    Camera {
        name: Option<String>,
        time: Option<f64>,
    },
    /// Открыть главное меню игры (Нв.2): глава новеллы кончилась.
    Menu,
    /// Земля (10.7): выкопать круг (`matter` — `None`) или заполнить его веществом
    /// (`"earth"`, `"stone"`, `"sand"`).
    Dig {
        at: [f64; 2],
        r: f64,
        matter: Option<String>,
    },
    /// Земля 3D (10.17): выкопать шар (`fill` — нет) или насыпать его.
    Dig3 { at: [f64; 3], r: f64, fill: bool },
    /// След на предмете в 3D (Мт.8/9, `scene.hole`, `scene.stain`): точка мира `at` на
    /// предмете `id`, поперечник `size` (м).
    Mark {
        id: u64,
        at: [f64; 3],
        size: f64,
        mark: Mark,
    },
}

/// Что за след ([`SceneCommand::Mark`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Дырка от пули; `cheap` — только тёмный след без выемки.
    Hole { cheap: bool },
    /// Пятно: вид из [`STAIN_KINDS`] и густота 0…1.
    Stain { kind: String, amount: f64 },
}

/// Виды пятен `scene.stain`: кровь, грязь, сажа, вода, подпалина кольцом.
pub const STAIN_KINDS: [&str; 5] = ["blood", "dirt", "soot", "water", "scorch"];

/// Что нашёл луч (`scene.ray`).
#[derive(Clone, Debug, PartialEq)]
pub struct RayHit {
    pub at: [f64; 2],
    pub normal: [f64; 2],
    pub dist: f64,
    /// Предмет, если луч попал в предмет сцены (а не, например, в выброшенное тело).
    pub item: Option<(u64, String)>,
}

/// Луч в мире столкновений: откуда, куда, как далеко.
pub type RayFn = Box<dyn Fn([f64; 2], [f64; 2], f64) -> Option<RayHit> + Send>;

/// Свет ламп в точке (`scene.light`, Жн.18).
pub type LightFn = Box<dyn Fn([f64; 2]) -> f64 + Send>;

/// Что нашёл луч в объёме (`scene.ray` с шестью или семью числами, С.6б).
#[derive(Clone, Debug, PartialEq)]
pub struct Ray3Hit {
    pub at: [f64; 3],
    pub normal: [f64; 3],
    pub dist: f64,
    /// Предмет, если луч попал в предмет сцены с именем.
    pub item: Option<(u64, String)>,
}

/// Луч в объёме: откуда, куда, как далеко.
pub type Ray3Fn = Box<dyn Fn([f64; 3], [f64; 3], f64) -> Option<Ray3Hit> + Send>;

/// Вид сцены для скриптов и очередь их команд.
#[derive(Default)]
pub struct SceneView {
    items: Vec<ViewItem>,
    by_id: HashMap<u64, usize>,
    by_name: HashMap<String, Vec<usize>>,
    /// Команды скриптов за шаг (забирает движок, [`Self::take_commands`]).
    commands: Vec<SceneCommand>,
    /// Имя предмета, чей скрипт сейчас идёт (для `from` у сигнала).
    pub(crate) current: String,
    /// Имена образцов выброса и откликов (для проверки в `scene.spawn` и `scene.sound`).
    pub spawners: Vec<String>,
    pub cues: Vec<&'static str>,
    /// Расширения файлов звука, которые играет игра (Зв.1): `scene.sound("a.wav", …)`.
    pub sound_files: &'static [&'static str],
    /// Луч: ставит движок перед шагом скриптов.
    pub ray: Option<RayFn>,
    /// Свет ламп в точке (Жн.18): ставит движок перед шагом скриптов.
    pub light: Option<LightFn>,
    /// Луч в объёме (С.6б): ставит 3D-сцена на время шага своих скриптов.
    pub ray3: Option<Ray3Fn>,
    /// Скрипты объёма (С.6г): `scene.spawn` берёт место и скорость по трём осям.
    pub volume: bool,
    /// Ввод игрока (9.13в) для `input.*`: какие действия есть (свои действия игры и
    /// встроенные), какие зажаты и какие нажаты с прошлого шага. Ставит движок.
    pub input: InputView,
}

/// Ввод игрока для скриптов (9.13в).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputView {
    pub actions: Vec<String>,
    pub held: Vec<String>,
    pub pressed: Vec<String>,
}

impl std::fmt::Debug for SceneView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneView")
            .field("items", &self.items.len())
            .field("commands", &self.commands)
            .finish_non_exhaustive()
    }
}

/// Общий вид: его держат функции `scene` и движок.
pub type SharedView = Arc<Mutex<SceneView>>;

impl SceneView {
    /// Задаёт все предметы заново (при сборке мира).
    pub fn set_items(&mut self, items: Vec<ViewItem>) {
        self.by_id.clear();
        self.by_name.clear();
        for (i, it) in items.iter().enumerate() {
            self.by_id.insert(it.id, i);
            self.by_name.entry(it.name.clone()).or_default().push(i);
        }
        self.items = items;
    }

    /// Предмет по номеру.
    pub fn item_mut(&mut self, id: u64) -> Option<&mut ViewItem> {
        let i = *self.by_id.get(&id)?;
        self.items.get_mut(i)
    }

    pub fn item(&self, id: u64) -> Option<&ViewItem> {
        self.items.get(*self.by_id.get(&id)?)
    }

    /// Все предметы (движок обновляет места).
    pub fn items_mut(&mut self) -> &mut [ViewItem] {
        &mut self.items
    }

    /// Команды скриптов с прошлого раза.
    pub fn take_commands(&mut self) -> Vec<SceneCommand> {
        std::mem::take(&mut self.commands)
    }

    fn by_name(&self, name: &str) -> Option<&ViewItem> {
        self.by_name.get(name)?.first().map(|&i| &self.items[i])
    }

    fn tagged(&self, tag: &str) -> Vec<&ViewItem> {
        self.items
            .iter()
            .filter(|it| it.tags.iter().any(|t| t == tag))
            .collect()
    }
}

/// Блокировка вида (отравленная тоже годится: в нём только данные).
pub(crate) fn lock(v: &SharedView) -> std::sync::MutexGuard<'_, SceneView> {
    v.lock().unwrap_or_else(|e| e.into_inner())
}

/// Функции таблицы `scene` (прежнее имя; описаны в каталоге, [`crate::catalog::SCENE`]).
pub const SCENE_FUNCS: &[crate::catalog::Func] = crate::catalog::SCENE;

fn err(lua: &Lua, text: String) -> mlua::Error {
    let _ = lua;
    mlua::Error::runtime(text)
}

fn item_table(lua: &Lua, it: &ViewItem) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set("id", it.id as f64)?;
    t.raw_set("name", it.name.as_str())?;
    t.raw_set("x", it.at[0])?;
    t.raw_set("y", it.at[1])?;
    t.raw_set("z", it.z)?;
    Ok(t)
}

/// Номер предмета из аргумента: таблица с `id` или имя.
fn target(lua: &Lua, view: &SceneView, func: &str, v: &Lv) -> mlua::Result<u64> {
    match v {
        Lv::Table(t) => {
            let id: Option<f64> = t.raw_get("id")?;
            let id = id.ok_or_else(|| err(lua, format!("scene.{func}: у таблицы нет id")))?;
            Ok(id as u64)
        }
        Lv::String(s) => {
            let name = s.to_string_lossy();
            view.by_name(&name)
                .map(|it| it.id)
                .ok_or_else(|| err(lua, format!("scene.{func}: нет предмета «{name}»")))
        }
        other => Err(err(
            lua,
            format!(
                "scene.{func}: нужен предмет (из scene.find) или имя, а здесь {}",
                other.type_name()
            ),
        )),
    }
}

fn prop_of(lua: &Lua, func: &str, v: Lv) -> mlua::Result<Option<PropValue>> {
    Ok(match v {
        Lv::Nil => None,
        Lv::Boolean(b) => Some(PropValue::Flag(b)),
        Lv::Integer(i) => Some(PropValue::Number(i as f64)),
        Lv::Number(n) => Some(PropValue::Number(n)),
        Lv::String(s) => Some(PropValue::Text(s.to_string_lossy())),
        other => {
            return Err(err(
                lua,
                format!(
                    "scene.{func}: свойство — да/нет, число или строка, а здесь {}",
                    other.type_name()
                ),
            ));
        }
    })
}

pub(crate) fn prop_to_lua(lua: &Lua, v: &PropValue) -> mlua::Result<Lv> {
    Ok(match v {
        PropValue::Flag(b) => Lv::Boolean(*b),
        PropValue::Number(n) => Lv::Number(*n),
        PropValue::Text(t) => Lv::String(lua.create_string(t)?),
    })
}

/// Ставит таблицу `scene` в общие имена Luau.
pub(crate) fn install(lua: &Lua, view: &SharedView) -> mlua::Result<()> {
    let scene = lua.create_table()?;
    let v = Arc::clone(view);
    scene.set(
        "find",
        lua.create_function(move |lua, name: String| {
            let view = lock(&v);
            match view.by_name(&name) {
                Some(it) => Ok(Lv::Table(item_table(lua, it)?)),
                None => Ok(Lv::Nil),
            }
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "light",
        lua.create_function(move |_, (x, y): (f64, f64)| {
            let view = lock(&v);
            Ok(view.light.as_ref().map_or(0.0, |f| f([x, y])))
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "tagged",
        lua.create_function(move |lua, tag: String| {
            let view = lock(&v);
            let list = lua.create_table()?;
            for (i, it) in view.tagged(&tag).into_iter().enumerate() {
                list.raw_set(i + 1, item_table(lua, it)?)?;
            }
            Ok(list)
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "get",
        lua.create_function(move |lua, (it, key): (Lv, String)| {
            let view = lock(&v);
            let id = target(lua, &view, "get", &it)?;
            match view.item(id).and_then(|it| it.props.get(&key)) {
                Some(p) => prop_to_lua(lua, p),
                None => Ok(Lv::Nil),
            }
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "set",
        lua.create_function(move |lua, (it, key, value): (Lv, String, Lv)| {
            let mut view = lock(&v);
            let id = target(lua, &view, "set", &it)?;
            let value = prop_of(lua, "set", value)?;
            if let Some(it) = view.item_mut(id) {
                match &value {
                    Some(p) => {
                        it.props.insert(key.clone(), p.clone());
                    }
                    None => {
                        it.props.remove(&key);
                    }
                }
            }
            view.commands.push(SceneCommand::Set { id, key, value });
            Ok(())
        })?,
    )?;
    for (func, open) in [
        ("open", Some(true)),
        ("close", Some(false)),
        ("toggle", None),
    ] {
        let v = Arc::clone(view);
        scene.set(
            func,
            lua.create_function(move |lua, it: Lv| {
                let mut view = lock(&v);
                let id = target(lua, &view, func, &it)?;
                let item = view.item(id);
                if !item.is_some_and(|i| i.door) {
                    let name = item.map_or(String::new(), |i| i.name.clone());
                    return Err(err(
                        lua,
                        format!("scene.{func}: «{name}» — не дверь (нет door)"),
                    ));
                }
                view.commands.push(SceneCommand::Door { id, open });
                Ok(())
            })?,
        )?;
    }
    for (func, run) in [("go", true), ("halt", false)] {
        let v = Arc::clone(view);
        scene.set(
            func,
            lua.create_function(move |lua, it: Lv| {
                let mut view = lock(&v);
                let id = target(lua, &view, func, &it)?;
                let item = view.item(id);
                if !item.is_some_and(|i| i.rides) {
                    let name = item.map_or(String::new(), |i| i.name.clone());
                    return Err(err(
                        lua,
                        format!("scene.{func}: «{name}» не ездит по пути (нет path)"),
                    ));
                }
                view.commands.push(SceneCommand::Ride { id, run });
                Ok(())
            })?,
        )?;
    }
    for (func, shown) in [("show", true), ("hide", false)] {
        let v = Arc::clone(view);
        scene.set(
            func,
            lua.create_function(move |lua, it: Lv| {
                let mut view = lock(&v);
                let id = target(lua, &view, func, &it)?;
                if let Some(it) = view.item_mut(id) {
                    it.hidden = !shown;
                }
                view.commands.push(SceneCommand::Show { id, shown });
                Ok(())
            })?,
        )?;
    }
    let v = Arc::clone(view);
    scene.set(
        "push",
        lua.create_function(move |lua, (it, vx, vy, vz): (Lv, f64, f64, Option<f64>)| {
            let vz = vz.unwrap_or(0.0);
            let mut view = lock(&v);
            let id = target(lua, &view, "push", &it)?;
            let item = view.item(id);
            if !item.is_some_and(|i| i.body) {
                let name = item.map_or(String::new(), |i| i.name.clone());
                return Err(err(
                    lua,
                    format!("scene.push: у «{name}» нет тела физики (body)"),
                ));
            }
            if !(vx.is_finite() && vy.is_finite() && vz.is_finite()) {
                return Err(err(lua, "scene.push: скорость — числа".into()));
            }
            view.commands.push(SceneCommand::Push {
                id,
                vel: [vx, vy, vz],
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "signal",
        lua.create_function(move |lua, (it, name): (Lv, String)| {
            let mut view = lock(&v);
            let id = target(lua, &view, "signal", &it)?;
            let from = view.current.clone();
            view.commands.push(SceneCommand::Signal { id, name, from });
            Ok(())
        })?,
    )?;
    // Блоки (Кб.8): метка в клетку сетки блоков под точкой мира — детали (стыки,
    // перила, бордюр) сетка разложит заново.
    let v = Arc::clone(view);
    scene.set(
        "place",
        lua.create_function(move |lua, (label, x, y, z): (String, f64, f64, f64)| {
            let mut view = lock(&v);
            if !view.volume {
                return Err(err(
                    lua,
                    "scene.place — только в уровне 3D с блоками".into(),
                ));
            }
            if ![x, y, z].iter().all(|n| n.is_finite()) {
                return Err(err(lua, "scene.place: место — числа".into()));
            }
            view.commands.push(SceneCommand::Block {
                at: [x, y, z],
                label: Some(label),
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "remove",
        lua.create_function(move |lua, (x, y, z): (f64, f64, f64)| {
            let mut view = lock(&v);
            if !view.volume {
                return Err(err(
                    lua,
                    "scene.remove — только в уровне 3D с блоками".into(),
                ));
            }
            if ![x, y, z].iter().all(|n| n.is_finite()) {
                return Err(err(lua, "scene.remove: место — числа".into()));
            }
            view.commands.push(SceneCommand::Block {
                at: [x, y, z],
                label: None,
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "spawn",
        lua.create_function(
            move |lua, (name, rest): (String, mlua::Variadic<f64>)| {
                let mut view = lock(&v);
                if !view.spawners.contains(&name) {
                    return Err(err(
                        lua,
                        format!("scene.spawn: нет образца «{name}» (предмета с body и spawn)"),
                    ));
                }
                if !rest.iter().all(|n| n.is_finite()) {
                    return Err(err(lua, "scene.spawn: место и скорость — числа".into()));
                }
                // В объёме (С.6г): x, y, z и, если надо, vx, vy, vz.
                if view.volume {
                    let (at, vel) = match rest.as_slice() {
                        [x, y, z] => ([*x, *y, *z], [0.0; 3]),
                        [x, y, z, vx, vy, vz] => ([*x, *y, *z], [*vx, *vy, *vz]),
                        _ => {
                            return Err(err(
                                lua,
                                "scene.spawn в 3D: (\"образец\", x, y, z) или (\"образец\", x, y, z, vx, vy, vz)".into(),
                            ));
                        }
                    };
                    view.commands.push(SceneCommand::Spawn3 { name, at, vel });
                    return Ok(());
                }
                let (x, y, vx, vy) = match rest.as_slice() {
                    [x, y] => (*x, *y, None, None),
                    [x, y, vx] => (*x, *y, Some(*vx), None),
                    [x, y, vx, vy] => (*x, *y, Some(*vx), Some(*vy)),
                    _ => {
                        return Err(err(
                            lua,
                            "scene.spawn: (\"образец\", x, y, vx, vy)".into(),
                        ));
                    }
                };
                let (vx, vy) = (vx.unwrap_or(0.0), vy.unwrap_or(0.0));
                if ![x, y, vx, vy].iter().all(|n| n.is_finite()) {
                    return Err(err(lua, "scene.spawn: место и скорость — числа".into()));
                }
                view.commands.push(SceneCommand::Spawn {
                    name,
                    at: [x, y],
                    vel: [vx, vy],
                });
                Ok(())
            },
        )?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "shoot",
        lua.create_function(
            move |lua, (x, y, vx, vy, damage): (f64, f64, f64, f64, Option<f64>)| {
                let mut view = lock(&v);
                if view.volume {
                    return Err(err(lua, "scene.shoot: только в 2D-сцене".into()));
                }
                if ![x, y, vx, vy].iter().all(|n| n.is_finite()) {
                    return Err(err(lua, "scene.shoot: место и скорость — числа".into()));
                }
                let damage = damage.unwrap_or(1.0);
                if !damage.is_finite() {
                    return Err(err(lua, "scene.shoot: урон — число".into()));
                }
                view.commands.push(SceneCommand::Shoot {
                    at: [x, y],
                    vel: [vx, vy],
                    damage: damage.round().clamp(0.0, 100.0) as u32,
                });
                Ok(())
            },
        )?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "dig",
        lua.create_function(move |lua, (x, y, a, b): (f64, f64, f64, Option<f64>)| {
            // Четыре числа — 3D: место (x, y, z) и радиус.
            let (at, r) = match b {
                Some(r) => (vec![x, y, a], r),
                None => (vec![x, y], a),
            };
            if !at.iter().chain([&r]).all(|n| n.is_finite()) || r <= 0.0 {
                return Err(err(lua, "scene.dig: место — числа, радиус больше 0".into()));
            }
            lock(&v).commands.push(match at[..] {
                [x, y, z] => SceneCommand::Dig3 {
                    at: [x, y, z],
                    r,
                    fill: false,
                },
                _ => SceneCommand::Dig {
                    at: [x, y],
                    r,
                    matter: None,
                },
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "hole",
        lua.create_function(
            move |lua, (it, x, y, z, size, cheap): (Lv, f64, f64, f64, f64, Option<bool>)| {
                let view = &mut *lock(&v);
                let id = target(lua, view, "hole", &it)?;
                if ![x, y, z, size].iter().all(|n| n.is_finite()) || size <= 0.0 {
                    return Err(err(
                        lua,
                        "scene.hole: место — числа, размер больше 0".into(),
                    ));
                }
                view.commands.push(SceneCommand::Mark {
                    id,
                    at: [x, y, z],
                    size,
                    mark: Mark::Hole {
                        cheap: cheap.unwrap_or(false),
                    },
                });
                Ok(())
            },
        )?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "stain",
        lua.create_function(
            move |lua,
                  (it, x, y, z, size, kind, amount): (
                Lv,
                f64,
                f64,
                f64,
                f64,
                Option<String>,
                Option<f64>,
            )| {
                let view = &mut *lock(&v);
                let id = target(lua, view, "stain", &it)?;
                if ![x, y, z, size].iter().all(|n| n.is_finite()) || size <= 0.0 {
                    return Err(err(
                        lua,
                        "scene.stain: место — числа, размер больше 0".into(),
                    ));
                }
                let kind = kind.unwrap_or_else(|| "blood".into());
                if !STAIN_KINDS.contains(&kind.as_str()) {
                    return Err(err(
                        lua,
                        format!(
                            "scene.stain: пятна «{kind}» нет; есть: {}",
                            STAIN_KINDS.join(", ")
                        ),
                    ));
                }
                let amount = amount.unwrap_or(1.0);
                if !amount.is_finite() {
                    return Err(err(lua, "scene.stain: густота — число".into()));
                }
                view.commands.push(SceneCommand::Mark {
                    id,
                    at: [x, y, z],
                    size,
                    mark: Mark::Stain {
                        kind,
                        amount: amount.clamp(0.0, 1.0),
                    },
                });
                Ok(())
            },
        )?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "fill",
        lua.create_function(move |lua, (x, y, a, b): (f64, f64, f64, Lv)| {
            // Число четвёртым — 3D: место (x, y, z) и радиус.
            let number = match b {
                Lv::Number(n) => Some(n),
                Lv::Integer(i) => Some(i as f64),
                _ => None,
            };
            if let Some(r) = number {
                if ![x, y, a, r].iter().all(|n| n.is_finite()) || r <= 0.0 {
                    return Err(err(
                        lua,
                        "scene.fill: место — числа, радиус больше 0".into(),
                    ));
                }
                lock(&v).commands.push(SceneCommand::Dig3 {
                    at: [x, y, a],
                    r,
                    fill: true,
                });
                return Ok(());
            }
            let r = a;
            let matter = match b {
                Lv::Nil => None,
                Lv::String(s) => Some(s.to_str()?.to_string()),
                _ => {
                    return Err(err(
                        lua,
                        "scene.fill: четвёртое — вещество строкой (2D) или радиус (3D)".into(),
                    ));
                }
            };
            if ![x, y, r].iter().all(|n| n.is_finite()) || r <= 0.0 {
                return Err(err(
                    lua,
                    "scene.fill: место — числа, радиус больше 0".into(),
                ));
            }
            let matter = matter.unwrap_or_else(|| "earth".into());
            if !["earth", "stone", "sand"].contains(&matter.as_str()) {
                return Err(err(
                    lua,
                    format!("scene.fill: вещество «{matter}» — бывают earth, stone, sand"),
                ));
            }
            lock(&v).commands.push(SceneCommand::Dig {
                at: [x, y],
                r,
                matter: Some(matter),
            });
            Ok(())
        })?,
    )?;
    for (func, sound, burst) in [("sound", true, false), ("burst", false, true)] {
        let v = Arc::clone(view);
        scene.set(
            func,
            lua.create_function(
                move |lua, (cue, x, y, power, dir): (String, f64, f64, Option<f64>, Option<f64>)| {
                    let mut view = lock(&v);
                    // Звук бывает ещё и из файла (Зв.1): «sounds/clack.wav».
                    let file = sound
                        && cue.rsplit_once('.').is_some_and(|(_, e)| {
                            view.sound_files.iter().any(|x| e.eq_ignore_ascii_case(x))
                        });
                    if !file && !view.cues.contains(&cue.as_str()) {
                        let files = if sound {
                            " или файл звука (.wav, .ogg) от папки сцены"
                        } else {
                            ""
                        };
                        return Err(err(
                            lua,
                            format!(
                                "scene.{func}: нет отклика «{cue}», есть: {}{files}",
                                view.cues.join(", ")
                            ),
                        ));
                    }
                    let power = power.unwrap_or(1.0);
                    let dir = dir.unwrap_or(0.0);
                    if ![x, y, power, dir].iter().all(|n| n.is_finite()) {
                        return Err(err(lua, format!("scene.{func}: нужны числа")));
                    }
                    view.commands.push(SceneCommand::Cue {
                        cue,
                        at: [x, y],
                        power: power.clamp(0.0, 2.0),
                        dir: dir.clamp(-1.0, 1.0),
                        sound,
                        burst,
                    });
                    Ok(())
                },
            )?,
        )?;
    }
    let v = Arc::clone(view);
    scene.set(
        "travel",
        lua.create_function(move |lua, (level, point): (String, Option<String>)| {
            if level.trim().is_empty() {
                return Err(err(
                    lua,
                    "scene.travel: нужен файл уровня, например \"scenes/next.rscene\"".into(),
                ));
            }
            lock(&v).commands.push(SceneCommand::Travel {
                level: level.trim().to_owned(),
                point: point.unwrap_or_default().trim().to_owned(),
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "music",
        lua.create_function(move |_, file: Option<String>| {
            lock(&v).commands.push(SceneCommand::Music {
                file: file.filter(|f| !f.trim().is_empty()),
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "acoustics",
        lua.create_function(
            move |_, (like, tune): (Option<String>, Option<mlua::Table>)| {
                let num = |key: &str| -> mlua::Result<Option<f64>> {
                    match &tune {
                        Some(t) => t.get::<Option<f64>>(key),
                        None => Ok(None),
                    }
                };
                let command = SceneCommand::Acoustics {
                    like: like.filter(|n| !n.trim().is_empty()),
                    echo: num("echo")?,
                    room: num("room")?,
                    time: num("time")?,
                    muffle: num("muffle")?,
                };
                lock(&v).commands.push(command);
                Ok(())
            },
        )?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "menu",
        lua.create_function(move |_, ()| {
            lock(&v).commands.push(SceneCommand::Menu);
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "shake",
        lua.create_function(move |lua, (power, time): (f64, Option<f64>)| {
            let time = time.unwrap_or(0.3);
            if !(power.is_finite() && time.is_finite()) {
                return Err(err(lua, "scene.shake: нужны числа".into()));
            }
            lock(&v).commands.push(SceneCommand::Shake {
                power: power.clamp(0.0, 0.2),
                time: time.clamp(0.0, 3.0),
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "camera",
        lua.create_function(move |lua, (name, time): (Option<String>, Option<f64>)| {
            if time.is_some_and(|t| !t.is_finite()) {
                return Err(err(lua, "scene.camera: время — число секунд".into()));
            }
            let name = name.filter(|n| !n.is_empty());
            lock(&v).commands.push(SceneCommand::Camera {
                name,
                time: time.map(|t| t.clamp(0.0, 10.0)),
            });
            Ok(())
        })?,
    )?;
    let v = Arc::clone(view);
    scene.set(
        "ray",
        lua.create_function(move |lua, args: mlua::Variadic<f64>| {
            let view = lock(&v);
            let length = |len: Option<&f64>| len.copied().unwrap_or(10.0).clamp(0.0, 100.0);
            // Шесть или семь чисел — луч в объёме (x, y, z, dx, dy, dz, длина).
            if let [x, y, z, dx, dy, dz, rest @ ..] = args.as_slice() {
                let Some(ray) = view.ray3.as_ref() else {
                    return Ok(Lv::Nil);
                };
                let Some(hit) = ray([*x, *y, *z], [*dx, *dy, *dz], length(rest.first())) else {
                    return Ok(Lv::Nil);
                };
                let t = lua.create_table()?;
                for (k, v) in ["x", "y", "z"].iter().zip(hit.at) {
                    t.raw_set(*k, v)?;
                }
                for (k, v) in ["nx", "ny", "nz"].iter().zip(hit.normal) {
                    t.raw_set(*k, v)?;
                }
                t.raw_set("dist", hit.dist)?;
                if let Some((id, name)) = hit.item {
                    t.raw_set("id", id as f64)?;
                    t.raw_set("name", name)?;
                }
                return Ok(Lv::Table(t));
            }
            let [x, y, dx, dy, rest @ ..] = args.as_slice() else {
                return Err(mlua::Error::runtime(
                    "scene.ray(x, y, dx, dy, длина) или scene.ray(x, y, z, dx, dy, dz, длина)",
                ));
            };
            let Some(ray) = view.ray.as_ref() else {
                return Ok(Lv::Nil);
            };
            let Some(hit) = ray([*x, *y], [*dx, *dy], length(rest.first())) else {
                return Ok(Lv::Nil);
            };
            let t = lua.create_table()?;
            t.raw_set("x", hit.at[0])?;
            t.raw_set("y", hit.at[1])?;
            t.raw_set("nx", hit.normal[0])?;
            t.raw_set("ny", hit.normal[1])?;
            t.raw_set("dist", hit.dist)?;
            if let Some((id, name)) = hit.item {
                t.raw_set("id", id as f64)?;
                t.raw_set("name", name)?;
            }
            Ok(Lv::Table(t))
        })?,
    )?;
    scene.set_readonly(true);
    lua.globals().raw_set("scene", scene)?;
    install_input(lua, view)
}

/// `input.held("фонарь")`, `input.pressed("фонарь")` (9.13в): зажато ли действие
/// игрока и нажато ли оно с прошлого шага. Имя — из `actions` файла сцены или встроенное
/// («влево», «прыжок», «удар»…). Чужое имя — ошибка с подсказкой.
fn install_input(lua: &Lua, view: &SharedView) -> mlua::Result<()> {
    let input = lua.create_table()?;
    for (what, pressed) in [("held", false), ("pressed", true)] {
        let v = Arc::clone(view);
        input.set(
            what,
            lua.create_function(move |_, name: String| {
                let view = lock(&v);
                let i = &view.input;
                if !i.actions.contains(&name) {
                    return Err(mlua::Error::runtime(format!(
                        "input.{what}: действия «{name}» нет; есть: {}",
                        i.actions.join(", ")
                    )));
                }
                let list = if pressed { &i.pressed } else { &i.held };
                Ok(list.contains(&name))
            })?,
        )?;
    }
    input.set_readonly(true);
    lua.globals().raw_set("input", input)
}
