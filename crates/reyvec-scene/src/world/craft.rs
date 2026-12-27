//! Варка по рецептам в игре (Иг.4, `docs/roadmap/posle-fabriki.md`): предмет с деталью
//! `craft: (station: "печь")` — «Место» «варить». Герой нажал «взять» у печи — печь
//! берёт первый рецепт таблицы `recepty` с этой станцией, для которого всего хватает
//! в памяти игры (`item.<имя>`), тратит входы и через `vremya` секунд кладёт результат
//! туда же. Чего не хватает, пишется у печи словами.

use super::*;
use reyvec_data::crafting::Recipe;
use reyvec_data::items::memory_key;
use reyvec_script::Layer;

/// Рецепты проекта (из «Данных»).
#[derive(Resource, Clone, Default)]
pub(crate) struct Recipes(pub(crate) std::sync::Arc<Vec<Recipe>>);

impl Recipes {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(
            reyvec_data::crafting::recipes(data)
                .into_iter()
                .filter(|r| !r.combo)
                .collect(),
        ))
    }
}

/// Станция варки на уровне.
#[derive(Component, Clone, Debug)]
pub(crate) struct Workbench {
    /// Имя станции, как в столбце `stanciya`: «печь».
    pub(crate) station: String,
    /// Что варится: имя рецепта и время сцены, когда будет готово.
    pub(crate) busy: Option<(String, f64)>,
}

