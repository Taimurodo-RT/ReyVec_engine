//! Вт.15: ввод и устойчивость после стресс-теста — живой поиск, ошибка в одном списке,
//! неизвестный шрифт.

use super::*;

#[test]
fn text_field_sends_change_on_every_letter_and_submit_on_enter() {
    let mut ui = UiScreen::parse(
        r#"screen S { TextField($screen.q).id(search).width(300).anchor(top_left) }"#,
    )
    .unwrap();
    ui.draw([1920.0, 1080.0]);
    ui.take_events();
    ui.key(UiKey::Next);
    assert!(ui.typing());
    ui.type_text("ме");
    ui.type_text("ч");
    let changes: Vec<syntax::Value> = ui
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ScreenEvent::Change { id, value, .. } if id == "search" => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(
        changes,
        [
            syntax::Value::Text("ме".into()),
            syntax::Value::Text("меч".into())
        ]
    );
    ui.key(UiKey::Activate);
    assert!(
        ui.take_events()
            .iter()
            .any(|e| matches!(e, ScreenEvent::Submit { text, .. } if text == "меч"))
    );
}

fn glyphs(ui: &mut UiScreen) -> usize {
    ui.draw([1920.0, 1080.0])
        .quads
        .iter()
        .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
        .count()
}

#[test]
fn unknown_font_spoils_only_its_own_text() {
    let mut good =
        UiScreen::parse(r#"screen S { Column { Text("Раз") Text("Два") }.anchor(top_left) }"#)
            .unwrap();
    let all = glyphs(&mut good);
    assert!(all > 0);
    let mut ui = UiScreen::parse(
        r#"screen S { Column { Text("Раз") Text("Два").font("JetBrainsMono") }.anchor(top_left) }"#,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let n = glyphs(&mut ui);
    // Обе надписи видны (вторая — обычным шрифтом), о шрифте сказано.
    assert_eq!(n, all, "надписи пропали: {n} из {all}");
    let p = ui.problem().map(|e| e.to_string()).unwrap_or_default();
    assert!(p.contains("JetBrainsMono"), "{p}");
}

#[test]
fn a_broken_row_spoils_only_its_list() {
    // Ошибка, видная только в заполненном списке, не убирает другие списки экрана.
    let mut ui = UiScreen::parse(
        r#"screen S {
            Column {
                for a in screen.good { Text("\(a.name)") }
                for b in screen.bad { Icon("\(b.icon)") }
                Text("Под списками")
            }.anchor(top_left)
        }"#,
    )
    .unwrap();
    ui.set_number("screen.good.count", 2.0);
    ui.set_text("screen.good.0.name", "Раз");
    ui.set_text("screen.good.1.name", "Два");
    ui.set_number("screen.bad.count", 1.0);
    ui.set_text("screen.bad.0.icon", "sword");
    ui.draw([1920.0, 1080.0]);
    let t: Vec<String> = ui.labels().into_iter().map(|l| l.text).collect();
    assert_eq!(t, ["Раз", "Два", "Под списками"]);
    let p = ui.problem().map(|e| e.to_string()).unwrap_or_default();
    assert!(p.contains("Icon"), "{p}");
}

#[test]
fn actions_after_modifiers_get_a_clear_hint() {
    let e = UiScreen::parse(r#"screen S { Button("Да").id(yes) { open(S) } }"#)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(
        e.contains("действия кнопки") && e.contains("{ open(S) }.id"),
        "{e}"
    );
}

#[test]
fn look_inside_when_follows_the_data() {
    let mut ui = UiScreen::parse(
        r#"screen S { Column { for p in screen.plans { Button("\(p.name)").look(outlined).when(p.best) { .look(filled) } } } }"#,
    )
    .unwrap();
    ui.set_count("screen.plans", 2);
    ui.set_text("screen.plans.0.name", "a");
    ui.set_text("screen.plans.1.name", "b");
    ui.set_flag("screen.plans.1.best", true);
    ui.draw([1920.0, 1080.0]);
    assert!(ui.problem().is_none(), "{:?}", ui.problem());
    let classes = |ui: &UiScreen, i: usize| ui.element(&[0, i]).unwrap().classes.clone();
    assert_eq!(classes(&ui, 0), ["outlined"]);
    assert_eq!(classes(&ui, 1), ["filled"]);
    ui.set_flag("screen.plans.1.best", false);
    ui.set_flag("screen.plans.0.best", true);
    ui.draw([1920.0, 1080.0]);
    assert_eq!(classes(&ui, 0), ["filled"]);
    assert_eq!(classes(&ui, 1), ["outlined"]);
    let e = UiScreen::parse(r#"screen S { Button("a").when(hover) { .look(filled) } }"#)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(e.contains("только по данным"), "{e}");
}

#[test]
fn bar_fill_takes_a_gradient() {
    let ui = UiScreen::parse(
        "screen S { Bar().size(200, 20).value(0.5).fill(gradient(#FF0000, #0000FF, 90)) }",
    )
    .unwrap();
    let look = &ui.element(&[0]).unwrap().look;
    assert!(look.fill.is_some());
    assert!(look.fill_gradient.is_some_and(|(_, a)| a == 90.0));
}
