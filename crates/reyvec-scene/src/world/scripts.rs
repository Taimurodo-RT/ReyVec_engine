//! Скрипты (6.9) и сюжет (Сю.7) на шаге логики.

use super::*;

/// Ведёт начатый разговор сюжета (Сю.7): ответы игрока, паузы, карточки «Скрипт».
pub(super) fn drive_story(
    time: Res<SceneTime>,
    mut clock: ResMut<StoryClock>,
    mut res: ResMut<ScriptRes>,
) {
    let dt = (time.0 - clock.0).clamp(0.0, 0.25) as f32;
    clock.0 = time.0;
    res.scripts.story_step(dt);
}

/// Предметы со скриптами для шага: сущность, скрипт, место, мишень (враг) и зона.
type Actors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Scripted,
        &'static mut Placement,
        Option<&'static mut Target>,
        Option<&'static Zone>,
    ),
    Without<Player>,
>;

/// Скрипты (6.9): на каждом шаге логики каждый предмет со скриптом решает, что делать.
/// Раз в [`SCRIPT_CHECK_STEPS`] шагов изменённые файлы перечитываются.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_scripts(
    time: Res<SceneTime>,
    mut combat: ResMut<Combat>,
    mut res: ResMut<ScriptRes>,
    mut events: ResMut<Events>,
    mut logic: ResMut<Logic>,
    mut players: Query<&mut Player>,
    mut actors: Actors,
    input: Res<GameInput>,
    settings: Res<Settings>,
    solids: Res<Solids>,
) {
    if actors.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    let res = &mut *res;
    res.until_check = res.until_check.saturating_sub(1);
    if res.until_check == 0 {
        res.until_check = SCRIPT_CHECK_STEPS;
        res.scripts.reload_changed();
    }
    if combat.hit_stop > 0.0 {
        // Стоп-кадр: скрипты тоже ждут.
        return;
    }
    // Ввод игрока для `input.*` (9.13в): свои действия по номеру, встроенные по имени.
    {
        let frame = input.0;
        let own = settings.actions.len();
        let names = &settings.action_names;
        let pick = |game: &dyn Fn(usize) -> bool, built: &dyn Fn(Action) -> bool| {
            names
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    if *i < own {
                        game(*i)
                    } else {
                        built(Action::ALL[*i - own])
                    }
                })
                .map(|(_, n)| n.clone())
                .collect::<Vec<_>>()
        };
        let held = pick(&|i| frame.game_held(i), &|a| frame.held(a));
        let pressed = pick(&|i| frame.game_pressed(i), &|a| frame.pressed(a));
        let mut view = res.scripts.view().lock().unwrap_or_else(|e| e.into_inner());
        view.input = reyvec_script::InputView {
            actions: names.clone(),
            held,
            pressed,
        };
    }
    // Скрипты видят управляемого героя (9.13б).
    let (hero, hero_box) = match players.iter().max_by_key(|p| p.controlled) {
        Some(p) => (
            reyvec_script::HeroIn {
                x: p.body.pos[0],
                y: p.body.pos[1],
                vx: p.body.vel[0],
                vy: p.body.vel[1],
                striking: p.fighter.striking(),
                ..reyvec_script::HeroIn::default()
            },
            Some(p.body.bounds(&p.tuning)),
        ),
        None => (reyvec_script::HeroIn::default(), None),
    };
    let step = events.step;
    // Сигналы скриптам (провода `do: Signal` и `scene.signal`), по получателю.
    let mut signals: std::collections::HashMap<Entity, Vec<(String, String)>> =
        std::collections::HashMap::new();
    for (e, name, from) in std::mem::take(&mut logic.to_scripts) {
        signals.entry(e).or_default().push((name, from));
    }
    // Кто ранил героя на этом шаге: урон и откуда (Дм.3).
    let mut hurts: Vec<(u32, f64)> = Vec::new();
    // Твёрдое уровня для обрывов (Дм.2): собирается, только если есть враги.
    let mut level: Option<Space> = None;
    // Неподвижные опоры для пути по платформам (Дм.2).
    let still: Vec<reyvec_game::Collider> = solids
        .0
        .iter()
        .zip(&solids.1)
        .filter(|(_, moving)| !**moving)
        .map(|(c, _)| *c)
        .collect();
    for (entity, mut s, mut place, target, zone) in &mut actors {
        let s = &mut *s;
        let (pos, vel, on_ground, wall, hp, alive, face) = match &target {
            Some(t) => {
                let b = &t.dummy.body;
                (
                    b.pos,
                    b.vel,
                    b.on_ground,
                    b.wall,
                    t.dummy.hp,
                    t.dummy.alive(),
                    if b.facing < 0.0 { -1.0 } else { 1.0 },
                )
            }
            None => (
                place.at,
                [0.0, 0.0],
                false,
                0.0,
                0,
                true,
                if place.flip { -1.0 } else { 1.0 },
            ),
        };
        let edge = match &target {
            Some(t) if t.dummy.body.on_ground => {
                let level = level.get_or_insert_with(|| super::play::solid_space(&solids));
                edge_at(level, &t.dummy.body, &t.dummy.tuning)
            }
            _ => 0.0,
        };
        let bounds = Aabb::around(pos, [s.touch[0] * 0.5, s.touch[1] * 0.5]);
        let touching = alive && hero_box.is_some_and(|h| h.overlaps(&bounds));
        // События (9.10): обработчики скрипта до его update.
        let mut happened = Vec::new();
        if touching && !s.touching {
            happened.push(reyvec_script::ScriptEvent::Touch);
        }
        s.touching = touching;
        if let Some(z) = zone {
            let inside = !z.inside.is_empty();
            if inside != s.inside {
                happened.push(if inside {
                    reyvec_script::ScriptEvent::Enter
                } else {
                    reyvec_script::ScriptEvent::Leave
                });
            }
            s.inside = inside;
        }
        for (name, from) in signals.remove(&entity).unwrap_or_default() {
            happened.push(reyvec_script::ScriptEvent::Signal { name, from });
        }
        let input = reyvec_script::ActorIn {
            x: pos[0],
            y: pos[1],
            vx: vel[0],
            vy: vel[1],
            on_ground,
            wall,
            edge,
            arrived: s.walker.going == reyvec_game::nav::Going::Arrived,
            no_path: s.walker.going == reyvec_game::nav::Going::NoPath,
            face,
            hp,
            alive,
            touching,
            time: time.0,
            ..reyvec_script::ActorIn::default()
        };
        let out = res.scripts.step_object(
            &s.actors,
            &happened,
            &input,
            &hero,
            crate::STEP.as_secs_f64(),
        );
        match target {
            Some(mut t) => {
                t.dummy.intent.x = out.move_x;
                t.dummy.intent.jump_pressed |= out.jump;
                // Путь по платформам (Дм.2): бег и прыжки решает ходок.
                match out.go {
                    Some(goal) => {
                        let agent = reyvec_game::nav::Agent::of(&t.dummy.tuning);
                        let map = reyvec_game::nav::NavMap::build(&still, &agent);
                        let b = &t.dummy.body;
                        let steer = s.walker.steer(&map, &agent, b.pos, b.on_ground, goal);
                        t.dummy.intent.x = steer.move_x;
                        t.dummy.intent.jump_pressed |= steer.jump;
                    }
                    None => s.walker = Default::default(),
                }
                // Прыжок врага всегда в полную высоту.
                t.dummy.intent.jump_held = true;
                // Летун (Дм.3): вверх-вниз.
                t.dummy.fly_y = out.move_y;
                if let Some(f) = out.face {
                    t.dummy.body.facing = f;
                }
            }
            None => {
                if let (Some(x), Some(y)) = (out.x, out.y) {
                    place.at = [x, y];
                }
                place.opacity = if out.hidden { 0.0 } else { s.opacity };
                if let Some(f) = out.face {
                    place.flip = f < 0.0;
                }
            }
        }
        // Ранить героя (Дм.3, `me.hurt_hero`): отброс от предмета.
        if out.hurt_hero > 0 && alive {
            hurts.push((out.hurt_hero, pos[0]));
        }
        if out.collected && !s.collected {
            events.list.push_back((
                step,
                GameEvent::Pickup {
                    at: [pos[0] as f32, pos[1] as f32],
                },
            ));
        }
        s.collected = out.collected;
    }
    if let Some(mut p) = players.iter_mut().max_by_key(|p| p.controlled) {
        for (amount, from) in hurts {
            super::play::hurt_hero(&mut p, amount, from, step, &mut events, &mut combat);
        }
    }
    // Сглаженное время скриптов за шаг (9.20): видно на панели.
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    res.step_ms = if res.step_ms == 0.0 {
        ms
    } else {
        res.step_ms * 0.95 + ms * 0.05
    };
}

