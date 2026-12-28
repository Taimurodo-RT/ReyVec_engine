//! Ступень готовности в проводнике (Фб.6): «Заглушка», «Черновик» или «Готово» у файла —
//! плашка на плитке и в списке, подменю «Готовность» у файла, ряд кнопок в свойствах и
//! раздел «Готовность» в фильтре. Хранение — рядом с метками, в
//! [`crate::editor::labels`]: ступень едет за файлом при переносе и копировании.

use super::*;
use crate::editor::labels::Stage;

impl Explorer {
    /// Ступень готовности файла.
    pub(super) fn stage(&self, path: &Path) -> Option<Stage> {
        self.project
            .as_deref()
            .and_then(|p| self.labels.stage(p, path))
    }

    /// Поставить выбранным ступень (`None` — снять).
    pub(super) fn set_stage(&mut self, stage: Option<Stage>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let paths = self.selected.clone();
        if paths.is_empty() {
            return;
        }
        self.labels.set_stage(&project, &paths, stage);
        let text = match stage {
            Some(s) => format!("Готовность «{}»: {}", s.label(), things_word(paths.len())),
            None => format!("Готовность снята: {}", things_word(paths.len())),
        };
        match self.labels.save(&project) {
            Ok(()) => {
                self.say(text, false);
                if self.filter.stage.is_some() {
                    self.refresh();
                }
            }
            Err(e) => self.say(e, true),
        }
    }

    /// Ступень, общая у всех выбранных (`None` — разные или ни у кого).
    fn common_stage(&self) -> Option<Stage> {
        let first = self.stage(self.selected.first()?)?;
        self.selected
            .iter()
            .all(|p| self.stage(p) == Some(first))
            .then_some(first)
    }

    /// Пункты подменю «Готовность» у файла.
    pub(super) fn stage_menu(&mut self, m: &mut Menu<'_>) {
        let now = self.common_stage();
        for s in Stage::ALL {
            if m.item("flag", s.label())
                .hint(s.hint())
                .checked(now == Some(s))
                .clicked()
            {
                self.set_stage(Some(s));
            }
        }
        m.separator();
        let any = self.selected.iter().any(|p| self.stage(p).is_some());
        if m.item("x", "Снять готовность").enabled(any).clicked() {
            self.set_stage(None);
        }
    }

    /// Ряд кнопок ступени в свойствах выбранного.
    pub(super) fn stage_picker(&mut self, ui: &mut Ui) {
        if self.project.is_none() {
            return;
        }
        ui.add_space(GAP_XL);
        ui.label(RichText::new("Готовность").color(TEXT).strong());
        ui.add_space(GAP_S);
        let now = self.common_stage();
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_S;
            for s in Stage::ALL {
                let on = now == Some(s);
                let text = RichText::new(s.label()).small().color(if on {
                    Color32::BLACK
                } else {
                    s.color()
                });
                let b = egui::Button::new(text)
                    .fill(if on {
                        s.color()
                    } else {
                        s.color().gamma_multiply(0.15)
                    })
                    .stroke(Stroke::new(LINE_FOCUS, s.color()))
                    .corner_radius(RADIUS_M);
                let hint = if on {
                    format!("{}\nЩёлкните ещё раз, чтобы снять", s.hint())
                } else {
                    s.hint().to_owned()
                };
                if ui.add(b).on_hover_text(hint).clicked() {
                    pick = Some(if on { None } else { Some(s) });
                }
            }
        });
        if let Some(stage) = pick {
            self.set_stage(stage);
        }
    }
}

/// Плашка ступени: цветной прямоугольник с названием, `at` — её левый край по середине.
/// Возвращает правый край.
pub(super) fn paint_stage(p: &egui::Painter, at: Pos2, stage: Stage, back: Color32) -> f32 {
    let galley = p.layout_no_wrap(
        stage.label().to_lowercase(),
        FontId::proportional(FONT_SMALL - 1.0),
        Color32::BLACK,
    );
    let size = galley.size() + vec2(8.0, 2.0);
    let rect = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
    if back != Color32::TRANSPARENT {
        p.rect_filled(rect.expand(1.0), 4, back);
    }
    p.rect_filled(rect, 4, stage.color());
    p.galley(rect.min + vec2(4.0, 1.0), galley, Color32::BLACK);
    rect.right()
}
