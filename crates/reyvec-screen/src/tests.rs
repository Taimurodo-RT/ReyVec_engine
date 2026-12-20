//! ЛЭ.2: хозяин экрана со скриптом.

use super::*;

const RUI: &str = r##"
    head { script("scenes/scripts/ekrany/shop.luau") }
    screen Shop {
        Column {
            Text("Монеты: \(game.hero.coins)")
            for item in screen.items {
                Button("Купить").id(buy).size(200, 40)
            }
            Button("Дальше").id(next).size(200, 40)
        }.align(top_left)
    }
    screen Done {
        Column {
            Text("\(screen.note)")
            Button("Назад").id(back_btn).size(200, 40)
        }.align(top_left)
    }
"##;

const SCRIPT: &str = r#"
ui.on_open("Shop", function()
    screen.items = { {name = "Меч", price = 3}, {name = "Щит", price = 2} }
    screen.log = "открыт"
end)
ui.on_click("buy", function(row)
    local item = screen.items[row]
    if ui.get("game.hero.coins") >= item.price then
        game.heal(item.price)
    end
end)
ui.on_click("next", function() ui.open("Done") end)
ui.on_close("Shop", function() game.heal(screen.log == "открыт" and 1 or 0) end)
ui.on_open("Done", function()
    screen.note = screen.log == nil and "чисто" or "осталось"
end)
ui.on_click("back_btn", function() ui.back() ui.close() end)
"#;

fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "reyvec-screen-host-{}-{}",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("t")
            .replace("::", "-")
    ));
    let scripts = dir.join("scenes/scripts/ekrany");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("shop.luau"), SCRIPT).unwrap();
    dir
}

fn host() -> ScreenHost {
    let mut ui = UiScreen::parse(RUI).unwrap();
    ui.set_number("game.hero.coins", 5.0);
    ui.set_text("screen.note", "");
    let mut h = ScreenHost::new(ui, &project());
    assert!(h.has_logic());
    h.ui_mut().announce_opened();
    h
}

