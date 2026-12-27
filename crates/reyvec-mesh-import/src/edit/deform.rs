//! Изгиб, скрутка и сужение модели вдоль высоты. Вершины те же: картинка, материалы и
//! швы остаются, меняется только место вершин (и нормали вслед за ним).

use glam::{Mat3, Mat4, Vec3};
use serde_json::{Value, json};

use super::volume::node_matrix;
use super::{Source, list, number};

/// Потянуть мышью: точки ближе `radius` к `at` сдвигаются на `by`, у края — меньше
/// (оси и размер подставки).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub at: Vec3,
    pub radius: f32,
    pub by: Vec3,
}

impl Pull {
    /// Сколько сдвига достаётся точке `p`: 1 в середине, плавно до 0 на краю.
    pub fn weight(&self, p: Vec3) -> f32 {
        let x = p.distance(self.at) / self.radius.max(1e-9);
        if x >= 1.0 {
            0.0
        } else {
            let k = 1.0 - x * x;
            k * k
        }
    }
}

/// Как согнуть модель. Оси — подставки: высота Y; `to_space` переводит из осей сетки в них.
#[derive(Clone, Debug, PartialEq)]
pub struct Deform {
    pub to_space: Mat4,
    /// Скрутка вокруг вертикали от низа к верху, градусы.
    pub twist: f32,
    /// Изгиб вбок (к +X) от низа к верху, градусы.
    pub bend: f32,
    /// Во сколько раз верх уже низа (1 — без сужения).
    pub taper: f32,
    /// Потянули мышью, по порядку.
    pub pulls: Vec<Pull>,
}

impl Default for Deform {
    fn default() -> Self {
        Self {
            to_space: Mat4::IDENTITY,
            twist: 0.0,
            bend: 0.0,
            taper: 1.0,
            pulls: Vec::new(),
        }
    }
}

impl Deform {
    pub fn is_empty(&self) -> bool {
        self.twist == 0.0 && self.bend == 0.0 && self.taper == 1.0 && self.pulls.is_empty()
    }

    /// Точка в осях подставки; `lo`–`hi` — границы модели там же.
    fn point(&self, p: Vec3, lo: Vec3, hi: Vec3) -> Vec3 {
        let height = (hi.y - lo.y).max(1e-9);
        let t = ((p.y - lo.y) / height).clamp(0.0, 1.0);
        let mid = (lo + hi) * 0.5;
        let mut q = p - Vec3::new(mid.x, 0.0, mid.z);
        let k = 1.0 + (self.taper - 1.0) * t;
        q.x *= k;
        q.z *= k;
        let turn = Mat3::from_rotation_y((self.twist * t).to_radians());
        q = turn * q;
        let angle = self.bend.to_radians();
        if angle.abs() > 1e-6 {
            // Высота ложится на дугу радиуса `height / angle` с центром справа.
            let r = height / angle;
            let phi = angle * (q.y - lo.y) / height;
            let (s, c) = phi.sin_cos();
            let x = q.x;
            q.x = r - (r - x) * c;
            q.y = lo.y + (r - x) * s;
        }
        let mut q = q + Vec3::new(mid.x, 0.0, mid.z);
        // Потянутое — после изгиба: тянут ту модель, что видна.
        for pull in &self.pulls {
            q += pull.by * pull.weight(q);
        }
        q
    }
}

