//! Правки формы без новых вершин: куски модели (что убрать) и нормали по углу.

use std::collections::{BTreeSet, HashMap};

use glam::Vec3;
use serde_json::{Value, json};

use super::{Source, list, number, push};

/// Как считать нормали (по ним свет ложится гладко или с рёбрами).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Normals {
    /// Как в файле.
    #[default]
    Keep,
    /// Заново: грани, сходящиеся под углом больше этого (градусы), дают острое ребро.
    /// 0 — каждая грань плоская, 180 — всё гладкое.
    Angle(f32),
}

/// Кусок модели: связные треугольники одной сетки. Номера — как в исходном файле.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PieceKey {
    pub mesh: usize,
    pub primitive: usize,
    pub index: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub key: PieceKey,
    /// Имя сетки в файле.
    pub mesh: String,
    pub material: Option<usize>,
    pub triangles: usize,
    /// Сколько узлов ставят эту сетку: убранный кусок пропадает у всех копий.
    pub uses: usize,
    /// Границы в своей сетке (без узлов над ней).
    pub lo: Vec3,
    pub hi: Vec3,
}

/// Вершины на одном месте — одна точка (у шва картинки вершины разные, а место общее).
fn weld(points: &[f32]) -> Vec<usize> {
    let mut first: HashMap<[u32; 3], usize> = HashMap::new();
    points
        .chunks_exact(3)
        .enumerate()
        .map(|(i, p)| {
            // −0 и 0 — одно место.
            let bits = [p[0], p[1], p[2]].map(|v| (v + 0.0).to_bits());
            *first.entry(bits).or_insert(i)
        })
        .collect()
}

fn root(up: &mut [usize], mut i: usize) -> usize {
    while up[i] != i {
        up[i] = up[up[i]];
        i = up[i];
    }
    i
}

/// Номер куска у каждого треугольника и число кусков; куски — по первому треугольнику.
fn labels(indices: &[u32], points: &[f32]) -> (Vec<usize>, usize) {
    let place = weld(points);
    let mut up: Vec<usize> = (0..place.len()).collect();
    for t in indices.chunks_exact(3) {
        let a = root(&mut up, place[t[0] as usize]);
        for v in &t[1..] {
            let b = root(&mut up, place[*v as usize]);
            if a != b {
                up[b] = a;
            }
        }
    }
    let mut number = HashMap::new();
    let out = indices
        .chunks_exact(3)
        .map(|t| {
            let r = root(&mut up, place[t[0] as usize]);
            let next = number.len();
            *number.entry(r).or_insert(next)
        })
        .collect();
    (out, number.len())
}

fn corner(points: &[f32], i: u32) -> Vec3 {
    let i = i as usize * 3;
    Vec3::new(points[i], points[i + 1], points[i + 2])
}

impl Source {
    /// Точки и номера вершин треугольной сетки; `None` — не треугольники или не читается.
    pub(super) fn shape_of(&self, p: &Value) -> Option<(Vec<u32>, Vec<f32>)> {
        if number(&p["mode"]).unwrap_or(4) != 4 {
            return None;
        }
        let points = self.floats(number(&p["attributes"]["POSITION"])?, 3)?;
        let count = points.len() / 3;
        let indices = match number(&p["indices"]) {
            Some(a) => self.indices(a)?,
            None => (0..count as u32).collect(),
        };
        let fits = indices.len().is_multiple_of(3) && indices.iter().all(|i| (*i as usize) < count);
        (fits && !indices.is_empty()).then_some((indices, points))
    }

