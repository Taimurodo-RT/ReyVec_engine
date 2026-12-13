//! Сквозные сценарии: демо-деревня, настоящий пакет, тестовый мир.
//! Каждый тест — один принцип дизайн-документа.

use dlg_testkit::{Bench, text, trace};
use dlg_types::*;

/// Пример из дизайн-документа: «а где сейчас барон?» стражнику.
/// Доверие 55 → готовность 10 → ответ; доверие 5 → −40 → отказ из недоверия.
#[test]
fn design_doc_example_answer_and_refusal() {
    let mut b = Bench::demo(42);
    b.sys.trace = true;
    b.world.vars.insert("quest.bandits".into(), 1); // без сцены квеста
    b.set_trust("demo.guard", 55);
    let (c, _) = b.talk("demo.guard");
    let t = b.say(c, "а где сейчас барон?");
    let s = text(&t);
    assert!(s.contains("столице"), "{s}");
    assert!(trace(&t).contains("готовность 10"), "{}", trace(&t));
    // Стражник о господине — с почтением (мнение 50 → уважительное имя).
    assert!(s.contains("сеньор"), "{s}");
    assert!(
        t.effects
            .iter()
            .any(|e| matches!(e, Effect::HeroLearnedFact { .. }))
    );
    b.send(c, PlayerInput::Bye);

    b.set_trust("demo.guard", 5);
    let (c, _) = b.talk("demo.guard");
    let t = b.say(c, "а где сейчас барон?");
    assert!(trace(&t).contains("готовность -40"), "{}", trace(&t));
    assert!(trace(&t).contains("Distrust"), "{}", trace(&t));
    assert!(!text(&t).contains("столице"), "{}", text(&t));
}

/// Персонаж говорит из своих знаний: заблуждение травницы и незнание кузнеца.
#[test]
fn speaks_from_own_knowledge() {
    let mut b = Bench::demo(1);
    b.set_trust("demo.herbalist", 80);
    let (c, _) = b.talk("demo.herbalist");
    let t = b.say(c, "где барон?");
    assert!(
        text(&t).contains("замке"),
        "травница заблуждается: {}",
        text(&t)
    );
    assert!(t.lines[0].marks.lie.is_none(), "заблуждение — не ложь");

    b.set_trust("demo.smith", 80);
    let (c, _) = b.talk("demo.smith");
    let t = b.say(c, "где барон?");
    assert!(!text(&t).contains("столиц"), "{}", text(&t));
    assert!(!text(&t).contains("замке"), "{}", text(&t));
}

/// Тайна и намеренная ложь: купец с низкой честностью прикрывается разбойниками
/// и держится своей версии; метка лжи несёт правду.
#[test]
fn secret_and_consistent_lie() {
    let mut b = Bench::demo(7);
    let (c, _) = b.talk("demo.merchant");
    let t = b.say(c, "кто украл амулет?");
    let lie = t.lines[0].marks.lie.expect("купец лжёт");
    assert_eq!(lie.object, b.id("demo.merchant"));
    assert!(text(&t).contains("разбойник"), "{}", text(&t));
    b.send(c, PlayerInput::Bye);
    let (c, _) = b.talk("demo.merchant");
    let t2 = b.say(c, "так кто украл амулет?");
    assert!(
        text(&t2).contains("разбойник"),
        "та же версия: {}",
        text(&t2)
    );
}

/// Слухи: событие видел капитан; через несколько часов знает стражник,
/// ещё позже — кузнец, и рассказывает герою новость сам.
#[test]
fn rumors_spread_with_delay() {
    let mut b = Bench::demo(3);
    b.set_trust("demo.smith", 70);
    // Герой интересовался бароном у кузнеца.
    let (c, _) = b.talk("demo.smith");
    b.say(c, "где барон?");
    b.send(c, PlayerInput::Bye);

    let fact = b.fact("demo.baron", "core.located", "demo.castle");
    let captain = b.id("demo.captain");
    let guard = b.id("demo.guard");
    let smith = b.id("demo.smith");
    b.world.truth.retain(|f| f.key() != fact.key());
    b.world.truth.push(fact);
    b.sys.on_event(
        &b.world,
        WorldEvent::FactHappened {
            fact,
            witnesses: vec![captain],
            settlement: None,
        },
    );
    let knows = |b: &Bench, who| {
        b.sys
            .knowledge_of(who)
            .iter()
            .any(|f| f.key() == fact.key() && f.object == fact.object)
    };
    assert!(knows(&b, captain));
    assert!(!knows(&b, guard), "слух ещё не дошёл");
    b.hours(3);
    assert!(knows(&b, guard), "через пару часов знает знакомый");
    b.hours(6);
    assert!(knows(&b, smith), "через ещё пару переходов — кузнец");
    // Пересказ слуха: достоверность ниже, источник — знакомый.
    let f = b
        .sys
        .knowledge_of(smith)
        .into_iter()
        .find(|f| f.key() == fact.key())
        .unwrap();
    assert!(f.certainty < 100 && f.source.is_some());
    // Новость по теме, о которой спрашивали.
    let (_, t) = b.talk("demo.smith");
    assert!(text(&t).contains("замке"), "{}", text(&t));
}

