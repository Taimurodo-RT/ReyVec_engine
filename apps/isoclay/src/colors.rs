//! Цвета модели для панели: оттенок в sRGB для выбора, запись обратно «#rrggbb» и
//! заготовки новых цветов.

use reyvec_sdf::material_file::{Color3, MaterialEntry};

/// Новые цвета по кругу: спокойные, хорошо различимые на подставке.
const PALETTE: [(&str, &str); 8] = [
    ("терракота", "#c0663f"),
    ("олива", "#7d8a3c"),
    ("морская", "#3c7d8a"),
    ("слива", "#7a4a8c"),
    ("охра", "#c89a3a"),
    ("графит", "#4a4d52"),
    ("кость", "#e6dcc8"),
    ("кирпич", "#9a3b32"),
];

/// Цвет номер `k` для «Новый цвет» (имя с номером, если круг пройден).
pub fn fresh(k: usize) -> MaterialEntry {
    let (name, hex) = PALETTE[k % PALETTE.len()];
    let name = if k < PALETTE.len() {
        name.to_string()
    } else {
        format!("{name} {}", k / PALETTE.len() + 1)
    };
    MaterialEntry {
        name,
        color: Color3::Hex(hex.into()),
        glow: 0.0,
        grid: false,
        shine: 0.0,
        rough: 0.0,
        solid: None,
        relief: None,
    }
}

/// Оттенок в sRGB (0..255) для кнопки выбора цвета.
pub fn srgb(c: &Color3) -> [u8; 3] {
    match c {
        Color3::Hex(h) => {
            let h = h.trim_start_matches('#');
            let byte = |i: usize| {
                h.get(i..i + 2)
                    .and_then(|s| u8::from_str_radix(s, 16).ok())
                    .unwrap_or(128)
            };
            [byte(0), byte(2), byte(4)]
        }
        Color3::Linear([r, g, b]) => {
            let c = egui::Color32::from(egui::Rgba::from_rgb(*r, *g, *b));
            [c.r(), c.g(), c.b()]
        }
    }
}

/// Оттенок обратно в файл: «#rrggbb».
pub fn hex([r, g, b]: [u8; 3]) -> Color3 {
    Color3::Hex(format!("#{r:02x}{g:02x}{b:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip_and_linear() {
        let c = Color3::Hex("#b87333".into());
        assert_eq!(srgb(&c), [0xb8, 0x73, 0x33]);
        assert_eq!(hex(srgb(&c)), c);
        assert_eq!(srgb(&Color3::Linear([1.0, 0.0, 0.0])), [255, 0, 0]);
        // Середина линейной яркости светлее середины sRGB.
        assert!(srgb(&Color3::Linear([0.5, 0.5, 0.5]))[0] > 180);
    }

    #[test]
    fn fresh_colours_differ() {
        let a = fresh(0);
        let b = fresh(1);
        assert_ne!(a.color, b.color);
        assert_eq!(fresh(8).name, "терракота 2");
    }
}