/// Название предмета для людей.
fn title(world: &World, id: &str) -> String {
    world
        .get_resource::<super::live::Items>()
        .and_then(|i| i.0.get(id).map(|i| i.name.clone()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.to_owned())
}

fn say(world: &mut World, e: Entity, text: String, now: f64) {
    if let Some(mut s) = world.get_mut::<super::signals::Spot>(e) {
        s.said = text;
        s.look_until = now + super::signals::LOOK_SECONDS;
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Герой нажал «взять» у станции: начать варку или сказать, чего не хватает.
pub(super) fn work(world: &mut World, e: Entity) {
    let Some(bench) = world.get::<Workbench>(e).cloned() else {
        return;
    };
    let now = world.resource::<SceneTime>().0;
    if let Some((id, at)) = &bench.busy {
        let out = world
            .resource::<Recipes>()
            .0
            .iter()
            .find(|r| &r.id == id)
            .map(|r| r.out.clone())
            .unwrap_or_default();
        let text = format!(
            "Ещё готовится «{}»: {:.0} с",
            title(world, &out),
            (at - now).max(0.0)
        );
        say(world, e, text, now);
        return;
    }
    let all = world.resource::<Recipes>().0.clone();
    let here: Vec<&Recipe> = all
        .iter()
        .filter(|r| same(&r.station, &bench.station))
        .collect();
    if here.is_empty() {
        let text = format!(
            "Здесь ничего не делают: рецептов для «{}» нет",
            bench.station
        );
        say(world, e, text, now);
        return;
    }
    let shared = world.resource::<ScriptRes>().scripts.progress().clone();
    let mut memory = reyvec_script::lock_progress(&shared);
    // Выбор рецепта: вещь в руке (пауза, «Вещи») выбирает рецепт, где она нужна;
    // без неё — первый по таблице рецепт станции, для которого всего хватает.
    let hand = match memory.game.get(reyvec_data::items::HAND) {
        Some(reyvec_script::Value::Text(h)) => Some(h.clone()),
        _ => None,
    };
    // Среди рецептов с вещью в руке сначала те, где входов меньше: слиток в руке —
    // гвозди из одного слитка раньше меча из меча и слитка.
    let wanted: Vec<&Recipe> = match &hand {
        Some(h) if here.iter().any(|r| r.inputs.iter().any(|(i, _)| i == h)) => {
            let mut w: Vec<&Recipe> = here
                .iter()
                .copied()
                .filter(|r| r.inputs.iter().any(|(i, _)| i == h))
                .collect();
            w.sort_by_key(|r| r.inputs.len());
            w
        }
        _ => here.clone(),
    };
    let fits = wanted.iter().find(|r| {
        r.inputs
            .iter()
            .all(|(i, n)| memory.number(&memory_key(i)) + 1e-9 >= *n)
    });
    let Some(r) = fits.copied() else {
        // Чего не хватает первому из выбранных рецептов.
        let r = wanted[0];
        let lack: Vec<(String, f64, f64)> = r
            .inputs
            .iter()
            .map(|(i, n)| (i.clone(), *n, memory.number(&memory_key(i))))
            .filter(|(_, n, have)| have < n)
            .collect();
        drop(memory);
        let lack: Vec<String> = lack
            .iter()
            .map(|(i, n, have)| format!("{n:.0} «{}» (есть {have:.0})", title(world, i)))
            .collect();
        let mut text = format!(
            "Не из чего. Для «{}» нужно: {}",
            title(world, &r.out),
            lack.join(", ")
        );
        if here.len() > 1 {
            let all: Vec<String> = here
                .iter()
                .map(|r| format!("«{}»", title(world, &r.out)))
                .collect();
            text += &format!(
                ". Здесь варят: {}; что варить, выбирает вещь в руке",
                all.join(", ")
            );
        }
        say(world, e, text, now);
        return;
    };
    for (i, n) in &r.inputs {
        let key = memory_key(i);
        let _ = memory.add(Layer::Game, &key, -n);
        if memory.number(&key) <= 1e-9 {
            memory.remove(Layer::Game, &key);
            if matches!(memory.game.get(reyvec_data::items::HAND), Some(reyvec_script::Value::Text(h)) if h == i)
            {
                memory.remove(Layer::Game, reyvec_data::items::HAND);
            }
        }
    }
    drop(memory);
    tracing::info!("Варка «{}» у «{}»", r.out, bench.station);
    let text = format!("Готовится «{}»: {:.0} с", title(world, &r.out), r.time);
    say(world, e, text, now);
    if let Some(mut b) = world.get_mut::<Workbench>(e) {
        b.busy = Some((r.id.clone(), now + r.time));
    }
    cue(world, e, crate::Cue::Metal);
}

fn cue(world: &mut World, e: Entity, cue: crate::Cue) {
    let at = world.get::<GlobalPlacement>(e).map_or([0.0, 0.0], |g| {
        let t = g.affine.translation();
        [t.x as f32, t.y as f32]
    });
    let mut events = world.resource_mut::<Events>();
    let step = events.step;
    events.list.push_back((
        step,
        GameEvent::Cue {
            at,
            cue,
            power: 0.6,
            dir: 0.0,
            sound: true,
            burst: true,
        },
    ));
}

/// Шаг станций: сваренное к этому времени — в память игры.
pub(super) fn finish(world: &mut World, now: f64) {
    let mut q = world.query::<(Entity, &Workbench)>();
    let done: Vec<(Entity, String)> = q
        .iter(world)
        .filter_map(|(e, b)| match &b.busy {
            Some((id, at)) if *at <= now => Some((e, id.clone())),
            _ => None,
        })
        .collect();
    for (e, id) in done {
        if let Some(mut b) = world.get_mut::<Workbench>(e) {
            b.busy = None;
        }
        let Some(r) = world
            .resource::<Recipes>()
            .0
            .iter()
            .find(|r| r.id == id)
            .cloned()
        else {
            continue;
        };
        {
            let shared = world.resource::<ScriptRes>().scripts.progress().clone();
            let mut memory = reyvec_script::lock_progress(&shared);
            let _ = memory.add(Layer::Game, &memory_key(&r.out), r.count);
        }
        let text = if r.count > 1.0 {
            format!("Готово: «{}» ×{:.0}", title(world, &r.out), r.count)
        } else {
            format!("Готово: «{}»", title(world, &r.out))
        };
        say(world, e, text, now);
        cue(world, e, crate::Cue::Pickup);
    }
}
