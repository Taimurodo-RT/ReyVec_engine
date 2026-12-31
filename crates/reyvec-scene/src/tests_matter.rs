//! Таблица взаимодействий (Тв.2–Тв.5): предметы с `material` горят, мокнут, тают,
//! замерзают, проводят ток и ломаются по строкам полки движка.

use super::*;

/// Сцена с полом, героем вдали и предметами `nodes`.
fn scene(nodes: &str) -> Result<SceneWorld, String> {
    let text = format!(
        r##"(format: "reyvec-scene", version: 1, nodes: [
            (name: "герой", at: (-1.8, -0.5), player: (size: (0.14, 0.28))),
            (name: "пол", solids: [(at: (0.0, -0.88), size: (4.4, 0.2))]),
            {nodes}
        ])"##
    );
    let file = SceneFile::parse(&text).map_err(|e| e.to_string())?;
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())
}

/// Секунды мира шагами по 1/60.
fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

/// Ящик из дерева у факела загорается, светит, сгорает и пропадает; провод `Burnt`
/// показывает приз. Камень рядом с тем же огнём цел.
#[test]
fn wood_by_a_torch_burns_down_and_stone_stays() {
    let mut w = scene(
        r##"(name: "факел", at: (0.0, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "ящик", at: (0.2, -0.68), material: "derevo", touch: (0.2, 0.2),
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.2), color: "#a06030")],
            wires: [(on: Ignited, to: "дым", do: Show), (on: Burnt, to: "приз", do: Show)]),
           (name: "камень", at: (-0.2, -0.68), material: "kamen", touch: (0.2, 0.2)),
           (name: "дым", props: { "hidden": true }),
           (name: "приз", props: { "hidden": true })"##,
    )
    .unwrap();
    let lights = |w: &mut SceneWorld| w.snapshot().lights.len();
    let mut t = run(&mut w, 0.0, 0.5);
    assert_eq!(w.is_hidden("дым"), Some(true), "за полсекунды не загорелся");
    let before = lights(&mut w);
    t = run(&mut w, t, 1.5);
    assert_eq!(w.is_hidden("дым"), Some(false), "через 1,5 с горит");
    assert_eq!(lights(&mut w), before + 1, "огонь светит лампой");
    t = run(&mut w, t, 4.0);
    assert_eq!(w.is_hidden("ящик"), Some(false), "горит ещё 6 секунд");
    run(&mut w, t, 3.0);
    assert_eq!(w.is_hidden("ящик"), Some(true), "сгорел");
    assert_eq!(w.is_hidden("приз"), Some(false));
    assert_eq!(lights(&mut w), before, "лампа огня погасла");
    assert_eq!(w.is_hidden("камень"), Some(false), "камень не горит");
}

/// Огонь идёт по касающимся доскам, через камень с зазором не перескакивает.
#[test]
fn fire_spreads_along_touching_planks_only() {
    let plank = |name: &str, x: f64| {
        format!(
            r##"(name: "{name}", at: ({x}, -0.7), material: "derevo", touch: (0.2, 0.16),
            wires: [(on: Ignited, to: "горит {name}", do: Show)]),
           (name: "горит {name}", props: {{ "hidden": true }}),"##
        )
    };
    let mut w = scene(&format!(
        r##"(name: "факел", at: (-0.6, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           {}{}
           (name: "стена", at: (0.05, -0.7), material: "kamen", touch: (0.1, 0.3)),
           {}"##,
        plank("доска 1", -0.45),
        plank("доска 2", -0.25),
        plank("доска 3", 0.45),
    ))
    .unwrap();
    run(&mut w, 0.0, 6.0);
    assert_eq!(w.is_hidden("горит доска 1"), Some(false));
    assert_eq!(w.is_hidden("горит доска 2"), Some(false), "огонь перешёл");
    assert_eq!(
        w.is_hidden("горит доска 3"),
        Some(true),
        "за камнем не горит"
    );
}

