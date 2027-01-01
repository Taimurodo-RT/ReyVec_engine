//! Модели из файлов glTF (этап 8.14): `.glb` (всё в одном файле) или `.gltf` с файлом
//! `.bin` рядом.
//!
//! Из файла берутся треугольники всех узлов сцены (с их сдвигами, поворотами и
//! масштабами), нормали вершин (если они есть — грани гладкие, 8.14б) и цвет каждого
//! материала (`baseColorFactor`), а у материала с текстурой цвета (`baseColorTexture`,
//! 8.14б2) — сама картинка (PNG или JPEG, в `.glb` или файлом рядом) и точки текстуры
//! вершин (`TEXCOORD`). Скелет (Жн.25): у сетки со `skin` вершины привязаны к костям
//! (`JOINTS_0`, `WEIGHTS_0`), анимации файла двигают кости ([`Skeleton`]), а
//! [`pose_part`] ставит треугольники в позу кадра. Без анимации модель стоит в позе
//! покоя: так её видят тени и всё, что не знает про кости.
//!
//! Тень модели бросает «кирпич поля» ([`crate::brick3d`], 8.15). Прежние заменители
//! ([`convex_proxies`]: на каждый выпуклый связный кусок — пересечение плоскостей его
//! граней) остались для сравнения на панели.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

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
    /// Привязка к костям (Жн.25), если часть сидит на скелете.
    pub skin: Option<PartSkin>,
    /// Точки текстуры вершин тех же треугольников (только у части с текстурой или картой
    /// нормалей; если у сетки их нет — нули).
    pub uvs: Vec<[Vec2; 3]>,
    /// Вырез по прозрачности (Мк.1): точки, где прозрачность текстуры цвета ниже этого
    /// порога, не рисуются и не бросают тень (листья, трава, решётки). Порог уже поделён
    /// на прозрачность `baseColorFactor`. Ставится у `alphaMode` MASK (порог
    /// `alphaCutoff`) и BLEND, если текстура похожа на вырез ([`looks_cut`], порог 0,5),
    /// только если у материала есть текстура цвета. `None` — часть сплошная.
    pub cutout: Option<f32>,
    /// Карта нормалей (Мк.1, `normalTexture`): номер в [`Model::textures`]. Мелкий рельеф
    /// поверхности без лишних треугольников: нормаль точки наклоняется по картинке.
    pub normal_map: Option<usize>,
    /// Шероховатость (`roughnessFactor`, 0 — гладкая, 1 — матовая).
    pub rough: f32,
    /// Металличность (`metallicFactor`, 0 — не металл, 1 — металл).
    pub metal: f32,
    /// Свечение (`emissiveFactor`, умноженное на `KHR_materials_emissive_strength`),
    /// линейный цвет. Нули — не светится. С картинкой свечения — множитель её цвета.
    pub emissive: [f32; 3],
    /// Картинка шероховатости и металла (Мк.2, `metallicRoughnessTexture`, данные: зелёный
    /// — шероховатость, синий — металл): номер в [`Model::textures`]. Числа `rough` и
    /// `metal` умножаются на неё.
    pub mr_map: Option<usize>,
    /// Картинка свечения (Мк.2, `emissiveTexture`, цвет): номер в [`Model::textures`].
    pub emissive_map: Option<usize>,
    /// Наибольший блеск точки части (Мк.2): металл × (1 − шероховатость)², с картинкой
    /// шероховатости и металла — самый блестящий её пиксель. Ноль — части не нужны
    /// отражения.
    pub shine: f32,
    /// Стекло и полупрозрачность (Мк.3): часть рисуется не в кадр с глубиной, а отдельным
    /// проходом после освещения поверх того, что за ней. `None` — часть непрозрачная.
    pub glass: Option<Glass>,
}

/// Полупрозрачная часть модели (Мк.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// Покрытие (`alphaMode` BLEND): доля поверхности, которая вообще есть, — прозрачность
    /// `baseColorFactor`; с `by_texture` ещё умножается на прозрачность текстуры цвета.
    /// Без BLEND — 1.
    pub alpha: f32,
    /// Покрытие умножается на прозрачность текстуры цвета (BLEND с текстурой).
    pub by_texture: bool,
    /// Пропускание (`KHR_materials_transmission`): доля света, проходящая сквозь саму
    /// поверхность, окрашенная её цветом (стекло, бокалы). 0 — без пропускания.
    pub transmission: f32,
    /// Доля отражения при взгляде в лоб: ((ior − 1) / (ior + 1))², у стекла (ior 1,5)
    /// 0,04. К краю отражение растёт до 1 (Френель).
    pub f0: f32,
}

/// Доля отражения при взгляде в лоб у вещества с показателем преломления `ior` (Мк.3).
pub fn fresnel_f0(ior: f32) -> f32 {
    let ior = if ior.is_finite() && ior >= 1.0 {
        ior
    } else {
        1.5
    };
    let r = (ior - 1.0) / (ior + 1.0);
    r * r
}

/// Похожа ли прозрачность текстуры на вырез (Мк.3): у листьев и решёток точки почти все
/// либо прозрачные, либо сплошные, а у стекла и дыма полупрозрачных много. BLEND с такой
/// текстурой рисуется вырезом (у карточек листвы порядок наложения иначе путался бы).
pub fn looks_cut(t: &ModelTexture) -> bool {
    let (mut clear, mut half, mut all) = (0usize, 0usize, 0usize);
    for p in t.levels[0].chunks_exact(4) {
        all += 1;
        match p[3] {
            0..=12 => clear += 1,
            13..=242 => half += 1,
            _ => {}
        }
    }
    all > 0 && clear * 10 >= all && half * 4 <= all
}

/// Вся ли текстура сплошная (Мк.3): BLEND у такой (и без прозрачности числом) ничего не
/// просвечивает, часть рисуется непрозрачной — экспортёры ставят BLEND и зря.
fn opaque_texture(t: &ModelTexture) -> bool {
    t.levels[0].chunks_exact(4).all(|p| p[3] > 242)
}

