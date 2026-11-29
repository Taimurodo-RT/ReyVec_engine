//! Вкладка «Данные» (Д.1, docs/game-data.md): таблицы данных игры, как CastleDB у Dead
//! Cells. Слева — дерево таблиц папки `data/` с поиском, посередине — открытая таблица
//! листом (строки и столбцы) или карточкой одной строки, справа — столбцы таблицы и
//! настройка выбранного столбца, ниже — ошибки таблицы.
//!
//! Правки сохраняются сами через секунду. Ctrl+Z / Ctrl+Y вне поля — шаг назад и вперёд
//! (буквы одного поля подряд — один шаг).

mod cells;
mod columns;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, Frame, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, TextEdit, Ui,
    UiBuilder, vec2,
};
use reyvec_data::{Data, Kind, Problem, Row, Table, Value, valid_id, write_table};

use super::theme::*;

/// Ширина левой и правой панелей.
const SIDEBAR: f32 = 260.0;
const RIGHTBAR: f32 = 320.0;
/// Через сколько секунд после правки сохранять.
const AUTOSAVE_S: f64 = 1.0;
/// Сколько шагов отмены помнить у таблицы.
const UNDO_LIMIT: usize = 100;

/// Что вкладка просит у редактора.
pub(crate) enum DataOut {
    Log(Color32, String),
}

/// Как показана таблица.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Sheet,
    Card,
}

/// Состояние вкладки «Данные».
pub(crate) struct DataUi {
    /// Папка `data/` проекта.
    dir: Option<PathBuf>,
    loaded_for: Option<PathBuf>,
    data: Data,
    problems: Vec<Problem>,
    /// Открытая таблица.
    open: Option<String>,
    view: View,
    /// Строка карточки.
    row: usize,
    /// Столбец, который настраивают справа.
    column: Option<usize>,
    dirty: BTreeSet<String>,
    last_edit: f64,
    filter: String,
    out: Vec<DataOut>,
    /// Отмена: таблица → её прошлые состояния.
    undo: BTreeMap<String, Vec<Table>>,
    redo: BTreeMap<String, Vec<Table>>,
    /// Таблица после прошлой правки и поле, в котором печатают (см. `track`).
    shadow: Option<(String, Table)>,
    edit_focus: Option<Id>,
    /// Окно «Удалить таблицу?».
    deleting: Option<String>,
}

impl Default for DataUi {
    fn default() -> Self {
        Self {
            dir: None,
            loaded_for: None,
            data: Data::default(),
            problems: Vec::new(),
            open: None,
            view: View::Sheet,
            row: 0,
            column: None,
            dirty: BTreeSet::new(),
            last_edit: 0.0,
            filter: String::new(),
            out: Vec::new(),
            undo: BTreeMap::new(),
            redo: BTreeMap::new(),
            shadow: None,
            edit_focus: None,
            deleting: None,
        }
    }
}

