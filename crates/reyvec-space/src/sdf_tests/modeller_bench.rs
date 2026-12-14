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
