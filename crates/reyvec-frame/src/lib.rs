//! Договор между миром игры и службами (шаг Д.2, `docs/engine-modules.md`).
//!
//! Мир игры (`reyvec-scene`) каждый шаг выдаёт снимок «что нарисовать» и события «что
//! случилось». Графика, звук и интерфейс читают только их и ничего не знают о том, как
//! мир устроен внутри. Здесь только данные: никаких потоков, файлов и видеокарты.
//!
//! - [`Scene`]: снимок мира 2D, готовый к рисованию, и [`Scene::lerp`] между двумя снимками;
//! - [`GameEvent`]: события игры для звука, частиц и интерфейса;
//! - [`Collider`], [`Obstacle`]: твёрдое уровня и препятствия для частиц;
//! - [`PhysicsStats`], [`ScriptInfo`], [`WaterInfo`], [`EarthInfo`]: счётчики для панели.

mod geom;
mod scene;
mod stats;

pub use geom::{Aabb, Collider, Obstacle, ObstacleShape};
pub use scene::{
    Background, Cue, EarthInfo, GameActionDesc, GameEvent, LightKind, Material, PlayerView, Scene,
    SceneLight, SceneObject, ScenePart, ScriptInfo, TargetView, WaterInfo,
};
pub use stats::PhysicsStats;
