//! Где лежит файл, названный в сцене, уровне или экране (шаг Дв.1а).
//!
//! Файлы игры называют друг друга путём: сцена — картинку и скрипт, уровень — свои части,
//! экран интерфейса — стили и картинки. Раньше каждый читатель сам склеивал «папка файла +
//! путь из файла». Теперь это одна функция [`path_of`], и новое правило поиска (например,
//! полка движка) добавляется в одном месте, а не в десяти.
//!
//! Полка движка (шаг Дв.1б): путь с приставкой [`ENGINE_PREFIX`] (`engine:/fonts/Inter.ttf`)
//! считается не от папки игры, а от папки с содержимым самого движка, см. [`engine_root`].
//! Так игра берёт шрифты, пустые сцены и заготовки экранов, не копируя их к себе.
//!
//! Настройки импорта файла (записка `.rset` рядом с ним) — модуль [`import`]. Проект игры
//! (`project.ron`: имя и первая сцена) — модуль [`project`].
//!
//! От других крейтов движка этот не зависит и доступен любой службе.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod import;
pub mod project;

use std::path::{Path, PathBuf};

/// Приставка пути к содержимому движка: `engine:/папка/файл`.
pub const ENGINE_PREFIX: &str = "engine:/";

/// Имя папки с содержимым движка: рядом с программой и в корне репозитория.
pub const ENGINE_FOLDER: &str = "engine-content";

/// Переменная окружения, которая называет папку с содержимым движка вместо обычной.
pub const ENGINE_ENV: &str = "REYVEC_ENGINE_CONTENT";

/// Путь назван от полки движка (начинается с [`ENGINE_PREFIX`])?
pub fn is_engine(file: &str) -> bool {
    file.starts_with(ENGINE_PREFIX)
}

/// Папка с содержимым движка. Ищется по порядку: переменная [`ENGINE_ENV`], папка
/// [`ENGINE_FOLDER`] рядом с программой (так лежит у игрока и в `dist`), та же папка в
/// корне репозитория (запуск из исходников). Считается один раз за запуск.
pub fn engine_root() -> &'static Path {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let exe = std::env::current_exe().ok();
        root_from(
            std::env::var_os(ENGINE_ENV).map(PathBuf::from),
            exe.as_deref().and_then(Path::parent),
        )
    })
}

fn root_from(env: Option<PathBuf>, exe_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = env.filter(|d| !d.as_os_str().is_empty()) {
        return dir;
    }
    if let Some(dir) = exe_dir
        .map(|d| d.join(ENGINE_FOLDER))
        .filter(|d| d.is_dir())
    {
        return dir;
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(ENGINE_FOLDER)
}

/// Путь на диске к файлу `file`, названному внутри файла из папки `dir`.
///
/// - `engine:/…` считается от полки движка ([`engine_root`]), папка `dir` не важна;
/// - полный путь (`C:\…`, `/…`) остаётся как есть;
/// - иначе путь считается от папки `dir`;
/// - папка неизвестна (текст сцены дан без файла) — путь остаётся как написан, то есть
///   от текущей папки программы.
pub fn path_of(dir: Option<&Path>, file: &str) -> PathBuf {
    path_with(engine_root, dir, file)
}

fn path_with<'a>(root: impl FnOnce() -> &'a Path, dir: Option<&Path>, file: &str) -> PathBuf {
    if let Some(rest) = file.strip_prefix(ENGINE_PREFIX) {
        return root().join(rest.trim_start_matches(['/', '\\']));
    }
    let rel = Path::new(file);
    match dir {
        _ if rel.is_absolute() => rel.to_path_buf(),
        Some(dir) => dir.join(rel),
        None => rel.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_from_a_file_is_counted_from_its_folder() {
        let dir = Path::new("scenes").join("3d");
        assert_eq!(
            path_of(Some(&dir), "models/a.glb"),
            dir.join("models").join("a.glb")
        );
    }

    #[test]
    fn a_full_path_stays_as_written() {
        let full = std::env::temp_dir().join("a.png");
        let text = full.to_str().unwrap();
        assert_eq!(path_of(Some(Path::new("scenes")), text), full);
        assert_eq!(path_of(None, text), full);
    }

    #[test]
    fn without_a_folder_the_path_stays_as_written() {
        assert_eq!(path_of(None, "a/b.ron"), Path::new("a/b.ron"));
    }

    #[test]
    fn an_engine_path_is_counted_from_the_engine_shelf() {
        let shelf = Path::new("shelf");
        let got = path_with(
            || shelf,
            Some(Path::new("game/scenes")),
            "engine:/fonts/Inter.ttf",
        );
        assert_eq!(got, shelf.join("fonts").join("Inter.ttf"));
        // Лишняя черта после приставки не уводит путь в корень диска.
        let got = path_with(|| shelf, None, "engine://fonts/Inter.ttf");
        assert_eq!(got, shelf.join("fonts").join("Inter.ttf"));
        assert!(is_engine("engine:/a") && !is_engine("a/engine:/b"));
    }

    #[test]
    fn the_engine_shelf_is_found_by_env_then_beside_the_program_then_in_the_repository() {
        let named = PathBuf::from("named");
        assert_eq!(root_from(Some(named.clone()), None), named);

        let exe_dir = std::env::temp_dir().join(format!("reyvec-files-{}", std::process::id()));
        std::fs::create_dir_all(exe_dir.join(ENGINE_FOLDER)).unwrap();
        assert_eq!(root_from(None, Some(&exe_dir)), exe_dir.join(ENGINE_FOLDER));
        assert_eq!(
            root_from(Some(PathBuf::new()), Some(&exe_dir)),
            exe_dir.join(ENGINE_FOLDER)
        );
        std::fs::remove_dir_all(&exe_dir).unwrap();

        // Папки рядом с программой нет: берётся папка репозитория.
        let repo = root_from(None, Some(&exe_dir));
        assert!(repo.ends_with(ENGINE_FOLDER) && repo != exe_dir.join(ENGINE_FOLDER));
    }

    /// Полка в репозитории на месте и в ней лежит обещанное (`engine-content/README.md`).
    #[test]
    fn the_repository_shelf_holds_what_its_readme_names() {
        let shelf = root_from(None, None);
        for file in [
            "engine:/fonts/Inter-Regular.otf",
            "engine:/fonts/JetBrainsMono-Regular.ttf",
            "engine:/fonts/NotoSansJP-ui.ttf",
            "engine:/scenes/empty.rscene",
            "engine:/ui/screen.rui",
        ] {
            let path = path_with(|| &shelf, None, file);
            assert!(path.is_file(), "нет файла {}", path.display());
        }
    }
}
