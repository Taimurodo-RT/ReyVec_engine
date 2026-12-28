//! Проверки `reyvec_sdf::shape_model` на сценах «3D» из файла (переехали из `reyvec-sdf` в
//! шаге Д.7в: файл сцены 3D теперь здесь).

use reyvec_sdf::shape_model::*;
use reyvec_sdf::shape3d::Shape3;
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::SpaceScene;
use glam::Vec3;

/// Временная папка сцены с файлами моделей; удаляется в конце теста.
struct TempScene(PathBuf);

impl TempScene {
    fn new(tag: &str, models: &[(&str, &str)]) -> Self {
        let dir =
            std::env::temp_dir().join(format!("reyvec-shape-model-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, text) in models {
            let path = model_path(&dir, name).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Self(dir)
    }
}

impl Drop for TempScene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scene(materials: &str, objects: &str) -> String {
    format!(
        "(format: \"reyvec-space\", version: 1, materials: [{materials}], objects: [{objects}])"
    )
}

const LEGS: &str = "Union(shapes: [Box(size: (3.6, 0.12, 0.8), round: 0.02), \
    Move(at: (-1.6, -0.33, -0.3), shape: Box(size: (0.08, 0.6, 0.08))), \
    Move(at: (1.6, -0.33, 0.3), shape: Box(size: (0.08, 0.6, 0.08)))])";

#[test]
fn use_gives_the_same_frame_as_inline_shape() {
    let model = format!("(format: \"reyvec-shape\", version: 1, shape: {LEGS})");
    let tmp = TempScene::new("same", &[("станки/конвейер", &model)]);
    let mat = r#"(name: "лента", color: (0.1, 0.1, 0.1))"#;
    let inline = scene(
        mat,
        &format!(
            r#"(material: "лента", at: (1, 0.5, 0), turn: (0, 30, 0), shape: {LEGS}),
               (material: "лента", at: (5, 0.5, 0), shape: Move(scale: 2.0, shape: {LEGS}))"#
        ),
    );
    let with_use = scene(
        mat,
        r#"(material: "лента", at: (1, 0.5, 0), turn: (0, 30, 0),
                shape: Use(model: "станки/конвейер")),
           (material: "лента", at: (5, 0.5, 0),
                shape: Move(scale: 2.0, shape: Use(model: "станки/конвейер")))"#,
    );
    let a = SpaceScene::parse_in(&inline, Some(&tmp.0)).unwrap();
    let b = SpaceScene::parse_in(&with_use, Some(&tmp.0)).unwrap();
    assert_eq!(a.frame(0.5).shapes, b.frame(0.5).shapes);
    assert_eq!(b.model_files.len(), 1, "файл модели читается один раз");
}

#[test]
fn model_materials_are_appended_and_renumbered() {
    let model = r##"(format: "reyvec-shape", version: 1,
        materials: [(name: "железо", color: "#404040"), (name: "медь", color: "#b87333")],
        shape: Union(shapes: [
            Paint(material: 1, shape: Sphere(radius: 0.2)),
            Paint(material: 0, shape: Box(size: (1, 1, 1))),
            Sphere(radius: 0.1),
        ]))"##;
    let tmp = TempScene::new("mat", &[("наковальня", model)]);
    let text = scene(
        r#"(name: "пол", color: (0.2, 0.2, 0.2)), (name: "камень", color: (0.5, 0.5, 0.5))"#,
        r#"(material: "камень", shape: Use(model: "наковальня")),
           (material: "пол", shape: Use(model: "наковальня"))"#,
    );
    let s = SpaceScene::parse_in(&text, Some(&tmp.0)).unwrap();
    assert_eq!(
        s.material_names[2..],
        ["наковальня/железо", "наковальня/медь"]
    );
    let frame = s.frame(0.0);
    let Shape3::Paint { material: 1, shape } = &frame.shapes[0] else {
        panic!("предмет красится своим материалом: {:?}", frame.shapes[0]);
    };
    let Shape3::Move { shape, .. } = shape.as_ref() else {
        panic!("{shape:?}");
    };
    let Shape3::Union { shapes, .. } = shape.as_ref() else {
        panic!("{shape:?}");
    };
    assert!(matches!(shapes[0], Shape3::Paint { material: 3, .. }));
    assert!(matches!(shapes[1], Shape3::Paint { material: 2, .. }));
}

