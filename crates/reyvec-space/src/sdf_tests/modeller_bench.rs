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

/// Кирпичи со своими списками правок (С.0ж, `reyvec_sdf::brick_lists`): сколько работы у
/// лучей с кирпичами против сегодняшней программы, сколько разных программ и слов, и
/// точность в полосе. Лучи 96×54 с тех же четырёх точек, что у замера в песочнице.
/// Долго; цифры для `docs/roadmap/isoclay.md`:
/// `cargo test --release -p reyvec-space bench_brick_lists -- --ignored --nocapture`.
#[test]
#[ignore]
fn bench_brick_lists_table() {
    use glam::Vec3;
    use reyvec_sdf::Camera3D;
    use reyvec_sdf::brick_lists::BrickLists;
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
    // Лучи по полю `field`: (примитивов, шагов, лучей с попаданием).
    let march = |field: &dyn Fn(Vec3) -> (f32, usize)| {
        let (mut prims, mut steps, mut hits) = (0usize, 0usize, 0usize);
        for c in &cameras {
            for y in 0..54 {
                for x in 0..96 {
                    let s = [(x as f32 + 0.5) / 48.0 - 1.0, (y as f32 + 0.5) / 27.0 - 1.0];
                    let (o, d) = c.ray(s, 16.0 / 9.0);
                    let mut t = 0.0;
                    for _ in 0..160 {
                        let (dist, n) = field(o + d * t);
                        prims += n;
                        steps += 1;
                        if dist < 1e-3 {
                            hits += 1;
                            break;
                        }
                        if t > 8.0 {
                            break;
                        }
                        t += dist;
                    }
                }
            }
        }
        (prims, steps, hits)
    };
    let side: f32 = std::env::var("BRICK_SIDE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.055);
    let reach = side
        * std::env::var("BRICK_REACH")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.5);
    let mut table = format!(
        "\nкирпич {:.1} см, полоса {:.1} см\nмодель | правок | примитивов на луч сейчас | с кирпичами | шагов на луч сейчас / с кирпичами | списков | слов (программа + списки) | длиннейший список, команд | ошибка в полосе, мм | сборка, мс\n",
        side * 100.0,
        reach * 100.0
    );
    for name in MODELS {
        let (_, file) = read(name);
        let edits = primitives(&file.shape);
        let started = std::time::Instant::now();
        let lists = BrickLists::build(&file.shape, side, reach).unwrap();
        let build_ms = started.elapsed().as_secs_f64() * 1e3;
        let (bp, bs, bh) = march(&|p| lists.distance_counted(p));
        let rays = (cameras.len() * 96 * 54) as f64;
        // Сегодня: одной программой с границами частей, а если не собирается — деталями
        // (луч считает детали, в чью коробку попала точка, иначе ближайшую).
        let now = match compile_with(&file.shape, true) {
            Ok(p) => march(&|q| {
                let ((d, _), n) = p.distance_counted(q);
                (d, n)
            }),
            Err(_) => {
                let parts = compile_parts(&file.shape).unwrap();
                march(&|q| {
                    let mut best = f32::MAX;
                    let mut n = 0;
                    for part in &parts {
                        let inside = part
                            .bounds_box
                            .is_none_or(|(lo, hi)| q.cmpge(lo).all() && q.cmple(hi).all());
                        if inside {
                            let ((d, _), k) = part.distance_counted(q);
                            best = best.min(d);
                            n += k;
                        }
                    }
                    if best == f32::MAX {
                        let near = parts
                            .iter()
                            .min_by(|a, b| {
                                let da = a.bounds.map_or(0.0, |(c, r)| (q - c).length() - r);
                                let db = b.bounds.map_or(0.0, |(c, r)| (q - c).length() - r);
                                da.total_cmp(&db)
                            })
                            .unwrap();
                        let ((d, _), k) = near.distance_counted(q);
                        best = d;
                        n += k;
                    }
                    (best, n)
                })
            }
        };
        let (np, ns, nh) = now;
        // Точность: точки в коробке модели, где поле модели в полосе.
        let full = compile_parts(&file.shape).unwrap();
        let model = |q: Vec3| {
            full.iter()
                .map(|p| p.distance(q).0)
                .fold(f32::MAX, f32::min)
        };
        let (lo, hi) = file.shape.bounds_box().unwrap();
        let mut err = 0.0f32;
        let n = 24;
        for i in 0..n * n * n {
            let t = Vec3::new(
                (i % n) as f32 + 0.37,
                ((i / n) % n) as f32 + 0.61,
                (i / (n * n)) as f32 + 0.13,
            ) / n as f32;
            let q = lo + (hi - lo) * t;
            let want = model(q);
            if want.abs() < reach * 0.9 {
                err = err.max((lists.distance_counted(q).0 - want).abs());
            }
        }
        let most = lists.longest();
        let own = reyvec_sdf::shape3d::compile_long(&file.shape, false)
            .unwrap()
            .words
            .len();
        assert_eq!(lists.program.words.len(), own, "{name}: списки не выборка");
        table.push_str(&format!(
            "{name} | {edits} | {:.0} | {:.0} | {:.1} / {:.1} | {} | {} | {most} | {:.3} | {build_ms:.0}  (попаданий {nh} / {bh})\n",
            np as f64 / rays,
            bp as f64 / rays,
            ns as f64 / rays,
            bs as f64 / rays,
            lists.lists.len(),
            lists.words(),
            err * 1000.0,
        ));
    }
    // Упаковка для сцены (все размеры кирпичей): весь стенд должен влезть в буфер сцены
    // (4 М слов, `MAX_WORDS` в `reyvec-gpu/src/space.rs`) с запасом на остальное.
    let mut total = 0;
    for name in MODELS {
        let (_, file) = read(name);
        let p = reyvec_sdf::brick_lists::scene_program(&file.shape).expect(name);
        table.push_str(&format!("{name}: упаковка {} слов\n", p.words.len()));
        total += p.words.len();
    }
    table.push_str(&format!("весь стенд: {total} слов\n"));
    println!("{table}");
    assert!(total < 3_000_000, "стенд кирпичами: {total} слов");
}

