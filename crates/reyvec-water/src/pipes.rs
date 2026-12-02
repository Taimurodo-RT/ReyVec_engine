//! Высотное поле 3D (способ 4), модель «виртуальных труб» (Mei, Decaudin, Hu, 2007):
//! в клетке высота дна и толщина воды, между соседями — трубы. Поток в трубе ускоряется
//! разницей уровней воды (`дно + вода`) и не может унести больше, чем в клетке есть.
//! Сечение трубы — клетка на толщину воды (у Mei — постоянное): так скорость волны
//! правильная, `√(g·h)`, при любом размере клетки.
//! Объём сохраняется точно: что ушло из клетки, пришло в соседнюю.
//!
//! Шаг делится на подшаги по условию устойчивости: волна (`√(g·h)`) за подшаг проходит
//! не больше половины клетки. Сетка `x` × `z`, клетка `k = z·nx + x`.

use crate::save;
use crate::{Sample, Stats};

const G: f32 = 9.81;
/// Трение в трубах, доля потока за секунду: без него вода качается очень долго.
const FRICTION: f32 = 0.15;
/// Тоньше — сухо: такая вода не течёт и не видна.
const DRY: f32 = 1e-4;

/// Трубы клетки: влево (−x), вправо (+x), назад (−z), вперёд (+z).
const L: usize = 0;
const R: usize = 1;
const B: usize = 2;
const F: usize = 3;

#[derive(Clone, Debug)]
pub struct Pipes {
    nx: usize,
    nz: usize,
    cell: f32,
    origin: [f32; 2],
    ground: Vec<f32>,
    depth: Vec<f32>,
    /// Поток в трубах, м³/с.
    flux: Vec<[f32; 4]>,
    /// Скорость воды в клетке (`x`, `z`), м/с.
    vel: Vec<[f32; 2]>,
    /// Родники: клетка и м³/с.
    springs: Vec<(usize, f32)>,
    last_substeps: u32,
}

impl Pipes {
    /// Сухая сетка `size` клеток со стороной `cell`, угол в `at` (`x`, `z`), дно на 0.
    pub fn new(at: (f32, f32), cell: f32, size: (usize, usize)) -> Self {
        let n = size.0 * size.1;
        Pipes {
            nx: size.0,
            nz: size.1,
            cell: cell.max(1e-3),
            origin: [at.0, at.1],
            ground: vec![0.0; n],
            depth: vec![0.0; n],
            flux: vec![[0.0; 4]; n],
            vel: vec![[0.0; 2]; n],
            springs: Vec::new(),
            last_substeps: 0,
        }
    }

    pub fn size(&self) -> [usize; 2] {
        [self.nx, self.nz]
    }

    /// Высоты дна по клеткам (строки по `z`). Правка земли — тот же вызов: вода сразу
    /// течёт по новому дну.
    pub fn set_ground(&mut self, ground: &[f32]) {
        let n = self.ground.len();
        self.ground.copy_from_slice(&ground[..n]);
    }

    /// Высоты дна по клеткам.
    pub fn ground(&self) -> &[f32] {
        &self.ground
    }

    pub fn ground_mut(&mut self) -> &mut [f32] {
        &mut self.ground
    }

    /// Толщина воды в клетке.
    pub fn depth(&self, x: usize, z: usize) -> f32 {
        self.depth[z * self.nx + x]
    }

    pub fn set_depth(&mut self, x: usize, z: usize, d: f32) {
        self.depth[z * self.nx + x] = d.max(0.0);
    }

    fn cell_of(&self, x: f32, z: f32) -> Option<(usize, usize)> {
        let fx = (x - self.origin[0]) / self.cell;
        let fz = (z - self.origin[1]) / self.cell;
        if !(fx >= 0.0 && fz >= 0.0) {
            return None;
        }
        let (i, j) = (fx as usize, fz as usize);
        (i < self.nx && j < self.nz).then_some((i, j))
    }

    /// Налить до уровня `level` в прямоугольнике (`x`, `z`): где дно ниже — вода.
    pub fn fill(&mut self, from: (f32, f32), to: (f32, f32), level: f32) {
        for j in 0..self.nz {
            for i in 0..self.nx {
                let x = self.origin[0] + (i as f32 + 0.5) * self.cell;
                let z = self.origin[1] + (j as f32 + 0.5) * self.cell;
                if x >= from.0.min(to.0)
                    && x <= from.0.max(to.0)
                    && z >= from.1.min(to.1)
                    && z <= from.1.max(to.1)
                {
                    let k = j * self.nx + i;
                    self.depth[k] = self.depth[k].max(level - self.ground[k]);
                }
            }
        }
    }

    /// Родник: `rate` м³/с в клетке у точки `at` (`x`, `z`). Вне сетки — не добавляется.
    pub fn add_spring(&mut self, at: (f32, f32), rate: f32) {
        if let Some((i, j)) = self.cell_of(at.0, at.1) {
            self.springs.push((j * self.nx + i, rate));
        }
    }

