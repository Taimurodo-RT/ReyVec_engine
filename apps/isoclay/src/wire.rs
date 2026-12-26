//! Сетка модели линиями (С.9а): рёбра треугольников поверх кадра. Что заслонено, не
//! рисуется: процессор сам строит грубую картинку глубины из тех же треугольников и
//! прячет за ней куски рёбер. Линии — одна готовая сетка egui.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{Color32, Pos2, Rect, pos2};
use glam::{Mat4, Vec3, Vec4};
use reyvec_sdf::Camera3D;

/// Ребро: номер треугольника и вершина, с которой оно начинается.
pub type Edge = (u32, u8);

/// Готовые линии и то, для чего они посчитаны (камера, окно, время и номер анимации).
pub struct Wire {
    pub key: (Camera3D, Rect, f32, Option<usize>),
    pub mesh: Arc<egui::Mesh>,
}

/// Картинка глубины не шире этого, точек.
const DEPTH_WIDTH: f32 = 960.0;
/// Видимость ребра проверяется через столько точек картинки глубины.
const STEP: f32 = 4.0;
/// Больше кусков у одного ребра не бывает.
const MAX_PIECES: f32 = 256.0;
/// Насколько ребро может быть дальше поверхности и ещё считаться видимым (доля глубины).
const SLACK: f32 = 0.0005;
/// Цвет линий: светлые, полупрозрачные — видно и на тёмном, и на цветном.
const COLOR: Color32 = Color32::from_rgba_premultiplied(150, 190, 215, 170);
/// Половина толщины линии с мягким краем, точки интерфейса.
const HALF: f32 = 1.0;

/// Рёбра без повторов: общее ребро двух треугольников — один раз.
pub fn edges(triangles: &[[Vec3; 3]]) -> Vec<Edge> {
    let key = |p: Vec3| p.to_array().map(|v| (v + 0.0).to_bits());
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
            if a != b && seen.insert((a.min(b), a.max(b))) {
                out.push((i as u32, k as u8));
            }
        }
    }
    out
}

/// Точка картинки глубины: x, y и 1/w (больше — ближе; по экрану меняется линейно).
type Spot = [f32; 3];

struct Depth {
    width: usize,
    height: usize,
    near: Vec<f32>,
}

impl Depth {
    fn triangle(&mut self, [a, b, c]: [Spot; 3]) {
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-9 {
            return;
        }
        let range = |k: usize, size: usize| {
            let lo = a[k].min(b[k]).min(c[k]).floor().clamp(0.0, size as f32);
            let hi = a[k].max(b[k]).max(c[k]).ceil().clamp(0.0, size as f32);
            (lo as usize)..(hi as usize)
        };
        for y in range(1, self.height) {
            for x in range(0, self.width) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let u = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / area;
                let v = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / area;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                    let z = a[2] + (b[2] - a[2]) * u + (c[2] - a[2]) * v;
                    let at = &mut self.near[y * self.width + x];
                    *at = at.max(z);
                }
            }
        }
    }

    /// Видна ли точка: хотя бы у одной соседней точки картинки поверхность не ближе неё
    /// (на наклонной грани и у края соседи отличаются).
    fn sees(&self, [x, y, z]: Spot) -> bool {
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return false;
        }
        let (x, y) = (x as usize, y as usize);
        let far = (y.saturating_sub(1)..=(y + 1).min(self.height - 1))
            .flat_map(|j| {
                (x.saturating_sub(1)..=(x + 1).min(self.width - 1))
                    .map(move |i| self.near[j * self.width + i])
            })
            .fold(f32::MAX, f32::min);
        z * (1.0 + SLACK) >= far
    }
}

/// Часть многоугольника перед камерой (w ≥ `near`).
fn clip(points: &[Vec4], near: f32) -> Vec<Vec4> {
    let mut out = Vec::with_capacity(points.len() + 1);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if a.w >= near {
            out.push(*a);
        }
        if (a.w >= near) != (b.w >= near) {
            out.push(a.lerp(b, (near - a.w) / (b.w - a.w)));
        }
    }
    out
}

