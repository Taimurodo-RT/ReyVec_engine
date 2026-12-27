//! Окно выбора значка (И.14в2, раунд 10, Зн.1, Зн.2 — поиск по-русски, Зн.5 — без
//! категорий): поиск, строка «Избранное» и базовые значки; набрали слово — сетка
//! найденного. Его открывают быстрая панель у `Icon("…")` и «▾» у значка кнопки.
//! Категории, «Недавние» и все наборы — в библиотеке значков внизу окна.
//!
//! «Недавние» и «Избранное» — привычки человека, а не проекта: общие для всех
//! проектов, файл `settings/icons.ron` рядом с программой (как список проектов).
//! Сетка рисует только видимые строки: значков больше трёх тысяч.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui, vec2};
use serde::{Deserialize, Serialize};

use super::icon_collection::{self, Collection};
use super::theme::*;

/// Значок и поиск по библиотеке.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconPick {
    pub(crate) name: String,
    /// Что набрано в поиске (англ. слова Lucide: «sword», «heart», «settings»).
    pub(crate) query: String,
    /// Свои значки игры: имена файлов `ui/icons/*.svg` без `.svg`.
    pub(crate) own: Vec<String>,
    pub(crate) ui_dir: Option<PathBuf>,
    /// Что выбрано слева.
    pub(crate) shelf: Shelf,
    /// Какой набор показывать без приставки в поиске (переключатель библиотеки):
    /// Lucide, Phosphor (`ph:`) или игровые game-icons.net (`gi:`).
    pub(crate) prefer: reyvec_icons::Set,
    /// Своя коллекция (Зн.4): папки `settings/icons` рядом с редактором.
    pub(crate) kol: Vec<Collection>,
}

/// Полка слева: все, свои или категория из [`reyvec_icons::CATEGORY_LIST`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Shelf {
    #[default]
    All,
    /// «Избранное» (Зн.5: полка библиотеки).
    Favourites,
    /// «Недавние».
    Recent,
    Own,
    /// Коллекция (Зн.4) по номеру в [`IconPick::kol`].
    Kol(usize),
    Category(usize),
}

/// Сколько значков помнят «Недавние».
pub(crate) const RECENT: usize = 16;
/// Клетка сетки.
const CELL: f32 = 30.0;
/// Высота сетки.
const GRID_HEIGHT: f32 = 260.0;
/// Ширина всего окна выбора.
pub(crate) const PICK_WIDTH: f32 = 400.0;

/// Базовые значки окна выбора (Зн.5): то, что чаще всего нужно в меню и HUD игры,
/// видно сразу, без поиска.
pub(crate) const BASE_ICONS: &[&str] = &[
    "heart",
    "star",
    "coins",
    "gem",
    "sword",
    "shield",
    "crown",
    "key",
    "lock",
    "lock-open",
    "trophy",
    "gift",
    "backpack",
    "scroll",
    "skull",
    "flame",
    "zap",
    "droplet",
    "sun",
    "moon",
    "clock",
    "hourglass",
    "map",
    "flag",
    "house",
    "user",
    "users",
    "gamepad-2",
    "play",
    "pause",
    "settings",
    "volume-2",
    "volume-x",
    "headphones",
    "save",
    "folder-open",
    "log-out",
    "refresh-cw",
    "search",
    "eye",
    "info",
    "circle-question-mark",
    "triangle-exclamation-point",
    "check",
    "x",
    "plus",
    "minus",
    "menu",
    "arrow-left",
    "arrow-right",
    "arrow-up",
    "arrow-down",
    "chevron-left",
    "chevron-right",
];

