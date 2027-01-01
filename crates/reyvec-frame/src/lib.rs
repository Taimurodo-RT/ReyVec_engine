//! Договор между миром игры и службами (шаг Д.2, `docs/engine-modules.md`).
//!
//! Мир игры (`reyvec-scene`) каждый шаг выдаёт снимок «что нарисовать» и события «что
//! случилось». Графика, звук и интерфейс читают только их и ничего не знают о том, как
//! мир устроен внутри. Здесь только данные: никаких потоков, файлов и видеокарты.
//!
//! - [`Scene`]: снимок мира 2D, готовый к рисованию, и [`Scene::lerp`] между двумя снимками;
//! - [`GameEvent`]: события игры для звука, частиц и интерфейса;
//! - [`Action`]: действия игрока; [`PlayScript`], [`PlayStep`], [`Accepted`]: игра без окна и смена мира;
//! - [`Signal`], [`WireAction`]: слова логики уровня, одни для плоского уровня и объёма (С.0);
//! - [`Place3`], [`Sheet`]: место в объёме и лист — плоский уровень в объёме (С.0);
//! - [`Collider`], [`Obstacle`]: твёрдое уровня и препятствия для частиц;
//! - [`paint`]: что рисует интерфейс (прямоугольники, буквы, картинки, живые фоны), Ар.5г;
//! - [`PhysicsStats`], [`ScriptInfo`], [`WaterInfo`], [`EarthInfo`]: счётчики для панели.

mod camera;
mod events;
mod geom;
mod input;
mod logic;
pub mod paint;
mod place;
mod play;
mod scene;
mod sound;
mod stats;

pub use camera::{CameraLook, CameraMode, CameraRig, CameraZone};
pub use events::EventCursor;
pub use geom::{Aabb, Collider, Obstacle, ObstacleShape};
pub use input::{Action, GAME_ACTIONS};
pub use logic::{
    Behaviour, ButtonMode, Prop, SPACE_NAME, Signal, StoryLink, WireAction, behaviours_of,
    split_name,
};
pub use place::{Bend, Place3, SECTION_IDS, SHEET_SCALE, Sheet, SheetPart};
pub use play::{Accepted, PlayInput, PlayScript, PlayStep, SceneLoadTime};
pub use scene::{
    Background, Cue, EarthInfo, EffectArg, EffectLook, FlatEffect, FlatEffectFile, GameEvent,
    LightKind, Material, MatterFx, PlayerView, SOUND_EXTENSIONS, Scene, SceneLight, SceneObject,
    ScenePart, ScriptInfo, WaterInfo, is_sound_file,
};
pub use sound::{ACOUSTICS_PRESETS, Acoustics, AcousticsDesc, AcousticsFields};
pub use stats::PhysicsStats;

/// Пределы снимка за кадр: столько света и SDF-объектов (и частей у них) берёт видеокарта
/// (`reyvec-gpu`: `MAX_LIGHTS`, `MAX_OBJECTS`, `MAX_BLOBS`).
pub const MAX_LIGHTS: usize = 16;
pub const MAX_OBJECTS: usize = 16;
pub const MAX_PARTS: usize = 128;

/// Земля для лучей (`reyvec-terrain`, `TerrainRays::words`) — слова раздела, как их читает
/// шейдер `include/terrain.slang`. Слово этого номера в заголовке раздела — где карта
/// текущей воды (10.20): раздел того же вида, который графика приписывает следом при
/// сборке кадра (0 — нет). Графика знает о земле только слова раздела и это слово (Ар.5г).
pub const TERRAIN_FLOW_WORD: usize = 29;
