//! Интерфейс редактора на egui: верхняя полоса со своими кнопками окна, вкладки рабочих
//! пространств, панели вокруг живой сцены и строка состояния.
//!
//! Здесь только раскладка и рисование. Всё, что надо сделать с окном, движком или сценой,
//! интерфейс не делает сам, а складывает в список [`Action`]: его выполняет цикл окна.
//! Поэтому интерфейс раскладывается и проверяется тестами без окна и видеокарты.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout, Margin, Pos2,
    Rect, Response, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use reyvec_scene::{NodeDesc, SceneFile};
use winit::window::ResizeDirection;

use super::arrange;
use super::assets::{AssetFile, Assets};
use super::code::{CodeEditor, CodeOut};
use super::contour;
use super::doc::{Change, Edit};
use super::explorer::Explorer;
use super::geom;
use super::layout::{
    ASSETS_WORKSPACE, DATA_WORKSPACE, LOGIC_WORKSPACE, START_WORKSPACE, STORY_WORKSPACE, Side, Tab,
    UI_WORKSPACE, WORKSPACES, Workspace,
};
use super::model_params;
use super::outline::{self, Kind};
use super::overlay::{self, Overlay, ViewMode};
use super::parts;
use super::ron_edit;
use super::shape_edit;
use super::shapes::ShapeAngle;
use super::theme::*;
use super::tool::{self as tab, Request};
use super::viewport::{self, TOOLBAR_HEIGHT, Tool, View, Viewport};

mod clay;
mod projects;
mod space;
mod world;

use world::shape::*;

/// Сколько строк журнала держать в консоли редактора.
const LOG_LINES: usize = 500;
/// Ширина края окна без рамки, за который его тянут, точек.
const EDGE: f32 = 5.0;

/// Идёт ли игра в окне сцены.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayState {
    /// Правка: игра стоит, камеру двигает мышь.
    Edit,
    /// Игра идёт: клавиши управляют героем.
    Playing,
    /// Игра на паузе.
    Paused,
}

/// Пространства, которые рисует вкладка с разъёмом [`tab::Tool`] (К.2): на всё окно или
/// с общими панелями ([`tab::Tool::panels`]).
const TOOLS: [&str; 3] = [STORY_WORKSPACE, DATA_WORKSPACE, UI_WORKSPACE];

/// Что попросили сделать в интерфейсе.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    Play,
    /// Играть без героя: физика и логика идут, клавиши герою не идут, камера свободна.
    Simulate,
    Pause,
    Resume,
    Stop,
    Minimize,
    ToggleMaximize,
    Close,
    /// Открыть окно «Проекты».
    ShowProjects,
    /// Открыть другой проект (редактор перезапускается на его папке).
    OpenProject(std::path::PathBuf),
    /// Тащить окно за верхнюю полосу.
    DragWindow,
    /// Тянуть окно за край.
    Resize(ResizeDirection),
    /// Сдвинуть камеру сцены на столько точек интерфейса.
    Pan(Vec2),
    /// Камеру в начало сцены.
    ResetCamera,
    /// Прочитать файл сцены с диска заново.
    ReloadScene,
    /// Открыть другую сцену из той же папки.
    OpenScene(std::path::PathBuf),
    /// Создать сцену «новая сцена.ron» рядом с открытой и открыть её.
    NewScene,
    /// Вернуть правки из автосохранения.
    RestoreAutosave,
    /// Правка предмета. `commit: false` — её ещё тянут мышью (видна сразу, в историю
    /// попадёт одним шагом, когда отпустят).
    Edit {
        edit: Edit,
        commit: bool,
    },
    /// Перетаскивание бросили (Esc): вернуть как было.
    CancelEdit,
    /// Перетаскивание кончилось: то, что уже видно, — один шаг истории.
    EndEdit,
    /// Записать сцену в файл (Ctrl+S).
    Save,
    /// Выбор на плашке «файл уровня поменяли в другом месте» (К.1б): `true` — взять с
    /// диска, `false` — оставить своё.
    LevelConflict(bool),
    Undo,
    Redo,
    /// Поставить камеру (кнопка F — показать выбранный предмет).
    SetCamera {
        center: [f64; 2],
        zoom: f64,
    },
    /// Предмет — в буфер обмена (Ctrl+C); с `cut` — и убрать (Ctrl+X).
    Copy {
        path: Vec<usize>,
        cut: bool,
    },
    /// Вставить из буфера за предметом `after` (или в конец сцены). `text` — текст из
    /// буфера системы, если там предмет (скопирован в блокноте или другим редактором).
    Paste {
        after: Option<Vec<usize>>,
        text: Option<String>,
    },
    /// Копия рядом (Ctrl+D).
    Duplicate(Vec<usize>),
    /// Убрать вместе с вложенными (Delete).
    Delete(Vec<usize>),
    /// Перенести в список `parent` на место `index` (перетаскивание в иерархии).
    Move {
        from: Vec<usize>,
        parent: Vec<usize>,
        index: usize,
    },
    /// Скрыть в редакторе или показать снова (глаз в иерархии; в файл не пишется).
    ToggleHidden(Vec<usize>),
    /// Закрыть, сохранив правки.
    SaveAndClose,
    /// Сохранить всё, что не сохранено, во всех вкладках (Ctrl+Shift+S, К.1в).
    SaveAll,
    /// Сохранить сцену и открыть уровень (Р.12).
    SaveAndOpen(PathBuf),
    /// Выбросить правки сцены и открыть уровень.
    DiscardAndOpen(PathBuf),
    /// Закрыть без сохранения.
    ForceClose,
    /// Открыть скрипт во вкладке «Текст скрипта» (Л.5).
    OpenScript(PathBuf),
    /// Строка в консоль (ошибка из карточки).
    Log(String),
    /// Во время игры: камера перестаёт следить за героем, сцену можно двигать (F8).
    Eject,
    /// На паузе: один шаг игры.
    Step,
    /// Скорость игры (замедление).
    SetTimeScale(f64),
    /// Файл из Ассетов бросили в сцену в точку `at`: новый предмет за `after`.
    DropAsset {
        file: std::path::PathBuf,
        at: [f64; 2],
        after: Option<Vec<usize>>,
    },
    /// Записать предмет заготовкой в `assets/prefabs` (её потом тащат из Ассетов в сцену).
    SavePrefab(Vec<usize>),
    /// Новые места нескольких предметов (выравнивание) — один шаг истории.
    MoveMany(Vec<(Vec<usize>, [f64; 2])>),
    /// Вложить предметы одного уровня в новый предмет «группа» (Ctrl+G).
    Group(Vec<Vec<usize>>),
    /// Достать вложенные и убрать сам предмет (Ctrl+Shift+G).
    Ungroup(Vec<usize>),
    /// Добавить часть `item` (текст для файла) в конец списка `field` предмета.
    AddPart {
        path: Vec<usize>,
        field: &'static str,
        item: String,
    },
    /// Убрать часть номер `index` из списка `field`.
    RemovePart {
        path: Vec<usize>,
        field: &'static str,
        index: usize,
    },
    /// Открыть модель формы на подставке (М.2, двойной щелчок в Ассетах).
    OpenShape(std::path::PathBuf),
    /// Открыть файл программой Windows (проводник «Ассетов»).
    OpenFile(std::path::PathBuf),
    /// Показать файл или папку в проводнике Windows.
    ShowInFolder(std::path::PathBuf),
    /// Закрыть подставку, вернуться к сцене.
    CloseShape,
    /// Камера подставки: повернуть, сдвинуть, приблизить, готовый вид, деталь крупно.
    ShapeCamera(ShapeCam),
    /// Спрятать деталь модели на подставке (`true`) или показать (в файл не пишется).
    ShapeHide(Vec<usize>, bool),
    /// Ручки модели на подставке (М.6, «Посмотреть»): имя → значение, в файл не пишется.
    ShapePreview(std::collections::BTreeMap<String, f32>),
    /// Разрешение 3D-кадра (во «Формах» — меню «Качество»).
    SpaceScale(reyvec_gpu::SpaceScale),
    /// Режим «треугольники»: формы рисуются сетками (быстрее на слабых видеокартах).
    SpaceTriangles(bool),
    /// Сглаживание 3D по картинке (`true`) или лучами по краям.
    PostAa(bool),
    /// Новый текст файла модели на подставке (М.3). `commit: false` — число ещё тянут
    /// мышью (в историю правка попадёт одним шагом, когда отпустят).
    ShapeText {
        text: String,
        commit: bool,
    },
    /// Превратить деталь модели по пути в глину (М.9б).
    ToClay {
        path: Vec<usize>,
        /// Запас вокруг формы долей её длинной стороны.
        room: f32,
    },
    /// Коробку глины шире на долю её длинной стороны (М.9б).
    ClayGrow {
        file: String,
        room: f32,
    },
    /// Мазок кисти по глине (М.9б).
    ClayDab(super::clay_edit::Dab),
    /// Кисть отпустили: проход по глине — один шаг истории.
    ClayEnd,
}

/// Модель на подставке «Форм» (М.2).
/// Что сделать с камерой подставки «Форм».
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShapeCam {
    /// Повернуть на столько точек мыши (в полёте — оглядеться).
    Orbit(Vec2),
    /// Сдвинуть вбок и вверх-вниз вслед за мышью.
    Pan(Vec2),
    /// Приблизить на столько щелчков колеса (минус — отдалить).
    Zoom(f32),
    /// Полёт клавишами: вправо, вверх, вперёд (−1…1) за столько секунд.
    Fly([f32; 3], f32),
    /// Готовый вид на модель.
    View(ShapeAngle),
    /// Показать крупно деталь по пути в дереве частей.
    Focus(Vec<usize>),
    /// Свободный полёт или ходить вокруг модели.
    Free(bool),
    /// Вращать модель на подставке или остановить.
    Spin(bool),
}

pub(crate) struct ShapeInfo<'a> {
    /// Имя модели (`склад/стеллаж`).
    pub name: &'a str,
    /// Модель вращается сама.
    pub spin: bool,
    /// Свободный полёт камеры.
    pub free: bool,
    /// Спрятанные детали.
    pub hidden: &'a [Vec<usize>],
    /// Разрешение 3D-кадра и режим «треугольники».
    pub scale: reyvec_gpu::SpaceScale,
    pub triangles: bool,
    /// Сглаживание 3D по картинке вместо краёв лучами.
    pub post_aa: bool,
    /// 3D рисуется только в окне просмотра (иначе — на всё окно, под панелями тоже).
    pub in_view: bool,
    /// Самые долгие проходы видеокарты за последнюю секунду, мс (и весь кадр).
    pub passes: &'a [(&'static str, f64)],
    /// Камера подставки в этом кадре (для выбора щелчком и стрелок).
    pub camera: reyvec_sdf::Camera3D,
    /// Сдвиг модели на подставке.
    pub shift: [f32; 3],
    /// Ошибка в файле модели.
    pub error: Option<&'a str>,
    /// Текст файла модели (из него — дерево частей и числа инспектора).
    pub text: &'a str,
    /// Ручки модели на подставке не как в файле (М.6).
    pub preview: &'a std::collections::BTreeMap<String, f32>,
    /// Цена модели (М.7): `None` — ещё считается.
    pub cost: Option<Result<super::cost::ShapeCost, String>>,
    /// Открыта сцена 3D, а не модель (М.8): части первого уровня — её предметы.
    pub scene: bool,
    /// Папка, где лежит `models` (для ручек моделей в сцене).
    pub root: &'a std::path::Path,
}

/// Поля логики предмета 3D-уровня в файле (9.17б, 9.18) и как их назвать.
const LOGIC_3D: &[(&str, &str)] = &[
    ("button:", "кнопка"),
    ("door:", "дверь"),
    ("belt:", "лента"),
    ("motor:", "мотор"),
    ("hinge:", "петля"),
    ("wires:", "провода"),
];

/// Ручки как в файле (для подставок в тестах и без «Посмотреть»).
#[cfg(test)]
static NO_PREVIEW: std::collections::BTreeMap<String, f32> = std::collections::BTreeMap::new();

/// Что интерфейсу показать в этом кадре.
pub(crate) struct Info<'a> {
    pub play: PlayState,
    /// Окно развёрнуто на весь экран.
    pub maximized: bool,
    /// Окно без рамки системы: свои кнопки и края.
    pub frameless: bool,
    pub fps: f64,
    pub frame_ms: f64,
    /// Время видеокарты на кадр, мс (если она умеет замерять).
    pub gpu_ms: Option<f64>,
    pub adapter: &'a str,
    /// Прочитанный файл сцены (для иерархии и инспектора).
    pub scene: Option<&'a SceneFile>,
    /// Имя файла сцены.
    pub scene_name: &'a str,
    /// Ошибка в файле сцены или шейдере.
    pub error: Option<&'a str>,
    /// Камера сцены в точках интерфейса (нет — окно ещё не открыто).
    pub view: Option<View>,
    /// Есть несохранённые правки.
    pub dirty: bool,
    /// Несохранённое «Мира» для окна «Сохранить правки?» (сцена, уровень 3D), К.1в.
    pub unsaved: &'a [String],
    pub can_undo: bool,
    pub can_redo: bool,
    /// Сцену есть куда сохранить (это файл, а не встроенный пример).
    pub can_save: bool,
    /// Скрытые в редакторе предметы.
    pub hidden: &'a HashSet<Vec<usize>>,
    /// В буфере обмена есть предмет.
    pub can_paste: bool,
    /// Уровни проекта: «Файл → Открыть уровень».
    pub scenes: &'a [super::files::Level],
    /// Уровень, открытый в «Мире» (сцена 2D или 3D).
    pub level: Option<&'a Path>,
    /// Есть автосохранение, которое можно вернуть.
    pub can_restore: bool,
    /// Файл сцены «Мира» (его не переносят и не удаляют в проводнике).
    pub scene_path: Option<&'a Path>,
    /// Камера отцеплена от героя во время игры (F8).
    pub ejected: bool,
    /// Скорость игры.
    pub time_scale: f64,
    /// Идёт симуляция (без управления героем).
    pub simulating: bool,
    /// Открыта модель во «Формах»: окно сцены показывает её, а не сцену.
    pub shape: Option<ShapeInfo<'a>>,
    /// Модели сейчас на стороне «Ассетов»: `shape` — модель из проводника, а не уровень 3D
    /// «Мира». Вкладку переключили, а модели ещё не поменялись местами — один кадр
    /// `shape` от другой вкладки.
    pub shape_in_assets: bool,
    /// Показ логики и физики во время игры (Л.7): что нарисовать поверх сцены.
    pub debug: Option<&'a reyvec_app::for_editor::DebugFrame>,
    /// Файл открытого уровня поменяли в другом месте, а в «Мире» есть несохранённые
    /// правки (К.1б): имя файла для плашки над сценой.
    pub level_conflict: Option<&'a str>,
    /// Клавиши героя из настроек игрока: «Управление» «Логики» (Л.6).
    pub controls: Option<&'a reyvec_app::for_editor::Controls>,
}

/// Состояние интерфейса между кадрами.
pub(crate) struct EditorUi {
    /// Окно «Проекты» (П.1).
    pub(crate) projects: Option<projects::ProjectsScreen>,
    /// Вкладка, которая остановилась из-за ошибки: её номер и текст ошибки.
    failed: Option<(usize, String)>,
    /// Отчёт о падении в прошлый раз и где он лежит (показать окном).
    pub(crate) last_crash: Option<(String, PathBuf)>,
    workspace: usize,
    /// Открытая вкладка каждой области каждого пространства.
    tabs: Vec<[usize; 3]>,
    /// Нижняя область пространства свёрнута до строки вкладок (И.11г).
    bottom_closed: Vec<bool>,
    selected: Option<Vec<usize>>,
    open: HashSet<Vec<usize>>,
    log: VecDeque<(Color32, String)>,
    assets: Assets,
    /// Проводник «Ассетов» на всё окно (Э.1).
    explorer: Explorer,
    /// В прошлом кадре вместо сцены был проводник: сцену можно не рисовать.
    files_shown: bool,
    /// Открытый в «Ассетах» скрипт (С.1): вместо проводника.
    pub(crate) code: Option<CodeEditor>,
    /// Где сцена в прошлом кадре (точки интерфейса).
    viewport: Option<Rect>,
    viewport_hovered: bool,
    actions: Vec<Action>,
    /// Что показывать в нижней строке (меню «Вид → Нижняя строка»).
    status: [bool; STATUS_ITEMS.len()],
    /// Время последних кадров, мс: график в профайлере.
    frames: VecDeque<f32>,
    /// Ширина вкладок пространств в прошлом кадре: по ней они ставятся в середину полосы.
    tabs_width: f32,
    /// Инструменты и ручки окна сцены.
    vp: Viewport,
    /// Имя предмета, которое сейчас печатают в инспекторе.
    name_edit: Option<(Vec<usize>, String)>,
    /// Закреплённые предметы: мышью в сцене их не выбрать и не сдвинуть.
    locked: HashSet<Vec<usize>>,
    /// Поиск в иерархии.
    search: String,
    /// Переименование в строке иерархии (F2): путь и текст.
    renaming: Option<(Vec<usize>, String)>,
    /// Предмет, который тянут в иерархии.
    dragging: Option<Vec<usize>>,
    /// Куда бросят предмет, который тянут в иерархии.
    drop_target: Option<(Vec<usize>, Drop)>,
    /// Режим просмотра, метки и закладки камеры.
    ov: Overlay,
    /// Спросить, сохранить ли правки перед закрытием.
    asking_close: bool,
    /// Открыть этот уровень, когда ответят, что делать с правками сцены (Р.12).
    asking_open: Option<PathBuf>,
    /// Ещё выбранные, кроме главного (Ctrl+щелчок в иерархии, Shift+щелчок в сцене).
    more: Vec<Vec<usize>>,
    /// Инспектор закреплён на этом предмете: выбор других его не меняет.
    pinned: Option<Vec<usize>>,
    /// Линейка: откуда и докуда (точки сцены).
    ruler: Option<([f64; 2], [f64; 2])>,
    /// Какие сообщения показывает консоль.
    log_filter: LogFilter,
    /// Выбранная часть модели во «Формах» (путь в дереве частей).
    shape_selected: Vec<usize>,
    /// Скопированная деталь модели или предмет сцены 3D (текст из файла).
    shape_clipboard: Option<String>,
    /// Идёт ли игра (из прошлого `draw`): окну сцены 3D, у которого нет `Info`.
    play_now: PlayState,
    /// Как новая деталь из палитры складывается с выбранной.
    shape_combine: shape_edit::Combine,
    /// Свёрнутые части в дереве модели.
    shape_closed: HashSet<Vec<usize>>,
    /// Закреплённые части модели: их не правят и не выбирают на подставке.
    shape_locked: HashSet<Vec<usize>>,
    /// Тянут стрелку детали на подставке (М.4).
    gizmo_drag: Option<GizmoDrag>,
    /// Что делают ручки детали: двигать, повернуть, размер.
    gizmo_mode: GizmoMode,
    /// Окно контура выдавливания и выточки (М.5).
    contour: ContourUi,
    /// Карточка «Ручки модели» (М.6).
    params: ParamsUi,
    /// Имя предмета сцены 3D в поле правки (скобка предмета, текст), М.8.
    object_name: Option<(usize, String)>,
    /// Деталь под правой кнопкой: для неё меню на подставке.
    shape_menu: Option<Vec<usize>>,
    /// Лампы, материалы и новые предметы сцены 3D (М.8б).
    space: space::SceneUi,
    /// Лепка глины (М.9б).
    clay: clay::ClayUi,
    /// Пространство «Сюжет» (Сю.2).
    story: super::story_ui::StoryUi,
    /// Вкладка «Данные» (Д.1).
    data: super::data_ui::DataUi,
    /// Пространство «Интерфейс»: экраны игры из папки ui/ (И.5а).
    screens: super::ui_screens::UiScreens,
}

