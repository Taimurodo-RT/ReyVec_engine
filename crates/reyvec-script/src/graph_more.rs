//! Узлы «Логики» для экранов и общей обработки (витрина UI, Вт.7): события экрана
//! (`ui.on_click("key", function(row) … end)`), данные `screen.*`, списки, циклы,
//! «Формула» и «Текст по шаблону». Узлы общие: списки, циклы, формула и шаблон работают
//! и в поведении предмета, а не только в скрипте экрана.
//!
//! Здесь — точки узлов и разбор формулы и шаблона; перевод в Luau — в [`super::graph`].

use crate::catalog::Ty;

use super::graph::{NodeSpec, Pin, PinKind};

/// События скрипта экрана: вид узла `ui.on_<событие>` и аргументы обработчика (как в
/// `screen.rs`). Имя (экран или `.id` блока) — настройка `name`.
pub const SCREEN_EVENTS: [(&str, &str, &[&str]); 10] = [
    ("open", "Экран открылся", &[]),
    ("close", "Экран закрылся", &[]),
    ("click", "Нажали блок", &["row"]),
    ("change", "Значение поменялось", &["value", "row"]),
    ("submit", "Enter в поле", &["text", "row"]),
    ("drop", "На блок бросили", &["what", "row"]),
    ("hover", "Мышь пришла на блок", &["row"]),
    ("leave", "Мышь ушла с блока", &["row"]),
    ("hold", "Блок держат", &["row"]),
    ("key", "Клавиша", &["key"]),
];

/// Входы формулы и шаблона: буквы, которые можно писать в тексте.
pub const LETTERS: [&str; 4] = ["a", "b", "c", "d"];

/// Функции, которые понимает «Формула»: имя в формуле → Luau.
const FORMULA_FUNCS: [(&str, &str); 10] = [
    ("min", "math.min"),
    ("max", "math.max"),
    ("abs", "math.abs"),
    ("floor", "math.floor"),
    ("ceil", "math.ceil"),
    ("round", "math.round"),
    ("sqrt", "math.sqrt"),
    ("pi", "math.pi"),
    ("mod", "math.fmod"),
    // choose(n, x, y, …) — n-е из значений (с 1): действие калькулятора по номеру.
    ("choose", "__choose"),
];

/// Свои узлы этого файла, для поиска в редакторе.
pub fn kinds() -> Vec<String> {
    let mut out: Vec<String> = SCREEN_EVENTS
        .iter()
        .map(|(e, ..)| format!("ui.on_{e}"))
        .collect();
    out.extend(
        [
            "value.screen",
            "set.screen",
            "value.formula",
            "value.template",
            "value.number",
            "value.text",
            "value.field",
            "set.field",
            "list.new",
            "list.split",
            "list.get",
            "list.count",
            "list.add",
            "list.remove",
            "list.replace",
            "list.find",
            "flow.each",
            "flow.repeat",
        ]
        .map(str::to_owned),
    );
    out
}

fn flow(name: &str) -> Pin {
    Pin {
        name: name.to_owned(),
        kind: PinKind::Flow,
        optional: true,
    }
}

fn value(name: &str, ty: Ty, optional: bool) -> Pin {
    Pin {
        name: name.to_owned(),
        kind: PinKind::Value(ty),
        optional,
    }
}

fn letters() -> Vec<Pin> {
    LETTERS.iter().map(|l| value(l, Ty::Value, true)).collect()
}

