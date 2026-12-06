//! «Движок» (Дв.3): базовые файлы движка отдельным корнем над «Проектом», только для
//! чтения. Их смотрят, ищут, фильтруют, открывают на просмотр и копируют в проект
//! (Ctrl+C и Ctrl+V или перетаскивание на папку проекта — это копия, не перенос).
//! Переименовать, удалить, создать или вставить внутрь нельзя.
//!
//! Где полка: `REYVEC_ENGINE_CONTENT`, иначе папка `engine-content` рядом с программой,
//! иначе в корне репозитория (запуск из исходников и тесты) — так же ищет её движок.

use super::*;

/// Имя папки полки рядом с программой и в репозитории.
pub(crate) const SHELF_DIR: &str = "engine-content";

/// Папка базовых файлов движка, если она есть.
pub(crate) fn shelf_root() -> Option<PathBuf> {
    let from_env = std::env::var_os("REYVEC_ENGINE_CONTENT").map(PathBuf::from);
    let by_exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(SHELF_DIR)));
    let in_repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(SHELF_DIR);
    [from_env, by_exe, Some(in_repo)]
        .into_iter()
        .flatten()
        .find(|p| p.is_dir())
        .map(|p| pf::normalize(&p))
}

impl Explorer {
    /// `p` — сама полка «Движок» или лежит в ней.
    pub(super) fn in_shelf(&self, p: &Path) -> bool {
        self.shelf
            .as_deref()
            .is_some_and(|s| p == s || pf::inside(p, s))
    }

    /// Сама полка «Движок».
    pub(super) fn is_shelf(&self, p: &Path) -> bool {
        self.shelf.as_deref() == Some(p)
    }
}

/// Что сказать, когда в «Движке» пытаются что-то поменять.
pub(super) const READ_ONLY: &str =
    "«Движок» только для чтения: скопируйте файл в проект (Ctrl+C, Ctrl+V или перетащите на папку)";
