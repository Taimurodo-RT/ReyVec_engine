//! Прокачка (Иг.6, `docs/roadmap/posle-fabriki.md`): таблица уровней героя «сколько
//! опыта нужно → что даётся».
//!
//! Таблица [`LEVELS`] (`data/urovni.rtable`): строка — уровень, по порядку. Столбцы:
//!
//! - `opyt` — сколько опыта всего нужно, чтобы взять уровень (у первого обычно 0);
//! - `zdorove` — на сколько растёт здоровье героя;
//! - `predmet` — какой предмет даётся (строка таблицы предметов);
//! - `umenie` — какое умение открывается (`dash`, `double_jump`…).
//!
//! Опыт копится в памяти игры ключом [`XP`], уровень — [`LEVEL`]. Опыт дают враги со
//! свойством `opyt` (разбил — прибавилось). [`curve`] рисует кривую текстом, [`check`]
//! ищет уровни не по возрастанию и слишком резкие скачки.

use crate::{Data, Problem, Value};

/// Имя таблицы уровней.
pub const LEVELS: &str = "urovni";
/// Ключ памяти игры: сколько опыта набрано.
pub const XP: &str = "xp";
/// Ключ памяти игры: какой уровень взят (1 — первый).
pub const LEVEL: &str = "level";

/// Уровень героя из таблицы.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    pub id: String,
    pub name: String,
    /// Сколько опыта всего нужно.
    pub xp: f64,
    /// Прибавка к здоровью.
    pub health: u32,
    /// Предмет в награду (пусто — нет).
    pub item: String,
    /// Умение в награду (пусто — нет).
    pub ability: String,
}

/// Уровни по порядку строк; таблицы нет — пусто.
pub fn levels(data: &Data) -> Vec<Level> {
    let Some(table) = data.tables.get(LEVELS) else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .map(|row| {
            let v = table.resolved(row);
            let text = |k: &str| {
                v.get(k)
                    .and_then(Value::as_text)
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let num = |k: &str| {
                v.get(k)
                    .and_then(Value::as_number)
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .unwrap_or(0.0)
            };
            Level {
                id: row.id.clone(),
                name: text("name"),
                xp: num("opyt"),
                health: num("zdorove").round() as u32,
                item: text("predmet"),
                ability: text("umenie"),
            }
        })
        .collect()
}

/// Какой уровень (1, 2, …) даёт столько опыта; таблица пуста — 0.
pub fn level_for(levels: &[Level], xp: f64) -> usize {
    levels.iter().take_while(|l| xp + 1e-9 >= l.xp).count()
}

/// Где герой на лестнице уровней — для полоски опыта на экране.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Growth {
    /// Уровень с единицы.
    pub level: usize,
    /// Имя уровня из таблицы (пусто — нет).
    pub name: String,
    /// Опыта всего.
    pub xp: f64,
    /// С какого опыта начался этот уровень.
    pub from: f64,
    /// Сколько нужно на следующий; `None` — уровень последний.
    pub next: Option<f64>,
}

