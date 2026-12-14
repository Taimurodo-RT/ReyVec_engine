//! G / R / S: слой ведут мышью без кнопок (как в Blender). G — сдвиг в плоскости экрана,
//! R — поворот вокруг вертикали, S — размер целиком. Щелчок или Enter — готово, Esc или
//! правая кнопка — отмена. Всё ведение — одна отмена.
//!
//! Ручки на модели (`handles`) ведут слой так же, только пока держат кнопку мыши: стрелка
//! оси — сдвиг вдоль оси, кольцо — размер.

use glam::{Vec2, Vec3};
use reyvec_sdf::{Camera3D, Shape3};

use crate::fields;
use crate::ui::{position, with_position};

/// Градусов поворота на точку мыши.
const TURN_PER_POINT: f32 = 0.5;
/// Размер: множитель e^(точки · это).
const SCALE_PER_POINT: f32 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Move,
    Turn,
    Scale,
    /// Сдвиг вдоль оси модели (0 — X, 1 — Y, 2 — Z): `per_meter` — точек экрана на метр
    /// вдоль этой оси на глубине слоя.
    Axis {
        axis: usize,
        per_meter: f32,
    },
    /// Размер кольцом радиуса `radius` точек: край кольца там, где мышь.
    Ring {
        radius: f32,
    },
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Сдвиг (G)",
            Self::Turn => "Поворот (R)",
            Self::Scale => "Размер (S)",
            Self::Axis { axis, .. } => ["Сдвиг по X", "Сдвиг по Y", "Сдвиг по Z"][axis.min(2)],
            Self::Ring { .. } => "Размер",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grab {
    pub kind: Kind,
    pub id: u32,
    /// Форма слоя до ведения (для отмены и отсчёта).
    pub start: Shape3,
    /// Сколько мышь прошла с начала, точки интерфейса (y вниз). У ручек с направлением —
    /// только `x`: путь вдоль этого направления.
    pub moved: Vec2,
    /// Направление на экране (единичное), вдоль которого считают путь мыши; нет —
    /// мышь двигает свободно.
    pub along: Option<Vec2>,
    /// Ведут ручкой, пока держат кнопку мыши (иначе — клавишей до щелчка).
    pub by_drag: bool,
}

impl Grab {
    pub fn new(kind: Kind, id: u32, start: Shape3) -> Self {
        Self {
            kind,
            id,
            start,
            moved: Vec2::ZERO,
            along: None,
            by_drag: false,
        }
    }

    /// Ведение ручкой: путь мыши считается вдоль `along`, если оно есть.
    pub fn by_handle(kind: Kind, id: u32, start: Shape3, along: Option<Vec2>) -> Self {
        Self {
            along: along.map(|a| a.normalize_or_zero()),
            by_drag: true,
            ..Self::new(kind, id, start)
        }
    }

    /// Мышь сдвинулась на `d` точек.
    pub fn feed(&mut self, d: Vec2) {
        match self.along {
            Some(a) => self.moved.x += d.dot(a),
            None => self.moved += d,
        }
    }

    /// Форма слоя сейчас. `camera` — камера окна, `per_point` — метров на точку экрана на
    /// глубине слоя.
    pub fn shape(&self, camera: &Camera3D, per_point: f32) -> Shape3 {
        match self.kind {
            Kind::Move => {
                let at = Vec3::from(position(&self.start).unwrap_or([0.0; 3]));
                let d = (camera.right() * self.moved.x - camera.up() * self.moved.y) * per_point;
                with_position(&self.start, (at + d).to_array())
            }
            Kind::Turn => {
                let mut t = fields::turn(&self.start).unwrap_or([0.0; 3]);
                t[1] += self.moved.x * TURN_PER_POINT;
                fields::with_turn(&self.start, t)
            }
            Kind::Scale => scaled(&self.start, (self.moved.x * SCALE_PER_POINT).exp()),
            Kind::Axis { axis, per_meter } => {
                let at = Vec3::from(position(&self.start).unwrap_or([0.0; 3]));
                let mut d = Vec3::ZERO;
                d[axis.min(2)] = self.moved.x / per_meter.max(1e-6);
                with_position(&self.start, (at + d).to_array())
            }
            Kind::Ring { radius } => {
                let r = radius.max(1.0);
                let f = ((r + self.moved.x) / r).max(0.05);
                scaled(&self.start, f)
            }
        }
    }
}

