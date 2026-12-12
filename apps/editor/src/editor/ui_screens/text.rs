//! Текстовый режим «Интерфейса» (И.11о): файл `.rui` текстом с подсветкой и номерами
//! строк, рядом — экран по этому тексту.
//!
//! Правка проверяется, пока пишут: через [`CHECK_AFTER`] после последней буквы текст
//! разбирается в памяти. Разобрался — файл записывается (как правки мышью в визуальном
//! режиме, их и так видно сразу) и экран рядом обновляется; нет — строка с ошибкой
//! подсвечена, текст ошибки внизу, файл не тронут.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::text::{CCursor, LayoutJob, LayoutSection, TextFormat};
use egui::{Color32, FontId, Frame, Margin, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::quick::{self, Did, Quick, Value};
use crate::editor::theme::*;

/// Через сколько после последней буквы проверять и записывать.
pub(crate) const CHECK_AFTER: Duration = Duration::from_millis(400);
/// Размер шрифта текста.
const FONT: f32 = 14.0;

/// Файл `.rui`, открытый текстом.
pub(crate) struct RuiText {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    /// Текст, каким он записан в файле (или прочитан из него).
    pub(crate) written: String,
    /// Когда набрана последняя буква (пока правка не проверена).
    edited: Option<Instant>,
    /// Ошибка разбора: строка (с 1, `0` — без места) и текст.
    pub(crate) error: Option<(u32, String)>,
    /// Показать строку (с 1): прокрутить к ней и поставить туда курсор.
    jump: Option<u32>,
    /// Файл поменяли не отсюда, а здесь незаписанный текст (плашка).
    pub(crate) disk: crate::editor::disk_watch::DiskWatch,
    /// Открытая быстрая панель (И.14б).
    pub(crate) quick: Option<Quick>,
    /// Слово под мышью для подсказки (раунд 6, п. 4): где оно и с какого времени.
    pub(crate) sign: Option<(std::ops::Range<usize>, Instant)>,
    /// Ctrl+щелчок по пути в `head` (раунд 9): этот файл открыть, а нет — создать.
    /// `true` — путь из `theme(…)`, `false` — из `styles(…)`.
    pub(crate) follow: Option<(String, bool)>,
}

impl RuiText {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Не прочитать {}: {e}", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            written: text.clone(),
            text,
            edited: None,
            error: None,
            jump: None,
            disk: Default::default(),
            quick: None,
            sign: None,
            follow: None,
        })
    }

    /// Правку пора проверить: после последней буквы прошло [`CHECK_AFTER`].
    pub(crate) fn due(&self) -> bool {
        self.edited.is_some_and(|t| t.elapsed() >= CHECK_AFTER)
    }

    /// Правка проверена (записана или с ошибкой).
    pub(crate) fn checked(&mut self) {
        self.edited = None;
    }

    /// Есть набранное, но ещё не записанное.
    pub(crate) fn dirty(&self) -> bool {
        self.text != self.written
    }

    /// Файл поменялся не отсюда: взять его текст, если своих незаписанных правок нет,
    /// а если есть — показать плашку (раз в секунду).
    pub(crate) fn follow_file(&mut self) {
        let dirty = self.dirty();
        if let Some(t) = self.disk.poll(&self.path, &self.written, dirty) {
            self.take(t);
        }
        self.mine_on_disk();
    }

    /// На диске уже ровно наш текст (его только что записала эта же вкладка, а
    /// «записано» ещё не отмечено): это не чужая правка, плашка не нужна.
    pub(crate) fn mine_on_disk(&mut self) {
        if self.disk.other.as_ref() == Some(&self.text) {
            self.written = self.text.clone();
            self.disk.other = None;
        }
    }

    fn take(&mut self, t: String) {
        self.text = t.clone();
        self.written = t;
        self.error = None;
        self.edited = None;
        self.quick = None;
    }

    /// Плашка «поменяли в другом месте» над текстом; ответ — сколько места она заняла.
    pub(crate) fn disk_banner(&mut self, ui: &mut Ui) {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match self.disk.banner(ui, &name) {
            Some(crate::editor::disk_watch::Choice::TakeDisk(t)) => self.take(t),
            Some(crate::editor::disk_watch::Choice::KeepMine(t)) => {
                self.written = t;
                // Своё запишется при следующей проверке.
                self.edited = Some(Instant::now());
            }
            None => {}
        }
    }

    /// Показать строку `line` (с 1).
    pub(crate) fn go_line(&mut self, line: u32) {
        self.jump = Some(line);
    }

    fn id(&self) -> egui::Id {
        egui::Id::unique(("rui-text", self.path.clone()))
    }

    /// Поле текста в `rect`: номера строк слева, подсветка, строка ошибки.
    pub(crate) fn draw(&mut self, ui: &mut Ui, rect: Rect) {
        let id = self.id();
        let font = FontId::monospace(FONT);
        let row_h = ui.fonts_mut(|f| f.row_height(&font));
        let lines = self.text.lines().count().max(1) + usize::from(self.text.ends_with('\n'));
        let digits = lines.to_string().len().max(2) as f32;
        let gutter_w = digits * FONT * 0.62 + 2.0 * GAP_M;
        let status_h = 26.0;
        let body = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - status_h));
        let status = Rect::from_min_max(pos2(rect.left(), body.bottom()), rect.max);
        ui.painter().rect_filled(rect, 0, BG);
        let mut scroll = egui::ScrollArea::both()
            .id_salt(("rui-text-scroll", self.path.clone()))
            .auto_shrink(false);
        let jump = self.jump.take();
        if let Some(line) = jump {
            let y = (line.saturating_sub(1) as f32 * row_h - body.height() / 2.0).max(0.0);
            scroll = scroll.vertical_scroll_offset(y);
        }
        let bad = self.error.as_ref().map_or(0, |(l, _)| *l);
        let mut changed = false;
        let swatch_w = row_h * quick::SWATCH;
        // Ctrl+Пробел на значении — быстрая панель (забрать клавишу до поля текста).
        let ctrl_space = ui.ctx().memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Space));
        let ctrl = ui.input(|i| i.modifiers.command);
        // Подсказка после точки (И.14е3): стрелки выбирают, Enter или Tab вставляет —
        // клавиши забираются до поля текста.
        let mut hint_pick = false;
        if let Some(q) = self.quick.as_mut()
            && let Value::Hint(prefix, chosen) = &mut q.value
            && ui.ctx().memory(|m| m.has_focus(id))
        {
            let n = super::quick_more::hints_for(prefix).len();
            let none = egui::Modifiers::NONE;
            ui.input_mut(|i| {
                if i.consume_key(none, egui::Key::ArrowDown) {
                    *chosen = (*chosen + 1).min(n.saturating_sub(1));
                }
                if i.consume_key(none, egui::Key::ArrowUp) {
                    *chosen = chosen.saturating_sub(1);
                }
                if i.consume_key(none, egui::Key::Enter) || i.consume_key(none, egui::Key::Tab) {
                    hint_pick = true;
                }
            });
        }
        let mut open: Option<(std::ops::Range<usize>, Value, egui::Pos2)> = None;
        let mut hint: Option<(std::ops::Range<usize>, Value, egui::Pos2)> = None;
        let mut sign: Option<(std::ops::Range<usize>, super::signs::Sign, Rect)> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            scroll.show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (gutter, _) = ui.allocate_exact_size(
                        vec2(gutter_w, lines as f32 * row_h + 2.0 * GAP_M),
                        Sense::hover(),
                    );
                    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _w: f32| {
                        let job = highlight(buf.as_str(), &font, swatch_w);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let out = egui::TextEdit::multiline(&mut self.text)
                        .id(id)
                        .code_editor()
                        .frame(Frame::NONE)
                        .margin(Margin::symmetric(GAP_M as i8, GAP_M as i8))
                        .desired_width(f32::INFINITY)
                        .desired_rows(lines.max(20))
                        .layouter(&mut layouter)
                        .show(ui);
                    changed = out.response.changed();
                    // Набрали точку после блока или модификатора — подсказка.
                    if changed && let Some(c) = out.cursor_range {
                        let ci = c.primary.index.0;
                        let byte = self
                            .text
                            .char_indices()
                            .nth(ci)
                            .map_or(self.text.len(), |(b, _)| b);
                        if let Some(r) = super::quick_more::hint_at(&self.text, byte) {
                            let prefix = self.text[r.clone()].to_owned();
                            let glyph = out
                                .galley
                                .pos_from_cursor(CCursor::new(ci))
                                .translate(out.galley_pos.to_vec2());
                            hint = Some((r, Value::Hint(prefix, 0), quick::below(glyph)));
                        }
                    }
                    let origin = out.galley_pos;
                    let at_char = |ci: usize| {
                        out.galley
                            .pos_from_cursor(CCursor::new(ci))
                            .translate(origin.to_vec2())
                    };
                    // Квадратик перед каждым цветом: щелчок — панель цвета.
                    for (r, tok) in tokens(&self.text) {
                        let Some(c) = (tok == Tok::Color)
                            .then(|| quick::color_of(&self.text[r.clone()]))
                            .flatten()
                        else {
                            continue;
                        };
                        let glyph = at_char(self.text[..r.start].chars().count());
                        let sq = Rect::from_min_max(
                            pos2(glyph.left() - swatch_w + 3.0, glyph.top() + 3.0),
                            pos2(glyph.left() - 3.0, glyph.bottom() - 3.0),
                        );
                        let hit = ui.interact(sq, id.with(("swatch", r.start)), Sense::click());
                        let label = format!("Цвет {}", &self.text[r.clone()]);
                        hit.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                        });
                        let p = ui.painter();
                        p.rect_filled(sq, 2, c);
                        p.rect_stroke(
                            sq,
                            2,
                            Stroke::new(LINE, if hit.hovered() { ACCENT } else { BORDER }),
                            egui::StrokeKind::Outside,
                        );
                        if hit.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if hit.clicked() {
                            open = Some((r, Value::Color(c), quick::below(sq)));
                        }
                    }
                    // Слово под мышью — подсказка «как пишется».
                    if let Some(pos) = out.response.hover_pos() {
                        let c = out.galley.cursor_from_pos(pos - origin);
                        let byte = self
                            .text
                            .char_indices()
                            .nth(c.index.0)
                            .map_or(self.text.len(), |(b, _)| b);
                        // Курсор встаёт и за половиной буквы: проверить и букву левее.
                        let found = super::signs::sign_at(&self.text, byte).or_else(|| {
                            let prev = self.text[..byte].char_indices().last()?.0;
                            super::signs::sign_at(&self.text, prev)
                        });
                        if let Some((r, s)) = found {
                            let a = at_char(self.text[..r.start].chars().count());
                            let b = at_char(self.text[..r.end].chars().count());
                            let word = Rect::from_min_max(a.min, pos2(b.left(), a.bottom()));
                            if word.contains(pos) {
                                sign = Some((r, s, word));
                            }
                        }
                    }
                    // С Ctrl над путём в head — рука: щелчок откроет файл.
                    if ctrl && let Some(pos) = out.response.hover_pos() {
                        let c = out.galley.cursor_from_pos(pos - origin);
                        let byte = self
                            .text
                            .char_indices()
                            .nth(c.index.0)
                            .map_or(self.text.len(), |(b, _)| b);
                        if let Some((r, _)) = head_file_at(&self.text, byte) {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            let a = at_char(self.text[..r.start].chars().count());
                            let b = at_char(self.text[..r.end].chars().count());
                            ui.painter().hline(
                                a.left()..=b.left(),
                                a.bottom() - 1.0,
                                Stroke::new(1.0, ACCENT),
                            );
                        }
                    }
                    // Ctrl+щелчок или Ctrl+Пробел на значении.
                    if (out.response.clicked() && ctrl || ctrl_space)
                        && let Some(c) = out.cursor_range
                    {
                        let ci = c.primary.index.0;
                        let byte = self
                            .text
                            .char_indices()
                            .nth(ci)
                            .map_or(self.text.len(), |(b, _)| b);
                        if let Some((r, path)) = head_file_at(&self.text, byte) {
                            let theme = head_is_theme(&self.text, r.start);
                            self.follow = Some((path, theme));
                        } else if let Some((r, mut v)) = quick::value_at(&self.text, byte) {
                            quick::fill(&mut v, &self.path, &self.text);
                            let glyph = at_char(self.text[..r.start].chars().count());
                            open = Some((r, v, quick::below(glyph)));
                        }
                    }
                    let p = ui.painter();
                    for n in 1..=lines {
                        let y = origin.y + (n - 1) as f32 * row_h;
                        let color = if n as u32 == bad { BAD } else { MUTED };
                        if n as u32 == bad {
                            p.rect_filled(
                                Rect::from_min_max(
                                    pos2(gutter.left(), y),
                                    pos2(out.response.rect.right(), y + row_h),
                                ),
                                0,
                                BAD.gamma_multiply(0.12),
                            );
                        }
                        p.text(
                            pos2(gutter.right() - GAP_M, y),
                            egui::Align2::RIGHT_TOP,
                            n.to_string(),
                            font.clone(),
                            color,
                        );
                    }
                    p.vline(
                        gutter.right() - 1.0,
                        gutter.y_range(),
                        Stroke::new(LINE, BORDER),
                    );
                    // Курсор — в начало показанной строки.
                    if let Some(line) = jump {
                        let at = line_chars(&self.text, line);
                        let mut state = out.state.clone();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(CCursor::new(at))));
                        state.store(ui.ctx(), id);
                    }
                });
            });
        });
        if changed {
            self.edited = Some(Instant::now());
            // Текст набрали руками: место значения могло уехать.
            self.quick = None;
        }
        if let Some(h) = hint {
            open = Some(h);
        }
        if let Some((range, value, at)) = open {
            self.quick = Some(Quick {
                range,
                value,
                at,
                opened: ui.ctx().cumulative_pass_nr(),
            });
        }
        if hint_pick {
            self.insert_hint(ui);
        }
        self.quick_panel(ui);
        self.sign_card(ui, sign);
        if self.edited.is_some() {
            ui.ctx().request_repaint_after(CHECK_AFTER);
        }
        // Строка внизу: ошибка (щелчок — к её строке) или что с файлом.
        ui.painter().rect_filled(status, 0, PANEL);
        ui.painter().hline(
            status.x_range(),
            status.top() + 0.5,
            Stroke::new(LINE, BORDER),
        );
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (text, color) = match &self.error {
            Some((_, e)) => (format!("Не записано, ошибка: {e}"), BAD),
            None if self.dirty() => (format!("{name}: проверяю…"), TEXT_DIM),
            None => (format!("{name}: записано"), TEXT_DIM),
        };
        let r = ui.put(
            status.shrink2(vec2(GAP_M, 2.0)),
            egui::Label::new(RichText::new(text).small().color(color))
                .truncate()
                .sense(Sense::click()),
        );
        if r.clicked()
            && let Some((line, _)) = &self.error
            && *line > 0
        {
            self.jump = Some(*line);
        }
    }
}

