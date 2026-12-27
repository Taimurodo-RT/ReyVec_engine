//! Способности героя (Иг.2, `docs/roadmap/posle-fabriki.md`): способность собирается
//! строкой таблицы из готовых эффектов, без кода.
//!
//! Таблица [`SKILLS`] (`data/sposobnosti.rtable`): строка — способность. Столбцы:
//!
//! - `name` — название; `deystvie` — своё действие сцены (`actions` в файле уровня),
//!   которым её делают;
//! - `nuzhno` — запись памяти игры, которая должна быть больше нуля (`ability.dash`,
//!   `item.ognivo`); пусто — можно всегда;
//! - `mana` — сколько маны стоит; `pauza` — перезарядка, секунды;
//! - `effekty` — вложенный список: `chto` (что делает, [`EFFECTS`]), `skolko` (сила) и
//!   `radius` (на каком расстоянии от героя, единиц сцены).
//!
//! «Огненный рывок» — три строки эффектов: `ryvok`, `podzhech` (радиус 0.3), `uron 1`.

use crate::{Data, Problem, Value};
use std::collections::BTreeMap;

/// Имя таблицы способностей.
pub const SKILLS: &str = "sposobnosti";

/// Что умеет эффект способности.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Ранит врагов рядом на `skolko`.
    Damage,
    /// Отбрасывает врагов рядом от героя со скоростью `skolko`.
    Push,
    /// Лечит героя на `skolko`.
    Heal,
    /// Рывок героя (как умение рывка, даже если оно закрыто).
    Dash,
    /// Огонь вокруг героя: материалы рядом нагреваются и загораются (Тв).
    Ignite,
    /// Холод вокруг героя: вода и материалы рядом замерзают (Тв).
    Freeze,
}

/// Имена эффектов в таблице.
pub const EFFECTS: [(&str, Effect); 6] = [
    ("uron", Effect::Damage),
    ("otbros", Effect::Push),
    ("lechenie", Effect::Heal),
    ("ryvok", Effect::Dash),
    ("podzhech", Effect::Ignite),
    ("zamorozit", Effect::Freeze),
];

/// Одна строка эффектов способности.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub what: Effect,
    pub amount: f64,
    pub radius: f64,
}

/// Способность.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skill {
    pub id: String,
    pub name: String,
    /// Своё действие сцены, которым её делают.
    pub action: String,
    /// Запись памяти, которая должна быть больше нуля; пусто — всегда.
    pub need: String,
    pub mana: f64,
    pub cooldown: f64,
    pub steps: Vec<Step>,
}

/// Радиус эффекта, если в строке не задан.
pub const RADIUS: f64 = 0.4;

fn effect(name: &str) -> Option<Effect> {
    EFFECTS
        .iter()
        .find(|(n, _)| *n == name.trim())
        .map(|(_, e)| *e)
}

