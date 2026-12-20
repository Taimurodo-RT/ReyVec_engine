//! Меню «Добавить блок» (вариант А, Роман 2026-12-16): широкое окно. Сверху поиск, слева
//! группы со значками и числом пунктов, в середине плитки со значками, справа снимок
//! показанного пункта, подсказка, текст для файла, «Вставить» и ★ «В избранное».
//!
//! Щелчок по плитке ставит блок внутрь выбранного или после него и закрывает меню, плитку можно
//! перетащить на дерево или на экран, Enter в поиске ставит первый найденный. Наведение
//! показывает пункт справа. «Недавние» и «Избранное» помнятся в
//! `settings/add-block.ron` рядом с программой, как привычки библиотеки значков.

use serde::{Deserialize, Serialize};

use super::elements::{LibItem, lib_items, make_own, shot_text};
use super::templates::{self, pieces};
use super::*;
use crate::editor::menu;

/// Ширина окна меню.
pub(super) const WIDTH: f32 = 840.0;
/// Ширина столбца групп.
const GROUPS_W: f32 = 188.0;
/// Плитка пункта.
const TILE: egui::Vec2 = egui::Vec2::new(94.0, 78.0);
/// Плиток в ряд.
const COLUMNS: usize = 4;
/// Ширина панели справа.
const SIDE_W: f32 = 232.0;
/// Высота середины (плитки прокручиваются).
const BODY_H: f32 = 420.0;
/// Сколько помнить недавних.
const RECENT: usize = 12;

/// Группа меню.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AddGroup {
    Recent,
    Favourites,
    #[default]
    Layout,
    Text,
    Buttons,
    Input,
    Bars,
    Ready,
    Elements,
    Pieces,
}

impl AddGroup {
    const ALL: [AddGroup; 10] = [
        AddGroup::Recent,
        AddGroup::Favourites,
        AddGroup::Layout,
        AddGroup::Text,
        AddGroup::Buttons,
        AddGroup::Input,
        AddGroup::Bars,
        AddGroup::Ready,
        AddGroup::Elements,
        AddGroup::Pieces,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            AddGroup::Recent => "Недавние",
            AddGroup::Favourites => "Избранное",
            AddGroup::Layout => "Раскладка",
            AddGroup::Text => "Текст и картинки",
            AddGroup::Buttons => "Кнопки",
            AddGroup::Input => "Ввод и настройки",
            AddGroup::Bars => "Полоски",
            AddGroup::Ready => "Готовые наборы",
            AddGroup::Elements => "Элементы библиотеки",
            AddGroup::Pieces => "Мои куски",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            AddGroup::Recent => "clock",
            AddGroup::Favourites => "star",
            AddGroup::Layout => "layout-dashboard",
            AddGroup::Text => "type",
            AddGroup::Buttons => "mouse-pointer-click",
            AddGroup::Input => "sliders-horizontal",
            AddGroup::Bars => "battery-medium",
            AddGroup::Ready => "boxes",
            AddGroup::Elements => "library",
            AddGroup::Pieces => "puzzle",
        }
    }

    /// Что сказать, когда в группе пусто.
    fn empty(self) -> &'static str {
        match self {
            AddGroup::Recent => "Пока пусто: здесь появятся блоки, которые вы ставили",
            AddGroup::Favourites => "Пока пусто: выберите пункт и нажмите ★ справа",
            AddGroup::Pieces => {
                "Пока нет: выберите блок на холсте и «В библиотеку…» в панели справа"
            }
            _ => "Пусто",
        }
    }
}

/// Состояние меню между кадрами.
#[derive(Default)]
pub(super) struct AddMenu {
    /// Выбранная группа (`None` — ещё не выбирали: «Недавние», если там что-то есть).
    group: Option<AddGroup>,
    query: String,
    /// Ключ пункта, который показан справа.
    shown: Option<String>,
    /// Кадр, в котором меню рисовалось последний раз: пропуск — меню открыли заново.
    pass: u64,
    /// Щёлкнули группу: вернуть курсор в поиск.
    refocus: bool,
}

/// Пункт меню.
#[derive(Clone, Debug)]
struct Entry {
    /// Ключ для «Недавних» и «Избранного»: `b:` блок, `e:` элемент, `p:` свой кусок.
    key: String,
    name: String,
    hint: String,
    /// Текст, который встаёт в файл.
    text: String,
    group: AddGroup,
    icon: &'static str,
    /// Строка под подсказкой: чей пункт и где лежит.
    note: String,
    /// Системный элемент библиотеки: можно «Сделать своим».
    element: Option<LibItem>,
}