/// Все размеры формы, умноженные на `f`.
fn scaled(shape: &Shape3, f: f32) -> Shape3 {
    let mut s = shape.clone();
    for (k, (_, v)) in fields::sizes(shape).iter().enumerate() {
        s = fields::with_size(&s, k, v * f);
    }
    s
}

/// Метров на точку экрана на глубине `p` (перспектива с углом камеры).
pub fn per_point(camera: &Camera3D, p: Vec3, view_height: f32) -> f32 {
    let depth = (p - camera.eye).dot(camera.forward()).max(camera.near);
    let seen = match camera.projection {
        reyvec_sdf::Projection::Perspective { fov_y } => depth * 2.0 * (fov_y * 0.5).tan(),
        reyvec_sdf::Projection::Orthographic { height } => height,
    };
    seen / view_height.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer() -> Shape3 {
        Shape3::Sphere { radius: 0.2 }.placed([0.0, 0.5, 0.0], [0.0; 3])
    }

    #[test]
    fn move_follows_the_mouse_on_screen() {
        let camera = Camera3D::looking_at(Vec3::new(0.0, 0.5, 3.0), Vec3::new(0.0, 0.5, 0.0));
        let mut g = Grab::new(Kind::Move, 1, layer());
        g.moved = Vec2::new(100.0, -50.0);
        let s = g.shape(&camera, 0.01);
        let at = position(&s).unwrap();
        // Камера смотрит вдоль −Z: вправо — +X, мышь вверх (y меньше) — +Y.
        assert!(
            (at[0] - 1.0).abs() < 1e-4 && (at[1] - 1.0).abs() < 1e-4,
            "{at:?}"
        );
        assert!(at[2].abs() < 1e-4);
    }

    #[test]
    fn turn_and_scale() {
        let camera = Camera3D::default();
        let mut g = Grab::new(Kind::Turn, 1, layer());
        g.moved = Vec2::new(90.0, 0.0);
        assert_eq!(
            fields::turn(&g.shape(&camera, 0.01)),
            Some([0.0, 45.0, 0.0])
        );
        let mut g = Grab::new(Kind::Scale, 1, layer());
        g.moved = Vec2::new(-1000.0, 0.0);
        let r = fields::sizes(&g.shape(&camera, 0.01))[0].1;
        assert!(r < 0.2 && r > 0.0);
        g.moved = Vec2::ZERO;
        assert_eq!(g.shape(&camera, 0.01), layer());
    }

    #[test]
    fn handles_move_along_an_axis_and_ring_scales() {
        let camera = Camera3D::default();
        // Стрелка Y на экране смотрит вверх, 100 точек на метр: мышь на 30 точек вверх и
        // на 50 вбок — слой поднялся на 0,3 м, вбок не ушёл.
        let mut g = Grab::by_handle(
            Kind::Axis {
                axis: 1,
                per_meter: 100.0,
            },
            1,
            layer(),
            Some(Vec2::new(0.0, -2.0)),
        );
        g.feed(Vec2::new(50.0, -30.0));
        let at = position(&g.shape(&camera, 0.01)).unwrap();
        assert!(
            (at[1] - 0.8).abs() < 1e-5 && at[0] == 0.0 && at[2] == 0.0,
            "{at:?}"
        );

        // Кольцо 40 точек: мышь на 40 наружу — вдвое больше, на 30 внутрь — вчетверо меньше.
        let mut g = Grab::by_handle(Kind::Ring { radius: 40.0 }, 1, layer(), Some(Vec2::X));
        g.feed(Vec2::new(40.0, 7.0));
        let r = fields::sizes(&g.shape(&camera, 0.01))[0].1;
        assert!((r - 0.4).abs() < 1e-5, "{r}");
        g.feed(Vec2::new(-70.0, 0.0));
        let r = fields::sizes(&g.shape(&camera, 0.01))[0].1;
        assert!((r - 0.05).abs() < 1e-5, "{r}");
        // Сквозь середину кольцо не выворачивает: размер не меньше 5 %.
        g.feed(Vec2::new(-500.0, 0.0));
        assert!(fields::sizes(&g.shape(&camera, 0.01))[0].1 > 0.0);
    }

    #[test]
    fn per_point_grows_with_depth() {
        let camera = Camera3D::looking_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO);
        let near = per_point(&camera, Vec3::new(0.0, 0.0, 4.0), 600.0);
        let far = per_point(&camera, Vec3::ZERO, 600.0);
        assert!((far / near - 5.0).abs() < 1e-3);
    }
}
