//! Переходы файлов уровня со старых версий формата (Сб.2).
//!
//! Файл уровня читается в [`SceneFile`] как есть, потом шаги цепочки по одному
//! поднимают его версию до [`VERSION`]: шаг `N → N+1` правит уже прочитанные поля.
//! Новое поле с `#[serde(default)]` шага не требует; шаг нужен, когда старое поле
//! меняет смысл, единицы или место. Переименование — `#[serde(alias = "старое")]`
//! на поле плюс шаг, если смысл тоже поменялся.
//!
//! Как поднять версию: `VERSION += 1`, шаг в конец [`STEPS`], образец уровня прошлой
//! версии — в `crates/reyvec-scene/tests/levels/` (тест читает каждый).

use crate::{SceneError, SceneFile, VERSION};

/// Самая старая версия файла уровня, которую движок ещё читает.
pub const OLDEST: u32 = 1;

/// Шаг цепочки: файл версии `OLDEST + i` → `OLDEST + i + 1`.
type Step = fn(&mut SceneFile) -> Result<(), String>;

/// Шаги по порядку версий. Сейчас версия одна, шагов нет.
const STEPS: &[Step] = &[];

const _: () = assert!(
    STEPS.len() as u32 == VERSION - OLDEST,
    "шаг на каждую версию"
);

/// Поднимает файл до [`VERSION`]. Файл новее движка или старше [`OLDEST`] — ошибка.
pub(crate) fn level(file: &mut SceneFile) -> Result<(), SceneError> {
    if file.version > VERSION {
        return Err(SceneError::new(format!(
            "version: {} — файл из более новой версии движка, эта понимает {OLDEST}–{VERSION}",
            file.version
        )));
    }
    if file.version < OLDEST {
        return Err(SceneError::new(format!(
            "version: {} — такие старые файлы уровня уже не читаются (самая старая версия — {OLDEST})",
            file.version
        )));
    }
    while file.version < VERSION {
        let step = STEPS[(file.version - OLDEST) as usize];
        step(file).map_err(|e| {
            SceneError::new(format!(
                "переход с версии {} на {}: {e}",
                file.version,
                file.version + 1
            ))
        })?;
        file.version += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::SceneFile;
    use std::path::Path;

    #[test]
    fn newer_file_is_refused_with_a_clear_word() {
        let e = SceneFile::parse(r#"(format: "reyvec-scene", version: 99)"#).unwrap_err();
        assert!(e.to_string().contains("более новой версии"), "{e}");
    }

    /// Образцы уровней прошлых версий читаются и поднимаются до нынешней.
    #[test]
    fn old_levels_still_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/levels");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            let file = SceneFile::parse_in(&text, Some(Path::new(crate::EXAMPLE_DIR)))
                .unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert_eq!(file.version, crate::VERSION, "{path:?}");
        }
    }
}
