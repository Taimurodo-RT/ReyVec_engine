//! Проверки логики сцены (этап 9.8–9.11) на комнате логики `scenes/logic-room.rscene`.

use super::*;

fn room() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("logic-room.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let steps = (seconds * 60.0).round() as usize;
    let mut t = from;
    for _ in 0..steps {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

fn place(w: &mut SceneWorld, name: &str) -> Placement {
    let e = w.find(name).unwrap_or_else(|| panic!("нет «{name}»"));
    *w.world_mut().get::<Placement>(e).unwrap()
}

fn hp(w: &mut SceneWorld) -> u32 {
    w.snapshot().player.unwrap().hp
}

/// Ставит героя стоять в `x` на полу.
fn stand(w: &mut SceneWorld, x: f64, facing: f64) {
    let mut b = reyvec_game::Body::new([x, -0.64]);
    b.facing = facing;
    w.set_player_body(b);
}

#[test]
fn props_and_tags_come_from_the_file() {
    let mut w = room();
    let spikes = w.props("шипы").unwrap();
    assert_eq!(spikes.get("damage"), Some(&Prop::Number(2.0)));
    assert!(spikes.has_tag("опасно"));
    assert_eq!(w.tagged("опасно"), ["шипы", "жаровня"]);
    assert!(w.props("герой").is_none());
}

#[test]
fn spikes_and_burner_hurt_the_hero() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.3);
    let full = hp(&mut w);
    stand(&mut w, 0.8, 1.0);
    t = run(&mut w, t, 0.1);
    assert_eq!(hp(&mut w), full - 2, "шипы ранят на 2");
    // Неуязвимость прошла; горящая жаровня ранит на 1.
    stand(&mut w, -0.3, 1.0);
    t = run(&mut w, t, 2.0);
    let before = hp(&mut w);
    stand(&mut w, 1.6, 1.0);
    run(&mut w, t, 0.1);
    assert_eq!(hp(&mut w), before - 1, "жаровня ранит на 1");
    // Жаровня мерцает.
    assert!(place(&mut w, "жаровня").flash > 0.0);
}

fn grab(w: &mut SceneWorld, t: f64) -> f64 {
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(&[], &[Action::Grab]));
    let t = run(w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(&[], &[]));
    run(w, t, 0.5)
}

#[test]
fn glued_crate_is_not_taken_by_hands() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.5);
    // Справа от приклеенного ящика, лицом к нему.
    let glued = place(&mut w, "приклеенный ящик").at;
    stand(&mut w, glued[0] + 0.06 + 0.07 + 0.02, -1.0);
    t = run(&mut w, t, 0.2);
    t = grab(&mut w, t);
    let now = place(&mut w, "приклеенный ящик").at;
    assert!(
        (now[1] - glued[1]).abs() < 0.02,
        "приклеенный поднят: {now:?}"
    );
    // Обычный берётся и поднимается над головой.
    let crate_at = place(&mut w, "ящик").at;
    stand(&mut w, crate_at[0] - 0.06 - 0.07 - 0.02, 1.0);
    t = run(&mut w, t, 0.2);
    grab(&mut w, t);
    let up = place(&mut w, "ящик").at;
    assert!(up[1] > crate_at[1] + 0.2, "ящик не поднят: {up:?}");
}

#[test]
fn glow_prop_lights_up_the_lamp() {
    let mut w = room();
    run(&mut w, 0.0, 0.1);
    let scene = w.snapshot();
    assert_eq!(scene.objects.len(), 1);
    assert!(scene.objects[0].glow);
}

#[test]
fn one_script_reads_each_item_props() {
    let mut w = room();
    let mut t = 0.0;
    let mut spread = [0.0f64; 3];
    let home: Vec<f64> = (1..=3)
        .map(|i| place(&mut w, &format!("шар {i}")).at[1])
        .collect();
    for _ in 0..240 {
        t = run(&mut w, t, 1.0 / 60.0);
        for (i, s) in spread.iter_mut().enumerate() {
            let y = place(&mut w, &format!("шар {}", i + 1)).at[1];
            *s = s.max((y - home[i]).abs());
        }
    }
    eprintln!("размах шаров: {spread:?}");
    assert!((spread[0] - 0.04).abs() < 0.005);
    assert!((spread[1] - 0.1).abs() < 0.01);
    assert!((spread[2] - 0.2).abs() < 0.02);
    // Шар с меткой «прячется» пропадает, пока его касается герой; без метки — нет.
    for (name, hides) in [("шар 2", true), ("шар 1", false)] {
        let at = place(&mut w, name).at;
        let mut b = reyvec_game::Body::new(at);
        b.vel = [0.0, 0.0];
        w.set_player_body(b);
        t = run(&mut w, t, 1.0 / 60.0);
        let gone = place(&mut w, name).opacity == 0.0;
        assert_eq!(gone, hides, "{name}");
    }
}

#[test]
fn wrong_props_are_named_in_the_error() {
    let text = |props: &str| {
        format!("(format: \"reyvec-scene\", version: 1, nodes: [(name: \"шип\", props: {props})])")
    };
    let err = |props: &str| SceneFile::parse(&text(props)).unwrap_err().to_string();
    let e = err("{\"damage\": \"много\"}");
    assert!(e.contains("шип") && e.contains("damage"), "{e}");
    let e = err("{\"grab\": 1}");
    assert!(e.contains("grab") && e.contains("да/нет"), "{e}");
    let e = err("{\" \": 1}");
    assert!(e.contains("пустое имя"), "{e}");
    assert!(SceneFile::parse(&text("{\"свой\": \"что угодно\", \"число\": 3}")).is_ok());
}

// --- События и сигналы (9.9) ---

/// Мир из текста сцены (пол от −2 до 2 и герой в −1,5 уже есть).
fn scene(nodes: &str) -> Result<SceneWorld, String> {
    let text = format!(
        r##"(format: "reyvec-scene", version: 1, nodes: [
            (name: "герой", at: (-1.5, -0.5), player: (size: (0.14, 0.28))),
            (name: "пол", solids: [(at: (0.0, -0.88), size: (4.0, 0.2))]),
            {nodes}
        ])"##
    );
    let file = SceneFile::parse(&text).map_err(|e| e.to_string())?;
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())
}

fn fired(w: &mut SceneWorld) -> Vec<(String, Signal)> {
    w.recent_signals()
        .into_iter()
        .map(|(_, n, s)| (n, s))
        .collect()
}

#[test]
fn plate_opens_the_door_and_closes_it_later() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    let shut = place(&mut w, "дверь").at;
    assert_eq!(w.door("дверь").unwrap().open, 0.0);
    stand(&mut w, 2.3, 1.0);
    t = run(&mut w, t, 0.7);
    assert!(w.button("плита").unwrap().pressed);
    assert!(
        place(&mut w, "плита").at[1] < -0.76,
        "нажатая плита проседает"
    );
    let d = w.door("дверь").unwrap();
    assert!(d.want && d.open == 1.0, "{d:?}");
    let open = place(&mut w, "дверь").at;
    assert!((open[1] - shut[1] - 0.62).abs() < 1e-9, "{open:?}");
    // Сошёл: дверь ещё секунду открыта, потом закрывается.
    stand(&mut w, -0.3, 1.0);
    t = run(&mut w, t, 0.5);
    assert!(!w.button("плита").unwrap().pressed);
    assert!(w.door("дверь").unwrap().want, "закрылась раньше времени");
    run(&mut w, t, 1.2);
    let d = w.door("дверь").unwrap();
    assert!(!d.want && d.open == 0.0, "{d:?}");
    let names: Vec<_> = fired(&mut w)
        .into_iter()
        .filter(|(n, _)| n == "плита")
        .collect();
    assert_eq!(
        names,
        [
            ("плита".to_string(), Signal::Pressed),
            ("плита".to_string(), Signal::Released)
        ]
    );
}

#[test]
fn closed_door_blocks_and_open_door_lets_through() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    // Идёт вправо от рычага: дверь не пускает.
    stand(&mut w, 2.8, 1.0);
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    t = run(&mut w, t, 1.0);
    let x = w.player_body().unwrap().pos[0];
    assert!(x < 2.94, "прошёл закрытую дверь: {x}");
    // Дверь открыли — проходит.
    w.set_input(InputFrame::new(&[], &[]));
    let e = w.find("дверь").unwrap();
    w.world_mut().get_mut::<Door>(e).unwrap().want = true;
    t = run(&mut w, t, 0.7);
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    run(&mut w, t, 1.0);
    let x = w.player_body().unwrap().pos[0];
    assert!(x > 3.1, "не прошёл открытую дверь: {x}");
}

#[test]
fn crate_on_the_plate_keeps_it_pressed() {
    let mut w = scene(
        r##"(name: "плита", at: (0.0, -0.76), button: (size: (0.24, 0.04)),
            wires: [(on: Pressed, to: "дверь", do: Open), (on: Released, to: "дверь", do: Close)]),
           (name: "ящик", at: (0.0, -0.3), body: (size: (0.12, 0.12))),
           (name: "дверь", at: (1.0, -0.5), door: (by: (0.0, 0.5), time: 0.2),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.5), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    run(&mut w, 0.0, 1.5);
    assert!(w.button("плита").unwrap().pressed, "ящик не давит плиту");
    assert_eq!(w.door("дверь").unwrap().open, 1.0);
}

#[test]
fn switch_toggles_the_lamp_on_each_strike() {
    use reyvec_game::{Action, InputFrame};
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    assert_eq!(w.is_hidden("лампа"), Some(true));
    let lights = w.snapshot().lights.len();
    let strike = |w: &mut SceneWorld, t: f64| {
        w.set_input(InputFrame::new(&[], &[Action::Attack]));
        let t = run(w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
        run(w, t, 0.6)
    };
    stand(&mut w, 2.5, 1.0);
    t = run(&mut w, t, 0.1);
    t = strike(&mut w, t);
    assert!(w.button("рычаг").unwrap().pressed);
    assert!(place(&mut w, "рычаг").flip, "рычаг не перекинулся");
    assert_eq!(w.is_hidden("лампа"), Some(false));
    assert_eq!(w.snapshot().lights.len(), lights + 1, "лампа не светит");
    strike(&mut w, t);
    assert!(!w.button("рычаг").unwrap().pressed);
    assert_eq!(w.is_hidden("лампа"), Some(true));
    assert_eq!(w.snapshot().lights.len(), lights);
}

#[test]
fn timer_moves_the_shelf_back_and_forth() {
    let mut w = room();
    let start = place(&mut w, "полка").at;
    let mut t = run(&mut w, 0.0, 2.0 + 0.9);
    let d = w.door("полка").unwrap();
    assert!(d.want && d.open == 1.0, "{d:?}");
    assert!((place(&mut w, "полка").at[0] - start[0] - 0.8).abs() < 1e-9);
    t = run(&mut w, t, 2.0);
    assert!(!w.door("полка").unwrap().want);
    run(&mut w, t, 2.0);
    assert!(w.door("полка").unwrap().want);
    let ticks = fired(&mut w)
        .into_iter()
        .filter(|s| s.1 == Signal::Timer)
        .count();
    assert_eq!(ticks, 3);
}

#[test]
fn touch_zone_and_broken_signals_show_and_hide() {
    let mut w = scene(
        r##"(name: "камень", at: (-1.0, -0.7), touch: (0.1, 0.1),
            wires: [(on: Touched, tag: "знак", do: Show)]),
           (name: "зона", at: (0.0, -0.6), zone: (size: (0.4, 0.6)),
            wires: [(on: Entered, to: "флаг", do: Hide), (on: Left, to: "флаг", do: Show, after: 0.5)]),
           (name: "манекен", at: (1.2, -0.62), dummy: (size: (0.16, 0.32), hp: 1),
            wires: [(on: Broken, to: "приз", do: Show)]),
           (name: "знак 1", tags: ["знак"], props: { "hidden": true }),
           (name: "знак 2", tags: ["знак"], props: { "hidden": true }),
           (name: "флаг", at: (0.0, 0.0), shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#ff0000", solid: true)]),
           (name: "приз", props: { "hidden": true })"##,
    )
    .unwrap();
    let mut t = run(&mut w, 0.0, 0.2);
    let solids = w.snapshot().solids.len();
    // Касание камня показывает оба знака.
    stand(&mut w, -1.0, 1.0);
    t = run(&mut w, t, 0.1);
    assert_eq!(w.is_hidden("знак 1"), Some(false));
    assert_eq!(w.is_hidden("знак 2"), Some(false));
    // Вошёл в зону — флаг спрятан и не твёрдый; вышел — через полсекунды снова есть.
    stand(&mut w, 0.0, 1.0);
    t = run(&mut w, t, 0.1);
    assert_eq!(w.is_hidden("флаг"), Some(true));
    assert_eq!(
        w.snapshot().solids.len(),
        solids - 1,
        "спрятанный флаг твёрдый"
    );
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.3);
    assert_eq!(w.is_hidden("флаг"), Some(true), "показан раньше времени");
    t = run(&mut w, t, 0.4);
    assert_eq!(w.is_hidden("флаг"), Some(false));
    assert_eq!(w.snapshot().solids.len(), solids);
    // Манекен разбит — приз показан.
    use reyvec_game::{Action, InputFrame};
    stand(&mut w, 1.0, 1.0);
    t = run(&mut w, t, 0.1);
    w.set_input(InputFrame::new(&[], &[Action::Attack]));
    t = run(&mut w, t, 1.0 / 60.0);
    w.set_input(InputFrame::new(&[], &[]));
    run(&mut w, t, 0.5);
    assert_eq!(w.is_hidden("приз"), Some(false));
    let got: Vec<Signal> = fired(&mut w).into_iter().map(|s| s.1).collect();
    assert_eq!(
        got,
        [
            Signal::Touched,
            Signal::Entered,
            Signal::Left,
            Signal::Broken
        ]
    );
}