/// Свои значки игры: `ui/icons/*.svg`, имена без `.svg`, по алфавиту.
pub(crate) fn own_icons(ui_dir: Option<&Path>) -> Vec<String> {
    let Some(Ok(rd)) = ui_dir.map(|d| std::fs::read_dir(d.join("icons"))) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
                .then(|| p.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    out.sort();
    out
}

impl IconPick {
    /// Окно выбора для значка `name` у экрана из папки `ui_dir` (свои значки — оттуда).
    pub(crate) fn new(name: &str, ui_dir: Option<PathBuf>) -> Self {
        let own = own_icons(ui_dir.as_deref());
        Self {
            name: name.to_owned(),
            query: String::new(),
            own,
            ui_dir,
            shelf: Shelf::All,
            prefer: reyvec_icons::Set::Lucide,
            kol: icon_collection::list(),
        }
    }

    /// Выбранный значок.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Набор сейчас: по приставке в поиске (`ph:`, `gi:`), у выбранного значка или по
    /// переключателю библиотеки.
    pub(crate) fn set(&self) -> reyvec_icons::Set {
        use reyvec_icons::Set;
        let q = self.query.trim();
        match Set::of(q) {
            Set::Lucide if q.is_empty() && Set::of(&self.name) != Set::Lucide => {
                Set::of(&self.name)
            }
            Set::Lucide => self.prefer,
            s => s,
        }
    }

    /// Свои значки берутся из `ui_dir/icons`.
    pub(crate) fn set_dir(&mut self, ui_dir: Option<PathBuf>) {
        self.own = own_icons(ui_dir.as_deref());
        self.ui_dir = ui_dir;
        self.kol = icon_collection::list();
    }

    /// Перечитать свои значки и коллекции (после копирования файлов).
    pub(crate) fn refresh(&mut self) {
        self.own = own_icons(self.ui_dir.as_deref());
        self.kol = icon_collection::list();
        if let Shelf::Kol(k) = self.shelf
            && k >= self.kol.len()
        {
            self.shelf = Shelf::All;
        }
    }

    /// Файл значка, который рисуется картинкой: свой из `ui/icons` или из коллекции.
    pub(crate) fn file_of(&self, name: &str) -> Option<PathBuf> {
        if name.starts_with(icon_collection::PREFIX) {
            return icon_collection::file_of(name);
        }
        (reyvec_icons::Set::of(name) == reyvec_icons::Set::Lucide
            && self.own.iter().any(|o| o == name))
        .then(|| {
            self.ui_dir
                .as_ref()
                .map(|d| d.join(format!("icons/{name}.svg")))
        })?
    }

    /// Выбрали `name`: значок из коллекции сначала копируется в проект. Ответ — имя,
    /// которое писать в экран.
    pub(crate) fn take(&mut self, name: String) -> Result<String, String> {
        if !name.starts_with(icon_collection::PREFIX) {
            return Ok(name);
        }
        let got = icon_collection::adopt(&name, self.ui_dir.as_deref())?;
        self.refresh();
        Ok(got)
    }

    /// Значок можно показать: свой из этого проекта или есть в наборе.
    pub(crate) fn exists(&self, name: &str) -> bool {
        if reyvec_icons::Set::of(name) != reyvec_icons::Set::Lucide {
            return reyvec_icons::has_any(reyvec_files::engine_root(), name);
        }
        if name.starts_with(icon_collection::PREFIX) {
            return icon_collection::file_of(name).is_some_and(|f| f.exists());
        }
        self.own.iter().any(|o| o == name) || reyvec_icons::has(name)
    }
}

// ---- Привычки: «Недавние» и «Избранное» ----

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Habits {
    #[serde(default)]
    pub(crate) recent: Vec<String>,
    #[serde(default)]
    pub(crate) favourites: Vec<String>,
}

impl Habits {
    /// Значок выбран: в начало «Недавних», без повторов.
    pub(crate) fn used(&mut self, name: &str) {
        self.recent.retain(|n| n != name);
        self.recent.insert(0, name.to_owned());
        self.recent.truncate(RECENT);
    }

    /// Добавить в «Избранное» или убрать оттуда.
    pub(crate) fn flip_favourite(&mut self, name: &str) {
        if let Some(i) = self.favourites.iter().position(|n| n == name) {
            self.favourites.remove(i);
        } else {
            self.favourites.push(name.to_owned());
        }
    }
}

/// `settings/icons.ron` рядом с программой; в тестах — только в памяти.
fn habits_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("settings").join("icons.ron"))
}