/// Модель из файла: части по материалам.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub parts: Vec<ModelPart>,
    /// Текстуры цвета (на них ссылаются части по номеру).
    pub textures: Vec<Arc<ModelTexture>>,
    /// Скелет и анимации (Жн.25), если в файле есть сетка со `skin`.
    pub skeleton: Option<Arc<Skeleton>>,
    /// Упрощённые версии для дали (С.9п): части узлов с именем на `_LOD1`, `_LOD2`,
    /// `_LOD3` (как у Unreal и Unity), по порядку, без пустых. В [`Model::parts`] их нет.
    pub lods: Vec<Vec<ModelPart>>,
    /// Простые формы столкновений (С.9п): точки каждой сетки узла с именем на `UCX_`
    /// (как у Unreal) — у каждой своя выпуклая оболочка. В [`Model::parts`] их нет.
    pub hulls: Vec<Vec<Vec3>>,
    /// Что из материалов файла движок не взял (Мк.1), по одной строке на материал и
    /// причину: показывается на панели сцены рядом с моделью.
    pub notes: Vec<String>,
    /// Точки крепления (Фб.4): узлы с именем `SOCKET_<имя>` (как у Unreal) — место и
    /// поворот узла в осях модели, без масштаба. Деталь сцены с `on: (object: "<модель>",
    /// socket: "<имя>")` встаёт на такую точку так же, как на точку файла `.rshape`.
    pub sockets: std::collections::BTreeMap<String, crate::shape_model::Socket>,
}

/// Что делает узел файла (С.9п): видимая модель, её упрощённая версия номер `k` (1…3)
/// или форма столкновения. Узлы внутри узла с таким именем делают то же.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeRole {
    Main,
    Lod(usize),
    Hull,
}

/// Имя точки крепления по имени узла: `SOCKET_дверь` → `дверь` (приставка — любыми
/// буквами). `None` — узел не точка.
pub fn socket_name(name: &str) -> Option<&str> {
    let head = name.get(..7)?;
    (head.eq_ignore_ascii_case("SOCKET_") && name.len() > 7).then(|| &name[7..])
}

/// Точка крепления из мировой матрицы узла: место — сдвиг, поворот — без масштаба
/// (градусы вокруг X, Y, Z, порядок как у [`crate::shape3d::rotation`]).
fn socket_of(world: Mat4) -> crate::shape_model::Socket {
    let (_, rotation, at) = world.to_scale_rotation_translation();
    let (z, y, x) = rotation.normalize().to_euler(glam::EulerRot::ZYX);
    let deg = |a: f32| {
        let d = a.to_degrees();
        if d.abs() < 1e-3 { 0.0 } else { d }
    };
    crate::shape_model::Socket {
        at: at.to_array(),
        turn: [deg(x), deg(y), deg(z)],
    }
}

/// Только точки крепления файла glTF (без треугольников и буферов): так сцена узнаёт,
/// куда ставить детали, не читая модель целиком. `scale` и `z_up` — как у
/// [`from_bytes_turned`].
pub fn sockets_from_bytes(
    data: &[u8],
    scale: f32,
    z_up: bool,
) -> Result<std::collections::BTreeMap<String, crate::shape_model::Socket>, String> {
    let gltf = gltf::Gltf::from_slice(data).map_err(|e| format!("не glTF: {e}"))?;
    let scene = gltf
        .document
        .default_scene()
        .or_else(|| gltf.document.scenes().next())
        .ok_or("в файле нет сцены")?;
    let mut out = std::collections::BTreeMap::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene
        .nodes()
        .map(|n| (n, root_matrix(scale, z_up)))
        .collect();
    while let Some((node, parent)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|c| (c, world)));
        if let Some(name) = node.name().and_then(socket_name) {
            out.insert(name.to_owned(), socket_of(world));
        }
    }
    Ok(out)
}

/// Размер и поворот всей модели: Z файла — наш Y (поворот на четверть круга вокруг X).
fn root_matrix(scale: f32, z_up: bool) -> Mat4 {
    if z_up {
        Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
    } else {
        Mat4::from_scale(Vec3::splat(scale))
    }
}

/// Сколько упрощённых версий модели читается.
pub const MAX_LODS: usize = 3;

impl NodeRole {
    /// Роль по имени узла; `None` — имя ничего не говорит (роль как у родителя).
    pub fn of(name: &str) -> Option<Self> {
        let upper = name.to_uppercase();
        // Точка крепления — не роль поддерева (её читает `socket_name`).
        if upper.starts_with("SOCKET_") {
            return None;
        }
        if upper.starts_with("UCX_") {
            return Some(Self::Hull);
        }
        let (_, tail) = upper.rsplit_once("_LOD")?;
        match tail.parse::<usize>().ok()? {
            0 => Some(Self::Main),
            k if k <= MAX_LODS => Some(Self::Lod(k)),
            _ => None,
        }
    }
}

/// Кости одной вершины: до четырёх номеров костей скелета и их веса (сумма 1). Номер
/// [`NO_BONE`] — вершина ни к чему не привязана, стоит, как в [`ModelPart::triangles`].
pub type Influence = ([u16; 4], [f32; 4]);

/// Номер кости «нет кости» у треугольников без скелета в части со скелетом.
pub const NO_BONE: u16 = u16::MAX;

/// Привязка части к скелету (Жн.25): вершины в позе привязки (как в файле) и кости
/// каждой вершины, по треугольникам, как [`ModelPart::triangles`].
#[derive(Clone, Debug, PartialEq)]
pub struct PartSkin {
    pub bind: Vec<[Vec3; 3]>,
    /// Нормали в позе привязки; пусто — у части нет нормалей.
    pub bind_normals: Vec<[Vec3; 3]>,
    pub influence: Vec<[Influence; 3]>,
}

/// Скелет модели (Жн.25): узлы файла в покое, кости (узел и обратная матрица привязки)
/// и анимации.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    nodes: Vec<RestNode>,
    joints: Vec<(usize, Mat4)>,
    /// Размер и поворот модели (масштаб сцены, `up: z`): после костей.
    root: Mat4,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq)]
struct RestNode {
    parent: Option<usize>,
    t: Vec3,
    r: Quat,
    s: Vec3,
}

/// Анимация файла: имя, длина (с) и дорожки узлов.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub length: f32,
    tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TrackPath {
    Move,
    Turn,
    Size,
}

#[derive(Clone, Debug, PartialEq)]
struct Track {
    node: usize,
    path: TrackPath,
    times: Vec<f32>,
    values: Vec<Vec4>,
    step: bool,
}

impl Track {
    /// Значение дорожки в момент `t` (секунды от начала, внутри анимации).
    fn at(&self, t: f32) -> Vec4 {
        let n = self.times.len().min(self.values.len());
        if n == 0 {
            return Vec4::ZERO;
        }
        let k = self.times[..n].partition_point(|x| *x <= t);
        if k == 0 {
            return self.values[0];
        }
        if k >= n {
            return self.values[n - 1];
        }
        let (a, b) = (self.values[k - 1], self.values[k]);
        if self.step {
            return a;
        }
        let span = self.times[k] - self.times[k - 1];
        let f = if span > 0.0 {
            (t - self.times[k - 1]) / span
        } else {
            0.0
        };
        match self.path {
            TrackPath::Turn => {
                let q = Quat::from_vec4(a).slerp(Quat::from_vec4(b), f);
                Vec4::from(q)
            }
            _ => a.lerp(b, f),
        }
    }
}

