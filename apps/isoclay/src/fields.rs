//! Числа формы слоя для панели «Правка»: размеры примитива, поворот и цвет. Форма слоя —
//! примитив под обёртками `Move`, `Paint` и `Mirror`; числа читаются и меняются сквозь них.

use reyvec_sdf::Shape3;

/// Примитив под обёртками (для чтения).
fn primitive(shape: &Shape3) -> &Shape3 {
    match shape {
        Shape3::Move { shape, .. } | Shape3::Paint { shape, .. } | Shape3::Mirror { shape, .. } => {
            primitive(shape)
        }
        other => other,
    }
}

fn primitive_mut(shape: &mut Shape3) -> &mut Shape3 {
    match shape {
        Shape3::Move { shape, .. } | Shape3::Paint { shape, .. } | Shape3::Mirror { shape, .. } => {
            primitive_mut(shape)
        }
        other => other,
    }
}

/// Размеры примитива: имя и значение. У сложных форм (группа, выточка) — пусто.
pub fn sizes(shape: &Shape3) -> Vec<(&'static str, f32)> {
    match primitive(shape) {
        Shape3::Sphere { radius } => vec![("радиус", *radius)],
        Shape3::Box { size, round } => vec![
            ("ширина", size[0]),
            ("высота", size[1]),
            ("глубина", size[2]),
            ("скругление", *round),
        ],
        Shape3::Capsule { height, radius } => vec![("высота", *height), ("радиус", *radius)],
        Shape3::Cylinder {
            height,
            radius,
            round,
        } => vec![
            ("высота", *height),
            ("радиус", *radius),
            ("скругление", *round),
        ],
        Shape3::Torus { radius, thickness } => vec![("радиус", *radius), ("толщина", *thickness)],
        Shape3::Cone {
            height,
            bottom,
            top,
            round,
        } => vec![
            ("высота", *height),
            ("низ", *bottom),
            ("верх", *top),
            ("скругление", *round),
        ],
        _ => Vec::new(),
    }
}

/// Форма с размером номер `k` = `value` (не меньше нуля).
pub fn with_size(shape: &Shape3, k: usize, value: f32) -> Shape3 {
    let mut out = shape.clone();
    let v = value.max(0.0);
    match primitive_mut(&mut out) {
        Shape3::Sphere { radius } if k == 0 => *radius = v,
        Shape3::Box { size, .. } if k < 3 => size[k] = v,
        Shape3::Box { round, .. } if k == 3 => *round = v,
        Shape3::Capsule { height, .. } if k == 0 => *height = v,
        Shape3::Capsule { radius, .. } if k == 1 => *radius = v,
        Shape3::Cylinder { height, .. } if k == 0 => *height = v,
        Shape3::Cylinder { radius, .. } if k == 1 => *radius = v,
        Shape3::Cylinder { round, .. } if k == 2 => *round = v,
        Shape3::Torus { radius, .. } if k == 0 => *radius = v,
        Shape3::Torus { thickness, .. } if k == 1 => *thickness = v,
        Shape3::Cone { height, .. } if k == 0 => *height = v,
        Shape3::Cone { bottom, .. } if k == 1 => *bottom = v,
        Shape3::Cone { top, .. } if k == 2 => *top = v,
        Shape3::Cone { round, .. } if k == 3 => *round = v,
        _ => {}
    }
    out
}

/// Поворот верхнего `Move` (градусы), сквозь `Paint` и `Mirror`.
pub fn turn(shape: &Shape3) -> Option<[f32; 3]> {
    match shape {
        Shape3::Move { turn, .. } => Some(*turn),
        Shape3::Paint { shape, .. } | Shape3::Mirror { shape, .. } => turn(shape),
        _ => None,
    }
}

/// Форма с поворотом `t`: у верхнего `Move` меняется поворот, без него — новый на месте.
pub fn with_turn(shape: &Shape3, t: [f32; 3]) -> Shape3 {
    match shape {
        Shape3::Move {
            at, scale, shape, ..
        } => Shape3::Move {
            at: *at,
            turn: t,
            scale: *scale,
            shape: shape.clone(),
        },
        Shape3::Paint { material, shape } => Shape3::Paint {
            material: *material,
            shape: Box::new(with_turn(shape, t)),
        },
        Shape3::Mirror {
            axis,
            smooth,
            shape,
        } => Shape3::Mirror {
            axis: *axis,
            smooth: *smooth,
            shape: Box::new(with_turn(shape, t)),
        },
        other => other.clone().placed([0.0; 3], t),
    }
}

/// Цвет слоя: номер материала модели у верхнего `Paint`; `None` — цвет модели по умолчанию.
pub fn paint(shape: &Shape3) -> Option<u32> {
    match shape {
        Shape3::Paint { material, .. } => Some(*material),
        _ => None,
    }
}

/// Форма с цветом `material` (`None` — снять цвет).
pub fn with_paint(shape: &Shape3, material: Option<u32>) -> Shape3 {
    let bare = match shape {
        Shape3::Paint { shape, .. } => shape.as_ref().clone(),
        other => other.clone(),
    };
    match material {
        Some(material) => Shape3::Paint {
            material,
            shape: Box::new(bare),
        },
        None => bare,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer() -> Shape3 {
        Shape3::Paint {
            material: 1,
            shape: Box::new(Shape3::Mirror {
                axis: reyvec_sdf::shape3d::Axis::X,
                smooth: 0.0,
                shape: Box::new(
                    Shape3::Cone {
                        height: 0.4,
                        bottom: 0.2,
                        top: 0.05,
                        round: 0.0,
                    }
                    .placed([0.3, 0.0, 0.0], [10.0, 0.0, 0.0]),
                ),
            }),
        }
    }

    #[test]
    fn sizes_change_through_wrappers() {
        let s = layer();
        let names: Vec<&str> = sizes(&s).iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["высота", "низ", "верх", "скругление"]);
        let t = with_size(&s, 2, 0.1);
        assert_eq!(sizes(&t)[2].1, 0.1);
        assert_eq!(paint(&t), Some(1));
        assert_eq!(turn(&t), Some([10.0, 0.0, 0.0]));
        // Отрицательный размер не бывает.
        assert_eq!(sizes(&with_size(&s, 0, -1.0))[0].1, 0.0);
        // У группы размеров нет.
        assert!(
            sizes(&Shape3::Union {
                shapes: vec![],
                smooth: 0.0
            })
            .is_empty()
        );
    }

    #[test]
    fn turn_and_paint() {
        let s = layer();
        let t = with_turn(&s, [0.0, 90.0, 0.0]);
        assert_eq!(turn(&t), Some([0.0, 90.0, 0.0]));
        assert_eq!(sizes(&t), sizes(&s));
        let bare = with_paint(&s, None);
        assert_eq!(paint(&bare), None);
        assert!(matches!(bare, Shape3::Mirror { .. }));
        assert_eq!(paint(&with_paint(&bare, Some(3))), Some(3));
        let plain = with_turn(&Shape3::Sphere { radius: 0.1 }, [5.0, 0.0, 0.0]);
        assert_eq!(turn(&plain), Some([5.0, 0.0, 0.0]));
    }
}
