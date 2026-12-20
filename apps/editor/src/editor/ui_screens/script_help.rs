//! Помощники скрипта экрана (витрина UI, Вт.6): заготовки, которые редактор дописывает в
//! `.luau` экрана сам, чтобы скрипт не начинался с пустого листа. Обработчик события
//! блока (`ui.on_click("key", function(row) … end)`), начальное значение данных экрана в
//! `ui.on_open` и первый текст нового скрипта со всем, что экран уже ждёт.
//!
//! Всё — правка текста: файл остаётся обычным Luau, его можно дописывать руками.

use reyvec_ui::UiScreen;

/// Аргументы обработчика события и что оно значит.
pub(super) fn event_args(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "click" => ("row", "нажали"),
        "change" => ("value, row", "значение поменялось"),
        "submit" => ("text, row", "в поле нажали Enter"),
        "drop" => ("what, row", "на блок бросили"),
        "hover" => ("row", "мышь пришла на блок"),
        "leave" => ("row", "мышь ушла с блока"),
        "hold" => ("row", "держат нажатым полсекунды"),
        _ => ("row", ""),
    }
}

/// Начало строки обработчика: по нему ищется, есть ли он уже в файле.
fn handler_head(kind: &str, key: &str) -> String {
    format!("ui.on_{kind}(\"{key}\"")
}

/// Строка (с 1), где в `src` начинается обработчик `ui.on_<kind>("<key>"`.
pub(super) fn handler_line(src: &str, kind: &str, key: &str) -> Option<usize> {
    let head = handler_head(kind, key);
    src.lines()
        .position(|l| l.trim_start().starts_with(&head))
        .map(|i| i + 1)
}

/// Заготовка обработчика: пустая функция с подсказкой внутри.
fn handler_stub(kind: &str, key: &str, in_row: bool) -> String {
    let (args, about) = event_args(kind);
    let hint = if in_row && args.contains("row") {
        format!("-- {about}; row — номер строки списка (с 1)")
    } else {
        format!("-- {about}")
    };
    format!(
        "{}, function({args})\n    {hint}\nend)\n",
        handler_head(kind, key)
    )
}

/// Дописать обработчик в конец `src`, если его ещё нет. Ответ — новый текст и строка
/// внутри обработчика (туда ставится курсор).
pub(super) fn add_handler(src: &str, kind: &str, key: &str, in_row: bool) -> (String, usize) {
    if let Some(line) = handler_line(src, kind, key) {
        return (src.to_owned(), line + 1);
    }
    let mut out = src.trim_end().to_owned();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    let line = out.lines().count() + 2;
    out.push_str(&handler_stub(kind, key, in_row));
    (out, line)
}

/// Записано ли где-то в `src` значение `screen.<name>`.
pub(super) fn writes(src: &str, path: &str) -> bool {
    src.lines().any(|l| {
        let t = l.trim_start();
        t.strip_prefix(path).is_some_and(|rest| {
            rest.trim_start().starts_with('=') && !rest.trim_start().starts_with("==")
        })
    })
}

/// Начальное значение для данных экрана: список — пустая таблица, остальное — строка.
pub(super) fn default_value(list: bool) -> &'static str {
    if list { "{}" } else { "\"\"" }
}

/// Записать `path = value` в начало `ui.on_open("<screen>", …)`; обработчика нет —
/// дописать его. Ответ — новый текст и строка записи.
pub(super) fn add_open_value(src: &str, screen: &str, path: &str, value: &str) -> (String, usize) {
    if let Some(at) = src.lines().position(|l| {
        l.trim_start()
            .strip_prefix(path)
            .is_some_and(|r| r.trim_start().starts_with('=') && !r.trim_start().starts_with("=="))
    }) {
        return (src.to_owned(), at + 1);
    }
    let line_text = format!("    {path} = {value}");
    if let Some(at) = handler_line(src, "open", screen) {
        let mut lines: Vec<&str> = src.lines().collect();
        lines.insert(at, &line_text);
        let mut out = lines.join("\n");
        out.push('\n');
        return (out, at + 1);
    }
    let mut out = src.trim_end().to_owned();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    let line = out.lines().count() + 2;
    out.push_str(&format!(
        "{}, function()\n{line_text}\nend)\n",
        handler_head("open", screen)
    ));
    (out, line)
}