/// Точки узлов этого файла. `None` — вид не отсюда.
pub fn spec(kind: &str) -> Option<NodeSpec> {
    let node = |title: &str, ins, outs, pure, settings| NodeSpec {
        title: title.to_owned(),
        ins,
        outs,
        event: false,
        pure,
        settings,
    };
    let out = |ty| vec![value("value", ty, false)];
    if let Some(e) = kind.strip_prefix("ui.on_") {
        let (_, title, args) = SCREEN_EVENTS.iter().find(|(n, ..)| *n == e)?;
        let mut outs = vec![flow("next")];
        outs.extend(args.iter().map(|a| value(a, Ty::Value, false)));
        return Some(NodeSpec {
            title: (*title).to_owned(),
            ins: vec![],
            outs,
            event: true,
            pure: false,
            settings: vec!["name"],
        });
    }
    Some(match kind {
        "value.screen" => node("Данные экрана", vec![], out(Ty::Value), true, vec!["name"]),
        "set.screen" => node(
            "Записать в экран",
            vec![flow("in"), value("value", Ty::Value, false)],
            vec![flow("next")],
            false,
            vec!["name"],
        ),
        "value.formula" => node("Формула", letters(), out(Ty::Number), true, vec!["expr"]),
        "value.template" => node(
            "Текст по шаблону",
            letters(),
            out(Ty::Text),
            true,
            vec!["text"],
        ),
        "value.number" => node(
            "Число из текста",
            vec![value("a", Ty::Value, false)],
            out(Ty::Number),
            true,
            vec![],
        ),
        "value.text" => node(
            "Текст из значения",
            vec![value("a", Ty::Value, false)],
            out(Ty::Text),
            true,
            vec![],
        ),
        "value.field" => node(
            "Поле записи",
            vec![value("of", Ty::Value, false)],
            out(Ty::Value),
            true,
            vec!["name"],
        ),
        "set.field" => node(
            "Записать поле",
            vec![
                flow("in"),
                value("of", Ty::Value, false),
                value("value", Ty::Value, false),
            ],
            vec![flow("next")],
            false,
            vec!["name"],
        ),
        "list.new" => node("Пустой список", vec![], out(Ty::Value), true, vec![]),
        "list.split" => node(
            "Список из текста",
            vec![value("text", Ty::Text, false), value("by", Ty::Text, true)],
            out(Ty::Value),
            true,
            vec![],
        ),
        "list.get" => node(
            "Элемент списка",
            vec![
                value("list", Ty::Value, false),
                value("index", Ty::Number, false),
            ],
            out(Ty::Value),
            true,
            vec![],
        ),
        "list.count" => node(
            "Сколько в списке",
            vec![value("list", Ty::Value, false)],
            out(Ty::Number),
            true,
            vec![],
        ),
        "list.add" => node(
            "Список и ещё один",
            vec![
                value("list", Ty::Value, false),
                value("item", Ty::Value, false),
            ],
            out(Ty::Value),
            true,
            vec![],
        ),
        "list.remove" => node(
            "Список без элемента",
            vec![
                value("list", Ty::Value, false),
                value("index", Ty::Number, false),
            ],
            out(Ty::Value),
            true,
            vec![],
        ),
        "list.replace" => node(
            "Список с заменой",
            vec![
                value("list", Ty::Value, false),
                value("index", Ty::Number, false),
                value("item", Ty::Value, false),
            ],
            out(Ty::Value),
            true,
            vec![],
        ),
        "list.find" => node(
            "Номер в списке",
            vec![
                value("list", Ty::Value, false),
                value("item", Ty::Value, false),
            ],
            out(Ty::Number),
            true,
            vec![],
        ),
        "flow.each" => node(
            "Для каждого",
            vec![flow("in"), value("list", Ty::Value, false)],
            vec![
                flow("body"),
                flow("next"),
                value("item", Ty::Value, false),
                value("index", Ty::Number, false),
            ],
            false,
            vec![],
        ),
        "flow.repeat" => node(
            "Повторить N раз",
            vec![flow("in"), value("count", Ty::Number, false)],
            vec![
                flow("body"),
                flow("next"),
                value("index", Ty::Number, false),
            ],
            false,
            vec![],
        ),
        _ => return None,
    })
}

