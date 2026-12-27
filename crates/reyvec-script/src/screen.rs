//! Скрипты экранов (ЛЭ.2, план «Логика экранов»): файл логики из `script("…")` в `head`
//! экрана `.rui`. Экран сообщает события блоков с `.id` (`reyvec_ui::ScreenEvent`),
//! скрипт отвечает обработчиками и пишет данные `screen.*`, которые экран показывает.
//!
//! - Обработчики: `ui.on_open("Shop", f)`, `ui.on_close("Shop", f)`,
//!   `ui.on_click("buy", function(row) … end)`, `ui.on_change("music", function(value, row))`,
//!   `ui.on_submit("promo", function(text, row))` (поле шлёт и `on_change` на каждую букву, Вт.15), `ui.on_drop("slot", function(what, row))`,
//!   `ui.on_hover("card", function(row))`, `ui.on_leave("card", function(row))` — мышь
//!   пришла на блок и ушла (Вз.7), `ui.on_hold("charge", function(row))` — блок держат
//!   нажатым дольше 0,5 с. `ui.on_key("up", function(key))` — нажата клавиша (Вт.1):
//!   `up`, `space`, `w`… по месту на клавиатуре; `ui.on_key("*", f)` — любая, без своего
//!   обработчика (имя — в `key`). Пока пишут в поле, клавиши его.
//!   Номер строки `for` — с 1, как индексы Luau (`screen.items[row]`); вне списка `nil`.
//! - Данные экрана: `screen.coins = 5`, `screen.items = { {name = "Меч", price = 3}, … }`.
//!   Список разворачивается в `screen.items.count` и `screen.items.0.name` (строки экрана
//!   с 0); новый список сначала стирает старый целиком. В записи списка — да/нет,
//!   числа, строки и (Вт.14) вложенные списки и записи: `{title = "Игра", links = {…}}`
//!   даёт `screen.footer.0.links.count`. Читается то, что скрипт записал.
//! - Данные игры только для чтения: `ui.get("game.hero.coins")`. Менять игру — командами
//!   (`game.*`), их выполняет игра.
//! - Порядок при смене экрана: `on_close` прежнего видит его `screen.*`, потом хозяин
//!   стирает `screen.*`, потом `on_open` нового.
//! - Каждый обработчик — свой поток Luau с тем же пределом работы, что у предметов;
//!   `wait()` усыпляет его до времени хозяина ([`Scripts::screen_wake`]). Упавший
//!   обработчик выключается до правки файла; ошибка называет файл, экран или блок.
//! - Правка файла: обработчики собираются заново при повторном запуске верха файла,
//!   уснувшие потоки прежней версии бросаются, `screen.*` остаётся.
//! - Смена экрана (`Opened`) бросает уснувшие обработчики: они не пишут в данные
//!   нового экрана и не зовут команды за закрытый.
//! - Одно поле одной строки меняется на месте (Вт.14): `screen.items[1].price = 5`.
//!   Сам список (`table.insert`, `screen.items[3] = …`) и вложенные списки заморожены —
//!   ошибка с подсказкой перезаписать список целиком. `pairs(row)` у строки пуст:
//!   поля обходит `for k, v in row do`.
//! - Обработчики блоков ключуются только по `.id`: одинаковый `.id` на двух экранах
//!   одного файла — один обработчик.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mlua::{Function, Lua, Table, Value as Lv};
use reyvec_story::Value;

use crate::{Actor, ScriptFile, ScriptId, Scripts};

/// Какие обработчики бывают: имя в `ui.on_*` и ключ таблицы обработчиков файла.
pub const SCREEN_HANDLERS: &[&str] = &[
    "open", "close", "click", "change", "submit", "drop", "hover", "leave", "hold", "key",
];

/// Наибольшая длина списка в `screen.*`: опечатка не повесит экран.
pub const MAX_LIST: usize = 10_000;

