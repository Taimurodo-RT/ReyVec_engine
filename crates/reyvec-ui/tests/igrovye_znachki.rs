//! Игровые значки game-icons.net (`gi:`) в демо «Лес и мастерская»: экран «Игровые
//! значки» витрины рисует все свои значки с полки движка, а «Авторы» называют набор
//! (лицензия CC BY 3.0 требует назвать авторов).

use std::path::Path;

use reyvec_ui::UiScreen;

#[test]
fn demo_game_icons_screen_draws_every_icon() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/ui");
    let src = std::fs::read_to_string(dir.join("menu.rui")).unwrap();
    let mut s = UiScreen::load(&dir, "menu.rui").expect("games/demo/ui/menu.rui читается");
    assert!(s.show("GameIcons"), "в меню есть экран GameIcons");
    // Первые кадры: выезд окна и дочитывание значков с полки.
    for _ in 0..3 {
        s.advance(0.5);
        s.draw([1920.0, 1080.0]);
    }
    let d = s.draw([1920.0, 1080.0]);
    // Сколько `Icon("gi:…")` написано в экране — столько картинок значков нарисовано.
    let screen = &src[src.find("screen GameIcons").unwrap()..];
    let screen = &screen[..screen.find("}.tier(menu)").unwrap()];
    let written = screen.matches("Icon(\"gi:").count();
    assert_eq!(written, 32);
    let images = d
        .quads
        .iter()
        .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Image { .. }))
        .count();
    assert!(images >= written, "картинок {images}, значков {written}");
    // Титры в меню и в конце игры называют набор.
    assert!(src.contains("game-icons.net (CC BY 3.0)"));
    let hud = std::fs::read_to_string(dir.join("hud.rui")).unwrap();
    assert!(hud.contains("game-icons.net (CC BY 3.0)"));
}
