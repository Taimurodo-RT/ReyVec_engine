//! Озвучка (Сю.22, значок-микрофон на полосе слева): все реплики, которые озвучиваются,
//! таблицей — кто, текст, файл звука, есть ли он на диске. Таблица для актёров
//! выгружается и загружается, как таблица переводов (`reyvec_story::voice`): файл
//! `story/ozvuchka/aktery.csv`. Щелчок по строке открывает диалог на этой реплике.

use egui::{RichText, Ui};
use reyvec_story::voice;

use super::*;

/// Папка таблицы актёров в `story/`.
const DIR: &str = "ozvuchka";
const TABLE: &str = "aktery.csv";
/// Как часто заново смотреть, какие файлы звука есть на диске, секунды.
const RESCAN_S: f64 = 2.0;

/// Состояние вида «Озвучка».
#[derive(Default)]
pub(super) struct VoiceView {
    /// Реплики и когда их собрали.
    lines: Vec<voice::Line>,
    at: Option<f64>,
    /// Показывать только реплики без звука.
    missing_only: bool,
    /// Итог последней загрузки таблицы.
    report: Option<Result<voice::Report, String>>,
}

impl StoryUi {
    fn voice_table_path(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(DIR).join(TABLE))
    }

    fn voice_project(&self) -> Option<PathBuf> {
        self.dir.as_ref()?.parent().map(Path::to_path_buf)
    }

    /// Собрать реплики заново (после правок и раз в пару секунд — файлы могли появиться).
    fn voice_rescan(&mut self, now: f64, force: bool) {
        if !force && self.voice.at.is_some_and(|t| now - t < RESCAN_S) {
            return;
        }
        let project = self.voice_project();
        self.voice.lines = voice::lines(&self.story, project.as_deref());
        self.voice.at = Some(now);
    }

    /// Выгрузить таблицу для актёров и показать её в проводнике.
    pub(super) fn export_voice(&mut self) {
        let Some(path) = self.voice_table_path() else {
            return;
        };
        let rel = format!("story/{DIR}/{TABLE}");
        let project = self.voice_project();
        let lines = voice::lines(&self.story, project.as_deref());
        let text = voice::to_csv(&self.story, &lines);
        let res = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| crate::editor::disk::write(&path, text));
        match res {
            Ok(()) => {
                self.out
                    .push((GOOD, format!("Таблица озвучки выгружена: {rel}")).into());
                self.out.push(StoryOut::Reveal(path));
            }
            Err(e) => self
                .out
                .push((BAD, format!("Не записать {rel}: {e}")).into()),
        }
    }

    /// Прочитать таблицу актёров: файлы звука — в настройки реплик.
    pub(super) fn import_voice(&mut self, now: f64) {
        let Some(path) = self.voice_table_path() else {
            return;
        };
        let project = self.voice_project();
        let res = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| voice::from_csv(&t))
            .map(|rows| voice::apply(&mut self.story, &rows, project.as_deref()));
        if let Ok(r) = &res {
            for d in r.dialogs.clone() {
                self.edited(&Item::Dialog(d), now);
            }
        }
        self.voice.report = Some(res);
        self.voice_rescan(now, true);
    }

    pub(super) fn voice_view(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        self.voice_rescan(now, false);
        let (done, all) = voice::progress(&self.voice.lines);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Озвучка").size(FONT_H2).color(TEXT));
            ui.add_space(GAP_L);
            muted(ui, &format!("со звуком {done} из {all}"));
        });
        ui.add_space(GAP_S);
        let mut export = false;
        let mut import = false;
        ui.horizontal(|ui| {
            export = icon_text(ui, "upload", "Выгрузить таблицу", TEXT, self.dir.is_some())
                .on_hover_text(format!(
                    "Таблица для актёров story/{DIR}/{TABLE}: ключ, кто, текст, файл, есть ли звук"
                ))
                .clicked();
            let exists = self.voice_table_path().is_some_and(|p| p.is_file());
            import = icon_text(ui, "download", "Загрузить таблицу", TEXT, exists)
                .on_hover_text("Файлы из столбца «файл» записываются в настройки реплик")
                .on_disabled_hover_text("Сначала выгрузите таблицу")
                .clicked();
            ui.add_space(GAP_L);
            ui.checkbox(&mut self.voice.missing_only, "только без звука");
        });
        if export {
            self.export_voice();
        }
        if import {
            self.import_voice(now);
        }
        match &self.voice.report {
            Some(Ok(r)) => {
                let mut text = format!("Загружено: новых файлов у реплик — {}", r.updated);
                if !r.unknown.is_empty() {
                    text.push_str(&format!(
                        "; нет таких ключей в сюжете: {}",
                        r.unknown.join(", ")
                    ));
                }
                ui.label(RichText::new(text).color(TEXT_DIM).size(FONT_SMALL));
            }
            Some(Err(e)) => {
                ui.label(
                    RichText::new(format!("Таблица не читается: {e}"))
                        .color(BAD)
                        .size(FONT_SMALL),
                );
            }
            None => {}
        }
        ui.add_space(GAP_M);
        if all == 0 {
            muted(ui, "В диалогах нет реплик.");
            return;
        }
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("story-voice")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut dialog = "";
                for l in &self.voice.lines {
                    if self.voice.missing_only && l.exists {
                        continue;
                    }
                    if l.dialog != dialog {
                        dialog = &l.dialog;
                        ui.add_space(GAP_M);
                        let title = self
                            .story
                            .dialogs
                            .get(dialog)
                            .map_or(dialog, |d| d.title.as_str());
                        caption(ui, title);
                    }
                    let who = self
                        .story
                        .characters
                        .get(&l.who)
                        .map_or(l.who.as_str(), |c| c.name.as_str());
                    let file = if l.file.is_empty() {
                        format!("ждёт {}", voice::suggested_file(&l.who, &l.key))
                    } else {
                        l.file.clone()
                    };
                    let r = ui
                        .horizontal(|ui| {
                            mark(
                                ui,
                                if l.exists { "volume-2" } else { "volume-x" },
                                if l.exists { GOOD } else { BAD },
                            );
                            ui.label(RichText::new(who).color(TEXT_DIM).strong());
                            ui.add(egui::Label::new(RichText::new(&l.text).color(TEXT)).truncate());
                        })
                        .response;
                    ui.label(
                        RichText::new(file)
                            .monospace()
                            .size(FONT_SMALL)
                            .color(MUTED),
                    );
                    let r = r
                        .interact(egui::Sense::click())
                        .on_hover_text("Открыть диалог на этой реплике");
                    if r.clicked() {
                        open = Some((l.dialog.clone(), l.node.clone()));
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
    fn voice_table_out_and_back_in_a_project() {
        let project = std::env::temp_dir().join(format!("reyvec-voice-ui-{}", std::process::id()));
        // Номер процесса Windows бывает прежним: папка прошлого прогона мешала бы счёту.
        let _ = std::fs::remove_dir_all(&project);
        let dir = project.join("story");
        std::fs::create_dir_all(&dir).unwrap();
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        ui.dir = Some(dir.clone());
        ui.wide = Wide::Voice;
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        frame(&mut ui);
        let all = ui.voice.lines.len();
        assert!(all > 0);
        assert_eq!(voice::progress(&ui.voice.lines).0, 0);
        ui.export_voice();
        let table = dir.join(DIR).join(TABLE);
        assert!(table.is_file());
        // Актёр записал первую реплику туда, куда просили.
        let first = ui.voice.lines[0].clone();
        let want = project.join(voice::suggested_file(&first.who, &first.key));
        std::fs::create_dir_all(want.parent().unwrap()).unwrap();
        std::fs::write(&want, b"ogg").unwrap();
        ui.import_voice(1.0);
        assert!(
            matches!(&ui.voice.report, Some(Ok(r)) if r.updated == 1),
            "{:?}",
            ui.voice.report
        );
        assert!(ui.dirty.contains(&Item::Dialog(first.dialog.clone())));
        assert_eq!(voice::progress(&ui.voice.lines), (1, all));
        ui.voice.missing_only = true;
        frame(&mut ui);
        std::fs::remove_dir_all(&project).ok();
    }
}
