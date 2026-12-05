//! Проверки шага С.2 (`docs/world-merge.md`): провода между листом и объёмом и общий вид
//! кнопки. Лист и объём шагают здесь прямо, без потоков, но через ту же почту.

use std::sync::Arc;

use super::*;
use crate::bridge::{Mailbox, Post};
use crate::space_physics::SpacePhysics;
use reyvec_space::SpaceScene;

const SHEET: &str = "цех";

fn sheet(nodes: &str) -> SceneWorld {
    let text = format!(
        r##"(format: "reyvec-scene", version: 1, nodes: [
            (name: "герой", at: (-1.5, -0.5), player: (size: (0.14, 0.28))),
            (name: "пол", solids: [(at: (0.0, -0.88), size: (4.0, 0.2))]),
            {nodes}
        ])"##
    );
    let file = SceneFile::parse(&text).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn space(objects: &str) -> SpaceScene {
    SpaceScene::parse(&format!(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [
                (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                // Без тела физика 3D не шагает и луч E ничего не находит.
                (name: "шар", material: "м", at: (-5.0, 0.3, -5.0), shape: Sphere(radius: 0.3), body: ()),
                {objects}
            ])"#
    ))
    .unwrap()
}

/// Лист и объём на одной почте.
fn linked(w: &mut SceneWorld, p: &mut SpacePhysics) -> Arc<Post> {
    let post = Arc::new(Post::default());
    w.set_mailbox(Some(Mailbox::new(SHEET, post.clone())));
    p.set_mailbox(Some(Mailbox::new(reyvec_frame::SPACE_NAME, post.clone())));
    post
}

/// Оба шагают `seconds` секунд шагом 1/60.
fn run_both(w: &mut SceneWorld, p: &mut SpacePhysics, from: f64, seconds: f64) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
        p.advance(1.0 / 60.0);
    }
    t
}

fn height_of(p: &SpacePhysics, s: &SpaceScene, name: &str) -> f32 {
    let i = s.objects().iter().position(|o| o.name == name).unwrap();
    p.places().iter().find(|q| q.object == i).unwrap().at[1]
}

const DOOR3: &str = r#"(name: "ворота", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)),
    door: (by: (0.0, 2.0, 0.0), time: 0.5))"#;

#[test]
fn a_sheet_timer_opens_a_volume_door() {
    let s = space(DOOR3);
    let mut p = SpacePhysics::build(&s).unwrap();
    let mut w = sheet(
        r#"(name: "часы", timer: (every: 0.5),
            wires: [(on: Timer, to: "объём/ворота", do: Open)])"#,
    );
    let post = linked(&mut w, &mut p);
    let t = run_both(&mut w, &mut p, 0.0, 0.3);
    assert!((height_of(&p, &s, "ворота") - 1.0).abs() < 1e-3, "рано");
    run_both(&mut w, &mut p, t, 1.5);
    assert!(
        (height_of(&p, &s, "ворота") - 3.0).abs() < 1e-3,
        "ворота объёма не открылись от часов листа"
    );
    assert!(post.problems().is_empty(), "{:?}", post.problems());
}

#[test]
fn a_volume_button_opens_a_sheet_door_after_its_delay() {
    let s = space(
        r#"(name: "кнопка", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
            button: (), wires: [(on: Pressed, to: "цех/дверь", do: Open, after: 0.5)])"#,
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    let mut w = sheet(r#"(name: "дверь", at: (1.0, -0.5), door: (by: (0.0, 0.5), time: 0.2))"#);
    let post = linked(&mut w, &mut p);
    let mut t = run_both(&mut w, &mut p, 0.0, 0.1);
    assert_eq!(
        p.press([0.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("кнопка"),
        "кнопка объёма по умолчанию нажимается E"
    );
    t = run_both(&mut w, &mut p, t, 0.3);
    assert!(!w.door("дверь").unwrap().want, "after ещё не прошёл");
    run_both(&mut w, &mut p, t, 0.6);
    let d = w.door("дверь").unwrap();
    assert!(d.want && d.open == 1.0, "дверь листа не открылась: {d:?}");
    assert!(post.problems().is_empty(), "{:?}", post.problems());
}

#[test]
fn a_wire_to_a_missing_or_wrong_item_is_reported_once() {
    let s = space(DOOR3);
    let mut p = SpacePhysics::build(&s).unwrap();
    let mut w = sheet(
        r#"(name: "часы", timer: (every: 0.2),
            wires: [(on: Timer, to: "объём/нет", do: Open), (on: Timer, to: "объём/ворота", do: Start)])"#,
    );
    let post = linked(&mut w, &mut p);
    run_both(&mut w, &mut p, 0.0, 1.0);
    let problems = post.problems();
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems[0].contains("«цех/часы» → «объём/нет»"),
        "{problems:?}"
    );
    assert!(problems[1].contains("двери понимают"), "{problems:?}");
}

#[test]
fn a_wire_across_the_border_does_not_break_a_lone_sheet() {
    // Лист без объёма (своя сцена «из файла»): провод наружу молчит, файл читается.
    let mut w = sheet(
        r#"(name: "часы", timer: (every: 0.2),
            wires: [(on: Timer, to: "объём/ворота", do: Open)])"#,
    );
    let mut t = 0.0;
    for _ in 0..60 {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
}

#[test]
fn a_volume_file_accepts_any_word_across_the_border() {
    // Show — слово листа: объём его не умеет, но провод на лист с ним — можно.
    space(
        r#"(name: "кнопка", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
            button: (), wires: [(on: Pressed, to: "цех/лампа", do: Show)])"#,
    );
    let e = SpaceScene::parse(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "кнопка", material: "м", shape: Box(size: (0.2, 0.2, 0.2)),
                button: (), wires: [(on: Pressed, to: "лампа", do: Show)])])"#,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("Show"), "{e}");
}

#[test]
fn a_push_button_on_the_sheet_fires_on_every_strike() {
    use reyvec_game::{Action, Body, InputFrame};
    let mut w = sheet(
        r#"(name: "звонок", at: (0.15, -0.66), button: (size: (0.12, 0.24), mode: Push),
            wires: [(on: Pressed, to: "дверь", do: Toggle)]),
           (name: "дверь", at: (1.5, -0.5), door: (by: (0.0, 0.5), time: 0.1))"#,
    );
    let run = |w: &mut SceneWorld, from: f64, seconds: f64| {
        let mut t = from;
        for _ in 0..(seconds * 60.0).round() as usize {
            t += 1.0 / 60.0;
            w.update_at(t);
        }
        t
    };
    let strike = |w: &mut SceneWorld, t: f64| {
        w.set_input(InputFrame::new(&[], &[Action::Attack]));
        let t = run(w, t, 1.0 / 60.0);
        w.set_input(InputFrame::new(&[], &[]));
        run(w, t, 0.6)
    };
    let mut b = Body::new([0.0, -0.64]);
    b.facing = 1.0;
    w.set_player_body(b);
    let mut t = run(&mut w, 0.0, 0.2);
    t = strike(&mut w, t);
    assert!(!w.button("звонок").unwrap().pressed, "нажатие не держится");
    assert!(w.door("дверь").unwrap().want, "первый удар открывает");
    strike(&mut w, t);
    assert!(
        !w.door("дверь").unwrap().want,
        "второй удар — снова Pressed, закрывает"
    );
    let pressed = w
        .recent_signals()
        .into_iter()
        .filter(|s| s.1 == "звонок")
        .map(|s| s.2)
        .collect::<Vec<_>>();
    assert_eq!(pressed, vec![Signal::Pressed, Signal::Pressed]);
}
