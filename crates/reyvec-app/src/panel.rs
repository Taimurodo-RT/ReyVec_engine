//! Панели поверх кадра (egui): счётчики слева, выбор сцены и настройки справа. F1
//! показывает и прячет обе.

use std::collections::VecDeque;
use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, RichText};
use reyvec_gpu::{
    DemoScene, EdgeProbe, FillMode, GpuFrameTimings, GraphReport, LevelFieldStatus, LevelRender,
    Msaa, SpaceScale, UiFrame,
};
use winit::event::WindowEvent;

use crate::game_ui::{GameUi, GameView};
use winit::window::Window;

/// Бюджет видеокарты на кадр, мс (`docs/decisions/0003-performance-targets.md`).
const GPU_BUDGET_MS: f64 = 4.0;
/// Сколько последних кадров видно на графике.
const HISTORY: usize = 240;

/// Что попросили мышкой на панели. То же, что делают клавиши.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PanelAction {
    Scene(DemoScene),
    /// Другой файл сцены «3D» из той же папки (номер в [`PanelInfo::space_files`]).
    SpaceFile(usize),
    Msaa(Msaa),
    CompactScene(bool),
    PerceptualEdges(bool),
    Fill(FillMode),
    Zoom(bool),
    LightField(bool),
    Glow(bool),
    Dither(bool),
    /// Сглаживание краёв форм сцены «3D» (7.6о).
    SpaceSmooth(bool),
    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    PostAa(bool),
    /// Режим 3D «треугольники» (8.20б): формы с сетками рисуются растром.
    SpaceTriangles(bool),
    /// Счётчики лучей 3D (7.18д2).
    SpaceCounters(bool),
    /// Длинный шаг в пустоте (7.18д4).
    SpaceFree(bool),
    /// Сетка отсева по плотным коробкам предметов (8.8а; выкл — по шарам, как раньше).
    SpaceBoxes(bool),
    SpaceRt(bool),
    /// Кэш солнца неподвижного (опыт Р2).
    SunCache(bool),
    /// Тени из прошлого кадра, пока камера стоит (опыт Р3).
    ShadowReuse(bool),
    /// Замер фильтра на тензорных ядрах (опыт Р4): включён ли и размер картинки.
    TensorBench(bool, usize),
    /// Замер «краёв 3D» по частям (8.1).
    EdgeProbe(EdgeProbe),
    EdgeCreases(bool),
    EdgeShadowReuse(bool),
    /// Два луча вместо четырёх на дальних краях (8.11б).
    EdgeFar(bool),
    /// Тени моделей от кирпичей поля (8.15).
    BrickShadows(bool),
    /// Границы частей внутри моделей (М.1).
    PartBounds(bool),
    /// Детали тяжёлых моделей — отдельные предметы сетки отсева (склад).
    SplitParts(bool),
    /// Шаг луча отсеивает предметы и по коробке (М.1в).
    ObjectBoxes(bool),
    /// Отражения у блестящих материалов (Л1).
    Reflections(bool),
    /// Размытые отражения шероховатых материалов (Л2).
    Glossy(bool),
    /// Эталон 3D: трассировка путей с накоплением (путь ReSTIR, шаг 1).
    PathRef(bool),
    /// Режим «качество»: трассировка путей каждый кадр (путь ReSTIR, шаг 2).
    PathLive(bool),
    /// ReSTIR DI в режиме «качество» (путь ReSTIR, шаг 3).
    PathRestir(bool),
    /// ReSTIR GI в режиме «качество» (путь ReSTIR, шаг 4).
    PathGi(bool),
    /// Кэш света режима «качество» (путь ReSTIR, шаг 5б).
    PathCache(bool),
    /// ReSTIR GI: новый отскок у одного пикселя из 4 за кадр.
    PathGiQuarter(bool),
    /// Шумодав режима «качество» (путь ReSTIR, шаг 5).
    PathDenoise(bool),
    /// Разрешение сцены «3D» (7.14).
    SpaceScale(SpaceScale),
    /// 2.5D-вид уровня из файла (7.9).
    LevelView(bool),
    /// Как рисуется 2.5D-вид (7.9б).
    LevelRender(LevelRender),
    /// Запечённое поле расстояний сцены «3D» (7.10б).
    SpaceField(bool),
    /// Затенение в углах из поля (7.10г).
    SpaceAoField(bool),
    /// Выдавливание через поле слоя в сцене «3D» (опыт 7.18б).
    SpaceExtrudeField(bool),
    /// Сравнить время кадра без поля, с полем и с «углами из поля» (7.10).
    FieldBench,
    /// Фонтан частиц для замера (6.6).
    Fountain(bool),
    /// Музыка (6.7).
    Music(bool),
    ResetCamera,
    Snapshot,
    /// Проверка загрузки (5.4): новая тяжёлая картина в фоне (`true`) или в кадре.
    LoadPicture(bool),
}

/// Сцены песочницы по этапам и клавиши, которые их включают.
///
/// Ранние опыты (треугольник этапа 2, перетекание, слои, маски, поток, свет без ламп)
/// в список не входят: всё, что они показывают, есть в сценах ниже (текст — со слоем и
/// маской, Motif и стресс — с перетеканием, картина в фоне сцены N — с потоком, лампы —
/// со светом). Они остаются для тестов с эталонами и открываются `--scene`.
const SCENES: &[(&str, &[(DemoScene, &str)])] = &[
    (
        "Этап 3: векторы",
        &[
            (DemoScene::Vector, "1"),
            (DemoScene::Svg, "2"),
            (DemoScene::Motif, "3"),
            (DemoScene::Text, "4"),
            (DemoScene::Stress, "5"),
            (DemoScene::StressMorph, "T"),
        ],
    ),
    (
        "Этап 4: свет",
        &[
            (DemoScene::Lamps, "K"),
            (DemoScene::Blobs, "J"),
            (DemoScene::Lab, "H"),
        ],
    ),
    ("Этап 5: сцена", &[(DemoScene::File, "N")]),
    ("Этап 7: 3D", &[(DemoScene::Space, "I")]),
];

/// Что показывает панель. Собирается окном каждый кадр.
pub(crate) struct PanelInfo<'a> {
    pub adapter: &'a str,
    pub mode: &'a str,
    pub extent: [u32; 2],
    /// Средние за полсекунды.
    pub fps: f64,
    pub frame_ms: f64,
    pub gpu: Option<&'a GpuFrameTimings>,
    pub graph: Option<&'a GraphReport>,
    pub validation: bool,
    pub validation_errors: u32,
    pub hot_reload: bool,
    pub shader_error: Option<String>,
    /// Файл сцены «из файла» (если за ним следим) и ошибка последнего сохранения.
    pub scene_file: Option<&'a str>,
    pub scene_error: Option<String>,
    /// Логика сцены из файла (5.3): шагов сделано и среднее время шага, мс.
    pub logic: Option<(u64, f64)>,
    /// Персонаж игрока (6.1) и задержки ввода (6.3); камера идёт за ним; геймпад.
    pub player: Option<reyvec_gpu::PlayerStats>,
    /// Скрипты сцены (6.9).
    pub scripts: Option<reyvec_scene::ScriptInfo>,
    /// Физика сцены (6.13): тела, сочленения, мягкие тела, время шага.
    pub physics: Option<reyvec_scene::game::physics::PhysicsStats>,
    /// Вода сцены (10.5): водоёмы, клетки, сколько не спит, время шага.
    pub water: Option<reyvec_scene::WaterInfo>,
    /// Земля сцены (10.7): клетки, куски, перестройки после копания.
    pub earth: Option<reyvec_scene::EarthInfo>,
    /// Физика сцены «3D» (9.15): тела, сколько не спит, неподвижные части, шаг.
    pub space_physics: Option<reyvec_scene::space_physics::SpacePhysicsStats>,
    /// Камера сцены «3D» (7.1), строкой.
    pub space: Option<String>,
    /// Файл сцены «3D» (7.5, если за ним следим), ошибка последнего сохранения и сколько
    /// в сцене предметов.
    pub space_file: Option<&'a str>,
    /// Файлы сцен «3D» в папке текущего (`.ron`): название для кнопки и номер файла
    /// сейчас, если он из этого списка.
    pub space_files: &'a [String],
    pub space_file_now: Option<usize>,
    pub space_error: Option<String>,
    pub space_objects: usize,
    /// Была ли сетка отсева в последнем объёмном кадре: в сцене «3D» её выключает
    /// `culling: false` в файле, у 2.5D-вида она есть всегда.
    pub space_culling: bool,
    /// Отсев по взгляду: объектов в кадре и всего (`None` — выключен).
    pub space_in_view: Option<(usize, usize)>,
    /// Сетка отсева последнего кадра: клетка, размеры, длины списков (`None` — её нет).
    pub space_grid: Option<reyvec_gpu::GridStats>,
    /// Счётчики последнего объёмного кадра (7.18б): время процессора, объекты и слова
    /// сцены, пиксели края (`None` — кадр был не объёмный).
    pub space_stats: Option<reyvec_gpu::SpaceStats>,
    /// Лучи «3D» вычислительным шейдером (опыт 7.6м): попросил ли файл и шли ли так.
    pub space_compute: (bool, bool),
    /// Сглаживание краёв форм «3D» (7.6о): включено ли и умеет ли видеокарта.
    pub space_smooth: (bool, bool),
    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub post_aa: bool,
    /// Режим 3D «треугольники» (8.20б).
    pub space_triangles: bool,
    /// Счётчики лучей 3D (7.18д2): включены ли и умеет ли видеокарта.
    pub space_counters: (bool, bool),
    /// Длинный шаг в пустоте (7.18д4): включён ли.
    pub space_free: bool,
    pub space_boxes: bool,
    /// Тени через RT-ядра (опыт Р1): `None` — видеокарта не умеет.
    pub space_rt: Option<bool>,
    /// Кэш солнца (опыт Р2): `None` — не умеет.
    pub sun_cache: Option<bool>,
    /// Тени из прошлого кадра, пока камера стоит (опыт Р3).
    pub shadow_reuse: bool,
    /// Замер фильтра на тензорных ядрах (опыт Р4): включён ли, размер картинки (номер в
    /// `reyvec_gpu::BENCH_SIZES`) и есть ли тензорные ядра.
    pub tensor_bench: (bool, usize, bool),
    /// Замер «краёв 3D» по частям (8.1).
    pub edge_probe: EdgeProbe,
    /// Складки без доп. лучей в «краях 3D» (8.2).
    pub edge_creases: bool,
    /// Точные тени краёв только у границы тени (8.2б).
    pub edge_shadow_reuse: bool,
    /// Два луча вместо четырёх на дальних краях (8.11б).
    pub edge_far: bool,
    /// Тени моделей от кирпичей поля (8.15).
    pub brick_shadows: bool,
    /// Границы частей внутри моделей (М.1).
    pub part_bounds: bool,
    /// Детали тяжёлых моделей — отдельные предметы сетки отсева.
    pub split_parts: bool,
    /// Шаг луча отсеивает предметы и по коробке.
    pub object_boxes: bool,
    /// Отражения у блестящих материалов (Л1).
    pub reflections: bool,
    /// Размытые отражения шероховатых материалов (Л2).
    pub glossy: bool,
    /// Эталон 3D включён.
    pub path_ref: bool,
    /// Режим «качество» включён.
    pub path_live: bool,
    /// ReSTIR DI в режиме «качество» включён.
    pub path_restir: bool,
    /// Шумодав режима «качество» включён.
    pub path_denoise: bool,
    /// ReSTIR GI режима «качество» включён.
    pub path_gi: bool,
    /// Кэш света режима «качество» включён.
    pub path_cache: bool,
    /// ReSTIR GI: новый отскок у одного пикселя из 4 за кадр.
    pub path_gi_quarter: bool,
    /// Сколько кадров он накопил.
    pub path_samples: Option<u32>,
    /// Разрешение сцены «3D» (7.14).
    pub space_scale: SpaceScale,
    /// 2.5D-вид уровня из файла (7.9).
    pub level_view: bool,
    /// Как рисуется 2.5D-вид (7.9б).
    pub level_render: LevelRender,
    /// Поле уровня 2.5D-вида (7.18в).
    pub level_field: LevelFieldStatus,
    /// Запечённое поле расстояний (7.10б): включено ли и умеет ли видеокарта.
    pub space_field: (bool, bool),
    /// Затенение в углах из поля: включено ли и можно ли (поле включено).
    pub space_ao_field: (bool, bool),
    /// Выдавливание через поле слоя (опыт 7.18б): включено ли и есть ли в кадре
    /// выдавленные фигуры верхнего уровня, которые подменяются.
    pub space_extrude_field: (bool, bool),
    /// Сравнение поля: что идёт сейчас или отчёт последнего.
    pub field_bench: Option<&'a str>,
    /// Сравнение поля идёт (кнопка недоступна).
    pub field_bench_running: bool,
    pub gamepad: Option<&'a str>,
    pub follow: bool,
    /// Частицы сцены «из файла» (6.6).
    pub particles: Option<reyvec_gpu::ParticleStats>,
    /// Звук (6.7).
    pub audio: Option<reyvec_audio::AudioStats>,
    /// Загрузка в фоне (5.4).
    pub loading: reyvec_gpu::LoadStats,
    /// Свет и SDF-объекты: сколько в сцене и сколько на экране (5.5в).
    pub cull: reyvec_gpu::CullStats,
    /// Имя файла последнего снимка кадра.
    pub last_snapshot: Option<&'a str>,
    /// Название сцены песочницы.
    pub scene: &'a str,
    /// Сглаживание сцены словами.
    pub msaa: &'a str,
    /// Сглаживание совпадает с выбранным по умолчанию для этой видеокарты.
    pub msaa_is_default: bool,
    /// Кадр сцены компактный (4 байта на точку), а не точный (8 байт).
    pub compact_scene: bool,
    /// Края при MSAA «как в редакторах», а не физически точные.
    pub perceptual_edges: bool,
    /// Как рисуются заливки векторных фигур.
    pub fill: &'a str,
    /// Лупа векторной сцены включена.
    pub zoom: bool,
    /// Приближение камеры векторных сцен.
    pub camera_zoom: f64,
    /// Время процессора на подготовку векторного кадра (мс), число фигур в кадре и
    /// сколько из них нарисовано (остальные за краем экрана).
    pub vector_cpu: Option<reyvec_gpu::VectorCpu>,
    /// Сцена, которая рисуется сейчас.
    pub scene_id: DemoScene,
    /// Сглаживание сейчас и варианты, которые умеет видеокарта.
    pub msaa_now: Msaa,
    pub msaa_options: &'a [Msaa],
    /// Видеокарта умеет компактный кадр сцены.
    pub compact_supported: bool,
    /// Способ заливки векторных фигур.
    pub fill_mode: FillMode,
    /// Линии фона сцены «свет» по полю из картинки (jump flooding).
    pub light_field: bool,
    /// Свечение и мягкий переход к белому в сцене «лампы и тени».
    pub glow: bool,
    /// Шум против полос при выводе.
    pub dither: bool,
}

