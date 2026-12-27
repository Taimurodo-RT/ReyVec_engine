//! Правки файла набора `.rkit` (Кб.4) прямо в тексте: поля правила, порядок правил, новое
//! правило копией. Меняется только нужное поле нужного правила: комментарии над правилами
//! и остальной файл остаются.
//!
//! Образец правила в окне — три сетки 3 × 3 слов (`ниже`, `этаж`, `выше`); в файл он
//! пишется тремя строками по три слова, а образец из одних `*` — пустым списком.

use reyvec_blocks::{Along, Place, Rule, Turns, Variant, When};

use super::ron_edit::{fields, insert_item_at, items, num, remove_span, skip_ws, value_end};

/// Образец: три строки по три слова.
pub(crate) type Pattern = [[String; 3]; 3];

/// Образец правила из списка строк файла (пустой — все `*`, в середине `near` — `@`).
pub(crate) fn pattern(rows: &[String], center: bool) -> Pattern {
    let mut out: Pattern = Default::default();
    for (z, row) in out.iter_mut().enumerate() {
        let words: Vec<&str> = rows
            .get(z)
            .map(|r| r.split_whitespace().collect())
            .unwrap_or_default();
        for (x, w) in row.iter_mut().enumerate() {
            *w = words.get(x).map_or("*", |s| s).to_owned();
        }
    }
    if center {
        out[1][1] = "@".into();
    }
    out
}

/// Образец текстом для файла: `["* _ *", "* @ *", "* * *"]` или `[]`, если всё `*`.
pub(crate) fn pattern_value(p: &Pattern, center: bool) -> String {
    let any = p.iter().enumerate().all(|(z, row)| {
        row.iter()
            .enumerate()
            .all(|(x, w)| w == "*" || (center && z == 1 && x == 1))
    });
    if any {
        return "[]".into();
    }
    let rows: Vec<String> = p
        .iter()
        .map(|row| super::ron_edit::string(&row.join(" ")))
        .collect();
    format!("[{}]", rows.join(", "))
}

/// Детали правила текстом: `[(piece: "плита"), (piece: "стекло", at: (0.0, 1.0, 0.0), turn: 90.0)]`.
pub(crate) fn place_value(place: &[Place]) -> String {
    let items: Vec<String> = place.iter().map(place_item).collect();
    format!("[{}]", items.join(", "))
}

fn place_item(p: &Place) -> String {
    let mut s = format!("(piece: {}", super::ron_edit::string(&p.piece));
    if p.at != [0.0; 3] {
        s.push_str(&format!(
            ", at: ({}, {}, {})",
            num(f64::from(p.at[0])),
            num(f64::from(p.at[1])),
            num(f64::from(p.at[2]))
        ));
    }
    if p.turn != 0.0 {
        s.push_str(&format!(", turn: {}", num(f64::from(p.turn))));
    }
    s.push(')');
    s
}

/// Варианты текстом: по строке на вариант (отступ правила добавит [`set_rule_field`]).
pub(crate) fn variants_value(variants: &[Variant]) -> String {
    if variants.is_empty() {
        return "[]".into();
    }
    let mut out = String::from("[\n");
    for v in variants {
        out.push_str(&format!(
            "    (weight: {}, place: {}),\n",
            num(f64::from(v.weight)),
            place_value(&v.place)
        ));
    }
    out.push(']');
    out
}

/// Условия текстом: `(levels: (1, 2), every: (n: 3, along: X), edge: true)`, пустые — `()`.
pub(crate) fn when_value(w: &When) -> String {
    let mut parts = Vec::new();
    if let Some([a, b]) = w.levels {
        parts.push(format!("levels: ({a}, {b})"));
    }
    if let Some(e) = w.every {
        let along = match e.along {
            Along::X => ", along: X",
            Along::Z => ", along: Z",
            Along::Both => "",
        };
        let offset = if e.offset != 0 {
            format!(", offset: {}", e.offset)
        } else {
            String::new()
        };
        parts.push(format!("every: (n: {}{along}{offset})", e.n));
    }
    if let Some(edge) = w.edge {
        parts.push(format!("edge: {edge}"));
    }
    format!("({})", parts.join(", "))
}