#[test]
fn wrong_wires_are_named_in_the_error() {
    let e = scene(
        r##"(name: "кнопка", button: (), wires: [(on: Pressed, to: "нет такой", do: Open)])"##,
    )
    .err()
    .unwrap();
    assert!(e.contains("кнопка") && e.contains("нет такой"), "{e}");
    let e = scene(r##"(name: "кнопка", button: (), wires: [(on: Pressed, to: "пол", do: Open)])"##)
        .err()
        .unwrap();
    assert!(e.contains("только для двери") && e.contains("пол"), "{e}");
    let e = scene(r##"(name: "камень", wires: [(on: Pressed, to: "пол", do: Hide)])"##)
        .err()
        .unwrap();
    assert!(e.contains("камень") && e.contains("button"), "{e}");
    let e = scene(r##"(name: "камень", wires: [(on: Touched, do: Hide)])"##)
        .err()
        .unwrap();
    assert!(e.contains("to") && e.contains("tag"), "{e}");
    let e = scene(r##"(name: "дверь", door: (), body: (size: (0.1, 0.1)))"##)
        .err()
        .unwrap();
    assert!(e.contains("неподвижного"), "{e}");
    let e =
        scene(r##"(name: "кнопка", button: (), wires: [(on: Pressed, tag: "никто", do: Hide)])"##)
            .err()
            .unwrap();
    assert!(e.contains("никто"), "{e}");
}

#[test]
fn crate_falls_when_its_shelf_is_hidden() {
    let mut w = scene(
        r##"(name: "часы", timer: (every: 1.0), wires: [(on: Timer, to: "полка", do: Hide)]),
           (name: "полка", at: (0.5, -0.2), shapes: [Rect(at: (0.0, 0.0), size: (0.4, 0.05), color: "#888888", solid: true)]),
           (name: "ящик", at: (0.5, -0.1), body: (size: (0.1, 0.1)))"##,
    )
    .unwrap();
    let t = run(&mut w, 0.0, 0.9);
    let on_shelf = place(&mut w, "ящик").at[1];
    assert!(on_shelf > -0.2, "{on_shelf}");
    run(&mut w, t, 1.0);
    let fell = place(&mut w, "ящик").at[1];
    assert!(fell < -0.6, "ящик висит над спрятанной полкой: {fell}");
}

// --- Скрипты шире (9.10) ---

#[test]
fn trap_springs_after_a_delay_and_hides_again() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true));
    let full = hp(&mut w);
    stand(&mut w, 0.4, 1.0);
    t = run(&mut w, t, 0.3);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true), "выскочили сразу");
    assert_eq!(hp(&mut w), full, "спрятанные шипы ранят");
    t = run(&mut w, t, 0.5);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(false), "не выскочили");
    assert_eq!(hp(&mut w), full - 1, "выскочившие шипы не ранят");
    run(&mut w, t, 1.3);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true), "не спрятались");
}

/// ЛВ.1: плитка с поведением из файла узлов (`trap-nodes.rlogic`) ведёт себя как
/// ловушка на Luau: шипы выскакивают через «Задержку» и прячутся через «Держать».
#[test]
fn trap_made_of_nodes_springs_and_hides_too() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true));
    stand(&mut w, 0.6, 1.0);
    t = run(&mut w, t, 0.15);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true), "выскочили сразу");
    t = run(&mut w, t, 0.3);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(false), "не выскочили");
    run(&mut w, t, 0.9);
    assert_eq!(w.is_hidden("шипы ловушки"), Some(true), "не спрятались");
}

/// Ил.3: пока включён след, отладочный показ несёт сработавшие узлы ловушки из узлов —
/// редактор подсвечивает их на холсте. Без следа список пуст.
#[test]
fn trap_made_of_nodes_reports_fired_nodes() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    assert!(w.debug_view().nodes.is_empty());
    w.set_node_trace(true);
    stand(&mut w, 0.6, 1.0);
    t = run(&mut w, t, 0.5);
    let nodes = w.debug_view().nodes;
    assert!(
        nodes.iter().any(|(_, h)| h.file == "trap-nodes.rlogic"),
        "{nodes:?}"
    );
    assert!(
        nodes.windows(2).all(|p| p[0].0 <= p[1].0),
        "шаги по порядку"
    );
    assert_eq!(
        w.is_hidden("шипы ловушки"),
        Some(false),
        "со следом ловушка та же"
    );
    w.set_node_trace(false);
    run(&mut w, t, 0.2);
    assert!(w.debug_view().nodes.is_empty());
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
}

fn scene_in(dir: &std::path::Path, nodes: &str, scripts: &[(&str, &str)]) -> SceneWorld {
    std::fs::create_dir_all(dir).unwrap();
    for (name, text) in scripts {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let text = format!(
        r##"(format: "reyvec-scene", version: 1, nodes: [
            (name: "герой", at: (-1.5, -0.5), player: (size: (0.14, 0.28))),
            (name: "пол", solids: [(at: (0.0, -0.88), size: (4.0, 0.2))]),
            {nodes}
        ])"##
    );
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

