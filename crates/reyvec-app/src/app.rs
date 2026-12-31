//! Окно и цикл кадра на winit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reyvec_gpu::{
    DemoScene, FrameStatus, GpuError, GpuFrameTimings, GpuOptions, GpuTimingAverage, Msaa,
    RendererOptions, WindowRenderer,
};
use reyvec_vector::{Camera2D, Point, Vec2};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::controls::{Input, MenuAction, MouseKey, Route, Wheel, schemes};
use crate::panel::{Panel, PanelAction, PanelInfo};
use reyvec_scene::game::Action;

/// Как часто обновлять счётчик кадров в заголовке окна.
const TITLE_INTERVAL: Duration = Duration::from_millis(500);
/// Громкость звуков интерфейса (Вз.6), дБ: тише звуков мира, чтобы щелчки не резали слух.
const UI_SOUND_DECIBELS: f32 = -6.0;

/// Настройки запуска окна.
#[derive(Clone, Debug)]
pub struct AppConfig {
    /// Текст заголовка окна до сведений о видеокарте и FPS.
    pub title: String,
    /// Видеокарта и валидация.
    pub gpu: GpuOptions,
    /// Вертикальная синхронизация.
    pub vsync: bool,
    /// Перезагружать шейдеры после сохранения их файлов.
    pub hot_reload: bool,
    /// Включить замеры для Tracy: программа Tracy сможет подключиться к движку.
    pub tracy: bool,
    /// С какой сцены песочницы начать (клавиши 0–9 переключают).
    pub scene: DemoScene,
    /// Сглаживание сцены (клавиша M переключает). `None`: по видеокарте, 2× на встроенной
    /// и 4× на остальных (задача 4.0).
    pub msaa: Option<Msaa>,
    /// Края при MSAA «как в редакторах» (клавиша G переключает). Дороже обычных: см.
    /// `docs/decisions/0009-vector-layer.md`.
    pub perceptual_edges: bool,
    /// Как рисовать залитые векторные фигуры (клавиша F переключает).
    pub fill: reyvec_gpu::FillMode,
    /// Лупа векторной сцены (клавиша Z переключает).
    pub zoom: bool,
    /// Свои файлы для сцен «SVG», «Motif» и «из файла».
    pub files: reyvec_gpu::UserFiles,
    /// Файл сцены, за которым следить: после сохранения сцена «из файла» обновляется.
    pub scene_file: Option<std::path::PathBuf>,
    /// Файл сцены «3D», за которым следить (7.5): после сохранения сцена обновляется.
    pub space_file: Option<std::path::PathBuf>,
    /// Файл уровня (С.1), если программа открыта с ним: объём и лист из него уже лежат
    /// в `files`, а мир узнаёт отсюда, где лист стоит в объёме.
    pub world: Option<reyvec_scene::WorldFile>,
    /// Главное меню (Пр.4): имя игры из проекта. Игра начинает с экрана `ui/menu.rui`, мир
    /// первой сцены стоит за ним до «Новой игры». `None` — сразу в сцену, как раньше.
    pub main_menu: Option<String>,
    /// Уровень-меню (Кам.3): живой уровень за главным меню — мир идёт, герой стоит.
    /// Выход в главное меню открывает его снова. `None` — меню над первой сценой.
    pub menu_scene: Option<std::path::PathBuf>,
    /// Первая сцена проекта для «Новой игры», когда игра начинает с уровня-меню.
    pub first_scene: Option<std::path::PathBuf>,
    /// Папка проекта игры (Дм.1): её `ui` заменяет одноимённые экраны примера, а
    /// сохранение игры лежит в своей папке `settings/saves/<имя игры>`.
    pub project_dir: Option<std::path::PathBuf>,
    /// Имя игры из проекта (с меню и без): по нему папка сохранений (Дм.1).
    pub game_name: Option<String>,
    /// Закрыть окно после стольких нарисованных кадров (для автопроверок).
    pub max_frames: Option<u64>,
    /// Закрыть окно через столько секунд (для автопроверок).
    pub max_seconds: Option<f64>,
    /// Открыть окно развёрнутым на весь экран (замер Дм.0 — в размере, как у игрока).
    pub maximized: bool,
    /// Игра для игрока (Дм.8а): без панели счётчиков, консоли, служебных клавиш
    /// песочницы (сцены, F1, N, M, G, Y, Q, колесо камеры) и FPS в заголовке. Остаются
    /// клавиши игры, меню, F5/F9 (сохранить и загрузить игру) и F12 (снимок кадра).
    pub player: bool,
    /// Разговор останавливает мир (Дм.8д, правило проекта `talk_pauses_world`): пока на
    /// экране разговор, логика сцены на паузе, как под меню.
    pub talk_pauses_world: bool,
    /// Новелла (Нв.6, `novel` в project.ron): первый диалог. «Новая игра» начинает его,
    /// конец сюжета открывает главное меню.
    pub novel: Option<String>,
    /// Проект — приложение (витрина UI): сразу его экран, окно своего размера, мира нет.
    pub app: Option<reyvec_files::project::ProjectApp>,
    /// Сценарий (файл с шагами и папка для итогов): игра играет сама и закрывается.
    pub scenario: Option<(std::path::PathBuf, std::path::PathBuf)>,
    /// Ровный шаг (Бп.1, `--fixed-fps N`): каждый кадр — ровно 1/N секунды игры, логика
    /// шагает с кадрами шаг в шаг. Без vsync игра идёт так быстро, как рисует видеокарта.
    pub fixed_fps: Option<u32>,
    /// Без звука (Бп.1, быстрый прогон): ускоренная игра звучала бы кашей.
    pub mute: bool,
    /// Окно не показывается (Бп.2, прогон без окна): кадры рисуются как обычно, только
    /// на экране их нет.
    pub hidden: bool,
    /// Сразу открыть окно «Эффекты экрана» (Эф.1): `all` — все плитками, имя файла
    /// эффекта (`ogon`) — он на всё окно.
    pub fx_lab: Option<String>,
    /// Записать кадры в ролик `.avi` (Рл.1). Нужен ровный шаг: иначе ролик шёл бы рывками.
    /// Для `.mp4` и `.webm` сначала пишется `.avi` рядом, после прогона его пережимает
    /// ffmpeg (Рл.3).
    pub movie: Option<std::path::PathBuf>,
}

/// Итог работы окна.
#[derive(Clone, Debug, Default)]
pub struct RunSummary {
    /// Сколько кадров нарисовано и показано.
    pub frames: u64,
    /// Название видеокарты.
    pub adapter: String,
    /// Средний FPS за всё время.
    pub average_fps: f64,
    /// Сколько в среднем видеокарта тратила на кадр и каждый проход (если умеет замерять).
    pub gpu: Option<GpuFrameTimings>,
    /// Ровность кадров (Дм.0): обычный, 1 % худших и худший кадр.
    pub pace: Option<crate::PaceSummary>,
    /// Сценарий: `Some(удался ли)`; `None` — его не было или окно закрыли раньше конца.
    pub scenario: Option<bool>,
}

/// Ошибки запуска окна.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// Ошибка системы окон.
    #[error("окно: {0}")]
    Window(String),
    /// Сценарий не прочитался.
    #[error("сценарий: {0}")]
    Scenario(String),
    /// Ошибка видеокарты.
    #[error(transparent)]
    Gpu(#[from] GpuError),
}

/// Открывает окно и рисует кадры, пока окно не закроют (или не будет нарисовано `max_frames`).
pub fn run(config: AppConfig) -> Result<RunSummary, AppError> {
    run_with(config, None)
}

