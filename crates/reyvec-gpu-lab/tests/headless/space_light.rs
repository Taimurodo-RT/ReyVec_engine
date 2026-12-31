//! Сцены «3D»: тени, повторное использование, треугольники против лучей.

use super::*;

/// Точные тени краёв только у границы тени (8.2б): картинка почти та же, что с
/// точными тенями у всех ненадёжных краёв (отличаются только пиксели краёв, и
/// ненамного), а лучей тени краёв меньше.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn edge_shadow_reuse_matches_exact_shadows() {
    use reyvec_gpu::for_lab::PASS_EDGE_SHADOWS;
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
    SPACE_COUNTERS.set(true);
    for (name, scene, play) in &cases {
        EDGE_SHADOW_REUSE.set(false);
        let exact = render_headless_play(&options, scene, play.as_ref());
        EDGE_SHADOW_REUSE.set(true);
        let exact = exact.expect("кадр с точными тенями");
        let reuse = render_headless_play(&options, scene, play.as_ref()).expect("кадр");
        let shadow_rays = |image: &HeadlessImage| {
            image
                .space_stats
                .as_ref()
                .and_then(|s| s.rays)
                .map(|r| r[PASS_EDGE_SHADOWS].rays)
                .expect("лучи посчитаны")
        };
        let unreliable = reuse
            .space_stats
            .as_ref()
            .and_then(|s| s.edge_unreliable)
            .unwrap_or(0);
        let (before, after) = (shadow_rays(&exact), shadow_rays(&reuse));
        let (changed, worst, mean) = image_diff(&exact.image, &reuse.image);
        eprintln!(
            "{name}: ненадёжных краёв {unreliable}, лучей тени краёв {before} → {after}, \
             отличаются {changed} пикселей, наибольшая разница {worst}, средняя {mean:.4}"
        );
        assert!(unreliable > 0, "{name}: в кадре есть ненадёжные края");
        assert!(after < before, "{name}: лучей тени краёв меньше");
        assert!(
            changed as u64 <= u64::from(unreliable),
            "{name}: отличаются {changed} пикселей, а ненадёжных краёв только {unreliable}"
        );
        assert!(mean < 0.5, "{name}: средняя разница {mean:.4}");
    }
    SPACE_COUNTERS.set(false);
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Модели стенда IsoClay кирпичами со своими списками (С.0ж) рисуются так же, как
/// деталями-предметами, а примитивов на расчёт сцены считается в разы меньше. Растение
/// (310 правок, плавные швы) и механизм (316, гранёный) рядом.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn bricked_models_keep_the_frame() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let text = r#"(format: "reyvec-space", version: 1,
        camera: Some((eye: (0.4, 1.6, 3.2), look_at: (0.0, 0.9, 0.0))),
        materials: [(name: "м", color: (0.6, 0.55, 0.5)), (name: "пол", color: (0.3, 0.3, 0.3))],
        objects: [
            (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
            (name: "растение", material: "м", at: (-1.1, 0.0, 0.0), shape: Use(model: "bench/растение")),
            (name: "механизм", material: "м", at: (1.1, 0.0, 0.0), shape: Use(model: "bench/механизм")),
        ])"#;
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
            space: Some(text.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let errors = validation_error_count();
    let flags = shape_flags_lock();
    SPACE_COUNTERS.set(true);
    let parts = render_headless(&options, &scene);
    // Кадр рисуется в этом потоке: переключаем кирпичи только в нём.
    let forced = reyvec_sdf::brick_lists::force_in_thread(true);
    let bricks = render_headless(&options, &scene);
    drop(forced);
    drop(flags);
    SPACE_COUNTERS.set(false);
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    let parts = parts.expect("кадр с деталями-предметами");
    let bricks = bricks.expect("кадр с кирпичами");
    let (changed, worst, mean) = image_diff(&parts.image, &bricks.image);
    eprintln!("кирпичи: отличается {changed} пикселей, наибольшая {worst}, в среднем {mean:.2}");
    // Форма та же, но шаги луча другой длины, и луч останавливается в другой точке в
    // пределах точности попадания: на тонких деталях (рёбра мотора, листья) меняются
    // отдельные точки, как у деталей-предметов (на стенде 2026-12-15 — 1,2 % кадра,
    // в среднем 0,22 ступени).
    let pixels = (parts.image.width * parts.image.height) as usize;
    assert!(
        changed * 50 <= pixels && mean < 0.5,
        "кирпичи: {changed} пикселей, {mean}"
    );
    let prims = |image: &HeadlessImage| {
        let rays = image.space_stats.expect("счётчики").rays.expect("лучи");
        let c = rays[reyvec_gpu::for_lab::PASS_MARCH];
        c.prims as f64 / c.scene.max(1) as f64
    };
    let (p_parts, p_bricks) = (prims(&parts), prims(&bricks));
    eprintln!("примитивов на расчёт сцены: детали {p_parts:.2}, кирпичи {p_bricks:.2}");
    assert!(
        p_bricks * 3.0 < p_parts,
        "кирпичи считают {p_bricks:.2} примитива, детали {p_parts:.2}"
    );
}

