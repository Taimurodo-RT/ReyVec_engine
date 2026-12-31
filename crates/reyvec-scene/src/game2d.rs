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
use std::sync::Arc;
use std::time::Instant;

pub use reyvec_frame::{Accepted, PlayInput, PlayScript, PlayStep, SceneLoadTime};
use reyvec_game::{Action, Body, InputFrame};
use reyvec_vector::ShapeLibrary;

use crate::{
    GameActionDesc, LoadJob, LoadResult, Loader, Pointer, STEP, Scene, SceneFile, SceneLogic,
    SceneWorld, ShapeCache,
};

/// Сколько кадр ведомых часов ждёт логику (Бп.1), прежде чем рисовать без неё.
const LOCKSTEP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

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
    scene: Arc<Scene>,
    /// Состояние игры того же шага (Ар.3б): его читает хозяин окна, не графика.
    game: crate::GameView,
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
    /// У какого предмета нового мира появится герой (переход между уровнями, Пр.2).
    arrive: Option<String>,
    /// Новый мир — уровень, на который герой пришёл (Пр.3): здоровье героев переносится.
    travel: bool,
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
    /// Ящик листа на почте частей мира (шаг С.2): его получает каждый новый мир.
    mail: Option<crate::bridge::Mailbox>,
    /// Лист стоит в объёме (С.3): каждый новый мир получает связь с ним.
    sheet: Option<crate::SheetLink>,
    /// Имя уровня следующего мира (путь от папки проекта, Пр.5): его называет хозяин.
    level: String,
    /// Память пройденных уровней, пока логика шагает в кадре (без окна).
    levels: crate::Levels,
    /// Сохранение игры, которое ляжет на следующий мир (Пр.5).
    restore: Option<crate::GameSave>,
    /// Ответ на загрузку игры: из потока логики или готовый.
    game_reply: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    game_result: Option<Result<String, String>>,
    /// Ведомые часы (Бп.1): поток логики шагает по времени кадров, кадр его ждёт.
    lockstep: bool,
    /// Время прошлого кадра при ведомых часах.
    driven_at: Option<f32>,
}

impl Game2d {
    pub fn new() -> Self {
        Self {
            shapes: ShapeCache::new(),
            ..Self::default()
        }
    }

    /// Ведомые часы (Бп.1, прогон быстрее жизни): поток логики шагает ровно по времени
    /// кадров ([`Self::update`]), и кадр ждёт его. Без них — по настенным часам.
    pub fn set_lockstep(&mut self, on: bool) {
        self.lockstep = on;
        self.driven_at = None;
        if let Some(logic) = &self.logic {
            logic.drive(on);
        }
    }

    fn start_logic(&self, world: SceneWorld) -> SceneLogic {
        let logic = SceneLogic::start(world, 0.0);
        if self.lockstep {
            logic.drive(true);
        }
        logic
    }

