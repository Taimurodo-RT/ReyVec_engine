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
use reyvec_scene::{Accepted, Game, PlayScript, PlayStep, Scene, SceneLoadTime, SceneLogic};
use reyvec_space::{SpaceDraw, SpaceScene, StageView};
use reyvec_vector::ShapeLibrary;

/// Пример 2D-сцены, когда своего файла нет: «первая комната».
fn example() -> (&'static str, &'static Path) {
    (reyvec_scene::EXAMPLE, Path::new(reyvec_scene::EXAMPLE_DIR))
}

/// Игра программы: один мир уровня ([`Game`], шаг С.1) — лист (`flat`) и объём (`space`)
/// достаются прямо с хозяина.
#[derive(Default)]
pub struct GameHost {
    /// Мир уровня.
    pub world: Game,
    /// Первая сцена «3D», которая читается в фоне ([`Self::start_in_background`]):
    /// окно уже рисует, ответ принимается в [`Self::poll_space`].
    pending_space: Option<std::sync::mpsc::Receiver<Result<SpaceScene, String>>>,
    /// Папка файла 2D-сцены: от неё считаются пути в сцене (скрипты, картинки).
    scene_dir: Option<std::path::PathBuf>,
    /// Папка файла сцены «3D»: там ищутся `models/` и файлы моделей (М.2).
    space_dir: Option<std::path::PathBuf>,
}

impl std::ops::Deref for GameHost {
    type Target = Game;
    fn deref(&self) -> &Game {
        &self.world
    }
}

impl std::ops::DerefMut for GameHost {
    fn deref_mut(&mut self) -> &mut Game {
        &mut self.world
    }
}

impl GameHost {
    pub fn new() -> Self {
        Self {
            world: Game::new(),
            pending_space: None,
            scene_dir: None,
            space_dir: None,
        }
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

    /// Первые файлы сцен из настроек окна (или примеры) и потоки: зовётся сразу после
    /// [`WindowRenderer::new`]. Файлы читает игра, графика получает готовое (Д.7в).
    pub fn start(&mut self, renderer: &mut WindowRenderer, files: &reyvec_gpu::UserFiles) {
        self.start_with(renderer, files, false);
    }

    /// Как [`Self::start`], но сцена «3D» читается в фоновом потоке: окно открывается
    /// и рисует сразу (с ходом загрузки в заголовке, [`Self::space_loading`]), а сцена
    /// появляется, когда готова ([`Self::poll_space`]). Для окна, где сидит человек;
    /// сценарии и замеры читают сцену до первого кадра, как раньше.
    pub fn start_in_background(
        &mut self,
        renderer: &mut WindowRenderer,
        files: &reyvec_gpu::UserFiles,
    ) {
        self.start_with(renderer, files, true);
    }

    fn start_with(
        &mut self,
        renderer: &mut WindowRenderer,
        files: &reyvec_gpu::UserFiles,
        background: bool,
    ) {
        renderer.set_assets(self.space.assets());
        self.scene_dir = files.scene_dir.clone();
        self.space_dir = files.space_dir.clone();
        let (text, dir) = files.scene_text(example());
        self.load_scene(renderer, text, dir, false);
        let (text, dir) = files.space_text(reyvec_space::space_file::EXAMPLE);
        if background {
            self.pending_space = read_in_background(text, dir, self.space.assets());
        }
        if self.pending_space.is_none() {
            self.space.load(text, dir);
        }
        // Мир с объёмом и листом (С.4): лист рисуется в кадре объёма.
        renderer.set_world_sheet(self.sheet());
        // Окно: файл сцены режется в потоке загрузки, логика шагает в своём потоке.
        renderer.use_threads();
        if let Some(library) = renderer.shapes_mut() {
            self.flat.use_threads(library);
        }
    }

    fn load_scene(
        &mut self,
        renderer: &mut WindowRenderer,
        text: &str,
        dir: Option<&Path>,
        switch: bool,
    ) {
        let Some(library) = renderer.shapes_mut() else {
            return;
        };
        let accepted = if switch {
            self.flat.switch_file(text, dir, library)
        } else {
            self.flat.set_file(text, dir, library)
        };
        renderer.accept_world(accepted);
    }

    /// Папка, от которой считаются пути 2D-сцены (скрипты, картинки): редактор открывает
    /// сцену из другой папки проекта. Действует со следующего [`Self::switch_scene_file`]
    /// или [`Self::set_scene_file`].
    pub fn set_scene_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.scene_dir = dir;
    }

    /// Новый текст файла 2D-сцены (после сохранения файла). Ошибка — в
    /// [`Self::scene_error`], рисуется прошлая сцена.
    pub fn set_scene_file(&mut self, renderer: &mut WindowRenderer, text: &str) {
        let dir = self.scene_dir.clone();
        self.load_scene(renderer, text, dir.as_deref(), false);
    }

