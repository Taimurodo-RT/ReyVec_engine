//! Снимок модели с четырёх сторон без окна (Фб.3, `docs/roadmap/fabrika.md`): спереди,
//! сбоку, сверху и вблизи под углом, плюс лист 2×2 из всех четырёх. Нужен для цикла
//! «построил → посмотрел → поправил» (Claude видит модель целиком одной картинкой) и для
//! миниатюр «Ассетов».
//!
//! Модель — файл из папки `models` сцены: `.rshape`, `.rrecipe` (рецепт строится
//! генератором) или `.clay` (глина). Для каждого вида собирается маленькая сцена 3D:
//! трава под моделью, лампа и одна модель в начале координат; камера стоит так, чтобы
//! вся модель (вместе с листвой-сетками рецептов) влезла в кадр.

use std::path::{Path, PathBuf};

use glam::Vec3;
use reyvec_sdf::Shape3;
use reyvec_sdf::mesh3d::Mesh3;
use reyvec_sdf::shape_model::Resolver;

use crate::FrameImage;

/// Названия видов в порядке листа (слева направо, сверху вниз).
pub const VIEWS: [&str; 4] = ["спереди", "сбоку", "сверху", "вблизи"];

/// Что снимать: папка сцены (где лежит `models`), ссылка на модель и сцены видов.
#[derive(Clone, Debug)]
pub struct ModelViews {
    /// Папка, в которой лежит `models` (её сцены видят модель).
    pub space_dir: PathBuf,
    /// Имя модели как в `Use(model: ...)` (или файл глины как в `Clay(file: ...)`).
    pub name: String,
    /// Коробка модели (с листвой рецептов), м.
    pub bounds: (Vec3, Vec3),
    /// Текст сцены `.rspace` для каждого вида из [`VIEWS`].
    pub scenes: Vec<String>,
}

/// Готовит сцены четырёх видов модели из файла `model` для кадра с отношением сторон
/// `aspect` (ширина / высота).
pub fn plan(model: &Path, aspect: f32) -> Result<ModelViews, String> {
    let (space_dir, name, shape) = locate(model)?;
    let mut materials = Vec::new();
    let mut resolver = Resolver::new(Some(&space_dir), &mut materials);
    let mut built = shape.clone();
    resolver.resolve(&mut built)?;
    let mut bounds = built
        .bounds_box()
        .ok_or("у модели нет границ (бесконечная форма): снять нельзя")?;
    if let Shape3::Use { model, params, .. } = &shape
        && let Some(extras) = resolver.extras(model, params)
    {
        for m in &extras.meshes {
            if let Mesh3::Clumps { spheres, .. } = &m.mesh {
                for s in spheres {
                    let (c, r) = (Vec3::new(s[0], s[1], s[2]), s[3]);
                    bounds = (bounds.0.min(c - r), bounds.1.max(c + r));
                }
            }
        }
    }
    let shape_text = match &shape {
        Shape3::Use { .. } => format!("Use(model: \"{name}\")"),
        _ => format!("Clay(file: \"{name}\")"),
    };
    let scenes = VIEWS
        .iter()
        .map(|view| scene_text(&shape_text, bounds, camera(view, bounds, aspect)))
        .collect();
    Ok(ModelViews {
        space_dir,
        name,
        bounds,
        scenes,
    })
}