#[test]
fn script_drives_the_scene_through_scene_table() {
    let dir = std::env::temp_dir().join(format!("reyvec-9-10-{}", std::process::id()));
    let mut w = scene_in(
        &dir,
        r##"(name: "мозг", at: (0.0, -0.6), script: "brain.luau", zone: (size: (0.4, 0.6))),
           (name: "кнопка", at: (-1.0, -0.76), button: (size: (0.2, 0.04)),
            wires: [(on: Pressed, to: "мозг", do: Signal)]),
           (name: "дверь", at: (1.0, -0.5), door: (by: (0.0, 0.5), time: 0.1),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.5), color: "#888888", solid: true)]),
           (name: "ящик", at: (1.5, -0.7), body: (size: (0.1, 0.1))),
           (name: "камень", at: (-0.5, -0.75), tags: ["груз"], touch: (0.1, 0.1))"##,
        &[(
            "brain.luau",
            r#"
            function update(me, hero, dt) end
            function on_signal(me, name, from)
                if name == "Pressed" and from == "кнопка" then
                    scene.open("дверь")
                end
            end
            function on_enter(me, hero)
                scene.push("ящик", 3, 2)
                scene.set(scene.tagged("груз")[1], "damage", 2)
                scene.signal(me, "сам себе")
            end
            function on_leave(me, hero)
                scene.close("дверь")
            end
            "#,
        )],
    );
    let mut t = run(&mut w, 0.0, 0.2);
    // Кнопка → сигнал скрипту → дверь открыта.
    stand(&mut w, -1.0, 1.0);
    t = run(&mut w, t, 0.3);
    assert!(w.door("дверь").unwrap().want, "сигнал не дошёл до скрипта");
    // Вошёл в зону мозга — ящик толкнут, камень ранит.
    let crate_x = place(&mut w, "ящик").at[0];
    stand(&mut w, 0.0, 1.0);
    t = run(&mut w, t, 0.3);
    assert!(
        place(&mut w, "ящик").at[0] > crate_x + 0.1,
        "ящик не толкнут"
    );
    assert!(w.props("камень").unwrap().get("damage") == Some(&Prop::Number(2.0)));
    let full = hp(&mut w);
    stand(&mut w, -0.5, 1.0);
    t = run(&mut w, t, 0.1);
    assert!(hp(&mut w) < full, "камень с damage на ходу не ранит");
    // Вышел из зоны — дверь закрывается.
    run(&mut w, t, 0.3);
    assert!(!w.door("дверь").unwrap().want);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn script_asks_for_the_main_menu_once() {
    let dir = std::env::temp_dir().join(format!("reyvec-nv2-{}", std::process::id()));
    let mut w = scene_in(
        &dir,
        r##"(name: "новелла", at: (0.0, 0.0), script: "novella.luau")"##,
        &[(
            "novella.luau",
            r#"
            function update(me, hero, dt)
                if not me.asked then
                    me.asked = true
                    scene.menu()
                end
            end
            "#,
        )],
    );
    assert_eq!(w.snapshot().game.menu, 0);
    let t = run(&mut w, 0.0, 0.2);
    assert_eq!(w.snapshot().game.menu, 1, "скрипт попросил меню");
    run(&mut w, t, 0.3);
    assert_eq!(
        w.snapshot().game.menu,
        1,
        "просьба одна, скрипт помнит своё"
    );
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signal_wire_needs_a_script() {
    let e =
        scene(r##"(name: "кнопка", button: (), wires: [(on: Pressed, to: "пол", do: Signal)])"##)
            .err()
            .unwrap();
    assert!(e.contains("script") && e.contains("пол"), "{e}");
}

// --- 9.10б: заготовки, звук, частицы, тряска, луч ---

fn barrels_out(w: &mut SceneWorld) -> usize {
    (1..=4)
        .filter(|k| place(w, &format!("бочка ~{k}")).opacity > 0.0)
        .count()
}

#[test]
fn barrel_thrower_throws_only_when_the_hero_is_near() {
    let mut w = room();
    // Герой далеко (у старта, 3,4 м): бочек нет.
    let mut t = run(&mut w, 0.0, 2.0);
    assert_eq!(barrels_out(&mut w), 0, "бросает в далёкого героя");
    // Подошёл: бросок сразу и ещё один через паузу 2 с.
    stand(&mut w, -1.5, -1.0);
    t = run(&mut w, t, 0.3);
    assert_eq!(barrels_out(&mut w), 1);
    let thrower = place(&mut w, "бочкарь").at;
    let barrel = (1..=4)
        .map(|k| place(&mut w, &format!("бочка ~{k}")))
        .find(|p| p.opacity > 0.0)
        .unwrap();
    assert!(
        barrel.at[0] > thrower[0],
        "бочка летит не к герою: {:?}",
        barrel.at
    );
    run(&mut w, t, 2.0);
    assert_eq!(barrels_out(&mut w), 2);
    let swings = w
        .events()
        .iter()
        .filter(|(_, e)| {
            matches!(
                e,
                GameEvent::Cue {
                    cue: Cue::Swing,
                    ..
                }
            )
        })
        .count();
    assert!(swings <= 1, "звук броска на каждом шаге: {swings}");
}

/// Зв.1: `scene.sound` с именем файла шлёт событие с номером файла, а снимок несёт
/// полные пути; один файл — один номер. Имя без расширения звука — ошибка скрипта.
#[test]
fn script_asks_for_a_sound_from_a_file() {
    let dir = std::env::temp_dir().join(format!("reyvec-zv1-{}", std::process::id()));
    let script = r#"
        function update(me)
            if not me.done then
                me.done = true
                scene.sound("sounds/clack.wav", me.x, me.y, 0.5)
                scene.sound("sounds/bell.OGG", me.x, me.y)
                scene.sound("sounds/clack.wav", me.x, me.y)
                scene.sound("sounds/song.mp3", me.x, me.y)
            end
        end
    "#;
    let mut w = scene_in(
        &dir,
        r#"(name: "звонок", at: (0.5, 0.0), script: "bell.luau")"#,
        &[("bell.luau", script)],
    );
    run(&mut w, 0.0, 0.1);
    let s = w.snapshot();
    let files: Vec<(u32, f32)> = s
        .events
        .iter()
        .filter_map(|(_, e)| match e {
            GameEvent::Sound { file, power, at } => {
                assert!((at[0] - 0.5).abs() < 1e-4);
                Some((*file, *power))
            }
            _ => None,
        })
        .collect();
    assert_eq!(files, [(0, 0.5), (1, 1.0), (0, 1.0)]);
    assert_eq!(s.sounds.len(), 2);
    assert_eq!(
        std::path::Path::new(&s.sounds[0]),
        dir.join("sounds/clack.wav")
    );
    assert!(s.sounds[1].ends_with("bell.OGG"));
    let errors = s.scripts.errors.join("\n");
    assert!(
        errors.contains("song.mp3") && errors.contains(".wav"),
        "{errors}"
    );
}

#[test]
fn trap_rings_sparks_and_shakes() {
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    stand(&mut w, 0.4, 1.0);
    let mut cues = Vec::new();
    let mut shook = false;
    for _ in 0..60 {
        t = run(&mut w, t, 1.0 / 60.0);
        let s = w.snapshot();
        shook |= s.shake > 0.0;
        for (_, e) in s.draw.events {
            if let GameEvent::Cue {
                cue, sound, burst, ..
            } = e
                && !cues.contains(&(cue, sound, burst))
            {
                cues.push((cue, sound, burst));
            }
        }
    }
    assert!(cues.contains(&(Cue::Metal, true, false)), "{cues:?}");
    assert!(cues.contains(&(Cue::Metal, false, true)), "{cues:?}");
    assert!(shook, "не трясёт");
    // Отклик как обычное событие: звон металла.
    let plain = GameEvent::Cue {
        at: [0.0, 0.0],
        cue: Cue::Metal,
        power: 0.5,
        dir: 0.0,
        sound: true,
        burst: false,
    }
    .plain();
    assert!(matches!(
        plain,
        GameEvent::Impact {
            material: Material::Metal,
            ..
        }
    ));
}

#[test]
fn ray_finds_the_wall_and_names_it() {
    let dir = std::env::temp_dir().join(format!("reyvec-9-10b-{}", std::process::id()));
    let mut w = scene_in(
        &dir,
        r##"(name: "глаз", at: (0.0, -0.5), script: "eye.luau"),
           (name: "стена", at: (1.0, -0.4), shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.8), color: "#888888", solid: true)])"##,
        &[(
            "eye.luau",
            r#"
            function update(me, hero, dt)
                local hit = scene.ray(me.x, me.y, 1, 0, 5)
                me.props.dist = hit and hit.dist or -1
                me.props.what = hit and hit.name or "ничего"
                local up = scene.ray(me.x, me.y, 0, 1, 5)
                me.props.up = up == nil
                local ok = pcall(scene.spawn, "нет такого", 0, 0)
                me.props.spawn_err = not ok
                scene.set(me, "dist", me.props.dist)
                scene.set(me, "what", me.props.what)
                scene.set(me, "up", me.props.up)
                scene.set(me, "spawn_err", me.props.spawn_err)
            end
            "#,
        )],
    );
    run(&mut w, 0.0, 0.1);
    let p = w.props("глаз").unwrap();
    let dist = p.get("dist").and_then(Prop::number).unwrap();
    assert!((dist - 0.9).abs() < 1e-3, "{dist}");
    assert_eq!(p.get("what"), Some(&Prop::Text("стена".into())));
    assert_eq!(p.get("up"), Some(&Prop::Flag(true)));
    assert_eq!(p.get("spawn_err"), Some(&Prop::Flag(true)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn path_platform_rides_waits_and_comes_back() {
    let mut w = scene(
        r##"(name: "лифт", at: (0.0, -0.6),
            path: (points: [(0.0, 0.0), (1.0, 0.0), (1.0, 0.5)], speed: 2.0, wait: 0.25),
            shapes: [Rect(at: (0.0, 0.0), size: (0.4, 0.06), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    // 1 м за 0,5 с, стоит 0,25 с, ещё 0,5 м за 0,25 с.
    let mut t = run(&mut w, 0.0, 0.6);
    let at = place(&mut w, "лифт").at;
    assert!(
        (at[0] - 1.0).abs() < 1e-9 && (at[1] + 0.6).abs() < 1e-9,
        "{at:?}"
    );
    t = run(&mut w, t, 0.5);
    let at = place(&mut w, "лифт").at;
    assert!((at[1] + 0.1).abs() < 1e-9, "не поднялся: {at:?}");
    // Доехал до конца — едет обратно по тем же точкам.
    t = run(&mut w, t, 0.55);
    assert!(place(&mut w, "лифт").at[1] < -0.1, "не поехал обратно");
    let arrived = fired(&mut w)
        .into_iter()
        .filter(|s| s.1 == Signal::Arrived)
        .count();
    assert_eq!(arrived, 3);
    let _ = t;
}

/// Пауза на одной точке (Ил.8б): стоит там, где при записи стояла мышь, на прочих — нет.
#[test]
fn path_platform_stops_where_it_was_told() {
    let mut w = scene(
        r##"(name: "лифт", at: (0.0, -0.6),
            path: (points: [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)], speed: 2.0, stops: [0.0, 0.5]),
            shapes: [Rect(at: (0.0, 0.0), size: (0.4, 0.06), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    // Доехал до второй точки за 0,5 с и стоит ещё 0,5 с.
    let mut t = run(&mut w, 0.0, 0.8);
    let at = place(&mut w, "лифт").at;
    assert!(
        (at[0] - 1.0).abs() < 1e-9,
        "не стоит на второй точке: {at:?}"
    );
    // Потом едет дальше, на третьей не стоит, сразу обратно.
    t = run(&mut w, t, 0.7);
    let at = place(&mut w, "лифт").at;
    assert!(at[0] > 1.0 && at[0] < 2.0, "{at:?}");
    t = run(&mut w, t, 0.4);
    assert!(place(&mut w, "лифт").at[0] < 1.95, "постоял на третьей");
    let _ = t;
    assert!(
        crate::SceneFile::parse(
            r#"(format: "reyvec-scene", version: 1, nodes: [(name: "a", path: (points: [(0.0, 0.0), (1.0, 0.0)], stops: [0.0, 0.0, 1.0]))])"#
        )
        .is_err()
    );
}

/// Ил.8в: скрипт (узел «Поехать») запускает платформу по пути, «Встать» — останавливает;
/// не платформа — ошибка скрипта с именем.
#[test]
fn a_script_starts_and_stops_a_path_platform() {
    let dir = std::env::temp_dir().join(format!("reyvec-ride-{}", std::process::id()));
    let scripts = [(
        "ride.luau",
        r#"function update(me, hero, dt)
            me.t = (me.t or 0) + dt
            if me.t > 0.3 and not me.went then
                me.went = true
                scene.go("плот")
            end
            if me.t > 0.6 and not me.stopped then
                me.stopped = true
                scene.halt("плот")
            end
            if me.t > 0.7 and not me.bad then
                me.bad = true
                scene.go("пульт")
            end
        end"#,
    )];
    let nodes = r##"(name: "пульт", at: (1.5, -0.6), behaviours: [(file: "ride.luau")]),
        (name: "плот", at: (-0.8, 0.2),
            path: (points: [(0.0, 0.0), (3.0, 0.0)], speed: 1.0, run: false),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.06), color: "#888888", solid: true)])"##;
    let mut w = scene_in(&dir, nodes, &scripts);
    let mut t = run(&mut w, 0.0, 0.3);
    assert_eq!(place(&mut w, "плот").at[0], -0.8, "до scene.go стоит");
    t = run(&mut w, t, 0.3);
    let moving = place(&mut w, "плот").at[0];
    assert!(moving > -0.8, "поехал: {moving}");
    t = run(&mut w, t, 0.1);
    let stopped = place(&mut w, "плот").at[0];
    run(&mut w, t, 0.3);
    assert!(
        (place(&mut w, "плот").at[0] - stopped).abs() < 0.03,
        "после scene.halt стоит"
    );
    let errors = w.snapshot().draw.scripts.errors;
    assert!(
        errors.iter().any(|e| e.contains("не ездит по пути")),
        "{errors:?}"
    );
}

#[test]
fn path_platform_runs_while_its_button_is_pressed() {
    let mut w = scene(
        r##"(name: "кнопка", at: (1.5, -0.76), button: (size: (0.3, 0.04)),
            wires: [(on: Pressed, to: "плот", do: Start), (on: Released, to: "плот", do: Stop)]),
           (name: "плот", at: (-0.8, 0.2),
            path: (points: [(0.0, 0.0), (1.5, 0.0)], speed: 1.0, run: false),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.06), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    let mut t = run(&mut w, 0.0, 0.5);
    assert_eq!(place(&mut w, "плот").at[0], -0.8, "без кнопки стоит");
    stand(&mut w, 1.5, 1.0);
    t = run(&mut w, t, 0.5);
    let x = place(&mut w, "плот").at[0];
    assert!(x > -0.5, "кнопка нажата — едет: {x}");
    stand(&mut w, 0.5, 1.0);
    t = run(&mut w, t, 0.1);
    let x = place(&mut w, "плот").at[0];
    run(&mut w, t, 0.5);
    assert_eq!(place(&mut w, "плот").at[0], x, "отпустили — встал");
}

#[test]
fn path_platform_carries_the_hero() {
    let mut w = scene(
        r##"(name: "плот", at: (-0.8, -0.6),
            path: (points: [(0.0, 0.0), (1.5, 0.0)], speed: 1.0),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.06), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    let mut b = reyvec_game::Body::new([-0.8, -0.42]);
    b.facing = 1.0;
    w.set_player_body(b);
    run(&mut w, 0.0, 1.0);
    let x = place(&mut w, "плот").at[0];
    assert!((x - 0.2).abs() < 0.02, "{x}");
    let hero = w.player_body().unwrap().pos[0];
    assert!(
        (hero - x).abs() < 0.05,
        "плот не везёт героя: {hero} против {x}"
    );
}

#[test]
fn checkpoint_moves_the_respawn_and_signals_once() {
    let mut w = scene(
        r##"(name: "старт", at: (-1.2, -0.78), start: true),
           (name: "флажок", at: (0.6, -0.38), checkpoint: (size: (0.3, 0.8)),
            wires: [(on: Reached, to: "огонёк", do: Show)]),
           (name: "огонёк", at: (0.6, 0.1), props: {"hidden": true},
            shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#ffcc44")])"##,
    )
    .unwrap();
    let mut t = run(&mut w, 0.0, 0.3);
    // Точка появления: герой стоит ногами на её месте.
    let start = w.player_spawn().unwrap();
    assert!((start[0] + 1.2).abs() < 1e-9 && (start[1] - (-0.78 + 0.14)).abs() < 1e-9);
    let hero = w.player_body().unwrap().pos;
    assert!((hero[0] + 1.2).abs() < 0.01, "{hero:?}");
    assert_eq!(w.checkpoint("флажок"), Some(false));
    stand(&mut w, 0.6, 1.0);
    t = run(&mut w, t, 0.2);
    assert_eq!(w.checkpoint("флажок"), Some(true));
    assert_eq!(w.is_hidden("огонёк"), Some(false));
    let spawn = w.player_spawn().unwrap();
    assert!((spawn[0] - 0.6).abs() < 1e-9 && (spawn[1] - (-0.78 + 0.14)).abs() < 1e-9);
    // Стоит дальше — сигнал не повторяется.
    run(&mut w, t, 0.5);
    let reached = fired(&mut w)
        .into_iter()
        .filter(|s| s.1 == Signal::Reached)
        .count();
    assert_eq!(reached, 1);
}

/// Пр.2: выход срабатывает, когда герой в него вошёл, и ведёт на названный уровень;
/// герой, который в выходе появился (пришёл с другого уровня), обратно не уходит.
#[test]
fn exit_asks_for_another_level_when_the_hero_walks_in() {
    let text = r##"(name: "старт", at: (-1.2, -0.78), start: true),
           (name: "дверь", at: (0.6, -0.38),
            exit: (to: "scenes/next.rscene", point: "вход", size: (0.3, 0.8)))"##;
    let mut w = scene(text).unwrap();
    let t = run(&mut w, 0.0, 0.3);
    assert_eq!(w.travel(), None, "герой далеко");
    stand(&mut w, 0.6, 1.0);
    run(&mut w, t, 0.2);
    let wish = w.travel().expect("вошёл в выход");
    assert_eq!(
        (wish.level.as_str(), wish.point.as_str()),
        ("scenes/next.rscene", "вход")
    );

    // Пришёл с другого уровня к этой же двери: стоит в выходе, но назад не уходит.
    let mut w = scene(text).unwrap();
    assert!(w.arrive("дверь"));
    assert!(!w.arrive("нет такого"));
    let t = run(&mut w, 0.0, 0.5);
    let hero = w.player_body().unwrap().pos;
    assert!((hero[0] - 0.6).abs() < 0.05, "{hero:?}");
    assert_eq!(w.travel(), None);
    // Вышел и вернулся — уходит.
    stand(&mut w, -1.2, 1.0);
    let t = run(&mut w, t, 0.2);
    assert_eq!(w.travel(), None);
    stand(&mut w, 0.6, 1.0);
    run(&mut w, t, 0.2);
    assert!(w.travel().is_some());
    // Пр.6: хозяин без переходов забыл просьбу — стоя в выходе, герой не просит снова,
    // а выйдя и вернувшись, просит.
    w.forget_travel();
    let t = run(&mut w, t + 0.2, 0.2);
    assert_eq!(w.travel(), None);
    stand(&mut w, -1.2, 1.0);
    let t = run(&mut w, t, 0.2);
    stand(&mut w, 0.6, 1.0);
    run(&mut w, t, 0.2);
    assert!(w.travel().is_some());
}

/// Пр.2: провод `Travel` ведёт на уровень выхода-цели без касания самого выхода; цель
/// без выхода — ошибка файла, как у остальных действий.
#[test]
fn travel_wire_uses_the_exit_of_its_target() {
    let mut w = scene(
        r##"(name: "плита", at: (0.6, -0.76), button: (size: (0.2, 0.04)),
            wires: [(on: Pressed, to: "люк", do: Travel)]),
           (name: "люк", at: (3.0, 2.0), exit: (to: "scenes/next.rscene", point: "вход"))"##,
    )
    .unwrap();
    let t = run(&mut w, 0.0, 0.3);
    assert_eq!(w.travel(), None);
    stand(&mut w, 0.6, 1.0);
    run(&mut w, t, 0.3);
    assert_eq!(
        w.travel().expect("плита нажата").level,
        "scenes/next.rscene"
    );

    let Err(e) = scene(
        r##"(name: "плита", button: (size: (0.2, 0.04)),
            wires: [(on: Pressed, to: "камень", do: Travel)]),
           (name: "камень")"##,
    ) else {
        panic!("провод к предмету без выхода принят");
    };
    assert!(e.to_string().contains("exit"), "{e}");
}

/// Зв.4: провод `Play` играет файл предмета-цели из его места.
#[test]
fn play_wire_plays_the_sound_of_its_target() {
    let mut w = scene(
        r##"(name: "плита", at: (0.6, -0.76), button: (size: (0.2, 0.04)),
            wires: [(on: Pressed, to: "колокол", do: Play)]),
           (name: "колокол", at: (2.0, 0.5), sound: (file: "sounds/clack.wav", power: 0.5))"##,
    )
    .unwrap();
    let t = run(&mut w, 0.0, 0.3);
    stand(&mut w, 0.6, 1.0);
    // События лежат в снимке 16 шагов: смотрим сразу после нажатия.
    run(&mut w, t, 0.15);
    let scene_now = w.snapshot();
    let played: Vec<_> = scene_now
        .events
        .iter()
        .filter_map(|(_, e)| match e {
            GameEvent::Sound { at, file, power } => Some((*at, *file, *power)),
            _ => None,
        })
        .collect();
    assert_eq!(played.len(), 1, "{played:?}");
    let (at, file, power) = played[0];
    assert!(
        (at[0] - 2.0).abs() < 1e-4 && (at[1] - 0.5).abs() < 1e-4,
        "{at:?}"
    );
    assert_eq!(power, 0.5);
    assert!(scene_now.sounds[file as usize].ends_with("clack.wav"));

    let Err(e) = scene(r##"(name: "колокол", sound: (file: "metal"))"##) else {
        panic!("звук без файла принят");
    };
    assert!(e.contains("sound"), "{e}");
}

#[test]
fn exit_needs_a_level() {
    let Err(e) = scene(r##"(name: "дверь", exit: (point: "вход"))"##) else {
        panic!("выход без уровня принят");
    };
    assert!(e.to_string().contains("exit"), "{e}");
}

#[test]
fn counter_lock_opens_when_all_plates_are_pressed() {
    let mut w = scene(
        r##"(name: "плита 1", at: (-0.6, -0.76), button: (size: (0.2, 0.04)), tags: ["плита"],
            wires: [(on: Pressed, to: "замок", do: Count), (on: Released, to: "замок", do: Uncount)]),
           (name: "плита 2", at: (0.6, -0.76), button: (size: (0.2, 0.04)), tags: ["плита"],
            wires: [(on: Pressed, to: "замок", do: Count), (on: Released, to: "замок", do: Uncount)]),
           (name: "ящик", at: (0.6, -0.3), body: (size: (0.12, 0.12))),
           (name: "замок", counter: (need: 2),
            wires: [(on: Unlocked, to: "дверь", do: Open), (on: Locked, to: "дверь", do: Close)]),
           (name: "дверь", at: (1.6, -0.5), door: (by: (0.0, 0.5), time: 0.2),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.5), color: "#888888", solid: true)])"##,
    )
    .unwrap();
    let mut t = run(&mut w, 0.0, 1.0);
    assert_eq!(
        w.counter("замок").unwrap().count,
        1,
        "ящик давит вторую плиту"
    );
    assert!(!w.door("дверь").unwrap().want);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.5);
    assert_eq!(w.counter("замок").unwrap().count, 2);
    assert_eq!(
        w.door("дверь").unwrap().open,
        1.0,
        "обе плиты нажаты — открыта"
    );
    stand(&mut w, -1.4, 1.0);
    run(&mut w, t, 0.5);
    assert_eq!(w.counter("замок").unwrap().count, 1);
    assert!(!w.door("дверь").unwrap().want, "сошёл с плиты — закрылась");
}

