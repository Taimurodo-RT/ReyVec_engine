//! Этап 15: второе поселение (Заречье) и английский слой — проверка того,
//! что модуль держит несколько поселений и не привязан к русскому языку.

use dlg_testkit::{Bench, default_content, text};
use dlg_types::*;

fn has_var(t: &Turn, name: &str) -> bool {
    t.effects
        .iter()
        .any(|e| matches!(e, Effect::SetVar { key, .. } if key == name))
}

fn trust_delta(t: &Turn) -> i32 {
    t.effects
        .iter()
        .filter_map(|e| match e {
            Effect::TrustChanged { delta, .. } => Some(*delta),
            _ => None,
        })
        .sum()
}

#[test]
fn elder_wolves_scene() {
    let mut b = Bench::demo(7);
    let (c, t) = b.talk("demo.elder");
    let s = text(&t);
    assert!(s.contains("волки на пастбище"), "{s}");
    let t = b.say(c, "где волки?");
    assert!(text(&t).contains("Охотник наш их выследил"), "{}", text(&t));
    let t = b.say(c, "возьмусь");
    assert!(has_var(&t, "quest.wolves.taken"), "{}", text(&t));
}

#[test]
fn miller_debt_plot_resolves_by_offer() {
    let mut b = Bench::demo(7);
    let (c, _) = b.talk("demo.miller");
    let t = b.say(c, "кому ты должен?");
    let s = text(&t);
    assert!(s.contains("купцу"), "{s}");
    assert!(
        s.contains("я купцу") || s.contains("Должен я"),
        "о себе, а не «мельник»: {s}"
    );
    let t = b.say(c, "возьми деньги");
    assert_eq!(trust_delta(&t), 15, "{}", text(&t));
    let t = b.say(c, "кому ты должен?");
    assert!(text(&t).contains("расплатился"), "{}", text(&t));
}

#[test]
fn settlements_keep_their_own_knowledge() {
    let mut b = Bench::demo(7);
    // Общее знание Заречья: волки на пастбище.
    b.set_trust("demo.innkeeper", 60);
    let (c, _) = b.talk("demo.innkeeper");
    let s = text(&b.say(c, "где волки?"));
    assert!(s.contains("на пастбище"), "{s}");
    // В Ольховке про волков не слышали.
    b.set_trust("demo.smith", 60);
    let (c, _) = b.talk("demo.smith");
    let s = text(&b.say(c, "где волки?"));
    assert!(
        !s.contains("пастбищ"),
        "кузнец из Ольховки не должен знать: {s}"
    );
}

#[test]
fn rumor_crosses_the_river_through_acquaintances() {
    let mut b = Bench::demo(7);
    let miller = b.id("demo.miller");
    let merchant = b.id("demo.merchant");
    let fact = b.fact("demo.baron", "core.went", "demo.castle");
    assert!(
        !b.sys
            .knowledge_of(miller)
            .iter()
            .any(|f| f.object == fact.object && f.relation == fact.relation)
    );
    b.sys.on_event(
        &b.world,
        WorldEvent::FactHappened {
            fact,
            witnesses: vec![merchant],
            settlement: None,
        },
    );
    b.hours(48);
    let k = b.sys.knowledge_of(miller);
    assert!(
        k.iter().any(|f| f.subject == fact.subject
            && f.relation == fact.relation
            && f.object == fact.object),
        "мельник из Заречья узнал от купца из Ольховки"
    );
}

#[test]
fn you_means_the_listener() {
    let mut b = Bench::demo(7);
    let (c, _) = b.talk("demo.fisher");
    let s = text(&b.say(c, "где живешь?"));
    assert!(s == "Живу я на реке." || s == "Я живу на реке.", "{s}");
    let s = text(&b.say(c, "чем торгуешь?"));
    assert!(s.contains("рыбой"), "{s}");
}

fn english(seed: u64) -> Bench {
    let dir = default_content().join("../en");
    Bench::new(&dir, seed).expect("английское содержимое собирается")
}

#[test]
fn english_layer_speaks_english() {
    let mut b = english(3);
    assert_eq!(b.world.pack().lang, "en");
    let (c, t) = b.talk("demo.smith");
    assert!(text(&t).is_ascii(), "{}", text(&t));
    let s = text(&b.say(c, "what does the merchant sell?"));
    assert!(
        s == "The merchant sells cloth." || s == "You can buy cloth from the merchant.",
        "{s}"
    );
    let s = text(&b.say(c, "where is the merchant?"));
    assert!(s.contains("at the market"), "{s}");
    let s = text(&b.say(c, "where does the baron live?"));
    assert!(s.contains("in the castle"), "{s}");
    let s = text(&b.say(c, "what do you make?"));
    assert!(s.starts_with("I make swords"), "{s}");
}

#[test]
fn english_lies_and_service() {
    let mut b = english(3);
    let (c, _) = b.talk("demo.guard");
    let s = text(&b.say(c, "whom do you serve?"));
    assert!(s.starts_with("I serve"), "{s}");
    let (c, _) = b.talk("demo.merchant");
    let s = text(&b.say(c, "who stole the amulet?"));
    assert!(
        s.to_lowercase().contains("the bandits"),
        "купец сваливает на разбойников: {s}"
    );
}
