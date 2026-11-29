//! Ячейки «Данных»: лист (все строки таблицей) и карточка (одна строка крупно, со
//! вложенными списками). Поле в ячейке — по виду столбца: число, выбор, ссылка, цвет…

use std::collections::BTreeMap;

use egui::{Color32, DragValue, Id, RichText, TextEdit, Ui};
use reyvec_data::{Column, Data, Kind, Row, StoryKind, Table, Value};

use super::super::theme::*;
use super::{StoryNames, caption, card_frame};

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
}

/// Ширина поля ячейки в листе по виду столбца.
fn width(kind: &Kind) -> f32 {
    match kind {
        Kind::Int { .. } | Kind::Float { .. } => 70.0,
        Kind::Bool => 24.0,
        Kind::Color => 130.0,
        Kind::Code | Kind::Asset => 170.0,
        _ => 130.0,
    }
}

/// Лист: строки таблицы сеткой. Щелчок по заголовку столбца — настроить его справа.
pub(super) fn sheet(
    ui: &mut Ui,
    id: &str,
    data: &mut Data,
    story: &StoryNames,
    column: &mut Option<usize>,
    row: &mut usize,
) -> Out {
    let mut out = Out::default();
    let Some(mut t) = data.tables.get(id).cloned() else {
        return out;
    };
    let mut remove = None;
    if t.rows.is_empty() {
        ui.label(
            RichText::new("Строк пока нет: нажмите «+ строка».")
                .color(MUTED)
                .size(FONT_BODY),
        );
    }
    egui::ScrollArea::both()
        .id_salt(("data-sheet", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new(("data-grid", id))
                .striped(true)
                .spacing(egui::vec2(GAP_L, GAP_S))
                .show(ui, |ui| {
                    ui.label(RichText::new("имя в коде").color(MUTED).size(FONT_SMALL));
                    for (i, c) in t.columns.iter().enumerate() {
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
                    }
                    ui.end_row();
                    for (ri, r) in t.rows.iter_mut().enumerate() {
                        let salt = Id::unique(("data-cell", id, ri));
                        if let Some(new) = id_field(ui, salt.with("id"), &r.id, 120.0) {
                            out.renames.push((r.id.clone(), new));
                        }
                        for c in &t.columns {
                            if let Kind::List(_) = c.kind {
                                let n = match r.values.get(&c.id) {
                                    Some(Value::List(l)) => l.len(),
                                    _ => 0,
                                };
                                if ui
                                    .small_button(format!("{n} шт."))
                                    .on_hover_text("Открыть в карточке")
                                    .clicked()
                                {
                                    *row = ri;
                                    out.select_card = true;
                                }
                                continue;
                            }
                            out.changed |= value_cell(
                                ui,
                                data,
                                story,
                                c,
                                &mut r.values,
                                salt.with(&c.id),
                                width(&c.kind),
                            );
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("↗")
                                .on_hover_text("Карточка строки")
                                .clicked()
                            {
                                *row = ri;
                                out.select_card = true;
                            }
                            if ui
                                .small_button(RichText::new("×").color(BAD))
                                .on_hover_text("Удалить строку (Ctrl+Z вернёт)")
                                .clicked()
                            {
                                remove = Some(ri);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    if let Some(i) = remove
        && !ui.ctx().will_discard()
    {
        t.rows.remove(i);
        out.changed = true;
    }
    if out.changed {
        data.tables.insert(id.to_string(), t);
    }
    out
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
        if ui.add_enabled(*row > 0, egui::Button::new("◀")).clicked() {
            *row -= 1;
        }
        egui::ComboBox::from_id_salt(("data-card-pick", id))
            .selected_text(row_label(&t, &t.rows[*row]))
            .width(240.0)
            .show_ui(ui, |ui| {
                for (i, r) in t.rows.iter().enumerate() {
                    ui.selectable_value(row, i, row_label(&t, r));
                }
            });
        if ui
            .add_enabled(*row + 1 < t.rows.len(), egui::Button::new("▶"))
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
                        for c in &columns {
                            if matches!(c.kind, Kind::List(_)) {
                                continue;
                            }
                            field_label(ui, c);
                            out.changed |= value_cell(
                                ui,
                                data,
                                story,
                                c,
                                &mut r.values,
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
            let refs = data.refs_to(id, &r.id);
            if !refs.is_empty() {
                ui.add_space(GAP_XL);
                caption(ui, "Где используется");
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
    if out.changed {
        data.tables.insert(id.to_string(), t);
    }
    out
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
                                ui.label(RichText::new("…").color(MUTED));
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
                        if ui.small_button(RichText::new("×").color(BAD)).clicked() {
                            remove = Some(i);
                        }
                        ui.end_row();
                    }
                });
        }
        if ui.small_button("+ добавить").clicked() && !ui.ctx().will_discard() {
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
        Kind::Bool => {
            let mut b = matches!(v, Value::Bool(true));
            if ui.checkbox(&mut b, "").changed() {
                new = Some(Value::Bool(b));
            }
        }
        Kind::Choice(options) => {
            let mut cur = text.clone();
            egui::ComboBox::from_id_salt(salt)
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
            egui::ComboBox::from_id_salt(salt)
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
                    TextEdit::singleline(&mut s)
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
            egui::ComboBox::from_id_salt(salt)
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
        kind => {
            let mut s = text.clone();
            let hint = match kind {
                Kind::Asset => "papka/fail.png",
                Kind::Code => "условие Luau",
                Kind::Story(StoryKind::Character) => "персонаж",
                Kind::Story(StoryKind::Dialog) => "диалог",
                Kind::Story(StoryKind::Quest) => "задание",
                Kind::Story(StoryKind::Var) => "переменная",
                _ => "",
            };
            let mut edit = TextEdit::singleline(&mut s).id(salt).hint_text(hint);
            if matches!(kind, Kind::Code | Kind::Asset | Kind::Story(_)) {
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
        ui.label(RichText::new("●").color(BAD).size(FONT_SMALL))
            .on_hover_text(p);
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
        TextEdit::singleline(&mut buf)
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
