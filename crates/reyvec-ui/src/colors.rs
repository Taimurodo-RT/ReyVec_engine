//! Цвета темы (МЭ.3, документ «Модель элемента интерфейса»): три яруса, как у
//! Material Design 3.
//!
//! - **Палитра** — именованные цвета Material: 19 оттенков по 10 ступеней,
//!   `var(red_500)`, `var(blue_grey_900)`; `var(red)` — то же, что `red_500`. Видна
//!   всегда, даже без темы.
//! - **Роли** — из одного цвета темы `seed = #F5A54A`: `primary`, `on_primary`,
//!   `primary_container`, `surface`, `outline`… (полный список — [`ROLES`]) и тоновые
//!   палитры `primary_0` … `primary_100`, `neutral_*`, `error_*`. Считает их
//!   material-color-utilities (порт `material-colors`). Тёмная или светлая —
//!   `scheme = dark | light`, характер — `variant = tonal_spot | vibrant | …`,
//!   контраст — `contrast = 0` (от −1 до 1). Любую роль тема может задать сама.
//! - **Переменные элемента** — стили элементов берут роли: `.background(var(primary))`.
//!
//! `.tone(error)` у блока подменяет внутри него `primary`, `on_primary`,
//! `primary_container`, `on_primary_container` ролями `error`: так одна кнопка
//! становится «опасной», не трогая стиль. Свой цвет (`success = #2E7D32` в теме)
//! тоже годится: недостающие `on_success`, `success_container` и
//! `on_success_container` считаются по его тоновой палитре.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use material_colors::color::Rgb;
use material_colors::dynamic_color::{DynamicScheme, Variant};
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;
use material_colors::scheme::Scheme;

use crate::syntax::Value;

/// Палитра Material: оттенок и ступени 50, 100, 200 … 900.
pub const PALETTE: &[(&str, [u32; 10])] = &[
    (
        "red",
        [
            0xFFEBEE, 0xFFCDD2, 0xEF9A9A, 0xE57373, 0xEF5350, 0xF44336, 0xE53935, 0xD32F2F,
            0xC62828, 0xB71C1C,
        ],
    ),
    (
        "pink",
        [
            0xFCE4EC, 0xF8BBD0, 0xF48FB1, 0xF06292, 0xEC407A, 0xE91E63, 0xD81B60, 0xC2185B,
            0xAD1457, 0x880E4F,
        ],
    ),
    (
        "purple",
        [
            0xF3E5F5, 0xE1BEE7, 0xCE93D8, 0xBA68C8, 0xAB47BC, 0x9C27B0, 0x8E24AA, 0x7B1FA2,
            0x6A1B9A, 0x4A148C,
        ],
    ),
    (
        "deep_purple",
        [
            0xEDE7F6, 0xD1C4E9, 0xB39DDB, 0x9575CD, 0x7E57C2, 0x673AB7, 0x5E35B1, 0x512DA8,
            0x4527A0, 0x311B92,
        ],
    ),
    (
        "indigo",
        [
            0xE8EAF6, 0xC5CAE9, 0x9FA8DA, 0x7986CB, 0x5C6BC0, 0x3F51B5, 0x3949AB, 0x303F9F,
            0x283593, 0x1A237E,
        ],
    ),
    (
        "blue",
        [
            0xE3F2FD, 0xBBDEFB, 0x90CAF9, 0x64B5F6, 0x42A5F5, 0x2196F3, 0x1E88E5, 0x1976D2,
            0x1565C0, 0x0D47A1,
        ],
    ),
    (
        "light_blue",
        [
            0xE1F5FE, 0xB3E5FC, 0x81D4FA, 0x4FC3F7, 0x29B6F6, 0x03A9F4, 0x039BE5, 0x0288D1,
            0x0277BD, 0x01579B,
        ],
    ),
    (
        "cyan",
        [
            0xE0F7FA, 0xB2EBF2, 0x80DEEA, 0x4DD0E1, 0x26C6DA, 0x00BCD4, 0x00ACC1, 0x0097A7,
            0x00838F, 0x006064,
        ],
    ),
    (
        "teal",
        [
            0xE0F2F1, 0xB2DFDB, 0x80CBC4, 0x4DB6AC, 0x26A69A, 0x009688, 0x00897B, 0x00796B,
            0x00695C, 0x004D40,
        ],
    ),
    (
        "green",
        [
            0xE8F5E9, 0xC8E6C9, 0xA5D6A7, 0x81C784, 0x66BB6A, 0x4CAF50, 0x43A047, 0x388E3C,
            0x2E7D32, 0x1B5E20,
        ],
    ),
    (
        "light_green",
        [
            0xF1F8E9, 0xDCEDC8, 0xC5E1A5, 0xAED581, 0x9CCC65, 0x8BC34A, 0x7CB342, 0x689F38,
            0x558B2F, 0x33691E,
        ],
    ),
    (
        "lime",
        [
            0xF9FBE7, 0xF0F4C3, 0xE6EE9C, 0xDCE775, 0xD4E157, 0xCDDC39, 0xC0CA33, 0xAFB42B,
            0x9E9D24, 0x827717,
        ],
    ),
    (
        "yellow",
        [
            0xFFFDE7, 0xFFF9C4, 0xFFF59D, 0xFFF176, 0xFFEE58, 0xFFEB3B, 0xFDD835, 0xFBC02D,
            0xF9A825, 0xF57F17,
        ],
    ),
    (
        "amber",
        [
            0xFFF8E1, 0xFFECB3, 0xFFE082, 0xFFD54F, 0xFFCA28, 0xFFC107, 0xFFB300, 0xFFA000,
            0xFF8F00, 0xFF6F00,
        ],
    ),
    (
        "orange",
        [
            0xFFF3E0, 0xFFE0B2, 0xFFCC80, 0xFFB74D, 0xFFA726, 0xFF9800, 0xFB8C00, 0xF57C00,
            0xEF6C00, 0xE65100,
        ],
    ),
    (
        "deep_orange",
        [
            0xFBE9E7, 0xFFCCBC, 0xFFAB91, 0xFF8A65, 0xFF7043, 0xFF5722, 0xF4511E, 0xE64A19,
            0xD84315, 0xBF360C,
        ],
    ),
    (
        "brown",
        [
            0xEFEBE9, 0xD7CCC8, 0xBCAAA4, 0xA1887F, 0x8D6E63, 0x795548, 0x6D4C41, 0x5D4037,
            0x4E342E, 0x3E2723,
        ],
    ),
    (
        "grey",
        [
            0xFAFAFA, 0xF5F5F5, 0xEEEEEE, 0xE0E0E0, 0xBDBDBD, 0x9E9E9E, 0x757575, 0x616161,
            0x424242, 0x212121,
        ],
    ),
    (
        "blue_grey",
        [
            0xECEFF1, 0xCFD8DC, 0xB0BEC5, 0x90A4AE, 0x78909C, 0x607D8B, 0x546E7A, 0x455A64,
            0x37474F, 0x263238,
        ],
    ),
];

