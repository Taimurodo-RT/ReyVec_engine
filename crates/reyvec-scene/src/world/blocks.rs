//! Предметы, которые двигает игрок (Жн.7).
//!
//! - `block: (...)` — [`Block`]: ящик по клеткам. Управляемый герой стоит на земле,
//!   упирается в твёрдое ящика и держит направление [`Block::push`] секунд — ящик едет на
//!   одну клетку, если она свободна от твёрдого уровня и других ящиков. Под ящиком пусто —
//!   он падает по клеткам. Плиты (`button: (mode: Plate)`) ящик нажимает, как тело физики.
//!   Ход ящика всегда ровно клетка: решение задачки повторяется шаг в шаг.
//! - `block: (mouse: true)` — тот же ящик берётся кнопкой мыши ([`BlockMouse`]): мышь ушла
//!   от его середины дальше полклетки вбок — ящик едет на клетку туда, если свободно.
//! - `spot: (turn: 90)` — [`Turning`]: действие места поворачивает предмет (рычаг,
//!   вентиль, зеркало) плавно за [`TURN_TIME`] секунд.
//!
//! Толкать, тянуть волоком, поднимать и бросать тела физики (`body`) герой умел и раньше
//! (9.2, 9.6в), мышь берёт их тоже (`Pointer`); здесь — то, что по клеткам.

use super::*;
use crate::BlockDesc;

/// Насколько близко герой должен стоять к ящику, чтобы толкать.
const REACH: f64 = 0.03;
/// Запас при проверке клетки: соседнее твёрдое, которого ящик только касается, не мешает.
const GAP: f64 = 0.01;
/// За сколько секунд поворачивается предмет места.
pub(super) const TURN_TIME: f64 = 0.25;
/// Падение — быстрее, чем толчок.
const FALL_SPEEDUP: f64 = 0.5;
/// Ниже этого ящик пропадает: упал за уровень.
const LOST_BELOW: f64 = -60.0;

/// Мышь для ящиков (Жн.7): где она в сцене, зажата ли, какой ящик держит.
#[derive(Resource, Default, Debug)]
pub(crate) struct BlockMouse {
    pub(crate) at: [f64; 2],
    pub(crate) held: bool,
    was_held: bool,
    grabbed: Option<Entity>,
}

/// Ящик по клеткам.
#[derive(Component, Clone, Debug)]
pub(crate) struct Block {
    pub(super) desc: BlockDesc,
    /// Сколько уже упираются (секунды) и в какую сторону.
    pub(super) pushed: (f64, f64),
    /// Едет: откуда, куда (место в файле, `Placement::at`), сколько проехал (0–1), за
    /// сколько секунд.
    pub(super) slide: Option<Slide>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Slide {
    pub(super) from: [f64; 2],
    pub(super) to: [f64; 2],
    pub(super) t: f64,
    pub(super) time: f64,
}

impl Block {
    pub(super) fn of(desc: BlockDesc) -> Self {
        Self {
            desc,
            pushed: (0.0, 0.0),
            slide: None,
        }
    }

    /// Куда ящик придёт: конец хода или где стоит.
    pub(super) fn rest(&self, place: &Placement) -> [f64; 2] {
        self.slide.map_or(place.at, |s| s.to)
    }
}

/// Предмет места поворачивается: осталось градусов и скорость, градусов в секунду.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Turning {
    pub(super) left: f64,
    pub(super) speed: f64,
}

/// Повернуть предмет ещё на `degrees`.
pub(super) fn turn(world: &mut World, e: Entity, degrees: f64) {
    let speed = degrees.abs() / TURN_TIME;
    let mut ent = world.entity_mut(e);
    let left = ent.get::<Turning>().map_or(0.0, |t| t.left) + degrees;
    ent.insert((Turning { left, speed }, Dynamic));
}

pub(super) fn turns(
    mut commands: Commands,
    mut list: Query<(Entity, &mut Turning, &mut Placement)>,
    combat: Res<Combat>,
) {
    if combat.hit_stop > 0.0 {
        return;
    }
    let dt = crate::STEP.as_secs_f64();
    for (e, mut t, mut place) in &mut list {
        let d = t.left.signum() * (t.speed * dt).min(t.left.abs());
        place.angle += d;
        t.left -= d;
        if t.left.abs() < 1e-9 {
            commands.entity(e).remove::<Turning>();
        }
    }
}

/// Прямоугольник твёрдого ящика в мире: всё твёрдое его самого и его детей.
fn block_box(solids: &Solids, owners: &[(u64, Entity)], me: Entity) -> Option<Aabb> {
    let mut out: Option<Aabb> = None;
    for s in &solids.2 {
        if owners.iter().any(|&(id, o)| id == s.id && o == me) {
            out = Some(out.map_or(s.aabb, |a| Aabb {
                min: [a.min[0].min(s.aabb.min[0]), a.min[1].min(s.aabb.min[1])],
                max: [a.max[0].max(s.aabb.max[0]), a.max[1].max(s.aabb.max[1])],
            }));
        }
    }
    out
}