#[cfg(not(test))]
fn with_habits<R>(f: impl FnOnce(&mut Habits) -> R) -> R {
    use std::sync::{Mutex, OnceLock};
    static H: OnceLock<Mutex<Habits>> = OnceLock::new();
    let h = H.get_or_init(|| {
        let h = habits_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default();
        Mutex::new(h)
    });
    f(&mut h.lock().unwrap_or_else(|e| e.into_inner()))
}

/// В тестах у каждого потока свои привычки: тесты идут разом, и чужие «Недавние»
/// сдвигали бы окно под мышью робота.
#[cfg(test)]
fn with_habits<R>(f: impl FnOnce(&mut Habits) -> R) -> R {
    thread_local! {
        static H: std::cell::RefCell<Habits> = std::cell::RefCell::default();
    }
    H.with(|h| f(&mut h.borrow_mut()))
}

/// Поменять привычки и записать файл.
fn change_habits(f: impl FnOnce(&mut Habits)) {
    let h = with_habits(|h| {
        f(h);
        h.clone()
    });
    let Some(path) = habits_path() else {
        return;
    };
    let text = match ron::ser::to_string_pretty(&h, ron::ser::PrettyConfig::default()) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("Привычки значков не записаны: {e}");
            return;
        }
    };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::editor::disk::write(&path, text));
    if let Err(e) = written {
        tracing::warn!("Привычки значков не записаны в «{}»: {e}", path.display());
    }
}

fn habits_now() -> Habits {
    with_habits(|h| h.clone())
}

// ---- Поиск ----

/// Значки по поиску и полке: свои (имя содержит набранное), потом набор.
pub(crate) fn icon_results(i: &IconPick) -> Vec<(String, bool)> {
    use reyvec_icons::{Set, game_icons, phosphor};
    let q = i.query.trim().to_lowercase();
    let ph = phosphor::PREFIX;
    let gi = game_icons::PREFIX;
    let shelf_dir = reyvec_files::engine_root();
    let category = match i.shelf {
        Shelf::Category(c) => reyvec_icons::CATEGORY_LIST.get(c),
        _ => None,
    };
    // Привычки: свои, из коллекций и из наборов вперемешку, в своём порядке.
    if matches!(i.shelf, Shelf::Favourites | Shelf::Recent) {
        let h = habits_now();
        // Поиск и здесь понимает русские слова и теги: «меч» находит `sword`.
        let found: std::collections::HashSet<String> = if q.is_empty() {
            Default::default()
        } else {
            let asked = Set::of(&q);
            let word = &q[asked.prefix().len()..];
            reyvec_icons::search(word, usize::MAX)
                .into_iter()
                .map(str::to_owned)
                .chain(
                    phosphor::search(shelf_dir, word, usize::MAX)
                        .into_iter()
                        .map(|n| format!("{ph}{n}")),
                )
                .chain(
                    game_icons::search(shelf_dir, word, usize::MAX)
                        .into_iter()
                        .map(|n| format!("{gi}{n}")),
                )
                .filter(|n| asked == Set::Lucide || Set::of(n) == asked)
                .collect()
        };
        let list = if i.shelf == Shelf::Favourites {
            h.favourites
        } else {
            h.recent
        };
        return list
            .into_iter()
            .filter(|n| i.exists(n) && (n.contains(&q) || found.contains(n)))
            .map(|n| {
                let own = i.file_of(&n).is_some();
                (n, own)
            })
            .collect();
    }
    // Свои и коллекции — по имени файла; в категориях их нет.
    let mut out: Vec<(String, bool)> = Vec::new();
    if matches!(i.shelf, Shelf::All | Shelf::Own) {
        out.extend(
            i.own
                .iter()
                .filter(|n| n.contains(&q))
                .map(|n| (n.clone(), true)),
        );
    }
    for (k, c) in i.kol.iter().enumerate() {
        if matches!(i.shelf, Shelf::All) || i.shelf == Shelf::Kol(k) {
            out.extend(
                c.icons
                    .iter()
                    .filter(|n| icon_collection::stem_of(n).is_some_and(|s| s.contains(&q)))
                    .map(|n| (n.clone(), true)),
            );
        }
    }
    if matches!(i.shelf, Shelf::Own | Shelf::Kol(_)) {
        return out;
    }
    let set: Vec<String> = match i.set() {
        Set::Phosphor => {
            let q = q.strip_prefix(ph).unwrap_or(&q);
            phosphor::search(shelf_dir, q, usize::MAX)
                .into_iter()
                .filter(|n| category.is_none_or(|c| phosphor::in_category(shelf_dir, n, c)))
                .map(|n| format!("{ph}{n}"))
                .collect()
        }
        Set::Game => {
            let q = q.strip_prefix(gi).unwrap_or(&q);
            game_icons::search(shelf_dir, q, usize::MAX)
                .into_iter()
                .filter(|n| category.is_none_or(|c| game_icons::in_category(n, c)))
                .map(|n| format!("{gi}{n}"))
                .collect()
        }
        Set::Lucide => reyvec_icons::search(&q, usize::MAX)
            .into_iter()
            .filter(|n| !i.own.iter().any(|o| o == n))
            .filter(|n| category.is_none_or(|c| reyvec_icons::in_category(n, c)))
            .map(str::to_owned)
            .collect(),
    };
    out.extend(set.into_iter().map(|n| (n, false)));
    out
}