impl RuiText {
    /// Карточка подсказки у слова под мышью: после [`super::signs::SIGN_AFTER`] или сразу с
    /// Alt; не поверх открытой быстрой панели.
    fn sign_card(
        &mut self,
        ui: &Ui,
        sign: Option<(std::ops::Range<usize>, super::signs::Sign, Rect)>,
    ) {
        let Some((range, s, word)) = sign else {
            self.sign = None;
            return;
        };
        let since = match &self.sign {
            Some((r, t)) if *r == range => *t,
            _ => {
                let now = Instant::now();
                self.sign = Some((range, now));
                now
            }
        };
        let alt = ui.input(|i| i.modifiers.alt);
        let wait = super::signs::SIGN_AFTER.saturating_sub(since.elapsed());
        if self.quick.is_some() || ui.ctx().dragged_id().is_some() {
            return;
        }
        if !alt && !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
            return;
        }
        egui::Area::new(self.id().with("sign"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(word.left(), word.bottom() + 4.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(
                        RichText::new(s.head)
                            .font(FontId::monospace(FONT - 1.0))
                            .color(Color32::from_rgb(97, 175, 239)),
                    );
                    if !s.about.is_empty() {
                        ui.label(RichText::new(s.about).color(TEXT_DIM));
                    }
                });
            });
    }
}

