//! Дальние версии и формы столкновений (С.9п). Движок узнаёт их по именам узлов, как
//! Unreal и Unity: `…_LOD1`…`…_LOD3` — упрощённая модель для дали, `UCX_…` — выпуклая
//! оболочка для физики. Правки модели их не трогают: на время правок они снимаются со
//! сцены, а потом либо возвращаются как были, либо строятся заново из готовой модели.
//! Так же снимаются и всегда возвращаются точки крепления `SOCKET_…` (Фб.4).

use std::collections::{HashMap, HashSet};

use glam::{Mat4, Vec3};
use serde_json::{Value, json};

use super::volume::node_matrix;
use super::{Source, list, number, push};

/// Сколько упрощённых версий бывает (как читает движок).
pub const MAX_LODS: u32 = 3;

/// Упрощённые версии для дали.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lods {
    /// Как в файле. Если форма модели поменялась, прежние уходят: они бы ей не подошли.
    #[default]
    Keep,
    /// Построить заново столько версий (0 — без них): каждая вдвое проще прошлой.
    Make(u32),
}

/// Формы столкновений.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Collision {
    /// Как в файле.
    #[default]
    Keep,
    /// Без них.
    None,
    /// Одна коробка по краям модели.
    Box,
    /// Одна выпуклая оболочка всей модели.
    Hull,
    /// Модель, разбитая на выпуклые части, не больше стольких.
    Parts(u32),
}

/// Что делает узел.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Lod,
    Hull,
    /// Точка крепления `SOCKET_…` (Фб.4): узел без сетки, на него встаёт деталь.
    /// Правки её не двигают и не убирают, а «Где» и «Размер» везут вместе с моделью.
    Socket,
}

/// Роль узла по имени; `None` — обычный узел модели.
pub(super) fn role(node: &Value) -> Option<Role> {
    let upper = node["name"].as_str()?.to_uppercase();
    if upper.starts_with("UCX_") {
        return Some(Role::Hull);
    }
    if upper.starts_with("SOCKET_") {
        return Some(Role::Socket);
    }
    let (_, tail) = upper.rsplit_once("_LOD")?;
    match tail.parse::<u32>().ok()? {
        k if (1..=MAX_LODS).contains(&k) => Some(Role::Lod),
        _ => None,
    }
}

fn lod_number(node: &Value) -> u32 {
    let name = node["name"].as_str().unwrap_or_default().to_uppercase();
    name.rsplit_once("_LOD")
        .and_then(|(_, t)| t.parse().ok())
        .unwrap_or(0)
}

