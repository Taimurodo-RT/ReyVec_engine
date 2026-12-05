//! Окно «Резервные копии» (К.5б): копии проекта по дням и «Вернуть проект к этому дню».

use std::path::{Path, PathBuf};

use egui::{Id, RichText};

use super::super::backup;
use super::super::theme::*;
use super::{Action, EditorUi, Info};

/// Состояние окна.
#[derive(Clone, Debug)]
pub(crate) struct BackupsScreen {
    project: PathBuf,
    copies: Vec<backup::Copy>,
    picked: Option<usize>,
}

impl EditorUi {
    /// Открыть окно «Резервные копии».
    pub(crate) fn open_backups(&mut self) {
        let Some(project) = self.explorer.project().map(Path::to_path_buf) else {
            return;
        };
        self.backups = Some(BackupsScreen {
            copies: backup::list(&project),
            project,
            picked: None,
        });
    }

    pub(super) fn backups_dialog(&mut self, ctx: &egui::Context, info: &Info) {
        let Some(mut s) = self.backups.take() else {
            return;
        };
        // Вернуть — только без несохранённого и не во время игры: редактор перезапустится.
        let busy = if !self.unsaved(info).is_empty() {
            Some("Сначала сохраните правки (Ctrl+Shift+S)")
        } else if info.play != super::PlayState::Edit {
            Some("Сначала остановите игру")
        } else {
            None
        };
        let mut close = false;
        let modal = egui::Modal::new(Id::unique("editor-backups")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(RichText::new("Резервные копии проекта").strong().size(18.0));
            ui.label(
                RichText::new(
                    "Редактор копирует проект раз в день при первом запуске и хранит копии двух недель. \
                     Вернуть проект к дню: нынешний вид тоже сохранится копией, потом файлы дня \
                     лягут поверх, и редактор откроется заново. Файлы, которых в копии нет, останутся.",
                )
                .color(MUTED),
            );
            ui.add_space(8.0);
            if s.copies.is_empty() {
                ui.label(RichText::new("Копий пока нет: первая появится при следующем запуске").color(MUTED));
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, c) in s.copies.iter().enumerate() {
                    let text = match c.name.split_once("-до-") {
                        Some((day, _)) => format!("{day}  (перед возвратом к копии)"),
                        None => c.name.clone(),
                    };
                    if ui.selectable_label(s.picked == Some(i), text).clicked() {
                        s.picked = Some(i);
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can = s.picked.is_some() && busy.is_none();
                let r = ui
                    .add_enabled(can, egui::Button::new("Вернуть проект к этому дню"))
                    .on_disabled_hover_text(busy.unwrap_or("Выберите день"));
                if r.clicked()
                    && let Some(c) = s.picked.and_then(|i| s.copies.get(i))
                {
                    self.actions.push(Action::RestoreBackup(c.path.clone()));
                    close = true;
                }
                if ui.button("Открыть папку копий").clicked() {
                    super::super::open_in_system(&s.project.join(backup::DIR), false);
                }
                if ui.button("Закрыть").clicked() {
                    close = true;
                }
            });
            if let Some(why) = busy {
                ui.label(RichText::new(why).small().color(MUTED));
            }
        });
        if modal.should_close() {
            close = true;
        }
        if !close {
            self.backups = Some(s);
        }
    }
}
