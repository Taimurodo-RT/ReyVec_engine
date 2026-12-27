//! Варка по рецептам (Иг.4): станция `craft` тратит входы из памяти игры и через время
//! рецепта кладёт результат туда же.

use super::*;
use reyvec_game::{Action, InputFrame};

fn remeslo() -> SceneWorld {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("remeslo-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

fn count(w: &SceneWorld, id: &str) -> f64 {
    let p = w.progress();
    let m = reyvec_script::lock_progress(&p);
    m.number(&reyvec_data::items::memory_key(id))
}

/// Что сейчас написано у «Места» `name`.
fn said(w: &mut SceneWorld, name: &str) -> String {
    let world = w.world_mut();
    let mut q = world.query::<(&bevy_ecs::name::Name, &crate::world::signals::Spot)>();
    q.iter(world)
        .find(|(n, _)| n.as_str() == name)
        .map(|(_, s)| s.said.clone())
        .unwrap_or_default()
}

/// Встать в `x` и нажать «взять».
fn use_at(w: &mut SceneWorld, t: f64, x: f64) -> f64 {
    w.set_player_body(reyvec_game::Body::new([x, -0.64]));
    let t = run(w, t, 0.1);
    w.set_input(InputFrame::new(&[], &[Action::Grab]));
    let t = run(w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(&[], &[]));
    t
}

/// Ремесло витрины: без руды печь говорит, чего не хватает; три руды — слиток через
/// пять секунд; меч и слиток в кузне — закалённый меч. Сохранение посреди варки помнит
/// её: после загрузки слиток всё равно готов.
#[test]
fn the_workshop_cooks_by_the_recipe_table() {
    let mut w = remeslo();
    let mut t = run(&mut w, 0.0, 0.3);
    t = use_at(&mut w, t, -0.5);
    let text = said(&mut w, "печь");
    assert!(
        text.contains("Не из чего") && text.contains("«Руда» (есть 0)"),
        "{text}"
    );
    for x in [-2.1, -1.8, -1.5] {
        w.set_player_body(reyvec_game::Body::new([x, -0.64]));
        t = run(&mut w, t, 0.2);
    }
    assert_eq!(count(&w, "ruda"), 3.0);
    t = use_at(&mut w, t, -0.5);
    assert!(
        said(&mut w, "печь").contains("Готовится «Слиток»"),
        "{}",
        said(&mut w, "печь")
    );
    assert_eq!(count(&w, "ruda"), 0.0, "руда потрачена");
    // Сохранение посреди варки: в новом мире слиток доваривается.
    t = run(&mut w, t, 2.0);
    let save = w.save();
    let text = ron::to_string(&save).unwrap();
    assert!(text.contains("craft"), "{text}");
    let mut again = remeslo();
    again.load(&ron::from_str(&text).unwrap()).unwrap();
    run(&mut again, 0.0, 3.2);
    assert_eq!(count(&again, "slitok"), 1.0, "слиток после загрузки");
    t = run(&mut w, t, 3.2);
    assert_eq!(count(&w, "slitok"), 1.0);
    assert!(said(&mut w, "печь").contains("Готово: «Слиток»"));
    // Меч и слиток — в кузню.
    w.set_player_body(reyvec_game::Body::new([0.5, -0.64]));
    t = run(&mut w, t, 0.2);
    assert_eq!(count(&w, "mech"), 1.0);
    t = use_at(&mut w, t, 1.5);
    run(&mut w, t, 4.5);
    assert_eq!(count(&w, "zakalennyj_mech"), 1.0);
    assert_eq!(count(&w, "mech") + count(&w, "slitok"), 0.0);
}

/// Выбор рецепта (Иг.4): у кузни два рецепта со слитком. Слиток в руке — гвозди (у них
/// входов меньше), меч в руке — закалённый меч. Без всего — печь называет, что здесь
/// варят.
#[test]
fn the_hand_picks_the_recipe() {
    use reyvec_script::{Layer, Value};
    let give = |w: &SceneWorld, hand: &str| {
        let p = w.progress();
        let mut m = reyvec_script::lock_progress(&p);
        let _ = m.add(Layer::Game, "item.slitok", 1.0);
        let _ = m.add(Layer::Game, "item.mech", 1.0);
        m.set(
            Layer::Game,
            reyvec_data::items::HAND,
            Value::Text(hand.into()),
        );
    };
    let mut w = remeslo();
    let mut t = run(&mut w, 0.0, 0.3);
    t = use_at(&mut w, t, 1.5);
    let text = said(&mut w, "кузня");
    assert!(
        text.contains("Здесь варят: «Закалённый меч», «Гвозди»"),
        "{text}"
    );
    give(&w, "slitok");
    t = use_at(&mut w, t, 1.5);
    t = run(&mut w, t, 2.5);
    assert_eq!(count(&w, "gvozdi"), 5.0, "{}", said(&mut w, "кузня"));
    assert_eq!(count(&w, "mech"), 1.0, "меч не тронут");
    give(&w, "mech");
    t = use_at(&mut w, t, 1.5);
    run(&mut w, t, 4.5);
    assert_eq!(count(&w, "zakalennyj_mech"), 1.0);
}

/// Станция без имени и станция рядом со `spot` — ошибки уровня словами.
#[test]
fn a_station_needs_a_name_and_no_spot() {
    let parse = |node: &str| {
        let text = format!(
            r#"(format: "reyvec-scene", version: 1, nodes: [
                (name: "герой", at: (0.0, 0.0), player: (size: (0.14, 0.28))),
                {node}
            ])"#
        );
        let file = SceneFile::parse(&text).unwrap();
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
    };
    let e = parse(r#"(name: "печь", touch: (0.3, 0.3), craft: (station: " "))"#);
    assert!(e.contains("нужно имя станции"), "{e}");
    let e = parse(r#"(name: "печь", touch: (0.3, 0.3), craft: (station: "печь"), spot: ())"#);
    assert!(e.contains("уже «Место»"), "{e}");
}

/// Инспектор мира (Пв.5): «осмотр печь» говорит, что варится и сколько ждать; «осмотр
/// герой» — здоровье; без имени — сводка, где есть и печь, и герой; чужое имя —
/// ошибка с похожими.
#[test]
fn the_inspector_tells_what_is_with_a_thing() {
    let mut w = remeslo();
    let mut t = run(&mut w, 0.0, 0.3);
    let free = w
        .debug(&DebugCommand::Inspect(Some("печь".into())))
        .unwrap();
    assert!(free.contains("станция «печь»: свободна"), "{free}");
    for x in [-2.1, -1.8, -1.5] {
        w.set_player_body(reyvec_game::Body::new([x, -0.64]));
        t = run(&mut w, t, 0.2);
    }
    t = use_at(&mut w, t, -0.5);
    run(&mut w, t, 1.0);
    let busy = w
        .debug(&DebugCommand::Inspect(Some("печь".into())))
        .unwrap();
    assert!(
        busy.contains("варит") && busy.contains("готово через"),
        "{busy}"
    );
    let hero = w
        .debug(&DebugCommand::Inspect(Some("герой".into())))
        .unwrap();
    assert!(
        hero.contains("здоровье") && hero.contains("место ("),
        "{hero}"
    );
    let all = w.debug(&DebugCommand::Inspect(None)).unwrap();
    assert!(all.contains("«печь»") && all.contains("«герой»"), "{all}");
    let err = w
        .debug(&DebugCommand::Inspect(Some("руда".into())))
        .unwrap_err();
    assert!(err.contains("похожие") && err.contains("руда 1"), "{err}");
    // Решения (Сц.3): в ремесле выборов нет — ответ, что решений ещё нет.
    let said = match w.debug(&DebugCommand::Decisions) {
        Ok(t) | Err(t) => t,
    };
    assert!(
        said.contains("решений ещё нет") || said.contains("нет сюжета"),
        "{said}"
    );
}
