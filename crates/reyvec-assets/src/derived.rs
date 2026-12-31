//! Производные (Ар.4в): то, что считается из данных, а не читается из файла, —
//! сетка формы, сетка столкновений, кирпичи поля. Ключ — по содержимому (стабильный
//! хэш входа и настроек, [`Derive::key`]): у большинства форм своего файла нет, они
//! записаны в сцене или собраны рецептом. Одинаковый вход — один расчёт на всю
//! работу программы, и перезагрузка сцены берёт готовое.
//!
//! - Пачкой: [`Assets::derive_many`] — недостающее считается сразу на всех ядрах.
//! - По одному в фоне: [`Assets::request_derived`] с приоритетом, [`Assets::derived`]
//!   отдаёт готовое, [`Assets::cancel_derived`] снимает ещё не начатые задачи
//!   (кусок ушёл из вида, форма поменялась).
//! - Память: [`Assets::forget_unused`] забывает то, что не просили с прошлого раза.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use crate::{Assets, Priority};

/// Расчёт производной. Сам расчёт — чистая функция входа: одинаковый вход даёт
/// одинаковый результат, поэтому его можно хранить по ключу [`Self::key`].
pub trait Derive: Send + Sync + 'static {
    /// Из чего считается (программа формы, кусок, дальность…).
    type Input: Send + Sync + 'static;
    /// Что получается.
    type Out: Send + Sync + 'static;

    /// Стабильный ключ входа вместе с настройками расчёта (одинаковый между
    /// запусками: [`crate::StableHasher`], не `RandomState`) — потом он же ляжет в
    /// кэш на диске.
    fn key(&self, input: &Self::Input) -> u64;

    /// Посчитать. `None` — у входа результата нет (пустая или бесконечная форма); это
    /// тоже запоминается.
    fn derive(&self, input: &Self::Input) -> Option<Self::Out>;
}

type Erased = Option<Arc<dyn Any + Send + Sync>>;

pub(crate) struct DerivedEntry {
    value: Erased,
    /// Просили с прошлого [`Assets::forget_unused`].
    used: bool,
}

/// Производные одного вида и задачи, которые ещё ждут.
#[derive(Default)]
pub(crate) struct DerivedStore {
    pub(crate) entries: HashMap<(TypeId, u64), DerivedEntry>,
    /// Снятые задачи: пул их пропускает.
    pub(crate) cancelled: std::collections::HashSet<(TypeId, u64)>,
    /// Что дочиталось в фоне с прошлого [`Assets::poll_derived`].
    pub(crate) changed: Vec<u64>,
}

fn typed<D: Derive>(value: &Erased) -> Option<Arc<D::Out>> {
    value
        .as_ref()
        .and_then(|v| v.clone().downcast::<D::Out>().ok())
}

impl Assets {
    /// Производные для всех `inputs` по порядку. Готовые берутся из хранилища,
    /// недостающие (разные ключи — по одному разу) считаются сразу на всех ядрах.
    pub fn derive_many<D: Derive>(&self, d: &D, inputs: &[D::Input]) -> Vec<Option<Arc<D::Out>>> {
        let kind = TypeId::of::<D>();
        let keys: Vec<u64> = inputs.iter().map(|i| d.key(i)).collect();
        // Что считать: первый вход с каждым недостающим ключом.
        let mut todo: Vec<usize> = Vec::new();
        {
            let mut store = self.derived();
            let mut seen = std::collections::HashSet::new();
            for (i, key) in keys.iter().enumerate() {
                if let Some(e) = store.entries.get_mut(&(kind, *key)) {
                    e.used = true;
                } else if seen.insert(*key) {
                    todo.push(i);
                }
            }
        }
        let made = in_parallel(&todo, |&i| d.derive(&inputs[i]));
        {
            let mut store = self.derived();
            for (&i, out) in todo.iter().zip(made) {
                store.entries.insert(
                    (kind, keys[i]),
                    DerivedEntry {
                        value: out.map(|v| Arc::new(v) as Arc<dyn Any + Send + Sync>),
                        used: true,
                    },
                );
            }
        }
        let store = self.derived();
        keys.iter()
            .map(|k| {
                store
                    .entries
                    .get(&(kind, *k))
                    .and_then(|e| typed::<D>(&e.value))
            })
            .collect()
    }

