//! Материал в файле (7.5): имя, цвет, свечение, блеск. Его пишут и файл сцены «3D»
//! (`reyvec-space`), и файл модели формы ([`crate::shape_model`]).

use serde::{Deserialize, Serialize};

/// Цвет: `"#rrggbb"` (как в редакторах, переводится в линейный) или три числа 0…1
/// (уже линейные).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Color3 {
    Hex(String),
    Linear([f32; 3]),
}

impl Color3 {
    /// Линейный цвет или ошибка с понятным текстом.
    pub fn linear(&self) -> Result<[f32; 3], String> {
        match self {
            Self::Linear(c) => Ok(*c),
            Self::Hex(text) => {
                let hex = text.strip_prefix('#').unwrap_or(text);
                let byte = |i: usize| {
                    hex.get(i..i + 2)
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                };
                match (hex.len(), byte(0), byte(2), byte(4)) {
                    (6, Some(r), Some(g), Some(b)) => Ok([r, g, b].map(srgb_to_linear)),
                    _ => Err(format!("цвет «{text}» не похож на \"#rrggbb\"")),
                }
            }
        }
    }
}

fn srgb_to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Материал в файле.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialEntry {
    pub name: String,
    pub color: Color3,
    #[serde(default)]
    pub glow: f32,
    #[serde(default)]
    pub grid: bool,
    /// Блеск (Л1): 0 — не отражает, 1 — зеркало.
    #[serde(default)]
    pub shine: f32,
    /// Шероховатость блеска (Л2): 0 — резкое отражение, 1 — сильно размытое.
    #[serde(default)]
    pub rough: f32,
    /// Сплошной материал (решение 0028): цвет по точке внутри предмета из формул
    /// Matsynth. `color` тогда — запасной вид, когда они выключены на панели.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solid: Option<crate::solid_material::SolidEntry>,
    /// Рельеф по карте высот (Кр.1, [`crate::relief`]): ровная поверхность выглядит
    /// мостовой из камней. Цвет камней — `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<crate::relief::ReliefEntry>,
}
