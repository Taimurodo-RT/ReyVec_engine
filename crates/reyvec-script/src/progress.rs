//! Память игры в трёх слоях (Жн.1, `docs/roadmap/zhanry.md`): что игрок сделал.
//!
//! - `progress` — игра: живёт в сохранении и переходит с уровня на уровень вместе с
//!   героем (открытые проходы, побеждённые боссы, счёт). Новая игра начинает её с нуля.
//! - `run` — забег: то же, но кончается раньше игры — скрипт зовёт `run.reset()` (герой
//!   погиб в рогалике, начался новый круг испытания).
//! - `profile` — профиль игрока: не пропадает ни с новой игрой, ни с загрузкой (лагерь
//!   между забегами, открытые герои, рекорды). Файл рядом с сохранениями пишет программа.
//!
//! Значения те же, что у переменных сюжета ([`Value`]): да/нет, целое, дробное, текст.
//! Имя заводится первой записью, заранее объявлять его не нужно.
//!
//! Что подобрано и открыто на каждом уровне, мир и так помнит сам (Пр.5, уровни в
//! сохранении игры); память здесь — то, что нужно знать на других уровнях.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mlua::{Lua, Value as Lv};
use reyvec_story::Value;
use serde::{Deserialize, Serialize};

/// Слой памяти.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Игра: `progress.*`.
    Game,
    /// Забег: `run.*`.
    Run,
    /// Профиль: `profile.*`.
    Profile,
}

impl Layer {
    /// Имя таблицы Luau.
    pub fn table(self) -> &'static str {
        match self {
            Layer::Game => "progress",
            Layer::Run => "run",
            Layer::Profile => "profile",
        }
    }
}

/// Умения героя, которые можно закрыть и выдать (Жн.3): имя в файле и скриптах и
/// название для людей (его тоже понимает `hero.give`).
pub const ABILITIES: &[(&str, &str)] = &[
    ("dash", "рывок"),
    ("double_jump", "прыжок в воздухе"),
    ("wall_jump", "прыжок от стены"),
    ("ledge", "цепляться за край"),
];

/// Имя умения из файла или названия для людей: `"dash"` и `"рывок"` — одно и то же.
pub fn ability_id(name: &str) -> Option<&'static str> {
    let low = name.trim().to_lowercase();
    ABILITIES
        .iter()
        .find(|(id, ru)| *id == low || *ru == low)
        .map(|(id, _)| *id)
}

/// Имя записи в памяти игры, которая открывает умение `id`.
pub fn ability_key(id: &str) -> String {
    format!("ability.{id}")
}

/// Значения одного слоя по именам.
pub type Values = BTreeMap<String, Value>;

/// Что из памяти пишет сохранение игры: игра и забег (профиль — свой файл).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub game: Values,
    pub run: Values,
}

/// Память игры.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub game: Values,
    pub run: Values,
    pub profile: Values,
    /// Профиль менялся с прошлого [`Progress::take_profile_change`]: программе пора
    /// записать файл.
    profile_changed: bool,
}

impl Progress {
    pub fn layer(&self, layer: Layer) -> &Values {
        match layer {
            Layer::Game => &self.game,
            Layer::Run => &self.run,
            Layer::Profile => &self.profile,
        }
    }

    fn layer_mut(&mut self, layer: Layer) -> &mut Values {
        match layer {
            Layer::Game => &mut self.game,
            Layer::Run => &mut self.run,
            Layer::Profile => {
                self.profile_changed = true;
                &mut self.profile
            }
        }
    }

    pub fn get(&self, layer: Layer, name: &str) -> Option<&Value> {
        self.layer(layer).get(name)
    }

    /// Запись: значение заменяет прежнее любого вида.
    pub fn set(&mut self, layer: Layer, name: &str, value: Value) {
        if self.layer(layer).get(name) == Some(&value) {
            return;
        }
        self.layer_mut(layer).insert(name.to_owned(), value);
    }

    /// Стереть запись (как `set(имя, nil)` в скрипте).
    pub fn remove(&mut self, layer: Layer, name: &str) {
        self.layer_mut(layer).remove(name);
    }

    /// Число записи памяти игры: нет записи или не число — 0, «да» — 1.
    pub fn number(&self, name: &str) -> f64 {
        match self.game.get(name) {
            Some(Value::Int(n)) => *n as f64,
            Some(Value::Float(n)) => *n,
            Some(Value::Bool(true)) => 1.0,
            _ => 0.0,
        }
    }

    /// Прибавить к числу (нет записи — от нуля). Не число — ошибка словами.
    /// Уровень умения `id` (Жн.3): 0 — не открыто, да — 1, число — уровень.
    pub fn ability_level(&self, id: &str) -> u32 {
        self.game.get(&ability_key(id)).map_or(0, Value::level)
    }

