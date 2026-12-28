//! Эффекты прямо в мире 3D (Пд.11, после Эф.3): огонь, дым, портал из библиотеки
//! эффектов. В окне — рамка эффекта со значком искр посередине: значок тянут мышью, как
//! лампу. В инспекторе — какой эффект, размер, куда смотрит и те же ползунки, что у
//! живого фона в «Интерфейсе».

use egui::{RichText, Ui};

use super::super::ron_edit::{EditError, num};
use super::super::space_fx;
use super::super::theme::*;
use super::super::ui_screens::fx_card::{self, ShaderCall};
use super::space::Mark;
use super::{Action, EditorUi, FieldEdit, ShapeInfo, card, prop, step_field, vec3_fields};

impl EditorUi {
    /// Карточка «Эффекты» в инспекторе всей сцены: список и «+ Эффект».
    pub(super) fn effects_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let text = shape.text;
        let list = space_fx::effects(text);
        let mut pick = None;
        let mut add = false;
        card(ui, "Эффекты", |ui| {
            ui.label(
                RichText::new(
                    "Огонь, дым, портал, щит из библиотеки эффектов — прямо в мире, без \
                     экрана. Рисуются поверх кадра, за стеной не видны.",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            for (i, e) in list.iter().enumerate() {
                if ui
                    .link(space_fx::effect_label(i, e.as_ref()))
                    .on_hover_text("Выбрать эффект: его рамка в окне станет ярче")
                    .clicked()
                {
                    pick = Some(i);
                }
            }
            if ui
                .button("+ Эффект")
                .on_hover_text("Огонь посреди окна; другой эффект выбирается в инспекторе")
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = pick {
            self.world.space.mark = Some(Mark::Effect(i));
            self.world.shape_selected.clear();
        }
        if add && let Some(rect) = self.viewport {
            let mut p = self.scene_point(ui, shape, rect.center());
            // Низ эффекта на полу: середина на половину высоты выше.
            p.y = p.y.max(0.0) + space_fx::NEW_SIZE[1] * 0.5;
            match space_fx::add_effect(text, super::super::space_edit::rounded(p)) {
                Ok((t, i)) => {
                    self.world.space.mark = Some(Mark::Effect(i));
                    self.world.shape_selected.clear();
                    self.actions.push(Action::ShapeText {
                        text: t,
                        commit: true,
                    });
                }
                Err(e) => self.scene_note(e.0),
            }
        }
    }

    /// Инспектор эффекта: какой, где, размер, куда смотрит, яркость, края, настройки.
    pub(super) fn effect_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, i: usize) {
        let text = shape.text;
        let Some(Some(e)) = space_fx::effects(text).get(i).cloned() else {
            ui.label(RichText::new("Эффект не читается: правьте файл").color(BAD));
            if ui.button("← Вся сцена").clicked() {
                self.world.space.mark = None;
            }
            return;
        };
        ui.label(
            RichText::new(space_fx::effect_label(i, Some(&e)))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Эффект прямо в мире. Значок в окне тянут мышью по полу, с Shift — вверх и \
                 вниз. Как он движется, видно в окне сразу.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let dir = Some(shape.root);
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        card(ui, "Эффект", |ui| {
            ui.horizontal(|ui| {
                prop(ui, "Какой");
                let choices = fx_card::choices(dir, &[]);
                let shown = choices
                    .iter()
                    .find(|c| c.path == e.fx)
                    .map_or(e.fx.clone(), |c| c.label.clone());
                crate::editor::widgets::combo(("world-fx", i))
                    .selected_text(shown)
                    .width(170.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for c in &choices {
                            if ui.selectable_label(c.path == e.fx, &c.label).clicked()
                                && c.path != e.fx
                            {
                                out.push((space_fx::set_fx(text, i, &c.path), true));
                            }
                        }
                    });
            });
            prop(ui, "Середина, м");
            match vec3_fields(ui, e.at.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => {
                    out.push((space_fx::move_effect(text, i, x), commit))
                }
                Some((None, true)) => end = true,
                _ => {}
            }
            for (k, name) in [(0, "Ширина, м"), (1, "Высота, м")] {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match step_field(ui, f64::from(e.size[k]), 0.01, 0.1, 0.05, None) {
                            Some(FieldEdit::Value(x, commit)) => {
                                let mut s = e.size.map(f64::from);
                                s[k] = x;
                                out.push((space_fx::resize_effect(text, i, s), commit));
                            }
                            Some(FieldEdit::End) => end = true,
                            None => {}
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                prop(ui, "Куда смотрит");
                crate::editor::widgets::combo(("world-fx-face", i))
                    .selected_text(space_fx::face_label(e.face))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for f in space_fx::FACES {
                            if ui
                                .selectable_label(f == e.face, space_fx::face_label(f))
                                .clicked()
                                && f != e.face
                            {
                                // «Как поставлен» без поворота смотрит на +Z: со спины
                                // эффект не виден. Сразу поворачиваем лицом к окну.
                                let (eye, _) = Self::view_in_scene(shape);
                                let r = space_fx::set_face(text, i, f).and_then(|t| {
                                    if f == reyvec_space::effects::EffectFace::Fixed {
                                        space_fx::face_towards(&t, i, e.at, eye)
                                    } else {
                                        Ok(t)
                                    }
                                });
                                out.push((r, true));
                            }
                        }
                    });
            });
            if e.face == reyvec_space::effects::EffectFace::Fixed {
                prop(ui, "Поворот, °");
                match vec3_fields(ui, e.turn.map(f64::from), 0.5, 15.0) {
                    Some((Some((x, commit)), _)) => out.push((
                        space_fx::set_effect(text, i, "turn", &super::super::shape_edit::triple(x)),
                        commit,
                    )),
                    Some((None, true)) => end = true,
                    _ => {}
                }
            }
            for (field, name, v, min) in [
                ("glow", "Яркость (больше 1 — ореол)", e.glow, 0.0),
                ("soft", "Мягкий край у пола, м", e.soft, 0.0),
                ("fade", "Гаснут края (0,3 — круг)", e.fade, 0.0),
            ] {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match step_field(ui, f64::from(v), 0.01, 0.1, min, None) {
                            Some(FieldEdit::Value(x, commit)) => out.push((
                                space_fx::set_effect(text, i, field, &num(x.max(min))),
                                commit,
                            )),
                            Some(FieldEdit::End) => end = true,
                            None => {}
                        }
                    });
                });
            }
        });
        card(ui, "Настройки эффекта", |ui| {
            let call = ShaderCall {
                path: e.fx.clone(),
                args: space_fx::args_as_call(&e),
            };
            if let Some((raw, commit)) = fx_card::sliders(ui, dir, &call)
                && let Some(c) = ShaderCall::parse(&raw)
            {
                out.push((space_fx::set_args(text, i, &c.args), commit));
            }
        });
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if ui
            .button(RichText::new("Убрать эффект").color(BAD))
            .on_hover_text("Убрать эффект из уровня (Delete, Ctrl+Z вернёт)")
            .clicked()
        {
            out.push((space_fx::remove_effect(text, i), true));
            self.world.space.mark = None;
        }
        if ui.button("← Вся сцена").clicked() {
            self.world.space.mark = None;
        }
        if let Some((r, commit)) = out.pop() {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }
}
