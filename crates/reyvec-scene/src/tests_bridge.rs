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
    // Count — слово листа: объём его не умеет, но провод на лист с ним — можно.
    space(
        r#"(name: "кнопка", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
            button: (), wires: [(on: Pressed, to: "цех/лампа", do: Count)])"#,
    );
    let e = SpaceScene::parse(
        r#"(format: "reyvec-space", version: 1,
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "кнопка", material: "м", shape: Box(size: (0.2, 0.2, 0.2)),
                button: (), wires: [(on: Pressed, to: "лампа", do: Count)])])"#,
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("Count"), "{e}");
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
        dir.join("story/vars.rvars"),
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

const SAVE_ROOM: &str = r#"(name: "ящик", material: "м", at: (1.0, 2.0, 1.0), shape: Box(size: (0.4, 0.4, 0.4)), body: ()),
    (name: "свет", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)),
        button: (mode: Switch), wires: [(on: Pressed, to: "ворота", do: Open)]),
    (name: "ворота", material: "м", at: (3.0, 1.0, 0.0), shape: Box(size: (1.0, 2.0, 0.1)),
        door: (by: (0.0, 2.0, 0.0), time: 0.3))"#;

/// Поток объёма с почтой `post`; часы прогнаны на `seconds` секунд шагом 1/60.
fn space_thread(s: &SpaceScene, post: &Arc<Post>, seconds: f64) -> crate::space_logic::SpaceLogic {
    let mut p = SpacePhysics::build(s).unwrap();
    p.set_mailbox(Some(Mailbox::new(reyvec_frame::SPACE_NAME, post.clone())));
    let logic = crate::space_logic::SpaceLogic::start(p);
    // Первые часы — точка отсчёта: ждём, пока поток их увидит (см. `seen_clock`).
    logic.set_clock(0.0);
    let start = std::time::Instant::now();
    while logic.seen_clock() != 0.0 {
        assert!(start.elapsed().as_secs() < 20, "поток объёма не видит часы");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let steps = (seconds * 60.0).round() as u64;
    for k in 1..=steps {
        logic.set_clock(k as f64 * f64::from(reyvec_game::physics3d::STEP));
        let start = std::time::Instant::now();
        while logic.steps() < k {
            assert!(start.elapsed().as_secs() < 20, "поток объёма не шагает");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    logic
}

fn label(logic: &crate::space_logic::SpaceLogic, name: &str) -> Option<String> {
    // Отладочный показ собирается потоком: ждём первый.
    for _ in 0..200 {
        let view = logic.debug_view([0.0, 1.0, 0.0], 50.0);
        if let Some((_, l)) = view.labels.iter().find(|(_, l)| l.starts_with(name)) {
            return Some(l.clone());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    None
}

#[test]
fn the_sheet_save_keeps_the_volume() {
    let s = space(SAVE_ROOM);
    let post = Arc::new(Post::default());
    let logic = space_thread(&s, &post, 1.5);
    assert_eq!(
        logic.press([0.0, 1.0, 2.0], [0.0, 0.0, -1.0]).as_deref(),
        Some("свет")
    );
    let mut w = sheet("");
    w.set_mailbox(Some(Mailbox::new(SHEET, post.clone())));
    let saved = w.save();
    let space = saved.space.clone().expect("лист сохранил и объём");
    let door = space.parts.iter().find(|p| p.name == "ворота").unwrap();
    assert_eq!(door.door.map(|d| d.1), Some(true), "ворота открываются");
    let button = space.parts.iter().find(|p| p.name == "свет").unwrap();
    assert_eq!(button.pressed, Some(true));
    let crate_y = space.bodies.iter().find(|b| b.name == "ящик").unwrap().at[1];
    assert!(crate_y < 0.5, "ящик упал: {crate_y}");
    // Файл сохранения читается обратно с объёмом.
    let text = saved.to_text();
    let back = SaveState::parse(&text).unwrap();
    assert_eq!(back.space, saved.space);
    drop(logic);

    // Новая игра: ящик снова в воздухе, ворота закрыты. Загрузка кладёт объём на место.
    let fresh = space_thread(&s, &post, 0.0);
    assert_eq!(label(&fresh, "свет").as_deref(), Some("свет: отпущена"));
    let mut w = sheet("");
    w.set_mailbox(Some(Mailbox::new(SHEET, post.clone())));
    w.load(&back).unwrap();
    let start = std::time::Instant::now();
    while label(&fresh, "свет").as_deref() != Some("свет: нажата") {
        assert!(start.elapsed().as_secs() < 5, "объём не взял сохранение");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let i = s.objects().iter().position(|o| o.name == "ящик").unwrap();
    let y = fresh
        .places(f64::INFINITY)
        .into_iter()
        .find(|q| q.object == i)
        .unwrap()
        .at[1];
    assert!(
        (y - crate_y).abs() < 0.05,
        "ящик не на месте из сохранения: {y}"
    );
    assert!(post.problems().is_empty(), "{:?}", post.problems());
}

#[test]
fn a_lone_sheet_saves_without_waiting_for_a_volume() {
    let post = Arc::new(Post::default());
    let mut w = sheet("");
    w.set_mailbox(Some(Mailbox::new(SHEET, post)));
    let start = std::time::Instant::now();
    assert!(w.save().space.is_none());
    assert!(
        start.elapsed().as_millis() < 100,
        "лист ждал объём, которого нет"
    );
}

#[test]
fn a_volume_save_from_another_scene_is_refused() {
    let s = space(SAVE_ROOM);
    let mut p = SpacePhysics::build(&s).unwrap();
    let mut saved = p.save();
    saved.parts[0].name = "другое".into();
    let e = p.load(&saved).unwrap_err();
    assert!(e.contains("другое"), "{e}");
}

#[test]
fn volume_scripts_get_props_story_and_save_them() {
    let dir = story_project("scripts");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/tablo.luau"),
        r#"function update(me, hero, dt)
            if me.props.cena == 5 and me.tags.vazhno then
                scene.set(me, "cena", 7)
                story.set("vorota.otkryt", true)
            end
        end"#,
    )
    .unwrap();
    let s = space_in(
        &dir,
        &format!(
            r#"(name: "табло", material: "м", at: (0.0, 2.0, -2.0), shape: Box(size: (0.4, 0.2, 0.05)),
                script: "scripts/tablo.luau", props: {{"cena": 5}}, tags: ["vazhno"]),
            {STORY_ROOM}"#
        ),
    );
    let mut p = SpacePhysics::build(&s).unwrap();
    run_space(&mut p, 0.6);
    assert!(
        (height_of(&p, &s, "ворота") - 3.0).abs() < 1e-3,
        "скрипт объёма не записал переменную сюжета"
    );
    assert_eq!(p.script_errors(), Vec::<String>::new());
    let saved = p.save();
    let (_, name, props) = saved.props.first().expect("свойства в сохранении");
    assert_eq!(name, "табло");
    assert_eq!(props.get("cena"), Some(&Prop::Number(7.0)));
    // Загрузка возвращает свойства: другое значение — снова 7.
    let mut other = saved.clone();
    other.props[0].2.insert("cena".into(), Prop::Number(1.0));
    p.load(&other).unwrap();
    assert_eq!(p.save().props[0].2.get("cena"), Some(&Prop::Number(1.0)));
}