/// Фильтр консоли.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LogFilter {
    All,
    Warnings,
    Errors,
}

/// Элементы нижней строки, их можно выключить в меню «Вид». Порядок — как на экране.
const STATUS_ITEMS: [&str; 6] = [
    "Сцена и её состояние",
    "Видеокарта",
    "Число предметов",
    "Кадров в секунду",
    "Время кадра",
    "Подсказка клавиш",
];
/// Сколько последних кадров на графике профайлера.
const FRAME_HISTORY: usize = 240;
const ST_SCENE: usize = 0;
const ST_GPU: usize = 1;
const ST_COUNT: usize = 2;
const ST_FPS: usize = 3;
const ST_FRAME: usize = 4;
const ST_HINT: usize = 5;

impl EditorUi {
    /// `project`: папка проекта (в ней `assets` и `scenes`), если нашлась.
    pub(crate) fn new(project: Option<&Path>) -> Self {
        Self {
            projects: None,
            workspace: START_WORKSPACE,
            tabs: vec![[0; 3]; WORKSPACES.len()],
            bottom_closed: WORKSPACES.iter().map(|w| w.name == UI_WORKSPACE).collect(),
            selected: None,
            open: HashSet::new(),
            log: VecDeque::new(),
            assets: Assets::scan(project),
            explorer: Explorer::new(project),
            files_shown: false,
            code: None,
            viewport: None,
            viewport_hovered: false,
            actions: Vec::new(),
            status: [true; STATUS_ITEMS.len()],
            tabs_width: 0.0,
            frames: VecDeque::new(),
            vp: Viewport::default(),
            name_edit: None,
            locked: HashSet::new(),
            search: String::new(),
            renaming: None,
            dragging: None,
            drop_target: None,
            ov: Overlay::default(),
            asking_close: false,
            asking_open: None,
            more: Vec::new(),
            pinned: None,
            ruler: None,
            log_filter: LogFilter::All,
            shape_selected: Vec::new(),
            shape_clipboard: None,
            play_now: PlayState::Edit,
            shape_combine: shape_edit::Combine::Add,
            shape_closed: HashSet::new(),
            shape_locked: HashSet::new(),
            gizmo_drag: None,
            gizmo_mode: GizmoMode::Move,
            contour: ContourUi::default(),
            params: ParamsUi::default(),
            object_name: None,
            shape_menu: None,
            space: space::SceneUi::default(),
            clay: clay::ClayUi::default(),
            story: super::story_ui::StoryUi::default(),
            data: super::data_ui::DataUi::default(),
            screens: super::ui_screens::UiScreens::default(),
            failed: None,
            last_crash: None,
        }
    }