/// Поле, посчитанное видеокартой по модели кирпичами (`sdf_object`, `bricks_cell`), совпадает с
/// процессором (`brick_lists::packed_distance`).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn baked_field_matches_cpu_on_bricked_model() {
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
    let flags = shape_flags_lock();
    let forced = reyvec_sdf::brick_lists::force_in_thread(true);
    let img = render_headless(&options, &scene);
    let space = reyvec_space::SpaceScene::parse_in(text, Some(&dir)).unwrap();
    let frame = space.frame(0.0);
    let programs = reyvec_gpu::for_lab::field_programs(&frame, &space.materials);
    drop(forced);
    drop(flags);
    let img = img.expect("кадр без окна");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    assert!(
        programs.iter().any(|p| p.bricked),
        "растение кирпичами: {} программ",
        programs.len()
    );
    let field = img.field.expect("поле считалось");
    let size = field.window.size;
    let mut seed = 11u32;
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

/// Тени через RT-ядра (опыт Р1) на заводе: картинка почти та же, что с сеткой
/// отсева, без ошибок Vulkan; со счётчиками видно, сколько вычислений сцены у лучей
/// тени было и стало. Без ray query у видеокарты флажок неактивен, и тест только
/// проверяет это.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn factory_rt_shadows_match_grid() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 960,
        height: 540,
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
    let render = |rt: bool, counted: bool| {
        SPACE_RT.set(rt);
        SPACE_COUNTERS.set(counted);
        let frame = render_headless(&options, &scene);
        SPACE_RT.set(false);
        SPACE_COUNTERS.set(false);
        frame.expect("кадр")
    };
    let grid = render(false, true);
    let rt = render(true, true);
    assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
    let shadows = |f: &HeadlessImage| {
        f.space_stats
            .and_then(|s| s.rays)
            .map(|r| r[reyvec_gpu::for_lab::PASS_SHADOWS])
    };
    let (Some(a), Some(b)) = (shadows(&grid), shadows(&rt)) else {
        eprintln!("счётчиков лучей нет: видеокарта не умеет, сравнение только картинки");
        return;
    };
    for (name, c) in [("сетка", a), ("RT-ядра", b)] {
        let per = |x: u64| x as f64 / c.rays.max(1) as f64;
        eprintln!(
            "завод, тени 3D, {name}: лучей {}, шаг/луч {:.2}, сцена/луч {:.2}, \
             объект/луч {:.2}, форма/луч {:.2}",
            c.rays,
            per(c.steps),
            per(c.scene),
            per(c.objects),
            per(c.forms)
        );
    }
    let (changed, worst, mean) = image_diff(&grid.image, &rt.image);
    let total = grid.image.rgba.len() / 4;
    eprintln!(
        "завод, RT-ядра против сетки: отличается {changed} точек из {total} \
         ({:.2} %), сильнее всего на {worst}, в среднем {mean:.3}",
        changed as f64 * 100.0 / total as f64
    );
    if b.forms == a.forms && b.steps == a.steps {
        eprintln!("видеокарта не умеет ray query: тени шли по сетке оба раза");
        assert_eq!(changed, 0);
        return;
    }
    // Полутень по каждому предмету отдельно ложится точками шагов не туда же, где у
    // сетки, поэтому совпадение не до бита: отличия — на ступень-другую в полутенях и
    // отдельные точки у краёв (на lavapipe 2026-11-23: 127 точек из 518 400, одна
    // точка у края — на 107). Лучи тени считают меньше форм; с коробками предметов в
    // шаге луча (М.1в) сетка отсекает почти так же: форм на луч 4,39 против 3,69.
    assert!(
        changed * 1000 < total,
        "RT-ядра меняют больше 0,1 % кадра: {changed} из {total}"
    );
    assert!(
        b.forms < a.forms,
        "форм на луч не меньше: {} против {}",
        b.forms,
        a.forms
    );
}