/// Категории, где у набора сейчас есть значки.
fn shelves(i: &IconPick) -> Vec<usize> {
    let set = i.set();
    reyvec_icons::CATEGORY_LIST
        .iter()
        .enumerate()
        .filter(|(_, c)| match set {
            reyvec_icons::Set::Lucide => !c.lucide.is_empty(),
            reyvec_icons::Set::Phosphor => !c.phosphor.is_empty(),
            reyvec_icons::Set::Game => !c.game.is_empty(),
        })
        .map(|(n, _)| n)
        .collect()
}

// ---- Рисование ----

/// Поле поиска значка; `focus` — поставить в него курсор.
pub(crate) fn search_field(ui: &mut Ui, i: &mut IconPick, focus: bool) {
    search_field_wide(ui, i, focus, PICK_WIDTH - 16.0);
}

/// Поле поиска шириной `width`.
pub(crate) fn search_field_wide(ui: &mut Ui, i: &mut IconPick, focus: bool, width: f32) {
    let r = ui.add(
        crate::editor::widgets::line(&mut i.query)
            .hint_text("Поиск: меч, сердце, sword; ph:меч — Phosphor, gi:меч — игровые")
            .desired_width(width),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Поиск значка"));
    if focus {
        r.request_focus();
    }
}

const FAVOURITE_HINT: &str = "Правый щелчок — в «Избранное» или убрать оттуда";

/// Одна клетка: свой значок картинкой, из набора — по имени. Правый щелчок —
/// в «Избранное» или из него.
fn cell(ui: &mut Ui, i: &IconPick, name: &str, own: bool, size: f32, star: bool) -> egui::Response {
    let on = name == i.name;
    let label = match icon_collection::stem_of(name) {
        Some(stem) => format!(
            "{stem} (из коллекции {})",
            &name[icon_collection::PREFIX.len()..name.len() - stem.len() - 1]
        ),
        None if own => format!("{name} (свой, ui/icons)"),
        None => name.to_owned(),
    };
    if on {
        let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(size, size));
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    }
    let r = if own {
        let tex = i
            .file_of(name)
            .and_then(|f| super::ui_screens::quick_thumb(ui.ctx(), &f));
        match tex {
            Some(t) => ui.add(
                egui::Button::image(
                    egui::Image::new(&t).fit_to_exact_size(vec2(size - 6.0, size - 6.0)),
                )
                .selected(on)
                .frame(false),
            ),
            None => ui.add(egui::Button::selectable(on, name)),
        }
    } else {
        // Проверка Д.3: «Размер» в библиотеке растит и сам значок, а не только клетку.
        let icon = (size * 0.6)
            .round()
            .max(crate::editor::icons::SIZE.min(size - 4.0));
        crate::editor::icons::button_drawn(ui, name, size, icon, name, FAVOURITE_HINT, true)
    };
    if star {
        ui.painter().text(
            r.rect.right_top() + vec2(-1.0, 1.0),
            egui::Align2::RIGHT_TOP,
            "★",
            egui::FontId::proportional(8.0),
            ACCENT,
        );
    }
    // У значка из набора подсказку уже показывает сама кнопка: вторая была лишней.
    let r = if own {
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        r.on_hover_text(format!("{label}\n{FAVOURITE_HINT}"))
    } else {
        r
    };
    if r.secondary_clicked() {
        change_habits(|h| h.flip_favourite(name));
    }
    r
}

