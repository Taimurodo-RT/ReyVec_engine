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

/// Папка проекта с сюжетом: переменная `vorota.otkryt` и задание «рычаг», которое
/// начинается от `Pressed` рычага объёма.
fn story_project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reyvec-c2v-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("story/quests")).unwrap();
    std::fs::write(
        dir.join("story/vars.ron"),
        r#"(format: "reyvec-story-vars", version: 1, vars: {"vorota.otkryt": false})"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("story/quests/rychag.ron"),
        r#"(format: "reyvec-quest", version: 1, id: "rychag", title: "Рычаг",
            start_on: (signal: "Pressed", from: "рычаг"),
            stages: [(id: "zhdat", journal: "Подождать.",
                goals: [(id: "v", text: "Ворота", on: (signal: "Opened", from: "объём/ворота"))])])"#,
    )
    .unwrap();
    dir
}

const STORY_ROOM: &str = r#"(name: "рычаг", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)), button: ()),
    (name: "ворота", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)),
        door: (by: (0.0, 2.0, 0.0), time: 0.3),
        story: [(when: "vorota.otkryt", do: Open, else: Close)])"#;

fn space_in(dir: &std::path::Path, objects: &str) -> SpaceScene {
    SpaceScene::parse_in(
        &format!(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                objects: [
                    (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                    (name: "шар", material: "м", at: (-5.0, 0.3, -5.0), shape: Sphere(radius: 0.3), body: ()),
                    {objects}
                ])"#
        ),
        Some(dir),
    )
    .unwrap()
}

fn quest_status(s: &reyvec_script::SharedStory, id: &str) -> reyvec_story::Status {
    lock_story(s)
        .state
        .quests
        .get(id)
        .map(|q| q.status)
        .unwrap_or_default()
}

fn set_var(s: &reyvec_script::SharedStory, on: bool) {
    lock_story(s)
        .state
        .vars
        .insert("vorota.otkryt".into(), reyvec_story::Value::Bool(on));
}

fn run_space(p: &mut SpacePhysics, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        p.advance(1.0 / 60.0);
    }
}

#[test]
fn a_volume_alone_hears_its_own_story() {
    let dir = story_project("alone");
    let s = space_in(&dir, STORY_ROOM);
    let mut p = SpacePhysics::build(&s).unwrap();
    let story = p.story().expect("свой сюжет из папки story/");
    run_space(&mut p, 0.2);
    assert_eq!(quest_status(&story, "rychag"), reyvec_story::Status::None);
    assert_eq!(
        p.press([0.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("рычаг")
    );
    assert_eq!(
        quest_status(&story, "rychag"),
        reyvec_story::Status::Active,
        "задание не началось от рычага объёма"
    );
    // Условие сюжета открывает ворота, а ворота (полным именем) закрывают задание.
    set_var(&story, true);
    run_space(&mut p, 0.6);
    assert!(
        (height_of(&p, &s, "ворота") - 3.0).abs() < 1e-3,
        "ворота не открылись"
    );
    assert_eq!(quest_status(&story, "rychag"), reyvec_story::Status::Done);
    set_var(&story, false);
    run_space(&mut p, 0.6);
    assert!(
        (height_of(&p, &s, "ворота") - 1.0).abs() < 1e-3,
        "else не закрыл ворота"
    );
    assert!(lock_story(&story).problems.is_empty());
}

#[test]
fn in_a_world_the_volume_follows_the_sheet_story() {
    let dir = story_project("world");
    let s = space_in(&dir, STORY_ROOM);
    let mut p = SpacePhysics::build(&s).unwrap();
    let text = r##"(format: "reyvec-scene", version: 1, nodes: [
        (name: "герой", at: (-1.5, -0.5), player: (size: (0.14, 0.28))),
        (name: "пол", solids: [(at: (0.0, -0.88), size: (4.0, 0.2))])])"##;
    let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let own = p.story().unwrap();
    linked(&mut w, &mut p);
    let sheet = w.story().unwrap();
    let used = p.story().unwrap();
    assert!(Arc::ptr_eq(&sheet, &used), "объём слушает сюжет листа");
    assert!(!Arc::ptr_eq(&own, &used));
    set_var(&sheet, true);
    run_both(&mut w, &mut p, 0.0, 0.6);
    assert!((height_of(&p, &s, "ворота") - 3.0).abs() < 1e-3);
}

#[test]
fn a_volume_story_link_with_a_wrong_word_is_a_file_error() {
    let e = SpaceScene::parse(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "ворота", material: "м", shape: Box(size: (1.0, 1.0, 0.1)),
                door: (), story: [(when: "a", do: Start)])])"#,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("story, связь 1") && e.contains("Start"), "{e}");
}