impl Source {
    /// Согнуть модель: сетки переходят в одну, вершины — на новые места. `frames` —
    /// точки крепления в осях модели: едут и поворачиваются вместе с поверхностью.
    pub(super) fn deform(&mut self, d: &Deform, frames: &mut [Mat4]) -> Result<(), String> {
        if d.is_empty() {
            return Ok(());
        }
        // Сначала все сетки на своих местах в осях модели.
        let mut parts: Vec<(Value, Mat4)> = Vec::new();
        let mut stack: Vec<(usize, Mat4)> = self
            .shape_roots()
            .into_iter()
            .map(|n| (n, Mat4::IDENTITY))
            .collect();
        let mut seen = 0;
        while let Some((n, parent)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                return Err("в файле узлы вложены по кругу".into());
            }
            let node = &self.root["nodes"][n];
            let world = parent * node_matrix(node);
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (c, world)),
            );
            let Some(mesh) = number(&node["mesh"]) else {
                continue;
            };
            if node.get("skin").is_some() {
                return Err("у модели скелет: изгиб сломал бы привязку к костям".into());
            }
            for p in list(&self.root["meshes"][mesh], "primitives") {
                parts.push((p.clone(), world));
            }
        }
        // Границы в осях подставки.
        let space = |w: &Mat4, p: Vec3| d.to_space.transform_point3(w.transform_point3(p));
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let mut points = Vec::with_capacity(parts.len());
        for (p, w) in &parts {
            let read = number(&p["attributes"]["POSITION"]).and_then(|a| self.floats(a, 3));
            let v = read.ok_or("места вершин модели не читаются")?;
            for c in v.chunks_exact(3) {
                let q = space(w, Vec3::new(c[0], c[1], c[2]));
                lo = lo.min(q);
                hi = hi.max(q);
            }
            points.push(v);
        }
        if !(lo.is_finite() && hi.is_finite()) {
            return Err("в модели нет вершин".into());
        }
        let back = d.to_space.inverse();
        let step = (hi - lo).max_element() * 1e-4;
        let whole =
            |q: Vec3| back.transform_point3(d.point(d.to_space.transform_point3(q), lo, hi));
        for f in frames.iter_mut() {
            let at = f.w_axis.truncate();
            let to = whole(at);
            let jacobian = Mat3::from_cols(
                (whole(at + Vec3::X * step) - to) / step,
                (whole(at + Vec3::Y * step) - to) / step,
                (whole(at + Vec3::Z * step) - to) / step,
            );
            // Оси точки поворачиваются, как поверхность рядом, но не растягиваются.
            let (x, y) = (f.x_axis.truncate(), f.y_axis.truncate());
            let z = f.z_axis.truncate();
            let nx = (jacobian * x)
                .try_normalize()
                .unwrap_or(x.normalize_or_zero());
            let ny = (jacobian * y - nx * nx.dot(jacobian * y))
                .try_normalize()
                .unwrap_or(y.normalize_or_zero());
            let mut nz = nx.cross(ny);
            if x.cross(y).dot(z) < 0.0 {
                nz = -nz;
            }
            *f = Mat4::from_cols(
                (nx * x.length()).extend(0.0),
                (ny * y.length()).extend(0.0),
                (nz * z.length()).extend(0.0),
                to.extend(1.0),
            );
        }
        let mut primitives = Vec::with_capacity(parts.len());
        for ((mut p, w), v) in parts.into_iter().zip(points) {
            let map = |q: Vec3| back.transform_point3(d.point(space(&w, q), lo, hi));
            let normals = number(&p["attributes"]["NORMAL"]).and_then(|a| self.floats(a, 3));
            let tangents = number(&p["attributes"]["TANGENT"]).and_then(|a| self.floats(a, 4));
            let (mut new_points, mut new_normals) = (Vec::new(), Vec::new());
            let mut new_tangents = Vec::new();
            for (i, c) in v.chunks_exact(3).enumerate() {
                let q = Vec3::new(c[0], c[1], c[2]);
                let at = map(q);
                new_points.extend_from_slice(&at.to_array());
                // Нормали и касательные идут за сеткой: по тому, как сдвигаются соседние
                // точки (матрица производных).
                let jacobian = Mat3::from_cols(
                    (map(q + Vec3::X * step) - at) / step,
                    (map(q + Vec3::Y * step) - at) / step,
                    (map(q + Vec3::Z * step) - at) / step,
                );
                if let Some(n) = &normals {
                    let n = Vec3::new(n[i * 3], n[i * 3 + 1], n[i * 3 + 2]);
                    let m = jacobian.inverse().transpose();
                    let out = (m * n).try_normalize().unwrap_or(n);
                    new_normals.extend_from_slice(&out.to_array());
                }
                if let Some(t) = &tangents {
                    let dir = Vec3::new(t[i * 4], t[i * 4 + 1], t[i * 4 + 2]);
                    let out = (jacobian * dir).try_normalize().unwrap_or(dir);
                    new_tangents.extend_from_slice(&out.extend(t[i * 4 + 3]).to_array());
                }
            }
            p["attributes"]["POSITION"] = json!(self.float_accessor(&new_points, 3));
            if normals.is_some() {
                p["attributes"]["NORMAL"] = json!(self.float_accessor(&new_normals, 3));
            }
            if tangents.is_some() {
                p["attributes"]["TANGENT"] = json!(self.float_accessor(&new_tangents, 4));
            }
            if w.determinant() < 0.0 {
                // Зеркальный узел запечён в вершины: обход меняется, иначе изнанка наружу.
                let count = v.len() / 3;
                let indices = match number(&p["indices"]) {
                    Some(a) => self.indices(a).ok_or("номера вершин модели не читаются")?,
                    None => (0..count as u32).collect(),
                };
                let flipped: Vec<u32> = indices
                    .chunks_exact(3)
                    .flat_map(|t| [t[0], t[2], t[1]])
                    .collect();
                let bytes: Vec<u8> = flipped.iter().flat_map(|v| v.to_le_bytes()).collect();
                let view = self.append(&bytes);
                let accessor = json!({
                    "bufferView": view, "componentType": 5125, "count": flipped.len(),
                    "type": "SCALAR",
                });
                p["indices"] = json!(super::push(&mut self.root, "accessors", accessor));
            }
            // Добавки формы (морфы) после изгиба смотрели бы не туда.
            if let Some(o) = p.as_object_mut() {
                o.remove("targets");
            }
            primitives.push(p);
        }
        self.install(primitives);
        Ok(())
    }
}