    /// Другой файл 2D-сцены той же папки (N, 6.13): герой встаёт на место из нового
    /// файла.
    pub fn switch_scene_file(&mut self, renderer: &mut WindowRenderer, text: &str) {
        let dir = self.scene_dir.clone();
        self.load_scene(renderer, text, dir.as_deref(), true);
    }

    /// Другой уровень, на который герой пришёл через выход (Пр.2): в нём он появляется
    /// у предмета `point` (пусто — на точке появления уровня).
    pub fn travel_scene_file(&mut self, renderer: &mut WindowRenderer, text: &str, point: &str) {
        let dir = self.scene_dir.clone();
        let Some(library) = renderer.shapes_mut() else {
            return;
        };
        let accepted = self.flat.travel_to(text, dir.as_deref(), point, library);
        renderer.accept_world(accepted);
    }

    /// Загрузить всю игру (Пр.5): `text` — файл уровня, на котором сохранились.
    pub fn load_game_file(
        &mut self,
        renderer: &mut WindowRenderer,
        save: reyvec_scene::GameSave,
        text: &str,
    ) {
        let dir = self.scene_dir.clone();
        let Some(library) = renderer.shapes_mut() else {
            return;
        };
        let accepted = self.flat.load_game(save, text, dir.as_deref(), library);
        renderer.accept_world(accepted);
    }

    /// Состояние игры последнего шага (Ар.3б): плашки над целями, хозяин уровня,
    /// говорящие, «Места», подсказка, монеты, переход, меню, свои действия. Окно берёт
    /// его здесь, у игры: графика его не видит.
    pub fn view(&self) -> &reyvec_scene::GameView {
        self.flat.game()
    }

    /// Герой просит перейти на другой уровень (Пр.2): выход или `scene.travel` скрипта.
    pub fn travel(&self) -> Option<std::sync::Arc<reyvec_scene::Travel>> {
        self.flat.game().travel.clone()
    }

    /// Забыть просьбу о переходе (Пр.6): «Симуляция» редактора уровни не меняет — она
    /// показывает надпись «здесь переход на уровень …» и зовёт это, чтобы следующий вход
    /// в выход попросил снова.
    pub fn forget_travel(&mut self) {
        self.flat.forget_travel();
    }

    /// Герой вошёл в дверь на другой лист уровня (С.7г, провод `Enter`): игра переходит
    /// на этот лист. Возвращает файл его сцены — хозяин открывает его как другой файл
    /// ([`Self::switch_scene_file`]) и говорит графике новое место листа
    /// ([`WindowRenderer::set_world_sheet`]).
    pub fn enter_wanted_sheet(&mut self) -> Option<std::path::PathBuf> {
        let k = self.world.wants_sheet()?;
        self.world.enter_sheet(k)
    }

    /// Хранилище файлов игры (Ар.4): модели сцен 3D, производные от них; слежка за
    /// файлом сцены идёт через него же.
    pub fn assets(&mut self) -> std::sync::Arc<reyvec_scene::Assets> {
        self.space.assets()
    }

    /// Новый текст файла сцены «3D» (после сохранения файла). Ошибка — в
    /// [`Self::space_error`], рисуется прошлая сцена.
    pub fn set_space_file(&mut self, text: &str) {
        // Новый текст важнее первой сцены, которая ещё читается в фоне.
        self.pending_space = None;
        let dir = self.space_dir.clone();
        self.space.load(text, dir.as_deref());
    }

