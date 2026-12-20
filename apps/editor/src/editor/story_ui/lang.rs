//! Заметка перевода в «Сюжете»: слева исходный текст (основной или другой перевод — на
//! выбор), справа перевод, который правится. Сверху — сколько переведено, «только без
//! перевода» и таблица для переводчика: выгрузить в `story/perevod/<язык>.csv`, перевести
//! на стороне (Excel, Google Таблицы, бюро переводов) и загрузить обратно.

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::{FontId, Frame, RichText, Stroke, TextEdit, Ui, vec2};
use reyvec_story::translate::{self, Report};

use super::machine::{self, Job};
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
    /// Пометки «машинный» открытого языка: (язык, ключи строк).
    marks: Option<(String, BTreeSet<String>)>,
    /// Ключ службы перевода (читается с диска при первом показе).
    key: Option<String>,
    /// Поле «вписать ключ» открыто: что набрано.
    key_edit: Option<String>,
    /// Перевод, который идёт в фоне.
    job: Option<Job>,
    /// Ошибка последнего машинного перевода.
    mt_error: Option<String>,
}

impl StoryUi {
    /// Файл таблицы для переводчика.
    fn table_path(&self, code: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(TABLES).join(format!("{code}.csv")))
    }

    fn marks_path(&self, code: &str) -> Option<PathBuf> {
        Some(
            self.dir
                .as_ref()?
                .join(TABLES)
                .join(format!("{code}.machine")),
        )
    }

    /// Пометки «машинный» языка `code` (читаются с диска, когда открыли другой язык).
    fn marks(&mut self, code: &str) -> &mut BTreeSet<String> {
        if self.lang.marks.as_ref().is_none_or(|(c, _)| c != code) {
            let m = self
                .marks_path(code)
                .map(|p| machine::load_marks(&p))
                .unwrap_or_default();
            self.lang.marks = Some((code.to_string(), m));
        }
        &mut self.lang.marks.as_mut().expect("только что заполнено").1
    }

    fn save_marks(&mut self, code: &str) {
        let marks = self.marks(code).clone();
        if let Some(p) = self.marks_path(code)
            && let Err(e) = machine::save_marks(&p, &marks)
        {
            self.out
                .push((BAD, format!("Не записать пометки перевода: {e}")).into());
        }
    }

    /// Запустить машинный перевод строк `keys` (пусто — всех без перевода).
    pub(super) fn machine_translate(&mut self, code: &str, keys: Option<Vec<String>>) {
        let key = self.lang.key.clone().unwrap_or_default();
        if key.is_empty() || self.lang.job.is_some() {
            return;
        }
        let src = self.lang.src.clone();
        let texts: Vec<(String, String)> = translate::entries(&self.story)
            .into_iter()
            .filter(|e| match &keys {
                Some(k) => k.contains(&e.key),
                None => !translate::text_in(&self.story, e, code).1,
            })
            .filter(|e| !e.text.trim().is_empty())
            .map(|e| {
                let t = translate::text_in(&self.story, &e, &src).0.to_string();
                (e.key, t)
            })
            .collect();
        if texts.is_empty() {
            return;
        }
        self.lang.mt_error = None;
        self.lang.job = Some(Job::start(key, &src, code, texts));
    }

    /// Пришёл ли ответ службы: записать переводы и пометить их «машинный».
    fn take_machine(&mut self, ui: &Ui) {
        let Some(job) = &self.lang.job else {
            return;
        };
        let Some(res) = job.poll() else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
            return;
        };
        let job = self.lang.job.take().expect("есть");
        match res {
            Ok(texts) => {
                let n = texts.len();
                let words = self.story.lang.entry(job.lang.clone()).or_default();
                for (k, t) in job.keys.iter().zip(texts) {
                    words.insert(k.clone(), t);
                }
                self.marks(&job.lang).extend(job.keys.iter().cloned());
                self.save_marks(&job.lang);
                self.edited(&super::Item::Lang(job.lang.clone()), 0.0);
                self.out
                    .push((GOOD, format!("Машинный перевод: {n} строк, проверьте их")).into());
            }
            Err(e) => self.lang.mt_error = Some(e),
        }
    }

    /// Строка машинного перевода: ключ службы, «перевести пустые», ход работы.
    fn machine_bar(&mut self, ui: &mut Ui, code: &str, missing: usize) {
        let key = self.lang.key.get_or_insert_with(machine::load_key).clone();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Машинный перевод (Google):").color(MUTED));
            if let Some(edit) = &mut self.lang.key_edit {
                ui.add(
                    crate::editor::widgets::line(edit)
                        .password(true)
                        .hint_text("ключ API Google Cloud Translation")
                        .desired_width(300.0),
                );
                if ui.button("Сохранить ключ").clicked() {
                    let k = edit.trim().to_string();
                    match machine::save_key(&k) {
                        Ok(()) => {
                            self.lang.key = Some(k);
                            self.lang.key_edit = None;
                        }
                        Err(e) => self.lang.mt_error = Some(format!("ключ не записан: {e}")),
                    }
                }
                if ui.button("Отмена").clicked() {
                    self.lang.key_edit = None;
                }
                return;
            }
            if key.is_empty() {
                if ui
                    .button("Вписать ключ…")
                    .on_hover_text(
                        "Ключ Google Cloud Translation хранится только на этом ПК, рядом с                          программой (settings/translate-key.txt), в проект не попадает.",
                    )
                    .clicked()
                {
                    self.lang.key_edit = Some(String::new());
                }
                return;
            }
            if let Some(job) = &self.lang.job {
                ui.spinner();
                ui.label(
                    RichText::new(format!("перевожу {} строк…", job.keys.len())).color(TEXT_DIM),
                );
                return;
            }
            if ui
                .add_enabled(
                    missing > 0,
                    egui::Button::new(format!("Перевести пустые ({missing})")),
                )
                .on_hover_text(
                    "Перевести машиной все строки без перевода. Они будут помечены «машинный»,                      пока их не проверят.",
                )
                .clicked()
            {
                self.machine_translate(code, None);
            }
            if ui
                .add(crate::editor::widgets::mini("ключ…"))
                .on_hover_text("Поменять ключ службы")
                .clicked()
            {
                self.lang.key_edit = Some(key.clone());
            }
        });
        if let Some(e) = &self.lang.mt_error {
            ui.label(
                RichText::new(format!("Машинный перевод не удался: {e}"))
                    .color(BAD)
                    .size(FONT_SMALL),
            );
        }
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
            .and_then(|()| crate::editor::disk::write(&path, text));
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
            crate::editor::widgets::combo("lang-src")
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
        self.take_machine(ui);
        self.table_bar(ui, code);
        self.machine_bar(ui, code, all - done);
        let mut marks = self.marks(code).clone();
        let marks_before = marks.len();
        let can_machine =
            self.lang.key.as_ref().is_some_and(|k| !k.is_empty()) && self.lang.job.is_none();
        let mut one = None;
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
                if marks.contains(&e.key) {
                    ui.label(
                        RichText::new(" машинный ")
                            .size(FONT_SMALL)
                            .color(ON_ACCENT)
                            .background_color(ACCENT),
                    )
                    .on_hover_text(
                        "Переведено службой Google и может быть неточным: проверьте смысл,                          тон героя и подстановки. Правка строки снимает пометку.",
                    );
                    if ui
                        .add(crate::editor::widgets::mini("проверено"))
                        .on_hover_text("Снять пометку «машинный»")
                        .clicked()
                    {
                        marks.remove(&e.key);
                    }
                }
                if can_machine
                    && t.trim().is_empty()
                    && ui
                        .add(crate::editor::widgets::mini("перевести"))
                        .on_hover_text("Перевести эту строку машиной")
                        .clicked()
                {
                    one = Some(e.key.clone());
                }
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
                let edited = cols[1]
                    .add(
                        TextEdit::multiline(t)
                            .id_salt(("lang", code, &e.key))
                            .font(FontId::proportional(FONT_NOTE))
                            .desired_rows(1)
                            .desired_width(f32::INFINITY)
                            .hint_text("перевод"),
                    )
                    .changed();
                if edited {
                    // Поправили руками — строка больше не «машинная».
                    marks.remove(&e.key);
                    changed = true;
                }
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
        if marks.len() != marks_before {
            *self.marks(code) = marks;
            self.save_marks(code);
        }
        if let Some(k) = one {
            self.machine_translate(code, Some(vec![k]));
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