#[test]
fn nested_models_and_errors() {
    let bolt =
        r#"(format: "reyvec-shape", version: 1, shape: Cylinder(height: 0.1, radius: 0.02))"#;
    let plate = r#"(format: "reyvec-shape", version: 1, shape: Union(shapes: [
        Box(size: (1, 0.05, 1)), Move(at: (0.4, 0, 0.4), shape: Use(model: "болт"))]))"#;
    let ring_a = r#"(format: "reyvec-shape", version: 1, shape: Use(model: "б"))"#;
    let ring_b = r#"(format: "reyvec-shape", version: 1, shape: Use(model: "а"))"#;
    let bad_paint = r#"(format: "reyvec-shape", version: 1, shape: Paint(material: 0, shape: Sphere(radius: 1)))"#;
    let tmp = TempScene::new(
        "nest",
        &[
            ("болт", bolt),
            ("плита", plate),
            ("а", ring_a),
            ("б", ring_b),
            ("краска", bad_paint),
        ],
    );
    let mat = r#"(name: "сталь", color: (0.5, 0.5, 0.5))"#;
    let one = |model: &str| {
        SpaceScene::parse_in(
            &scene(
                mat,
                &format!(r#"(material: "сталь", shape: Use(model: "{model}"))"#),
            ),
            Some(&tmp.0),
        )
    };
    let s = one("плита").unwrap();
    assert_eq!(s.model_files.len(), 2);
    let e = one("а").unwrap_err();
    assert!(e.contains("по кругу") && e.contains("а → б → а"), "{e}");
    let e = one("нет").unwrap_err();
    assert!(
        e.contains("модель «нет»") && e.contains("нет.rshape"),
        "{e}"
    );
    let e = one("../плита").unwrap_err();
    assert!(e.contains("без «..»"), "{e}");
    let e = one("краска").unwrap_err();
    assert!(e.contains("материалов в модели 0"), "{e}");
}