impl RuiText {
    /// Быстрая панель у текста: правка в ней сразу меняет значение в тексте.
    fn quick_panel(&mut self, ui: &Ui) {
        let Some(q) = self.quick.as_mut() else {
            return;
        };
        let fits = q.range.end <= self.text.len()
            && self.text.is_char_boundary(q.range.start)
            && self.text.is_char_boundary(q.range.end);
        if !fits {
            self.quick = None;
            return;
        }
        match q.show(ui) {
            Did::Nothing => {}
            Did::Close => self.quick = None,
            Did::Pick => self.insert_hint(ui),
            Did::Changed => {
                let new = quick::write(&q.value);
                self.text.replace_range(q.range.clone(), &new);
                q.range.end = q.range.start + new.len();
                self.edited = Some(Instant::now());
            }
        }
    }
}

impl RuiText {
    /// Вставить выбранный в подсказке модификатор вместо набранного начала; курсор — в
    /// его скобки.
    fn insert_hint(&mut self, ui: &Ui) {
        let Some(q) = self.quick.take() else {
            return;
        };
        let Value::Hint(prefix, chosen) = &q.value else {
            self.quick = Some(q);
            return;
        };
        let Some((name, _)) = super::quick_more::hints_for(prefix).get(*chosen).copied() else {
            return;
        };
        let (text, back) = super::quick_more::hint_insert(name);
        if q.range.end > self.text.len() {
            return;
        }
        self.text.replace_range(q.range.clone(), &text);
        let at = self.text[..q.range.start].chars().count() + back;
        let id = self.id();
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(CCursor::new(at))));
        state.store(ui.ctx(), id);
        self.edited = Some(Instant::now());
    }
}

