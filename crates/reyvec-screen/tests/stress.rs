//! Стресс-тест экранов (Витрина): три больших экрана из `tests/stress/ui` — сайт,
//! приложение с таблицей и доской, игровой экран с кругами и веером карт. Каждый
//! собирается со своим скриптом, раскладывается под 1920×1080 и отвечает на щелчки
//! так, как задумано. Если правка языка или раскладки ломает один из них, падает здесь.

use std::path::{Path, PathBuf};

use reyvec_screen::ScreenHost;
use reyvec_ui::{UiScreen, syntax};

const VIEW: [f32; 2] = [1920.0, 1080.0];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stress")
}

/// Экран файла `name` со скриптом, открытый и проживший несколько кадров.
fn open(name: &str) -> ScreenHost {
    let root = root();
    let ui = UiScreen::load_before(&root.join("ui"), name, None, Default::default())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut h = ScreenHost::new(ui, &root);
    assert!(h.has_logic(), "{name}: {:?}", h.errors());
    h.ui_mut().announce_opened();
    frames(&mut h);
    assert!(
        h.name_problems().is_empty(),
        "{name}: {:?}",
        h.name_problems()
    );
    h
}

/// Несколько кадров: скрипт, раскладка, переходы до конца.
fn frames(h: &mut ScreenHost) {
    for _ in 0..3 {
        h.step(0.016);
        h.ui_mut().draw(VIEW);
    }
    for _ in 0..20 {
        h.ui_mut().advance(0.05);
        h.ui_mut().draw(VIEW);
    }
    assert!(h.errors().is_empty(), "{:?}", h.errors());
    assert!(h.ui().problem().is_none(), "{:?}", h.ui().problem());
}

fn targets(h: &mut ScreenHost, id: &str) -> Vec<[f32; 4]> {
    h.ui_mut()
        .draw(VIEW)
        .targets
        .iter()
        .filter(|t| t.id.as_deref() == Some(id))
        .map(|t| t.rect)
        .collect()
}

