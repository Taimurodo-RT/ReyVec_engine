//! Свободные заметки «Сюжета» (Сю.14), как в Obsidian: `story/notes/<имя>.md` — текст с
//! заголовками, списками и ссылками `[[имя]]` на заметки, персонажей, диалоги и задания.
//!
//! Два вида, как в Obsidian: «Правка» — поле текста с подсветкой (заголовки крупнее,
//! ссылки цветом, ссылка в никуда — бледнее), после `[[` — подсказка имён; Ctrl+щелчок по
//! ссылке переходит. «Чтение» — текст разметкой: заголовки, списки, галочки (щелчок ставит
//! галочку в тексте), цитаты, код; ссылки — по щелчку. Ctrl+E переключает вид. Заголовок
//! заметки — её имя: правка заголовка переименовывает файл и ссылки на заметку.

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Color32, FontId, Frame, Id, Key, Modifiers, RichText, Stroke, TextEdit, Ui, vec2};
use reyvec_story::Story;
use reyvec_story::pages::{self, Target};

use super::{FONT_H2, FONT_INLINE_TITLE, FONT_NOTE, Item, StoryUi, callout, muted};
use crate::editor::theme::*;

/// Сколько имён показывает подсказка после `[[`.
const POPUP_ITEMS: usize = 8;

/// Вид заметки и что в нём сейчас происходит.
#[derive(Default)]
pub(super) struct PageView {
    /// Открыта для чтения (иначе — правка).
    pub(super) reading: bool,
    /// Подсказка имён после `[[`.
    popup: Option<Popup>,
    /// Набранный заголовок: (какой заметки, что набрано).
    title: Option<(String, String)>,
    /// Поставить курсор в заголовок (новая заметка, «Переименовать…»).
    pub(super) focus_title: bool,
}

/// Подсказка имён: с какого байта набранное после `[[`, варианты, выбранный.
#[derive(Clone)]
struct Popup {
    at: usize,
    items: Vec<Candidate>,
    pick: usize,
}

/// Вариант подсказки: что вставить после `[[`, что показать, какого вида.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Candidate {
    pub(super) insert: String,
    pub(super) shown: String,
    pub(super) kind: &'static str,
}

/// Имена для подсказки после `[[`: заметки по имени, персонажи, диалоги и задания по
/// имени в коде с подписью (`kuznec|Кузнец Борис`) — подпись видна при чтении, а ссылка
/// не ломается, если поменять имя персонажа.
pub(super) fn candidates(s: &Story, typed: &str) -> Vec<Candidate> {
    let q = typed.trim().to_lowercase();
    let fits = |a: &str, b: &str| {
        q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q)
    };
    let with_label = |id: &str, label: &str| {
        if label.is_empty() || label == id {
            id.to_string()
        } else {
            format!("{id}|{label}")
        }
    };
    let mut out = Vec::new();
    for name in s.pages.keys() {
        if fits(name, "") {
            out.push(Candidate {
                insert: name.clone(),
                shown: name.clone(),
                kind: "заметка",
            });
        }
    }
    for c in s.characters.values() {
        if fits(&c.name, &c.id) {
            out.push(Candidate {
                insert: with_label(&c.id, &c.name),
                shown: c.name.clone(),
                kind: "персонаж",
            });
        }
    }
    for d in s.dialogs.values() {
        if fits(&d.title, &d.id) {
            out.push(Candidate {
                insert: with_label(&d.id, &d.title),
                shown: if d.title.is_empty() {
                    d.id.clone()
                } else {
                    d.title.clone()
                },
                kind: "диалог",
            });
        }
    }
    for qs in s.quests.values() {
        if fits(&qs.title, &qs.id) {
            out.push(Candidate {
                insert: with_label(&qs.id, &qs.title),
                shown: if qs.title.is_empty() {
                    qs.id.clone()
                } else {
                    qs.title.clone()
                },
                kind: "задание",
            });
        }
    }
    for l in s.locations.values() {
        if fits(&l.name, &l.id) {
            out.push(Candidate {
                insert: with_label(&l.id, &l.name),
                shown: if l.name.is_empty() {
                    l.id.clone()
                } else {
                    l.name.clone()
                },
                kind: "место",
            });
        }
    }
    // Сначала те, что начинаются с набранного.
    out.sort_by_key(|c| !c.shown.to_lowercase().starts_with(&q));
    out
}

