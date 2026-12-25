//! Навигация 3D (Жн.26): сетка, по которой ходят враги и NPC объёма.
//!
//! Сетка строится по миру столкновений, когда физика сцены готова: над каждой клеткой
//! луч сверху вниз находит пол, луч вверх проверяет, что над полом есть место для
//! роста. Луч вниз проходит сквозь тела, поэтому в клетке бывает несколько полов —
//! этажи (мост над дорогой, второй этаж). Соседние полы связаны, если перепад высот не
//! больше ступеньки: по лестнице из ступенек и пандусу путь идёт с этажа на этаж. Клетки
//! ближе радиуса тела к обрыву или стене (перепад больше ступеньки) закрыты: путь не
//! жмётся к ящику, а обходит его. Поиск пути — A* по восьми соседям, потом лишние
//! точки выбрасываются, пока прямая между точками идёт по открытым клеткам.
//!
//! Переходы (`links`) связывают узлы не по соседству: уступ, на который тело влезает
//! (`NavSettings::climb`, связь от пола внизу к полу наверху рядом и обратно), и
//! лестница-предмет ([`NavGrid::link`]). Путь через переход не выпрямляется: тело
//! сначала доходит до его начала.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::Vec3;
use reyvec_game::physics3d::Physics3D;

/// Больше стольких клеток по стороне сетка не строится: клетка растёт.
const MAX_SIDE: usize = 192;

/// Сетка навигации объёма. В клетке может быть несколько полов — этажи: мост над
/// дорогой, второй этаж над первым. Узел сетки — клетка и один её пол.
#[derive(Clone, Debug)]
pub struct NavGrid {
    origin: [f32; 2],
    cell: f32,
    size: [usize; 2],
    /// Узлы клетки `k` — `nodes[first[k]..first[k + 1]]`, полы сверху вниз.
    first: Vec<usize>,
    /// Высота пола узла; `None` — узел закрыт (у стены или обрыва).
    floor: Vec<Option<f32>>,
    /// Клетка узла.
    owner: Vec<usize>,
    step: f32,
    /// Переходы из узла: уступы и лестницы.
    links: std::collections::HashMap<usize, Vec<usize>>,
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
    /// На уступ какой высоты тело влезает (Жн.24 у врагов); не выше ступеньки — нет.
    pub climb: f32,
}

/// Больше стольких этажей в клетке не ищется.
const MAX_FLOORS: usize = 6;