    /// Все куски модели, по сеткам.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut out = Vec::new();
        let special = self.special_meshes();
        for (m, mesh) in list(&self.root, "meshes").iter().enumerate() {
            if special.contains(&m) {
                continue;
            }
            let uses = list(&self.root, "nodes")
                .iter()
                .filter(|n| number(&n["mesh"]) == Some(m))
                .count();
            let name = mesh["name"]
                .as_str()
                .map_or_else(|| format!("сетка {}", m + 1), str::to_owned);
            for (k, p) in list(mesh, "primitives").iter().enumerate() {
                let Some((indices, points)) = self.shape_of(p) else {
                    continue;
                };
                let (label, count) = labels(&indices, &points);
                let empty = Piece {
                    key: PieceKey {
                        mesh: m,
                        primitive: k,
                        index: 0,
                    },
                    mesh: name.clone(),
                    material: number(&p["material"]),
                    triangles: 0,
                    uses,
                    lo: Vec3::INFINITY,
                    hi: Vec3::NEG_INFINITY,
                };
                let mut found = vec![empty; count];
                for (t, l) in indices.chunks_exact(3).zip(&label) {
                    let piece = &mut found[*l];
                    piece.key.index = *l;
                    piece.triangles += 1;
                    for v in t {
                        let at = corner(&points, *v);
                        piece.lo = piece.lo.min(at);
                        piece.hi = piece.hi.max(at);
                    }
                }
                out.extend(found);
            }
        }
        out
    }

    /// Убрать куски `hidden`.
    pub(super) fn cut(&mut self, hidden: &BTreeSet<PieceKey>) -> Result<(), String> {
        if hidden.is_empty() {
            return Ok(());
        }
        let mut gone = Vec::new();
        let sets: BTreeSet<(usize, usize)> = hidden.iter().map(|k| (k.mesh, k.primitive)).collect();
        for (m, k) in sets {
            let p = &self.root["meshes"][m]["primitives"][k];
            let Some((indices, points)) = self.shape_of(p) else {
                continue;
            };
            let (label, _) = labels(&indices, &points);
            let left: Vec<u32> = indices
                .chunks_exact(3)
                .zip(&label)
                .filter(|(_, l)| {
                    !hidden.contains(&PieceKey {
                        mesh: m,
                        primitive: k,
                        index: **l,
                    })
                })
                .flat_map(|(t, _)| t.iter().copied())
                .collect();
            if left.is_empty() {
                gone.push((m, k));
                continue;
            }
            let bytes: Vec<u8> = left.iter().flat_map(|v| v.to_le_bytes()).collect();
            let view = self.append(&bytes);
            let accessor = json!({
                "bufferView": view, "componentType": 5125, "count": left.len(), "type": "SCALAR",
            });
            let a = push(&mut self.root, "accessors", accessor);
            self.root["meshes"][m]["primitives"][k]["indices"] = json!(a);
        }
        if !gone.is_empty() {
            // Пометка, а не удаление сразу: иначе номера соседних сеток съедут.
            for (m, k) in gone {
                self.root["meshes"][m]["primitives"][k]["mode"] = json!(-1);
            }
            self.each_primitive(|p| p["mode"] != json!(-1));
            self.drop_empty_meshes();
        }
        Ok(())
    }

    /// Нормали заново: острое ребро там, где грани сходятся под углом больше `angle`.
    pub(super) fn renormal(&mut self, angle: f32) -> Result<(), String> {
        let limit = angle.clamp(0.0, 180.0).to_radians().cos();
        for m in 0..list(&self.root, "meshes").len() {
            for k in 0..list(&self.root["meshes"][m], "primitives").len() {
                let old = self.root["meshes"][m]["primitives"][k].clone();
                if let Some(new) = self.renormaled(&old, limit)? {
                    self.root["meshes"][m]["primitives"][k] = new;
                }
            }
        }
        Ok(())
    }

    pub(super) fn renormaled(&mut self, p: &Value, limit: f32) -> Result<Option<Value>, String> {
        let Some((indices, points)) = self.shape_of(p) else {
            return Ok(None);
        };
        let place = weld(&points);
        // Грани и углы граней при вершинах: вклад грани в нормаль — по углу, иначе
        // квадрат из двух треугольников весил бы вдвое больше соседнего из одного.
        let faces: Vec<Vec3> = indices
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| corner(&points, i));
                (b - a).cross(c - a).normalize_or_zero()
            })
            .collect();
        let mut around: HashMap<usize, Vec<(usize, f32)>> = HashMap::new();
        for (f, t) in indices.chunks_exact(3).enumerate() {
            let at = [t[0], t[1], t[2]].map(|i| corner(&points, i));
            for k in 0..3 {
                let (a, b) = (at[(k + 1) % 3] - at[k], at[(k + 2) % 3] - at[k]);
                let list = around.entry(place[t[k] as usize]).or_default();
                if list.last().map(|l| l.0) != Some(f) {
                    list.push((f, a.angle_between(b)));
                }
            }
        }
        // У каждого угла грани своя нормаль; одинаковые у одной вершины — одна вершина.
        let mut used: Vec<usize> = Vec::new();
        let mut normals: Vec<f32> = Vec::new();
        let mut same: HashMap<(u32, [u32; 3]), u32> = HashMap::new();
        let mut new_indices = Vec::with_capacity(indices.len());
        for (f, t) in indices.chunks_exact(3).enumerate() {
            let own = faces[f];
            for v in t {
                let mut sum = Vec3::ZERO;
                for (g, weight) in &around[&place[*v as usize]] {
                    if faces[*g].dot(own) >= limit - 1e-6 && weight.is_finite() {
                        sum += faces[*g] * *weight;
                    }
                }
                let n = sum.try_normalize().unwrap_or(own);
                let n = if n == Vec3::ZERO { Vec3::Y } else { n };
                let key = (*v, n.to_array().map(f32::to_bits));
                let at = *same.entry(key).or_insert_with(|| {
                    used.push(*v as usize);
                    normals.extend_from_slice(&n.to_array());
                    (used.len() - 1) as u32
                });
                new_indices.push(at);
            }
        }
        let mut new = p.clone();
        let attributes = |s: &mut Self, set: &mut Value| -> Result<(), String> {
            for (name, a) in set.as_object_mut().into_iter().flatten() {
                let a_old = number(a).ok_or("данные вершин модели не читаются")?;
                *a = json!(s.picked(a_old, &used, name == "POSITION")?);
            }
            Ok(())
        };
        attributes(self, &mut new["attributes"])?;
        for t in new
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            attributes(self, t)?;
        }
        let bytes: Vec<u8> = normals.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.append(&bytes);
        let accessor = json!({
            "bufferView": view, "componentType": 5126, "count": used.len(), "type": "VEC3",
        });
        new["attributes"]["NORMAL"] = json!(push(&mut self.root, "accessors", accessor));
        let bytes: Vec<u8> = new_indices.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.append(&bytes);
        let accessor = json!({
            "bufferView": view, "componentType": 5125, "count": new_indices.len(), "type": "SCALAR",
        });
        new["indices"] = json!(push(&mut self.root, "accessors", accessor));
        Ok(Some(new))
    }
}

