//! `reyvec-gpu`: безопасная обёртка над Vulkan для движка ReyVec.
//!
//! Правило проекта: весь `unsafe`-код Vulkan живёт только в этом крейте.
//! Снаружи видны безопасные типы:
//!
//! - [`list_adapters`] перечисляет видеокарты и объясняет, почему какая-то не подходит;
//! - [`WindowRenderer`] рисует кадры в окно (этап 1: вращающийся треугольник);
//! - [`render_headless`] рисует тот же кадр без окна, для автотестов;
//! - [`DemoScene`]: какую сцену песочницы рисовать (этап 2 или векторы этапа 3).
//!
//! Требования к видеокарте: Vulkan 1.3 с `dynamicRendering`, `synchronization2`,
//! индексированием дескрипторов, адресами буферов и `multiDrawIndirect` (см. `docs/decisions/0001-stack.md`).

#[doc(hidden)]
pub use tracy_client as __tracy;

/// Зона процессора для Tracy: живёт до конца области видимости. Если Tracy не запущен
/// (`tracy_client::Client::start()` не вызывали), ничего не делает.
///
/// ```ignore
/// let _zone = reyvec_gpu::cpu_zone!("обновление сцены");
/// ```
#[macro_export]
macro_rules! cpu_zone {
    ($name:literal) => {
        $crate::__tracy::Client::running()
            .map(|c| c.span($crate::__tracy::span_location!($name), 0))
    };
}

mod adapter;
mod bindless;
mod blobs;
mod clusters;
mod context;
mod counters;
mod cull;
mod demo;
mod demo_load;
mod demo_vector;
mod field;
#[cfg(test)]
mod fsr1;
mod game_port;
pub use game_port::{GamePort, WorldAsk, WorldFeed};
mod game_ui;
pub use game_ui::WorldUi;
mod game_ui_fx;
mod graph;
mod headless;
mod headless_lab;
mod hiz;
mod interior;
mod lab;
mod level3d;
mod lights;
mod loader;
mod particle_world;
mod particles;
mod path_ref;
mod pipeline;
mod resources;
mod rt;
mod rt_models;
mod settings;
pub use reyvec_interior::facade::Mode as InteriorMode;
pub use settings::{PathSettings, RenderSettings};
mod light_probes;
mod shaders;
mod shadow_reuse;
mod slangc;
mod space;
mod sun_cache;
mod timing;
mod ui;
mod vector;
mod window;
mod world_fx;

pub use adapter::{AdapterInfo, AdapterKind, pick_adapter};
pub use bindless::{MAX_TEXTURES, SamplerKind};
pub use context::{GpuOptions, list_adapters, validation_error_count};
pub use counters::{EdgeCounts, RAY_PASS_NAMES, RAY_PASSES, RayCounts};
pub use cull::CullStats;
pub use demo::{
    DemoScene, EdgeProbe, FrameCounts, MAX_EDGE_PIXELS, MAX_SCENE_OBJECTS, MAX_SCENE_WORDS,
    ModelClusters, Msaa, PlayerStats, SPACE_DEBUG_RADIUS, SpaceMark, SpaceScale, SpaceStats,
    SpaceView, UserFiles, VectorCpu,
};
pub use demo_load::{LastLoad, LoadStats, ShapeMemory};
pub use demo_vector::LIGHT_VECTOR_TOP;
pub use graph::GraphReport;
pub use headless::{
    FieldSnapshot, FrameImage, HeadlessImage, HeadlessPlay, HeadlessScene, PlayInput,
    render_headless, render_headless_lab, render_headless_play,
};
pub use headless_lab::LabKnobs;

/// Внутренности для проверок графики в `reyvec-gpu-lab` (Ар.5а): числа и разборы, которые
/// проверки сверяют с кадром. Не для программ.
#[doc(hidden)]
pub mod for_lab {
    pub use crate::counters::{
        PASS_AO, PASS_CONE, PASS_EDGE_SHADOWS, PASS_EDGES, PASS_MARCH, PASS_SHADOWS, RAY_PASS_NAMES,
    };
    pub use crate::demo::EDGE_FAR_METERS;
    pub use crate::graph::Poison;
    pub use crate::path_ref::PATH_BOUNCES;
    pub use crate::space::field_programs;
}
pub use level3d::{LevelFieldStatus, LevelRender};
pub use particles::ParticleStats;
pub use pipeline::CLEAR_COLOR;
pub use resources::{BufferId, BufferMemory, TextureId};
pub use space::GridStats;
pub use timing::{GpuFrameTimings, GpuTimingAverage, PassTiming};
pub use ui::UiFrame;
pub use vector::{FillMode, MeshMemory};
pub use window::{FrameStatus, RendererOptions, WindowRenderer, WindowTarget};

use ash::vk;

/// Ошибки GPU-слоя. Тексты написаны так, чтобы их можно было показать человеку.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    /// Не удалось загрузить Vulkan (нет драйвера или `vulkan-1.dll`).
    #[error("не удалось загрузить Vulkan: {0}. Обновите драйвер видеокарты")]
    Loading(String),
    /// Вызов Vulkan вернул ошибку.
    #[error("ошибка Vulkan при «{what}»: {result:?}")]
    Vulkan {
        /// Что делали.
        what: &'static str,
        /// Код ошибки.
        result: vk::Result,
    },
    /// Нет видеокарты, которая подходит движку, или выбранная не подходит.
    #[error("{0}")]
    NoSuitableAdapter(String),
    /// Не хватило памяти видеокарты или распределитель вернул ошибку.
    #[error("память видеокарты: {0}")]
    Memory(String),
    /// Окно не отдало свои дескрипторы.
    #[error("окно недоступно для Vulkan: {0}")]
    Window(String),
}

pub(crate) trait VkResultExt<T> {
    fn ctx(self, what: &'static str) -> Result<T, GpuError>;
}

impl<T> VkResultExt<T> for Result<T, vk::Result> {
    fn ctx(self, what: &'static str) -> Result<T, GpuError> {
        self.map_err(|result| GpuError::Vulkan { what, result })
    }
}