/// Насколько вперёд от бока смотреть, нет ли обрыва, в долях ширины тела.
const EDGE_LOOK: f64 = 0.5;

/// Обрыв у ног стоящего тела (Дм.2, `me.edge`): под точкой чуть впереди бока нет опоры
/// ближе роста тела вниз. -1 слева, 1 справа, 0 нет; с обеих сторон — куда идёт (или
/// смотрит, если стоит).
pub(super) fn edge_at(level: &Space, body: &Body, tuning: &Tuning) -> f64 {
    let [hw, hh] = tuning.half();
    let feet = body.pos[1] - hh;
    let reach = hw * (1.0 + 2.0 * EDGE_LOOK);
    let filter = reyvec_game::Filter {
        platforms: true,
        slopes: true,
        ..Default::default()
    };
    // Луч от высоты чуть выше ног: ступенька вверх — не обрыв.
    let from = feet + hh;
    let drop = |dir: f64| {
        level
            .ray_down([body.pos[0] + dir * reach, from], hh + 2.0 * hh, &filter)
            .is_none()
    };
    match (drop(-1.0), drop(1.0)) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        (true, true) => {
            if body.vel[0].abs() > 1e-6 {
                body.vel[0].signum()
            } else {
                body.facing.signum()
            }
        }
        (false, false) => 0.0,
    }
}