    /// Имя открытого пространства (для журнала действий).
    pub(crate) fn workspace_name(&self) -> &'static str {
        WORKSPACES[self.workspace].name
    }

    /// Вкладка с разъёмом [`tab::Tool`] по имени пространства (К.2). Новая такая вкладка —
    /// строка здесь и имя в [`TOOLS`].
    pub(crate) fn tool_mut(&mut self, name: &str) -> Option<&mut dyn tab::Tool> {
        match name {
            STORY_WORKSPACE => Some(&mut self.story),
            DATA_WORKSPACE => Some(&mut self.data),
            UI_WORKSPACE => Some(&mut self.screens),
            _ => None,
        }
    }

    fn tool(&self, name: &str) -> Option<&dyn tab::Tool> {
        match name {
            STORY_WORKSPACE => Some(&self.story),
            DATA_WORKSPACE => Some(&self.data),
            UI_WORKSPACE => Some(&self.screens),
            _ => None,
        }
    }

    /// «Интерфейс» через разъём (кнопки «Симуляция» в полосе окна).
    fn screen_tool(&mut self) -> &mut dyn tab::Tool {
        &mut self.screens
    }

    /// Нарисовать вкладку на всё окно, если `name` — такая. Ответ — её просьбы.
    fn draw_tool(&mut self, ui: &mut Ui, name: &str) -> Option<Vec<Request>> {
        let project = self.explorer.project().map(Path::to_path_buf);
        let tool = self.tool_mut(name).filter(|t| !t.panels())?;
        tool.sync(project.as_deref());
        let mut out = Vec::new();
        egui::CentralPanel::no_frame().show(ui, |ui| out = tool.draw(ui));
        // Сцены и панелей нет.
        self.files_shown = true;
        self.viewport = None;
        self.viewport_hovered = false;
        Some(out)
    }

    #[cfg(test)]
    pub(crate) fn handle_requests_for_test(&mut self, requests: Vec<Request>) {
        self.handle_requests(requests);
    }

    /// Выполнить просьбы вкладки.
    fn handle_requests(&mut self, requests: Vec<Request>) {
        let mut logs = Vec::new();
        for r in requests {
            match r {
                Request::Log(c, t) => logs.push((c, t)),
                Request::Reveal(path) => super::open_in_system(&path, true),
                // Уровень (например, со схемы сюжета) — в «Мире».
                Request::OpenLevel(path) => {
                    self.actions.push(Action::OpenScene(path));
                    self.open_workspace("Мир");
                }
                // Скрипт на строке — в редакторе кода «Ассетов».
                // Модель — в редактор моделей; во время игры ассет не открыть.
                Request::OpenShape(path) => {
                    if self.play_now == PlayState::Edit {
                        self.actions.push(Action::OpenShape(path));
                    } else {
                        logs.push((BAD, "Во время игры ассет не открыть: сначала «Стоп»".into()));
                    }
                }
                Request::OpenTable(path) => {
                    let project = self.explorer.project().map(Path::to_path_buf);
                    self.data.sync(project.as_deref());
                    self.data.open_path(&path);
                    self.open_workspace(DATA_WORKSPACE);
                }
                Request::OpenFile(path) => self.actions.push(Action::OpenFile(path)),
                Request::FilesChanged => {
                    let project = self.explorer.project().map(Path::to_path_buf);
                    self.assets.rescan(project.as_deref());
                }
                Request::OpenScript(path, line) => {
                    self.open_code(&path);
                    if let Some(c) = self.code.as_mut() {
                        c.go_line(line);
                    }
                    self.open_workspace(ASSETS_WORKSPACE);
                }
            }
        }
        self.push_log(logs);
    }

    /// Окна и края окна поверх любой вкладки.
    fn overlays(&mut self, ctx: &egui::Context, info: &Info) {
        if info.frameless && !info.maximized {
            self.window_edges(ctx);
        }
        if self.asking_close {
            self.close_dialog(ctx, info);
        }
        self.projects_dialog(ctx, info);
        self.open_dialog(ctx, info);
    }

    /// Во вкладке случилась ошибка: уйти из неё на соседнюю и показать плашку.
    pub(crate) fn tab_failed(&mut self, error: String) {
        let name = self.workspace_name();
        tracing::error!(
            "Вкладка «{name}» остановилась: {error}\nПоследние действия (время UTC):\n  {}",
            super::journal::actions().join("\n  ")
        );
        super::journal::note(format!("ошибка во вкладке «{name}»"));
        self.push_log(vec![(
            BAD,
            format!("Вкладка «{name}» остановилась из-за ошибки: {error}"),
        )]);
        self.failed = Some((self.workspace, error));
        self.open_workspace(if name == "Мир" {
            ASSETS_WORKSPACE
        } else {
            "Мир"
        });
    }

    /// Окна поверх всего: вкладка с ошибкой, падение в прошлый раз.
    pub(crate) fn notices(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if let Some((ws, error)) = self.failed.clone() {
            let name = WORKSPACES[ws].name;
            let resettable = self.tool(name).is_some();
            let mut close = false;
            egui::Modal::new(egui::Id::unique("tab-failed")).show(&ctx, |ui| {
                ui.set_width(560.0);
                ui.label(
                    RichText::new(format!("Вкладка «{name}» остановилась"))
                        .size(FONT_TITLE)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(
                        "В ней случилась ошибка. Остальной редактор работает, записанные \
                         файлы целы. Что случилось и последние действия — в \
                         reyvec-editor.log рядом с программой: пришлите его.",
                    )
                    .color(TEXT_DIM),
                );
                ui.add_space(GAP_M);
                ui.label(RichText::new(&error).monospace().color(BAD));
                ui.add_space(GAP_M);
                ui.horizontal(|ui| {
                    if ui
                        .button("Вернуться во вкладку")
                        .on_hover_text("Открыть её как была: ошибка может повториться")
                        .clicked()
                    {
                        self.workspace = ws;
                        close = true;
                    }
                    if resettable
                        && ui
                            .button("Сбросить вкладку")
                            .on_hover_text("Открыть её начисто: незаписанные правки в ней пропадут")
                            .clicked()
                    {
                        if let Some(tool) = self.tool_mut(name) {
                            tool.reset();
                        }
                        self.workspace = ws;
                        close = true;
                    }
                    if ui.button("Закрыть").clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.failed = None;
            }
        }
        if let Some((report, path)) = self.last_crash.clone() {
            let mut close = false;
            egui::Modal::new(egui::Id::unique("last-crash")).show(&ctx, |ui| {
                ui.set_width(640.0);
                ui.label(
                    RichText::new("В прошлый раз редактор упал")
                        .size(FONT_TITLE)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(format!(
                        "Что случилось, где в коде и ваши последние действия записаны в {}. \
                         Пришлите этот файл — по нему ошибку можно найти и закрыть тестом. \
                         Автосохранение уровня предложит вернуть несохранённые правки.",
                        path.display()
                    ))
                    .color(TEXT_DIM),
                );
                ui.add_space(GAP_M);
                let short: String = report.lines().take(40).collect::<Vec<_>>().join("\n");
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| ui.label(RichText::new(short).monospace().small()));
                ui.add_space(GAP_M);
                ui.horizontal(|ui| {
                    if ui.button("Скопировать отчёт").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                    if ui.button("Понятно").clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.last_crash = None;
            }
        }
    }

    /// Папки проекта поменялись (записали заготовку): перечитать Ассеты.
    pub(crate) fn rescan_assets(&mut self, project: Option<&Path>) {
        self.assets.rescan(project);
        self.explorer.refresh();
    }

    /// Открыть пространство по имени.
    pub(crate) fn open_workspace(&mut self, name: &str) {
        if let Some(i) = WORKSPACES.iter().position(|w| w.name == name) {
            self.workspace = i;
        }
    }

    /// Открыта вкладка «Ассеты» (с проводником или моделью во «Формах»).
    pub(crate) fn in_assets(&self) -> bool {
        WORKSPACES[self.workspace].name == ASSETS_WORKSPACE
    }

    /// Спросить, сохранить ли правки сцены перед тем, как открыть уровень `path`.
    pub(crate) fn ask_open(&mut self, path: PathBuf) {
        self.asking_open = Some(path);
    }

    /// Что показывать поверх сцены во время игры (Л.7): провода и состояния деталей
    /// (только в «Логике») и формы физики.
    pub(crate) fn debug_wanted(&self) -> (bool, bool) {
        let logic = WORKSPACES[self.workspace].name == LOGIC_WORKSPACE && self.ov.show.play_logic;
        (logic, self.ov.show.play_physics && !self.files_shown)
    }

    /// Открыто пространство «Интерфейс»: движок рисует экран игры в окне просмотра.
    pub(crate) fn in_ui_screens(&self) -> bool {
        WORKSPACES[self.workspace].name == UI_WORKSPACE && !self.files_shown
    }

    /// Фон под экраном «Интерфейса»: ровный цвет или `None` — уровень позади.
    pub(crate) fn ui_backdrop(&self) -> Option<[f32; 4]> {
        self.screens.backdrop()
    }

    /// Экран игры для окна просмотра «Интерфейса», разложенный под `size` пикселей.
    pub(crate) fn ui_layer(&mut self, size: [f32; 2]) -> Option<super::ui_screens::Layer<'_>> {
        self.screens.layer(size)
    }

    /// Вместо сцены сейчас проводник «Ассетов»: движку незачем рисовать сцену крупно.
    pub(crate) fn scene_hidden(&self) -> bool {
        self.files_shown
    }

    /// Открыто пространство «Ассеты» и в нём не открыт редактор ассета: видно проводник.
    fn files_mode(&self, info: &Info) -> bool {
        WORKSPACES[self.workspace].name == ASSETS_WORKSPACE && info.shape.is_none()
    }

    /// Что попросили сделать с прошлого вызова.
    pub(crate) fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// Прямоугольник сцены в прошлом кадре, точки интерфейса.
    pub(crate) fn viewport(&self) -> Option<Rect> {
        self.viewport
    }

    /// Мышь над сценой (а не над панелью).
    pub(crate) fn viewport_hovered(&self) -> bool {
        self.viewport_hovered
    }

    /// Строки «Консоли» (для тестов).
    #[cfg(test)]
    pub(crate) fn log_lines(&self) -> Vec<String> {
        self.log.iter().map(|(_, l)| l.clone()).collect()
    }

    /// Середина кнопки экрана «Интерфейса» с надписью `text` в точках окна (для тестов).
    #[cfg(test)]
    pub(crate) fn ui_button_at(&self, text: &str) -> Option<egui::Pos2> {
        let r = self.viewport?;
        let p = self.screens.button_center(text)?;
        Some(egui::pos2(r.left() + p[0], r.top() + p[1]))
    }

    /// Экраны «Интерфейса» (для тестов).
    #[cfg(test)]
    pub(crate) fn ui_screens(&self) -> &super::ui_screens::UiScreens {
        &self.screens
    }

    /// Новые строки журнала программы.
    pub(crate) fn push_log(&mut self, lines: impl IntoIterator<Item = (Color32, String)>) {
        for line in lines {
            if self.log.len() == LOG_LINES {
                self.log.pop_front();
            }
            self.log.push_back(line);
        }
    }

    /// Выбрать предмет (после вставки или переноса).
    pub(crate) fn select(&mut self, path: Option<Vec<usize>>) {
        if let Some(p) = &path {
            for k in 1..p.len() {
                self.open.insert(p[..k].to_vec());
            }
        }
        self.selected = path;
        self.more.clear();
    }

    /// Все выбранные: главный первым.
    fn selection(&self) -> Vec<Vec<usize>> {
        self.selected.iter().chain(&self.more).cloned().collect()
    }

    /// Добавить к выбору или убрать из него (Ctrl/Shift+щелчок).
    fn toggle_select(&mut self, p: Vec<usize>) {
        if self.selected.as_ref() == Some(&p) {
            self.selected = self.more.pop();
        } else if let Some(i) = self.more.iter().position(|x| *x == p) {
            self.more.remove(i);
        } else {
            if let Some(s) = self.selected.take() {
                self.more.push(s);
            }
            self.selected = Some(p);
        }
    }

    /// Предметы добавили, убрали или переставили: старые номера больше не те.
    pub(crate) fn structure_changed(&mut self) {
        self.more.clear();
        self.pinned = None;
        self.locked.clear();
        self.open.clear();
        self.renaming = None;
        self.name_edit = None;
    }

    /// Всё несохранённое во всех вкладках, строками для окна «Сохранить правки?» (К.1в).
    pub(crate) fn unsaved(&self, info: &Info) -> Vec<String> {
        let mut out = info.unsaved.to_vec();
        if let Some(c) = self.code.as_ref().filter(|c| c.dirty()) {
            out.push(format!("скрипт «{}»", pf_name(&c.path)));
        }
        for name in TOOLS {
            if let Some(t) = self.tool(name).filter(|t| t.has_unsaved()) {
                out.push(
                    t.unsaved_note()
                        .unwrap_or_else(|| format!("правки во вкладке «{name}»")),
                );
            }
        }
        out
    }

    /// Несохранённое вкладок, о котором «Мир» сам не знает (данные, сюжет, текст экрана).
    pub(crate) fn tabs_unsaved(&self) -> bool {
        TOOLS
            .iter()
            .any(|n| self.tool(n).is_some_and(|t| t.has_unsaved()))
    }

    /// Записать правки вкладок (данные, сюжет, скрипт). Ответ — что не записалось.
    pub(crate) fn save_tabs(&mut self) -> Vec<String> {
        let mut failed = Vec::new();
        if let Err(e) = self.save_code() {
            failed.push(e);
        }
        for name in TOOLS {
            if let Some(tool) = self.tool_mut(name) {
                tool.save_dirty();
                if tool.has_unsaved() {
                    failed.push(match tool.unsaved_note() {
                        Some(note) => format!("«{name}»: не записан {note}"),
                        None => format!("«{name}»: правки не записаны (см. плашку во вкладке)"),
                    });
                }
            }
        }
        failed
    }

    /// Окно просят закрыть, а правки не сохранены.
    pub(crate) fn ask_close(&mut self) {
        self.asking_close = true;
    }

    /// Файл сцены перечитан: выбранный предмет мог пропасть.
    pub(crate) fn scene_changed(&mut self, file: Option<&SceneFile>) {
        if let (Some(path), Some(file)) = (&self.selected, file)
            && outline::node_at(file, path).is_none()
        {
            self.selected = None;
        }
    }

    /// Раскладывает и рисует весь интерфейс.
    pub(crate) fn draw(&mut self, ui: &mut Ui, info: &Info) {
        let ctx = ui.ctx().clone();
        self.play_now = info.play;
        self.hotkeys(&ctx, info);
        if self.frames.len() == FRAME_HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back(info.frame_ms as f32);
        egui::Panel::top("editor-title")
            .exact_size(TITLE_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(BAR).inner_margin(PAD_BAR))
            .show(ui, |ui| self.title_bar(ui, info));
        egui::Panel::bottom("editor-status")
            .exact_size(STATUS_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(BAR)
                    .inner_margin(Margin::symmetric(GAP_XL as i8, 0)),
            )
            .show(ui, |ui| status_bar(ui, info, &self.status));
        // «Играть» из «Ассетов» — игру видно только в «Мире».
        if self.in_assets()
            && self
                .actions
                .iter()
                .any(|a| matches!(a, Action::Play | Action::Simulate))
        {
            self.open_workspace("Мир");
        }
        let ws = &WORKSPACES[self.workspace];
        // Вкладки на всё окно (К.2, `tool.rs`): видимая рисуется, остальные только
        // записывают свои правки.
        for name in TOOLS {
            if name != ws.name
                && let Some(tool) = self.tool_mut(name)
            {
                tool.save_dirty();
            }
        }
        if let Some(requests) = self.draw_tool(ui, ws.name) {
            self.handle_requests(requests);
            self.overlays(&ctx, info);
            return;
        }
        if info.play == PlayState::Edit && self.in_assets() != info.shape_in_assets {
            // Вкладку только что переключили между «Ассетами» и остальными: модель «Ассетов»
            // и уровень «Мира» поменяются местами к следующему кадру. Этот кадр пустой,
            // иначе на миг мелькнёт чужое окно (уровень во «Ассетах» или модель в «Мире»).
            self.files_shown = true;
            self.viewport = None;
            self.viewport_hovered = false;
            egui::CentralPanel::default()
                .frame(Frame::NONE.fill(BG))
                .show(ui, |_| {});
            ctx.request_repaint();
            return;
        }
        self.files_shown = self.files_mode(info);
        if self.files_shown {
            // Проводник на всё место между верхней и нижней полосами: сцены и панелей нет.
            self.viewport = None;
            self.viewport_hovered = false;
            egui::CentralPanel::no_frame().show(ui, |ui| self.files(ui, info));
            self.overlays(&ctx, info);
            return;
        }
        let panel_frame = Frame::NONE.fill(PANEL);
        // Одни и те же панели у всех пространств: размер, который потянули мышью,
        // сохраняется при переходе между вкладками.
        egui::Panel::left("editor-left")
            .resizable(true)
            .default_size(LEFT_WIDTH)
            .size_range(SIDE_RANGE)
            .frame(panel_frame)
            .show(ui, |ui| self.area(ui, ws, Side::Left, info));
        egui::Panel::right("editor-right")
            .resizable(true)
            .default_size(RIGHT_WIDTH)
            .size_range(SIDE_RANGE)
            .frame(panel_frame)
            .show(ui, |ui| self.area(ui, ws, Side::Right, info));
        if self.bottom_closed[self.workspace] {
            // Свёрнутая нижняя область — только строка вкладок; щелчок разворачивает.
            egui::Panel::bottom("editor-bottom-closed")
                .resizable(false)
                .exact_size(TAB_HEIGHT)
                .frame(panel_frame)
                .show(ui, |ui| self.area(ui, ws, Side::Bottom, info));
        } else {
            egui::Panel::bottom("editor-bottom")
                .resizable(true)
                .default_size(BOTTOM_HEIGHT)
                .size_range(BOTTOM_RANGE)
                .frame(panel_frame)
                .show(ui, |ui| self.area(ui, ws, Side::Bottom, info));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.scene_view(ui, info));
        if let (Some(name), Some(rect)) = (info.level_conflict, self.viewport)
            && WORKSPACES[self.workspace].name != UI_WORKSPACE
        {
            self.level_conflict_banner(&ctx, rect, name);
        }
        if info.frameless && !info.maximized {
            self.window_edges(&ctx);
        }
        if self.asking_close {
            self.close_dialog(&ctx, info);
        }
        self.projects_dialog(&ctx, info);
        self.open_dialog(&ctx, info);
    }

    /// В открытом скрипте несохранённые правки.
    pub(crate) fn code_dirty(&self) -> bool {
        self.code.as_ref().is_some_and(CodeEditor::dirty)
    }

    /// Сохранить открытый скрипт (перед закрытием окна).
    pub(crate) fn save_code(&mut self) -> Result<(), String> {
        match self.code.as_mut() {
            Some(c) if c.dirty() => c.save(),
            _ => Ok(()),
        }
    }

    /// Открыть скрипт во вкладке «Текст скрипта» «Логики» (Л.5). Несохранённый другой
    /// скрипт не закрывается: сначала его сохраняют.
    pub(crate) fn show_script(&mut self, path: &Path) {
        if self.code.as_ref().is_some_and(|c| c.path == path) {
            // Уже открыт.
        } else if self.code_dirty() {
            self.push_log([(
                BAD,
                "Открытый скрипт не сохранён: Ctrl+S, потом откройте другой".to_owned(),
            )]);
        } else {
            self.open_code(path);
        }
        if let Some(i) = WORKSPACES[self.workspace]
            .tabs(Side::Bottom)
            .iter()
            .position(|t| *t == Tab::ScriptText)
        {
            self.tabs[self.workspace][Side::Bottom.index()] = i;
        }
    }

    /// Открыть скрипт в редакторе кода.
    fn open_code(&mut self, path: &Path) {
        let project = self.explorer.project().map(Path::to_path_buf);
        match CodeEditor::open(path, project.as_deref()) {
            Ok(c) => self.code = Some(c),
            Err(e) => self.push_log([(BAD, e)]),
        }
    }

    /// Редактор кода вместо проводника.
    fn code_view(&mut self, ui: &mut Ui) -> bool {
        let Some(code) = self.code.as_mut() else {
            return false;
        };
        for out in code.draw(ui) {
            match out {
                CodeOut::Close => {
                    self.code = None;
                    self.explorer.refresh();
                }
                CodeOut::Saved => self.explorer.refresh(),
                CodeOut::Reveal(p) => self.actions.push(Action::ShowInFolder(p)),
                CodeOut::Log(c, t) => self.push_log([(c, t)]),
            }
        }
        true
    }

    /// Проводник «Ассетов» и то, что он просит.
    fn files(&mut self, ui: &mut Ui, info: &Info) {
        if self.code_view(ui) {
            return;
        }
        self.explorer.set_busy(info.scene_path, info.dirty);
        let requests = tab::Tool::draw(&mut self.explorer, ui);
        self.handle_requests(requests);
    }

    /// «Сохранить правки перед закрытием?»
    fn close_dialog(&mut self, ctx: &egui::Context, info: &Info) {
        let modal = egui::Modal::new(Id::unique("editor-close")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new("Сохранить правки?")
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_M);
            ui.label(RichText::new("Не сохранено (без сохранения пропадёт):").color(TEXT_DIM));
            for line in self.unsaved(info) {
                ui.label(RichText::new(format!("•  {line}")).color(TEXT));
            }
            ui.add_space(GAP_XL);
            ui.horizontal(|ui| {
                let save = egui::Button::new(RichText::new("Сохранить").color(BG)).fill(ACCENT);
                if ui.add(save).clicked() {
                    self.actions.push(Action::SaveAndClose);
                    self.asking_close = false;
                }
                if ui.button("Не сохранять").clicked() {
                    self.actions.push(Action::ForceClose);
                    self.asking_close = false;
                }
                if ui.button("Отмена").clicked() {
                    self.asking_close = false;
                }
            });
        });
        if modal.should_close() {
            self.asking_close = false;
        }
    }

    /// «Сохранить правки перед тем, как открыть другой уровень?»
    fn open_dialog(&mut self, ctx: &egui::Context, info: &Info) {
        let Some(path) = self.asking_open.clone() else {
            return;
        };
        let mut done = false;
        let modal = egui::Modal::new(Id::unique("editor-open-level")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(
                RichText::new("Сохранить правки?")
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_M);
            ui.label(
                RichText::new(format!(
                    "В сцене {} есть несохранённые правки. Потом откроется «{}».",
                    info.scene_name,
                    pf_name(&path)
                ))
                .color(TEXT_DIM),
            );
            ui.add_space(GAP_XL);
            ui.horizontal(|ui| {
                let save =
                    egui::Button::new(RichText::new("Сохранить и открыть").color(BG)).fill(ACCENT);
                if ui.add_enabled(info.can_save, save).clicked() {
                    self.actions.push(Action::SaveAndOpen(path.clone()));
                    done = true;
                }
                if ui.button("Не сохранять").clicked() {
                    self.actions.push(Action::DiscardAndOpen(path.clone()));
                    done = true;
                }
                if ui.button("Отмена").clicked() {
                    done = true;
                }
            });
        });
        if done || modal.should_close() {
            self.asking_open = None;
        }
    }

    fn hotkeys(&mut self, ctx: &egui::Context, info: &Info) {
        use egui::{Key, Modifiers};
        let (f5, esc) = ctx.input(|i| (i.key_pressed(Key::F5), i.key_pressed(Key::Escape)));
        if f5 {
            self.actions.push(match info.play {
                PlayState::Edit => Action::Play,
                PlayState::Playing | PlayState::Paused => Action::Stop,
            });
        } else if esc && info.play != PlayState::Edit {
            self.actions.push(Action::Stop);
        } else if esc
            && info.shape.as_ref().is_some_and(|s| !s.scene)
            && !ctx.egui_wants_keyboard_input()
        {
            self.actions.push(Action::CloseShape);
            return;
        }
        // В проводнике свои клавиши (Ctrl+C, Delete, F2…): они про файлы, а не про сцену.
        if self.files_mode(info) {
            return;
        }
        // Ctrl+Shift+S — во всех вкладках, раньше их своих Ctrl+S (К.1в).
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S)) {
            self.actions.push(Action::SaveAll);
        }
        if info.play != PlayState::Edit {
            if ctx.input(|i| i.key_pressed(Key::F8)) {
                self.actions.push(Action::Eject);
            }
            return;
        }
        // В «Данных» Ctrl+S, Ctrl+Z и прочее — про таблицы (`data_ui.rs`), не про сцену.
        if WORKSPACES[self.workspace].name == DATA_WORKSPACE {
            return;
        }
        // Вкладка с панелями забирает свои клавиши правки сама («Интерфейс»: Ctrl+Z, Delete
        // и копия — про экран, файл .rui, а не про сцену).
        let name = WORKSPACES[self.workspace].name;
        if let Some(tool) = self.tool_mut(name).filter(|t| t.panels())
            && tool.keys(ctx)
        {
            return;
        }
        let save = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        if save {
            self.actions.push(Action::Save);
        }
        // В «Сюжете» Ctrl+Z, Delete, копирование — про сюжет: сцену, которой не видно, они
        // не трогают (раньше Ctrl+Z в диалоге молча отменял правку уровня).
        if WORKSPACES[self.workspace].name == STORY_WORKSPACE {
            return;
        }
        // Пока печатают в поле, буквы и Ctrl+Z принадлежат полю.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (redo, undo) = ctx.input_mut(|i| {
            let redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y);
            (redo, i.consume_key(Modifiers::COMMAND, Key::Z))
        });
        if redo {
            self.actions.push(Action::Redo);
        } else if undo {
            self.actions.push(Action::Undo);
        }
        // Ctrl+C, X, V приходят от окна событиями «копировать», «вырезать», «вставить».
        let (copy, cut, paste, dup, del, f2) = ctx.input_mut(|i| {
            let ev =
                |i: &egui::InputState, want: fn(&egui::Event) -> bool| i.events.iter().any(want);
            let paste_text = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) if t.trim_start().starts_with('(') => Some(t.clone()),
                _ => None,
            });
            let copy = ev(i, |e| matches!(e, egui::Event::Copy));
            let cut = ev(i, |e| matches!(e, egui::Event::Cut));
            // В буфере Windows картинка, а не текст: окно шлёт «вставить картинку» —
            // вставляем предмет из своего буфера, как и при чужом тексте.
            let paste = ev(i, |e| {
                matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_))
            });
            let mut cmd = |key| i.consume_key(Modifiers::COMMAND, key);
            let (c, x, v, d) = (cmd(Key::C), cmd(Key::X), cmd(Key::V), cmd(Key::D));
            (
                copy || c,
                cut || x,
                (paste || v).then_some(paste_text),
                d,
                i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::NONE, Key::F2),
            )
        });
        // Во «Формах» клавиши — для деталей модели, а не для предметов сцены.
        if let Some(shape) = &info.shape {
            let f = ctx.input(|i| i.modifiers.is_none() && i.key_pressed(Key::F));
            // W, E, R — двигать, повернуть, размер (в полёте и с зажатой правой кнопкой эти
            // буквы ведут камеру).
            let looking = ctx.input(|i| i.pointer.secondary_down());
            if !shape.free && !looking {
                for (key, m) in [
                    (Key::W, GizmoMode::Move),
                    (Key::E, GizmoMode::Turn),
                    (Key::R, GizmoMode::Size),
                ] {
                    if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(key)) {
                        self.gizmo_mode = m;
                    }
                }
            }
            // Выбрана лампа сцены 3D — Delete убирает её.
            let del = del && !(shape.scene && self.lamp_delete(shape.text));
            for (on, cmd) in [
                (f, PartCmd::Focus),
                (copy && !cut, PartCmd::Copy),
                (cut, PartCmd::Cut),
                (paste.is_some(), PartCmd::Paste),
                (dup, PartCmd::Duplicate),
                (del, PartCmd::Remove),
            ] {
                if on {
                    self.shape_command(shape.text, cmd);
                }
            }
            return;
        }
        if let Some(text) = paste {
            self.actions.push(Action::Paste {
                after: self.selected.clone(),
                text,
            });
        }
        if let Some(path) = self.selected.clone() {
            if copy || cut {
                self.actions.push(Action::Copy {
                    path: path.clone(),
                    cut,
                });
            }
            if dup {
                self.actions.push(Action::Duplicate(path.clone()));
            }
            if del {
                self.actions.push(Action::Delete(path.clone()));
            }
            if f2
                && let Some(file) = info.scene
                && let Some(n) = outline::node_at(file, &path)
            {
                self.renaming = Some((path, n.name.clone()));
            }
        }
        // Ctrl+Shift+G раньше Ctrl+G: иначе её съест более короткое сочетание.
        let (ungroup, group) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G),
                i.consume_key(Modifiers::COMMAND, Key::G),
            )
        });
        if ungroup && let Some(p) = self.selected.clone() {
            self.actions.push(Action::Ungroup(p));
        } else if group && !self.more.is_empty() {
            self.actions.push(Action::Group(self.selection()));
        }
        let (q, w, e, r, t, f) = ctx.input(|i| {
            let k = |key| i.modifiers.is_none() && i.key_pressed(key);
            (
                k(Key::Q),
                k(Key::W),
                k(Key::E),
                k(Key::R),
                k(Key::T),
                k(Key::F),
            )
        });
        for (on, tool) in [
            (q, Tool::Select),
            (w, Tool::Move),
            (e, Tool::Rotate),
            (r, Tool::Scale),
            (t, Tool::Measure),
        ] {
            if on {
                self.vp.tool = tool;
            }
        }
        if f {
            self.focus_selected(info);
        }
        // Закладки камеры: Ctrl+цифра — запомнить, цифра — вернуться.
        const DIGITS: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (k, key) in DIGITS.into_iter().enumerate() {
            let (save, go) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::COMMAND, key),
                    i.consume_key(Modifiers::NONE, key),
                )
            });
            if save && let Some(v) = info.view {
                self.ov.bookmarks[k] = Some((v.center, v.zoom));
            } else if go && let Some((center, zoom)) = self.ov.bookmarks[k] {
                self.actions.push(Action::SetCamera { center, zoom });
            }
        }
        if esc && self.vp.drag.is_none() {
            self.selected = None;
        }
    }

    /// Числа выбранной части модели (М.3) по сворачиваемым карточкам: размеры, место,
    /// цвет, новая деталь. У чисел кнопки «−» и «+», тянуть их можно без края экрана.
    /// Открыто пространство «Логика».
    fn in_logic(&self) -> bool {
        WORKSPACES[self.workspace].name == LOGIC_WORKSPACE
    }

    /// Край окна под мышью: курсор «тянуть» и начало растягивания.
    fn window_edges(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let Some(dir) = edge_at(screen, p, EDGE) else {
            return;
        };
        ctx.set_cursor_icon(resize_cursor(dir));
        if ctx.input(|i| i.pointer.primary_pressed()) {
            self.actions.push(Action::Resize(dir));
        }
    }

    fn title_bar(&mut self, ui: &mut Ui, info: &Info) {
        // Пустое место полосы: тащить окно и разворачивать двойным щелчком. Кнопки и
        // вкладки ниже лежат поверх и забирают мышь себе.
        let bar = ui.max_rect();
        let full = ui.clip_rect();
        ui.painter().hline(
            full.x_range(),
            full.bottom() - 0.5,
            Stroke::new(LINE, BORDER),
        );
        let drag = ui.interact(
            bar,
            ui.scope_id().with("drag-window"),
            Sense::click_and_drag(),
        );
        if info.frameless {
            if drag.drag_started_by(egui::PointerButton::Primary) {
                self.actions.push(Action::DragWindow);
            }
            if drag.double_clicked() {
                self.actions.push(Action::ToggleMaximize);
            }
        }
        let mut left = 0.0;
        let mut right = bar.right();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_S;
            logo(ui);
            ui.scope(|ui| self.menus(ui, info));
            left = ui.min_rect().right();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if info.frameless {
                    self.window_buttons(ui, info);
                    ui.add_space(GAP_XL);
                }
                ui.spacing_mut().item_spacing.x = GAP_M;
                self.play_buttons(ui, info.play);
                right = ui.min_rect().left();
            });
        });
        // Вкладки пространств посередине окна; если места мало — сразу за названием.
        let w = self.tabs_width;
        // Свёрнутое окно бывает в несколько точек: тогда правая граница левее левой, и
        // вкладки просто встают за названием.
        let lo = left + GAP_XL;
        let x = (full.center().x - w / 2.0).clamp(lo, (right - GAP_XL - w).max(lo));
        let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(w.max(1.0), bar.height()));
        let r = ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| self.workspace_tabs(ui),
        );
        if (r.inner - self.tabs_width).abs() > 0.5 {
            // Первый кадр или новый шрифт: переложить кадр, чтобы вкладки не прыгали.
            ui.ctx().request_discard("ширина вкладок пространств");
        }
        self.tabs_width = r.inner;
    }

    /// Меню под названием движка: «Файл», «Вид», «Справка» и их пункты.
    fn menus(&mut self, ui: &mut Ui, info: &Info) {
        // Название — как подпись, без рамки; рамка только под мышью.
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        let mut pick = None;
        let actions = &mut self.actions;
        let current = self.workspace;
        let status = &mut self.status;
        let brand = RichText::new("ReyVec").color(TEXT).size(FONT_BRAND);
        ui.menu_button(brand, |ui| {
            ui.set_min_width(180.0);
            ui.menu_button("Файл", |ui| {
                if ui
                    .button("Проекты…")
                    .on_hover_text("Создать проект, открыть другой, недавние")
                    .clicked()
                {
                    actions.push(Action::ShowProjects);
                    ui.close();
                }
                ui.separator();
                // Другую сцену — только когда правки этой сохранены и идёт правка.
                let free = !info.dirty && info.play == PlayState::Edit && info.can_save;
                let why = "Сначала сохраните правки (Ctrl+S) и остановите игру";
                if ui
                    .add_enabled(free, egui::Button::new("Новая сцена"))
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    actions.push(Action::NewScene);
                    ui.close();
                }
                // Уровень можно открыть и с правками: редактор спросит, сохранить ли их.
                ui.add_enabled_ui(info.play == PlayState::Edit, |ui| {
                    ui.menu_button("Открыть уровень", |ui| {
                        ui.set_min_width(240.0);
                        if info.scenes.is_empty() {
                            ui.label(RichText::new("В папке scenes уровней нет").color(MUTED));
                        }
                        for l in info.scenes {
                            let current = info.level == Some(l.path.as_path());
                            let text = if l.three_d {
                                format!("{}   3D", l.name)
                            } else {
                                l.name.clone()
                            };
                            if ui.selectable_label(current, text).clicked() && !current {
                                actions.push(Action::OpenScene(l.path.clone()));
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Уровень откроется в «Мире» вместо этого")
                    .on_disabled_hover_text("Сначала остановите игру");
                });
                if ui
                    .add_enabled(
                        info.can_restore,
                        egui::Button::new("Восстановить автосохранение"),
                    )
                    .on_hover_text(
                        "Вернуть правки, которые редактор сам записал, но в файл они не попали",
                    )
                    .clicked()
                {
                    actions.push(Action::RestoreAutosave);
                    ui.close();
                }
                ui.separator();
                let save = egui::Button::new("Сохранить сцену").shortcut_text("Ctrl+S");
                if ui.add_enabled(info.can_save, save).clicked() {
                    actions.push(Action::Save);
                    ui.close();
                }
                let all = egui::Button::new("Сохранить всё").shortcut_text("Ctrl+Shift+S");
                if ui.add(all).clicked() {
                    actions.push(Action::SaveAll);
                    ui.close();
                }
                if ui.button("Перечитать сцену с диска").clicked() {
                    actions.push(Action::ReloadScene);
                    ui.close();
                }
                ui.separator();
                if ui.button("Выход").clicked() {
                    actions.push(Action::Close);
                    ui.close();
                }
            });
            ui.menu_button("Правка", |ui| {
                let undo = egui::Button::new("Отменить").shortcut_text("Ctrl+Z");
                if ui.add_enabled(info.can_undo, undo).clicked() {
                    actions.push(Action::Undo);
                    ui.close();
                }
                let redo = egui::Button::new("Повторить").shortcut_text("Ctrl+Y");
                if ui.add_enabled(info.can_redo, redo).clicked() {
                    actions.push(Action::Redo);
                    ui.close();
                }
            });
            ui.menu_button("Вид", |ui| {
                for (i, w) in WORKSPACES.iter().enumerate() {
                    if ui
                        .selectable_label(i == current, w.name)
                        .on_hover_text(w.hint)
                        .clicked()
                    {
                        pick = Some(i);
                        ui.close();
                    }
                }
                ui.separator();
                ui.menu_button("Нижняя строка", |ui| {
                    for (on, name) in status.iter_mut().zip(STATUS_ITEMS) {
                        ui.checkbox(on, name);
                    }
                });
                if ui.button("Камера в начало сцены").clicked() {
                    actions.push(Action::ResetCamera);
                    ui.close();
                }
            });
            ui.menu_button("Справка", |ui| {
                ui.label("F5 — играть или остановить");
                ui.label("Esc во время игры — остановить");
                ui.label("Щелчок по предмету — выбрать, двойной — выбрать вложенный");
                ui.label("Q, W, E, R — выбор, сдвиг, поворот, размер");
                ui.label("F — показать выбранный предмет");
                ui.label("Ctrl+S — сохранить, Ctrl+Z — отменить, Ctrl+Y — повторить");
                ui.label("Колесо над сценой — приблизить");
                ui.label(
                    "Перетаскивание пустого места, средней или правой кнопкой — сдвинуть камеру",
                );
                ui.label("Двойной щелчок по верхней полосе — окно меньше или больше");
            });
        });
        if let Some(i) = pick {
            self.workspace = i;
        }
    }

    /// Вкладки пространств; возвращает их ширину.
    fn workspace_tabs(&mut self, ui: &mut Ui) -> f32 {
        Frame::NONE
            .fill(BG)
            .stroke(Stroke::new(LINE, BORDER))
            .corner_radius(RADIUS_L)
            .inner_margin(Margin::same(GAP_XS as i8 + 1))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = GAP_XS;
                for (i, w) in WORKSPACES.iter().enumerate() {
                    let on = i == self.workspace;
                    let text =
                        RichText::new(w.name).color(if on { Color32::WHITE } else { TEXT_DIM });
                    let button = egui::Button::new(text)
                        .fill(if on { HOVER } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(RADIUS_L - 3);
                    if ui.add(button).on_hover_text(w.hint).clicked() {
                        self.workspace = i;
                    }
                }
            })
            .response
            .rect
            .width()
    }

    fn play_buttons(&mut self, ui: &mut Ui, play: PlayState) {
        // Справа налево: последняя кнопка в коде — левая на экране.
        match play {
            // «Интерфейс»: «Симуляция» оживляет экран, а не уровень (И.11к).
            PlayState::Edit if self.in_ui_screens() && self.screen_tool().live() => {
                if icon_button(ui, Icon::Stop, "Стоп", false)
                    .on_hover_text("Вернуться к правке экрана (Esc)")
                    .clicked()
                {
                    self.screen_tool().set_live(false);
                }
            }
            PlayState::Edit if self.in_ui_screens() => {
                if icon_button(ui, Icon::Play, "Играть", true).clicked() {
                    self.actions.push(Action::Play);
                }
                if icon_button(ui, Icon::Play, "Симуляция", false)
                    .on_hover_text(
                        "Экран живёт, как в игре: кнопки нажимаются, экраны сменяются, а что \
                         сделала бы игра (переход на уровень, выход, функции скриптов), \
                         пишется в «Консоль». Esc — к правке.",
                    )
                    .clicked()
                {
                    self.screen_tool().set_live(true);
                    // Внизу сразу видна «Консоль».
                    let ws = &WORKSPACES[self.workspace];
                    if let Some(i) = ws
                        .tabs(Side::Bottom)
                        .iter()
                        .position(|t| *t == Tab::Console)
                    {
                        self.tabs[self.workspace][Side::Bottom.index()] = i;
                        self.bottom_closed[self.workspace] = false;
                    }
                }
            }
            PlayState::Edit => {
                if icon_button(ui, Icon::Play, "Играть", true).clicked() {
                    self.actions.push(Action::Play);
                }
                if icon_button(ui, Icon::Play, "Симуляция", false)
                    .on_hover_text(
                        "Физика и логика идут, а герой стоит: смотреть, как падают и катятся \
                         предметы. Камера свободна.",
                    )
                    .clicked()
                {
                    self.actions.push(Action::Simulate);
                }
            }
            PlayState::Playing => {
                if icon_button(ui, Icon::Stop, "Стоп", false).clicked() {
                    self.actions.push(Action::Stop);
                }
                if icon_button(ui, Icon::Pause, "Пауза", false).clicked() {
                    self.actions.push(Action::Pause);
                }
            }
            PlayState::Paused => {
                if icon_button(ui, Icon::Stop, "Стоп", false).clicked() {
                    self.actions.push(Action::Stop);
                }
                if icon_button(ui, Icon::Play, "Дальше", true).clicked() {
                    self.actions.push(Action::Resume);
                }
            }
        }
    }

    fn window_buttons(&mut self, ui: &mut Ui, info: &Info) {
        let size = vec2(WINDOW_BUTTON_WIDTH, TITLE_HEIGHT);
        for (icon, action, hover) in [
            (Icon::Close, Action::Close, CLOSE_HOVER),
            (
                if info.maximized {
                    Icon::Restore
                } else {
                    Icon::Maximize
                },
                Action::ToggleMaximize,
                HOVER,
            ),
            (Icon::Minimize, Action::Minimize, HOVER),
        ] {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let label = match action {
                Action::Close => "Закрыть",
                Action::Minimize => "Свернуть",
                _ if info.maximized => "Сделать окно меньше",
                _ => "Развернуть",
            };
            let response = response.on_hover_text(label);
            if response.hovered() {
                ui.painter().rect_filled(rect, 0, hover);
            }
            let color = if response.hovered() {
                Color32::WHITE
            } else {
                TEXT_DIM
            };
            paint_icon(ui.painter(), rect.center(), icon, color);
            if response.clicked() {
                self.actions.push(action);
            }
        }
    }

    /// Одна область: строка вкладок и открытая вкладка.
    fn area(&mut self, ui: &mut Ui, ws: &Workspace, side: Side, info: &Info) {
        let tabs = ws.tabs(side);
        let badges: Vec<Option<usize>> = tabs
            .iter()
            .map(|t| self.tool(ws.name).and_then(|tool| tool.badge(*t)))
            .collect();
        let active = &mut self.tabs[self.workspace][side.index()];
        if *active >= tabs.len() {
            *active = 0;
        }
        let bottom = side == Side::Bottom;
        let fold = bottom.then_some(self.bottom_closed[self.workspace]);
        let (picked, strip) = tab_strip(ui, tabs, active, &badges, fold);
        // Значки справа в строке вкладок — у вкладки с панелями свои.
        let open = tabs.get(*active).copied();
        if let (Some(tab), Some(tool)) = (open, self.tool_mut(ws.name)) {
            tool.panel_header(ui, tab, strip);
        }
        let active = &mut self.tabs[self.workspace][side.index()];
        let closed = &mut self.bottom_closed[self.workspace];
        if let Some(i) = picked {
            // Внизу щелчок по открытой вкладке сворачивает область, по любой — разворачивает.
            if bottom {
                *closed = !*closed && i == *active;
            }
            *active = i;
        }
        if bottom && self.bottom_closed[self.workspace] {
            return;
        }
        let tab = tabs[self.tabs[self.workspace][side.index()]];
        Frame::NONE.inner_margin(PAD_PANEL).show(ui, |ui| {
            // Свои вкладки вкладки с панелями («Интерфейс») — у неё.
            if let Some(tool) = self.tool_mut(ws.name)
                && tool.panel(ui, tab)
            {
                return;
            }
            // Ассеты прокручивают дерево и плитки сами, профайлер раскладывается в колонки
            // по месту и прокрутки не имеет.
            match tab {
                Tab::Assets => {
                    if let Some(path) = self.assets.draw(ui) {
                        self.actions.push(Action::OpenShape(path));
                    }
                    return;
                }
                Tab::Profiler => return profiler(ui, info, &self.frames),
                // Редактор кода прокручивает текст сам.
                Tab::ScriptText => {
                    if !self.code_view(ui) {
                        ui.label(
                            RichText::new(
                                "Скрипт не открыт. «Открыть» в карточке «Скрипт» у предмета \
                                 или щелчок по скрипту во вкладке «Скрипты» слева.",
                            )
                            .color(MUTED),
                        );
                    }
                    return;
                }
                // Фильтр и «Очистить» над прокруткой: всегда на виду.
                Tab::Console => console_bar(ui, &mut self.log_filter, &mut self.log),
                _ => {}
            }
            egui::ScrollArea::vertical()
                .id_salt(("area", self.workspace, side.index()))
                .auto_shrink(false)
                .stick_to_bottom(tab == Tab::Console)
                .show(ui, |ui| match tab {
                    Tab::Hierarchy if info.shape.is_some() => self.shape_tree(ui, info),
                    Tab::Inspector if info.shape.is_some() && self.in_logic() => {
                        self.shape_logic(ui, info)
                    }
                    Tab::Inspector if info.shape.is_some() => self.shape_inspector(ui, info),
                    Tab::Hierarchy => self.hierarchy(ui, info),
                    Tab::Inspector => self.inspector(ui, info),
                    Tab::Console => console(ui, &self.log, self.log_filter),
                    Tab::Assets
                    | Tab::Profiler
                    | Tab::UiProps
                    | Tab::UiLogic
                    | Tab::UiDebug
                    | Tab::UiScreens => {}
                    Tab::Scripts => {
                        let open = self.code.as_ref().map(|c| c.path.clone());
                        let mut select = None;
                        super::logic_ui::scripts::scripts_list(
                            ui,
                            info.scene,
                            open.as_deref(),
                            &mut self.actions,
                            &mut select,
                        );
                        if select.is_some() {
                            self.select(select);
                        }
                    }
                    Tab::ScriptText => {}
                    Tab::Controls => super::logic_ui::controls::controls_tab(
                        ui,
                        info.scene,
                        info.controls,
                        info.play == PlayState::Edit,
                        &mut self.actions,
                    ),
                    Tab::Soon { title, text } => soon(ui, title, text),
                });
        });
    }
}

/// Куда бросить предмет относительно строки иерархии.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drop {
    Before,
    After,
    /// Внутрь, последним вложенным.
    Into,
}