/// Кэш солнца (опыт Р2) на заводе и складе: карта неподвижного решает только то, что
/// знает точно, у края тени и в полутени — живой луч по всем предметам. Без ошибок
/// Vulkan; картинка почти та же, что без кэша (только шаги живого луча ложатся чуть
/// иначе), а форм на луч тени меньше. Склад — сцена, где первая карта (с полутенью
/// по карте) заметно размывала тени (Роман, 2026-11-24).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn sun_cache_matches_live_shadows() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scenes = [
        (
            "завод",
            include_str!("../../../../scenes/3d/factory.rspace"),
            (960, 540),
        ),
        (
            "склад",
            include_str!("../../../../scenes/3d/warehouse.rspace"),
            (480, 270),
        ),
    ];
    for (name, text, (width, height)) in scenes {
        let scene = HeadlessScene {
            width,
            height,
            time: 1.0,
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
        let render = |cache: bool| {
            SUN_CACHE.set(cache);
            SPACE_COUNTERS.set(true);
            let frame = render_headless(&options, &scene);
            SUN_CACHE.set(false);
            SPACE_COUNTERS.set(false);
            frame.expect("кадр")
        };
        let live = render(false);
        let cached = render(true);
        assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
        let (changed, worst, mean) = image_diff(&live.image, &cached.image);
        let total = live.image.rgba.len() / 4;
        let strong = live
            .image
            .rgba
            .chunks(4)
            .zip(cached.image.rgba.chunks(4))
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 16))
            .count();
        eprintln!(
            "{name}, кэш солнца против живой тени: отличается {changed} точек из {total}, \
             больше 16 — {strong}, сильнее всего на {worst}, в среднем {mean:.4}"
        );
        let shadows = |f: &HeadlessImage| {
            f.space_stats
                .and_then(|s| s.rays)
                .map(|r| r[reyvec_gpu::for_lab::PASS_SHADOWS])
        };
        let (Some(a), Some(b)) = (shadows(&live), shadows(&cached)) else {
            panic!("нет счётчиков лучей");
        };
        for (kind, c) in [("живая", a), ("кэш", b)] {
            let per = |x: u64| x as f64 / c.rays.max(1) as f64;
            eprintln!(
                "{name}, тени 3D, {kind}: лучей {}, шаг/луч {:.2}, объект/луч {:.2}, \
                 форма/луч {:.2}",
                c.rays,
                per(c.steps),
                per(c.objects),
                per(c.forms)
            );
        }
        // На lavapipe 2026-11-24: завод — в среднем 0,01 из 255, больше 16 — около
        // десятка точек; форм на луч тени 8,58 → 6,32.
        assert!(
            mean < 0.05,
            "{name}: кэш солнца меняет кадр: в среднем {mean:.4}"
        );
        assert!(
            strong * 10_000 < total,
            "{name}: кэш солнца заметно меняет {strong} точек"
        );
        assert!(
            b.forms < a.forms,
            "{name}: форм на лучи тени не меньше: {} против {}",
            b.forms,
            a.forms
        );
    }
}

/// Тени из прошлого кадра (опыт Р3) на заводе: камера стоит, снимаемому кадру
/// предшествует кадр на 1/20 секунды раньше. Пересчитывается только часть квадратов,
/// а картинка та же, что у кадра, посчитанного целиком; без ошибок Vulkan.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn factory_shadow_reuse_matches_full_frame() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let scene = HeadlessScene {
        width: 960,
        height: 540,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(
                include_str!("../../../../scenes/3d/factory.rspace")
                    .replacen(
                        ",\n            circle: (radius: (6.0, 2.0), period: 20.0))",
                        ")",
                        1,
                    )
                    .into(),
            ),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    let render = |reuse: bool| {
        SHADOW_REUSE.set(reuse);
        SPACE_COUNTERS.set(true);
        let frame = render_headless(&options, &scene);
        SHADOW_REUSE.set(false);
        SPACE_COUNTERS.set(false);
        frame.expect("кадр")
    };
    let full = render(false);
    let reused = render(true);
    assert_eq!(validation_error_count(), errors, "ошибки валидации Vulkan");
    let (changed, worst, mean) = image_diff(&full.image, &reused.image);
    let total = full.image.rgba.len() / 4;
    let tiles = reused.space_stats.and_then(|s| s.shadow_tiles);
    eprintln!(
        "завод, тени из прошлого кадра: квадратов пересчитано {tiles:?}; отличается \
         {changed} точек из {total}, сильнее всего на {worst}, в среднем {mean:.3}"
    );
    let shadows = |f: &HeadlessImage| {
        f.space_stats
            .and_then(|s| s.rays)
            .map(|r| r[reyvec_gpu::for_lab::PASS_SHADOWS].rays)
    };
    eprintln!(
        "лучей тени: целиком {:?}, из прошлого кадра {:?}",
        shadows(&full),
        shadows(&reused)
    );
    let (dirty, all) = tiles.expect("тени не взяты из прошлого кадра");
    assert!(dirty < all, "пересчитаны все квадраты");
    assert_eq!(changed, 0, "картинка отличается от посчитанной целиком");
}

