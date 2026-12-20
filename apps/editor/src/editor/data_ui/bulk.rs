//! Правка многих строк разом (Д.10): выбрать строки галочками и задать одно поле всем —
//! значением или, у чисел, прибавить или умножить («всем мечам урон +2»).

use std::collections::{BTreeMap, BTreeSet};

use egui::{Id, RichText, Ui};
use reyvec_data::{Data, Kind, Table, Value};

use super::super::theme::*;
use super::StoryNames;

/// Что сделать с полем.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Op {
    /// Поставить значение.
    #[default]
    Set,
    /// Прибавить число.
    Add,
    /// Умножить на число.
    Mul,
    /// Убрать значение.
    Clear,
}

/// Окно «Задать поле»: столбец, действие и значение.
#[derive(Clone, Debug, Default)]
pub(super) struct Bulk {
    pub column: Option<String>,
    pub op: Op,
    /// Значение под именем столбца — так его рисует обычное поле ячейки.
    pub value: BTreeMap<String, Value>,
}

/// Задать поле `column` строкам `ids`. Возвращает, сколько строк поменялось.
/// Прибавить и умножить работают только с числами; строку без числа «+2» делает 2.
pub(super) fn apply(
    t: &mut Table,
    ids: &BTreeSet<String>,
    column: &str,
    op: Op,
    value: Option<&Value>,
) -> usize {
    let Some(c) = t.column(column) else {
        return 0;
    };
    let numeric = matches!(c.kind, Kind::Int { .. } | Kind::Float { .. });
    let int = matches!(c.kind, Kind::Int { .. });
    let mut n = 0;
    for r in t.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
        let old = r.values.get(column).cloned();
        let new = match op {
            Op::Clear => None,
            Op::Set => value.cloned(),
            Op::Add | Op::Mul if numeric => {
                let k = value.and_then(Value::as_number).unwrap_or(0.0);
                let x = old.as_ref().and_then(Value::as_number).unwrap_or(0.0);
                let y = if op == Op::Add { x + k } else { x * k };
                Some(Value::Number(if int { y.round() } else { y }))
            }
            Op::Add | Op::Mul => old.clone(),
        };
        if new != old {
            match new {
                Some(v) => r.values.insert(column.to_string(), v),
                None => r.values.remove(column),
            };
            n += 1;
        }
    }
    n
}

/// Полоса над листом, когда выбраны строки: «Выбрано N», «Задать поле…», «Удалить»,
/// «Снять выбор». Возвращает, что нажали.
pub(super) enum Action {
    Apply,
    Delete,
    Clear,
}

pub(super) fn bar(
    ui: &mut Ui,
    t: &Table,
    data: &Data,
    story: &StoryNames,
    selected: usize,
    bulk: &mut Bulk,
) -> Option<Action> {
    let mut act = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Выбрано строк: {selected}"))
                .color(SELECT)
                .strong(),
        );
        ui.add_space(GAP_L);
        let cols: Vec<&reyvec_data::Column> = t
            .columns
            .iter()
            .filter(|c| !matches!(c.kind, Kind::List(_)))
            .collect();
        if bulk
            .column
            .as_ref()
            .is_none_or(|id| cols.iter().all(|c| &c.id != id))
        {
            bulk.column = cols.first().map(|c| c.id.clone());
        }
        let Some(col) = bulk
            .column
            .as_ref()
            .and_then(|id| cols.iter().find(|c| &c.id == id))
            .copied()
        else {
            return;
        };
        let name = |c: &reyvec_data::Column| {
            if c.title.trim().is_empty() {
                c.id.clone()
            } else {
                c.title.clone()
            }
        };
        crate::editor::widgets::combo("data-bulk-col")
            .selected_text(name(col))
            .width(150.0)
            .show_ui(ui, |ui| {
                for c in &cols {
                    if ui.selectable_label(c.id == col.id, name(c)).clicked() {
                        bulk.column = Some(c.id.clone());
                        bulk.value.clear();
                    }
                }
            });
        let numeric = matches!(col.kind, Kind::Int { .. } | Kind::Float { .. });
        if !numeric && matches!(bulk.op, Op::Add | Op::Mul) {
            bulk.op = Op::Set;
        }
        let ops: &[(Op, &str)] = if numeric {
            &[
                (Op::Set, "="),
                (Op::Add, "+"),
                (Op::Mul, "×"),
                (Op::Clear, "пусто"),
            ]
        } else {
            &[(Op::Set, "="), (Op::Clear, "пусто")]
        };
        for (op, label) in ops {
            ui.selectable_value(&mut bulk.op, *op, *label);
        }
        if bulk.op != Op::Clear {
            // Для «+» и «×» поле — просто число, без пределов столбца.
            let field = if matches!(bulk.op, Op::Add | Op::Mul) {
                reyvec_data::Column {
                    kind: Kind::Float {
                        min: None,
                        max: None,
                    },
                    ..col.clone()
                }
            } else {
                col.clone()
            };
            super::cells::value_cell(
                ui,
                data,
                story,
                &field,
                &mut bulk.value,
                Id::unique("data-bulk-value"),
                130.0,
            );
        }
        if ui
            .button("Применить")
            .on_hover_text("Всем выбранным строкам; Ctrl+Z отменит одним шагом")
            .clicked()
        {
            act = Some(Action::Apply);
        }
        ui.add_space(GAP_L);
        if ui
            .button(RichText::new("Удалить выбранные").color(BAD))
            .on_hover_text("Ctrl+Z вернёт")
            .clicked()
        {
            act = Some(Action::Delete);
        }
        if ui.button("Снять выбор").clicked() {
            act = Some(Action::Clear);
        }
    });
    act
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eda() -> Table {
        let (data, _) = Data::from_texts(reyvec_data::EXAMPLE);
        data.tables["eda"].clone()
    }

    fn ids(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn set_add_multiply_and_clear_selected_rows() {
        let mut t = eda();
        let two = ids(&["yabloko", "hleb"]);
        let lechit = |t: &Table, id: &str| t.row(id).unwrap().values.get("lechit").cloned();
        assert_eq!(
            apply(&mut t, &two, "lechit", Op::Add, Some(&Value::Number(2.0))),
            2
        );
        assert_eq!(lechit(&t, "yabloko"), Some(Value::Number(12.0)));
        assert_eq!(lechit(&t, "hleb"), Some(Value::Number(17.0)));
        assert_eq!(lechit(&t, "pirog"), Some(Value::Number(40.0)), "не выбран");
        apply(&mut t, &two, "lechit", Op::Mul, Some(&Value::Number(1.5)));
        assert_eq!(
            lechit(&t, "yabloko"),
            Some(Value::Number(18.0)),
            "целое округляется"
        );
        let n = apply(
            &mut t,
            &two,
            "vid",
            Op::Set,
            Some(&Value::Text("myaso".into())),
        );
        assert_eq!(n, 2);
        assert_eq!(
            apply(
                &mut t,
                &two,
                "vid",
                Op::Set,
                Some(&Value::Text("myaso".into()))
            ),
            0,
            "то же значение — не правка"
        );
        apply(&mut t, &two, "cvet", Op::Clear, None);
        assert!(!t.row("hleb").unwrap().values.contains_key("cvet"));
        assert_eq!(
            apply(&mut t, &two, "vid", Op::Add, Some(&Value::Number(1.0))),
            0,
            "текст не складывается"
        );
        assert_eq!(apply(&mut t, &two, "net", Op::Clear, None), 0);
    }
}
