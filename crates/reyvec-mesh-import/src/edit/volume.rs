//! Правки формы через объём: модель превращается в поле расстояний (сетку вокселей),
//! с ним делается работа (ровная сетка заново, толще или тоньше, вырезать и прибавить
//! фигуру), а из поля строится новая сетка. Цвет и точки картинки новые вершины берут у
//! ближайшего треугольника прежней модели.

use std::collections::HashMap;

use baby_shark::exports::nalgebra::Vector3;
use baby_shark::mesh::polygon_soup::data_structure::PolygonSoup;
use baby_shark::voxel::prelude::{MarchingCubesMesher, MeshToVolume, Volume};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde_json::{Value, json};

use super::{PLACE_NODE, Source, items, list, number, push};

/// Фигура, которую вырезают из модели или прибавляют к ней.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Box,
    Ball,
    /// Стоит вдоль высоты (Y).
    Cylinder,
}

/// Вырезать или прибавить фигуру. Оси и размер — те, в которых лежит сетка (под узлом
/// `IsoClay`, если он есть); фигура повёрнута `turn`, её половины сторон — `half`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub figure: Figure,
    pub add: bool,
    pub center: Vec3,
    pub turn: Quat,
    pub half: Vec3,
}

/// Правки через объём.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reshape {
    /// Вокселей вдоль самой длинной стороны модели; 0 — подробность по умолчанию.
    pub detail: u32,
    /// На сколько сделать модель толще (меньше нуля — тоньше), в единицах файла.
    pub grow: f32,
    pub cuts: Vec<Cut>,
    /// Пересобрать сетку, даже если других правок нет («выровнять сетку»).
    pub remesh: bool,
}

impl Reshape {
    pub fn is_empty(&self) -> bool {
        !self.remesh && self.grow == 0.0 && self.cuts.is_empty()
    }
}

/// Подробность, если её не задали.
pub const DETAIL: u32 = 128;
/// Больше вокселей вдоль стороны не берём: память и минуты.
pub const MAX_DETAIL: u32 = 512;

pub(super) fn node_matrix(n: &Value) -> Mat4 {
    let floats = |name: &str| -> Vec<f32> {
        list(n, name)
            .iter()
            .filter_map(|v| v.as_f64().map(|v| v as f32))
            .collect()
    };
    let m = floats("matrix");
    if m.len() == 16 {
        return Mat4::from_cols_slice(&m);
    }
    let (t, r, s) = (floats("translation"), floats("rotation"), floats("scale"));
    let vec = |v: &[f32], or: Vec3| match v {
        [x, y, z] => Vec3::new(*x, *y, *z),
        _ => or,
    };
    let turn = match r[..] {
        [x, y, z, w] => Quat::from_xyzw(x, y, z, w).normalize(),
        _ => Quat::IDENTITY,
    };
    Mat4::from_scale_rotation_translation(vec(&s, Vec3::ONE), turn, vec(&t, Vec3::ZERO))
}

/// Треугольники модели в осях сцены: где они, точки картинки, материал.
pub(super) struct Soup {
    pub(super) corners: Vec<[Vec3; 3]>,
    uvs: Vec<Option<[Vec2; 3]>>,
    materials: Vec<Option<usize>>,
}

/// Быстрый поиск ближайшего треугольника: корзины-кубики.
struct Grid {
    cell: f32,
    cells: HashMap<[i32; 3], Vec<usize>>,
}

fn closest_on_triangle(p: Vec3, t: &[Vec3; 3]) -> (Vec3, Vec3) {
    // Ericson, «Real-Time Collision Detection», 5.1.5: ответ — точка и её веса по вершинам.
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Vec3::X);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Vec3::Y);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, Vec3::new(1.0 - v, v, 0.0));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Vec3::Z);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, Vec3::new(1.0 - w, 0.0, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, Vec3::new(0.0, 1.0 - w, w));
    }
    let sum = va + vb + vc;
    if sum.abs() < f32::MIN_POSITIVE {
        return (a, Vec3::X);
    }
    let (v, w) = (vb / sum, vc / sum);
    (a + ab * v + ac * w, Vec3::new(1.0 - v - w, v, w))
}