/// Сцена переживает побочный вопрос и продолжается; выбор даёт эффекты.
#[test]
fn scene_survives_side_question() {
    let mut b = Bench::demo(5);
    b.set_trust("demo.guard", 55);
    let (c, t) = b.talk("demo.guard");
    assert_eq!(t.hints.choices.len(), 3, "сцена квеста предлагает варианты");
    let t = b.say(c, "а где барон?");
    assert!(text(&t).contains("столице"), "{}", text(&t));
    assert_eq!(
        t.hints.choices.len(),
        3,
        "после побочного вопроса сцена на месте"
    );
    let t = b.say(c, "помогу");
    assert_eq!(b.world.vars.get("quest.bandits.taken"), Some(&1));
    assert!(text(&t).contains("мельниц"), "{}", text(&t));
    let t = b.send(c, PlayerInput::Choice(t.hints.choices[0].0));
    assert!(
        t.effects
            .iter()
            .any(|e| matches!(e, Effect::SetVar { key, value: 1 } if key == "quest.bandits"))
    );
    // Сцена завершена и больше не начинается.
    b.send(c, PlayerInput::Bye);
    let (_, t) = b.talk("demo.guard");
    assert!(t.hints.choices.is_empty());
}

/// Запрет прерывания: в узле «награда» побочный вопрос не уводит разговор.
#[test]
fn scene_node_not_interruptible() {
    let mut b = Bench::demo(5);
    b.sys.trace = true;
    b.set_trust("demo.guard", 30);
    let (c, _) = b.talk("demo.guard");
    let t = b.say(c, "сколько заплатят?");
    assert!(text(&t).contains("5 монет"), "{}", text(&t));
    let t = b.say(c, "где барон?");
    assert!(trace(&t).contains("перебивать нельзя"), "{}", trace(&t));
    assert!(!text(&t).contains("столице"));
}

/// Сообщение игрока: вера по доверию, правдоподобию и мудрости.
#[test]
fn belief_of_told_fact() {
    let mut b = Bench::demo(9);
    b.sys.trace = true;
    // Кузнец не знает, где барон: правдоподобие «неизвестно».
    b.set_trust("demo.smith", 90);
    let (c, _) = b.talk("demo.smith");
    let t = b.say(c, "барон уехал в столицу");
    assert!(trace(&t).contains("вера"), "{}", trace(&t));
    let smith = b.id("demo.smith");
    let went = b.fact("demo.baron", "core.went", "demo.capital");
    assert!(
        b.sys
            .knowledge_of(smith)
            .iter()
            .any(|f| f.key() == went.key()),
        "поверил и запомнил"
    );
    // Стражник уже знает — «знаю».
    b.world.vars.insert("quest.bandits".into(), 1);
    let (c, _) = b.talk("demo.guard");
    let t = b.say(c, "барон уехал в столицу");
    assert!(trace(&t).contains("уже знает"), "{}", trace(&t));
}

/// Угроза: доверие падает, стражник не уступает.
#[test]
fn threat_lowers_trust() {
    let mut b = Bench::demo(11);
    let before = b.world.trust_of(b.id("demo.merchant"), b.world.hero);
    let (c, _) = b.talk("demo.merchant");
    b.say(c, "я тебя убью");
    let after = b.world.trust_of(b.id("demo.merchant"), b.world.hero);
    assert!(after < before, "{before} → {after}");
}

/// Детерминизм: одно зерно — один и тот же разговор, побайтно.
#[test]
fn determinism_same_seed_same_transcript() {
    fn run(seed: u64) -> String {
        let mut b = Bench::demo(seed);
        let mut out = String::new();
        for who in [
            "demo.guard",
            "demo.merchant",
            "demo.smith",
            "demo.herbalist",
        ] {
            b.set_trust(who, 45);
            let (c, t) = b.talk(who);
            out += &text(&t);
            for line in [
                "где барон?",
                "расскажи про амулет",
                "кто такой капитан",
                "пока",
            ] {
                out += &text(&b.say(c, line));
            }
            b.hours(5);
        }
        out
    }
    assert_eq!(run(77), run(77));
    let a = run(77);
    let differs = (0..8).any(|s| run(s) != a);
    assert!(differs, "разные зёрна дают разные варианты фраз");
}