/// Все пункты: блоки, готовые наборы, элементы библиотеки, свои куски.
fn entries(
    dir: Option<&Path>,
    read: &mut dyn FnMut(&Path) -> Option<std::rc::Rc<str>>,
) -> Vec<Entry> {
    let mut out: Vec<Entry> = LIBRARY
        .iter()
        .chain(&READY)
        .map(|b| Entry {
            key: format!("b:{}", b.name),
            name: b.name.to_owned(),
            hint: b.hint.to_owned(),
            text: b.text.to_owned(),
            group: b.group,
            icon: b.icon,
            note: String::new(),
            element: None,
        })
        .collect();
    for item in lib_items(dir, read) {
        out.push(Entry {
            key: format!("e:{}", item.piece.name),
            name: item.piece.name.clone(),
            hint: item.piece.hint.clone(),
            text: item.piece.call.clone(),
            group: AddGroup::Elements,
            icon: "component",
            note: if item.own {
                format!("Свой: ui/{}/ — главнее системного", templates::PIECES)
            } else {
                "Системный: правая кнопка — «Сделать своим»".to_owned()
            },
            element: (!item.own).then_some(item),
        });
    }
    if let Some(dir) = dir {
        for p in pieces(dir) {
            out.push(Entry {
                key: format!("p:{}", p.name),
                note: format!("Свой кусок: ui/{}/{}.rui", templates::PIECES, p.name),
                hint: String::new(),
                name: p.name,
                text: p.text,
                group: AddGroup::Pieces,
                icon: "puzzle",
                element: None,
            });
        }
    }
    out
}

/// Пункты по поиску: имя, подсказка или текст содержат набранное; сначала те, чьё имя
/// с него начинается.
fn found<'a>(all: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<(u8, &Entry)> = all
        .iter()
        .filter_map(|e| {
            let name = e.name.to_lowercase();
            if name.starts_with(&q) {
                Some((0, e))
            } else if name.contains(&q)
                || e.hint.to_lowercase().contains(&q)
                || e.text.to_lowercase().contains(&q)
            {
                Some((1, e))
            } else {
                None
            }
        })
        .collect();
    out.sort_by_key(|(rank, _)| *rank);
    out.into_iter().map(|(_, e)| e).collect()
}

/// Пункты группы (для «Недавних» и «Избранного» — по ключам привычек, по порядку).
fn in_group<'a>(all: &'a [Entry], group: AddGroup, habits: &Habits) -> Vec<&'a Entry> {
    let keys = match group {
        AddGroup::Recent => &habits.recent,
        AddGroup::Favourites => &habits.favourites,
        _ => return all.iter().filter(|e| e.group == group).collect(),
    };
    keys.iter()
        .filter_map(|k| all.iter().find(|e| &e.key == k))
        .collect()
}

impl UiScreens {
    /// Меню «Добавить блок». `true` — блок поставлен, меню закрыть.
    pub(super) fn add_menu(&mut self, ui: &mut Ui) -> bool {
        let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
            return false;
        };
        let selected = self.open.as_ref().and_then(|o| o.selected.clone());
        let target = default_place(screen, selected.as_deref());
        let dir = self.dir.clone();
        let shelf = &self.shelf;
        let all = entries(dir.as_deref(), &mut |p| shelf.text(p));
        let habits = habits_now();
        let pass = ui.ctx().cumulative_pass_nr();
        let state = &mut self.add_menu;
        let opened = state.pass + 1 < pass;
        state.pass = pass;
        if opened {
            state.query.clear();
        }
        let group = state.group.unwrap_or(if habits.recent.is_empty() {
            AddGroup::Layout
        } else {
            AddGroup::Recent
        });

        let mut insert: Option<String> = None;
        let mut used: Option<String> = None;
        let mut made: Option<LibItem> = None;
        let mut star: Option<String> = None;

        // Поиск. Enter спрашивается до поля: поле съедает нажатие.
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let search = ui.add(
            crate::editor::widgets::line(&mut state.query)
                .hint_text("Поиск блока: кнопка, полоска, Slider…")
                .desired_width(f32::INFINITY),
        );
        // Курсор в поиске, пока он не нужен другому полю: щёлкнул плитку — можно сразу
        // набирать следующее.
        if opened || state.refocus || ui.memory(|m| m.focused().is_none()) {
            search.request_focus();
            state.refocus = false;
        }
        let searching = !state.query.trim().is_empty();
        let list: Vec<&Entry> = if searching {
            found(&all, &state.query)
        } else {
            in_group(&all, group, &habits)
        };
        if enter
            && (search.lost_focus() || search.has_focus())
            && let Some(first) = list.first()
        {
            insert = Some(first.text.clone());
            used = Some(first.key.clone());
        }
        ui.add_space(GAP_M);

