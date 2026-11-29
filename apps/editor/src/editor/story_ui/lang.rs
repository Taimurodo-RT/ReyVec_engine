//! Заметка перевода в «Сюжете»: слева исходный текст (основной или другой перевод — на
//! выбор), справа перевод, который правится. Сверху — сколько переведено, «только без
//! перевода» и таблица для переводчика: выгрузить в `story/perevod/<язык>.csv`, перевести
//! на стороне (Excel, Google Таблицы, бюро переводов) и загрузить обратно.

use std::path::PathBuf;

use egui::{FontId, Frame, RichText, Stroke, TextEdit, Ui, vec2};
use reyvec_story::translate::{self, Report};

use super::{
    FONT_NOTE, StoryOut, StoryUi, callout, h2, inline_title_static, lang_name, muted, title_or_id,
};
use crate::editor::theme::*;

/// Языки, которые можно добавить кнопкой «+» (код ISO 639-1).
pub(super) const LANGS: &[&str] = &[
    "en", "de", "fr", "es", "it", "pt", "pl", "uk", "be", "kk", "tr", "zh", "ja", "ko",
];

/// Папка таблиц для переводчика внутри `story/` (сюжет её не читает).
const TABLES: &str = "perevod";

/// Состояние заметки перевода.
#[derive(Default)]
pub(super) struct LangView {
    /// Язык исходного текста слева: пусто — основной.
    pub(super) src: String,
    /// Показывать только строки без перевода.
    missing: bool,
    /// Итог последней загрузки таблицы: для какого языка и что вышло.
    pub(super) report: Option<(String, Result<Report, String>)>,
}

impl StoryUi {
    /// Файл таблицы для переводчика.
    fn table_path(&self, code: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(TABLES).join(format!("{code}.csv")))
    }

    /// Записать таблицу для переводчика; `reveal` — показать её в проводнике.
    pub(super) fn export_table(&mut self, code: &str, reveal: bool) {
        let Some(path) = self.table_path(code) else {
            return;
        };
        let rel = format!("story/{TABLES}/{code}.csv");
        let text = translate::to_csv(&self.story, &self.lang.src, code);
        let res = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text));
        match res {
            Ok(()) => {
                self.out
                    .push((GOOD, format!("Таблица перевода выгружена: {rel}")).into());
                if reveal {
                    self.out.push(StoryOut::Reveal(path));
                }
            }
            Err(e) => self
                .out
                .push((BAD, format!("Не записать {rel}: {e}")).into()),
        }
    }

    /// Прочитать таблицу переводчика и записать переводы; итог виден над строками.
    pub(super) fn import_table(&mut self, code: &str) {
        let Some(path) = self.table_path(code) else {
            return;
        };
        let res = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| translate::from_csv(&t))
            .map(|rows| translate::apply(&mut self.story, &rows, &self.lang.src, code));
        if res.as_ref().is_ok_and(|r| r.updated > 0) {
            self.edited(&super::Item::Lang(code.to_string()), 0.0);
        }
        self.lang.report = Some((code.to_string(), res));
    }

    pub(super) fn lang_view(&mut self, ui: &mut Ui, code: &str) -> bool {
        let mut changed = false;
        inline_title_static(ui, &lang_name(code));
        if self.lang.src == code {
            self.lang.src.clear();
        }
        let (done, all) = translate::progress(&self.story, code);
        // Строка настроек: исходный язык, сколько готово, фильтр.
        ui.horizontal(|ui| {
            ui.label(RichText::new("Исходный текст:").color(MUTED));
            let others: Vec<String> = self
                .story
                .lang
                .keys()
                .filter(|l| *l != code)
                .cloned()
                .collect();
            let shown = |l: &str| {
                if l.is_empty() {
                    "Основной (русский)".to_string()
                } else {
                    lang_name(l)
                }
            };
            egui::ComboBox::from_id_salt("lang-src")
                .selected_text(shown(&self.lang.src))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.lang.src, String::new(), shown(""));
                    for l in others {
                        let name = shown(&l);
                        ui.selectable_value(&mut self.lang.src, l, name);
                    }
                })
                .response
                .on_hover_text(
                    "С какого языка переводить: например, на немецкий удобнее с английского. \
                     Строки, которых нет в этом языке, показываются основным текстом.",
                );
            ui.label(RichText::new(format!("→  {}", lang_name(code))).color(TEXT));
            ui.add_space(GAP_XL);
            ui.checkbox(&mut self.lang.missing, "только без перевода");
        });
        progress_bar(ui, done, all);
        self.table_bar(ui, code);
        if let Some((for_lang, report)) = &self.lang.report
            && for_lang == code
        {
            report_view(ui, report);
        }
        let src = self.lang.src.clone();
        let entries = translate::entries(&self.story);
        let mut dialog = String::new();
        let mut shown = 0;
        for e in entries {
            let has = translate::text_in(&self.story, &e, code).1;
            if self.lang.missing && has {
                continue;
            }
            shown += 1;
            if e.dialog != dialog {
                dialog = e.dialog.clone();
                let title = self
                    .story
                    .dialogs
                    .get(&dialog)
                    .map_or(dialog.clone(), |d| title_or_id(&d.title, &d.id));
                ui.add_space(GAP_M);
                h2(ui, &title);
            }
            let (who, color) =
                self.story
                    .characters
                    .get(&e.who)
                    .map_or((e.who.clone(), TEXT_DIM), |c| {
                        (
                            c.name.clone(),
                            super::parse_hex(&c.color).unwrap_or(TEXT_DIM),
                        )
                    });
            let (source, from_src) = translate::text_in(&self.story, &e, &src);
            let source = source.to_string();
            let words = self.story.lang.entry(code.to_string()).or_default();
            let t = words.entry(e.key.clone()).or_default();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&who).color(color).size(FONT_SMALL).strong());
                ui.label(
                    RichText::new(&e.key)
                        .monospace()
                        .size(FONT_SMALL)
                        .color(MUTED),
                );
                if !src.is_empty() && !from_src {
                    ui.label(
                        RichText::new(format!("нет в «{}», показан основной", lang_name(&src)))
                            .size(FONT_SMALL)
                            .color(ACCENT),
                    );
                }
            });
            let lost = !t.trim().is_empty()
                && translate::placeholders(t) != translate::placeholders(&e.text);
            ui.columns(2, |cols| {
                // Без выравнивания по ширине: иначе пробелы в строке растягиваются.
                cols[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&source).color(TEXT_DIM).size(FONT_NOTE))
                            .wrap(),
                    );
                });
                changed |= cols[1]
                    .add(
                        TextEdit::multiline(t)
                            .id_salt(("lang", code, &e.key))
                            .font(FontId::proportional(FONT_NOTE))
                            .desired_rows(1)
                            .desired_width(f32::INFINITY)
                            .hint_text("перевод"),
                    )
                    .changed();
                if lost {
                    cols[1].label(
                        RichText::new(format!(
                            "Подстановки не совпадают с основным текстом: {}",
                            translate::placeholders(&e.text)
                                .into_iter()
                                .collect::<Vec<_>>()
                                .join(" ")
                        ))
                        .size(FONT_SMALL)
                        .color(BAD),
                    );
                }
            });
        }
        if shown == 0 {
            muted(ui, "Всё переведено.");
        }
        changed
    }

    /// Кнопки таблицы для переводчика.
    fn table_bar(&mut self, ui: &mut Ui, code: &str) {
        let Some(path) = self.table_path(code) else {
            return;
        };
        let rel = format!("story/{TABLES}/{code}.csv");
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Выгрузить таблицу")
                .on_hover_text(format!(
                    "Записать {rel}: ключ, кто говорит, исходный текст и перевод. Таблицу \
                     открывают в Excel или Google Таблицах и переводят, не трогая ключи."
                ))
                .clicked()
            {
                self.export_table(code, true);
            }
            let exists = path.exists();
            if ui
                .add_enabled(exists, egui::Button::new("Загрузить таблицу"))
                .on_hover_text(format!(
                    "Прочитать {rel} и записать переводы по ключам. Пустые ячейки не стирают \
                     уже сделанный перевод."
                ))
                .on_disabled_hover_text(format!("Сначала выгрузите таблицу: {rel}"))
                .clicked()
            {
                self.import_table(code);
            }
            if exists
                && ui
                    .button("Показать файл")
                    .on_hover_text("Открыть папку с таблицей в проводнике")
                    .clicked()
            {
                self.out.push(StoryOut::Reveal(path.clone()));
            }
        });
    }
}

