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
}
