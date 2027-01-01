//! Сцена подставки: пол, круглая подставка, модель из документа прямо текстом формы
//! (несохранённые правки видны сразу) и две лампы по размеру модели.

use glam::Vec3;
use reyvec_sdf::Shape3;
use reyvec_sdf::material_file::{Color3, MaterialEntry};
use reyvec_sdf::shape_model::shift_paint;

/// Материалов подставки до материалов модели (пол, круг, форма без цвета).
const STAND_MATERIALS: u32 = 3;

/// Где стоит модель: сдвиг, чтобы низ лёг на подставку, а середина — над её центром.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub shift: Vec3,
    /// Радиус круга подставки.
    pub stand: f32,
    /// Радиус шара вокруг модели (для ламп и камеры).
    pub radius: f32,
    /// Середина модели после сдвига.
    pub center: Vec3,
}

impl Placement {
    /// По границам формы. Пустая форма — как шар радиусом 0,5.
    pub fn of(shape: &Shape3) -> Self {
        let (lo, hi) = shape
            .bounds_box()
            .filter(|(lo, hi)| lo.is_finite() && hi.is_finite() && hi.cmpge(*lo).all())
            .unwrap_or((Vec3::splat(-0.5), Vec3::splat(0.5)));
        Self::around(lo, hi)
    }

    /// По углам коробки модели.
    pub fn around(lo: Vec3, hi: Vec3) -> Self {
        let mid = (lo + hi) * 0.5;
        let half = (hi - lo) * 0.5;
        let shift = Vec3::new(-mid.x, -lo.y, -mid.z);
        Self {
            shift,
            stand: (half.x.max(half.z) * 1.25).max(0.2),
            radius: half.length().max(0.1),
            center: Vec3::new(0.0, half.y, 0.0),
        }
    }
}

fn material_text(m: &MaterialEntry) -> String {
    let color = match &m.color {
        Color3::Hex(h) => format!("{h:?}"),
        Color3::Linear([r, g, b]) => format!("({r:?}, {g:?}, {b:?})"),
    };
    format!(
        "(name: {:?}, color: {color}, glow: {:?}, grid: {}, shine: {:?}, rough: {:?})",
        format!("модель: {}", m.name),
        m.glow,
        m.grid,
        m.shine,
        m.rough
    )
}

/// Текст сцены подставки с формой `shape` и её материалами.
pub fn scene_text(shape: &Shape3, materials: &[MaterialEntry], at: &Placement) -> String {
    let mut shape = shape.clone();
    shift_paint(&mut shape, STAND_MATERIALS);
    let shape = ron::to_string(&shape).unwrap_or_else(|_| "Sphere(radius: 0.1)".into());
    let materials: String = materials
        .iter()
        .map(|m| format!("        {},\n", material_text(m)))
        .collect();
    let Vec3 { x, y, z } = at.shift;
    let object = format!(
        "        (name: \"модель\", material: \"подставка: форма\", at: ({x:.4}, {y:.4}, {z:.4}),\n            \
         shape: {shape}),\n"
    );
    with_stand(&materials, &object, "", at)
}

/// Текст сцены подставки с треугольной моделью `file` (имя в папке сцены) в `scale` раз
/// больше настоящей; `play` — имя анимации.
pub fn mesh_scene_text(file: &str, scale: f32, play: Option<&str>, at: &Placement) -> String {
    let Vec3 { x, y, z } = at.shift;
    let play = play.map_or_else(String::new, |p| format!(", play: {p:?}"));
    let mesh = format!(
        "        (name: \"модель\", at: ({x:?}, {y:?}, {z:?}), \
         mesh: Model(file: {file:?}, scale: {scale:?}){play}),\n"
    );
    with_stand("", "", &mesh, at)
}

