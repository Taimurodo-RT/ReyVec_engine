//! Страница «Журнал игры» (ЛК.7): что происходило во время игры — какие сигналы подали
//! предметы и какие провода их слушают. Движок отдаёт последние сигналы в отладочном показе
//! (`SceneDebug::signals`), редактор копит их здесь, пока не нажмут «Очистить».

use egui::{RichText, Ui};
use reyvec_scene::SignalNote;

use super::wires::{action_title, signal_title};
use crate::editor::theme::*;

/// Сколько строк держать: дальше старые уходят.
const KEEP: usize = 2000;
/// Шагов логики в секунду.
const STEPS: f64 = 60.0;

/// Накопленный журнал игры.
#[derive(Default)]
pub(crate) struct GameLog {
    pub(crate) notes: Vec<SignalNote>,
    /// Последний шаг, сигналы которого уже в журнале.
    last: u64,
    /// Есть ли запись хоть раз (для подсказки на пустой странице).
    fed: bool,
    find: String,
}

impl GameLog {
    /// Добавить свежие сигналы из показа движка. Шаги пошли сначала — игру запустили
    /// заново: журнал начинается с чистого листа.
    pub(crate) fn feed(&mut self, notes: &[SignalNote]) {
        let newest = notes.iter().map(|n| n.step).max().unwrap_or(0);
        if newest < self.last {
            self.notes.clear();
            self.last = 0;
        }
        for n in notes {
            if n.step > self.last {
                self.notes.push(n.clone());
            }
        }
        self.last = self.last.max(newest);
        self.fed = true;
        if self.notes.len() > KEEP {
            let extra = self.notes.len() - KEEP;
            self.notes.drain(..extra);
        }
    }

    fn clear(&mut self) {
        self.notes.clear();
    }
}

/// Строка журнала словами: «нажата → дверь: открыть; огонёк: показать».
pub(crate) fn line_of(n: &SignalNote) -> String {
    let mut s = signal_title(n.signal).to_owned();
    if !n.wires.is_empty() {
        let to: Vec<String> = n
            .wires
            .iter()
            .map(|(who, act)| {
                let who = if who.is_empty() { "?" } else { who };
                format!("{who}: {}", action_title(*act))
            })
            .collect();
        s.push_str(" → ");
        s.push_str(&to.join("; "));
    }
    s
}

/// Подходит ли строка под поиск: имя предмета, сигнал или цель.
fn fits(find: &str, n: &SignalNote) -> bool {
    let f = find.trim().to_lowercase();
    f.is_empty() || n.who.to_lowercase().contains(&f) || line_of(n).to_lowercase().contains(&f)
}

/// Что выбрали на странице.
#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    /// Предмет по имени: показать его на «Уровне».
    Thing(String),
}

/// Нарисовать страницу. `playing` — игра идёт сейчас.
pub(crate) fn page(ui: &mut Ui, log: &mut GameLog, playing: bool) -> Option<Pick> {
    let mut pick = None;
    ui.add_space(GAP_XL);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Журнал игры").size(FONT_TITLE).color(TEXT));
        ui.add_space(GAP_L);
        let state = if playing {
            RichText::new("● идёт игра").color(GOOD)
        } else {
            RichText::new("игра остановлена").color(MUTED)
        };
        ui.label(state);
        ui.add_space(GAP_L);
        ui.add(
            crate::editor::widgets::line(&mut log.find)
                .hint_text("найти предмет, сигнал или цель")
                .desired_width(260.0),
        );
        if ui
            .add_enabled(!log.notes.is_empty(), egui::Button::new("Очистить"))
            .clicked()
        {
            log.clear();
        }
    });
    ui.add_space(GAP_S);
    ui.label(
        RichText::new(
            "Сигналы предметов по порядку: кто, когда и что подал, и куда ведут его провода. \
             Щелчок по имени — к предмету на странице «Уровень».",
        )
        .small()
        .color(TEXT_DIM),
    );
    ui.add_space(GAP_M);
    if log.notes.is_empty() {
        let hint = if playing || log.fed {
            "Сигналов пока не было: нажмите кнопку, наступите на плиту, войдите в зону."
        } else {
            "Нажмите «Играть» или «Симуляция» на странице «Уровень» — сюда пойдут сигналы \
             предметов. Журнал можно открыть и во время игры."
        };
        ui.label(RichText::new(hint).color(MUTED));
        return None;
    }
    let first = log.notes.first().map_or(0, |n| n.step);
    let rows: Vec<&SignalNote> = log
        .notes
        .iter()
        .rev()
        .filter(|n| fits(&log.find, n))
        .collect();
    egui::ScrollArea::vertical()
        .id_salt("game-log")
        .auto_shrink(false)
        .show(ui, |ui| {
            egui::Grid::new("game-log-grid")
                .num_columns(3)
                .spacing([GAP_L, GAP_S])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("время").small().color(MUTED));
                    ui.label(RichText::new("предмет").small().color(MUTED));
                    ui.label(RichText::new("что случилось").small().color(MUTED));
                    ui.end_row();
                    for n in rows {
                        let t = n.step.saturating_sub(first) as f64 / STEPS;
                        ui.label(
                            RichText::new(format!("{t:.2} с"))
                                .monospace()
                                .color(TEXT_DIM),
                        );
                        if n.who.is_empty() {
                            ui.label(RichText::new("без имени").color(MUTED));
                        } else if ui
                            .link(RichText::new(&n.who).color(SELECT))
                            .on_hover_text("Показать предмет на «Уровне»")
                            .clicked()
                        {
                            pick = Some(Pick::Thing(n.who.clone()));
                        }
                        ui.label(RichText::new(line_of(n)).color(TEXT));
                        ui.end_row();
                    }
                });
        });
    pick
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_scene::{Signal, WireAction};

    fn note(step: u64, who: &str) -> SignalNote {
        SignalNote {
            step,
            who: who.to_owned(),
            signal: Signal::Pressed,
            wires: vec![("дверь".to_owned(), WireAction::Open)],
        }
    }

    #[test]
    fn feed_keeps_new_and_restarts() {
        let mut log = GameLog::default();
        log.feed(&[note(5, "плита"), note(9, "плита")]);
        // Движок отдаёт последние 64 сигнала каждый кадр: старые не повторяются.
        log.feed(&[note(5, "плита"), note(9, "плита"), note(12, "рычаг")]);
        let steps: Vec<u64> = log.notes.iter().map(|n| n.step).collect();
        assert_eq!(steps, [5, 9, 12]);
        // Игру запустили заново: шаги с начала — журнал тоже.
        log.feed(&[note(3, "плита")]);
        assert_eq!(log.notes.len(), 1);
    }

    #[test]
    fn line_reads_as_sentence() {
        let s = line_of(&note(1, "плита"));
        assert!(s.contains(" → дверь: "), "{s}");
        assert!(fits("двер", &note(1, "плита")));
        assert!(fits("плит", &note(1, "плита")));
        assert!(!fits("лампа", &note(1, "плита")));
    }
}
