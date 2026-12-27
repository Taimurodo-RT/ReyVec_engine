//! Библиотека значков (Зн.3, Зн.5 — панель внизу): выезжает снизу на всю ширину окна,
//! невысокая, чтобы над ней был виден блок, куда встанет значок. Слева «Избранное»,
//! «Недавние» и категории на всю высоту; в середине сверху набор (Lucide, Phosphor,
//! игровые game-icons.net, свои, коллекции) и поиск, под ними сетка; справа предпросмотр, настройка (размер,
//! толщина, цвет — так значок встанет в экран) и кнопки «вставить», «скопировать имя»,
//! «в избранное».
//!
//! Открывается из окна выбора значка («Библиотека значков…»), из меню «Вид» и из
//! «Ассетов» (меню папки `ui/icons` и её файлов). «Вставить в блок» ставит значок
//! выбранному во «Интерфейсе» блоку `Icon` или кнопке.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui, vec2};

use super::icon_collection;
use super::icon_pick::{self, IconPick, Shelf};
use super::theme::*;

/// Где в памяти egui лежит просьба открыть библиотеку (кнопка в окне выбора,
/// «Ассеты», меню «Вид»): своя у каждого окна редактора.
fn ask_id() -> egui::Id {
    egui::Id::unique("reyvec-icon-library-asked")
}

/// Предпросмотр значка в библиотеке, точек.
const PREVIEW: f32 = 100.0;

/// Попросить каркас открыть библиотеку в этом или следующем кадре.
pub(crate) fn ask_open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(ask_id(), true));
}

/// Просьба была: снять её.
pub(crate) fn take_ask(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(ask_id()))
        .unwrap_or(false)
}

/// Толщины Lucide в настройке справа (имя для `.weight`, толщина линий).
const LUCIDE_WEIGHTS: [(&str, f32); 4] = [
    ("thin", 1.0),
    ("light", 1.5),
    ("regular", 2.0),
    ("bold", 2.5),
];
/// Веса Phosphor в настройке справа.
const PHOSPHOR_WEIGHTS: [(&str, f32); 6] = [
    ("thin", 1.0),
    ("light", 1.5),
    ("regular", 2.0),
    ("bold", 2.5),
    ("fill", 10.0),
    ("duotone", 11.0),
];
/// Ширина правой части: предпросмотр и настройки.
const INFO_WIDTH: f32 = 270.0;
/// Ширина категорий слева.
const SHELF_WIDTH: f32 = 160.0;
/// Высота панели при открытии: невысокая, чтобы над ней был виден блок, куда встанет
/// значок (Зн.5). Тянется за верхний край.
const PANEL_HEIGHT: f32 = 250.0;
/// Самая низкая панель.
const PANEL_MIN: f32 = 190.0;

/// Как значок встанет в экран (настройка справа, Зн.5): размер `.font`, толщина
/// `.weight` и цвет `.color` (`None` — как у темы, не трогать).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconLook {
    pub(crate) size: f32,
    /// Имя веса из [`reyvec_ui::model::WEIGHTS`].
    pub(crate) weight: &'static str,
    pub(crate) color: Option<[u8; 3]>,
}

impl Default for IconLook {
    fn default() -> Self {
        Self {
            size: 24.0,
            weight: "regular",
            color: None,
        }
    }
}

impl IconLook {
    /// Толщина линий для предпросмотра.
    fn stroke(&self) -> f32 {
        reyvec_ui::model::WEIGHTS
            .iter()
            .find(|(n, _)| *n == self.weight)
            .map_or(2.0, |(_, w)| *w)
    }

    /// Цвет предпросмотра.
    fn tint(&self) -> egui::Color32 {
        self.color
            .map_or(TEXT, |[r, g, b]| egui::Color32::from_rgb(r, g, b))
    }
}

/// Набор в выпадающем списке сверху.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Set {
    Lucide,
    Phosphor,
    /// Игровые значки game-icons.net (`gi:`).
    Game,
    Own,
    Kol(usize),
}

