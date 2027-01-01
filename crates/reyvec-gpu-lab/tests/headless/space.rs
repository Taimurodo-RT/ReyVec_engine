//! Сцены «3D»: поле, модели, кусочки, отражения, эталон.

use super::*;

/// Поле, посчитанное видеокартой (7.10б), совпадает с моделью на процессоре
/// (`reyvec_sdf::field3d`) в случайных точках всех слоёв.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn baked_field_matches_cpu_model() {
    use reyvec_sdf::field3d::{BRICK, FIELD_LEVELS, band, level_step, round_half, solid_distance};
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let time = 2.0;
    let scene = HeadlessScene {
        width: 160,
        height: 90,
        time,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let errors = validation_error_count();
    let img = render_headless(&options, &scene).expect("кадр без окна");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    let field = img.field.expect("поле считалось");
    let space = reyvec_space::SpaceScene::parse(reyvec_space::space_file::EXAMPLE).unwrap();
    let frame = space.frame(time);
    let programs = reyvec_gpu::for_lab::field_programs(&frame, &space.materials);
    let size = field.window.size;
    let mut seed = 99u32;
    let mut rnd = |n: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % n as u32) as i32
    };
    let mut near_surface = 0;
    for _ in 0..40000 {
        let level = rnd(FIELD_LEVELS as i32) as usize;
        let w = field.window.corners[level] + glam::IVec3::new(rnd(size), rnd(size), rnd(size));
        let step = level_step(level);
        let b = band(level);
        let cpu = round_half(solid_distance(&programs, w.as_vec3() * step, b).clamp(-b, b));
        let gpu = field.value(level, w);
        assert!(
            (cpu - gpu).abs() <= 1e-3 + cpu.abs() / 1024.0,
            "слой {level}, точка {w}: процессор {cpu}, видеокарта {gpu}"
        );
        if cpu.abs() < b {
            near_surface += 1;
        }
    }
    assert!(near_surface > 200, "точек у поверхностей: {near_surface}");
    assert_eq!(size % BRICK, 0);
}

/// Пересчёт кубиков поля на видеокарте у модели IsoClay из сгустков (С.0г, деревце
/// из 310 правок деталями) совпадает с процессором — тот же проход, которым замер
/// стенда меряет «мкс на кубик».
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn baked_field_matches_cpu_on_bench_model() {
    use reyvec_sdf::field3d::{FIELD_LEVELS, band, level_step, round_half, solid_distance};
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let text = r#"(format: "reyvec-space", version: 1,
        camera: Some((eye: (1.6, 1.4, 1.8), look_at: (0.0, 1.0, 0.0))),
        materials: [(name: "м", color: (0.5, 0.5, 0.5))],
        objects: [(name: "растение", material: "м", shape: Use(model: "bench/растение"))])"#;
    let dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
    let scene = HeadlessScene {
        width: 160,
        height: 90,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            space_dir: Some(dir.clone()),
            ..Default::default()
        },
    };
    let errors = validation_error_count();
    let img = render_headless(&options, &scene).expect("кадр без окна");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    let field = img.field.expect("поле считалось");
    let space = reyvec_space::SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let frame = space.frame(0.0);
    let programs = reyvec_gpu::for_lab::field_programs(&frame, &space.materials);
    assert!(
        programs.len() > 8,
        "деревце делится на детали: {}",
        programs.len()
    );
    let size = field.window.size;
    let mut seed = 7u32;
    let mut rnd = |n: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % n as u32) as i32
    };
    let mut near_surface = 0;
    for _ in 0..40000 {
        let level = rnd(2) as usize % FIELD_LEVELS;
        let w = field.window.corners[level] + glam::IVec3::new(rnd(size), rnd(size), rnd(size));
        let step = level_step(level);
        let b = band(level);
        let cpu = round_half(solid_distance(&programs, w.as_vec3() * step, b).clamp(-b, b));
        let gpu = field.value(level, w);
        assert!(
            (cpu - gpu).abs() <= 1e-3 + cpu.abs() / 1024.0,
            "слой {level}, точка {w}: процессор {cpu}, видеокарта {gpu}"
        );
        if cpu.abs() < b {
            near_surface += 1;
        }
    }
    assert!(near_surface > 200, "точек у поверхности: {near_surface}");
}

/// Кадр «3D» сразу после кадра 2D с новыми фигурами (редактор: уровень 3D после сцены
/// 2D и обратно) не повторяет загрузку фигур прошлого кадра: её временный буфер уже
/// может быть удалён, и на RTX 5080 это роняло видеокарту (ERROR_DEVICE_LOST). Кадр
/// 2D здесь — сцена «поток»: в ней новые фигуры появляются каждый кадр.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn space_frame_after_2d_frame_does_not_repeat_uploads() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let scene = HeadlessScene {
        width: 160,
        height: 90,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::Off,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let errors = validation_error_count();
    WARM_SCENE.set(Some(DemoScene::Stream));
    let img = render_headless(&options, &scene);
    WARM_SCENE.set(None);
    img.expect("кадр без окна");
    assert!(!UPLOADS.get(), "кадр «3D» повторил загрузку фигур кадра 2D");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
}