impl Growth {
    /// Сколько пройдено до следующего уровня, 0…1; последний уровень — 1.
    pub fn part(&self) -> f64 {
        match self.next {
            Some(n) if n > self.from => ((self.xp - self.from) / (n - self.from)).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }
}

/// Уровень и опыт героя по таблице; таблица пуста — `None`.
pub fn growth(levels: &[Level], xp: f64) -> Option<Growth> {
    let level = level_for(levels, xp).max(1);
    let here = levels.get(level - 1)?;
    Some(Growth {
        level,
        name: here.name.clone(),
        xp,
        from: here.xp,
        next: levels.get(level).map(|l| l.xp),
    })
}

/// Проверка для «Проверить проект»: опыт не растёт — ошибка строки; шаг до уровня в
/// три с лишним раза больше прошлого шага — предупреждение (игрок упрётся в стену).
pub fn check(data: &Data) -> Vec<Problem> {
    let all = levels(data);
    let file = data.file(LEVELS);
    let mut out = Vec::new();
    for k in 1..all.len() {
        let (a, b) = (&all[k - 1], &all[k]);
        if b.xp <= a.xp {
            out.push(Problem::error(
                &file,
                &b.id,
                format!(
                    "опыта нужно {} — не больше, чем для прошлого уровня ({})",
                    b.xp, a.xp
                ),
            ));
            continue;
        }
        if k >= 2 {
            let before = a.xp - all[k - 2].xp;
            let step = b.xp - a.xp;
            if before > 0.0 && step > 3.0 * before {
                out.push(Problem::warning(
                    &file,
                    &b.id,
                    format!(
                        "шаг до уровня {} — {} опыта, в {:.1} раза больше прошлого ({}): игрок упрётся в стену",
                        k + 1,
                        step,
                        step / before,
                        before
                    ),
                ));
            }
        }
    }
    out
}

/// Кривая опыта текстом: строка на уровень — сколько опыта всего, шаг от прошлого,
/// полоска длиной по опыту и награды. `per_enemy` > 0 — ещё сколько врагов разбить.
pub fn curve(data: &Data, per_enemy: f64) -> String {
    let all = levels(data);
    if all.is_empty() {
        return format!("Таблицы {LEVELS} (уровни героя) в проекте нет.");
    }
    let names: std::collections::BTreeMap<String, String> = crate::items::items(data)
        .into_iter()
        .map(|i| (i.id, i.name))
        .collect();
    let top = all.iter().map(|l| l.xp).fold(1.0, f64::max);
    let mut lines = vec!["Уровни героя (опыт всего, шаг, награды):".to_owned()];
    for (k, l) in all.iter().enumerate() {
        let step = if k == 0 { l.xp } else { l.xp - all[k - 1].xp };
        let bar = "█".repeat(((l.xp / top) * 30.0).round() as usize);
        let mut gifts = Vec::new();
        if l.health > 0 {
            gifts.push(format!("+{} здоровья", l.health));
        }
        if !l.item.is_empty() {
            gifts.push(format!("«{}»", names.get(&l.item).unwrap_or(&l.item)));
        }
        if !l.ability.is_empty() {
            gifts.push(format!("умение {}", l.ability));
        }
        let enemies = if per_enemy > 0.0 && step > 0.0 {
            format!(", врагов {:.0}", (step / per_enemy).ceil())
        } else {
            String::new()
        };
        lines.push(format!(
            "{:>2}. {:>6} (шаг {}{enemies}) {bar} {}",
            k + 1,
            l.xp,
            step,
            gifts.join(", ")
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn growth_shows_the_way_to_the_next_level() {
        let lv = |xp: f64| Level {
            xp,
            name: format!("{xp}"),
            ..Level::default()
        };
        let all = [lv(0.0), lv(10.0), lv(25.0)];
        let g = growth(&all, 15.0).unwrap();
        assert_eq!((g.level, g.from, g.next), (2, 10.0, Some(25.0)));
        assert!((g.part() - 1.0 / 3.0).abs() < 1e-9);
        let top = growth(&all, 99.0).unwrap();
        assert_eq!((top.level, top.next, top.part()), (3, None, 1.0));
        assert_eq!(growth(&[], 5.0), None);
    }

    use super::*;

    fn data(rows: &str) -> Data {
        let t = format!(
            r#"(format: "reyvec-table", version: 1, title: "Уровни",
            columns: [(id: "opyt", title: "Опыт", kind: Float(min: 0)), (id: "zdorove", title: "Здоровье", kind: Int(min: 0)),
                (id: "predmet", title: "Предмет", kind: Text), (id: "umenie", title: "Умение", kind: Text)],
            rows: [{rows}])"#
        );
        Data::from_texts(&[("urovni.rtable", &t)]).0
    }

    /// Уровень по опыту, кривая словами и что 3× скачок и убывание видны.
    #[test]
    fn levels_curve_and_check() {
        let d = data(
            r#"(id: "u1", values: {"opyt": 0}), (id: "u2", values: {"opyt": 10, "zdorove": 1}),
               (id: "u3", values: {"opyt": 25, "umenie": "dash"}), (id: "u4", values: {"opyt": 100})"#,
        );
        let all = levels(&d);
        assert_eq!(level_for(&all, 0.0), 1);
        assert_eq!(level_for(&all, 24.0), 2);
        assert_eq!(level_for(&all, 25.0), 3);
        assert_eq!(level_for(&all, 1e6), 4);
        let text = curve(&d, 5.0);
        assert!(text.contains(" 2.     10 (шаг 10, врагов 2)"), "{text}");
        assert!(
            text.contains("+1 здоровья") && text.contains("умение dash"),
            "{text}"
        );
        let found = check(&d);
        assert!(
            found
                .iter()
                .any(|p| p.warning && p.place == "u4" && p.text.contains("5.0 раза")),
            "{found:?}"
        );
        let d = data(r#"(id: "u1", values: {"opyt": 10}), (id: "u2", values: {"opyt": 5})"#);
        assert!(check(&d).iter().any(|p| !p.warning && p.place == "u2"));
    }
}
