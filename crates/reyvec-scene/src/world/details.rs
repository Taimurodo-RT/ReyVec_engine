//! Детали уровней платформера (Дм.4): ключи и запертые двери, падающие платформы.
//!
//! - `key: true` — [`KeyItem`]: герой касается, предмет прячется (метка `Hidden`), у героя
//!   на ключ больше (`Player::keys`, в сохранении — у героя).
//! - `coin: true` — тот же [`KeyItem`] с `coin`: прячется, монета в счёт (`Pickup`).
//! - `door: (needs_key: true)` — [`Lock`]: закрытая дверь открывается, когда герой с
//!   ключом коснётся её прямоугольника (с запасом [`LOCK_REACH`]); ключ тратится. Провод
//!   `Open` открывает и запертую.
//! - `crumble: (after, back)` — [`Crumble`]: герой встал на твёрдое предмета — платформа
//!   дрожит `after` секунд, падает (твёрдой, пока видна: стоящего везёт вниз), через
//!   [`FALL_TIME`] прячется и через `back` секунд встаёт на место.

use super::*;
use crate::CrumbleDesc;

/// Насколько дальше прямоугольника двери герой «касается» замка.
pub(super) const LOCK_REACH: f64 = 0.06;
/// Сколько секунд падающая платформа видна в падении.
pub(super) const FALL_TIME: f64 = 0.8;
/// Ускорение падения платформы, м/с².
const FALL_G: f64 = 9.0;
/// Размах и частота дрожи перед падением.
const SHAKE: f64 = 0.012;
const SHAKE_RATE: f64 = 70.0;

/// Ключ, который герой подбирает касанием: прямоугольник касания в координатах предмета.
#[derive(Component, Clone, Debug)]
pub(super) struct KeyItem {
    pub(super) center: [f64; 2],
    pub(super) half: [f64; 2],
    /// Монета (Дм.8б), а не ключ: в счёт монет, ключей у героя не прибавляется.
    pub(super) coin: bool,
    /// Сердце (Дм.8у): сколько здоровья прибавляет; 0 — не сердце.
    pub(super) heal: u32,
    /// Находка (Жн.3): какую запись поставить в памяти игры.
    pub(super) remember: Option<std::sync::Arc<str>>,
    /// Предмет таблицы `predmety` (Жн.2).
    pub(super) item: Option<std::sync::Arc<str>>,
    /// Берётся только действием «Места» (Жн.5), не касанием.
    pub(super) by_hand: bool,
}

/// Замок двери: открыть может только герой с ключом.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Lock {
    pub(super) center: [f64; 2],
    pub(super) half: [f64; 2],
}

/// Что сейчас с падающей платформой.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CrumbleState {
    /// Стоит, ждёт героя.
    Still,
    /// Дрожит: сколько секунд уже.
    Shaking(f64),
    /// Падает: сколько секунд, скорость вниз, на сколько опустилась.
    Falling { t: f64, vy: f64, dy: f64 },
    /// Пропала: сколько секунд уже.
    Gone(f64),
}

/// Падающая платформа.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Crumble {
    pub(super) after: f64,
    pub(super) back: f64,
    /// Место из файла.
    pub(super) base: [f64; 2],
    pub(super) state: CrumbleState,
}

impl Crumble {
    pub(super) fn new(d: CrumbleDesc, base: [f64; 2]) -> Self {
        Self {
            after: d.after,
            back: d.back,
            base,
            state: CrumbleState::Still,
        }
    }
}

type Keys<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static KeyItem,
        &'static GlobalPlacement,
        Option<&'static signals::Spot>,
    ),
    (Without<Hidden>, Without<Player>),
>;
type Locks<'w, 's> = Query<
    'w,
    's,
    (
        &'static Lock,
        &'static mut signals::Door,
        &'static GlobalPlacement,
    ),
    Without<Player>,
>;

/// Что видит бот (Жн.20): ключи на виду (не монеты, не сердца, не находки), закрытые
/// запертые двери и выходы с именами — центры в координатах сцены.
pub(crate) struct BotSight {
    pub(crate) keys: Vec<[f64; 2]>,
    /// Ключи у «Мест» (в сундуке): взять — действием рядом.
    pub(crate) chests: Vec<[f64; 2]>,
    pub(crate) locks: Vec<[f64; 2]>,
    pub(crate) exits: Vec<(String, [f64; 2])>,
    /// Находки (`item`) на виду: где и берутся ли действием (у «Места»).
    pub(crate) items: Vec<([f64; 2], bool)>,
}