/// Замер краёв по частям (8.1): каждый вариант рисуется без ошибок Vulkan и меняет
/// только края — остальная картинка та же, что «как обычно».
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn edge_probes_change_only_edges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let base = render_headless(&options, &hollow_side()).expect("кадр");
    let edges = base
        .space_stats
        .as_ref()
        .and_then(|s| s.edge_pixels)
        .unwrap_or(0);
    assert!(edges > 0, "в кадре есть края");
    for probe in reyvec_gpu::EdgeProbe::ALL {
        EDGE_PROBE.set(probe);
        let frame = render_headless(&options, &hollow_side());
        EDGE_PROBE.set(reyvec_gpu::EdgeProbe::Off);
        let frame = frame.expect("кадр с замером краёв");
        let (changed, _, _) = image_diff(&base.image, &frame.image);
        eprintln!(
            "{}: отличаются {changed} пикселей, краёв {edges}",
            probe.title()
        );
        assert!(
            changed as u64 <= u64::from(edges),
            "{}: отличаются {changed} пикселей, а краёв только {edges}",
            probe.title()
        );
        if probe == reyvec_gpu::EdgeProbe::Off {
            assert_eq!(changed, 0, "«как обычно» не меняет кадр");
        }
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Складки без доп. лучей (8.2) рисуют края почти так же, как доп. лучи с шагами по
/// сцене: отличаются только пиксели краёв, и ненамного.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn crease_edges_match_marched_edges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let room = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::File,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::Triangles,
        zoom: false,
        files: reyvec_gpu::UserFiles::default(),
    };
    let level = |render| HeadlessPlay {
        start: Some([-0.6, -0.5]),
        level: Some(render),
        ..Default::default()
    };
    let cases: Vec<(&str, HeadlessScene, Option<HeadlessPlay>)> = vec![
        ("3D", hollow_side(), None),
        (
            "2.5D, поле",
            room.clone(),
            Some(level(reyvec_gpu::LevelRender::Field)),
        ),
        (
            "2.5D, треугольники",
            room,
            Some(level(reyvec_gpu::LevelRender::Triangles)),
        ),
    ];
    for (name, scene, play) in &cases {
        EDGE_CREASES.set(false);
        let marched = render_headless_play(&options, scene, play.as_ref());
        EDGE_CREASES.set(true);
        let marched = marched.expect("кадр без складок");
        let creases = render_headless_play(&options, scene, play.as_ref()).expect("кадр");
        let edges = creases
            .space_stats
            .as_ref()
            .and_then(|s| s.edge_pixels)
            .unwrap_or(0);
        let (changed, worst, mean) = image_diff(&marched.image, &creases.image);
        eprintln!(
            "{name}: краёв {edges}, отличаются {changed} пикселей, \
             наибольшая разница {worst}, средняя {mean:.4}"
        );
        assert!(edges > 0, "{name}: в кадре есть края");
        assert!(
            changed as u64 <= u64::from(edges),
            "{name}: отличаются {changed} пикселей, а краёв только {edges}"
        );
        assert!(mean < 0.5, "{name}: средняя разница {mean:.4}");
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Текстура цвета модели (8.14б2): ящик `models/crate.glb` рисуется с картинкой досок
/// — коричневый, с тёмной рамкой и светлыми досками, а не ровно-белый, как тот же ящик
/// с белым материалом сцены. Так в обычном кадре (образцы MSAA, края), без образцов
/// и при уменьшенном разрешении 3D (освещение своим проходом).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn model_texture_colors_crate() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let text = |material: &str| {
        format!(
            r#"(
format: "reyvec-space",
version: 1,
camera: Some((eye: (1.3, 1.1, 1.6), look_at: (0.0, 0.35, 0.0))),
materials: [
    (name: "пол", color: (0.18, 0.19, 0.21), grid: true),
    (name: "белый", color: (1.0, 1.0, 1.0)),
],
lamps: [(at: (1.5, 2.5, 2.0), color: (1.0, 1.0, 1.0), power: 6.0, range: 8.0)],
objects: [(name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0))],
meshes: [(name: "ящик", {material} mesh: Model(file: "models/crate.glb"))],
)"#
        )
    };
    let scene = |material: &str| HeadlessScene {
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
            space: Some(text(material).into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    for (name, scale, no_ms) in [
        ("обычно", reyvec_gpu::SpaceScale::Full, false),
        ("без образцов MSAA", reyvec_gpu::SpaceScale::Full, true),
        ("разрешение 3D 50 %", reyvec_gpu::SpaceScale::Half, false),
    ] {
        SPACE_SCALE.set(scale);
        NO_MESH_MSAA.set(no_ms);
        let textured = render_headless(&options, &scene(""));
        let white = render_headless(&options, &scene("material: \"белый\","));
        SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
        NO_MESH_MSAA.set(false);
        let (textured, white) = (textured.expect("кадр"), white.expect("кадр"));
        let (a, b) = (&textured.image.rgba, &white.image.rgba);
        // Пиксели ящика — где кадры расходятся.
        let mut sum = [0.0f64; 3];
        let mut lum = Vec::new();
        for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
            if pa[..3]
                .iter()
                .zip(&pb[..3])
                .any(|(x, y)| x.abs_diff(*y) > 8)
            {
                for k in 0..3 {
                    sum[k] += f64::from(pa[k]);
                }
                lum.push(f64::from(pa[0]) * 0.3 + f64::from(pa[1]) * 0.6 + f64::from(pa[2]) * 0.1);
            }
        }
        let n = lum.len().max(1) as f64;
        let mean = sum.map(|v| v / n);
        let avg = lum.iter().sum::<f64>() / n;
        let spread = (lum.iter().map(|l| (l - avg) * (l - avg)).sum::<f64>() / n).sqrt();
        eprintln!(
            "{name}: пикселей ящика {}, средний цвет {mean:.0?}, разброс яркости {spread:.1}",
            lum.len()
        );
        assert!(lum.len() > 3000, "{name}: ящик в кадре");
        // Доски коричневые: красного заметно больше синего.
        assert!(mean[0] > mean[2] * 1.4, "{name}: цвет {mean:?}");
        // Рамка темнее досок: текстура, а не ровный цвет.
        assert!(spread > 12.0, "{name}: разброс {spread}");
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Сцена «большой мир» (8.9–8.11): город 400 м помещается в пределы шейдера, кадр
/// рисуется без ошибок Vulkan, а сдвиг камеры на 2 см почти не меняет далёкое
/// (нет мерцания тонких вещей вдали).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn world_scene_is_steady() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let text = include_str!("../../../../scenes/3d/world.rspace");
    let shot = |text: &str| {
        let scene = HeadlessScene {
            width: 640,
            height: 360,
            time: 1.0,
            shader_error: false,
            scene: DemoScene::Space,
            msaa: Msaa::X4,
            perceptual_edges: false,
            fill: reyvec_gpu::FillMode::default(),
            zoom: false,
            files: reyvec_gpu::UserFiles {
                space: Some(text.into()),
                ..Default::default()
            },
        };
        render_headless(&options, &scene).expect("кадр")
    };
    let frame = shot(text);
    let eye = "eye: (-30.0, 38.0,";
    assert!(text.contains(eye), "камера сцены на своём месте");
    let moved = shot(&text.replace(eye, "eye: (-29.98, 38.0,"));
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
    eprintln!(
        "мир: в кадре объектов {}, слов {}, {:?}, движется {}, процессор {:.2} + {:.2} мс, краёв {:?}",
        stats.objects,
        stats.words,
        stats.frame,
        stats.moving,
        stats.build_ms,
        stats.pack_ms,
        stats.edge_pixels
    );
    if let Some(t) = &frame.gpu_timings {
        eprintln!("мир: {}", t.describe());
    }
    // Сколько работы у лучей (события, на любой видеокарте те же).
    SPACE_COUNTERS.set(true);
    let counted = shot(text);
    SPACE_COUNTERS.set(false);
    let rays = counted.space_stats.expect("счётчики").rays.expect("лучи");
    for (c, name) in rays.iter().zip(reyvec_gpu::RAY_PASS_NAMES) {
        eprintln!(
            "мир, {name}: шагов {}, расчётов сцены {}, предметов {}, форм {}, примитивов {}",
            c.steps, c.scene, c.objects, c.forms, c.prims
        );
    }
    if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
        let _ = std::fs::write(format!("{dir}/world.rgba"), &frame.image.rgba);
        let _ = std::fs::write(format!("{dir}/world-moved.rgba"), &moved.image.rgba);
    }
    assert_eq!(stats.dropped, 0);
    assert!(stats.overflow.is_none());
    let pixels = (frame.image.width * frame.image.height) as usize;
    let jumps = frame
        .image
        .rgba
        .chunks_exact(4)
        .zip(moved.image.rgba.chunks_exact(4))
        .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 48))
        .count();
    eprintln!("мир: при сдвиге камеры на 2 см скачут {jumps} пикселей из {pixels}");
    // Сейчас скачет 0,07 % (головки фонарей мельче пикселя); при 1920×1080 — 0,06 %.
    assert!(
        jumps * 500 <= pixels,
        "даль мерцает: {jumps} пикселей из {pixels}"
    );
}

