//! Система камер (Жн.15): куда смотреть камере игры. Одно правило на всю сцену, плюс
//! зоны: пока герой в зоне, камера ведёт себя, как велит зона.
//!
//! - Без зоны камера идёт за героем с упреждением: смотрит на `lead` вперёд по
//!   направлению, куда он шёл в последний раз.
//! - `Frame` — рамка: камера идёт за героем, но вид не выходит за прямоугольник зоны
//!   (комната, коридор). Меньше вида — середина зоны.
//! - `Fixed` — точка: камера стоит на месте (узкое место, арена, ролик).
//! - `Rail` — рельс: камера ходит по ломаной, к точке, ближайшей к герою.
//!
//! Переход между режимами плавный: окно догоняет цель с общей скоростью `rate`, а
//! приближение каждой зоны (`zoom`) меняется так же плавно. Это чистый расчёт без
//! видеокарты: окно вызывает [`CameraRig::aim`] каждый кадр, тесты — без окна.

/// Режим зоны камеры.
#[derive(Clone, Debug, PartialEq)]
pub enum CameraMode {
    /// Идти за героем, не выходя видом за прямоугольник зоны.
    Frame,
    /// Стоять в точке.
    Fixed([f32; 2]),
    /// Ходить по ломаной к точке, ближайшей к герою.
    Rail(Vec<[f32; 2]>),
}

/// Зона камеры: где действует (`area`: x0, y0, x1, y1), что делает и приближение.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraZone {
    pub area: [f32; 4],
    pub mode: CameraMode,
    pub zoom: Option<f32>,
}

impl CameraZone {
    fn contains(&self, p: [f32; 2]) -> bool {
        let [x0, y0, x1, y1] = self.area;
        p[0] >= x0.min(x1) && p[0] <= x0.max(x1) && p[1] >= y0.min(y1) && p[1] <= y0.max(y1)
    }
}

/// Камера сцены: упреждение, приближение, скорость и зоны.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraRig {
    /// Насколько смотреть вперёд по ходу героя: по x и по y (в долях высоты экрана,
    /// как координаты сцены). У платформера обычно `(0.35, 0)`, сверху — поровну.
    pub lead: [f32; 2],
    /// Приближение вне зон.
    pub zoom: f32,
    /// Как быстро окно догоняет цель, раз в секунду.
    pub rate: f32,
    /// Зоны: действует первая, в которой стоит герой.
    pub zones: Vec<CameraZone>,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            lead: [0.35, 0.0],
            zoom: 1.0,
            rate: 4.0,
            zones: Vec::new(),
        }
    }
}

/// Упреждение, которое помнит, куда герой шёл: стоит — смотрит туда же.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraLook {
    pub dir: [f32; 2],
}

impl CameraLook {
    /// Шаг: направление по скорости героя (по каждой оси свой знак), плавно.
    pub fn update(&mut self, vel: [f32; 2], dt: f32) {
        let k = 1.0 - (-3.0 * dt.max(0.0)).exp();
        for (d, v) in self.dir.iter_mut().zip(vel) {
            if v.abs() > 0.15 {
                *d += (v.signum() - *d) * k;
            }
        }
    }
}

