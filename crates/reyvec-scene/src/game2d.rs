//! Игра 2D сцены из файла целиком (шаг Д.3а, `docs/engine-modules.md`): файл сцены,
//! мир, поток логики, загрузка файла в фоне, сценарий нажатий для кадров без окна.
//!
//! Раньше всё это жило внутри кадра песочницы (`reyvec-gpu`, `Demo`). Теперь графика
//! только спрашивает у [`Game2d`] последний снимок ([`Game2d::scene`]) и рисует его.
//! Набор фигур (`ShapeLibrary`) по-прежнему держит графика: новые формы мир кладёт в
//! него через `library`, который ему передают в [`Game2d::set_file`], [`Game2d::poll`]
//! и [`Game2d::update`].
//!
//! Два способа жить, как раньше (решение 0010):
//! - в окне ([`Game2d::use_threads`]): логика шагает в своём потоке 60 раз в секунду,
//!   файл сцены разбирается и режется в потоке загрузки;
//! - без окна (снимки, тесты): мир шагает прямо в кадре в заданный момент, поэтому
//!   кадр повторяемый.

use std::path::Path;
use std::time::Instant;

use reyvec_game::{Action, Body, InputFrame};
use reyvec_vector::ShapeLibrary;

use crate::{
    GameActionDesc, GameEvent, LoadJob, LoadResult, Loader, Pointer, STEP, Scene, SceneFile,
    SceneLogic, SceneWorld, ShapeCache,
};

/// Нажатие в сценарии без окна: в момент `at` (секунды сцены) действие нажато или
/// отпущено.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayInput {
    pub at: f64,
    pub action: Action,
    pub down: bool,
}

impl PlayInput {
    /// Держать `action` от `from` до `to`.
    pub fn hold(action: Action, from: f64, to: f64) -> [Self; 2] {
        [
            Self {
                at: from,
                action,
                down: true,
            },
            Self {
                at: to,
                action,
                down: false,
            },
        ]
    }
}

/// Сценарий игры для кадров без окна: герой встаёт в `start`, нажатия идут по времени.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayScript {
    pub start: Option<[f64; 2]>,
    pub inputs: Vec<PlayInput>,
}

/// Один шаг логики по сценарию: когда кончился, сколько длился, события мира после
/// него и где герой. По ним графика шагает частицы вместе с логикой.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayStep {
    pub time: f64,
    pub dt: f32,
    pub events: Vec<(u64, GameEvent)>,
    pub player: Option<[f64; 2]>,
}

/// Новый мир принят.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
    /// Другой файл сцены (а не правка того же): прежнее состояние не переносится.
    pub fresh: bool,
    /// Номер мира, который рисовался до этого.
    pub old_generation: u64,
}

/// Чем закончилась загрузка файла сцены в фоне — для строки «Загрузка» на панели.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLoadTime {
    pub shapes: usize,
    pub background_ms: f64,
    pub frame_ms: f64,
}

/// Сценарий в работе.
struct PlayState {
    script: PlayScript,
    time: f64,
    held: Vec<Action>,
    started: bool,
}

/// Игра 2D сцены из файла.
#[derive(Default)]
pub struct Game2d {
    /// Последний снимок: его рисует графика.
    scene: Scene,
    /// Готовые формы фигур сцены: одна форма режется один раз.
    shapes: ShapeCache,
    /// Ошибка последнего сохранения файла (рисуется прошлая сцена).
    error: Option<String>,
    /// Мир без окна: шагает прямо в кадре.
    world: Option<SceneWorld>,
    /// Мир в окне: в своём потоке.
    logic: Option<SceneLogic>,
    /// Следующий принятый мир — другой файл сцены: персонаж не переносится (6.13).
    fresh: bool,
    threads: bool,
    /// Поток загрузки файла сцены и последнее задание (старые сохранения не нужны).
    loader: Option<Loader>,
    job: Option<u64>,
    last_load: Option<SceneLoadTime>,
    play: Option<PlayState>,
    /// Последнее нажатие, ответ на которое уже был в снимке, и сколько в среднем от
    /// нажатия до такого снимка, мс (6.3).
    seen_press: u64,
    press_to_frame_ms: Option<f64>,
}

impl Game2d {
    pub fn new() -> Self {
        Self {
            shapes: ShapeCache::new(),
            ..Self::default()
        }
    }

