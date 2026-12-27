//! Вт.13: резиновые колонки и сетка сжимаются под окно, а текст в них переносится
//! (дыры стресс-теста Вт.12: сайт, приложение, игра).

use super::*;

const LONG: &str =
    "Длинная строка текста, которая точно не влезет в узкую колонку и должна перенестись";

fn texts(ui: &UiScreen) -> Vec<UiLabel> {
    ui.labels().into_iter().filter(|l| !l.button).collect()
}

#[test]
fn grow_columns_in_a_row_shrink_and_wrap_their_text() {
    let src = format!(
        r#"screen S {{
            Row(spacing: 20, align: start) {{
                Column {{ Text("{LONG}") }}.grow(1)
                Column {{ Text("{LONG}") }}.grow(1)
            }}.width(100%)
        }}"#
    );
    let mut ui = UiScreen::parse(&src).unwrap();
    // В широком окне — одна строка.
    ui.draw([3800.0, 600.0]);
    let line = texts(&ui)[0].rect;
    let line = line[3] - line[1];
    ui.draw([800.0, 600.0]);
    let t = texts(&ui);
    assert_eq!(t.len(), 2, "{t:?}");
    for l in &t {
        assert!(l.rect[2] <= 801.0, "текст за краем окна: {l:?}");
        assert!(l.rect[3] - l.rect[1] > line * 1.5, "не перенесён: {l:?}");
    }
    // Колонки поровну, вторая кончается у края окна.
    let w = |l: &UiLabel| l.rect[2] - l.rect[0];
    assert!((w(&t[0]) - w(&t[1])).abs() < 1.0, "{t:?}");
    assert!(t[1].rect[2] > 790.0, "{t:?}");
    assert!(ui.overflowing().is_empty(), "{:?}", ui.overflowing());
    // Окно снова шире — строка снова в одну линию.
    ui.draw([3800.0, 600.0]);
    let t = texts(&ui);
    assert!(
        t.iter().all(|l| l.rect[3] - l.rect[1] < line * 1.5),
        "{t:?}"
    );
}

#[test]
fn grid_cells_shrink_to_the_grid_and_wrap() {
    let src = format!(
        r#"screen S {{
            Grid(columns: 3, spacing: 24) {{
                Column {{ Text("{LONG}") }}
                Column {{ Text("{LONG}") }}
                Column {{ Text("{LONG}") }}
            }}.width(900)
        }}"#
    );
    let mut ui = UiScreen::parse(&src).unwrap();
    ui.draw([1920.0, 1080.0]);
    let t = texts(&ui);
    assert_eq!(t.len(), 3, "{t:?}");
    let left = t[0].rect[0];
    let line = t
        .iter()
        .map(|l| l.rect[3] - l.rect[1])
        .fold(f32::MAX, f32::min);
    for l in &t {
        assert!(l.rect[2] - left <= 901.0, "клетка вылезла из сетки: {l:?}");
        assert!(l.rect[2] - l.rect[0] <= 300.0, "клетка шире трети: {l:?}");
    }
    // Все три одинаково перенесены (по несколько строк).
    assert!(
        t.iter().all(|l| (l.rect[3] - l.rect[1] - line).abs() < 1.0),
        "{t:?}"
    );
    assert!(ui.overflowing().is_empty(), "{:?}", ui.overflowing());
}

#[test]
fn card_in_a_fixed_column_takes_its_width_not_the_line_length() {
    // Карточка в колонке шириной 400 не растягивается по строке.
    let src = format!(
        r#"screen S {{
            Column {{ Column {{ Text("{LONG}") }}.padding(10) }}.width(400).anchor(top_left)
        }}"#
    );
    let mut ui = UiScreen::parse(&src).unwrap();
    ui.draw([1920.0, 1080.0]);
    let t = texts(&ui);
    assert!(t[0].rect[2] <= 391.0, "{t:?}");
    assert!(ui.overflowing().is_empty(), "{:?}", ui.overflowing());
}