/// Пол, круг и лампы подставки, а с ними строки материалов, предметов и сеток.
fn with_stand(materials: &str, objects: &str, meshes: &str, at: &Placement) -> String {
    let r = at.radius.max(0.3);
    let key = [r * 1.6, r * 2.6, r * 2.0];
    let fill = [-r * 2.2, r * 1.4, -r * 1.2];
    let stand = at.stand;
    format!(
        r#"// Подставка IsoClay: собрана редактором, в файл не пишется.
(
    format: "reyvec-space",
    version: 1,
    materials: [
        (name: "подставка: пол", color: (0.26, 0.27, 0.29), grid: true),
        (name: "подставка: круг", color: (0.42, 0.43, 0.46)),
        (name: "подставка: форма", color: (0.80, 0.80, 0.78)),
{materials}    ],
    lamps: [
        (at: ({:.4}, {:.4}, {:.4}), color: (1.0, 0.95, 0.88), power: 6.0, range: {:.4}),
        (at: ({:.4}, {:.4}, {:.4}), color: (0.75, 0.85, 1.0), power: 2.5, range: {:.4}),
    ],
    objects: [
        (name: "пол", material: "подставка: пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: -0.03)),
        (name: "подставка", material: "подставка: круг", at: (0.0, -0.015, 0.0),
            shape: Cylinder(height: 0.03, radius: {stand:.4}, round: 0.005)),
{objects}    ],
    meshes: [
{meshes}    ],
)
"#,
        key[0],
        key[1],
        key[2],
        r * 8.0,
        fill[0],
        fill[1],
        fill[2],
        r * 7.0,
    )
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use reyvec_shape_doc::ShapeDoc;
    use reyvec_space::SpaceScene;

    use super::*;

    fn models() -> Vec<PathBuf> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models");
        let mut out = Vec::new();
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|e| e == "rshape") {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn every_model_stands_in_a_scene_the_engine_reads() {
        let scenes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let list = models();
        assert!(list.len() >= 10);
        for path in list {
            let doc = ShapeDoc::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let shape = doc.shape();
            let at = Placement::of(&shape);
            let text = scene_text(&shape, doc.materials(), &at);
            if let Err(e) = SpaceScene::parse_in(&text, Some(&scenes)) {
                panic!("{}: {e}", path.display());
            }
        }
    }

    #[test]
    fn meshes_stand_in_a_scene_the_engine_reads() {
        for file in [
            "scenes/3d/models/crate.glb",
            "scenes/3d/models/machine.glb",
            "games/demo/modeli/strazh.glb",
        ] {
            let path = crate::mesh::tests::repo(file);
            let m = crate::mesh::MeshView::open(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy();
            for play in std::iter::once(None).chain(m.clips.iter().map(|c| Some(c.0.as_str()))) {
                let text = mesh_scene_text(&name, m.view_scale, play, &m.at);
                let scene = SpaceScene::parse_in(&text, path.parent())
                    .unwrap_or_else(|e| panic!("{file}: {e}"));
                assert!(scene.mesh_count() > 0);
            }
        }
    }

    #[test]
    fn model_sits_on_the_stand_in_the_middle() {
        let shape = Shape3::Sphere { radius: 0.5 }.placed([2.0, 1.0, -3.0], [0.0; 3]);
        let at = Placement::of(&shape);
        assert!((at.shift - Vec3::new(-2.0, -0.5, 3.0)).length() < 1e-4);
        assert!((at.center - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-4);
        assert!(at.stand >= 0.5);
    }

    #[test]
    fn model_colours_come_after_the_stand() {
        let shape = Shape3::Paint {
            material: 0,
            shape: Box::new(Shape3::Sphere { radius: 0.3 }),
        };
        let materials = vec![MaterialEntry {
            name: "медь".into(),
            color: Color3::Hex("#b87333".into()),
            glow: 0.0,
            grid: false,
            shine: 0.4,
            rough: 0.2,
            solid: None,
            relief: None,
        }];
        let text = scene_text(&shape, &materials, &Placement::of(&shape));
        assert!(text.contains("Paint(material:3,"), "{text}");
        assert!(text.contains("модель: медь"));
        assert!(SpaceScene::parse(&text).is_ok());
    }
}