/// Сцена «выставка» (итог этапа 8): всё, что умеет быстрый режим 3D, в одном кадре —
/// формы SDF, модели форм, модели glTF с текстурой, зеркало, глянец, свечение, солнце
/// и лампы. Кадр рисуется без ошибок Vulkan и не пуст.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn showroom_scene_renders() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 640,
        height: 360,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/showroom.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    GLOW.set(true);
    let frame = render_headless(&options, &scene);
    GLOW.set(false);
    let frame = frame.expect("кадр");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
    eprintln!(
        "выставка: в кадре объектов {}, {:?}, процессор {:.2} + {:.2} мс",
        stats.objects, stats.frame, stats.build_ms, stats.pack_ms
    );
    if let Some(t) = &frame.gpu_timings {
        eprintln!("выставка: {}", t.describe());
    }
    if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
        let _ = std::fs::write(format!("{dir}/showroom.rgba"), &frame.image.rgba);
    }
    assert_eq!(stats.dropped, 0);
    assert!(stats.overflow.is_none());
    assert_eq!(stats.frame.proxies, 3, "у трёх моделей glTF свои тени");
    let mut colors: Vec<[u8; 3]> = frame
        .image
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0] / 32, p[1] / 32, p[2] / 32])
        .collect();
    colors.sort_unstable();
    colors.dedup();
    assert!(colors.len() > 40, "цветов {}", colors.len());
}

/// Холмы (10.14): земля картой высот лучом по пирамиде максимумов. Кадр без ошибок
/// Vulkan; низ кадра — земля, верх — небо; по склонам разные материалы и тени холмов.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn hills_terrain_renders() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 180,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/hills.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let frame = render_headless(&options, &scene).expect("кадр");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    let stats = frame.space_stats.as_ref().expect("числа сцены 3D");
    assert!(stats.overflow.is_none());
    if let Some(t) = &frame.gpu_timings {
        eprintln!("холмы: {}", t.describe());
    }
    let (w, h) = (frame.image.width as usize, frame.image.height as usize);
    let px = |x: usize, y: usize| {
        let k = 4 * (y * w + x);
        [
            frame.image.rgba[k],
            frame.image.rgba[k + 1],
            frame.image.rgba[k + 2],
        ]
    };
    let sky = px(w / 2, 2);
    let differs = |c: [u8; 3]| (0..3).map(|i| c[i].abs_diff(sky[i]) as u32).sum::<u32>() > 24;
    // Нижняя треть — земля (не цвет неба), верхний край — небо.
    let ground = (2 * h / 3..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| differs(px(x, y)))
        .count();
    let bottom = (h - 2 * h / 3) * w;
    assert!(ground * 10 > bottom * 9, "земли внизу {ground} из {bottom}");
    assert!((0..w).all(|x| !differs(px(x, 0))), "вверху не небо");
    let mut colors: Vec<[u8; 3]> = (h / 3..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| px(x, y).map(|c| c / 16))
        .collect();
    colors.sort_unstable();
    colors.dedup();
    assert!(colors.len() > 30, "цветов земли {}", colors.len());
}