pub(crate) fn bot_sight(w: &mut World) -> BotSight {
    let center = |g: &GlobalPlacement, c: [f64; 2]| {
        let p = g.affine * reyvec_vector::Point::new(c[0], c[1]);
        [p.x, p.y]
    };
    let mut q = w.query::<(&KeyItem, &GlobalPlacement, Option<&Name>)>();
    let (mut keys, mut chests, mut items) = (Vec::new(), Vec::new(), Vec::new());
    for (k, g, n) in q.iter(w) {
        // Награды арены («награда: …») бот выбирает сам, одну: в находки не идут.
        let reward = n.is_some_and(|n| n.as_str().starts_with("награда: "));
        if !g.hidden && k.item.is_some() && !reward {
            items.push((center(g, k.center), k.by_hand));
        }
        if !g.hidden && !k.coin && k.heal == 0 && k.remember.is_none() && k.item.is_none() {
            // Ключ у «Места» (сундук): берётся действием «взять» рядом.
            let list = if k.by_hand { &mut chests } else { &mut keys };
            list.push(center(g, k.center));
        }
    }
    let mut q = w.query::<(&Lock, &signals::Door, &GlobalPlacement)>();
    let locks = q
        .iter(w)
        .filter(|(_, d, g)| !d.want && !g.hidden)
        .map(|(l, _, g)| center(g, l.center))
        .collect();
    let mut q = w.query::<(&signals::Exit, &GlobalPlacement, Option<&Name>)>();
    let exits = q
        .iter(w)
        .filter(|(_, g, _)| !g.hidden)
        .map(|(_, g, n)| {
            let c = g.affine.translation();
            (n.map_or("", |n| n.as_str()).to_owned(), [c.x, c.y])
        })
        .collect();
    BotSight {
        keys,
        chests,
        locks,
        exits,
        items,
    }
}

