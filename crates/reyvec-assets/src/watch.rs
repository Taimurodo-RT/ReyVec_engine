//! Слежка за папками (Ар.4б): правка, появление или удаление файла на диске сразу
//! отмечает устаревшими его запись и записи всех, кто от него зависит
//! ([`Assets::invalidate`]), и кладёт правку в список своей слежки
//! ([`Watch::take_changes`]). По этому списку хозяин решает, что перечитать (сцену, у
//! которой поменялась связь). У каждой слежки свой список: две слежки одного хранилища
//! не забирают правки друг у друга.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use crate::Assets;

/// Правка файла на диске.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskChange {
    pub path: PathBuf,
    /// Файл удалили (а не записали или создали).
    pub removed: bool,
}

/// Живая слежка за папкой: пока значение живо, правки приходят в хранилище и в её
/// список.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    dir: PathBuf,
    changes: Arc<Mutex<Vec<DiskChange>>>,
}

impl Watch {
    /// Папка, за которой следим.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Правки с прошлого вызова, по порядку, без повторов одного и того же.
    pub fn take_changes(&self) -> Vec<DiskChange> {
        std::mem::take(&mut *self.changes.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Watch({})", self.dir.display())
    }
}

impl Assets {
    /// Следить за папкой `dir` и всеми вложенными. Слежка держит хранилище слабой
    /// ссылкой: отпущенное хранилище правки больше не получает.
    pub fn watch(self: &Arc<Self>, dir: &Path) -> Result<Watch, String> {
        use notify::Watcher as _;
        let me: Weak<Assets> = Arc::downgrade(self);
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let changes: Arc<Mutex<Vec<DiskChange>>> = Arc::default();
        let list = Arc::clone(&changes);
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                let removed = event.kind.is_remove();
                if !(event.kind.is_modify() || event.kind.is_create() || removed) {
                    return;
                }
                if let Some(assets) = me.upgrade() {
                    for path in &event.paths {
                        assets.invalidate(path);
                    }
                }
                let mut list = list.lock().unwrap_or_else(|e| e.into_inner());
                for path in event.paths {
                    let change = DiskChange { path, removed };
                    if !list.contains(&change) {
                        list.push(change);
                    }
                }
            })
            .map_err(|e| format!("слежка за {}: {e}", dir.display()))?;
        watcher
            .watch(&dir, notify::RecursiveMode::Recursive)
            .map_err(|e| format!("слежка за {}: {e}", dir.display()))?;
        Ok(Watch {
            _watcher: watcher,
            dir,
            changes,
        })
    }

    /// Зависит ли готовый результат читателя `L` для файла `path` от какого-нибудь из
    /// файлов `changed` (сам файл тоже считается): пора ли его перечитать.
    pub fn touched_by<L: crate::Loader>(&self, path: &Path, changed: &[PathBuf]) -> bool {
        let files = self.files_of::<L>(path);
        let ids: Vec<crate::AssetId> = changed.iter().map(|p| crate::AssetId::of_path(p)).collect();
        files
            .iter()
            .any(|f| ids.contains(&crate::AssetId::of_path(f)))
    }
}
