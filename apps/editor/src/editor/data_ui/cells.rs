//! Ячейки «Данных»: лист (все строки таблицей) и карточка (одна строка крупно, со
//! вложенными списками). Поле в ячейке — по виду столбца: число, выбор, ссылка, цвет…

use std::collections::BTreeMap;

use egui::{Color32, DragValue, Id, RichText, Ui};
use reyvec_data::{Column, Data, Kind, Row, StoryKind, Table, Value};

use super::super::menu;
use super::super::theme::*;
use super::order::{self, SheetView, SortBy};
use super::{ICON, StoryNames, caption, card_frame, icon, mark};

/// Что случилось в листе или карточке.
#[derive(Default)]
pub(super) struct Out {
    pub changed: bool,
    /// Переименованные строки: (было, стало). Ссылки на них правит вкладка.
    pub renames: Vec<(String, String)>,
    /// Открыть карточку строки `row`.
    pub select_card: bool,
    /// Перейти к карточке строки другой таблицы: (таблица, строка).
    pub goto: Option<(String, String)>,
    /// Сколько строк листа нарисовано (Д.8: только видимые).
    pub drawn: usize,
    /// Открыть место в другой вкладке: скрипт, персонаж (Д.6).
    pub go: Option<super::super::link::Link>,
    /// Удалить строку, которую где-то используют: сначала спросить (Д.6).
    pub ask_delete: Option<String>,
}

/// Ширина поля ячейки в листе по виду столбца.
fn width(kind: &Kind) -> f32 {
    match kind {
        Kind::Int { .. } | Kind::Float { .. } | Kind::Chance => 70.0,
        Kind::Range { .. } => 130.0,
        Kind::Refs(_) => 170.0,
        Kind::Bool => 24.0,
        Kind::Color => 130.0,
        Kind::Code => 170.0,
        Kind::Asset => 220.0,
        _ => 130.0,
    }
}

/// Строку тащат за ручку «⠿» (Д.4): номер строки в таблице.
struct RowDrag(usize);