/// Тени моделей от кирпичей поля (8.15) — почти те же, что от прежних заменителей из
/// плоскостей граней: сцена моделей рисуется с кирпичами, с плоскостями и совсем без
/// теней моделей. Кирпичи от плоскостей отличаются намного меньше, чем «без теней»
/// от плоскостей: кирпич бросает ту же тень, а не пропал.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn brick_shadows_match_plane_shadows() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let errors = validation_error_count();
    let file = include_str!("../../../../scenes/3d/models.rspace");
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
    let bricks = render_headless(&options, &scene(file.to_owned())).expect("кадр");
    PLANE_SHADOWS.set(true);
    let planes = render_headless(&options, &scene(file.to_owned()));
    PLANE_SHADOWS.set(false);
    let planes = planes.expect("кадр");
    let none = render_headless(
        &options,
        &scene(file.replace("mesh: ", "shadow: false, mesh: ")),
    )
    .expect("кадр");
    let differ = |a: &[u8], b: &[u8]| {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 16))
            .count()
    };
    let brick_vs_planes = differ(&bricks.image.rgba, &planes.image.rgba);
    let none_vs_planes = differ(&none.image.rgba, &planes.image.rgba);
    eprintln!(
        "пикселей отличается: кирпичи от плоскостей {brick_vs_planes}, без теней от \
         плоскостей {none_vs_planes}"
    );
    // С 8.20к нормаль модели, видной вскользь, не переворачивается к камере: на их
    // тени ложится на пару пикселей меньше (1498 на lavapipe), поэтому порог 1400.
    assert!(
        none_vs_planes > 1400,
        "тени моделей в кадре: {none_vs_planes}"
    );
    assert!(
        brick_vs_planes * 3 < none_vs_planes,
        "кирпичи бросают ту же тень: {brick_vs_planes} из {none_vs_planes}"
    );
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
}

/// Ни один проход не читает то, что в этом кадре никто не записал (8.0). Кадр
/// рисуется дважды: временные картинки перед ним залиты разным мусором (не-числом и
/// обычным числом). Если проход читает незаполненную память, мусор попадает в кадр, и
/// кадры расходятся. Так нашлось чтение по краю света в 2D-комнате: на ПК Романа оно
/// не видно, но на другом драйвере может дать цветные точки.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn no_pass_reads_unwritten_memory() {
    use reyvec_gpu::for_lab::Poison;
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let base = HeadlessScene {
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
    let room = HeadlessPlay {
        start: Some([-0.6, -0.5]),
        ..Default::default()
    };
    let level = |render| HeadlessPlay {
        level: Some(render),
        ..room.clone()
    };
    let cases: Vec<(&str, HeadlessScene, Option<HeadlessPlay>)> = vec![
        ("2D-комната", base.clone(), Some(room.clone())),
        (
            "лаборатория",
            HeadlessScene {
                scene: DemoScene::Lab,
                ..base.clone()
            },
            None,
        ),
        (
            "лампы",
            HeadlessScene {
                scene: DemoScene::Lamps,
                ..base.clone()
            },
            None,
        ),
        (
            "слизь и магия",
            HeadlessScene {
                scene: DemoScene::Blobs,
                ..base.clone()
            },
            None,
        ),
        ("3D", hollow_side(), None),
        (
            "2.5D, поле",
            base.clone(),
            Some(level(reyvec_gpu::LevelRender::Field)),
        ),
        (
            "2.5D, треугольники",
            base.clone(),
            Some(level(reyvec_gpu::LevelRender::Triangles)),
        ),
    ];
    // Имена временных картинок, по которым ищется виновная, если кадры разошлись.
    const NAMES: [&str; 19] = [
        "кадр сцены",
        "маска теней",
        "семена поля",
        "поле расстояний",
        "свет",
        "каскад света",
        "свечение вниз",
        "свечение вверх",
        "слой",
        "слой MSAA",
        "конусы 3D",
        "буфер геометрии 3D",
        "тени 3D",
        "края 3D",
        "цвет 3D",
        "полигоны 3D",
        "глубина полигонов 3D",
        "карты теней ламп",
        "глубина карт теней",
    ];
    // Сколько пикселей отличается, их границы и первый отличающийся пиксель.
    let compare = |scene: &HeadlessScene, play: Option<&HeadlessPlay>, only| {
        let mut frames = Vec::new();
        for poison in [Poison::Nan, Poison::Number] {
            POISON.set(Some(poison));
            POISON_ONLY.set(only);
            let frame = render_headless_play(&options, scene, play);
            POISON.set(None);
            POISON_ONLY.set(None);
            frames.push(frame.expect("кадр").image);
        }
        let (a, b) = (&frames[0], &frames[1]);
        let (mut count, mut lo, mut hi, mut first) = (0usize, [u32::MAX; 2], [0u32; 2], None);
        for y in 0..a.height {
            for x in 0..a.width {
                if a.pixel(x, y) != b.pixel(x, y) {
                    count += 1;
                    lo = [lo[0].min(x), lo[1].min(y)];
                    hi = [hi[0].max(x), hi[1].max(y)];
                    first = first.or(Some(([x, y], a.pixel(x, y), b.pixel(x, y))));
                }
            }
        }
        (count, lo, hi, first)
    };
    let errors = validation_error_count();
    let mut failed = Vec::new();
    for (name, scene, play) in &cases {
        let (count, lo, hi, first) = compare(scene, play.as_ref(), None);
        eprintln!("{name}: отличаются {count} пикселей");
        if count == 0 {
            continue;
        }
        eprintln!(
            "  область x {}..={}, y {}..={}; первый {first:?}",
            lo[0], hi[0], lo[1], hi[1]
        );
        for image in NAMES {
            let (count, lo, hi, _) = compare(scene, play.as_ref(), Some(image));
            if count > 0 {
                eprintln!(
                    "  мусор в «{image}»: {count} пикселей, x {}..={}, y {}..={}",
                    lo[0], hi[0], lo[1], hi[1]
                );
            }
        }
        failed.push(*name);
    }
    assert_eq!(validation_error_count(), errors, "ошибки валидации");
    assert!(failed.is_empty(), "читают незаполненную память: {failed:?}");
}

