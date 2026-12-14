//! Этап 9: укрепление ядра — детерминизм на уровне байтов, бюджет tick,
//! сохранения при изменённом пакете, условия-выражения игры.

use std::path::Path;

use dlg_core::DialogSystem;
use dlg_testkit::{Bench, FixtureWorld, build_content, default_content, text, trace};
use dlg_types::*;

/// Один и тот же сценарий: реплики и сохранение побайтно совпадают.
fn scripted(seed: u64) -> (String, Vec<u8>) {
    let mut b = Bench::demo(seed);
    let mut out = String::new();
    for (who, trust) in [
        ("demo.guard", 55),
        ("demo.merchant", 30),
        ("demo.herbalist", 70),
    ] {
        b.set_trust(who, trust);
        let (c, t) = b.talk(who);
        out += &text(&t);
        for l in [
            "где барон?",
            "кто украл амулет?",
            "расскажи про капитана",
            "помогу",
            "пока",
        ] {
            out += &text(&b.say(c, l));
        }
    }
    let fact = b.fact("demo.baron", "core.located", "demo.castle");
    let captain = b.id("demo.captain");
    b.sys.on_event(
        &b.world,
        WorldEvent::FactHappened {
            fact,
            witnesses: vec![captain],
            settlement: None,
        },
    );
    b.hours(30);
    let guard = b.id("demo.guard");
    let smith = b.id("demo.smith");
    out += &text(&b.sys.converse(&b.world, guard, smith, ConvMode::Spoken));
    (out, b.sys.save())
}

#[test]
fn byte_identical_runs() {
    let (t1, s1) = scripted(99);
    let (t2, s2) = scripted(99);
    assert_eq!(t1, t2);
    assert_eq!(s1, s2, "сохранения двух прогонов совпадают побайтно");
}

/// Бюджет tick: за один вызов обрабатывается не больше `budget` слухов,
/// остальное ждёт следующего вызова и ничего не теряется.
#[test]
fn tick_respects_budget() {
    let run = |budget: usize, ticks: usize| {
        let mut b = Bench::demo(5);
        let fact = b.fact("demo.baron", "core.located", "demo.castle");
        let merchant = b.id("demo.merchant");
        b.sys.on_event(
            &b.world,
            WorldEvent::FactHappened {
                fact,
                witnesses: vec![merchant],
                settlement: None,
            },
        );
        b.world.advance_minutes(24 * 60);
        let pending = b.sys.state().rumors.len();
        for i in 0..ticks {
            if i > 0 {
                b.world.advance_minutes(60);
            }
            let fx = b.sys.tick(&b.world, budget);
            b.world.apply(&fx);
        }
        (pending, b.sys.state().rumors.len())
    };
    let (pending, left) = run(1, 1);
    assert!(pending >= 3, "купец знаком с тремя: {pending}");
    assert!(
        left >= pending - 1,
        "один слух за тик: было {pending}, осталось {left}"
    );
    let (_, left_all) = run(1, 200);
    assert_eq!(left_all, 0, "за несколько тиков дошли все");
}

/// Сохранение со старого пакета грузится в пакет, где понятия сдвинуты:
/// идентификаторы пересчитываются по именам, знания не путаются.
#[test]
fn save_survives_shifted_pack() {
    let mut b = Bench::demo(3);
    b.set_trust("demo.smith", 70);
    let (c, _) = b.talk("demo.smith");
    b.say(c, "кто такой барон");
    b.send(c, PlayerInput::Bye);
    let before: Vec<String> = b
        .sys
        .state()
        .hero
        .facts
        .iter()
        .map(|f| b.sys.show_fact(f))
        .collect();
    assert!(!before.is_empty());
    let saved = b.sys.save();

    // Копия содержимого с новым понятием в начале авторского слоя: все id после него сдвинутся.
    let tmp = std::env::temp_dir().join(format!("dlg-shift-{}", std::process::id()));
    copy_dir(&default_content(), &tmp);
    let w = tmp.join("demo/world.ron");
    let src = std::fs::read_to_string(&w).unwrap();
    let src = src.replacen(
        "concepts: [",
        "concepts: [\n        (key: \"demo.well\", kind: Place, name: \"колодец\", index: \"м 5*a\"),",
        1,
    );
    std::fs::write(&w, src).unwrap();
    let (pack2, _) = build_content(&tmp).unwrap();
    assert_ne!(
        pack2.concept_by_key("demo.baron"),
        b.sys.pack().concept_by_key("demo.baron"),
        "id барона сдвинулся"
    );
    let mut sys2 = DialogSystem::from_pack(pack2, 3);
    let report = sys2.restore(&saved).unwrap();
    assert!(report.remapped);
    assert!(report.dropped.is_empty(), "{:?}", report.dropped);
    let after: Vec<String> = sys2
        .state()
        .hero
        .facts
        .iter()
        .map(|f| sys2.show_fact(f))
        .collect();
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Сохранение из будущей версии формата не грузится молча.
#[test]
fn future_save_format_rejected() {
    let b = Bench::demo(1);
    let mut bytes = b.sys.save();
    // Формат — первое поле после сигнатуры (varint).
    bytes[8] = 99;
    let mut sys = DialogSystem::from_pack(std::sync::Arc::new(b.sys.pack().clone()), 1);
    let err = sys.restore(&bytes).unwrap_err();
    assert!(err.contains("новой версией"), "{err}");
    assert!(sys.restore(b"not a save").is_err());
}

/// Условие-выражение: модуль спрашивает игру, а сам выражение не вычисляет.
#[test]
fn flag_condition_asks_the_game() {
    let (pack, _) = build_content(&default_content()).unwrap();
    let fixture = default_content().join("fixture.ron");
    let mut world = FixtureWorld::from_file(pack.clone(), &fixture).unwrap();
    let guard = world.id("demo.guard").unwrap();
    let hero = world.hero;
    world.vars.insert("quest.bandits".into(), 1);
    world.set_trust(guard, hero, 60);
    let mut sys = DialogSystem::from_pack(pack, 1);
    sys.trace = true;
    let (c, _) = sys.begin(&world, guard, hero, ConvMode::Spoken);
    let t = sys.input(&world, c, PlayerInput::Text("где барон?".into()));
    assert!(
        trace(&t).contains("fantasy.guard_about_lord"),
        "{}",
        trace(&t)
    );
    // Правило с Flag в пакете демо: «стражник пьян — болтает лишнее».
    world.flags.insert("guard.off_duty".into(), true);
    let t = sys.input(&world, c, PlayerInput::Text("где барон?".into()));
    assert!(trace(&t).contains("demo.guard_off_duty"), "{}", trace(&t));
}

/// Купец держится своей лжи и на общий вопрос о предмете.
#[test]
fn lie_held_on_general_question() {
    let mut b = Bench::demo(7);
    let (c, _) = b.talk("demo.merchant");
    let t = b.say(c, "кто украл амулет?");
    assert!(t.lines[0].marks.lie.is_some());
    let t = b.say(c, "а что амулет?");
    assert!(text(&t).contains("разбойник"), "{}", text(&t));
    assert!(t.lines[0].marks.lie.is_some());
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        let dst = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &dst);
        } else {
            std::fs::copy(&p, &dst).unwrap();
        }
    }
}