    /// Окно: логика в своём потоке, файл сцены разбирается в потоке загрузки.
    pub fn use_threads(&mut self, library: &ShapeLibrary) {
        self.threads = true;
        if let Some(world) = self.world.take() {
            let logic = self.start_logic(world);
            logic.set_level(self.levels.level());
            self.logic = Some(logic);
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

    /// Другой уровень, на который герой пришёл через выход (Пр.2): в новом мире он
    /// появляется у предмета `point` (пусто — на точке появления уровня).
    pub fn travel_to(
        &mut self,
        text: &str,
        dir: Option<&Path>,
        point: &str,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        self.arrive = Some(point.to_owned()).filter(|p| !p.is_empty());
        self.travel = true;
        self.switch_file(text, dir, library)
    }

    /// Имя уровня, который откроется следующим (путь от папки проекта, Пр.5). По нему
    /// игра помнит, каким уровень оставили. Без имени уровни не запоминаются.
    pub fn name_level(&mut self, level: &str) {
        level.clone_into(&mut self.level);
    }

    /// Имя открытого уровня (путь от папки проекта); пусто — уровни без имён.
    pub fn level_name(&self) -> &str {
        &self.level
    }

    /// Загрузить всю игру (Пр.5): `text` — файл уровня `save.level`; мир строится из
    /// него, сохранение кладётся поверх. Итог — в [`Self::take_game_reply`].
    pub fn load_game(
        &mut self,
        save: crate::GameSave,
        text: &str,
        dir: Option<&Path>,
        library: &mut ShapeLibrary,
    ) -> Option<Accepted> {
        save.level.clone_into(&mut self.level);
        self.restore = Some(save);
        self.switch_file(text, dir, library)
    }

    /// Сохранение всей игры сейчас, пока логика шагает в кадре (без окна); в окне его
    /// пишет поток логики ([`SceneLogic::save_game`]).
    pub fn game_save(&mut self, coins: u32) -> Result<crate::GameSave, String> {
        let world = self.world.as_mut().ok_or("мира сцены нет")?;
        self.levels.save(world, coins)
    }

    /// Чем кончилась загрузка игры ([`Self::load_game`]), когда это стало известно.
    pub fn take_game_reply(&mut self) -> Option<Result<String, String>> {
        if let Some(done) = self.game_result.take() {
            return Some(done);
        }
        let got = self.game_reply.as_ref()?.try_recv().ok()?;
        self.game_reply = None;
        Some(got)
    }

    /// Забирает готовое из потока загрузки. `Some`, если принят новый мир.
    pub fn poll(&mut self, library: &mut ShapeLibrary) -> Option<Accepted> {
        let mut accepted = None;
        while let Some(done) = self.loader.as_mut().and_then(Loader::poll) {
            let LoadResult::Scene(result) = done.result;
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

    /// Ящик листа на почте частей мира (шаг С.2): провода к объёму и другим листам.
    /// Действует для миров, принятых после вызова.
    pub fn set_mailbox(&mut self, mail: crate::bridge::Mailbox) {
        if let Some(world) = self.world.as_mut() {
            world.set_mailbox(Some(mail.clone()));
        }
        self.mail = Some(mail);
    }

    /// Ящик следующего листа (С.7г): только для мира, который будет принят после. Мир,
    /// что играет сейчас, остаётся со своим ящиком и письма нового листа не трогает.
    pub fn set_next_mailbox(&mut self, mail: crate::bridge::Mailbox) {
        self.mail = Some(mail);
    }

    /// Лист стоит в объёме (С.3): сечение объёма — твёрдое мира листа. Действует со
    /// следующего принятого мира (файл уровня задаётся до загрузки сцен).
    pub fn set_sheet_link(&mut self, link: Option<crate::SheetLink>) {
        self.sheet = link;
    }

    fn accept(&mut self, mut world: SceneWorld, library: &mut ShapeLibrary) -> Accepted {
        world.set_mailbox(self.mail.clone());
        world.set_sheet_link(self.sheet.clone());
        // Формы и рисунки, которые спрашивал только старый мир, больше не нужны (5.5б).
        // Снимок старого мира, если он ещё рисуется, удалённые фигуры пропустит.
        self.shapes.release_unused(library);
        let fresh = std::mem::take(&mut self.fresh);
        if let Some(point) = self.arrive.take().filter(|_| fresh)
            && !world.arrive(&point)
        {
            tracing::warn!("Переход: в уровне нет предмета «{point}», герой на точке появления");
        }
        if !fresh && let Some(body) = self.world.as_mut().and_then(SceneWorld::player_body) {
            world.set_player_body(body);
        }
        let travel = std::mem::take(&mut self.travel) && fresh;
        if travel && let Some(carry) = self.world.as_mut().map(SceneWorld::carry) {
            world.set_carry(&carry);
        }
        let level = self.level.clone();
        let restore = self.restore.take().filter(|_| fresh);
        match &self.logic {
            Some(logic) => match restore {
                Some(save) => self.game_reply = Some(logic.load_game(world, save)),
                None if travel => logic.travel(world, &level),
                None if fresh => logic.switch(world, &level),
                None => logic.replace(world),
            },
            None if self.threads => {
                let logic = self.start_logic(world);
                logic.set_level(&level);
                self.logic = Some(logic);
            }
            None => {
                if let Some(save) = restore {
                    match self.levels.restore(&save, &mut world) {
                        Ok(_) => {
                            self.game_result = Some(Ok(format!("игра загружена: {}", save.level)));
                        }
                        Err(e) => {
                            // Сохранение не легло: остаётся прежний мир.
                            self.game_result = Some(Err(e));
                            return Accepted {
                                fresh: false,
                                old_generation: self.scene.generation,
                            };
                        }
                    }
                } else if travel {
                    if let Some(old) = self.world.as_mut() {
                        for note in self.levels.travel(old, &level, &mut world) {
                            tracing::warn!("Уровень «{level}»: {note}");
                        }
                    }
                } else if fresh || self.world.is_none() {
                    self.levels.fresh(&level);
                }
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
        self.arrive = None;
        self.travel = false;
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
            if self.lockstep {
                let before = self.driven_at.replace(time).unwrap_or(time);
                logic.advance(f64::from(time - before));
                if !logic.catch_up(LOCKSTEP_WAIT) {
                    tracing::warn!("Логика сцены не успела за кадром ведомых часов");
                }
            }
            let frame = logic.frame(Instant::now());
            self.scene = Arc::new(frame.draw);
            self.game = frame.game;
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
                let frame = world.snapshot();
                self.scene = Arc::new(frame.draw);
                self.game = frame.game;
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
        let frame = world.snapshot();
        self.scene = Arc::new(frame.draw);
        self.game = frame.game;
        steps
    }

    /// Последний снимок: его рисует графика.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Состояние игры последнего шага (Ар.3б): плашки, подсказка, монеты, переход,
    /// меню, свои действия. Графика его не видит, его берёт хозяин окна.
    pub fn game(&self) -> &crate::GameView {
        &self.game
    }

    /// Состояние игры для проверок, которые правят его перед кадром.
    pub fn game_mut(&mut self) -> &mut crate::GameView {
        &mut self.game
    }

    /// Последний снимок без копирования: графика держит его до следующего кадра.
    pub fn shared_scene(&self) -> Arc<Scene> {
        self.scene.clone()
    }

    /// Снимок для проверок, которые правят его перед рисованием.
    pub fn scene_mut(&mut self) -> &mut Scene {
        Arc::make_mut(&mut self.scene)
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
        self.game.actions.clone()
    }

    /// Забыть просьбу о переходе (Пр.6): хозяин, который не меняет уровни («Симуляция»
    /// редактора), показал надпись и ждёт следующего входа в выход.
    pub fn forget_travel(&mut self) {
        if let Some(logic) = &self.logic {
            logic.forget_travel();
        } else if let Some(w) = &mut self.world {
            w.forget_travel();
        }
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

    /// Ведомые часы (Бп.1): шагов ровно столько, сколько кадров, и итог не зависит от
    /// того, быстро или медленно шли кадры на самом деле.
    #[test]
    fn lockstep_steps_with_frames_whatever_the_wall_clock() {
        let run = |pause: Option<std::time::Duration>| {
            let mut lib = ShapeLibrary::new(0.0005);
            let mut game = Game2d::new();
            game.set_lockstep(true);
            example(&mut game, &mut lib).expect("мир сразу");
            game.use_threads(&lib);
            game.action(Action::Right, true);
            for k in 0..=90u32 {
                game.update(k as f32 / 60.0, &mut lib);
                if let Some(p) = pause {
                    std::thread::sleep(p);
                }
            }
            let steps = game.logic().unwrap().steps();
            (steps, game.scene().player.unwrap().at)
        };
        let (fast, at_fast) = run(None);
        let (slow, at_slow) = run(Some(std::time::Duration::from_millis(30)));
        assert_eq!(fast, 90, "кадр — ровно шаг");
        assert_eq!(slow, 90, "медленные кадры — те же шаги");
        assert_eq!(at_fast, at_slow, "скорость прогона не меняет игру");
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

    /// Пр.2: переход на другой уровень ставит героя у названного предмета нового мира.
    #[test]
    fn travel_puts_the_hero_at_the_named_thing() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        example(&mut game, &mut lib);
        let dir = Path::new(crate::EXAMPLE_DIR);
        let text = std::fs::read_to_string(dir.join("level-cellar.rscene")).unwrap();
        let accepted = game
            .travel_to(&text, Some(dir), "дверь во двор", &mut lib)
            .expect("мир сразу");
        assert!(accepted.fresh);
        game.update(0.5, &mut lib);
        let hero = game.scene().player.as_ref().expect("герой").at;
        assert!((hero[0] + 2.4).abs() < 0.05, "{hero:?}");
        assert!(game.game().travel.is_none(), "стоит в двери — не уходит");
    }

    /// Пр.3: на новый уровень герой приходит с тем здоровьем, что было; при смене файла
    /// клавишей N (другой файл, не переход) — с начальным.
    #[test]
    fn travel_carries_the_health_and_a_plain_switch_does_not() {
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        let dir = Path::new(crate::EXAMPLE_DIR);
        let yard = std::fs::read_to_string(dir.join("level-yard.rscene")).unwrap();
        let cellar = std::fs::read_to_string(dir.join("level-cellar.rscene")).unwrap();
        game.set_file(&yard, Some(dir), &mut lib)
            .expect("мир сразу");
        let world = game.world.as_mut().unwrap();
        world.debug(&crate::DebugCommand::Health(2)).unwrap();
        assert_eq!(world.carry().heroes[0].hp, 2);
        game.travel_to(&cellar, Some(dir), "дверь во двор", &mut lib)
            .expect("мир сразу");
        let carry = game.world.as_mut().unwrap().carry();
        assert_eq!((carry.heroes[0].hp, carry.heroes[0].controlled), (2, true));
        game.switch_file(&yard, Some(dir), &mut lib)
            .expect("мир сразу");
        assert_eq!(game.world.as_mut().unwrap().carry().heroes[0].hp, 5);
    }

    /// Дм.1: все уровни демо (games/demo) открываются, у каждого героя есть; каждая дверь
    /// ведёт в существующий уровень, и там есть предмет, у которого герой появится.
    #[test]
    fn demo_levels_open_and_their_doors_lead_somewhere() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        assert!(root.join("project.ron").is_file(), "нет файла проекта демо");
        let dir = root.join("scenes");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "rscene"))
            .collect();
        files.sort();
        assert!(files.len() >= 4, "уровней демо: {}", files.len());
        let (mut finishes, mut ends) = (0, 0);
        let names = |file: &crate::SceneFile| -> Vec<String> {
            file.nodes.iter().map(|n| n.name.clone()).collect()
        };
        for path in &files {
            let text = std::fs::read_to_string(path).unwrap();
            let file = crate::SceneFile::parse_in(&text, Some(&dir))
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(
                names(&file).iter().any(|n| n == "герой"),
                "{}",
                path.display()
            );
            let mut lib = ShapeLibrary::new(0.0005);
            let mut game = Game2d::new();
            game.set_file(&text, Some(&dir), &mut lib)
                .expect("мир сразу");
            game.update(0.1, &mut lib);
            assert!(
                game.scene().player.is_some(),
                "{}: нет героя",
                path.display()
            );
            assert!(
                file.title.is_some(),
                "{}: нет названия уровня",
                path.display()
            );
            for exit in file.nodes.iter().filter_map(|n| n.exit.as_ref()) {
                finishes += usize::from(exit.finish);
                if exit.to.trim().is_empty() {
                    // Конец игры (финиш без `to`): за ним титры.
                    assert!(
                        exit.finish,
                        "{}: выход без to — только финиш",
                        path.display()
                    );
                    ends += 1;
                    continue;
                }
                let target = root.join(&exit.to);
                let other = std::fs::read_to_string(&target)
                    .unwrap_or_else(|e| panic!("{}: дверь в {}: {e}", path.display(), exit.to));
                let other = crate::SceneFile::parse_in(&other, Some(&dir)).unwrap();
                assert!(
                    names(&other).contains(&exit.point),
                    "{}: в {} нет «{}»",
                    path.display(),
                    exit.to,
                    exit.point
                );
            }
        }
        // Дм.5: каждый уровень кончается финишем «Уровень пройден», последний — концом игры.
        assert_eq!(finishes, files.len());
        assert_eq!(ends, 1, "один конец игры");
    }

    /// Пр.5: игра сохраняется на втором уровне и загружается в другом запуске: уровень
    /// тот же, здоровье то же, первый уровень помнится.
    #[test]
    fn the_whole_game_saves_and_loads_without_a_window() {
        let dir = Path::new(crate::EXAMPLE_DIR);
        let yard = std::fs::read_to_string(dir.join("level-yard.rscene")).unwrap();
        let cellar = std::fs::read_to_string(dir.join("level-cellar.rscene")).unwrap();
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        game.name_level("scenes/level-yard.rscene");
        game.set_file(&yard, Some(dir), &mut lib)
            .expect("мир сразу");
        game.world
            .as_mut()
            .unwrap()
            .debug(&crate::DebugCommand::Health(2))
            .unwrap();
        game.name_level("scenes/level-cellar.rscene");
        game.travel_to(&cellar, Some(dir), "дверь во двор", &mut lib)
            .expect("мир сразу");
        let save = game.game_save(4).unwrap();
        assert_eq!(save.level, "scenes/level-cellar.rscene");
        assert_eq!(save.levels.len(), 2);

        let mut lib = ShapeLibrary::new(0.0005);
        let mut later = Game2d::new();
        later.name_level("scenes/level-yard.rscene");
        later
            .set_file(&yard, Some(dir), &mut lib)
            .expect("мир сразу");
        let accepted = later
            .load_game(save.clone(), &cellar, Some(dir), &mut lib)
            .expect("мир сразу");
        assert!(accepted.fresh);
        assert!(matches!(later.take_game_reply(), Some(Ok(_))));
        assert_eq!(later.world.as_mut().unwrap().carry().heroes[0].hp, 2);
        assert_eq!(later.levels.level(), "scenes/level-cellar.rscene");
        assert_eq!(later.levels.seen(), 1);
    }

    /// Пр.5 в окне: то же через поток логики и файл на диске.
    #[test]
    fn the_whole_game_saves_and_loads_through_the_logic_thread() {
        let dir = Path::new(crate::EXAMPLE_DIR);
        let yard = std::fs::read_to_string(dir.join("level-yard.rscene")).unwrap();
        let cellar = std::fs::read_to_string(dir.join("level-cellar.rscene")).unwrap();
        let wait = |game: &mut Game2d, lib: &mut ShapeLibrary| {
            let started = Instant::now();
            while game.poll(lib).is_none() {
                assert!(started.elapsed().as_secs() < 30, "загрузка зависла");
                std::thread::yield_now();
            }
        };
        let mut lib = ShapeLibrary::new(0.0005);
        let mut game = Game2d::new();
        game.name_level("scenes/level-yard.rscene");
        game.set_file(&yard, Some(dir), &mut lib)
            .expect("мир сразу");
        game.use_threads(&lib);
        game.name_level("scenes/level-cellar.rscene");
        assert!(
            game.travel_to(&cellar, Some(dir), "дверь во двор", &mut lib)
                .is_none()
        );
        wait(&mut game, &mut lib);
        let logic = game.logic().unwrap();
        logic.debug(crate::DebugCommand::Health(3));
        let file = std::env::temp_dir()
            .join(format!("reyvec-game-save-{}", std::process::id()))
            .join("game.ron");
        let reply = logic
            .save_game(&file, 9)
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("ответ потока логики");
        assert!(reply.is_ok(), "{reply:?}");
        let save = crate::GameSave::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            (save.level.as_str(), save.coins),
            ("scenes/level-cellar.rscene", 9)
        );
        assert_eq!(save.levels.len(), 2);
        assert_eq!(save.levels[&save.level].heroes[0].hp, 3);

        // «Новая игра» и загрузка: герой снова в погребе с тем же здоровьем.
        game.name_level("scenes/level-yard.rscene");
        assert!(game.switch_file(&yard, Some(dir), &mut lib).is_none());
        wait(&mut game, &mut lib);
        assert!(game.load_game(save, &cellar, Some(dir), &mut lib).is_none());
        wait(&mut game, &mut lib);
        let started = Instant::now();
        let reply = loop {
            if let Some(r) = game.take_game_reply() {
                break r;
            }
            assert!(started.elapsed().as_secs() < 30, "ответа нет");
            std::thread::yield_now();
        };
        assert!(reply.is_ok(), "{reply:?}");
        let again = game
            .logic()
            .unwrap()
            .save_game(&file, 0)
            .recv_timeout(std::time::Duration::from_secs(30))
            .expect("ответ потока логики");
        assert!(again.is_ok(), "{again:?}");
        let save = crate::GameSave::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(save.level, "scenes/level-cellar.rscene");
        assert_eq!(save.levels[&save.level].heroes[0].hp, 3);
        assert_eq!(save.levels.len(), 2);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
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
        let steps = game.update(0.5, &mut lib);
        assert_eq!(steps.len(), 30, "полсекунды — 30 шагов по 1/60");
        assert!(steps.iter().all(|s| s.player.is_some()));
        let x0 = steps[0].player.expect("герой")[0] as f32;
        let x1 = game.scene().player.expect("герой").at[0];
        assert!(x1 > x0 + 0.5, "герой бежит вправо: {x0} → {x1}");
    }
}
