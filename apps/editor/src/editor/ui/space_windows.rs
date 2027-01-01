//! Окна с интерьером на уровне 3D (ФИ.2г, `docs/roadmap/interery.md`): стекло, за которым
//! видна комната из другой сцены. В окне — рамка стекла со значком посередине: значок
//! тянут мышью, как лампу. В инспекторе — какая комната, поворот, способ, свет, отражение,
//! штора. Снимки комнаты движок делает сам, окно в окне редактора появляется через
//! секунду-другую.

use egui::{RichText, Ui};

use super::super::ron_edit::{EditError, num};
use super::super::shape_edit::quoted;
use super::super::space_windows;
use super::super::theme::*;
use super::space::Mark;
use super::{Action, EditorUi, FieldEdit, ShapeInfo, card, prop, step_field, vec3_fields};

impl EditorUi {
    /// Карточка «Окна с интерьером» в инспекторе всей сцены: список и «+ Окно».
    pub(super) fn windows_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let list = space_windows::windows(shape.text);
        let mut pick = None;
        let mut add = false;
        card(ui, "Окна с интерьером", |ui| {
            ui.label(
                RichText::new(
                    "Стекло, за которым видна комната: мебель объёмная, а самой комнаты в \
                     уровне нет. Комната — обычная сцена с полем room (примеры — папка \
                     rooms рядом со сценами).",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            for (i, w) in list.iter().enumerate() {
                if ui
                    .link(space_windows::window_label(i, w.as_ref()))
                    .on_hover_text("Выбрать окно: его рамка в окне станет ярче")
                    .clicked()
                {
                    pick = Some(i);
                }
            }
            if ui
                .button("+ Окно с интерьером")
                .on_hover_text(
                    "Стекло посреди окна лицом к камере; комната выбирается в инспекторе",
                )
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = pick {
            self.world.space.mark = Some(Mark::Window(i));
            self.world.shape_selected.clear();
        }
        if add && let Some(rect) = self.viewport {
            let p = self.scene_point(ui, shape, rect.center());
            self.put_window(shape, super::super::space_edit::rounded(p));
        }
    }

    /// Поставить окно: середина стекла на 1,7 м выше точки `at` на полу, стекло лицом к
    /// камере, комната — первая найденная рядом со сценой.
    pub(super) fn put_window(&mut self, shape: &ShapeInfo, at: [f64; 3]) {
        let at = [at[0], at[1].max(0.0) + 1.7, at[2]];
        let (eye, _) = Self::view_in_scene(shape);
        let turn = space_windows::turn_towards(at.map(|v| v as f32), eye);
        let rooms = space_windows::rooms_cached(shape.root);
        let room = rooms
            .first()
            .map_or(space_windows::NEW_ROOM, String::as_str);
        match space_windows::add_window(shape.text, at, turn, room) {
            Ok((t, i)) => {
                self.world.space.mark = Some(Mark::Window(i));
                self.world.shape_selected.clear();
                self.actions.push(Action::ShapeText {
                    text: t,
                    commit: true,
                });
                if rooms.is_empty() {
                    self.scene_note(
                        "Рядом со сценой нет комнат (сцен с полем room): окно ждёт файла \
                         rooms/kvartira-gostinaya.rspace",
                    );
                }
            }
            Err(e) => self.scene_note(e.0),
        }
    }

    /// Инспектор окна: комната, место, поворот, способ, свет, отражение, штора.
    pub(super) fn window_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, i: usize) {
        let text = shape.text;
        let Some(Some(w)) = space_windows::windows(text).get(i).cloned() else {
            ui.label(RichText::new("Окно не читается: правьте файл").color(BAD));
            if ui.button("← Вся сцена").clicked() {
                self.world.space.mark = None;
            }
            return;
        };
        ui.label(
            RichText::new(space_windows::window_label(i, Some(&w)))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Значок в окне тянут мышью по полу, с Shift — вверх и вниз. Ставьте стекло \
                 на стену дома чуть снаружи. Комнату можно открыть как обычную сцену и \
                 поправить: окно обновится само.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let room = space_windows::room_cached(shape.root, &w.room);
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        card(ui, "Окно", |ui| {
            ui.horizontal(|ui| {
                prop(ui, "Комната");
                let rooms = space_windows::rooms_cached(shape.root);
                crate::editor::widgets::combo(("window-room", i))
                    .selected_text(w.room.clone())
                    .width(200.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for r in &rooms {
                            if ui.selectable_label(*r == w.room, r).clicked() && *r != w.room {
                                out.push((
                                    space_windows::set_window(text, i, "room", &quoted(r)),
                                    true,
                                ));
                            }
                        }
                    });
            });
            match room {
                Some(r) => ui.label(
                    RichText::new(format!(
                        "Комната {} × {} × {} м, стекло {} × {} м",
                        num(f64::from(r.size[0])),
                        num(f64::from(r.size[1])),
                        num(f64::from(r.size[2])),
                        num(f64::from(r.window.size[0])),
                        num(f64::from(r.window.size[1])),
                    ))
                    .color(MUTED)
                    .size(FONT_SMALL),
                ),
                None => ui.label(
                    RichText::new("Файл комнаты не найден или в нём нет поля room").color(BAD),
                ),
            };
            prop(ui, "Середина стекла, м");
            match vec3_fields(ui, w.at.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => {
                    out.push((space_windows::move_window(text, i, x), commit))
                }
                Some((None, true)) => end = true,
                _ => {}
            }
            ui.horizontal(|ui| {
                prop(ui, "Поворот, °");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(crate::editor::widgets::mini("к камере"))
                        .on_hover_text("Повернуть стекло лицом к камере окна")
                        .clicked()
                    {
                        let (eye, _) = Self::view_in_scene(shape);
                        let t = space_windows::turn_towards(w.at, eye);
                        out.push((space_windows::set_window(text, i, "turn", &num(t)), true));
                    }
                    match step_field(ui, f64::from(w.turn), 0.5, 15.0, -360.0, None) {
                        Some(FieldEdit::Value(x, commit)) => {
                            out.push((space_windows::set_window(text, i, "turn", &num(x)), commit))
                        }
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    }
                });
            });
            ui.horizontal(|ui| {
                prop(ui, "Как рисовать");
                crate::editor::widgets::combo(("window-method", i))
                    .selected_text(space_windows::method_label(w.method))
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for (m, word, label) in space_windows::METHODS {
                            if ui.selectable_label(m == w.method, label).clicked() && m != w.method
                            {
                                out.push((
                                    space_windows::set_window(text, i, "method", word),
                                    true,
                                ));
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Сам по расстоянию — вблизи объёмно (25 снимков), дальше 40–55 м \
                         коробкой. Коробка почти бесплатна, но мебель плоская: для мест, где \
                         не приглядываются",
                    );
            });
            for (field, name, v, max) in [
                ("light", "Свет в комнате (1 — горит)", w.light, 2.0),
                ("blinds", "Штора сверху (доля окна)", w.blinds, 1.0),
            ] {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match step_field(ui, f64::from(v), 0.01, 0.1, 0.0, None) {
                            Some(FieldEdit::Value(x, commit)) => out.push((
                                space_windows::set_window(text, i, field, &num(x.clamp(0.0, max))),
                                commit,
                            )),
                            Some(FieldEdit::End) => end = true,
                            None => {}
                        }
                    });
                });
            }
            let mut mirror = w.mirror;
            if ui
                .checkbox(&mut mirror, "Отразить комнату слева направо")
                .on_hover_text("Та же комната, но зеркально: соседние окна не одинаковые")
                .changed()
            {
                out.push((
                    space_windows::set_window(
                        text,
                        i,
                        "mirror",
                        if mirror { "true" } else { "false" },
                    ),
                    true,
                ));
            }
        });
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if ui
            .button(RichText::new("Убрать окно").color(BAD))
            .on_hover_text("Убрать окно из уровня (Delete, Ctrl+Z вернёт)")
            .clicked()
        {
            out.push((space_windows::remove_window(text, i), true));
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