/// Лупа поиска.
fn paint_search(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    let p = ui.painter();
    let c = r.center() + vec2(-1.5, -1.5);
    p.circle_stroke(c, 4.5, Stroke::new(1.3, MUTED));
    p.line_segment(
        [c + vec2(3.2, 3.2), c + vec2(6.5, 6.5)],
        Stroke::new(1.5, MUTED),
    );
}

/// Глаз: открытый — предмет виден, перечёркнутый — скрыт в редакторе.
pub(crate) fn paint_eye(p: &egui::Painter, c: Pos2, open: bool, color: Color32) {
    let s = Stroke::new(1.3, color);
    let arc = |sign: f32| {
        (0..=12).map(move |i| {
            let t = std::f32::consts::PI * i as f32 / 12.0;
            c + vec2(-7.0 * sign * t.cos(), -4.0 * sign * t.sin())
        })
    };
    let pts: Vec<Pos2> = arc(1.0).chain(arc(-1.0)).collect();
    p.add(egui::Shape::closed_line(pts, s));
    p.circle_filled(c, 1.8, color);
    if !open {
        p.line_segment([c + vec2(-7.0, 5.0), c + vec2(7.0, -5.0)], s);
    }
}

/// Замок: закрытый — предмет закреплён, открытый — дужка приподнята.
pub(crate) fn paint_lock(p: &egui::Painter, c: Pos2, closed: bool, color: Color32) {
    let s = Stroke::new(1.3, color);
    let body = Rect::from_center_size(c + vec2(0.0, 2.5), vec2(10.0, 7.0));
    p.rect_stroke(body, 1, s, egui::StrokeKind::Middle);
    let lift = if closed { 0.0 } else { 2.5 };
    let top = body.top() - 4.5 - lift;
    let (l, r) = (body.left() + 2.0, body.right() - 2.0);
    p.line_segment([pos2(l, body.top()), pos2(l, top)], s);
    p.line_segment([pos2(l, top), pos2(r, top)], s);
    p.line_segment([pos2(r, top), pos2(r, body.top() - lift)], s);
}

/// Строка вкладок наверху области; возвращает вкладку, по которой щёлкнули, и саму строку. `badges` —
/// число у вкладки (сколько проблем). `fold` — область сворачивается: `Some(свёрнута)`,
/// справа стрелка.
fn tab_strip(
    ui: &mut Ui,
    tabs: &[Tab],
    active: &usize,
    badges: &[Option<usize>],
    fold: Option<bool>,
) -> (Option<usize>, Rect) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TAB_HEIGHT), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, BORDER),
    );
    let mut clicked = None;
    let mut x = rect.left() + 6.0;
    for (i, tab) in tabs.iter().enumerate() {
        let font = FontId::proportional(FONT_BODY);
        let badge = badges.get(i).copied().flatten();
        let text = match badge {
            Some(n) if n > 0 => format!("{} · {n}", tab.label()),
            _ => tab.label().to_owned(),
        };
        let width = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), TEXT)
            .size()
            .x
            + 20.0;
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(width, TAB_HEIGHT));
        let response = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tab, true, tab.label()));
        let on = i == *active && fold != Some(true);
        if response.clicked() {
            clicked = Some(i);
        }
        if response.hovered() && !on {
            ui.painter()
                .rect_filled(r.shrink2(vec2(0.0, 4.0)), 6, HOVER);
        }
        let color = if on {
            Color32::WHITE
        } else if badge.is_some_and(|n| n > 0) {
            WARN
        } else {
            MUTED
        };
        ui.painter()
            .text(r.center(), Align2::CENTER_CENTER, text, font, color);
        if on {
            let line = Rect::from_min_max(
                pos2(r.left() + 8.0, r.bottom() - 2.0),
                pos2(r.right() - 8.0, r.bottom()),
            );
            ui.painter().rect_filled(line, 1, ACCENT);
        }
        x += width + 2.0;
    }
    if let Some(closed) = fold {
        let r = Rect::from_min_size(
            pos2(rect.right() - TAB_HEIGHT - 4.0, rect.top()),
            vec2(TAB_HEIGHT, TAB_HEIGHT),
        );
        let response = ui
            .interact(r, ui.scope_id().with("fold"), Sense::click())
            .on_hover_text(if closed {
                "Развернуть"
            } else {
                "Свернуть"
            });
        if response.hovered() {
            ui.painter().rect_filled(r.shrink(4.0), 6, HOVER);
        }
        // Стрелка вверх — развернуть, вниз — свернуть.
        let c = r.center();
        let d = if closed { -2.0 } else { 2.0 };
        ui.painter().line(
            vec![c + vec2(-4.0, -d), c + vec2(0.0, d), c + vec2(4.0, -d)],
            Stroke::new(1.3, TEXT_DIM),
        );
        if response.clicked() {
            clicked = Some(*active);
        }
    }
    (clicked, rect)
}

/// Карточка с заголовком; щелчок по заголовку сворачивает её (запоминается по названию).
pub(crate) fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, BORDER_STRONG))
        .corner_radius(RADIUS_L)
        .inner_margin(PAD_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let id = Id::unique(("editor-card", title));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                id,
                true,
            );
            let (rect, header) = ui.allocate_exact_size(
                vec2(ui.available_width(), FONT_TITLE + GAP_S),
                Sense::click(),
            );
            if header.clicked() {
                state.toggle(ui);
            }
            let open = state.openness(ui.ctx());
            let color = if header.hovered() {
                Color32::WHITE
            } else {
                TEXT
            };
            let arrow = Rect::from_center_size(
                pos2(rect.right() - GAP_M, rect.center().y),
                vec2(GAP_L, GAP_L),
            );
            let painter = ui.painter();
            paint_icon(
                painter,
                arrow.center(),
                if open > 0.5 {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                MUTED,
            );
            painter.text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(FONT_TITLE),
                color,
            );
            state.show_body_unindented(ui, |ui| {
                ui.add_space(GAP_XS);
                add(ui);
            });
        });
    ui.add_space(GAP_M);
}

/// Маленькая круговая стрелка «сбросить к обычному значению».
fn reset_button(ui: &mut Ui) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let color = if resp.hovered() {
        Color32::WHITE
    } else {
        MUTED
    };
    let c = r.center();
    let s = Stroke::new(1.3, color);
    let pts: Vec<Pos2> = (0..=16)
        .map(|k| {
            let t = 0.6 + k as f32 * 0.32;
            c + vec2(t.cos(), t.sin()) * 5.0
        })
        .collect();
    let tip = pts[0];
    ui.painter().add(egui::Shape::line(pts, s));
    ui.painter().line_segment([tip, tip + vec2(3.0, -1.0)], s);
    ui.painter().line_segment([tip, tip + vec2(-0.5, -3.2)], s);
    resp.on_hover_text("Вернуть обычное значение")
}

pub(crate) fn prop(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).color(TEXT_DIM));
}

/// Строка инспектора: подпись, значение, шаг мыши, единица, какая это правка.
type Row = (&'static str, f64, f64, &'static str, fn(f64) -> Change);

/// Что сделали с числовым полем в этом кадре.
pub(crate) enum FieldEdit {
    /// Новое значение; `commit: false` — его ещё тянут мышью.
    Value(f64, bool),
    /// Перетаскивание кончилось на прошлом значении.
    End,
}

impl FieldEdit {
    /// Действие для цикла окна; `make` строит правку с готовым значением.
    pub(crate) fn action(self, make: impl FnOnce(f64) -> Action) -> Action {
        match self {
            FieldEdit::Value(v, commit) => match make(v) {
                Action::Edit { edit, .. } => Action::Edit { edit, commit },
                other => other,
            },
            FieldEdit::End => Action::EndEdit,
        }
    }
}

