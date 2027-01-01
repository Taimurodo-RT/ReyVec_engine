//! Общее на всю программу (шаг Ар.7в, `ARCHITECTURE.md`, правило 11).
//!
//! Изменяемое `static` (замок, атомик, ленивое значение, `thread_local!`) живёт одно на всю
//! программу: две игры в одном окне, редактор с игрой или два теста делят его и мешают друг
//! другу. Поэтому в крейтах движка (`crates/`) такое можно заводить только одного из видов
//! [`Kind`] и только записью в [`ALLOWED`] с причиной. Всё прочее — полем объекта (игры,
//! хранилища, окна). Список только сокращается: запись, которой больше нет в коде, тест
//! просит удалить.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Зачем общее на программу.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // виды читает человек в списке, тест смотрит только на пути и имена
enum Kind {
    /// Запас готового, ключ — содержимое: один и тот же ответ для всех, кто спросит
    /// (буквы шрифта, палитры цветов, встроенные таблицы). С пределом или маленький.
    Memo,
    /// Номер для строки или новый ключ: одна строка — всегда один номер, номера не выходят
    /// из программы (не пишутся в файлы).
    Numbers,
    /// Настройка программы: ставится один раз при запуске (папка, часы) или переключателем
    /// опытов на панели, одинаковая для всего окна.
    Setting,
    /// Счётчик для панели и журнала или «предупредить один раз».
    Counter,
    /// Журнал консоли разработчика.
    Log,
    /// Ход загрузки сцены для плашки окна; при двух загрузках сразу — у последней.
    Progress,
}
use Kind::*;

/// Разрешённое общее: файл, имя, вид. Новое — только с разбором в треде архитектуры.
const ALLOWED: &[(&str, &str, Kind)] = &[
    ("crates/reyvec-vector/src/layer.rs", "NEXT", Numbers),
    (
        "crates/reyvec-sdf/src/brick_lists.rs",
        "BRICK_LISTS",
        Setting,
    ),
    ("crates/reyvec-sdf/src/brick_lists.rs", "FORCED", Setting),
    ("crates/reyvec-sdf/src/shape3d.rs", "PART_BOUNDS", Setting),
    ("crates/reyvec-sdf/src/shape3d.rs", "SPLIT_PARTS", Setting),
    (
        "crates/reyvec-sdf/src/solid_material.rs",
        "SOLID_MATERIALS",
        Setting,
    ),
    ("crates/reyvec-sdf/src/bake_cache.rs", "DIR", Setting),
    ("crates/reyvec-ui/src/scales.rs", "ALL", Memo),
    ("crates/reyvec-ui/src/image.rs", "PATHS", Numbers),
    ("crates/reyvec-ui/src/fonts.rs", "NAMES", Numbers),
    ("crates/reyvec-ui/src/fonts.rs", "READ", Memo),
    ("crates/reyvec-ui/src/colors.rs", "ALL", Memo),
    ("crates/reyvec-ui/src/colors.rs", "CACHE", Memo),
    ("crates/reyvec-frame/src/paint.rs", "NEXT_KEY", Numbers),
    ("crates/reyvec-text/src/atlas.rs", "STAMPS", Numbers),
    ("crates/reyvec-text/src/atlas.rs", "MADE", Memo),
    ("crates/reyvec-text/src/fx.rs", "SHADERS", Numbers),
    ("crates/reyvec-text/src/lib.rs", "BUILT_IN", Memo),
    ("crates/reyvec-text/src/markup.rs", "LINKS", Numbers),
    (
        "crates/reyvec-space/src/space_file.rs",
        "LOAD_DONE",
        Progress,
    ),
    (
        "crates/reyvec-space/src/space_file.rs",
        "LOAD_TOTAL",
        Progress,
    ),
    ("crates/reyvec-space/src/interiors.rs", "IN_ROOM", Setting),
    ("crates/reyvec-space/src/stage.rs", "LOADED", Numbers),
    ("crates/reyvec-icons/src/lib.rs", "T", Memo),
    ("crates/reyvec-app/src/controls.rs", "SETTINGS", Setting),
    ("crates/reyvec-app/src/console.rs", "LOG", Log),
    ("crates/reyvec-app/src/rui_demo.rs", "FONTS", Memo),
    ("crates/reyvec-app/src/clock.rs", "FIXED", Setting),
    ("crates/reyvec-app/src/clock.rs", "FRAMES", Counter),
    ("crates/reyvec-app/src/panel/fonts.rs", "FONTS", Memo),
    ("crates/reyvec-files/src/lib.rs", "ROOT", Setting),
    ("crates/reyvec-game/src/anim.rs", "HERO", Memo),
    ("crates/reyvec-scene/src/world/earth.rs", "TICKETS", Numbers),
    (
        "crates/reyvec-scene/src/world/mod.rs",
        "GENERATION",
        Numbers,
    ),
    ("crates/reyvec-gpu/src/pipeline.rs", "BUILT", Counter),
    ("crates/reyvec-gpu/src/pipeline.rs", "BUILD_MICROS", Counter),
    (
        "crates/reyvec-gpu/src/pipeline.rs",
        "SLOWEST_MICROS",
        Counter,
    ),
    ("crates/reyvec-gpu/src/slangc.rs", "COUNTER", Numbers),
    (
        "crates/reyvec-gpu/src/context.rs",
        "VALIDATION_ERRORS",
        Counter,
    ),
    ("crates/reyvec-gpu/src/space.rs", "WARNED_OBJECTS", Counter),
    ("crates/reyvec-gpu/src/space.rs", "WARNED_WORDS", Counter),
    (
        "crates/reyvec-gpu/src/space.rs",
        "WARNED_MATERIALS",
        Counter,
    ),
    ("crates/reyvec-gpu/src/space.rs", "WARNED_TERRAIN", Counter),
    ("crates/reyvec-gpu/src/game_ui_fx.rs", "COUNTER", Numbers),
];

