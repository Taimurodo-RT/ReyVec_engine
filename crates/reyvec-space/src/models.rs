//! Модели glTF сцены через хранилище файлов (Ар.4г).
//!
//! Разбор glTF — около трёх четвертей перечитывания большой сцены (Bistro: 2.65 из
//! 3.5 с на 5080-ПК), а при сохранении сцены модели обычно не меняются. Поэтому файл
//! модели читается один раз и лежит в хранилище, пока не поменялся он сам, его записка
//! с настройками (`.rset`: куда смотрит верх) или внешние буферы и картинки.
//!
//! Когда хранилище забывает модель: после того как новая сцена прочитана и принята, мир
//! зовёт [`forget_unused`]; модели, которых новая сцена не брала, уходят. Кто их ещё
//! держит (прежняя сцена до конца кадра), держит и дальше.

use std::path::Path;

use reyvec_assets::{Assets, LoadCx, LoadError, Loader};
use reyvec_sdf::model3d::{Model, external_files, from_bytes_turned};

/// Читатель файла glTF (`.glb`, `.gltf`) в размере 1, с поворотом из записки.
#[derive(Default)]
pub struct GltfLoader;

impl Loader for GltfLoader {
    type Out = Model;

    fn load(&self, bytes: &[u8], cx: &mut LoadCx<'_>) -> Result<Model, LoadError> {
        let path = cx.path().to_owned();
        let dir = cx.dir().to_owned();
        cx.depend(&reyvec_files::import::note_path(&path));
        let z_up = z_up(&path).map_err(|e| LoadError::new(&path, e))?;
        for file in external_files(bytes, Some(&dir)) {
            cx.depend(&file);
        }
        from_bytes_turned(bytes, Some(&dir), 1.0, z_up).map_err(|e| LoadError::new(&path, e))
    }
}

/// Смотрит ли верх файла по оси Z (записка `.rset`, настройка `up: z`).
pub(crate) fn z_up(file: &Path) -> Result<bool, String> {
    use reyvec_files::import::{ImportSettings, Up, settings_of};
    Ok(match settings_of(file)? {
        Some(ImportSettings::Mesh(m)) => m.up == Up::Z,
        _ => false,
    })
}

/// Забыть модели, которых не брала сцена, прочитанная после прошлого вызова.
/// Возвращает, сколько забыто.
pub fn forget_unused(assets: &Assets) -> usize {
    assets.forget_unused_files::<GltfLoader>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SpaceScene;

    /// Сцена, перечитанная с тем же хранилищем, модель заново не разбирает; записка с
    /// поворотом рядом с моделью — разбирает; модели прежней сцены, которых новая не
    /// взяла, забываются.
    #[test]
    fn models_are_parsed_once_until_their_files_change() {
        let src = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenes/3d/models"
        ));
        let dir = std::env::temp_dir().join(format!("reyvec-space-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["crate.glb", "machine.glb"] {
            std::fs::copy(src.join(name), dir.join(name)).unwrap();
        }
        let scene = |file: &str| {
            format!(
                r#"(format: "reyvec-space", version: 1,
                    meshes: [(name: "модель", mesh: Model(file: "{file}"))])"#
            )
        };
        let assets = Assets::with_workers(0);
        let crate_glb = dir.join("crate.glb");
        let first = SpaceScene::parse_with(&scene("crate.glb"), Some(&dir), Some(&assets)).unwrap();
        let version = assets.version::<GltfLoader>(&crate_glb).unwrap();
        let again = SpaceScene::parse_with(&scene("crate.glb"), Some(&dir), Some(&assets)).unwrap();
        assert_eq!(
            assets.version::<GltfLoader>(&crate_glb),
            Some(version),
            "не разбиралась"
        );
        assert_eq!(
            first.frame(0.0).world_meshes(),
            again.frame(0.0).world_meshes()
        );
        // Записка «верх — Z» поворачивает модель: файл разбирается заново.
        std::fs::write(reyvec_files::import::note_path(&crate_glb), "(up: z)").unwrap();
        SpaceScene::parse_with(&scene("crate.glb"), Some(&dir), Some(&assets)).unwrap();
        assert!(assets.version::<GltfLoader>(&crate_glb).unwrap() > version);
        // Новая сцена с другой моделью: после неё ящик забыт, станок — нет.
        assert_eq!(forget_unused(&assets), 0);
        SpaceScene::parse_with(&scene("machine.glb"), Some(&dir), Some(&assets)).unwrap();
        assert_eq!(forget_unused(&assets), 1);
        assert_eq!(assets.files_len::<GltfLoader>(), 1);
        assert!(assets.version::<GltfLoader>(&crate_glb).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
