//! Разбор Luau деревом (ЛБ.1): готовая грамматика `tree-sitter-luau` вместо самодельного
//! разбора по буквам там, где нужна структура кода.
//!
//! Что даёт дерево:
//! - подсветку, которая не путается на сложном коде: код внутри `` `строки {x}` ``,
//!   имя функции у `function a.b:c()`, поле таблицы `{ fast = true }`;
//! - список функций файла (справа в редакторе, щелчок — к строке).
//!
//! Быстрые подсказки (`complete`, `hover`, пары блоков) остаются на простом разборе из
//! `luau_text`: им хватает слов, а дерево на каждом нажатии им не нужно.
//! Ошибки кода по-прежнему находит сам Luau (`luau_text::check`): дерево tree-sitter
//! чинит сломанный текст догадками (`x = 1 + if a then b()` для него целое), поэтому
//! его места ошибок неточны и в редактор не выводятся.

use std::cell::RefCell;
use std::ops::Range;

use tree_sitter::{Node, Parser, Tree};

use super::luau_text::{KEYWORDS, KNOWN, Tok};

/// Куски текста с видом.
type Toks = Vec<(Range<usize>, Tok)>;

thread_local! {
    static PARSER: RefCell<Option<Parser>> = const { RefCell::new(None) };
    /// Последний разобранный текст и его куски: раскладка зовёт подсветку каждый кадр.
    static LAST: RefCell<(String, Toks)> =
        const { RefCell::new((String::new(), Vec::new())) };
}

/// Дерево текста (`None`, если грамматика не загрузилась — тогда редактор живёт без дерева).
pub(crate) fn parse(text: &str) -> Option<Tree> {
    PARSER.with(|p| {
        let mut p = p.borrow_mut();
        if p.is_none() {
            let mut parser = Parser::new();
            parser
                .set_language(&tree_sitter_luau::LANGUAGE.into())
                .ok()?;
            *p = Some(parser);
        }
        p.as_mut()?.parse(text, None)
    })
}

/// Куски текста для подсветки: идут подряд и покрывают весь текст, как у
/// `luau_text::tokens`. Без дерева — простой разбор.
pub(crate) fn tokens(text: &str) -> Vec<(Range<usize>, Tok)> {
    let cached = LAST.with(|l| {
        let l = l.borrow();
        (l.0 == text).then(|| l.1.clone())
    });
    if let Some(t) = cached {
        return t;
    }
    let toks = match parse(text) {
        Some(tree) => tokens_of(&tree, text),
        None => super::luau_text::tokens(text),
    };
    LAST.with(|l| *l.borrow_mut() = (text.to_owned(), toks.clone()));
    toks
}

fn tokens_of(tree: &Tree, text: &str) -> Vec<(Range<usize>, Tok)> {
    let mut leaves: Vec<(Range<usize>, Tok)> = Vec::new();
    let mut strings: Vec<Range<usize>> = Vec::new();
    walk(tree.root_node(), text, &mut leaves, &mut strings);
    leaves.sort_by_key(|(r, _)| r.start);
    // Промежутки между листьями: пробелы, а внутри строки — сама строка.
    let mut out = Vec::with_capacity(leaves.len() * 2);
    let mut at = 0;
    let gap = |out: &mut Vec<(Range<usize>, Tok)>, a: usize, b: usize| {
        if a >= b {
            return;
        }
        let tok = if strings.iter().any(|s| s.start <= a && b <= s.end) {
            Tok::Str
        } else if text[a..b].trim().is_empty() {
            Tok::Space
        } else {
            Tok::Punct
        };
        out.push((a..b, tok));
    };
    for (r, tok) in leaves {
        if r.start < at || r.is_empty() {
            continue;
        }
        gap(&mut out, at, r.start);
        at = r.end;
        out.push((r, tok));
    }
    gap(&mut out, at, text.len());
    out
}

