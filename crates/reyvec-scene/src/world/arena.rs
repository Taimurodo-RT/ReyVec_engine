//! Арена (Жн.17): бой в закрытой комнате. Деталь `arena` у предмета: прямоугольник
//! `size` вокруг его места. Герой вошёл — встают двери (`doors`, спрятанные предметы
//! показываются), выходит первая волна врагов (`waves`: имена предметов с `target`).
//! Пока враги волны ждут, они «разбиты» (не видны, не бьют, их не бьют); все враги
//! волны разбиты — выходит следующая. Последняя побеждена — двери прячутся, видны
//! награды (`reward`). С `pick: true` награда одна на выбор: взял одну (предмет
//! спрятался) — остальные пропадают. Герой погиб и появился снова вне арены — арена
//! начинается заново: двери открыты, враги ждут.

use super::*;

/// Что делает арена сейчас.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArenaState {
    /// Враги ещё не спрятаны (первый шаг).
    Init,
    /// Ждёт героя.
    Waiting,
    /// Идёт волна с этим номером.
    Wave(usize),
    /// Победа: награды видны.
    Won,
    /// Награда выбрана.
    Picked,
}

/// Арена в мире.
#[derive(Component, Clone, Debug)]
pub(super) struct Arena {
    pub(super) half: [f64; 2],
    pub(super) waves: Vec<Vec<String>>,
    pub(super) doors: Vec<String>,
    pub(super) reward: Vec<String>,
    pub(super) pick: bool,
    pub(super) state: ArenaState,
}

impl Arena {
    pub(super) fn of(d: &crate::ArenaDesc) -> Self {
        Self {
            half: [d.size.0 * 0.5, d.size.1 * 0.5],
            waves: d.waves.clone(),
            doors: d.doors.clone(),
            reward: d.reward.clone(),
            pick: d.pick,
            state: ArenaState::Init,
        }
    }
}

type Named<'a> = (
    Entity,
    &'a Name,
    Option<&'a mut Target>,
    &'a GlobalPlacement,
);

/// Шаг арен.
pub(super) fn arenas(
    mut commands: Commands,
    mut arenas: Query<(&mut Arena, &GlobalPlacement)>,
    players: Query<&Player>,
    mut named: Query<Named, Without<Arena>>,
    mut events: ResMut<Events>,
) {
    if arenas.is_empty() {
        return;
    }
    let step = events.step;
    let hero = players
        .iter()
        .find(|p| p.controlled)
        .map(|p| p.body.bounds(&p.tuning));
    for (mut a, g) in &mut arenas {
        let show = |commands: &mut Commands,
                    named: &Query<Named, Without<Arena>>,
                    names: &[String],
                    on: bool| {
            for (e, n, _, _) in named.iter() {
                if names.iter().any(|x| x == n.as_str()) {
                    if on {
                        commands.entity(e).remove::<Hidden>();
                    } else {
                        commands.entity(e).insert((Hidden, Dynamic));
                    }
                }
            }
        };
        let wave = |named: &mut Query<Named, Without<Arena>>, i: usize, out: bool| {
            let Some(names) = a.waves.get(i) else {
                return;
            };
            for (_, n, t, _) in named.iter_mut() {
                if let Some(mut t) = t
                    && names.iter().any(|x| x == n.as_str())
                {
                    let d = &mut t.dummy;
                    d.respawn = 0.0;
                    if out {
                        d.broken = 0.0;
                        d.hp = d.max_hp;
                        d.body = reyvec_game::controller::Body::new(d.spawn);
                        d.moved = [0.0, 0.0];
                    } else {
                        d.broken = 1.0;
                    }
                }
            }
        };
        match a.state {
            ArenaState::Init => {
                for i in 0..a.waves.len() {
                    wave(&mut named, i, false);
                }
                a.state = ArenaState::Waiting;
            }
            ArenaState::Waiting => {
                let c = g.affine.translation();
                let area = Aabb::around([c.x, c.y], [a.half[0] * g.scale, a.half[1] * g.scale]);
                // Входит целиком: двери не встают на героя в проёме.
                if hero.is_some_and(|h| {
                    h.min[0] >= area.min[0]
                        && h.max[0] <= area.max[0]
                        && h.min[1] >= area.min[1]
                        && h.max[1] <= area.max[1]
                }) {
                    show(&mut commands, &named, &a.doors, true);
                    wave(&mut named, 0, true);
                    a.state = ArenaState::Wave(0);
                    cue(&mut events, step, [c.x, c.y], crate::Cue::Puff);
                }
            }
            ArenaState::Wave(_)
                if !hero.is_some_and(|h| {
                    let c = g.affine.translation();
                    let half = [a.half[0] * g.scale, a.half[1] * g.scale];
                    h.overlaps(&Aabb::around([c.x, c.y], half))
                }) =>
            {
                show(&mut commands, &named, &a.doors, false);
                for i in 0..a.waves.len() {
                    wave(&mut named, i, false);
                }
                a.state = ArenaState::Waiting;
            }
            ArenaState::Wave(i) => {
                let names = a.waves.get(i).cloned().unwrap_or_default();
                let left = named
                    .iter()
                    .filter(|(_, n, t, _)| {
                        t.as_ref().is_some_and(|t| t.dummy.alive())
                            && names.iter().any(|x| x == n.as_str())
                    })
                    .count();
                if left == 0 {
                    if i + 1 < a.waves.len() {
                        wave(&mut named, i + 1, true);
                        a.state = ArenaState::Wave(i + 1);
                    } else {
                        show(&mut commands, &named, &a.doors, false);
                        show(&mut commands, &named, &a.reward, true);
                        a.state = ArenaState::Won;
                        let c = g.affine.translation();
                        cue(&mut events, step, [c.x, c.y], crate::Cue::Pickup);
                    }
                }
            }
            ArenaState::Won if a.pick => {
                // Награды уже видны (шаг назад показали): одну взяли — прочих нет.
                let taken = named
                    .iter()
                    .any(|(_, n, _, g)| g.hidden && a.reward.iter().any(|x| x == n.as_str()));
                if taken {
                    show(&mut commands, &named, &a.reward, false);
                    a.state = ArenaState::Picked;
                }
            }
            ArenaState::Won | ArenaState::Picked => {}
        }
    }
}

fn cue(events: &mut Events, step: u64, at: [f64; 2], cue: crate::Cue) {
    events.list.push_back((
        step,
        GameEvent::Cue {
            at: [at[0] as f32, at[1] as f32],
            cue,
            power: 1.0,
            dir: 0.0,
            sound: true,
            burst: true,
        },
    ));
}