impl Skeleton {
    /// Номер анимации по имени.
    pub fn clip(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|c| c.name == name)
    }

    /// Матрицы костей в момент `time` анимации `clip` (по кругу; `None` — поза покоя):
    /// вершина привязки, умноженная на матрицу своей кости, встаёт в позу в
    /// координатах модели.
    pub fn matrices(&self, clip: Option<usize>, time: f32) -> Vec<Mat4> {
        let local = self.locals(clip, time);
        self.bones_of(&local)
    }

    /// Переход между анимациями (Жн.25): поза `from` (анимация и её момент) с весом
    /// `fade` и поза `to` с весом `1 − fade` — узлы смешиваются по сдвигу, повороту и
    /// размеру, поэтому руки не проходят сквозь тело, как при смешивании вершин.
    pub fn blended(
        &self,
        from: (Option<usize>, f32),
        to: (Option<usize>, f32),
        fade: f32,
    ) -> Vec<Mat4> {
        let a = self.locals(from.0, from.1);
        let b = self.locals(to.0, to.1);
        let k = 1.0 - fade.clamp(0.0, 1.0);
        let local: Vec<(Vec3, Quat, Vec3)> = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a.0.lerp(b.0, k), a.1.slerp(b.1, k), a.2.lerp(b.2, k)))
            .collect();
        self.bones_of(&local)
    }

    /// Сдвиг, поворот и размер каждого узла в момент `time` анимации `clip`.
    fn locals(&self, clip: Option<usize>, time: f32) -> Vec<(Vec3, Quat, Vec3)> {
        let mut local: Vec<(Vec3, Quat, Vec3)> =
            self.nodes.iter().map(|n| (n.t, n.r, n.s)).collect();
        if let Some(c) = clip.and_then(|c| self.clips.get(c)) {
            let t = if c.length > 0.0 {
                time.rem_euclid(c.length)
            } else {
                0.0
            };
            for track in &c.tracks {
                let Some(l) = local.get_mut(track.node) else {
                    continue;
                };
                let v = track.at(t);
                match track.path {
                    TrackPath::Move => l.0 = v.truncate(),
                    TrackPath::Turn => l.1 = Quat::from_vec4(v).normalize(),
                    TrackPath::Size => l.2 = v.truncate(),
                }
            }
        }
        local
    }

    /// Матрицы костей по сдвигам, поворотам и размерам узлов.
    fn bones_of(&self, local: &[(Vec3, Quat, Vec3)]) -> Vec<Mat4> {
        let mut global: Vec<Option<Mat4>> = vec![None; self.nodes.len()];
        fn get(
            i: usize,
            nodes: &[RestNode],
            local: &[(Vec3, Quat, Vec3)],
            global: &mut [Option<Mat4>],
        ) -> Mat4 {
            if let Some(m) = global[i] {
                return m;
            }
            let (t, r, s) = local[i];
            let own = Mat4::from_scale_rotation_translation(s, r, t);
            let m = match nodes[i].parent {
                Some(p) => get(p, nodes, local, global) * own,
                None => own,
            };
            global[i] = Some(m);
            m
        }
        self.joints
            .iter()
            .map(|(node, inverse)| {
                self.root * get(*node, &self.nodes, local, &mut global) * *inverse
            })
            .collect()
    }
}

