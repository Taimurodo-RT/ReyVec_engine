//! Тема редактора — общая дизайн-система инструментов движка (крейт `reyvec-tool-theme`,
//! её же берёт IsoClay): цвета, размеры, шрифты. Новый токен добавляется там.

pub(crate) use reyvec_tool_theme::theme::*;

/// Ставит тему в `ctx`; заголовки — шрифтом движка Inter SemiBold.
pub(crate) fn apply(ctx: &egui::Context) {
    reyvec_tool_theme::theme::apply(ctx, reyvec_app::for_editor::HEADING_FONT);
}
