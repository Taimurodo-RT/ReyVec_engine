//! Хранилище файлов игры (Ар.4, `docs/roadmap/arhitektura.md`).
//!
//! Один вход: «дай файл X, прочитанный читателем L». Хранилище знает номер файла
//! ([`AssetId`]), от каких файлов он зависит (читатель называет их через
//! [`LoadCx::dep`]), и держит готовый результат, пока ни сам файл, ни его связи не
//! поменялись на диске. Поменялись — следующая просьба перечитает только их.
//!
//! - Синхронно: [`Assets::load_now`] — для загрузчиков, которые и так работают в
//!   своём потоке (сцена, уровень).
//! - В фоне: [`Assets::request`] ставит задачу в очередь с приоритетом, пул потоков
//!   хранилища её делает, [`Assets::get`] отдаёт готовое, [`Assets::poll`] — что
//!   изменилось с прошлого раза.
//!
//! Хранилище не знает видов файлов: читатель ([`Loader`]) живёт рядом со своим
//! форматом (`.rshape` — в `reyvec-sdf`). Глобального хранилища нет: его держит хозяин
//! (`GameHost`) и передаёт ссылкой.

use std::any::{Any, TypeId};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fmt;
use std::hash::Hasher;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::SystemTime;

mod hash;

pub use hash::{StableHasher, stable_hash};

/// Постоянный номер файла: стабильный хэш его пути (одинаковый между запусками).
/// Разделители `\` и `/` считаются одинаковыми, `./` в начале не важен.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetId(u64);

impl AssetId {
    /// Номер файла по пути.
    pub fn of_path(path: &Path) -> Self {
        Self(stable_hash(normal_path(path).as_bytes()))
    }

    /// Сам номер (для ключей и кэша на диске).
    pub fn raw(self) -> u64 {
        self.0
    }
}

fn normal_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut text = text.as_str();
    while let Some(rest) = text.strip_prefix("./") {
        text = rest;
    }
    text.to_owned()
}

/// Ошибка чтения файла: какой файл, где в нём (если читатель знает) и что не так —
/// словами для автора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub file: PathBuf,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub message: String,
}

impl LoadError {
    /// Ошибка без места в файле.
    pub fn new(file: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            line: None,
            column: None,
            message: message.into(),
        }
    }

    /// Та же ошибка со строкой и столбцом (с 1).
    pub fn at(mut self, line: u32, column: u32) -> Self {
        self.line = Some(line);
        self.column = Some(column);
        self
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
            if let Some(column) = self.column {
                write!(f, ":{column}")?;
            }
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for LoadError {}

/// Читатель одного вида файлов. Тип читателя и есть его имя в хранилище: один и тот
/// же файл, прочитанный двумя разными читателями, — две разные записи.
pub trait Loader: Default + Send + Sync + 'static {
    /// Что получается из файла.
    type Out: Send + Sync + 'static;

    /// Разобрать содержимое файла `cx.path()`. Другие файлы, от которых зависит
    /// результат, берутся только через [`LoadCx::dep`] или [`LoadCx::read`]: так
    /// хранилище знает связи и перечитает этот файл, когда поменяется любой из них.
    fn load(&self, bytes: &[u8], cx: &mut LoadCx<'_>) -> Result<Self::Out, LoadError>;
}

/// Что видит читатель во время чтения: путь файла и вход к его связям.
pub struct LoadCx<'a> {
    assets: &'a Assets,
    path: &'a Path,
    chain: &'a [AssetId],
    deps: Stamps,
}

