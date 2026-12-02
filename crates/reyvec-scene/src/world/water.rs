//! Вода сцены (10.5): водоёмы из файла (`water: [...]`) шагают в шаге логики сразу
//! после физики и рисуются растянутыми квадратами 1×1 и треугольниками, как нитки мягких
//! тел: видеокарта только переставляет одни и те же формы. Вид (10.10): гладкий верх
//! срезами, вода темнее с глубиной, светлая кромка поверхности, брызги каплями.

use super::*;
use reyvec_water::Water;

/// Водоём сцены: вода, цвет и глубина рисования.
pub(super) struct WaterBody {
    pub(super) water: Water,
    pub(super) color: Color,
    pub(super) depth: f64,
    /// Стены клеток 2D из рисунка воды (к ним добавляется земля сцены, 10.7).
    base: Vec<bool>,
}

/// Вода сцены.
#[derive(Resource, Default)]
pub(super) struct WaterRes {
    pub(super) list: Vec<WaterBody>,
    /// Сглаженное время воды за шаг, мс.
    pub(super) step_ms: f64,
    /// Кто был в воде на прошлом шаге (герои и тела по номеру): вошёл — всплеск.
    inside: std::collections::HashSet<u64>,
    /// Зоны (место и поле), по которым посчитано поле клеток воды (10.9).
    zones: Option<Vec<([f64; 4], [f64; 3])>>,
    /// Брызги (10.10): капли летят по дуге и пропадают в воде или через `DROP_LIFE`.
    drops: Vec<Drop>,
    seed: u64,
}

/// Капля брызг: где, скорость, сколько ещё жить, цвет какого водоёма.
#[derive(Clone, Copy, Debug)]
struct Drop {
    at: [f64; 2],
    vel: [f64; 2],
    life: f64,
    body: usize,
}

/// Формы, которыми рисуется вода: квадрат 1×1, треугольник (0,0)–(1,0)–(0,1), круг.
#[derive(Clone, Copy)]
pub(super) struct WaterUnits {
    pub(super) rect: ShapeId,
    pub(super) tri: ShapeId,
    pub(super) circle: ShapeId,
}

impl WaterRes {
    pub(super) fn new(entries: &[crate::WaterEntry]) -> Result<Self, SceneError> {
        let mut list = Vec::with_capacity(entries.len());
        for (k, e) in entries.iter().enumerate() {
            let water = Water::from_desc(&e.method).map_err(|m| {
                let name = if e.name.is_empty() {
                    format!("{}", k + 1)
                } else {
                    format!("«{}»", e.name)
                };
                SceneError::new(format!("вода {name}: {m}"))
            })?;
            let base = match &water {
                Water::Cells(c) => {
                    let [w, h] = c.size();
                    (0..w * h).map(|k| c.is_solid(k % w, k / w)).collect()
                }
                _ => Vec::new(),
            };
            list.push(WaterBody {
                water,
                color: e.color.0,
                depth: e.depth,
                base,
            });
        }
        Ok(WaterRes {
            list,
            step_ms: 0.0,
            inside: Default::default(),
            zones: None,
            drops: Vec::new(),
            seed: 0x9e37_79b9_7f4a_7c15,
        })
    }