impl NavGrid {
    pub fn build(world: &Physics3D, s: NavSettings) -> Self {
        let span = [s.hi[0] - s.lo[0], s.hi[1] - s.lo[1]];
        let cell = s.cell.max(span[0].max(span[1]) / MAX_SIDE as f32).max(0.05);
        let size = [
            (span[0] / cell).ceil().max(1.0) as usize,
            (span[1] / cell).ceil().max(1.0) as usize,
        ];
        let mut first = Vec::with_capacity(size[0] * size[1] + 1);
        let mut floor = Vec::new();
        let mut owner = Vec::new();
        for j in 0..size[1] {
            for i in 0..size[0] {
                first.push(floor.len());
                let x = s.lo[0] + (i as f32 + 0.5) * cell;
                let z = s.lo[1] + (j as f32 + 0.5) * cell;
                for y in world.floors_below([x, s.top, z], s.top + 20.0, MAX_FLOORS) {
                    // Над полом место для роста: до следующего тела выше не меньше `tall`.
                    let room = world.ray_hit([x, y + 0.05, z], [0.0, 1.0, 0.0], s.tall);
                    if room.is_none() {
                        floor.push(Some(y));
                        owner.push(j * size[0] + i);
                    }
                }
            }
        }
        first.push(floor.len());
        let mut grid = Self {
            origin: s.lo,
            cell,
            size,
            first,
            floor,
            owner,
            step: s.step,
            links: Default::default(),
        };
        // Закрыть узлы у стен и обрывов: в радиусе тела у соседней клетки нет пола в
        // пределах ступеньки.
        let reach = (s.radius / cell).ceil() as isize;
        let open = grid.clone();
        for n in 0..grid.floor.len() {
            let Some(h) = open.floor[n] else { continue };
            let k = open.owner[n];
            let (i, j) = ((k % size[0]) as isize, (k / size[0]) as isize);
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
                    if open.layer((a as usize, b as usize), h).is_none() {
                        grid.floor[n] = None;
                        break 'near;
                    }
                }
            }
        }
        if s.climb > s.step {
            grid.ledges(s);
        }
        grid
    }

    /// Уступы: открытый пол выше на ступеньку–`climb` в пределах двух радиусов тела и
    /// клетки — переход наверх и обратно вниз.
    fn ledges(&mut self, s: NavSettings) {
        let reach_m = 2.0 * s.radius + 2.0 * self.cell;
        let reach = (reach_m / self.cell).ceil() as isize;
        for n in 0..self.floor.len() {
            let Some(h) = self.floor[n] else { continue };
            let (i, j) = self.cell_xy(n);
            for dj in -reach..=reach {
                for di in -reach..=reach {
                    let (a, b) = (i as isize + di, j as isize + dj);
                    if a < 0 || b < 0 || a >= self.size[0] as isize || b >= self.size[1] as isize {
                        continue;
                    }
                    if ((di * di + dj * dj) as f32).sqrt() * self.cell > reach_m {
                        continue;
                    }
                    for m in self.nodes((a as usize, b as usize)) {
                        let Some(top) = self.floor[m] else { continue };
                        let up = top - h;
                        if up > s.step && up <= s.climb {
                            self.links.entry(n).or_default().push(m);
                            self.links.entry(m).or_default().push(n);
                        }
                    }
                }
            }
        }
    }

    /// Переход между точками (лестница-предмет): ближайшие к ним открытые узлы связаны
    /// в обе стороны. `false` — у точки нет открытого пола рядом.
    pub fn link(&mut self, a: Vec3, b: Vec3) -> bool {
        let (Some(na), Some(nb)) = (self.nearest(a), self.nearest(b)) else {
            return false;
        };
        if na == nb {
            return false;
        }
        self.links.entry(na).or_default().push(nb);
        self.links.entry(nb).or_default().push(na);
        true
    }

    /// Клетка точки (x, z), если она в сетке.
    fn cell_of(&self, p: Vec3) -> Option<(usize, usize)> {
        let i = ((p.x - self.origin[0]) / self.cell).floor();
        let j = ((p.z - self.origin[1]) / self.cell).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.size[0] && (j as usize) < self.size[1])
            .then_some((i as usize, j as usize))
    }

    fn nodes(&self, (i, j): (usize, usize)) -> std::ops::Range<usize> {
        let k = j * self.size[0] + i;
        self.first[k]..self.first[k + 1]
    }

    /// Открытый узел клетки с полом ближе всего к высоте `h`, не дальше ступеньки.
    fn layer(&self, c: (usize, usize), h: f32) -> Option<usize> {
        self.nodes(c)
            .filter_map(|n| Some((n, (self.floor[n]? - h).abs())))
            .filter(|(_, d)| *d <= self.step)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| n)
    }

    fn cell_xy(&self, n: usize) -> (usize, usize) {
        let k = self.owner[n];
        (k % self.size[0], k / self.size[0])
    }

    fn center(&self, n: usize) -> Vec3 {
        let (i, j) = self.cell_xy(n);
        Vec3::new(
            self.origin[0] + (i as f32 + 0.5) * self.cell,
            self.floor[n].unwrap_or(0.0),
            self.origin[1] + (j as f32 + 0.5) * self.cell,
        )
    }

    /// Открыт ли пол под точкой (на её этаже: в пределах ступеньки по высоте).
    pub fn open(&self, p: Vec3) -> bool {
        self.cell_of(p).and_then(|c| self.layer(c, p.y)).is_some()
    }

    /// Ближайший открытый узел к точке (в радиусе 2 м), с учётом высоты.
    fn nearest(&self, p: Vec3) -> Option<usize> {
        let (ci, cj) = self.cell_of(p).or_else(|| {
            let i = ((p.x - self.origin[0]) / self.cell).clamp(0.0, self.size[0] as f32 - 1.0);
            let j = ((p.z - self.origin[1]) / self.cell).clamp(0.0, self.size[1] as f32 - 1.0);
            Some((i as usize, j as usize))
        })?;
        let reach = (2.0 / self.cell).ceil() as isize;
        let mut best: Option<(usize, f32)> = None;
        for dj in -reach..=reach {
            for di in -reach..=reach {
                let (a, b) = (ci as isize + di, cj as isize + dj);
                if a < 0 || b < 0 || a >= self.size[0] as isize || b >= self.size[1] as isize {
                    continue;
                }
                for n in self.nodes((a as usize, b as usize)) {
                    let Some(h) = self.floor[n] else { continue };
                    // Высота важнее: стоящий на мосту не «ближе» к дороге под ним.
                    let d = (self.center(n) - p).with_y(0.0).length() + 2.0 * (h - p.y).abs();
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((n, d));
                    }
                }
            }
        }
        best.map(|(n, _)| n)
    }

    /// Путь от `from` к `to` по открытым узлам: точки пола от первой после `from` до
    /// `to` (последняя точка — сама цель, если её пол открыт). `None` — не дойти.
    pub fn path(&self, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
        let start = self.nearest(from)?;
        let goal = self.nearest(to)?;
        let mut cost = vec![f32::INFINITY; self.floor.len()];
        let mut came = vec![usize::MAX; self.floor.len()];
        let mut open = BinaryHeap::new();
        cost[start] = 0.0;
        let gc = self.cell_xy(goal);
        let guess = |c: (usize, usize)| {
            let (dx, dz) = (c.0 as f32 - gc.0 as f32, c.1 as f32 - gc.1 as f32);
            (dx * dx + dz * dz).sqrt()
        };
        open.push(Node(guess(self.cell_xy(start)), start));
        while let Some(Node(_, k)) = open.pop() {
            if k == goal {
                break;
            }
            let c = self.cell_xy(k);
            let h = self.floor[k]?;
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
                let nc = (a as usize, b as usize);
                let Some(n) = self.layer(nc, h) else { continue };
                // По диагонали — только если обе соседние клетки открыты (не срезать угол).
                if di != 0
                    && dj != 0
                    && (self.layer((nc.0, c.1), h).is_none()
                        || self.layer((c.0, nc.1), h).is_none())
                {
                    continue;
                }
                let step = if di != 0 && dj != 0 {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
                let next = cost[k] + step;
                if next < cost[n] {
                    cost[n] = next;
                    came[n] = k;
                    open.push(Node(next + guess(nc), n));
                }
            }
            // Переходы: влезть дороже, чем пройти то же по полу.
            for &n in self.links.get(&k).into_iter().flatten() {
                let nc = self.cell_xy(n);
                let d = ((nc.0 as f32 - c.0 as f32).powi(2) + (nc.1 as f32 - c.1 as f32).powi(2))
                    .sqrt();
                let next = cost[k] + d + 3.0;
                if next < cost[n] {
                    cost[n] = next;
                    came[n] = k;
                    open.push(Node(next + guess(nc), n));
                }
            }
        }
        if !cost[goal].is_finite() {
            return None;
        }
        let mut nodes = vec![goal];
        let mut k = goal;
        while k != start {
            k = came[k];
            nodes.push(k);
        }
        nodes.reverse();
        // Выпрямить: из каждой точки — к самой дальней, видной по открытым узлам.
        let mut out = Vec::new();
        let mut a = 0;
        while a + 1 < nodes.len() {
            let mut b = nodes.len() - 1;
            while b > a + 1 && !self.straight(nodes[a], nodes[b]) {
                b -= 1;
            }
            out.push(self.center(nodes[b]));
            a = b;
        }
        if self.open(to)
            && let Some(last) = out.last_mut()
        {
            *last = Vec3::new(to.x, last.y, to.z);
        }
        Some(out)
    }

    /// Прямая между узлами идёт по открытым узлам одного этажа: высота меняется не
    /// больше ступеньки за полклетки и приходит к высоте `b`.
    fn straight(&self, a: usize, b: usize) -> bool {
        let (pa, pb) = (self.center(a), self.center(b));
        let n = ((pb - pa).with_y(0.0).length() / (self.cell * 0.5)).ceil() as usize;
        let mut last = pa.y;
        for s in 1..=n.max(1) {
            let p = pa.lerp(pb, s as f32 / n.max(1) as f32);
            let Some(h) = self
                .cell_of(p)
                .and_then(|c| self.layer(c, last))
                .and_then(|k| self.floor[k])
            else {
                return false;
            };
            last = h;
        }
        (last - pb.y).abs() <= self.step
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

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_game::physics3d::{Body3D, Shape3D};

    const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    /// Земля, над ней настил на высоте 2 м (дорога проходит под ним) и лестница из
    /// ступенек по 0,2 м с земли на настил.
    fn two_floors() -> Physics3D {
        let mut w = Physics3D::new(9.81);
        let fixed = |w: &mut Physics3D, shape: Shape3D, at: [f32; 3]| {
            w.add_fixed(&shape, at, NO_TURN).unwrap();
        };
        fixed(
            &mut w,
            Shape3D::Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 0.0,
            },
            [0.0; 3],
        );
        // Настил: x от -1 до 3, z от -1 до 1, верх на 2 м.
        fixed(
            &mut w,
            Shape3D::Cuboid {
                half: [2.0, 0.1, 1.0],
            },
            [1.0, 1.9, 0.0],
        );
        // Лестница вдоль -x к настилу: 10 ступенек по 0,2 м высотой и 0,4 м длиной.
        for k in 0..10 {
            let top = 0.2 * (k + 1) as f32;
            fixed(
                &mut w,
                Shape3D::Cuboid {
                    half: [0.2, top * 0.5, 1.0],
                },
                [-1.2 - 0.4 * (9 - k) as f32, top * 0.5, 0.0],
            );
        }
        // Мир запросов обновляется шагом, а шаг — только с подвижным телом.
        let ball = Body3D::new(Shape3D::Ball { r: 0.2 });
        w.add_body(&ball, [40.0, 1.0, 40.0], NO_TURN).unwrap();
        w.step();
        w
    }

    fn grid(w: &Physics3D) -> NavGrid {
        NavGrid::build(
            w,
            NavSettings {
                lo: [-7.0, -4.0],
                hi: [6.0, 4.0],
                top: 8.0,
                cell: 0.2,
                radius: 0.35,
                tall: 1.6,
                step: 0.25,
                climb: 0.0,
            },
        )
    }

    /// Жн.26: в клетке под настилом два пола; дорога под ним — по земле, на настил
    /// путь ведёт по лестнице, а не сквозь него.
    #[test]
    fn path_goes_under_the_deck_and_up_the_stairs() {
        let w = two_floors();
        let g = grid(&w);
        assert!(g.open(Vec3::new(1.0, 0.0, 0.0)), "земля под настилом");
        assert!(g.open(Vec3::new(1.0, 2.0, 0.0)), "сам настил");
        // Под настилом — с одной стороны на другую по земле.
        let under = g
            .path(Vec3::new(1.0, 0.0, -3.0), Vec3::new(1.0, 0.0, 3.0))
            .unwrap();
        assert!(under.iter().all(|p| p.y < 0.1), "{under:?}");
        // С земли на настил: по лестнице, через её нижний конец.
        let up = g
            .path(Vec3::new(1.0, 0.0, -3.0), Vec3::new(2.0, 2.0, 0.0))
            .unwrap();
        let end = *up.last().unwrap();
        assert!((end.y - 2.0).abs() < 0.05, "пришёл на настил: {up:?}");
        assert!(
            up.iter().any(|p| p.x < -4.0),
            "шёл в обход к лестнице: {up:?}"
        );
        // Каждая точка пути — открытый пол.
        assert!(up.iter().all(|p| g.open(*p)), "{up:?}");
    }
}