#[test]
fn new_parts_report_mistakes_in_the_file() {
    for (nodes, want) in [
        (
            r##"(name: "п", path: (points: [(0.0, 0.0)]))"##,
            "от 2 до 64 точек",
        ),
        (
            r##"(name: "к", button: (), wires: [(on: Pressed, to: "п", do: Count)]),
               (name: "п", at: (0.0, 0.0))"##,
            "только для счётчика-замка",
        ),
        (
            r##"(name: "к", button: (), wires: [(on: Pressed, to: "п", do: Start)]),
               (name: "п", at: (0.0, 0.0))"##,
            "только для платформы по пути",
        ),
        (r##"(name: "з", counter: (need: 0))"##, "need 0"),
        (
            r##"(name: "а", start: true), (name: "б", start: true)"##,
            "точка появления в сцене одна",
        ),
        (
            r##"(name: "ф", wires: [(on: Reached, to: "ф", do: Hide)])"##,
            "только у предмета с checkpoint",
        ),
    ] {
        let err = scene(nodes).err().unwrap_or_default();
        assert!(err.contains(want), "{nodes}: {err}");
    }
}

fn puzzle() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("puzzle-room.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

#[test]
fn puzzle_room_can_be_solved() {
    let mut w = puzzle();
    let mut t = run(&mut w, 0.0, 0.5);
    assert!((w.player_body().unwrap().pos[0] + 5.2).abs() < 0.01);
    // Ящик на плиту у двери, герой на дальнюю — дверь открылась и остаётся открытой.
    assert!(w.move_body("ящик", [-1.85, -0.65]));
    stand(&mut w, -3.2, 1.0);
    t = run(&mut w, t, 1.5);
    assert_eq!(w.counter("замок").unwrap().count, 2);
    assert_eq!(w.is_hidden("огонёк 1"), Some(false));
    assert_eq!(w.is_hidden("огонёк 2"), Some(false));
    assert_eq!(w.door("дверь").unwrap().open, 1.0);
    stand(&mut w, -2.6, 1.0);
    t = run(&mut w, t, 0.5);
    assert!(
        w.door("дверь").unwrap().want,
        "сошёл с плиты — дверь всё равно открыта"
    );
    // Флажок 1, потом падение на шипы — появился у флажка.
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.3);
    assert_eq!(w.checkpoint("флажок 1"), Some(true));
    w.set_player_body(reyvec_game::Body::new([1.5, -1.3]));
    t = run(&mut w, t, 0.5);
    let x = w.player_body().unwrap().pos[0];
    assert!((x + 0.6).abs() < 0.05, "не появился у флажка: {x}");
    // Лифт ездит сам и довозит до верха.
    let mut top = f64::MIN;
    for _ in 0..60 {
        t = run(&mut w, t, 0.1);
        top = top.max(place(&mut w, "лифт").at[1]);
    }
    assert!((top - 0.57).abs() < 1e-6, "{top}");
}

/// Спрятан ли вложенный предмет `child` у предмета `parent`.
fn inner_hidden(w: &mut SceneWorld, parent: &str, child: &str) -> bool {
    use bevy_ecs::hierarchy::Children;
    use bevy_ecs::name::Name;
    let p = w.find(parent).unwrap();
    let world = w.world_mut();
    let c = world
        .get::<Children>(p)
        .unwrap()
        .iter()
        .find(|c| world.get::<Name>(**c).is_some_and(|n| n.as_str() == child))
        .copied()
        .unwrap();
    world.get::<Hidden>(c).is_some()
}

#[test]
fn parts_are_inserted_by_one_line_and_overridden() {
    let dir = std::env::temp_dir().join(format!("reyvec-9-11b-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::write(
        dir.join("parts/box.ron"),
        r##"(name: "коробка", depth: 2, props: {"вес": 1, "цвет": "#ffffff"}, tags: ["вещь"],
            body: (size: (0.1, 0.1)),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#c08a50")])"##,
    )
    .unwrap();
    std::fs::write(
        dir.join("parts/big.ron"),
        r##"(part: "parts/box.ron", name: "большая", scale: 2.0, props: {"вес": 4})"##,
    )
    .unwrap();
    let text = r##"(format: "reyvec-scene", version: 1, nodes: [
        (part: "parts/box.ron", at: (1.0, 0.5), props: {"вес": 3}, tags: ["своё"]),
        (part: "parts/big.ron", name: "сундук", at: (-1.0, 0.5)),
    ])"##;
    let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
    let (a, b) = (&file.nodes[0], &file.nodes[1]);
    assert_eq!(a.name, "коробка", "имя не задано — берётся у детали");
    assert_eq!(a.at, (1.0, 0.5));
    assert_eq!(a.depth, 2.0);
    assert!(a.body.is_some() && a.shapes.len() == 1);
    assert_eq!(a.props.get("вес"), Some(&Prop::Number(3.0)));
    assert_eq!(a.props.get("цвет"), Some(&Prop::Text("#ffffff".into())));
    assert_eq!(a.tags, ["вещь", "своё"]);
    assert_eq!(a.part, None);
    // Деталь из детали.
    assert_eq!(b.name, "сундук");
    assert_eq!(b.scale, 2.0);
    assert_eq!(b.props.get("вес"), Some(&Prop::Number(4.0)));
    assert!(b.body.is_some());

    // Ошибки называют деталь.
    for (nodes, want) in [
        (
            r##"(part: "parts/нет.ron")"##,
            "деталь «parts/нет.ron»: не прочитать",
        ),
        (r##"(part: "parts/loop.ron")"##, "нет ли круга"),
        (
            r##"(part: "parts/bad.ron")"##,
            "деталь «parts/bad.ron», строка 1",
        ),
    ] {
        std::fs::write(dir.join("parts/loop.ron"), r##"(part: "parts/loop.ron")"##).unwrap();
        std::fs::write(dir.join("parts/bad.ron"), r##"(колесо: 1)"##).unwrap();
        let text = format!(r##"(format: "reyvec-scene", version: 1, nodes: [{nodes}])"##);
        let e = SceneFile::parse_in(&text, Some(&dir))
            .unwrap_err()
            .to_string();
        assert!(e.contains(want), "{e}");
    }
    let e = SceneFile::parse(
        r##"(format: "reyvec-scene", version: 1, nodes: [(part: "parts/box.ron")])"##,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("папки сцены"), "{e}");
}

#[test]
fn each_copy_of_a_part_lights_its_own_flag() {
    let mut w = puzzle();
    let mut t = run(&mut w, 0.0, 0.3);
    assert!(inner_hidden(&mut w, "флажок 1", "огонь"));
    assert!(inner_hidden(&mut w, "флажок 2", "огонь"));
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.2);
    assert!(
        !inner_hidden(&mut w, "флажок 1", "огонь"),
        "свой огонь зажёгся"
    );
    assert!(inner_hidden(&mut w, "флажок 2", "огонь"), "чужой — нет");
    // Финиш: свой вложенный огонь.
    assert!(inner_hidden(&mut w, "финиш", "огни"));
    w.set_player_body(reyvec_game::Body::new([5.3, 0.74]));
    run(&mut w, t, 0.3);
    assert!(!inner_hidden(&mut w, "финиш", "огни"));
}

#[test]
fn save_and_load_put_everything_back() {
    let mut w = puzzle();
    let mut t = run(&mut w, 0.0, 0.5);
    // Открыли дверь, коснулись флажка, включили плот.
    assert!(w.move_body("ящик", [-1.85, -0.65]));
    stand(&mut w, -3.2, 1.0);
    t = run(&mut w, t, 1.5);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.3);
    let e = w.find("плот").unwrap();
    w.world_mut().get_mut::<Mover>(e).unwrap().run = true;
    run(&mut w, t, 0.7);
    let state = w.save();
    let text = state.to_text();
    let back = SaveState::parse(&text).unwrap();
    assert_eq!(back, state, "текст читается обратно тем же");
    let raft = place(&mut w, "плот").at;

    // Новый мир из того же файла: всё как в начале.
    let mut fresh = puzzle();
    let mut t2 = run(&mut fresh, 0.0, 0.2);
    assert!(!fresh.door("дверь").unwrap().want);
    fresh.load(&back).unwrap();
    t2 = run(&mut fresh, t2, 1.0 / 60.0);
    assert!(fresh.door("дверь").unwrap().want, "дверь открыта");
    assert_eq!(fresh.door("дверь").unwrap().open, 1.0);
    assert_eq!(
        fresh.counter("замок").unwrap().count,
        1,
        "ящик на плите, герой сошёл"
    );
    assert_eq!(fresh.checkpoint("флажок 1"), Some(true));
    assert!(
        !inner_hidden(&mut fresh, "флажок 1", "огонь"),
        "огонь флажка горит"
    );
    assert_eq!(
        fresh.is_hidden("огонёк 1"),
        Some(true),
        "герой сошёл с дальней плиты"
    );
    assert_eq!(
        fresh.is_hidden("огонёк 2"),
        Some(false),
        "ящик на плите у двери"
    );
    let spawn = fresh.player_spawn().unwrap();
    assert!(
        (spawn[0] + 0.6).abs() < 1e-9,
        "появление у флажка: {spawn:?}"
    );
    let hero = fresh.player_body().unwrap().pos;
    assert!((hero[0] + 0.6).abs() < 0.05, "{hero:?}");
    let x = place(&mut fresh, "плот").at[0];
    assert!(
        (x - raft[0]).abs() < 0.02,
        "плот на месте: {x} против {}",
        raft[0]
    );
    run(&mut fresh, t2, 0.3);
    assert!(place(&mut fresh, "плот").at[0] != x, "плот едет дальше");
    // Ящик на плите у двери.
    let lit = fresh.button("плита у двери").unwrap().pressed;
    assert!(lit, "ящик давит плиту после загрузки");
}

#[test]
fn save_from_another_scene_is_refused() {
    let mut room = room();
    run(&mut room, 0.0, 0.2);
    let state = room.save();
    let mut w = puzzle();
    run(&mut w, 0.0, 0.2);
    let e = w.load(&state).unwrap_err();
    assert!(e.contains("другой сцены"), "{e}");
    assert!(!w.door("дверь").unwrap().want, "мир не тронут");
    let e = SaveState::parse(r#"(format: "другое", version: 1)"#).unwrap_err();
    assert!(e.contains("reyvec-save"), "{e}");
}

#[test]
fn script_fields_are_saved_and_sleepers_forgotten() {
    let dir = std::env::temp_dir().join(format!("reyvec-9-12b-{}", std::process::id()));
    let nodes = r##"(name: "счётчик", at: (0.0, -0.6), script: "count.luau"),
        (name: "соня", at: (0.5, -0.6), script: "sleepy.luau")"##;
    let scripts = [
        (
            "sleepy.luau",
            r#"function update(me, hero, dt)
            me.k = (me.k or 0) + 1
            wait(100)
        end"#,
        ),
        (
            "count.luau",
            r#"function update(me, hero, dt)
            me.n = (me.n or 0) + 1
            me.name_seen = me.name
            me.ok = true
            me.list = { 1, 2 }
        end"#,
        ),
    ];
    let mut w = scene_in(&dir, nodes, &scripts);
    run(&mut w, 0.0, 0.5);
    let state = w.save();
    let item = state.items.iter().find(|i| i.name == "счётчик").unwrap();
    let saved = item.script.clone().unwrap();
    let n = saved.get("n").and_then(Prop::number).unwrap();
    assert!(n >= 29.0, "{n}");
    assert_eq!(saved.get("ok"), Some(&Prop::Flag(true)));
    assert_eq!(saved.get("name_seen"), Some(&Prop::Text("счётчик".into())));
    assert!(!saved.contains_key("list"), "таблицы не сохраняются");
    assert!(!saved.contains_key("x"), "поля движка не сохраняются");

    let mut fresh = scene_in(&dir, nodes, &scripts);
    run(&mut fresh, 0.0, 0.05);
    fresh
        .load(&SaveState::parse(&state.to_text()).unwrap())
        .unwrap();
    let again = fresh.save();
    let got = again.items.iter().find(|i| i.name == "счётчик").unwrap();
    assert_eq!(
        got.script.as_ref().unwrap().get("n"),
        Some(&Prop::Number(n))
    );
    run(&mut fresh, 0.05, 1.0 / 60.0);
    let next = fresh.save();
    let got = next.items.iter().find(|i| i.name == "счётчик").unwrap();
    assert_eq!(
        got.script.as_ref().unwrap().get("n"),
        Some(&Prop::Number(n + 1.0)),
        "скрипт продолжает со своего числа"
    );
    // Соня спала в wait(100): после загрузки её сон забыт, update идёт снова.
    let k = |s: &SaveState| {
        s.items
            .iter()
            .find(|i| i.name == "соня")
            .and_then(|i| i.script.as_ref()?.get("k").and_then(Prop::number))
    };
    assert_eq!(k(&state), Some(1.0));
    assert_eq!(k(&next), Some(2.0), "сон после загрузки забыт");
}

fn example_level(name: &str) -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join(name);
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

/// Пр.2, уровни примера: герой доходит до двери двора, просьба ведёт в погреб; в погребе
/// он появляется у двери и стоит на полу, а обратно уходит, только выйдя и войдя снова.
#[test]
fn example_levels_lead_to_each_other() {
    let mut yard = example_level("level-yard.rscene");
    let t = run(&mut yard, 0.0, 0.5);
    assert_eq!(yard.travel(), None);
    walk(&mut yard, t, 2.4, 6.0);
    let wish = yard.travel().expect("дошёл до двери");
    // Путь уровня — от папки проекта, а она на уровень выше папки сцен.
    let root = std::path::Path::new(EXAMPLE_DIR).parent().unwrap();
    assert!(root.join(&wish.level).is_file(), "{}", wish.level);
    assert_eq!(wish.level, "scenes/level-cellar.rscene");

    let mut cellar = example_level("level-cellar.rscene");
    assert!(cellar.arrive(&wish.point), "нет «{}»", wish.point);
    let t = run(&mut cellar, 0.0, 1.0);
    let hero = cellar.player_body().unwrap();
    assert!((hero.pos[0] + 2.4).abs() < 0.05, "{:?}", hero.pos);
    assert!(
        hero.pos[1] > -0.75 && hero.pos[1] < -0.5,
        "на полу: {:?}",
        hero.pos
    );
    assert_eq!(cellar.travel(), None, "стоит в двери — не уходит");
    let t = walk(&mut cellar, t, -1.5, 3.0);
    assert_eq!(cellar.travel(), None);
    walk(&mut cellar, t, -2.4, 3.0);
    let back = cellar.travel().expect("вошёл снова");
    assert_eq!(back.level, "scenes/level-yard.rscene");
    assert!(yard.find(&back.point).is_some());
}

/// Пр.3: героев несколько — каждый несёт своё здоровье (по имени), управляется тот же,
/// кто управлялся; здоровье не больше наибольшего у героя нового уровня.
#[test]
fn carry_is_per_hero_and_keeps_who_is_led() {
    let mut a = two_heroes();
    let carry = a.carry();
    assert_eq!(carry.heroes.len(), 2);
    assert_eq!(carry.heroes[0].name, "герой");
    assert!(carry.heroes[0].controlled && !carry.heroes[1].controlled);
    let came = crate::Carry {
        heroes: vec![
            crate::HeroCarry {
                name: "робот".into(),
                hp: 3,
                controlled: true,
            },
            crate::HeroCarry {
                name: "герой".into(),
                hp: 99,
                controlled: false,
            },
        ],
    };
    a.set_carry(&came);
    let now = a.carry();
    assert_eq!((now.heroes[0].hp, now.heroes[0].controlled), (5, false));
    assert_eq!((now.heroes[1].hp, now.heroes[1].controlled), (3, true));
}

/// Зв.3: музыка уровня из файла сцены попадает в снимок полным путём к существующему
/// файлу; у двора и погреба она разная.
#[test]
fn example_levels_have_their_own_music() {
    let mut names = Vec::new();
    for level in ["level-yard.rscene", "level-cellar.rscene"] {
        let mut w = example_level(level);
        run(&mut w, 0.0, 0.1);
        let music = w.snapshot().music.clone().expect("музыка уровня");
        assert!(std::path::Path::new(&*music).is_file(), "{music}");
        names.push(music);
    }
    assert_ne!(names[0], names[1]);
}

/// Зф.1: акустика уровня из файла попадает в снимок (во дворе открыто, в погребе
/// гулко), скрипт `scene.acoustics` меняет её, а без заготовки возвращает файловую.
#[test]
fn acoustics_come_from_the_level_file_and_scripts() {
    use reyvec_frame::Acoustics;
    let mut yard = example_level("level-yard.rscene");
    run(&mut yard, 0.0, 0.1);
    assert_eq!(yard.snapshot().acoustics, Acoustics::OPEN);
    let mut cellar = example_level("level-cellar.rscene");
    run(&mut cellar, 0.0, 0.1);
    assert_eq!(cellar.snapshot().acoustics, Acoustics::CAVE);

    let dir = std::env::temp_dir().join(format!("reyvec-zf1-{}", std::process::id()));
    let script = r#"
        function update(me)
            me.t = (me.t or 0) + 1
            if me.t == 2 then scene.acoustics("hall", { echo = 0.6 }) end
            if me.t == 4 then scene.acoustics("болото") end
            if me.t == 6 then scene.acoustics() end
        end
    "#;
    let mut w = scene_in(
        &dir,
        r#"(name: "эхо", at: (0.0, 0.0), script: "echo.luau")"#,
        &[("echo.luau", script)],
    );
    let mut seen = Vec::new();
    let mut t = 0.0;
    for _ in 0..8 {
        t = run(&mut w, t, 1.0 / 60.0);
        seen.push(w.snapshot().acoustics);
    }
    let hall = Acoustics {
        echo: 0.6,
        ..Acoustics::HALL
    };
    assert!(seen.contains(&hall), "{seen:?}");
    // Неизвестное имя не ломает игру: акустика остаётся прежней.
    let after_typo = seen.iter().position(|a| *a == hall).unwrap();
    assert_eq!(*seen.last().unwrap(), Acoustics::OPEN, "{seen:?}");
    assert!(
        seen[after_typo..]
            .iter()
            .all(|a| *a == hall || *a == Acoustics::OPEN)
    );

    let bad =
        SceneFile::parse(r#"(format: "reyvec-scene", version: 1, acoustics: "болото", nodes: [])"#)
            .unwrap_err();
    assert!(
        bad.message.contains("acoustics") && bad.message.contains("cave"),
        "{bad}"
    );
}

/// Зф.2: пока уши героя в зоне с акустикой — её акустика (в пещере внутри зала —
/// пещера), вышел — снова как у уровня; ошибка в имени у зоны — ошибка файла.
#[test]
fn zones_change_acoustics_where_the_hero_stands() {
    use reyvec_frame::Acoustics;
    let dir = std::env::temp_dir().join(format!("reyvec-zf2-{}", std::process::id()));
    let mut w = scene_in(
        &dir,
        r#"(name: "зал", at: (0.5, -0.5), zone: (size: (2.0, 1.0), acoustics: "hall")),
           (name: "пещера", at: (1.2, -0.5), zone: (size: (0.4, 1.0), acoustics: (like: "cave", echo: 0.8)))"#,
        &[],
    );
    let mut at = |x: f64| {
        let mut body = w.player_body().unwrap();
        body.pos = [x, -0.64];
        body.vel = [0.0, 0.0];
        w.set_player_body(body);
        run(&mut w, 0.0, 1.0 / 60.0);
        w.snapshot().acoustics
    };
    assert_eq!(at(-1.5), Acoustics::OPEN, "вне зон — как у уровня");
    assert_eq!(at(0.0), Acoustics::HALL);
    let cave = at(1.2);
    assert_eq!((cave.echo, cave.room), (0.8, Acoustics::CAVE.room));
    assert_eq!(at(-1.5), Acoustics::OPEN);

    let bad = SceneFile::parse(
        r#"(format: "reyvec-scene", version: 1, nodes: [
            (name: "грот", zone: (acoustics: "болото")),
        ])"#,
    )
    .unwrap_err();
    assert!(
        bad.message.contains("грот") && bad.message.contains("болото"),
        "{bad}"
    );
}

fn two_heroes() -> SceneWorld {
    let path = std::path::Path::new(EXAMPLE_DIR).join("two-heroes.rscene");
    let text = std::fs::read_to_string(&path).unwrap();
    let file = SceneFile::parse_in(&text, Some(std::path::Path::new(EXAMPLE_DIR))).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

/// Ведёт управляемого героя стрелками к `x` (не дольше `seconds`).
fn walk(w: &mut SceneWorld, mut t: f64, x: f64, seconds: f64) -> f64 {
    use reyvec_game::{Action, InputFrame};
    for _ in 0..(seconds * 60.0) as usize {
        let at = w.player_body().unwrap().pos[0];
        if (at - x).abs() < 0.04 {
            break;
        }
        let a = if at < x { Action::Right } else { Action::Left };
        w.set_input(InputFrame::new(&[a], &[]));
        t = run(w, t, 1.0 / 60.0);
    }
    w.set_input(InputFrame::default());
    run(w, t, 0.4)
}

fn switch(w: &mut SceneWorld, t: f64) -> f64 {
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(&[], &[Action::Switch]));
    let t = run(w, t, 1.0 / 60.0);
    w.set_input(InputFrame::default());
    t
}

#[test]
fn input_goes_only_to_the_controlled_hero_and_tab_switches() {
    let mut w = two_heroes();
    let mut t = run(&mut w, 0.0, 0.5);
    let start = w.heroes();
    assert_eq!(start.len(), 2);
    assert!(start[0].1 && !start[1].1, "управляется первый по файлу");
    // Бежит герой, робот стоит.
    t = walk(&mut w, t, -3.3, 2.0);
    let now = w.heroes();
    assert!((now[0].0.pos[0] + 3.3).abs() < 0.06, "{:?}", now[0].0.pos);
    assert!(
        (now[1].0.pos[0] - start[1].0.pos[0]).abs() < 1e-6,
        "робот стоит"
    );
    // Tab — управление и камера у робота.
    t = switch(&mut w, t);
    assert!(w.heroes()[1].1 && !w.heroes()[0].1);
    let view = w.snapshot().player.unwrap();
    assert!(
        (f64::from(view.at[0]) - start[1].0.pos[0]).abs() < 0.01,
        "{view:?}"
    );
    assert_eq!(view.size, [0.16, 0.2]);
    let hero_x = w.heroes()[0].0.pos[0];
    t = walk(&mut w, t, -2.6, 2.0);
    // Робот быстрый: тормозит дальше.
    assert!(
        (w.heroes()[1].0.pos[0] + 2.6).abs() < 0.3,
        "{:?}",
        w.heroes()[1].0.pos
    );
    assert!(
        (w.heroes()[0].0.pos[0] - hero_x).abs() < 1e-6,
        "теперь стоит герой"
    );
    // Робот быстрее героя и прыгает ниже.
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(&[Action::Jump], &[Action::Jump]));
    let mut top = f64::MIN;
    for _ in 0..40 {
        t = run(&mut w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[Action::Jump], &[]));
        top = top.max(w.heroes()[1].0.pos[1]);
    }
    w.set_input(InputFrame::default());
    assert!(top - start[1].0.pos[1] < 0.3, "низкий прыжок робота: {top}");
    // Ещё Tab — снова герой.
    t = run(&mut w, t, 1.0);
    switch(&mut w, t);
    assert!(w.heroes()[0].1);
}

#[test]
fn robot_has_own_bones_and_its_wheel_rolls() {
    let mut w = two_heroes();
    let mut t = run(&mut w, 0.0, 0.3);
    t = switch(&mut w, t);
    let wheel = |w: &mut SceneWorld| {
        let robot = w.find("робот").unwrap();
        let mut q = w.world_mut().query::<(&crate::world::BoneOf, &Placement)>();
        let all: Vec<_> = q
            .iter(w.world_mut())
            .filter(|(b, _)| b.owner == robot)
            .map(|(b, p)| (b.bone, p.angle - b.base.angle))
            .collect();
        assert_eq!(all.len(), 3, "корпус, колесо, антенна: {all:?}");
        all.iter().find(|(b, _)| *b == 1).unwrap().1
    };
    let before = wheel(&mut w);
    // Едет вправо: колесо поворачивается по часовой (угол убывает), сколько проехал —
    // столько и оборотов по ободу.
    let x0 = w.heroes()[1].0.pos[0];
    use reyvec_game::{Action, InputFrame};
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    let mut turned = 0.0;
    let mut last = before;
    for _ in 0..20 {
        t = run(&mut w, t, 1.0 / 60.0);
        let a = wheel(&mut w);
        turned += (a - last + 540.0).rem_euclid(360.0) - 180.0;
        last = a;
    }
    let path = w.heroes()[1].0.pos[0] - x0;
    let want = -360.0 * path / 0.377;
    assert!(path > 0.3, "{path}");
    // Бег начинается с доли шага 0,15 (первый шаг ноги — почти сразу), это 54° сверху.
    assert!(
        (turned - want + 54.0).abs() < 25.0,
        "колесо {turned}°, по пути {want}°"
    );
}

#[test]
fn two_heroes_open_the_door_for_each_other_and_save_who_is_controlled() {
    let mut w = two_heroes();
    let mut t = run(&mut w, 0.0, 0.3);
    // Робот на плиту перед дверью — дверь открылась, герой проходит.
    t = switch(&mut w, t);
    t = walk(&mut w, t, -2.0, 3.0);
    t = run(&mut w, t, 1.0);
    assert_eq!(w.door("дверь").unwrap().open, 1.0);
    t = switch(&mut w, t);
    t = walk(&mut w, t, 0.0, 4.0);
    assert!(w.heroes()[0].0.pos[0] > -0.1, "герой за дверью");
    // Герой на плите за дверью — робот тоже проходит.
    t = switch(&mut w, t);
    t = walk(&mut w, t, 0.6, 4.0);
    assert!(
        w.heroes()[1].0.pos[0] > 0.5,
        "робот за дверью: {:?}",
        w.heroes()[1].0.pos
    );
    // Сохранение помнит, кем управляли.
    let saved = w.save();
    assert_eq!(saved.heroes.len(), 2);
    assert!(saved.heroes[1].controlled && saved.hero.is_none());
    let mut fresh = two_heroes();
    run(&mut fresh, 0.0, 0.1);
    fresh
        .load(&SaveState::parse(&saved.to_text()).unwrap())
        .unwrap();
    assert!(fresh.heroes()[1].1);
    assert!((fresh.player_body().unwrap().pos[0] - w.heroes()[1].0.pos[0]).abs() < 1e-9);
    let _ = t;
}

/// Стадия задания «Двое за дверью» и есть ли у него награда.
fn door_quest(w: &SceneWorld) -> (reyvec_story::Status, String) {
    let s = w.story().unwrap();
    let h = lock_story(&s);
    let q = h.story.quest_state(&h.state, "dver");
    (q.status, q.stage)
}

#[test]
fn door_quest_follows_scene_events_and_lights_the_reward() {
    use reyvec_story::Status;
    let mut w = two_heroes();
    let mut t = run(&mut w, 0.0, 0.3);
    assert_eq!(door_quest(&w).0, Status::None);
    assert_eq!(w.is_hidden("награда"), Some(true));
    // Робот на плите — задание началось, дверь открылась — стадия «вдвоём».
    t = switch(&mut w, t);
    t = walk(&mut w, t, -2.0, 3.0);
    t = run(&mut w, t, 1.0);
    assert_eq!(door_quest(&w), (Status::Active, "vdvoem".into()));
    t = switch(&mut w, t);
    t = walk(&mut w, t, 0.0, 4.0);
    assert_eq!(door_quest(&w), (Status::Active, "naverh".into()));
    assert_eq!(w.is_hidden("награда"), Some(true));
    // Герой в финише (ставим прямо в зону) — задание выполнено, сюжет зажёг награду.
    w.set_player_body(reyvec_game::Body::new([3.6, -0.1]));
    run(&mut w, t, 0.3);
    assert_eq!(door_quest(&w).0, Status::Done);
    assert_eq!(w.is_hidden("награда"), Some(false));
    {
        let s = w.story().unwrap();
        let h = lock_story(&s);
        assert_eq!(
            h.state.vars["dvoe.proshli"],
            reyvec_story::Value::Bool(true)
        );
        assert!(h.problems.is_empty(), "{:?}", h.problems);
    }
    // После загрузки сохранения награда на месте.
    let saved = w.save();
    let mut fresh = two_heroes();
    run(&mut fresh, 0.0, 0.1);
    fresh
        .load(&SaveState::parse(&saved.to_text()).unwrap())
        .unwrap();
    run(&mut fresh, 0.0, 0.1);
    assert_eq!(door_quest(&fresh).0, Status::Done);
    assert_eq!(fresh.is_hidden("награда"), Some(false));
}

/// Папка со сценой и сюжетом для проверок 9.14: переменная `lampa.svet` и задание «ящик».
fn story_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reyvec-9-14-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("story/quests")).unwrap();
    std::fs::write(
        dir.join("story/vars.rvars"),
        r#"(format: "reyvec-story-vars", version: 1, vars: {"lampa.svet": false})"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("story/quests/yashik.ron"),
        r#"(format: "reyvec-quest", version: 1, id: "yashik", title: "Ящик",
            start_on: (signal: "Entered", from: "склад"),
            stages: [(id: "vzyat", journal: "Поднять ящик.",
                goals: [(id: "y", text: "Ящик", on: (signal: "Taken", from: "ящик"))])])"#,
    )
    .unwrap();
    dir
}

