//! Запись движения мышью (Ил.8): вместо чисел пути — провести предмет мышью.
//!
//! В карточке «Путь» кнопка «Записать мышью»: дальше в сцене ведут мышью с зажатой
//! кнопкой, отпустили — точки пути и скорость взяты из записи. Это обычная деталь «Путь»
//! (`path`): правится в карточке, едет от провода «поехать».

use reyvec_scene::PathDesc;

use crate::editor::geom::Xform;

/// Ближе этого (единиц сцены) к прямой между соседями точка лишняя.
const KEEP: f64 = 0.02;

/// Идёт запись пути предмета `path`.
#[derive(Clone, Debug)]
pub(crate) struct Rec {
    pub(crate) path: Vec<usize>,
    /// Из координат сцены в координаты родителя предмета (точки пути — в них).
    pub(crate) to_parent: Xform,
    /// Места мыши в координатах родителя и время, с.
    pub(crate) samples: Vec<([f64; 2], f64)>,
}

/// Расстояние от `p` до отрезка `a–b`.
fn off_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (x, y) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()
}

/// Оставить точки, без которых ломаная заметно меняется (Рамер — Дуглас — Пекер).
fn simplify(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let (far, at) = points[1..points.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, p)| (off_line(*p, a, b), i + 1))
        .fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
    if far <= KEEP {
        return vec![a, b];
    }
    let mut left = simplify(&points[..=at]);
    left.pop();
    left.extend(simplify(&points[at..]));
    left
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Путь из записи: сдвиги от первой точки, скорость — как вели мышь. Прочее (по кругу,
/// стоять, едет ли с начала) — из прежнего пути `was`. `None` — мышь почти не двигали.
pub(crate) fn path_of(samples: &[([f64; 2], f64)], was: Option<&PathDesc>) -> Option<PathDesc> {
    let (first, t0) = *samples.first()?;
    let t1 = samples.last()?.1;
    let offsets: Vec<[f64; 2]> = samples
        .iter()
        .map(|(p, _)| [p[0] - first[0], p[1] - first[1]])
        .collect();
    let points = simplify(&offsets);
    let length: f64 = points
        .windows(2)
        .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
        .sum();
    if points.len() < 2 || length < 0.05 {
        return None;
    }
    let speed = if t1 > t0 { length / (t1 - t0) } else { 1.0 };
    Some(PathDesc {
        points: points.iter().map(|p| (round(p[0]), round(p[1]))).collect(),
        speed: round(speed.clamp(0.05, 20.0)),
        wait: was.map_or(0.0, |w| w.wait),
        looped: was.is_some_and(|w| w.looped),
        run: was.is_none_or(|w| w.run),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_stroke_becomes_a_path() {
        // Вправо на метр за секунду, потом вверх на полметра за полсекунды, с дрожью.
        let mut s = Vec::new();
        for i in 0..=20 {
            let t = f64::from(i) * 0.05;
            let wobble = if i % 2 == 0 { 0.004 } else { -0.004 };
            s.push(([2.0 + t, 1.0 + wobble], t));
        }
        for i in 1..=10 {
            let t = f64::from(i) * 0.05;
            s.push(([3.0, 1.0 + t], 1.0 + t));
        }
        let p = path_of(&s, None).unwrap();
        let want = [(0.0, 0.0), (1.0, 0.0), (1.0, 0.5)];
        assert_eq!(p.points.len(), want.len(), "{p:?}");
        for (a, b) in p.points.iter().zip(want) {
            assert!(
                (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01,
                "{p:?}"
            );
        }
        assert!((p.speed - 1.0).abs() < 0.02, "{}", p.speed);
        assert!(p.run && !p.looped);
        // Прежние «по кругу» и «стоит» остаются.
        let was = PathDesc {
            points: vec![],
            speed: 3.0,
            wait: 0.5,
            looped: true,
            run: false,
        };
        let p = path_of(&s, Some(&was)).unwrap();
        assert!(p.looped && !p.run && p.wait == 0.5);
        // Щелчок на месте — не запись.
        assert_eq!(
            path_of(&[([0.0, 0.0], 0.0), ([0.01, 0.0], 0.2)], None),
            None
        );
        assert_eq!(path_of(&[], None), None);
    }
}
