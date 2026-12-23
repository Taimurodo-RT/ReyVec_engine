//! Сю.13: диалог текстом, как пьеса, — туда и обратно без потерь.

use reyvec_story::text::{from_text, to_text};
use reyvec_story::{Dialog, EXAMPLE, Node, Story};

fn example() -> Story {
    let (s, problems) = Story::from_texts(EXAMPLE);
    assert!(problems.is_empty(), "{problems:?}");
    s
}

fn ron(d: &Dialog) -> String {
    ron::to_string(d).unwrap()
}

#[test]
fn example_dialogs_go_to_text_and_back_unchanged() {
    let s = example();
    for d in s.dialogs.values() {
        let text = to_text(d);
        let back = from_text(&text, d).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        assert_eq!(ron(&back), ron(d), "{text}");
    }
    let t = to_text(&s.dialogs["kuznec.privet"]);
    assert!(
        t.contains("== chuzhak\nkuznec: Чего надо, чужак? Я кузнец, если что.\n-> vopros"),
        "{t}"
    );
    assert!(
        t.contains("* Мне нужен меч. [если quest.mech.state == \"none\"] -> pro_mech"),
        "{t}"
    );
    assert!(
        t.contains("живая kuznec (20 слов; может: relation.add):"),
        "{t}"
    );
}

#[test]
fn every_card_kind_round_trips() {
    let text = r#"== a
если hero.money >= 10 -> b
иначе -> c

== b
hero.money -= 10
kuznec.znakom = true
hero.name = "Ян \"Меч\""
-> c

== c
событие quest.add("mech", "ruda", 2)
-> d

== d
выполнить open_door("vorota", 1.5, false)
-> e

== e
пауза 1.5
-> f

== f
пауза
-> g

== g
наугад -> h, i

== h
процент 30 -> i | j

== i
перейти kuznec.ruda#nachalo

== j
kuznec: Две строки:\nвторая.
-> k

== k
живая kuznec (12 слов; может: relation.add, memory.add): похвалить героя
запасной: Молодец.
-> z

== z
конец
"#;
    let empty = Dialog {
        format: "reyvec-dialog".into(),
        version: 1,
        id: "t".into(),
        title: String::new(),
        with: Vec::new(),
        about: String::new(),
        place: String::new(),
        start: String::new(),
        lines: Default::default(),
        nodes: Vec::new(),
        notes: Default::default(),
        groups: Vec::new(),
    };
    let d = from_text(text, &empty).unwrap();
    assert_eq!(d.nodes.len(), 12);
    match &d.nodes[1] {
        Node::Set { changes, .. } => {
            assert_eq!(changes[0].add, Some(-10.0));
            assert_eq!(
                changes[2].to,
                Some(reyvec_story::Value::Text("Ян \"Меч\"".into()))
            );
        }
        n => panic!("{n:?}"),
    }
    match &d.nodes[9] {
        Node::Line { text, .. } => assert_eq!(text, "Две строки:\nвторая."),
        n => panic!("{n:?}"),
    }
    // Новые карточки встают на схеме в ряд, а не друг на друга.
    let xs: Vec<f32> = d
        .nodes
        .iter()
        .map(|n| match n {
            Node::End { at, .. } => at.0,
            _ => -1.0,
        })
        .collect();
    assert!(xs[11] > 0.0);
    let again = from_text(&to_text(&d), &d).unwrap();
    assert_eq!(ron(&again), ron(&d));
}

#[test]
fn positions_settings_and_keys_stay_after_a_text_edit() {
    let s = example();
    let d = &s.dialogs["kuznec.privet"];
    let text = to_text(d).replace("Что тебе нужно?", "Ну, что нужно?");
    let back = from_text(&text, d).unwrap();
    let old = d.node("po_imeni").unwrap();
    let new = back.node("po_imeni").unwrap();
    assert_eq!(ron_node(old), ron_node(new), "настроение и место — те же");
    match back.node("vopros").unwrap() {
        Node::Line { text, .. } => assert_eq!(text, "Ну, что нужно?"),
        n => panic!("{n:?}"),
    }
}