/// Заметка сюжета, на которую ведёт ссылка.
pub(super) fn item_of_target(t: Target) -> Item {
    match t {
        Target::Page(n) => Item::Page(n),
        Target::Character(id) => Item::Character(id),
        Target::Dialog(id) => Item::Dialog(id),
        Target::Quest(id) => Item::Quest(id),
        Target::Location(id) => Item::Location(id),
    }
}

/// Куда должна вести ссылка, чтобы попасть в эту заметку.
pub(super) fn target_of(item: &Item) -> Option<Target> {
    Some(match item {
        Item::Page(n) => Target::Page(n.clone()),
        Item::Character(id) => Target::Character(id.clone()),
        Item::Dialog(id) => Target::Dialog(id.clone()),
        Item::Quest(id) => Target::Quest(id.clone()),
        Item::Location(id) => Target::Location(id.clone()),
        Item::Vars | Item::Lang(_) => return None,
    })
}

/// Байт текста по номеру буквы.
fn byte_of(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Размер шрифта заголовка уровня `level`.
fn heading_size(level: usize) -> f32 {
    match level {
        1 => 24.0,
        2 => 20.0,
        3 => FONT_H2,
        _ => FONT_NOTE + 1.0,
    }
}

/// Подсветка текста в поле правки.
pub(super) fn highlight(text: &str, story: &Story) -> LayoutJob {
    let mut job = LayoutJob::default();
    let body = FontId::proportional(FONT_NOTE);
    let mono = FontId::monospace(FONT_NOTE - 2.0);
    let fmt = |font: &FontId, color: Color32| TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let mut fence = false;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        let trimmed = bare.trim_start();
        if trimmed.starts_with("```") {
            fence = !fence;
            job.append(line, 0.0, fmt(&mono, MUTED));
            continue;
        }
        if fence {
            job.append(line, 0.0, fmt(&mono, TEXT_DIM));
            continue;
        }
        let level = bare.chars().take_while(|c| *c == '#').count();
        let heading = (1..=6).contains(&level) && bare[level..].starts_with(' ');
        let (font, color) = if heading {
            (FontId::proportional(heading_size(level)), Color32::WHITE)
        } else if trimmed.starts_with('>') {
            (body.clone(), TEXT_DIM)
        } else {
            (body.clone(), TEXT)
        };
        // Знаки разметки в начале строки — бледнее.
        let mark_len = if heading {
            level + 1
        } else {
            let lead = bare.len() - trimmed.len();
            let mark = ["- [ ] ", "- [x] ", "- ", "* ", "> "]
                .iter()
                .find(|m| trimmed.starts_with(**m))
                .map_or(0, |m| m.len());
            if mark > 0 { lead + mark } else { 0 }
        };
        if mark_len > 0 {
            job.append(&line[..mark_len], 0.0, fmt(&font, MUTED));
        }
        let rest = &line[mark_len..];
        let mut last = 0;
        for l in pages::links(rest) {
            job.append(&rest[last..l.range.start], 0.0, fmt(&font, color));
            let known = story.resolve_link(&l.target).is_some();
            let mut f = fmt(&font, if known { SELECT } else { MUTED });
            f.underline = Stroke::new(1.0, if known { SELECT } else { MUTED }.gamma_multiply(0.5));
            job.append(&rest[l.range.clone()], 0.0, f);
            last = l.range.end;
        }
        job.append(&rest[last..], 0.0, fmt(&font, color));
    }
    if text.is_empty() {
        job.append("", 0.0, fmt(&body, TEXT));
    }
    job
}

/// Кусок строки при чтении.
#[derive(Debug, PartialEq)]
pub(super) enum Span {
    Text {
        text: String,
        bold: bool,
        italic: bool,
    },
    Link {
        target: String,
        shown: String,
    },
}

