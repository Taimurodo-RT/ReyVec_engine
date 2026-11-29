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
    /// Есть ли у предмета дверь (`door`), тело физики (`body`), скрипт.
    pub door: bool,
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
    /// Показать или спрятать.
    Show { id: u64, shown: bool },
    /// Толкнуть тело: добавить скорость.
    Push { id: u64, vel: [f64; 2] },
    /// Сигнал скрипту предмета: его `on_signal(me, name, from)`.
    Signal { id: u64, name: String, from: String },
}

/// Вид сцены для скриптов и очередь их команд.
#[derive(Debug, Default)]
pub struct SceneView {
    items: Vec<ViewItem>,
    by_id: HashMap<u64, usize>,
    by_name: HashMap<String, Vec<usize>>,
    /// Команды скриптов за шаг (забирает движок, [`Self::take_commands`]).
    commands: Vec<SceneCommand>,
    /// Имя предмета, чей скрипт сейчас идёт (для `from` у сигнала).
    pub(crate) current: String,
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

/// Имена функций таблицы `scene` (подсказки редактора).
pub const SCENE_FUNCS: &[(&str, &str)] = &[
    (
        "find",
        "scene.find(\"имя\") — предмет { id, name, x, y } или nil",
    ),
    (
        "tagged",
        "scene.tagged(\"метка\") — список предметов с меткой",
    ),
    (
        "get",
        "scene.get(предмет, \"свойство\") — значение свойства или nil",
    ),
    (
        "set",
        "scene.set(предмет, \"свойство\", значение) — damage, burns, hidden, grab действуют сразу",
    ),
    ("open", "scene.open(дверь)"),
    ("close", "scene.close(дверь)"),
    ("toggle", "scene.toggle(дверь)"),
    ("show", "scene.show(предмет)"),
    ("hide", "scene.hide(предмет): не виден и не твёрдый"),
    (
        "push",
        "scene.push(тело, vx, vy) — толкнуть: добавить скорость",
    ),
    (
        "signal",
        "scene.signal(предмет, \"имя\") — его скрипту on_signal(me, имя, от кого)",
    ),
];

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
        lua.create_function(move |lua, (it, vx, vy): (Lv, f64, f64)| {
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
            if !(vx.is_finite() && vy.is_finite()) {
                return Err(err(lua, "scene.push: скорость — числа".into()));
            }
            view.commands.push(SceneCommand::Push { id, vel: [vx, vy] });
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
    scene.set_readonly(true);
    lua.globals().raw_set("scene", scene)
}
