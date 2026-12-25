//! Навигация 3D (Жн.26): сетка, по которой ходят враги и NPC объёма.
//!
//! Сетка строится по миру столкновений, когда физика сцены готова: над каждой клеткой
//! луч сверху вниз находит пол, луч вверх проверяет, что над полом есть место для
//! роста. Соседние клетки связаны, если перепад высот не больше ступеньки. Клетки
//! ближе радиуса тела к обрыву или стене (перепад больше ступеньки) закрыты: путь не
//! жмётся к ящику, а обходит его. Поиск пути — A* по восьми соседям, потом лишние
//! точки выбрасываются, пока прямая между точками идёт по открытым клеткам.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use reyvec_game::physics3d::Physics3D;

/// Больше стольких клеток по стороне сетка не строится: клетка растёт.
const MAX_SIDE: usize = 192;

/// Сетка навигации объёма.
#[derive(Clone, Debug)]
pub struct NavGrid {
    origin: [f32; 2],
    cell: f32,
    size: [usize; 2],
    /// Высота пола в клетке; `None` — клетка закрыта.
    floor: Vec<Option<f32>>,
    step: f32,
}

/// Из чего строить сетку.
#[derive(Clone, Copy, Debug)]
pub struct NavSettings {
    /// Угол (x, z) с меньшими и с большими координатами.
    pub lo: [f32; 2],
    pub hi: [f32; 2],
    /// Откуда пускать лучи вниз, м.
    pub top: f32,
    pub cell: f32,
    /// Радиус и рост тела, ступенька, м.
    pub radius: f32,
    pub tall: f32,
    pub step: f32,
}