    /// Умение на уровень выше: закрытое открывается (да), открытое становится числом.
    pub fn upgrade_ability(&mut self, id: &str) {
        let value = match self.ability_level(id) {
            0 => Value::Bool(true),
            n => Value::Int(i64::from(n) + 1),
        };
        self.set(Layer::Game, &ability_key(id), value);
    }

    pub fn add(&mut self, layer: Layer, name: &str, by: f64) -> Result<Value, String> {
        let now = match self.layer(layer).get(name) {
            None => {
                if by.fract() == 0.0 {
                    Value::Int(by as i64)
                } else {
                    Value::Float(by)
                }
            }
            Some(Value::Int(i)) if by.fract() == 0.0 => Value::Int(i + by as i64),
            Some(Value::Int(i)) => Value::Float(*i as f64 + by),
            Some(Value::Float(f)) => Value::Float(f + by),
            Some(other) => {
                return Err(format!(
                    "{}.add: «{name}» — {}, а прибавлять можно только к числу",
                    layer.table(),
                    other.kind()
                ));
            }
        };
        self.set(layer, name, now.clone());
        Ok(now)
    }

    /// Новая игра: игра и забег с нуля, профиль остаётся.
    pub fn new_game(&mut self) {
        self.game.clear();
        self.run.clear();
    }

    /// Новый забег: с нуля только забег.
    pub fn new_run(&mut self) {
        self.run.clear();
    }

    /// Игра и забег для сохранения игры.
    pub fn saved(&self) -> Saved {
        Saved {
            game: self.game.clone(),
            run: self.run.clone(),
        }
    }

    /// Текст для сохранения (RON).
    pub fn save(&self) -> String {
        ron::to_string(&self.saved()).unwrap_or_default()
    }

    /// Игра и забег из текста сохранения; профиль не трогается.
    pub fn load(&mut self, text: &str) -> Result<(), String> {
        let s: Saved = ron::from_str(text).map_err(|e| format!("память игры: {e}"))?;
        self.game = s.game;
        self.run = s.run;
        Ok(())
    }

    /// Профиль из файла программы (не считается его изменением).
    pub fn set_profile(&mut self, profile: Values) {
        self.profile = profile;
        self.profile_changed = false;
    }

    /// Поменялся ли профиль с прошлого вызова; если да — его копия для записи.
    pub fn take_profile_change(&mut self) -> Option<Values> {
        std::mem::take(&mut self.profile_changed).then(|| self.profile.clone())
    }
}

/// Файл профиля (RON): `{"имя": значение}`.
pub fn profile_to_text(profile: &Values) -> String {
    ron::ser::to_string_pretty(profile, ron::ser::PrettyConfig::default()).unwrap_or_default()
}

/// Профиль из текста файла; испорченный файл — ошибка словами.
pub fn profile_from_text(text: &str) -> Result<Values, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    ron::from_str(text).map_err(|e| format!("профиль игрока: {e}"))
}

/// Общая память: скрипты всех уровней и программа держат одну копию.
pub type SharedProgress = Arc<Mutex<Progress>>;

pub fn lock(p: &SharedProgress) -> MutexGuard<'_, Progress> {
    p.lock().unwrap_or_else(|e| e.into_inner())
}

fn from_lua(lua: &Lua, table: &str, name: &str, v: &Lv) -> mlua::Result<Value> {
    Ok(match v {
        Lv::Boolean(b) => Value::Bool(*b),
        Lv::Integer(i) => Value::Int(*i),
        Lv::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => Value::Int(*n as i64),
        Lv::Number(n) => Value::Float(*n),
        Lv::String(s) => Value::Text(s.to_string_lossy()),
        other => {
            return Err(crate::story::err(
                lua,
                format!(
                    "{table}.set: «{name}» — можно да/нет, число или текст, а пришло {}",
                    other.type_name()
                ),
            ));
        }
    })
}