impl DataUi {
    /// Проект поменялся: перечитать `data/`.
    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let project = project.map(Path::to_path_buf);
        if project == self.loaded_for {
            return;
        }
        self.save_dirty();
        self.loaded_for = project.clone();
        self.dir = project.map(|p| p.join("data"));
        self.reload();
    }

    pub(crate) fn reload(&mut self) {
        let Some(dir) = self.dir.clone() else {
            self.data = Data::default();
            self.problems.clear();
            return;
        };
        let (data, problems) = Data::load_dir(&dir);
        self.data = data;
        self.problems = problems;
        self.dirty.clear();
        self.shadow = None;
        if self
            .open
            .as_ref()
            .is_none_or(|t| !self.data.tables.contains_key(t))
        {
            self.open = self.data.tables.keys().next().cloned();
        }
    }

    /// Открыть таблицу по пути файла (двойной щелчок в «Ассетах»).
    pub(crate) fn open_path(&mut self, path: &Path) {
        if self.dir.is_none() {
            return;
        }
        self.save_dirty();
        self.reload();
        let rel = self
            .dir
            .as_ref()
            .and_then(|d| path.strip_prefix(d).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        if let Some(id) = rel.and_then(|r| {
            self.data
                .files
                .iter()
                .find(|(_, f)| **f == r)
                .map(|(id, _)| id.clone())
        }) {
            self.show(&id);
        }
    }

    fn show(&mut self, id: &str) {
        self.open = Some(id.to_string());
        self.row = 0;
        self.column = None;
    }

    fn edited(&mut self, id: &str, now: f64) {
        self.dirty.insert(id.to_string());
        self.last_edit = now;
    }

    /// Сохранить правки и проверить таблицы заново.
    pub(crate) fn save_dirty(&mut self) {
        if self.dirty.is_empty() {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            return;
        };
        for id in std::mem::take(&mut self.dirty) {
            let Some(t) = self.data.tables.get(&id) else {
                continue;
            };
            let rel = self.data.file(&id);
            let path = dir.join(&rel);
            let res = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, write_table(t)));
            if let Err(e) = res {
                self.out
                    .push(DataOut::Log(BAD, format!("Данные: не записать {rel}: {e}")));
            }
        }
        self.problems = self.data.check();
    }

    /// Новая таблица с именем, которого ещё нет.
    fn create(&mut self) {
        let id = (1..)
            .map(|n| {
                if n == 1 {
                    "novaya_tablica".to_string()
                } else {
                    format!("novaya_tablica_{n}")
                }
            })
            .find(|id| !self.data.tables.contains_key(id))
            .unwrap_or_default();
        self.data
            .tables
            .insert(id.clone(), Table::new("Новая таблица"));
        self.data.files.insert(id.clone(), format!("{id}.ron"));
        self.edited(&id, 0.0);
        self.save_dirty();
        self.show(&id);
    }

    /// Удалить таблицу: файл — в корзину проекта.
    fn delete(&mut self, id: &str) {
        self.save_dirty();
        let rel = self.data.file(id);
        if self.data.tables.remove(id).is_none() {
            return;
        }
        self.data.files.remove(id);
        if let (Some(project), Some(dir)) = (&self.loaded_for, &self.dir) {
            let path = dir.join(&rel);
            if path.exists()
                && let Err(e) = super::project_files::trash(project, &[path])
            {
                self.out
                    .push(DataOut::Log(BAD, format!("Данные: не убрать {rel}: {e}")));
            }
        }
        if self.open.as_deref() == Some(id) {
            self.open = self.data.tables.keys().next().cloned();
        }
        self.problems = self.data.check();
        self.out.push(DataOut::Log(
            GOOD,
            format!("Удалено: data/{rel} (в корзине проекта)"),
        ));
    }

    /// Переименовать строку и поправить ссылки на неё во всех таблицах.
    pub(crate) fn rename_row(&mut self, table: &str, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        if !valid_id(new) {
            return Err(format!("«{new}»: только латиница, цифры и _"));
        }
        let t = self.data.tables.get(table).ok_or("нет таблицы")?;
        if t.row(new).is_some() {
            return Err(format!("строка «{new}» уже есть"));
        }
        if let Some(r) = self
            .data
            .tables
            .get_mut(table)
            .and_then(|t| t.rows.iter_mut().find(|r| r.id == old))
        {
            r.id = new.to_string();
        }
        self.dirty.insert(table.to_string());
        let ids: Vec<String> = self.data.tables.keys().cloned().collect();
        for id in ids {
            let Some(t) = self.data.tables.get_mut(&id) else {
                continue;
            };
            let cols = t.columns.clone();
            let mut n = 0;
            for r in &mut t.rows {
                n += fix_refs(&cols, &mut r.values, table, old, new);
            }
            if n > 0 {
                self.dirty.insert(id);
            }
        }
        Ok(())
    }

    /// Шаг отмены: запомнить таблицу до правки (буквы одного поля подряд — один шаг).
    fn track(&mut self, id: &str, focus: Option<Id>, changed: bool) {
        let Some(t) = self.data.tables.get(id) else {
            return;
        };
        if self.shadow.as_ref().is_none_or(|(sid, _)| sid != id) {
            self.shadow = Some((id.to_string(), t.clone()));
            self.edit_focus = None;
            return;
        }
        if changed {
            let same_field = focus.is_some() && focus == self.edit_focus;
            if !same_field && let Some((_, before)) = self.shadow.take() {
                let u = self.undo.entry(id.to_string()).or_default();
                u.push(before);
                if u.len() > UNDO_LIMIT {
                    u.remove(0);
                }
                self.redo.remove(id);
            }
            self.edit_focus = focus;
            self.shadow = Some((id.to_string(), t.clone()));
        } else if focus != self.edit_focus {
            self.edit_focus = None;
        }
    }

    fn step(&mut self, id: &str, back: bool) -> bool {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(prev) = from.get_mut(id).and_then(Vec::pop) else {
            return false;
        };
        let Some(cur) = self.data.tables.get_mut(id) else {
            return false;
        };
        to.entry(id.to_string())
            .or_default()
            .push(std::mem::replace(cur, prev));
        self.shadow = Some((id.to_string(), cur.clone()));
        true
    }

    fn keys(&mut self, ui: &Ui, now: f64) {
        let ctx = ui.ctx();
        let save = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        if save {
            self.save_dirty();
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let Some(id) = self.open.clone() else {
            return;
        };
        let (y, z) = ctx.input_mut(|i| {
            let y = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            (y, i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        });
        if (y && self.step(&id, false)) | (z && self.step(&id, true)) {
            self.edited(&id, now);
        }
    }

    /// Рисует всю вкладку на месте `ui`.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Vec<DataOut> {
        let now = ui.input(|i| i.time);
        self.keys(ui, now);
        if !self.dirty.is_empty() {
            if now - self.last_edit > AUTOSAVE_S {
                self.save_dirty();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, BG);
        let left = Rect::from_min_size(full.min, vec2(SIDEBAR, full.height()));
        let right = Rect::from_min_max(Pos2::new(full.max.x - RIGHTBAR, full.min.y), full.max);
        let center = Rect::from_min_max(
            Pos2::new(left.max.x, full.min.y),
            Pos2::new(right.min.x, full.max.y),
        );
        ui.painter().rect_filled(left, 0, PANEL);
        ui.painter().rect_filled(right, 0, PANEL);
        for x in [left.max.x, right.min.x] {
            ui.painter()
                .vline(x, full.y_range(), Stroke::new(LINE, BORDER));
        }
        let mut l = ui.new_child(
            UiBuilder::new()
                .max_rect(left.shrink2(vec2(8.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        self.sidebar(&mut l);
        let mut c = ui.new_child(
            UiBuilder::new()
                .max_rect(center.shrink2(vec2(GAP_XXL, GAP_L)))
                .layout(Layout::top_down(Align::Min)),
        );
        let changed = self.center(&mut c);
        let mut r = ui.new_child(
            UiBuilder::new()
                .max_rect(right.shrink2(vec2(10.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        let changed = changed | self.rightbar(&mut r);
        if let Some(id) = self.open.clone() {
            let focus = ui.ctx().memory(|m| m.focused());
            self.track(&id, focus, changed);
            if changed {
                self.edited(&id, now);
            }
        }
        self.delete_window(ui.ctx());
        std::mem::take(&mut self.out)
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let mut create = false;
        ui.horizontal(|ui| {
            ui.add_space(GAP_S);
            ui.label(
                RichText::new("Данные")
                    .size(FONT_TITLE)
                    .color(TEXT)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("+ таблица")
                    .on_hover_text("Новая таблица в папке data")
                    .clicked()
                {
                    create = true;
                }
            });
        });
        ui.add_space(GAP_S);
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .id(Id::unique("data-filter"))
                .hint_text("Поиск по таблицам")
                .desired_width(f32::INFINITY)
                .margin(PAD_FIELD),
        );
        ui.add_space(GAP_L);
        if self.dir.as_ref().is_none_or(|d| !d.exists()) && self.data.tables.is_empty() {
            ui.label(
                RichText::new("В проекте ещё нет папки data.")
                    .color(MUTED)
                    .size(FONT_BODY),
            );
            if ui.button("Создать таблицу").clicked() {
                create = true;
            }
        }
        let query = self.filter.trim().to_lowercase();
        // Папки: таблицы из `data/predmety/…` — под «predmety».
        let mut groups: BTreeMap<String, Vec<(String, String, usize)>> = BTreeMap::new();
        for (id, t) in &self.data.tables {
            let file = self.data.file(id);
            let folder = file
                .rsplit_once('/')
                .map(|(d, _)| d.to_string())
                .unwrap_or_default();
            let title = if t.title.trim().is_empty() {
                id.clone()
            } else {
                t.title.clone()
            };
            let hit = query.is_empty()
                || title.to_lowercase().contains(&query)
                || id.contains(&query)
                || t.rows.iter().any(|r| {
                    r.id.contains(&query)
                        || r.values.values().any(|v| {
                            v.as_text()
                                .is_some_and(|s| s.to_lowercase().contains(&query))
                        })
                });
            if hit {
                groups
                    .entry(folder)
                    .or_default()
                    .push((id.clone(), title, t.rows.len()));
            }
        }
        let mut open = None;
        let mut delete = None;
        egui::ScrollArea::vertical()
            .id_salt("data-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (folder, tables) in groups {
                    let indent = if folder.is_empty() {
                        0.0
                    } else {
                        ui.label(RichText::new(&folder).color(TEXT_DIM).size(FONT_BODY));
                        INDENT
                    };
                    for (id, title, rows) in tables {
                        let on = self.open.as_deref() == Some(id.as_str());
                        let errors = self
                            .problems
                            .iter()
                            .any(|p| !p.warning && p.file == self.data.file(&id));
                        let r = table_row(ui, &title, rows, indent, on, errors);
                        if r.clicked() {
                            open = Some(id.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button(RichText::new("Удалить…").color(BAD)).clicked() {
                                delete = Some(id.clone());
                                ui.close();
                            }
                        });
                    }
                }
            });
        if ui.ctx().will_discard() {
            return;
        }
        if create {
            self.create();
        }
        if let Some(id) = open {
            self.save_dirty();
            self.show(&id);
        }
        if delete.is_some() {
            self.deleting = delete;
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.deleting.clone() else {
            return;
        };
        let refs: usize = self.data.tables.get(&id).map_or(0, |t| {
            t.rows
                .iter()
                .map(|r| self.data.refs_to(&id, &r.id).len())
                .sum()
        });
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("data-delete")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(format!("Удалить таблицу «{id}»?"))
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.label(
                RichText::new(format!(
                    "Файл data/{} уедет в корзину проекта: вернуть его можно в «Ассетах» → «Корзина».",
                    self.data.file(&id)
                ))
                .color(TEXT_DIM),
            );
            if refs > 0 {
                ui.label(
                    RichText::new(format!(
                        "На её строки ссылаются другие таблицы: {refs}. Эти ссылки станут ошибками."
                    ))
                    .color(ACCENT),
                );
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("Удалить").color(Color32::WHITE)).fill(BAD))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if ctx.will_discard() {
            return;
        }
        match answer {
            Some(true) => {
                self.deleting = None;
                self.delete(&id);
            }
            Some(false) => self.deleting = None,
            None => {}
        }
    }

    /// Середина: заголовок таблицы, «Лист / Карточка» и сама таблица. `true` — правка.
    fn center(&mut self, ui: &mut Ui) -> bool {
        let Some(id) = self.open.clone() else {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Нет открытой таблицы")
                        .size(18.0)
                        .color(TEXT_DIM),
                );
                ui.label(RichText::new("Выберите таблицу слева или создайте новую").color(MUTED));
            });
            return false;
        };
        let mut changed = false;
        let file = self.data.file(&id);
        let Some(t) = self.data.tables.get_mut(&id) else {
            return false;
        };
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    TextEdit::singleline(&mut t.title)
                        .font(egui::FontId::proportional(22.0))
                        .frame(Frame::NONE)
                        .hint_text("Название таблицы")
                        .desired_width(360.0),
                )
                .changed();
            ui.label(
                RichText::new(format!("data.{id}  ·  data/{file}"))
                    .monospace()
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        });
        changed |= ui
            .add(
                TextEdit::singleline(&mut t.note)
                    .frame(Frame::NONE)
                    .hint_text("Зачем эта таблица")
                    .desired_width(f32::INFINITY),
            )
            .changed();
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            for (v, name, hint) in [
                (View::Sheet, "Лист", "Все строки таблицей"),
                (
                    View::Card,
                    "Карточка",
                    "Одна строка крупно, со вложенными списками",
                ),
            ] {
                if ui
                    .selectable_label(self.view == v, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.view = v;
                }
            }
            ui.add_space(GAP_XL);
            if ui.button("+ строка").clicked() {
                let rid = free_row_id(t);
                let mut values = BTreeMap::new();
                for c in &t.columns {
                    if c.required || matches!(c.kind, Kind::Text) {
                        values.insert(c.id.clone(), c.kind.empty());
                    }
                }
                t.rows.push(Row { id: rid, values });
                self.row = t.rows.len() - 1;
                changed = true;
            }
        });
        ui.add_space(GAP_M);
        let mut renames = Vec::new();
        let out = match self.view {
            View::Sheet => cells::sheet(ui, &id, &mut self.data, &mut self.column, &mut self.row),
            View::Card => cells::card(ui, &id, &mut self.data, &mut self.row),
        };
        changed |= out.changed;
        renames.extend(out.renames);
        if out.select_card {
            self.view = View::Card;
        }
        if ui.ctx().will_discard() {
            renames.clear();
        }
        for (old, new) in renames {
            match self.rename_row(&id, &old, &new) {
                Ok(()) => changed = true,
                Err(e) => self
                    .out
                    .push(DataOut::Log(BAD, format!("Не переименовать: {e}"))),
            }
        }
        changed
    }

    /// Справа: столбцы таблицы, настройка выбранного, ошибки. `true` — правка.
    fn rightbar(&mut self, ui: &mut Ui) -> bool {
        let Some(id) = self.open.clone() else {
            return false;
        };
        let tables: Vec<String> = self.data.tables.keys().cloned().collect();
        let mut changed = false;
        let problems: Vec<Problem> = {
            let file = self.data.file(&id);
            self.problems
                .iter()
                .filter(|p| p.file == file)
                .cloned()
                .collect()
        };
        egui::ScrollArea::vertical()
            .id_salt("data-right")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(t) = self.data.tables.get_mut(&id) {
                    changed |= columns::panel(ui, t, &mut self.column, &tables);
                }
                ui.add_space(GAP_XL);
                caption(ui, "Проверка");
                if problems.is_empty() {
                    ui.label(RichText::new("✓ Без ошибок").color(GOOD));
                }
                for p in problems {
                    let color = if p.warning { ACCENT } else { BAD };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(if p.warning { "▲" } else { "●" }).color(color));
                        ui.label(RichText::new(&p.text).color(TEXT));
                        if !p.place.is_empty() {
                            ui.label(
                                RichText::new(&p.place)
                                    .monospace()
                                    .color(MUTED)
                                    .size(FONT_SMALL),
                            );
                        }
                    });
                }
            });
        changed
    }
}

