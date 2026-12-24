//! Свет на процессоре (Жн.18): сколько света ламп в точке. Правило то же, что у теней в
//! кадре (`reyvec-gpu/shaders/light.slang`, `fs_main`): лампа или трубка светит до
//! `reach` и гаснет к краю как `(1 − r²)²`, свет издалека не гаснет; фигуры слоёв с
//! тенью (`shadow: true`) загораживают источник, а точка внутри такой фигуры освещена.
//! Отличие одно: край тени здесь резкий (мягкая полутень шейдера не считается), этого
//! хватает датчикам и скриптам — «светло тут или темно».
//!
//! Датчик света (`light_sensor`) сравнивает свет со своим `level` каждый шаг и шлёт
//! `Lit` или `Dark`, когда сторона поменялась. Скрипты спрашивают `scene.light(x, y)`.

use std::collections::HashMap;
use std::sync::Arc;

use bevy_ecs::prelude::*;
use reyvec_frame::{LightKind, SceneLight};
use reyvec_vector::kurbo::{self, Shape as _};
use reyvec_vector::{Affine, BezPath, ShapeId, ShapeLibrary};

use super::draw::place_light;
use super::{GlobalPlacement, LightSource, VectorShape};

/// Контуры фигур сцены (для теней на процессоре): берутся из библиотеки при сборке мира.
#[derive(Resource, Default, Clone)]
pub(super) struct Outlines(pub(super) HashMap<ShapeId, Arc<BezPath>>);

impl Outlines {
    /// Контуры всех фигур мира, у которых они есть в библиотеке.
    pub(super) fn gather(world: &mut World, library: &ShapeLibrary) {
        let mut map = HashMap::new();
        let mut q = world.query::<&VectorShape>();
        for s in q.iter(world) {
            if let Some(shape) = library.shape(s.id) {
                map.entry(s.id)
                    .or_insert_with(|| Arc::new(shape.path.clone()));
            }
        }
        world.insert_resource(Outlines(map));
    }
}

/// Датчик света на предмете.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct LightSensor {
    pub(super) at: [f32; 2],
    pub(super) level: f32,
    pub(super) lit: bool,
}

/// Что загораживает свет: контур в своих координатах и рамка в мире.
struct Caster {
    inverse: Affine,
    bounds: kurbo::Rect,
    path: Arc<BezPath>,
}

impl Caster {
    fn holds(&self, p: kurbo::Point) -> bool {
        self.bounds.contains(p) && self.path.contains(self.inverse * p)
    }
}

/// Снимок света мира: источники и то, что отбрасывает тень.
pub(crate) struct LightProbe {
    lights: Vec<SceneLight>,
    casters: Vec<Caster>,
}

/// Шаг вдоль луча к источнику: мельче самых тонких фигур уровня (стенок 0,04).
const STEP: f64 = 0.01;

impl LightProbe {
    pub(super) fn of(world: &mut World) -> Self {
        let mut q = world.query::<(&LightSource, &GlobalPlacement)>();
        let lights = q
            .iter(world)
            .filter(|(_, g)| !g.hidden)
            .map(|(l, g)| place_light(&l.light, g))
            .chain(
                world
                    .get_resource::<super::beams::BeamLights>()
                    .into_iter()
                    .flat_map(|b| b.0.iter().copied()),
            )
            .collect::<Vec<_>>();
        let outlines = world
            .get_resource::<Outlines>()
            .cloned()
            .unwrap_or_default();
        let mut q = world.query::<(&VectorShape, &GlobalPlacement)>();
        let casters = q
            .iter(world)
            .filter(|(_, g)| g.shadow && !g.hidden && g.opacity > 0.0)
            .filter_map(|(s, g)| {
                let path = outlines.0.get(&s.id)?.clone();
                let bounds = g.affine.transform_rect_bbox(path.bounding_box());
                Some(Caster {
                    inverse: g.affine.inverse(),
                    bounds,
                    path,
                })
            })
            .collect();
        Self { lights, casters }
    }