/// Сколько щелчков колеса мыши в этом кадре (плюс — от себя, приблизить).
fn wheel_steps(i: &egui::InputState) -> f32 {
    i.events
        .iter()
        .map(|e| match e {
            egui::Event::MouseWheel { unit, delta, .. } => match unit {
                egui::MouseWheelUnit::Line => delta.y,
                egui::MouseWheelUnit::Point => delta.y / 50.0,
                egui::MouseWheelUnit::Page => delta.y * 4.0,
            },
            _ => 0.0,
        })
        .sum()
}

fn endless_id() -> Id {
    Id::unique("editor-endless-drag")
}

/// В этом кадре мышью тянут число или камеру: окно не даёт курсору упереться в край
/// экрана (перепрыгивает на другую сторону), и тянуть можно сколько угодно.
pub(crate) fn endless_drag(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(endless_id(), true));
}

/// Тянули ли в прошлом кадре что-то без края экрана (и забыть об этом).
pub(crate) fn take_endless_drag(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(endless_id()))
        .unwrap_or(false)
}

/// Число с кнопками «−» и «+» по бокам: тянуть мышью (без края экрана), ввести с
/// клавиатуры или шагнуть на `step`. Не меньше `min`.
fn step_field(
    ui: &mut Ui,
    v: f64,
    speed: f64,
    step: f64,
    min: f64,
    mark: Option<Color32>,
) -> Option<FieldEdit> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        let small = |ui: &mut Ui, text: &str, hint: String| {
            ui.add(
                egui::Button::new(RichText::new(text).size(FONT_SMALL).color(TEXT_DIM))
                    .min_size(vec2(15.0, 20.0))
                    .corner_radius(RADIUS_S),
            )
            .on_hover_text(hint)
        };
        let s = ron_edit::num(step);
        // В строке справа налево виджеты встают в обратном порядке.
        let flip = ui.layout().prefer_right_to_left();
        for k in 0..3 {
            match (k, flip) {
                (0, false) | (2, true) => {
                    if small(ui, "−", format!("Меньше на {s}")).clicked() {
                        out = Some(FieldEdit::Value((v - step).max(min), true));
                    }
                }
                (1, _) => {
                    if let Some(e) = num_field(ui, v, speed, mark, "", true) {
                        out = Some(match e {
                            FieldEdit::Value(x, c) => FieldEdit::Value(x.max(min), c),
                            end => end,
                        });
                    }
                }
                _ => {
                    if small(ui, "+", format!("Больше на {s}")).clicked() {
                        out = Some(FieldEdit::Value((v + step).max(min), true));
                    }
                }
            }
        }
    });
    out
}

/// Число, которое тянут мышью или вводят с клавиатуры; `mark` — цветная полоска слева.
pub(crate) fn num_field(
    ui: &mut Ui,
    v: f64,
    speed: f64,
    mark: Option<Color32>,
    suffix: &str,
    enabled: bool,
) -> Option<FieldEdit> {
    let mut x = v;
    let r = ui.add_enabled(
        enabled,
        egui::DragValue::new(&mut x)
            .speed(speed)
            .min_decimals(2)
            .max_decimals(3)
            .suffix(suffix)
            .update_while_editing(false),
    );
    if let Some(c) = mark {
        let rect = r.rect;
        let bar = Rect::from_min_max(rect.left_top(), pos2(rect.left() + 2.0, rect.bottom()));
        ui.painter().rect_filled(
            bar,
            CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            },
            c,
        );
    }
    if r.dragged() {
        endless_drag(ui.ctx());
    }
    if r.changed() && x != v {
        Some(FieldEdit::Value(x, !r.dragged()))
    } else if r.drag_stopped() {
        Some(FieldEdit::End)
    } else {
        None
    }
}

/// Полоса над журналом: что показывать и «Очистить».
fn console_bar(ui: &mut Ui, filter: &mut LogFilter, log: &mut VecDeque<(Color32, String)>) {
    let lines = log.len();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_XS;
        for (f, name) in [
            (LogFilter::All, "Все"),
            (LogFilter::Warnings, "Предупреждения"),
            (LogFilter::Errors, "Ошибки"),
        ] {
            if ui
                .selectable_label(*filter == f, RichText::new(name).size(FONT_SMALL))
                .clicked()
            {
                *filter = f;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clear = ui
                .add_enabled(
                    lines > 0,
                    egui::Button::new(RichText::new("Очистить").size(FONT_SMALL)),
                )
                .clicked();
            if clear {
                log.clear();
            }
            ui.label(
                RichText::new(format!("строк: {lines}"))
                    .size(FONT_SMALL)
                    .color(MUTED),
            );
        });
    });
    ui.add_space(GAP_S);
}

/// Подходит ли строка журнала под фильтр (важность видна по цвету строки).
fn log_shown(filter: LogFilter, color: Color32) -> bool {
    use reyvec_app::for_editor::{GOLD, RED};
    match filter {
        LogFilter::All => true,
        LogFilter::Warnings => color == GOLD || color == RED,
        LogFilter::Errors => color == RED,
    }
}

fn console(ui: &mut Ui, log: &VecDeque<(Color32, String)>, filter: LogFilter) {
    let mut any = false;
    ui.spacing_mut().item_spacing.y = 2.0;
    for (color, line) in log.iter().filter(|(c, _)| log_shown(filter, *c)) {
        any = true;
        ui.label(RichText::new(line).monospace().color(*color));
    }
    if !any {
        let text = match filter {
            LogFilter::All => "Сообщений пока нет",
            LogFilter::Warnings => "Предупреждений нет",
            LogFilter::Errors => "Ошибок нет",
        };
        ui.label(RichText::new(text).color(MUTED));
    }
}

/// Профайлер: плитки в несколько колонок по ширине панели, без прокрутки.
fn profiler(ui: &mut Ui, info: &Info, frames: &VecDeque<f32>) {
    const BUDGET_MS: f64 = 4.0;
    const MIN_TILE: f32 = 150.0;
    let worst = frames.iter().copied().fold(0.0f32, f32::max);
    let avg = frames.iter().sum::<f32>() / frames.len().max(1) as f32;
    let items = info.scene.map_or(0, outline::count);
    type Tile<'a> = (&'a str, String, String, Option<f64>);
    let tiles: [Tile; 5] = [
        (
            "Кадров в секунду",
            format!("{:.0}", info.fps),
            format!("худший кадр {worst:.1} мс"),
            None,
        ),
        (
            "Кадр целиком",
            format!("{:.2} мс", info.frame_ms),
            format!("в среднем {avg:.1} мс"),
            None,
        ),
        (
            "Видеокарта на кадр",
            info.gpu_ms
                .map_or_else(|| "—".into(), |ms| format!("{ms:.2} мс")),
            format!("бюджет {BUDGET_MS:.0} мс (RTX 5080, 1080p)"),
            info.gpu_ms.map(|ms| ms / BUDGET_MS),
        ),
        ("Видеокарта", info.adapter.to_owned(), String::new(), None),
        (
            "Предметов в сцене",
            format!("{items}"),
            "со вложенными".into(),
            None,
        ),
    ];
    // Плитки и последней — график времени кадра; колонок столько, сколько влезает.
    let count = tiles.len() + 1;
    let width = ui.available_width();
    let cols = ((width + GAP_L) / (MIN_TILE + GAP_L))
        .floor()
        .clamp(1.0, count as f32) as usize;
    let tile_w = (width - GAP_L * (cols - 1) as f32) / cols as f32;
    let rows = count.div_ceil(cols);
    let tile_h =
        ((ui.available_height() - GAP_L * (rows - 1) as f32) / rows as f32).clamp(52.0, 72.0);
    let top = ui.cursor().min;
    for n in 0..count {
        let (r, c) = (n / cols, n % cols);
        let at = top + vec2(c as f32 * (tile_w + GAP_L), r as f32 * (tile_h + GAP_L));
        let rect = Rect::from_min_size(at, vec2(tile_w, tile_h));
        match tiles.get(n) {
            Some((title, big, small, part)) => metric_tile(ui, rect, title, big, small, *part),
            None => frame_graph(ui, rect, frames, BUDGET_MS as f32),
        }
    }
    ui.allocate_rect(
        Rect::from_min_size(top, vec2(width, rows as f32 * (tile_h + GAP_L))),
        Sense::hover(),
    );
}

/// Плитка профайлера: подпись, крупное число, пояснение и полоска бюджета.
fn metric_tile(ui: &Ui, rect: Rect, title: &str, big: &str, small: &str, part: Option<f64>) {
    let p = ui.painter();
    p.rect(
        rect,
        RADIUS_L,
        CARD,
        Stroke::new(LINE, BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(f32::from(PAD_CARD.left), GAP_L));
    let clip = p.with_clip_rect(rect.shrink(1.0));
    clip.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(FONT_SMALL),
        MUTED,
    );
    // Числа моноширинным шрифтом, название видеокарты обычным.
    let font = if big.starts_with(|c: char| c.is_ascii_digit() || c == '—') {
        FontId::monospace(FONT_HEADING)
    } else {
        FontId::proportional(FONT_TITLE)
    };
    clip.text(
        pos2(inner.left(), inner.top() + FONT_SMALL + GAP_S),
        Align2::LEFT_TOP,
        big,
        font,
        TEXT,
    );
    if let Some(part) = part {
        let bar = Rect::from_min_size(
            pos2(inner.left(), inner.bottom() - GAP_S),
            vec2(inner.width(), GAP_S),
        );
        clip.rect_filled(bar, 2, BORDER_STRONG);
        let fill = Rect::from_min_size(
            bar.min,
            vec2(bar.width() * part.clamp(0.0, 1.0) as f32, bar.height()),
        );
        clip.rect_filled(fill, 2, if part <= 1.0 { ACCENT } else { BAD });
    } else if !small.is_empty() {
        clip.text(
            pos2(inner.left(), inner.bottom()),
            Align2::LEFT_BOTTOM,
            small,
            FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    // Полный текст под мышью: длинное название видеокарты может не влезть.
    ui.interact(rect, ui.scope_id().with(title), Sense::hover())
        .on_hover_text(format!("{title}: {big}\n{small}"));
}

/// График времени последних кадров с линией бюджета.
fn frame_graph(ui: &Ui, rect: Rect, frames: &VecDeque<f32>, budget: f32) {
    let p = ui.painter();
    p.rect(
        rect,
        RADIUS_L,
        CARD,
        Stroke::new(LINE, BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(f32::from(PAD_CARD.left), GAP_L));
    p.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        "Время кадра",
        FontId::proportional(FONT_SMALL),
        MUTED,
    );
    let plot = Rect::from_min_max(
        pos2(inner.left(), inner.top() + FONT_SMALL + GAP_M),
        inner.max,
    );
    if frames.len() < 2 || plot.height() < GAP_L {
        return;
    }
    let top = frames.iter().copied().fold(budget * 2.0, f32::max);
    let y = |ms: f32| plot.bottom() - (ms / top).clamp(0.0, 1.0) * plot.height();
    let step = plot.width() / (FRAME_HISTORY - 1) as f32;
    let x0 = plot.right() - (frames.len() - 1) as f32 * step;
    let line: Vec<Pos2> = frames
        .iter()
        .enumerate()
        .map(|(i, &ms)| pos2(x0 + i as f32 * step, y(ms)))
        .collect();
    p.hline(plot.x_range(), y(budget), Stroke::new(LINE, BORDER_STRONG));
    p.text(
        inner.right_top(),
        Align2::RIGHT_TOP,
        format!("{budget:.0} мс"),
        FontId::proportional(FONT_SMALL),
        MUTED,
    );
    p.line(line, Stroke::new(1.5, ACCENT));
}

fn soon(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).heading().color(Color32::WHITE));
    ui.label(RichText::new(text).color(TEXT_DIM));
    ui.add_space(6.0);
    ui.label(
        RichText::new("Этот инструмент появится в следующих шагах редактора.")
            .small()
            .color(MUTED),
    );
}

/// Нижняя строка: короткие сведения слева и справа; лишнее выключается в меню «Вид».
fn status_bar(ui: &mut Ui, info: &Info, on: &[bool; STATUS_ITEMS.len()]) {
    let small = |text: String, color| RichText::new(text).small().color(color);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_XXL;
        if on[ST_SCENE] {
            let (dot, text) = match info.error {
                Some(_) => (BAD, format!("Ошибка в сцене {}", info.scene_name)),
                None => (GOOD, format!("Сцена {}", info.scene_name)),
            };
            ui.label(small(format!("● {text}"), dot));
            if info.dirty {
                ui.label(small("не сохранено · Ctrl+S".into(), ACCENT));
            }
        }
        if on[ST_GPU] {
            ui.label(small(info.adapter.to_owned(), MUTED));
        }
        if on[ST_COUNT]
            && let Some(file) = info.scene
        {
            ui.label(small(format!("Предметов: {}", outline::count(file)), MUTED));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if on[ST_HINT] {
                ui.label(small("F5 — играть или стоп".into(), MUTED));
            }
            if on[ST_FRAME] {
                let gpu = info
                    .gpu_ms
                    .map_or_else(String::new, |ms| format!(" · видеокарта {ms:.1} мс"));
                let text = format!("кадр {:.1} мс{gpu}", info.frame_ms);
                ui.label(
                    RichText::new(text)
                        .monospace()
                        .size(FONT_SMALL)
                        .color(MUTED),
                );
            }
            if on[ST_FPS] {
                let text = format!("{:.0} к/с", info.fps);
                ui.label(
                    RichText::new(text)
                        .monospace()
                        .size(FONT_SMALL)
                        .color(TEXT_DIM),
                );
            }
        });
    });
}

/// Логотип: треугольник с точкой света.
fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
    let p = |x: f32, y: f32| {
        pos2(
            rect.left() + x / 24.0 * rect.width(),
            rect.top() + y / 24.0 * rect.height(),
        )
    };
    ui.painter().add(egui::Shape::line(
        vec![p(4.0, 19.0), p(12.0, 4.0), p(20.0, 19.0)],
        Stroke::new(2.2, ACCENT),
    ));
    ui.painter().circle_filled(p(12.0, 14.0), 2.6, ACCENT);
}

/// Подпись на тёмной плашке поверх сцены.
fn chip(painter: &egui::Painter, at: Pos2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(FONT_CHIP), color);
    let rect = Rect::from_min_size(at, galley.size() + vec2(16.0, 8.0));
    painter.rect(
        rect,
        6,
        Color32::from_rgba_unmultiplied(21, 24, 30, 220),
        Stroke::new(1.0, BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(8.0, 4.0), galley, color);
}

/// Значки, нарисованные линиями (в шрифте их может не быть).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Icon {
    Play,
    Pause,
    Stop,
    Minimize,
    Maximize,
    Restore,
    Close,
    ChevronRight,
    ChevronDown,
}

fn paint_icon(painter: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    let s = Stroke::new(1.3, color);
    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-4.0, -5.0),
                    c + vec2(5.0, 0.0),
                    c + vec2(-4.0, 5.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_center_size(c + vec2(-2.5, 0.0), vec2(3.0, 10.0)),
                1,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(c + vec2(2.5, 0.0), vec2(3.0, 10.0)),
                1,
                color,
            );
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_center_size(c, vec2(9.0, 9.0)), 2, color);
        }
        Icon::Minimize => {
            painter.hline((c.x - 5.0)..=(c.x + 5.0), c.y, s);
        }
        Icon::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(10.0, 10.0)),
                1,
                s,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Restore => {
            painter.rect_stroke(
                Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0)),
                1,
                s,
                egui::StrokeKind::Inside,
            );
            painter.add(egui::Shape::line(
                vec![
                    c + vec2(-3.0, -2.5),
                    c + vec2(-3.0, -5.0),
                    c + vec2(5.0, -5.0),
                    c + vec2(5.0, 3.0),
                    c + vec2(2.5, 3.0),
                ],
                s,
            ));
        }
        Icon::Close => {
            painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
            painter.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
        }
        Icon::ChevronRight => {
            painter.add(egui::Shape::line(
                vec![
                    c + vec2(-2.0, -4.0),
                    c + vec2(2.0, 0.0),
                    c + vec2(-2.0, 4.0),
                ],
                s,
            ));
        }
        Icon::ChevronDown => {
            painter.add(egui::Shape::line(
                vec![
                    c + vec2(-4.0, -2.0),
                    c + vec2(0.0, 2.0),
                    c + vec2(4.0, -2.0),
                ],
                s,
            ));
        }
    }
}

/// Кнопка со значком и подписью; `primary` — залитая цветом акцента.
fn icon_button(ui: &mut Ui, icon: Icon, text: &str, primary: bool) -> Response {
    let font = FontId::proportional(FONT_BODY);
    let (fg, fill) = if primary {
        (ON_ACCENT, ACCENT)
    } else {
        (TEXT, RAISED)
    };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = vec2(galley.size().x + 40.0, BUTTON_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    let fill = if response.hovered() {
        if primary {
            Color32::from_rgb(255, 194, 122)
        } else {
            HOVER
        }
    } else {
        fill
    };
    let stroke = if primary {
        Stroke::NONE
    } else {
        Stroke::new(LINE, BORDER_STRONG)
    };
    ui.painter()
        .rect(rect, 8, fill, stroke, egui::StrokeKind::Inside);
    paint_icon(
        ui.painter(),
        pos2(rect.left() + 17.0, rect.center().y),
        icon,
        fg,
    );
    ui.painter().galley(
        pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    response
}

/// Край окна под точкой `p`: углы важнее сторон.
pub(crate) fn edge_at(screen: Rect, p: Pos2, edge: f32) -> Option<ResizeDirection> {
    if !screen.expand(1.0).contains(p) {
        return None;
    }
    let left = p.x - screen.left() < edge;
    let right = screen.right() - p.x < edge;
    let top = p.y - screen.top() < edge;
    let bottom = screen.bottom() - p.y < edge;
    use ResizeDirection as D;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::West,
        (_, true, ..) => D::East,
        (_, _, true, _) => D::North,
        (_, _, _, true) => D::South,
        _ => return None,
    })
}

fn resize_cursor(dir: ResizeDirection) -> CursorIcon {
    use ResizeDirection as D;
    match dir {
        D::East | D::West => CursorIcon::ResizeHorizontal,
        D::North | D::South => CursorIcon::ResizeVertical,
        D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
    }
}

/// Карточка «Ручки модели» (М.6).
#[derive(Default)]
struct ParamsUi {
    /// Идёт обучение ручки.
    teach: Option<Teach>,
    /// Что вышло у «Запомнить» или «Научить» (текст, это ошибка).
    note: Option<(String, bool)>,
    /// Имя ручки в поле правки (номер ручки, текст), пока поле не отпустили.
    naming: Option<(usize, String)>,
}

/// Обучение ручки: модель, ручка, текст до обучения и значение ручки.
struct Teach {
    model: String,
    name: String,
    before: String,
    target: f32,
}

/// Окно контура в инспекторе (М.5): что тянут и куда смотрит.
#[derive(Default)]
struct ContourUi {
    drag: Option<ContourDrag>,
    /// Точка, для которой открыто меню.
    menu: Option<contour::Grip>,
    /// Как контур лежал в окне в последнем кадре.
    view: Option<ContourView>,
    /// Над чем нажали кнопку (тянуть начинают чуть позже, курсор уже ушёл).
    pressed: Option<contour::Grip>,
}

