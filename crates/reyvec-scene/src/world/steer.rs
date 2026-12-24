//! Поведения движения (Жн.13): кто ходит сам — спутник, житель, враг. Каждый шаг
//! действие (`SteerAct`) выбирает точку, куда идти: сама точка (`Goto`), цель (`Follow`),
//! точка на нужном расстоянии от цели (`Keep`), точка на круге вокруг цели (`Circle`),
//! очередная точка обхода (`Patrol`), точка прочь от цели (`Flee`). Дальше путь по
//! области `walk` сцены (Жн.12), если она есть, иначе напрямую; предмет сдвигается к
//! первой точке пути со своей скоростью. Тяжести и столкновений нет: область `walk`
//! сама не пускает в стены. В сцене с глубиной (`walk.near`, `walk.far`) размер
//! меняется, как у героя по щелчку.
//!
//! Враг с поведением (`steer` и `target` у одного предмета, Жн.16) ходит своим телом:
//! поведение задаёт ему направление, а тело летает без тяжести (`fly`), упирается в
//! стены и отлетает от ударов героя.

use super::*;
use crate::SteerAct;

/// Ходит сам: скорость, действие, номер точки обхода и угол на круге.
#[derive(Component, Clone, Debug)]
pub(super) struct Steer {
    pub(super) speed: f64,
    pub(super) act: SteerAct,
    pub(super) next: usize,
    pub(super) angle: f64,
}

/// Ближе этого — дошёл.
const NEAR: f64 = 0.03;

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Куда идти на этом шаге: точка или `None` — стоять.
fn goal(
    s: &mut Steer,
    at: [f64; 2],
    target: impl Fn(&str) -> Option<[f64; 2]>,
    dt: f64,
) -> Option<[f64; 2]> {
    match &s.act {
        SteerAct::Goto { at: p } => Some([p.0, p.1]),
        SteerAct::Follow { to, near } => {
            let t = target(to)?;
            (dist(at, t) > *near).then_some(t)
        }
        SteerAct::Keep { to, near, far } => {
            let t = target(to)?;
            let d = dist(at, t);
            if d > *far {
                Some(t)
            } else if d < *near {
                let k = (near - d + 0.2) / d.max(1e-6);
                Some([at[0] + (at[0] - t[0]) * k, at[1] + (at[1] - t[1]) * k])
            } else {
                None
            }
        }
        SteerAct::Circle { to, r } => {
            let t = target(to)?;
            let r = r.max(0.05);
            s.angle += s.speed / r * dt;
            Some([t[0] + r * s.angle.cos(), t[1] + r * s.angle.sin()])
        }
        SteerAct::Patrol { points } => {
            if points.is_empty() {
                return None;
            }
            let i = s.next % points.len();
            let p = [points[i].0, points[i].1];
            if dist(at, p) < NEAR {
                s.next = (i + 1) % points.len();
            }
            let p = points[s.next % points.len()];
            Some([p.0, p.1])
        }
        SteerAct::Flee { to, far } => {
            let t = target(to)?;
            let d = dist(at, t);
            (d < *far).then(|| {
                let k = 1.0 / d.max(1e-6);
                [at[0] + (at[0] - t[0]) * k, at[1] + (at[1] - t[1]) * k]
            })
        }
    }
}

/// Шаг поведений движения.
pub(super) fn steer(
    phys: Res<PhysicsRes>,
    walk: Res<super::walking::WalkRes>,
    players: Query<&Player>,
    named: Query<(&Name, &GlobalPlacement), Without<Steer>>,
    mut movers: Query<(
        &mut Steer,
        &mut Placement,
        &GlobalPlacement,
        Option<&mut Target>,
    )>,
) {
    let dt = phys.step_dt;
    if dt <= 0.0 || movers.is_empty() {
        return;
    }
    let hero = players.iter().find(|p| p.controlled).map(|p| p.body.pos);
    let target = |name: &str| -> Option<[f64; 2]> {
        if name == "герой" {
            return hero;
        }
        named
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, g)| {
                let c = g.affine.translation();
                [c.x, c.y]
            })
    };
    for (mut s, mut place, g, mut body) in &mut movers {
        if g.hidden {
            continue;
        }
        let at = match &body {
            Some(t) => t.dummy.body.pos,
            None => place.at,
        };
        if let Some(t) = body.as_deref_mut() {
            t.dummy.fly = true;
            t.dummy.tuning.speed = s.speed.max(0.0);
            t.dummy.intent.x = 0.0;
            t.dummy.fly_y = 0.0;
        }
        let Some(to) = goal(&mut s, at, target, dt) else {
            continue;
        };
        let to = walk.area.as_ref().map_or(to, |a| a.nearest(to));
        let next = match walk.area.as_ref() {
            Some(a) => a.find(at, to).and_then(|p| p.get(1).copied()).unwrap_or(at),
            None => to,
        };
        let d = dist(at, next);
        if d < 1e-6 {
            continue;
        }
        if let Some(t) = body.as_deref_mut() {
            // Своим телом: направление, у конца пути — медленнее, чтобы не дрожать.
            let slow = (d / (s.speed * 0.1).max(1e-6)).min(1.0);
            t.dummy.intent.x = (next[0] - at[0]) / d * slow;
            t.dummy.fly_y = (next[1] - at[1]) / d * slow;
            continue;
        }
        let step = (s.speed * dt).min(d);
        place.at = [
            at[0] + (next[0] - at[0]) / d * step,
            at[1] + (next[1] - at[1]) / d * step,
        ];
        if let Some(k) = walk.scale_at(place.at[1]) {
            place.scale = k;
            place.depth = super::walking::depth_at(place.at[1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steer(act: SteerAct) -> Steer {
        Steer {
            speed: 1.0,
            act,
            next: 0,
            angle: 0.0,
        }
    }

    /// Следовать — пока далеко; держать дистанцию — отходить, если близко; убегать —
    /// прочь от цели; обход — к следующей точке, дойдя до текущей.
    #[test]
    fn acts_choose_where_to_go() {
        let hero = |_: &str| Some([1.0, 0.0]);
        let mut f = steer(SteerAct::Follow {
            to: "герой".into(),
            near: 0.5,
        });
        assert_eq!(goal(&mut f, [0.0, 0.0], hero, 0.1), Some([1.0, 0.0]));
        assert_eq!(goal(&mut f, [0.7, 0.0], hero, 0.1), None);
        let mut k = steer(SteerAct::Keep {
            to: "герой".into(),
            near: 0.5,
            far: 1.5,
        });
        let away = goal(&mut k, [0.8, 0.0], hero, 0.1).unwrap();
        assert!(away[0] < 0.8, "отходит: {away:?}");
        assert_eq!(goal(&mut k, [0.0, 0.0], hero, 0.1), None, "в самый раз");
        let mut fl = steer(SteerAct::Flee {
            to: "герой".into(),
            far: 2.0,
        });
        assert!(goal(&mut fl, [0.5, 0.0], hero, 0.1).unwrap()[0] < 0.5);
        let mut p = steer(SteerAct::Patrol {
            points: vec![(0.0, 0.0), (1.0, 0.0)],
        });
        assert_eq!(goal(&mut p, [0.0, 0.0], hero, 0.1), Some([1.0, 0.0]));
        let mut c = steer(SteerAct::Circle {
            to: "герой".into(),
            r: 0.5,
        });
        let a = goal(&mut c, [0.0, 0.0], hero, 0.1).unwrap();
        assert!((dist(a, [1.0, 0.0]) - 0.5).abs() < 1e-9, "на круге: {a:?}");
    }
}
