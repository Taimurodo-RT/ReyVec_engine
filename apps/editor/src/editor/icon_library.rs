//! Библиотека значков (Зн.3): большое окно «как на сайте». Слева наборы и
//! категории, в середине крупная сетка с ползунком размера, справа выбранный
//! значок в нескольких толщинах, его имя, слова, категории и лицензия.
//!
//! Открывается из окна выбора значка («Библиотека значков…»), из меню «Вид» и из
//! «Ассетов» (меню папки `ui/icons` и её файлов). «Вставить в блок» ставит значок
//! выбранному во «Интерфейсе» блоку `Icon` или кнопке.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui, vec2};

use super::icon_collection;
use super::icon_pick::{self, IconPick};
use super::theme::*;

/// Где в памяти egui лежит просьба открыть библиотеку (кнопка в окне выбора,
/// «Ассеты», меню «Вид»): своя у каждого окна редактора.
fn ask_id() -> egui::Id {
    egui::Id::unique("reyvec-icon-library-asked")
}

/// Попросить каркас открыть библиотеку в этом или следующем кадре.
pub(crate) fn ask_open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(ask_id(), true));
}

/// Просьба была: снять её.
pub(crate) fn take_ask(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(ask_id()))
        .unwrap_or(false)
}

/// Толщины Lucide для просмотра справа.
const LUCIDE_WEIGHTS: [(f32, &str); 4] = [(1.0, "1"), (1.5, "1.5"), (2.0, "2"), (2.5, "2.5")];
/// Веса Phosphor для просмотра справа (толщина → вес, `icons::image_sized`).
const PHOSPHOR_WEIGHTS: [(f32, &str); 6] = [
    (1.0, "thin"),
    (1.5, "light"),
    (2.0, "regular"),
    (2.5, "bold"),
    (10.0, "fill"),
    (11.0, "duotone"),
];
/// Ширина правой части.
const INFO_WIDTH: f32 = 250.0;
/// Ширина полок слева.
const SHELF_WIDTH: f32 = 150.0;

/// Окно библиотеки.
pub(crate) struct IconLibrary {
    pub(crate) open: bool,
    pick: IconPick,
    /// Сторона клетки сетки.
    cell: f32,
    /// Для какой папки `ui/` прочитаны свои значки.
    dir: Option<PathBuf>,
    /// В какую коллекцию класть (Зн.4).
    coll: String,
    /// Что вышло с последним действием (строка под кнопками).
    note: Option<(bool, String)>,
}

impl Default for IconLibrary {
    fn default() -> Self {
        Self {
            open: false,
            pick: IconPick::new("heart", None),
            cell: 48.0,
            dir: None,
            coll: icon_collection::DEFAULT.to_owned(),
            note: None,
        }
    }
}

/// Что попросили в окне.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LibraryAct {
    /// Поставить значок выбранному блоку «Интерфейса».
    Insert(String),
}

impl IconLibrary {
    /// Открыть для проекта `project` (свои значки — из `project/ui/icons`).
    pub(crate) fn open_for(&mut self, project: Option<&Path>) {
        self.open = true;
        let dir = project.map(|p| p.join("ui"));
        if dir != self.dir {
            self.pick.set_dir(dir.clone());
            self.dir = dir;
        } else {
            self.pick.refresh();
        }
    }

    /// SVG, брошенные в окно редактора, пока библиотека открыта: в `ui/icons`
    /// проекта (остальные файлы остаются «Ассетам»). Ответ — строка в консоль.
    pub(crate) fn take_drops(&mut self, ctx: &egui::Context) -> Option<(bool, String)> {
        if !self.open {
            return None;
        }
        let svgs: Vec<PathBuf> = ctx.input_mut(|i| {
            let mut svgs = Vec::new();
            i.raw.dropped_files.retain(|f| {
                let p = f.path().to_path_buf();
                if p.as_os_str().is_empty() {
                    return true;
                }
                let svg = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
                if svg {
                    svgs.push(p);
                }
                !svg
            });
            svgs
        });
        if svgs.is_empty() {
            return None;
        }
        let Some(ui_dir) = self.dir.clone() else {
            return Some((false, "Значки не добавлены: проект не открыт".to_owned()));
        };
        let got = icon_collection::import(&svgs, &ui_dir);
        self.pick.refresh();
        let names: Vec<String> = got
            .iter()
            .filter_map(|r| r.as_ref().ok().cloned())
            .collect();
        let errors: Vec<String> = got.into_iter().filter_map(Result::err).collect();
        if let Some(first) = names.first() {
            self.pick.name = first.clone();
            self.pick.shelf = icon_pick::Shelf::Own;
        }
        let ok = errors.is_empty();
        let mut text = format!("В ui/icons добавлено значков: {}", names.len());
        if !ok {
            text += &format!(". Не вышло: {}", errors.join("; "));
        }
        self.note = Some((ok, text.clone()));
        Some((ok, text))
    }

