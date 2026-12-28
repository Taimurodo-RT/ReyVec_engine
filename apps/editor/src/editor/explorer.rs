//! Проводник «Ассетов» (Э.1): файлы проекта на всё окно, как в проводнике Windows.
//!
//! Слева дерево папок, сверху «назад, вперёд, вверх», адрес и поиск, под ними команды
//! (создать, вырезать, копировать, вставить, переименовать, удалить, сортировка, вид),
//! посередине плитки или список, справа свойства выбранного: вид файла, размер, когда
//! менялся и где используется. Двойной щелчок открывает ассет в его редакторе: модель
//! формы и сцену 3D — прямо здесь, сцену 2D — в «Мире», остальное — программой Windows.
//!
//! Сами действия с файлами (и отмена, и починка ссылок) — в [`super::project_files`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{
    Align, Align2, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect, RichText,
    Sense, Stroke, Ui, pos2, vec2,
};

use super::assets::{PREFABS, is_space_scene, kind_of};
use super::link::Link;
use super::menu::{self, Menu};
use super::project_files::{self as pf, Done, NewKind, ROOTS};
use super::shapes::is_shape;
use super::theme::*;
use super::thumbs::{self, Thumbs};

mod bin;
mod commands;
mod convert_ui;
mod details;
mod dialogs;
mod files;
mod filter;
mod glyphs;
mod health;
mod import;
mod keys;
mod look;
mod many;
mod marks;
mod migrate;
mod model_facts;
mod nav;
mod ops;
mod pack;
mod player;
mod quick;
mod recipe;
mod reel;
mod settings;
mod shelf;
mod sound_recipe;
mod stages;
#[cfg(test)]
mod tests;
mod tree;
mod words;

use details::*;
use files::*;
use glyphs::*;
pub(crate) use glyphs::{Glyph, chevron, named_icon, paint_glyph};
use words::*;
pub(crate) use words::{size_text, sort_items, things_word, when_text};

/// Во сколько раз крупнее своего размера можно показать миниатюру в панели сведений.
const THUMB_STRETCH: f32 = 1.25;

/// Как часто перечитывать открытую папку: файлы могли поменять в другой программе.
const REFRESH_S: f64 = 1.5;
/// Сколько действий помнит отмена.
const UNDO_DEPTH: usize = 50;
/// Больше стольких найденных поиск не показывает.
const SEARCH_LIMIT: usize = 500;
const TILE: egui::Vec2 = vec2(104.0, 104.0);
const THUMB_H: f32 = 70.0;

/// Что проводник просит у редактора: общие просьбы вкладок к каркасу (К.2в, `tool.rs`).
pub(crate) use super::tool::Request as Out;

/// Что сейчас открыто в редакторе: такие файлы не переносят и не удаляют.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Busy<'a> {
    /// Сцена «Мира».
    pub scene: Option<&'a Path>,
    /// В ней несохранённые правки (тогда её текст нельзя переписывать ссылками).
    pub scene_dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewKind {
    Tiles,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortBy {
    Name,
    Kind,
    Date,
    Size,
}

impl SortBy {
    const ALL: [SortBy; 4] = [SortBy::Name, SortBy::Kind, SortBy::Date, SortBy::Size];

    fn label(self) -> &'static str {
        match self {
            SortBy::Name => "Имя",
            SortBy::Kind => "Вид",
            SortBy::Date => "Изменён",
            SortBy::Size => "Размер",
        }
    }
}

/// Файл или папка в открытой папке.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Вид файла словами и его цвет.
    pub kind: &'static str,
    pub color: Color32,
}