#[test]
fn scene_items_follow_story_conditions_both_ways() {
    let dir = story_dir("links");
    let mut w = scene_in(
        &dir,
        r##"(name: "лампа", props: { "hidden": true },
                story: [(when: "lampa.svet", do: Show, else: Hide)]),
            (name: "дверь", at: (1.0, -0.5), door: (by: (0.0, 0.5), time: 0.2),
                story: [(when: "quest.yashik.state == 'done'", do: Open)])"##,
        &[],
    );
    let mut t = run(&mut w, 0.0, 0.2);
    assert_eq!(w.is_hidden("лампа"), Some(true));
    let set = |w: &SceneWorld, on: bool| {
        let s = w.story().unwrap();
        lock_story(&s)
            .state
            .vars
            .insert("lampa.svet".into(), reyvec_story::Value::Bool(on));
    };
    set(&w, true);
    t = run(&mut w, t, 0.1);
    assert_eq!(w.is_hidden("лампа"), Some(false));
    set(&w, false);
    t = run(&mut w, t, 0.1);
    assert_eq!(w.is_hidden("лампа"), Some(true));
    // Не начатое задание в условии — «none», а не ошибка.
    assert_eq!(w.door("дверь").unwrap().open, 0.0);
    {
        let s = w.story().unwrap();
        let mut h = lock_story(&s);
        assert!(h.problems.is_empty(), "{:?}", h.problems);
        let reyvec_script::StoryHost { story, state, .. } = &mut *h;
        story.quest_start(state, "yashik").unwrap();
        story.quest_complete(state, "yashik").unwrap();
    }
    run(&mut w, t, 0.5);
    assert_eq!(w.door("дверь").unwrap().open, 1.0);
}

