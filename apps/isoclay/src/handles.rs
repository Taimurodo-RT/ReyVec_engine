//! Ручки на модели (С.2ж). У выбранного слоя в окне просмотра видны три стрелки осей
//! (тянуть — сдвиг вдоль оси), кружок в середине (сдвиг в плоскости экрана, как G) и
//! кольцо (размер). Ручки одного размера на экране при любом приближении камеры.

use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use glam::Vec3;
use reyvec_sdf::Camera3D;

use crate::grab;

/// Длина стрелки на экране, точки.
pub const ARROW: f32 = 80.0;
/// Радиус кольца размера, точки.
pub const RING: f32 = 34.0;
/// Как далеко от ручки ещё попадает мышь, точки.
const PICK: f32 = 8.0;
/// Короче этого стрелка смотрит почти в камеру: её не видно и за неё не взяться.
const SHORT: f32 = 14.0;

/// Цвета осей X, Y, Z (как принято в 3D-программах).
pub const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(232, 88, 80),
    Color32::from_rgb(124, 210, 92),
    Color32::from_rgb(84, 146, 242),
];

/// За что взялась мышь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Кружок в середине: сдвиг в плоскости экрана.
    Free,
    /// Стрелка оси (0 — X, 1 — Y, 2 — Z).
    Axis(usize),
    /// Кольцо: размер.
    Ring,
}

/// Ручки выбранного слоя на экране.
#[derive(Clone, Debug, PartialEq)]
pub struct Handles {
    /// Середина слоя на экране.
    pub center: Pos2,
    /// Концы стрелок X, Y, Z; нет — ось смотрит в камеру.
    pub ends: [Option<Pos2>; 3],
    /// Длина стрелки в метрах (на глубине слоя).
    pub length: f32,
}

/// Точка мира на экране (точки интерфейса внутри `rect`); за камерой — нет.
pub fn to_screen(camera: &Camera3D, rect: Rect, p: Vec3) -> Option<Pos2> {
    let aspect = rect.width() / rect.height().max(1.0);
    camera.project(p, aspect).map(|c| {
        pos2(
            rect.left() + (c.x + 1.0) * 0.5 * rect.width(),
            rect.top() + (1.0 - c.y) * 0.5 * rect.height(),
        )
    })
}

/// Расстояние от точки до отрезка.
fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

