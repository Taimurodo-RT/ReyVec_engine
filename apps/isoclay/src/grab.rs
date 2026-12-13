//! G / R / S: слой ведут мышью без кнопок (как в Blender). G — сдвиг в плоскости экрана,
//! R — поворот вокруг вертикали, S — размер целиком. Щелчок или Enter — готово, Esc или
//! правая кнопка — отмена. Всё ведение — одна отмена.

use glam::{Vec2, Vec3};
use reyvec_sdf::{Camera3D, Shape3};

use crate::fields;
use crate::ui::{position, with_position};

/// Градусов поворота на точку мыши.
const TURN_PER_POINT: f32 = 0.5;
/// Размер: множитель e^(точки · это).
const SCALE_PER_POINT: f32 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Turn,
    Scale,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Move => "Сдвиг (G)",
            Self::Turn => "Поворот (R)",
            Self::Scale => "Размер (S)",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grab {
    pub kind: Kind,
    pub id: u32,
    /// Форма слоя до ведения (для отмены и отсчёта).
    pub start: Shape3,
    /// Сколько мышь прошла с начала, точки интерфейса (y вниз).
    pub moved: Vec2,
}

impl Grab {
    pub fn new(kind: Kind, id: u32, start: Shape3) -> Self {
        Self {
            kind,
            id,
            start,
            moved: Vec2::ZERO,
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
            Kind::Scale => {
                let f = (self.moved.x * SCALE_PER_POINT).exp();
                let mut s = self.start.clone();
                for (k, (_, v)) in fields::sizes(&self.start).iter().enumerate() {
                    s = fields::with_size(&s, k, v * f);
                }
                s
            }
        }
    }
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
    fn per_point_grows_with_depth() {
        let camera = Camera3D::looking_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO);
        let near = per_point(&camera, Vec3::new(0.0, 0.0, 4.0), 600.0);
        let far = per_point(&camera, Vec3::ZERO, 600.0);
        assert!((far / near - 5.0).abs() < 1e-3);
    }
}
