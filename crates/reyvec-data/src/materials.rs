//! Таблица взаимодействий (Тв.1, `docs/roadmap/posle-fabriki.md`): материалы и то, как
//! они отзываются на огонь, воду, холод, ток и удар.
//!
//! Таблица с именем [`MATERIALS`] (`data/materialy.rtable`): строка — материал, столбцы
//! `ogon`, `voda`, `holod`, `tok`, `udar` — реакция на воздействие, `daet` — что материал
//! сам даёт соседям, числа `skorost`, `gorenie`, `prochnost`. Полка движка
//! ([`BUILTIN`], `engine-content/data/materialy.rtable`) знает шесть материалов; таблица
//! проекта дописывает и заменяет строки по имени. Предмет уровня получает только
//! `material: "<имя строки>"`, мир сцены сам ведёт его температуру, влажность, холод,
//! ток и прочность.

use crate::{Data, Value};

/// Имя таблицы материалов.
pub const MATERIALS: &str = "materialy";

/// Таблица полки движка: дерево, металл, камень, ткань, вода, лёд.
pub const BUILTIN: &str = include_str!("../../../engine-content/data/materialy.rtable");

/// Воздействие на материал.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
pub enum Effect {
    Fire,
    Water,
    Cold,
    Power,
}

impl Effect {
    /// Все воздействия, что бывают у источников.
    pub const ALL: [Effect; 4] = [Self::Fire, Self::Water, Self::Cold, Self::Power];

    /// Имя столбца таблицы (`ogon`).
    pub fn column(self) -> &'static str {
        match self {
            Self::Fire => "ogon",
            Self::Water => "voda",
            Self::Cold => "holod",
            Self::Power => "tok",
        }
    }

    /// Воздействие по имени столбца.
    pub fn of_column(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.column() == text.trim())
    }
}

/// Что огонь делает с материалом.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnFire {
    /// Загорается, горит `burn` секунд и сгорает.
    Burns,
    /// Нагревается докрасна и, раскалённый, сам поджигает соседей.
    Heats,
    /// Тает и пропадает.
    Melts,
    #[default]
    Nothing,
}

/// Как материал проводит ток.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Conducts {
    Always,
    /// Только мокрый.
    WhenWet,
    #[default]
    Never,
}

/// Материал из таблицы.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Имя строки: `derevo`.
    pub id: String,
    pub name: String,
    pub fire: OnFire,
    /// Намокает от воды.
    pub soaks: bool,
    /// Замерзает от холода.
    pub freezes: bool,
    pub power: Conducts,
    /// Ломается от ударов.
    pub breaks: bool,
    /// Что даёт соседям сам.
    pub gives: Option<Effect>,
    /// Сколько секунд держать огонь или холод до реакции.
    pub react: f64,
    /// Сколько секунд горит.
    pub burn: f64,
    /// Сколько ударов выдерживает.
    pub strength: u32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            fire: OnFire::Nothing,
            soaks: false,
            freezes: false,
            power: Conducts::Never,
            breaks: false,
            gives: None,
            react: 1.0,
            burn: 5.0,
            strength: 1,
        }
    }
}

/// Материалы полки движка, дописанные и заменённые таблицей проекта, по порядку строк
/// (сначала полка).
pub fn materials(project: &Data) -> Vec<Material> {
    let (shelf, _) = Data::from_texts(&[("materialy.rtable", BUILTIN)]);
    let mut out = of_table(&shelf);
    for m in of_table(project) {
        match out.iter_mut().find(|o| o.id == m.id) {
            Some(o) => *o = m,
            None => out.push(m),
        }
    }
    out
}

/// Материалы одной таблицы `materialy` (без полки); таблицы нет — пусто.
pub fn of_table(data: &Data) -> Vec<Material> {
    let Some(table) = data.tables.get(MATERIALS) else {
        return Vec::new();
    };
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
            let num = |key: &str| v.get(key).and_then(Value::as_number);
            let d = Material::default();
            Material {
                id: row.id.clone(),
                name: text("name"),
                fire: match text("ogon").as_str() {
                    "gorit" => OnFire::Burns,
                    "nagrev" => OnFire::Heats,
                    "taet" => OnFire::Melts,
                    _ => OnFire::Nothing,
                },
                soaks: text("voda") == "mokne",
                freezes: text("holod") == "zamerz",
                power: match text("tok").as_str() {
                    "provodit" => Conducts::Always,
                    "mokryi" => Conducts::WhenWet,
                    _ => Conducts::Never,
                },
                breaks: text("udar") == "lomaetsya",
                gives: Effect::of_column(&text("daet")),
                react: num("skorost").filter(|s| *s > 0.0).unwrap_or(d.react),
                burn: num("gorenie").filter(|s| *s > 0.0).unwrap_or(d.burn),
                strength: num("prochnost").map_or(d.strength, |s| s.max(1.0) as u32),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Полка движка читается без ошибок и знает шесть материалов.
    #[test]
    fn the_shelf_has_six_materials() {
        let (shelf, problems) = Data::from_texts(&[("materialy.rtable", BUILTIN)]);
        assert!(problems.is_empty(), "{problems:?}");
        let all = of_table(&shelf);
        let ids: Vec<&str> = all.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["derevo", "metall", "kamen", "tkan", "voda", "led"],
            "{all:?}"
        );
        let wood = &all[0];
        assert_eq!(wood.fire, OnFire::Burns);
        assert!(wood.soaks && wood.breaks);
        assert_eq!(wood.power, Conducts::WhenWet);
        assert_eq!(wood.strength, 3);
        assert_eq!(all[4].gives, Some(Effect::Water));
        assert_eq!(all[5].fire, OnFire::Melts);
    }

    /// Таблица проекта заменяет строку полки по имени и дописывает свои.
    #[test]
    fn the_project_overrides_and_adds_rows() {
        let table = r#"(format: "reyvec-table", version: 1, title: "Материалы",
    columns: [
        (id: "name", title: "Название", kind: Text, required: true),
        (id: "ogon", title: "Огонь", kind: Choice(["gorit", "nagrev", "taet", "net"])),
        (id: "skorost", title: "Скорость", kind: Float(min: 0)),
    ],
    rows: [
        (id: "kamen", values: {"name": "Горючий камень", "ogon": "gorit"}),
        (id: "bumaga", values: {"name": "Бумага", "ogon": "gorit", "skorost": 0.2}),
    ],
)"#;
        let (data, problems) = Data::from_texts(&[("materialy.rtable", table)]);
        assert!(problems.is_empty(), "{problems:?}");
        let all = materials(&data);
        assert_eq!(all.len(), 7);
        let stone = all.iter().find(|m| m.id == "kamen").unwrap();
        assert_eq!(
            (stone.name.as_str(), stone.fire),
            ("Горючий камень", OnFire::Burns)
        );
        let paper = all.last().unwrap();
        assert_eq!((paper.id.as_str(), paper.react), ("bumaga", 0.2));
    }
}