/// Строка текста → куски: ссылки, **жирный**, *курсив*.
pub(super) fn spans(line: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut last = 0;
    let text = |s: &str, out: &mut Vec<Span>| {
        let mut bold = false;
        let mut italic = false;
        let mut buf = String::new();
        let mut it = s.chars().peekable();
        let flush = |buf: &mut String, bold: bool, italic: bool, out: &mut Vec<Span>| {
            if !buf.is_empty() {
                out.push(Span::Text {
                    text: std::mem::take(buf),
                    bold,
                    italic,
                });
            }
        };
        while let Some(c) = it.next() {
            if c == '*' && it.peek() == Some(&'*') {
                it.next();
                flush(&mut buf, bold, italic, out);
                bold = !bold;
            } else if c == '*' {
                flush(&mut buf, bold, italic, out);
                italic = !italic;
            } else {
                buf.push(c);
            }
        }
        flush(&mut buf, bold, italic, out);
    };
    for l in pages::links(line) {
        text(&line[last..l.range.start], &mut out);
        out.push(Span::Link {
            shown: l.shown().to_string(),
            target: l.target.clone(),
        });
        last = l.range.end;
    }
    text(&line[last..], &mut out);
    out
}

impl StoryUi {
    /// Заметка посередине. `true` — текст поменялся.
    pub(super) fn page_view(&mut self, ui: &mut Ui, name: &str) -> bool {
        let Some(mut text) = self.story.pages.get(name).cloned() else {
            return false;
        };
        self.page_title(ui, name);
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)) {
            self.page.reading = !self.page.reading;
            self.page.popup = None;
        }
        // К заголовку из «Структуры» или ссылки `[[Кузня#Утро]]` — в виде чтения.
        if self.scroll_to.is_some() {
            self.page.reading = true;
        }
        ui.horizontal(|ui| {
            for (reading, label) in [(false, "Правка"), (true, "Чтение")] {
                let on = self.page.reading == reading;
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).size(FONT_CHIP).color(if on {
                            TEXT
                        } else {
                            MUTED
                        }))
                        .frame(on),
                    )
                    .on_hover_text("Ctrl+E — переключить")
                    .clicked()
                {
                    self.page.reading = reading;
                    self.page.popup = None;
                }
            }
            ui.add_space(GAP_L);
            muted(
                ui,
                if self.page.reading {
                    "Щелчок по ссылке — перейти"
                } else {
                    "[[ — ссылка на заметку, персонажа, диалог · Ctrl+щелчок — перейти"
                },
            );
        });
        let changed = if self.page.reading {
            self.page_read(ui, &mut text)
        } else {
            self.page_edit(ui, name, &mut text)
        };
        if changed && let Some(t) = self.story.pages.get_mut(name) {
            *t = text;
        }
        changed
    }

    /// Заголовок — имя заметки; поправили и ушли из поля — заметка переименована.
    fn page_title(&mut self, ui: &mut Ui, name: &str) {
        if self.page.title.as_ref().is_none_or(|(n, _)| n != name) {
            self.page.title = Some((name.to_string(), name.to_string()));
        }
        let id = Id::unique(("story-page-title", name));
        let Some((_, typed)) = self.page.title.as_mut() else {
            return;
        };
        let r = ui.add(
            crate::editor::widgets::line(typed)
                .id(id)
                .frame(Frame::NONE)
                .font(FontId::proportional(FONT_INLINE_TITLE))
                .text_color(Color32::WHITE)
                .desired_width(f32::INFINITY)
                .hint_text("Имя заметки"),
        );
        let typed = typed.clone();
        if std::mem::take(&mut self.page.focus_title) {
            r.request_focus();
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(typed.chars().count()),
            )));
            state.store(ui.ctx(), id);
        }
        let check = if typed == name {
            Ok(())
        } else {
            self.story.can_rename_page(name, &typed)
        };
        if let Err(e) = &check {
            ui.label(RichText::new(e).color(BAD).size(FONT_SMALL));
        }
        let done = r.lost_focus() || (r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        if done && typed != name {
            match check {
                Ok(()) => self.rename_page(name, &typed),
                Err(_) => self.page.title = Some((name.to_string(), name.to_string())),
            }
        }
    }

    /// Переименовать заметку: файл переезжает, ссылки на неё правятся, всё сразу пишется.
    pub(super) fn rename_page(&mut self, old: &str, new: &str) {
        self.save_dirty();
        self.notes_undo.clear();
        let (touched, (from, to)) = match self.story.rename_page(old, new) {
            Ok(r) => r,
            Err(e) => {
                self.out
                    .push((BAD, format!("Не переименовать «{old}»: {e}")).into());
                return;
            }
        };
        // Сначала файл переезжает (имя могло поменяться лишь буквами: на Windows это тот
        // же файл), потом в нём и в заметках со ссылками пишется новый текст.
        if let Some(dir) = &self.dir
            && dir.join(&from).exists()
            && let Err(e) = std::fs::rename(dir.join(&from), dir.join(&to))
        {
            self.out
                .push((BAD, format!("Сюжет: не переименовать файл {from}: {e}")).into());
        }
        for n in &touched {
            self.dirty.insert(Item::Page(n.clone()));
        }
        self.save_dirty();
        let swap = |it: &mut Item| {
            if *it == Item::Page(old.into()) {
                *it = Item::Page(new.into());
            }
        };
        self.tabs.iter_mut().for_each(swap);
        self.back.iter_mut().for_each(swap);
        self.forward.iter_mut().for_each(swap);
        if self.favorites.contains(&Item::Page(old.into())) {
            self.favorites.iter_mut().for_each(swap);
            self.store_favorites();
        }
        self.page.title = Some((new.to_string(), new.to_string()));
        let links = touched.len().saturating_sub(1);
        self.out.push(
            (
                GOOD,
                if links > 0 {
                    format!("Заметка «{old}» → «{new}», ссылки поправлены в заметках: {links}")
                } else {
                    format!("Заметка «{old}» → «{new}»")
                },
            )
                .into(),
        );
    }

    /// Новая заметка; `name` — имя из ссылки в никуда, иначе «Без названия».
    pub(super) fn create_page(&mut self, name: Option<&str>) {
        let name = match name {
            Some(n) if pages::check_name(n).is_ok() => n.to_string(),
            _ => self.story.free_page_name("Без названия"),
        };
        if !self.story.pages.contains_key(&name) {
            self.story.pages.insert(name.clone(), String::new());
            let file = format!("{}/{name}.{}", pages::DIR, pages::EXT);
            self.story.files.insert(format!("p:{name}"), file);
        }
        let item = Item::Page(name);
        self.edited(&item, 0.0);
        self.save_dirty();
        self.open(item, false);
        self.page.reading = false;
        self.page.focus_title = true;
    }

    /// Перейти по ссылке `[[target#part]]`: в никуда — создать заметку с этим именем.
    fn follow(&mut self, target: &str, part: Option<String>, new_tab: bool) {
        match self.story.resolve_link(target) {
            Some(t) => {
                self.open(item_of_target(t), new_tab);
                self.scroll_to = part;
            }
            None => {
                if pages::check_name(target).is_ok() {
                    self.create_page(Some(target));
                    self.out
                        .push((GOOD, format!("Новая заметка «{target}» из ссылки")).into());
                } else {
                    self.out.push(
                        (
                            BAD,
                            format!("Ссылка «{target}» никуда не ведёт, а заметку так не назвать"),
                        )
                            .into(),
                    );
                }
            }
        }
    }

    /// Поле правки с подсветкой и подсказкой имён.
    fn page_edit(&mut self, ui: &mut Ui, name: &str, text: &mut String) -> bool {
        let id = Id::unique(("story-page", name));
        self.popup_keys(ui, id, text);
        let story = &self.story;
        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = highlight(buf.as_str(), story);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let output = TextEdit::multiline(text)
            .id(id)
            .frame(Frame::NONE)
            .desired_width(f32::INFINITY)
            .desired_rows(24)
            .hint_text("Пишите что угодно: мир, история, места, замыслы. [[ — ссылка.")
            .layouter(&mut layouter)
            .show(ui);
        let r = &output.response.response;
        let changed = r.changed();
        // Ctrl+щелчок по ссылке — перейти.
        if r.clicked()
            && ui.input(|i| i.modifiers.command)
            && let Some(range) = output.cursor_range
        {
            let at = byte_of(text, range.primary.index.0);
            if let Some(l) = pages::links(text)
                .into_iter()
                .find(|l| l.range.start < at && at < l.range.end)
            {
                self.page.popup = None;
                self.follow(&l.target, l.part, false);
                return changed;
            }
        }
        if !r.has_focus() {
            self.page.popup = None;
            return changed;
        }
        let Some(range) = output.cursor_range else {
            return changed;
        };
        if changed || self.page.popup.is_some() {
            let at = byte_of(text, range.primary.index.0);
            self.page.popup = pages::typing_link(text, at).and_then(|(start, typed)| {
                let items: Vec<Candidate> = candidates(&self.story, typed)
                    .into_iter()
                    .take(POPUP_ITEMS)
                    .collect();
                let pick = self
                    .page
                    .popup
                    .as_ref()
                    .map_or(0, |p| p.pick.min(items.len().saturating_sub(1)));
                (!items.is_empty()).then_some(Popup {
                    at: start,
                    items,
                    pick,
                })
            });
        }
        let caret = output.galley.pos_from_cursor(range.primary);
        let pos = output.galley_pos + caret.left_bottom().to_vec2();
        if let Some(popup) = self.page.popup.clone()
            && let Some(i) = popup_list(ui, &popup, pos)
        {
            self.insert_candidate(ui.ctx(), id, text, &popup, i);
            return true;
        }
        changed
    }

    /// Стрелки, Enter, Tab и Esc достаются подсказке, пока она открыта.
    fn popup_keys(&mut self, ui: &Ui, id: Id, text: &mut String) {
        let Some(popup) = self.page.popup.as_mut() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let k = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if k(Key::ArrowDown) {
            popup.pick = (popup.pick + 1) % popup.items.len().max(1);
        } else if k(Key::ArrowUp) {
            popup.pick = popup
                .pick
                .checked_sub(1)
                .unwrap_or(popup.items.len().saturating_sub(1));
        } else if k(Key::Escape) {
            self.page.popup = None;
        } else if k(Key::Enter) || k(Key::Tab) {
            let popup = popup.clone();
            self.insert_candidate(&ctx, id, text, &popup, popup.pick);
        }
    }

    /// Вставить выбранное имя после `[[` и закрыть ссылку.
    fn insert_candidate(
        &mut self,
        ctx: &egui::Context,
        id: Id,
        text: &mut String,
        popup: &Popup,
        i: usize,
    ) {
        let Some(c) = popup.items.get(i) else {
            return;
        };
        let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
        let cursor = state
            .cursor
            .char_range()
            .map_or(text.len(), |r| byte_of(text, r.primary.index.0));
        let end = cursor.max(popup.at).min(text.len());
        let close = if text[end..].starts_with("]]") {
            ""
        } else {
            "]]"
        };
        text.replace_range(popup.at..end, &format!("{}{close}", c.insert));
        let after = popup.at + c.insert.len() + 2;
        let chars = text[..after.min(text.len())].chars().count();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(chars))));
        state.store(ctx, id);
        self.page.popup = None;
        if let Some(Item::Page(name)) = self.current()
            && let Some(t) = self.story.pages.get_mut(&name)
        {
            t.clone_from(text);
            let now = self.now;
            self.edited(&Item::Page(name), now);
        }
    }

    /// Вид «Чтение»: текст разметкой. `true` — щелчок по галочке поменял текст.
    fn page_read(&mut self, ui: &mut Ui, text: &mut String) -> bool {
        if text.trim().is_empty() {
            muted(ui, "Заметка пустая. «Правка» или Ctrl+E — писать.");
            return false;
        }
        let mut follow = None;
        let mut toggle = None;
        let scroll_to = self.scroll_to.take();
        let mut fence: Option<String> = None;
        let mut at = 0;
        ui.spacing_mut().item_spacing.y = GAP_S;
        for line in text.split_inclusive('\n') {
            let start = at;
            at += line.len();
            let bare = line.trim_end_matches(['\n', '\r']);
            let trimmed = bare.trim_start();
            if trimmed.starts_with("```") {
                match fence.take() {
                    Some(code) => code_block(ui, &code),
                    None => fence = Some(String::new()),
                }
                continue;
            }
            if let Some(code) = fence.as_mut() {
                code.push_str(bare);
                code.push('\n');
                continue;
            }
            if trimmed.is_empty() {
                ui.add_space(GAP_S);
                continue;
            }
            if trimmed == "---" || trimmed == "***" {
                ui.separator();
                continue;
            }
            let level = bare.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&level) && bare[level..].starts_with(' ') {
                let title = bare[level..].trim();
                ui.add_space(GAP_S);
                let r = ui.label(
                    RichText::new(title)
                        .size(heading_size(level))
                        .color(Color32::WHITE)
                        .strong(),
                );
                if scroll_to
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(title) || s == title)
                {
                    r.scroll_to_me(Some(egui::Align::TOP));
                }
                continue;
            }
            if let Some(q) = trimmed.strip_prefix('>') {
                callout(ui, q.trim());
                continue;
            }
            let indent = (bare.len() - trimmed.len()) as f32 * 6.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                let mut rest = trimmed;
                for (mark, checked) in [
                    ("- [ ] ", Some(false)),
                    ("- [x] ", Some(true)),
                    ("- [X] ", Some(true)),
                    ("- ", None),
                    ("* ", None),
                ] {
                    if let Some(r) = trimmed.strip_prefix(mark) {
                        rest = r;
                        match checked {
                            Some(mut on) => {
                                if ui.checkbox(&mut on, "").changed() {
                                    // Байт `[` галочки в тексте.
                                    toggle = Some(start + (bare.len() - trimmed.len()) + 2);
                                }
                            }
                            None => {
                                ui.label(RichText::new("•  ").color(MUTED).size(FONT_NOTE));
                            }
                        }
                        break;
                    }
                }
                if let Some((num, r)) = rest.split_once(". ")
                    && !num.is_empty()
                    && num.chars().all(|c| c.is_ascii_digit())
                    && rest.len() == trimmed.len()
                {
                    ui.label(
                        RichText::new(format!("{num}.  "))
                            .color(MUTED)
                            .size(FONT_NOTE),
                    );
                    rest = r;
                }
                for s in spans(rest) {
                    match s {
                        Span::Text { text, bold, italic } => {
                            let mut t = RichText::new(text).size(FONT_NOTE).color(TEXT);
                            if bold {
                                t = t.strong().color(Color32::WHITE);
                            }
                            if italic {
                                t = t.italics();
                            }
                            ui.label(t);
                        }
                        Span::Link { target, shown } => {
                            let resolved = self.story.resolve_link(&target);
                            let known = resolved.is_some();
                            // Без подписи у персонажа, диалога, задания видно их название, а
                            // не имя в коде.
                            let shown = match resolved {
                                Some(t) if shown == target && !matches!(t, Target::Page(_)) => {
                                    super::item_title(&self.story, &item_of_target(t))
                                }
                                _ => shown,
                            };
                            let r = ui.link(RichText::new(shown).size(FONT_NOTE).color(if known {
                                SELECT
                            } else {
                                MUTED
                            }));
                            let r = if known {
                                r
                            } else {
                                r.on_hover_text("Такой заметки ещё нет — щелчок создаст её")
                            };
                            if r.clicked() {
                                let new_tab = ui.input(|i| i.modifiers.command);
                                follow = Some((target.clone(), new_tab));
                            }
                            if r.middle_clicked() {
                                follow = Some((target, true));
                            }
                        }
                    }
                }
            });
        }
        if let Some(code) = fence {
            code_block(ui, &code);
        }
        if let Some((target, new_tab)) = follow {
            let l = pages::links(&format!("[[{target}]]")).into_iter().next();
            self.follow(&target, l.and_then(|l| l.part), new_tab);
        }
        match toggle {
            Some(b) if text.is_char_boundary(b) && b + 3 <= text.len() => {
                let now = &text[b..b + 3];
                let next = if now == "[ ]" { "[x]" } else { "[ ]" };
                text.replace_range(b..b + 3, next);
                true
            }
            _ => false,
        }
    }
}