    /// Сцена «3D» из фонового потока готова — принять её (физика, логика) и отдать
    /// графике. Зовётся каждый кадр, пока [`Self::space_loading`] что-то показывает.
    pub fn poll_space(&mut self) {
        let Some(rx) = &self.pending_space else {
            return;
        };
        let parsed = match rx.try_recv() {
            Ok(parsed) => parsed,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("поток загрузки сцены 3D упал".to_owned())
            }
        };
        self.pending_space = None;
        self.space.loaded(parsed);
    }

    /// Пока сцена «3D» читается в фоне — сколько моделей готово и сколько всего
    /// (всего 0 — моделей ещё не считали).
    pub fn space_loading(&self) -> Option<(usize, usize)> {
        self.pending_space
            .as_ref()
            .map(|_| reyvec_space::space_file::load_progress())
    }

    /// Текст сцены «3D» из папки `dir` (там ищутся `models/` и файлы моделей): так
    /// редактор показывает модель формы на подставке (М.2).
    pub fn set_space_file_in(&mut self, text: &str, dir: Option<std::path::PathBuf>) {
        self.space.set_file(None);
        self.space_dir = dir;
        self.set_space_file(text);
    }

    /// Файл сцены «3D» с диска (Ар.7б): папка — от него, а ошибка начинается с его имени.
    /// Так же, как [`Self::set_space_file_in`].
    pub fn set_space_file_at(&mut self, text: &str, path: &std::path::Path) {
        self.space_dir = path.parent().map(std::path::Path::to_path_buf);
        self.space.set_file(Some(path.to_path_buf()));
        self.set_space_file(text);
    }

    /// Имя файла сцены «3D» для ошибок (Ар.7б), если сцена пришла из файла: первая
    /// сцена окна и перечитывание после сохранения.
    pub fn set_space_path(&mut self, path: Option<std::path::PathBuf>) {
        self.space.set_file(path);
    }

    /// Сцена «3D» из папки `dir`, которую уже разобрали (`SpaceScene::parse_in`) в
    /// другом потоке: так редактор читает большой уровень в фоне, не замирая, и не
    /// разбирает его второй раз. Ошибка — как у [`Self::set_space_file`].
    pub fn set_space_parsed(
        &mut self,
        dir: Option<std::path::PathBuf>,
        parsed: Result<SpaceScene, String>,
    ) {
        self.pending_space = None;
        self.space.set_file(None);
        self.space_dir = dir;
        self.space.loaded(parsed);
    }

    /// Взрыв в сцене «3D» перед камерой (9.15, Y), с воронкой, если взгляд встретил
    /// землю (10.17). Сколько тел задело; `None` — в сцене нет ни физики, ни земли.
    pub fn space_blast(&mut self, renderer: &mut WindowRenderer) -> Option<usize> {
        let c = renderer.space_camera();
        let spot = self.space.stage()?.blast_spot(c.eye, c.forward());
        let Some(crater) = spot.crater else {
            return self.space.blast(spot.at, spot.radius, spot.speed);
        };
        if self.space_edit_terrain(&crater) {
            self.space.edit_terrain(crater);
        }
        Some(
            self.space
                .blast(spot.at, spot.radius, spot.speed)
                .unwrap_or(0),
        )
    }

    /// Мир столкновений сцены «3D» есть: сцене без тел он строится по запросу.
    fn space_ensure(&mut self, _renderer: &WindowRenderer) -> Result<(), String> {
        self.space.ensure_drawn()
    }

    /// Правка земли сцены «3D» у копии для рисования (10.17; лучи — только задетые
    /// куски). `true` — земля изменилась: правку надо повторить у физики
    /// ([`reyvec_scene::Game3d::edit_terrain`]).
    pub fn space_edit_terrain(&mut self, edit: &reyvec_space::TerrainEdit) -> bool {
        self.space.stage_mut().is_some_and(|s| s.edit_terrain(edit))
    }

    /// Сцена «3D», которая рисуется (её копия у мира, Ар.5в).
    pub fn space_scene(&self) -> Option<&SpaceScene> {
        self.space.stage().map(reyvec_space::SpaceStage::scene)
    }

    /// Экран интерфейса в мире под мышью (И.7б): `cursor` — точка окна в пикселях.
    pub fn world_screen_at(
        &self,
        renderer: &WindowRenderer,
        cursor: [f32; 2],
    ) -> Option<(String, [f32; 2])> {
        let stage = self.space.stage()?;
        renderer.world_screen_at(cursor, |o, d| stage.screen_at(o, d))
    }

    /// Камера «поднести к лицу» (И.7в) перед экраном под мышью или под серединой кадра.
    pub fn close_up_camera(
        &self,
        renderer: &WindowRenderer,
        cursor: Option<[f32; 2]>,
    ) -> Option<reyvec_sdf::Camera3D> {
        let stage = self.space.stage()?;
        renderer.close_up_camera(cursor, |o, d| stage.screen_face_at(o, d))
    }

    /// Человечек в сцене «3D» (9.17, U): встать там, где камера, или уйти в полёт.
    /// `Ok(true)` — ходим; ошибка — мир столкновений не построился.
    pub fn space_walk_toggle(&mut self, renderer: &WindowRenderer) -> Result<bool, String> {
        if self.space.walking() {
            self.space.stop_walk();
            return Ok(false);
        }
        self.space_ensure(renderer)?;
        self.space
            .start_walk(renderer.space_camera().eye.to_array());
        Ok(true)
    }

    /// Ходьба за кадр (9.17), если человечек ходит: мышь крутит голову `camera`, клавиши
    /// `input` ведут человечка, глаза камеры — его глаза. У героя от третьего лица
    /// (Жн.23) камера за плечом: луч от головы к ней не пускает её за стену, `zoom`
    /// (колесо) приближает. `false` — не ходим, камера не тронута.
    pub fn space_walk_step(
        &mut self,
        renderer: &WindowRenderer,
        camera: &mut reyvec_sdf::Camera3D,
        input: &reyvec_sdf::FlyInput,
        dt: f32,
        zoom: &mut f32,
    ) -> bool {
        if self.space_walker_eye(renderer).is_none() {
            return false;
        }
        let (wish, jump) = crate::fly::walk_wish(camera, input, dt);
        self.space.walk(wish, jump);
        let Some(eye) = self.space_walker_eye(renderer) else {
            return true;
        };
        camera.eye = glam::Vec3::from(eye);
        let (near, far) = self.space.hero().map_or((0.0, 0.0), |h| (h.near, h.far));
        // Зоны камеры (Жн.15 в 3D): расстояние и высота по зоне, где герой.
        if let Some((distance, height)) = self.space.hero_camera(eye, dt) {
            let distance = distance.max(0.1);
            let want = (distance * *zoom).clamp(near.min(distance), far.max(distance));
            *zoom = want / distance;
            let lift = height - reyvec_scene::space_physics::EYE_HEIGHT;
            let head = [eye[0], eye[1] + lift, eye[2]];
            let forward = camera.forward();
            let free = self.space.boom((-forward).to_array(), want, lift);
            camera.eye =
                glam::Vec3::from(
                    self.space
                        .shoulder(head, forward.to_array(), want, free, dt),
                );
        }
        true
    }

    /// «Тест» уровня 3D из редактора (Жн.27): герой сцены встаёт под камерой (глаза —
    /// на месте камеры, дальше он падает на пол). `false` — героя в сцене нет.
    pub fn space_hero_here(&mut self, renderer: &WindowRenderer) -> bool {
        if self.space.hero().is_none() {
            return false;
        }
        let eye = renderer.space_camera().eye;
        self.space.start_walk(eye.to_array());
        true
    }

    /// E (9.17б): нажать кнопку, на которую смотрит камера. Имя нажатой кнопки.
    pub fn space_press(&mut self, renderer: &WindowRenderer) -> Option<String> {
        let c = renderer.space_camera();
        self.space.press(c.eye.to_array(), c.forward().to_array())
    }

    /// Где глаза человечка (9.17); `None` — не ходим.
    pub fn space_walker_eye(&self, renderer: &WindowRenderer) -> Option<[f32; 3]> {
        self.space.walker_eye(renderer.space_time()?)
    }

    /// Отладочный показ сцены «3D» (9.19) около камеры; сцене без тел мир столкновений
    /// строится при первом вызове.
    pub fn space_debug(&mut self, renderer: &mut WindowRenderer) -> Result<SpaceDebug, String> {
        self.space_ensure(renderer)?;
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
        example()
    }
    /// Лист в кадре объёма (С.4) — только у файла уровня, где есть и объём, и лист.
    fn sheet(&self) -> Option<reyvec_frame::Sheet> {
        self.world
            .world()
            .filter(|w| w.space.is_some() && !w.sheets.is_empty())
            .map(|_| self.world.sheet().clone())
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
    render_headless_world(options, scene, play, None)
}