fn ron_node(n: &Node) -> String {
    ron::to_string(n).unwrap()
}

#[test]
fn mistakes_are_shown_by_line() {
    let s = example();
    let d = &s.dialogs["kuznec.privet"];
    let e = from_text(
        "привет\n== a\nkuznec Что?\n== a\nконец\n== B\nконец\n== c\nпауза два\n",
        d,
    )
    .unwrap_err();
    let lines: Vec<usize> = e.iter().map(|e| e.line).collect();
    assert_eq!(lines, [1, 3, 4, 6, 9], "{e:?}");
    assert!(e[1].text.contains("непонятная строка"), "{e:?}");
    assert!(e[2].text.contains("уже есть"), "{e:?}");
}

#[test]
fn notes_stay_with_their_cards() {
    let s = example();
    let d = &s.dialogs["kuznec.privet"];
    let text = to_text(d)
        .replacen(
            "== chuzhak\n",
            "== chuzhak\n// грубит, пока не знакомы\n",
            1,
        )
        .replacen("== nachalo\n", "// черновик: кузнец\n\n== nachalo\n", 1);
    let back = from_text(&text, d).unwrap();
    assert_eq!(back.notes["chuzhak"], vec!["грубит, пока не знакомы"]);
    assert_eq!(back.notes[""], vec!["черновик: кузнец"]);
    // В тексте пометка снова под своим заголовком, и туда-обратно ничего не меняется.
    let again = to_text(&back);
    assert!(
        again.starts_with("// черновик: кузнец\n\n== nachalo\n"),
        "{again}"
    );
    assert!(
        again.contains("== chuzhak\n// грубит, пока не знакомы\nkuznec:"),
        "{again}"
    );
    assert_eq!(ron(&from_text(&again, &back).unwrap()), ron(&back));
    // Пометки пишутся в файл диалога и читаются обратно.
    let file: Dialog = ron::from_str(&ron(&back)).unwrap();
    assert_eq!(file.notes, back.notes);
    // Карточку удалили — её пометки уходят вместе с ней.
    let text = to_text(&back).replace("-> chuzhak", "-> vopros");
    let start = text.find("== chuzhak").unwrap();
    let end = start + text[start..].find("\n\n").unwrap() + 2;
    let cut = format!("{}{}", &text[..start], &text[end..]);
    let back = from_text(&cut, &back).unwrap();
    assert!(!back.notes.contains_key("chuzhak"), "{:?}", back.notes);
}

#[test]
fn renamed_card_keeps_its_place_settings_and_start() {
    let s = example();
    let mut d = s.dialogs["kuznec.privet"].clone();
    let start = d.start_node().unwrap().to_string();
    d.start.clone_from(&start);
    let d = &d;
    // Переименовали реплику «spasibo» и первую карточку вместе со всеми стрелками на них.
    let text = to_text(d)
        .replace("spasibo", "blagodarit")
        .replace(&format!("== {start}\n"), "== vhod\n");
    let back = from_text(&text, d).unwrap();
    let old = d.node("spasibo").unwrap();
    let new = back.node("blagodarit").unwrap();
    assert_eq!(
        ron_node(old).replace("spasibo", "blagodarit"),
        ron_node(new),
        "место и настроение — от прежней карточки"
    );
    let vhod = back.node("vhod").unwrap();
    assert_eq!(
        ron_node(d.node(&start).unwrap()).replace(&format!("\"{start}\""), "\"vhod\""),
        ron_node(vhod)
    );
    assert_eq!(
        back.start_node(),
        Some("vhod"),
        "начало переехало на новое имя"
    );
}

