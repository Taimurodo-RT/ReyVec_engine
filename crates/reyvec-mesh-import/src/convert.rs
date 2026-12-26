//! Сцена FBX или OBJ (прочитала `ufbx`) — в `.glb`: узлы, сетки по материалам, кости,
//! анимации, цвет и картинка цвета.
//!
//! Движок двигает анимацией только то, что сидит на скелете. Поэтому, если в файле есть
//! анимация, скелетом становится всё: у сетки без костей «кость» — её собственный узел.
//! Так двигаются и двери, колёса, башни, у которых костей нет.

use std::collections::HashMap;

use glam::{Mat4, Vec3};
use serde_json::{Value, json};

use crate::glb::Glb;
use crate::{Converted, Look, Looks, picture};

pub fn options(files: bool) -> ufbx::LoadOpts<'static> {
    ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        geometry_transform_handling: ufbx::GeometryTransformHandling::ModifyGeometry,
        inherit_mode_handling: ufbx::InheritModeHandling::HelperNodes,
        generate_missing_normals: true,
        normalize_normals: true,
        clean_skin_weights: true,
        // Материалы OBJ лежат в файле .mtl рядом.
        load_external_files: files,
        ignore_missing_external_files: true,
        obj_search_mtl_by_filename: files,
        ..Default::default()
    }
}

fn v3(v: ufbx::Vec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

fn quat(q: ufbx::Quat) -> [f32; 4] {
    let q = glam::DQuat::from_xyzw(q.x, q.y, q.z, q.w);
    let q = if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        glam::DQuat::IDENTITY
    };
    q.as_quat().to_array()
}

fn matrix(m: &ufbx::Matrix) -> Mat4 {
    Mat4::from_cols_array(
        &[
            m.m00, m.m10, m.m20, 0.0, m.m01, m.m11, m.m21, 0.0, m.m02, m.m12, m.m22, 0.0, m.m03,
            m.m13, m.m23, 1.0,
        ]
        .map(|v| v as f32),
    )
}

/// Узел, который в игре не показывают: дальняя копия модели (`_LOD1` и дальше, когда есть
/// `_LOD0`) или форма столкновений (`UCX_…`, так их называют для Unreal).
fn extra(name: &str, names: &[String]) -> bool {
    let name = name.to_lowercase();
    if ["ucx_", "ubx_", "usp_", "ucp_"]
        .iter()
        .any(|p| name.starts_with(p))
    {
        return true;
    }
    name.rfind("lod").is_some_and(|at| {
        let level = &name[at + 3..];
        !level.is_empty()
            && level.bytes().all(|b| b.is_ascii_digit())
            && !level.trim_start_matches('0').is_empty()
            && names.contains(&format!("{}lod0", &name[..at]))
    })
}

/// Узел внутри дальней копии: в группе LOD показывается только первая.
fn far_copy(node: &ufbx::Node) -> bool {
    let Some(parent) = &node.parent else {
        return false;
    };
    let first = |g: &ufbx::Node| {
        let c = g.children.iter().next();
        c.is_some_and(|c| c.element.typed_id == node.element.typed_id)
    };
    (parent.attrib_type == ufbx::ElementType::LodGroup && !first(parent)) || far_copy(parent)
}

#[derive(Default)]
struct Bones {
    list: Vec<(u32, Mat4)>,
    known: HashMap<(u32, [u32; 16]), u16>,
}

impl Bones {
    fn add(&mut self, node: u32, inverse: Mat4) -> Result<u16, String> {
        let key = (node, inverse.to_cols_array().map(f32::to_bits));
        if let Some(k) = self.known.get(&key) {
            return Ok(*k);
        }
        // Последний номер движок держит за «нет кости».
        let k = u16::try_from(self.list.len())
            .ok()
            .filter(|k| *k < u16::MAX)
            .ok_or("слишком много костей")?;
        self.list.push((node, inverse));
        self.known.insert(key, k);
        Ok(k)
    }
}

