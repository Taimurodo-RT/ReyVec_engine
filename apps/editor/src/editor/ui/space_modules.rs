//! Окно модулей уровня 3D: «Что добавим в уровень?» над иерархией сцены `.rspace`, как
//! у уровня 2D. Модули — из [`crate::editor::space_modules`].

use egui::{Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui, vec2};

use super::super::space_modules::{self, GROUPS, MODULES, Module3};
use super::super::theme::*;
use super::world::modules::row;
use super::{Action, EditorUi, Info, ShapeInfo};

impl EditorUi {
    /// Кнопка «Модули» над иерархией сцены 3D.
    pub(super) fn modules3_button(&mut self, ui: &mut Ui) {
        let text = RichText::new("Модули: что добавим в уровень?").color(ACCENT);
        if ui
            .add_sized([ui.available_width(), 26.0], egui::Button::new(text))
            .on_hover_text("Готовые куски уровня 3D: герой, кнопка с дверью, ящик, враг…")
            .clicked()
        {
            self.world.modules3_open = !self.world.modules3_open;
        }
    }

    /// Окно модулей уровня 3D, если открыто.
    pub(super) fn modules3_window(&mut self, ctx: &egui::Context, info: &Info) {
        if !self.world.modules3_open {
            return;
        }
        let Some(shape) = info.shape.as_ref().filter(|s| s.scene) else {
            return;
        };
        let need_hero = space_modules::needs_hero(shape.text);
        let need_finish = space_modules::needs_finish(shape.text);
        let mut open = true;
        let mut put: Option<&'static Module3> = None;
        let mut play = false;
        let mut at = None;
        egui::Window::new("Модули уровня 3D")
            .open(&mut open)
            .collapsible(false)
            .default_size([640.0, 720.0])
            .default_pos(ctx.content_rect().center() - vec2(320.0, 360.0))
            .show(ctx, |ui| {
                at = self
                    .viewport
                    .map(|r| self.scene_point(ui, shape, r.center()));
                ui.label(
                    RichText::new("Что добавим в уровень?")
                        .size(FONT_HEADING + 4.0)
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new(
                        "Модуль встаёт на пол посреди окна. Это обычные предметы: двигайте и \
                         правьте их, как всё остальное.",
                    )
                    .color(TEXT_DIM),
                );
                ui.add_space(GAP_M);
                let need: Vec<(&'static Module3, &str)> = [
                    (
                        need_hero,
                        "Герой",
                        "Без героя «Играть» только облетает уровень",
                    ),
                    (
                        need_finish,
                        "Финиш",
                        "Финиш показывает, куда идти и что уровень пройден",
                    ),
                ]
                .into_iter()
                .filter(|(n, ..)| *n)
                .filter_map(|(_, t, why)| MODULES.iter().find(|m| m.title == t).map(|m| (m, why)))
                .collect();
                if need.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Для игры всё есть: герой и финиш на месте.").color(GOOD),
                        );
                        if ui.button(RichText::new("Играть").strong()).clicked() {
                            play = true;
                        }
                    });
                } else {
                    ui.label(RichText::new("Уровню не хватает").strong().color(WARN));
                    for (m, why) in need {
                        Frame::NONE
                            .fill(CARD)
                            .corner_radius(RADIUS_M)
                            .stroke(Stroke::new(1.0, WARN.gamma_multiply(0.6)))
                            .inner_margin(Margin::same(GAP_S as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if row(ui, m.title, why, m.icon, None) {
                                    put = Some(m);
                                }
                            });
                        ui.add_space(GAP_XS);
                    }
                }
                ui.add_space(GAP_M);
                egui::ScrollArea::vertical()
                    .id_salt("modules3-list")
                    .max_height(ui.available_height() - 60.0)
                    .show(ui, |ui| {
                        for g in GROUPS {
                            ui.label(RichText::new(g).small().color(MUTED));
                            for m in MODULES.iter().filter(|m| m.group == g) {
                                if m.title == "Герой" && !need_hero {
                                    continue;
                                }
                                if row(ui, m.title, m.about, m.icon, None) {
                                    put = Some(m);
                                }
                            }
                            ui.add_space(GAP_S);
                        }
                    });
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(RichText::new("Играть").strong()).clicked() {
                        play = true;
                    }
                });
            });
        if let (Some(m), Some(at)) = (put, at) {
            self.put_module3(shape, m, at);
        }
        if play {
            self.actions.push(Action::Play);
            open = false;
        }
        self.world.modules3_open = open;
    }

    fn put_module3(&mut self, shape: &ShapeInfo, m: &Module3, at: glam::Vec3) {
        let at =
            super::super::space_edit::rounded(at.max(glam::Vec3::new(f32::MIN, 0.0, f32::MIN)));
        if matches!(m.kind, space_modules::Kind::Window) {
            self.put_window(shape, at);
            return;
        }
        match space_modules::put(shape.text, m, at) {
            Ok((text, first)) => {
                self.world.space.mark = None;
                self.world.shape_selected = first.map(|i| vec![i]).unwrap_or_default();
                if matches!(m.kind, space_modules::Kind::Hero) {
                    self.world.space.mark = Some(super::space::Mark::Hero);
                    self.world.shape_selected.clear();
                }
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Err(e) => self.scene_note(format!("«{}» не встал: {}", m.title, e.0)),
        }
    }
}
