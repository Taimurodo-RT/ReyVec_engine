//! След узлов (Ил.3): какие узлы файла `.rlogic` только что сработали.
//!
//! Пока след включён ([`Scripts::set_node_trace`]), Luau, собранный из узлов, получает в
//! начале строк вызовы `__h(узел)`: строка за строкой, по карте строк [`NodeMap`]. Вызов
//! кладёт номер узла в общий список, редактор забирает его ([`Scripts::take_node_hits`])
//! и подсвечивает узлы и провода. Номера строк не меняются: ошибки по-прежнему называют
//! узел. Выключенный след ничего не стоит: текст собирается без вызовов.

use super::*;

/// Сколько срабатываний держать до того, как их заберут: дальше старые выбрасываются.
const KEEP: usize = 512;

/// Узел, который сработал: файл (имя, как в ошибках) и номер узла в нём. С `wire` —
/// значение, пришедшее по проводу во вход узла (Ил.3б): имя входа и значение словами.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeHit {
    pub file: String,
    pub node: u32,
    pub wire: Option<(String, String)>,
}

/// Значение Luau словами для плашки на проводе: коротко, как его поймёт человек.
fn shown(v: &mlua::Value) -> String {
    let text = match v {
        mlua::Value::Nil => "пусто".to_owned(),
        mlua::Value::Boolean(b) => if *b { "да" } else { "нет" }.to_owned(),
        mlua::Value::Integer(i) => i.to_string(),
        mlua::Value::Number(n) => {
            let r = (n * 1000.0).round() / 1000.0;
            if r == r.trunc() && r.abs() < 1e15 {
                format!("{}", r as i64)
            } else {
                format!("{r}")
            }
        }
        mlua::Value::String(s) => format!("«{}»", s.to_string_lossy()),
        mlua::Value::Table(t) => format!("список ({})", t.raw_len()),
        other => other.type_name().to_owned(),
    };
    if text.chars().count() > 24 {
        format!("{}…", text.chars().take(23).collect::<String>())
    } else {
        text
    }
}

/// Общий список срабатываний: его пополняет `__node_hit`, забирает редактор.
pub(crate) type Hits = Arc<std::sync::Mutex<std::collections::VecDeque<NodeHit>>>;

/// Ставит `__node_hit(файл, узел)` в глобальные имена Luau.
pub(crate) fn install(lua: &Lua, hits: &Hits) -> mlua::Result<()> {
    let hits = Arc::clone(hits);
    let f = lua.create_function(
        move |_, (file, node, pin, value): (String, u32, Option<String>, mlua::Value)| {
            let mut h = hits.lock().unwrap_or_else(|e| e.into_inner());
            if h.len() >= KEEP {
                h.pop_front();
            }
            let wire = pin.map(|p| (p, shown(&value)));
            h.push_back(NodeHit { file, node, wire });
            Ok(())
        },
    )?;
    lua.globals().raw_set("__node_hit", f)
}

