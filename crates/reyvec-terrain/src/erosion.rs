//! Эрозия (10.23): дождь на карту высот, капли стекают по склонам и уносят землю, в
//! низинах роняют её. Так холмы из шума получают русла, овраги и пологие намытые долины.
//! Считается один раз при сборке мира: во время игры земля не размывается.
//!
//! Каждая капля падает в случайную точку и катится вниз по склону с разгоном и
//! инерцией. Сколько земли она может нести, зависит от её скорости, воды в ней и крутизны
//! (`ёмкость = сила · спуск · скорость · вода`): пока несёт меньше — подкапывает землю
//! кистью в несколько клеток вокруг себя, больше — роняет лишнее, на подъёме роняет всё.
//! Капля понемногу высыхает. Тысячи капель, идущих одними путями, прорезают русла, а
//! русла сливаются в долины (метод капель, H. Beyer, 2015). Сетка капель грубее карты
//! (клетка около метра), изменение высоты переносится на точки карты плавно.
//!
//! Сначала пробовали ту же воду, что у ручья 10.20 (трубы по клеткам): она режет землю
//! полосами вдоль сетки, капли идут в любую сторону и таких полос не дают.

use crate::HeightMap;
use serde::Deserialize;

/// Шагов капли (каждый — на клетку), потом она высыхает совсем.
const LIFE: u32 = 30;
/// Инерция капли: 0 — сразу по склону, 1 — прямо, не сворачивая.
const INERTIA: f32 = 0.05;
/// Ёмкость на единицу спуска, скорости и воды.
const CAPACITY: f32 = 1.0;
/// Самый малый спуск для ёмкости: на ровном капля тоже немного несёт.
const MIN_SLOPE: f32 = 0.01;
/// Какую долю лишнего роняет за шаг.
const DEPOSIT: f32 = 0.3;
/// Какую долю недобранного подкапывает за шаг.
const ERODE: f32 = 0.3;
/// Высыхание за шаг.
const EVAPORATE: f32 = 0.01;
/// Разгон под горку.
const GRAVITY: f32 = 4.0;
/// Радиус кисти подкопа, клеток.
const RADIUS: i32 = 2;
/// Намыто больше этого — точка красится песком, м.
const SAND_DEPTH: f32 = 0.5;

/// Эрозия в файле сцены (`terrain: (erosion: (...))`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErosionDesc {
    /// Капель на клетку: больше — глубже русла (1 — заметно, 3 — сильно).
    #[serde(default = "one")]
    pub rain: f32,
    /// Сила размыва: 1 — обычная, 2 — капля вдвое жаднее.
    #[serde(default = "one")]
    pub strength: f32,
    /// Число-зерно: где падают капли.
    #[serde(default)]
    pub seed: u32,
    /// Клетка, м (шаг карты × 1, 2, 3…; ближайшее).
    #[serde(default = "one")]
    pub cell: f32,
    /// Материал намытого (песок в низинах и у подножий); имя слоя земли.
    #[serde(default)]
    pub sand: Option<String>,
}

fn one() -> f32 {
    1.0
}

/// Что сделала эрозия.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ErosionStats {
    /// Клеток сетки и упавших капель.
    pub cells: usize,
    pub drops: usize,
    /// Сколько земли смыто (м³) и сколько намыто.
    pub removed: f32,
    pub added: f32,
    /// Самое глубокое размытие и самый высокий нанос, м.
    pub deepest: f32,
    pub highest: f32,
    /// Точек карты, покрашенных песком.
    pub sand_points: usize,
}

/// Простой повторяемый случайный ряд (xorshift).
struct Dice(u32);

