//! ЛЭ.1: события для логики экрана, строка `script(…)`, номер строки `for`, факты.

use super::*;

const SHOP: &str = r##"
    head {
        script("scenes/scripts/ekrany/shop.rlogic")
    }
    screen Shop {
        Column {
            Text("Монеты: \(screen.coins)")
            for item in game.shop.items {
                Row {
                    Text("\(item.name)")
                    Button("Купить").id(buy).size(200, 40)
                }
            }
            Toggle($settings.music).id(music).size(200, 40)
            TextField($screen.promo, max: 8).id(promo).size(200, 40)
            Button("Дальше") { open(Done) }.id(next).size(200, 40)
            Button("Без имени").size(200, 40)
        }.align(top_left).visible(screen.ready)
    }
    screen Done {
        Button("Назад") { back() }.id(back_btn).size(200, 40)
    }
"##;

fn shop() -> UiScreen {
    let mut ui = UiScreen::parse(SHOP).unwrap();
    ui.set_number("game.shop.items.count", 3.0);
    for i in 0..3 {
        ui.set_text(&format!("game.shop.items.{i}.name"), &format!("товар {i}"));
    }
    ui.set_flag("screen.ready", true);
    ui.set_number("screen.coins", 5.0);
    ui.set_flag("settings.music", false);
    ui.set_text("screen.promo", "");
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    ui
}

fn tap(ui: &mut UiScreen, i: usize) -> Option<UiEvent> {
    let r = ui.draw.targets[i].rect;
    ui.pointer_move([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]);
    ui.pointer_down();
    ui.pointer_up()
}

fn target(ui: &UiScreen, id: &str, row: Option<usize>) -> usize {
    ui.draw
        .targets
        .iter()
        .position(|t| t.id.as_deref() == Some(id) && t.row == row)
        .unwrap_or_else(|| panic!("нет блока {id} {row:?}"))
}

#[test]
fn script_line_is_read_from_head() {
    let ui = shop();
    assert_eq!(ui.script(), Some("scenes/scripts/ekrany/shop.rlogic"));
    let plain = UiScreen::parse("screen A { Text(\"а\") }").unwrap();
    assert_eq!(plain.script(), None);
}

#[test]
fn bad_script_lines_are_errors() {
    let wrong = |src: &str| UiScreen::parse(src).err().expect(src).to_string();
    assert!(wrong("head { script(\"a.txt\") } screen A { }").contains(".rlogic или .luau"));
    assert!(wrong("head { script(menu) } screen A { }").contains("script("));
    assert!(
        wrong("head { script(\"a.luau\") script(\"b.luau\") } screen A { }")
            .contains("один файл логики")
    );
}

#[test]
fn buttons_in_a_list_know_their_row() {
    let mut ui = shop();
    let second = target(&ui, "buy", Some(1));
    assert!(tap(&mut ui, second).is_some());
    assert_eq!(
        ui.take_events(),
        [ScreenEvent::Click {
            id: "buy".into(),
            row: Some(1)
        }]
    );
    // Блок без `.id` логике событий не шлёт; надпись остаётся его именем для игры.
    let nameless = ui
        .draw
        .targets
        .iter()
        .position(|t| t.name == "Без имени")
        .unwrap();
    assert!(tap(&mut ui, nameless).is_some());
    assert!(ui.take_events().is_empty());
}

#[test]
fn changes_and_enter_reach_the_script() {
    let mut ui = shop();
    let music = target(&ui, "music", None);
    tap(&mut ui, music);
    assert_eq!(
        ui.take_events(),
        [ScreenEvent::Change {
            id: "music".into(),
            row: None,
            value: syntax::Value::Name("true".into()),
        }]
    );
    let promo = target(&ui, "promo", None);
    tap(&mut ui, promo);
    assert!(ui.type_text("ЛЕТО"));
    ui.key(UiKey::Activate);
    // Поле шлёт `change` на набранное (Вт.15) и `submit` на Enter с готовым текстом.
    assert_eq!(
        ui.take_events(),
        [
            ScreenEvent::Change {
                id: "promo".into(),
                row: None,
                value: syntax::Value::Text("ЛЕТО".into()),
            },
            ScreenEvent::Submit {
                id: "promo".into(),
                row: None,
                text: "ЛЕТО".into(),
            },
        ]
    );
}

