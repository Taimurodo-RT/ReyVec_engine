//! Прокачка в игре (Иг.6, `docs/roadmap/posle-fabriki.md`): враг со свойством `opyt`,
//! разбитый героем, прибавляет опыт в памяти игры (`xp`). Набралось на следующий
//! уровень таблицы `urovni` — уровень (`level`) растёт, герой получает награды строки:
//! здоровье (и лечится до полного), предмет, умение.

use super::*;
use reyvec_data::progression::{LEVEL, Level, XP, level_for};
use reyvec_script::Layer;
use std::collections::HashMap;

/// Уровни героя проекта (из «Данных»).
#[derive(Resource, Clone, Default)]
pub(crate) struct HeroLevels(pub(crate) std::sync::Arc<Vec<Level>>);

impl HeroLevels {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(reyvec_data::progression::levels(data)))
    }
}

/// Кто из врагов с опытом был жив в прошлом шаге.
#[derive(Resource, Default)]
pub(crate) struct Alive(HashMap<Entity, bool>);

/// Шаг: опыт за разбитых врагов и новые уровни.
pub(super) fn experience(world: &mut World) {
    let mut q = world.query::<(Entity, &Target, &Props)>();
    let now: Vec<(Entity, bool, f64)> = q
        .iter(world)
        .filter_map(|(e, t, p)| {
            let xp = p.values.get("opyt").and_then(|v| v.number())?;
            (xp > 0.0).then(|| (e, t.dummy.alive(), xp))
        })
        .collect();
    if now.is_empty() {
        return;
    }
    let mut gained = 0.0;
    {
        let mut alive = world.get_resource_or_insert_with(Alive::default);
        for &(e, live, xp) in &now {
            let was = alive.0.insert(e, live).unwrap_or(live);
            if was && !live {
                gained += xp;
            }
        }
    }
    if gained <= 0.0 {
        return;
    }
    let levels = world
        .get_resource::<HeroLevels>()
        .map(|l| l.0.clone())
        .unwrap_or_default();
    let shared = world.resource::<ScriptRes>().scripts.progress().clone();
    let (from, to) = {
        let mut m = reyvec_script::lock_progress(&shared);
        let _ = m.add(Layer::Game, XP, gained);
        let xp = m.number(XP);
        let from = (m.number(LEVEL) as usize).max(1);
        let to = level_for(&levels, xp).max(from);
        if to > from || !m.game.contains_key(LEVEL) {
            m.set(Layer::Game, LEVEL, reyvec_script::Value::Int(to as i64));
        }
        (from, to)
    };
    if to <= from {
        return;
    }
    {
        let mut m = reyvec_script::lock_progress(&shared);
        for l in &levels[from..to] {
            if !l.item.is_empty() {
                let _ = m.add(Layer::Game, &reyvec_data::items::memory_key(&l.item), 1.0);
            }
            if let Some(a) = reyvec_script::progress::ability_id(&l.ability) {
                m.upgrade_ability(a);
            }
        }
    }
    sync_health(world);
    let mut at = [0.0f32; 2];
    let mut heroes = world.query::<&mut Player>();
    for mut p in heroes.iter_mut(world).filter(|p| p.controlled) {
        p.health.hp = p.health.max;
        at = [p.body.pos[0] as f32, p.body.pos[1] as f32];
    }
    tracing::info!("Новый уровень героя: {to}");
    let mut events = world.resource_mut::<Events>();
    let step = events.step;
    events.list.push_back((
        step,
        GameEvent::Cue {
            at,
            cue: crate::Cue::Pickup,
            power: 1.0,
            dir: 0.0,
            sound: true,
            burst: true,
        },
    ));
}

/// Сколько здоровья уже прибавлено героям за уровни (чтобы не прибавить дважды).
#[derive(Resource, Default)]
pub(crate) struct Bonus(u32);

/// Здоровье героев по уровню в памяти игры: к здоровью из файла сцены — прибавки всех
/// взятых уровней. Зовётся после нового уровня, при сборке мира и после загрузки
/// (память игры переходит между уровнями и лежит в сохранении, здоровье из файла — нет).
pub(super) fn sync_health(world: &mut World) {
    let Some(levels) = world.get_resource::<HeroLevels>().map(|l| l.0.clone()) else {
        return;
    };
    if levels.is_empty() || !world.contains_resource::<ScriptRes>() {
        return;
    }
    let level = {
        let shared = world.resource::<ScriptRes>().scripts.progress().clone();
        let m = reyvec_script::lock_progress(&shared);
        (m.number(LEVEL) as usize).clamp(1, levels.len())
    };
    let want: u32 = levels[1..level].iter().map(|l| l.health).sum();
    let had = world.get_resource_or_insert_with(Bonus::default).0;
    if want == had {
        return;
    }
    let mut heroes = world.query::<&mut Player>();
    for mut p in heroes.iter_mut(world) {
        p.health.max = (p.health.max + want).saturating_sub(had).max(1);
        p.health.hp = p.health.hp.min(p.health.max);
    }
    world.resource_mut::<Bonus>().0 = want;
}