    /// Окно: логика в своём потоке, файл сцены разбирается в потоке загрузки.
    pub fn use_threads(&mut self, library: &ShapeLibrary) {
        self.threads = true;
        if let Some(world) = self.world.take() {
            self.logic = Some(SceneLogic::start(world, 0.0));
            tracing::info!("Логика сцены из файла: свой поток, 60 шагов в секунду");
        }
        if self.loader.is_none() {
            self.loader = Some(Loader::start(library.tessellator()));
        }
    }

    /// Читает текст файла сцены; пути к рисункам — от папки `dir`. В окне файл
    /// разбирается в фоне, а мир придёт в одном из следующих [`Self::poll`]. Если в
    /// файле ошибка, остаётся прошлый мир, а ошибка видна в [`Self::error`]. `Some`, если
    /// новый мир принят сразу (без окна).
    pub fn set_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        if let Some(loader) = self.loader.as_mut() {
            self.job = Some(loader.submit(LoadJob::Scene {
                text: text.to_owned(),
                dir: dir.map(Path::to_path_buf),
                known: self.shapes.keys(),
            }));
            return None;
        }
        let started = Instant::now();
        let built = SceneFile::parse_in(text, dir)
            .and_then(|f| SceneWorld::new(&f, library, &mut self.shapes));
        match built {
            Ok(world) => {
                tracing::info!(
                    "Сцена из файла: сущностей {}, разных форм {} ({:.2} мс)",
                    world.entity_count(),
                    self.shapes.len(),
                    started.elapsed().as_secs_f64() * 1000.0
                );
                Some(self.accept(world, library))
            }
            Err(e) => {
                self.reject(e.to_string());
                None
            }
        }
    }

    /// Другой файл сцены (не правка того же): персонаж не переносится.
    pub fn switch_file(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        self.fresh = true;
        self.set_file(text, dir, library)
    }

    /// Забирает готовое из потока загрузки. `Some`, если принят новый мир.
    pub fn poll(&mut self, library: &mut ShapeLibrary) -> Option<Accepted> {
        let mut accepted = None;
        while let Some(done) = self.loader.as_mut().and_then(Loader::poll) {
            let LoadResult::Scene(result) = done.result else {
                continue;
            };
            if Some(done.job) != self.job {
                continue;
            }
            let started = Instant::now();
            match *result {
                Ok(prepared) => {
                    let shapes = prepared.new_shapes();
                    match prepared.finish(library, &mut self.shapes) {
                        Ok(world) => {
                            tracing::info!(
                                "Сцена из файла: сущностей {}, разных форм {}",
                                world.entity_count(),
                                self.shapes.len()
                            );
                            accepted = Some(self.accept(world, library));
                        }
                        Err(e) => self.reject(e.to_string()),
                    }
                    let load = SceneLoadTime {
                        shapes,
                        background_ms: done.took.as_secs_f64() * 1000.0,
                        frame_ms: started.elapsed().as_secs_f64() * 1000.0,
                    };
                    tracing::info!(
                        "Загружено в фоне: файл сцены, фигур {}, в фоне {:.1} мс, в кадре {:.2} мс",
                        load.shapes,
                        load.background_ms,
                        load.frame_ms
                    );
                    self.last_load = Some(load);
                }
                Err(e) => self.reject(e.to_string()),
            }
        }
        accepted
    }

    /// Загрузка файла ещё идёт.
    pub fn loading(&self) -> bool {
        self.loader.as_ref().is_some_and(|l| l.pending() > 0)
    }

    /// Последняя загрузка файла сцены в фоне.
    pub fn last_load(&self) -> Option<SceneLoadTime> {
        self.last_load
    }

    fn accept(&mut self, mut world: SceneWorld, library: &mut ShapeLibrary) -> Accepted {
        // Формы и рисунки, которые спрашивал только старый мир, больше не нужны (5.5б).
        // Снимок старого мира, если он ещё рисуется, удалённые фигуры пропустит.
        self.shapes.release_unused(library);
        let fresh = std::mem::take(&mut self.fresh);
        if !fresh && let Some(body) = self.world.as_mut().and_then(SceneWorld::player_body) {
            world.set_player_body(body);
        }
        match &self.logic {
            Some(logic) if fresh => logic.switch(world),
            Some(logic) => logic.replace(world),
            None if self.threads => self.logic = Some(SceneLogic::start(world, 0.0)),
            None => {
                if let Some(mut old) = self.world.replace(world) {
                    old.take_all_shape_mail().post(library);
                }
            }
        }
        self.error = None;
        Accepted {
            fresh,
            old_generation: self.scene.generation,
        }
    }

    fn reject(&mut self, error: String) {
        self.fresh = false;
        tracing::warn!("Файл сцены не принят: {error}");
        self.error = Some(error);
    }

    /// Новый снимок к кадру в момент `time` (секунды сцены). В окне — последний снимок
    /// потока логики со сглаживанием; без окна мир шагает до `time` прямо здесь. По
    /// сценарию возвращает шаги логики этого кадра (для частиц).
    pub fn update(&mut self, time: f32, library: &mut ShapeLibrary) -> Vec<PlayStep> {
        if let Some(logic) = &self.logic {
            // Выкопанная земля (10.7): нарезанные логикой фигуры — в набор.
            logic.exchange_shapes(library);
            self.scene = logic.frame(Instant::now());
            // Первый снимок, где логика уже взяла нажатие: замер задержки.
            let stamp = self.scene.input_stamp;
            if stamp != 0 && stamp != self.seen_press {
                self.seen_press = stamp;
                let ms = logic.press_age_ms(stamp);
                self.press_to_frame_ms = Some(
                    self.press_to_frame_ms
                        .map_or(ms, |old| old * 0.8 + ms * 0.2),
                );
            }
            Vec::new()
        } else if self.play.is_some() {
            self.advance_play(time, library)
        } else {
            if let Some(world) = self.world.as_mut() {
                world.update_at(f64::from(time));
                world.exchange_shapes(library);
                self.scene = world.snapshot();
            }
            Vec::new()
        }
    }

    /// Мир по сценарию до момента `time` (только вперёд).
    fn advance_play(&mut self, time: f32, library: &mut ShapeLibrary) -> Vec<PlayStep> {
        let mut steps = Vec::new();
        let (Some(play), Some(world)) = (self.play.as_mut(), self.world.as_mut()) else {
            return steps;
        };
        if !play.started {
            play.started = true;
            if let (Some(at), Some(_)) = (play.script.start, world.player_body()) {
                world.set_player_body(Body::new(at));
            }
        }
        let end = f64::from(time);
        let step = STEP.as_secs_f64();
        while play.time + step <= end + 1e-9 {
            let next = play.time + step;
            let mut pressed = Vec::new();
            for input in &play.script.inputs {
                if input.at > play.time - 1e-9 && input.at <= next - 1e-9 {
                    play.held.retain(|a| *a != input.action);
                    if input.down {
                        play.held.push(input.action);
                        pressed.push(input.action);
                    }
                }
            }
            world.set_input(InputFrame::new(&play.held, &pressed));
            world.update_at(next);
            world.exchange_shapes(library);
            play.time = next;
            steps.push(PlayStep {
                time: next,
                dt: step as f32,
                events: world.events(),
                player: world.player_body().map(|b| b.pos),
            });
        }
        self.scene = world.snapshot();
        steps
    }

    /// Последний снимок: его рисует графика.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Снимок для проверок, которые правят его перед рисованием.
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    /// Идёт сценарий без окна.
    pub fn playing(&self) -> bool {
        self.play.is_some()
    }

    /// Сценарий игры для кадров без окна.
    pub fn set_play(&mut self, script: PlayScript) {
        self.play = Some(PlayState {
            script,
            time: 0.0,
            held: Vec::new(),
            started: false,
        });
    }

    /// Ошибка в последнем сохранении файла сцены.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Поток логики (консоль разработчика, пауза, шаг, скорость).
    pub fn logic(&self) -> Option<&SceneLogic> {
        self.logic.as_ref()
    }

    /// Действие игрока нажато или отпущено (6.1).
    pub fn action(&self, action: Action, down: bool) {
        if let Some(logic) = &self.logic {
            logic.set_action(action, down);
        }
    }

    /// Своё действие игры номер `i` (9.13в).
    pub fn custom_action(&self, i: usize, down: bool) {
        if let Some(logic) = &self.logic {
            logic.set_game_action(i, down);
        }
    }

    /// Свои действия игры из файла, который рисуется сейчас (9.13в).
    pub fn actions(&self) -> std::sync::Arc<Vec<GameActionDesc>> {
        self.scene.actions.clone()
    }

    /// Мышь для физики (6.13): точка сцены и держат ли кнопку захвата.
    pub fn pointer(&mut self, at: [f64; 2], held: bool) {
        if let Some(logic) = &self.logic {
            logic.set_pointer(at, held);
        } else if let Some(w) = &mut self.world {
            w.set_pointer(Pointer {
                at,
                held,
                blast: false,
            });
        }
    }

    /// Взрыв в точке `at`.
    pub fn blast(&mut self, at: [f64; 2]) {
        if let Some(logic) = &self.logic {
            logic.blast(at);
        } else if let Some(w) = &mut self.world {
            w.set_pointer(Pointer {
                at,
                held: false,
                blast: true,
            });
        }
    }

    /// Всё отпущено (окно потеряло фокус).
    pub fn release_all(&self) {
        if let Some(logic) = &self.logic {
            logic.release_all();
        }
    }

    /// Пауза (6.10б): мир не шагает.
    pub fn set_paused(&self, on: bool) {
        if let Some(logic) = &self.logic
            && logic.paused() != on
        {
            logic.set_paused(on);
        }
    }

    /// Задержки ввода: от нажатия до шага логики и до снимка, мс.
    pub fn input_ms(&self) -> (Option<f64>, Option<f64>) {
        (
            self.logic.as_ref().and_then(SceneLogic::input_ms),
            self.press_to_frame_ms,
        )
    }

    /// Логика: сколько шагов сделано и среднее время шага, мс.
    pub fn logic_stats(&self) -> Option<(u64, f64)> {
        self.logic.as_ref().map(|l| (l.steps(), l.step_ms()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(game: &mut Game2d, library: &mut ShapeLibrary) -> Option<Accepted> {
        game.set_file(crate::EXAMPLE, Some(Path::new(crate::EXAMPLE_DIR)), library)
    }

    #[test]
    fn without_threads_the_world_comes_at_once_and_steps_in_the_frame() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        let accepted = example(&mut game, &mut lib).expect("мир сразу");
        assert!(!accepted.fresh);
        assert!(game.error().is_none());
        assert!(game.update(0.5, &mut lib).is_empty());
        assert!(!game.scene().items.is_empty());
        assert!(game.scene().player.is_some(), "в первой комнате есть герой");
        assert!(!lib.is_empty());
    }

    #[test]
    fn background_loading_lands_in_the_library() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        game.use_threads(&lib);
        assert!(
            example(&mut game, &mut lib).is_none(),
            "в окне мир придёт позже"
        );
        assert!(lib.is_empty(), "в фоне набор не трогается");
        let started = Instant::now();
        let accepted = loop {
            if let Some(a) = game.poll(&mut lib) {
                break a;
            }
            assert!(started.elapsed().as_secs() < 30, "загрузка зависла");
            std::thread::yield_now();
        };
        assert!(!accepted.fresh);
        assert!(game.last_load().is_some_and(|l| l.shapes > 0));
        assert!(!lib.is_empty());
        assert!(game.logic().is_some(), "мир шагает в своём потоке");
    }

    #[test]
    fn a_broken_file_keeps_the_old_world() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        example(&mut game, &mut lib);
        game.update(0.1, &mut lib);
        let generation = game.scene().generation;
        assert!(game.set_file("(не сцена", None, &mut lib).is_none());
        assert!(game.error().is_some());
        game.update(0.2, &mut lib);
        assert_eq!(game.scene().generation, generation);
    }

    #[test]
    fn another_file_is_fresh() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        example(&mut game, &mut lib);
        let accepted = game
            .switch_file(
                crate::EXAMPLE,
                Some(Path::new(crate::EXAMPLE_DIR)),
                &mut lib,
            )
            .expect("мир сразу");
        assert!(accepted.fresh);
    }

    #[test]
    fn a_play_script_steps_the_world_and_reports_each_step() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        example(&mut game, &mut lib);
        game.set_play(PlayScript {
            start: None,
            inputs: PlayInput::hold(Action::Right, 0.0, 1.0).to_vec(),
        });
        assert!(game.playing());
        let start = game.update(0.0, &mut lib);
        assert!(start.is_empty());
        let x0 = game.scene().player.expect("герой").at[0];
        let steps = game.update(0.5, &mut lib);
        assert_eq!(steps.len(), 30, "полсекунды — 30 шагов по 1/60");
        assert!(steps.iter().all(|s| s.player.is_some()));
        let x1 = game.scene().player.expect("герой").at[0];
        assert!(x1 > x0 + 0.5, "герой бежит вправо: {x0} → {x1}");
    }
}
