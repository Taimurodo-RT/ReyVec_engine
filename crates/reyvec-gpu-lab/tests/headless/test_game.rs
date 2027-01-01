//! Игра для проверок графики без окна (Д.3в): мир из `reyvec-scene` (только для тестов,
//! `[dev-dependencies]`) в розетке [`crate::GamePort`] — как у хозяина в `reyvec-app`.

use std::path::Path;
use std::sync::Arc;

use reyvec_frame::{Accepted, PlayScript, PlayStep, Scene, SceneLoadTime};
use reyvec_scene::{Game2d, Game3d};
use reyvec_space::{SpaceDraw, StageView};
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
    fn space_draw(&mut self, time: f32, view: &StageView) -> Option<SpaceDraw> {
        self.space.draw(time, view)
    }
    fn space_load(&mut self, text: &str, dir: Option<&Path>) -> bool {
        self.space.load(text, dir)
    }
    fn space_look(&self) -> Option<SpaceDraw> {
        self.space.look_only()
    }
    fn space_example(&self) -> &'static str {
        reyvec_space::space_file::EXAMPLE
    }
    fn space_draw_other(&mut self, text: &str) -> bool {
        self.space.draw_other(text, None)
    }
    fn space_draw_back(&mut self) {
        self.space.draw_back();
    }
}