#[test]
fn scene_card_round_trips_and_sets_the_shot() {
    let text = "== s
сцена фон=assets/pictures/kuznya.png слева=kuznec:zloy справа=kuznec музыка=assets/sounds/kuznya.ogg затемнение=0.5
-> j

== j
kuznec: Привет.
-> z

== z
конец
";
    let mut s = example();
    let old = s.dialogs["kuznec.privet"].clone();
    let mut d = from_text(text, &old).unwrap();
    d.id = "scena".into();
    match &d.nodes[0] {
        Node::Scene { shot, .. } => {
            assert_eq!(shot.background, "assets/pictures/kuznya.png");
            assert_eq!(shot.left.as_ref().unwrap().mood, "zloy");
            assert!(shot.center.is_none());
            assert_eq!(shot.right.as_ref().unwrap().who, "kuznec");
            assert_eq!(shot.fade, 0.5);
        }
        n => panic!("{n:?}"),
    }
    assert_eq!(to_text(&d).lines().nth(1), text.lines().nth(1));
    let again = from_text(&to_text(&d), &d).unwrap();
    assert_eq!(ron(&again), ron(&d));
    assert!(from_text("== s\nсцена слева=\n", &old).is_err());
    assert!(from_text("== s\nсцена сверху=kuznec\n", &old).is_err());

    // Сцена — тихая карточка: игрок сразу видит реплику, а кадр лежит в разговоре.
    s.dialogs.insert("scena".into(), d);
    let mut state = s.new_state();
    let mut talk = s.talk("scena").unwrap();
    assert!(talk.shot.is_none());
    match s.step(&mut talk, &mut state) {
        reyvec_story::Step::Line(l) => assert_eq!(l.text, "Привет."),
        st => panic!("{st:?}"),
    }
    assert_eq!(
        talk.shot.as_ref().unwrap().music,
        "assets/sounds/kuznya.ogg"
    );

    // Неизвестный персонаж в кадре — ошибка проверки.
    if let Some(Node::Scene { shot, .. }) = s.dialogs.get_mut("scena").map(|d| &mut d.nodes[0]) {
        shot.center = Some(reyvec_story::Actor {
            who: "nikto".into(),
            ..Default::default()
        });
    }
    let problems = reyvec_story::check::check(&mut s);
    assert!(
        problems
            .iter()
            .any(|p| !p.warning && p.place == "s" && p.text.contains("«nikto»")),
        "{problems:?}"
    );
}

/// Нв.8: карточка «Игра» — текстом `игра scenes/x.rscene`; проигрыватель отдаёт шаг
/// `Play` со сценой и после него идёт дальше по стрелке.
#[test]
fn play_card_round_trips_and_hands_the_scene_to_the_game() {
    let text = "== s
игра scenes/les-1.rscene
-> j

== j
kuznec: Вернулся.
-> z

== z
конец
";
    let mut s = example();
    let old = s.dialogs["kuznec.privet"].clone();
    let mut d = from_text(text, &old).unwrap();
    d.id = "vstavka".into();
    match &d.nodes[0] {
        Node::Play { scene, next, .. } => {
            assert_eq!(scene, "scenes/les-1.rscene");
            assert_eq!(next, "j");
        }
        n => panic!("{n:?}"),
    }
    assert_eq!(to_text(&d).lines().nth(1), text.lines().nth(1));
    let again = from_text(&to_text(&d), &d).unwrap();
    assert_eq!(ron(&again), ron(&d));
    assert!(from_text("== s\nигра\n", &old).is_err());

    s.dialogs.insert("vstavka".into(), d);
    let mut state = s.new_state();
    let mut talk = s.talk("vstavka").unwrap();
    assert_eq!(
        s.step(&mut talk, &mut state),
        reyvec_story::Step::Play {
            scene: "scenes/les-1.rscene".into()
        }
    );
    match s.step(&mut talk, &mut state) {
        reyvec_story::Step::Line(l) => assert_eq!(l.text, "Вернулся."),
        other => panic!("{other:?}"),
    }
}
