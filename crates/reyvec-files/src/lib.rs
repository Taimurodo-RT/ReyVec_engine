//! Где лежит файл, названный в сцене, уровне или экране (шаг Дв.1а).
//!
//! Файлы игры называют друг друга путём: сцена — картинку и скрипт, уровень — свои части,
//! экран интерфейса — стили и картинки. Раньше каждый читатель сам склеивал «папка файла +
//! путь из файла». Теперь это одна функция [`path_of`], и новое правило поиска (например,
//! полка движка) добавляется в одном месте, а не в десяти.
//!
//! Здесь только пути: файлы никто не открывает, поэтому крейт ни от чего не зависит и
//! доступен любой службе.

use std::path::{Path, PathBuf};

/// Путь на диске к файлу `file`, названному внутри файла из папки `dir`.
///
/// - полный путь (`C:\…`, `/…`) остаётся как есть;
/// - иначе путь считается от папки `dir`;
/// - папка неизвестна (текст сцены дан без файла) — путь остаётся как написан, то есть
///   от текущей папки программы.
pub fn path_of(dir: Option<&Path>, file: &str) -> PathBuf {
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
}
