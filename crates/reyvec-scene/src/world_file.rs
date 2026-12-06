//! Файл уровня (шаг С.1, `docs/world-merge.md`): маленький файл, который собирает один
//! мир из готовых частей — объёма (файл сцены «3D») и листов (файлы плоских сцен,
//! поставленные в объём).
//!
//! ```ron
//! (format: "reyvec-world", version: 1,
//!     space: "3d/factory.rspace",
//!     sheets: [
//!         (name: "цех", file: "first-room.rscene", at: (0.0, 0.0, 2.0), scale: 4.0),
//!     ])
//! ```
//!
//! Сами части остаются обычными файлами: их открывают и правят по отдельности, как
//! раньше. Пути считаются от папки файла уровня.

use std::path::{Path, PathBuf};

use reyvec_frame::{SHEET_SCALE, Sheet};
use serde::Deserialize;

use crate::{SceneError, russian};

/// Значение поля `format` у файла уровня.
pub const WORLD_FORMAT: &str = "reyvec-world";
/// Версия формата файла уровня.
pub const WORLD_VERSION: u32 = 1;
/// Больше листов в одном мире почти наверняка опечатка.
pub const MAX_SHEETS: usize = 64;

/// Сколько сгибов бывает у листа (С.7) и на сколько градусов лист поворачивает на одном.
pub const MAX_BENDS: usize = 32;
pub const MAX_BEND_TURN: f32 = 150.0;

/// Файл уровня как он записан.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldFile {
    pub format: String,
    pub version: u32,
    /// Объём: путь к файлу сцены «3D». Без него мир только из листов.
    #[serde(default)]
    pub space: Option<String>,
    /// Листы: плоские уровни в объёме.
    #[serde(default)]
    pub sheets: Vec<SheetEntry>,
    /// Папка файла уровня: от неё пути частей. В файле не пишется.
    #[serde(skip)]
    pub dir: Option<PathBuf>,
}

/// Лист в файле уровня: какой файл плоской сцены и где он стоит в объёме.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetEntry {
    /// Имя листа: по нему зовут его предметы из других частей (`лист/предмет`).
    pub name: String,
    /// Путь к файлу плоской сцены.
    pub file: String,
    /// Где в объёме начало координат листа, м.
    #[serde(default)]
    pub at: [f32; 3],
    /// Поворот листа, градусы вокруг X, Y, Z.
    #[serde(default)]
    pub turn: [f32; 3],
    /// Сколько метров объёма в единице листа.
    #[serde(default = "sheet_scale")]
    pub scale: f32,
    /// Сгибы (С.7): `bends: [(at: 3.0, turn: 45.0)]` — на отметке 3.0 по X листа лист
    /// поворачивает на 45° вокруг своей вертикали (плюс — дальше лист уходит от зрителя).
    /// По возрастанию `at`. Без сгибов лист плоский.
    #[serde(default)]
    pub bends: Vec<reyvec_frame::Bend>,
}

fn sheet_scale() -> f32 {
    SHEET_SCALE
}

impl SheetEntry {
    /// Лист по договору `reyvec-frame`: его место и пересчёт точек.
    pub fn sheet(&self) -> Sheet {
        Sheet {
            name: self.name.clone(),
            at: self.at,
            turn: self.turn,
            scale: self.scale,
            bends: self.bends.clone(),
        }
    }
}

impl WorldFile {
    /// Читает и проверяет текст файла уровня.
    pub fn parse(text: &str) -> Result<Self, SceneError> {
        Self::parse_in(text, None)
    }

    /// Как [`Self::parse`], но для файла из папки `dir`: от неё пути частей.
    pub fn parse_in(text: &str, dir: Option<&Path>) -> Result<Self, SceneError> {
        // Блокнот Windows может записать в начало файла отметку UTF-8 (BOM).
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let options = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
        let mut file: WorldFile = options.from_str(text).map_err(|e| SceneError {
            line: Some(e.span.start.line),
            col: Some(e.span.start.col),
            message: russian(&e.code),
        })?;
        file.dir = dir.map(Path::to_path_buf);
        file.check().map_err(SceneError::new)?;
        Ok(file)
    }