/// Помощники Luau, которые нужны узлам списков: пишутся в начало файла, только если
/// граф ими пользуется. Списки не меняются на месте (записанный в `screen` список
/// заморожен): узел отдаёт новый список.
pub const HELPERS: &[(&str, &str)] = &[
    (
        "list.add",
        "local function __list_add(t, v) local o = table.clone(t or {}) table.insert(o, v) return o end",
    ),
    (
        "list.remove",
        "local function __list_remove(t, i) local o = table.clone(t or {}) if i >= 1 and i <= #o then table.remove(o, i) end return o end",
    ),
    (
        "list.replace",
        "local function __list_replace(t, i, v) local o = table.clone(t or {}) if i >= 1 and i <= #o + 1 then o[i] = v end return o end",
    ),
    (
        "list.find",
        "local function __list_find(t, v) for i, x in ipairs(t or {}) do if x == v then return i end end return 0 end",
    ),
    (
        "list.split",
        "local function __list_split(s, by) local o = {} s = tostring(s or \"\") if by == nil or by == \"\" then for w in string.gmatch(s, \"%S+\") do table.insert(o, w) end return o end local i = 1 while true do local j = string.find(s, by, i, true) if not j then table.insert(o, string.sub(s, i)) return o end table.insert(o, string.sub(s, i, j - 1)) i = j + #by end end",
    ),
    (
        "list.get",
        "local function __list_get(t, i) if type(t) == \"table\" then return t[i] end return nil end",
    ),
    (
        "choose",
        "local function __choose(n, ...) local k = select(\"#\", ...) if k == 0 then return nil end return (select(math.clamp(math.floor(n), 1, k), ...)) end",
    ),
    (
        "value.field",
        "local function __field(t, k) if type(t) == \"table\" then return t[k] end return nil end",
    ),
];

/// Формула в Luau: буквы `a`–`d` заменяются выражениями входов (`inputs`, `None` — вход
/// не задан), функции — на `math.*`. Ответ — выражение или почему нельзя.
pub fn formula(expr: &str, inputs: &[Option<String>; 4]) -> Result<String, String> {
    let mut out = String::from("(");
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    let mut any = false;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            out.push(' ');
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                out.push(chars[i]);
                i += 1;
            }
            any = true;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if let Some(n) = LETTERS.iter().position(|l| *l == word) {
                match &inputs[n] {
                    Some(e) => out.push_str(&format!("({e})")),
                    None => return Err(format!("в формуле «{word}», а вход «{word}» не задан")),
                }
            } else if let Some((_, lua)) = FORMULA_FUNCS.iter().find(|(f, _)| *f == word) {
                out.push_str(lua);
            } else {
                return Err(format!(
                    "в формуле «{word}» не знаю: входы a, b, c, d и функции min, max, abs, floor, ceil, round, sqrt, mod, pi, choose"
                ));
            }
            any = true;
        } else if "+-*/%^(),".contains(c) {
            out.push(c);
            i += 1;
        } else {
            return Err(format!("в формуле знак «{c}» не знаю: + - * / % ^ ( )"));
        }
    }
    if !any {
        return Err("формула пустая".to_owned());
    }
    out.push(')');
    Ok(out)
}

