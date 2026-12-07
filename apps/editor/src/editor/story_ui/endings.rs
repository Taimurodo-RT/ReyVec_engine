//! Концовки (Сю.25, значок-кубок на полосе слева): все концовки истории и выборы, которые
//! к ним ведут (`reyvec_story::endings`). Таблица: строки — решающие выборы (после них
//! какие-то концовки уже не достать), столбцы — концовки, точка — «отсюда можно дойти».
//! Щелчок по строке открывает диалог на реплике с этим выбором, по заголовку столбца — на
//! карточке концовки. Сверху — сколько концовок пройдено в «Тесте» за этот запуск.

use egui::{RichText, Sense, Ui, vec2};
use reyvec_story::endings;

use super::*;

/// Ширина столбца концовки.
const COL_W: f32 = 120.0;
/// Ширина текста выбора.
const TEXT_W: f32 = 340.0;

impl StoryUi {
    pub(super) fn endings_view(&mut self, ui: &mut Ui) {
        let map = endings::map(&self.story);
        let reached = self.player.endings_reached();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Концовки").size(FONT_H2).color(TEXT));
            ui.add_space(GAP_L);
            if !map.endings.is_empty() {
                let done = map
                    .endings
                    .iter()
                    .filter(|e| reached.contains(&e.title))
                    .count();
                muted(
                    ui,
                    &format!("в «Тесте» пройдено {done} из {}", map.endings.len()),
                );
            }
        });
        ui.add_space(GAP_M);
        if map.endings.is_empty() {
            muted(
                ui,
                "Концовок пока нет. На схеме диалога добавьте карточку «Концовка» или впишите \
                 название в карточку «Конец».",
            );
            return;
        }
        let counts = endings::counts(&map);
        let mut open: Option<(String, String)> = None;
        // Заголовки концовок.
        ui.horizontal(|ui| {
            ui.add_space(TEXT_W);
            for e in &map.endings {
                let done = reached.contains(&e.title);
                let r = ui.add_sized(
                    vec2(COL_W, 36.0),
                    egui::Label::new(
                        RichText::new(&e.title)
                            .color(if done { GOOD } else { TEXT })
                            .strong(),
                    )
                    .wrap()
                    .sense(Sense::click()),
                );
                let hint = format!(
                    "Диалог «{}»; решающих выборов сюда: {}{}",
                    e.dialog,
                    counts.get(&e.title).copied().unwrap_or(0),
                    if done {
                        "; в «Тесте» пройдена"
                    } else {
                        ""
                    }
                );
                if r.on_hover_text(hint).clicked() {
                    open = Some((e.dialog.clone(), e.node.clone()));
                }
            }
        });
        ui.separator();
        let decisive: Vec<&endings::Fork> = map.decisive().collect();
        if decisive.is_empty() {
            muted(
                ui,
                "Выборов, которые что-то решают, нет: любая ветка ведёт ко всем концовкам.",
            );
        }
        egui::ScrollArea::vertical()
            .id_salt("story-endings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut dialog = "";
                for f in decisive {
                    if f.dialog != dialog {
                        dialog = &f.dialog;
                        ui.add_space(GAP_S);
                        let title = self
                            .story
                            .dialogs
                            .get(dialog)
                            .map_or(dialog, |d| d.title.as_str());
                        caption(ui, title);
                    }
                    let r = ui
                        .horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(TEXT_W, 20.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_width(TEXT_W);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("— {}", f.text)).color(TEXT),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            for e in &map.endings {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(COL_W, 20.0), Sense::hover());
                                if f.reaches.contains(&e.title) {
                                    ui.painter().circle_filled(rect.center(), 5.0, ACCENT);
                                }
                            }
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_text("Открыть диалог на этой реплике");
                    if r.clicked() {
                        open = Some((f.dialog.clone(), f.node.clone()));
                    }
                }
            });
        if let Some((d, node)) = open {
            self.open(Item::Dialog(d), false);
            self.scroll_to = Some(node);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_view_lists_endings_and_counts_test_runs() {
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        let old = ui.story.dialogs["kuznec.privet"].clone();
        let mut d = reyvec_story::text::from_text(
            "== a\nkuznec: Что решишь?\n* Меч -> m\n* Уйти -> u\n\n== m\nконцовка Меч героя\n\n== u\nконцовка Тихая жизнь\n",
            &old,
        )
        .unwrap();
        d.id = "final".into();
        d.start = String::new();
        ui.story.dialogs.insert("final".into(), d);
        ui.wide = Wide::Endings;
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        frame(&mut ui);
        assert!(ui.player.endings_reached().is_empty());
        // Прогон в «Тесте» до концовки — она засчитана.
        ui.player.start(&mut ui.story, "final");
        ui.player.choose(&mut ui.story, 0);
        assert!(ui.player.endings_reached().contains("Меч героя"));
        frame(&mut ui);
        // «Сначала» не забывает пройденные концовки.
        ui.player.start(&mut ui.story, "final");
        assert!(ui.player.endings_reached().contains("Меч героя"));
    }
}