#[test]
fn quest_starts_in_a_zone_and_closes_when_the_crate_is_taken() {
    use reyvec_story::Status;
    let dir = story_dir("taken");
    let mut w = scene_in(
        &dir,
        r##"(name: "склад", at: (-1.0, -0.6), zone: (size: (1.6, 0.6))),
            (name: "ящик", at: (-1.2, -0.72), body: (size: (0.12, 0.12), material: Wood),
                shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.12), color: "#b87a40")])"##,
        &[],
    );
    let quest = |w: &SceneWorld| {
        let s = w.story().unwrap();
        let h = lock_story(&s);
        h.story.quest_state(&h.state, "yashik").status
    };
    let mut t = run(&mut w, 0.0, 0.5);
    assert_eq!(quest(&w), Status::Active, "герой стоит в зоне склада");
    stand(&mut w, -1.2 - 0.06 - 0.07 - 0.02, 1.0);
    t = run(&mut w, t, 0.2);
    grab(&mut w, t);
    assert!(fired(&mut w).contains(&("ящик".into(), Signal::Taken)));
    assert_eq!(quest(&w), Status::Done);
}

#[test]
fn story_links_and_scene_events_name_mistakes() {
    // Связи без сюжета.
    let e = scene(r##"(name: "лампа", story: [(when: "свет", do: Show)])"##)
        .err()
        .unwrap();
    assert!(e.contains("сюжета нет"), "{e}");
    // Дверное действие у предмета без двери.
    let e = scene(r##"(name: "лампа", story: [(when: "свет", do: Open)])"##)
        .err()
        .unwrap();
    assert!(e.contains("у предмета нет door"), "{e}");
    // Условие не разбирается.
    let dir = story_dir("bad");
    std::fs::write(
        dir.join("s.ron"),
        r##"(format: "reyvec-scene", version: 1, nodes: [
        (name: "лампа", story: [(when: "lampa.svet ===", do: Show)])])"##,
    )
    .unwrap();
    let text = std::fs::read_to_string(dir.join("s.ron")).unwrap();
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let e = SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains("предмет «лампа», story, связь 1"), "{e}");
    // Сигнала в задании нет — сюжет говорит об этом.
    std::fs::write(
        dir.join("story/quests/yashik.ron"),
        r#"(format: "reyvec-quest", version: 1, id: "yashik", title: "Ящик",
            start_on: (signal: "Opend", from: "дверь"), stages: [(id: "a", journal: "")])"#,
    )
    .unwrap();
    let w = scene_in(&dir, "", &[]);
    let s = w.story().unwrap();
    let h = lock_story(&s);
    assert!(
        h.problems
            .iter()
            .any(|p| p.contains("«Opend» — такого нет")),
        "{:?}",
        h.problems
    );
}

#[test]
fn up_to_eight_heroes_in_a_scene() {
    let hero = r#"(name: "г", player: ())"#;
    let nodes = |n: usize| vec![hero; n].join(", ");
    let ok = format!(
        "(format: \"reyvec-scene\", version: 1, nodes: [{}])",
        nodes(8)
    );
    assert!(SceneFile::parse(&ok).is_ok());
    let bad = format!(
        "(format: \"reyvec-scene\", version: 1, nodes: [{}])",
        nodes(9)
    );
    let e = SceneFile::parse(&bad).unwrap_err().to_string();
    assert!(e.contains("героев в сцене можно до 8"), "{e}");
}

#[test]
fn own_game_action_reaches_scripts() {
    use reyvec_game::InputFrame;
    let mut w = two_heroes();
    let mut t = run(&mut w, 0.0, 0.3);
    assert_eq!(w.snapshot().game.actions.len(), 1);
    assert_eq!(w.snapshot().game.actions[0].name, "фара");
    assert_eq!(w.is_hidden("свет фары"), Some(true));
    // F — фара загорелась, ещё раз — погасла; держать не нужно.
    for want in [false, true] {
        w.set_input(InputFrame::default().with_game(&[], &[0]));
        t = run(&mut w, t, 1.0 / 60.0);
        w.set_input(InputFrame::default());
        t = run(&mut w, t, 0.2);
        assert_eq!(w.is_hidden("свет фары"), Some(want));
    }
}

#[test]
fn scripts_read_built_in_actions_and_name_mistakes() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::env::temp_dir().join(format!("reyvec-9-13v-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("jump.luau"),
        "function update(me, hero, dt)\n  me.x = input.held(\"прыжок\") and 1 or 0\nend\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bad.luau"),
        "function update(me, hero, dt)\n  if input.held(\"полёт\") then me.hidden = true end\nend\n",
    )
    .unwrap();
    let text = r##"(format: "reyvec-scene", version: 1,
        actions: [(name: "свисток", keys: ["G"])],
        nodes: [
            (name: "знак", script: "jump.luau", shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#ffffff")]),
            (name: "ошибка", at: (1.0, 0.0), script: "bad.luau"),
        ])"##;
    let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let mut t = run(&mut w, 0.0, 0.1);
    assert_eq!(place(&mut w, "знак").at[0], 0.0);
    w.set_input(InputFrame::new(&[Action::Jump], &[]));
    t = run(&mut w, t, 0.1);
    assert_eq!(place(&mut w, "знак").at[0], 1.0);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(
        errors
            .iter()
            .any(|e| e.contains("действия «полёт» нет") && e.contains("свисток")),
        "{errors:?}"
    );
    let _ = (t, std::fs::remove_dir_all(&dir));
}

