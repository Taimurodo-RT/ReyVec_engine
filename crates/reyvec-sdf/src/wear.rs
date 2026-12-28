//! Износ модели (Сс.2): сколы и выбоины на поверхности формой, а не новой моделью.
//! `Use(model: "мебель/шкаф", wear: 0.4)`: от 0 (целый) до 1 (разбитый). Чем больше
//! износ, тем больше выбоин и тем они крупнее; при 1 добавляются большие отколы.
//! Места выбоин — случайные точки на поверхности из числа случайности `seed` (одно и
//! то же число — одни и те же сколы на любом компьютере, [`crate::recipe::rng`]).

use crate::recipe::rng::Rng;
use crate::shape3d::Shape3;
use glam::Vec3;

/// Больше выбоин программа формы не тянет: каждая — вычитание в шейдере.
pub const MAX_CHIPS: usize = 20;

/// Сколько выбоин при износе `wear`.
pub fn chips(wear: f32) -> usize {
    let w = wear.clamp(0.0, 1.0);
    if w <= 0.0 {
        return 0;
    }
    ((w * MAX_CHIPS as f32).ceil() as usize).clamp(1, MAX_CHIPS)
}

/// Изношенная форма: `shape` минус шары-выбоины на её поверхности. Износ 0 — та же
/// форма. Формы без границ (плоскость) не изнашиваются.
pub fn apply(shape: Shape3, wear: f32, seed: u64) -> Shape3 {
    let n = chips(wear);
    let Some((lo, hi)) = (n > 0).then(|| shape.bounds_box()).flatten() else {
        return shape;
    };
    let w = wear.clamp(0.0, 1.0);
    let size = (hi - lo).max_element();
    if !size.is_finite() || size <= 0.0 {
        return shape;
    }
    let mut rng = Rng::new(seed).split("износ");
    let mut cut = Vec::with_capacity(n);
    let mut tries = 0;
    while cut.len() < n && tries < n * 8 {
        tries += 1;
        let start = Vec3::new(
            rng.range(lo.x, hi.x),
            rng.range(lo.y, hi.y),
            rng.range(lo.z, hi.z),
        );
        let Some(p) = to_surface(&shape, start, size) else {
            continue;
        };
        // Крупные отколы — первые выбоины при сильном износе.
        let big = w > 0.75 && cut.len() < 3;
        let r = if big {
            size * rng.range(0.10, 0.16)
        } else {
            size * rng.range(0.02, 0.05) * (0.6 + w)
        };
        // Центр чуть снаружи: выбоина — ямка, а не дыра насквозь.
        let out = normal(&shape, p) * r * 0.35;
        cut.push(Shape3::Move {
            at: (p + out).to_array(),
            turn: [0.0; 3],
            scale: 1.0,
            shape: Box::new(Shape3::Sphere { radius: r }),
        });
    }
    if cut.is_empty() {
        return shape;
    }
    Shape3::Subtract {
        base: Box::new(shape),
        cut,
        smooth: 0.0,
    }
}

/// Точка поверхности возле `p`: несколько шагов вдоль нормали на расстояние.
fn to_surface(shape: &Shape3, mut p: Vec3, size: f32) -> Option<Vec3> {
    for _ in 0..16 {
        let d = shape.distance(p);
        if d.abs() < size * 0.002 {
            return Some(p);
        }
        p -= normal(shape, p) * d;
    }
    None
}

fn normal(shape: &Shape3, p: Vec3) -> Vec3 {
    let e = 1e-3;
    let g = |o: Vec3| shape.distance(p + o) - shape.distance(p - o);
    Vec3::new(g(Vec3::X * e), g(Vec3::Y * e), g(Vec3::Z * e)).normalize_or_zero()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Shape3 {
        Shape3::Box {
            size: [1.0, 1.0, 1.0],
            round: 0.0,
        }
    }

    #[test]
    fn more_wear_means_more_and_bigger_chips() {
        assert_eq!(chips(0.0), 0);
        assert!(chips(0.2) < chips(0.6) && chips(0.6) < chips(1.0));
        assert_eq!(chips(1.0), MAX_CHIPS);
        assert_eq!(apply(cube(), 0.0, 1), cube(), "без износа форма та же");
        let count = |s: &Shape3| match s {
            Shape3::Subtract { cut, .. } => cut.len(),
            _ => 0,
        };
        assert_eq!(count(&apply(cube(), 0.3, 1)), chips(0.3));
        // Объём, откусанный выбоинами, растёт с износом: считаем точки внутри.
        let inside = |s: &Shape3| {
            let mut n = 0;
            for i in 0..40 {
                for j in 0..40 {
                    for k in 0..40 {
                        let p = (Vec3::new(i as f32, j as f32, k as f32) + 0.5) / 40.0 - 0.5;
                        n += usize::from(s.distance(p) < 0.0);
                    }
                }
            }
            n
        };
        let whole = inside(&cube());
        let light = inside(&apply(cube(), 0.3, 1));
        let heavy = inside(&apply(cube(), 1.0, 1));
        assert!(heavy < light && light < whole, "{whole} {light} {heavy}");
        // Ямки, а не дыры: середина куба цела.
        assert!(apply(cube(), 1.0, 1).distance(Vec3::ZERO) < -0.2);
    }

    #[test]
    fn same_seed_same_chips() {
        assert_eq!(apply(cube(), 0.5, 7), apply(cube(), 0.5, 7));
        assert_ne!(apply(cube(), 0.5, 7), apply(cube(), 0.5, 8));
    }
}