/// Под коробкой у пола нет ряда чёрных точек (7.11). Пол под скруглённым низом
/// поднимался для луча тени внутрь скругления и считался освещённым, а соседний —
/// тёмным; на наклонной линии касания выходили «зубцы». Было 586 точек на весь кадр
/// 1920×1080, стало 46 (тонкие линии сетки и края дыр).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn no_dark_dots_under_boxes() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let frame = render_headless(&options, &hollow_contact(1920, 1080)).expect("кадр");
    let dots = dark_dots(&frame.image);
    eprintln!("тёмных точек: {dots}");
    assert!(dots < 150, "тёмных точек {dots}");
}

/// Под большой коробкой нет чёрного клина (7.13, снимок Романа: камера у пола между
/// коробками). Пол под скруглённым низом не освещён солнцем, а прежнее затенение в
/// углах давало ему 1 % неба: на этом виде было 2556 чёрных пикселей из 960×504.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn no_black_wedge_under_box() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let space = include_str!("../../../../scenes/3d/space.rspace").replacen(
        "version: 1,",
        "version: 1,\n    camera: Some((eye: (1.8, 0.3, 0.4), look_at: (2.733, 0.178, 0.74))),",
        1,
    );
    let mut scene = hollow_side();
    (scene.width, scene.height) = (960, 504);
    scene.files.space = Some(space.into());
    let frame = render_headless(&options, &scene).expect("кадр");
    let black = frame
        .image
        .rgba
        .chunks(4)
        .filter(|p| p[..3].iter().all(|&c| c < 12))
        .count();
    eprintln!("чёрных пикселей: {black}");
    assert!(black < 50, "чёрных пикселей {black}");
}

/// Сцена «3D» в половинном и трёх четвертях разрешения (7.14, встроенная Radeon):
/// растянутый кадр похож на полный — отличается в основном по краям форм, без
/// сдвига картинки и без чёрных или пустых мест.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn space_scale_matches_full() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let mut scene = hollow_side();
    (scene.width, scene.height) = (641, 361);
    let full = render_headless(&options, &scene).expect("полный кадр");
    for scale in [
        reyvec_gpu::SpaceScale::ThreeQuarters,
        reyvec_gpu::SpaceScale::Half,
    ] {
        SPACE_SCALE.set(scale);
        let small = render_headless(&options, &scene);
        SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
        let small = small.expect("уменьшенный кадр");
        let (changed, worst, mean) = image_diff(&full.image, &small.image);
        let share = changed as f64 / f64::from(scene.width * scene.height);
        eprintln!(
            "{}: отличается {changed} пикселей ({:.1} %), наибольшая разница {worst}, \
             средняя {mean:.2}",
            scale.title(),
            share * 100.0
        );
        assert!(mean < 3.0, "{}: средняя разница {mean:.2}", scale.title());
        assert!(share < 0.25, "{}: отличается {share:.3}", scale.title());
    }
}

