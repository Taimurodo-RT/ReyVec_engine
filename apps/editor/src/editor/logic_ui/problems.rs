//! «Проблемы» уровня одним списком (ЛК.4): провода без цели или с невозможным действием,
//! поведения без файла, ошибки в их скриптах (проверка типов ЛБ.2), настройки, которых в
//! скрипте нет. Щелчок по строке — к предмету; у скрипта — ещё и «Открыть».
//!
//! Скрипты проверяются один раз на версию файла (время и размер): проверка — около 10 мс.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{RichText, Ui};
use reyvec_scene::{NodeDesc, SceneFile};

use super::wires::{all_nodes, problem};
use crate::editor::outline::display_name;
use crate::editor::theme::*;

/// Одна проблема уровня.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Problem {
    /// Предмет, у которого она.
    pub(crate) path: Vec<usize>,
    /// Имя предмета для списка.
    pub(crate) name: String,
    /// Что не так, простыми словами.
    pub(crate) text: String,
    /// Скрипт и строка (с 1), если проблема в скрипте.
    pub(crate) script: Option<(PathBuf, usize)>,
}

/// Версия файла на диске: время и размер.
type Stamp = (SystemTime, u64);

/// Замечания скрипта: строка с 1 и текст.
type Remarks = Vec<(usize, String)>;

/// Что известно о скрипте: замечания и имена его настроек (`params`).
#[derive(Clone, Default)]
pub(crate) struct Seen {
    pub(crate) remarks: Remarks,
    pub(crate) params: Vec<String>,
}

/// Последний собранный список: папка сцены, когда, список.
type Last = (Option<PathBuf>, std::time::Instant, Vec<Problem>);

thread_local! {
    /// Скрипты по файлам: пересчёт, только если файл поменялся.
    static SEEN: RefCell<HashMap<PathBuf, (Stamp, Seen)>> = RefCell::new(HashMap::new());
    /// Последний список проблем уровня: папка сцены, когда собран, список. Список нужен
    /// и дереву, и вкладке каждый кадр — собирается не чаще раза в полсекунды.
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// Скрипт: замечания проверки и настройки; `None` — файла нет.
pub(crate) fn script_seen(path: &Path) -> Option<Seen> {
    let meta = std::fs::metadata(path).ok()?;
    let stamp = (meta.modified().ok()?, meta.len());
    if let Some(found) = SEEN.with(|s| {
        s.borrow()
            .get(path)
            .filter(|(at, _)| *at == stamp)
            .map(|(_, r)| r.clone())
    }) {
        return Some(found);
    }
    let file = std::fs::read_to_string(path).ok()?;
    // Узлы (`.rlogic`): проверяется их перевод в Luau, замечания — на узлах.
    let text = crate::editor::logic_nodes::luau_text(path, &file).unwrap_or_default();
    let seen = Seen {
        remarks: crate::editor::logic_nodes::remarks_of(path, &file),
        params: crate::editor::luau_tree::declared(&text)
            .params
            .into_iter()
            .map(|p| p.name)
            .collect(),
    };
    SEEN.with(|s| {
        s.borrow_mut()
            .insert(path.to_owned(), (stamp, seen.clone()))
    });
    Some(seen)
}

/// Замечания проверки скрипта (строка с 1, текст); `None` — файла нет.
pub(crate) fn script_remarks(path: &Path) -> Option<Remarks> {
    script_seen(path).map(|s| s.remarks)
}

/// Проблемы одного предмета (`dir` — папка сцены).
fn of_node(file: &SceneFile, dir: Option<&Path>, path: &[usize], n: &NodeDesc) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut add = |text: String, script: Option<(PathBuf, usize)>| {
        out.push(Problem {
            path: path.to_vec(),
            name: display_name(n),
            text,
            script,
        })
    };
    for w in &n.wires {
        if let Some(p) = problem(file, path, w) {
            add(format!("провод: {p}"), None);
        }
    }
    let Some(dir) = dir else { return out };
    for b in n.behaviour_list().unwrap_or_default() {
        let full = dir.join(&b.file);
        match script_seen(&full) {
            None => add(format!("нет файла {}", b.file), None),
            Some(seen) => {
                for (line, text) in seen.remarks {
                    let at = if line > 0 {
                        format!(", строка {line}")
                    } else {
                        String::new()
                    };
                    add(
                        format!("{}{at}: {text}", b.file),
                        Some((full.clone(), line)),
                    );
                }
                for key in b.params.keys() {
                    if !seen.params.contains(key) {
                        add(
                            format!("{}: настройки «{key}» в скрипте нет", b.file),
                            Some((full.clone(), 1)),
                        );
                    }
                }
            }
        }
    }
    out
}

/// Все проблемы уровня по порядку дерева.
pub(crate) fn collect(file: &SceneFile) -> Vec<Problem> {
    let dir = file.dir.as_deref();
    all_nodes(file)
        .into_iter()
        .flat_map(|(path, n)| of_node(file, dir, &path, n))
        .collect()
}

