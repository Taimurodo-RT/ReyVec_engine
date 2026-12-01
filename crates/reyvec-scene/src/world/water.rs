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
}

/// Вода сцены.
#[derive(Resource, Default)]
pub(super) struct WaterRes {
    pub(super) list: Vec<WaterBody>,
    /// Сглаженное время воды за шаг, мс.
    pub(super) step_ms: f64,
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
            list.push(WaterBody {
                water,
                color: e.color.0,
                depth: e.depth,
            });
        }
        Ok(WaterRes { list, step_ms: 0.0 })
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

/// Шаг воды на время шага логики (в стоп-кадре вода стоит).
pub(super) fn water_step(phys: Res<PhysicsRes>, mut water: ResMut<WaterRes>) {
    let dt = phys.dt as f32;
    if dt <= 0.0 || water.list.is_empty() {
        return;
    }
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
