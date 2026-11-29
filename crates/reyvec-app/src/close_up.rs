//! «Поднести к лицу» (И.7в): по клавише C камера сцены «3D» плавно подлетает к экрану
//! интерфейса в мире так, что он занимает почти весь кадр, а по второму нажатию
//! возвращается туда, откуда подлетела. Пока камера летит, клавиши полёта и мышь ей не
//! мешают; у экрана кнопки нажимаются мышью как обычно, а полёт работает.

use reyvec_sdf::Camera3D;
use std::f32::consts::{PI, TAU};

/// Клавиша «поднести к лицу» и обратно.
pub(crate) const CLOSE_UP_KEY: winit::keyboard::KeyCode = winit::keyboard::KeyCode::KeyC;

/// Сколько секунд камера летит к экрану и обратно.
const FLIGHT: f32 = 0.45;

/// Камера у экрана или в пути к нему либо обратно.
#[derive(Clone, Debug)]
pub(crate) struct CloseUp {
    /// Откуда камера подлетела: туда она вернётся.
    home: Camera3D,
    from: Camera3D,
    to: Camera3D,
    /// Сколько секунд прошло с начала полёта; `FLIGHT` и больше — прилетела.
    t: f32,
    /// Летит обратно.
    leaving: bool,
}

impl CloseUp {
    /// Начать полёт от `now` к камере у экрана `to`.
    pub(crate) fn enter(now: Camera3D, to: Camera3D) -> Self {
        Self {
            home: now,
            from: now,
            to,
            t: 0.0,
            leaving: false,
        }
    }

    /// Полететь обратно от `now` (камера могла сдвинуться у экрана).
    pub(crate) fn leave(&mut self, now: Camera3D) {
        self.from = now;
        self.to = self.home;
        self.t = 0.0;
        self.leaving = true;
    }

    /// Летит ли камера обратно.
    pub(crate) fn leaving(&self) -> bool {
        self.leaving
    }

    /// Летит ли камера (к экрану или обратно): тогда ею правит полёт «к лицу».
    pub(crate) fn flying(&self) -> bool {
        self.t < FLIGHT
    }

    /// Шаг полёта на `dt` секунд: камера в этот момент.
    pub(crate) fn step(&mut self, dt: f32) -> Camera3D {
        self.t = (self.t + dt).min(FLIGHT);
        let k = self.t / FLIGHT;
        // Плавно трогается и плавно останавливается.
        blend(&self.from, &self.to, k * k * (3.0 - 2.0 * k))
    }
}

/// Камера между `a` и `b` (`k` от 0 до 1): поворот — коротким путём.
fn blend(a: &Camera3D, b: &Camera3D, k: f32) -> Camera3D {
    if k >= 1.0 {
        return *b;
    }
    let turn = (b.yaw - a.yaw + PI).rem_euclid(TAU) - PI;
    Camera3D {
        eye: a.eye.lerp(b.eye, k),
        yaw: (a.yaw + turn * k).rem_euclid(TAU),
        pitch: a.pitch + (b.pitch - a.pitch) * k,
        near: a.near + (b.near - a.near) * k,
        // Проекция и дальность — сразу той камеры, к которой летим.
        ..*b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn flies_to_the_screen_and_back_home() {
        let home = Camera3D::looking_at(Vec3::new(0.0, 2.0, 5.0), Vec3::ZERO);
        let near = Camera3D::looking_at(Vec3::new(3.0, 1.0, 0.5), Vec3::new(3.0, 1.0, 0.0));
        let mut c = CloseUp::enter(home, near);
        assert!(c.flying());
        let half = c.step(FLIGHT * 0.5);
        assert!((half.eye - (home.eye + near.eye) * 0.5).length() < 1e-4);
        assert_eq!(c.step(1.0), near);
        assert!(!c.flying());
        // У экрана камеру сдвинули: обратно — всё равно домой.
        let moved = Camera3D {
            eye: Vec3::new(3.0, 1.2, 0.8),
            ..near
        };
        c.leave(moved);
        assert!(c.leaving() && c.flying());
        assert_eq!(c.step(FLIGHT), home);
    }

    /// Поворот через «север» идёт коротким путём, а не через полкруга.
    #[test]
    fn turns_the_short_way() {
        let a = Camera3D {
            yaw: 0.1,
            ..Camera3D::default()
        };
        let b = Camera3D {
            yaw: TAU - 0.1,
            ..Camera3D::default()
        };
        let mid = blend(&a, &b, 0.5);
        assert!(mid.yaw < 1e-4 || mid.yaw > TAU - 1e-4, "{}", mid.yaw);
    }
}