/// Режим «треугольники» (8.20б): формы рисуются сетками, кадр почти тот же, что лучами,
/// без ошибок Vulkan; формы с сетками уходят из лучей глаза в заменители для теней.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn triangles_look_like_rays() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    // Как на ПК: с MSAA (без него края полигонов «лесенкой», а у лучей сглажены).
    let scene = HeadlessScene {
        msaa: Msaa::X4,
        ..hollow_side()
    };
    let errors = validation_error_count();
    let rays = render_headless(&options, &scene).expect("кадр лучами");
    TRIANGLES.set(true);
    // Углы по формам, как у лучей: углы из поля проверяет
    // `triangles_ao_from_field_stays_close`.
    EXACT_NEAR_AO.set(true);
    let triangles = render_headless(&options, &scene);
    // Без карты теней солнца (8.20в): тени солнца лучами по заменителям.
    NO_SHADOW_MAPS.set(true);
    let traced = render_headless(&options, &scene);
    NO_SHADOW_MAPS.set(false);
    EXACT_NEAR_AO.set(false);
    TRIANGLES.set(false);
    let triangles = triangles.expect("кадр треугольниками");
    let traced = traced.expect("кадр треугольниками без карты солнца");
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    let stats = triangles.space_stats.expect("числа кадра 3D");
    let (unique, count) = stats.shape_meshes.expect("сетки построены");
    // Формы ушли из лучей глаза в заменители (только тени).
    let ray_stats = rays.space_stats.expect("числа кадра 3D лучами");
    let pixels = (scene.width * scene.height) as usize;
    let strong = |a: &FrameImage, b: &FrameImage| {
        a.rgba
            .chunks(4)
            .zip(b.rgba.chunks(4))
            .filter(|(a, b)| {
                a.iter()
                    .zip(b.iter())
                    .take(3)
                    .map(|(x, y)| u32::from(x.abs_diff(*y)))
                    .sum::<u32>()
                    > 48
            })
            .count()
    };
    // Сетки сравниваются с лучами при тенях лучами: так видна разница самих форм.
    let (changed, worst, mean) = image_diff(&rays.image, &traced.image);
    let shapes_strong = strong(&rays.image, &traced.image);
    let (by_map, _, map_mean) = image_diff(&traced.image, &triangles.image);
    let map_strong = strong(&traced.image, &triangles.image);
    eprintln!(
        "сеток {unique}, треугольников {count}; заменителей лучами {}, треугольниками {}; \
         отличается {changed} пикселей из {pixels} (сильно {shapes_strong}), средняя \
         {mean:.3}, худшая {worst}; карта солнца меняет {by_map} (сильно {map_strong}), \
         средняя {map_mean:.3}",
        ray_stats.frame.proxies, stats.frame.proxies,
    );
    assert!(unique > 0 && count > 0);
    assert!(stats.frame.proxies > ray_stats.frame.proxies);
    assert!(
        changed > 0,
        "кадр треугольниками совпал с лучами: сетки не рисуются?"
    );
    // Сильно отличаются только края: сетка отходит от формы до 4 мм, и силуэты дыр
    // полой коробки сдвигаются на пиксель (на этом виде около 2 %).
    assert!(
        shapes_strong * 33 < pixels,
        "сильно отличается {shapes_strong} пикселей из {pixels}"
    );
    // Карта солнца (8.20в) действует, но кадр не ломает. Тени по ней жёсткие там, где
    // свет и правда проходит: мягкие тени лучами (SDF) темнят и точки рядом с
    // заслоняющим, поэтому внутри полой коробки по карте светлее (проверено на
    // процессоре жёсткими лучами по формам: там светло). На этом виде около 6 %.
    assert!(by_map > 0, "карта теней солнца не действует");
    assert!(
        map_strong * 10 < pixels,
        "карта солнца сильно меняет {map_strong} пикселей из {pixels}"
    );
}

/// Сплошные материалы на треугольниках (Мт.4): в режиме «треугольники» формы сцены
/// «материалы» рисуются сетками, а деталь, в осях которой лежит кусок материала,
/// находится среди заменителей для теней. Рисунок тот же, что лучами: кольца и сучки
/// на месте, а не в осях мира.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn solid_materials_on_triangles_look_like_rays() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let space = include_str!("../../../../scenes/3d/materials.rspace").replacen(
        "camera: Some((eye: (0.2, 1.7, 3.6), look_at: (0.0, 0.35, -0.6)))",
        "camera: Some((eye: (-0.9, 0.9, 2.1), look_at: (-0.9, 0.1, 0.8)))",
        1,
    );
    let scene = HeadlessScene {
        msaa: Msaa::X4,
        time: 0.0,
        files: reyvec_gpu::UserFiles {
            space: Some(space.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
        ..hollow_side()
    };
    let errors = validation_error_count();
    EXACT_NEAR_AO.set(true);
    NO_SHADOW_MAPS.set(true);
    let rays = render_headless(&options, &scene);
    TRIANGLES.set(true);
    let triangles = render_headless(&options, &scene);
    TRIANGLES.set(false);
    NO_SHADOW_MAPS.set(false);
    EXACT_NEAR_AO.set(false);
    let (rays, triangles) = (
        rays.expect("кадр лучами"),
        triangles.expect("кадр треугольниками"),
    );
    assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
    let stats = triangles.space_stats.expect("числа кадра 3D");
    assert!(
        stats.shape_meshes.is_some_and(|(n, _)| n > 0),
        "сетки построены"
    );
    if let Ok(dir) = std::env::var("REYVEC_PATH_DUMP") {
        let _ = std::fs::write(format!("{dir}/materials-rays.rgba"), &rays.image.rgba);
        let _ = std::fs::write(
            format!("{dir}/materials-triangles.rgba"),
            &triangles.image.rgba,
        );
    }
    let pixels = (scene.width * scene.height) as usize;
    let strong = rays
        .image
        .rgba
        .chunks(4)
        .zip(triangles.image.rgba.chunks(4))
        .filter(|(a, b)| {
            a.iter()
                .zip(b.iter())
                .take(3)
                .map(|(x, y)| u32::from(x.abs_diff(*y)))
                .sum::<u32>()
                > 48
        })
        .count();
    let (changed, worst, mean) = image_diff(&rays.image, &triangles.image);
    eprintln!(
        "материалы треугольниками: отличается {changed} из {pixels} (сильно {strong}), \
         средняя {mean:.3}, худшая {worst}"
    );
    // Сильно отличаются только края и дно выреза (тень в нём от сетки другая): на
    // lavapipe 1,2 % и средняя 1,4. Без поиска детали среди заменителей кусок в осях
    // мира — 4,8 % и средняя 7,5.
    assert!(
        strong * 40 < pixels,
        "сильно отличается {strong} из {pixels}"
    );
    assert!(mean < 3.0, "средняя разница {mean:.2}");
}

/// Ящики завода вблизи (снимок Романа, 8.20к): в режиме «треугольники» на гранях,
/// видных вскользь, нормаль сетки переворачивалась внутрь, и куски граней чернели.
/// Тёмных пикселей на ящике не больше, чем у лучей.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn triangles_boxes_have_no_black_wedges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let space = include_str!("../../../../scenes/3d/factory.rspace").replacen(
        "camera: Some((eye: (0.0, 22.0, 30.0), look_at: (0.0, 0.0, 2.0))),",
        "camera: Some((eye: (-3.3, 1.8, 19.2), look_at: (-1.785, 0.676, 16.867))),",
        1,
    );
    assert!(
        space.contains("-3.3, 1.8"),
        "камера завода в файле сменилась"
    );
    let scene = HeadlessScene {
        width: 960,
        height: 505,
        time: 1.0,
        shader_error: false,
        scene: DemoScene::Space,
        msaa: Msaa::X4,
        perceptual_edges: false,
        fill: reyvec_gpu::FillMode::default(),
        zoom: false,
        files: reyvec_gpu::UserFiles {
            space: Some(space.into()),
            space_dir: Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d").into()),
            ..Default::default()
        },
    };
    // Ящик в кадре 960×505 и почти чёрные пиксели на нём.
    let dark = |image: &FrameImage| {
        let mut count = 0;
        for y in 205..315 {
            for x in 450..575 {
                let i = (y * image.width as usize + x) * 4;
                if image.rgba[i..i + 3].iter().all(|&c| c < 25) {
                    count += 1;
                }
            }
        }
        count
    };
    let rays = render_headless(&options, &scene).expect("кадр лучами");
    TRIANGLES.set(true);
    let triangles = render_headless(&options, &scene);
    TRIANGLES.set(false);
    let triangles = triangles.expect("кадр треугольниками");
    let (rays, triangles) = (dark(&rays.image), dark(&triangles.image));
    eprintln!("ящик завода: тёмных пикселей лучами {rays}, треугольниками {triangles}");
    assert!(
        triangles <= rays + 20,
        "лучами {rays}, треугольниками {triangles}"
    );
}

