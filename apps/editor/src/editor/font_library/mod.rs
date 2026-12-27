//! Окно «Шрифты Google Fonts»: найти открытый шрифт, посмотреть его на своём тексте и
//! положить в проект, не выходя из редактора.
//!
//! Список шрифтов встроен в редактор ([`catalogue`]), поэтому поиск, виды и отметка
//! «есть кириллица» работают без интернета. В сеть окно ходит только по действию
//! человека ([`net`]): щелчок по шрифту — образец (урезанный шрифт только с буквами
//! текста образца, несколько килобайт), «Добавить в проект» — файлы толщин в
//! `ui/fonts`, рядом файл лицензии (`<Имя>-OFL.txt`), запись в `credits.txt` проекта
//! (его сборка игры дописывает в `CREDITS.txt`).
//!
//! Открывается из меню «Вид», из списка «Шрифт» у текста во «Интерфейсе» и из меню
//! папки `ui/fonts` в «Ассетах».

pub(crate) mod catalogue;
pub(crate) mod net;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{Color32, FontFamily, FontId, RichText, Ui, vec2};

use super::theme::*;
use catalogue::Entry;

/// Текст образца, пока человек не написал свой.
pub(crate) const SAMPLE: &str = "Съешь же ещё этих мягких французских булок, да выпей чаю.\nThe quick brown fox jumps over the lazy dog. 0123456789";

/// Где в памяти egui лежит просьба открыть окно.
fn ask_id() -> egui::Id {
    egui::Id::unique("reyvec-font-library-asked")
}

/// Попросить каркас открыть окно шрифтов в этом или следующем кадре.
pub(crate) fn ask_open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(ask_id(), true));
}

/// Просьба была: снять её.
pub(crate) fn take_ask(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(ask_id()))
        .unwrap_or(false)
}

/// Папка `ui/fonts` или файл в ней: в «Ассетах» у неё есть пункт «Шрифты Google Fonts…».
pub(crate) fn is_fonts_place(path: &Path) -> bool {
    let dir = if path.is_file() {
        path.parent()
    } else {
        Some(path)
    };
    dir.is_some_and(|d| {
        d.file_name().is_some_and(|n| n == "fonts")
            && d.parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "ui")
    })
}

/// Ответ фоновой работы.
enum Reply {
    /// Образец шрифта `family` для текста `text`.
    Preview {
        family: String,
        text: String,
        result: Result<Vec<u8>, String>,
    },
    /// Шрифт положен в проект (или нет).
    Added {
        family: String,
        result: Result<Vec<String>, String>,
    },
}

/// Образец: готов (имя семейства в egui) или ещё идёт, или не вышел.
enum Sample {
    Loading,
    Ready(String),
    Failed(String),
}

/// Окно шрифтов.
pub(crate) struct FontLibrary {
    open: bool,
    project: Option<PathBuf>,
    query: String,
    /// Вид из [`catalogue::CATEGORIES`]; `None` — все.
    category: Option<&'static str>,
    /// Только шрифты с русскими буквами (по умолчанию да: игры Романа по-русски).
    cyrillic: bool,
    /// Выбранный шрифт (семейство).
    chosen: Option<String>,
    /// Толщины, которые лягут в проект.
    weights: Vec<u16>,
    sample: String,
    size: f32,
    /// Образцы по (семейство, текст).
    samples: HashMap<(String, String), Sample>,
    /// Шрифты, которые сейчас кладутся в проект.
    adding: Vec<String>,
    /// Последнее сообщение окна: цвет и текст.
    status: Option<(Color32, String)>,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    /// Сеть: в проверках — подставная.
    get: fn(&str) -> Result<Vec<u8>, String>,
    /// Счётчик имён образцов в egui.
    added_fonts: usize,
}

impl Default for FontLibrary {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            open: false,
            project: None,
            query: String::new(),
            category: None,
            cyrillic: true,
            chosen: None,
            weights: Vec::new(),
            sample: SAMPLE.to_owned(),
            size: 28.0,
            samples: HashMap::new(),
            adding: Vec::new(),
            status: None,
            tx,
            rx,
            get: net::fetch,
            added_fonts: 0,
        }
    }
}

/// Что окно просит у каркаса.
pub(crate) enum FontAct {
    /// Строка в журнал редактора.
    Log(Color32, String),
}

impl FontLibrary {
    /// Открыть окно для проекта `project` (`None` — проект не открыт).
    pub(crate) fn open_for(&mut self, project: Option<&Path>) {
        self.open = true;
        self.project = project.map(Path::to_path_buf);
    }

    /// Подставить сеть (для проверок).
    #[cfg(test)]
    pub(crate) fn set_net(&mut self, get: fn(&str) -> Result<Vec<u8>, String>) {
        self.get = get;
    }