/// Сохранение посреди разговора: загруженная копия продолжает так же,
/// как непрерывный прогон.
#[test]
fn save_restore_mid_conversation() {
    let lines = [
        "где барон?",
        "кто такой капитан",
        "расскажи о капитане",
        "пока",
    ];
    let mut a = Bench::demo(21);
    a.set_trust("demo.guard", 30);
    let (c, _) = a.talk("demo.guard");
    a.say(c, lines[0]);
    let saved = a.sys.save();
    let world_copy = a.world.clone();
    let rest_a: Vec<String> = lines[1..].iter().map(|l| text(&a.say(c, l))).collect();

    let mut b = Bench::demo(21);
    b.world = world_copy;
    b.sys.restore(&saved).expect("загрузка");
    let rest_b: Vec<String> = lines[1..].iter().map(|l| text(&b.say(c, l))).collect();
    assert_eq!(rest_a, rest_b);
}

/// Горячая подмена пакета: состояние переносится по именам.
#[test]
fn swap_pack_keeps_state() {
    let mut b = Bench::demo(4);
    b.set_trust("demo.smith", 60);
    let (c, _) = b.talk("demo.smith");
    b.say(c, "кто такой барон");
    b.send(c, PlayerInput::Bye);
    let before = b.sys.state().hero.facts.len();
    assert!(before > 0);
    let (pack, _) = dlg_testkit::build_content(&b.content).unwrap();
    b.world.set_pack(pack.clone());
    b.sys.swap_pack(pack).unwrap();
    assert_eq!(b.sys.state().hero.facts.len(), before);
}

/// Микросюжет: обида стражника на капитана созревает через дни и даёт побуждение.
#[test]
fn plot_advances_and_urges() {
    let mut b = Bench::demo(13);
    b.world.vars.insert("quest.bandits".into(), 1);
    b.set_trust("demo.guard", 50);
    let (c, _) = b.talk("demo.guard");
    // Первая добавка — забота о разбойниках, вторая — реплика микросюжета.
    b.say(c, "расскажи о капитане");
    let t = b.say(c, "а что капитан?");
    assert!(text(&t).contains("ни во что не ставит"), "{}", text(&t));
    b.send(c, PlayerInput::Bye);
    b.hours(24 * 4);
    let guard = b.id("demo.guard");
    assert!(
        b.world
            .log
            .urges
            .iter()
            .any(|u| u.who == guard && u.kind == UrgeKind::Tell),
        "побуждение рассказать о капитане"
    );
}

/// Разговор двух NPC: знание передаётся, герой подслушивает.
#[test]
fn npc_conversation_transfers_knowledge() {
    let mut b = Bench::demo(17);
    let herbalist = b.id("demo.herbalist");
    let merchant = b.id("demo.merchant");
    let t = b
        .sys
        .converse(&b.world, herbalist, merchant, ConvMode::Spoken);
    b.world.apply(&t.effects);
    assert!(!t.lines.is_empty());
    let amulet = b.id("demo.amulet");
    assert!(
        b.sys
            .knowledge_of(merchant)
            .iter()
            .any(|f| f.subject == amulet && f.source == Some(herbalist)),
        "купец услышал про амулет от травницы"
    );
}

/// Неполное понимание: опечатки исправляются, непонятое — переспрос.
#[test]
fn typos_and_clarify() {
    let mut b = Bench::demo(2);
    b.sys.trace = true;
    b.world.vars.insert("quest.bandits".into(), 1);
    b.set_trust("demo.guard", 60);
    let (c, _) = b.talk("demo.guard");
    let t = b.say(c, "где баорн?");
    assert!(trace(&t).contains("баорн→барон"), "{}", trace(&t));
    assert!(text(&t).contains("столице"), "{}", text(&t));
    let t = b.say(c, "абракадабра фыва");
    assert!(trace(&t).contains("переспросить"), "{}", trace(&t));
    // «он» — последний предмет разговора.
    let t = b.say(c, "а кому он служит?");
    assert!(trace(&t).contains("demo.baron"), "{}", trace(&t));
}

/// Состояние персонажа: тревога — не разговаривает; пьян — речь меняется.
#[test]
fn state_affects_speech() {
    let mut b = Bench::demo(8);
    let guard = b.id("demo.guard");
    b.world.set_state(guard, "alarm", Some("тревога"));
    let (_, t) = b.talk("demo.guard");
    assert!(t.ended, "при тревоге разговор не начинается");
    b.world.set_state(guard, "alarm", None);
    b.world.set_state(guard, "drunk", Some("мертвецки"));
    b.world.vars.insert("quest.bandits".into(), 1);
    b.set_trust("demo.guard", 60);
    let (c, _) = b.talk("demo.guard");
    let mut hic = false;
    for _ in 0..4 {
        hic |= text(&b.say(c, "где барон?")).contains("ик");
    }
    assert!(hic, "пьяный стражник икает");
}
