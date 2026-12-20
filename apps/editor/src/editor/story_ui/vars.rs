//! «Мир»: переменные сюжета и их значения в начале игры.

use super::*;

impl StoryUi {
    pub(super) fn vars_view(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        inline_title_static(ui, "Мир");
        ui.label(
            RichText::new(
                "Переменные сюжета: что произошло и что известно. Условия в диалогах читают их \
                 по имени: kuznec.znakom, hero.money >= 10. Здесь — значения в начале игры.",
            )
            .color(TEXT_DIM)
            .size(FONT_NOTE),
        );
        ui.add_space(GAP_L);
        let mut remove = None;
        let mut rename = None;
        egui::Grid::new("story-vars")
            .num_columns(4)
            .spacing(vec2(GAP_XL, GAP_M))
            .striped(false)
            .show(ui, |ui| {
                for h in ["Имя", "Тип", "В начале игры", ""] {
                    ui.label(RichText::new(h).color(MUTED).size(FONT_SMALL));
                }
                ui.end_row();
                let names: Vec<String> = self.story.vars.keys().cloned().collect();
                for name in names {
                    ui.label(RichText::new(&name).monospace().color(TEXT));
                    let v = self.story.vars.get_mut(&name).expect("имя из списка");
                    let mut kind = kind_index(v);
                    crate::editor::widgets::combo(("var-kind", &name))
                        .width(110.0)
                        .selected_text(KINDS[kind])
                        .show_ui(ui, |ui| {
                            for (i, k) in KINDS.iter().enumerate() {
                                ui.selectable_value(&mut kind, i, *k);
                            }
                        });
                    if kind != kind_index(v) {
                        *v = convert(v, kind);
                        changed = true;
                    }
                    changed |= value_edit(ui, v, &name);
                    ui.horizontal(|ui| {
                        if rename_button(ui) {
                            rename = Some(name.clone());
                        }
                        if glyph_button(ui, Glyph::Close, "Удалить переменную", false).clicked()
                        {
                            remove = Some(name.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some(name) = remove {
            self.story.vars.remove(&name);
            changed = true;
        }
        if let Some(name) = rename {
            self.ask_rename(Kind::Var, &name);
        }
        ui.add_space(GAP_L);
        ui.horizontal(|ui| {
            ui.add(
                crate::editor::widgets::line(&mut self.new_var.0)
                    .hint_text("новая.переменная")
                    .desired_width(200.0)
                    .font(FontId::monospace(FONT_MONO))
                    .margin(PAD_FIELD),
            );
            crate::editor::widgets::combo("new-var-kind")
                .width(110.0)
                .selected_text(KINDS[self.new_var.1])
                .show_ui(ui, |ui| {
                    for (i, k) in KINDS.iter().enumerate() {
                        ui.selectable_value(&mut self.new_var.1, i, *k);
                    }
                });
            let name = self.new_var.0.trim().to_string();
            let ok = reyvec_story::valid_id(&name) && !self.story.vars.contains_key(&name);
            if ui.add_enabled(ok, egui::Button::new("Добавить")).clicked() {
                self.story
                    .vars
                    .insert(name, convert(&Value::Bool(false), self.new_var.1));
                self.new_var.0.clear();
                changed = true;
            }
        });
        if !self.new_var.0.trim().is_empty() && !reyvec_story::valid_id(self.new_var.0.trim()) {
            ui.label(
                RichText::new("Имя: латиница в нижнем регистре, цифры, _ и точка (kuznec.znakom)")
                    .color(BAD)
                    .size(FONT_SMALL),
            );
        }
        changed
    }
}
