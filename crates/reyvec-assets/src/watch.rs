//! Слежка за папками (Ар.4б): правка, появление или удаление файла на диске сразу
//! отмечает устаревшими его запись и записи всех, кто от него зависит
//! ([`Assets::invalidate`]), и кладёт путь в список правок ([`Assets::take_disk_changes`]).
//! По этому списку хозяин решает, что перечитать (сцену, у которой поменялась связь).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use crate::Assets;

/// Живая слежка за папкой: пока значение живо, правки приходят в хранилище.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    dir: PathBuf,
}

impl Watch {
    /// Папка, за которой следим.
    pub fn dir(&self) -> &Path {
        &self.dir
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
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                if !(event.kind.is_modify() || event.kind.is_create() || event.kind.is_remove()) {
                    return;
                }
                let Some(assets) = me.upgrade() else { return };
                for path in &event.paths {
                    assets.invalidate(path);
                    assets.note_disk_change(path);
                }
            })
            .map_err(|e| format!("слежка за {}: {e}", dir.display()))?;
        watcher
            .watch(&dir, notify::RecursiveMode::Recursive)
            .map_err(|e| format!("слежка за {}: {e}", dir.display()))?;
        Ok(Watch {
            _watcher: watcher,
            dir,
        })
    }

    fn note_disk_change(&self, path: &Path) {
        let mut inner = self.lock();
        if !inner.disk.iter().any(|p| p == path) {
            inner.disk.push(path.to_owned());
        }
    }

    /// Файлы, которые поменялись на диске с прошлого вызова (без повторов).
    pub fn take_disk_changes(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.lock().disk)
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