fn tap(h: &mut ScreenHost, id: &str, row: Option<usize>) {
    let ui = h.ui_mut();
    ui.draw([1920.0, 1080.0]);
    let t = ui
        .draw([1920.0, 1080.0])
        .targets
        .iter()
        .find(|t| t.id.as_deref() == Some(id) && t.row == row)
        .unwrap_or_else(|| panic!("нет {id} {row:?}"))
        .rect;
    ui.pointer_move([(t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0]);
    ui.pointer_down();
    ui.pointer_up();
}

#[test]
fn open_fills_the_list_and_a_row_click_sends_a_command() {
    let mut h = host();
    assert!(h.step(0.016).is_empty(), "{:?}", h.errors());
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    assert!(matches!(
        h.ui().data().get("screen.items.count"),
        Some(syntax::Value::Number(n)) if *n == 2.0
    ));
    tap(&mut h, "buy", Some(1));
    let cmds = h.step(0.016);
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    assert_eq!(cmds, [("game.heal".to_string(), vec![Value::Int(2)])]);
}

#[test]
fn switching_screens_closes_first_then_clears_then_opens() {
    let mut h = host();
    h.step(0.016);
    tap(&mut h, "next", None);
    let cmds = h.step(0.016);
    assert_eq!(h.ui().current(), "Done");
    // on_close видел screen.log своего экрана.
    assert_eq!(cmds.len(), 1, "{cmds:?} {:?}", h.errors());
    assert_eq!(cmds[0].1, [Value::Int(1)]);
    // on_open нового — уже без данных прежнего.
    assert_eq!(
        h.ui().data().get("screen.note"),
        Some(&syntax::Value::Text("чисто".into()))
    );
    assert!(h.ui().data().get("screen.items.count").is_none());
    // ui.back() листает сам, ui.close() уходит игре.
    tap(&mut h, "back_btn", None);
    let cmds = h.step(0.016);
    assert_eq!(h.ui().current(), "Shop");
    assert_eq!(cmds.last().unwrap().0, "ui.close");
}

#[test]
fn a_screen_without_script_has_no_lua() {
    let mut h = ScreenHost::new(
        UiScreen::parse("screen A { Button(\"а\").id(a) }").unwrap(),
        Path::new("."),
    );
    assert!(!h.has_logic());
    h.ui_mut().announce_opened();
    assert!(h.step(0.016).is_empty());
    assert!(h.ui_mut().take_events().is_empty(), "очередь не копится");
}

#[test]
fn a_missing_script_file_is_an_error_not_a_crash() {
    let ui = UiScreen::parse("head { script(\"scenes/scripts/net.luau\") } screen A { }").unwrap();
    let h = ScreenHost::new(ui, Path::new("/nowhere"));
    assert!(h.errors()[0].contains("не прочитать"), "{:?}", h.errors());
}

#[test]
fn a_rebuilt_screen_keeps_screen_values() {
    let mut h = host();
    h.step(0.016);
    let mut fresh = UiScreen::parse(RUI).unwrap();
    fresh.set_number("game.hero.coins", 5.0);
    h.replace_ui(fresh);
    assert!(matches!(
        h.ui().data().get("screen.items.count"),
        Some(syntax::Value::Number(n)) if *n == 2.0
    ));
    assert!(h.has_logic());
}

/// ЛЭ.7: в правильном скрипте ошибок имён нет; опечатка в `ui.on_click` видна строкой с
/// путём скрипта и подсказкой.
#[test]
fn handler_names_are_checked() {
    let h = host();
    assert!(h.name_problems().is_empty(), "{:?}", h.name_problems());
    let dir = project();
    std::fs::write(
        dir.join("scenes/scripts/ekrany/shop.luau"),
        "ui.on_click(\"bye\", function() end)\nui.on_open(\"Shopp\", function() end)\n",
    )
    .unwrap();
    let h = ScreenHost::new(UiScreen::parse(RUI).unwrap(), &dir);
    let p = h.name_problems();
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(
        p.iter()
            .all(|m| m.starts_with("scenes/scripts/ekrany/shop.luau: ")),
        "{p:?}"
    );
    assert!(p.iter().any(|m| m.contains("Может, buy?")), "{p:?}");
    assert!(p.iter().any(|m| m.contains("Может, Shop?")), "{p:?}");
}

/// Вт.1: клавиша доходит до `ui.on_key`: свой обработчик забирает её у навигации
/// экрана, `"*"` слышит остальные с именем клавиши.
#[test]
fn keys_reach_the_script() {
    let dir = project();
    std::fs::write(
        dir.join("scenes/scripts/ekrany/shop.luau"),
        "ui.on_key(\"enter\", function(key) game.heal(1) end)\n\
         ui.on_key(\"*\", function(key) screen.note = key end)\n",
    )
    .unwrap();
    let mut ui = UiScreen::parse(RUI).unwrap();
    ui.set_text("screen.note", "");
    let mut h = ScreenHost::new(ui, &dir);
    h.step(0.016);
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    assert!(
        h.ui_mut().press_key("enter"),
        "свой обработчик забирает Enter"
    );
    assert!(!h.ui_mut().press_key("w"), "«*» клавишу не забирает");
    assert!(!h.ui_mut().press_key("нет-такой"));
    let cmds = h.step(0.016);
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    assert_eq!(cmds, [("game.heal".to_string(), vec![Value::Int(1)])]);
    assert_eq!(
        h.ui().data().get("screen.note"),
        Some(&syntax::Value::Text("w".into()))
    );
    assert!(h.name_problems().is_empty(), "{:?}", h.name_problems());
}

/// Вт.8: калькулятор витрины, скрипт которого собран только узлами (`.rlogic`),
/// работает в настоящем экране: кнопки из `screen.keys` (простые строки списка),
/// табло `screen.shown`; 1 2 + 3 = → 15.
#[test]
fn the_calculator_made_of_nodes_runs_in_a_real_screen() {
    let dir = project();
    std::fs::write(
        dir.join("scenes/scripts/ekrany/calculator.rlogic"),
        include_str!("../../reyvec-script/tests/data/calculator.rlogic"),
    )
    .unwrap();
    let rui = r#"
        head { script("scenes/scripts/ekrany/calculator.rlogic") }
        screen Main {
            Column(spacing: 12, align: stretch) {
                Text("\(screen.shown)").text_size(48).text_align(right)
                Grid(columns: 4, spacing: 8) {
                    for k in screen.keys {
                        Button("\(k)").id(key).size(64, 64)
                    }
                }
                Button("В меню") { back() }
            }.align(top_left)
        }
    "#;
    let mut ui = UiScreen::parse(rui).unwrap();
    ui.set_text("screen.shown", "");
    let mut h = ScreenHost::new(ui, &dir);
    assert!(h.has_logic(), "{:?}", h.errors());
    h.ui_mut().announce_opened();
    h.step(0.016);
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    let keys = [
        "7", "8", "9", "÷", "4", "5", "6", "×", "1", "2", "3", "−", "C", "0", "=", "+",
    ];
    for k in ["1", "2", "+", "3", "="] {
        let row = keys.iter().position(|x| *x == k).unwrap();
        tap(&mut h, "key", Some(row));
        h.step(0.016);
        assert!(h.errors().is_empty(), "{k}: {:?}", h.errors());
    }
    assert_eq!(
        h.ui().data().get("screen.shown"),
        Some(&syntax::Value::Text("15".into()))
    );
    assert!(h.name_problems().is_empty(), "{:?}", h.name_problems());
}

/// Вт.11: калькулятор на узлах, которые видят экран, в настоящем экране: кнопки из
/// «Списка кнопок» показывают текст `\(k.text)`, нажатие даёт значение кнопки.
#[test]
fn the_calculator_on_screen_nodes_runs_in_a_real_screen() {
    let dir = project();
    std::fs::write(
        dir.join("scenes/scripts/ekrany/calculator-screen.rlogic"),
        include_str!("../../reyvec-script/tests/data/calculator-screen.rlogic"),
    )
    .unwrap();
    let rui = r#"
        head { script("scenes/scripts/ekrany/calculator-screen.rlogic") }
        screen Main {
            Column(spacing: 12, align: stretch) {
                Text("\(screen.shown)").text_size(48).text_align(right)
                Grid(columns: 4, spacing: 8) {
                    for k in screen.keys {
                        Button("\(k.text)").id(key).size(64, 64)
                    }
                }
            }.align(top_left)
        }
    "#;
    let mut ui = UiScreen::parse(rui).unwrap();
    ui.set_text("screen.shown", "");
    let mut h = ScreenHost::new(ui, &dir);
    assert!(h.has_logic(), "{:?}", h.errors());
    h.ui_mut().announce_opened();
    h.step(0.016);
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    let keys = [
        "7", "8", "9", "÷", "4", "5", "6", "×", "1", "2", "3", "−", "C", "0", "=", "+",
    ];
    for k in ["1", "2", "+", "3", "="] {
        let row = keys.iter().position(|x| *x == k).unwrap();
        tap(&mut h, "key", Some(row));
        h.step(0.016);
        assert!(h.errors().is_empty(), "{k}: {:?}", h.errors());
    }
    let shown = h.ui().data().get("screen.shown").cloned();
    assert!(
        matches!(&shown, Some(syntax::Value::Number(n)) if *n == 15.0)
            || matches!(&shown, Some(syntax::Value::Text(t)) if t == "15"),
        "{shown:?}"
    );
    assert!(h.name_problems().is_empty(), "{:?}", h.name_problems());
}
