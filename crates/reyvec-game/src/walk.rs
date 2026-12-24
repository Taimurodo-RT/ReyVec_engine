//! Поиск пути без силы тяжести (Жн.12): герой по щелчку, вид сверху, враги и спутники.
//!
//! Где ходить — многоугольник с дырами ([`WalkArea::new`]) или прямоугольник уровня без
//! стен ([`WalkArea::from_walls`]). Узлы пути — углы многоугольников, сдвинутые внутрь
//! проходимого на `margin` (ходок не трёт стены). Два узла связаны, если отрезок между ними
//! не пересекает ни одного края и лежит в проходимом. Путь — A* по этим связям: кратчайший
//! путь в многоугольнике всегда идёт по углам, поэтому сглаживать его не нужно, он уже
//! прямой от угла к углу. Точку вне проходимого (щелчок в стену) путь заменяет ближайшей
//! проходимой ([`WalkArea::nearest`]).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}

fn dist(a: P, b: P) -> f64 {
    len(sub(a, b))
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Отрезки `a…b` и `c…d` пересекаются собственно (не касаясь концами).
fn crosses(a: P, b: P, c: P, d: P) -> bool {
    let d1 = cross(sub(b, a), sub(c, a));
    let d2 = cross(sub(b, a), sub(d, a));
    let d3 = cross(sub(d, c), sub(a, c));
    let d4 = cross(sub(d, c), sub(b, c));
    const E: f64 = 1e-12;
    ((d1 > E && d2 < -E) || (d1 < -E && d2 > E)) && ((d3 > E && d4 < -E) || (d3 < -E && d4 > E))
}

/// Точка внутри многоугольника (правило чётности).
fn inside(poly: &[P], p: P) -> bool {
    let mut c = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        j = i;
    }
    c
}

/// Ближайшая к `p` точка отрезка `a…b`.
fn closest(a: P, b: P, p: P) -> P {
    let ab = sub(b, a);
    let k = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1])
        / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-18);
    let k = k.clamp(0.0, 1.0);
    [a[0] + ab[0] * k, a[1] + ab[1] * k]
}

/// Где можно ходить, и узлы пути по углам.
#[derive(Clone, Debug, Default)]
pub struct WalkArea {
    outer: Vec<P>,
    holes: Vec<Vec<P>>,
    margin: f64,
    nodes: Vec<P>,
    links: Vec<Vec<(usize, f64)>>,
}

impl WalkArea {
    /// Многоугольник `outer` (где ходить) без дыр `holes`; узлы — на `margin` от углов.
    pub fn new(outer: Vec<P>, holes: Vec<Vec<P>>, margin: f64) -> Self {
        let mut area = Self {
            outer,
            holes,
            margin: margin.max(1e-4),
            nodes: Vec::new(),
            links: Vec::new(),
        };
        let mut nodes = Vec::new();
        for poly in std::iter::once(&area.outer).chain(&area.holes) {
            let n = poly.len();
            for i in 0..n {
                let (a, v, b) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
                let (e1, e2) = (sub(v, a), sub(b, v));
                let n1 = [-e1[1] / len(e1).max(1e-12), e1[0] / len(e1).max(1e-12)];
                let n2 = [-e2[1] / len(e2).max(1e-12), e2[0] / len(e2).max(1e-12)];
                let mut bis = [n1[0] + n2[0], n1[1] + n2[1]];
                let l = len(bis);
                if l < 1e-9 {
                    bis = n1;
                } else {
                    bis = [bis[0] / l, bis[1] / l];
                }
                // Угол острый — сдвиг по биссектрисе длиннее, чтобы до обоих краёв было margin.
                let cos = (n1[0] * bis[0] + n1[1] * bis[1]).max(0.3);
                let m = area.margin / cos;
                for s in [1.0, -1.0] {
                    let q = [v[0] + bis[0] * m * s, v[1] + bis[1] * m * s];
                    if area.contains(q) {
                        nodes.push(q);
                        break;
                    }
                }
            }
        }
        area.links = vec![Vec::new(); nodes.len()];
        for i in 0..nodes.len() {
            for j in i + 1..nodes.len() {
                if area.sees(nodes[i], nodes[j]) {
                    let d = dist(nodes[i], nodes[j]);
                    area.links[i].push((j, d));
                    area.links[j].push((i, d));
                }
            }
        }
        area.nodes = nodes;
        area
    }

    /// Прямоугольник `[x0, y0, x1, y1]` без прямоугольников-стен (той же записи).
    pub fn from_walls(bounds: [f64; 4], walls: &[[f64; 4]], margin: f64) -> Self {
        let rect = |r: [f64; 4]| vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
        Self::new(
            rect(bounds),
            walls.iter().map(|&w| rect(w)).collect(),
            margin,
        )
    }

    /// Можно ли стоять в точке.
    pub fn contains(&self, p: P) -> bool {
        inside(&self.outer, p) && !self.holes.iter().any(|h| inside(h, p))
    }