/// Что экран уже ждёт от скрипта: первый экран, данные `screen.*` (и списки ли они),
/// блоки с именем и их главное событие.
#[derive(Default)]
pub(super) struct Wants {
    pub screen: String,
    pub reads: Vec<(String, bool)>,
    pub handlers: Vec<(&'static str, String, bool)>,
}

/// Главные события блока: из них заготовка берёт первое (мышь над блоком и удержание —
/// не в заготовку, их дописывают кнопкой «В скрипт»).
const MAIN_EVENTS: [&str; 4] = ["click", "change", "submit", "drop"];

impl Wants {
    /// Что ждёт открытый экран `screen` с текстом файла `src`: данные, которые он
    /// читает, и блоки текущего экрана с именем.
    pub(super) fn of(screen: &UiScreen, src: &str) -> Self {
        let facts = screen.facts();
        let lists = list_reads(src);
        let now = screen.current().to_owned();
        let mut handlers = Vec::new();
        for e in facts.elements.iter().filter(|e| e.screen == now) {
            if let Some(ev) = e.events.iter().find(|ev| MAIN_EVENTS.contains(ev)) {
                handlers.push((*ev, e.id.clone(), e.in_row));
            }
        }
        // `screen.a.b` — начальное значение у `screen.a`: таблица.
        let mut reads: Vec<(String, bool)> = Vec::new();
        for r in &facts.reads {
            let Some(rest) = r.strip_prefix("screen.") else {
                continue;
            };
            let (top, table) = match rest.split_once('.') {
                Some((top, _)) => (format!("screen.{top}"), true),
                None => (r.clone(), lists.contains(r)),
            };
            match reads.iter_mut().find(|(p, _)| *p == top) {
                Some(have) => have.1 |= table,
                None => reads.push((top, table)),
            }
        }
        Self {
            screen: if now.is_empty() {
                "Main".to_owned()
            } else {
                now
            },
            reads,
            handlers,
        }
    }
}

/// Первый текст нового скрипта экрана `file`: подсказки, `ui.on_open` первого экрана с
/// начальными значениями всего, что экран читает, и пустые обработчики блоков с именем.
pub(super) fn starter(file: &str, wants: &Wants) -> String {
    let mut out = format!(
        "-- Скрипт экрана {file}.\n\
         -- Блок с .id(имя) шлёт события: ui.on_click(\"имя\", function(row) … end).\n\
         -- Данные экрана: screen.имя = значение, а в .rui — \\(screen.имя).\n\
         -- Клавиши: ui.on_key(\"enter\", function() … end).\n\n"
    );
    out.push_str(&format!(
        "{}, function()\n",
        handler_head(
            "open",
            if wants.screen.is_empty() {
                "Main"
            } else {
                &wants.screen
            }
        )
    ));
    for (path, list) in &wants.reads {
        out.push_str(&format!("    {path} = {}\n", default_value(*list)));
    }
    out.push_str("end)\n");
    for (kind, key, in_row) in &wants.handlers {
        out.push('\n');
        out.push_str(&handler_stub(kind, key, *in_row));
    }
    out
}

/// Пути `screen.*`, по которым в тексте `.rui` идёт `for … in screen.x`: это списки.
pub(super) fn list_reads(rui: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in rui.lines() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix("for ")
            && let Some((_, after)) = rest.split_once(" in ")
        {
            let path: String = after
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                .collect();
            if path.starts_with("screen.") && !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// Первый граф узлами (`.rlogic`) нового скрипта экрана (Вт.10, Вт.11): отдельные
/// стартовые узлы, от которых дальше собирают. «Экран открыли» → одна «Записать в
/// экран» со строкой на всё, что экран читает (список кнопок — из «Списка кнопок»,
/// другой список — пустой), и по событию на каждый блок с именем; кнопка в строке
/// единственного списка — «Нажали кнопку из списка».
pub(super) fn graph_starter(wants: &Wants, lists: &[String]) -> String {
    use reyvec_script::graph::{ArgValue, Graph, Node, Wire};
    let mut g = Graph {
        format: reyvec_script::graph::FORMAT.to_owned(),
        version: reyvec_script::graph::VERSION,
        ..Graph::default()
    };
    let text = |t: &str| ArgValue::Text(t.to_owned());
    let lists: Vec<&str> = lists
        .iter()
        .map(|l| l.strip_prefix("screen.").unwrap_or(l))
        .collect();
    let picked_list = match lists.as_slice() {
        [one] => Some(*one),
        _ => None,
    };
    let buttons_list = picked_list.filter(|_| {
        wants
            .handlers
            .iter()
            .any(|(kind, _, in_row)| *kind == "click" && *in_row)
    });
    let screen = if wants.screen.is_empty() {
        "Main"
    } else {
        &wants.screen
    };
    g.nodes.push(Node {
        id: 1,
        kind: "ui.on_open".to_owned(),
        at: (0.0, 0.0),
        args: [("name".to_owned(), text(screen))].into(),
    });
    let mut id = 3;
    if !wants.reads.is_empty() {
        let rows: Vec<&str> = wants
            .reads
            .iter()
            .map(|(p, _)| p.strip_prefix("screen.").unwrap_or(p))
            .collect();
        let mut args: std::collections::BTreeMap<String, ArgValue> =
            [("rows".to_owned(), text(&rows.join(" ")))].into();
        let mut list_nodes = Vec::new();
        for ((_, list), row) in wants.reads.iter().zip(&rows) {
            if !*list {
                args.insert((*row).to_owned(), text(""));
                continue;
            }
            let (kind, items) = if Some(*row) == buttons_list {
                ("screen.buttons", Some("1 2 3"))
            } else {
                ("list.new", None)
            };
            let mut a = std::collections::BTreeMap::new();
            if let Some(items) = items {
                a.insert("items".to_owned(), text(items));
            }
            g.nodes.push(Node {
                id,
                kind: kind.to_owned(),
                at: (0.0, 160.0 + 120.0 * list_nodes.len() as f32),
                args: a,
            });
            list_nodes.push((id, (*row).to_owned()));
            id += 1;
        }
        g.nodes.push(Node {
            id: 2,
            kind: "screen.write".to_owned(),
            at: (280.0, 0.0),
            args,
        });
        g.wires.push(Wire {
            from: (1, "next".to_owned()),
            to: (2, "in".to_owned()),
        });
        for (from, row) in list_nodes {
            g.wires.push(Wire {
                from: (from, "value".to_owned()),
                to: (2, row),
            });
        }
    }
    let top = 200.0 + 120.0 * wants.reads.iter().filter(|(_, l)| *l).count() as f32;
    for (i, (kind, key, in_row)) in wants.handlers.iter().enumerate() {
        let mut args: std::collections::BTreeMap<String, ArgValue> =
            [("name".to_owned(), text(key))].into();
        let kind = match picked_list {
            Some(list) if *kind == "click" && *in_row => {
                args.insert("list".to_owned(), text(list));
                "ui.on_pick".to_owned()
            }
            _ => format!("ui.on_{kind}"),
        };
        g.nodes.push(Node {
            id,
            kind,
            at: (0.0, top + 160.0 * i as f32),
            args,
        });
        id += 1;
    }
    reyvec_script::graph::to_text(&g)
}

/// Скрипты проекта (`.luau` и `.rlogic`) путями от папки проекта, для подсказок поля
/// «Скрипт» экрана. Папка обходится не чаще раза в две секунды.
pub(super) fn project_scripts(project: &std::path::Path) -> std::rc::Rc<Vec<String>> {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    type Cache = std::collections::HashMap<PathBuf, (Instant, std::rc::Rc<Vec<String>>)>;
    thread_local! {
        static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::default();
    }
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "dist" {
                continue;
            }
            if p.is_dir() {
                if depth < 6 {
                    walk(root, &p, depth + 1, out);
                }
            } else if p.extension().is_some_and(|e| e == "luau" || e == "rlogic")
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, list)) = c.get(project)
            && at.elapsed() < Duration::from_secs(2)
        {
            return list.clone();
        }
        let mut list = Vec::new();
        walk(project, project, 0, &mut list);
        list.sort();
        let list = std::rc::Rc::new(list);
        c.insert(project.to_path_buf(), (Instant::now(), list.clone()));
        list
    })
}

