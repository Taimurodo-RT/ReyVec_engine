//! Путь по платформам (Дм.2): куда идти, где прыгать, откуда спрыгнуть.
//!
//! Уровень — неподвижные прямоугольники столкновений ([`Collider`]). Их верхние края, над
//! которыми хватает места для роста ходока, — полки ([`Ledge`]). Между полками связи:
//! спрыгнуть с края на полку прямо под ним ([`Link::Drop`]) или перепрыгнуть
//! ([`Link::Jump`]), если высоты прыжка и разбега хватает (с запасом). Путь — самый
//! короткий по длине связей ([`NavMap::path`]). [`Walker::steer`] каждый шаг говорит, куда
//! бежать и когда прыгать, чтобы пройти путь к цели.
//!
//! Склоны и движущиеся платформы в полки не входят (ходок по ним бегает, но путь через
//! них не строится).

use crate::{Collider, Tuning};

/// Полка: верх опоры, по которому можно идти. Середина ходока — от `x0` до `x1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ledge {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
}

/// Как попасть с полки на полку: откуда (x на своей полке) и куда (x на чужой).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    /// Сойти с края и упасть.
    Drop { to: usize, from_x: f64, to_x: f64 },
    /// Прыгнуть с места `from_x` к `to_x`.
    Jump { to: usize, from_x: f64, to_x: f64 },
}

impl Link {
    pub fn to(&self) -> usize {
        match *self {
            Link::Drop { to, .. } | Link::Jump { to, .. } => to,
        }
    }

    pub fn from_x(&self) -> f64 {
        match *self {
            Link::Drop { from_x, .. } | Link::Jump { from_x, .. } => from_x,
        }
    }

    pub fn to_x(&self) -> f64 {
        match *self {
            Link::Drop { to_x, .. } | Link::Jump { to_x, .. } => to_x,
        }
    }
}

/// Что умеет ходок: размер, бег и прыжок (из его [`Tuning`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agent {
    pub half: [f64; 2],
    pub speed: f64,
    pub jump: f64,
    pub jump_time: f64,
    pub fall: f64,
}

/// Какую долю расчётного прыжка считать надёжной.
const SAFE: f64 = 0.8;
/// Насколько глубоко можно спрыгнуть, единиц сцены.
const MAX_DROP: f64 = 6.0;
/// Зазор у края: середина ходока не ближе к чужому боку.
const MARGIN: f64 = 0.02;

impl Agent {
    pub fn of(t: &Tuning) -> Self {
        Self {
            half: t.half(),
            speed: t.speed,
            jump: t.jump,
            jump_time: t.jump_time,
            fall: t.fall.max(1.0),
        }
    }

    /// Сколько можно пролететь вбок прыжком на высоту `dy` (ниже — меньше нуля); `None`
    /// — так высоко не допрыгнуть.
    pub fn reach(&self, dy: f64) -> Option<f64> {
        let h = self.jump * SAFE;
        if dy > h {
            return None;
        }
        // Вверх — время толчка, вниз — тяжесть в `fall` раз сильнее (как в контроллере).
        let down = self.jump_time * ((h - dy) / self.jump / self.fall).sqrt();
        Some(self.speed * (self.jump_time + down) * SAFE)
    }
}

/// Полки уровня и связи между ними.
#[derive(Clone, Debug, Default)]
pub struct NavMap {
    pub ledges: Vec<Ledge>,
    pub links: Vec<Vec<Link>>,
}

