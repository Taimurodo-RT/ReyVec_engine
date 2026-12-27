//! Звук сцены 3D (Пд.1): акустика всего уровня и зоны акустики. Зона — коробка в окне
//! со значком динамика посередине: значок тянут мышью, как лампу; пока глаза героя в
//! коробке, звуки игры звучат как в пещере, зале, комнате или под водой.

use egui::{RichText, Ui};

use super::super::acoustics_ui::{self, Picked};
use super::super::ron_edit::EditError;
use super::super::space_sound;
use super::super::theme::*;
use super::space::Mark;
use super::{Action, EditorUi, ShapeInfo, card, prop, vec3_fields};

impl EditorUi {
    /// Карточка «Звук» в инспекторе всей сцены: акустика уровня, список зон, новая зона.
    pub(super) fn sound_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let text = shape.text;
        let now = space_sound::acoustics(text);
        let zones = space_sound::zones(text);
        let mut out: Option<(Result<String, EditError>, bool)> = None;
        let mut pick = None;
        let mut add = false;
        card(ui, "Звук", |ui| {
            ui.label(
                RichText::new(
                    "Как звучит уровень: эхо и глухота всех звуков игры. Зона звука — \
                     коробка, внутри которой слышно по-своему (пещера в скале, зал в замке).",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            prop(ui, "Акустика уровня");
            if let Some(Picked::Set(a, commit)) =
                acoustics_ui::field(ui, "сцена 3D", now.as_ref(), None, true)
            {
                out = Some((space_sound::set_acoustics(text, Some(&a)), commit));
            }
            for (i, z) in zones.iter().enumerate() {
                if ui
                    .link(space_sound::zone_label(i, z.as_ref()))
                    .on_hover_text("Выбрать зону: её коробка в окне станет ярче")
                    .clicked()
                {
                    pick = Some(i);
                }
            }
            if ui
                .button("+ Зона звука")
                .on_hover_text("Коробка 4 × 3 × 4 м посреди окна, звучит как пещера")
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = pick {
            self.world.space.mark = Some(Mark::SoundZone(i));
            self.world.shape_selected.clear();
        }
        if add && let Some(rect) = self.viewport {
            let mut p = self.scene_point(ui, shape, rect.center());
            // Середина коробки на полтора метра выше пола: в неё попадают глаза героя.
            p.y += 1.5;
            match space_sound::add_zone(text, super::super::space_edit::rounded(p)) {
                Ok((t, i)) => {
                    self.world.space.mark = Some(Mark::SoundZone(i));
                    self.world.shape_selected.clear();
                    self.actions.push(Action::ShapeText {
                        text: t,
                        commit: true,
                    });
                }
                Err(e) => self.scene_note(e.0),
            }
        }
        if let Some((r, commit)) = out {
            self.scene_send(r, commit);
            if !commit && ui.input(|i| i.pointer.any_released()) {
                self.actions.push(Action::EndEdit);
            }
        }
    }

    /// Инспектор зоны звука: середина, размеры, акустика; убрать.
    pub(super) fn sound_zone_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, i: usize) {
        let text = shape.text;
        let Some(Some(z)) = space_sound::zones(text).get(i).cloned() else {
            ui.label(RichText::new("Зона звука не читается: правьте файл").color(BAD));
            if ui.button("← Вся сцена").clicked() {
                self.world.space.mark = None;
            }
            return;
        };
        ui.label(
            RichText::new(format!("Зона звука {}", i + 1))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Пока глаза героя в этой коробке, звуки игры звучат по-своему. Значок в окне \
                 тянут мышью по полу, с Shift — вверх и вниз. Из нескольких зон слышна самая \
                 маленькая.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        card(ui, "Зона", |ui| {
            prop(ui, "Середина, м");
            match vec3_fields(ui, z.at.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => {
                    out.push((space_sound::move_zone(text, i, x), commit))
                }
                Some((None, true)) => end = true,
                _ => {}
            }
            prop(ui, "Размеры, м");
            match vec3_fields(ui, z.size.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => {
                    out.push((space_sound::resize_zone(text, i, x), commit))
                }
                Some((None, true)) => end = true,
                _ => {}
            }
            prop(ui, "Акустика");
            if let Some(Picked::Set(a, commit)) =
                acoustics_ui::field(ui, "зона", Some(&z.acoustics), None, true)
            {
                out.push((space_sound::set_zone_acoustics(text, i, &a), commit));
            }
        });
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if ui
            .button(RichText::new("Убрать зону").color(BAD))
            .on_hover_text("Убрать зону звука из уровня (Delete, Ctrl+Z вернёт)")
            .clicked()
        {
            out.push((space_sound::remove_zone(text, i), true));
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