    /// Это текст файла уровня, а не одной сцены? Смотрит только на поле `format`, чтобы
    /// программа знала, чем читать файл, который ей дали.
    pub fn looks_like(text: &str) -> bool {
        let Some(rest) = text.split_once("format").map(|(_, rest)| rest) else {
            return false;
        };
        let rest = rest.trim_start().strip_prefix(':').unwrap_or(rest);
        rest.trim_start().strip_prefix('"').is_some_and(|r| {
            r.starts_with(WORLD_FORMAT) && r[WORLD_FORMAT.len()..].starts_with('"')
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.format != WORLD_FORMAT {
            return Err(format!(
                "format: «{}», а нужно \"{WORLD_FORMAT}\"",
                self.format
            ));
        }
        if self.version != WORLD_VERSION {
            return Err(format!(
                "version: {} — эта версия движка понимает только версию {WORLD_VERSION}",
                self.version
            ));
        }
        if self.space.is_none() && self.sheets.is_empty() {
            return Err("в уровне нет ни объёма (space), ни листов (sheets)".into());
        }
        if self.space.as_deref().is_some_and(|s| s.trim().is_empty()) {
            return Err("space: пустой путь к файлу сцены 3D".into());
        }
        if self.sheets.len() > MAX_SHEETS {
            return Err(format!(
                "листов {}, а можно не больше {MAX_SHEETS}",
                self.sheets.len()
            ));
        }
        for (i, s) in self.sheets.iter().enumerate() {
            let label = format!("лист «{}»", s.name);
            if s.name.trim().is_empty() {
                return Err(format!("лист {}: нужно имя (name)", i + 1));
            }
            if s.name.contains('/') {
                return Err(format!(
                    "{label}: в имени нельзя «/» — так зовут предметы листа (лист/предмет)"
                ));
            }
            if s.name == reyvec_frame::SPACE_NAME {
                return Err(format!(
                    "{label}: так зовут объём в проводах (объём/предмет), дайте листу другое имя"
                ));
            }
            if self.sheets[..i].iter().any(|o| o.name == s.name) {
                return Err(format!("{label}: листов с таким именем несколько"));
            }
            if s.file.trim().is_empty() {
                return Err(format!("{label}: пустой путь к файлу сцены (file)"));
            }
            if !(s.scale.is_finite() && s.scale > 0.0) {
                return Err(format!("{label}: scale больше нуля"));
            }
            if !s.at.iter().chain(&s.turn).all(|v| v.is_finite()) {
                return Err(format!("{label}: at и turn — числа"));
            }
            if s.bends.len() > MAX_BENDS {
                return Err(format!(
                    "{label}: сгибов {}, а можно не больше {MAX_BENDS}",
                    s.bends.len()
                ));
            }
            for (k, b) in s.bends.iter().enumerate() {
                if !(b.at.is_finite() && b.turn.is_finite() && b.turn.abs() <= MAX_BEND_TURN) {
                    return Err(format!(
                        "{label}: сгиб {}: at — число, turn от −{MAX_BEND_TURN} до {MAX_BEND_TURN} градусов",
                        k + 1
                    ));
                }
                if k > 0 && b.at <= s.bends[k - 1].at {
                    return Err(format!(
                        "{label}: сгибы идут по возрастанию at (сгиб {} не правее сгиба {k})",
                        k + 1
                    ));
                }
            }
        }
        Ok(())
    }

    /// Путь части от папки файла уровня.
    pub fn path_of(&self, file: &str) -> PathBuf {
        match &self.dir {
            Some(dir) => dir.join(file),
            None => PathBuf::from(file),
        }
    }

    /// Путь файла объёма, если он есть.
    pub fn space_path(&self) -> Option<PathBuf> {
        self.space.as_deref().map(|s| self.path_of(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = r#"(format: "reyvec-world", version: 1, "#;

    #[test]
    fn a_world_of_a_volume_and_a_sheet_reads() {
        let text = format!(
            r#"{HEAD}space: "3d/factory.rspace",
                sheets: [(name: "цех", file: "first-room.rscene", at: (0.0, 0.0, 2.0))])"#
        );
        let file = WorldFile::parse_in(&text, Some(Path::new("scenes"))).expect("уровень");
        assert_eq!(
            file.space_path(),
            Some(PathBuf::from("scenes/3d/factory.rspace"))
        );
        let sheet = file.sheets[0].sheet();
        assert_eq!(sheet.name, "цех");
        assert_eq!(sheet.at, [0.0, 0.0, 2.0]);
        assert_eq!(sheet.scale, SHEET_SCALE);
        assert_eq!(
            file.path_of(&file.sheets[0].file),
            PathBuf::from("scenes/first-room.rscene")
        );
    }

    #[test]
    fn mistakes_are_named() {
        let bad = |body: &str| {
            WorldFile::parse(&format!("{HEAD}{body})"))
                .unwrap_err()
                .to_string()
        };
        assert!(bad("").contains("нет ни объёма"));
        assert!(bad(r#"sheets: [(name: "", file: "a.ron")]"#).contains("нужно имя"));
        assert!(bad(r#"sheets: [(name: "а/б", file: "a.ron")]"#).contains("нельзя «/»"));
        assert!(bad(r#"sheets: [(name: "объём", file: "a.ron")]"#).contains("так зовут объём"));
        assert!(
            bad(r#"sheets: [(name: "а", file: "a.ron"), (name: "а", file: "b.ron")]"#)
                .contains("несколько")
        );
        assert!(bad(r#"sheets: [(name: "а", file: "a.ron", scale: 0.0)]"#).contains("scale"));
        assert!(bad(r#"sheets: [(name: "а", file: " ")]"#).contains("пустой путь"));
        // Сгибы листа (С.7).
        assert!(
            bad(r#"sheets: [(name: "а", file: "a.ron", bends: [(at: 2.0, turn: 30.0), (at: 1.0, turn: 30.0)])]"#)
                .contains("по возрастанию")
        );
        assert!(
            bad(r#"sheets: [(name: "а", file: "a.ron", bends: [(at: 2.0, turn: 170.0)])]"#)
                .contains("turn")
        );
        let bent = WorldFile::parse(&format!(
            r#"{HEAD}sheets: [(name: "а", file: "a.ron", bends: [(at: 2.0, turn: 45.0), (at: 4.0, turn: -45.0)])])"#
        ))
        .expect("лист со сгибами");
        assert_eq!(bent.sheets[0].sheet().parts().len(), 3);
        let e = WorldFile::parse(r#"(format: "reyvec-scene", version: 1, space: "a.ron")"#)
            .unwrap_err()
            .to_string();
        assert!(e.contains("reyvec-world"), "{e}");
    }

    #[test]
    fn a_world_file_is_told_from_a_scene_file() {
        assert!(WorldFile::looks_like(
            r#"(format: "reyvec-world", version: 1)"#
        ));
        assert!(WorldFile::looks_like("(\n  format:\"reyvec-world\",\n)"));
        assert!(!WorldFile::looks_like(
            r#"(format: "reyvec-scene", version: 1)"#
        ));
        assert!(!WorldFile::looks_like(r#"(format: "reyvec-worlds")"#));
        assert!(!WorldFile::looks_like("пусто"));
    }
}
