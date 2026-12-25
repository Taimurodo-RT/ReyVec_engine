//! Экран выбора (Жн.11): список задачек, глав или этажей проекта, замки и звёзды.
//!
//! Список — файл проекта `zadachki.rpuzzles`: `[(name, scene, puzzle)]`, по порядку.
//! Строка открыта, если пройдена прошлая (первая — всегда). У задачки (`puzzle`) «пройдена»
//! — есть звёзды, лучший результат из профиля игрока (`puzzle.<имя>.stars`); у строки без
//! `puzzle` — глава, этаж (`floors/x.rfloor`) или обычный уровень — отметка профиля
//! `level.<путь>.done`. Обе пишет программа на «Уровень пройден».

use serde::Deserialize;

/// Строка списка.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PuzzleEntry {
    pub name: String,
    /// Уровень, путь от папки проекта.
    pub scene: String,
    /// Имя задачки (`puzzle: (id: …)` в уровне); пусто — глава или этаж без звёзд.
    #[serde(default)]
    pub puzzle: String,
}

/// Задачка на экране выбора (`game.puzzles.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PuzzleCard {
    pub name: String,
    pub scene: String,
    pub stars: u32,
    pub open: bool,
    /// Задачка со звёздами (иначе глава или этаж).
    pub puzzle: bool,
    /// Пройдена.
    pub done: bool,
}

/// Прочитать список задачек проекта (`zadachki.rpuzzles`); нет файла — пусто.
pub(crate) fn read(project: &std::path::Path) -> Vec<PuzzleEntry> {
    let path = project.join("zadachki.rpuzzles");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    ron::from_str(&text).unwrap_or_else(|e| {
        tracing::warn!("{}: {e}", path.display());
        Vec::new()
    })
}

/// Карточки: звёзды из профиля, замок — пока прошлая не решена.
pub(crate) fn cards(
    list: &[PuzzleEntry],
    profile: &reyvec_script::progress::Values,
) -> Vec<PuzzleCard> {
    let stars = |id: &str| match profile.get(&reyvec_scene::puzzle_stars_key(id)) {
        Some(reyvec_script::Value::Int(n)) => (*n).clamp(0, 3) as u32,
        Some(reyvec_script::Value::Float(n)) => n.clamp(0.0, 3.0) as u32,
        _ => 0,
    };
    let passed = |scene: &str| {
        matches!(
            profile.get(&reyvec_scene::level_done_key(scene)),
            Some(reyvec_script::Value::Bool(true))
        )
    };
    let mut open = true;
    list.iter()
        .map(|e| {
            let puzzle = !e.puzzle.trim().is_empty();
            let s = if puzzle { stars(&e.puzzle) } else { 0 };
            let done = if puzzle { s > 0 } else { passed(&e.scene) };
            let card = PuzzleCard {
                name: e.name.clone(),
                scene: e.scene.clone(),
                stars: s,
                open,
                puzzle,
                done,
            };
            open = done;
            card
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Строка без `puzzle` (этаж, глава) открывает следующую, когда уровень пройден —
    /// комната этажа считается этажом.
    #[test]
    fn floor_and_chapter_open_the_next_when_passed() {
        let list: Vec<PuzzleEntry> = ron::from_str(
            r#"[
                (name: "Глава 1", scene: "scenes/glava-1.rscene"),
                (name: "Этаж", scene: "floors/etazh.rfloor"),
                (name: "Глава 2", scene: "scenes/glava-2.rscene"),
            ]"#,
        )
        .unwrap();
        let mut profile = reyvec_script::progress::Values::new();
        let open = |p: &reyvec_script::progress::Values| -> Vec<bool> {
            cards(&list, p).iter().map(|c| c.open).collect()
        };
        assert_eq!(open(&profile), [true, false, false]);
        profile.insert(
            reyvec_scene::level_done_key("scenes/glava-1.rscene"),
            reyvec_script::Value::Bool(true),
        );
        assert_eq!(open(&profile), [true, true, false]);
        // Финиш — в последней комнате этажа: её имя уровня с зерном и номером.
        profile.insert(
            reyvec_scene::level_done_key("floors/etazh.rfloor@42#7"),
            reyvec_script::Value::Bool(true),
        );
        assert_eq!(open(&profile), [true, true, true]);
        assert!(
            cards(&list, &profile)
                .iter()
                .all(|c| !c.puzzle && c.stars == 0)
        );
    }

    #[test]
    fn next_puzzle_opens_when_the_last_is_solved() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo");
        let list = read(&dir);
        assert!(list.len() >= 2, "{list:?}");
        let mut profile = reyvec_script::progress::Values::new();
        let c = cards(&list, &profile);
        assert!(c[0].open && !c[1].open);
        profile.insert(
            reyvec_scene::puzzle_stars_key(&list[0].puzzle),
            reyvec_script::Value::Int(2),
        );
        let c = cards(&list, &profile);
        assert_eq!((c[0].stars, c[1].open), (2, true));
        assert!(c[0].puzzle && c[0].done);
        for e in list.iter().filter(|e| !e.puzzle.is_empty()) {
            let text = std::fs::read_to_string(dir.join(&e.scene)).unwrap();
            let f = reyvec_scene::SceneFile::parse(&text).unwrap();
            assert_eq!(f.puzzle.unwrap().id, e.puzzle, "{}", e.scene);
        }
    }
}