impl Item {
    fn read(path: PathBuf) -> Option<Self> {
        let name = pf::file_name(&path);
        // Скрытое и записки настроек импорта (`box.png.rset`, А.14) — не плитки.
        if name.starts_with('.') || reyvec_files::import::is_note(&path) {
            return None;
        }
        let meta = std::fs::metadata(&path).ok()?;
        let folder = meta.is_dir();
        let prefab = path.parent().is_some_and(|p| pf::file_name(p) == PREFABS);
        let (mut kind, mut color) = kind_of(&name, folder, prefab && !folder);
        if kind == "сцена" {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if text.contains("\"reyvec-space\"") {
                kind = "сцена 3D";
            } else if text.contains("\"reyvec-scene\"") {
                kind = "сцена 2D";
            } else if text.contains(&format!("\"{}\"", reyvec_data::FORMAT)) {
                // Таблица данных (Д.1): двойной щелчок открывает «Данные».
                kind = "таблица";
                color = GOOD;
            }
        }
        Some(Item {
            size: if folder { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            path,
            name,
            folder,
            kind,
            color,
        })
    }
}

/// Окно «Создать»: в какую папку, имя без окончания, вид, первый ли кадр.
#[derive(Clone, Debug)]
pub(crate) struct Creating {
    pub dir: PathBuf,
    pub name: String,
    pub kind: NewKind,
    /// Имя ещё не трогали: при смене вида оно меняется на имя по виду.
    touched: bool,
    first: bool,
    error: Option<String>,
}

impl Item {
    /// У файла бывает миниатюра: модель формы или сцена 3D (Э.3), картинка, рисунок,
    /// звук, шрифт, сетка (А.2).
    fn has_thumb(&self) -> bool {
        !self.folder
            && (self.kind == "модель формы"
                || self.kind == "рецепт"
                || self.kind == "сцена 3D"
                || self.kind == "сцена 2D"
                || self.name.to_lowercase().ends_with(".rui")
                || thumbs::has_media_thumb(&self.name))
    }
}

/// Файлы, которые тащат мышью внутри проводника.
#[derive(Clone, Debug)]
struct Dragged(Vec<PathBuf>);

/// Состояние проводника.
pub(crate) struct Explorer {
    /// Где нарисованы плитки и ряды в прошлом кадре (для тестов раскладки).
    #[cfg(test)]
    shown: Vec<(PathBuf, Rect)>,
    /// Полка «Движок»: базовые файлы движка, только для чтения (Дв.3).
    shelf: Option<PathBuf>,
    project: Option<PathBuf>,
    /// Открытая папка; сама папка проекта — корень «Проект».
    dir: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    items: Vec<Item>,
    /// Когда перечитали папку (время egui); `None` — перечитать сейчас.
    listed_at: Option<f64>,
    /// Подпапки для дерева (кэш до следующего перечитывания).
    subdirs: HashMap<PathBuf, Vec<PathBuf>>,
    /// Раскрытые папки дерева.
    open: HashSet<PathBuf>,
    pub(crate) selected: Vec<PathBuf>,
    /// От какого файла выделяют с Shift.
    anchor: Option<PathBuf>,
    /// Буфер: файлы и «вырезаны ли».
    clipboard: Option<(Vec<PathBuf>, bool)>,
    pub(crate) view: ViewKind,
    sort: SortBy,
    desc: bool,
    pub(crate) search: String,
    /// Переименование: файл, текст, первый ли кадр (тогда выделить имя без окончания).
    renaming: Option<(PathBuf, String, bool)>,
    /// Сделанное с файлами, с подписью («перенос «ящик.svg»»), для Ctrl+Z.
    undo: Vec<(String, Done)>,
    /// Отменённое, которое можно повторить (Ctrl+Y); новое действие его стирает.
    redo: Vec<(String, pf::Redo)>,
    /// Окно «Создать»: куда, имя и вид.
    pub(crate) creating: Option<Creating>,
    /// Рамка выделения мышью: откуда тянут (точка экрана) и выбранное до неё (с Ctrl).
    band: Option<(Pos2, Vec<PathBuf>)>,
    /// Миниатюры моделей и сцен 3D (Э.3).
    thumbs: Thumbs,
    /// Последнее сообщение внизу: текст и ошибка ли.
    note: Option<(String, bool)>,
    /// Прокрутить к выбранному в следующем кадре.
    scroll_to: bool,
    /// Файлы бросили на звено адреса: перенести после рисования.
    pending_drop: Option<(Vec<PathBuf>, PathBuf)>,
    /// Открыта корзина вместо папки (Э.4).
    in_bin: bool,
    /// Что лежит в корзине и что в ней выбрано.
    bin: Vec<pf::Binned>,
    bin_picked: Vec<PathBuf>,
    /// Сколько в корзине, для дерева (сбрасывается при перечитывании папки).
    bin_counted: Option<usize>,
    /// Окно «Стереть насовсем?» и что стереть.
    erasing: Option<Vec<pf::Binned>>,
    /// Цветные метки проекта (Э.5), перечитываются вместе с папкой.
    labels: super::labels::Labels,
    /// Открыт список всех файлов с меткой вместо папки.
    label_view: Option<u8>,
    /// Окно «Названия меток»: правки названий.
    naming: Option<Vec<String>>,
    /// Окно «Конвертировать…» (Э.6) и идущая конвертация.
    converting: Option<convert_ui::Converting>,
    converting_job: Option<convert_ui::ConvertJob>,
    /// Окно «Скопировать в другой проект» (А.10).
    migrating: Option<migrate::Migrating>,
    /// Окно «Здоровье проекта» (А.12).
    health: Option<health::Health>,
    /// Сведения о звуке или картинке выбранного: для какого файла и что прочитано.
    about: Option<(PathBuf, Option<String>)>,
    /// Сводка выбранной модели .glb: дальние версии, столкновения.
    model_facts: model_facts::FactsCache,
    out: Vec<Out>,
    /// Что открыто в редакторе сейчас (сцена «Мира» и есть ли в ней правки): каркас
    /// сообщает перед кадром ([`Explorer::set_busy`]).
    busy_now: (Option<PathBuf>, bool),
    /// Итог «Проверить проект» (окно открыто, пока `Some`).
    check: Option<Vec<super::project_check::Finding>>,
    /// Быстрый просмотр по пробелу (А.1).
    look: look::Look,
    /// Фильтр по виду, метке и дате (А.5).
    filter: filter::Filter,
    /// Закреплённые папки и недавние файлы (А.6).
    quick: quick::Quick,
    /// Окно «Переименовать несколько» (А.7).
    many: Option<many::Many>,
    /// Ручки рецепта, которые сейчас тянут ползунком (Фб.1б): файл пишется, когда
    /// ползунок отпустили.
    recipe_draft: Option<(PathBuf, reyvec_sdf::recipe::RecipeFile)>,
    /// Ручки звука по рецепту (Зф.4), которые сейчас тянут: так же черновик до отпускания.
    sound_draft: Option<(PathBuf, reyvec_app::for_editor::sound_recipe::Recipe)>,
}

impl Explorer {
    pub(crate) fn new(project: Option<&Path>) -> Self {
        let project = project.map(Path::to_path_buf);
        // Недостающие стандартные папки появляются и в старом проекте (пустыми).
        if let Some(p) = project.as_deref().filter(|p| super::project::is_project(p)) {
            super::project::make_standard(p);
        }
        let dir = project
            .as_ref()
            .map(|p| p.join(ROOTS[1]))
            .filter(|p| p.is_dir())
            .or_else(|| project.clone())
            .unwrap_or_default();
        let open = project
            .iter()
            .flat_map(|p| ROOTS.map(|r| p.join(r)))
            .chain(project.clone())
            .collect();
        let quick = project
            .as_deref()
            .map(quick::Quick::load)
            .unwrap_or_default();
        Self {
            quick,
            thumbs: Thumbs::new(project.as_deref()),
            project,
            dir,
            back: Vec::new(),
            forward: Vec::new(),
            items: Vec::new(),
            listed_at: None,
            subdirs: HashMap::new(),
            open,
            selected: Vec::new(),
            anchor: None,
            clipboard: None,
            view: ViewKind::Tiles,
            sort: SortBy::Name,
            desc: false,
            search: String::new(),
            renaming: None,
            #[cfg(test)]
            shown: Vec::new(),
            shelf: shelf::shelf_root(),
            undo: Vec::new(),
            redo: Vec::new(),
            creating: None,
            band: None,
            note: None,
            recipe_draft: None,
            sound_draft: None,
            scroll_to: false,
            pending_drop: None,
            in_bin: false,
            bin: Vec::new(),
            bin_picked: Vec::new(),
            bin_counted: None,
            erasing: None,
            labels: super::labels::Labels::default(),
            label_view: None,
            naming: None,
            converting: None,
            converting_job: None,
            migrating: None,
            health: None,
            about: None,
            model_facts: None,
            out: Vec::new(),
            busy_now: (None, false),
            check: None,
            look: look::Look::default(),
            filter: filter::Filter::default(),
            many: None,
        }
    }

