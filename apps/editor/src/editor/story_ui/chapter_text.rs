//! Глава одним текстом (Сю.33): все сцены главы подряд, как пьеса.
//!
//! Кнопка «текст» у главы на доске (Сю.27) открывает вместо доски одно поле: сцены по порядку
//! доски, каждая со строки `=== Название [имя]` (формат — `reyvec_story::chapter`). Правка
//! без ошибок сразу становится диалогами: поменявшиеся сохраняются, новая сцена (строка
//! `=== Название` без имени) становится диалогом в папке главы, как только в ней появилась
//! первая карточка, — имя ей тут же дописывается в заголовок. Порядок сцен в тексте —
//! порядок на доске. Сцену, убранную из текста, редактор не удаляет: удаляют в дереве.

use egui::{FontId, RichText, TextEdit, Ui};
use reyvec_story::Dialog;
use reyvec_story::chapter::{chapter_from_text, chapter_to_text, split};
use reyvec_story::text::TextError;

use super::super::theme::*;
use super::board::{NO_CHAPTER, columns};
use super::{FONT_MONO, Item, StoryUi, callout, muted};

/// Глава, открытая текстом.
pub(super) struct ChapterTyped {
    pub chapter: String,
    pub text: String,
    pub errors: Vec<TextError>,
}

impl StoryUi {
    /// Сцены главы по порядку доски.
    pub(super) fn chapter_scenes(&self, chapter: &str) -> Vec<String> {
        let folders = self.subdirs.get("dialogs").cloned().unwrap_or_default();
        columns(&self.story, &folders, &self.board)
            .into_iter()
            .find(|c| c.chapter == chapter)
            .map(|c| c.scenes)
            .unwrap_or_default()
    }

    fn chapter_as_text(&self, chapter: &str) -> String {
        let ids = self.chapter_scenes(chapter);
        let ds: Vec<&Dialog> = ids
            .iter()
            .filter_map(|id| self.story.dialogs.get(id))
            .collect();
        chapter_to_text(&ds)
    }

    /// Открыть главу текстом.
    pub(super) fn open_chapter_text(&mut self, chapter: &str) {
        self.chapter_typed = Some(ChapterTyped {
            chapter: chapter.to_string(),
            text: self.chapter_as_text(chapter),
            errors: Vec::new(),
        });
    }