/// Вода мочит дерево: мокрое у огня не загорается, пока не высохнет; горящее вода
/// тушит.
#[test]
fn water_soaks_wood_and_puts_out_fire() {
    let mut w = scene(
        r##"(name: "лужа", at: (0.0, -0.76), material: "voda", touch: (0.6, 0.04)),
           (name: "мокрый", at: (-0.1, -0.68), material: "derevo", touch: (0.2, 0.2),
            wires: [(on: Soaked, to: "намок", do: Show), (on: Ignited, to: "загорелся", do: Show)]),
           (name: "факел", at: (-0.3, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "намок", props: { "hidden": true }),
           (name: "загорелся", props: { "hidden": true })"##,
    )
    .unwrap();
    run(&mut w, 0.0, 4.0);
    assert_eq!(w.is_hidden("намок"), Some(false));
    assert_eq!(w.is_hidden("загорелся"), Some(true), "мокрое не горит");
}

/// Лёд у огня тает и пропадает; вода у холода замерзает.
#[test]
fn ice_melts_by_fire_and_water_freezes_by_cold() {
    let mut w = scene(
        r##"(name: "лёд", at: (-0.5, -0.68), material: "led", touch: (0.2, 0.2),
            wires: [(on: Melted, to: "проход", do: Show)]),
           (name: "факел", at: (-0.3, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "пруд", at: (0.5, -0.76), material: "voda", touch: (0.4, 0.04),
            wires: [(on: Frozen, to: "каток", do: Show)]),
           (name: "мороз", at: (0.5, -0.6), emit: (what: Cold, size: (0.3, 0.4))),
           (name: "проход", props: { "hidden": true }),
           (name: "каток", props: { "hidden": true })"##,
    )
    .unwrap();
    run(&mut w, 0.0, 3.0);
    assert_eq!(w.is_hidden("лёд"), Some(true), "растаял");
    assert_eq!(w.is_hidden("проход"), Some(false));
    assert_eq!(w.is_hidden("каток"), Some(false), "пруд замёрз");
}

/// Ток идёт по касающимся металлическим прутьям от источника; выключили источник
/// проводом — ток пропал.
#[test]
fn power_runs_through_touching_metal() {
    let mut w = scene(
        r##"(name: "батарея", at: (-0.6, -0.7), emit: (what: Power, size: (0.1, 0.1))),
           (name: "прут 1", at: (-0.4, -0.7), material: "metall", touch: (0.3, 0.04)),
           (name: "прут 2", at: (-0.1, -0.7), material: "metall", touch: (0.3, 0.04),
            wires: [(on: Powered, to: "лампа", do: Show), (on: Unpowered, to: "лампа", do: Hide)]),
           (name: "доска", at: (0.3, -0.7), material: "derevo", touch: (0.4, 0.04),
            wires: [(on: Powered, to: "искра", do: Show)]),
           (name: "таймер", timer: (every: 1.0), wires: [(on: Timer, to: "батарея", do: Stop)]),
           (name: "лампа", props: { "hidden": true }),
           (name: "искра", props: { "hidden": true })"##,
    )
    .unwrap();
    let t = run(&mut w, 0.0, 0.3);
    assert_eq!(w.is_hidden("лампа"), Some(false), "ток дошёл по прутьям");
    assert_eq!(
        w.is_hidden("искра"),
        Some(true),
        "сухое дерево ток не ведёт"
    );
    run(&mut w, t, 1.0);
    assert_eq!(w.is_hidden("лампа"), Some(true), "батарею выключили");
}

/// Деревянный ящик ломается за три удара героя (прочность строки `derevo`).
#[test]
fn wooden_crate_breaks_after_three_hits() {
    use reyvec_game::Action::Attack;
    use reyvec_game::InputFrame;
    let mut w = scene(
        r##"(name: "ящик", at: (-1.6, -0.68), material: "derevo", touch: (0.16, 0.2),
            wires: [(on: Broken, to: "щепки", do: Show)]),
           (name: "щепки", props: { "hidden": true })"##,
    )
    .unwrap();
    let mut t = run(&mut w, 0.0, 0.5);
    let mut b = reyvec_game::Body::new([-1.8, -0.64]);
    b.facing = 1.0;
    w.set_player_body(b);
    for k in 0..3 {
        assert_eq!(
            w.is_hidden("ящик"),
            Some(false),
            "цел перед ударом {}",
            k + 1
        );
        w.set_input(InputFrame::new(&[Attack], &[Attack]));
        t = run(&mut w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
        t = run(&mut w, t, 0.7);
    }
    assert_eq!(w.is_hidden("ящик"), Some(true), "сломан");
    assert_eq!(w.is_hidden("щепки"), Some(false));
}

/// Незнакомый материал — ошибка чтения уровня со списком знакомых.
#[test]
fn unknown_material_is_an_error() {
    let err = scene(r##"(name: "ящик", material: "plastmass")"##)
        .err()
        .unwrap();
    assert!(err.contains("plastmass") && err.contains("derevo"), "{err}");
    let err = scene(r##"(name: "x", wires: [(on: Burnt, to: "x", do: Hide)])"##)
        .err()
        .unwrap();
    assert!(err.contains("material"), "{err}");
}

/// Сарай витрины: жаровня сжигает баррикаду, печь растапливает лёд, вода на доске
/// пропускает ток к лампе и воротам, а высохшая доска — уже нет.
#[test]
fn the_barn_of_the_showcase_works_by_the_table() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("saray-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let mut t = run(&mut w, 0.0, 0.5);
    let use_at = |w: &mut SceneWorld, t: &mut f64, x: f64| {
        w.set_player_body(reyvec_game::Body::new([x, -0.64]));
        *t = run(w, *t, 0.1);
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        *t = run(w, *t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
    };
    use_at(&mut w, &mut t, -2.05);
    assert_eq!(w.is_hidden("пламя"), Some(false), "жаровня разожжена");
    t = run(&mut w, t, 9.0);
    assert_eq!(w.is_hidden("баррикада"), Some(true), "баррикада сгорела");
    assert_eq!(w.is_hidden("камень"), Some(false));
    use_at(&mut w, &mut t, -0.5);
    t = run(&mut w, t, 3.0);
    assert_eq!(w.is_hidden("лёд"), Some(true), "печь растопила лёд");
    use_at(&mut w, &mut t, 0.75);
    t = run(&mut w, t, 0.5);
    assert_eq!(w.is_hidden("лампа"), Some(true), "сухая доска ток не ведёт");
    use_at(&mut w, &mut t, 1.95);
    t = run(&mut w, t, 0.5);
    assert_eq!(w.is_hidden("лампа"), Some(false), "мокрая доска ведёт ток");
    run(&mut w, t, 15.0);
    assert_eq!(w.is_hidden("лампа"), Some(true), "доска высохла");
}

/// Горящее пускает язычки огня (частицы `Matter`/`Flame`), сгоревшее — дым, и ранит
/// героя, который в огне стоит.
#[test]
fn burning_wood_shows_flames_and_hurts_the_hero() {
    use reyvec_frame::MatterFx;
    let mut w = scene(
        r##"(name: "факел", at: (0.0, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "ящик", at: (0.2, -0.68), material: "tkan", touch: (0.2, 0.2))"##,
    )
    .unwrap();
    let mut t = 0.0;
    let mut kinds = Vec::new();
    let mut seen = 0;
    for _ in 0..60 * 5 {
        t = run(&mut w, t, 1.0 / 60.0);
        let events = w.snapshot().draw.events;
        for (s, e) in events.iter() {
            if *s > seen
                && let GameEvent::Matter { fx, .. } = e
            {
                kinds.push(*fx);
            }
        }
        if let Some(&(s, _)) = events.last() {
            seen = seen.max(s);
        }
    }
    let flames = kinds.iter().filter(|k| **k == MatterFx::Flame).count();
    assert!(flames > 10, "язычки огня, пока горит: {flames}");
    assert!(kinds.contains(&MatterFx::Smoke), "сгорел — дым: {kinds:?}");

    // Герой у горящего ящика теряет здоровье.
    let mut w = scene(
        r##"(name: "факел", at: (0.0, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "ящик", at: (0.2, -0.68), material: "derevo", touch: (0.2, 0.2))"##,
    )
    .unwrap();
    let t = run(&mut w, 0.0, 2.0);
    let hp = w.snapshot().player.unwrap().hp;
    w.set_player_body(reyvec_game::Body::new([0.36, -0.64]));
    run(&mut w, t, 0.3);
    assert!(w.snapshot().player.unwrap().hp < hp, "огонь ранит");
}

/// Сохранение помнит горящий ящик, мокрую доску и включённый источник: после загрузки в
/// новый мир ящик догорает, а не начинает заново.
#[test]
fn the_save_keeps_burning_and_wet_items() {
    let nodes = r##"(name: "факел", at: (0.0, -0.6), emit: (what: Fire, size: (0.2, 0.3), run: false)),
           (name: "кнопка", timer: (every: 0.5), wires: [(on: Timer, to: "факел", do: Start)]),
           (name: "ящик", at: (0.2, -0.68), material: "derevo", touch: (0.2, 0.2)),
           (name: "доска", at: (-1.0, -0.7), material: "derevo", touch: (0.2, 0.04)),
           (name: "лужа", at: (-1.0, -0.76), material: "voda", touch: (0.3, 0.04))"##;
    let mut w = scene(nodes).unwrap();
    let t = run(&mut w, 0.0, 4.5);
    let save = w.save();
    let text = save.to_text();
    assert!(text.contains("Burning") && text.contains("wet"), "{text}");
    let mut fresh = scene(nodes).unwrap();
    fresh
        .load(&crate::world::SaveState::parse(&text).unwrap())
        .unwrap();
    // Горел уже ~3 секунды из 6: догорит раньше, чем загорелся бы новый.
    run(&mut fresh, t, 3.6);
    assert_eq!(
        fresh.is_hidden("ящик"),
        Some(true),
        "догорел после загрузки"
    );
}

/// Отладочный показ (F6, Тв.6) подписывает материал и его числа, источник — что даёт.
#[test]
fn the_debug_view_tells_heat_and_wetness() {
    let mut w = scene(
        r##"(name: "факел", at: (0.0, -0.6), emit: (what: Fire, size: (0.2, 0.3))),
           (name: "ящик", at: (0.2, -0.68), material: "derevo", touch: (0.2, 0.2))"##,
    )
    .unwrap();
    run(&mut w, 0.0, 0.75);
    let labels: Vec<String> = w.debug_view().labels.into_iter().map(|l| l.1).collect();
    assert!(
        labels.iter().any(|l| l.starts_with("ящик: дерево, жар")),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"факел: огонь, включён".to_owned()),
        "{labels:?}"
    );
}

/// Газета Сарая (Сц.6): до пожара пишет, что всё спокойно; разожгли жаровню, баррикада
/// сгорела — та же газета пишет о пожаре. Отошёл от газеты — документ закрылся.
#[test]
fn the_newspaper_writes_about_the_fire() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("saray-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let doc = |w: &SceneWorld| {
        let p = w.progress();
        let m = reyvec_script::lock_progress(&p);
        match m.get(reyvec_script::Layer::Game, crate::world::documents::TEXT) {
            Some(reyvec_script::Value::Text(t)) => t.clone(),
            _ => String::new(),
        }
    };
    let grab = |w: &mut SceneWorld, t: f64, x: f64| {
        w.set_player_body(reyvec_game::Body::new([x, -0.64]));
        let t = run(w, t, 0.1);
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        let t = run(w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
        run(w, t, 0.1)
    };
    let mut t = run(&mut w, 0.0, 0.3);
    t = grab(&mut w, t, -3.25);
    let calm = doc(&w);
    assert!(
        calm.contains("всё спокойно") && !calm.contains("ПОЖАР"),
        "{calm}"
    );
    // Отошёл — закрылась.
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 0.2);
    assert_eq!(doc(&w), "", "документ закрылся");
    // Жаровня, ждём, пока баррикада сгорит.
    t = grab(&mut w, t, -2.0);
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 12.0);
    {
        let p = w.progress();
        let m = reyvec_script::lock_progress(&p);
        assert_eq!(m.number("mir.sgorel.баррикада"), 1.0, "мир запомнил пожар");
    }
    grab(&mut w, t, -3.25);
    let fire = doc(&w);
    assert!(
        fire.contains("ПОЖАР") && !fire.contains("всё спокойно"),
        "{fire}"
    );
}

/// Ин.1: компьютер в «Сарае» открывает форум — страницы со ссылками и «Назад»; после
/// пожара на главной появляется новая тема.
#[test]
fn the_forum_has_links_back_and_a_topic_about_the_fire() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("saray-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let get = |w: &SceneWorld, key: &str| {
        let p = w.progress();
        let m = reyvec_script::lock_progress(&p);
        match m.get(reyvec_script::Layer::Game, key) {
            Some(reyvec_script::Value::Text(t)) => t.clone(),
            _ => String::new(),
        }
    };
    use crate::world::documents::{BACK, LINKS, TITLE};
    let grab = |w: &mut SceneWorld, t: f64, x: f64| {
        w.set_player_body(reyvec_game::Body::new([x, -0.64]));
        let t = run(w, t, 0.1);
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        let t = run(w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
        run(w, t, 0.1)
    };
    let mut t = run(&mut w, 0.0, 0.3);
    t = grab(&mut w, t, 1.4);
    assert_eq!(get(&w, TITLE), "Форум долины — главная");
    let links = get(&w, LINKS);
    assert!(links.contains("forum_novosti\tНовости сарая"), "{links}");
    assert!(
        !links.contains("forum_pozhar"),
        "темы о пожаре ещё нет: {links}"
    );
    assert_eq!(get(&w, BACK), "", "назад некуда");
    // По ссылке — другая страница, «Назад» есть.
    w.debug(&DebugCommand::Page(Some("forum_novosti".into())))
        .unwrap();
    t = run(&mut w, t, 0.1);
    assert_eq!(get(&w, TITLE), "Новости сарая");
    assert_eq!(get(&w, BACK), "forum");
    w.debug(&DebugCommand::Page(None)).unwrap();
    assert_eq!(get(&w, TITLE), "Форум долины — главная");
    assert!(
        w.debug(&DebugCommand::Page(None)).is_err(),
        "дальше назад некуда"
    );
    assert!(
        w.debug(&DebugCommand::Page(Some("net_takoj".into())))
            .is_err()
    );
    // Отошёл — форум закрылся.
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 0.2);
    assert_eq!(get(&w, TITLE), "");
    // Ин.4: прочитал газету с паролем — открылся закрытый раздел.
    t = grab(&mut w, t, -3.25);
    assert!(get(&w, crate::world::documents::TEXT).contains("ржавый гвоздь"));
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 0.2);
    t = grab(&mut w, t, 1.4);
    assert!(
        get(&w, LINKS).contains("forum_zakrytyj"),
        "{}",
        get(&w, LINKS)
    );
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 0.2);
    // Пожар — на главной новая тема.
    t = grab(&mut w, t, -2.0);
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 12.0);
    grab(&mut w, t, 1.4);
    assert!(
        get(&w, LINKS).contains("forum_pozhar"),
        "{}",
        get(&w, LINKS)
    );
}

