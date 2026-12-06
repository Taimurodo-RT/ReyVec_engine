//! Модели из файлов glTF (этап 8.14): `.glb` (всё в одном файле) или `.gltf` с файлом
//! `.bin` рядом.
//!
//! Из файла берутся треугольники всех узлов сцены (с их сдвигами, поворотами и
//! масштабами), нормали вершин (если они есть — грани гладкие, 8.14б) и цвет каждого
//! материала (`baseColorFactor`), а у материала с текстурой цвета (`baseColorTexture`,
//! 8.14б2) — сама картинка (PNG или JPEG, в `.glb` или файлом рядом) и точки текстуры
//! вершин (`TEXCOORD`). Анимация и кости пока не читаются.
//!
//! Тень модели бросает «кирпич поля» ([`crate::brick3d`], 8.15). Прежние заменители
//! ([`convex_proxies`]: на каждый выпуклый связный кусок — пересечение плоскостей его
//! граней) остались для сравнения на панели.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3};

use crate::mesh3d::convex_proxy;
use crate::shape3d::Shape3;

/// Часть модели одного материала.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPart {
    /// Имя материала в файле (или «материал N», если имени нет).
    pub material: String,
    /// Цвет материала (линейный, как в glTF).
    pub color: [f32; 3],
    /// Текстура цвета материала: номер в [`Model::textures`]. Её цвет умножается на
    /// `color`.
    pub texture: Option<usize>,
    /// Треугольники в координатах модели.
    pub triangles: Vec<[Vec3; 3]>,
    /// Нормали вершин тех же треугольников (единичные, в координатах модели). Пусто —
    /// нормалей в файле нет, грани плоские. Если нормали есть только у части сеток этого
    /// материала, у остальных треугольников здесь нормаль их грани.
    pub normals: Vec<[Vec3; 3]>,
    /// Точки текстуры вершин тех же треугольников (только у части с текстурой; если у
    /// сетки их нет — нули).
    pub uvs: Vec<[Vec2; 3]>,
}

/// Модель из файла: части по материалам.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub parts: Vec<ModelPart>,
    /// Текстуры цвета (на них ссылаются части по номеру).
    pub textures: Vec<Arc<ModelTexture>>,
}

/// Текстура цвета (8.14б2): точки RGBA по 4 байта, цвет в sRGB, как в файле. Уровни
/// уменьшения (mip) уже посчитаны: каждый вдвое меньше прошлого, до 1×1. Вдали точка
/// экрана накрывает много точек текстуры, и видеокарта берёт уровень, где они уже
/// усреднены: без этого текстура вдали рябит. Больше [`MAX_TEXTURE_SIZE`] по стороне
/// картинка уменьшается при чтении.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelTexture {
    /// Номер картинки в файле (одна картинка у нескольких материалов читается один раз).
    pub image: usize,
    pub width: u32,
    pub height: u32,
    /// Уровни от полного размера: `levels[k]` — `max(width >> k, 1)` × `max(height >> k, 1)`.
    pub levels: Vec<Vec<u8>>,
}

/// Больше точек по стороне у текстуры модели не бывает: большие уменьшаются при чтении.
pub const MAX_TEXTURE_SIZE: u32 = 2048;

impl Model {
    /// Всего треугольников.
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.triangles.len()).sum()
    }
}

/// Читает модель из файла. `scale` умножает все размеры.
pub fn load(path: &Path, scale: f32) -> Result<Model, String> {
    let data = std::fs::read(path).map_err(|e| format!("файл {}: {e}", path.display()))?;
    from_bytes(&data, path.parent(), scale).map_err(|e| format!("файл {}: {e}", path.display()))
}

/// Как [`load`], но для файла, где вверх смотрит ось Z (`z_up`): модель ставится
/// на ноги — её Z становится нашим Y (настройка импорта `up: z`).
pub fn load_turned(path: &Path, scale: f32, z_up: bool) -> Result<Model, String> {
    let data = std::fs::read(path).map_err(|e| format!("файл {}: {e}", path.display()))?;
    from_bytes_turned(&data, path.parent(), scale, z_up)
        .map_err(|e| format!("файл {}: {e}", path.display()))
}

/// Читает модель из содержимого файла; `dir` — откуда брать файлы `.bin` для `.gltf`.
pub fn from_bytes(data: &[u8], dir: Option<&Path>, scale: f32) -> Result<Model, String> {
    from_bytes_turned(data, dir, scale, false)
}

