//! Редактор сохранений (Пв.4, `docs/roadmap/posle-fabriki.md`): файл сохранения игры
//! таблицей — уровень, монеты, герой и память игры с названиями из «Данных» — и правка
//! «запись=значение». Игра потом продолжает с исправленного места («Продолжить»).
//!
//! Память игры лежит в сохранении нынешнего уровня (`SaveState::progress`): правка
//! памяти меняет её там. Предметы показываются названиями таблицы `predmety`
//! (`item.mech` → «Меч»), умения — `ability.*`, опыт и уровень героя — `xp`, `level`.

use reyvec_script::{Layer, Progress, Value};

use crate::GameSave;

/// Сохранение таблицей: строка на запись, «что — значение — откуда».
pub fn describe(save: &GameSave, data: Option<&reyvec_data::Data>) -> String {
    let names: std::collections::BTreeMap<String, String> = data
        .map(reyvec_data::items::items)
        .unwrap_or_default()
        .into_iter()
        .map(|i| {
            let name = if i.name.is_empty() {
                i.id.clone()
            } else {
                i.name
            };
            (reyvec_data::items::memory_key(&i.id), name)
        })
        .collect();
    let mut out = String::new();
    out += &format!("Уровень: {}\n", save.level);
    out += &format!("Монеты (coins): {}\n", save.coins);
    if let Some(level) = save.levels.get(&save.level) {
        for (i, h) in level.hero.iter().chain(&level.heroes).enumerate() {
            let who = if level.hero.is_some() && i == 0 {
                "Герой".to_owned()
            } else {
                format!("Герой {}", h.key)
            };
            out += &format!(
                "{who}: здоровье (hp) {}, ключи (keys) {}, место ({:.2}, {:.2})\n",
                h.hp, h.keys, h.at[0], h.at[1]
            );
        }
    }
    let memory = memory(save);
    if memory.game.is_empty() {
        out += "Память игры пуста.\n";
    } else {
        out += "Память игры:\n";
        for (k, v) in &memory.game {
            let about = if let Some(n) = names.get(k) {
                format!("  ({n})")
            } else if let Some(a) = k.strip_prefix("ability.") {
                format!("  (умение {a})")
            } else if k == "xp" {
                "  (опыт героя)".to_owned()
            } else if k == "level" {
                "  (уровень героя)".to_owned()
            } else {
                String::new()
            };
            out += &format!("  {k} = {}{about}\n", show(v));
        }
    }
    if save.levels.len() > 1 {
        let left: Vec<&str> = save
            .levels
            .keys()
            .filter(|k| **k != save.level)
            .map(String::as_str)
            .collect();
        out += &format!("Пройденные уровни: {}\n", left.join(", "));
    }
    out
}

fn show(v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { "да" } else { "нет" }.to_owned(),
        Value::Int(n) => n.to_string(),
        Value::Float(n) => format!("{n}"),
        Value::Text(t) => format!("«{t}»"),
    }
}

/// Память игры из сохранения нынешнего уровня (пусто — нет).
pub fn memory(save: &GameSave) -> Progress {
    let mut p = Progress::default();
    if let Some(text) = save
        .levels
        .get(&save.level)
        .and_then(|l| l.progress.as_deref())
    {
        let _ = p.load(text);
    }
    p
}

/// Значение из текста правки: `да`/`true`, `нет`/`false`, целое, дробное, иначе текст.
fn value(text: &str) -> Value {
    match text.trim() {
        "да" | "true" => Value::Bool(true),
        "нет" | "false" => Value::Bool(false),
        t => t
            .parse::<i64>()
            .map(Value::Int)
            .or_else(|_| t.replace(',', ".").parse::<f64>().map(Value::Float))
            .unwrap_or_else(|_| Value::Text(t.to_owned())),
    }
}