/// То же, но не чаще раза в полсекунды для той же сцены (для дерева и вкладки).
pub(crate) fn recent(file: &SceneFile) -> Vec<Problem> {
    let now = std::time::Instant::now();
    if let Some(list) = LAST.with(|l| {
        l.borrow().as_ref().and_then(|(dir, at, list)| {
            (*dir == file.dir && now.duration_since(*at).as_secs_f32() < 0.5).then(|| list.clone())
        })
    }) {
        return list;
    }
    let list = collect(file);
    LAST.with(|l| *l.borrow_mut() = Some((file.dir.clone(), now, list.clone())));
    list
}

/// Что выбрали в списке.
pub(crate) enum Pick {
    /// Перейти к предмету.
    Node(Vec<usize>),
    /// Открыть скрипт.
    Script(PathBuf),
}

/// Вкладка «Проблемы» внизу «Уровня».
pub(crate) fn problems_tab(ui: &mut Ui, file: Option<&SceneFile>) -> Option<Pick> {
    let Some(file) = file else {
        ui.label(RichText::new("Уровень не открыт").color(MUTED));
        return None;
    };
    let list = recent(file);
    if list.is_empty() {
        ui.label(RichText::new("Проблем нет: провода находят цели, скрипты читаются.").color(GOOD));
        return None;
    }
    let mut pick = None;
    ui.label(
        RichText::new(format!("Проблем: {}", list.len()))
            .small()
            .color(MUTED),
    );
    for p in &list {
        ui.horizontal(|ui| {
            if ui
                .link(RichText::new(&p.name).color(TEXT))
                .on_hover_text("Перейти к предмету")
                .clicked()
            {
                pick = Some(Pick::Node(p.path.clone()));
            }
            ui.label(RichText::new(&p.text).color(BAD));
            if let Some((script, _)) = &p.script
                && ui.add(crate::editor::widgets::mini("Открыть")).clicked()
            {
                pick = Some(Pick::Script(script.clone()));
            }
        });
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wires_scripts_and_params_are_listed() {
        let dir = std::env::temp_dir().join(format!("reyvec-lk4-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
            dir.join("scripts/ok.luau"),
            "params { delay = seconds(0.5, \"Задержка\") }\nfunction on_touch(me, hero)\n    scene.show(\"дверь\")\nend\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("scripts/bad.luau"),
            "function on_touch(me, hero)\n    scene.shwo(\"дверь\")\nend\n",
        )
        .unwrap();
        // Узлы: хорошие — без замечаний (RON не проверяется как Luau), без предмета у
        // «Показать» — замечание на узле.
        std::fs::write(
            dir.join("scripts/good.rlogic"),
            crate::editor::logic_nodes::STARTER,
        )
        .unwrap();
        std::fs::write(
            dir.join("scripts/broken.rlogic"),
            r#"(format: "reyvec-logic", version: 1,
    nodes: [(id: 1, kind: "handlers.on_touch"), (id: 2, kind: "scene.show")],
    wires: [(from: (1, "next"), to: (2, "in"))])"#,
        )
        .unwrap();
        let text = r#"(format: "reyvec-scene", version: 1, nodes: [
            (name: "плита", shapes: [], button: (size: (0.24, 0.04)), wires: [(on: Pressed, to: "нет такого", do: Open)]),
            (name: "узлы", shapes: [], behaviours: [(file: "scripts/good.rlogic")]),
            (name: "сломанные узлы", shapes: [], behaviours: [(file: "scripts/broken.rlogic")]),
            (name: "a", shapes: [], behaviours: [(file: "scripts/ok.luau", params: {"delay": 1.0, "лишняя": 2.0})]),
            (name: "b", shapes: [], behaviours: [(file: "scripts/bad.luau")]),
            (name: "c", shapes: [], behaviours: [(file: "scripts/none.luau")]),
        ])"#;
        let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
        let list = collect(&file);
        let says = |name: &str| -> Vec<String> {
            list.iter()
                .filter(|p| p.name == name)
                .map(|p| p.text.clone())
                .collect()
        };
        assert_eq!(says("плита").len(), 1, "{list:?}");
        assert!(says("плита")[0].starts_with("провод:"), "{list:?}");
        assert_eq!(
            says("a"),
            vec!["scripts/ok.luau: настройки «лишняя» в скрипте нет"]
        );
        assert!(says("b").iter().any(|t| t.contains("строка 2")), "{list:?}");
        assert_eq!(says("c"), vec!["нет файла scripts/none.luau"]);
        assert!(says("узлы").is_empty(), "{list:?}");
        assert_eq!(
            says("сломанные узлы"),
            vec!["scripts/broken.rlogic: узел 2 «Показать»: нет значения «предмет»"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
