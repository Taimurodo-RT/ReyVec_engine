//! Вода сцены (10.5): водоёмы из файла (`water: [...]`) шагают в шаге логики сразу
//! после физики и рисуются растянутыми квадратами 1×1, как нитки мягких тел: по столбцу
//! клеток — один прямоугольник, видеокарта только переставляет одну и ту же форму.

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
        })
    }

    /// Прямоугольники воды поверх фигур на своей глубине.
    pub(super) fn draw(&self, rect: Option<ShapeId>, out: &mut Vec<phys::FreeItem>) {
        let Some(rect) = rect else {
            return;
        };
        let mut rects = Vec::new();
        for b in &self.list {
            rects.clear();
            b.water.rects(&mut rects);
            let place = GlobalPlacement {
                depth: b.depth,
                group: u64::MAX,
                dynamic: true,
                ..GlobalPlacement::ROOT
            };
            for r in &rects {
                let (w, h) = (f64::from(r[2] - r[0]), f64::from(r[3] - r[1]));
                let at = (f64::from(r[0]) + w * 0.5, f64::from(r[1]) + h * 0.5);
                out.push(phys::FreeItem {
                    id: rect,
                    tint: b.color,
                    affine: Affine::translate(at) * Affine::scale_non_uniform(w, h),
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
            }
        }
        // Вышел из воды — тоже маленький всплеск вверх не нужен: волна уже идёт.
        self.inside = now;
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
}