/// Ключи подбираются, запертые двери открываются ключом.
pub(super) fn keys_and_locks(
    mut commands: Commands,
    mut events: ResMut<Events>,
    mut players: Query<&mut Player>,
    keys: Keys,
    mut locks: Locks,
    scripts: Res<ScriptRes>,
    items: Res<super::live::Items>,
) {
    let step = events.step;
    // Оружие с начала уровня (Жн.16): `player.weapon` — строка таблицы предметов.
    for mut p in &mut players {
        if let Some(id) = p.arm.take() {
            match items.0.get(&id).and_then(|i| i.weapon) {
                Some(w) => p.take_weapon(&id, w),
                None => tracing::warn!("оружия «{id}» нет в таблице предметов"),
            }
        }
    }
    for (e, k, g, spot) in &keys {
        if g.hidden {
            continue;
        }
        let area = props::area_in(g, k.center, k.half);
        let found = if k.by_hand {
            // Взять у «Места» (Жн.5): в этом шаге нажали «взять» рядом.
            match spot.is_some_and(|s| s.take_now) {
                true => players.iter_mut().find(|p| p.controlled),
                false => None,
            }
        } else {
            players
                .iter_mut()
                .find(|p| p.body.bounds(&p.tuning).overlaps(&area))
        };
        if let Some(mut p) = found {
            if k.heal > 0 && p.health.hp >= p.health.max {
                // Здоровье полное: сердце лежит дальше, ещё пригодится.
                continue;
            }
            if spot.is_some_and(|s| s.stays) {
                // Сундук остаётся, взят только предмет из него.
                commands.entity(e).remove::<KeyItem>();
            } else {
                commands.entity(e).insert((Hidden, Dynamic));
            }
            let c = area.center();
            let at = [c[0] as f32, c[1] as f32];
            if k.heal > 0 {
                p.health.hp = (p.health.hp + k.heal).min(p.health.max);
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
                continue;
            }
            if k.coin {
                events.list.push_back((step, GameEvent::Pickup { at }));
                continue;
            }
            if let Some(name) = &k.remember {
                reyvec_script::lock_progress(scripts.scripts.progress()).set(
                    reyvec_script::Layer::Game,
                    name,
                    reyvec_script::Value::Bool(true),
                );
            } else if let Some(id) = &k.item {
                let mut memory = reyvec_script::lock_progress(scripts.scripts.progress());
                let key = reyvec_data::items::memory_key(id);
                if let Err(e) = memory.add(reyvec_script::Layer::Game, &key, 1.0) {
                    tracing::warn!("{e}");
                }
                if let Some(w) = items.0.get(&**id).and_then(|i| i.weapon) {
                    p.take_weapon(id, w);
                }
                if let Some(ability) = items.0.get(&**id).map(|i| i.ability.as_str())
                    && let Some(ability) = reyvec_script::progress::ability_id(ability)
                {
                    // Уже открыто — находка поднимает уровень (Жн.3).
                    memory.upgrade_ability(ability);
                }
            } else {
                p.keys += 1;
            }
            // Звон и блёстки, но не монета (`Pickup` считается в монеты).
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
    }
    for (l, mut door, g) in &mut locks {
        if door.want || g.hidden {
            continue;
        }
        let half = [l.half[0] + LOCK_REACH, l.half[1] + LOCK_REACH];
        let area = props::area_in(g, l.center, half);
        if let Some(mut p) = players
            .iter_mut()
            .find(|p| p.keys > 0 && p.body.bounds(&p.tuning).overlaps(&area))
        {
            p.keys -= 1;
            door.want = true;
            let c = area.center();
            events.list.push_back((
                step,
                GameEvent::Cue {
                    at: [c[0] as f32, c[1] as f32],
                    cue: crate::Cue::Metal,
                    power: 0.6,
                    dir: 0.0,
                    sound: true,
                    burst: false,
                },
            ));
        }
    }
}

/// Шаг падающих платформ.
pub(super) fn crumble(
    mut commands: Commands,
    players: Query<&Player>,
    solids: Query<(Entity, Option<&ChildOf>), With<Solid>>,
    mut items: Query<(Entity, &mut Crumble, &mut Placement, Has<Hidden>), Without<Player>>,
    combat: Res<Combat>,
    mut events: ResMut<Events>,
) {
    if items.is_empty() || combat.hit_stop > 0.0 {
        return;
    }
    let dt = crate::STEP.as_secs_f64();
    // На чьём твёрдом стоят герои: предмет-хозяин опоры.
    let grounds: Vec<u64> = players.iter().filter_map(|p| p.body.ground()).collect();
    let stood: Vec<Entity> = solids
        .iter()
        .filter(|(e, _)| grounds.contains(&e.to_bits()))
        .map(|(e, parent)| parent.map_or(e, |p| p.parent()))
        .collect();
    let step = events.step;
    for (e, mut c, mut place, hidden) in &mut items {
        let c = &mut *c;
        let was = c.state;
        c.state = match c.state {
            // Спрятанная на месте (сохранение, сделанное, пока её не было) — ждёт `back`.
            CrumbleState::Still if hidden => CrumbleState::Gone(0.0),
            CrumbleState::Still if stood.contains(&e) => CrumbleState::Shaking(0.0),
            CrumbleState::Still => CrumbleState::Still,
            CrumbleState::Shaking(t) if t + dt >= c.after => CrumbleState::Falling {
                t: 0.0,
                vy: 0.0,
                dy: 0.0,
            },
            CrumbleState::Shaking(t) => CrumbleState::Shaking(t + dt),
            CrumbleState::Falling { t, .. } if t + dt >= FALL_TIME => {
                commands.entity(e).insert((Hidden, Dynamic));
                CrumbleState::Gone(0.0)
            }
            CrumbleState::Falling { t, vy, dy } => {
                let vy = vy + FALL_G * dt;
                CrumbleState::Falling {
                    t: t + dt,
                    vy,
                    dy: dy + vy * dt,
                }
            }
            CrumbleState::Gone(t) if t + dt >= c.back => {
                commands.entity(e).remove::<Hidden>();
                CrumbleState::Still
            }
            CrumbleState::Gone(t) => CrumbleState::Gone(t + dt),
        };
        // Звук доски (Дм.8з): скрипнула под героем, треснула и падает.
        let crack = match (was, c.state) {
            (CrumbleState::Still, CrumbleState::Shaking(_)) => Some((0.35, false)),
            (CrumbleState::Shaking(_), CrumbleState::Falling { .. }) => Some((0.8, true)),
            _ => None,
        };
        if let Some((power, burst)) = crack {
            events.list.push_back((
                step,
                GameEvent::Cue {
                    at: [c.base[0] as f32, c.base[1] as f32],
                    cue: crate::Cue::Wood,
                    power,
                    dir: 0.0,
                    sound: true,
                    burst,
                },
            ));
        }
        place.at = match c.state {
            CrumbleState::Shaking(t) => [c.base[0] + (t * SHAKE_RATE).sin() * SHAKE, c.base[1]],
            CrumbleState::Falling { dy, .. } => [c.base[0], c.base[1] - dy],
            _ => c.base,
        };
    }
}

/// Батут (Дм.8ц): кто встал на него сверху, взлетает на `height`.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Spring {
    pub(super) center: [f64; 2],
    pub(super) half: [f64; 2],
    pub(super) height: f64,
}