pub(crate) struct Panel {
    ctx: egui::Context,
    state: egui_winit::State,
    visible: bool,
    /// Время видеокарты последних кадров, мс.
    gpu_history: VecDeque<f32>,
    /// Что нажали мышкой с прошлого раза.
    actions: Vec<PanelAction>,
    /// В прошлом кадре был открыт игровой интерфейс с меню (6.10б): мышь — ему.
    menu: bool,
}

impl Panel {
    pub fn new(window: &Window) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        ctx.set_theme(egui::Theme::Dark);
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(4096),
        );
        Self {
            ctx,
            state,
            visible: true,
            gpu_history: VecDeque::with_capacity(HISTORY),
            actions: Vec::new(),
            menu: false,
        }
    }

    /// Показывает или прячет панель.
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    /// Отдаёт событие окна egui (мышь, клавиатура, масштаб). `true`: событие для панели.
    /// Спрятанная панель событий не забирает: egui помнит, где панели были в последнем
    /// показанном кадре, и иначе мышь там не двигала бы камеру.
    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let consumed = self.state.on_window_event(window, event).consumed;
        consumed && (self.visible || self.menu)
    }

    /// Что нажали мышкой на панели с прошлого вызова.
    pub fn take_actions(&mut self) -> Vec<PanelAction> {
        std::mem::take(&mut self.actions)
    }

    /// Добавляет время видеокарты кадра на график.
    pub fn record_gpu(&mut self, ms: f64) {
        if self.gpu_history.len() == HISTORY {
            self.gpu_history.pop_front();
        }
        self.gpu_history.push_back(ms as f32);
    }

    /// Раскладывает панель и игровой интерфейс (`game`, 6.10б) и превращает их в
    /// треугольники. `None`, если рисовать нечего.
    pub fn frame(
        &mut self,
        window: &Window,
        info: &PanelInfo,
        game: Option<(&mut GameUi, &GameView)>,
        debug: Option<(&crate::debug_view::DebugFrame, Option<[u32; 4]>)>,
    ) -> Option<UiFrame> {
        // Меню и консоль забирают мышь и клавиши себе.
        self.menu = game
            .as_ref()
            .is_some_and(|(g, _)| g.menu_open() || g.console.is_open());
        if !self.visible && game.is_none() && debug.is_none() {
            return None;
        }
        let visible = self.visible;
        let mut game = game;
        let _zone = reyvec_gpu::cpu_zone!("панель");
        let input = self.state.take_egui_input(window);
        let history = &self.gpu_history;
        let actions = &mut self.actions;
        let out = self.ctx.run_ui(input, |ui| {
            if let Some((d, rect)) = debug {
                crate::debug_view::draw(ui.ctx(), d, rect);
            }
            if let Some((g, view)) = game.as_mut() {
                g.draw(ui.ctx(), view);
            }
            if !visible {
                return;
            }
            show_panels(ui.ctx(), info, history, actions);
        });
        self.state
            .handle_platform_output(window, out.platform_output);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        Some(UiFrame {
            primitives,
            textures_delta: out.textures_delta,
            pixels_per_point: out.pixels_per_point,
        })
    }
}

/// Отступ панелей от краёв окна, точек.
const PANEL_MARGIN: f32 = 12.0;
/// Ширина левой панели («Счётчики»): длинные строки переносятся, таблицы — моноширинные.
const COUNTERS_WIDTH: f32 = 560.0;
/// Ширина правой панели («Сцены»).
const CONTROLS_WIDTH: f32 = 300.0;

/// Обе панели: слева счётчики, справа сцены и настройки. Каждая не шире своей ширины и
/// не выше окна: что не влезло, прокручивается колесом внутри панели, разделы
/// сворачиваются по щелчку на заголовке.
fn show_panels(
    ctx: &egui::Context,
    info: &PanelInfo,
    history: &VecDeque<f32>,
    actions: &mut Vec<PanelAction>,
) {
    let screen = ctx.content_rect();
    // Рамка окна egui и отступы сверху и снизу.
    let height = (screen.height() - PANEL_MARGIN * 2.0 - 16.0).max(120.0);
    egui::Window::new("Счётчики")
        .id(egui::Id::unique("Счётчики"))
        .title_bar(false)
        .resizable(false)
        .default_pos([PANEL_MARGIN, PANEL_MARGIN])
        .max_width(COUNTERS_WIDTH)
        .show(ctx, |ui| {
            ui.set_max_width(COUNTERS_WIDTH);
            egui::ScrollArea::vertical()
                .id_salt("счётчики")
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| contents(ui, info, history));
        });
    egui::Window::new("Сцены")
        .id(egui::Id::unique("Сцены"))
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_TOP, [-PANEL_MARGIN, PANEL_MARGIN])
        .max_width(CONTROLS_WIDTH)
        .show(ctx, |ui| {
            ui.set_max_width(CONTROLS_WIDTH);
            egui::ScrollArea::vertical()
                .id_salt("сцены")
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| controls(ui, info, actions));
        });
}