/// Ближайшая к `p` точка ломаной.
fn on_rail(points: &[[f32; 2]], p: [f32; 2]) -> Option<[f32; 2]> {
    let mut best: Option<([f32; 2], f32)> = None;
    let mut consider = |q: [f32; 2]| {
        let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((q, d));
        }
    };
    if let [only] = points {
        consider(*only);
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let len2 = ab[0] * ab[0] + ab[1] * ab[1];
        let t = if len2 > 1e-12 {
            (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        consider([a[0] + ab[0] * t, a[1] + ab[1] * t]);
    }
    best.map(|(q, _)| q)
}

/// Середина вида на отрезке `[lo, hi]` с половиной вида `half`: вид не выходит за края;
/// отрезок меньше вида — его середина.
fn clamp_view(c: f32, lo: f32, hi: f32, half: f32) -> f32 {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    if hi - lo <= 2.0 * half {
        (lo + hi) * 0.5
    } else {
        c.clamp(lo + half, hi - half)
    }
}

impl CameraRig {
    /// Зона, в которой стоит герой.
    pub fn zone(&self, hero: [f32; 2]) -> Option<&CameraZone> {
        self.zones.iter().find(|z| z.contains(hero))
    }

    /// Куда смотреть: середина вида и приближение. `aspect` — ширина окна к высоте
    /// (вид по высоте — от −1 до 1 делённое на приближение).
    pub fn aim(&self, hero: [f32; 2], look: CameraLook, aspect: f32) -> ([f32; 2], f32) {
        let zone = self.zone(hero);
        let zoom = zone.and_then(|z| z.zoom).unwrap_or(self.zoom).max(0.05);
        let lead = [
            hero[0] + look.dir[0] * self.lead[0] / zoom,
            hero[1] + look.dir[1] * self.lead[1] / zoom,
        ];
        let Some(z) = zone else {
            return (lead, zoom);
        };
        let center = match &z.mode {
            CameraMode::Fixed(at) => *at,
            CameraMode::Rail(points) => on_rail(points, lead).unwrap_or(lead),
            CameraMode::Frame => {
                let [x0, y0, x1, y1] = z.area;
                let half = [aspect.max(1e-3) / zoom, 1.0 / zoom];
                [
                    clamp_view(lead[0], x0, x1, half[0]),
                    clamp_view(lead[1], y0, y1, half[1]),
                ]
            }
        };
        (center, zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    /// Упреждение: камера смотрит вперёд по ходу и помнит его, когда герой встал.
    #[test]
    fn camera_leads_where_the_hero_went() {
        let rig = CameraRig::default();
        let mut look = CameraLook::default();
        for _ in 0..200 {
            look.update([1.0, 0.0], 1.0 / 60.0);
        }
        let (c, _) = rig.aim([2.0, 0.0], look, 16.0 / 9.0);
        assert!((c[0] - 2.35).abs() < 0.01, "впереди: {c:?}");
        look.update([0.0, 0.0], 1.0);
        assert!(
            rig.aim([2.0, 0.0], look, 16.0 / 9.0).0[0] > 2.3,
            "стоит — смотрит туда же"
        );
        for _ in 0..200 {
            look.update([-1.0, 0.0], 1.0 / 60.0);
        }
        assert!(
            rig.aim([2.0, 0.0], look, 16.0 / 9.0).0[0] < 1.7,
            "повернул — и камера"
        );
    }

    /// Рамка не выпускает вид за комнату; точка стоит; рельс — ближайшая точка.
    #[test]
    fn zones_frame_fix_and_rail() {
        let rig = CameraRig {
            lead: [0.0, 0.0],
            zoom: 1.0,
            rate: 4.0,
            zones: vec![
                CameraZone {
                    area: [0.0, -1.0, 6.0, 1.5],
                    mode: CameraMode::Frame,
                    zoom: None,
                },
                CameraZone {
                    area: [6.0, -1.0, 9.0, 1.0],
                    mode: CameraMode::Fixed([7.5, 0.2]),
                    zoom: Some(1.5),
                },
                CameraZone {
                    area: [9.0, -1.0, 20.0, 1.0],
                    mode: CameraMode::Rail(vec![[10.0, 0.0], [20.0, 2.0]]),
                    zoom: None,
                },
            ],
        };
        let a = 2.0;
        let look = CameraLook::default();
        // Комната от 0 до 6 по x, вид шириной 4: середина вида — от 2 до 4.
        assert!(near(rig.aim([0.5, 0.0], look, a).0, [2.0, 0.0]));
        assert!(near(rig.aim([3.0, 0.0], look, a).0, [3.0, 0.0]));
        assert!(near(rig.aim([5.9, 0.0], look, a).0, [4.0, 0.0]));
        assert_eq!(rig.aim([7.0, 0.0], look, a), ([7.5, 0.2], 1.5));
        let (r, _) = rig.aim([15.0, 0.0], look, a);
        assert!(
            (r[1] - (r[0] - 10.0) * 0.2).abs() < 1e-4,
            "на рельсе: {r:?}"
        );
        assert!(
            near(rig.aim([30.0, 0.0], look, a).0, [30.0, 0.0]),
            "вне зон — за героем"
        );
    }
}
