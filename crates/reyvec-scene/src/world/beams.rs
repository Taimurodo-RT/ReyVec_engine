//! Лучи, зеркала и линзы (Жн.19). Луч (`beam`) идёт из места предмета вдоль его оси x.
//! Каждый шаг мира он прокладывается заново: ближайшее, во что он упрётся, — стена
//! (твёрдое уровня, дверь, тело) или фигура с тенью — конец; зеркало (`mirror`, отрезок
//! вдоль оси x своего предмета) — отражение, как от зеркала с обеих сторон; линза
//! (`lens`) — луч проходит насквозь и поворачивается на её `bend`. Куски пути становятся
//! светящимися трубками (`SceneLight` с `a ≠ b`): их рисует кадр, и их же видит датчик
//! света (`lit.rs`), как любую лампу. Повернул зеркало «Местом» с `turn` — луч пошёл
//! по-другому со следующего шага.

use super::*;
use reyvec_frame::{LightKind, SceneLight};

/// Луч на предмете: линейный цвет с яркостью, длина пути и ширина свечения.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Beam {
    pub(super) color: [f32; 3],
    pub(super) reach: f64,
    pub(super) glow: f32,
}

/// Зеркало: половина длины отрезка.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Mirror {
    pub(super) half: f64,
}

/// Линза: половина длины и поворот луча (радианы).
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Lens {
    pub(super) half: f64,
    pub(super) bend: f64,
}

/// Свет лучей этого шага: светящиеся трубки по их пути.
#[derive(Resource, Default, Clone, Debug)]
pub(crate) struct BeamLights(pub(crate) Vec<SceneLight>);

/// Сколько раз луч может отразиться или преломиться.
const BOUNCES: usize = 24;

/// Отрезок, о который луч отражается или сквозь который поворачивается.
#[derive(Clone, Copy)]
struct Face {
    a: [f64; 2],
    b: [f64; 2],
    /// `None` — зеркало, иначе поворот линзы.
    bend: Option<f64>,
}

