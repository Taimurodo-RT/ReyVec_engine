//! Одна дверь из редактора в движок (шаг Д.2а, `docs/engine-modules.md`).
//!
//! Всё, что редактор просит у графики и у идущей игры, проходит через [`EditorEngine`].
//! Остальной редактор (вкладки, каркас) движок напрямую не зовёт. Когда движок меняется
//! (игра вышла из графики в Д.3, настройки вида одной структурой в Д.4), правится
//! только этот файл. С Д.3в игра (`GameHost`) лежит здесь же, рядом с графикой: графика
//! получает её ссылкой в кадр и в загрузку файлов сцен.
//!
//! Договорённость с каркасом редактора (`docs/editor-growth.md`): этот файл зависит
//! только от движка и документа уровня, не от `ui.rs`/`EditorUi`.

use std::sync::Arc;

use reyvec_app::for_editor::GameHost;
use reyvec_gpu::{
    DemoScene, FrameImage, FrameStatus, GpuError, GpuFrameTimings, GpuOptions, RendererOptions,
    SpaceScale, UiFrame, UserFiles, WindowRenderer,
};
use winit::window::Window;

/// Движок, каким его видит редактор.
pub(crate) struct EditorEngine {
    renderer: WindowRenderer,
    game: GameHost,
    /// Последняя показанная просьба о переходе (адрес её `Arc`): снятие доходит до мира
    /// за шаг-два, и та же просьба может прийти ещё кадр-другой.
    last_travel: usize,
}

impl EditorEngine {
    /// Открывает графику в окне редактора. Уровень играется в сцене «из файла»,
    /// с паузы, камера идёт за героем.
    pub(crate) fn open(
        window: Arc<Window>,
        size: [u32; 2],
        gpu: GpuOptions,
        vsync: bool,
        files: UserFiles,
    ) -> Result<Self, GpuError> {
        let mut game = GameHost::new();
        let mut renderer = WindowRenderer::new(
            window,
            size,
            &RendererOptions {
                gpu,
                vsync,
                hot_reload: false,
                files,
            },
        )?;
        game.start(&mut renderer);
        renderer.set_scene(DemoScene::File);
        let msaa = renderer.msaa_default();
        renderer.set_msaa(msaa);
        game.flat.set_paused(true);
        renderer.set_follow(true);
        Ok(Self {
            renderer,
            game,
            last_travel: 0,
        })
    }

    /// Модели и текстуры нового уровня 3D уходят на видеокарту по частям, без замирания
    /// кадра (для окна, где сидит человек; снимки ждут всё сразу).
    pub(crate) fn set_background_uploads(&mut self, on: bool) {
        self.renderer.set_background_uploads(on)
    }

    pub(crate) fn adapter_name(&self) -> String {
        self.renderer.adapter().name.clone()
    }

    // Ниже — то, что редактор берёт у графики и у игры. Игра (`scene_logic`,
    // `game_action`, `set_game_paused`, ошибки файлов) — у `GameHost` (Д.3в).

    /// Камера векторных сцен (сдвиг и приближение).
    pub(crate) fn camera(&self) -> reyvec_vector::Camera2D {
        self.renderer.camera()
    }

    /// Свои действия игры сцены из файла (9.13в); без сцены — пусто.
    pub(crate) fn file_actions(&self) -> std::sync::Arc<Vec<reyvec_scene::GameActionDesc>> {
        self.renderer
            .file_game()
            .map(|g| g.actions.clone())
            .unwrap_or_default()
    }

    /// Действие игрока нажато или отпущено (6.1, сцена «из файла»).
    pub(crate) fn game_action(&mut self, action: reyvec_scene::game::Action, down: bool) {
        self.game.flat.action(action, down)
    }

    /// Своё действие игры номер `i` нажато или отпущено (9.13в).
    pub(crate) fn game_custom(&mut self, i: usize, down: bool) {
        self.game.flat.custom_action(i, down)
    }

