//! Запись движения мышью (Ил.8): вместо чисел пути — провести предмет мышью.
//!
//! В карточке «Путь» кнопка «Записать мышью»: дальше в сцене ведут мышью с зажатой
//! кнопкой, отпустили — точки пути и скорость взяты из записи. Это обычная деталь «Путь»
//! (`path`): правится в карточке, едет от провода «поехать».

use reyvec_scene::PathDesc;

use crate::editor::geom::Xform;

/// Ближе этого (единиц сцены) к прямой между соседями точка лишняя.
const KEEP: f64 = 0.02;
/// Мышь не уходила дальше этого от места…
const STILL: f64 = 0.012;
/// …хотя бы столько секунд — там пауза (Ил.8б).
const STOP: f64 = 0.3;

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

/// Где мышь стояла: (с какого замера, по какой, сколько секунд).
fn stands(samples: &[([f64; 2], f64)]) -> Vec<(usize, usize, f64)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        let (at, t) = samples[i];
        let mut j = i;
        while j + 1 < samples.len() && {
            let q = samples[j + 1].0;
            (q[0] - at[0]).hypot(q[1] - at[1]) <= STILL
        } {
            j += 1;
        }
        let long = samples[j].1 - t;
        if long >= STOP {
            out.push((i, j, long));
        }
        i = j + 1;
    }
    out
}

/// Путь из записи: сдвиги от первой точки, скорость — как вели мышь (без пауз), паузы —
/// где мышь стояла (`stops`, Ил.8б; в начале и в конце записи стоянка не считается).
/// Прочее (по кругу, стоять на каждой, едет ли с начала) — из прежнего пути `was`.
/// `None` — мышь почти не двигали.
pub(crate) fn path_of(samples: &[([f64; 2], f64)], was: Option<&PathDesc>) -> Option<PathDesc> {
    let (first, t0) = *samples.first()?;
    let t1 = samples.last()?.1;
    let last = samples.len() - 1;
    let stood = stands(samples);
    // Стоянку сжать в один замер; в середине — опорная точка с паузой.
    let mut offsets: Vec<[f64; 2]> = Vec::new();
    let mut anchors: Vec<(usize, f64)> = vec![(0, 0.0)];
    let mut k = 0;
    while k < samples.len() {
        let p = samples[k].0;
        offsets.push([p[0] - first[0], p[1] - first[1]]);
        match stood.iter().find(|s| s.0 == k) {
            Some(&(_, to, long)) => {
                if k != 0 && to != last {
                    anchors.push((offsets.len() - 1, long));
                }
                k = to + 1;
            }
            None => k += 1,
        }
    }
    let end = offsets.len() - 1;
    if anchors.last().is_some_and(|a| a.0 != end) {
        anchors.push((end, 0.0));
    }
    let mut points: Vec<[f64; 2]> = vec![offsets[0]];
    let mut stops: Vec<f64> = vec![0.0];
    for w in anchors.windows(2) {
        let part = simplify(&offsets[w[0].0..=w[1].0]);
        stops.extend(std::iter::repeat_n(0.0, part.len() - 2));
        stops.push(w[1].1);
        points.extend(&part[1..]);
    }
    while stops.last() == Some(&0.0) {
        stops.pop();
    }
    let still: f64 = stood.iter().map(|s| s.2).sum();
    let length: f64 = points
        .windows(2)
        .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
        .sum();
    if points.len() < 2 || length < 0.05 {
        return None;
    }
    let moving = t1 - t0 - still;
    let speed = if moving > 0.0 { length / moving } else { 1.0 };
    Some(PathDesc {
        points: points.iter().map(|p| (round(p[0]), round(p[1]))).collect(),
        speed: round(speed.clamp(0.05, 20.0)),
        wait: was.map_or(0.0, |w| w.wait),
        looped: was.is_some_and(|w| w.looped),
        run: was.is_none_or(|w| w.run),
        stops: stops.into_iter().map(round).collect(),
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
            stops: vec![],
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

    /// Мышь постояла на углу — там пауза; стоянки в начале и в конце не в счёт, и
    /// скорость считается без пауз.
    #[test]
    fn standing_still_while_recording_makes_a_stop() {
        let mut s = Vec::new();
        let mut t = 0.0;
        let mut put = |p: [f64; 2], dt: f64| {
            t += dt;
            s.push((p, t));
        };
        for _ in 0..10 {
            put([0.0, 0.0], 0.05); // постоял перед началом
        }
        for i in 1..=20 {
            put([f64::from(i) * 0.05, 0.0], 0.05); // метр вправо за секунду
        }
        for i in 0..16 {
            let jitter = if i % 2 == 0 { 0.003 } else { -0.003 };
            put([1.0, jitter], 0.05); // стоит 0,8 с, рука дрожит
        }
        for i in 1..=10 {
            put([1.0, f64::from(i) * 0.05], 0.05); // полметра вверх за полсекунды
        }
        for _ in 0..10 {
            put([1.0, 0.5], 0.05); // постоял перед тем, как отпустить
        }
        let p = path_of(&s, None).unwrap();
        assert_eq!(p.points.len(), 3, "{p:?}");
        assert!((p.points[1].0 - 1.0).abs() < 0.02, "{p:?}");
        assert_eq!(p.stops.len(), 2, "{p:?}");
        assert!(
            p.stops[0] == 0.0 && (p.stops[1] - 0.75).abs() < 0.06,
            "{p:?}"
        );
        assert!((p.speed - 1.0).abs() < 0.08, "{}", p.speed);
        // Без стоянок пауз нет.
        let plain = path_of(&s[10..30], None).unwrap();
        assert!(plain.stops.is_empty(), "{plain:?}");
    }
}