/// До пяти подсказок для набранного в поле «Скрипт»: сначала те, у кого имя файла
/// начинается с набранного, потом те, где оно есть где-то в пути (без учёта регистра).
/// То, что набрано целиком, в подсказки не идёт.
pub(super) fn script_matches<'a>(all: &'a [String], typed: &str) -> Vec<&'a str> {
    let t = typed.trim().to_lowercase();
    let mut first = Vec::new();
    let mut rest = Vec::new();
    for s in all {
        let low = s.to_lowercase();
        if low == t {
            continue;
        }
        let file = low.rsplit('/').next().unwrap_or(&low);
        if file.starts_with(&t) {
            first.push(s.as_str());
        } else if low.contains(&t) {
            rest.push(s.as_str());
        }
    }
    first.extend(rest);
    first.truncate(5);
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handlers_are_added_once() {
        let (src, line) = add_handler("", "click", "key", true);
        assert!(
            src.starts_with("ui.on_click(\"key\", function(row)\n"),
            "{src}"
        );
        assert_eq!(line, 2);
        assert!(src.contains("номер строки"), "{src}");
        let (again, line2) = add_handler(&src, "click", "key", true);
        assert_eq!(again, src);
        assert_eq!(line2, 2);
        let (two, l) = add_handler(&src, "change", "volume", false);
        assert!(
            two.contains("ui.on_change(\"volume\", function(value, row)"),
            "{two}"
        );
        assert_eq!(
            two.lines().nth(l - 2).unwrap(),
            "ui.on_change(\"volume\", function(value, row)"
        );
    }

    #[test]
    fn open_values_go_into_on_open() {
        let (src, line) = add_open_value("", "Main", "screen.shown", "\"\"");
        assert_eq!(
            src,
            "ui.on_open(\"Main\", function()\n    screen.shown = \"\"\nend)\n"
        );
        assert_eq!(
            src.lines().nth(line - 1).unwrap(),
            "    screen.shown = \"\""
        );
        let (src, line) = add_open_value(&src, "Main", "screen.keys", "{}");
        assert_eq!(src.lines().nth(line - 1).unwrap(), "    screen.keys = {}");
        assert!(writes(&src, "screen.keys") && writes(&src, "screen.shown"));
        assert!(!writes("if screen.shown == 1 then", "screen.shown"));
        let (same, at) = add_open_value(&src, "Main", "screen.keys", "{}");
        assert_eq!((same.as_str(), at), (src.as_str(), line));
    }

    #[test]
    fn starter_has_everything_the_screen_waits_for() {
        let rui = "screen Main {\n    for k in screen.keys {\n        Button(\"\\(k.label)\").id(key)\n    }\n}\n";
        assert_eq!(list_reads(rui), ["screen.keys"]);
        let wants = Wants {
            screen: "Main".into(),
            reads: vec![("screen.keys".into(), true), ("screen.shown".into(), false)],
            handlers: vec![("click", "key".into(), true)],
        };
        let s = starter("calc.rui", &wants);
        assert!(s.contains("ui.on_open(\"Main\", function()\n    screen.keys = {}\n    screen.shown = \"\"\nend)"), "{s}");
        assert!(s.contains("ui.on_click(\"key\", function(row)"), "{s}");
        let lua = mlua::Lua::new();
        assert!(
            lua.load(&s).into_function().is_ok(),
            "заготовка — верный Luau:\n{s}"
        );
    }

    #[test]
    fn script_hints_put_file_names_first_and_stop_at_five() {
        let all: Vec<String> = [
            "ui/menu.luau",
            "scripts/old_menu.luau",
            "ui/menu2.rlogic",
            "a/m1.luau",
            "a/m2.luau",
            "a/m3.luau",
            "a/m4.luau",
            "a/zz.luau",
        ]
        .map(String::from)
        .to_vec();
        let hint = script_matches(&all, "MEN");
        assert_eq!(
            hint,
            ["ui/menu.luau", "ui/menu2.rlogic", "scripts/old_menu.luau"]
        );
        assert_eq!(script_matches(&all, "m").len(), 5);
        assert!(!script_matches(&all, "ui/menu.luau").contains(&"ui/menu.luau"));
    }

    #[test]
    fn graph_starter_gives_separate_nodes_to_start_from() {
        let rui = "screen Main {\n    Text(\"\\(screen.shown)\")\n    for k in screen.keys {\n        Button(\"\\(k.text)\").id(key)\n    }\n    Button(\"Сброс\").id(reset)\n}\n";
        let ui = UiScreen::parse(rui).unwrap();
        let text = graph_starter(&Wants::of(&ui, rui), &list_reads(rui));
        let g = reyvec_script::graph::parse(&text).unwrap();
        let kinds: Vec<&str> = g.nodes.iter().map(|n| n.kind.as_str()).collect();
        for k in [
            "ui.on_open",
            "screen.write",
            "screen.buttons",
            "ui.on_pick",
            "ui.on_click",
        ] {
            assert!(kinds.contains(&k), "{k}: {kinds:?}");
        }
        let luau = reyvec_script::graph::to_luau(&g)
            .unwrap_or_else(|e| panic!("{e:?}\n{text}"))
            .text;
        assert!(luau.contains("screen.keys = {{value = 1"), "{luau}");
        assert!(luau.contains("screen.shown = \"\""), "{luau}");
        assert!(
            luau.contains("ui.on_click(\"key\", function(row)"),
            "{luau}"
        );
        assert!(luau.contains("screen.keys or {})[row]"), "{luau}");
        assert!(luau.contains("ui.on_click(\"reset\""), "{luau}");
    }
}
