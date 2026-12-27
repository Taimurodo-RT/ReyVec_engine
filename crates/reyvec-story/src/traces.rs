//! Следы решений (Сц.3, `docs/roadmap/posle-fabriki.md`): у каждой переменной сюжета —
//! где её ставят (карточка «Переменная», награда задания, `story.set` в скрипте) и где
//! читают (развилка, условие варианта, подстановка в тексте, условия заданий,
//! разговоры и «ушёл» персонажей, `story.get`). Карточку «Переменная» подписывает
//! вариант ответа, который к ней ведёт: так видно, какое решение игрока что ставит.
//!
//! [`taken`] — какие решения игрок уже принял: выбранные варианты и переменные,
//! которые уже не такие, как в начале игры.

use std::collections::BTreeMap;

use crate::format::{Dialog, Node, Value};
use crate::{State, Story};

/// Где переменную ставят и где читают.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub set: Vec<String>,
    pub read: Vec<String>,
}

fn push(list: &mut Vec<String>, place: String) {
    if !list.contains(&place) {
        list.push(place);
    }
}

fn title(d: &Dialog) -> &str {
    if d.title.is_empty() { &d.id } else { &d.title }
}

/// Варианты ответа, которые ведут прямо на карточку `id`: «Пощадить».
fn chosen_into<'a>(d: &'a Dialog, id: &str) -> Vec<&'a str> {
    d.nodes
        .iter()
        .flat_map(|n| match n {
            Node::Line { choices, .. } => choices.as_slice(),
            _ => &[],
        })
        .filter(|c| c.next == id)
        .map(|c| c.text.as_str())
        .collect()
}

/// Значение для отчёта: текст в кавычках, чтобы было видно пустой.
pub(crate) fn shown(v: &Value) -> String {
    match v {
        Value::Text(t) => format!("«{t}»"),
        other => other.show(),
    }
}

/// Подставляет ли текст переменную: `{hero.name}`.
fn shows(text: &str, var: &str) -> bool {
    text.contains(&format!("{{{var}}}"))
}

/// Читает ли выражение переменную целиком (`hero.money`, но не `hero.money_max`).
fn reads(expr: &str, var: &str) -> bool {
    !expr.is_empty()
        && expr.contains(var)
        && crate::rename::rename_in_expr(&mut expr.to_string(), var, var) > 0
}

/// Строка скрипта зовёт `story.<what>("var"` (кавычки любые).
fn script_calls(line: &str, what: &str, var: &str) -> bool {
    [
        format!("story.{what}(\"{var}\""),
        format!("story.{what}('{var}'"),
    ]
    .iter()
    .any(|p| line.contains(p.as_str()))
}

