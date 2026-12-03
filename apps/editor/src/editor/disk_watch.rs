//! Файл поменяли не отсюда — в другой вкладке редактора или в другой программе.
//!
//! Редакторы с незаписанными правками (скрипт, текст экрана) раз в секунду сверяют файл
//! на диске с тем, каким его прочитали или записали в последний раз. Своих правок нет —
//! новый текст берётся молча. Правки есть — над полем плашка: «Взять с диска» или
//! «Оставить моё»; пока не выбрали, файл не перезаписывается.

use std::path::Path;
use std::time::{Duration, Instant};

use egui::{RichText, Ui};

use super::theme::{BAD, GAP_M, TEXT};

/// Как часто заглядывать в файл.
const EVERY: Duration = Duration::from_secs(1);

/// Что выбрали на плашке.
pub(crate) enum Choice {
    /// Взять текст с диска (свои правки — прочь).
    TakeDisk(String),
    /// Оставить своё: следующая запись перезапишет файл. Текст — что сейчас на диске.
    KeepMine(String),
}

#[derive(Default)]
pub(crate) struct DiskWatch {
    /// Когда заглядывали в последний раз.
    at: Option<Instant>,
    /// Текст на диске, который разошёлся со своими правками (плашка видна).
    pub(crate) other: Option<String>,
}

impl DiskWatch {
    /// Заглянуть в файл (не чаще раза в секунду). `base` — каким файл был, когда его
    /// читали или писали отсюда, `dirty` — есть свои незаписанные правки. `Some` — файл
    /// поменяли, своих правок нет: взять этот текст.
    pub(crate) fn poll(&mut self, path: &Path, base: &str, dirty: bool) -> Option<String> {
        if self.at.is_some_and(|t| t.elapsed() < EVERY) {
            return None;
        }
        self.at = Some(Instant::now());
        self.check(path, base, dirty)
    }

    /// То же без ожидания (перед записью и в тестах).
    pub(crate) fn check(&mut self, path: &Path, base: &str, dirty: bool) -> Option<String> {
        let disk = std::fs::read_to_string(path).ok()?;
        if disk == base {
            self.other = None;
            return None;
        }
        if dirty {
            self.other = Some(disk);
            None
        } else {
            self.other = None;
            Some(disk)
        }
    }

    /// Можно ли записать файл: на диске то же, что читали или писали отсюда. Если нет —
    /// видна плашка, запись не делается.
    pub(crate) fn may_write(&mut self, path: &Path, base: &str) -> bool {
        self.check(path, base, true);
        self.other.is_none()
    }

    /// Плашка, когда файл разошёлся со своими правками.
    pub(crate) fn banner(&mut self, ui: &mut Ui, name: &str) -> Option<Choice> {
        let disk = self.other.clone()?;
        let text = format!(
            "«{name}» поменяли в другом месте (другая вкладка или программа), \
             а здесь есть незаписанные правки."
        );
        let choice = conflict_banner(ui, &text).map(|take| {
            if take {
                Choice::TakeDisk(disk)
            } else {
                Choice::KeepMine(disk)
            }
        });
        if choice.is_some() {
            self.other = None;
        }
        choice
    }
}

/// Плашка «поменяли в другом месте»: `Some(true)` — «Взять с диска», `Some(false)` —
/// «Оставить моё». Общая для всех вкладок (К.1б).
pub(crate) fn conflict_banner(ui: &mut Ui, text: &str) -> Option<bool> {
    let mut choice = None;
    egui::Frame::new()
        .fill(BAD.gamma_multiply(0.25))
        .inner_margin(GAP_M)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(TEXT));
                if ui
                    .button("Взять с диска")
                    .on_hover_text("Свои правки выбросить, показать файл, как он сейчас")
                    .clicked()
                {
                    choice = Some(true);
                }
                if ui
                    .button("Оставить моё")
                    .on_hover_text("Следующая запись перезапишет то, что поменяли там")
                    .clicked()
                {
                    choice = Some(false);
                }
            });
        });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_on_disk_is_taken_or_held_back() {
        let dir = std::env::temp_dir().join(format!("reyvec-disk-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.luau");
        std::fs::write(&file, "old").unwrap();
        let mut w = DiskWatch::default();
        assert_eq!(w.check(&file, "old", false), None, "ничего не менялось");
        std::fs::write(&file, "new").unwrap();
        assert_eq!(w.check(&file, "old", false).as_deref(), Some("new"));
        assert_eq!(w.check(&file, "old", true), None, "свои правки не трогаем");
        assert_eq!(w.other.as_deref(), Some("new"), "видна плашка");
        assert!(!w.may_write(&file, "old"), "молча не перезаписываем");
        assert!(
            w.may_write(&file, "new"),
            "после «Оставить моё» база — текст с диска"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