/// Сцена завода (8.7): больше 1000 объектов, те, что в кадре, помещаются в предел шейдера
/// и буфер, кадр рисуется без ошибок проверки Vulkan. Время здесь не меряется
/// (программная видеокарта) — его меряем на ПК.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn factory_scene_fits() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 180,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/factory.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let frame = render_headless(&options, &scene).expect("кадр");
    let stats = frame.space_stats.expect("числа сцены 3D");
    eprintln!(
        "завод: в кадре объектов {}, слов {}, {:?}, движется {}, процессор {:.2} + {:.2} мс",
        stats.objects, stats.words, stats.frame, stats.moving, stats.build_ms, stats.pack_ms
    );
    assert!(stats.objects > 500, "объектов в кадре {}", stats.objects);
    assert_eq!(stats.dropped, 0);
    assert!(stats.overflow.is_none());
    assert_eq!(stats.frame.proxies, 96);
    // Не пустой кадр: пол, станки и ящики дают разные цвета.
    let mut colors: Vec<[u8; 3]> = frame
        .image
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0] / 32, p[1] / 32, p[2] / 32])
        .collect();
    colors.sort_unstable();
    colors.dedup();
    assert!(colors.len() > 20, "цветов {}", colors.len());
    // Сетка по шарам (как до 8.8а) даёт ту же картинку: сетка меняет только то,
    // сколько объектов перебирает шаг луча, и чуть — длину шагов в пустоте.
    SPHERE_GRID.set(true);
    let spheres = render_headless(&options, &scene);
    SPHERE_GRID.set(false);
    let spheres = spheres.expect("кадр");
    for (how, f) in [("коробки", &frame), ("шары", &spheres)] {
        if let Some(t) = &f.gpu_timings {
            eprintln!("завод, сетка {how}: {}", t.describe());
        }
    }
    let differ = frame
        .image
        .rgba
        .chunks_exact(4)
        .zip(spheres.image.rgba.chunks_exact(4))
        .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
        .count();
    let pixels = frame.image.rgba.len() / 4;
    eprintln!("завод: по коробкам и по шарам заметно различаются {differ} из {pixels} точек");
    assert!(
        differ * 200 < pixels,
        "различаются {differ} из {pixels} точек"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// 8.16: в сцене «эффекты» светящиеся материалы дают ореол (стена рядом с неоновой
/// трубкой со свечением светлее), а яркость выше белого не обрезается по каналам:
/// самый яркий шар остаётся оранжевым, а не жёлтым пятном.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn effects_scene_glows() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 480,
        height: 270,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/effects.rspace").into()),
            ..Default::default()
        },
    };
    GLOW.set(true);
    let on = render_headless(&options, &scene);
    GLOW.set(false);
    let off = render_headless(&options, &scene);
    let (on, off) = (
        on.expect("кадр со свечением"),
        off.expect("кадр без свечения"),
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
        let _ = std::fs::write(format!("{dir}/effects-on.rgba"), &on.image.rgba);
        let _ = std::fs::write(format!("{dir}/effects-off.rgba"), &off.image.rgba);
    }
    let (changed, worst, mean) = image_diff(&on.image, &off.image);
    let pixels = (on.image.width * on.image.height) as usize;
    eprintln!(
        "свечение 3D: отличается {changed} пикселей из {pixels}, наибольшая {worst}, в среднем {mean:.2}"
    );
    assert!(
        changed * 20 >= pixels,
        "свечение почти ничего не меняет: {changed}"
    );
    // Ореол только добавляет свет там, где кадр не ярче белого: темнее не становится
    // нигде, кроме мест ярче плеча перехода к белому (там канал может опуститься).
    let darker = on
        .image
        .rgba
        .chunks(4)
        .zip(off.image.rgba.chunks(4))
        .filter(|(a, b)| (0..3).all(|k| b[k] < 200) && (0..3).any(|k| a[k] + 2 < b[k]))
        .count();
    assert_eq!(darker, 0, "свечение затемнило {darker} пикселей");
}

/// Л1: блестящие материалы сцены «зеркала» отражают сцену (флажок «Отражения 3D»
/// меняет заметную часть кадра), а сцена без блестящих с ним не меняется вовсе.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn mirrors_reflect_the_scene() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/mirrors.rspace").into()),
            ..Default::default()
        },
    };
    let on = render_headless(&options, &scene).expect("кадр с отражениями");
    REFLECTIONS.set(false);
    let off = render_headless(&options, &scene);
    REFLECTIONS.set(true);
    let off = off.expect("кадр без отражений");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    // Зеркальная стена и хромовый шар занимают заметную часть кадра: отражение
    // меняет их сильно, пол — слабо.
    let (changed, worst, mean) = image_diff(&on.image, &off.image);
    let pixels = (on.image.width * on.image.height) as usize;
    eprintln!(
        "отражения: отличается {changed} пикселей из {pixels}, наибольшая {worst}, в среднем {mean:.2}"
    );
    assert!(
        changed * 5 >= pixels,
        "отражения почти ничего не меняют: {changed}"
    );
    assert!(worst >= 64, "отражения слабые: {worst}");
    // Размытые отражения (Л2): пол, тор и цилиндр шероховаты — без размытия их
    // отражения резкие, кадр заметно другой.
    GLOSSY.set(false);
    let sharp = render_headless(&options, &scene);
    GLOSSY.set(true);
    let sharp = sharp.expect("кадр с резкими отражениями");
    let (changed, worst, mean) = image_diff(&on.image, &sharp.image);
    eprintln!(
        "размытие отражений: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
    );
    assert!(
        changed * 50 >= pixels,
        "размытие почти ничего не меняет: {changed}"
    );
    // Сцена без блестящих материалов с включёнными отражениями — кадр тот же: проход
    // не запускается.
    let plain = HeadlessScene {
        files: reyvec_gpu::UserFiles::default(),
        ..scene
    };
    let a = render_headless(&options, &plain).expect("кадр примера");
    REFLECTIONS.set(false);
    let b = render_headless(&options, &plain);
    REFLECTIONS.set(true);
    let (changed, _, _) = image_diff(&a.image, &b.expect("кадр примера без отражений").image);
    assert_eq!(changed, 0, "без блестящих материалов кадр не меняется");
}

