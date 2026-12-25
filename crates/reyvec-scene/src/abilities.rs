//! Умения героя по ходу игры (Жн.3, `docs/roadmap/zhanry.md`).
//!
//! Герой в файле сцены описан со всеми умениями, а `locked: ["dash", "double_jump"]`
//! говорит, какие из них закрыты, пока игрок их не найдёт. Открытое умение — запись
//! `ability.<имя> = true` в памяти игры (`progress`, Жн.1): её ставит скрипт
//! (`hero:give("dash")` или `progress.set("ability.dash", true)`) или подобранный предмет с
//! `remember: "ability.dash"`. Память идёт по уровням и в сохранении, поэтому найденное
//! умение остаётся и на других уровнях.
//!
//! Уровни (Жн.3): запись бывает числом — уровнем умения. Вторая такая же находка или
//! `hero:upgrade("dash")` поднимают уровень. Каждый уровень выше первого: рывок длиннее
//! на [`DASH_PER_LEVEL`], ещё один прыжок в воздухе, прыжок от стены сильнее на
//! [`WALL_PER_LEVEL`]. У края уровней нет.

use reyvec_game::Tuning;
use reyvec_script::{Layer, Progress, Value};

pub use reyvec_script::progress::{ABILITIES, ability_key as memory_key};

/// Насколько длиннее рывок на каждом уровне выше первого (доля).
pub const DASH_PER_LEVEL: f64 = 0.35;
/// Насколько сильнее прыжок от стены на каждом уровне выше первого (доля).
pub const WALL_PER_LEVEL: f64 = 0.2;

/// Уровень умения: 0 — не открыто.
pub fn level(progress: &Progress, name: &str) -> u32 {
    progress
        .get(Layer::Game, &memory_key(name))
        .map_or(0, Value::level)
}

/// Открыто ли умение: в памяти игры `ability.<имя>` — да (или уровень).
pub fn unlocked(progress: &Progress, name: &str) -> bool {
    level(progress, name) > 0
}

/// Уровни умений выше первого (Жн.3): рывок длиннее, прыжков в воздухе больше, прыжок от
/// стены сильнее. Умение, выключенное в герое, уровни не включают.
pub fn upgrade(tuning: &mut Tuning, progress: &Progress) {
    let up = |name: &str| f64::from(level(progress, name).saturating_sub(1));
    if tuning.dash_time > 0.0 {
        tuning.dash_time *= 1.0 + DASH_PER_LEVEL * up("dash");
    }
    if tuning.air_jumps > 0 {
        tuning.air_jumps += level(progress, "double_jump").saturating_sub(1);
    }
    if tuning.wall_jump > 0.0 {
        tuning.wall_jump *= 1.0 + WALL_PER_LEVEL * up("wall_jump");
    }
}

/// Проверка списка `locked` из файла: только известные имена.
pub fn check(locked: &[String]) -> Result<(), String> {
    for name in locked {
        if !ABILITIES.iter().any(|(n, _)| n == name) {
            let known: Vec<&str> = ABILITIES.iter().map(|(n, _)| *n).collect();
            return Err(format!(
                "locked: нет умения «{name}», есть {}",
                known.join(", ")
            ));
        }
    }
    Ok(())
}

/// Настройки героя без закрытых умений: что не открыто, выключается.
pub fn restrict(tuning: &mut Tuning, locked: &[String], progress: &Progress) {
    for name in locked {
        if unlocked(progress, name) {
            continue;
        }
        match name.as_str() {
            "dash" => tuning.dash_time = 0.0,
            "double_jump" => tuning.air_jumps = 0,
            "wall_jump" => tuning.wall_jump = 0.0,
            "ledge" => tuning.ledge = false,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_abilities_open_from_memory() {
        let full = Tuning {
            dash_time: 0.2,
            air_jumps: 1,
            wall_jump: 1.2,
            ledge: true,
            ..Tuning::default()
        };
        let locked: Vec<String> = ABILITIES.iter().map(|(n, _)| (*n).to_owned()).collect();
        let mut p = Progress::default();
        let mut t = full;
        restrict(&mut t, &locked, &p);
        assert_eq!(
            (t.dash_time, t.air_jumps, t.wall_jump, t.ledge),
            (0.0, 0, 0.0, false)
        );
        p.set(Layer::Game, "ability.dash", Value::Bool(true));
        p.set(Layer::Game, "ability.ledge", Value::Bool(true));
        let mut t = full;
        restrict(&mut t, &locked, &p);
        assert_eq!(
            (t.dash_time, t.air_jumps, t.wall_jump, t.ledge),
            (0.2, 0, 0.0, true)
        );
        // Не закрытое в файле не трогается.
        let mut t = full;
        restrict(&mut t, &[], &Progress::default());
        assert_eq!(t.air_jumps, 1);
    }

    #[test]
    fn ability_levels_make_moves_stronger() {
        let full = Tuning {
            dash_time: 0.2,
            air_jumps: 1,
            wall_jump: 1.0,
            ..Tuning::default()
        };
        let mut p = Progress::default();
        p.upgrade_ability("dash");
        p.upgrade_ability("dash");
        p.upgrade_ability("double_jump");
        p.upgrade_ability("double_jump");
        p.upgrade_ability("double_jump");
        assert_eq!((level(&p, "dash"), level(&p, "double_jump")), (2, 3));
        let mut t = full;
        upgrade(&mut t, &p);
        assert!((t.dash_time - 0.2 * 1.35).abs() < 1e-9);
        assert_eq!(t.air_jumps, 3);
        assert_eq!(t.wall_jump, 1.0, "не открыто — как было");
        // Выключенное в герое уровни не включают.
        let mut t = Tuning {
            air_jumps: 0,
            ..full
        };
        upgrade(&mut t, &p);
        assert_eq!(t.air_jumps, 0);
    }

    #[test]
    fn unknown_ability_is_named_in_the_error() {
        let e = check(&["fly".into()]).unwrap_err();
        assert!(e.contains("fly") && e.contains("dash"), "{e}");
        assert!(check(&["dash".into(), "ledge".into()]).is_ok());
    }
}