#[test]
fn copies_with_different_params() {
    let model = r#"(format: "reyvec-shape", version: 1,
        params: [(name: "длина", value: 3.6, min: 1.2, max: 6.0, links: [
            (part: [0], field: "size.x", per: 1.0),
            (part: [1], field: "at.x", per: -0.5),
        ])],
        shape: Union(shapes: [Box(size: (3.6, 0.12, 0.8)),
            Move(at: (-1.6, -0.33, 0), shape: Box(size: (0.08, 0.6, 0.08)))]))"#;
    let short = r#"(format: "reyvec-shape", version: 1, shape: Union(shapes: [
        Box(size: (2.4, 0.12, 0.8)),
        Move(at: (-1.0, -0.33, 0), shape: Box(size: (0.08, 0.6, 0.08)))]))"#;
    let bad = r#"(format: "reyvec-shape", version: 1,
        params: [(name: "длина", value: 1, min: 0, max: 2, links: [
            (part: [5], field: "at.x", per: 1.0)])],
        shape: Sphere(radius: 1))"#;
    let tmp = TempScene::new(
        "params",
        &[("конвейер", model), ("короткий", short), ("плохой", bad)],
    );
    let mat = r#"(name: "лента", color: (0.1, 0.1, 0.1))"#;
    let text = scene(
        mat,
        r#"(material: "лента", shape: Use(model: "конвейер", params: {"длина": 2.4})),
           (material: "лента", shape: Use(model: "короткий")),
           (material: "лента", shape: Use(model: "конвейер"))"#,
    );
    let s = SpaceScene::parse_in(&text, Some(&tmp.0)).unwrap();
    let f = s.frame(0.0);
    let close = |a: &Shape3, b: &Shape3| {
        let pts = [
            Vec3::new(1.15, 0.0, 0.0),
            Vec3::new(-1.0, -0.4, 0.0),
            Vec3::ZERO,
        ];
        pts.iter()
            .all(|&p| (a.distance(p) - b.distance(p)).abs() < 1e-4)
    };
    assert!(close(&f.shapes[0], &f.shapes[1]), "ручка укоротила копию");
    assert!(
        !close(&f.shapes[0], &f.shapes[2]),
        "другая копия той же длины, что в файле"
    );
    assert_eq!(s.model_files.len(), 2);
    let one = |obj: &str| SpaceScene::parse_in(&scene(mat, obj), Some(&tmp.0));
    let e = one(r#"(material: "лента", shape: Use(model: "конвейер", params: {"ширина": 1}))"#)
        .unwrap_err();
    assert!(e.contains("нет ручки «ширина», есть: длина"), "{e}");
    let e = one(r#"(material: "лента", shape: Use(model: "плохой"))"#).unwrap_err();
    assert!(e.contains("модель «плохой»") && e.contains("[5]"), "{e}");
}

#[test]
fn clay_is_read_once_and_its_brick_goes_to_the_scene() {
    let t = TempScene::new(
        "clay",
        &[(
            "кузница/заготовка",
            "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [\
             Clay(file: \"кузница/заготовка.clay\"), \
             Move(at: (0.5, 0, 0), shape: Clay(file: \"кузница/заготовка.clay\"))]))",
        )],
    );
    let ball = reyvec_sdf::brick3d::Brick::from_shape(&Shape3::Sphere { radius: 0.1 }, 32).unwrap();
    let path = clay_path(&t.0, "кузница/заготовка.clay").unwrap();
    std::fs::write(&path, ball.to_clay_bytes()).unwrap();
    let text = scene(
        "(name: \"сталь\", color: (0.5, 0.5, 0.5))",
        "(material: \"сталь\", shape: Use(model: \"кузница/заготовка\")), \
         (material: \"сталь\", at: (0, 1, 0), shape: Clay(file: \"кузница/заготовка.clay\"))",
    );
    let s = SpaceScene::parse_in(&text, Some(&t.0)).unwrap();
    // Один файл — один кирпич на видеокарту, сколько бы копий ни было.
    assert_eq!(s.bricks.len(), 1);
    assert!(s.model_files.contains(&path));
    let frame = s.frame(0.0);
    let d = frame.shapes[1].distance(Vec3::new(0.0, 1.1, 0.0));
    assert!(d.abs() < 0.01, "{d}");
    // Плохое имя и плохой файл — понятные ошибки.
    let bad = scene(
        "(name: \"сталь\", color: (0.5, 0.5, 0.5))",
        "(material: \"сталь\", shape: Clay(file: \"../x.clay\"))",
    );
    assert!(
        SpaceScene::parse_in(&bad, Some(&t.0))
            .unwrap_err()
            .contains("глина")
    );
    std::fs::write(&path, b"broken").unwrap();
    assert!(SpaceScene::parse_in(&text, Some(&t.0)).is_err());
}

#[test]
fn unresolved_use_does_not_compile() {
    let e = reyvec_sdf::shape3d::compile(&Shape3::Use {
        model: "станок".into(),
        params: BTreeMap::new(),
        state: String::new(),
        wear: 0.0,
        wear_seed: 0,
        burnt: 0.0,
    })
    .unwrap_err();
    assert!(e.to_string().contains("станок"), "{e}");
}

#[test]
fn state_errors_name_what_is_wrong() {
    // Сс.1: состояние с точкой, которой нет, и деталь, которую не убрать.
    let model = r#"(format: "reyvec-shape", version: 1,
        sockets: {"верх": (at: (0, 1, 0), turn: (0, 0, 0))},
        states: {
            "мимо": (put: {"низ": "кубик"}),
            "без всего": (hide: [[0, 3]]),
            "пустой": (hide: [[1]]),
        },
        shape: Union(shapes: [Box(size: (1, 1, 1)), Move(at: (0, 1, 0), shape: Sphere(radius: 0.3))]))"#;
    let cube = r#"(format: "reyvec-shape", version: 1, shape: Box(size: (0.2, 0.2, 0.2)))"#;
    let tmp = TempScene::new("states", &[("ящик", model), ("кубик", cube)]);
    let mat = r#"(name: "м", color: (1, 1, 1))"#;
    let one = |state: &str| {
        SpaceScene::parse_in(
            &scene(
                mat,
                &format!(r#"(material: "м", shape: Use(model: "ящик", state: "{state}"))"#),
            ),
            Some(&tmp.0),
        )
    };
    let e = one("мимо").unwrap_err();
    assert!(e.contains("нет точки «низ» для «кубик», есть: верх"), "{e}");
    let e = one("без всего").unwrap_err();
    assert!(
        e.contains("[0, 3]") && e.contains("не внутри объединения"),
        "{e}"
    );
    let s = one("пустой").unwrap();
    let shape = &s.objects()[0].shape;
    assert!(shape.distance(Vec3::new(0.0, 1.0, 0.0)) > 0.1, "шар убран");
    assert!(shape.distance(Vec3::ZERO) < 0.0, "куб на месте");
}