/// Рёбра выпуклой оболочки точек (для рисования линиями), без диагоналей плоских
/// граней; пусто — оболочки нет.
pub fn hull_edges(points: &[Vec3]) -> Vec<[Vec3; 2]> {
    let Ok((v, t)) = hull_of(points) else {
        return Vec::new();
    };
    let mut faces: HashMap<(u32, u32), Vec<Vec3>> = HashMap::new();
    for tri in &t {
        let [a, b, c] = tri.map(|i| v[i as usize]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        for k in 0..3 {
            let (p, q) = (tri[k], tri[(k + 1) % 3]);
            faces.entry((p.min(q), p.max(q))).or_default().push(n);
        }
    }
    let mut out: Vec<[Vec3; 2]> = faces
        .into_iter()
        .filter(|(_, n)| n.len() != 2 || n[0].dot(n[1]) < 0.999)
        .map(|((p, q), _)| [v[p as usize], v[q as usize]])
        .collect();
    out.sort_by(|a, b| {
        a[0].to_array()
            .partial_cmp(&b[0].to_array())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// Снятый со сцены узел: где он стоял (матрица над ним в осях модели) и сетки его
/// поддерева, как были.
pub(super) struct Detached {
    node: usize,
    matrix: Mat4,
    role: Role,
    meshes: Vec<(usize, Value)>,
}

impl Source {
    /// Узлы, с которых собирается модель, и куда кладутся новые.
    fn root_list(&mut self) -> &mut Value {
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let list = match self.place_node_index() {
            Some(p) => &mut self.root["nodes"][p]["children"],
            None => &mut self.root["scenes"][scene]["nodes"],
        };
        if !list.is_array() {
            *list = json!([]);
        }
        list
    }

    fn place_node_index(&self) -> Option<usize> {
        let scene = number(&self.root["scene"]).unwrap_or(0);
        match list(&self.root["scenes"][scene], "nodes") {
            [one] => number(one).filter(|i| self.root["nodes"][*i]["name"] == super::PLACE_NODE),
            _ => None,
        }
    }

    fn push_root(&mut self, node: usize) {
        if let Some(l) = self.root_list().as_array_mut() {
            l.push(json!(node));
        }
    }

    /// Сетки, на которые ссылаются только узлы дальних версий и столкновений: среди
    /// кусков и материалов модели их не показывать.
    pub(super) fn special_meshes(&self) -> HashSet<usize> {
        let mut special = HashSet::new();
        let mut plain = HashSet::new();
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let mut stack: Vec<(usize, bool)> = list(&self.root["scenes"][scene], "nodes")
            .iter()
            .filter_map(number)
            .map(|n| (n, false))
            .collect();
        let mut seen = 0;
        while let Some((n, inside)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                break;
            }
            let node = &self.root["nodes"][n];
            let inside = inside || role(node).is_some();
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (c, inside)),
            );
            if let Some(m) = number(&node["mesh"]) {
                if inside {
                    special.insert(m);
                } else {
                    plain.insert(m);
                }
            }
        }
        special.retain(|m| !plain.contains(m));
        special
    }

    /// Сколько в файле дальних версий (разных `_LODk`) и форм столкновений (сеток в
    /// узлах `UCX_`).
    pub fn far_counts(&self) -> (usize, usize) {
        let mut levels = HashSet::new();
        let mut hulls = 0;
        let scene = number(&self.root["scene"]).unwrap_or(0);
        let mut stack: Vec<(usize, Option<(Role, u32)>)> =
            list(&self.root["scenes"][scene], "nodes")
                .iter()
                .filter_map(number)
                .map(|n| (n, None))
                .collect();
        let mut seen = 0;
        while let Some((n, inside)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                break;
            }
            let node = &self.root["nodes"][n];
            let here = role(node).map(|r| (r, lod_number(node)));
            let inside = here.or(inside);
            match inside {
                Some((Role::Lod, k)) => {
                    levels.insert(k);
                }
                Some((Role::Hull, _)) if node.get("mesh").is_some() => hulls += 1,
                _ => {}
            }
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (c, inside)),
            );
        }
        (levels.len(), hulls)
    }

    /// Снять со сцены все узлы дальних версий и столкновений (с поддеревьями).
    pub(super) fn detach_special(&mut self) -> Vec<Detached> {
        // Кто стоит где: (у какого узла в детях — None у корней, номер узла, матрица над ним).
        let mut found: Vec<(Option<usize>, usize, Mat4, Role)> = Vec::new();
        let roots: Vec<usize> = self.shape_roots();
        let mut stack: Vec<(Option<usize>, usize, Mat4)> = roots
            .into_iter()
            .map(|n| (None, n, Mat4::IDENTITY))
            .collect();
        let mut seen = 0;
        while let Some((owner, n, parent)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                break;
            }
            let node = &self.root["nodes"][n];
            if let Some(r) = role(node) {
                found.push((owner, n, parent, r));
                continue;
            }
            let world = parent * node_matrix(node);
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (Some(n), c, world)),
            );
        }
        let mut out = Vec::new();
        for (owner, n, matrix, role) in found {
            let holder = match owner {
                Some(o) => &mut self.root["nodes"][o]["children"],
                None => self.root_list(),
            };
            if let Some(l) = holder.as_array_mut() {
                l.retain(|c| number(c) != Some(n));
            }
            if let Some(o) = owner
                && list(&self.root["nodes"][o], "children").is_empty()
                && let Some(obj) = self.root["nodes"][o].as_object_mut()
            {
                obj.remove("children");
            }
            let mut meshes = Vec::new();
            let mut sub = vec![n];
            let mut seen = 0;
            while let Some(k) = sub.pop() {
                seen += 1;
                if seen > 100_000 {
                    break;
                }
                let node = &self.root["nodes"][k];
                sub.extend(list(node, "children").iter().filter_map(number));
                if let Some(m) = number(&node["mesh"]) {
                    meshes.push((k, self.root["meshes"][m].clone()));
                }
            }
            out.push(Detached {
                node: n,
                matrix,
                role,
                meshes,
            });
        }
        out
    }

    /// Где стоят снятые точки крепления в осях модели (по порядку в `detached`).
    pub(super) fn socket_frames(&self, detached: &[Detached]) -> Vec<Mat4> {
        detached
            .iter()
            .filter(|d| d.role == Role::Socket)
            .map(|d| d.matrix * node_matrix(&self.root["nodes"][d.node]))
            .collect()
    }

    /// Поставить точки крепления на новые места (после изгиба) в осях модели.
    pub(super) fn set_socket_frames(&mut self, detached: &[Detached], frames: &[Mat4]) {
        let sockets = detached.iter().filter(|d| d.role == Role::Socket);
        for (d, frame) in sockets.zip(frames) {
            let local = d.matrix.inverse() * *frame;
            if let Some(node) = self.root["nodes"][d.node].as_object_mut() {
                for k in ["translation", "rotation", "scale"] {
                    node.remove(k);
                }
                node.insert("matrix".into(), json!(local.to_cols_array()));
            }
        }
    }

    /// Вернуть снятые узлы, которые `keep` оставляет: их сетки — как были.
    pub(super) fn attach_special(&mut self, detached: Vec<Detached>, keep: impl Fn(Role) -> bool) {
        for d in detached.into_iter().filter(|d| keep(d.role)) {
            for (node, mesh) in d.meshes {
                let m = push(&mut self.root, "meshes", mesh);
                self.root["nodes"][node]["mesh"] = json!(m);
            }
            let top = if d.matrix == Mat4::IDENTITY {
                d.node
            } else {
                push(
                    &mut self.root,
                    "nodes",
                    json!({ "children": [d.node], "matrix": d.matrix.to_cols_array() }),
                )
            };
            self.push_root(top);
        }
    }

    /// Сетки модели (без дальних версий и столкновений) и где они стоят в её осях.
    fn plain_meshes(&self) -> Vec<(usize, Mat4)> {
        let mut out = Vec::new();
        let mut stack: Vec<(usize, Mat4)> = self
            .shape_roots()
            .into_iter()
            .map(|n| (n, Mat4::IDENTITY))
            .collect();
        let mut seen = 0;
        while let Some((n, parent)) = stack.pop() {
            seen += 1;
            if seen > 100_000 {
                break;
            }
            let node = &self.root["nodes"][n];
            if role(node).is_some() {
                continue;
            }
            let world = parent * node_matrix(node);
            stack.extend(
                list(node, "children")
                    .iter()
                    .filter_map(number)
                    .map(|c| (c, world)),
            );
            // Сетку на скелете упрощённой копией не заменить: кости держат исходную.
            if let (Some(m), None) = (number(&node["mesh"]), node.get("skin")) {
                out.push((m, world));
            }
        }
        out
    }

    /// Построить `count` упрощённых версий: версия `k` оставляет `1/2^k` треугольников.
    pub(super) fn make_lods(&mut self, count: u32) -> Result<(), String> {
        let meshes = self.plain_meshes();
        for k in 1..=count.min(MAX_LODS) {
            let keep = 0.5f32.powi(k as i32);
            let mut made: HashMap<usize, usize> = HashMap::new();
            let mut children = Vec::new();
            for (m, world) in &meshes {
                let copy = match made.get(m) {
                    Some(c) => *c,
                    None => {
                        let mut primitives = Vec::new();
                        for p in list(&self.root["meshes"][*m], "primitives").to_vec() {
                            let mut small = self.reduced(&p, keep)?.unwrap_or(p);
                            // Морфы в дали не нужны, а с упрощённой сеткой не сходятся.
                            if let Some(obj) = small.as_object_mut() {
                                obj.remove("targets");
                            }
                            primitives.push(small);
                        }
                        let name = self.root["meshes"][*m]["name"]
                            .as_str()
                            .unwrap_or("сетка")
                            .to_string();
                        let c = push(
                            &mut self.root,
                            "meshes",
                            json!({ "name": format!("{name}_LOD{k}"), "primitives": primitives }),
                        );
                        made.insert(*m, c);
                        c
                    }
                };
                let mut node = json!({ "mesh": copy });
                if *world != Mat4::IDENTITY {
                    node["matrix"] = json!(world.to_cols_array());
                }
                children.push(push(&mut self.root, "nodes", node));
            }
            if children.is_empty() {
                continue;
            }
            let group = push(
                &mut self.root,
                "nodes",
                json!({ "name": format!("IsoClay_LOD{k}"), "children": children }),
            );
            self.push_root(group);
        }
        Ok(())
    }

    /// Построить формы столкновений из готовой модели.
    pub(super) fn make_collision(&mut self, c: Collision) -> Result<(), String> {
        let points: Vec<Vec3> = match c {
            Collision::Keep | Collision::None => return Ok(()),
            _ => self.soup()?.corners.into_iter().flatten().collect(),
        };
        let hulls: Vec<HullMesh> = match c {
            Collision::Box => {
                let lo = points.iter().fold(Vec3::INFINITY, |a, p| a.min(*p));
                let hi = points.iter().fold(Vec3::NEG_INFINITY, |a, p| a.max(*p));
                vec![box_mesh(lo, hi)]
            }
            Collision::Hull => vec![hull_of(&points)?],
            Collision::Parts(n) => parts_of(&points, n.max(1))?,
            Collision::Keep | Collision::None => unreachable!(),
        };
        let mut children = Vec::new();
        for (i, (vertices, triangles)) in hulls.iter().enumerate() {
            if vertices.len() < 4 || triangles.is_empty() {
                continue;
            }
            let flat: Vec<f32> = vertices.iter().flat_map(|v| v.to_array()).collect();
            let position = self.float_accessor(&flat, 3);
            let bytes: Vec<u8> = triangles
                .iter()
                .flatten()
                .flat_map(|i| i.to_le_bytes())
                .collect();
            let view = self.append(&bytes);
            let accessor = json!({
                "bufferView": view, "componentType": 5125,
                "count": triangles.len() * 3, "type": "SCALAR",
            });
            let indices = push(&mut self.root, "accessors", accessor);
            let name = format!("UCX_IsoClay_{:02}", i + 1);
            let mesh = push(
                &mut self.root,
                "meshes",
                json!({ "name": name, "primitives": [{
                    "attributes": { "POSITION": position }, "indices": indices,
                }] }),
            );
            children.push(push(
                &mut self.root,
                "nodes",
                json!({ "name": name, "mesh": mesh }),
            ));
        }
        if children.is_empty() {
            return Err("форма столкновений не построилась (модель плоская?)".into());
        }
        let group = push(
            &mut self.root,
            "nodes",
            json!({ "name": "UCX_IsoClay", "children": children }),
        );
        self.push_root(group);
        Ok(())
    }
}

