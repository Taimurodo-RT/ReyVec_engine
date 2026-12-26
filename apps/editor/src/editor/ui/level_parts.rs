//! Части уровня 3D (Ур.13, как подуровни у Unreal): другой файл сцены встаёт в уровень
//! целиком — дом, мост, лагерь правятся один раз и меняются во всех уровнях. Файл сцены из
//! «Ассетов» тащат в окно уровня; в инспекторе сцены — карточка «Части уровня»: место,
//! поворот, «Открыть» (правка самой части) и «Убрать». В окне и в плоских видах у части
//! метка с именем файла. «Подгрузка» (Ур.13б): часть есть в игре, только пока герой ближе
//! этого радиуса; в виде сверху он виден кругом.

use egui::{Pos2, RichText, Stroke, Ui};
use glam::Vec3;

use super::super::shape_edit::{self, LevelPart};
use super::super::theme::*;
use super::{Action, EditorUi, ShapeInfo, card};

/// Короткое имя части: файл без папок и окончания.
pub(crate) fn part_label(p: &LevelPart) -> String {
    std::path::Path::new(&p.file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&p.file)
        .to_owned()
}

impl EditorUi {
    /// Карточка «Части уровня» в инспекторе сцены 3D.
    pub(super) fn parts_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let parts = shape_edit::level_parts(shape.text);
        let mut edit: Option<Result<String, super::super::ron_edit::EditError>> = None;
        let mut open: Option<std::path::PathBuf> = None;
        card(ui, "Части уровня", |ui| {
            if parts.is_empty() {
                ui.label(
                    RichText::new(
                        "Перетащите файл сцены 3D (.rspace) из «Ассетов» в окно: он встанет \
                         частью этого уровня. Правка файла части меняет её во всех уровнях",
                    )
                    .color(MUTED)
                    .size(FONT_SMALL),
                );
            }
            for (k, p) in parts.iter().enumerate() {
                ui.push_id(("part", k), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(part_label(p)).color(TEXT))
                            .on_hover_text(&p.file);
                        if ui
                            .add(crate::editor::widgets::mini("Открыть"))
                            .on_hover_text("Открыть файл части: правка видна во всех уровнях")
                            .clicked()
                        {
                            open = Some(shape.root.join(&p.file));
                        }
                        if ui.add(crate::editor::widgets::mini("Убрать")).clicked() {
                            edit = Some(shape_edit::level_part_remove(shape.text, k));
                        }
                    });
                    ui.horizontal(|ui| {
                        let mut at = p.at;
                        let mut moved = false;
                        for (i, axis) in ["x", "y", "z"].iter().enumerate() {
                            ui.label(RichText::new(*axis).color(MUTED).size(FONT_SMALL));
                            moved |= ui
                                .add(egui::DragValue::new(&mut at[i]).speed(0.1).max_decimals(2))
                                .changed();
                        }
                        if moved {
                            edit = Some(shape_edit::level_part_set(
                                shape.text,
                                k,
                                "at",
                                &shape_edit::triple(at.map(|v| (v * 100.0).round() / 100.0)),
                            ));
                        }
                        let mut turn = p.turn;
                        ui.label(RichText::new("поворот").color(MUTED).size(FONT_SMALL));
                        if ui
                            .add(egui::DragValue::new(&mut turn).speed(1.0).suffix("°"))
                            .changed()
                        {
                            edit = Some(shape_edit::level_part_set(
                                shape.text,
                                k,
                                "turn",
                                &super::super::ron_edit::num(turn.round()),
                            ));
                        }
                    });
                    ui.horizontal(|ui| {
                        let mut stream = p.stream;
                        ui.label(RichText::new("подгрузка").color(MUTED).size(FONT_SMALL))
                            .on_hover_text(
                                "Часть есть в игре, только пока герой ближе этого (м): дальние \
                                 куски большой карты не рисуются и не считаются. 0 — всегда",
                            );
                        if ui
                            .add(
                                egui::DragValue::new(&mut stream)
                                    .speed(1.0)
                                    .range(0.0..=5000.0)
                                    .suffix(" м"),
                            )
                            .changed()
                        {
                            edit = Some(shape_edit::level_part_set(
                                shape.text,
                                k,
                                "stream",
                                &super::super::ron_edit::num(stream.round()),
                            ));
                        }
                        if p.stream <= 0.0 {
                            ui.label(RichText::new("всегда").color(MUTED).size(FONT_SMALL));
                        }
                    });
                });
            }
        });
        match edit {
            Some(Ok(text)) => self.actions.push(Action::ShapeText { text, commit: true }),
            Some(Err(e)) => tracing::warn!("Часть уровня не записана: {}", e.0),
            None => {}
        }
        if let Some(p) = open {
            self.actions.push(Action::OpenShape(p));
        }
    }

    /// Метки частей в окне уровня: ромб и имя файла.
    pub(super) fn part_marks(&self, ui: &Ui, shape: &ShapeInfo) {
        let parts = shape_edit::level_parts(shape.text);
        if parts.is_empty() {
            return;
        }
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = Vec3::from(shape.shift);
        let painter = ui.painter_at(screen);
        for p in &parts {
            let at = Vec3::new(p.at[0] as f32, p.at[1] as f32, p.at[2] as f32);
            let Some(n) = shape.camera.project(at + shift, aspect) else {
                continue;
            };
            if !(n.z > 0.0 && n.z <= 1.0) {
                continue;
            }
            let c = Pos2::new(
                screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                screen.top() + (0.5 - n.y * 0.5) * screen.height(),
            );
            diamond(&painter, c);
            painter.text(
                c + egui::vec2(9.0, 0.0),
                egui::Align2::LEFT_CENTER,
                part_label(p),
                egui::FontId::proportional(FONT_SMALL),
                TEXT,
            );
        }
    }
}