/// Типы, из-за которых `static` изменяемое.
const SHARED: &[&str] = &[
    "Mutex", "RwLock", "LazyLock", "OnceLock", "OnceCell", "Atomic", "Cell<", "RefCell",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Файлы кода движка без тестов: папки `tests`, файлы `tests.rs`, `*_tests.rs`, `tests_*.rs`.
fn source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            let skip = ["target", "tests", "benches", "examples"].contains(&name.as_str())
                || name.ends_with("_tests");
            if !skip {
                source_files(&path, out);
            }
        } else if name.ends_with(".rs")
            && name != "tests.rs"
            && !name.ends_with("_tests.rs")
            && !name.starts_with("tests_")
        {
            out.push(path);
        }
    }
}

/// Имена изменяемых `static` в файле до первого `#[cfg(test)]` в начале строки (там
/// обычно начинаются тесты модуля).
fn shared_statics(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if line.starts_with("#[cfg(test)]") {
            break;
        }
        let t = line.trim_start();
        let t = t
            .strip_prefix("pub(crate) ")
            .or_else(|| t.strip_prefix("pub "))
            .unwrap_or(t);
        let Some(rest) = t.strip_prefix("static ") else {
            continue;
        };
        let Some((name, ty)) = rest.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let constant = name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if constant && SHARED.iter().any(|s| ty.contains(s)) {
            out.insert(name.to_owned());
        }
    }
    out
}

fn relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn shared_state_is_only_what_the_list_allows() {
    let root = root();
    let mut files = Vec::new();
    source_files(&root.join("crates"), &mut files);
    assert!(files.len() > 100, "не нашёл исходники движка");
    let mut found = BTreeSet::new();
    for path in &files {
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let file = relative(path, &root);
        for name in shared_statics(&text) {
            found.insert((file.clone(), name));
        }
    }
    let allowed: BTreeSet<(String, String)> = ALLOWED
        .iter()
        .map(|(f, n, _)| ((*f).to_owned(), (*n).to_owned()))
        .collect();
    let mut problems = Vec::new();
    for (file, name) in found.difference(&allowed) {
        problems.push(format!(
            "{file}: `static {name}` — общее на всю программу. Держите его полем объекта \
             (игры, хранилища, окна); если это правда один из видов `Kind`, согласуйте в треде \
             архитектуры и впишите в ALLOWED (ARCHITECTURE.md, правило 11)"
        ));
    }
    for (file, name) in allowed.difference(&found) {
        problems.push(format!(
            "{file}: `static {name}` больше нет — удалите его строку из ALLOWED"
        ));
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
fn the_scan_sees_statics_and_skips_tests() {
    let text = "static A: Mutex<u8> = Mutex::new(0);\n    pub(crate) static B: AtomicU32 = AtomicU32::new(0);\nstatic C: &str = \"x\";\nstatic D: std::cell::Cell<bool> = todo!();\n#[cfg(test)]\nstatic E: Mutex<u8> = Mutex::new(0);\n";
    let names: Vec<String> = shared_statics(text).into_iter().collect();
    assert_eq!(names, ["A", "B", "D"]);
}
