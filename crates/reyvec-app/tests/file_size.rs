//! Предел размера файла (шаг Ар.1, `ARCHITECTURE.md`).
//!
//! Файл исходников больше [`LIMIT`] строк трудно читать, и его правят сразу несколько
//! тредов. Новые такие файлы заводить нельзя. Те, что уже есть, записаны в [`TOO_BIG`] с
//! потолком: расти выше потолка файл не может, его надо разделить, когда его трогают.
//! Список может только сокращаться: когда файл стал не больше [`LIMIT`], его строку надо
//! удалить (тест напомнит). Поднимать потолок нельзя — это и есть смысл проверки.

use std::path::{Path, PathBuf};

/// Сколько строк может быть в файле `.rs` без записи в список.
const LIMIT: usize = 3000;

/// Файлы больше [`LIMIT`] строк на 2026-12-31 и их потолок (размер, округлённый вверх
/// до 500). Путь — от корня репозитория, через `/`.
const TOO_BIG: &[(&str, usize)] = &[
    ("crates/reyvec-ui/src/lib.rs", 12000),
    ("apps/editor/src/editor/ui.rs", 7500),
    ("crates/reyvec-space/src/space_file.rs", 7500),
    ("crates/reyvec-app/src/rui_demo.rs", 6500),
    ("crates/reyvec-gpu/src/headless.rs", 6000),
    ("crates/reyvec-scene/src/tests.rs", 6000),
    ("crates/reyvec-ui/src/model.rs", 5500),
    ("crates/reyvec-app/src/app.rs", 5000),
    ("apps/editor/src/editor/logic_nodes.rs", 4500),
    ("crates/reyvec-scene/src/lib.rs", 4500),
    ("crates/reyvec-gpu/src/vector.rs", 4500),
    ("apps/editor/src/editor/story_ui.rs", 4500),
    ("crates/reyvec-gpu/src/level3d.rs", 4000),
    ("apps/editor/src/editor/ui/world/shape.rs", 4000),
    ("apps/editor/src/editor/ui_screens/style_card.rs", 4000),
    ("crates/reyvec-sdf/src/shape3d.rs", 4000),
    ("apps/editor/src/editor/mod.rs", 4000),
    ("crates/reyvec-gpu/src/demo/mod.rs", 4000),
    ("apps/editor/src/editor/dialog_graph.rs", 3500),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Все файлы `.rs` в папке, кроме папок сборки.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn lines(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .count()
}

fn relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn files_stay_under_the_limit() {
    let root = root();
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("apps"), &mut files);
    assert!(files.len() > 100, "не нашёл исходники движка");

    let mut problems = Vec::new();
    for path in &files {
        let n = lines(path);
        if n <= LIMIT {
            continue;
        }
        let name = relative(path, &root);
        match TOO_BIG.iter().find(|(p, _)| *p == name) {
            None => problems.push(format!(
                "{name}: {n} строк, больше {LIMIT}. Разделите файл на части по смыслу \
                 (новые файлы больше {LIMIT} строк заводить нельзя, ARCHITECTURE.md)"
            )),
            Some((_, ceiling)) if n > *ceiling => problems.push(format!(
                "{name}: {n} строк, потолок {ceiling}. Файл надо разделить, прежде чем \
                 добавлять в него ещё (потолок не поднимается, ARCHITECTURE.md)"
            )),
            Some(_) => {}
        }
    }
    for (name, _) in TOO_BIG {
        let path = root.join(name);
        if !path.exists() {
            problems.push(format!(
                "{name}: файла больше нет — удалите его строку из TOO_BIG"
            ));
        } else if lines(&path) <= LIMIT {
            problems.push(format!(
                "{name}: уже не больше {LIMIT} строк — удалите его строку из TOO_BIG"
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
