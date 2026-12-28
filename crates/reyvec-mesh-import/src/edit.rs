//! Правка готового `.glb` (С.9ж): место и размер, цвета и картинки материалов, спрятанные
//! материалы и куски, меньше треугольников, зеркало, нормали по углу. Остальное в файле — скелет, анимации, карты
//! шероховатости — остаётся как было. Исходник не меняется: ответ — новый файл.

use std::collections::{BTreeMap, HashMap, HashSet};

use glam::{Mat4, Quat, Vec3};
use serde_json::{Map, Value, json};

use crate::glb::pack_glb;
use crate::picture;

mod deform;
mod exact;
mod paint;
mod shape;
mod special;
mod volume;

pub use deform::{Deform, Pull};
pub use paint::{Dab, Paint};
pub use shape::{Normals, Piece, PieceKey};
pub use special::{Collision, Lods, MAX_LODS, hull_edges};
pub use volume::{Cut, DETAIL, Figure, MAX_DETAIL, Reshape, figure_distance};

/// Узел, который двигает всю модель. При новой правке он не вкладывается в себя, а
/// меняется.
const PLACE_NODE: &str = "IsoClay";

/// Картинка цвета материала.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Texture {
    /// Как в файле.
    #[default]
    Keep,
    /// Без картинки.
    None,
    /// Другая: содержимое файла картинки как есть.
    New(std::sync::Arc<Vec<u8>>),
}

/// Правка одного материала.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialEdit {
    /// Новый цвет, линейный.
    pub color: Option<[f32; 3]>,
    pub texture: Texture,
    /// Убрать всё, что покрашено этим материалом.
    pub remove: bool,
    /// Наложить картинку заново «кубом»: каждая грань берёт её с ближайшей стороны
    /// куба; число — сторона одной картинки в единицах файла.
    pub cube: Option<f32>,
    /// Развернуть модель заново (С.9р): поверхность режется на куски, каждый ложится
    /// плоско без растяжек, картинка повторяется плиткой; число — сторона одной картинки
    /// в единицах файла. Есть и это, и `cube` — побеждает развёртка.
    pub unwrap: Option<f32>,
}

/// Что сделать с моделью.
#[derive(Clone, Debug, PartialEq)]
pub struct Edits {
    pub scale: f32,
    pub turn: Quat,
    pub shift: Vec3,
    /// По номеру материала в файле; `None` — сетки без материала.
    pub materials: BTreeMap<Option<usize>, MaterialEdit>,
    /// Какую долю треугольников оставить, 0–1.
    pub keep: f32,
    /// Зеркало после поворота: −1 по оси, которую отражают, иначе 1.
    pub mirror: Vec3,
    /// Убранные куски (номера — как в исходнике, до всех правок).
    pub hidden: std::collections::BTreeSet<PieceKey>,
    pub normals: Normals,
    /// Правки через объём: ровная сетка, толщина, вырезать и прибавить.
    pub reshape: Reshape,
    /// Изгиб, скрутка, сужение.
    pub deform: Deform,
    /// Кисть материала (Мт.4а).
    pub paint: Paint,
    /// Упрощённые версии для дали (С.9п).
    pub lods: Lods,
    /// Формы столкновений (С.9п).
    pub collision: Collision,
}

impl Default for Edits {
    fn default() -> Self {
        Self {
            scale: 1.0,
            turn: Quat::IDENTITY,
            shift: Vec3::ZERO,
            materials: BTreeMap::new(),
            keep: 1.0,
            mirror: Vec3::ONE,
            hidden: Default::default(),
            normals: Normals::Keep,
            reshape: Reshape::default(),
            deform: Deform::default(),
            paint: Paint::default(),
            lods: Lods::Keep,
            collision: Collision::Keep,
        }
    }
}

/// Материал файла, у которого есть треугольники.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub index: Option<usize>,
    pub name: String,
    /// Цвет, линейный.
    pub color: [f32; 3],
    /// Размер картинки цвета, если она есть.
    pub texture: Option<[u32; 2]>,
    pub triangles: usize,
}

/// Разобранный `.glb`.
#[derive(Clone, Debug)]
pub struct Source {
    root: Value,
    data: Vec<u8>,
}

fn list<'a>(root: &'a Value, name: &str) -> &'a [Value] {
    root[name].as_array().map_or(&[], Vec::as_slice)
}

/// То же для правки. Просто `root[name]` дописал бы в файл пустое поле.
fn items<'a>(v: &'a mut Value, name: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = v.get_mut(name).and_then(Value::as_array_mut);
    list.into_iter().flatten()
}

fn number(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok())
}

/// Номер нового элемента списка `name` (списка могло и не быть).
fn push(root: &mut Value, name: &str, v: Value) -> usize {
    if !root[name].is_array() {
        root[name] = json!([]);
    }
    match root[name].as_array_mut() {
        Some(a) => {
            a.push(v);
            a.len() - 1
        }
        None => 0,
    }
}

impl Source {
    pub fn parse(glb: &[u8]) -> Result<Self, String> {
        let word = |at: usize| -> Option<usize> {
            let b = glb.get(at..at + 4)?;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        if !glb.starts_with(b"glTF") || word(4) != Some(2) {
            return Err("это не файл .glb второй версии".into());
        }
        let (mut root, mut data) = (None, Vec::new());
        let mut at = 12;
        while let (Some(len), Some(kind)) = (word(at), glb.get(at + 4..at + 8)) {
            let body = glb
                .get(at + 8..at + 8 + len)
                .ok_or("файл .glb обрывается")?;
            match kind {
                b"JSON" if root.is_none() => {
                    root = Some(serde_json::from_slice(body).map_err(|e| format!(".glb: {e}"))?);
                }
                b"BIN\0" if data.is_empty() => data = body.to_vec(),
                _ => {}
            }
            at += 8 + len.next_multiple_of(4);
        }
        let root: Value = root.ok_or("в .glb нет описания модели")?;
        if !root.is_object() {
            return Err("в .glb нет описания модели".into());
        }
        let buffers = list(&root, "buffers");
        if buffers.len() > 1 || buffers.iter().any(|b| b.get("uri").is_some()) {
            return Err("часть данных модели лежит в других файлах".into());
        }
        // Сжатая геометрия ссылается на данные по-своему; движок её тоже не читает.
        let packed = ["KHR_draco_mesh_compression", "EXT_meshopt_compression"];
        if list(&root, "extensionsUsed")
            .iter()
            .any(|e| packed.iter().any(|p| e == p))
        {
            return Err("геометрия в файле сжата, такие файлы не правятся".into());
        }
        Ok(Self { root, data })
    }

    fn view(&self, index: usize) -> Option<&[u8]> {
        let v = self.root["bufferViews"].get(index)?;
        let from = number(&v["byteOffset"]).unwrap_or(0);
        self.data
            .get(from..from.checked_add(number(&v["byteLength"])?)?)
    }

    fn primitives(&self) -> impl Iterator<Item = &Value> {
        list(&self.root, "meshes")
            .iter()
            .flat_map(|m| list(m, "primitives"))
    }

    fn triangles_of(&self, p: &Value) -> usize {
        if number(&p["mode"]).unwrap_or(4) != 4 {
            return 0;
        }
        let accessor = number(&p["indices"]).or_else(|| number(&p["attributes"]["POSITION"]));
        accessor
            .and_then(|a| number(&self.root["accessors"][a]["count"]))
            .unwrap_or(0)
            / 3
    }

    /// Материалы, которыми что-то покрашено, в порядке появления.
    pub fn materials(&self) -> Vec<Material> {
        let mut out: Vec<Material> = Vec::new();
        let special = self.special_meshes();
        let plain = list(&self.root, "meshes")
            .iter()
            .enumerate()
            .filter(|(m, _)| !special.contains(m))
            .flat_map(|(_, m)| list(m, "primitives"));
        for p in plain {
            let (index, triangles) = (number(&p["material"]), self.triangles_of(p));
            if triangles == 0 {
                continue;
            }
            if let Some(m) = out.iter_mut().find(|m| m.index == index) {
                m.triangles += triangles;
                continue;
            }
            let m = index.map_or(&Value::Null, |i| &self.root["materials"][i]);
            let pbr = &m["pbrMetallicRoughness"];
            let channel = |k: usize| pbr["baseColorFactor"][k].as_f64().map_or(1.0, |v| v as f32);
            out.push(Material {
                index,
                name: match (m["name"].as_str(), index) {
                    (Some(n), _) => n.to_string(),
                    (None, Some(i)) => format!("материал {}", i + 1),
                    (None, None) => "без материала".into(),
                },
                color: [channel(0), channel(1), channel(2)],
                texture: self.picture_size(&pbr["baseColorTexture"]),
                triangles,
            });
        }
        out
    }

    fn picture_size(&self, info: &Value) -> Option<[u32; 2]> {
        let texture = &self.root["textures"][number(&info["index"])?];
        let image = &self.root["images"][number(&texture["source"])?];
        picture::size(self.view(number(&image["bufferView"])?)?)
    }

    /// Новый файл с правками.
    pub fn apply(&self, edits: &Edits) -> Result<Vec<u8>, String> {
        let mut out = self.clone();
        // Дальние версии и столкновения правки не трогают (С.9п): на время правок — долой.
        let special = out.detach_special();
        // Поменялась ли форма: тогда прежние дальние версии ей уже не подходят.
        let reshaped = !edits.hidden.is_empty()
            || !edits.reshape.is_empty()
            || !edits.deform.is_empty()
            || !edits.paint.is_empty()
            || edits.keep < 1.0
            || edits
                .materials
                .values()
                .any(|e| e.remove || e.cube.is_some() || e.unwrap.is_some());
        // Куски знают свои сетки по номерам исходника — первыми, пока номера те же.
        out.cut(&edits.hidden)?;
        for (index, e) in &edits.materials {
            out.repaint(*index, e)?;
        }
        out.remove(edits);
        out.reshape(&edits.reshape)?;
        let mut sockets = out.socket_frames(&special);
        if !edits.deform.is_empty() {
            out.deform(&edits.deform, &mut sockets)?;
            out.set_socket_frames(&special, &sockets);
        }
        if edits.keep < 1.0 {
            out.reduce(edits.keep.max(0.0))?;
        }
        out.paint(&edits.paint)?;
        for (index, e) in &edits.materials {
            if e.remove {
                continue;
            }
            if let Some(tile) = e.unwrap {
                out.unwrap(*index, tile)?;
            } else if let Some(tile) = e.cube {
                out.cube(*index, tile)?;
            }
        }
        if let Normals::Angle(angle) = edits.normals {
            out.renormal(angle)?;
        }
        out.make_collision(edits.collision)?;
        if let Lods::Make(n) = edits.lods {
            out.make_lods(n)?;
        }
        out.attach_special(special, |role| match role {
            special::Role::Lod => edits.lods == Lods::Keep && !reshaped,
            special::Role::Hull => edits.collision == Collision::Keep,
            special::Role::Socket => true,
        });
        out.place(edits)?;
        out.sweep();
        pack_glb(out.root, out.data)
    }

    fn append(&mut self, bytes: &[u8]) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        let view = json!({
            "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len(),
        });
        self.data.extend_from_slice(bytes);
        push(&mut self.root, "bufferViews", view)
    }