/// Точку контура тянут: всё считается от контура и вида в начале.
struct ContourDrag {
    grip: contour::Grip,
    contours: Vec<contour::Contour>,
    start: [f64; 2],
    view: ContourView,
    moved: Vec2,
}

/// Как контур лежит в окне: середина и точек экрана на метр.
#[derive(Clone, Copy)]
struct ContourView {
    rect: Rect,
    center: [f64; 2],
    k: f64,
}

/// Что сделали с контуром за кадр.
#[derive(Debug, PartialEq)]
enum ContourEdit {
    /// Новый контур (`false` — точку ещё тянут).
    Path(String, bool),
    /// Отпустили точку.
    End,
}

/// Что делают ручки выбранной детали на подставке.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GizmoMode {
    /// Стрелки X, Y, Z двигают деталь.
    #[default]
    Move,
    /// Кольца поворачивают деталь вокруг осей её родителя.
    Turn,
    /// Ручки меняют размер: у коробки — по каждой её оси, квадрат — всю деталь.
    Size,
}

/// Ручка детали.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handle {
    /// Стрелка вдоль оси родителя.
    Move(usize),
    /// Кольцо вокруг оси родителя.
    Turn(usize),
    /// Растянуть деталь по её оси.
    Size(usize),
    /// Масштаб всей детали.
    Scale,
}

/// Числа детали в начале правки ручкой.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GizmoStart {
    at: [f64; 3],
    turn: [f64; 3],
    scale: f64,
}

/// Ручки выбранной детали на экране в этом кадре.
struct Gizmo {
    path: Vec<usize>,
    start: GizmoStart,
    /// Середина детали на экране.
    origin: Pos2,
    handles: Vec<GizmoHandle>,
    /// Ручка под мышью.
    hot: Option<Handle>,
}

struct GizmoHandle {
    handle: Handle,
    /// Куда тянуть на экране (у колец — знак поворота в `x`).
    dir: Vec2,
    /// Точек экрана на единицу числа вдоль `dir`.
    px_per_unit: f32,
}

/// Деталь тянут за ручку: всё считается от текста и чисел в начале, чтобы запись в
/// файл с задержкой не теряла движение.
struct GizmoDrag {
    handle: Handle,
    path: Vec<usize>,
    text: String,
    start: GizmoStart,
    dir: Vec2,
    px_per_unit: f32,
    origin: Pos2,
    /// Где нажали.
    pointer: Pos2,
    /// Сколько протянули с нажатия.
    moved: Vec2,
}

/// Действие над деталью модели из меню дерева или с клавиатуры./// Действие над деталью модели из меню дерева или с клавиатуры.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PartCmd {
    Focus,
    /// Ctrl+C, Ctrl+X, Ctrl+V (Р.13): как у предметов сцены 2D.
    Copy,
    Cut,
    Paste,
    Duplicate,
    Up,
    Down,
    Wrap(shape_edit::Wrap),
    Unwrap,
    Split,
    Remove,
}

/// Что сделали в дереве модели за кадр.
#[derive(Default)]
struct TreeOut {
    pick: Option<Vec<usize>>,
    toggle: Option<Vec<usize>>,
    cmd: Option<PartCmd>,
    hide: Option<(Vec<usize>, bool)>,
    lock: Option<Vec<usize>>,
}

/// Дерево частей модели (М.3): что нужно строкам.
struct ShapeTree<'a> {
    text: &'a str,
    root: &'a shape_edit::Part,
    selected: &'a [usize],
    closed: &'a HashSet<Vec<usize>>,
    hidden: &'a [Vec<usize>],
    locked: &'a HashSet<Vec<usize>>,
    materials: &'a [String],
    out: &'a mut TreeOut,
}

/// Новые три числа и отпустили ли их.
type Vec3Edit = Option<([f64; 3], bool)>;

