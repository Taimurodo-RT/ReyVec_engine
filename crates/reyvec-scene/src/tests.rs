use super::*;
use reyvec_vector::{Instance, SceneItem};
use std::time::{Duration, Instant};

fn library() -> ShapeLibrary {
    ShapeLibrary::new(0.001)
}

fn example_dir() -> Option<&'static std::path::Path> {
    Some(std::path::Path::new(EXAMPLE_DIR))
}

fn minimal(body: &str) -> String {
    format!("(format: \"reyvec-scene\", version: 1, {body})")
}

#[test]
fn example_scene_parses_and_builds() {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).expect("пример сцены корректен");
    assert_eq!(file.background, Background::Lab);
    let mut lib = library();
    let mut cache = ShapeCache::new();
    let scene = file.build(&mut lib, &mut cache).unwrap();
    assert!(scene.shapes > 20);
    // В комнате 4 источника и 3 объекта, в коридоре (5.5в) 16 бра с огоньками и 4 лужи:
    // больше, чем видеокарта берёт за кадр, в кадр идут только те, что на экране.
    // С 6.2 ещё награда на столбе в конце коридора: свет и светящийся шар, с 6.4 — две
    // лампы с огоньками над уступами.
    assert_eq!(scene.lights.len(), 4 + 16 + 1 + 2);
    assert_eq!(scene.objects.len(), 3 + 16 + 4 + 1 + 2);
    // Шар, неон, огоньки и награда светятся, слизь отбрасывает тень.
    assert_eq!(
        scene.objects.iter().filter(|o| o.glow).count(),
        2 + 16 + 1 + 2
    );
    assert_eq!(scene.objects.iter().filter(|o| o.shadow).count(), 1 + 4);
    let shadow_layers = scene
        .items
        .iter()
        .filter(|i| {
            matches!(
                i,
                SceneItem::BeginLayer {
                    casts_shadow: true,
                    ..
                }
            )
        })
        .count();
    // Слои с тенью: стол, полка, герой, ящики под полкой, 6 препятствий коридора (6.1),
    // подъёмник и столб (6.2), уступы (6.4), 2 манекена (6.5), жук (6.9), мяч и 2 ящика
    // с физикой (6.10), кузнец (Сю.7); окно без слоя.
    assert_eq!(shadow_layers, 20);
    // Герой (6.1) и твёрдое: пол, стена слева, столешница, 6 банок с крышками, 3 книги,
    // полка, 2 ящика, 6 препятствий коридора, подъёмник и столб; с 6.4 край уступов и
    // сами уступы: 13 склонов, 4 доски и всего 6 прямоугольников из сотен клеток блоков.
    let player = scene.player.expect("в примере есть герой");
    assert_eq!(
        player.solids,
        2 + 1 + 6 + 3 + 1 + 2 + 6 + 2 + 1 + 13 + 4 + 6
    );
    // Сущности: предметы, фигуры, рисунки, источники, объекты и общий корень.
    assert!(scene.entities > 40, "{}", scene.entities);
    // Рисунки из файлов (5.5): фото SVG на полке и клякса Motif за окном.
    assert_eq!(cache.files(), 2);
    let mut morphs_at = |t: f64| {
        let mut w = SceneWorld::new(&file, &mut lib, &mut cache).unwrap();
        w.update_at(t);
        w.snapshot()
            .items
            .iter()
            .filter_map(|i| match i {
                SceneItem::Shape(s)
                    if lib.method(s.shape) == Some(reyvec_vector::FillMethod::Stencil)
                        && !lib.morph_keyframes(s.shape).is_empty() =>
                {
                    Some(s.morph)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (a, b) = (morphs_at(0.5), morphs_at(1.5));
    assert_eq!(a.len(), 1, "одна перетекающая клякса");
    assert_ne!(a, b, "клякса перетекает со временем");
    // Одинаковые формы (ножки стола, крышки) нарезаются один раз; остальное в наборе —
    // фигуры рисунков.
    assert!(cache.len() < scene.shapes);
    assert!(lib.len() > cache.len());
}

#[test]
fn unused_shapes_and_files_are_released_after_a_new_world() {
    let dir = std::env::temp_dir().join(format!("reyvec-release-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("pic.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="20" height="10" fill="#f00"/><circle cx="5" cy="5" r="3"/></svg>"##,
    )
    .unwrap();
    let mut lib = library();
    let mut cache = ShapeCache::new();
    let world = |text: &str, lib: &mut ShapeLibrary, cache: &mut ShapeCache| {
        let file = SceneFile::parse_in(&minimal(text), Some(&dir)).unwrap();
        SceneWorld::new(&file, lib, cache)
    };
    let full = r##"nodes: [(
        shapes: [
            Circle(at: (0, 0), r: 0.1, color: "#fff"),
            Rect(at: (1, 0), size: (0.2, 0.2), color: "#fff"),
        ],
        pictures: [(svg: "pic.svg", height: 0.5)],
    )]"##;
    world(full, &mut lib, &mut cache).unwrap();
    cache.release_unused(&mut lib);
    assert_eq!(lib.live(), 4, "две формы и две фигуры рисунка");
    let circle = *cache.shapes.values().min_by_key(|id| id.0).unwrap();
    // Ошибка в файле: мир не построен, ничего не выбрасываем (старый мир ещё рисуется).
    assert!(
        world(
            r#"nodes: [(pictures: [(svg: "нет.svg", height: 0.5)])]"#,
            &mut lib,
            &mut cache
        )
        .is_err()
    );
    // Сохранили без квадрата и без рисунка.
    world(
        r##"nodes: [(shapes: [Circle(at: (0.5, 0), r: 0.1, color: "#f00")])]"##,
        &mut lib,
        &mut cache,
    )
    .unwrap();
    let released = cache.release_unused(&mut lib);
    assert_eq!(
        released,
        Released {
            shapes: 3,
            files: 1
        }
    );
    assert_eq!(lib.live(), 1);
    assert!(lib.contains(circle), "круг остался под тем же номером");
    assert_eq!((cache.len(), cache.files()), (1, 0));
    assert_eq!(cache.release_unused(&mut lib), Released::default());
    // Вернули квадрат и рисунок: режутся заново под новыми номерами.
    let before = lib.len();
    world(full, &mut lib, &mut cache).unwrap();
    assert_eq!(lib.len(), before + 3);
    assert_eq!(lib.live(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pictures_and_morphs_come_from_files_next_to_the_scene() {
    let dir = std::env::temp_dir().join(format!("reyvec-assets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("pic.svg");
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="20" height="10" fill="#f00"/></svg>"##,
    )
    .unwrap();
    let text = minimal(r#"nodes: [(at: (0.5, 0), pictures: [(svg: "pic.svg", height: 0.5)])]"#);
    let mut lib = library();
    let mut cache = ShapeCache::new();
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let scene = file.build(&mut lib, &mut cache).unwrap();
    assert_eq!(scene.shapes, 1);
    assert_eq!(lib.len(), 1);
    // Пересохранили сцену, рисунок тот же: не режется снова.
    file.build(&mut lib, &mut cache).unwrap();
    assert_eq!(lib.len(), 1);
    // Поменяли рисунок: перечитывается (другой размер файла — другой ключ).
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="20" height="10" fill="#f00"/><circle cx="5" cy="5" r="3"/></svg>"##,
    )
    .unwrap();
    let scene = file.build(&mut lib, &mut cache).unwrap();
    assert_eq!(scene.shapes, 2);
    // Рисунок стоит в предмете: сдвинут на at предмета.
    let first_x = |scene: &Scene| match scene.items[0] {
        SceneItem::Shape(s) => s.transform.translation().x,
        other => panic!("{other:?}"),
    };
    let at_zero = SceneFile::parse_in(
        &minimal(r#"nodes: [(pictures: [(svg: "pic.svg", height: 0.5)])]"#),
        Some(&dir),
    )
    .unwrap()
    .build(&mut lib, &mut cache)
    .unwrap();
    assert!((first_x(&scene) - first_x(&at_zero) - 0.5).abs() < 1e-9);
    // Ошибки по-русски: нет файла, нет фигуры, нет папки.
    let err = |t: &str, dir: Option<&std::path::Path>| {
        SceneFile::parse_in(&minimal(t), dir)
            .unwrap()
            .build(&mut library(), &mut ShapeCache::new())
            .unwrap_err()
            .message
    };
    let e = err(
        r#"nodes: [(pictures: [(svg: "нет.svg", height: 0.5)])]"#,
        Some(&dir),
    );
    assert!(e.contains("рисунок 1") && e.contains("не открыть"), "{e}");
    let e = err(
        r#"nodes: [(pictures: [(svg: "pic.svg", height: 0.5)])]"#,
        None,
    );
    assert!(e.contains("путь не от чего считать"), "{e}");
    // Полный путь в кавычках RON: `{:?}` удваивает обратные косые черты Windows.
    let motif = format!(
        "{:?}",
        format!("{EXAMPLE_DIR}/../assets/motif/morph.reyvec.json")
    );
    let e = err(
        &format!(r#"nodes: [(morphs: [(motif: {motif}, shape: "нет")])]"#),
        None,
    );
    assert!(
        e.contains("нет фигуры «нет»") && e.contains("«blob»"),
        "{e}"
    );
    let e = err(&format!(r#"nodes: [(morphs: [(motif: {motif})])]"#), None);
    assert!(e.contains("несколько фигур"), "{e}");
    let e = err(
        &format!(r#"nodes: [(morphs: [(motif: {motif}, shape: "blob", animation: "Прыг")])]"#),
        None,
    );
    assert!(
        e.contains("нет анимации «Прыг»") && e.contains("«Flow»"),
        "{e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn build(text: &str) -> crate::WorldFrame {
    SceneFile::parse(text)
        .unwrap()
        .build(&mut library(), &mut ShapeCache::new())
        .unwrap()
}

fn shape_at(scene: &Scene, i: usize) -> Instance {
    scene
        .items
        .iter()
        .filter_map(|it| match it {
            SceneItem::Shape(s) => Some(*s),
            _ => None,
        })
        .nth(i)
        .expect("фигура")
}

#[test]
fn children_move_with_parent() {
    // Стол в (1; 0), книги на нём в (0,5; 0,1), шар на книгах: всё складывается.
    let text = minimal(
        r##"nodes: [(name: "стол", at: (1.0, 0.0), children: [
            (name: "книги", at: (0.5, 0.1), shapes: [Circle(at: (0.0, 0.0), r: 0.1, color: "#fff")],
             lights: [Point(at: (0.0, 0.2), color: "#fff", reach: 1.0)],
             objects: [(parts: [Circle(at: (0.1, 0.0), r: 0.05)], color: "#fff")])
        ])]"##,
    );
    let scene = build(&text);
    let t = shape_at(&scene, 0).transform.as_coeffs();
    assert!(
        (t[4] - 1.5).abs() < 1e-9 && (t[5] - 0.1).abs() < 1e-9,
        "{t:?}"
    );
    assert_eq!(scene.lights[0].a, [1.5, 0.3]);
    let p = scene.objects[0].parts[0];
    assert!(
        (p.a[0] - 1.6).abs() < 1e-6 && (p.a[1] - 0.1).abs() < 1e-6,
        "{p:?}"
    );
}

#[test]
fn rotation_and_scale_reach_lights_and_objects() {
    // Предмет повёрнут на 90° и увеличен вдвое: точка (0,1; 0) уходит в (0; 0,2),
    // дальность света и толщина частей растут вдвое, солнце поворачивается.
    let text = minimal(
        r##"nodes: [(angle: 90, scale: 2.0,
            lights: [Point(at: (0.1, 0.0), color: "#fff", reach: 1.0, size: 0.05),
                     Sun(from: (1.0, 0.0), color: "#fff", reach: 1.0)],
            objects: [(parts: [Circle(at: (0.1, 0.0), r: 0.05)], blend: 0.02, color: "#fff")])]"##,
    );
    let scene = build(&text);
    let lamp = scene.lights[0];
    assert!(
        lamp.a[0].abs() < 1e-6 && (lamp.a[1] - 0.2).abs() < 1e-6,
        "{lamp:?}"
    );
    assert!((lamp.reach - 2.0).abs() < 1e-6 && (lamp.softness - 0.1).abs() < 1e-6);
    let sun = scene.lights[1];
    assert!(
        sun.a[0].abs() < 1e-6 && (sun.a[1] - 1.0).abs() < 1e-6,
        "{sun:?}"
    );
    assert!(
        (sun.reach - 1.0).abs() < 1e-6,
        "длина теней солнца от размера не зависит"
    );
    let o = &scene.objects[0];
    assert!((o.parts[0].r - 0.1).abs() < 1e-6 && (o.k - 0.04).abs() < 1e-6);
}

#[test]
fn depth_decides_what_is_on_top() {
    // В файле сначала красный, потом синий; у красного глубина больше — он поверх.
    let text = minimal(
        r##"nodes: [
            (depth: 2, shapes: [Circle(at: (0.0, 0.0), r: 0.1, color: "#ff0000")]),
            (depth: 1, shapes: [Circle(at: (0.0, 0.0), r: 0.2, color: "#0000ff")]),
        ]"##,
    );
    let scene = build(&text);
    assert!(shape_at(&scene, 0).tint.b > 0.9, "сначала синий (глубже)");
    assert!(shape_at(&scene, 1).tint.r > 0.9, "поверх красный");
}

#[test]
fn shadow_and_opacity_are_inherited() {
    // Тень и прозрачность родителя переходят к детям; ребёнок может отключить тень.
    let text = minimal(
        r##"nodes: [(shadow: true, opacity: 0.5,
            shapes: [Circle(at: (0.0, 0.0), r: 0.1, color: "#fff")],
            children: [
                (shapes: [Circle(at: (0.3, 0.0), r: 0.1, color: "#fff")]),
                (shadow: false, shapes: [Circle(at: (0.6, 0.0), r: 0.1, color: "#fff")]),
            ])]"##,
    );
    let scene = build(&text);
    let layers: Vec<(f32, bool)> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            SceneItem::BeginLayer {
                opacity,
                casts_shadow,
                ..
            } => Some((*opacity, *casts_shadow)),
            _ => None,
        })
        .collect();
    // Родитель с первым ребёнком — один слой с тенью, второй ребёнок — свой слой без тени.
    assert_eq!(layers, vec![(0.5, true), (0.5, false)]);
}

#[test]
fn old_layers_still_work() {
    // Файлы 5.1 со слоями читаются как раньше: два слоя с тенью и один без слоя.
    let text = minimal(
        r##"layers: [
            (shadow: true, shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.2), color: "#fff")]),
            (shadow: true, shapes: [Rect(at: (0.5, 0.0), size: (0.2, 0.2), color: "#fff")]),
            (shapes: [Rect(at: (1.0, 0.0), size: (0.2, 0.2), color: "#fff")]),
        ]"##,
    );
    let scene = build(&text);
    let begins = scene
        .items
        .iter()
        .filter(|i| {
            matches!(
                i,
                SceneItem::BeginLayer {
                    casts_shadow: true,
                    ..
                }
            )
        })
        .count();
    let ends = scene
        .items
        .iter()
        .filter(|i| matches!(i, SceneItem::EndLayer))
        .count();
    assert_eq!((begins, ends, scene.shapes), (2, 2, 3));
    assert!(matches!(scene.items.last(), Some(SceneItem::Shape(_))));
}

#[test]
fn limits_count_lights_inside_nodes() {
    let lamp = r##"Point(at: (0, 0), color: "#fff", reach: 1.0)"##;
    let some = vec![lamp; MAX_SCENE_LIGHTS / 2 + 1].join(", ");
    let text = minimal(&format!(
        "lights: [{some}], nodes: [(children: [(lights: [{some}])])]"
    ));
    let e = error(&text);
    assert!(
        e.message.contains(&format!("{}", MAX_SCENE_LIGHTS + 2)),
        "{e}"
    );
    let e = error(&minimal(
        r##"nodes: [(children: [(name: "свеча", scale: 0.0)])]"##,
    ));
    assert!(
        e.message.contains("«свеча»") && e.message.contains("scale"),
        "{e}"
    );
}

#[test]
fn moving_and_recoloring_adds_no_shapes() {
    let a = minimal(
        r##"layers: [(shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.2), color: "#ff0000")])]"##,
    );
    let b = minimal(
        r##"layers: [(shapes: [Rect(at: (0.7, -0.3), size: (0.5, 0.2), angle: 30.0, color: "#00ff0080")])]"##,
    );
    let mut lib = library();
    let mut cache = ShapeCache::new();
    SceneFile::parse(&a)
        .unwrap()
        .build(&mut lib, &mut cache)
        .unwrap();
    let scene = SceneFile::parse(&b)
        .unwrap()
        .build(&mut lib, &mut cache)
        .unwrap();
    assert_eq!(lib.len(), 1);
    let SceneItem::Shape(inst) = &scene.items[0] else {
        panic!("ждали фигуру");
    };
    assert!((inst.tint.a - 128.0 / 255.0).abs() < 1e-6);
    // Новый размер — новая форма.
    let c = minimal(
        r##"layers: [(shapes: [Rect(at: (0.0, 0.0), size: (0.6, 0.2), color: "#ff0000")])]"##,
    );
    SceneFile::parse(&c)
        .unwrap()
        .build(&mut lib, &mut cache)
        .unwrap();
    assert_eq!(lib.len(), 2);
}

#[test]
fn empty_scene_has_defaults() {
    let file = SceneFile::parse("(format: \"reyvec-scene\", version: 1)").unwrap();
    assert_eq!(file.background, Background::Plain);
    let scene = file.build(&mut library(), &mut ShapeCache::new()).unwrap();
    assert!(scene.items.is_empty() && scene.lights.is_empty() && scene.objects.is_empty());
    assert!((scene.ambient[0] - 0.06).abs() < 1e-6);
}

#[test]
fn notepad_bom_is_accepted() {
    let text = format!("\u{feff}{}", minimal(""));
    assert!(SceneFile::parse(&text).is_ok());
}

#[test]
fn colors_parse() {
    let c = Hex::parse("#ffffff").unwrap().0;
    assert!((c.r - 1.0).abs() < 1e-6 && (c.a - 1.0).abs() < 1e-6);
    assert!(Hex::parse("#fff").is_ok());
    assert!(Hex::parse("#ff000080").is_ok());
    assert!(Hex::parse("ff0000").is_err());
    assert!(Hex::parse("#ff00").is_err());
    assert!(Hex::parse("#gg0000").is_err());
}

#[test]
fn lights_and_objects_convert() {
    let text = minimal(
        r##"lights: [Sun(from: (0.0, 2.0), color: "#ffffff", power: 2.0, reach: 1.0)],
            objects: [(parts: [Capsule(from: (0.0, 0.0), to: (1.0, 0.0), r: 0.1)], color: "#ffffff", power: 3.0, glow: true)]"##,
    );
    let scene = SceneFile::parse(&text)
        .unwrap()
        .build(&mut library(), &mut ShapeCache::new())
        .unwrap();
    let sun = scene.lights[0];
    assert_eq!(sun.kind, LightKind::Directional);
    assert_eq!(sun.a, [0.0, 1.0]);
    assert!((sun.color[0] - 2.0).abs() < 1e-5);
    assert!((sun.softness - 0.02).abs() < 1e-6);
    let o = &scene.objects[0];
    assert_eq!(o.parts[0].b, [1.0, 0.0]);
    assert!((o.color[0] - 3.0).abs() < 1e-5 && (o.color[3] - 1.0).abs() < 1e-6);
    assert!((o.k - 0.04).abs() < 1e-6);
}

fn error(text: &str) -> SceneError {
    SceneFile::parse(text).expect_err("ждали ошибку")
}

#[test]
fn errors_point_to_line_in_russian() {
    let e =
        error("(\n  format: \"reyvec-scene\",\n  version: 1,\n  lights: [Lamp(at: (0, 0))],\n)");
    assert_eq!(e.line, Some(4));
    assert!(
        e.message.contains("Lamp") && e.message.contains("`Point`"),
        "{e}"
    );
    assert!(e.to_string().starts_with("строка 4"), "{e}");

    let e = error(&minimal(
        r##"layers: [(shapes: [Circle(at: (0, 0), color: "#fff")])]"##,
    ));
    assert!(e.message.contains("`r`"), "{e}");

    let e = error(&minimal(
        r##"layers: [(shapes: [Circle(at: (0, 0), r: 0.1, colour: "#fff")])]"##,
    ));
    assert!(e.message.contains("colour"), "{e}");

    let e = error(&minimal(
        r##"layers: [(shapes: [Circle(at: (0, 0), r: 0.1, color: "red")])]"##,
    ));
    assert!(e.message.contains("#rrggbb"), "{e}");

    let e = error(&minimal("layers: [(shapes: []"));
    assert!(e.line.is_some(), "{e}");
}

