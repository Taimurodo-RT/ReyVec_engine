//! Условия сюжета: выражения Luau только для чтения (решение 0023).
//!
//! Условие `kuznec.znakom and money >= 10` превращается в функцию `return (…)` один раз,
//! при загрузке. Перед проверкой ей дают окружение из переменных мира: имя с точками
//! становится вложенными таблицами (`kuznec.znakom` → `kuznec = { znakom = … }`), задания —
//! `quest.<имя>.state` (`"none"`, `"active"`, `"done"`, `"failed"`) и `quest.<имя>.stage`.
//! Математика и строки Luau доступны, запись в глобальные — нет (песочница).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use mlua::{Function, Lua, Table, VmState};

use crate::State;
use crate::format::Value;

/// Сколько раз Luau может прерваться внутри одного условия, прежде чем его оборвут
/// (вечный цикл в условии невозможен без функций, но строки бывают тяжёлыми).
const BUDGET: u32 = 10_000;

/// Набор разобранных условий.
pub struct Conditions {
    lua: Lua,
    /// Имена персонажей: у каждого есть `memory.<имя>` и `relation.<имя>` (Сю.9).
    pub(crate) characters: Vec<String>,
    /// Имена заданий: у каждого есть `quest.<имя>`, и у не начатого — `state = "none"`.
    pub(crate) quests: Vec<String>,
    compiled: HashMap<String, Result<Function, String>>,
    left: Arc<AtomicU32>,
}

impl Default for Conditions {
    fn default() -> Self {
        Self::new()
    }
}

impl Conditions {
    pub fn new() -> Self {
        let lua = Lua::new();
        if let Err(e) = lua.sandbox(true) {
            tracing::warn!("песочница Luau для условий: {e}");
        }
        let _ = lua.set_memory_limit(16 << 20);
        let left = Arc::new(AtomicU32::new(BUDGET));
        let l = Arc::clone(&left);
        lua.set_interrupt(move |_| {
            if l.fetch_sub(1, Ordering::Relaxed) <= 1 {
                return Err(mlua::Error::runtime("условие считается слишком долго"));
            }
            Ok(VmState::Continue)
        });
        Self {
            lua,
            characters: Vec::new(),
            quests: Vec::new(),
            compiled: HashMap::new(),
            left,
        }
    }

    /// Разбирает условие (один раз на текст). Ошибка разбора — текстом.
    pub fn compile(&mut self, expr: &str) -> Result<(), String> {
        if !self.compiled.contains_key(expr) {
            let f = self
                .lua
                .load(format!("return ({expr})"))
                .set_name("условие")
                .into_function()
                .map_err(|e| clean(&e));
            self.compiled.insert(expr.to_string(), f);
        }
        self.compiled[expr].clone().map(|_| ())
    }

    /// Истинно ли условие при этом состоянии мира. Пустое — истинно. Ответ не
    /// «да/нет» (например, `nil` от опечатки в имени) — ошибка.
    pub fn eval(&mut self, expr: &str, state: &State) -> Result<bool, String> {
        if expr.trim().is_empty() {
            return Ok(true);
        }
        self.compile(expr)?;
        let f = self.compiled[expr].clone()?;
        let env = self.env(state).map_err(|e| clean(&e))?;
        f.set_environment(env).map_err(|e| clean(&e))?;
        self.left.store(BUDGET, Ordering::Relaxed);
        let out: mlua::Value = f.call(()).map_err(|e| clean(&e))?;
        match out {
            mlua::Value::Boolean(b) => Ok(b),
            mlua::Value::Nil => Err(format!(
                "«{expr}» дало nil: нет такой переменной? (переменные — в story/vars.rvars)"
            )),
            other => Err(format!(
                "«{expr}» дало {}, а нужно да/нет",
                other.type_name()
            )),
        }
    }

    fn env(&self, state: &State) -> mlua::Result<Table> {
        let env = self.lua.create_table()?;
        for (name, value) in &state.vars {
            let mut t = env.clone();
            let mut parts = name.split('.').peekable();
            while let Some(p) = parts.next() {
                if parts.peek().is_none() {
                    t.raw_set(p, self.value(value)?)?;
                } else {
                    let inner = match t.raw_get::<mlua::Value>(p)? {
                        mlua::Value::Table(inner) => inner,
                        _ => {
                            let inner = self.lua.create_table()?;
                            t.raw_set(p, &inner)?;
                            inner
                        }
                    };
                    t = inner;
                }
            }
        }
        let quests = self.lua.create_table()?;
        for id in &self.quests {
            let t = self.lua.create_table()?;
            t.raw_set("state", "none")?;
            t.raw_set("stage", "")?;
            quests.raw_set(id.as_str(), t)?;
        }
        for (id, q) in &state.quests {
            let t = self.lua.create_table()?;
            t.raw_set("state", q.status.name())?;
            t.raw_set("stage", q.stage.as_str())?;
            quests.raw_set(id.as_str(), t)?;
        }
        env.raw_set("quest", quests)?;
        // Память и отношения (Сю.9): чего персонаж не помнит — false, отношение без
        // записи — 0, а не nil (иначе каждое условие пришлось бы писать с `or`).
        let no = self.lua.create_table()?;
        no.raw_set(
            "__index",
            self.lua
                .create_function(|_, _: mlua::MultiValue| Ok(false))?,
        )?;
        let zero = self.lua.create_table()?;
        zero.raw_set(
            "__index",
            self.lua.create_function(|_, _: mlua::MultiValue| Ok(0))?,
        )?;
        let memory = self.lua.create_table()?;
        let relation = self.lua.create_table()?;
        for npc in &self.characters {
            let facts = self.lua.create_table()?;
            let rel = self.lua.create_table()?;
            if let Some(m) = state.memory.get(npc) {
                for f in &m.facts {
                    facts.raw_set(f.key.as_str(), true)?;
                }
                for (whom, n) in &m.relations {
                    rel.raw_set(whom.as_str(), *n)?;
                }
            }
            facts.set_metatable(Some(no.clone()))?;
            rel.set_metatable(Some(zero.clone()))?;
            memory.raw_set(npc.as_str(), facts)?;
            relation.raw_set(npc.as_str(), rel)?;
        }
        env.raw_set("memory", memory)?;
        env.raw_set("relation", relation)?;
        self.game_words(&env, &state.game)?;
        let meta = self.lua.create_table()?;
        meta.raw_set("__index", self.lua.globals())?;
        env.set_metatable(Some(meta))?;
        Ok(env)
    }