fn tap(h: &mut ScreenHost, id: &str, row: usize) {
    let t = targets(h, id)
        .get(row)
        .copied()
        .unwrap_or_else(|| panic!("нет {id} {row}"));
    let ui = h.ui_mut();
    ui.pointer_move([(t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0]);
    ui.pointer_down();
    ui.pointer_up();
    frames(h);
}

fn text(h: &ScreenHost, path: &str) -> String {
    match h.ui().data().get(path) {
        Some(syntax::Value::Text(t)) => t.clone(),
        Some(syntax::Value::Number(n)) => n.to_string(),
        Some(syntax::Value::Name(n)) => n.clone(),
        other => panic!("{path}: {other:?}"),
    }
}

/// Все нажимаемые блоки внутри окна по ширине: ничего не вылезло вбок.
fn inside_width(h: &mut ScreenHost, name: &str) {
    let draw = h.ui_mut().draw(VIEW);
    for t in &draw.targets {
        assert!(
            t.rect[0] >= -1.0 && t.rect[2] <= VIEW[0] + 1.0,
            "{name}: {:?} {:?} вылез за край: {:?}",
            t.id,
            t.row,
            t.rect
        );
    }
}

#[test]
fn the_site_opens_its_lists_faq_and_login() {
    let mut h = open("sait.rui");
    // Списки из скрипта развернулись: 6 возможностей, 3 тарифа (по кнопке), 4 вопроса.
    assert_eq!(targets(&mut h, "feature").len(), 6);
    assert_eq!(targets(&mut h, "faq").len(), 4);
    assert_eq!(targets(&mut h, "choose_plan").len(), 3);
    // Вт.14: подвал — список колонок, в каждой свой список ссылок (4 + 3 + 4).
    assert_eq!(targets(&mut h, "footer_link").len(), 11);
    inside_width(&mut h, "сайт");
    // Вопрос внизу страницы: долистать колесом и раскрыть.
    h.ui_mut().pointer_move([960.0, 600.0]);
    h.ui_mut().wheel(60.0);
    frames(&mut h);
    tap(&mut h, "faq", 1);
    assert_eq!(text(&h, "screen.faq.1.open"), "true");
    // Вт.14: поле строки меняется на месте — другой вопрос открывается, первый
    // закрывается, вопросов столько же.
    tap(&mut h, "faq", 2);
    assert_eq!(text(&h, "screen.faq.1.open"), "false");
    assert_eq!(text(&h, "screen.faq.2.open"), "true");
    assert_eq!(targets(&mut h, "faq").len(), 4);
    // Подписка проверяет адрес (пустой — ошибка).
    h.ui_mut().wheel(20.0);
    frames(&mut h);
    tap(&mut h, "subscribe", 0);
    assert_eq!(text(&h, "screen.email_bad"), "true");
    // Окно входа поверх страницы и закрывается крестиком.
    tap(&mut h, "sign_in", 0);
    assert_eq!(text(&h, "screen.login"), "true");
    tap(&mut h, "close_login_x", 0);
    assert_eq!(text(&h, "screen.login"), "false");
    // Статья блога: отдельный экран с оглавлением.
    tap(&mut h, "nav_blog", 0);
    assert_eq!(targets(&mut h, "toc").len(), 4);
}

#[test]
fn the_app_sorts_selects_deletes_and_moves_cards() {
    let mut h = open("prilozhenie.rui");
    assert_eq!(text(&h, "screen.shown_count"), "60");
    inside_width(&mut h, "приложение");
    // Вт.13: таблица в резиновой колонке прокручивается, а строка состояния — в окне.
    h.ui_mut().draw(VIEW);
    let status = h
        .ui()
        .labels()
        .into_iter()
        .find(|l| l.text.contains("v 0.9"))
        .expect("строка состояния");
    assert!(
        status.rect[3] <= VIEW[1] + 1.0,
        "строка состояния за краем: {status:?}"
    );
    let rows = targets(&mut h, "row");
    assert!(
        rows.iter().all(|r| r[3] <= status.rect[1] + 1.0),
        "строки таблицы налезли на строку состояния"
    );
    // Вт.15: живой поиск — список сужается по мере набора, без Enter.
    tap(&mut h, "search", 0);
    assert!(h.ui().typing(), "в поле поиска не пишется");
    h.ui_mut().type_text("Вера");
    frames(&mut h);
    let found: usize = text(&h, "screen.shown_count").parse().unwrap();
    assert!(found > 0 && found < 60, "найдено {found}");
    h.ui_mut().key(reyvec_ui::UiKey::Back);
    for _ in 0..4 {
        tap(&mut h, "search", 0);
        h.ui_mut().key(reyvec_ui::UiKey::Backspace);
    }
    frames(&mut h);
    // Сортировка по сумме: первая строка — самая дешёвая.
    tap(&mut h, "sort_sum", 0);
    let first: f32 = text(&h, "screen.orders.0.sum").parse().unwrap();
    let second: f32 = text(&h, "screen.orders.1.sum").parse().unwrap();
    assert!(first <= second, "{first} {second}");
    // Щелчок по строке открывает карточку заказа.
    let num = text(&h, "screen.orders.0.num");
    tap(&mut h, "row", 0);
    assert_eq!(text(&h, "screen.d_num"), num);
    // Удаление через окно подтверждения.
    tap(&mut h, "ask_delete", 0);
    assert_eq!(text(&h, "screen.confirm"), "true");
    tap(&mut h, "do_delete", 0);
    assert_eq!(text(&h, "screen.shown_count"), "59");
    // Вт.14: переключатели в строках списка показывают значения из списка.
    tap(&mut h, "tab_settings", 0);
    let on: Vec<String> = (0..3)
        .map(|i| text(&h, &format!("screen.notify.{i}.on")))
        .collect();
    assert_eq!(on, ["true", "true", "false"]);
    let shown: Vec<bool> = {
        let draw = h.ui_mut().draw(VIEW).clone();
        draw.targets
            .iter()
            .filter(|t| t.id.as_deref() == Some("notify"))
            .map(|t| h.ui().element(&t.path).is_some_and(|e| e.look.value > 0.5))
            .collect()
    };
    assert_eq!(shown, [true, true, false]);
    // Доска: карточку из первой колонки бросили на пустое место последней.
    tap(&mut h, "tab_board", 0);
    let card = h
        .ui_mut()
        .draw(VIEW)
        .targets
        .iter()
        .find(|t| t.drag.is_some())
        .map(|t| t.rect)
        .expect("карточки тянутся");
    let col = *targets(&mut h, "column").last().unwrap();
    let done_before = text(&h, "screen.columns.3.n");
    let ui = h.ui_mut();
    ui.pointer_move([(card[0] + card[2]) / 2.0, (card[1] + card[3]) / 2.0]);
    ui.pointer_down();
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let to = [(col[0] + col[2]) / 2.0, col[3] - 30.0];
        let from = [(card[0] + card[2]) / 2.0, (card[1] + card[3]) / 2.0];
        ui.pointer_move([
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        ]);
        ui.draw(VIEW);
    }
    ui.pointer_up();
    frames(&mut h);
    let done_after = text(&h, "screen.columns.3.n");
    assert_ne!(done_before, done_after, "карточка не переехала");
    // Вт.15: бросок прямо на карточку другой колонки тоже засчитывается колонкой.
    let draw = h.ui_mut().draw(VIEW).clone();
    let cards: Vec<[f32; 4]> = draw
        .targets
        .iter()
        .filter(|t| t.drag.is_some())
        .map(|t| t.rect)
        .collect();
    let col2 = targets(&mut h, "column")[2];
    let from = cards[0];
    let onto = *cards
        .iter()
        .find(|r| r[0] >= col2[0] && r[2] <= col2[2])
        .expect("карточка в третьей колонке");
    let before = text(&h, "screen.columns.2.n");
    let ui = h.ui_mut();
    let a = [(from[0] + from[2]) / 2.0, (from[1] + from[3]) / 2.0];
    let b = [(onto[0] + onto[2]) / 2.0, (onto[1] + onto[3]) / 2.0];
    ui.pointer_move(a);
    ui.pointer_down();
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        ui.pointer_move([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        ui.draw(VIEW);
    }
    ui.pointer_up();
    frames(&mut h);
    assert_ne!(
        before,
        text(&h, "screen.columns.2.n"),
        "бросок на карточку не дошёл"
    );
}

#[test]
fn the_game_screen_puts_slots_on_a_circle_and_brews() {
    let mut h = open("igra.rui");
    // Восемь ингредиентов стоят по кругу вокруг котла, а не в одной точке.
    let slots = targets(&mut h, "slot");
    assert_eq!(slots.len(), 8);
    let brew = targets(&mut h, "brew")[0];
    let c = [(brew[0] + brew[2]) / 2.0, (brew[1] + brew[3]) / 2.0];
    for s in &slots {
        let d =
            (((s[0] + s[2]) / 2.0 - c[0]).powi(2) + ((s[1] + s[3]) / 2.0 - c[1]).powi(2)).sqrt();
        assert!((d - 300.0).abs() < 3.0, "ингредиент не на круге: {d}");
    }
    // Веер карт виден на экране (снизу, не за краем).
    let cards = targets(&mut h, "card");
    assert_eq!(cards.len(), 7);
    for k in &cards {
        assert!(k[1] < VIEW[1] - 100.0, "карта за краем: {k:?}");
    }
    // Средняя карта (`.z`) поверх соседей: её цель — последняя, мышь ловит её первой.
    let all = h.ui_mut().draw(VIEW).targets.clone();
    let last = all
        .iter()
        .rev()
        .find(|t| t.id.as_deref() == Some("card"))
        .unwrap();
    assert_eq!(last.row, Some(3), "{:?}", last.row);
    // Вт.13: свечение 1400×1400 больше окна не сдвигает веер вниз — средняя карта
    // (без сдвига дугой) целиком в окне.
    assert!(
        last.rect[3] <= VIEW[1] + 1.0,
        "карта ниже окна: {:?}",
        last.rect
    );
    // Мята и роса дают рецепт, комбо растёт, котёл варит.
    tap(&mut h, "slot", 0);
    tap(&mut h, "slot", 4);
    assert_eq!(text(&h, "screen.potion"), "Зелье бодрости");
    assert_eq!(text(&h, "screen.combo"), "3");
    tap(&mut h, "brew", 0);
    assert_eq!(text(&h, "screen.combo"), "1");
    // Руна включается щелчком.
    tap(&mut h, "rune", 2);
    assert_eq!(text(&h, "screen.hexes.2.on"), "true");
}