/// Кирпичи со списками (С.0ж) на моделях стенда: поле кирпичей равно полю модели в
/// полосе, за полосой не больше его, и каждый список — выборка из программы модели.
#[test]
fn brick_lists_match_bench_models() {
    use glam::Vec3;
    use reyvec_sdf::brick_lists::BrickLists;
    for name in ["бочка", "механизм", "нагрузка-64-гладкая"] {
        let (_, file) = read(name);
        let (side, reach) = (0.055, 0.0275);
        let lists = BrickLists::build(&file.shape, side, reach).unwrap();
        let full = reyvec_sdf::shape3d::compile_long(&file.shape, false).unwrap();
        assert_eq!(lists.program.words.len(), full.words.len(), "{name}");
        let (lo, hi) = file.shape.bounds_box().unwrap();
        let n = 18;
        for i in 0..n * n * n {
            let t = Vec3::new(
                (i % n) as f32 + 0.37,
                ((i / n) % n) as f32 + 0.61,
                (i / (n * n)) as f32 + 0.13,
            ) / n as f32;
            let p = lo - Vec3::splat(0.1) + (hi - lo + Vec3::splat(0.2)) * t;
            let want = full.distance(p).0;
            let got = lists.distance_counted(p).0;
            if want.abs() < reach * 0.99 {
                assert!(
                    (got - want).abs() < 1e-4,
                    "{name} в {p}: {got} против {want}"
                );
            } else if want > 0.0 {
                assert!(got <= want + 1e-4, "{name}: шаг больше расстояния в {p}");
            }
        }
    }
}