    /// Свет ламп в точке: сумма яркостей (как видит глаз, без общего света сцены).
    pub(crate) fn at(&self, p: [f64; 2]) -> f64 {
        let at = kurbo::Point::new(p[0], p[1]);
        let inside = self.casters.iter().any(|c| c.holds(at));
        let mut sum = 0.0;
        for l in &self.lights {
            let (dir, dist, fade) = match l.kind {
                LightKind::Local => {
                    let a = kurbo::Point::new(f64::from(l.a[0]), f64::from(l.a[1]));
                    let b = kurbo::Point::new(f64::from(l.b[0]), f64::from(l.b[1]));
                    let ab = b - a;
                    let k = ((at - a).dot(ab) / ab.hypot2().max(1e-16)).clamp(0.0, 1.0);
                    let v = a + ab * k - at;
                    let dist = v.hypot();
                    let reach = f64::from(l.reach);
                    if dist >= reach {
                        continue;
                    }
                    let r = dist / reach;
                    (v / dist.max(1e-9), dist, (1.0 - r * r) * (1.0 - r * r))
                }
                LightKind::Directional => (
                    kurbo::Vec2::new(f64::from(l.a[0]), f64::from(l.a[1])),
                    f64::from(l.reach),
                    1.0,
                ),
            };
            if !inside && self.blocked(at, dir, dist) {
                continue;
            }
            let [r, g, b] = l.color.map(f64::from);
            sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) * fade;
        }
        sum
    }

    /// Где луч из `at` вдоль единичного `dir` впервые входит в фигуру с тенью (не дальше
    /// `max`): лучам зеркал (Жн.19) — они останавливаются о такие фигуры.
    pub(super) fn first_caster(&self, at: [f64; 2], dir: [f64; 2], max: f64) -> Option<f64> {
        let at = kurbo::Point::new(at[0], at[1]);
        let dir = kurbo::Vec2::new(dir[0], dir[1]);
        let span = kurbo::Rect::from_points(at, at + dir * max);
        let near: Vec<&Caster> = self
            .casters
            .iter()
            .filter(|c| {
                let b = c.bounds;
                b.x0 <= span.x1 && span.x0 <= b.x1 && b.y0 <= span.y1 && span.y0 <= b.y1
            })
            .collect();
        if near.is_empty() {
            return None;
        }
        let mut t = STEP;
        while t < max {
            let p = at + dir * t;
            if near.iter().any(|c| c.holds(p)) {
                return Some(t);
            }
            t += STEP;
        }
        None
    }

    /// Луч из `at` в сторону `dir` длиной `dist` задевает фигуру с тенью.
    fn blocked(&self, at: kurbo::Point, dir: kurbo::Vec2, dist: f64) -> bool {
        let end = at + dir * dist;
        let span = kurbo::Rect::from_points(at, end);
        let near: Vec<&Caster> = self
            .casters
            .iter()
            .filter(|c| {
                let b = c.bounds;
                b.x0 <= span.x1 && span.x0 <= b.x1 && b.y0 <= span.y1 && span.y0 <= b.y1
            })
            .collect();
        if near.is_empty() {
            return false;
        }
        let mut t = STEP;
        while t < dist {
            let p = at + dir * t;
            if near.iter().any(|c| c.holds(p)) {
                return true;
            }
            t += STEP;
        }
        false
    }
}

/// Датчики света: сторона поменялась — сигнал.
pub(super) fn light_sensors(world: &mut World) -> Vec<(Entity, reyvec_frame::Signal)> {
    let mut q = world.query::<(Entity, &LightSensor, &GlobalPlacement)>();
    let sensors: Vec<(Entity, LightSensor, [f32; 2])> = q
        .iter(world)
        .map(|(e, s, g)| (e, *s, g.point(s.at)))
        .collect();
    if sensors.is_empty() {
        return Vec::new();
    }
    let probe = LightProbe::of(world);
    let mut fired = Vec::new();
    for (e, s, p) in sensors {
        let lit = probe.at([f64::from(p[0]), f64::from(p[1])]) >= f64::from(s.level);
        if lit != s.lit {
            if let Some(mut s) = world.get_mut::<LightSensor>(e) {
                s.lit = lit;
            }
            use reyvec_frame::Signal;
            fired.push((e, if lit { Signal::Lit } else { Signal::Dark }));
        }
    }
    fired
}

/// Свет в точке для скриптов (`scene.light`).
pub(super) fn light_fn(world: &mut World) -> reyvec_script::LightFn {
    let probe = LightProbe::of(world);
    Box::new(move |p| probe.at(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(casters: Vec<kurbo::Rect>) -> LightProbe {
        LightProbe {
            lights: vec![SceneLight {
                kind: LightKind::Local,
                a: [0.0, 0.0],
                b: [0.0, 0.0],
                color: [1.0, 1.0, 1.0],
                reach: 2.0,
                softness: 0.05,
            }],
            casters: casters
                .into_iter()
                .map(|r| Caster {
                    inverse: Affine::IDENTITY,
                    bounds: r,
                    path: Arc::new(r.to_path(1e-6)),
                })
                .collect(),
        }
    }

    /// Свет гаснет к краю, как в шейдере: `(1 − r²)²`; за краем его нет.
    #[test]
    fn light_fades_like_the_shader() {
        let p = probe(Vec::new());
        assert!((p.at([0.0, 0.0]) - 1.0).abs() < 1e-9);
        let r: f64 = 0.5;
        assert!((p.at([1.0, 0.0]) - (1.0 - r * r).powi(2)).abs() < 1e-9);
        assert_eq!(p.at([2.5, 0.0]), 0.0);
    }

    /// Фигура с тенью между лампой и точкой загораживает свет; внутри фигуры светло.
    #[test]
    fn a_shadow_caster_blocks_the_lamp() {
        let wall = kurbo::Rect::new(0.4, -0.2, 0.44, 0.2);
        let p = probe(vec![wall]);
        assert_eq!(p.at([1.0, 0.0]), 0.0, "за стенкой темно");
        assert!(p.at([1.0, 0.5]) > 0.0, "мимо стенки светло");
        assert!(
            p.at([0.42, 0.0]) > 0.0,
            "в самой стенке светло, как в кадре"
        );
    }
}