/// Ромбик метки части.
pub(crate) fn diamond(painter: &egui::Painter, c: Pos2) {
    let r = 5.0;
    let pts = vec![
        c + egui::vec2(0.0, -r),
        c + egui::vec2(r, 0.0),
        c + egui::vec2(0.0, r),
        c + egui::vec2(-r, 0.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        PANEL,
        Stroke::new(1.5, WARN),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_parts_are_added_moved_and_removed_in_the_text() {
        let text = "(\n    format: \"reyvec-space\",\n    version: 1,\n    objects: [],\n)\n";
        let t = shape_edit::level_part_add(text, "куски/дом.rspace", [1.0, 0.0, 2.5]).unwrap();
        let t = shape_edit::level_part_add(&t, "куски/мост.rspace", [0.0; 3]).unwrap();
        let parts = shape_edit::level_parts(&t);
        assert_eq!(parts.len(), 2);
        assert_eq!(part_label(&parts[0]), "дом");
        assert_eq!(parts[0].at, [1.0, 0.0, 2.5]);
        let t = shape_edit::level_part_set(&t, 1, "turn", "90.0").unwrap();
        assert_eq!(shape_edit::level_parts(&t)[1].turn, 90.0);
        let t = shape_edit::level_part_set(&t, 1, "stream", "60.0").unwrap();
        assert_eq!(shape_edit::level_parts(&t)[1].stream, 60.0);
        assert_eq!(
            shape_edit::level_parts(&t)[0].stream,
            0.0,
            "без записи — всегда"
        );
        let t = shape_edit::level_part_remove(&t, 0).unwrap();
        let left = shape_edit::level_parts(&t);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].file, "куски/мост.rspace");
        // Файл читается (части без папки уровня — ошибка движка, а текст — правильный RON).
        assert!(
            reyvec_space::SpaceScene::parse(&t)
                .unwrap_err()
                .contains("мост")
        );
    }
}