/// Затенение в углах только по полю в режиме «треугольники» (8.20г) меняет картинку
/// чуть-чуть, как «углы из поля» у лучей (`ao_from_field_stays_close`).
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn triangles_ao_from_field_stays_close() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    TRIANGLES.set(true);
    let field = render_headless(&options, &hollow_side());
    EXACT_NEAR_AO.set(true);
    let exact = render_headless(&options, &hollow_side());
    EXACT_NEAR_AO.set(false);
    TRIANGLES.set(false);
    let field = field.expect("кадр с углами из поля");
    let exact = exact.expect("кадр с углами по формам");
    let (changed, worst, mean) = image_diff(&exact.image, &field.image);
    eprintln!(
        "углы треугольниками из поля: {changed} пикселей, наибольшая {worst}, средняя {mean:.3}"
    );
    let total = exact.image.rgba.len() / 4;
    assert!(changed > 0, "углы из поля не действуют");
    assert!(
        changed * 20 < total,
        "отличаются {changed} пикселей из {total}"
    );
    assert!(mean < 1.0, "средняя разница {mean}");
}

/// Сглаживание 3D по картинке (8.12а): без ошибок Vulkan в полном и половинном
/// разрешении, прямо в окно и через кадр сцены; у большинства пикселей, где лучи краёв
/// меняют кадр (против кадра, где лучи краёв берут середину пикселя), сглаживание по
/// картинке сдвигает цвет к лучам, а меняет оно не намного больше пикселей, чем лучи.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn post_aa_is_closer_to_ray_edges() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let mut scene = hollow_side();
    (scene.width, scene.height) = (641, 361);
    for (scale, direct) in [
        (reyvec_gpu::SpaceScale::Full, true),
        (reyvec_gpu::SpaceScale::Full, false),
        (reyvec_gpu::SpaceScale::Half, true),
    ] {
        SPACE_SCALE.set(scale);
        NO_DIRECT.set(!direct);
        let errors = validation_error_count();
        let rays = render_headless(&options, &scene);
        EDGE_PROBE.set(reyvec_gpu::EdgeProbe::NoSubRays);
        let rough = render_headless(&options, &scene);
        EDGE_PROBE.set(reyvec_gpu::EdgeProbe::Off);
        POST_AA.set(true);
        let post = render_headless(&options, &scene);
        POST_AA.set(false);
        NO_DIRECT.set(false);
        SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
        let rays = rays.expect("кадр с лучами краёв");
        let rough = rough.expect("кадр без доп. лучей");
        let post = post.expect("кадр со сглаживанием по картинке");
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let (rough_changed, _, rough_mean) = image_diff(&rays.image, &rough.image);
        let (post_changed, post_worst, post_mean) = image_diff(&rays.image, &post.image);
        let (smoothed, _, _) = image_diff(&rough.image, &post.image);
        eprintln!(
            "{}, {}: без сглаживания — отличается {rough_changed} пикселей, средняя \
             {rough_mean:.3}; по картинке — {post_changed}, средняя {post_mean:.3}, \
             худшая {post_worst}; по картинке изменено {smoothed}",
            scale.title(),
            if direct {
                "прямо в окно"
            } else {
                "через сцену"
            },
        );
        assert!(smoothed > 0, "сглаживание по картинке ничего не изменило");
        // Средняя разница — плохая мера: сглаживание по картинке смешивает цвет иначе,
        // чем лучи (на глаз ступеньки так же сглажены, но смесь у края другая). Мера —
        // доля пикселей, где лучи меняют кадр, а сглаживание по картинке сдвигает цвет к
        // лучам.
        let toward = rough
            .image
            .rgba
            .chunks(4)
            .zip(post.image.rgba.chunks(4))
            .zip(rays.image.rgba.chunks(4))
            .filter(|((r, p), t)| {
                let d = |a: &[u8]| -> u32 {
                    a.iter()
                        .zip(t.iter())
                        .take(3)
                        .map(|(x, y)| u32::from(x.abs_diff(*y)))
                        .sum()
                };
                d(r) > 6 && d(p) < d(r)
            })
            .count();
        let rough_edges = rough
            .image
            .rgba
            .chunks(4)
            .zip(rays.image.rgba.chunks(4))
            .filter(|(r, t)| {
                r.iter()
                    .zip(t.iter())
                    .take(3)
                    .map(|(x, y)| u32::from(x.abs_diff(*y)))
                    .sum::<u32>()
                    > 6
            })
            .count();
        eprintln!("ближе к лучам {toward} из {rough_edges} пикселей, где лучи меняют кадр");
        assert!(toward * 2 > rough_edges, "{toward} из {rough_edges}");
        if scale == reyvec_gpu::SpaceScale::Full {
            // Меняются только пиксели у краёв: их не больше, чем пикселей, где лучи
            // краёв что-то меняют, с запасом на соседей ступенек.
            assert!(
                smoothed <= rough_changed * 3,
                "{smoothed} > 3 × {rough_changed}"
            );
        }
    }
}

