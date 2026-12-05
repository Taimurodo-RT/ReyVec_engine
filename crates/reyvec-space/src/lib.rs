//! Сцена «3D» (шаг Д.7в, `docs/engine-modules.md`): файл сцены (RON), описание сцены для
//! рисования [`SpaceScene`] и кадр [`SpaceFrame`], отсев по взгляду ([`view3d`]).
//!
//! Сцена «3D» собирается из форм (`reyvec-sdf`) и земли (`reyvec-terrain`), поэтому живёт
//! отдельно от обоих: математика форм не знает про землю. Файл читает мир игры
//! (`reyvec_scene::Game3d::load`), графика получает сцену готовой.

pub mod space_file;
pub mod view3d;

/// Правка земли сцены (10.17), для [`SpaceScene::edit_terrain`].
pub use reyvec_terrain::{Brush, TerrainEdit};
pub use space_file::{
    Belt3Entry, BodyEntry, Button3Entry, Button3Mode, Door3Entry, Hand, Hinge3Entry, ModelTop,
    Motor3Entry, ObjectEntry, ObjectPlace, ScreenFace, ScreenHit, Sight, Signal3, SpaceFrame,
    SpaceMotion, SpaceScene, Spawn3Entry, SpawnPool, Wire3Action, Wire3Entry,
};

#[cfg(test)]
mod sdf_tests;