#[test]
fn checks_catch_bad_numbers() {
    let e = error("(format: \"svg\", version: 1)");
    assert!(e.message.contains("reyvec-scene"), "{e}");
    let e = error("(format: \"reyvec-scene\", version: 7)");
    assert!(e.message.contains('7'), "{e}");
    let e = error(&minimal(
        r##"layers: [(name: "пол", shapes: [Circle(at: (0, 0), r: -1.0, color: "#fff")])]"##,
    ));
    assert!(
        e.message.contains("«пол»") && e.message.contains("фигура 1"),
        "{e}"
    );
    let e = error(&minimal(
        r##"layers: [(shapes: [Polygon(points: [(0, 0), (1, 0)], color: "#fff")])]"##,
    ));
    assert!(e.message.contains("3"), "{e}");
    let e = error(&minimal(
        r##"layers: [(shapes: [Path(svg: "M 0 0 X", color: "#fff")])]"##,
    ));
    assert!(e.message.contains("svg"), "{e}");
    let lamp = r##"Point(at: (0, 0), color: "#fff", reach: 1.0)"##;
    // Больше 16 источников в сцене можно (в кадр идут только те, что на экране, 5.5в),
    // больше MAX_SCENE_LIGHTS — нет.
    let many = vec![lamp; MAX_LIGHTS + 1].join(", ");
    assert!(SceneFile::parse(&minimal(&format!("lights: [{many}]"))).is_ok());
    let many = vec![lamp; MAX_SCENE_LIGHTS + 1].join(", ");
    let e = error(&minimal(&format!("lights: [{many}]")));
    assert!(e.message.contains("1024"), "{e}");
    let circle = "Circle(at: (0, 0), r: 0.1)";
    let parts = vec![circle; MAX_PARTS + 1].join(", ");
    let e = error(&minimal(&format!(
        r##"objects: [(parts: [{parts}], color: "#fff")]"##
    )));
    assert!(e.message.contains("128"), "{e}");
    let e = error(&minimal(r##"objects: [(parts: [], color: "#fff")]"##));
    assert!(e.message.contains("SDF-объект 1"), "{e}");
}

#[test]
fn watcher_sees_saves() {
    let dir = std::env::temp_dir().join(format!("reyvec-scene-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("scene.ron");
    std::fs::write(&path, minimal("")).unwrap();
    let mut watcher = SceneWatcher::new(&path).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(watcher.poll().is_none());
    std::fs::write(&path, minimal("background: Lab")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = loop {
        if let Some(t) = watcher.poll() {
            break t.unwrap();
        }
        assert!(Instant::now() < deadline, "сохранение не замечено");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(text.contains("Lab"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ар.4г-2: правка модели, которую сцена брала через хранилище, перечитывает сцену, даже
/// если модели ещё нет на диске (сцена ссылается на неё, потом её создали); модель,
/// которую сцена не брала, — нет.
#[test]
fn watcher_with_models_sees_model_saves() {
    let dir = std::env::temp_dir().join(format!("reyvec-space-watch-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("models")).unwrap();
    let path = dir.join("space.rspace");
    std::fs::write(&path, "текст сцены").unwrap();
    let assets = reyvec_assets::Assets::with_workers(0);
    // Сцена взяла `machine.glb`, которого ещё нет: в хранилище запись с ошибкой.
    let taken = dir.join("models").join("machine.glb");
    let _ = assets.load_now::<reyvec_space::models::GltfLoader>(&taken);
    let mut watcher = SceneWatcher::with_assets(&path, true, assets).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(watcher.poll().is_none());
    // Чужие файлы и модель, которую сцена не брала, не в счёт.
    std::fs::write(dir.join("заметки.txt"), "x").unwrap();
    std::fs::write(dir.join("models").join("chuzhaya.glb"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(watcher.poll().is_none(), "модель, которую сцена не брала");
    std::fs::write(&taken, "x").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = loop {
        if let Some(t) = watcher.poll() {
            break t.unwrap();
        }
        assert!(Instant::now() < deadline, "сохранение модели не замечено");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(text, "текст сцены");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Кб.4: правка набора блоков (`.rkit`) перестраивает уровень в песочнице, как правка
/// модели.
#[test]
fn watcher_with_models_sees_kit_saves() {
    let dir = std::env::temp_dir().join(format!("reyvec-kit-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("наборы")).unwrap();
    let path = dir.join("space.rspace");
    std::fs::write(&path, "текст сцены").unwrap();
    let mut watcher = SceneWatcher::with_models(&path).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(watcher.poll().is_none());
    std::fs::write(dir.join("наборы").join("склад.rkit"), "x").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = loop {
        if let Some(t) = watcher.poll() {
            break t.unwrap();
        }
        assert!(Instant::now() < deadline, "правка набора не замечена");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(text, "текст сцены");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ар.4г: файл, который сцена прочитала вне своей папки (модель из общей библиотеки),
/// тоже перечитывает сцену; чужой файл рядом с ним — нет.
#[test]
fn watcher_sees_files_the_scene_read_elsewhere() {
    let root = std::env::temp_dir().join(format!("reyvec-files-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("сцена")).unwrap();
    std::fs::create_dir_all(root.join("библиотека")).unwrap();
    let path = root.join("сцена").join("space.rspace");
    std::fs::write(&path, "текст сцены").unwrap();
    let model = root.join("библиотека").join("бочка.rshape");
    std::fs::write(&model, "модель").unwrap();
    let assets = reyvec_assets::Assets::with_workers(0);
    let mut watcher = SceneWatcher::with_assets(&path, true, assets).unwrap();
    watcher.set_files(std::slice::from_ref(&model));
    std::thread::sleep(Duration::from_millis(200));
    std::fs::write(root.join("библиотека").join("заметки.txt"), "x").unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(watcher.poll().is_none(), "чужой файл — не правка сцены");
    std::fs::write(&model, "модель новая").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = loop {
        if let Some(t) = watcher.poll() {
            break t.unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "правка модели вне папки не замечена"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(text, "текст сцены");
    let _ = std::fs::remove_dir_all(&root);
}

/// Мост с IsoClay (С.3б): черновик модели появился, поменялся или пропал — сцена 3D
/// перечитывается; обновление замка (раз в 3 с) сцену не трогает.
#[test]
fn watcher_with_models_sees_live_drafts() {
    let dir = std::env::temp_dir().join(format!("reyvec-live-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).unwrap();
    let path = dir.join("space.rspace");
    std::fs::write(&path, "текст сцены").unwrap();
    let model = dir.join("models").join("бочка.rshape");
    std::fs::write(&model, "модель").unwrap();
    let mut watcher = SceneWatcher::with_models(&path).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(watcher.poll().is_none());
    let wait = |w: &mut SceneWatcher, what: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(t) = w.poll() {
                break t.unwrap();
            }
            assert!(Instant::now() < deadline, "{what} не замечено");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let lock = reyvec_sdf::model_live::lock_path(&model);
    let live = reyvec_sdf::model_live::live_path(&model);
    std::fs::write(&lock, "замок").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(watcher.poll().is_none(), "замок — не правка модели");
    std::fs::write(&live, "черновик").unwrap();
    assert_eq!(wait(&mut watcher, "появление черновика"), "текст сцены");
    std::fs::remove_file(&live).unwrap();
    wait(&mut watcher, "удаление черновика");
    let _ = std::fs::remove_dir_all(&dir);
}

fn world(text: &str) -> SceneWorld {
    let file = SceneFile::parse(text).unwrap();
    let mut lib = library();
    SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap()
}

#[test]
fn motion_moves_children_over_time() {
    // Маятник: точка подвеса в (0; 1), лампа на 0,5 ниже, качается на 30° за 4 с.
    // Через 1 с (четверть периода) отклонение наибольшее: лампа уходит вправо.
    let text = minimal(
        r##"nodes: [(at: (0.0, 1.0), swing: (angle: 30, period: 4.0),
            lights: [Point(at: (0.0, -0.5), color: "#fff", reach: 1.0)])]"##,
    );
    let mut w = world(&text);
    w.update_at(0.0);
    let a = w.snapshot().lights[0].a;
    assert!(a[0].abs() < 1e-6 && (a[1] - 0.5).abs() < 1e-6, "{a:?}");
    w.update_at(1.0);
    let a = w.snapshot().lights[0].a;
    assert!((a[0] - 0.25).abs() < 1e-5, "sin 30° · 0,5 = 0,25: {a:?}");
    // Вращение и покачивание.
    let text = minimal(
        r##"nodes: [(spin: 90, bob: (by: (0.0, 0.1), period: 2.0),
            shapes: [Circle(at: (0.5, 0.0), r: 0.05, color: "#fff")])]"##,
    );
    let mut w = world(&text);
    w.update_at(0.5);
    // Через 0,5 с: повернулся на 45°, поднялся на 0,1 (четверть периода покачивания).
    let t = shape_at(&w.snapshot(), 0).transform.as_coeffs();
    let r = 0.5 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (t[4] - r).abs() < 1e-6 && (t[5] - r - 0.1).abs() < 1e-6,
        "{t:?}"
    );
}

/// Список кадра буквами: S фигура, D{ … } движущиеся, L( … ) слой.
fn marks(items: &[SceneItem]) -> String {
    items
        .iter()
        .map(|i| match i {
            SceneItem::Shape(_) => "S",
            SceneItem::Text(_) => "T",
            SceneItem::Image(_) => "I",
            SceneItem::BeginLayer { .. } => "L(",
            SceneItem::EndLayer => ")",
            SceneItem::BeginMask { .. } => "M[",
            SceneItem::EndMask => "]",
            SceneItem::BeginDynamic => "D{",
            SceneItem::EndDynamic => "}",
            SceneItem::Parallax(_) => "P",
        })
        .collect()
}

/// Дм.8ж: дальний фон и его дети помечены дальностью, после них — снова `[1, 1]`;
/// дальность у предмета с твёрдым — ошибка файла.
#[test]
fn parallax_marks_far_things_and_their_children() {
    let text = minimal(
        r##"nodes: [
            (name: "небо", depth: -3.0, parallax: (0.0, 0.0), shapes: [Rect(at: (0.0, 0.0), size: (9.0, 4.0), color: "#468")]),
            (name: "горы", depth: -2.0, parallax: (0.3, 0.8), children: [
                (shapes: [Circle(at: (1.0, 0.0), r: 0.5, color: "#246")])]),
            (depth: 0.0, shapes: [Rect(at: (0.0, -1.0), size: (9.0, 0.2), color: "#fff")]),
        ]"##,
    );
    let mut w = world(&text);
    w.update_at(0.1);
    let scene = w.snapshot();
    assert_eq!(marks(&scene.items), "PSPSPS");
    let far: Vec<[f32; 2]> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            SceneItem::Parallax(f) => Some(*f),
            _ => None,
        })
        .collect();
    assert_eq!(far, [[0.0, 0.0], [0.3, 0.8], [1.0, 1.0]]);
    let bad = minimal(
        r##"nodes: [(parallax: (0.5, 1.0), solids: [(at: (0.0, 0.0), size: (1.0, 0.2))])]"##,
    );
    let err = SceneFile::parse(&bad).unwrap_err().to_string();
    assert!(err.contains("parallax"), "{err}");
}

#[test]
fn moving_things_are_marked_in_the_snapshot() {
    // Неподвижная полка, лифт (покачивание) с твёрдой площадкой и ещё одна неподвижная
    // фигура поверх: метки окружают только лифт, твёрдое помечено так же.
    let text = minimal(
        r##"nodes: [
            (depth: 0.0, shapes: [Rect(at: (0.0, 0.0), size: (1.0, 0.2), color: "#fff", solid: true)]),
            (depth: 1.0, bob: (by: (0.0, 0.5), period: 2.0), children: [
                (shapes: [Rect(at: (2.0, 0.0), size: (1.0, 0.1), color: "#888", solid: true),
                          Circle(at: (2.0, 0.3), r: 0.05, color: "#888")])]),
            (depth: 2.0, shapes: [Circle(at: (-2.0, 0.0), r: 0.1, color: "#f00")]),
        ]"##,
    );
    let mut w = world(&text);
    w.update_at(0.25);
    let scene = w.snapshot();
    assert_eq!(marks(&scene.items), "SD{SS}S");
    assert_eq!(scene.solids.len(), 2);
    assert_eq!(scene.solids_dynamic.len(), 2);
    let lift = scene
        .solids
        .iter()
        .position(|c| c.aabb.min[0] > 1.0)
        .expect("площадка лифта");
    assert!(scene.solids_dynamic[lift]);
    assert!(!scene.solids_dynamic[1 - lift]);

    // Номер мира один на все снимки мира и новый у нового мира; у пустой сцены — 0.
    let first = scene.generation;
    assert_ne!(first, 0);
    w.update_at(0.5);
    assert_eq!(w.snapshot().generation, first);
    assert_ne!(world(&text).snapshot().generation, first);
    assert_eq!(Scene::default().generation, 0);
}

#[test]
fn example_scene_marks_the_hero_and_the_lift() {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let scene = file.build(&mut library(), &mut ShapeCache::new()).unwrap();
    let mut depth = 0;
    let (mut moving, mut still) = (0, 0);
    for item in &scene.items {
        match item {
            SceneItem::BeginDynamic => {
                assert_eq!(depth, 0, "метки не вкладываются");
                depth += 1;
            }
            SceneItem::EndDynamic => {
                assert_eq!(depth, 1, "конец без начала");
                depth -= 1;
            }
            SceneItem::Shape(_) if depth > 0 => moving += 1,
            SceneItem::Shape(_) => still += 1,
            _ => {}
        }
    }
    assert_eq!(depth, 0, "метки закрыты");
    // Герой, лифт, стрелки часов, лампа, шар, монеты со скриптами — подвижные; мебель,
    // стены и пол — нет, и их больше.
    assert!(moving >= 17, "{moving} подвижных");
    assert!(still > moving, "{still} неподвижных, {moving} подвижных");
    // Площадка лифта — единственное движущееся твёрдое первой комнаты.
    let lift: Vec<_> = (0..scene.solids.len())
        .filter(|&i| scene.solids_dynamic[i])
        .collect();
    assert!(!lift.is_empty(), "лифт помечен");
    assert!(lift.len() < scene.solids.len() / 4, "{lift:?}");
}

#[test]
fn bad_motion_is_reported() {
    let e = error(&minimal(
        r##"nodes: [(name: "лампа", swing: (angle: 10, period: 0))]"##,
    ));
    assert!(
        e.message.contains("«лампа»") && e.message.contains("period"),
        "{e}"
    );
    let e = error(&minimal(r##"nodes: [(swing: (angle: 10))]"##));
    assert!(e.message.contains("period"), "{e}");
}

#[test]
fn lerp_goes_between_snapshots() {
    let text = minimal(
        r##"nodes: [(bob: (by: (1.0, 0.0), period: 4.0),
            shapes: [Circle(at: (0.0, 0.0), r: 0.05, color: "#fff")],
            lights: [Point(at: (0.0, 0.0), color: "#fff", reach: 1.0)],
            objects: [(parts: [Circle(at: (0.0, 0.0), r: 0.05)], color: "#fff")])]"##,
    );
    let mut w = world(&text);
    w.update_at(0.0);
    let a = w.snapshot();
    w.update_at(1.0);
    let b = w.snapshot();
    let m = Scene::lerp(&a, &b, 0.25);
    assert!((shape_at(&m, 0).transform.as_coeffs()[4] - 0.25).abs() < 1e-9);
    assert!((m.lights[0].a[0] - 0.25).abs() < 1e-6);
    assert!((m.objects[0].parts[0].a[0] - 0.25).abs() < 1e-6);
    // Снимки разного устройства (сменился файл): берётся новый.
    let other = build(&minimal(""));
    assert_eq!(Scene::lerp(&a, &other, 0.5).shapes, 0);
}

#[test]
fn logic_thread_steps_and_takes_new_worlds() {
    let text = minimal(
        r##"nodes: [(spin: 60, shapes: [Rect(at: (0.5, 0.0), size: (0.1, 0.1), color: "#fff")])]"##,
    );
    let logic = SceneLogic::start(world(&text), 0.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while logic.steps() < 6 {
        assert!(Instant::now() < deadline, "логика не шагает");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Фигура повернулась: x уже не 0,5.
    let t = shape_at(&logic.frame(Instant::now()), 0)
        .transform
        .as_coeffs();
    assert!(t[4] < 0.4999, "{t:?}");
    // Новый мир без фигур.
    logic.replace(world(&minimal("")));
    let steps = logic.steps();
    while logic.steps() < steps + 3 {
        assert!(Instant::now() < deadline, "логика не шагает");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(logic.frame(Instant::now()).shapes, 0);
    assert!(logic.step_ms() < 50.0);
}

#[test]
fn prepared_scene_needs_no_cutting_on_the_frame_thread() {
    // Сразу: эталон.
    let mut lib = library();
    let mut cache = ShapeCache::new();
    let direct = SceneFile::parse_in(EXAMPLE, example_dir())
        .unwrap()
        .build(&mut lib, &mut cache)
        .unwrap();
    // В фоне: нарезка в пачку, потом только положить.
    let mut lib2 = library();
    let mut cache2 = ShapeCache::new();
    let prepared =
        SceneFile::prepare(EXAMPLE, example_dir(), lib2.tessellator(), &cache2.keys()).unwrap();
    assert_eq!(prepared.new_shapes(), lib.len());
    assert_eq!(prepared.new_files(), cache.files());
    assert!(lib2.is_empty(), "prepare не трогает набор");
    let mut world = prepared.finish(&mut lib2, &mut cache2).unwrap();
    assert_eq!(lib2.len(), lib.len(), "finish ничего не режет сверх пачки");
    world.update();
    assert_eq!(world.snapshot().items, direct.items);
    // Второй раз знакомые формы не режутся вовсе.
    let again =
        SceneFile::prepare(EXAMPLE, example_dir(), lib2.tessellator(), &cache2.keys()).unwrap();
    assert_eq!(again.new_shapes(), 0);
    again.finish(&mut lib2, &mut cache2).unwrap();
    assert_eq!(lib2.len(), lib.len());
    // Ошибка разбора приходит из фона с той же строкой.
    let err = SceneFile::prepare("(format: 1", None, lib2.tessellator(), &HashSet::new())
        .err()
        .unwrap();
    assert_eq!(err.line, Some(1));
}

const LEVEL: &str = r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "ящик", at: (0.6, -0.7), shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.2), color: "#a06030", solid: true)]),
    (name: "герой", at: (0.0, 0.0), depth: 2, player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
]"##;

/// Мир прогоняется шагами логики по 1/60 секунды.
fn steps(w: &mut SceneWorld, from: usize, n: usize) -> usize {
    for i in from..from + n {
        w.update_at(i as f64 / 60.0);
    }
    from + n
}

#[test]
fn player_falls_onto_floor_and_runs_into_a_solid_box() {
    let mut w = world(&minimal(LEVEL));
    let t = steps(&mut w, 0, 90);
    let p = w.snapshot().player.expect("персонаж есть в снимке");
    assert!(p.on_ground);
    // Низ персонажа (половина высоты 0,1) на верху пола (-0,8).
    assert!((p.at[1] - -0.7).abs() < 3e-4, "{:?}", p.at);
    assert_eq!(p.solids, 2);
    // Бежим вправо и упираемся в ящик: его левый край 0,5, половина ширины героя 0,05.
    w.set_input(reyvec_game::InputFrame::new(
        &[reyvec_game::Action::Right],
        &[],
    ));
    steps(&mut w, t, 120);
    let p = w.snapshot().player.unwrap();
    assert!((p.at[0] - 0.45).abs() < 1e-4, "{:?}", p.at);
    // Фигура героя едет вместе с ним.
    let s = w.snapshot();
    let hero = s
        .items
        .iter()
        .rev()
        .find_map(|i| match i {
            SceneItem::Shape(s) => Some(s.transform.as_coeffs()),
            _ => None,
        })
        .unwrap();
    assert!((hero[4] - 0.45).abs() < 1e-4, "{hero:?}");
}

#[test]
fn player_jumps_onto_the_box() {
    let mut w = world(&minimal(LEVEL));
    let mut t = steps(&mut w, 0, 60);
    use reyvec_game::{Action, InputFrame};
    // Прыжок с места, а над ящиком — вправо, пока не окажемся над его серединой.
    w.set_input(InputFrame::new(&[], &[Action::Jump]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[Action::Jump], &[]));
    t = steps(&mut w, t, 3);
    w.set_input(InputFrame::new(&[Action::Right, Action::Jump], &[]));
    while w.snapshot().player.unwrap().at[0] < 0.5 {
        t = steps(&mut w, t, 1);
        assert!(t < 400);
    }
    w.set_input(InputFrame::new(&[Action::Left], &[]));
    t = steps(&mut w, t, 4);
    w.set_input(InputFrame::new(&[], &[]));
    steps(&mut w, t, 60);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground);
    // Стоит на ящике (верх -0,6) — на 0,2 выше пола.
    assert!((p.at[1] - -0.5).abs() < 3e-4, "{:?}", p.at);
}

#[test]
fn player_looks_left_by_mirroring() {
    let mut w = world(&minimal(LEVEL));
    let t = steps(&mut w, 0, 30);
    w.set_input(reyvec_game::InputFrame::new(
        &[reyvec_game::Action::Left],
        &[],
    ));
    steps(&mut w, t, 5);
    let s = w.snapshot();
    let hero = s
        .items
        .iter()
        .rev()
        .find_map(|i| match i {
            SceneItem::Shape(s) => Some(s.transform.as_coeffs()),
            _ => None,
        })
        .unwrap();
    assert!(hero[0] < 0.0, "{hero:?}");
}

#[test]
fn player_that_falls_out_comes_back_to_spawn() {
    let mut w = world(&minimal(
        r##"nodes: [(name: "герой", at: (0.3, 0.0), player: ())]"##,
    ));
    steps(&mut w, 0, 200);
    let p = w.snapshot().player.unwrap();
    assert!(p.at[1] > -5.0, "{:?}", p.at);
}

#[test]
fn player_keeps_place_when_scene_file_is_saved() {
    let mut w = world(&minimal(LEVEL));
    let t = steps(&mut w, 0, 60);
    w.set_input(reyvec_game::InputFrame::new(
        &[reyvec_game::Action::Right],
        &[],
    ));
    steps(&mut w, t, 10);
    let body = w.player_body().unwrap();
    let mut new = world(&minimal(LEVEL));
    new.set_player_body(body);
    new.update_at(0.0);
    let p = new.snapshot().player.unwrap();
    assert!((f64::from(p.at[0]) - body.pos[0]).abs() < 1e-6);
    assert!(p.at[0] > 0.01);
}

#[test]
fn player_errors_are_in_russian() {
    let nested = minimal(r##"nodes: [(children: [(player: ())])]"##);
    let e = SceneFile::parse(&nested).unwrap_err().to_string();
    assert!(e.contains("верхнего уровня"), "{e}");
    // Двое героев можно (9.13б), больше восьми — нет (up_to_eight_heroes_in_a_scene).
    let two = minimal(r##"nodes: [(player: ()), (player: ())]"##);
    assert!(SceneFile::parse(&two).is_ok());
    let bad = minimal(r##"nodes: [(player: (speed: -1))]"##);
    let e = SceneFile::parse(&bad).unwrap_err().to_string();
    assert!(e.contains("speed"), "{e}");
}

#[test]
fn logic_thread_takes_input() {
    let mut text = minimal(LEVEL);
    text = text.replace("at: (0.0, 0.0), depth: 2", "at: (-1.0, -0.7), depth: 2");
    let logic = SceneLogic::start(world(&text), 0.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    logic.set_action(reyvec_game::Action::Right, true);
    while logic.frame(Instant::now()).player.unwrap().at[0] < -0.8 {
        assert!(Instant::now() < deadline, "персонаж не бежит");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(logic.input_ms().is_some());
    // Снимок помнит, какое нажатие уже взято в шаг: по нему кадр меряет задержку (6.3).
    let stamp = logic.frame(Instant::now()).input_stamp;
    assert_ne!(stamp, 0);
    assert!(logic.press_age_ms(stamp) > 0.0);
    logic.set_action(reyvec_game::Action::Right, false);
}

/// Ведомые часы (Бп.1): поток шагает ровно по данному времени игры, а не по настенным
/// часам; на паузе время уходит без шагов.
#[test]
fn driven_logic_steps_by_given_time() {
    let logic = SceneLogic::start(world(&minimal(LEVEL)), 0.0);
    logic.drive(true);
    // Настенное время идёт, а шагов без данного времени нет.
    std::thread::sleep(Duration::from_millis(100));
    let before = logic.steps();
    assert!(before <= 6, "до ведомых часов успело {before} шагов");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        logic.steps(),
        before,
        "без данного времени поток шагает сам"
    );
    let step = crate::logic::STEP.as_secs_f64();
    // Десять кадров по полтора шага — пятнадцать шагов, остаток копится.
    for _ in 0..10 {
        logic.advance(step * 1.5);
        assert!(
            logic.catch_up(Duration::from_secs(5)),
            "поток не догнал часы"
        );
    }
    assert_eq!(logic.steps(), before + 15);
    // Пауза: время уходит, шагов нет, и после неё поток не догоняет пропущенное.
    logic.set_paused(true);
    logic.advance(step * 30.0);
    assert!(logic.catch_up(Duration::from_secs(5)));
    assert_eq!(logic.steps(), before + 15);
    logic.set_paused(false);
    logic.advance(step);
    assert!(logic.catch_up(Duration::from_secs(5)));
    assert_eq!(logic.steps(), before + 16);
    // Снова живые часы: поток шагает сам.
    logic.drive(false);
    let deadline = Instant::now() + Duration::from_secs(5);
    while logic.steps() < before + 20 {
        assert!(Instant::now() < deadline, "живые часы не вернулись");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Простой «игрок» для проверки уровня: бежит к `x`, прыгает, когда упёрся. Возвращает
/// место героя, когда он остановился у цели (или после `limit` шагов).
fn walk_to(w: &mut SceneWorld, t: &mut usize, x: f32, limit: usize) -> PlayerView {
    use reyvec_game::{Action, InputFrame};
    let mut last = w.snapshot().player.unwrap();
    for _ in 0..limit {
        let dir = if x > last.at[0] {
            Action::Right
        } else {
            Action::Left
        };
        if (last.at[0] - x).abs() < 0.02 {
            w.set_input(InputFrame::new(&[], &[]));
            *t = steps(w, *t, 40);
            return w.snapshot().player.unwrap();
        }
        // Кузнец в коридоре (Сю.7) заговаривает с проходящим героем: тест кладёт трубку
        // (кузнец не заговорит снова, пока герой не отойдёт).
        if let Some(s) = w.story() {
            s.lock().unwrap().stop();
        }
        let stuck = last.on_ground && last.vel[0].abs() < 0.01;
        let input = if stuck {
            InputFrame::new(&[dir], &[Action::Jump])
        } else {
            InputFrame::new(&[dir, Action::Jump], &[])
        };
        w.set_input(input);
        *t = steps(w, *t, 1);
        last = w.snapshot().player.unwrap();
    }
    last
}

#[test]
fn hero_of_the_example_climbs_crates_onto_the_shelf() {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 60);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground && (p.at[1] - -0.64).abs() < 1e-3, "{p:?}");
    // На высокий ящик (верх -0,28).
    let p = walk_to(&mut w, &mut t, 1.85, 600);
    assert!((p.at[1] - -0.14).abs() < 1e-3, "на ящике: {p:?}");
    // С ящика на полку (верх 0,22).
    let p = walk_to(&mut w, &mut t, 1.3, 600);
    assert!((p.at[1] - 0.36).abs() < 1e-3, "на полке: {p:?}");
    // В конце коридора — стена: дальше x ≈ 11,2 не пройти.
    let p = walk_to(&mut w, &mut t, 12.0, 3000);
    assert!(p.at[0] < 11.21 && p.at[0] > 10.5, "у стены: {p:?}");
}

#[test]
fn platforms_hold_from_above_and_lifts_carry() {
    use reyvec_game::{Action, InputFrame};
    let text = minimal(
        r##"nodes: [
        (solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
        (name: "доска", at: (0.0, -0.45), shapes: [Rect(at: (0.0, 0.0), size: (1.0, 0.04), color: "#fff", oneway: true)]),
        (name: "лифт", at: (1.5, -0.3), bob: (by: (0.0, 0.25), period: 2.0),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.04), color: "#fff", solid: true)]),
        (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2))),
    ]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 30);
    // Прыжок с пола сквозь доску снизу — и на ней стоим (верх доски -0,43).
    w.set_input(InputFrame::new(&[], &[Action::Jump]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[Action::Jump], &[]));
    t = steps(&mut w, t, 60);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground && (p.at[1] - -0.33).abs() < 1e-3, "{p:?}");
    // Вниз + прыжок — обратно на пол.
    w.set_input(InputFrame::new(&[Action::Down], &[Action::Jump]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 60);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground && (p.at[1] - -0.7).abs() < 1e-3, "{p:?}");
    // Ставим героя над лифтом: встаёт на него и ездит с ним вверх-вниз.
    let mut body = w.player_body().unwrap();
    body.pos = [1.5, 0.2];
    w.set_player_body(body);
    t = steps(&mut w, t, 60);
    assert!(w.snapshot().player.unwrap().on_ground);
    let mut ys = Vec::new();
    for _ in 0..120 {
        t = steps(&mut w, t, 1);
        let p = w.snapshot().player.unwrap();
        assert!(p.on_ground, "упал с лифта: {p:?}");
        ys.push(p.at[1]);
    }
    let (lo, hi) = ys
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
    assert!(hi - lo > 0.4, "лифт возит героя: {lo}..{hi}");
}

#[test]
fn hero_of_the_example_wall_jumps_up_to_the_reward() {
    use reyvec_game::{Action, InputFrame};
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 30);
    // Ставим героя у колодца и забегаем в щель под столбом.
    let mut body = w.player_body().unwrap();
    body.pos = [10.4, -0.64];
    w.set_player_body(body);
    let p = walk_to(&mut w, &mut t, 11.15, 600);
    assert!(p.on_ground && p.at[0] > 11.0, "в щели: {p:?}");
    // Прыжки от стены: к правой стене, оттолкнулись, к левой, оттолкнулись...
    let mut dir = Action::Right;
    w.set_input(InputFrame::new(&[dir], &[Action::Jump]));
    t = steps(&mut w, t, 1);
    let mut top = p.at[1];
    for _ in 0..600 {
        let p = w.snapshot().player.unwrap();
        top = top.max(p.at[1]);
        if p.at[1] > 0.95 {
            break;
        }
        let at_wall = !p.on_ground && p.vel[0] == 0.0;
        if at_wall {
            dir = if dir == Action::Right {
                Action::Left
            } else {
                Action::Right
            };
            w.set_input(InputFrame::new(&[dir], &[Action::Jump]));
        } else {
            w.set_input(InputFrame::new(&[dir, Action::Jump], &[]));
        }
        t = steps(&mut w, t, 1);
    }
    assert!(top > 0.95, "выше столба не забрался: {top}");
    // Наверху — влево на столб, к награде (верх столба 0,75).
    let p = walk_to(&mut w, &mut t, 10.9, 300);
    assert!(
        p.on_ground && (p.at[1] - 0.89).abs() < 1e-3,
        "на столбе: {p:?}"
    );
}

/// Держит ввод `held` (и `pressed` на первом шаге), пока `done` не скажет «хватит» или не
/// пройдёт `limit` шагов; `each` видит героя после каждого шага.
fn hold_until(
    w: &mut SceneWorld,
    t: &mut usize,
    held: &[reyvec_game::Action],
    pressed: &[reyvec_game::Action],
    limit: usize,
    mut each: impl FnMut(&PlayerView) -> bool,
) -> PlayerView {
    use reyvec_game::InputFrame;
    w.set_input(InputFrame::new(held, pressed));
    for _ in 0..limit {
        *t = steps(w, *t, 1);
        w.set_input(InputFrame::new(held, &[]));
        let p = w.snapshot().player.unwrap();
        if each(&p) {
            return p;
        }
    }
    w.snapshot().player.unwrap()
}

#[test]
fn hero_of_the_example_crosses_the_ledges() {
    use reyvec_game::Action::{Jump, Left, Right, Up};
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 30);
    // Высота середины героя, стоящего на высоте `y` (половина роста 0,14).
    let on = |y: f32| y + 0.14;
    let floor = -0.78;
    // На верху стены колодца (0,9) и вниз к уступам.
    let mut body = w.player_body().unwrap();
    body.pos = [11.35, 1.1];
    w.set_player_body(body);
    t = steps(&mut w, t, 40);
    let p = w.snapshot().player.unwrap();
    assert!(
        p.on_ground && (p.at[1] - on(0.9)).abs() < 1e-3,
        "на стене: {p:?}"
    );
    // Со стены на доску (0,4), с неё на склон холма, через площадку (0,3) и вниз:
    // с площадки до пола не отрываясь от земли.
    let mut top = f32::MIN;
    let p = hold_until(&mut w, &mut t, &[Right], &[], 600, |p| {
        if p.at[0] > 12.8 {
            assert!(p.on_ground, "оторвался на холме: {p:?}");
            top = top.max(p.at[1]);
        }
        p.at[0] > 13.6
    });
    assert!(p.at[0] > 13.6);
    assert!((p.at[1] - on(floor)).abs() < 1e-3, "за холмом: {p:?}");
    assert!(
        (top - on(floor + 0.3)).abs() < 1e-3,
        "площадка холма: {top}"
    );

    // Высокий блок (верх на 0,7 над полом) выше прыжка: повиснуть на краю и забраться.
    let p = hold_until(&mut w, &mut t, &[Right], &[], 200, |p| p.vel[0] == 0.0);
    assert!(p.on_ground && p.at[0] < 13.93, "у блока: {p:?}");
    let p = hold_until(&mut w, &mut t, &[Right, Jump], &[Jump], 120, |p| p.hanging);
    assert!(p.hanging, "не повис: {p:?}");
    let ledge = floor + 0.7;
    assert!(
        (p.at[1] + 0.14 - (ledge + 0.02)).abs() < 1e-3,
        "руки на краю: {p:?}"
    );
    // Висит, пока не нажмёшь вверх.
    let p = hold_until(&mut w, &mut t, &[Right], &[], 60, |_| false);
    assert!(p.hanging);
    let p = hold_until(&mut w, &mut t, &[Up], &[Up], 30, |p| p.on_ground);
    assert!(
        p.on_ground && !p.hanging && (p.at[1] - on(ledge)).abs() < 1e-3,
        "наверху блока: {p:?}"
    );

    // Длинный спуск по склону: прижимается, а не скачет ступеньками.
    let p = hold_until(&mut w, &mut t, &[Right], &[], 200, |p| p.at[0] > 14.4);
    assert!(p.on_ground);
    let p = hold_until(&mut w, &mut t, &[Right], &[], 400, |p| {
        assert!(p.on_ground, "оторвался на спуске: {p:?}");
        p.at[0] > 15.2
    });
    assert!((p.at[1] - on(floor)).abs() < 1e-3, "внизу спуска: {p:?}");

    // Обратно: с верхней доски у колодца (0,9 над полом) — за край стены и на неё.
    let mut body = w.player_body().unwrap();
    body.pos = [11.55, f64::from(on(floor + 0.9)) + 0.05];
    body.vel = [0.0, 0.0];
    w.set_player_body(body);
    w.set_input(reyvec_game::InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 30);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground, "на доске: {p:?}");
    let p = hold_until(&mut w, &mut t, &[Left, Jump], &[Jump], 120, |p| p.hanging);
    assert!(p.hanging, "не повис на стене: {p:?}");
    let p = hold_until(&mut w, &mut t, &[Up], &[Up], 30, |p| p.on_ground);
    assert!(
        p.on_ground && (p.at[1] - on(0.9)).abs() < 1e-3,
        "на стене: {p:?}"
    );
}

#[test]
fn lift_never_crushes_the_hero_standing_under_it() {
    // Подъёмник в коридоре в нижней точке оставляет над полом место выше героя: стоящий
    // под ним герой стоит, и подъёмник его не касается (наезд на героя всё равно
    // выталкивает его, это проверяет контроллер).
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 10);
    w.set_player_body(reyvec_game::Body::new([9.6, -0.64]));
    w.set_input(reyvec_game::InputFrame::new(&[], &[]));
    for _ in 0..300 {
        t = steps(&mut w, t, 1);
        let p = w.snapshot().player.unwrap();
        assert!(
            p.on_ground && (p.at[0] - 9.6).abs() < 1e-3 && (p.at[1] - -0.64).abs() < 1e-3,
            "подъёмник задел героя: {p:?}"
        );
    }
}

#[test]
fn hero_mashing_random_keys_never_ends_up_inside_the_level() {
    // «Обезьяна» жмёт случайные клавиши по минуте игры в разных местах примера. После
    // каждого шага: герой не внутри твёрдого, не ниже склона, не телепортировался; с 6.5
    // ещё и бьёт: манекены не внутри твёрдого, герой не застревает в манекене.
    use reyvec_game::{Aabb, Action, InputFrame};
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 10);
    let mut seed: u64 = 0x5eed_1234_abcd_0001;
    let mut rand = move |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let starts = [
        [-1.17, -0.62],
        [0.4, -0.5],
        [4.0, -0.5],
        [9.6, 0.3],
        [11.15, -0.6],
        [12.8, 0.2],
        [14.6, 0.5],
    ];
    let mut grabs = 0;
    let mut slopes = 0;
    let mut stuck = 0;
    let mut dummy_hits = 0;
    for start in starts {
        w.set_player_body(reyvec_game::Body::new(start));
        let mut last = w.snapshot().player.unwrap();
        last.at = [start[0] as f32, start[1] as f32];
        last.hanging = false;
        let mut held: Vec<Action> = Vec::new();
        let mut history: Vec<String> = Vec::new();
        let mut left = 0;
        for i in 0..3600 {
            let mut pressed = Vec::new();
            if left == 0 {
                left = 4 + rand(30);
                held.clear();
                match rand(3) {
                    0 => held.push(Action::Left),
                    1 => held.push(Action::Right),
                    _ => {}
                }
                for a in [
                    Action::Jump,
                    Action::Dash,
                    Action::Down,
                    Action::Up,
                    Action::Attack,
                ] {
                    if rand(4) == 0 {
                        held.push(a);
                        pressed.push(a);
                    }
                }
            }
            left -= 1;
            w.set_input(InputFrame::new(&held, &pressed));
            t = steps(&mut w, t, 1);
            let p = w.snapshot().player.unwrap();
            let (solids, tuning) = w.colliders();
            let tuning = tuning.unwrap();
            // Точное место (в снимке оно в f32).
            let pos = w.player_body().unwrap().pos;
            let b = Aabb::around(pos, [tuning.size[0] * 0.5, tuning.size[1] * 0.5]);
            history.push(format!("{i}: {pos:?} {p:?} {held:?}/{pressed:?}"));
            if history.len() > 8 {
                history.remove(0);
            }
            let place = format!("старт {start:?}, шаг {i}: {p:?}\n{}", history.join("\n"));
            assert!(p.at[0].is_finite() && p.at[1].is_finite(), "{place}");
            let jump = (p.at[0] - last.at[0]).hypot(p.at[1] - last.at[1]);
            // Здоровье кончилось (6.10б) — герой появляется в начале с полным.
            let respawned = p.hp > last.hp;
            assert!(jump < 0.2 || respawned, "телепорт на {jump}: {place}");
            grabs += usize::from(p.hanging && !last.hanging);
            for (c, surface) in &solids {
                if c.oneway {
                    continue;
                }
                let s = &c.aabb;
                if c.slope != 0.0 {
                    let x = pos[0];
                    if x > s.min[0] + 1e-6 && x < s.max[0] - 1e-6 && b.min[1] > s.min[1] {
                        let k = (x - s.min[0]) / (s.max[0] - s.min[0]);
                        let k = if c.slope > 0.0 { k } else { 1.0 - k };
                        let surface = s.max[1] - c.slope.abs() * (1.0 - k);
                        assert!(b.min[1] > surface - 1e-6, "ниже склона {s:?}: {place}");
                        slopes += usize::from(p.on_ground && (b.min[1] - surface).abs() < 1e-6);
                    }
                } else {
                    // Настоящей формой (9.3): у скруглённого ящика угол описанного
                    // прямоугольника пустой.
                    let mut one = reyvec_game::Space::new();
                    one.push(surface.clone());
                    let f = reyvec_game::Filter::default();
                    assert!(
                        !one.overlaps(b, &f),
                        "внутри твёрдого {s:?} {:?} {:?}: {place}",
                        surface.shape.shape_type(),
                        surface.pose
                    );
                }
            }
            // Манекены: не внутри твёрдого уровня. Герой может оказаться в манекене на
            // шаг (манекен шагает после героя и может въехать в него), но на следующем
            // шаге манекен его выталкивает.
            let mut inside = false;
            let alive: Vec<_> = w.dummies().into_iter().filter(|d| d.alive()).collect();
            for (k, d) in alive.iter().enumerate() {
                for other in &alive[k + 1..] {
                    assert!(
                        !d.bounds().overlaps(&other.bounds()),
                        "манекены друг в друге: {d:?} {other:?}\n{place}"
                    );
                }
            }
            for d in &alive {
                let db = d.bounds();
                for (c, surface) in solids.iter().filter(|(c, _)| !c.oneway && c.slope == 0.0) {
                    let mut one = reyvec_game::Space::new();
                    one.push(surface.clone());
                    assert!(
                        !one.overlaps(db, &reyvec_game::Filter::default()),
                        "манекен внутри {:?}: {d:?}\n{place}",
                        c.aabb
                    );
                }
                inside |= db.overlaps(&b);
            }
            stuck = if inside { stuck + 1 } else { 0 };
            assert!(stuck < 2, "герой застрял в манекене: {place}");
            dummy_hits = dummy_hits.max(p.hits);
            last = p;
        }
    }
    eprintln!(
        "схватился за край {grabs} раз, шагов на склонах {slopes}, попаданий по манекенам {dummy_hits}"
    );
    assert!(slopes > 0, "обезьяна ни разу не постояла на склоне");
}

/// Мир примера после того, как всё упало на пол.
fn example_world() -> (SceneWorld, usize) {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let t = steps(&mut w, 0, 30);
    (w, t)
}

/// Самая яркая составляющая оттенка фигур снимка: больше 1 — только во вспышке.
fn brightest_tint(scene: &Scene) -> f32 {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            SceneItem::Shape(s) => Some(s.tint.r.max(s.tint.g).max(s.tint.b)),
            _ => None,
        })
        .fold(0.0, f32::max)
}

#[test]
fn hero_hits_the_dummy_world_freezes_then_the_dummy_flies() {
    use reyvec_game::Action::{Attack, Left};
    use reyvec_game::InputFrame;
    let (mut w, mut t) = example_world();
    let d0 = w.dummies()[0].clone();
    assert_eq!(d0.spawn, [-0.9, -0.63]);
    assert!(d0.body.on_ground, "манекен стоит на полу: {:?}", d0.body);
    // Герой справа от манекена, лицом к нему, между ними 0,05.
    w.set_player_body(reyvec_game::Body::new([-0.9 + 0.08 + 0.07 + 0.05, -0.64]));
    w.set_input(InputFrame::new(&[Left], &[Left]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 20);
    let idle = w.snapshot();
    assert!(idle.player.unwrap().on_ground);
    assert!(brightest_tint(&idle) <= 1.0, "без попадания вспышки нет");
    let hero0 = w.player_body().unwrap().pos;
    w.set_input(InputFrame::new(&[Attack], &[Attack]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    // Удар доходит до попадания за замах и шаг-другой.
    let mut hit_at = None;
    for i in 0..10 {
        let s = w.snapshot();
        if s.player.unwrap().hits > 0 {
            hit_at = Some(i);
            break;
        }
        t = steps(&mut w, t, 1);
    }
    let hit_at = hit_at.expect("удар попал");
    assert!(hit_at <= 4, "попадание через {hit_at} шагов");
    let s = w.snapshot();
    let p = s.player.unwrap();
    assert!(p.striking, "в момент попадания идёт фаза удара");
    assert_eq!(s.items.len(), idle.items.len() + 1, "виден взмах");
    assert!(s.shake > 0.0, "камера трясётся");
    assert!(brightest_tint(&s) > 1.0, "манекен вспыхнул");
    let d = w.dummies()[0].clone();
    assert_eq!(d.hp, 4);
    // Стоп-кадр: герой и манекен стоят 3–4 шага.
    let (hero, dummy) = (w.player_body().unwrap().pos, d.body.pos);
    let mut frozen = 0;
    for _ in 0..10 {
        t = steps(&mut w, t, 1);
        if w.player_body().unwrap().pos == hero && w.dummies()[0].body.pos == dummy {
            frozen += 1;
        } else {
            break;
        }
    }
    assert!((3..=5).contains(&frozen), "стоп-кадр {frozen} шагов");
    assert!((hero[0] - hero0[0]).abs() < 0.02, "герой бил стоя");
    // Манекен отлетел влево, подпрыгнул, приземлился и не провалился.
    let mut top = dummy[1];
    let mut min_x = dummy[0];
    for _ in 0..90 {
        t = steps(&mut w, t, 1);
        let d = &w.dummies()[0];
        top = top.max(d.body.pos[1]);
        min_x = min_x.min(d.body.pos[0]);
        assert!(
            d.bounds().min[1] >= -0.78 - 1e-6,
            "манекен в полу: {:?}",
            d.bounds()
        );
    }
    let d = w.dummies()[0].clone();
    assert!(top > dummy[1] + 0.04, "подлетел до {top}");
    assert!(min_x < dummy[0] - 0.1, "отлетел влево до {min_x}");
    assert!(
        d.body.on_ground && d.body.vel[0].abs() < 1e-9,
        "лёг на пол и встал"
    );
    let s = w.snapshot();
    assert_eq!(s.shake, 0.0, "тряска кончилась");
    assert!(brightest_tint(&s) <= 1.0, "вспышка кончилась");
    assert_eq!(s.items.len(), idle.items.len(), "взмах спрятан");
}

#[test]
fn dummy_breaks_after_five_hits_and_comes_back_on_its_spot() {
    use reyvec_game::Action::{Attack, Left};
    use reyvec_game::InputFrame;
    let (mut w, mut t) = example_world();
    let idle = w.snapshot().items.len();
    w.set_player_body(reyvec_game::Body::new([-0.7, -0.64]));
    // Повернуться к манекену.
    w.set_input(InputFrame::new(&[Left], &[Left]));
    t = steps(&mut w, t, 1);
    // Герой идёт за манекеном и бьёт каждые 0,4 с.
    let mut broke = None;
    for i in 0..900 {
        let d = &w.dummies()[0];
        let hero = w.player_body().unwrap();
        let near = hero.pos[0] - d.body.pos[0] < 0.25;
        let held: &[reyvec_game::Action] = if near { &[] } else { &[Left] };
        let pressed: &[reyvec_game::Action] = if near && i % 24 == 0 { &[Attack] } else { &[] };
        w.set_input(InputFrame::new(held, pressed));
        t = steps(&mut w, t, 1);
        if !w.dummies()[0].alive() {
            broke = Some(t);
            break;
        }
    }
    broke.unwrap_or_else(|| {
        panic!(
            "манекен не разбит: {:?}, герой {:?}",
            w.dummies(),
            w.snapshot().player
        )
    });
    let s = w.snapshot();
    assert!(s.player.unwrap().hits >= 5);
    // Разбитый не рисуется (его фигуры прозрачны), зато летят обломки (6.10).
    let _ = idle;
    let mut q = w
        .world_mut()
        .query::<(&crate::world::Target, &crate::world::Placement)>();
    let hidden = q
        .iter(w.world_mut())
        .filter(|(t, p)| !t.dummy.alive() && p.opacity == 0.0)
        .count();
    assert_eq!(hidden, 1, "разбитый не рисуется");
    // Отходим с места появления и ждём 2 с.
    w.set_player_body(reyvec_game::Body::new([0.4, -0.64]));
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 125);
    let d = w.dummies()[0].clone();
    assert!(d.alive(), "манекен появился снова");
    assert_eq!(d.hp, d.max_hp);
    steps(&mut w, t, 20);
    let d = w.dummies()[0].clone();
    assert!((d.body.pos[0] - d.spawn[0]).abs() < 1e-9 && d.body.on_ground);
}

#[test]
fn game_events_for_particles_come_once_with_their_step() {
    use reyvec_game::Action::{Attack, Left, Right};
    use reyvec_game::InputFrame;
    let (mut w, mut t) = example_world();
    // Падает с высоты на пол: приземление с местом под ногами и скоростью.
    w.set_player_body(reyvec_game::Body::new([0.4, -0.2]));
    let mut seen = 0u64;
    let mut all = Vec::new();
    let mut take = |w: &SceneWorld, all: &mut Vec<GameEvent>| {
        for (step, e) in w.snapshot().draw.events {
            if step > seen {
                all.push(e);
            }
        }
        if let Some(&(s, _)) = w.snapshot().events.last() {
            seen = seen.max(s);
        }
    };
    for _ in 0..40 {
        t = steps(&mut w, t, 1);
        take(&w, &mut all);
    }
    let landed: Vec<_> = all
        .iter()
        .filter_map(|e| match e {
            GameEvent::Landed { at, speed } => Some((*at, *speed)),
            _ => None,
        })
        .collect();
    assert_eq!(landed.len(), 1, "одно приземление: {all:?}");
    let (at, speed) = landed[0];
    assert!(
        (at[1] - -0.78).abs() < 0.01 && (at[0] - 0.4).abs() < 0.01,
        "{at:?}"
    );
    assert!(speed > 1.0, "падал быстро: {speed}");
    // Бег: шаги пыли каждые ~0,12 с.
    all.clear();
    w.set_input(InputFrame::new(&[Right], &[Right]));
    for _ in 0..60 {
        t = steps(&mut w, t, 1);
        take(&w, &mut all);
    }
    let runs = all
        .iter()
        .filter(|e| matches!(e, GameEvent::Run { dir, .. } if *dir > 0.0))
        .count();
    assert!(
        (5..=9).contains(&runs),
        "шагов бега за секунду {runs}: {all:?}"
    );
    // Удар по манекену: одно попадание с местом у края манекена.
    w.set_player_body(reyvec_game::Body::new([-0.59, -0.64]));
    w.set_input(InputFrame::new(&[Left], &[Left]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 30);
    take(&w, &mut all);
    all.clear();
    w.set_input(InputFrame::new(&[Attack], &[Attack]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    take(&w, &mut all);
    for _ in 0..20 {
        t = steps(&mut w, t, 1);
        take(&w, &mut all);
    }
    let hits: Vec<_> = all
        .iter()
        .filter_map(|e| match e {
            GameEvent::Hit { at, dir } => Some((*at, *dir)),
            _ => None,
        })
        .collect();
    assert_eq!(hits.len(), 1, "{all:?}");
    let d = w.dummies()[0].clone();
    assert!(
        hits[0].1 < 0.0 && (hits[0].0[0] - (d.spawn[0] + 0.08) as f32).abs() < 0.03,
        "{hits:?}"
    );
    // Твёрдое уровня в снимке для частиц.
    assert!(!w.snapshot().solids.is_empty());
}

#[test]
fn hero_bones_move_in_poses_and_feet_make_steps() {
    use reyvec_game::Action::*;
    use reyvec_game::InputFrame;
    let (mut w, mut t) = example_world();
    let bones = |w: &mut SceneWorld| {
        let mut q = w
            .world_mut()
            .query::<(&crate::world::BoneOf, &crate::world::Placement)>();
        let mut all: Vec<_> = q
            .iter(w.world_mut())
            .map(|(b, p)| (b.bone, p.angle - b.base.angle))
            .collect();
        all.sort_by_key(|(b, _)| *b);
        all
    };
    let idle = bones(&mut w);
    assert_eq!(idle.len(), 7, "все кости героя примера: {idle:?}");
    assert_eq!(w.snapshot().player.unwrap().anim, "стоит");
    // Бежит: ноги расходятся в разные стороны, тело наклонено вперёд.
    w.set_input(InputFrame::new(&[Right], &[Right]));
    t = steps(&mut w, t, 40);
    let run = bones(&mut w);
    let angle = |all: &[(usize, f64)], b: &str| {
        let b = reyvec_game::Rig::hero().bone(b).unwrap();
        all.iter().find(|(x, _)| *x == b).map(|(_, a)| *a).unwrap()
    };
    assert_eq!(w.snapshot().player.unwrap().anim, "бежит");
    assert!(angle(&run, "тело") < -5.0, "{run:?}");
    let legs = (angle(&run, "нога"), angle(&run, "нога_сзади"));
    assert!(
        legs.0 * legs.1 <= 0.0 && (legs.0 - legs.1).abs() > 5.0,
        "{legs:?}"
    );
    // Прыжок: руки вверх.
    w.set_input(InputFrame::new(&[Jump], &[Jump]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[Jump]));
    t = steps(&mut w, t, 12);
    let jump = bones(&mut w);
    assert_eq!(w.snapshot().player.unwrap().anim, "прыгает");
    assert!(angle(&jump, "рука") > 90.0, "{jump:?}");
    // Удар: рука за голову, потом вперёд.
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 90);
    w.set_input(InputFrame::new(&[Attack], &[Attack]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    let mut most: f64 = 0.0;
    let mut least: f64 = 360.0;
    for _ in 0..12 {
        t = steps(&mut w, t, 1);
        let a = angle(&bones(&mut w), "рука");
        most = most.max(a);
        least = least.min(a);
    }
    assert!(most > 150.0 && least < 80.0, "взмах {most}…{least}");
}

#[test]
fn bones_errors_are_in_russian() {
    // Кости берутся из файла поз героя, поэтому чужая кость — ошибка при сборке мира.
    let file = SceneFile::parse(&minimal(
        r#"nodes: [(name: "г", player: (), children: [(bone: "хвост")])]"#,
    ))
    .unwrap();
    let e = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
        .err()
        .expect("ждали ошибку");
    assert!(
        e.to_string().contains("кости «хвост» нет в позах героя")
            && e.to_string().contains("рука_сзади"),
        "{e}"
    );
    let e = error(&minimal(
        r#"nodes: [(name: "стол", children: [(bone: "рука")])]"#,
    ));
    assert!(
        e.to_string().contains("только внутри предмета с player"),
        "{e}"
    );
}

#[test]
fn hero_takes_own_poses_from_file() {
    let dir = std::env::temp_dir().join(format!("reyvec-9-13a-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("anims")).unwrap();
    std::fs::write(
        dir.join("anims/robot.ranim"),
        r#"(
            bones: ["корпус", "колесо"],
            blend: 0,
            clips: {
                "стоит": (keys: [(at: 0, pose: {"корпус": 10})]),
                "бежит": (stride: 0.4, keys: [
                    (at: 0, pose: {"колесо": 0}),
                    (at: 0.5, pose: {"колесо": -180}),
                ]),
            },
        )"#,
    )
    .unwrap();
    let scene = |anim: &str, bone: &str| {
        minimal(&format!(
            r##"nodes: [(name: "пол", solids: [(at: (0.0, -0.5), size: (8.0, 0.2))]),
                (name: "робот", at: (0.0, -0.2), player: (anim: "{anim}"), children: [
                (bone: "{bone}", shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#ffffff")]),
            ])]"##
        ))
    };
    let file = SceneFile::parse_in(&scene("anims/robot.ranim", "корпус"), Some(&dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    steps(&mut w, 0, 5);
    let angle = |w: &mut SceneWorld| {
        let mut q = w
            .world_mut()
            .query::<(&crate::world::BoneOf, &crate::world::Placement)>();
        q.iter(w.world_mut())
            .map(|(b, p)| (b.bone, p.angle - b.base.angle))
            .next()
            .unwrap()
    };
    let (bone, a) = angle(&mut w);
    assert_eq!(bone, 0);
    assert!((a - 10.0).abs() < 1e-6, "поза «стоит» из файла: {a}");

    for (anim, bone, want) in [
        (
            "anims/robot.ranim",
            "рука",
            "кости «рука» нет в позах героя; есть: корпус, колесо",
        ),
        (
            "anims/нет.anim.ron",
            "корпус",
            "позы «anims/нет.anim.ron»: не прочитать",
        ),
    ] {
        let file = SceneFile::parse_in(&scene(anim, bone), Some(&dir)).unwrap();
        let e = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
            .err()
            .expect("ждали ошибку");
        assert!(e.to_string().contains(want), "{e}");
    }
    std::fs::write(
        dir.join("anims/bad.anim.ron"),
        "(bones: [\"а\"], clips: {})",
    )
    .unwrap();
    let file = SceneFile::parse_in(&scene("anims/bad.anim.ron", "а"), Some(&dir)).unwrap();
    let e = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
        .err()
        .expect("ждали ошибку");
    assert!(e.to_string().contains("нужен клип «стоит»"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Сцена со скриптами во временной папке: жук-враг и монета.
fn script_level(dir: &std::path::Path, beetle: &str) -> SceneWorld {
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/beetle.luau"), beetle).unwrap();
    std::fs::copy(
        std::path::Path::new(EXAMPLE_DIR).join("scripts/coin.luau"),
        dir.join("scripts/coin.luau"),
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "герой", at: (-1.0, -0.65), player: (size: (0.14, 0.28)), shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.28), color: "#fff")]),
        (name: "жук", at: (1.0, -0.7), dummy: (size: (0.2, 0.12), hp: 3), script: "scripts/beetle.luau",
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.12), color: "#3d6b3a")]),
        (name: "монета", at: (-0.6, -0.65), script: "scripts/coin.luau", touch: (0.08, 0.08),
            shapes: [Circle(at: (0.0, 0.0), r: 0.035, color: "#e0a830")]),
    ]"##,
    );
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut lib = library();
    SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap()
}

/// Д.3: скрипт читает таблицы данных игры из папки `data/` проекта выше папки сцены.
#[test]
fn script_reads_game_data_tables() {
    let root = std::env::temp_dir().join(format!("reyvec-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("scenes");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    for (rel, text) in reyvec_data::EXAMPLE {
        let p = root.join("data").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    std::fs::write(
        dir.join("scripts/yabloko.luau"),
        "function update(me)\n  assert(data.eda.yabloko.lechit == 10)\n  me.cena = data.predmety.mech.cena\nend\n",
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
        (name: "яблоко", at: (0.0, 0.0), script: "scripts/yabloko.luau",
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#d9483b")]),
    ]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    steps(&mut w, 0, 5);
    let snap = w.snapshot();
    assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
    assert_eq!(snap.scripts.actors, 1, "{:?}", snap.scripts);
    let _ = std::fs::remove_dir_all(&root);
}

/// Д.15: правка таблицы «Данные» и файла сюжета доходит до запущенной игры без
/// пересохранения сцены; состояние сюжета (переменные) и уровень остаются.
#[test]
fn data_tables_and_story_are_read_again_while_playing() {
    use reyvec_story::format::Value;
    let root = std::env::temp_dir().join(format!("reyvec-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("scenes");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::create_dir_all(root.join("story")).unwrap();
    for (rel, text) in reyvec_data::EXAMPLE {
        let p = root.join("data").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let vars = |extra: &str| {
        format!(
            "(format: \"reyvec-story-vars\", version: 1, vars: {{\"lechit\": 0, \"znak\": false{extra}}})"
        )
    };
    std::fs::write(root.join("story/vars.rvars"), vars("")).unwrap();
    std::fs::write(
        dir.join("scripts/yabloko.luau"),
        "function update(me)\n  story.set(\"lechit\", data.eda.yabloko.lechit)\nend\n",
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
        (name: "яблоко", at: (0.0, 0.0), script: "scripts/yabloko.luau",
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#d9483b")]),
    ]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let var = |w: &SceneWorld, name: &str| {
        let host = w.story().expect("сюжет найден");
        reyvec_script::lock_story(&host)
            .state
            .vars
            .get(name)
            .cloned()
    };
    let t = steps(&mut w, 0, 5);
    assert_eq!(var(&w, "lechit"), Some(Value::Int(10)));
    // Игрок что-то сделал: переменная сюжета поменялась во время игры.
    {
        let host = w.story().unwrap();
        reyvec_script::lock_story(&host)
            .state
            .vars
            .insert("znak".into(), Value::Bool(true));
    }
    let eda = root.join("data/eda.rtable");
    let table = std::fs::read_to_string(&eda).unwrap();
    std::fs::write(&eda, table.replace("\"lechit\": 10,", "\"lechit\": 777,")).unwrap();
    std::fs::write(root.join("story/vars.rvars"), vars(", \"novaya\": 3")).unwrap();
    steps(&mut w, t, 40);
    assert_eq!(
        var(&w, "lechit"),
        Some(Value::Int(777)),
        "таблица перечитана"
    );
    assert_eq!(var(&w, "novaya"), Some(Value::Int(3)), "сюжет перечитан");
    assert_eq!(
        var(&w, "znak"),
        Some(Value::Bool(true)),
        "состояние сюжета осталось"
    );
    assert!(
        w.snapshot().scripts.errors.is_empty(),
        "{:?}",
        w.snapshot().scripts
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Сю.5: скрипт кузнеца начинает разговор, когда герой подошёл; сюжет найден в папке
/// проекта выше папки сцены.
#[test]
fn smith_script_starts_a_talk_when_the_hero_comes() {
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let root = std::env::temp_dir().join(format!("reyvec-story-{}", std::process::id()));
    let dir = root.join("scenes");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../story");
    for sub in ["", "characters", "dialogs", "quests", "lang"] {
        std::fs::create_dir_all(root.join("story").join(sub)).unwrap();
        for e in std::fs::read_dir(example.join(sub)).unwrap() {
            let p = e.unwrap().path();
            if p.is_file() {
                std::fs::copy(
                    &p,
                    root.join("story").join(sub).join(p.file_name().unwrap()),
                )
                .unwrap();
            }
        }
    }
    std::fs::write(
        dir.join("scripts/kuznec.luau"),
        "function update(me)\n  if me.touching and not story.busy() then\n    story.talk(\"kuznec.privet\")\n  end\nend\n",
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "герой", at: (-1.0, -0.65), player: (size: (0.14, 0.28)), shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.28), color: "#fff")]),
        (name: "кузнец", at: (-0.3, -0.62), script: "scripts/kuznec.luau", touch: (0.2, 0.3),
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.36), color: "#8a5a3a")]),
    ]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let story = w.story().expect("сюжет найден в папке выше сцены");
    let mut t = steps(&mut w, 0, 30);
    assert!(
        story.lock().unwrap().talk.is_none(),
        "герой далеко — разговора нет"
    );
    w.set_input(InputFrame::new(&[Right], &[Right]));
    for _ in 0..90 {
        t = steps(&mut w, t, 1);
        if story.lock().unwrap().busy() {
            break;
        }
    }
    assert!(
        w.snapshot().scripts.errors.is_empty(),
        "{:?}",
        w.snapshot().scripts
    );
    let h = story.lock().unwrap();
    assert_eq!(
        h.talk.as_ref().map(|t| t.dialog.as_str()),
        Some("kuznec.privet")
    );
    drop(h);
    // Сю.7: шаг логики ведёт разговор до реплики; пока он идёт, герой стоит, хотя
    // «вправо» всё ещё нажато.
    t = steps(&mut w, t, 2);
    let line = |story: &crate::SharedStory| match &story.lock().unwrap().screen {
        Some(crate::Screen::Line(s)) => s.text.clone(),
        other => panic!("на экране {other:?}"),
    };
    assert!(line(&story).starts_with("Чего надо"), "{}", line(&story));
    // Разбег гасится за несколько шагов, дальше герой не идёт.
    t = steps(&mut w, t, 30);
    let at = w.player_body().unwrap().pos[0];
    t = steps(&mut w, t, 30);
    assert!(
        (w.player_body().unwrap().pos[0] - at).abs() < 1e-3,
        "герой стоит"
    );
    // Ответы игрока: «дальше», вариант «Просто смотрю», «дальше» — разговор окончен.
    for answer in [
        crate::Answer::Next,
        crate::Answer::Choose(1),
        crate::Answer::Next,
    ] {
        story.lock().unwrap().answer = Some(answer);
        t = steps(&mut w, t, 1);
    }
    assert!(
        !story.lock().unwrap().busy(),
        "{:?}",
        story.lock().unwrap().screen
    );
    assert_eq!(
        story.lock().unwrap().state.vars["kuznec.znakom"],
        reyvec_story::Value::Bool(true)
    );
    // Сцену сохранили (новый мир того же проекта): сюжет помнит знакомство.
    let mut again = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    again.keep_story_from(&w);
    assert_eq!(
        again.story().unwrap().lock().unwrap().state.vars["kuznec.znakom"],
        reyvec_story::Value::Bool(true)
    );
    let _ = t;
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scripts_drive_an_enemy_and_a_coin_and_pick_up_edits() {
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let dir = std::env::temp_dir().join(format!("reyvec-scripts-{}", std::process::id()));
    let beetle =
        std::fs::read_to_string(std::path::Path::new(EXAMPLE_DIR).join("scripts/beetle.luau"))
            .unwrap();
    let mut w = script_level(&dir, &beetle);
    let mut t = steps(&mut w, 0, 30);
    let info = w.snapshot().draw.scripts;
    assert_eq!((info.files, info.actors), (2, 2), "{info:?}");
    assert!(info.errors.is_empty(), "{info:?}");
    // Жук гуляет у своего места (герой далеко).
    let start = w.dummies()[0].spawn[0];
    let mut xs = Vec::new();
    for _ in 0..240 {
        t = steps(&mut w, t, 1);
        xs.push(w.dummies()[0].body.pos[0]);
    }
    let (lo, hi) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(
        hi - lo > 0.6 && lo > start - 0.6 && hi < start + 0.6,
        "{lo}…{hi}"
    );
    // Герой бежит вправо: монета подобрана (событие один раз), жук бежит к герою.
    w.set_input(InputFrame::new(&[Right], &[Right]));
    let mut pickups = 0;
    let mut seen = 0;
    let mut chased = false;
    for _ in 0..70 {
        t = steps(&mut w, t, 1);
        for (s, e) in w.snapshot().draw.events {
            if s > seen && matches!(e, GameEvent::Pickup { .. }) {
                pickups += 1;
            }
            seen = seen.max(s);
        }
        let hero = w.snapshot().player.unwrap().at[0] as f64;
        let d = &w.dummies()[0];
        chased |= (hero - d.body.pos[0]).abs() < 0.9 && d.body.vel[0] < -0.5;
    }
    assert_eq!(pickups, 1, "монета подобрана один раз");
    assert!(chased, "жук не бежит к герою");
    // Правка скрипта на лету: жук стоит на месте. Ошибка в правке видна, старое
    // поведение остаётся.
    let path = dir.join("scripts/beetle.luau");
    let touch = |text: &str, secs: u64| {
        std::fs::write(&path, text).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(secs))
            .unwrap();
    };
    touch("function update(me)\n  me.move = = 0\nend", 5);
    t = steps(&mut w, t, 20);
    let info = w.snapshot().draw.scripts;
    assert!(info.errors[0].starts_with("beetle.luau:2"), "{info:?}");
    touch("function update(me) me.move = 0 end", 10);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 60);
    let a = w.dummies()[0].body.pos[0];
    steps(&mut w, t, 30);
    let b = w.dummies()[0].body.pos[0];
    let info = w.snapshot().draw.scripts;
    assert!(info.errors.is_empty() && info.reloads == 2, "{info:?}");
    assert!((a - b).abs() < 1e-6, "после правки стоит: {a} → {b}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn script_errors_are_in_russian() {
    let e = error(&minimal(
        r#"nodes: [(name: "г", player: (), script: "x.luau")]"#,
    ));
    assert!(e.to_string().contains("героем управляет игрок"), "{e}");
    let e = error(&minimal(
        r#"nodes: [(name: "стол", children: [(script: "x.luau")])]"#,
    ));
    assert!(
        e.to_string()
            .contains("script можно только у предмета верхнего уровня"),
        "{e}"
    );
    // Нет файла: мир строится, ошибка видна на панели.
    let text = minimal(r#"nodes: [(name: "м", script: "нет-такого.luau")]"#);
    let file = SceneFile::parse(&text).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    w.update_at(0.0);
    let info = w.snapshot().draw.scripts;
    assert!(info.errors[0].contains("не прочитать файл"), "{info:?}");
}

/// Место физического тела по имени предмета.
fn body_at(w: &mut SceneWorld, name: &str) -> [f64; 2] {
    let e = w.find(name).expect("предмет есть");
    w.world_mut()
        .get::<crate::world::Placement>(e)
        .expect("место")
        .at
}

#[test]
fn hero_kicks_the_ball_stands_on_a_crate_and_the_dummy_falls_as_a_ragdoll() {
    use reyvec_game::Action::{Attack, Left, Right};
    use reyvec_game::InputFrame;
    let (mut w, mut t) = example_world();
    // Мяч упал на пол.
    t = steps(&mut w, t, 60);
    let ball = body_at(&mut w, "мяч");
    assert!(
        (ball[1] - (-0.78 + 0.05)).abs() < 0.01,
        "мяч на полу: {ball:?}"
    );
    // Герой бежит вправо в мяч: мяч катится впереди.
    w.set_player_body(reyvec_game::Body::new([0.5, -0.64]));
    w.set_input(InputFrame::new(&[Right], &[Right]));
    t = steps(&mut w, t, 30);
    let pushed = body_at(&mut w, "мяч");
    assert!(
        pushed[0] > ball[0] + 0.1,
        "мяч не покатился: {ball:?} → {pushed:?}"
    );
    // Ящик в начале коридора: прыжок на него — герой стоит на ящике.
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 60);
    let crate_at = body_at(&mut w, "ящик лёгкий");
    // Жук теперь упирается в ящики (9.2: один мир столкновений) и ждёт героя у ящика:
    // без бессмертия его касание сбросило бы героя.
    w.debug(&crate::world::DebugCommand::God(Some(true)))
        .unwrap();
    w.set_player_body(reyvec_game::Body::new([crate_at[0], crate_at[1] + 0.35]));
    t = steps(&mut w, t, 40);
    let p = w.snapshot().player.unwrap();
    let crate_now = body_at(&mut w, "ящик лёгкий");
    assert!(p.on_ground, "{p:?}");
    assert!(
        f64::from(p.at[1]) - 0.14 > crate_now[1] + 0.05,
        "герой на ящике, а не на полу: {p:?}, ящик {crate_now:?}"
    );
    // Удар по ящику: он отлетает.
    w.set_player_body(reyvec_game::Body::new([crate_now[0] - 0.2, -0.64]));
    w.set_input(InputFrame::new(&[Right], &[Right]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 20);
    let before = body_at(&mut w, "ящик лёгкий");
    w.set_input(InputFrame::new(&[Attack], &[Attack]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 30);
    let after = body_at(&mut w, "ящик лёгкий");
    assert!(
        after[0] > before[0] + 0.15,
        "удар отбросил ящик: {before:?} → {after:?}"
    );
    // Манекен разбит (9.6г): вместо обломков оседает куклой из своих фигур, потом она
    // гаснет.
    let parts = |w: &mut SceneWorld, of: &str| {
        let mut q = w
            .world_mut()
            .query::<(&bevy_ecs::name::Name, &crate::world::Placement)>();
        q.iter(w.world_mut())
            .filter(|(n, p)| n.as_str().starts_with(of) && p.opacity > 0.0)
            .map(|(n, p)| (n.as_str().to_string(), p.at))
            .collect::<Vec<_>>()
    };
    assert!(parts(&mut w, "манекен 1: кукла").is_empty());
    w.set_player_body(reyvec_game::Body::new([-0.7, -0.64]));
    w.set_input(InputFrame::new(&[Left], &[Left]));
    t = steps(&mut w, t, 1);
    // Герой идёт за манекеном и бьёт каждые 0,4 с, пока тот не разобьётся.
    for i in 0..900 {
        let d = &w.dummies()[0];
        let hero = w.player_body().unwrap();
        let near = hero.pos[0] - d.body.pos[0] < 0.25;
        let held: &[reyvec_game::Action] = if near { &[] } else { &[Left] };
        let pressed: &[reyvec_game::Action] = if near && i % 24 == 0 { &[Attack] } else { &[] };
        w.set_input(InputFrame::new(held, pressed));
        t = steps(&mut w, t, 1);
        if !w.dummies()[0].alive() {
            break;
        }
    }
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 1);
    let first = parts(&mut w, "манекен 1: кукла");
    assert_eq!(first.len(), 6, "все фигуры манекена в кукле: {first:?}");
    assert!(parts(&mut w, "обломок").is_empty(), "обломков нет");
    let head = |p: &[(String, [f64; 2])]| p.iter().find(|(n, _)| n.ends_with("кукла 6")).unwrap().1;
    let head_at = head(&first);
    t = steps(&mut w, t, 50);
    let lying = parts(&mut w, "манекен 1: кукла");
    eprintln!("голова куклы {head_at:?} → {:?}", head(&lying));
    assert_eq!(lying.len(), 6);
    assert!(
        head(&lying)[1] < head_at[1] - 0.05,
        "кукла не осела: {lying:?}"
    );
    t = steps(&mut w, t, 60 * 4);
    let _ = t;
    assert!(
        parts(&mut w, "манекен 1: кукла").is_empty(),
        "кукла погасла"
    );
    assert!(w.dummies()[0].alive(), "манекен появился снова");
}

#[test]
fn enemy_touch_hurts_the_hero_blinks_and_respawns_when_health_runs_out() {
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 2),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "шип", at: (0.5, -0.74), dummy: (size: (0.12, 0.12), hp: 3, contact: 1),
        shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.12), color: "#f00")]),
]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 30);
    assert_eq!(w.snapshot().player.unwrap().hp, 2);
    // Бежит в шип: ранен на 1, отброшен назад, неуязвим и мигает.
    w.set_input(InputFrame::new(&[Right], &[Right]));
    let mut hurt = None;
    let mut seen = 0;
    for _ in 0..60 {
        t = steps(&mut w, t, 1);
        for e in fresh(&w, &mut seen) {
            if let GameEvent::Hurt { amount, dir, .. } = e {
                hurt = Some((amount, dir));
            }
        }
        if hurt.is_some() {
            break;
        }
    }
    assert_eq!(hurt, Some((1, -1.0)), "касание ранит и отбрасывает влево");
    let p = w.snapshot().player.unwrap();
    assert_eq!(p.hp, 1);
    assert!(p.invulnerable && p.vel[0] < 0.0, "{p:?}");
    let hero = w.find("герой").unwrap();
    let mut opacities = Vec::new();
    for _ in 0..20 {
        t = steps(&mut w, t, 1);
        opacities.push(w.world_mut().get::<Placement>(hero).unwrap().opacity);
    }
    assert!(
        opacities.contains(&1.0) && opacities.iter().any(|o| *o < 1.0),
        "мигает: {opacities:?}"
    );
    // Неуязвимость прошла, снова в шип: здоровье кончилось — герой в начале, полный.
    let mut died = false;
    for _ in 0..240 {
        t = steps(&mut w, t, 1);
        died |= fresh(&w, &mut seen)
            .iter()
            .any(|e| matches!(e, GameEvent::Died { .. }));
        if died {
            break;
        }
    }
    assert!(died, "{:?}", w.snapshot().player);
    let p = w.snapshot().player.unwrap();
    assert_eq!(p.hp, 2);
    assert!(p.at[0].abs() < 0.05, "появился в начале: {p:?}");
}

#[test]
fn hero_hits_show_damage_numbers_with_hp_left() {
    use reyvec_game::Action::Attack;
    use reyvec_game::InputFrame;
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "манекен", at: (0.16, -0.65), dummy: (size: (0.16, 0.3), hp: 2),
        shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.3), color: "#f00")]),
]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 30);
    let mut damage = Vec::new();
    let mut seen = 0;
    for _ in 0..2 {
        w.set_input(InputFrame::new(&[Attack], &[Attack]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        for _ in 0..40 {
            t = steps(&mut w, t, 1);
            for e in fresh(&w, &mut seen) {
                if let GameEvent::Damage { amount, left, .. } = e {
                    damage.push((amount, left));
                }
            }
        }
        // Отброшенный манекен — снова к герою.
        let e = w.find("манекен").unwrap();
        let mut target = w.world_mut().get_mut::<crate::world::Target>(e).unwrap();
        target.dummy.body = reyvec_game::Body::new([0.16, -0.65]);
    }
    assert_eq!(damage, vec![(1, 1), (1, 0)]);
}

/// События, которых ещё не было (после шага `seen`).
fn fresh(w: &SceneWorld, seen: &mut u64) -> Vec<GameEvent> {
    let events = w.snapshot().draw.events;
    let out = events
        .iter()
        .filter(|(s, _)| *s > *seen)
        .map(|(_, e)| *e)
        .collect();
    if let Some(&(s, _)) = events.last() {
        *seen = (*seen).max(s);
    }
    out
}

#[test]
fn console_commands_move_heal_and_protect_the_hero() {
    use crate::DebugCommand::{God, Health, Respawn, Teleport, Where};
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "шип", at: (0.5, -0.74), dummy: (size: (0.12, 0.12), hp: 3, contact: 1),
        shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.12), color: "#f00")]),
]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 30);
    // Телепорт: стоит там, без скорости, и падает на пол.
    assert!(w.debug(&Teleport([-1.0, 0.0])).unwrap().contains("-1.00"));
    w.refresh();
    let p = w.snapshot().player.unwrap();
    assert_eq!(p.at, [-1.0, 0.0]);
    assert_eq!(p.vel, [0.0, 0.0]);
    assert_eq!(p.size, [0.1, 0.2]);
    t = steps(&mut w, t, 60);
    assert!(w.snapshot().player.unwrap().on_ground);
    // Здоровье — в пределах от 1 до наибольшего.
    assert_eq!(w.debug(&Health(1)).unwrap(), "здоровье 1 из 3");
    assert_eq!(w.debug(&Health(99)).unwrap(), "здоровье 3 из 3");
    assert!(w.debug(&Health(0)).unwrap().starts_with("здоровье 1"));
    assert!(w.debug(&Where).unwrap().contains("начало в (0.00"));
    // Бессмертный бежит в шип и не ранен.
    w.debug(&God(Some(true))).unwrap();
    w.debug(&Teleport([0.2, -0.7])).unwrap();
    w.set_input(InputFrame::new(&[Right], &[Right]));
    let mut seen = 0;
    for _ in 0..60 {
        t = steps(&mut w, t, 1);
        for e in fresh(&w, &mut seen) {
            assert!(!matches!(e, GameEvent::Hurt { .. }), "бессмертный ранен");
        }
    }
    let p = w.snapshot().player.unwrap();
    assert!(p.god && p.hp == 1, "{p:?}");
    // Переключение и возврат в начало.
    assert_eq!(w.debug(&God(None)).unwrap(), "бессмертие выключено");
    w.set_input(InputFrame::new(&[], &[]));
    w.debug(&Respawn).unwrap();
    steps(&mut w, t, 1);
    let p = w.snapshot().player.unwrap();
    assert_eq!(p.hp, 3);
    assert!(p.at[0].abs() < 1e-3, "{p:?}");
    // Без героя — понятная ошибка.
    let mut empty = world(&minimal(""));
    assert_eq!(empty.debug(&Where), Err("в сцене нет героя".into()));
}

