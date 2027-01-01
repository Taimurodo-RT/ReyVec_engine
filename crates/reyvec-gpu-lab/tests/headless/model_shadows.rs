//! Тени моделей из файлов: картами (Тр.1) и по треугольникам через RT-ядра (Тр.1б).

use super::*;

/// Тени моделей картами (Тр.1): сцена только из моделей файлов и пола рисуется с
/// тенями лучами по кирпичам, картами по треугольникам и совсем без теней моделей.
/// Карты бросают ту же тень (отличие от лучей намного меньше, чем «без теней»), и
/// карты в кадре правда есть.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn model_shadow_maps_match_ray_shadows() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    // Без шара SDF: формы в картах не видны, и с ними карты не включаются.
    let file: String = include_str!("../../../../scenes/3d/models.rspace")
        .lines()
        .filter(|l| !l.contains("shape: Sphere"))
        .collect::<Vec<_>>()
        .join("\n");
    let scene = |text: String| HeadlessScene {
        width: 320,
        height: 240,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let rays = render_headless(&options, &scene(file.clone())).expect("кадр");
    MODEL_SHADOW_MAPS.set(true);
    let maps = render_headless(&options, &scene(file.clone()));
    MODEL_SHADOW_MAPS.set(false);
    let maps = maps.expect("кадр");
    let none = render_headless(
        &options,
        &scene(file.replace("mesh: ", "shadow: false, mesh: ")),
    )
    .expect("кадр");
    // Проходы видны, если видеокарта умеет замерять время (lavapipe умеет).
    let passes = |f: &HeadlessImage| {
        f.gpu_timings
            .as_ref()
            .map(|t| t.passes.iter().any(|p| p.name == "карты теней ламп"))
    };
    assert_ne!(passes(&rays), Some(true), "без флага карт нет");
    assert_ne!(passes(&maps), Some(false), "с флагом карты рисуются");
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
            .count()
    };
    let maps_vs_rays = differ(&maps.image.rgba, &rays.image.rgba);
    let none_vs_rays = differ(&none.image.rgba, &rays.image.rgba);
    eprintln!(
        "пикселей отличается: карты от лучей {maps_vs_rays}, без теней от лучей \
         {none_vs_rays}"
    );
    assert!(none_vs_rays > 1000, "тени моделей в кадре: {none_vs_rays}");
    assert!(
        maps_vs_rays * 3 < none_vs_rays,
        "карты бросают ту же тень: {maps_vs_rays} из {none_vs_rays}"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Тени моделей через RT-ядра (Тр.1б): та же сцена из моделей файлов, шара SDF и пола
/// с тенями лучами по кирпичам, по треугольникам через RT-ядра, картами и без теней
/// моделей. Треугольники бросают ту же тень, что карты (обе — по треугольникам), дерево
/// строится в кадре, и шар SDF свою тень не теряет.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn model_rt_shadows_match_maps() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let file = include_str!("../../../../scenes/3d/models.rspace").to_owned();
    // Карты — без шара SDF: с формами они не включаются.
    let no_sphere: String = file
        .lines()
        .filter(|l| !l.contains("shape: Sphere"))
        .collect::<Vec<_>>()
        .join("\n");
    let scene = |text: String| HeadlessScene {
        width: 320,
        height: 240,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let render = |text: &str, maps: bool, rt: bool| {
        MODEL_SHADOW_MAPS.set(maps);
        MODEL_RT_SHADOWS.set(rt);
        let frame = render_headless(&options, &scene(text.to_owned()));
        MODEL_SHADOW_MAPS.set(false);
        MODEL_RT_SHADOWS.set(false);
        frame.expect("кадр")
    };
    let rays = render(&no_sphere, false, false);
    let rt = render(&no_sphere, false, true);
    let maps = render(&no_sphere, true, false);
    let none = render(
        &no_sphere.replace("mesh: ", "shadow: false, mesh: "),
        false,
        false,
    );
    let sphere_rays = render(&file, false, false);
    let sphere_rt = render(&file, false, true);
    // «Треугольники» 3D: шар — сеткой, у солнца карты (16 и 80 м), и внутри них свет решает
    // карта. Модели в неё не попали — тень им дают ядра и там.
    TRIANGLES.set(true);
    let tri_rt = render(&file, false, true);
    TRIANGLES.set(false);
    let passes = |f: &HeadlessImage| {
        f.gpu_timings
            .as_ref()
            .map(|t| t.passes.iter().any(|p| p.name == "модели RT"))
    };
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
            .count()
    };
    if let Ok(dir) = std::env::var("REYVEC_DUMP") {
        for (name, f) in [("rays", &rays), ("rt", &rt), ("maps", &maps)] {
            std::fs::write(format!("{dir}/models-{name}.rgba"), &f.image.rgba).ok();
        }
    }
    let rt_vs_maps = differ(&rt.image.rgba, &maps.image.rgba);
    let rt_vs_rays = differ(&rt.image.rgba, &rays.image.rgba);
    let none_vs_rays = differ(&none.image.rgba, &rays.image.rgba);
    let sphere = differ(&sphere_rt.image.rgba, &sphere_rays.image.rgba);
    let triangles = differ(&tri_rt.image.rgba, &sphere_rt.image.rgba);
    eprintln!(
        "пикселей отличается: ядра от карт {rt_vs_maps}, ядра от лучей {rt_vs_rays}, \
         без теней от лучей {none_vs_rays}; с шаром ядра от лучей {sphere}, \
         «треугольники» от лучей с ядрами {triangles}"
    );
    assert_ne!(passes(&rays), Some(true), "без флага дерева нет");
    // lavapipe умеет и ray query, и замер времени проходов.
    assert_ne!(passes(&rt), Some(false), "с флагом дерево строится");
    assert!(none_vs_rays > 1000, "тени моделей в кадре: {none_vs_rays}");
    // У замкнутых моделей этой сцены кирпичи дают ту же тень, что треугольники: ядра
    // ближе к лучам, чем к картам (у карт своё размытие и сдвиг).
    assert!(
        rt_vs_rays * 3 < none_vs_rays,
        "ядра бросают ту же тень, что лучи: {rt_vs_rays} из {none_vs_rays}"
    );
    assert!(
        rt_vs_maps < none_vs_rays,
        "и почти ту же, что карты: {rt_vs_maps} из {none_vs_rays}"
    );
    // Шар SDF бросает тень лучами и с деревом: отличие — только тени моделей.
    assert!(
        sphere < none_vs_rays + rt_vs_rays,
        "с шаром: {sphere}, без теней {none_vs_rays}"
    );
    assert!(
        triangles * 3 < none_vs_rays,
        "«треугольники»: тени моделей внутри карт солнца пропали? {triangles}"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Листья с вырезом по прозрачности (Мк.1) через RT-ядра (Тр.1б): тень куста из листов-
/// картинок — с дырами, как у карт теней, а не сплошные прямоугольники листов. Стекло из
/// сцены убрано: у лучей и карт под «бокалом» своя тень, а ядра стекло пропускают.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn model_rt_shadows_cut_leaves() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let glass = r#"(name: "стекло", at: (0.0, 0.0, 0.0), mesh: Model(file: "models/glass.glb")),"#;
    let file = include_str!("../../../../scenes/3d/foliage.rspace");
    assert!(file.contains(glass), "в foliage.rspace нет стекла");
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(file.replace(glass, "").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let render = |maps: bool, rt: bool| {
        MODEL_SHADOW_MAPS.set(maps);
        MODEL_RT_SHADOWS.set(rt);
        let frame = render_headless(&options, &scene);
        MODEL_SHADOW_MAPS.set(false);
        MODEL_RT_SHADOWS.set(false);
        frame.expect("кадр")
    };
    let maps = render(true, false);
    let rt = render(false, true);
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
            .count()
    };
    if let Ok(dir) = std::env::var("REYVEC_DUMP") {
        for (name, f) in [("maps", &maps), ("rt", &rt)] {
            std::fs::write(format!("{dir}/leaves-{name}.rgba"), &f.image.rgba).ok();
        }
    }
    let rt_vs_maps = differ(&rt.image.rgba, &maps.image.rgba);
    eprintln!("пикселей отличается: ядра от карт {rt_vs_maps}");
    // Листы целиком (без проверки выреза) — 1894 точки, с вырезом — 825 (lavapipe).
    assert!(
        rt_vs_maps < 1300,
        "ядра далеко от карт: {rt_vs_maps} — вырез не работает?"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}
