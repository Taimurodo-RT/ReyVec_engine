//! Этап 10: грамматика в живых репликах — второй предложный, «в/на» по месту,
//! группы во множественном, «него» после предлога.

use dlg_testkit::{Bench, text};

fn ask(b: &mut Bench, who: &str, trust: i32, q: &str) -> String {
    b.world.vars.insert("quest.bandits".into(), 1);
    b.set_trust(who, trust);
    let (c, _) = b.talk(who);
    let t = text(&b.say(c, q));
    b.send(c, dlg_types::PlayerInput::Bye);
    t
}

#[test]
fn places_and_groups() {
    let mut b = Bench::demo(1);
    let s = ask(&mut b, "demo.herbalist", 80, "где живёт травница?");
    assert!(s.contains("в лесу"), "второй предложный: {s}");
    let s = ask(&mut b, "demo.captain", 80, "где разбойники?");
    assert!(s.contains("на мельнице"), "«на» по месту: {s}");
    assert!(s.contains("разбойники"), "группа во множественном: {s}");
    let s = ask(&mut b, "demo.guard", 80, "где купец?");
    assert!(s.contains("на рынке"), "{s}");
}

#[test]
fn pronoun_after_preposition() {
    let mut b = Bench::demo(2);
    let mut seen = false;
    for seed in 0..12 {
        let mut b2 = Bench::demo(seed);
        let s = ask(&mut b2, "demo.herbalist", 90, "расскажи про купца");
        assert!(!s.contains("У его"), "{s}");
        seen |= s.contains("У него");
    }
    assert!(seen, "хоть раз прозвучало «У него»");
    let _ = &mut b;
}
