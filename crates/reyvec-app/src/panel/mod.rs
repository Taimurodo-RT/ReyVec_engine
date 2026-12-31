//! Панели поверх кадра (egui): счётчики слева, выбор сцены и настройки справа. F1
//! показывает и прячет обе.

mod controls;
pub(crate) mod fonts;
mod space_stats;
mod text;
use controls::controls;
pub use fonts::fonts;
use space_stats::*;
use text::*;

use std::collections::VecDeque;

use egui::{Color32, FontFamily, RichText};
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
    /// Окно «Эффекты экрана» (Эф.1): открыть или закрыть.
    FxLab,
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
    /// Тени моделей по треугольникам через RT-ядра (Тр.1б).
    ModelRtShadows(bool),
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
    /// Тени моделей картами (Тр.1).
    ModelShadowMaps(bool),
    /// Границы частей внутри моделей (М.1).
    PartBounds(bool),
    /// Сплошные материалы Matsynth (0028): вкл — по формулам, выкл — простой цвет.
    SolidMaterials(bool),
    /// Детали тяжёлых моделей — отдельные предметы сетки отсева (склад).
    SplitParts(bool),
    /// Тяжёлые неподвижные модели — кирпичами со своими списками правок (С.0ж).
    BrickLists(bool),
    /// Шаг луча отсеивает предметы и по коробке (М.1в).
    ObjectBoxes(bool),
    /// Кусочки моделей из файлов (Кл.1).
    ModelClusters(bool),
    /// Кусочки моделей только в больших сценах (выключено — всегда).
    ModelClustersAuto(bool),
    /// Отсев кусочков моделей, закрытых другими (Кл.2).
    ModelOcclusion(bool),
    /// Растяжение уменьшенной «3D» через FSR 1.
    SpaceFsr1(bool),
    /// Резкость RCAS после растяжения FSR 1.
    SpaceRcas(bool),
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
    /// Тени моделей по треугольникам через RT-ядра (Тр.1б): `None` — видеокарта не умеет.
    pub model_rt_shadows: Option<bool>,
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
    /// Тени моделей картами (Тр.1).
    pub model_shadow_maps: bool,
    /// Границы частей внутри моделей (М.1).
    pub part_bounds: bool,
    /// Сплошные материалы Matsynth (0028).
    pub solid_materials: bool,
    /// Детали тяжёлых моделей — отдельные предметы сетки отсева.
    pub split_parts: bool,
    /// Тяжёлые неподвижные модели — кирпичами со списками (С.0ж).
    pub brick_lists: bool,
    /// Шаг луча отсеивает предметы и по коробке.
    pub object_boxes: bool,
    /// Кусочки моделей из файлов (Кл.1).
    pub model_clusters: bool,
    /// Кусочки только в больших сценах (сами по числу моделей и треугольников).
    pub model_clusters_auto: bool,
    /// Отсев кусочков моделей, закрытых другими (Кл.2).
    pub model_occlusion: bool,
    /// Растяжение уменьшенной «3D» через FSR 1.
    pub space_fsr1: bool,
    /// Резкость RCAS после растяжения FSR 1.
    pub space_rcas: bool,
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
    /// Время процессора на экраны `.rui` за полсекунды (стабилизация UI, шаг 1).
    pub ui_cost: Option<reyvec_ui::UiCost>,
    /// Ошибки экранов по данным игры (Ст.2): экран рисуется, ошибка — здесь.
    pub ui_problems: Vec<String>,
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
        fx_lab: Option<&mut crate::fx_lab::FxLab>,
    ) -> Option<UiFrame> {
        // Меню и консоль забирают мышь и клавиши себе.
        self.menu = game
            .as_ref()
            .is_some_and(|(g, _)| g.menu_open() || g.console.is_open());
        let mut fx_lab = fx_lab;
        let lab_open = fx_lab.as_ref().is_some_and(|l| l.open);
        if !self.visible && game.is_none() && debug.is_none() && !lab_open {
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
            if let Some(lab) = fx_lab.as_mut() {
                lab.window(ui.ctx());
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
    // Экраны видны во всех сценах: строка рядом с FPS, за бюджетом — оранжевая.
    if let Some(c) = info.ui_cost.filter(|c| c.frames > 0) {
        let line = mono(c.line());
        ui.label(if c.worst_ms() > reyvec_ui::cost::BUDGET_MS {
            line.color(Color32::from_rgb(255, 170, 60))
        } else {
            line
        });
    }
    for p in &info.ui_problems {
        ui.label(RichText::new(format!("Ошибка данных экрана: {p}")).color(red));
    }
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
        section(ui, "Сцена 3D", true, |ui| stats_space(ui, info, text));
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
            stats_loading(ui, info)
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

/// Счётчики сцены «3D».
fn stats_space(ui: &mut egui::Ui, info: &PanelInfo, text: &str) {
    ui.label(mono(text.to_owned())).on_hover_text(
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
}

/// Загрузка в фоне и память фигур.
fn stats_loading(ui: &mut egui::Ui, info: &PanelInfo) {
    ui.label(mono(loading_text(&info.loading)));
    if let Some(d) = &info.loading.details {
        ui.label(mono(format!(
            "Уровни детализации: {} фигур, в фоне {:.1} мс, в кадре {:.2} мс",
            d.shapes, d.background_ms, d.frame_ms
        )));
    }
    ui.label(mono(memory_text(&info.loading.memory)));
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
                model_clusters: Some(reyvec_gpu::ModelClusters {
                    seen: 900,
                    triangles: 104_000,
                    checked: 2_400,
                    total: 3_100,
                    hidden: 1_100,
                    occlusion: true,
                }),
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
            model_rt_shadows: None,
            sun_cache: None,
            shadow_reuse: false,
            tensor_bench: (false, 0, false),
            edge_probe: EdgeProbe::Off,
            edge_creases: true,
            edge_shadow_reuse: true,
            edge_far: false,
            brick_shadows: true,
            model_shadow_maps: false,
            part_bounds: true,
            solid_materials: true,
            split_parts: true,
            brick_lists: false,
            object_boxes: true,
            model_clusters: true,
            model_clusters_auto: true,
            model_occlusion: true,
            space_fsr1: false,
            space_rcas: true,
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
            ui_problems: vec!["hud.rui: строка 3: игра не даёт «game.hero.hp»".into()],
            ui_cost: Some(reyvec_ui::UiCost {
                frames: 30,
                total: std::time::Duration::from_micros(4_500),
                worst: std::time::Duration::from_micros(700),
                restyles: 2,
                layouts: 2,
                ..reyvec_ui::UiCost::default()
            }),
            audio: Some(reyvec_audio::AudioStats {
                device: Some("Динамики, 48000 Гц, каналов 2".into()),
                error: None,
                load_ms: Some(120.0),
                played: 42,
                skipped: 0,
                music: true,
                volume: 1.0,
                buses: [1.0; 3],
                files: 2,
                file_error: None,
                music_file: None,
                voice_file: None,
                acoustics: reyvec_audio::Acoustics::DRY,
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
