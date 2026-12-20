//! Рамки и карточки инструментов: как в редакторе, чтобы панели всех программ совпадали.

use egui::{Align2, Color32, FontId, Frame, Id, Sense, Stroke, Ui, pos2, vec2};

use crate::icons;
use crate::theme::*;

/// Рамка верхней полосы и строки состояния.
pub fn bar_frame() -> Frame {
    Frame::NONE.fill(BAR).inner_margin(PAD_BAR)
}

/// Рамка боковой или нижней панели.
pub fn panel_frame() -> Frame {
    Frame::NONE.fill(PANEL).inner_margin(PAD_PANEL)
}

/// Карточка инспектора: рамка, заголовок со стрелкой (щелчок сворачивает), содержимое.
/// `id` различает карточки с одинаковым заголовком.
pub fn card(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    add: impl FnOnce(&mut Ui),
) {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, BORDER_STRONG))
        .corner_radius(RADIUS_L)
        .inner_margin(PAD_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let id = Id::unique(("tool-card", id));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                true,
            );
            let (rect, header) = ui.allocate_exact_size(
                vec2(ui.available_width(), FONT_TITLE + GAP_S),
                Sense::click(),
            );
            if header.clicked() {
                state.toggle(ui);
            }
            let open = state.openness(ui.ctx()) > 0.5;
            let color = if header.hovered() {
                Color32::WHITE
            } else {
                TEXT
            };
            let painter = ui.painter();
            icons::paint_sized(
                painter,
                pos2(rect.right() - GAP_M, rect.center().y),
                icons::SMALL,
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                MUTED,
            );
            painter.text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(FONT_TITLE),
                color,
            );
            state.show_body_unindented(ui, |ui| {
                ui.add_space(GAP_XS);
                add(ui);
            });
        });
    ui.add_space(GAP_M);
}

/// Кнопка-значок, которая бывает включена (инструмент выбран): включённая — с заливкой и
/// рамкой выделения, как выбранная строка. Название и пояснение — при наведении.
pub fn toggle_icon(
    ui: &mut Ui,
    name: &str,
    size: f32,
    label: &str,
    hint: &str,
    on: bool,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let p = ui.painter();
    if on {
        p.rect(
            rect,
            RADIUS_S,
            SELECT_BG,
            Stroke::new(LINE, SELECT),
            egui::StrokeKind::Inside,
        );
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if on || r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    icons::paint_sized(p, rect.center(), icons::SIZE.min(size - 4.0), name, color);
    if hint.is_empty() {
        r.on_hover_text(label)
    } else {
        r.on_hover_text(format!("{label}\n{hint}"))
    }
}

/// Выпадающий список с общей стрелкой. Вместо `egui::ComboBox::from_id_salt`.
pub fn combo<'a>(id: impl egui::AsIdSalt) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id).icon(|ui, rect, visuals, _| {
        icons::paint_sized(
            ui.painter(),
            rect.center(),
            icons::SMALL,
            "chevron-down",
            visuals.fg_stroke.color,
        );
    })
}

/// Раскрывающийся раздел с общей стрелкой. Вместо `egui::CollapsingHeader::new`.
pub fn fold(title: impl Into<egui::WidgetText>) -> egui::CollapsingHeader {
    egui::CollapsingHeader::new(title).icon(|ui, openness, r| {
        icons::paint_sized(
            ui.painter(),
            r.rect.center(),
            icons::SMALL,
            if openness > 0.5 {
                "chevron-down"
            } else {
                "chevron-right"
            },
            ui.style().interact(r).fg_stroke.color,
        );
    })
}

/// Надпись кнопки, которая открывает меню: текст и стрелка вниз.
pub fn with_arrow<'a>(ui: &Ui, text: impl egui::IntoAtoms<'a>) -> egui::Atoms<'a> {
    let mut atoms = text.into_atoms();
    if let Some(arrow) = icons::image_sized(
        ui.ctx(),
        "chevron-down",
        icons::SMALL,
        icons::WEIGHT,
        TEXT_DIM,
    ) {
        atoms.push_right(arrow);
    }
    atoms
}

/// Кнопка из одной стрелки, которая открывает меню. `label` — её имя: оно видно при
/// наведении и читается программой экрана.
pub fn arrow<'a>(ui: &Ui, label: &str) -> egui::Atoms<'a> {
    icons::image_sized(
        ui.ctx(),
        "chevron-down",
        icons::SMALL,
        icons::WEIGHT,
        TEXT_DIM,
    )
    .map(|i| i.alt_text(label))
    .into_iter()
    .collect()
}

/// Поле ввода в одну строку, текст посередине высоты. Вместо
/// `egui::TextEdit::singleline`: у того текст прижат к верху.
pub fn line<'a>(text: &'a mut dyn egui::TextBuffer) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text).align(Align2::LEFT_CENTER)
}

/// Маленькая кнопка с надписью внутри строки, высотой [`MINI_HEIGHT`]. Вместо
/// `ui.small_button`: у egui она ниже, в неё трудно попасть мышью.
pub fn mini<'a>(text: impl egui::IntoAtoms<'a>) -> egui::Button<'a> {
    egui::Button::new(text)
        .small()
        .min_size(vec2(0.0, MINI_HEIGHT))
}

/// Крестик «убрать» или «закрыть» в строке. `label` — что он сделает.
pub fn cross(ui: &mut Ui, enabled: bool, label: &str) -> egui::Response {
    mini_icon(ui, "x", enabled, label)
}

/// Маленькая кнопка-значок в строке, высотой [`MINI_HEIGHT`].
pub fn mini_icon(ui: &mut Ui, name: &str, enabled: bool, label: &str) -> egui::Response {
    icons::button_drawn(ui, name, MINI_HEIGHT, icons::SMALL, label, "", enabled)
}

/// Подпись поля (второстепенный цвет).
pub fn prop(ui: &mut Ui, name: &str) {
    ui.label(egui::RichText::new(name).color(TEXT_DIM));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_folds_and_draws_icons_from_the_library() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, "Proportional-heading-not-loaded");
        let mut shown = 0;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                card(ui, 1, "Слой", |ui| {
                    shown += 1;
                    prop(ui, "Радиус");
                });
            });
            out.textures_delta.clear();
        }
        assert_eq!(shown, 2, "карточка открыта с начала");
        assert!(icons::texture_count(&ctx) >= 1, "стрелка — значок Lucide");
    }
}