/// Как [`from_bytes`], с поворотом для файла, где вверх смотрит Z.
pub fn from_bytes_turned(
    data: &[u8],
    dir: Option<&Path>,
    scale: f32,
    z_up: bool,
) -> Result<Model, String> {
    // Z файла — наш Y: поворот на четверть круга вокруг X (точка (x, y, z) → (x, z, −y)).
    let root = if z_up {
        Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
    } else {
        Mat4::from_scale(Vec3::splat(scale))
    };
    let gltf = gltf::Gltf::from_slice(data).map_err(|e| format!("не glTF: {e}"))?;
    let mut buffers = Vec::new();
    for buffer in gltf.document.buffers() {
        let bytes = match buffer.source() {
            gltf::buffer::Source::Bin => gltf
                .blob
                .clone()
                .ok_or("в файле нет двоичного раздела, на который он ссылается")?,
            gltf::buffer::Source::Uri(uri) if uri.starts_with("data:") => {
                return Err(
                    "данные вписаны в текст (data:), так движок не читает: сохрани модель как .glb"
                        .into(),
                );
            }
            gltf::buffer::Source::Uri(uri) => {
                let path = dir.unwrap_or(Path::new(".")).join(uri);
                std::fs::read(&path).map_err(|e| format!("файл {}: {e}", path.display()))?
            }
        };
        if bytes.len() < buffer.length() {
            return Err(format!(
                "буфер {} короче, чем записано: {} байт из {}",
                buffer.index(),
                bytes.len(),
                buffer.length()
            ));
        }
        buffers.push(bytes);
    }
    let mut textures: Vec<Arc<ModelTexture>> = Vec::new();
    let scene = gltf
        .document
        .default_scene()
        .or_else(|| gltf.document.scenes().next())
        .ok_or("в файле нет сцены")?;
    // Части по номеру материала (None — материал по умолчанию), в порядке появления.
    let mut parts: Vec<(Option<usize>, ModelPart)> = Vec::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, root)).collect();
    while let Some((node, parent)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|c| (c, world)));
        let Some(mesh) = node.mesh() else { continue };
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let points: Vec<Vec3> = positions
                .map(|p| world.transform_point3(Vec3::from(p)))
                .collect();
            // Нормали поворачиваются обратной транспонированной матрицей: так они остаются
            // перпендикулярны граням и при неравном масштабе по осям.
            let normal_matrix = world.inverse().transpose();
            let normals: Option<Vec<Vec3>> = reader.read_normals().map(|n| {
                n.map(|n| {
                    normal_matrix
                        .transform_vector3(Vec3::from(n))
                        .normalize_or_zero()
                })
                .collect()
            });
            let indices: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..points.len() as u32).collect(),
            };
            let material = primitive.material();
            let key = material.index();
            let at = match parts.iter().position(|(k, _)| *k == key) {
                Some(at) => at,
                None => {
                    let pbr = material.pbr_metallic_roughness();
                    let c = pbr.base_color_factor();
                    let texture = match pbr.base_color_texture() {
                        Some(info) => {
                            let image = info.texture().source();
                            match textures.iter().position(|t| t.image == image.index()) {
                                Some(t) => Some(t),
                                None => {
                                    let t = read_texture(&image, &buffers, dir)?;
                                    textures.push(Arc::new(t));
                                    Some(textures.len() - 1)
                                }
                            }
                        }
                        None => None,
                    };
                    parts.push((
                        key,
                        ModelPart {
                            material: material.name().map_or_else(
                                || match key {
                                    Some(i) => format!("материал {}", i + 1),
                                    None => "без материала".into(),
                                },
                                str::to_owned,
                            ),
                            color: [c[0], c[1], c[2]],
                            texture,
                            triangles: Vec::new(),
                            normals: Vec::new(),
                            uvs: Vec::new(),
                        },
                    ));
                    parts.len() - 1
                }
            };
            let part = &mut parts[at].1;
            // Точки текстуры — из того набора, на который ссылается текстура материала.
            let uvs: Option<Vec<Vec2>> = part.texture.and_then(|_| {
                let set = material
                    .pbr_metallic_roughness()
                    .base_color_texture()
                    .map_or(0, |i| i.tex_coord());
                reader
                    .read_tex_coords(set)
                    .map(|t| t.into_f32().map(Vec2::from).collect())
            });
            if normals.is_some() && part.normals.len() < part.triangles.len() {
                // Нормали появились у второй сетки материала: первым — нормали их граней.
                let flat: Vec<[Vec3; 3]> = part.triangles[part.normals.len()..]
                    .iter()
                    .map(|t| [face_normal(t); 3])
                    .collect();
                part.normals.extend(flat);
            }
            for t in indices.chunks_exact(3) {
                let i = [t[0], t[1], t[2]];
                let v = i.map(|i| points.get(i as usize).copied());
                let [Some(a), Some(b), Some(c)] = v else {
                    return Err(format!(
                        "модель «{}»: номер вершины за концом списка",
                        mesh.name().unwrap_or("без имени")
                    ));
                };
                let t = [a, b, c];
                let n = normals.as_ref().map(|n| {
                    let flat = face_normal(&t);
                    let get = |i: u32| {
                        n.get(i as usize)
                            .copied()
                            .filter(|v| *v != Vec3::ZERO)
                            .unwrap_or(flat)
                    };
                    [get(i[0]), get(i[1]), get(i[2])]
                });
                match n {
                    Some(n) => part.normals.push(n),
                    None if !part.normals.is_empty() => part.normals.push([face_normal(&t); 3]),
                    None => {}
                }
                if part.texture.is_some() {
                    let get = |i: u32| {
                        uvs.as_ref()
                            .and_then(|u| u.get(i as usize).copied())
                            .unwrap_or(Vec2::ZERO)
                    };
                    part.uvs.push([get(i[0]), get(i[1]), get(i[2])]);
                }
                part.triangles.push(t);
            }
        }
    }
    parts.retain(|(_, p)| !p.triangles.is_empty());
    if parts.is_empty() {
        return Err("в файле нет треугольников".into());
    }
    Ok(Model {
        parts: parts.into_iter().map(|(_, p)| p).collect(),
        textures,
    })
}