/// Следы всех переменных сюжета. `scripts` — скрипты проекта: (имя файла, текст).
pub fn traces(story: &Story, scripts: &[(String, String)]) -> BTreeMap<String, Trace> {
    let mut out: BTreeMap<String, Trace> = BTreeMap::new();
    for var in story.vars.keys() {
        let v = var.as_str();
        let t = out.entry(var.clone()).or_default();
        for d in story.dialogs.values() {
            let name = title(d);
            for n in &d.nodes {
                match n {
                    Node::Set { id, changes, .. } if changes.iter().any(|c| c.var == v) => {
                        let by = chosen_into(d, id);
                        let what = changes
                            .iter()
                            .filter(|c| c.var == v)
                            .map(|c| match (&c.to, c.add) {
                                (Some(to), _) => format!(" → {}", shown(to)),
                                (None, Some(add)) => format!(" + {add}"),
                                _ => String::new(),
                            })
                            .collect::<String>();
                        let place = if by.is_empty() {
                            format!("диалог «{name}», карточка {id}{what}")
                        } else {
                            format!("диалог «{name}», выбор «{}»{what}", by.join("» или «"))
                        };
                        push(&mut t.set, place);
                    }
                    Node::Check { id, when, .. } if reads(when, v) => {
                        push(&mut t.read, format!("диалог «{name}», развилка {id}"));
                    }
                    Node::Line {
                        id, text, choices, ..
                    } => {
                        if shows(text, v) {
                            push(&mut t.read, format!("диалог «{name}», текст реплики {id}"));
                        }
                        for c in choices {
                            if reads(&c.when, v) {
                                push(
                                    &mut t.read,
                                    format!("диалог «{name}», вариант «{}» виден по нему", c.text),
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for q in story.quests.values() {
            if q.rewards.iter().any(|r| r.var == v) {
                push(&mut t.set, format!("награда задания «{}»", q.title));
            }
            if reads(&q.fail_when, v) {
                push(&mut t.read, format!("задание «{}», провал", q.title));
            }
            for s in &q.stages {
                if reads(&s.done_when, v) {
                    push(
                        &mut t.read,
                        format!("задание «{}», стадия {}", q.title, s.id),
                    );
                }
            }
        }
        for c in story.characters.values() {
            if c.chats.iter().any(|ch| reads(&ch.when, v)) {
                push(&mut t.read, format!("разговоры персонажа «{}»", c.name));
            }
            if reads(&c.gone, v) {
                push(
                    &mut t.read,
                    format!("персонаж «{}» уходит из сюжета", c.name),
                );
            }
        }
        for (file, text) in scripts {
            for (i, line) in text.lines().enumerate() {
                if script_calls(line, "set", v) {
                    push(&mut t.set, format!("скрипт {file}, строка {}", i + 1));
                }
                if script_calls(line, "get", v) {
                    push(&mut t.read, format!("скрипт {file}, строка {}", i + 1));
                }
            }
        }
    }
    out
}

/// Отчёт: переменная, значение в начале, где ставят, где читают; ниже — то, что ставят,
/// но не читают (может читать экран игры), и то, что читают, но не ставят.
pub fn report(story: &Story, traces: &BTreeMap<String, Trace>) -> String {
    let mut out = Vec::new();
    for (var, t) in traces {
        let start = story.vars.get(var).map(shown).unwrap_or_default();
        out.push(format!("{var} (в начале {start})"));
        if t.set.is_empty() {
            out.push("  ставят: нигде".to_owned());
        }
        for s in &t.set {
            out.push(format!("  ставят: {s}"));
        }
        if t.read.is_empty() {
            out.push("  читают: нигде в сюжете (может читать экран или таблица)".to_owned());
        }
        for r in &t.read {
            out.push(format!("  читают: {r}"));
        }
    }
    let frozen: Vec<&str> = traces
        .iter()
        .filter(|(_, t)| t.set.is_empty() && !t.read.is_empty())
        .map(|(v, _)| v.as_str())
        .collect();
    if !frozen.is_empty() {
        out.push(format!(
            "Читают, но никто не ставит (всегда как в начале): {}",
            frozen.join(", ")
        ));
    }
    out.join("\n")
}

/// Какие решения игрок уже принял: выбранные варианты ответа (диалог и текст) и
/// переменные, которые уже не такие, как в начале.
pub fn taken(story: &Story, state: &State) -> Vec<String> {
    let mut out = Vec::new();
    for d in story.dialogs.values() {
        for e in crate::translate::dialog_entries(d) {
            if state.chosen.contains(&e.key) {
                out.push(format!("выбрал в «{}»: «{}»", title(d), e.text));
            }
        }
    }
    for (var, start) in &story.vars {
        match state.vars.get(var) {
            Some(now) if now != start => {
                out.push(format!(
                    "{var}: было {}, стало {}",
                    start.show(),
                    now.show()
                ));
            }
            _ => {}
        }
    }
    out
}

/// Скрипты проекта (`**/*.luau`, кроме `target` и скрытых папок) для [`traces`].
pub fn project_scripts(root: &std::path::Path) -> Vec<(String, String)> {
    fn walk(
        dir: &std::path::Path,
        root: &std::path::Path,
        depth: usize,
        out: &mut Vec<(String, String)>,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut list: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        list.sort();
        for p in list {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if p.is_dir() {
                if depth < 6 && !name.starts_with('.') && name != "target" && name != "dist" {
                    walk(&p, root, depth + 1, out);
                }
            } else if name.ends_with(".luau")
                && let Ok(text) = std::fs::read_to_string(&p)
            {
                let rel = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out);
    out
}

/// Отчёт следов решений проекта: сюжет `story/` и скрипты.
pub fn project(root: &std::path::Path) -> String {
    let (story, _) = Story::load_dir(&root.join("story"));
    if story.vars.is_empty() {
        return "в сюжете нет переменных (story/vars.rvars)".into();
    }
    let t = traces(&story, &project_scripts(root));
    report(&story, &t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIALOG: &str = r#"(
        format: "reyvec-dialog",
        id: "test.volk",
        title: "Волк в капкане",
        nodes: [
            Line(id: "a", who: "kuznec", text: "Волк попался. Что делать?", choices: [
                (text: "Пощадить", next: "pust"),
                (text: "Уйти", next: "konec"),
            ]),
            Set(id: "pust", changes: [(var: "volk_poshchadil", to: Some(true))], next: "konec"),
            End(id: "konec"),
        ],
    )"#;
    const LATER: &str = r#"(
        format: "reyvec-dialog",
        id: "test.potom",
        nodes: [
            Check(id: "v", when: "volk_poshchadil", yes: "drug", no: "konec"),
            Line(id: "drug", who: "kuznec", text: "Волк привёл стаю на помощь."),
            End(id: "konec"),
        ],
    )"#;
    const VARS: &str =
        r#"(format: "reyvec-story-vars", version: 1, vars: {"volk_poshchadil": false})"#;

    fn story() -> Story {
        let (s, problems) = Story::from_texts(&[
            ("vars.rvars", VARS),
            (
                "characters/kuznec.rchar",
                r#"(format: "reyvec-character", id: "kuznec", name: "Кузнец")"#,
            ),
            ("dialogs/test.volk.rdlg", DIALOG),
            ("dialogs/test.potom.rdlg", LATER),
        ]);
        assert!(problems.is_empty(), "{problems:?}");
        s
    }

    /// Решение «Пощадить» ставит флаг, развилка другого диалога его читает; скрипт
    /// тоже читает. После выбора `taken` называет и вариант, и флаг.
    #[test]
    fn a_choice_sets_a_flag_that_a_later_scene_reads() {
        let s = story();
        let scripts = vec![(
            "volk.luau".to_owned(),
            "if story.get(\"volk_poshchadil\") then\n  scene.show(\"stая\")\nend".to_owned(),
        )];
        let t = traces(&s, &scripts);
        let volk = &t["volk_poshchadil"];
        assert_eq!(volk.set, ["диалог «Волк в капкане», выбор «Пощадить» → да"]);
        assert!(
            volk.read.iter().any(|r| r.contains("развилка v")),
            "{volk:?}"
        );
        assert!(
            volk.read.iter().any(|r| r == "скрипт volk.luau, строка 1"),
            "{volk:?}"
        );
        let text = report(&s, &t);
        assert!(text.contains("volk_poshchadil (в начале"), "{text}");

        let mut state = s.new_state();
        assert!(taken(&s, &state).is_empty());
        state.chosen.insert("test.volk.a.1".into());
        state
            .vars
            .insert("volk_poshchadil".into(), Value::Bool(true));
        let done = taken(&s, &state);
        assert!(done.iter().any(|l| l.contains("«Пощадить»")), "{done:?}");
        assert!(
            done.iter().any(|l| l.starts_with("volk_poshchadil: было")),
            "{done:?}"
        );
    }

    /// Встроенный пример: руду ставит скрипт ruda.luau, знакомство с кузнецом — диалог.
    #[test]
    fn the_builtin_story_traces_scripts_too() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let text = project(root);
        assert!(text.contains("hero.ruda (в начале 0)"), "{text}");
        assert!(text.contains("ruda.luau, строка"), "{text}");
    }
}
