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
            "fn.start",
            "fn.return",
            "fn.do",
            "fn.get",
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
    let mut with_flow = vec![flow("in")];
    with_flow.extend(letters());
    Some(match kind {
        // Свой узел (Вт.9): «Свой узел» начинает его тело (входы a–d — его точки),
        // «Вернуть» отдаёт значение, «Сделать» и «Значение» зовут его по имени.
        "fn.start" => {
            let mut outs = vec![flow("next")];
            outs.extend(LETTERS.iter().map(|l| value(l, Ty::Value, false)));
            return Some(NodeSpec {
                title: "Свой узел".to_owned(),
                ins: vec![],
                outs,
                event: true,
                pure: false,
                settings: vec!["name"],
            });
        }
        "fn.return" => node(
            "Вернуть",
            vec![flow("in"), value("value", Ty::Value, true)],
            vec![],
            false,
            vec![],
        ),
        "fn.do" => node(
            "Сделать свой узел",
            with_flow,
            vec![flow("next")],
            false,
            vec!["name"],
        ),
        "fn.get" => node(
            "Значение своего узла",
            letters(),
            out(Ty::Value),
            true,
            vec!["name"],
        ),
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

/// «Сделать узлом» (Вт.9): выделенные узлы `picked` уходят в тело нового своего узла
/// `name`, на их месте встаёт один узел-вызов. Провода значений, что входили в выделенное
/// снаружи, становятся входами a–d (не больше четырёх разных); провода выполнения — входом
/// и выходом «Сделать». Только значения без выполнения — узел «Значение» с одним
/// выходом. Ответ — номер узла-вызова или почему нельзя. Граф не меняется при ошибке.
pub fn make_own(g: &mut super::graph::Graph, picked: &[u32], name: &str) -> Result<u32, String> {
    use super::graph::{ArgValue, Node, Wire};
    use std::collections::BTreeSet;
    let set: BTreeSet<u32> = picked.iter().copied().collect();
    if set.is_empty() {
        return Err("выделите узлы, из которых сделать свой".to_owned());
    }
    if name.trim().is_empty() {
        return Err("у своего узла нужно имя".to_owned());
    }
    let taken = g.nodes.iter().any(|n| {
        n.kind == "fn.start" && n.args.get("name") == Some(&ArgValue::Text(name.to_owned()))
    });
    if taken {
        return Err(format!("свой узел «{name}» уже есть"));
    }
    let mut flowing = false;
    for n in g.nodes.iter().filter(|n| set.contains(&n.id)) {
        let sp =
            super::graph::spec(&n.kind).ok_or_else(|| format!("неизвестный узел «{}»", n.kind))?;
        if sp.event {
            return Err(format!(
                "«{}» — событие: его в свой узел не положить",
                sp.title
            ));
        }
        if n.kind == "fn.return" {
            return Err("«Вернуть» уже внутри своего узла".to_owned());
        }
        flowing |= !sp.pure;
    }
    let is_flow = |node: u32, pin: &str, outs: bool| {
        g.nodes
            .iter()
            .find(|n| n.id == node)
            .and_then(|n| super::graph::spec(&n.kind))
            .and_then(|s| {
                let list = if outs { s.outs } else { s.ins };
                list.into_iter()
                    .find(|p| p.name == pin)
                    .map(|p| p.kind == PinKind::Flow)
            })
            .unwrap_or(false)
    };
    // Входы: разные источники значений снаружи → a, b, c, d.
    let mut sources: Vec<(u32, String)> = Vec::new();
    let mut entry: Option<u32> = None;
    let mut flow_in: Vec<usize> = Vec::new();
    let mut flow_out: Option<usize> = None;
    let mut value_out: Vec<usize> = Vec::new();
    for (i, w) in g.wires.iter().enumerate() {
        let from_in = set.contains(&w.from.0);
        let to_in = set.contains(&w.to.0);
        if from_in == to_in {
            continue;
        }
        let flow = is_flow(w.from.0, &w.from.1, true);
        if to_in {
            if flow {
                if entry.is_some_and(|e| e != w.to.0) {
                    return Err(
                        "в выделенное ведут провода выполнения в два разных узла".to_owned()
                    );
                }
                entry = Some(w.to.0);
                flow_in.push(i);
            } else if !sources.contains(&w.from) {
                sources.push(w.from.clone());
            }
        } else if flow {
            if flow_out.is_some() {
                return Err("из выделенного выходят два провода выполнения".to_owned());
            }
            flow_out = Some(i);
        } else {
            value_out.push(i);
        }
    }
    if sources.len() > LETTERS.len() {
        return Err(format!(
            "в выделенное входят {} разных значений, а у своего узла входов четыре",
            sources.len()
        ));
    }
    let outs: BTreeSet<(u32, String)> =
        value_out.iter().map(|&i| g.wires[i].from.clone()).collect();
    if flowing && !outs.is_empty() {
        return Err(
            "из узлов с выполнением наружу идёт значение: так свой узел пока не умеет".to_owned(),
        );
    }
    if !flowing && outs.len() != 1 {
        return Err("из значений наружу должно выходить ровно одно".to_owned());
    }
    if flowing && entry.is_none() {
        // Вход выполнения не подключён: первый узел с выполнением, в который не ведёт
        // провод выполнения изнутри.
        entry = g
            .nodes
            .iter()
            .filter(|n| set.contains(&n.id))
            .filter(|n| super::graph::spec(&n.kind).is_some_and(|s| !s.pure))
            .map(|n| n.id)
            .find(|id| {
                !g.wires.iter().any(|w| {
                    w.to.0 == *id && set.contains(&w.from.0) && is_flow(w.from.0, &w.from.1, true)
                })
            });
    }
    // Новые узлы.
    let mut next_id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    let start = next_id;
    next_id += 1;
    let call = next_id;
    next_id += 1;
    let ret = (!flowing).then_some(next_id);
    let body: Vec<&Node> = g.nodes.iter().filter(|n| set.contains(&n.id)).collect();
    let cx = body.iter().map(|n| n.at.0).sum::<f32>() / body.len() as f32;
    let cy = body.iter().map(|n| n.at.1).sum::<f32>() / body.len() as f32;
    let min_x = body.iter().map(|n| n.at.0).fold(f32::MAX, f32::min);
    let max_x = body.iter().map(|n| n.at.0).fold(f32::MIN, f32::max);
    let min_y = body.iter().map(|n| n.at.1).fold(f32::MAX, f32::min);
    // Тело — под всем графом, чтобы не лечь на узел-вызов.
    let below = g.nodes.iter().map(|n| n.at.1).fold(f32::MIN, f32::max) + 300.0 - min_y;
    let mut wires: Vec<Wire> = Vec::new();
    for (i, w) in g.wires.iter().enumerate() {
        if flow_in.contains(&i) {
            wires.push(Wire {
                from: w.from.clone(),
                to: (call, "in".to_owned()),
            });
        } else if flow_out == Some(i) {
            wires.push(Wire {
                from: (call, "next".to_owned()),
                to: w.to.clone(),
            });
        } else if value_out.contains(&i) {
            wires.push(Wire {
                from: (call, "value".to_owned()),
                to: w.to.clone(),
            });
        } else if set.contains(&w.to.0) && !set.contains(&w.from.0) {
            let n = sources.iter().position(|s| *s == w.from).unwrap_or(0);
            wires.push(Wire {
                from: (start, LETTERS[n].to_owned()),
                to: w.to.clone(),
            });
        } else {
            wires.push(w.clone());
        }
    }
    for (n, src) in sources.iter().enumerate() {
        wires.push(Wire {
            from: src.clone(),
            to: (call, LETTERS[n].to_owned()),
        });
    }
    if let Some(e) = entry.filter(|_| flowing) {
        wires.push(Wire {
            from: (start, "next".to_owned()),
            to: (e, "in".to_owned()),
        });
    }
    if let (Some(r), Some(out)) = (ret, outs.iter().next()) {
        wires.push(Wire {
            from: (start, "next".to_owned()),
            to: (r, "in".to_owned()),
        });
        wires.push(Wire {
            from: out.clone(),
            to: (r, "value".to_owned()),
        });
    }
    for n in &mut g.nodes {
        if set.contains(&n.id) {
            n.at.1 += below;
        }
    }
    let text = |t: &str| ArgValue::Text(t.to_owned());
    g.nodes.push(Node {
        id: start,
        kind: "fn.start".to_owned(),
        at: (min_x - 260.0, min_y + below),
        args: [("name".to_owned(), text(name))].into(),
    });
    g.nodes.push(Node {
        id: call,
        kind: if flowing { "fn.do" } else { "fn.get" }.to_owned(),
        at: (cx, cy),
        args: [("name".to_owned(), text(name))].into(),
    });
    if let Some(r) = ret {
        g.nodes.push(Node {
            id: r,
            kind: "fn.return".to_owned(),
            at: (max_x + 260.0, min_y + below),
            args: Default::default(),
        });
    }
    g.wires = wires;
    Ok(call)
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

    /// Свои узлы (Вт.9): «Сбросить» (делает) зовут два события, «Удвоить» (значение)
    /// считает формулой от своего входа a и возвращает.
    #[test]
    fn own_nodes_are_called_from_events() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "fn.start", args: {"name": "Сбросить"}),
        (id: 2, kind: "set.screen", args: {"name": "n", "value": 1.0}),
        (id: 3, kind: "fn.start", args: {"name": "Удвоить"}),
        (id: 4, kind: "fn.return"),
        (id: 5, kind: "value.formula", args: {"expr": "a * 2"}),
        (id: 10, kind: "ui.on_open", args: {"name": "Main"}),
        (id: 11, kind: "fn.do", args: {"name": "Сбросить"}),
        (id: 20, kind: "ui.on_click", args: {"name": "twice"}),
        (id: 21, kind: "set.screen", args: {"name": "n"}),
        (id: 22, kind: "fn.get", args: {"name": "Удвоить"}),
        (id: 23, kind: "value.screen", args: {"name": "n"}),
        (id: 30, kind: "ui.on_click", args: {"name": "reset"}),
        (id: 31, kind: "fn.do", args: {"name": "Сбросить"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "next"), to: (4, "in")),
        (from: (5, "value"), to: (4, "value")),
        (from: (3, "a"), to: (5, "a")),
        (from: (10, "next"), to: (11, "in")),
        (from: (20, "next"), to: (21, "in")),
        (from: (22, "value"), to: (21, "value")),
        (from: (23, "value"), to: (22, "a")),
        (from: (30, "next"), to: (31, "in")),
    ],
)"#;
        let l = to_luau(&parse(text).unwrap()).unwrap_or_else(|e| panic!("{e:?}"));
        let mut s = crate::Scripts::new();
        let id = s.load_screen_text("own.rlogic", &l.text);
        assert!(s.errors().is_empty(), "{:?}\n{}", s.errors(), l.text);
        let a = s.actor(id).unwrap();
        let call = |kind: &'static str, key: &str| ScreenCall {
            kind,
            key: key.into(),
            row: None,
            value: None,
        };
        let n = |s: &crate::Scripts| {
            let w = std::mem::take(&mut lock(s.screen_data()).writes);
            match screen_value(&w, "screen.n") {
                Some(Value::Int(i)) => i as f64,
                Some(Value::Float(f)) => f,
                other => panic!("{other:?} {w:?}"),
            }
        };
        s.screen_event(&a, &call("open", "Main"), 0.0);
        assert_eq!(n(&s), 1.0);
        s.screen_event(&a, &call("click", "twice"), 0.0);
        s.screen_event(&a, &call("click", "twice"), 0.0);
        assert_eq!(n(&s), 4.0);
        s.screen_event(&a, &call("click", "reset"), 0.0);
        assert_eq!(n(&s), 1.0);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// «Сделать узлом» из части калькулятора: ветка «=» (табло ← текст формулы) уходит в
    /// свой узел, калькулятор считает так же.
    #[test]
    fn a_selection_becomes_an_own_node_and_works_the_same() {
        let mut g = parse(include_str!("../tests/data/calculator.rlogic")).unwrap();
        let before = g.nodes.len();
        // 34 «Записать в экран», 35 «Текст из значения», 36 «Формула», 41 «fresh».
        let call = make_own(&mut g, &[34, 35, 36, 41], "Посчитать").unwrap();
        assert_eq!(g.nodes.len(), before + 2);
        let c = g.nodes.iter().find(|n| n.id == call).unwrap();
        assert_eq!(c.kind, "fn.do");
        // Входы формулы (acc, число табло, op) снаружи → a, b, c у вызова.
        assert_eq!(
            g.wires
                .iter()
                .filter(|w| w.to.0 == call && w.to.1 != "in")
                .count(),
            3
        );
        let l = to_luau(&g).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(
            l.text.contains("local function __fn1(a, b, c, d)"),
            "{}",
            l.text
        );
        let mut s = crate::Scripts::new();
        let id = s.load_screen_text("calc.rlogic", &l.text);
        assert!(s.errors().is_empty(), "{:?}\n{}", s.errors(), l.text);
        let a = s.actor(id).unwrap();
        let call = |kind: &'static str, row: Option<usize>| ScreenCall {
            kind,
            key: if kind == "open" { "Main" } else { "key" }.into(),
            row,
            value: None,
        };
        s.screen_event(&a, &call("open", None), 0.0);
        // 1 2 + 3 =: строки 8, 9, 15, 10, 14.
        for row in [8, 9, 15, 10, 14] {
            s.screen_event(&a, &call("click", Some(row)), 0.0);
        }
        let w = std::mem::take(&mut lock(s.screen_data()).writes);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(
            screen_value(&w, "screen.shown"),
            Some(Value::Text("15".into()))
        );
        // Ошибки: событие и пустое выделение.
        let mut g2 = parse(include_str!("../tests/data/calculator.rlogic")).unwrap();
        assert!(
            make_own(&mut g2, &[10, 11], "Х")
                .unwrap_err()
                .contains("событие")
        );
        assert!(make_own(&mut g2, &[], "Х").is_err());
        // Чистые значения → «Значение своего узла».
        let v = make_own(&mut g2, &[36], "Действие").unwrap();
        assert_eq!(g2.nodes.iter().find(|n| n.id == v).unwrap().kind, "fn.get");
        assert!(to_luau(&g2).is_ok());
    }

    #[test]
    fn own_node_mistakes_are_named() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "fn.start", args: {"name": "А"}),
        (id: 2, kind: "fn.start", args: {"name": "А"}),
        (id: 3, kind: "ui.on_open", args: {"name": "Main"}),
        (id: 4, kind: "fn.do", args: {"name": "Нет такого"}),
        (id: 5, kind: "fn.return"),
    ],
    wires: [
        (from: (3, "next"), to: (4, "in")),
        (from: (4, "next"), to: (5, "in")),
    ],
)"#;
        let e = to_luau(&parse(text).unwrap()).unwrap_err();
        assert!(e.iter().any(|e| e.text.contains("уже есть")), "{e:?}");
        assert!(
            e.iter()
                .any(|e| e.node == Some(4) && e.text.contains("нет")),
            "{e:?}"
        );
        assert!(
            e.iter()
                .any(|e| e.node == Some(5) && e.text.contains("только в теле")),
            "{e:?}"
        );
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