        ui.horizontal_top(|ui| {
            // Группы.
            ui.allocate_ui_with_layout(
                vec2(GROUPS_W, BODY_H),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for g in AddGroup::ALL {
                        let count = in_group(&all, g, &habits).len();
                        if group_row(ui, g, count, !searching && g == group).clicked() {
                            state.group = Some(g);
                            state.query.clear();
                            state.refocus = true;
                        }
                    }
                },
            );
            ui.separator();

            // Плитки.
            let mid_w = COLUMNS as f32 * (TILE.x + GAP_S);
            ui.allocate_ui_with_layout(
                vec2(mid_w, BODY_H),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let title = if searching {
                        format!("Найдено: {}", list.len())
                    } else {
                        group.title().to_owned()
                    };
                    ui.label(RichText::new(title).color(TEXT_DIM));
                    ui.add_space(GAP_S);
                    if list.is_empty() {
                        ui.label(
                            RichText::new(if searching {
                                "Ничего не нашлось. Попробуйте другое слово."
                            } else {
                                group.empty()
                            })
                            .small()
                            .color(MUTED),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("add-menu-tiles")
                        .max_height(BODY_H - 28.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP_S, GAP_S);
                            for row in list.chunks(COLUMNS) {
                                ui.horizontal(|ui| {
                                    for e in row {
                                        let on = state.shown.as_deref() == Some(e.key.as_str());
                                        let r = tile(ui, e, on, target.is_some());
                                        if r.hovered() {
                                            state.shown = Some(e.key.clone());
                                        }
                                        r.dnd_set_drag_payload(Dragged::New(e.text.clone()));
                                        if r.drag_started() {
                                            used = Some(e.key.clone());
                                        }
                                        if r.clicked() && target.is_some() {
                                            insert = Some(e.text.clone());
                                            used = Some(e.key.clone());
                                        }
                                        menu::show(&r, |m| {
                                            let fav = habits.favourites.contains(&e.key);
                                            if m.item(
                                                "star",
                                                if fav {
                                                    "Убрать из избранного"
                                                } else {
                                                    "В избранное"
                                                },
                                            )
                                            .clicked()
                                            {
                                                star = Some(e.key.clone());
                                            }
                                            if e.group == AddGroup::Elements
                                                && m.item("copy-plus", "Сделать своим")
                                                    .enabled(e.element.is_some())
                                                    .hint(if e.element.is_none() {
                                                        "Уже свой. Удалите файл в ui/library — \
                                                         станет системным"
                                                    } else {
                                                        "Копия в ui/library: её можно менять, \
                                                         она главнее системной"
                                                    })
                                                    .clicked()
                                            {
                                                made = e.element.clone();
                                            }
                                        });
                                    }
                                });
                            }
                        });
                },
            );
            ui.separator();

            // Показанный пункт.
            ui.allocate_ui_with_layout(
                vec2(SIDE_W, BODY_H),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let shown = state
                        .shown
                        .as_deref()
                        .and_then(|k| all.iter().find(|e| e.key == k))
                        .or(list.first().copied());
                    let Some(e) = shown else {
                        ui.label(
                            RichText::new("Наведите на плитку — здесь будет снимок и подсказка")
                                .small()
                                .color(MUTED),
                        );
                        return;
                    };
                    let quads = preview(ui.ctx(), dir.as_deref(), &e.text);
                    paint_preview(ui, &quads);
                    ui.add_space(GAP_M);
                    ui.label(RichText::new(&e.name).strong().color(TEXT));
                    if !e.hint.is_empty() {
                        ui.label(RichText::new(&e.hint).small().color(TEXT_DIM));
                    }
                    ui.add_space(GAP_S);
                    code_box(ui, &e.text);
                    if !e.note.is_empty() {
                        ui.label(RichText::new(&e.note).small().color(MUTED));
                    }
                    ui.add_space(GAP_M);
                    ui.horizontal(|ui| {
                        let go = ui
                            .add_enabled(
                                target.is_some(),
                                egui::Button::new(RichText::new("Вставить").color(ON_ACCENT))
                                    .fill(ACCENT)
                                    .min_size(vec2(SIDE_W - 44.0, BUTTON_HEIGHT)),
                            )
                            .on_hover_text("Внутрь выбранного блока или после него");
                        if go.clicked() {
                            insert = Some(e.text.clone());
                            used = Some(e.key.clone());
                        }
                        let fav = habits.favourites.contains(&e.key);
                        let r = named_icon(
                            ui,
                            "star",
                            BUTTON_HEIGHT,
                            if fav {
                                "Убрать из избранного"
                            } else {
                                "В избранное"
                            },
                            "",
                            true,
                        );
                        if fav {
                            ui.painter().rect_stroke(
                                r.rect,
                                RADIUS_S,
                                Stroke::new(1.0, ACCENT),
                                StrokeKind::Inside,
                            );
                        }
                        if r.clicked() {
                            star = Some(e.key.clone());
                        }
                    });
                },
            );
        });

        if let Some(k) = star {
            change_habits(|h| h.flip_favourite(&k));
        }
        if let Some(k) = used {
            change_habits(|h| h.used(&k));
        }
        if let (Some(piece), Some(dir)) = (made, dir.as_deref()) {
            let note = match make_own(dir, &piece.piece) {
                Ok(_) => format!(
                    "«{}» теперь свой: ui/{}/{}.rui",
                    piece.piece.name,
                    templates::PIECES,
                    piece.piece.name
                ),
                Err(e) => e,
            };
            if let Some(o) = self.open.as_mut() {
                o.note = Some(note);
            }
        }
        match (insert, target) {
            (Some(text), Some(place)) => {
                self.run(vec![Op::Insert(place, text)]);
                true
            }
            _ => false,
        }
    }
}

