//! Вырезы в земле картой высот (10.18): пещеры, гроты, туннели и арки. Карта высот
//! хранит одну высоту на точку и сама навес сделать не может; вырез — простая форма
//! расстояния (шар, труба, коробка), внутри которой земли нет. Земля в точке — если
//! точка ниже карты высот и не внутри ни одного выреза.
//!
//! Лучи (`rays.rs`, шейдер `include/terrain.slang`) находят точку карты высот, и если
//! она внутри выреза, идут по пустоте выреза до его стенки: стенка под картой высот —
//! попадание (нормаль — от стенки внутрь пустоты), над ней — луч вышел на воздух и
//! ищет землю дальше. Физика строит кусок с вырезом сеткой (`HeightMap::cut_mesh`).

use serde::Deserialize;

/// Форма выреза.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Cut {
    /// Шар: грот, яма под склоном.
    Ball { at: [f32; 3], radius: f32 },
    /// Труба между двумя точками с круглыми концами: туннель, арка сквозь гребень.
    Tube {
        from: [f32; 3],
        to: [f32; 3],
        radius: f32,
    },
    /// Коробка вдоль осей (половины размеров) со скруглением `round`: навес над нишей,
    /// ровная комната.
    Box {
        at: [f32; 3],
        half: [f32; 3],
        #[serde(default)]
        round: f32,
    },
}

/// Больше вырезов земля не держит (каждый проверяется на каждом шаге луча в пустоте).
pub const MAX_CUTS: usize = 32;

/// Слов на вырез в разделе лучей: вид, точка a, точка b, радиус.
pub const CUT_WORDS: usize = 8;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

impl Cut {
    /// Расстояние до стенки выреза: внутри (пусто) — меньше нуля.
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        match *self {
            Cut::Ball { at, radius } => len(sub(p, at)) - radius,
            Cut::Tube { from, to, radius } => {
                let (pa, ba) = (sub(p, from), sub(to, from));
                let h = (dot(pa, ba) / dot(ba, ba).max(1e-12)).clamp(0.0, 1.0);
                len(sub(pa, ba.map(|v| v * h))) - radius
            }
            Cut::Box { at, half, round } => {
                let r = round.clamp(0.0, half[0].min(half[1]).min(half[2]));
                let q = [0, 1, 2].map(|k| (p[k] - at[k]).abs() - (half[k] - r));
                let out = len(q.map(|v| v.max(0.0)));
                out + q[0].max(q[1]).max(q[2]).min(0.0) - r
            }
        }
    }

    /// Коробка, в которой лежит вырез: наименьший и наибольший угол.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match *self {
            Cut::Ball { at, radius } => (at.map(|v| v - radius), at.map(|v| v + radius)),
            Cut::Tube { from, to, radius } => (
                [0, 1, 2].map(|k| from[k].min(to[k]) - radius),
                [0, 1, 2].map(|k| from[k].max(to[k]) + radius),
            ),
            Cut::Box { at, half, .. } => (
                [0, 1, 2].map(|k| at[k] - half[k]),
                [0, 1, 2].map(|k| at[k] + half[k]),
            ),
        }
    }

    /// Числа годятся: всё конечно, размеры больше нуля.
    pub fn is_valid(&self) -> bool {
        let ok = |v: &[f32]| v.iter().all(|x| x.is_finite());
        match self {
            Cut::Ball { at, radius } => ok(at) && *radius > 0.0,
            Cut::Tube { from, to, radius } => ok(from) && ok(to) && *radius > 0.0,
            Cut::Box { at, half, round } => {
                ok(at) && half.iter().all(|h| *h > 0.0 && h.is_finite()) && round.is_finite()
            }
        }
    }

    /// Слова для шейдера: вид (0 шар, 1 труба, 2 коробка), a, b, радиус.
    pub(crate) fn words(&self) -> [u32; CUT_WORDS] {
        let (kind, a, b, r) = match *self {
            Cut::Ball { at, radius } => (0, at, [0.0; 3], radius),
            Cut::Tube { from, to, radius } => (1, from, to, radius),
            Cut::Box { at, half, round } => (2, at, half, round),
        };
        [
            kind,
            a[0].to_bits(),
            a[1].to_bits(),
            a[2].to_bits(),
            b[0].to_bits(),
            b[1].to_bits(),
            b[2].to_bits(),
            r.to_bits(),
        ]
    }
}

/// Расстояние до ближней стенки вырезов (внутри любого — меньше нуля; вырезов нет —
/// бесконечность).
pub fn cuts_distance(cuts: &[Cut], p: [f32; 3]) -> f32 {
    cuts.iter()
        .map(|c| c.distance(p))
        .fold(f32::INFINITY, f32::min)
}

/// Кусок земли с вырезами для физики: ячейки карты высот, которые убрать (вход в
/// пещеру: точка поверхности в пустоте), строками по z, как у
/// [`HeightMap::chunk_field`]; и сетка стенок вырезов (и поверхности у входа) в мире.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChunkCuts {
    pub holes: Vec<bool>,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// Больше узлов на вырез в куске сетка не берёт (шаг растёт).
