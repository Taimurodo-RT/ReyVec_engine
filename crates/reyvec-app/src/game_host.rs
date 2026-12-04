//! Игра у хозяина (шаг Д.3в, `docs/engine-modules.md`): мир 2D-сцены «из файла» и сцены
//! «3D» живёт здесь, а не в графике.
//!
//! Графика (`reyvec-gpu`) в кадре игру не зовёт (Д.7г): перед кадром программа
//! спрашивает её, что нужно, берёт это у игры ([`GameHost::feed`]) и отдаёт в кадр.
//! Розетку [`GamePort`] графика видит только в командах программы: загрузить файл сцены,
//! взрыв, человечек, кнопка. Всё остальное — ввод, пауза, консоль, отладочный показ,
//! ошибки файлов — программа делает с игрой напрямую, через [`GameHost`].

use std::path::Path;
use std::sync::Arc;

use reyvec_gpu::{GamePort, PlayerStats, SPACE_DEBUG_RADIUS, WindowRenderer, WorldFeed};
use reyvec_scene::space_physics::{Event3, SpaceDebug, SpacePhysicsStats};
use reyvec_scene::{
    Accepted, Game2d, Game3d, PlayScript, PlayStep, Scene, SceneLoadTime, SceneLogic,
};
use reyvec_sdf::{SpaceMotion, SpaceScene, TerrainEdit};
use reyvec_vector::ShapeLibrary;

/// Игра программы: 2D-сцена «из файла» и сцена «3D».
#[derive(Default)]
pub struct GameHost {
    /// Мир 2D-сцены «из файла».
    pub flat: Game2d,
    /// Физика и логика сцены «3D».
    pub space: Game3d,
}

impl GameHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Мир к кадру в момент `time`: то, что графика просит
    /// ([`WindowRenderer::world_ask`]), взятое у игры. Отдаётся в
    /// [`WindowRenderer::render`].
    pub fn feed(&mut self, renderer: &mut WindowRenderer, time: f32) -> WorldFeed {
        let ask = renderer.world_ask(time);
        match renderer.shapes_mut() {
            Some(library) => self.world(&ask, library),
            None => WorldFeed::default(),
        }
    }

    /// Поток логики 2D-сцены (консоль разработчика, 6.11).
    pub fn logic(&self) -> Option<&SceneLogic> {
        self.flat.logic()
    }

    /// Ошибка в последнем сохранении файла 2D-сцены.
    pub fn scene_error(&self) -> Option<String> {
        self.flat.error().map(ToOwned::to_owned)
    }

    /// Ошибка в последнем сохранении файла сцены «3D».
    pub fn space_error(&self) -> Option<String> {
        self.space.error().map(ToOwned::to_owned)
    }

    /// Сигналы кнопок и дверей 3D с прошлого вызова (9.17б).
    pub fn space_events(&self) -> Vec<Event3> {
        self.space.take_events()
    }

    /// Числа физики сцены «3D», если в ней есть тела.
    pub fn space_physics_stats(&self) -> Option<SpacePhysicsStats> {
        self.space.stats()
    }

    /// Отладочный показ сцены «3D» (9.19) около камеры; сцене без тел мир столкновений
    /// строится при первом вызове.
    pub fn space_debug(&mut self, renderer: &mut WindowRenderer) -> Result<SpaceDebug, String> {
        renderer.space_ensure_physics(self)?;
        let eye = renderer.space_camera().eye.to_array();
        self.space.debug_view(eye, SPACE_DEBUG_RADIUS)
    }

    /// Герой 2D-сцены в рисуемом кадре и задержки ввода.
    pub fn player_stats(&self, renderer: &WindowRenderer) -> Option<PlayerStats> {
        let (input_ms, frame_ms) = self.flat.input_ms();
        Some(PlayerStats {
            view: renderer.file_player()?,
            input_ms,
            frame_ms,
        })
    }
}

impl GamePort for GameHost {
    fn example_file(&self) -> (&'static str, &'static Path) {
        (reyvec_scene::EXAMPLE, Path::new(reyvec_scene::EXAMPLE_DIR))
    }
    fn set_play(&mut self, script: PlayScript) {
        self.flat.set_play(script);
    }
    fn set_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        self.flat.set_file(text, dir, library)
    }
    fn switch_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        self.flat.switch_file(text, dir, library)
    }
    fn use_threads(&mut self, library: &ShapeLibrary) {
        self.flat.use_threads(library);
    }
    fn poll(&mut self, library: &mut ShapeLibrary) -> Option<Accepted> {
        self.flat.poll(library)
    }
    fn loading(&self) -> bool {
        self.flat.loading()
    }
    fn last_load(&self) -> Option<SceneLoadTime> {
        self.flat.last_load()
    }
    fn update(&mut self, time: f32, library: &mut ShapeLibrary) -> Vec<PlayStep> {
        self.flat.update(time, library)
    }
    fn scene(&self) -> Arc<Scene> {
        self.flat.shared_scene()
    }
    fn playing(&self) -> bool {
        self.flat.playing()
    }
    fn space_accept(&mut self, space: &SpaceScene) -> bool {
        self.space.accept(space)
    }
    fn space_reject(&mut self, error: String) {
        self.space.reject(error);
    }
    fn space_motion(&mut self, time: f32) -> Option<SpaceMotion> {
        self.space.frame(time)
    }
    fn space_ensure(&mut self, space: &SpaceScene, time: Option<f32>) -> Result<(), String> {
        self.space.ensure(space, time)
    }
    fn space_blast(&mut self, at: [f32; 3], radius: f32, speed: f32) -> Option<usize> {
        self.space.blast(at, radius, speed)
    }
    fn space_edit_terrain(&mut self, edit: TerrainEdit) {
        self.space.edit_terrain(edit);
    }
    fn space_walking(&self) -> bool {
        self.space.walking()
    }
    fn space_start_walk(&mut self, eye: [f32; 3]) {
        self.space.start_walk(eye);
    }
    fn space_stop_walk(&mut self) {
        self.space.stop_walk();
    }
    fn space_press(&mut self, eye: [f32; 3], dir: [f32; 3]) -> Option<String> {
        self.space.press(eye, dir)
    }
    fn space_walker_eye(&self, time: f32) -> Option<[f32; 3]> {
        self.space.walker_eye(time)
    }
}

/// Кадр песочницы без окна (как [`reyvec_gpu::render_headless`]) со своей игрой.
pub fn render_headless(
    options: &reyvec_gpu::GpuOptions,
    scene: &reyvec_gpu::HeadlessScene,
) -> Result<reyvec_gpu::HeadlessImage, reyvec_gpu::GpuError> {
    render_headless_play(options, scene, None)
}

/// Кадр без окна, сцена «из файла» играется по сценарию `play` до момента кадра.
pub fn render_headless_play(
    options: &reyvec_gpu::GpuOptions,
    scene: &reyvec_gpu::HeadlessScene,
    play: Option<&reyvec_gpu::HeadlessPlay>,
) -> Result<reyvec_gpu::HeadlessImage, reyvec_gpu::GpuError> {
    let mut game = GameHost::new();
    reyvec_gpu::render_headless_play(options, scene, play, &mut game)
}