impl NavGrid {
    pub fn build(world: &Physics3D, s: NavSettings) -> Self {
        let span = [s.hi[0] - s.lo[0], s.hi[1] - s.lo[1]];
        let cell = s.cell.max(span[0].max(span[1]) / MAX_SIDE as f32).max(0.05);
        let size = [
            (span[0] / cell).ceil().max(1.0) as usize,
            (span[1] / cell).ceil().max(1.0) as usize,
        ];
        let mut floor = vec![None; size[0] * size[1]];
        for j in 0..size[1] {
            for i in 0..size[0] {
                let x = s.lo[0] + (i as f32 + 0.5) * cell;
                let z = s.lo[1] + (j as f32 + 0.5) * cell;
                let Some((_, d, n)) = world.ray_hit([x, s.top, z], [0.0, -1.0, 0.0], s.top + 20.0)
                else {
                    continue;
                };
                if n[1] < 0.7 {
                    continue;
                }
                let y = s.top - d;
                let room = world.ray_hit([x, y + 0.05, z], [0.0, 1.0, 0.0], s.tall);
                if room.is_none() {
                    floor[j * size[0] + i] = Some(y);
                }
            }
        }
        // Закрыть клетки у стен и обрывов: в радиусе тела перепад больше ступеньки.
        let reach = (s.radius / cell).ceil() as isize;
        let open = floor.clone();
        for j in 0..size[1] as isize {
            for i in 0..size[0] as isize {
                let Some(h) = open[j as usize * size[0] + i as usize] else {
                    continue;
                };
                'near: for dj in -reach..=reach {
                    for di in -reach..=reach {
                        let (a, b) = (i + di, j + dj);
                        if a < 0 || b < 0 || a >= size[0] as isize || b >= size[1] as isize {
                            continue;
                        }
                        let r = ((di * di + dj * dj) as f32).sqrt() * cell;
                        if r > s.radius + cell * 0.5 {
                            continue;
                        }
                        let far = open[b as usize * size[0] + a as usize];
                        if far.is_none_or(|g| (g - h).abs() > s.step) {
                            floor[j as usize * size[0] + i as usize] = None;
                            break 'near;
                        }
                    }
                }
            }
        }
        Self {
            origin: s.lo,
            cell,
            size,
            floor,
            step: s.step,
        }
    }

    /// Клетка точки (x, z), если она в сетке.
    fn cell_of(&self, p: Vec3) -> Option<(usize, usize)> {
        let i = ((p.x - self.origin[0]) / self.cell).floor();
        let j = ((p.z - self.origin[1]) / self.cell).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.size[0] && (j as usize) < self.size[1])
            .then_some((i as usize, j as usize))
    }

    fn at(&self, (i, j): (usize, usize)) -> Option<f32> {
        self.floor[j * self.size[0] + i]
    }

    fn center(&self, (i, j): (usize, usize)) -> Vec3 {
        Vec3::new(
            self.origin[0] + (i as f32 + 0.5) * self.cell,
            self.at((i, j)).unwrap_or(0.0),
            self.origin[1] + (j as f32 + 0.5) * self.cell,
        )
    }

    /// Открыта ли клетка точки.
    pub fn open(&self, p: Vec3) -> bool {
        self.cell_of(p).and_then(|c| self.at(c)).is_some()
    }

    /// Ближайшая открытая клетка к точке (в радиусе 2 м).
    fn nearest(&self, p: Vec3) -> Option<(usize, usize)> {
        let (ci, cj) = self.cell_of(p).or_else(|| {
            let i = ((p.x - self.origin[0]) / self.cell).clamp(0.0, self.size[0] as f32 - 1.0);
            let j = ((p.z - self.origin[1]) / self.cell).clamp(0.0, self.size[1] as f32 - 1.0);
            Some((i as usize, j as usize))
        })?;
        let reach = (2.0 / self.cell).ceil() as isize;
        let mut best: Option<((usize, usize), f32)> = None;
        for dj in -reach..=reach {
            for di in -reach..=reach {
                let (a, b) = (ci as isize + di, cj as isize + dj);
                if a < 0 || b < 0 || a >= self.size[0] as isize || b >= self.size[1] as isize {
                    continue;
                }
                let c = (a as usize, b as usize);
                if let Some(h) = self.at(c) {
                    let d = (self.center(c) - p).with_y(0.0).length() + (h - p.y).abs();
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((c, d));
                    }
                }
            }
        }
        best.map(|(c, _)| c)
    }

    /// Путь от `from` к `to` по открытым клеткам: точки пола от первой после `from` до
    /// `to` (последняя точка — сама цель, если её клетка открыта). `None` — не дойти.
    pub fn path(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        let start = self.nearest(from)?;
        let goal = self.nearest(to)?;
        let w = self.size[0];
        let idx = |(i, j): (usize, usize)| j * w + i;
        let mut cost = vec![f32::INFINITY; self.floor.len()];
        let mut came = vec![usize::MAX; self.floor.len()];
        let mut open = BinaryHeap::new();
        cost[idx(start)] = 0.0;
        let guess = |c: (usize, usize)| {
            let (dx, dz) = (c.0 as f32 - goal.0 as f32, c.1 as f32 - goal.1 as f32);
            (dx * dx + dz * dz).sqrt()
        };
        open.push(Node(guess(start), idx(start)));
        while let Some(Node(_, k)) = open.pop() {
            let c = (k % w, k / w);
            if c == goal {
                break;
            }
            let h = self.at(c)?;
            for (di, dj) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let (a, b) = (c.0 as isize + di, c.1 as isize + dj);
                if a < 0 || b < 0 || a >= self.size[0] as isize || b >= self.size[1] as isize {
                    continue;
                }
                let n = (a as usize, b as usize);
                let Some(g) = self.at(n) else { continue };
                if (g - h).abs() > self.step {
                    continue;
                }
                // По диагонали — только если обе соседние клетки открыты (не срезать угол).
                if di != 0
                    && dj != 0
                    && (self.at((n.0, c.1)).is_none() || self.at((c.0, n.1)).is_none())
                {
                    continue;
                }
                let step = if di != 0 && dj != 0 {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
                let next = cost[k] + step;
                if next < cost[idx(n)] {
                    cost[idx(n)] = next;
                    came[idx(n)] = k;
                    open.push(Node(next + guess(n), idx(n)));
                }
            }
        }
        if !cost[idx(goal)].is_finite() {
            return None;
        }
        let mut cells = vec![goal];
        let mut k = idx(goal);
        while k != idx(start) {
            k = came[k];
            cells.push((k % w, k / w));
        }
        cells.reverse();
        // Выпрямить: из каждой точки — к самой дальней, видной по открытым клеткам.
        let mut out = Vec::new();
        let mut a = 0;
        while a + 1 < cells.len() {
            let mut b = cells.len() - 1;
            while b > a + 1 && !self.straight(cells[a], cells[b]) {
                b -= 1;
            }
            out.push(self.center(cells[b]));
            a = b;
        }
        if self.open(to)
            && let Some(last) = out.last_mut()
        {
            *last = Vec3::new(to.x, last.y, to.z);
        }
        Some(out)
    }

    /// Прямая между клетками идёт по открытым клеткам без перепадов больше ступеньки.
    fn straight(&self, a: (usize, usize), b: (usize, usize)) -> bool {
        let (pa, pb) = (self.center(a), self.center(b));
        let n = ((pb - pa).with_y(0.0).length() / (self.cell * 0.5)).ceil() as usize;
        let mut last = pa.y;
        for s in 1..=n.max(1) {
            let p = pa.lerp(pb, s as f32 / n.max(1) as f32);
            let Some(h) = self.cell_of(p).and_then(|c| self.at(c)) else {
                return false;
            };
            if (h - last).abs() > self.step {
                return false;
            }
            last = h;
        }
        true
    }
}

/// Клетка в очереди A*: оценка и номер; меньшая оценка — раньше.
#[derive(PartialEq)]
struct Node(f32, usize);

impl Eq for Node {}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}