impl NavMap {
    /// Полки и связи из неподвижных прямоугольников `solids` для ходока `agent`.
    pub fn build(solids: &[Collider], agent: &Agent) -> Self {
        let [hw, hh] = agent.half;
        let tall = 2.0 * hh;
        let mut ledges: Vec<Ledge> = Vec::new();
        for s in solids.iter().filter(|s| s.slope == 0.0) {
            let y = s.aabb.max[1];
            // Где над верхом нет места: другие опоры в полосе роста (сквозные доски не мешают).
            let mut free = vec![(s.aabb.min[0], s.aabb.max[0])];
            for o in solids {
                if std::ptr::eq(o, s) || o.oneway {
                    continue;
                }
                if o.aabb.min[1] < y + tall && o.aabb.max[1] > y + 1e-6 {
                    let (a, b) = (o.aabb.min[0] - hw, o.aabb.max[0] + hw);
                    free = free
                        .into_iter()
                        .flat_map(|(x0, x1)| {
                            [(x0, x1.min(a)), (x0.max(b), x1)]
                                .into_iter()
                                .filter(|(p, q)| q > p)
                        })
                        .collect();
                }
            }
            ledges.extend(free.into_iter().map(|(x0, x1)| Ledge { x0, x1, y }));
        }
        // Соседние полки одной высоты, касающиеся друг друга, — одна (пол из тайлов).
        ledges.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
        let mut merged: Vec<Ledge> = Vec::with_capacity(ledges.len());
        for l in ledges {
            match merged.last_mut() {
                Some(m) if (m.y - l.y).abs() < 1e-4 && l.x0 <= m.x1 + 1e-4 => {
                    m.x1 = m.x1.max(l.x1);
                }
                _ => merged.push(l),
            }
        }
        let ledges = merged;
        let mut links = vec![Vec::new(); ledges.len()];
        for (i, a) in ledges.iter().enumerate() {
            for (j, b) in ledges.iter().enumerate() {
                if i != j
                    && let Some(link) = link(a, b, j, agent)
                {
                    links[i].push(link);
                }
            }
        }
        Self { ledges, links }
    }

    /// Полка под точкой `at` (середина ходока или цель): ближайшая снизу не глубже
    /// `depth`. Точка чуть за краем полки (на половину ходока) тоже на ней.
    pub fn ledge_under(&self, at: [f64; 2], depth: f64, hw: f64) -> Option<usize> {
        self.ledges
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                at[0] >= l.x0 - hw
                    && at[0] <= l.x1 + hw
                    && l.y <= at[1] + 1e-3
                    && at[1] - l.y <= depth
            })
            .max_by(|a, b| a.1.y.total_cmp(&b.1.y))
            .map(|(i, _)| i)
    }

    /// Самый короткий путь по связям с полки `from` (стоя в `x`) на полку `to`.
    pub fn path(&self, from: usize, x: f64, to: usize) -> Option<Vec<Link>> {
        if from == to {
            return Some(Vec::new());
        }
        let n = self.ledges.len();
        let mut best = vec![f64::INFINITY; n];
        let mut came: Vec<Option<(usize, Link)>> = vec![None; n];
        let mut at_x = vec![x; n];
        let mut done = vec![false; n];
        best[from] = 0.0;
        loop {
            let i = (0..n)
                .filter(|&i| !done[i] && best[i].is_finite())
                .min_by(|&a, &b| best[a].total_cmp(&best[b]))?;
            if i == to {
                break;
            }
            done[i] = true;
            for l in &self.links[i] {
                let j = l.to();
                let walk = (l.from_x() - at_x[i]).abs();
                let fly =
                    (l.to_x() - l.from_x()).abs() + (self.ledges[j].y - self.ledges[i].y).abs();
                let cost = best[i] + walk + fly + 0.2;
                if cost < best[j] {
                    best[j] = cost;
                    came[j] = Some((i, *l));
                    at_x[j] = l.to_x();
                }
            }
        }
        let mut out = Vec::new();
        let mut at = to;
        while let Some((prev, l)) = came[at] {
            out.push(l);
            at = prev;
        }
        out.reverse();
        Some(out)
    }
}

