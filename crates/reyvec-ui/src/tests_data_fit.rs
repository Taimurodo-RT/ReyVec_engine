//! Вт.14: данные из скрипта доходят до значка, подсказки, свечения и переключателя
//! в строке списка (дыры стресс-теста Вт.12).

use super::*;

#[test]
fn icon_name_comes_from_data_and_follows_it() {
    let mut ui = UiScreen::parse(
        r#"screen S { Row { for t in screen.tabs { Icon(t.icon).size(24) } }.anchor(top_left) }"#,
    )
    .unwrap();
    ui.set_number("screen.tabs.count", 2.0);
    ui.set_text("screen.tabs.0.icon", "sword");
    ui.set_text("screen.tabs.1.icon", "ph:github-logo");
    let n = |ui: &mut UiScreen| {
        ui.draw([1920.0, 1080.0])
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Image { .. }))
            .count()
    };
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    assert_eq!(n(&mut ui), 2);
    // Неверное имя — значка нет, экран цел.
    ui.set_text("screen.tabs.1.icon", "Нет Такого");
    assert_eq!(n(&mut ui), 1);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
}

#[test]
fn tip_and_glow_take_data() {
    let mut ui = UiScreen::parse(
        r#"screen S {
            Rect().size(100, 100).glow(screen.glow, 20).tip("\(screen.tip)").anchor(top_left)
        }"#,
    )
    .unwrap();
    ui.set_text("screen.glow", "#FF0000");
    ui.set_text("screen.tip", "июль: 210 тыс.");
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    let el = &ui.screens[0].root.children[0];
    let g = el.look.glow.expect("свечение").0;
    assert!(g.r > 0.99 && g.g < 0.01, "{g:?}");
    assert_eq!(
        model::tip_text(el, ui.data()).as_deref(),
        Some("июль: 210 тыс.")
    );
}

#[test]
fn toggle_bound_to_a_list_row_shows_its_value() {
    let mut ui = UiScreen::parse(
        r#"screen S { Column { for n in screen.notes { Toggle($n.on).id(t) } }.anchor(top_left) }"#,
    )
    .unwrap();
    ui.set_number("screen.notes.count", 2.0);
    ui.set_flag("screen.notes.0.on", true);
    ui.set_flag("screen.notes.1.on", false);
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    let on: Vec<f32> = ui.screens[0].root.children[0]
        .children
        .iter()
        .map(|t| t.look.value)
        .collect();
    assert_eq!(on, [1.0, 0.0]);
}

#[test]
fn hidden_block_does_not_need_its_data() {
    let mut ui = UiScreen::parse(
        r#"screen S { Column { Text("Заказ #\(screen.d_num)") }.visible(screen.open) }"#,
    )
    .unwrap();
    ui.set_flag("screen.open", false);
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
}

#[test]
fn text_takes_a_bare_data_path() {
    let mut ui = UiScreen::parse(
        r#"screen S { Column { for p in screen.plans { Text(p.name) } }.anchor(top_left) }"#,
    )
    .unwrap();
    ui.set_number("screen.plans.count", 1.0);
    ui.set_text("screen.plans.0.name", "Студия");
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    let t: Vec<String> = ui.labels().into_iter().map(|l| l.text).collect();
    assert_eq!(t, ["Студия"]);
}