/// Правки `запись=значение`: `coins`, `hp`, `keys` (у управляемого героя) или запись
/// памяти игры; пустое значение (`item.mech=`) убирает запись. Возвращает, что
/// поменялось, словами; ошибка — неверная правка, ничего не меняется.
pub fn apply(save: &mut GameSave, edits: &[String]) -> Result<Vec<String>, String> {
    let mut next = save.clone();
    let mut said = Vec::new();
    let mut memory = memory(&next);
    let mut memory_changed = false;
    for e in edits {
        let Some((k, v)) = e.split_once('=') else {
            return Err(format!(
                "«{e}»: нужно запись=значение, например item.mech=1"
            ));
        };
        let (k, v) = (k.trim(), v.trim());
        if k.is_empty() {
            return Err(format!("«{e}»: нет имени записи"));
        }
        let number = |what: &str| {
            v.parse::<u32>()
                .map_err(|_| format!("«{e}»: {what} — целое число от нуля"))
        };
        match k {
            "coins" | "монеты" => {
                next.coins = number("монеты")?;
                said.push(format!("монеты: {}", next.coins));
            }
            "hp" | "здоровье" | "keys" | "ключи" => {
                let n = number(k)?;
                let level = next
                    .levels
                    .get_mut(&next.level)
                    .ok_or("в сохранении нет нынешнего уровня")?;
                let hero = level
                    .hero
                    .iter_mut()
                    .chain(level.heroes.iter_mut())
                    .max_by_key(|h| h.controlled)
                    .ok_or("в сохранении нет героя")?;
                if matches!(k, "hp" | "здоровье") {
                    hero.hp = n;
                    said.push(format!("здоровье героя: {n}"));
                } else {
                    hero.keys = n;
                    said.push(format!("ключи героя: {n}"));
                }
            }
            _ if v.is_empty() => {
                memory.game.remove(k);
                memory_changed = true;
                said.push(format!("{k} убрано"));
            }
            _ => {
                let val = value(v);
                said.push(format!("{k} = {}", show(&val)));
                memory.set(Layer::Game, k, val);
                memory_changed = true;
            }
        }
    }
    if memory_changed {
        let level = next
            .levels
            .get_mut(&next.level)
            .ok_or("в сохранении нет нынешнего уровня")?;
        level.progress = Some(memory.save());
    }
    *save = next;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Настоящее сохранение витрины «Тренировка» с мечом и опытом в памяти.
    fn save() -> GameSave {
        let dir = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/scenes/vitrina"
        ));
        let text = std::fs::read_to_string(dir.join("trenirovka-1.rscene")).unwrap();
        let file = crate::SceneFile::parse_in(&text, Some(dir)).unwrap();
        let mut w = crate::SceneWorld::new(
            &file,
            &mut crate::ShapeLibrary::new(0.001),
            &mut crate::ShapeCache::new(),
        )
        .unwrap();
        w.update_at(1.0 / 60.0);
        {
            let p = w.progress();
            let mut m = reyvec_script::lock_progress(&p);
            m.set(Layer::Game, "item.mech", Value::Int(1));
            m.set(Layer::Game, "xp", Value::Float(15.0));
        }
        let mut levels = crate::Levels::default();
        levels.fresh("scenes/vitrina/trenirovka-1.rscene");
        levels.save(&mut w, 3).unwrap()
    }

    #[test]
    fn the_save_reads_as_a_table_and_takes_edits() {
        let mut s = save();
        let data = reyvec_data::Data::from_texts(&[(
            "predmety.rtable",
            include_str!("../../../games/demo/data/predmety.rtable"),
        )])
        .0;
        let text = describe(&s, Some(&data));
        assert!(text.contains("item.mech = 1  (Меч)"), "{text}");
        assert!(text.contains("здоровье (hp) 3"), "{text}");
        assert!(text.contains("xp = 15  (опыт героя)"), "{text}");
        let said = apply(
            &mut s,
            &[
                "hp=5".into(),
                "coins=40".into(),
                "item.luk=1".into(),
                "item.mech=".into(),
            ],
        )
        .unwrap();
        assert_eq!(said.len(), 4);
        let m = memory(&s);
        assert_eq!(m.number("item.luk"), 1.0);
        assert!(!m.game.contains_key("item.mech"));
        assert_eq!(s.coins, 40);
        let level = &s.levels["scenes/vitrina/trenirovka-1.rscene"];
        let hero = level.hero.iter().chain(&level.heroes).next().unwrap();
        assert_eq!(hero.hp, 5);
        // Неверная правка — ничего не меняется.
        let before = s.clone();
        assert!(apply(&mut s, &["hp=много".into()]).is_err());
        assert!(apply(&mut s, &["coins=1".into(), "ключ".into()]).is_err());
        assert_eq!(s, before);
        // Сохранение с правкой читается снова.
        let again = GameSave::parse(&s.to_text()).unwrap();
        assert_eq!(again, s);
    }
}