#[test]
fn short_words_do_not_squeeze_below_their_length() {
    // Кнопки в тесной строке не сжимаются уже своего слова.
    let mut ui = UiScreen::parse(
        r#"screen S { Row { Text("Сохранить") Text("Отменить") }.width(60).anchor(top_left) }"#,
    )
    .unwrap();
    ui.draw([1920.0, 1080.0]);
    let t = texts(&ui);
    assert!(t[1].rect[0] >= t[0].rect[2] - 0.5, "слова наехали: {t:?}");
}

#[test]
fn growing_column_with_a_scroll_fits_the_window_height() {
    // Шапка, середина с прокруткой (.grow) и строка состояния: строка — в окне.
    let rows = (1..=60)
        .map(|i| format!("Text(\"Строка {i}\")"))
        .collect::<Vec<_>>()
        .join(" ");
    let src = format!(
        r#"screen S {{
            Column(align: stretch) {{
                Text("Шапка")
                Column(align: stretch) {{ Scroll {{ {rows} }}.grow(1) }}.grow(1)
                Text("Низ")
            }}.size(100%, 100%)
        }}"#
    );
    let mut ui = UiScreen::parse(&src).unwrap();
    ui.draw([800.0, 600.0]);
    let low = texts(&ui)
        .into_iter()
        .find(|l| l.text == "Низ")
        .expect("строка «Низ»");
    assert!(low.rect[3] <= 601.0, "строка состояния за краем: {low:?}");
}

#[test]
fn block_bigger_than_the_window_does_not_push_anchored_blocks() {
    // Дыра Вт.12 в «Котле алхимика»: свечение 1400×1400 раздвигало экран, и всё, что
    // прижато к низу, уезжало за край окна.
    let mut ui = UiScreen::parse(
        r#"screen S {
            Rect().size(1400, 1400).anchor(center)
            Text("Внизу").anchor(bottom)
        }"#,
    )
    .unwrap();
    ui.draw([1920.0, 1080.0]);
    let low = texts(&ui).into_iter().find(|l| l.text == "Внизу").unwrap();
    assert!(
        low.rect[3] <= 1081.0 && low.rect[3] > 1000.0,
        "«Внизу» не у нижнего края: {low:?}"
    );
    // Сам большой блок — посередине окна, края за окном поровну.
    let big = ui.block_rect(&[0]).unwrap();
    assert!((big[1] + 160.0).abs() < 1.0, "{big:?}");
}

#[test]
fn grid_with_a_cell_width_takes_as_many_columns_as_fit() {
    // Сайт под узкое окно: карточек в строке меньше, без копии сетки.
    let src = r#"screen S {
        Grid(cell: 300, spacing: 0) {
            Rect().height(50) Rect().height(50) Rect().height(50)
            Rect().height(50) Rect().height(50) Rect().height(50)
        }.width(100%).anchor(top_left)
    }"#;
    let mut ui = UiScreen::parse(src).unwrap();
    let columns = |ui: &mut UiScreen, w: f32| {
        // Экран сам уменьшается вместе с окном; здесь — пиксель в пиксель.
        ui.set_ui_scale(1920.0 / w);
        ui.draw([w, 1080.0]);
        let first = ui.block_rect(&[0, 0]).unwrap();
        (0..6)
            .filter(|i| (ui.block_rect(&[0, *i]).unwrap()[1] - first[1]).abs() < 0.5)
            .count()
    };
    assert_eq!(columns(&mut ui, 1920.0), 6);
    let n = columns(&mut ui, 1000.0);
    assert!(n == 3, "{n}");
    // Столбцы делят ширину окна поровну.
    let a = ui.block_rect(&[0, 0]).unwrap();
    assert!((a[2] - a[0] - 1000.0 / 3.0).abs() < 2.0, "{a:?}");
    // Столбцы и клетка вместе — понятная ошибка.
    let Err(e) = UiScreen::parse("screen S { Grid(columns: 2, cell: 100) { } }") else {
        panic!("ждал ошибку");
    };
    assert!(e.to_string().contains("либо"), "{e}");
}

