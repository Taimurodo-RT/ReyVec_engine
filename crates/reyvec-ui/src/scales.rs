//! Шкалы темы (МЭ.4, документ «Модель элемента интерфейса»): скругления, размеры букв,
//! высота (тени), движение и силы слоя состояния — как у Material Design 3. Видны
//! всегда переменными (`var(radius_m)`, `var(font_title_l)`, `var(motion_short_4)`),
//! тема может задать любую сама.
//!
//! Экран интерфейса — 1920×1080, а буквы по умолчанию — 24 px. Это Material «body
//! large» 16 dp, поэтому 1 dp Material = [`DP`] px экрана; все размеры ниже уже в px.

use std::sync::OnceLock;

use crate::syntax::Value;

/// Сколько пикселей экрана 1920×1080 в одном dp Material.
pub const DP: f64 = 1.5;

/// Скругления: имя и dp.
pub const RADIUS: [(&str, f64); 7] = [
    ("none", 0.0),
    ("xs", 4.0),
    ("s", 8.0),
    ("m", 12.0),
    ("l", 16.0),
    ("xl", 28.0),
    ("full", 9999.0),
];

/// Роли букв Material 3: имя и размер в dp.
pub const TYPE: [(&str, f64); 15] = [
    ("display_l", 57.0),
    ("display_m", 45.0),
    ("display_s", 36.0),
    ("headline_l", 32.0),
    ("headline_m", 28.0),
    ("headline_s", 24.0),
    ("title_l", 22.0),
    ("title_m", 16.0),
    ("title_s", 14.0),
    ("body_l", 16.0),
    ("body_m", 14.0),
    ("body_s", 12.0),
    ("label_l", 14.0),
    ("label_m", 12.0),
    ("label_s", 11.0),
];

/// Высота 0–5: размытие тени в dp.
pub const ELEVATION: [f64; 6] = [0.0, 1.0, 3.0, 6.0, 8.0, 12.0];

/// Длительности движения Material 3, секунды.
pub const MOTION: [(&str, f64); 16] = [
    ("short_1", 0.05),
    ("short_2", 0.1),
    ("short_3", 0.15),
    ("short_4", 0.2),
    ("medium_1", 0.25),
    ("medium_2", 0.3),
    ("medium_3", 0.35),
    ("medium_4", 0.4),
    ("long_1", 0.45),
    ("long_2", 0.5),
    ("long_3", 0.55),
    ("long_4", 0.6),
    ("extra_long_1", 0.7),
    ("extra_long_2", 0.8),
    ("extra_long_3", 0.9),
    ("extra_long_4", 1.0),
];

/// Силы слоя состояния (доля цвета содержимого поверх фона) и выключенного элемента.
pub const STATE: [(&str, f64); 6] = [
    ("state_hover", 0.08),
    ("state_focus", 0.1),
    ("state_pressed", 0.1),
    ("state_dragged", 0.16),
    ("disabled_content", 0.38),
    ("disabled_container", 0.12),
];

/// Все шкалы переменными.
pub fn scale_vars() -> &'static [(String, Value)] {
    static ALL: OnceLock<Vec<(String, Value)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let n = |v: f64| Value::Number(v as f32);
        let mut out = Vec::new();
        for (name, dp) in RADIUS {
            let px = if name == "full" { dp } else { dp * DP };
            out.push((format!("radius_{name}"), n(px)));
        }
        for (name, dp) in TYPE {
            out.push((format!("font_{name}"), n(dp * DP)));
        }
        for (i, dp) in ELEVATION.iter().enumerate() {
            out.push((format!("elevation_{i}"), n(dp * DP)));
        }
        for (name, s) in MOTION {
            out.push((format!("motion_{name}"), n(s)));
        }
        for (name, k) in STATE {
            out.push((name.to_owned(), n(k)));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_large_is_the_default_letter_size() {
        let get = |n: &str| match scale_vars().iter().find(|(k, _)| k == n) {
            Some((_, Value::Number(v))) => *v,
            other => panic!("{n}: {other:?}"),
        };
        assert_eq!(get("font_body_l"), crate::model::DEFAULT_FONT);
        assert_eq!(get("radius_m"), 18.0);
        assert_eq!(get("radius_full"), 9999.0);
        assert_eq!(get("elevation_5"), 18.0);
        assert_eq!(get("motion_medium_2"), 0.3);
        assert_eq!(get("state_dragged"), 0.16);
    }
}