/// Запись скрипта в данные экрана, по порядку.
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenWrite {
    /// Значение по полному пути (`screen.items.0.name`).
    Set(String, Value),
    /// Стереть путь и всё под ним (`screen.items` и `screen.items.*`).
    Clear(String),
}

/// Данные экрана, общие для скрипта и хозяина.
#[derive(Debug, Default)]
pub struct ScreenData {
    /// Данные игры для `ui.get` (кладёт хозяин), полные пути.
    pub game: BTreeMap<String, Value>,
    /// Что скрипт записал с прошлого раза; забирает хозяин.
    pub writes: Vec<ScreenWrite>,
}

pub type SharedScreen = Arc<Mutex<ScreenData>>;

pub fn lock(s: &SharedScreen) -> MutexGuard<'_, ScreenData> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Событие экрана для обработчика.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenCall {
    /// Одно из [`SCREEN_HANDLERS`].
    pub kind: &'static str,
    /// Имя экрана (`open`, `close`) или `.id` блока.
    pub key: String,
    /// Строка `for` с 0 (в Luau уходит с 1).
    pub row: Option<usize>,
    /// Значение перемены, текст поля, что бросили.
    pub value: Option<Value>,
}

impl Scripts {
    /// Скрипт экрана: файл `.luau` или `.rlogic` как набор функций, с `ui.on_*` и
    /// таблицей `screen`. Один и тот же файл — один раз.
    pub fn load_screen(&mut self, path: &std::path::Path) -> ScriptId {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            return ScriptId(i);
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        self.files
            .push(ScriptFile::new(path.to_path_buf(), name, true, true));
        let i = self.files.len() - 1;
        self.compile(i);
        ScriptId(i)
    }

    /// Как [`Self::load_screen`], но из текста (тесты, встроенные примеры).
    pub fn load_screen_text(&mut self, name: &str, source: &str) -> ScriptId {
        self.files
            .push(ScriptFile::new(Default::default(), name.into(), true, true));
        let i = self.files.len() - 1;
        self.compile_source(i, source);
        ScriptId(i)
    }

    /// Данные экрана: что записал скрипт и что читает `ui.get`.
    pub fn screen_data(&self) -> &SharedScreen {
        &self.screen
    }

    /// Есть ли у скрипта обработчик (для проверок и подсказок).
    pub fn has_screen_handler(&self, script: ScriptId, kind: &str, key: &str) -> bool {
        self.screen_handler(script.0, kind, key).is_some()
    }

