//! Физика уровня из блоков (Кб.2): детали рисуются каждая своим предметом, а в мир
//! столкновений идут слитые коробки. Сотня плит пола одного этажа — одна коробка,
//! прямая стена из десяти кусков — одна коробка; лестница — пандус (`solid` у детали).
//!
//! Форма детали раскладывается на коробки вдоль осей (`Box`, `Move` с поворотом на
//! четверть оборота, `Union` без плавности, `Paint`). Что так не раскладывается
//! (наклонный пандус, цилиндр), идёт в физику как есть — простыми частями или сеткой.

use std::collections::HashMap;

use glam::{Mat3, Vec3};
use reyvec_sdf::Shape3;

/// Твёрдое тело уровня из блоков: место, поворот (градусы, как у предмета) и форма.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub shape: Shape3,
}

impl Solid {
    /// Коробка вдоль осей от `lo` до `hi`.
    pub fn aabb(lo: Vec3, hi: Vec3) -> Self {
        Self {
            at: ((lo + hi) * 0.5).to_array(),
            turn: [0.0; 3],
            shape: Shape3::Box {
                size: (hi - lo).to_array(),
                round: 0.0,
            },
        }
    }
}

/// Поворот без наклона: столбцы матрицы — оси со знаком (четверти оборота).
fn square(m: Mat3) -> bool {
    m.to_cols_array()
        .iter()
        .all(|v| v.abs() < 1e-4 || (v.abs() - 1.0).abs() < 1e-4)
}

/// Раскладывает форму на коробки вдоль осей мира; `false` — не раскладывается.
pub(crate) fn boxes(shape: &Shape3, at: Vec3, turn: [f32; 3], out: &mut Vec<(Vec3, Vec3)>) -> bool {
    fn walk(s: &Shape3, m: Mat3, at: Vec3, k: f32, out: &mut Vec<(Vec3, Vec3)>) -> bool {
        match s {
            Shape3::Paint { shape, .. } => walk(shape, m, at, k, out),
            Shape3::Move {
                at: a,
                turn,
                scale,
                shape,
            } => {
                let r = reyvec_sdf::shape3d::rotation(*turn);
                if !square(r) || !(*scale > 1e-4 && scale.is_finite()) {
                    return false;
                }
                walk(shape, m * r, at + m * (Vec3::from(*a) * k), k * scale, out)
            }
            Shape3::Union { shapes, smooth } if *smooth == 0.0 => {
                shapes.iter().all(|c| walk(c, m, at, k, out))
            }
            Shape3::Box { size, .. } => {
                let half = (m * (Vec3::from(*size) * 0.5 * k)).abs();
                out.push((at - half, at + half));
                true
            }
            _ => false,
        }
    }
    let m = reyvec_sdf::shape3d::rotation(turn);
    let start = out.len();
    let ok = square(m) && walk(shape, m, at, 1.0, out);
    if !ok {
        out.truncate(start);
    }
    ok
}

/// Точность сравнения краёв коробок, м.
const EPS: f32 = 1e-3;

fn key(v: f32) -> i64 {
    (v / EPS).round() as i64
}

/// Сливает коробки: две коробки с одинаковым сечением, которые касаются или
/// перекрываются вдоль оси, становятся одной. Проходы по X, Z и Y, пока сливается.
pub fn merge(mut list: Vec<(Vec3, Vec3)>) -> Vec<(Vec3, Vec3)> {
    loop {
        let before = list.len();
        for axis in [0usize, 2, 1] {
            let (a, b) = match axis {
                0 => (1, 2),
                1 => (0, 2),
                _ => (0, 1),
            };
            let mut groups: HashMap<[i64; 4], Vec<(Vec3, Vec3)>> = HashMap::new();
            for (lo, hi) in list.drain(..) {
                groups
                    .entry([key(lo[a]), key(hi[a]), key(lo[b]), key(hi[b])])
                    .or_default()
                    .push((lo, hi));
            }
            let mut keys: Vec<_> = groups.keys().copied().collect();
            keys.sort_unstable();
            for k in keys {
                let mut g = groups.remove(&k).unwrap_or_default();
                g.sort_by(|p, q| p.0[axis].total_cmp(&q.0[axis]));
                let mut cur: Option<(Vec3, Vec3)> = None;
                for (lo, hi) in g {
                    match &mut cur {
                        Some((_, ch)) if lo[axis] <= ch[axis] + EPS => {
                            ch[axis] = ch[axis].max(hi[axis]);
                        }
                        _ => {
                            if let Some(c) = cur.take() {
                                list.push(c);
                            }
                            cur = Some((lo, hi));
                        }
                    }
                }
                list.extend(cur);
            }
        }
        if list.len() == before {
            return list;
        }
    }
}