fn shrink(a: Aabb, by: f64) -> Aabb {
    Aabb {
        min: [a.min[0] + by, a.min[1] + by],
        max: [a.max[0] - by, a.max[1] - by],
    }
}

fn shifted(a: Aabb, d: [f64; 2]) -> Aabb {
    Aabb {
        min: [a.min[0] + d[0], a.min[1] + d[1]],
        max: [a.max[0] + d[0], a.max[1] + d[1]],
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn blocks(
    mut commands: Commands,
    players: Query<&Player>,
    input: Res<GameInput>,
    solids: Res<Solids>,
    owners_q: Query<(Entity, Option<&ChildOf>), With<Solid>>,
    mut list: Query<(Entity, &mut Block, &mut Placement, &GlobalPlacement), Without<Hidden>>,
    combat: Res<Combat>,
    mut events: ResMut<Events>,
    mut moved: ResMut<super::puzzle::MoveMark>,
    mut mouse: ResMut<BlockMouse>,
) {
    if list.is_empty() || combat.hit_stop > 0.0 {
        return;
    }
    // Мышь (Жн.7): нажали над ящиком с `mouse` — взяли его, отпустили — отпустили.
    let pressed = mouse.held && !mouse.was_held;
    mouse.was_held = mouse.held;
    if !mouse.held {
        mouse.grabbed = None;
    }
    let dt = crate::STEP.as_secs_f64();
    // Чьё твёрдое: сущность с `Solid` или её родитель.
    let owners: Vec<(u64, Entity)> = owners_q
        .iter()
        .map(|(e, parent)| (e.to_bits(), parent.map_or(e, |p| p.parent())))
        .collect();
    let block_ids: Vec<Entity> = list.iter().map(|(e, ..)| e).collect();
    // Где ящики будут: место, куда едут. Свободная клетка — без них и без уровня.
    let mut taken: Vec<(Entity, Aabb)> = list
        .iter()
        .filter_map(|(e, b, place, g)| {
            let now = block_box(&solids, &owners, e)?;
            let rest = b.rest(place);
            let d = [
                (rest[0] - place.at[0]) * g.scale,
                (rest[1] - place.at[1]) * g.scale,
            ];
            Some((e, shifted(now, d)))
        })
        .collect();
    let hero = players
        .iter()
        .find(|p| p.controlled)
        .map(|p| (p.body.bounds(&p.tuning), p.body.on_ground));
    let input = input.0;
    let dir = match (input.held(Action::Right), input.held(Action::Left)) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    };
    let step_no = events.step;
    for (e, mut b, mut place, g) in &mut list {
        let b = &mut *b;
        if let Some(mut s) = b.slide {
            s.t = (s.t + dt / s.time.max(1e-6)).min(1.0);
            let k = s.t;
            place.at = [
                s.from[0] + (s.to[0] - s.from[0]) * k,
                s.from[1] + (s.to[1] - s.from[1]) * k,
            ];
            b.slide = (s.t < 1.0).then_some(s);
            if s.t >= 1.0 {
                place.at = s.to;
            }
            continue;
        }
        let Some(me) = block_box(&solids, &owners, e) else {
            continue;
        };
        if me.max[1] < LOST_BELOW {
            commands.entity(e).insert((Hidden, Dynamic));
            continue;
        }
        if pressed
            && b.desc.mouse
            && (me.min[0]..=me.max[0]).contains(&mouse.at[0])
            && (me.min[1]..=me.max[1]).contains(&mouse.at[1])
        {
            mouse.grabbed = Some(e);
        }
        let width = me.max[0] - me.min[0];
        let height = me.max[1] - me.min[1];
        let step = if b.desc.step > 0.0 {
            b.desc.step * g.scale
        } else {
            width
        };
        let free = |at: Aabb, taken: &[(Entity, Aabb)]| {
            let probe = shrink(at, GAP);
            !solids.2.iter().any(|s| {
                s.aabb.overlaps(&probe)
                    && !owners
                        .iter()
                        .any(|&(id, o)| id == s.id && (o == e || block_ids.contains(&o)))
            }) && !taken.iter().any(|(o, a)| *o != e && a.overlaps(&probe))
        };
        // Падение: под ящиком пусто — вниз на клетку или до опоры, что ближе.
        let fall_by = if b.desc.step > 0.0 { step } else { height };
        let drop = if b.desc.fall {
            fall_room(&solids, &owners, &block_ids, &taken, e, me, fall_by)
        } else {
            0.0
        };
        if drop > GAP {
            b.pushed = (0.0, 0.0);
            let time = b.desc.time * FALL_SPEEDUP * (drop / fall_by).sqrt();
            start(b, &mut place, g, [0.0, -drop], time);
            mark(&mut taken, e, shifted(me, [0.0, -drop]));
            continue;
        }
        // Ведут мышью: дальше полклетки от середины — клетка в ту сторону.
        if mouse.grabbed == Some(e) {
            let off = mouse.at[0] - me.center()[0];
            if off.abs() > step * 0.5 {
                let d = off.signum() * step;
                let to = shifted(me, [d, 0.0]);
                if free(to, &taken) {
                    start(b, &mut place, g, [d, 0.0], b.desc.time);
                    moved.0 = true;
                    mark(&mut taken, e, to);
                }
            }
            b.pushed = (0.0, 0.0);
            continue;
        }
        // Толчок: герой на земле, вплотную сбоку, по высоте рядом с ящиком.
        let beside = |h: &Aabb, side: f64, reach: f64| {
            h.min[1] < me.max[1] - REACH
                && h.max[1] > me.min[1] + REACH
                && if side > 0.0 {
                    (h.max[0] - me.min[0]).abs() < reach
                } else {
                    (me.max[0] - h.min[0]).abs() < reach
                }
        };
        let pushing =
            hero.is_some_and(|(h, ground)| ground && dir != 0.0 && beside(&h, dir, REACH));
        // Тянуть (Жн.7): «взять» зажата, ящик за спиной, герой идёт от него — ящик едет
        // следом на клетку сразу. Пока ящик ехал, герой мог чуть уйти: до полклетки — ещё
        // «рядом», и ящик едет дальше.
        let pulling = !pushing
            && input.held(Action::Grab)
            && hero.is_some_and(|(h, ground)| {
                ground && dir != 0.0 && beside(&h, -dir, (step * 0.5).max(REACH))
            });
        if pulling {
            b.pushed = (0.0, 0.0);
            let to = shifted(me, [dir * step, 0.0]);
            if free(to, &taken) {
                start(b, &mut place, g, [dir * step, 0.0], b.desc.time);
                moved.0 = true;
                mark(&mut taken, e, to);
            }
            continue;
        }
        if !pushing {
            b.pushed = (0.0, 0.0);
            continue;
        }
        b.pushed = if b.pushed.1 == dir {
            (b.pushed.0 + dt, dir)
        } else {
            (dt, dir)
        };
        if b.pushed.0 < b.desc.push {
            continue;
        }
        b.pushed = (0.0, 0.0);
        let to = shifted(me, [dir * step, 0.0]);
        if !free(to, &taken) {
            continue;
        }
        start(b, &mut place, g, [dir * step, 0.0], b.desc.time);
        // Толчок — ход задачки (Жн.11).
        moved.0 = true;
        mark(&mut taken, e, to);
        let c = me.center();
        events.list.push_back((
            step_no,
            GameEvent::Cue {
                at: [c[0] as f32, me.min[1] as f32],
                cue: crate::Cue::Wood,
                power: 0.4,
                dir: dir as f32,
                sound: true,
                burst: false,
            },
        ));
    }
}

/// Насколько ящик `me` может упасть, не больше `most`: до верха ближайшего твёрдого
/// или ящика под ним.
fn fall_room(
    solids: &Solids,
    owners: &[(u64, Entity)],
    block_ids: &[Entity],
    taken: &[(Entity, Aabb)],
    e: Entity,
    me: Aabb,
    most: f64,
) -> f64 {
    let column = Aabb {
        min: [me.min[0] + GAP, me.min[1] - most],
        max: [me.max[0] - GAP, me.min[1] + GAP],
    };
    let mine = |id: u64| {
        owners
            .iter()
            .any(|&(i, o)| i == id && (o == e || block_ids.contains(&o)))
    };
    let tops = solids
        .2
        .iter()
        .filter(|s| !mine(s.id) && s.aabb.overlaps(&column))
        .map(|s| s.aabb.max[1])
        .chain(
            taken
                .iter()
                .filter(|(o, a)| *o != e && a.overlaps(&column))
                .map(|(_, a)| a.max[1]),
        );
    let top = tops.fold(f64::NEG_INFINITY, f64::max);
    (me.min[1] - top).clamp(0.0, most)
}

/// Ход на `d` (в мире) за `time` секунд.
fn start(b: &mut Block, place: &mut Placement, g: &GlobalPlacement, d: [f64; 2], time: f64) {
    let s = g.scale.max(1e-9);
    b.slide = Some(Slide {
        from: place.at,
        to: [place.at[0] + d[0] / s, place.at[1] + d[1] / s],
        t: 0.0,
        time,
    });
}

fn mark(taken: &mut [(Entity, Aabb)], e: Entity, at: Aabb) {
    if let Some(t) = taken.iter_mut().find(|(o, _)| *o == e) {
        t.1 = at;
    }
}