/// Раздел панели, который сворачивается щелчком по заголовку.
fn section(
    ui: &mut egui::Ui,
    title: &str,
    open: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::CollapsingResponse<()> {
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(title)
        // В тестах раскрыто всё: проверяется самый длинный вид панелей.
        .default_open(open || cfg!(test))
        .show(ui, add)
}

fn mono(text: String) -> RichText {
    RichText::new(text).family(FontFamily::Monospace)
}

fn contents(ui: &mut egui::Ui, info: &PanelInfo, history: &VecDeque<f32>) {
    let red = Color32::from_rgb(255, 90, 80);
    ui.label(RichText::new("Счётчики").strong()).on_hover_text(
        "Сцены и настройки — на панели справа (или клавишами в скобках). Колесо и мышь \
         двигают камеру, F1 прячет панели. Разделы сворачиваются щелчком по заголовку, \
         колесо над панелью прокручивает её",
    );
    ui.label(format!("{}, {}", info.adapter, info.mode));
    ui.label(mono(format!(
        "Окно {}×{}   {:.0} FPS, {:.2} мс",
        info.extent[0], info.extent[1], info.fps, info.frame_ms
    )));
    // Ошибки видны всегда, даже со свёрнутыми разделами.
    if info.validation && info.validation_errors > 0 {
        ui.label(
            mono(format!(
                "Ошибок валидации Vulkan: {}",
                info.validation_errors
            ))
            .color(red),
        );
    }
    if let Some(err) = &info.shader_error {
        ui.label(RichText::new(format!("Ошибка шейдера: {err}")).color(red));
    }
    if let Some(err) = &info.space_error {
        ui.label(RichText::new(format!("Ошибка в файле сцены 3D: {err}")).color(red));
    }
    if info.scene_id == DemoScene::File
        && let Some(err) = &info.scene_error
    {
        ui.label(RichText::new(format!("Ошибка в файле сцены: {err}")).color(red));
    }
    ui.separator();

    match info.gpu {
        Some(gpu) => {
            let color = budget_color(gpu.total_ms, GPU_BUDGET_MS);
            ui.label(
                mono(format!(
                    "Видеокарта {:.3} мс (бюджет {GPU_BUDGET_MS:.0} мс)",
                    gpu.total_ms
                ))
                .color(color),
            );
            let raymarch: Vec<f64> = gpu
                .passes
                .iter()
                .filter(|p| RAYMARCH_PASSES.contains(&p.name))
                .map(|p| p.ms)
                .collect();
            if !raymarch.is_empty() {
                let ms: f64 = raymarch.iter().sum();
                ui.label(
                    mono(format!(
                        "  лучи 3D {ms:.3} мс (бюджет {RAYMARCH_BUDGET_MS:.0} мс)"
                    ))
                    .color(budget_color(ms, RAYMARCH_BUDGET_MS)),
                );
            }
            if info.space_counters.0 {
                ui.label(
                    mono(
                        "Счётчики лучей включены: время выше обычного — для замера выключите"
                            .to_string(),
                    )
                    .color(Color32::from_rgb(240, 200, 80)),
                );
            }
            gpu_chart(ui, history);
            section(ui, "Проходы видеокарты", true, |ui| {
                // Два столбца: список проходов вдвое короче.
                let half = gpu.passes.len().div_ceil(2);
                egui::Grid::new("проходы")
                    .num_columns(2)
                    .spacing([24.0, 2.0])
                    .show(ui, |ui| {
                        for row in 0..half {
                            for p in gpu.passes.iter().skip(row).step_by(half.max(1)).take(2) {
                                ui.label(mono(format!("{:<9}{:>7.3} мс", p.name, p.ms)));
                            }
                            ui.end_row();
                        }
                    });
            });
        }
        None => {
            ui.label("Видеокарта не умеет замерять время проходов");
        }
    }

    if let Some(text) = &info.space {
        section(ui, "Сцена 3D", true, |ui| {
            ui.label(mono(text.clone())).on_hover_text(
                "Полёт: W A S D, E и Q — вверх и вниз, Shift — быстрее; кнопка мыши — \
                 смотреть вокруг, колесо — скорость, Tab — перспектива или плоская, R — в \
                 начало, C — поднести к лицу экран в мире и обратно, L — достать телефон \
                 в руке и убрать, U — ходить человечком (пробел — прыжок) и обратно в \
                 полёт, Y — взрыв",
            );
            let culling = grid_text(info);
            let rays = match info.space_compute {
                (_, true) => "лучи вычислительным шейдером",
                (true, false) => {
                    "лучи пиксельным шейдером: видеокарта не умеет вычислительный вариант, см. журнал"
                }
                (false, false) => "лучи пиксельным шейдером (compute: false)",
            };
            if info.space_error.is_none() {
                let file = info.space_file.map_or(
                    "встроенный пример (файл не найден)".to_string(),
                    |path| format!("{path} (правка видна сразу)"),
                );
                ui.label(format!(
                    "Файл сцены 3D: {file}, предметов {}; {culling}, {rays}",
                    info.space_objects
                ));
            }
            if let Some(stats) = &info.space_stats {
                space_stats_lines(ui, stats);
            }
            // Физика 3D (9.15): в сцене «3D», а не в разделе уровня 2D.
            if let Some(p) = &info.space_physics {
                ui.label(mono(format!(
                    "Физика 3D: тел {} (не спят {}, улеглись в неподвижное {}, смен {}), неподвижных частей {} (сеток {}), шаг {:.2} мс; Y — взрыв, U — ходить",
                    p.bodies, p.awake, p.settled, p.changes, p.fixed, p.meshes, p.step_ms
                )));
                if p.scripts > 0 {
                    ui.label(mono(format!(
                        "Скрипты Luau 3D: предметов {}, шаг {:.3} мс (поток «логика 3D»)",
                        p.scripts, p.script_ms
                    )));
                }
            }
        });
        if let Some(stats) = &info.space_stats {
            ray_count_section(ui, stats, info.space_counters.0);
        }
    }
    if info.scene_id == DemoScene::File {
        section(ui, "Уровень", true, |ui| {
            if info.scene_error.is_none() {
                ui.label(match info.scene_file {
                    Some(path) => format!("Файл сцены: {path} (правка видна сразу)"),
                    None => "Файл сцены: встроенный пример (файл не найден)".to_string(),
                });
            }
            if let Some((steps, ms)) = info.logic {
                ui.label(mono(format!(
                    "Логика: свой поток, 60 шагов/с, шаг {ms:.3} мс (сделано {steps})"
                )));
            }
            if let Some(p) = info.player {
                ui.label(mono(player_text(&p.view, info.follow)));
                ui.label(mono(input_text(&p, info.gamepad)));
            }
            if let Some(p) = &info.physics {
                ui.label(mono(physics_text(p)));
            }
            if let Some(w) = &info.water {
                ui.label(mono(water_text(w)));
            }
            if let Some(e) = &info.earth {
                ui.label(mono(earth_text(e)));
            }
            if let Some(s) = &info.scripts {
                ui.label(mono(scripts_text(s)));
                for e in &s.errors {
                    ui.label(RichText::new(format!("Ошибка скрипта: {e}")).color(red));
                }
            }
            if let Some(stats) = info.particles {
                ui.label(mono(particles_text(&stats)));
            }
            if let Some(a) = &info.audio {
                ui.label(mono(audio_text(a)));
            }
        });
        // 2.5D-вид (7.18б): те же счётчики, что у сцены «3D», — по ним сравнивается поле
        // слоя с формами; снимок панели в точке «комната» — база для 7.18в.
        if info.level_view {
            section(ui, "2.5D-вид", true, |ui| {
                ui.label(mono(format!("2.5D-вид: {}", grid_text(info))));
                if let Some(text) = level_field_text(info.level_field) {
                    ui.label(mono(text));
                }
                if info.space.is_none()
                    && let Some(stats) = &info.space_stats
                {
                    space_stats_lines(ui, stats);
                }
            });
            if info.space.is_none()
                && let Some(stats) = &info.space_stats
            {
                ray_count_section(ui, stats, info.space_counters.0);
            }
        }
        section(ui, "Загрузка и память", false, |ui| {
            ui.label(mono(loading_text(&info.loading)));
            if let Some(d) = &info.loading.details {
                ui.label(mono(format!(
                    "Уровни детализации: {} фигур, в фоне {:.1} мс, в кадре {:.2} мс",
                    d.shapes, d.background_ms, d.frame_ms
                )));
            }
            ui.label(mono(memory_text(&info.loading.memory)));
        });
    }
    section(ui, "Устройство кадра", false, |ui| {
        if let Some(graph) = info.graph {
            ui.label(format!("Граф: {}", graph.passes.join(" → ")));
            ui.label(mono(format!(
                "Барьеров {}, временных картинок {}",
                graph.barriers, graph.transient_images
            )));
        }
        if !info.validation {
            ui.label("Проверка Vulkan выключена (--validation)");
        } else if info.validation_errors == 0 {
            ui.label(mono("Ошибок валидации Vulkan: 0".to_string()));
        }
        if info.shader_error.is_none() && info.hot_reload {
            ui.label("Шейдеры: перезагрузка на лету включена");
        }
        if info.cull.lights + info.cull.objects > 0 {
            ui.label(mono(cull_text(&info.cull)));
        }
        if let Some(name) = info.last_snapshot {
            ui.label(mono(format!("Снимок: {name}")));
        }
        ui.label(mono(format!(
            "Сцена: {}, сглаживание: {}{}",
            info.scene,
            info.msaa,
            if info.msaa_is_default {
                " (по умолчанию для этой видеокарты)"
            } else {
                ""
            }
        )));
        ui.label(mono(format!(
            "Кадр сцены: {}",
            if info.compact_scene {
                "компактный (4 байта на точку)"
            } else {
                "точный (8 байт на точку)"
            }
        )));
        ui.label(mono(format!(
            "Края: {}",
            if info.perceptual_edges {
                "как в редакторах"
            } else {
                "физически точные"
            }
        )));
        ui.label(mono(format!(
            "Заливка: {}{}",
            info.fill,
            if info.zoom {
                ", лупа ×8".to_string()
            } else if (info.camera_zoom - 1.0).abs() > 1e-9 {
                format!(", камера ×{}", zoom_text(info.camera_zoom))
            } else {
                String::new()
            }
        )));
    });
    if let Some(cpu) = info.vector_cpu {
        section(ui, "Векторы на процессоре", true, |ui| {
            ui.label(mono(format!(
                "Процессор, движок: {:.3} мс ({} фигур, на экране {})",
                cpu.engine_ms, cpu.shapes, cpu.drawn
            )));
            ui.label(mono(format!(
                "Процессор, сцена песочницы: {:.3} мс",
                cpu.scene_ms
            )));
        });
    }
}

/// Кнопки файлов сцен «3D» папки (I — сцена «3D» с текущим файлом).
fn space_file_buttons(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    for (i, name) in info.space_files.iter().enumerate() {
        let on = info.scene_id == DemoScene::Space && info.space_file_now == Some(i);
        let text = if info.space_file_now == Some(i) {
            format!("{name} (I)")
        } else {
            name.clone()
        };
        if ui.selectable_label(on, text).clicked() {
            actions.push(PanelAction::SpaceFile(i));
        }
    }
}

/// Панель справа: выбор сцены и настройки мышкой. Нажатое попадает в `actions`.
fn controls(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    egui::CollapsingHeader::new(
        RichText::new(format!("Сцена: {}", info.scene_id.title())).strong(),
    )
    .id_salt("сцены")
    .default_open(true)
    .show(ui, |ui| {
        for (stage, scenes) in SCENES {
            ui.label(RichText::new(*stage).weak());
            // Сцены этапа в строку с переносом: список вдвое короче.
            ui.horizontal_wrapped(|ui| {
                for (scene, key) in *scenes {
                    // Сцена «3D» с файлами — кнопкой на каждый файл ниже.
                    if *scene == DemoScene::Space && !info.space_files.is_empty() {
                        continue;
                    }
                    let text = format!("{} ({key})", scene.title());
                    if ui.selectable_label(info.scene_id == *scene, text).clicked() {
                        actions.push(PanelAction::Scene(*scene));
                    }
                }
                if scenes.iter().any(|(scene, _)| *scene == DemoScene::Space) {
                    space_file_buttons(ui, info, actions);
                }
            });
        }
    });
    section(ui, "Картинка", true, |ui| {
        ui.label("Сглаживание (M)");
        ui.horizontal(|ui| {
            for m in info.msaa_options {
                if ui
                    .selectable_label(info.msaa_now == *m, m.title())
                    .clicked()
                {
                    actions.push(PanelAction::Msaa(*m));
                }
            }
        });
        let mut compact = info.compact_scene;
        if ui
            .add_enabled(
                info.compact_supported,
                egui::Checkbox::new(&mut compact, "Компактный кадр сцены (P)"),
            )
            .changed()
        {
            actions.push(PanelAction::CompactScene(compact));
        }
        let mut edges = info.perceptual_edges;
        if ui
            .checkbox(&mut edges, "Края как в редакторах (G)")
            .changed()
        {
            actions.push(PanelAction::PerceptualEdges(edges));
        }
        ui.label("Заливка векторов (F)");
        ui.horizontal_wrapped(|ui| {
            for fill in [FillMode::PerShape, FillMode::Triangles, FillMode::Stencil] {
                if ui
                    .selectable_label(info.fill_mode == fill, fill.label())
                    .clicked()
                {
                    actions.push(PanelAction::Fill(fill));
                }
            }
        });
        let mut zoom = info.zoom;
        if ui.checkbox(&mut zoom, "Лупа ×8 (Z)").changed() {
            actions.push(PanelAction::Zoom(zoom));
        }
        if info.scene_id.uses_field() {
            let mut field = info.light_field;
            if ui
                .checkbox(&mut field, "Свет: линии по полю из картинки")
                .on_hover_text(
                    "Поле расстояний, построенное jump flooding в уменьшенном разрешении, \
                 вместо точного расчёта. В поле попадают и векторные фигуры снизу, \
                 кроме правой звезды: у неё нет отметки «отбрасывает тень»",
                )
                .changed()
            {
                actions.push(PanelAction::LightField(field));
            }
        }
        // Свечение есть и у сцены «3D» (8.16): светящиеся материалы, блики, шарики ламп.
        if info.scene_id.uses_lights() || info.scene_id == DemoScene::Space {
            let mut glow = info.glow;
            if ui
                .checkbox(&mut glow, "Свечение и мягкие пересветы (B)")
                .on_hover_text(
                    "Яркие места мягко светятся вокруг, а свет ярче белого плавно переходит \
                 в белый, а не обрезается пятнами",
                )
                .changed()
            {
                actions.push(PanelAction::Glow(glow));
            }
        }
        let mut dither = info.dither;
        if ui
            .checkbox(&mut dither, "Шум против полос (D)")
            .on_hover_text(
                "Незаметный шум в одну ступень яркости: плавные тёмные переходы \
             не распадаются на полосы",
            )
            .changed()
        {
            actions.push(PanelAction::Dither(dither));
        }
    });
    if info.scene_id == DemoScene::File || info.audio.is_some() || info.particles.is_some() {
        section(ui, "Уровень, звук, частицы", true, |ui| {
            if let Some(a) = &info.audio {
                let mut music = a.music;
                if ui
                    .add_enabled(
                        a.device.is_some(),
                        egui::Checkbox::new(&mut music, "Музыка (O)"),
                    )
                    .changed()
                {
                    actions.push(PanelAction::Music(music));
                }
            }
            if let Some(stats) = info.particles {
                let mut fountain = stats.fountain;
                if ui
                    .checkbox(&mut fountain, "Фонтан частиц для замера (V)")
                    .on_hover_text(
                        "Около 100 000 частиц сразу: время прохода «частицы» в счётчиках \
                 видеокарты показывает, сколько стоит их расчёт и рисование",
                    )
                    .changed()
                {
                    actions.push(PanelAction::Fountain(fountain));
                }
            }
            if info.scene_id == DemoScene::File {
                let mut level = info.level_view;
                if ui
                    .checkbox(&mut level, "2.5D-вид уровня (F2)")
                    .on_hover_text(
                        "Тот же уровень объёмом: стены и полы — блоки, фигуры — плитки с \
                 толщиной, свет и тени как в сцене «3D». Камера сбоку с небольшим \
                 наклоном сверху идёт за героем. Игра та же, переключать можно на ходу",
                    )
                    .changed()
                {
                    actions.push(PanelAction::LevelView(level));
                }
                if info.level_view {
                    ui.label("2.5D рисуется").on_hover_text(
                        "Честные тени (поле) — всё неподвижное заранее запечено в одно поле \
                 (печётся в фоне доли секунды после загрузки уровня, до тех пор кадр как \
                 у SDF), подвижное (герой, лифт, монеты) — формами: точные мягкие тени и \
                 затенение в углах, по умолчанию на отдельной видеокарте. Быстро \
                 (треугольники) — плитки и бруски обычными треугольниками, тени от них \
                 картами теней двух ближних ламп, формы SDF только у мягких предметов: \
                 по умолчанию на встроенной. SDF (сравнение) — всё формами без поля: \
                 картинка как у поля, но дороже; оставлен, чтобы сравнивать",
                    );
                    ui.horizontal_wrapped(|ui| {
                        for render in LevelRender::ALL {
                            if ui
                                .selectable_label(info.level_render == render, render.title())
                                .clicked()
                            {
                                actions.push(PanelAction::LevelRender(render));
                            }
                        }
                    });
                }
            }
            if info.scene_id == DemoScene::File {
                ui.horizontal(|ui| {
                    if ui
                        .button("Картина в фоне (U)")
                        .on_hover_text(
                            "Новая тяжёлая картина на стене: несколько тысяч фигур режутся \
                     в потоке загрузки, кадр только забирает готовое",
                        )
                        .clicked()
                    {
                        actions.push(PanelAction::LoadPicture(true));
                    }
                    if ui
                        .button("в кадре (Shift+U)")
                        .on_hover_text(
                            "То же по-старому, прямо в кадре: для сравнения, на графике \
                     времени кадра будет пик",
                        )
                        .clicked()
                    {
                        actions.push(PanelAction::LoadPicture(false));
                    }
                });
            }
        });
    }
    let volume = info.scene_id == DemoScene::Space || info.level_view;
    if volume {
        section(ui, "3D", true, |ui| {
            let (mut smooth, can) = info.space_smooth;
            if ui
                .add_enabled(
                    can,
                    egui::Checkbox::new(
                        &mut smooth,
                        // В сцене из файла X — рывок героя.
                        if info.level_view {
                            "Сглаживание 3D"
                        } else {
                            "Сглаживание 3D (X)"
                        },
                    ),
                )
                .on_hover_text(
                    "На краях форм в пиксель идут четыре луча вместо одного: меньше лесенок. \
                 Время — строки «края 3D» в счётчиках",
                )
                .on_disabled_hover_text(
                    "Видеокарта не умеет писать в картинки через общий список (см. журнал)",
                )
                .changed()
            {
                actions.push(PanelAction::SpaceSmooth(smooth));
            }
            let mut post = info.post_aa;
            if ui
                .add_enabled(
                    can && smooth,
                    egui::Checkbox::new(&mut post, "Сглаживание 3D по картинке (быстро)"),
                )
                .on_hover_text(
                    "8.12а: вместо доп. лучей на краях — один проход по готовой картинке \
                 кадра: находит ступеньки по перепаду яркости и смягчает их. Только этот \
                 кадр, без прошлых. Намного дешевле лучей, но края мягче и менее точные. \
                 Для слабых видеокарт; сравните вид и время «сглаживание 3D» с «краями 3D»",
                )
                .changed()
            {
                actions.push(PanelAction::PostAa(post));
            }
            let mut triangles = info.space_triangles;
            if ui
                .checkbox(&mut triangles, "Режим «треугольники»")
                .on_hover_text(
                    "8.20: формы сцены из файла рисуются сетками треугольников (их строит \
                 движок в фоне после открытия сцены, до того — лучами), тени солнца и двух \
                 первых ламп — по картам теней, затенение в углах — по запечённому полю. \
                 Быстрее на слабых видеокартах, детали тоньше 2,5 см могут пропасть. На \
                 встроенной видеокарте включён сам, на отдельной выключен",
                )
                .changed()
            {
                actions.push(PanelAction::SpaceTriangles(triangles));
            }
            ui.label("Разрешение 3D").on_hover_text(
                "В какой доле кадра по каждой стороне идут лучи, тени, края и освещение. \
                 Меньше — быстрее, картинка растягивается на весь экран (по одному кадру, \
                 без сглаживания по времени), но мягче. На встроенной видеокарте по \
                 умолчанию 50 %, на отдельной 100 %",
            );
            ui.horizontal(|ui| {
                for scale in SpaceScale::ALL {
                    if ui
                        .selectable_label(info.space_scale == scale, scale.title())
                        .clicked()
                    {
                        actions.push(PanelAction::SpaceScale(scale));
                    }
                }
            });
        });
        section(ui, "Опыты и замеры 3D", false, |ui| {
            let (mut counters, can) = info.space_counters;
            if ui
                .add_enabled(can, egui::Checkbox::new(&mut counters, "Счётчики лучей 3D"))
                .on_hover_text(
                    "Сколько лучей пускает каждый проход, сколько шагов делает луч и сколько \
                 раз считается сцена — по ним видно, что дала очередная правка. Пока \
                 включено, шейдеры считают, и время кадра чуть больше: время замеряйте с \
                 выключенными",
                )
                .on_disabled_hover_text(
                    "Видеокарта не умеет складывать счётчики в пиксельном шейдере (см. журнал)",
                )
                .changed()
            {
                actions.push(PanelAction::SpaceCounters(counters));
            }
            let mut free = info.space_free;
            if ui
                .checkbox(&mut free, "Длинный шаг в пустоте")
                .on_hover_text(
                    "Луч в пустоте шагает сразу до ближайшего предмета (до 2 м), а не по \
                 клетке сетки отсева: меньше шагов у теней и грубого прохода. Картинка \
                 может чуть отличаться в полутенях и затенении углов — выключите, чтобы \
                 сравнить картинку и время",
                )
                .changed()
            {
                actions.push(PanelAction::SpaceFree(free));
            }
            let mut boxes = info.space_boxes;
            if ui
                .checkbox(&mut boxes, "Сетка отсева по коробкам")
                .on_hover_text(
                    "Сетка, по которой луч узнаёт, какие предметы рядом, строится по плотным \
                 коробкам предметов, а не по шарам вокруг них: длинная стена больше не \
                 попадает в каждую клетку, и в сцене на тысячу предметов клетки мельче. \
                 Выключите, чтобы сравнить время с тем, как было",
                )
                .changed()
            {
                actions.push(PanelAction::SpaceBoxes(boxes));
            }
            let mut reflections = info.reflections;
            if ui
                .checkbox(&mut reflections, "Отражения 3D")
                .on_hover_text(
                    "Л1: блестящие материалы (у материала в файле сцены «shine» больше 0) \
                 отражают сцену: из каждой блестящей точки идёт луч в зеркальную сторону, \
                 и то, что он встретил, освещается как обычно, с тенями солнца и двух \
                 первых ламп. Вскользь отражение сильнее. Выключите, чтобы сравнить вид и \
                 время прохода «отражения 3D». Пример — сцена «зеркала»",
                )
                .changed()
            {
                actions.push(PanelAction::Reflections(reflections));
            }
            let mut glossy = info.glossy;
            if ui
                .add_enabled(
                    info.reflections,
                    egui::Checkbox::new(&mut glossy, "Размытые отражения 3D"),
                )
                .on_hover_text(
                    "Л2: у шероховатого блеска (у материала «rough» больше 0) отражение \
                 размыто — как у полированного металла или лака. Луч отражения идёт из \
                 одного пикселя квадрата 2×2, потом картинка отражений размывается с \
                 оглядкой на края (проходы «отражения 3D: размытие»): дальнее в отражении \
                 мягче ближнего. Выключите, чтобы сравнить: тогда отражения везде резкие",
                )
                .changed()
            {
                actions.push(PanelAction::Glossy(glossy));
            }
            let mut path_ref = info.path_ref;
            if ui
                .checkbox(&mut path_ref, "Эталон 3D: трассировка путей")
                .on_hover_text(
                    "Путь ReSTIR, шаг 1: честный свет без упрощений. Каждый кадр — по одному \
                 пути света на пиксель (до 4 отскоков: прямой свет солнца и ламп с мягкими \
                 тенями, отражения, свет, отражённый от стен и пола), и кадры складываются. \
                 Пока камера стоит, картинка из шумной становится чистой — это и есть \
                 правильный ответ, с ним сравниваются быстрые режимы. Время сцены на это \
                 время замирает. Пошевелите камерой — накопление начнётся заново. \
                 Модели из треугольников он пока не видит",
                )
                .changed()
            {
                actions.push(PanelAction::PathRef(path_ref));
            }
            let mut path_live = info.path_live;
            if ui
                .checkbox(&mut path_live, "Качество 3D: трассировка путей")
                .on_hover_text(
                    "Путь ReSTIR, шаг 2: тот же честный свет, что у эталона, но каждый кадр \
                 заново — по одному пути света на пиксель, без накопления. Края и первая \
                 точка — как у быстрого режима, дальше путь: свет солнца и ламп с мягкими \
                 тенями, отражения, отражённый свет. Пока картинка шумит: шум уберут \
                 следующие шаги (ReSTIR и шумодав). Смотрите на время прохода «путь 3D»",
                )
                .changed()
            {
                actions.push(PanelAction::PathLive(path_live));
            }
            let mut path_restir = info.path_restir;
            if ui
                .add_enabled(
                    info.path_live,
                    egui::Checkbox::new(&mut path_restir, "ReSTIR DI (свет ламп и солнца)"),
                )
                .on_hover_text(
                    "Путь ReSTIR, шаг 3: прямой свет первой точки выбирается умно. Каждый \
                 пиксель пробует 8 случайных точек ламп и солнца, берёт лучшее из своего \
                 места в прошлом кадре и у 4 соседей — и проверяет лучом тени только одну. \
                 Ламп может быть много, а лучей тени — один на пиксель. Выключите, чтобы \
                 сравнить шум: тогда к каждой лампе свой луч",
                )
                .changed()
            {
                actions.push(PanelAction::PathRestir(path_restir));
            }
            let mut path_gi = info.path_gi;
            if ui
                .add_enabled(
                    info.path_live,
                    egui::Checkbox::new(&mut path_gi, "ReSTIR GI (отражённый свет)"),
                )
                .on_hover_text(
                    "Путь ReSTIR, шаг 4: свет, отражённый от других поверхностей, тоже \
                 выбирается умно. Путь каждого пикселя после первого отскока находит \
                 точку и её свет; пиксель берёт лучшую точку из своей, своего места в \
                 прошлом кадре и 3 соседей и проверяет её одним лучом. Выключите, чтобы \
                 сравнить шум отражённого света",
                )
                .changed()
            {
                actions.push(PanelAction::PathGi(path_gi));
            }
            let mut path_cache = info.path_cache;
            if ui
                .add_enabled(
                    info.path_live,
                    egui::Checkbox::new(&mut path_cache, "Кэш света (быстрее)"),
                )
                .on_hover_text(
                    "Путь ReSTIR, шаг 5б: свет, отражённый точками мира, копится в \
                 клетках (ближе к камере — мельче). Путь после первого отскока берёт \
                 свет из клетки и обрывается — лучей втрое-вчетверо меньше. Клетки \
                 наполняет каждый 16-й пиксель, свет догоняет за десятые доли секунды. \
                 Выключите, чтобы сравнить скорость и вид",
                )
                .changed()
            {
                actions.push(PanelAction::PathCache(path_cache));
            }
            let mut path_gi_quarter = info.path_gi_quarter;
            if ui
                .add_enabled(
                    info.path_live && info.path_gi,
                    egui::Checkbox::new(&mut path_gi_quarter, "Отражённый свет: отскок у 1 из 4"),
                )
                .on_hover_text(
                    "Новый отскок для отражённого света в каждом кадре ведёт один пиксель \
                 квадрата 2×2 (по очереди), остальные берут свет из своего прошлого и у \
                 соседей. Отскоков вчетверо меньше; после резкого поворота камеры свет \
                 новых мест чуть шумнее первые кадры. Выключите, чтобы сравнить",
                )
                .changed()
            {
                actions.push(PanelAction::PathGiQuarter(path_gi_quarter));
            }
            let mut path_denoise = info.path_denoise;
            if ui
                .add_enabled(
                    info.path_live,
                    egui::Checkbox::new(&mut path_denoise, "Шумодав (память света + SVGF)"),
                )
                .on_hover_text(
                    "Путь ReSTIR, шаг 5: свет каждой точки смешивается с этим же местом в \
                 прошлых кадрах (до 24), потом размывается с оглядкой на края — тем \
                 сильнее, чем больше шум. Чистится только свет: цвет поверхностей, сетка \
                 пола и края остаются резкими, памяти у них нет. Зеркала не размываются. \
                 Выключите, чтобы увидеть шум как есть",
                )
                .changed()
            {
                actions.push(PanelAction::PathDenoise(path_denoise));
            }
            if let Some(n) = info.path_samples {
                ui.label(format!("Эталон: накоплено кадров {n}"));
            }
            let mut rt = info.space_rt.unwrap_or(false);
            let rt_box = ui.add_enabled(
                info.space_rt.is_some(),
                egui::Checkbox::new(&mut rt, "Тени через RT-ядра (опыт)"),
            );
            if rt_box
                .on_hover_text(
                    "Опыт Р1: лучи тени не спрашивают сетку отсева, а ищут предметы RT-ядрами \
                 видеокарты в дереве коробок и шагают только по формам этих предметов. \
                 Картинка почти та же. Включите и сравните время «теней 3D» (вместе с \
                 «коробками RT»). Неактивно, если видеокарта не умеет ray query",
                )
                .on_disabled_hover_text("Видеокарта не умеет ray query (RT-ядра из шейдера)")
                .changed()
            {
                actions.push(PanelAction::SpaceRt(rt));
            }
            let mut sun = info.sun_cache.unwrap_or(false);
            if ui
                .add_enabled(
                    info.sun_cache.is_some(),
                    egui::Checkbox::new(&mut sun, "Кэш солнца неподвижного (опыт)"),
                )
                .on_hover_text(
                    "Опыт Р2, как свет у Quake: тень солнца от неподвижных предметов \
                 печётся один раз в большую карту, а лучи тени каждый кадр шагают только \
                 по движущимся. Включите, подождите полсекунды (карта печётся) и сравните \
                 время «теней 3D» и картинку. В режиме «треугольники» не действует",
                )
                .changed()
            {
                actions.push(PanelAction::SunCache(sun));
            }
            let mut reuse = info.shadow_reuse;
            if ui
                .checkbox(
                    &mut reuse,
                    "Тени из прошлого кадра, пока камера стоит (опыт)",
                )
                .on_hover_text(
                    "Опыт Р3, как у Commander Keen: если камера, лампы и неподвижное те же, \
                 «тени 3D» пересчитываются только в квадратах экрана, где видны движущиеся \
                 предметы и их тени; остальное берётся из прошлого кадра. Картинка та же. \
                 Включите, не трогайте камеру и сравните время «теней 3D»; строка \
                 «Тени из прошлого кадра» ниже показывает, сколько квадратов пересчитано",
                )
                .changed()
            {
                actions.push(PanelAction::ShadowReuse(reuse));
            }
            let (mut bench, mut size, tensor) = info.tensor_bench;
            let before = (bench, size);
            ui.checkbox(&mut bench, "Замер фильтра на тензорных ядрах (опыт)")
                .on_hover_text(
                    "Опыт Р4: одно и то же размытие картинки шума (радиус 16 точек, по \
                     строкам и столбцам) считают обычные ядра и тензорные, умножением матриц. \
                     Картинку кадра это не меняет. Сравните время проходов «фильтр: обычные \
                     ядра» и «фильтр: тензорные ядра»",
                );
            if bench {
                ui.horizontal(|ui| {
                    ui.label("Картинка замера");
                    egui::ComboBox::from_id_salt("tensor_bench_size")
                        .selected_text(bench_size(size))
                        .show_ui(ui, |ui| {
                            for k in 0..reyvec_gpu::BENCH_SIZES.len() {
                                ui.selectable_value(&mut size, k, bench_size(k));
                            }
                        });
                });
            }
            if bench && !tensor {
                ui.label("Тензорных ядер нет: замер только обычных");
            }
            if (bench, size) != before {
                actions.push(PanelAction::TensorBench(bench, size));
            }
            if info.space_smooth.0 {
                let mut creases = info.edge_creases;
                if ui
                    .checkbox(&mut creases, "Края: складки без доп. лучей")
                    .on_hover_text(
                        "8.2: на ребре, где сходятся две плоскости (угол коробки, стык передней \
                     грани и бока), доп. лучи края не шагают по сцене, а пересекают эти две \
                     плоскости. Так быстрее. Выключите, чтобы сравнить вид и время «края 3D» \
                     с прежним способом",
                    )
                    .changed()
                {
                    actions.push(PanelAction::EdgeCreases(creases));
                }
                let mut reuse = info.edge_shadow_reuse;
                if ui
                    .checkbox(&mut reuse, "Края: точные тени только у границы тени")
                    .on_hover_text(
                        "8.2б: у края, где картинка теней ненадёжна, свои лучи тени пускаются \
                     только для того света, у которого рядом проходит граница тени. \
                     Остальное берётся из картинки теней. Выключите, чтобы сравнить вид и \
                     время «края 3D» с прежним способом",
                    )
                    .changed()
                {
                    actions.push(PanelAction::EdgeShadowReuse(reuse));
                }
                let mut far = info.edge_far;
                if ui
                    .checkbox(&mut far, "Края: два луча вдали (опыт)")
                    .on_hover_text(
                        "8.11б: на краях, где пиксель накрывает больше 4 см сцены (дальние \
                     предметы), пускаются два доп. луча вместо четырёх. Края там чуть \
                     грубее (три ступени вместо пяти), зато «края 3D» дешевле. Включите и \
                     сравните вид и время «края 3D»",
                    )
                    .changed()
                {
                    actions.push(PanelAction::EdgeFar(far));
                }
                let mut bricks = info.brick_shadows;
                if ui
                    .checkbox(&mut bricks, "Тени моделей: кирпич поля")
                    .on_hover_text(
                        "8.15: тень модели из файла бросает её запечённая сетка расстояний — \
                     одно чтение картинки на шаг луча. Выключите, чтобы сравнить вид и \
                     время «теней 3D» с прежними заменителями из плоскостей граней",
                    )
                    .changed()
                {
                    actions.push(PanelAction::BrickShadows(bricks));
                }
                let mut parts = info.part_bounds;
                if ui
                    .checkbox(&mut parts, "Границы частей внутри моделей")
                    .on_hover_text(
                        "М.1: у модели из многих деталей шаг луча не считает детали, до \
                     которых заведомо дальше, чем до уже найденной. Вид тот же. \
                     Выключите, чтобы сравнить время «лучей 3D» с прежним, где каждый \
                     шаг считал все детали",
                    )
                    .changed()
                {
                    actions.push(PanelAction::PartBounds(parts));
                }
                let mut split = info.split_parts;
                if ui
                    .checkbox(&mut split, "Детали моделей — отдельные предметы")
                    .on_hover_text(
                        "Модель из многих деталей (стеллаж склада) делится на детали, и \
                     сетка отсева знает каждую деталь отдельно: шаг луча считает только \
                     детали рядом. Вид тот же. Выключите, чтобы сравнить время «лучей 3D» \
                     с прежним, где модель была одним предметом",
                    )
                    .changed()
                {
                    actions.push(PanelAction::SplitParts(split));
                }
                let mut object_boxes = info.object_boxes;
                if ui
                    .checkbox(&mut object_boxes, "Коробки предметов в шаге луча")
                    .on_hover_text(
                        "Шаг луча пропускает предмет, если до него далеко, — раньше это \
                     проверялось только по шару вокруг предмета. У длинной доски или балки \
                     шар огромен, и её считали почти везде. Теперь ещё и по коробке. Вид \
                     тот же. Выключите, чтобы сравнить время «лучей 3D»",
                    )
                    .changed()
                {
                    actions.push(PanelAction::ObjectBoxes(object_boxes));
                }
                ui.label("Замер краёв 3D").on_hover_text(
                    "Только для замера (8.1): проход «края 3D» пропускает одну часть работы. \
                 По разнице времени строки «края 3D» с «как обычно» видно, сколько стоит \
                 эта часть. Края при этом рисуются неверно — после замера верните \
                 «как обычно»",
                );
                ui.horizontal_wrapped(|ui| {
                    for probe in EdgeProbe::ALL {
                        if ui
                            .selectable_label(info.edge_probe == probe, probe.title())
                            .clicked()
                        {
                            actions.push(PanelAction::EdgeProbe(probe));
                        }
                    }
                });
            }
            if info.scene_id == DemoScene::Space {
                let (mut field, can) = info.space_field;
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut field, "Поле расстояний"))
                    .on_hover_text(
                        "Запечённое поле расстояний вокруг камеры (7.10): тени и затенение в углах \
                 не считают формы там, где поле уже говорит, что рядом пусто. Картинка та же; \
                 время поля — строка «поле» в счётчиках. Выключено по умолчанию: рядом с \
                 движущимися предметами поле пересчитывается каждый кадр и стоит дороже, \
                 чем экономит",
                    )
                    .changed()
                {
                    actions.push(PanelAction::SpaceField(field));
                }
                let (mut ao, can) = info.space_ao_field;
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut ao, "Углы из поля"))
                    .on_hover_text(
                        "Затенение в углах берёт дальние пробы прямо из поля расстояний (7.10г): \
                 быстрее, но у тонких краёв (тоньше 3 см) углы чуть другие",
                    )
                    .on_disabled_hover_text("Нужно включённое поле расстояний")
                    .changed()
                {
                    actions.push(PanelAction::SpaceAoField(ao));
                }
                let (_, can_field) = info.space_field;
                if ui
                    .add_enabled(
                        can_field && !info.field_bench_running,
                        egui::Button::new("Сравнить поле"),
                    )
                    .on_hover_text(
                        "Время сцены замирает, и по 240 кадров меряются три положения: без поля, \
                 с полем, с полем и «углами из поля». Около 15 секунд; камеру не трогать. \
                 Итог — здесь и в журнале. Пока время стоит, поле не пересчитывается: цена \
                 пересчёта у движущихся предметов в этот замер не входит",
                    )
                    .clicked()
                {
                    actions.push(PanelAction::FieldBench);
                }
                if let Some(text) = info.field_bench {
                    ui.label(egui::RichText::new(text).small());
                }
                let (mut via_field, can) = info.space_extrude_field;
                if ui
                    .add_enabled(
                        can,
                        egui::Checkbox::new(&mut via_field, "Выдавливание через поле (опыт)"),
                    )
                    .on_hover_text(
                        "Выдавленные фигуры верхнего уровня (в vector.ron — сердце и облако) \
                 рисуются через примитив «поле слоя» (7.18б): их поле лежит в картинке, а \
                 не в словах сцены. Картинка та же, время не хуже. Звезда и указатель \
                 остаются формами: их выдавливание внутри вырезания и объединения",
                    )
                    .on_disabled_hover_text(
                        "В кадре нет выдавленных фигур верхнего уровня (есть в \
                 --space-file scenes\\3d\\vector.ron)",
                    )
                    .changed()
                {
                    actions.push(PanelAction::SpaceExtrudeField(via_field));
                }
            }
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Камера в начало (R)").clicked() {
            actions.push(PanelAction::ResetCamera);
        }
        if ui.button("Снимок (F12)").clicked() {
            actions.push(PanelAction::Snapshot);
        }
    });
}