/// Треугольники и нормали части `part` в позе с матрицами костей `matrices`
/// ([`Skeleton::matrices`]). Часть без скелета — как есть.
pub fn pose_part(part: &ModelPart, matrices: &[Mat4]) -> (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>) {
    let Some(skin) = &part.skin else {
        return (part.triangles.clone(), part.normals.clone());
    };
    let blend = |inf: &Influence| -> Option<Mat4> {
        if inf.0[0] == NO_BONE {
            return None;
        }
        let mut m = Mat4::ZERO;
        for k in 0..4 {
            if inf.1[k] > 0.0
                && let Some(j) = matrices.get(inf.0[k] as usize)
            {
                m += *j * inf.1[k];
            }
        }
        Some(m)
    };
    let mut tris = Vec::with_capacity(skin.bind.len());
    let mut normals = Vec::with_capacity(part.normals.len());
    for (k, t) in skin.bind.iter().enumerate() {
        let inf = &skin.influence[k];
        let mats = [blend(&inf[0]), blend(&inf[1]), blend(&inf[2])];
        let mut out = part.triangles[k];
        for v in 0..3 {
            if let Some(m) = mats[v] {
                out[v] = m.transform_point3(t[v]);
            }
        }
        tris.push(out);
        if let Some(rest) = part.normals.get(k) {
            let mut nn = *rest;
            if let Some(n) = skin.bind_normals.get(k) {
                for v in 0..3 {
                    if let Some(m) = mats[v] {
                        nn[v] = m.transform_vector3(n[v]).normalize_or_zero();
                    }
                }
            }
            normals.push(nn);
        }
    }
    (tris, normals)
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
    /// Числа картинки — не цвет, а данные (карта нормалей, Мк.1): читаются и уменьшаются
    /// как есть, без перевода из sRGB.
    pub linear: bool,
    /// Порог выреза (Мк.1), под который подогнана прозрачность уменьшенных уровней
    /// ([`keep_coverage`]): вдали листва не редеет.
    pub coverage: Option<f32>,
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

/// Внешние файлы модели: буферы `.bin` и картинки рядом с `.gltf` (у `.glb` обычно
/// нет ни одного). Хранилище следит за ними: поменялась картинка — модель устарела.
/// Файл, который не разбирается, внешних файлов не даёт (ошибку покажет чтение).
pub fn external_files(data: &[u8], dir: Option<&Path>) -> Vec<std::path::PathBuf> {
    let Ok(gltf) = gltf::Gltf::from_slice(data) else {
        return Vec::new();
    };
    let dir = dir.unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for buffer in gltf.document.buffers() {
        if let gltf::buffer::Source::Uri(uri) = buffer.source()
            && !uri.starts_with("data:")
        {
            out.push(dir.join(uri));
        }
    }
    for image in gltf.document.images() {
        if let gltf::image::Source::Uri { uri, .. } = image.source()
            && !uri.starts_with("data:")
        {
            out.push(dir.join(uri));
        }
    }
    out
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
    let root = root_matrix(scale, z_up);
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
    let mut notes: Vec<String> = Vec::new();
    let scene = gltf
        .document
        .default_scene()
        .or_else(|| gltf.document.scenes().next())
        .ok_or("в файле нет сцены")?;
    // Скелет: первый `skin` файла (сетки с другим скелетом стоят в позе покоя).
    let skeleton = read_skeleton(&gltf.document, &buffers, root);
    let rest = skeleton
        .as_ref()
        .map(|s| s.matrices(None, 0.0))
        .unwrap_or_default();
    // Части по номеру материала (None — материал по умолчанию), в порядке появления.
    let mut main_parts: Vec<(Option<usize>, ModelPart)> = Vec::new();
    let mut lod_parts: [Vec<(Option<usize>, ModelPart)>; MAX_LODS] = Default::default();
    let mut hulls: Vec<Vec<Vec3>> = Vec::new();
    let mut sockets = std::collections::BTreeMap::new();
    let role_of =
        |n: &gltf::Node, parent: NodeRole| n.name().and_then(NodeRole::of).unwrap_or(parent);
    let mut stack: Vec<(gltf::Node, Mat4, NodeRole)> = scene
        .nodes()
        .map(|n| {
            let role = role_of(&n, NodeRole::Main);
            (n, root, role)
        })
        .collect();
    while let Some((node, parent, role)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|c| {
            let r = role_of(&c, role);
            (c, world, r)
        }));
        if let Some(name) = node.name().and_then(socket_name) {
            sockets.insert(name.to_owned(), socket_of(world));
        }
        let Some(mesh) = node.mesh() else { continue };
        if role == NodeRole::Hull {
            // Форма столкновения: только точки (оболочку строит физика).
            let mut points = Vec::new();
            for primitive in mesh.primitives() {
                let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
                if let Some(p) = reader.read_positions() {
                    points.extend(p.map(|p| world.transform_point3(Vec3::from(p))));
                }
            }
            if points.len() >= 4 {
                hulls.push(points);
            }
            continue;
        }
        let parts = match role {
            NodeRole::Lod(k) => &mut lod_parts[k - 1],
            _ => &mut main_parts,
        };
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let raw: Vec<Vec3> = positions.map(Vec3::from).collect();
            // Сетка на скелете (Жн.25): вершины в позе покоя — через кости, а в
            // привязке они остаются как в файле (узел сетки со скелетом не двигает).
            let skinned = node.skin().is_some() && skeleton.is_some();
            let influence: Option<Vec<Influence>> = if skinned {
                let joints: Vec<[u16; 4]> = reader
                    .read_joints(0)
                    .map(|j| j.into_u16().collect())
                    .unwrap_or_default();
                let weights: Vec<[f32; 4]> = reader
                    .read_weights(0)
                    .map(|w| w.into_f32().collect())
                    .unwrap_or_default();
                Some(
                    (0..raw.len())
                        .map(|i| {
                            let j = joints.get(i).copied().unwrap_or([0; 4]);
                            let mut w = weights.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]);
                            let sum: f32 = w.iter().sum();
                            if sum > 0.0 {
                                w = w.map(|x| x / sum);
                            }
                            (j, w)
                        })
                        .collect(),
                )
            } else {
                None
            };
            let pose = |p: Vec3, inf: &Influence| -> Vec3 {
                let mut out = Vec3::ZERO;
                for k in 0..4 {
                    if let Some(m) = rest.get(inf.0[k] as usize) {
                        out += m.transform_point3(p) * inf.1[k];
                    }
                }
                out
            };
            let points: Vec<Vec3> = match &influence {
                Some(inf) => raw.iter().zip(inf).map(|(p, i)| pose(*p, i)).collect(),
                None => raw.iter().map(|p| world.transform_point3(*p)).collect(),
            };
            // Нормали поворачиваются обратной транспонированной матрицей: так они остаются
            // перпендикулярны граням и при неравном масштабе по осям.
            let normal_matrix = world.inverse().transpose();
            let raw_normals: Option<Vec<Vec3>> =
                reader.read_normals().map(|n| n.map(Vec3::from).collect());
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
                    let part = read_material(&material, &mut textures, &mut notes, &buffers, dir)?;
                    parts.push((key, part));
                    parts.len() - 1
                }
            };
            let part = &mut parts[at].1;
            // Точки текстуры — из того набора, на который ссылается текстура цвета (или
            // карта нормалей, если текстуры цвета нет).
            let maps = part.texture.is_some()
                || part.normal_map.is_some()
                || part.mr_map.is_some()
                || part.emissive_map.is_some();
            let uvs: Option<Vec<Vec2>> = maps.then(|| uv_set(&material)).and_then(|set| {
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
            // Зеркальный узел (отрицательный масштаб) выворачивает грани: обход вершин
            // меняется, иначе лицевая сторона окажется изнанкой.
            let mirrored = |i: u32| match &influence {
                Some(inf) => inf
                    .get(i as usize)
                    .and_then(|(j, _)| rest.get(j[0] as usize))
                    .is_some_and(|m| m.determinant() < 0.0),
                None => world.determinant() < 0.0,
            };
            for t in indices.chunks_exact(3) {
                let i = if mirrored(t[0]) {
                    [t[0], t[2], t[1]]
                } else {
                    [t[0], t[1], t[2]]
                };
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
                // Привязка к костям: у части со скелетом — у каждого треугольника.
                if influence.is_some() || part.skin.is_some() {
                    let done = part.triangles.len();
                    let skin = part.skin.get_or_insert_with(|| PartSkin {
                        bind: part.triangles.clone(),
                        bind_normals: Vec::new(),
                        influence: vec![[([NO_BONE; 4], [0.0; 4]); 3]; done],
                    });
                    match &influence {
                        Some(inf) => {
                            skin.bind.push(i.map(|i| raw[i as usize]));
                            skin.influence.push(i.map(|i| inf[i as usize]));
                        }
                        None => {
                            skin.bind.push(t);
                            skin.influence.push([([NO_BONE; 4], [0.0; 4]); 3]);
                        }
                    }
                    if let Some(rn) = &raw_normals {
                        if skin.bind_normals.len() < done {
                            let fill = part.normals[skin.bind_normals.len()..done].to_vec();
                            skin.bind_normals.extend(fill);
                        }
                        let get = |i: u32| rn.get(i as usize).copied().unwrap_or(Vec3::Y);
                        skin.bind_normals.push(if influence.is_some() {
                            [get(i[0]), get(i[1]), get(i[2])]
                        } else {
                            part.normals.last().copied().unwrap_or([Vec3::Y; 3])
                        });
                    }
                }
                if maps {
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
    let clean = |parts: Vec<(Option<usize>, ModelPart)>| -> Vec<ModelPart> {
        parts
            .into_iter()
            .map(|(_, p)| p)
            .filter(|p| !p.triangles.is_empty())
            .collect()
    };
    let parts = clean(main_parts);
    // У упрощённых версий те же материалы: запись о каждом — один раз.
    let mut seen = std::collections::HashSet::new();
    notes.retain(|n| seen.insert(n.clone()));
    if parts.is_empty() {
        return Err("в файле нет треугольников".into());
    }
    Ok(Model {
        parts,
        textures,
        skeleton: skeleton.map(Arc::new),
        lods: lod_parts
            .into_iter()
            .map(clean)
            .filter(|l| !l.is_empty())
            .collect(),
        hulls,
        notes,
        sockets,
    })
}

/// Скелет первого `skin` файла и все анимации (Жн.25). `root` — размер и поворот
/// модели. Нет `skin` — `None`.
fn read_skeleton(doc: &gltf::Document, buffers: &[Vec<u8>], root: Mat4) -> Option<Skeleton> {
    let skin = doc.skins().next()?;
    let mut nodes: Vec<RestNode> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            RestNode {
                parent: None,
                t: Vec3::from(t),
                r: Quat::from_array(r),
                s: Vec3::from(s),
            }
        })
        .collect();
    for n in doc.nodes() {
        for c in n.children() {
            nodes[c.index()].parent = Some(n.index());
        }
    }
    let reader = skin.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
    let inverse: Vec<Mat4> = reader
        .read_inverse_bind_matrices()
        .map(|m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect())
        .unwrap_or_default();
    let joints = skin
        .joints()
        .enumerate()
        .map(|(k, j)| (j.index(), inverse.get(k).copied().unwrap_or(Mat4::IDENTITY)))
        .collect();
    let mut clips = Vec::new();
    for (k, a) in doc.animations().enumerate() {
        let mut tracks = Vec::new();
        let mut length = 0.0f32;
        for ch in a.channels() {
            let r = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(times) = r.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = times.collect();
            let cubic = ch.sampler().interpolation() == gltf::animation::Interpolation::CubicSpline;
            let (path, mut values): (TrackPath, Vec<Vec4>) = match r.read_outputs() {
                Some(gltf::animation::util::ReadOutputs::Translations(v)) => (
                    TrackPath::Move,
                    v.map(|v| Vec3::from(v).extend(0.0)).collect(),
                ),
                Some(gltf::animation::util::ReadOutputs::Scales(v)) => (
                    TrackPath::Size,
                    v.map(|v| Vec3::from(v).extend(0.0)).collect(),
                ),
                Some(gltf::animation::util::ReadOutputs::Rotations(v)) => {
                    (TrackPath::Turn, v.into_f32().map(Vec4::from).collect())
                }
                _ => continue,
            };
            // Кубические дорожки: у каждого ключа касательные до и после — берём само
            // значение (середину тройки), между ключами — прямая.
            if cubic {
                values = values.chunks_exact(3).map(|c| c[1]).collect();
            }
            length = length.max(times.last().copied().unwrap_or(0.0));
            tracks.push(Track {
                node: ch.target().node().index(),
                path,
                times,
                values,
                step: ch.sampler().interpolation() == gltf::animation::Interpolation::Step,
            });
        }
        clips.push(Clip {
            name: a
                .name()
                .map_or_else(|| format!("анимация {}", k + 1), str::to_owned),
            length,
            tracks,
        });
    }
    Some(Skeleton {
        nodes,
        joints,
        root,
        clips,
    })
}

/// Читает картинку `image` (PNG или JPEG: из двоичного раздела `.glb` или файлом рядом с
/// моделью) и считает её уровни уменьшения.
/// Имя материала для частей и записей.
fn material_name(material: &gltf::Material) -> String {
    material.name().map_or_else(
        || match material.index() {
            Some(i) => format!("материал {}", i + 1),
            None => "без материала".into(),
        },
        str::to_owned,
    )
}

/// Номер набора точек текстуры материала: у текстуры цвета, иначе у карты нормалей, у
/// картинки шероховатости и металла, у картинки свечения (набор у части один).
fn uv_set(material: &gltf::Material) -> u32 {
    let pbr = material.pbr_metallic_roughness();
    pbr.base_color_texture()
        .map(|i| i.tex_coord())
        .or_else(|| material.normal_texture().map(|n| n.tex_coord()))
        .or_else(|| pbr.metallic_roughness_texture().map(|i| i.tex_coord()))
        .or_else(|| material.emissive_texture().map(|i| i.tex_coord()))
        .unwrap_or(0)
}

/// Номер картинки `image` в списке текстур модели: одна картинка читается один раз
/// (цвет и данные — отдельно, Мк.1).
fn texture_index(
    image: &gltf::Image,
    linear: bool,
    textures: &mut Vec<Arc<ModelTexture>>,
    buffers: &[Vec<u8>],
    dir: Option<&Path>,
) -> Result<usize, String> {
    if let Some(at) = textures
        .iter()
        .position(|t| t.image == image.index() && t.linear == linear)
    {
        return Ok(at);
    }
    let t = read_texture(image, buffers, dir, linear)?;
    textures.push(Arc::new(t));
    Ok(textures.len() - 1)
}

/// Пустая часть материала `material` файла: цвет, текстуры, вырез, рельеф, шероховатость,
/// металл и свечение (Мк.1). Чего движок не берёт — строкой в `notes`.
fn read_material(
    material: &gltf::Material,
    textures: &mut Vec<Arc<ModelTexture>>,
    notes: &mut Vec<String>,
    buffers: &[Vec<u8>],
    dir: Option<&Path>,
) -> Result<ModelPart, String> {
    let name = material_name(material);
    let pbr = material.pbr_metallic_roughness();
    let c = pbr.base_color_factor();
    let texture = match pbr.base_color_texture() {
        Some(info) => Some(texture_index(
            &info.texture().source(),
            false,
            textures,
            buffers,
            dir,
        )?),
        None => None,
    };
    // BLEND: с текстурой, похожей на вырез (листья), — вырезом по половине прозрачности,
    // иначе полупрозрачностью (Мк.3).
    let blend = material.alpha_mode() == gltf::material::AlphaMode::Blend;
    let blend_cut = blend && texture.is_some_and(|t| looks_cut(&textures[t]));
    let threshold = match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => None,
        gltf::material::AlphaMode::Mask => Some(material.alpha_cutoff().unwrap_or(0.5)),
        gltf::material::AlphaMode::Blend => blend_cut.then_some(0.5),
    };
    let transmission = material
        .transmission()
        .map_or(0.0, |t| t.transmission_factor().clamp(0.0, 1.0));
    if material
        .transmission()
        .is_some_and(|t| t.transmission_texture().is_some())
    {
        notes.push(format!(
            "материал «{name}»: картинка пропускания не читается, пропускание — числом"
        ));
    }
    let see_through = blend
        && !blend_cut
        && !(c[3] >= 0.99 && texture.is_none_or(|t| opaque_texture(&textures[t])));
    let glass = (see_through || transmission > 0.0).then(|| Glass {
        alpha: if see_through { c[3] } else { 1.0 },
        by_texture: see_through && texture.is_some(),
        transmission,
        f0: fresnel_f0(material.ior().unwrap_or(1.5)),
    });
    let cutout = match (threshold, texture) {
        (Some(cut), Some(t)) => {
            let cut = cutout_threshold(cut, c[3]);
            // Уменьшенные уровни — под порог: вдали вырез не редеет.
            let tex = Arc::make_mut(&mut textures[t]);
            if tex.coverage.is_none() {
                keep_coverage(tex, cut);
            }
            Some(cut)
        }
        (Some(_), None) => {
            notes.push(format!(
                "материал «{name}»: прозрачность без текстуры цвета не вырезается, часть сплошная"
            ));
            None
        }
        (None, _) => None,
    };
    let normal_map = match material.normal_texture() {
        Some(n) => Some(texture_index(
            &n.texture().source(),
            true,
            textures,
            buffers,
            dir,
        )?),
        None => None,
    };
    let rough = pbr.roughness_factor().clamp(0.0, 1.0);
    let metal = pbr.metallic_factor().clamp(0.0, 1.0);
    let mr_map = match pbr.metallic_roughness_texture() {
        Some(info) => Some(texture_index(
            &info.texture().source(),
            true,
            textures,
            buffers,
            dir,
        )?),
        None => None,
    };
    let shine = match mr_map {
        Some(t) => most_shine(&textures[t], rough, metal),
        None => shine_of(rough, metal),
    };
    let mut emissive = material.emissive_factor();
    // Сила свечения (KHR_materials_emissive_strength): свечение ярче 1.
    if let Some(k) = material.emissive_strength() {
        emissive = emissive.map(|e| e * k);
    }
    let emissive_map = match material.emissive_texture() {
        Some(info) if emissive.iter().any(|e| *e > 0.0) => Some(texture_index(
            &info.texture().source(),
            false,
            textures,
            buffers,
            dir,
        )?),
        _ => None,
    };
    Ok(ModelPart {
        material: name,
        color: [c[0], c[1], c[2]],
        texture,
        triangles: Vec::new(),
        normals: Vec::new(),
        skin: None,
        uvs: Vec::new(),
        cutout,
        normal_map,
        rough,
        metal,
        emissive,
        mr_map,
        emissive_map,
        shine,
        glass,
    })
}