/// Номер символа начала строки `line` (с 1).
/// Путь к файлу в `head` под местом `at` (байт): `theme("themes/base")`,
/// `styles("styles/hud")`. Ответ — где он в тексте (без кавычек) и сам путь.
pub(crate) fn head_file_at(text: &str, at: usize) -> Option<(std::ops::Range<usize>, String)> {
    let mut from = 0;
    let (start, end) = loop {
        let i = from + text[from..].find("head")?;
        from = i + 4;
        let line = &text[text[..i].rfind('\n').map_or(0, |n| n + 1)..i];
        let word_start = i == 0 || !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let rest = text[i + 4..].trim_start();
        if word_start && !line.contains("//") && rest.starts_with('{') {
            let open = text.len() - rest.len();
            break (open, open + text[open..].find('}')?);
        }
    };
    if at < start || at > end {
        return None;
    }
    let body = &text[start..end];
    for kw in ["theme", "styles"] {
        let mut k = 0;
        while let Some(j) = body[k..].find(kw) {
            let j = k + j;
            k = j + kw.len();
            let after = body[k..].trim_start();
            let Some(after) = after.strip_prefix('(') else {
                continue;
            };
            let after = after.trim_start();
            let Some(inner) = after.strip_prefix('"') else {
                continue;
            };
            let Some(len) = inner.find('"') else {
                continue;
            };
            let s = start + (body.len() - inner.len());
            let range = s..s + len;
            // Щелчок по кавычкам тоже считается.
            if at + 1 >= range.start && at <= range.end + 1 {
                return Some((range.clone(), text[range].to_owned()));
            }
        }
    }
    None
}

