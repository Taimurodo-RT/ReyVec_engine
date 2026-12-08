//! Параметры и сигналы поведения (ЛА.2): верх файла скрипта объявляет, какие числа и
//! флаги у поведения можно настроить в уровне, и какие сигналы оно шлёт.
//!
//! ```lua
//! params {
//!     delay = seconds(0.5, "Задержка"),
//!     dmg = number(1, "Урон", 0, 10),
//!     on = flag(true, "Включено"),
//!     target = thing("", "Цель"),
//!     speed = 2,              -- просто число: параметр без подписи
//! }
//! emits { "сработала" }
//! ```
//!
//! `params` возвращает таблицу значений по умолчанию; у предмета значения лежат в
//! `me.params` — значения уровня поверх умолчаний, только для чтения. Редактор читает те
//! же строки без запуска (разбором дерева), поэтому в объявлении — только числа и строки.

use std::sync::{Arc, Mutex};

use mlua::{Lua, Table, Value};

use crate::PropValue;

/// Вид параметра: что редактор покажет в карточке.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    /// Число секунд.
    Seconds,
    Number,
    Flag,
    Text,
    /// Имя предмета уровня (проверяется при загрузке уровня, как цели проводов).
    Thing,
    /// Путь к звуку.
    Sound,
}

impl ParamKind {
    /// Имя функции объявления: `seconds`, `number`…
    pub fn word(self) -> &'static str {
        match self {
            Self::Seconds => "seconds",
            Self::Number => "number",
            Self::Flag => "flag",
            Self::Text => "text",
            Self::Thing => "thing",
            Self::Sound => "sound",
        }
    }

    pub(crate) fn of_word(w: &str) -> Option<Self> {
        Some(match w {
            "seconds" => Self::Seconds,
            "number" => Self::Number,
            "flag" => Self::Flag,
            "text" => Self::Text,
            "thing" => Self::Thing,
            "sound" => Self::Sound,
            _ => return None,
        })
    }

    /// Подходит ли значение из уровня.
    pub fn takes(self, v: &PropValue) -> bool {
        matches!(
            (self, v),
            (Self::Seconds | Self::Number, PropValue::Number(_))
                | (Self::Flag, PropValue::Flag(_))
                | (Self::Text | Self::Thing | Self::Sound, PropValue::Text(_))
        )
    }

    /// Все виды по порядку (каталог, тесты).
    pub const ALL: [Self; 6] = [
        Self::Seconds,
        Self::Number,
        Self::Flag,
        Self::Text,
        Self::Thing,
        Self::Sound,
    ];
}

/// Параметр, объявленный в `params { }`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamDecl {
    pub name: String,
    pub kind: ParamKind,
    pub default: PropValue,
    /// Подпись в карточке («Задержка»); пусто — имя.
    pub title: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Что объявил файл при загрузке.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declared {
    pub params: Vec<ParamDecl>,
    pub emits: Vec<String>,
}

/// Что не так со значениями уровня.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamProblem {
    /// В уровне есть ключ, которого скрипт не объявил (опечатка или старый параметр).
    Unknown(String),
    /// Значение не того вида: у `delay` в уровне текст, а нужно число.
    WrongKind { name: String, want: ParamKind },
}

impl ParamProblem {
    /// Ошибка (не предупреждение): поведение с ним не загружается как задумано.
    pub fn is_error(&self) -> bool {
        matches!(self, Self::WrongKind { .. })
    }
}

impl std::fmt::Display for ParamProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(n) => write!(f, "параметра «{n}» скрипт не объявил в params"),
            Self::WrongKind { name, want } => {
                write!(f, "параметр «{name}»: нужно {}", kind_text(*want))
            }
        }
    }
}

fn kind_text(k: ParamKind) -> &'static str {
    match k {
        ParamKind::Seconds => "число секунд",
        ParamKind::Number => "число",
        ParamKind::Flag => "да или нет",
        ParamKind::Text => "текст",
        ParamKind::Thing => "имя предмета",
        ParamKind::Sound => "путь к звуку",
    }
}

/// Значения параметров предмета: умолчания, поверх — значения уровня подходящего вида.
pub fn resolve(
    decls: &[ParamDecl],
    level: &[(String, PropValue)],
) -> (Vec<(String, PropValue)>, Vec<ParamProblem>) {
    let mut out: Vec<(String, PropValue)> = decls
        .iter()
        .map(|d| (d.name.clone(), d.default.clone()))
        .collect();
    let mut problems = Vec::new();
    for (k, v) in level {
        let Some(d) = decls.iter().find(|d| &d.name == k) else {
            problems.push(ParamProblem::Unknown(k.clone()));
            continue;
        };
        if !d.kind.takes(v) {
            problems.push(ParamProblem::WrongKind {
                name: k.clone(),
                want: d.kind,
            });
            continue;
        }
        if let Some(slot) = out.iter_mut().find(|(n, _)| n == k) {
            slot.1 = v.clone();
        }
    }
    (out, problems)
}

/// Метка таблицы-описания параметра.
const MARK: &str = "__param";