/// Деталь на `n` клеток вдоль своей x (Кб.7б, правило-ряд): середина — в середине ряда.
/// Коробка во всю ширину клетки (`size.x` не меньше `cell` и по середине) вытягивается
/// на весь ряд — одна длинная плита, один поручень; всё остальное (стойки перил, наклон,
/// модель) повторяется в каждой клетке ряда.
pub fn stretch(shape: &Shape3, cell: f32, n: u32) -> Shape3 {
    if n <= 1 {
        return shape.clone();
    }
    let long = (n - 1) as f32 * cell;
    let spans = |size: &[f32; 3], at: [f32; 3]| size[0] >= cell - 1e-3 && at[0].abs() < 1e-3;
    match shape {
        Shape3::Box { size, round } if spans(size, [0.0; 3]) => Shape3::Box {
            size: [size[0] + long, size[1], size[2]],
            round: *round,
        },
        Shape3::Move {
            at,
            turn,
            scale,
            shape: inner,
        } if *turn == [0.0; 3]
            && *scale == 1.0
            && matches!(inner.as_ref(), Shape3::Box { size, .. } if spans(size, *at)) =>
        {
            Shape3::Move {
                at: *at,
                turn: *turn,
                scale: *scale,
                shape: Box::new(stretch(inner, cell, n)),
            }
        }
        Shape3::Union { shapes, smooth } if *smooth == 0.0 => Shape3::Union {
            shapes: shapes.iter().map(|s| stretch(s, cell, n)).collect(),
            smooth: 0.0,
        },
        Shape3::Paint { material, shape } => Shape3::Paint {
            material: *material,
            shape: Box::new(stretch(shape, cell, n)),
        },
        other => Shape3::Union {
            shapes: (0..n)
                .map(|i| Shape3::Move {
                    at: [(i as f32 - (n - 1) as f32 * 0.5) * cell, 0.0, 0.0],
                    turn: [0.0; 3],
                    scale: 1.0,
                    shape: Box::new(other.clone()),
                })
                .collect(),
            smooth: 0.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Кб.7б: поручень во всю клетку вытягивается, стойка повторяется.
    #[test]
    fn stretch_makes_long_bars_and_repeats_posts() {
        let rail: Shape3 = ron::from_str(
            "Union(shapes: [
                Move(at: (0.0, 1.1, -0.45), shape: Box(size: (1.0, 0.05, 0.05))),
                Move(at: (-0.45, 0.6, -0.45), shape: Box(size: (0.05, 1.1, 0.05))),
            ])",
        )
        .unwrap();
        let long = stretch(&rail, 1.0, 4);
        let mut b = Vec::new();
        assert!(boxes(&long, Vec3::ZERO, [0.0; 3], &mut b));
        // Поручень от −2 до 2 по x и четыре стойки.
        assert_eq!(b.len(), 5);
        let bar = b.iter().find(|(lo, hi)| hi.x - lo.x > 3.0).unwrap();
        assert!(
            (bar.0.x + 2.0).abs() < 1e-5 && (bar.1.x - 2.0).abs() < 1e-5,
            "{bar:?}"
        );
        let posts: Vec<f32> = b
            .iter()
            .filter(|(lo, hi)| hi.x - lo.x < 0.1)
            .map(|(lo, hi)| (lo.x + hi.x) * 0.5)
            .collect();
        assert_eq!(posts.len(), 4);
        assert!(posts.iter().any(|x| (x + 1.95).abs() < 1e-4), "{posts:?}");
        assert_eq!(stretch(&rail, 1.0, 1), rail);
    }

    fn cube(at: [f32; 3]) -> Shape3 {
        Shape3::Move {
            at,
            turn: [0.0; 3],
            scale: 1.0,
            shape: Box::new(Shape3::Box {
                size: [1.0, 0.2, 1.0],
                round: 0.01,
            }),
        }
    }

    /// Ряд плит 5 × 3 — одна коробка; плита в стороне — своя.
    #[test]
    fn floor_plates_merge_into_one_box() {
        let mut list = Vec::new();
        for x in 0..5 {
            for z in 0..3 {
                assert!(boxes(
                    &cube([0.0; 3]),
                    Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5),
                    [0.0, 90.0 * (x % 4) as f32, 0.0],
                    &mut list,
                ));
            }
        }
        assert!(boxes(
            &cube([0.0; 3]),
            Vec3::new(9.5, 0.0, 0.5),
            [0.0; 3],
            &mut list
        ));
        let merged = merge(list);
        assert_eq!(merged.len(), 2, "{merged:?}");
        let big = merged
            .iter()
            .find(|(lo, _)| lo.x.abs() < 1e-3)
            .expect("большая коробка");
        assert!(
            (big.1 - Vec3::new(5.0, 0.1, 3.0)).length() < 1e-3,
            "{big:?}"
        );
        assert!(
            (big.0 - Vec3::new(0.0, -0.1, 0.0)).length() < 1e-3,
            "{big:?}"
        );
    }

    /// Поворот на четверть оборота меняет длину и ширину местами; наклон и цилиндр
    /// не раскладываются.
    #[test]
    fn quarter_turns_swap_sides_and_slopes_stay() {
        let wall = Shape3::Move {
            at: [0.0, 0.0, -0.25],
            turn: [0.0; 3],
            scale: 1.0,
            shape: Box::new(Shape3::Box {
                size: [0.3, 3.0, 0.5],
                round: 0.0,
            }),
        };
        let mut list = Vec::new();
        assert!(boxes(&wall, Vec3::ZERO, [0.0, 90.0, 0.0], &mut list));
        let (lo, hi) = list[0];
        assert!(
            (hi - lo - Vec3::new(0.5, 3.0, 0.3)).length() < 1e-4,
            "{lo} {hi}"
        );
        // Рука «вперёд» (−z) после четверти оборота смотрит в −x.
        assert!(hi.x < 1e-4 && lo.x < -0.49, "{lo} {hi}");
        let ramp = Shape3::Move {
            at: [0.0; 3],
            turn: [36.9, 0.0, 0.0],
            scale: 1.0,
            shape: Box::new(Shape3::Box {
                size: [1.0, 0.1, 5.0],
                round: 0.0,
            }),
        };
        assert!(!boxes(&ramp, Vec3::ZERO, [0.0; 3], &mut list));
        assert_eq!(list.len(), 1, "неудача не оставляет половину коробок");
        assert!(!boxes(&wall, Vec3::ZERO, [0.0, 45.0, 0.0], &mut list));
    }
}
