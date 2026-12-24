//! Герои «сверху» и «по щелчку» (Жн.14) и путь по области `walk` (Жн.12).
//!
//! Сверху: клавиши и стик дают направление в восемь сторон, `Body::walk` идёт без
//! тяжести. По щелчку: щелчок мышью (действие «удар» с точкой прицела) — путь по области
//! `walk` сцены ([`reyvec_game::walk::WalkArea`]) от героя к точке; щелчок по «Месту» —
//! путь к нему, а дойдя, герой делает его действие, как по клавише «взять». Клавиши
//! движения путь сбрасывают. Размер героя по щелчку зависит от высоты (`walk.near`,
//! `walk.far`): ближе к низу кадра — крупнее, и глубина тоже (`depth_at`): кто ниже,
//! тот впереди.

use std::sync::Arc;

use super::*;
use reyvec_game::walk::WalkArea;

/// Область ходьбы сцены (`walk`), если есть.
#[derive(Resource, Default, Clone)]
pub(crate) struct WalkRes {
    pub(crate) area: Option<Arc<WalkArea>>,
    pub(crate) desc: Option<crate::WalkDesc>,
}

impl WalkRes {
    pub(super) fn of(file: &crate::SceneFile) -> Self {
        Self {
            area: file
                .walk
                .as_ref()
                .filter(|w| w.area.len() >= 3)
                .map(|w| Arc::new(w.area())),
            desc: file.walk.clone(),
        }
    }

    /// Размер героя на высоте `y`.
    pub(super) fn scale_at(&self, y: f64) -> Option<f64> {
        let d = self.desc.as_ref()?;
        (d.near.is_some() || d.far.is_some()).then(|| d.scale_at(y))
    }
}

/// Глубина того, кто ходит, в сцене с глубиной: чем ниже в кадре, тем ближе (`−10·y`).
/// Неподвижным предметам такой сцены глубину пишут так же — по нижнему краю.
pub(super) fn depth_at(y: f64) -> f64 {
    -10.0 * y
}

/// Камера сцены для кадра (Жн.15).
#[derive(Resource, Default, Clone)]
pub(crate) struct SceneCamera(pub(crate) Option<Arc<reyvec_frame::CameraRig>>);

/// Герой по щелчку дошёл до «Места»: шаг сигналов сделает его действие.
#[derive(Resource, Default, Clone, Copy)]
pub(crate) struct ClickUse(pub(crate) bool);

/// Ближе этого точка пути считается пройденной.
const REACHED: f64 = 0.02;

/// Щелчок в точку `at`: путь героя, а если щёлкнули по «Месту» — к нему.
pub(super) fn click(
    p: &mut Player,
    at: [f64; 2],
    area: Option<&WalkArea>,
    spot: Option<(Entity, [f64; 2])>,
) {
    let (to, goal) = match spot {
        Some((e, stand)) => (stand, Some(e)),
        None => (at, None),
    };
    let from = p.body.pos;
    let mut path = match area {
        Some(a) => a.find(from, to).unwrap_or_default(),
        None => vec![from, to],
    };
    if !path.is_empty() {
        path.remove(0);
    }
    p.path = path;
    p.goal_spot = goal;
}

/// Куда идти герою по щелчку на этом шаге (длина до 1). Дошёл до конца с «Местом» —
/// `true` во втором значении.
pub(super) fn click_dir(p: &mut Player) -> ([f64; 2], bool) {
    while let Some(&q) = p.path.first() {
        let d = (q[0] - p.body.pos[0]).hypot(q[1] - p.body.pos[1]);
        if d > REACHED {
            break;
        }
        p.path.remove(0);
    }
    let Some(&q) = p.path.first() else {
        let arrived = p.goal_spot.take().is_some();
        return ([0.0, 0.0], arrived);
    };
    let v = [q[0] - p.body.pos[0], q[1] - p.body.pos[1]];
    let d = v[0].hypot(v[1]).max(1e-9);
    // У последней точки — плавно, чтобы не проскочить.
    let slow = if p.path.len() == 1 {
        (d / (p.tuning.speed * 0.12).max(1e-6)).min(1.0)
    } else {
        1.0
    };
    ([v[0] / d * slow, v[1] / d * slow], false)
}