impl Dice {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Сетка высот для капель.
struct Grid {
    nx: usize,
    nz: usize,
    h: Vec<f32>,
}

impl Grid {
    /// Высота и наклон (dh/dx, dh/dz) между клетками.
    fn sample(&self, x: f32, z: f32) -> (f32, [f32; 2]) {
        let (i, j) = (x.floor() as usize, z.floor() as usize);
        let (fx, fz) = (x - i as f32, z - j as f32);
        let k = j * self.nx + i;
        let (a, b) = (self.h[k], self.h[k + 1]);
        let (c, d) = (self.h[k + self.nx], self.h[k + self.nx + 1]);
        let gx = (b - a) * (1.0 - fz) + (d - c) * fz;
        let gz = (c - a) * (1.0 - fx) + (d - b) * fx;
        let y =
            a * (1.0 - fx) * (1.0 - fz) + b * fx * (1.0 - fz) + c * (1.0 - fx) * fz + d * fx * fz;
        (y, [gx, gz])
    }

    fn inside(&self, x: f32, z: f32) -> bool {
        x >= 0.0 && z >= 0.0 && x < (self.nx - 1) as f32 && z < (self.nz - 1) as f32
    }

    /// Положить `amount` в четыре угла клетки под (x, z).
    fn put(&mut self, x: f32, z: f32, amount: f32) {
        let (i, j) = (x.floor() as usize, z.floor() as usize);
        let (fx, fz) = (x - i as f32, z - j as f32);
        let k = j * self.nx + i;
        self.h[k] += amount * (1.0 - fx) * (1.0 - fz);
        self.h[k + 1] += amount * fx * (1.0 - fz);
        self.h[k + self.nx] += amount * (1.0 - fx) * fz;
        self.h[k + self.nx + 1] += amount * fx * fz;
    }