/// Блеск точки (Мк.2): доля отражения гладкого металла, металл × (1 − шероховатость)².
/// Матовое и неметалл почти не отражают, а проход отражений стоит времени кадра.
pub fn shine_of(rough: f32, metal: f32) -> f32 {
    let smooth = 1.0 - rough.clamp(0.0, 1.0);
    metal.clamp(0.0, 1.0) * smooth * smooth
}

/// Самый большой блеск точки картинки шероховатости и металла `t` (зелёный — шероховатость,
/// синий — металл) с множителями `rough` и `metal` материала.
fn most_shine(t: &ModelTexture, rough: f32, metal: f32) -> f32 {
    t.levels[0]
        .chunks_exact(4)
        .map(|p| {
            shine_of(
                rough * f32::from(p[1]) / 255.0,
                metal * f32::from(p[2]) / 255.0,
            )
        })
        .fold(0.0, f32::max)
}

/// Порог выреза для прозрачности текстуры (Мк.1): точка видна, если прозрачность
/// материала `factor` × прозрачность текстуры не ниже `cutoff`. Совсем прозрачный
/// материал — порог больше 1: не видно ничего.
pub fn cutout_threshold(cutoff: f32, factor: f32) -> f32 {
    if factor <= 0.0 {
        return 2.0;
    }
    (cutoff / factor).max(0.0)
}