/// Образец угла текстом: `["_ _", "_ трава"]`.
pub(crate) fn corner_value(rows: &[String]) -> String {
    let r: Vec<String> = rows.iter().map(|r| super::ron_edit::string(r)).collect();
    format!("[{}]", r.join(", "))
}

pub(crate) fn turns_value(t: Turns) -> &'static str {
    match t {
        Turns::One => "One",
        Turns::Four => "Four",
        Turns::Mirror => "Mirror",
    }
}

/// Поле `name` структуры в скобках `open`.
fn field(s: &[u8], open: usize, name: &str) -> Option<std::ops::Range<usize>> {
    fields(s, open)?
        .into_iter()
        .find(|f| f.name == name)
        .map(|f| f.value)
}

/// Скобка `[` списка правил и начала правил.
fn rule_list(text: &str) -> Result<(usize, Vec<usize>), String> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let list = field(s, root, "rules").ok_or("в наборе нет правил (rules)")?;
    let it = items(s, list.start).ok_or("не разобрать список rules")?;
    Ok((list.start, it))
}

/// Отступ строки, где стоит байт `at`.
fn indent(s: &[u8], at: usize) -> String {
    let start = s[..at]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1);
    s[start..at]
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .map(|&c| c as char)
        .collect()
}

/// Ставит полю `field` правила `rule` значение `value` (текст RON). Значение «как по
/// умолчанию» (`[]`, `false`, `Four`) поле убирает, чтобы файл не рос.
pub(crate) fn set_rule_field(
    text: &str,
    rule: usize,
    name: &str,
    value: &str,
) -> Result<String, String> {
    let (_, it) = rule_list(text)?;
    let open = *it
        .get(rule)
        .ok_or_else(|| format!("нет правила {}", rule + 1))?;
    let s = text.as_bytes();
    let default = matches!(
        (name, value),
        (
            "near" | "below" | "above" | "place" | "variants" | "corner",
            "[]"
        ) | ("all_turns" | "keep_going" | "run", "false")
            | ("turns", "Four")
            | ("when", "()")
    );
    if default {
        return Ok(
            match fields(s, open).and_then(|f| f.into_iter().find(|f| f.name == name)) {
                Some(f) => {
                    // Поле с запятой за ним (и строкой, если оно было одно на строке).
                    let end = value_end(s, f.value.start).unwrap_or(f.value.end);
                    remove_span(text, f.name_start, end)
                }
                None => text.to_owned(),
            },
        );
    }
    let value = if value.contains('\n') {
        value.replace('\n', &format!("\n{}", indent(s, open)))
    } else {
        value.to_owned()
    };
    super::ron_edit::set_field_at(text, open, name, &value).map_err(|e| e.0)
}

/// Текст правила `rule` как в файле.
fn rule_text(text: &str, rule: usize) -> Result<(usize, usize, String), String> {
    let (_, it) = rule_list(text)?;
    let open = *it
        .get(rule)
        .ok_or_else(|| format!("нет правила {}", rule + 1))?;
    let s = text.as_bytes();
    let end = value_end(s, open).ok_or("не закрыто правило")?;
    Ok((open, end, text[open..end].to_owned()))
}

/// Убирает правило.
pub(crate) fn remove_rule(text: &str, rule: usize) -> Result<String, String> {
    let (open, end, _) = rule_text(text, rule)?;
    Ok(remove_span(text, open, end))
}

/// Копия правила `rule` сразу за ним; у копии имя с «(копия)». Ответ — номер копии.
pub(crate) fn copy_rule(text: &str, rule: usize) -> Result<(String, usize), String> {
    let (_, _, item) = rule_text(text, rule)?;
    let (list, _) = rule_list(text)?;
    let t = insert_item_at(text, list, rule + 1, &item).map_err(|e| e.0)?;
    let name = rules(&t)
        .get(rule + 1)
        .map(|r| {
            format!(
                "{} (копия)",
                if r.name.is_empty() { &r.on } else { &r.name }
            )
        })
        .unwrap_or_default();
    let t = set_rule_field(&t, rule + 1, "name", &super::ron_edit::string(&name))?;
    Ok((t, rule + 1))
}

