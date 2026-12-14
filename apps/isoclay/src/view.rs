//! Камера вокруг модели на подставке: вращение мышью, сдвиг, приближение колесом и
//! «вписать модель в окно».

use glam::Vec3;
use reyvec_sdf::Camera3D;

/// Сколько радиан поворота на точку интерфейса.
const ORBIT_PER_POINT: f32 = 0.008;
/// Сдвиг на точку интерфейса — доля расстояния до середины.
const PAN_PER_POINT: f32 = 0.0015;
/// Наклон: от чуть снизу до почти сверху.
const PITCH_RANGE: (f32, f32) = (-0.35, 1.45);
/// Шаг колеса: во столько раз ближе или дальше.
const ZOOM_STEP: f32 = 0.88;
/// Модель радиусом 1 видна целиком с такого расстояния (угол обзора 60°, с полями).
const FIT_DISTANCE: f32 = 2.4;

/// Камера вокруг точки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// Радиус модели: от него пределы приближения и дальняя плоскость.
    pub radius: f32,
}

impl Orbit {
    /// Камера, в которую целиком видна сфера `center`, `radius`: спереди-сбоку, чуть
    /// сверху.
    pub fn fit(center: Vec3, radius: f32) -> Self {
        let radius = radius.max(0.05);
        Self {
            target: center,
            yaw: 0.6,
            pitch: 0.35,
            distance: radius * FIT_DISTANCE,
            radius,
        }
    }

    /// То же, но угол камеры остаётся прежним.
    pub fn refit(&self, center: Vec3, radius: f32) -> Self {
        Self {
            yaw: self.yaw,
            pitch: self.pitch,
            ..Self::fit(center, radius)
        }
    }

    /// Повернуть на `dx`, `dy` точек интерфейса.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * ORBIT_PER_POINT;
        self.pitch = (self.pitch + dy * ORBIT_PER_POINT).clamp(PITCH_RANGE.0, PITCH_RANGE.1);
    }

    /// Сдвинуть середину вслед за мышью.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let c = self.camera();
        let k = self.distance * PAN_PER_POINT;
        self.target += (-c.right() * dx + c.up() * dy) * k;
    }

    /// Колесо: `steps` вперёд — ближе.
    pub fn zoom(&mut self, steps: f32) {
        let d = self.distance * ZOOM_STEP.powf(steps);
        self.distance = d.clamp(self.radius * 0.05, self.radius * 40.0);
    }

    fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(sy * cp, sp, cy * cp) * self.distance
    }

    pub fn camera(&self) -> Camera3D {
        let mut c = Camera3D::looking_at(self.eye(), self.target);
        c.near = (self.distance * 0.01).max(0.002);
        c.far = (self.distance * 20.0).max(self.radius * 40.0).max(50.0);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_sees_the_whole_model() {
        let o = Orbit::fit(Vec3::new(0.0, 1.0, 0.0), 1.0);
        let c = o.camera();
        // Вся сфера внутри угла обзора: расстояние больше радиуса / sin(половины угла).
        let need = 1.0 / (reyvec_sdf::camera3d::DEFAULT_FOV_Y * 0.5).sin();
        assert!((c.eye - o.target).length() > need);
        assert!(c.near < o.distance - 1.0 && c.far > o.distance + 1.0);
    }

    #[test]
    fn orbit_keeps_distance_and_pitch_limits() {
        let mut o = Orbit::fit(Vec3::ZERO, 1.0);
        let d = (o.camera().eye - o.target).length();
        o.orbit(250.0, 0.0);
        assert!(((o.camera().eye - o.target).length() - d).abs() < 1e-4);
        o.orbit(0.0, 10_000.0);
        assert_eq!(o.pitch, PITCH_RANGE.1);
        o.orbit(0.0, -10_000.0);
        assert_eq!(o.pitch, PITCH_RANGE.0);
    }

    #[test]
    fn zoom_is_limited_and_pan_moves_sideways() {
        let mut o = Orbit::fit(Vec3::ZERO, 1.0);
        o.zoom(1000.0);
        assert!((o.distance - 0.05).abs() < 1e-5);
        o.zoom(-1000.0);
        assert!((o.distance - 40.0).abs() < 1e-3);
        let mut o = Orbit::fit(Vec3::ZERO, 1.0);
        let right = o.camera().right();
        o.pan(-100.0, 0.0);
        assert!(o.target.dot(right) > 0.0, "мышь влево — середина вправо");
    }
}