    /// Поставить расчёт в фоновую очередь хранилища (если его нет и он не стоит) и
    /// отдать ключ. Больше приоритет — раньше (ближние к камере куски первыми).
    pub fn request_derived<D: Derive>(
        self: &Arc<Self>,
        d: Arc<D>,
        input: D::Input,
        priority: Priority,
    ) -> u64 {
        let kind = TypeId::of::<D>();
        let key = d.key(&input);
        {
            let mut store = self.derived();
            store.cancelled.remove(&(kind, key));
            if let Some(e) = store.entries.get_mut(&(kind, key)) {
                e.used = true;
                return key;
            }
        }
        let job = Box::new(move |assets: &Assets| {
            if assets.derived().cancelled.remove(&(kind, key)) {
                return;
            }
            let out = d.derive(&input);
            let mut store = assets.derived();
            store.entries.insert(
                (kind, key),
                DerivedEntry {
                    value: out.map(|v| Arc::new(v) as Arc<dyn Any + Send + Sync>),
                    used: true,
                },
            );
            store.changed.push(key);
        });
        self.push_task((queue_id(key), kind), priority, crate::Work::Job(job));
        key
    }

    /// Готовая производная по ключу: `None` — ещё не посчитана (или у входа её нет).
    pub fn derived_by_key<D: Derive>(&self, key: u64) -> Option<Arc<D::Out>> {
        let store = self.derived();
        store
            .entries
            .get(&(TypeId::of::<D>(), key))
            .and_then(|e| typed::<D>(&e.value))
    }

    /// Посчитана ли производная (в том числе пустая).
    pub fn has_derived<D: Derive>(&self, key: u64) -> bool {
        self.derived()
            .entries
            .contains_key(&(TypeId::of::<D>(), key))
    }

    /// Снять ещё не начатые фоновые расчёты: кусок ушёл из вида или форма поменялась.
    pub fn cancel_derived<D: Derive>(&self, keys: &[u64]) {
        let kind = TypeId::of::<D>();
        let mut store = self.derived();
        for k in keys {
            if !store.entries.contains_key(&(kind, *k)) {
                store.cancelled.insert((kind, *k));
            }
        }
    }

    /// Ключи производных, которые дочитались в фоне с прошлого вызова.
    pub fn poll_derived(&self) -> Vec<u64> {
        std::mem::take(&mut self.derived().changed)
    }

    /// Забыть производные вида `D`, которые не просили с прошлого вызова (новая сцена
    /// не держит сетки старой). Возвращает, сколько забыто.
    pub fn forget_unused<D: Derive>(&self) -> usize {
        let kind = TypeId::of::<D>();
        let mut store = self.derived();
        let before = store.entries.len();
        store.entries.retain(|(k, _), e| *k != kind || e.used);
        for ((k, _), e) in store.entries.iter_mut() {
            if *k == kind {
                e.used = false;
            }
        }
        before - store.entries.len()
    }

    /// Сколько производных вида `D` в памяти.
    pub fn derived_len<D: Derive>(&self) -> usize {
        let kind = TypeId::of::<D>();
        self.derived()
            .entries
            .keys()
            .filter(|(k, _)| *k == kind)
            .count()
    }
}

/// Номер в очереди для фоновой производной: ключ очереди — пара с видом расчёта,
/// поэтому с номерами файлов он не путается.
fn queue_id(key: u64) -> crate::AssetId {
    crate::AssetId(key)
}

/// `f` для каждого элемента `items` на всех ядрах (каждый поток берёт следующий);
/// результат — по порядку `items`.
fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16)
        .min(items.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else {
                            break;
                        };
                        mine.push((i, f(item)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("поток производных упал"))
            .collect()
    });
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (i, r) in done.into_iter().flatten() {
        out[i] = Some(r);
    }
    out.into_iter()
        .map(|r| r.expect("каждый вход посчитан"))
        .collect()
}