/// Где луч `p + t·d` пересекает отрезок `a…b`: `t` (и только если `t > 1e-6`).
fn cross(p: [f64; 2], d: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<f64> {
    let e = [b[0] - a[0], b[1] - a[1]];
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let w = [a[0] - p[0], a[1] - p[1]];
    let t = (w[0] * e[1] - w[1] * e[0]) / den;
    let s = (w[0] * d[1] - w[1] * d[0]) / den;
    (t > 1e-6 && (0.0..=1.0).contains(&s)).then_some(t)
}

/// Отражение направления `d` от отрезка с направлением `e`.
fn reflect(d: [f64; 2], e: [f64; 2]) -> [f64; 2] {
    let len = e[0].hypot(e[1]).max(1e-12);
    let n = [-e[1] / len, e[0] / len];
    let k = 2.0 * (d[0] * n[0] + d[1] * n[1]);
    [d[0] - k * n[0], d[1] - k * n[1]]
}

fn turn(d: [f64; 2], a: f64) -> [f64; 2] {
    let (s, c) = a.sin_cos();
    [d[0] * c - d[1] * s, d[0] * s + d[1] * c]
}

/// Путь одного луча: куски от точки до точки. `wall` — до стены (или `None`),
/// `caster` — до фигуры с тенью.
fn path(
    from: [f64; 2],
    dir: [f64; 2],
    reach: f64,
    faces: &[Face],
    wall: &dyn Fn([f64; 2], [f64; 2], f64) -> Option<f64>,
) -> Vec<[[f64; 2]; 2]> {
    let mut out = Vec::new();
    let (mut p, mut d, mut left) = (from, dir, reach);
    let mut last: Option<usize> = None;
    for _ in 0..=BOUNCES {
        if left <= 1e-6 {
            break;
        }
        let mut best: Option<(f64, Option<usize>)> = wall(p, d, left).map(|t| (t, None));
        for (i, f) in faces.iter().enumerate() {
            if Some(i) == last {
                continue;
            }
            if let Some(t) = cross(p, d, f.a, f.b)
                && t < left
                && best.is_none_or(|(b, _)| t < b)
            {
                best = Some((t, Some(i)));
            }
        }
        let (t, face) = best.unwrap_or((left, None));
        let q = [p[0] + d[0] * t, p[1] + d[1] * t];
        out.push([p, q]);
        let Some(i) = face else {
            break;
        };
        let f = faces[i];
        d = match f.bend {
            None => reflect(d, [f.b[0] - f.a[0], f.b[1] - f.a[1]]),
            Some(a) => turn(d, a),
        };
        p = q;
        left -= t;
        last = Some(i);
    }
    out
}

/// Проложить все лучи мира заново.
pub(super) fn trace(world: &mut World) {
    let mut q = world.query::<(&Beam, &GlobalPlacement)>();
    let beams: Vec<(Beam, [f64; 2], [f64; 2])> = q
        .iter(world)
        .filter(|(_, g)| !g.hidden)
        .map(|(b, g)| {
            let c = g.affine.as_coeffs();
            let len = c[0].hypot(c[1]).max(1e-12);
            (*b, [c[4], c[5]], [c[0] / len, c[1] / len])
        })
        .collect();
    if beams.is_empty() {
        if world
            .get_resource::<BeamLights>()
            .is_some_and(|b| !b.0.is_empty())
        {
            world.insert_resource(BeamLights::default());
        }
        return;
    }
    let mut faces = Vec::new();
    let mut q = world.query::<(&Mirror, &GlobalPlacement)>();
    for (m, g) in q.iter(world).filter(|(_, g)| !g.hidden) {
        let a = g.affine * reyvec_vector::Point::new(-m.half, 0.0);
        let b = g.affine * reyvec_vector::Point::new(m.half, 0.0);
        faces.push(Face {
            a: [a.x, a.y],
            b: [b.x, b.y],
            bend: None,
        });
    }
    let mut q = world.query::<(&Lens, &GlobalPlacement)>();
    for (l, g) in q.iter(world).filter(|(_, g)| !g.hidden) {
        let a = g.affine * reyvec_vector::Point::new(-l.half, 0.0);
        let b = g.affine * reyvec_vector::Point::new(l.half, 0.0);
        faces.push(Face {
            a: [a.x, a.y],
            b: [b.x, b.y],
            bend: Some(l.bend),
        });
    }
    let mut space = Space::default();
    space.extend(world.resource::<Solids>().2.iter().cloned());
    space.extend(world.resource::<PhysicsRes>().surfaces.iter().cloned());
    let probe = super::lit::LightProbe::of(world);
    let wall = |p: [f64; 2], d: [f64; 2], max: f64| {
        let w = space.ray(p, d, max).map(|(t, _)| t);
        let c = probe.first_caster(p, d, w.unwrap_or(max));
        c.or(w)
    };
    let mut lights = Vec::new();
    for (b, from, dir) in beams {
        for [a, e] in path(from, dir, b.reach, &faces, &wall) {
            lights.push(SceneLight {
                kind: LightKind::Local,
                a: [a[0] as f32, a[1] as f32],
                b: [e[0] as f32, e[1] as f32],
                color: b.color,
                reach: b.glow,
                softness: 0.02,
            });
        }
    }
    world.insert_resource(BeamLights(lights));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: [f64; 2], _: [f64; 2], _: f64) -> Option<f64> {
        None
    }

    /// Зеркало «/» поворачивает луч вправо — вверх; линза — на свой угол.
    #[test]
    fn mirror_reflects_and_lens_bends() {
        let mirror = Face {
            a: [0.9, -0.1],
            b: [1.1, 0.1],
            bend: None,
        };
        let p = path([0.0, 0.0], [1.0, 0.0], 3.0, &[mirror], &none);
        assert_eq!(p.len(), 2, "{p:?}");
        let [a, b] = p[1];
        assert!((a[0] - 1.0).abs() < 1e-9 && a[1].abs() < 1e-9, "{a:?}");
        assert!(
            (b[0] - 1.0).abs() < 1e-9 && (b[1] - 2.0).abs() < 1e-9,
            "вверх: {b:?}"
        );
        let lens = Face {
            a: [1.0, -0.2],
            b: [1.0, 0.2],
            bend: Some(90f64.to_radians()),
        };
        let p = path([0.0, 0.0], [1.0, 0.0], 2.0, &[lens], &none);
        let [_, b] = p[1];
        assert!(
            (b[0] - 1.0).abs() < 1e-9 && (b[1] - 1.0).abs() < 1e-9,
            "вверх: {b:?}"
        );
    }

    /// Стена обрывает луч, мимо отрезка луч идёт дальше.
    #[test]
    fn a_wall_stops_the_beam() {
        let wall = |p: [f64; 2], d: [f64; 2], max: f64| {
            (d[0] > 0.0 && p[0] < 0.5)
                .then_some(0.5 - p[0])
                .filter(|t| *t < max)
        };
        let off = Face {
            a: [1.0, 0.5],
            b: [1.0, 0.9],
            bend: None,
        };
        let p = path([0.0, 0.0], [1.0, 0.0], 3.0, &[off], &wall);
        assert_eq!(p, vec![[[0.0, 0.0], [0.5, 0.0]]]);
    }
}