/// Лист: строки таблицы сеткой. Щелчок по заголовку столбца — настроить его справа,
/// стрелка рядом — сортировка. Поиск и сортировка (`view`) меняют только вид; строки
/// перетаскивают за «⠿», когда лист в порядке файла.
///
/// Д.8: рисуются только строки, которые видно в окне (и по паре соседних), остальные
/// заменяет пустое место той же высоты — таблица на тысячи строк не тормозит. Целиком
/// таблица не копируется: правятся копии видимых строк.
pub(super) fn sheet(
    ui: &mut Ui,
    id: &str,
    data: &mut Data,
    story: &StoryNames,
    view: &mut SheetView,
    column: &mut Option<usize>,
    row: &mut usize,
) -> Out {
    let mut out = Out::default();
    let Some(t) = data.tables.get(id) else {
        return out;
    };
    // Выбор строк правится рядом с сортировкой: берём его на время кадра.
    let mut picked = std::mem::take(&mut view.selected);
    let selected = &mut picked;
    let columns = t.columns.clone();
    let n_rows = t.rows.len();
    let shown = order::visible(t, view);
    let mut remove = None;
    let mut copy = None;
    let mut moved = None;
    // Правленые видимые строки: (номер в таблице, строка после правки).
    let mut edits: Vec<(usize, Row)> = Vec::new();
    if n_rows == 0 {
        ui.label(
            RichText::new("Строк пока нет: нажмите «+ строка».")
                .color(MUTED)
                .size(FONT_BODY),
        );
    }
    if !view.query.trim().is_empty() && shown.is_empty() && n_rows > 0 {
        ui.label(
            RichText::new("Ничего не нашлось.")
                .color(MUTED)
                .size(FONT_BODY),
        );
    }
    let plain = view.is_plain();
    let dragging = egui::DragAndDrop::payload::<RowDrag>(ui.ctx()).map(|p| p.0);
    // Где стоят строки по высоте: (номер строки, верх, низ) — чтобы понять, куда бросили.
    let mut spans: Vec<(usize, f32, f32)> = Vec::new();
    let mut sort_click = None;
    let pitch_id = Id::unique(("data-sheet-pitch", id));
    let pitch: Pitch = ui.ctx().data(|d| d.get_temp(pitch_id)).unwrap_or_default();
    let spacing = egui::vec2(GAP_L, GAP_S);
    egui::ScrollArea::both()
        .id_salt(("data-sheet", id))
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let range = window(shown.len(), viewport.min.y, viewport.max.y, pitch);
            let top = ui.min_rect().top();
            egui::Grid::new(("data-grid", id))
                .striped(true)
                .spacing(spacing)
                .show(ui, |ui| {
                    // Галочка «все видимые» (Д.10).
                    let ids: Vec<String> = shown
                        .iter()
                        .map(|&i| data.tables[id].rows[i].id.clone())
                        .collect();
                    let mut on = !ids.is_empty() && ids.iter().all(|r| selected.contains(r));
                    if ui
                        .checkbox(&mut on, "")
                        .on_hover_text("Выбрать все видимые строки (для правки разом)")
                        .changed()
                    {
                        for r in ids {
                            if on {
                                selected.insert(r);
                            } else {
                                selected.remove(&r);
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("имя в коде").color(MUTED).size(FONT_SMALL));
                        if sort_button(ui, view.arrow(&SortBy::Id)) {
                            sort_click = Some(SortBy::Id);
                        }
                    });
                    for (i, c) in columns.iter().enumerate() {
                        let on = *column == Some(i);
                        let mut title = if c.title.trim().is_empty() {
                            c.id.clone()
                        } else {
                            c.title.clone()
                        };
                        if c.required {
                            title.push_str(" *");
                        }
                        let text = RichText::new(title).size(FONT_SMALL).strong();
                        let text = if on {
                            text.color(SELECT)
                        } else {
                            text.color(TEXT_DIM)
                        };
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Label::new(text).sense(egui::Sense::click()))
                                .on_hover_text(format!(
                                    "{} · {}\nЩелчок — настроить справа",
                                    c.id,
                                    c.kind.name()
                                ))
                                .clicked()
                            {
                                *column = Some(i);
                            }
                            if !matches!(c.kind, Kind::List(_))
                                && sort_button(ui, view.arrow(&SortBy::Column(c.id.clone())))
                            {
                                sort_click = Some(SortBy::Column(c.id.clone()));
                            }
                        });
                    }
                    ui.end_row();
                    // Пустое место вместо строк выше окна.
                    if range.start > 0 {
                        ui.label("");
                        ui.allocate_space(egui::vec2(
                            1.0,
                            range.start as f32 * pitch.row - spacing.y,
                        ));
                        ui.end_row();
                    }
                    for &ri in &shown[range.clone()] {
                        let mut r = data.tables[id].rows[ri].clone();
                        let salt = Id::unique(("data-cell", id, ri));
                        let handle = ui
                            .horizontal(|ui| {
                                let mut on = selected.contains(&r.id);
                                if ui
                                    .checkbox(&mut on, "")
                                    .on_hover_text("Выбрать строку (для правки разом)")
                                    .changed()
                                {
                                    if on {
                                        selected.insert(r.id.clone());
                                    } else {
                                        selected.remove(&r.id);
                                    }
                                }
                                if plain {
                                    ui.dnd_drag_source(salt.with("drag"), RowDrag(ri), |ui| {
                                        mark(ui, "grip-vertical", MUTED);
                                    })
                                    .response
                                    .on_hover_text("Перетащить строку")
                                } else {
                                    mark(ui, "grip-vertical", BORDER).on_hover_text(
                                        "Перетаскивать можно, когда нет сортировки и поиска",
                                    )
                                }
                            })
                            .inner;
                        let row_top = handle.rect.top();
                        if let Some(new) = id_field(ui, salt.with("id"), &r.id, 120.0) {
                            out.renames.push((r.id.clone(), new));
                        }
                        let mut changed = false;
                        let inherited = base_values(data, id, &r);
                        let inherit = r.base.as_deref().map(|base| Inherit {
                            values: &inherited,
                            base,
                            reset: false,
                        });
                        for c in &columns {
                            if let Kind::List(_) = c.kind {
                                let n = match r.values.get(&c.id).or(inherited.get(&c.id)) {
                                    Some(Value::List(l)) => l.len(),
                                    _ => 0,
                                };
                                if ui
                                    .add(crate::editor::widgets::mini(format!("{n} шт.")))
                                    .on_hover_text("Открыть в карточке")
                                    .clicked()
                                {
                                    *row = ri;
                                    out.select_card = true;
                                }
                                continue;
                            }
                            changed |= row_cell(
                                ui,
                                data,
                                story,
                                c,
                                &mut r.values,
                                inherit.as_ref(),
                                salt.with(&c.id),
                                width(&c.kind),
                            );
                        }
                        let end = ui.horizontal(|ui| {
                            if icon(ui, "external-link", "Карточка строки").clicked()
                            {
                                *row = ri;
                                out.select_card = true;
                            }
                            if icon(ui, "copy", "Копия строки ниже (Ctrl+D)").clicked()
                            {
                                copy = Some(ri);
                            }
                            if icon(ui, "trash", "Удалить строку (Ctrl+Z вернёт)").clicked()
                            {
                                remove = Some(ri);
                            }
                        });
                        spans.push((
                            ri,
                            row_top,
                            end.response.rect.bottom().max(handle.rect.bottom()),
                        ));
                        if changed {
                            edits.push((ri, r));
                        }
                        ui.end_row();
                    }
                    // Пустое место вместо строк ниже окна.
                    let below = shown.len() - range.end;
                    if below > 0 {
                        ui.label("");
                        ui.allocate_space(egui::vec2(1.0, below as f32 * pitch.row - spacing.y));
                        ui.end_row();
                    }
                });
            // Шаг строк для следующего кадра: заголовок и расстояние между верхами строк.
            // Сетка ставит строки по высотам прошлого кадра, поэтому мерить можно, только
            // когда набор строк не поменялся с прошлого кадра.
            let range_id = pitch_id.with("range");
            let same = ui.ctx().data(|d| d.get_temp::<(usize, usize)>(range_id))
                == Some((range.start, range.end));
            ui.ctx()
                .data_mut(|d| d.insert_temp(range_id, (range.start, range.end)));
            if !same {
                ui.ctx().request_repaint();
            }
            if let (Some(a), Some(b)) = (spans.first(), spans.last())
                && spans.len() > 1
                && same
            {
                let measured = Pitch {
                    header: (a.1 - top - range.start as f32 * pitch.row).max(0.0),
                    row: ((b.1 - a.1) / (spans.len() - 1) as f32).max(1.0),
                };
                let sane = (8.0..400.0).contains(&measured.row) && measured.header < 400.0;
                if sane && (measured.row - pitch.row).abs() > 0.5
                    || sane && (measured.header - pitch.header).abs() > 0.5
                {
                    ui.ctx().data_mut(|d| d.insert_temp(pitch_id, measured));
                    ui.ctx().request_repaint();
                }
            }
            // Меню строки по правой кнопке в любом месте строки (КМ.5): поля строки сами
            // правый щелчок не ловят.
            let menu_id = Id::unique(("data-row-menu", id));
            let row_id = menu_id.with("row");
            let x = ui.min_rect().x_range();
            let mut open_now = false;
            if let Some(p) = menu::region_right_click(ui)
                && x.contains(p.x)
                && let Some(s) = spans.iter().find(|s| s.1 <= p.y && p.y <= s.2)
            {
                ui.data_mut(|d| d.insert_temp(row_id, s.0));
                open_now = true;
            }
            let menu_row = ui.data(|d| d.get_temp::<usize>(row_id));
            menu::show_region(ui, menu_id, open_now, |m| {
                let Some(ri) = menu_row.filter(|&ri| ri < n_rows) else {
                    return;
                };
                if m.item("external-link", "Карточка строки").clicked() {
                    *row = ri;
                    out.select_card = true;
                }
                if m.item("copy-plus", "Копия строки ниже")
                    .key("Ctrl+D")
                    .clicked()
                {
                    copy = Some(ri);
                }
                m.separator();
                if m.item("trash", "Удалить строку")
                    .danger()
                    .hint("Ctrl+Z вернёт")
                    .clicked()
                {
                    remove = Some(ri);
                }
            });
            // Куда встанет перетаскиваемая строка: черта между строками.
            if let Some(from) = dragging
                && plain
                && let Some(p) = ui.ctx().pointer_interact_pos()
                && let Some(before) = drop_before(&spans, p.y, n_rows)
            {
                let y = spans
                    .iter()
                    .find(|s| s.0 == before)
                    .map(|s| s.1 - GAP_S / 2.0)
                    .or_else(|| spans.last().map(|s| s.2 + GAP_S / 2.0));
                if let Some(y) = y {
                    let x = ui.min_rect().x_range();
                    ui.painter().hline(x, y, egui::Stroke::new(2.0, SELECT));
                }
                if ui.input(|i| i.pointer.any_released()) {
                    moved = Some((from, before));
                    egui::DragAndDrop::clear_payload(ui.ctx());
                }
            }
        });
    out.drawn = spans.len();
    view.selected = picked;
    if let Some(by) = sort_click {
        view.cycle(by);
    }
    if ui.ctx().will_discard() {
        return out;
    }
    let Some(t) = data.tables.get_mut(id) else {
        return out;
    };
    for (ri, r) in edits {
        t.rows[ri] = r;
        out.changed = true;
    }
    if let Some(i) = remove {
        let rid = t.rows[i].id.clone();
        out.ask_delete = Some(rid);
    } else if let Some(i) = copy {
        if let Some(n) = order::copy_row(t, i) {
            *row = n;
            out.changed = true;
        }
    } else if let Some((from, before)) = moved
        && order::move_row(t, from, before)
    {
        out.changed = true;
    }
    out
}