fn walk(
    node: Node,
    text: &str,
    out: &mut Vec<(Range<usize>, Tok)>,
    strings: &mut Vec<Range<usize>>,
) {
    let kind = node.kind();
    if node.is_missing() {
        return;
    }
    match kind {
        "comment" => {
            out.push((node.byte_range(), Tok::Comment));
            return;
        }
        "string" => {
            strings.push(node.byte_range());
            // В строке `…{x}…` код внутри скобок — обычный код.
            let mut c = node.walk();
            for ch in node.children(&mut c) {
                if ch.kind() == "interpolation" {
                    walk(ch, text, out, strings);
                } else {
                    out.push((ch.byte_range(), Tok::Str));
                }
            }
            return;
        }
        // Тип `number` внутри — тоже лист «number», но не число.
        "builtin_type" => {
            out.push((node.byte_range(), Tok::Known));
            return;
        }
        "number" if node.is_named() => {
            out.push((node.byte_range(), Tok::Number));
            return;
        }
        "true" | "false" | "nil" => {
            out.push((node.byte_range(), Tok::Literal));
            return;
        }
        _ => {}
    }
    if node.child_count() == 0 {
        let word = &text[node.byte_range()];
        let tok = if kind == "identifier" {
            ident_tok(node, word)
        } else if !node.is_named() && KEYWORDS.contains(&kind) {
            Tok::Keyword
        } else if word.trim().is_empty() {
            Tok::Space
        } else {
            Tok::Punct
        };
        out.push((node.byte_range(), tok));
        return;
    }
    let mut c = node.walk();
    for ch in node.children(&mut c) {
        walk(ch, text, out, strings);
    }
}

/// Цвет имени по месту в дереве.
fn ident_tok(node: Node, word: &str) -> Tok {
    let Some(parent) = node.parent() else {
        return Tok::Ident;
    };
    let is = |field: &str| parent.child_by_field_name(field) == Some(node);
    // Имя объявляемой функции: `function f`, `function a.b`, `function a:b`.
    let names_function = |n: Node| {
        n.parent().is_some_and(|g| {
            g.kind() == "function_declaration" && g.child_by_field_name("name") == Some(n)
        })
    };
    match parent.kind() {
        "function_declaration" if is("name") => Tok::FnName,
        "dot_index_expression" if is("field") => {
            if names_function(parent) {
                Tok::FnName
            } else {
                Tok::Field
            }
        }
        "method_index_expression" if is("method") => {
            if names_function(parent) {
                Tok::FnName
            } else {
                Tok::Field
            }
        }
        "field" if is("name") => Tok::Field,
        _ if KNOWN.contains(&word) => Tok::Known,
        _ => Tok::Ident,
    }
}

/// Функция в списке «В этом файле».
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Outline {
    /// Как написано: `update`, `me.jump`, `t:go`.
    pub name: String,
    /// Строка (с 1).
    pub line: usize,
    pub local: bool,
    /// Её зовёт движок сам (`update`, `on_touch`…, каталог возможностей).
    pub engine: bool,
}

