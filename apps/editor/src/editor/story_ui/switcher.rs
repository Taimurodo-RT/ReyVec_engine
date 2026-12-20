//! Быстрый переход (Ctrl+O): поиск заметки по имени.

use super::*;

impl StoryUi {
    pub(super) fn switcher(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.switcher.take() else {
            return;
        };
        let mut all: Vec<(Item, String)> = vec![(Item::Vars, "Мир".into())];
        for (f, _) in FOLDERS {
            all.extend(self.items(f));
        }
        let ql = q.to_lowercase();
        let found: Vec<(Item, String)> = all
            .into_iter()
            .filter(|(i, t)| {
                ql.is_empty()
                    || t.to_lowercase().contains(&ql)
                    || format!("{i:?}").to_lowercase().contains(&ql)
            })
            .take(12)
            .collect();
        let mut keep = true;
        let mut pick = None;
        let modal = egui::Modal::new(Id::unique("story-switcher")).show(ctx, |ui| {
            ui.set_width(480.0);
            let r = ui.add(
                crate::editor::widgets::line(&mut q)
                    .hint_text("Найти заметку…")
                    .desired_width(f32::INFINITY)
                    .margin(PAD_FIELD),
            );
            r.request_focus();
            ui.add_space(GAP_S);
            for (i, (item, title)) in found.iter().enumerate() {
                let folder = match item {
                    Item::Vars => "Мир",
                    Item::Character(_) => "Персонажи",
                    Item::Dialog(_) => "Диалоги",
                    Item::Quest(_) => "Задания",
                    Item::Lang(_) => "Переводы",
                    Item::Page(_) => "Заметки",
                    Item::Location(_) => "Места",
                };
                let r = ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::Button::new(RichText::new(title).color(if i == 0 {
                            TEXT
                        } else {
                            TEXT_DIM
                        }))
                        .frame(i == 0),
                    );
                    ui.label(RichText::new(folder).color(MUTED).size(FONT_SMALL));
                    r
                });
                if r.inner.clicked() {
                    pick = Some(item.clone());
                }
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                pick = found.first().map(|(i, _)| i.clone());
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                keep = false;
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(item) = pick {
            let new_tab = std::mem::take(&mut self.switch_new_tab);
            self.open(item, new_tab);
            keep = false;
        }
        if keep {
            self.switcher = Some(q);
        } else {
            self.switch_new_tab = false;
        }
    }
}
