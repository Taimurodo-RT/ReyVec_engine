//! Настройки импорта файла: записка `<имя>.<расш>.rset` рядом с ним.
//!
//! У картинки, 3D-сетки или звука бывают настройки, которые в самом файле не записать:
//! рисовать картинку без сглаживания, во сколько раз увеличить модель. Они лежат в
//! маленькой записке рядом с файлом: `box.png` → `box.png.rset`. Записки нет — значит,
//! настройки по умолчанию. Редактор пишет записку через [`write_settings`], читатели
//! файла берут её через [`settings_of`]: у обоих один и тот же вид записки.
//!
//! ```text
//! (
//!     format: "reyvec-import",
//!     version: 1,
//!     filter: pixel,
//!     max_side: 512,
//! )
//! ```
//!
//! Какие поля у записки, решает расширение файла ([`kind_of`]): у картинки свои, у сетки
//! свои. Все поля необязательные; лишнее или незнакомое поле не ошибка — его пропускают
//! (записку мог написать более новый редактор).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Расширение записки (без точки).
pub const EXT: &str = "rset";
/// Что написано в шапке записки.
pub const FORMAT: &str = "reyvec-import";
pub const VERSION: u32 = 1;

/// Расширения файлов по видам (маленькими буквами).
pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tga"];
pub const MESH_EXTS: &[&str] = &["glb", "gltf"];
pub const SOUND_EXTS: &[&str] = &["wav", "ogg", "flac", "mp3"];

/// Как рисовать картинку крупнее её размера.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    /// Со сглаживанием.
    #[default]
    Smooth,
    /// Без него: пиксельная графика остаётся чёткой.
    Pixel,
}

/// Какая ось сетки смотрит вверх.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Up {
    #[default]
    Y,
    Z,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageSettings {
    pub filter: Filter,
    /// Уменьшить при загрузке, чтобы большая сторона была не длиннее.
    pub max_side: Option<u32>,
    /// Строить уменьшенные копии для показа издалека.
    pub mipmaps: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshSettings {
    pub scale: f32,
    pub up: Up,
}

impl Default for MeshSettings {
    fn default() -> Self {
        Self {
            scale: 1.0,
            up: Up::Y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundSettings {
    /// Играть по кругу. `None` — как принято там, где звук играет: музыка сцены идёт
    /// по кругу, остальное звучит один раз.
    pub looped: Option<bool>,
    pub volume: f32,
    /// Читать с диска по мере игры, а не целиком в память (музыка).
    pub stream: bool,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            looped: None,
            volume: 1.0,
            stream: false,
        }
    }
}

/// Настройки импорта файла — по его виду.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImportSettings {
    Image(ImageSettings),
    Mesh(MeshSettings),
    Sound(SoundSettings),
}

impl ImportSettings {
    /// Настройки не отличаются от умолчаний: записка не нужна.
    pub fn is_default(&self) -> bool {
        match self {
            Self::Image(s) => *s == ImageSettings::default(),
            Self::Mesh(s) => *s == MeshSettings::default(),
            Self::Sound(s) => *s == SoundSettings::default(),
        }
    }
}

/// Записка на диске: поля всех видов, пустые не пишутся.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    format: String,
    version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    filter: Option<Filter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_side: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mipmaps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    up: Option<Up>,
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    looped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

/// Настройки по умолчанию для файла с таким именем; `None` — у этого вида файлов
/// настроек импорта нет.
pub fn kind_of(file: &Path) -> Option<ImportSettings> {
    let ext = file.extension()?.to_str()?.to_ascii_lowercase();
    let ext = ext.as_str();
    if IMAGE_EXTS.contains(&ext) {
        Some(ImportSettings::Image(ImageSettings::default()))
    } else if MESH_EXTS.contains(&ext) {
        Some(ImportSettings::Mesh(MeshSettings::default()))
    } else if SOUND_EXTS.contains(&ext) {
        Some(ImportSettings::Sound(SoundSettings::default()))
    } else {
        None
    }
}

/// Где лежит записка файла: `box.png` → `box.png.rset`.
pub fn note_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".");
    name.push(EXT);
    PathBuf::from(name)
}

