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

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use std::any::{Any, TypeId};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fmt;
use std::hash::Hasher;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::SystemTime;

mod derived;
mod hash;
mod watch;

pub use watch::{DiskChange, Watch};

pub use derived::Derive;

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

    /// Файл, от которого зависит результат, но который читатель прочёл сам (внешние
    /// буферы и картинки модели) или которого может не быть (записка с настройками):
    /// запоминается только отметка. Появился, пропал или поменялся — запись устарела.
    pub fn depend(&mut self, path: &Path) {
        self.deps.push((path.to_owned(), Stamp::of(path)));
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
    /// Просили с прошлого [`Assets::forget_unused_files`].
    used: bool,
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
    work: Work,
}

/// Что делает фоновая задача.
pub(crate) enum Work {
    /// Прочитать файл своим читателем.
    File(PathBuf, Run),
    /// Посчитать производную ([`derived`]): кладёт результат сама.
    Job(Box<dyn FnOnce(&Assets) + Send>),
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
    /// Производные (Ар.4в): отдельный замок, расчёты не ждут чтения файлов.
    derived: Mutex<derived::DerivedStore>,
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
            derived: Mutex::new(derived::DerivedStore::default()),
            wake: Condvar::new(),
            max_workers: workers,
            me: me.clone(),
        })
    }

    fn derived(&self) -> MutexGuard<'_, derived::DerivedStore> {
        self.derived.lock().unwrap_or_else(|e| e.into_inner())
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
            let mut inner = self.lock();
            if let Some(e) = inner.entries.get_mut(&key)
                && e.fresh()
            {
                e.used = true;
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
                used: true,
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
        let fresh = self.lock().entries.get(&key).is_some_and(Entry::fresh);
        if !fresh {
            let run: Run = |assets, path| {
                let id = AssetId::of_path(path);
                read_with::<L>(assets, path, &[id])
            };
            self.push_task(key, priority, Work::File(path.to_owned(), run));
        }
        handle
    }

    /// Поставить задачу в очередь пула (второй раз тот же ключ не встаёт) и, если
    /// потоков меньше предела, запустить ещё один. Без пула задача делается сразу.
    pub(crate) fn push_task(&self, key: Key, priority: Priority, work: Work) {
        if self.max_workers == 0 {
            self.run_task(key, work);
            return;
        }
        let mut inner = self.lock();
        if !inner.pending.insert(key) {
            return;
        }
        inner.next_seq += 1;
        let seq = inner.next_seq;
        inner.queue.push(Task {
            priority,
            seq,
            key,
            work,
        });
        if inner.workers < self.max_workers {
            inner.workers += 1;
            let me = self.me.clone();
            std::thread::Builder::new()
                .name("reyvec-assets".into())
                .spawn(move || Self::work(me))
                .expect("поток хранилища");
        }
        drop(inner);
        self.wake.notify_one();
    }

    fn run_task(&self, key: Key, work: Work) {
        match work {
            Work::File(path, run) => {
                let result = run(self, &path);
                let stamps = match &result {
                    Ok((_, s)) => s.clone(),
                    Err(_) => vec![(path.clone(), Stamp::of(&path))],
                };
                self.store(key, result.map(|(v, _)| v), stamps);
                self.lock().changed.push(key.0);
            }
            Work::Job(job) => job(self),
        }
    }

    /// Готовый результат по ручке: `None`, пока файл в очереди; ошибка чтения —
    /// `Some(Err)`.
    pub fn get<L: Loader>(&self, handle: &Handle<L>) -> Option<Result<Arc<L::Out>, LoadError>> {
        let mut inner = self.lock();
        let e = inner.entries.get_mut(&(handle.id, TypeId::of::<L>()))?;
        e.used = true;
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

    /// Забыть файлы читателя `L`, которые не просили с прошлого вызова: новая сцена
    /// прочитана и поставлена, модели прежней, которых она не взяла, больше не нужны.
    /// Кто ещё держит значение (`Arc`), держит его и дальше; хранилище лишь не отдаст
    /// его снова. Возвращает, сколько забыто. Так хранилище держит не больше, чем
    /// нужно текущей сцене, и отдельного потолка памяти не нужно (Ар.4г).
    pub fn forget_unused_files<L: Loader>(&self) -> usize {
        let kind = TypeId::of::<L>();
        let mut inner = self.lock();
        let before = inner.entries.len();
        inner.entries.retain(|(_, k), e| *k != kind || e.used);
        for ((_, k), e) in inner.entries.iter_mut() {
            if *k == kind {
                e.used = false;
            }
        }
        before - inner.entries.len()
    }

    /// Берёт ли какая-нибудь запись хранилища файл `path` (сам файл записи или её связь,
    /// в том числе файл, которого нет на диске): правка такого файла — правка того, кто
    /// держит хранилище (сцены 3D, Ар.4г). Хранилище после [`Self::forget_unused_files`]
    /// держит только то, что брала текущая сцена, так что «берёт хранилище» и значит
    /// «берёт сцена».
    pub fn uses_file(&self, path: &Path) -> bool {
        let id = AssetId::of_path(path);
        self.lock()
            .entries
            .values()
            .any(|e| e.stamps.iter().any(|(p, _)| AssetId::of_path(p) == id))
    }

    /// Сколько записей читателя `L` в хранилище.
    pub fn files_len<L: Loader>(&self) -> usize {
        let kind = TypeId::of::<L>();
        self.lock()
            .entries
            .keys()
            .filter(|(_, k)| *k == kind)
            .count()
    }

    /// Сколько записей в хранилище (для панели и тестов).
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Поток пула. Держит хранилище слабой ссылкой: когда хозяин отпустил
    /// хранилище, поток заканчивается сам.
    fn work(me: Weak<Self>) {
        loop {
            let Some(assets) = me.upgrade() else {
                return;
            };
            let task = {
                let mut inner = assets.lock();
                if inner.stop {
                    inner.workers -= 1;
                    return;
                }
                match inner.queue.pop() {
                    Some(t) => Some(t),
                    None => {
                        let (mut inner, _) = assets
                            .wake
                            .wait_timeout(inner, std::time::Duration::from_millis(250))
                            .unwrap_or_else(|e| e.into_inner());
                        inner.queue.pop()
                    }
                }
            };
            if let Some(task) = task {
                let key = task.key;
                assets.run_task(key, task.work);
                assets.lock().pending.remove(&key);
            }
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
