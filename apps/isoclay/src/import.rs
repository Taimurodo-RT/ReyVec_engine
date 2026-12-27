//! Модели чужих форматов в IsoClay (С.9в–г): `.fbx`, `.obj` и паки Unity. Модель
//! переводится в `.glb` во временную папку, и на подставке стоит уже он — то, что увидит
//! игра. «Сохранить .glb» кладёт тот же файл в проект. Исходники не меняются.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use reyvec_files::import::note_path;
use reyvec_mesh_import::folder::safe_name;
use reyvec_mesh_import::pack::{EXT as PACK_EXT, Progress};
use reyvec_mesh_import::{Converted, EXTS, Pack, convert_file};

use crate::mesh::MeshView;

/// Временные папки старше этого остались от прерванного запуска.
const STALE: Duration = Duration::from_secs(24 * 3600);
const TEMP_PREFIX: &str = "isoclay-";

fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .is_some_and(|e| exts.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Файл, который открывается через перевод.
pub fn is_import(path: &Path) -> bool {
    has_ext(path, EXTS)
}

pub fn is_pack(path: &Path) -> bool {
    has_ext(path, &[PACK_EXT])
}

/// Своя временная папка; пропадает вместе с моделью.
#[derive(Debug)]
pub struct Temp(PathBuf);

impl Temp {
    /// Свободное имя папки (самой папки ещё нет).
    fn free() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        static SWEEP: OnceLock<()> = OnceLock::new();
        let base = std::env::temp_dir().join("reyvec-isoclay");
        SWEEP.get_or_init(|| sweep(&base));
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let born = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        base.join(format!("{TEMP_PREFIX}{}-{born}-{n}", std::process::id()))
    }

    pub fn new() -> std::io::Result<Self> {
        let dir = Self::free();
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Убрать папки упавших запусков: распакованный пак бывает в гигабайты.
fn sweep(base: &Path) {
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > STALE));
        if ours && old {
            std::fs::remove_dir_all(entry.path()).ok();
        }
    }
}

/// Откуда взялась переведённая модель.
#[derive(Debug)]
pub struct Origin {
    /// Имя для человека: `стул.fbx`.
    pub title: String,
    /// Что не перенеслось.
    pub notes: Vec<String>,
    /// Файл на диске, за которым следим (у модели из пака его нет).
    pub source: Option<PathBuf>,
    _temp: Temp,
}

impl Origin {
    /// Записать переведённую модель во временную папку; ответ — её файл.
    fn write(
        title: String,
        source: Option<PathBuf>,
        made: Converted,
    ) -> Result<(PathBuf, Self), String> {
        let fail = |e: std::io::Error| format!("временный файл модели: {e}");
        let temp = Temp::new().map_err(fail)?;
        let path = temp.0.join("model.glb");
        std::fs::write(&path, &made.glb).map_err(fail)?;
        let origin = Self {
            title,
            notes: made.notes,
            source,
            _temp: temp,
        };
        Ok((path, origin))
    }
}

/// Перевести файл и поставить на подставку.
pub fn open_file(path: &Path) -> Result<MeshView, String> {
    let title = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (glb, origin) = Origin::write(title, Some(path.to_path_buf()), convert_file(path)?)?;
    MeshView::open_import(&glb, origin)
}

fn open_packed(pack: &Pack, index: usize) -> Result<MeshView, String> {
    let made = pack.convert(index)?;
    let name = &pack.models[index].name;
    let title = name.rsplit('/').next().unwrap_or(name).to_string();
    let (glb, origin) = Origin::write(title, None, made)?;
    MeshView::open_import(&glb, origin)
}

/// Дело в отдельном потоке: окно тем временем живёт.
#[derive(Debug)]
pub struct Job<T> {
    rx: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // Окно могли закрыть: ответ уже никому не нужен.
            tx.send(work()).ok();
        });
        Self { rx }
    }

    /// Готово ли; ответ приходит один раз.
    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("не вышло прочитать модель (ошибка в логе)".into()))
            }
        }
    }
}

pub fn file_job(path: PathBuf) -> Job<MeshView> {
    Job::start(move || match is_import(&path) {
        true => open_file(&path),
        false => MeshView::open(&path),
    })
}

/// Слова поиска, маленькими буквами.
pub fn words(search: &str) -> Vec<String> {
    search.split_whitespace().map(str::to_lowercase).collect()
}

/// Есть ли в имени все слова поиска.
pub fn fits(name: &str, words: &[String]) -> bool {
    let name = name.to_lowercase();
    words.iter().all(|w| name.contains(w.as_str()))
}