impl Grid {
    fn new(corners: &[[Vec3; 3]], keep: impl Fn(usize) -> bool, cell: f32) -> Self {
        let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
        let key = |p: Vec3| (p / cell).floor().as_ivec3();
        for (i, t) in corners.iter().enumerate() {
            if !keep(i) {
                continue;
            }
            let lo = key(t[0].min(t[1]).min(t[2]));
            let hi = key(t[0].max(t[1]).max(t[2]));
            // Огромный треугольник в каждую корзину не кладём: хватит углов и середины.
            if (hi - lo).max_element() > 64 {
                for p in [t[0], t[1], t[2], (t[0] + t[1] + t[2]) / 3.0] {
                    cells.entry(key(p).to_array()).or_default().push(i);
                }
                continue;
            }
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        cells.entry([x, y, z]).or_default().push(i);
                    }
                }
            }
        }
        Self { cell, cells }
    }

    /// Ближайший треугольник и веса точки по его вершинам.
    fn closest(&self, corners: &[[Vec3; 3]], p: Vec3) -> Option<(usize, Vec3)> {
        if self.cells.is_empty() {
            return None;
        }
        let at = (p / self.cell).floor().as_ivec3();
        let mut best: Option<(f32, usize, Vec3)> = None;
        for ring in 0i32..64 {
            // Всё, что дальше этого кольца, ближе найденного уже не будет.
            if let Some((d, ..)) = best
                && d.sqrt() < (ring as f32 - 1.0) * self.cell
            {
                break;
            }
            for x in -ring..=ring {
                for y in -ring..=ring {
                    for z in -ring..=ring {
                        if x.abs().max(y.abs()).max(z.abs()) != ring {
                            continue;
                        }
                        let k = [at.x + x, at.y + y, at.z + z];
                        for i in self.cells.get(&k).into_iter().flatten() {
                            let (q, w) = closest_on_triangle(p, &corners[*i]);
                            let d = q.distance_squared(p);
                            if best.is_none_or(|b| d < b.0) {
                                best = Some((d, *i, w));
                            }
                        }
                    }
                }
            }
        }
        best.map(|(_, i, w)| (i, w))
    }
}

/// Расстояние до фигуры с половинами сторон `h` в её осях (внутри меньше нуля).
pub fn figure_distance(figure: Figure, h: Vec3, p: Vec3) -> f32 {
    match figure {
        Figure::Box => {
            let q = p.abs() - h;
            q.max(Vec3::ZERO).length() + q.max_element().min(0.0)
        }
        Figure::Ball => {
            // Вытянутый шар: точно на осях, около них — почти.
            let k = (p / h).length();
            (k - 1.0) * h.min_element()
        }
        Figure::Cylinder => {
            let r = h.x.min(h.z);
            let side = Vec2::new(p.x, p.z).length() - r;
            let cap = p.y.abs() - h.y;
            Vec2::new(side.max(0.0), cap.max(0.0)).length() + side.max(cap).min(0.0)
        }
    }
}

/// Поле расстояний фигуры `cut`.
fn figure(cut: &Cut, voxel: f32) -> Volume {
    let back = cut.turn.inverse();
    // Границы повёрнутой коробки и запас на полосу поля.
    let reach = (0..8).fold(Vec3::ZERO, |m, k| {
        let c = Vec3::new(
            if k & 1 == 0 { -1.0 } else { 1.0 },
            if k & 2 == 0 { -1.0 } else { 1.0 },
            if k & 4 == 0 { -1.0 } else { 1.0 },
        );
        m.max((cut.turn * (c * cut.half)).abs())
    }) + Vec3::splat(voxel * 4.0);
    let v = |p: Vec3| Vector3::new(p.x, p.y, p.z);
    let (figure, half, center) = (cut.figure, cut.half, cut.center);
    Volume::from_fn(voxel, v(center - reach), v(center + reach), 3, |p| {
        figure_distance(figure, half, back * (Vec3::new(p.x, p.y, p.z) - center))
    })
}

/// Сетка из кубиков частая и на ровных местах: склеить вершины и убрать лишние
/// треугольники, пока форма отходит меньше чем на `error` от размера модели (0 — не
/// упрощать).
fn tidy(raw: &[Vec3], error: f32) -> Result<Vec<[Vec3; 3]>, String> {
    let mut index: HashMap<[u32; 3], u32> = HashMap::new();
    let mut points: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(raw.len());
    for p in raw {
        let at = *index
            .entry(p.to_array().map(|v| (v + 0.0).to_bits()))
            .or_insert_with(|| {
                points.extend_from_slice(&p.to_array());
                (points.len() / 3 - 1) as u32
            });
        indices.push(at);
    }
    let indices: Vec<u32> = indices
        .chunks_exact(3)
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .flatten()
        .copied()
        .collect();
    if indices.is_empty() {
        return Err("от модели ничего не осталось".into());
    }
    let bytes: Vec<u8> = points.iter().flat_map(|v| v.to_ne_bytes()).collect();
    let vertices = meshopt::VertexDataAdapter::new(&bytes, 12, 0).map_err(|e| e.to_string())?;
    let small = if error <= 0.0 {
        Vec::new()
    } else {
        meshopt::simplify(
            &indices,
            &vertices,
            0,
            error,
            meshopt::SimplifyOptions::None,
            None,
        )
    };
    let small = if small.is_empty() { indices } else { small };
    let at = |i: u32| {
        let i = i as usize * 3;
        Vec3::new(points[i], points[i + 1], points[i + 2])
    };
    Ok(small
        .chunks_exact(3)
        .map(|t| [at(t[0]), at(t[1]), at(t[2])])
        .filter(|t| (t[1] - t[0]).cross(t[2] - t[0]).length_squared() > 0.0)
        .collect())
}

