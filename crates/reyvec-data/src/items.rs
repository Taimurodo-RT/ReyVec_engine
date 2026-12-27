//! Предметы игры как данные проекта (Жн.2, `docs/roadmap/zhanry.md`).
//!
//! Таблица с именем [`ITEMS`] (файл `data/predmety.rtable` или в любой папке `data/`) —
//! все предметы игры: ключи, оружие, награды, расходники, умения. Её столбцы с особыми
//! именами движок понимает сам:
//!
//! - `name` — название для людей (обязательно);
//! - `vid` — вид: [`KINDS`] (`klyuch`, `oruzhie`, `nagrada`, `rashodnik`, `umenie`,
//!   `osoboe`);
//! - `znachok` — картинка (путь в проекте), `opisanie` — описание;
//! - `umenie` — какое умение героя даёт находка (`dash`, `double_jump`…, Жн.3).
//!
//! - `uron`, `dlina`, `vystrel` — оружие (Жн.16): урон удара, длина удара и скорость
//!   снаряда (больше 0 — оружие стреляет по прицелу, а не бьёт вблизи). Герой, взявший
//!   оружие, бьёт им; без столбцов — бьёт, как написано в `player.attack`.
//!
//! Остальные столбцы — свои у игры (`uron`, `skorost`, `razbros`), скрипты читают их как
//! любую таблицу: `data.predmety.mech.uron`. Предмет лежит в мире деталью `item: "<имя
//! строки>"`, выдаётся скриптом (`progress.add("item.<имя>")`) или сюжетом.
//!
//! Таблица с именем [`COMBOS`] (`data/sochetaniya.rtable`) — сочетания вещей (Жн.6):
//! столбцы `a` и `b` — какие две вещи соединить (порядок не важен), `result` — что
//! получится, `say` — что сказать. Обе вещи тратятся по одной, результат — в руку.

use crate::{Data, Value};

/// Имя таблицы предметов.
pub const ITEMS: &str = "predmety";

/// Виды предметов (столбец `vid`): имя в файле и название для людей.
pub const KINDS: &[(&str, &str)] = &[
    ("klyuch", "ключ"),
    ("oruzhie", "оружие"),
    ("nagrada", "награда"),
    ("rashodnik", "расходник"),
    ("umenie", "умение"),
    ("osoboe", "особое"),
];

/// Предмет из таблицы.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// Имя строки: `klyuch_sklad`.
    pub id: String,
    /// Название для людей.
    pub name: String,
    /// Вид из [`KINDS`]; пусто — не указан.
    pub kind: String,
    /// Картинка: путь в проекте.
    pub icon: String,
    pub about: String,
    /// Умение героя, которое даёт находка (Жн.3); пусто — никакое.
    pub ability: String,
    /// Оружие (Жн.16): есть урон `uron` или вид `oruzhie`.
    pub weapon: Option<Weapon>,
}

/// Оружие из таблицы предметов (Жн.16).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weapon {
    /// Урон одного попадания (0 — как у героя).
    pub damage: u32,
    /// Длина удара (0 — как у героя).
    pub reach: f64,
    /// Скорость снаряда; 0 — оружие ближнего боя.
    pub shot: f64,
    /// Бой таблицей (Иг.3): замах, удар и возврат, секунды (0 — как у героя).
    pub windup: f64,
    pub active: f64,
    pub recover: f64,
    /// Отброс цели вбок и вверх, скорость (0 — как у героя).
    pub knockback: [f64; 2],
    /// Стоп-кадр при попадании, секунды (`None` — как у героя; 0 — без стоп-кадра).
    pub hit_stop: Option<f64>,
}

/// Запись памяти игры с предметом «в руке» (Жн.6): имя строки таблицы или пусто.
/// Предмет в руке игрок «использует на» месте (`spot` с `uses`).
pub const HAND: &str = "hand";

/// Имя таблицы сочетаний вещей (Жн.6).
pub const COMBOS: &str = "sochetaniya";

/// Сочетание двух вещей (Жн.6): из `a` и `b` получается `result`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Combo {
    pub a: String,
    pub b: String,
    pub result: String,
    /// Что сказать игроку; пусто — название результата.
    pub say: String,
}

/// Все сочетания проекта; таблицы нет — пусто. Строки без `a`, `b` или `result`
/// пропускаются.
pub fn combos(data: &Data) -> Vec<Combo> {
    let Some(table) = data.tables.get(COMBOS) else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .filter_map(|row| {
            let v = table.resolved(row);
            let text = |key: &str| -> String {
                v.get(key)
                    .and_then(Value::as_text)
                    .unwrap_or_default()
                    .trim()
                    .to_owned()
            };
            let c = Combo {
                a: text("a"),
                b: text("b"),
                result: text("result"),
                say: text("say"),
            };
            (!c.a.is_empty() && !c.b.is_empty() && !c.result.is_empty()).then_some(c)
        })
        .collect()
}