/// Читает картинку `image` (PNG или JPEG: из двоичного раздела `.glb` или файлом рядом с
/// моделью) и считает её уровни уменьшения.
fn read_texture(
    image: &gltf::Image,
    buffers: &[Vec<u8>],
    dir: Option<&Path>,
) -> Result<ModelTexture, String> {
    let label = image.name().map_or_else(
        || format!("картинка {}", image.index() + 1),
        |n| format!("картинка «{n}»"),
    );
    let file;
    let bytes: &[u8] = match image.source() {
        gltf::image::Source::View { view, .. } => {
            let buffer = buffers
                .get(view.buffer().index())
                .ok_or_else(|| format!("{label}: нет буфера {}", view.buffer().index()))?;
            buffer
                .get(view.offset()..view.offset() + view.length())
                .ok_or_else(|| format!("{label}: лежит за концом буфера"))?
        }
        gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => {
            return Err(format!(
                "{label}: вписана в текст (data:), так движок не читает: сохрани модель как .glb"
            ));
        }
        gltf::image::Source::Uri { uri, .. } => {
            let path = dir.unwrap_or(Path::new(".")).join(uri);
            file = std::fs::read(&path).map_err(|e| format!("файл {}: {e}", path.display()))?;
            &file
        }
    };
    let mut picture = image::load_from_memory(bytes)
        .map_err(|e| format!("{label}: не прочитать (нужен PNG или JPEG): {e}"))?
        .to_rgba8();
    while picture.width().max(picture.height()) > MAX_TEXTURE_SIZE {
        let (w, h) = (picture.width(), picture.height());
        let half = halve(&picture, w, h);
        picture = image::RgbaImage::from_raw((w / 2).max(1), (h / 2).max(1), half)
            .expect("размер уменьшенной картинки");
    }
    let (width, height) = (picture.width(), picture.height());
    let mut levels = vec![picture.into_raw()];
    let (mut w, mut h) = (width, height);
    while w > 1 || h > 1 {
        let next = halve(levels.last().expect("есть уровень"), w, h);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        levels.push(next);
    }
    Ok(ModelTexture {
        image: image.index(),
        width,
        height,
        levels,
    })
}