/// Строка группы: значок, название, число пунктов справа.
fn group_row(ui: &mut Ui, g: AddGroup, count: usize, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(GROUPS_W, ROW_HEIGHT + 2.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, g.title()));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let fg = if on { Color32::WHITE } else { TEXT_DIM };
    crate::editor::icons::paint(
        p,
        pos2(rect.left() + 16.0, rect.center().y),
        g.icon(),
        if on { ACCENT } else { MUTED },
    );
    p.text(
        pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        g.title(),
        egui::FontId::proportional(FONT_BODY),
        fg,
    );
    if count > 0 {
        p.text(
            pos2(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count.to_string(),
            egui::FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    r
}

/// Плитка пункта: значок и название под ним. Показанный справа обведён.
fn tile(ui: &mut Ui, e: &Entry, on: bool, enabled: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &e.name));
    let p = ui.painter();
    let bg = if r.hovered() { HOVER } else { CARD };
    p.rect_filled(rect, RADIUS_S, bg);
    p.rect_stroke(
        rect,
        RADIUS_S,
        Stroke::new(1.0, if on { ACCENT } else { BORDER }),
        StrokeKind::Inside,
    );
    crate::editor::icons::paint_sized(
        p,
        pos2(rect.center().x, rect.top() + 24.0),
        24.0,
        e.icon,
        if enabled { ACCENT } else { MUTED },
    );
    let galley = p.layout(
        e.name.clone(),
        egui::FontId::proportional(FONT_SMALL),
        if enabled { TEXT } else { MUTED },
        rect.width() - 8.0,
    );
    let top = pos2(rect.center().x - galley.size().x / 2.0, rect.top() + 44.0);
    p.with_clip_rect(rect).galley(top, galley, TEXT);
    r
}

/// Снимок блока для панели справа: собирается один раз на текст блока.
fn preview(
    ctx: &egui::Context,
    dir: Option<&Path>,
    text: &str,
) -> std::sync::Arc<Vec<([f32; 4], Color32, f32)>> {
    let id = egui::Id::unique(("add-menu-shot", text, dir));
    if let Some(q) =
        ctx.data_mut(|d| d.get_temp::<std::sync::Arc<Vec<([f32; 4], Color32, f32)>>>(id))
    {
        return q;
    }
    let q = std::sync::Arc::new(shot_text(dir, text));
    ctx.data_mut(|d| d.insert_temp(id, q.clone()));
    q
}