/// Строка «Недавние» или «Избранное» (пустая не рисуется). Выбранный значок.
fn habit_row(
    ui: &mut Ui,
    i: &IconPick,
    title: &str,
    list: &[String],
    fav: &[String],
) -> Option<String> {
    let list: Vec<&String> = list.iter().filter(|n| i.exists(n)).collect();
    if list.is_empty() {
        return None;
    }
    let mut chosen = None;
    ui.label(RichText::new(title).small().color(TEXT_DIM));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for n in list {
            let own = i.file_of(n).is_some();
            let r = cell(ui, i, n, own, 26.0, fav.contains(n));
            if r.clicked() {
                chosen = Some(n.clone());
            }
        }
    });
    chosen
}

/// Строка «Избранное»; выбранный в ней значок.
fn favourite_row(ui: &mut Ui, i: &IconPick) -> Option<String> {
    let h = habits_now();
    habit_row(ui, i, "Избранное", &h.favourites, &h.favourites)
}

/// Значок в «Избранном».
pub(crate) fn is_favourite(name: &str) -> bool {
    habits_now().favourites.iter().any(|n| n == name)
}

/// Добавить в «Избранное» или убрать.
pub(crate) fn flip_favourite(name: &str) {
    change_habits(|h| h.flip_favourite(name));
}

/// Значок выбран: в «Недавние».
pub(crate) fn remember(name: &str) {
    change_habits(|h| h.used(name));
}

/// Список полок слева шириной `width`, высотой `height`.
pub(crate) fn shelf_list(ui: &mut Ui, i: &mut IconPick, width: f32, height: f32) {
    ui.vertical(|ui| {
        ui.set_width(width);
        egui::ScrollArea::vertical()
            .id_salt("icon-shelves")
            .max_height(height)
            .show(ui, |ui| {
                ui.set_width(width - 10.0);
                let cats = shelves(i);
                let has_own = !i.own.is_empty();
                let kols: Vec<String> = i.kol.iter().map(|c| c.name.clone()).collect();
                let mut shelf = |ui: &mut Ui, s: Shelf, text: &str| {
                    if ui.selectable_label(i.shelf == s, text).clicked() {
                        i.shelf = s;
                    }
                };
                shelf(ui, Shelf::Favourites, "★ Избранное");
                shelf(ui, Shelf::Recent, "Недавние");
                ui.separator();
                shelf(ui, Shelf::All, "Все");
                if has_own {
                    shelf(ui, Shelf::Own, "Свои (ui/icons)");
                }
                for (k, name) in kols.iter().enumerate() {
                    shelf(ui, Shelf::Kol(k), &format!("Коллекция «{name}»"));
                }
                for c in cats {
                    shelf(ui, Shelf::Category(c), reyvec_icons::CATEGORY_LIST[c].name);
                }
            });
    });
}

/// Сетка найденного шириной `width`, высотой `height`, клетка `cell_size`: рисуются
/// только видимые строки. Щёлкнутый значок.
pub(crate) fn grid(
    ui: &mut Ui,
    i: &IconPick,
    width: f32,
    height: f32,
    cell_size: f32,
) -> Option<String> {
    grid_of(ui, i, &icon_results(i), width, height, cell_size)
}