/// Строка «Физика»: тела, сочленения, мягкие тела и время шага Rapier.
fn physics_text(p: &reyvec_scene::game::physics::PhysicsStats) -> String {
    format!(
        "Физика: тел {} (спят {}), сочленений {} (порвано {}), мягких {} (частиц {}), шаг {:.2} мс",
        p.bodies, p.sleeping, p.joints, p.broken, p.soft, p.particles, p.step_ms
    )
}

/// Строка «Вода» (10.5): водоёмы, клетки и сколько из них не спит, время шага.
fn water_text(w: &reyvec_scene::WaterInfo) -> String {
    format!(
        "Вода: водоёмов {}, клеток {} (не спят {}), шаг {:.2} мс",
        w.bodies, w.cells, w.awake, w.step_ms
    )
}

/// Строка «Земля» (10.7): клетки, куски, перестройки после копания.
fn earth_text(e: &reyvec_scene::EarthInfo) -> String {
    format!(
        "Земля: клеток {}, кусков {}, перестроено {} (последняя {:.2} мс)",
        e.cells, e.chunks, e.rebuilt, e.rebuild_ms
    )
}

/// Строка «Скрипты»: файлы, предметы, правки на лету.
fn scripts_text(s: &reyvec_scene::ScriptInfo) -> String {
    format!(
        "Скрипты Luau: файлов {}, предметов {}, шаг {:.2} мс, перечитано после правки {}, память {:.1} МБ",
        s.files,
        s.actors,
        s.step_ms,
        s.reloads,
        s.memory as f64 / (1024.0 * 1024.0)
    )
}

