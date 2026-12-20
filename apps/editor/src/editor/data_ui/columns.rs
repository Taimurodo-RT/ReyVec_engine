//! Правая панель «Данных»: столбцы таблицы и настройка выбранного (название, имя в
//! коде, вид, обязательный ли, пределы чисел, варианты выбора, таблица ссылки, столбцы
//! вложенного списка).

use std::collections::BTreeMap;

use egui::{DragValue, Id, RichText, Ui};
use reyvec_data::{Column, Kind, StoryKind, Table, Value, valid_id};

use super::super::theme::*;
use super::caption;
use super::cells::id_field;

/// Переименование столбца: путь по вложенным спискам до него, было, стало.
/// Что поменяли в столбце так, что надо поправить значения в строках: имя или вид
/// (путь — вложенные списки, в которых лежит столбец).
enum Change {
    Rename(Vec<String>, String, String),
    Kind(Vec<String>, String, Kind),
}

/// Панель столбцов. `true` — таблицу поменяли.
pub(super) fn panel(
    ui: &mut Ui,
    t: &mut Table,
    sel: &mut Option<usize>,
    tables: &[String],
) -> bool {
    let mut changed = false;
    caption(ui, "Столбцы");
    let mut swap = None;
    for (i, c) in t.columns.iter().enumerate() {
        ui.horizontal(|ui| {
            let title = if c.title.trim().is_empty() {
                &c.id
            } else {
                &c.title
            };
            let r = ui
                .selectable_label(*sel == Some(i), format!("{title}  ·  {}", c.kind.name()))
                .on_hover_text(format!("Имя в коде: {}", c.id));
            if r.clicked() {
                *sel = if *sel == Some(i) { None } else { Some(i) };
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if i + 1 < t.columns.len() && super::icon(ui, "arrow-down", "Ниже").clicked() {
                    swap = Some(i);
                }
                if i > 0 && super::icon(ui, "arrow-up", "Выше").clicked() {
                    swap = Some(i - 1);
                }
            });
        });
    }
    if ui.button("+ столбец").clicked() && !ui.ctx().will_discard() {
        let id = free_id(&t.columns, "stolbec");
        t.columns.push(Column {
            id,
            title: "Новый столбец".into(),
            kind: Kind::Text,
            required: false,
            note: String::new(),
        });
        *sel = Some(t.columns.len() - 1);
        changed = true;
    }
    if let Some(i) = swap
        && !ui.ctx().will_discard()
    {
        t.columns.swap(i, i + 1);
        *sel = sel.map(|s| {
            if s == i {
                i + 1
            } else if s == i + 1 {
                i
            } else {
                s
            }
        });
        changed = true;
    }
    let Some(i) = sel.filter(|&i| i < t.columns.len()) else {
        return changed;
    };
    ui.add_space(GAP_XL);
    caption(ui, "Настройка столбца");
    let mut renames = Vec::new();
    let others: Vec<String> = t
        .columns
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(_, c)| c.id.clone())
        .collect();
    let salt = Id::unique(("data-col", i));
    changed |= column_editor(
        ui,
        &mut t.columns[i],
        &others,
        tables,
        &[],
        &mut renames,
        salt,
        0,
    );
    ui.add_space(GAP_L);
    if ui
        .button(RichText::new("Удалить столбец").color(BAD))
        .on_hover_text("Значения столбца пропадут (Ctrl+Z вернёт)")
        .clicked()
        && !ui.ctx().will_discard()
    {
        let c = t.columns.remove(i);
        for r in &mut t.rows {
            r.values.remove(&c.id);
        }
        *sel = None;
        return true;
    }
    if !ui.ctx().will_discard() {
        for change in renames {
            for r in &mut t.rows {
                match &change {
                    Change::Rename(path, old, new) => rename_key(&mut r.values, path, old, new),
                    Change::Kind(path, id, kind) => retype(&mut r.values, path, id, kind),
                }
            }
            changed = true;
        }
    }
    changed
}

/// Переименовать ключ в значениях строки (или во вложенных списках по пути).
fn rename_key(values: &mut BTreeMap<String, Value>, path: &[String], old: &str, new: &str) {
    match path.split_first() {
        None => {
            if let Some(v) = values.remove(old) {
                values.insert(new.to_string(), v);
            }
        }
        Some((list, rest)) => {
            if let Some(Value::List(items)) = values.get_mut(list) {
                for item in items {
                    rename_key(item, rest, old, new);
                }
            }
        }
    }
}