#[test]
fn logic_thread_pauses_steps_and_slows_down_from_the_console() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
]"##,
    );
    let logic = SceneLogic::start(world(&text), 0.0);
    let deadline = Instant::now() + Duration::from_secs(10);
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    wait("логика не шагает", &|| logic.steps() >= 3);
    // Пауза: шаги стоят; «шаг 2» — ровно два шага.
    logic.set_debug_paused(true);
    std::thread::sleep(Duration::from_millis(40));
    let at = logic.steps();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(logic.steps(), at, "на паузе шагает");
    logic.step(2);
    wait("шаг на паузе", &|| logic.steps() == at + 2);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(logic.steps(), at + 2);
    // Команда на паузе видна сразу, без шага.
    logic.debug(crate::DebugCommand::Teleport([1.0, 0.5]));
    wait("ответ команды", &|| {
        logic.frame(Instant::now()).player.unwrap().at == [1.0, 0.5]
    });
    let replies = logic.take_replies();
    assert_eq!(replies.len(), 1);
    assert!(replies[0].as_ref().unwrap().contains("1.00"));
    assert_eq!(logic.steps(), at + 2);
    // Замедление в 4 раза: шаги реже. Пределы скорости соблюдаются.
    assert_eq!(logic.set_time_scale(100.0), crate::TIME_SCALE.1);
    assert_eq!(logic.set_time_scale(f64::NAN), 1.0);
    assert_eq!(logic.set_time_scale(0.25), 0.25);
    logic.set_debug_paused(false);
    let from = logic.steps();
    std::thread::sleep(Duration::from_millis(500));
    let slow = logic.steps() - from;
    // 0,5 с при 15 шагах в секунду — около 7 шагов (обычно было бы 30).
    assert!((3..=12).contains(&slow), "замедленно сделано {slow} шагов");
}