#[test]
fn own_actions_in_scene_file_are_checked() {
    let scene = |actions: &str| {
        SceneFile::parse(&format!(
            "(format: \"reyvec-scene\", version: 1, actions: [{actions}])"
        ))
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default()
    };
    assert_eq!(scene(r#"(name: "фара", keys: ["F"])"#), "");
    for (actions, want) in [
        (r#"(name: "прыжок")"#, "уже встроенное"),
        (r#"(name: "а"), (name: "а")"#, "повторяется"),
        (r#"(name: " а")"#, "без пробелов"),
        (r#"(name: "а", keys: ["1", "2", "3", "4", "5"])"#, "до 4"),
    ] {
        assert!(
            scene(actions).contains(want),
            "{actions}: {}",
            scene(actions)
        );
    }
    let many: Vec<String> = (0..17).map(|i| format!("(name: \"д{i}\")")).collect();
    assert!(scene(&many.join(", ")).contains("можно до 16"));
}

/// Сюжет с одним коротким диалогом «test.privet» для проверок Л.4.
fn talk_dir(name: &str) -> std::path::PathBuf {
    let dir = story_dir(&format!("talk-{name}"));
    std::fs::create_dir_all(dir.join("story/dialogs")).unwrap();
    std::fs::write(
        dir.join("story/dialogs/test.privet.ron"),
        r#"(format: "reyvec-dialog", version: 1, id: "test.privet", title: "Привет",
            nodes: [Line(id: "a", at: (0, 0), who: "hero", text: "Привет!", next: "k"),
                    End(id: "k", at: (300, 0))])"#,
    )
    .unwrap();
    dir
}

fn talking(w: &SceneWorld) -> bool {
    reyvec_script::talking(&w.story().unwrap())
}

/// Л.4: NPC с `talk` заговаривает по «Взять» рядом и сам — от провода `Talk`.
#[test]
fn npc_talks_by_key_nearby_and_by_wire_from_a_zone() {
    let npc = r##"(name: "кузнец", at: (-0.6, -0.6), touch: (0.5, 0.6), talk: "test.privet"),
            (name: "порог", at: (1.2, -0.6), zone: (size: (0.4, 0.6)),
                wires: [(on: Entered, to: "кузнец", do: Talk)])"##;
    let dir = talk_dir("key");
    let mut w = scene_in(&dir, npc, &[]);
    let mut t = run(&mut w, 0.0, 0.3);
    // Далеко от кузнеца «Взять» разговор не начинает.
    t = grab(&mut w, t);
    assert!(!talking(&w));
    // МС.4: предмет с разговором виден в снимке — над ним встанет пузырь реплики
    // (середина верхнего края области касания).
    let talkers = w.snapshot().game.talkers;
    assert_eq!(talkers.len(), 1);
    assert_eq!(talkers[0].name, "кузнец");
    assert_eq!(talkers[0].dialog, "test.privet");
    assert!((talkers[0].at[0] + 0.6).abs() < 1e-4, "{:?}", talkers[0].at);
    assert!((talkers[0].at[1] + 0.3).abs() < 1e-4, "{:?}", talkers[0].at);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.1);
    grab(&mut w, t);
    assert!(talking(&w), "герой рядом нажал «Взять»");
    {
        let s = w.story().unwrap();
        let h = lock_story(&s);
        assert!(h.problems.is_empty(), "{:?}", h.problems);
        assert!(h.state.talked.contains("test.privet"));
    }
    // Вошёл в зону — кузнец заговорил сам.
    let mut w = scene_in(&dir, npc, &[]);
    let t = run(&mut w, 0.0, 0.3);
    assert!(!talking(&w));
    stand(&mut w, 1.2, 1.0);
    run(&mut w, t, 0.2);
    assert!(talking(&w), "зона «порог» сказала кузнецу «заговорить»");
}

/// Два пути диалогов (решение 0027): игра на одних диалогах сюжета работает без набора
/// «Речи» и не собирает его вовсе.
#[test]
fn story_dialogs_alone_need_no_speech_set() {
    let npc = r##"(name: "кузнец", at: (-0.6, -0.6), touch: (0.5, 0.6), talk: "test.privet")"##;
    let dir = talk_dir("alone");
    assert!(!dir.join("dialog").exists());
    let mut w = scene_in(&dir, npc, &[]);
    assert!(!w.speech_loaded(), "без жителей с speak «Речь» не грузится");
    let t = run(&mut w, 0.0, 0.3);
    stand(&mut w, -0.6, 1.0);
    let t = run(&mut w, t, 0.1);
    grab(&mut w, t);
    assert!(talking(&w), "диалог сюжета идёт как раньше");
    assert!(!w.speech_loaded());
}

/// Один житель, оба пути: сначала авторский диалог `talk`, а когда его уже слышали —
/// живой разговор `speak` из знаний.
#[test]
fn villager_with_talk_and_speak_plays_the_scene_first() {
    let npc = r##"(name: "Бран", at: (-0.6, -0.6), touch: (0.5, 0.6), talk: "test.privet",
            speak: "demo.guard")"##;
    let dir = talk_dir("both");
    let mut w = scene_in(&dir, npc, &[]);
    assert!(w.speech_loaded());
    let mut t = run(&mut w, 0.0, 0.3);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.1);
    t = grab(&mut w, t);
    let s = w.story().unwrap();
    assert!(
        talking(&w) && !lock_story(&s).live(),
        "сначала диалог сюжета"
    );
    // Пролистать до конца: «Привет!» и конец.
    for _ in 0..4 {
        lock_story(&s).answer = Some(Answer::Next);
        t = run(&mut w, t, 0.05);
    }
    assert!(!lock_story(&s).busy(), "диалог сюжета кончился");
    t = run(&mut w, t, 0.3);
    grab(&mut w, t);
    assert!(lock_story(&s).live(), "второй раз — живой разговор");
    assert_eq!(live_line(&w).unwrap().who, "demo.guard");
}

#[test]
fn talk_names_mistakes() {
    let e = scene(r##"(name: "кузнец", talk: "test.privet")"##)
        .err()
        .unwrap();
    assert!(e.contains("сюжета нет"), "{e}");
    let dir = talk_dir("bad");
    let built = |nodes: &str| {
        let text = format!("(format: \"reyvec-scene\", version: 1, nodes: [{nodes}])");
        let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
            .err()
            .unwrap()
            .to_string()
    };
    let e = built(r##"(name: "кузнец", talk: "test.privt")"##);
    assert!(e.contains("«test.privt» — такого диалога нет"), "{e}");
    let e =
        built(r##"(name: "плита", button: (), wires: [(on: Pressed, to: "плита", do: Talk)])"##);
    assert!(e.contains("предмета с разговором"), "{e}");
}

#[test]
fn debug_view_shows_hero_plate_wires_and_states() {
    use reyvec_game::debug_view::DebugKind;
    let mut w = room();
    let mut t = run(&mut w, 0.0, 0.2);
    let v = w.debug_view();
    assert_eq!(v.lines.count(DebugKind::Walker), 4, "герой — прямоугольник");
    assert!(v.lines.count(DebugKind::Sensor) >= 4, "плита");
    assert!(v.lines.count(DebugKind::Fixed) > 0, "пол уровня");
    assert!(v.lines.count(DebugKind::Wire) > 0);
    assert_eq!(v.lines.count(DebugKind::WireLive), 0, "{:?}", v.labels);
    assert!(v.labels.iter().any(|(_, s)| s == "плита: отпущена"));
    assert!(v.labels.iter().any(|(_, s)| s == "дверь: закрыта"));
    // Встал на плиту: провод плиты светится, дверь открывается.
    stand(&mut w, 2.3, 1.0);
    t = run(&mut w, t, 0.2);
    let v = w.debug_view();
    assert!(v.lines.count(DebugKind::WireLive) > 0);
    assert!(v.labels.iter().any(|(_, s)| s == "плита: нажата"));
    // Журнал игры (ЛК.7): сигнал плиты и провод, который он дёрнул.
    let note = v
        .signals
        .iter()
        .find(|n| n.who == "плита")
        .unwrap_or_else(|| panic!("{:?}", v.signals));
    assert!(note.step <= v.step && v.step > 0);
    assert!(
        note.wires.iter().any(|(to, _)| to == "дверь"),
        "{:?}",
        note.wires
    );
    assert!(
        v.labels.iter().any(|(_, s)| s == "дверь: открывается"),
        "{:?}",
        v.labels
    );
    // Через секунду провод гаснет, дверь открыта.
    run(&mut w, t, 1.2);
    let v = w.debug_view();
    assert!(v.labels.iter().any(|(_, s)| s == "дверь: открыта"));
}

/// Л.7: в показе логики видно счётчик «1 из 2», таймер, платформу и ошибку скрипта у
/// предмета — почему дверь не открылась.
#[test]
fn debug_view_tells_counters_timers_paths_and_script_errors() {
    let dir = std::env::temp_dir().join(format!("reyvec-l7-{}", std::process::id()));
    let mut w = scene_in(
        &dir,
        r##"(name: "замок", counter: (need: 2, count: 1)),
            (name: "часы", timer: (every: 2.0)),
            (name: "лифт", at: (1.0, -0.5), solids: [(at: (0.0, 0.0), size: (0.3, 0.05))],
                path: (points: [(0.0, 0.0), (0.0, 0.5)], speed: 0.2)),
            (name: "сломанный", script: "bad.luau")"##,
        &[(
            "bad.luau",
            "function update(me, hero, dt)\n  nothing_here()\nend\n",
        )],
    );
    run(&mut w, 0.0, 0.5);
    let v = w.debug_view();
    let has = |want: &str| v.labels.iter().any(|(_, s)| s.contains(want));
    assert!(has("замок: 1 из 2"), "{:?}", v.labels);
    assert!(has("часы: через 1."), "{:?}", v.labels);
    assert!(has("лифт: едет") || has("лифт: стоит"), "{:?}", v.labels);
    assert!(has("сломанный: ошибка скрипта"), "{:?}", v.labels);
    std::fs::remove_dir_all(&dir).ok();
}

/// Поведения (ЛА.2): два скрипта на предмете, параметры из уровня, общие свойства, свои
/// поля, сохранение по поведениям; старое `script` и оба сразу.
/// Ил.9б: ручки детали ставят настройки её поведений, у копии свои поверх ручек детали;
/// ручка, которую скрипт не объявил, не трогает поведение.
#[test]
fn part_knobs_set_behaviour_params_per_copy() {
    let dir = std::env::temp_dir().join(format!("reyvec-knobs-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::write(
        dir.join("parts/lift.rpart"),
        r##"(name: "лифт", knobs: {"step": 3, "нет": 1},
            behaviours: [(file: "step.luau", params: {"step": 2})])"##,
    )
    .unwrap();
    let scripts = [(
        "step.luau",
        r#"params { step = number(1, "Шаг") }
        function update(me, hero, dt)
            me.got = me.params.step
        end"#,
    )];
    let nodes = r##"(part: "parts/lift.rpart", name: "первый", at: (0.0, -0.6)),
        (part: "parts/lift.rpart", name: "второй", at: (1.0, -0.6), knobs: {"step": 7}),
        (name: "простой", at: (-1.0, -0.6), knobs: {"step": 5},
            behaviours: [(file: "step.luau")])"##;
    let mut w = scene_in(&dir, nodes, &scripts);
    run(&mut w, 0.0, 0.1);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
    let state = w.save();
    let got = |name: &str| {
        let item = state.items.iter().find(|i| i.name == name).unwrap();
        item.script
            .as_ref()
            .unwrap()
            .get("got")
            .and_then(Prop::number)
    };
    assert_eq!(got("первый"), Some(3.0), "ручка детали поверх params");
    assert_eq!(got("второй"), Some(7.0), "у копии своя ручка");
    assert_eq!(got("простой"), Some(5.0), "ручки и у обычного предмета");
}

/// Ил.10б: `brain: false` у копии снимает поведения детали, у другой копии они работают.
#[test]
fn a_copy_without_brain_only_looks() {
    let dir = std::env::temp_dir().join(format!("reyvec-brain-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::write(
        dir.join("parts/tick.rpart"),
        r##"(name: "тик", behaviours: [(file: "tick.luau")])"##,
    )
    .unwrap();
    let scripts = [(
        "tick.luau",
        r#"function update(me, hero, dt)
            me.n = (me.n or 0) + 1
        end"#,
    )];
    let nodes = r##"(part: "parts/tick.rpart", name: "живой", at: (0.0, -0.6)),
        (part: "parts/tick.rpart", name: "без мозга", at: (1.0, -0.6), brain: false)"##;
    let mut w = scene_in(&dir, nodes, &scripts);
    run(&mut w, 0.0, 0.1);
    let state = w.save();
    let script = |name: &str| {
        state
            .items
            .iter()
            .find(|i| i.name == name)
            .and_then(|i| i.script.clone())
    };
    assert!(script("живой").is_some_and(|s| s.contains_key("n")));
    assert!(script("без мозга").is_none(), "поведение снято");
}

#[test]
fn behaviours_run_together_with_params_and_save_apart() {
    let dir = std::env::temp_dir().join(format!("reyvec-la2-{}", std::process::id()));
    let nodes = r##"(name: "ловушка", at: (0.0, -0.6), props: {"счёт": 0},
        behaviours: [
            (file: "tick.luau", params: {"step": 2}),
            (file: "look.luau"),
        ])"##;
    let scripts = [
        (
            "tick.luau",
            r#"params { step = number(1, "Шаг") }
            emits { "тик" }
            function update(me, hero, dt)
                me.n = (me.n or 0) + 1
                me.props["счёт"] = me.props["счёт"] + me.params.step
            end"#,
        ),
        (
            "look.luau",
            r#"function update(me, hero, dt)
                me.seen = me.props["счёт"]
                me.mine = me.n
            end"#,
        ),
    ];
    let mut w = scene_in(&dir, nodes, &scripts);
    run(&mut w, 0.0, 0.1);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(errors.is_empty(), "{errors:?}");
    let state = w.save();
    let item = state.items.iter().find(|i| i.name == "ловушка").unwrap();
    let first = item.script.clone().unwrap();
    let n = first.get("n").and_then(Prop::number).unwrap();
    assert_eq!(item.more_scripts.len(), 1);
    let second = &item.more_scripts[0];
    // Параметр уровня 2: счёт растёт по 2, второе поведение видит общий счёт.
    assert_eq!(second.get("seen"), Some(&Prop::Number(2.0 * n)));
    // Свои поля у каждого: `n` второго не видно.
    assert!(!second.contains_key("mine") && !second.contains_key("n"));
    // Загрузка кладёт поля каждому поведению своё.
    let mut fresh = scene_in(&dir, nodes, &scripts);
    fresh
        .load(&SaveState::parse(&state.to_text()).unwrap())
        .unwrap();
    let again = fresh.save();
    let got = again.items.iter().find(|i| i.name == "ловушка").unwrap();
    assert_eq!(
        got.script.as_ref().unwrap().get("n"),
        Some(&Prop::Number(n))
    );
    assert_eq!(got.more_scripts[0].get("seen"), second.get("seen"));

    // Не тот вид параметра — не ошибка загрузки уровня: значение по умолчанию и строка в
    // ошибках скриптов с именем предмета и файла.
    let bad =
        r##"(name: "ловушка", behaviours: [(file: "tick.luau", params: {"step": "много"})])"##;
    let mut w = scene_in(&dir, bad, &scripts);
    run(&mut w, 0.0, 0.05);
    let errors = w.snapshot().draw.scripts.errors;
    assert!(
        errors
            .iter()
            .any(|e| e.contains("ловушка") && e.contains("tick.luau") && e.contains("step")),
        "{errors:?}"
    );
    // Первый файл не загрузился (его нет): сохранение второго всё равно на его месте.
    let broken = r##"(name: "ловушка", props: {"счёт": 0},
        behaviours: [(file: "нет-такого.luau"), (file: "look.luau")])"##;
    let mut w = scene_in(&dir, broken, &scripts);
    run(&mut w, 0.0, 0.05);
    let state = w.save();
    let item = state.items.iter().find(|i| i.name == "ловушка").unwrap();
    assert!(
        item.script.as_ref().is_none_or(BTreeMap::is_empty),
        "{item:?}"
    );
    assert_eq!(item.more_scripts.len(), 1);
    assert_eq!(item.more_scripts[0].get("seen"), Some(&Prop::Number(0.0)));
    // И script, и behaviours — ошибка чтения.
    let both = r##"(name: "x", script: "tick.luau", behaviours: [(file: "look.luau")])"##;
    let text = format!(r##"(format: "reyvec-scene", version: 1, nodes: [{both}])"##);
    let e = SceneFile::parse_in(&text, Some(&dir))
        .err()
        .map(|e| e.to_string());
    assert!(e.is_some_and(|e| e.contains("behaviours")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Пр.5: уровень, с которого ушли, помнится: вернулся — флажок взят и огонёк горит,
/// хотя мир построен из файла заново. Герой при этом стоит там, где в файле.
#[test]
fn a_left_level_is_found_as_it_was_left() {
    const YARD: &str = r##"(name: "флажок", at: (0.6, -0.38), checkpoint: (size: (0.3, 0.8)),
            wires: [(on: Reached, to: "огонёк", do: Show)]),
           (name: "огонёк", at: (0.6, 0.1), props: {"hidden": true},
            shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#ffcc44")])"##;
    const CELLAR: &str = r##"(name: "бочка", at: (1.0, -0.6))"##;
    let mut levels = crate::Levels::default();
    levels.fresh("scenes/yard.rscene");
    let mut yard = scene(YARD).unwrap();
    let t = run(&mut yard, 0.0, 0.3);
    stand(&mut yard, 0.6, 1.0);
    run(&mut yard, t, 0.1);
    assert_eq!(yard.checkpoint("флажок"), Some(true));
    // Хозяину — событие «дошёл до контрольной точки»: по нему игра сохраняется.
    let reached = yard
        .snapshot()
        .events
        .iter()
        .filter(|(_, e)| matches!(e, GameEvent::Checkpoint { .. }))
        .count();
    assert_eq!(reached, 1);

    let mut cellar = scene(CELLAR).unwrap();
    assert!(
        levels
            .travel(&mut yard, "scenes/cellar.rscene", &mut cellar)
            .is_empty()
    );
    assert_eq!((levels.level(), levels.seen()), ("scenes/cellar.rscene", 1));

    let mut back = scene(YARD).unwrap();
    assert_eq!(back.checkpoint("флажок"), Some(false));
    let notes = levels.travel(&mut cellar, "scenes/yard.rscene", &mut back);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back.checkpoint("флажок"), Some(true));
    assert_eq!(back.is_hidden("огонёк"), Some(false));
    let hero = back.player_body().unwrap().pos;
    assert!(
        (hero[0] + 1.5).abs() < 0.01,
        "герой на месте из файла: {hero:?}"
    );
    // Погреб тоже запомнен, двор теперь нынешний.
    assert_eq!((levels.level(), levels.seen()), ("scenes/yard.rscene", 2));
}

/// Пр.5: сохранение игры — нынешний уровень с героями, пройденные и монеты; после
/// чтения из текста кладётся на заново построенный мир.
#[test]
fn game_save_brings_back_the_level_the_hero_and_the_coins() {
    const YARD: &str = r##"(name: "флажок", at: (0.6, -0.38), checkpoint: (size: (0.3, 0.8)))"##;
    const CELLAR: &str = r##"(name: "бочка", at: (1.0, -0.6))"##;
    let mut levels = crate::Levels::default();
    // Без имени уровня сохранять нечего.
    let mut yard = scene(YARD).unwrap();
    assert!(levels.save(&mut yard, 0).is_err());
    levels.fresh("scenes/yard.rscene");
    let t = run(&mut yard, 0.0, 0.3);
    stand(&mut yard, 0.6, 1.0);
    run(&mut yard, t, 0.1);
    let mut cellar = scene(CELLAR).unwrap();
    levels.travel(&mut yard, "scenes/cellar.rscene", &mut cellar);
    let t = run(&mut cellar, 0.0, 0.3);
    stand(&mut cellar, 0.9, -1.0);
    run(&mut cellar, t, 0.1);
    let at = cellar.player_body().unwrap().pos;

    let save = levels.save(&mut cellar, 7).unwrap();
    assert_eq!(save.level, "scenes/cellar.rscene");
    assert_eq!(save.levels.len(), 2);
    assert!(save.levels["scenes/yard.rscene"].heroes.is_empty());
    let read = crate::GameSave::parse(&save.to_text()).unwrap();
    assert_eq!(read, save);

    // Другой запуск: память пуста, мир погреба построен из файла.
    let mut later = crate::Levels::default();
    let mut world = scene(CELLAR).unwrap();
    let notes = later.restore(&read, &mut world).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(read.coins, 7);
    let hero = world.player_body().unwrap().pos;
    assert!((hero[0] - at[0]).abs() < 1e-9, "{hero:?} и {at:?}");
    assert_eq!((later.level(), later.seen()), ("scenes/cellar.rscene", 1));
    // И двор при возвращении — с взятым флажком.
    let mut back = scene(YARD).unwrap();
    later.travel(&mut world, "scenes/yard.rscene", &mut back);
    assert_eq!(back.checkpoint("флажок"), Some(true));

    let Err(e) =
        crate::GameSave::parse(r#"(format: "reyvec-save", version: 1, level: "a", levels: {})"#)
    else {
        panic!("чужой файл принят");
    };
    assert!(e.contains("reyvec-game"), "{e}");
}

/// Реплика на экране разговора.
fn live_line(w: &SceneWorld) -> Option<reyvec_story::Shown> {
    let s = w.story()?;
    let h = lock_story(&s);
    match &h.screen {
        Some(Screen::Line(l)) => Some(l.clone()),
        _ => None,
    }
}

/// Рч.2: житель диалоговой системы (`speak`) отвечает из своих знаний — темы-кнопки,
/// набранная строка, прощание; сюжета у сцены нет, окно разговора заводится само.
#[test]
fn live_talk_with_a_dialog_villager() {
    let npc = r##"(name: "Бран", at: (-0.6, -0.6), touch: (0.5, 0.6), speak: "demo.guard")"##;
    let mut w = scene(npc).unwrap();
    let mut t = run(&mut w, 0.0, 0.3);
    t = grab(&mut w, t);
    assert!(live_line(&w).is_none(), "далеко — разговора нет");
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.1);
    t = grab(&mut w, t);
    let first = live_line(&w).expect("герой рядом нажал E — Бран заговорил");
    assert_eq!(first.name, "Бран");
    assert_eq!(first.who, "demo.guard");
    assert_eq!(
        first.choices.last().map(|c| c.text.as_str()),
        Some("Попрощаться")
    );
    let s = w.story().unwrap();
    assert!(lock_story(&s).live());
    // Своя реплика строкой ввода.
    lock_story(&s).say("кому ты служишь?");
    t = run(&mut w, t, 0.05);
    let l = live_line(&w).unwrap();
    assert!(l.text.contains("служу"), "{}", l.text);
    // Прощание: последняя реплика без вариантов, «Дальше» закрывает окно.
    let bye = l.choices.len() - 1;
    lock_story(&s).answer = Some(Answer::Choose(bye));
    t = run(&mut w, t, 0.05);
    let l = live_line(&w).unwrap();
    assert!(l.choices.is_empty(), "{:?}", l.choices);
    lock_story(&s).answer = Some(Answer::Next);
    run(&mut w, t, 0.05);
    assert!(live_line(&w).is_none());
    assert!(!lock_story(&s).busy());
}

#[test]
fn live_talk_names_unknown_villager() {
    let e = scene(r##"(name: "Бран", speak: "demo.nobody")"##)
        .err()
        .unwrap();
    assert!(e.contains("speak «demo.nobody» — такого жителя нет"), "{e}");
}

/// Рч.2в: переменные сюжета игры видны правилам модуля, а переменную задания, которую
/// предложил ход, ставит игра в своё состояние сюжета.
#[test]
fn live_talk_reads_and_sets_story_vars() {
    let npc = r##"(name: "Бран", at: (-0.6, -0.6), touch: (0.5, 0.6), speak: "demo.guard")"##;
    let mut w = scene(npc).unwrap();
    let s = w.story().unwrap();
    lock_story(&s)
        .state
        .vars
        .insert("guard.off_duty".into(), reyvec_story::Value::Bool(true));
    let mut t = run(&mut w, 0.0, 0.3);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.1);
    t = grab(&mut w, t);
    assert!(live_line(&w).is_some(), "Бран заговорил");
    lock_story(&s).say("где барон?");
    run(&mut w, t, 0.05);
    let l = live_line(&w).unwrap();
    assert!(l.text.contains("не на посту"), "{}", l.text);
    // Староста Фрол сразу просит помочь с волками; согласие — переменная задания,
    // её ставит игра в своё состояние (тип да/нет сохраняется).
    let npc = r##"(name: "Фрол", at: (-0.6, -0.6), touch: (0.5, 0.6), speak: "demo.elder")"##;
    let mut w = scene(npc).unwrap();
    let s = w.story().unwrap();
    lock_story(&s).state.vars.insert(
        "quest.wolves.taken".into(),
        reyvec_story::Value::Bool(false),
    );
    let mut t = run(&mut w, 0.0, 0.3);
    stand(&mut w, -0.6, 1.0);
    t = run(&mut w, t, 0.1);
    t = grab(&mut w, t);
    let first = live_line(&w).expect("Фрол заговорил");
    assert!(first.text.contains("волки"), "{}", first.text);
    lock_story(&s).say("возьмусь");
    run(&mut w, t, 0.05);
    assert_eq!(
        lock_story(&s).state.vars.get("quest.wolves.taken"),
        Some(&reyvec_story::Value::Bool(true))
    );
}