/// Высоты листа с прошлого кадра: заголовок и шаг строки (для пустого места вместо
/// невидимых строк).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pitch {
    header: f32,
    row: f32,
}

impl Default for Pitch {
    fn default() -> Self {
        Self {
            header: 24.0,
            row: 30.0,
        }
    }
}

/// Какие из `n` строк листа рисовать, если в окне видно содержимое от `y0` до `y1`
/// (от верха листа). С запасом в две строки сверху и снизу.
fn window(n: usize, y0: f32, y1: f32, p: Pitch) -> std::ops::Range<usize> {
    const SPARE: usize = 2;
    let at = |y: f32| ((y - p.header).max(0.0) / p.row).floor() as usize;
    let first = at(y0).saturating_sub(SPARE).min(n);
    let last = (at(y1) + 1 + SPARE).min(n);
    first..last.max(first)
}

/// Маленькая стрелка сортировки у заголовка. `true` — нажали.
fn sort_button(ui: &mut Ui, arrow: &str) -> bool {
    let color = if arrow == "arrow-up-down" {
        BORDER
    } else {
        SELECT
    };
    let side = egui::vec2(FONT_SMALL + 4.0, FONT_SMALL + 4.0);
    let (rect, r) = ui.allocate_exact_size(side, egui::Sense::click());
    super::super::icons::paint_sized(ui.painter(), rect.center(), FONT_SMALL, arrow, color);
    r.on_hover_text("Сортировать: по возрастанию, по убыванию, как в файле")
        .clicked()
}