/// Новое правило в конец: для метки `on`, без деталей.
pub(crate) fn add_rule(text: &str, on: &str) -> Result<(String, usize), String> {
    let (_, it) = rule_list(text)?;
    add_rule_at(text, it.len(), on)
}

/// Новое правило на место `at` (дальше конца — в конец): для метки `on`, без деталей.
pub(crate) fn add_rule_at(text: &str, at: usize, on: &str) -> Result<(String, usize), String> {
    let (list, it) = rule_list(text)?;
    let at = at.min(it.len());
    let item = format!(
        "(name: {}, on: {})",
        super::ron_edit::string(&format!("новое: {on}")),
        super::ron_edit::string(on)
    );
    let t = insert_item_at(text, list, at, &item).map_err(|e| e.0)?;
    Ok((t, at))
}

/// Сдвигает правило на одно место вверх (`up`) или вниз. Комментарии над правилами
/// остаются на своих строках. Ответ — новый номер правила.
pub(crate) fn move_rule(text: &str, rule: usize, up: bool) -> Result<(String, usize), String> {
    let (_, it) = rule_list(text)?;
    let other = if up {
        rule.checked_sub(1).ok_or("правило уже первое")?
    } else {
        (rule + 1 < it.len())
            .then_some(rule + 1)
            .ok_or("правило уже последнее")?
    };
    let (a, b) = (rule.min(other), rule.max(other));
    let (ao, ae, at) = rule_text(text, a)?;
    let (bo, be, bt) = rule_text(text, b)?;
    let out = format!(
        "{}{}{}{}{}",
        &text[..ao],
        bt,
        &text[ae..bo],
        at,
        &text[be..]
    );
    Ok((out, other))
}

/// Правила набора, как их читает движок (без проверки). Не читается — пусто.
pub(crate) fn rules(text: &str) -> Vec<Rule> {
    super::blocks_edit::parse_kit(text)
        .map(|k| k.rules)
        .unwrap_or_default()
}

/// Слова, которые можно поставить в клетку образца: `*`, `_`, `!_`, метки и группы, и
/// они же с `!`.
pub(crate) fn words(labels: &[String], groups: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec!["*".into(), "_".into(), "!_".into()];
    for n in labels.iter().chain(groups) {
        out.push(n.clone());
    }
    for n in labels.iter().chain(groups) {
        out.push(format!("!{n}"));
    }
    out
}