/// Библиотека значков: панель внизу окна редактора.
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
    /// Как значок встанет в экран.
    look: IconLook,
}

impl Default for IconLibrary {
    fn default() -> Self {
        Self {
            open: false,
            pick: IconPick::new("heart", None),
            cell: 40.0,
            dir: None,
            coll: icon_collection::DEFAULT.to_owned(),
            note: None,
            look: IconLook::default(),
        }
    }
}

/// Что попросили в окне.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LibraryAct {
    /// Поставить значок выбранному блоку «Интерфейса» с настройками справа.
    Insert(String, IconLook),
}

impl IconLibrary {
    /// Открыть для проекта `project` (свои значки — из `project/ui/icons`).
    pub(crate) fn open_for(&mut self, project: Option<&Path>) {
        self.open = true;
        let dir = project.map(|p| p.join("ui"));
        // Своя папка значков видна в «Ассетах» сразу (проверка Д.3): туда можно бросать
        // SVG, по ней — правый щелчок «Библиотека значков».
        if let Some(d) = &dir
            && d.is_dir()
        {
            let _ = std::fs::create_dir_all(d.join("icons"));
        }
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
            self.pick.shelf = Shelf::Own;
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

    /// Настройки значка справа (для тестов).
    #[cfg(test)]
    pub(crate) fn look_mut(&mut self) -> &mut IconLook {
        &mut self.look
    }

    /// Панель внизу окна (Зн.5): выезжает снизу вверх, на всю ширину. Рисовать до
    /// середины окна, чтобы холст ужался над ней.
    pub(crate) fn show(&mut self, ui: &mut Ui) -> Option<LibraryAct> {
        let max = (ui.ctx().content_rect().height() * 0.7).max(PANEL_MIN + 10.0);
        let mut open = self.open;
        let mut act = None;
        egui::Panel::bottom("icon-library")
            .resizable(true)
            .drag_to_open(false)
            .default_size(PANEL_HEIGHT)
            .size_range(PANEL_MIN..=max)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL)
                    .inner_margin(PAD_CARD)
                    .stroke(egui::Stroke::new(LINE, BORDER_STRONG)),
            )
            .show_collapsible(ui, &mut open, |ui| act = self.body(ui));
        // Крестик внутри закрывает панель (проверка Д.6): его решение не перетирать.
        self.open = open && self.open;
        act
    }

    /// Набор сейчас.
    fn set(&self) -> Set {
        match self.pick.shelf {
            Shelf::Own => Set::Own,
            Shelf::Kol(k) => Set::Kol(k),
            _ => match self.pick.set() {
                reyvec_icons::Set::Lucide => Set::Lucide,
                reyvec_icons::Set::Phosphor => Set::Phosphor,
                reyvec_icons::Set::Game => Set::Game,
            },
        }
    }

    fn set_name(&self, set: Set) -> String {
        match set {
            Set::Lucide => "Lucide".to_owned(),
            Set::Phosphor => "Phosphor".to_owned(),
            Set::Game => "Игровые (game-icons)".to_owned(),
            Set::Own => "Свои (ui/icons)".to_owned(),
            Set::Kol(k) => self.pick.kol.get(k).map_or("Коллекция".to_owned(), |c| {
                format!("Коллекция «{}»", c.name)
            }),
        }
    }

    /// Выбрать набор в списке сверху.
    fn choose_set(&mut self, set: Set) {
        let to = match set {
            Set::Lucide => Some(reyvec_icons::Set::Lucide),
            Set::Phosphor => Some(reyvec_icons::Set::Phosphor),
            Set::Game => Some(reyvec_icons::Set::Game),
            _ => None,
        };
        match set {
            Set::Lucide | Set::Phosphor | Set::Game => {
                let to = to.unwrap_or(reyvec_icons::Set::Lucide);
                self.pick.prefer = to;
                if !matches!(self.pick.shelf, Shelf::Category(_)) {
                    self.pick.shelf = Shelf::All;
                }
                // Приставка другого набора в поиске и чужой выбранный значок мешали бы
                // показать выбранный набор.
                let q = self.pick.query.trim().to_owned();
                let asked = reyvec_icons::Set::of(&q);
                if asked != reyvec_icons::Set::Lucide && asked != to {
                    self.pick.query = q[asked.prefix().len()..].to_owned();
                }
                if reyvec_icons::Set::of(&self.pick.name) != to {
                    self.pick.name = match to {
                        reyvec_icons::Set::Lucide => "heart",
                        reyvec_icons::Set::Phosphor => "ph:heart",
                        reyvec_icons::Set::Game => "gi:broadsword",
                    }
                    .to_owned();
                }
                // Категория, которой у набора нет, — снять.
                if let Shelf::Category(c) = self.pick.shelf
                    && let Some(cat) = reyvec_icons::CATEGORY_LIST.get(c)
                {
                    let has = match to {
                        reyvec_icons::Set::Lucide => !cat.lucide.is_empty(),
                        reyvec_icons::Set::Phosphor => !cat.phosphor.is_empty(),
                        reyvec_icons::Set::Game => !cat.game.is_empty(),
                    };
                    if !has {
                        self.pick.shelf = Shelf::All;
                    }
                }
            }
            Set::Own => self.pick.shelf = Shelf::Own,
            Set::Kol(k) => self.pick.shelf = Shelf::Kol(k),
        }
    }

    fn body(&mut self, ui: &mut Ui) -> Option<LibraryAct> {
        let mut act = None;
        // Проверка Д.4: пока SVG несут над окном, сказать, куда он ляжет.
        let carried = ui.input(|i| {
            i.raw.hovered_files.iter().any(|f| {
                f.path
                    .as_ref()
                    .and_then(|p| p.extension())
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
            })
        });
        if carried {
            ui.label(
                RichText::new("Отпустите — SVG ляжет в ui\\icons этого проекта, полка «Свои»")
                    .strong()
                    .color(GOOD),
            );
        }
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            // Слева категории на всю высоту.
            icon_pick::shelf_list(ui, &mut self.pick, SHELF_WIDTH, height);
            ui.separator();
            // В середине: строка набора и поиска, под ней значки.
            let width = (ui.available_width() - INFO_WIDTH - 16.0).max(200.0);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    let now = self.set();
                    let mut sets = vec![Set::Lucide, Set::Phosphor, Set::Game];
                    if !self.pick.own.is_empty() {
                        sets.push(Set::Own);
                    }
                    sets.extend((0..self.pick.kol.len()).map(Set::Kol));
                    let mut picked = None;
                    let r = crate::editor::widgets::combo("icon-library-set")
                        .selected_text(self.set_name(now))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for s in sets {
                                if ui.selectable_label(s == now, self.set_name(s)).clicked() {
                                    picked = Some(s);
                                }
                            }
                        });
                    r.response
                        .on_hover_text("Набор значков: Lucide — стандарт движка, Phosphor — шесть весов, игровые game-icons.net — силуэты для прототипов (нужны авторы в титрах), свои и коллекции");
                    if let Some(s) = picked {
                        self.choose_set(s);
                    }
                    let field = (ui.available_width() - 150.0).max(120.0);
                    icon_pick::search_field_wide(ui, &mut self.pick, false, field);
                    ui.add(
                        egui::Slider::new(&mut self.cell, 28.0..=80.0)
                            .show_value(false)
                            .text(""),
                    )
                    .on_hover_text("Размер клеток");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if super::icons::button(ui, "x", 18.0, "Закрыть библиотеку", "", true)
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                });
                ui.add_space(GAP_S);
                let rest = ui.available_height();
                if let Some(n) = icon_pick::grid(ui, &self.pick, width, rest, self.cell) {
                    self.pick.name = n;
                }
            });
            ui.separator();
            // Справа предпросмотр, настройка и кнопки.
            ui.vertical(|ui| {
                ui.set_width(INFO_WIDTH);
                egui::ScrollArea::vertical()
                    .id_salt("icon-library-info")
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_width(INFO_WIDTH - 12.0);
                        act = self.info(ui);
                    });
            });
        });
        act
    }

    /// Правая часть: выбранный значок крупно с настройками, три кнопки, сведения.
    fn info(&mut self, ui: &mut Ui) -> Option<LibraryAct> {
        let name = self.pick.name.clone();
        let mut act = None;
        let file = self.pick.file_of(&name);
        let own = file.is_some();
        let kol = icon_collection::stem_of(&name).map(|stem| {
            name[icon_collection::PREFIX.len()..name.len() - stem.len() - 1].to_owned()
        });
        let bare = reyvec_icons::phosphor::bare(&name);
        let game = reyvec_icons::game_icons::bare(&name);
        let shelf = reyvec_files::engine_root();
        // Предпросмотр крупно (проверка Д.3: 100 точек, чтобы разглядеть линии); размер в
        // экране — подписью и ползунком «Размер» ниже.
        ui.horizontal_top(|ui| {
            let side = PREVIEW + 8.0;
            let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
            ui.painter().rect_filled(rect, RADIUS_S, CARD);
            let show = PREVIEW;
            let img = if let Some(f) = &file {
                super::ui_screens::quick_thumb(ui.ctx(), f)
                    .map(|t| egui::Image::new(&t).fit_to_exact_size(vec2(show, show)))
            } else {
                super::icons::image_sized(
                    ui.ctx(),
                    &name,
                    show,
                    self.look.stroke(),
                    self.look.tint(),
                )
            };
            if let Some(img) = img {
                img.paint_at(
                    ui,
                    egui::Rect::from_center_size(rect.center(), vec2(show, show)),
                );
            }
            ui.vertical(|ui| {
                let r = ui.label(RichText::new(name.as_str()).size(FONT_TITLE).color(TEXT));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Имя значка"));
                ui.horizontal(|ui| {
                    if super::icons::button(
                        ui,
                        "square-plus",
                        22.0,
                        "Вставить",
                        "Выбранному во «Интерфейсе» значку (с настройками ниже) или кнопке",
                        true,
                    )
                    .clicked()
                    {
                        match self.pick.take(name.clone()) {
                            Ok(n) => {
                                icon_pick::remember(&n);
                                self.pick.name = n.clone();
                                act = Some(LibraryAct::Insert(n, self.look.clone()));
                            }
                            Err(e) => self.note = Some((false, e)),
                        }
                    }
                    if super::icons::button(
                        ui,
                        "copy",
                        22.0,
                        "Скопировать имя",
                        "Имя в кавычках — вставить в текст экрана",
                        true,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(format!("\"{name}\""));
                        self.note = Some((true, format!("Скопировано: \"{name}\"")));
                    }
                    let fav = icon_pick::is_favourite(&name);
                    let (label, hint) = if fav {
                        ("Убрать из избранного", "Сейчас в «Избранном»")
                    } else {
                        (
                            "В избранное",
                            "Строка «Избранное» в окне выбора и полка слева",
                        )
                    };
                    let r = super::icons::button(ui, "star", 22.0, label, hint, true);
                    if fav {
                        ui.painter().rect_stroke(
                            r.rect.shrink(1.0),
                            RADIUS_S,
                            egui::Stroke::new(LINE, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() {
                        icon_pick::flip_favourite(&name);
                    }
                });
            });
        });
        ui.add_space(GAP_M);
        // Настройка: как значок встанет в экран.
        ui.label(RichText::new("Как встанет в экран").small().color(TEXT_DIM));
        ui.horizontal(|ui| {
            ui.label(RichText::new("Размер").small());
            let r = ui.add(
                egui::DragValue::new(&mut self.look.size)
                    .range(8.0..=256.0)
                    .speed(0.5)
                    .max_decimals(0),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, "Размер значка"));
            r.on_hover_text(".font — сторона значка в пикселях экрана");
        });
        // У игровых значков веса нет: это залитые силуэты.
        if !own && game.is_none() {
            let weights: &[(&str, f32)] = if bare.is_some() {
                &PHOSPHOR_WEIGHTS
            } else {
                &LUCIDE_WEIGHTS
            };
            if !weights.iter().any(|(n, _)| *n == self.look.weight) {
                self.look.weight = "regular";
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for (w, stroke) in weights {
                    let on = self.look.weight == *w;
                    let Some(img) = super::icons::image_sized(ui.ctx(), &name, 22.0, *stroke, TEXT)
                    else {
                        continue;
                    };
                    let r = ui
                        .add(egui::Button::image(img).selected(on).frame(on))
                        .on_hover_text(format!(".weight({w})"));
                    let label = format!("Толщина {w}");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    if r.clicked() {
                        self.look.weight = w;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let mut mine = self.look.color.is_some();
            if ui
                .checkbox(&mut mine, "Свой цвет")
                .on_hover_text("Без галочки цвет берётся из стиля и темы")
                .changed()
            {
                self.look.color = mine.then_some([255, 255, 255]);
            }
            if let Some(c) = &mut self.look.color {
                ui.color_edit_button_srgb(c);
            }
        });
        ui.add_space(GAP_M);
        // Сведения.
        let words: Vec<String> = match bare {
            Some(b) => reyvec_icons::phosphor::words(shelf, b),
            None if own => Vec::new(),
            None if game.is_some() => Vec::new(),
            None => reyvec_icons::words(&name)
                .filter(|w| !w.starts_with('$'))
                .map(str::to_owned)
                .collect(),
        };
        let cats: Vec<&str> = reyvec_icons::CATEGORY_LIST
            .iter()
            .filter(|c| match (bare, game) {
                (Some(b), _) => reyvec_icons::phosphor::in_category(shelf, b, c),
                (_, Some(g)) => reyvec_icons::game_icons::in_category(g, c),
                _ => reyvec_icons::in_category(&name, c),
            })
            .map(|c| c.name)
            .collect();
        let small = |ui: &mut Ui, text: String, color| {
            ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
        };
        if !cats.is_empty() {
            small(ui, format!("Категории: {}", cats.join(", ")), TEXT_DIM);
        }
        if !words.is_empty() {
            small(ui, format!("Слова: {}", words.join(", ")), MUTED);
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
        } else if let Some(g) = game {
            let who = reyvec_icons::game_icons::author(shelf, g)
                .map_or("—".to_owned(), |(n, _, kind)| format!("{n} ({kind})"));
            format!(
                "game-icons.net, автор {who}. Лицензия CC BY 3.0: автор попадёт в титры                  готовой игры (CREDITS.txt) сам"
            )
        } else {
            format!("Lucide {} — лицензия ISC", reyvec_icons::LUCIDE_VERSION)
        };
        small(ui, licence, MUTED);
        if let Some(f) = &file
            && std::fs::read_to_string(f).is_ok_and(|t| icon_collection::is_multicolour(&t))
        {
            small(
                ui,
                "Многоцветный: цвет (.color) перекрасит его целиком. Без «Свой цвет» и с белым в стиле видны свои цвета".to_owned(),
                WARN,
            );
        }
        // Свой значок проекта — в коллекцию, чтобы брать в другие проекты.
        if let (Some(f), None) = (&file, &kol) {
            ui.add_space(GAP_S);
            ui.horizontal(|ui| {
                let r = ui.add(crate::editor::widgets::line(&mut self.coll).desired_width(110.0));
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
        if let Some((ok, text)) = self.note.clone() {
            small(ui, text, if ok { GOOD } else { WARN });
        }
        small(
            ui,
            "Свои SVG: перетащите файлы в окно редактора, пока библиотека открыта, — они лягут в ui/icons проекта".to_owned(),
            MUTED,
        );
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