    /// Выбранный значок.
    #[cfg(test)]
    pub(crate) fn chosen(&self) -> &str {
        self.pick.name()
    }

    /// Кадр окна (если открыто).
    pub(crate) fn show(&mut self, ctx: &egui::Context) -> Option<LibraryAct> {
        if !self.open {
            return None;
        }
        let mut open = true;
        let mut act = None;
        egui::Window::new("Библиотека значков")
            .open(&mut open)
            .default_size(vec2(920.0, 600.0))
            .min_size(vec2(640.0, 400.0))
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| act = self.body(ui));
        self.open = open;
        act
    }

    fn body(&mut self, ui: &mut Ui) -> Option<LibraryAct> {
        let mut act = None;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 330.0).max(200.0);
            icon_pick::search_field_wide(ui, &mut self.pick, false, width);
            ui.separator();
            let ph = self.pick.phosphor();
            if ui
                .selectable_label(!ph, "Lucide")
                .on_hover_text("Стандарт движка и редактора: линии, толщина меняется")
                .clicked()
            {
                self.pick.prefer_ph = false;
                let q = self.pick.query.trim().to_owned();
                if let Some(rest) = q.strip_prefix(reyvec_icons::phosphor::PREFIX) {
                    self.pick.query = rest.to_owned();
                }
                if self.pick.name.starts_with(reyvec_icons::phosphor::PREFIX) {
                    self.pick.name = "heart".to_owned();
                }
            }
            if ui
                .selectable_label(ph, "Phosphor")
                .on_hover_text("Второй набор для игр: шесть весов, залитые и двухцветные")
                .clicked()
            {
                self.pick.prefer_ph = true;
            }
            ui.separator();
            ui.label(RichText::new("Размер").small().color(TEXT_DIM));
            ui.add(egui::Slider::new(&mut self.cell, 32.0..=96.0).show_value(false));
        });
        ui.add_space(GAP_S);
        if let Some(n) = icon_pick::habit_rows(ui, &self.pick) {
            self.pick.name = n;
        }
        ui.label(
            RichText::new(
                "Свои SVG: перетащите файлы в окно редактора, пока библиотека открыта, — они лягут в ui/icons проекта",
            )
            .small()
            .color(MUTED),
        );
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            icon_pick::shelf_list(ui, &mut self.pick, SHELF_WIDTH, height);
            ui.separator();
            let width = (ui.available_width() - INFO_WIDTH - 16.0).max(160.0);
            if let Some(n) = icon_pick::grid(ui, &self.pick, width, height, self.cell) {
                self.pick.name = n;
            }
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(INFO_WIDTH);
                act = self.info(ui);
            });
        });
        act
    }

    /// Правая часть: выбранный значок.
    fn info(&mut self, ui: &mut Ui) -> Option<LibraryAct> {
        let name = self.pick.name.clone();
        let mut act = None;
        let file = self.pick.file_of(&name);
        let own = file.is_some();
        let kol = icon_collection::stem_of(&name).map(|stem| {
            name[icon_collection::PREFIX.len()..name.len() - stem.len() - 1].to_owned()
        });
        let bare = reyvec_icons::phosphor::bare(&name);
        let shelf = reyvec_files::engine_root();
        // Крупно.
        let big = 96.0;
        let (rect, _) = ui.allocate_exact_size(vec2(INFO_WIDTH, big + 16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, RADIUS_S, CARD);
        let img = if let Some(f) = &file {
            super::ui_screens::quick_thumb(ui.ctx(), f)
                .map(|t| egui::Image::new(&t).fit_to_exact_size(vec2(big, big)))
        } else {
            super::icons::image_sized(ui.ctx(), &name, big, 2.0, TEXT)
        };
        if let Some(img) = img {
            img.paint_at(
                ui,
                egui::Rect::from_center_size(rect.center(), vec2(big, big)),
            );
        }
        let r = ui.label(RichText::new(name.as_str()).size(FONT_TITLE).color(TEXT));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Имя значка"));
        // Толщины.
        if !own {
            ui.label(RichText::new("Толщина (.weight)").small().color(TEXT_DIM));
            let weights: &[(f32, &str)] = if bare.is_some() {
                &PHOSPHOR_WEIGHTS
            } else {
                &LUCIDE_WEIGHTS
            };
            ui.horizontal_wrapped(|ui| {
                for (w, label) in weights {
                    ui.vertical(|ui| {
                        if let Some(img) =
                            super::icons::image_sized(ui.ctx(), &name, 32.0, *w, TEXT)
                        {
                            ui.add(img);
                        }
                        ui.label(RichText::new(*label).small().color(MUTED));
                    });
                }
            });
        }
        ui.add_space(GAP_S);
        // Слова и категории.
        let words: Vec<String> = match bare {
            Some(b) => reyvec_icons::phosphor::words(shelf, b),
            None if own => Vec::new(),
            None => reyvec_icons::words(&name)
                .filter(|w| !w.starts_with('$'))
                .map(str::to_owned)
                .collect(),
        };
        let cats: Vec<&str> = reyvec_icons::CATEGORY_LIST
            .iter()
            .filter(|c| match bare {
                Some(b) => reyvec_icons::phosphor::in_category(shelf, b, c),
                None => reyvec_icons::in_category(&name, c),
            })
            .map(|c| c.name)
            .collect();
        if !cats.is_empty() {
            ui.label(
                RichText::new(format!("Категории: {}", cats.join(", ")))
                    .small()
                    .color(TEXT_DIM),
            );
        }
        if !words.is_empty() {
            ui.label(
                RichText::new(format!("Слова: {}", words.join(", ")))
                    .small()
                    .color(MUTED),
            );
        }
        let licence = if let Some(k) = &kol {
            format!(
                "Из коллекции «{k}» (папка settings\\icons\\{k} рядом с редактором). \
                 При вставке копируется в ui/icons проекта"
            )
        } else if own {
            "Свой значок: файл ui/icons/".to_owned() + &name + ".svg"
        } else if bare.is_some() {
            format!(
                "Phosphor {} — лицензия MIT",
                reyvec_icons::phosphor::VERSION
            )
        } else {
            format!("Lucide {} — лицензия ISC", reyvec_icons::LUCIDE_VERSION)
        };
        ui.label(RichText::new(licence).small().color(MUTED));
        if let Some(f) = &file
            && std::fs::read_to_string(f).is_ok_and(|t| icon_collection::is_multicolour(&t))
        {
            ui.label(
                RichText::new(
                    "Многоцветный: цвет текста (.color) перекрасит его целиком. Оставьте .color белым, чтобы были видны свои цвета",
                )
                .small()
                .color(WARN),
            );
        }
        ui.add_space(GAP_M);
        // Кнопки.
        if ui
            .button("Вставить в блок")
            .on_hover_text("Выбранному во «Интерфейсе» значку или кнопке")
            .clicked()
        {
            match self.pick.take(name.clone()) {
                Ok(n) => {
                    icon_pick::remember(&n);
                    self.pick.name = n.clone();
                    act = Some(LibraryAct::Insert(n));
                }
                Err(e) => self.note = Some((false, e)),
            }
        }
        if ui.button("Скопировать имя").clicked() {
            ui.ctx().copy_text(format!("\"{name}\""));
        }
        let fav = icon_pick::is_favourite(&name);
        let text = if fav {
            "Убрать из избранного"
        } else {
            "В избранное"
        };
        if ui.button(text).clicked() {
            icon_pick::flip_favourite(&name);
        }
        // Свой значок проекта — в коллекцию, чтобы брать в другие проекты.
        if let (Some(f), None) = (&file, &kol) {
            ui.add_space(GAP_S);
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.coll).desired_width(110.0));
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Имя коллекции")
                });
                if ui
                    .button("В коллекцию")
                    .on_hover_text("Копия рядом с редактором: значок появится во всех проектах")
                    .clicked()
                {
                    self.note = Some(match icon_collection::put(f, &self.coll) {
                        Ok(n) => {
                            self.pick.refresh();
                            (true, format!("В коллекции: {n}"))
                        }
                        Err(e) => (false, e),
                    });
                }
            });
        }
        if let Some((ok, text)) = &self.note {
            ui.label(
                RichText::new(text.as_str())
                    .small()
                    .color(if *ok { GOOD } else { WARN }),
            );
        }
        act
    }
}