/// Кладёт таблицы `progress`, `run` и `profile` в глобальные имена Luau.
pub(crate) fn install(lua: &Lua, host: &SharedProgress) -> mlua::Result<()> {
    for layer in [Layer::Game, Layer::Run, Layer::Profile] {
        let t = lua.create_table()?;
        let name = layer.table();
        let h = Arc::clone(host);
        t.set(
            "get",
            lua.create_function(move |lua, (key, default): (String, Lv)| {
                match lock(&h).get(layer, &key) {
                    Some(v) => crate::story::to_lua(lua, v),
                    None => Ok(default),
                }
            })?,
        )?;
        let h = Arc::clone(host);
        t.set(
            "has",
            lua.create_function(move |_, key: String| Ok(lock(&h).get(layer, &key).is_some()))?,
        )?;
        let h = Arc::clone(host);
        t.set(
            "set",
            lua.create_function(move |lua, (key, v): (String, Lv)| {
                if v.is_nil() {
                    lock(&h).layer_mut(layer).remove(&key);
                    return Ok(());
                }
                let v = from_lua(lua, name, &key, &v)?;
                lock(&h).set(layer, &key, v);
                Ok(())
            })?,
        )?;
        let h = Arc::clone(host);
        t.set(
            "add",
            lua.create_function(move |lua, (key, by): (String, Option<f64>)| {
                let v = lock(&h)
                    .add(layer, &key, by.unwrap_or(1.0))
                    .map_err(|e| crate::story::err(lua, e))?;
                crate::story::to_lua(lua, &v)
            })?,
        )?;
        if layer == Layer::Run {
            let h = Arc::clone(host);
            t.set(
                "reset",
                lua.create_function(move |_, ()| {
                    lock(&h).new_run();
                    Ok(())
                })?,
            )?;
        }
        lua.globals().raw_set(name, t)?;
    }
    install_hero(lua, host)
}

/// Имя таблицы в реестре Luau: общие функции таблицы `hero` (её метатаблица).
pub(crate) const HERO_META: &str = "reyvec.hero_meta";

