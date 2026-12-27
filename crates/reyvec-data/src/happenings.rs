//! Режиссёр событий (Сц.5, `docs/roadmap/posle-fabriki.md`): таблица случайных событий
//! уровня. Строка — событие: вес (как часто выпадает), пауза (не чаще), условие по памяти
//! игры, кому и что сделать, сколько длится (потом сделанное отменяется) и что записать
//! в память. Какой таблицей пользоваться, говорит предмет уровня с деталью `director`;
//! таблиц событий в проекте может быть сколько угодно, узнаются они по столбцам
//! [`COLUMNS`].

use crate::{Data, Value};

/// Столбцы, по которым таблица узнаётся как таблица событий.
pub const COLUMNS: [&str; 3] = ["ves", "komu", "delat"];

/// Что событие делает с целью: имя из столбца `delat`.
pub const ACTIONS: [&str; 10] = [
    "open", "close", "toggle", "show", "hide", "start", "stop", "play", "talk", "count",
];

/// Событие из таблицы.
#[derive(Clone, Debug, PartialEq)]
pub struct Happening {
    /// Имя строки: `groza`.
    pub id: String,
    /// Название для журнала и подписей: «Гроза».
    pub name: String,
    /// Вес: событие с весом 2 выпадает вдвое чаще события с весом 1. 0 — не выпадает.
    pub weight: f64,
    /// Не чаще, чем раз в столько секунд.
    pub pause: f64,
    /// Только если в памяти игры этот ключ больше нуля (пусто — всегда).
    pub need: String,
    /// Только если этого ключа в памяти нет или он ноль (пусто — всегда).
    pub forbid: String,
    /// Кому: имя предмета уровня или `#метка`.
    pub to: String,
    /// Что сделать: одно из [`ACTIONS`].
    pub action: String,
    /// Сколько секунд длится: потом открытое закрывается, показанное прячется,
    /// запущенное встаёт. 0 — не отменять.
    pub lasts: f64,
    /// Ключ памяти игры, к которому прибавить единицу (пусто — ничего).
    pub mark: String,
}

/// Все таблицы событий проекта по именам.
pub fn tables(data: &Data) -> std::collections::BTreeMap<String, Vec<Happening>> {
    data.tables
        .iter()
        .filter(|(_, t)| COLUMNS.iter().all(|c| t.columns.iter().any(|k| k.id == *c)))
        .map(|(name, _)| (name.clone(), of_table(data, name).unwrap_or_default()))
        .collect()
}

/// События таблицы `name`; такой таблицы нет — `None`.
pub fn of_table(data: &Data, name: &str) -> Option<Vec<Happening>> {
    let table = data.tables.get(name)?;
    Some(
        table
            .rows
            .iter()
            .map(|row| {
                let v = table.resolved(row);
                let text = |key: &str| -> String {
                    v.get(key)
                        .and_then(Value::as_text)
                        .unwrap_or_default()
                        .trim()
                        .to_owned()
                };
                let num = |key: &str| {
                    v.get(key)
                        .and_then(Value::as_number)
                        .filter(|n| n.is_finite() && *n >= 0.0)
                };
                let name = text("name");
                Happening {
                    name: if name.is_empty() {
                        row.id.clone()
                    } else {
                        name
                    },
                    id: row.id.clone(),
                    weight: num("ves").unwrap_or(1.0),
                    pause: num("pauza").unwrap_or(0.0),
                    need: text("nuzhno"),
                    forbid: text("nelzya"),
                    to: text("komu"),
                    action: text("delat").to_lowercase(),
                    lasts: num("dolgo").unwrap_or(0.0),
                    mark: text("zapis"),
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r##"(
        format: "reyvec-table",
        version: 1,
        title: "События двора",
        columns: [
            (id: "name", title: "Название", kind: Text, required: true),
            (id: "ves", title: "Вес", kind: Float(min: 0)),
            (id: "pauza", title: "Не чаще, с", kind: Float(min: 0)),
            (id: "nuzhno", title: "Только если", kind: Text),
            (id: "komu", title: "Кому", kind: Text),
            (id: "delat", title: "Что сделать", kind: Choice(["show", "hide", "start", "stop"])),
            (id: "dolgo", title: "Длится, с", kind: Float(min: 0)),
            (id: "zapis", title: "Запомнить", kind: Text),
        ],
        rows: [
            (id: "groza", values: {"name": "Гроза", "ves": 2.0, "pauza": 30.0, "komu": "туча", "delat": "start", "dolgo": 5.0, "zapis": "bylo.groza"}),
            (id: "vorona", values: {"name": "Ворона", "nuzhno": "zerno", "komu": "#птицы", "delat": "show"}),
        ],
    )"##;

    #[test]
    fn rows_become_happenings_and_the_table_is_found_by_its_columns() {
        let (data, problems) = Data::from_texts(&[("sobytiya.rtable", TABLE)]);
        assert!(problems.is_empty(), "{problems:?}");
        let all = tables(&data);
        let list = &all["sobytiya"];
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Гроза");
        assert_eq!(list[0].weight, 2.0);
        assert_eq!(list[0].pause, 30.0);
        assert_eq!(list[0].lasts, 5.0);
        assert_eq!(list[0].action, "start");
        assert_eq!(list[0].mark, "bylo.groza");
        // Пустые клетки — по умолчанию: вес 1, без паузы, без отмены.
        assert_eq!(list[1].weight, 1.0);
        assert_eq!(list[1].pause, 0.0);
        assert_eq!(list[1].need, "zerno");
        assert_eq!(list[1].to, "#птицы");
        let (other, _) = Data::from_texts(&[("materialy.rtable", crate::materials::BUILTIN)]);
        assert!(tables(&other).is_empty(), "материалы — не события");
    }
}
