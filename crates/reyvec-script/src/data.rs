//! Данные игры для скриптов (Д.3): таблица `data` в Luau.
//!
//! ```lua
//! function update(me, hero, dt)
//!     if me.touching then
//!         hero.hp = hero.hp + data.eda.yabloko.lechit
//!     end
//! end
//! ```
//!
//! Таблицы из папки `data/` проекта (`reyvec-data`) кладутся в Luau один раз, когда мир
//! создаётся, и только на чтение: `data.<таблица>.<строка>.<поле>`. Пустое поле — пустое
//! значение своего вида (0, "", false, пустой список). Опечатка в имени таблицы, строки или
//! поля — понятная ошибка Luau со строкой скрипта («нет строки «yablok» в таблице eda»),
//! а не тихий `nil`. Перебрать строки: `for id, row in pairs(data.eda) do … end`.

use std::collections::BTreeMap;

use mlua::{Lua, Table, Value as Lv};
use reyvec_data::{Column, Data, Kind, Value};

use crate::story::err;

/// Кладёт `data` в глобальные имена Luau.
pub(crate) fn install(lua: &Lua, data: &Data) -> mlua::Result<()> {
    let root = lua.create_table()?;
    for (tid, t) in &data.tables {
        let rows = lua.create_table()?;
        for r in &t.rows {
            let at = format!("{tid}.{}", r.id);
            // Д.13: поля, не заданные у строки, берутся у её образца.
            let values = if r.base.is_some() {
                t.resolved(r)
            } else {
                r.values.clone()
            };
            let row = row_table(lua, &t.columns, &values, &at, Some(&r.id))?;
            rows.raw_set(r.id.as_str(), row)?;
        }
        strict(lua, &rows, format!("таблице {tid}"), "строки")?;
        rows.set_readonly(true);
        root.raw_set(tid.as_str(), rows)?;
    }
    strict(lua, &root, "data".into(), "таблицы")?;
    root.set_readonly(true);
    lua.globals().raw_set("data", root)?;
    Ok(())
}

/// Блок персонажа (Бл.1): по полям вида блока, если он известен, иначе как записан.
pub(crate) fn block_table(
    lua: &Lua,
    columns: Option<&[Column]>,
    values: &BTreeMap<String, Value>,
    place: &str,
) -> mlua::Result<Table> {
    match columns {
        Some(cols) => row_table(lua, cols, values, place, None),
        None => {
            let guess: Vec<Column> = values
                .iter()
                .map(|(id, v)| Column {
                    id: id.clone(),
                    title: String::new(),
                    kind: match v {
                        Value::List(_) => Kind::List(Vec::new()),
                        _ => Kind::Text,
                    },
                    required: false,
                    note: String::new(),
                })
                .collect();
            row_table(lua, &guess, values, place, None)
        }
    }
}

/// Строка таблицы: поле → значение; вложенный список — массив таких же строк.
fn row_table(
    lua: &Lua,
    columns: &[Column],
    values: &BTreeMap<String, Value>,
    place: &str,
    id: Option<&str>,
) -> mlua::Result<Table> {
    let row = lua.create_table()?;
    if let Some(id) = id {
        row.raw_set("id", id)?;
    }
    for c in columns {
        let v = values.get(&c.id).cloned().unwrap_or_else(|| c.kind.empty());
        let lv = match (&c.kind, v) {
            (Kind::List(inner), Value::List(items)) => {
                let list = lua.create_table()?;
                for (i, item) in items.iter().enumerate() {
                    let at = format!("{place}.{}[{}]", c.id, i + 1);
                    let t = if inner.is_empty() {
                        block_table(lua, None, item, &at)?
                    } else {
                        row_table(lua, inner, item, &at, None)?
                    };
                    list.raw_set(i + 1, t)?;
                }
                list.set_readonly(true);
                Lv::Table(list)
            }
            // Д.12: несколько ссылок — массив имён, диапазон — `{ min, max }`.
            (Kind::Refs(_), Value::Text(s)) => {
                let list = lua.create_table()?;
                for (i, id) in reyvec_data::split_refs(&s).into_iter().enumerate() {
                    list.raw_set(i + 1, id)?;
                }
                list.set_readonly(true);
                Lv::Table(list)
            }
            // Пустой или неверный диапазон — таблица без `min` и `max` (ошибку видно в
            // «Проверке» редактора).
            (Kind::Range { .. }, Value::Text(s)) => {
                let r = lua.create_table()?;
                if let Some((from, to)) = reyvec_data::parse_range(&s) {
                    r.raw_set("min", from)?;
                    r.raw_set("max", to)?;
                }
                r.set_readonly(true);
                Lv::Table(r)
            }
            (_, Value::Number(n)) => Lv::Number(n),
            (_, Value::Bool(b)) => Lv::Boolean(b),
            (_, Value::Text(s)) => Lv::String(lua.create_string(&s)?),
            (_, Value::List(_)) => Lv::Table(lua.create_table()?),
        };
        row.raw_set(c.id.as_str(), lv)?;
    }
    strict(lua, &row, format!("строке {place}"), "поля")?;
    row.set_readonly(true);
    Ok(row)
}