/// Строка «Герой»: где стоит, скорость, идёт ли камера.
fn audio_text(a: &reyvec_audio::AudioStats) -> String {
    match (&a.device, &a.error) {
        (Some(device), _) => {
            let loaded = match a.load_ms {
                Some(ms) => format!("звуки собраны за {ms:.0} мс"),
                None => "звуки собираются".into(),
            };
            format!("Звук: {device}; {loaded}, сыграно {}", a.played)
        }
        (None, Some(e)) => format!("Звука нет: {e}"),
        (None, None) => "Звука нет".into(),
    }
}

fn particles_text(p: &reyvec_gpu::ParticleStats) -> String {
    let mut text = format!("Частицы: {} в работе", p.live);
    if p.dropped > 0 {
        text.push_str(&format!(", не влезло {}", p.dropped));
    }
    if p.obstacles > 0 {
        text.push_str(&format!(", препятствий {}", p.obstacles));
    }
    if p.obstacles_dropped > 0 {
        text.push_str(&format!(" (не влезло {})", p.obstacles_dropped));
    }
    text
}

fn player_text(p: &reyvec_scene::PlayerView, follow: bool) -> String {
    let state = if p.striking {
        "бьёт"
    } else if p.hanging {
        "висит на краю (вверх — забраться)"
    } else if p.on_ground {
        "на земле"
    } else {
        "в воздухе"
    };
    let speed = p.vel[0].hypot(p.vel[1]);
    let camera = if follow {
        "камера за героем"
    } else {
        "камера свободна (R — за героем)"
    };
    let anim = if p.anim.is_empty() {
        String::new()
    } else {
        format!(" ({})", p.anim)
    };
    format!(
        "Герой: {state}{anim}, здоровье {}/{}, x {:.2} y {:.2}, скорость {speed:.2}; {camera}; \
         твёрдых {}; ударов {}, попаданий {} (клавиши: Esc → Управление)",
        p.hp, p.max_hp, p.at[0], p.at[1], p.solids, p.swings, p.hits
    )
}