#[test]
fn mouse_attack_swings_toward_the_cursor() {
    use reyvec_game::Action::Attack;
    use reyvec_game::InputFrame;
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 30);
    let mut seen = 0;
    let mut swings = Vec::new();
    // Курсор слева, потом справа: удар туда, куда он показывает.
    for x in [-1.0, 1.0] {
        w.set_input(InputFrame::new(&[Attack], &[Attack]).with_aim([x, -0.7], &[Attack]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        for _ in 0..40 {
            t = steps(&mut w, t, 1);
            for e in fresh(&w, &mut seen) {
                if let GameEvent::Swing { dir, .. } = e {
                    swings.push(dir);
                }
            }
        }
    }
    assert_eq!(swings, vec![-1.0, 1.0]);
}

/// Сю.7: пример «кузнец и руда» в первой комнате песочницы проходится целиком —
/// разговор, задание, руда в коридоре, второй разговор, награда.
#[test]
fn smith_and_ore_example_plays_through_in_the_first_room() {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let story = w.story().expect("папка story/ в корне репозитория");
    let mut t = steps(&mut w, 0, 10);
    let go = |w: &mut SceneWorld, x: f64| {
        let mut b = w.player_body().unwrap();
        b.pos = [x, -0.62];
        b.vel = [0.0, 0.0];
        w.set_player_body(b);
    };
    // Ответить: «дальше» или вариант, пока разговор идёт.
    let talk = |w: &mut SceneWorld, t: &mut usize, choice: &str| {
        for _ in 0..20 {
            *t = steps(w, *t, 1);
            let mut h = story.lock().unwrap();
            if !h.busy() {
                return;
            }
            let answer = match &h.screen {
                Some(crate::Screen::Line(s)) if !s.choices.is_empty() => crate::Answer::Choose(
                    s.choices
                        .iter()
                        .position(|c| c.text == choice)
                        .unwrap_or_else(|| panic!("нет варианта {choice}: {:?}", s.choices)),
                ),
                Some(_) => crate::Answer::Next,
                None => continue,
            };
            h.answer = Some(answer);
        }
        panic!("разговор не кончился: {:?}", story.lock().unwrap().screen);
    };
    let dialog = |w: &mut SceneWorld, t: &mut usize| {
        for _ in 0..10 {
            *t = steps(w, *t, 1);
            if let Some(talk) = &story.lock().unwrap().talk {
                return talk.dialog.clone();
            }
        }
        panic!("кузнец молчит: {:?}", w.snapshot().scripts.errors);
    };
    go(&mut w, 5.0);
    assert_eq!(dialog(&mut w, &mut t), "kuznec.privet");
    talk(&mut w, &mut t, "Мне нужен меч.");
    let stage = |s: &crate::SharedStory| {
        let h = s.lock().unwrap();
        h.story.quest_state(&h.state, "mech")
    };
    assert_eq!(stage(&story).stage, "ruda");
    for x in [9.4, 9.9, 10.4] {
        go(&mut w, x);
        t = steps(&mut w, t, 3);
    }
    assert_eq!(stage(&story).stage, "otnesti", "{:?}", w.snapshot().scripts);
    go(&mut w, 5.0);
    assert_eq!(dialog(&mut w, &mut t), "kuznec.ruda");
    talk(&mut w, &mut t, "");
    let h = story.lock().unwrap();
    assert_eq!(h.story.quest_state(&h.state, "mech").stage, "zhdat");
    assert_eq!(h.state.vars["hero.ruda"], reyvec_story::Value::Int(0));
    assert!(h.problems.is_empty(), "{:?}", h.problems);
    assert!(w.snapshot().scripts.errors.is_empty());
}

/// Сю.12: рядом с кузнецом слышно, как он переговаривается с учеником.
#[test]
fn hero_near_the_smith_overhears_the_apprentice_talk() {
    let file = SceneFile::parse_in(EXAMPLE, example_dir()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let story = w.story().expect("папка story/ в корне репозитория");
    let mut b = w.player_body().unwrap();
    b.pos = [6.5, -0.62];
    b.vel = [0.0, 0.0];
    w.set_player_body(b);
    let mut heard = Vec::new();
    let mut t = 0;
    for _ in 0..8 * 60 {
        t = steps(&mut w, t, 1);
        let h = story.lock().unwrap();
        for l in &h.heard {
            if !heard.contains(&l.text) {
                heard.push(l.text.clone());
            }
        }
    }
    assert!(
        heard.iter().any(|t| t.contains("мехи")) && heard.iter().any(|t| t.contains("Руды")),
        "{heard:?}"
    );
    assert!(
        !story.lock().unwrap().busy(),
        "игрока в разговор не втянули"
    );
    assert!(w.snapshot().scripts.errors.is_empty());
}

#[test]
fn falling_metal_crate_rings_and_hurts_the_dummy_under_it() {
    // 9.6: удар звучит материалом, тяжёлый ящик с высоты ранит того, на кого упал.
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (-2.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "манекен", at: (1.0, -0.65), dummy: (size: (0.16, 0.3), hp: 20),
        shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.3), color: "#f00")]),
    (name: "ящик", at: (1.0, 0.4), body: (size: (0.2, 0.2), material: Metal),
        shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.2), color: "#888")]),
    (name: "мяч", at: (-1.0, 0.0), body: (size: (0.1, 0.1), round: true, material: Rubber),
        shapes: [Circle(at: (0.0, 0.0), r: 0.05, color: "#e33")]),
]"##,
    );
    let mut w = world(&text);
    let mut seen = 0;
    let mut t = 0;
    let mut damage = Vec::new();
    let mut knocks = Vec::new();
    for _ in 0..90 {
        t = steps(&mut w, t, 1);
        for e in fresh(&w, &mut seen) {
            match e {
                GameEvent::Damage { amount, .. } => damage.push(amount),
                GameEvent::Impact {
                    material, speed, ..
                } => knocks.push((material, speed)),
                _ => {}
            }
        }
    }
    eprintln!("урон {damage:?}, удары {knocks:?}");
    assert_eq!(damage.len(), 1, "ящик ранил один раз: {damage:?}");
    assert!((3..=15).contains(&damage[0]), "{damage:?}");
    assert!(
        knocks
            .iter()
            .any(|(m, s)| *m == crate::Material::Metal && *s > 2.5),
        "{knocks:?}"
    );
    assert!(
        knocks.iter().any(|(m, _)| *m == crate::Material::Rubber),
        "{knocks:?}"
    );
    // Мяч упругий: отскакивает (не одно касание пола).
    let rubber = knocks
        .iter()
        .filter(|(m, _)| *m == crate::Material::Rubber)
        .count();
    assert!(rubber >= 2, "{knocks:?}");
}

