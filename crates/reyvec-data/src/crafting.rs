//! Крафт и цепочки (Иг.4, `docs/roadmap/posle-fabriki.md`): рецепты «из чего → что,
//! где, сколько времени» и проверка цепочек без запуска игры.
//!
//! Таблица [`RECIPES`] (`data/recepty.rtable`): строка — рецепт. Столбцы:
//!
//! - `vyhod` — что получается (строка таблицы предметов), `skolko` — сколько штук
//!   (по умолчанию 1);
//! - `iz` — вложенный список: `chto` (предмет) и `skolko` (сколько нужно);
//! - `stanciya` — где делают: «печь», «кузня» (пусто — в руках), `vremya` — секунд.
//!
//! Сочетания вещей (Жн.6, `sochetaniya`) — тоже рецепты: две вещи в руках → результат.
//! [`chains`] рисует текстом дерево «клинок ← слиток ← руда» и сколько сырья нужно на
//! одну штуку; [`check`] находит круги («руда из слитка, слиток из руды») и рецепты без
//! входов. Есть ли сырьё на уровнях, знает только проверка уровней
//! (`reyvec_scene::passage`): она говорит, где цепочка рвётся.

use crate::{Data, Problem, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Имя таблицы рецептов.
pub const RECIPES: &str = "recepty";

/// Рецепт: что получается, из чего, где и сколько времени.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    /// Имя строки (у сочетаний — `a+b`).
    pub id: String,
    /// Предмет, который получается.
    pub out: String,
    pub count: f64,
    /// Входы: предмет и сколько штук.
    pub inputs: Vec<(String, f64)>,
    /// Где делают; пусто — в руках.
    pub station: String,
    /// Секунд на одну варку.
    pub time: f64,
    /// Сочетание вещей (Жн.6), а не строка таблицы рецептов.
    pub combo: bool,
}