    fn repaint(&mut self, index: Option<usize>, e: &MaterialEdit) -> Result<(), String> {
        if e.remove || (e.color.is_none() && e.texture == Texture::Keep) {
            return Ok(());
        }
        let index = match index {
            Some(i) => i,
            // У сеток без материала он появляется.
            None => {
                let new = push(&mut self.root, "materials", json!({ "name": "цвет" }));
                self.each_primitive(|p| {
                    if p.get("material").is_none() {
                        p["material"] = json!(new);
                    }
                    true
                });
                new
            }
        };
        let texture = match &e.texture {
            Texture::New(bytes) => {
                let (bytes, mime) = picture::for_gltf(bytes.to_vec())?;
                let view = self.append(&bytes);
                let image = json!({ "bufferView": view, "mimeType": mime });
                let source = push(&mut self.root, "images", image);
                let texture = push(&mut self.root, "textures", json!({ "source": source }));
                Some(texture)
            }
            _ => None,
        };
        let m = self.root["materials"]
            .get_mut(index)
            .ok_or("в модели нет такого материала")?;
        if !m["pbrMetallicRoughness"].is_object() {
            // Без этого раздела glTF считает материал металлом.
            m["pbrMetallicRoughness"] = json!({ "metallicFactor": 0.0, "roughnessFactor": 0.8 });
        }
        let pbr = &mut m["pbrMetallicRoughness"];
        if let Some([r, g, b]) = e.color {
            let alpha = pbr["baseColorFactor"][3].as_f64().unwrap_or(1.0);
            pbr["baseColorFactor"] = json!([r, g, b, alpha]);
        }
        match (&e.texture, texture) {
            (_, Some(t)) => {
                // Сдвиг и повтор прежней картинки остаются.
                if pbr["baseColorTexture"].is_object() {
                    pbr["baseColorTexture"]["index"] = json!(t);
                } else {
                    pbr["baseColorTexture"] = json!({ "index": t });
                }
            }
            (Texture::None, _) => {
                if let Some(p) = pbr.as_object_mut() {
                    p.remove("baseColorTexture");
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Обойти сетки; `false` — выкинуть эту.
    fn each_primitive(&mut self, mut keep: impl FnMut(&mut Value) -> bool) {
        for m in items(&mut self.root, "meshes") {
            if let Some(list) = m.get_mut("primitives").and_then(Value::as_array_mut) {
                list.retain_mut(&mut keep);
            }
        }
    }

    fn remove(&mut self, edits: &Edits) {
        let gone = |p: &Value| {
            let e = edits.materials.get(&number(&p["material"]));
            e.is_some_and(|e| e.remove)
        };
        if !edits.materials.values().any(|e| e.remove) {
            return;
        }
        self.each_primitive(|p| !gone(p));
        self.drop_empty_meshes();
    }

    fn drop_empty_meshes(&mut self) {
        // Пустых сеток в glTF не бывает: узлы остаются (на них держатся кости), а сетка
        // у них пропадает.
        let mut next = 0;
        let mut map = HashMap::new();
        if let Some(meshes) = self.root.get_mut("meshes").and_then(Value::as_array_mut) {
            let mut at = 0;
            meshes.retain(|m| {
                let full = !list(m, "primitives").is_empty();
                if full {
                    map.insert(at, next);
                    next += 1;
                }
                at += 1;
                full
            });
        }
        for n in items(&mut self.root, "nodes") {
            let Some(n) = n.as_object_mut() else { continue };
            let Some(mesh) = n.get("mesh").and_then(number) else {
                continue;
            };
            match map.get(&mesh) {
                Some(new) => {
                    n.insert("mesh".into(), json!(new));
                }
                None => {
                    n.remove("mesh");
                    n.remove("skin");
                    n.remove("weights");
                }
            }
        }
    }

    /// Меньше треугольников: у каждой сетки остаётся доля `keep`.
    fn reduce(&mut self, keep: f32) -> Result<(), String> {
        let count = list(&self.root, "meshes").len();
        for m in 0..count {
            for p in 0..list(&self.root["meshes"][m], "primitives").len() {
                let old = self.root["meshes"][m]["primitives"][p].clone();
                if let Some(new) = self.reduced(&old, keep)? {
                    self.root["meshes"][m]["primitives"][p] = new;
                }
            }
        }
        Ok(())
    }

    fn reduced(&mut self, p: &Value, keep: f32) -> Result<Option<Value>, String> {
        let before = self.triangles_of(p);
        // Совсем мелкие детали не трогаем: от них ничего не останется.
        if before < 12 {
            return Ok(None);
        }
        let Some(points) = number(&p["attributes"]["POSITION"]).and_then(|a| self.floats(a, 3))
        else {
            return Ok(None);
        };
        let count = points.len() / 3;
        let indices = match number(&p["indices"]) {
            Some(a) => self.indices(a).ok_or("номера вершин модели не читаются")?,
            None => (0..count as u32).collect(),
        };
        if indices.iter().any(|i| *i as usize >= count) {
            return Err("номер вершины за концом списка".into());
        }
        // Кроме формы, бережём нормали и точки картинки.
        let read = |name: &str, n: usize| {
            let v = number(&p["attributes"][name]).and_then(|a| self.floats(a, n));
            v.filter(|v| v.len() == count * n)
        };
        let (normals, uvs) = (read("NORMAL", 3), read("TEXCOORD_0", 2));
        let mut extra = vec![0.0f32; count * 5];
        for (i, e) in extra.chunks_exact_mut(5).enumerate() {
            if let Some(n) = &normals {
                e[..3].copy_from_slice(&n[i * 3..i * 3 + 3]);
            }
            if let Some(u) = &uvs {
                e[3..].copy_from_slice(&u[i * 2..i * 2 + 2]);
            }
        }
        let target = ((before as f32 * keep).round() as usize).max(4) * 3;
        let small = shrink(&indices, &points, &extra, target)?;
        if small.is_empty() || small.len() >= indices.len() {
            return Ok(None);
        }
        // Лишние вершины не пишем.
        let mut map = vec![u32::MAX; count];
        let mut used = Vec::new();
        let small: Vec<u32> = small
            .iter()
            .map(|i| {
                let to = &mut map[*i as usize];
                if *to == u32::MAX {
                    *to = used.len() as u32;
                    used.push(*i as usize);
                }
                *to
            })
            .collect();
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
        let bytes: Vec<u8> = small.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.append(&bytes);
        let accessor = json!({
            "bufferView": view, "componentType": 5125, "count": small.len(), "type": "SCALAR",
        });
        new["indices"] = json!(push(&mut self.root, "accessors", accessor));
        Ok(Some(new))
    }

    /// Записи данных `index` как есть: байты каждой и вид чисел.
    fn rows(&self, index: usize) -> Option<(Vec<&[u8]>, u64)> {
        let a = self.root["accessors"].get(index)?;
        if a.get("sparse").is_some() {
            return None;
        }
        let kind = a["componentType"].as_u64()?;
        let part = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let parts = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            // Матриц у вершин не бывает.
            _ => return None,
        };
        let (size, view) = (part * parts, number(&a["bufferView"])?);
        let bytes = self.view(view)?;
        let step = number(&self.root["bufferViews"][view]["byteStride"]).unwrap_or(size);
        let from = number(&a["byteOffset"]).unwrap_or(0);
        (0..number(&a["count"])?)
            .map(|i| {
                let at = i.checked_mul(step)?.checked_add(from)?;
                bytes.get(at..at.checked_add(size)?)
            })
            .collect::<Option<Vec<_>>>()
            .map(|rows| (rows, kind))
    }

    fn floats(&self, index: usize, parts: usize) -> Option<Vec<f32>> {
        let (rows, kind) = self.rows(index)?;
        if kind != 5126 || rows.first().is_some_and(|r| r.len() != parts * 4) {
            return None;
        }
        let read = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let out: Vec<f32> = rows
            .iter()
            .flat_map(|r| r.chunks_exact(4).map(read))
            .collect();
        out.iter().all(|v| v.is_finite()).then_some(out)
    }

    fn indices(&self, index: usize) -> Option<Vec<u32>> {
        let (rows, _) = self.rows(index)?;
        rows.iter()
            .map(|r| match r {
                [a] => Some(u32::from(*a)),
                [a, b] => Some(u32::from(u16::from_le_bytes([*a, *b]))),
                [a, b, c, d] => Some(u32::from_le_bytes([*a, *b, *c, *d])),
                _ => None,
            })
            .collect()
    }

    /// Те же данные только для вершин `used`; ответ — их номер.
    fn picked(&mut self, index: usize, used: &[usize], range: bool) -> Result<usize, String> {
        let bad = "данные вершин модели не читаются";
        let (rows, _) = self.rows(index).ok_or(bad)?;
        let step = rows.first().map_or(4, |r| r.len()).next_multiple_of(4);
        let mut bytes = Vec::with_capacity(used.len() * step);
        for i in used {
            bytes.extend_from_slice(rows.get(*i).ok_or(bad)?);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
        }
        let mut accessor = self.root["accessors"][index].clone();
        let view = self.append(&bytes);
        self.root["bufferViews"][view]["byteStride"] = json!(step);
        if let Some(a) = accessor.as_object_mut() {
            for key in ["byteOffset", "min", "max"] {
                a.remove(key);
            }
        }
        accessor["bufferView"] = json!(view);
        accessor["count"] = json!(used.len());
        let new = push(&mut self.root, "accessors", accessor);
        if range && let Some(v) = self.floats(new, 3) {
            let edge = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..3)
                    .map(|k| v.iter().skip(k).step_by(3).fold(start, |m, x| pick(m, *x)))
                    .collect()
            };
            self.root["accessors"][new]["min"] = json!(edge(f32::INFINITY, f32::min));
            self.root["accessors"][new]["max"] = json!(edge(f32::NEG_INFINITY, f32::max));
        }
        Ok(new)
    }

    /// Размер, поворот и сдвиг: общий узел над всей моделью (кости и анимации идут с ним).
    fn place(&mut self, e: &Edits) -> Result<(), String> {
        if (e.scale, e.turn, e.shift, e.mirror) == (1.0, Quat::IDENTITY, Vec3::ZERO, Vec3::ONE) {
            return Ok(());
        }
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let roots = self.root["scenes"][scene]["nodes"].clone();
        let roots = roots.as_array().filter(|r| !r.is_empty());
        let roots = roots.ok_or("в файле нет сцены")?.clone();
        let own = match &roots[..] {
            [one] => number(one).filter(|i| self.root["nodes"][*i]["name"] == PLACE_NODE),
            _ => None,
        };
        let new = Mat4::from_translation(e.shift)
            * Mat4::from_scale(e.mirror)
            * Mat4::from_scale_rotation_translation(Vec3::splat(e.scale), e.turn, Vec3::ZERO);
        let (at, all) = match own {
            Some(i) => {
                let n = &self.root["nodes"][i];
                let floats = |name: &str| -> Vec<f32> {
                    list(n, name)
                        .iter()
                        .filter_map(|v| v.as_f64().map(|v| v as f32))
                        .collect()
                };
                let (t, r, s) = (floats("translation"), floats("rotation"), floats("scale"));
                let vec = |v: &[f32], or: Vec3| match v {
                    [x, y, z] => Vec3::new(*x, *y, *z),
                    _ => or,
                };
                let turn = match r[..] {
                    [x, y, z, w] => Quat::from_xyzw(x, y, z, w),
                    _ => Quat::IDENTITY,
                };
                let old = Mat4::from_scale_rotation_translation(
                    vec(&s, Vec3::ONE),
                    turn,
                    vec(&t, Vec3::ZERO),
                );
                (i, new * old)
            }
            None => {
                let node = json!({ "name": PLACE_NODE, "children": roots });
                let at = push(&mut self.root, "nodes", node);
                self.root["scenes"][scene]["nodes"] = json!([at]);
                (at, new)
            }
        };
        let (s, r, t) = all.to_scale_rotation_translation();
        let n = &mut self.root["nodes"][at];
        n["scale"] = json!(s.to_array());
        n["rotation"] = json!(r.normalize().to_array());
        n["translation"] = json!(t.to_array());
        Ok(())
    }

    /// Выкинуть данные, на которые больше никто не ссылается (прежние картинки и вершины).
    fn sweep(&mut self) {
        // Незнакомые расширения могут ссылаться на данные по-своему: тогда файл просто
        // останется больше.
        let known = |e: &Value| {
            let e = e.as_str().unwrap_or_default();
            e.starts_with("KHR_materials_")
                || ["KHR_texture_transform", "KHR_lights_punctual"].contains(&e)
        };
        if !list(&self.root, "extensionsUsed").iter().all(known) {
            return;
        }
        let gone = |p: &Value| p.get("extensions").is_some();
        if self.primitives().any(gone) {
            return;
        }
        self.sweep_list("textures", &mut |root, f| {
            for m in items(root, "materials") {
                texture_refs(m, f);
            }
        });
        self.sweep_list("images", &mut |root, f| {
            for t in items(root, "textures") {
                reference(t, "source", f);
            }
        });
        self.sweep_list("accessors", &mut |root, f| {
            for m in items(root, "meshes") {
                for p in items(m, "primitives") {
                    reference(p, "indices", f);
                    items(p, "targets").for_each(|t| all_refs(t, f));
                    if let Some(a) = p.get_mut("attributes") {
                        all_refs(a, f);
                    }
                }
            }
            for s in items(root, "skins") {
                reference(s, "inverseBindMatrices", f);
            }
            for a in items(root, "animations") {
                for s in items(a, "samplers") {
                    reference(s, "input", f);
                    reference(s, "output", f);
                }
            }
        });
        let mut views = |root: &mut Value, f: &mut dyn FnMut(&mut Value)| {
            for name in ["accessors", "images"] {
                for a in items(root, name) {
                    reference(a, "bufferView", f);
                    if let Some(s) = a.get_mut("sparse") {
                        reference(&mut s["indices"], "bufferView", f);
                        reference(&mut s["values"], "bufferView", f);
                    }
                }
            }
        };
        self.sweep_list("bufferViews", &mut views);
        let mut data = Vec::with_capacity(self.data.len());
        for i in 0..list(&self.root, "bufferViews").len() {
            let from = data.len();
            data.extend_from_slice(self.view(i).unwrap_or_default());
            data.resize(data.len().next_multiple_of(4), 0);
            self.root["bufferViews"][i]["byteOffset"] = json!(from);
        }
        self.data = data;
    }

    /// Оставить в списке `name` только то, на что есть ссылки; `refs` обходит все ссылки.
    fn sweep_list(&mut self, name: &str, refs: &mut Refs) {
        let mut used = HashSet::new();
        refs(&mut self.root, &mut |v| {
            used.extend(number(v));
        });
        let old = list(&self.root, name).len();
        if (0..old).all(|i| used.contains(&i)) {
            return;
        }
        let mut map = vec![0; old];
        let mut at = 0;
        let mut next = 0;
        if let Some(l) = self.root.get_mut(name).and_then(Value::as_array_mut) {
            l.retain(|_| {
                let keep = used.contains(&at);
                map[at] = next;
                next += usize::from(keep);
                at += 1;
                keep
            });
        }
        refs(&mut self.root, &mut |v| {
            if let Some(new) = number(v).and_then(|i| map.get(i)) {
                *v = json!(new);
            }
        });
        // Пустых списков в glTF не бывает.
        if next == 0
            && let Some(root) = self.root.as_object_mut()
        {
            root.remove(name);
        }
    }
}

type Refs<'a> = dyn FnMut(&mut Value, &mut dyn FnMut(&mut Value)) + 'a;

fn reference(v: &mut Value, name: &str, f: &mut dyn FnMut(&mut Value)) {
    if let Some(r) = v.get_mut(name) {
        f(r);
    }
}

fn all_refs(v: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    v.as_object_mut()
        .into_iter()
        .flat_map(Map::values_mut)
        .for_each(f);
}

/// Ссылки материала на картинки: `…Texture: { index }`, в том числе в расширениях.
fn texture_refs(v: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    for (name, v) in v.as_object_mut().into_iter().flatten() {
        if name.ends_with("Texture") {
            reference(v, "index", f);
        } else {
            texture_refs(v, f);
        }
    }
}

/// Не больше `target` номеров вершин (если форма позволяет).
fn shrink(
    indices: &[u32],
    points: &[f32],
    extra: &[f32],
    target: usize,
) -> Result<Vec<u32>, String> {
    use meshopt::{SimplifyOptions as O, VertexDataAdapter};
    let bytes: Vec<u8> = points.iter().flat_map(|v| v.to_ne_bytes()).collect();
    let vertices = VertexDataAdapter::new(&bytes, 12, 0).map_err(|e| e.to_string())?;
    let locks = vec![false; points.len() / 3];
    let run = |options: O, error: f32| {
        let weights = [0.5, 0.5, 0.5, 1.0, 1.0];
        meshopt::simplify_with_attributes_and_locks(
            indices,
            &vertices,
            extra,
            &weights,
            5 * size_of::<f32>(),
            &locks,
            target,
            error,
            options,
            None,
        )
    };
    // Первый способ, который дошёл до цели; не дошёл ни один — лучший из них.
    // Предела ошибки почти нет: сколько оставить, решает человек и видит, что вышло.
    let any = 1.0e10;
    let ways = [
        (O::None, any),
        // Мешают швы (у гранёных моделей они на каждом ребре): разрешаем их сдвигать.
        (O::Permissive, any),
        // Мешают мелкие отдельные куски (листья, болты): самые незаметные пропадают.
        // Без предела ошибки так пропала бы вся модель.
        (O::Permissive | O::Prune, 0.1),
    ];
    let mut best = indices.to_vec();
    for (options, error) in ways {
        let new = run(options, error);
        if !new.is_empty() && new.len() < best.len() {
            best = new;
        }
        if best.len() <= target + target / 10 {
            break;
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Look, Looks, convert_bytes};

    struct Red;

    impl Looks for Red {
        fn look(&self, _: &str, _: usize, _: &[String]) -> Look {
            Look {
                color: Some([1.0, 0.0, 0.0]),
                texture: None,
            }
        }
    }

    /// Гладкая волнистая сетка `n`×`n` клеток материалом `a` и треугольник материалом `b`.
    fn hills(n: usize) -> Vec<u8> {
        let mut t = String::new();
        for y in 0..=n {
            for x in 0..=n {
                let (x, y) = (x as f32 / n as f32, y as f32 / n as f32);
                let h = (x * 6.0).sin() * (y * 5.0).cos() * 0.1;
                t += &format!("v {x} {h} {y}\nvt {x} {y}\n");
            }
        }
        t += "v 0 1 0\nv 1 1 0\nv 0 2 0\nusemtl a\n";
        let at = |x: usize, y: usize| y * (n + 1) + x + 1;
        for y in 0..n {
            for x in 0..n {
                let q = [at(x, y), at(x, y + 1), at(x + 1, y + 1), at(x + 1, y)];
                t += &format!(
                    "f {0}/{0} {1}/{1} {2}/{2} {3}/{3}\n",
                    q[0], q[1], q[2], q[3]
                );
            }
        }
        let k = (n + 1) * (n + 1);
        t += &format!("usemtl b\nf {} {} {}\n", k + 1, k + 2, k + 3);
        convert_bytes(t.as_bytes(), &Red).unwrap().glb
    }

    fn png(side: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(side, side, image::Rgb([9, 200, 30]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn load(glb: &[u8]) -> reyvec_sdf::model3d::Model {
        reyvec_sdf::model3d::from_bytes(glb, None, 1.0).unwrap()
    }

    fn edge(m: &reyvec_sdf::model3d::Model) -> (Vec3, Vec3) {
        let all = m.parts.iter().flat_map(|p| p.triangles.iter().flatten());
        all.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
            (a.min(*p), b.max(*p))
        })
    }

    #[test]
    fn nothing_to_do_keeps_the_model() {
        let glb = hills(8);
        let s = Source::parse(&glb).unwrap();
        let new = s.apply(&Edits::default()).unwrap();
        let (a, b) = (load(&glb), load(&new));
        assert_eq!(a.triangle_count(), b.triangle_count());
        assert_eq!(edge(&a), edge(&b));
        assert!(new.len() <= glb.len() + 64);
    }

    #[test]
    fn placing_twice_adds_up_in_one_node() {
        let glb = hills(4);
        let e = Edits {
            scale: 2.0,
            turn: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            shift: Vec3::new(1.0, 2.0, 3.0),
            ..Default::default()
        };
        let one = Source::parse(&glb).unwrap().apply(&e).unwrap();
        let s = Source::parse(&one).unwrap();
        let nodes = list(&s.root, "nodes").len();
        let two = s.apply(&e).unwrap();
        assert_eq!(
            list(&Source::parse(&two).unwrap().root, "nodes").len(),
            nodes
        );
        let place = |p: Vec3| e.turn * (p * e.scale) + e.shift;
        let points = |g: &[u8]| -> Vec<Vec3> {
            let m = load(g);
            let all = m.parts.iter().flat_map(|p| p.triangles.iter().flatten());
            all.copied().collect()
        };
        for (a, b) in points(&glb).iter().zip(points(&two)) {
            assert!(place(place(*a)).distance(b) < 1e-4);
        }
    }

    #[test]
    fn materials_change_colour_picture_and_go_away() {
        let glb = hills(4);
        let s = Source::parse(&glb).unwrap();
        let old = s.materials();
        assert_eq!(old.len(), 2);
        assert_eq!((old[0].triangles, old[1].triangles), (32, 1));
        assert_eq!(old[0].color, [1.0, 0.0, 0.0]);
        let picture = png(64);
        let mut e = Edits::default();
        e.materials.insert(
            old[0].index,
            MaterialEdit {
                color: Some([0.5, 0.25, 1.0]),
                texture: Texture::New(picture.clone().into()),
                remove: false,
                cube: None,
                unwrap: None,
            },
        );
        let hide = MaterialEdit {
            remove: true,
            ..Default::default()
        };
        e.materials.insert(old[1].index, hide.clone());
        let new = s.apply(&e).unwrap();
        let s = Source::parse(&new).unwrap();
        let now = s.materials();
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].color, [0.5, 0.25, 1.0]);
        assert_eq!(now[0].texture, Some([64, 64]));
        let m = load(&new);
        assert_eq!((m.triangle_count(), m.textures.len()), (32, 1));
        // Картинку убрали — её байтов в файле больше нет.
        let mut e = Edits::default();
        e.materials.insert(
            now[0].index,
            MaterialEdit {
                texture: Texture::None,
                ..Default::default()
            },
        );
        let bare = s.apply(&e).unwrap();
        assert!(bare.len() + picture.len() <= new.len());
        assert!(load(&bare).textures.is_empty());
        // Убрали всё — движок такое не нарисует, но и паники нет.
        let mut e = Edits::default();
        for m in &old {
            e.materials.insert(m.index, hide.clone());
        }
        let none = Source::parse(&glb).unwrap().apply(&e).unwrap();
        assert!(reyvec_sdf::model3d::from_bytes(&none, None, 1.0).is_err());
    }

    #[test]
    fn fewer_triangles_keep_the_shape() {
        let glb = hills(60);
        let e = Edits {
            keep: 0.1,
            ..Default::default()
        };
        let new = Source::parse(&glb).unwrap().apply(&e).unwrap();
        let (a, b) = (load(&glb), load(&new));
        assert_eq!(a.triangle_count(), 7201);
        assert!(
            (500..=800).contains(&b.triangle_count()),
            "{}",
            b.triangle_count()
        );
        let ((lo, hi), (lo2, hi2)) = (edge(&a), edge(&b));
        assert!(lo.distance(lo2) < 0.03 && hi.distance(hi2) < 0.03);
        assert!(new.len() * 4 < glb.len(), "лишние вершины не пишутся");
    }

    #[test]
    fn skeleton_and_clips_survive() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli/strazh.glb"
        );
        let glb = std::fs::read(path).unwrap();
        let e = Edits {
            scale: 2.0,
            keep: 0.5,
            ..Default::default()
        };
        let new = Source::parse(&glb).unwrap().apply(&e).unwrap();
        let (a, b) = (load(&glb), load(&new));
        assert!(b.triangle_count() < a.triangle_count());
        let ((lo, hi), (lo2, hi2)) = (edge(&a), edge(&b));
        assert!((hi2.y - lo2.y - 2.0 * (hi.y - lo.y)).abs() < 0.1);
        let (sa, sb) = (a.skeleton.unwrap(), b.skeleton.unwrap());
        assert_eq!(sa.clips.len(), sb.clips.len());
        let (ma, mb) = (sa.matrices(Some(0), 0.3), sb.matrices(Some(0), 0.3));
        let twice = Mat4::from_scale(Vec3::splat(2.0));
        for (a, b) in ma.iter().zip(&mb) {
            assert!((twice * *a).abs_diff_eq(*b, 1e-3));
        }
    }

    /// Два кубика одного материала, у второго вершины по граням свои (как в файлах).
    fn two_cubes() -> Vec<u8> {
        let mut t = String::from("usemtl a\n");
        for (k, x) in [0.0f32, 3.0].iter().enumerate() {
            for c in 0..8 {
                let v = [c & 1, (c >> 1) & 1, (c >> 2) & 1].map(|b| b as f32);
                t += &format!("v {} {} {}\n", v[0] + x, v[1], v[2]);
            }
            let o = k * 8 + 1;
            for q in [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 4, 6, 2],
                [1, 3, 7, 5],
            ] {
                t += &format!("f {} {} {} {}\n", q[0] + o, q[1] + o, q[2] + o, q[3] + o);
            }
        }
        convert_bytes(t.as_bytes(), &Red).unwrap().glb
    }

    #[test]
    fn pieces_are_found_and_removed() {
        let glb = two_cubes();
        let s = Source::parse(&glb).unwrap();
        let pieces = s.pieces();
        assert_eq!(pieces.len(), 2, "{pieces:?}");
        assert_eq!((pieces[0].triangles, pieces[1].triangles), (12, 12));
        assert!(pieces[1].lo.x > 2.9 && pieces[1].hi.x < 4.1);
        let mut e = Edits::default();
        e.hidden.insert(pieces[0].key);
        let new = s.apply(&e).unwrap();
        let m = load(&new);
        assert_eq!(m.triangle_count(), 12);
        assert!(edge(&m).0.x > 2.9);
        // Оба убраны — сетки нет совсем, но файл читается.
        e.hidden.insert(pieces[1].key);
        let none = s.apply(&e).unwrap();
        assert!(Source::parse(&none).unwrap().pieces().is_empty());
    }

    #[test]
    fn normals_follow_the_angle() {
        let s = Source::parse(&two_cubes()).unwrap();
        let normals = |angle: f32| {
            let e = Edits {
                normals: Normals::Angle(angle),
                ..Default::default()
            };
            let m = load(&s.apply(&e).unwrap());
            m.parts[0].normals.clone()
        };
        // Кубик под углом 30°: у каждой грани свои плоские нормали.
        for (t, n) in load(&s.apply(&Edits::default()).unwrap()).parts[0]
            .triangles
            .iter()
            .zip(normals(30.0))
        {
            let flat = (t[1] - t[0]).cross(t[2] - t[0]).normalize();
            assert!(n.iter().all(|n| n.dot(flat) > 0.999), "{n:?} {flat}");
        }
        // Всё гладко: в углу кубика нормаль смотрит наискосок.
        let smooth = normals(180.0);
        assert!(smooth.iter().flatten().all(|n| n.abs().min_element() > 0.5));
    }

    #[test]
    fn mirror_flips_the_model_and_keeps_faces_outside() {
        let glb = two_cubes();
        let e = Edits {
            mirror: Vec3::new(-1.0, 1.0, 1.0),
            ..Default::default()
        };
        let new = Source::parse(&glb).unwrap().apply(&e).unwrap();
        let (a, b) = (load(&glb), load(&new));
        let ((lo, hi), (lo2, hi2)) = (edge(&a), edge(&b));
        assert!((lo2.x + hi.x).abs() < 1e-4 && (hi2.x + lo.x).abs() < 1e-4);
        // Лицевая сторона снаружи: нормаль грани смотрит от середины кубика.
        for t in &b.parts[0].triangles {
            let middle = (t[0] + t[1] + t[2]) / 3.0;
            let centre = if middle.x < -2.0 {
                Vec3::new(-3.5, 0.5, 0.5)
            } else {
                Vec3::new(-0.5, 0.5, 0.5)
            };
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            assert!(n.dot(middle - centre) > 0.0, "{t:?}");
        }
    }

    #[test]
    fn mirrored_skeleton_keeps_faces_outside() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli/strazh.glb"
        );
        let glb = std::fs::read(path).unwrap();
        let e = Edits {
            mirror: Vec3::new(1.0, 1.0, -1.0),
            ..Default::default()
        };
        let new = Source::parse(&glb).unwrap().apply(&e).unwrap();
        // Грань и нормали её вершин смотрят в одну сторону.
        let agree = |g: &[u8]| {
            let m = load(g);
            let (mut yes, mut all) = (0, 0);
            for p in &m.parts {
                for (t, n) in p.triangles.iter().zip(&p.normals) {
                    let face = (t[1] - t[0]).cross(t[2] - t[0]);
                    yes += usize::from(face.dot(n[0] + n[1] + n[2]) > 0.0);
                    all += 1;
                }
            }
            yes as f32 / all.max(1) as f32
        };
        let (before, after) = (agree(&glb), agree(&new));
        assert!(before > 0.9 && after > 0.9, "{before} {after}");
    }

    fn reshaped(glb: &[u8], r: Reshape) -> reyvec_sdf::model3d::Model {
        let e = Edits {
            reshape: r,
            ..Default::default()
        };
        load(&Source::parse(glb).unwrap().apply(&e).unwrap())
    }

    /// Плоские грани ровно на клетках объёма (ящик 0,7 м на 24 или 48 клеток) раньше
    /// пропадали целиком: сетка выходила дырявой, без тени. Теперь замкнута при любой
    /// подробности.
    #[test]
    fn remesh_of_a_box_stays_closed_at_any_detail() {
        let glb = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models/crate.glb"
        ))
        .unwrap();
        for detail in [16, 24, 32, 48, 64] {
            let r = Reshape {
                remesh: true,
                detail,
                ..Default::default()
            };
            let m = reshaped(&glb, r);
            let all: Vec<[Vec3; 3]> = m
                .parts
                .iter()
                .flat_map(|p| p.triangles.iter().copied())
                .collect();
            assert_eq!(volume::open_edges(&all), 0, "подробность {detail}");
            let (lo, hi) = edge(&m);
            assert!((hi - lo - Vec3::splat(0.7)).abs().max_element() < 0.7 / detail as f32 * 1.5);
        }
    }

    #[test]
    fn remesh_keeps_size_and_material() {
        let glb = two_cubes();
        let m = reshaped(
            &glb,
            Reshape {
                detail: 48,
                remesh: true,
                ..Default::default()
            },
        );
        let ((lo, hi), (lo2, hi2)) = (edge(&load(&glb)), edge(&m));
        let voxel = 4.0 / 48.0;
        assert!(
            lo.distance(lo2) < voxel && hi.distance(hi2) < voxel,
            "{lo2} {hi2}"
        );
        assert_eq!(m.parts.len(), 1);
        assert!(m.triangle_count() > 24);
        // Ровная частая сетка (её потом гнут и тянут), лицевая сторона снаружи.
        assert!(m.triangle_count() > 2000, "{}", m.triangle_count());
        for t in &m.parts[0].triangles {
            let middle = (t[0] + t[1] + t[2]) / 3.0;
            let centre = Vec3::new(if middle.x > 2.0 { 3.5 } else { 0.5 }, 0.5, 0.5);
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            assert!(n.dot(middle - centre) > 0.0, "{t:?}");
        }
    }

    #[test]
    fn figures_cut_and_add() {
        let glb = two_cubes();
        let corner = Vec3::new(1.0, 1.0, 1.0);
        let ball = Cut {
            figure: Figure::Ball,
            add: false,
            center: corner,
            turn: Quat::IDENTITY,
            half: Vec3::splat(0.5),
        };
        let r = Reshape {
            detail: 64,
            cuts: vec![ball],
            ..Default::default()
        };
        let m = reshaped(&glb, r);
        let near = m
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten())
            .map(|p| p.distance(corner))
            .fold(f32::INFINITY, f32::min);
        assert!(near > 0.4, "угол кубика вырезан шаром: {near}");
        let tower = Cut {
            figure: Figure::Cylinder,
            add: true,
            center: Vec3::new(3.5, 1.5, 0.5),
            turn: Quat::from_rotation_y(0.7),
            half: Vec3::new(0.3, 1.0, 0.3),
        };
        let r = Reshape {
            detail: 64,
            cuts: vec![tower],
            ..Default::default()
        };
        let tower = reshaped(&glb, r);
        let (_, hi) = edge(&tower);
        // Кубики замкнуты: башня прибавлена точно по треугольникам, а не через объём.
        assert!((hi.y - 2.5).abs() < 1.0e-4, "{hi}");
        // Нетронутые грани кубиков остались как были: 12 треугольников на кубик,
        // остальное — цилиндр и шов вокруг него.
        assert!(tower.triangle_count() < 600, "{}", tower.triangle_count());
        let r = Reshape {
            detail: 64,
            grow: 0.25,
            ..Default::default()
        };
        let (lo, hi) = edge(&reshaped(&glb, r));
        assert!(
            (lo.y + 0.25).abs() < 0.08 && (hi.x - 4.25).abs() < 0.08,
            "{lo} {hi}"
        );
    }

    #[test]
    fn exact_cut_keeps_the_picture_of_untouched_faces() {
        // Кубик, у каждой грани своя картинка: на рёбрах вершины раздвоены (швы).
        let mut t = String::from("usemtl a\n");
        for c in 0..8 {
            let v = [c & 1, (c >> 1) & 1, (c >> 2) & 1];
            t += &format!("v {} {} {}\n", v[0], v[1], v[2]);
        }
        let mut uv = 0;
        for q in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            // Точки картинки грани — две её координаты, что меняются вдоль грани.
            let corner = |c: usize| [c & 1, (c >> 1) & 1, (c >> 2) & 1];
            let fixed = (0..3).find(|a| q.iter().all(|c| corner(*c)[*a] == corner(q[0])[*a]));
            let axes: Vec<usize> = (0..3).filter(|a| Some(*a) != fixed).collect();
            for c in q {
                let k = corner(c);
                t += &format!("vt {} {}\n", k[axes[0]], k[axes[1]]);
            }
            t += &format!(
                "f {}/{} {}/{} {}/{} {}/{}\n",
                q[0] + 1,
                uv + 1,
                q[1] + 1,
                uv + 2,
                q[2] + 1,
                uv + 3,
                q[3] + 1,
                uv + 4
            );
            uv += 4;
        }
        let glb = convert_bytes(t.as_bytes(), &Red).unwrap().glb;
        let s = Source::parse(&glb).unwrap();
        let mut e = Edits {
            reshape: Reshape {
                detail: 64,
                cuts: vec![Cut {
                    figure: Figure::Ball,
                    add: false,
                    center: Vec3::ONE,
                    turn: Quat::IDENTITY,
                    half: Vec3::splat(0.5),
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        e.materials.insert(
            s.materials()[0].index,
            MaterialEdit {
                texture: Texture::New(png(8).into()),
                ..Default::default()
            },
        );
        let m = load(&s.apply(&e).unwrap());
        let part = m.parts.iter().find(|p| p.texture.is_some()).unwrap();
        let mut checked = 0;
        for (tri, uvs) in part.triangles.iter().zip(&part.uvs) {
            // Грань z = 0 далеко от вырезанного угла (1, 1, 1): картинка там та же
            // (у glTF ось картинки v смотрит вниз: v = 1 − y).
            if tri.iter().all(|p| p.z.abs() < 1.0e-6) {
                for (p, u) in tri.iter().zip(uvs) {
                    assert!(
                        (p.x - u.x).abs() < 1.0e-4 && (1.0 - p.y - u.y).abs() < 1.0e-4,
                        "{p} {u}"
                    );
                }
                checked += 1;
            }
        }
        assert!(checked >= 2, "{checked}");
    }

    #[test]
    fn remesh_carries_the_picture() {
        let glb = hills(8);
        let s = Source::parse(&glb).unwrap();
        let mut e = Edits {
            reshape: Reshape {
                detail: 40,
                remesh: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let index = s.materials()[0].index;
        e.materials.insert(
            index,
            MaterialEdit {
                texture: Texture::New(png(8).into()),
                ..Default::default()
            },
        );
        let m = load(&s.apply(&e).unwrap());
        let part = m.parts.iter().find(|p| p.texture.is_some()).unwrap();
        assert_eq!(part.uvs.len(), part.triangles.len());
        let uvs = part.uvs.iter().flatten();
        assert!(
            uvs.clone()
                .all(|u| u.x > -0.01 && u.x < 1.01 && u.y > -0.01 && u.y < 1.01)
        );
        assert!(
            uvs.map(|u| u.x).fold(0.0, f32::max) > 0.8,
            "картинка растянута на всё"
        );
    }

    #[test]
    fn skeleton_models_are_not_reshaped() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli/strazh.glb"
        );
        let e = Edits {
            reshape: Reshape {
                remesh: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let glb = std::fs::read(path).unwrap();
        assert!(Source::parse(&glb).unwrap().apply(&e).is_err());
    }

    #[test]
    fn twist_bend_and_taper_move_vertices_only() {
        let glb = two_cubes();
        let before = load(&glb);
        let bent = |d: Deform| {
            let e = Edits {
                deform: d,
                ..Default::default()
            };
            load(&Source::parse(&glb).unwrap().apply(&e).unwrap())
        };
        // Сужение вдвое: низ как был, верх уже.
        let m = bent(Deform {
            taper: 0.5,
            ..Default::default()
        });
        assert_eq!(m.triangle_count(), before.triangle_count());
        let width = |m: &reyvec_sdf::model3d::Model, top: bool| {
            let all = m.parts.iter().flat_map(|p| p.triangles.iter().flatten());
            let row = all.filter(|p| (p.y > 0.5) == top);
            let (lo, hi) = row.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| {
                (a.min(p.x), b.max(p.x))
            });
            hi - lo
        };
        assert!((width(&m, false) - 4.0).abs() < 1e-3);
        assert!((width(&m, true) - 2.0).abs() < 1e-3, "{}", width(&m, true));
        // Изгиб столбика на 90°: верх лёг вбок на высоте дуги.
        let mut t = String::from("usemtl a\n");
        for c in 0..8 {
            let v = [c & 1, (c >> 1) & 1, (c >> 2) & 1].map(|b| b as f32);
            t += &format!("v {} {} {}\n", v[0] * 0.2, v[1] * 2.0, v[2] * 0.2);
        }
        for q in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            t += &format!("f {} {} {} {}\n", q[0] + 1, q[1] + 1, q[2] + 1, q[3] + 1);
        }
        let column = convert_bytes(t.as_bytes(), &Red).unwrap().glb;
        let e = Edits {
            deform: Deform {
                bend: 90.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let m = load(&Source::parse(&column).unwrap().apply(&e).unwrap());
        let (lo, hi) = edge(&m);
        let r = 2.0 / std::f32::consts::FRAC_PI_2;
        assert!(
            (hi.y - (r + 0.1)).abs() < 0.05 && (hi.x - (r + 0.1)).abs() < 0.05,
            "{lo} {hi}"
        );
        // Скрутка: нормали поворачиваются вместе с гранями и смотрят наружу.
        let m = bent(Deform {
            twist: 20.0,
            ..Default::default()
        });
        for (t, n) in m.parts[0].triangles.iter().zip(&m.parts[0].normals) {
            let face = (t[1] - t[0]).cross(t[2] - t[0]).normalize();
            assert!(
                (n[0] + n[1] + n[2]).normalize().dot(face) > 0.8,
                "{n:?} {face}"
            );
        }
    }

    #[test]
    fn paint_moves_touched_triangles_to_the_named_material() {
        let glb = two_cubes();
        let dab = |x: f32, name: &str| Dab {
            at: Vec3::new(x, 0.5, 0.5),
            radius: 1.2,
            name: name.into(),
            color: [0.3, 0.2, 0.1],
        };
        let e = Edits {
            paint: Paint {
                to_space: Mat4::IDENTITY,
                // Второй кубик сначала дубом, потом сверху снова дубом с гарью: имя одно
                // на мазок, материал на имя — один.
                dabs: vec![dab(3.5, "matter:oak"), dab(3.5, "matter:oak,burn=0.50")],
            },
            ..Default::default()
        };
        let m = load(&Source::parse(&glb).unwrap().apply(&e).unwrap());
        assert_eq!(m.triangle_count(), 24);
        let count = |name: &str| -> usize {
            m.parts
                .iter()
                .filter(|p| p.material == name)
                .map(|p| p.triangles.len())
                .sum()
        };
        assert_eq!(count("matter:oak,burn=0.50"), 12);
        assert_eq!(count("matter:oak"), 0);
        assert_eq!(count("a"), 12);
        let burnt = m.parts.iter().find(|p| p.material != "a").unwrap();
        assert!((burnt.color[0] - 0.3).abs() < 1e-3);
        // Первый кубик не задет.
        let a = m.parts.iter().find(|p| p.material == "a").unwrap();
        assert!(a.triangles.iter().flatten().all(|v| v.x < 1.1));
        // Ничего не задето — модель та же.
        let none = Edits {
            paint: Paint {
                dabs: vec![dab(10.0, "matter:oak")],
                ..Default::default()
            },
            ..Default::default()
        };
        let same = load(&Source::parse(&glb).unwrap().apply(&none).unwrap());
        assert!(same.parts.iter().all(|p| p.material == "a"));
    }

    #[test]
    fn pull_moves_only_the_touched_area() {
        let glb = two_cubes();
        let e = Edits {
            deform: Deform {
                pulls: vec![Pull {
                    at: Vec3::new(1.0, 1.0, 1.0),
                    radius: 0.5,
                    by: Vec3::Y * 0.4,
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        let m = load(&Source::parse(&glb).unwrap().apply(&e).unwrap());
        let all: Vec<Vec3> = m
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten().copied())
            .collect();
        // Угол поднялся, соседний угол и второй кубик на месте.
        assert!(
            all.iter()
                .any(|p| p.distance(Vec3::new(1.0, 1.4, 1.0)) < 1e-4)
        );
        assert!(
            all.iter()
                .any(|p| p.distance(Vec3::new(0.0, 1.0, 1.0)) < 1e-4)
        );
        assert!(all.iter().all(|p| p.y <= 1.0 + 1e-4 || p.x < 1.5));
    }

    #[test]
    fn cube_puts_the_picture_on_any_model() {
        // Кубики без точек картинки: после «кубом» картинка ложится, по метру на картинку.
        let glb = two_cubes();
        let s = Source::parse(&glb).unwrap();
        let mut e = Edits::default();
        e.materials.insert(
            s.materials()[0].index,
            MaterialEdit {
                texture: Texture::New(png(8).into()),
                cube: Some(0.5),
                ..Default::default()
            },
        );
        let m = load(&s.apply(&e).unwrap());
        let part = &m.parts[0];
        assert!(part.texture.is_some());
        assert_eq!(part.uvs.len(), part.triangles.len());
        // На каждой грани картинка не растянута: шаг точек картинки — вдвое шире шага места.
        for (t, uv) in part.triangles.iter().zip(&part.uvs) {
            let (dp, du) = ((t[1] - t[0]).length(), (uv[1] - uv[0]).length());
            assert!((du - dp * 2.0).abs() < 1e-3, "{dp} {du}");
        }
    }

    /// Шар радиуса 1: `n` делений по кругу, `n / 2` от полюса до полюса.
    fn ball(n: usize) -> Vec<u8> {
        let mut t = String::from("usemtl a\n");
        let rings = n / 2;
        for r in 0..=rings {
            let phi = std::f32::consts::PI * r as f32 / rings as f32;
            for k in 0..n {
                let a = std::f32::consts::TAU * k as f32 / n as f32;
                let (x, y, z) = (phi.sin() * a.cos(), phi.cos(), phi.sin() * a.sin());
                t += &format!("v {x} {y} {z}\n");
            }
        }
        let at = |r: usize, k: usize| r * n + (k % n) + 1;
        for r in 0..rings {
            for k in 0..n {
                let (a, b, c, d) = (at(r, k), at(r + 1, k), at(r + 1, k + 1), at(r, k + 1));
                if r > 0 {
                    t += &format!("f {a} {d} {c}\n");
                }
                if r + 1 < rings {
                    t += &format!("f {a} {c} {b}\n");
                }
            }
        }
        convert_bytes(t.as_bytes(), &Red).unwrap().glb
    }

    #[test]
    fn unwrap_lays_the_picture_without_stretching() {
        // На шаре «кубом» тянет картинку у рёбер куба; развёртка кладёт её ровно.
        let glb = ball(32);
        let s = Source::parse(&glb).unwrap();
        let tile = 0.5;
        let mut e = Edits::default();
        e.materials.insert(
            s.materials()[0].index,
            MaterialEdit {
                texture: Texture::New(png(8).into()),
                cube: Some(tile),
                unwrap: Some(tile),
                ..Default::default()
            },
        );
        let out = s.apply(&e).unwrap();
        let m = load(&out);
        let part = &m.parts[0];
        assert!(part.texture.is_some());
        assert_eq!(part.uvs.len(), part.triangles.len());
        assert_eq!(m.triangle_count(), load(&glb).triangle_count());
        // Площадь на картинке (в плитках) против площади на модели: около 1:1.
        let mut ratios: Vec<f32> = part
            .triangles
            .iter()
            .zip(&part.uvs)
            .map(|(t, uv)| {
                let a = (t[1] - t[0]).cross(t[2] - t[0]).length();
                let (p, q) = (uv[1] - uv[0], uv[2] - uv[0]);
                let b = (p.x * q.y - p.y * q.x).abs() * tile * tile;
                b / a
            })
            .collect();
        ratios.sort_by(f32::total_cmp);
        let median = ratios[ratios.len() / 2];
        let (low, high) = (ratios[ratios.len() / 20], ratios[ratios.len() * 19 / 20]);
        assert!((0.8..1.25).contains(&median), "{median}");
        assert!(low > 0.5 && high < 2.0, "{low} {high}");
        // Касательных нет: движок строит рамку рельефа по новым точкам картинки.
        let again = Source::parse(&out).unwrap();
        assert!(
            again
                .primitives()
                .all(|p| p["attributes"].get("TANGENT").is_none())
        );
    }

    /// Дальние версии и формы столкновений (С.9п) пишутся узлами с именами, которые
    /// движок узнаёт, и читаются отдельно от модели.
    #[test]
    fn lods_and_collision_are_written_for_the_engine() {
        let glb = hills(24);
        let plain = load(&glb);
        let made = Source::parse(&glb)
            .unwrap()
            .apply(&Edits {
                lods: Lods::Make(2),
                collision: Collision::Box,
                ..Edits::default()
            })
            .unwrap();
        let m = load(&made);
        // Сама модель та же, версии — по порядку проще.
        assert_eq!(m.triangle_count(), plain.triangle_count());
        assert_eq!(m.lods.len(), 2);
        let count = |l: &Vec<reyvec_sdf::model3d::ModelPart>| -> usize {
            l.iter().map(|p| p.triangles.len()).sum()
        };
        let (one, two) = (count(&m.lods[0]), count(&m.lods[1]));
        assert!(one < plain.triangle_count() && two < one, "{one} {two}");
        // Коробка по краям модели.
        assert_eq!(m.hulls.len(), 1);
        let (lo, hi) = edge(&plain);
        let box_lo = m.hulls[0].iter().fold(Vec3::INFINITY, |a, p| a.min(*p));
        let box_hi = m.hulls[0].iter().fold(Vec3::NEG_INFINITY, |a, p| a.max(*p));
        assert!((box_lo - lo).abs().max_element() < 1e-4, "{box_lo} {lo}");
        assert!((box_hi - hi).abs().max_element() < 1e-4, "{box_hi} {hi}");
        // В правке их нет: ни среди материалов, ни среди кусков.
        let again = Source::parse(&made).unwrap();
        assert_eq!(again.materials(), Source::parse(&glb).unwrap().materials());
        assert_eq!(
            again.pieces().len(),
            Source::parse(&glb).unwrap().pieces().len()
        );
    }

    /// Модель с точкой крепления `SOCKET_дверь` под узлом сетки.
    fn with_socket(glb: &[u8], at: Vec3) -> Vec<u8> {
        let mut s = Source::parse(glb).unwrap();
        let node = json!({ "name": "SOCKET_дверь", "translation": at.to_array() });
        let k = push(&mut s.root, "nodes", node);
        let owner = list(&s.root, "nodes")
            .iter()
            .position(|n| n.get("mesh").is_some())
            .unwrap();
        let mut children = list(&s.root["nodes"][owner], "children").to_vec();
        children.push(json!(k));
        s.root["nodes"][owner]["children"] = json!(children);
        pack_glb(s.root, s.data).unwrap()
    }

    /// Где в сцене точка `SOCKET_дверь` (у каждого узла — его матрица над ней).
    fn socket_at(glb: &[u8]) -> Option<Vec3> {
        let s = Source::parse(glb).unwrap();
        let scene = number(&s.root["scene"]).unwrap_or(0);
        let mut stack: Vec<(usize, Mat4)> = list(&s.root["scenes"][scene], "nodes")
            .iter()
            .filter_map(number)
            .map(|n| (n, Mat4::IDENTITY))
            .collect();
        let mut found = Vec::new();
        while let Some((n, parent)) = stack.pop() {
            let node = &s.root["nodes"][n];
            let world = parent * volume::node_matrix(node);
            if node["name"] == "SOCKET_дверь" {
                found.push(world.transform_point3(Vec3::ZERO));
            }
            for c in list(node, "children").iter().filter_map(number) {
                stack.push((c, world));
            }
        }
        assert!(found.len() <= 1, "точка одна: {found:?}");
        found.pop()
    }

    #[test]
    fn sockets_survive_every_edit() {
        let at = Vec3::new(0.5, 0.2, 0.5);
        let glb = with_socket(&hills(12), at);
        assert_eq!(socket_at(&glb), Some(at));
        let source = Source::parse(&glb).unwrap();
        // Точка — не кусок модели и не материал.
        assert_eq!(
            source.pieces().len(),
            Source::parse(&hills(12)).unwrap().pieces().len()
        );
        let ball = Cut {
            figure: Figure::Ball,
            add: false,
            center: Vec3::new(0.5, 0.0, 0.5),
            turn: Quat::IDENTITY,
            half: Vec3::splat(0.2),
        };
        let edits = [
            Edits {
                reshape: Reshape {
                    detail: 32,
                    remesh: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            Edits {
                reshape: Reshape {
                    detail: 32,
                    cuts: vec![ball],
                    ..Default::default()
                },
                ..Default::default()
            },
            Edits {
                keep: 0.5,
                lods: Lods::Make(2),
                collision: Collision::Hull,
                ..Default::default()
            },
            Edits {
                hidden: source.pieces().iter().skip(1).map(|p| p.key).collect(),
                ..Default::default()
            },
        ];
        for e in &edits {
            let out = source.apply(e).unwrap();
            let got = socket_at(&out).unwrap_or_else(|| panic!("точка пропала: {e:?}"));
            assert!(got.distance(at) < 1.0e-5, "{got} {e:?}");
            // И после второй правки поверх первой.
            let again = Source::parse(&out).unwrap().apply(e).unwrap();
            assert!(socket_at(&again).unwrap().distance(at) < 1.0e-5);
        }
        // Изгиб везёт точку вместе с поверхностью: точка на вершине остаётся на ней.
        let top = Vec3::new(0.0, 2.0, 0.0);
        let on_top = Source::parse(&with_socket(&hills(12), top)).unwrap();
        let twisted = on_top
            .apply(&Edits {
                deform: Deform {
                    twist: 90.0,
                    bend: 20.0,
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();
        let got = socket_at(&twisted).unwrap();
        let near = load(&twisted)
            .parts
            .iter()
            .flat_map(|p| p.triangles.iter().flatten())
            .map(|p| p.distance(got))
            .fold(f32::INFINITY, f32::min);
        assert!(got.distance(top) > 0.1, "точка уехала: {got}");
        assert!(near < 1.0e-4, "точка на вершине: {near}");
        // «Размер» везёт точку вместе с моделью.
        let bigger = source
            .apply(&Edits {
                scale: 2.0,
                ..Default::default()
            })
            .unwrap();
        let (lo, _) = edge(&load(&glb));
        let (lo2, _) = edge(&load(&bigger));
        let got = socket_at(&bigger).unwrap();
        // Точка там же относительно модели: от её угла вдвое дальше.
        assert!(
            (got - lo2).distance((at - lo) * 2.0) < 1.0e-4,
            "{got} {lo2}"
        );
    }

    /// Прежние версии остаются при перекраске, уходят, когда меняется форма; формы
    /// столкновений из файла остаются, пока их не попросили построить заново.
    #[test]
    fn kept_lods_follow_the_shape() {
        let glb = hills(24);
        let made = Source::parse(&glb)
            .unwrap()
            .apply(&Edits {
                lods: Lods::Make(1),
                collision: Collision::Hull,
                ..Edits::default()
            })
            .unwrap();
        let source = Source::parse(&made).unwrap();
        let mut paint = Edits {
            scale: 2.0,
            ..Edits::default()
        };
        paint.materials.insert(
            source.materials()[0].index,
            MaterialEdit {
                color: Some([0.0, 0.0, 1.0]),
                ..MaterialEdit::default()
            },
        );
        let m = load(&source.apply(&paint).unwrap());
        assert_eq!(m.lods.len(), 1);
        assert_eq!(m.hulls.len(), 1);
        // Узел места увеличивает и их: оболочка выросла вместе с моделью.
        let (_, hi) = edge(&m);
        let top = m.hulls[0].iter().fold(f32::MIN, |a, p| a.max(p.y));
        assert!((top - hi.y).abs() < 1e-3, "{top} {}", hi.y);
        let fewer = Edits {
            keep: 0.5,
            ..Edits::default()
        };
        let m = load(&source.apply(&fewer).unwrap());
        assert!(m.lods.is_empty());
        assert_eq!(m.hulls.len(), 1);
        let none = Edits {
            collision: Collision::None,
            ..Edits::default()
        };
        assert!(load(&source.apply(&none).unwrap()).hulls.is_empty());
    }

    /// Разбиение на выпуклые части: два куба — две части, каждая вокруг своего.
    #[test]
    fn parts_split_two_cubes() {
        let glb = two_cubes();
        let made = Source::parse(&glb)
            .unwrap()
            .apply(&Edits {
                collision: Collision::Parts(8),
                ..Edits::default()
            })
            .unwrap();
        let m = load(&made);
        assert!(m.hulls.len() >= 2, "{}", m.hulls.len());
        for h in &m.hulls {
            let lo = h.iter().fold(Vec3::INFINITY, |a, p| a.min(*p));
            let hi = h.iter().fold(Vec3::NEG_INFINITY, |a, p| a.max(*p));
            // Ни одна часть не тянется через пустоту между кубами (x от 1 до 3).
            assert!(hi.x <= 1.2 || lo.x >= 2.8, "{lo} {hi}");
        }
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(Source::parse(b"oops").is_err());
        let glb = hills(4);
        assert!(Source::parse(&glb[..glb.len() / 2]).is_err());
    }
}