/// Пак Unity в окне: распаковывается или уже показывает список.
#[derive(Debug)]
pub struct PackView {
    pub path: PathBuf,
    pub name: String,
    pub search: String,
    size: u64,
    progress: Arc<Progress>,
    job: Option<Job<Pack>>,
    pub pack: Option<Arc<Pack>>,
    /// Какая модель на подставке.
    pub shown: Option<usize>,
}

impl PackView {
    pub fn open(path: &Path) -> Self {
        let progress = Arc::new(Progress::default());
        let (from, seen) = (path.to_path_buf(), progress.clone());
        Self {
            path: path.to_path_buf(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            search: String::new(),
            size: std::fs::metadata(path).map_or(0, |m| m.len()),
            progress,
            job: Some(Job::start(move || Pack::open(&from, &Temp::free(), &seen))),
            pack: None,
            shown: None,
        }
    }

    /// Прочитанная доля файла, 0–1.
    pub fn done(&self) -> f32 {
        let read = self.progress.read.load(Ordering::Relaxed);
        (read as f64 / self.size.max(1) as f64).min(1.0) as f32
    }

    /// `true` — пак только что распаковался; ошибка — для человека.
    pub fn poll(&mut self) -> Result<bool, String> {
        if let Some(r) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            self.pack = Some(Arc::new(r?));
            return Ok(true);
        }
        Ok(false)
    }

    pub fn model_job(&self, index: usize) -> Option<Job<MeshView>> {
        let pack = self.pack.clone()?;
        pack.models.get(index)?;
        Some(Job::start(move || open_packed(&pack, index)))
    }

    /// Номера моделей, в пути которых есть все слова поиска.
    pub fn found(&self) -> Vec<usize> {
        let words = words(&self.search);
        let models = self.pack.iter().flat_map(|p| p.models.iter().enumerate());
        models
            .filter(|(_, m)| fits(&m.name, &words))
            .map(|(k, _)| k)
            .collect()
    }
}