/// Что слово значит, для подсказки в окне.
pub(crate) fn word_hint(w: &str) -> String {
    match w {
        "*" => "что угодно".into(),
        "_" => "пусто".into(),
        "!_" => "не пусто".into(),
        "@" => "сама клетка".into(),
        w if w.starts_with('!') => format!("не «{}»", &w[1..]),
        w => format!("«{w}»"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIT: &str = "(\n    format: \"reyvec-kit\",\n    version: 1,\n    labels: [(name: \"пол\", char: \".\"), (name: \"стена\", char: \"#\")],\n    pieces: [(name: \"плита\", shape: Sphere(radius: 0.5)), (name: \"столб\", shape: Sphere(radius: 0.5))],\n    rules: [\n        // Пол.\n        (name: \"пол\", on: \"пол\", place: [(piece: \"плита\")]),\n        // Стена.\n        (name: \"стена\", on: \"стена\", near: [\"* стена *\", \"* @ *\", \"* * *\"], keep_going: true),\n    ],\n)\n";

    #[test]
    fn patterns_round_trip_and_all_any_is_empty() {
        let p = pattern(&["* стена *".into(), "* @ *".into(), "* * *".into()], true);
        assert_eq!(p[0][1], "стена");
        assert_eq!(
            pattern_value(&p, true),
            "[\"* стена *\", \"* @ *\", \"* * *\"]"
        );
        let any = pattern(&[], true);
        assert_eq!(pattern_value(&any, true), "[]");
        assert_eq!(pattern(&[], false)[1][1], "*");
    }

    #[test]
    fn rule_fields_order_and_copies() {
        let p = pattern(&[], true);
        let mut p2 = p.clone();
        p2[2][1] = "_".into();
        let t = set_rule_field(KIT, 0, "near", &pattern_value(&p2, true)).unwrap();
        assert_eq!(rules(&t)[0].near, vec!["* * *", "* @ *", "* _ *"]);
        // Всё «что угодно» — поле уходит.
        let t = set_rule_field(&t, 0, "near", "[]").unwrap();
        assert!(rules(&t)[0].near.is_empty());
        assert!(!t.contains("near: [],"));
        let t = set_rule_field(&t, 1, "keep_going", "false").unwrap();
        assert!(!rules(&t)[1].keep_going);
        let t = set_rule_field(&t, 1, "turns", "Mirror").unwrap();
        assert_eq!(rules(&t)[1].turns, Turns::Mirror);
        let place = vec![Place {
            piece: "столб".into(),
            at: [0.0, 1.5, 0.0],
            turn: 90.0,
        }];
        let t = set_rule_field(&t, 1, "place", &place_value(&place)).unwrap();
        assert_eq!(rules(&t)[1].place, place);
        let v = vec![
            Variant {
                weight: 5.0,
                place: vec![Place {
                    piece: "плита".into(),
                    at: [0.0; 3],
                    turn: 0.0,
                }],
            },
            Variant {
                weight: 1.0,
                place: vec![Place {
                    piece: "столб".into(),
                    at: [0.0; 3],
                    turn: 0.0,
                }],
            },
        ];
        let t = set_rule_field(&t, 0, "variants", &variants_value(&v)).unwrap();
        let t = set_rule_field(&t, 0, "place", "[]").unwrap();
        assert_eq!(rules(&t)[0].variants, v);
        assert!(rules(&t)[0].place.is_empty());
        // Порядок: стена вверх, комментарии остаются на строках.
        let (m, i) = move_rule(&t, 1, true).unwrap();
        assert_eq!(i, 0);
        let r = rules(&m);
        assert_eq!((r[0].name.as_str(), r[1].name.as_str()), ("стена", "пол"));
        assert!(m.contains("// Пол.") && m.contains("// Стена."));
        assert!(move_rule(&m, 0, true).is_err());
        let (c, i) = copy_rule(&m, 0).unwrap();
        assert_eq!(i, 1);
        assert_eq!(rules(&c)[1].name, "стена (копия)");
        assert_eq!(rules(&c).len(), 3);
        let c = remove_rule(&c, 1).unwrap();
        assert_eq!(rules(&c).len(), 2);
        let (a, i) = add_rule(&c, "стена").unwrap();
        assert_eq!((i, rules(&a)[2].on.as_str()), (2, "стена"));
        assert_eq!(words(&["пол".into()], &["настил".into()]).len(), 7);
        // Условия (Кб.7): пишутся и читаются, пустые убирают поле.
        let w = When {
            levels: Some([1, 2]),
            every: Some(reyvec_blocks::Every {
                n: 3,
                along: Along::X,
                offset: 1,
            }),
            edge: Some(false),
        };
        let t = set_rule_field(&a, 0, "when", &when_value(&w)).unwrap();
        assert_eq!(rules(&t)[0].when, w);
        let t = set_rule_field(&t, 0, "when", &when_value(&When::default())).unwrap();
        assert!(rules(&t)[0].when.is_empty() && !t.contains("when"));
        // Образец угла (Кб.7в).
        let c = vec!["_ _".to_owned(), "_ пол".to_owned()];
        let t = set_rule_field(&a, 2, "corner", &corner_value(&c)).unwrap();
        assert_eq!(rules(&t)[2].corner, c);
    }

    /// Правки настоящего набора склада читаются движком.
    #[test]
    fn warehouse_kit_survives_edits() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/наборы/бетонный-склад.rkit");
        let text = std::fs::read_to_string(path).unwrap();
        let n = rules(&text).len();
        assert!(n > 5);
        let (t, _) = move_rule(&text, 2, false).unwrap();
        let (t, _) = copy_rule(&t, 0).unwrap();
        let t = set_rule_field(&t, 4, "turns", "One").unwrap();
        let kit = super::super::blocks_edit::parse_kit(&t).unwrap();
        assert_eq!(kit.rules.len(), n + 1);
        kit.rules().unwrap();
    }
}
