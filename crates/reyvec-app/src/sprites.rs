//! Спрайты из моделей (Сп.1, `docs/roadmap/posle-fabriki.md`): модель снимается по
//! кругу с N сторон (4 или 8, шаг поворота 360/N) под одним углом сверху, на прозрачном
//! фоне, все кадры в одном масштабе. Получается лист кадров для 2D-игры или
//! изометрии: «повернулся налево» — другой кадр того же листа.
//!
//! Источник — файл модели (`.rshape`, `.rrecipe`, `.clay` из папки `models`) или сцена
//! `.rspace`: тогда снимается каждый её предмет-ссылка `Use(...)` со своим состоянием,
//! износом и обгорелостью — один исходник, все состояния картинками сразу (Сс.5).
//!
//! Прозрачный фон: каждый вид рисуется дважды, с моделью и без; где кадры совпали, там
//! фон. Земли нет, свет стоит слева сверху от камеры и поворачивается вместе с ней —
//! у всех кадров свет с одной стороны экрана, как у нарисованных спрайтов.

use std::path::{Path, PathBuf};

use glam::Vec3;
use reyvec_sdf::Shape3;
use reyvec_sdf::shape_model::Resolver;

use crate::FrameImage;

/// Угол камеры над горизонтом, градусы.
pub const ELEVATION: f32 = 30.0;

/// Что снимать: предметы и их сцены по сторонам.
#[derive(Clone, Debug)]
pub struct SpritePlan {
    /// Папка, в которой лежит `models` (её сцены видят модели).
    pub space_dir: PathBuf,
    /// Сколько сторон.
    pub sides: usize,
    pub items: Vec<SpriteItem>,
}

/// Один предмет: имя (имя файла кадров), коробка и сцены по сторонам.
#[derive(Clone, Debug)]
pub struct SpriteItem {
    pub name: String,
    pub bounds: (Vec3, Vec3),
    /// Сцена с моделью для каждой стороны, от «спереди» по часовой стрелке сверху.
    pub scenes: Vec<String>,
    /// Те же камера и свет без модели — по ним вырезается фон.
    pub empty: Vec<String>,
}

/// Готовит съёмку файла `source` (модель или сцена `.rspace`) с `sides` сторон.
pub fn plan(source: &Path, sides: usize) -> Result<SpritePlan, String> {
    plan_from(source, sides, 0.0)
}

/// Значки (Сп.4): каждый предмет один раз, на три четверти — повёрнут на
/// [`ICON_TURN`] градусов, тот же свет и та же камера у всех значков игры.
pub fn icons(source: &Path) -> Result<SpritePlan, String> {
    plan_from(source, 1, ICON_TURN)
}

/// Поворот камеры значка от «спереди», градусы.
pub const ICON_TURN: f32 = 35.0;

fn plan_from(source: &Path, sides: usize, start: f32) -> Result<SpritePlan, String> {
    if !(1..=64).contains(&sides) {
        return Err(format!("сторон от 1 до 64, а не {sides}"));
    }
    let is_scene = source.extension().is_some_and(|e| e == "rspace");
    let (space_dir, list) = if is_scene {
        scene_items(source)?
    } else {
        let (dir, name, shape) = crate::model_views::locate(source)?;
        let short = name.rsplit('/').next().unwrap_or(&name).to_owned();
        (dir, vec![(short, shape)])
    };
    let mut items = Vec::new();
    for (name, shape) in list {
        let mut found = Vec::new();
        let mut resolver = Resolver::new(Some(&space_dir), &mut found);
        let mut built = shape.clone();
        resolver
            .resolve(&mut built)
            .map_err(|e| format!("«{name}»: {e}"))?;
        let bounds = built
            .bounds_box()
            .ok_or_else(|| format!("«{name}»: у формы нет границ, снять нельзя"))?;
        let text = ron::to_string(&shape).map_err(|e| e.to_string())?;
        let (scenes, empty) = (0..sides)
            .map(|i| {
                let (eye, look, lamp) = camera(i, sides, start, bounds);
                (
                    scene_text(Some(&text), eye, look, lamp, bounds),
                    scene_text(None, eye, look, lamp, bounds),
                )
            })
            .unzip();
        items.push(SpriteItem {
            name,
            bounds,
            scenes,
            empty,
        });
    }
    if items.is_empty() {
        return Err(format!(
            "{}: в сцене нет предметов-ссылок Use(...)",
            source.display()
        ));
    }
    Ok(SpritePlan {
        space_dir,
        sides,
        items,
    })
}