/// Чтение несуществующего имени — ошибка «нет строки «x» в таблице eda».
fn strict(lua: &Lua, t: &Table, whose: String, what: &'static str) -> mlua::Result<()> {
    let meta = lua.create_table()?;
    meta.raw_set(
        "__index",
        lua.create_function(move |lua, (_, key): (Lv, Lv)| -> mlua::Result<Lv> {
            let key = match key {
                Lv::String(s) => s.to_string_lossy(),
                other => format!("{other:?}"),
            };
            Err(err(lua, format!("нет {what} «{key}» в {whose}")))
        })?,
    )?;
    t.set_metatable(Some(meta))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{ActorIn, HeroIn, Scripts};

    fn scripts() -> Scripts {
        let mut s = Scripts::new();
        let (data, problems) = reyvec_data::Data::from_texts(reyvec_data::EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        s.set_data(&data);
        s
    }

    fn run(s: &mut Scripts, name: &str, source: &str) {
        let id = s.load_text(name, source);
        let actor = s.actor(id).unwrap();
        let input = ActorIn {
            touching: true,
            alive: true,
            ..ActorIn::default()
        };
        s.run(&actor, &input, &HeroIn::default(), 0.016);
    }

    #[test]
    fn script_reads_tables() {
        let mut s = scripts();
        run(
            &mut s,
            "eda.luau",
            r#"function update(me)
                assert(data.eda.yabloko.lechit == 10)
                assert(data.eda.yabloko.name == "Яблоко")
                assert(data.eda.yabloko.id == "yabloko")
                assert(data.eda.hleb.lechit == 15)
                assert(data.predmety.ruda.ves == 1.5)
                -- Пустой список — пустая таблица, ссылка — имя строки.
                assert(#data.eda.yabloko.sostav == 0)
                local chto = data.eda.pirog.sostav[1].chto
                assert(data.predmety[chto].name == "Мука")
                local n = 0
                for id, row in pairs(data.predmety) do n = n + 1 end
                assert(n == 4)
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// Бл.1: блоки персонажа по видам из `data/bloki`; пустые поля — по виду.
    #[test]
    fn character_blocks() {
        let mut s = Scripts::new();
        let (story, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        s.set_story(story);
        let (mut data, _) = reyvec_data::Data::from_texts(reyvec_data::EXAMPLE);
        s.set_data(&data);
        run(
            &mut s,
            "bloki.luau",
            r#"function update(me)
                local h = npc.block("kuznec", "harakteristiki")
                assert(h.sila == 8 and h.zdorovie == 120)
                local t = npc.block("kuznec", "torgovlya")
                assert(t.tovar[2].chto == "mech" and t.tovar[2].cena == 45)
                assert(data.predmety[t.tovar[1].chto].name == "Нож")
                assert(npc.block("uchenik", "harakteristiki") == nil)
                assert(npc.block("kuznec", "boi") == nil)
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        // Вида «Торговля» нет в данных — игра этот блок не загружает.
        data.tables.remove("torgovlya");
        let mut s2 = Scripts::new();
        let (story, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        s2.set_data(&data);
        s2.set_story(story);
        run(
            &mut s2,
            "bez.luau",
            r#"function update(me)
                assert(npc.block("kuznec", "torgovlya") == nil)
                assert(npc.block("kuznec", "harakteristiki").udacha == 3)
            end"#,
        );
        assert!(s2.errors().is_empty(), "{:?}", s2.errors());
    }

    /// Д.12: несколько ссылок — массив имён, шанс — число, диапазон — `{ min, max }`.
    #[test]
    fn script_reads_refs_chance_and_range() {
        let mut s = scripts();
        run(
            &mut s,
            "dobycha.luau",
            r#"function update(me)
                local razb = data.dobycha.razboinik
                assert(#razb.vsegda == 2 and razb.vsegda[1] == "nozh" and razb.vsegda[2] == "muka")
                assert(data.predmety[razb.vsegda[2]].name == "Мука")
                local v = data.dobycha.volk.spisok[1]
                assert(v.chto == "muka" and v.shans == 60)
                assert(v.skolko.min == 1 and v.skolko.max == 3)
                assert(#data.dobycha.volk.vsegda == 1)
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// Д.13: строка с образцом читается со всеми полями образца.
    #[test]
    fn row_with_base_reads_inherited_fields() {
        let text = r#"(
            format: "reyvec-table",
            columns: [(id: "name", kind: Text), (id: "uron", kind: Int()), (id: "ves", kind: Float())],
            rows: [
                (id: "mech", values: {"name": "Меч", "uron": 10, "ves": 2.0}),
                (id: "ognenny", base: "mech", values: {"name": "Огненный меч", "uron": 15}),
            ],
        )"#;
        let (data, problems) = reyvec_data::Data::from_texts(&[("oruzhie.rtable", text)]);
        assert!(problems.is_empty(), "{problems:?}");
        let mut s = Scripts::new();
        s.set_data(&data);
        run(
            &mut s,
            "obrazec.luau",
            r#"function update(me)
                local o = data.oruzhie.ognenny
                assert(o.name == "Огненный меч" and o.uron == 15 and o.ves == 2)
                assert(data.oruzhie.mech.uron == 10)
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    #[test]
    fn typos_are_errors_and_tables_read_only() {
        let mut s = scripts();
        run(
            &mut s,
            "opechatka.luau",
            "function update(me) local x = data.eda.yablok end",
        );
        let errors = s.errors();
        assert!(
            errors
                .iter()
                .any(|e| e.contains("нет строки «yablok» в таблице eda")),
            "{errors:?}"
        );
        let mut s = scripts();
        run(
            &mut s,
            "pole.luau",
            "function update(me) local x = data.eda.yabloko.lechitt end",
        );
        assert!(
            s.errors().iter().any(|e| e.contains("нет поля «lechitt»")),
            "{:?}",
            s.errors()
        );
        let mut s = scripts();
        run(
            &mut s,
            "zapis.luau",
            "function update(me) data.eda.yabloko.lechit = 99 end",
        );
        assert!(!s.errors().is_empty(), "таблицы только для чтения");
    }
}
