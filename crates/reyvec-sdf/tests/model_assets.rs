//! Модели `.rshape` через хранилище файлов (Ар.4а): одна модель на много сцен
//! разбирается один раз, правка файла на диске видна при следующем чтении сцены.

use std::path::{Path, PathBuf};

use reyvec_assets::Assets;
use reyvec_sdf::shape_model::{ModelLoader, Resolver};
use reyvec_sdf::shape3d::Shape3;

fn model(radius: f32) -> String {
    format!(
        "(format: \"reyvec-shape\", version: 1, materials: [(name: \"железо\", color: \"#3a3d42\")], \
         shape: Paint(material: 0, shape: Sphere(radius: {radius})))"
    )
}

fn resolve(dir: &Path, assets: &Assets) -> Shape3 {
    let mut materials = Vec::new();
    let mut shape: Shape3 = ron::from_str("Use(model: \"шар\")").unwrap();
    Resolver::new(Some(dir), &mut materials)
        .with_assets(assets)
        .resolve(&mut shape)
        .unwrap();
    assert_eq!(materials.len(), 1, "материал модели дописан в список сцены");
    shape
}

#[test]
fn model_is_parsed_once_for_many_scenes_and_again_after_an_edit() {
    let dir = std::env::temp_dir().join(format!("reyvec-sdf-model-assets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).unwrap();
    let file: PathBuf = dir.join("models").join("шар.rshape");
    std::fs::write(&file, model(0.25)).unwrap();

    let assets = Assets::with_workers(0);
    let first = resolve(&dir, &assets);
    let version = assets
        .version::<ModelLoader>(&file)
        .expect("модель в хранилище");
    let second = resolve(&dir, &assets);
    assert_eq!(first, second);
    assert_eq!(
        assets.version::<ModelLoader>(&file),
        Some(version),
        "вторая сцена взяла готовую модель"
    );

    std::fs::write(&file, model(0.5)).unwrap();
    let edited = resolve(&dir, &assets);
    assert_ne!(edited, first, "правка файла видна");
    assert!(assets.version::<ModelLoader>(&file).unwrap() > version);

    // Без хранилища — как раньше: то же дерево.
    let mut materials = Vec::new();
    let mut plain: Shape3 = ron::from_str("Use(model: \"шар\")").unwrap();
    Resolver::new(Some(&dir), &mut materials)
        .resolve(&mut plain)
        .unwrap();
    assert_eq!(plain, edited);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Сетки форм как производные хранилища (Ар.4в): те же сетки, что без хранилища,
/// одинаковые формы — одна сетка, вторая постройка берёт готовое.
#[test]
fn scene_meshes_come_from_the_store_and_are_built_once() {
    use reyvec_sdf::shape_mesh::{
        MeshSettings, ShapeMeshDerive, mesh_shapes_except, mesh_shapes_in,
    };
    let shape = |text: &str| -> Shape3 { ron::from_str(text).unwrap() };
    let shapes = vec![
        shape("Sphere(radius: 0.3)"),
        shape("Move(by: (2.0, 0.0, 0.0), shape: Sphere(radius: 0.3))"),
        shape("Box(size: (0.4, 0.2, 0.3), round: 0.02)"),
    ];
    let settings = MeshSettings {
        max_cell: 0.05,
        min_cells: 12,
        ..MeshSettings::default()
    };
    let plain = mesh_shapes_except(&shapes, &settings, &[]);
    let assets = Assets::with_workers(0);
    let first = mesh_shapes_in(&shapes, &settings, &[], Some(&assets));
    assert_eq!(first.unique, plain.unique);
    assert_eq!(first.unique, 2, "сдвинутый шар — та же сетка");
    assert_eq!(first.triangles, plain.triangles);
    assert_eq!(assets.derived_len::<ShapeMeshDerive>(), 2);
    let second = mesh_shapes_in(&shapes, &settings, &[], Some(&assets));
    for (a, b) in first.meshes.iter().zip(&second.meshes) {
        assert!(
            std::sync::Arc::ptr_eq(a, b),
            "вторая постройка — готовые сетки"
        );
    }
    // Другая сцена: сетки прежней, которых она не просила, забываются.
    mesh_shapes_in(&shapes[2..], &settings, &[], Some(&assets));
    assert_eq!(assets.derived_len::<ShapeMeshDerive>(), 1);
}