/// Перед какой строкой встанет брошенная на высоте `y` (`n` — в конец). Строки в
/// `spans` идут сверху вниз.
fn drop_before(spans: &[(usize, f32, f32)], y: f32, n: usize) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }
    Some(
        spans
            .iter()
            .find(|(_, top, bottom)| y < (top + bottom) / 2.0)
            .map_or(n, |s| s.0),
    )
}

/// Карточка одной строки: все поля по порядку, вложенные списки — табличками.
pub(super) fn card(
    ui: &mut Ui,
    id: &str,
    data: &mut Data,
    story: &StoryNames,
    row: &mut usize,
) -> Out {
    let mut out = Out::default();
    let Some(mut t) = data.tables.get(id).cloned() else {
        return out;
    };
    if t.rows.is_empty() {
        ui.label(
            RichText::new("Строк пока нет: нажмите «+ строка».")
                .color(MUTED)
                .size(FONT_BODY),
        );
        return out;
    }
    *row = (*row).min(t.rows.len() - 1);
    ui.horizontal(|ui| {
        if super::super::icons::button(ui, "chevron-left", ICON, "Предыдущая строка", "", *row > 0)
            .clicked()
        {
            *row -= 1;
        }
        crate::editor::widgets::combo(("data-card-pick", id))
            .selected_text(row_label(&t, &t.rows[*row]))
            .width(240.0)
            .show_ui(ui, |ui| {
                for (i, r) in t.rows.iter().enumerate() {
                    ui.selectable_value(row, i, row_label(&t, r));
                }
            });
        if super::super::icons::button(
            ui,
            "chevron-right",
            ICON,
            "Следующая строка",
            "",
            *row + 1 < t.rows.len(),
        )
        .clicked()
        {
            *row += 1;
        }
        ui.label(
            RichText::new(format!("{} из {}", *row + 1, t.rows.len()))
                .color(MUTED)
                .size(FONT_SMALL),
        );
    });
    ui.add_space(GAP_M);
    let ri = *row;
    let columns = t.columns.clone();
    let original = t.clone();
    let inherited = base_values(data, id, &t.rows[ri]);
    let base_name = t.rows[ri].base.clone();
    let inherit = base_name.as_deref().map(|base| Inherit {
        values: &inherited,
        base,
        reset: true,
    });
    let mut derive = false;
    let r = &mut t.rows[ri];
    let salt = Id::unique(("data-card", id, ri));
    egui::ScrollArea::vertical()
        .id_salt(("data-card-scroll", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new(("data-card-grid", id))
                    .num_columns(2)
                    .spacing(egui::vec2(GAP_XL, GAP_M))
                    .show(ui, |ui| {
                        ui.label(RichText::new("Имя в коде").color(TEXT_DIM));
                        if let Some(new) = id_field(ui, salt.with("id"), &r.id, 220.0) {
                            out.renames.push((r.id.clone(), new));
                        }
                        ui.end_row();
                        ui.label(RichText::new("Образец").color(TEXT_DIM))
                            .on_hover_text(
                                "Строка, у которой берутся поля, не заданные здесь (Д.13)",
                            );
                        out.changed |= base_picker(ui, &original, r, salt.with("base"));
                        ui.end_row();
                        for c in &columns {
                            if matches!(c.kind, Kind::List(_)) {
                                continue;
                            }
                            field_label(ui, c);
                            out.changed |= row_cell(
                                ui,
                                data,
                                story,
                                c,
                                &mut r.values,
                                inherit.as_ref(),
                                salt.with(&c.id),
                                260.0,
                            );
                            ui.end_row();
                        }
                    });
            });
            for c in &columns {
                if let Kind::List(inner) = &c.kind {
                    ui.add_space(GAP_XL);
                    caption(ui, if c.title.is_empty() { &c.id } else { &c.title });
                    // Список образца (Д.13): виден, а правка делает его своим.
                    let from_base = !r.values.contains_key(&c.id) && inherited.contains_key(&c.id);
                    if from_base {
                        let mut shown = inherited.clone();
                        ui.label(
                            RichText::new(format!(
                                "Из образца «{}»: правка сделает список своим",
                                base_name.as_deref().unwrap_or_default()
                            ))
                            .color(MUTED)
                            .size(FONT_SMALL),
                        );
                        if list_editor(ui, data, story, inner, &mut shown, &c.id, salt.with(&c.id))
                            && let Some(v) = shown.remove(&c.id)
                        {
                            r.values.insert(c.id.clone(), v);
                            out.changed = true;
                        }
                    } else {
                        out.changed |= list_editor(
                            ui,
                            data,
                            story,
                            inner,
                            &mut r.values,
                            &c.id,
                            salt.with(&c.id),
                        );
                    }
                }
            }
            ui.add_space(GAP_M);
            if ui
                .button("+ строка на основе этой")
                .on_hover_text(
                    "Новая строка с этой строкой как образцом: задайте только то, что отличается \
                     («огненный меч» на основе «меча»)",
                )
                .clicked()
            {
                derive = true;
            }
            let refs = data.refs_to(id, &r.id);
            let elsewhere = story.uses.of(id, &r.id);
            if !refs.is_empty() || !elsewhere.is_empty() {
                ui.add_space(GAP_XL);
                caption(ui, "Где используется");
                // Д.6: скрипты и персонажи — переход к месту через каркас.
                for u in elsewhere {
                    if ui
                        .link(RichText::new(&u.label).monospace().size(FONT_SMALL))
                        .on_hover_text("Открыть это место")
                        .clicked()
                    {
                        out.go = Some(u.link.clone());
                    }
                }
                for (table, place, col) in refs {
                    let link = ui
                        .link(
                            RichText::new(format!("data.{table}.{place} · {col}"))
                                .monospace()
                                .size(FONT_SMALL),
                        )
                        .on_hover_text("Открыть эту строку");
                    if link.clicked() {
                        let row = place.split('.').next().unwrap_or_default().to_string();
                        out.goto = Some((table, row));
                    }
                }
            }
        });
    if derive && !ui.ctx().will_discard() {
        let base = t.rows[ri].id.clone();
        if let Some(new) = (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|x| t.row(x).is_none())
        {
            t.rows.insert(
                ri + 1,
                Row {
                    id: new,
                    base: Some(base),
                    values: BTreeMap::new(),
                },
            );
            *row = ri + 1;
            out.changed = true;
        }
    }
    if out.changed {
        data.tables.insert(id.to_string(), t);
    }
    out
}