    /// Сколько видеокарта потратила на недавний кадр и его проходы. Замер приходит с
    /// опозданием на пару кадров (пока видеокарта их доделывает). `None`, если замеров нет.
    pub(crate) fn gpu_timings(&self) -> Option<&GpuFrameTimings> {
        self.renderer.gpu_timings()
    }

    /// 2.5D-вид уровня из файла (7.9): включён ли.
    pub(crate) fn level_view(&self) -> bool {
        self.renderer.level_view()
    }

    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub(crate) fn post_aa(&self) -> bool {
        self.renderer.post_aa()
    }

    /// Режим показа кадров словами: с вертикальной синхронизацией или без.
    pub(crate) fn present_mode_name(&self) -> &'static str {
        self.renderer.present_mode_name()
    }

    /// Игра шагает вместе с кадрами (Бп.4): логика 2D делает ровно столько шагов,
    /// сколько прошло времени кадров, кадр 3D ждёт свой шаг физики.
    pub(crate) fn set_lockstep(&mut self, on: bool) {
        self.game.set_lockstep(on);
    }

    /// Файл 2D-сцены ещё разбирается в фоне (прошлая правка не дошла до кадра).
    pub(crate) fn scene_loading(&self) -> bool {
        self.game.flat.loading()
    }

    /// Всё отпущено (окно потеряло фокус).
    pub(crate) fn release_game_input(&mut self) {
        self.game.flat.release_all()
    }

    /// Рисует один кадр. `size`: текущий размер окна в пикселях, `time`: секунды с запуска,
    /// `ui`: панель egui поверх кадра (если есть).
    pub(crate) fn render(
        &mut self,
        size: [u32; 2],
        time: f32,
        ui: Option<UiFrame>,
    ) -> Result<FrameStatus, GpuError> {
        let world = self.game.feed(&mut self.renderer, time);
        self.renderer.render(size, time, world, ui)
    }

    /// Попросить снимок кадра: следующий нарисованный кадр (с панелью, как на экране)
    /// скопируется в память, а через пару кадров его отдаст [`Self::take_snapshot`].
    /// `false`, если видеокарта не умеет копировать картинки окна.
    pub(crate) fn request_snapshot(&mut self) -> bool {
        self.renderer.request_snapshot()
    }

    /// Сообщить, что окно поменяло размер: swapchain пересоздастся перед следующим кадром.
    pub(crate) fn resize(&mut self) {
        self.renderer.resize()
    }

    /// Ошибка в последнем сохранении файла сцены.
    pub(crate) fn scene_error(&self) -> Option<String> {
        self.game.scene_error()
    }

    /// Поток логики сцены из файла (для консоли разработчика, 6.11).
    pub(crate) fn scene_logic(&self) -> Option<&reyvec_scene::SceneLogic> {
        self.game.logic()
    }

    /// Какая сцена песочницы рисуется.
    pub(crate) fn scene(&self) -> DemoScene {
        self.renderer.scene()
    }

    /// Ставит камеру векторных сцен со следующего кадра.
    pub(crate) fn set_camera(&mut self, camera: reyvec_vector::Camera2D) {
        self.renderer.set_camera(camera)
    }

    /// Включает или выключает камеру за персонажем.
    pub(crate) fn set_follow(&mut self, on: bool) {
        self.renderer.set_follow(on)
    }

    /// Пр.6: герой вошёл в выход на другой уровень (или скрипт, провод попросили
    /// переход). «Симуляция» уровни не меняет: просьба снимается, ответ — уровень и
    /// предмет, у которого герой появился бы. Каждая просьба приходит один раз.
    pub(crate) fn take_travel(&mut self) -> Option<(String, String)> {
        let t = self.game.travel()?;
        self.game.forget_travel();
        let at = Arc::as_ptr(&t) as *const () as usize;
        if at == self.last_travel {
            return None;
        }
        self.last_travel = at;
        Some((t.level.clone(), t.point.clone()))
    }

    /// Пауза игры (6.10б, открыто меню).
    pub(crate) fn set_game_paused(&mut self, on: bool) {
        self.game.flat.set_paused(on)
    }

    /// Интерфейс игры для следующих кадров (решение 0022): списки рисования экранов
    /// `reyvec-ui`, атлас его букв и номер версии файла (`key`). Атлас загружается на
    /// видеокарту, только когда `key` поменялся. Слоёв несколько, снизу вверх (полоска
    /// здоровья под меню); пусто — интерфейса нет.
    pub(crate) fn set_game_ui(
        &mut self,
        ui: &[(&reyvec_ui::UiDraw, &reyvec_text::GlyphAtlas, u64)],
    ) -> Result<(), GpuError> {
        self.renderer.set_game_ui(ui)
    }

    /// Экраны интерфейса в мире, которые просит сцена «3D» (монитор, табло): имя и
    /// размер картинки.
    pub(crate) fn space_screens(&self) -> Vec<(String, [u32; 2])> {
        self.renderer.space_screens()
    }

    /// Картинки экранов в мире для следующих кадров (как у игры, И.7).
    pub(crate) fn set_world_ui(
        &mut self,
        screens: &[reyvec_gpu::WorldUi<'_>],
    ) -> Result<(), GpuError> {
        self.renderer.set_world_ui(screens)
    }

    /// Растяжение уменьшенной «3D» способом FSR 1 (Гр.1): включено ли.
    pub(crate) fn space_fsr1(&self) -> bool {
        self.renderer.space_fsr1()
    }

    /// Растяжение FSR 1 со следующего кадра (Пд.7).
    pub(crate) fn set_space_fsr1(&mut self, on: bool) {
        self.renderer.settings_mut().space_fsr1 = on
    }

    /// Отсев кусочков моделей, закрытых другими (Кл.2): включён ли.
    pub(crate) fn model_occlusion(&self) -> bool {
        self.renderer.model_occlusion()
    }

    /// Отсев закрытых моделей со следующего кадра (Пд.7).
    pub(crate) fn set_model_occlusion(&mut self, on: bool) {
        self.renderer.settings_mut().model_occlusion = on
    }

    /// Включает и выключает сглаживание 3D по картинке со следующего кадра.
    pub(crate) fn set_post_aa(&mut self, on: bool) {
        self.renderer.settings_mut().post_aa = on
    }

    /// Ровный фон в окне просмотра вместо сцены (цвет линейный, RGBA): интерфейс игры
    /// рисуется на нём, без уровня позади (редактор экранов). `None` — снова сцена.
    /// Работает только вместе с [`Self::set_view_rect`].
    pub(crate) fn set_scene_backdrop(&mut self, color: Option<[f32; 4]>) {
        self.renderer.set_scene_backdrop(color)
    }

    /// Папка, от которой считаются пути сцены «из файла» (скрипты, картинки): редактор
    /// открывает сцену из другой папки проекта. Действует со следующего
    /// [`GameHost::switch_scene_file`] или [`GameHost::set_scene_file`].
    pub(crate) fn set_scene_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.renderer.set_scene_dir(dir)
    }

    /// Новый текст файла сцены для сцены «из файла» (после сохранения файла). Если в нём
    /// ошибка, рисуется прошлая сцена, а ошибка видна в [`WindowRenderer::scene_error`].
    pub(crate) fn set_scene_file(&mut self, text: &str) {
        self.game.set_scene_file(&mut self.renderer, text)
    }

    /// Переключает сцену песочницы со следующего кадра.
    pub(crate) fn set_scene(&mut self, scene: DemoScene) {
        self.renderer.set_scene(scene)
    }

    /// Ставит камеру сцены «3D» со следующего кадра.
    pub(crate) fn set_space_camera(&mut self, camera: reyvec_sdf::Camera3D) {
        self.renderer.set_space_camera(camera)
    }

    /// Текст сцены «3D» из папки `dir` (там ищутся `models/` и файлы моделей): так
    /// редактор показывает модель формы на подставке (М.2). Ошибка — как у
    /// [`GameHost::set_space_file`].
    /// «Тест» уровня 3D (Жн.27): герой сцены встаёт под камерой; `false` — героя нет.
    pub(crate) fn space_hero_here(&mut self) -> bool {
        self.game.space_hero_here(&self.renderer)
    }

    /// Ходьба героя 3D за кадр: камера за его плечом. `false` — не ходим.
    pub(crate) fn space_walk_step(
        &mut self,
        input: &reyvec_sdf::FlyInput,
        dt: f32,
        zoom: &mut f32,
    ) -> bool {
        let mut camera = self.renderer.space_camera();
        if !self
            .game
            .space_walk_step(&self.renderer, &mut camera, input, dt, zoom)
        {
            return false;
        }
        self.renderer.set_space_camera(camera);
        true
    }

    pub(crate) fn set_space_file_in(&mut self, text: &str, dir: Option<std::path::PathBuf>) {
        self.game.set_space_file_in(&mut self.renderer, text, dir)
    }

    /// Уровень 3D, который редактор уже разобрал в своём потоке (тот же `text`): движок
    /// берёт готовое, не разбирая второй раз.
    pub(crate) fn set_space_parsed(
        &mut self,
        text: &str,
        dir: Option<std::path::PathBuf>,
        parsed: Result<reyvec_space::SpaceScene, String>,
    ) {
        self.game
            .set_space_parsed(&mut self.renderer, text, dir, parsed)
    }

    /// Правка земли уровня 3D сразу на экране (Ур.10: мазок кисти, пока его тянут).
    pub(crate) fn space_edit_terrain(&mut self, edit: &reyvec_space::TerrainEdit) -> bool {
        self.renderer.space_edit_terrain(edit)
    }

    /// Меняет разрешение сцены «3D» со следующего кадра.
    pub(crate) fn set_space_scale(&mut self, scale: SpaceScale) {
        self.renderer.settings_mut().space_scale = scale
    }

    /// Режим показа 3D (Ур.8) со следующего кадра.
    pub(crate) fn set_space_view(&mut self, view: reyvec_gpu::SpaceView) {
        self.renderer.settings_mut().space_view = view
    }

    /// Включает и выключает режим «треугольники» со следующего кадра.
    pub(crate) fn set_space_triangles(&mut self, on: bool) {
        self.renderer.settings_mut().space_triangles = on
    }

    /// Окно просмотра: кадр сцены рисуется только в прямоугольнике `[x, y, ширина,
    /// высота]` (пиксели окна), а не под панелями редактора — меньше пикселей, кадр
    /// дешевле. `None` — сцена на всё окно. Видеокарта не умеет копировать в картинки
    /// окна — сцена тоже на всё окно.
    pub(crate) fn set_view_rect(&mut self, rect: Option<[u32; 4]>) {
        self.renderer.set_view_rect(rect)
    }

    /// Текст ошибки шейдера, если сохранённый шейдер не собрался (работает прошлая версия).
    pub(crate) fn shader_error(&self) -> Option<String> {
        self.renderer.shader_error()
    }

    /// Ошибка в последнем сохранении файла сцены «3D».
    pub(crate) fn space_error(&self) -> Option<String> {
        self.game.space_error()
    }

    /// Разрешение сцены «3D» (7.14).
    pub(crate) fn space_scale(&self) -> SpaceScale {
        self.renderer.space_scale()
    }

    /// Режим 3D «треугольники» (8.20б).
    pub(crate) fn space_triangles(&self) -> bool {
        self.renderer.space_triangles()
    }

    /// Другой файл сцены той же папки (N в сцене из файла, 6.13): персонаж встаёт на
    /// место из нового файла.
    pub(crate) fn switch_scene_file(&mut self, text: &str) {
        self.game.switch_scene_file(&mut self.renderer, text)
    }

    /// Готовый снимок кадра, если он есть (каждый снимок отдаётся один раз).
    pub(crate) fn take_snapshot(&mut self) -> Option<FrameImage> {
        self.renderer.take_snapshot()
    }

    /// Умеет ли видеокарта рисовать сцену только в окне просмотра.
    pub(crate) fn view_rect_supported(&self) -> bool {
        self.renderer.view_rect_supported()
    }
}