#[test]
fn ghost_layer_passes_walls_the_hero_bumps_into() {
    // 9.6а: стена в слое «стена». Герой в неё упирается, герой-призрак проходит; ящик
    // слоя «призрак» падает сквозь полку того же слоя, обычный ящик на ней лежит.
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let scene = |hero_layer: &str| {
        minimal(&format!(
            r##"collision: [(name: "стена"), (name: "призрак", ignores: ["стена"])],
nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "стена", layer: "стена", solids: [(at: (0.6, -0.4), size: (0.1, 0.8)), (at: (-1.5, -0.3), size: (1.0, 0.05))]),
    (name: "герой", at: (0.0, -0.7), {hero_layer} player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "ящик", at: (-1.8, 0.0), body: (size: (0.1, 0.1)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#888")]),
    (name: "ящик-призрак", at: (-1.2, 0.0), layer: "призрак", body: (size: (0.1, 0.1)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.1), color: "#888")]),
]"##
        ))
    };
    let run = |hero_layer: &str| {
        let mut w = world(&scene(hero_layer));
        w.set_input(InputFrame::new(&[Right], &[Right]));
        steps(&mut w, 0, 120);
        let hero = w.player_body().unwrap().pos[0];
        let e = w.find("ящик").unwrap();
        let plain = w.world_mut().get::<Placement>(e).unwrap().at[1];
        let e = w.find("ящик-призрак").unwrap();
        let ghost = w.world_mut().get::<Placement>(e).unwrap().at[1];
        (hero, plain, ghost)
    };
    let (hero, plain, ghost) = run("");
    assert!(hero < 0.55, "герой упёрся в стену: {hero}");
    assert!(plain > -0.3, "ящик лежит на полке: {plain}");
    assert!(ghost < -0.7, "ящик-призрак упал на пол: {ghost}");
    let (hero, ..) = run(r#"layer: "призрак","#);
    assert!(hero > 0.7, "призрак прошёл сквозь стену: {hero}");
    // Неизвестный слой — понятная ошибка.
    let bad = minimal(r#"nodes: [(name: "x", layer: "нет такого")]"#);
    let err = SceneFile::parse(&bad).unwrap_err().to_string();
    assert!(err.contains("нет такого"), "{err}");
}

#[test]
fn zones_lift_the_jump_blow_crates_and_report_enter_and_exit() {
    // 9.6б: в зоне слабой тяжести герой прыгает выше, ветер сдувает ящик, зона говорит
    // «вошёл» и «вышел».
    use reyvec_game::Action::Jump;
    use reyvec_game::InputFrame;
    let scene = |gravity: f64| {
        minimal(&format!(
            r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    (name: "лёгкая", at: (0.0, 0.0), zone: (size: (1.0, 3.0), gravity: {gravity})),
    (name: "ветер", at: (2.0, -0.5), zone: (size: (1.0, 1.0), wind: (2.0, 0.0))),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "ящик", at: (1.8, -0.74), body: (size: (0.12, 0.12)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.12), color: "#888")]),
]"##
        ))
    };
    let jump = |gravity: f64| {
        let mut w = world(&scene(gravity));
        let mut t = steps(&mut w, 0, 20);
        w.set_input(InputFrame::new(&[Jump], &[Jump]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Jump], &[]));
        let mut top = f64::MIN;
        for _ in 0..120 {
            t = steps(&mut w, t, 1);
            top = top.max(w.player_body().unwrap().pos[1]);
        }
        let e = w.find("ящик").unwrap();
        let crate_x = w.world_mut().get::<Placement>(e).unwrap().at[0];
        (top, crate_x, w)
    };
    let (normal, crate_x, _) = jump(1.0);
    let (light, ..) = jump(0.4);
    assert!(
        light > normal + 0.3,
        "в лёгкой зоне выше: {light} против {normal}"
    );
    assert!(crate_x > 2.2, "ветер сдул ящик: {crate_x}");
    // Вход и выход: герой появился внутри зоны, его переносят наружу.
    let mut w = world(&scene(1.0));
    let mut seen = 0;
    let mut t = steps(&mut w, 0, 2);
    let mut zone = Vec::new();
    zone.extend(fresh(&w, &mut seen).into_iter().filter_map(|e| match e {
        GameEvent::Zone { zone, enter, .. } => Some((zone, enter)),
        _ => None,
    }));
    w.set_player_body(reyvec_game::Body::new([-2.0, -0.7]));
    t = steps(&mut w, t, 2);
    let _ = t;
    zone.extend(fresh(&w, &mut seen).into_iter().filter_map(|e| match e {
        GameEvent::Zone { zone, enter, .. } => Some((zone, enter)),
        _ => None,
    }));
    assert_eq!(zone, vec![(0, true), (0, false)]);
}

/// Полка движка (Дв.2): пустая сцена с полки читается и собирается в мир с героем.
#[test]
fn the_empty_scene_of_the_engine_shelf_builds() {
    let path = reyvec_files::path_of(None, "engine:/scenes/empty.rscene");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let file = SceneFile::parse_in(&text, path.parent()).expect("пустая сцена корректна");
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    assert!(w.player_body().is_some(), "в пустой сцене есть герой");
}

/// Деталь с полки движка (Дв.1б): приставка `engine:/` доходит до чтения детали, а если
/// файла нет, ошибка называет место на диске.
#[test]
fn a_part_from_the_engine_shelf_is_looked_for_on_the_shelf() {
    let text = r#"(format: "reyvec-scene", version: 1,
        nodes: [(part: "engine:/parts/нет-такой.rpart", name: "ящик")])"#;
    let dir = std::env::temp_dir();
    let e = SceneFile::parse_in(text, Some(&dir))
        .and_then(|f| f.build(&mut library(), &mut ShapeCache::new()).map(|_| ()))
        .unwrap_err()
        .to_string();
    assert!(e.contains(reyvec_files::ENGINE_FOLDER), "{e}");
}

/// Герой демо из листов кадров (Дм.1в): движение по состоянию тела, кадр в снимке.
#[test]
fn sprite_hero_shows_the_move_of_his_body() {
    use reyvec_game::Action::{Attack, Jump, Right};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("les-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    // Лесник заговаривает сам, когда герой подходит (Дм.6), — разговор держит героя.
    let talk = w.find("у: лесник").unwrap();
    w.world_mut().despawn(talk);
    let mut t = steps(&mut w, 0, 60);
    let shown = |w: &mut SceneWorld| w.hero_move().expect("герой из листов").0;
    assert_eq!(shown(&mut w), "стоит");
    // Кадр героя — картинка в снимке, листы — в списке картинок.
    let scene = w.snapshot();
    let images: Vec<_> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            SceneItem::Image(img) => Some(*img),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 1, "один герой — одна картинка");
    assert_eq!(scene.images.len(), 8, "восемь листов у временного героя");
    let img = images[0];
    assert!((img.image.0 as usize) < scene.images.len());
    assert!(!img.smooth, "пиксельный рисунок без сглаживания");
    // Ноги кадра — у низа героя: середина героя минус половина роста.
    let p = scene.player.unwrap();
    let feet = img.transform * reyvec_vector::Point::new(0.5, 0.02);
    assert!(
        (feet.x - f64::from(p.at[0])).abs() < 1e-3,
        "{feet:?} {:?}",
        p.at
    );
    assert!(
        (feet.y - (f64::from(p.at[1]) - 0.14)).abs() < 1e-3,
        "{feet:?} {:?}",
        p.at
    );
    // Бежит: кадры бега идут.
    let mut frames = std::collections::BTreeSet::new();
    w.set_input(reyvec_game::InputFrame::new(&[Right], &[]));
    t = steps(&mut w, t, 20);
    for _ in 0..30 {
        t = steps(&mut w, t, 1);
        let (m, f) = w.hero_move().unwrap();
        assert_eq!(m, "бежит");
        frames.insert(f);
    }
    assert!(frames.len() >= 4, "кадры бега меняются: {frames:?}");
    // Смотрит вправо — кусок листа не отражён (левый край меньше правого).
    let uv = |w: &mut SceneWorld| {
        w.snapshot()
            .items
            .iter()
            .find_map(|i| match i {
                SceneItem::Image(img) => Some(img.transform),
                _ => None,
            })
            .unwrap()
    };
    assert!(uv(&mut w).as_coeffs()[0] > 0.0);
    // Прыгает.
    hold_until(&mut w, &mut t, &[], &[Jump], 3, |_| false);
    assert_eq!(shown(&mut w), "прыгает");
    // Нет листа «скользит по стене» и т. п. — берётся похожее движение; удар — свой лист.
    hold_until(&mut w, &mut t, &[], &[], 90, |p| p.on_ground);
    hold_until(&mut w, &mut t, &[], &[Attack], 2, |_| false);
    assert_eq!(shown(&mut w), "бьёт");
}

/// Дм.2: `me.edge` — враг на висячей платформе ходит от края до края и не падает.
#[test]
fn enemy_turns_at_the_edge_of_a_platform() {
    let dir = std::env::temp_dir().join(format!("reyvec-edge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/patrol.luau"),
        "local dir = 1\nfunction update(me)\n  if me.edge ~= 0 then dir = -me.edge end\n  me.move = dir * 0.6\nend\n",
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "полка", solids: [(at: (0.0, -0.05), size: (1.2, 0.1))]),
        (name: "жук", at: (0.0, 0.1), dummy: (size: (0.2, 0.12), hp: 3), script: "scripts/patrol.luau",
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.12), color: "#3d6b3a")]),
    ]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    let mut t = 0;
    for _ in 0..600 {
        t = steps(&mut w, t, 1);
        let snap = w.snapshot();
        assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
        let at = snap.game.targets[0].at;
        assert!(at[1] > 0.0, "жук упал с полки: {at:?} на шаге {t}");
        lo = lo.min(at[0]);
        hi = hi.max(at[0]);
    }
    // Дошёл почти до обоих краёв полки (её края ±0,6, половина жука 0,1).
    assert!(lo < -0.3 && hi > 0.3, "ходил от {lo} до {hi}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Дм.2б: `me.go_x`, `me.go_y` — враг сам запрыгивает на ящик, спрыгивает и доходит до
/// места; до места на высокой полке пути нет — стоит.
#[test]
fn enemy_walks_over_a_box_to_the_place() {
    let dir = std::env::temp_dir().join(format!("reyvec-goto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/go.luau"),
        "function update(me)\n  me.go_x = me.props.x\n  me.go_y = me.props.y\n  me.seen_arrived = me.arrived\nend\n",
    )
    .unwrap();
    let level = |x: f64, y: f64| {
        minimal(&format!(
            r##"nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "ящик", solids: [(at: (1.0, -0.675), size: (1.0, 0.25))]),
        (name: "полка", solids: [(at: (-2.0, 1.0), size: (1.0, 0.1))]),
        (name: "жук", at: (-1.0, -0.7), dummy: (size: (0.2, 0.12), hp: 3), script: "scripts/go.luau",
            props: {{"x": {x}, "y": {y}}},
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.12), color: "#3d6b3a")]),
    ]"##
        ))
    };
    let run = |text: &str, n: usize| {
        let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        let mut top = f32::MIN;
        let mut t = 0;
        for _ in 0..n {
            t = steps(&mut w, t, 1);
            let snap = w.snapshot();
            assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
            top = top.max(snap.game.targets[0].at[1]);
        }
        (w.snapshot().game.targets[0].at, top)
    };
    let (at, top) = run(&level(2.5, -0.8), 600);
    assert!((at[0] - 2.5).abs() < 0.06, "дошёл до {at:?}");
    assert!(top > -0.55, "был на ящике: выше {top}");
    // Полка на высоте 1 — не допрыгнуть: стоит на месте.
    let (at, _) = run(&level(-2.0, 1.05), 120);
    assert!((at[0] - -1.0).abs() < 0.05, "не пошёл: {at:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Дм.5: выход без `to` — только финиш последнего уровня (конец игры): герой в нём даёт
/// просьбу перехода без уровня; без `finish` такой выход — ошибка файла.
#[test]
fn exit_without_level_is_the_end_of_the_game() {
    let level = |exit: &str| {
        minimal(&format!(
            r##"nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
        (name: "герой", at: (0.0, -0.65), player: (size: (0.14, 0.28)), shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.28), color: "#fff")]),
        (name: "конец", at: (1.0, -0.5), exit: {exit}),
    ]"##
        ))
    };
    let e = SceneFile::parse(&level("(size: (0.6, 0.6))")).unwrap_err();
    assert!(e.to_string().contains("конец игры"), "{e}");
    let file = SceneFile::parse(&level("(finish: true, size: (0.6, 0.6))")).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut t = steps(&mut w, 0, 30);
    assert!(w.snapshot().game.travel.is_none());
    w.set_input(reyvec_game::InputFrame::new(
        &[reyvec_game::Action::Right],
        &[],
    ));
    for _ in 0..120 {
        t = steps(&mut w, t, 1);
        if w.snapshot().game.travel.is_some() {
            break;
        }
    }
    let travel = w
        .snapshot()
        .game
        .travel
        .expect("герой дошёл до выхода — просьба");
    assert!(travel.finish && travel.level.is_empty(), "{travel:?}");
}

/// Дм.3: стрелок (`scene.shoot`) смотрит на героя (`me.face`) и стреляет; снаряд ранит
/// героя и гаснет; снаряд в стену гаснет облачком и героя не трогает.
#[test]
fn shooter_turns_to_the_hero_and_its_shot_hurts_him() {
    let dir = std::env::temp_dir().join(format!("reyvec-shoot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/shooter.luau"),
        "function update(me, hero, dt)\n  me.face = if hero.x < me.x then -1 else 1\n  me.wait = (me.wait or 0.5) - dt\n  if me.wait <= 0 and me.once == nil then\n    me.once = true\n    scene.shoot(me.x + me.face * 0.15, me.y, me.face * 2, 0, 2)\n  end\n  me.seen_face = me.face\nend\n",
    )
    .unwrap();
    let level = |hero_x: f64, wall: bool| {
        let wall = if wall {
            r##"(name: "стенка", solids: [(at: (-0.7, -0.5), size: (0.1, 0.6))]),"##
        } else {
            ""
        };
        minimal(&format!(
            r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    {wall}
    (name: "герой", at: ({hero_x}, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "стрелок", at: (0.0, -0.7), dummy: (size: (0.16, 0.2), hp: 3), script: "scripts/shooter.luau",
        shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.2), color: "#a33")]),
]"##
        ))
    };
    let run = |text: &str| {
        let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        let mut t = 0;
        let mut seen = 0;
        let (mut hurt, mut puff, mut drawn) = (None, false, false);
        let circles = |w: &SceneWorld| {
            w.snapshot()
                .items
                .iter()
                .filter(|i| matches!(i, SceneItem::Shape(_)))
                .count()
        };
        let before = {
            t = steps(&mut w, t, 1);
            circles(&w)
        };
        for _ in 0..120 {
            t = steps(&mut w, t, 1);
            let snap = w.snapshot();
            assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
            drawn |= circles(&w) > before;
            for e in fresh(&w, &mut seen) {
                match e {
                    GameEvent::Hurt { amount, dir, .. } => hurt = Some((amount, dir)),
                    GameEvent::Cue {
                        cue: crate::Cue::Puff,
                        ..
                    } => puff = true,
                    _ => {}
                }
            }
        }
        (hurt, puff, drawn, w.snapshot().player.unwrap().hp)
    };
    // Герой слева: стрелок повернулся влево, снаряд долетел, ранил на 2 и отбросил влево.
    let (hurt, puff, drawn, hp) = run(&level(-1.2, false));
    assert_eq!(hurt, Some((2, -1.0)));
    assert!(!puff, "попал в героя, не в стену");
    assert!(drawn, "снаряд виден");
    assert_eq!(hp, 1);
    // Между ними стенка: снаряд гаснет о неё, герой цел.
    let (hurt, puff, _, hp) = run(&level(-1.2, true));
    assert_eq!(hurt, None);
    assert!(puff, "облачко у стены");
    assert_eq!(hp, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Дм.3: `me.hurt_hero` ранит героя один раз за запись (дальше — неуязвимость), летун
/// (`fly: true`) висит в воздухе и поднимается по `me.move_y`.
#[test]
fn script_hurts_the_hero_and_flyer_keeps_in_the_air() {
    let dir = std::env::temp_dir().join(format!("reyvec-flyer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts/bat.luau"),
        "function update(me, hero)\n  if me.time > 1 then me.move_y = 0.3 end\n  if math.abs(hero.x - me.x) < 2 and me.done == nil then\n    me.done = true\n    me.hurt_hero = 1\n  end\nend\n",
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    (name: "герой", at: (0.6, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "мышь", at: (0.0, 0.2), dummy: (size: (0.16, 0.1), hp: 1, fly: true), script: "scripts/bat.luau",
        shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.1), color: "#333")]),
]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let mut seen = 0;
    let mut hurts = Vec::new();
    let mut t = 0;
    for _ in 0..60 {
        t = steps(&mut w, t, 1);
        for e in fresh(&w, &mut seen) {
            if let GameEvent::Hurt { amount, dir, .. } = e {
                hurts.push((amount, dir));
            }
        }
    }
    let snap = w.snapshot();
    assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
    assert_eq!(hurts, vec![(1, 1.0)], "один раз, отброс вправо от мыши");
    assert_eq!(snap.player.unwrap().hp, 2);
    let y = snap.game.targets[0].at[1];
    assert!((y - 0.2).abs() < 1e-4, "мышь висит: {y}");
    t = steps(&mut w, t, 60);
    let _ = t;
    let y = w.snapshot().game.targets[0].at[1];
    assert!(y > 0.4, "мышь поднялась: {y}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Дм.3: враги демо (четыре вида) живут в своих уровнях без ошибок скриптов: не
/// проваливаются, не улетают за стены, патрульные и летун двигаются.
#[test]
fn demo_enemies_live_in_their_levels() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let dir = root.join("scenes");
    let mut kinds = std::collections::BTreeSet::new();
    for name in [
        "les-1.rscene",
        "les-2.rscene",
        "masterskaya-1.rscene",
        "masterskaya-2.rscene",
    ] {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        for n in &file.nodes {
            for b in n.behaviour_list().unwrap() {
                if b.file.contains("vrag-") {
                    kinds.insert(b.file.clone());
                }
            }
        }
        // Уровень — между стенами «земли» (Дм.6б: уровни длинные).
        let ground = file.nodes.iter().find(|n| n.name == "земля").unwrap();
        let wall = |pick: fn(f64, f64) -> f64, from: f64| {
            ground.solids.iter().map(|s| s.at.0).fold(from, pick) as f32
        };
        let (lo, hi) = (wall(f64::min, 0.0), wall(f64::max, 0.0));
        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        let start: Vec<[f32; 2]> = {
            steps(&mut w, 0, 1);
            w.snapshot().game.targets.iter().map(|t| t.at).collect()
        };
        assert!(!start.is_empty(), "{name}: нет врагов");
        let mut far = vec![0.0f32; start.len()];
        let mut t = 1;
        for _ in 0..600 {
            t = steps(&mut w, t, 1);
            let snap = w.snapshot();
            assert!(snap.scripts.errors.is_empty(), "{name}: {:?}", snap.scripts);
            for (i, e) in snap.game.targets.iter().enumerate() {
                assert!(
                    e.at[0] > lo + 0.1 && e.at[0] < hi - 0.1 && e.at[1] > -1.1 && e.at[1] < 2.6,
                    "{name}: враг {i} ушёл из уровня: {:?}",
                    e.at
                );
                far[i] = far[i].max((e.at[0] - start[i][0]).abs());
            }
        }
        // Стрелок и охотник могут стоять (героя не видно); хоть кто-то ходит.
        assert!(far.iter().any(|d| *d > 0.15), "{name}: все стоят: {far:?}");
    }
    // Патрульный, летун, охотник, стрелок и хозяин горна (Дм.8е).
    assert_eq!(kinds.len(), 5, "пять видов врагов: {kinds:?}");
}

/// Дм.4: ключ подбирается касанием, запертая дверь не пускает без ключа и открывается
/// ключом (ключ тратится); ключи в сохранении у героя.
#[test]
fn key_opens_the_locked_door() {
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let level = |with_key: bool| {
        let key = if with_key {
            r##"(name: "ключ", at: (0.4, -0.7), key: true,
        shapes: [Rect(at: (0.0, 0.0), size: (0.08, 0.08), color: "#ffd84a")]),"##
        } else {
            ""
        };
        minimal(&format!(
            r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    {key}
    (name: "дверь", at: (1.0, -0.5), door: (by: (0.0, 0.6), time: 0.3, needs_key: true),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.6), color: "#864", solid: true)]),
]"##
        ))
    };
    let run = |text: &str| {
        let mut w = world(text);
        let mut t = steps(&mut w, 0, 20);
        w.set_input(InputFrame::new(&[Right], &[Right]));
        let mut keys_seen = 0;
        for _ in 0..100 {
            t = steps(&mut w, t, 1);
            let snap = w.snapshot();
            keys_seen = keys_seen.max(snap.player.unwrap().keys);
            // Ключ — не монета: счёт монет его не видит.
            assert!(
                !snap
                    .events
                    .iter()
                    .any(|(_, e)| matches!(e, GameEvent::Pickup { .. })),
                "ключ посчитан монетой"
            );
        }
        let p = w.snapshot().player.unwrap();
        (w, p, keys_seen)
    };
    // Без ключа дверь держит героя.
    let (_, p, _) = run(&level(false));
    assert!(p.at[0] < 0.96, "прошёл запертую дверь: {:?}", p.at);
    // С ключом: подобрал (ключ спрятан), дверь открылась, ключ потрачен, герой прошёл.
    let (mut w, p, seen) = run(&level(true));
    assert_eq!(seen, 1, "подобрал ключ");
    assert_eq!(w.is_hidden("ключ"), Some(true));
    assert_eq!(p.keys, 0, "ключ ушёл на дверь");
    assert!(p.at[0] > 1.1, "прошёл открытую дверь: {:?}", p.at);
    // Ключ в руках сохраняется вместе с героем.
    let mut w2 = world(&level(true));
    let t = steps(&mut w2, 0, 2);
    let _ = t;
    let e = w2.find("герой").unwrap();
    w2.world_mut()
        .get_mut::<crate::world::Player>(e)
        .unwrap()
        .keys = 2;
    let text = w2.save().to_text();
    assert!(text.contains("keys: 2"), "{text}");
    let mut w3 = world(&level(true));
    w3.load(&crate::SaveState::parse(&text).unwrap()).unwrap();
    let e = w3.find("герой").unwrap();
    assert_eq!(
        w3.world_mut().get::<crate::world::Player>(e).unwrap().keys,
        2
    );
    // Без ключей поле в сохранение не пишется.
    assert!(!w.save().to_text().contains("keys"));
}

/// Дм.8б: монета подбирается касанием один раз (событие `Pickup`), прячется, и
/// спрятанная остаётся спрятанной после загрузки сохранения (гибель, «Продолжить»).
#[test]
fn coin_is_taken_once_and_stays_taken_after_load() {
    use reyvec_game::Action::Right;
    use reyvec_game::InputFrame;
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "монета", at: (0.4, -0.7), coin: true, bob: (by: (0.0, 0.02), period: 1.0),
        shapes: [Circle(at: (0.0, 0.0), r: 0.035, color: "#e0a830")]),
]"##,
    );
    let mut w = world(&text);
    let mut t = steps(&mut w, 0, 20);
    assert_eq!(
        w.snapshot().game.coins,
        [0, 1],
        "на уровне одна монета, не взята"
    );
    w.set_input(InputFrame::new(&[Right], &[Right]));
    let (mut pickups, mut seen) = (0, 0);
    for _ in 0..60 {
        t = steps(&mut w, t, 1);
        for (s, e) in w.snapshot().draw.events {
            if s > seen && matches!(e, GameEvent::Pickup { .. }) {
                pickups += 1;
            }
            seen = seen.max(s);
        }
    }
    assert_eq!(pickups, 1, "монета подобрана один раз");
    assert_eq!(w.snapshot().game.coins, [1, 1], "счёт монет уровня");
    let coin = w.find("монета").unwrap();
    assert!(w.world_mut().get::<crate::world::Hidden>(coin).is_some());
    // Сохранение и загрузка в новый мир того же уровня: монета так и спрятана.
    let save = w.save().to_text();
    let mut w2 = world(&text);
    w2.load(&crate::SaveState::parse(&save).unwrap()).unwrap();
    let coin = w2.find("монета").unwrap();
    assert!(
        w2.world_mut().get::<crate::world::Hidden>(coin).is_some(),
        "монета вернулась после загрузки"
    );
    // Монета — не ключ; счёт монет уровня пережил загрузку.
    steps(&mut w2, 0, 1);
    assert_eq!(w2.snapshot().player.unwrap().keys, 0);
    assert_eq!(w2.snapshot().game.coins, [1, 1]);
}

/// Дм.4: падающая платформа дрожит под героем, падает вместе с ним и потом
/// появляется снова на месте.
#[test]
fn crumbling_platform_falls_and_comes_back() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, 0.3), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "мостик", at: (0.0, 0.0), crumble: (after: 0.5, back: 2.0),
        solids: [(at: (0.0, 0.0), size: (0.6, 0.1))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.6, 0.1), color: "#864")]),
]"##,
    );
    let mut w = world(&text);
    let e = w.find("мостик").unwrap();
    let at = |w: &mut SceneWorld| w.world_mut().get::<Placement>(e).unwrap().at;
    // Герой падает на мостик и стоит; полсекунды мостик на месте (дрожит).
    // Встаёт на мостик примерно на 10-м шаге; дрожит 30 шагов.
    let mut t = steps(&mut w, 0, 15);
    let p = w.snapshot().player.unwrap();
    assert!(p.on_ground && p.at[1] > 0.0, "стоит на мостике: {p:?}");
    t = steps(&mut w, t, 15);
    assert!(at(&mut w)[1].abs() < 1e-9, "ещё не упал: {:?}", at(&mut w));
    assert_eq!(w.is_hidden("мостик"), Some(false));
    // Упал вместе с героем, потом спрятан.
    t = steps(&mut w, t, 35);
    assert!(at(&mut w)[1] < -0.05, "падает: {:?}", at(&mut w));
    t = steps(&mut w, t, 60);
    assert_eq!(w.is_hidden("мостик"), Some(true));
    let p = w.snapshot().player.unwrap();
    assert!(p.at[1] < -0.6, "герой упал на пол: {p:?}");
    // Через back секунд — снова на месте.
    t = steps(&mut w, t, 130);
    let _ = t;
    assert_eq!(w.is_hidden("мостик"), Some(false));
    assert_eq!(at(&mut w), [0.0, 0.0]);
}

/// Дм.4: шипы кузни по часам прячутся в пол и выдвигаются; выдвинутые ранят героя,
/// спрятанные — нет.
#[test]
fn demo_spikes_go_up_and_down_by_the_clock() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let dir = root.join("scenes");
    let text = std::fs::read_to_string(dir.join("masterskaya-2.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    let spikes = w.find("шипы").unwrap();
    let hero = w.find("герой").unwrap();
    let at = file.nodes.iter().find(|n| n.name == "шипы").unwrap().at;
    // Враги кузни тоже ранят: здесь их нет.
    for n in file.nodes.iter().filter(|n| n.dummy.is_some()) {
        let e = w.find(&n.name).unwrap();
        w.world_mut().despawn(e);
    }
    let mut t = steps(&mut w, 0, 1);
    let mut wants = std::collections::BTreeSet::new();
    let (mut hurt_up, mut hurt_down) = (0, 0);
    // Шипы ранят по месту прошлого шага (двери едут после проверки касаний).
    let mut was_open = 0.0;
    for _ in 0..360 {
        // Герой стоит на шипах всё время (неуязвимость после удара — 1 с).
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([at.0, -0.64]);
        t = steps(&mut w, t, 1);
        let d = *w.world_mut().get::<crate::world::Door>(spikes).unwrap();
        wants.insert(d.want);
        let p = w.snapshot().player.unwrap();
        if p.hp < 5 {
            // Шипы в пути (0,15 с) ещё торчат: «спрятанные» — только совсем в полу.
            if was_open < 1.0 {
                hurt_up += 1;
            } else {
                hurt_down += 1;
            }
        }
        was_open = d.open;
        // Не дать герою кончиться: здоровье обратно.
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .health
            .hp = 5;
    }
    assert_eq!(wants.len(), 2, "часы переключали шипы");
    assert!(hurt_up >= 2, "выдвинутые ранят: {hurt_up}");
    assert_eq!(hurt_down, 0, "спрятанные не ранят");
}

/// Дм.6: сюжет демо — лесник в начале, старый мастер в конце — читается без ошибок и
/// предупреждений, разговоры стоят у предметов уровней.
#[test]
fn demo_story_reads_clean_and_talkers_stand_in_levels() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let (story, problems) = reyvec_story::Story::load_dir(&root.join("story"));
    let shown: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert!(problems.is_empty(), "{shown:#?}");
    for id in ["lesnik.vstrecha", "master.proshchanie"] {
        assert!(story.dialogs.contains_key(id), "нет диалога {id}");
    }
    for id in ["geroy", "lesnik", "master"] {
        assert!(story.characters.contains_key(id), "нет персонажа {id}");
    }
    let dir = root.join("scenes");
    for (level, talk) in [
        ("les-1.rscene", "lesnik.vstrecha"),
        ("masterskaya-2.rscene", "master.proshchanie"),
    ] {
        let text = std::fs::read_to_string(dir.join(level)).unwrap();
        let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        assert!(
            file.nodes.iter().any(|n| n.talk.as_deref() == Some(talk)),
            "{level}: нет разговора {talk}"
        );
    }
}

