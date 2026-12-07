//! Две заметки рядом (Сю.19): середина делится надвое — слева открытая вкладка (диалог
//! схемой, доска…), справа вторая заметка листом: персонаж, задание, заметка, место,
//! диалог «Сценарием». Открыть справа — «Открыть рядом» в меню дерева или вкладки.
//! Справа своя шапка: название, «⇄» поменять половины местами, «×» закрыть.

use egui::{Align, Layout, Pos2, Rect, RichText, Stroke, Ui, UiBuilder, vec2};

use super::*;

/// Уже этой половина не бывает: при узком окне вторая заметка не показывается.
const MIN_HALF: f32 = 320.0;

impl StoryUi {
    /// Открыть заметку справа от основной. Та же, что слева, — ничего.
    pub(crate) fn open_beside(&mut self, item: Item) {
        if self.current().as_ref() == Some(&item) {
            return;
        }
        self.wide = Wide::Off;
        self.split = Some(item);
    }

    /// Закрыть правую половину.
    pub(crate) fn close_beside(&mut self) {
        self.split = None;
    }

    /// Поменять половины местами: правая заметка становится вкладкой, вкладка — справа.
    pub(crate) fn swap_beside(&mut self) {
        let Some(right) = self.split.take() else {
            return;
        };
        let left = self.current();
        self.open(right, false);
        self.split = left;
    }

    /// Половины середины, если вторая заметка открыта и есть куда её поставить. Широкие
    /// виды (доска, карта) и «Крупно» занимают всю середину.
    pub(super) fn split_rects(&mut self, note: Rect) -> Option<(Rect, Rect)> {
        let item = self.split.as_ref()?;
        if !exists(&self.story, item) || self.current().as_ref() == Some(item) {
            self.split = None;
            return None;
        }
        if self.wide != Wide::Off || self.schema_big || note.width() < MIN_HALF * 2.0 {
            return None;
        }
        let mid = note.center().x.round();
        Some((
            Rect::from_min_max(note.min, Pos2::new(mid, note.max.y)),
            Rect::from_min_max(Pos2::new(mid, note.min.y), note.max),
        ))
    }

    /// Правая половина: шапка и лист заметки.
    pub(super) fn split_pane(&mut self, ui: &mut Ui, rect: Rect, now: f64) {
        let Some(item) = self.split.clone() else {
            return;
        };
        ui.painter()
            .vline(rect.min.x, rect.y_range(), Stroke::new(LINE, BORDER));
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_HEIGHT + 6.0));
        let mut h = ui.new_child(
            UiBuilder::new()
                .max_rect(head.shrink2(vec2(GAP_L, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        h.label(
            RichText::new(item_title(&self.story, &item))
                .color(TEXT_DIM)
                .strong(),
        );
        let mut swap = false;
        let mut close = false;
        h.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = icon_only(ui, "x", "Закрыть правую половину").clicked();
            swap = icon_only(ui, "arrow-left-right", "Поменять половины местами").clicked();
        });
        ui.painter()
            .hline(head.x_range(), head.max.y - 0.5, Stroke::new(LINE, BORDER));
        let body = Rect::from_min_max(head.left_bottom(), rect.max);
        let mut b = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        b.set_clip_rect(body);
        // Своя память вида заметки: правка и чтение, подсказка `[[` — отдельно от левой.
        std::mem::swap(&mut self.page, &mut self.split_page);
        self.sheet(&mut b, &item, now, "story-split");
        std::mem::swap(&mut self.page, &mut self.split_page);
        if close {
            self.close_beside();
        } else if swap {
            self.swap_beside();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тексты, нарисованные за кадр.
    fn texts(ui: &mut StoryUi, ctx: &egui::Context) -> Vec<String> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |u| {
            ui.draw(u);
        });
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn two_notes_side_by_side() {
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        ui.open(Item::Dialog("kuznec.privet".into()), false);
        let ctx = egui::Context::default();
        let quest = "Меч для героя";
        let shown = |t: &[String]| t.iter().filter(|s| s.contains(quest)).count();
        let before = shown(&texts(&mut ui, &ctx));
        // Та же заметка рядом не открывается.
        ui.open_beside(Item::Dialog("kuznec.privet".into()));
        assert!(ui.split.is_none());
        ui.open_beside(Item::Quest("mech".into()));
        texts(&mut ui, &ctx);
        let after = shown(&texts(&mut ui, &ctx));
        assert!(after > before, "справа лист задания: {before} → {after}");
        assert_eq!(ui.split, Some(Item::Quest("mech".into())));
        // Поменять местами: задание — вкладкой, диалог — справа.
        ui.swap_beside();
        assert_eq!(ui.current(), Some(Item::Quest("mech".into())));
        assert_eq!(ui.split, Some(Item::Dialog("kuznec.privet".into())));
        texts(&mut ui, &ctx);
        // Доска занимает всю середину, а правая заметка ждёт.
        ui.wide = Wide::Board;
        texts(&mut ui, &ctx);
        assert!(ui.split.is_some());
        ui.wide = Wide::Off;
        // Справа то же, что открыли слева, — правая половина закрывается.
        ui.open(Item::Dialog("kuznec.privet".into()), false);
        texts(&mut ui, &ctx);
        assert!(ui.split.is_none());
        // Удалённая заметка справа тоже закрывается.
        ui.open_beside(Item::Quest("mech".into()));
        ui.story.quests.remove("mech");
        texts(&mut ui, &ctx);
        assert!(ui.split.is_none());
    }
}
