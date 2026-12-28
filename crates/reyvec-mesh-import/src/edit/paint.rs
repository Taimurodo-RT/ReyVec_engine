//! Кисть материала (Мт.4а): треугольники под мазком уходят в другой материал glTF.
//! Имя материала задаёт тот, кто красит (у IsoClay — `matter:oak,burn=0.3`: движок
//! читает по нему сплошной материал), цвет — его простой вид. Вершины, картинка и
//! швы прежние: у сетки меняются только номера треугольников.

use glam::{Mat4, Vec3};
use serde_json::{Value, json};

use super::volume::node_matrix;
use super::{Source, list, number, push};

/// Один мазок: треугольники, чья середина ближе `radius` к `at` (оси подставки), берут
/// материал `name` цвета `color` (линейный).
#[derive(Clone, Debug, PartialEq)]
pub struct Dab {
    pub at: Vec3,
    pub radius: f32,
    pub name: String,
    pub color: [f32; 3],
}

/// Все мазки по порядку: позднее ложится поверх раннего. `to_space` — из осей сетки в
/// оси подставки (как у [`super::Deform`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub to_space: Mat4,
    pub dabs: Vec<Dab>,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            to_space: Mat4::IDENTITY,
            dabs: Vec::new(),
        }
    }
}

impl Paint {
    pub fn is_empty(&self) -> bool {
        self.dabs.is_empty()
    }

    /// Какой мазок лёг последним на точку `p`.
    fn on(&self, p: Vec3) -> Option<usize> {
        self.dabs
            .iter()
            .rposition(|d| d.at.distance_squared(p) <= d.radius * d.radius)
    }
}

impl Source {
    /// Номер материала с именем `name`; нет — копия `like` (или пустого) с этим именем.
    fn material_named(&mut self, name: &str, color: [f32; 3], like: Option<usize>) -> usize {
        let found = list(&self.root, "materials")
            .iter()
            .position(|m| m["name"].as_str() == Some(name));
        if let Some(at) = found {
            return at;
        }
        let mut m = like
            .and_then(|i| self.root["materials"].get(i).cloned())
            .unwrap_or_else(|| json!({}));
        m["name"] = json!(name);
        // Картинку цвета не берём: у нового материала свой цвет, иначе мазок не виден.
        let pbr = &mut m["pbrMetallicRoughness"];
        if !pbr.is_object() {
            *pbr = json!({});
        }
        if let Some(o) = pbr.as_object_mut() {
            o.remove("baseColorTexture");
            o.insert(
                "baseColorFactor".into(),
                json!([color[0], color[1], color[2], 1.0]),
            );
        }
        push(&mut self.root, "materials", m)
    }

    /// Покрасить мазками: сетка, где задеты треугольники, делится по материалам.
    pub(super) fn paint(&mut self, paint: &Paint) -> Result<(), String> {
        if paint.is_empty() {
            return Ok(());
        }
        // Оси каждой сетки (сетка, взятая двумя узлами, красится по первому).
        let mut placed: Vec<Option<Mat4>> = vec![None; list(&self.root, "meshes").len()];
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
            if let Some(slot) = number(&node["mesh"]).and_then(|m| placed.get_mut(m))
                && slot.is_none()
            {
                *slot = Some(world);
            }
        }
        for (mesh, world) in placed.into_iter().enumerate() {
            let Some(world) = world else { continue };
            let to = paint.to_space * world;
            let old = list(&self.root["meshes"][mesh], "primitives").to_vec();
            let mut out = Vec::with_capacity(old.len());
            for p in old {
                out.extend(self.painted(p, &to, paint)?);
            }
            self.root["meshes"][mesh]["primitives"] = Value::Array(out);
        }
        Ok(())
    }

    /// Сетка после мазков: она же (если не задета) или несколько, по материалу на каждую.
    fn painted(&mut self, p: Value, to: &Mat4, paint: &Paint) -> Result<Vec<Value>, String> {
        // Только треугольники (mode 4 или без него).
        if number(&p["mode"]).is_some_and(|m| m != 4) {
            return Ok(vec![p]);
        }
        let Some(points) = number(&p["attributes"]["POSITION"]).and_then(|a| self.floats(a, 3))
        else {
            return Ok(vec![p]);
        };
        let count = points.len() / 3;
        let indices = match number(&p["indices"]) {
            Some(a) => self.indices(a).ok_or("номера вершин модели не читаются")?,
            None => (0..count as u32).collect(),
        };
        if indices.iter().any(|i| *i as usize >= count) {
            return Err("номер вершины за концом списка".into());
        }
        let at = |i: u32| {
            let i = i as usize * 3;
            to.transform_point3(Vec3::new(points[i], points[i + 1], points[i + 2]))
        };
        // Мазок каждого треугольника: `None` — прежний материал.
        let mut groups: Vec<(Option<usize>, Vec<u32>)> = vec![(None, Vec::new())];
        for t in indices.chunks_exact(3) {
            let mid = (at(t[0]) + at(t[1]) + at(t[2])) / 3.0;
            let dab = paint.on(mid);
            let g = match groups.iter().position(|g| g.0 == dab) {
                Some(g) => g,
                None => {
                    groups.push((dab, Vec::new()));
                    groups.len() - 1
                }
            };
            groups[g].1.extend_from_slice(t);
        }
        if groups.len() == 1 {
            return Ok(vec![p]);
        }
        let like = number(&p["material"]);
        let mut out = Vec::new();
        for (dab, tris) in groups {
            if tris.is_empty() {
                continue;
            }
            let mut new = p.clone();
            let bytes: Vec<u8> = tris.iter().flat_map(|v| v.to_le_bytes()).collect();
            let view = self.append(&bytes);
            let accessor = json!({
                "bufferView": view, "componentType": 5125, "count": tris.len(), "type": "SCALAR",
            });
            new["indices"] = json!(push(&mut self.root, "accessors", accessor));
            if let Some(d) = dab {
                let d = &paint.dabs[d];
                new["material"] = json!(self.material_named(&d.name, d.color, like));
            }
            out.push(new);
        }
        Ok(out)
    }
}
