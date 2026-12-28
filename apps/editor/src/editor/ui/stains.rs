//! Пятна и дырки от пуль у предмета уровня 3D (Пд.3): карточка в инспекторе предмета и
//! щелчок по нему в окне. Кнопка «+ Пятно» (или «+ Дырка») включает прицел: следующий
//! щелчок по предмету ставит пятно туда, куда попала мышь; Esc — отмена.

use egui::{CursorIcon, Response, RichText, Ui};
use reyvec_sdf::solid_material::StainKind;

use super::super::ron_edit::{self, EditError};
use super::super::space_stains::{self, Mark};
use super::super::theme::*;
use super::{Action, EditorUi, FieldEdit, ShapeInfo, card, prop, step_field};

/// Поперечник нового пятна и новой дырки, м.
const STAIN_SIZE: f64 = 0.2;
const HOLE_SIZE: f64 = 0.02;

/// Что помнит редактор о пятнах между кадрами.
#[derive(Default)]
pub(crate) struct StainUi {
    /// Прицел: предмет (номер в `objects`) и что встанет по щелчку.
    pub pick: Option<(usize, Mark)>,
    /// Вид следующего пятна.
    pub kind: StainKind,
}

impl EditorUi {
    /// Карточка «Пятна и дырки» предмета `o` сцены 3D.
    pub(super) fn stains_card(&mut self, ui: &mut Ui, shape: &ShapeInfo, o: usize) {
        let text = shape.text;
        let stains = space_stains::stains(text, o);
        let holes = space_stains::holes(text, o);
        let no_solid = space_stains::needs_solid(text, o);
        let st = &mut self.world.stains;
        let aiming = st.pick.filter(|(p, _)| *p == o).map(|(_, m)| m);
        let mut out: Option<(Result<String, EditError>, bool)> = None;
        let mut end = false;
        card(ui, "Пятна и дырки", |ui| {
            ui.label(
                RichText::new(
                    "Кровь, грязь, сажа, вода и дырки от пуль на самом предмете: едут и \
                     крутятся вместе с ним.",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            if let Some(m) = &no_solid {
                ui.label(
                    RichText::new(format!(
                        "У материала «{m}» нет сплошного вещества: пятна видны только на \
                         сплошном (карточка «Материалы» сцены, поле «Сплошной»)."
                    ))
                    .color(WARN)
                    .size(FONT_SMALL),
                );
            }
            ui.horizontal_wrapped(|ui| {
                for (k, label) in space_stains::KINDS {
                    if ui.selectable_label(st.kind == k, label).clicked() {
                        st.kind = k;
                        if matches!(aiming, Some(Mark::Stain(_))) {
                            st.pick = Some((o, Mark::Stain(k)));
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                // Без сплошного вещества движок не читает уровень с пятнами: кнопки
                // выключены, пока у материала нет поля «Сплошной».
                if no_solid.is_some() {
                    ui.disable();
                    st.pick = None;
                }
                let stain_on = matches!(aiming, Some(Mark::Stain(_)));
                if ui
                    .selectable_label(stain_on, "+ Пятно")
                    .on_hover_text("Потом щёлкните по предмету в окне: пятно ляжет туда")
                    .clicked()
                {
                    st.pick = (!stain_on).then_some((o, Mark::Stain(st.kind)));
                }
                let hole_on = aiming == Some(Mark::Hole);
                if ui
                    .selectable_label(hole_on, "+ Дырка от пули")
                    .on_hover_text("Потом щёлкните по предмету в окне: дырка будет там")
                    .clicked()
                {
                    st.pick = (!hole_on).then_some((o, Mark::Hole));
                }
            });
            if aiming.is_some() {
                ui.label(
                    RichText::new("Щёлкните по предмету в окне. Esc — отмена.")
                        .color(ACCENT)
                        .size(FONT_SMALL),
                );
            }
            for (i, s) in stains.iter().enumerate() {
                ui.horizontal(|ui| {
                    crate::editor::widgets::combo(("пятно", o, i))
                        .selected_text(space_stains::kind_label(s.kind))
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for (k, label) in space_stains::KINDS {
                                if ui.selectable_label(s.kind == k, label).clicked() && s.kind != k
                                {
                                    out = Some((space_stains::set_kind(text, o, i, k), true));
                                }
                            }
                        });
                    match step_field(ui, f64::from(s.size), 0.002, 0.05, 0.01, None) {
                        Some(FieldEdit::Value(x, commit)) => {
                            let r = space_stains::set(text, o, false, i, "size", &ron_edit::num(x));
                            out = Some((r, commit));
                        }
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    }
                    ui.label(RichText::new("м").color(MUTED).size(FONT_SMALL));
                    let mut amount = s.amount;
                    let r = ui
                        .add(egui::Slider::new(&mut amount, 0.0..=1.0).show_value(false))
                        .on_hover_text("Насколько густо");
                    if r.changed() {
                        let v = ron_edit::num(f64::from(amount));
                        out = Some((
                            space_stains::set(text, o, false, i, "amount", &v),
                            !r.dragged(),
                        ));
                    }
                    if r.drag_stopped() {
                        end = true;
                    }
                    if crate::editor::icons::button(ui, "x", 22.0, "Убрать пятно", "", true)
                        .clicked()
                    {
                        out = Some((space_stains::remove(text, o, false, i), true));
                    }
                });
            }
            for (i, h) in holes.iter().enumerate() {
                ui.horizontal(|ui| {
                    prop(ui, &format!("Дырка {}", i + 1));
                    match step_field(ui, f64::from(h.size), 0.001, 0.005, 0.002, None) {
                        Some(FieldEdit::Value(x, commit)) => {
                            let r = space_stains::set(text, o, true, i, "size", &ron_edit::num(x));
                            out = Some((r, commit));
                        }
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    }
                    ui.label(RichText::new("м").color(MUTED).size(FONT_SMALL));
                    let mut cheap = h.cheap;
                    if ui
                        .checkbox(&mut cheap, "только след")
                        .on_hover_text("Без выемки: тёмный след — дешевле для дальних попаданий")
                        .changed()
                    {
                        let v = if cheap { "true" } else { "false" };
                        out = Some((space_stains::set(text, o, true, i, "cheap", v), true));
                    }
                    if crate::editor::icons::button(ui, "x", 22.0, "Убрать дырку", "", true)
                        .clicked()
                    {
                        out = Some((space_stains::remove(text, o, true, i), true));
                    }
                });
            }
        });
        if let Some((r, commit)) = out {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }

    /// Прицел пятна в окне: щелчок по выбранному предмету ставит пятно (дырку) туда.
    /// `true` — мышь занята прицелом.
    pub(super) fn stain_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
    ) -> bool {
        let Some((o, mark)) = self.world.stains.pick else {
            return false;
        };
        if self.world.shape_selected.first() != Some(&o) || !shape.scene {
            self.world.stains.pick = None;
            return false;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.world.stains.pick = None;
            return true;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if !response.clicked_by(egui::PointerButton::Primary) {
            return false;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return true;
        };
        let (from, dir) = self.scene_ray(ui, shape, pos);
        let far = shape.camera.far;
        let on = crate::editor::shapes::pick(shape.text, shape.hidden, from, dir, far);
        let hit = crate::editor::shapes::hit(shape.text, shape.hidden, from, dir, far);
        match (on, hit) {
            (Some(p), Some(at)) if p.first() == Some(&o) => {
                let Some(local) = space_stains::local_point(shape.text, o, at) else {
                    self.scene_note(
                        "Предмет стоит на точке другого: пятна ему пока ставятся в файле",
                    );
                    return true;
                };
                let size = match mark {
                    Mark::Stain(_) => STAIN_SIZE,
                    Mark::Hole => HOLE_SIZE,
                };
                match space_stains::add(shape.text, o, mark, local, size) {
                    Ok((text, _)) => self.actions.push(Action::ShapeText { text, commit: true }),
                    Err(e) => self.scene_note(e.0),
                }
            }
            _ => self.scene_note("Щёлкните по самому выбранному предмету"),
        }
        true
    }
}