/// Снимок в рамке шириной панели.
fn paint_preview(ui: &mut Ui, quads: &[([f32; 4], Color32, f32)]) {
    let size = vec2(SIDE_W, SIDE_W * 9.0 / 16.0);
    let (pic, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(pic, 4, Color32::from_rgb(14, 16, 21));
    let clip = p.with_clip_rect(pic);
    for (q, color, radius) in quads {
        let r = Rect::from_min_max(
            pos2(pic.left() + q[0] * size.x, pic.top() + q[1] * size.y),
            pos2(pic.left() + q[2] * size.x, pic.top() + q[3] * size.y),
        );
        clip.rect_filled(r, radius * size.x, *color);
    }
    if quads.is_empty() {
        p.text(
            pic.center(),
            egui::Align2::CENTER_CENTER,
            "нет снимка",
            egui::FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    p.rect_stroke(pic, 4, Stroke::new(1.0, BORDER), StrokeKind::Outside);
}

/// Текст блока для файла: первые строки моноширинным.
fn code_box(ui: &mut Ui, text: &str) {
    const LINES: usize = 7;
    let mut shown: String = text.lines().take(LINES).collect::<Vec<_>>().join("\n");
    if text.lines().count() > LINES {
        shown.push_str("\n…");
    }
    egui::Frame::new()
        .fill(BG)
        .corner_radius(RADIUS_S)
        .inner_margin(PAD_FIELD)
        .show(ui, |ui| {
            ui.set_width(SIDE_W - 16.0);
            ui.label(RichText::new(shown).monospace().small().color(TEXT_DIM));
        });
}

// ---- Привычки: «Недавние» и «Избранное» ----

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Habits {
    #[serde(default)]
    recent: Vec<String>,
    #[serde(default)]
    favourites: Vec<String>,
}

impl Habits {
    /// Пункт поставлен: в начало «Недавних», без повторов.
    fn used(&mut self, key: &str) {
        self.recent.retain(|k| k != key);
        self.recent.insert(0, key.to_owned());
        self.recent.truncate(RECENT);
    }

    fn flip_favourite(&mut self, key: &str) {
        if let Some(i) = self.favourites.iter().position(|k| k == key) {
            self.favourites.remove(i);
        } else {
            self.favourites.push(key.to_owned());
        }
    }
}

/// `settings/add-block.ron` рядом с программой; в тестах — только в памяти.
fn habits_path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("settings").join("add-block.ron"))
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

/// В тестах у каждого потока свои привычки: тесты идут разом.
#[cfg(test)]
fn with_habits<R>(f: impl FnOnce(&mut Habits) -> R) -> R {
    thread_local! {
        static H: std::cell::RefCell<Habits> = std::cell::RefCell::default();
    }
    H.with(|h| f(&mut h.borrow_mut()))
}

fn habits_now() -> Habits {
    with_habits(|h| h.clone())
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
            tracing::warn!("Привычки «Добавить блок» не записаны: {e}");
            return;
        }
    };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::editor::disk::write(&path, text));
    if let Err(e) = written {
        tracing::warn!(
            "Привычки «Добавить блок» не записаны в «{}»: {e}",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_has_a_group_and_an_icon() {
        let all = entries(None, &mut |_| None);
        for e in &all {
            assert!(
                reyvec_icons::has(e.icon),
                "нет значка «{}» у «{}»",
                e.icon,
                e.name
            );
            assert!(
                !matches!(e.group, AddGroup::Recent | AddGroup::Favourites),
                "{}",
                e.name
            );
        }
        for g in AddGroup::ALL {
            assert!(reyvec_icons::has(g.icon()), "{}", g.title());
        }
        // Каждая постоянная группа не пуста (кроме своих кусков без проекта).
        for g in [
            AddGroup::Layout,
            AddGroup::Text,
            AddGroup::Buttons,
            AddGroup::Input,
            AddGroup::Bars,
            AddGroup::Ready,
            AddGroup::Elements,
        ] {
            assert!(all.iter().any(|e| e.group == g), "{}", g.title());
        }
    }

    #[test]
    fn search_puts_names_that_start_with_the_word_first() {
        let all = entries(None, &mut |_| None);
        let names: Vec<&str> = found(&all, "кноп")
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names[..3], ["Кнопка", "Кнопка со значком", "Кнопка-значок"]);
        // По тексту блока тоже ищется.
        let slider: Vec<&str> = found(&all, "slider")
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(
            slider.contains(&"Ползунок") && slider.contains(&"Громкость"),
            "{slider:?}"
        );
        assert!(found(&all, "абракадабра").is_empty());
    }

    #[test]
    fn recent_keeps_the_last_used_first_without_repeats() {
        let mut h = Habits::default();
        for k in ["b:Текст", "b:Кнопка", "b:Текст"] {
            h.used(k);
        }
        assert_eq!(h.recent, ["b:Текст", "b:Кнопка"]);
        for i in 0..20 {
            h.used(&format!("b:{i}"));
        }
        assert_eq!(h.recent.len(), RECENT);
        h.flip_favourite("b:Окно");
        h.flip_favourite("b:Меню");
        h.flip_favourite("b:Окно");
        assert_eq!(h.favourites, ["b:Меню"]);
        let all = entries(None, &mut |_| None);
        let fav: Vec<&str> = in_group(&all, AddGroup::Favourites, &h)
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(fav, ["Меню"]);
    }
}