/// Текст Luau со следом: в начале каждой строки узла — `__h(узел);`.
///
/// Строки `else`, `elseif`, `end`, `until` и строки без отступа (объявления на уровне
/// файла) остаются как есть. Строка, которая открывает обработчик (`… function(…)`),
/// получает вызов в конце: он сработает, когда придёт событие, а не при загрузке.
pub(crate) fn traced(file: &str, lines: &[Option<u32>], text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for (i, line) in text.lines().enumerate() {
        if i == 0 {
            // Помощник — на первой строке, чтобы номера строк не сдвинулись.
            let f = lua_string(file);
            out.push_str(&format!(
                "local function __h(n) __node_hit({f}, n) end \
                 local function __w(n, p, v) __node_hit({f}, n, p, v) return v end "
            ));
        }
        let node = lines.get(i).copied().flatten();
        let body = line.trim_start();
        let indent = &line[..line.len() - body.len()];
        // Обработчик: `ui.on_click("key", function(row)` или `function on_touch(other)`.
        let opens = body.ends_with(')')
            && !body.ends_with("end)")
            && (body.contains("function(")
                || body.starts_with("function ")
                || body.starts_with("local function "));
        let skip = ["else", "elseif ", "end", "until "]
            .iter()
            .any(|w| body == *w || body.starts_with(w));
        match node {
            Some(n) if opens => out.push_str(&format!("{line} __h({n})")),
            Some(n) if !indent.is_empty() && !skip && !body.is_empty() => {
                out.push_str(&format!("{indent}__h({n}); {body}"));
            }
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// Строка Luau в кавычках: имя файла может содержать что угодно.
fn lua_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl Scripts {
    /// Включает и выключает след узлов (Ил.3). Файлы узлов пересобираются: со следом или
    /// без. Срабатывания копятся, пока их не заберут.
    pub fn set_node_trace(&mut self, on: bool) {
        if self.trace == on {
            return;
        }
        self.trace = on;
        for i in 0..self.files.len() {
            if is_nodes(&self.files[i].path) {
                self.compile(i);
            }
        }
        if !on {
            self.hits.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    /// Включён ли след узлов.
    pub fn node_trace(&self) -> bool {
        self.trace
    }

    /// Забирает срабатывания узлов с прошлого раза, от старых к новым.
    pub fn take_node_hits(&self) -> Vec<NodeHit> {
        self.hits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_keeps_lines_and_skips_block_words() {
        let text = "-- шапка\nui.on_click(\"key\", function(row)\n    if a then\n        b = 1\n    else\n        b = 2\n    end\nend)\n";
        let lines = [
            None,
            Some(10),
            Some(16),
            Some(17),
            Some(16),
            Some(42),
            Some(16),
            Some(10),
        ];
        let t = traced("calc.rlogic", &lines, text);
        let got: Vec<&str> = t.lines().collect();
        assert_eq!(got.len(), 8, "{t}");
        assert!(
            got[0].starts_with("local function __h(n) __node_hit(\"calc.rlogic\", n) end "),
            "{t}"
        );
        assert!(got[0].ends_with(" return v end -- шапка"), "{t}");
        assert_eq!(got[1], "ui.on_click(\"key\", function(row) __h(10)");
        assert_eq!(got[2], "    __h(16); if a then");
        assert_eq!(got[3], "        __h(17); b = 1");
        assert_eq!(got[4], "    else");
        assert_eq!(got[6], "    end");
        assert_eq!(got[7], "end)");
        let t = traced(
            "t.rlogic",
            &[None, Some(1), Some(2), Some(1)],
            "--\nfunction on_touch(other)\n    x = 1\nend\n",
        );
        assert_eq!(t.lines().nth(1), Some("function on_touch(other) __h(1)"));
        assert_eq!(t.lines().nth(3), Some("end"));
    }

    /// Калькулятор из узлов со следом считает так же, а нажатие «7» называет узлы
    /// обработчика, проверки и записи на экран.
    #[test]
    fn traced_calculator_reports_its_nodes() {
        let dir = std::env::temp_dir().join(format!("reyvec-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("calculator.rlogic");
        std::fs::write(&path, include_str!("../tests/data/calculator.rlogic")).unwrap();
        let mut s = Scripts::new();
        let id = s.load_screen(&path);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        s.set_node_trace(true);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let a = s.actor(id).unwrap();
        let call = |kind: &'static str, key: &str, row: Option<usize>| ScreenCall {
            kind,
            key: key.into(),
            row,
            value: None,
        };
        let nodes = |h: &[NodeHit]| -> Vec<u32> {
            h.iter()
                .filter(|h| h.wire.is_none())
                .map(|h| h.node)
                .collect()
        };
        s.screen_event(&a, &call("open", "Main", None), 0.0);
        let opened = s.take_node_hits();
        assert_eq!(nodes(&opened), [1, 2, 4, 5, 6, 7], "{opened:?}");
        // Значения по проводам (Ил.3б): список клавиш пришёл в «Записать в экран».
        let wires: Vec<(u32, String, String)> = opened
            .iter()
            .filter_map(|h| h.wire.clone().map(|(p, v)| (h.node, p, v)))
            .collect();
        assert!(
            wires.iter().any(|(_, _, v)| v == "список (16)"),
            "{wires:?}"
        );
        s.screen_event(&a, &call("click", "key", Some(1)), 0.0);
        let hits = s.take_node_hits();
        assert!(hits.iter().all(|h| h.file == "calculator.rlogic"));
        assert_eq!(nodes(&hits), [10, 16, 17, 22], "{hits:?}");
        assert!(
            hits.iter()
                .any(|h| h.wire.as_ref().is_some_and(|(_, v)| v == "«8»")),
            "строка 1 — вторая клавиша, «8»: {hits:?}"
        );
        // След выключен: узлы больше не сообщают о себе.
        s.set_node_trace(false);
        s.screen_event(&a, &call("click", "key", Some(1)), 0.0);
        assert!(s.take_node_hits().is_empty());
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// Все примеры графов собираются со следом без ошибок Luau.
    #[test]
    fn every_test_graph_compiles_with_trace() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dirs = [root.join("tests/data"), root.join("../../scenes/scripts")];
        let mut n = 0;
        for p in dirs.iter().flat_map(|d| std::fs::read_dir(d).unwrap()) {
            let p = p.unwrap().path();
            if !is_nodes(&p) {
                continue;
            }
            let g = graph::parse(&std::fs::read_to_string(&p).unwrap()).unwrap();
            let Ok(l) = graph::to_luau(&g) else { continue };
            let t = traced("x.rlogic", &l.lines, &l.text);
            let lua = Lua::new();
            if let Err(e) = lua.load(&t).set_name("=x").into_function() {
                panic!("{}: {e}\n{t}", p.display());
            }
            n += 1;
        }
        assert!(n >= 4, "{n}");
    }
}