#[test]
fn z_puts_a_sibling_on_top_and_hover_can_raise_it() {
    // Веер карт: три карты наезжают друг на друга. Средняя с `.z(1)` лежит поверх обеих,
    // а наведённая поднимается над всеми.
    let src = r#"screen S {
        Stack {
            Button("А") { log("а") }.size(200, 100).free(0, 0).id(a)
            Button("Б") { log("б") }.size(200, 100).free(100, 0).z(1).id(b)
            Button("В") { log("в") }.size(200, 100).free(200, 0).hover { .z(5) }.id(c)
        }.size(400, 100).anchor(top_left)
    }"#;
    let mut ui = UiScreen::parse(src).unwrap();
    ui.draw([1920.0, 1080.0]);
    let top = |ui: &UiScreen, x: f32| {
        let t = ui
            .draw
            .targets
            .iter()
            .rev()
            .find(|t| t.rect[0] <= x && x < t.rect[2])
            .unwrap();
        ui.labels()
            .into_iter()
            .find(|l| l.button && l.rect == t.rect)
            .map(|l| l.text)
            .unwrap()
    };
    // Между А и Б — Б (у неё z 1), между Б и В — тоже Б, пока В не под мышью.
    assert_eq!(top(&ui, 150.0), "Б");
    assert_eq!(top(&ui, 250.0), "Б");
    // Мышь на В (правее Б) — В поднимается выше Б.
    ui.pointer_move([350.0, 50.0]);
    ui.draw([1920.0, 1080.0]);
    assert_eq!(top(&ui, 250.0), "В");
    // Надписи кнопок — на своих местах, не перепутаны перестановкой.
    let labels: Vec<(String, f32)> = ui
        .labels()
        .into_iter()
        .filter(|l| l.button)
        .map(|l| (l.text, l.rect[0]))
        .collect();
    assert_eq!(
        labels,
        [("А".into(), 0.0), ("Б".into(), 100.0), ("В".into(), 200.0)]
    );
}

#[test]
fn growing_child_of_a_content_sized_column_keeps_its_content() {
    // Колонка без высоты: резиновый ребёнок не схлопывается, а берёт свою высоту.
    let mut ui = UiScreen::parse(
        r#"screen S {
            Column {
                Text("Сверху")
                Column { Text("Середина") Text("Ещё") }.grow(1)
                Text("Снизу")
            }.anchor(top_left)
        }"#,
    )
    .unwrap();
    ui.draw([1920.0, 1080.0]);
    let t = texts(&ui);
    let y = |s: &str| t.iter().find(|l| l.text == s).unwrap().rect;
    assert!(y("Середина")[1] >= y("Сверху")[3] - 0.5, "{t:?}");
    assert!(y("Ещё")[1] >= y("Середина")[3] - 0.5, "{t:?}");
    assert!(y("Снизу")[1] >= y("Ещё")[3] - 0.5, "{t:?}");
}

#[test]
fn growing_scroll_does_not_squeeze_its_fixed_siblings() {
    // Шапка таблицы высотой 44 остаётся 44, сжимается только прокрутка.
    let rows = (1..=60)
        .map(|i| format!("Text(\"Строка {i}\").height(50)"))
        .collect::<Vec<_>>()
        .join(" ");
    let src = format!(
        r#"screen S {{
            Column(align: stretch) {{
                Row {{ Text("Шапка") }}.height(44)
                Scroll {{ {rows} }}.grow(1)
            }}.size(100%, 100%)
        }}"#
    );
    let mut ui = UiScreen::parse(&src).unwrap();
    ui.draw([1920.0, 1080.0]);
    let head = ui.block_rect(&[0, 0]).unwrap();
    assert!((head[3] - head[1] - 44.0).abs() < 0.5, "{head:?}");
}