const MESH_NODES: usize = 1 << 21;

impl crate::HeightMap {
    /// Вырезы куска (cx, cz) для физики (10.18); `None` — вырезы кусок не задевают.
    /// Пещера под целой поверхностью — только стенки: поверхность над ней остаётся
    /// картой высот. Стенки — сетка Surface Nets (Gibson, 1998) с шагом в полшага карты.
    pub fn chunk_cuts(&self, cx: usize, cz: usize) -> Option<ChunkCuts> {
        let (_, [nx, nz], center, size) = self.chunk_field(cx, cz);
        let x0 = [center[0] - size[0] * 0.5, center[1] - size[1] * 0.5];
        let x1 = [x0[0] + size[0], x0[1] + size[1]];
        let touching: Vec<Cut> = self
            .cuts()
            .iter()
            .copied()
            .filter(|c| {
                let (lo, hi) = c.bounds();
                lo[0] <= x1[0] && hi[0] >= x0[0] && lo[2] <= x1[1] && hi[2] >= x0[1]
            })
            .collect();
        if touching.is_empty() || nx < 2 || nz < 2 {
            return None;
        }
        let cuts = self.cuts();
        let step = self.step();
        let mut out = ChunkCuts {
            holes: vec![false; (nx - 1) * (nz - 1)],
            ..ChunkCuts::default()
        };
        // Вход: у ячейки угол поверхности в пустоте.
        let inside = |x: f32, z: f32| cuts_distance(cuts, [x, self.height(x, z), z]) < 0.0;
        for j in 0..nz - 1 {
            for i in 0..nx - 1 {
                let (x, z) = (x0[0] + i as f32 * step, x0[1] + j as f32 * step);
                out.holes[j * (nx - 1) + i] = inside(x, z)
                    || inside(x + step, z)
                    || inside(x, z + step)
                    || inside(x + step, z + step);
            }
        }
        let hole_at = |x: f32, z: f32| {
            let i = ((x - x0[0]) / step).floor();
            let j = ((z - x0[1]) / step).floor();
            i >= 0.0
                && j >= 0.0
                && (i as usize) < nx - 1
                && (j as usize) < nz - 1
                && out.holes[j as usize * (nx - 1) + i as usize]
        };
        // Воздух — больше нуля: над картой высот или в вырезе.
        let air = |p: [f32; 3]| (p[1] - self.height(p[0], p[2])).max(-cuts_distance(cuts, p));
        let mut faces: Vec<[[f32; 3]; 4]> = Vec::new();
        for c in &touching {
            let (lo, hi) = c.bounds();
            let mut v = step * 0.5;
            let lo = [lo[0].max(x0[0]), lo[1], lo[2].max(x0[1])];
            let hi = [hi[0].min(x1[0]), hi[1] + step, hi[2].min(x1[1])];
            let count =
                |v: f32| [0, 1, 2].map(|k| (((hi[k] - lo[k]) / v).ceil() as usize).max(1) + 3);
            while {
                let n = count(v);
                n[0] * n[1] * n[2] > MESH_NODES
            } {
                v *= 2.0;
            }
            let n = count(v);
            let origin = [lo[0] - v, lo[1] - v, lo[2] - v];
            let node = |x: usize, y: usize, z: usize| {
                [
                    origin[0] + x as f32 * v,
                    origin[1] + y as f32 * v,
                    origin[2] + z as f32 * v,
                ]
            };
            let idx = |x: usize, y: usize, z: usize| x + n[0] * (y + n[1] * z);
            let mut values = vec![0.0f32; n[0] * n[1] * n[2]];
            for z in 0..n[2] {
                for y in 0..n[1] {
                    for x in 0..n[0] {
                        values[idx(x, y, z)] = air(node(x, y, z));
                    }
                }
            }
            // Вершина клетки — середина точек, где рёбра клетки пересекают стенку.
            let mut vert: Vec<Option<[f32; 3]>> = vec![None; (n[0] - 1) * (n[1] - 1) * (n[2] - 1)];
            let cidx = |x: usize, y: usize, z: usize| x + (n[0] - 1) * (y + (n[1] - 1) * z);
            const EDGES: [([usize; 3], [usize; 3]); 12] = [
                ([0, 0, 0], [1, 0, 0]),
                ([0, 1, 0], [1, 1, 0]),
                ([0, 0, 1], [1, 0, 1]),
                ([0, 1, 1], [1, 1, 1]),
                ([0, 0, 0], [0, 1, 0]),
                ([1, 0, 0], [1, 1, 0]),
                ([0, 0, 1], [0, 1, 1]),
                ([1, 0, 1], [1, 1, 1]),
                ([0, 0, 0], [0, 0, 1]),
                ([1, 0, 0], [1, 0, 1]),
                ([0, 1, 0], [0, 1, 1]),
                ([1, 1, 0], [1, 1, 1]),
            ];
            for z in 0..n[2] - 1 {
                for y in 0..n[1] - 1 {
                    for x in 0..n[0] - 1 {
                        let (mut sum, mut k) = ([0.0f32; 3], 0.0f32);
                        for (a, b) in EDGES {
                            let pa = [x + a[0], y + a[1], z + a[2]];
                            let pb = [x + b[0], y + b[1], z + b[2]];
                            let (va, vb) = (
                                values[idx(pa[0], pa[1], pa[2])],
                                values[idx(pb[0], pb[1], pb[2])],
                            );
                            if (va > 0.0) != (vb > 0.0) {
                                let t = (va / (va - vb)).clamp(0.0, 1.0);
                                let (qa, qb) =
                                    (node(pa[0], pa[1], pa[2]), node(pb[0], pb[1], pb[2]));
                                for d in 0..3 {
                                    sum[d] += qa[d] + (qb[d] - qa[d]) * t;
                                }
                                k += 1.0;
                            }
                        }
                        if k > 0.0 {
                            vert[cidx(x, y, z)] = Some(sum.map(|s| s / k));
                        }
                    }
                }
            }
            // Ребро узлов со сменой знака — четырёхугольник из вершин четырёх клеток
            // вокруг него.
            for z in 1..n[2] - 1 {
                for y in 1..n[1] - 1 {
                    for x in 1..n[0] - 1 {
                        let here = values[idx(x, y, z)];
                        for axis in 0..3 {
                            let (a, b, c) = match axis {
                                0 => (idx(x + 1, y, z), [0usize, 1, 2], [x, y, z]),
                                1 => (idx(x, y + 1, z), [1, 2, 0], [x, y, z]),
                                _ => (idx(x, y, z + 1), [2, 0, 1], [x, y, z]),
                            };
                            let next_ok = match axis {
                                0 => x + 1 < n[0],
                                1 => y + 1 < n[1],
                                _ => z + 1 < n[2],
                            };
                            if !next_ok || (here > 0.0) == (values[a] > 0.0) {
                                continue;
                            }
                            // Клетки вокруг ребра: сдвиги −1/0 по двум другим осям.
                            let (u, w) = (b[1], b[2]);
                            let cell = |du: usize, dw: usize| {
                                let mut q = c;
                                q[u] -= du;
                                q[w] -= dw;
                                if q[0] >= n[0] - 1 || q[1] >= n[1] - 1 || q[2] >= n[2] - 1 {
                                    return None;
                                }
                                vert[cidx(q[0], q[1], q[2])]
                            };
                            let quad = [cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)];
                            let Some(mut quad) = quad.into_iter().collect::<Option<Vec<_>>>()
                            else {
                                continue;
                            };
                            if here > 0.0 {
                                quad.reverse();
                            }
                            let mid =
                                [0, 1, 2].map(|d| quad.iter().map(|q| q[d]).sum::<f32>() * 0.25);
                            // Только стенки вырезов и поверхность у входов: остальное —
                            // карта высот.
                            if cuts_distance(cuts, mid) < 1.5 * v || hole_at(mid[0], mid[2]) {
                                faces.push([quad[0], quad[1], quad[2], quad[3]]);
                            }
                        }
                    }
                }
            }
        }
        for f in faces {
            let base = out.vertices.len() as u32;
            out.vertices.extend(f);
            out.triangles.push([base, base + 1, base + 2]);
            out.triangles.push([base, base + 2, base + 3]);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_measure_distance_and_bounds() {
        let ball = Cut::Ball {
            at: [1.0, 2.0, 3.0],
            radius: 2.0,
        };
        assert_eq!(ball.distance([1.0, 2.0, 3.0]), -2.0);
        assert_eq!(ball.distance([4.0, 2.0, 3.0]), 1.0);
        let tube = Cut::Tube {
            from: [0.0, 0.0, 0.0],
            to: [10.0, 0.0, 0.0],
            radius: 1.5,
        };
        assert_eq!(tube.distance([5.0, 0.0, 0.0]), -1.5);
        assert_eq!(tube.distance([5.0, 3.5, 0.0]), 2.0);
        assert_eq!(tube.distance([-2.0, 0.0, 0.0]), 0.5, "круглый конец");
        assert_eq!(tube.bounds(), ([-1.5, -1.5, -1.5], [11.5, 1.5, 1.5]));
        let b = Cut::Box {
            at: [0.0; 3],
            half: [2.0, 1.0, 3.0],
            round: 0.0,
        };
        assert_eq!(b.distance([0.0; 3]), -1.0);
        assert_eq!(b.distance([0.0, 3.0, 0.0]), 2.0);
        assert!((b.distance([3.0, 2.0, 0.0]) - 2f32.sqrt()).abs() < 1e-6);
        assert_eq!(cuts_distance(&[ball, tube], [5.0, 0.0, 0.0]), -1.5);
        assert_eq!(cuts_distance(&[], [5.0, 0.0, 0.0]), f32::INFINITY);
    }
}