/// Полоска «переведено N из M».
fn progress_bar(ui: &mut Ui, done: usize, all: usize) {
    let part = if all == 0 {
        1.0
    } else {
        done as f32 / all as f32
    };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(220.0, 6.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 3, BORDER_STRONG);
        let mut fill = rect;
        fill.set_width(rect.width() * part);
        ui.painter()
            .rect_filled(fill, 3, if done == all { GOOD } else { SELECT });
        ui.label(
            RichText::new(format!("переведено {done} из {all}"))
                .color(MUTED)
                .size(FONT_SMALL),
        );
    });
}

/// Что вышло при загрузке таблицы.
fn report_view(ui: &mut Ui, report: &Result<Report, String>) {
    match report {
        Err(e) => {
            Frame::NONE
                .fill(BAD.gamma_multiply(0.12))
                .stroke(Stroke::new(LINE, BAD.gamma_multiply(0.5)))
                .corner_radius(RADIUS_M)
                .inner_margin(PAD_CARD)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("Таблица не прочиталась: {e}"))
                            .color(BAD)
                            .size(FONT_BODY),
                    );
                });
        }
        Ok(r) => {
            let mut text = format!("Загружено: записано переводов — {}.", r.updated);
            let mut list = |what: &str, keys: &[String]| {
                if !keys.is_empty() {
                    let shown: Vec<&str> = keys.iter().take(6).map(String::as_str).collect();
                    let more = if keys.len() > 6 {
                        format!(" и ещё {}", keys.len() - 6)
                    } else {
                        String::new()
                    };
                    text.push_str(&format!("\n{what}: {}{more}", shown.join(", ")));
                }
            };
            list(
                "Исходный текст поменялся после выгрузки, перечитайте",
                &r.stale,
            );
            list("Потеряны или лишние подстановки {…}", &r.placeholders);
            list(
                "Нет в сюжете (карточку удалили или переименовали)",
                &r.unknown,
            );
            callout(ui, &text);
        }
    }
}