impl LoadCx<'_> {
    /// Путь файла, который читается.
    pub fn path(&self) -> &Path {
        self.path
    }

    /// Папка файла, который читается (для путей внутри него).
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new(""))
    }

    /// Другой файл, прочитанный своим читателем; запоминается как связь.
    pub fn dep<L: Loader>(&mut self, path: &Path) -> Result<Arc<L::Out>, LoadError> {
        let (out, stamps) = self.assets.load_chain::<L>(path, self.chain)?;
        self.deps.extend(stamps);
        Ok(out)
    }

    /// Сырые байты другого файла без своего читателя (картинка, текст рецепта);
    /// запоминается как связь.
    pub fn read(&mut self, path: &Path) -> Result<Vec<u8>, LoadError> {
        let stamp = Stamp::of(path);
        let bytes = std::fs::read(path).map_err(|e| LoadError::new(path, e.to_string()))?;
        self.deps.push((path.to_owned(), stamp));
        Ok(bytes)
    }
}

/// Отметка файла на диске: время правки и размер. Нет файла — `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp(Option<(SystemTime, u64)>);

impl Stamp {
    fn of(path: &Path) -> Self {
        Self(
            std::fs::metadata(path)
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len()))),
        )
    }
}

type Value = Arc<dyn Any + Send + Sync>;

/// Отметки файла и его связей в момент чтения.
type Stamps = Vec<(PathBuf, Stamp)>;

/// Фоновое чтение одним читателем: готовое значение и отметки.
type Run = fn(&Assets, &Path) -> Result<(Value, Stamps), LoadError>;

/// Запись хранилища: файл, прочитанный одним читателем.
struct Entry {
    result: Result<Value, LoadError>,
    /// Растёт при каждом новом чтении (общий счётчик хранилища).
    version: u64,
    /// Отметки самого файла и всех его связей в момент чтения.
    stamps: Stamps,
    /// Отмечена устаревшей ([`Assets::invalidate`]): перечитать при следующей просьбе.
    stale: bool,
}

impl Entry {
    fn fresh(&self) -> bool {
        !self.stale && self.stamps.iter().all(|(p, s)| Stamp::of(p) == *s)
    }
}

type Key = (AssetId, TypeId);

/// Приоритет фоновой задачи: больше — раньше (ближние к камере куски первыми).
pub type Priority = i32;

struct Task {
    priority: Priority,
    /// Порядок постановки: при равном приоритете раньше поставленная — раньше.
    seq: u64,
    key: Key,
    path: PathBuf,
    run: Run,
}

impl PartialEq for Task {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}
impl Eq for Task {}
impl PartialOrd for Task {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Task {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.priority
            .cmp(&other.priority)
            .then(other.seq.cmp(&self.seq))
    }
}

#[derive(Default)]
struct Inner {
    entries: HashMap<Key, Entry>,
    queue: BinaryHeap<Task>,
    /// Что стоит в очереди или делается сейчас (второй раз не ставится).
    pending: HashSet<Key>,
    /// Что прочиталось в фоне с прошлого [`Assets::poll`].
    changed: Vec<AssetId>,
    next_version: u64,
    next_seq: u64,
    workers: usize,
    stop: bool,
}

/// Хранилище файлов игры. Делится между потоками через `Arc<Assets>`.
pub struct Assets {
    inner: Mutex<Inner>,
    wake: Condvar,
    /// Сколько потоков пула запускать (0 — фоновой загрузки нет, всё синхронно).
    max_workers: usize,
    me: Weak<Assets>,
}

/// Ручка файла для фоновой загрузки: номер, путь и читатель.
pub struct Handle<L: Loader> {
    id: AssetId,
    path: Arc<Path>,
    _loader: PhantomData<fn() -> L>,
}

impl<L: Loader> Clone for Handle<L> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            path: self.path.clone(),
            _loader: PhantomData,
        }
    }
}

impl<L: Loader> fmt::Debug for Handle<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Handle({})", self.path.display())
    }
}

impl<L: Loader> Handle<L> {
    pub fn id(&self) -> AssetId {
        self.id
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Assets {
    /// Хранилище с пулом фоновой загрузки по числу ядер (не больше 8).
    pub fn new() -> Arc<Self> {
        let n = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8));
        Self::with_workers(n)
    }

