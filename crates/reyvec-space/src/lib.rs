//! Сцена «3D» (шаг Д.7в, `docs/engine-modules.md`): файл сцены (RON), описание сцены для
//! рисования [`SpaceScene`] и кадр [`SpaceFrame`], отсев по взгляду ([`view3d`]).
//!
//! Сцена «3D» собирается из форм (`reyvec-sdf`) и земли (`reyvec-terrain`), поэтому живёт
//! отдельно от обоих: математика форм не знает про землю. Файл читает мир игры
//! (`reyvec_scene::Game3d::load`), графика получает сцену готовой.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

/// Окончание файла сцены 3D: `factory.rspace` (внутри — RON).
pub const EXT: &str = "rspace";
/// Прежнее окончание; движок читает и его.
pub const OLD_EXT: &str = "ron";

/// Файл с таким именем — сцена 3D (новое окончание или старое).
pub fn is_space_file(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case(OLD_EXT))
}

pub mod block_solids;
pub mod block_world;
pub mod brush;
pub mod effects;
pub mod interiors;
pub mod models;
pub mod space_file;
pub mod stage;
pub mod terrain_chunks;
pub mod terrain_mesh;
/// Отсев по взгляду живёт с кадром (Ар.5д).
pub use reyvec_space_draw::view3d;
#[cfg(test)]
mod view3d_tests;

/// Правка земли сцены (10.17), для [`SpaceScene::edit_terrain`].
pub use reyvec_terrain::{Brush, HeightMap, TerrainEdit};
pub use space_file::{
    Belt3Entry, BodyEntry, Button3Entry, Camera3Entry, CameraBox, Door3Entry, DrawBy, Hand,
    Hero3Entry, HeroModel3, Hinge3Entry, Limb3Entry, MAX_MARK_HOLES, MarkKind, MeshPlace, ModelTop,
    Motor3Entry, Npc3Act, Npc3Entry, ObjectEntry, ObjectPlace, ScreenFace, ScreenHit, Sight,
    SoundZone3, SoundZoneEntry, SpaceFrame, SpaceMark, SpaceMotion, SpaceScene, Spawn3Entry,
    SpawnPool, Spot3Entry, StreamPart, Wire3Entry, Zone3Entry, screen_file,
};
pub use stage::{BlastSpot, SpaceDraw, SpaceLook, SpaceStage, StageView};

#[cfg(test)]
mod sdf_tests;
