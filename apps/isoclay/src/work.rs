//! Рабочая папка пака в окне (С.9з): модели пака лежат готовыми `.glb` в `packs/<имя>`,
//! щелчок ставит модель на подставку, «Сохранить» пишет её на место.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use reyvec_mesh_import::Pack;
use reyvec_mesh_import::folder::{FILE, Folder, Item, Unfolding, safe_name, unfold};

use crate::import::{Job, fits, words};

/// Где лежат рабочие папки: рядом с проектом. В репозиторий они не попадают — модели
/// паков куплены, раздавать их нельзя.
pub fn root() -> PathBuf {
    std::env::current_dir().unwrap_or_default().join("packs")
}

pub fn is_work(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == FILE)
}

/// Рабочая папка для пака `file`.
pub fn place_of(root: &Path, file: &Path) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    root.join(safe_name(&stem))
}

/// Все рабочие папки: файл описания и имя для списка «Открыть».
pub fn list(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out: Vec<_> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.path().join(FILE), e.file_name()))
        // С точки начинается недописанная папка.
        .filter(|(p, n)| p.is_file() && !n.to_string_lossy().starts_with('.'))
        .map(|(p, n)| (p, format!("Рабочая папка: {}", n.to_string_lossy())))
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

pub struct WorkView {
    pub name: String,
    pub search: String,
    /// Показать только изменённые модели.
    pub changed_only: bool,
    pub folder: Option<Folder>,
    seen: Arc<Unfolding>,
    job: Option<Job<Folder>>,
}

impl WorkView {
    fn new(name: String) -> Self {
        Self {
            name,
            search: String::new(),
            changed_only: false,
            folder: None,
            seen: Arc::default(),
            job: None,
        }
    }

    /// Открыть папку по её файлу описания.
    pub fn open(file: &Path) -> Result<Self, String> {
        let folder = Folder::open(file.parent().unwrap_or(Path::new(".")))?;
        let mut v = Self::new(folder.name.clone());
        v.folder = Some(folder);
        Ok(v)
    }

    /// Перевести распакованный пак `pack` из файла `source` в папку `to`.
    pub fn start(pack: Arc<Pack>, source: PathBuf, to: PathBuf) -> Self {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let mut v = Self::new(name.into_owned());
        let seen = v.seen.clone();
        v.job = Some(Job::start(move || {
            unfold(&pack, &source, &to, &seen)?;
            Folder::open(&to)
        }));
        v
    }

    /// Сколько моделей переведено и сколько всего.
    pub fn done(&self) -> (usize, usize) {
        let get = |n: &std::sync::atomic::AtomicUsize| n.load(Ordering::Relaxed);
        (get(&self.seen.done), get(&self.seen.total))
    }

    pub fn poll(&mut self) -> Result<(), String> {
        if let Some(r) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            self.folder = Some(r?);
        }
        Ok(())
    }

    /// Прочитать папку заново: модель записали.
    pub fn refresh(&mut self) {
        if let Some(f) = &mut self.folder {
            match Folder::open(&f.dir) {
                Ok(new) => *f = new,
                Err(e) => tracing::warn!("{e}"),
            }
        }
    }

    pub fn found(&self) -> Vec<&Item> {
        let words = words(&self.search);
        let all = self.folder.iter().flat_map(|f| &f.models);
        all.filter(|m| (m.changed || !self.changed_only) && fits(&m.name, &words))
            .collect()
    }
}

impl Drop for WorkView {
    fn drop(&mut self) {
        // Окно закрыли на полпути: перевод бросается, папки не будет.
        self.seen.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::import::tests::{dir, packed};
    use crate::mesh::MeshView;

    /// Пак → папка → правка → на месте новая модель, исходная рядом → вернули исходную.
    #[test]
    fn pack_is_edited_in_its_folder() {
        let dir = dir("work");
        let pack = packed(&dir);
        let root = dir.join("packs");
        assert!(list(&root).is_empty());
        let to = place_of(&root, &pack.path);
        assert_eq!(to, root.join("мебель"));
        let mut v = WorkView::start(pack.pack.clone().unwrap(), pack.path.clone(), to);
        while v.folder.is_none() {
            v.poll().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(v.done(), (2, 2));
        let all = list(&root);
        assert_eq!(all[0].1, "Рабочая папка: мебель");
        assert!(is_work(&all[0].0));
        let mut v = WorkView::open(&all[0].0).unwrap();
        v.search = "стол".into();
        assert_eq!(v.found().len(), 1);
        let file = v.found()[0].path.clone();
        let old = std::fs::read(&file).unwrap();

        let mut m = MeshView::open(&file).unwrap();
        assert!(!m.dirty() && !m.has_backup());
        m.tools.as_mut().unwrap().edit.scale = 2.0;
        assert!(m.dirty());
        m.write().unwrap();
        assert!(!m.dirty() && m.has_backup());
        assert!((m.size.y - 6.0).abs() < 1e-4);
        let again = MeshView::open(&file).unwrap();
        assert!((again.size.y - 6.0).abs() < 1e-4);
        v.changed_only = true;
        assert!(v.found().is_empty());
        v.refresh();
        assert_eq!(v.found().len(), 1);

        m.revert().unwrap();
        assert!(m.dirty(), "файл ещё не записан");
        assert!((m.size.y - 3.0).abs() < 1e-4);
        assert_ne!(std::fs::read(&file).unwrap(), old);
        m.write().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), old);
        assert!(!m.has_backup() && !m.dirty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