    /// Поле главы вместо доски.
    pub(super) fn chapter_text_view(&mut self, ui: &mut Ui) {
        let Some(mut t) = self.chapter_typed.take() else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            if super::icon_text(ui, "arrow-left", "Доска", TEXT, true).clicked() {
                close = true;
            }
            let name = if t.chapter.is_empty() {
                NO_CHAPTER
            } else {
                t.chapter.as_str()
            };
            ui.label(
                RichText::new(format!("Глава одним текстом: {name}"))
                    .size(super::FONT_H2)
                    .color(TEXT),
            );
        });
        ui.add_space(GAP_S);
        callout(
            ui,
            "Сцены подряд, как одна пьеса. Сцена начинается строкой «=== Название [имя]», под \
             ней можно «место: kuznya» и «о чём: …», дальше — диалог, как во вкладке «Текст». \
             Новая сцена — строка «=== Название» без имени: диалог появится в этой главе, как \
             только в нём будет первая карточка «== имя». Порядок сцен в тексте — порядок на \
             доске. Убранная из текста сцена не удаляется.",
        );
        let r = egui::ScrollArea::vertical()
            .id_salt("story-chapter-text")
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 60.0)
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut t.text)
                        .font(FontId::monospace(FONT_MONO + 1.0))
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .margin(PAD_FIELD),
                )
            })
            .inner;
        if r.changed() {
            match chapter_from_text(&t.text, &self.story.dialogs) {
                Ok(ds) => {
                    t.errors.clear();
                    self.apply_chapter(&mut t, ds);
                }
                Err(e) => t.errors = e,
            }
        } else if !r.has_focus() && t.errors.is_empty() {
            // Сцены поменяли на схеме или в дереве — текст вслед за ними.
            let now = self.chapter_as_text(&t.chapter);
            if now != t.text {
                t.text = now;
            }
        }
        for e in t.errors.iter().take(8) {
            ui.label(RichText::new(e.to_string()).color(BAD).size(FONT_SMALL));
        }
        if t.errors.len() > 8 {
            muted(ui, &format!("и ещё ошибок: {}", t.errors.len() - 8));
        }
        if !close {
            self.chapter_typed = Some(t);
        }
    }

    /// Записать сцены главы из текста: поменявшиеся и новые; порядок — на доску.
    fn apply_chapter(&mut self, t: &mut ChapterTyped, ds: Vec<Dialog>) {
        let scenes = split(&t.text).unwrap_or_default();
        let mut order = Vec::new();
        let mut named: Vec<(usize, String)> = Vec::new();
        for (i, d) in ds.into_iter().enumerate() {
            let old = self.story.dialogs.get(&d.id);
            let is_new = old.is_none();
            // Новая сцена без карточек ещё пишется: файла пока нет.
            if is_new && d.nodes.is_empty() {
                continue;
            }
            order.push(d.id.clone());
            let same = old.is_some_and(|o| ron::to_string(o).ok() == ron::to_string(&d).ok());
            if same {
                continue;
            }
            if is_new {
                let file = if t.chapter.is_empty() {
                    format!("dialogs/{}.{}", d.id, reyvec_story::ext::DIALOG)
                } else {
                    format!(
                        "dialogs/{}/{}.{}",
                        t.chapter,
                        d.id,
                        reyvec_story::ext::DIALOG
                    )
                };
                self.story.files.insert(format!("d:{}", d.id), file);
                if let Some(sc) = scenes.get(i)
                    && sc.id.is_none()
                {
                    named.push((sc.header_line, d.id.clone()));
                }
            }
            let item = Item::Dialog(d.id.clone());
            self.story.dialogs.insert(d.id.clone(), d);
            self.edited(&item, self.now);
        }
        // Новым сценам — имя в заголовок: дальше название можно править, файл тот же.
        if !named.is_empty() {
            let mut lines: Vec<String> = t.text.lines().map(str::to_string).collect();
            for (line, id) in named {
                if let Some(l) = lines.get_mut(line - 1) {
                    l.push_str(&format!(" [{id}]"));
                }
            }
            t.text = lines.join("\n") + if t.text.ends_with('\n') { "\n" } else { "" };
        }
        // Порядок сцен — как в тексте; сцены главы, которых в тексте нет, — в конце.
        for id in self.chapter_scenes(&t.chapter) {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        if self.board.scenes.get(&t.chapter) != Some(&order) {
            self.board.scenes.insert(t.chapter.clone(), order);
            if let Some(dir) = &self.dir
                && let Err(e) = self.board.save(dir)
            {
                self.out.push(super::StoryOut::Log(
                    BAD,
                    format!("Сюжет: порядок доски не записался: {e}"),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_text_edits_scenes_and_adds_a_new_one() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-chapter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        ui.open_chapter_text("");
        let mut t = ui.chapter_typed.take().unwrap();
        assert!(t.text.contains("[kuznec.ruda]"));
        // Правка реплики и новая сцена в конце.
        t.text = t.text.replace("Ого, три куска!", "Ого, целых три куска!");
        t.text
            .push_str("\n=== Кузнец прощается\n\n== nachalo\nkuznec: Ступай.\n");
        let ds = chapter_from_text(&t.text, &ui.story.dialogs).unwrap();
        ui.apply_chapter(&mut t, ds);
        ui.save_dirty();
        assert!(
            t.text
                .contains("=== Кузнец прощается [kuznec_proshchaetsya]"),
            "{}",
            t.text
        );
        let saved = std::fs::read_to_string(tmp.join("story/dialogs/kuznec.ruda.rdlg")).unwrap();
        assert!(saved.contains("Ого, целых три куска!"));
        assert!(tmp.join("story/dialogs/kuznec_proshchaetsya.rdlg").exists());
        // Порядок доски — как в тексте: новая сцена последней.
        assert_eq!(
            ui.board.scenes[""].last().map(String::as_str),
            Some("kuznec_proshchaetsya")
        );
        // Новая сцена без карточек ещё не файл.
        t.text.push_str("\n=== Ещё не написана\n");
        let ds = chapter_from_text(&t.text, &ui.story.dialogs).unwrap();
        ui.apply_chapter(&mut t, ds);
        assert!(!ui.story.dialogs.contains_key("eshche_ne_napisana"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