impl Handles {
    /// Ручки слоя, который стоит в точке мира `at`. Нет — слой за камерой.
    pub fn layout(camera: &Camera3D, rect: Rect, at: Vec3) -> Option<Self> {
        let center = to_screen(camera, rect, at)?;
        if !rect.contains(center) {
            return None;
        }
        let length = grab::per_point(camera, at, rect.height()) * ARROW;
        let ends = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| {
            to_screen(camera, rect, at + axis * length)
                .filter(|end| (*end - center).length() > SHORT)
        });
        Some(Self {
            center,
            ends,
            length,
        })
    }

    /// Какая ручка под мышью. Середина важнее стрелок, стрелки важнее кольца.
    pub fn hit(&self, pos: Pos2) -> Option<Handle> {
        if (pos - self.center).length() <= PICK {
            return Some(Handle::Free);
        }
        let axis = (0..3)
            .filter_map(|k| self.ends[k].map(|end| (k, to_segment(pos, self.center, end))))
            .filter(|(_, d)| *d <= PICK)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = axis {
            return Some(Handle::Axis(k));
        }
        ((pos - self.center).length() - RING)
            .abs()
            .le(&PICK)
            .then_some(Handle::Ring)
    }

    /// Как вести слой этой ручкой: вид ведения и направление пути мыши на экране.
    /// `press` — где нажали кнопку (для кольца путь считается от середины наружу).
    pub fn grab_kind(&self, handle: Handle, press: Pos2) -> (grab::Kind, Option<glam::Vec2>) {
        match handle {
            Handle::Free => (grab::Kind::Move, None),
            Handle::Axis(axis) => {
                let d = self.ends[axis].map_or(Vec2::ZERO, |end| end - self.center);
                let per_meter = d.length() / self.length.max(1e-6);
                (
                    grab::Kind::Axis { axis, per_meter },
                    Some(glam::Vec2::new(d.x, d.y)),
                )
            }
            Handle::Ring => {
                let out = press - self.center;
                let out = if out.length() > 1.0 {
                    out
                } else {
                    vec2(1.0, 0.0)
                };
                (
                    grab::Kind::Ring { radius: RING },
                    Some(glam::Vec2::new(out.x, out.y)),
                )
            }
        }
    }

    /// Рисует ручки. `lit` — ручка под мышью или та, которую тянут: она ярче и толще.
    pub fn paint(&self, painter: &egui::Painter, lit: Option<Handle>) {
        let shadow = Color32::from_black_alpha(140);
        let ring_color = if lit == Some(Handle::Ring) {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(120)
        };
        painter.circle_stroke(self.center, RING, Stroke::new(3.5, shadow));
        painter.circle_stroke(self.center, RING, Stroke::new(1.5, ring_color));
        // Дальние стрелки рисуются первыми: ближняя лежит сверху.
        let mut order: Vec<usize> = (0..3).filter(|k| self.ends[*k].is_some()).collect();
        order.sort_by(|a, b| {
            let ya = self.ends[*a].map_or(0.0, |e| (e - self.center).y);
            let yb = self.ends[*b].map_or(0.0, |e| (e - self.center).y);
            yb.total_cmp(&ya)
        });
        for k in order {
            let Some(end) = self.ends[k] else {
                continue;
            };
            let on = lit == Some(Handle::Axis(k));
            let color = if on {
                AXIS_COLORS[k].gamma_multiply(1.3)
            } else {
                AXIS_COLORS[k]
            };
            let width = if on { 3.5 } else { 2.5 };
            painter.line_segment([self.center, end], Stroke::new(width + 2.0, shadow));
            painter.line_segment([self.center, end], Stroke::new(width, color));
            painter.circle(
                end,
                if on { 6.5 } else { 5.0 },
                color,
                Stroke::new(1.5, shadow),
            );
        }
        let free = if lit == Some(Handle::Free) {
            Color32::WHITE
        } else {
            Color32::from_gray(225)
        };
        painter.circle(self.center, 5.5, free, Stroke::new(1.5, shadow));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Camera3D, Rect, Vec3) {
        let at = Vec3::new(0.0, 0.5, 0.0);
        let camera = Camera3D::looking_at(Vec3::new(0.0, 0.5, 3.0), at);
        let rect = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0));
        (camera, rect, at)
    }

    #[test]
    fn arrows_are_the_same_size_on_screen_and_point_along_axes() {
        let (camera, rect, at) = setup();
        let h = Handles::layout(&camera, rect, at).unwrap();
        assert!((h.center - rect.center()).length() < 1.0);
        // Камера смотрит вдоль −Z: X — вправо, Y — вверх, Z — в камеру (не видно).
        let x = h.ends[0].unwrap() - h.center;
        let y = h.ends[1].unwrap() - h.center;
        assert!((x.length() - ARROW).abs() < 1.0 && x.y.abs() < 0.5, "{x:?}");
        assert!((y.length() - ARROW).abs() < 1.0 && y.x.abs() < 0.5 && y.y < 0.0);
        assert!(h.ends[2].is_none());
        // Вдвое дальше — длина в метрах вдвое больше, на экране та же.
        let far = Camera3D::looking_at(Vec3::new(0.0, 0.5, 6.0), at);
        let h2 = Handles::layout(&far, rect, at).unwrap();
        assert!((h2.length / h.length - 2.0).abs() < 1e-3);
        assert!(((h2.ends[0].unwrap() - h2.center).length() - ARROW).abs() < 1.0);
    }

    #[test]
    fn hit_finds_middle_arrows_and_ring() {
        let (camera, rect, at) = setup();
        let h = Handles::layout(&camera, rect, at).unwrap();
        let c = h.center;
        assert_eq!(h.hit(c + vec2(2.0, 1.0)), Some(Handle::Free));
        assert_eq!(h.hit(c + vec2(ARROW * 0.8, 3.0)), Some(Handle::Axis(0)));
        assert_eq!(h.hit(c + vec2(-2.0, -ARROW * 0.9)), Some(Handle::Axis(1)));
        // Кольцо по диагонали, вдали от стрелок.
        let d = vec2(-1.0, 1.0).normalized() * RING;
        assert_eq!(h.hit(c + d), Some(Handle::Ring));
        assert_eq!(h.hit(c + vec2(-ARROW, ARROW)), None);
        // За стрелкой мимо.
        assert_eq!(h.hit(c + vec2(ARROW + 20.0, 0.0)), None);
    }

    /// Протянуть стрелку X на всю её длину — слой сдвинулся на длину стрелки в метрах.
    #[test]
    fn dragging_an_arrow_by_its_length_moves_by_its_length() {
        let (camera, rect, at) = setup();
        let h = Handles::layout(&camera, rect, at).unwrap();
        let (kind, along) = h.grab_kind(Handle::Axis(0), h.center);
        let start = reyvec_sdf::Shape3::Sphere { radius: 0.1 }.placed(at.to_array(), [0.0; 3]);
        let mut g = grab::Grab::by_handle(kind, 1, start, along);
        g.feed(glam::Vec2::new(ARROW, 10.0));
        let moved = crate::ui::position(&g.shape(&camera, 0.01)).unwrap();
        assert!((moved[0] - h.length).abs() < h.length * 0.01, "{moved:?}");
        assert!((moved[1] - at.y).abs() < 1e-5);
    }

    #[test]
    fn behind_the_camera_there_are_no_handles() {
        let (camera, rect, _) = setup();
        assert!(Handles::layout(&camera, rect, Vec3::new(0.0, 0.5, 5.0)).is_none());
    }
}