    /// Найденные шрифты при нынешнем поиске.
    fn found(&self) -> Vec<&'static Entry> {
        catalogue::search(catalogue::all(), &self.query, self.category, self.cyrillic)
    }

    fn entry(&self) -> Option<&'static Entry> {
        let name = self.chosen.as_deref()?;
        catalogue::all().iter().find(|e| e.family == name)
    }

    /// Выбрать шрифт и попросить его образец.
    fn choose(&mut self, entry: &Entry) {
        self.chosen = Some(entry.family.clone());
        self.weights = vec![entry.main_weight()];
        self.ask_sample(entry);
    }

    /// Образец для нынешнего текста: из памяти или запросом в фоне.
    fn ask_sample(&mut self, entry: &Entry) {
        let key = (entry.family.clone(), self.sample.clone());
        if matches!(
            self.samples.get(&key),
            Some(Sample::Ready(_) | Sample::Loading)
        ) {
            return;
        }
        self.samples.insert(key, Sample::Loading);
        let tx = self.tx.clone();
        let entry = entry.clone();
        let text = self.sample.clone();
        let get = self.get;
        std::thread::spawn(move || {
            let result = net::preview(&entry, &text, &get);
            let _ = tx.send(Reply::Preview {
                family: entry.family,
                text,
                result,
            });
        });
    }

    /// Положить шрифт в проект в фоне.
    fn add(&mut self, entry: &Entry, project: &Path) {
        if self.adding.contains(&entry.family) {
            return;
        }
        self.adding.push(entry.family.clone());
        let tx = self.tx.clone();
        let entry = entry.clone();
        let weights = self.weights.clone();
        let project = project.to_path_buf();
        let get = self.get;
        std::thread::spawn(move || {
            let result = net::install(&entry, &weights, &project, &get);
            let _ = tx.send(Reply::Added {
                family: entry.family,
                result,
            });
        });
    }

    /// Забрать ответы фоновой работы.
    fn take_replies(&mut self, ctx: &egui::Context, acts: &mut Vec<FontAct>) {
        while let Ok(reply) = self.rx.try_recv() {
            match reply {
                Reply::Preview {
                    family,
                    text,
                    result,
                } => {
                    let sample = match result {
                        Ok(bytes) => {
                            self.added_fonts += 1;
                            let name = format!("google-fonts-sample-{}", self.added_fonts);
                            ctx.add_font(egui::epaint::text::FontInsert::new(
                                &name,
                                egui::FontData::from_owned(bytes),
                                vec![egui::epaint::text::InsertFontFamily {
                                    family: FontFamily::Name(name.clone().into()),
                                    priority: egui::epaint::text::FontPriority::Highest,
                                }],
                            ));
                            Sample::Ready(name)
                        }
                        Err(e) => Sample::Failed(e),
                    };
                    self.samples.insert((family, text), sample);
                }
                Reply::Added { family, result } => {
                    self.adding.retain(|f| *f != family);
                    let line = match result {
                        Ok(files) => (
                            GOOD,
                            format!(
                                "Шрифт «{family}» в проекте: {}. Он есть в списке «Шрифт» у текста; автор и лицензия записаны в credits.txt",
                                files.join(", ")
                            ),
                        ),
                        Err(e) => (WARN, format!("Шрифт «{family}» не добавлен: {e}")),
                    };
                    self.status = Some(line.clone());
                    acts.push(FontAct::Log(line.0, line.1));
                }
            }
        }
    }

    /// Нарисовать окно, если открыто.
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Vec<FontAct> {
        let mut acts = Vec::new();
        self.take_replies(ctx, &mut acts);
        if !self.open {
            return acts;
        }
        if self.samples.values().any(|s| matches!(s, Sample::Loading)) || !self.adding.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut open = self.open;
        egui::Window::new("Шрифты Google Fonts")
            .id(egui::Id::unique("reyvec-font-library"))
            .open(&mut open)
            .default_size(vec2(820.0, 540.0))
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| self.body(ui));
        self.open = open;
        acts
    }

    fn body(&mut self, ui: &mut Ui) {
        let found = self.found();
        ui.horizontal(|ui| {
            ui.add(
                super::widgets::line(&mut self.query)
                    .hint_text("Название или автор")
                    .desired_width(220.0)
                    .id(egui::Id::unique("font-library-search")),
            );
            super::widgets::combo("font-library-kind")
                .selected_text(self.category.map_or("Все виды", catalogue::category_ru))
                .width(140.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.category.is_none(), "Все виды")
                        .clicked()
                    {
                        self.category = None;
                    }
                    for (k, ru) in catalogue::CATEGORIES {
                        if ui.selectable_label(self.category == Some(k), ru).clicked() {
                            self.category = Some(k);
                        }
                    }
                });
            ui.checkbox(&mut self.cyrillic, "Только с кириллицей")
                .on_hover_text("Шрифты, в которых есть русские буквы");
            ui.label(RichText::new(format!("{} шрифтов", found.len())).color(MUTED));
        });
        ui.separator();
        let height = ui.available_height() - 24.0;
        let mut pick = None;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(250.0);
                let row = ui.spacing().interact_size.y + 4.0;
                egui::ScrollArea::vertical()
                    .id_salt("font-library-list")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show_rows(ui, row, found.len(), |ui, range| {
                        for e in &found[range] {
                            let on = self.chosen.as_deref() == Some(e.family.as_str());
                            let mut text = RichText::new(&e.family);
                            if !e.cyrillic() {
                                text = text.color(TEXT_DIM);
                            }
                            if ui
                                .add_sized(
                                    vec2(ui.available_width(), row - 4.0),
                                    egui::Button::selectable(on, text),
                                )
                                .on_hover_text(catalogue::category_ru(&e.category))
                                .clicked()
                            {
                                pick = Some(*e);
                            }
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt("font-library-info")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.info(ui));
            });
        });
        if let Some(e) = pick {
            self.choose(e);
        }
        ui.separator();
        ui.label(
            RichText::new(format!(
                "Список встроен в редактор ({}). В сеть окно ходит только за образцом и за самим шрифтом.",
                catalogue::SNAPSHOT
            ))
            .small()
            .color(MUTED),
        );
    }

    /// Правая часть: о шрифте, образец, толщины, «Добавить в проект».
    fn info(&mut self, ui: &mut Ui) {
        let Some(e) = self.entry() else {
            ui.label(
                RichText::new("Выберите шрифт слева: здесь будет образец на вашем тексте.")
                    .color(TEXT_DIM),
            );
            return;
        };
        ui.label(RichText::new(&e.family).heading());
        ui.label(
            RichText::new(format!(
                "{} · авторы: {}",
                catalogue::category_ru(&e.category),
                e.designer
            ))
            .color(TEXT_DIM),
        );
        if e.cyrillic() {
            ui.label(RichText::new("Кириллица: есть").color(GOOD));
        } else {
            ui.label(RichText::new("Кириллицы нет: русские буквы возьмутся из Inter").color(WARN));
        }
        ui.label(
            RichText::new(format!("Лицензия: {} — можно в своих и платных играх; файл лицензии ляжет рядом со шрифтом", e.license_name()))
                .small()
                .color(MUTED),
        );
        ui.hyperlink_to("Страница шрифта на fonts.google.com", e.page());
        ui.add_space(6.0);
        ui.label("Текст образца");
        let edit = ui.add(
            egui::TextEdit::multiline(&mut self.sample)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .id(egui::Id::unique("font-library-sample")),
        );
        ui.horizontal(|ui| {
            ui.label("Размер");
            ui.add(egui::Slider::new(&mut self.size, 12.0..=72.0).integer());
            if ui.button("Показать образец").clicked() || edit.lost_focus() {
                self.ask_sample(e);
            }
        });
        let key = (e.family.clone(), self.sample.clone());
        egui::Frame::new()
            .fill(CARD)
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.samples.get(&key) {
                    Some(Sample::Ready(name)) => {
                        let family = FontFamily::Name(name.as_str().into());
                        let ready = ui
                            .ctx()
                            .fonts(|f| f.definitions().families.contains_key(&family));
                        if ready {
                            ui.label(
                                RichText::new(&self.sample)
                                    .font(FontId::new(self.size, family))
                                    .color(TEXT),
                            );
                        } else {
                            ui.spinner();
                        }
                    }
                    Some(Sample::Loading) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Загружаю образец…").color(TEXT_DIM));
                        });
                    }
                    Some(Sample::Failed(err)) => {
                        ui.label(
                            RichText::new(format!("Образец не загрузился: {err}")).color(WARN),
                        );
                    }
                    None => {
                        ui.label(RichText::new("Нажмите «Показать образец»").color(TEXT_DIM));
                    }
                }
            });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Толщины");
            for &w in &e.weights {
                let mut on = self.weights.contains(&w);
                if ui
                    .checkbox(&mut on, catalogue::weight_ru(w))
                    .on_hover_text(format!("{w}: файл {}", e.font_file(w)))
                    .changed()
                {
                    if on {
                        self.weights.push(w);
                        self.weights.sort_unstable();
                    } else {
                        self.weights.retain(|x| *x != w);
                    }
                }
            }
        });
        ui.label(
            RichText::new("Обычной хватает почти всегда; жирная нужна тексту с {b}…{/b}.")
                .small()
                .color(MUTED),
        );
        ui.add_space(6.0);
        let project = self.project.clone();
        let here = project.as_deref().is_some_and(|p| {
            p.join("ui/fonts")
                .join(e.font_file(e.main_weight()))
                .is_file()
        });
        let busy = self.adding.contains(&e.family);
        ui.horizontal(|ui| {
            let label = if here {
                "Заменить в проекте"
            } else {
                "Добавить в проект"
            };
            let button = ui.add_enabled(
                project.is_some() && !busy && !self.weights.is_empty(),
                egui::Button::new(RichText::new(label).strong()),
            );
            let button = if project.is_none() {
                button.on_disabled_hover_text("Сначала откройте проект")
            } else {
                button.on_hover_text(
                    "Файлы лягут в ui/fonts проекта, лицензия — рядом, автор — в credits.txt",
                )
            };
            if button.clicked()
                && let Some(p) = &project
            {
                self.status = None;
                self.add(e, p);
            }
            if busy {
                ui.spinner();
                ui.label(RichText::new("Скачиваю…").color(TEXT_DIM));
            } else if here {
                ui.label(RichText::new("уже в проекте").color(GOOD));
            }
        });
        if let Some((color, text)) = &self.status {
            ui.label(RichText::new(text).color(*color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Подставная сеть: образец и шрифт — Inter движка, описание — две толщины.
    fn fake(url: &str) -> Result<Vec<u8>, String> {
        if url.contains("css2") {
            Ok(b"@font-face { font-weight: 400; src: url(https://f/a.ttf) }\n@font-face { font-weight: 700; src: url(https://f/b.ttf) }".to_vec())
        } else if url.ends_with(".ttf") {
            Ok(reyvec_app::for_editor::fonts()
                .font_data
                .values()
                .next()
                .unwrap()
                .font
                .as_ref()
                .as_ref()
                .to_vec())
        } else {
            Ok("SIL OPEN FONT LICENSE Version 1.1 ".repeat(10).into_bytes())
        }
    }

    fn frame(ctx: &egui::Context, lib: &mut FontLibrary) -> Vec<FontAct> {
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            acts = lib.show(ui.ctx());
        });
        out.textures_delta.clear();
        acts
    }

    /// Окно ищет по встроенному списку, щелчок по шрифту даёт образец, «Добавить в
    /// проект» кладёт файлы и пишет строку в журнал.
    #[test]
    fn find_preview_and_add_a_font() {
        let dir = std::env::temp_dir().join(format!("reyvec-gf-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let mut lib = FontLibrary::default();
        lib.set_net(fake);
        lib.open_for(Some(&dir));
        lib.query = "pt sans".into();
        let found = lib.found();
        assert!(found.iter().any(|e| e.family == "PT Sans"));
        assert!(found.iter().all(|e| e.cyrillic()));
        let pt = found.iter().find(|e| e.family == "PT Sans").unwrap();
        lib.choose(pt);
        assert_eq!(lib.weights, vec![400]);
        // Образец приходит из фона.
        let key = ("PT Sans".to_owned(), SAMPLE.to_owned());
        for _ in 0..200 {
            frame(&ctx, &mut lib);
            if matches!(lib.samples.get(&key), Some(Sample::Ready(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(matches!(lib.samples.get(&key), Some(Sample::Ready(_))));
        frame(&ctx, &mut lib);
        lib.weights = vec![400, 700];
        lib.add(pt, &dir);
        let mut log = None;
        for _ in 0..200 {
            if let Some(FontAct::Log(c, t)) = frame(&ctx, &mut lib).pop() {
                log = Some((c, t));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let (color, text) = log.expect("нет строки в журнал");
        assert_eq!(color, GOOD, "{text}");
        assert!(dir.join("ui/fonts/PTSans.ttf").is_file());
        assert!(dir.join("ui/fonts/PTSans-Bold.ttf").is_file());
        assert!(dir.join("ui/fonts/PTSans-OFL.txt").is_file());
        assert!(
            std::fs::read_to_string(dir.join("credits.txt"))
                .unwrap()
                .contains("ParaType")
        );
        frame(&ctx, &mut lib);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fonts_place_is_ui_fonts() {
        let dir = std::env::temp_dir().join(format!("reyvec-gf-place-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui/fonts")).unwrap();
        std::fs::write(dir.join("ui/fonts/A.ttf"), b"x").unwrap();
        assert!(is_fonts_place(&dir.join("ui/fonts")));
        assert!(is_fonts_place(&dir.join("ui/fonts/A.ttf")));
        assert!(!is_fonts_place(&dir.join("ui")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
