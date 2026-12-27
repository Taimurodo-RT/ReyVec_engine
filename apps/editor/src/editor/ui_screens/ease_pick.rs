//! Выбор плавности с картинкой (общие кривые движка, `reyvec-ease`): рядом с полем —
//! маленький график выбранной кривой, в списке — таблица семейств easings.net
//! (строки — семейства, столбцы — разгон, торможение, разгон и торможение), у каждой
//! клетки своя картинка, при наведении — название и чем она отличается.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reyvec_ease::{Ease, FAMILIES};

use crate::editor::theme::*;

/// Клетка таблицы кривых.
const CELL: egui::Vec2 = vec2(46.0, 30.0);
/// Картинка рядом с полем.
const THUMB: egui::Vec2 = vec2(30.0, 20.0);

/// Хвост аргументов модификатора: `, ease: out_back`; у кривой по умолчанию — пусто,
/// чтобы старые файлы не менялись.
pub(super) fn ease_tail(e: Ease) -> String {
    if e == Ease::default() {
        String::new()
    } else {
        format!(", ease: {}", e.name())
    }
}

/// Поле выбора плавности. `Some` — выбрали другую кривую.
pub(super) fn ease_pick(ui: &mut Ui, id: &str, now: Ease) -> Option<Ease> {
    let mut picked = None;
    let (rect, _) = ui.allocate_exact_size(THUMB, Sense::hover());
    paint_curve(ui, rect, now, ACCENT, false);
    crate::editor::widgets::combo(id)
        .selected_text(now.title())
        .width(150.0)
        .height(520.0)
        .show_ui(ui, |ui| {
            ui.horizontal(|ui| {
                for e in [Ease::Linear, Ease::Smooth] {
                    if cell(ui, e, e == now) {
                        picked = Some(e);
                    }
                    ui.label(egui::RichText::new(e.title()).color(MUTED).size(FONT_SMALL));
                }
            });
            ui.separator();
            egui::Grid::new((id, "кривые"))
                .spacing(vec2(4.0, 4.0))
                .show(ui, |ui| {
                    ui.label("");
                    for head in ["разгон", "торможение", "оба"] {
                        ui.label(egui::RichText::new(head).color(MUTED).size(FONT_SMALL));
                    }
                    ui.end_row();
                    for (i, f) in FAMILIES.iter().enumerate() {
                        ui.label(f.title).on_hover_text(f.about);
                        for d in 0..3 {
                            let e = Ease::ALL[2 + i * 3 + d];
                            if cell(ui, e, e == now) {
                                picked = Some(e);
                            }
                        }
                        ui.end_row();
                    }
                });
        })
        .response
        .on_hover_text(format!(
            "Плавность: {} — {} (ease: {})",
            now.title(),
            now.about(),
            now.name()
        ));
    picked.filter(|e| *e != now)
}

/// Клетка с картинкой кривой; `true` — по ней щёлкнули.
fn cell(ui: &mut Ui, e: Ease, selected: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(CELL, Sense::click());
    let back = if selected {
        ACCENT.gamma_multiply(0.25)
    } else if r.hovered() {
        Color32::from_white_alpha(18)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 3.0, back);
    if selected {
        ui.painter()
            .rect_stroke(rect, 3.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    let color = if selected || r.hovered() {
        Color32::WHITE
    } else {
        MUTED
    };
    paint_curve(ui, rect.shrink(4.0), e, color, true);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, e.title()));
    r.on_hover_text(format!("{} — {}\nease: {}", e.title(), e.about(), e.name()))
        .clicked()
}

/// График кривой в прямоугольнике: время слева направо, путь снизу вверх. Кривые
/// с замахом и пружиной выходят за 0…1 — рамка растягивается под них, а линии 0 и 1
/// видны бледно.
fn paint_curve(ui: &Ui, rect: Rect, e: Ease, color: Color32, guides: bool) {
    let pts = e.points(40);
    let lo = pts.iter().map(|p| p[1]).fold(0.0f32, f32::min);
    let hi = pts.iter().map(|p| p[1]).fold(1.0f32, f32::max);
    let y = |v: f32| rect.bottom() - (v - lo) / (hi - lo) * rect.height();
    let painter = ui.painter();
    if guides {
        let faint = Stroke::new(1.0, Color32::from_white_alpha(24));
        for v in [0.0, 1.0] {
            painter.line_segment([pos2(rect.left(), y(v)), pos2(rect.right(), y(v))], faint);
        }
    }
    let line: Vec<egui::Pos2> = pts
        .iter()
        .map(|p| pos2(rect.left() + p[0] * rect.width(), y(p[1])))
        .collect();
    painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_old_files_unchanged() {
        assert_eq!(ease_tail(Ease::OutCubic), "");
        assert_eq!(ease_tail(Ease::OutBack), ", ease: out_back");
    }

    /// Таблица — ровно все кривые семейств по порядку: строка — семейство, столбец —
    /// направление.
    #[test]
    fn grid_covers_every_family_curve() {
        for (i, f) in FAMILIES.iter().enumerate() {
            for d in 0..3 {
                let e = Ease::ALL[2 + i * 3 + d];
                assert_eq!(e.family().unwrap().0.name, f.name, "{}", e.name());
            }
        }
    }
}