/// Связь с полки `a` на полку `b` (номер `j`), если она есть.
fn link(a: &Ledge, b: &Ledge, j: usize, agent: &Agent) -> Option<Link> {
    let hw = agent.half[0];
    let dy = b.y - a.y;
    // Спрыгнуть с края: полка `b` ниже и прямо под краем `a`.
    if dy < -1e-3 && -dy <= MAX_DROP {
        for (edge, side) in [(a.x1, 1.0), (a.x0, -1.0)] {
            let land = edge + side * (2.0 * hw + MARGIN);
            if land >= b.x0 && land <= b.x1 {
                return Some(Link::Drop {
                    to: j,
                    from_x: edge,
                    to_x: land,
                });
            }
        }
    }
    let reach = agent.reach(dy)?;
    // Откуда и куда прыгать: ближайшие точки полок; если полки друг над другом — с места
    // за краем верхней (через сплошную снизу не пройти).
    let (from_x, to_x) = if b.x0 > a.x1 {
        (a.x1, b.x0)
    } else if a.x0 > b.x1 {
        (a.x0, b.x1)
    } else {
        // Полки перекрываются по x: прыгаем с той стороны верхней, где на нижней есть место.
        let right = b.x1 + hw + MARGIN;
        let left = b.x0 - hw - MARGIN;
        if dy > 0.0 && right <= a.x1 {
            (right, b.x1)
        } else if dy > 0.0 && left >= a.x0 {
            (left, b.x0)
        } else {
            return None;
        }
    };
    ((to_x - from_x).abs() <= reach).then_some(Link::Jump {
        to: j,
        from_x,
        to_x,
    })
}

/// Куда ходок идёт и как у него дела.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Going {
    #[default]
    Idle,
    Walking,
    Arrived,
    /// Пути к цели нет (или цель не над полкой).
    NoPath,
}

/// Ходок по пути: помнит, куда летит в прыжке.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walker {
    pub going: Going,
    /// В воздухе после прыжка или спуска: x, где хотел приземлиться.
    air_target: Option<f64>,
}

/// Что делать в этом шаге: бег (−1…1) и прыжок.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steer {
    pub move_x: f64,
    pub jump: bool,
}

/// Насколько близко к точке — «пришёл», единиц сцены.
const CLOSE: f64 = 0.03;