    /// Слова условий о памяти игры (Жн.4): `has("klyuch")`, `has("monety", 3)` — есть
    /// предмет (`item.<имя>` не меньше); `can("dash")` — открыто умение; `flag("most")` —
    /// запись «да», не ноль и не пустая; `count("kills")` — число записи (нет — 0).
    fn game_words(&self, env: &Table, game: &BTreeMap<String, Value>) -> mlua::Result<()> {
        fn number(v: Option<&Value>) -> f64 {
            match v {
                Some(Value::Int(i)) => *i as f64,
                Some(Value::Float(f)) => *f,
                Some(Value::Bool(true)) => 1.0,
                _ => 0.0,
            }
        }
        let g = Arc::new(game.clone());
        let m = Arc::clone(&g);
        env.raw_set(
            "has",
            self.lua
                .create_function(move |_, (id, n): (String, Option<f64>)| {
                    Ok(number(m.get(&format!("item.{id}"))) >= n.unwrap_or(1.0))
                })?,
        )?;
        let m = Arc::clone(&g);
        env.raw_set(
            "can",
            self.lua
                .create_function(move |_, (id, n): (String, Option<u32>)| {
                    // `can("dash", 2)` — умение не ниже второго уровня (Жн.3).
                    let level = m.get(&format!("ability.{id}")).map_or(0, Value::level);
                    Ok(level >= n.unwrap_or(1).max(1))
                })?,
        )?;
        let m = Arc::clone(&g);
        env.raw_set(
            "flag",
            self.lua.create_function(move |_, name: String| {
                Ok(match m.get(&name) {
                    Some(Value::Bool(b)) => *b,
                    Some(Value::Text(t)) => !t.is_empty(),
                    v => number(v) != 0.0,
                })
            })?,
        )?;
        let m = g;
        env.raw_set(
            "count",
            self.lua
                .create_function(move |_, name: String| Ok(number(m.get(&name))))?,
        )?;
        Ok(())
    }

    fn value(&self, v: &Value) -> mlua::Result<mlua::Value> {
        Ok(match v {
            Value::Bool(b) => mlua::Value::Boolean(*b),
            Value::Int(i) => mlua::Value::Integer(*i),
            Value::Float(f) => mlua::Value::Number(*f),
            Value::Text(t) => mlua::Value::String(self.lua.create_string(t)?),
        })
    }
}

/// Ошибка Luau без служебного хвоста (стек вызовов).
fn clean(e: &mlua::Error) -> String {
    let s = e.to_string();
    s.lines().next().unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Жн.4: условия видят память игры — предметы, умения, отметки и числа.
    #[test]
    fn conditions_read_the_game_memory() {
        let mut c = Conditions::new();
        let mut state = State::default();
        let check = |c: &mut Conditions, s: &State, e: &str| c.eval(e, s).unwrap();
        assert!(!check(
            &mut c,
            &state,
            r#"has("klyuch") or can("dash") or flag("most")"#
        ));
        assert!(check(&mut c, &state, r#"count("kills") == 0"#));
        state.game.insert("item.klyuch".into(), Value::Int(2));
        state.game.insert("ability.dash".into(), Value::Bool(true));
        state
            .game
            .insert("ability.double_jump".into(), Value::Int(2));
        state.game.insert("most".into(), Value::Bool(true));
        state.game.insert("kills".into(), Value::Float(3.0));
        assert!(check(
            &mut c,
            &state,
            r#"has("klyuch", 2) and not has("klyuch", 3)"#
        ));
        assert!(check(&mut c, &state, r#"can("dash") and not can("ledge")"#));
        // Уровни умений (Жн.3).
        assert!(check(
            &mut c,
            &state,
            r#"can("double_jump", 2) and not can("double_jump", 3) and not can("dash", 2)"#
        ));
        assert!(check(
            &mut c,
            &state,
            r#"flag("most") and count("kills") >= 3"#
        ));
    }
}