/// Батуты подбрасывают героев, стоящих на них (после шага героя: стоит — значит,
/// приземлился или пришёл на батут на этом шаге).
pub(super) fn springs(
    mut events: ResMut<Events>,
    mut players: Query<&mut Player>,
    springs: Query<(&Spring, &GlobalPlacement), Without<Hidden>>,
) {
    let step = events.step;
    for (s, g) in &springs {
        if g.hidden {
            continue;
        }
        let area = props::area_in(g, s.center, s.half);
        for mut p in &mut players {
            let b = p.body.bounds(&p.tuning);
            let on_top = p.body.on_ground
                && (b.min[1] - area.max[1]).abs() < 0.03
                && b.max[0] > area.min[0]
                && b.min[0] < area.max[0];
            if !on_top {
                continue;
            }
            let tuning = p.tuning;
            p.body.launch(&tuning, s.height);
            let at = [((b.min[0] + b.max[0]) * 0.5) as f32, b.min[1] as f32];
            events.list.push_back((
                step,
                GameEvent::Cue {
                    at,
                    cue: crate::Cue::Jump,
                    power: 1.0,
                    dir: 0.0,
                    sound: true,
                    burst: true,
                },
            ));
        }
    }
}

/// Преграда (Жн.4): стоит, пока условие не выполнено.
#[derive(Component, Clone, Debug)]
pub(super) struct Barrier {
    pub(super) cond: std::sync::Arc<str>,
    /// Ошибку условия уже написали в журнал.
    pub(super) warned: bool,
}

/// Через сколько шагов логики преграды снова смотрят на свои условия.
const BARRIER_STEPS: u32 = 10;

/// Проверка условий преград: свой Luau (условия сюжета), раз в [`BARRIER_STEPS`] шагов.
#[derive(Resource)]
pub(super) struct BarrierCheck {
    conditions: std::sync::Mutex<reyvec_story::cond::Conditions>,
    until: u32,
}

impl Default for BarrierCheck {
    fn default() -> Self {
        Self {
            conditions: std::sync::Mutex::new(reyvec_story::cond::Conditions::new()),
            until: 0,
        }
    }
}

/// Преграды, чьё условие выполнилось, пропадают (как спрятанный провод) со звоном.
pub(super) fn barriers(
    mut commands: Commands,
    check: Option<ResMut<BarrierCheck>>,
    mut events: ResMut<Events>,
    scripts: Res<ScriptRes>,
    mut list: Query<(Entity, &mut Barrier, &GlobalPlacement), Without<Hidden>>,
) {
    let Some(mut check) = check else {
        return;
    };
    if check.until > 0 {
        check.until -= 1;
        return;
    }
    check.until = BARRIER_STEPS;
    if list.is_empty() {
        return;
    }
    // Сюжет (переменные, задания) и память игры — как у условий диалогов.
    let mut state = scripts
        .scripts
        .story()
        .map(|s| reyvec_script::lock_story(s).state.clone())
        .unwrap_or_default();
    state
        .game
        .clone_from(&reyvec_script::lock_progress(scripts.scripts.progress()).game);
    let mut conditions = check.conditions.lock().unwrap_or_else(|e| e.into_inner());
    let step = events.step;
    for (e, mut b, g) in &mut list {
        match conditions.eval(&b.cond, &state) {
            Ok(true) => {
                commands.entity(e).insert((Hidden, Dynamic));
                let c = g.affine * reyvec_vector::Point::new(0.0, 0.0);
                let at = [c.x as f32, c.y as f32];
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
            Ok(false) => {}
            Err(err) if !b.warned => {
                b.warned = true;
                tracing::warn!("преграда «{}»: {err}", b.cond);
            }
            Err(_) => {}
        }
    }
}