impl Source {
    /// Все треугольники сцены в её осях. Модель со скелетом так не правится.
    pub(super) fn soup(&self) -> Result<Soup, String> {
        let mut stack: Vec<(usize, Mat4)> = self
            .shape_roots()
            .into_iter()
            .map(|n| (n, Mat4::IDENTITY))
            .collect();
        let mut soup = Soup {
            corners: Vec::new(),
            uvs: Vec::new(),
            materials: Vec::new(),
        };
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
                return Err("у модели скелет: новая сетка оторвалась бы от костей".into());
            }
            for p in list(&self.root["meshes"][mesh], "primitives") {
                let Some((indices, points)) = self.shape_of(p) else {
                    continue;
                };
                let uvs = number(&p["attributes"]["TEXCOORD_0"])
                    .and_then(|a| self.floats(a, 2))
                    .filter(|u| u.len() / 2 == points.len() / 3);
                let at = |i: u32| {
                    let i = i as usize * 3;
                    world.transform_point3(Vec3::new(points[i], points[i + 1], points[i + 2]))
                };
                let uv = |i: u32| {
                    let u = uvs.as_ref()?;
                    Some(Vec2::new(u[i as usize * 2], u[i as usize * 2 + 1]))
                };
                for t in indices.chunks_exact(3) {
                    soup.corners.push([at(t[0]), at(t[1]), at(t[2])]);
                    soup.uvs.push(match (uv(t[0]), uv(t[1]), uv(t[2])) {
                        (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                        _ => None,
                    });
                    soup.materials.push(number(&p["material"]));
                }
            }
        }
        if soup.corners.is_empty() {
            return Err("в модели нет треугольников".into());
        }
        Ok(soup)
    }

    /// Узел `IsoClay` прежней правки, если он один над всей моделью: новая сетка ляжет
    /// под него, а не рядом (иначе узлы правок вкладывались бы друг в друга).
    fn place_node(&self) -> Option<usize> {
        let scene = number(&self.root["scene"]).unwrap_or(0);
        match list(&self.root["scenes"][scene], "nodes") {
            [one] => number(one).filter(|i| self.root["nodes"][*i]["name"] == PLACE_NODE),
            _ => None,
        }
    }

    /// Где узел `IsoClay` прежней правки ставит сетку; нет его — на месте.
    pub fn place_matrix(&self) -> Mat4 {
        self.place_node()
            .map_or(Mat4::IDENTITY, |n| node_matrix(&self.root["nodes"][n]))
    }

    /// С каких узлов собирать треугольники: под узлом `IsoClay` или корни сцены.
    pub(super) fn shape_roots(&self) -> Vec<usize> {
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let roots = match self.place_node() {
            Some(p) => &self.root["nodes"][p]["children"],
            None => &self.root["scenes"][scene]["nodes"],
        };
        roots
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(number)
            .collect()
    }

    /// Новая сетка из поля расстояний; прежние сетки уходят, узлы остаются.
    pub(super) fn reshape(&mut self, r: &Reshape) -> Result<(), String> {
        if r.is_empty() {
            return Ok(());
        }
        let soup = self.soup()?;
        let (lo, hi) = soup
            .corners
            .iter()
            .flatten()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
                (a.min(*p), b.max(*p))
            });
        let side = (hi - lo).max_element();
        if !(side.is_finite() && side > 0.0) {
            return Err("у модели нет размера".into());
        }
        let detail = match r.detail {
            0 => DETAIL,
            d => d.clamp(8, MAX_DETAIL),
        };
        let voxel = side / detail as f32;
        // Только вырезы и сложения: сперва точно по треугольникам. Не вышло (модель не
        // замкнута, библиотека отказала) — прежним путём через объём.
        if r.grow == 0.0
            && !r.remesh
            && let Some((triangles, from)) = super::exact::exact_cuts(&soup.corners, &r.cuts)
        {
            return self.replace_meshes(&soup, &triangles, Some(&from), voxel);
        }
        // Сдвиг на долю клетки: у плоских граней точно на плоскостях сетки объёма (ящик
        // ровно на 24 или 48 клеток) объём выходит дырявым — грани пропадают целиком.
        let nudge = Vec3::new(0.31, 0.27, 0.23) * voxel;
        let corners: Vec<[Vec3; 3]> = soup.corners.iter().map(|t| t.map(|p| p + nudge)).collect();
        let grow = r.grow;
        let cuts: Vec<Cut> = r
            .cuts
            .iter()
            .map(|c| Cut {
                center: c.center + nudge,
                ..*c
            })
            .collect();
        // Сторонняя библиотека в редких случаях падает: тогда это ошибка правки, а не окна.
        let out = std::panic::catch_unwind(move || {
            let v = |p: &Vec3| Vector3::new(p.x, p.y, p.z);
            let mesh = PolygonSoup::from_vertices(corners.iter().flatten().map(v).collect());
            let mut volume = MeshToVolume::default()
                .with_voxel_size(voxel)
                .convert(&mesh)?;
            if grow != 0.0 {
                volume = volume.offset(grow);
            }
            for cut in &cuts {
                let f = figure(cut, voxel);
                volume = if cut.add {
                    volume.union(f)
                } else {
                    volume.subtract(f)
                };
            }
            Some(
                MarchingCubesMesher::default()
                    .with_voxel_size(voxel)
                    .mesh(&volume),
            )
        })
        .map_err(|_| "объём модели не построился".to_string())?
        .ok_or("модель не превращается в объём")?;
        let raw: Vec<Vec3> = out
            .iter()
            .map(|p| Vec3::new(p.x, p.y, p.z) - nudge)
            .collect();
        // «Выровнять сетку» просили ради частых ровных треугольников (их потом гнут и
        // тянут): тогда ровные места не упрощаются.
        let error = if r.remesh { 0.0 } else { 0.1 / detail as f32 };
        let triangles = tidy(&raw, error)?;
        // Замкнутая модель должна остаться замкнутой: дырявая сетка теряет тень и «внутри».
        // Лучше честно отказать, чем записать такую.
        if open_edges(&triangles) > 0 && open_edges(&soup.corners) == 0 {
            return Err(format!(
                "новая сетка вышла с дырами при подробности {detail}: модель не тронута, \
                 попробуйте другую подробность"
            ));
        }
        self.replace_meshes(&soup, &triangles, None, voxel)
    }

    /// `from` — точный путь: у треугольника номер исходного, из которого он вырезан
    /// (материал и точки картинки берутся прямо у него); нет номера — ближайший.
    fn replace_meshes(
        &mut self,
        soup: &Soup,
        triangles: &[[Vec3; 3]],
        from: Option<&[Option<usize>]>,
        voxel: f32,
    ) -> Result<(), String> {
        let cell = voxel * 2.0;
        let source = |i: usize| from.and_then(|f| f.get(i).copied().flatten());
        // Материал треугольника — у прежнего треугольника, ближайшего к его середине.
        let all = Grid::new(&soup.corners, |_| true, cell);
        let mut groups: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
        for (i, t) in triangles.iter().enumerate() {
            let mid = (t[0] + t[1] + t[2]) / 3.0;
            let m = match source(i) {
                Some(k) => soup.materials[k],
                None => all
                    .closest(&soup.corners, mid)
                    .and_then(|(k, _)| soup.materials[k]),
            };
            match groups.iter_mut().find(|g| g.0 == m) {
                Some(g) => g.1.push(i),
                None => groups.push((m, vec![i])),
            }
        }
        let mut primitives = Vec::new();
        for (material, list) in groups {
            // Точки картинки — у ближайшего треугольника того же материала.
            let own = Grid::new(&soup.corners, |k| soup.materials[k] == material, cell);
            let textured = soup
                .materials
                .iter()
                .zip(&soup.uvs)
                .any(|(m, u)| *m == material && u.is_some());
            // Вершина одна на место и точку картинки: швы картинки остаются швами.
            let mut index: HashMap<[u32; 5], u32> = HashMap::new();
            let mut near_cache: HashMap<[u32; 3], Option<Vec2>> = HashMap::new();
            let (mut points, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
            for t in &list {
                let own_source = source(*t);
                for p in triangles[*t] {
                    let uv = if textured {
                        let near = match own_source {
                            Some(k) => {
                                let w = closest_on_triangle(p, &soup.corners[k]).1;
                                soup.uvs[k].map(|u| u[0] * w.x + u[1] * w.y + u[2] * w.z)
                            }
                            // Ближайший ищем раз на место: в сетке из объёма вершина
                            // общая у шести треугольников.
                            None => *near_cache
                                .entry(p.to_array().map(f32::to_bits))
                                .or_insert_with(|| {
                                    own.closest(&soup.corners, p).and_then(|(k, w)| {
                                        let u = soup.uvs[k]?;
                                        Some(u[0] * w.x + u[1] * w.y + u[2] * w.z)
                                    })
                                }),
                        };
                        near.unwrap_or_default()
                    } else {
                        Vec2::ZERO
                    };
                    let [x, y, z] = p.to_array().map(f32::to_bits);
                    let [u, v] = uv.to_array().map(f32::to_bits);
                    let at = *index.entry([x, y, z, u, v]).or_insert_with(|| {
                        points.extend_from_slice(&p.to_array());
                        if textured {
                            uvs.extend_from_slice(&uv.to_array());
                        }
                        (points.len() / 3 - 1) as u32
                    });
                    indices.push(at);
                }
            }
            let mut attributes = json!({ "POSITION": self.float_accessor(&points, 3) });
            if textured {
                attributes["TEXCOORD_0"] = json!(self.float_accessor(&uvs, 2));
            }
            let bytes: Vec<u8> = indices.iter().flat_map(|v| v.to_le_bytes()).collect();
            let view = self.append(&bytes);
            let accessor = json!({
                "bufferView": view, "componentType": 5125, "count": indices.len(), "type": "SCALAR",
            });
            let mut p = json!({
                "attributes": attributes,
                "indices": push(&mut self.root, "accessors", accessor),
            });
            if let Some(m) = material {
                p["material"] = json!(m);
            }
            // Сразу с нормалями: гладко, а рёбра — где грани сходятся круче 40°.
            if let Some(n) = self.renormaled(&p, 40f32.to_radians().cos())? {
                p = n;
            }
            primitives.push(p);
        }
        self.install(primitives);
        Ok(())
    }

    /// Новая единственная сетка модели: прежние уходят, узлы остаются (на них могут
    /// держаться анимации). Сетка ложится под узел `IsoClay` или в корень сцены.
    pub(super) fn install(&mut self, primitives: Vec<Value>) {
        for n in items(&mut self.root, "nodes") {
            if let Some(n) = n.as_object_mut() {
                n.remove("mesh");
                n.remove("weights");
            }
        }
        self.root["meshes"] = json!([{ "name": "IsoClay форма", "primitives": primitives }]);
        let node = push(
            &mut self.root,
            "nodes",
            json!({ "name": "IsoClay форма", "mesh": 0 }),
        );
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let parent = match self.place_node() {
            Some(p) => &mut self.root["nodes"][p]["children"],
            None => &mut self.root["scenes"][scene]["nodes"],
        };
        if !parent.is_array() {
            *parent = json!([]);
        }
        if let Some(list) = parent.as_array_mut() {
            list.push(json!(node));
        }
    }

    pub(super) fn float_accessor(&mut self, values: &[f32], parts: usize) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.append(&bytes);
        let kind = ["", "SCALAR", "VEC2", "VEC3", "VEC4"][parts];
        let mut accessor = json!({
            "bufferView": view, "componentType": 5126, "count": values.len() / parts, "type": kind,
        });
        if parts == 3 {
            let edge = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..3)
                    .map(|k| {
                        values
                            .iter()
                            .skip(k)
                            .step_by(3)
                            .fold(start, |m, x| pick(m, *x))
                    })
                    .collect()
            };
            accessor["min"] = json!(edge(f32::INFINITY, f32::min));
            accessor["max"] = json!(edge(f32::NEG_INFINITY, f32::max));
        }
        push(&mut self.root, "accessors", accessor)
    }
}

/// Сколько рёбер (по местам вершин) не закрыто парой треугольников.
pub(super) fn open_edges(tris: &[[Vec3; 3]]) -> usize {
    let mut edges: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::new();
    let key = |v: Vec3| v.to_array().map(|x| (x + 0.0).to_bits());
    for t in tris {
        for e in 0..3 {
            let (a, b) = (key(t[e]), key(t[(e + 1) % 3]));
            if a == b {
                continue;
            }
            *edges
                .entry(if a < b { (a, b) } else { (b, a) })
                .or_default() += 1;
        }
    }
    edges.values().filter(|n| **n % 2 != 0).count()
}