/// Папка сцены, имя модели и ссылка на неё по пути к файлу внутри `.../models/...`.
pub(crate) fn locate(model: &Path) -> Result<(PathBuf, String, Shape3), String> {
    let model = std::path::absolute(model).map_err(|e| e.to_string())?;
    let parts: Vec<_> = model.components().collect();
    let at = parts
        .iter()
        .rposition(|c| c.as_os_str() == "models")
        .ok_or_else(|| {
            format!(
                "{}: модель должна лежать в папке models (как у сцен 3D)",
                model.display()
            )
        })?;
    let space_dir: PathBuf = parts[..at].iter().collect();
    let inside: PathBuf = parts[at + 1..].iter().collect();
    let ext = inside
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_string();
    // Имена в сценах пишутся через «/» на любой системе.
    let slash = |p: &Path| {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    };
    match ext.as_str() {
        "rshape" | "rrecipe" => {
            let name = slash(&inside.with_extension(""));
            let shape = Shape3::Use {
                model: name.clone(),
                params: Default::default(),
                state: String::new(),
                wear: 0.0,
                wear_seed: 0,
                burnt: 0.0,
            };
            Ok((space_dir, name, shape))
        }
        "clay" => {
            let name = slash(&inside);
            Ok((space_dir, name.clone(), Shape3::Clay { file: name }))
        }
        _ => Err(format!(
            "{}: снимаются модели .rshape, рецепты .rrecipe и глина .clay",
            model.display()
        )),
    }
}

/// Камера вида `view`: (глаз, куда смотрит). Угол обзора — как у игры (60° по
/// вертикали). Спереди, сбоку и сверху коробка модели влезает в кадр с запасом по своим
/// видимым сторонам (высокая ель занимает кадр по высоте, а не крошечна в шаре);
/// «вблизи» — под углом и ближе, верх модели может уйти за кадр.
fn camera(view: &str, (lo, hi): (Vec3, Vec3), aspect: f32) -> (Vec3, Vec3) {
    let c = (lo + hi) * 0.5;
    let half = ((hi - lo) * 0.5).max(Vec3::splat(0.02));
    let tan = 30f32.to_radians().tan();
    // Расстояние, с которого прямоугольник `w × h` (половины) виден целиком, плюс
    // половина глубины до ближней грани.
    let fit =
        |w: f32, h: f32, depth: f32| (h / tan).max(w / (tan * aspect.max(0.1))) * 1.15 + depth;
    let (dir, distance) = match view {
        "спереди" => (Vec3::new(0.0, 0.15, 1.0), fit(half.x, half.y, half.z)),
        "сбоку" => (Vec3::new(1.0, 0.15, 0.0), fit(half.z, half.y, half.x)),
        // Чуть с юга: камера, смотрящая ровно вниз, не знает, где у кадра верх.
        "сверху" => (Vec3::new(0.0, 1.0, 0.02), fit(half.x, half.z, half.y)),
        _ => {
            let r = half.length();
            (
                Vec3::new(0.55, 0.4, 0.75),
                r / 30f32.to_radians().sin() * 0.6,
            )
        }
    };
    (c + dir.normalize() * distance, c)
}

fn scene_text(shape: &str, (lo, hi): (Vec3, Vec3), (eye, look): (Vec3, Vec3)) -> String {
    let size = (hi - lo).max_element().max(0.1);
    let ground = lo.y.min(0.0);
    let lamp = Vec3::new(0.4, 1.2, 1.0) * size * 1.5 + (lo + hi) * 0.5;
    let f = |v: Vec3| format!("({:.4}, {:.4}, {:.4})", v.x, v.y, v.z);
    format!(
        "(\n    format: \"reyvec-space\",\n    version: 1,\n    \
         camera: Some((eye: {eye}, look_at: {look})),\n    \
         materials: [(name: \"трава\", color: (0.16, 0.24, 0.09), grid: true)],\n    \
         lamps: [(at: {lamp}, color: (1.0, 0.95, 0.85), power: {power:.3}, range: {range:.3})],\n    \
         objects: [\n        \
         (name: \"трава\", material: \"трава\", shape: Plane(normal: (0.0, 1.0, 0.0), offset: {ground:.4})),\n        \
         (name: \"модель\", material: \"трава\", shape: {shape}),\n    ],\n)\n",
        eye = f(eye),
        look = f(look),
        lamp = f(lamp),
        power = 30.0 * (size / 8.0).max(0.25),
        range = size * 6.0,
    )
}

