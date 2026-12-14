use super::*;
use glam::Vec3;
use reyvec_sdf::shape3d::compile_parts;

fn models() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models")
}

/// Точки в коробке модели и вокруг: сетка 9³ с запасом.
fn samples(lo: Vec3, hi: Vec3) -> Vec<Vec3> {
    let pad = (hi - lo) * 0.1 + Vec3::splat(0.01);
    let (lo, hi) = (lo - pad, hi + pad);
    let mut out = Vec::new();
    for i in 0..9 {
        for j in 0..9 {
            for k in 0..9 {
                let t = Vec3::new(i as f32, j as f32, k as f32) / 8.0;
                out.push(lo + (hi - lo) * t);
            }
        }
    }
    out
}

/// Все модели репозитория (кроме нагрузочных стенда) пекутся, а глина говорит, что её
/// пока не пекут. Готовая модель даёт то же поле, что исходник в движке, — модель в игре
/// и в редакторе совпадает.
#[test]
fn repo_models_cook_to_the_same_field() {
    let all: Vec<PathBuf> = models_in(&models())
        .into_iter()
        .filter(|p| !p.to_string_lossy().contains("bench"))
        .collect();
    assert!(all.len() >= 10, "{all:?}");
    let mut cooked = 0;
    for path in &all {
        let result = cook(path);
        let text = std::fs::read_to_string(path).unwrap();
        if text.contains("Clay(") {
            let e = result.unwrap_err();
            assert!(e.contains("глина"), "{e}");
            continue;
        }
        let c = result.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (shape, hash, _) = resolve(path).unwrap();
        assert_eq!(c.model.source_hash, hash);
        let engine = compile_parts(&shape).unwrap();
        assert_eq!(c.model.parts.len(), engine.len(), "{}", c.report.name);
        // Через файл: байты → модель → программы.
        let back = RModel::from_bytes(&c.model.to_bytes()).unwrap();
        assert_eq!(back, c.model);
        let (lo, hi) = shape.bounds_box().unwrap();
        for p in samples(lo, hi) {
            let want = engine
                .iter()
                .map(|e| e.distance(p).0)
                .fold(f32::MAX, f32::min);
            let got = back
                .parts
                .iter()
                .map(|e| e.program().distance(p).0)
                .fold(f32::MAX, f32::min);
            assert_eq!(want.to_bits(), got.to_bits(), "{} в {p}", c.report.name);
        }
        let mesh = back.mesh.as_ref().expect("сетка есть");
        assert!(mesh.triangle_count() > 20, "{}", c.report.line());
        assert!(c.report.mesh_error_mm < 10.0, "{}", c.report.line());
        assert!(c.report.line().contains(&c.report.name));
        cooked += 1;
    }
    assert!(cooked >= 10);
}

/// Отпечаток следит за исходником и за моделью, на которую он ссылается.
#[test]
fn freshness_follows_the_source() {
    let dir = std::env::temp_dir().join(format!("reyvec-cook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models/полка")).unwrap();
    let inner = dir.join("models/полка/ведро.rshape");
    std::fs::copy(models().join("кузница/ведро.rshape"), &inner).unwrap();
    let outer = dir.join("models/полка/два.rshape");
    std::fs::write(
        &outer,
        r#"(format: "reyvec-shape", version: 1, materials: [],
            shape: Union(shapes: [
                Use(model: "полка/ведро"),
                Move(at: (0.5, 0.0, 0.0), shape: Use(model: "полка/ведро")),
            ]))"#,
    )
    .unwrap();
    assert!(!is_fresh(&outer).unwrap(), "готовой модели ещё нет");
    let c = cook(&outer).unwrap();
    assert_eq!(c.report.name, "полка/два");
    std::fs::write(output_path(&outer), c.model.to_bytes()).unwrap();
    assert_eq!(output_path(&outer), dir.join("models/полка/два.rmodel"));
    assert!(is_fresh(&outer).unwrap());
    // Поменяли ведро — готовая «два» устарела.
    let text = std::fs::read_to_string(&inner).unwrap();
    std::fs::write(&inner, text.replacen("0.30", "0.40", 1)).unwrap();
    assert!(!is_fresh(&outer).unwrap());
    // Испорченная готовая модель — не свежая, а не ошибка.
    std::fs::write(output_path(&outer), "мусор").unwrap();
    assert!(!is_fresh(&outer).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_come_from_the_models_folder() {
    let (root, name) = model_name(Path::new("игра/models/склад/стеллаж.rshape")).unwrap();
    assert_eq!(
        (root.as_path(), name.as_str()),
        (Path::new("игра"), "склад/стеллаж")
    );
    assert!(model_name(Path::new("где-то/стеллаж.rshape")).is_none());
    assert_eq!(
        output_path(Path::new("m/старая.shape.ron")),
        Path::new("m/старая.rmodel")
    );
    assert!(
        cook(Path::new("где-то/стеллаж.rshape"))
            .unwrap_err()
            .contains("models")
    );
}
