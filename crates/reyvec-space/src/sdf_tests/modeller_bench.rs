//! Стенд замеров IsoClay (этап С.0, `docs/roadmap/isoclay.md`): тестовые и нагрузочные
//! модели из `scenes/3d/models/bench/` и сцена `scenes/3d/modeller-bench.rspace`.
//! Замер в песочнице ставит камеру по коробке модели, поэтому каждая модель обязана в неё
//! помещаться; число правок в имени нагрузочной модели должно быть правдой.

use reyvec_sdf::shape_model::ModelFile;
use reyvec_sdf::shape3d::{MAX_PROGRAM_WORDS, Shape3, compile_parts, compile_with};
use std::path::{Path, PathBuf};

fn scenes_3d() -> PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d")).to_path_buf()
}

/// Модели стенда по порядку подставок — тот же список, что в шапке сцены.
const MODELS: [&str; 15] = [
    "бочка",
    "растение",
    "здание",
    "механизм",
    "камень",
    "нагрузка-16-гладкая",
    "нагрузка-16-гранёная",
    "нагрузка-64-гладкая",
    "нагрузка-64-гранёная",
    "нагрузка-256-гладкая",
    "нагрузка-256-гранёная",
    "нагрузка-1024-гладкая",
    "нагрузка-1024-гранёная",
    "нагрузка-4096-гладкая",
    "нагрузка-4096-гранёная",
];

/// Примитивов для видеокарты: зеркало удваивает форму, повтор множит её.
fn primitives(s: &Shape3) -> usize {
    match s {
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter().map(primitives).sum()
        }
        Shape3::Subtract { base, cut, .. } => {
            primitives(base) + cut.iter().map(primitives).sum::<usize>()
        }
        Shape3::Move { shape, .. }
        | Shape3::Paint { shape, .. }
        | Shape3::Animate { shape, .. } => primitives(shape),
        Shape3::Mirror { shape, .. } => 2 * primitives(shape),
        Shape3::Repeat { count, shape, .. } => *count as usize * primitives(shape),
        _ => 1,
    }
}

