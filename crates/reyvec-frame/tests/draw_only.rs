//! Договор кадра — только то, что нужно для рисования (Ар.3б, `ARCHITECTURE.md`).
//! Состояние игры для окна (плашки, подсказки, монеты, переходы, меню, свои
//! действия) живёт у игры, в `reyvec_scene::GameView`. Этот тест не даёт вернуть
//! такие типы в `reyvec-frame`.

use std::path::Path;

/// Типы, которым не место в договоре кадра: они уехали в `reyvec-scene`.
const GAME_ONLY: &[&str] = &[
    "GameView",
    "BossView",
    "TargetView",
    "TalkerView",
    "SpotView",
    "Travel",
    "GameActionDesc",
];

#[test]
fn frame_contract_has_no_game_state_types() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&src).expect("папка src") {
        let path = entry.expect("файл").path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("текст файла");
        for name in GAME_ONLY {
            for kind in ["struct", "enum", "type"] {
                if text.contains(&format!("pub {kind} {name} "))
                    || text.contains(&format!("pub {kind} {name}<"))
                    || text.contains(&format!("pub {kind} {name};"))
                {
                    found.push(format!("{}: {name}", path.display()));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "в договоре кадра появились типы состояния игры — им место в reyvec-scene \
         (GameView, Ар.3б): {found:?}"
    );
}