/// Строка «Ввод»: задержки от нажатия и геймпад (6.3).
fn input_text(p: &reyvec_gpu::PlayerStats, gamepad: Option<&str>) -> String {
    let delays = match (p.input_ms, p.frame_ms) {
        (Some(logic), Some(frame)) => {
            format!("нажатие → логика {logic:.1} мс, → кадр {frame:.1} мс")
        }
        (Some(logic), None) => format!("нажатие → логика {logic:.1} мс"),
        _ => "нажми стрелку или пробел".to_string(),
    };
    let pad = gamepad.map_or_else(
        || "геймпада нет".to_string(),
        |name| format!("геймпад: {name}"),
    );
    format!("Ввод: {delays}; {pad}")
}

/// Строка «Загрузка» сцены «из файла».
fn loading_text(stats: &reyvec_gpu::LoadStats) -> String {
    let mut text = if stats.background {
        "Загрузка: свой поток".to_string()
    } else {
        "Загрузка: в кадре".to_string()
    };
    if stats.pending > 0 {
        text += &format!(", в работе {}", stats.pending);
    }
    if let Some(last) = &stats.last {
        text += &format!(", последняя — {} ({} фигур): ", last.what, last.shapes);
        if last.background_ms > 0.0 {
            text += &format!(
                "в фоне {:.1} мс, в кадре {:.2} мс",
                last.background_ms, last.frame_ms
            );
        } else {
            text += &format!("в кадре {:.1} мс", last.frame_ms);
        }
    }
    text
}

/// Строка «Фигуры» сцены «из файла» (5.5б): сколько фигур живо и удалено, сколько места
/// на видеокарте и сколько из него дыры от удалённых.
fn memory_text(m: &reyvec_gpu::ShapeMemory) -> String {
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let mut text = format!(
        "Фигуры: в наборе {}, удалено {}; на видеокарте {:.1} МБ, из них дыры {:.1} МБ",
        m.live,
        m.removed,
        mb(m.gpu.used),
        mb(m.gpu.garbage)
    );
    if m.gpu.compacting {
        text += ", переписываю без дыр";
    }
    if m.gpu.compactions > 0 {
        text += &format!(" (переписано {} раз)", m.gpu.compactions);
    }
    text
}

/// Строка «Свет» (5.5в): сколько источников и SDF-объектов в сцене и сколько из них ушло
/// в кадр (остальные за экраном или не влезли в пределы видеокарты).
fn cull_text(c: &reyvec_gpu::CullStats) -> String {
    let part = |total: usize, drawn: usize, over: usize| {
        let mut t = format!("в сцене {total}, в кадре {drawn}");
        if over > 0 {
            t += &format!(" (ещё {over} на экране не влезли)");
        }
        t
    };
    format!(
        "Свет: {}; SDF-объекты: {}",
        part(c.lights, c.lights_drawn, c.lights_over),
        part(c.objects, c.objects_drawn, c.objects_over)
    )
}

/// Приближение для панели: «2.5», «0.25», «128».
fn zoom_text(zoom: f64) -> String {
    if zoom >= 10.0 {
        format!("{zoom:.0}")
    } else if zoom >= 1.0 {
        format!("{zoom:.1}")
    } else {
        format!("{zoom:.2}")
    }
}

/// Подпись размера картинки замера фильтра (опыт Р4).
fn bench_size(k: usize) -> String {
    let (w, h) = reyvec_gpu::BENCH_SIZES[k.min(reyvec_gpu::BENCH_SIZES.len() - 1)];
    format!("{w}×{h}")
}

/// Проходы, которые шагают лучами по сцене «3D»: вместе у них свой бюджет
/// (`docs/decisions/0003-performance-targets.md`).
const RAYMARCH_PASSES: [&str; 8] = [
    "лучи 3D грубо",
    "реймарчинг",
    "коробки RT",
    "кэш солнца",
    "тени 3D",
    "края 3D: поиск",
    "края 3D: тени",
    "края 3D",
];
const RAYMARCH_BUDGET_MS: f64 = 2.0;
/// Бюджет подготовки кадра 3D на процессоре (цель этапа 8: 1000+ объектов, ≤ 1 мс).
const CPU_BUDGET_MS: f64 = 1.0;

/// Строка сетки отсева и отсева по взгляду объёмного кадра (сцена «3D» и 2.5D-вид).
fn grid_text(info: &PanelInfo) -> String {
    let grid = match (info.space_culling, info.space_grid) {
        (false, _) => "сетка отсева выключена (culling: false)".to_string(),
        (true, None) => "сетка отсева включена".to_string(),
        (true, Some(g)) => {
            let fine = g.fine.map_or(String::new(), |(cell, d)| {
                format!(
                    "; мелкая сетка в тесной части: клетка {cell:.2} м, {}×{}×{}",
                    d[0], d[1], d[2]
                )
            });
            format!(
                "сетка отсева: клетка {:.2} м, {}×{}×{}, в списке клетки в среднем {:.1}, \
                 не больше {}{fine}",
                g.cell, g.dims[0], g.dims[1], g.dims[2], g.mean_list, g.max_list
            )
        }
    };
    match info.space_in_view {
        Some((kept, total)) => format!("{grid}, в кадре {kept} из {total}"),
        None => format!("{grid}, отсев по взгляду выключен (view_culling: false)"),
    }
}

/// Строка поля уровня (7.18в); `None` — способ рисовать не «поле».
fn level_field_text(status: LevelFieldStatus) -> Option<String> {
    Some(match status {
        LevelFieldStatus::Off => return None,
        LevelFieldStatus::Baking { reason } => {
            format!("Поле уровня: печётся ({reason}), пока кадр как у SDF")
        }
        LevelFieldStatus::Ready {
            size,
            cell,
            plates,
            solids,
            shapes,
            bake_ms,
            megabytes,
            patched,
            rebaking,
        } => {
            let mut text = format!(
                "Поле уровня: {}×{} по {:.0} см ({megabytes:.0} МБ), в нём плит {plates} и \
                 брусков {solids}, формами {shapes}; пеклось {bake_ms:.0} мс",
                size.0,
                size.1,
                cell * 100.0
            );
            if let Some(p) = patched {
                text += &format!(
                    "; перепечено на месте: кусков {}, точек {}, {:.2} мс",
                    p.pieces, p.points, p.ms
                );
            }
            if rebaking {
                text += "; печётся целиком заново в фоне";
            }
            text
        }
        LevelFieldStatus::Failed(reason) => format!("Поле уровня: нет ({reason}), кадр как у SDF"),
    })
}