    /// Подкопать `amount` кистью вокруг (x, z); возвращает, сколько взято.
    fn dig(&mut self, x: f32, z: f32, amount: f32, brush: &[(i32, i32, f32)]) -> f32 {
        let (ci, cj) = (x.round() as i32, z.round() as i32);
        let mut sum = 0.0;
        for &(di, dj, w) in brush {
            let (i, j) = (ci + di, cj + dj);
            if i >= 0 && j >= 0 && (i as usize) < self.nx && (j as usize) < self.nz {
                sum += w;
            }
        }
        if sum <= 0.0 {
            return 0.0;
        }
        let mut took = 0.0;
        for &(di, dj, w) in brush {
            let (i, j) = (ci + di, cj + dj);
            if i >= 0 && j >= 0 && (i as usize) < self.nx && (j as usize) < self.nz {
                let k = j as usize * self.nx + i as usize;
                let t = amount * w / sum;
                self.h[k] -= t;
                took += t;
            }
        }
        took
    }
}

/// Размыть карту дождём. `sand` — слой, которым покрасить намытое; `sea` — уровень моря
/// (капля, дошедшая до воды, пропадает вместе с ношей: озёра не засыпает).
pub fn erode(
    map: &mut HeightMap,
    desc: &ErosionDesc,
    sand: Option<usize>,
    sea: Option<f32>,
) -> Result<ErosionStats, String> {
    if !(desc.rain.is_finite() && (0.0..=20.0).contains(&desc.rain)) {
        return Err("эрозия: капель на клетку от 0 до 20".into());
    }
    if !(desc.strength.is_finite() && desc.strength >= 0.0) {
        return Err("эрозия: сила не меньше 0".into());
    }
    let step = map.step();
    let every = (desc.cell / step).round().clamp(1.0, 16.0) as usize;
    let [pw, ph] = map.points();
    let (nx, nz) = ((pw - 1) / every + 1, (ph - 1) / every + 1);
    if nx < 3 || nz < 3 {
        return Err("эрозия: земля меньше трёх клеток".into());
    }
    let mut h: Vec<f32> = Vec::with_capacity(nx * nz);
    for j in 0..nz {
        for i in 0..nx {
            h.push(map.point((i * every) as isize, (j * every) as isize));
        }
    }
    let before = h.clone();
    // Капли считают в долях перепада высот всей карты: так одна и та же сила режет и
    // пологие холмы, и горы (крутизна на клетку — сотые доли, как у метода в оригинале).
    let (lo, hi) = h
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &y| {
            (a.min(y), b.max(y))
        });
    let range = (hi - lo).max(1e-3);
    for y in &mut h {
        *y = (*y - lo) / range;
    }
    let sea = sea.map(|s| (s - lo) / range);
    let mut grid = Grid { nx, nz, h };
    // Кисть: веса падают к краю круга.
    let mut brush = Vec::new();
    for dj in -RADIUS..=RADIUS {
        for di in -RADIUS..=RADIUS {
            let d = ((di * di + dj * dj) as f32).sqrt();
            if d < RADIUS as f32 {
                brush.push((di, dj, 1.0 - d / RADIUS as f32));
            }
        }
    }
    let cell = every as f32 * step;
    let drops = (desc.rain * (nx * nz) as f32) as usize;
    let mut dice = Dice(
        desc.seed
            .wrapping_mul(747_796_405)
            .wrapping_add(2_891_336_453)
            | 1,
    );
    for _ in 0..drops {
        let mut x = dice.next() * (nx - 1) as f32;
        let mut z = dice.next() * (nz - 1) as f32;
        let mut dir = [0.0f32; 2];
        let (mut speed, mut water, mut load) = (1.0f32, 1.0f32, 0.0f32);
        for _ in 0..LIFE {
            if !grid.inside(x, z) {
                break;
            }
            let (y, g) = grid.sample(x, z);
            if sea.is_some_and(|s| y < s) {
                break;
            }
            dir = [
                dir[0] * INERTIA - g[0] * (1.0 - INERTIA),
                dir[1] * INERTIA - g[1] * (1.0 - INERTIA),
            ];
            let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
            if len < 1e-6 {
                let a = dice.next() * std::f32::consts::TAU;
                dir = [a.cos(), a.sin()];
            } else {
                dir = [dir[0] / len, dir[1] / len];
            }
            let (nxp, nzp) = (x + dir[0], z + dir[1]);
            if !grid.inside(nxp, nzp) {
                break;
            }
            let (ny, _) = grid.sample(nxp, nzp);
            let dh = ny - y;
            let can = (-dh).max(MIN_SLOPE) * speed * water * CAPACITY * desc.strength;
            if load > can || dh > 0.0 {
                let drop = if dh > 0.0 {
                    load.min(dh)
                } else {
                    (load - can) * DEPOSIT
                };
                load -= drop;
                grid.put(x, z, drop);
            } else {
                let want = ((can - load) * ERODE).min(-dh);
                load += grid.dig(x, z, want, &brush);
            }
            speed = (speed * speed - dh * GRAVITY).max(0.0).sqrt();
            water *= 1.0 - EVAPORATE;
            x = nxp;
            z = nzp;
        }
        // Высохшая капля роняет ношу на месте (у края и у воды — уносит её).
        if grid.inside(x, z) && !sea.is_some_and(|s| grid.sample(x, z).0 < s) {
            grid.put(x, z, load);
        }
    }
    let delta: Vec<f32> = grid
        .h
        .iter()
        .zip(&before)
        .map(|(a, b)| lo + a * range - b)
        .collect();
    // Лёгкое сглаживание крестом: капли оставляют крапины по клетке, на земле они рябят.
    let delta: Vec<f32> = (0..nx * nz)
        .map(|k| {
            let (i, j) = (k % nx, k / nx);
            let mut sum = 4.0 * delta[k];
            let mut w = 4.0;
            for (di, dj) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (a, b) = (i as i32 + di, j as i32 + dj);
                if a >= 0 && b >= 0 && (a as usize) < nx && (b as usize) < nz {
                    sum += delta[b as usize * nx + a as usize];
                    w += 1.0;
                }
            }
            sum / w
        })
        .collect();
    let mut stats = ErosionStats {
        cells: nx * nz,
        drops,
        ..Default::default()
    };
    let area = cell * cell;
    for &d in &delta {
        if d < 0.0 {
            stats.removed -= d * area;
            stats.deepest = stats.deepest.max(-d);
        } else {
            stats.added += d * area;
            stats.highest = stats.highest.max(d);
        }
    }
    // Изменение — на точки карты, между клетками плавно.
    let at = |i: usize, j: usize| delta[j.min(nz - 1) * nx + i.min(nx - 1)];
    for gj in 0..ph {
        for gi in 0..pw {
            let (i, j) = (gi / every, gj / every);
            let (fx, fz) = (
                (gi % every) as f32 / every as f32,
                (gj % every) as f32 / every as f32,
            );
            let a = at(i, j) * (1.0 - fx) + at(i + 1, j) * fx;
            let b = at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx;
            let d = a * (1.0 - fz) + b * fz;
            if d != 0.0 {
                let y = map.point(gi as isize, gj as isize);
                map.set_point(gi, gj, y + d);
            }
            if let Some(layer) = sand
                && d > SAND_DEPTH
            {
                map.set_layer(gi, gj, Some(layer));
                stats.sand_points += 1;
            }
        }
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeightDesc, LayerRule};

    fn hill() -> HeightMap {
        // Конус: вершина 20 м посередине, склоны вниз до 0 у края, с мелкой рябью.
        let d: HeightDesc =
            ron::from_str("(chunks: (2, 2), step: 0.5, shape: Flat(height: 0.0))").unwrap();
        let mut m = HeightMap::new(&d, vec![LayerRule::default(); 2]).unwrap();
        let [w, h] = m.points();
        for j in 0..h {
            for i in 0..w {
                let [x, z] = m.point_xz(i, j);
                let r = (x * x + z * z).sqrt();
                let ripple = 0.3 * (x * 0.7).sin() * (z * 0.9).cos();
                m.set_point(i, j, (20.0 - 0.4 * r).max(0.0) + ripple);
            }
        }
        m.take_dirty();
        m
    }

    fn desc(rain: f32) -> ErosionDesc {
        ErosionDesc {
            rain,
            strength: 1.0,
            seed: 1,
            cell: 1.0,
            sand: None,
        }
    }

    #[test]
    fn rain_cuts_the_slopes_and_drops_the_soil_at_the_foot() {
        let mut m = hill();
        let start = m.clone();
        let stats = erode(&mut m, &desc(2.0), Some(1), None).unwrap();
        assert!(stats.removed > 1.0, "{stats:?}");
        assert!(stats.deepest > 0.05, "{stats:?}");
        // Земля не берётся из ниоткуда: намыто не больше смытого (часть ушла за край).
        assert!(stats.added <= stats.removed * 1.05 + 0.1, "{stats:?}");
        // Склон (на полпути) стал ниже, подножие — выше.
        let ring = |map: &HeightMap, r: f32| -> f32 {
            (0..64)
                .map(|a| {
                    let t = a as f32 / 64.0 * std::f32::consts::TAU;
                    map.height(r * t.cos(), r * t.sin())
                })
                .sum::<f32>()
                / 64.0
        };
        assert!(ring(&m, 25.0) < ring(&start, 25.0), "склон ниже");
        assert!(ring(&m, 52.0) > ring(&start, 52.0), "подножие выше");
        assert!(stats.sand_points > 0, "{stats:?}");
        // Правка пометила куски: рисование перестроит их.
        assert!(!m.take_dirty().is_empty());
    }

    #[test]
    fn the_same_rain_gives_the_same_land_and_bad_values_fail() {
        let (mut a, mut b) = (hill(), hill());
        erode(&mut a, &desc(0.5), None, None).unwrap();
        erode(&mut b, &desc(0.5), None, None).unwrap();
        assert_eq!(a, b);
        let mut bad = desc(1.0);
        bad.rain = -1.0;
        assert!(erode(&mut a, &bad, None, None).is_err());
        // Без дождя ничего не меняется.
        let mut c = hill();
        let mut dry = desc(1.0);
        dry.rain = 0.0;
        erode(&mut c, &dry, None, None).unwrap();
        assert_eq!(c.point(10, 10), hill().point(10, 10));
    }
}