/// Поля образцов строки (Д.13): что она берёт, если своё не задано.
fn base_values(data: &Data, table: &str, r: &Row) -> BTreeMap<String, Value> {
    let Some(t) = data.tables.get(table).filter(|_| r.base.is_some()) else {
        return BTreeMap::new();
    };
    let probe = Row {
        id: r.id.clone(),
        base: r.base.clone(),
        values: BTreeMap::new(),
    };
    t.resolved(&probe)
}

/// Что строка берёт у образца: для ячеек [`row_cell`].
struct Inherit<'a> {
    values: &'a BTreeMap<String, Value>,
    base: &'a str,
    /// Показать кнопку «как у образца» у своего значения (в карточке).
    reset: bool,
}

/// Ячейка строки (Д.13): своё значение или, если его нет, значение образца с пометкой;
/// правка значения образца делает его своим.
#[allow(clippy::too_many_arguments)]
fn row_cell(
    ui: &mut Ui,
    data: &Data,
    story: &StoryNames,
    c: &Column,
    values: &mut BTreeMap<String, Value>,
    inherit: Option<&Inherit>,
    salt: Id,
    w: f32,
) -> bool {
    let Some(inh) = inherit else {
        return value_cell(ui, data, story, c, values, salt, w);
    };
    let from_base = inh.values.contains_key(&c.id);
    ui.horizontal(|ui| {
        if values.contains_key(&c.id) {
            let mut changed = value_cell(ui, data, story, c, values, salt, w);
            if inh.reset
                && from_base
                && icon(ui, "rotate-ccw", &format!("Как у образца «{}»", inh.base)).clicked()
            {
                values.remove(&c.id);
                changed = true;
            }
            changed
        } else {
            let mut shown: BTreeMap<String, Value> = inh
                .values
                .get(&c.id)
                .map(|v| BTreeMap::from([(c.id.clone(), v.clone())]))
                .unwrap_or_default();
            let changed = value_cell(ui, data, story, c, &mut shown, salt, w);
            if changed && let Some(v) = shown.remove(&c.id) {
                values.insert(c.id.clone(), v);
            }
            if from_base {
                mark(ui, "link", MUTED).on_hover_text(format!(
                    "Из образца «{}»: правка сделает поле своим",
                    inh.base
                ));
            }
            changed
        }
    })
    .inner
}