/// Все рецепты проекта: строки [`RECIPES`] и сочетания вещей.
pub fn recipes(data: &Data) -> Vec<Recipe> {
    let mut out = Vec::new();
    if let Some(table) = data.tables.get(RECIPES) {
        for row in &table.rows {
            let v = table.resolved(row);
            let text = |m: &BTreeMap<String, Value>, k: &str| {
                m.get(k)
                    .and_then(Value::as_text)
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let num = |m: &BTreeMap<String, Value>, k: &str, d: f64| {
                m.get(k)
                    .and_then(Value::as_number)
                    .filter(|n| n.is_finite() && *n > 0.0)
                    .unwrap_or(d)
            };
            let inputs = match v.get("iz") {
                Some(Value::List(items)) => items
                    .iter()
                    .map(|i| (text(i, "chto"), num(i, "skolko", 1.0)))
                    .filter(|(id, _)| !id.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            out.push(Recipe {
                id: row.id.clone(),
                out: text(&v, "vyhod"),
                count: num(&v, "skolko", 1.0),
                inputs,
                station: text(&v, "stanciya"),
                time: num(&v, "vremya", 0.0),
                combo: false,
            });
        }
    }
    for c in crate::items::combos(data) {
        out.push(Recipe {
            id: format!("{}+{}", c.a, c.b),
            out: c.result,
            count: 1.0,
            inputs: vec![(c.a, 1.0), (c.b, 1.0)],
            station: String::new(),
            time: 0.0,
            combo: true,
        });
    }
    out
}

/// Таблицы папки `data` проекта (для команд без окна); ошибки чтения — в «Проверить
/// проект».
pub fn load(dir: &std::path::Path) -> Data {
    Data::load_dir(dir).0
}

/// Сырьё: что рецепты берут, но ни один рецепт не делает. Ключ — предмет, значение —
/// для чего он нужен (выходы рецептов).
pub fn raw(recipes: &[Recipe]) -> BTreeMap<String, BTreeSet<String>> {
    let made: BTreeSet<&str> = recipes.iter().map(|r| r.out.as_str()).collect();
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in recipes {
        for (i, _) in &r.inputs {
            if !made.contains(i.as_str()) {
                out.entry(i.clone()).or_default().insert(r.out.clone());
            }
        }
    }
    out
}

/// Название предмета для людей (из таблицы предметов), иначе имя строки.
fn title(names: &BTreeMap<String, String>, id: &str) -> String {
    names.get(id).cloned().unwrap_or_else(|| id.to_owned())
}

/// Первый круг в рецептах: предметы по порядку, первый повторён в конце.
fn find_loop(recipes: &[Recipe]) -> Option<Vec<String>> {
    let mut makes: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in recipes {
        makes
            .entry(r.out.as_str())
            .or_default()
            .extend(r.inputs.iter().map(|(i, _)| i.as_str()));
    }
    fn walk<'a>(
        at: &'a str,
        makes: &BTreeMap<&'a str, Vec<&'a str>>,
        path: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Option<Vec<String>> {
        if let Some(k) = path.iter().position(|p| *p == at) {
            let mut l: Vec<String> = path[k..].iter().map(|s| s.to_string()).collect();
            l.push(at.to_owned());
            return Some(l);
        }
        if !done.insert(at) {
            return None;
        }
        path.push(at);
        for next in makes.get(at).into_iter().flatten() {
            if let Some(l) = walk(next, makes, path, done) {
                return Some(l);
            }
        }
        path.pop();
        None
    }
    let mut done = BTreeSet::new();
    makes
        .keys()
        .find_map(|start| walk(start, &makes, &mut Vec::new(), &mut done))
}

/// Проверка рецептов для «Проверить проект»: круг в цепочке — ошибка, рецепт без
/// входов или без выхода — ошибка строки.
pub fn check(data: &Data) -> Vec<Problem> {
    let all = recipes(data);
    if all.iter().all(|r| r.combo) {
        return Vec::new();
    }
    let file = data.file(RECIPES);
    let names = names(data);
    let mut out = Vec::new();
    for r in all.iter().filter(|r| !r.combo) {
        if r.out.is_empty() {
            out.push(Problem::error(
                &file,
                &r.id,
                "vyhod пусто — что получается?",
            ));
        }
        if r.inputs.is_empty() {
            out.push(Problem::error(
                &file,
                &r.id,
                "iz пусто — из чего делать? Сырьё не пишется рецептом, оно лежит на уровнях",
            ));
        }
    }
    if let Some(l) = find_loop(&all) {
        let text: Vec<String> = l
            .iter()
            .map(|i| format!("«{}»", title(&names, i)))
            .collect();
        out.push(Problem::error(
            &file,
            "",
            format!("цепочка идёт по кругу: {}", text.join(" ← ")),
        ));
    }
    out
}

fn names(data: &Data) -> BTreeMap<String, String> {
    crate::items::items(data)
        .into_iter()
        .map(|i| (i.id, i.name))
        .collect()
}

/// Дерево цепочек словами: для каждого конечного предмета (его ничто не берёт) — из
/// чего он делается, до сырья, и сколько сырья уходит на одну штуку.
pub fn chains(data: &Data) -> String {
    let all = recipes(data);
    if all.is_empty() {
        return format!("Рецептов нет: таблицы {RECIPES} и сочетаний в проекте нет.");
    }
    let names = names(data);
    let used: BTreeSet<&str> = all
        .iter()
        .flat_map(|r| r.inputs.iter().map(|(i, _)| i.as_str()))
        .collect();
    let finals: BTreeSet<&str> = all
        .iter()
        .map(|r| r.out.as_str())
        .filter(|o| !o.is_empty() && !used.contains(o))
        .collect();
    if find_loop(&all).is_some() {
        return "Цепочка идёт по кругу — дерево не построить, см. «Проверить проект».".into();
    }
    let mut lines = Vec::new();
    for f in finals {
        let mut need: BTreeMap<String, f64> = BTreeMap::new();
        tree(&all, &names, f, 1.0, 0, &mut lines, &mut need);
        let total: Vec<String> = need
            .iter()
            .map(|(i, n)| format!("{} {}", amount(*n), title(&names, i)))
            .collect();
        lines.push(format!(
            "  сырья на одну штуку «{}»: {}",
            title(&names, f),
            total.join(", ")
        ));
    }
    lines.join("\n")
}

fn amount(n: f64) -> String {
    if (n - n.round()).abs() < 1e-9 {
        format!("{}", n.round() as i64)
    } else {
        format!("{n:.2}")
    }
}

/// Строки дерева от предмета `id`: `n` штук, отступ `depth`; сырьё копится в `need`.
fn tree(
    all: &[Recipe],
    names: &BTreeMap<String, String>,
    id: &str,
    n: f64,
    depth: usize,
    lines: &mut Vec<String>,
    need: &mut BTreeMap<String, f64>,
) {
    let pad = "  ".repeat(depth);
    let lead = if depth == 0 {
        String::new()
    } else {
        format!("{} × ", amount(n))
    };
    match all.iter().find(|r| r.out == id) {
        Some(r) => {
            let place = if r.combo {
                "сочетание в руках".to_owned()
            } else if r.station.is_empty() {
                "в руках".to_owned()
            } else {
                r.station.clone()
            };
            let time = if r.time > 0.0 {
                format!(", {} с", amount(r.time))
            } else {
                String::new()
            };
            let batch = if r.count > 1.0 {
                format!(", за раз {}", amount(r.count))
            } else {
                String::new()
            };
            lines.push(format!(
                "{pad}{lead}{} ← {place}{time}{batch}",
                title(names, id)
            ));
            for (i, k) in &r.inputs {
                tree(all, names, i, n * k / r.count, depth + 1, lines, need);
            }
        }
        None => {
            lines.push(format!("{pad}{lead}{} (сырьё)", title(names, id)));
            *need.entry(id.to_owned()).or_default() += n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &str = r#"(format: "reyvec-table", version: 1, title: "Предметы",
        columns: [(id: "name", title: "Название", kind: Text)],
        rows: [(id: "ruda", values: {"name": "Руда"}), (id: "slitok", values: {"name": "Слиток"}),
               (id: "klinok", values: {"name": "Клинок"}), (id: "ugol", values: {"name": "Уголь"})])"#;

    fn data(rows: &str) -> Data {
        let r = format!(
            r#"(format: "reyvec-table", version: 1, title: "Рецепты",
            columns: [(id: "vyhod", title: "Что", kind: Ref("predmety")), (id: "skolko", title: "Сколько", kind: Int(min: 1)),
                (id: "iz", title: "Из", kind: List([(id: "chto", title: "Что", kind: Ref("predmety")), (id: "skolko", title: "Сколько", kind: Int(min: 1))])),
                (id: "stanciya", title: "Где", kind: Text), (id: "vremya", title: "Время", kind: Float(min: 0))],
            rows: [{rows}])"#
        );
        Data::from_texts(&[("predmety.rtable", ITEMS), ("recepty.rtable", &r)]).0
    }

    /// Руда → слиток → клинок: дерево словами и сколько руды и угля на клинок.
    #[test]
    fn the_chain_is_drawn_down_to_raw_goods() {
        let d = data(
            r#"(id: "slitok", values: {"vyhod": "slitok", "skolko": 2, "iz": [{"chto": "ruda", "skolko": 3}, {"chto": "ugol", "skolko": 1}], "stanciya": "печь", "vremya": 5.0}),
               (id: "klinok", values: {"vyhod": "klinok", "iz": [{"chto": "slitok", "skolko": 2}], "stanciya": "кузня", "vremya": 4.0})"#,
        );
        assert!(check(&d).is_empty(), "{:?}", check(&d));
        let text = chains(&d);
        assert!(text.contains("Клинок ← кузня, 4 с"), "{text}");
        assert!(
            text.contains("  2 × Слиток ← печь, 5 с, за раз 2"),
            "{text}"
        );
        assert!(text.contains("    3 × Руда (сырьё)"), "{text}");
        assert!(
            text.contains("сырья на одну штуку «Клинок»: 3 Руда, 1 Уголь"),
            "{text}"
        );
        let raw = raw(&recipes(&d));
        assert_eq!(raw.keys().cloned().collect::<Vec<_>>(), ["ruda", "ugol"]);
    }

    /// Круг «слиток из клинка, клинок из слитка» и рецепт без входов — ошибки.
    #[test]
    fn a_loop_and_an_empty_recipe_are_errors() {
        let d = data(
            r#"(id: "slitok", values: {"vyhod": "slitok", "iz": [{"chto": "klinok", "skolko": 1}]}),
               (id: "klinok", values: {"vyhod": "klinok", "iz": [{"chto": "slitok", "skolko": 1}]}),
               (id: "ugol", values: {"vyhod": "ugol"})"#,
        );
        let found = check(&d);
        assert!(
            found
                .iter()
                .any(|p| !p.warning && p.text.contains("по кругу")),
            "{found:?}"
        );
        assert!(found.iter().any(|p| p.place == "ugol"), "{found:?}");
        assert!(chains(&d).contains("по кругу"));
        assert!(d.check().iter().any(|p| p.text.contains("по кругу")));
    }
}
