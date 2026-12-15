//! Замер экранов (стабилизация UI, шаг 1): HUD демо «Лес и мастерская» под данными,
//! которые меняются каждый кадр, и в тишине. Тест печатает строку как на панели F1 —
//! по ней видно, во что обходится кадр и сколько раз шли стили и раскладка.
//!
//! Цифры времени в контейнере и на CI — не замер (сборка debug, чужая машина): их
//! смотрят на ПК Романа (строка «Экраны» на F1). Тест держит другое — СЧЁТЧИКИ: в
//! тишине экран не пересчитывается вовсе, а смена одного числа пересчитывает стили
//! только у блока, который это число читает (шаг 3), и пока ещё раскладку всего экрана.

use std::path::Path;

use reyvec_ui::{UiCost, UiScreen};

const FRAMES: u32 = 120;
const VIEW: [f32; 2] = [1920.0, 1080.0];

fn demo_hud() -> UiScreen {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/ui");
    let mut s = UiScreen::load(&dir, "hud.rui").expect("games/demo/ui/hud.rui читается");
    s.set_number("game.hero.hp", 3.0);
    s.set_number("game.hero.hp_max", 5.0);
    s.set_number("game.hero.coins", 0.0);
    s.set_number("game.hero.keys", 0.0);
    s.set_number("game.level.coins", 0.0);
    s.set_number("game.level.coins_total", 24.0);
    s.set_number("game.targets.count", 0.0);
    // Первые кадры: сборка, стили, раскладка, картинки — не в счёт. Цифры монет 0–9
    // рисуются в атлас букв в первый раз дорого (миллисекунды на букву) — тоже здесь.
    for i in 0..12 {
        s.set_number("game.hero.coins", f64::from(i % 10));
        s.advance(1.0 / 60.0);
        s.draw(VIEW);
    }
    s.set_number("game.hero.coins", 0.0);
    s.advance(1.0 / 60.0);
    s.draw(VIEW);
    s.take_cost();
    s
}

fn run(s: &mut UiScreen, mut each: impl FnMut(&mut UiScreen, u32)) -> UiCost {
    for i in 0..FRAMES {
        each(s, i);
        s.advance(1.0 / 60.0);
        s.draw(VIEW);
    }
    let cost = s.take_cost();
    println!("{}", cost.line());
    cost
}

#[test]
fn a_quiet_screen_is_not_recomputed() {
    let mut s = demo_hud();
    let cost = run(&mut s, |_, _| {});
    assert_eq!(cost.frames, FRAMES);
    assert_eq!(cost.rebuilds, 0, "{}", cost.line());
    assert_eq!(cost.restyles, 0, "{}", cost.line());
    assert_eq!(cost.layouts, 0, "{}", cost.line());
}

#[test]
fn a_changing_number_restyles_only_its_block() {
    let mut s = demo_hud();
    let cost = run(&mut s, |s, i| {
        s.set_number("game.hero.coins", f64::from(i + 1))
    });
    assert_eq!(cost.frames, FRAMES);
    // Ст.3: стили пересчитываются только у текста с монетами — один блок за кадр, а не
    // весь экран. Раскладка пока ещё всего экрана (следующая часть шага 3).
    assert_eq!(cost.restyles, FRAMES, "{}", cost.line());
    assert_eq!(cost.restyled_blocks, FRAMES, "{}", cost.line());
    assert_eq!(cost.layouts, FRAMES, "{}", cost.line());
    assert_eq!(cost.rebuilds, 0, "{}", cost.line());
}