/// Ступени палитры по порядку.
pub const STEPS: [u16; 10] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900];

/// Ступени тоновых палитр M3.
pub const TONES: [u8; 13] = [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 99, 100];

/// Тоновые палитры схемы: `primary_40`, `neutral_95`…
pub const TONAL: [&str; 6] = [
    "primary",
    "secondary",
    "tertiary",
    "neutral",
    "neutral_variant",
    "error",
];

/// Характеры схемы: `variant = …` в теме.
pub const VARIANTS: &[(&str, Variant)] = &[
    ("tonal_spot", Variant::TonalSpot),
    ("vibrant", Variant::Vibrant),
    ("expressive", Variant::Expressive),
    ("fidelity", Variant::Fidelity),
    ("content", Variant::Content),
    ("neutral", Variant::Neutral),
    ("monochrome", Variant::Monochrome),
    ("rainbow", Variant::Rainbow),
    ("fruit_salad", Variant::FruitSalad),
];

/// Роли цвета M3, которые считаются из `seed`.
pub const ROLES: [&str; 49] = [
    "primary",
    "on_primary",
    "primary_container",
    "on_primary_container",
    "inverse_primary",
    "primary_fixed",
    "primary_fixed_dim",
    "on_primary_fixed",
    "on_primary_fixed_variant",
    "secondary",
    "on_secondary",
    "secondary_container",
    "on_secondary_container",
    "secondary_fixed",
    "secondary_fixed_dim",
    "on_secondary_fixed",
    "on_secondary_fixed_variant",
    "tertiary",
    "on_tertiary",
    "tertiary_container",
    "on_tertiary_container",
    "tertiary_fixed",
    "tertiary_fixed_dim",
    "on_tertiary_fixed",
    "on_tertiary_fixed_variant",
    "error",
    "on_error",
    "error_container",
    "on_error_container",
    "surface_dim",
    "surface",
    "surface_tint",
    "surface_bright",
    "surface_container_lowest",
    "surface_container_low",
    "surface_container",
    "surface_container_high",
    "surface_container_highest",
    "on_surface",
    "on_surface_variant",
    "outline",
    "outline_variant",
    "inverse_surface",
    "inverse_on_surface",
    "surface_variant",
    "background",
    "on_background",
    "shadow",
    "scrim",
];