/// `seconds(0.5, "Задержка")`, `number(1, "Урон", 0, 10)`… — глобальные функции: таблица
/// с описанием, которую понимает `params`.
pub(crate) fn install_kinds(lua: &Lua) -> mlua::Result<()> {
    for kind in ParamKind::ALL {
        let word = kind.word();
        let f = lua.create_function(
            move |lua, (v, title, min, max): (Value, Option<String>, Option<f64>, Option<f64>)| {
                let ok = match kind {
                    ParamKind::Seconds | ParamKind::Number => as_num(&v).is_some(),
                    ParamKind::Flag => v.is_boolean(),
                    _ => v.is_string(),
                };
                if !ok {
                    return Err(mlua::Error::runtime(format!(
                        "{word}(…): первым идёт значение по умолчанию — {}",
                        kind_text(kind)
                    )));
                }
                let t = lua.create_table()?;
                t.raw_set(MARK, word)?;
                t.raw_set("default", v)?;
                t.raw_set("title", title.unwrap_or_default())?;
                t.raw_set("min", min)?;
                t.raw_set("max", max)?;
                Ok(t)
            },
        )?;
        lua.globals().raw_set(word, f)?;
    }
    Ok(())
}

/// Функции `params` и `emits` одного файла: складывают объявления в `into`.
pub(crate) fn install_decl(
    lua: &Lua,
    env: &Table,
    into: &Arc<Mutex<Declared>>,
) -> mlua::Result<()> {
    let d = Arc::clone(into);
    let params = lua.create_function(move |lua, t: Table| {
        let mut found = Vec::new();
        for pair in t.pairs::<String, Value>() {
            let (name, v) = pair?;
            found.push(decl_of(&name, &v)?);
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let defaults = lua.create_table()?;
        for p in &found {
            defaults.raw_set(p.name.as_str(), prop_to_lua(lua, &p.default)?)?;
        }
        if let Ok(mut d) = d.lock() {
            for p in found {
                d.params.retain(|q| q.name != p.name);
                d.params.push(p);
            }
        }
        Ok(defaults)
    })?;
    let d = Arc::clone(into);
    let emits = lua.create_function(move |_, t: Table| {
        let mut names = Vec::new();
        for v in t.sequence_values::<String>() {
            names.push(v?);
        }
        if let Ok(mut d) = d.lock() {
            for n in names {
                if !d.emits.contains(&n) {
                    d.emits.push(n);
                }
            }
        }
        Ok(())
    })?;
    env.raw_set("params", params)?;
    env.raw_set("emits", emits)
}

fn decl_of(name: &str, v: &Value) -> mlua::Result<ParamDecl> {
    let plain = |kind, default| ParamDecl {
        name: name.to_owned(),
        kind,
        default,
        title: String::new(),
        min: None,
        max: None,
    };
    Ok(match v {
        Value::Table(t) => {
            let word: Option<String> = t.raw_get(MARK)?;
            let kind = word
                .as_deref()
                .and_then(ParamKind::of_word)
                .ok_or_else(|| {
                    mlua::Error::runtime(format!(
                        "params: «{name}» — нужно число, да/нет, текст или seconds(…), number(…)…"
                    ))
                })?;
            let default = match t.raw_get::<Value>("default")? {
                Value::Boolean(b) => PropValue::Flag(b),
                Value::String(s) => PropValue::Text(s.to_string_lossy()),
                other => PropValue::Number(as_num(&other).unwrap_or(0.0)),
            };
            ParamDecl {
                name: name.to_owned(),
                kind,
                default,
                title: t.raw_get::<Option<String>>("title")?.unwrap_or_default(),
                min: t.raw_get("min")?,
                max: t.raw_get("max")?,
            }
        }
        Value::Boolean(b) => plain(ParamKind::Flag, PropValue::Flag(*b)),
        Value::String(s) => plain(ParamKind::Text, PropValue::Text(s.to_string_lossy())),
        other => match as_num(other) {
            Some(n) => plain(ParamKind::Number, PropValue::Number(n)),
            None => {
                return Err(mlua::Error::runtime(format!(
                    "params: «{name}» — нужно число, да/нет или текст"
                )));
            }
        },
    })
}

/// Число Luau: целое или дробное.
fn as_num(v: &Value) -> Option<f64> {
    match v {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

pub(crate) fn prop_to_lua(lua: &Lua, v: &PropValue) -> mlua::Result<Value> {
    Ok(match v {
        PropValue::Flag(b) => Value::Boolean(*b),
        PropValue::Number(n) => Value::Number(*n),
        PropValue::Text(t) => Value::String(lua.create_string(t)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActorIn, HeroIn, Scripts};

    const TRAP: &str = r#"
        local P = params {
            delay = seconds(0.5, "Задержка"),
            dmg = number(1, "Урон", 0, 10),
            on = flag(true, "Включено"),
            target = thing("", "Цель"),
            speed = 2,
        }
        emits { "сработала", "сломалась" }
        function update(me, hero, dt)
            me.seen = me.params.delay + me.params.dmg + P.speed
            me.target = me.params.target
            me.props.touched = (me.props.touched or 0) + 1
        end
    "#;

    fn run(s: &mut Scripts, a: &crate::Actor) {
        s.run(a, &ActorIn::default(), &HeroIn::default(), 0.016);
    }

    fn num(s: &Scripts, a: &crate::Actor, k: &str) -> Option<f64> {
        s.state(a).into_iter().find_map(|(n, v)| match v {
            PropValue::Number(x) if n == k => Some(x),
            _ => None,
        })
    }

    #[test]
    fn params_and_emits_are_declared() {
        let mut s = Scripts::new();
        let id = s.load_text("trap.luau", TRAP);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let d = s.declared(id).unwrap();
        let names: Vec<&str> = d.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["delay", "dmg", "on", "speed", "target"]);
        let dmg = d.params.iter().find(|p| p.name == "dmg").unwrap();
        assert_eq!(
            (dmg.kind, dmg.title.as_str(), dmg.min, dmg.max),
            (ParamKind::Number, "Урон", Some(0.0), Some(10.0))
        );
        assert_eq!(d.emits, ["сработала", "сломалась"]);
    }

    #[test]
    fn level_values_go_over_defaults_and_are_read_only() {
        let mut s = Scripts::new();
        let id = s.load_text("trap.luau", TRAP);
        let a = s.actor(id).unwrap();
        run(&mut s, &a);
        assert_eq!(num(&s, &a, "seen"), Some(0.5 + 1.0 + 2.0));
        let problems = s.set_params(
            &a,
            &[
                ("delay".into(), PropValue::Number(2.0)),
                ("dmg".into(), PropValue::Text("много".into())),
                ("dlay".into(), PropValue::Number(1.0)),
                ("target".into(), PropValue::Text("дверь".into())),
            ],
        );
        assert_eq!(
            problems,
            [
                ParamProblem::WrongKind {
                    name: "dmg".into(),
                    want: ParamKind::Number
                },
                ParamProblem::Unknown("dlay".into()),
            ]
        );
        assert!(problems[0].is_error() && !problems[1].is_error());
        run(&mut s, &a);
        assert_eq!(num(&s, &a, "seen"), Some(2.0 + 1.0 + 2.0));
        // Писать в me.params нельзя.
        let id2 = s.load_text("write.luau", "function update(me) me.params.delay = 1 end");
        let b = s.actor(id2).unwrap();
        run(&mut s, &b);
        assert!(s.error_of(&b).is_some(), "запись в me.params — ошибка");
    }

    #[test]
    fn behaviours_of_one_thing_share_props_not_me() {
        let mut s = Scripts::new();
        let id = s.load_text("trap.luau", TRAP);
        let a = s.actor(id).unwrap();
        let b = s.actor_beside(id, &a).unwrap();
        s.set_props(&a, &[("touched".into(), PropValue::Number(10.0))], &[]);
        run(&mut s, &a);
        run(&mut s, &b);
        // props общие: оба поведения прибавили к одному числу.
        let id3 = s.load_text(
            "read.luau",
            "function update(me) me.got = me.props.touched end",
        );
        let c = s.actor_beside(id3, &a).unwrap();
        run(&mut s, &c);
        assert_eq!(num(&s, &c, "got"), Some(12.0));
        // А свои поля — у каждого свои: params у поведений тоже свои.
        let _ = s.set_params(&b, &[("delay".into(), PropValue::Number(5.0))]);
        run(&mut s, &a);
        run(&mut s, &b);
        assert_eq!(num(&s, &a, "seen"), Some(3.5));
        assert_eq!(num(&s, &b, "seen"), Some(8.0));
        assert!(num(&s, &c, "seen").is_none());
    }

    #[test]
    fn step_object_runs_behaviours_in_order() {
        let mut s = Scripts::new();
        let walk = s.load_text("walk.luau", "function update(me) me.x = me.x + 1 end");
        let look = s.load_text(
            "look.luau",
            "function update(me) me.saw = me.x; me.hidden = true end",
        );
        let stuck = s.load_text("stuck.luau", "function update(me) while true do end end");
        let a = s.actor(walk).unwrap();
        let b = s.actor_beside(look, &a).unwrap();
        let c = s.actor_beside(stuck, &a).unwrap();
        let input = ActorIn {
            x: 2.0,
            ..ActorIn::default()
        };
        let out = s.step_object(&[a, b, c], &[], &input, &HeroIn::default(), 0.016);
        // Второе поведение видит сдвиг первого; «спрятан» — от второго; третье зациклилось
        // и оборвано, но решения первых двух остались.
        assert_eq!(out.x, Some(3.0));
        assert!(out.hidden);
        assert!(
            s.errors().iter().any(|e| e.contains("stuck.luau")),
            "{:?}",
            s.errors()
        );
    }

    #[test]
    fn bad_declarations_are_load_errors() {
        let mut s = Scripts::new();
        s.load_text(
            "a.luau",
            "params { x = seconds(\"много\") }\nfunction update() end",
        );
        s.load_text("b.luau", "params { x = {} }\nfunction update() end");
        let e = s.errors();
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e[0].contains("seconds"), "{e:?}");
    }
}