/// Функции файла по порядку: объявления `function …` и `local x = function …`.
pub(crate) fn outline(text: &str) -> Vec<Outline> {
    let Some(tree) = parse(text) else {
        return Vec::new();
    };
    let handlers = reyvec_app::for_editor::catalog::HANDLERS;
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut c = node.walk();
        let kids: Vec<Node> = node.children(&mut c).collect();
        for ch in kids.iter().rev() {
            stack.push(*ch);
        }
        if node.is_error() {
            // Недописанный блок дерево не собирает в объявление: `function имя` внутри
            // сломанного куска — всё равно функция, список не должен мигать при наборе.
            for (i, kid) in kids.iter().enumerate() {
                let named = |n: Node| {
                    matches!(
                        n.kind(),
                        "identifier" | "dot_index_expression" | "method_index_expression"
                    )
                };
                if kid.kind() == "function"
                    && let Some(n) = kids.get(i + 1).filter(|n| named(**n))
                {
                    let name = text[n.byte_range()].to_owned();
                    let local = i > 0 && kids[i - 1].kind() == "local";
                    out.push(Outline {
                        engine: !local && handlers.iter().any(|h| h.name == name),
                        name,
                        line: kid.start_position().row + 1,
                        local,
                    });
                }
            }
            continue;
        }
        let line = node.start_position().row + 1;
        let local = node.child(0).is_some_and(|p| p.kind() == "local");
        let name = match node.kind() {
            "function_declaration" => node
                .child_by_field_name("name")
                .map(|n| text[n.byte_range()].to_owned()),
            // `x = function() … end`: имя — слева от `=`.
            "assignment_statement" => {
                let names = node.child_by_field_name("name").or_else(|| node.child(0));
                let value = node
                    .named_children(&mut node.walk())
                    .find(|n| n.kind() == "expression_list")
                    .and_then(|l| l.named_child(0));
                match (names, value) {
                    (Some(n), Some(v)) if v.kind() == "function_definition" => {
                        Some(text[n.byte_range()].to_owned())
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(name) = name else { continue };
        let local = local
            || node
                .parent()
                .is_some_and(|p| p.kind() == "variable_declaration");
        let engine = !local && handlers.iter().any(|h| h.name == name);
        out.push(Outline {
            name,
            line,
            local,
            engine,
        });
    }
    out.sort_by_key(|o| o.line);
    out
}

/// Параметр поведения, как его видно из текста `params { }` (ЛА.2), без запуска.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParamSeen {
    pub name: String,
    /// `seconds`, `number`, `flag`, `text`, `thing`, `sound`.
    pub kind: &'static str,
    /// Значение по умолчанию, как написано: `0.5`, `true`, `"дверь"`.
    pub default: String,
    pub title: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Что поведение объявило вверху файла: параметры, сигналы и места, которые редактор не
/// может прочитать без запуска (не число и не строка — «редактор не видит значение»).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Declared {
    pub params: Vec<ParamSeen>,
    pub emits: Vec<String>,
    /// Где (байты), строка (с 1) и что не так.
    pub unseen: Vec<(Range<usize>, usize, String)>,
}

const KINDS: [&str; 6] = ["seconds", "number", "flag", "text", "thing", "sound"];

/// Объявления `params { }` и `emits { }` на верхнем уровне файла.
pub(crate) fn declared(text: &str) -> Declared {
    let mut out = Declared::default();
    let Some(tree) = parse(text) else {
        return out;
    };
    let src = |n: Node| &text[n.byte_range()];
    let root = tree.root_node();
    let mut c = root.walk();
    for stmt in root.named_children(&mut c) {
        // `params {…}` или `local P = params {…}`.
        let call = if stmt.kind() == "function_call" {
            Some(stmt)
        } else {
            find_call(stmt)
        };
        let Some(call) = call else { continue };
        let Some(name) = call.child_by_field_name("name") else {
            continue;
        };
        let Some(table) = call
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
            .filter(|t| t.kind() == "table_constructor")
        else {
            continue;
        };
        let mut tc = table.walk();
        let fields: Vec<Node> = table
            .named_children(&mut tc)
            .filter(|f| f.kind() == "field")
            .collect();
        match src(name) {
            "params" => {
                for f in fields {
                    let line = f.start_position().row + 1;
                    let at = f.byte_range();
                    let (Some(key), Some(value)) = (
                        f.child_by_field_name("name"),
                        f.child_by_field_name("value"),
                    ) else {
                        continue;
                    };
                    match param_of(src(key), value, text) {
                        Some(p) => out.params.push(p),
                        None => out.unseen.push((
                            at,
                            line,
                            format!(
                                "params: «{}» — редактор не видит значение: пишите число, \
                                 да/нет, текст в кавычках или seconds(…), number(…)…",
                                src(key)
                            ),
                        )),
                    }
                }
            }
            "emits" => {
                for f in fields {
                    match f
                        .child_by_field_name("value")
                        .filter(|v| v.kind() == "string")
                    {
                        Some(v) => out.emits.push(string_of(v, text)),
                        None => out.unseen.push((
                            f.byte_range(),
                            f.start_position().row + 1,
                            "emits: редактор видит только имена в кавычках".into(),
                        )),
                    }
                }
            }
            _ => {}
        }
    }
    out.params.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Вызов в правой части `local x = вызов {…}`.
fn find_call(stmt: Node) -> Option<Node> {
    let assign = if stmt.kind() == "variable_declaration" {
        stmt.named_child(0)?
    } else {
        stmt
    };
    if assign.kind() != "assignment_statement" {
        return None;
    }
    let mut c = assign.walk();
    let list = assign
        .named_children(&mut c)
        .find(|n| n.kind() == "expression_list")?;
    list.named_child(0).filter(|v| v.kind() == "function_call")
}

/// Текст строки без кавычек.
fn string_of(n: Node, text: &str) -> String {
    n.child_by_field_name("content")
        .map(|c| text[c.byte_range()].to_owned())
        .unwrap_or_default()
}

fn literal(n: Node, text: &str) -> Option<(&'static str, String)> {
    Some(match n.kind() {
        "number" => ("number", text[n.byte_range()].to_owned()),
        "true" | "false" => ("flag", text[n.byte_range()].to_owned()),
        "string" => ("text", format!("{:?}", string_of(n, text))),
        _ => return None,
    })
}

fn param_of(name: &str, value: Node, text: &str) -> Option<ParamSeen> {
    if let Some((kind, default)) = literal(value, text) {
        return Some(ParamSeen {
            name: name.to_owned(),
            kind,
            default,
            title: String::new(),
            min: None,
            max: None,
        });
    }
    if value.kind() != "function_call" {
        return None;
    }
    let f = &text[value.child_by_field_name("name")?.byte_range()];
    let kind = KINDS.into_iter().find(|k| *k == f)?;
    let args = value.child_by_field_name("arguments")?;
    let mut c = args.walk();
    let args: Vec<Node> = args.named_children(&mut c).collect();
    let (_, default) = literal(*args.first()?, text)?;
    let title = args
        .get(1)
        .filter(|a| a.kind() == "string")
        .map(|a| string_of(*a, text))
        .unwrap_or_default();
    let num = |i: usize| {
        args.get(i)
            .filter(|a| a.kind() == "number")
            .and_then(|a| text[a.byte_range()].parse().ok())
    };
    Some(ParamSeen {
        name: name.to_owned(),
        kind,
        default,
        title,
        min: num(2),
        max: num(3),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok_of(text: &str, word: &str) -> Tok {
        let at = text.find(word).expect("слово есть");
        tokens(text)
            .into_iter()
            .find(|(r, _)| r.start == at)
            .map(|(_, t)| t)
            .unwrap_or_else(|| panic!("кусок начинается со слова {word:?}"))
    }

    const SAMPLE: &str = "-- ловушка\n\
        local s = `жизнь {me.hp} ок`\n\
        function update(me, hero, dt)\n  \
          if me.touching and not s then\n    \
            scene.open(\"door\", { fast = true })\n  \
          end\n\
        end\n\
        local function helper(a: number): string\n  \
          return [==[ x ]] y ]==]\n\
        end\n\
        function me:on_hit(other) x = me.pos.x + 1 end\n\
        local go = function() end\n";

    #[test]
    fn tokens_cover_text_in_order() {
        for text in [SAMPLE, "", "if x then", "local s = \"не закрыта\nx = 1"] {
            let t = tokens(text);
            let mut at = 0;
            for (r, _) in &t {
                assert_eq!(r.start, at, "{text:?}: {t:?}");
                at = r.end;
            }
            assert_eq!(at, text.len());
        }
    }

    #[test]
    fn colours_follow_the_tree() {
        assert_eq!(tok_of(SAMPLE, "-- ловушка"), Tok::Comment);
        assert_eq!(tok_of(SAMPLE, "local"), Tok::Keyword);
        // Код внутри строки с подстановкой — код, а текст вокруг — строка.
        assert_eq!(tok_of(SAMPLE, "me.hp"), Tok::Known);
        assert_eq!(tok_of(SAMPLE, "hp}"), Tok::Field);
        assert_eq!(tok_of(SAMPLE, "`жизнь"), Tok::Str);
        assert_eq!(tok_of(SAMPLE, " ок`"), Tok::Str);
        assert_eq!(tok_of(SAMPLE, "update"), Tok::FnName);
        assert_eq!(tok_of(SAMPLE, "open("), Tok::Field);
        assert_eq!(tok_of(SAMPLE, "fast"), Tok::Field);
        assert_eq!(tok_of(SAMPLE, "true"), Tok::Literal);
        assert_eq!(tok_of(SAMPLE, "helper"), Tok::FnName);
        assert_eq!(tok_of(SAMPLE, "number"), Tok::Known);
        assert_eq!(tok_of(SAMPLE, "[==["), Tok::Str);
        assert_eq!(tok_of(SAMPLE, "on_hit"), Tok::FnName);
        assert_eq!(tok_of(SAMPLE, "x = me"), Tok::Ident);
    }

    #[test]
    fn outline_lists_functions() {
        let o = outline(SAMPLE);
        let names: Vec<(&str, usize, bool, bool)> = o
            .iter()
            .map(|f| (f.name.as_str(), f.line, f.local, f.engine))
            .collect();
        // Недописанная функция тоже в списке.
        let half = outline("local function a()\n  if x then\nfunction update()\n");
        assert!(half.iter().any(|f| f.name == "a" && f.local), "{half:?}");
        assert_eq!(
            names,
            vec![
                ("update", 3, false, true),
                ("helper", 8, true, false),
                ("me:on_hit", 11, false, false),
                ("go", 12, true, false),
            ]
        );
    }

    #[test]
    fn declared_reads_params_and_emits_without_running() {
        let text = "local P = params {\n\
            delay = seconds(0.5, \"Задержка\"),\n\
            dmg = number(1, \"Урон\", 0, 10),\n\
            on = flag(true),\n\
            speed = 2,\n\
            bad = math.pi,\n\
        }\n\
        emits { \"сработала\", x }\n\
        function update(me) end\n";
        let d = declared(text);
        let got: Vec<(&str, &str, &str, &str)> = d
            .params
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.kind,
                    p.default.as_str(),
                    p.title.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("delay", "seconds", "0.5", "Задержка"),
                ("dmg", "number", "1", "Урон"),
                ("on", "flag", "true", ""),
                ("speed", "number", "2", ""),
            ]
        );
        let dmg = &d.params[1];
        assert_eq!((dmg.min, dmg.max), (Some(0.0), Some(10.0)));
        assert_eq!(d.emits, ["сработала"]);
        assert_eq!(d.unseen.len(), 2, "{:?}", d.unseen);
        assert_eq!(d.unseen[0].1, 6);
        // Без объявлений — пусто.
        assert_eq!(declared("function update() end"), Declared::default());
    }

    /// Все скрипты примеров и движка разбираются без ошибок: грамматика понимает наш Luau.
    #[test]
    fn project_scripts_parse_clean() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut seen = 0;
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in read.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "target" {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "luau") {
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    let tree = parse(&text).expect("дерево");
                    assert!(!tree.root_node().has_error(), "{}", p.display());
                    seen += 1;
                }
            }
        }
        assert!(seen > 0);
    }
}
