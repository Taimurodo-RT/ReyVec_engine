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
    }

    fn take(&mut self, t: String) {
        self.text = t.clone();
        self.written = t;
        self.error = None;
        self.edited = None;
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
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            scroll.show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (gutter, _) = ui.allocate_exact_size(
                        vec2(gutter_w, lines as f32 * row_h + 2.0 * GAP_M),
                        Sense::hover(),
                    );
                    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _w: f32| {
                        let job = highlight(buf.as_str(), &font);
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
                    let origin = out.galley_pos;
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
        }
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

/// Номер символа начала строки `line` (с 1).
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
enum Tok {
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
    "for",
    "in",
    "if",
    "else",
    "true",
    "false",
];

/// Куски текста `.rui` и их вид, по порядку и без пропусков.
fn tokens(text: &str) -> Vec<(std::ops::Range<usize>, Tok)> {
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

fn highlight(text: &str, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_owned(),
        wrap: egui::text::TextWrapping {
            max_width: f32::INFINITY,
            ..Default::default()
        },
        ..Default::default()
    };
    for (range, tok) in tokens(text) {
        job.sections.push(LayoutSection {
            leading_space: 0.0,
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
