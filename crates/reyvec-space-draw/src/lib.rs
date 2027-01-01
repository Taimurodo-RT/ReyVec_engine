//! Кадр сцены «3D» для рисования (Ар.5д).
//!
//! Мир игры (`reyvec-space`: файл сцены, правки скриптов) собирает, графика
//! (`reyvec-gpu`) читает. Здесь только данные и то, что считается по ним самим (отсев
//! по взгляду, где стоит прямоугольник эффекта), — ни файлов сцены, ни их разбора.
//! Так графика не зависит от формата сцены: новое поле в `.rspace` не трогает видеокарту.

pub mod effects;
pub mod frame;
pub mod look;
pub mod terrain;
pub mod view3d;

pub use frame::{
    CameraEntry, MeshFrame, ModelPlace, ModelTop, ScreenFace, Sight, SpaceFrame, WorldScreen,
};
pub use look::{FxPose, SpaceDraw, SpaceLook, StageView, shake_offset};