/// Эталон 3D (путь ReSTIR, шаг 1): кадры копятся, картинка сцены «зеркала» по
/// яркости близка к быстрому режиму (единицы света те же), а шума с накоплением
/// становится меньше.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn path_reference_converges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 160,
        height: 120,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/mirrors.rspace").into()),
            ..Default::default()
        },
    };
    let fast = render_headless(&options, &scene).expect("кадр быстрого режима");
    let mut shots = Vec::new();
    for frames in [4, 16, 64] {
        PATH_FRAMES.set(frames);
        let shot = render_headless(&options, &scene);
        PATH_FRAMES.set(0);
        shots.push(shot.expect("кадр эталона"));
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
        let named = [("fast", &fast), ("p4", &shots[0]), ("p64", &shots[2])];
        for (name, image) in named {
            let _ = std::fs::write(format!("{dir}/{name}.rgba"), &image.image.rgba);
        }
    }
    let brightness = |image: &FrameImage| {
        let sum: u64 = image
            .rgba
            .chunks(4)
            .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
            .sum();
        sum as f64 / (image.rgba.len() / 4 * 3) as f64
    };
    let (b_fast, b_ref) = (brightness(&fast.image), brightness(&shots[2].image));
    eprintln!("яркость: быстрый режим {b_fast:.1}, эталон {b_ref:.1}");
    assert!(b_ref > 10.0, "эталон чёрный: {b_ref}");
    assert!(
        (b_ref / b_fast - 1.0).abs() < 0.35,
        "эталон и быстрый режим слишком разные по яркости: {b_ref} и {b_fast}"
    );
    // Шум: от 4 кадров к 16 картинка меняется сильнее, чем от 16 к 64.
    let (_, _, early) = image_diff(&shots[0].image, &shots[2].image);
    let (_, _, late) = image_diff(&shots[1].image, &shots[2].image);
    eprintln!("шум: 4 кадра против 64 — {early:.2}, 16 против 64 — {late:.2}");
    assert!(late < early, "накопление не убирает шум: {early} и {late}");
}