/// Выбор образца строки (Д.13): строки этой таблицы, кроме самой и тех, что на ней
/// основаны (иначе образцы пошли бы по кругу).
fn base_picker(ui: &mut Ui, t: &Table, r: &mut Row, salt: Id) -> bool {
    let banned: Vec<String> = t.based_on(&r.id).iter().map(|x| x.id.clone()).collect();
    let mut cur = r.base.clone();
    crate::editor::widgets::combo(salt)
        .selected_text(cur.as_deref().and_then(|b| t.row(b)).map_or_else(
            || cur.clone().unwrap_or_else(|| "—".into()),
            |b| row_label(t, b),
        ))
        .width(220.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut cur, None, "— нет");
            for x in &t.rows {
                if x.id != r.id && !banned.contains(&x.id) {
                    ui.selectable_value(&mut cur, Some(x.id.clone()), row_label(t, x));
                }
            }
        });
    if cur != r.base {
        r.base = cur;
        true
    } else {
        false
    }
}

fn row_label(t: &Table, r: &Row) -> String {
    let name = t
        .columns
        .first()
        .and_then(|c| r.values.get(&c.id))
        .and_then(Value::as_text)
        .filter(|s| !s.trim().is_empty());
    match name {
        Some(n) => format!("{n}  ({})", r.id),
        None => r.id.clone(),
    }
}

fn field_label(ui: &mut Ui, c: &Column) {
    let mut title = if c.title.trim().is_empty() {
        c.id.clone()
    } else {
        c.title.clone()
    };
    if c.required {
        title.push_str(" *");
    }
    let hover = if c.note.is_empty() {
        format!("{} · {}", c.id, c.kind.name())
    } else {
        format!("{} · {}\n{}", c.id, c.kind.name(), c.note)
    };
    ui.label(RichText::new(title).color(TEXT_DIM))
        .on_hover_text(hover);
}