    /// Все обработчики скрипта экрана: вид (`click`, `open`…) и имя, по порядку вида и
    /// имени. Для проверки имён против блоков `.id(…)` (ЛЭ.7).
    pub fn screen_handlers(&self, script: ScriptId) -> Vec<(&'static str, String)> {
        let Some(t) = self.files.get(script.0).and_then(|f| f.handlers.as_ref()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for kind in SCREEN_HANDLERS {
            let Ok(by_key) = t.raw_get::<Table>(*kind) else {
                continue;
            };
            for (key, _) in by_key.pairs::<String, Function>().flatten() {
                out.push((*kind, key));
            }
        }
        out.sort();
        out
    }

    fn screen_handler(&self, file: usize, kind: &str, key: &str) -> Option<Function> {
        let t = self.files.get(file)?.handlers.as_ref()?;
        let by_key: Table = t.raw_get(kind).ok()?;
        by_key.raw_get::<Option<Function>>(key).ok().flatten()
    }

    /// Событие экрана: обработчик, если он есть. `now` — часы хозяина (секунды): по ним
    /// просыпаются уснувшие в `wait()`. Ошибка выключает этот обработчик до правки файла.
    pub fn screen_event(&mut self, actor: &Actor, call: &ScreenCall, now: f64) {
        let i = actor.script.0;
        let fun = self.screen_handler(i, call.kind, &call.key).or_else(|| {
            (call.kind == "key")
                .then(|| self.screen_handler(i, "key", "*"))
                .flatten()
        });
        let Some(fun) = fun else {
            return;
        };
        let result = (|| -> mlua::Result<()> {
            let thread = self.lua.create_thread(fun)?;
            let row = match call.row {
                Some(r) => Lv::Integer(r as i64 + 1),
                None => Lv::Nil,
            };
            let value = match &call.value {
                Some(v) => crate::story::to_lua(&self.lua, v)?,
                None => Lv::Nil,
            };
            match call.kind {
                "open" | "close" => self.resume(actor, i, thread, (), now, false),
                "click" => self.resume(actor, i, thread, row, now, false),
                _ => self.resume(actor, i, thread, (value, row), now, false),
            }
        })();
        if let Err(e) = result {
            let what = match call.kind {
                "open" | "close" => format!("экран {}", call.key),
                _ => call.key.clone(),
            };
            let mut text = self.file_error(i, &e);
            if text.contains("readonly") {
                text.push_str(" (список в screen меняется целиком: screen.items = { … })");
            }
            let text = match text.split_once(": ") {
                Some((file, rest)) => format!("{file}, {what}: {rest}"),
                None => format!("{what}: {text}"),
            };
            tracing::warn!("скрипт экрана: {text}");
            // Сломанный обработчик молчит до правки файла: иначе ошибка на каждом нажатии.
            if let Some(t) = self.files[i].handlers.as_ref()
                && let Ok(by_key) = t.raw_get::<Table>(call.kind)
            {
                let _ = by_key.raw_set(call.key.as_str(), Lv::Nil);
            }
            self.files[i].error = Some(text);
        }
    }

    /// Хозяин стёр `screen.*` (новый экран открыт): то, что скрипт читает, тоже пусто,
    /// а уснувшие обработчики прежнего экрана брошены.
    pub fn screen_reset(&mut self, actor: &Actor) {
        if let Some(t) = &self.screen_shadow {
            let _ = t.clear();
        }
        self.sleepers.retain(|s| s.actor != actor.key);
    }

    /// Проснётся ли кто-то из уснувших к `now` (хозяину — копировать ли данные игры).
    pub fn screen_due(&self, actor: &Actor, now: f64) -> bool {
        self.sleepers
            .iter()
            .any(|s| s.actor == actor.key && s.wake <= now)
    }

    /// Будит уснувшие в `wait()` обработчики экрана, чьё время пришло.
    pub fn screen_wake(&mut self, actor: &Actor, now: f64) {
        self.wake(actor, now);
    }
}

impl ScriptFile {
    pub(crate) fn new(path: std::path::PathBuf, name: String, module: bool, screen: bool) -> Self {
        Self {
            path,
            name,
            modified: None,
            update: None,
            env: None,
            error: None,
            module,
            declared: Default::default(),
            nodes: None,
            screen,
            handlers: None,
        }
    }
}

/// Своё `ui` файла экрана (обработчики, `ui.get`, команды общей `ui`) и `screen`.
/// Возвращает таблицу обработчиков: её хранит файл.
pub(crate) fn install(
    lua: &Lua,
    env: &Table,
    shared: &SharedScreen,
    shadow: &Table,
) -> mlua::Result<Table> {
    let handlers = lua.create_table()?;
    for kind in SCREEN_HANDLERS {
        handlers.raw_set(*kind, lua.create_table()?)?;
    }
    let ui = lua.create_table()?;
    for kind in SCREEN_HANDLERS {
        let by_key: Table = handlers.raw_get(*kind)?;
        let what = if matches!(*kind, "open" | "close") {
            "имя экрана"
        } else {
            "имя блока (.id)"
        };
        let name = format!("ui.on_{kind}");
        ui.raw_set(
            format!("on_{kind}"),
            lua.create_function(move |lua, (key, f): (Lv, Lv)| {
                let (Lv::String(key), Lv::Function(f)) = (key, f) else {
                    return Err(crate::story::err(
                        lua,
                        format!(
                            "{name}: {what} строкой и функция, {name}(\"…\", function() … end)"
                        ),
                    ));
                };
                by_key.raw_set(key, f)
            })?,
        )?;
    }
    let game = Arc::clone(shared);
    ui.raw_set(
        "get",
        lua.create_function(move |lua, path: Lv| {
            let Lv::String(path) = path else {
                return Err(crate::story::err(
                    lua,
                    "ui.get: путь строкой, ui.get(\"game.hero.coins\")".into(),
                ));
            };
            let path = path.to_string_lossy();
            match lock(&game).game.get(&path) {
                Some(v) => crate::story::to_lua(lua, v),
                None => Ok(Lv::Nil),
            }
        })?,
    )?;
    // Команды общей `ui` (`ui.close()`…) видны через __index.
    let meta = lua.create_table()?;
    meta.raw_set("__index", lua.globals().raw_get::<Lv>("ui")?)?;
    ui.set_metatable(Some(meta))?;
    env.raw_set("ui", ui)?;

    // `screen`: пустая таблица-заглушка, значения — в `shadow`, записи — хозяину.
    let shadow = shadow.clone();
    let screen = lua.create_table()?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", shadow.clone())?;
    let writes = Arc::clone(shared);
    meta.raw_set(
        "__newindex",
        lua.create_function(move |lua, (_, key, v): (Lv, Lv, Lv)| {
            let Lv::String(key) = key else {
                return Err(crate::story::err(
                    lua,
                    "screen: имя поля — слово, screen.coins = 5".into(),
                ));
            };
            let name = key.to_string_lossy();
            let mut out = Vec::new();
            flatten(&format!("screen.{name}"), &v, &mut out)
                .map_err(|e| crate::story::err(lua, e))?;
            // Список: каждая запись — своя таблица-прокси (Вт.14): `screen.faq[2].open =
            // true` пишет одно поле одной строки. Сам список и вложенное заморожены:
            // правка на месте до экрана не дошла бы.
            let v = match &v {
                Lv::Table(t) => Lv::Table(row_proxies(lua, &format!("screen.{name}"), t, &writes)?),
                _ => v,
            };
            shadow.raw_set(key, v)?;
            lock(&writes).writes.extend(out);
            Ok(())
        })?,
    )?;
    screen.set_metatable(Some(meta))?;
    env.raw_set("screen", screen)?;
    Ok(handlers)
}

/// Записанный список для `shadow`: записи — прокси правки одной строки, остальное
/// заморожено.
fn row_proxies(
    lua: &Lua,
    path: &str,
    list: &Table,
    writes: &Arc<Mutex<ScreenData>>,
) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    for (i, item) in list.clone().sequence_values::<Lv>().enumerate() {
        let item = item?;
        let Lv::Table(real) = item else {
            out.raw_set(i + 1, item)?;
            continue;
        };
        freeze_inside(&real)?;
        if real.raw_len() > 0 {
            real.set_readonly(true);
            out.raw_set(i + 1, real)?;
            continue;
        }
        let at = format!("{path}.{i}");
        let proxy = lua.create_table()?;
        let meta = lua.create_table()?;
        meta.raw_set("__row", real.clone())?;
        meta.raw_set("__index", real.clone())?;
        let w = Arc::clone(writes);
        let row = real.clone();
        meta.raw_set(
            "__newindex",
            lua.create_function(move |lua, (_, k, v): (Lv, Lv, Lv)| {
                let Lv::String(k) = k else {
                    return Err(crate::story::err(
                        lua,
                        format!("{at}: у записи поля — слова, row.price = 5"),
                    ));
                };
                let mut out = Vec::new();
                flatten(&format!("{at}.{}", k.to_string_lossy()), &v, &mut out)
                    .map_err(|e| crate::story::err(lua, e))?;
                if let Lv::Table(t) = &v {
                    freeze_inside(t)?;
                    t.set_readonly(true);
                }
                row.raw_set(k, v)?;
                lock(&w).writes.extend(out);
                Ok(())
            })?,
        )?;
        let row = real.clone();
        meta.raw_set(
            "__len",
            lua.create_function(move |_, _: Lv| Ok(row.raw_len()))?,
        )?;
        // `for k, v in row do` — по настоящей записи.
        let row = real.clone();
        meta.raw_set(
            "__iter",
            lua.create_function(move |lua, _: Lv| {
                let pairs: Vec<(Lv, Lv)> =
                    row.clone().pairs::<Lv, Lv>().collect::<Result<_, _>>()?;
                let mut at = 0;
                lua.create_function_mut(move |_, _: mlua::MultiValue| {
                    let pair = pairs.get(at).cloned();
                    at += 1;
                    Ok(match pair {
                        Some((k, v)) => (k, v),
                        None => (Lv::Nil, Lv::Nil),
                    })
                })
            })?,
        )?;
        proxy.set_metatable(Some(meta))?;
        out.raw_set(i + 1, proxy)?;
    }
    out.set_readonly(true);
    Ok(out)
}

