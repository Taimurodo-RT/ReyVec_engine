//! Редактор ReyVec (Р.1, каркас): отдельная программа на том же движке.
//!
//! Окно открывается на весь экран без рамки системы: свои кнопки «свернуть, развернуть,
//! закрыть» стоят в верхней полосе, окно тащат за пустое место полосы и растягивают за
//! края. Посередине — настоящий кадр движка со сценой из файла, вокруг — панели egui
//! (раскладка описана данными в [`layout`]). «Играть» запускает игру прямо в окне сцены,
//! «Стоп» возвращает сцену к началу.
//!
//! В режиме правки (Р.4) предметы выбирают щелчком, двигают, поворачивают и меняют в
//! размере ручками или числами в инспекторе; Ctrl+S пишет файл сцены. Правка меняет в
//! тексте файла только нужное число ([`ron_edit`]), поэтому комментарии и порядок полей
//! в файле остаются, а отмена — это просто прошлый текст ([`doc`]).
//!
//! Слабое место: движок рисует сцену на всё окно, а панели лежат поверх неё. Камера
//! сдвинута так, чтобы середина сцены была посередине свободного места. Отдельная
//! картинка сцены точно под размер середины — следующий шаг.

mod acoustics_ui;
mod arrange;
mod assets;
mod backup;
mod blocks_cases;
mod blocks_edit;
mod build_ui;
mod clay_edit;
mod code;
mod code_book;
mod code_stand;
mod contour;
mod convert;
mod cost;
mod data_ui;
mod dialog_graph;
mod disk;
mod disk_watch;
mod doc;
mod endless;
mod engine;
mod explorer;
mod ext;
pub(crate) mod files;
mod font_library;
mod formula_plates;
mod genre_templates;
mod geom;
mod history;
mod icon_collection;
mod icon_library;
mod icon_pick;
mod icons;
pub(crate) mod journal;
mod kit_edit;
mod labels;
mod launch;
mod layout;
mod level_map;
mod link;
mod logic_arrange;
mod logic_library;
mod logic_nodes;
mod logic_rules;
mod logic_samples;
mod logic_ui;
mod luau_brief;
mod luau_check;
mod luau_help;
mod luau_text;
mod luau_tree;
mod menu;
mod model_look;
mod model_params;
mod model_states;
mod node_canvas;
mod notes;
mod novel_template;
mod project_check;
pub(crate) mod scenario;
mod select;

/// Клавиши с Ctrl или Alt и особые (Delete, Esc, Enter, F1…) — в журнал действий.
fn note_keys(input: &egui::RawInput) {
    use egui::Key;
    for e in &input.events {
        if let egui::Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } = e
            && (modifiers.command
                || modifiers.ctrl
                || modifiers.alt
                || matches!(
                    key,
                    Key::Delete
                        | Key::Escape
                        | Key::Enter
                        | Key::F1
                        | Key::F2
                        | Key::F3
                        | Key::F4
                        | Key::F5
                        | Key::F6
                        | Key::F7
                        | Key::F8
                        | Key::F9
                        | Key::F10
                        | Key::F11
                        | Key::F12
                ))
        {
            let mut name = String::new();
            if modifiers.command || modifiers.ctrl {
                name.push_str("Ctrl+");
            }
            if modifiers.alt {
                name.push_str("Alt+");
            }
            if modifiers.shift {
                name.push_str("Shift+");
            }
            name.push_str(key.name());
            journal::note(format!("клавиша {name}"));
        }
    }
}

#[cfg(test)]
mod monkey;
#[cfg(test)]
mod mouse_build;
mod outline;
mod overlay;
mod part_fold;
mod parts;
pub(crate) mod project;
mod project_files;
mod refs;
mod ron_edit;
mod shape_edit;
mod shapes;
mod socket_edit;
mod space_edit;
mod space_fx;
mod space_modules;
mod space_sound;
mod space_stains;
mod space_windows;
mod speech_ui;
mod story_play;
mod story_refs;
mod story_ui;
mod theme;
mod thumbs;
mod tool;
mod ui;
mod ui_screens;
mod versions;
mod viewport;
mod widgets;
mod world_screens;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reyvec_gpu::{DemoScene, FrameStatus, GpuOptions, UiFrame};
use reyvec_vector::{Camera2D, Point, Vec2};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use doc::SceneDoc;
use engine::EditorEngine;
use history::Steps;
use reyvec_app::for_editor::clock;
use reyvec_app::for_editor::{Controls, Input, controls_path};
use reyvec_app::for_editor::{input_of, to_screen};
use reyvec_app::{AppError, RunSummary};
use ui::{Action, EditorUi, Info, PlayState};

/// Как часто пересчитывать счётчик кадров.
const STATS_INTERVAL: Duration = Duration::from_millis(500);
/// Покой: ничего не меняется (правка, руки не трогают мышь и клавиши, нет анимаций), и
/// кадр рисуется раз в этот срок, а не 144 раза в секунду. Раньше «Мир» держал видеокарту
/// занятой целиком: сцена перерисовывалась каждый кадр, хотя кадр тот же.
const IDLE_STEP: Duration = Duration::from_millis(250);
/// Столько после последнего касания мыши или клавиш кадры ещё идут подряд.
const AWAKE_AFTER_INPUT: Duration = Duration::from_millis(1500);

/// Что держит кадры подряд. Всё прочее ждёт касания или шага покоя [`IDLE_STEP`].
#[derive(Clone, Copy, Debug, Default)]
struct Awake {
    /// Игра или симуляция идут.
    playing: bool,
    /// Сценарий водит редактор: ему нужны кадры подряд.
    scenario: bool,
    /// Экран игры на холсте живёт сам (живой фон, эффекты букв).
    live_screen: bool,
    /// egui просит кадр раньше шага покоя (анимация, подсказка, мигающий курсор).
    egui_soon: bool,
    /// С последнего касания прошло меньше [`AWAKE_AFTER_INPUT`].
    touched: bool,
    /// Первые кадры: окно раскладывается, камера встаёт.
    starting: bool,
    /// Уровень 3D читается в фоне: плашка с ходом загрузки и приём уровня.
    loading: bool,
}

impl Awake {
    fn keeps_drawing(self) -> bool {
        let Awake {
            playing,
            scenario,
            live_screen,
            egui_soon,
            touched,
            starting,
            loading,
        } = self;
        playing || scenario || live_screen || egui_soon || touched || starting || loading
    }
}
/// Сколько висит надпись о переходе на другой уровень в «Симуляции».
const TRAVEL_NOTE: Duration = Duration::from_secs(4);
/// Во сколько раз приближает один щелчок колеса мыши.
const ZOOM_STEP: f64 = 1.2;
/// Сторона кадра сцены, пока её закрывает проводник «Ассетов», пикселей.
const HIDDEN_SCENE_PX: u32 = 64;
/// Фон вместо невидимого уровня (его всё равно закрывают панели).
const HIDDEN_BACKDROP: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Пока тянут ручку, сцена в движке пересобирается не чаще этого.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(60);

/// Пауза между показами правки уровня 3D, которую тянут, по цене одной правки `cost`:
/// дешёвая — каждый кадр, дорогая — реже, но не реже [`PREVIEW_INTERVAL`].
fn preview_interval(cost: Duration) -> Duration {
    (cost * 2).min(PREVIEW_INTERVAL)
}
/// Сколько шагов правки модели помнит отмена.
const SHAPE_STEPS: usize = 200;
/// Как часто перечитывать список уровней проекта (их могли создать в проводнике).
const LEVELS_EVERY: Duration = Duration::from_secs(3);

/// Настройки запуска редактора.
#[derive(Clone, Debug)]
pub struct EditorConfig {
    /// Заголовок окна (виден на панели задач).
    pub title: String,
    /// Видеокарта и валидация.
    pub gpu: GpuOptions,
    /// Вертикальная синхронизация.
    pub vsync: bool,
    /// Окно без рамки системы (по умолчанию). `false` — обычная рамка Windows, запасной
    /// путь, если без рамки что-то не так.
    pub frameless: bool,
    /// Файл сцены, который открыть.
    pub scene_file: Option<PathBuf>,
    /// Модель, которую сразу открыть во «Формах» (`--shape`).
    pub shape: Option<PathBuf>,
    /// Сразу открыть «Ассеты» с проводником (`--assets`, для проверок).
    pub assets: bool,
    /// По очереди открывать все вкладки, по 0,5 с (`--tour`, для проверок).
    pub tour: bool,
    /// Папка проекта (в ней `assets` и `scenes`), для вкладки «Ассеты».
    pub project: Option<PathBuf>,
    /// Закрыть окно через столько секунд (для автопроверок).
    pub max_seconds: Option<f64>,
    /// Закрыть окно после стольких кадров (для автопроверок).
    pub max_frames: Option<u64>,
    /// Показать окно «Проекты» сразу после запуска (П.1).
    pub start_screen: bool,
    /// Сохранить снимок окна в этот файл и закрыть окно (для проверки в CI).
    pub snapshot: Option<PathBuf>,
    /// Через сколько секунд после открытия делать снимок.
    pub snapshot_after: f64,
    /// Выполнить сценарий (`scenario.rs`) и закрыться: файл и папка итогов.
    pub scenario: Option<(PathBuf, PathBuf)>,
    /// Ровный шаг 60 (Бп.4, `--fast`): «Симуляция» и сценарий идут по кадрам, а не по
    /// часам, — так быстро, как рисует видеокарта, и одинаково на любом компьютере.
    pub fast: bool,
}

/// Чем закончилась работа редактора.
pub struct EditorExit {
    pub summary: RunSummary,
    /// Открыть этот проект: редактор перезапускается на его папке (П.1).
    pub reopen: Option<PathBuf>,
    /// Сценарий выполнен до конца без ошибок (`None` — сценария не было).
    pub scenario_ok: Option<bool>,
}