/// Прямой вывод «3D» в окно (7.20а): кадр без картинки сцены с MSAA и без прохода
/// «сцена» тот же, что через неё, — в полном разрешении 3D и в половинном, с MSAA и без.
/// Отличия только от округления цвета в кадре сцены (компактный формат B10G11R11):
/// почти у каждого пикселя на ступень, не больше чем на 3 из 255 (lavapipe). Прямой
/// вывод этого округления не делает.
#[test]
#[ignore = "нужен драйвер Vulkan"]
fn space_direct_output_matches_scene_pass() {
    let options = GpuOptions {
        validation: true,
        gpu: None,
    };
    let mut scene = hollow_side();
    (scene.width, scene.height) = (641, 361);
    for (scale, msaa) in [
        (reyvec_gpu::SpaceScale::Full, Msaa::Off),
        (reyvec_gpu::SpaceScale::Full, Msaa::X2),
        (reyvec_gpu::SpaceScale::Half, Msaa::X2),
    ] {
        scene.msaa = msaa;
        SPACE_SCALE.set(scale);
        let errors = validation_error_count();
        let direct = render_headless(&options, &scene);
        NO_DIRECT.set(true);
        let old = render_headless(&options, &scene);
        NO_DIRECT.set(false);
        SPACE_SCALE.set(reyvec_gpu::SpaceScale::Full);
        let (direct, old) = (direct.expect("прямой вывод"), old.expect("через сцену"));
        assert_eq!(validation_error_count(), errors, "ошибки проверки Vulkan");
        let (changed, worst, mean) = image_diff(&old.image, &direct.image);
        eprintln!(
            "{} {msaa:?}: отличается {changed} пикселей, наибольшая разница {worst}, \
             средняя {mean:.3}",
            scale.title()
        );
        for (name, img) in [("прямой", &direct), ("через сцену", &old)] {
            if let Some(t) = &img.gpu_timings {
                eprintln!("  {name}: {}", t.describe());
            }
        }
        assert!(worst <= 4, "{}: наибольшая разница {worst}", scale.title());
        assert!(mean < 1.5, "{}: средняя разница {mean:.3}", scale.title());
        // Пути и правда разные: у прямого вывода нет прохода «сцена», у прежнего — есть.
        for (img, want) in [(&direct, false), (&old, true)] {
            if let Some(t) = &img.gpu_timings {
                let names: Vec<_> = t.passes.iter().map(|p| p.name).collect();
                assert_eq!(names.contains(&"сцена"), want, "проходы: {names:?}");
            }
        }
    }
}