/// Доля точек уровня, видимых при пороге `cut` (прозрачность — 4-й байт).
fn coverage_of(level: &[u8], cut: f32, scale: f32) -> f32 {
    let n = level.len() / 4;
    if n == 0 {
        return 0.0;
    }
    let seen = level
        .chunks_exact(4)
        .filter(|p| (f32::from(p[3]) / 255.0 * scale).min(1.0) >= cut)
        .count();
    seen as f32 / n as f32
}

/// Подгоняет прозрачность уменьшенных уровней текстуры под порог выреза `cut` (Мк.1,
/// как «alpha to coverage mip» у Кастаньо): у каждого уровня прозрачность умножается
/// на такое число, чтобы видимая доля точек была как у полного размера. Без этого
/// усреднение смешивает листья с дырами между ними, прозрачность падает ниже порога, и
/// дерево вдали лысеет.
pub fn keep_coverage(texture: &mut ModelTexture, cut: f32) {
    texture.coverage = Some(cut);
    if !(cut > 0.0 && cut <= 1.0) {
        return;
    }
    let target = coverage_of(&texture.levels[0], cut, 1.0);
    for level in texture.levels.iter_mut().skip(1) {
        // Видимая доля растёт с множителем: ищем его делением пополам.
        let (mut lo, mut hi) = (0.0f32, 1.0 / cut.max(1.0 / 255.0) * 4.0);
        for _ in 0..20 {
            let mid = 0.5 * (lo + hi);
            if coverage_of(level, cut, mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let k = hi;
        for p in level.chunks_exact_mut(4) {
            p[3] = (f32::from(p[3]) * k).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn read_texture(
    image: &gltf::Image,
    buffers: &[Vec<u8>],
    dir: Option<&Path>,
    linear: bool,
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
        let half = halve(&picture, w, h, linear);
        picture = image::RgbaImage::from_raw((w / 2).max(1), (h / 2).max(1), half)
            .expect("размер уменьшенной картинки");
    }
    let (width, height) = (picture.width(), picture.height());
    let mut levels = vec![picture.into_raw()];
    let (mut w, mut h) = (width, height);
    while w > 1 || h > 1 {
        let next = halve(levels.last().expect("есть уровень"), w, h, linear);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        levels.push(next);
    }
    Ok(ModelTexture {
        image: image.index(),
        width,
        height,
        levels,
        linear,
        coverage: None,
    })
}

/// Картинка RGBA (sRGB) `w`×`h`, уменьшенная вдвое (по стороне 1 — не меньше 1): каждая
/// точка — среднее квадрата 2×2 (или пары у стороны 1). Цвет усредняется в линейном виде,
/// иначе уменьшенная картинка темнеет. `linear` — числа картинки не цвет (карта нормалей):
/// усредняются как есть.
pub(crate) fn halve(pixels: &[u8], w: u32, h: u32, linear: bool) -> Vec<u8> {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let to_linear = |c: u8| {
        let c = f32::from(c) / 255.0;
        if linear {
            c
        } else if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let to_srgb = |c: f32| {
        let c = if linear {
            c
        } else if c <= 0.003_130_8 {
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
    // Каждая вершина входит в несколько треугольников: проверяется один раз
    // (у гладкой сферы так в шесть раз меньше работы).
    let mut seen = std::collections::HashSet::new();
    let points: Vec<Vec3> = triangles
        .iter()
        .flatten()
        .filter(|v| seen.insert(v.to_array().map(f32::to_bits)))
        .copied()
        .collect();
    triangles.iter().all(|t| {
        let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        if n == Vec3::ZERO {
            return true;
        }
        if n.dot(t[0] - center) < 0.0 {
            n = -n;
        }
        points.iter().all(|v| n.dot(*v - t[0]) <= eps)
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

    /// Фб.4: пустые узлы `SOCKET_<имя>` — точки крепления модели (место и поворот без
    /// масштаба, вместе с родителем); роль поддерева они не меняют.
    #[test]
    fn socket_nodes_become_sockets() {
        assert_eq!(socket_name("SOCKET_верх"), Some("верх"));
        assert_eq!(socket_name("socket_бок"), Some("бок"));
        assert_eq!(socket_name("SOCKET_"), None);
        assert_eq!(socket_name("ящик"), None);
        assert_eq!(NodeRole::of("SOCKET_x_LOD1"), None);
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models/ящик-с-точками.glb");
        let data = std::fs::read(&path).unwrap();
        let model = from_bytes(&data, path.parent(), 2.0).unwrap();
        let only = sockets_from_bytes(&data, 2.0, false).unwrap();
        assert_eq!(model.sockets, only);
        // Узел ящика стоит на 0,35 м, точка «верх» — ещё на 0,35 выше; размер ×2.
        let top = model.sockets["верх"];
        assert!(
            (Vec3::from(top.at) - Vec3::new(0.0, 1.4, 0.0)).length() < 1e-4,
            "{top:?}"
        );
        assert_eq!(top.turn, [0.0; 3]);
        let side = model.sockets["бок"];
        assert!((side.turn[1] - 90.0).abs() < 1e-3, "{side:?}");
        // Поставленный модели «на ноги» (Z вверх) — точки поворачиваются вместе с ней.
        let up = sockets_from_bytes(&data, 1.0, true).unwrap();
        assert!((Vec3::from(up["верх"].at) - Vec3::new(0.0, 0.0, -0.7)).length() < 1e-4);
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

    /// Жн.25: «Страж» демо — коробки на скелете. В покое нога стоит как в файле, в
    /// середине шага (`Walk`, четверть круга) левая нога качнулась вперёд, правая назад,
    /// а в `Wave` правая рука поднята выше головы.
    #[test]
    fn skinned_model_poses_its_bones() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/modeli/strazh.glb"
        ));
        let m = load(path, 1.0).unwrap();
        let sk = m.skeleton.as_ref().expect("скелет");
        let names: Vec<&str> = sk.clips.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Idle", "Walk", "Wave", "Jump", "Climb", "Strike"]);
        assert!((sk.clips[1].length - 1.0).abs() < 1e-5);
        let lowest = |tris: &[[Vec3; 3]], x: std::ops::Range<f32>| {
            tris.iter()
                .flatten()
                .filter(|v| x.contains(&v.x))
                .min_by(|a, b| a.y.total_cmp(&b.y))
                .copied()
                .unwrap()
        };
        let legs = m.parts.iter().find(|p| p.material == "shtany").unwrap();
        // Покой: низ левой ноги на земле, прямо под бедром.
        let rest = lowest(&legs.triangles, 0.0..0.3);
        assert!(rest.y.abs() < 1e-4 && rest.z.abs() < 0.08, "{rest}");
        let (posed, normals) = pose_part(legs, &sk.matrices(sk.clip("Walk"), 0.25));
        assert_eq!(normals.len(), posed.len());
        let left = lowest(&posed, 0.0..0.3);
        let right = lowest(&posed, -0.3..0.0);
        assert!(left.z < -0.2 && right.z > 0.2, "{left} {right}");
        // Круг: через длину анимации — та же поза.
        let again = pose_part(legs, &sk.matrices(sk.clip("Walk"), 1.25)).0;
        assert!((lowest(&again, 0.0..0.3) - left).length() < 1e-4);
        let coat = m.parts.iter().find(|p| p.material == "odezhda").unwrap();
        let (waved, _) = pose_part(coat, &sk.matrices(sk.clip("Wave"), 0.0));
        let top = waved
            .iter()
            .flatten()
            .filter(|v| v.x < -0.25)
            .map(|v| v.y)
            .fold(f32::MIN, f32::max);
        assert!(top > 1.8, "рука поднята: {top}");
        // Переход: вес 1 — прошлая поза, 0 — новая, середина — между ними.
        let (walk, wave) = ((sk.clip("Walk"), 0.25), (sk.clip("Wave"), 0.0));
        let near = |a: &[Mat4], b: &[Mat4]| a.iter().zip(b).all(|(a, b)| a.abs_diff_eq(*b, 1e-4));
        assert!(near(
            &sk.blended(walk, wave, 1.0),
            &sk.matrices(walk.0, walk.1)
        ));
        assert!(near(
            &sk.blended(walk, wave, 0.0),
            &sk.matrices(wave.0, wave.1)
        ));
        let half = sk.blended(walk, wave, 0.5);
        assert!(!near(&half, &sk.matrices(walk.0, walk.1)));
        assert!(!near(&half, &sk.matrices(wave.0, wave.1)));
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
    fn foliage_reads_cutout_relief_metal_and_glow() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models/foliage.glb"
        ));
        let m = load(path, 1.0).unwrap();
        assert!(m.notes.is_empty(), "{:?}", m.notes);
        let part = |name: &str| m.parts.iter().find(|p| p.material == name).unwrap();
        // Листья: вырез по половине прозрачности, текстура цвета (sRGB).
        let leaves = part("листья");
        assert_eq!(leaves.cutout, Some(0.5));
        let t = &m.textures[leaves.texture.unwrap()];
        assert!(!t.linear);
        assert_eq!(t.coverage, Some(0.5));
        assert_eq!(leaves.uvs.len(), leaves.triangles.len());
        // Вдали листва не редеет: видимая доля уровня 16×16 — как у полного размера.
        let full = coverage_of(&t.levels[0], 0.5, 1.0);
        let far = coverage_of(&t.levels[3], 0.5, 1.0);
        assert!(full > 0.2 && full < 0.8, "{full}");
        assert!((far - full).abs() < 0.05, "{full} {far}");
        // Кладка: карта нормалей читается как данные, точки текстуры есть.
        let wall = part("кладка");
        let n = &m.textures[wall.normal_map.unwrap()];
        assert!(n.linear);
        assert_eq!(wall.cutout, None);
        assert_eq!(wall.uvs.len(), wall.triangles.len());
        // Середина плоского кирпича — «прямо» (128, 128, 255).
        let px = &n.levels[0][((8 * 128) + 16) * 4..((8 * 128) + 16) * 4 + 3];
        assert!(
            px[0].abs_diff(128) <= 2 && px[1].abs_diff(128) <= 2 && px[2] > 250,
            "{px:?}"
        );
        // Лампа светится, сталь — гладкий металл.
        assert_eq!(part("лампа").emissive, [1.0, 0.8, 0.45]);
        // Сталь (Мк.2): числа 1 и 1, шероховатость и металл — по картинке; самая гладкая
        // полоса (шероховатость 25 из 255) даёт блеск около 0,81.
        let steel = part("сталь");
        assert_eq!((steel.metal, steel.rough), (1.0, 1.0));
        assert!(m.textures[steel.mr_map.unwrap()].linear);
        assert!(
            (steel.shine - (1.0 - 25.0 / 255.0f32).powi(2)).abs() < 1e-4,
            "{}",
            steel.shine
        );
        assert_eq!(steel.emissive, [0.0; 3]);
        // Табло: свечение по картинке (цвет) с множителем 2.
        let panel = part("табло");
        assert_eq!(panel.emissive, [2.0; 3]);
        assert!(!m.textures[panel.emissive_map.unwrap()].linear);
        assert_eq!(panel.shine, 0.0);
        assert_eq!(panel.uvs.len(), panel.triangles.len());
        assert_eq!(steel.uvs.len(), steel.triangles.len());
    }

    #[test]
    fn coverage_keeps_far_levels_dense() {
        // Шахматка 50 % прозрачности: среднее уровня 2×2 — 0,5, при пороге 0,6 без
        // подгонки вдали не видно ничего.
        let mut level = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                let a = if (x + y) % 2 == 0 { 255 } else { 0 };
                level.extend([10, 200, 10, a]);
            }
        }
        let mut t = ModelTexture {
            image: 0,
            width: 4,
            height: 4,
            levels: vec![
                level.clone(),
                halve(&level, 4, 4, false),
                vec![10, 200, 10, 128],
            ],
            linear: false,
            coverage: None,
        };
        assert_eq!(coverage_of(&t.levels[1], 0.6, 1.0), 0.0);
        keep_coverage(&mut t, 0.6);
        assert_eq!(coverage_of(&t.levels[1], 0.6, 1.0), 1.0);
        assert!(t.levels[2][3] >= 153, "{:?}", t.levels[2]);
    }

    #[test]
    fn blend_and_factor_alpha_make_the_threshold() {
        assert_eq!(cutout_threshold(0.5, 1.0), 0.5);
        assert_eq!(cutout_threshold(0.5, 0.5), 1.0);
        assert!(cutout_threshold(0.5, 0.0) > 1.0);
    }

    /// Мк.3: листья (почти всё либо прозрачное, либо сплошное) — вырезом, стекло и дым
    /// (много полупрозрачного) — полупрозрачностью.
    #[test]
    fn blend_texture_decides_cutout_or_glass() {
        let texture = |alphas: &[u8]| ModelTexture {
            image: 0,
            width: alphas.len() as u32,
            height: 1,
            levels: vec![alphas.iter().flat_map(|a| [200, 200, 200, *a]).collect()],
            linear: false,
            coverage: None,
        };
        // Карточка листьев: половина пустая, мягкий край у одной точки из десяти.
        let mut leaf = vec![0u8; 45];
        leaf.extend([128; 10]);
        leaf.extend([255; 45]);
        assert!(looks_cut(&texture(&leaf)));
        // Стекло: всё полупрозрачное.
        assert!(!looks_cut(&texture(&[90; 100])));
        // Сплошная картинка без дыр — не вырез (BLEND ради коэффициента прозрачности).
        assert!(!looks_cut(&texture(&[255; 100])));
        assert!((fresnel_f0(1.5) - 0.04).abs() < 1e-6);
        assert!((fresnel_f0(f32::NAN) - 0.04).abs() < 1e-6);
        assert_eq!(fresnel_f0(1.0), 0.0);
    }

    #[test]
    fn halving_averages_in_linear_light() {
        // Чёрное и белое пополам дают не 128, а 188: так середина не темнеет вдали.
        let pixels = [0u8, 0, 0, 255, 255, 255, 255, 255];
        let half = halve(&pixels, 2, 1, false);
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

    /// С.9п: роль узла по имени, как у Unreal и Unity.
    #[test]
    fn node_roles_by_name() {
        assert_eq!(NodeRole::of("UCX_Box_01"), Some(NodeRole::Hull));
        assert_eq!(NodeRole::of("ucx_stol"), Some(NodeRole::Hull));
        assert_eq!(NodeRole::of("Chair_LOD1"), Some(NodeRole::Lod(1)));
        assert_eq!(NodeRole::of("IsoClay_LOD3"), Some(NodeRole::Lod(3)));
        assert_eq!(NodeRole::of("Chair_LOD0"), Some(NodeRole::Main));
        assert_eq!(NodeRole::of("Chair_LOD7"), None);
        assert_eq!(NodeRole::of("Chair"), None);
        // Обычные модели читаются как раньше: ни версий, ни форм.
        let m = machine();
        assert!(m.lods.is_empty() && m.hulls.is_empty());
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