/// Пв.1: «назад 5» возвращает героя и сгоревшую баррикаду, дальше — новая ветка.
#[test]
fn the_time_machine_rewinds_the_fire() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("saray-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let burnt = |w: &SceneWorld| {
        let p = w.progress();
        let m = reyvec_script::lock_progress(&p);
        m.number("mir.sgorel.баррикада")
    };
    assert!(w.debug(&DebugCommand::Rewind(0.0)).is_err());
    let mut t = run(&mut w, 0.0, 2.0);
    // Разжечь жаровню и ждать, пока баррикада сгорит.
    w.set_player_body(reyvec_game::Body::new([-2.0, -0.64]));
    t = run(&mut w, t, 0.1);
    w.set_input(InputFrame::new(&[], &[Action::Grab]));
    t = run(&mut w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(&[], &[]));
    w.set_player_body(reyvec_game::Body::new([-2.6, -0.64]));
    t = run(&mut w, t, 12.0);
    assert_eq!(burnt(&w), 1.0);
    let hidden = |w: &mut SceneWorld| w.is_hidden("баррикада");
    let gone = hidden(&mut w);
    // Назад к самому началу: баррикада снова цела, память чистая.
    let said = w.debug(&DebugCommand::Rewind(t - 1.0)).unwrap();
    assert!(said.contains("назад"), "{said}");
    assert_eq!(burnt(&w), 0.0, "{said}");
    assert_ne!(hidden(&mut w), gone, "баррикада вернулась");
    // Дальше мир идёт сам, без пожара.
    t = run(&mut w, t, 3.0);
    assert_eq!(burnt(&w), 0.0);
    let _ = t;
}