#[test]
fn opening_a_screen_closes_the_old_one_after_the_click() {
    let mut ui = shop();
    ui.announce_opened();
    let next = target(&ui, "next", None);
    tap(&mut ui, next);
    assert_eq!(ui.current(), "Done");
    assert_eq!(
        ui.take_events(),
        [
            ScreenEvent::Opened {
                screen: "Shop".into()
            },
            ScreenEvent::Click {
                id: "next".into(),
                row: None
            },
            ScreenEvent::Closed {
                screen: "Shop".into()
            },
            ScreenEvent::Opened {
                screen: "Done".into()
            },
        ]
    );
    ui.draw([1920.0, 1080.0]);
    tap(&mut ui, 0);
    assert_eq!(ui.current(), "Shop");
    let events = ui.take_events();
    assert_eq!(
        events[1..],
        [
            ScreenEvent::Closed {
                screen: "Done".into()
            },
            ScreenEvent::Opened {
                screen: "Shop".into()
            },
        ]
    );
    // Сборка заново (правка файла, новые данные списка) событий не шлёт.
    ui.set_number("game.shop.items.count", 2.0);
    ui.draw([1920.0, 1080.0]);
    assert!(ui.take_events().is_empty());
}

#[test]
fn facts_list_screens_named_blocks_and_screen_keys() {
    let ui = shop();
    let f = ui.facts();
    assert_eq!(f.screens, ["Shop", "Done"]);
    let got: Vec<(&str, &str, &[&str], bool)> = f
        .elements
        .iter()
        .map(|e| (e.id.as_str(), e.screen.as_str(), &e.events[..], e.in_row))
        .collect();
    assert_eq!(
        got,
        [
            (
                "buy",
                "Shop",
                &["click", "hover", "leave", "hold"][..],
                true
            ),
            (
                "music",
                "Shop",
                &["change", "hover", "leave", "hold"][..],
                false
            ),
            (
                "promo",
                "Shop",
                &["change", "submit", "hover", "leave", "hold"][..],
                false
            ),
            (
                "next",
                "Shop",
                &["click", "hover", "leave", "hold"][..],
                false
            ),
            (
                "back_btn",
                "Done",
                &["click", "hover", "leave", "hold"][..],
                false
            ),
        ]
    );
    assert_eq!(f.reads, ["screen.coins", "screen.promo", "screen.ready"]);
    // Список фактов не зависит от данных: пустой магазин — та же кнопка «buy».
    let empty = UiScreen::parse(SHOP).unwrap();
    assert_eq!(empty.facts(), f);
}

#[test]
fn a_choice_reports_the_option_that_was_pressed() {
    let mut ui = UiScreen::parse(
        r#"screen M {
            Column {
                Row { Text("Легко") }.choose($settings.level, "easy").id(easy).size(200, 40)
                Row { Text("Трудно") }.choose($settings.level, "hard").id(hard).size(200, 40)
            }.align(top_left)
        }"#,
    )
    .unwrap();
    ui.set_text("settings.level", "easy");
    ui.draw([1920.0, 1080.0]);
    let hard = target(&ui, "hard", None);
    tap(&mut ui, hard);
    assert_eq!(
        ui.take_events(),
        [ScreenEvent::Change {
            id: "hard".into(),
            row: None,
            value: syntax::Value::Text("hard".into()),
        }]
    );
}

#[test]
fn an_empty_drop_needs_an_id_and_only_tells_the_script() {
    let e = UiScreen::parse("screen M { Row { }.drop().size(100, 100) }")
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains(".id"), "{e}");
    let mut ui = UiScreen::parse(
        r#"screen M {
            Column {
                Row { Text("меч") }.drag("sword").size(200, 40)
                Row { }.drop().id(cell).size(200, 200)
            }.align(top_left)
        }"#,
    )
    .unwrap();
    ui.draw([1920.0, 1080.0]);
    let from = ui.draw.targets[0].rect;
    let to = ui.draw.targets[target(&ui, "cell", None)].rect;
    ui.pointer_move([(from[0] + from[2]) / 2.0, (from[1] + from[3]) / 2.0]);
    ui.pointer_down();
    ui.pointer_move([(to[0] + to[2]) / 2.0, (to[1] + to[3]) / 2.0]);
    ui.draw([1920.0, 1080.0]);
    assert_eq!(ui.pointer_up(), None, "игре нечего звать");
    let events: Vec<ScreenEvent> = ui
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ScreenEvent::Drop { .. }))
        .collect();
    assert_eq!(
        events,
        [ScreenEvent::Drop {
            id: "cell".into(),
            row: None,
            what: syntax::Value::Text("sword".into()),
        }]
    );
}