/// Путь в `head`, начатый на байте `start`, — из `theme(…)`, а не из `styles(…)`.
pub(crate) fn head_is_theme(text: &str, start: usize) -> bool {
    text[..start]
        .trim_end_matches(['"', '(', ' ', '\t'])
        .ends_with("theme")
}

/// Файл для пути из `head` в папке экрана `dir`: какой есть на диске, а если его нет —
/// какой создать. Путь без окончания у новой темы получает `.ruit`, у новых стилей —
/// `.ruis` (а не `.rui` экрана). `None` — тема с полки движка (`system:`).
pub(crate) fn head_target(dir: &Path, path: &str, theme: bool) -> Option<PathBuf> {
    let file = reyvec_ui::head_file(dir, path)?;
    let written = Path::new(path)
        .extension()
        .is_some_and(|e| ["rui", "ruit", "ruis"].iter().any(|x| e == *x));
    if file.exists() || written {
        return Some(file);
    }
    Some(file.with_extension(if theme { "ruit" } else { "ruis" }))
}

/// Новый файл для пути из `head`, которого ещё нет: тема — пустая тема с именем файла,
/// стили — только заголовок.
pub(crate) fn new_head_file(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let in_themes = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n.to_string_lossy() == "themes");
    if in_themes || path.extension().is_some_and(|e| e == "ruit") {
        let name: String = stem
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let name = match name.chars().next() {
            Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string() + &name[1..],
            _ => "Main".to_owned(),
        };
        format!(
            "// Тема «{name}»: переменные, которые стили и экраны читают как var(имя).\n\ntheme {name} {{\n    accent = #F5A54A\n    text   = #E8ECF2\n}}\n"
        )
    } else {
        crate::editor::project_files::NEW_STYLES.to_owned()
    }
}

fn line_chars(text: &str, line: u32) -> usize {
    if line <= 1 {
        return 0;
    }
    let byte = text
        .match_indices('\n')
        .nth(line as usize - 2)
        .map_or(text.len(), |(i, _)| i + 1);
    text[..byte].chars().count()
}