/// Картинка RGBA (sRGB) `w`×`h`, уменьшенная вдвое (по стороне 1 — не меньше 1): каждая
/// точка — среднее квадрата 2×2 (или пары у стороны 1). Цвет усредняется в линейном виде,
/// иначе уменьшенная картинка темнеет.
fn halve(pixels: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let to_linear = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let to_srgb = |c: f32| {
        let c = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (c * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    };
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0.0f32; 4];
            let mut n = 0.0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = ((2 * x + dx).min(w - 1), (2 * y + dy).min(h - 1));
                let at = ((sy * w + sx) * 4) as usize;
                for k in 0..3 {
                    sum[k] += to_linear(pixels[at + k]);
                }
                sum[3] += f32::from(pixels[at + 3]);
                n += 1.0;
            }
            out.extend([
                to_srgb(sum[0] / n),
                to_srgb(sum[1] / n),
                to_srgb(sum[2] / n),
                (sum[3] / n + 0.5) as u8,
            ]);
        }
    }
    out
}

/// Нормаль грани (по обходу вершин).
fn face_normal(t: &[Vec3; 3]) -> Vec3 {
    (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()
}

/// Связные куски модели: треугольники с общими вершинами (по месту) — один кусок.
pub fn pieces(triangles: &[[Vec3; 3]]) -> Vec<Vec<[Vec3; 3]>> {
    let key = |v: Vec3| (v * 1.0e4).round().as_ivec3().to_array();
    let mut parent: Vec<usize> = (0..triangles.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut first: HashMap<[i32; 3], usize> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        for v in t {
            let j = *first.entry(key(*v)).or_insert(i);
            let (a, b) = (root(&mut parent, i), root(&mut parent, j));
            if a != b {
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut groups: Vec<Vec<[Vec3; 3]>> = Vec::new();
    let mut group_of: HashMap<usize, usize> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        let r = root(&mut parent, i);
        let g = *group_of.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(*t);
    }
    groups
}

/// Выпуклый ли кусок: все его вершины не снаружи плоскости ни одной его грани.
fn is_convex(triangles: &[[Vec3; 3]], center: Vec3) -> bool {
    let size = triangles
        .iter()
        .flatten()
        .fold(0.0f32, |m, v| m.max((*v - center).length()));
    let eps = 1.0e-3 * size.max(1.0e-6);
    triangles.iter().all(|t| {
        let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        if n == Vec3::ZERO {
            return true;
        }
        if n.dot(t[0] - center) < 0.0 {
            n = -n;
        }
        triangles.iter().flatten().all(|v| n.dot(*v - t[0]) <= eps)
    })
}

/// Больше заменителей на модель не бывает: каждый — объект в списке сцены.
pub const MAX_PROXIES: usize = 32;

/// Заменители для теней: по одному на выпуклый кусок (в координатах модели, до
/// [`MAX_PROXIES`]) и число кусков без тени (невыпуклых, плоских или лишних).
pub fn convex_proxies(triangles: &[[Vec3; 3]]) -> (Vec<Shape3>, usize) {
    let mut proxies = Vec::new();
    let mut skipped = 0;
    for piece in pieces(triangles) {
        let (lo, hi) = piece.iter().flatten().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(lo, hi), v| (lo.min(*v), hi.max(*v)),
        );
        let center = (lo + hi) * 0.5;
        let proxy = (proxies.len() < MAX_PROXIES && is_convex(&piece, center))
            .then(|| {
                let local: Vec<[Vec3; 3]> = piece.iter().map(|t| t.map(|v| v - center)).collect();
                convex_proxy(&local)
            })
            .flatten();
        match proxy {
            Some(p) => proxies.push(p.at(center.to_array())),
            None => skipped += 1,
        }
    }
    (proxies, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Model {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models/machine.glb"
        ));
        load(path, 1.0).unwrap()
    }

    #[test]
    fn machine_parts_by_material() {
        let m = machine();
        let names: Vec<&str> = m.parts.iter().map(|p| p.material.as_str()).collect();
        assert_eq!(names.len(), 4, "{names:?}");
        for name in ["станина", "корпус", "бак", "труба"] {
            assert!(names.contains(&name), "{names:?}");
        }
        // Станина 12 + дымоход 12 (без номеров вершин), корпус 12, два бака по 64,
        // труба 48.
        let count = |name: &str| {
            m.parts
                .iter()
                .find(|p| p.material == name)
                .unwrap()
                .triangles
                .len()
        };
        assert_eq!(count("станина"), 24);
        assert_eq!(count("корпус"), 12);
        assert_eq!(count("бак"), 128);
        assert_eq!(count("труба"), 48);
        let body = m.parts.iter().find(|p| p.material == "корпус").unwrap();
        assert!((body.color[0] - 0.80).abs() < 1e-6);
    }

    #[test]
    fn crate_texture_is_read_with_levels() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models/crate.glb"
        ));
        let m = load(path, 1.0).unwrap();
        assert_eq!(m.parts.len(), 1);
        assert_eq!(m.textures.len(), 1);
        let part = &m.parts[0];
        assert_eq!(part.texture, Some(0));
        assert_eq!(part.triangles.len(), 12);
        assert_eq!(part.uvs.len(), 12);
        assert!(
            part.uvs
                .iter()
                .flatten()
                .all(|u| (0.0..=1.0).contains(&u.x) && (0.0..=1.0).contains(&u.y))
        );
        assert!(part.uvs.iter().flatten().any(|u| *u == Vec2::new(1.0, 0.0)));
        let t = &m.textures[0];
        assert_eq!((t.width, t.height), (64, 64));
        // 64, 32, 16, 8, 4, 2, 1.
        assert_eq!(t.levels.len(), 7);
        for (k, level) in t.levels.iter().enumerate() {
            let side = 64usize >> k;
            assert_eq!(level.len(), side * side * 4, "уровень {k}");
        }
        // Угол — тёмная рамка, середина края — светлые доски; последний уровень — среднее.
        let px = |x: usize, y: usize| &t.levels[0][(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert!(px(1, 1)[0] < 110, "{:?}", px(1, 1));
        assert!(px(40, 20)[0] > 150, "{:?}", px(40, 20));
        let last = &t.levels[6];
        assert!(last[0] > 100 && last[0] < 175 && last[3] == 255, "{last:?}");
    }

    #[test]
    fn halving_averages_in_linear_light() {
        // Чёрное и белое пополам дают не 128, а 188: так середина не темнеет вдали.
        let pixels = [0u8, 0, 0, 255, 255, 255, 255, 255];
        let half = halve(&pixels, 2, 1);
        assert_eq!(half.len(), 4);
        assert!((186..=190).contains(&half[0]), "{half:?}");
        assert_eq!(half[3], 255);
    }

    #[test]
    fn node_transforms_are_applied() {
        let m = machine();
        let bounds = |name: &str| {
            m.parts
                .iter()
                .find(|p| p.material == name)
                .unwrap()
                .triangles
                .iter()
                .flatten()
                .fold(
                    (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
                    |(lo, hi), v| (lo.min(*v), hi.max(*v)),
                )
        };
        // Корпус 0.9×0.8×0.7 сдвинут в (-0.25, 0.6, 0).
        let (lo, hi) = bounds("корпус");
        assert!((lo - Vec3::new(-0.7, 0.2, -0.35)).abs().max_element() < 1e-5);
        assert!((hi - Vec3::new(0.2, 1.0, 0.35)).abs().max_element() < 1e-5);
        // Труба (цилиндр высотой 0.62 вдоль Y) повёрнута на 90° вокруг Z: лежит вдоль X.
        let (lo, hi) = bounds("труба");
        assert!((hi.x - lo.x - 0.62).abs() < 1e-4, "{lo} {hi}");
        assert!((hi.y - lo.y - 0.12).abs() < 1e-4, "{lo} {hi}");
        // Масштаб всей модели.
        let big = load(
            Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scenes/3d/models/machine.glb"
            )),
            2.0,
        )
        .unwrap();
        let body = big.parts.iter().find(|p| p.material == "корпус").unwrap();
        let top = body
            .triangles
            .iter()
            .flatten()
            .map(|v| v.y)
            .fold(0.0, f32::max);
        assert!((top - 2.0).abs() < 1e-5);
    }

    /// Файл, где вверх смотрит Z (настройка импорта `up: z`): Z файла становится Y.
    #[test]
    fn z_up_file_stands_on_its_feet() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models/machine.glb"
        ));
        let turned = load_turned(path, 2.0, true).unwrap();
        let body = turned
            .parts
            .iter()
            .find(|p| p.material == "корпус")
            .unwrap();
        let (lo, hi) = body.triangles.iter().flatten().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(lo, hi), v| (lo.min(*v), hi.max(*v)),
        );
        // Корпус был (-0.7, 0.2, -0.35)…(0.2, 1.0, 0.35): точка (x, y, z) → (x, z, −y), ×2.
        assert!(
            (lo - Vec3::new(-1.4, -0.7, -2.0)).abs().max_element() < 1e-4,
            "{lo}"
        );
        assert!(
            (hi - Vec3::new(0.4, 0.7, -0.4)).abs().max_element() < 1e-4,
            "{hi}"
        );
        assert_eq!(load_turned(path, 1.0, false).unwrap(), machine());
    }

    #[test]
    fn normals_from_file_follow_nodes() {
        let m = machine();
        let part = |name: &str| m.parts.iter().find(|p| p.material == name).unwrap();
        // У коробок нормалей в файле нет — грани плоские.
        assert!(part("корпус").normals.is_empty());
        // Баки: нормали на каждую вершину, единичные; на боку — по радиусу (вбок), на
        // крышках — вверх или вниз. У второго бака масштаб по осям разный (0.9, 0.8, 0.9),
        // нормали всё равно перпендикулярны граням.
        let tank = part("бак");
        assert_eq!(tank.normals.len(), tank.triangles.len());
        for (t, n) in tank.triangles.iter().zip(&tank.normals) {
            for (v, n) in t.iter().zip(n) {
                assert!((n.length() - 1.0).abs() < 1e-4);
                let side = n.y.abs() < 1e-4;
                let cap = (n.y.abs() - 1.0).abs() < 1e-4;
                assert!(side || cap, "{n}");
                if side {
                    // От оси бака наружу.
                    // Бак 1: ось (0.5, 0.22), радиус 0.22; бак 2: ось (0.5, −0.24), 0.198.
                    let off = |z: f32, r: f32| {
                        let d = Vec3::new(v.x - 0.5, 0.0, v.z - z);
                        (d, (d.length() - r).abs())
                    };
                    let (a, b) = (off(0.22, 0.22), off(-0.24, 0.198));
                    let out = if a.1 < b.1 { a.0 } else { b.0 }.normalize();
                    assert!(out.dot(*n) > 0.999, "{v} {n}");
                }
            }
        }
        // Труба лежит вдоль X: нормали её бока поперёк X.
        let pipe = part("труба");
        let across = pipe
            .normals
            .iter()
            .flatten()
            .filter(|n| n.x.abs() < 1e-4)
            .count();
        assert_eq!(across, 24 * 3, "12 сторон, по 2 треугольника");
    }

    #[test]
    fn every_machine_piece_casts_shadow() {
        let m = machine();
        let all: Vec<[Vec3; 3]> = m.parts.iter().flat_map(|p| p.triangles.clone()).collect();
        // Станина, корпус, два бака, труба, дымоход.
        assert_eq!(pieces(&all).len(), 6);
        let (proxies, skipped) = convex_proxies(&all);
        assert_eq!((proxies.len(), skipped), (6, 0));
        // Заменитель внутри куска: середина корпуса внутри, точка над ним — снаружи.
        let inside = |p: Vec3| proxies.iter().any(|s| s.distance(p) < 0.0);
        assert!(inside(Vec3::new(-0.25, 0.6, 0.0)));
        assert!(!inside(Vec3::new(-0.25, 1.05, 0.0)));
    }

    #[test]
    fn concave_piece_gets_no_shadow() {
        // Буква «Г» из двух коробок с общей гранью — невыпуклый кусок.
        let block = |at: Vec3, h: Vec3| {
            crate::mesh3d::Mesh3::Block {
                size: (h * 2.0).to_array(),
            }
            .triangles()
            .into_iter()
            .map(move |t| t.map(|v| v + at))
        };
        let mut tris: Vec<[Vec3; 3]> = block(Vec3::ZERO, Vec3::splat(0.5)).collect();
        tris.extend(block(Vec3::new(1.0, 0.0, 0.0), Vec3::splat(0.5)));
        tris.extend(block(Vec3::new(0.0, 1.0, 0.0), Vec3::splat(0.5)));
        assert_eq!(pieces(&tris).len(), 1);
        assert_eq!(convex_proxies(&tris), (Vec::new(), 1));
    }

    #[test]
    fn broken_files_say_what_is_wrong() {
        assert!(
            from_bytes(b"not a model", None, 1.0)
                .unwrap_err()
                .contains("не glTF")
        );
        let missing = load(Path::new("нет/такой.glb"), 1.0).unwrap_err();
        assert!(missing.contains("такой.glb"), "{missing}");
        let embedded = r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4,"uri":"data:application/octet-stream;base64,AAAAAA=="}]}"#;
        let e = from_bytes(embedded.as_bytes(), None, 1.0).unwrap_err();
        assert!(e.contains(".glb"), "{e}");
    }
}