/// Это записка с настройками, а не файл игры (проводнику — не показывать).
pub fn is_note(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Настройки импорта файла. `Ok(None)` — у этого вида файлов их нет; записки нет —
/// умолчания. Ошибка — записка есть, но не читается (с её путём и местом в ней).
pub fn settings_of(file: &Path) -> Result<Option<ImportSettings>, String> {
    let Some(kind) = kind_of(file) else {
        return Ok(None);
    };
    let path = note_path(file);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some(kind)),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    parse(&text, kind)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Разбор текста записки для файла этого вида (`kind` — его умолчания).
pub fn parse(text: &str, kind: ImportSettings) -> Result<ImportSettings, String> {
    let note: Note = options().from_str(text).map_err(|e| e.to_string())?;
    if !note.format.is_empty() && note.format != FORMAT {
        return Err(format!(
            "это не настройки импорта: format «{}», а нужен «{FORMAT}»",
            note.format
        ));
    }
    if note.version > VERSION {
        return Err(format!(
            "записка версии {} — новее, чем понимает эта программа ({VERSION})",
            note.version
        ));
    }
    Ok(match kind {
        ImportSettings::Image(d) => ImportSettings::Image(ImageSettings {
            filter: note.filter.unwrap_or(d.filter),
            max_side: note.max_side.filter(|s| *s > 0),
            mipmaps: note.mipmaps.unwrap_or(d.mipmaps),
        }),
        ImportSettings::Mesh(d) => {
            let scale = note.scale.unwrap_or(d.scale);
            if !(scale.is_finite() && scale > 0.0) {
                return Err(format!("scale: {scale} — нужен размер больше нуля"));
            }
            ImportSettings::Mesh(MeshSettings {
                scale,
                up: note.up.unwrap_or(d.up),
            })
        }
        ImportSettings::Sound(d) => {
            let volume = note.volume.unwrap_or(d.volume);
            if !(volume.is_finite() && volume >= 0.0) {
                return Err(format!("volume: {volume} — нужна громкость от нуля"));
            }
            ImportSettings::Sound(SoundSettings {
                looped: note.looped.or(d.looped),
                volume,
                stream: note.stream.unwrap_or(d.stream),
            })
        }
    })
}

/// Значение пишется без `Some(…)`: `max_side: 512`, `filter: pixel` (с `Some` тоже читается).
fn options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// Текст записки с этими настройками.
pub fn to_text(settings: &ImportSettings) -> String {
    let mut note = Note {
        format: FORMAT.to_owned(),
        version: VERSION,
        ..Note::default()
    };
    match *settings {
        ImportSettings::Image(s) => {
            note.filter = Some(s.filter);
            note.max_side = s.max_side;
            note.mipmaps = Some(s.mipmaps);
        }
        ImportSettings::Mesh(s) => {
            note.scale = Some(s.scale);
            note.up = Some(s.up);
        }
        ImportSettings::Sound(s) => {
            note.looped = s.looped;
            note.volume = Some(s.volume);
            note.stream = Some(s.stream);
        }
    }
    let pretty = ron::ser::PrettyConfig::default();
    let mut text = options()
        .to_string_pretty(&note, pretty)
        .expect("записка пишется");
    text.push('\n');
    text
}

/// Записать настройки импорта файла. Настройки по умолчанию записку убирают: нет
/// записки — значит, умолчания.
pub fn write_settings(file: &Path, settings: &ImportSettings) -> Result<(), String> {
    let path = note_path(file);
    let done = if settings.is_default() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::write(&path, to_text(settings))
    };
    done.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("reyvec-rset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn no_note_means_defaults_by_kind() {
        let d = dir("defaults");
        assert_eq!(
            settings_of(&d.join("box.PNG")),
            Ok(Some(ImportSettings::Image(ImageSettings::default())))
        );
        assert_eq!(
            settings_of(&d.join("chair.glb")),
            Ok(Some(ImportSettings::Mesh(MeshSettings {
                scale: 1.0,
                up: Up::Y
            })))
        );
        assert_eq!(
            settings_of(&d.join("step.ogg")),
            Ok(Some(ImportSettings::Sound(SoundSettings {
                looped: None,
                volume: 1.0,
                stream: false
            })))
        );
        assert_eq!(settings_of(&d.join("level.rlevel")), Ok(None));
        assert_eq!(
            note_path(Path::new("a/box.png")),
            Path::new("a/box.png.rset")
        );
        assert!(is_note(Path::new("a/box.png.rset")) && !is_note(Path::new("a/box.png")));
    }

    #[test]
    fn written_note_reads_back_and_defaults_remove_it() {
        let d = dir("write");
        let cases = [
            (
                "box.png",
                ImportSettings::Image(ImageSettings {
                    filter: Filter::Pixel,
                    max_side: Some(512),
                    mipmaps: true,
                }),
            ),
            (
                "chair.gltf",
                ImportSettings::Mesh(MeshSettings {
                    scale: 0.01,
                    up: Up::Z,
                }),
            ),
            (
                "music.flac",
                ImportSettings::Sound(SoundSettings {
                    looped: Some(true),
                    volume: 0.5,
                    stream: true,
                }),
            ),
        ];
        for (name, settings) in cases {
            let file = d.join(name);
            write_settings(&file, &settings).unwrap();
            assert_eq!(settings_of(&file), Ok(Some(settings)), "{name}");
            let default = kind_of(&file).unwrap();
            write_settings(&file, &default).unwrap();
            assert!(
                !note_path(&file).exists(),
                "{name}: умолчания — без записки"
            );
            write_settings(&file, &default).unwrap();
        }
    }

    #[test]
    fn hand_written_note_may_skip_fields_and_have_extra_ones() {
        let image = ImportSettings::Image(ImageSettings::default());
        assert_eq!(
            parse("(filter: pixel)", image),
            Ok(ImportSettings::Image(ImageSettings {
                filter: Filter::Pixel,
                ..ImageSettings::default()
            }))
        );
        // Поля другого вида и незнакомые — не ошибка.
        assert_eq!(
            parse(
                r#"(format: "reyvec-import", version: 1, scale: 3.0, future: true)"#,
                image
            ),
            Ok(image)
        );
        let text = to_text(&ImportSettings::Sound(SoundSettings {
            looped: Some(true),
            ..SoundSettings::default()
        }));
        assert!(
            text.contains("loop: true") && !text.contains("filter"),
            "{text}"
        );
    }

    #[test]
    fn broken_note_is_an_error_with_its_path() {
        let d = dir("broken");
        let file = d.join("box.png");
        std::fs::write(note_path(&file), "(filter: sharp)").unwrap();
        let e = settings_of(&file).unwrap_err();
        assert!(e.contains("box.png.rset"), "{e}");
        let mesh = ImportSettings::Mesh(MeshSettings::default());
        assert!(parse("(scale: 0.0)", mesh).is_err());
        assert!(parse(r#"(format: "reyvec-scene")"#, mesh).is_err());
        assert!(parse("(version: 99)", mesh).is_err());
    }
}