    fn edges(&self) -> impl Iterator<Item = (P, P)> + '_ {
        std::iter::once(&self.outer)
            .chain(&self.holes)
            .flat_map(|poly| (0..poly.len()).map(move |i| (poly[i], poly[(i + 1) % poly.len()])))
    }

    /// Прямой путь от `a` до `b` не выходит из проходимого.
    pub fn sees(&self, a: P, b: P) -> bool {
        if self.edges().any(|(c, d)| crosses(a, b, c, d)) {
            return false;
        }
        [0.25, 0.5, 0.75]
            .iter()
            .all(|&k| self.contains([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]))
    }

    /// Ближайшая к `p` точка, где можно стоять (сама `p`, если там можно).
    pub fn nearest(&self, p: P) -> P {
        if self.contains(p) {
            return p;
        }
        let mut best: Option<(f64, P)> = None;
        for (a, b) in self.edges() {
            let c = closest(a, b, p);
            let e = sub(b, a);
            let l = len(e).max(1e-12);
            let n = [-e[1] / l, e[0] / l];
            for s in [1.0, -1.0] {
                let q = [c[0] + n[0] * self.margin * s, c[1] + n[1] * self.margin * s];
                let d = dist(p, q);
                if self.contains(q) && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, q));
                }
            }
        }
        best.map_or(p, |(_, q)| q)
    }

    /// Путь от `from` до `to` (обе точки сначала — в проходимое): точки по порядку, первая —
    /// откуда, последняя — куда. `None` — туда не пройти.
    pub fn find(&self, from: P, to: P) -> Option<Vec<P>> {
        let (from, to) = (self.nearest(from), self.nearest(to));
        if self.sees(from, to) {
            return Some(vec![from, to]);
        }
        let n = self.nodes.len();
        let (start, goal) = (n, n + 1);
        let point = |i: usize| match i {
            i if i == start => from,
            i if i == goal => to,
            i => self.nodes[i],
        };
        let to_goal: Vec<bool> = self.nodes.iter().map(|&q| self.sees(q, to)).collect();
        let mut best = vec![f64::INFINITY; n + 2];
        let mut prev = vec![usize::MAX; n + 2];
        let mut open = BinaryHeap::new();
        best[start] = 0.0;
        open.push(Open(dist(from, to), start));
        while let Some(Open(_, i)) = open.pop() {
            if i == goal {
                let mut out = vec![to];
                let mut k = goal;
                while prev[k] != usize::MAX {
                    k = prev[k];
                    out.push(point(k));
                }
                out.reverse();
                return Some(out);
            }
            let here = point(i);
            let mut next: Vec<(usize, f64)> = if i == start {
                (0..n)
                    .filter(|&j| self.sees(from, self.nodes[j]))
                    .map(|j| (j, dist(from, self.nodes[j])))
                    .collect()
            } else {
                self.links[i].clone()
            };
            if i < n && to_goal[i] {
                next.push((goal, dist(here, to)));
            }
            for (j, d) in next {
                let g = best[i] + d;
                if g + 1e-12 < best[j] {
                    best[j] = g;
                    prev[j] = i;
                    open.push(Open(g + dist(point(j), to), j));
                }
            }
        }
        None
    }
}

/// Узел в очереди A*: меньшая оценка — раньше.
struct Open(f64, usize);

impl PartialEq for Open {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}

impl Eq for Open {}

impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0)
    }
}

/// Длина пути.
pub fn path_length(path: &[P]) -> f64 {
    path.windows(2).map(|w| dist(w[0], w[1])).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Комната 4 × 2 со стеной посередине: путь обходит стену по её углам, кратчайший.
    #[test]
    fn path_goes_around_a_wall_by_its_corners() {
        let area = WalkArea::from_walls([0.0, 0.0, 4.0, 2.0], &[[1.9, 0.0, 2.1, 1.5]], 0.05);
        let p = area.find([1.0, 0.5], [3.0, 0.5]).unwrap();
        assert_eq!(p.len(), 4, "{p:?}");
        assert!(p.iter().all(|&q| area.contains(q)));
        for w in p.windows(2) {
            assert!(area.sees(w[0], w[1]), "{w:?}");
        }
        // Над стеной: до y = 1.5 + запас и обратно.
        assert!(p[1][1] > 1.5 && p[2][1] > 1.5, "{p:?}");
        let best = 2.0 * (0.9f64.hypot(1.05));
        assert!(
            path_length(&p) < best + 0.25,
            "{} ~ {best}",
            path_length(&p)
        );
    }

    /// Видно напрямую — путь из двух точек; щелчок в стену — к ближайшему месту у стены.
    #[test]
    fn straight_paths_and_clicks_into_walls() {
        let area = WalkArea::from_walls([0.0, 0.0, 4.0, 2.0], &[[1.9, 0.0, 2.1, 1.5]], 0.05);
        assert_eq!(area.find([0.5, 1.8], [3.5, 1.8]).unwrap().len(), 2);
        let p = area.find([0.5, 0.5], [1.95, 0.7]).unwrap();
        let end = *p.last().unwrap();
        assert!(
            area.contains(end) && (end[0] - 1.85).abs() < 1e-6,
            "{end:?}"
        );
    }

    /// Закрытая комната: пути нет.
    #[test]
    fn a_closed_room_has_no_path() {
        let walls = [[1.9, 0.0, 2.1, 2.0]];
        let area = WalkArea::from_walls([0.0, 0.0, 4.0, 2.0], &walls, 0.05);
        assert!(area.find([1.0, 1.0], [3.0, 1.0]).is_none());
    }

    /// Многоугольник-«Г» (не прямоугольник): путь за угол.
    #[test]
    fn an_l_shaped_floor() {
        let floor = vec![
            [0.0, 0.0],
            [3.0, 0.0],
            [3.0, 1.0],
            [1.0, 1.0],
            [1.0, 3.0],
            [0.0, 3.0],
        ];
        let area = WalkArea::new(floor, Vec::new(), 0.1);
        let p = area.find([2.5, 0.5], [0.5, 2.5]).unwrap();
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(
            (p[1][0] - 0.9).abs() < 0.05 && (p[1][1] - 0.9).abs() < 0.05,
            "{p:?}"
        );
    }
}