/// Ассеты: папка или файл, у которых в меню есть «Библиотека значков» — `ui/icons`
/// и всё внутри неё.
pub(crate) fn is_icons_place(path: &Path) -> bool {
    path.ancestors().any(|p| {
        p.file_name().is_some_and(|n| n == "icons")
            && p.parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "ui")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    /// Зн.4: SVG, брошенный в окно при открытой библиотеке, ложится в ui/icons;
    /// свой значок уходит в коллекцию; значок из коллекции при выборе копируется
    /// в другой проект.
    #[test]
    fn dropped_svg_goes_to_the_project_and_to_the_collection() {
        let base = std::env::temp_dir().join(format!("reyvec-lib-kol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("game");
        let other = base.join("other");
        std::fs::create_dir_all(game.join("ui")).unwrap();
        std::fs::create_dir_all(other.join("ui")).unwrap();
        icon_collection::set_test_root(Some(base.join("settings/icons")));
        let svg = base.join("rune.svg");
        std::fs::write(
            &svg,
            r##"<svg><path fill="#F00"/><path fill="#00F"/></svg>"##,
        )
        .unwrap();
        let txt = base.join("note.txt");
        std::fs::write(&txt, "x").unwrap();
        let mut lib = IconLibrary::default();
        lib.open_for(Some(&game));
        let ctx = egui::Context::default();
        let mut left = 0;
        let mut out = ctx.run_ui(
            egui::RawInput {
                dropped_files: [&svg, &txt]
                    .iter()
                    .map(|p| {
                        std::sync::Arc::new(Dropped((*p).clone()))
                            as std::sync::Arc<dyn egui::DroppedFile + Send + Sync>
                    })
                    .collect(),
                ..Default::default()
            },
            |ui| {
                let said = lib.take_drops(ui.ctx());
                assert_eq!(said.map(|s| s.0), Some(true));
                left = ui.input(|i| i.raw.dropped_files.len());
            },
        );
        out.textures_delta.clear();
        assert_eq!(left, 1, "не SVG остался «Ассетам»");
        assert!(game.join("ui/icons/rune.svg").exists());
        assert_eq!(lib.chosen(), "rune");
        assert!(icon_collection::is_multicolour(
            &std::fs::read_to_string(game.join("ui/icons/rune.svg")).unwrap()
        ));
        // В коллекцию — и в другом проекте он есть на полке и копируется при выборе.
        let n = icon_collection::put(&game.join("ui/icons/rune.svg"), icon_collection::DEFAULT)
            .unwrap();
        let mut pick = IconPick::new("heart", Some(other.join("ui")));
        assert!(pick.kol.iter().any(|c| c.icons.contains(&n)));
        assert!(
            icon_pick::icon_results(&pick)
                .iter()
                .any(|(x, f)| *x == n && *f)
        );
        assert_eq!(pick.take(n).unwrap(), "rune");
        assert!(other.join("ui/icons/rune.svg").exists());
        assert!(pick.own.contains(&"rune".to_owned()));
        icon_collection::set_test_root(None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn icons_place_is_ui_icons_and_inside() {
        assert!(is_icons_place(Path::new("/g/ui/icons")));
        assert!(is_icons_place(Path::new("/g/ui/icons/sword.svg")));
        assert!(!is_icons_place(Path::new("/g/ui/images/icons")));
        assert!(!is_icons_place(Path::new("/g/ui")));
    }
}