    /// Хранилище с `workers` потоками пула (0 — без фона: [`Self::request`] читает
    /// сразу, удобно в тестах и прогонах без окна).
    pub fn with_workers(workers: usize) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            inner: Mutex::new(Inner::default()),
            wake: Condvar::new(),
            max_workers: workers,
            me: me.clone(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Паника читателя не держит замок (читают без него), так что «отравленный»
        // замок — только паника внутри самого хранилища; данные в нём целы.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Прочитать файл сейчас (или отдать готовый, если ни он, ни его связи не
    /// поменялись на диске).
    pub fn load_now<L: Loader>(&self, path: &Path) -> Result<Arc<L::Out>, LoadError> {
        self.load_chain::<L>(path, &[]).map(|(out, _)| out)
    }

    fn load_chain<L: Loader>(
        &self,
        path: &Path,
        chain: &[AssetId],
    ) -> Result<(Arc<L::Out>, Stamps), LoadError> {
        let id = AssetId::of_path(path);
        if chain.contains(&id) {
            return Err(LoadError::new(path, "файл ссылается сам на себя по кругу"));
        }
        let key = (id, TypeId::of::<L>());
        {
            let inner = self.lock();
            if let Some(e) = inner.entries.get(&key)
                && e.fresh()
            {
                return typed::<L>(&e.result, path).map(|v| (v, e.stamps.clone()));
            }
        }
        let mut chain = chain.to_vec();
        chain.push(id);
        let result = read_with::<L>(self, path, &chain);
        let stamps = match &result {
            Ok((_, s)) => s.clone(),
            Err(_) => vec![(path.to_owned(), Stamp::of(path))],
        };
        let value = result.map(|(v, _)| v);
        let typed_value = typed::<L>(&value, path);
        self.store(key, value, stamps.clone());
        typed_value.map(|v| (v, stamps))
    }

    fn store(&self, key: Key, result: Result<Value, LoadError>, stamps: Stamps) {
        let mut inner = self.lock();
        inner.next_version += 1;
        let version = inner.next_version;
        inner.entries.insert(
            key,
            Entry {
                result,
                version,
                stamps,
                stale: false,
            },
        );
    }

    /// Поставить файл в фоновую очередь (если готового свежего нет) и отдать ручку.
    pub fn request<L: Loader>(&self, path: &Path, priority: Priority) -> Handle<L> {
        let id = AssetId::of_path(path);
        let key = (id, TypeId::of::<L>());
        let handle = Handle {
            id,
            path: Arc::from(path),
            _loader: PhantomData,
        };
        if self.max_workers == 0 {
            let _ = self.load_now::<L>(path);
            self.lock().changed.push(id);
            return handle;
        }
        let mut inner = self.lock();
        let fresh = inner.entries.get(&key).is_some_and(Entry::fresh);
        if fresh || !inner.pending.insert(key) {
            return handle;
        }
        inner.next_seq += 1;
        let seq = inner.next_seq;
        inner.queue.push(Task {
            priority,
            seq,
            key,
            path: path.to_owned(),
            run: |assets, path| {
                let id = AssetId::of_path(path);
                read_with::<L>(assets, path, &[id])
            },
        });
        if inner.workers < self.max_workers
            && let Some(me) = self.me.upgrade()
        {
            inner.workers += 1;
            std::thread::Builder::new()
                .name("reyvec-assets".into())
                .spawn(move || me.work())
                .expect("поток хранилища");
        }
        drop(inner);
        self.wake.notify_one();
        handle
    }

    /// Готовый результат по ручке: `None`, пока файл в очереди; ошибка чтения —
    /// `Some(Err)`.
    pub fn get<L: Loader>(&self, handle: &Handle<L>) -> Option<Result<Arc<L::Out>, LoadError>> {
        let inner = self.lock();
        let e = inner.entries.get(&(handle.id, TypeId::of::<L>()))?;
        Some(typed::<L>(&e.result, &handle.path))
    }

    /// Номер версии готового результата (растёт при перечитывании).
    pub fn version<L: Loader>(&self, path: &Path) -> Option<u64> {
        let inner = self.lock();
        inner
            .entries
            .get(&(AssetId::of_path(path), TypeId::of::<L>()))
            .map(|e| e.version)
    }

    /// Что дочиталось в фоне с прошлого вызова (зовётся раз в кадр).
    pub fn poll(&self) -> Vec<AssetId> {
        std::mem::take(&mut self.lock().changed)
    }

    /// Отметить файл устаревшим: он и все, кто от него зависит, перечитаются при
    /// следующей просьбе (слежка за папкой, Ар.4б). Возвращает номера отмеченных.
    pub fn invalidate(&self, path: &Path) -> Vec<AssetId> {
        let target = AssetId::of_path(path);
        let mut inner = self.lock();
        let mut out = Vec::new();
        for ((id, _), e) in inner.entries.iter_mut() {
            if *id == target || e.stamps.iter().any(|(p, _)| AssetId::of_path(p) == target) {
                e.stale = true;
                out.push(*id);
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Все файлы, от которых зависит готовый результат (сам файл первым): для сборки
    /// игры и слежки.
    pub fn files_of<L: Loader>(&self, path: &Path) -> Vec<PathBuf> {
        let inner = self.lock();
        inner
            .entries
            .get(&(AssetId::of_path(path), TypeId::of::<L>()))
            .map(|e| {
                let mut out: Vec<PathBuf> = Vec::new();
                for (p, _) in &e.stamps {
                    if !out.contains(p) {
                        out.push(p.clone());
                    }
                }
                out
            })
            .unwrap_or_default()
    }

    /// Сколько записей в хранилище (для панели и тестов).
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn work(self: Arc<Self>) {
        loop {
            let task = {
                let mut inner = self.lock();
                loop {
                    if inner.stop {
                        inner.workers -= 1;
                        return;
                    }
                    if let Some(t) = inner.queue.pop() {
                        break t;
                    }
                    inner = self.wake.wait(inner).unwrap_or_else(|e| e.into_inner());
                }
            };
            let result = (task.run)(&self, &task.path);
            let stamps = match &result {
                Ok((_, s)) => s.clone(),
                Err(_) => vec![(task.path.clone(), Stamp::of(&task.path))],
            };
            self.store(task.key, result.map(|(v, _)| v), stamps);
            let mut inner = self.lock();
            inner.pending.remove(&task.key);
            inner.changed.push(task.key.0);
        }
    }
}

impl Drop for Assets {
    fn drop(&mut self) {
        self.lock().stop = true;
        self.wake.notify_all();
    }
}

impl fmt::Debug for Assets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.lock();
        f.debug_struct("Assets")
            .field("entries", &inner.entries.len())
            .field("queue", &inner.queue.len())
            .finish()
    }
}

fn read_with<L: Loader>(
    assets: &Assets,
    path: &Path,
    chain: &[AssetId],
) -> Result<(Value, Stamps), LoadError> {
    let stamp = Stamp::of(path);
    let bytes = std::fs::read(path).map_err(|e| LoadError::new(path, e.to_string()))?;
    let mut cx = LoadCx {
        assets,
        path,
        chain,
        deps: vec![(path.to_owned(), stamp)],
    };
    let out = L::default().load(&bytes, &mut cx)?;
    Ok((Arc::new(out) as Value, cx.deps))
}

fn typed<L: Loader>(
    result: &Result<Value, LoadError>,
    path: &Path,
) -> Result<Arc<L::Out>, LoadError> {
    match result {
        Ok(v) => v
            .clone()
            .downcast::<L::Out>()
            .map_err(|_| LoadError::new(path, "внутренняя ошибка хранилища: чужой тип")),
        Err(e) => Err(e.clone()),
    }
}

/// Стабильный хэш значения (для ключей производных и кэша на диске).
pub fn stable_hash_of<T: std::hash::Hash + ?Sized>(value: &T) -> u64 {
    let mut h = StableHasher::default();
    value.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests;
