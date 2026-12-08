//! Вид кода «Кратко» (ЛК.6): обработчики скрипта блоками, внутри — шаги словами из каталога
//! возможностей («Показать «шипы ловушки»», «Ждать «Задержка»»). Только чтение: правят код.
//! Читается деревом разбора (ЛБ.1), скрипт не запускается.

use tree_sitter::Node;

use reyvec_app::for_editor::catalog;

use super::luau_tree::{self, ParamSeen};

/// Функция скрипта блоком.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Block {
    /// «Когда коснулся» для обработчика движка, иначе «функция имя».
    pub title: String,
    /// Как написано: `on_touch(me, hero)`.
    pub code: String,
    /// Её зовёт движок сам.
    pub engine: bool,
    pub line: usize,
    pub steps: Vec<Step>,
}

/// Вид шага: от него зависит цвет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StepKind {
    /// Функция движка из каталога.
    Engine,
    /// Условие или повтор: внутри шаги глубже.
    Branch,
    /// Записать значение.
    Set,
    /// Всё остальное — как написано.
    Plain,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub depth: usize,
    pub line: usize,
    pub text: String,
    pub kind: StepKind,
}

/// Длиннее — обрезать: «Кратко» читают глазами.
const LONG: usize = 70;

fn short(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > LONG {
        format!("{}…", one.chars().take(LONG).collect::<String>())
    } else {
        one
    }
}

/// `me.params.delay` → «Задержка», строки — в «ёлочках».
fn words(text: &str, params: &[ParamSeen]) -> String {
    let mut open = false;
    let mut out: String = text
        .chars()
        .map(|c| {
            if c == '"' {
                open = !open;
                if open { '«' } else { '»' }
            } else {
                c
            }
        })
        .collect();
    // Место самого предмета — словом.
    out = out
        .replace("me.x, me.y, me.z", "здесь")
        .replace("me.x, me.y", "здесь");
    for p in params {
        let name = if p.title.is_empty() {
            &p.name
        } else {
            &p.title
        };
        out = out.replace(&format!("me.params.{}", p.name), &format!("«{name}»"));
    }
    short(&out)
}

/// Аргументы вызова без скобок.
fn args_of(node: Node, text: &str, params: &[ParamSeen]) -> String {
    let Some(a) = node.child_by_field_name("arguments") else {
        return String::new();
    };
    let inner = text[a.byte_range()]
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')');
    words(inner, params)
}

fn block_of(node: Node) -> Option<Node> {
    for field in ["body", "consequence"] {
        if let Some(b) = node.child_by_field_name(field) {
            return Some(b);
        }
    }
    let mut c = node.walk();
    node.children(&mut c).find(|n| n.kind() == "block")
}

