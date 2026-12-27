//! Режиссёр событий (Сц.5, `docs/roadmap/posle-fabriki.md`): предмет с деталью
//! `director` раз в `every` секунд (случайно от и до) выбирает событие из таблицы
//! «Данных» ([`reyvec_data::happenings`]) и делает его: как провод, только без сигнала —
//! кому (`komu`: имя предмета или `#метка`) и что (`delat`: show, start, open…).
//!
//! Выбор — по весам среди подходящих событий: прошла пауза (`pauza`), условие памяти
//! выполнено (`nuzhno` больше нуля, `nelzya` нет), и это не то же событие, что было
//! только что. Событие с `dolgo` через столько секунд отменяется: показанное прячется,
//! запущенное встаёт, открытое закрывается. `zapis` прибавляет единицу к ключу памяти —
//! так о событии узнают диалоги и сюжет. Случайность — своё зерно (`seed`), без часов:
//! тот же забег с тем же зерном повторяется до бита.

use super::*;
use crate::{SceneError, WireAction};
use reyvec_data::happenings::Happening;
use std::collections::{BTreeMap, HashMap};

/// Таблицы событий проекта по именам (из «Данных»).
#[derive(Resource, Clone, Default)]
pub(crate) struct Happenings(pub(crate) std::sync::Arc<BTreeMap<String, Vec<Happening>>>);

impl Happenings {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(reyvec_data::happenings::tables(data)))
    }
}

/// Сколько последних событий помнит режиссёр для подписи на F6 и консоли.
const LOG: usize = 8;

#[derive(Component, Clone, Debug)]
pub(crate) struct Director {
    pub(crate) table: String,
    pub(crate) rows: Vec<Happening>,
    /// Действие и цели каждой строки (находятся после сборки уровня).
    actions: Vec<WireAction>,
    targets: Vec<Vec<Entity>>,
    every: [f64; 2],
    rng: u64,
    /// Время сцены следующего выбора.
    pub(crate) next: Option<f64>,
    /// Строка прошлого события и когда было каждое.
    last: Option<usize>,
    when: Vec<f64>,
    /// Отмены: когда и какое событие (строка) отменить.
    undo: Vec<(f64, usize)>,
    /// Последние события: время сцены и название.
    pub(crate) log: Vec<(f64, String)>,
}

impl Director {
    pub(crate) fn new(table: &str, rows: Vec<Happening>, every: [f64; 2], seed: u64) -> Self {
        let n = rows.len();
        Self {
            table: table.to_owned(),
            rows,
            actions: Vec::new(),
            targets: Vec::new(),
            every: [every[0].min(every[1]), every[0].max(every[1])],
            rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            next: None,
            last: None,
            when: vec![f64::NEG_INFINITY; n],
            undo: Vec::new(),
            log: Vec::new(),
        }
    }