/// Кости вершины и их веса.
type Hold = ([u16; 4], [f32; 4]);

/// Кости и веса вершин сетки, до четырёх на вершину.
fn weights(mesh: &ufbx::Mesh, node: &ufbx::Node, bones: &mut Bones) -> Result<Vec<Hold>, String> {
    let own = |bones: &mut Bones| bones.add(node.element.typed_id, matrix(&node.geometry_to_node));
    let Some(skin) = mesh.skin_deformers.first() else {
        let k = own(bones)?;
        return Ok(vec![
            ([k, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
            mesh.num_vertices
        ]);
    };
    let clusters = skin
        .clusters
        .iter()
        .map(|c| match &c.bone_node {
            Some(b) => bones
                .add(b.element.typed_id, matrix(&c.geometry_to_bone))
                .map(Some),
            None => Ok(None),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut out = Vec::with_capacity(mesh.num_vertices);
    for v in 0..mesh.num_vertices {
        let mut list: Vec<(u16, f32)> = skin.vertices.get(v).map_or_else(Vec::new, |s| {
            let from = s.weight_begin as usize;
            skin.weights
                .get(from..from + s.num_weights as usize)
                .unwrap_or_default()
                .iter()
                .filter_map(|w| {
                    let bone = clusters.get(w.cluster_index as usize).copied()??;
                    (w.weight > 0.0).then_some((bone, w.weight as f32))
                })
                .collect()
        });
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.truncate(4);
        if list.is_empty() {
            // Вершина без костей стоит со своим узлом.
            list.push((own(bones)?, 1.0));
        }
        let sum: f32 = list.iter().map(|w| w.1).sum();
        let mut one = ([0; 4], [0.0; 4]);
        for (k, (bone, w)) in list.into_iter().enumerate() {
            one.0[k] = bone;
            one.1[k] = w / sum;
        }
        out.push(one);
    }
    Ok(out)
}

/// Материалы и картинки файла.
#[derive(Default)]
struct Materials {
    list: Vec<Value>,
    known: HashMap<u32, usize>,
    images: Vec<Value>,
    pictures: HashMap<Vec<u8>, Option<usize>>,
    notes: Vec<String>,
}

impl Materials {
    fn picture(&mut self, glb: &mut Glb, data: Vec<u8>, name: &str) -> Option<usize> {
        if let Some(k) = self.pictures.get(&data) {
            return *k;
        }
        let made = match picture::for_gltf(data.clone()) {
            Ok((bytes, kind)) => {
                let view = glb.bytes(&bytes);
                self.images
                    .push(json!({ "bufferView": view, "mimeType": kind, "name": name }));
                Some(self.images.len() - 1)
            }
            Err(e) => {
                self.notes.push(format!("текстура «{name}»: {e}"));
                None
            }
        };
        self.pictures.insert(data, made);
        made
    }

    fn add(&mut self, glb: &mut Glb, m: &ufbx::Material, slot: usize, looks: &dyn Looks) -> usize {
        if let Some(k) = self.known.get(&m.element.typed_id) {
            return *k;
        }
        let name = m.element.name.to_string();
        let map = &m.pbr.base_color;
        let texture = map.texture.as_ref().map(|t| match t.file_textures.first() {
            Some(file) if !t.has_file => file,
            _ => &**t,
        });
        let files: Vec<String> = texture.map_or_else(Vec::new, |t| {
            [&t.relative_filename, &t.filename, &t.absolute_filename]
                .iter()
                .map(|f| f.to_string())
                .filter(|f| !f.is_empty())
                .collect()
        });
        let Look {
            color,
            texture: near,
        } = looks.look(&name, slot, &files);
        let embedded = texture
            .map(|t| t.content.to_vec())
            .filter(|c| !c.is_empty());
        let file = files.first().map_or_else(
            || name.clone(),
            |f| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string(),
        );
        let image = match near.or(embedded) {
            Some(data) => self.picture(glb, data, &file),
            None => {
                // Материал пака дал цвет: картинку в нём заменили нарочно.
                if !files.is_empty() && color.is_none() {
                    self.notes.push(format!("текстура «{file}» не нашлась"));
                }
                None
            }
        };
        let own = || {
            let c = map.value_vec4;
            let k = if m.pbr.base_factor.has_value {
                m.pbr.base_factor.value_vec4.x
            } else {
                1.0
            };
            [c.x * k, c.y * k, c.z * k].map(|v| v as f32)
        };
        let color = match (color, image) {
            (Some(c), _) => c,
            // Цвет под картинкой FBX не умножает, а заменяет ею.
            (None, Some(_)) => [1.0; 3],
            (None, None) if map.has_value => own(),
            (None, None) => [0.8; 3],
        }
        .map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.8
            }
        });
        let mut pbr = json!({
            "baseColorFactor": [color[0], color[1], color[2], 1.0],
            "metallicFactor": 0.0,
        });
        if let Some(image) = image {
            // Текстура glTF — номер картинки; список текстур пишется один к одному.
            pbr["baseColorTexture"] = json!({ "index": image });
        }
        self.list.push(json!({
            "name": name, "pbrMetallicRoughness": pbr, "doubleSided": true,
        }));
        self.known.insert(m.element.typed_id, self.list.len() - 1);
        self.list.len() - 1
    }
}

/// Вершины одного материала сетки.
#[derive(Default)]
struct Part {
    known: HashMap<[u32; 9], u32>,
    indices: Vec<u32>,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}

fn part_of(mesh: &ufbx::Mesh, faces: &[u32], skin: Option<&[Hold]>) -> Part {
    let mut out = Part::default();
    let mut corners = Vec::new();
    for f in faces {
        let Some(face) = mesh.faces.get(*f as usize) else {
            continue;
        };
        let n = ufbx::triangulate_face_vec(&mut corners, mesh, *face) as usize;
        for c in &corners[..(n * 3).min(corners.len())] {
            let c = *c as usize;
            let p = v3(mesh.vertex_position[c]);
            let normal = if mesh.vertex_normal.exists {
                v3(mesh.vertex_normal[c])
            } else {
                [0.0; 3]
            };
            let uv = if mesh.vertex_uv.exists {
                let t = mesh.vertex_uv[c];
                // У FBX точка (0, 0) картинки внизу, у glTF — вверху.
                [t.x as f32, 1.0 - t.y as f32]
            } else {
                [0.0; 2]
            };
            let vertex = mesh.vertex_indices[c];
            let b = f32::to_bits;
            let key = [
                b(p[0]),
                b(p[1]),
                b(p[2]),
                b(normal[0]),
                b(normal[1]),
                b(normal[2]),
                b(uv[0]),
                b(uv[1]),
                vertex,
            ];
            let next = out.positions.len() as u32;
            let index = *out.known.entry(key).or_insert(next);
            if index == next {
                out.positions.push(p);
                out.normals.push(normal);
                out.uvs.push(uv);
                if let Some((j, w)) = skin.and_then(|s| s.get(vertex as usize)) {
                    out.joints.push(*j);
                    out.weights.push(*w);
                }
            }
            out.indices.push(index);
        }
    }
    out
}

pub fn convert(scene: &ufbx::Scene, looks: &dyn Looks) -> Result<Converted, String> {
    let mut glb = Glb::default();
    let mut materials = Materials::default();
    let mut bones = Bones::default();
    let mut notes = Vec::new();

    let clips = clips(scene, &mut glb, &mut notes);
    let skinned = !clips.is_empty() || !scene.skin_deformers.is_empty();
    let names: Vec<String> = scene
        .nodes
        .iter()
        .map(|n| n.element.name.to_lowercase())
        .collect();

    let mut nodes: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut skipped = 0;
    for node in &scene.nodes {
        let t = &node.local_transform;
        let mut value = json!({
            "name": node.element.name.to_string(),
            "translation": v3(t.translation),
            "rotation": quat(t.rotation),
            "scale": v3(t.scale),
        });
        let children: Vec<u32> = node.children.iter().map(|c| c.element.typed_id).collect();
        if !children.is_empty() {
            value["children"] = json!(children);
        }
        // Имя модели бывает и у сетки, и у вспомогательного узла над ней.
        if let Some(mesh) = &node.mesh {
            if !node.visible || extra(&node.element.name, &names) || far_copy(node) {
                skipped += 1;
            } else if let Some(m) = mesh_of(
                mesh,
                node,
                skinned,
                &mut glb,
                &mut bones,
                &mut materials,
                looks,
            )? {
                value["mesh"] = json!(meshes.len());
                if skinned {
                    value["skin"] = json!(0);
                }
                meshes.push(m);
            }
        }
        nodes.push(value);
    }
    if meshes.is_empty() {
        return Err(if clips.is_empty() {
            "в файле нет сеток".into()
        } else {
            "в файле только анимация, без самой модели".into()
        });
    }
    if skipped > 0 {
        notes.push(format!(
            "пропущено сеток: {skipped} (спрятанные, дальние копии LOD и формы столкновений)"
        ));
    }
    if !scene.blend_deformers.is_empty() {
        notes.push("мимика и другие морфы не перенесены: движок их не читает".into());
    }
    notes.append(&mut materials.notes);

    let mut root = json!({
        "scene": 0,
        "scenes": [{ "nodes": [scene.root_node.element.typed_id] }],
        "nodes": nodes,
        "meshes": meshes,
    });
    if !materials.list.is_empty() {
        root["materials"] = Value::Array(materials.list);
    }
    if !materials.images.is_empty() {
        root["textures"] = (0..materials.images.len())
            .map(|k| json!({ "source": k }))
            .collect();
        root["images"] = Value::Array(materials.images);
    }
    if !bones.list.is_empty() {
        let inverse: Vec<[f32; 16]> = bones.list.iter().map(|b| b.1.to_cols_array()).collect();
        let joints: Vec<u32> = bones.list.iter().map(|b| b.0).collect();
        root["skins"] = json!([{
            "joints": joints, "inverseBindMatrices": glb.floats(&inverse, false),
        }]);
    }
    if !clips.is_empty() {
        root["animations"] = Value::Array(clips);
    }
    Ok(Converted {
        glb: glb.finish(root)?,
        notes,
    })
}

fn mesh_of(
    mesh: &ufbx::Mesh,
    node: &ufbx::Node,
    skinned: bool,
    glb: &mut Glb,
    bones: &mut Bones,
    materials: &mut Materials,
    looks: &dyn Looks,
) -> Result<Option<Value>, String> {
    if mesh.num_triangles == 0 {
        return Ok(None);
    }
    let skin = match skinned {
        true => Some(weights(mesh, node, bones)?),
        false => None,
    };
    let mut primitives = Vec::new();
    for p in &mesh.material_parts {
        let part = part_of(mesh, &p.face_indices, skin.as_deref());
        if part.indices.is_empty() {
            continue;
        }
        let mut attributes = json!({
            "POSITION": glb.floats(&part.positions, true),
        });
        if part.normals.iter().any(|n| Vec3::from(*n) != Vec3::ZERO) {
            attributes["NORMAL"] = json!(glb.floats(&part.normals, false));
        }
        if mesh.vertex_uv.exists {
            attributes["TEXCOORD_0"] = json!(glb.floats(&part.uvs, false));
        }
        if skin.is_some() {
            attributes["JOINTS_0"] = json!(glb.joints(&part.joints));
            attributes["WEIGHTS_0"] = json!(glb.floats(&part.weights, false));
        }
        let mut one = json!({
            "attributes": attributes, "indices": glb.indices(&part.indices),
        });
        // У копии сетки на другом узле материалы бывают свои.
        let k = p.index as usize;
        if let Some(m) = node.materials.get(k).or_else(|| mesh.materials.get(k)) {
            one["material"] = json!(materials.add(glb, m, k, looks));
        }
        primitives.push(one);
    }
    Ok((!primitives.is_empty())
        .then(|| json!({ "name": mesh.element.name.to_string(), "primitives": primitives })))
}

/// Анимации файла: дорожки узлов.
fn clips(scene: &ufbx::Scene, glb: &mut Glb, notes: &mut Vec<String>) -> Vec<Value> {
    let mut out = Vec::new();
    for stack in &scene.anim_stacks {
        let name = stack.element.name.to_string();
        let opts = ufbx::BakeOpts {
            trim_start_time: true,
            key_reduction_enabled: true,
            key_reduction_rotation: true,
            ..Default::default()
        };
        let baked = match ufbx::bake_anim(scene, &stack.anim, opts) {
            Ok(b) => b,
            Err(e) => {
                notes.push(format!("анимация «{name}» не прочитана: {}", e.description));
                continue;
            }
        };
        let moves = |n: &ufbx::BakedNode| {
            !(n.constant_translation && n.constant_rotation && n.constant_scale)
        };
        if baked.playback_duration <= 0.0 || !baked.nodes.iter().any(moves) {
            continue;
        }
        let (mut channels, mut samplers) = (Vec::new(), Vec::new());
        // Неподвижная дорожка — один ключ: её значение бывает не таким, как в покое.
        for n in &baked.nodes {
            let mut track = |path: &str, times: Vec<[f32; 1]>, values: usize, glb: &mut Glb| {
                samplers.push(json!({ "input": glb.floats(&times, true), "output": values }));
                channels.push(json!({
                    "sampler": samplers.len() - 1,
                    "target": { "node": n.typed_id, "path": path },
                }));
            };
            for (path, keys, constant) in [
                ("translation", &n.translation_keys, n.constant_translation),
                ("scale", &n.scale_keys, n.constant_scale),
            ] {
                let some = if constant { 1 } else { keys.len() };
                let keys: Vec<&ufbx::BakedVec3> = keys.iter().take(some).collect();
                if !keys.is_empty() {
                    let values: Vec<[f32; 3]> = keys.iter().map(|k| v3(k.value)).collect();
                    let values = glb.floats(&values, false);
                    let times = keys.iter().map(|k| [k.time as f32]).collect();
                    track(path, times, values, glb);
                }
            }
            let some = if n.constant_rotation {
                1
            } else {
                n.rotation_keys.len()
            };
            let keys: Vec<&ufbx::BakedQuat> = n.rotation_keys.iter().take(some).collect();
            if !keys.is_empty() {
                let values: Vec<[f32; 4]> = keys.iter().map(|k| quat(k.value)).collect();
                let values = glb.floats(&values, false);
                let times = keys.iter().map(|k| [k.time as f32]).collect();
                track("rotation", times, values, glb);
            }
        }
        let name = match name.rsplit('|').next() {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => format!("анимация {}", out.len() + 1),
        };
        out.push(json!({ "name": name, "channels": channels, "samplers": samplers }));
    }
    // Движок ищет анимацию по имени: одинаковым — номера.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for clip in &mut out {
        let name = clip["name"].as_str().unwrap_or_default().to_string();
        let n = seen.entry(name.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            clip["name"] = json!(format!("{name} {n}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_copies_and_collision_shapes_are_extra() {
        let names: Vec<String> = ["дом_lod0", "дом_lod1", "melod2", "ucx_дом"]
            .map(String::from)
            .to_vec();
        assert!(!extra("Дом_LOD0", &names));
        assert!(extra("Дом_LOD1", &names));
        assert!(!extra("Melod2", &names), "без пары это просто имя");
        assert!(extra("UCX_Дом", &names));
    }
}