/// Дм.6б: длинные уровни демо проходимы обычным прыжком (двойной не нужен): от места
/// героя по полкам можно дойти до каждого выхода, флажка, ключа и собеседника, а каждая
/// монета висит не выше двойного прыжка над полкой, куда можно дойти. Двери в пути
/// считаются открытыми (решётку открывает ключ), гнилые доски — на месте, ездящие
/// платформы — в каждой точке своего пути; по колючкам не ходят. Враги не учитываются.
#[test]
fn demo_levels_can_be_walked_through() {
    use reyvec_game::nav::{Agent, NavMap};
    use reyvec_game::{Aabb, Collider};
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let dir = root.join("scenes");
    for name in [
        "les-1.rscene",
        "les-2.rscene",
        "masterskaya-1.rscene",
        "masterskaya-2.rscene",
    ] {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        let hero = file.nodes.iter().find(|n| n.name == "герой").unwrap();
        let tuning = hero.player.as_ref().unwrap().tuning();
        let agent = Agent::of(&tuning);
        let mut solids = Vec::new();
        let mut put = |at: [f64; 2], size: (f64, f64)| {
            solids.push(Collider::solid(Aabb::around(
                at,
                [size.0 * 0.5, size.1 * 0.5],
            )));
        };
        for n in file.nodes.iter().filter(|n| n.door.is_none()) {
            let rects: Vec<((f64, f64), (f64, f64))> = n
                .solids
                .iter()
                .map(|s| (s.at, s.size))
                .chain(n.shapes.iter().filter_map(|s| match s {
                    ShapeDesc::Rect {
                        at,
                        size,
                        solid: true,
                        ..
                    } => Some((*at, *size)),
                    _ => None,
                }))
                .collect();
            // Ездящая платформа — во всех точках пути: вбок через 0,2, вверх — так, чтобы
            // герой помещался между соседними точками (иначе полки закрывают друг друга).
            let mut offsets = vec![(0.0, 0.0)];
            if let Some(path) = &n.path {
                offsets.clear();
                for pair in path.points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let k = ((b.0 - a.0).abs() / 0.2)
                        .ceil()
                        .max(((b.1 - a.1).abs() / 0.34).floor())
                        .max(1.0) as usize;
                    for i in 0..=k {
                        let t = i as f64 / k as f64;
                        offsets.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
                    }
                }
            }
            for (at, size) in &rects {
                for o in &offsets {
                    put([n.at.0 + at.0 + o.0, n.at.1 + at.1 + o.1], *size);
                }
            }
        }
        let map = NavMap::build(&solids, &agent);
        let hw = agent.half[0];
        // Колючки (`damage`): полки под ними — не для ходьбы.
        let mut spiky: Vec<Aabb> = Vec::new();
        for n in file.nodes.iter().filter(|n| n.door.is_none()) {
            if !n.props.contains_key("damage") {
                continue;
            }
            for s in &n.shapes {
                let points: Vec<(f64, f64)> = match s {
                    ShapeDesc::Polygon { points, at, .. } => {
                        points.iter().map(|p| (p.0 + at.0, p.1 + at.1)).collect()
                    }
                    ShapeDesc::Rect { at, size, .. } => vec![
                        (at.0 - size.0 * 0.5, at.1 - size.1 * 0.5),
                        (at.0 + size.0 * 0.5, at.1 + size.1 * 0.5),
                    ],
                    _ => Vec::new(),
                };
                for p in points {
                    let at = [n.at.0 + p.0, n.at.1 + p.1];
                    spiky.push(Aabb { min: at, max: at });
                }
            }
        }
        let bad = |l: &reyvec_game::nav::Ledge| {
            spiky.iter().any(|a| {
                a.min[0] > l.x0 - hw
                    && a.min[0] < l.x1 + hw
                    && a.min[1] > l.y - 0.1
                    && a.min[1] < l.y + 0.2
            })
        };
        let feet = |n: &NodeDesc, up: f64| [n.at.0, n.at.1 - up];
        let from = map
            .ledge_under(feet(hero, agent.half[1]), 0.05, hw)
            .unwrap_or_else(|| panic!("{name}: герой не на полке"));
        // Куда можно дойти, не наступая на колючки. Батут (Дм.8ц) — ещё один путь: с
        // него достаются полки до его высоты (с запасом 0,9) на прыжок вбок.
        let springs: Vec<(usize, f64)> = file
            .nodes
            .iter()
            .filter_map(|n| {
                let h = n.spring?;
                let top = n
                    .shapes
                    .iter()
                    .filter_map(|s| match s {
                        ShapeDesc::Rect { at, size, .. } => Some(n.at.1 + at.1 + size.1 * 0.5),
                        _ => None,
                    })
                    .fold(f64::MIN, f64::max);
                map.ledge_under([n.at.0, top + 0.01], 0.05, hw)
                    .map(|i| (i, top + h * 0.9))
            })
            .collect();
        let mut open = vec![false; map.ledges.len()];
        let mut todo = vec![from];
        open[from] = true;
        loop {
            while let Some(i) = todo.pop() {
                for l in &map.links[i] {
                    let j = l.to();
                    if !open[j] && !bad(&map.ledges[j]) {
                        open[j] = true;
                        todo.push(j);
                    }
                }
            }
            let side = agent.reach(0.0).unwrap();
            for &(i, up) in &springs {
                if !open[i] {
                    continue;
                }
                let s = &map.ledges[i];
                for (j, l) in map.ledges.iter().enumerate() {
                    if !open[j]
                        && !bad(l)
                        && l.y <= up
                        && l.x1 >= s.x0 - side
                        && l.x0 <= s.x1 + side
                    {
                        open[j] = true;
                        todo.push(j);
                    }
                }
            }
            if todo.is_empty() {
                break;
            }
        }
        // `side` — насколько вбок от полки (монета над ямой берётся в прыжке).
        let reach = |at: [f64; 2], depth: f64, side: f64| {
            map.ledges.iter().enumerate().any(|(i, l)| {
                open[i]
                    && at[0] >= l.x0 - hw - side
                    && at[0] <= l.x1 + hw + side
                    && l.y <= at[1] + 1e-3
                    && at[1] - l.y <= depth
            })
        };
        let mut goals = 0;
        for n in &file.nodes {
            let (at, depth, side, what) = if n.exit.is_some() || n.checkpoint.is_some() {
                (feet(n, 0.3), 0.05, 0.0, "выход или флажок")
            } else if n.key || n.talk.is_some() {
                (feet(n, 0.0), tuning.jump * 0.8, 0.0, "ключ или собеседник")
            } else if n.coin && n.props.contains_key("secret") {
                // Тайник (Дм.8р): полка выше обычного прыжка, берётся двойным.
                let side = agent.reach(0.0).unwrap() * 0.5;
                (feet(n, 0.0), tuning.jump * 1.9, side, "монета тайника")
            } else if n.coin {
                let side = agent.reach(0.0).unwrap() * 0.5;
                (feet(n, 0.0), tuning.jump * 1.6, side, "монета")
            } else {
                continue;
            };
            goals += 1;
            assert!(
                reach(at, depth, side),
                "{name}: не дойти до «{}» ({what}) у {:?}",
                n.name,
                n.at
            );
        }
        assert!(goals >= 10, "{name}: целей {goals}");
    }
}

/// Дм.8в: бот проходит каждый уровень демо от места героя до финишного выхода (через
/// ключ, если он есть) по-настоящему: мир шагает, бот жмёт клавиши героя. Путь — тот же
/// поиск по полкам, что у врагов (`nav::Walker`), по твёрдому из снимка этого шага
/// (ездящие платформы — где они сейчас, закрытая решётка — стена); пути нет — бот ждёт
/// (платформа подъедет). Ямы с колючками для него — пропасть. Бот бессмертен (шипы его
/// не сбивают), врагов и разговоров в его прогоне нет. Печатает время каждого уровня.
#[test]
fn demo_bot_walks_every_level() {
    use reyvec_game::Action::{Jump, Left, Right, Up};
    use reyvec_game::nav::{Agent, NavMap, Walker};
    use reyvec_game::{Collider, InputFrame};
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let dir = root.join("scenes");
    let mut total = 0.0;
    for name in [
        "les-1.rscene",
        "les-2.rscene",
        "masterskaya-1.rscene",
        "masterskaya-2.rscene",
    ] {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        let hero_desc = file.nodes.iter().find(|n| n.name == "герой").unwrap();
        let agent = Agent::of(&hero_desc.player.as_ref().unwrap().tuning());
        // Колючки на дне ям: верх их дна для бота — пропасть.
        let spikes: Vec<(f64, f64, f64)> = file
            .nodes
            .iter()
            .filter(|n| n.door.is_none() && n.props.contains_key("damage"))
            .filter_map(|n| {
                let xs: Vec<(f64, f64)> = n
                    .shapes
                    .iter()
                    .flat_map(|s| match s {
                        ShapeDesc::Polygon { points, at, .. } => {
                            points.iter().map(|p| (p.0 + at.0, p.1 + at.1)).collect()
                        }
                        _ => Vec::new(),
                    })
                    .collect();
                let x0 = xs.iter().map(|p| p.0).reduce(f64::min)? + n.at.0;
                let x1 = xs.iter().map(|p| p.0).reduce(f64::max)? + n.at.0;
                let y = xs.iter().map(|p| p.1).reduce(f64::min)? + n.at.1;
                Some((x0, x1, y))
            })
            .collect();
        let pit_bottom = |c: &Collider| {
            spikes.iter().any(|&(x0, x1, y)| {
                (c.aabb.max[1] - y).abs() < 0.03 && c.aabb.min[0] < x1 && c.aabb.max[0] > x0
            })
        };
        // Цели по порядку: ключ, потом финишный выход.
        let mut goals: Vec<(String, [f64; 2])> = Vec::new();
        for n in file.nodes.iter().filter(|n| n.key) {
            goals.push((n.name.clone(), [n.at.0, n.at.1]));
        }
        let exit = file
            .nodes
            .iter()
            .find(|n| n.exit.as_ref().is_some_and(|e| e.finish))
            .unwrap();
        goals.push((exit.name.clone(), [exit.at.0, exit.at.1 - 0.29]));

        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        let hero = w.find("герой").unwrap();
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .god = true;
        // Разговоры держат героя, а листать их — дело окна: зоны разговоров убраны. Враги
        // тоже: живой враг загораживает дорогу, бот не дерётся. Враг с проводами (хозяин
        // горна открывает решётку) разбит сразу — его провода срабатывают как в игре.
        for n in file.nodes.iter().filter(|n| {
            n.dummy.is_some()
                || n.wires
                    .iter()
                    .any(|wire| wire.action == crate::WireAction::Talk)
        }) {
            let e = w.find(&n.name).unwrap();
            if n.dummy.is_some() && !n.wires.is_empty() {
                let mut target = w.world_mut().get_mut::<crate::world::Target>(e).unwrap();
                target.dummy.hurt(1000, [0.0, 0.0]);
            } else {
                w.world_mut().despawn(e);
            }
        }
        let mut t = steps(&mut w, 0, 30);
        let start = t;
        let mut walker = Walker::default();
        let mut waiter = Walker::default();
        #[derive(Clone, Copy)]
        enum Mode {
            Goal,
            Wait,
            Escape,
        }
        let mut mode = Mode::Goal;
        let mut jumping = false;
        let mut goal = 0;
        let mut prev: Vec<Collider> = Vec::new();
        let mut moved: Vec<bool> = Vec::new();
        let limit = 60 * 240;
        while goal < goals.len() {
            assert!(
                t - start < limit,
                "{name}: бот не дошёл до «{}» за {} с; герой у {:?}",
                goals[goal].0,
                limit / 60,
                w.snapshot()
                    .player
                    .map(|p| (p.at, p.vel, p.on_ground, p.hanging, p.anim))
            );
            let snap = w.snapshot();
            let p = snap.player.unwrap();
            let pos = [f64::from(p.at[0]), f64::from(p.at[1])];
            let target = goals[goal].1;
            let done = if goal + 1 == goals.len() {
                p.on_ground && (pos[0] - target[0]).abs() < 0.12
            } else {
                // Ключ подобран — его больше нет на месте (спрятан).
                let e = w.find(&goals[goal].0).unwrap();
                w.world_mut().get::<crate::world::Hidden>(e).is_some()
            };
            if done {
                goal += 1;
                walker = Walker::default();
                continue;
            }
            let solids: Vec<Collider> = snap
                .solids
                .iter()
                .filter(|c| !pit_bottom(c))
                .copied()
                .collect();
            let map = NavMap::build(&solids, &agent);
            // Что уже ездило (плот, лифт). Рушащаяся доска тоже подвижна, но стоит на
            // месте, пока цела, — она не довезёт.
            if prev.len() == snap.solids.len() {
                for (i, (c, was)) in snap.solids.iter().zip(&prev).enumerate() {
                    if snap.solids_dynamic[i] && c.aabb != was.aabb {
                        moved[i] = true;
                    }
                }
            } else {
                moved = vec![false; snap.solids.len()];
            }
            prev.clone_from(&snap.solids);
            // В воздухе ведёт тот, кто прыгнул: ходок к цели, к промежуточной полке или
            // прыжок из ямы.
            let mut steer = match (p.on_ground, mode) {
                (false, Mode::Wait) => waiter.steer(&map, &agent, pos, false, target),
                (false, Mode::Escape) => reyvec_game::nav::Steer {
                    move_x: (target[0] - pos[0]).signum(),
                    jump: false,
                },
                _ => walker.steer(&map, &agent, pos, p.on_ground, target),
            };
            if p.on_ground {
                mode = Mode::Goal;
            }
            if walker.going == reyvec_game::nav::Going::NoPath && p.on_ground {
                // Пути до цели пока нет: к полке, ближайшей к цели из тех, куда дойти
                // можно, и ждать там (ездящая платформа подъедет или довезёт).
                let feet = [pos[0], pos[1] - agent.half[1]];
                if let Some(from) = map.ledge_under(feet, 0.05, agent.half[0]) {
                    let mut open = vec![false; map.ledges.len()];
                    open[from] = true;
                    let mut todo = vec![from];
                    while let Some(i) = todo.pop() {
                        for l in &map.links[i] {
                            if !std::mem::replace(&mut open[l.to()], true) {
                                todo.push(l.to());
                            }
                        }
                    }
                    let near = |l: &reyvec_game::nav::Ledge| {
                        let x = target[0].clamp(l.x0, l.x1);
                        [x, l.y + 0.01]
                    };
                    // Ездящая полка (плот, лифт) рядом с целью довезёт туда, куда пешком нельзя:
                    // ждать на ней; иначе — у полки ближе всего к цели (там может быть дверь,
                    // которая откроется от касания, или подъедет плот).
                    let rides = |l: &reyvec_game::nav::Ledge| {
                        snap.solids.iter().zip(&moved).any(|(c, &moving)| {
                            moving
                                && (target[0] - l.x0.max(l.x1.min(target[0]))).abs() < 2.5
                                && (c.aabb.max[1] - l.y).abs() < 0.03
                                && c.aabb.min[0] < l.x1
                                && c.aabb.max[0] > l.x0
                        })
                    };
                    let d = |q: &[f64; 2]| (q[0] - target[0]).abs() + (q[1] - target[1]).abs();
                    let pick = |want_ride: bool| {
                        (0..map.ledges.len())
                            .filter(|&i| open[i] && rides(&map.ledges[i]) == want_ride)
                            .map(|i| near(&map.ledges[i]))
                            .min_by(|a, b| d(a).total_cmp(&d(b)))
                    };
                    let best = pick(true).or_else(|| pick(false));
                    if let Some(stop) = best {
                        steer = waiter.steer(&map, &agent, pos, p.on_ground, stop);
                        mode = Mode::Wait;
                    }
                } else {
                    // Не на полке — упал в яму: выпрыгнуть в сторону цели.
                    steer = reyvec_game::nav::Steer {
                        move_x: (target[0] - pos[0]).signum(),
                        jump: true,
                    };
                    mode = Mode::Escape;
                }
            } else if p.on_ground {
                waiter = Walker::default();
            }
            // Прыжок держится, пока герой летит вверх: полная высота.
            if steer.jump {
                jumping = true;
            } else if p.vel[1] <= 0.0 {
                jumping = false;
            }
            let mut held = Vec::new();
            if steer.move_x > 0.3 {
                held.push(Right);
            } else if steer.move_x < -0.3 {
                held.push(Left);
            }
            if jumping {
                held.push(Jump);
            }
            // Схватился за край — забраться наверх.
            if p.hanging {
                held.push(Up);
            }
            let pressed: Vec<_> = if steer.jump { vec![Jump] } else { Vec::new() };
            w.set_input(InputFrame::new(&held, &pressed));
            t = steps(&mut w, t, 1);
        }
        let seconds = (t - start) as f64 / 60.0;
        total += seconds;
        println!("Бот: {name} пройден за {seconds:.1} с");
    }
    println!("Бот: все уровни за {total:.1} с");
}

/// Дм.8г: взятый флажок поднят. На каждом уровне демо у каждого флажка серое полотнище
/// внизу видно, красное наверху спрятано; герой коснулся — наоборот, и так же после
/// сохранения и загрузки (гибель, «Продолжить»).
#[test]
fn demo_flag_goes_up_when_taken_and_stays_up_after_load() {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let mut flags = 0;
    for level in [
        "les-1.rscene",
        "les-2.rscene",
        "masterskaya-1.rscene",
        "masterskaya-2.rscene",
    ] {
        let text = std::fs::read_to_string(dir.join(level)).unwrap();
        let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
        for flag in file.nodes.iter().filter(|n| n.checkpoint.is_some()) {
            flags += 1;
            let make = || {
                let mut lib = library();
                SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap()
            };
            let hidden = |w: &mut SceneWorld, part: &str| {
                let e = w
                    .find(&format!("{}: {part}", flag.name))
                    .unwrap_or_else(|| panic!("{level}: нет «{}: {part}»", flag.name));
                w.world_mut().get::<crate::world::Hidden>(e).is_some()
            };
            let mut w = make();
            steps(&mut w, 0, 2);
            assert!(!hidden(&mut w, "опущен") && hidden(&mut w, "поднят"));
            let mut body = w.player_body().unwrap();
            body.pos = [flag.at.0, flag.at.1 - 0.15];
            body.vel = [0.0, 0.0];
            w.set_player_body(body);
            steps(&mut w, 2, 5);
            assert!(
                hidden(&mut w, "опущен") && !hidden(&mut w, "поднят"),
                "{level}: «{}» не поднялся",
                flag.name
            );
            let save = w.save().to_text();
            let mut w2 = make();
            w2.load(&crate::SaveState::parse(&save).unwrap()).unwrap();
            assert!(
                hidden(&mut w2, "опущен") && !hidden(&mut w2, "поднят"),
                "{level}: «{}» опустился после загрузки",
                flag.name
            );
        }
    }
    assert!(flags >= 4, "флажков {flags}");
}

/// Дм.8е: хозяин горна спит, пока герой далеко; герой вошёл в зал — бегает и ранит
/// (искрами или касанием); разбит — решётка к мастеру открывается, а сам он больше не
/// появляется (`respawn: 0`).
#[test]
fn demo_forge_boss_wakes_fights_and_opens_the_grate() {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-2.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    for n in file
        .nodes
        .iter()
        .filter(|n| n.dummy.is_some() && n.name != "Хозяин горна")
    {
        let e = w.find(&n.name).unwrap();
        w.world_mut().despawn(e);
    }
    let boss = w.find("Хозяин горна").unwrap();
    let grate = w.find("решётка к мастеру").unwrap();
    let hero = w.find("герой").unwrap();
    let boss_x = |w: &mut SceneWorld| {
        w.world_mut()
            .get::<crate::world::Target>(boss)
            .unwrap()
            .dummy
            .body
            .pos[0]
    };
    let put_hero = |w: &mut SceneWorld, x: f64| {
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([x, -0.64]);
    };
    let home = boss_x(&mut w);
    // Герой далеко — спит.
    put_hero(&mut w, home - 4.2);
    let mut t = steps(&mut w, 0, 180);
    assert!((boss_x(&mut w) - home).abs() < 0.05, "проснулся без героя");
    // Герой в зале — бегает и ранит.
    let hp = w.snapshot().player.unwrap().hp;
    let mut far: f64 = 0.0;
    for _ in 0..300 {
        put_hero(&mut w, home - 1.8);
        t = steps(&mut w, t, 1);
        far = far.max((boss_x(&mut w) - home).abs());
        let snap = w.snapshot();
        assert!(snap.scripts.errors.is_empty(), "{:?}", snap.scripts);
    }
    assert!(far > 0.2, "хозяин не двигался: {far}");
    assert!(
        w.snapshot().player.unwrap().hp < hp,
        "хозяин ни разу не ранил героя"
    );
    // Хозяин уровня в снимке (Дм.8): имя и здоровье для большой полоски.
    let view = w.snapshot().game.boss.expect("хозяина нет в снимке");
    assert_eq!(view.name, "Хозяин горна");
    assert_eq!(view.target.max_hp, 8);
    // Разбит — решётка поднимается.
    let grate_y = |w: &mut SceneWorld| w.world_mut().get::<Placement>(grate).unwrap().at[1];
    let closed = grate_y(&mut w);
    w.world_mut()
        .get_mut::<crate::world::Target>(boss)
        .unwrap()
        .dummy
        .hurt(1000, [0.0, 0.0]);
    put_hero(&mut w, home - 4.2);
    t = steps(&mut w, t, 120);
    assert!(grate_y(&mut w) > closed + 1.0, "решётка не открылась");
    assert!(w.snapshot().game.boss.is_none(), "разбитый хозяин в снимке");
    // И не появляется снова (обычные враги демо — через 60 с).
    steps(&mut w, t, 70 * 60);
    let alive = w
        .world_mut()
        .get::<crate::world::Target>(boss)
        .unwrap()
        .dummy
        .alive();
    assert!(!alive, "хозяин горна появился снова");
}

/// Дм.8з: детали звучат. Шипы кузни при каждом выходе играют свой файл (`shipy.wav`),
/// гнилая доска под героем скрипит и трещит (`Cue::Wood`).
#[test]
fn demo_details_make_sounds() {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-2.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    for n in file.nodes.iter().filter(|n| n.dummy.is_some()) {
        let e = w.find(&n.name).unwrap();
        w.world_mut().despawn(e);
    }
    let mut t = 0;
    let (mut seen, mut spikes) = (0, 0);
    for _ in 0..300 {
        t = steps(&mut w, t, 1);
        let snap = w.snapshot();
        let before = seen;
        for (s, e) in &snap.events {
            if *s > before
                && let GameEvent::Sound { file, .. } = e
                && snap.sounds[*file as usize].ends_with("shipy.wav")
            {
                spikes += 1;
            }
            seen = seen.max(*s);
        }
    }
    // Три шипа, часы 1,5 и 1,2 с: за 5 с выходят хотя бы по разу.
    assert!(spikes >= 3, "шипы звучали {spikes} раз");

    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, 0.3), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "мостик", at: (0.0, 0.0), crumble: (after: 0.5, back: 2.0),
        solids: [(at: (0.0, 0.0), size: (0.6, 0.1))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.6, 0.1), color: "#864")]),
]"##,
    );
    let mut w = world(&text);
    let (mut t, mut seen, mut wood) = (0, 0, Vec::new());
    for _ in 0..120 {
        t = steps(&mut w, t, 1);
        let before = seen;
        for (s, e) in w.snapshot().draw.events {
            if s > before
                && let GameEvent::Cue {
                    cue: crate::Cue::Wood,
                    burst,
                    ..
                } = e
            {
                wood.push(burst);
            }
            seen = seen.max(s);
        }
    }
    assert_eq!(wood, [false, true], "скрип, потом треск с обломками");
}

/// Дм.8р: тайник Опушки берётся двойным прыжком сбоку, а одним — нет. Герой стоит
/// левее полки: прыжок и вправо; на высоте — второй прыжок; монеты тайника взяты.
#[test]
fn demo_secret_shelf_needs_a_double_jump() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("les-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let secret: Vec<&NodeDesc> = file
        .nodes
        .iter()
        .filter(|n| n.coin && n.props.contains_key("secret"))
        .collect();
    assert_eq!(secret.len(), 3, "в тайнике три монеты");
    let shelf_x = secret.iter().map(|n| n.at.0).sum::<f64>() / 3.0;
    let run = |double: bool| {
        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        for n in file.nodes.iter().filter(|n| n.dummy.is_some()) {
            let e = w.find(&n.name).unwrap();
            w.world_mut().despawn(e);
        }
        let hero = w.find("герой").unwrap();
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([shelf_x - 0.75, -0.64]);
        let mut t = steps(&mut w, 0, 30);
        w.set_input(InputFrame::new(&[], &[Action::Jump]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump, Action::Right], &[]));
        t = steps(&mut w, t, 18);
        if double {
            w.set_input(InputFrame::new(&[Action::Right], &[Action::Jump]));
            t = steps(&mut w, t, 1);
        }
        w.set_input(InputFrame::new(&[Action::Jump, Action::Right], &[]));
        t = steps(&mut w, t, 30);
        w.set_input(InputFrame::new(&[], &[]));
        steps(&mut w, t, 60);
        secret
            .iter()
            .filter(|n| {
                let e = w.find(&n.name).unwrap();
                w.world_mut().get::<crate::world::Hidden>(e).is_some()
            })
            .count()
    };
    assert_eq!(run(false), 0, "тайник взят одним прыжком");
    assert!(run(true) >= 2, "двойным прыжком тайник не взять");
}

/// Дм.8с: подсказка таблички видна, пока герой в её касании.
#[test]
fn hint_shows_while_the_hero_stands_at_the_sign() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 3),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "табличка", at: (0.1, -0.6), touch: (0.6, 0.6), hint: "{прыжок} — прыжок",
        shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.15), color: "#8a6a40")]),
]"##,
    );
    let mut w = world(&text);
    let t = steps(&mut w, 0, 5);
    assert_eq!(w.snapshot().game.hint.as_deref(), Some("{прыжок} — прыжок"));
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([2.0, -0.7]);
    steps(&mut w, t, 5);
    assert_eq!(w.snapshot().game.hint, None, "отошёл — подсказки нет");
    // Пустая подсказка — ошибка файла.
    let bad = text.replace("\"{прыжок} — прыжок\"", "\" \"");
    assert!(SceneFile::parse(&bad).is_err());
}

/// Дм.8у: сердце лечит раненого героя и прячется; с полным здоровьем — лежит дальше.
#[test]
fn heart_heals_only_a_hurt_hero() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2), hp: 5),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "сердце", at: (0.0, -0.7), heal: 2,
        shapes: [Circle(at: (0.0, 0.0), r: 0.04, color: "#e0473f")]),
]"##,
    );
    let mut w = world(&text);
    let t = steps(&mut w, 0, 5);
    let heart = w.find("сердце").unwrap();
    assert!(
        w.world_mut().get::<crate::world::Hidden>(heart).is_none(),
        "здоровый герой взял сердце"
    );
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .health
        .hp = 2;
    steps(&mut w, t, 3);
    assert!(w.world_mut().get::<crate::world::Hidden>(heart).is_some());
    assert_eq!(w.snapshot().player.unwrap().hp, 4);
    // Монетой сердце не считается.
    assert_eq!(w.snapshot().game.coins, [0, 0]);
    let bad = text.replace("heal: 2,", "heal: 2, coin: true,");
    assert!(SceneFile::parse(&bad).is_err());
}