/// Счётчики объёмного кадра (7.18б): пиксели края, время процессора, размер данных сцены;
/// у пределов — жёлтым с 75 %, красным при нарушении (раньше о нём писал только журнал).
/// Раздел «Лучи 3D (счётчики)»: таблица по проходам, пока включены счётчики (7.18д2).
fn ray_count_section(ui: &mut egui::Ui, s: &reyvec_gpu::SpaceStats, counting: bool) {
    if s.rays.is_none() && !counting {
        return;
    }
    section(ui, "Лучи 3D (счётчики)", true, |ui| {
        match &s.rays {
            Some(rays) => {
                let lines = ray_count_lines(rays);
                let response = ui.label(mono(lines.join("\n")));
                response.on_hover_text(
                    "Лучей — сколько лучей пустил проход за кадр (у «грубо» — квадратов 8×8, у \
                     «углов» — точек). Шаг/луч — шагов на луч (у «углов» — проб на точку). \
                     Сцена/луч — вычислений сцены на луч, в скобках из них для нормали. \
                     Объект, форма, поле — на одно вычисление сцены: сколько объектов проверено \
                     по шару-границе, у скольких посчитана сама форма и сколько раз прочитано \
                     поле слоя. «Края: тени» — тени и затенение в углах пикселей края вместе",
                );
            }
            None if counting => {
                ui.label(mono("Лучи 3D: счётчики ждут кадра".to_string()));
            }
            None => {}
        }
        if let Some(k) = &s.edge_kinds {
            ui.label(mono(edge_kind_lines(k).join("\n"))).on_hover_text(
                "Почему пиксель попал в края (8.11а): у моделей расходятся образцы полигонов, \
                 у соседа небо, другой материал, резко другая нормаль (ребро коробки или \
                 силуэт) или разрыв по глубине (силуэт на фоне). «Почти не видно» — цвет \
                 пикселя и соседа за краем на экране отличается не больше чем на 2 или 8 \
                 ступеней из 255: сглаживание там глазу почти незаметно",
            );
        }
    });
}

/// Строки «Края 3D по причине» (8.11а): доли от всех пикселей края.
fn edge_kind_lines(k: &reyvec_gpu::EdgeCounts) -> Vec<String> {
    let share = |n: u64| {
        if k.pixels == 0 {
            0.0
        } else {
            n as f64 * 100.0 / k.pixels as f64
        }
    };
    vec![
        format!("Края 3D по причине ({}):", amount(k.pixels)),
        format!(
            "  модели {:.0} %, небо {:.0} %, материал {:.0} %, нормаль {:.0} %, глубина {:.0} %",
            share(k.mesh),
            share(k.sky),
            share(k.material),
            share(k.normal),
            share(k.depth)
        ),
        format!(
            "  почти не видно: до 2/255 {:.0} %, до 8/255 {:.0} %",
            share(k.faint2),
            share(k.faint8)
        ),
    ]
}

fn space_stats_lines(ui: &mut egui::Ui, s: &reyvec_gpu::SpaceStats) {
    let red = Color32::from_rgb(255, 90, 80);
    let edges = match s.edge_pixels {
        Some(n) => {
            let share = if s.pixels > 0 {
                f64::from(n) / f64::from(s.pixels) * 100.0
            } else {
                0.0
            };
            let tail = if n > reyvec_gpu::MAX_EDGE_PIXELS {
                format!(
                    ", в список вошло {}, остальные одним лучом",
                    reyvec_gpu::MAX_EDGE_PIXELS
                )
            } else {
                String::new()
            };
            let exact = s
                .edge_unreliable
                .map_or_else(String::new, |u| format!(", с точными тенями {u}"));
            let pairs = s
                .edge_pairs
                .filter(|&p| p > 0)
                .map_or_else(String::new, |p| format!(", с двумя лучами {p}"));
            format!("Края 3D: {n} пикселей ({share:.1} % кадра 3D){exact}{pairs}{tail}")
        }
        None => "Края 3D: число пикселей неизвестно (сглаживание выключено)".to_string(),
    };
    ui.label(mono(edges));
    let f = &s.frame;
    ui.label(mono(format!(
        "Кадр 3D до отсева: предметов {}, движется {}, моделей {} частей ({} граней), \
         заменителей для теней {}",
        f.shapes, s.moving, f.mesh_parts, f.triangles, f.proxies
    )));
    if let Some((dirty, total)) = s.shadow_tiles {
        ui.label(mono(format!(
            "Тени из прошлого кадра: пересчитано квадратов {dirty} из {total} ({:.0} %)",
            f64::from(dirty) * 100.0 / f64::from(total.max(1))
        )));
    }
    if let Some((unique, triangles)) = s.shape_meshes {
        ui.label(mono(format!(
            "Сетки из форм (для режима «треугольники»): разных {unique}, треугольников {triangles}"
        )));
    }
    ui.label(
        mono(format!(
            "Процессор: сборка форм 3D {:.2} мс, отсев, упаковка и запись {:.2} мс \
             (бюджет {CPU_BUDGET_MS} мс)",
            s.build_ms, s.pack_ms
        ))
        .color(budget_color(s.build_ms + s.pack_ms, CPU_BUDGET_MS)),
    );
    let (max_objects, max_words) = (reyvec_gpu::MAX_SCENE_OBJECTS, reyvec_gpu::MAX_SCENE_WORDS);
    let share = (f64::from(s.objects) / max_objects as f64).max(s.words as f64 / max_words as f64);
    ui.label(
        mono(format!(
            "Данные сцены 3D: объектов {} из {max_objects}, слов {} из {max_words} ({:.2} МБ из 8)",
            s.objects,
            s.words,
            s.words as f64 * 4.0 / (1024.0 * 1024.0)
        ))
        .color(budget_color(share, 1.0)),
    );
    if s.dropped > 0 {
        ui.label(
            mono(format!(
                "Объектов больше предела {max_objects}: {} не рисуются",
                s.dropped
            ))
            .color(red),
        );
    }
    if let Some(needed) = s.overflow {
        ui.label(
            mono(format!(
                "Сцена 3D не поместилась в буфер: нужно {needed} слов из {max_words}, рисуется пустой"
            ))
            .color(red),
        );
    }
}

/// Число для таблицы счётчиков: «930», «32.4 тыс.», «2.07 млн».
fn amount(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    // Три значащие цифры; единица — по уже округлённому числу (999 600 — «1.00 млн»).
    let mut v = n as f64 / 1e3;
    for unit in ["тыс.", "млн", "млрд"] {
        let digits = if v >= 99.95 {
            0
        } else if v >= 9.995 {
            1
        } else {
            2
        };
        let rounded = format!("{v:.digits$}");
        if unit == "млрд" || rounded.parse::<f64>().unwrap_or(v) < 1000.0 {
            return format!("{rounded} {unit}");
        }
        v /= 1e3;
    }
    unreachable!("последняя единица возвращается всегда")
}

/// Таблица счётчиков лучей 3D по проходам (7.18д2).
fn ray_count_lines(rays: &[reyvec_gpu::RayCounts; reyvec_gpu::RAY_PASSES]) -> Vec<String> {
    let per = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let mut lines = vec![
        "Лучи 3D за кадр (счётчики)".to_string(),
        format!(
            "  {:<11}{:>11}{:>8}{:>15}{:>7}{:>6}{:>6}{:>6}",
            "проход", "лучей", "шаг/луч", "сцена/луч", "объект", "форма", "прим", "поле"
        ),
    ];
    for (name, c) in reyvec_gpu::RAY_PASS_NAMES.iter().zip(rays) {
        let scene = if c.normal > 0 {
            format!("{:.1} ({:.1})", per(c.scene, c.rays), per(c.normal, c.rays))
        } else {
            format!("{:.1}", per(c.scene, c.rays))
        };
        lines.push(format!(
            "  {name:<11}{:>11}{:>8.1}{scene:>15}{:>7.1}{:>6.1}{:>6.1}{:>6.2}",
            amount(c.rays),
            per(c.steps, c.rays),
            per(c.objects, c.scene),
            per(c.forms, c.scene),
            per(c.prims, c.scene),
            per(c.field, c.scene),
        ));
    }
    let total = |f: fn(&reyvec_gpu::RayCounts) -> u64| rays.iter().map(f).sum::<u64>();
    lines.push(format!(
        "  всего: сцена {}, форм {}, примитивов {}, поле {}, материал {}",
        amount(total(|c| c.scene)),
        amount(total(|c| c.forms)),
        amount(total(|c| c.prims)),
        amount(total(|c| c.field)),
        amount(total(|c| c.material)),
    ));
    lines
}

/// Зелёный, пока время укладывается в бюджет с запасом, жёлтый у края, красный сверх.
fn budget_color(ms: f64, budget: f64) -> Color32 {
    if ms <= budget * 0.75 {
        Color32::from_rgb(110, 210, 120)
    } else if ms <= budget {
        Color32::from_rgb(240, 200, 80)
    } else {
        Color32::from_rgb(255, 90, 80)
    }
}