/// Сетка из готового списка `found` (значок, свой ли).
fn grid_of(
    ui: &mut Ui,
    i: &IconPick,
    found: &[(String, bool)],
    width: f32,
    height: f32,
    cell_size: f32,
) -> Option<String> {
    let fav = habits_now().favourites;
    let mut chosen = None;
    ui.vertical(|ui| {
        ui.set_width(width);
        if found.is_empty() {
            let searched = !i.query.trim().is_empty();
            let text = match i.shelf {
                Shelf::Favourites | Shelf::Recent if searched => {
                    "На этой полке такого нет: поищите во «Все»"
                }
                Shelf::Favourites => {
                    "В избранном пусто: звёздочка у значка или правый щелчок по нему"
                }
                Shelf::Recent => "Недавних нет: выбранные значки появятся здесь",
                _ => "Ничего не нашлось: попробуйте другое слово или по-английски",
            };
            ui.label(RichText::new(text).small().color(MUTED));
            return;
        }
        ui.label(
            RichText::new(format!("{} шт.", found.len()))
                .small()
                .color(MUTED),
        );
        let cols = ((width - 12.0) / (cell_size + 2.0)).floor().max(1.0) as usize;
        let rows = found.len().div_ceil(cols);
        egui::ScrollArea::vertical()
            .id_salt("icon-grid")
            .max_height(height - 18.0)
            .auto_shrink([false, true])
            .show_rows(ui, cell_size + 2.0, rows, |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                        for (n, own) in found.iter().skip(row * cols).take(cols) {
                            let star = fav.contains(n);
                            if cell(ui, i, n, *own, cell_size - 2.0, star).clicked() {
                                chosen = Some(n.clone());
                            }
                        }
                    });
                }
            });
    });
    chosen
}

/// Базовые значки, какие есть в наборе.
fn base_icons() -> Vec<(String, bool)> {
    BASE_ICONS
        .iter()
        .filter(|n| reyvec_icons::has(n))
        .map(|n| ((*n).to_owned(), false))
        .collect()
}