/// Вз.7: мышь пришла на блок с `.id` и ушла — `Hover` и `Leave`; держат нажатым дольше
/// 0,5 с — `Hold`. Блок без `.id` скрипту ничего не шлёт.
#[test]
fn hover_leave_and_hold_reach_the_script() {
    let mut ui = UiScreen::parse(
        r#"screen M {
            Column {
                Button("Карта") { log("x") }.id(card).size(200, 100)
                Button("Безымянная") { log("y") }.size(200, 100)
            }.align(top_left)
        }"#,
    )
    .unwrap();
    let view = [1920.0, 1080.0];
    ui.draw(view);
    let card = ui.draw.targets[target(&ui, "card", None)].rect;
    let mid = |r: [f32; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    ui.pointer_move(mid(card));
    ui.draw(view);
    let hov = ScreenEvent::Hover {
        id: "card".into(),
        row: None,
    };
    assert_eq!(ui.take_events(), [hov]);
    ui.draw(view);
    assert!(ui.take_events().is_empty(), "один раз");
    ui.pointer_down();
    for _ in 0..6 {
        ui.advance(0.1);
    }
    ui.draw(view);
    assert_eq!(
        ui.take_events(),
        [ScreenEvent::Hold {
            id: "card".into(),
            row: None,
        }]
    );
    ui.pointer_up();
    ui.take_events();
    // На безымянную — только «ушла» с карты.
    let other = ui
        .draw
        .targets
        .iter()
        .find(|t| t.id.is_none())
        .unwrap()
        .rect;
    ui.pointer_move(mid(other));
    ui.draw(view);
    assert_eq!(
        ui.take_events(),
        [ScreenEvent::Leave {
            id: "card".into(),
            row: None,
        }]
    );
}

/// Озвучка (ТК.10): наведённый блок читается своими словами или `.alt`, блок
/// `.announce()` — каждый раз, когда его слова меняются; выключенная озвучка молчит.
#[test]
fn speech_reads_what_is_pointed_at_and_what_is_announced() {
    let mut ui = UiScreen::parse(
        r#"screen M {
            Column {
                Button("Играть") { log("x") }.id(play).size(200, 100)
                Button(icon: "settings") { log("y") }.id(gear).alt("Настройки").size(200, 100)
                Text("\(story.say.shown)").alt("\(story.say.name) \(story.say.text)").announce()
            }.align(top_left)
        }"#,
    )
    .unwrap();
    let view = [1920.0, 1080.0];
    ui.set_text("story.say.name", "Лесник");
    ui.set_text("story.say.text", "{b}Привет{/b}, путник.");
    ui.set_text("story.say.shown", "При");
    ui.draw(view);
    let mid = |r: [f32; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    let play = ui.draw.targets[target(&ui, "play", None)].rect;
    ui.pointer_move(mid(play));
    ui.draw(view);
    assert!(ui.take_speech().is_empty(), "выключена — молчит");
    ui.set_speech(true);
    ui.draw(view);
    assert_eq!(ui.take_speech(), ["Играть", "Лесник Привет, путник."]);
    ui.set_text("story.say.shown", "Привет");
    ui.draw(view);
    assert!(ui.take_speech().is_empty(), "печать реплику не повторяет");
    let gear = ui.draw.targets[target(&ui, "gear", None)].rect;
    ui.pointer_move(mid(gear));
    ui.draw(view);
    assert_eq!(ui.take_speech(), ["Настройки"]);
    ui.set_text("story.say.text", "Иди домой.");
    ui.draw(view);
    assert_eq!(ui.take_speech(), ["Лесник Иди домой."]);
}