/// Склад из стеллажей по 59 деталей рисуется тремя способами: детали — отдельные
/// предметы сетки отсева (как обычно), одним предметом с границами частей (М.1) и
/// одним предметом без границ. Картинка та же, а деталей на расчёт сцены считается
/// всё меньше. Флажки меняются в одном тесте, чтобы тесты не мешали друг другу.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn warehouse_parts_keep_the_frame() {
    use reyvec_sdf::shape3d::{PART_BOUNDS, SPLIT_PARTS};
    use std::sync::atomic::Ordering;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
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
            space: Some(include_str!("../../../../scenes/3d/warehouse.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let flags = shape_flags_lock();
    SPACE_COUNTERS.set(true);
    let split = render_headless(&options, &scene);
    SPHERES_ONLY.set(true);
    let spheres = render_headless(&options, &scene);
    SPHERES_ONLY.set(false);
    SPLIT_PARTS.store(false, Ordering::Relaxed);
    let bounds = render_headless(&options, &scene);
    PART_BOUNDS.store(false, Ordering::Relaxed);
    let whole = render_headless(&options, &scene);
    PART_BOUNDS.store(true, Ordering::Relaxed);
    SPLIT_PARTS.store(true, Ordering::Relaxed);
    drop(flags);
    SPACE_COUNTERS.set(false);
    let split = split.expect("кадр с деталями-предметами");
    let spheres = spheres.expect("кадр с деталями только по шарам");
    let bounds = bounds.expect("кадр с границами");
    let whole = whole.expect("кадр без границ");
    // Без границ шаги луча те же, отличий почти нет.
    let (changed, worst, _) = image_diff(&bounds.image, &whole.image);
    eprintln!("без границ: отличается {changed} пикселей, наибольшая {worst}");
    assert!(
        changed <= 20 && worst <= 8,
        "без границ: {changed} пикселей, {worst}"
    );
    // Детали-предметы меняют длину шагов (сетка знает каждую деталь), и луч
    // останавливается в другой точке в пределах точности попадания: на стыках
    // деталей меняются отдельные точки, не больше 0,5 % кадра.
    let (changed, worst, mean) = image_diff(&bounds.image, &split.image);
    eprintln!(
        "детали-предметы: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
    );
    let pixels = (split.image.width * split.image.height) as usize;
    assert!(
        changed * 200 <= pixels && mean < 0.5,
        "детали-предметы: {changed} пикселей, {mean}"
    );
    let prims = |image: &HeadlessImage| {
        let rays = image.space_stats.expect("счётчики").rays.expect("лучи");
        let c = rays[reyvec_gpu::for_lab::PASS_MARCH];
        (c.prims, c.scene)
    };
    let per = |(p, s): (u64, u64)| p as f64 / s.max(1) as f64;
    let (p_split, p_bounds, p_whole) = (prims(&split), prims(&bounds), prims(&whole));
    eprintln!(
        "примитивов на расчёт сцены: детали-предметы {:.1}, с границами {:.1}, без {:.1}",
        per(p_split),
        per(p_bounds),
        per(p_whole)
    );
    // Коробки предметов (М.1в): вдали от предмета шаг берёт расстояние до коробки, а
    // не до шара, — шаги длиннее, и, как у деталей-предметов, на стыках деталей луч
    // останавливается в другой точке в пределах точности попадания.
    let (changed, worst, mean) = image_diff(&split.image, &spheres.image);
    eprintln!(
        "коробки предметов: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}"
    );
    let pixels = (split.image.width * split.image.height) as usize;
    assert!(
        changed * 200 <= pixels && mean < 0.5,
        "коробки: {changed} пикселей, {mean}"
    );
    for (n, i) in [
        ("детали", &split),
        ("детали по шарам", &spheres),
        ("границы", &bounds),
        ("без", &whole),
    ] {
        let rays = i.space_stats.expect("счётчики").rays.expect("лучи");
        let row: Vec<_> = rays
            .iter()
            .zip(reyvec_gpu::RAY_PASS_NAMES)
            .map(|(c, name)| {
                format!(
                    "{name} {}/{}/{}/{}/{}",
                    c.steps, c.scene, c.objects, c.forms, c.prims
                )
            })
            .collect();
        eprintln!(
            "{n}: шаги/сцены/предметы/формы/примитивы {}",
            row.join(", ")
        );
    }
    assert!(p_bounds.0 * 2 < p_whole.0, "{p_bounds:?} из {p_whole:?}");
    assert!(per(p_split) < per(p_bounds), "{p_split:?} и {p_bounds:?}");
    let p_spheres = prims(&spheres);
    assert!(p_split.0 < p_spheres.0, "{p_split:?} и {p_spheres:?}");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Кусочки моделей (Кл.1) и отсев закрытых (Кл.2): с ними кадр тот же до пикселя, что
/// и без них (видеокарта выбросила только куски, которые не дали бы ни одного
/// пикселя), а счётчики видимых кусков прочитаны с видеокарты. Сам выбор кусков сверен
/// с перебором в тестах `clusters.rs` и `hiz.rs`.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn gpu_model_clusters_keep_the_frame() {
    // Модели из файлов (станки, ящик), деревья фабрики (листва — треугольниками,
    // тысячи кусков: тут отсев виден) и листва со стеклом.
    let models = include_str!("../../../../scenes/3d/models.rspace");
    for (file, tries) in [
        (models, 2),
        (include_str!("../../../../scenes/3d/trees.rspace"), 1),
        // Стекло (Мк.3) среди листвы: непрозрачные части — кусочками, стекло —
        // своим проходом, кадр тот же, что без кусочков.
        (include_str!("../../../../scenes/3d/foliage.rspace"), 1),
    ] {
        clusters_keep_the_frame(file, tries, false);
    }
    // Кл.2: стена между камерой и станками — их куски закрыты, отсев должен сработать.
    let wall = "    meshes: [\n        (name: \"стена\", material: \"синий\", \
                at: (1.4, 1.2, 1.9), turn: (0.0, 36.0, 0.0), \
                mesh: Block(size: (2.6, 2.4, 0.2))),\n";
    let walled = models.replacen("    meshes: [\n", wall, 1);
    assert_ne!(walled, models, "стена добавлена");
    clusters_keep_the_frame(&walled, 1, true);
}

/// Растяжение FSR 1: сцена «модели» в разрешении 3D 50 % с FSR 1 и с прежней кривой
/// сравнивается с кадром в полном разрешении. FSR 1 даёт другой кадр, но не дальше от
/// полного, чем прежний способ (с запасом), и без ошибок валидации.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn gpu_fsr1_upscale_stays_close_to_full_resolution() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 0.7,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(include_str!("../../../../scenes/3d/models.rspace").into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let full = render_headless(&options, &scene).expect("кадр");
    SPACE_SCALE.set(reyvec_gpu::SpaceScale::Half);
    let old = render_headless(&options, &scene).expect("кадр");
    SPACE_FSR1.set(true);
    SPACE_RCAS.set(false);
    let soft = render_headless(&options, &scene).expect("кадр");
    SPACE_RCAS.set(true);
    let fsr = render_headless(&options, &scene).expect("кадр");
    SPACE_FSR1.set(false);
    SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
    let mean = |a: &[u8], b: &[u8]| {
        let sum: u64 = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .map(|(x, y)| (0..3).map(|k| u64::from(x[k].abs_diff(y[k]))).sum::<u64>())
            .sum();
        sum as f64 / (a.len() / 4 * 3) as f64
    };
    let (to_old, to_fsr) = (
        mean(&full.image.rgba, &old.image.rgba),
        mean(&full.image.rgba, &fsr.image.rgba),
    );
    let between = mean(&old.image.rgba, &fsr.image.rgba);
    let to_soft = mean(&full.image.rgba, &soft.image.rgba);
    let rcas = mean(&soft.image.rgba, &fsr.image.rgba);
    eprintln!(
        "от полного: прежний {to_old:.2}, FSR 1 {to_fsr:.2} (без RCAS {to_soft:.2}); \
         между ними {between:.2}, RCAS меняет {rcas:.2}"
    );
    assert!(rcas > 0.0, "RCAS не включился");
    assert!(to_soft < to_old * 1.3 + 0.5, "EASU дальше от полного кадра");
    assert!(between > 0.0, "FSR 1 не включился");
    assert!(to_fsr < to_old * 1.3 + 0.5, "FSR 1 дальше от полного кадра");
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Модели из файлов на видеокарте (С.9е) рисуются так же, как собранные в кадре:
/// сцена моделей (текстура ящика, нормали станков, вращение малого станка) и она же в
/// режиме «треугольники» (модели и в картах теней солнца и ламп) — оба способа дают
/// почти один кадр.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn gpu_models_match_per_frame_models() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let file = include_str!("../../../../scenes/3d/models.rspace");
    let scene = HeadlessScene {
        width: 320,
        height: 240,
        time: 0.7,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(file.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    // Без моделей — чтобы знать, что модели в кадре вообще есть.
    let cut = file.find("    meshes: [").expect("модели в файле");
    let rest = &file[cut..];
    let close = rest.find("\n    ],\n").expect("конец моделей") + "\n    ],\n".len();
    let bare = format!("{}{}", &file[..cut], &rest[close..]);
    let none = render_headless(
        &options,
        &HeadlessScene {
            files: reyvec_gpu::UserFiles {
                space: Some(bare.into()),
                ..scene.files.clone()
            },
            ..scene.clone()
        },
    )
    .expect("кадр");
    for triangles in [false, true] {
        TRIANGLES.set(triangles);
        let gpu = render_headless(&options, &scene);
        MODELS_PER_FRAME.set(true);
        let cpu = render_headless(&options, &scene);
        MODELS_PER_FRAME.set(false);
        TRIANGLES.set(false);
        let (gpu, cpu) = (gpu.expect("кадр"), cpu.expect("кадр"));
        let differ = gpu
            .image
            .rgba
            .chunks_exact(4)
            .zip(cpu.image.rgba.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
            .count();
        let models = gpu
            .image
            .rgba
            .chunks_exact(4)
            .zip(none.image.rgba.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
            .count();
        eprintln!(
            "«треугольники» {triangles}: пикселей отличается {differ}, моделей в кадре {models}"
        );
        assert!(models > 5000, "модели в кадре: {models}");
        assert!(differ < 40, "«треугольники» {triangles}: {differ} пикселей");
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Мк.1: у куста из скрещённых листов сквозь дыры видно то, что за ним, у стенки —
/// рельеф по карте нормалей. Мк.2: у стали блеск по картинке шероховатости и металла, у
/// табло свечение по картинке. Сцена рисуется с моделью как есть, без выреза и без карты
/// нормалей (те же файлы, у которых в тексте glTF вырез или карта затёрты пробелами):
/// кадры должны заметно отличаться, а ошибок валидации — не быть. В режиме
/// «треугольники» листья ещё и бросают тень по карте теней с вырезом.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn gpu_model_cutout_and_normal_maps() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d");
    let file = include_str!("../../../../scenes/3d/foliage.rspace");
    let glb = std::fs::read(format!("{scenes}/models/foliage.glb")).expect("foliage.glb");
    // Копия модели, где кусок текста glTF затёрт пробелами (длина та же).
    let without = |what: &str| -> String {
        let at = glb
            .windows(what.len())
            .position(|w| w == what.as_bytes())
            .unwrap_or_else(|| panic!("в foliage.glb нет «{what}»"));
        let mut bytes = glb.clone();
        bytes[at..at + what.len()].fill(b' ');
        let dir =
            std::env::temp_dir().join(format!("reyvec-mk1-{}-{}", std::process::id(), what.len()));
        std::fs::create_dir_all(dir.join("models")).expect("папка");
        std::fs::write(dir.join("models/foliage.glb"), bytes).expect("модель");
        dir.to_string_lossy().into_owned()
    };
    let shot = |dir: String| {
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
                space: Some(file.into()),
                space_dir: Some(dir.into()),
                ..Default::default()
            },
        };
        render_headless(&options, &scene).expect("кадр").image
    };
    let differ = |a: &FrameImage, b: &FrameImage| {
        a.rgba
            .chunks_exact(4)
            .zip(b.rgba.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 8))
            .count()
    };
    let dump = |name: &str, img: &FrameImage| {
        if let Ok(dir) = std::env::var("REYVEC_DUMP_DIR") {
            std::fs::write(format!("{dir}/{name}.rgba"), &img.rgba).expect("снимок");
        }
    };
    let no_cut = without("\"alphaMode\": \"MASK\", \"alphaCutoff\": 0.5, ");
    let no_relief = without("\"normalTexture\": {\"index\": 2}, ");
    let no_mr = without(", \"metallicRoughnessTexture\": {\"index\": 3}");
    let no_emit_map = without("\"emissiveTexture\": {\"index\": 4}, ");
    for triangles in [false, true] {
        TRIANGLES.set(triangles);
        let full = shot(scenes.into());
        let solid = shot(no_cut.clone());
        let flat = shot(no_relief.clone());
        TRIANGLES.set(false);
        dump(&format!("full-{triangles}"), &full);
        dump(&format!("solid-{triangles}"), &solid);
        dump(&format!("flat-{triangles}"), &flat);
        let (holes, relief) = (differ(&full, &solid), differ(&full, &flat));
        eprintln!("«треугольники» {triangles}: дыры в листьях {holes}, рельеф {relief}");
        assert!(holes > 1500, "«треугольники» {triangles}: дыры {holes}");
        assert!(relief > 300, "«треугольники» {triangles}: рельеф {relief}");
        if triangles {
            continue;
        }
        // Мк.2: без картинки шероховатости сталь вся матовая (числа 1 и 1), без картинки
        // свечения табло светится целиком.
        let (matte, glowing) = (shot(no_mr.clone()), shot(no_emit_map.clone()));
        dump("matte", &matte);
        dump("glowing", &glowing);
        let (mr, emit) = (differ(&full, &matte), differ(&full, &glowing));
        eprintln!("шероховатость по картинке {mr}, свечение по картинке {emit}");
        assert!(mr > 200, "шероховатость по картинке: {mr}");
        assert!(emit > 300, "свечение по картинке: {emit}");
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Стекло (Мк.3): сцена листьев со стеклом и без него. Сквозь зелёное стекло кадр
/// зеленеет, сквозь красную плёнку — краснеет; ошибок валидации нет.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn gpu_model_glass() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d");
    let with = include_str!("../../../../scenes/3d/foliage.rspace");
    let glass_line = "        (name: \"стекло\", at: (0.0, 0.0, 0.0), mesh: Model(file: \"models/glass.glb\")),\n";
    assert!(with.contains(glass_line), "в foliage.rspace нет стекла");
    let without = with.replace(glass_line, "");
    let shot = |file: &str| {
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
                space: Some(file.into()),
                space_dir: Some(scenes.into()),
                ..Default::default()
            },
        };
        render_headless(&options, &scene).expect("кадр").image
    };
    for triangles in [false, true] {
        TRIANGLES.set(triangles);
        let (glass, clear) = (shot(with), shot(&without));
        TRIANGLES.set(false);
        if let Ok(dir) = std::env::var("REYVEC_DUMP_DIR") {
            std::fs::write(format!("{dir}/glass-{triangles}.rgba"), &glass.rgba).expect("снимок");
            std::fs::write(format!("{dir}/clear-{triangles}.rgba"), &clear.rgba).expect("снимок");
        }
        // Доля зелёного и красного в точке: (r, g) / (r + g + b).
        let share = |p: &[u8]| {
            let sum = f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2]) + 1.0;
            (f32::from(p[0]) / sum, f32::from(p[1]) / sum)
        };
        let (mut greener, mut redder) = (0, 0);
        for (a, b) in glass.rgba.chunks_exact(4).zip(clear.rgba.chunks_exact(4)) {
            let ((ra, ga), (rb, gb)) = (share(a), share(b));
            if ga > gb + 0.05 && ra < rb {
                greener += 1;
            }
            if ra > rb + 0.05 && ga < gb {
                redder += 1;
            }
        }
        eprintln!("«треугольники» {triangles}: зеленее {greener}, краснее {redder}");
        assert!(
            greener > 1000,
            "«треугольники» {triangles}: зелёное стекло {greener}"
        );
        assert!(
            redder > 500,
            "«треугольники» {triangles}: красная плёнка {redder}"
        );
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Земля треугольниками (Тр.3б): холмы из карты высот рисуются лучами и кусками сетки.
/// С треугольниками работает проход «полигоны 3D», картинка почти та же: отличаются
/// немногие пиксели (сетка — ломаная по узлам поля, а не гладкая формула), а солнце,
/// тени и материалы те же.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn terrain_triangles_look_like_terrain_rays() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let text = r#"(format: "reyvec-space", version: 1,
        camera: Some((eye: (-24.0, 14.0, 26.0), look_at: (0.0, 2.0, 0.0))),
        materials: [(name: "трава", color: (0.3, 0.55, 0.2)),
                    (name: "камень", color: (0.5, 0.5, 0.5))],
        terrain: (land: (chunks: (1, 1), step: 1.0,
                         shape: Noise(seed: 3, base: 0.0, height: 8.0, scale: 24.0)),
                  layers: [(material: "камень", slope: (30.0, 90.0)), (material: "трава")]),
        objects: [(name: "шар", material: "камень", at: (0.0, 9.0, 0.0),
                   shape: Sphere(radius: 1.5))])"#;
    let scene = || HeadlessScene {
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
            ..Default::default()
        },
    };
    let rays = render_headless(&options, &scene()).expect("кадр");
    TERRAIN_TRIANGLES.set(true);
    let mesh = render_headless(&options, &scene());
    TERRAIN_TRIANGLES.set(false);
    let mesh = mesh.expect("кадр");
    let polygons = |f: &HeadlessImage| {
        f.gpu_timings
            .as_ref()
            .map(|t| t.passes.iter().any(|p| p.name == "полигоны 3D"))
    };
    assert_ne!(polygons(&rays), Some(true), "земля лучами — без сеток");
    assert_ne!(
        polygons(&mesh),
        Some(false),
        "земля треугольниками рисуется сеткой"
    );
    let differ = mesh
        .image
        .rgba
        .chunks_exact(4)
        .zip(rays.image.rgba.chunks_exact(4))
        .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 24))
        .count();
    let total = (320 * 240) as usize;
    eprintln!("пикселей отличается: {differ} из {total}");
    assert!(
        differ * 20 < total,
        "земля та же: отличается {differ} из {total}"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Тр.4а: в режиме «треугольники» (в песочнице — «По предметам») предмет с `draw: Rays`
/// остаётся лучам: сетки у сцены из одного такого предмета нет, прохода «полигоны 3D» —
/// тоже. Тот же предмет без поля рисуется сеткой.
#[test]
#[ignore = "нужна видеокарта Vulkan"]
fn object_asking_rays_stays_rays_in_triangles_mode() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let text = |draw: &str| {
        format!(
            r#"(format: "reyvec-space", version: 1,
        camera: Some((eye: (0.0, 2.0, 6.0), look_at: (0.0, 1.0, 0.0))),
        materials: [(name: "камень", color: (0.5, 0.5, 0.5))],
        objects: [(name: "шар", material: "камень", at: (0.0, 1.0, 0.0),
                   shape: Sphere(radius: 1.0){draw})])"#
        )
    };
    let scene = |text: String| HeadlessScene {
        width: 160,
        height: 120,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            ..Default::default()
        },
    };
    TRIANGLES.set(true);
    let mesh = render_headless(&options, &scene(text("")));
    let rays = render_headless(&options, &scene(text(", draw: Rays")));
    TRIANGLES.set(false);
    let (mesh, rays) = (mesh.expect("кадр"), rays.expect("кадр"));
    let polygons = |f: &HeadlessImage| {
        f.gpu_timings
            .as_ref()
            .map(|t| t.passes.iter().any(|p| p.name == "полигоны 3D"))
    };
    assert_ne!(polygons(&mesh), Some(false), "шар без поля — сеткой");
    assert_ne!(polygons(&rays), Some(true), "шар с draw: Rays — лучами");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
}