/// Всё окно выбора под полем поиска (Зн.5): пока поиск пуст — «Избранное» и базовые
/// значки, набрали слово — все найденные. `true` — выбрали другой значок.
pub(crate) fn icon_grid(ui: &mut Ui, i: &mut IconPick) -> bool {
    // Полки — только в библиотеке: здесь всегда все наборы.
    i.shelf = Shelf::All;
    let width = PICK_WIDTH - 16.0;
    let mut chosen = None;
    if i.query.trim().is_empty() {
        chosen = favourite_row(ui, i);
        ui.label(RichText::new("Базовые").small().color(TEXT_DIM));
        if let Some(n) = grid_of(ui, i, &base_icons(), width, GRID_HEIGHT * 0.6, CELL) {
            chosen = Some(n);
        }
    } else if let Some(n) = grid(ui, i, width, GRID_HEIGHT, CELL) {
        chosen = Some(n);
    }
    if ui
        .button("Библиотека значков…")
        .on_hover_text("Панель внизу окна: категории, все наборы, предпросмотр и настройки значка")
        .clicked()
    {
        super::icon_library::ask_open(ui.ctx());
        // Маленькое окно закрывается: дальше выбор в панели внизу.
        ui.close();
    }
    let Some(n) = chosen else {
        return false;
    };
    match i.take(n) {
        Ok(n) if n != i.name => {
            remember(&n);
            i.name = n;
            true
        }
        Ok(_) => false,
        Err(e) => {
            tracing::warn!("{e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habits_remember_recent_and_favourites() {
        let mut h = Habits::default();
        for n in 0..20 {
            h.used(&format!("i{n}"));
        }
        h.used("i5");
        assert_eq!(h.recent.len(), RECENT);
        assert_eq!(h.recent[0], "i5", "последний — первым, без повтора");
        assert_eq!(h.recent.iter().filter(|n| *n == "i5").count(), 1);
        h.flip_favourite("heart");
        h.flip_favourite("sword");
        h.flip_favourite("heart");
        assert_eq!(h.favourites, ["sword"]);
    }

    /// «меч» в «Избранном» находит `sword`: раньше там искали только по имени и писали,
    /// что избранное пустое.
    #[test]
    fn favourites_are_searched_in_russian() {
        change_habits(|h| {
            h.favourites = vec![
                "sword".into(),
                "heart".into(),
                "ph:sword".into(),
                "gi:broadsword".into(),
            ];
        });
        let mut i = IconPick::new("star", None);
        i.shelf = Shelf::Favourites;
        let names =
            |i: &IconPick| -> Vec<String> { icon_results(i).into_iter().map(|(n, _)| n).collect() };
        i.query = "меч".into();
        assert_eq!(names(&i), ["sword", "ph:sword", "gi:broadsword"]);
        i.query = "ph:меч".into();
        assert_eq!(names(&i), ["ph:sword"]);
        i.query = "gi:меч".into();
        assert_eq!(names(&i), ["gi:broadsword"]);
        i.query.clear();
        assert_eq!(names(&i).len(), 4);
    }

    /// Базовые значки окна выбора все есть в Lucide (имена не устарели).
    #[test]
    fn base_icons_exist() {
        for n in BASE_ICONS {
            assert!(reyvec_icons::has(n), "нет значка «{n}»");
        }
        assert_eq!(base_icons().len(), BASE_ICONS.len());
    }

    #[test]
    fn categories_narrow_the_grid_and_show_everything() {
        let mut i = IconPick::new("star", None);
        let all = icon_results(&i).len();
        assert!(all > 2000, "все значки Lucide, не первые 60: {all}");
        let games = reyvec_icons::CATEGORY_LIST
            .iter()
            .position(|c| c.name == "Игры")
            .unwrap();
        i.shelf = Shelf::Category(games);
        let found = icon_results(&i);
        assert!(found.iter().any(|(n, _)| n == "sword"));
        assert!(found.len() < all / 5);
        // Поиск внутри категории.
        i.query = "dice".into();
        assert!(
            icon_results(&i)
                .iter()
                .all(|(n, _)| n.contains("dice")
                    || reyvec_icons::words(n).any(|w| w.contains("dice")))
        );
        // Зн.2: по-русски, и внутри категории тоже.
        i.query = "меч".into();
        assert!(icon_results(&i).iter().any(|(n, _)| n == "sword"));
        i.shelf = Shelf::All;
        i.query = "ph:меч".into();
        assert!(icon_results(&i).iter().any(|(n, _)| n == "ph:sword"));
        // Phosphor: свои категории, «Офис» есть только у него.
        i.query = "ph:".into();
        let office = reyvec_icons::CATEGORY_LIST
            .iter()
            .position(|c| c.name == "Офис")
            .unwrap();
        assert!(shelves(&i).contains(&office));
        i.query.clear();
        assert!(!shelves(&i).contains(&office));
        // Игровые значки game-icons.net: `gi:` в поиске, свои категории («Оружие»).
        i.query = "gi:меч".into();
        assert!(icon_results(&i).iter().any(|(n, _)| n == "gi:broadsword"));
        let weapons = reyvec_icons::CATEGORY_LIST
            .iter()
            .position(|c| c.name == "Оружие")
            .unwrap();
        assert!(shelves(&i).contains(&weapons) && !shelves(&i).contains(&office));
        i.shelf = Shelf::Category(weapons);
        i.query = "gi:".into();
        let found = icon_results(&i);
        assert!(found.len() > 100 && found.iter().all(|(n, _)| n.starts_with("gi:")));
        assert!(found.iter().any(|(n, _)| n == "gi:crossed-swords"));
        // Переключатель библиотеки: без приставки — тот же набор.
        i.query.clear();
        i.prefer = reyvec_icons::Set::Game;
        assert!(icon_results(&i).iter().all(|(n, _)| n.starts_with("gi:")));
        assert!(i.exists("gi:broadsword") && !i.exists("gi:no-such"));
    }
}
