//! Акустика места (Зф.1): где звучат звуки игры — эхо и глухота. Мир знает, какая
//! акустика сейчас (файл сцены, скрипт, позже зоны уровня), хозяин передаёт её звуку
//! (`reyvec_audio::Audio::set_acoustics`), а эффекты собирает служба звука.

use serde::Deserialize;

/// Где звучат звуки игры.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Acoustics {
    /// Сколько эха подмешано к звуку: 0 — нет, 1 — эхо громкое, как сам звук.
    pub echo: f32,
    /// Размер помещения, м (10–30): чем больше, тем реже и дальше отражения.
    pub room: f32,
    /// Сколько секунд эхо затихает.
    pub time: f32,
    /// Насколько глухо: 0 — как есть, 1 — как сквозь толщу воды.
    pub muffle: f32,
}

impl Default for Acoustics {
    fn default() -> Self {
        Self::OPEN
    }
}

/// Имена заготовок для подсказок: как писать в файле сцены и в скрипте.
pub const ACOUSTICS_PRESETS: [&str; 5] = ["open", "room", "hall", "cave", "underwater"];

impl Acoustics {
    /// Открытое место: ни эха, ни глухоты.
    pub const OPEN: Self = Self {
        echo: 0.0,
        room: 10.0,
        time: 0.5,
        muffle: 0.0,
    };
    /// Комната: короткое тихое эхо.
    pub const ROOM: Self = Self {
        echo: 0.15,
        room: 10.0,
        time: 0.6,
        muffle: 0.0,
    };
    /// Большой зал: заметное эхо на пару секунд.
    pub const HALL: Self = Self {
        echo: 0.3,
        room: 20.0,
        time: 2.0,
        muffle: 0.0,
    };
    /// Пещера: громкое долгое эхо.
    pub const CAVE: Self = Self {
        echo: 0.45,
        room: 30.0,
        time: 3.5,
        muffle: 0.0,
    };
    /// Под водой: глухо и немного гулко.
    pub const UNDERWATER: Self = Self {
        echo: 0.1,
        room: 10.0,
        time: 1.0,
        muffle: 0.85,
    };

    /// Заготовка по имени: `open` (или `dry`), `room`, `hall`, `cave`, `underwater`;
    /// по-русски «открыто», «комната», «зал», «пещера», «под водой».
    pub fn preset(name: &str) -> Option<Self> {
        Some(match name.trim().to_lowercase().as_str() {
            "open" | "dry" | "открыто" | "улица" => Self::OPEN,
            "room" | "комната" => Self::ROOM,
            "hall" | "зал" => Self::HALL,
            "cave" | "пещера" => Self::CAVE,
            "underwater" | "water" | "под водой" | "вода" => Self::UNDERWATER,
            _ => return None,
        })
    }

    /// Плавный переход от `self` к `to`: `t` = 0 — `self`, 1 — `to`.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            echo: mix(self.echo, to.echo),
            room: mix(self.room, to.room),
            time: mix(self.time, to.time),
            muffle: mix(self.muffle, to.muffle),
        }
    }
}

/// Акустика в файле сцены: имя заготовки (`acoustics: "cave"`) или заготовка с
/// поправками (`acoustics: (like: "cave", echo: 0.7)`), или все числа сами
/// (`acoustics: (echo: 0.3, room: 15, time: 1.2)`; чего нет — как у открытого места).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum AcousticsDesc {
    Preset(String),
    Custom(AcousticsFields),
}

/// Числа акустики в файле: каждое по желанию.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcousticsFields {
    #[serde(default)]
    pub like: Option<String>,
    #[serde(default)]
    pub echo: Option<f32>,
    #[serde(default)]
    pub room: Option<f32>,
    #[serde(default)]
    pub time: Option<f32>,
    #[serde(default)]
    pub muffle: Option<f32>,
}

impl AcousticsDesc {
    /// Текст для файла сцены, как его читает [`AcousticsDesc`]: `"cave"` или
    /// `(like: "hall", echo: 0.5)` — редактор пишет поле, не теряя чисел.
    pub fn text(&self) -> String {
        let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        match self {
            Self::Preset(name) => quote(name),
            Self::Custom(f) => {
                let mut parts = Vec::new();
                if let Some(like) = &f.like {
                    parts.push(format!("like: {}", quote(like)));
                }
                for (key, v) in [
                    ("echo", f.echo),
                    ("room", f.room),
                    ("time", f.time),
                    ("muffle", f.muffle),
                ] {
                    if let Some(v) = v {
                        parts.push(format!("{key}: {v:?}"));
                    }
                }
                if parts.is_empty() {
                    // Пустые скобки RON не читает как описание: то же самое — открытое место.
                    quote("open")
                } else {
                    format!("({})", parts.join(", "))
                }
            }
        }
    }

    /// Акустика из описания; неизвестное имя заготовки — ошибка с подсказкой.
    pub fn resolve(&self) -> Result<Acoustics, String> {
        let named = |name: &str| {
            Acoustics::preset(name).ok_or_else(|| {
                format!(
                    "акустика «{name}» неизвестна; есть {}",
                    ACOUSTICS_PRESETS.join(", ")
                )
            })
        };
        match self {
            Self::Preset(name) => named(name),
            Self::Custom(f) => {
                let base = match &f.like {
                    Some(name) => named(name)?,
                    None => Acoustics::OPEN,
                };
                Ok(Acoustics {
                    echo: f.echo.unwrap_or(base.echo),
                    room: f.room.unwrap_or(base.room),
                    time: f.time.unwrap_or(base.time),
                    muffle: f.muffle.unwrap_or(base.muffle),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Acoustics, String> {
        ron::from_str::<AcousticsDesc>(text)
            .map_err(|e| e.to_string())?
            .resolve()
    }

    #[test]
    fn file_forms_of_acoustics() {
        assert_eq!(read("\"cave\""), Ok(Acoustics::CAVE));
        assert_eq!(read("\"Пещера\""), Ok(Acoustics::CAVE));
        let tuned = read("(like: \"hall\", echo: 0.7)").unwrap();
        assert_eq!(tuned.echo, 0.7);
        assert_eq!(tuned.room, Acoustics::HALL.room);
        let own = read("(muffle: 0.5)").unwrap();
        assert_eq!(own.muffle, 0.5);
        assert_eq!(own.echo, 0.0);
        let bad = read("\"болото\"").unwrap_err();
        assert!(bad.contains("болото") && bad.contains("cave"), "{bad}");
        assert!(read("(eho: 1.0)").is_err(), "опечатка в поле — ошибка");
        // Запись и чтение дают то же самое.
        for text in ["\"cave\"", "(like: \"hall\", echo: 0.5)", "(muffle: 0.25)"] {
            let desc: AcousticsDesc = ron::from_str(text).unwrap();
            assert_eq!(desc.text(), text);
            assert_eq!(ron::from_str::<AcousticsDesc>(&desc.text()).unwrap(), desc);
        }
    }

    #[test]
    fn lerp_goes_between_two_places() {
        let mid = Acoustics::OPEN.lerp(Acoustics::CAVE, 0.5);
        assert!((mid.echo - 0.225).abs() < 1e-6);
        assert_eq!(Acoustics::OPEN.lerp(Acoustics::CAVE, 2.0), Acoustics::CAVE);
    }
}