/// Линии рёбер `edges` треугольников `triangles` (в мире) для камеры и окна `rect`.
pub fn build(triangles: &[[Vec3; 3]], edges: &[Edge], camera: &Camera3D, rect: Rect) -> egui::Mesh {
    let mut out = egui::Mesh::default();
    if rect.width() < 1.0 || rect.height() < 1.0 {
        return out;
    }
    let scale = (DEPTH_WIDTH / rect.width()).min(1.0);
    let (w, h) = (rect.width() * scale, rect.height() * scale);
    let matrix: Mat4 = camera.view_proj(rect.width() / rect.height());
    let spot = |c: Vec4| -> Spot {
        [
            (c.x / c.w + 1.0) * 0.5 * w,
            (1.0 - c.y / c.w) * 0.5 * h,
            1.0 / c.w,
        ]
    };
    let mut depth = Depth {
        width: w.ceil() as usize,
        height: h.ceil() as usize,
        near: Vec::new(),
    };
    depth.near = vec![0.0; depth.width * depth.height];
    let points: Vec<[Vec4; 3]> = triangles
        .iter()
        .map(|t| t.map(|p| matrix * p.extend(1.0)))
        .collect();
    for t in &points {
        let front = clip(t, camera.near);
        for k in 1..front.len().saturating_sub(1) {
            depth.triangle([spot(front[0]), spot(front[k]), spot(front[k + 1])]);
        }
    }
    for (i, k) in edges {
        let t = &points[*i as usize];
        let (mut a, mut b) = (t[*k as usize], t[(*k as usize + 1) % 3]);
        if a.w < camera.near && b.w < camera.near {
            continue;
        }
        let cut = |p: Vec4, q: Vec4| p.lerp(q, (camera.near - p.w) / (q.w - p.w));
        if a.w < camera.near {
            a = cut(a, b);
        } else if b.w < camera.near {
            b = cut(b, a);
        }
        let Some((a, b)) = inside(spot(a), spot(b), [w, h]) else {
            continue;
        };
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (length / STEP).ceil().clamp(1.0, MAX_PIECES) as usize;
        let at = |s: f32| -> Spot { std::array::from_fn(|k| a[k] + (b[k] - a[k]) * s) };
        let screen = |s: f32| {
            let p = at(s);
            rect.min + egui::vec2(p[0], p[1]) / scale
        };
        // Соседние видимые куски — одна линия.
        let mut from = None;
        for j in 0..=n {
            let seen = j < n && depth.sees(at((j as f32 + 0.5) / n as f32));
            match (seen, from) {
                (true, None) => from = Some(j),
                (false, Some(s)) => {
                    line(
                        &mut out,
                        screen(s as f32 / n as f32),
                        screen(j as f32 / n as f32),
                    );
                    from = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Часть отрезка внутри картинки `size`.
fn inside(a: Spot, b: Spot, size: [f32; 2]) -> Option<(Spot, Spot)> {
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for k in 0..2 {
        let d = b[k] - a[k];
        if d.abs() < 1e-9 {
            if a[k] < 0.0 || a[k] > size[k] {
                return None;
            }
            continue;
        }
        let (s, e) = (-a[k] / d, (size[k] - a[k]) / d);
        lo = lo.max(s.min(e));
        hi = hi.min(s.max(e));
    }
    let at = |s: f32| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * s);
    (lo < hi).then(|| (at(lo), at(hi)))
}

/// Линия с мягкими краями: середина цветная, края прозрачные.
fn line(out: &mut egui::Mesh, a: Pos2, b: Pos2) {
    let d = b - a;
    if d.length_sq() < 1e-6 {
        return;
    }
    let side = d.normalized().rot90() * HALF;
    let first = out.vertices.len() as u32;
    for p in [a, b] {
        out.colored_vertex(p + side, Color32::TRANSPARENT);
        out.colored_vertex(pos2(p.x, p.y), COLOR);
        out.colored_vertex(p - side, Color32::TRANSPARENT);
    }
    for k in 0..2 {
        out.add_triangle(first + k, first + k + 1, first + k + 3);
        out.add_triangle(first + k + 1, first + k + 4, first + k + 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(z: f32, r: f32) -> [[Vec3; 3]; 2] {
        let p = |x: f32, y: f32| Vec3::new(x * r, y * r, z);
        [
            [p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)],
            [p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)],
        ]
    }

    fn look() -> (Camera3D, Rect) {
        (
            Camera3D::looking_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO),
            Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(800.0, 600.0)),
        )
    }

    #[test]
    fn shared_edge_is_drawn_once() {
        assert_eq!(edges(&square(0.0, 1.0)).len(), 5);
    }

    #[test]
    fn hidden_edges_are_not_drawn() {
        let (camera, rect) = look();
        let near = square(0.0, 1.0).to_vec();
        let alone = build(&near, &edges(&near), &camera, rect);
        assert_eq!(alone.vertices.len(), 5 * 6, "пять целых линий");
        assert!(alone.vertices.iter().all(|v| rect.contains(v.pos)));
        // Меньший квадрат сзади целиком заслонён, спереди — виден.
        let with = |z: f32| {
            let mut all = near.clone();
            all.extend(square(z, 0.5));
            build(&all, &edges(&all), &camera, rect).vertices.len()
        };
        assert_eq!(with(-0.5), alone.vertices.len());
        assert!(with(0.5) > alone.vertices.len());
    }

    #[test]
    fn edges_behind_the_camera_are_cut() {
        let (camera, rect) = look();
        // Пол уходит под камеру и за неё.
        let p = |x: f32, z: f32| Vec3::new(x, -1.0, z);
        let floor = vec![[p(-3.0, 50.0), p(3.0, 50.0), p(0.0, -50.0)]];
        let m = build(&floor, &edges(&floor), &camera, rect);
        assert!(!m.vertices.is_empty());
        assert!(
            m.vertices
                .iter()
                .all(|v| v.pos.is_finite() && rect.expand(2.0).contains(v.pos))
        );
    }
}