/// Пары «цвет — что на нём пишут», которые проверяются на контраст.
pub const PAIRS: [(&str, &str); 12] = [
    ("primary", "on_primary"),
    ("primary_container", "on_primary_container"),
    ("secondary", "on_secondary"),
    ("secondary_container", "on_secondary_container"),
    ("tertiary", "on_tertiary"),
    ("tertiary_container", "on_tertiary_container"),
    ("error", "on_error"),
    ("error_container", "on_error_container"),
    ("surface", "on_surface"),
    ("surface_variant", "on_surface_variant"),
    ("inverse_surface", "inverse_on_surface"),
    ("background", "on_background"),
];

/// Наименьший контраст текста на фоне (WCAG AA для обычного текста).
pub const MIN_CONTRAST: f32 = 4.5;

fn rgba(hex: u32) -> Value {
    let [_, r, g, b] = hex.to_be_bytes();
    Value::Color([r, g, b, 255])
}

fn value(c: Rgb) -> Value {
    Value::Color([c.red, c.green, c.blue, 255])
}

/// Палитра Material переменными: `red_50` … `blue_grey_900`, `red` (= `red_500`),
/// `white`, `black`.
pub fn palette_vars() -> &'static [(String, Value)] {
    static ALL: OnceLock<Vec<(String, Value)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = vec![
            ("white".to_owned(), rgba(0xFFFFFF)),
            ("black".to_owned(), rgba(0x000000)),
        ];
        for (hue, steps) in PALETTE {
            out.push(((*hue).to_owned(), rgba(steps[5])));
            for (s, hex) in STEPS.iter().zip(steps) {
                out.push((format!("{hue}_{s}"), rgba(*hex)));
            }
        }
        out
    })
}

/// Настройки схемы из переменных темы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchemeOf {
    pub seed: [u8; 4],
    pub dark: bool,
    pub variant: Variant,
    pub contrast: f64,
}

/// Роли и тоновые палитры схемы переменными. Считаются один раз на набор настроек.
pub fn scheme_vars(s: SchemeOf) -> Vec<(String, Value)> {
    type Key = ([u8; 4], bool, Variant, i64);
    type Made = Vec<(String, Value)>;
    static CACHE: OnceLock<Mutex<HashMap<Key, Made>>> = OnceLock::new();
    let key = (s.seed, s.dark, s.variant, (s.contrast * 1000.0) as i64);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return v;
    }
    let [r, g, b, _] = s.seed;
    let ds = DynamicScheme::by_variant(Rgb::new(r, g, b), &s.variant, s.dark, Some(s.contrast));
    let palettes = [
        &ds.primary_palette,
        &ds.secondary_palette,
        &ds.tertiary_palette,
        &ds.neutral_palette,
        &ds.neutral_variant_palette,
        &ds.error_palette,
    ];
    let mut out = Vec::new();
    for (name, p) in TONAL.iter().zip(palettes) {
        for t in TONES {
            out.push((format!("{name}_{t}"), value(p.tone(i32::from(t)))));
        }
    }
    let scheme = Scheme::from(ds.clone());
    for (name, c) in ROLES.iter().zip(roles_of(&scheme)) {
        out.push(((*name).to_owned(), value(c)));
    }
    if let Ok(mut c) = cache.lock() {
        c.insert(key, out.clone());
    }
    out
}

/// Цвета схемы в порядке [`ROLES`].
fn roles_of(s: &Scheme) -> [Rgb; 49] {
    [
        s.primary,
        s.on_primary,
        s.primary_container,
        s.on_primary_container,
        s.inverse_primary,
        s.primary_fixed,
        s.primary_fixed_dim,
        s.on_primary_fixed,
        s.on_primary_fixed_variant,
        s.secondary,
        s.on_secondary,
        s.secondary_container,
        s.on_secondary_container,
        s.secondary_fixed,
        s.secondary_fixed_dim,
        s.on_secondary_fixed,
        s.on_secondary_fixed_variant,
        s.tertiary,
        s.on_tertiary,
        s.tertiary_container,
        s.on_tertiary_container,
        s.tertiary_fixed,
        s.tertiary_fixed_dim,
        s.on_tertiary_fixed,
        s.on_tertiary_fixed_variant,
        s.error,
        s.on_error,
        s.error_container,
        s.on_error_container,
        s.surface_dim,
        s.surface,
        s.surface_tint,
        s.surface_bright,
        s.surface_container_lowest,
        s.surface_container_low,
        s.surface_container,
        s.surface_container_high,
        s.surface_container_highest,
        s.on_surface,
        s.on_surface_variant,
        s.outline,
        s.outline_variant,
        s.inverse_surface,
        s.inverse_on_surface,
        s.surface_variant,
        s.background,
        s.on_background,
        s.shadow,
        s.scrim,
    ]
}