/// Как [`run`], но с опытами песочницы (шаг Д.7б): клавиши демо-сцен, замеры.
pub fn run_with(
    config: AppConfig,
    lab: Option<Box<dyn crate::Lab>>,
) -> Result<RunSummary, AppError> {
    // Готовые кирпичи и тени моделей из файлов — в кэше на диске (вторая загрузка
    // большой сцены — без пересчёта).
    reyvec_sdf::bake_cache::use_default();
    if config.tracy {
        // Клиент Tracy живёт до конца процесса: остановить его безопасно нельзя, пока
        // хоть один поток пишет замеры. Он ждёт подключения только с этого компьютера.
        let _ = tracy_client::Client::start();
        tracing::info!(
            "Tracy: замеры доступны. Откройте Tracy 0.14.1 и нажмите Connect (адрес 127.0.0.1)"
        );
    }
    let scenario = match &config.scenario {
        Some((file, out)) => {
            crate::controls::keep_settings_in(out.join("settings"));
            Some(crate::scenario::Scenario::open(file, out).map_err(AppError::Scenario)?)
        }
        None => None,
    };
    let event_loop = EventLoop::new().map_err(|e| AppError::Window(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut game = crate::GameHost::new();
    // Ролик (Рл.1) пишется кадр в кадр: без ровного шага он шёл бы рывками.
    if let Some(fps) = config.fixed_fps.or(config.movie.is_some().then_some(60)) {
        crate::clock::set_fixed(fps);
        game.set_lockstep(true);
        tracing::info!("Ровный шаг: кадр — 1/{fps} секунды игры, логика идёт с кадрами");
    }
    if let Some(world) = config.world.clone() {
        game.set_world(world);
    }
    let main_menu = config.main_menu.clone();
    let menu_live = config.menu_scene.is_some();
    let app_screen = config.app.as_ref().map(|a| {
        (
            a.screen.clone(),
            config.game_name.clone().unwrap_or_default(),
        )
    });
    let project_dir = config.project_dir.clone();
    let fx_lab = config.fx_lab.clone();
    let save_path = game_save_path(config.game_name.as_deref());
    let first_level_name = config
        .scene_file
        .as_deref()
        .map(|p| level_title(p, &std::fs::read_to_string(p).unwrap_or_default()))
        .unwrap_or_default();
    // Настройки игрока прошлого запуска: громкости (Пр.4), размер интерфейса и
    // скорость текста (ТК.6).
    // Ролик (Рл.2): звук не в звуковую карту, а в ролик, по часам игры.
    let mut audio = if config.movie.is_some() {
        reyvec_audio::Audio::offline(true)
    } else if config.mute {
        reyvec_audio::Audio::silent(true)
    } else {
        reyvec_audio::Audio::new(true)
    };
    let (sound_keeper, saved) = crate::sound::SoundKeeper::open(
        crate::controls::controls_path().with_file_name("player.ron"),
        crate::sound::SoundFile::of(
            &audio.stats(),
            1.0,
            crate::story_screen::TYPE_SPEED,
            false,
            (false, crate::story_screen::AUTO_BASE.as_secs_f32()),
        ),
    );
    if let Some(saved) = saved {
        saved.apply(&mut audio);
    }
    let mut app = App {
        config,
        window: None,
        renderer: None,
        game,
        panel: None,
        ime: (false, None),
        last_snapshot: None,
        saving: Vec::new(),
        error: None,
        start: Instant::now(),
        game_start: crate::clock::now(),
        frames: 0,
        trace: std::env::var_os("REYVEC_TRACE_HERO").map(|_| HeroTrace::default()),
        stats: FrameStats::new(Instant::now()),
        gpu_total: GpuTimingAverage::default(),
        pace: crate::frame_pace::FramePace::default(),
        level_name: first_level_name.clone(),
        level_coins_from: 0,
        level_time: 0.0,
        level_coins: [0, 0],
        game_total: crate::rui_demo::GameTotal::default(),
        level_done: None,
        level_go: false,
        hero_dead: false,
        game_finished: false,
        load_checkpoint: false,
        minimized: false,
        closing: false,
        closed_at: None,
        cursor: None,
        dragging: false,
        grabbing: false,
        debug_on: false,
        hand_cursor: false,
        save_reply: None,
        replay_reply: None,
        own_actions: std::sync::Arc::default(),
        sound_events: reyvec_frame::EventCursor::default(),
        voice_seen: 0,
        menu_seen: 0,
        menu_was_shown: true,
        sound_notes: crate::sound::SoundNotes::default(),
        speech: reyvec_audio::speech::Speech::new(),
        scene_watcher: None,
        travel: None,
        travel_done: None,
        new_game: false,
        new_chapter: None,
        new_scene: None,
        novel_busy: false,
        live_scene: None,
        story_lang: String::new(),
        extras_fresh: false,
        items: None,
        hero_levels: None,
        world_map: None,
        floor: None,
        puzzle: None,
        // Профиль игрока (Жн.1): переживает новую игру и загрузку.
        profile: std::fs::read_to_string(save_path.with_file_name(PROFILE_FILE))
            .ok()
            .and_then(|t| {
                reyvec_script::progress::profile_from_text(&t)
                    .map_err(|e| tracing::warn!("{e}"))
                    .ok()
            })
            .unwrap_or_default(),
        load_game: false,
        load_slot: None,
        save_slot: None,
        loading_coins: None,
        scene_file_label: None,
        space_watcher: None,
        space_file_label: None,
        space_files: Vec::new(),
        space_file_names: Vec::new(),
        space_file_now: None,
        modifiers: ModifiersState::empty(),
        gamepads: crate::gamepad::Gamepads::new(),
        game_ui: {
            let mut ui = crate::game_ui::GameUi::new();
            // Что игрок открыл в прошлых играх (Нв.5).
            if let Ok(text) = std::fs::read_to_string(
                save_path.with_file_name(reyvec_story::extras::Unlocked::FILE),
            ) {
                ui.set_unlocked(reyvec_story::extras::Unlocked::parse(&text));
            }
            ui
        },
        rui_demo: {
            let mut ui = crate::rui_demo::RuiDemo::new();
            if let Some(saved) = saved {
                ui.set_player_look(saved.ui_scale, saved.text_speed, saved.speech);
                ui.set_story_prefs(saved.skip_all, saved.auto_delay);
            }
            if let Some(dir) = &project_dir {
                ui.set_project(dir);
            }
            if let Some((screen, name)) = &app_screen {
                ui.set_app(screen, name);
            } else if let Some(name) = &main_menu {
                ui.set_main_menu(name);
                ui.set_menu_live(menu_live);
                ui.set_saved(save_path.is_file());
                if let Some(dir) = save_path.parent() {
                    ui.set_saves(crate::save_slots::read_all(dir));
                }
            }
            if let Some(which) = &fx_lab {
                ui.fx_lab.open_with(which);
            }
            ui
        },
        audio,
        sound_keeper,
        fly: crate::fly::Fly::default(),
        close_up: None,
        shots: crate::shots::Shots::default(),
        play_camera: None,
        hand: crate::close_up::Hand::default(),
        last_frame: crate::clock::now(),
        lab,
        scenario,
        scenario_ok: None,
        acting: false,
        movie: None,
        movie_sound: Vec::new(),
        sound_frames: 0,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| AppError::Window(e.to_string()))?;
    app.finish_movie();
    for handle in app.saving.drain(..) {
        let _ = handle.join();
    }
    if let Some(e) = app.error.take() {
        return Err(e);
    }
    let end = app.closed_at.unwrap_or_else(Instant::now);
    let seconds = end.duration_since(app.start).as_secs_f64();
    Ok(RunSummary {
        frames: app.frames,
        adapter: app.stats.adapter.clone(),
        average_fps: if seconds > 0.0 {
            app.frames as f64 / seconds
        } else {
            0.0
        },
        gpu: app.gpu_total.average(),
        pace: app.pace.summary(),
        scenario: app.scenario_ok,
    })
}

struct App {
    config: AppConfig,
    // Рендерер держит своё Arc на окно, так что порядок полей здесь не опасен.
    renderer: Option<WindowRenderer>,
    /// Игра (Д.3в): мир сцен живёт у программы, графика видит его через розетку.
    game: crate::GameHost,
    panel: Option<Panel>,
    window: Option<Arc<Window>>,
    /// IME окна включён для поля ввода интерфейса (И.10в) и где его курсор.
    ime: (bool, Option<[f32; 4]>),
    /// Имя файла последнего снимка кадра (для панели).
    last_snapshot: Option<String>,
    /// Потоки, которые пишут снимки: перед выходом ждём их, иначе файл оборвётся.
    saving: Vec<std::thread::JoinHandle<()>>,
    error: Option<AppError>,
    start: Instant,
    /// Начало по часам игры (Бп.1): с ровным шагом они идут кадрами, а не в жизни.
    game_start: Instant,
    frames: u64,
    /// След героя для автопроверок (`REYVEC_TRACE_HERO`): раз в секунду в журнал.
    trace: Option<HeroTrace>,
    stats: FrameStats,
    /// Замеры видеокарты за всё время работы окна.
    gpu_total: GpuTimingAverage,
    /// Длительности показанных кадров для итога (Дм.0).
    pace: crate::frame_pace::FramePace,
    /// Нынешний уровень для экранов (Дм.5): название и сколько монет было на входе.
    level_name: String,
    level_coins_from: u32,
    /// Сколько секунд шёл мир на этом уровне (Дм.8т, `game.level.time`).
    level_time: f64,
    /// Монеты нынешнего уровня [взято, всего] с прошлого кадра (Дм.8х).
    level_coins: [u32; 2],
    /// Итог пройденных уровней этой игры (Дм.8х): титры показывают его.
    game_total: crate::rui_demo::GameTotal,
    /// Герой дошёл до финиша уровня: переход ждёт «Дальше» (`game.next_level()`).
    level_done: Option<std::sync::Arc<reyvec_scene::Travel>>,
    level_go: bool,
    /// Герой повержен в игре с проектом (Дм.5): мир стоит до «С флажка» или «В меню».
    hero_dead: bool,
    /// Игра пройдена (Дм.5): финиш без `to` в последнем уровне, на экране титры.
    game_finished: bool,
    load_checkpoint: bool,
    minimized: bool,
    /// Окно уже попросили закрыть. На Windows цикл событий завершается не сразу (например,
    /// пока край окна держат мышкой), поэтому после этого кадры больше не рисуем.
    closing: bool,
    /// Когда окно попросили закрыть: до этого момента считаем средний FPS.
    closed_at: Option<Instant>,
    /// Где сейчас мышь в окне (пиксели).
    cursor: Option<PhysicalPosition<f64>>,
    /// Левая кнопка мыши зажата над сценой: движение мыши двигает камеру.
    dragging: bool,
    /// Q зажата в сцене из файла: мышь тащит тело (6.13).
    grabbing: bool,
    /// Отладочный показ физики и логики (9.19, F6, «физика» в консоли).
    debug_on: bool,
    /// Курсор окна — рука (Жн.14): мышь над «Местом» у героя по щелчку.
    hand_cursor: bool,
    /// Ждём ответа потока логики на F5 или F9 (9.12).
    save_reply: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Ответ потока логики на «запись» в консоли (Дт.2).
    replay_reply: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Свои действия игры, клавиши которых уже назначены (9.13в): меняются со сценой.
    own_actions: std::sync::Arc<Vec<reyvec_scene::GameActionDesc>>,
    /// Докуда звук и интерфейс прочитали события игры (Д.6): берёт их из снимка мира
    /// сам, у частиц в графике свой счёт.
    sound_events: reyvec_frame::EventCursor,
    /// Номер реплики, голос которой уже отправлен звуку (Зв.5).
    voice_seen: u64,
    /// Просьбы главного меню из скриптов мира, которые уже исполнены (`scene.menu`, Нв.2).
    menu_seen: u32,
    /// Главное меню было на экране в прошлом кадре: снова открылось — уровень-меню
    /// (Кам.3) встаёт на место игры.
    menu_was_shown: bool,
    /// Настройки импорта звуков (Зв.6): записки `.rset` рядом с файлами.
    sound_notes: crate::sound::SoundNotes,
    /// Голос озвучки текста (ТК.10).
    speech: reyvec_audio::speech::Speech,
    /// Слежка за файлом сцены (5.1) и его путь для панели.
    scene_watcher: Option<reyvec_scene::SceneWatcher>,
    /// Идущий переход между уровнями (Пр.2): куда, с какого момента и открыт ли уже
    /// новый уровень (до него экран темнеет, после — светлеет).
    travel: Option<(std::sync::Arc<reyvec_scene::Travel>, Instant, bool)>,
    /// Последняя выполненная просьба перехода: если уровень не открылся, она остаётся в
    /// старом мире, и повторять её каждый кадр не нужно.
    travel_done: Option<std::sync::Arc<reyvec_scene::Travel>>,
    /// «Новая игра» главного меню (Пр.4) нажата: первую сцену откроет начало кадра.
    new_game: bool,
    /// «Выбор главы» (Нв.5): новая игра сразу с этого диалога.
    new_chapter: Option<String>,
    /// Новая игра с этой сцены проекта, а не с первой (плитка «Витрины», Жн).
    new_scene: Option<String>,
    /// Новелла (Нв.6): в прошлом кадре шёл разговор.
    novel_busy: bool,
    /// Живой фон, который уже открыт миром (Нв.6).
    live_scene: Option<String>,
    /// Язык сюжета, отданный в прошлом кадре (Нв.10): сменился — главное меню заново
    /// получает «Дополнительно» (экраны с новым языком читаются заново).
    story_lang: String,
    /// «Дополнительно» в главном меню показывает свежее (Нв.5): сбрасывается, когда меню
    /// закрыто или открылось новое.
    extras_fresh: bool,
    /// Профиль игрока (Жн.1, `profile.*` скриптов): последняя записанная копия.
    profile: reyvec_script::progress::Values,
    /// Предметы проекта (Жн.2) для окна «Вещи» (Жн.6): читаются при первой нужде и
    /// заново на «Новой игре».
    items: Option<Vec<reyvec_scene::reyvec_data_items::Item>>,
    /// Уровни героя проекта (Иг.6) для полоски опыта; читаются раз на игру.
    hero_levels: Option<Vec<reyvec_scene::progression::Level>>,
    /// Карта мира проекта (Жн.8): строится при первой нужде.
    world_map: Option<reyvec_scene::world_map::WorldMap>,
    /// Уровень-задачка (Жн.11): из поля `puzzle` открытого уровня.
    puzzle: Option<reyvec_scene::PuzzleDesc>,
    /// Этаж по зерну (Жн.10), его граф для карты и комната, где герой.
    floor: Option<(
        reyvec_scene::floor::Floor,
        reyvec_scene::world_map::WorldMap,
        usize,
    )>,
    /// «Продолжить» главного меню с сохранения (Пр.5): загрузит начало кадра.
    load_game: bool,
    /// Ячейку сохранения (Нв.3в) загрузить в следующем кадре.
    load_slot: Option<usize>,
    /// Сохранить игру в эту ячейку в следующем кадре.
    save_slot: Option<usize>,
    /// Монеты из сохранения игры, пока оно загружается.
    loading_coins: Option<u32>,
    scene_file_label: Option<String>,
    /// Слежка за файлом сцены «3D» (7.5) и его путь для панели.
    space_watcher: Option<reyvec_scene::SceneWatcher>,
    space_file_label: Option<String>,
    /// Файлы сцен «3D» папки текущего: пути, названия для панели и какой открыт.
    space_files: Vec<std::path::PathBuf>,
    space_file_names: Vec<String>,
    space_file_now: Option<usize>,
    /// Зажатые Shift, Ctrl и другие (для Shift+U).
    modifiers: ModifiersState,
    /// Геймпады (6.3).
    gamepads: crate::gamepad::Gamepads,
    /// Игровой интерфейс и настройка клавиш (6.10б).
    game_ui: crate::game_ui::GameUi,
    /// Экран интерфейса игры из `ui/demo.rui` (И.1–И.2а): F3 — показать, F4 — тема.
    rui_demo: crate::rui_demo::RuiDemo,
    /// Звук (6.7): звуки событий игры и музыка.
    audio: reyvec_audio::Audio,
    /// Пишет настройки игрока (громкости, размер интерфейса, скорость текста) в
    /// `settings/player.ron`, когда их перестали менять (Пр.4, ТК.6).
    sound_keeper: crate::sound::SoundKeeper,
    /// Полёт камерой в сцене «3D» (7.1) и время прошлого кадра для шага полёта.
    fly: crate::fly::Fly,
    /// «Поднести к лицу» (И.7в): камера сцены «3D» у экрана в мире или в пути.
    close_up: Option<crate::close_up::CloseUp>,
    /// Камеры уровня (Кам.1): какая показывает кадр и переход между ними.
    shots: crate::shots::Shots,
    /// Камера игры (за плечом или полёт), пока кадр показывает камера уровня: она живёт
    /// отдельно и снова встаёт в кадр, когда камера уровня выключится.
    play_camera: Option<reyvec_sdf::Camera3D>,
    /// Телефон в руке (И.7г).
    hand: crate::close_up::Hand,
    last_frame: Instant,
    /// Идущее сравнение поля расстояний (7.10) и отчёт последнего.
    /// Опыты песочницы (Д.7б): у игры их нет.
    lab: Option<Box<dyn crate::Lab>>,
    /// Сценарий, который играет вместо человека, и чем он кончился.
    scenario: Option<crate::scenario::Scenario>,
    scenario_ok: Option<bool>,
    /// Событие окна сейчас придумал сценарий, а не человек.
    acting: bool,
    /// Запись ролика (Рл.1): начинается с первым снятым кадром, его размером.
    movie: Option<reyvec_video::Recorder>,
    /// Звук ролика (Рл.2), который ещё не отдан записи: она начинается с первым снятым
    /// кадром, а звук идёт с первого нарисованного.
    movie_sound: Vec<f32>,
    /// Сколько отсчётов звука ролика уже снято (на канал).
    sound_frames: u64,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: AppError) {
        // Сообщение выведет тот, кто вызвал run(), здесь только запоминаем ошибку.
        self.error = Some(error);
        self.close(event_loop);
    }

    /// Просит закрыть окно. Повторные вызовы ничего не делают.
    fn close(&mut self, event_loop: &ActiveEventLoop) {
        if !self.closing {
            self.closed_at = Some(Instant::now());
        }
        self.closing = true;
        event_loop.exit();
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        // Приложение задаёт своё окно (витрина UI): размер и можно ли его тянуть.
        let size = self
            .config
            .app
            .as_ref()
            .and_then(|a| a.size)
            .map_or([1280.0, 720.0], |[w, h]| [f64::from(w), f64::from(h)]);
        let resizable = self.config.app.as_ref().is_none_or(|a| a.resizable);
        let attributes = Window::default_attributes()
            .with_title(&self.config.title)
            .with_inner_size(LogicalSize::new(size[0], size[1]))
            .with_min_inner_size(LogicalSize::new(160.0, 120.0))
            .with_resizable(resizable)
            .with_maximized(self.config.maximized)
            // Сценарий не отбирает клавиатуру у программы, в которой работает человек.
            .with_active(self.scenario.is_none() && !self.config.hidden)
            .with_visible(!self.config.hidden);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| AppError::Window(e.to_string()))?,
        );
        if self.scenario.is_some() {
            crate::desktop::send_away(&window);
        }
        let size = window.inner_size();
        let mut renderer = WindowRenderer::new(
            window.clone(),
            [size.width, size.height],
            &RendererOptions {
                gpu: self.config.gpu.clone(),
                vsync: self.config.vsync,
                hot_reload: self.config.hot_reload,
                files: self.config.files.clone(),
            },
        )?;
        // Имя первого уровня — для памяти уровней и сохранения игры (Пр.5).
        if let Some(first) = &self.config.scene_file {
            self.game.flat.name_level(&level_key(first));
        }
        // Первые файлы сцен читает игра, графика получает готовое (Д.7в). Окно, где
        // сидит человек, открывается сразу, а большая сцена «3D» дочитывается в фоне и
        // уходит на видеокарту понемногу, не останавливая кадры; сценарий и замер (кадры,
        // секунды) получают всё до первого кадра, как раньше.
        let measured = self.scenario.is_some()
            || self.config.hidden
            || self.config.max_frames.is_some()
            || self.config.max_seconds.is_some();
        renderer.set_background_uploads(!measured);
        if measured {
            self.game.start(&mut renderer);
        } else {
            self.game.start_in_background(&mut renderer);
        }
        self.stats.adapter = renderer.adapter().name.clone();
        self.stats.mode = renderer.present_mode_name();
        tracing::info!(
            "Окно открыто: {}×{}, {}. Esc закрывает окно",
            size.width,
            size.height,
            self.stats.mode
        );
        if renderer.shaders_hot_reload() {
            tracing::info!("Перезагрузка шейдеров включена");
        }
        tracing::info!("Панель счётчиков: F1 показывает и прячет");
        if let Some(path) = &self.config.scene_file {
            match reyvec_scene::SceneWatcher::new(path) {
                Ok(w) => {
                    self.scene_file_label = Some(w.path().display().to_string());
                    self.scene_watcher = Some(w);
                }
                Err(e) => {
                    tracing::warn!("Не удалось следить за файлом сцены {}: {e}", path.display())
                }
            }
        }
        if let Some(path) = &self.config.space_file {
            self.space_files = space_files_beside(path);
            self.space_file_names = self
                .space_files
                .iter()
                .map(|p| space_file_name(p))
                .collect();
            self.space_file_now = self.space_files.iter().position(|p| same_file(p, path));
            match reyvec_scene::SceneWatcher::with_models(path) {
                Ok(w) => {
                    self.space_file_label = Some(w.path().display().to_string());
                    self.space_watcher = Some(w);
                }
                Err(e) => {
                    tracing::warn!(
                        "Не удалось следить за файлом сцены 3D {}: {e}",
                        path.display()
                    )
                }
            }
        }
        self.panel = Some(Panel::new(&window));
        // Игроку панель счётчиков не показывается (и F1 её не откроет). Сценарию тоже: она
        // закрыла бы кнопки меню от его мыши и попала в снимки.
        if (self.config.player || self.scenario.is_some())
            && let Some(panel) = self.panel.as_mut()
        {
            panel.toggle();
        }
        self.window = Some(window);
        let mut renderer = renderer;
        renderer.set_scene(self.config.scene);
        let default_msaa = renderer.msaa_default();
        let msaa = self.config.msaa.unwrap_or(default_msaa);
        if self.config.msaa.is_none() {
            tracing::info!(
                "Сглаживание по умолчанию для видеокарты «{}» ({}): {}. Клавиша M меняет, --msaa задаёт при запуске",
                renderer.adapter().name,
                renderer.adapter().kind,
                default_msaa.title()
            );
        }
        renderer.set_msaa(msaa);
        tracing::info!(
            "Разрешение 3D по умолчанию для видеокарты «{}»: {}",
            renderer.adapter().name,
            renderer.space_scale().title()
        );
        tracing::info!(
            "2.5D-вид по умолчанию для этой видеокарты рисуется: {}",
            renderer.level_render().title()
        );
        renderer.settings_mut().perceptual_edges = self.config.perceptual_edges;
        renderer.settings_mut().fill = self.config.fill;
        renderer.set_zoom(self.config.zoom);
        if self.config.movie.is_some() && !renderer.set_recording(true) {
            tracing::warn!("Эта видеокарта не умеет копировать картинку окна: ролика не будет");
        }
        self.renderer = Some(renderer);
        self.start = Instant::now();
        self.game_start = crate::clock::now();
        self.stats.last_title = self.start;
        self.stats.frames_since_title = 0;
        Ok(())
    }

    /// Выполняет просьбу с панели или с клавиатуры.
    fn apply(&mut self, action: PanelAction) {
        let Some(r) = self.renderer.as_mut() else {
            return;
        };
        match action {
            PanelAction::Scene(scene) => {
                self.fly.release();
                r.set_scene(scene);
                tracing::info!("Сцена: {}", scene.title());
            }
            PanelAction::SpaceFile(i) => {
                let Some(path) = self.space_files.get(i).cloned() else {
                    return;
                };
                if self.open_space_file(&path) {
                    self.space_file_now = Some(i);
                }
            }
            PanelAction::Msaa(msaa) => r.set_msaa(msaa),
            PanelAction::LoadPicture(background) => {
                tracing::info!(
                    "Картина: {}",
                    if background {
                        "в фоне"
                    } else {
                        "в кадре"
                    }
                );
                r.load_picture(background);
            }
            PanelAction::CompactScene(on) => {
                if r.compact_scene_supported() {
                    r.set_compact_scene(on);
                } else {
                    tracing::info!("Компактный кадр сцены эта видеокарта не умеет");
                }
            }
            PanelAction::PerceptualEdges(on) => {
                r.settings_mut().perceptual_edges = on;
                tracing::info!(
                    "Края при MSAA: {}",
                    if on {
                        "как в редакторах"
                    } else {
                        "физически точные"
                    }
                );
            }
            PanelAction::Fill(fill) => {
                r.settings_mut().fill = fill;
                tracing::info!("Заливка векторных фигур: {}", fill.label());
            }
            PanelAction::Zoom(on) => {
                r.set_zoom(on);
                tracing::info!("Лупа векторной сцены: {}", if on { "×8" } else { "выкл" });
            }
            PanelAction::LightField(on) => {
                r.settings_mut().light_field = on;
                tracing::info!(
                    "Свет: линии фона по {}",
                    if on {
                        "полю из картинки (jump flooding)"
                    } else {
                        "точному полю"
                    }
                );
            }
            PanelAction::FxLab => self.rui_demo.fx_lab.toggle(),
            PanelAction::Glow(on) => {
                r.settings_mut().glow = on;
                tracing::info!(
                    "Свечение и мягкие пересветы: {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::SpaceSmooth(on) => {
                r.settings_mut().space_smooth = on;
                tracing::info!("Сглаживание 3D: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::SpaceTriangles(on) => {
                r.settings_mut().space_triangles = on;
                tracing::info!(
                    "Режим 3D: {}",
                    if on {
                        "треугольники (сетки из форм)"
                    } else {
                        "лучи"
                    }
                );
            }
            PanelAction::PostAa(on) => {
                r.settings_mut().post_aa = on;
                tracing::info!(
                    "Сглаживание 3D: {}",
                    if on {
                        "по картинке"
                    } else {
                        "лучами"
                    }
                );
            }
            PanelAction::SpaceFree(on) => {
                r.settings_mut().space_free = on;
                tracing::info!("Длинный шаг в пустоте: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::SpaceRt(on) => {
                r.settings_mut().space_rt = on;
                tracing::info!("Тени через RT-ядра: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ModelRtShadows(on) => {
                r.settings_mut().model_rt_shadows = on;
                tracing::info!(
                    "Тени моделей через RT-ядра: {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::TensorBench(on, size) => {
                r.settings_mut().tensor_bench = (on, size);
                tracing::info!(
                    "Замер фильтра: {}, размер {size}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::ShadowReuse(on) => {
                r.settings_mut().shadow_reuse = on;
                tracing::info!(
                    "Тени из прошлого кадра: {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::SunCache(on) => {
                r.settings_mut().sun_cache = on;
                tracing::info!("Кэш солнца: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::SpaceBoxes(on) => {
                r.settings_mut().space_boxes = on;
                tracing::info!(
                    "Сетка отсева 3D: {}",
                    if on {
                        "по коробкам"
                    } else {
                        "по шарам"
                    }
                );
            }
            PanelAction::EdgeCreases(on) => {
                r.settings_mut().edge_creases = on;
                tracing::info!(
                    "Края 3D: складки без доп. лучей {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::Reflections(on) => {
                r.settings_mut().reflections = on;
                tracing::info!("Отражения 3D {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::Glossy(on) => {
                r.settings_mut().glossy = on;
                tracing::info!("Размытые отражения 3D {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathLive(on) => {
                r.settings_mut().path.live = on;
                tracing::info!("Качество 3D {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathDenoise(on) => {
                r.settings_mut().path.denoise = on;
                tracing::info!("Шумодав 3D {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathGi(on) => {
                r.settings_mut().path.gi = on;
                tracing::info!("ReSTIR GI {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathGiQuarter(on) => {
                r.settings_mut().path.gi_quarter = on;
                tracing::info!(
                    "ReSTIR GI: отскок у 1 из 4 {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::PathCache(on) => {
                r.settings_mut().path.cache = on;
                tracing::info!("Кэш света {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathRestir(on) => {
                r.settings_mut().path.restir = on;
                tracing::info!("ReSTIR DI {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PathRef(on) => {
                r.settings_mut().path.enabled = on;
                tracing::info!("Эталон 3D {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ModelClusters(on) => {
                r.settings_mut().model_clusters = on;
                tracing::info!("Кусочки моделей {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ModelClustersAuto(on) => {
                r.settings_mut().model_clusters_auto = on;
                tracing::info!(
                    "Кусочки моделей {}",
                    if on {
                        "только в больших сценах"
                    } else {
                        "всегда"
                    }
                );
            }
            PanelAction::SpaceFsr1(on) => {
                r.settings_mut().space_fsr1 = on;
                tracing::info!("Растяжение FSR 1 {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::SpaceRcas(on) => {
                r.settings_mut().space_rcas = on;
                tracing::info!("Резкость RCAS {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ModelOcclusion(on) => {
                r.settings_mut().model_occlusion = on;
                tracing::info!("Отсев закрытых моделей {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ObjectBoxes(on) => {
                r.settings_mut().space_object_boxes = on;
                tracing::info!(
                    "Коробки предметов в шаге луча {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::SplitParts(on) => {
                reyvec_sdf::shape3d::SPLIT_PARTS.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!(
                    "Детали моделей — отдельные предметы {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::BrickLists(on) => {
                reyvec_sdf::brick_lists::BRICK_LISTS
                    .store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!(
                    "Тяжёлые модели кирпичами со списками {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::SolidMaterials(on) => {
                reyvec_sdf::solid_material::SOLID_MATERIALS
                    .store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("Материалы Matsynth {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::PartBounds(on) => {
                reyvec_sdf::shape3d::PART_BOUNDS.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!(
                    "Границы частей внутри моделей {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::BrickShadows(on) => {
                r.settings_mut().plane_shadows = !on;
                tracing::info!(
                    "Тени моделей: кирпич поля {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::ModelShadowMaps(on) => {
                r.settings_mut().model_shadow_maps = on;
                tracing::info!("Тени моделей картами {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::EdgeShadowReuse(on) => {
                r.settings_mut().edge_shadow_reuse = on;
                tracing::info!(
                    "Края 3D: точные тени только у границы тени {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::EdgeFar(on) => {
                r.settings_mut().set_edge_far_on(on);
                tracing::info!(
                    "Края 3D: два луча вдали {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::EdgeProbe(probe) => {
                r.settings_mut().edge_probe = probe;
                tracing::info!("Замер краёв 3D: {}", probe.title());
            }
            PanelAction::SpaceCounters(on) => {
                r.settings_mut().space_counters = on;
                tracing::info!(
                    "Счётчики лучей 3D: {} (где видеокарта умеет)",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::SpaceScale(scale) => {
                r.settings_mut().space_scale = scale;
                tracing::info!("Разрешение 3D: {}", scale.title());
            }
            PanelAction::LevelView(on) => {
                r.settings_mut().level_view = on;
                tracing::info!("2.5D-вид уровня: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::LevelRender(render) => {
                r.settings_mut().level_render = render;
                tracing::info!("2.5D рисуется: {}", render.title());
            }
            PanelAction::SpaceField(on) => {
                r.settings_mut().space_field = on;
                tracing::info!("Поле расстояний 3D: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::FieldBench => {
                if let Some(lab) = self.lab.as_mut() {
                    lab.start_bench(r, self.start.elapsed().as_secs_f32());
                }
            }
            PanelAction::SpaceAoField(on) => {
                r.settings_mut().space_ao_field = on;
                tracing::info!("Углы из поля 3D: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::SpaceExtrudeField(on) => {
                r.settings_mut().space_extrude_field = on;
                tracing::info!(
                    "Выдавливание через поле слоя (опыт): {}",
                    if on { "вкл" } else { "выкл" }
                );
            }
            PanelAction::Dither(on) => {
                r.settings_mut().dither = on;
                tracing::info!("Шум против полос: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::Fountain(on) => {
                r.settings_mut().fountain = on;
                tracing::info!("Фонтан частиц: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::Music(on) => {
                self.audio.set_music(on);
                tracing::info!("Музыка: {}", if on { "вкл" } else { "выкл" });
            }
            PanelAction::ResetCamera => {
                r.set_camera(Camera2D::default());
                r.set_space_camera(r.space_home_camera());
                self.close_up = None;
                self.shots = crate::shots::Shots::default();
                self.play_camera = None;
                r.reset_level_orbit();
                r.set_follow(true);
                tracing::info!("Камера в начале");
            }
            PanelAction::Snapshot => {
                if !r.request_snapshot() {
                    tracing::warn!(
                        "Эта видеокарта не умеет копировать картинку окна: снимка не будет"
                    );
                }
            }
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if self.closing {
            return;
        }
        // Ровный шаг (Бп.1): кадр — ровно 1/N секунды игры.
        crate::clock::tick();
        // Первая сцена «3D» дочиталась в фоне — в кадр.
        if let Some(renderer) = self.renderer.as_mut() {
            self.game.poll_space(renderer);
        }
        // Нажатое мышкой на панели в прошлом кадре.
        let actions = self
            .panel
            .as_mut()
            .map(Panel::take_actions)
            .unwrap_or_default();
        for action in actions {
            self.apply(action);
        }
        // Живой фон кадра (Нв.6) или игровая вставка (Нв.8): сцена становится миром.
        // Сюжет новый мир берёт с собой (`keep_story_from`).
        let live = self.game_ui.story_live_scene();
        if live != self.live_scene {
            if let Some(rel) = &live
                && let Some(dir) = &self.config.project_dir
            {
                let path = dir.join(rel);
                if path.is_file() {
                    tracing::info!("живой фон: {}", path.display());
                    self.open_scene_file(path);
                } else {
                    tracing::warn!("живой фон: сцены {} нет", path.display());
                }
            }
            self.live_scene = live;
        }
        // Герой вошёл в дверь на другой лист уровня (С.7г): открываем его файл, лист в
        // кадре встаёт на новое место.
        if let Some(path) = self.game.enter_wanted_sheet() {
            self.open_scene_file(path);
            if let Some(r) = self.renderer.as_mut() {
                use reyvec_gpu::GamePort;
                r.set_world_sheet(self.game.sheet());
            }
        }
        if std::mem::take(&mut self.new_game) {
            self.start_new_game();
            // Сюжет с начала (Нв.5): раньше «Новая игра» продолжала начатую главу.
            // У новеллы (Нв.6) — сразу её первый диалог, без скрипта сцены.
            let chapter = self
                .new_chapter
                .take()
                .or_else(|| self.config.novel.clone());
            if let Some(logic) = self.game.logic() {
                logic.restart_story(chapter.as_deref());
            }
            self.live_scene = None;
        }
        self.sync_profile();
        // Открытое за все игры (Нв.5): новое — в файл рядом с сохранениями.
        if let Some(open) = self.game_ui.take_unlocked() {
            let path = unlocked_path(self.config.game_name.as_deref());
            if let Err(e) = crate::save_slots::write_text(&path, &open.to_text()) {
                tracing::warn!("{}: {e}", path.display());
            }
            self.extras_fresh = false;
        }
        // Язык сюжета — за языком интерфейса (Нв.10).
        if self.rui_demo.story_lang() != self.story_lang {
            self.story_lang = self.rui_demo.story_lang().to_owned();
            self.extras_fresh = false;
        }
        self.game_ui.set_story_lang(&self.story_lang);
        if !self.rui_demo.main_menu_shown() {
            self.extras_fresh = false;
        } else if !self.extras_fresh {
            self.extras_fresh = true;
            self.rui_demo.set_extras(self.game_ui.extras());
            // Экран выбора задачек (Жн.11): замки и лучшие звёзды из профиля.
            let list = self
                .config
                .project_dir
                .as_deref()
                .map(crate::puzzles::read)
                .unwrap_or_default();
            self.rui_demo
                .set_puzzles(crate::puzzles::cards(&list, &self.profile));
        }
        if std::mem::take(&mut self.load_game) {
            self.hero_dead = false;
            self.load_game();
        }
        if let Some(n) = self.save_slot.take() {
            self.save_slot(n);
        }
        if let Some(n) = self.load_slot.take() {
            self.hero_dead = false;
            let path = game_save_path(self.config.game_name.as_deref());
            let dir = path.parent().unwrap_or(std::path::Path::new(""));
            self.load_game_from(&crate::save_slots::save_path(dir, n));
        }
        // «С флажка» (Дм.5): есть сохранение — загрузить его, нет — герой уже в начале
        // уровня (мир поднял его сам), просто идём дальше.
        if std::mem::take(&mut self.load_checkpoint) {
            self.hero_dead = false;
            if game_save_path(self.config.game_name.as_deref()).is_file() {
                self.load_game();
            }
        }
        if self.rui_demo.main_menu_shown() {
            self.hero_dead = false;
            self.game_finished = false;
        }
        // Вышли в главное меню из игры (Кам.3): за ним снова уровень-меню.
        let menu_now = self.rui_demo.main_menu_shown();
        if menu_now
            && !self.menu_was_shown
            && let Some(menu) = self.config.menu_scene.clone()
        {
            self.open_menu_scene(&menu);
        }
        self.menu_was_shown = menu_now;
        self.travel_step();
        let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
            return;
        };
        let _zone = reyvec_gpu::cpu_zone!("кадр");
        // Полёт камерой сцены «3D» (7.1): шаг по времени с прошлого кадра.
        let now = crate::clock::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if renderer.scene() == DemoScene::Space {
            // «Поднести к лицу» (И.7в): пока камера летит к экрану или обратно, ею правит
            // полёт, а не клавиши и мышь.
            match self.close_up.as_mut() {
                Some(c) if c.flying() => {
                    self.fly.take();
                    renderer.set_space_camera(c.step(dt));
                    if !c.flying() && c.leaving() {
                        self.close_up = None;
                    }
                }
                _ => {
                    // Пока кадр показывает камера уровня (Кам.1), камера игры — своя.
                    let shown = renderer.space_camera();
                    let mut camera = match self.play_camera {
                        Some(play) if self.shots.showing() => play,
                        _ => shown,
                    };
                    // У неподвижной камеры уровня «вперёд» для героя — куда смотрит кадр.
                    if self.shots.fixed() {
                        camera.yaw = shown.yaw;
                    }
                    let input = self.fly.take();
                    if !self.game.space_walk_step(
                        renderer,
                        &mut camera,
                        &input,
                        dt,
                        &mut self.fly.zoom,
                    ) {
                        camera.fly(&input, dt);
                    }
                    let eye = self.game.space_walker_eye(renderer);
                    let space = &self.game.space;
                    let feet =
                        eye.map(|e| [e[0], e[1] - reyvec_scene::space_physics::EYE_HEIGHT, e[2]]);
                    let head = feet.map(|f| {
                        let h = space.hero().map_or(1.5, |h| h.height);
                        glam::Vec3::new(f[0], f[1] + h, f[2])
                    });
                    let script = space.shot();
                    let mut want = crate::shots::pick(space.cameras(), script.as_ref(), feet);
                    // Уровень-меню 3D (Кам.3): за главным меню кадр держит первая камера
                    // уровня, если скрипт и зоны не выбрали другую.
                    if want.0.is_none()
                        && self.config.menu_scene.is_some()
                        && self.rui_demo.main_menu_shown()
                        && !space.cameras().is_empty()
                    {
                        want = (Some(0), None);
                    }
                    match self.shots.step(space.cameras(), want, camera, head, dt) {
                        Some(frame) => {
                            self.play_camera = Some(camera);
                            renderer.set_space_camera(frame);
                        }
                        None => {
                            self.play_camera = None;
                            renderer.set_space_camera(camera);
                        }
                    }
                }
            }
            let (lift, face) = self.hand.step(dt);
            renderer.set_space_hand(lift, face);
            // Сигналы кнопок и дверей 3D (9.17б) — в журнал.
            for e in self.game.space_events() {
                tracing::info!("Логика 3D: «{}» — {:?}", e.name, e.signal);
                // Герой 3D (Жн.16 в 3D): удар врага и здоровье кончилось — на экран.
                if e.name == reyvec_scene::space_physics::HERO_NAME {
                    match e.signal {
                        reyvec_frame::Signal::Touched => self.game_ui.toast("Герой ранен", true),
                        reyvec_frame::Signal::Broken => {
                            self.game_ui.toast("Герой упал — снова в начале", true);
                        }
                        _ => {}
                    }
                }
                // Зоны объёма: финиш и флажок — на экран.
                if e.name == reyvec_scene::space_physics::LEVEL_DONE {
                    self.game_ui.toast("Уровень пройден!", false);
                } else if e.signal == reyvec_frame::Signal::Reached {
                    self.game_ui
                        .toast("Флажок: после падения герой встанет здесь", false);
                }
            }
            // Звуки из скриптов 3D (С.6в): те же отклики, что у листа, по центру.
            for cue in self.game.space.take_cues() {
                if let Some((sound, decibels, _)) = crate::sound::sound_for(&cue) {
                    self.audio.play(sound, decibels, 0.0);
                }
            }
        } else {
            self.close_up = None;
        }
        // Геймпад: в игру, только пока открыта сцена с героем и не открыто меню.
        let in_file = renderer.scene() == DemoScene::File;
        let playing = in_file && !self.game_ui.menu_open() && !self.rui_demo.shown();
        let talk_pause = self.config.talk_pauses_world && talk_waits(&self.game);
        // За главным меню мир стоит, а уровень-меню (Кам.3) живёт: герой стоит сам —
        // клавиши игры меню не пропускает.
        let world_paused = self.game_ui.menu_open()
            || (self.rui_demo.main_menu_shown() && self.config.menu_scene.is_none())
            || self.rui_demo.modal_open()
            || talk_pause
            || self.hero_dead
            || self.game_finished
            || (self.level_done.is_some() && !self.level_go);
        self.game.flat.set_paused(in_file && world_paused);
        // Время уровня (Дм.8т): только пока мир идёт; гибель и «С флажка» его не
        // сбрасывают — это честное время прохождения уровня.
        if in_file && !world_paused {
            self.level_time += f64::from(dt);
        }
        let mut pad_menu = Vec::new();
        self.gamepads.poll(
            |action, down| {
                if playing {
                    self.game.flat.action(action, down);
                }
            },
            &mut pad_menu,
            Instant::now(),
        );
        // Меню с геймпада (И.12): Start открывает и закрывает, стик выбирает, A — нажать,
        // B — назад. Меню F3 — раньше паузы: оно поверх.
        for key in pad_menu {
            use crate::gamepad::PadMenu;
            if self.game_ui.capturing() {
                continue;
            }
            if key == PadMenu::Start {
                if in_file && !self.rui_demo.shown() {
                    self.game_ui.escape();
                } else {
                    self.rui_demo.toggle();
                }
                self.game.flat.release_all();
            } else if self.rui_demo.shown() {
                self.rui_demo.pad(key);
            } else if in_file && self.game_ui.menu_open() {
                match key {
                    PadMenu::Back => self.game_ui.escape(),
                    _ if self.game_ui.file_menu => self.rui_demo.pause_pad(key),
                    PadMenu::Up => self.game_ui.menu_key(MenuAction::Up),
                    PadMenu::Down => self.game_ui.menu_key(MenuAction::Down),
                    PadMenu::Confirm => self.game_ui.menu_key(MenuAction::Select),
                    _ => {}
                }
            }
        }
        // Мышь для физики: каждый кадр, потому что камера может ехать за героем.
        if renderer.scene() == DemoScene::File {
            // Меню или консоль забирают клавиши: отпускание Q до нас не дойдёт.
            if self.game_ui.menu_open() || self.game_ui.console.is_open() {
                self.grabbing = false;
            }
            let at = self.cursor.map(|c| {
                let p = renderer
                    .camera()
                    .to_scene(to_screen(c, window.inner_size()).to_point());
                [p.x, p.y]
            });
            match at {
                Some(at) => self.game.flat.pointer(at, self.grabbing),
                None => self.grabbing = false,
            }
        }
        if let Some(watcher) = self.scene_watcher.as_mut() {
            match watcher.poll() {
                Some(Ok(text)) => {
                    tracing::info!("Файл сцены сохранён, читаю заново");
                    self.game.set_scene_file(renderer, &text);
                }
                Some(Err(e)) => tracing::warn!("Файл сцены: {e}"),
                None => {}
            }
        }
        if let Some(watcher) = self.space_watcher.as_mut() {
            match watcher.poll() {
                Some(Ok(text)) => {
                    tracing::info!("Файл сцены 3D сохранён, читаю заново");
                    self.game.set_space_file(renderer, &text);
                }
                Some(Err(e)) => tracing::warn!("Файл сцены 3D: {e}"),
                None => {}
            }
        }
        let size = window.inner_size();
        // На сравнение поля время сцены замирает: все три замера видят один кадр.
        let time = self
            .lab
            .as_ref()
            .and_then(|l| l.frozen_time())
            .unwrap_or_else(|| crate::clock::since(self.game_start).as_secs_f32());
        let field_bench_text = self.lab.as_ref().and_then(|l| l.bench_text());
        let msaa_options: Vec<Msaa> = [Msaa::Off, Msaa::X2, Msaa::X4, Msaa::X8]
            .into_iter()
            .filter(|m| renderer.msaa_supported(*m) == *m)
            .collect();
        // Звук и интерфейс событий игры этого кадра (6.7, 6.10б).
        self.audio.poll();
        let camera = renderer.camera();
        let aspect = f64::from(size.width) / f64::from(size.height.max(1));
        let events = self.sound_events.fresh(&self.game.flat.scene().events);
        // Музыка уровня (Зв.3): файл из сцены с героем; в других сценах — встроенная.
        let music = (renderer.scene() == DemoScene::File)
            .then(|| self.game.flat.scene().music.clone())
            .flatten();
        // Акустика места (Зф.1, Зф.2): эхо и глухота звуков игры — из сцены с героем и
        // сцены «3D»; в других сценах звуки звучат как есть.
        let acoustics = match renderer.scene() {
            DemoScene::File => self.game.flat.scene().acoustics,
            // Сцена «3D» (Зф.2): уши — глаза человечка, без него — камера.
            DemoScene::Space => {
                let ear = self
                    .game
                    .space_walker_eye(renderer)
                    .unwrap_or_else(|| renderer.space_camera().eye.to_array());
                self.game
                    .space
                    .acoustics(ear, renderer.space_time().unwrap_or(0.0))
            }
            _ => reyvec_frame::Acoustics::OPEN,
        };
        self.audio.set_acoustics(crate::sound::acoustics(acoustics));
        // Скрипт мира попросил главное меню (`scene.menu`, Нв.2): новый мир считает с нуля.
        let menu = self.game.view().menu;
        if menu > self.menu_seen {
            self.rui_demo.open_main_menu();
        }
        self.menu_seen = menu;
        // Новелла (Нв.6): сюжет кончился — главное меню, игру можно начать заново.
        if self.config.novel.is_some() {
            let busy = self.game_ui.story_busy();
            if self.novel_busy && !busy && !self.rui_demo.main_menu_shown() {
                self.rui_demo.end_game();
            }
            self.novel_busy = busy;
        }

        // Музыка кадра новеллы (Нв.1) звучит вместо музыки уровня, пока кадр на экране;
        // в главном меню — трек комнаты музыки (Нв.5), если его включили.
        let scene_music = self
            .rui_demo
            .room_music()
            .unwrap_or_else(|| self.game_ui.story_music())
            .to_owned();
        let scene_music = scene_music.as_str();
        let music = if scene_music.is_empty() {
            music
        } else {
            let current = self
                .scene_watcher
                .as_ref()
                .map(|w| w.path().to_path_buf())
                .or_else(|| self.config.scene_file.clone());
            let root = project_root(current.as_deref());
            Some(std::sync::Arc::from(
                reyvec_files::path_of(root.as_deref(), scene_music)
                    .to_string_lossy()
                    .as_ref(),
            ))
        };
        if let Some(file) = music.as_deref().map(std::path::Path::new) {
            self.sound_notes.tell(&mut self.audio, file);
        }
        self.audio
            .set_music_file(music.as_deref().map(std::path::Path::new));
        // Голос реплики (Зв.5): новая реплика — её файл от папки проекта, прошлый голос
        // замолкает; музыку под голосом приглушает сам смеситель.
        let (voice, file) = self.game_ui.story_voice();
        if voice != self.voice_seen {
            self.voice_seen = voice;
            let file = (!file.is_empty()).then(|| file.to_owned());
            let current = self
                .scene_watcher
                .as_ref()
                .map(|w| w.path().to_path_buf())
                .or_else(|| self.config.scene_file.clone());
            let root = project_root(current.as_deref());
            let path = file.map(|f| reyvec_files::path_of(root.as_deref(), &f));
            if let Some(path) = &path {
                self.sound_notes.tell(&mut self.audio, path);
            }
            self.audio.say_file(path.as_deref());
        }
        self.game_ui.set_voice_playing(self.audio.voice_playing());
        let sound_files = renderer.file_sounds();
        // Слушатель (Зв.4): герой, а без героя — середина кадра. Дальние звуки тише.
        let listener = self
            .game
            .flat
            .scene()
            .player
            .as_ref()
            .map_or([camera.center.x as f32, camera.center.y as f32], |p| p.at);
        if let Some(trace) = &mut self.trace
            && trace.said.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0)
        {
            // Проверка «герой дошёл до двери» иногда стоит: по этим строкам видно, шли ли
            // кадры, доходили ли клавиши и где герой.
            let scene = self.game.flat.scene();
            tracing::info!(
                "След героя: кадр {}, клавиш получено {}, герой {:?}; {}",
                self.frames,
                trace.keys,
                scene.player.as_ref().map(|p| p.at),
                self.game.world.trace(),
            );
            trace.said = Some(std::time::Instant::now());
        }
        let mut reached = false;
        for (_, _, event) in events {
            self.game_ui.on_event(&event);
            reached |= matches!(event, reyvec_scene::GameEvent::Checkpoint { .. });
            // В игре с проектом поражение ждёт выбора игрока (Дм.5).
            if matches!(event, reyvec_scene::GameEvent::Died { .. })
                && self.config.game_name.is_some()
                && self.rui_demo.hud_shows("game.hero.dead")
            {
                self.hero_dead = true;
            }
            if let reyvec_scene::GameEvent::Sound { at, file, power } = event {
                if let (Some(path), Some(far)) = (
                    sound_files.get(file as usize),
                    crate::sound::distance_decibels(at, listener),
                ) {
                    let pan = crate::sound::pan_for(at[0], camera.center.x, camera.zoom, aspect);
                    let decibels = crate::sound::file_decibels(power) + far;
                    let path = std::path::Path::new(path);
                    self.sound_notes.tell(&mut self.audio, path);
                    self.audio.play_file(path, decibels, pan);
                }
                continue;
            }
            let Some((sound, decibels, at)) = crate::sound::sound_for(&event) else {
                continue;
            };
            let Some(far) = crate::sound::distance_decibels(at, listener) else {
                continue;
            };
            let pan = crate::sound::pan_for(at[0], camera.center.x, camera.zoom, aspect);
            self.audio.play(sound, decibels + far, pan);
        }
        // Контрольная точка в игре с проектом (Пр.5): игра сохраняется сама.
        if reached
            && self.config.main_menu.is_some()
            && let Some(logic) = self.game.logic()
        {
            self.save_reply = Some(logic.save_game(
                &game_save_path(self.config.game_name.as_deref()),
                self.game_ui.coins(),
            ));
        }
        // Свои действия игры (9.13в): сменилась сцена — клавиши назначаются заново.
        let own = self.game.view().actions.clone();
        if !std::sync::Arc::ptr_eq(&own, &self.own_actions) && *own != *self.own_actions {
            let list: Vec<(String, Vec<String>)> = own
                .iter()
                .map(|a| (a.name.clone(), a.keys.clone()))
                .collect();
            for w in self.game_ui.controls_mut().set_own_actions(&list) {
                tracing::warn!("Свои действия игры: {w}");
            }
            self.own_actions = own;
        }
        // Консоль разработчика (6.11): команды набранного в прошлом кадре — потоку
        // логики, его ответы — в журнал.
        run_console(&mut self.game_ui.console, self.game.logic());
        if let Some(on) = self.game_ui.console.take_physics() {
            toggle_debug(&mut self.debug_on, &mut self.game_ui, on);
        }
        // «запись» в консоли (Дт.2): игра с открытия сцены — в файл; «запись тест» — в папку
        // тестов проекта (Дт.7).
        if let Some(to) = self.game_ui.console.take_record() {
            match (
                self.scene_watcher.as_ref().map(|w| w.path().to_path_buf()),
                self.game.logic(),
            ) {
                (Some(scene), Some(logic)) => {
                    let name = scene
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.replay_reply = Some(logic.save_replay(&replay_path(&scene, to), &name));
                }
                _ => self
                    .game_ui
                    .console
                    .reply(Err("запись работает в сцене из файла (N)".into())),
            }
        }
        if let Some(rx) = &self.replay_reply
            && let Ok(reply) = rx.try_recv()
        {
            self.replay_reply = None;
            match &reply {
                Ok(text) => tracing::info!("{text}"),
                Err(text) => tracing::warn!("{text}"),
            }
            self.game_ui.console.reply(reply);
        }
        // Загрузка всей игры (Пр.5) кончилась: монеты из сохранения и надпись.
        if let Some(reply) = self.game.flat.take_game_reply() {
            let coins = self.loading_coins.take();
            match &reply {
                Ok(text) => {
                    if let Some(coins) = coins {
                        self.game_ui.set_coins(coins);
                    }
                    self.game_ui.toast("Игра загружена", false);
                    tracing::info!("{text}");
                }
                Err(text) => {
                    self.game_ui.toast(text, true);
                    tracing::warn!("Игра не загружена: {text}");
                }
            }
            self.game_ui.console.reply(reply);
        }
        // Ответ на F5 / F9 (9.12) — надписью поверх игры и в журнал консоли.
        if let Some(rx) = &self.save_reply
            && let Ok(reply) = rx.try_recv()
        {
            self.save_reply = None;
            match &reply {
                Ok(text) => {
                    let short = if text.starts_with("загружено") {
                        "Загружено"
                    } else {
                        "Сохранено"
                    };
                    if text.starts_with("игра сохранена") {
                        self.rui_demo.set_saved(true);
                        let path = game_save_path(self.config.game_name.as_deref());
                        if let Some(dir) = path.parent() {
                            self.rui_demo.set_saves(crate::save_slots::read_all(dir));
                        }
                    }
                    self.game_ui.toast(short, false);
                    tracing::info!("{text}");
                }
                Err(text) => {
                    self.game_ui.toast(text, true);
                    tracing::warn!("{text}");
                }
            }
            self.game_ui.console.reply(reply);
        }
        // Точка прицела (6.12): курсор в координатах сцены, пока идёт игра.
        if let Some(logic) = self.game.logic() {
            let aim = self.cursor.filter(|_| playing).map(|c| {
                let p = camera.to_scene(to_screen(c, size).to_point());
                [p.x, p.y]
            });
            logic.set_aim(aim);
            logic.set_stick(self.gamepads.aim().filter(|_| playing));
        }
        // Отладочный показ (9.19): поток логики 2D собирает его, только пока включён и
        // открыта сцена из файла.
        if let Some(l) = self.game.logic() {
            let want = self.debug_on && renderer.scene() == DemoScene::File;
            if l.debug_view_on() != want {
                l.set_debug_view(want);
            }
        }
        // Поток логики 3D (10.2) собирает показ после каждого шага, пока его просят.
        if !(self.debug_on && renderer.scene() == DemoScene::Space) {
            self.game.space.debug_off();
        }
        let debug_frame = self.debug_on.then(|| debug_frame(renderer, &mut self.game));
        let debug_rect = renderer.view_rect();
        // Герой 3D (Жн.16 в 3D): плашки здоровья и надписи — тем же слоем, что у 2D.
        let hero_3d = renderer.scene() == DemoScene::Space && self.game.space.hero().is_some();
        let game_view = crate::game_ui::GameView {
            player: if hero_3d {
                self.game
                    .space
                    .hero_health()
                    .map(|(hp, max_hp)| reyvec_frame::PlayerView {
                        hp,
                        max_hp,
                        ..Default::default()
                    })
            } else {
                self.game.player_stats(renderer).map(|p| p.view)
            },
            center: [camera.center.x, camera.center.y],
            zoom: camera.zoom,
            solids: if self.game_ui.console.colliders() {
                renderer.file_solids().to_vec()
            } else {
                Vec::new()
            },
            story: self.game.logic().and_then(|l| l.story()),
        };
        self.game_ui.file_hud = self.rui_demo.hud_ready();
        self.game_ui.file_menu = self.rui_demo.pause_ready();
        self.game_ui.file_story = self.rui_demo.story_ready();
        let game_ui = &mut self.game_ui;
        let in_game = renderer.scene() == DemoScene::File;
        let show_ui = in_game || hero_3d;
        let ui = self.panel.as_mut().and_then(|panel| {
            let info = PanelInfo {
                adapter: &self.stats.adapter,
                mode: self.stats.mode,
                extent: renderer.extent(),
                fps: self.stats.fps,
                frame_ms: self.stats.ms,
                gpu: self.stats.gpu_avg.as_ref(),
                graph: renderer.last_graph(),
                validation: self.config.gpu.validation,
                validation_errors: reyvec_gpu::validation_error_count(),
                hot_reload: renderer.shaders_hot_reload(),
                shader_error: renderer.shader_error(),
                scene_file: self.scene_file_label.as_deref(),
                scene_error: self.game.scene_error(),
                logic: self.game.flat.logic_stats(),
                player: self.game.player_stats(renderer),
                scripts: renderer.script_info(),
                physics: renderer.physics_stats(),
                water: renderer.water_stats(),
                earth: renderer.earth_stats(),
                space_physics: self.game.space_physics_stats(),
                space: (renderer.scene() == DemoScene::Space)
                    .then(|| space_text(&renderer.space_camera(), self.fly.speed)),
                space_file: self.space_file_label.as_deref(),
                space_files: &self.space_file_names,
                space_file_now: self.space_file_now,
                space_error: self.game.space_error(),
                space_objects: renderer.space_objects(),
                space_culling: renderer.space_culling(),
                space_in_view: renderer.space_in_view(),
                space_grid: renderer.space_grid(),
                space_stats: renderer.space_stats(),
                space_compute: renderer.space_compute(),
                space_smooth: renderer.space_smooth(),
                post_aa: renderer.post_aa(),
                space_triangles: renderer.space_triangles(),
                space_counters: renderer.space_counters(),
                space_free: renderer.space_free(),
                space_boxes: renderer.space_boxes(),
                space_rt: renderer.space_rt(),
                model_rt_shadows: renderer.model_rt_shadows(),
                sun_cache: renderer.sun_cache(),
                shadow_reuse: renderer.shadow_reuse(),
                tensor_bench: renderer.tensor_bench(),
                edge_probe: renderer.edge_probe(),
                edge_creases: renderer.edge_creases(),
                edge_shadow_reuse: renderer.edge_shadow_reuse(),
                edge_far: renderer.edge_far(),
                brick_shadows: renderer.brick_shadows(),
                model_shadow_maps: renderer.model_shadow_maps(),
                part_bounds: reyvec_sdf::shape3d::part_bounds(),
                solid_materials: reyvec_sdf::solid_material::solid_materials(),
                split_parts: reyvec_sdf::shape3d::split_parts(),
                brick_lists: reyvec_sdf::brick_lists::brick_lists(),
                object_boxes: renderer.space_object_boxes(),
                model_clusters: renderer.model_clusters(),
                model_clusters_auto: renderer.model_clusters_auto(),
                model_occlusion: renderer.model_occlusion(),
                space_fsr1: renderer.space_fsr1(),
                space_rcas: renderer.space_rcas(),
                reflections: renderer.reflections(),
                glossy: renderer.glossy(),
                path_ref: renderer.path_ref(),
                path_live: renderer.path_live(),
                path_restir: renderer.path_restir(),
                path_denoise: renderer.path_denoise(),
                path_gi: renderer.path_gi(),
                path_cache: renderer.path_cache(),
                path_gi_quarter: renderer.path_gi_quarter(),
                path_samples: renderer.path_samples(),
                space_scale: renderer.space_scale(),
                level_view: renderer.scene() == DemoScene::File && renderer.level_view(),
                level_render: renderer.level_render(),
                level_field: renderer.level_field(),
                space_field: renderer.space_field(),
                space_ao_field: renderer.space_ao_field(),
                space_extrude_field: renderer.space_extrude_field(),
                field_bench: field_bench_text.as_deref(),
                field_bench_running: self.lab.as_ref().is_none_or(|l| l.bench_running()),
                gamepad: self.gamepads.name(),
                follow: renderer.follow(),
                particles: renderer.particle_stats(),
                audio: Some(self.audio.stats()),
                ui_cost: Some(self.stats.ui_cost),
                ui_problems: self.rui_demo.problems(),
                loading: renderer.load_stats(),
                cull: renderer.cull_stats(),
                last_snapshot: self.last_snapshot.as_deref(),
                scene: renderer.scene().title(),
                msaa: renderer.msaa().title(),
                msaa_is_default: renderer.msaa() == renderer.msaa_default(),
                compact_scene: renderer.compact_scene(),
                perceptual_edges: renderer.perceptual_edges(),
                fill: renderer.fill().label(),
                zoom: renderer.zoom(),
                camera_zoom: renderer.camera().zoom,
                vector_cpu: renderer.vector_cpu(),
                scene_id: renderer.scene(),
                msaa_now: renderer.msaa(),
                msaa_options: &msaa_options,
                compact_supported: renderer.compact_scene_supported(),
                fill_mode: renderer.fill(),
                light_field: renderer.light_field(),
                glow: renderer.glow(),
                dither: renderer.dither(),
            };
            panel.frame(
                window,
                &info,
                show_ui.then_some((game_ui, &game_view)),
                debug_frame.as_ref().map(|d| (d, debug_rect)),
                Some(&mut self.rui_demo.fx_lab),
            )
        });
        if self.game_ui.take_quit() {
            return self.close(event_loop);
        }
        // Интерфейс игры (И.1) рисуется поверх картинки сцены, её размера.
        let ui_size = renderer
            .view_rect()
            .map_or([size.width, size.height], |r| [r[2], r[3]]);
        // Полоска здоровья (И.3а) читает героя из сцены, как старая на egui.
        let hero =
            game_view
                .player
                .as_ref()
                .filter(|_| show_ui)
                .map(|p| crate::rui_demo::HeroData {
                    hp: p.hp,
                    hp_max: p.max_hp,
                    coins: self.game_ui.coins(),
                    keys: p.keys,
                    hurt: p.invulnerable,
                    dead: self.hero_dead,
                });
        // Кнопки интерфейса (И.3б) просят мир о командах, как консоль.
        for r in self.rui_demo.take_requests() {
            match r {
                crate::rui_demo::Request::World(c) => match self.game.logic() {
                    Some(l) => l.debug(c),
                    None => tracing::warn!("интерфейс: команды игры работают в сцене с героем (N)"),
                },
                crate::rui_demo::Request::Quit => return self.close(event_loop),
                crate::rui_demo::Request::Spend(n) => match self.game_ui.coins().checked_sub(n) {
                    Some(left) => self.game_ui.set_coins(left),
                    None => tracing::warn!("интерфейс: game.spend({n}) — монет не хватает"),
                },
                crate::rui_demo::Request::Sound(path) => {
                    self.sound_notes.tell(&mut self.audio, &path);
                    self.audio.play_file(&path, UI_SOUND_DECIBELS, 0.0);
                }
                crate::rui_demo::Request::Speak(t) => self.speech.say(&t),
                crate::rui_demo::Request::SpeechOff => self.speech.stop(),
                crate::rui_demo::Request::Volume(v) => self.audio.set_volume(v),
                crate::rui_demo::Request::BusVolume(bus, v) => self.audio.set_bus_volume(bus, v),
                crate::rui_demo::Request::Music(on) => {
                    self.audio.set_music(on);
                    tracing::info!("Музыка: {}", if on { "вкл" } else { "выкл" });
                }
                crate::rui_demo::Request::Pause(c) => self.game_ui.pause_command(c),
                crate::rui_demo::Request::PauseScreen(n) => self.game_ui.set_menu_screen(n),
                crate::rui_demo::Request::Story(a) => self.game_ui.story_action(a),
                crate::rui_demo::Request::StorySay(t) => self.game_ui.story_say(&t),
                crate::rui_demo::Request::NewGame => self.new_game = true,
                crate::rui_demo::Request::LoadGame => self.load_game = true,
                crate::rui_demo::Request::SaveSlot(n) => self.save_slot = Some(n),
                crate::rui_demo::Request::LoadSlot(n) => self.load_slot = Some(n),
                crate::rui_demo::Request::StartChapter(d) => {
                    self.new_game = true;
                    self.new_chapter = Some(d);
                }
                crate::rui_demo::Request::StartScene(path) => {
                    self.new_game = true;
                    self.new_scene = Some(path);
                }
                crate::rui_demo::Request::Hold(id) => {
                    let dir = self
                        .config
                        .project_dir
                        .clone()
                        .or_else(|| self.config.scene_file.as_ref()?.parent().map(Into::into));
                    let combos = dir
                        .map(|d| reyvec_scene::project_combos(&d))
                        .unwrap_or_default();
                    let said = hold(&self.game, &id, &combos);
                    self.rui_demo.set_things_note(said.unwrap_or_default());
                }
                crate::rui_demo::Request::MarkRoom(path) => mark_room(&self.game, &path),
                crate::rui_demo::Request::Station(name) => {
                    let to = self.world_map.as_ref().and_then(|m| {
                        let st = m.stations.iter().find(|s| s.name == name)?;
                        Some((m.rooms[st.room].path.clone(), st.point.clone()))
                    });
                    if let Some((level, point)) = to
                        && self.travel.is_none()
                    {
                        self.game_ui
                            .pause_command(crate::game_ui::PauseCommand::Resume);
                        self.rui_demo.set_curtain(true);
                        self.travel = Some((
                            std::sync::Arc::new(reyvec_scene::Travel {
                                level,
                                point,
                                finish: false,
                            }),
                            crate::clock::now(),
                            false,
                        ));
                    }
                }
                crate::rui_demo::Request::NextLevel => self.level_go = self.level_done.is_some(),
                crate::rui_demo::Request::LoadCheckpoint => self.load_checkpoint = true,
            }
        }
        // Меню паузы из ui/pause.rui (И.4в) показывает то, что знает GameUi.
        let pause = (in_game && self.game_ui.menu_open()).then(|| self.game_ui.pause_data());
        // Клавиши действий для `{key=…}` в текстах экранов (ТК.5).
        self.rui_demo.set_key_names(self.game_ui.key_names());
        self.game_ui.set_text_speed(self.rui_demo.text_speed());
        let (skip_all, auto_delay) = self.rui_demo.story_prefs();
        self.game_ui.set_story_prefs(skip_all, auto_delay);
        let stats = self.audio.stats();
        self.sound_keeper.watch(
            crate::sound::SoundFile::of(
                &stats,
                self.rui_demo.ui_scale(),
                self.rui_demo.text_speed(),
                self.rui_demo.speech(),
                self.rui_demo.story_prefs(),
            ),
            Instant::now(),
        );
        let sound = crate::rui_demo::SoundSettings {
            volume: stats.volume,
            buses: stats.buses,
            music: stats.music,
        };
        // Плашки над целями и врагами (И.9): точка над макушкой каждой — на картинке
        // сцены, как её показывает нынешний вид (плоский или 2.5D).
        let picture = [ui_size[0] as f32, ui_size[1] as f32];
        let plates: Vec<crate::rui_demo::Plate> = if in_game {
            let aspect = picture[0] / picture[1].max(1.0);
            self.game
                .view()
                .targets
                .iter()
                .map(|t| crate::rui_demo::Plate {
                    at: t
                        .alive
                        .then(|| renderer.level_point([t.at[0], t.at[1] + t.size[1] * 0.5], aspect))
                        .flatten()
                        .and_then(|p| plate_point(p, picture)),
                    hp: t.hp,
                    hp_max: t.max_hp,
                })
                .collect()
        } else {
            Vec::new()
        };
        self.rui_demo.set_plates(&plates);
        // Подписи над «Местами» (Жн.5): Пробел у героя по щелчку.
        let spots = if in_game {
            let aspect = picture[0] / picture[1].max(1.0);
            self.game
                .view()
                .spots
                .iter()
                .map(|s| {
                    let at = renderer
                        .level_point(s.at, aspect)
                        .and_then(|p| plate_point(p, picture));
                    (s.text.clone(), at)
                })
                .collect()
        } else {
            Vec::new()
        };
        self.rui_demo.set_spots(spots);
        // Рука над «Местом» (Жн.14): курсор окна меняется, только когда надо.
        let hand = in_game && self.game.view().cursor_on_spot;
        if hand != self.hand_cursor {
            self.hand_cursor = hand;
            window.set_cursor(if hand {
                winit::window::CursorIcon::Pointer
            } else {
                winit::window::CursorIcon::Default
            });
        }
        // Точка над говорящим (МС.4): пузырь реплики идёт за его предметом.
        let speaker = self
            .game_ui
            .story_speaker()
            .filter(|_| in_game)
            .and_then(|s| s.point(&self.game.view().talkers))
            .and_then(|at| renderer.level_point(at, picture[0] / picture[1].max(1.0)))
            .and_then(|p| plate_point(p, picture));
        self.rui_demo.set_speaker(speaker);
        // Значки над станками в сцене «3D» (И.9б): точки и стены считает отрисовщик в
        // прошлом кадре.
        let space = renderer.scene() == DemoScene::Space;
        renderer.settings_mut().space_marks = space;
        // Значки нужны только станкам: лучи стен у всех моделей в Bistro стоили 4 мс.
        renderer.settings_mut().space_marks_prefix = crate::rui_demo::MACHINE_WORD;
        let machines = space.then(|| {
            renderer
                .space_marks()
                .iter()
                .filter(|m| m.name.starts_with(crate::rui_demo::MACHINE_WORD))
                .map(|m| crate::rui_demo::Machine {
                    name: m.name.clone(),
                    at: m.at.and_then(|p| plate_point(p, picture)),
                    seen: m.seen,
                })
                .collect()
        });
        self.rui_demo.set_machines(machines);
        // Разговор сюжета (МС.2): ключи story.* для экрана ui/story.rui.
        self.rui_demo
            .set_story(in_game.then(|| self.game_ui.story_slots()).flatten());
        // Монеты уровня (Дм.8): если в уровне есть предметы-монеты, счёт ведёт мир
        // (верен и после загрузки с флажка), иначе — подобранные с входа на уровень.
        let [coins_taken, coins_total] = self.game.view().coins;
        let coins = if coins_total > 0 {
            coins_taken
        } else {
            self.game_ui.coins().saturating_sub(self.level_coins_from)
        };
        self.level_coins = [coins, coins_total];
        // Итог игры (Дм.8х): пройденные уровни и нынешний.
        let total = self
            .game_total
            .with_level(self.level_coins, self.level_time);
        self.rui_demo.set_level(crate::rui_demo::LevelData {
            // У героя 3D (Жн.16 в 3D) — имя сцены 3D и её клавиши, а не уровня 2D за ней.
            name: if hero_3d {
                self.game.space.title().unwrap_or_default().to_owned()
            } else {
                self.level_name.clone()
            },
            coins,
            coins_total,
            time: self.level_time,
            total,
            hint: if hero_3d {
                Some(match self.game.space.near_spot() {
                    Some(say) => format!("E — {say}"),
                    None => crate::fly::HERO_HINT.to_owned(),
                })
            } else {
                self.game
                    .view()
                    .hint
                    .as_deref()
                    .filter(|_| in_game)
                    .map(|h| self.game_ui.controls().with_keys(h))
            },
            abilities: if in_game {
                found_abilities(&self.game)
            } else {
                Vec::new()
            },
            growth: if in_game {
                hero_growth(&self.game, &mut self.hero_levels, &self.config)
            } else {
                None
            },
            mana: if in_game { hero_mana(&self.game) } else { None },
            document: if in_game {
                open_document(&self.game)
            } else {
                None
            },
            items: if in_game {
                things(&self.game, &mut self.items, &self.config)
            } else {
                Vec::new()
            },
            map: if in_game {
                map_view(
                    &self.game,
                    &mut self.world_map,
                    self.floor.as_ref().map(|(_, m, i)| (m, *i)),
                    &self.config,
                    self.scene_watcher.as_ref().map(|w| w.path()),
                    renderer.file_player().map(|p| p.at),
                )
            } else {
                crate::rui_demo::MapView::default()
            },
            boss: boss_data(self.game.view().boss.as_ref(), |at| {
                renderer
                    .level_point(at, picture[0] / picture[1].max(1.0))
                    .and_then(|p| plate_point(p, picture))
            }),
            done: self.level_done.is_some() && !self.level_go,
            finished: self.game_finished,
            puzzle: puzzle_view(&self.game, self.puzzle.as_ref(), self.level_time),
        });
        let rui = self.rui_demo.frame(
            [ui_size[0] as f32, ui_size[1] as f32],
            hero,
            sound,
            pause.as_ref(),
        );
        if let Err(e) = renderer.set_game_ui(&rui) {
            tracing::warn!("интерфейс игры не загрузился на видеокарту: {e}");
        }
        // Поле ввода (И.10в): IME включён, только пока в него пишут (иначе клавиши игры
        // ушли бы в набор), и его окно подсказок — у курсора поля.
        let (typing, caret) = self.rui_demo.ime();
        let offset = renderer
            .view_rect()
            .map_or([0.0, 0.0], |r| [r[0] as f32, r[1] as f32]);
        let caret = caret.map(|c| {
            [
                c[0] + offset[0],
                c[1] + offset[1],
                c[2] + offset[0],
                c[3] + offset[1],
            ]
        });
        if typing != self.ime.0 {
            window.set_ime_allowed(typing);
        }
        if typing
            && caret != self.ime.1
            && let Some(c) = caret
        {
            window.set_ime_cursor_area(
                PhysicalPosition::new(f64::from(c[0]), f64::from(c[1])),
                PhysicalSize::new(f64::from((c[2] - c[0]).max(1.0)), f64::from(c[3] - c[1])),
            );
        }
        self.ime = (typing, caret);
        // Экраны интерфейса в мире (И.7): их просит сцена «3D» (`Screen` в файле сцены).
        let wanted = renderer.space_screens();
        // Мышь по экранам в мире (И.7б): луч из-под мыши каждый кадр — экран мог
        // уехать, а камера повернуться.
        let hit = (!wanted.is_empty())
            .then(|| self.rui_demo.cursor())
            .flatten()
            .and_then(|c| renderer.world_screen_at(c));
        self.rui_demo.world_pointer(hit);
        let world = self.rui_demo.world_frame(&wanted);
        let list: Vec<reyvec_gpu::WorldUi<'_>> = world
            .iter()
            .map(|(name, pixels, (draw, atlas, key))| reyvec_gpu::WorldUi {
                name,
                draw,
                atlas,
                key: *key,
                pixels: *pixels,
            })
            .collect();
        if let Err(e) = renderer.set_world_ui(&list) {
            tracing::warn!("экраны в мире не загрузились на видеокарту: {e}");
        }
        // Мир к кадру (Д.7г): графика говорит, что ей нужно, программа берёт это у игры.
        let world = self.game.feed(renderer, time);
        match renderer.render([size.width, size.height], time, world, ui) {
            Ok(FrameStatus::Presented) => {
                self.frames += 1;
                self.pace.shown(Instant::now());
                // При записи ролика (Рл.1) снимок — каждый кадр: снимок сценария и F12
                // берут последний из них.
                let mut images: Vec<_> = std::iter::from_fn(|| renderer.take_snapshot()).collect();
                let shot = images.last().cloned();
                if self.config.movie.is_some() {
                    images.pop();
                }
                if let Some(s) = self.scenario.as_mut()
                    && let Some(path) = s.shot_path().map(std::path::Path::to_path_buf)
                {
                    if let Some(image) = &shot {
                        let saved = crate::snapshot::save_png(&path, image);
                        s.shot_done(saved.map_err(|e| e.to_string()));
                    }
                } else if self.config.movie.is_none()
                    && let Some(image) = shot.clone()
                    && let Some((name, handle)) = save_snapshot(image)
                {
                    self.last_snapshot = Some(name);
                    self.saving.push(handle);
                }
                if self.config.movie.is_some() {
                    images.extend(shot);
                    movie_push(&mut self.movie, self.config.movie.as_deref(), images);
                    // Звук этого кадра: ровно столько, сколько игры прошло за кадр.
                    let fps = u64::from(crate::clock::fixed_fps().unwrap_or(60).max(1));
                    let rate = u64::from(reyvec_audio::OFFLINE_RATE);
                    let until = crate::clock::frames() * rate / fps;
                    let n = until.saturating_sub(self.sound_frames);
                    self.sound_frames += n;
                    self.movie_sound.extend(self.audio.render(n as usize));
                    if let Some(m) = self.movie.as_mut() {
                        m.push_audio(&std::mem::take(&mut self.movie_sound));
                    }
                }
                if let Some(client) = tracy_client::Client::running() {
                    client.frame_mark();
                }
                if let Some(lab) = self.lab.as_mut() {
                    lab.frame_shown(renderer);
                    if lab.wants_close() {
                        tracing::info!("Замер окончен, закрываю окно");
                        return self.close(event_loop);
                    }
                }
                if let Some(t) = renderer.gpu_timings() {
                    self.stats.gpu.add(t);
                    self.gpu_total.add(t);
                    if let Some(panel) = self.panel.as_mut() {
                        panel.record_gpu(t.total_ms);
                    }
                }
                let now = Instant::now();
                let scene_error = match renderer.scene() {
                    DemoScene::File => self.game.scene_error(),
                    DemoScene::Space => self.game.space_error(),
                    _ => None,
                };
                let base = match (renderer.shader_error(), scene_error) {
                    (Some(err), _) => format!("ОШИБКА ШЕЙДЕРА: {err} | {}", self.config.title),
                    (None, Some(err)) => {
                        format!("ОШИБКА В ФАЙЛЕ СЦЕНЫ: {err} | {}", self.config.title)
                    }
                    (None, None) => match self.game.space_loading() {
                        Some((done, total)) if total > 0 => format!(
                            "ЗАГРУЗКА СЦЕНЫ 3D: моделей {done} из {total} | {}",
                            self.config.title
                        ),
                        Some(_) => format!("ЗАГРУЗКА СЦЕНЫ 3D… | {}", self.config.title),
                        None => self.config.title.clone(),
                    },
                };
                let title = self.stats.frame(now, &base);
                if title.is_some() {
                    // Раз в полсекунды, вместе с FPS: строка «Экраны» на панели F1.
                    self.stats.ui_cost = self.rui_demo.take_cost();
                }
                if let Some(title) = title
                    && !self.config.player
                {
                    window.set_title(&title);
                }
                if self.config.max_frames.is_some_and(|max| self.frames >= max) {
                    tracing::info!("Нарисовано {} кадров, закрываю окно", self.frames);
                    return self.close(event_loop);
                } else if self
                    .config
                    .max_seconds
                    .is_some_and(|max| self.start.elapsed().as_secs_f64() >= max)
                {
                    tracing::info!("Время вышло, закрываю окно");
                    return self.close(event_loop);
                }
            }
            Ok(FrameStatus::Skipped) => {}
            Err(e) => return self.fail(event_loop, e.into()),
        }
        // Сразу просим следующий кадр. На Windows, пока окно тянут мышкой, система крутит
        // свой цикл сообщений и about_to_wait не вызывается; без этого картинка замирает.
        // Без окна (Бп.2) кадры зовёт сам цикл (`about_to_wait`): невидимому окну система
        // может не слать просьбу перерисовать.
        if !self.minimized && !self.config.hidden {
            window.request_redraw();
        }
    }
}

/// Во сколько раз приближает один щелчок колеса мыши.
const ZOOM_STEP: f64 = 1.2;

/// Точка окна (пиксели, y вниз) в координатах экрана сцены: y вверх от -1 до 1, x от
/// `-aspect` до `aspect`. Возвращается вектором от центра окна.
/// Точка экрана `ndc` (x, y от -1 до 1, y вверх) в пикселях картинки размера `size`
/// (y вниз) для плашек над целями (И.9). Далеко за краем картинки — `None`.
/// Хозяин уровня для экранов (Дм.8): полоска видна, пока он цел и его середина на
/// экране или рядом (`seen` — точка на картинке, как у плашек).
fn boss_data(
    boss: Option<&reyvec_scene::BossView>,
    seen: impl FnOnce([f32; 2]) -> Option<[f32; 2]>,
) -> Option<crate::rui_demo::BossData> {
    let b = boss?;
    seen(b.target.at)?;
    Some(crate::rui_demo::BossData {
        name: b.name.clone(),
        hp: b.target.hp,
        hp_max: b.target.max_hp,
    })
}

pub(crate) fn plate_point(ndc: [f32; 2], size: [f32; 2]) -> Option<[f32; 2]> {
    let p = [
        (ndc[0] + 1.0) * 0.5 * size[0],
        (1.0 - ndc[1]) * 0.5 * size[1],
    ];
    let margin = 200.0;
    (p[0] > -margin && p[0] < size[0] + margin && p[1] > -margin && p[1] < size[1] + margin)
        .then_some(p)
}

pub fn to_screen(p: PhysicalPosition<f64>, size: PhysicalSize<u32>) -> Vec2 {
    let h = f64::from(size.height.max(1));
    let w = f64::from(size.width);
    Vec2::new((2.0 * p.x - w) / h, (h - 2.0 * p.y) / h)
}

/// Строка камеры 3D для панели.
fn space_text(c: &reyvec_sdf::Camera3D, speed: f32) -> String {
    format!(
        "Камера 3D: {} ({:.1}; {:.1}; {:.1}) м, поворот {:.0}°, наклон {:.0}°, скорость {:.1} м/с",
        c.projection_label(),
        c.eye.x,
        c.eye.y,
        c.eye.z,
        c.yaw.to_degrees(),
        c.pitch.to_degrees(),
        speed
    )
}

/// Клавиша сцены игры: «из файла» (N) и «3D» (I). Клавиши по месту на клавиатуре,
/// поэтому раскладка не важна. Демо-сцены песочницы — у опытов ([`crate::Lab`]).
fn game_scene_for_key(code: KeyCode) -> Option<DemoScene> {
    match code {
        KeyCode::KeyN => Some(DemoScene::File),
        KeyCode::KeyI => Some(DemoScene::Space),
        _ => None,
    }
}

impl App {
    /// Сцена по клавише: сцены игры или демо-сцены опытов песочницы.
    fn scene_for_key(&self, code: KeyCode) -> Option<DemoScene> {
        game_scene_for_key(code).or_else(|| self.lab.as_ref()?.scene_for_key(code))
    }
}

impl App {
    /// Событие окна в сцене «3D»: `true`, если его забрал полёт камерой.
    /// C в сцене «3D» (И.7в): поднести к лицу экран под мышью (или посередине кадра), а
    /// у экрана — вернуть камеру назад.
    fn toggle_close_up(&mut self) {
        let Some(r) = self.renderer.as_ref() else {
            return;
        };
        // Телефон в руке достан: C подносит к лицу его, камера стоит.
        if self.hand.out() {
            self.hand.toggle_face();
            return;
        }
        let now = r.space_camera();
        match self.close_up.as_mut() {
            Some(c) if !c.leaving() => c.leave(now),
            _ => match r.close_up_camera(self.rui_demo.cursor()) {
                Some(to) => self.close_up = Some(crate::close_up::CloseUp::enter(now, to)),
                None => tracing::info!("Поднести к лицу: экрана под мышью и посередине нет"),
            },
        }
    }

    fn space_event(&mut self, event: &WindowEvent, panel_took: bool) -> bool {
        // За главным меню (уровень-меню 3D, Кам.3) клавиши и мышь — меню, не камере.
        if self.rui_demo.main_menu_shown() {
            self.fly.release();
            return false;
        }
        match event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat,
                        ..
                    },
                ..
            } => {
                let down = *state == ElementState::Pressed;
                if *code == crate::close_up::HAND_KEY {
                    if down
                        && !*repeat
                        && self
                            .renderer
                            .as_ref()
                            .is_some_and(|r| r.space_has_held_screen())
                    {
                        self.hand.toggle();
                    }
                    return true;
                }
                if *code == crate::close_up::CLOSE_UP_KEY {
                    if down && !*repeat {
                        self.toggle_close_up();
                    }
                    return true;
                }
                // Герой 3D (Жн.16 в 3D): F — удар.
                if *code == crate::fly::STRIKE_KEY
                    && self.game.space.hero().is_some()
                    && self
                        .renderer
                        .as_ref()
                        .is_some_and(|r| self.game.space_walker_eye(r).is_some())
                {
                    if down && !*repeat {
                        self.game.space.strike();
                    }
                    return true;
                }
                // Герой 3D (Жн.24): X — рывок, если умение есть.
                if *code == crate::fly::DASH_KEY
                    && self.game.space.hero().is_some()
                    && self
                        .renderer
                        .as_ref()
                        .is_some_and(|r| self.game.space_walker_eye(r).is_some())
                {
                    if down && !*repeat {
                        self.game.space.dash();
                    }
                    return true;
                }
                // Человечек (9.17б): E — нажать кнопку, на которую смотришь.
                if *code == crate::fly::USE_KEY
                    && self
                        .renderer
                        .as_ref()
                        .is_some_and(|r| self.game.space_walker_eye(r).is_some())
                {
                    if down && !*repeat {
                        self.space_use();
                    }
                    return true;
                }
                if *code == crate::fly::TOGGLE_PROJECTION {
                    if down
                        && !*repeat
                        && let Some(r) = self.renderer.as_mut()
                    {
                        let mut camera = r.space_camera();
                        // Размер сохраняется у середины сцены (там шар и формы).
                        camera.toggle_projection(camera.eye.length());
                        r.set_space_camera(camera);
                        tracing::info!("Камера 3D: {}", camera.projection_label());
                    }
                    return true;
                }
                self.fly.key(*code, down)
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left | MouseButton::Right,
                ..
            } => {
                self.fly.looking = *state == ElementState::Pressed && !panel_took;
                true
            }
            WindowEvent::CursorMoved { position, .. } => {
                if !self.fly.looking {
                    return false;
                }
                if let Some(prev) = self.cursor {
                    self.fly.mouse(position.x - prev.x, position.y - prev.y);
                }
                self.cursor = Some(*position);
                true
            }
            WindowEvent::MouseWheel { delta, .. } if !panel_took => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 50.0,
                };
                self.fly.wheel(steps);
                true
            }
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.fly.release();
                false
            }
            _ => false,
        }
    }

    /// F6 или «физика» в консоли (9.19): отладочный показ физики и логики.
    fn toggle_debug_view(&mut self, on: Option<bool>) {
        toggle_debug(&mut self.debug_on, &mut self.game_ui, on);
    }

    /// Взрыв под мышью в сцене из файла (6.13).
    fn blast_at_cursor(&mut self) {
        let (Some(r), Some(w), Some(c)) = (self.renderer.as_mut(), &self.window, self.cursor)
        else {
            return;
        };
        let p = r.camera().to_scene(to_screen(c, w.inner_size()).to_point());
        self.game.flat.blast([p.x, p.y]);
    }

    /// F5 — сохранить мир сцены из файла, F9 — загрузить (9.12). Слот один на сцену:
    /// `settings/saves/<имя сцены>.ron` рядом с программой.
    fn save_or_load(&mut self, save: bool) {
        // Игра с проектом (Пр.5): сохраняется вся игра, а не одна сцена.
        if self.config.main_menu.is_some() {
            // За главным меню игры ещё нет.
            if self.rui_demo.main_menu_shown() {
                return;
            }
            if save {
                self.save_game();
            } else {
                self.load_game();
            }
            return;
        }
        let Some(scene) = self.scene_watcher.as_ref().map(|w| w.path().to_path_buf()) else {
            self.game_ui
                .toast("Сохранение работает в сцене из файла (N)", true);
            return;
        };
        let Some(logic) = self.game.logic() else {
            return;
        };
        let name = scene
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = save_path(&scene);
        self.save_reply = Some(if save {
            logic.save(&path, &name)
        } else {
            logic.load(&path, &name)
        });
    }

    /// Следующий файл сцены (`*.ron`) из папки текущего, по алфавиту и по кругу (6.13):
    /// за ним теперь и следим.
    fn next_scene_file(&mut self) {
        let Some(current) = self.scene_watcher.as_ref().map(|w| w.path().to_path_buf()) else {
            return;
        };
        let Some(next) = next_scene_path(&current) else {
            return;
        };
        self.open_scene_file(next);
    }

    /// Переход между уровнями (Пр.2): герой коснулся выхода или скрипт позвал
    /// `scene.travel` — экран темнеет, открывается новый уровень, герой появляется у
    /// названного предмета, экран светлеет.
    fn travel_step(&mut self) {
        use std::sync::Arc;
        let Some((wish, since, opened)) = self.travel.clone() else {
            let Some(wish) = self.game.travel() else {
                return;
            };
            if self
                .travel_done
                .as_ref()
                .is_some_and(|d| Arc::ptr_eq(d, &wish))
            {
                return;
            }
            // Финиш уровня (Дм.5): в игре с проектом сначала «Уровень пройден», переход —
            // после «Дальше».
            if wish.finish
                && self.config.game_name.is_some()
                && self.rui_demo.hud_shows("game.level.done")
            {
                let waiting = self
                    .level_done
                    .as_ref()
                    .is_some_and(|d| Arc::ptr_eq(d, &wish));
                if !waiting {
                    self.level_done = Some(Arc::clone(&wish));
                    self.level_go = false;
                    self.puzzle_solved();
                    self.level_passed();
                    return;
                }
                if !self.level_go {
                    return;
                }
            }
            self.level_done = None;
            self.level_go = false;
            // Последний уровень (финиш без `to`): игра пройдена — титры, мир стоит.
            // Без экрана, который показывает `game.finished`, мир не встаёт: просто стоим.
            if wish.level.is_empty() {
                self.game_finished = self.rui_demo.hud_shows("game.finished");
                self.travel_done = Some(wish);
                return;
            }
            self.rui_demo.set_curtain(true);
            self.travel = Some((wish, crate::clock::now(), false));
            return;
        };
        if !opened {
            if crate::clock::since(since) < TRAVEL_FADE {
                return;
            }
            // Путь уровня — от папки проекта; без файла проекта — от папки нынешней сцены.
            let current = self.scene_watcher.as_ref().map(|w| w.path().to_path_buf());
            let root = current
                .as_deref()
                .and_then(reyvec_files::project::root_of)
                .or_else(|| {
                    current
                        .as_deref()?
                        .parent()
                        .map(std::path::Path::to_path_buf)
                });
            let next = reyvec_files::path_of(root.as_deref(), &wish.level);
            tracing::info!("Переход на уровень {}", next.display());
            self.open_scene_file_at(next, Some(&wish.point));
            self.travel_done = Some(Arc::clone(&wish));
            self.travel = Some((wish, crate::clock::now(), true));
        } else if crate::clock::since(since) >= TRAVEL_FADE && !self.game.flat.loading() {
            self.rui_demo.set_curtain(false);
            self.travel = None;
        }
    }

    /// Профиль игрока (Жн.1): скрипт поменял — в файл рядом с сохранениями; память
    /// нового потока логики пуста — получает профиль из файла.
    fn sync_profile(&mut self) {
        let Some(logic) = self.game.logic() else {
            return;
        };
        let mut memory = reyvec_script::lock_progress(logic.progress());
        if let Some(profile) = memory.take_profile_change() {
            drop(memory);
            let path =
                game_save_path(self.config.game_name.as_deref()).with_file_name(PROFILE_FILE);
            let text = reyvec_script::progress::profile_to_text(&profile);
            if let Err(e) = crate::save_slots::write_text(&path, &text) {
                tracing::warn!("{}: {e}", path.display());
            }
            self.profile = profile;
        } else if memory.profile != self.profile {
            memory.set_profile(self.profile.clone());
        }
    }

    /// «Новая игра» главного меню (Пр.4): первая сцена проекта открывается с начала,
    /// монеты считаются с нуля.
    fn start_new_game(&mut self) {
        self.items = None;
        self.hero_levels = None;
        self.game_ui.set_coins(0);
        self.level_time = 0.0;
        self.game_total = crate::rui_demo::GameTotal::default();
        self.hero_dead = false;
        self.game_finished = false;
        self.level_done = None;
        self.level_go = false;
        self.travel = None;
        self.travel_done = None;
        self.rui_demo.set_curtain(false);
        self.game.flat.release_all();
        let chosen = self
            .new_scene
            .take()
            .and_then(|rel| Some(self.config.project_dir.as_ref()?.join(rel)));
        // С уровня-меню (Кам.3) игра начинается с первой сцены проекта.
        let first = chosen
            .or_else(|| self.config.first_scene.clone())
            .or_else(|| self.config.scene_file.clone());
        match first {
            // Объём 3D из меню (Жн.23): «Лесная башня».
            Some(first) if first.extension().is_some_and(|e| e == "rspace") => {
                self.open_space_file(&first);
            }
            Some(first) => self.open_flat_scene(first),
            None => tracing::warn!("Новая игра: у проекта нет первой сцены 2D"),
        }
    }

    /// Лист 2D на экран: файл открывается, и кадр переходит на него, если показывал
    /// объём 3D (уровень-меню или плитка «Витрины»).
    fn open_flat_scene(&mut self, path: std::path::PathBuf) {
        self.open_scene_file(path);
        if let Some(r) = self.renderer.as_mut()
            && r.scene() == DemoScene::Space
        {
            r.set_scene(DemoScene::File);
        }
    }

    /// Уровень-меню (Кам.3) снова за главным меню: начатая игра кончилась, «Продолжить»
    /// загрузит сохранение.
    fn open_menu_scene(&mut self, path: &std::path::Path) {
        tracing::info!("Уровень-меню: {}", path.display());
        if path.extension().is_some_and(|e| e == "rspace") {
            self.open_space_file(path);
        } else {
            self.open_flat_scene(path.to_path_buf());
        }
        self.shots = crate::shots::Shots::default();
        self.play_camera = None;
        self.rui_demo.forget_game();
    }

    /// Открывает файл сцены «3D» и показывает её; за файлом теперь и следим. `false` —
    /// файл не прочитался.
    fn open_space_file(&mut self, path: &std::path::Path) -> bool {
        let Some(r) = self.renderer.as_mut() else {
            return false;
        };
        match std::fs::read_to_string(path) {
            Ok(text) => {
                tracing::info!("Сцена 3D: файл {}", path.display());
                match reyvec_scene::SceneWatcher::with_models(path) {
                    Ok(w) => {
                        self.space_file_label = Some(w.path().display().to_string());
                        self.space_watcher = Some(w);
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Не удалось следить за файлом сцены 3D {}: {e}",
                            path.display()
                        );
                        self.space_watcher = None;
                        self.space_file_label = Some(path.display().to_string());
                    }
                }
                self.fly.release();
                // Папка файла: от неё скрипты, модели и таблица предметов проекта (оружие
                // героя), а не от прошлой сцены 3D.
                self.game.set_space_file_in(
                    r,
                    &text,
                    path.parent().map(std::path::Path::to_path_buf),
                );
                r.set_scene(DemoScene::Space);
                true
            }
            Err(e) => {
                tracing::warn!("Не прочитать {}: {e}", path.display());
                false
            }
        }
    }

    /// Открывает другой файл 2D-сцены: герой встаёт на место из него, за файлом теперь и
    /// следим.
    fn open_scene_file(&mut self, next: std::path::PathBuf) {
        self.open_scene_file_as(next, Open::Fresh);
    }

    /// То же; с `point` герой пришёл с другого уровня и появляется у этого предмета.
    fn open_scene_file_at(&mut self, next: std::path::PathBuf, point: Option<&str>) {
        match point {
            Some(point) => self.open_scene_file_as(next, Open::Travel(point)),
            None => self.open_scene_file_as(next, Open::Fresh),
        }
    }

    /// F5 в игре с проектом и контрольная точка (Пр.5): сохранить всю игру.
    fn save_game(&mut self) {
        if let Some(logic) = self.game.logic() {
            self.save_reply = Some(logic.save_game(
                &game_save_path(self.config.game_name.as_deref()),
                self.game_ui.coins(),
            ));
        }
    }

    /// Сохранить игру в ячейку `n` (Нв.3в): то же, что F5, в свой файл, рядом строка
    /// реплики (или имя уровня) и картинка кадра новеллы.
    fn save_slot(&mut self, n: usize) {
        let Some(logic) = self.game.logic() else {
            return;
        };
        let path = game_save_path(self.config.game_name.as_deref());
        let dir = path
            .parent()
            .unwrap_or(std::path::Path::new(""))
            .to_path_buf();
        let (line, background, people) = self.game_ui.story_for_slot();
        let text = if line.is_empty() {
            self.level_name.clone()
        } else {
            line
        };
        let people = [people[0].as_str(), people[1].as_str(), people[2].as_str()];
        let thumb = crate::save_slots::thumb(&background, people);
        crate::save_slots::write_extras(&dir, n, &text, thumb.as_deref());
        self.save_reply =
            Some(logic.save_game(&crate::save_slots::save_path(&dir, n), self.game_ui.coins()));
    }

    /// F9 в игре с проектом и «Продолжить» главного меню (Пр.5): загрузить всю игру —
    /// открыть уровень, на котором сохранились, и положить сохранение поверх.
    fn load_game(&mut self) {
        let path = game_save_path(self.config.game_name.as_deref());
        self.load_game_from(&path);
    }

    /// Загрузить всю игру из файла `path` (F9, «Продолжить», ячейка Нв.3в).
    fn load_game_from(&mut self, path: &std::path::Path) {
        // «Продолжить»: уровень начинается заново по времени и показывает название.
        self.level_time = 0.0;
        let path = path.to_path_buf();
        let save = std::fs::read_to_string(&path)
            .map_err(|_| "Сохранения игры ещё нет".to_owned())
            .and_then(|text| {
                reyvec_scene::GameSave::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
            });
        let save = match save {
            Ok(save) => save,
            Err(e) => {
                tracing::warn!("{e}");
                self.game_ui.toast(&e, true);
                return;
            }
        };
        // Путь уровня — от папки проекта, как у перехода между уровнями.
        let current = self
            .scene_watcher
            .as_ref()
            .map(|w| w.path().to_path_buf())
            .or_else(|| self.config.scene_file.clone());
        let root = current
            .as_deref()
            .and_then(reyvec_files::project::root_of)
            .or_else(|| {
                current
                    .as_deref()?
                    .parent()
                    .map(std::path::Path::to_path_buf)
            });
        let level = reyvec_files::path_of(root.as_deref(), &save.level);
        self.travel = None;
        self.travel_done = None;
        self.rui_demo.set_curtain(false);
        self.game.flat.release_all();
        self.loading_coins = Some(save.coins);
        self.open_scene_file_as(level, Open::Game(Box::new(save)));
    }

    fn open_scene_file_as(&mut self, next: std::path::PathBuf, open: Open<'_>) {
        // Этаж по зерну (Жн.10): `floors/x.rfloor@зерно#комната` — уровень-кусочек.
        let (next, key) = match self.floor_level(next) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("{e}");
                self.game_ui.toast(&e, true);
                return;
            }
        };
        let text = match std::fs::read_to_string(&next) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("Не прочитать файл сцены «{}»: {e}", next.display());
                return;
            }
        };
        let text = match &self.floor {
            Some((f, _, i)) if key.is_some() => f.rewrite(*i, &text),
            _ => text,
        };
        tracing::info!("Следующая сцена: {}", next.display());
        self.level_name = level_title(&next, &text);
        self.puzzle = reyvec_scene::SceneFile::parse(&text)
            .ok()
            .and_then(|f| f.puzzle);
        if let Some((f, _, _)) = self.floor.as_ref().filter(|_| key.is_some()) {
            self.level_name = format!("{} · зерно {}", self.level_name, f.seed);
        }
        self.level_coins_from = self.game_ui.coins();
        // Уровень пройден: его монеты и время — в итог игры (Дм.8х).
        self.game_total = self
            .game_total
            .with_level(self.level_coins, self.level_time);
        self.level_time = 0.0;
        match reyvec_scene::SceneWatcher::new(&next) {
            Ok(w) => {
                self.scene_file_label = Some(w.path().display().to_string());
                self.scene_watcher = Some(w);
            }
            Err(e) => tracing::warn!("Не удалось следить за файлом {}: {e}", next.display()),
        }
        if let Some(r) = self.renderer.as_mut() {
            r.set_scene_dir(next.parent().map(std::path::Path::to_path_buf));
            self.game
                .flat
                .name_level(&key.clone().unwrap_or_else(|| level_key(&next)));
            match open {
                Open::Travel(point) => self.game.travel_scene_file(r, &text, point),
                Open::Fresh => self.game.switch_scene_file(r, &text),
                Open::Game(save) => self.game.load_game_file(r, *save, &text),
            }
            r.set_follow(true);
        }
    }
}

impl App {
    /// Клавиши задачки (Жн.11): R — с начала, Z и Backspace — отменить ход.
    fn puzzle_key(&mut self, code: KeyCode) {
        if self.game_ui.menu_open() || self.level_done.is_some() {
            return;
        }
        if let Some(logic) = self.game.logic() {
            logic.undo(code == KeyCode::KeyR);
        }
        // С начала — и время с нуля: звёзды за время честные.
        if code == KeyCode::KeyR {
            self.level_time = 0.0;
        }
    }

    /// Задачка решена (Жн.11): лучшие звёзды — в профиль игрока (экран выбора задачек).
    fn puzzle_solved(&mut self) {
        let (Some(view), Some(p), Some(logic)) = (
            puzzle_view(&self.game, self.puzzle.as_ref(), self.level_time),
            self.puzzle.as_ref(),
            self.game.logic(),
        ) else {
            return;
        };
        if p.id.trim().is_empty() {
            return;
        }
        let key = reyvec_scene::puzzle_stars_key(p.id.trim());
        let mut m = reyvec_script::lock_progress(logic.progress());
        let best = match m.profile.get(&key) {
            Some(reyvec_script::Value::Int(n)) => *n,
            _ => 0,
        };
        if best < i64::from(view.stars) {
            m.set(
                reyvec_script::Layer::Profile,
                &key,
                reyvec_script::Value::Int(i64::from(view.stars)),
            );
        }
    }

    /// Уровень пройден (Жн.11): отметка в профиль — экран выбора открывает следующую
    /// главу или этаж.
    fn level_passed(&mut self) {
        let level = self.game.flat.level_name().to_owned();
        let Some(logic) = self.game.logic() else {
            return;
        };
        if level.is_empty() {
            return;
        }
        let mut m = reyvec_script::lock_progress(logic.progress());
        m.set(
            reyvec_script::Layer::Profile,
            &reyvec_scene::level_done_key(&level),
            reyvec_script::Value::Bool(true),
        );
    }

    /// Уровень этажа (Жн.10): `floors/x.rfloor[@зерно][#комната]` — разложить этаж
    /// (или взять уже разложенный) и вернуть файл кусочка и ключ уровня. Обычный уровень
    /// — как есть, этажа больше нет.
    fn floor_level(
        &mut self,
        next: std::path::PathBuf,
    ) -> Result<(std::path::PathBuf, Option<String>), String> {
        use reyvec_scene::floor;
        let root = reyvec_files::project::root_of(&next)
            .or_else(|| next.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_default();
        let rel = reyvec_scene::world_map::relative(&root, &next);
        let Some((file, seed, room)) = floor::parse_level(&rel) else {
            self.floor = None;
            return Ok((next, None));
        };
        let same = self
            .floor
            .as_ref()
            .is_some_and(|(f, _, _)| f.file == file && seed == Some(f.seed));
        if !same {
            let f = floor::Floor::load(&root, file, seed)?;
            let map = f.map(|piece| {
                let path = root.join(piece);
                std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|t| reyvec_scene::SceneFile::parse_in(&t, path.parent()).ok())
                    .map_or([[-1.0, -1.0], [1.0, 1.0]], |s| floor::bounds_of(&s))
            });
            tracing::info!("Этаж {file}: зерно {}, комнат {}", f.seed, f.rooms.len());
            self.floor = Some((f, map, 0));
        }
        let Some((f, _, here)) = self.floor.as_mut() else {
            return Ok((next, None));
        };
        let Some(r) = f.rooms.get(room) else {
            return Err(format!("{rel}: на этаже нет комнаты {room}"));
        };
        *here = room;
        Ok((
            root.join(&r.piece),
            Some(floor::level(&f.file, f.seed, room)),
        ))
    }
}

/// Задачка уровня сейчас (Жн.11): ходы из памяти игры, время — время уровня.
fn puzzle_view(
    game: &crate::GameHost,
    p: Option<&reyvec_scene::PuzzleDesc>,
    seconds: f64,
) -> Option<crate::rui_demo::PuzzleView> {
    let p = p?;
    let moves = game.logic().map_or(0, |l| {
        reyvec_script::lock_progress(l.progress()).number(reyvec_scene::PUZZLE_MOVES) as u32
    });
    Some(crate::rui_demo::PuzzleView {
        moves,
        par: p.par,
        stars: p.stars(moves, seconds),
        time: p.time.max(0.0).ceil() as u32,
        seconds: seconds as u32,
    })
}

/// Как открыть файл сцены.
enum Open<'a> {
    /// Заново: герой на месте из файла, память уровней пуста.
    Fresh,
    /// Герой пришёл с другого уровня к этому предмету (Пр.2).
    Travel(&'a str),
    /// Уровень из сохранения игры (Пр.5).
    Game(Box<reyvec_scene::GameSave>),
}

impl App {
    /// E в сцене «3D»: у героя сначала «Место» рядом (Жн.5 в 3D), потом кнопка под
    /// взглядом (9.17б). Что вышло — надписью.
    fn space_use(&mut self) {
        if let Some((name, look)) = self.game.space.use_spot() {
            let text = if look.is_empty() { name } else { look };
            self.game_ui.toast(&text, false);
        } else if let Some(r) = self.renderer.as_mut()
            && let Some(name) = self.game.space_press(r)
        {
            self.game_ui.toast(&format!("Нажата «{name}»"), false);
        }
    }
}

/// Название уровня для игрока (Дм.5): `title` файла сцены, без него — имя файла.
fn level_title(path: &std::path::Path, text: &str) -> String {
    reyvec_scene::SceneFile::parse(text)
        .ok()
        .and_then(|f| f.title)
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

/// Файл сохранения всей игры (Пр.5). У каждой игры своя папка по её имени (Дм.1),
/// чтобы демо и пример движка не затирали сохранения друг друга.
/// Что игрок открыл за все игры (Нв.5): файл рядом с сохранениями игры.
/// Файл профиля игрока рядом с сохранениями игры (Жн.1).
const PROFILE_FILE: &str = "profile.ron";

fn unlocked_path(game: Option<&str>) -> std::path::PathBuf {
    game_save_path(game).with_file_name(reyvec_story::extras::Unlocked::FILE)
}

pub fn game_save_path(game: Option<&str>) -> std::path::PathBuf {
    let saves = crate::controls::controls_path().with_file_name("saves");
    match game.map(save_folder) {
        Some(folder) => saves.join(folder).join("game.ron"),
        None => saves.join("game.ron"),
    }
}

/// Имя папки сохранений из имени игры: буквы, цифры, пробел, `-` и `_`, прочее — `_`.
fn save_folder(game: &str) -> String {
    let name: String = game
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.trim_matches(['_', ' ']).is_empty() {
        "игра".into()
    } else {
        name
    }
}

/// След героя для автопроверок: сколько нажатий дошло до окна и когда о нём писали.
#[derive(Default)]
struct HeroTrace {
    keys: u64,
    said: Option<std::time::Instant>,
}

/// Разговор сюжета сцены ждёт игрока (герой стоит, клавиши у окна диалога).
fn talk_waits(game: &crate::GameHost) -> bool {
    game.logic()
        .and_then(|l| l.story())
        .is_some_and(|s| reyvec_script::talk_waits(&s))
}

/// Папка проекта игры: где лежит `project.ron` над сценой `current`; без файла проекта —
/// папка сцены. От неё считаются пути уровней и голосов реплик.
fn project_root(current: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    current
        .and_then(reyvec_files::project::root_of)
        .or_else(|| current?.parent().map(std::path::Path::to_path_buf))
}

/// Имя уровня для сохранения (Пр.5): путь файла от папки проекта с прямыми чертами;
/// без проекта — имя файла.
fn level_key(scene: &std::path::Path) -> String {
    let full = std::path::absolute(scene).unwrap_or_else(|_| scene.to_path_buf());
    let inside = reyvec_files::project::root_of(&full).and_then(|root| {
        full.strip_prefix(&root)
            .ok()
            .map(std::path::Path::to_path_buf)
    });
    match inside {
        Some(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        None => scene
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Сколько экран темнеет перед новым уровнем и сколько светлеет после (Пр.2).
const TRAVEL_FADE: std::time::Duration = std::time::Duration::from_millis(280);

/// Файл сцены после `current` в его папке: `*.ron` по алфавиту, после последнего — первый.
/// Файл сохранения сцены `scene` (9.12): `settings/saves/<имя без .ron>.ron`.
fn save_path(scene: &std::path::Path) -> std::path::PathBuf {
    let stem = scene
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "сцена".into());
    crate::controls::controls_path()
        .with_file_name("saves")
        .join(format!("{stem}.ron"))
}

/// Свободный файл записи игры для сцены `scene` (Дт.2):
/// `settings/replays/<имя без окончания>-<N>.rreplay`; для тестов (Дт.7) —
/// `tests/replays` папки проекта, где лежит `project.ron` (без проекта — рядом со сценой).
fn replay_path(scene: &std::path::Path, to: crate::console::RecordTo) -> std::path::PathBuf {
    let stem = scene
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "сцена".into());
    let dir = match to {
        crate::console::RecordTo::Settings => {
            crate::controls::controls_path().with_file_name("replays")
        }
        crate::console::RecordTo::Tests => {
            let full = std::path::absolute(scene).unwrap_or_else(|_| scene.to_path_buf());
            project_root(Some(&full))
                .unwrap_or_default()
                .join("tests")
                .join("replays")
        }
    };
    (1u32..)
        .map(|n| dir.join(format!("{stem}-{n}.{}", reyvec_scene::replay::REPLAY_EXT)))
        .find(|p| !p.exists())
        .expect("свободное имя найдётся")
}

fn next_scene_path(current: &std::path::Path) -> Option<std::path::PathBuf> {
    let dir = current.parent()?;
    let mut all: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| reyvec_scene::ext::is_scene_file(p) && p.is_file())
        .collect();
    all.sort();
    let name = current.file_name()?;
    let at = all.iter().position(|p| p.file_name() == Some(name));
    let next = at.map_or(0, |i| (i + 1) % all.len());
    all.get(next).cloned()
}

impl App {
    /// Клавиша, кнопка мыши или колесо в сцене с героем; `true` — событие забрали экраны
    /// игры, меню или сам герой. Отсюда же играет сценарий.
    fn game_input(&mut self, input: Input, down: bool, repeat: bool, panel_took: bool) -> bool {
        // Клавиша действия игры нажимает блок с `.hotkey(действие)` (Вз.3).
        let capturing = self.game_ui.capturing();
        if !panel_took
            && !capturing
            && down
            && !repeat
            && !input.is_mouse()
            && self.rui_demo.hotkey(
                &self.game_ui.action_names_of(input),
                self.game_ui.menu_open(),
            )
        {
            return true;
        }
        // Управление (6.12): клавиши, кнопки мыши и колесо в сцене с героем идут через
        // схемы (консоль, меню, игра, песочница) — нажатие получает верхняя схема, у
        // которой оно что-то значит. Без игры всё достаётся песочнице, как раньше.
        if down
            && !repeat
            && let Some(trace) = &mut self.trace
        {
            trace.keys += 1;
        }
        // Меню ждёт клавишу или кнопку для назначения (6.10б): её забирает меню.
        if self.game_ui.capturing() {
            if down && !repeat {
                self.game_ui.capture_input(input);
            }
            return true;
        }
        // Щелчок по панели песочницы — панели, а не игре.
        if panel_took && down && input.is_mouse() && !self.game_ui.menu_open() {
            return true;
        }
        // Разговор и журнал сюжета (Сю.7): цифры, пробел, Enter, J.
        if !repeat && self.game_ui.story_key(input, down) {
            return true;
        }
        let stack = schemes(
            true,
            self.game_ui.menu_open(),
            self.game_ui.console.is_open(),
        );
        match self.game_ui.controls().route(&stack, input) {
            Route::Sandbox => {}
            Route::Ui => return true,
            // У игрока консоли нет.
            Route::OpenConsole | Route::CloseConsole if self.config.player => return true,
            Route::OpenConsole | Route::CloseConsole => {
                if down && !repeat {
                    self.game_ui.console.toggle();
                    if self.game_ui.console.is_open() {
                        self.game.flat.release_all();
                    }
                }
                return true;
            }
            // За главным меню (Пр.4) игры ещё нет: ни паузы, ни героя.
            Route::OpenMenu | Route::Menu(_) | Route::Game(_)
                if self.rui_demo.main_menu_shown() =>
            {
                return true;
            }
            Route::OpenMenu => {
                if down && !repeat {
                    self.game_ui.escape();
                    self.dragging = false;
                    self.game.flat.release_all();
                }
                return true;
            }
            Route::Menu(key) => {
                if down {
                    // Меню из файла выбирает кнопки само; «назад» — у игры.
                    if self.game_ui.file_menu && key != MenuAction::Back {
                        self.rui_demo.pause_key(key);
                    } else {
                        self.game_ui.menu_key(key);
                    }
                }
                return true;
            }
            Route::Game(action) => {
                if repeat {
                    return true;
                }
                let aimed = down
                    && input.is_mouse()
                    && action == Action::Attack
                    && self.game_ui.controls().attack_toward_cursor();
                if aimed && let Some(logic) = self.game.logic() {
                    logic.press_aimed(action);
                } else {
                    self.game.flat.action(action, down);
                }
                // Колесо — щелчок: нажато и сразу отпущено.
                if matches!(input, Input::Wheel(_)) {
                    self.game.flat.action(action, false);
                }
                return true;
            }
            Route::GameOwn(i) => {
                if repeat {
                    return true;
                }
                self.game.flat.custom_action(i, down);
                if matches!(input, Input::Wheel(_)) {
                    self.game.flat.custom_action(i, false);
                }
                return true;
            }
            Route::Camera => {
                self.dragging = down && !panel_took;
                return true;
            }
        }
        false
    }

    /// Шаг сценария: он смотрит на экран и нажимает вместо человека.
    fn play_scenario(&mut self, event_loop: &ActiveEventLoop) {
        use crate::scenario::{Act, Cam3, Hero, Label, Seen};
        let Some(mut scenario) = self.scenario.take() else {
            return;
        };
        let mut seen = Seen::default();
        if let Some(r) = self.renderer.as_ref() {
            seen.gpu_ms = r.gpu_timings().map(|t| t.total_ms);
            if let Some(w) = &self.window {
                let size = w.inner_size();
                let c = r.camera();
                seen.camera = Some((
                    [c.center.x, c.center.y],
                    c.zoom,
                    [f64::from(size.width), f64::from(size.height)],
                ));
            }
            seen.passes = r.gpu_timings().map_or_else(Vec::new, |t| {
                t.passes.iter().map(|p| (p.name.to_owned(), p.ms)).collect()
            });
            if r.scene() == DemoScene::Space {
                let c = r.space_camera();
                seen.space_camera = Some(Cam3 {
                    eye: c.eye.to_array(),
                    yaw: c.yaw,
                    pitch: c.pitch,
                });
                seen.meshes_ready = !r.space_triangles() || r.space_meshes_ready();
            }
            seen.hero = r.file_player().map(|p| Hero {
                at: p.at,
                hp: p.hp,
                coins: self.game_ui.coins(),
                keys: p.keys,
                on_ground: p.on_ground,
                anim: p.anim,
            });
            if !scenario.measuring() {
                let [x, y] = r
                    .view_rect()
                    .map_or([0.0, 0.0], |r| [r[0] as f32, r[1] as f32]);
                let labels = self.rui_demo.labels().into_iter().map(|l| Label {
                    button: l.button,
                    text: l.text,
                    rect: [l.rect[0] + x, l.rect[1] + y, l.rect[2] + x, l.rect[3] + y],
                });
                seen.labels = labels.collect();
                seen.over = self.rui_demo.over_button();
            }
        }
        let acts = scenario.drive(crate::clock::since(self.game_start).as_secs_f64(), &seen);
        self.scenario_ok = scenario.finished();
        self.acting = true;
        for act in acts {
            let device_id = winit::event::DeviceId::dummy();
            let event = match act {
                // Панель счётчиков, сохранить и загрузить: в окне эти клавиши идут мимо
                // управления игрой.
                Act::Key(Input::Key(KeyCode::F1), down) => {
                    if down && let Some(panel) = self.panel.as_mut() {
                        panel.toggle();
                    }
                    continue;
                }
                Act::Key(Input::Key(KeyCode::F6), down) => {
                    if down {
                        self.toggle_debug_view(None);
                    }
                    continue;
                }
                Act::Key(Input::Key(code @ (KeyCode::F5 | KeyCode::F9)), down) => {
                    if down {
                        self.save_or_load(code == KeyCode::F5);
                    }
                    continue;
                }
                Act::Key(
                    Input::Key(code @ (KeyCode::KeyR | KeyCode::KeyZ | KeyCode::Backspace)),
                    down,
                ) if self.puzzle.is_some() => {
                    if down {
                        self.puzzle_key(code);
                    }
                    continue;
                }
                // Q в игре 2D: мышь берёт тело или ящик с `mouse` под собой (как в окне).
                Act::Key(Input::Key(KeyCode::KeyQ), down)
                    if self
                        .renderer
                        .as_ref()
                        .is_some_and(|r| r.scene() == DemoScene::File) =>
                {
                    self.grabbing = down;
                    continue;
                }
                // В сцене «3D» клавиши ведут камеру и героя 3D (Жн.23).
                Act::Key(Input::Key(code), down)
                    if self
                        .renderer
                        .as_ref()
                        .is_some_and(|r| r.scene() == DemoScene::Space) =>
                {
                    if code == crate::fly::STRIKE_KEY && self.game.space.hero().is_some() {
                        if down {
                            self.game.space.strike();
                        }
                        continue;
                    }
                    if code == crate::fly::DASH_KEY && self.game.space.hero().is_some() {
                        if down {
                            self.game.space.dash();
                        }
                        continue;
                    }
                    if code == crate::fly::USE_KEY && self.game.space.hero().is_some() {
                        if down {
                            self.space_use();
                        }
                        continue;
                    }
                    if !self.fly.key(code, down) && down {
                        scenario.ignored(Input::Key(code));
                    }
                    continue;
                }
                Act::Key(input, down) => {
                    if !self.game_input(input, down, false, false) && down {
                        scenario.ignored(input);
                    }
                    continue;
                }
                Act::Shot => {
                    if !self.renderer.as_mut().is_some_and(|r| r.request_snapshot()) {
                        scenario.shot_done(Err("видеокарта не умеет копировать окно".into()));
                    }
                    continue;
                }
                Act::Camera(c) => {
                    if let Some(r) = self.renderer.as_mut() {
                        let mut camera = r.space_camera();
                        camera.eye = glam::Vec3::from(c.eye);
                        camera.yaw = c.yaw;
                        camera.pitch = c.pitch;
                        r.set_space_camera(camera);
                    }
                    continue;
                }
                Act::CameraHome => {
                    if let Some(r) = self.renderer.as_mut() {
                        r.set_space_camera(r.space_home_camera());
                    }
                    continue;
                }
                Act::Triangles(on) => {
                    if let Some(r) = self.renderer.as_mut() {
                        r.settings_mut().space_triangles = on;
                        tracing::info!(
                            "Сценарий: режим 3D {}",
                            if on {
                                "«треугольники»"
                            } else {
                                "«лучи»"
                            }
                        );
                    }
                    continue;
                }
                Act::ModelMaps(on) => {
                    if let Some(r) = self.renderer.as_mut() {
                        r.settings_mut().model_shadow_maps = on;
                        tracing::info!(
                            "Сценарий: тени моделей {}",
                            if on { "картами" } else { "лучами" }
                        );
                    }
                    continue;
                }
                Act::ModelRt(on) => {
                    if let Some(r) = self.renderer.as_mut() {
                        r.settings_mut().model_rt_shadows = on;
                        tracing::info!(
                            "Сценарий: тени моделей через RT-ядра {}",
                            if on { "вкл" } else { "выкл" }
                        );
                    }
                    continue;
                }
                Act::Move([x, y]) => WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(f64::from(x), f64::from(y)),
                },
                Act::Click(down) => WindowEvent::MouseInput {
                    device_id,
                    state: if down {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    },
                    button: MouseButton::Left,
                },
            };
            if let Some(id) = self.window.as_ref().map(|w| w.id()) {
                self.window_event(event_loop, id, event);
            }
        }
        self.acting = false;
        self.scenario = Some(scenario);
        if self.scenario_ok.is_some() {
            self.close(event_loop);
        }
    }
}

/// Куда пишется несжатый ролик: сам файл, а для `.mp4`/`.webm` — `.avi` рядом (Рл.3).
fn raw_movie_path(path: &std::path::Path) -> std::path::PathBuf {
    if reyvec_video::wants_compression(path) {
        path.with_extension("avi")
    } else {
        path.to_path_buf()
    }
}

/// Пережать записанный `.avi` в `.mp4`/`.webm`, если просили (Рл.3). Без ffmpeg ролик
/// остаётся `.avi`.
fn compress_movie(avi: &std::path::Path, wanted: &std::path::Path) {
    if !reyvec_video::wants_compression(wanted) {
        return;
    }
    let Some(ffmpeg) = reyvec_video::find_ffmpeg() else {
        tracing::warn!(
            "Ролик: ffmpeg не найден, поэтому остался несжатым: {}. Поставь ffmpeg \
             (winget install ffmpeg) или укажи путь к нему в REYVEC_FFMPEG",
            avi.display()
        );
        return;
    };
    let started = std::time::Instant::now();
    match reyvec_video::compress(&ffmpeg, avi, wanted) {
        Ok(c) => {
            tracing::info!(
                "Ролик сжат: {} — {:.1} МБ ({}), за {:.1} с",
                c.path.display(),
                c.bytes as f64 / 1e6,
                c.video_codec,
                started.elapsed().as_secs_f64()
            );
            if let Err(e) = std::fs::remove_file(avi) {
                tracing::warn!("Ролик: несжатый {} не удалился: {e}", avi.display());
            }
        }
        Err(e) => tracing::error!("Ролик не сжался, остался {}: {e}", avi.display()),
    }
}

/// Кадры в ролик (Рл.1); первый кадр начинает запись своим размером.
fn movie_push(
    movie: &mut Option<reyvec_video::Recorder>,
    path: Option<&std::path::Path>,
    images: Vec<crate::snapshot::FrameImage>,
) {
    let Some(path) = path else { return };
    let path = &raw_movie_path(path);
    for image in images {
        if movie.is_none() {
            let fps = crate::clock::fixed_fps().unwrap_or(60);
            let rate = Some(reyvec_audio::OFFLINE_RATE);
            match reyvec_video::Recorder::start(path, image.width, image.height, fps, rate) {
                Ok(r) => {
                    tracing::info!(
                        "Ролик: пишу {} ({}×{}, {fps} кадров в секунду)",
                        path.display(),
                        image.width,
                        image.height
                    );
                    *movie = Some(r);
                }
                Err(e) => {
                    tracing::error!("Ролик не начался: {e}");
                    return;
                }
            }
        }
        if let Some(r) = movie.as_mut() {
            r.push(image.width, image.height, image.rgba);
        }
    }
}

impl App {
    /// Дописать ролик (Рл.1) и сказать, что вышло.
    fn finish_movie(&mut self) {
        let Some(r) = self.movie.take() else { return };
        match r.finish() {
            Ok(m) => {
                let seconds = m.frames as f64 / f64::from(m.fps.max(1));
                tracing::info!(
                    "Ролик записан: {} — {} кадров ({seconds:.1} с, звука {:.1} с), {:.0} МБ{}{}",
                    m.path.display(),
                    m.frames,
                    m.audio_seconds,
                    m.bytes as f64 / 1e6,
                    if m.skipped > 0 {
                        format!(", пропущено кадров другого размера: {}", m.skipped)
                    } else {
                        String::new()
                    },
                    if m.full {
                        ", файл дорос до 4 ГБ"
                    } else {
                        ""
                    },
                );
            }
            Err(e) => {
                tracing::error!("Ролик не дописан: {e}");
                return;
            }
        }
        if let Some(wanted) = self.config.movie.as_deref() {
            compress_movie(&raw_movie_path(wanted), wanted);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(e) = self.create_window(event_loop) {
            self.fail(event_loop, e);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Играет сценарий: мышь и клавиши человека и потеря окном фокуса ему не мешают.
        if self.scenario.is_some() && !self.acting && from_a_person(&event) {
            return;
        }
        let mut panel_took = false;
        if let (Some(panel), Some(window)) = (self.panel.as_mut(), &self.window) {
            panel_took = panel.on_window_event(window, &event);
        }
        let in_game = self
            .renderer
            .as_ref()
            .is_some_and(|r| r.scene() == DemoScene::File);
        // Экран интерфейса из ui/demo.rui (И.2б): пока он показан, его кнопки получают
        // мышь, Tab, стрелки и Enter раньше игры и камеры. Меню паузы из ui/pause.rui
        // (И.4в) получает мышь, пока не ждёт клавишу или кнопку для назначения.
        if !panel_took {
            let pause = in_game && self.game_ui.menu_open() && !self.game_ui.capturing();
            let offset = self
                .renderer
                .as_ref()
                .and_then(|r| r.view_rect())
                .map_or([0.0, 0.0], |r| [r[0] as f32, r[1] as f32]);
            if self
                .rui_demo
                .on_event(&event, offset, self.modifiers.shift_key(), pause)
            {
                return;
            }
        }
        if in_game
            && let Some((input, down, repeat)) = input_of(&event)
            && self.game_input(input, down, repeat, panel_took)
        {
            return;
        }
        // Игроку служебные клавиши и колесо песочницы не достаются (Дм.8а).
        if self.config.player && !player_may(&event) {
            return;
        }
        // Сцена «3D» (7.1): клавиши полёта, мышь и колесо — камере.
        if self
            .renderer
            .as_ref()
            .is_some_and(|r| r.scene() == DemoScene::Space)
            && self.space_event(&event, panel_took)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close(event_loop),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => self.close(event_loop),
            WindowEvent::Focused(false) => {
                // Отпускание клавиш, пока окно не в фокусе, оно не узнает.
                self.game.flat.release_all();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F1),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(panel) = self.panel.as_mut() {
                    panel.toggle();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F12),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                self.apply(PanelAction::Snapshot);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if code == KeyCode::KeyN && in_game && self.scene_watcher.is_some() => {
                // Уже в сцене из файла: N берёт следующий файл сцены из той же папки.
                self.next_scene_file();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code @ (KeyCode::F5 | KeyCode::F9)),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if in_game => self.save_or_load(code == KeyCode::F5),
            // Задачка (Жн.11): R — с начала, Z и Backspace — отменить ход.
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key:
                            PhysicalKey::Code(
                                code @ (KeyCode::KeyR | KeyCode::KeyZ | KeyCode::Backspace),
                            ),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } if in_game && self.puzzle.is_some() => self.puzzle_key(code),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyY),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if in_game => self.blast_at_cursor(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyY),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self
                .renderer
                .as_ref()
                .is_some_and(|r| r.scene() == DemoScene::Space) =>
            {
                // Взрыв в сцене «3D» (9.15): перед камерой.
                if let Some(r) = self.renderer.as_mut()
                    && self.game.space_blast(r).is_none()
                {
                    self.game_ui
                        .toast("В этой сцене 3D нет тел физики (body)", true);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyQ),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } if in_game => {
                // Пока Q зажата, мышь тащит тело или частицу мягкого тела под собой.
                // Кнопки мыши в игре заняты (удар, рывок, камера, решение 0015).
                self.grabbing = state == ElementState::Pressed;
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.scene_for_key(code).is_some() => {
                if let Some(scene) = self.scene_for_key(code) {
                    self.apply(PanelAction::Scene(scene));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyM),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    // Если видеокарта не умеет следующий вариант, пропускаем его.
                    let mut next = r.msaa().next();
                    for _ in 0..3 {
                        if r.msaa_supported(next) == next {
                            break;
                        }
                        next = next.next();
                    }
                    self.apply(PanelAction::Msaa(next));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyP),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let on = !r.compact_scene();
                    self.apply(PanelAction::CompactScene(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyG),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let on = !r.perceptual_edges();
                    self.apply(PanelAction::PerceptualEdges(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyF),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let fill = r.fill().next();
                    self.apply(PanelAction::Fill(fill));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyB),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let on = !r.glow();
                    self.apply(PanelAction::Glow(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F3),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                // Shift+F3: «откуда взялось» каждое свойство экрана — в лог и консоль (~).
                if self.modifiers.shift_key() {
                    self.rui_demo.log_origins();
                } else {
                    self.rui_demo.toggle();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F6),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => self.toggle_debug_view(None),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F4),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => self.rui_demo.next_theme(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F2),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                // F2 только в сцене из файла: тот же уровень плоским или объёмом.
                if let Some(r) = self.renderer.as_ref()
                    && r.scene() == DemoScene::File
                {
                    let on = !r.level_view();
                    self.apply(PanelAction::LevelView(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyX),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                // X только в сцене «3D»: в сцене из файла это рывок персонажа.
                if let Some(r) = self.renderer.as_ref()
                    && r.scene() == DemoScene::Space
                {
                    let on = !r.space_smooth().0;
                    self.apply(PanelAction::SpaceSmooth(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyD),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let on = !r.dither();
                    self.apply(PanelAction::Dither(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyZ),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(r) = self.renderer.as_ref() {
                    let on = !r.zoom();
                    self.apply(PanelAction::Zoom(on));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyT),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(next) = self
                    .renderer
                    .as_ref()
                    .and_then(|r| r.scene().stress_variant())
                {
                    self.apply(PanelAction::Scene(next));
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyU),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self
                .renderer
                .as_ref()
                .is_some_and(|r| r.scene() == DemoScene::File) =>
            {
                self.apply(PanelAction::LoadPicture(!self.modifiers.shift_key()));
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyU),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self
                .renderer
                .as_ref()
                .is_some_and(|r| r.scene() == DemoScene::Space) =>
            {
                // Человечек в сцене «3D» (9.17): ходить или летать.
                if let Some(r) = self.renderer.as_mut() {
                    match self.game.space_walk_toggle(r) {
                        Ok(true) => self.game_ui.toast(crate::fly::WALK_HINT, false),
                        Ok(false) => self.game_ui.toast("Полёт камерой", false),
                        Err(e) => self
                            .game_ui
                            .toast(&format!("Ходить здесь нельзя: {e}"), true),
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyO),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                let on = !self.audio.stats().music;
                self.apply(PanelAction::Music(on));
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyV),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if let Some(on) = self.renderer.as_ref().and_then(|r| r.particle_stats()) {
                    self.apply(PanelAction::Fountain(!on.fountain));
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyR | KeyCode::Home),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                self.apply(PanelAction::ResetCamera);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (true, Some(prev), Some(r), Some(w)) = (
                    self.dragging,
                    self.cursor,
                    self.renderer.as_mut(),
                    &self.window,
                ) {
                    let size = w.inner_size();
                    // 2.5D-вид (7.9): мышь облетает уровень вокруг середины вида, герой
                    // и игра те же. Пол-окна по ширине — 90°.
                    if r.scene() == DemoScene::File && r.level_view() {
                        let k = 180.0 / f64::from(size.width.max(1));
                        r.orbit_level(
                            ((prev.x - position.x) * k) as f32,
                            ((position.y - prev.y) * k) as f32,
                        );
                        self.cursor = Some(position);
                        return;
                    }
                    let delta = to_screen(position, size) - to_screen(prev, size);
                    let mut camera = r.camera();
                    camera.pan_screen(delta);
                    r.set_camera(camera);
                    // Камеру тащат мышью: за персонажем она больше не идёт (R вернёт).
                    if delta != Vec2::ZERO {
                        r.set_follow(false);
                    }
                }
                self.cursor = Some(position);
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.dragging = false;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                // Панель забирает нажатия над собой: там мышь камеру не двигает.
                self.dragging = state == ElementState::Pressed && !panel_took;
            }
            WindowEvent::MouseWheel { delta, .. } if !panel_took => {
                // Один щелчок колеса: в 1,2 раза. Тачпад даёт пиксели: та же скорость
                // примерно на 50 пикселей.
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 50.0,
                };
                if let (Some(r), Some(w)) = (self.renderer.as_mut(), &self.window) {
                    let size = w.inner_size();
                    let at = self
                        .cursor
                        .map_or(Point::ZERO, |c| to_screen(c, size).to_point());
                    let mut camera = r.camera();
                    camera.zoom_at(at, ZOOM_STEP.powf(steps));
                    r.set_camera(camera);
                }
            }
            WindowEvent::Resized(size) => {
                self.minimized = size.width == 0 || size.height == 0;
                if let Some(r) = &mut self.renderer {
                    r.resize();
                }
                if let (false, Some(w)) = (self.minimized, &self.window) {
                    w.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.play_scenario(event_loop);
                self.redraw(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Свёрнутое или закрываемое окно не рисуем и не крутим цикл впустую: ждём событий.
        if self.minimized || self.closing {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        event_loop.set_control_flow(ControlFlow::Poll);
        if self.config.hidden && self.window.is_some() {
            self.play_scenario(event_loop);
            self.redraw(event_loop);
        } else if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // Сначала Vulkan, потом панель и окно.
        self.renderer = None;
        self.panel = None;
        self.window = None;
    }
}

/// Счётчик кадров для заголовка окна.
struct FrameStats {
    adapter: String,
    mode: &'static str,
    last_title: Instant,
    frames_since_title: u32,
    /// Замеры видеокарты с прошлого обновления заголовка.
    gpu: GpuTimingAverage,
    /// Последние посчитанные значения (раз в полсекунды): для панели.
    fps: f64,
    ms: f64,
    gpu_avg: Option<GpuFrameTimings>,
    /// Время процессора на экраны `.rui` за те же полсекунды (стабилизация UI).
    ui_cost: reyvec_ui::UiCost,
}

impl FrameStats {
    fn new(now: Instant) -> Self {
        Self {
            adapter: String::new(),
            mode: "",
            last_title: now,
            frames_since_title: 0,
            gpu: GpuTimingAverage::default(),
            fps: 0.0,
            ms: 0.0,
            gpu_avg: None,
            ui_cost: reyvec_ui::UiCost::default(),
        }
    }

    /// Учитывает кадр. Раз в полсекунды возвращает новый заголовок окна.
    fn frame(&mut self, now: Instant, base: &str) -> Option<String> {
        self.frames_since_title += 1;
        let elapsed = now.duration_since(self.last_title);
        if elapsed < TITLE_INTERVAL {
            return None;
        }
        let fps = f64::from(self.frames_since_title) / elapsed.as_secs_f64();
        let ms = elapsed.as_secs_f64() * 1000.0 / f64::from(self.frames_since_title);
        self.last_title = now;
        self.frames_since_title = 0;
        self.gpu_avg = self.gpu.average();
        self.fps = fps;
        self.ms = ms;
        let gpu_ms = self.gpu_avg.as_ref().map(|t| t.total_ms);
        self.gpu.clear();
        Some(format_title(
            base,
            &self.adapter,
            self.mode,
            fps,
            ms,
            gpu_ms,
        ))
    }
}

/// Событие окна, которое у игрока (Дм.8а) доходит до песочницы: всё, кроме клавиш и
/// колеса, а из клавиш — F5, F9 (сохранить и загрузить игру) и F12 (снимок кадра).
fn player_may(event: &WindowEvent) -> bool {
    match event {
        WindowEvent::KeyboardInput { event, .. } => matches!(
            event.physical_key,
            PhysicalKey::Code(KeyCode::F5 | KeyCode::F9 | KeyCode::F12)
        ),
        WindowEvent::MouseWheel { .. } => false,
        _ => true,
    }
}

fn format_title(
    base: &str,
    adapter: &str,
    mode: &str,
    fps: f64,
    ms: f64,
    gpu_ms: Option<f64>,
) -> String {
    let gpu = gpu_ms.map_or(String::new(), |g| format!(", видеокарта {g:.2} мс"));
    format!("{base} | {adapter} | {fps:.0} FPS, {ms:.2} мс{gpu} | {mode}")
}

/// Сохраняет снимок кадра в `snapshots` рядом с программой. PNG пишется в отдельном потоке,
/// чтобы не задерживать кадры. Возвращает имя файла.
fn save_snapshot(image: reyvec_gpu::FrameImage) -> Option<(String, std::thread::JoinHandle<()>)> {
    let dir = crate::snapshot::snapshot_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::error!("Снимок кадра: не создать папку {}: {e}", dir.display());
        return None;
    }
    let path = crate::snapshot::next_snapshot_path(&dir);
    // Занимаем имя сразу, чтобы следующий снимок не выбрал его, пока этот пишется.
    if let Err(e) = std::fs::File::create(&path) {
        tracing::error!("Снимок кадра: {}: {e}", path.display());
        return None;
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    let handle = std::thread::spawn(move || match crate::snapshot::save_png(&path, &image) {
        Ok(()) => tracing::info!(
            "Снимок кадра {}×{} сохранён: {}",
            image.width,
            image.height,
            path.display()
        ),
        Err(e) => tracing::error!("Снимок кадра не сохранён: {e}"),
    });
    Some((name, handle))
}

/// Событие от рук человека: мышь, клавиатура, смена окна.
fn from_a_person(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Focused(_)
    )
}

/// Источник ввода события окна: клавиша, кнопка мыши или щелчок колеса, нажато ли и
/// повтор ли это зажатой клавиши.
pub fn input_of(event: &WindowEvent) -> Option<(Input, bool, bool)> {
    match event {
        WindowEvent::KeyboardInput {
            event:
                KeyEvent {
                    physical_key: PhysicalKey::Code(code),
                    state,
                    repeat,
                    ..
                },
            ..
        } => Some((Input::Key(*code), *state == ElementState::Pressed, *repeat)),
        WindowEvent::MouseInput { state, button, .. } => MouseKey::from_winit(*button)
            .map(|m| (Input::Mouse(m), *state == ElementState::Pressed, false)),
        WindowEvent::MouseWheel { delta, .. } => {
            let y = match delta {
                MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                MouseScrollDelta::PixelDelta(p) => p.y,
            };
            if y > 0.0 {
                Some((Input::Wheel(Wheel::Up), true, false))
            } else if y < 0.0 {
                Some((Input::Wheel(Wheel::Down), true, false))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Включает, выключает (`None` — переключает) отладочный показ и говорит об этом.
fn toggle_debug(debug_on: &mut bool, ui: &mut crate::game_ui::GameUi, on: Option<bool>) {
    *debug_on = on.unwrap_or(!*debug_on);
    let text = if *debug_on {
        "Показ физики и логики: формы, касания, провода (F6 — спрятать)"
    } else {
        "Показ физики и логики спрятан"
    };
    ui.toast(text, false);
    ui.console.say(text);
}

/// Что показать отладочным показом (9.19) в этом кадре.
fn debug_frame(
    renderer: &mut WindowRenderer,
    game: &mut crate::GameHost,
) -> crate::debug_view::DebugFrame {
    use crate::debug_view::DebugFrame;
    match renderer.scene() {
        DemoScene::File if renderer.level_view() => {
            DebugFrame::Note("только в плоском виде уровня (F2)".into())
        }
        DemoScene::File => match game.logic().and_then(|l| l.debug_view()) {
            Some(view) => {
                let c = renderer.camera();
                DebugFrame::Flat {
                    view,
                    center: [c.center.x, c.center.y],
                    zoom: c.zoom,
                }
            }
            None => DebugFrame::Note("собирается…".into()),
        },
        DemoScene::Space => match game.space_debug(renderer) {
            Ok(view) => DebugFrame::Space {
                view,
                camera: renderer.space_camera(),
            },
            Err(e) => DebugFrame::Note(format!("мир столкновений не построился: {e}")),
        },
        _ => DebugFrame::Note("работает в сцене из файла (N) и в сцене «3D» (I)".into()),
    }
}

/// Выполняет команды консоли разработчика и забирает ответы потока логики.
fn run_console(console: &mut crate::console::Console, logic: Option<&reyvec_scene::SceneLogic>) {
    use crate::console::Order;
    let orders = console.take_orders();
    let Some(logic) = logic else {
        if !orders.is_empty() {
            console.reply(Err("команды работают в сцене с героем (N)".into()));
        }
        return;
    };
    for order in orders {
        match order {
            Order::World(c) => logic.debug(c),
            Order::Pause(on) => {
                let on = on.unwrap_or(!logic.debug_paused());
                logic.set_debug_paused(on);
                console.say(if on {
                    "пауза: логика стоит («шаг» — по одному шагу)"
                } else {
                    "пауза снята"
                });
            }
            Order::Step(n) => {
                if !logic.debug_paused() {
                    logic.set_debug_paused(true);
                    console.say("пауза включена");
                }
                logic.step(n);
                console.say(&format!("шагов: {n} (по 1/60 с)"));
            }
            Order::Slow(k) => {
                let k = logic.set_time_scale(k);
                console.say(&format!("скорость времени ×{k:.2}"));
            }
        }
    }
    for reply in logic.take_replies() {
        console.reply(reply);
    }
}

/// Файлы сцен «3D» (`.rspace` и старые `.ron`) в папке файла `path`, по названию; сам файл — среди них.
fn space_files_beside(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Some(dir) = path.parent() else {
        return vec![path.to_path_buf()];
    };
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && reyvec_space::is_space_file(p))
                .collect()
        })
        .unwrap_or_default();
    if !files.iter().any(|p| same_file(p, path)) {
        files.push(path.to_path_buf());
    }
    files.sort_by_key(|p| space_file_name(p));
    files
}

/// Один и тот же файл (пути могут быть записаны по-разному).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Название сцены «3D» на панели: у примеров проекта — по-русски, у своих — имя файла.
fn space_file_name(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let known = match stem.as_str() {
        "space" => "пример",
        "factory" => "завод",
        "warehouse" => "склад",
        "forge" => "кузница",
        "models" => "модели glTF",
        "mixed" => "смесь",
        "stress" => "нагрузка",
        "vector" => "векторы в 3D",
        "mirrors" => "зеркала",
        "lamps" => "зал с лампами",
        "effects" => "эффекты",
        "world" => "большой мир",
        "showroom" => "выставка",
        "screens" => "экраны в мире",
        "materials" => "материалы",
        _ => return stem,
    };
    known.to_owned()
}

/// Окно карты и мини-карта (Жн.8), в точках: куда вписываются все комнаты.
const MAP_BOX: [f64; 2] = [640.0, 340.0];
const MINI_BOX: [f64; 2] = [200.0, 110.0];

/// Карта мира (Жн.8): комнаты проекта, открытые — из памяти игры. Комната, где сейчас
/// герой, отмечается открытой.
fn map_view(
    game: &crate::GameHost,
    map: &mut Option<reyvec_scene::world_map::WorldMap>,
    floor: Option<(&reyvec_scene::world_map::WorldMap, usize)>,
    config: &AppConfig,
    scene: Option<&std::path::Path>,
    hero: Option<[f32; 2]>,
) -> crate::rui_demo::MapView {
    use reyvec_scene::world_map;
    let (Some(logic), Some(scene)) = (game.logic(), scene) else {
        return Default::default();
    };
    let Some(dir) = config
        .project_dir
        .clone()
        .or_else(|| config.scene_file.as_ref()?.parent().map(Into::into))
    else {
        return Default::default();
    };
    // На этаже по зерну (Жн.10) — его граф, иначе — карта файлов проекта.
    let (map, path) = match floor {
        Some((m, i)) => (m, m.rooms[i].path.clone()),
        None => (
            &*map.get_or_insert_with(|| world_map::world_map(&dir)),
            world_map::relative(&dir, scene),
        ),
    };
    let Some([lo, hi]) = map.extent() else {
        return Default::default();
    };
    let here = map.room(&path);
    let progress = logic.progress().clone();
    let mut memory = reyvec_script::lock_progress(&progress);
    if here.is_some() && memory.number(&world_map::seen_key(&path)) <= 0.0 {
        memory.set(
            reyvec_script::Layer::Game,
            &world_map::seen_key(&path),
            reyvec_script::Value::Bool(true),
        );
    }
    let size = [(hi[0] - lo[0]).max(1e-6), (hi[1] - lo[1]).max(1e-6)];
    let fit = |b: [f64; 2]| (b[0] / size[0]).min(b[1] / size[1]);
    let (big, small) = (fit(MAP_BOX), fit(MINI_BOX));
    let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    // Точка карты — в точки от середины окна, y вниз.
    let px = |p: [f64; 2], k: f64| [(p[0] - mid[0]) * k, (mid[1] - p[1]) * k];
    let rooms: Vec<crate::rui_demo::MapCell> = map
        .rooms
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let c = [r.at[0] + r.size[0] * 0.5, r.at[1] + r.size[1] * 0.5];
            let cell = |k: f64| {
                let p = px(c, k);
                [p[0], p[1], r.size[0] * k, r.size[1] * k]
            };
            crate::rui_demo::MapCell {
                name: r.name.clone(),
                at: cell(big),
                mini: cell(small),
                seen: memory.number(&world_map::seen_key(&r.path)) > 0.0,
                here: Some(i) == here,
                path: r.path.clone(),
                marked: memory.number(&world_map::mark_key(&r.path)) > 0.0,
            }
        })
        .collect();
    let at = here
        .zip(hero)
        .map(|(i, p)| map.rooms[i].point([f64::from(p[0]), f64::from(p[1])]))
        .unwrap_or(mid);
    let at_station = match memory.game.get(reyvec_scene::STATION_HERE) {
        Some(reyvec_script::Value::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let stations = map
        .stations
        .iter()
        .map(|s| crate::rui_demo::MapPin {
            name: s.name.clone(),
            at: px(s.at, big),
            open: memory.number(&reyvec_scene::station_key(&s.name)) > 0.0,
            hub: s.hub,
            here: at_station.as_deref() == Some(s.name.as_str()),
        })
        .collect();
    let doors = map
        .links
        .iter()
        .filter_map(|l| {
            let (at, upright) = map.door(l)?;
            Some((px(at, big), upright, rooms[l.from].seen || rooms[l.to].seen))
        })
        .collect();
    crate::rui_demo::MapView {
        doors,
        stations,
        at_station: at_station.is_some(),
        seen: rooms.iter().filter(|r| r.seen).count(),
        rooms,
        hero: px(at, big),
        mini_hero: px(at, small),
        here: here.is_some(),
    }
}

/// Вещи игрока (Жн.6): предметы таблицы проекта, которых в памяти игры больше нуля.
fn things(
    game: &crate::GameHost,
    items: &mut Option<Vec<reyvec_scene::reyvec_data_items::Item>>,
    config: &AppConfig,
) -> Vec<crate::rui_demo::Thing> {
    let Some(logic) = game.logic() else {
        return Vec::new();
    };
    let progress = logic.progress().clone();
    if items.is_none() {
        let dir = config
            .project_dir
            .clone()
            .or_else(|| config.scene_file.as_ref()?.parent().map(Into::into));
        // Картинка «Значок» — от папки проекта; экранам нужен полный путь.
        *items = Some(dir.map_or_else(Vec::new, |d| {
            let mut list = reyvec_scene::project_items(&d);
            for i in &mut list {
                if !i.icon.trim().is_empty() {
                    // Папка проекта бывает относительной (`games/demo`): экран считает
                    // относительный путь от своей папки `ui/` — нужен полный.
                    let at = d.join(i.icon.trim());
                    let at = std::path::absolute(&at).unwrap_or(at);
                    i.icon = at.to_string_lossy().into_owned();
                }
            }
            list
        }));
    }
    let memory = reyvec_script::lock_progress(&progress);
    let hand = match memory.game.get(reyvec_scene::reyvec_data_items::HAND) {
        Some(reyvec_script::Value::Text(t)) => t.clone(),
        _ => String::new(),
    };
    items
        .iter()
        .flatten()
        .filter_map(|i| {
            let n = memory.number(&reyvec_scene::reyvec_data_items::memory_key(&i.id));
            (n >= 1.0).then(|| crate::rui_demo::Thing {
                id: i.id.clone(),
                name: if i.name.is_empty() {
                    i.id.clone()
                } else {
                    i.name.clone()
                },
                about: i.about.clone(),
                icon: i.icon.clone(),
                kind: i.kind.clone(),
                count: n as u32,
                held: hand == i.id,
            })
        })
        .collect()
}

/// Уровень и опыт героя (Иг.6): опыт из памяти игры, лестница — таблица `urovni`.
fn hero_growth(
    game: &crate::GameHost,
    levels: &mut Option<Vec<reyvec_scene::progression::Level>>,
    config: &AppConfig,
) -> Option<reyvec_scene::progression::Growth> {
    let logic = game.logic()?;
    let levels = levels.get_or_insert_with(|| {
        config
            .project_dir
            .clone()
            .or_else(|| config.scene_file.as_ref()?.parent().map(Into::into))
            .map_or_else(Vec::new, |d| reyvec_scene::project_levels(&d))
    });
    let xp = reyvec_script::lock_progress(logic.progress()).number(reyvec_scene::progression::XP);
    reyvec_scene::progression::growth(levels, xp)
}

/// Мана героя (Иг.2): способности пишут её в память игры; героя без маны — `None`.
fn hero_mana(game: &crate::GameHost) -> Option<(f64, f64)> {
    let logic = game.logic()?;
    let m = reyvec_script::lock_progress(logic.progress());
    let max = m.number(reyvec_scene::skills::MANA_MAX);
    (max > 0.0).then(|| (m.number(reyvec_scene::skills::MANA), max))
}

/// Открытый документ (Сц.6): заголовок, текст, вид, ссылки и путь назад (Ин.1) из
/// памяти игры.
fn open_document(game: &crate::GameHost) -> Option<crate::rui_demo::OpenDocument> {
    use reyvec_scene::documents::{BACK, KIND, LINKS, TEXT, TITLE};
    let logic = game.logic()?;
    let m = reyvec_script::lock_progress(logic.progress());
    let text = |k: &str| match m.get(reyvec_script::Layer::Game, k) {
        Some(reyvec_script::Value::Text(t)) => Some(t.clone()),
        _ => None,
    };
    let links = text(LINKS)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(id, title)| (id.to_owned(), title.to_owned()))
        .collect();
    Some(crate::rui_demo::OpenDocument {
        title: text(TITLE)?,
        text: text(TEXT).unwrap_or_default(),
        kind: text(KIND).unwrap_or_default(),
        links,
        back: text(BACK).is_some_and(|b| !b.trim().is_empty()),
    })
}

/// Найденные умения героя (Жн.3): `ability.<имя>` — да в памяти игры.
fn found_abilities(game: &crate::GameHost) -> Vec<(&'static str, u32)> {
    let Some(logic) = game.logic() else {
        return Vec::new();
    };
    let memory = reyvec_script::lock_progress(logic.progress());
    reyvec_script::progress::ABILITIES
        .iter()
        .map(|(n, _)| (*n, reyvec_scene::abilities::level(&memory, n)))
        .filter(|(_, level)| *level > 0)
        .collect()
}

/// Флажок игрока на комнате карты (Жн.8): ставит или снимает, живёт в памяти игры.
fn mark_room(game: &crate::GameHost, path: &str) {
    let Some(logic) = game.logic() else {
        return;
    };
    let key = reyvec_scene::world_map::mark_key(path);
    let mut memory = reyvec_script::lock_progress(logic.progress());
    if memory.number(&key) > 0.0 {
        memory.remove(reyvec_script::Layer::Game, &key);
    } else {
        memory.set(
            reyvec_script::Layer::Game,
            &key,
            reyvec_script::Value::Bool(true),
        );
    }
}

/// Вещь `id` в руку (Жн.6). В руке другая вещь и есть их сочетание (`sochetaniya`) —
/// обе тратятся, результат в руку; возвращает, что сказать игроку.
fn hold(
    game: &crate::GameHost,
    id: &str,
    combos: &[reyvec_scene::reyvec_data_items::Combo],
) -> Option<String> {
    let logic = game.logic()?;
    let mut memory = reyvec_script::lock_progress(logic.progress());
    hold_in(&mut memory, id, combos)
}

/// `hold("klyuch")` (Жн.6): вещь в руку; та же ещё раз или которой нет — рука пуста.
fn hold_in(
    memory: &mut reyvec_script::Progress,
    id: &str,
    combos: &[reyvec_scene::reyvec_data_items::Combo],
) -> Option<String> {
    use reyvec_scene::reyvec_data_items::{HAND, combo, memory_key};
    let held = match memory.game.get(HAND) {
        Some(reyvec_script::Value::Text(t)) => Some(t.clone()),
        _ => None,
    };
    if let Some(h) = held.as_deref().filter(|h| *h != id)
        && memory.number(&memory_key(h)) >= 1.0
        && memory.number(&memory_key(id)) >= 1.0
        && let Some(c) = combo(combos, h, id)
    {
        for spent in [h.to_owned(), id.to_owned()] {
            let key = memory_key(&spent);
            let n = memory.number(&key) - 1.0;
            memory.set(
                reyvec_script::Layer::Game,
                &key,
                reyvec_script::Value::Int(n as i64),
            );
        }
        let key = memory_key(&c.result);
        let n = memory.number(&key) + 1.0;
        memory.set(
            reyvec_script::Layer::Game,
            &key,
            reyvec_script::Value::Int(n as i64),
        );
        memory.set(
            reyvec_script::Layer::Game,
            HAND,
            reyvec_script::Value::Text(c.result.clone()),
        );
        return Some(c.say.clone());
    }
    let same = held.as_deref() == Some(id);
    if same || memory.number(&memory_key(id)) < 1.0 {
        memory.remove(reyvec_script::Layer::Game, HAND);
    } else {
        memory.set(
            reyvec_script::Layer::Game,
            HAND,
            reyvec_script::Value::Text(id.to_owned()),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «запись тест» (Дт.7): файл ложится в `tests/replays` папки проекта, где
    /// `project.ron`, и не затирает прошлые записи уровня.
    /// Сочетание вещей (Жн.6): в руке палка, щелчок по верёвке — обе тратятся, в руке лук.
    #[test]
    fn holding_two_matching_things_combines_them() {
        use reyvec_scene::reyvec_data_items::{Combo, HAND};
        let combos = [Combo {
            a: "palka".into(),
            b: "verevka".into(),
            result: "luk".into(),
            say: "Вышел лук".into(),
        }];
        let mut m = reyvec_script::Progress::default();
        let num = |m: &reyvec_script::Progress, k: &str| m.number(&format!("item.{k}"));
        for k in ["palka", "verevka", "kamen"] {
            m.set(
                reyvec_script::Layer::Game,
                &format!("item.{k}"),
                reyvec_script::Value::Int(1),
            );
        }
        assert_eq!(hold_in(&mut m, "palka", &combos), None);
        // Не сочетается — просто другая вещь в руке.
        assert_eq!(hold_in(&mut m, "kamen", &combos), None);
        assert_eq!(hold_in(&mut m, "palka", &combos), None);
        assert_eq!(
            hold_in(&mut m, "verevka", &combos).as_deref(),
            Some("Вышел лук")
        );
        assert_eq!(
            (num(&m, "palka"), num(&m, "verevka"), num(&m, "luk")),
            (0.0, 0.0, 1.0)
        );
        assert!(matches!(m.game.get(HAND), Some(reyvec_script::Value::Text(t)) if t == "luk"));
    }

    #[test]
    fn test_recording_goes_to_the_project_tests_folder() {
        let root = std::env::temp_dir().join(format!("reyvec-rec-{}", std::process::id()));
        let scenes = root.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::write(root.join("project.ron"), "(name: \"проба\")").unwrap();
        let scene = scenes.join("les-1.rscene");
        std::fs::write(&scene, "()").unwrap();
        let path = replay_path(&scene, crate::console::RecordTo::Tests);
        let want = std::path::absolute(&root)
            .unwrap()
            .join("tests/replays/les-1-1.rreplay");
        assert_eq!(path, want);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        let next = replay_path(&scene, crate::console::RecordTo::Tests);
        assert!(
            next.ends_with("tests/replays/les-1-2.rreplay"),
            "{}",
            next.display()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plate_points_go_from_screen_to_pixels() {
        assert_eq!(
            plate_point([0.0, 0.0], [800.0, 600.0]),
            Some([400.0, 300.0])
        );
        assert_eq!(plate_point([-1.0, 1.0], [800.0, 600.0]), Some([0.0, 0.0]));
        assert_eq!(plate_point([3.0, 0.0], [800.0, 600.0]), None);
    }

    #[test]
    fn title_shows_fps_and_frame_time() {
        let t = format_title(
            "ReyVec 0.1.0",
            "NVIDIA GeForce RTX 5080",
            "VSync",
            144.2,
            6.934,
            None,
        );
        assert_eq!(
            t,
            "ReyVec 0.1.0 | NVIDIA GeForce RTX 5080 | 144 FPS, 6.93 мс | VSync"
        );
        let t = format_title("R", "GPU", "VSync", 144.0, 6.94, Some(0.214));
        assert_eq!(t, "R | GPU | 144 FPS, 6.94 мс, видеокарта 0.21 мс | VSync");
    }

    #[test]
    fn stats_report_twice_a_second() {
        let start = Instant::now();
        let mut s = FrameStats::new(start);
        s.adapter = "GPU".into();
        assert!(s.frame(start + Duration::from_millis(100), "R").is_none());
        let title = s
            .frame(start + Duration::from_millis(500), "R")
            .expect("прошло полсекунды");
        assert!(title.contains("4 FPS"), "{title}");
        assert_eq!(s.frames_since_title, 0);
    }

    /// Кнопки сцен «3D» (8.21): все примеры папки `scenes/3d`, открытый — среди них,
    /// названия примеров по-русски.
    #[test]
    fn save_folders_are_safe_names() {
        assert_eq!(super::save_folder("Лес и мастерская"), "Лес и мастерская");
        assert_eq!(super::save_folder("a/b:c"), "a_b_c");
        assert_eq!(super::save_folder("  "), "игра");
        assert!(super::game_save_path(Some("Демо")).ends_with("saves/Демо/game.ron"));
        assert!(super::game_save_path(None).ends_with("saves/game.ron"));
    }

    #[test]
    fn space_files_list_the_folder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let space = dir.join("space.rspace");
        let files = super::space_files_beside(&space);
        let names: Vec<String> = files.iter().map(|p| super::space_file_name(p)).collect();
        for name in ["пример", "завод", "склад", "кузница"] {
            assert!(names.iter().any(|n| n == name), "нет «{name}» в {names:?}");
        }
        assert!(files.iter().all(|p| reyvec_space::is_space_file(p)));
        assert_eq!(
            files.iter().filter(|p| super::same_file(p, &space)).count(),
            1,
            "открытый файл ровно один раз"
        );
        assert_eq!(
            super::space_file_name(std::path::Path::new("мой.ron")),
            "мой"
        );
    }
}