/// Вид куска текста `.rui`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tok {
    Plain,
    Comment,
    Text,
    Number,
    Color,
    /// `screen`, `style`, `theme`, `for`, `if`…
    Word,
    /// Вид блока: `Button`, `Column`.
    Kind,
    /// Модификатор: `.padding`.
    Modifier,
}

const WORDS: &[&str] = &[
    "screen",
    "overlay",
    "style",
    "styles",
    "theme",
    "animation",
    "vars",
    "layer",
    "piece",
    "head",
    "for",
    "in",
    "if",
    "else",
    "true",
    "false",
];

/// Куски текста `.rui` и их вид, по порядку и без пропусков.
pub(super) fn tokens(text: &str) -> Vec<(std::ops::Range<usize>, Tok)> {
    let b = text.as_bytes();
    let mut out: Vec<(std::ops::Range<usize>, Tok)> = Vec::new();
    let mut push = |r: std::ops::Range<usize>, t: Tok| {
        if let Some((last, lt)) = out.last_mut()
            && *lt == t
            && last.end == r.start
        {
            last.end = r.end;
            return;
        }
        out.push((r, t));
    };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let tok = if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            Tok::Comment
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            Tok::Text
        } else if c == b'#' {
            i += 1;
            while i < b.len() && b[i].is_ascii_alphanumeric() {
                i += 1;
            }
            Tok::Color
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || b[i] == b'%') {
                i += 1;
            }
            Tok::Number
        } else if c == b'.' && b.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic()) {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            Tok::Modifier
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let w = &text[start..i];
            if WORDS.contains(&w) {
                Tok::Word
            } else if c.is_ascii_uppercase() {
                Tok::Kind
            } else {
                Tok::Plain
            }
        } else {
            // Остальное (в том числе буквы не ASCII) — по одному символу.
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            Tok::Plain
        };
        push(start..i, tok);
    }
    out
}

fn color_of(t: Tok) -> Color32 {
    match t {
        Tok::Plain => TEXT,
        Tok::Comment => MUTED,
        Tok::Text => Color32::from_rgb(152, 195, 121),
        Tok::Number | Tok::Color => Color32::from_rgb(209, 154, 102),
        Tok::Word => Color32::from_rgb(198, 120, 221),
        Tok::Kind => Color32::from_rgb(97, 175, 239),
        Tok::Modifier => Color32::from_rgb(86, 182, 194),
    }
}

/// Подсветка; перед верным цветом место шириной `swatch` под квадратик.
fn highlight(text: &str, font: &FontId, swatch: f32) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_owned(),
        wrap: egui::text::TextWrapping {
            max_width: f32::INFINITY,
            ..Default::default()
        },
        ..Default::default()
    };
    for (range, tok) in tokens(text) {
        let swatched = tok == Tok::Color && quick::color_of(&text[range.clone()]).is_some();
        job.sections.push(LayoutSection {
            leading_space: if swatched { swatch } else { 0.0 },
            byte_range: egui::text::ByteIndex(range.start)..egui::text::ByteIndex(range.end),
            format: TextFormat::simple(font.clone(), color_of(tok)),
        });
    }
    job
}

