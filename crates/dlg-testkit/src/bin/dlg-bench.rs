//! Замер производительности на синтетическом мире.
//!
//! `cargo run --release -p dlg-testkit --bin dlg-bench -- [жителей=500] [поселений=8]`
//!
//! Меряет: сборку пакета, размер пакета и сохранения, время хода разговора
//! (среднее и худшее), время tick с бюджетом, разговоры NPC между собой.

use std::time::{Duration, Instant};

use dlg_testkit::synthetic::{Synthetic, generate};
use dlg_testkit::{Bench, build_content};
use dlg_types::*;

fn ms(d: Duration) -> String {
    // Целыми: микросекунды → «1.234 мс» (float в коде модуля запрещён линтом).
    let us = d.as_micros();
    format!("{}.{:03} мс", us / 1000, us % 1000)
}

fn main() {
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let npcs = args.first().copied().unwrap_or(500);
    let settlements = args.get(1).copied().unwrap_or(8);
    let dir = std::env::temp_dir().join(format!("dlg-bench-{npcs}"));
    generate(&dir, &Synthetic { npcs, settlements }).expect("генерация");

    let t = Instant::now();
    let (pack, report) = build_content(&dir).expect("сборка");
    let build = t.elapsed();
    let bytes = dlg_build::encode(&pack);
    println!("жителей {npcs}, поселений {settlements}");
    println!(
        "сборка пакета: {} ({} понятий, {} шаблонов)",
        ms(build),
        pack.concepts.len(),
        pack.templates.len()
    );
    println!("размер пакета: {} КБ", bytes.len() / 1024);
    if !report.holes.is_empty() {
        println!("дыр: {}", report.holes.len());
    }

    let mut b = Bench::new(&dir, 7).expect("стенд");
    let ids: Vec<CharId> = (0..npcs)
        .filter_map(|i| b.world.id(&format!("bench.p{i}")))
        .collect();
    let hero = b.world.hero;
    for &id in &ids {
        b.world.set_trust(id, hero, 50);
    }
    // Ходы разговора: каждый житель, по 4 вопроса.
    let questions = ["где житель?", "кому ты служишь", "чем торгуешь?", "пока"];
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let mut turns = 0u32;
    let t_all = Instant::now();
    for &id in &ids {
        let t = Instant::now();
        let (c, tr) = b.sys.begin(&b.world, id, hero, ConvMode::Spoken);
        b.world.apply(&tr.effects);
        let d = t.elapsed();
        worst = worst.max(d);
        total += d;
        turns += 1;
        for q in questions {
            let t = Instant::now();
            let tr = b.sys.input(&b.world, c, PlayerInput::Text(q.into()));
            let d = t.elapsed();
            b.world.apply(&tr.effects);
            worst = worst.max(d);
            total += d;
            turns += 1;
        }
    }
    println!(
        "ходов разговора: {turns} за {}, в среднем {}, худший {}",
        ms(t_all.elapsed()),
        ms(total / turns),
        ms(worst)
    );

    // Слухи: событие видят 10 жителей разных поселений.
    for k in 0..10 {
        let w = ids[k * ids.len() / 10];
        let fact = Fact {
            subject: ids[(k * 37) % ids.len()],
            relation: b.world.pack().relation_by_key("core.located").unwrap(),
            object: b.world.id(&format!("bench.s{}", k % settlements)).unwrap(),
            when: b.world.now,
            learned: b.world.now,
            source: None,
            certainty: 100,
        };
        b.sys.on_event(
            &b.world,
            WorldEvent::FactHappened {
                fact,
                witnesses: vec![w],
                settlement: None,
            },
        );
    }
    let budget = 64;
    let mut worst_tick = Duration::ZERO;
    let mut ticks = 0;
    let mut effects = 0;
    let t_all = Instant::now();
    for _ in 0..(24 * 3) {
        b.world.advance_minutes(60);
        let t = Instant::now();
        let fx = b.sys.tick(&b.world, budget);
        worst_tick = worst_tick.max(t.elapsed());
        effects += fx.len();
        b.world.apply(&fx);
        ticks += 1;
    }
    println!(
        "tick (бюджет {budget}): {ticks} тиков за {}, худший {}, эффектов {effects}, слухов в пути {}",
        ms(t_all.elapsed()),
        ms(worst_tick),
        b.sys.state().rumors.len()
    );

    // Разговоры NPC между собой (тихий режим).
    let t = Instant::now();
    let pairs = 200.min(ids.len() - 1);
    for i in 0..pairs {
        let tr = b
            .sys
            .converse(&b.world, ids[i], ids[i + 1], ConvMode::Silent);
        b.world.apply(&tr.effects);
    }
    println!("разговоров NPC (тихо): {pairs} за {}", ms(t.elapsed()));

    let save = b.sys.save();
    println!(
        "сохранение: {} КБ, личных состояний {}",
        save.len() / 1024,
        b.sys.state().personas.len()
    );
    let t = Instant::now();
    let mut copy = dlg_core::DialogSystem::from_pack(pack, 7);
    copy.restore(&save).expect("загрузка");
    println!("загрузка сохранения: {}", ms(t.elapsed()));
}