/// Дм.8ц: батут подбрасывает вставшего на него героя на свою высоту, без кнопки.
#[test]
fn spring_throws_the_hero_up() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.4), player: (size: (0.1, 0.2), hp: 3, jump: 0.6, jump_time: 0.36),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "батут", at: (0.0, -0.75), spring: 1.5,
        shapes: [Rect(at: (0.0, 0.0), size: (0.4, 0.1), color: "#c05030", solid: true)]),
]"##,
    );
    let mut w = world(&text);
    let mut top = f32::MIN;
    let mut t = 0;
    for _ in 0..120 {
        t = steps(&mut w, t, 1);
        top = top.max(w.snapshot().player.unwrap().at[1]);
    }
    // Верх батута -0.7, середина героя на нём -0.6: взлёт на 1,5 → около 0,9.
    assert!((top - 0.9).abs() < 0.08, "взлетел до {top}");
    let bad = text.replace("color: \"#c05030\", solid: true", "color: \"#c05030\"");
    assert!(SceneFile::parse(&bad).is_err(), "батут без твёрдого");
}

/// Дм.8ц: батут Чащи забрасывает героя на высокую ветку — монеты над ней взяты.
#[test]
fn demo_spring_reaches_the_high_branch() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("les-2.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let pad = file.nodes.iter().find(|n| n.spring.is_some()).unwrap();
    let mut lib = library();
    let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
    for n in file.nodes.iter().filter(|n| n.dummy.is_some()) {
        let e = w.find(&n.name).unwrap();
        w.world_mut().despawn(e);
    }
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([pad.at.0, pad.at.1 + 0.4]);
    let coins_before = {
        steps(&mut w, 0, 1);
        w.snapshot().game.coins[0]
    };
    // Взлёт без кнопок; в полёте вверх — вправо, на ветку.
    let mut t = steps(&mut w, 1, 22);
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    t = steps(&mut w, t, 40);
    w.set_input(InputFrame::new(&[], &[]));
    steps(&mut w, t, 60);
    let snap = w.snapshot();
    assert!(
        snap.game.coins[0] >= coins_before + 2,
        "монеты на ветке не взяты: {:?}, герой у {:?}",
        snap.game.coins,
        snap.player.unwrap().at
    );
}

/// Дм.8ч: пресс перед дверью в кузню бьёт стоящего под ним, а рядом — нет.
#[test]
fn demo_press_hurts_only_under_it() {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let press = file.nodes.iter().find(|n| n.name == "пресс 1").unwrap();
    let hp_after = |x: f64| {
        let mut lib = library();
        let mut w = SceneWorld::new(&file, &mut lib, &mut ShapeCache::new()).unwrap();
        for n in file.nodes.iter().filter(|n| n.dummy.is_some()) {
            let e = w.find(&n.name).unwrap();
            w.world_mut().despawn(e);
        }
        let hero = w.find("герой").unwrap();
        let mut t = 0;
        for _ in 0..180 {
            w.world_mut()
                .get_mut::<crate::world::Player>(hero)
                .unwrap()
                .body = reyvec_game::Body::new([x, -0.64]);
            t = steps(&mut w, t, 1);
        }
        let p = w.snapshot().player.unwrap();
        (p.hp, p.max_hp)
    };
    let (hp, max) = hp_after(press.at.0);
    assert!(hp < max, "пресс не ударил стоящего под ним");
    let (hp, max) = hp_after(press.at.0 - 0.4);
    assert_eq!(hp, max, "пресс ударил стоящего рядом");
}

/// Жн.3: закрытый прыжок в воздухе не работает, пока герой не подберёт находку с
/// `remember: "ability.double_jump"`; найденное помнит новый мир той же игры и
/// сохранение (Жн.1), а «Новая игра» забывает.
#[test]
fn found_ability_opens_and_is_remembered() {
    use reyvec_game::{Action, InputFrame};
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7),
        player: (size: (0.1, 0.2), air_jumps: 1, locked: ["double_jump"]),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "перо", at: (2.5, -0.7), remember: "ability.double_jump",
        shapes: [Circle(at: (0.0, 0.0), r: 0.04, color: "#fc0")]),
]"##,
    );
    // Прыжок, в верхней точке — второй; самая большая высота героя.
    let peak = |w: &mut SceneWorld, mut t: usize| -> (f64, usize) {
        t = steps(w, t, 40);
        let mut top = f64::MIN;
        w.set_input(InputFrame::new(&[], &[Action::Jump]));
        t = steps(w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump], &[]));
        for _ in 0..18 {
            t = steps(w, t, 1);
            top = top.max(w.player_body().unwrap().pos[1]);
        }
        w.set_input(InputFrame::new(&[], &[Action::Jump]));
        t = steps(w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump], &[]));
        for _ in 0..60 {
            t = steps(w, t, 1);
            top = top.max(w.player_body().unwrap().pos[1]);
        }
        w.set_input(InputFrame::new(&[], &[]));
        (top, steps(w, t, 60))
    };
    let mut w = world(&text);
    let (closed, t) = peak(&mut w, 0);
    let feather = w.find("перо").unwrap();
    assert!(w.world_mut().get::<crate::world::Hidden>(feather).is_none());
    // Герой у находки: она прячется, в памяти — умение.
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([2.5, -0.7]);
    let t = steps(&mut w, t, 3);
    assert!(w.world_mut().get::<crate::world::Hidden>(feather).is_some());
    assert!(crate::abilities::unlocked(
        &reyvec_script::lock_progress(&w.progress()),
        "double_jump"
    ));
    let (open, _) = peak(&mut w, t);
    assert!(
        open > closed + 0.15,
        "второй прыжок не поднял: {closed:.3} → {open:.3}"
    );

    // Новый мир той же игры (другой уровень): та же память.
    let mut next = world(&text);
    next.keep_progress_from(&w);
    assert!(std::sync::Arc::ptr_eq(&next.progress(), &w.progress()));
    let (again, _) = peak(&mut next, 0);
    assert!(again > closed + 0.15, "новый уровень забыл умение");

    // Сохранение несёт память; мир без неё её не придумывает.
    let saved = w.save();
    assert!(
        saved
            .progress
            .as_deref()
            .unwrap()
            .contains("ability.double_jump")
    );
    let mut loaded = world(&text);
    loaded.load(&saved).unwrap();
    assert!(crate::abilities::unlocked(
        &reyvec_script::lock_progress(&loaded.progress()),
        "double_jump"
    ));
    assert!(world(&text).save().progress.is_none());

    // Неизвестное умение — ошибка файла словами.
    let bad = text.replace("locked: [\"double_jump\"]", "locked: [\"fly\"]");
    let e = SceneFile::parse(&bad).unwrap_err().to_string();
    assert!(e.contains("fly"), "{e}");
}

/// Витрина, Кладовая (Жн.1, Жн.3): уступ с кристаллом берётся только прыжком в воздухе,
/// яма второй комнаты — только рывком в прыжке. Умения открывает память игры.
#[test]
fn showcase_storeroom_needs_the_found_abilities() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let open = |name: &str, memory: &[&str]| {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
        let w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
        for key in memory {
            reyvec_script::lock_progress(&w.progress()).set(
                reyvec_script::Layer::Game,
                key,
                reyvec_script::Value::Bool(true),
            );
        }
        w
    };
    let put = |w: &mut SceneWorld, x: f64| {
        let hero = w.find("герой").unwrap();
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([x, -0.64]);
    };
    let hero_at = |w: &mut SceneWorld| w.player_body().unwrap().pos;

    // Кладовая 1: разбег к уступу, прыжок, (второй прыжок), держим вправо.
    let shelf = |double: bool| {
        let mut w = open(
            "kladovaya-1.rscene",
            &["ability.double_jump"][..usize::from(double)],
        );
        put(&mut w, 1.2);
        let mut t = steps(&mut w, 0, 20);
        w.set_input(InputFrame::new(&[Action::Right], &[Action::Jump]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump, Action::Right], &[]));
        t = steps(&mut w, t, 20);
        w.set_input(InputFrame::new(&[Action::Right], &[Action::Jump]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump, Action::Right], &[]));
        t = steps(&mut w, t, 40);
        w.set_input(InputFrame::new(&[], &[]));
        steps(&mut w, t, 30);
        let crystal = w.find("кристалл").unwrap();
        w.world_mut().get::<crate::world::Hidden>(crystal).is_some()
    };
    assert!(!shelf(false), "кристалл взят без прыжка в воздухе");
    assert!(shelf(true), "прыжком в воздухе на уступ не попасть");

    // Решётка у двери (Жн.4, Жн.6): герой на уступе упирается в неё; ключ в руке и
    // клавиша «взять» у решётки — решётки нет.
    let gate = |key: bool| {
        let mut w = open("kladovaya-1.rscene", &[]);
        if key {
            let memory = w.progress();
            let mut m = reyvec_script::lock_progress(&memory);
            m.set(
                reyvec_script::Layer::Game,
                "item.klyuch_sklad",
                reyvec_script::Value::Int(1),
            );
            m.set(
                reyvec_script::Layer::Game,
                "hand",
                reyvec_script::Value::Text("klyuch_sklad".into()),
            );
        }
        let hero = w.find("герой").unwrap();
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([2.2, 0.25]);
        let t = steps(&mut w, 0, 20);
        w.set_input(InputFrame::new(&[Action::Right], &[]));
        let t = steps(&mut w, t, 40);
        w.set_input(InputFrame::new(&[Action::Right], &[Action::Grab]));
        let t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Right], &[]));
        steps(&mut w, t, 40);
        let bars = w.find("решётка").unwrap();
        let gone = w.world_mut().get::<crate::world::Hidden>(bars).is_some();
        (gone, hero_at(&mut w)[0])
    };
    let (gone, x) = gate(false);
    assert!(!gone && x < 2.75, "без ключа решётка пропустила: x = {x}");
    let (gone, x) = gate(true);
    assert!(gone && x > 2.75, "с ключом решётка не открылась: x = {x}");

    // Кладовая 2: разбег к яме, прыжок у края, в воздухе рывок.
    let pit = |dash: bool| {
        let memory: &[&str] = if dash {
            &["ability.dash", "ability.double_jump"]
        } else {
            &["ability.double_jump"]
        };
        let mut w = open("kladovaya-2.rscene", memory);
        put(&mut w, -2.0);
        let mut t = steps(&mut w, 0, 20);
        w.set_input(InputFrame::new(&[Action::Right], &[]));
        while hero_at(&mut w)[0] < -0.38 && t < 400 {
            t = steps(&mut w, t, 1);
        }
        w.set_input(InputFrame::new(&[Action::Right], &[Action::Jump]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Jump, Action::Right], &[]));
        t = steps(&mut w, t, 6);
        w.set_input(InputFrame::new(&[Action::Right], &[Action::Dash]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[Action::Right], &[]));
        t = steps(&mut w, t, 60);
        let at = hero_at(&mut w);
        w.set_input(InputFrame::new(&[], &[]));
        steps(&mut w, t, 1);
        at
    };
    let without = pit(false);
    assert!(
        without[0] < 0.8 || without[1] < -0.8,
        "яму перепрыгнули без рывка: {without:?}"
    );
    let with = pit(true);
    assert!(
        with[0] > 0.8 && with[1] > -0.8,
        "рывком яму не перелететь: {with:?}"
    );
}

/// Жн.2: предмет без фигур рисуется значком из столбца `znachok`; взятый — пропадает.
#[test]
fn item_without_shapes_is_drawn_by_its_icon() {
    let dir = std::env::temp_dir().join(format!("reyvec-icon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("ikonki")).unwrap();
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, 2, 4);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[200; 32]).unwrap();
    }
    std::fs::write(dir.join("ikonki/kamen.png"), &bytes).unwrap();
    std::fs::write(
        dir.join("data/predmety.rtable"),
        r#"(format: "reyvec-table", version: 1, title: "Предметы",
    columns: [
        (id: "name", title: "Название", kind: Text, required: true),
        (id: "znachok", title: "Значок", kind: Asset),
    ],
    rows: [(id: "kamen", values: {"name": "Камень", "znachok": "ikonki/kamen.png"})],
)"#,
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    (name: "герой", at: (-2.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "камень", at: (1.0, -0.7), item: "kamen", touch: (0.2, 0.2)),
    (name: "второй", at: (1.5, -0.7), item: "kamen", touch: (0.2, 0.2)),
]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    steps(&mut w, 0, 5);
    let icons = |w: &mut SceneWorld| {
        let scene = w.snapshot();
        let out: Vec<_> = scene
            .items
            .iter()
            .filter_map(|i| match i {
                SceneItem::Image(img) => Some(*img),
                _ => None,
            })
            .collect();
        (out, scene.images.len())
    };
    let (shown, kinds) = icons(&mut w);
    assert_eq!((shown.len(), kinds), (2, 1), "два значка одной картинки");
    // Высота — по касанию (0,2), ширина — по сторонам картинки (2×4).
    let t = shown[0].transform.as_coeffs();
    let (sx, sy) = (t[0], t[3]);
    assert!((sy - 0.2).abs() < 1e-6 && (sx - 0.1).abs() < 1e-6, "{t:?}");
    // Герой берёт камень — значок пропадает.
    w.set_player_body(reyvec_game::Body::new([1.0, -0.7]));
    steps(&mut w, 5, 10);
    assert_eq!(icons(&mut w).0.len(), 1, "взятый камень не рисуется");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Жн.2, Жн.4: предмет из таблицы `predmety` подбирается в память игры (`item.<имя>`,
/// умение строки — тоже), преграда с условием `has("klyuch")` стоит, пока ключа нет.
#[test]
fn item_from_the_table_opens_the_barrier() {
    let dir = std::env::temp_dir().join(format!("reyvec-items-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data/predmety.rtable"),
        r#"(format: "reyvec-table", version: 1, title: "Предметы",
    columns: [
        (id: "name", title: "Название", kind: Text, required: true),
        (id: "vid", title: "Вид", kind: Choice(["klyuch", "umenie"])),
        (id: "umenie", title: "Умение", kind: Text),
    ],
    rows: [
        (id: "klyuch", values: {"name": "Ключ", "vid": "klyuch"}),
        (id: "sapogi", values: {"name": "Сапоги", "vid": "umenie", "umenie": "wall_jump"}),
    ],
)"#,
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "ключ", at: (1.5, -0.7), item: "klyuch",
        shapes: [Circle(at: (0.0, 0.0), r: 0.04, color: "#fc0")]),
    (name: "сапоги", at: (-1.5, -0.7), item: "sapogi",
        shapes: [Circle(at: (0.0, 0.0), r: 0.04, color: "#0cf")]),
    (name: "сундук", at: (-3.0, -0.7), item: "klyuch", touch: (0.3, 0.3),
        spot: (verb: "открыть", stays: true),
        shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.15), color: "#8a6a40")]),
    (name: "решётка", at: (3.0, -0.5), barrier: "has(\"klyuch\")",
        solids: [(at: (0.0, 0.0), size: (0.1, 0.6))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.6), color: "#888")]),
]"##,
    );
    let open = |text: &str| -> Result<SceneWorld, String> {
        let file = SceneFile::parse_in(text, Some(&dir)).map_err(|e| e.to_string())?;
        SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).map_err(|e| e.to_string())
    };
    let mut w = open(&text).unwrap();
    let hidden = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut().get::<crate::world::Hidden>(e).is_some()
    };
    let put = |w: &mut SceneWorld, x: f64| {
        let hero = w.find("герой").unwrap();
        w.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([x, -0.7]);
    };
    let t = steps(&mut w, 0, 30);
    assert!(!hidden(&mut w, "решётка"), "без ключа преграда стоит");
    put(&mut w, -1.5);
    let t = steps(&mut w, t, 3);
    put(&mut w, 1.5);
    let t = steps(&mut w, t, 3);
    assert!(hidden(&mut w, "ключ") && hidden(&mut w, "сапоги"));
    {
        let host = w.progress();
        let m = reyvec_script::lock_progress(&host);
        assert_eq!(m.game["item.klyuch"], reyvec_script::Value::Int(1));
        assert!(
            crate::abilities::unlocked(&m, "wall_jump"),
            "умение из строки"
        );
    }
    let t = steps(&mut w, t, 15);
    assert!(hidden(&mut w, "решётка"), "с ключом преграда пропала");

    // Сундук (Жн.5, `stays`): касанием не открыть, клавишей «взять» — ключ, сундук стоит,
    // второй раз ничего не даёт.
    let count =
        |w: &SceneWorld| reyvec_script::lock_progress(&w.progress()).game["item.klyuch"].clone();
    put(&mut w, -3.0);
    let mut t = steps(&mut w, t, 5);
    assert_eq!(
        count(&w),
        reyvec_script::Value::Int(1),
        "касанием не открыт"
    );
    for _ in 0..2 {
        w.set_input(reyvec_game::InputFrame::new(
            &[],
            &[reyvec_game::Action::Grab],
        ));
        t = steps(&mut w, t, 1);
        w.set_input(reyvec_game::InputFrame::new(&[], &[]));
        t = steps(&mut w, t, 3);
    }
    assert_eq!(
        count(&w),
        reyvec_script::Value::Int(2),
        "из сундука один ключ"
    );
    assert!(!hidden(&mut w, "сундук"), "сундук стоит");

    // Нет строки в таблице и ошибка в условии — ошибки файла словами.
    let e = open(&text.replace("item: \"klyuch\"", "item: \"klyuch2\""))
        .err()
        .unwrap();
    assert!(e.contains("klyuch2") && e.contains("sapogi"), "{e}");
    let e = open(&text.replace("has(\\\"klyuch\\\")", "has("))
        .err()
        .unwrap();
    assert!(e.contains("barrier"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Жн.5: «Место» — подсказка «{взять} — открыть сундук», по «взять» сигнал `Used`
/// проводам, текст «смотреть», а предмет у места берётся только клавишей, не касанием.
#[test]
fn spot_shows_a_prompt_and_acts_by_the_take_key() {
    use reyvec_game::{Action, InputFrame};
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "сундук", at: (0.1, -0.7), touch: (0.4, 0.4),
        spot: (verb: "открыть", look: "Внутри монетка", once: true),
        wires: [(on: Used, to: "монетка", do: Show)],
        shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.15), color: "#8a6a40")]),
    (name: "монетка", at: (2.0, 0.5), props: {"hidden": true}, coin: true,
        shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#fc0")]),
    (name: "орех", at: (-2.0, -0.7), touch: (0.4, 0.4), spot: (name: "орех"),
        shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#a60")]),
]"##,
    );
    let mut w = world(&text);
    let press = |w: &mut SceneWorld, t: usize| {
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        let t = steps(w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        steps(w, t, 3)
    };
    let hidden = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut().get::<crate::world::Hidden>(e).is_some()
    };
    let t = steps(&mut w, 0, 5);
    assert_eq!(
        w.snapshot().game.hint.as_deref(),
        Some("{взять} — открыть сундук")
    );
    let t = press(&mut w, t);
    assert!(!hidden(&mut w, "монетка"), "провод Used показал монетку");
    assert_eq!(w.snapshot().game.hint.as_deref(), Some("Внутри монетка"));
    let t = steps(&mut w, t, 300);
    assert_eq!(
        w.snapshot().game.hint,
        None,
        "сундук один раз: подсказки больше нет"
    );

    // Орех — предмет «Места»: касанием не берётся, клавишей — берётся.
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([-2.0, -0.7]);
    let t = steps(&mut w, t, 10);
    assert!(!hidden(&mut w, "орех"), "касанием не взят");
    assert_eq!(
        w.snapshot().game.hint.as_deref(),
        Some("{взять} — осмотреть орех")
    );
    press(&mut w, t);
    assert!(!hidden(&mut w, "орех"), "без item место не прячется");

    // У места с item по клавише предмет берётся; провод Used — только у предмета с spot.
    let e = SceneFile::parse(&text.replace(
        "(name: \"монетка\", at: (2.0, 0.5), props: {\"hidden\": true}, coin: true,",
        "(name: \"монетка\", at: (2.0, 0.5), props: {\"hidden\": true}, coin: true, wires: [(on: Used, to: \"орех\", do: Hide)],",
    ))
    .expect_err("Used без spot — ошибка");
    assert!(e.to_string().contains("spot"), "{e}");
}

/// Жн.6: «использовать на» — место с `uses` действует только от подходящего предмета в
/// руке: без него `look`, с чужим — `wrong`, с нужным — `say`, отметка и трата.
#[test]
fn spot_uses_only_the_right_item_from_the_hand() {
    use reyvec_game::{Action, InputFrame};
    use reyvec_script::{Layer, Value};
    let dir = std::env::temp_dir().join(format!("reyvec-uses-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data/predmety.rtable"),
        r#"(format: "reyvec-table", version: 1, title: "Предметы",
    columns: [(id: "name", title: "Название", kind: Text, required: true)],
    rows: [
        (id: "klyuch", values: {"name": "Ключ"}),
        (id: "yabloko", values: {"name": "Яблоко"}),
    ],
)"#,
    )
    .unwrap();
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "герой", at: (0.0, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "замок", at: (0.1, -0.7), touch: (0.4, 0.4),
        spot: (verb: "открыть", look: "Заперто", wrong: "Не подходит",
            uses: [(item: "klyuch", say: "Открыто", spend: true, flag: "zamok")]),
        shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.15), color: "#888")]),
    (name: "дверца", at: (1.5, -0.5), barrier: "flag(\"zamok\")",
        solids: [(at: (0.0, 0.0), size: (0.1, 0.6))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.6), color: "#666")]),
]"##,
    );
    let file = SceneFile::parse_in(&text, Some(&dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let press = |w: &mut SceneWorld, t: usize| {
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        let t = steps(w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        steps(w, t, 3)
    };
    let memory = w.progress();
    let set =
        |name: &str, v: Value| reyvec_script::lock_progress(&memory).set(Layer::Game, name, v);
    let t = steps(&mut w, 0, 5);
    let t = press(&mut w, t);
    assert_eq!(
        w.snapshot().game.hint.as_deref(),
        Some("Заперто"),
        "в руке пусто"
    );
    set("item.yabloko", Value::Int(1));
    set("item.klyuch", Value::Int(1));
    set("hand", Value::Text("yabloko".into()));
    let t = press(&mut w, t);
    assert_eq!(w.snapshot().game.hint.as_deref(), Some("Не подходит"));
    set("hand", Value::Text("klyuch".into()));
    let t = press(&mut w, t);
    assert_eq!(w.snapshot().game.hint.as_deref(), Some("Открыто"));
    {
        let m = reyvec_script::lock_progress(&memory);
        assert_eq!(m.game.get("item.klyuch"), None, "ключ потрачен");
        assert_eq!(m.game.get("hand"), None, "рука пуста");
        assert_eq!(m.game["zamok"], Value::Bool(true));
    }
    steps(&mut w, t, 15);
    let e = w.find("дверца").unwrap();
    assert!(
        w.world_mut().get::<crate::world::Hidden>(e).is_some(),
        "дверца пропала"
    );
    // Предмет из uses, которого нет в таблице, — ошибка файла.
    let bad = text.replace("item: \"klyuch\"", "item: \"klyuch2\"");
    let file = SceneFile::parse_in(&bad, Some(&dir)).unwrap();
    let e = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
        .err()
        .map(|e| e.to_string())
        .unwrap();
    assert!(e.contains("klyuch2"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Жн.7: ящик с `mouse: true` берётся мышью и едет за ней по клетке; в стену не едет,
/// без кнопки мыши стоит; ящик без `mouse` мышь не двигает.
#[test]
fn block_follows_the_mouse_by_cells() {
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "стена", solids: [(at: (1.2, -0.5), size: (0.2, 0.6))]),
    (name: "ящик", at: (0.0, -0.65), block: (mouse: true),
        solids: [(at: (0.0, 0.0), size: (0.3, 0.3))]),
    (name: "чужой", at: (-1.5, -0.65), block: (),
        solids: [(at: (0.0, 0.0), size: (0.3, 0.3))]),
]"##,
    );
    let mut w = world(&text);
    let x = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut().get::<crate::Placement>(e).unwrap().at[0]
    };
    let mut t = steps(&mut w, 0, 10);
    let mut drag = |w: &mut SceneWorld, at: [f64; 2], held: bool, n: usize| {
        w.set_pointer(crate::Pointer {
            at,
            held,
            blast: false,
        });
        t = steps(w, t, n);
    };
    drag(&mut w, [0.0, -0.65], true, 2);
    drag(&mut w, [0.4, -0.65], true, 30);
    let one = x(&mut w, "ящик");
    assert!((one - 0.3).abs() < 1e-6, "одна клетка вправо: {one}");
    // Мышь далеко за стеной: ящик доезжает до стены и встаёт.
    drag(&mut w, [3.0, -0.65], true, 120);
    let stop = x(&mut w, "ящик");
    assert!((stop - 0.9).abs() < 1e-6, "у стены: {stop}");
    // Отпустили и повели обратно — стоит.
    drag(&mut w, [3.0, -0.65], false, 2);
    drag(&mut w, [-2.0, -0.65], false, 60);
    assert!((x(&mut w, "ящик") - 0.9).abs() < 1e-6);
    // Ящик без `mouse` не берётся.
    drag(&mut w, [-1.5, -0.65], true, 2);
    drag(&mut w, [-0.5, -0.65], true, 60);
    assert!((x(&mut w, "чужой") + 1.5).abs() < 1e-6);
}

/// Жн.7: ящик по клеткам — герой упирается и идёт, ящик сдвигается ровно на клетку;
/// в стену не едет; над ямой падает по клеткам; стоя на плите, нажимает её. Рычаг
/// места поворачивается на 90° за действие.
#[test]
fn block_moves_by_cells_falls_and_presses_a_plate() {
    use reyvec_game::{Action, InputFrame};
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (-1.0, -0.9), size: (4.0, 0.2)), (at: (1.6, -1.4), size: (2.0, 0.2))]),
    (name: "стена", solids: [(at: (2.7, -0.6), size: (0.2, 2.0))]),
    (name: "герой", at: (-0.6, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    (name: "ящик", at: (-0.25, -0.65), block: (),
        solids: [(at: (0.0, 0.0), size: (0.3, 0.3))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.3), color: "#a0703c")]),
    (name: "плита", at: (2.05, -1.28), button: (size: (0.3, 0.04)),
        wires: [(on: Pressed, to: "дверь", do: Open)]),
    (name: "дверь", at: (-2.0, -0.5), door: (by: (0.0, 0.6)),
        solids: [(at: (0.0, 0.0), size: (0.1, 0.6))]),
    (name: "рычаг", at: (-1.5, -0.7), touch: (0.3, 0.3), spot: (verb: "повернуть", turn: 90),
        shapes: [Rect(at: (0.0, 0.05), size: (0.03, 0.12), color: "#888")]),
]"##,
    );
    let mut w = world(&text);
    let at = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        *w.world_mut().get::<crate::Placement>(e).unwrap()
    };
    let t = steps(&mut w, 0, 20);
    let x0 = at(&mut w, "ящик").at[0];
    // Короткое касание — не толчок; держим вправо — ящик едет на клетку (свою ширину).
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    let t = steps(&mut w, t, 40);
    w.set_input(InputFrame::new(&[], &[]));
    let t = steps(&mut w, t, 30);
    let x1 = at(&mut w, "ящик").at[0];
    let moved = x1 - x0;
    assert!(
        ((moved / 0.3).round() * 0.3 - moved).abs() < 1e-6 && moved > 0.0,
        "ход ровно клетками: {x0} → {x1}"
    );
    // Толкаем дальше: ящик доезжает до края пола и падает в яму на плиту.
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    let t = steps(&mut w, t, 400);
    w.set_input(InputFrame::new(&[], &[]));
    let t = steps(&mut w, t, 60);
    let p = at(&mut w, "ящик").at;
    assert!(p[1] < -1.0, "ящик упал в яму: {p:?}");
    assert!(p[0] < 2.6, "в стену не заехал: {p:?}");
    let door = w.find("дверь").unwrap();
    assert!(
        w.world_mut().get::<crate::Door>(door).unwrap().want,
        "ящик на плите открыл дверь"
    );
    // Рычаг: действие — поворот на 90°.
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([-1.5, -0.7]);
    let t = steps(&mut w, t, 10);
    w.set_input(InputFrame::new(&[], &[Action::Grab]));
    let t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    steps(&mut w, t, 60);
    assert!((at(&mut w, "рычаг").angle - 90.0).abs() < 1e-6);
}