/// Имя файла словами.
fn pf_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::world::level::*;
    use super::*;

    static NO_HIDDEN: std::sync::LazyLock<HashSet<Vec<usize>>> =
        std::sync::LazyLock::new(HashSet::new);

    fn info<'a>(scene: Option<&'a SceneFile>, play: PlayState) -> Info<'a> {
        Info {
            play,
            maximized: false,
            frameless: true,
            fps: 144.0,
            frame_ms: 6.9,
            gpu_ms: Some(1.2),
            adapter: "Тестовая видеокарта",
            level_conflict: None,
            scene,
            scene_name: "first-room.ron",
            error: None,
            view: Some(View {
                center: [0.0, 0.0],
                zoom: 1.0,
                size: [1600.0, 900.0],
            }),
            dirty: false,
            unsaved: &[],
            can_undo: false,
            can_redo: false,
            can_save: true,
            hidden: &NO_HIDDEN,
            can_paste: false,
            scenes: &[],
            level: None,
            can_restore: false,
            scene_path: None,
            ejected: false,
            time_scale: 1.0,
            simulating: false,
            shape: None,
            shape_in_assets: false,
            controls: None,
            debug: None,
        }
    }

    fn frame(ctx: &egui::Context, ui_state: &mut EditorUi, info: &Info, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ui_state.draw(ui, info));
        out.textures_delta.clear();
    }

    fn new_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        apply(&ctx);
        ctx
    }

    /// Роман (2026-12-01): свёрнутое окно редактора падало — у крошечного окна вкладкам
    /// пространств негде встать (`clamp` с минимумом больше максимума).
    #[test]
    fn tiny_window_does_not_panic() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        for size in [vec2(1600.0, 900.0), vec2(200.0, 120.0), vec2(1.0, 1.0)] {
            for ws in 0..WORKSPACES.len() {
                ui.workspace = ws;
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                };
                let i = info(None, PlayState::Edit);
                let mut out = ctx.run_ui(input, |u| ui.draw(u, &i));
                out.textures_delta.clear();
            }
        }
    }

    /// Все пространства раскладываются без окна, сцена остаётся посередине.
    #[test]
    fn every_workspace_lays_out() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));

        for (ws, space) in WORKSPACES.iter().enumerate() {
            ui.workspace = ws;
            for play in [PlayState::Edit, PlayState::Playing, PlayState::Paused] {
                frame(&ctx, &mut ui, &info(Some(&file), play), Vec::new());
                frame(&ctx, &mut ui, &info(None, play), Vec::new());
            }
            if space.name == ASSETS_WORKSPACE
                || space.name == STORY_WORKSPACE
                || space.name == DATA_WORKSPACE
            {
                // Во «Ассетах» без открытого ассета — проводник вместо сцены, в «Сюжете» —
                // заметки сюжета (Сю.2).
                assert!(ui.viewport().is_none() && ui.scene_hidden());
                continue;
            }
            assert!(!ui.scene_hidden());
            let view = ui.viewport().expect("есть место для сцены");
            assert!(view.width() > 600.0 && view.height() > 300.0, "{view:?}");
            assert!(view.top() >= TITLE_HEIGHT);
        }
        assert!(ui.take_actions().is_empty(), "без нажатий нет действий");
    }

    #[test]
    fn selection_shows_node_and_survives_reload() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let hero = file.nodes.iter().position(|n| n.player.is_some()).unwrap();
        ui.selected = Some(vec![hero]);
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        ui.scene_changed(Some(&file));
        assert_eq!(ui.selected, Some(vec![hero]));
        let empty = SceneFile::parse("(format: \"reyvec-scene\", version: 1)").unwrap();
        ui.scene_changed(Some(&empty));
        assert_eq!(ui.selected, None, "пропавший предмет больше не выбран");
    }

    #[test]
    fn f5_plays_and_stops() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let f5 = || egui::Event::Key {
            key: egui::Key::F5,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut ui, &info(None, PlayState::Edit), vec![f5()]);
        assert_eq!(ui.take_actions(), vec![Action::Play]);
        frame(&ctx, &mut ui, &info(None, PlayState::Playing), vec![f5()]);
        assert_eq!(ui.take_actions(), vec![Action::Stop]);
    }

    #[test]
    fn shape_view_closes_on_esc_and_shows_error() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        shape_info.shape = Some(ShapeInfo {
            name: "склад/стеллаж",
            spin: true,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: Some("нет такого файла"),
            text: "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [Sphere(radius: 0.3), Box(size: (0.2, 0.2, 0.2))]))",
            preview: &NO_PREVIEW,
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        assert!(ui.take_actions().is_empty(), "без нажатий нет действий");
        assert!(ui.viewport().is_some(), "окно сцены занято подставкой");
        let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![esc.clone()]);
        assert_eq!(ui.take_actions(), vec![Action::CloseShape]);
        // Уровень 3D «Мира» Esc не закрывает: вместо него открывают другой (Р.12).
        if let Some(s) = shape_info.shape.as_mut() {
            s.scene = true;
        }
        frame(&ctx, &mut ui, &shape_info, vec![esc]);
        assert!(ui.take_actions().is_empty());
        // «Играть» из «Ассетов» с открытой моделью — переход в «Мир».
        ui.open_workspace(ASSETS_WORKSPACE);
        assert!(ui.in_assets());
        let f5 = key(egui::Key::F5, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![f5]);
        assert_eq!(ui.take_actions(), vec![Action::Play]);
        assert!(!ui.in_assets());
    }

    /// Все подписи кадра (accesskit): по ним видно, что показала панель.
    fn labels(ctx: &egui::Context, ui_state: &mut EditorUi, info: &Info) -> Vec<String> {
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ui_state.draw(ui, info));
        out.textures_delta.clear();
        let update = out
            .platform_output
            .accesskit_update
            .expect("accesskit включён");
        update
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label().or(n.value()).map(str::to_owned))
            .collect()
    }

    /// Роман (2026-12-01): с открытым 3D-уровнем «Интерфейс» показывал уровень и писал
    /// «Проект не открыт», а «Логика» — материалы и лампы «Мира».
    #[test]
    fn ui_and_logic_workspaces_with_3d_level() {
        let ctx = new_ctx();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        let mut level = info(None, PlayState::Edit);
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: "(format: \"reyvec-space\", version: 1, materials: [(name: \"пол\")], objects: [\
                   (name: \"пол\", shape: Box(size: (4, 0.1, 4))),\
                   (name: \"дверь 1\", shape: Box(size: (1, 2, 0.1)), door: (by: Slide))])",
            preview: &NO_PREVIEW,
            cost: None,
            scene: true,
            root: &root,
        });
        ui.open_workspace(UI_WORKSPACE);
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        assert!(ui.in_ui_screens());
        assert!(
            !seen.iter().any(|l| l == "Проект не открыт"),
            "экраны интерфейса знают проект: {seen:?}"
        );
        assert!(
            !seen.iter().any(|l| l.contains("Вокруг")),
            "в окне нет панели 3D-уровня: {seen:?}"
        );
        ui.open_workspace(LOGIC_WORKSPACE);
        let seen = labels(&ctx, &mut ui, &level);
        assert!(
            seen.iter().any(|l| l.starts_with("Это 3D-уровень")),
            "{seen:?}"
        );
        assert!(seen.iter().any(|l| l == "дверь 1 · дверь"), "{seen:?}");
        assert!(!seen.iter().any(|l| l == "Материалы"), "{seen:?}");
        assert!(ui.take_actions().is_empty());
    }

    /// Переход «Мир» → «Ассеты» с открытым уровнем 3D: в кадр переключения уровень ещё
    /// не убран (модели меняются местами после кадра), и окно уровня мелькало.
    #[test]
    fn switch_to_assets_does_not_flash_level() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: "(format: \"reyvec-shape\", version: 1, shape: Sphere(radius: 0.3))",
            preview: &NO_PREVIEW,
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
        });
        ui.open_workspace("Мир");
        frame(&ctx, &mut ui, &level, Vec::new());
        assert!(ui.viewport().is_some(), "в «Мире» уровень на месте");
        ui.open_workspace(ASSETS_WORKSPACE);
        frame(&ctx, &mut ui, &level, Vec::new());
        assert!(
            ui.viewport().is_none() && ui.scene_hidden(),
            "уровень мелькнул"
        );
        // Следующий кадр: уровень отложен, во «Ассетах» проводник.
        let mut files = info(None, PlayState::Edit);
        files.shape_in_assets = true;
        frame(&ctx, &mut ui, &files, Vec::new());
        assert!(ui.viewport().is_none() && ui.scene_hidden());
    }

    /// Ctrl+Z и Delete в «Сюжете» не уходят в сцену, которой там не видно.
    #[test]
    fn story_keys_do_not_touch_scene() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        ui.open_workspace(STORY_WORKSPACE);
        let z = key(egui::Key::Z, egui::Modifiers::COMMAND);
        let del = key(egui::Key::Delete, egui::Modifiers::NONE);
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            vec![z, del],
        );
        assert!(ui.take_actions().is_empty());
        ui.open_workspace("Мир");
        let z = key(egui::Key::Z, egui::Modifiers::COMMAND);
        frame(&ctx, &mut ui, &info(Some(&file), PlayState::Edit), vec![z]);
        assert_eq!(ui.take_actions(), vec![Action::Undo]);
    }

    #[test]
    fn shape_view_wheel_keys_and_part_commands() {
        let text = "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [Sphere(radius: 0.3), Box(size: (0.2, 0.2, 0.2))]))";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        shape_info.shape = Some(ShapeInfo {
            name: "шар",
            spin: true,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let vp = ui.viewport().expect("окно подставки");
        let at = vp.center();
        // Колесо над подставкой приближает камеру (раньше его забирал интерфейс).
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut ui, &shape_info, pointer(at, None));
        ui.take_actions();
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![egui::Event::PointerMoved(at), wheel],
        );
        assert!(
            ui.take_actions()
                .contains(&Action::ShapeCamera(ShapeCam::Zoom(1.0)))
        );
        // F — выбранная деталь крупно; Ctrl+D — копия рядом, она и выбрана.
        ui.shape_selected = vec![1];
        let f = key(egui::Key::F, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![f]);
        assert!(
            ui.take_actions()
                .contains(&Action::ShapeCamera(ShapeCam::Focus(vec![1])))
        );
        ui.shape_command(text, PartCmd::Duplicate);
        assert_eq!(ui.shape_selected, vec![2]);
        let Some(Action::ShapeText { text: t, commit }) = ui.take_actions().pop() else {
            panic!("нет правки");
        };
        assert!(commit && t.matches("Box(").count() == 2, "{t}");
        ui.shape_selected = vec![1];
        ui.shape_command(text, PartCmd::Up);
        assert_eq!(ui.shape_selected, vec![0]);
        ui.take_actions();
        ui.shape_selected = vec![0];
        ui.shape_command(text, PartCmd::Up);
        assert!(ui.take_actions().is_empty(), "первую выше не поднять");
    }

    #[test]
    fn right_button_with_wasd_flies_the_camera_without_switching_handles() {
        let text = "(format: \"reyvec-shape\", version: 1, shape: Sphere(radius: 0.3))";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        shape_info.shape = Some(ShapeInfo {
            name: "шар",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let at = ui.viewport().expect("окно подставки").center();
        let right = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![egui::Event::PointerMoved(at), right(true)],
        );
        ui.take_actions();
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![key(egui::Key::E, egui::Modifiers::NONE)],
        );
        let acts = ui.take_actions();
        assert_eq!(
            ui.gizmo_mode,
            GizmoMode::Move,
            "E с правой кнопкой — не ручки"
        );
        assert!(
            acts.iter()
                .any(|a| matches!(a, Action::ShapeCamera(ShapeCam::Fly(d, _)) if d[1] > 0.0)),
            "{acts:?}"
        );
        // Без правой кнопки E — снова «повернуть».
        frame(&ctx, &mut ui, &shape_info, vec![right(false)]);
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![key(egui::Key::E, egui::Modifiers::NONE)],
        );
        assert_eq!(ui.gizmo_mode, GizmoMode::Turn);
    }

    #[test]
    fn click_on_the_stand_selects_a_part_and_right_click_opens_its_menu() {
        let text = "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [Sphere(radius: 0.3), Move(at: (30.0, 0.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)))]))";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        let mut camera =
            reyvec_sdf::Camera3D::looking_at(glam::Vec3::new(0.0, 0.0, 3.0), glam::Vec3::ZERO);
        camera.far = 100.0;
        shape_info.shape = Some(ShapeInfo {
            name: "шар",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        // Середина экрана — шар (камера смотрит на него).
        let mid = ui.viewport().unwrap().center();
        assert!(ui.viewport().unwrap().contains(mid));
        ui.shape_selected = vec![1];
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert_eq!(ui.shape_selected, vec![0]);
        // Щелчок мимо модели — выбрана вся модель.
        let empty = ui.viewport().unwrap().left_bottom() + vec2(20.0, -20.0);
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(false)));
        assert!(ui.shape_selected.is_empty());
        // Закреплённый шар щелчком не выбирается.
        ui.shape_locked.insert(vec![0]);
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert!(ui.shape_selected.is_empty());
        ui.shape_locked.clear();
        // Правый щелчок по шару — выбран и для него меню.
        let right = |pressed| egui::Event::PointerButton {
            pos: mid,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![egui::Event::PointerMoved(mid), right(true)],
        );
        frame(&ctx, &mut ui, &shape_info, vec![right(false)]);
        assert_eq!(ui.shape_menu, Some(vec![0]));
        assert_eq!(ui.shape_selected, vec![0]);
        ui.shape_menu = None;
        ui.take_actions();
        // Стрелка X: тянем вправо — шар уезжает по X (обёрнут в сдвиг), отпустили — конец
        // правки.
        let screen = ui.viewport().expect("окно подставки");
        let p = camera
            .project(
                glam::Vec3::new(0.12, 0.0, 0.0),
                screen.width() / screen.height(),
            )
            .unwrap();
        let on_arrow = pos2(
            screen.left() + (p.x * 0.5 + 0.5) * screen.width(),
            screen.top() + (0.5 - p.y * 0.5) * screen.height(),
        );
        frame(&ctx, &mut ui, &shape_info, pointer(on_arrow, None));
        frame(&ctx, &mut ui, &shape_info, pointer(on_arrow, Some(true)));
        for k in 1..=4 {
            let to = on_arrow + vec2(15.0 * k as f32, 0.0);
            frame(&ctx, &mut ui, &shape_info, pointer(to, None));
        }
        let actions = ui.take_actions();
        let Some(Action::ShapeText {
            text: moved,
            commit,
        }) = actions
            .iter()
            .rev()
            .find(|a| matches!(a, Action::ShapeText { .. }))
            .cloned()
        else {
            panic!("стрелка не тянется: {actions:?}");
        };
        assert!(!commit);
        let x: f64 = moved
            .split("Move(at: (")
            .nth(1)
            .and_then(|r| r.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or_else(|| panic!("{moved}"));
        assert!(x > 0.05, "{x}");
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            pointer(on_arrow + vec2(60.0, 0.0), Some(false)),
        );
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        assert!(ui.take_actions().contains(&Action::EndEdit));
    }

    #[test]
    fn brush_on_clay_dabs_and_click_beside_selects() {
        let ball = reyvec_sdf::shape3d::Shape3::Sphere { radius: 0.3 };
        let brick = reyvec_sdf::brick3d::Brick::from_shape(&ball, 32).unwrap();
        super::super::clay_edit::put("тест/шар.clay", brick);
        let text = "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [Clay(file: \"тест/шар.clay\"), Move(at: (30.0, 0.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)))]))";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        let mut camera =
            reyvec_sdf::Camera3D::looking_at(glam::Vec3::new(0.0, 0.0, 3.0), glam::Vec3::ZERO);
        camera.far = 100.0;
        shape_info.shape = Some(ShapeInfo {
            name: "шар",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let mid = ui.viewport().unwrap().center();
        // Щелчок по глине выбирает её, пока она не выбрана.
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert_eq!(ui.shape_selected, vec![0]);
        ui.take_actions();
        // Глина выбрана: левая кнопка лепит, по мазку на каждый заметный сдвиг мыши.
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        for k in 1..=4 {
            frame(
                &ctx,
                &mut ui,
                &shape_info,
                pointer(mid + vec2(8.0 * k as f32, 0.0), None),
            );
        }
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            pointer(mid + vec2(40.0, 0.0), Some(false)),
        );
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let actions = ui.take_actions();
        let dabs: Vec<_> = actions
            .iter()
            .filter_map(|a| match a {
                Action::ClayDab(d) => Some(d.clone()),
                _ => None,
            })
            .collect();
        assert!(dabs.len() >= 2, "{actions:?}");
        assert!(dabs.iter().all(|d| d.file == "тест/шар.clay"));
        // Мазок — на поверхности шара, ближней к камере.
        assert!((dabs[0].at.length() - 0.3).abs() < 0.03, "{:?}", dabs[0].at);
        assert!(dabs[0].at.z > 0.2);
        assert_eq!(actions.last(), Some(&Action::ClayEnd));
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, Action::ShapeText { .. }))
        );
        assert_eq!(ui.shape_selected, vec![0]);
        // Ctrl — наоборот: вдавить.
        let ctrl = egui::Modifiers::COMMAND;
        let press = |pressed| egui::Event::PointerButton {
            pos: mid,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: ctrl,
        };
        let ev = vec![
            egui::Event::ModifiersChanged(ctrl),
            egui::Event::PointerMoved(mid),
            press(true),
        ];
        frame(&ctx, &mut ui, &shape_info, ev);
        frame(&ctx, &mut ui, &shape_info, vec![press(false)]);
        let none = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![none]);
        let pushed = ui
            .take_actions()
            .into_iter()
            .any(|a| matches!(a, Action::ClayDab(d) if d.kind == reyvec_sdf::clay::Brush::Push));
        assert!(pushed);
        // Мимо глины левая выбирает как обычно (здесь — всю модель).
        let empty = ui.viewport().unwrap().left_bottom() + vec2(20.0, -20.0);
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(false)));
        assert!(ui.shape_selected.is_empty());
    }

    #[test]
    fn turn_and_size_handles_edit_the_part() {
        // Поворот вокруг оси родителя складывается с прежним поворотом.
        let near = |a: [f64; 3], b: [f64; 3]| {
            let (ra, rb) = (
                reyvec_sdf::shape3d::rotation(a.map(|v| v as f32)),
                reyvec_sdf::shape3d::rotation(b.map(|v| v as f32)),
            );
            ra.abs_diff_eq(rb, 1e-4)
        };
        assert_eq!(turned([0.0; 3], 1, 90.0), [0.0, 90.0, 0.0]);
        let t = turned([30.0, 0.0, 0.0], 2, 45.0);
        let want = glam::Mat3::from_rotation_z(45f32.to_radians())
            * glam::Mat3::from_rotation_x(30f32.to_radians());
        assert!(
            reyvec_sdf::shape3d::rotation(t.map(|v| v as f32)).abs_diff_eq(want, 1e-4),
            "{t:?}"
        );
        assert!(near(turned(t, 2, -45.0), [30.0, 0.0, 0.0]));

        let text = "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [\n    \
                    Box(size: (0.4, 0.2, 0.2)),\n]))\n";
        let root = shape_edit::parse(text).unwrap();
        let part = root.at(&[0]).unwrap().clone();
        let start = GizmoStart {
            at: [0.0; 3],
            turn: [0.0; 3],
            scale: 1.0,
        };
        let drag = |handle, dir: Vec2, moved: Vec2| GizmoDrag {
            handle,
            path: vec![0],
            text: text.to_owned(),
            start,
            dir,
            px_per_unit: 100.0,
            origin: pos2(100.0, 100.0),
            pointer: pos2(150.0, 100.0),
            moved,
        };
        // Ручка размера по X: протянули на 5 % её длины — коробка на 5 % шире.
        let t = drag(Handle::Size(0), vec2(1.0, 0.0), vec2(5.0, 0.0))
            .edit(&part, false)
            .unwrap();
        assert!(t.contains("Box(size: (0.42, 0.2, 0.2))"), "{t}");
        // Кольцо Y: курсор ушёл с «трёх часов» на «двенадцать» — плюс 90° (ось к нам).
        let t = drag(Handle::Turn(1), vec2(1.0, 0.0), vec2(-50.0, -50.0))
            .edit(&part, true)
            .unwrap();
        assert!(t.contains("Move(turn: (0.0, 90.0, 0.0), shape: Box"), "{t}");
        // Квадрат: тянем вправо-вверх — деталь крупнее.
        let t = drag(
            Handle::Scale,
            vec2(1.0, -1.0).normalized(),
            vec2(60.0, -60.0),
        )
        .edit(&part, true)
        .unwrap();
        assert!(t.contains("Move(scale: 2.05, shape: Box"), "{t}");
    }

    #[test]
    fn contour_points_are_dragged_and_added_with_the_mouse() {
        let ctx = egui::Context::default();
        let mut st = ContourUi::default();
        let mut time = 0.0;
        let mut run = |st: &mut ContourUi, path: &str, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 500.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = None;
            let mut full = ctx.run_ui(input, |ui| out = contour_card(ui, st, path, true));
            full.textures_delta.clear();
            out
        };
        let path = "M 0 0 L 0.4 0 L 0.2 0.5 L 0 0.5 Z";
        assert_eq!(run(&mut st, path, Vec::new()), None);
        let view = st.view.expect("окно контура");
        // Тянем правую нижнюю точку вправо на 10 см.
        let from = view.to_screen([0.4, 0.0]);
        let to = view.to_screen([0.5, 0.0]);
        run(&mut st, path, pointer(from, None));
        run(&mut st, path, pointer(from, Some(true)));
        let mut last = None;
        for k in 1..=4 {
            let at = from + (to - from) * (k as f32 / 4.0);
            if let Some(e) = run(&mut st, path, pointer(at, None)) {
                last = Some(e);
            }
        }
        let Some(ContourEdit::Path(moved, false)) = last else {
            panic!("точка не тянется: {last:?}");
        };
        let c = contour::parse(&moved).unwrap();
        assert!((c[0].nodes[1].p[0] - 0.5).abs() < 0.01, "{moved}");
        assert_eq!(
            run(&mut st, path, pointer(to, Some(false))),
            Some(ContourEdit::End)
        );
        assert_eq!(run(&mut st, path, Vec::new()), None);
        // Точку выточки левее оси не утащить.
        let left = view.to_screen([-0.3, 0.0]);
        run(&mut st, path, pointer(from, Some(true)));
        let mut last = None;
        for k in 1..=4 {
            let at = from + (left - from) * (k as f32 / 4.0);
            if let Some(e) = run(&mut st, path, pointer(at, None)) {
                last = Some(e);
            }
        }
        run(&mut st, path, pointer(left, Some(false)));
        run(&mut st, path, Vec::new());
        let Some(ContourEdit::Path(moved, _)) = last else {
            panic!("{last:?}");
        };
        assert_eq!(contour::parse(&moved).unwrap()[0].nodes[1].p[0], 0.0);
        // Двойной щелчок по низу — новая точка.
        let mid = view.to_screen([0.2, 0.0]);
        let mut added = None;
        for pressed in [true, false, true, false] {
            if let Some(e) = run(&mut st, path, pointer(mid, Some(pressed))) {
                added = Some(e);
            }
        }
        let Some(ContourEdit::Path(added, true)) = added else {
            panic!("точка не добавилась: {added:?}");
        };
        assert_eq!(contour::parse(&added).unwrap()[0].nodes.len(), 5, "{added}");
    }

    #[test]
    fn copy_params_are_written_into_use() {
        use std::collections::BTreeMap;
        let text = r#"(format: "reyvec-space", version: 1, materials: [(name: "лента", color: (0.1, 0.1, 0.1))],
    objects: [
        (name: "конвейер", material: "лента", at: (1.0, 0.0, 0.0), shape: Use(model: "завод/конвейер")),
    ])"#;
        let root = shape_edit::parse(text).unwrap();
        let part = root.at(&[0]).unwrap();
        assert_eq!(part.kind, "Use");
        let values = BTreeMap::from([("длина".to_string(), 2.4f32)]);
        let t = write_use_params(text, part, &values).unwrap();
        assert!(
            t.contains(r#"Use(model: "завод/конвейер", params: {"длина": 2.4})"#),
            "{t}"
        );
        let file: reyvec_space::space_file::SpaceFile = ron::from_str(&t).unwrap();
        let reyvec_sdf::Shape3::Use { params, .. } = &file.objects[0].shape else {
            panic!()
        };
        assert_eq!(params.get("длина"), Some(&2.4));
        let root = shape_edit::parse(&t).unwrap();
        let back = write_use_params(&t, root.at(&[0]).unwrap(), &BTreeMap::new()).unwrap();
        assert!(back.contains(r#"Use(model: "завод/конвейер")"#), "{back}");
    }

    #[test]
    fn scene_objects_copy_cut_and_paste() {
        // Р.13: в уровне 3D Ctrl+C, Ctrl+X, Ctrl+V работают с предметами, как в 2D.
        let text = r##"(format: "reyvec-space", version: 1,
    materials: [(name: "серый", color: "#808080")],
    objects: [
        (name: "ящик", material: "серый", shape: Box(size: (0.2, 0.2, 0.2))),
        (name: "шар", material: "серый", at: (1.0, 0.0, 0.0), shape: Sphere(radius: 0.2)),
    ],
)"##;
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        shape_info.shape = Some(ShapeInfo {
            name: "сцена",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        ui.take_actions();
        ui.shape_selected = vec![0];
        frame(&ctx, &mut ui, &shape_info, vec![egui::Event::Copy]);
        assert!(ui.take_actions().is_empty(), "копия файл не меняет");
        assert!(ui.shape_clipboard.is_some(), "скопировано");
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![egui::Event::Paste(String::new())],
        );
        let pasted = match ui.take_actions().as_slice() {
            [Action::ShapeText { text, commit: true }] => text.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(pasted.matches("\"ящик\"").count(), 2, "{pasted}");
        assert_eq!(ui.shape_selected, vec![1]);
        let file: reyvec_space::space_file::SpaceFile = ron::from_str(&pasted).unwrap();
        assert_eq!(file.objects.len(), 3);
        // Вырезать — копия в буфере, предмета в файле нет.
        ui.shape_selected = vec![1];
        frame(&ctx, &mut ui, &shape_info, vec![egui::Event::Cut]);
        let cut = match ui.take_actions().as_slice() {
            [Action::ShapeText { text, .. }] => text.clone(),
            other => panic!("{other:?}"),
        };
        assert!(!cut.contains("\"шар\""));
        assert!(
            ui.shape_clipboard
                .as_deref()
                .is_some_and(|c| c.contains("\"шар\""))
        );
    }

    #[test]
    fn level_3d_play_flies_and_does_not_edit() {
        // Р.14: в просмотре уровня 3D левая кнопка оглядывается, W летит, ничего не
        // выбирается и не правится; Esc — назад к правке.
        let text = r##"(format: "reyvec-space", version: 1,
    materials: [(name: "серый", color: "#808080")],
    objects: [(name: "ящик", material: "серый", shape: Box(size: (0.4, 0.4, 0.4)))],
)"##;
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Playing);
        shape_info.shape = Some(ShapeInfo {
            name: "сцена",
            spin: false,
            free: true,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        ui.take_actions();
        let at = ui.viewport().expect("окно сцены").center();
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(true)));
        for k in 1..=4 {
            frame(
                &ctx,
                &mut ui,
                &shape_info,
                pointer(at + vec2(8.0 * k as f32, 0.0), None),
            );
        }
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            pointer(at + vec2(32.0, 0.0), Some(false)),
        );
        let acts = ui.take_actions();
        assert!(
            acts.iter()
                .any(|a| matches!(a, Action::ShapeCamera(ShapeCam::Orbit(_)))),
            "{acts:?}"
        );
        assert!(
            !acts.iter().any(|a| matches!(a, Action::ShapeText { .. })),
            "{acts:?}"
        );
        assert!(ui.shape_selected.is_empty(), "в игре не выбирают");
        let esc = key(egui::Key::Escape, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![esc]);
        assert_eq!(ui.take_actions(), vec![Action::Stop]);
    }

    #[test]
    fn scene_lamps_are_picked_dragged_and_deleted() {
        let cam = reyvec_sdf::Camera3D::default();
        let (o, d) = cam.ray([0.0, 0.0], 1.0);
        let lamp = o + d * 3.0;
        let text = format!(
            r##"(format: "reyvec-space", version: 1,
    materials: [(name: "серый", color: "#808080")],
    lamps: [(at: ({}, {}, {}), color: "#ffffff", power: 4.0, range: 6.0)],
    objects: [(name: "ящик", material: "серый", at: (40.0, 0.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)))],
)"##,
            lamp.x, lamp.y, lamp.z
        );
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut shape_info = info(None, PlayState::Edit);
        shape_info.shape = Some(ShapeInfo {
            name: "сцена",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            in_view: true,
            passes: &[],
            camera: cam,
            shift: [0.0; 3],
            error: None,
            text: &text,
            preview: &NO_PREVIEW,
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
        });
        // Раскладка окна устанавливается за пару кадров.
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let at = ui.viewport().expect("окно сцены").center();
        // Щелчок по кружку лампы выбирает её.
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(false)));
        assert_eq!(ui.space.lamp, Some(0));
        assert!(ui.shape_selected.is_empty());
        ui.take_actions();
        // У выбранной лампы своя карточка в инспекторе: окно сцены могло сдвинуться.
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let at = ui.viewport().expect("окно сцены").center();
        // Протяжка вправо двигает лампу по полу: высота та же, x больше.
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(true)));
        for k in 1..=6 {
            let p = at + vec2(10.0 * k as f32, 0.0);
            frame(&ctx, &mut ui, &shape_info, pointer(p, None));
        }
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            pointer(at + vec2(60.0, 0.0), Some(false)),
        );
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let acts = ui.take_actions();
        let moved = acts
            .iter()
            .rev()
            .find_map(|a| match a {
                Action::ShapeText {
                    text,
                    commit: false,
                } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("лампа не сдвинулась: {acts:?} {:?}", ui.space.lamp));
        assert!(acts.contains(&Action::EndEdit));
        let file: reyvec_space::space_file::SpaceFile = ron::from_str(&moved).unwrap();
        let now = glam::Vec3::from(file.lamps[0].at);
        assert!((now.y - lamp.y).abs() < 2e-3, "{now} {lamp}");
        assert!(now.x > lamp.x + 0.05, "{now} {lamp}");
        // Delete убирает выбранную лампу.
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            vec![key(egui::Key::Delete, egui::Modifiers::NONE)],
        );
        let Some(Action::ShapeText {
            text: t,
            commit: true,
        }) = ui.take_actions().pop()
        else {
            panic!("лампа не убралась");
        };
        let file: reyvec_space::space_file::SpaceFile = ron::from_str(&t).unwrap();
        assert!(file.lamps.is_empty() && file.objects.len() == 1);
        assert_eq!(ui.space.lamp, None);
    }

    #[test]
    fn new_extrude_and_revolve_parts_read_and_stretch() {
        for kind in ["Extrude", "Revolve"] {
            let item = shape_edit::new_part(kind, 0.2, [0.0; 3]);
            let text = format!("(shape: Union(shapes: [{item}]))");
            let root = shape_edit::parse(&text).unwrap();
            let part = root.at(&[0]).unwrap();
            let profile = shape_edit::read_string(&text, part.open, "profile").unwrap();
            assert!(
                reyvec_sdf::profile2d::Profile::new(&profile).is_ok(),
                "{profile}"
            );
            let t = shape_edit::stretch(&text, part, [2.0, 1.0, 1.0]).unwrap();
            let r = shape_edit::parse(&t).unwrap();
            let p = shape_edit::read_string(&t, r.at(&[0]).unwrap().open, "profile").unwrap();
            let (lo, hi) = contour::bounds(&contour::parse(&p).unwrap()).unwrap();
            let (lo0, hi0) = contour::bounds(&contour::parse(&profile).unwrap()).unwrap();
            assert!(
                ((hi[0] - lo[0]) - 2.0 * (hi0[0] - lo0[0])).abs() < 1e-9,
                "{t}"
            );
            let file = format!("(format: \"reyvec-shape\", version: 1, {}", &t[1..]);
            if let Err(e) = reyvec_sdf::shape_model::ModelFile::parse(&file) {
                panic!("{e}\n{file}");
            }
        }
    }

    fn pointer(pos: Pos2, pressed: Option<bool>) -> Vec<egui::Event> {
        let mut e = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            e.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        e
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Камера, при которой герой посередине окна сцены.
    fn hero_view(file: &SceneFile, hero: usize) -> View {
        let placed = geom::place_all(file);
        let p = geom::find(&placed, &[hero]).unwrap();
        let c = p.xform.apply([0.0, 0.0]);
        // Середина места под сцену (между панелями) правее и выше середины окна.
        View {
            center: [c[0] - 0.05, c[1] + 0.1],
            zoom: 1.0,
            size: [1600.0, 900.0],
        }
    }

    #[test]
    fn click_selects_and_handle_moves() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let hero = file.nodes.iter().position(|n| n.player.is_some()).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut info = info(Some(&file), PlayState::Edit);
        let view = hero_view(&file, hero);
        info.view = Some(view);
        let placed = geom::place_all(&file);
        let origin = view.to_ui(
            geom::find(&placed, &[hero])
                .unwrap()
                .xform
                .apply([0.0, 0.0]),
        );
        frame(&ctx, &mut ui, &info, Vec::new());
        let vp = ui.viewport().unwrap();
        assert!(vp.contains(origin), "герой в окне сцены: {origin:?} {vp:?}");

        // Щелчок по пустому месту снимает выбор, по герою — выбирает его.
        ui.selected = Some(vec![0]);
        let empty = vp.left_top() + vec2(4.0, 4.0);
        frame(&ctx, &mut ui, &info, pointer(empty, Some(true)));
        frame(&ctx, &mut ui, &info, pointer(empty, Some(false)));
        let picked = geom::pick(&placed, view.to_scene(empty), false);
        assert_eq!(ui.selected, picked);
        frame(&ctx, &mut ui, &info, pointer(origin, Some(true)));
        frame(&ctx, &mut ui, &info, pointer(origin, Some(false)));
        let at_hero = geom::pick(&placed, view.to_scene(origin), false);
        assert!(at_hero.is_some());
        assert_eq!(ui.selected, at_hero);
        ui.take_actions();

        // Стрелка x: тянем на 100 точек вправо.
        ui.selected = Some(vec![hero]);
        let grab = origin + vec2(50.0, 0.0);
        frame(&ctx, &mut ui, &info, pointer(grab, None));
        frame(&ctx, &mut ui, &info, pointer(grab, Some(true)));
        for k in 1..=5 {
            let m = grab + vec2(20.0 * k as f32, 3.0);
            frame(&ctx, &mut ui, &info, pointer(m, None));
        }
        frame(
            &ctx,
            &mut ui,
            &info,
            pointer(grab + vec2(100.0, 3.0), Some(false)),
        );
        let actions = ui.take_actions();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::Edit { commit: false, .. })),
            "{actions:?}"
        );
        let Some(Action::Edit { edit, commit: true }) = actions.last() else {
            panic!("последней идёт готовая правка: {actions:?}")
        };
        assert_eq!(edit.path, vec![hero]);
        let Change::At(at) = edit.change else {
            panic!("{edit:?}")
        };
        let node = &file.nodes[hero];
        // 100 точек при 450 точках на единицу — 0.22, с привязкой к сетке 0.05.
        let moved = at[0] - node.at.0;
        assert!((moved - 0.2).abs() < 0.051, "{moved}");
        assert!((at[1] - node.at.1).abs() < 1e-9, "y не сдвинулся");
    }

    #[test]
    fn edit_hotkeys() {
        use egui::{Key, Modifiers};
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let info = info(Some(&file), PlayState::Edit);
        frame(&ctx, &mut ui, &info, vec![key(Key::S, Modifiers::COMMAND)]);
        frame(&ctx, &mut ui, &info, vec![key(Key::Z, Modifiers::COMMAND)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)],
        );
        frame(&ctx, &mut ui, &info, vec![key(Key::E, Modifiers::NONE)]);
        assert_eq!(ui.vp.tool, Tool::Rotate);
        frame(&ctx, &mut ui, &info, vec![key(Key::F, Modifiers::NONE)]);
        let actions = ui.take_actions();
        assert_eq!(actions[..3], [Action::Save, Action::Undo, Action::Redo]);
        assert!(
            matches!(actions[3], Action::SetCamera { .. }),
            "{actions:?}"
        );
        // Во время игры клавиши правки не работают.
        let playing = super::tests::info(Some(&file), PlayState::Playing);
        frame(
            &ctx,
            &mut ui,
            &playing,
            vec![key(Key::Z, Modifiers::COMMAND)],
        );
        assert!(ui.take_actions().is_empty());
    }

    #[test]
    fn parts_card_for_every_node() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let info = info(Some(&file), PlayState::Edit);
        // Каждый предмет примера: карточка «Части» рисуется, сама ничего не правит.
        for i in 0..file.nodes.len() {
            ui.selected = Some(vec![i]);
            frame(&ctx, &mut ui, &info, Vec::new());
        }
        ui.selected = None;
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(ui.take_actions().is_empty());
        assert_eq!(top_of(Some(&[2, 0, 1])), Some(vec![2]));
        assert_eq!(top_of(None), None);
    }

    #[test]
    fn several_selected_group_and_tools() {
        use egui::{Key, Modifiers};
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let info = info(Some(&file), PlayState::Edit);
        ui.select(Some(vec![1]));
        ui.toggle_select(vec![3]);
        ui.toggle_select(vec![2]);
        assert_eq!(ui.selection(), [vec![2], vec![1], vec![3]]);
        ui.toggle_select(vec![1]);
        assert_eq!(ui.selection(), [vec![2], vec![3]]);
        // С несколькими выбранными над сценой полоса выравнивания; Ctrl+G — группа.
        frame(&ctx, &mut ui, &info, Vec::new());
        frame(&ctx, &mut ui, &info, vec![key(Key::G, Modifiers::COMMAND)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![key(Key::G, Modifiers::COMMAND | Modifiers::SHIFT)],
        );
        assert_eq!(
            ui.take_actions(),
            [
                Action::Group(vec![vec![2], vec![3]]),
                Action::Ungroup(vec![2])
            ]
        );
        // T — линейка; закреплённый инспектор не меняется вместе с выбором.
        frame(&ctx, &mut ui, &info, vec![key(Key::T, Modifiers::NONE)]);
        assert_eq!(ui.vp.tool, Tool::Measure);
        ui.ruler = Some(([0.0, 0.0], [0.3, 0.4]));
        ui.pinned = Some(vec![0]);
        ui.select(Some(vec![1]));
        frame(&ctx, &mut ui, &info, Vec::new());
        assert_eq!(ui.pinned, Some(vec![0]));
        ui.structure_changed();
        assert!(ui.pinned.is_none() && ui.more.is_empty());
        assert!(log_shown(LogFilter::Errors, reyvec_app::for_editor::RED));
        assert!(!log_shown(LogFilter::Warnings, TEXT_DIM));
    }

    #[test]
    fn clipboard_keys_and_hierarchy() {
        use egui::{Key, Modifiers};
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let mut info = info(Some(&file), PlayState::Edit);
        info.can_paste = true;
        // Без выбранного — только вставка в конец сцены.
        frame(&ctx, &mut ui, &info, vec![egui::Event::Copy]);
        assert!(ui.take_actions().is_empty());
        ui.selected = Some(vec![1]);
        frame(&ctx, &mut ui, &info, vec![egui::Event::Copy]);
        frame(&ctx, &mut ui, &info, vec![egui::Event::Cut]);
        let pasted = "(name: \"ящик\")".to_owned();
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![egui::Event::Paste(pasted.clone())],
        );
        frame(&ctx, &mut ui, &info, vec![key(Key::D, Modifiers::COMMAND)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![key(Key::Delete, Modifiers::NONE)],
        );
        assert_eq!(
            ui.take_actions(),
            [
                Action::Copy {
                    path: vec![1],
                    cut: false
                },
                Action::Copy {
                    path: vec![1],
                    cut: true
                },
                Action::Paste {
                    after: Some(vec![1]),
                    text: Some(pasted)
                },
                Action::Duplicate(vec![1]),
                Action::Delete(vec![1]),
            ]
        );
        // F2 — переименование в строке иерархии; поиск, скрытые и окно «сохранить?» рисуются.
        frame(&ctx, &mut ui, &info, vec![key(Key::F2, Modifiers::NONE)]);
        assert_eq!(ui.renaming.as_ref().map(|r| r.0.clone()), Some(vec![1]));
        ui.renaming = None;
        ui.search = "нога".into();
        let hidden: HashSet<Vec<usize>> = [vec![0]].into();
        info.hidden = &hidden;
        info.dirty = true;
        ui.ask_close();
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(ui.asking_close);
        assert_eq!(drop_place(&[2, 1], Drop::Before), Some((vec![2], 1)));
        assert_eq!(drop_place(&[2, 1], Drop::After), Some((vec![2], 2)));
        assert_eq!(drop_place(&[2], Drop::Into), Some((vec![2], usize::MAX)));
    }

    #[test]
    fn window_edges() {
        let s = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        use ResizeDirection as D;
        assert_eq!(edge_at(s, pos2(500.0, 300.0), EDGE), None);
        assert_eq!(edge_at(s, pos2(1.0, 300.0), EDGE), Some(D::West));
        assert_eq!(edge_at(s, pos2(999.0, 300.0), EDGE), Some(D::East));
        assert_eq!(edge_at(s, pos2(500.0, 1.0), EDGE), Some(D::North));
        assert_eq!(edge_at(s, pos2(500.0, 599.0), EDGE), Some(D::South));
        assert_eq!(edge_at(s, pos2(1.0, 1.0), EDGE), Some(D::NorthWest));
        assert_eq!(edge_at(s, pos2(999.0, 599.0), EDGE), Some(D::SouthEast));
        assert_eq!(edge_at(s, pos2(-50.0, 300.0), EDGE), None);
    }
    /// Картинка интерфейса без видеокарты: треугольники egui раскрашиваются на процессоре
    /// (примерно, без точной гаммы) и сохраняются в `target/editor-preview/*.png`. Нужна,
    /// чтобы посмотреть раскладку там, где нет видеокарты. Запуск:
    /// `cargo test -p reyvec-editor editor_preview -- --ignored`.
    #[test]
    #[ignore = "пишет картинки для просмотра глазами"]
    fn editor_preview() {
        use std::collections::HashMap;
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let out_dir = root.join("target/editor-preview");
        std::fs::create_dir_all(&out_dir).unwrap();
        let mut ui = EditorUi::new(Some(&root));
        ui.push_log([
            (TEXT_DIM, "Редактор открыт: 1600×900".to_owned()),
            (ACCENT, "Файл сцены сохранён, читаю заново".to_owned()),
        ]);
        let hero = file.nodes.iter().position(|n| n.player.is_some()).unwrap();
        ui.selected = Some(vec![hero]);
        ui.open.insert(vec![hero]);
        // Один предмет скрыт, другой закреплён: в иерархии видны глаз и замок.
        let hidden: HashSet<Vec<usize>> = [vec![4]].into();
        ui.locked.insert(vec![5]);
        let (w, h) = (1600usize, 900usize);
        let mut textures: HashMap<egui::TextureId, (usize, usize, Vec<Color32>)> = HashMap::new();
        // Время только растёт: egui считает по нему анимации и частоту кадров.
        let mut clock = 0.0f64;
        // Мир, Мир во время игры, Ассеты, Сюжет, Логика и Мир с раскрытым меню «ReyVec → Вид».
        // Стеллаж склада для «Форм» (М.3): выбрана коробка ящика.
        let rack =
            std::fs::read_to_string(root.join("scenes/3d/models/склад/стеллаж.shape.ron")).unwrap();
        // Цена стеллажа (М.7) для карточки «Цена модели».
        let rack_cost = crate::editor::cost::measure(
            &reyvec_sdf::shape_model::ModelFile::parse(&rack)
                .unwrap()
                .shape,
        );
        for (ws, play, menu, shape) in [
            (START_WORKSPACE, PlayState::Edit, false, false),
            (START_WORKSPACE, PlayState::Playing, false, false),
            (1, PlayState::Edit, false, false),
            (0, PlayState::Edit, false, false),
            // «Сюжет» ещё дважды: задание и персонаж (вид заметок, Сю.2).
            (0, PlayState::Paused, false, false),
            (0, PlayState::Playing, false, false),
            (3, PlayState::Edit, false, false),
            (5, PlayState::Edit, false, false),
            // Пауза в «Мире» снимается с профайлером внизу: широкая панель, много колонок.
            (START_WORKSPACE, PlayState::Paused, false, false),
            (START_WORKSPACE, PlayState::Edit, true, false),
            (START_WORKSPACE, PlayState::Edit, false, true),
        ] {
            ui.shape_selected = vec![3, 0];
            // «Формы» — с ручками размера по осям у выбранной части (М.4г).
            ui.gizmo_mode = GizmoMode::Size;
            if play == PlayState::Paused {
                ui.tabs[ws][Side::Bottom.index()] = 2;
            }
            // Пауза — заодно режим «Физика» со сводкой, игра — «Контуры» с метками.
            ui.ov.mode = match play {
                PlayState::Edit => ViewMode::Lit,
                PlayState::Paused => ViewMode::Physics,
                PlayState::Playing => ViewMode::Outlines,
            };
            ui.ov.show.stats = play != PlayState::Edit;
            ui.ov.show.lights = play == PlayState::Playing;
            ui.ov.show.bones = play == PlayState::Playing;
            ui.workspace = ws;
            // С меню — другой выбранный: ящик, у него в инспекторе видны части.
            let pick = if menu {
                file.nodes
                    .iter()
                    .position(|n| n.body.is_some())
                    .unwrap_or(hero)
            } else {
                hero
            };
            ui.selected = Some(vec![pick]);
            // В первой картинке выбраны ещё две монеты: видна полоса выравнивания.
            ui.more = if ws == START_WORKSPACE && play == PlayState::Edit && !menu {
                file.nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.name.starts_with("монета"))
                    .take(2)
                    .map(|(i, _)| vec![i])
                    .collect()
            } else {
                Vec::new()
            };
            if ws == 1 {
                // Проводник «Ассетов» (Э.1): модели цеха плитками с миниатюрами, выбран
                // конвейер — справа его крупная миниатюра и в какой сцене он используется.
                let dir = root.join("scenes/3d/models/завод");
                ui.explorer.go(dir.clone());
                ui.explorer.view = super::super::explorer::ViewKind::Tiles;
                ui.explorer.selected = vec![dir.join("конвейер.shape.ron")];
            }
            if ws == 0 {
                use crate::editor::story_ui::Item;
                ui.story.sync(Some(&root));
                let item = match play {
                    PlayState::Edit => Item::Dialog("kuznec.privet".into()),
                    PlayState::Paused => Item::Quest("mech".into()),
                    PlayState::Playing => Item::Character("kuznec".into()),
                };
                ui.story.open(item, false);
                if play == PlayState::Edit {
                    ui.story.preview_play("kuznec.privet");
                }
            }
            if ws == 5 {
                // Сборка: профайлер справа; и он же внизу «Мира» в отдельной картинке ниже.
                ui.frames = (0..FRAME_HISTORY)
                    .map(|i| 3.0 + (i as f32 * 0.21).sin() + if i % 37 == 0 { 3.5 } else { 0.0 })
                    .collect();
            }
            let mut info = info(Some(&file), play);
            info.view = Some(hero_view(&file, hero));
            info.dirty = true;
            info.hidden = &hidden;
            if shape {
                info.shape = Some(ShapeInfo {
                    name: "склад/стеллаж",
                    spin: true,
                    free: false,
                    hidden: &[],
                    scale: reyvec_gpu::SpaceScale::Full,
                    triangles: false,
                    post_aa: false,
                    in_view: true,
                    passes: &[],
                    camera: reyvec_sdf::Camera3D::looking_at(
                        glam::Vec3::new(1.6, 1.4, 2.4),
                        glam::Vec3::new(0.0, 0.8, 0.0),
                    ),
                    shift: [0.0; 3],
                    error: None,
                    text: &rack,
                    preview: &NO_PREVIEW,
                    cost: Some(rack_cost.clone()),
                    scene: false,
                    root: std::path::Path::new("."),
                });
            }
            let mut out = None;
            // Ассетам дать время: миниатюры снимаются в своём потоке.
            let frames: u32 = if ws == 1 { 40 } else { 12 };
            for frame in 0..frames {
                if ws == 1 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                let mut events = Vec::new();
                if menu {
                    let at = |x, y| egui::Event::PointerMoved(pos2(x, y));
                    let click = |pressed| egui::Event::PointerButton {
                        pos: pos2(64.0, TITLE_HEIGHT / 2.0),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    };
                    match frame {
                        0 => events.extend([at(64.0, TITLE_HEIGHT / 2.0), click(true)]),
                        1 => events.push(click(false)),
                        2.. => events.push(at(80.0, TITLE_HEIGHT + 44.0)),
                    }
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
                    events,
                    time: Some({
                        clock += 0.1;
                        clock
                    }),
                    ..Default::default()
                };
                let mut o = ctx.run_ui(input, |u| ui.draw(u, &info));
                for (id, deltas) in &o.textures_delta.set {
                    for delta in deltas {
                        let egui::ImageData::Color(img) = &delta.image;
                        let [iw, ih] = img.size;
                        match delta.pos {
                            None => {
                                textures.insert(*id, (iw, ih, img.pixels.clone()));
                            }
                            Some([x0, y0]) => {
                                let t = textures.get_mut(id).unwrap();
                                for y in 0..ih {
                                    for x in 0..iw {
                                        t.2[(y0 + y) * t.0 + x0 + x] = img.pixels[y * iw + x];
                                    }
                                }
                            }
                        }
                    }
                }
                o.textures_delta.clear();
                out = Some(o);
            }
            let out = out.unwrap();
            let prims = ctx.tessellate(out.shapes, 1.0);
            let mut px = vec![[0.0f32; 3]; w * h];
            // Сцена движка под панелями: тёмно-синяя заливка.
            for p in px.iter_mut() {
                *p = [0.05, 0.07, 0.12];
            }
            for cp in prims {
                let egui::epaint::Primitive::Mesh(mesh) = cp.primitive else {
                    continue;
                };
                let Some((tw, th, tex)) = textures.get(&mesh.texture_id) else {
                    continue;
                };
                let clip = cp
                    .clip_rect
                    .intersect(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32)));
                for tri in mesh.indices.chunks_exact(3) {
                    let v = [
                        &mesh.vertices[tri[0] as usize],
                        &mesh.vertices[tri[1] as usize],
                        &mesh.vertices[tri[2] as usize],
                    ];
                    let (a, b, c) = (v[0].pos, v[1].pos, v[2].pos);
                    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let minx = a.x.min(b.x).min(c.x).max(clip.left()).floor() as i32;
                    let maxx = a.x.max(b.x).max(c.x).min(clip.right()).ceil() as i32;
                    let miny = a.y.min(b.y).min(c.y).max(clip.top()).floor() as i32;
                    let maxy = a.y.max(b.y).max(c.y).min(clip.bottom()).ceil() as i32;
                    for y in miny.max(0)..maxy.min(h as i32) {
                        for x in minx.max(0)..maxx.min(w as i32) {
                            let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                            let w0 = ((b.x - p.x) * (c.y - p.y) - (b.y - p.y) * (c.x - p.x)) / area;
                            let w1 = ((c.x - p.x) * (a.y - p.y) - (c.y - p.y) * (a.x - p.x)) / area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                                continue;
                            }
                            let uv = v[0].uv.to_vec2() * w0
                                + v[1].uv.to_vec2() * w1
                                + v[2].uv.to_vec2() * w2;
                            let tx = ((uv.x * *tw as f32) as usize).min(tw - 1);
                            let ty = ((uv.y * *th as f32) as usize).min(th - 1);
                            let t = tex[ty * tw + tx];
                            let mut src = [0.0f32; 4];
                            for (k, s) in src.iter_mut().enumerate() {
                                let col = f32::from(v[0].color[k]) * w0
                                    + f32::from(v[1].color[k]) * w1
                                    + f32::from(v[2].color[k]) * w2;
                                *s = col / 255.0 * f32::from(t[k]) / 255.0;
                            }
                            let d = &mut px[y as usize * w + x as usize];
                            for k in 0..3 {
                                d[k] = src[k] + d[k] * (1.0 - src[3]);
                            }
                        }
                    }
                }
            }
            let rgba: Vec<u8> = px
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 1.0].map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8))
                .collect();
            let image = reyvec_app::snapshot::FrameImage {
                width: w as u32,
                height: h as u32,
                rgba,
            };
            let menu = if menu { "-меню" } else { "" };
            let name = if shape {
                "Формы-стеллаж.png".to_owned()
            } else if ws == 0 {
                let what = match play {
                    PlayState::Edit => "диалог",
                    PlayState::Paused => "задание",
                    PlayState::Playing => "персонаж",
                };
                format!("Сюжет-{what}.png")
            } else {
                format!("{}-{:?}{menu}.png", WORKSPACES[ws].name, play)
            };
            reyvec_app::snapshot::save_png(&out_dir.join(name), &image).unwrap();
        }
    }
}