impl Drop for PackView {
    fn drop(&mut self) {
        // Окно пака закрыли на полпути: поток бросит распаковку и уберёт за собой.
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

/// Паки, скачанные из магазина Unity: он складывает их в свою папку.
pub fn store_packs() -> Vec<(PathBuf, String)> {
    let Some(data) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    packs_in(&Path::new(&data).join("Unity").join("Asset Store-5.x"))
}

fn packs_in(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if is_pack(&path) {
                let name = path.strip_prefix(root).unwrap_or(&path).to_string_lossy();
                let name = format!("Unity: {}", name.replace('\\', "/"));
                out.push((path, name));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// Папка моделей проекта: среди `roots` бывает и `dist/unreal`, она не в счёт.
pub fn project(roots: &[PathBuf]) -> Option<&PathBuf> {
    roots
        .iter()
        .find(|r| r.file_name().is_some_and(|n| n == "models"))
}

/// Лежит ли `.glb` вне проекта: тогда его можно туда скопировать (`.gltf` не копируем: у
/// него рядом свои файлы).
pub fn is_outside(m: &MeshView, roots: &[PathBuf]) -> bool {
    m.file
        .as_ref()
        .is_some_and(|f| has_ext(f, &["glb"]) && project(roots).is_some_and(|r| !f.starts_with(r)))
}

/// Сохранить модель `.glb`: в папку `import` моделей проекта, а без неё — рядом с
/// исходником. Готовые файлы не затираются. Ответ — куда.
pub fn save(m: &mut MeshView, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let title = m.title();
    let near = m.source().and_then(Path::parent);
    let dir = match (project(roots), near) {
        (Some(root), _) => root.join("import"),
        (None, Some(dir)) => dir.to_path_buf(),
        (None, None) => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("«{}»: {e}", dir.display()))?;
    let stem = title.rsplit_once('.').map_or(&*title, |s| s.0);
    let stem = safe_name(stem);
    m.finish()?;
    let data = std::fs::read(&m.path).map_err(|e| e.to_string())?;
    for n in 1..1000 {
        let name = match n {
            1 => format!("{stem}.glb"),
            n => format!("{stem}-{n}.glb"),
        };
        let path = dir.join(name);
        let fail = |e: std::io::Error| format!("«{}» не записать: {e}", path.display());
        match std::fs::File::create_new(&path) {
            Ok(mut f) => {
                if let Err(e) = std::io::Write::write_all(&mut f, &data) {
                    drop(f);
                    // Обрывок файла (например, кончилось место) не оставляем.
                    std::fs::remove_file(&path).ok();
                    return Err(fail(e));
                }
                // Записка импорта (размер, ось вверх) — часть вида модели.
                if let Some(from) = &m.file {
                    let (from, to) = (note_path(from), note_path(&path));
                    if from.is_file() {
                        std::fs::copy(&from, &to).map_err(fail)?;
                    }
                }
                if m.origin.is_some() {
                    m.mark_written();
                }
                m.saved = Some(path.clone());
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(fail(e)),
        }
    }
    Err("нет свободного имени".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const OBJ: &str = "v 0 0 0\nv 2 0 0\nv 2 3 0\nv 0 3 0\nf 1 2 3 4\n";

    pub fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("import-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn obj_opens_saves_and_cleans_up() {
        let dir = dir("obj");
        let path = dir.join("Стол.OBJ");
        std::fs::write(&path, OBJ).unwrap();
        assert!(is_import(&path) && !is_pack(&path));
        let mut m = open_file(&path).unwrap();
        assert_eq!((m.triangle_count(), m.title()), (2, "Стол.OBJ".into()));
        let temp = m.path.clone();
        let roots = [dir.join("models")];
        let one = save(&mut m, &roots).unwrap();
        assert_eq!(one, roots[0].join("import").join("Стол.glb"));
        let two = save(&mut m, &roots).unwrap();
        assert!(two.ends_with("Стол-2.glb"), "готовый файл не затирается");
        assert_eq!(MeshView::open(&one).unwrap().triangle_count(), 2);
        assert!(!is_outside(&MeshView::open(&one).unwrap(), &roots));
        // Модель из Unreal: уже `.glb`, но не в проекте.
        let far = dir.join("unreal").join("Дом.glb");
        std::fs::create_dir_all(far.parent().unwrap()).unwrap();
        std::fs::copy(&one, &far).unwrap();
        let mut house = MeshView::open(&far).unwrap();
        let both = [dir.join("unreal"), roots[0].clone()];
        assert!(is_outside(&house, &both));
        let saved = save(&mut house, &both).unwrap();
        assert_eq!(saved, roots[0].join("import").join("Дом.glb"));
        // Без папки проекта — рядом с исходником.
        assert_eq!(save(&mut m, &[]).unwrap(), dir.join("Стол.glb"));
        drop(m);
        assert!(!temp.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn store_packs_are_found_by_name() {
        let dir = dir("store");
        let deep = dir.join("Synty").join("3D");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("Farm.unitypackage"), b"").unwrap();
        std::fs::write(deep.join("note.txt"), b"").unwrap();
        let list = packs_in(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].1, "Unity: Synty/3D/Farm.unitypackage");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Пак из двух моделей: `Assets/Стул.obj` и `Assets/Стол/Стол.obj`.
    pub fn packed(dir: &Path) -> PackView {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (k, name) in ["Assets/Стул.obj", "Assets/Стол/Стол.obj"]
            .iter()
            .enumerate()
        {
            for (kind, data) in [("asset", OBJ), ("pathname", name)] {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.set_mode(0o644);
                tar.append_data(&mut h, format!("{k:032x}/{kind}"), data.as_bytes())
                    .unwrap();
            }
        }
        let path = dir.join("мебель.unitypackage");
        std::fs::write(&path, tar.into_inner().unwrap().finish().unwrap()).unwrap();
        let mut v = PackView::open(&path);
        while v.pack.is_none() {
            v.poll().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        v
    }

    #[test]
    fn pack_is_searched_and_its_model_opens() {
        let dir = dir("good-pack");
        let mut v = packed(&dir);
        assert_eq!(v.done(), 1.0);
        assert_eq!(v.found().len(), 2);
        v.search = "стол obj".into();
        let found = v.found();
        assert_eq!(found.len(), 1);
        let job = v.model_job(found[0]).unwrap();
        let mut m = loop {
            if let Some(m) = job.poll() {
                break m.unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(m.title(), "Стол.obj");
        assert!(m.reload_if_saved().is_none());
        assert!(save(&mut m, &[dir.join("models")]).unwrap().is_file());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn broken_pack_reports_an_error() {
        let dir = dir("pack");
        let path = dir.join("x.unitypackage");
        std::fs::write(&path, b"oops").unwrap();
        let mut v = PackView::open(&path);
        let end = std::time::Instant::now() + Duration::from_secs(20);
        let error = loop {
            if let Err(e) = v.poll() {
                break e;
            }
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(error.contains("x.unitypackage"), "{error}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
