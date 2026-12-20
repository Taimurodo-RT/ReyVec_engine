//! Тема инструментов движка (редактор, IsoClay): тёмный графит, один тёплый акцент (цвет
//! света в движке) и синий цвет выделения. Цвета те же, что на макете редактора
//! (решение 0017). Новый цвет или размер добавляется сюда, а не в программу, — тогда все
//! инструменты выглядят одинаково.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle};

/// Фон под всем.
pub const BG: Color32 = Color32::from_rgb(16, 18, 23);
/// Фон панелей.
pub const PANEL: Color32 = Color32::from_rgb(23, 26, 33);
/// Верхняя полоса и строка состояния.
pub const BAR: Color32 = Color32::from_rgb(21, 24, 30);
/// Карточки в инспекторе.
pub const CARD: Color32 = Color32::from_rgb(28, 32, 40);
/// Кнопки и поля.
pub const RAISED: Color32 = Color32::from_rgb(32, 36, 45);
/// Кнопка под мышью, выбранная вкладка.
pub const HOVER: Color32 = Color32::from_rgb(38, 43, 54);
/// Линии между панелями.
pub const BORDER: Color32 = Color32::from_rgb(38, 42, 51);
/// Рамки карточек и кнопок.
pub const BORDER_STRONG: Color32 = Color32::from_rgb(46, 51, 64);
/// Основной текст.
pub const TEXT: Color32 = Color32::from_rgb(230, 232, 238);
/// Второстепенный текст.
pub const TEXT_DIM: Color32 = Color32::from_rgb(174, 181, 196);
/// Подписи и подсказки.
pub const MUTED: Color32 = Color32::from_rgb(138, 146, 165);
/// Акцент: кнопка «Играть», ползунки.
pub const ACCENT: Color32 = Color32::from_rgb(245, 165, 74);
/// Текст на акценте.
pub const ON_ACCENT: Color32 = Color32::from_rgb(26, 18, 6);
/// Выделение: рамка.
pub const SELECT: Color32 = Color32::from_rgb(91, 140, 255);
/// Выделение: заливка.
pub const SELECT_BG: Color32 = Color32::from_rgb(42, 53, 80);
/// Кнопка «закрыть окно» под мышью (как в Windows).
pub const CLOSE_HOVER: Color32 = Color32::from_rgb(196, 43, 28);
/// Всё хорошо.
pub const GOOD: Color32 = Color32::from_rgb(107, 227, 138);
/// Ошибка.
pub const BAD: Color32 = Color32::from_rgb(255, 107, 107);
/// Предупреждение: не ошибка, но стоит посмотреть.
pub const WARN: Color32 = Color32::from_rgb(250, 204, 21);

/// Цвета видов предметов в иерархии.
pub const KIND_PLAYER: Color32 = Color32::from_rgb(79, 199, 168);
pub const KIND_LIGHT: Color32 = ACCENT;
pub const KIND_BODY: Color32 = SELECT;
pub const KIND_SCRIPT: Color32 = Color32::from_rgb(192, 132, 252);
pub const KIND_PLAIN: Color32 = Color32::from_rgb(111, 120, 145);
/// Цвета видов файлов в «Ассетах» (те, что не совпали с цветами выше).
pub const FILE_SHAPE: Color32 = Color32::from_rgb(255, 138, 101);
pub const FILE_IMAGE: Color32 = Color32::from_rgb(244, 114, 182);
pub const FILE_SOUND: Color32 = Color32::from_rgb(250, 204, 21);
pub const FILE_FONT: Color32 = Color32::from_rgb(148, 163, 184);

// ---- Токены размеров. Все размеры в точках интерфейса (на экране 150 % точка — 1,5
// пикселя). Панели всех рабочих пространств берут одни и те же размеры отсюда, поэтому при
// переходе между вкладками ничего не прыгает.

/// Верхняя полоса (название, вкладки, «Играть», кнопки окна).
pub const TITLE_HEIGHT: f32 = 44.0;
/// Строка состояния внизу окна.
pub const STATUS_HEIGHT: f32 = 24.0;
/// Строка вкладок панели.
pub const TAB_HEIGHT: f32 = 32.0;
/// Строка списка (иерархия, файлы).
pub const ROW_HEIGHT: f32 = 26.0;
/// Кнопка с подписью в верхней полосе («Играть»).
pub const BUTTON_HEIGHT: f32 = 30.0;
/// Маленькая кнопка внутри строки (`widgets::mini`, крестик, стрелка): ниже неё кнопок нет,
/// иначе в неё трудно попасть мышью.
pub const MINI_HEIGHT: f32 = 22.0;
/// Самое узкое поле числа.
pub const FIELD_WIDTH: f32 = 56.0;
/// Кнопка окна (свернуть, развернуть, закрыть).
pub const WINDOW_BUTTON_WIDTH: f32 = 46.0;

