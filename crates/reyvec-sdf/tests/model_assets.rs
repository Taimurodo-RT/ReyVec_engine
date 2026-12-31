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