/// Тр.4б-2: коробка с `draw: Rays` в режиме «треугольники» бросает тень, как лучами. В
/// картах теней её нет (там только сетки — шар рядом), и без своего луча тени внутри
/// карты тень коробки пропадала.
#[test]
#[ignore = "нужна видеокарта Vulkan"]
fn ray_form_keeps_its_shadow_in_triangles_mode() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let text = r#"(format: "reyvec-space", version: 1,
        camera: Some((eye: (0.0, 9.0, 0.5), look_at: (0.0, 0.0, 0.0))),
        materials: [(name: "пол", color: (0.8, 0.8, 0.8)),
                    (name: "камень", color: (0.8, 0.8, 0.8))],
        objects: [(name: "пол", material: "пол",
                   shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                  (name: "коробка", material: "камень", at: (-1.5, 1.0, 0.0), draw: Rays,
                   shape: Box(size: (1.0, 2.0, 1.0), round: 0.0)),
                  (name: "шар", material: "камень", at: (1.5, 0.6, 0.0),
                   shape: Sphere(radius: 0.6))])"#;
    let scene = || HeadlessScene {
        width: 160,
        height: 120,
        time: 0.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(text.into()),
            ..Default::default()
        },
    };
    let rays = render_headless(&options, &scene()).expect("кадр");
    TRIANGLES.set(true);
    let mesh = render_headless(&options, &scene());
    TRIANGLES.set(false);
    let mesh = mesh.expect("кадр");
    // Тень — пиксели заметно темнее самого светлого (пол и верх предметов освещены).
    let dark = |f: &HeadlessImage| {
        let sum = |p: &[u8]| p[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
        let top = f.image.rgba.chunks_exact(4).map(sum).max().unwrap_or(0);
        f.image
            .rgba
            .chunks_exact(4)
            .filter(|p| sum(p) * 10 < top * 7)
            .count()
    };
    let (in_rays, in_mesh) = (dark(&rays), dark(&mesh));
    eprintln!("тёмных пикселей: лучами {in_rays}, треугольниками {in_mesh}");
    assert!(
        in_mesh * 10 >= in_rays * 8,
        "тень коробки на месте: лучами {in_rays}, треугольниками {in_mesh}"
    );
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
}