/// Как [`render_headless_play`], но мир открыт из файла уровня `world` (С.4): лист в
/// кадре объёма.
pub fn render_headless_world(
    options: &reyvec_gpu::GpuOptions,
    scene: &reyvec_gpu::HeadlessScene,
    play: Option<&reyvec_gpu::HeadlessPlay>,
    world: Option<reyvec_scene::WorldFile>,
) -> Result<reyvec_gpu::HeadlessImage, reyvec_gpu::GpuError> {
    let mut game = GameHost::new();
    if let Some(world) = world {
        game.set_world(world);
    }
    reyvec_gpu::render_headless_play(options, scene, play, &mut game)
}

/// Читает сцену «3D» в своём потоке; ответ — в приёмнике. `None` — поток не запустился.
fn read_in_background(
    text: &str,
    dir: Option<&Path>,
    assets: std::sync::Arc<reyvec_scene::Assets>,
) -> Option<std::sync::mpsc::Receiver<Result<SpaceScene, String>>> {
    let (text, dir) = (text.to_owned(), dir.map(Path::to_path_buf));
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("загрузка сцены 3D".into())
        .spawn(move || {
            let t = std::time::Instant::now();
            let parsed = SpaceScene::parse_with(&text, dir.as_deref(), Some(&assets));
            tracing::info!("Сцена 3D прочитана за {:.1} с", t.elapsed().as_secs_f32());
            let _ = tx.send(parsed);
        });
    match spawned {
        Ok(_) => Some(rx),
        Err(e) => {
            tracing::warn!("Поток загрузки сцены 3D не запустился: {e}");
            None
        }
    }
}
