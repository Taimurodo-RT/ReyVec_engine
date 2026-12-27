//! Способности в игре (Иг.2, `docs/roadmap/posle-fabriki.md`): своё действие сцены
//! (`actions` в файле уровня) делает способность из таблицы `sposobnosti`, если
//! выполнено условие, хватает маны и прошла перезарядка. Эффекты — готовые куски
//! движка: удар по врагам рядом, отброс, лечение, рывок, огонь и холод для материалов
//! (Тв).

use super::*;
use reyvec_data::skills::{Effect, Skill};
use std::collections::HashMap;

/// Запись памяти игры с маной управляемого героя и сколько её всего.
pub const MANA: &str = "mana";
pub const MANA_MAX: &str = "mana.max";

/// Способности проекта (из «Данных»).
#[derive(Resource, Clone, Default)]
pub(crate) struct Skills(pub(crate) std::sync::Arc<Vec<Skill>>);

impl Skills {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(reyvec_data::skills::skills(data)))
    }
}

/// Мана и перезарядка героя.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct Caster {
    pub(crate) mana: f64,
    pub(crate) max: f64,
    /// Сколько маны прибавляется в секунду.
    pub(crate) regen: f64,
    /// Способность → время сцены, с которого её снова можно.
    pub(crate) ready: HashMap<String, f64>,
}

impl Caster {
    pub(crate) fn new(max: f64, regen: f64) -> Self {
        Self {
            mana: max,
            max,
            regen,
            ready: HashMap::new(),
        }
    }
}

/// Способности, которые попросили не клавишей (консоль, тесты): имена действий.
#[derive(Resource, Default)]
pub(crate) struct Asked(pub(crate) Vec<String>);

/// Огонь и холод способностей для материалов: что, где и до какого времени сцены.
#[derive(Resource, Default)]
pub(crate) struct Bursts(pub(crate) Vec<(reyvec_data::materials::Effect, Aabb, f64)>);

/// Сколько секунд держится огонь или холод способности на месте, где её сделали:
/// материалу надо постоять в огне больше секунды, чтобы загореться.
const BURST_TIME: f64 = 2.5;

/// Почему способность не сработала (для подсказки и тестов).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Refused {
    Need(String),
    Mana { need: f64, have: f64 },
    Wait(f64),
}

/// Шаг: мана копится, нажатые действия делают способности.
pub(super) fn cast(world: &mut World, now: f64, dt: f64) {
    let skills = match world.get_resource::<Skills>() {
        Some(s) if !s.0.is_empty() => s.0.clone(),
        _ => return,
    };
    let mut shown = None;
    {
        let mut q = world.query::<(&Player, &mut Caster)>();
        for (p, mut c) in q.iter_mut(world) {
            c.mana = (c.mana + c.regen * dt).min(c.max);
            if p.controlled && c.max > 0.0 {
                shown = Some((c.mana, c.max));
            }
        }
    }
    // Мана управляемого героя — в память игры (`mana`, `mana.max`): её видят экраны
    // и скрипты. После загрузки сохранения герой снова с полной маной.
    if let Some((mana, max)) = shown {
        let shared = world.resource::<ScriptRes>().scripts.progress().clone();
        let mut m = reyvec_script::lock_progress(&shared);
        if (m.number(MANA) - mana).abs() > 0.01 || m.number(MANA_MAX) != max {
            m.set(
                reyvec_script::Layer::Game,
                MANA,
                reyvec_script::Value::Float(mana),
            );
            m.set(
                reyvec_script::Layer::Game,
                MANA_MAX,
                reyvec_script::Value::Float(max),
            );
        }
    }
    let mut asked = std::mem::take(&mut world.get_resource_or_insert_with(Asked::default).0);
    {
        let settings = world.resource::<Settings>();
        let frame = world.resource::<GameInput>().0;
        for (i, a) in settings.actions.iter().enumerate() {
            if frame.game_pressed(i) {
                asked.push(a.name.clone());
            }
        }
    }
    for action in asked {
        let Some(skill) = skills.iter().find(|s| s.action == action) else {
            continue;
        };
        if let Err(why) = run(world, skill, now) {
            tracing::debug!("способность «{}» не сработала: {why:?}", skill.id);
        }
    }
    let mut bursts = world.get_resource_or_insert_with(Bursts::default);
    bursts.0.retain(|b| b.2 > now);
}