    fn unit(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    fn gap(&mut self) -> f64 {
        let [a, b] = self.every;
        a + (b - a) * self.unit()
    }

    /// Что сохранить (Сц.5): времена — от `now`, сохранение не знает часов сцены.
    pub(crate) fn save(&self, now: f64) -> crate::world::save::DirectorState {
        crate::world::save::DirectorState {
            rng: self.rng,
            next_in: self.next.map(|t| t - now),
            last: self.last,
            ago: self
                .when
                .iter()
                .map(|&t| t.is_finite().then_some(now - t))
                .collect(),
            undo: self.undo.iter().map(|&(at, row)| (at - now, row)).collect(),
            log: self.log.iter().map(|(t, n)| (now - t, n.clone())).collect(),
        }
    }

    /// Обратно из сохранения. Строки, которых в таблице больше нет, пропускаются.
    pub(crate) fn load(&mut self, s: &crate::world::save::DirectorState, now: f64) {
        let n = self.rows.len();
        self.rng = s.rng | 1;
        self.next = s.next_in.map(|d| now + d);
        self.last = s.last.filter(|&i| i < n);
        self.when = (0..n)
            .map(|i| match s.ago.get(i).copied().flatten() {
                Some(ago) => now - ago,
                None => f64::NEG_INFINITY,
            })
            .collect();
        self.undo = s
            .undo
            .iter()
            .filter(|(_, row)| *row < n)
            .map(|&(left, row)| (now + left, row))
            .collect();
        self.log = s
            .log
            .iter()
            .map(|(ago, name)| (now - ago, name.clone()))
            .collect();
    }

    /// Подпись F6: что было и когда следующее.
    pub(crate) fn describe(&self, now: f64) -> String {
        let next = self.next.map_or(String::new(), |t| {
            format!("следующее через {:.0} с", (t - now).max(0.0))
        });
        match self.log.last() {
            Some((_, name)) => format!("было «{name}», {next}"),
            None => format!("событий ещё не было, {next}"),
        }
    }
}

/// Действие по имени из столбца `delat`.
fn action_of(name: &str) -> Option<WireAction> {
    Some(match name {
        "open" => WireAction::Open,
        "close" => WireAction::Close,
        "toggle" => WireAction::Toggle,
        "show" => WireAction::Show,
        "hide" => WireAction::Hide,
        "start" => WireAction::Start,
        "stop" => WireAction::Stop,
        "play" => WireAction::Play,
        "talk" => WireAction::Talk,
        "count" => WireAction::Count,
        _ => return None,
    })
}

/// Что отменяет действие, когда событие кончилось.
fn reverse(a: WireAction) -> Option<WireAction> {
    Some(match a {
        WireAction::Open => WireAction::Close,
        WireAction::Close => WireAction::Open,
        WireAction::Toggle => WireAction::Toggle,
        WireAction::Show => WireAction::Hide,
        WireAction::Hide => WireAction::Show,
        WireAction::Start => WireAction::Stop,
        WireAction::Stop => WireAction::Start,
        WireAction::Count => WireAction::Uncount,
        _ => return None,
    })
}

/// Находит цели событий по именам и меткам (после сборки уровня). Ошибка — нет такого
/// предмета, непонятное действие или действие не подходит цели.
pub(super) fn resolve(world: &mut World) -> Result<(), SceneError> {
    let mut q = world.query::<(Entity, &Director)>();
    let all: Vec<(Entity, Director)> = q.iter(world).map(|(e, d)| (e, d.clone())).collect();
    if all.is_empty() {
        return Ok(());
    }
    let mut names: HashMap<String, Vec<Entity>> = HashMap::new();
    let mut q = world.query::<(Entity, &Name)>();
    for (e, n) in q.iter(world) {
        names.entry(n.as_str().to_owned()).or_default().push(e);
    }
    let mut tags: HashMap<String, Vec<Entity>> = HashMap::new();
    let mut q = world.query::<(Entity, &Props)>();
    for (e, p) in q.iter(world) {
        for t in &p.tags {
            tags.entry(t.clone()).or_default().push(e);
        }
    }
    for (e, mut d) in all {
        let who = world.get::<Name>(e).map_or("?", |n| n.as_str()).to_owned();
        let (mut actions, mut targets) = (Vec::new(), Vec::new());
        for h in &d.rows {
            let here = |m: String| {
                SceneError::new(format!(
                    "{who}: director, таблица «{}», событие «{}»: {m}",
                    d.table, h.id
                ))
            };
            let a = action_of(&h.action).ok_or_else(|| {
                here(format!(
                    "delat «{}» — бывает: {}",
                    h.action,
                    reyvec_data::happenings::ACTIONS.join(", ")
                ))
            })?;
            let found = match h.to.strip_prefix('#') {
                Some(tag) => tags.get(tag.trim()).cloned().unwrap_or_default(),
                None => names.get(&h.to).cloned().unwrap_or_default(),
            };
            if found.is_empty() {
                return Err(here(if h.to.is_empty() {
                    "komu пусто — кому сделать?".to_owned()
                } else {
                    format!("нет предмета «{}»", h.to)
                }));
            }
            if let Some(t) = found.iter().find(|t| !super::signals::fits(world, **t, a)) {
                let t = world.get::<Name>(*t).map_or("?", |n| n.as_str());
                return Err(here(super::signals::unfit(a, t)));
            }
            if matches!(a, WireAction::Show | WireAction::Hide) {
                for &t in &found {
                    world.entity_mut(t).insert(Dynamic);
                }
            }
            actions.push(a);
            targets.push(found);
        }
        d.actions = actions;
        d.targets = targets;
        world.entity_mut(e).insert(d);
    }
    Ok(())
}

/// Шаг режиссёров: отмены, которым пора, и новое событие, если подошло время.
pub(super) fn direct(world: &mut World, now: f64) {
    let mut q = world.query::<(Entity, &Director)>();
    let ids: Vec<Entity> = q.iter(world).map(|(e, _)| e).collect();
    for e in ids {
        let Some(mut d) = world.get::<Director>(e).cloned() else {
            continue;
        };
        let mut doing: Vec<(Vec<Entity>, WireAction)> = Vec::new();
        let mut due = Vec::new();
        d.undo.retain(|&(at, row)| {
            if at <= now {
                due.push(row);
                false
            } else {
                true
            }
        });
        for row in due {
            if let (Some(t), Some(r)) = (
                d.targets.get(row),
                d.actions.get(row).copied().and_then(reverse),
            ) {
                doing.push((t.clone(), r));
            }
        }
        let next = match d.next {
            Some(t) => t,
            None => {
                let t = now + d.gap();
                d.next = Some(t);
                t
            }
        };
        if now >= next {
            let shared = world.resource::<ScriptRes>().scripts.progress().clone();
            let mut memory = reyvec_script::lock_progress(&shared);
            let fits: Vec<usize> = (0..d.rows.len())
                .filter(|&i| {
                    let h = &d.rows[i];
                    h.weight > 0.0
                        && Some(i) != d.last
                        && now - d.when[i] >= h.pause
                        && (h.need.is_empty() || memory.number(&h.need) > 0.0)
                        && (h.forbid.is_empty() || memory.number(&h.forbid) <= 0.0)
                        && i < d.actions.len()
                })
                .collect();
            let total: f64 = fits.iter().map(|&i| d.rows[i].weight).sum();
            if total > 0.0 {
                let mut roll = d.unit() * total;
                let mut pick = fits[fits.len() - 1];
                for &i in &fits {
                    roll -= d.rows[i].weight;
                    if roll < 0.0 {
                        pick = i;
                        break;
                    }
                }
                let h = d.rows[pick].clone();
                let (a, t) = (d.actions[pick], d.targets[pick].clone());
                if h.lasts > 0.0 && reverse(a).is_some() {
                    d.undo.push((now + h.lasts, pick));
                }
                doing.push((t, a));
                if !h.mark.is_empty() {
                    let _ = memory.add(reyvec_script::Layer::Game, &h.mark, 1.0);
                }
                tracing::info!("Событие «{}» (режиссёр «{}»)", h.name, d.table);
                d.when[pick] = now;
                d.last = Some(pick);
                d.log.push((now, h.name.clone()));
                if d.log.len() > LOG {
                    d.log.remove(0);
                }
            }
            drop(memory);
            d.next = Some(now + d.gap());
        }
        world.entity_mut(e).insert(d);
        for (targets, a) in doing {
            for t in targets {
                super::signals::apply(world, t, a);
            }
        }
    }
}