impl Source {
    /// Во сколько раз узлы над каждой сеткой её увеличивают (первая встреча сетки).
    fn mesh_scales(&self) -> HashMap<usize, f32> {
        let mut out = HashMap::new();
        let mut stack: Vec<(usize, glam::Mat4)> = self
            .shape_roots()
            .into_iter()
            .map(|n| (n, glam::Mat4::IDENTITY))
            .collect();
        let mut seen = 0;
        while let Some((n, parent)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                break;
            }
            let node = &self.root["nodes"][n];
            let world = parent * super::volume::node_matrix(node);
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (c, world)),
            );
            if let Some(m) = number(&node["mesh"]) {
                let k = world.determinant().abs().cbrt();
                out.entry(m).or_insert(if k > 0.0 { k } else { 1.0 });
            }
        }
        out
    }

    /// Точки картинки «кубом» у всех сеток материала `material`; `tile` — сторона одной
    /// картинки в единицах модели (над узлом `IsoClay`).
    pub(super) fn cube(&mut self, material: Option<usize>, tile: f32) -> Result<(), String> {
        self.retexture(material, tile, Self::cubed)
    }

    /// Развёртка заново у всех сеток материала `material` (С.9р): поверхность режется
    /// на куски по рёбрам и кривизне, каждый ложится плоско почти без растяжек
    /// (библиотека uvunwrap, MIT, как xatlas). Картинка повторяется плиткой со стороной
    /// `tile` в единицах модели, как у «кубом», но швы — по краям кусков, а не там, где
    /// грань сменила сторону куба.
    pub(super) fn unwrap(&mut self, material: Option<usize>, tile: f32) -> Result<(), String> {
        self.retexture(material, tile, Self::unwrapped)
    }

    fn retexture(
        &mut self,
        material: Option<usize>,
        tile: f32,
        make: fn(&mut Self, &Value, f32) -> Result<Option<Value>, String>,
    ) -> Result<(), String> {
        if !(tile.is_finite() && tile > 0.0) {
            return Ok(());
        }
        let scales = self.mesh_scales();
        for m in 0..list(&self.root, "meshes").len() {
            let local = tile / scales.get(&m).copied().unwrap_or(1.0);
            for k in 0..list(&self.root["meshes"][m], "primitives").len() {
                let old = self.root["meshes"][m]["primitives"][k].clone();
                if number(&old["material"]) != material {
                    continue;
                }
                if let Some(new) = make(self, &old, local)? {
                    self.root["meshes"][m]["primitives"][k] = new;
                }
            }
        }
        // Все картинки материала (цвет, нормали, шероховатость, свечение) должны читать
        // именно эти точки — TEXCOORD_0.
        if let Some(i) = material
            && let Some(mat) = self.root["materials"].get_mut(i)
        {
            for name in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
                if let Some(info) = mat.get_mut(name).and_then(Value::as_object_mut) {
                    info.remove("texCoord");
                }
            }
            for name in ["baseColorTexture", "metallicRoughnessTexture"] {
                if let Some(info) = mat["pbrMetallicRoughness"]
                    .get_mut(name)
                    .and_then(Value::as_object_mut)
                {
                    info.remove("texCoord");
                }
            }
        }
        Ok(())
    }

    fn unwrapped(&mut self, p: &Value, tile: f32) -> Result<Option<Value>, String> {
        let Some((indices, points)) = self.shape_of(p) else {
            return Ok(None);
        };
        let positions: Vec<[f32; 3]> = points.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let input = uvunwrap::MeshInput::new(&positions, &indices);
        // Плотность любая: точки картинки потом переводятся обратно в единицы модели.
        let atlas = uvunwrap::generate(&[input], &uvunwrap::Options::default())
            .map_err(|e| format!("модель не разворачивается: {e}"))?;
        let Some(out) = atlas.meshes.first() else {
            return Ok(None);
        };
        if atlas.texels_per_unit <= 0.0 || out.indices.len() != indices.len() {
            return Ok(None);
        }
        // Точка атласа → место на развёрнутом куске в единицах модели → плитка.
        let (w, h) = (atlas.width as f32, atlas.height as f32);
        let k = atlas.texels_per_unit * tile;
        let mut used = Vec::with_capacity(out.vertices.len());
        let mut uvs = Vec::with_capacity(out.vertices.len() * 2);
        for v in &out.vertices {
            used.push(v.xref as usize);
            uvs.extend_from_slice(&[v.uv[0] * w / k, v.uv[1] * h / k]);
        }
        Ok(Some(self.with_uvs(p, &used, &uvs, &out.indices)?))
    }

    fn cubed(&mut self, p: &Value, tile: f32) -> Result<Option<Value>, String> {
        let Some((indices, points)) = self.shape_of(p) else {
            return Ok(None);
        };
        let mut used: Vec<usize> = Vec::new();
        let mut uvs: Vec<f32> = Vec::new();
        let mut same: HashMap<(u32, u8), u32> = HashMap::new();
        let mut new_indices = Vec::with_capacity(indices.len());
        for t in indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| corner(&points, i));
            let n = (b - a).cross(c - a);
            let m = n.abs();
            // Сторона куба: ось, вдоль которой грань смотрит сильнее всего, и знак.
            let (axis, plus) = if m.x >= m.y && m.x >= m.z {
                (0u8, n.x > 0.0)
            } else if m.y >= m.z {
                (1, n.y > 0.0)
            } else {
                (2, n.z > 0.0)
            };
            let side = axis * 2 + u8::from(plus);
            for v in t {
                let at = *same.entry((*v, side)).or_insert_with(|| {
                    let q = corner(&points, *v) / tile;
                    // Картинка не зеркалится: с обратной стороны ось u идёт обратно.
                    let uv = match (axis, plus) {
                        (0, true) => [-q.z, -q.y],
                        (0, false) => [q.z, -q.y],
                        (1, true) => [q.x, q.z],
                        (1, false) => [q.x, -q.z],
                        (_, true) => [q.x, -q.y],
                        (_, false) => [-q.x, -q.y],
                    };
                    used.push(*v as usize);
                    uvs.extend_from_slice(&uv);
                    (used.len() - 1) as u32
                });
                new_indices.push(at);
            }
        }
        Ok(Some(self.with_uvs(p, &used, &uvs, &new_indices)?))
    }

    /// Та же сетка с новыми вершинами: `used` — откуда каждая (номер прежней вершины),
    /// `uvs` — её точка картинки. Касательные уходят: они шли по прежним точкам
    /// картинки, а движок строит рамку рельефа сам (Мк.1).
    fn with_uvs(
        &mut self,
        p: &Value,
        used: &[usize],
        uvs: &[f32],
        new_indices: &[u32],
    ) -> Result<Value, String> {
        let mut new = p.clone();
        if let Some(a) = new["attributes"].as_object_mut() {
            a.remove("TANGENT");
        }
        for t in new
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(t) = t.as_object_mut() {
                t.remove("TANGENT");
            }
        }
        let attributes = |s: &mut Self, set: &mut Value| -> Result<(), String> {
            for (name, a) in set.as_object_mut().into_iter().flatten() {
                let a_old = number(a).ok_or("данные вершин модели не читаются")?;
                *a = json!(s.picked(a_old, used, name == "POSITION")?);
            }
            Ok(())
        };
        attributes(self, &mut new["attributes"])?;
        for t in new
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            attributes(self, t)?;
        }
        new["attributes"]["TEXCOORD_0"] = json!(self.float_accessor(uvs, 2));
        let bytes: Vec<u8> = new_indices.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.append(&bytes);
        let accessor = json!({
            "bufferView": view, "componentType": 5125, "count": new_indices.len(), "type": "SCALAR",
        });
        new["indices"] = json!(push(&mut self.root, "accessors", accessor));
        Ok(new)
    }
}