/// Сочетание вещей `x` и `y` в любом порядке.
pub fn combo<'a>(combos: &'a [Combo], x: &str, y: &str) -> Option<&'a Combo> {
    combos
        .iter()
        .find(|c| (c.a == x && c.b == y) || (c.a == y && c.b == x))
}

/// Имя записи в памяти игры (Жн.1), где лежит, сколько у игрока этого предмета.
pub fn memory_key(id: &str) -> String {
    format!("item.{id}")
}

/// Все предметы проекта по порядку строк; таблицы нет — пусто.
pub fn items(data: &Data) -> Vec<Item> {
    let Some(table) = data.tables.get(ITEMS) else {
        return Vec::new();
    };
    let text = |v: &std::collections::BTreeMap<String, Value>, key: &str| -> String {
        v.get(key)
            .and_then(Value::as_text)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    table
        .rows
        .iter()
        .map(|row| {
            let v = table.resolved(row);
            Item {
                id: row.id.clone(),
                name: text(&v, "name"),
                kind: text(&v, "vid"),
                icon: text(&v, "znachok"),
                about: text(&v, "opisanie"),
                ability: text(&v, "umenie"),
                weapon: {
                    let num = |key: &str| v.get(key).and_then(Value::as_number);
                    let kind = text(&v, "vid");
                    (kind == "oruzhie" || num("uron").is_some()).then(|| Weapon {
                        damage: num("uron").unwrap_or(0.0).max(0.0) as u32,
                        reach: num("dlina").unwrap_or(0.0).max(0.0),
                        shot: num("vystrel").unwrap_or(0.0).max(0.0),
                        windup: num("zamah").unwrap_or(0.0).max(0.0),
                        active: num("udar").unwrap_or(0.0).max(0.0),
                        recover: num("vozvrat").unwrap_or(0.0).max(0.0),
                        knockback: [
                            num("otbros").unwrap_or(0.0).max(0.0),
                            num("podbros").unwrap_or(0.0).max(0.0),
                        ],
                        hit_stop: num("stop").map(|v| v.max(0.0)),
                    })
                },
            }
        })
        .collect()
}

/// Предмет по имени строки.
pub fn item(data: &Data, id: &str) -> Option<Item> {
    items(data).into_iter().find(|i| i.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"(
    format: "reyvec-table",
    version: 1,
    title: "Предметы",
    columns: [
        (id: "name", title: "Название", kind: Text, required: true),
        (id: "vid", title: "Вид", kind: Choice(["klyuch", "oruzhie", "nagrada", "rashodnik", "umenie", "osoboe"])),
        (id: "znachok", title: "Значок", kind: Asset),
        (id: "umenie", title: "Умение", kind: Text),
        (id: "uron", title: "Урон", kind: Int(min: 0)),
    ],
    rows: [
        (id: "pero", values: {"name": "Перо", "vid": "umenie", "umenie": "double_jump"}),
        (id: "mech", values: {"name": "Меч", "vid": "oruzhie", "uron": 3}),
        (id: "mech_ogon", base: "mech", values: {"name": "Огненный меч", "uron": 5}),
    ],
)"#;

    #[test]
    fn items_come_from_the_table_with_bases() {
        let (data, problems) = Data::from_texts(&[("predmety.rtable", TABLE)]);
        assert!(problems.is_empty(), "{problems:?}");
        let all = items(&data);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].ability, "double_jump");
        let fire = item(&data, "mech_ogon").unwrap();
        assert_eq!(
            (fire.name.as_str(), fire.kind.as_str()),
            ("Огненный меч", "oruzhie")
        );
        assert!(item(&data, "net").is_none());
        assert!(items(&Data::default()).is_empty());
        assert_eq!(memory_key("pero"), "item.pero");
    }

    #[test]
    fn combos_match_in_any_order() {
        let table = r#"(
    format: "reyvec-table",
    version: 1,
    title: "Сочетания",
    columns: [
        (id: "a", title: "Вещь 1", kind: Text, required: true),
        (id: "b", title: "Вещь 2", kind: Text, required: true),
        (id: "result", title: "Получится", kind: Text, required: true),
        (id: "say", title: "Сказать", kind: Text),
    ],
    rows: [
        (id: "luk", values: {"a": "palka", "b": "verevka", "result": "luk", "say": "Вышел лук"}),
    ],
)"#;
        let (data, problems) = Data::from_texts(&[("sochetaniya.rtable", table)]);
        assert!(problems.is_empty(), "{problems:?}");
        let all = combos(&data);
        assert_eq!(all.len(), 1);
        assert_eq!(combo(&all, "verevka", "palka").unwrap().result, "luk");
        assert!(combo(&all, "palka", "palka").is_none());
    }
}