/// `hero.give`, `hero.take`, `hero.has` (Жн.3): умения героя в памяти игры. Таблица
/// `hero` новая на каждый шаг, функции — в её метатаблице, одной на все шаги.
fn install_hero(lua: &Lua, host: &SharedProgress) -> mlua::Result<()> {
    let funcs = lua.create_table()?;
    // `hero:give("dash")` и `hero.give("dash")`: имя — последний аргумент.
    fn name_of(a: Lv, b: Option<String>) -> String {
        b.or_else(|| a.as_string().map(|s| s.to_string_lossy()))
            .unwrap_or_default()
    }
    let id_of = |lua: &Lua, who: &str, name: &str| -> mlua::Result<&'static str> {
        ability_id(name).ok_or_else(|| {
            let known: Vec<String> = ABILITIES
                .iter()
                .map(|(id, ru)| format!("{id} ({ru})"))
                .collect();
            crate::story::err(
                lua,
                format!("hero.{who}: нет умения «{name}», есть {}", known.join(", ")),
            )
        })
    };
    let h = Arc::clone(host);
    funcs.raw_set(
        "give",
        lua.create_function(move |lua, (a, b): (Lv, Option<String>)| {
            let id = id_of(lua, "give", &name_of(a, b))?;
            lock(&h).set(Layer::Game, &ability_key(id), Value::Bool(true));
            Ok(())
        })?,
    )?;
    let h = Arc::clone(host);
    funcs.raw_set(
        "take",
        lua.create_function(move |lua, (a, b): (Lv, Option<String>)| {
            let id = id_of(lua, "take", &name_of(a, b))?;
            lock(&h).layer_mut(Layer::Game).remove(&ability_key(id));
            Ok(())
        })?,
    )?;
    let h = Arc::clone(host);
    funcs.raw_set(
        "has",
        lua.create_function(move |lua, (a, b): (Lv, Option<String>)| {
            let id = id_of(lua, "has", &name_of(a, b))?;
            Ok(lock(&h).ability_level(id) > 0)
        })?,
    )?;
    // Уровни умений (Жн.3): `hero:upgrade("dash")` — на уровень выше (закрытое
    // открывается), `hero:level("dash")` — какой сейчас (0 — не открыто).
    let h = Arc::clone(host);
    funcs.raw_set(
        "upgrade",
        lua.create_function(move |lua, (a, b): (Lv, Option<String>)| {
            let id = id_of(lua, "upgrade", &name_of(a, b))?;
            lock(&h).upgrade_ability(id);
            Ok(())
        })?,
    )?;
    let h = Arc::clone(host);
    funcs.raw_set(
        "level",
        lua.create_function(move |lua, (a, b): (Lv, Option<String>)| {
            let id = id_of(lua, "level", &name_of(a, b))?;
            Ok(lock(&h).ability_level(id))
        })?,
    )?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", funcs)?;
    lua.set_named_registry_value(HERO_META, meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scripts;
    use mlua::Table;

    /// Код `code` — шаг `update` предмета.
    fn run(s: &mut Scripts, code: &str) -> Vec<String> {
        let id = s.load_text(
            "t.luau",
            &format!("function update(me, hero, dt) {code} end"),
        );
        let actor = s.actor(id).unwrap();
        s.run(
            &actor,
            &crate::ActorIn::default(),
            &crate::HeroIn::default(),
            0.016,
        );
        s.errors()
    }

    fn run_ok(s: &mut Scripts, code: &str) {
        let e = run(s, code);
        assert!(e.is_empty(), "{e:?}");
    }

    /// Всё, что лежит в `progress`, `run` и `profile`, описано в каталоге, и наоборот.
    #[test]
    fn memory_tables_match_the_catalog() {
        let s = Scripts::new();
        for (layer, caps) in [
            (Layer::Game, crate::catalog::PROGRESS),
            (Layer::Run, crate::catalog::RUN),
            (Layer::Profile, crate::catalog::PROFILE),
        ] {
            let t: Table = s.lua.globals().get(layer.table()).unwrap();
            let mut got: Vec<String> = t.pairs::<String, Lv>().map(|p| p.unwrap().0).collect();
            got.sort();
            let mut want: Vec<String> = caps.iter().map(|c| c.name.to_owned()).collect();
            want.sort();
            assert_eq!(got, want, "{}", layer.table());
            assert!(crate::catalog::section(layer.table()).is_some());
        }
    }

    #[test]
    fn scripts_write_and_read_every_layer() {
        let mut s = Scripts::new();
        run_ok(
            &mut s,
            r#"
            progress.set("most", true)
            progress.add("keys")
            progress.add("keys", 2)
            run.set("room", "склад")
            profile.add("runs")
            assert(progress.get("most") == true)
            assert(progress.get("net", 7) == 7)
            assert(not progress.has("net"))
            assert(progress.add("keys", 0) == 3)
            "#,
        );
        let p = lock(s.progress()).clone();
        assert_eq!(p.game["most"], Value::Bool(true));
        assert_eq!(p.game["keys"], Value::Int(3));
        assert_eq!(p.run["room"], Value::Text("склад".into()));
        assert_eq!(p.profile["runs"], Value::Int(1));
    }

    #[test]
    fn adding_to_text_is_an_error_in_words() {
        let mut s = Scripts::new();
        let e = run(&mut s, r#"progress.set("x", "a") progress.add("x")"#).join(" ");
        assert!(e.contains("прибавлять можно только к числу"), "{e}");
    }

    #[test]
    fn new_run_new_game_and_save_keep_the_right_layers() {
        let mut p = Progress::default();
        p.set(Layer::Game, "boss", Value::Bool(true));
        p.set(Layer::Run, "kills", Value::Int(4));
        p.set(Layer::Profile, "best", Value::Float(12.5));
        assert!(p.take_profile_change().is_some());
        assert!(
            p.take_profile_change().is_none(),
            "второй раз — без изменений"
        );

        let text = p.save();
        assert!(
            !text.contains("best"),
            "профиль — не в сохранении игры: {text}"
        );
        p.new_run();
        assert!(p.run.is_empty() && !p.game.is_empty());
        p.new_game();
        assert!(p.game.is_empty() && p.profile.contains_key("best"));
        p.load(&text).unwrap();
        assert_eq!(p.run["kills"], Value::Int(4));
        assert_eq!(p.game["boss"], Value::Bool(true));

        let file = profile_to_text(&p.profile);
        assert_eq!(profile_from_text(&file).unwrap(), p.profile);
        assert!(profile_from_text("{{").is_err());
    }

    /// Новый мир того же проекта получает ту же память (уровни делят её).
    #[test]
    fn shared_memory_is_seen_by_another_scripts() {
        let mut a = Scripts::new();
        run_ok(&mut a, r#"progress.set("door", true)"#);
        let mut b = Scripts::new();
        b.share_progress(a.progress().clone());
        run_ok(
            &mut b,
            r#"assert(progress.get("door") == true) run.reset()"#,
        );
    }

    /// Жн.3: `hero:give`, `hero.has` и `hero:take` — по имени или по-русски.
    #[test]
    fn hero_gives_and_takes_abilities() {
        let mut s = Scripts::new();
        run_ok(
            &mut s,
            r#"
            assert(not hero:has("dash"))
            hero:give("рывок")
            assert(hero.has("dash"))
            hero.give("double_jump")
            hero:take("dash")
            assert(not hero:has("рывок"))
            "#,
        );
        let p = lock(s.progress()).clone();
        assert_eq!(p.game.get("ability.double_jump"), Some(&Value::Bool(true)));
        assert!(!p.game.contains_key("ability.dash"));
        let e = run(&mut s, r#"hero:give("полёт")"#).join(" ");
        assert!(e.contains("полёт") && e.contains("рывок"), "{e}");
    }

    /// Жн.3: уровни умений — `hero:upgrade` открывает и поднимает, `hero:level` читает.
    #[test]
    fn hero_upgrades_abilities() {
        let mut s = Scripts::new();
        run_ok(
            &mut s,
            r#"
            assert(hero:level("dash") == 0)
            hero:upgrade("dash")
            assert(hero:has("dash") and hero:level("dash") == 1)
            hero:upgrade("рывок")
            assert(hero:level("dash") == 2)
            "#,
        );
        assert_eq!(
            lock(s.progress()).game.get("ability.dash"),
            Some(&Value::Int(2))
        );
    }
}