/// Левая панель, начальная ширина и пределы.
pub const LEFT_WIDTH: f32 = 280.0;
/// Правая панель, начальная ширина.
pub const RIGHT_WIDTH: f32 = 320.0;
/// Нижняя панель, начальная высота.
pub const BOTTOM_HEIGHT: f32 = 220.0;
/// Пределы ширины боковых панелей, когда их тянут мышью.
pub const SIDE_RANGE: std::ops::RangeInclusive<f32> = 200.0..=560.0;

/// Промежутки: от самого маленького к большому.
pub const GAP_XS: f32 = 2.0;
pub const GAP_S: f32 = 4.0;
pub const GAP_M: f32 = 6.0;
pub const GAP_L: f32 = 8.0;
pub const GAP_XL: f32 = 12.0;
pub const GAP_XXL: f32 = 16.0;
/// Сдвиг вложенного уровня в дереве.
pub const INDENT: f32 = 16.0;

/// Поля внутри панели.
pub const PAD_PANEL: Margin = Margin::symmetric(10, 8);
/// Поля внутри карточки инспектора.
pub const PAD_CARD: Margin = Margin::symmetric(12, 10);
/// Поля верхней полосы и строки состояния.
pub const PAD_BAR: Margin = Margin::symmetric(8, 0);
/// Поля значения в рамке и метки.
pub const PAD_FIELD: Margin = Margin::symmetric(8, 3);

/// Скругления: поля и строки, кнопки, карточки и группы.
pub const RADIUS_S: u8 = 6;
pub const RADIUS_M: u8 = 8;
pub const RADIUS_L: u8 = 10;

/// Шрифты: подписи, метки на сцене, основной, заголовок карточки, название движка,
/// заголовок панели, цифры.
pub const FONT_SMALL: f32 = 12.0;
pub const FONT_CHIP: f32 = 12.5;
pub const FONT_BODY: f32 = 13.5;
pub const FONT_TITLE: f32 = 14.0;
pub const FONT_BRAND: f32 = 15.0;
pub const FONT_HEADING: f32 = 16.0;
pub const FONT_MONO: f32 = 12.5;

/// Толщина линий и рамок; рамка «идёт игра».
pub const LINE: f32 = 1.0;
pub const LINE_FOCUS: f32 = 2.0;

/// Ставит тему в `ctx`. `heading_font` — семейство шрифта заголовков, которое программа
/// положила в шрифты egui (у программ движка — `reyvec_app::for_editor::HEADING_FONT`).
pub fn apply(ctx: &egui::Context, heading_font: &str) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = PANEL;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(LINE, BORDER_STRONG);
        v.window_corner_radius = CornerRadius::same(RADIUS_L);
        v.menu_corner_radius = CornerRadius::same(RADIUS_M);
        v.extreme_bg_color = BG;
        v.faint_bg_color = CARD;
        v.code_bg_color = BG;
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = ACCENT;
        v.error_fg_color = BAD;
        v.selection.bg_fill = SELECT_BG;
        v.selection.stroke = Stroke::new(LINE, SELECT);
        v.override_text_color = None;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(LINE, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(LINE, TEXT_DIM);
        w.noninteractive.corner_radius = CornerRadius::same(RADIUS_S);
        for (wv, fill, stroke) in [
            (&mut w.inactive, RAISED, BORDER_STRONG),
            (&mut w.hovered, HOVER, BORDER_STRONG),
            (&mut w.active, BORDER_STRONG, SELECT),
            (&mut w.open, HOVER, BORDER_STRONG),
        ] {
            wv.bg_fill = fill;
            wv.weak_bg_fill = fill;
            wv.bg_stroke = Stroke::new(LINE, stroke);
            wv.corner_radius = CornerRadius::same(RADIUS_S);
            wv.expansion = 0.0;
        }
        w.inactive.fg_stroke = Stroke::new(LINE, TEXT);
        w.hovered.fg_stroke = Stroke::new(LINE, Color32::WHITE);
        w.active.fg_stroke = Stroke::new(LINE, Color32::WHITE);
        w.open.fg_stroke = Stroke::new(LINE, TEXT);

        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(GAP_L, GAP_M);
        s.button_padding = egui::vec2(10.0, 5.0);
        s.interact_size = egui::vec2(FIELD_WIDTH, ROW_HEIGHT);
        // Место под стрелку списка и раскрывающегося раздела.
        s.icon_width = crate::icons::SMALL;
        s.window_margin = egui::Margin::same(GAP_XL as i8);
        s.menu_margin = egui::Margin::same(GAP_M as i8);
        // Место под полосу прокрутки: иначе она ложится на правый край полей.
        s.scroll.floating_allocated_width = GAP_L;

        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(FONT_SMALL, FontFamily::Proportional),
            ),
            (
                TextStyle::Body,
                FontId::new(FONT_BODY, FontFamily::Proportional),
            ),
            (
                TextStyle::Button,
                FontId::new(FONT_BODY, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(FONT_HEADING, FontFamily::Name(heading_font.into())),
            ),
            (
                TextStyle::Monospace,
                FontId::new(FONT_MONO, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}