/// Замораживает таблицы внутри записи (вложенные списки): их правят целиком.
fn freeze_inside(t: &Table) -> mlua::Result<()> {
    for pair in t.clone().pairs::<Lv, Lv>() {
        if let (_, Lv::Table(inner)) = pair? {
            freeze_inside(&inner)?;
            inner.set_readonly(true);
        }
    }
    Ok(())
}

/// Значение Luau → записи данных экрана.
fn flatten(path: &str, v: &Lv, out: &mut Vec<ScreenWrite>) -> Result<(), String> {
    out.push(ScreenWrite::Clear(path.to_owned()));
    unfold(path, v, out, 0)
}

/// Наибольшая глубина вложенных списков и записей в `screen.*` (Вт.14).
pub const MAX_DEPTH: usize = 6;

/// Значение по пути без стирания: число, строка, да/нет; список — `.count` и `.N…`;
/// запись — `.поле…`. Внутри записи списка — снова списки и записи (Вт.14: меню из
/// колонок со ссылками, тарифы со строками), не глубже [`MAX_DEPTH`].
fn unfold(path: &str, v: &Lv, out: &mut Vec<ScreenWrite>, depth: usize) -> Result<(), String> {
    let Lv::Table(t) = v else {
        if matches!(v, Lv::Nil) && depth == 0 {
            return Ok(());
        }
        out.push(ScreenWrite::Set(
            path.to_owned(),
            scalar(v).ok_or_else(|| {
                format!(
                    "{path}: да/нет, число, строка, список или запись, а здесь {}",
                    v.type_name()
                )
            })?,
        ));
        return Ok(());
    };
    if depth > MAX_DEPTH {
        return Err(format!(
            "{path}: списки вложены глубже {MAX_DEPTH} раз — так экран не прочитать"
        ));
    }
    // Своя таблица строки (прокси правки, Вт.14) — читаем настоящую запись под ней.
    let t = match t.metatable().and_then(|m| m.raw_get::<Table>("__row").ok()) {
        Some(real) => real,
        None => t.clone(),
    };
    let n = t.raw_len();
    if n > MAX_LIST {
        return Err(format!("{path}: в списке больше {MAX_LIST} записей"));
    }
    if n == 0 && t.clone().pairs::<Lv, Lv>().next().is_some() {
        // Запись с именами полей.
        if depth == 0 {
            return Err(format!(
                "{path}: в screen пишется список записей {{ {{…}}, {{…}} }}, а не таблица с именами"
            ));
        }
        for pair in t.pairs::<Lv, Lv>() {
            let (k, v) = pair.map_err(|e| e.to_string())?;
            let Lv::String(k) = k else {
                return Err(format!("{path}: у записи поля — слова, {{name = \"Меч\"}}"));
            };
            unfold(
                &format!("{path}.{}", k.to_string_lossy()),
                &v,
                out,
                depth + 1,
            )?;
        }
        return Ok(());
    }
    out.push(ScreenWrite::Set(
        format!("{path}.count"),
        Value::Int(n as i64),
    ));
    for i in 1..=n {
        let item: Lv = t.raw_get(i).map_err(|e| e.to_string())?;
        let at = format!("{path}.{}", i - 1);
        if let Lv::Table(row) = &item {
            let row = match row
                .metatable()
                .and_then(|m| m.raw_get::<Table>("__row").ok())
            {
                Some(real) => real,
                None => row.clone(),
            };
            if row.raw_len() > 0 {
                // Список в списке без имён: строки сетки.
                unfold(&at, &Lv::Table(row), out, depth + 1)?;
                continue;
            }
            for pair in row.pairs::<Lv, Lv>() {
                let (k, v) = pair.map_err(|e| e.to_string())?;
                let Lv::String(k) = k else {
                    return Err(format!(
                        "{at}: у записи списка поля — слова, {{name = \"Меч\"}}"
                    ));
                };
                unfold(&format!("{at}.{}", k.to_string_lossy()), &v, out, depth + 1)?;
            }
        } else {
            out.push(ScreenWrite::Set(
                at.clone(),
                scalar(&item).ok_or_else(|| {
                    format!(
                        "{at}: в списке — записи или да/нет, числа, строки, а здесь {}",
                        item.type_name()
                    )
                })?,
            ));
        }
    }
    Ok(())
}