/// Блок кода при чтении.
fn code_block(ui: &mut Ui, code: &str) {
    Frame::NONE
        .fill(RAISED)
        .corner_radius(RADIUS_M)
        .inner_margin(PAD_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(code.trim_end())
                    .monospace()
                    .size(FONT_MONO)
                    .color(TEXT_DIM),
            );
        });
}

/// Список подсказки под курсором. Щелчок — номер выбранного.
fn popup_list(ui: &Ui, popup: &Popup, at: egui::Pos2) -> Option<usize> {
    let mut chosen = None;
    egui::Area::new(Id::unique("story-page-popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(at + vec2(0.0, GAP_S))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(260.0);
                for (i, c) in popup.items.iter().enumerate() {
                    let on = i == popup.pick;
                    let r = ui
                        .horizontal(|ui| {
                            let r = ui.add(
                                egui::Button::new(RichText::new(&c.shown).color(if on {
                                    TEXT
                                } else {
                                    TEXT_DIM
                                }))
                                .frame(on),
                            );
                            ui.label(RichText::new(c.kind).color(MUTED).size(FONT_SMALL));
                            r
                        })
                        .inner;
                    if r.clicked() {
                        chosen = Some(i);
                    }
                }
                ui.label(
                    RichText::new("↑↓ — выбрать, Enter — вставить, Esc — закрыть")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            });
        });
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Story {
        Story::from_texts(reyvec_story::EXAMPLE).0
    }

    #[test]
    fn candidates_after_brackets() {
        let s = example();
        let c = candidates(&s, "куз");
        assert!(
            c.iter()
                .any(|c| c.insert == "kuznec|Кузнец Борис" && c.kind == "персонаж"),
            "{c:?}"
        );
        assert!(c.iter().any(|c| c.insert == "Кузня" && c.kind == "заметка"));
        let c = candidates(&s, "пет");
        assert_eq!(
            c[0].insert, "uchenik|Петька",
            "начинается с набранного — первым"
        );
        assert!(
            candidates(&s, "меч")
                .iter()
                .any(|c| c.insert == "mech|Меч для героя")
        );
        assert!(candidates(&s, "").len() > 5);
    }

    #[test]
    fn spans_of_a_line() {
        assert_eq!(
            spans("Это **важно** и [[kuznec|Кузнец]]."),
            vec![
                Span::Text {
                    text: "Это ".into(),
                    bold: false,
                    italic: false
                },
                Span::Text {
                    text: "важно".into(),
                    bold: true,
                    italic: false
                },
                Span::Text {
                    text: " и ".into(),
                    bold: false,
                    italic: false
                },
                Span::Link {
                    target: "kuznec".into(),
                    shown: "Кузнец".into()
                },
                Span::Text {
                    text: ".".into(),
                    bold: false,
                    italic: false
                },
            ]
        );
    }

    /// Подсветка не теряет ни буквы: раскладка — тот же текст.
    #[test]
    fn highlight_keeps_every_letter() {
        let s = example();
        for t in s.pages.values() {
            assert_eq!(highlight(t, &s).text, *t);
        }
        let t = "# A\n- [ ] b\n```\ncode\n```\n> [[нет]]";
        assert_eq!(highlight(t, &s).text, t);
    }

    /// Заметки целиком: создать, написать со ссылкой, нарисовать в обоих видах и на
    /// схемах, переименовать (файл переезжает, ссылки правятся), перейти по ссылке в никуда
    /// (заметка создаётся), переименовать персонажа (ссылка в заметке правится), удалить.
    #[test]
    fn notes_are_created_written_renamed_and_drawn() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-pages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let notes = tmp.join("story/notes");
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        assert!(!ui.problems.iter().any(|p| !p.warning), "{:?}", ui.problems);
        assert!(ui.story.pages.contains_key("Кузня"));
        // Ссылка из «Ассетов» или поиска на файл заметки открывает заметку.
        let link = crate::editor::link::Link::line(notes.join("Кузня.md"), 1);
        assert!(ui.open_link(&link));
        assert!(matches!(ui.current(), Some(Item::Page(p)) if p == "Кузня"));
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        ui.open(Item::Page("Кузня".into()), false);
        for reading in [false, true] {
            ui.page.reading = reading;
            for side in [
                super::super::Side::Links,
                super::super::Side::Outline,
                super::super::Side::Schema,
            ] {
                ui.side = side;
                frame(&mut ui);
            }
        }
        ui.wide = super::super::Wide::Map;
        frame(&mut ui);
        ui.wide = super::super::Wide::Off;
        // К заголовку из «Структуры» — в виде чтения.
        ui.page.reading = false;
        ui.scroll_to = Some("Утро".into());
        frame(&mut ui);
        assert!(ui.page.reading);

        ui.create_page(None);
        assert_eq!(ui.current(), Some(Item::Page("Без названия".into())));
        assert!(notes.join("Без названия.md").exists());
        assert!(ui.page.focus_title, "курсор — в заголовок, как в Obsidian");
        frame(&mut ui);
        ui.story.pages.insert(
            "Без названия".into(),
            "См. [[Кузня]] и [[kuznec|Кузнец Борис]].".into(),
        );
        ui.edited(&Item::Page("Без названия".into()), 0.0);
        ui.save_dirty();
        assert_eq!(
            std::fs::read_to_string(notes.join("Без названия.md")).unwrap(),
            "См. [[Кузня]] и [[kuznec|Кузнец Борис]]."
        );

        ui.rename_page("Кузня", "Старая кузня");
        assert!(!notes.join("Кузня.md").exists());
        assert!(notes.join("Старая кузня.md").exists());
        assert!(
            std::fs::read_to_string(notes.join("Без названия.md"))
                .unwrap()
                .contains("[[Старая кузня]]")
        );
        assert!(
            ui.back.contains(&Item::Page("Старая кузня".into())),
            "история переходов — на новое имя"
        );

        ui.open(Item::Page("Без названия".into()), false);
        ui.follow("Мельница", None, false);
        assert_eq!(ui.current(), Some(Item::Page("Мельница".into())));
        assert!(notes.join("Мельница.md").exists());

        ui.rename(
            reyvec_story::rename::Kind::Character,
            "kuznec",
            "kuznec_boris",
        );
        assert!(
            std::fs::read_to_string(notes.join("Без названия.md"))
                .unwrap()
                .contains("[[kuznec_boris|Кузнец Борис]]"),
            "переименование персонажа правит ссылку в заметке"
        );

        ui.delete(&Item::Page("Мельница".into()));
        assert!(!notes.join("Мельница.md").exists());
        assert!(!ui.story.pages.contains_key("Мельница"));

        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        assert!(
            !again.problems.iter().any(|p| !p.warning),
            "{:?}",
            again.problems
        );
        assert_eq!(
            again.story.pages.keys().collect::<Vec<_>>(),
            ["Без названия", "Старая кузня"]
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Подсказка после `[[`: выбранное имя вставляется с подписью и закрывающими скобками.
    #[test]
    fn typed_link_is_completed() {
        let mut ui = StoryUi::default();
        ui.story = example();
        ui.story.pages.insert("Черновик".into(), String::new());
        ui.open(Item::Page("Черновик".into()), false);
        let ctx = egui::Context::default();
        let id = Id::unique(("story-page", "Черновик"));
        let mut text = "Идёт к [[пет".to_string();
        let (at, typed) = pages::typing_link(&text, text.len()).unwrap();
        let popup = Popup {
            at,
            items: candidates(&ui.story, typed),
            pick: 0,
        };
        ui.insert_candidate(&ctx, id, &mut text, &popup, 0);
        assert_eq!(text, "Идёт к [[uchenik|Петька]]");
        assert_eq!(ui.story.pages["Черновик"], text);
        assert!(ui.dirty.contains(&Item::Page("Черновик".into())));
    }
}