/// Жн.7, витрина «Мастерская задачек 1»: первый ящик — в яму на плиту (ворота
/// открылись), рычаг роняет второй ящик, его — к уступу, с него — наверх к выходу.
/// Без ящика на уступ не запрыгнуть.
/// Жн.15–17: «Арена сверху». Герой с палкой входит на арену — двери встают, выходит
/// первая волна; герой бьёт слизней (захват цели сам наводит удар), волны кончаются —
/// двери прячутся, видны три награды; взял лук — остальные пропали, лук стреляет.
#[test]
fn showcase_arena_closes_waves_and_gives_one_reward() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("arena-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let hidden = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut().get::<GlobalPlacement>(e).unwrap().hidden
    };
    let alive = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut()
            .get::<crate::world::Target>(e)
            .unwrap()
            .dummy
            .alive()
    };
    let mut t = steps(&mut w, 0, 5);
    assert!(hidden(&mut w, "дверь входа"));
    assert!(!alive(&mut w, "слизень 1"), "волна ждёт");
    // На арену: идём вправо по коридору.
    w.debug(&crate::world::DebugCommand::Teleport([2.2, 0.0]))
        .unwrap();
    t = steps(&mut w, t, 3);
    assert!(!hidden(&mut w, "дверь входа"), "двери встали");
    assert!(alive(&mut w, "слизень 1") && !alive(&mut w, "слизень 3"));
    // Бой: стоим и бьём; слизни идут сами, захват цели наводит удар. Герою не дадим
    // погибнуть: бессмертие из консоли.
    w.debug(&crate::world::DebugCommand::God(Some(true)))
        .unwrap();
    for i in 0..2400 {
        let attack = i % 12 == 0;
        let pressed: &[Action] = if attack { &[Action::Attack] } else { &[] };
        w.set_input(InputFrame::new(&[], pressed));
        t = steps(&mut w, t, 1);
        if !hidden(&mut w, "награда: лук") {
            break;
        }
    }
    w.set_input(InputFrame::new(&[], &[]));
    for i in 1..=5 {
        assert!(
            !alive(&mut w, &format!("слизень {i}")),
            "слизень {i} побеждён"
        );
    }
    t = steps(&mut w, t, 2);
    assert!(
        hidden(&mut w, "дверь входа") && hidden(&mut w, "дверь выхода"),
        "двери открыты"
    );
    assert!(!hidden(&mut w, "награда: сердце"));
    // Взял лук: прочие награды пропали.
    w.debug(&crate::world::DebugCommand::Teleport([2.3, 1.0]))
        .unwrap();
    t = steps(&mut w, t, 4);
    assert!(hidden(&mut w, "награда: лук"));
    assert!(hidden(&mut w, "награда: сердце") && hidden(&mut w, "награда: монеты"));
    let hero = w.find("герой").unwrap();
    assert!(
        w.world_mut()
            .get::<crate::world::Player>(hero)
            .unwrap()
            .shot
            > 0.0,
        "лук стреляет"
    );
    // Шёл вниз — без мыши и без врагов выстрел летит вниз.
    w.set_input(InputFrame::new(&[Action::Down], &[]));
    t = steps(&mut w, t, 10);
    w.set_input(InputFrame::new(&[], &[Action::Attack]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 8);
    let (n, vel) = w
        .world_mut()
        .resource::<crate::world::shots::Shots>()
        .hero_shots();
    assert_eq!(n, 1, "одна стрела");
    let vel = vel.unwrap();
    assert!(vel[1] < -3.0 && vel[0].abs() < 1e-6, "вниз: {vel:?}");
    // Правый стик (Жн.14): стрела летит туда, куда он наклонён, — вверх-влево.
    t = steps(&mut w, t, 40);
    w.set_input(InputFrame::new(&[], &[Action::Attack]).with_stick([-0.7, 0.7]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 4);
    let (_, vel) = w
        .world_mut()
        .resource::<crate::world::shots::Shots>()
        .hero_shots();
    let vel = vel.unwrap();
    assert!(
        vel[0] < -2.0 && vel[1] > 2.0,
        "по стику вверх-влево: {vel:?}"
    );
    let _ = t;
}

/// Жн.12, Жн.14: «Тропа по щелчку». Щелчок за столом — герой обходит стол по пути и
/// доходит; дальше от зрителя он меньше. Щелчок по сундуку — подходит и открывает сам.
#[test]
fn showcase_click_hero_walks_around_the_table_and_opens_the_chest() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("tropa-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let click = |w: &mut SceneWorld, t: usize, at: [f64; 2]| {
        w.set_input(InputFrame::new(&[], &[Action::Attack]).with_aim(at, &[]));
        let t = steps(w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        t
    };
    let mut t = steps(&mut w, 0, 10);
    // Пробел зажат (Жн.5) — над «Местами» подписи; отпущен — нет.
    w.set_input(InputFrame::new(&[Action::Jump], &[]));
    t = steps(&mut w, t, 1);
    let spots: Vec<String> = w
        .snapshot()
        .game
        .spots
        .iter()
        .map(|s| s.text.clone())
        .collect();
    assert!(spots.iter().any(|s| s == "открыть сундук"), "{spots:?}");
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 1);
    assert!(w.snapshot().game.spots.is_empty());
    let start = w.player_body().unwrap().pos;
    // Правая кнопка над сундуком (Жн.5) — «смотреть»: описание, герой стоит.
    let chest = w.find("сундук").unwrap();
    let c = w
        .world_mut()
        .get::<crate::world::GlobalPlacement>(chest)
        .unwrap()
        .affine
        * reyvec_vector::Point::new(0.0, 0.0);
    w.set_input(InputFrame::new(&[], &[Action::Dash]).with_aim([c.x, c.y], &[]));
    t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]).with_aim([c.x, c.y], &[]));
    t = steps(&mut w, t, 20);
    assert_eq!(
        w.snapshot().game.hint.as_deref(),
        Some("Старый сундук, крышка в пыли")
    );
    // Курсор над местом (Жн.14) — окно покажет руку; мимо — нет.
    assert!(w.snapshot().game.cursor_on_spot);
    w.set_input(InputFrame::new(&[], &[]).with_aim([c.x + 1.5, c.y], &[]));
    t = steps(&mut w, t, 1);
    assert!(!w.snapshot().game.cursor_on_spot);
    let p = w.player_body().unwrap().pos;
    assert!(
        (p[0] - start[0]).abs() < 1e-3,
        "смотреть — не идти и не рывок"
    );
    w.set_input(InputFrame::new(&[], &[]));
    // За столом (стол — дыра в полу от −0,55 до 0,15 по x, от −0,62 до −0,46 по y).
    t = click(&mut w, t, [-0.2, -0.35]);
    let mut crossed = false;
    for _ in 0..400 {
        t = steps(&mut w, t, 1);
        let p = w.player_body().unwrap().pos;
        // Сквозь стол не шёл.
        let in_table = p[0] > -0.5 && p[0] < 0.1 && p[1] > -0.6 && p[1] < -0.48;
        crossed |= in_table;
    }
    let p = w.player_body().unwrap().pos;
    assert!(!crossed, "прошёл сквозь стол");
    assert!(
        (p[0] + 0.2).abs() < 0.05 && (p[1] + 0.35).abs() < 0.05,
        "дошёл: {p:?} (от {start:?})"
    );
    let hero = w.find("герой").unwrap();
    let scale = w.world_mut().get::<crate::Placement>(hero).unwrap().scale;
    assert!(scale < 1.0, "в глубине меньше: {scale}");
    // Кот пришёл за героем (Жн.13) и стоит рядом.
    let cat = w.find("кот").unwrap();
    let c = w.world_mut().get::<crate::Placement>(cat).unwrap().at;
    let d = (c[0] - p[0]).hypot(c[1] - p[1]);
    assert!(d < 0.4, "кот рядом: {c:?} и {p:?}");
    // Курсор над сундуком: подсказка, что сделает щелчок; мимо — подсказки нет.
    w.set_input(InputFrame::new(&[], &[]).with_aim([-1.0, -0.38], &[]));
    t = steps(&mut w, t, 1);
    let hint = w.snapshot().game.hint.clone().unwrap_or_default();
    assert!(
        hint.starts_with("Щелчок — ") && hint.contains("сундук"),
        "{hint:?}"
    );
    w.set_input(InputFrame::new(&[], &[]).with_aim([0.9, 0.9], &[]));
    t = steps(&mut w, t, 1);
    assert_eq!(w.snapshot().game.hint, None, "курсор не над местом");
    // Щелчок по сундуку: подошёл и открыл (сказал, что внутри).
    t = click(&mut w, t, [-1.0, -0.38]);
    steps(&mut w, t, 400);
    let chest = w.find("сундук").unwrap();
    let spot = w
        .world_mut()
        .get::<crate::world::signals::Spot>(chest)
        .unwrap();
    assert!(spot.said.contains("карта"), "{:?}", spot.said);
}

/// Жн.19: луч и зеркала витрины. Зеркало ребром — луч не доходит, ворота закрыты; три
/// поворота «Местом» — луч через верхнее зеркало и линзу падает на датчик, ворота
/// открыты; четвёртый — луч ушёл, закрыты.
#[test]
fn showcase_beam_reaches_the_sensor_after_three_turns() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-4.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let open = |w: &mut SceneWorld| {
        let e = w.find("ворота").unwrap();
        w.world_mut().get::<crate::Door>(e).unwrap().want
    };
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([-0.7, -0.64]);
    let mut t = steps(&mut w, 0, 30);
    assert!(!open(&mut w), "зеркало ребром: луча на датчике нет");
    for i in 0..4 {
        w.set_input(InputFrame::new(&[], &[Action::Grab]));
        t = steps(&mut w, t, 1);
        w.set_input(InputFrame::new(&[], &[]));
        t = steps(&mut w, t, 60);
        assert_eq!(open(&mut w), i == 2, "поворот {}", i + 1);
    }
    assert_eq!(w.puzzle_moves(), Some(4));
}

/// Жн.18: датчик света витрины. Лампа светит на датчик — ворота закрыты; ящик с тенью
/// у тумбы заслоняет датчик — ворота открываются, отодвинутый ящик (отмена хода) —
/// снова светло и закрыто. Огонёк датчика горит, пока светло.
#[test]
fn showcase_light_sensor_opens_the_gate_in_shadow() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-3.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let open = |w: &mut SceneWorld| {
        let e = w.find("ворота").unwrap();
        w.world_mut().get::<crate::Door>(e).unwrap().want
    };
    let shown = |w: &mut SceneWorld| {
        let e = w.find("огонёк").unwrap();
        w.world_mut().get::<crate::world::Hidden>(e).is_none()
    };
    let box_x = |w: &mut SceneWorld| {
        let e = w.find("ящик").unwrap();
        w.world_mut().get::<crate::Placement>(e).unwrap().at[0]
    };
    let mut t = steps(&mut w, 0, 20);
    assert!(
        !open(&mut w) && shown(&mut w),
        "датчику светло: ворота закрыты"
    );
    // Толкаем ящик вправо, пока он не упрётся в тумбу.
    for _ in 0..40 {
        w.set_input(InputFrame::new(&[Action::Right], &[]));
        t = steps(&mut w, t, 30);
        if box_x(&mut w) > 0.45 {
            break;
        }
    }
    w.set_input(InputFrame::new(&[], &[]));
    t = steps(&mut w, t, 60);
    assert!((box_x(&mut w) - 0.5).abs() < 1e-6, "{}", box_x(&mut w));
    assert!(open(&mut w), "ящик заслонил датчик: ворота открыты");
    assert!(!shown(&mut w), "огонёк погас");
    assert!(w.puzzle_moves().unwrap() >= 6);
    // Отменили ход: ящик на клетку левее — тень всё ещё на датчике; ещё раз — светло.
    w.undo(false);
    steps(&mut w, t, 5);
    w.undo(false);
    w.undo(false);
    steps(&mut w, t, 5);
    assert!(box_x(&mut w) < 0.0, "{}", box_x(&mut w));
    assert!(!open(&mut w) && shown(&mut w), "ящик ушёл — снова светло");
}

#[test]
fn showcase_workshop_is_solved_with_the_crates() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let at = |w: &mut SceneWorld, name: &str| {
        let e = w.find(name).unwrap();
        w.world_mut().get::<crate::Placement>(e).unwrap().at
    };
    let hold = |w: &mut SceneWorld, t: usize, keys: &[Action], n: usize| {
        w.set_input(InputFrame::new(keys, &[]));
        let t = steps(w, t, n);
        w.set_input(InputFrame::new(&[], &[]));
        t
    };
    let tap = |w: &mut SceneWorld, t: usize, key: Action, held: &[Action]| {
        w.set_input(InputFrame::new(held, &[key]));
        let t = steps(w, t, 1);
        w.set_input(InputFrame::new(held, &[]));
        t
    };
    let open = |w: &mut SceneWorld| {
        let e = w.find("ворота").unwrap();
        w.world_mut().get::<crate::Door>(e).unwrap().want
    };
    let t = steps(&mut w, 0, 20);
    // Без ящика: прыжок у уступа не достаёт.
    {
        let mut w2 = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
        let hero = w2.find("герой").unwrap();
        w2.world_mut()
            .get_mut::<crate::world::Player>(hero)
            .unwrap()
            .body = reyvec_game::Body::new([1.1, -0.64]);
        let t2 = steps(&mut w2, 0, 10);
        let t2 = tap(&mut w2, t2, Action::Jump, &[Action::Right]);
        hold(&mut w2, t2, &[Action::Jump, Action::Right], 90);
        let p = w2.player_body().unwrap().pos;
        assert!(p[1] < -0.5, "без ящика на уступ не попасть: {p:?}");
    }
    // Первый ящик — вправо до ямы.
    let mut t = t;
    for _ in 0..40 {
        t = hold(&mut w, t, &[Action::Right], 30);
        if at(&mut w, "ящик 1")[1] < -0.8 {
            break;
        }
    }
    let t = steps(&mut w, t, 60);
    let b1 = at(&mut w, "ящик 1");
    assert!(
        (b1[0] - 0.5).abs() < 1e-6 && (b1[1] + 0.93).abs() < 1e-6,
        "ящик 1 в яме: {b1:?}"
    );
    assert!(open(&mut w), "ящик на плите открыл ворота");
    // Рычаг: герой у ямы, клавиша «взять» — второй ящик падает.
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([0.05, -0.64]);
    let t = steps(&mut w, t, 10);
    let t = tap(&mut w, t, Action::Grab, &[]);
    let t = steps(&mut w, t, 120);
    let b2 = at(&mut w, "ящик 2");
    assert!(
        (b2[0] - 0.8).abs() < 1e-6 && (b2[1] + 0.63).abs() < 1e-6,
        "ящик 2 упал на пол: {b2:?}"
    );
    // Ящик 2 — вправо к уступу.
    let t = hold(&mut w, t, &[Action::Right], 60);
    let t = steps(&mut w, t, 30);
    let b2 = at(&mut w, "ящик 2");
    assert!((b2[0] - 1.1).abs() < 1e-6, "ящик 2 у уступа: {b2:?}");
    // На ящик и с него наверх.
    let hero = w.find("герой").unwrap();
    w.world_mut()
        .get_mut::<crate::world::Player>(hero)
        .unwrap()
        .body = reyvec_game::Body::new([1.1, -0.34]);
    let t = steps(&mut w, t, 20);
    let t = tap(&mut w, t, Action::Jump, &[Action::Right]);
    let t = hold(&mut w, t, &[Action::Jump, Action::Right], 30);
    hold(&mut w, t, &[Action::Right], 90);
    let p = w.player_body().unwrap().pos;
    assert!(p[1] > -0.2 && p[0] > 1.6, "герой на уступе: {p:?}");
}

/// Станция (Жн.9): отдых лечит, ставит место появления, открывает станцию и сохраняет
/// игру (событие контрольной точки); отошёл — `station.here` стёрт.
#[test]
fn station_heals_opens_and_saves() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("hody-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let hero = w.find("герой").unwrap();
    {
        let mut p = w.world_mut().get_mut::<crate::world::Player>(hero).unwrap();
        p.health.hp = 1;
        p.body = reyvec_game::Body::new([-1.0, -0.64]);
    }
    let t = steps(&mut w, 0, 10);
    assert!(
        !w.events()
            .iter()
            .any(|(_, e)| matches!(e, GameEvent::Checkpoint { .. }))
    );
    w.set_input(InputFrame::new(&[], &[Action::Grab]));
    let t = steps(&mut w, t, 1);
    w.set_input(InputFrame::new(&[], &[]));
    let t = steps(&mut w, t, 3);
    let p = w.world_mut().get::<crate::world::Player>(hero).unwrap();
    assert_eq!(p.health.hp, p.health.max);
    assert!((p.spawn[0] + 1.0).abs() < 0.05, "{:?}", p.spawn);
    let events = w.events();
    assert!(
        events
            .iter()
            .any(|(_, e)| matches!(e, GameEvent::Checkpoint { .. })),
        "{events:?}"
    );
    {
        let shared = w.progress();
        let m = reyvec_script::lock_progress(&shared);
        assert!(m.number(&crate::station_key("У входа")) > 0.0);
        assert_eq!(
            m.game.get(crate::STATION_HERE),
            Some(&reyvec_script::Value::Text("У входа".into()))
        );
    }
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    steps(&mut w, t, 60);
    let shared = w.progress();
    let m = reyvec_script::lock_progress(&shared);
    assert!(!m.game.contains_key(crate::STATION_HERE));
    assert!(
        m.number(&crate::station_key("У входа")) > 0.0,
        "станция остаётся открытой"
    );
}

/// Этаж по зерну (Жн.10): в комнате этажа дверь к соседу — выход, дверь без соседа
/// спрятана.
#[test]
fn floor_room_hides_doors_without_neighbours() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
    let floor = crate::floor::Floor::load(dir, "floors/hody.rfloor", Some(42)).unwrap();
    let piece = dir.join(&floor.rooms[0].piece);
    let text = floor.rewrite(0, &std::fs::read_to_string(&piece).unwrap());
    let file = SceneFile::parse_in(&text, piece.parent()).unwrap();
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    for (side, name) in crate::floor::SIDES.iter().enumerate() {
        let e = w.find(name).unwrap();
        let open = floor.rooms[0].next[side].is_some();
        let world = w.world_mut();
        assert_eq!(
            world.get::<crate::world::signals::Exit>(e).is_some(),
            open,
            "{name}"
        );
        assert_eq!(world.get::<crate::Hidden>(e).is_some(), !open, "{name}");
    }
}

/// Жн.7: с зажатой «взять» герой тянет ящик за собой клетками; без неё — уходит один.
#[test]
fn hero_pulls_a_block_by_cells_while_grab_is_held() {
    use reyvec_game::{Action, InputFrame};
    let text = minimal(
        r##"nodes: [
    (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
    (name: "ящик", at: (-0.25, -0.65), block: (),
        solids: [(at: (0.0, 0.0), size: (0.3, 0.3))],
        shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.3), color: "#a0703c")]),
    (name: "герой", at: (-0.04, -0.7), player: (size: (0.1, 0.2)),
        shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
]"##,
    );
    let mut w = world(&text);
    let x = |w: &mut SceneWorld| {
        let e = w.find("ящик").unwrap();
        w.world_mut().get::<crate::Placement>(e).unwrap().at[0]
    };
    let t = steps(&mut w, 0, 20);
    let x0 = x(&mut w);
    // «Взять» зажата, идём вправо — от ящика: он едет следом.
    w.set_input(InputFrame::new(&[Action::Grab, Action::Right], &[]));
    let t = steps(&mut w, t, 60);
    w.set_input(InputFrame::new(&[], &[]));
    let t = steps(&mut w, t, 30);
    let x1 = x(&mut w);
    let moved = x1 - x0;
    assert!(moved > 0.55, "ящик тянется: {x0} → {x1}");
    assert!(
        ((moved / 0.3).round() * 0.3 - moved).abs() < 1e-6,
        "клетками: {moved}"
    );
    let hero = w.player_body().unwrap().pos[0];
    assert!(hero > x1, "герой впереди ящика: {hero} и {x1}");
    // Без «взять» герой уходит, ящик стоит.
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    let t = steps(&mut w, t, 40);
    w.set_input(InputFrame::new(&[], &[]));
    steps(&mut w, t, 20);
    assert_eq!(x(&mut w), x1, "без «взять» ящик не едет");
}

/// Задачка (Жн.11): толчок ящика — ход; отмена возвращает ящик и счёт.
#[test]
fn puzzle_counts_moves_and_undoes_them() {
    use reyvec_game::{Action, InputFrame};
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("masterskaya-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    let p = file.puzzle.as_ref().unwrap();
    assert_eq!(p.stars(12, 0.0), 3);
    assert_eq!(p.stars(18, 0.0), 2);
    assert_eq!(p.stars(19, 0.0), 1);
    // Время (45 с на три звезды): медленное решение теряет звёзды и при малых ходах.
    assert_eq!(p.time, 45.0);
    assert_eq!(p.stars(12, 45.0), 3);
    assert_eq!(p.stars(12, 60.0), 2);
    assert_eq!(p.stars(12, 70.0), 1);
    assert_eq!(p.stars(18, 10.0), 2, "меньшее из двух");
    let mut w = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new()).unwrap();
    let at = |w: &mut SceneWorld| {
        let e = w.find("ящик 1").unwrap();
        w.world_mut().get::<crate::Placement>(e).unwrap().at
    };
    let start = at(&mut w);
    let mut t = steps(&mut w, 0, 20);
    assert_eq!(w.puzzle_moves(), Some(0));
    w.set_input(InputFrame::new(&[Action::Right], &[]));
    while at(&mut w)[0] < start[0] + 0.5 && t < 2000 {
        t = steps(&mut w, t, 1);
    }
    w.set_input(InputFrame::new(&[], &[]));
    let t = steps(&mut w, t, 30);
    let moves = w.puzzle_moves().unwrap();
    assert!(moves >= 2, "{moves}");
    let moved = at(&mut w);
    {
        let shared = w.progress();
        let m = reyvec_script::lock_progress(&shared);
        assert_eq!(m.number(crate::PUZZLE_MOVES) as usize, moves);
    }
    assert!(w.undo(false));
    let back = at(&mut w);
    assert!(
        (back[0] - (moved[0] - 0.3)).abs() < 1e-6,
        "{back:?} {moved:?}"
    );
    assert_eq!(w.puzzle_moves(), Some(moves - 1));
    assert!(w.undo(true));
    assert!(!w.undo(false));
    assert_eq!(at(&mut w), start);
    steps(&mut w, t, 10);
    assert_eq!(at(&mut w), start, "мир после отмен стоит");
    let shared = w.progress();
    let m = reyvec_script::lock_progress(&shared);
    assert_eq!(m.number(crate::PUZZLE_MOVES), 0.0);
}

/// Эффект из библиотеки (Эф.3б): едет и качается вместе с предметом, прячется вместе с
/// ним; эффект сцены стоит сам. Порядок — по глубине.
#[test]
fn effects_follow_their_node_and_hide_with_it() {
    let dir = std::env::temp_dir().join(format!("reyvec-fx2d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let fx = dir.join("ogon.slang");
    std::fs::write(
        &fx,
        "// @param height \"Высота\" 0..3 = 1\nfloat4 effect(float2 uv, float2 size, float time) { return 1; }",
    )
    .unwrap();
    let fx = fx.display().to_string().replace('\\', "/");
    let text = minimal(&format!(
        r##"effects: [(fx: "{fx}", at: (2.0, 0.0), size: (1.0, 1.0))],
        nodes: [(name: "фонарь", at: (0.0, 1.0), depth: 2, swing: (angle: 30, period: 4.0),
            effects: [(fx: "{fx}", at: (0.0, -0.5), size: (0.2, 0.4), args: {{"height": 1.5}},
                glow: 2.0)])]"##
    ));
    let mut w = world(&text);
    w.update_at(0.0);
    let s = w.snapshot();
    assert_eq!(s.effects.len(), 2);
    // Эффект сцены на глубине 0 — первым, эффект фонаря на глубине 2 — поверх.
    assert_eq!(s.effects[0].center, [2.0, 0.0]);
    let e = &s.effects[1];
    assert!((e.center[1] - 0.5).abs() < 1e-6, "{:?}", e.center);
    assert_eq!(e.right, [0.1, 0.0]);
    assert_eq!(e.up, [0.0, 0.2]);
    assert_eq!(e.file.glow, 2.0);
    // Шапка уже разобрана: «height» из записи лёг поверх значения по умолчанию (Ар.5б).
    assert_eq!(e.file.look.numbers[0], 1.5);
    assert_eq!(s.effects[0].file.look.numbers[0], 1.0);
    assert!(e.file.look.prelude.contains("#define height"));
    // Через секунду фонарь отклонился на 30°: эффект ушёл вправо и наклонился.
    w.update_at(1.0);
    let e = &w.snapshot().effects[1];
    assert!((e.center[0] - 0.25).abs() < 1e-5, "{:?}", e.center);
    let tilt = e.up[0].atan2(e.up[1]).to_degrees();
    assert!((tilt + 30.0).abs() < 1e-3, "{tilt}");
    // Спрятанный фонарь — без эффекта.
    let hidden = text.replace("depth: 2,", r#"depth: 2, props: {"hidden": true},"#);
    let mut w = world(&hidden);
    w.update_at(0.0);
    assert_eq!(w.snapshot().effects.len(), 1);
    // Нет файла — понятная ошибка.
    let file = SceneFile::parse(&minimal(
        r##"nodes: [(name: "костёр", effects: [(fx: "нет.slang")])]"##,
    ))
    .unwrap();
    let e = SceneWorld::new(&file, &mut library(), &mut ShapeCache::new())
        .err()
        .expect("нет файла эффекта")
        .to_string();
    assert!(e.contains("костёр") && e.contains("эффект 1"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Редактор на паузе отдаёт новый текст сцены (ящик сдвинули): снимок логики сразу
/// показывает ящик на новом месте, без шага мира.
#[test]
fn paused_logic_shows_moved_box_after_replace() {
    let scene = |x: f32| {
        minimal(&format!(
            r##"nodes: [
                (name: "герой", at: (-0.6, -0.2), player: (size: (0.14, 0.28), speed: 1.6, jump: 0.6, jump_time: 0.36),
                    shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.2), color: "#3b5f8a")]),
                (name: "пол", at: (0.0, -0.45), shapes: [Rect(at: (0.0, 0.0), size: (4.0, 0.1), color: "#4a4e58", solid: true)]),
                (name: "ящик", at: ({x}, -0.32), shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.16), color: "#a06030", solid: true)]),
            ]"##
        ))
    };
    let logic = SceneLogic::start(world(&scene(-1.2)), 0.0);
    logic.set_paused(true);
    std::thread::sleep(Duration::from_millis(100));
    let shot = |x: f32| {
        let mut w = world(&scene(x));
        w.update_at(0.0);
        w.snapshot()
    };
    let moved = shot(-0.5);
    assert_ne!(moved.items, shot(-1.2).items);
    logic.switch(world(&scene(-0.5)), "");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let got = logic.frame(Instant::now());
        if got.items == moved.items {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "снимок на паузе не показал сдвинутый ящик"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