/// Вложенный список: строчки со своими столбцами, «+ добавить» и «×».
pub(crate) fn list_editor(
    ui: &mut Ui,
    data: &Data,
    story: &StoryNames,
    inner: &[Column],
    values: &mut BTreeMap<String, Value>,
    key: &str,
    salt: Id,
) -> bool {
    let mut changed = false;
    let mut items = match values.get(key) {
        Some(Value::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    let mut remove = None;
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        if items.is_empty() {
            ui.label(RichText::new("Пусто").color(MUTED).size(FONT_SMALL));
        } else {
            egui::Grid::new(salt.with("grid"))
                .spacing(egui::vec2(GAP_L, GAP_S))
                .show(ui, |ui| {
                    for c in inner {
                        ui.label(
                            RichText::new(if c.title.is_empty() { &c.id } else { &c.title })
                                .color(MUTED)
                                .size(FONT_SMALL),
                        );
                    }
                    ui.end_row();
                    for (i, item) in items.iter_mut().enumerate() {
                        for c in inner {
                            if matches!(c.kind, Kind::List(_)) {
                                mark(ui, "ellipsis", MUTED).on_hover_text(
                                    "Вложенный список внутри списка правится в файле",
                                );
                                continue;
                            }
                            changed |= value_cell(
                                ui,
                                data,
                                story,
                                c,
                                item,
                                salt.with((i, &c.id)),
                                width(&c.kind),
                            );
                        }
                        if icon(ui, "x", "Убрать из списка").clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
        }
        if ui.add(crate::editor::widgets::mini("+ добавить")).clicked() && !ui.ctx().will_discard()
        {
            let mut item = BTreeMap::new();
            for c in inner {
                item.insert(c.id.clone(), c.kind.empty());
            }
            items.push(item);
            changed = true;
        }
    });
    if let Some(i) = remove
        && !ui.ctx().will_discard()
    {
        items.remove(i);
        changed = true;
    }
    if changed {
        values.insert(key.to_string(), Value::List(items));
    }
    changed
}

/// Поле ячейки по виду столбца. Пишет в `values`, только если поменяли.
pub(crate) fn value_cell(
    ui: &mut Ui,
    data: &Data,
    story: &StoryNames,
    c: &Column,
    values: &mut BTreeMap<String, Value>,
    salt: Id,
    w: f32,
) -> bool {
    // Всё поле — одна клетка сетки листа, даже если в нём картинка, «…» и точка ошибки.
    ui.horizontal(|ui| value_widgets(ui, data, story, c, values, salt, w))
        .inner
}

fn value_widgets(
    ui: &mut Ui,
    data: &Data,
    story: &StoryNames,
    c: &Column,
    values: &mut BTreeMap<String, Value>,
    salt: Id,
    w: f32,
) -> bool {
    let v = values.get(&c.id).cloned().unwrap_or_else(|| c.kind.empty());
    let mut new = None;
    let problem = data
        .value_problem(&c.kind, &v)
        .or_else(|| match (&c.kind, &v) {
            (Kind::Story(k), Value::Text(t))
                if !t.is_empty() && !story.get(*k).is_empty() && !story.get(*k).contains(t) =>
            {
                Some(format!("в сюжете нет имени «{t}»"))
            }
            (Kind::Asset, Value::Text(t)) => super::files::problem(story.project.as_deref(), t),
            (Kind::Code, Value::Text(t)) => super::formula::problem(t, &story.data),
            _ => None,
        });
    let text = match &v {
        Value::Text(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::List(_) => String::new(),
    };
    match &c.kind {
        Kind::Int { min, max } => {
            let mut n = v.as_number().unwrap_or(0.0).round() as i64;
            let lo = min.map_or(i64::MIN, |m| m as i64);
            let hi = max.map_or(i64::MAX, |m| m as i64);
            let r = ui.add_sized([w, 20.0], DragValue::new(&mut n).range(lo..=hi).speed(0.2));
            if r.changed() {
                new = Some(Value::Number(n as f64));
            }
        }
        Kind::Float { min, max } => {
            let mut n = v.as_number().unwrap_or(0.0);
            let lo = min.unwrap_or(f64::MIN);
            let hi = max.unwrap_or(f64::MAX);
            let r = ui.add_sized(
                [w, 20.0],
                DragValue::new(&mut n)
                    .range(lo..=hi)
                    .speed(0.05)
                    .max_decimals(3),
            );
            if r.changed() {
                new = Some(Value::Number(n));
            }
        }
        Kind::Chance => {
            let mut n = v.as_number().unwrap_or(0.0);
            let r = ui.add_sized(
                [w, 20.0],
                DragValue::new(&mut n)
                    .range(0.0..=100.0)
                    .speed(0.5)
                    .max_decimals(2)
                    .suffix(" %"),
            );
            if r.changed() {
                new = Some(Value::Number(n));
            }
        }
        Kind::Range { min, max } => {
            let lo = min.unwrap_or(f64::MIN);
            let hi = max.unwrap_or(f64::MAX);
            let parsed = reyvec_data::parse_range(&text);
            match parsed {
                _ if parsed.is_some() || text.trim().is_empty() => {
                    let (mut a, mut b) = parsed.unwrap_or((min.unwrap_or(0.0), min.unwrap_or(0.0)));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let half = (w - 14.0) / 2.0;
                        let ra = ui.add_sized(
                            [half, 20.0],
                            DragValue::new(&mut a)
                                .range(lo..=hi)
                                .speed(0.2)
                                .max_decimals(2),
                        );
                        ui.label(RichText::new("–").color(MUTED));
                        let rb = ui.add_sized(
                            [half, 20.0],
                            DragValue::new(&mut b)
                                .range(lo..=hi)
                                .speed(0.2)
                                .max_decimals(2),
                        );
                        if ra.changed() || rb.changed() {
                            // Начало не больше конца: тянешь одно — второе подстраивается.
                            if ra.changed() && a > b {
                                b = a;
                            } else if a > b {
                                a = b;
                            }
                            new = Some(Value::Text(reyvec_data::format_range(a, b)));
                        }
                    });
                }
                _ => {
                    // Неверный текст из файла или вставки: правится как текст.
                    let mut s = text.clone();
                    ui.add_sized(
                        [w, 22.0],
                        crate::editor::widgets::line(&mut s).hint_text("3..7"),
                    );
                    if s != text {
                        new = Some(Value::Text(s));
                    }
                }
            }
        }
        Kind::Refs(table) => {
            let ids: Vec<String> = reyvec_data::split_refs(&text)
                .into_iter()
                .map(String::from)
                .collect();
            let shown = if ids.is_empty() {
                "—".to_string()
            } else {
                reyvec_data::join_refs(&ids)
            };
            let b = ui
                .add_sized([w, 20.0], egui::Button::new(shown).truncate())
                .on_hover_text(format!("Строки таблицы data.{table}: отметьте нужные"));
            let mut next = ids.clone();
            egui::Popup::menu(&b)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| match data.tables.get(table) {
                    Some(t) => {
                        for r in &t.rows {
                            let mut on = next.contains(&r.id);
                            if ui.checkbox(&mut on, row_label(t, r)).changed() {
                                if on {
                                    next.push(r.id.clone());
                                } else {
                                    next.retain(|x| x != &r.id);
                                }
                            }
                        }
                    }
                    None => {
                        ui.label(RichText::new(format!("нет таблицы «{table}»")).color(BAD));
                    }
                });
            if next != ids {
                new = Some(Value::Text(reyvec_data::join_refs(&next)));
            }
        }
        Kind::Bool => {
            let mut b = matches!(v, Value::Bool(true));
            if ui.checkbox(&mut b, "").changed() {
                new = Some(Value::Bool(b));
            }
        }
        Kind::Choice(options) => {
            let mut cur = text.clone();
            crate::editor::widgets::combo(salt)
                .selected_text(if cur.is_empty() {
                    "—".to_string()
                } else {
                    cur.clone()
                })
                .width(w)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut cur, String::new(), "—");
                    for o in options {
                        ui.selectable_value(&mut cur, o.clone(), o);
                    }
                });
            if cur != text {
                new = Some(Value::Text(cur));
            }
        }
        Kind::Ref(table) => {
            let mut cur = text.clone();
            let rows = data.tables.get(table);
            crate::editor::widgets::combo(salt)
                .selected_text(if cur.is_empty() {
                    "—".to_string()
                } else {
                    cur.clone()
                })
                .width(w)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut cur, String::new(), "—");
                    match rows {
                        Some(t) => {
                            for r in &t.rows {
                                ui.selectable_value(&mut cur, r.id.clone(), row_label(t, r));
                            }
                        }
                        None => {
                            ui.label(RichText::new(format!("нет таблицы «{table}»")).color(BAD));
                        }
                    }
                })
                .response
                .on_hover_text(format!("Строка таблицы data.{table}"));
            if cur != text {
                new = Some(Value::Text(cur));
            }
        }
        Kind::Color => {
            ui.horizontal(|ui| {
                let mut s = text.clone();
                let mut color = parse_color(&s).unwrap_or(Color32::GRAY);
                if ui.color_edit_button_srgba(&mut color).changed() {
                    s = format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b());
                }
                ui.add_sized(
                    [w - 40.0, 22.0],
                    crate::editor::widgets::line(&mut s)
                        .id(salt)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("#RRGGBB"),
                );
                if s != text {
                    new = Some(Value::Text(s));
                }
            });
        }
        Kind::Story(k) if !story.get(*k).is_empty() => {
            let mut cur = text.clone();
            crate::editor::widgets::combo(salt)
                .selected_text(if cur.is_empty() {
                    "—".to_string()
                } else {
                    cur.clone()
                })
                .width(w)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut cur, String::new(), "—");
                    for name in story.get(*k) {
                        ui.selectable_value(&mut cur, name.clone(), name);
                    }
                });
            if cur != text {
                new = Some(Value::Text(cur));
            }
        }
        Kind::List(_) => {}
        Kind::Code => {
            // Д.9: проверка Luau и подсказка по Tab.
            if let Some(s) = super::formula::field(ui, salt, &text, w, &story.data) {
                new = Some(Value::Text(s));
            }
        }
        Kind::Asset => {
            // Д.5: картинка, путь и «…» — выбор из файлов проекта.
            let root = story.project.as_deref();
            let side = 20.0;
            super::files::show_thumb(ui, root, &text, side);
            let mut s = text.clone();
            let field_w = (w - side - 34.0).max(60.0);
            ui.add_sized(
                [field_w, 22.0],
                crate::editor::widgets::line(&mut s)
                    .id(salt)
                    .hint_text("assets/fail.png")
                    .font(egui::TextStyle::Monospace),
            );
            if let Some(p) = super::files::picker(ui, salt.with("pick"), root, &story.files, &text)
            {
                s = p;
            }
            if s != text {
                new = Some(Value::Text(s));
            }
        }
        kind => {
            let mut s = text.clone();
            let hint = match kind {
                Kind::Story(StoryKind::Character) => "персонаж",
                Kind::Story(StoryKind::Dialog) => "диалог",
                Kind::Story(StoryKind::Quest) => "задание",
                Kind::Story(StoryKind::Var) => "переменная",
                _ => "",
            };
            let mut edit = crate::editor::widgets::line(&mut s)
                .id(salt)
                .hint_text(hint);
            if matches!(kind, Kind::Story(_)) {
                edit = edit.font(egui::TextStyle::Monospace);
            }
            ui.add_sized([w, 22.0], edit);
            if s != text {
                new = Some(Value::Text(s));
            }
        }
    }
    if let Some(p) = problem {
        // Красная точка у ячейки с ошибкой; текст — при наведении.
        mark(ui, "circle-x", BAD).on_hover_text(p);
    }
    match new {
        Some(v) => {
            values.insert(c.id.clone(), v);
            true
        }
        None => false,
    }
}