fn steps(block: Node, depth: usize, text: &str, params: &[ParamSeen], out: &mut Vec<Step>) {
    let mut c = block.walk();
    for st in block.named_children(&mut c) {
        let line = st.start_position().row + 1;
        let mut push = |t: String, kind: StepKind| {
            out.push(Step {
                depth,
                line,
                text: t,
                kind,
            })
        };
        match st.kind() {
            "comment" => {}
            "function_call" => {
                let name = st
                    .child_by_field_name("name")
                    .map(|n| text[n.byte_range()].to_owned())
                    .unwrap_or_default();
                let args = args_of(st, text, params);
                match catalog::find(&name) {
                    Some(cap) => {
                        let t = if args.is_empty() {
                            cap.title.to_owned()
                        } else {
                            format!("{} {args}", cap.title)
                        };
                        push(t, StepKind::Engine);
                    }
                    None => push(format!("{name}({args})"), StepKind::Plain),
                }
            }
            "if_statement" => {
                let cond = st
                    .child_by_field_name("condition")
                    .map(|n| words(&text[n.byte_range()], params))
                    .unwrap_or_default();
                push(format!("если {cond}"), StepKind::Branch);
                if let Some(b) = st.child_by_field_name("consequence") {
                    steps(b, depth + 1, text, params, out);
                }
                let mut c2 = st.walk();
                for alt in st.named_children(&mut c2) {
                    let line = alt.start_position().row + 1;
                    match alt.kind() {
                        "elseif_statement" => {
                            let cond = alt
                                .child_by_field_name("condition")
                                .map(|n| words(&text[n.byte_range()], params))
                                .unwrap_or_default();
                            out.push(Step {
                                depth,
                                line,
                                text: format!("иначе если {cond}"),
                                kind: StepKind::Branch,
                            });
                            if let Some(b) = block_of(alt) {
                                steps(b, depth + 1, text, params, out);
                            }
                        }
                        "else_statement" => {
                            out.push(Step {
                                depth,
                                line,
                                text: "иначе".to_owned(),
                                kind: StepKind::Branch,
                            });
                            if let Some(b) = block_of(alt) {
                                steps(b, depth + 1, text, params, out);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "for_statement" | "while_statement" | "repeat_statement" => {
                let head = text[st.byte_range()].lines().next().unwrap_or("");
                let head = head.trim_end_matches("do").trim();
                push(
                    format!("повторять: {}", words(head, params)),
                    StepKind::Branch,
                );
                if let Some(b) = block_of(st) {
                    steps(b, depth + 1, text, params, out);
                }
            }
            "return_statement" => {
                let rest = text[st.byte_range()].trim_start_matches("return").trim();
                if rest.is_empty() {
                    push("выйти".to_owned(), StepKind::Branch);
                } else {
                    push(format!("ответ: {}", words(rest, params)), StepKind::Branch);
                }
            }
            "assignment_statement" | "variable_declaration" => {
                push(words(&text[st.byte_range()], params), StepKind::Set);
            }
            _ => push(words(&text[st.byte_range()], params), StepKind::Plain),
        }
    }
}

/// Функции файла блоками по порядку. Сломанный кусок не мешает остальным.
pub(crate) fn brief(text: &str) -> Vec<Block> {
    let Some(tree) = luau_tree::parse(text) else {
        return Vec::new();
    };
    let params = luau_tree::declared(text).params;
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut c = node.walk();
        if node.kind() != "function_declaration" {
            let kids: Vec<Node> = node.named_children(&mut c).collect();
            for k in kids.into_iter().rev() {
                // Вложенные функции — внутри своего блока, отдельным блоком не нужны.
                if k.kind() != "function_call" {
                    stack.push(k);
                }
            }
            continue;
        }
        let name = node
            .child_by_field_name("name")
            .map(|n| text[n.byte_range()].to_owned())
            .unwrap_or_default();
        let local = node.child(0).is_some_and(|p| p.kind() == "local");
        let handler = (!local)
            .then(|| catalog::find(&format!("handlers.{name}")))
            .flatten();
        let params_text = node
            .child_by_field_name("parameters")
            .map(|n| text[n.byte_range()].to_owned())
            .unwrap_or_default();
        let mut block = Block {
            title: handler.map_or_else(|| format!("функция {name}"), |h| h.title.to_owned()),
            code: format!("{name}{params_text}"),
            engine: handler.is_some(),
            line: node.start_position().row + 1,
            steps: Vec::new(),
        };
        if let Some(b) = node.child_by_field_name("body") {
            steps(b, 0, text, &params, &mut block.steps);
        }
        out.push(block);
    }
    out.sort_by_key(|b| b.line);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trap_reads_as_steps() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/scripts/trap.luau"
        ))
        .unwrap();
        let blocks = brief(&text);
        let names: Vec<&str> = blocks.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(names, ["Каждый шаг", "Когда коснулся"]);
        let touch = &blocks[1];
        assert!(touch.engine);
        let lines: Vec<&str> = touch.steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(lines[0], "если me.busy");
        assert_eq!(touch.steps[1].depth, 1, "выйти — внутри условия");
        assert_eq!(lines[1], "выйти");
        assert!(lines.contains(&"Ждать «Задержка»"), "{lines:?}");
        assert!(
            lines.iter().any(|l| l.contains("«шипы ловушки»")),
            "{lines:?}"
        );
        assert!(touch.steps.iter().all(|s| s.line > touch.line));
    }

    #[test]
    fn else_and_loops_and_own_functions() {
        let text = "local function helper(x)\n  return x * 2\nend\n\
                    function on_signal(me, name)\n  if name == \"a\" then\n    wait(1)\n  \
                    elseif name == \"b\" then\n    helper(2)\n  else\n    me.n = 0\n  end\n  \
                    for i = 1, 3 do\n    wait(0.1)\n  end\nend\n";
        let blocks = brief(text);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].title, "функция helper");
        assert!(!blocks[0].engine);
        let s: Vec<(usize, &str)> = blocks[1]
            .steps
            .iter()
            .map(|s| (s.depth, s.text.as_str()))
            .collect();
        assert_eq!(
            s,
            [
                (0, "если name == «a»"),
                (1, "Ждать 1"),
                (0, "иначе если name == «b»"),
                (1, "helper(2)"),
                (0, "иначе"),
                (1, "me.n = 0"),
                (0, "повторять: for i = 1, 3"),
                (1, "Ждать 0.1"),
            ]
        );
    }
}
