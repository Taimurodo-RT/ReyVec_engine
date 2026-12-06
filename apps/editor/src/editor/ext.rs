//! Окончания файлов игры (решение Романа 2026-12-06: свои короткие вместо `.ron`).
//!
//! Имена берутся у движка (`reyvec_app::for_editor::ext`): внутри файлов по-прежнему RON.
//! Движок и редактор читают и новые окончания, и старое `.ron`; редактор создаёт файлы с
//! новыми, а старые переименовывает при открытии проекта (`versions.rs`).

use std::path::Path;

pub(crate) use reyvec_app::for_editor::ext::{
    ANIM, CHARACTER, DIALOG, LANG, LEVEL, OLD, OLD_ANIM, OLD_SHAPE, PART, PLACE, QUEST, SCENE,
    SHAPE, SPACE, TABLE, VARS,
};

/// Модель формы, с точкой: `.rshape`.
pub(crate) const MODEL: &str = SHAPE;
/// Прежнее окончание модели формы: `.shape.ron`.
pub(crate) const OLD_MODEL: &str = OLD_SHAPE;

/// Все окончания текстов игры без точки: новые и старое `ron`.
pub(crate) const GAME: [&str; 14] = [
    OLD, SCENE, LEVEL, SPACE, PART, ANIM, TABLE, VARS, CHARACTER, DIALOG, QUEST, PLACE, LANG,
    "rshape",
];

/// Окончание без точки — текст игры (RON с любым из окончаний).
pub(crate) fn is_game_ext(ext: &str) -> bool {
    GAME.iter().any(|e| ext.eq_ignore_ascii_case(e))
}

/// Файл — текст игры: `.ron` или одно из новых окончаний.
pub(crate) fn is_game_text(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| is_game_ext(&e.to_string_lossy()))
}

/// Файл — модель формы: `.rshape` или прежнее `.shape.ron`.
pub(crate) fn is_model(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(MODEL) || lower.ends_with(OLD_MODEL)
}

/// Новое окончание (без точки) для `format` из начала файла; `None` — формат не из этих.
pub(crate) fn of_format(format: &str) -> Option<&'static str> {
    Some(match format {
        "reyvec-scene" => SCENE,
        "reyvec-world" => LEVEL,
        "reyvec-space" => SPACE,
        "reyvec-shape" => "rshape",
        "reyvec-table" => TABLE,
        "reyvec-story-vars" => VARS,
        "reyvec-character" => CHARACTER,
        "reyvec-dialog" => DIALOG,
        "reyvec-quest" => QUEST,
        "reyvec-place" => PLACE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_are_known() {
        assert!(is_game_text(Path::new("a/b.rscene")));
        assert!(is_game_text(Path::new("a/b.RON")));
        assert!(is_game_text(Path::new("m.rshape")));
        assert!(!is_game_text(Path::new("a.luau")));
        assert!(is_model("Стеллаж.shape.ron") && is_model("стеллаж.rshape"));
        assert_eq!(MODEL, ".rshape");
        assert_eq!(of_format("reyvec-dialog"), Some("rdlg"));
    }
}