/// Строка и текст ошибки разбора `.rui` (строка `0` — без места или в другом файле).
pub(crate) fn error_line(e: &reyvec_ui::UiError) -> u32 {
    match e {
        reyvec_ui::UiError::Syntax { pos, .. } | reyvec_ui::UiError::Meaning { pos, .. }
            if pos.file == 0 =>
        {
            pos.line
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ложная плашка с ПК Романа: вкладка записала свой же текст, перечиталась и
    /// заглянула в файл раньше, чем отметила «записано», — это не чужая правка.
    #[test]
    fn own_write_is_not_a_change_from_elsewhere() {
        let dir = std::env::temp_dir().join(format!("reyvec-rui-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rui");
        std::fs::write(&file, "old").unwrap();
        let mut t = RuiText::open(&file).unwrap();
        t.text = "new".into();
        std::fs::write(&file, "new").unwrap();
        t.disk.check(&file, &t.written, t.dirty());
        assert!(t.disk.other.is_some(), "так плашка и появлялась");
        t.mine_on_disk();
        assert!(t.disk.other.is_none() && !t.dirty());
        // Чужая правка по-прежнему видна.
        t.text = "mine".into();
        std::fs::write(&file, "theirs").unwrap();
        t.follow_file();
        assert_eq!(t.disk.other.as_deref(), Some("theirs"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ctrl+щелчок по пути в head (раунд 9): путь находится внутри кавычек, вне head —
    /// нет; для нового файла есть заготовка, которая читается.
    #[test]
    fn head_paths_are_found_under_the_click() {
        let src = "// head { theme(\"x\") }\nhead {\n    theme(\"themes/base\")\n    styles( \"styles/hud\" )\n}\nscreen Main { Text(\"themes/base\") }\n";
        let at = |needle: &str, nth: usize| src.match_indices(needle).nth(nth).unwrap().0 + 2;
        assert_eq!(
            head_file_at(src, at("themes/base", 0)).map(|x| x.1),
            Some("themes/base".to_owned())
        );
        let (r, p) = head_file_at(src, at("styles/hud", 0)).unwrap();
        assert!(!head_is_theme(src, r.start));
        let (rt, _) = head_file_at(src, at("themes/base", 0)).unwrap();
        assert!(head_is_theme(src, rt.start));
        assert_eq!((&src[r], p.as_str()), ("styles/hud", "styles/hud"));
        assert_eq!(
            head_file_at(src, at("themes/base", 1)),
            None,
            "это экран, не head"
        );
        assert_eq!(head_file_at(src, at("\"x\"", 0)), None, "закомментировано");
        assert_eq!(head_file_at(src, at("screen", 0)), None);
        let theme = new_head_file(Path::new("/p/ui/themes/forest.rui"));
        assert!(theme.contains("theme Forest {"), "{theme}");
        let dir = std::env::temp_dir().join(format!("reyvec-head-new-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::create_dir_all(dir.join("styles")).unwrap();
        // Новые файлы — со своими окончаниями (Роман 2026-12-11: «файлы темы и стилей не
        // имеют расширений при создании»): тема `.ruit`, стили `.ruis`.
        let t = head_target(&dir, "themes/forest", true).unwrap();
        let s = head_target(&dir, "styles/new", false).unwrap();
        assert_eq!(t, dir.join("themes/forest.ruit"));
        assert_eq!(s, dir.join("styles/new.ruis"));
        assert_eq!(
            head_target(&dir, "styles/own.rui", false).unwrap(),
            dir.join("styles/own.rui"),
            "окончание написано — как есть"
        );
        assert_eq!(head_target(&dir, "system:forge", true), None);
        std::fs::write(&t, new_head_file(&t)).unwrap();
        std::fs::write(&s, new_head_file(&s)).unwrap();
        std::fs::write(dir.join("styles/old.rui"), "").unwrap();
        assert_eq!(
            head_target(&dir, "styles/old", false).unwrap(),
            dir.join("styles/old.rui"),
            "старый файл .rui находится"
        );
        std::fs::write(
            dir.join("a.rui"),
            "head { theme(\"themes/forest\") styles(\"styles/new\") }\nscreen Main { Text(\"a\").color(var(accent)) }\n",
        )
        .unwrap();
        let screen = reyvec_ui::UiScreen::load(&dir, "a.rui");
        assert!(screen.is_ok(), "{:?}", screen.err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rui_text_is_coloured_without_gaps() {
        let src = "screen Main {\n    Button(\"Играть\") { open(Settings) } // туда\n        .padding(12) .background(#FF8800)\n}\n";
        let t = tokens(src);
        // Куски идут подряд и покрывают весь текст.
        let mut at = 0;
        for (r, _) in &t {
            assert_eq!(r.start, at);
            at = r.end;
        }
        assert_eq!(at, src.len());
        let kind_of = |s: &str| {
            let i = src.find(s).unwrap();
            t.iter().find(|(r, _)| r.contains(&i)).unwrap().1
        };
        assert_eq!(kind_of("screen"), Tok::Word);
        assert_eq!(kind_of("Button"), Tok::Kind);
        assert_eq!(kind_of("\"Играть\""), Tok::Text);
        assert_eq!(kind_of("// туда"), Tok::Comment);
        assert_eq!(kind_of(".padding"), Tok::Modifier);
        assert_eq!(kind_of("12"), Tok::Number);
        assert_eq!(kind_of("#FF8800"), Tok::Color);
        assert_eq!(line_chars(src, 2), 14);
    }
}