/// Открывает редактор и работает, пока его не закроют.
pub fn run_editor(config: EditorConfig) -> Result<EditorExit, AppError> {
    if config.fast && clock::set_fixed(60) {
        tracing::info!("Ровный шаг: 60 кадров в секунду игры, сколько бы кадр ни рисовался");
    }
    let scenario = config
        .scenario
        .as_ref()
        .map(|(file, out)| scenario::Runner::open(file, out))
        .transpose()
        .map_err(AppError::Window)?;
    let event_loop = EventLoop::new().map_err(|e| AppError::Window(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let scene_text = config
        .scene_file
        .as_ref()
        .and_then(|p| match std::fs::read_to_string(p) {
            Ok(t) => Some(t),
            Err(e) => {
                tracing::error!("Не прочитать файл сцены «{}»: {e}", p.display());
                None
            }
        });
    let doc = scene_text.map(|t| SceneDoc::new(config.scene_file.clone(), t));
    let restore = config
        .scene_file
        .as_ref()
        .zip(doc.as_ref())
        .and_then(|(p, d)| files::pending_autosave(p, d.text()));
    if restore.is_some() {
        tracing::warn!(
            "Есть автосохранение с несохранёнными правками: «Файл → Восстановить автосохранение»"
        );
    }
    let scenes = levels_dir(&config)
        .map(|d| files::list_levels(&d))
        .unwrap_or_default();
    // Старые файлы редактора — в нынешнюю версию, до того как вкладки их прочтут (К.5а).
    let upgraded = config
        .project
        .as_deref()
        .map(versions::upgrade_project)
        .unwrap_or_default();
    let mut ui = EditorUi::new(config.project.as_deref());
    // Копия проекта раз в день — в своём потоке; не в автопроверках (К.5б).
    let automated = config.snapshot.is_some()
        || config.max_frames.is_some()
        || config.max_seconds.is_some()
        || config.scenario.is_some()
        || config.tour;
    if let Some(project) = config.project.clone().filter(|_| !automated) {
        ui.backup_done = Some(backup::daily_in_background(project));
    }
    for (bad, text) in &upgraded {
        if *bad {
            tracing::warn!("{text}");
        } else {
            tracing::info!("{text}");
        }
    }
    ui.push_log(
        upgraded
            .into_iter()
            .map(|(bad, text)| (if bad { theme::BAD } else { theme::TEXT_DIM }, text)),
    );
    // Упал в прошлый раз — показать отчёт окном (журнал, `journal.rs`).
    ui.last_crash = journal::take_last_crash();
    if config.start_screen {
        ui.open_projects(true);
    }
    let mut editor = Editor {
        reopen: None,
        ui,
        config,
        window: None,
        engine: None,
        egui_ctx: egui::Context::default(),
        egui_state: None,
        play: PlayState::Edit,
        doc,
        engine_stale: false,
        clipboard: None,
        hidden: HashSet::new(),
        ejected: false,
        travel_note: None,
        simulating: false,
        time_scale: 1.0,
        watcher: None,
        level_conflict: None,
        controls: Controls::load(&controls_path()),
        own_actions: std::sync::Arc::default(),
        start: Instant::now(),
        game_start: clock::now(),
        anim: AnimClock::default(),
        frames: 0,
        stats_at: Instant::now(),
        last_input: Instant::now(),
        last_frame: Instant::now(),
        awake: true,
        automated,
        stats_frames: 0,
        fps: 0.0,
        frame_ms: 0.0,
        gpu_ms: None,
        gpu_avg: reyvec_gpu::GpuTimingAverage::default(),
        gpu_passes: Vec::new(),
        scene_post_aa: None,
        adapter: String::new(),
        error: None,
        closing: false,
        closed_at: None,
        minimized: false,
        centered: false,
        cursor: None,
        endless: false,
        game_ui_shown: false,
        world_screens: world_screens::WorldScreens::default(),
        endless_cursor: endless::EndlessCursor::default(),
        broke: false,
        snapshot_requested: false,
        scenario,
        level_loading: None,
        scenes,
        restore,
        autosave_at: Instant::now(),
        autosaved: String::new(),
        shape: None,
        parked: None,
        shapes_side: false,
        levels_at: Instant::now(),
        shape_steps: Steps::new(SHAPE_STEPS),
        shape_label: None,
        clay_stroke: None,
        clay_written: Instant::now(),
        shape_drag: None,
        shape_pending: None,
        shape_written: Instant::now(),
        shape_cost: Duration::ZERO,
        hero3: None,
        bots: None,
    };
    event_loop
        .run_app(&mut editor)
        .map_err(|e| AppError::Window(e.to_string()))?;
    if let Some(e) = editor.error.take() {
        return Err(e);
    }
    // Закрыли раньше конца (вышло время) — сценарий не удался.
    let scenario_ok = (editor.scenario.as_ref()).map(|s| s.finished() == Some(true));
    let end = editor.closed_at.unwrap_or_else(Instant::now);
    let seconds = end.duration_since(editor.start).as_secs_f64();
    Ok(EditorExit {
        summary: RunSummary {
            frames: editor.frames,
            adapter: editor.adapter.clone(),
            average_fps: if seconds > 0.0 {
                editor.frames as f64 / seconds
            } else {
                0.0
            },
            gpu: None,
            pace: None,
            scenario: None,
        },
        reopen: editor.reopen.take(),
        scenario_ok,
    })
}

/// Модель или уровень 3D, отложенные, пока открыта другая вкладка: с их историей правок.
struct ShapeSlot {
    view: shapes::ShapeView,
    steps: Steps<clay_edit::ShapeStep>,
}

/// Папка уровней проекта: `scenes` проекта, иначе папка открытой сцены.
fn levels_dir(config: &EditorConfig) -> Option<PathBuf> {
    config
        .project
        .as_ref()
        .map(|p| p.join("scenes"))
        .filter(|d| d.is_dir())
        .or_else(|| {
            config
                .scene_file
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
        })
}

struct Editor {
    config: EditorConfig,
    /// Проект, который открыть после закрытия (перезапуском).
    reopen: Option<PathBuf>,
    ui: EditorUi,
    /// Движок: всё, что редактор берёт у графики и игры, идёт через эту дверь (Д.2а).
    engine: Option<EditorEngine>,
    window: Option<Arc<Window>>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    play: PlayState,
    /// Открытая сцена: текст с правками, разбор, отмена. «Стоп» начинает сцену с него.
    doc: Option<SceneDoc>,
    /// Текст сцены поменялся, а движок его ещё не получил (правку тянут мышью).
    engine_stale: bool,
    /// Предмет, скопированный в редакторе (текст из файла сцены).
    clipboard: Option<String>,
    /// Скрытые в редакторе предметы: движку они не отдаются, в файле остаются.
    hidden: HashSet<Vec<usize>>,
    /// Камера отцеплена от героя во время игры (F8).
    ejected: bool,
    /// Симуляция: игра идёт, но герой не слушает клавиш, камера свободна.
    simulating: bool,
    /// Надпись «здесь переход на уровень …» в «Симуляции» (Пр.6) и когда она появилась.
    travel_note: Option<(String, Instant)>,
    /// Скорость игры (замедление).
    time_scale: f64,
    watcher: Option<reyvec_scene::SceneWatcher>,
    /// Файл уровня поменяли в другом месте при несохранённых правках (К.1б): текст с
    /// диска ждёт выбора на плашке, Ctrl+S уровень не пишет.
    level_conflict: Option<(PathBuf, String)>,
    /// Клавиши героя из настроек игрока (`controls.ron`), как в песочнице.
    controls: Controls,
    /// Свои действия игры открытой сцены, которым уже назначены клавиши (9.13в, Л.6).
    own_actions: std::sync::Arc<Vec<reyvec_scene::GameActionDesc>>,
    start: Instant,
    /// Начало по часам игры (Бп.4): от него сценарий считает свои секунды.
    game_start: Instant,
    /// Время анимации сцены: идёт только в игре и симуляции.
    anim: AnimClock,
    frames: u64,
    stats_at: Instant,
    /// Последнее касание мыши или клавиш (покой, [`IDLE_STEP`]).
    last_input: Instant,
    /// Начало последнего кадра (шаг покоя считается от него).
    last_frame: Instant,
    /// Кадры идут подряд; `false` — покой, кадр раз в [`IDLE_STEP`].
    awake: bool,
    /// Снимок, сценарий, обход вкладок, предел кадров: покоя нет.
    automated: bool,
    stats_frames: u32,
    fps: f64,
    frame_ms: f64,
    gpu_ms: Option<f64>,
    /// Замеры видеокарты за секунду и самые долгие проходы (весь кадр первым).
    gpu_avg: reyvec_gpu::GpuTimingAverage,
    gpu_passes: Vec<(&'static str, f64)>,
    /// Сглаживание по картинке у сцены до открытия «Форм» (на подставке оно включается,
    /// после закрытия возвращается как было).
    scene_post_aa: Option<bool>,
    adapter: String,
    error: Option<AppError>,
    closing: bool,
    closed_at: Option<Instant>,
    minimized: bool,
    /// Камеру уже поставили серединой сцены в середину свободного места.
    centered: bool,
    cursor: Option<PhysicalPosition<f64>>,
    /// Тянут число или камеру без края экрана (по прошлому кадру интерфейса).
    endless: bool,
    /// В прошлом кадре движок рисовал экран интерфейса игры («Интерфейс», И.5а).
    game_ui_shown: bool,
    /// Экраны в мире открытого уровня (монитор, табло): рисуются, как в игре.
    world_screens: world_screens::WorldScreens,
    endless_cursor: endless::EndlessCursor,
    snapshot_requested: bool,
    /// Сценарий, который редактор выполняет сам (`--scenario`).
    scenario: Option<scenario::Runner>,
    /// Уровень 3D читается в фоне ([`shapes::ShapeView::start_scene_load`]).
    level_loading: Option<LevelLoad>,
    /// Проверочная ошибка (`REYVEC_EDITOR_BREAK`) уже была.
    broke: bool,
    /// Уровни проекта (меню «Файл → Открыть уровень»).
    scenes: Vec<files::Level>,
    /// Когда последний раз перечитывали список уровней.
    levels_at: Instant,
    /// Автосохранение с правками, которых нет в файле (можно восстановить).
    restore: Option<String>,
    /// Когда последний раз проверяли, не пора ли автосохранить.
    autosave_at: Instant,
    /// Что записано в автосохранение последним.
    autosaved: String,
    /// Что показано в 3D сейчас: модель во «Формах» (М.2, на подставке) или
    /// уровень 3D в «Мире» (Р.12) — смотря какая сторона открыта, см. `shapes_side`.
    shape: Option<shapes::ShapeView>,
    /// Модель или уровень 3D другой стороны: в «Формах» здесь ждёт уровень «Мира»,
    /// в «Мире» — модель «Форм». Переключили вкладку — они меняются местами.
    parked: Option<ShapeSlot>,
    /// `shape` — модель «Форм» (иначе — уровень 3D «Мира»).
    shapes_side: bool,
    /// История правок модели (М.3, К.3б): тексты файла или глина до правки, с подписью.
    shape_steps: Steps<clay_edit::ShapeStep>,
    /// Подпись следующего шага модели, если правку назвали заранее («деталь в глину»).
    shape_label: Option<String>,
    /// Проход кистью по глине, который ещё тянут (М.9б).
    clay_stroke: Option<clay_edit::Stroke>,
    clay_written: Instant,
    /// Текст модели до правки, которую ещё тянут мышью.
    shape_drag: Option<String>,
    /// Правка модели, которую ещё не записали (пишется не чаще [`PREVIEW_INTERVAL`]).
    shape_pending: Option<String>,
    shape_written: Instant,
    /// Сколько стоила последняя правка уровня 3D (разбор и передача движку): по ней
    /// [`Self::shape_interval`] решает, как часто показывать правку, пока её тянут.
    shape_cost: Duration,
    /// «Тест» уровня 3D с героем (Жн.27): клавиши и мышь ведут героя, а не камеру.
    hero3: Option<Hero3Play>,
    /// «Бот» (Жн.20): забеги идут в фоне, сюда придёт отчёт.
    bots: Option<std::sync::mpsc::Receiver<String>>,
}

impl Editor {
    /// «Бот» (Жн.20): 50 забегов бота по открытому уровню 2D (с несохранёнными правками)
    /// в фоне, на всех ядрах; отчёт придёт в «Консоль».
    fn run_bots(&mut self) {
        if self.shape.is_some() {
            tracing::info!("Бот ходит только по уровням 2D");
            return;
        }
        if self.bots.is_some() {
            tracing::info!("Бот ещё проходит уровень, подожди отчёта");
            return;
        }
        let Some(file) = self.doc.as_ref().and_then(|d| d.file()).cloned() else {
            tracing::warn!("Бот: уровень не читается");
            return;
        };
        if !file.nodes.iter().any(|n| n.player.is_some()) {
            tracing::info!("Бот: в уровне нет героя");
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.bots = Some(rx);
        tracing::info!("Бот проходит уровень {BOT_RUNS} раз…");
        std::thread::spawn(move || {
            let started = Instant::now();
            let text = match reyvec_scene::bots::many(&file, "уровень", BOT_RUNS, 180.0) {
                Ok(runs) => format!(
                    "{} Посчитано за {:.1} с.",
                    reyvec_scene::bots::report(&runs),
                    started.elapsed().as_secs_f64()
                ),
                Err(e) => format!("забег не удался: {e}"),
            };
            let _ = tx.send(text);
        });
    }
}

/// Сколько забегов делает «Бот» (Жн.20).
const BOT_RUNS: u64 = 50;

/// Ввод героя 3D за кадр в «Тесте» уровня (Жн.27): окно сцены шлёт полёт и поворот,
/// здесь они копятся до кадра.
#[derive(Clone, Copy, Debug)]
struct Hero3Play {
    dir: [f32; 3],
    look: [f32; 2],
    zoom: f32,
    last: Instant,
}

impl Hero3Play {
    fn new() -> Self {
        Self {
            dir: [0.0; 3],
            look: [0.0; 2],
            zoom: 1.0,
            last: Instant::now(),
        }
    }

    /// Ввод за кадр (поворот и клавиши обнуляются: окно шлёт их каждый кадр заново).
    fn take(&mut self) -> (reyvec_sdf::FlyInput, f32) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.1);
        self.last = now;
        let [x, y, z] = self.dir;
        let input = reyvec_sdf::FlyInput {
            forward: z.clamp(-1.0, 1.0),
            right: x.clamp(-1.0, 1.0),
            up: y.clamp(-1.0, 1.0),
            fast: x.abs().max(y.abs()).max(z.abs()) > 1.5,
            look: self.look,
            speed: 3.0,
        };
        self.dir = [0.0; 3];
        self.look = [0.0; 2];
        (input, dt)
    }
}

impl Editor {
    fn close(&mut self, event_loop: &ActiveEventLoop) {
        if !self.closing {
            self.closed_at = Some(Instant::now());
        }
        self.closing = true;
        event_loop.exit();
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: AppError) {
        self.error = Some(error);
        self.close(event_loop);
    }

    /// Отдаёт движку текст сцены из документа: предметы на местах из него. `now: false`
    /// — правку ещё тянут: движок получит её, как только разберёт прошлую (новая правка,
    /// отданная раньше, отменила бы прошлую, и кадр не увидел бы ни одной).
    fn send_scene(&mut self, now: bool) {
        self.engine_stale = true;
        let (Some(r), Some(doc)) = (self.engine.as_mut(), &self.doc) else {
            return;
        };
        if !now && r.scene_loading() {
            return;
        }
        let camera = r.camera();
        r.switch_scene_file(&engine_text(doc.text(), &self.hidden));
        r.set_camera(camera);
        self.engine_stale = false;
        self.ui.scene_changed(doc.file());
    }

    /// Правка, отмена или повтор поменяли текст сцены.
    fn doc_changed(&mut self, now: bool) {
        if let Some(doc) = &self.doc {
            self.ui.scene_changed(doc.file());
        }
        self.send_scene(now);
    }

    /// Открыть модель формы на подставке (М.2) в «Формах» или уровень 3D во «Мире»
    /// (Р.12): уровень заменяет прежний уровень «Мира».
    fn open_shape(&mut self, path: PathBuf) {
        if self.play != PlayState::Edit {
            tracing::warn!("Во время игры модель не открыть: сначала «Стоп»");
            return;
        }
        // Уровень 2D или 3D из «Ассетов» открывается во «Мире», а не как модель.
        if files::level_kind(&path).is_some() {
            return self.open_level(path, false);
        }
        let shape = match shapes::ShapeView::open(path) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("{e}");
                return;
            }
        };
        self.ui.open_workspace(layout::SHAPES_WORKSPACE);
        self.sync_side();
        self.put_shape(shape);
    }

    /// Модель или уровень 3D — в окно сцены вместо того, что там было на этой стороне.
    fn put_shape(&mut self, shape: shapes::ShapeView) {
        self.flush_shape();
        self.shape = None;
        self.shape_steps.clear();
        if self.show_shape(shape) {
            let s = self.shape.as_ref().map(|s| (s.scene, s.name.clone()));
            if let Some((scene, name)) = s {
                if scene {
                    tracing::info!("Мир: уровень 3D {name}");
                } else {
                    tracing::info!("Формы: модель {name}");
                }
            }
        }
    }

    /// Показать модель или уровень 3D: движок рисует сцену «3D».
    fn show_shape(&mut self, mut shape: shapes::ShapeView) -> bool {
        let Some(r) = self.engine.as_mut() else {
            return false;
        };
        // Вернулись с другой вкладки — из текста в памяти (у уровня там несохранённые
        // правки), впервые — из файла.
        // Уровень 3D с сотнями моделей читается секунды: в своём потоке, окно рисует
        // дальше с плашкой «Загружаю уровень». Снимки и прогоны по числу кадров ждут
        // уровень сразу.
        let background =
            shape.scene && self.config.snapshot.is_none() && self.config.max_frames.is_none();
        self.level_loading = None;
        if background {
            if let Some(rx) = shape.start_scene_load(shape.text.is_empty()) {
                self.level_loading = Some(LevelLoad {
                    rx,
                    path: shape.path.clone(),
                    since: Instant::now(),
                    frames: 0,
                });
            }
            r.set_scene(DemoScene::Space);
            r.set_space_camera(shape.camera());
            if self.scene_post_aa.is_none() {
                self.scene_post_aa = Some(r.post_aa());
                r.set_post_aa(true);
            }
            self.shape = Some(shape);
            return true;
        }
        let scene = if shape.text.is_empty() {
            shape.load()
        } else {
            shape.rebuild()
        };
        match scene {
            // Уровень 3D с сотнями моделей читается секунды: в фоне, окно рисует дальше
            // с плашкой «Загружаю уровень». Снимки без окна ждут уровень сразу.
            Some(text) => r.set_space_file_in(&text, Some(shape.root.clone())),
            None => tracing::warn!(
                "Модель {} не прочиталась: {}",
                shape.name,
                shape.error.as_deref().unwrap_or("")
            ),
        }
        r.set_scene(DemoScene::Space);
        r.set_space_camera(shape.camera());
        // Края лучами — самый дорогой проход на подставке: сглаживаем по картинке.
        if self.scene_post_aa.is_none() {
            self.scene_post_aa = Some(r.post_aa());
            r.set_post_aa(true);
        }
        self.shape = Some(shape);
        true
    }

    /// Уровень 3D из потока прочитан: модели — для выбора мышью, камера — по размеру,
    /// разобранная сцена — движку.
    fn poll_level_load(&mut self) {
        let Some(l) = &self.level_loading else {
            return;
        };
        let load = match l.rx.try_recv() {
            Ok(load) => load,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                tracing::warn!("Поток чтения уровня 3D упал");
                self.level_loading = None;
                return;
            }
        };
        let Some(l) = self.level_loading.take() else {
            return;
        };
        let (Some(shape), Some(r)) = (
            self.shape.as_mut().filter(|s| s.path == l.path),
            self.engine.as_mut(),
        ) else {
            return;
        };
        match shape.finish_scene_load(load) {
            Some((_text, parsed)) => {
                r.set_space_parsed(Some(shape.root.clone()), parsed);
                r.set_space_camera(shape.camera());
                tracing::info!(
                    "Уровень 3D загружен за {:.1} с, окно нарисовало за это время {} кадров",
                    l.since.elapsed().as_secs_f32(),
                    l.frames
                );
            }
            None => match shape.error.as_deref() {
                Some(e) => tracing::warn!("Уровень {} не прочитался: {e}", shape.name),
                None => {
                    tracing::info!("Уровень 3D поменяли, пока он читался: прочитанное не нужно")
                }
            },
        }
    }

    /// Снова сцена 2D (модели или уровня 3D на этой стороне нет).
    fn show_scene_2d(&mut self) {
        if let Some(r) = self.engine.as_mut() {
            r.set_scene(DemoScene::File);
            if let Some(on) = self.scene_post_aa.take() {
                r.set_post_aa(on);
            }
        }
    }

    /// Дописать недописанную правку модели (кисть, перетаскивание) в её файл.
    fn flush_shape(&mut self) {
        self.clay_end();
        if let Some(t) = self.shape_pending.take() {
            self.write_shape(&t);
        }
        self.shape_drag = None;
        self.clay_stroke = None;
    }

    /// Вкладку переключили между «Формами» и остальными: модель «Форм» и уровень 3D
    /// «Мира» меняются местами. Во время игры ничего не меняется (играют в «Мире»).
    fn sync_side(&mut self) {
        let shapes = self.ui.in_shapes();
        if shapes == self.shapes_side || self.play != PlayState::Edit {
            return;
        }
        self.flush_shape();
        let current = self.shape.take().map(|view| ShapeSlot {
            view,
            steps: std::mem::replace(&mut self.shape_steps, Steps::new(SHAPE_STEPS)),
        });
        let had = current.is_some();
        let next = std::mem::replace(&mut self.parked, current);
        self.shapes_side = shapes;
        match next {
            Some(slot) => {
                self.shape_steps = slot.steps;
                self.show_shape(slot.view);
            }
            None if had => self.show_scene_2d(),
            None => {}
        }
    }

    /// Уровень 3D «Мира» (открыт сейчас или отложен, пока открыты «Формы»).
    fn level_3d(&self) -> Option<&shapes::ShapeView> {
        if self.shapes_side {
            self.parked.as_ref().map(|s| &s.view)
        } else {
            self.shape.as_ref()
        }
    }

    /// В уровне 3D «Мира» есть несохранённые правки.
    fn level_dirty(&self) -> bool {
        self.level_3d().is_some_and(shapes::ShapeView::dirty)
    }

    /// Несохранённое «Мира» строками для окна «Сохранить правки?» (К.1в).
    fn unsaved_world(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.doc.as_ref().is_some_and(SceneDoc::dirty) {
            out.push(format!("сцена «{}»", self.scene_name()));
        }
        if let Some(level) = self.level_3d().filter(|l| l.dirty()) {
            out.push(format!("уровень 3D «{}»", level.name));
        }
        out
    }

    /// Сохранить всё во всех вкладках (Ctrl+Shift+S и «Сохранить» при закрытии, К.1в).
    /// Ответ — что не записалось.
    fn save_all(&mut self) -> Vec<String> {
        let mut failed = self.ui.save_tabs();
        if let Some(doc) = self.doc.as_mut().filter(|d| d.dirty()) {
            if self.level_conflict.is_some() {
                failed.push("сцену поменяли в другом месте — выбери на плашке над сценой".into());
            } else if let Err(e) = doc.save() {
                failed.push(format!("сцена не сохранена: {e}"));
            } else if let Some(p) = &self.config.scene_file {
                files::drop_autosave(p);
                self.restore = None;
            }
        }
        if !self.save_level() {
            failed.push("уровень 3D не сохранён".into());
        }
        failed
    }

    /// «Играть» (Пр.6): сохранить всё и запустить игру проекта отдельным окном — с меню
    /// или сразу с открытой сцены.
    fn play_game(&mut self, from_scene: bool) {
        let say = |ui: &mut ui::EditorUi, ok: bool, text: String| {
            ui.push_log([(if ok { theme::GOOD } else { theme::BAD }, text)]);
            ui.show_console();
        };
        let Some(project) = self.config.project.clone() else {
            return say(
                &mut self.ui,
                false,
                "Игра не запущена: проект не открыт".into(),
            );
        };
        let failed = self.save_all();
        if !failed.is_empty() {
            let text = format!("Игра не запущена: не всё сохранено — {}", failed.join("; "));
            return say(&mut self.ui, false, text);
        }
        let open = if !from_scene {
            None
        } else if let Some(level) = self.level_3d() {
            Some(launch::Open::Volume(level.path.clone()))
        } else if let Some(path) = self.config.scene_file.clone() {
            Some(launch::Open::Sheet(path))
        } else {
            return say(
                &mut self.ui,
                false,
                "Игра не запущена: сцена не открыта".into(),
            );
        };
        // Сценарий за окном игры не уследит: оно осталось бы открытым после него.
        if self.scenario.is_some() {
            return say(
                &mut self.ui,
                false,
                "Игра не запущена: в сценарии редактора отдельное окно не открывается".into(),
            );
        }
        match launch::start(&project, open.as_ref()) {
            Ok(text) => {
                tracing::info!("{text}");
                say(&mut self.ui, true, text);
            }
            Err(text) => say(&mut self.ui, false, text),
        }
    }

    /// Сохранить уровень 3D «Мира» (Ctrl+S, Р.13). `false` — не записался.
    fn save_level(&mut self) -> bool {
        let level = if self.shapes_side {
            self.parked.as_mut().map(|s| &mut s.view)
        } else {
            self.shape.as_mut()
        };
        let Some(level) = level.filter(|l| l.dirty()) else {
            return true;
        };
        if self.level_conflict.is_some() {
            tracing::warn!("Уровень не сохранён: его поменяли в другом месте — выбери на плашке");
            return false;
        }
        match level.save() {
            Ok(()) => {
                files::drop_autosave(&level.path);
                tracing::info!("Уровень сохранён: {}", level.name);
                self.restore = None;
                true
            }
            Err(e) => {
                tracing::warn!("Уровень {} не сохранён: {e}", level.name);
                false
            }
        }
    }

    /// Открыть уровень (сцену 2D или 3D) во «Мире» вместо прежнего (Р.12). Несохранённые
    /// правки сцены 2D — сначала вопрос, `force` — уже спросили.
    fn open_level(&mut self, path: PathBuf, force: bool) {
        if self.play != PlayState::Edit {
            tracing::warn!("Во время игры другой уровень не открыть: сначала «Стоп»");
            return;
        }
        if !force && (self.doc.as_ref().is_some_and(SceneDoc::dirty) || self.level_dirty()) {
            self.ui.ask_open(path);
            return;
        }
        let Some(three_d) = files::level_kind(&path) else {
            tracing::warn!("«{}» — не уровень (не сцена 2D или 3D)", path.display());
            return;
        };
        self.ui.open_workspace("Мир");
        self.sync_side();
        if three_d {
            let shape = match shapes::ShapeView::open(path.clone()) {
                Ok(s) => s,
                Err(e) => return tracing::warn!("{e}"),
            };
            self.put_shape(shape);
            let text = self
                .shape
                .as_ref()
                .map(|s| s.text.clone())
                .unwrap_or_default();
            self.restore = files::pending_autosave(&path, &text);
            self.autosaved.clear();
            if self.restore.is_some() {
                tracing::warn!(
                    "Есть автосохранение с несохранёнными правками: «Файл → Восстановить автосохранение»"
                );
            }
        } else {
            if !self.open_scene(path.clone()) {
                return;
            }
            if self.shape.is_some() {
                // Прежний уровень 3D уступает место сцене 2D.
                self.flush_shape();
                self.shape = None;
                self.shape_steps.clear();
                self.show_scene_2d();
            }
        }
        self.remember_level(&path);
        self.refresh_levels();
    }

    /// Запомнить уровень: в следующий раз проект откроется на нём.
    fn remember_level(&self, path: &Path) {
        let Some(project) = &self.config.project else {
            return;
        };
        // Сценарий работает на временной копии: в списке проектов ей не место.
        if self.scenario.is_some() {
            return;
        }
        let at = project::recent_path();
        let mut recent = project::Recent::load(&at);
        recent.set_level(project, path);
        recent.save(&at);
    }

    fn refresh_levels(&mut self) {
        self.scenes = levels_dir(&self.config)
            .map(|d| files::list_levels(&d))
            .unwrap_or_default();
        self.levels_at = Instant::now();
    }

    /// Правки сцены 2D выбросить: документ снова как файл на диске.
    fn revert_doc(&mut self) {
        let Some(path) = self.config.scene_file.clone() else {
            return;
        };
        if let Ok(text) = std::fs::read_to_string(&path) {
            self.doc = Some(SceneDoc::new(Some(path), text));
            self.hidden.clear();
            self.ui.structure_changed();
            self.ui.select(None);
            self.doc_changed(true);
        }
    }

    /// Подпись шага истории модели: названная заранее или «правка модели «Стеллаж»».
    fn shape_step_label(&mut self, before: &str, after: &str) -> String {
        if let Some(l) = self.shape_label.take() {
            return l;
        }
        // Ур.14: подпись по разнице — что именно сделали.
        if let Some(l) = shape_edit::describe(before, after) {
            return l;
        }
        {
            let Some(shape) = self.shape.as_ref() else {
                return "правка модели".into();
            };
            let what = if shape.scene {
                "уровня"
            } else {
                "модели"
            };
            let name = shape.name.rsplit('/').next().unwrap_or_default();
            if name.is_empty() {
                format!("правка {what}")
            } else {
                format!("правка {what} «{name}»")
            }
        }
    }

    /// Правка модели из инспектора «Форм», её отмена и повтор (М.3). Правка сразу
    /// пишется в файл модели: подставка показывает её, блокнот видит её.
    fn shape_action(&mut self, action: Action) {
        let Some(shape) = self.shape.as_ref() else {
            return;
        };
        // Во время просмотра уровень не правится (как сцена 2D во время игры).
        if self.play != PlayState::Edit {
            return;
        }
        let current = shape.text.clone();
        let next = match action {
            Action::ShapeText {
                text,
                commit: false,
            } => {
                if self.shape_drag.is_none() {
                    self.shape_drag = Some(current);
                }
                self.shape_pending = Some(text);
                if self.shape_written.elapsed() < self.shape_interval() {
                    return;
                }
                self.shape_pending.take()
            }
            Action::ShapeText { text, commit: true } => {
                let before = self.shape_drag.take().unwrap_or(current);
                let label = self.shape_step_label(&before, &text);
                self.shape_steps
                    .push(label, clay_edit::ShapeStep::Text(before));
                self.shape_pending = None;
                Some(text)
            }
            Action::EndEdit => match self.shape_drag.take() {
                Some(before) => {
                    let after = self
                        .shape_pending
                        .clone()
                        .unwrap_or_else(|| current.clone());
                    let label = self.shape_step_label(&before, &after);
                    self.shape_steps
                        .push(label, clay_edit::ShapeStep::Text(before));
                    self.shape_pending.take()
                }
                None => None,
            },
            Action::CancelEdit => {
                self.shape_pending = None;
                self.shape_drag.take()
            }
            Action::Undo => {
                let Some((label, before)) = self.shape_steps.take_undo() else {
                    return;
                };
                let back = self.shape_step(before, current);
                self.shape_steps.put_redo(label, back);
                None
            }
            Action::Redo => {
                let Some((label, after)) = self.shape_steps.take_redo() else {
                    return;
                };
                let back = self.shape_step(after, current);
                self.shape_steps.put_undo(label, back);
                None
            }
            Action::ToClay { path, room } => {
                self.turn_to_clay(&path, room);
                None
            }
            Action::ClayGrow { file, room } => {
                self.clay_grow(&file, room);
                None
            }
            Action::ClayDab(dab) => {
                self.clay_dab(&dab);
                None
            }
            Action::ClayEnd => {
                self.clay_end();
                None
            }
            // Ур.10: мазок земли сразу на экране и в земле, по которой водит кисть.
            Action::TerrainDab(edit) => {
                if let Some(map) = self.shape.as_mut().and_then(|s| s.terrain.as_mut()) {
                    map.apply(&edit);
                    map.take_dirty();
                }
                if let Some(r) = self.engine.as_mut() {
                    r.space_edit_terrain(&edit);
                }
                None
            }
            Action::TerrainStroke { text, label } => {
                // Растительность (Ур.11) показывает мазок по ходу (`ShapeText` без
                // `commit`): шаг истории — от текста до мазка.
                let before = self.shape_drag.take().unwrap_or(current);
                self.shape_steps
                    .push(label, clay_edit::ShapeStep::Text(before));
                self.shape_pending = None;
                Some(text)
            }
            _ => None,
        };
        if let Some(text) = next {
            self.write_shape(&text);
        }
    }

    /// Записать текст модели в её файл и показать на подставке.
    fn write_shape(&mut self, text: &str) {
        let (Some(shape), Some(r)) = (self.shape.as_mut(), self.engine.as_mut()) else {
            return;
        };
        let started = Instant::now();
        self.shape_written = started;
        match shape.edit(text) {
            Some(scene) => match shape.take_parsed(&scene) {
                // Уровень 3D уже разобран редактором: движок не разбирает его второй раз.
                Some(parsed) => r.set_space_parsed(Some(shape.root.clone()), Ok(parsed)),
                None => r.set_space_file_in(&scene, Some(shape.root.clone())),
            },
            None => tracing::warn!(
                "Модель {}: {}",
                shape.name,
                shape.error.as_deref().unwrap_or("")
            ),
        }
        self.shape_cost = started.elapsed();
    }

    /// Как часто показывать правку модели или уровня 3D, пока её тянут мышью. Модель
    /// пишется в файл — не чаще [`PREVIEW_INTERVAL`]. Уровень 3D живёт в памяти: правка
    /// идёт каждый кадр, если обходится дёшево, и реже, только если сам разбор уровня
    /// дорог (тогда на правки уходит не больше трети времени).
    fn shape_interval(&self) -> Duration {
        match &self.shape {
            Some(s) if s.scene => preview_interval(self.shape_cost),
            _ => PREVIEW_INTERVAL,
        }
    }

    /// Модель на подставке: перечитать сохранённый файл, повернуть камеру.
    fn update_shape(&mut self) {
        if self.shape_written.elapsed() >= self.shape_interval()
            && let Some(t) = self.shape_pending.take()
        {
            self.write_shape(&t);
        }
        let (Some(shape), Some(r)) = (self.shape.as_mut(), self.engine.as_mut()) else {
            return;
        };
        if !self.shapes_side
            && self.level_conflict.is_none()
            && let Some(disk) = shape.changed_under_edits()
        {
            tracing::warn!(
                "Уровень {} поменяли на диске, а в редакторе есть несохранённые правки: \
                 выбери на плашке над сценой",
                shape.name
            );
            self.level_conflict = Some((shape.path.clone(), disk));
        }
        if shape.changed() {
            if let Some(text) = shape.load() {
                r.set_space_file_in(&text, Some(shape.root.clone()));
                tracing::info!("Модель {} перечитана", shape.name);
            } else {
                tracing::warn!(
                    "Модель {}: {}",
                    shape.name,
                    shape.error.as_deref().unwrap_or("")
                );
            }
        }
        if let Some(h) = self.hero3.as_mut() {
            let (input, dt) = h.take();
            if r.space_walk_step(&input, dt, &mut h.zoom) {
                return;
            }
        }
        r.set_space_camera(shape.camera());
    }

    /// Камера сцены в точках интерфейса.
    fn view(&self) -> Option<viewport::View> {
        let (r, w) = (self.engine.as_ref()?, self.window.as_ref()?);
        let size = w.inner_size();
        let ppp = f64::from(self.egui_ctx.pixels_per_point());
        let c = r.camera();
        Some(viewport::View {
            center: [c.center.x, c.center.y],
            zoom: c.zoom,
            size: [f64::from(size.width) / ppp, f64::from(size.height) / ppp],
        })
    }

    fn scene_name(&self) -> String {
        self.config
            .scene_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(
                || "встроенный пример".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            )
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        let mut attributes = Window::default_attributes()
            .with_title(&self.config.title)
            .with_decorations(!self.config.frameless)
            .with_inner_size(LogicalSize::new(1600.0, 900.0))
            .with_min_inner_size(LogicalSize::new(960.0, 600.0))
            .with_maximized(true);
        if self.scenario.is_some() {
            // Окно сценария всегда одного размера, позади остальных и не забирает клавиатуру:
            // человек за этим компьютером работает дальше.
            attributes = attributes
                .with_maximized(false)
                .with_inner_size(winit::dpi::PhysicalSize::new(1920, 1080))
                .with_position(PhysicalPosition::new(0, 0))
                .with_active(false)
                .with_window_level(winit::window::WindowLevel::AlwaysOnBottom);
        }
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| AppError::Window(e.to_string()))?,
        );
        if self.scenario.is_some() {
            reyvec_app::for_editor::send_to_desktop(&window);
        }
        let size = window.inner_size();
        let files = reyvec_gpu::UserFiles {
            scene: self.doc.as_ref().map(|d| d.text().into()),
            scene_dir: self
                .config
                .scene_file
                .as_ref()
                .and_then(|p| p.parent().map(ToOwned::to_owned)),
            ..Default::default()
        };
        let mut renderer = EditorEngine::open(
            window.clone(),
            [size.width, size.height],
            self.config.gpu.clone(),
            self.config.vsync,
            files,
        )?;
        renderer.set_background_uploads(
            self.config.snapshot.is_none() && self.config.max_frames.is_none(),
        );
        self.adapter = renderer.adapter_name();
        tracing::info!(
            "Редактор открыт: {}×{}, {}, {}",
            size.width,
            size.height,
            renderer.present_mode_name(),
            if self.config.frameless {
                "окно без рамки"
            } else {
                "окно с рамкой системы"
            }
        );
        if let Some(path) = &self.config.scene_file {
            match reyvec_scene::SceneWatcher::new(path) {
                Ok(w) => self.watcher = Some(w),
                Err(e) => {
                    tracing::warn!("Не удалось следить за файлом сцены {}: {e}", path.display())
                }
            }
        }
        self.egui_ctx.set_fonts(reyvec_app::for_editor::fonts());
        theme::apply(&self.egui_ctx);
        self.egui_state = Some(egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            Some(winit::window::Theme::Dark),
            Some(4096),
        ));
        self.engine = Some(renderer);
        self.window = Some(window);
        if self.config.fast
            && let Some(e) = self.engine.as_mut()
        {
            e.set_lockstep(true);
        }
        self.start = Instant::now();
        self.game_start = clock::now();
        self.stats_at = self.start;
        Ok(())
    }

    /// Сдвигает камеру так, чтобы середина кадра была посередине свободного места.
    fn center_on_viewport(&mut self) {
        let (Some(r), Some(w), Some(view)) =
            (self.engine.as_mut(), &self.window, self.ui.viewport())
        else {
            return;
        };
        let size = w.inner_size();
        let ppp = self.egui_ctx.pixels_per_point() as f64;
        let c = view.center();
        let at = PhysicalPosition::new(f64::from(c.x) * ppp, f64::from(c.y) * ppp);
        let mid = PhysicalPosition::new(f64::from(size.width) / 2.0, f64::from(size.height) / 2.0);
        let mut camera = r.camera();
        camera.pan_screen(to_screen(at, size) - to_screen(mid, size));
        r.set_camera(camera);
    }

    fn apply(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        if let Action::LevelConflict(take) = action {
            return self.level_conflict_chosen(take);
        }
        if self.shape.is_some() {
            match action {
                Action::ShapeText { .. }
                | Action::Undo
                | Action::Redo
                | Action::EndEdit
                | Action::CancelEdit
                | Action::ToClay { .. }
                | Action::ClayGrow { .. }
                | Action::ClayDab(_)
                | Action::ClayEnd
                | Action::TerrainDab(_)
                | Action::TerrainStroke { .. } => return self.shape_action(action),
                // Ctrl+S: уровень 3D сохраняется, как сцена 2D (модель пишется сразу).
                Action::Save => {
                    if !self.shapes_side {
                        self.save_level();
                    }
                    return;
                }
                // Правки сцены, пока открыта модель, сцену не трогают (Delete, Ctrl+C…).
                Action::Edit { .. }
                | Action::Copy { .. }
                | Action::Paste { .. }
                | Action::Duplicate(_)
                | Action::FoldPart(_)
                | Action::UnfoldPart(_)
                | Action::KeepOldPart(_)
                | Action::AcceptPart(_)
                | Action::Delete(_)
                | Action::Move { .. }
                | Action::DropAsset { .. }
                | Action::MoveMany(_)
                | Action::Group(_)
                | Action::Ungroup(_)
                | Action::AddPart { .. }
                | Action::RemovePart { .. }
                | Action::SavePrefab(_) => return,
                _ => {}
            }
        }
        let level_open = self.level_3d().is_some();
        let (Some(r), Some(w)) = (self.engine.as_mut(), self.window.clone()) else {
            return;
        };
        match action {
            Action::ShapeText { .. }
            | Action::ToClay { .. }
            | Action::ClayGrow { .. }
            | Action::ClayDab(_)
            | Action::ClayEnd
            | Action::TerrainDab(_)
            | Action::TerrainStroke { .. } => {}
            Action::Play | Action::Simulate => {
                if let Some(level) = self.shape.as_ref() {
                    // Уровень 3D (Р.14): героя в 3D у движка пока нет — идут анимации,
                    // камера летает. Спрятанное в редакторе в игре видно.
                    r.set_space_file_in(&level.text, Some(level.root.clone()));
                    self.play = PlayState::Playing;
                    // «Тест» с героем (Жн.27): он встаёт под камерой редактора.
                    if r.space_hero_here() {
                        self.hero3 = Some(Hero3Play::new());
                        tracing::info!(
                            "Тест уровня 3D: герой под камерой. W A S D — идти, Shift — бегом, \
                             пробел — прыжок, мышь — оглядеться, Esc или F5 — назад к правке"
                        );
                        return;
                    }
                    tracing::info!(
                        "Просмотр уровня 3D: W A S D — лететь, Q и E — вниз и вверх, \
                         мышь — оглядеться, Esc или F5 — назад к правке"
                    );
                    return;
                }
                let simulate = action == Action::Simulate;
                let camera = r.camera();
                if !self.hidden.is_empty()
                    && let Some(doc) = &self.doc
                {
                    // Скрытое — только в редакторе: в игре сцена целиком.
                    r.switch_scene_file(doc.text());
                }
                self.play = PlayState::Playing;
                self.ejected = false;
                r.set_game_paused(false);
                r.set_follow(!simulate);
                if simulate {
                    // Камера остаётся, где была: смотрим, как падают и катятся предметы.
                    r.set_camera(camera);
                }
                self.simulating = simulate;
                self.ejected = simulate;
                if let Some(logic) = r.scene_logic() {
                    logic.set_debug_paused(false);
                    logic.set_time_scale(self.time_scale);
                }
                if simulate {
                    tracing::info!("Симуляция: физика и логика идут, герой стоит");
                } else {
                    tracing::info!("Игра запущена");
                }
            }
            Action::Pause => {
                self.play = PlayState::Paused;
                if let Some(logic) = r.scene_logic() {
                    logic.set_debug_paused(false);
                }
                r.release_game_input();
                r.set_game_paused(true);
            }
            Action::Resume => {
                self.play = PlayState::Playing;
                if let Some(logic) = r.scene_logic() {
                    logic.set_debug_paused(false);
                }
                r.set_game_paused(false);
            }
            Action::Stop => {
                self.play = PlayState::Edit;
                self.hero3 = None;
                self.ejected = false;
                self.simulating = false;
                if let Some(level) = self.shape.as_ref() {
                    // Уровень 3D с начала: анимации на месте из файла, спрятанное снова
                    // спрятано. Камера остаётся, где летала.
                    self.anim = AnimClock::default();
                    r.set_space_file_in(&level.stand_scene(), Some(level.root.clone()));
                    tracing::info!("Просмотр остановлен, уровень с начала");
                    return;
                }
                if let Some(logic) = r.scene_logic() {
                    logic.set_debug_paused(false);
                }
                r.release_game_input();
                let camera = r.camera();
                if let Some(doc) = &self.doc {
                    // Сцена с начала: герой, тела и враги на местах из файла (с правками).
                    r.switch_scene_file(&engine_text(doc.text(), &self.hidden));
                }
                r.set_game_paused(true);
                r.set_follow(false);
                r.set_camera(camera);
                tracing::info!("Игра остановлена, сцена с начала");
            }
            Action::Minimize => w.set_minimized(true),
            Action::ToggleMaximize => w.set_maximized(!w.is_maximized()),
            Action::Close => self.close_or_ask(event_loop),
            Action::ShowProjects => self.ui.open_projects(false),
            Action::ShowBackups => self.ui.open_backups(),
            Action::OpenProject(dir) => {
                // Окно «Проекты» само не даёт открыть другой проект с несохранённым.
                tracing::info!("Открываю проект «{}»: перезапуск редактора", dir.display());
                self.reopen = Some(dir);
                self.close(event_loop);
            }
            Action::RestoreBackup(day) => {
                let unsaved = self.doc.as_ref().is_some_and(SceneDoc::dirty)
                    || self.level_dirty()
                    || self.ui.code_dirty()
                    || self.ui.tabs_unsaved();
                let Some(project) = self.config.project.clone() else {
                    return;
                };
                if unsaved {
                    self.ui.push_log([(
                        theme::BAD,
                        "Резервная копия не возвращена: сначала сохраните правки".to_owned(),
                    )]);
                    return;
                }
                match backup::restore(&project, &day) {
                    Ok(line) => {
                        tracing::info!("{line}; перезапуск редактора");
                        self.reopen = Some(project);
                        self.close(event_loop);
                    }
                    Err(e) => self
                        .ui
                        .push_log([(theme::BAD, format!("Резервная копия не возвращена: {e}"))]),
                }
            }
            Action::ForceClose => self.close(event_loop),
            Action::SaveAndClose => {
                let failed = self.save_all();
                if failed.is_empty() {
                    self.close(event_loop);
                } else {
                    for e in failed {
                        tracing::warn!("{e}");
                    }
                    tracing::warn!("Не всё сохранено, окно остаётся");
                }
            }
            Action::PlayGame(from_scene) => self.play_game(from_scene),
            Action::RunBots => self.run_bots(),
            Action::SaveAll => {
                let failed = self.save_all();
                if failed.is_empty() {
                    tracing::info!("Сохранено всё");
                }
                for e in failed {
                    tracing::warn!("{e}");
                }
            }
            Action::DragWindow => {
                if let Err(e) = w.drag_window() {
                    tracing::debug!("Окно не тащится: {e}");
                }
            }
            Action::Resize(dir) => {
                if let Err(e) = w.drag_resize_window(dir) {
                    tracing::debug!("Окно не растягивается: {e}");
                }
            }
            Action::OpenShape(path) => self.open_shape(path),
            Action::OpenFile(path) => open_in_system(&path, false),
            Action::OpenScript(path) => self.ui.show_script(&path),
            Action::OpenScriptHere(path) => self.ui.show_script_here(&path),
            Action::OpenScriptRules(path) => self.ui.show_script_rules(&path),
            Action::OpenScriptCode(path) => self.ui.show_script_code(&path),
            Action::RecordPath(path) => self.ui.start_record(path),
            Action::RecordPathOf { scene, name } => self.record_path_of(scene, &name),
            Action::ScriptMoved { from, to, note } => {
                self.ui.script_moved(&from, to.as_deref(), note);
            }
            Action::Log(text) => self.ui.push_log([(theme::BAD, text)]),
            Action::ShowInFolder(path) => open_in_system(&path, true),
            Action::CloseShape => {
                // Уровень «Мира» не закрывают: вместо него открывают другой.
                if !self.shapes_side {
                    return;
                }
                self.flush_shape();
                self.shape_steps.clear();
                if self.shape.take().is_some() {
                    self.show_scene_2d();
                    tracing::info!("Формы закрыты, снова проводник");
                }
            }
            Action::ShapeHide(path, hide) => {
                if let Some(shape) = self.shape.as_mut() {
                    let text = shape.set_hidden(&path, hide);
                    r.set_space_file_in(&text, Some(shape.root.clone()));
                }
            }
            Action::ShapeCases(text) => {
                if let Some(shape) = self.shape.as_mut() {
                    let text = shape.set_cases(text);
                    r.set_space_file_in(&text, Some(shape.root.clone()));
                }
            }
            Action::ShapeSlice(level) => {
                if let Some(shape) = self.shape.as_mut() {
                    let text = shape.set_slice(level);
                    r.set_space_file_in(&text, Some(shape.root.clone()));
                }
            }
            Action::SpaceFsr1(on) => {
                r.set_space_fsr1(on);
                tracing::info!("Растяжение FSR 1: {}", if on { "да" } else { "нет" });
            }
            Action::ModelOcclusion(on) => {
                r.set_model_occlusion(on);
                tracing::info!("Отсев закрытых моделей: {}", if on { "да" } else { "нет" });
            }
            Action::ShapeState(state) => {
                if let Some(shape) = self.shape.as_mut() {
                    let text = shape.set_state(state);
                    r.set_space_file_in(&text, Some(shape.root.clone()));
                }
            }
            Action::ShapePreview(values) => {
                if let Some(shape) = self.shape.as_mut() {
                    let text = shape.set_preview(values);
                    r.set_space_file_in(&text, Some(shape.root.clone()));
                }
            }
            Action::SpaceScale(scale) => {
                r.set_space_scale(scale);
                tracing::info!("Разрешение 3D: {}", scale.title());
            }
            Action::SpaceView(view) => {
                r.set_space_view(view);
                tracing::info!("Показ 3D: {}", view.title());
            }
            Action::PostAa(on) => {
                r.set_post_aa(on);
                tracing::info!(
                    "Сглаживание 3D: {}",
                    if on {
                        "по картинке"
                    } else {
                        "лучами"
                    }
                );
            }
            Action::SpaceTriangles(on) => {
                r.set_space_triangles(on);
                tracing::info!("Треугольники: {}", if on { "вкл" } else { "выкл" });
            }
            Action::ShapeCamera(c) if self.hero3.is_some() => {
                // В «Тесте» с героем (Жн.27) полёт ведёт героя, поворот — голову.
                let h = self.hero3.as_mut().expect("проверено");
                match c {
                    ui::ShapeCam::Fly(dir, _) => h.dir = dir,
                    ui::ShapeCam::Orbit(d) => {
                        h.look[0] += d.x * 0.004;
                        h.look[1] -= d.y * 0.004;
                    }
                    ui::ShapeCam::Zoom(steps) => {
                        h.zoom = (h.zoom * 0.9f32.powf(steps)).clamp(0.2, 3.0);
                    }
                    _ => {}
                }
            }
            Action::ShapeCamera(c) => {
                if let Some(shape) = self.shape.as_mut() {
                    shape_camera(shape, c);
                }
            }
            Action::Pan(d) => {
                let size = w.inner_size();
                let ppp = f64::from(self.egui_ctx.pixels_per_point());
                let h = f64::from(size.height.max(1));
                let delta = Vec2::new(
                    2.0 * f64::from(d.x) * ppp / h,
                    -2.0 * f64::from(d.y) * ppp / h,
                );
                let mut camera = r.camera();
                camera.pan_screen(delta);
                r.set_camera(camera);
                r.set_follow(false);
            }
            Action::ResetCamera => {
                r.set_follow(false);
                r.set_camera(Camera2D::default());
                self.center_on_viewport();
            }
            Action::ReloadScene => {
                let Some(path) = self.config.scene_file.clone() else {
                    return;
                };
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        if let Some(doc) = self.doc.as_mut() {
                            doc.file_changed(text);
                        } else {
                            self.doc = Some(SceneDoc::new(Some(path.clone()), text));
                        }
                        self.doc_changed(true);
                        tracing::info!("Сцена перечитана: {}", path.display());
                    }
                    Err(e) => tracing::warn!("Не прочитать файл сцены: {e}"),
                }
            }
            Action::SetCamera { center, zoom } => {
                r.set_follow(false);
                r.set_camera(Camera2D {
                    center: Point::new(center[0], center[1]),
                    zoom,
                });
            }
            Action::Edit { .. }
            | Action::CancelEdit
            | Action::EndEdit
            | Action::Undo
            | Action::Redo
            | Action::Save
            | Action::LevelConflict(_)
            | Action::Copy { .. }
            | Action::Paste { .. }
            | Action::Duplicate(_)
            | Action::FoldPart(_)
            | Action::UnfoldPart(_)
            | Action::KeepOldPart(_)
            | Action::AcceptPart(_)
            | Action::Delete(_)
            | Action::Move { .. }
            | Action::DropAsset { .. }
            | Action::MoveMany(_)
            | Action::Group(_)
            | Action::Ungroup(_)
            | Action::AddPart { .. }
            | Action::RemovePart { .. } => self.apply_doc(action),
            Action::SavePrefab(path) => self.save_prefab(&path),
            Action::OpenScene(path) => self.open_level(path, false),
            Action::SaveAndOpen(path) => {
                match self.doc.as_mut().filter(|d| d.dirty()).map(SceneDoc::save) {
                    Some(Err(e)) => tracing::warn!("Сцена не сохранена: {e}"),
                    _ if !self.save_level() => {}
                    _ => self.open_level(path, true),
                }
            }
            Action::DiscardAndOpen(path) => {
                self.revert_doc();
                self.open_level(path, true);
            }
            Action::NewScene => {
                let Some(dir) = self.config.scene_file.as_deref().and_then(|p| p.parent()) else {
                    return;
                };
                let path = files::new_scene_path(dir);
                match crate::editor::disk::write(&path, files::NEW_SCENE) {
                    Ok(()) => self.open_level(path, false),
                    Err(e) => tracing::warn!("Не создать сцену «{}»: {e}", path.display()),
                }
            }
            Action::RestoreAutosave if level_open => {
                if let Some(t) = self.restore.take() {
                    self.ui.open_workspace("Мир");
                    self.sync_side();
                    self.shape_action(Action::ShapeText {
                        text: t,
                        commit: true,
                    });
                    tracing::info!("Правки из автосохранения вернулись (Ctrl+Z — отменить)");
                }
            }
            Action::RestoreAutosave => {
                if let (Some(t), Some(doc)) = (self.restore.take(), self.doc.as_mut()) {
                    match doc.change("правки из автосохранения", |_| Ok(t)) {
                        Ok(()) => {
                            self.hidden.clear();
                            self.ui.structure_changed();
                            self.ui.select(None);
                            self.doc_changed(true);
                            tracing::info!(
                                "Правки из автосохранения вернулись (Ctrl+Z — отменить)"
                            );
                        }
                        Err(e) => tracing::warn!("Автосохранение не читается: {e}"),
                    }
                }
            }
            Action::Eject => {
                if self.play != PlayState::Edit {
                    self.ejected = !self.ejected;
                    r.set_follow(!self.ejected);
                }
            }
            Action::Step => {
                if self.play == PlayState::Paused
                    && let Some(logic) = r.scene_logic()
                {
                    // Пауза консоли умеет шагать: обычную снимаем, шаг — один.
                    logic.set_debug_paused(true);
                    logic.set_paused(false);
                    logic.step(1);
                }
            }
            Action::SetTimeScale(k) => {
                self.time_scale = match r.scene_logic() {
                    Some(logic) => logic.set_time_scale(k),
                    None => k,
                };
            }
            Action::ToggleHidden(path) => {
                if !self.hidden.remove(&path) {
                    self.hidden.insert(path);
                }
                self.send_scene(true);
            }
        }
    }

    /// Закрыть окно; если есть несохранённые правки — сначала спросить.
    /// Несохранённые правки раз в минуту — в `.autosave` рядом со сценой (сам файл сцены
    /// не трогается). Сохранили сцену — автосохранение убирается.
    fn autosave(&mut self) {
        const EVERY: Duration = Duration::from_secs(60);
        if self.autosave_at.elapsed() < EVERY {
            return;
        }
        self.autosave_at = Instant::now();
        // Уровень 3D — его правки, иначе сцена 2D.
        let (path, text) = match (self.level_3d(), &self.doc, &self.config.scene_file) {
            (Some(l), _, _) if l.dirty() => (l.path.clone(), l.text.clone()),
            (Some(_), _, _) => return,
            (None, Some(doc), Some(path)) if doc.dirty() => (path.clone(), doc.text().to_owned()),
            _ => return,
        };
        if text == self.autosaved {
            return;
        }
        match files::write_autosave(&path, &text) {
            Ok(()) => self.autosaved = text,
            Err(e) => tracing::warn!("Автосохранение не записалось: {e}"),
        }
    }

    /// Открыть другую сцену 2D (правки прошлой уже сохранены или выброшены). Её папка
    /// может быть любой: пути скриптов и картинок считаются от неё.
    fn open_scene(&mut self, path: PathBuf) -> bool {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("Не прочитать сцену «{}»: {e}", path.display());
                return false;
            }
        };
        self.restore = files::pending_autosave(&path, &text);
        self.doc = Some(SceneDoc::new(Some(path.clone()), text));
        self.watcher = reyvec_scene::SceneWatcher::new(&path)
            .map_err(|e| tracing::warn!("Не следить за файлом сцены: {e}"))
            .ok();
        self.config.scene_file = Some(path.clone());
        self.hidden.clear();
        self.autosaved.clear();
        self.ui.structure_changed();
        self.ui.select(None);
        // Камера встанет на героя новой сцены и потом — серединой в свободное место.
        if let Some(r) = self.engine.as_mut() {
            r.set_follow(true);
            r.set_scene_dir(path.parent().map(Path::to_path_buf));
        }
        self.centered = false;
        self.doc_changed(true);
        tracing::info!("Сцена открыта: {}", self.scene_name());
        if self.restore.is_some() {
            tracing::warn!(
                "Есть автосохранение с несохранёнными правками: «Файл → Восстановить автосохранение»"
            );
        }
        true
    }

    /// Предмет — в файл `assets/prefabs/<имя>.ron` (имя не занимает чужой файл).
    fn save_prefab(&mut self, path: &[usize]) {
        let (Some(doc), Some(project)) = (&self.doc, self.config.project.clone()) else {
            tracing::warn!("Заготовку некуда записать: нет папки проекта");
            return;
        };
        let text = match doc.node_text(path) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("Не записать заготовку: {e}");
                return;
            }
        };
        let name = doc
            .file()
            .and_then(|f| outline::node_at(f, path))
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let dir = project.join("assets").join(assets::PREFABS);
        let base = parts::prefab_file_name(&name);
        let mut file = dir.join(format!("{base}.ron"));
        let mut k = 2;
        while file.exists() {
            file = dir.join(format!("{base} {k}.ron"));
            k += 1;
        }
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| crate::editor::disk::write(&file, format!("{text}\n")));
        match written {
            Ok(()) => {
                tracing::info!("Заготовка записана: {}", file.display());
                self.ui.rescan_assets(Some(&project));
            }
            Err(e) => tracing::warn!("Не записать заготовку «{}»: {e}", file.display()),
        }
    }

    fn close_or_ask(&mut self, event_loop: &ActiveEventLoop) {
        if self.doc.as_ref().is_some_and(SceneDoc::dirty)
            || self.level_dirty()
            || self.ui.code_dirty()
            || self.ui.tabs_unsaved()
        {
            self.ui.ask_close();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        } else {
            self.close(event_loop);
        }
    }

    /// Правки сцены: только в режиме правки, когда сцена открыта.
    fn apply_doc(&mut self, action: Action) {
        if self.play != PlayState::Edit {
            return;
        }
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        if let Action::Save = action {
            if self.level_conflict.is_some() {
                tracing::warn!(
                    "Сцена не сохранена: её поменяли в другом месте — выбери на плашке над сценой"
                );
                return;
            }
            match doc.save() {
                Ok(()) => {
                    if let Some(p) = &self.config.scene_file {
                        files::drop_autosave(p);
                    }
                    self.restore = None;
                    tracing::info!("Сцена сохранена: {}", self.scene_name());
                }
                Err(e) => tracing::warn!("Сцена не сохранена: {e}"),
            }
            return;
        }
        let shape_before = doc.file().map(shape);
        let Some(done) = apply_to_doc(doc, action, self.clipboard.as_deref()) else {
            return;
        };
        if let Some(t) = done.copied {
            self.egui_ctx.copy_text(t.clone());
            self.clipboard = Some(t);
        }
        if !done.changed {
            return;
        }
        if doc.file().map(shape) != shape_before {
            // Номера предметов сдвинулись: скрытые, закреплённые и раскрытые — заново.
            self.hidden.clear();
            self.ui.structure_changed();
            self.ui.select(done.select);
        }
        self.doc_changed(done.now);
    }

    /// Плашка больше не нужна: открыт другой уровень (она была о прежнем) или своих
    /// правок не осталось (Ctrl+Z до сохранённого) — тогда текст с диска берётся сам.
    fn settle_level_conflict(&mut self) {
        let Some((path, _)) = &self.level_conflict else {
            return;
        };
        let current = self
            .level_3d()
            .map(|s| s.path.clone())
            .or_else(|| self.config.scene_file.clone());
        if current.as_ref() != Some(path) {
            self.level_conflict = None;
        } else if !self.level_dirty() && !self.doc.as_ref().is_some_and(SceneDoc::dirty) {
            self.level_conflict_chosen(true);
        }
    }

    /// Выбор на плашке «файл уровня поменяли в другом месте» (К.1б).
    fn level_conflict_chosen(&mut self, take: bool) {
        let Some((_, disk)) = self.level_conflict.take() else {
            return;
        };
        if !take {
            tracing::info!("Оставлены правки редактора: Ctrl+S перезапишет файл уровня");
            return;
        }
        if let Some(shape) = self.shape.as_mut().filter(|_| !self.shapes_side) {
            match shape.take_disk(disk) {
                Some(text) => {
                    if let Some(r) = self.engine.as_mut() {
                        r.set_space_file_in(&text, Some(shape.root.clone()));
                    }
                    tracing::info!("Уровень {} взят с диска", shape.name);
                }
                None => tracing::warn!(
                    "Уровень {}: {}",
                    shape.name,
                    shape.error.as_deref().unwrap_or("")
                ),
            }
            return;
        }
        if let Some(doc) = self.doc.as_mut() {
            // Своя версия уходит в историю отмены: Ctrl+Z вернёт её.
            if doc.file_changed(disk) {
                tracing::info!("Сцена взята с диска (свои правки — в Ctrl+Z)");
                self.doc_changed(true);
            }
        }
    }

    /// «Записать» в узле «Поехать» (Ил.8в): сцена открыта — в «Мир» и писать путь предмета
    /// `name` мышью; другая сцена — открыть её, а записать — второй щелчок.
    fn record_path_of(&mut self, scene: PathBuf, name: &str) {
        let key = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
        let same = self
            .config
            .scene_file
            .as_deref()
            .is_some_and(|p| key(p) == key(&scene));
        if !same {
            tracing::info!("Открываю сцену с платформой: нажми «Записать» ещё раз");
            self.open_level(scene, false);
            return;
        }
        fn find(nodes: &[reyvec_scene::NodeDesc], name: &str, at: &mut Vec<usize>) -> bool {
            for (i, n) in nodes.iter().enumerate() {
                at.push(i);
                if n.name == name || find(&n.children, name, at) {
                    return true;
                }
                at.pop();
            }
            false
        }
        let mut path = Vec::new();
        let found = self
            .doc
            .as_ref()
            .and_then(SceneDoc::file)
            .is_some_and(|f| find(&f.nodes, name, &mut path));
        if !found {
            tracing::warn!("В сцене нет предмета «{name}»: записывать нечего");
            return;
        }
        self.ui.open_workspace("Мир");
        self.ui.select(Some(path.clone()));
        self.ui.start_record(path);
    }

    /// Файл сцены поменялся на диске: сохранили в блокноте или это наше же сохранение.
    fn file_saved_outside(&mut self, text: String) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        if doc.dirty() && text != doc.text() && doc.parts_changed(&text) {
            // Сцена на диске та же, поменялась её деталь (например, «Свернуть в деталь»).
            tracing::info!("Деталь сцены поменялась на диске, читаю заново");
            self.doc_changed(false);
            return;
        }
        if doc.dirty() && text != doc.text() {
            // Свои правки не теряем и чужие молча не затираем: плашка над сценой (К.1б).
            tracing::warn!(
                "Файл сцены поменяли на диске, а в редакторе есть несохранённые правки: \
                 выбери на плашке над сценой"
            );
            if let Some(p) = self.config.scene_file.clone() {
                self.level_conflict = Some((p, text));
            }
            return;
        }
        if !doc.dirty() && text == doc.text() {
            // Сцена та же: своё сохранение или поменялась деталь (Ил.10б — плашка у копий).
            let before = doc.file().cloned();
            doc.parts_changed(&text);
            if doc.file() != before.as_ref() {
                tracing::info!("Деталь сцены поменялась на диске, читаю заново");
                self.doc_changed(false);
            }
            return;
        }
        if doc.file_changed(text) {
            tracing::info!("Файл сцены сохранён, читаю заново");
            if self.play == PlayState::Edit {
                self.doc_changed(true);
            } else if let Some(r) = self.engine.as_mut() {
                // Во время игры герой остаётся, где был (как в песочнице).
                r.set_scene_file(doc.text());
            }
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if self.closing {
            return;
        }
        clock::tick();
        self.last_frame = Instant::now();
        self.sync_side();
        if self.levels_at.elapsed() > LEVELS_EVERY {
            self.refresh_levels();
        }
        for action in self.ui.take_actions() {
            self.apply(action, event_loop);
            if self.closing {
                return;
            }
        }
        self.settle_level_conflict();
        if let Some(watcher) = self.watcher.as_mut() {
            match watcher.poll() {
                Some(Ok(text)) => self.file_saved_outside(text),
                Some(Err(e)) => tracing::warn!("Файл сцены: {e}"),
                None => {}
            }
        }
        if self.engine_stale {
            self.send_scene(false);
        }
        self.poll_level_load();
        self.update_shape();
        if let Some(rx) = &self.bots
            && let Ok(report) = rx.try_recv()
        {
            tracing::info!("Бот: {report}");
            self.bots = None;
        }
        self.autosave();
        if self.frames >= 2 && !self.centered && self.ui.viewport().is_some() {
            // Камера уже встала на героя: дальше она не идёт за ним, пока не нажмут «Играть».
            if let Some(r) = self.engine.as_mut() {
                r.set_follow(false);
            }
            self.center_on_viewport();
            self.centered = true;
            if let Some(path) = self.config.shape.clone() {
                self.open_shape(path);
            }
            if self.config.assets {
                self.ui.open_workspace(layout::ASSETS_WORKSPACE);
            }
        }
        if self.config.tour {
            let n = layout::WORKSPACES.len();
            let i = (self.start.elapsed().as_secs_f64() * 2.0) as usize % n;
            self.ui.open_workspace(layout::WORKSPACES[i].name);
        }
        let log = reyvec_app::for_editor::take_log();
        if let Some(s) = self.scenario.as_mut() {
            use reyvec_app::for_editor::{GOLD, RED};
            for (_, text) in log.iter().filter(|(c, _)| [GOLD, RED].contains(c)) {
                s.note_problem(text);
            }
        }
        self.ui.push_log(log);

        let view = self.view();
        let level_3d = self.level_3d().map(|s| s.path.clone());
        let level_dirty = self.level_dirty();
        let unsaved = self.unsaved_world();
        let level_conflict_name = self
            .level_conflict
            .as_ref()
            .and_then(|(p, _)| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let (Some(window), Some(renderer), Some(state)) =
            (&self.window, &mut self.engine, &mut self.egui_state)
        else {
            return;
        };
        // Показ логики и физики во время игры (Л.7): поток логики собирает его, только
        // пока он нужен.
        let (want_logic, want_physics) = self.ui.debug_wanted();
        // Журнал игры (ЛК.7) берёт сигналы из того же показа.
        let want_journal = self.ui.journal_wanted();
        let flat = renderer.scene() == DemoScene::File && !renderer.level_view();
        let want =
            self.play != PlayState::Edit && flat && (want_logic || want_physics || want_journal);
        if let Some(l) = renderer.scene_logic()
            && l.debug_view_on() != want
        {
            l.set_debug_view(want);
        }
        let shown = want
            .then(|| renderer.scene_logic().and_then(|l| l.debug_view()))
            .flatten();
        if let Some(v) = &shown {
            self.ui.feed_game_log(&v.signals, &v.labels);
            self.ui.feed_scene_nodes(&v.nodes);
        }
        let debug = shown
            .filter(|_| want_logic || want_physics)
            .map(|mut view| {
                use reyvec_scene::game::debug_view::DebugKind as K;
                let logic_kind = |k: K| matches!(k, K::Wire | K::WireLive | K::Sensor | K::Walker);
                view.lines.lines.retain(|l| {
                    if logic_kind(l.kind) {
                        want_logic || (want_physics && !matches!(l.kind, K::Wire | K::WireLive))
                    } else {
                        want_physics
                    }
                });
                if !want_logic {
                    view.labels.clear();
                }
                // Камера сцены — по всему окну (сцена под панелями), а показ рисуется в
                // окне просмотра: та же точка сцены на том же месте экрана.
                let c = renderer.camera();
                let (mut center, mut zoom) = ([c.center.x, c.center.y], c.zoom);
                let ppp = f64::from(self.egui_ctx.pixels_per_point());
                let size = window.inner_size();
                if let Some(v) = self.ui.viewport() {
                    let (ww, wh) = (f64::from(size.width) / ppp, f64::from(size.height) / ppp);
                    let (vx, vy) = (f64::from(v.center().x), f64::from(v.center().y));
                    let vh = f64::from(v.height()).max(1.0);
                    let k = zoom * wh * 0.5;
                    zoom *= wh / vh;
                    center[0] += (vx - ww * 0.5) / k;
                    center[1] -= (vy - wh * 0.5) / k;
                }
                reyvec_app::for_editor::DebugFrame::Flat { view, center, zoom }
            });
        // Свои действия игры (9.13в): поменялись в сцене — клавиши назначаются заново.
        let own = renderer.file_actions();
        if !std::sync::Arc::ptr_eq(&own, &self.own_actions) && *own != *self.own_actions {
            let list: Vec<(String, Vec<String>)> = own
                .iter()
                .map(|a| (a.name.clone(), a.keys.clone()))
                .collect();
            for w in self.controls.set_own_actions(&list) {
                tracing::warn!("Свои действия игры: {w}");
            }
            self.own_actions = own;
        }
        if self.play == PlayState::Playing
            && let Some(logic) = renderer.scene_logic()
        {
            // Точка прицела (6.12): курсор над сценой в координатах сцены.
            let size = window.inner_size();
            let camera = renderer.camera();
            let aim = self.cursor.filter(|_| self.ui.viewport_hovered()).map(|c| {
                let p = camera.to_scene(to_screen(c, size).to_point());
                [p.x, p.y]
            });
            logic.set_aim(aim);
        }
        // «Симуляция» уровни не меняет: вместо перехода — надпись над сценой (Пр.6).
        if self.play != PlayState::Edit
            && let Some((level, point)) = renderer.take_travel()
        {
            let name = Path::new(&level)
                .file_name()
                .map_or(level.clone(), |n| n.to_string_lossy().into_owned());
            let text = if point.is_empty() {
                format!("Здесь переход на уровень «{name}»")
            } else {
                format!("Здесь переход на уровень «{name}», к «{point}»")
            };
            tracing::info!("{text} (в «Играть» игра перейдёт)");
            self.travel_note = Some((text, Instant::now()));
        }
        if self.play == PlayState::Edit
            || self
                .travel_note
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() > TRAVEL_NOTE)
        {
            self.travel_note = None;
        }
        let scene_name = level_3d
            .as_ref()
            .or(self.config.scene_file.as_ref())
            .and_then(|p| p.file_name());
        let scene_name = scene_name.map_or_else(
            || "встроенный пример".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let shape_error = self.shape.as_ref().and_then(|_| renderer.space_error());
        // Открыт уровень 3D — в строке состояния его ошибка, а не прошлой сцены 2D: та
        // остаётся в подставке и до правки показывалась под именем уровня 3D.
        let engine_error = renderer
            .shader_error()
            .map(|e| format!("шейдер: {e}"))
            .or_else(|| {
                if level_3d.is_some() {
                    shape_error.clone()
                } else {
                    renderer.scene_error()
                }
            });
        let doc = self.doc.as_ref();
        let error = doc
            .filter(|_| level_3d.is_none())
            .and_then(SceneDoc::error)
            .map(ToOwned::to_owned)
            .or(engine_error);
        if let Some(s) = self.shape.as_mut() {
            s.cost.tick();
        }
        let info = Info {
            play: self.play,
            maximized: window.is_maximized(),
            frameless: self.config.frameless,
            fps: self.fps,
            idle: !self.awake,
            frame_ms: self.frame_ms,
            gpu_ms: self.gpu_ms,
            adapter: &self.adapter,
            scene: doc.and_then(SceneDoc::file),
            scene_text: doc.map(SceneDoc::text),
            parts_moved: doc.map_or(&[], SceneDoc::parts_moved),
            scene_name: &scene_name,
            error: error.as_deref(),
            view,
            dirty: if level_3d.is_some() {
                level_dirty
            } else {
                doc.is_some_and(SceneDoc::dirty)
            },
            unsaved: &unsaved,
            // Открыта модель или уровень 3D — Ctrl+Z про них (К.3б), иначе про сцену 2D.
            can_undo: if self.shape.is_some() {
                self.shape_steps.can_undo()
            } else {
                doc.is_some_and(SceneDoc::can_undo)
            },
            can_redo: if self.shape.is_some() {
                self.shape_steps.can_redo()
            } else {
                doc.is_some_and(SceneDoc::can_redo)
            },
            undo_label: if self.shape.is_some() {
                self.shape_steps.undo_label()
            } else {
                doc.and_then(SceneDoc::undo_label)
            },
            redo_label: if self.shape.is_some() {
                self.shape_steps.redo_label()
            } else {
                doc.and_then(SceneDoc::redo_label)
            },
            history: if self.shape.is_some() {
                self.shape_steps.labels()
            } else {
                doc.map(SceneDoc::history).unwrap_or_default()
            },
            can_save: self.config.scene_file.is_some(),
            hidden: &self.hidden,
            can_paste: self.clipboard.is_some(),
            scenes: &self.scenes,
            level: level_3d.as_deref().or(self.config.scene_file.as_deref()),
            can_restore: self.restore.is_some(),
            scene_path: self.config.scene_file.as_deref(),
            ejected: self.ejected,
            travel_note: self.travel_note.as_ref().map(|(t, _)| t.as_str()),
            time_scale: self.time_scale,
            simulating: self.simulating,
            shape: self.shape.as_ref().map(|s| ui::ShapeInfo {
                name: &s.name,
                spin: s.spin,
                free: s.free,
                hidden: &s.hidden,
                scale: renderer.space_scale(),
                triangles: renderer.space_triangles(),
                post_aa: renderer.post_aa(),
                fsr1: renderer.space_fsr1(),
                occlusion: renderer.model_occlusion(),
                in_view: renderer.view_rect_supported(),
                passes: &self.gpu_passes,
                camera: s.camera_now(),
                shift: s.shift.into(),
                error: s.error.as_deref().or(shape_error.as_deref()),
                text: &s.text,
                preview: &s.preview,
                state: &s.state,
                cost: s.cost.result(),
                scene: s.scene,
                root: &s.root,
                live: s.live.as_deref(),
                terrain: s.terrain.as_ref(),
            }),
            shapes_side: self.shapes_side,
            controls: Some(&self.controls),
            debug: debug.as_ref(),
            level_conflict: level_conflict_name.as_deref(),
        };
        let mut input = state.take_egui_input(window);
        // Правка текста из меню правой кнопки (КМ.5): событием, как от клавиш.
        let cmds = menu::take_text_cmds(&self.egui_ctx);
        if !cmds.is_empty() {
            let clip = match &self.scenario {
                Some(s) => Some(s.clipboard().to_owned()),
                None => state.clipboard_text(),
            };
            input
                .events
                .extend(menu::text_events(&cmds, || clip.clone()));
        }
        let mut orders = scenario::Orders::default();
        // Пока уровень 3D читается в фоне, сценарий ждёт: его следующий шаг — уже про
        // открытый уровень.
        if let Some(s) = self
            .scenario
            .as_mut()
            .filter(|_| self.level_loading.is_none())
        {
            orders = s.drive(clock::since(self.game_start).as_secs_f64());
            if s.finished().is_some() {
                return self.close(event_loop);
            }
            input.events.append(&mut orders.events);
            input.focused = true;
            if s.measuring() {
                self.egui_ctx.disable_accesskit();
            } else {
                self.egui_ctx.enable_accesskit();
            }
        }
        note_keys(&input);
        // Проверка ловли ошибок (CI): REYVEC_EDITOR_BREAK=tab — ошибка во вкладке «Мир»
        // через 2 с, =crash — падение всего редактора через 2 с.
        let break_at = std::env::var("REYVEC_EDITOR_BREAK")
            .ok()
            .filter(|_| self.start.elapsed().as_secs_f64() > 2.0 && !self.broke);
        if break_at.as_deref() == Some("crash") {
            panic!("падение нарочно (REYVEC_EDITOR_BREAK=crash)");
        }
        let break_tab = break_at.as_deref() == Some("tab");
        self.broke |= break_tab;
        let loading = self
            .level_loading
            .as_ref()
            .map(|_| reyvec_space::space_file::load_progress());
        let plate_rect = self.ui.viewport();
        let editor_ui = &mut self.ui;
        let mut out = self.egui_ctx.run_ui(input, |ui| {
            // Ошибка внутри вкладки не роняет редактор: вкладка встаёт с плашкой.
            if let Err(e) = journal::guard(|| {
                if break_tab {
                    panic!("ошибка нарочно (REYVEC_EDITOR_BREAK=tab)");
                }
                editor_ui.draw(ui, &info)
            }) {
                editor_ui.tab_failed(e);
            }
            editor_ui.notices(ui);
            if let Some(done) = loading {
                loading_plate(ui.ctx(), plate_rect, done);
            }
        });
        for ev in &out.platform_output.events {
            if let egui::output::OutputEvent::Clicked(w) = ev
                && let Some(label) = w.label.as_deref().filter(|l| !l.is_empty())
            {
                journal::note(format!("[{}] «{label}»", self.ui.workspace_name()));
            }
        }
        self.endless = ui::take_endless_drag(&self.egui_ctx);
        if let Some(s) = self.scenario.as_mut() {
            s.see(&out);
            if !s.measuring()
                && let Some((at, blocks)) = self.ui.live_blocks()
            {
                s.see_game(at, out.pixels_per_point, blocks);
            }
            // Буфер обмена Windows и браузер — человека за компьютером, не сценария.
            for c in std::mem::take(&mut out.platform_output.commands) {
                if let egui::OutputCommand::CopyText(text) = c {
                    s.copied(text);
                }
            }
            if orders.shot && !renderer.request_snapshot() {
                s.shot_done(Err("эта видеокарта не умеет снимать окно".into()));
            }
            if let Some((steps, at)) = orders.wheel
                && (self.play == PlayState::Edit || self.ejected)
                && self.ui.viewport_hovered()
                && self.shape.is_none()
            {
                let ppp = f64::from(out.pixels_per_point);
                let at = PhysicalPosition::new(f64::from(at.x) * ppp, f64::from(at.y) * ppp);
                zoom_scene(renderer, window, Some(at), steps);
            }
        }
        let egui_soon = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_none_or(|v| v.repaint_delay < IDLE_STEP);
        state.handle_platform_output(window, out.platform_output);
        let primitives = self.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        let ui_frame = UiFrame {
            primitives,
            textures_delta: out.textures_delta,
            pixels_per_point: out.pixels_per_point,
        };

        if let Some(at) = self.config.snapshot.as_ref()
            && !self.snapshot_requested
            && self.start.elapsed().as_secs_f64() >= self.config.snapshot_after
        {
            self.snapshot_requested = true;
            if !renderer.request_snapshot() {
                tracing::error!(
                    "Эта видеокарта не умеет копировать картинку окна: снимка {} не будет",
                    at.display()
                );
                self.error = Some(AppError::Window("снимок окна не поддерживается".into()));
                return self.close(event_loop);
            }
        }

        // На подставке 3D рисуется только в окне просмотра, не под панелями.
        let ppp = out.pixels_per_point;
        // Экран игры в «Интерфейсе» (И.5а) тоже раскладывается под окно просмотра.
        let in_view = self.shape.is_some() || self.ui.in_ui_screens();
        // Другая вкладка показывает экран игры в своём прямоугольнике (МС.5): движок рисует
        // его там, сцены за ним не видно.
        let other_screen = self.ui.ui_layer_rect().filter(|_| self.shape.is_none());
        let view_rect = other_screen
            .or(self.ui.viewport().filter(|_| in_view))
            .map(|r| {
                let px = |v: f32| (v * ppp).round().max(0.0) as u32;
                let (x, y) = (px(r.left()), px(r.top()));
                [
                    x,
                    y,
                    px(r.right()).saturating_sub(x),
                    px(r.bottom()).saturating_sub(y),
                ]
            });
        // Во «Ассетах» сцену закрывает проводник: рисовать её маленькой, чтобы видеокарта
        // не работала зря (кадр сцены всё равно никто не видит).
        let view_rect = view_rect.or(self.ui.scene_hidden().then_some([
            0,
            0,
            HIDDEN_SCENE_PX,
            HIDDEN_SCENE_PX,
        ]));
        renderer.set_view_rect(view_rect);
        // В «Интерфейсе» экран на ровном фоне, без уровня позади (если не попросили уровень).
        // Уровень, которого не видно («Ассеты», «Сюжет», «Данные»), тоже закрыт фоном: под
        // фоном сцена замирает — остаётся загруженной, но кадр её не готовится и не
        // рисуется, пока на неё не вернулись.
        let hidden = self.ui.scene_hidden() && !in_view;
        renderer.set_scene_backdrop(if hidden {
            Some(HIDDEN_BACKDROP)
        } else {
            self.ui
                .in_ui_screens()
                .then(|| self.ui.ui_backdrop())
                .flatten()
        });
        let screen = view_rect
            .filter(|_| {
                (self.ui.in_ui_screens() || other_screen.is_some())
                    && renderer.view_rect_supported()
            })
            .and_then(|r| self.ui.ui_layer([r[2] as f32, r[3] as f32]));
        let shown = screen.is_some();
        if shown || self.game_ui_shown {
            let layers: Vec<_> = screen.into_iter().collect();
            if let Err(e) = renderer.set_game_ui(&layers) {
                tracing::warn!("Экран интерфейса не загрузился на видеокарту: {e}");
            }
        }
        self.game_ui_shown = shown;
        // Экраны в мире (монитор на уровне): их просит открытый уровень 3D.
        let wanted = renderer.space_screens();
        if !wanted.is_empty() || self.world_screens.any() {
            let dir = self
                .shape
                .as_ref()
                .and_then(|s| world_screens::ui_dir_for(&s.root));
            let list = match &dir {
                Some(d) => self.world_screens.frame(d, &wanted),
                None => Vec::new(),
            };
            if let Err(e) = renderer.set_world_ui(&list) {
                tracing::warn!("Экраны в мире не загрузились на видеокарту: {e}");
            }
        }
        let size = window.inner_size();
        // В правке и на паузе анимация сцены стоит: кадр тот же, движку меньше работы.
        // Но экран игры на холсте живёт всегда (проверка Б.7): живой фон и свои эффекты
        // букв считает видеокарта по этому же времени.
        let time = self
            .anim
            .tick(clock_runs(self.play == PlayState::Playing, shown));
        match renderer.render([size.width, size.height], time, Some(ui_frame)) {
            Ok(FrameStatus::Presented) => {
                self.frames += 1;
                self.stats_frames += 1;
                if let Some(l) = self.level_loading.as_mut() {
                    l.frames += 1;
                }
                if let Some(t) = renderer.gpu_timings() {
                    self.gpu_ms = Some(t.total_ms);
                    self.gpu_avg.add(t);
                }
                if let Some(s) = self.scenario.as_mut() {
                    s.note_gpu(self.gpu_ms);
                    if let Some(path) = s.shot_path().map(Path::to_path_buf)
                        && let Some(image) = renderer.take_snapshot()
                    {
                        let saved = reyvec_app::snapshot::save_png(&path, &image);
                        s.shot_done(saved.map_err(|e| e.to_string()));
                    }
                }
                let now = Instant::now();
                let since = now.duration_since(self.stats_at);
                if since >= STATS_INTERVAL {
                    let s = since.as_secs_f64();
                    self.fps = f64::from(self.stats_frames) / s;
                    self.frame_ms = s * 1000.0 / f64::from(self.stats_frames.max(1));
                    self.stats_frames = 0;
                    self.stats_at = now;
                    if let Some(avg) = self.gpu_avg.average() {
                        let mut passes: Vec<_> =
                            avg.passes.iter().map(|p| (p.name, p.ms)).collect();
                        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
                        passes.truncate(5);
                        passes.insert(0, ("кадр", avg.total_ms));
                        self.gpu_passes = passes;
                    }
                    self.gpu_avg.clear();
                }
                if let (Some(path), Some(image)) =
                    (self.config.snapshot.clone(), renderer.take_snapshot())
                {
                    match reyvec_app::snapshot::save_png(&path, &image) {
                        Ok(()) => tracing::info!(
                            "Снимок редактора {}×{} сохранён: {}",
                            image.width,
                            image.height,
                            path.display()
                        ),
                        Err(e) => {
                            tracing::error!("Снимок не сохранён: {e}");
                            self.error = Some(AppError::Window(e.to_string()));
                        }
                    }
                    return self.close(event_loop);
                }
                if self.config.max_frames.is_some_and(|max| self.frames >= max) {
                    tracing::info!("Нарисовано {} кадров, закрываю редактор", self.frames);
                    return self.close(event_loop);
                }
                if self
                    .config
                    .max_seconds
                    .is_some_and(|max| self.start.elapsed().as_secs_f64() >= max)
                {
                    tracing::info!("Время вышло, закрываю редактор");
                    return self.close(event_loop);
                }
            }
            Ok(FrameStatus::Skipped) => {}
            Err(e) => return self.fail(event_loop, e.into()),
        }
        self.awake = Awake {
            playing: self.play != PlayState::Edit || self.simulating,
            scenario: self.automated || self.scenario.is_some(),
            live_screen: self.game_ui_shown,
            egui_soon,
            touched: self.last_input.elapsed() < AWAKE_AFTER_INPUT,
            starting: !self.centered || self.start.elapsed() < Duration::from_secs(3),
            loading: self.level_loading.is_some(),
        }
        .keeps_drawing();
        if !self.minimized && self.awake {
            window.request_redraw();
        }
    }

    /// Клавиши и кнопки мыши во время игры — герою.
    fn game_input(&mut self, event: &WindowEvent) {
        if self.play != PlayState::Playing || self.simulating {
            return;
        }
        let Some((input, down, repeat)) = input_of(event) else {
            return;
        };
        if repeat {
            return;
        }
        if self.shape.is_some() || self.ui.in_ui_screens() {
            // Во «Формах» мышь и клавиши — камере подставки, в «Интерфейсе» — экрану,
            // не герою и не уровню.
            return;
        }
        let over_scene = self.ui.viewport_hovered();
        match input {
            Input::Key(_) if self.egui_ctx.egui_wants_keyboard_input() => return,
            // Камера отцеплена: мышью двигают сцену, а не бьют.
            Input::Mouse(_) | Input::Wheel(_) if self.ejected => return,
            Input::Mouse(_) | Input::Wheel(_) if !over_scene && down => return,
            _ => {}
        }
        let Some(action) = self.controls.action_of(input) else {
            // Своё действие сцены (9.13в, Л.6): «фара» на F.
            if let (Some(i), Some(r)) = (self.controls.own_action_of(input), self.engine.as_mut()) {
                r.game_custom(i, down);
                if matches!(input, Input::Wheel(_)) {
                    r.game_custom(i, false);
                }
            }
            return;
        };
        let Some(r) = self.engine.as_mut() else {
            return;
        };
        let aimed = down
            && input.is_mouse()
            && action == reyvec_scene::game::Action::Attack
            && self.controls.attack_toward_cursor();
        if aimed && let Some(logic) = r.scene_logic() {
            logic.press_aimed(action);
        } else {
            r.game_action(action, down);
        }
        if matches!(input, Input::Wheel(_)) {
            r.game_action(action, false);
        }
    }
}

