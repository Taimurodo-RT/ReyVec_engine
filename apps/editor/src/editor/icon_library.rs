//! Библиотека значков (Зн.3): большое окно «как на сайте». Слева наборы и
//! категории, в середине крупная сетка с ползунком размера, справа выбранный
//! значок в нескольких толщинах, его имя, слова, категории и лицензия.
//!
//! Открывается из окна выбора значка («Библиотека значков…»), из меню «Вид» и из
//! «Ассетов» (меню папки `ui/icons` и её файлов). «Вставить в блок» ставит значок
//! выбранному во «Интерфейсе» блоку `Icon` или кнопке.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui, vec2};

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
}

impl Default for IconLibrary {
    fn default() -> Self {
        Self {
            open: false,
            pick: IconPick::new("heart", None),
            cell: 48.0,
            dir: None,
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
        }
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
        let own = self.pick.own.contains(&name);
        let bare = reyvec_icons::phosphor::bare(&name);
        let shelf = reyvec_files::engine_root();
        // Крупно.
        let big = 96.0;
        let (rect, _) = ui.allocate_exact_size(vec2(INFO_WIDTH, big + 16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, RADIUS_S, CARD);
        let img = if own {
            self.pick.ui_dir.as_ref().and_then(|d| {
                super::ui_screens::quick_thumb(ui.ctx(), &d.join(format!("icons/{name}.svg")))
                    .map(|t| egui::Image::new(&t).fit_to_exact_size(vec2(big, big)))
            })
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
        let licence = if own {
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
        ui.add_space(GAP_M);
        // Кнопки.
        if ui
            .button("Вставить в блок")
            .on_hover_text("Выбранному во «Интерфейсе» значку или кнопке")
            .clicked()
        {
            icon_pick::remember(&name);
            act = Some(LibraryAct::Insert(name.clone()));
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

    #[test]
    fn icons_place_is_ui_icons_and_inside() {
        assert!(is_icons_place(Path::new("/g/ui/icons")));
        assert!(is_icons_place(Path::new("/g/ui/icons/sword.svg")));
        assert!(!is_icons_place(Path::new("/g/ui/images/icons")));
        assert!(!is_icons_place(Path::new("/g/ui")));
    }
}