fn read(name: &str) -> (String, ModelFile) {
    let path = scenes_3d()
        .join("models/bench")
        .join(format!("{name}.rshape"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let file = ModelFile::parse(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
    (text, file)
}

#[test]
fn bench_models_fit_their_box_and_compile() {
    let mut table = String::from("\nмодель | примитивов | слов | деталей | целиком\n");
    for name in MODELS {
        let (text, file) = read(name);
        let prims = primitives(&file.shape);
        // Шапка файла называет то же число примитивов.
        assert!(
            text.contains(&format!("примитивов {prims}.")),
            "{name}: в шапке другое число примитивов, а посчитано {prims}"
        );
        if let Some(n) = name
            .strip_prefix("нагрузка-")
            .and_then(|r| r.split('-').next())
        {
            assert_eq!(prims, n.parse::<usize>().unwrap(), "{name}");
        }
        // Коробка стенда: x и z от -1 до 1, y от 0 до 2 (запас на плавный шов).
        let (lo, hi) = file.shape.bounds_box().expect("модель конечна");
        assert!(
            lo.x >= -1.05 && lo.z >= -1.05 && lo.y >= -0.05,
            "{name}: низ {lo}"
        );
        assert!(
            hi.x <= 1.05 && hi.z <= 1.05 && hi.y <= 2.05,
            "{name}: верх {hi}"
        );
        // С делением на детали (как в игре сейчас) собирается каждая модель.
        let parts = compile_parts(&file.shape).unwrap_or_else(|e| panic!("{name}: {e}"));
        let words: usize = parts.iter().map(|p| p.words.len()).sum();
        let whole = match compile_with(&file.shape, true) {
            Ok(p) => format!("да, {} слов", p.words.len()),
            Err(e) => format!("нет: {e}"),
        };
        table.push_str(&format!(
            "{name} | {prims} | {words} | {} | {whole}\n",
            parts.len()
        ));
    }
    // Таблица для docs/roadmap/isoclay.md: cargo test -p reyvec-space bench -- --nocapture.
    println!("{table}");
}

/// Модель больше предела слов программы целиком не собирается: без деталей-предметов
/// (флажок на панели) её подставка пуста. Это ожидаемо и записано в таблице С.0.
#[test]
fn biggest_bench_models_need_parts() {
    let (_, file) = read("нагрузка-4096-гладкая");
    assert!(compile_with(&file.shape, true).is_err());
    let parts = compile_parts(&file.shape).unwrap();
    assert!(parts.len() > 1);
    assert!(parts.iter().all(|p| p.words.len() <= MAX_PROGRAM_WORDS));
}

#[test]
fn bench_scene_has_one_stand_per_model() {
    let dir = scenes_3d();
    let text = std::fs::read_to_string(dir.join("modeller-bench.rspace")).unwrap();
    let scene = crate::SpaceScene::parse_in(&text, Some(&dir)).unwrap();
    let frame = scene.frame(0.0);
    // Пол, потом пара «подставка, модель» на каждую модель.
    assert_eq!(frame.shapes.len(), 1 + 2 * MODELS.len());
    for (k, name) in MODELS.iter().enumerate() {
        // Подставки через 10 м вдоль X: так их ищет замер в песочнице
        // (`STATION_STEP` в apps/sandbox/src/isoclay_bench.rs).
        let x = match k {
            0 => "0.0".to_string(),
            _ => format!("{:.3}", k as f32 * 10.0),
        };
        assert!(
            text.contains(&format!(
                "(name: \"{name}\", material: \"подставка\", at: ({x}, 0.200, 0.0), shape: Use(model: \"bench/{name}\"))"
            )),
            "{name}: нет на подставке {}",
            k + 1
        );
    }
}

/// Кирпичи 8³ стенда (С.0в): сколько кирпичей задевает одна правка, сколько деталей в
/// списке кирпича, сколько стоит кирпич на процессоре, и выигрыш списков правок по
/// тайлам 16×16 (кадр 1920×1080, те же четыре точки камеры, что у замера в песочнице).
/// Долго; цифры для `docs/roadmap/isoclay.md`:
/// `cargo test --release -p reyvec-space bench_bricks -- --ignored --nocapture`.
#[test]
#[ignore]
fn bench_bricks_table() {
    use glam::Vec3;
    use reyvec_sdf::Camera3D;
    use reyvec_sdf::model_bricks::{bake_brick, brick_stats, edit_boxes, tile_lists};
    // Шаг решётки: 256 точек на 2 м коробки модели, кирпич — 7 клеток ≈ 5,5 см.
    let voxel = 2.0 / 256.0;
    let views = [
        (35.0f32, 20.0f32, 1.0f32),
        (125.0, 8.0, 1.0),
        (240.0, 60.0, 1.0),
        (320.0, 15.0, 0.5),
    ];
    let cameras: Vec<Camera3D> = views
        .iter()
        .map(|&(az, el, share)| {
            let (az, el) = (az.to_radians(), el.to_radians());
            let target = Vec3::new(0.0, 1.0, 0.0);
            let dir = Vec3::new(el.cos() * az.sin(), el.sin(), el.cos() * az.cos());
            Camera3D::looking_at(target + dir * 3.4 * share, target)
        })
        .collect();
    let mut table = String::from(
        "\nмодель | правок | кирпичей | на правку ср. / макс | деталей в кирпиче | кирпич на ЦП, мкс | правок на тайл | примитивов на шаг сейчас\n",
    );
    for name in MODELS {
        let (_, file) = read(name);
        let (stats, model, grid, bricks) = brick_stats(&file.shape, voxel).unwrap();
        // Время кирпича: каждый 1 из N, чтобы взять около 300 кирпичей.
        let step = (bricks.len() / 300).max(1);
        let started = std::time::Instant::now();
        let mut baked = 0usize;
        let mut sum = 0u64;
        for b in bricks.iter().step_by(step) {
            sum += bake_brick(&model, &grid, b)
                .iter()
                .map(|&v| u64::from(v))
                .sum::<u64>();
            baked += 1;
        }
        let us = started.elapsed().as_secs_f64() * 1e6 / baked.max(1) as f64;
        std::hint::black_box(sum);
        let boxes = edit_boxes(&file.shape);
        let tiles: f64 = cameras
            .iter()
            .map(|c| tile_lists(&boxes, c, 1920, 1080, 16).0)
            .sum::<f64>()
            / cameras.len() as f64;
        // Примитивов на шаг луча сейчас (с границами частей), если модель собирается
        // одной программой: лучи 96×54 с каждой точки.
        let now = match compile_with(&file.shape, true) {
            Ok(p) => {
                let (mut prims, mut steps) = (0usize, 0usize);
                for c in &cameras {
                    for y in 0..54 {
                        for x in 0..96 {
                            let s = [(x as f32 + 0.5) / 48.0 - 1.0, (y as f32 + 0.5) / 27.0 - 1.0];
                            let (o, d) = c.ray(s, 16.0 / 9.0);
                            let mut t = 0.0;
                            for _ in 0..96 {
                                let ((dist, _), n) = p.distance_counted(o + d * t);
                                prims += n;
                                steps += 1;
                                if dist < 1e-3 || t > 8.0 {
                                    break;
                                }
                                t += dist;
                            }
                        }
                    }
                }
                format!("{:.1}", prims as f64 / steps.max(1) as f64)
            }
            Err(_) => "не собирается".into(),
        };
        table.push_str(&format!(
            "{name} | {} | {} | {:.1} / {} | {:.1} | {us:.0} | {tiles:.1} | {now}\n",
            stats.edits, stats.surface, stats.per_edit_mean, stats.per_edit_max, stats.list_mean
        ));
    }
    println!("{table}");
}