/// Новый вид столбца (Д.10): значения переводятся, если это можно сделать без потерь
/// смысла («12» → 12, 1 → да, 7 → «7»); что не переводится, остаётся как было и видно
/// в «Проверке».
fn retype(values: &mut BTreeMap<String, Value>, path: &[String], id: &str, kind: &Kind) {
    match path.split_first() {
        None => {
            if let Some(v) = values.get_mut(id)
                && let Some(new) = convert(v, kind)
            {
                *v = new;
            }
        }
        Some((list, rest)) => {
            if let Some(Value::List(items)) = values.get_mut(list) {
                for item in items {
                    retype(item, rest, id, kind);
                }
            }
        }
    }
}

/// Значение в новом виде, если перевод понятен.
pub(super) fn convert(v: &Value, kind: &Kind) -> Option<Value> {
    let number = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
    };
    match (kind, v) {
        (Kind::Int { .. }, Value::Number(n)) if n.fract() != 0.0 => Some(Value::Number(n.round())),
        (Kind::Int { .. }, Value::Text(t)) => number(t).map(|n| Value::Number(n.round())),
        (Kind::Float { .. }, Value::Text(t)) => number(t).map(Value::Number),
        (Kind::Chance, Value::Text(t)) => {
            number(t.trim_end_matches('%')).map(|n| Value::Number(n.clamp(0.0, 100.0)))
        }
        (Kind::Chance, Value::Number(n)) if !(0.0..=100.0).contains(n) => {
            Some(Value::Number(n.clamp(0.0, 100.0)))
        }
        (Kind::Range { .. }, Value::Number(n)) => {
            Some(Value::Text(reyvec_data::format_range(*n, *n)))
        }
        (Kind::Int { .. } | Kind::Float { .. } | Kind::Chance, Value::Bool(b)) => {
            Some(Value::Number(if *b { 1.0 } else { 0.0 }))
        }
        (Kind::Bool, Value::Number(n)) => Some(Value::Bool(*n != 0.0)),
        (Kind::Bool, Value::Text(t)) => match t.trim().to_lowercase().as_str() {
            "да" | "true" | "1" | "истина" => Some(Value::Bool(true)),
            "нет" | "false" | "0" | "ложь" | "" => Some(Value::Bool(false)),
            _ => None,
        },
        (Kind::Int { .. } | Kind::Float { .. } | Kind::Chance | Kind::Bool | Kind::List(_), _) => {
            None
        }
        (_, Value::Number(n)) => Some(Value::Text(if n.fract() == 0.0 {
            format!("{}", *n as i64)
        } else {
            n.to_string()
        })),
        (_, Value::Bool(b)) => Some(Value::Text((if *b { "да" } else { "нет" }).into())),
        _ => None,
    }
}

fn free_id(columns: &[Column], base: &str) -> String {
    (1..)
        .map(|n| format!("{base}_{n}"))
        .find(|id| columns.iter().all(|c| &c.id != id))
        .unwrap_or_default()
}

/// Образцы видов для списка «Вид».
fn kinds(tables: &[String]) -> Vec<Kind> {
    vec![
        Kind::Text,
        Kind::Int {
            min: None,
            max: None,
        },
        Kind::Float {
            min: None,
            max: None,
        },
        Kind::Bool,
        Kind::Choice(Vec::new()),
        Kind::Ref(tables.first().cloned().unwrap_or_default()),
        Kind::Refs(tables.first().cloned().unwrap_or_default()),
        Kind::Chance,
        Kind::Range {
            min: None,
            max: None,
        },
        Kind::Asset,
        Kind::Color,
        Kind::Code,
        Kind::Story(StoryKind::Character),
        Kind::List(Vec::new()),
    ]
}

fn story_name(k: StoryKind) -> &'static str {
    match k {
        StoryKind::Character => "персонаж",
        StoryKind::Dialog => "диалог",
        StoryKind::Quest => "задание",
        StoryKind::Var => "переменная",
    }
}