    /// Показать файл: его папка открыта, он выбран и прокручен в список (без поиска,
    /// меток и корзины). Так «Показать в «Ассетах»» из меню любой вкладки (КМ.3).
    pub(crate) fn show_file(&mut self, file: &Path) {
        let Some(parent) = file.parent() else {
            return;
        };
        self.in_bin = false;
        self.label_view = None;
        self.search.clear();
        self.go(parent.to_path_buf());
        self.selected = vec![file.to_path_buf()];
        self.scroll_to = true;
    }

    pub(crate) fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    /// Перечитать папку в следующем кадре.
    pub(crate) fn refresh(&mut self) {
        self.listed_at = None;
        self.reload_labels();
        self.about = None;
        self.bin_counted = None;
    }

    /// Открытая папка.
    #[cfg(test)]
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    #[cfg(test)]
    pub(crate) fn items(&self) -> &[Item] {
        &self.items
    }

    fn is_root(&self, p: &Path) -> bool {
        self.project.as_deref() == Some(p)
    }

    /// Папки `scenes`, `assets`, `data` и сам проект: их не переименовывают и не удаляют.
    fn is_fixed(&self, p: &Path) -> bool {
        self.project
            .as_ref()
            .is_some_and(|r| p == r || super::project::is_standard(r, p))
            || self.in_shelf(p)
    }