/// Шаблон в Luau: `"{a} из {b}"` → склейка текста и входов. `{x}` с другой буквой —
/// ошибка; `{{` и `}}` — сами скобки.
pub fn template(
    text: &str,
    inputs: &[Option<String>; 4],
    lit: impl Fn(&str) -> String,
) -> Result<String, String> {
    let mut parts: Vec<String> = Vec::new();
    let mut plain = String::new();
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' if it.peek() == Some(&'{') => {
                it.next();
                plain.push('{');
            }
            '}' if it.peek() == Some(&'}') => {
                it.next();
                plain.push('}');
            }
            '{' => {
                let mut name = String::new();
                for n in it.by_ref() {
                    if n == '}' {
                        break;
                    }
                    name.push(n);
                }
                let name = name.trim().to_owned();
                let Some(n) = LETTERS.iter().position(|l| *l == name) else {
                    return Err(format!(
                        "в шаблоне {{{name}}}: можно {{a}}, {{b}}, {{c}}, {{d}}"
                    ));
                };
                let Some(e) = &inputs[n] else {
                    return Err(format!("в шаблоне {{{name}}}, а вход «{name}» не задан"));
                };
                if !plain.is_empty() {
                    parts.push(lit(&plain));
                    plain.clear();
                }
                parts.push(format!("tostring({e})"));
            }
            c => plain.push(c),
        }
    }
    if !plain.is_empty() || parts.is_empty() {
        parts.push(lit(&plain));
    }
    Ok(format!("({})", parts.join(" .. ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{parse, to_luau};
    use crate::screen::{ScreenCall, ScreenWrite, lock};
    use reyvec_story::Value;

    /// Список дел узлами: при открытии — список из текста и надпись по шаблону; «add»
    /// добавляет дело, «done» в строке убирает его; «Для каждого» и «Формула» считают
    /// сумму длин, «Повторить» — звёздочки.
    const TODO: &str = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "ui.on_open", args: {"name": "Main"}),
        (id: 2, kind: "set.screen", args: {"name": "items"}),
        (id: 3, kind: "list.split", args: {"text": "хлеб молоко"}),
        (id: 4, kind: "set.screen", args: {"name": "title"}),
        (id: 5, kind: "value.template", args: {"text": "Дел: {a}"}),
        (id: 6, kind: "list.count"),
        (id: 7, kind: "value.screen", args: {"name": "items"}),

        (id: 10, kind: "ui.on_click", args: {"name": "add"}),
        (id: 11, kind: "set.screen", args: {"name": "items"}),
        (id: 12, kind: "list.add", args: {"item": "сыр"}),
        (id: 13, kind: "value.screen", args: {"name": "items"}),

        (id: 20, kind: "ui.on_click", args: {"name": "done"}),
        (id: 21, kind: "set.screen", args: {"name": "items"}),
        (id: 22, kind: "list.remove"),
        (id: 23, kind: "value.screen", args: {"name": "items"}),

        (id: 30, kind: "ui.on_click", args: {"name": "sum"}),
        (id: 31, kind: "set.screen", args: {"name": "total"}),
        (id: 32, kind: "list.new"),
        (id: 33, kind: "flow.each"),
        (id: 34, kind: "value.screen", args: {"name": "items"}),
        (id: 35, kind: "set.screen", args: {"name": "total"}),
        (id: 36, kind: "value.formula", args: {"expr": "a + b * 2"}),
        (id: 37, kind: "value.screen", args: {"name": "total"}),
        (id: 38, kind: "flow.repeat", args: {"count": 3.0}),
        (id: 39, kind: "set.screen", args: {"name": "stars"}),
        (id: 40, kind: "value.template", args: {"text": "{a}*"}),
        (id: 41, kind: "value.screen", args: {"name": "stars"}),
        (id: 42, kind: "set.screen", args: {"name": "stars"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "value"), to: (2, "value")),
        (from: (2, "next"), to: (4, "in")),
        (from: (5, "value"), to: (4, "value")),
        (from: (6, "value"), to: (5, "a")),
        (from: (7, "value"), to: (6, "list")),

        (from: (10, "next"), to: (11, "in")),
        (from: (12, "value"), to: (11, "value")),
        (from: (13, "value"), to: (12, "list")),

        (from: (20, "next"), to: (21, "in")),
        (from: (22, "value"), to: (21, "value")),
        (from: (23, "value"), to: (22, "list")),
        (from: (20, "row"), to: (22, "index")),

        (from: (30, "next"), to: (31, "in")),
        (from: (31, "next"), to: (42, "in")),
        (from: (42, "next"), to: (33, "in")),
        (from: (34, "value"), to: (33, "list")),
        (from: (33, "body"), to: (35, "in")),
        (from: (36, "value"), to: (35, "value")),
        (from: (37, "value"), to: (36, "a")),
        (from: (33, "index"), to: (36, "b")),
        (from: (33, "next"), to: (38, "in")),
        (from: (38, "body"), to: (39, "in")),
        (from: (40, "value"), to: (39, "value")),
        (from: (41, "value"), to: (40, "a")),
    ],
)"#;

    fn screen_value(w: &[ScreenWrite], path: &str) -> Option<Value> {
        w.iter().rev().find_map(|x| match x {
            ScreenWrite::Set(p, v) if p == path => Some(v.clone()),
            _ => None,
        })
    }

    #[test]
    fn a_todo_list_in_nodes_runs_as_a_screen_script() {
        let mut g = parse(TODO).unwrap();
        // «total» с нуля: значение 0 у «Записать в экран».
        for n in &mut g.nodes {
            if n.id == 31 {
                n.args
                    .insert("value".into(), crate::graph::ArgValue::Number(0.0));
            }
            if n.id == 42 {
                n.args
                    .insert("value".into(), crate::graph::ArgValue::Text(String::new()));
            }
        }
        g.nodes.retain(|n| n.id != 32);
        let l = to_luau(&g).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!l.text.contains("function update"), "{}", l.text);
        assert!(
            l.text.contains("ui.on_click(\"done\", function(row)"),
            "{}",
            l.text
        );
        assert_eq!(l.lines.len(), l.text.lines().count());
        let mut s = crate::Scripts::new();
        let id = s.load_screen_text("todo.rlogic", &l.text);
        assert!(s.errors().is_empty(), "{:?}\n{}", s.errors(), l.text);
        let a = s.actor(id).unwrap();
        let call = |kind: &'static str, key: &str, row: Option<usize>| ScreenCall {
            kind,
            key: key.into(),
            row,
            value: None,
        };
        let take = |s: &crate::Scripts| std::mem::take(&mut lock(s.screen_data()).writes);
        s.screen_event(&a, &call("open", "Main", None), 0.0);
        let w = take(&s);
        assert_eq!(
            screen_value(&w, "screen.title"),
            Some(Value::Text("Дел: 2".into())),
            "{w:?}"
        );
        assert_eq!(
            screen_value(&w, "screen.items.1"),
            Some(Value::Text("молоко".into()))
        );
        s.screen_event(&a, &call("click", "add", None), 0.0);
        let w = take(&s);
        assert_eq!(
            screen_value(&w, "screen.items.count"),
            Some(Value::Int(3)),
            "{w:?}"
        );
        s.screen_event(&a, &call("click", "done", Some(0)), 0.0);
        let w = take(&s);
        assert_eq!(
            screen_value(&w, "screen.items.0"),
            Some(Value::Text("молоко".into())),
            "{w:?}"
        );
        s.screen_event(&a, &call("click", "sum", None), 0.0);
        let w = take(&s);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        // Строки 1 и 2: 0 + 1·2 + 2·2 = 6; три звёздочки.
        let total = screen_value(&w, "screen.total");
        assert!(
            matches!(total, Some(Value::Int(6)) | Some(Value::Float(6.0))),
            "{w:?}"
        );
        assert_eq!(
            screen_value(&w, "screen.stars"),
            Some(Value::Text("***".into()))
        );
    }

    /// Калькулятор витрины, собранный только узлами (Вт.8): 42 узла. 1 2 + 3 = → 15,
    /// C, 9 × 4 = → 36, 7 ÷ 2 = → 3.5.
    #[test]
    fn the_calculator_in_nodes_counts() {
        let g = parse(include_str!("../tests/data/calculator.rlogic")).unwrap();
        let l = to_luau(&g).unwrap_or_else(|e| panic!("{e:?}"));
        let mut s = crate::Scripts::new();
        let id = s.load_screen_text("calculator.rlogic", &l.text);
        assert!(s.errors().is_empty(), "{:?}\n{}", s.errors(), l.text);
        let a = s.actor(id).unwrap();
        let call = |kind: &'static str, key: &str, row: Option<usize>| ScreenCall {
            kind,
            key: key.into(),
            row,
            value: None,
        };
        let keys = [
            "7", "8", "9", "÷", "4", "5", "6", "×", "1", "2", "3", "−", "C", "0", "=", "+",
        ];
        s.screen_event(&a, &call("open", "Main", None), 0.0);
        let w = std::mem::take(&mut lock(s.screen_data()).writes);
        assert_eq!(
            screen_value(&w, "screen.keys.count"),
            Some(Value::Int(16)),
            "{w:?}"
        );
        assert_eq!(
            screen_value(&w, "screen.shown"),
            Some(Value::Text("0".into()))
        );
        let press = |s: &mut crate::Scripts, list: &str| -> Option<Value> {
            for k in list.split(' ') {
                let row = keys.iter().position(|x| *x == k).unwrap();
                s.screen_event(&a, &call("click", "key", Some(row)), 0.0);
            }
            assert!(s.errors().is_empty(), "{:?}", s.errors());
            let w = std::mem::take(&mut lock(s.screen_data()).writes);
            screen_value(&w, "screen.shown")
        };
        assert_eq!(press(&mut s, "1 2 + 3 ="), Some(Value::Text("15".into())));
        assert_eq!(press(&mut s, "C"), Some(Value::Text("0".into())));
        assert_eq!(press(&mut s, "9 × 4 ="), Some(Value::Text("36".into())));
        assert_eq!(press(&mut s, "7 ÷ 2 ="), Some(Value::Text("3.5".into())));
    }

    #[test]
    fn loop_values_live_only_inside_the_loop() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "ui.on_open", args: {"name": "Main"}),
        (id: 2, kind: "flow.repeat", args: {"count": 2.0}),
        (id: 3, kind: "set.screen", args: {"name": "x"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (2, "next"), to: (3, "in")),
        (from: (2, "index"), to: (3, "value")),
    ],
)"#;
        let e = to_luau(&parse(text).unwrap()).unwrap_err();
        assert!(e.iter().any(|e| e.text.contains("внутри")), "{e:?}");
    }

    #[test]
    fn screen_and_object_events_do_not_mix() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "ui.on_open", args: {"name": "Main"}),
        (id: 2, kind: "handlers.on_touch"),
        (id: 3, kind: "ui.on_click", args: {"name": "a"}),
        (id: 4, kind: "ui.on_click", args: {"name": "a"}),
    ],
)"#;
        let e = to_luau(&parse(text).unwrap()).unwrap_err();
        assert!(e.iter().any(|e| e.text.contains("не живут")), "{e:?}");
        assert!(
            e.iter()
                .any(|e| e.node == Some(4) && e.text.contains("уже есть")),
            "{e:?}"
        );
    }

    #[test]
    fn formula_uses_letters_and_functions() {
        let ins = [Some("x".to_owned()), Some("2.0".to_owned()), None, None];
        assert_eq!(formula("a * b + 1", &ins).unwrap(), "((x) * (2.0) + 1)");
        assert_eq!(formula("max(a, 0)", &ins).unwrap(), "(math.max((x), 0))");
        assert!(formula("a + c", &ins).unwrap_err().contains("«c»"));
        assert!(formula("a + zz", &ins).unwrap_err().contains("zz"));
        assert!(formula("a; os.exit()", &ins).is_err());
        assert!(formula("", &ins).is_err());
        assert_eq!(
            formula("choose(a, 1, 2)", &ins).unwrap(),
            "(__choose((x), 1, 2))"
        );
    }

    #[test]
    fn template_glues_text_and_inputs() {
        let ins = [Some("n".to_owned()), Some("m".to_owned()), None, None];
        let lit = |s: &str| format!("{s:?}");
        assert_eq!(
            template("{a} из {b}", &ins, lit).unwrap(),
            "(tostring(n) .. \" из \" .. tostring(m))"
        );
        assert_eq!(template("", &ins, lit).unwrap(), "(\"\")");
        assert_eq!(template("{{a}}", &ins, lit).unwrap(), "(\"{a}\")");
        assert!(template("{c}", &ins, lit).is_err());
        assert!(template("{x}", &ins, lit).is_err());
    }
}