/// Поправить ссылки на строку `old` таблицы `table` в значениях. Возвращает, сколько.
fn fix_refs(
    cols: &[reyvec_data::Column],
    values: &mut BTreeMap<String, Value>,
    table: &str,
    old: &str,
    new: &str,
) -> usize {
    let mut n = 0;
    for c in cols {
        match (&c.kind, values.get_mut(&c.id)) {
            (Kind::Ref(t), Some(Value::Text(v))) if t == table && v == old => {
                *v = new.to_string();
                n += 1;
            }
            (Kind::List(inner), Some(Value::List(items))) => {
                for item in items {
                    n += fix_refs(inner, item, table, old, new);
                }
            }
            _ => {}
        }
    }
    n
}

fn free_row_id(t: &Table) -> String {
    (1..)
        .map(|n| format!("stroka_{n}"))
        .find(|id| t.row(id).is_none())
        .unwrap_or_default()
}

pub(super) fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .color(MUTED)
            .size(FONT_SMALL),
    );
}

fn table_row(
    ui: &mut Ui,
    title: &str,
    rows: usize,
    indent: f32,
    on: bool,
    errors: bool,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    ui.painter()
        .with_clip_rect(Rect::from_min_max(
            rect.min,
            Pos2::new(rect.max.x - 30.0, rect.max.y),
        ))
        .text(
            Pos2::new(rect.min.x + 10.0 + indent, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(FONT_BODY),
            if on { Color32::WHITE } else { TEXT },
        );
    ui.painter().text(
        Pos2::new(rect.max.x - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        rows.to_string(),
        egui::FontId::proportional(FONT_SMALL),
        if errors { BAD } else { MUTED },
    );
    r
}

/// Рамка-подложка карточки.
pub(super) fn card_frame() -> Frame {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, BORDER))
        .corner_radius(RADIUS_M)
        .inner_margin(Margin::symmetric(12, 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        let tmp = std::env::temp_dir().join(format!("reyvec-data-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_data::EXAMPLE {
            let p = tmp.join("data").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        tmp
    }

    #[test]
    fn rename_row_fixes_refs_and_saves() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        d.rename_row("predmety", "muka", "muka_pshenichnaya")
            .unwrap();
        d.save_dirty();
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        let eda = std::fs::read_to_string(tmp.join("data/eda.ron")).unwrap();
        assert!(eda.contains("muka_pshenichnaya"), "{eda}");
        assert!(d.rename_row("predmety", "nozh", "Нож").is_err());
        assert!(d.rename_row("predmety", "nozh", "ruda").is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn create_undo_delete() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.create();
        assert_eq!(d.open.as_deref(), Some("novaya_tablica"));
        assert!(tmp.join("data/novaya_tablica.ron").exists());
        // Правка и отмена.
        d.track("novaya_tablica", None, false);
        d.data.tables.get_mut("novaya_tablica").unwrap().title = "Враги".into();
        d.track("novaya_tablica", None, true);
        assert!(d.step("novaya_tablica", true));
        assert_eq!(d.data.tables["novaya_tablica"].title, "Новая таблица");
        assert!(d.step("novaya_tablica", false));
        assert_eq!(d.data.tables["novaya_tablica"].title, "Враги");
        d.delete("novaya_tablica");
        assert!(!tmp.join("data/novaya_tablica.ron").exists());
        assert!(!d.data.tables.contains_key("novaya_tablica"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Вкладка рисуется без окна: лист, карточка, выбранный столбец.
    #[test]
    fn draws_sheet_and_card() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.open = Some("eda".into());
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        for (view, column) in [
            (View::Sheet, None),
            (View::Card, Some(4)),
            (View::Sheet, Some(1)),
        ] {
            d.view = view;
            d.column = column;
            d.row = 2;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            out.textures_delta.clear();
        }
        assert!(d.dirty.is_empty(), "без нажатий правок нет");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
