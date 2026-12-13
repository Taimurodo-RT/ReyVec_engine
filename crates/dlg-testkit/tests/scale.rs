//! Этап 14: масштаб. 300 жителей собираются без ошибок, все отвечают,
//! tick с малым бюджетом не задерживается, слухи доходят.

use std::time::{Duration, Instant};

use dlg_testkit::synthetic::{Synthetic, generate};
use dlg_testkit::{Bench, text};
use dlg_types::*;

#[test]
fn three_hundred_villagers() {
    let dir = std::env::temp_dir().join(format!("dlg-scale-{}", std::process::id()));
    generate(
        &dir,
        &Synthetic {
            npcs: 300,
            settlements: 6,
        },
    )
    .unwrap();
    let mut b = Bench::new(&dir, 3).expect("сборка без ошибок");
    let hero = b.world.hero;
    let ids: Vec<CharId> = (0..300)
        .filter_map(|i| b.world.id(&format!("bench.p{i}")))
        .collect();
    assert_eq!(ids.len(), 300);
    let t = Instant::now();
    let mut answered = 0;
    for &id in ids.iter().step_by(3) {
        b.world.set_trust(id, hero, 60);
        let (c, _) = b.sys.begin(&b.world, id, hero, ConvMode::Spoken);
        let tr = b
            .sys
            .input(&b.world, c, PlayerInput::Text("кому ты служишь?".into()));
        if !text(&tr).is_empty() {
            answered += 1;
        }
    }
    assert_eq!(answered, 100, "каждый что-то ответил");
    // Отладочная сборка медленнее релизной в 10–30 раз; порог с запасом.
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());

    let fact = Fact {
        subject: ids[5],
        relation: b.world.pack().relation_by_key("core.located").unwrap(),
        object: b.world.id("bench.s1").unwrap(),
        when: b.world.now,
        learned: b.world.now,
        source: None,
        certainty: 100,
    };
    b.sys.on_event(
        &b.world,
        WorldEvent::FactHappened {
            fact,
            witnesses: vec![ids[0]],
            settlement: None,
        },
    );
    let mut max_processed = 0;
    for _ in 0..48 {
        b.world.advance_minutes(60);
        let before = b.sys.state().rumors.len();
        let fx = b.sys.tick(&b.world, 4);
        b.world.apply(&fx);
        let after = b.sys.state().rumors.len();
        max_processed = max_processed.max(before.saturating_sub(after));
    }
    assert!(max_processed <= 4, "бюджет tick соблюдён");
    assert!(
        b.sys.state().rumors.is_empty(),
        "за двое суток слух разошёлся"
    );
    let learned = ids
        .iter()
        .filter(|id| {
            b.sys
                .knowledge_of(**id)
                .iter()
                .any(|f| f.key() == fact.key() && f.object == fact.object)
        })
        .count();
    assert!(learned > 3, "узнали {learned}");
}