/// Выпуклая сетка: вершины и треугольники.
type HullMesh = (Vec<Vec3>, Vec<[u32; 3]>);

/// Коробка от `lo` до `hi`: восемь углов, двенадцать треугольников лицом наружу.
fn box_mesh(lo: Vec3, hi: Vec3) -> HullMesh {
    let v = (0..8)
        .map(|i| {
            Vec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            )
        })
        .collect();
    let t = vec![
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
    ];
    (v, t)
}

fn to_parry(p: Vec3) -> parry3d::math::Vector {
    parry3d::math::Vector::new(p.x, p.y, p.z)
}

fn from_parry(p: parry3d::math::Vector) -> Vec3 {
    Vec3::new(p.x, p.y, p.z)
}

/// Выпуклая оболочка точек.
fn hull_of(points: &[Vec3]) -> Result<HullMesh, String> {
    let pts: Vec<_> = points.iter().map(|p| to_parry(*p)).collect();
    let (v, t) = parry3d::transformation::try_convex_hull(&pts)
        .map_err(|e| format!("оболочка не строится: {e:?}"))?;
    Ok((v.into_iter().map(from_parry).collect(), t))
}

/// Модель, разбитая на выпуклые части (V-HACD из Parry): не больше `max` частей.
/// Точки — углы треугольников подряд, по три.
fn parts_of(points: &[Vec3], max: u32) -> Result<Vec<HullMesh>, String> {
    use parry3d::transformation::vhacd::{VHACD, VHACDParameters};
    let pts: Vec<_> = points.iter().map(|p| to_parry(*p)).collect();
    let indices: Vec<[u32; 3]> = (0..pts.len() as u32 / 3)
        .map(|t| [3 * t, 3 * t + 1, 3 * t + 2])
        .collect();
    if indices.is_empty() {
        return Err("в модели нет треугольников".into());
    }
    let params = VHACDParameters {
        max_convex_hulls: max,
        ..VHACDParameters::default()
    };
    // Parry может упасть на вырожденной сетке: тогда просто одна оболочка.
    let made = std::panic::catch_unwind(|| {
        VHACD::decompose(&params, &pts, &indices, true).compute_exact_convex_hulls(&pts, &indices)
    });
    match made {
        Ok(parts) if !parts.is_empty() => Ok(parts
            .into_iter()
            .map(|(v, t)| (v.into_iter().map(from_parry).collect(), t))
            .collect()),
        _ => Ok(vec![hull_of(points)?]),
    }
}
