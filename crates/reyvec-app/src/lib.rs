//! `reyvec-app`: верхний слой движка ReyVec.
//!
//! Этап 1: окно, цикл кадра и вывод первого кадра через `reyvec-gpu`.
//! Потом здесь появятся время с фиксированным шагом логики и ввод.

mod app;
mod clock;
mod close_up;
mod console;
mod controls;
mod debug_view;
mod fly;
pub mod for_editor;
mod frame_pace;
mod fx_lab;
mod game_host;
mod game_ui;
pub use game_host::{GameHost, render_headless, render_headless_play, render_headless_world};
pub use reyvec_files::project::{Project, SceneKind};
pub use reyvec_scene::WorldFile;
pub use reyvec_scene::bots;
pub use reyvec_scene::crafting;
pub use reyvec_scene::economy;
pub use reyvec_scene::factions;
pub use reyvec_scene::passage;
pub use reyvec_scene::progression;
/// Проверка повтора мира (Дт.1): для `--repeat-check` песочницы.
pub use reyvec_scene::repeat;
pub use reyvec_scene::replay;
pub use reyvec_scene::residents;
pub use reyvec_scene::town_day;
pub use reyvec_scene::town_life;
pub use reyvec_scene::town_talk;
/// Энциклопедия мира (Сц.1): карточки и где каждая упомянута.
pub use reyvec_story::lore;
/// Следы решений (Сц.3): где каждая переменная сюжета ставится и где читается.
pub use reyvec_story::traces;
/// Разговор при разных состояниях (Сц.7).
pub use reyvec_story::{Story, sides, timeline};
/// Ролики AV1 (Вд.1): открыть, распаковать, перемотать.
pub use reyvec_video as video;
mod gamepad;
mod lab;
pub use lab::Lab;
mod desktop;
mod logging;
pub mod model_views;
mod panel;
mod puzzles;
mod rui_demo;
mod save_slots;
mod scenario;
mod shots;
pub mod snapshot;
mod sound;
pub mod sprites;
mod story_screen;
mod story_window;
mod ui_video;

/// Файл сохранения игры с таким именем (Пр.5): `settings/saves/<имя>/game.ron`.
pub use app::game_save_path as game_save_file;
pub use app::{AppConfig, AppError, RunSummary, run, run_with};
pub use frame_pace::PaceSummary;
/// Для замера стенда IsoClay в песочнице (С.0): камера сцены «3D» и переключатели
/// границ частей и деталей-предметов, как флажки на панели.
pub use glam::Vec3;
pub use logging::{LogGuard, init_logging, init_logging_to};
pub use reyvec_gpu::{
    AdapterInfo, CLEAR_COLOR, DemoScene, FillMode, FrameImage, GpuOptions, HeadlessImage,
    HeadlessPlay, HeadlessScene, LIGHT_VECTOR_TOP, LevelFieldStatus, LevelRender, Msaa, PlayInput,
    UserFiles, list_adapters, validation_error_count,
};
/// Для опытов песочницы ([`Lab`]): окно, его настройки и замеры видеокарты.
pub use reyvec_gpu::{
    GpuFrameTimings, GpuTimingAverage, PassTiming, RenderSettings, WindowRenderer,
};
pub use reyvec_scene::GameSave;
pub use reyvec_scene::save_edit;
pub use reyvec_sdf::Camera3D;
pub use reyvec_sdf::brick_lists::BRICK_LISTS;
pub use reyvec_sdf::shape3d::{PART_BOUNDS, SPLIT_PARTS};
/// Клавиши (для [`Lab::scene_for_key`]).
pub use winit::keyboard::KeyCode;

/// Название движка.
pub const ENGINE_NAME: &str = "ReyVec";

/// Версия движка из `Cargo.toml`.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Строка вида `ReyVec 0.1.0` для заголовков окон и логов.
pub fn engine_title() -> String {
    format!("{ENGINE_NAME} {ENGINE_VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_contains_name_and_version() {
        let title = engine_title();
        assert!(title.starts_with("ReyVec "));
        assert!(title.ends_with(ENGINE_VERSION));
    }
}