/// Лист 2×2 из четырёх кадров одного размера (порядок [`VIEWS`]).
pub fn sheet(images: &[FrameImage]) -> Result<FrameImage, String> {
    let first = images.first().ok_or("нет кадров для листа")?;
    let (w, h) = (first.width as usize, first.height as usize);
    if images.len() != 4
        || images
            .iter()
            .any(|i| i.width as usize != w || i.height as usize != h)
    {
        return Err("для листа нужны четыре кадра одного размера".into());
    }
    let mut rgba = vec![0u8; w * h * 4 * 4];
    for (k, image) in images.iter().enumerate() {
        let (ox, oy) = ((k % 2) * w, (k / 2) * h);
        for y in 0..h {
            let from = &image.rgba[y * w * 4..(y + 1) * w * 4];
            let to = ((oy + y) * 2 * w + ox) * 4;
            rgba[to..to + w * 4].copy_from_slice(from);
        }
    }
    Ok(FrameImage {
        width: 2 * w as u32,
        height: 2 * h as u32,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models")
    }

    #[test]
    fn recipe_views_frame_the_whole_tree_with_its_leaves() {
        let v = plan(&models().join("фабрика/дуб.rrecipe"), 16.0 / 9.0).unwrap();
        assert_eq!(v.name, "фабрика/дуб");
        assert_eq!(v.scenes.len(), 4);
        // Листва (сетки купы) входит в коробку: крона шире ствола и выше коры.
        let (lo, hi) = v.bounds;
        assert!(hi.x - lo.x > 2.0 && hi.y > 4.0, "{lo} {hi}");
        for text in &v.scenes {
            let scene = reyvec_space::SpaceScene::parse_in(text, Some(&v.space_dir)).unwrap();
            assert_eq!(scene.object_count(), 2);
        }
    }

    #[test]
    fn camera_keeps_the_model_inside_the_view() {
        // Высокая узкая модель: спереди, сбоку и сверху все углы коробки — в кадре 16:9.
        let b = (Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 6.0, 0.5));
        let aspect = 16.0 / 9.0;
        let tan = 30f32.to_radians().tan();
        for view in ["спереди", "сбоку", "сверху"] {
            let (eye, look) = camera(view, b, aspect);
            let forward = (look - eye).normalize();
            let right = forward.cross(Vec3::Y).normalize();
            let up = right.cross(forward);
            for k in 0..8 {
                let p = Vec3::new(
                    if k & 1 == 0 { b.0.x } else { b.1.x },
                    if k & 2 == 0 { b.0.y } else { b.1.y },
                    if k & 4 == 0 { b.0.z } else { b.1.z },
                );
                let d = p - eye;
                let z = d.dot(forward);
                assert!(z > 0.0, "{view}: угол позади камеры");
                assert!(d.dot(up).abs() / z <= tan, "{view}: угол {p} выше кадра");
                assert!(
                    d.dot(right).abs() / z <= tan * aspect,
                    "{view}: угол {p} сбоку"
                );
            }
        }
        let (eye, _) = camera("вблизи", b, aspect);
        assert!(
            (eye - Vec3::new(0.0, 3.0, 0.0)).length() > 3.0,
            "вблизи: камера в модели"
        );
    }

    #[test]
    fn clay_and_shape_files_are_found_by_their_place_in_models() {
        let v = plan(&models().join("кузница/заготовка.clay"), 1.0).unwrap();
        assert_eq!(v.name, "кузница/заготовка.clay");
        let v = plan(&models().join("кузница/наковальня.rshape"), 1.0).unwrap();
        assert_eq!(v.name, "кузница/наковальня");
        assert!(plan(Path::new("/tmp/где-то.rshape"), 1.0).is_err());
    }

    #[test]
    fn sheet_puts_four_views_in_a_square() {
        let one = |c: u8| FrameImage {
            width: 2,
            height: 1,
            rgba: vec![c; 8],
        };
        let s = sheet(&[one(1), one(2), one(3), one(4)]).unwrap();
        assert_eq!((s.width, s.height), (4, 2));
        let px = |x: usize, y: usize| s.rgba[(y * 4 + x) * 4];
        assert_eq!([px(0, 0), px(3, 0), px(0, 1), px(3, 1)], [1, 2, 3, 4]);
    }
}