/// Предметы-ссылки сцены: имя и форма. Модели берут материалы из своих файлов, поэтому
/// материалы сцены съёмке не нужны.
fn scene_items(path: &Path) -> Result<(PathBuf, Vec<(String, Shape3)>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    // Предметы как в файле: ссылки `Use` ещё не раскрыты.
    let file: reyvec_space::space_file::SpaceFile = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(&text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut list = Vec::new();
    for (i, o) in file.objects.iter().enumerate() {
        if matches!(o.shape, Shape3::Use { .. }) {
            let name = if o.name.is_empty() {
                format!("предмет {}", i + 1)
            } else {
                o.name.clone()
            };
            list.push((name, o.shape.clone()));
        }
    }
    Ok((dir, list))
}

/// Камера стороны `i` из `sides`, начиная с поворота `start` градусов: (глаз, куда
/// смотрит, лампа). Все стороны с одного расстояния — масштаб кадров один; шар вокруг
/// коробки влезает в квадратный кадр.
fn camera(i: usize, sides: usize, start: f32, (lo, hi): (Vec3, Vec3)) -> (Vec3, Vec3, Vec3) {
    let c = (lo + hi) * 0.5;
    let r = ((hi - lo) * 0.5).length().max(0.05);
    let distance = r / 30f32.to_radians().sin() * 1.05;
    let turn = i as f32 / sides as f32 * std::f32::consts::TAU + start.to_radians();
    let up = ELEVATION.to_radians();
    let dir = Vec3::new(turn.sin() * up.cos(), up.sin(), turn.cos() * up.cos());
    let eye = c + dir * distance;
    // Свет слева сверху от камеры и чуть ближе к модели.
    let right = (-dir).cross(Vec3::Y).normalize_or_zero();
    let lamp = c + (dir * 0.8 - right * 0.7 + Vec3::Y * 0.9) * distance;
    (eye, c, lamp)
}

fn scene_text(
    shape: Option<&str>,
    eye: Vec3,
    look: Vec3,
    lamp: Vec3,
    (lo, hi): (Vec3, Vec3),
) -> String {
    let size = (hi - lo).max_element().max(0.1);
    let f = |v: Vec3| format!("({:.4}, {:.4}, {:.4})", v.x, v.y, v.z);
    let objects = shape.map_or_else(String::new, |s| {
        format!("(name: \"модель\", material: \"фон\", shape: {s}),")
    });
    format!(
        "(\n    format: \"reyvec-space\",\n    version: 1,\n    \
         camera: Some((eye: {eye}, look_at: {look})),\n    \
         materials: [(name: \"фон\", color: (0.5, 0.5, 0.5))],\n    \
         lamps: [(at: {lamp}, color: (1.0, 0.97, 0.9), power: {power:.3}, range: {range:.3})],\n    \
         objects: [{objects}],\n)\n",
        eye = f(eye),
        look = f(look),
        lamp = f(lamp),
        power = 30.0 * (size / 8.0).max(0.25),
        range = size * 8.0,
    )
}

/// Кадр с моделью без фона: пиксель, который совпал с кадром без модели (разница по
/// любому каналу не больше `CUT`), становится прозрачным.
pub fn cut_out(with: &FrameImage, empty: &FrameImage) -> Result<FrameImage, String> {
    const CUT: u8 = 3;
    if (with.width, with.height) != (empty.width, empty.height) {
        return Err("кадры с моделью и без разного размера".into());
    }
    let mut rgba = with.rgba.clone();
    for (px, bg) in rgba.chunks_exact_mut(4).zip(empty.rgba.chunks_exact(4)) {
        let same = px[..3]
            .iter()
            .zip(&bg[..3])
            .all(|(a, b)| a.abs_diff(*b) <= CUT);
        if same {
            px.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            px[3] = 255;
        }
    }
    Ok(FrameImage {
        width: with.width,
        height: with.height,
        rgba,
    })
}

/// Сетка кадров одного размера по `columns` в ряд, слева направо и сверху вниз.
pub fn grid(images: &[FrameImage], columns: usize) -> Result<FrameImage, String> {
    let first = images.first().ok_or("нет кадров для листа")?;
    let (w, h) = (first.width as usize, first.height as usize);
    if images
        .iter()
        .any(|i| i.width as usize != w || i.height as usize != h)
    {
        return Err("для листа нужны кадры одного размера".into());
    }
    let columns = columns.clamp(1, images.len());
    let rows = images.len().div_ceil(columns);
    let width = columns * w;
    let mut rgba = vec![0u8; width * rows * h * 4];
    for (k, image) in images.iter().enumerate() {
        let (ox, oy) = ((k % columns) * w, (k / columns) * h);
        for y in 0..h {
            let from = &image.rgba[y * w * 4..(y + 1) * w * 4];
            let to = ((oy + y) * width + ox) * 4;
            rgba[to..to + w * 4].copy_from_slice(from);
        }
    }
    Ok(FrameImage {
        width: width as u32,
        height: (rows * h) as u32,
        rgba,
    })
}

/// Описание листа для игры: размер кадра, сколько сторон, какой ряд — какой предмет.
pub fn sheet_note(plan: &SpritePlan, frame: (u32, u32)) -> String {
    let rows = plan
        .items
        .iter()
        .map(|i| format!("        \"{}\",", i.name.replace('"', "'")))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "// Лист спрайтов (Сп.1): ряд — предмет, столбец — сторона. Сторона 0 — спереди,\n\
         // дальше по часовой стрелке, если смотреть сверху, через {step}°. Камера {ELEVATION}° над горизонтом.\n\
         (\n    format: \"reyvec-sprites\",\n    version: 1,\n    frame: ({w}, {h}),\n    sides: {sides},\n    rows: [\n{rows}\n    ],\n)\n",
        step = 360 / plan.sides.max(1),
        w = frame.0,
        h = frame.1,
        sides = plan.sides,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn a_scene_gives_every_state_of_the_cabinet() {
        let p = plan(&root().join("scenes/3d/states.rspace"), 8).unwrap();
        assert_eq!(p.sides, 8);
        let names: Vec<_> = p.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names.len(), 8, "{names:?}");
        assert!(names.contains(&"шкаф обгорел"), "{names:?}");
        for item in &p.items {
            assert_eq!(item.scenes.len(), 8);
            for (with, empty) in item.scenes.iter().zip(&item.empty) {
                let a = reyvec_space::SpaceScene::parse_in(with, Some(&p.space_dir)).unwrap();
                let b = reyvec_space::SpaceScene::parse_in(empty, Some(&p.space_dir)).unwrap();
                assert_eq!(a.object_count(), 1);
                assert_eq!(b.object_count(), 0);
            }
        }
        // Состояние и износ доехали до сцены съёмки.
        let burnt = p.items.iter().find(|i| i.name == "шкаф обгорел").unwrap();
        assert!(burnt.scenes[0].contains("burnt"), "{}", burnt.scenes[0]);
    }

    #[test]
    fn a_model_file_is_shot_by_its_short_name() {
        let p = plan(&root().join("scenes/3d/models/мебель/шкаф.rshape"), 4).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].name, "шкаф");
        assert!(plan(&root().join("scenes/3d/models/мебель/шкаф.rshape"), 0).is_err());
        let i = icons(&root().join("scenes/3d/states.rspace")).unwrap();
        assert_eq!(i.sides, 1);
        assert_eq!(i.items.len(), 8);
    }

    #[test]
    fn every_side_sees_the_model_from_the_same_distance() {
        let b = (Vec3::new(-0.5, 0.0, -0.3), Vec3::new(0.5, 2.0, 0.3));
        let c = (b.0 + b.1) * 0.5;
        let d0 = (camera(0, 8, 0.0, b).0 - c).length();
        for i in 1..8 {
            let (eye, look, _) = camera(i, 8, 0.0, b);
            assert!(((eye - c).length() - d0).abs() < 1e-4);
            assert_eq!(look, c);
            assert!(eye.y > c.y, "сверху");
        }
        // Сторона 0 — спереди (+z), сторона 2 из 8 — справа (+x).
        assert!(camera(0, 8, 0.0, b).0.z > c.z + 1.0);
        assert!(camera(2, 8, 0.0, b).0.x > c.x + 1.0);
        // Значок — на три четверти: и спереди, и справа.
        let (eye, ..) = camera(0, 1, ICON_TURN, b);
        assert!(eye.z > c.z + 0.5 && eye.x > c.x + 0.5);
    }

    #[test]
    fn cut_out_keeps_only_what_differs_and_grid_lays_frames_out() {
        let img = |px: [u8; 4]| FrameImage {
            width: 2,
            height: 1,
            rgba: [px, px].concat(),
        };
        let mut with = img([10, 20, 30, 255]);
        with.rgba[4..8].copy_from_slice(&[200, 50, 40, 255]);
        let empty = img([11, 20, 29, 255]);
        let cut = cut_out(&with, &empty).unwrap();
        assert_eq!(&cut.rgba[..4], &[0, 0, 0, 0], "фон прозрачный");
        assert_eq!(&cut.rgba[4..8], &[200, 50, 40, 255], "модель осталась");
        let g = grid(&[cut.clone(), cut.clone(), cut], 2).unwrap();
        assert_eq!((g.width, g.height), (4, 2));
        assert_eq!(&g.rgba[4 * 4 + 4..4 * 4 + 8], &[200, 50, 40, 255]);
    }
}