/// Сделать способность управляемым героем.
pub(crate) fn run(world: &mut World, skill: &Skill, now: f64) -> Result<(), Refused> {
    if !skill.need.is_empty() {
        let shared = world.resource::<ScriptRes>().scripts.progress().clone();
        if reyvec_script::lock_progress(&shared).number(&skill.need) <= 0.0 {
            return Err(Refused::Need(skill.need.clone()));
        }
    }
    let mut q = world.query::<(&mut Player, Option<&mut Caster>)>();
    let Some((mut p, caster)) = q.iter_mut(world).max_by_key(|(p, _)| p.controlled) else {
        return Ok(());
    };
    if let Some(mut c) = caster {
        if let Some(&t) = c.ready.get(&skill.id)
            && t > now
        {
            return Err(Refused::Wait(t - now));
        }
        if skill.mana > c.mana + 1e-9 {
            return Err(Refused::Mana {
                need: skill.mana,
                have: c.mana,
            });
        }
        c.mana -= skill.mana;
        c.ready.insert(skill.id.clone(), now + skill.cooldown);
    } else if skill.mana > 0.0 {
        return Err(Refused::Mana {
            need: skill.mana,
            have: 0.0,
        });
    }
    let at = p.body.pos;
    let dir = p.body.facing;
    let mut hits: Vec<(f64, u32, f64)> = Vec::new(); // радиус, урон, отброс
    let mut bursts = Vec::new();
    for s in &skill.steps {
        match s.what {
            Effect::Heal => {
                let n = s.amount.round().max(0.0) as u32;
                p.health.hp = (p.health.hp + n).min(p.health.max);
            }
            Effect::Dash => p.force_dash = true,
            Effect::Damage => hits.push((s.radius, s.amount.round().max(0.0) as u32, 0.0)),
            Effect::Push => hits.push((s.radius, 0, s.amount)),
            Effect::Ignite | Effect::Freeze => {
                let what = if s.what == Effect::Ignite {
                    reyvec_data::materials::Effect::Fire
                } else {
                    reyvec_data::materials::Effect::Cold
                };
                let area = Aabb {
                    min: [at[0] - s.radius, at[1] - s.radius],
                    max: [at[0] + s.radius, at[1] + s.radius],
                };
                bursts.push((what, area, now + BURST_TIME));
            }
        }
    }
    let step = world.resource::<Events>().step;
    let mut events = Vec::new();
    if !hits.is_empty() {
        let mut q = world.query::<&mut Target>();
        for mut t in q.iter_mut(world) {
            if !t.dummy.alive() {
                continue;
            }
            let b = t.dummy.bounds();
            let c = b.center();
            let (dx, dy) = (c[0] - at[0], c[1] - at[1]);
            let d = dx.hypot(dy);
            let side = if dx.abs() > 1e-6 { dx.signum() } else { dir };
            let (mut damage, mut push) = (0u32, 0.0f64);
            for &(r, n, k) in &hits {
                if d <= r {
                    damage += n;
                    push = push.max(k);
                }
            }
            if damage == 0 && push == 0.0 {
                continue;
            }
            t.dummy.hurt(damage, [side * push, push * 0.5]);
            if damage > 0 {
                events.push(GameEvent::Damage {
                    at: [c[0] as f32, b.max[1] as f32 + 0.04],
                    amount: damage,
                    left: t.dummy.hp,
                });
            }
        }
    }
    events.push(GameEvent::Cue {
        at: [at[0] as f32, at[1] as f32],
        cue: crate::Cue::Pickup,
        power: 0.6,
        dir: dir as f32,
        sound: true,
        burst: true,
    });
    let mut list = world.resource_mut::<Events>();
    for e in events {
        list.list.push_back((step, e));
    }
    world
        .get_resource_or_insert_with(Bursts::default)
        .0
        .extend(bursts);
    Ok(())
}