impl ApplicationHandler for Editor {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        match self.create_window(event_loop) {
            Ok(()) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                tracing::info!("Сцена: {}", self.scene_name());
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Сценарий водит мышью и клавишами сам: настоящие ему только мешают.
        if self.scenario.is_some()
            && !matches!(
                event,
                WindowEvent::RedrawRequested
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::CloseRequested
            )
        {
            return;
        }
        let event = match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => WindowEvent::CursorMoved {
                device_id,
                position: self.endless_move(position),
            },
            e => e,
        };
        if !matches!(event, WindowEvent::RedrawRequested) {
            // Касание будит покой: кадры снова идут подряд.
            self.last_input = Instant::now();
            self.awake = true;
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        let mut egui_took = false;
        if let (Some(state), Some(window)) = (self.egui_state.as_mut(), &self.window) {
            egui_took = state.on_window_event(window, &event).consumed;
        }
        self.game_input(&event);
        match event {
            WindowEvent::CloseRequested => self.close_or_ask(event_loop),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if let Some(r) = &mut self.engine {
                    r.resize();
                }
                if let (false, Some(w)) = (self.minimized, &self.window) {
                    w.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                if let Some(r) = &mut self.engine {
                    r.release_game_input();
                }
            }
            // Файлы из проводника Windows: пока их несут и после броска окно должно
            // рисоваться (подсказка, новый файл в списке).
            WindowEvent::HoveredFile(_)
            | WindowEvent::HoveredFileCancelled
            | WindowEvent::DroppedFile(_) => {
                if let (false, Some(w)) = (self.minimized, &self.window) {
                    w.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor = Some(position),
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::MouseWheel { delta, .. }
                if (self.play == PlayState::Edit || self.ejected)
                    && self.ui.viewport_hovered()
                    && !egui_took =>
            {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 50.0,
                };
                // Во «Формах» колесо читает само окно подставки (ui.rs).
                if self.shape.is_none()
                    && let (Some(r), Some(w)) = (self.engine.as_mut(), &self.window)
                {
                    zoom_scene(r, w, self.cursor, steps);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Кадр за кадром держится просьбой перерисовать из конца `redraw`. Windows теряет
        // такую просьбу, пока идёт перенос файлов из проводника, и окно замирало до
        // сворачивания. Здесь цикл просит кадр каждый раз, когда событий больше нет.
        if self.minimized || self.closing {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        // Покой: кадр раз в шаг, чтобы файлы, сохранённые снаружи, автосохранение и
        // фоновые задачи всё же показались; касание будит сразу (`window_event`).
        let due = self.last_frame + IDLE_STEP;
        if !self.awake && Instant::now() < due {
            event_loop.set_control_flow(ControlFlow::WaitUntil(due));
            return;
        }
        event_loop.set_control_flow(if self.awake {
            ControlFlow::Poll
        } else {
            ControlFlow::WaitUntil(Instant::now() + IDLE_STEP)
        });
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

impl Editor {
    /// Курсор без края экрана (`endless.rs`): у края окна переносится на другую сторону,
    /// а интерфейс видит положение «дальше края».
    fn endless_move(&mut self, real: PhysicalPosition<f64>) -> PhysicalPosition<f64> {
        let Some(w) = &self.window else { return real };
        let size = w.inner_size();
        let (shown, warp) = self.endless_cursor.moved(
            [real.x, real.y],
            [f64::from(size.width), f64::from(size.height)],
            self.endless,
        );
        if let Some([x, y]) = warp
            && let Err(e) = w.set_cursor_position(PhysicalPosition::new(x, y))
        {
            tracing::debug!("Курсор не переносится: {e}");
            self.endless = false;
        }
        PhysicalPosition::new(shown[0], shown[1])
    }
}

/// Приближает сцену 2D колесом к точке под мышью.
fn zoom_scene(r: &mut EditorEngine, w: &Window, cursor: Option<PhysicalPosition<f64>>, steps: f64) {
    let at = cursor.map_or(Point::ZERO, |c| to_screen(c, w.inner_size()).to_point());
    let mut camera = r.camera();
    camera.zoom_at(at, ZOOM_STEP.powf(steps));
    r.set_camera(camera);
}

/// Действие с камерой подставки «Форм».
fn shape_camera(shape: &mut shapes::ShapeView, c: ui::ShapeCam) {
    use ui::ShapeCam;
    match c {
        ShapeCam::Orbit(d) => shape.orbit(d.x, d.y),
        ShapeCam::Pan(d) => shape.pan(d.x, d.y),
        ShapeCam::Zoom(steps) => shape.zoom(steps),
        ShapeCam::Fly(dir, dt) => shape.fly(dir, dt),
        ShapeCam::View(a) => shape.view(a),
        ShapeCam::Focus(path) => {
            if !shape.focus(&path) {
                tracing::info!("У этой детали не узнать размер: показываю всю модель");
                shape.view(shapes::ShapeAngle::Overview);
            }
        }
        ShapeCam::Free(on) => shape.set_free(on),
        ShapeCam::Spin(on) => shape.spin = on,
        ShapeCam::Mark(k) => shape.mark(k),
        ShapeCam::Ortho(on) => shape.set_ortho(on),
        ShapeCam::LookFrom(eye, target) => shape.look_from(eye, target),
        ShapeCam::Recall(k) => {
            if !shape.recall(k) {
                tracing::info!("Закладка {} пуста: запомните вид Ctrl+{}", k + 1, k + 1);
            }
        }
    }
}

/// Форма дерева предметов: сколько вложенных у каждого по порядку. Поменялась — значит,
/// предметы добавили, убрали или переставили.
fn shape(file: &reyvec_scene::SceneFile) -> Vec<usize> {
    fn walk(nodes: &[reyvec_scene::NodeDesc], out: &mut Vec<usize>) {
        out.push(nodes.len());
        for n in nodes {
            walk(&n.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&file.nodes, &mut out);
    out
}

/// Текст сцены для движка: без скрытых в редакторе предметов.
fn engine_text(text: &str, hidden: &HashSet<Vec<usize>>) -> String {
    let mut paths: Vec<&Vec<usize>> = hidden
        .iter()
        // Вложенный в скрытого уйдёт вместе с ним.
        .filter(|p| !(1..p.len()).any(|k| hidden.contains(&p[..k])))
        .collect();
    // С конца: вырезанный предмет не сдвигает номера тех, что ещё впереди.
    paths.sort_unstable_by(|a, b| b.cmp(a));
    let mut out = text.to_owned();
    for p in paths {
        match ron_edit::remove_node(&out, p) {
            Ok(t) => out = t,
            Err(e) => tracing::debug!("Скрытый предмет не убран: {e}"),
        }
    }
    out
}

/// Что сделала правка сцены: `changed` — файл поменялся, `now` — записать сразу (не
/// предпросмотр), `select` — что выбрать, `copied` — текст в буфер обмена.
pub(crate) struct DocDone {
    pub changed: bool,
    pub now: bool,
    pub select: Option<Vec<usize>>,
    pub copied: Option<String>,
}

/// Правка сцены из интерфейса (кроме сохранения): то же, что сделает мышка в редакторе.
/// `None` — ничего не вышло (причина в журнале).
pub(crate) fn apply_to_doc(
    doc: &mut SceneDoc,
    action: Action,
    clipboard: Option<&str>,
) -> Option<DocDone> {
    let mut select = None;
    let mut copied = None;
    let structural = |r: Result<Vec<usize>, ron_edit::EditError>,
                      select: &mut Option<Vec<usize>>| match r {
        Ok(p) => {
            *select = Some(p);
            true
        }
        Err(e) => {
            tracing::warn!("Не вышло: {e}");
            false
        }
    };
    let now = match action {
        Action::Copy { path, cut } => {
            match doc.node_text(&path) {
                Ok(t) => {
                    copied = Some(t);
                }
                Err(e) => {
                    tracing::warn!("Не скопировать: {e}");
                    return None;
                }
            }
            if !cut {
                return Some(DocDone {
                    changed: false,
                    now: false,
                    select: None,
                    copied,
                });
            }
            if !structural(doc.delete(&path).map(|()| Vec::new()), &mut select) {
                return None;
            }
            select = None;
            true
        }
        Action::Paste { after, text } => {
            let item = text.or_else(|| clipboard.map(str::to_owned))?;
            let (parent, index) = match after.as_deref().and_then(<[usize]>::split_last) {
                Some((i, p)) => (p.to_vec(), i + 1),
                None => (Vec::new(), usize::MAX),
            };
            if !structural(doc.paste(&item, &parent, index), &mut select) {
                return None;
            }
            true
        }
        Action::MoveMany(moves) => {
            if let Err(e) = doc.move_many(&moves) {
                tracing::warn!("Не выровнять: {e}");
                return None;
            }
            true
        }
        Action::Group(paths) => {
            if !structural(doc.group(&paths), &mut select) {
                return None;
            }
            true
        }
        Action::Ungroup(path) => {
            if !structural(doc.ungroup(&path), &mut select) {
                return None;
            }
            true
        }
        Action::DropAsset { file, at, after } => {
            let prefab = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ron"));
            let item = if prefab {
                let made = std::fs::read_to_string(&file)
                    .map_err(|e| ron_edit::EditError(e.to_string()))
                    .and_then(|t| parts::prefab_item(&t, at));
                match made {
                    Ok(t) => t,
                    Err(e) => {
                        tracing::warn!("Заготовка «{}» не читается: {e}", file.display());
                        return None;
                    }
                }
            } else {
                let dir = doc.dir().unwrap_or(std::path::Path::new(".")).to_owned();
                parts::picture_item(&dir, &file, at)
            };
            let (parent, index) = (Vec::new(), after.map_or(usize::MAX, |p| p[0] + 1));
            if !structural(doc.paste(&item, &parent, index), &mut select) {
                return None;
            }
            true
        }
        Action::Duplicate(path) => {
            if !structural(doc.duplicate(&path), &mut select) {
                return None;
            }
            true
        }
        Action::FoldPart(path) => {
            use crate::editor::part_fold as fold;
            let Some(dir) = doc.dir().map(std::path::Path::to_path_buf) else {
                tracing::warn!("Деталь не свернуть: сцена ещё не сохранена в папку");
                return None;
            };
            let name = doc
                .file()
                .and_then(|f| outline::node_at(f, &path))
                .map(|n| n.name.clone())
                .unwrap_or_default();
            let parts = dir.join(fold::PARTS);
            let base = fold::stem_of(&name);
            let stem = (1..)
                .map(|k| {
                    if k == 1 {
                        base.clone()
                    } else {
                        format!("{base}-{k}")
                    }
                })
                .find(|s| !parts.join(format!("{s}.rpart")).exists())
                .unwrap_or(base);
            let made = fold::fold(doc.text(), &path, &stem);
            let (scene, part) = match made {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!("Деталь не свернуть: {e}");
                    return None;
                }
            };
            let file = parts.join(format!("{stem}.rpart"));
            if let Err(e) = std::fs::create_dir_all(&parts).and_then(|()| disk::write(&file, part))
            {
                tracing::warn!("Деталь не записать в {}: {e}", file.display());
                return None;
            }
            let label = format!("свернуть в деталь{}", doc.quoted_name(&path));
            if let Err(e) = doc.change(label, |_| Ok(scene)) {
                tracing::warn!("Деталь не свернуть: {e}");
                return None;
            }
            select = Some(path);
            true
        }
        Action::UnfoldPart(path) => {
            use crate::editor::part_fold as fold;
            let part = fold::part_of(doc.text(), &path)?;
            let file = reyvec_files::path_of(doc.dir(), &part);
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    tracing::warn!("Деталь «{part}» не прочитать: {e}");
                    return None;
                }
            };
            let label = format!("разобрать деталь{}", doc.quoted_name(&path));
            if let Err(e) = doc.change(label, |t| fold::unfold(t, &path, &text)) {
                tracing::warn!("Деталь не разобрать: {e}");
                return None;
            }
            select = Some(path);
            true
        }
        Action::AcceptPart(part) => {
            doc.accept_part(&part);
            false
        }
        Action::KeepOldPart(part) => {
            use crate::editor::part_fold as fold;
            let old = doc.part_seen(&part).map(str::to_owned)?;
            // `parts/лифт.rpart` → `parts/лифт.v2.rpart`, первое свободное имя.
            let stem = part.strip_suffix(".rpart").unwrap_or(&part).to_owned();
            let mut n = 2;
            let (name, file) = loop {
                let name = format!("{stem}.v{n}.rpart");
                let file = reyvec_files::path_of(doc.dir(), &name);
                if !file.exists() {
                    break (name, file);
                }
                n += 1;
            };
            if let Err(e) = disk::write(&file, &old) {
                tracing::warn!("Старую деталь не записать в {}: {e}", file.display());
                return None;
            }
            let label = format!("оставить копиям старую деталь «{part}»");
            if let Err(e) = doc.change(label, |t| Ok(fold::repoint(t, &part, &name))) {
                tracing::warn!("Копии не перевести на старую деталь: {e}");
                return None;
            }
            doc.part_kept(&part, &name, old);
            tracing::info!("Копии сцены смотрят на старую деталь {name}");
            true
        }
        Action::Delete(path) => {
            if let Err(e) = doc.delete(&path) {
                tracing::warn!("Не удалить: {e}");
                return None;
            }
            true
        }
        Action::Move {
            from,
            parent,
            index,
        } => {
            if !structural(doc.move_node(&from, &parent, index), &mut select) {
                return None;
            }
            true
        }
        Action::AddPart { path, field, item } => {
            let label = format!("новая часть{}", doc.quoted_name(&path));
            let r = doc.change(label, |t| {
                ron_edit::insert_item(t, &path, field, usize::MAX, &item)
            });
            if let Err(e) = r {
                tracing::warn!("Часть не добавилась: {e}");
                return None;
            }
            true
        }
        Action::RemovePart { path, field, index } => {
            let label = format!("удаление части{}", doc.quoted_name(&path));
            if let Err(e) = doc.change(label, |t| ron_edit::remove_item(t, &path, field, index)) {
                tracing::warn!("Часть не убралась: {e}");
                return None;
            }
            true
        }
        Action::Edit { edit, commit } => {
            let done = if commit {
                doc.commit(&edit)
            } else {
                doc.preview(&edit)
            };
            if let Err(e) = done {
                tracing::warn!("Правка не легла в файл сцены: {e}");
                return None;
            }
            commit
        }
        Action::CancelEdit => {
            doc.cancel_preview();
            true
        }
        Action::EndEdit => {
            doc.finish_preview();
            true
        }
        Action::Undo => {
            if !doc.undo() {
                return None;
            }
            true
        }
        Action::Redo => {
            if !doc.redo() {
                return None;
            }
            true
        }
        _ => return None,
    };
    Some(DocDone {
        changed: true,
        now,
        select,
        copied,
    })
}

/// Часы анимации сцены (покачивания, круги, вращения): идут, только пока играют или
/// симулируют. В правке сцена замирает на последнем кадре игры, а движок не пересчитывает
/// движущиеся предметы каждый кадр.
#[derive(Debug)]
struct AnimClock {
    time: f32,
    last: Instant,
}

impl Default for AnimClock {
    fn default() -> Self {
        Self {
            time: 0.0,
            last: Instant::now(),
        }
    }
}

/// Идёт ли время кадра: в игре — всегда, в правке — пока виден экран игры (его живой фон
/// и эффекты букв двигаются по времени), иначе стоит.
fn clock_runs(playing: bool, screen_shown: bool) -> bool {
    playing || screen_shown
}

impl AnimClock {
    /// Время для этого кадра; `running` — идёт ли сейчас время сцены.
    fn tick(&mut self, running: bool) -> f32 {
        // Часы игры: при ровном шаге (Бп.4) — ровно 1/60 с на кадр.
        self.tick_at(clock::now(), running)
    }

    fn tick_at(&mut self, now: Instant, running: bool) -> f32 {
        if running {
            // Долгий кадр (окно тянули, отладчик) не перескакивает анимацию.
            let dt = now
                .saturating_duration_since(self.last)
                .as_secs_f32()
                .min(0.25);
            self.time += dt;
        }
        self.last = now;
        self.time
    }
}

/// Открыть файл программой Windows или показать его в проводнике (`reveal`).
fn open_in_system(path: &std::path::Path, reveal: bool) {
    let started = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut c = std::process::Command::new("explorer.exe");
            // Кавычки вокруг пути — сами: «/select,» должен стоять вне них.
            if reveal {
                c.raw_arg(format!("/select,\"{}\"", path.display()));
            } else {
                c.raw_arg(format!("\"{}\"", path.display()));
            }
            c.spawn()
        }
        #[cfg(not(windows))]
        {
            let target = if reveal {
                path.parent().unwrap_or(path)
            } else {
                path
            };
            std::process::Command::new("xdg-open").arg(target).spawn()
        }
    };
    match started {
        Ok(_) => tracing::info!("Открываю «{}»", path.display()),
        Err(e) => tracing::warn!("Не открыть «{}»: {e}", path.display()),
    }
}

/// Уровень 3D, который читается в своём потоке.
struct LevelLoad {
    rx: std::sync::mpsc::Receiver<shapes::SceneLoad>,
    /// Файл уровня: пока читали, могли открыть другой.
    path: PathBuf,
    since: Instant,
    /// Кадров нарисовано за это время (в журнал).
    frames: u32,
}

/// Плашка «Загружаю уровень» посреди окна сцены, пока уровень 3D читается в фоне.
/// `done`: сколько моделей готово и сколько всего (всего 0 — ещё не считали).
fn loading_plate(ctx: &egui::Context, viewport: Option<egui::Rect>, done: (usize, usize)) {
    let center = viewport.unwrap_or_else(|| ctx.content_rect()).center();
    let text = match done {
        (_, 0) => "Загружаю уровень…".to_owned(),
        (n, total) => format!("Загружаю уровень… моделей {n} из {total}"),
    };
    egui::Area::new(egui::Id::unique("level-loading"))
        .order(egui::Order::Foreground)
        .interactable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(center)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new(text).size(16.0));
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Правку уровня 3D, которую тянут мышью, видно каждый кадр, пока она дешёвая;
    /// дорогая показывается реже, но не реже раза в [`PREVIEW_INTERVAL`].
    #[test]
    fn cheap_level_edits_show_every_frame() {
        assert!(preview_interval(Duration::from_millis(2)) < Duration::from_millis(5));
        assert_eq!(
            preview_interval(Duration::from_millis(20)),
            Duration::from_millis(40)
        );
        assert_eq!(preview_interval(Duration::from_secs(1)), PREVIEW_INTERVAL);
    }

    /// Покой: в правке без касаний и анимаций кадры не идут подряд; любое из дел будит.
    #[test]
    fn idle_editor_stops_drawing_frames_in_a_row() {
        assert!(!Awake::default().keeps_drawing());
        for wake in [
            Awake {
                playing: true,
                ..Awake::default()
            },
            Awake {
                scenario: true,
                ..Awake::default()
            },
            Awake {
                live_screen: true,
                ..Awake::default()
            },
            Awake {
                egui_soon: true,
                ..Awake::default()
            },
            Awake {
                touched: true,
                ..Awake::default()
            },
            Awake {
                starting: true,
                ..Awake::default()
            },
            Awake {
                loading: true,
                ..Awake::default()
            },
        ] {
            assert!(wake.keeps_drawing(), "{wake:?}");
        }
    }

    #[test]
    fn scene_animation_stands_still_while_editing() {
        let mut c = AnimClock::default();
        let t0 = c.last;
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(c.tick_at(at(100), false), 0.0);
        assert!((c.tick_at(at(200), true) - 0.1).abs() < 1e-6);
        assert!((c.tick_at(at(300), true) - 0.2).abs() < 1e-6);
        // Стоп: время замирает и после не прыгает на простой.
        assert!((c.tick_at(at(5000), false) - 0.2).abs() < 1e-6);
        assert!((c.tick_at(at(5100), true) - 0.3).abs() < 1e-6);
    }

    /// Проверка Б.7: живой фон на холсте «Интерфейса» стоял — в правке время кадра не
    /// шло, а видеокарта считает фон по нему. Пока экран виден, время идёт.
    #[test]
    fn the_shown_screen_keeps_its_clock_running_while_editing() {
        assert!(!clock_runs(false, false));
        assert!(clock_runs(false, true));
        assert!(clock_runs(true, false));
    }

    #[test]
    fn hidden_nodes_leave_engine_text() {
        let text = reyvec_scene::EXAMPLE;
        let file = reyvec_scene::SceneFile::parse(text).unwrap();
        let hero = file.nodes.iter().position(|n| n.player.is_some()).unwrap();
        let hidden: HashSet<Vec<usize>> = [vec![0], vec![hero], vec![hero, 0], vec![2]].into();
        let t = engine_text(text, &hidden);
        let f = reyvec_scene::SceneFile::parse(&t).unwrap();
        let gone = if hero == 0 || hero == 2 { 2 } else { 3 };
        assert_eq!(f.nodes.len(), file.nodes.len() - gone);
        assert!(f.nodes.iter().all(|n| n.player.is_none()));
        assert_eq!(shape(&file)[0], file.nodes.len());
    }
}