/// Столбики времени видеокарты по кадрам и линия бюджета.
fn gpu_chart(ui: &mut egui::Ui, history: &VecDeque<f32>) {
    let size = egui::vec2(260.0, 56.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_black_alpha(90));
    let max = history
        .iter()
        .copied()
        .fold(GPU_BUDGET_MS as f32 * 1.25, f32::max);
    let y_of = |ms: f32| rect.bottom() - (ms / max).min(1.0) * rect.height();
    let bar = rect.width() / HISTORY as f32;
    let start = HISTORY - history.len();
    for (i, &ms) in history.iter().enumerate() {
        let x = rect.left() + (start + i) as f32 * bar;
        let r =
            egui::Rect::from_min_max(egui::pos2(x, y_of(ms)), egui::pos2(x + bar, rect.bottom()));
        painter.rect_filled(r, 0.0, budget_color(f64::from(ms), GPU_BUDGET_MS));
    }
    let budget_y = y_of(GPU_BUDGET_MS as f32);
    painter.line_segment(
        [
            egui::pos2(rect.left(), budget_y),
            egui::pos2(rect.right(), budget_y),
        ],
        egui::Stroke::new(1.0, Color32::from_white_alpha(140)),
    );
    painter.text(
        egui::pos2(rect.right() - 4.0, budget_y - 2.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{GPU_BUDGET_MS:.0} мс"),
        egui::FontId::monospace(11.0),
        Color32::from_white_alpha(170),
    );
}

/// Шрифты с кириллицей (лицензии в `assets/fonts/README.md`).
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.otf"
        ))),
    );
    fonts.font_data.insert(
        "jetbrains-mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["inter".into(), "jetbrains-mono".into()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["jetbrains-mono".into(), "inter".into()],
    );
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Таблица счётчиков лучей (7.18д2): числа коротко, деления без нуля в знаменателе,
    /// столбцы ровные, строка на проход.
    #[test]
    fn ray_count_table() {
        assert_eq!(amount(930), "930");
        assert_eq!(amount(32_400), "32.4 тыс.");
        assert_eq!(amount(2_073_600), "2.07 млн");
        assert_eq!(amount(461_000_000), "461 млн");
        assert_eq!(amount(999_600), "1.00 млн");
        assert_eq!(amount(9_996), "10.0 тыс.");
        assert_eq!(amount(99_960), "100 тыс.");
        let mut rays = [reyvec_gpu::RayCounts::default(); reyvec_gpu::RAY_PASSES];
        rays[1] = reyvec_gpu::RayCounts {
            rays: 2_073_600,
            steps: 8_294_400,
            scene: 12_441_600,
            normal: 4_147_200,
            objects: 37_324_800,
            forms: 12_441_600,
            field: 12_441_600,
            material: 2_073_600,
            prims: 62_208_000,
        };
        let lines = ray_count_lines(&rays);
        assert_eq!(lines.len(), 2 + reyvec_gpu::RAY_PASSES + 1);
        let march = &lines[3];
        assert!(
            march.contains("реймарчинг") && march.contains("2.07 млн"),
            "{march}"
        );
        assert!(
            march.contains("4.0") && march.contains("6.0 (2.0)"),
            "{march}"
        );
        assert!(
            march.contains("3.0") && march.contains("5.0") && march.contains("1.00"),
            "{march}"
        );
        assert!(
            lines[2].contains("грубо") && lines[2].contains(" 0.0"),
            "{}",
            lines[2]
        );
        let width = |l: &String| l.chars().count();
        assert!(
            lines[2..8].iter().all(|l| width(l) == width(&lines[1])),
            "{lines:#?}"
        );
        assert!(lines[8].contains("сцена 12.4 млн"), "{}", lines[8]);
    }

    #[test]
    fn edge_kinds_are_shares_of_all_edges() {
        let k = reyvec_gpu::EdgeCounts {
            pixels: 200,
            mesh: 20,
            sky: 30,
            material: 50,
            normal: 80,
            depth: 20,
            faint2: 10,
            faint8: 40,
        };
        let lines = edge_kind_lines(&k);
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains("модели 10 %"), "{}", lines[1]);
        assert!(lines[1].contains("нормаль 40 %"), "{}", lines[1]);
        assert!(lines[2].contains("до 8/255 20 %"), "{}", lines[2]);
        let empty = edge_kind_lines(&reyvec_gpu::EdgeCounts::default());
        assert!(empty[1].contains("модели 0 %"), "{}", empty[1]);
    }

    #[test]
    fn budget_colors() {
        assert_eq!(
            budget_color(1.0, GPU_BUDGET_MS),
            Color32::from_rgb(110, 210, 120)
        );
        assert_eq!(
            budget_color(3.5, GPU_BUDGET_MS),
            Color32::from_rgb(240, 200, 80)
        );
        assert_eq!(
            budget_color(5.0, GPU_BUDGET_MS),
            Color32::from_rgb(255, 90, 80)
        );
    }

    #[test]
    fn raymarching_has_its_own_budget() {
        // 1,8 мс — уже у края своих 2 мс, хотя для всего кадра (4 мс) это мало.
        assert_eq!(
            budget_color(1.8, RAYMARCH_BUDGET_MS),
            Color32::from_rgb(240, 200, 80)
        );
        assert!(RAYMARCH_PASSES.contains(&"реймарчинг"));
    }

    /// Панель раскладывается без окна: шрифты читаются, кириллица и цифры есть в атласе.
    /// Обе панели целиком в окне 1280×720 и не шире своих ширин: что не влезло по высоте,
    /// прокручивается внутри панели, а не уходит за край кадра.
    fn assert_panels_fit(ctx: &egui::Context) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        for (name, width) in [("Счётчики", COUNTERS_WIDTH), ("Сцены", CONTROLS_WIDTH)]
        {
            let rect = ctx
                .memory(|m| m.area_rect(egui::Id::unique(name)))
                .unwrap_or_else(|| panic!("панель «{name}» не нарисована"));
            assert!(
                screen.contains_rect(rect),
                "панель «{name}» выходит за окно: {rect:?}"
            );
            // Рамка окна egui добавляет поля с двух сторон.
            assert!(
                rect.width() <= width + 40.0,
                "панель «{name}» шире {width}: {}",
                rect.width()
            );
        }
        let left = ctx
            .memory(|m| m.area_rect(egui::Id::unique("Счётчики")))
            .unwrap();
        let right = ctx
            .memory(|m| m.area_rect(egui::Id::unique("Сцены")))
            .unwrap();
        assert!(
            !left.intersects(right),
            "панели наезжают: {left:?} и {right:?}"
        );
    }

    #[test]
    fn panel_lays_out_with_cyrillic_fonts() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let timings = GpuFrameTimings {
            total_ms: 0.25,
            passes: vec![reyvec_gpu::PassTiming {
                name: "сцена",
                ms: 0.25,
            }],
        };
        let info = PanelInfo {
            adapter: "Видеокарта",
            mode: "VSync",
            extent: [1280, 720],
            fps: 144.0,
            frame_ms: 6.94,
            gpu: Some(&timings),
            graph: None,
            validation: true,
            validation_errors: 0,
            hot_reload: true,
            shader_error: None,
            scene_file: None,
            scene_error: None,
            space_file: None,
            space_files: &[],
            space_file_now: None,
            space_error: None,
            space_objects: 0,
            space_culling: true,
            space_in_view: Some((150, 202)),
            space_grid: None,
            space_stats: Some(reyvec_gpu::SpaceStats {
                build_ms: 0.41,
                pack_ms: 0.22,
                objects: 155,
                words: 141_500,
                dropped: 0,
                overflow: None,
                edge_pixels: Some(61_200),
                edge_unreliable: Some(25_100),
                edge_pairs: Some(0),
                pixels: 1280 * 720,
                frame: reyvec_gpu::FrameCounts {
                    shapes: 150,
                    proxies: 4,
                    mesh_parts: 10,
                    triangles: 800,
                },
                moving: 12,
                shape_meshes: Some((16, 393_968)),
                shadow_tiles: Some((120, 2040)),
                rays: Some(
                    [reyvec_gpu::RayCounts {
                        rays: 2_073_600,
                        steps: 8_300_000,
                        scene: 11_600_000,
                        normal: 3_260_000,
                        objects: 40_000_000,
                        forms: 15_000_000,
                        field: 11_600_000,
                        material: 900_000,
                        prims: 30_000_000,
                    }; reyvec_gpu::RAY_PASSES],
                ),
                edge_kinds: Some(reyvec_gpu::EdgeCounts {
                    pixels: 61_200,
                    mesh: 3_000,
                    sky: 9_000,
                    material: 20_000,
                    normal: 25_000,
                    depth: 4_200,
                    faint2: 6_000,
                    faint8: 15_000,
                }),
            }),
            space_compute: (false, false),
            space_smooth: (true, true),
            post_aa: false,
            space_triangles: false,
            space_counters: (true, true),
            space_free: true,
            space_boxes: true,
            space_rt: None,
            sun_cache: None,
            shadow_reuse: false,
            tensor_bench: (false, 0, false),
            edge_probe: EdgeProbe::Off,
            edge_creases: true,
            edge_shadow_reuse: true,
            edge_far: false,
            brick_shadows: true,
            part_bounds: true,
            split_parts: true,
            object_boxes: true,
            reflections: true,
            glossy: true,
            path_ref: false,
            path_live: false,
            path_restir: true,
            path_denoise: true,
            path_gi: true,
            path_cache: true,
            path_gi_quarter: true,
            path_samples: None,
            space_scale: SpaceScale::Full,
            level_view: false,
            level_render: LevelRender::Sdf,
            level_field: LevelFieldStatus::Off,
            space_field: (true, true),
            space_ao_field: (true, true),
            space_extrude_field: (false, true),
            field_bench: Some("Сравнение поля (среднее за 240 кадров):\nбез поля: тени 0.722"),
            field_bench_running: false,
            logic: Some((600, 0.012)),
            player: Some(reyvec_gpu::PlayerStats {
                view: reyvec_scene::PlayerView {
                    at: [0.5, -0.64],
                    vel: [1.6, 0.0],
                    on_ground: true,
                    hanging: false,
                    solids: 14,
                    striking: false,
                    swings: 3,
                    hits: 2,
                    anim: "бежит",
                    ..Default::default()
                },
                input_ms: Some(8.3),
                frame_ms: Some(17.5),
            }),
            scripts: Some(reyvec_scene::ScriptInfo {
                files: 2,
                actors: 4,
                reloads: 1,
                errors: vec!["жук.luau:3: ожидалось end".into()],
                memory: 300_000,
                step_ms: 0.12,
            }),
            physics: Some(reyvec_scene::game::physics::PhysicsStats {
                bodies: 320,
                sleeping: 200,
                joints: 60,
                broken: 1,
                soft: 6,
                particles: 180,
                step_ms: 1.2,
            }),
            water: Some(reyvec_scene::WaterInfo {
                bodies: 2,
                cells: 11_200,
                awake: 3_072,
                step_ms: 0.8,
            }),
            earth: Some(reyvec_scene::EarthInfo {
                cells: 57_600,
                chunks: 15,
                rebuilt: 4,
                rebuild_ms: 1.5,
            }),
            space_physics: Some(reyvec_scene::space_physics::SpacePhysicsStats {
                bodies: 33,
                awake: 12,
                settled: 21,
                changes: 3,
                fixed: 25,
                meshes: 0,
                step_ms: 0.4,
                scripts: 2,
                script_ms: 0.05,
            }),
            space: Some("Камера 3D: перспектива".into()),
            gamepad: Some("Xbox Controller"),
            follow: true,
            audio: Some(reyvec_audio::AudioStats {
                device: Some("Динамики, 48000 Гц, каналов 2".into()),
                error: None,
                load_ms: Some(120.0),
                played: 42,
                skipped: 0,
                music: true,
                volume: 1.0,
            }),
            particles: Some(reyvec_gpu::ParticleStats {
                live: 1200,
                dropped: 0,
                fountain: false,
                obstacles: 40,
                obstacles_dropped: 0,
            }),
            loading: reyvec_gpu::LoadStats {
                background: true,
                pending: 1,
                last: Some(reyvec_gpu::LastLoad {
                    what: "картина",
                    shapes: 3890,
                    background_ms: 41.5,
                    frame_ms: 0.31,
                }),
                details: None,
                memory: reyvec_gpu::ShapeMemory {
                    live: 6100,
                    removed: 7780,
                    gpu: reyvec_gpu::MeshMemory {
                        used: 12 << 20,
                        garbage: 4 << 20,
                        compacting: true,
                        compactions: 2,
                    },
                },
            },
            cull: reyvec_gpu::CullStats {
                lights: 30,
                lights_drawn: 16,
                lights_over: 2,
                objects: 20,
                objects_drawn: 5,
                objects_over: 0,
            },
            last_snapshot: Some("кадр-001.png"),
            scene: "векторы",
            msaa: "MSAA 4×",
            msaa_is_default: true,
            compact_scene: true,
            perceptual_edges: true,
            fill: "у каждой фигуры свой способ",
            zoom: false,
            camera_zoom: 1.0,
            vector_cpu: Some(reyvec_gpu::VectorCpu {
                scene_ms: 0.4,
                engine_ms: 0.25,
                shapes: 10_000,
                drawn: 312,
            }),
            scene_id: DemoScene::Vector,
            msaa_now: Msaa::X4,
            msaa_options: &[Msaa::Off, Msaa::X2, Msaa::X4, Msaa::X8],
            compact_supported: true,
            fill_mode: FillMode::PerShape,
            light_field: false,
            glow: true,
            dither: true,
        };
        let history: VecDeque<f32> = [0.2, 0.3, 5.0].into_iter().collect();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        // Первый проход egui только меряет окна и ничего не рисует, поэтому кадров два.
        let mut atlas = false;
        let mut actions = Vec::new();
        let mut prims = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                show_panels(ui.ctx(), &info, &history, &mut actions);
            });
            atlas |= !out.textures_delta.set.is_empty();
            out.textures_delta.clear();
            prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        }
        assert!(!prims.is_empty(), "панель нарисована");
        assert_panels_fit(&ctx);
        // Сцена «3D» с 2.5D-видом: раскрыты все разделы обеих панелей.
        let info = PanelInfo {
            scene_id: DemoScene::Space,
            level_view: true,
            ..info
        };
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                show_panels(ui.ctx(), &info, &history, &mut actions);
            });
            out.textures_delta.clear();
        }
        assert_panels_fit(&ctx);
        assert!(atlas, "атлас шрифта загружается");
        assert!(actions.is_empty(), "без нажатий действий нет");
    }
}