fn scalar(v: &Lv) -> Option<Value> {
    Some(match v {
        Lv::Boolean(b) => Value::Bool(*b),
        Lv::Integer(i) => Value::Int(*i),
        Lv::Number(n) => Value::Float(*n),
        Lv::String(s) => Value::Text(s.to_string_lossy()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CommandSink;

    const SHOP: &str = r#"
        ui.on_open("Shop", function()
            screen.items = { {name = "Меч", price = 3}, {name = "Щит", price = 2} }
        end)
        ui.on_click("buy", function(row)
            local item = screen.items[row]
            if ui.get("game.hero.coins") >= item.price then
                game.spend(item.price)
                screen.bought = item.name
            else
                screen.bought = "мало монет"
            end
        end)
        ui.on_change("music", function(value, row) screen.music = value end)
        ui.on_click("later", function()
            wait(0.5)
            screen.later = true
        end)
        ui.on_click("broken", function() error("сломано") end)
        ui.on_close("Shop", function() ui.close() end)
    "#;

    fn host() -> (Scripts, Actor, CommandSink) {
        let mut s = Scripts::new();
        let sink = CommandSink::default();
        s.add_commands("ui", &["close", "open", "back"], &sink);
        s.add_commands("game", &["spend"], &sink);
        let id = s.load_screen_text("shop.luau", SHOP);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let actor = s.actor(id).unwrap();
        (s, actor, sink)
    }

    fn call(kind: &'static str, key: &str, row: Option<usize>) -> ScreenCall {
        ScreenCall {
            kind,
            key: key.into(),
            row,
            value: None,
        }
    }

    fn writes(s: &Scripts) -> Vec<ScreenWrite> {
        std::mem::take(&mut lock(s.screen_data()).writes)
    }

    #[test]
    fn lists_unfold_and_a_new_list_clears_the_old_one() {
        let (mut s, a, _) = host();
        s.screen_event(&a, &call("open", "Shop", None), 0.0);
        let w = writes(&s);
        assert_eq!(w[0], ScreenWrite::Clear("screen.items".into()));
        assert!(w.contains(&ScreenWrite::Set(
            "screen.items.count".into(),
            Value::Int(2)
        )));
        assert!(w.contains(&ScreenWrite::Set(
            "screen.items.1.name".into(),
            Value::Text("Щит".into())
        )));
    }

    #[test]
    fn a_click_reads_game_data_and_sends_commands() {
        let (mut s, a, sink) = host();
        s.screen_event(&a, &call("open", "Shop", None), 0.0);
        writes(&s);
        lock(s.screen_data())
            .game
            .insert("game.hero.coins".into(), Value::Int(5));
        // Строка 0 экрана — первая запись списка в Luau.
        s.screen_event(&a, &call("click", "buy", Some(0)), 0.0);
        assert_eq!(
            writes(&s),
            [
                ScreenWrite::Clear("screen.bought".into()),
                ScreenWrite::Set("screen.bought".into(), Value::Text("Меч".into())),
            ]
        );
        assert_eq!(
            sink.lock().unwrap().as_slice(),
            [("game.spend".to_string(), vec![Value::Int(3)])]
        );
        // Общая `ui` видна сквозь свою: ui.close() — команда игре.
        s.screen_event(&a, &call("close", "Shop", None), 0.0);
        assert_eq!(sink.lock().unwrap().last().unwrap().0, "ui.close");
    }

    #[test]
    fn change_gets_the_value_and_wait_sleeps_on_the_host_clock() {
        let (mut s, a, _) = host();
        let mut c = call("change", "music", None);
        c.value = Some(Value::Bool(true));
        s.screen_event(&a, &c, 0.0);
        assert_eq!(
            writes(&s)[1],
            ScreenWrite::Set("screen.music".into(), Value::Bool(true))
        );
        s.screen_event(&a, &call("click", "later", None), 1.0);
        assert!(writes(&s).is_empty());
        s.screen_wake(&a, 1.4);
        assert!(writes(&s).is_empty());
        s.screen_wake(&a, 1.6);
        assert_eq!(
            writes(&s)[1],
            ScreenWrite::Set("screen.later".into(), Value::Bool(true))
        );
    }

    #[test]
    fn a_broken_handler_names_the_block_and_goes_quiet() {
        let (mut s, a, _) = host();
        let id = a.script();
        s.screen_event(&a, &call("click", "broken", None), 0.0);
        let e = s.errors().join("\n");
        assert!(
            e.contains("shop.luau") && e.contains("broken") && e.contains("сломано"),
            "{e}"
        );
        assert!(!s.has_screen_handler(id, "click", "broken"));
        assert!(s.has_screen_handler(id, "click", "buy"));
    }

    #[test]
    fn one_field_of_one_row_changes_in_place_and_the_list_stays_frozen() {
        let mut s = Scripts::new();
        let id = s.load_screen_text(
            "c.luau",
            "ui.on_click('a', function() screen.items = { {price = 1, open = false}, {price = 2} } end)\n\
             ui.on_click('b', function(row)\n\
                 screen.items[2].open = not screen.items[2].open\n\
                 screen.n = #screen.items\n\
                 local keys = 0 for _ in screen.items[1] do keys += 1 end screen.k = keys\n\
             end)\n\
             ui.on_click('c', function() table.insert(screen.items, {price = 3}) end)",
        );
        let a = s.actor(id).unwrap();
        s.screen_event(&a, &call("click", "a", None), 0.0);
        writes(&s);
        s.screen_event(&a, &call("click", "b", None), 0.0);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let w = writes(&s);
        assert_eq!(
            w[..2],
            [
                ScreenWrite::Clear("screen.items.1.open".into()),
                ScreenWrite::Set("screen.items.1.open".into(), Value::Bool(true)),
            ]
        );
        assert!(w.contains(&ScreenWrite::Set("screen.n".into(), Value::Int(2))));
        assert!(w.contains(&ScreenWrite::Set("screen.k".into(), Value::Int(2))));
        // Список целиком — по-прежнему только перезаписью.
        s.screen_event(&a, &call("click", "c", None), 0.0);
        let e = s.errors().join("\n");
        assert!(e.contains("readonly") && e.contains("целиком"), "{e}");
    }

    #[test]
    fn lists_inside_list_rows_unfold_for_nested_for() {
        let mut s = Scripts::new();
        let id = s.load_screen_text(
            "f.luau",
            "ui.on_click('x', function() screen.footer = {\n\
                 {title = 'Игра', links = { {name = 'Скачать'}, {name = 'Цены'} }},\n\
                 {title = 'Мы', links = {}, who = {name = 'Горн'}},\n\
             } screen.ok = screen.footer[1].links[2].name end)",
        );
        let a = s.actor(id).unwrap();
        s.screen_event(&a, &call("click", "x", None), 0.0);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let w = writes(&s);
        for (path, v) in [
            ("screen.footer.count", Value::Int(2)),
            ("screen.footer.0.links.count", Value::Int(2)),
            ("screen.footer.0.links.1.name", Value::Text("Цены".into())),
            ("screen.footer.1.links.count", Value::Int(0)),
            ("screen.footer.1.who.name", Value::Text("Горн".into())),
            ("screen.ok", Value::Text("Цены".into())),
        ] {
            assert!(
                w.contains(&ScreenWrite::Set(path.into(), v.clone())),
                "{path} {v:?}: {w:?}"
            );
        }
    }

    #[test]
    fn opening_another_screen_drops_sleepers() {
        let (mut s, a, _) = host();
        s.screen_event(&a, &call("click", "later", None), 0.0);
        assert!(!s.screen_due(&a, 0.4));
        assert!(s.screen_due(&a, 0.6));
        s.screen_reset(&a);
        assert_eq!(s.sleeping(), 0);
        s.screen_wake(&a, 1.0);
        assert!(writes(&s).is_empty());
    }

    #[test]
    fn bad_values_and_bad_handlers_are_errors() {
        let mut s = Scripts::new();
        s.load_screen_text("a.luau", "ui.on_click(buy, function() end)");
        assert!(s.errors()[0].contains("ui.on_click"), "{:?}", s.errors());
        let mut s = Scripts::new();
        let id = s.load_screen_text(
            "b.luau",
            "ui.on_click('x', function() screen.items = { {sub = {print}} } end)",
        );
        let a = s.actor(id).unwrap();
        s.screen_event(&a, &call("click", "x", None), 0.0);
        assert!(
            s.errors()[0].contains("screen.items.0.sub.0"),
            "{:?}",
            s.errors()
        );
    }

    #[test]
    fn editing_the_file_rebuilds_handlers_and_keeps_screen_values() {
        let dir = std::env::temp_dir().join(format!("reyvec-screen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("menu.luau");
        std::fs::write(
            &path,
            "ui.on_click('a', function() screen.n = 1 wait(1) screen.late = 1 end)",
        )
        .unwrap();
        let mut s = Scripts::new();
        let id = s.load_screen(&path);
        let a = s.actor(id).unwrap();
        s.screen_event(&a, &call("click", "a", None), 0.0);
        assert_eq!(s.sleeping(), 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            &path,
            "ui.on_click('b', function() screen.m = screen.n end)",
        )
        .unwrap();
        // Отметка времени файла могла не смениться за 20 мс: перечитываем явно.
        s.files[id.0].modified = None;
        assert_eq!(s.reload_changed(), 1);
        assert_eq!(s.sleeping(), 0, "уснувшие прежней версии брошены");
        assert!(!s.has_screen_handler(id, "click", "a"));
        writes(&s);
        s.screen_event(&a, &call("click", "b", None), 0.0);
        assert_eq!(
            writes(&s)[1],
            ScreenWrite::Set("screen.m".into(), Value::Int(1)),
            "screen.n пережил правку"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