fn text(m: &BTreeMap<String, Value>, k: &str) -> String {
    m.get(k)
        .and_then(Value::as_text)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn num(m: &BTreeMap<String, Value>, k: &str) -> Option<f64> {
    m.get(k)
        .and_then(Value::as_number)
        .filter(|n| n.is_finite())
}

/// Способности по порядку строк; эффекты с неизвестным именем пропускаются (их
/// называет [`check`]).
pub fn skills(data: &Data) -> Vec<Skill> {
    let Some(table) = data.tables.get(SKILLS) else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .map(|row| {
            let v = table.resolved(row);
            let steps = match v.get("effekty") {
                Some(Value::List(list)) => list
                    .iter()
                    .filter_map(|s| {
                        Some(Step {
                            what: effect(&text(s, "chto"))?,
                            amount: num(s, "skolko").unwrap_or(1.0).max(0.0),
                            radius: num(s, "radius").filter(|r| *r > 0.0).unwrap_or(RADIUS),
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Skill {
                id: row.id.clone(),
                name: text(&v, "name"),
                action: text(&v, "deystvie"),
                need: text(&v, "nuzhno"),
                mana: num(&v, "mana").unwrap_or(0.0).max(0.0),
                cooldown: num(&v, "pauza").unwrap_or(0.0).max(0.0),
                steps,
            }
        })
        .collect()
}

/// Проверка для «Проверить проект»: способность без действия или без эффектов —
/// ошибка строки, эффект с неизвестным именем — ошибка, два способа на одно действие —
/// предупреждение (сработает первый).
pub fn check(data: &Data) -> Vec<Problem> {
    let Some(table) = data.tables.get(SKILLS) else {
        return Vec::new();
    };
    let file = data.file(SKILLS);
    let mut out = Vec::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for row in &table.rows {
        let v = table.resolved(row);
        let action = text(&v, "deystvie");
        if action.is_empty() {
            out.push(Problem::error(
                &file,
                &row.id,
                "deystvie пусто — какой клавишей её делать? Имя своего действия из actions уровня",
            ));
        } else if let Some(first) = seen.get(&action) {
            out.push(Problem::warning(
                &file,
                &row.id,
                format!("действие «{action}» уже у «{first}»: сработает только «{first}»"),
            ));
        } else {
            seen.insert(action, row.id.clone());
        }
        let list = match v.get("effekty") {
            Some(Value::List(list)) => list.clone(),
            _ => Vec::new(),
        };
        if list.is_empty() {
            out.push(Problem::error(
                &file,
                &row.id,
                "effekty пусто — что она делает?",
            ));
        }
        for s in &list {
            let name = text(s, "chto");
            if effect(&name).is_none() {
                let known: Vec<&str> = EFFECTS.iter().map(|(n, _)| *n).collect();
                out.push(Problem::error(
                    &file,
                    &row.id,
                    format!("эффекта «{name}» нет; бывают: {}", known.join(", ")),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"(
        format: "reyvec-table",
        version: 1,
        columns: [
            (id: "name", kind: Text),
            (id: "deystvie", kind: Text),
            (id: "nuzhno", kind: Text),
            (id: "mana", kind: Float(min: 0)),
            (id: "pauza", kind: Float(min: 0)),
            (id: "effekty", kind: List([
                (id: "chto", kind: Text),
                (id: "skolko", kind: Float()),
                (id: "radius", kind: Float()),
            ])),
        ],
        rows: [
            (id: "ognennyj_ryvok", values: {"name": "Огненный рывок", "deystvie": "ogon", "mana": 3, "pauza": 1.5,
                "effekty": [{"chto": "ryvok"}, {"chto": "podzhech", "radius": 0.3}, {"chto": "uron", "skolko": 1}]}),
            (id: "lechenie", values: {"name": "Лечение", "deystvie": "ogon", "effekty": [{"chto": "lechit"}]}),
        ],
    )"#;

    fn data() -> Data {
        Data::from_texts(&[("sposobnosti.rtable", TABLE)]).0
    }

    #[test]
    fn a_skill_is_built_from_effect_rows() {
        let all = skills(&data());
        let s = &all[0];
        assert_eq!((s.action.as_str(), s.mana, s.cooldown), ("ogon", 3.0, 1.5));
        let what: Vec<Effect> = s.steps.iter().map(|s| s.what).collect();
        assert_eq!(what, [Effect::Dash, Effect::Ignite, Effect::Damage]);
        assert_eq!(s.steps[1].radius, 0.3);
        assert_eq!(s.steps[2].radius, RADIUS);
        let p: Vec<String> = check(&data()).into_iter().map(|p| p.text).collect();
        assert!(
            p.iter().any(|t| t.contains("эффекта «lechit» нет")),
            "{p:?}"
        );
        assert!(
            p.iter().any(|t| t.contains("уже у «ognennyj_ryvok»")),
            "{p:?}"
        );
    }
}