    /// Вода поверх фигур на своей глубине (10.10): каждый срез — полосы по глубине
    /// (чем глубже, тем темнее и плотнее), сверху наклонный треугольник до гладкого верха
    /// и светлая кромка по открытой поверхности; капли брызг — кружки.
    pub(super) fn draw(&self, units: Option<WaterUnits>, out: &mut Vec<phys::FreeItem>) {
        let Some(u) = units else {
            return;
        };
        let mut slices = Vec::new();
        for (n, b) in self.list.iter().enumerate() {
            slices.clear();
            b.water.slices(&mut slices);
            let place = GlobalPlacement {
                depth: b.depth,
                group: u64::MAX,
                dynamic: true,
                ..GlobalPlacement::ROOT
            };
            let tints = band_tints(b.color);
            let rect = |x: [f64; 2], y: [f64; 2], tint: Color| phys::FreeItem {
                id: u.rect,
                tint,
                affine: Affine::translate(((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5))
                    * Affine::scale_non_uniform(x[1] - x[0], y[1] - y[0]),
                place,
            };
            for s in &slices {
                let x = [f64::from(s.x[0]), f64::from(s.x[1])];
                let (t0, t1) = (f64::from(s.top[0]), f64::from(s.top[1]));
                let low = t0.min(t1);
                let bottom = f64::from(s.bottom);
                // Полосы: от поверхности (низкого угла) вниз до `BANDS`, глубже — тёмная.
                let mut y = low;
                for (k, &d) in BANDS.iter().chain([f64::INFINITY].iter()).enumerate() {
                    let next = (low - d).max(bottom);
                    if next < y {
                        out.push(rect(x, [next, y], tints[k]));
                    }
                    y = next;
                    if y <= bottom {
                        break;
                    }
                }
                // Наклонный верх: треугольник над низким углом до высокого.
                if (t0 - t1).abs() > 1e-5 {
                    let (a, b, c) = if t0 > t1 {
                        ([x[0], t1], [x[1], t1], [x[0], t0])
                    } else {
                        ([x[1], t0], [x[0], t0], [x[1], t1])
                    };
                    out.push(phys::FreeItem {
                        id: u.tri,
                        tint: tints[0],
                        affine: Affine::new([
                            b[0] - a[0],
                            b[1] - a[1],
                            c[0] - a[0],
                            c[1] - a[1],
                            a[0],
                            a[1],
                        ]),
                        place,
                    });
                }
                if s.open {
                    out.push(phys::segment(
                        u.rect,
                        tints[BANDS.len() + 1],
                        [x[0], t0],
                        [x[1], t1],
                        EDGE,
                        GlobalPlacement {
                            depth: b.depth + 1e-4,
                            ..place
                        },
                    ));
                }
            }
            for d in self.drops.iter().filter(|d| d.body == n) {
                out.push(phys::FreeItem {
                    id: u.circle,
                    tint: tints[BANDS.len() + 1],
                    affine: Affine::translate((d.at[0], d.at[1])) * Affine::scale(DROP),
                    place,
                });
            }
        }
    }

    /// Стены клеток воды там, где земля (10.7): в прямоугольнике `area` (метры) или
    /// везде. Клетка-стена — по рисунку воды или если середина клетки в земле.
    pub(super) fn earth_walls(&mut self, area: Option<[f32; 4]>, solid: &dyn Fn([f32; 2]) -> bool) {
        for b in &mut self.list {
            let Water::Cells(c) = &mut b.water else {
                continue;
            };
            let [w, h] = c.size();
            let (o, s) = (c.origin(), c.cell());
            let range = |lo: f32, hi: f32, o: f32, n: usize| {
                let a = ((lo - o) / s).floor().max(0.0) as usize;
                let z = (((hi - o) / s).ceil().max(0.0) as usize).min(n);
                a..z
            };
            let [x0, y0, x1, y1] =
                area.unwrap_or([o[0], o[1], o[0] + w as f32 * s, o[1] + h as f32 * s]);
            for j in range(y0, y1, o[1], h) {
                for i in range(x0, x1, o[0], w) {
                    let at = [o[0] + (i as f32 + 0.5) * s, o[1] + (j as f32 + 0.5) * s];
                    let wall = b.base[j * w + i] || solid(at);
                    if wall != c.is_solid(i, j) {
                        c.set_solid(i, j, wall);
                    }
                }
            }
        }
    }

    /// Поле зон в клетках воды (10.9): тяжесть и ветер зоны тянут воду. Считается
    /// заново, только когда зоны сдвинулись или поменялись.
    fn apply_zones(&mut self, zones: Vec<([f64; 4], [f64; 3])>) {
        if self.zones.as_ref() == Some(&zones) || (self.zones.is_none() && zones.is_empty()) {
            self.zones = Some(zones);
            return;
        }
        for b in &mut self.list {
            let Water::Cells(c) = &mut b.water else {
                continue;
            };
            let [w, h] = c.size();
            let (o, s) = (c.origin(), c.cell());
            for j in 0..h {
                for i in 0..w {
                    let at = [
                        f64::from(o[0] + (i as f32 + 0.5) * s),
                        f64::from(o[1] + (j as f32 + 0.5) * s),
                    ];
                    let (mut g, mut wind) = (1.0f64, [0.0f64; 2]);
                    for (r, f) in &zones {
                        if at[0] >= r[0] && at[0] <= r[2] && at[1] >= r[1] && at[1] <= r[3] {
                            g *= f[0];
                            wind[0] += f[1];
                            wind[1] += f[2];
                        }
                    }
                    c.set_field(
                        i,
                        j,
                        g as f32,
                        [(wind[0] * WIND_PULL) as f32, (wind[1] * WIND_PULL) as f32],
                    );
                }
            }
        }
        self.zones = Some(zones);
    }

    /// Вода в точке сцены: первый водоём, где точка под поверхностью.
    pub(super) fn sample(&self, at: [f32; 2]) -> Option<reyvec_water::Sample> {
        self.list
            .iter()
            .find_map(|b| b.water.sample([at[0], at[1], 0.0]))
    }

    /// Всплески (10.8): кто вошёл в воду за шаг, толкает поверхность со своей скоростью.
    fn splashes(&mut self, movers: &[(u64, [f64; 2], f64, f64)]) {
        let mut now = std::collections::HashSet::new();
        for &(key, foot, vy, weight) in movers {
            let at = [foot[0] as f32, foot[1] as f32];
            let Some(k) = self
                .list
                .iter()
                .position(|b| b.water.sample([at[0], at[1], 0.0]).is_some())
            else {
                continue;
            };
            now.insert(key);
            if !self.inside.contains(&key) && vy < 0.0 {
                self.list[k]
                    .water
                    .splash(at[0], (vy * weight * SPLASH) as f32);
                let surface = self.list[k]
                    .water
                    .sample([at[0], at[1], 0.0])
                    .map_or(foot[1], |s| f64::from(s.surface));
                self.throw_drops(k, [foot[0], surface], -vy * weight);
            }
        }
        // Вышел из воды — тоже маленький всплеск вверх не нужен: волна уже идёт.
        self.inside = now;
    }

    /// Брызги от всплеска силой `power` (скорость входа × вес): капель тем больше, чем
    /// сильнее удар, летят вверх и в стороны.
    fn throw_drops(&mut self, body: usize, at: [f64; 2], power: f64) {
        let count = ((power * 5.0).round() as usize).min(14);
        if count < 2 {
            return;
        }
        let speed = power.min(3.0);
        for _ in 0..count {
            self.seed = self
                .seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let r = |k: u32| ((self.seed >> (16 + 12 * k)) & 0xfff) as f64 / 4095.0;
            if self.drops.len() >= MAX_DROPS {
                self.drops.remove(0);
            }
            self.drops.push(Drop {
                at: [at[0] + (r(0) - 0.5) * 0.08, at[1] + 0.01],
                vel: [(r(1) - 0.5) * speed * 0.8, (0.35 + 0.45 * r(2)) * speed],
                life: DROP_LIFE * (0.6 + 0.4 * r(3)),
                body,
            });
        }
    }

    /// Капли летят по дуге; упавшая обратно в воду или отжившая пропадает.
    fn step_drops(&mut self, dt: f64) {
        let list = &self.list;
        self.drops.retain_mut(|d| {
            d.vel[1] -= DROP_GRAVITY * dt;
            d.at[0] += d.vel[0] * dt;
            d.at[1] += d.vel[1] * dt;
            d.life -= dt;
            let wet = d.vel[1] < 0.0
                && list.iter().any(|b| {
                    b.water
                        .sample([d.at[0] as f32, d.at[1] as f32, 0.0])
                        .is_some()
                });
            d.life > 0.0 && !wet
        });
    }

    pub(super) fn info(&self) -> Option<crate::WaterInfo> {
        if self.list.is_empty() {
            return None;
        }
        let mut info = crate::WaterInfo {
            bodies: self.list.len(),
            step_ms: self.step_ms,
            ..Default::default()
        };
        for b in &self.list {
            let s = b.water.stats();
            info.cells += s.cells;
            info.awake += s.awake;
        }
        Some(info)
    }
}

/// Ветер зоны (скорость, единиц/с) тянет воду с ускорением во столько раз больше (1/с).
const WIND_PULL: f64 = 4.0;

/// Доля скорости входа в воду, которая уходит в толчок поверхности.
const SPLASH: f64 = 0.35;

/// Полосы глубины (от поверхности, единиц сцены): до первой — цвет воды, дальше темнее.
const BANDS: [f64; 2] = [0.08, 0.3];
/// Толщина светлой кромки поверхности.
const EDGE: f64 = 0.01;
/// Капли брызг: диаметр, сколько живут (с), тяжесть, сколько всего сразу.
const DROP: f64 = 0.016;
const DROP_LIFE: f64 = 1.2;
const DROP_GRAVITY: f64 = 9.81;
const MAX_DROPS: usize = 96;

/// Оттенки воды: по полосам глубины (`BANDS.len() + 1`, темнее и плотнее) и светлый для
/// кромки и капель.
fn band_tints(c: Color) -> [Color; BANDS.len() + 2] {
    let shade = |k: f32, a: f32| Color {
        r: c.r * k,
        g: c.g * k,
        b: c.b * k,
        a: (c.a * a).min(1.0),
    };
    let light = Color {
        r: c.r + (1.0 - c.r) * 0.55,
        g: c.g + (1.0 - c.g) * 0.55,
        b: c.b + (1.0 - c.b) * 0.55,
        a: (c.a + 0.25).min(0.95),
    };
    [shade(1.0, 1.0), shade(0.82, 1.1), shade(0.64, 1.2), light]
}

/// Шаг воды на время шага логики (в стоп-кадре вода стоит).
pub(super) fn water_step(
    phys: Res<PhysicsRes>,
    mut water: ResMut<WaterRes>,
    players: Query<(Entity, &Player)>,
    zones: Query<(&Zone, &GlobalPlacement)>,
) {
    let dt = phys.dt as f32;
    if dt <= 0.0 || water.list.is_empty() {
        return;
    }
    let areas: Vec<([f64; 4], [f64; 3])> = zones
        .iter()
        .map(|(z, g)| {
            let a = z.area(g);
            (
                [a.min[0], a.min[1], a.max[0], a.max[1]],
                [z.field.gravity, z.field.wind[0], z.field.wind[1]],
            )
        })
        .collect();
    water.apply_zones(areas);
    // Кто где: ноги героев и низ тел, скорость вниз, «вес» всплеска по ширине.
    let mut movers: Vec<(u64, [f64; 2], f64, f64)> = players
        .iter()
        .map(|(e, p)| {
            let foot = [p.body.pos[0], p.body.pos[1] - p.tuning.size[1] * 0.5];
            (e.to_bits(), foot, p.body.vel[1], 1.0)
        })
        .collect();
    for (k, &id) in phys.bodies.iter().enumerate() {
        let (Some(b), Some(v)) = (phys.physics.bounds(id), phys.physics.velocity(id)) else {
            continue;
        };
        let foot = [(b.min[0] + b.max[0]) * 0.5, b.min[1]];
        let weight = ((b.max[0] - b.min[0]) / 0.14).clamp(0.3, 2.0);
        movers.push((u64::MAX - k as u64, foot, v[1], weight));
    }
    water.splashes(&movers);
    water.step_drops(f64::from(dt));
    let started = std::time::Instant::now();
    for b in &mut water.list {
        b.water.step(dt);
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    water.step_ms = if water.step_ms == 0.0 {
        ms
    } else {
        water.step_ms * 0.95 + ms * 0.05
    };
}

impl SceneWorld {
    /// Вода в точке сцены (10.5): поверхность, глубина и течение, если точка в воде.
    pub fn water_at(&self, at: [f32; 2]) -> Option<reyvec_water::Sample> {
        self.world
            .resource::<WaterRes>()
            .list
            .iter()
            .find_map(|b| b.water.sample([at[0], at[1], 0.0]))
    }

    /// Сколько капель брызг сейчас в воздухе (10.10).
    pub fn water_drops(&self) -> usize {
        self.world.resource::<WaterRes>().drops.len()
    }
}