/// Настройка одного столбца. `others` — имена соседних столбцов (повторять нельзя).
#[allow(clippy::too_many_arguments)]
fn column_editor(
    ui: &mut Ui,
    c: &mut Column,
    others: &[String],
    tables: &[String],
    path: &[String],
    renames: &mut Vec<Change>,
    salt: Id,
    depth: usize,
) -> bool {
    let mut changed = false;
    egui::Grid::new(salt.with("grid"))
        .num_columns(2)
        .spacing(egui::vec2(GAP_L, GAP_M))
        .show(ui, |ui| {
            ui.label(RichText::new("Название").color(TEXT_DIM));
            changed |= ui
                .add(crate::editor::widgets::line(&mut c.title).desired_width(180.0))
                .changed();
            ui.end_row();
            ui.label(RichText::new("Имя в коде").color(TEXT_DIM))
                .on_hover_text("Латиница, цифры и _. Значения в строках переедут сами.");
            // Имя и значения строк меняются вместе и только в настоящем проходе кадра.
            if let Some(new) = id_field(ui, salt.with("id"), &c.id, 180.0)
                && valid_id(&new)
                && !others.contains(&new)
                && !ui.ctx().will_discard()
            {
                renames.push(Change::Rename(path.to_vec(), c.id.clone(), new.clone()));
                c.id = new;
                changed = true;
            }
            ui.end_row();
            ui.label(RichText::new("Вид").color(TEXT_DIM));
            let cur = std::mem::discriminant(&c.kind);
            let mut pick = None;
            crate::editor::widgets::combo(salt.with("kind"))
                .selected_text(c.kind.name())
                .width(180.0)
                .show_ui(ui, |ui| {
                    for k in kinds(tables) {
                        // Список в списке не даём: карточка показывает один уровень.
                        if depth > 0 && matches!(k, Kind::List(_)) {
                            continue;
                        }
                        let on = std::mem::discriminant(&k) == cur;
                        if ui.selectable_label(on, k.name()).clicked() && !on {
                            pick = Some(k);
                        }
                    }
                });
            if let Some(k) = pick
                && !ui.ctx().will_discard()
            {
                renames.push(Change::Kind(path.to_vec(), c.id.clone(), k.clone()));
                c.kind = k;
                changed = true;
            }
            ui.end_row();
            ui.label(RichText::new("Обязательный").color(TEXT_DIM));
            changed |= ui.checkbox(&mut c.required, "").changed();
            ui.end_row();
            match &mut c.kind {
                Kind::Int { min, max } | Kind::Float { min, max } | Kind::Range { min, max } => {
                    for (name, v) in [("Не меньше", min), ("Не больше", max)] {
                        ui.label(RichText::new(name).color(TEXT_DIM));
                        ui.horizontal(|ui| {
                            let mut on = v.is_some();
                            if ui.checkbox(&mut on, "").changed() {
                                *v = on.then_some(0.0);
                                changed = true;
                            }
                            if let Some(n) = v {
                                changed |= ui.add(DragValue::new(n).speed(0.5)).changed();
                            }
                        });
                        ui.end_row();
                    }
                }
                Kind::Ref(table) | Kind::Refs(table) => {
                    ui.label(RichText::new("Таблица").color(TEXT_DIM));
                    crate::editor::widgets::combo(salt.with("ref"))
                        .selected_text(table.as_str())
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for t in tables {
                                changed |= ui.selectable_value(table, t.clone(), t).changed();
                            }
                        });
                    ui.end_row();
                }
                Kind::Story(k) => {
                    ui.label(RichText::new("Что из сюжета").color(TEXT_DIM));
                    crate::editor::widgets::combo(salt.with("story"))
                        .selected_text(story_name(*k))
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for s in [
                                StoryKind::Character,
                                StoryKind::Dialog,
                                StoryKind::Quest,
                                StoryKind::Var,
                            ] {
                                changed |= ui.selectable_value(k, s, story_name(s)).changed();
                            }
                        });
                    ui.end_row();
                }
                _ => {}
            }
            ui.label(RichText::new("Заметка").color(TEXT_DIM));
            changed |= ui
                .add(
                    crate::editor::widgets::line(&mut c.note)
                        .hint_text("Подсказка при наведении")
                        .desired_width(180.0),
                )
                .changed();
            ui.end_row();
        });
    match &mut c.kind {
        Kind::Choice(options) => {
            ui.add_space(GAP_M);
            ui.label(RichText::new("Варианты").color(TEXT_DIM));
            let mut remove = None;
            for (i, o) in options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(
                            crate::editor::widgets::line(o)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(200.0),
                        )
                        .changed();
                    if super::icon(ui, "x", "Убрать вариант").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if !ui.ctx().will_discard() {
                if let Some(i) = remove {
                    options.remove(i);
                    changed = true;
                }
                if ui.add(crate::editor::widgets::mini("+ вариант")).clicked() {
                    options.push(format!("variant_{}", options.len() + 1));
                    changed = true;
                }
            }
        }
        Kind::List(inner) => {
            ui.add_space(GAP_M);
            ui.label(RichText::new("Столбцы списка").color(TEXT_DIM));
            let mut inner_path = path.to_vec();
            inner_path.push(c.id.clone());
            let ids: Vec<String> = inner.iter().map(|c| c.id.clone()).collect();
            let mut remove = None;
            for (i, ic) in inner.iter_mut().enumerate() {
                let others: Vec<String> = ids
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, s)| s.clone())
                    .collect();
                let title = if ic.title.is_empty() {
                    ic.id.clone()
                } else {
                    ic.title.clone()
                };
                crate::editor::widgets::fold(format!("{title}  ·  {}", ic.kind.name()))
                    .id_salt(salt.with(("inner", i)))
                    .show(ui, |ui| {
                        changed |= column_editor(
                            ui,
                            ic,
                            &others,
                            tables,
                            &inner_path,
                            renames,
                            salt.with(("inner-ed", i)),
                            depth + 1,
                        );
                        if ui
                            .add(crate::editor::widgets::mini(
                                RichText::new("Убрать столбец").color(BAD),
                            ))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                    });
            }
            if !ui.ctx().will_discard() {
                if let Some(i) = remove {
                    inner.remove(i);
                    changed = true;
                }
                if ui
                    .add(crate::editor::widgets::mini("+ столбец списка"))
                    .clicked()
                {
                    let id = free_id(inner, "pole");
                    inner.push(Column {
                        id,
                        title: "Поле".into(),
                        kind: Kind::Text,
                        required: false,
                        note: String::new(),
                    });
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_data::Row;

    /// Д.10: новый вид столбца переводит значения, что не переводится — остаётся.
    #[test]
    fn new_kind_converts_values() {
        let int = Kind::Int {
            min: None,
            max: None,
        };
        let float = Kind::Float {
            min: None,
            max: None,
        };
        let t = |s: &str| Value::Text(s.into());
        assert_eq!(convert(&t("12"), &int), Some(Value::Number(12.0)));
        assert_eq!(convert(&t(" 2,5 "), &float), Some(Value::Number(2.5)));
        assert_eq!(convert(&Value::Number(2.6), &int), Some(Value::Number(3.0)));
        assert_eq!(convert(&t("яблоко"), &int), None, "не число — остаётся");
        assert_eq!(
            convert(&Value::Number(0.0), &Kind::Bool),
            Some(Value::Bool(false))
        );
        assert_eq!(convert(&t("Да"), &Kind::Bool), Some(Value::Bool(true)));
        assert_eq!(convert(&Value::Number(7.0), &Kind::Text), Some(t("7")));
        assert_eq!(convert(&Value::Bool(true), &Kind::Color), Some(t("да")));
        // Д.12: шанс — число 0–100, диапазон из числа — «n..n».
        assert_eq!(
            convert(&t("35 %"), &Kind::Chance),
            Some(Value::Number(35.0))
        );
        assert_eq!(
            convert(&Value::Number(140.0), &Kind::Chance),
            Some(Value::Number(100.0))
        );
        let range = Kind::Range {
            min: None,
            max: None,
        };
        assert_eq!(convert(&Value::Number(4.0), &range), Some(t("4..4")));
        assert_eq!(
            convert(&t("x"), &Kind::Text),
            None,
            "текст в текст — без правки"
        );
        let mut values = BTreeMap::from([(
            "sostav".to_string(),
            Value::List(vec![BTreeMap::from([("skolko".to_string(), t("3"))])]),
        )]);
        retype(&mut values, &["sostav".into()], "skolko", &int);
        assert_eq!(
            values["sostav"],
            Value::List(vec![BTreeMap::from([(
                "skolko".to_string(),
                Value::Number(3.0)
            )])]),
            "и во вложенном списке"
        );
    }

    #[test]
    fn rename_key_inside_lists() {
        let mut r = Row {
            id: "pirog".into(),
            base: None,
            values: BTreeMap::new(),
        };
        let mut item = BTreeMap::new();
        item.insert("chto".to_string(), Value::Text("muka".into()));
        r.values.insert("sostav".into(), Value::List(vec![item]));
        rename_key(&mut r.values, &["sostav".into()], "chto", "predmet");
        let Some(Value::List(items)) = r.values.get("sostav") else {
            panic!()
        };
        assert_eq!(items[0].get("predmet"), Some(&Value::Text("muka".into())));
        rename_key(&mut r.values, &[], "sostav", "recept");
        assert!(r.values.contains_key("recept"));
    }
}