impl Walker {
    /// Шаг ходока в середине `pos` (на земле или нет) к цели `goal`.
    pub fn steer(
        &mut self,
        map: &NavMap,
        agent: &Agent,
        pos: [f64; 2],
        on_ground: bool,
        goal: [f64; 2],
    ) -> Steer {
        let [hw, hh] = agent.half;
        let toward = |x: f64| ((x - pos[0]) / 0.1).clamp(-1.0, 1.0);
        if !on_ground {
            return match self.air_target {
                Some(x) => Steer {
                    move_x: toward(x),
                    jump: false,
                },
                None => Steer::default(),
            };
        }
        self.air_target = None;
        let feet = [pos[0], pos[1] - hh];
        let (Some(here), Some(there)) = (
            map.ledge_under(feet, 0.05, hw),
            map.ledge_under(goal, MAX_DROP, hw),
        ) else {
            self.going = Going::NoPath;
            return Steer::default();
        };
        let Some(path) = map.path(here, pos[0], there) else {
            self.going = Going::NoPath;
            return Steer::default();
        };
        let Some(next) = path.first() else {
            let l = map.ledges[there];
            let x = goal[0].clamp(l.x0, l.x1);
            if (x - pos[0]).abs() < CLOSE {
                self.going = Going::Arrived;
                return Steer::default();
            }
            self.going = Going::Walking;
            return Steer {
                move_x: toward(x),
                jump: false,
            };
        };
        self.going = Going::Walking;
        match *next {
            Link::Drop { from_x, to_x, .. } => {
                // Идёт к краю и дальше: падает сам.
                if (pos[0] - from_x).abs() < CLOSE + hw {
                    self.air_target = Some(to_x);
                }
                Steer {
                    move_x: (to_x - pos[0]).signum(),
                    jump: false,
                }
            }
            Link::Jump { from_x, to_x, .. } => {
                if (pos[0] - from_x).abs() < CLOSE {
                    self.air_target = Some(to_x);
                    Steer {
                        move_x: toward(to_x),
                        jump: true,
                    }
                } else {
                    Steer {
                        move_x: toward(from_x),
                        jump: false,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Aabb;

    fn solid(x0: f64, y0: f64, x1: f64, y1: f64) -> Collider {
        Collider {
            aabb: Aabb {
                min: [x0, y0],
                max: [x1, y1],
            },
            oneway: false,
            id: 0,
            moved: [0.0, 0.0],
            slope: 0.0,
        }
    }

    fn agent() -> Agent {
        Agent {
            half: [0.1, 0.06],
            speed: 1.0,
            jump: 0.5,
            jump_time: 0.3,
            fall: 2.0,
        }
    }

    #[test]
    fn floor_tiles_merge_and_a_block_on_top_cuts_the_ledge() {
        let solids = [
            solid(-2.0, -1.0, 0.0, -0.9),
            solid(0.0, -1.0, 2.0, -0.9),
            // Ящик на полу: над ним своя полка, пол вокруг него разрезан.
            solid(0.5, -0.9, 0.7, -0.7),
        ];
        let map = NavMap::build(&solids, &agent());
        let mut ledges = map.ledges.clone();
        ledges.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        assert_eq!(ledges.len(), 3, "{ledges:?}");
        assert!((ledges[0].x0 - -2.0).abs() < 1e-9 && (ledges[0].x1 - 0.4).abs() < 1e-9);
        assert!((ledges[1].x0 - 0.5).abs() < 1e-9 && (ledges[1].y - -0.7).abs() < 1e-9);
        assert!((ledges[2].x0 - 0.8).abs() < 1e-9 && (ledges[2].x1 - 2.0).abs() < 1e-9);
        // Через ящик: запрыгнуть и спрыгнуть.
        let left = map.ledge_under([-1.0, -0.9], 0.05, 0.1).unwrap();
        let right = map.ledge_under([1.5, -0.9], 0.05, 0.1).unwrap();
        let path = map.path(left, -1.0, right).unwrap();
        assert_eq!(path.len(), 2, "{path:?}");
        assert!(matches!(path[0], Link::Jump { .. }));
    }

    #[test]
    fn too_high_or_too_far_has_no_path() {
        let a = agent();
        assert!(a.reach(0.3).is_some());
        assert!(a.reach(0.45).is_none(), "выше 0,8 прыжка");
        let solids = [
            solid(-2.0, -1.0, -1.0, -0.9),
            // Далеко: разрыв 1,5 при разбеге около 0,5.
            solid(0.5, -1.0, 1.5, -0.9),
        ];
        let map = NavMap::build(&solids, &a);
        assert_eq!(map.path(0, -1.5, 1), None);
        let near = [solid(-2.0, -1.0, -1.0, -0.9), solid(-0.8, -1.0, 0.5, -0.9)];
        let map = NavMap::build(&near, &a);
        assert!(map.path(0, -1.5, 1).is_some(), "разрыв 0,2 перепрыгнуть");
    }

    #[test]
    fn drops_down_only_onto_a_ledge_under_the_edge() {
        let solids = [solid(-1.0, 0.0, 0.0, 0.1), solid(-3.0, -1.0, 3.0, -0.9)];
        let map = NavMap::build(&solids, &agent());
        let top = map.ledge_under([-0.5, 0.1], 0.05, 0.1).unwrap();
        let floor = map.ledge_under([2.0, -0.9], 0.05, 0.1).unwrap();
        let path = map.path(top, -0.5, floor).unwrap();
        assert!(matches!(path[0], Link::Drop { .. }), "{path:?}");
        // Обратно на полку высотой 1 — не допрыгнуть.
        assert_eq!(map.path(floor, 2.0, top), None);
    }

    #[test]
    fn walker_walks_to_the_takeoff_point_then_jumps() {
        let solids = [solid(-2.0, -1.0, -1.0, -0.9), solid(-0.8, -0.8, 0.5, -0.7)];
        let a = agent();
        let map = NavMap::build(&solids, &a);
        let mut w = Walker::default();
        let goal = [0.0, -0.7];
        let s = w.steer(&map, &a, [-1.5, -0.84], true, goal);
        assert!(s.move_x > 0.0 && !s.jump);
        assert_eq!(w.going, Going::Walking);
        let s = w.steer(&map, &a, [-1.0, -0.84], true, goal);
        assert!(s.jump, "у края прыгает");
        let s = w.steer(&map, &a, [-0.9, -0.6], false, goal);
        assert!(
            s.move_x > 0.0 && !s.jump,
            "в воздухе тянет к месту приземления"
        );
        let s = w.steer(&map, &a, [0.0, -0.64], true, goal);
        assert_eq!(s, Steer::default());
        assert_eq!(w.going, Going::Arrived);
    }
}