    /// Рисует проводник на всё место `ui`; возвращает просьбы к редактору.
    /// Что открыто в редакторе: сцена «Мира» и есть ли в ней несохранённые правки (такие
    /// файлы проводник не переносит и не переписывает).
    pub(crate) fn set_busy(&mut self, scene: Option<&Path>, dirty: bool) {
        self.busy_now = (scene.map(Path::to_path_buf), dirty);
    }

    /// Кадр проводника с тем, что каркас сообщил в [`Explorer::set_busy`].
    pub(crate) fn draw_now(&mut self, ui: &mut Ui) -> Vec<Out> {
        let (scene, dirty) = self.busy_now.clone();
        let busy = Busy {
            scene: scene.as_deref(),
            scene_dirty: dirty,
        };
        self.draw(ui, &busy)
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, busy: &Busy) -> Vec<Out> {
        let now = ui.input(|i| i.time);
        if self.project.is_none() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Папка проекта не найдена").color(MUTED));
            });
            return std::mem::take(&mut self.out);
        }
        if self.listed_at.is_none_or(|t| now - t > REFRESH_S) {
            self.list(now);
            self.bin_counted = None;
            if self.in_bin {
                self.reload_bin();
            }
        }
        self.take_drops(ui);
        let per_row = if self.in_bin {
            self.bin_keys(ui);
            1
        } else {
            self.keys(ui, busy)
        };
        self.thumbs.poll(ui.ctx());
        self.poll_convert(ui.ctx());
        let frame = Frame::NONE.fill(PANEL);
        egui::Panel::top("explorer-nav")
            .exact_size(44.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(frame.inner_margin(Margin::symmetric(GAP_XL as i8, 0)))
            .show(ui, |ui| self.nav_bar(ui));
        egui::Panel::top("explorer-commands")
            .exact_size(40.0)
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(BAR)
                    .inner_margin(Margin::symmetric(GAP_XL as i8, 0)),
            )
            .show(ui, |ui| {
                if self.in_bin {
                    self.bin_commands(ui);
                } else {
                    self.command_bar(ui, busy);
                }
            });
        egui::Panel::bottom("explorer-status")
            .exact_size(28.0)
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(GAP_XL as i8, 0)),
            )
            .show(ui, |ui| self.status(ui));
        egui::Panel::left("explorer-tree")
            .resizable(true)
            .default_size(250.0)
            .size_range(160.0..=480.0)
            .frame(frame.inner_margin(PAD_PANEL))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("explorer-tree")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        self.quick_tree(ui);
                        if let Some(shelf) = self.shelf.clone() {
                            self.tree_row(ui, &shelf, 0, busy);
                        }
                        if let Some(root) = self.project.clone() {
                            self.tree_row(ui, &root, 0, busy);
                        }
                        ui.add_space(GAP_M);
                        self.bin_tree_row(ui, busy);
                        self.label_tree(ui);
                    });
            });
        egui::Panel::right("explorer-details")
            .resizable(true)
            .default_size(RIGHT_WIDTH)
            .size_range(SIDE_RANGE)
            .frame(frame.inner_margin(PAD_CARD))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("explorer-details")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if self.in_bin {
                            self.bin_details(ui);
                        } else {
                            self.details(ui);
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(BG)
                    .inner_margin(Margin::same(GAP_XL as i8)),
            )
            .show(ui, |ui| {
                if self.in_bin {
                    self.bin_files(ui);
                } else {
                    self.files(ui, busy, per_row);
                }
            });
        let ctx = ui.ctx().clone();
        self.create_dialog(&ctx);
        self.erase_dialog(&ctx);
        self.labels_dialog(&ctx);
        self.convert_dialog(&ctx);
        self.migrate_dialog(&ctx);
        self.health_dialog(&ctx);
        self.check_dialog(&ctx);
        self.look_window(&ctx);
        self.many_dialog(&ctx);
        self.drop_hint(&ctx);
        // Файлы поменяли в этом кадре (удалили, перенесли, создали): папка перечитается в
        // следующем, и он нужен сразу, а не когда шевельнут мышью.
        if self.listed_at.is_none() {
            ctx.request_repaint();
        }
        std::mem::take(&mut self.out)
    }
}
