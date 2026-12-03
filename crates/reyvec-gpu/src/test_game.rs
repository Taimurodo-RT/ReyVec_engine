//! Игра для проверок графики без окна (Д.3в): мир из `reyvec-scene` (только для тестов,
//! `[dev-dependencies]`) в розетке [`crate::GamePort`] — как у хозяина в `reyvec-app`.

use std::path::Path;
use std::sync::Arc;

use reyvec_frame::{Accepted, PlayScript, PlayStep, Scene, SceneLoadTime};
use reyvec_scene::{Game2d, Game3d};
use reyvec_sdf::{SpaceMotion, SpaceScene};
use reyvec_terrain::TerrainEdit;
use reyvec_vector::ShapeLibrary;

#[derive(Default)]
pub(crate) struct TestGame {
    pub flat: Game2d,
    pub space: Game3d,
}

impl crate::GamePort for TestGame {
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