/// Недостающие `on_X`, `X_container`, `on_X_container` для своего цвета `X` по его
/// тоновой палитре: на тёмной теме контейнер тёмный (тон 30), на светлой — светлый (90).
pub fn tone_group(color: [u8; 4], dark: bool) -> [[u8; 4]; 3] {
    let [r, g, b, _] = color;
    let hct = Hct::new(Rgb::new(r, g, b));
    let p = TonalPalette::from_hct(hct);
    let c = |t: i32| {
        let v = p.tone(t);
        [v.red, v.green, v.blue, 255]
    };
    let on = if hct.get_tone() > 60.0 { c(10) } else { c(100) };
    if dark {
        [on, c(30), c(90)]
    } else {
        [on, c(90), c(10)]
    }
}

/// Контраст двух цветов по WCAG: от 1 (одинаковые) до 21 (чёрный на белом).
pub fn contrast(a: [u8; 4], b: [u8; 4]) -> f32 {
    let lum = |c: [u8; 4]| {
        let ch = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Пары ролей с контрастом меньше [`MIN_CONTRAST`]: «фон, текст, контраст».
/// `get` даёт цвет переменной по имени.
pub fn weak_pairs(get: impl Fn(&str) -> Option<[u8; 4]>) -> Vec<(&'static str, &'static str, f32)> {
    PAIRS
        .iter()
        .filter_map(|(bg, fg)| {
            let k = contrast(get(bg)?, get(fg)?);
            (k < MIN_CONTRAST).then_some((*bg, *fg, k))
        })
        .collect()
}

/// Характер схемы по слову из темы.
pub fn variant_of(word: &str) -> Option<Variant> {
    VARIANTS.iter().find(|(n, _)| *n == word).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_and_roles_come_from_material() {
        let pal = palette_vars();
        let get = |n: &str| pal.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        assert_eq!(get("red_500"), Some(Value::Color([0xF4, 0x43, 0x36, 255])));
        assert_eq!(get("red"), get("red_500"));
        assert_eq!(
            get("blue_grey_900"),
            Some(Value::Color([0x26, 0x32, 0x38, 255]))
        );
        assert_eq!(pal.len(), 2 + 19 * 11);
        // Эталон material-color-utilities: синий #4285F4, светлая схема tonal spot.
        let s = SchemeOf {
            seed: [0x42, 0x85, 0xF4, 255],
            dark: false,
            variant: Variant::TonalSpot,
            contrast: 0.0,
        };
        let vars = scheme_vars(s);
        let role = |n: &str| match vars.iter().find(|(k, _)| k == n) {
            Some((_, Value::Color(c))) => *c,
            other => panic!("{n}: {other:?}"),
        };
        assert_eq!(vars.len(), 6 * 13 + 49);
        assert_eq!(role("primary_100"), [255, 255, 255, 255]);
        assert_eq!(role("primary_0"), [0, 0, 0, 255]);
        assert!(contrast(role("primary"), role("on_primary")) >= MIN_CONTRAST);
        assert!(
            weak_pairs(|n| Some(role(n))).is_empty(),
            "схема M3 контрастна"
        );
        let dark = scheme_vars(SchemeOf { dark: true, ..s });
        let surface = |v: &[(String, Value)]| match v.iter().find(|(k, _)| k == "surface") {
            Some((_, Value::Color(c))) => c[0],
            _ => 0,
        };
        assert!(
            surface(&dark) < 40 && surface(&vars) > 200,
            "тёмная и светлая поверхности"
        );
        // Свой цвет: группа по его палитре и с контрастом.
        let [on, container, on_container] = tone_group([0x2E, 0x7D, 0x32, 255], true);
        assert!(contrast([0x2E, 0x7D, 0x32, 255], on) >= MIN_CONTRAST);
        assert!(contrast(container, on_container) >= MIN_CONTRAST);
        assert!((contrast([0, 0, 0, 255], [255, 255, 255, 255]) - 21.0).abs() < 0.01);
    }
}