fn parse_color(s: &str) -> Option<Color32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// Поле имени в коде: правка применяется, когда поле отпускают (Enter или щелчок мимо).
pub(super) fn id_field(ui: &mut Ui, salt: Id, current: &str, w: f32) -> Option<String> {
    let mut buf = ui
        .data(|d| d.get_temp::<String>(salt))
        .unwrap_or_else(|| current.to_string());
    let r = ui.add_sized(
        [w, 22.0],
        crate::editor::widgets::line(&mut buf)
            .id(salt.with("edit"))
            .font(egui::TextStyle::Monospace),
    );
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(salt, buf));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(salt));
    (r.lost_focus() && buf != current && !buf.trim().is_empty()).then(|| buf.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_takes_visible_rows_with_spare() {
        let p = Pitch {
            header: 20.0,
            row: 30.0,
        };
        assert_eq!(window(5000, 0.0, 600.0, p), 0..22, "верх листа");
        assert_eq!(window(5000, 3020.0, 3620.0, p), 98..123, "середина");
        assert_eq!(window(5000, 149_000.0, 150_200.0, p), 4964..5000, "низ");
        assert_eq!(window(3, 0.0, 600.0, p), 0..3, "маленькая таблица целиком");
        assert_eq!(window(0, 0.0, 600.0, p), 0..0);
    }
}