    /// Перекрыть все родники.
    pub fn clear_springs(&mut self) {
        self.springs.clear();
    }

    pub fn step(&mut self, dt: f32) {
        let max_depth = self.depth.iter().fold(0.0f32, |a, &d| a.max(d));
        let max_speed = self
            .vel
            .iter()
            .fold(0.0f32, |a, v| a.max(v[0].abs()).max(v[1].abs()));
        let wave = (G * max_depth).sqrt() + max_speed;
        let limit = if wave > 0.0 {
            0.5 * self.cell / wave
        } else {
            dt
        };
        let n = ((dt / limit).ceil() as u32).clamp(1, 64);
        let sub = dt / n as f32;
        for _ in 0..n {
            self.substep(sub);
        }
        self.last_substeps = n;
    }

    fn substep(&mut self, dt: f32) {
        let (nx, nz) = (self.nx, self.nz);
        let area = self.cell * self.cell;
        for &(k, rate) in &self.springs {
            self.depth[k] = (self.depth[k] + rate * dt / area).max(0.0);
        }
        // Потоки по разнице уровней; не больше, чем в клетке есть.
        // Сечение трубы — ширина клетки на среднюю толщину воды у двух концов, поэтому
        // волна бежит со скоростью √(g·h), как в мелкой воде, а не зависит от клетки.
        let keep = (1.0 - FRICTION * dt).max(0.0);
        let pipe = dt * G;
        for j in 0..nz {
            for i in 0..nx {
                let k = j * nx + i;
                let d = self.depth[k];
                let h = self.ground[k] + d;
                let level = |n: usize| self.ground[n] + self.depth[n];
                let mut f = self.flux[k];
                let push = |old: f32, n: Option<usize>| match n {
                    Some(n) => {
                        let section = 0.5 * (d + self.depth[n]);
                        (old * keep + pipe * section * (h - level(n))).max(0.0)
                    }
                    None => 0.0,
                };
                f[L] = push(f[L], (i > 0).then(|| k - 1));
                f[R] = push(f[R], (i + 1 < nx).then(|| k + 1));
                f[B] = push(f[B], (j > 0).then(|| k - nx));
                f[F] = push(f[F], (j + 1 < nz).then(|| k + nx));
                let out = (f[L] + f[R] + f[B] + f[F]) * dt;
                if d <= DRY {
                    f = [0.0; 4];
                } else if out > d * area {
                    let s = d * area / out;
                    for v in &mut f {
                        *v *= s;
                    }
                }
                self.flux[k] = f;
            }
        }
        // Вода: пришло минус ушло; скорость — средний поток через клетку.
        for j in 0..nz {
            for i in 0..nx {
                let k = j * nx + i;
                let f = self.flux[k];
                let from_l = if i > 0 { self.flux[k - 1][R] } else { 0.0 };
                let from_r = if i + 1 < nx { self.flux[k + 1][L] } else { 0.0 };
                let from_b = if j > 0 { self.flux[k - nx][F] } else { 0.0 };
                let from_f = if j + 1 < nz {
                    self.flux[k + nx][B]
                } else {
                    0.0
                };
                let inflow = from_l + from_r + from_b + from_f;
                let outflow = f[L] + f[R] + f[B] + f[F];
                let old = self.depth[k];
                let new = (old + (inflow - outflow) * dt / area).max(0.0);
                self.depth[k] = new;
                let mean = 0.5 * (old + new);
                self.vel[k] = if mean > DRY {
                    let wx = 0.5 * (from_l - f[L] + f[R] - from_r);
                    let wz = 0.5 * (from_b - f[B] + f[F] - from_f);
                    [wx / (self.cell * mean), wz / (self.cell * mean)]
                } else {
                    [0.0; 2]
                };
            }
        }
    }

    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        let (i, j) = self.cell_of(at[0], at[2])?;
        let k = j * self.nx + i;
        let d = self.depth[k];
        if d < 1e-3 {
            return None;
        }
        // Поверхность между центрами клеток (по соседям с водой), чтобы плавающее тело
        // не прыгало ступеньками.
        let fx = (at[0] - self.origin[0]) / self.cell - 0.5;
        let fz = (at[2] - self.origin[1]) / self.cell - 0.5;
        let x0 = (fx.floor().max(0.0) as usize).min(self.nx - 1);
        let z0 = (fz.floor().max(0.0) as usize).min(self.nz - 1);
        let (x1, z1) = ((x0 + 1).min(self.nx - 1), (z0 + 1).min(self.nz - 1));
        let (tx, tz) = (
            (fx - x0 as f32).clamp(0.0, 1.0),
            (fz - z0 as f32).clamp(0.0, 1.0),
        );
        let own = self.ground[k] + d;
        let level = |x: usize, z: usize| {
            let n = z * self.nx + x;
            if self.depth[n] >= 1e-3 {
                self.ground[n] + self.depth[n]
            } else {
                own
            }
        };
        let surface = (level(x0, z0) * (1.0 - tx) + level(x1, z0) * tx) * (1.0 - tz)
            + (level(x0, z1) * (1.0 - tx) + level(x1, z1) * tx) * tz;
        if at[1] >= surface || at[1] < self.ground[k] {
            return None;
        }
        let v = self.vel[k];
        Some(Sample {
            surface,
            depth: surface - at[1],
            flow: [v[0], 0.0, v[1]],
        })
    }

    pub fn stats(&self) -> Stats {
        let area = f64::from(self.cell) * f64::from(self.cell);
        Stats {
            cells: self.nx * self.nz,
            awake: self.nx * self.nz,
            volume: self.depth.iter().map(|&d| f64::from(d)).sum::<f64>() * area,
            substeps: self.last_substeps,
        }
    }

    pub(crate) fn save(&self) -> Vec<u8> {
        save::write(save::PIPES, &[self.nx, self.nz], &self.depth)
    }

    pub(crate) fn load(&mut self, bytes: &[u8]) -> Result<(), String> {
        let v = save::read(bytes, save::PIPES, [self.nx, self.nz])?;
        self.depth = v.into_iter().map(|d| d.max(0.0)).collect();
        self.flux.fill([0.0; 4]);
        self.vel.fill([0.0; 2]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dam_break_levels_out_and_keeps_volume() {
        let mut p = Pipes::new((0.0, 0.0), 0.5, (64, 16));
        p.fill((0.0, 0.0), (8.0, 8.0), 2.0);
        let start = p.stats().volume;
        let mut peak_speed: f32 = 0.0;
        for _ in 0..60 * 50 {
            p.step(1.0 / 60.0);
            if let Some(s) = p.sample([10.0, 0.01, 4.0]) {
                peak_speed = peak_speed.max(s.flow[0]);
            }
        }
        let end = p.stats().volume;
        assert!((end - start).abs() / start < 1e-4, "{start} → {end}");
        // 16 × 16 клеток по 2 м на 64 × 16: ровно 0,5 м везде.
        for x in [0, 20, 40, 63] {
            let d = p.depth(x, 8);
            assert!((d - 0.5).abs() < 0.02, "клетка {x}: {d}");
        }
        assert!(peak_speed > 1.0, "волна прорыва шла вправо: {peak_speed}");
        let s = p.sample([20.0, 0.2, 4.0]).expect("в воде");
        assert!(
            (s.depth - 0.3).abs() < 0.02 && s.flow[0].abs() < 0.05,
            "{s:?}"
        );
    }

    #[test]
    fn water_runs_downhill_and_pools_in_the_hollow() {
        // Склон от x = 0 (высота 4) до ямы в середине и подъём справа.
        let (nx, nz) = (40, 4);
        let mut p = Pipes::new((0.0, 0.0), 1.0, (nx, nz));
        let ground: Vec<f32> = (0..nx * nz)
            .map(|k| {
                let x = (k % nx) as f32;
                (x - 20.0).abs() * 0.2
            })
            .collect();
        p.set_ground(&ground);
        p.add_spring((1.5, 1.5), 2.0);
        for _ in 0..60 * 40 {
            p.step(1.0 / 60.0);
        }
        // 80 м³ из родника: лужа в яме.
        let vol = p.stats().volume;
        assert!((vol - 80.0).abs() < 0.5, "{vol}");
        assert!(p.depth(20, 2) > 1.0, "в яме {}", p.depth(20, 2));
        // На склоне — ручей от родника, мелкий по сравнению с лужей.
        assert!(
            p.depth(5, 2) < 0.3 * p.depth(20, 2),
            "на склоне {}",
            p.depth(5, 2)
        );
        // Родник перекрыли — через 20 с поверхность лужи ровная.
        p.clear_springs();
        for _ in 0..60 * 20 {
            p.step(1.0 / 60.0);
        }
        let a = p.ground[2 * nx + 18] + p.depth(18, 2);
        let b = p.ground[2 * nx + 22] + p.depth(22, 2);
        assert!((a - b).abs() < 0.02, "{a} {b}");
    }

    #[test]
    fn dry_and_outside_points_are_not_water() {
        let mut p = Pipes::new((10.0, 10.0), 1.0, (4, 4));
        p.fill((10.0, 10.0), (12.0, 14.0), 1.0);
        assert!(p.sample([11.0, 0.5, 11.0]).is_some());
        assert!(p.sample([13.5, 0.5, 11.0]).is_none(), "сухо");
        assert!(p.sample([11.0, 1.5, 11.0]).is_none(), "над водой");
        assert!(p.sample([0.0, 0.5, 0.0]).is_none(), "вне сетки");
    }
}
