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
    ASSETS_WORKSPACE, BUILD_WORKSPACE, DATA_WORKSPACE, LOGIC_WORKSPACE, SHAPES_WORKSPACE,
    SPEECH_WORKSPACE, START_WORKSPACE, STORY_WORKSPACE, Side, Tab, UI_WORKSPACE, WORKSPACES,
    Workspace,
};
use super::link::{self, At, Link, Nav, Opens, Spot};
use super::logic_ui::pages::{self, Page};
use super::menu::{self, Menu};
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

mod backups;
mod build;
mod clay;
mod docks;
mod foliage;
mod kit_window;
mod level_parts;
mod model_states;
mod ortho;
mod projects;
mod sockets;
mod space;
mod space_fx;
mod space_modules;
mod space_sound;
mod space_windows;
mod spline;
mod stains;
mod terrain;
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
/// Размер кнопок «назад / вперёд» в верхней полосе.
const NAV_ICON: f32 = 22.0;
/// Высота полосы страниц «Логики» (ЛК.1).
const PAGE_BAR: f32 = 32.0;
const TOOLS: [&str; 5] = [
    BUILD_WORKSPACE,
    STORY_WORKSPACE,
    DATA_WORKSPACE,
    SPEECH_WORKSPACE,
    UI_WORKSPACE,
];

/// Что попросили сделать в интерфейсе.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// «Симуляция» (F5): уровень оживает прямо в окне сцены, инструменты редактора рядом.
    Play,
    /// «Без героя»: физика и логика идут, клавиши герою не идут, камера свободна.
    Simulate,
    /// «Бот» (Жн.20): бот проходит уровень много раз в фоне, итог — в «Консоль».
    RunBots,
    /// «Играть» (Пр.6): вся игра проекта отдельным окном; `true` — сразу с открытой сцены,
    /// без меню.
    PlayGame(bool),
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
    /// Открыть окно «Резервные копии».
    ShowBackups,
    /// Вернуть проект к резервной копии этой папки и перезапустить редактор (К.5б).
    RestoreBackup(std::path::PathBuf),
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
    /// Свернуть предмет в деталь `parts/<имя>.rpart` (Ил.9): в сцене — одна строка детали.
    FoldPart(Vec<usize>),
    /// Разобрать экземпляр детали обратно на поля и вложенные (Ил.9).
    UnfoldPart(Vec<usize>),
    /// Деталь поменялась на диске (Ил.10б): копиям этой сцены — старую, отдельным файлом.
    KeepOldPart(String),
    /// Деталь поменялась на диске: копии остаются новыми, плашка уходит.
    AcceptPart(String),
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
    /// Открыть скрипт на странице «Поведения» «Логики» (Л.5, ЛК.1) новой вкладкой.
    OpenScript(PathBuf),
    /// Открыть скрипт на месте текущей вкладки, если в ней нет правок (щелчок в дереве).
    OpenScriptHere(PathBuf),
    /// Открыть поведение узлами сразу «Правилами» (Ил.6б): «Когда → Делай».
    OpenScriptRules(PathBuf),
    /// Открыть поведение узлами видом «Как код» (Ил.9б): тот же граф текстом Luau.
    OpenScriptCode(PathBuf),
    /// Записать путь предмета мышью (Ил.8): дальше ведут мышью в сцене.
    RecordPath(Vec<usize>),
    /// «Записать» в узле «Поехать» (Ил.8в): предмет по имени в сцене `scene`.
    RecordPathOf {
        scene: PathBuf,
        name: String,
    },
    /// Скрипт переименовали (`to`) или удалили (`None`) из дерева «Поведений»: вкладку
    /// открыть заново или закрыть, `note` — в консоль.
    ScriptMoved {
        from: PathBuf,
        to: Option<PathBuf>,
        note: String,
    },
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
    /// Стенд всех случаев набора вместо уровня в окне (Кб.5), `None` — снова уровень.
    ShapeCases(Option<String>),
    /// Срез уровня из блоков (Кб.3): в окне этажи выше этого спрятаны (`None` — все
    /// этажи). В файл не пишется.
    ShapeSlice(Option<i32>),
    /// Ручки модели на подставке (М.6, «Посмотреть»): имя → значение, в файл не пишется.
    ShapePreview(std::collections::BTreeMap<String, f32>),
    /// Состояние модели на подставке «Форм» (Пд.6); пусто — как нарисована.
    ShapeState(String),
    /// Растяжение FSR 1 в окне уровня (Пд.7).
    SpaceFsr1(bool),
    /// Отсев закрытых моделей в окне уровня (Пд.7).
    ModelOcclusion(bool),
    /// Разрешение 3D-кадра (во «Формах» — меню «Качество»).
    SpaceScale(reyvec_gpu::SpaceScale),
    /// Режим показа 3D (Ур.8): меню «Вид» в полосе окна уровня и модели.
    SpaceView(reyvec_gpu::SpaceView),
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
    /// Мазок кисти по земле уровня 3D (Ур.10): виден сразу, в файл — по `TerrainStroke`.
    TerrainDab(reyvec_space::TerrainEdit),
    /// Кисть земли отпустили: новый текст сцены с мазком — один шаг истории.
    TerrainStroke {
        text: String,
        label: String,
    },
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
    /// Плоский вид без перспективы (Ур.5).
    Ortho(bool),
    /// Запомнить вид в закладку (Ур.5, Ctrl+1…9).
    Mark(usize),
    /// Вернуться к виду из закладки (1…9).
    Recall(usize),
    /// Встать глазом в первую точку и смотреть на вторую (Кам.2: «Посмотреть через
    /// камеру» уровня), в координатах подставки.
    LookFrom(glam::Vec3, glam::Vec3),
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
    /// Растяжение уменьшенной «3D» способом FSR 1 (Пд.7).
    pub fsr1: bool,
    /// Отсев закрытых моделей (Пд.7).
    pub occlusion: bool,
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
    /// Состояние модели на подставке (Пд.6); пусто — как нарисована.
    pub state: &'a str,
    /// Цена модели (М.7): `None` — ещё считается.
    pub cost: Option<Result<super::cost::ShapeCost, String>>,
    /// Открыта сцена 3D, а не модель (М.8): части первого уровня — её предметы.
    pub scene: bool,
    /// Папка, где лежит `models` (для ручек моделей в сцене).
    pub root: &'a std::path::Path,
    /// Модель правят в этой программе (IsoClay, С.3а): здесь только смотреть.
    pub live: Option<&'a str>,
    /// Земля уровня 3D, как сейчас на экране (Ур.10: кисть водит по ней).
    pub terrain: Option<&'a reyvec_space::HeightMap>,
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
/// Чью историю отменяют кнопки «Отменить» / «Вернуть» и меню «Правка».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UndoTarget {
    /// Переносы и удаления файлов в «Ассетах».
    Files,
    /// Своя история вкладки («Данные», «Сюжет», «Интерфейс»).
    Tab,
    /// Текст скрипта в «Логике».
    Script,
    /// Сцена или уровень «Мира» (и модель «Форм»).
    Scene,
}

impl UndoTarget {
    /// Подсказка: что именно отменится.
    fn whose(self) -> &'static str {
        match self {
            Self::Files => "Действия с файлами",
            Self::Tab => "Правки открытого файла этой вкладки",
            Self::Script => "Правки текста скрипта",
            Self::Scene => "Правки сцены",
        }
    }
}

/// Что сейчас сделают «Отменить» и «Вернуть».
struct UndoNow {
    target: UndoTarget,
    undo: Option<String>,
    redo: Option<String>,
    can_undo: bool,
    can_redo: bool,
}

pub(crate) struct Info<'a> {
    pub play: PlayState,
    /// Окно развёрнуто на весь экран.
    pub maximized: bool,
    /// Окно без рамки системы: свои кнопки и края.
    pub frameless: bool,
    pub fps: f64,
    /// Покой: ничего не меняется, кадры рисуются только по делу.
    pub idle: bool,
    pub frame_ms: f64,
    /// Время видеокарты на кадр, мс (если она умеет замерять).
    pub gpu_ms: Option<f64>,
    pub adapter: &'a str,
    /// Прочитанный файл сцены (для иерархии и инспектора).
    pub scene: Option<&'a SceneFile>,
    /// Текст файла сцены как он записан (детали ещё не подставлены).
    pub scene_text: Option<&'a str>,
    /// Детали, поменявшиеся на диске, пока сцена открыта (Ил.10б).
    pub parts_moved: &'a [String],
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
    /// Что отменит и вернёт «Правка» (К.3): «сдвиг «Ящик»».
    pub undo_label: Option<&'a str>,
    pub redo_label: Option<&'a str>,
    /// Вся история сцены или уровня для окна «История правок» (Ур.14): отменяемое от
    /// старого к новому, отменённое от ближайшего.
    pub history: (Vec<&'a str>, Vec<&'a str>),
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
    /// «Симуляция» дошла до выхода на другой уровень (Пр.6): надпись над сценой.
    pub travel_note: Option<&'a str>,
    /// Скорость игры.
    pub time_scale: f64,
    /// Идёт симуляция (без управления героем).
    pub simulating: bool,
    /// Открыта модель во «Формах»: окно сцены показывает её, а не сцену.
    pub shape: Option<ShapeInfo<'a>>,
    /// Модели сейчас на стороне «Форм»: `shape` — модель формы, а не уровень 3D
    /// «Мира». Вкладку переключили, а модели ещё не поменялись местами — один кадр
    /// `shape` от другой вкладки.
    pub shapes_side: bool,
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
    /// Окно «Резервные копии» (К.5б).
    pub(crate) backups: Option<backups::BackupsScreen>,
    /// Окно «История правок» открыто (Ур.14).
    history_open: bool,
    /// Строка о сегодняшней копии проекта, когда поток её сделает (К.5б).
    pub(crate) backup_done: Option<std::sync::mpsc::Receiver<String>>,
    /// Вкладка, которая остановилась из-за ошибки: её номер и текст ошибки.
    failed: Option<(usize, String)>,
    /// Отчёт о падении в прошлый раз и где он лежит (показать окном).
    pub(crate) last_crash: Option<(String, PathBuf)>,
    workspace: usize,
    /// Панели вокруг сцены каждого пространства (`egui_dock`): какие вкладки где лежат,
    /// какая открыта, какие области свёрнуты.
    docks: Vec<egui_dock::DockState<docks::Pane>>,
    log: VecDeque<(Color32, String)>,
    assets: Assets,
    /// Проводник «Ассетов» на всё окно (Э.1).
    explorer: Explorer,
    /// В прошлом кадре вместо сцены был проводник: сцену можно не рисовать.
    files_shown: bool,
    /// Открытый скрипт (С.1): на странице «Поведения» «Логики».
    pub(crate) code: Option<CodeEditor>,
    /// Другие открытые файлы поведений — вкладки над кодом (ЛК.5). Несохранённые правки в
    /// них живут, пока вкладку не закроют.
    pub(crate) code_tabs: Vec<CodeEditor>,
    /// Порядок вкладок файлов слева направо (текущий файл тоже здесь).
    code_order: Vec<PathBuf>,
    /// Журнал игры (ЛК.7): сигналы предметов, накопленные за игру.
    pub(crate) game_log: super::logic_ui::journal::GameLog,
    /// Страница «Логики»: «Уровень», «Поведения», «Журнал игры» (ЛК.1).
    pub(crate) logic_page: Page,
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
    /// «Отменить» (`true`) или «Вернуть» для текста скрипта — в начале следующего кадра:
    /// в кадре щелчка по кнопке поле само отдаёт фокус («щелчок мимо»).
    script_step: Option<bool>,
    /// Спросить, сохранить ли правки перед закрытием.
    asking_close: bool,
    /// Открыть этот уровень, когда ответят, что делать с правками сцены (Р.12).
    asking_open: Option<PathBuf>,
    /// Какие сообщения показывает консоль.
    log_filter: LogFilter,
    /// Идёт ли игра (из прошлого `draw`): окну сцены 3D, у которого нет `Info`.
    play_now: PlayState,
    /// «Назад / вперёд» по местам, где был (К.4).
    nav: Nav,
    /// Открытый уровень «Мира» (из прошлого `draw`): чтобы не открывать его заново.
    level_now: Option<PathBuf>,
    /// Пространство «Сюжет» (Сю.2).
    story: super::story_ui::StoryUi,
    /// Вкладка «Данные» (Д.1).
    data: super::data_ui::DataUi,
    /// «Сборка» (Вп.1): настройки проекта, проверка и выпуск.
    build: super::build_ui::BuildUi,
    /// «Речь» (Рч.3): мастерская диалоговой системы.
    speech: super::speech_ui::SpeechUi,
    /// Пространство «Интерфейс»: экраны игры из папки ui/ (И.5а).
    screens: super::ui_screens::UiScreens,
    /// Сработавшие узлы из идущей игры, ещё не отданные холсту (Ил.3).
    node_pending: Vec<reyvec_script::NodeHit>,
    /// Шаг логики последнего отданного срабатывания: показ несёт и старые.
    node_step: Option<u64>,
    /// Библиотека значков (Зн.3): окно поверх любой вкладки.
    icon_library: super::icon_library::IconLibrary,
    /// Окно «Шрифты Google Fonts»: поверх любой вкладки.
    font_library: super::font_library::FontLibrary,
    /// «Мир»: выбор, ручки, камера окна сцены, дерево, модель (К.2д2, `world.rs`).
    world: world::World,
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
            backups: None,
            history_open: false,
            backup_done: None,
            workspace: START_WORKSPACE,
            // Внизу «Интерфейса» свёрнуто с начала: экрану нужно место (И.11г).
            docks: WORKSPACES
                .iter()
                .map(|w| docks::initial(w, w.name == UI_WORKSPACE, false))
                .collect(),
            log: VecDeque::new(),
            assets: Assets::scan(project),
            explorer: Explorer::new(project),
            files_shown: false,
            code: None,
            code_tabs: Vec::new(),
            code_order: Vec::new(),
            game_log: Default::default(),
            logic_page: Page::Level,
            viewport: None,
            viewport_hovered: false,
            actions: Vec::new(),
            status: [true; STATUS_ITEMS.len()],
            tabs_width: 0.0,
            script_step: None,
            frames: VecDeque::new(),
            asking_close: false,
            asking_open: None,
            log_filter: LogFilter::All,
            play_now: PlayState::Edit,
            nav: Nav::default(),
            level_now: None,
            story: super::story_ui::StoryUi::default(),
            data: super::data_ui::DataUi::default(),
            build: super::build_ui::BuildUi::default(),
            speech: super::speech_ui::SpeechUi::default(),
            screens: super::ui_screens::UiScreens::default(),
            node_pending: Vec::new(),
            node_step: None,
            icon_library: Default::default(),
            font_library: Default::default(),
            failed: None,
            last_crash: None,
            world: world::World::new(),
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
            BUILD_WORKSPACE => Some(&mut self.build),
            STORY_WORKSPACE => Some(&mut self.story),
            DATA_WORKSPACE => Some(&mut self.data),
            SPEECH_WORKSPACE => Some(&mut self.speech),
            UI_WORKSPACE => Some(&mut self.screens),
            _ => None,
        }
    }

    fn tool(&self, name: &str) -> Option<&dyn tab::Tool> {
        match name {
            BUILD_WORKSPACE => Some(&self.build),
            STORY_WORKSPACE => Some(&self.story),
            DATA_WORKSPACE => Some(&self.data),
            SPEECH_WORKSPACE => Some(&self.speech),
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
        // Фон и поля у всех вкладок одни; вкладка со своими панелями рисует их сама.
        let frame = if tool.padded() {
            Frame::NONE.fill(BG).inner_margin(PAD_PANEL)
        } else {
            Frame::NONE.fill(BG)
        };
        egui::CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| out = tool.draw(ui));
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
                Request::ShowInAssets(path) => {
                    self.open_workspace(ASSETS_WORKSPACE);
                    self.explorer.show_file(&path);
                }
                Request::Go(link) => {
                    if let Some(e) = self.open_link(&link) {
                        logs.push((BAD, e));
                    } else if super::project_files::in_shelf(&link.file) {
                        // Полка движка (Дв.4): смотреть можно, сохранить — только копию.
                        logs.push((
                            WARN,
                            format!(
                                "{} — файл «Движка»: только просмотр, правки не сохранятся. \
                                 Чтобы менять, скопируйте его в проект",
                                link.text(None)
                            ),
                        ));
                    }
                }
                Request::OpenFile(path) => self.actions.push(Action::OpenFile(path)),
                Request::FilesChanged => {
                    super::refs::invalidate();
                    let project = self.explorer.project().map(Path::to_path_buf);
                    self.assets.rescan(project.as_deref());
                }
            }
        }
        self.push_log(logs);
    }

    /// Открыть место по ссылке (К.4) во вкладке, которая показывает такой файл. Ответ —
    /// почему не открылось.
    fn open_link(&mut self, link: &Link) -> Option<String> {
        let project = self.explorer.project().map(Path::to_path_buf);
        match link::opens(&link.file, project.as_deref()) {
            Opens::Level => {
                // Тот же уровень не открывается заново (правки сцены не спрашиваются зря).
                if self.level_now.as_deref() != Some(link.file.as_path()) {
                    self.actions.push(Action::OpenScene(link.file.clone()));
                }
                self.open_workspace("Мир");
            }
            Opens::Shape => {
                if self.play_now != PlayState::Edit {
                    return Some("Во время игры ассет не открыть: сначала «Стоп»".into());
                }
                self.actions.push(Action::OpenShape(link.file.clone()));
            }
            Opens::Script => {
                // Скрипты правят в «Логике», на странице «Поведения».
                self.show_script(&link.file);
                if self.code.as_ref().is_none_or(|c| c.path != link.file) {
                    // Не открылся: почему — `show_script` уже написал в консоль.
                    return None;
                }
                if let Some(c) = self.code.as_mut() {
                    c.refresh();
                    if let At::Line(n) = &link.at {
                        c.go_line(*n);
                    }
                }
            }
            Opens::Table | Opens::Screen | Opens::Story => {
                let ws = match link::opens(&link.file, project.as_deref()) {
                    Opens::Table => DATA_WORKSPACE,
                    Opens::Screen => UI_WORKSPACE,
                    _ => STORY_WORKSPACE,
                };
                let tool = self.tool_mut(ws)?;
                tool.sync(project.as_deref());
                if !tool.open(link) {
                    return Some(format!("Не открыть {}", link.text(project.as_deref())));
                }
                self.open_workspace(ws);
            }
            Opens::System => self.actions.push(Action::OpenFile(link.file.clone())),
        }
        None
    }

    /// Где редактор сейчас: вкладка и её файл (для «назад / вперёд»).
    fn here(&self, info: &Info) -> Spot {
        let name = WORKSPACES[self.workspace].name;
        let link = if let Some(t) = self.tool(name) {
            t.here()
        } else if name == LOGIC_WORKSPACE && self.script_shown() {
            // Скрипт в «Тексте скрипта»; проводник и модель — просто вкладка.
            self.code.as_ref().map(|c| Link::file(c.path.clone()))
        } else if name == ASSETS_WORKSPACE || name == SHAPES_WORKSPACE {
            None
        } else {
            info.level.map(Link::file)
        };
        Spot {
            workspace: self.workspace,
            link,
        }
    }

    /// Вернуться на место из истории «назад / вперёд».
    fn go_spot(&mut self, spot: Option<Spot>) {
        let Some(spot) = spot else {
            return;
        };
        self.workspace = spot.workspace;
        if let Some(link) = spot.link
            && let Some(e) = self.open_link(&link)
        {
            self.push_log([(BAD, e)]);
        }
        // Ссылка могла увести в другую вкладку (уровень — в «Мир»): место — то, что помнили.
        self.workspace = spot.workspace;
    }

    /// Назад (Alt+←, боковая кнопка мыши).
    pub(crate) fn nav_back(&mut self) {
        let spot = self.nav.back();
        self.go_spot(spot);
    }

    /// Вперёд (Alt+→).
    pub(crate) fn nav_forward(&mut self) {
        let spot = self.nav.forward();
        self.go_spot(spot);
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
        self.backups_dialog(ctx, info);
        self.open_dialog(ctx, info);
        self.font_window(ctx);
    }

    /// Окно «Шрифты Google Fonts»: открыть по просьбе, нарисовать, строки — в журнал.
    fn font_window(&mut self, ctx: &egui::Context) {
        if super::font_library::take_ask(ctx) {
            let project = self.explorer.project().map(Path::to_path_buf);
            self.font_library.open_for(project.as_deref());
        }
        for act in self.font_library.show(ctx) {
            match act {
                super::font_library::FontAct::Log(color, text) => {
                    self.push_log(vec![(color, text)]);
                }
            }
        }
    }

    /// Библиотека значков (Зн.3, Зн.5): открыть по просьбе, нарисовать панелью внизу
    /// окна (до середины, чтобы холст ужался над ней), вставить значок.
    fn icon_library_panel(&mut self, ui: &mut Ui) {
        if super::icon_library::take_ask(ui.ctx()) {
            let project = self.explorer.project().map(Path::to_path_buf);
            self.icon_library.open_for(project.as_deref());
        }
        if let Some(super::icon_library::LibraryAct::Insert(name, look)) =
            self.icon_library.show(ui)
        {
            let line = match self.screens.put_icon(&name, Some(&look)) {
                Ok(what) => (GOOD, format!("Значок «{name}» поставлен: {what}")),
                Err(e) => (WARN, e),
            };
            self.push_log(vec![line]);
        }
    }

    /// Библиотека значков (для тестов).
    #[cfg(test)]
    pub(crate) fn icon_library(&self) -> &super::icon_library::IconLibrary {
        &self.icon_library
    }

    /// Библиотека значков (для тестов).
    #[cfg(test)]
    pub(crate) fn icon_library_mut(&mut self) -> &mut super::icon_library::IconLibrary {
        &mut self.icon_library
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

    /// Открыта вкладка «Формы»: окно сцены показывает модель, а не уровень «Мира».
    pub(crate) fn in_shapes(&self) -> bool {
        WORKSPACES[self.workspace].name == SHAPES_WORKSPACE
    }

    /// В «Логике» открыта страница «Поведения» со скриптом.
    fn script_shown(&self) -> bool {
        WORKSPACES[self.workspace].name == LOGIC_WORKSPACE
            && self.code.is_some()
            && self.logic_page == Page::Behaviours
    }

    /// Спросить, сохранить ли правки сцены перед тем, как открыть уровень `path`.
    pub(crate) fn ask_open(&mut self, path: PathBuf) {
        self.asking_open = Some(path);
    }

    /// Что показывать поверх сцены во время игры (Л.7): провода и состояния деталей
    /// (только в «Логике») и формы физики.
    /// Копить журнал игры (ЛК.7): открыта «Логика» — сигналы собираются всю игру, чтобы
    /// журнал был полным, когда на него посмотрят.
    pub(crate) fn journal_wanted(&self) -> bool {
        self.in_logic()
    }

    /// Свежие сигналы из показа движка — в журнал игры.
    /// Показ движка во время игры: сигналы — в «Журнал игры», ошибки скриптов (подписи
    /// «…: ошибка скрипта — …») — открытым поведениям узлами, чтобы показать их на
    /// узле (ЛВ.3).
    pub(crate) fn feed_game_log(
        &mut self,
        notes: &[reyvec_scene::SignalNote],
        labels: &[([f32; 2], String)],
    ) {
        self.game_log.feed(notes);
        let errors: Vec<String> = labels
            .iter()
            .filter_map(|(_, t)| t.split_once("ошибка скрипта — ").map(|(_, e)| e.to_owned()))
            .collect();
        for c in self.code.iter_mut().chain(self.code_tabs.iter_mut()) {
            c.set_game_errors(&errors);
        }
    }

    /// Сработавшие узлы скрипта экрана из «Симуляции» (Ил.3) — открытым поведениям
    /// узлами, чтобы те вспыхнули.
    pub(crate) fn feed_node_hits(&mut self, now: f64) {
        let mut hits = std::mem::take(&mut self.node_pending);
        hits.extend(self.screens.take_node_hits());
        if hits.is_empty() {
            return;
        }
        for c in self.code.iter_mut().chain(self.code_tabs.iter_mut()) {
            c.light_nodes(&hits, now);
        }
    }

    /// Сработавшие узлы из показа идущей игры (Ил.3): новые, после последнего
    /// отданного шага, ждут кадра холста.
    pub(crate) fn feed_scene_nodes(&mut self, nodes: &[(u64, reyvec_script::NodeHit)]) {
        let last = nodes.last().map(|(s, _)| *s);
        // Игру запустили заново — шаги пошли с нуля.
        if last < self.node_step {
            self.node_step = None;
        }
        self.node_pending.extend(
            nodes
                .iter()
                .filter(|(s, _)| self.node_step.is_none_or(|l| *s > l))
                .map(|(_, h)| h.clone()),
        );
        if last.is_some() {
            self.node_step = last;
        }
    }

    pub(crate) fn debug_wanted(&self) -> (bool, bool) {
        let logic =
            WORKSPACES[self.workspace].name == LOGIC_WORKSPACE && self.world.ov.show.play_logic;
        (logic, self.world.ov.show.play_physics && !self.files_shown)
    }

    /// Открыто пространство «Интерфейс»: движок рисует экран игры в окне просмотра.
    pub(crate) fn in_ui_screens(&self) -> bool {
        WORKSPACES[self.workspace].name == UI_WORKSPACE && !self.files_shown
    }

    /// Фон под экраном «Интерфейса»: ровный цвет или `None` — уровень позади.
    pub(crate) fn ui_backdrop(&self) -> Option<[f32; 4]> {
        self.screens.backdrop()
    }

    /// Экран игры, разложенный под `size` пикселей: в «Интерфейсе» — открытый экран, в
    /// других вкладках — их показ экрана (МС.5: реплика «Сюжета» «Как в игре»).
    pub(crate) fn ui_layer(&mut self, size: [f32; 2]) -> Option<super::ui_screens::Layer<'_>> {
        if self.in_ui_screens() {
            return self.screens.layer(size);
        }
        self.story_ui_layer(size)
    }

    /// Где рисовать экран игры вне «Интерфейса», точки окна: прямоугольник вкладки,
    /// которая сейчас показывает экран (кадр «Теста» «Сюжета»); `None` — никто.
    pub(crate) fn ui_layer_rect(&self) -> Option<Rect> {
        if self.in_ui_screens() {
            return None;
        }
        self.story_ui_layer_rect()
    }

    /// Слой «Сюжета» (МС.5): реплика «Теста» экраном игры («Как в игре»).
    fn story_ui_layer(&mut self, size: [f32; 2]) -> Option<super::ui_screens::Layer<'_>> {
        self.story_ui_layer_rect()?;
        self.story.ui_layer(size)
    }

    /// Прямоугольник слоя «Сюжета»: только пока «Сюжет» открыт (место прошлого показа
    /// не должно всплыть в другой вкладке).
    fn story_ui_layer_rect(&self) -> Option<Rect> {
        (self.workspace_name() == STORY_WORKSPACE)
            .then(|| self.story.ui_layer_rect())
            .flatten()
    }

    /// Вместо сцены сейчас проводник «Ассетов»: движку незачем рисовать сцену крупно.
    pub(crate) fn scene_hidden(&self) -> bool {
        self.files_shown
    }

    /// Открыто пространство «Ассеты»: видно проводник.
    fn files_mode(&self) -> bool {
        WORKSPACES[self.workspace].name == ASSETS_WORKSPACE
    }

    /// «Формы» без открытой модели: вместо сцены список моделей проекта.
    fn no_shape(&self, info: &Info) -> bool {
        self.in_shapes() && info.shape.is_none()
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

    /// Живой экран «Симуляции» «Интерфейса» для сценариев: где он в окне и его блоки.
    pub(crate) fn live_blocks(&self) -> Option<(Rect, Vec<reyvec_ui::UiLabel>)> {
        let at = self.viewport.filter(|_| self.in_ui_screens())?;
        Some((at, self.screens.live_blocks()))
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

    #[cfg(test)]
    pub(crate) fn ui_screens_mut(&mut self) -> &mut super::ui_screens::UiScreens {
        &mut self.screens
    }

    /// Новые строки журнала программы.
    /// Открыть «Консоль» внизу.
    pub(crate) fn show_console(&mut self) {
        docks::show(&mut self.docks[self.workspace], Tab::Console);
    }

    pub(crate) fn push_log(&mut self, lines: impl IntoIterator<Item = (Color32, String)>) {
        for line in lines {
            if self.log.len() == LOG_LINES {
                self.log.pop_front();
            }
            self.log.push_back(line);
        }
    }

    /// Всё несохранённое во всех вкладках, строками для окна «Сохранить правки?» (К.1в).
    pub(crate) fn unsaved(&self, info: &Info) -> Vec<String> {
        let mut out = info.unsaved.to_vec();
        for c in self
            .code
            .iter()
            .chain(&self.code_tabs)
            .filter(|c| c.dirty())
        {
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

    /// Раскладывает и рисует весь интерфейс.
    pub(crate) fn draw(&mut self, ui: &mut Ui, info: &Info) {
        let ctx = ui.ctx().clone();
        // Узлы, сработавшие в «Симуляции» прошлого кадра, вспыхивают на холсте (Ил.3).
        self.feed_node_hits(ctx.input(|i| i.time));
        // Окно модулей «Что добавим в уровень?» (Ил.11а) поверх всего.
        self.modules_window(&ctx, info);
        self.modules3_window(&ctx, info);
        if let Some(back) = self.script_step.take()
            && let Some(code) = &self.code
        {
            let cmd = if back {
                menu::TextCmd::Undo
            } else {
                menu::TextCmd::Redo
            };
            menu::text_cmd(&ctx, code.text_id(), cmd);
        }
        self.play_now = info.play;
        self.level_now = info.level.map(Path::to_path_buf);
        // Указатель ссылок проекта пересобирается сам, когда в папках что-то поменялось.
        super::refs::tick(self.explorer.project());
        if let Some(line) = self.backup_done.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.backup_done = None;
            let bad = line.contains("не сделана");
            self.push_log([(if bad { BAD } else { TEXT_DIM }, line)]);
        }
        self.hotkeys(&ctx, info);
        let here = self.here(info);
        self.nav.observe(here);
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
        self.icon_library_panel(ui);
        // «Играть» из «Ассетов» и «Форм» — игру видно только в «Мире».
        if (self.in_shapes() || self.files_mode())
            && self
                .actions
                .iter()
                .any(|a| matches!(a, Action::Play | Action::Simulate))
        {
            self.open_workspace("Мир");
        }
        // Библиотека значков открыта: брошенные SVG — ей (Зн.4), до «Ассетов».
        if let Some((ok, text)) = self.icon_library.take_drops(&ctx) {
            self.push_log(vec![(if ok { GOOD } else { WARN }, text)]);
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
        if info.play == PlayState::Edit && self.in_shapes() != info.shapes_side {
            // Вкладку только что переключили между «Формами» и остальными: модель «Форм»
            // и уровень «Мира» поменяются местами к следующему кадру. Этот кадр пустой,
            // иначе на миг мелькнёт чужое окно (уровень в «Формах» или модель в «Мире»).
            self.files_shown = true;
            self.viewport = None;
            self.viewport_hovered = false;
            egui::CentralPanel::default()
                .frame(Frame::NONE.fill(BG))
                .show(ui, |_| {});
            ctx.request_repaint();
            return;
        }
        if self.in_logic() && self.logic_pages(ui, info.scene, info.scene_path) {
            self.overlays(&ctx, info);
            return;
        }
        self.files_shown = self.files_mode();
        if self.files_shown {
            // Проводник на всё место между верхней и нижней полосами: сцены и панелей нет.
            self.viewport = None;
            self.viewport_hovered = false;
            egui::CentralPanel::no_frame().show(ui, |ui| self.files(ui, info));
            self.overlays(&ctx, info);
            return;
        }
        if self.no_shape(info) {
            // «Формы» без модели: панелям нечего показать, сцене — тоже.
            self.files_shown = true;
            self.viewport = None;
            self.viewport_hovered = false;
            egui::CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(BG)
                        .inner_margin(Margin::same(GAP_XL as i8)),
                )
                .show(ui, |ui| self.shape_list(ui));
            self.overlays(&ctx, info);
            return;
        }
        self.dock_area(ui, ws, info);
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
        self.backups_dialog(&ctx, info);
        self.open_dialog(&ctx, info);
    }

    /// В открытом скрипте несохранённые правки.
    pub(crate) fn code_dirty(&self) -> bool {
        self.code
            .iter()
            .chain(&self.code_tabs)
            .any(CodeEditor::dirty)
    }

    /// Сохранить открытые скрипты (перед закрытием окна).
    pub(crate) fn save_code(&mut self) -> Result<(), String> {
        for c in self.code.iter_mut().chain(&mut self.code_tabs) {
            if c.dirty() {
                c.save()?;
            }
        }
        Ok(())
    }

    /// Открыть скрипт на странице «Поведения» «Логики» (Л.5, ЛК.1), из любой вкладки —
    /// она переключается на «Логику». Уже открытый файл становится текущей вкладкой, новый
    /// открывается рядом (ЛК.5): правки других вкладок остаются в них.
    pub(crate) fn show_script(&mut self, path: &Path) {
        self.open_workspace(LOGIC_WORKSPACE);
        if self.code.as_ref().is_some_and(|c| c.path == path) {
            // Уже открыт.
        } else if let Some(i) = self.code_tabs.iter().position(|c| c.path == path) {
            self.switch_code(i);
        } else {
            self.open_code(path);
        }
        self.logic_page = Page::Behaviours;
    }

    /// Щелчок в дереве «Поведений»: файл встаёт на место текущей вкладки, если в ней нет
    /// правок (как предпросмотр); иначе — новой вкладкой.
    /// Открыть поведение узлами списком правил (Ил.6б).
    /// Запись пути мышью (Ил.8): места мыши — в координаты родителя, когда сцена видна.
    pub(crate) fn start_record(&mut self, path: Vec<usize>) {
        self.world.recording = Some(world::record::Rec {
            path,
            to_parent: crate::editor::geom::Xform::IDENTITY,
            samples: Vec::new(),
        });
    }

    pub(crate) fn show_script_code(&mut self, path: &Path) {
        self.show_script(path);
        if let Some(c) = self.code.as_mut().filter(|c| c.path == path) {
            c.rules = false;
            c.brief = true;
        }
    }

    pub(crate) fn show_script_rules(&mut self, path: &Path) {
        self.show_script(path);
        if let Some(c) = self.code.as_mut().filter(|c| c.path == path) {
            c.rules = true;
            c.brief = false;
        }
    }

    pub(crate) fn show_script_here(&mut self, path: &Path) {
        let open = self
            .code
            .iter()
            .chain(&self.code_tabs)
            .any(|c| c.path == path);
        if !open && let Some(c) = self.code.as_ref().filter(|c| !c.dirty()) {
            let old = c.path.clone();
            self.code = None;
            if let Some(i) = self.code_order.iter().position(|p| *p == old) {
                self.code_order.remove(i);
                // Новая встанет справа от прежней соседки — то есть на это же место.
                let left = i
                    .checked_sub(1)
                    .and_then(|j| self.code_order.get(j).cloned());
                if let Some(j) = left.and_then(|l| self.code_tabs.iter().position(|c| c.path == l))
                {
                    self.switch_code(j);
                }
            }
        }
        self.show_script(path);
    }

    /// Файл скрипта переименовали или удалили: его вкладка закрывается, при
    /// переименовании файл открывается заново под новым именем.
    pub(crate) fn script_moved(&mut self, from: &Path, to: Option<&Path>, note: String) {
        let was_current = self.code.as_ref().is_some_and(|c| c.path == from);
        if was_current {
            self.code = None;
        }
        self.code_tabs.retain(|c| c.path != from);
        let at = self.code_order.iter().position(|p| p == from);
        self.code_order.retain(|p| p != from);
        if self.code.is_none()
            && let Some(next) = at
                .and_then(|i| {
                    self.code_order
                        .get(i.min(self.code_order.len().saturating_sub(1)))
                })
                .cloned()
            && let Some(i) = self.code_tabs.iter().position(|c| c.path == next)
        {
            self.code = Some(self.code_tabs.remove(i));
        }
        if let Some(to) = to
            && (was_current || at.is_some())
        {
            self.show_script(to);
        }
        self.explorer.refresh();
        self.push_log([(GOOD, note)]);
    }

    /// Сделать текущей вкладку `i` из `code_tabs`; прежняя текущая встаёт на её место.
    fn switch_code(&mut self, i: usize) {
        let picked = self.code_tabs.remove(i);
        if let Some(old) = self.code.replace(picked) {
            self.code_tabs.insert(i, old);
        }
    }

    /// Открыть скрипт в редакторе кода новой вкладкой.
    fn open_code(&mut self, path: &Path) {
        let project = self.explorer.project().map(Path::to_path_buf);
        match CodeEditor::open(path, project.as_deref()) {
            Ok(c) => {
                // Новая вкладка — справа от текущей.
                let at = self
                    .code
                    .as_ref()
                    .and_then(|o| self.code_order.iter().position(|p| *p == o.path))
                    .map_or(self.code_order.len(), |i| i + 1);
                self.code_order.retain(|p| *p != c.path);
                self.code_order
                    .insert(at.min(self.code_order.len()), c.path.clone());
                if let Some(old) = self.code.replace(c) {
                    self.code_tabs.push(old);
                }
            }
            Err(e) => self.push_log([(BAD, e)]),
        }
    }

    /// Вкладки открытых файлов над кодом (ЛК.5): щелчок — перейти, «×» — закрыть (с
    /// несохранёнными правками сначала спросят).
    fn code_tab_bar(&mut self, ui: &mut Ui) {
        let Some(current) = self.code.as_ref().map(|c| c.path.clone()) else {
            return;
        };
        let names: Vec<(PathBuf, String, bool, bool)> = self
            .code_order
            .iter()
            .filter_map(|p| {
                let c = self
                    .code
                    .iter()
                    .chain(&self.code_tabs)
                    .find(|c| c.path == *p)?;
                Some((p.clone(), pf_name(p), c.dirty(), *p == current))
            })
            .collect();
        let mut pick = None;
        let mut close = None;
        let code = &mut self.code;
        egui::Panel::top("code-tabs")
            .exact_size(36.0)
            .resizable(false)
            .frame(
                Frame::NONE
                    .fill(BAR)
                    .inner_margin(Margin::symmetric(GAP_L as i8, 0)),
            )
            .show(ui, |ui| {
                // Слева вкладки открытых файлов, справа кнопки текущего (бывшая строка
                // «← Файлы», убрана по просьбе Романа 2026-12-09).
                egui::Sides::new().shrink_left().show(
                    ui,
                    |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("code-tabs")
                            .show(ui, |ui| {
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP_S;
                                    for (path, name, dirty, on) in &names {
                                        let on = *on;
                                        let text = if *dirty {
                                            format!("● {name}")
                                        } else {
                                            name.clone()
                                        };
                                        let col = if on { TEXT } else { TEXT_DIM };
                                        let r = ui
                                            .add(egui::Button::selectable(
                                                on,
                                                RichText::new(text).color(col),
                                            ))
                                            .on_hover_text(if *dirty {
                                                "Не сохранён: Ctrl+S"
                                            } else {
                                                "Открытый файл"
                                            });
                                        if r.clicked() {
                                            pick = Some(path.clone());
                                        }
                                        if crate::editor::widgets::cross(ui, true, "Закрыть (Esc)")
                                            .clicked()
                                        {
                                            close = Some(path.clone());
                                        }
                                        ui.add_space(GAP_M);
                                    }
                                });
                            });
                    },
                    |ui| {
                        if let Some(c) = code.as_mut() {
                            c.tools(ui);
                        }
                    },
                );
            });
        if let Some(i) = pick
            .or(close.clone())
            .and_then(|p| self.code_tabs.iter().position(|c| c.path == p))
        {
            self.switch_code(i);
        }
        if close.is_some()
            && let Some(c) = self.code.as_mut()
        {
            c.ask_close();
        }
    }

    /// Редактор кода вместо проводника.
    fn code_view(&mut self, ui: &mut Ui) -> bool {
        if self.code.is_none() {
            return false;
        }
        self.code_tab_bar(ui);
        let Some(code) = self.code.as_mut() else {
            return false;
        };
        for out in code.draw(ui) {
            match out {
                CodeOut::Close => {
                    // Следующей текущей становится соседняя вкладка.
                    let gone = self.code.take().map(|c| c.path);
                    let at = self
                        .code_order
                        .iter()
                        .position(|p| Some(p) == gone.as_ref())
                        .unwrap_or(0);
                    self.code_order.retain(|p| Some(p) != gone.as_ref());
                    let next = self
                        .code_order
                        .get(at.min(self.code_order.len().saturating_sub(1)))
                        .cloned();
                    if let Some(i) =
                        next.and_then(|n| self.code_tabs.iter().position(|c| c.path == n))
                    {
                        self.code = Some(self.code_tabs.remove(i));
                    }
                    self.explorer.refresh();
                }
                CodeOut::Saved => self.explorer.refresh(),
                CodeOut::Reveal(p) => self.actions.push(Action::ShowInFolder(p)),
                CodeOut::Log(c, t) => self.push_log([(c, t)]),
                CodeOut::OpenScene(p) => {
                    self.logic_page = Page::Level;
                    self.actions.push(Action::OpenScene(p));
                }
                CodeOut::Record { scene, name } => {
                    self.actions.push(Action::RecordPathOf { scene, name });
                }
            }
        }
        true
    }

    /// «Формы» без открытой модели: подсказка и модели проекта (двойной щелчок открывает).
    fn shape_list(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new("Модель не открыта")
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Двойной щелчок по модели ниже или по файлу .rshape в «Ассетах». Новая модель — \
                 «Создать → Модель» в «Ассетах».",
            )
            .color(TEXT_DIM),
        );
        ui.add_space(GAP_M);
        self.assets_panel(ui);
    }

    /// Нижние «Ассеты»: открытый уровень отмечен, просьбы плиток выполняются.
    fn assets_panel(&mut self, ui: &mut Ui) {
        self.assets.now = self.level_now.clone();
        let drawn = self.assets.draw(ui);
        if let Some(path) = drawn.open {
            self.actions.push(Action::OpenShape(path));
        }
        if !drawn.requests.is_empty() {
            self.handle_requests(drawn.requests);
        }
    }

    /// Проводник «Ассетов» и то, что он просит.
    fn files(&mut self, ui: &mut Ui, info: &Info) {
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
        // «Назад / вперёд» (К.4) — во всех вкладках: Alt+← / Alt+→ и боковые кнопки мыши.
        let (back, forward) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::ALT, Key::ArrowLeft)
                    || i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.consume_key(Modifiers::ALT, Key::ArrowRight)
                    || i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if back {
            self.nav_back();
        } else if forward {
            self.nav_forward();
        }
        // В проводнике свои клавиши (Ctrl+C, Delete, F2…): они про файлы, а не про сцену.
        if self.files_mode() {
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
        // Ctrl+S при видном несохранённом скрипте — его (редактор кода заберёт сам).
        let save = !(self.script_shown() && self.code_dirty())
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        if save {
            self.actions.push(Action::Save);
        }
        // Во вкладках со своей историей («Сюжет», «Данные», «Интерфейс») Ctrl+Z, Delete,
        // копирование — про них: сцену, которой не видно, они не трогают (раньше Ctrl+Z в
        // диалоге молча отменял правку уровня).
        if TOOLS.contains(&name) {
            return;
        }
        // На страницах «Логики» без сцены (Поведения, Журнал) Delete и Ctrl+Z — про узлы и
        // код, а не про невидимую сцену.
        if self.in_logic() && self.logic_page != Page::Level {
            return;
        }
        // Пока печатают в поле, буквы и Ctrl+Z принадлежат полю.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        self.world_keys(ctx, info, esc);
    }

    /// Числа выбранной части модели (М.3) по сворачиваемым карточкам: размеры, место,
    /// цвет, новая деталь. У чисел кнопки «−» и «+», тянуть их можно без края экрана.
    /// Открыто пространство «Логика».
    fn in_logic(&self) -> bool {
        WORKSPACES[self.workspace].name == LOGIC_WORKSPACE
    }

    /// Полоса страниц «Логики» (ЛК.1) и страница не «Уровень» на всё место. Ответ — `true`,
    /// если нарисована такая страница (сцены и панелей нет).
    fn logic_pages(
        &mut self,
        ui: &mut Ui,
        scene: Option<&SceneFile>,
        scene_path: Option<&Path>,
    ) -> bool {
        // «Играть» и «Симуляция» видны только на сцене: страница — «Уровень».
        if self
            .actions
            .iter()
            .any(|a| matches!(a, Action::Play | Action::Simulate))
        {
            self.logic_page = Page::Level;
        }
        egui::Panel::top("logic-pages")
            .exact_size(PAGE_BAR)
            .resizable(false)
            .show_separator_line(true)
            .frame(
                Frame::NONE
                    .fill(BAR)
                    .inner_margin(Margin::symmetric(GAP_XL as i8, 0)),
            )
            .show(ui, |ui| {
                if let Some(p) = pages::page_bar(ui, self.logic_page) {
                    self.logic_page = p;
                }
            });
        if self.logic_page == Page::Level {
            return false;
        }
        self.files_shown = true;
        self.viewport = None;
        self.viewport_hovered = false;
        if self.logic_page == Page::Journal {
            let playing = self.play_now != PlayState::Edit;
            let pick = egui::CentralPanel::default()
                .frame(
                    Frame::NONE
                        .fill(BG)
                        .inner_margin(Margin::same(GAP_XL as i8)),
                )
                .show(ui, |ui| {
                    super::logic_ui::journal::page(ui, &mut self.game_log, playing)
                })
                .inner;
            if let Some(super::logic_ui::journal::Pick::Thing(name)) = pick {
                self.logic_page = Page::Level;
                // Имя из журнала — предмет текущего уровня (первый с таким именем).
                let path = scene.and_then(|f| {
                    super::logic_ui::wires::all_nodes(f)
                        .into_iter()
                        .find(|(_, n)| n.name == name)
                        .map(|(p, _)| p)
                });
                match path {
                    Some(p) => self.select(Some(p)),
                    None => self.push_log([(
                        WARN,
                        format!("«{name}» нет в файле уровня: его создала игра"),
                    )]),
                }
            }
            return true;
        }
        let project = self.explorer.project().map(Path::to_path_buf);
        let open = self.code.as_ref().map(|c| c.path.clone());
        let dirty: Vec<PathBuf> = self
            .code
            .iter()
            .chain(&self.code_tabs)
            .filter(|c| c.dirty())
            .map(|c| c.path.clone())
            .collect();
        egui::Panel::left("logic-library")
            .default_size(280.0)
            .resizable(true)
            .frame(
                Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::same(GAP_XL as i8)),
            )
            .show(ui, |ui| {
                // Карточка открытого файла под деревом (ЛН.2): функции, настройки, где
                // используется.
                if let Some(code) = self.code.as_mut() {
                    egui::Panel::bottom("logic-file-card")
                        .resizable(true)
                        .default_size(240.0)
                        .size_range(90.0..=560.0)
                        .frame(Frame::NONE.fill(PANEL).inner_margin(Margin {
                            top: GAP_L as i8,
                            ..Margin::ZERO
                        }))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("logic-file-card")
                                .auto_shrink(false)
                                .show(ui, |ui| code.card(ui));
                        });
                }
                pages::library(
                    ui,
                    project.as_deref(),
                    open.as_deref(),
                    &dirty,
                    &mut self.actions,
                );
            });
        // Библиотека справа на всю высоту, как дерево слева (Роман 2026-12-09).
        if let Some(code) = self.code.as_mut() {
            egui::Panel::right("code-library")
                .resizable(true)
                .default_size(RIGHT_WIDTH)
                .size_range(SIDE_RANGE)
                .frame(Frame::NONE.fill(PANEL).inner_margin(PAD_CARD))
                .show(ui, |ui| code.library(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ui, |ui| {
                if let Some(code) = self.code.as_mut() {
                    code.set_open_scene(scene_path.zip(scene));
                }
                if !self.code_view(ui) {
                    ui.add_space(GAP_XL);
                    ui.horizontal(|ui| {
                        ui.add_space(GAP_XL);
                        ui.label(
                            RichText::new(
                                "Выберите поведение слева — его код откроется здесь. Поведение \
                                 предмета открывается и щелчком в его карточке на странице \
                                 «Уровень».",
                            )
                            .color(MUTED),
                        );
                    });
                }
            });
        true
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
            self.nav_buttons(ui, info);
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
        // Меню «Правка» — про вкладку, которую видно (К.3б), как и кнопки в полосе.
        let now = self.undo_now(ui.ctx(), info);
        let mut step = None;
        let mut open_history = false;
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
                if ui
                    .button("Резервные копии…")
                    .on_hover_text("Копии проекта по дням: вернуть проект к прошлому дню")
                    .clicked()
                {
                    actions.push(Action::ShowBackups);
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
                let undo_text = super::history::menu_text("Отменить", now.undo.as_deref());
                let undo = egui::Button::new(undo_text).shortcut_text("Ctrl+Z");
                if ui.add_enabled(now.can_undo, undo).clicked() {
                    step = Some(true);
                    ui.close();
                }
                let redo_text = super::history::menu_text("Повторить", now.redo.as_deref());
                let redo = egui::Button::new(redo_text).shortcut_text("Ctrl+Y");
                if ui.add_enabled(now.can_redo, redo).clicked() {
                    step = Some(false);
                    ui.close();
                }
                ui.separator();
                // Окно истории (Ур.14, как Undo History в Unreal): у сцены и уровня.
                let scene = now.target == UndoTarget::Scene;
                if ui
                    .add_enabled(scene, egui::Button::new("История правок…"))
                    .on_disabled_hover_text("История правок есть у сцены и уровня «Мира»")
                    .clicked()
                {
                    open_history = true;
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
                if ui.button("Библиотека значков").clicked() {
                    super::icon_library::ask_open(ui.ctx());
                    ui.close();
                }
                if ui.button("Шрифты Google Fonts").clicked() {
                    super::font_library::ask_open(ui.ctx());
                    ui.close();
                }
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
        if let Some(back) = step {
            self.undo_step(ui.ctx(), now.target, back);
        }
        if open_history {
            self.history_open = true;
        }
        if self.history_open && now.target == UndoTarget::Scene {
            self.history_window(ui.ctx(), info);
        }
        if let Some(i) = pick {
            self.workspace = i;
        }
    }

    /// Кнопки «назад / вперёд» за меню (К.4).
    fn nav_buttons(&mut self, ui: &mut Ui, info: &Info) {
        let back = super::icons::button(
            ui,
            "arrow-left",
            NAV_ICON,
            "Шаг назад",
            "Туда, где были до этого (Alt+←, боковая кнопка мыши)",
            self.nav.can_back(),
        );
        if back.clicked() {
            self.nav_back();
        }
        let forward = super::icons::button(
            ui,
            "arrow-right",
            NAV_ICON,
            "Шаг вперёд",
            "Обратно, откуда вернулись «назад» (Alt+→)",
            self.nav.can_forward(),
        );
        if forward.clicked() {
            self.nav_forward();
        }
        ui.add_space(GAP_M);
        let file = super::icons::button(
            ui,
            "save",
            NAV_ICON,
            "Сохранить файл",
            "Файл, который сейчас правишь, в любой вкладке: скрипт, сцену, уровень, \
             таблицу, заметку",
            true,
        );
        if file.clicked() {
            self.save_file();
        }
        let all = super::icons::button(
            ui,
            "save-all",
            NAV_ICON,
            "Сохранить проект",
            "Всё несохранённое во всех вкладках за эту сессию (Ctrl+Shift+S)",
            true,
        );
        if all.clicked() {
            self.actions.push(Action::SaveAll);
        }
        // «Отменить» и «Вернуть» — одни на все вкладки, про то, что видно сейчас: своих
        // кнопок отмены во вкладках нет (Роман, 2026-12-12).
        ui.add_space(GAP_M);
        let now = self.undo_now(ui.ctx(), info);
        let undo_hint = format!(
            "{} (Ctrl+Z). {}",
            super::history::menu_text("Отменить", now.undo.as_deref()),
            now.target.whose()
        );
        let undo =
            super::icons::button(ui, "undo-2", NAV_ICON, "Отменить", &undo_hint, now.can_undo);
        let redo_hint = format!(
            "{} (Ctrl+Y). {}",
            super::history::menu_text("Вернуть", now.redo.as_deref()),
            now.target.whose()
        );
        let redo =
            super::icons::button(ui, "redo-2", NAV_ICON, "Вернуть", &redo_hint, now.can_redo);
        if undo.clicked() {
            self.undo_step(ui.ctx(), now.target, true);
        } else if redo.clicked() {
            self.undo_step(ui.ctx(), now.target, false);
        }
    }

    /// Окно «История правок» (Ур.14): все шаги сцены или уровня списком, текущий
    /// подсвечен, отменённые серые. Щелчок по шагу — отменить или вернуть всё до него.
    fn history_window(&mut self, ctx: &egui::Context, info: &Info) {
        let (done, undone) = &info.history;
        let mut open = self.history_open;
        let mut jump = None;
        let right = ctx.content_rect().right_top() + vec2(-640.0, 120.0);
        egui::Window::new("История правок")
            .open(&mut open)
            .default_pos(right)
            .default_width(280.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Щелчок по шагу — вернуться к нему. Ctrl+Z и Ctrl+Y тоже здесь")
                        .color(TEXT_DIM),
                );
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if let Some(n) = history_rows(ui, done, undone) {
                            jump = Some(n);
                        }
                    });
            });
        self.history_open = open;
        // Отрицательное — отменить столько шагов, положительное — вернуть.
        if let Some(n) = jump {
            let a = if n < 0 { Action::Undo } else { Action::Redo };
            for _ in 0..n.unsigned_abs() {
                self.actions.push(a.clone());
            }
        }
    }

    /// Чья история сейчас у «Отменить» и «Вернуть» и что они сделают.
    fn undo_now(&self, ctx: &egui::Context, info: &Info) -> UndoNow {
        let from = |target, h: tab::Undo<'_>| UndoNow {
            target,
            can_undo: h.undo.is_some(),
            can_redo: h.redo.is_some(),
            undo: h.undo.map(str::to_owned),
            redo: h.redo.map(str::to_owned),
        };
        if self.files_mode() {
            return from(UndoTarget::Files, tab::Tool::history(&self.explorer));
        }
        if self.script_shown()
            && let Some(code) = &self.code
        {
            // У текста скрипта своя история в самом поле, без подписей.
            let (can_undo, can_redo) = egui::TextEdit::load_state(ctx, code.text_id())
                .map(|st| {
                    let now = (
                        st.cursor.char_range().unwrap_or_default(),
                        code.text.clone(),
                    );
                    let steps = st.undoer();
                    (steps.has_undo(&now), steps.has_redo(&now))
                })
                .unwrap_or_default();
            return UndoNow {
                target: UndoTarget::Script,
                undo: None,
                redo: None,
                can_undo,
                can_redo,
            };
        }
        if let Some(t) = self.tool(WORKSPACES[self.workspace].name) {
            return from(UndoTarget::Tab, t.history());
        }
        UndoNow {
            target: UndoTarget::Scene,
            undo: info.undo_label.map(str::to_owned),
            redo: info.redo_label.map(str::to_owned),
            can_undo: info.can_undo,
            can_redo: info.can_redo,
        }
    }

    /// Шаг назад (`back`) или вперёд по истории `target`.
    fn undo_step(&mut self, ctx: &egui::Context, target: UndoTarget, back: bool) {
        match target {
            // Просьбы («файлы поменялись») проводник отдаст в следующем кадре.
            UndoTarget::Files => tab::Tool::step(&mut self.explorer, back),
            UndoTarget::Tab => {
                if let Some(t) = self.tool_mut(WORKSPACES[self.workspace].name) {
                    t.step(back);
                }
            }
            UndoTarget::Script => {
                self.script_step = Some(back);
                ctx.request_repaint();
            }
            UndoTarget::Scene => self
                .actions
                .push(if back { Action::Undo } else { Action::Redo }),
        }
    }

    /// «Сохранить файл»: то, что правят в видимой вкладке. Скрипт «Логики» и вкладки со
    /// своими файлами пишутся здесь; сцена и уровень «Мира» — просьбой `Action::Save`.
    fn save_file(&mut self) {
        let name = WORKSPACES[self.workspace].name;
        if self.script_shown() {
            let Some(code) = self.code.as_mut() else {
                return;
            };
            let file = pf_name(&code.path);
            let line = if !code.dirty() {
                (MUTED, format!("Скрипт «{file}» уже сохранён"))
            } else {
                match code.save() {
                    Ok(()) => (GOOD, format!("Сохранён скрипт «{file}»")),
                    Err(e) => (BAD, format!("Скрипт «{file}» не сохранён: {e}")),
                }
            };
            self.push_log([line]);
        } else if let Some(tool) = self.tool_mut(name) {
            tool.save_current();
            let line = match tool.has_unsaved().then(|| tool.unsaved_note()) {
                None => (GOOD, format!("«{name}»: сохранено")),
                Some(Some(note)) => (BAD, format!("«{name}»: не записан {note}")),
                Some(None) => (BAD, format!("«{name}»: правки не записаны")),
            };
            self.push_log([line]);
        } else {
            self.actions.push(Action::Save);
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

    /// «Играть» (Пр.6): вся игра отдельным окном, как у игрока — меню, переходы между
    /// уровнями, сохранения. Перед запуском всё сохраняется.
    fn play_game_button(&mut self, ui: &mut Ui) {
        let b = icon_button(ui, Icon::Game, "Играть", true).on_hover_text(
            "Вся игра отдельным окном, как у игрока: меню, переходы, сохранения. Перед \
             запуском всё сохраняется.",
        );
        egui::Popup::menu(&b).show(|ui| {
            if ui.button("С начала (главное меню)").clicked() {
                self.actions.push(Action::PlayGame(false));
            }
            if ui.button("С этой сцены").clicked() {
                self.actions.push(Action::PlayGame(true));
            }
        });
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
                // Уровень в окне сцены здесь — по F5.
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
                    docks::show(&mut self.docks[self.workspace], Tab::Console);
                }
                self.play_game_button(ui);
            }
            PlayState::Edit => {
                if icon_button(ui, Icon::Bot, "Бот", false)
                    .on_hover_text(
                        "Бот проходит уровень 50 раз со своими решениями (как run.bat \
                             --bots): сколько дошли до выхода, за сколько секунд, гибели, \
                             награды. Считается в фоне, итог — в «Консоли». Уровень \
                             берётся с несохранёнными правками.",
                    )
                    .clicked()
                {
                    self.actions.push(Action::RunBots);
                    docks::show(&mut self.docks[self.workspace], Tab::Console);
                }
                if icon_button(ui, Icon::Play, "Без героя", false)
                    .on_hover_text(
                        "Физика и логика идут, а герой стоит: смотреть, как падают и катятся \
                         предметы. Камера свободна.",
                    )
                    .clicked()
                {
                    self.actions.push(Action::Simulate);
                }
                if icon_button(ui, Icon::Play, "Симуляция", false)
                    .on_hover_text(
                        "Уровень оживает прямо здесь, с несохранёнными правками (F5). Рядом — \
                         выбор, свойства, провода и журнал сигналов. Меню нет, сохранения не \
                         пишутся, переход на другой уровень не делается. «Стоп» возвращает \
                         сцену как была.",
                    )
                    .clicked()
                {
                    self.actions.push(Action::Play);
                }
                self.play_game_button(ui);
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

    /// Панели вокруг сцены (`egui_dock`, `ui/docks.rs`): вкладки можно таскать между
    /// областями, края тянуть мышью, область свернуть стрелкой в её строке.
    fn dock_area(&mut self, ui: &mut Ui, ws: &'static Workspace, info: &Info) {
        let w = self.workspace;
        let hide_right = self.tool(ws.name).is_some_and(|t| t.hides(Side::Right));
        if !ws.right.is_empty() && docks::right_gone(&self.docks[w], ws) != hide_right {
            // Правая область пропала или вернулась (текстовый режим «Интерфейса»):
            // раскладка — заново по таблице.
            let folded = docks::folded(&self.docks[w], ws.bottom[0]);
            self.docks[w] = docks::initial(ws, folded, hide_right);
        }
        let mut dock = std::mem::replace(&mut self.docks[w], egui_dock::DockState::new(Vec::new()));
        docks::tidy(&mut dock);
        let active = docks::active(&dock);
        let folded = docks::folded_tabs(&dock);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let style = docks::style(ui.style());
            let mut panes = docks::Panes {
                ed: self,
                ws,
                info,
                active,
                clicked: None,
                folded,
                menu: None,
            };
            egui_dock::DockArea::new(&mut dock)
                .id(Id::unique(("editor-dock", ws.name)))
                .style(style)
                .tab_context_menus(false)
                .show_close_buttons(false)
                .show_leaf_close_all_buttons(false)
                .show_leaf_collapse_buttons(false)
                .hidable_tab_bars(true)
                .show_inside(ui, &mut panes);
            if let Some((tab, was_active)) = panes.clicked {
                docks::clicked(&mut dock, tab, was_active);
            }
            if let Some((tab, cmd)) = panes.menu {
                docks::apply(&mut dock, ws, hide_right, tab, cmd);
            }
            if docks::fit_new(&mut dock) {
                ui.ctx().request_repaint();
            }
            // Кнопки вкладки с панелями («Интерфейс»: «Открыть», «Создать»…) — у правого
            // края строки вкладок её области.
            if let Some(tool) = self.tool_mut(ws.name) {
                for (_, leaf) in dock.iter_leaves() {
                    let Some(docks::Pane::Tab(tab)) = leaf.tabs.get(leaf.active.0).copied() else {
                        continue;
                    };
                    let r = leaf.rect;
                    let strip = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + TAB_HEIGHT));
                    if !leaf.tab_bar_hidden && strip.width() > 0.0 {
                        tool.panel_header(ui, tab, strip);
                    }
                }
            }
        });
        self.docks[w] = dock;
    }

    /// Содержимое вкладки панели `tab`.
    fn tab_body(&mut self, ui: &mut Ui, ws: &Workspace, tab: Tab, info: &Info) {
        Frame::NONE.show(ui, |ui| {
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
                    self.assets_panel(ui);
                    return;
                }
                Tab::Profiler => return profiler(ui, info, &self.frames),
                // Фильтр и «Очистить» над прокруткой: всегда на виду.
                Tab::Console => console_bar(ui, &mut self.log_filter, &mut self.log),
                _ => {}
            }
            egui::ScrollArea::vertical()
                .id_salt(("area", self.workspace, tab.label()))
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
                    Tab::Problems => {
                        match super::logic_ui::problems::problems_tab(ui, info.scene) {
                            Some(super::logic_ui::problems::Pick::Node(path)) => {
                                self.select(Some(path))
                            }
                            Some(super::logic_ui::problems::Pick::Script(path)) => {
                                self.actions.push(Action::OpenScript(path))
                            }
                            None => {}
                        }
                    }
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
    super::icons::paint_sized(ui.painter(), r.center(), 13.0, "search", MUTED);
}

/// Глаз: открытый — предмет виден, перечёркнутый — скрыт в редакторе.
pub(crate) fn paint_eye(p: &egui::Painter, c: Pos2, open: bool, color: Color32) {
    let name = if open { "eye" } else { "eye-off" };
    super::icons::paint_sized(p, c, 14.0, name, color);
}

/// Замок: закрытый — предмет закреплён, открытый — дужка приподнята.
pub(crate) fn paint_lock(p: &egui::Painter, c: Pos2, closed: bool, color: Color32) {
    let name = if closed { "lock" } else { "lock-open" };
    super::icons::paint_sized(p, c, 14.0, name, color);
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
    super::icons::paint_sized(ui.painter(), r.center(), 13.0, "rotate-ccw", color);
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
        // Открыта сцена 3D — счёт её предметов, а не 2D-сцены, что была открыта до неё.
        let count = match &info.shape {
            Some(s) if s.scene => shape_edit::parse(s.text).ok().map(|r| {
                r.children.len()
                    + crate::editor::space_edit::meshes(s.text).len()
                    + crate::editor::space_edit::lamps(s.text).len()
            }),
            Some(_) => None,
            None => info.scene.map(outline::count),
        };
        if on[ST_COUNT]
            && let Some(n) = count
        {
            ui.label(small(format!("Предметов: {n}"), MUTED));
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
                let text = if info.idle {
                    "покой".to_string()
                } else {
                    format!("{:.0} к/с", info.fps)
                };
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
    Game,
    Pause,
    Stop,
    Bot,
    Minimize,
    Maximize,
    Restore,
    Close,
    ChevronRight,
    ChevronDown,
}

fn paint_icon(painter: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    // Значки Lucide (И.14в, `icons.rs`), а не рисунки кодом.
    let (name, size) = match icon {
        Icon::Play => ("play", 14.0),
        Icon::Game => ("gamepad-2", 15.0),
        Icon::Pause => ("pause", 14.0),
        Icon::Stop => ("square", 13.0),
        Icon::Bot => ("bot", 15.0),
        Icon::Minimize => ("minus", 14.0),
        Icon::Maximize => ("square", 12.0),
        Icon::Restore => ("copy", 12.0),
        Icon::Close => ("x", 14.0),
        Icon::ChevronRight => ("chevron-right", 12.0),
        Icon::ChevronDown => ("chevron-down", 12.0),
    };
    super::icons::paint_sized(painter, c, size, name, color);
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
    /// У стрелки «своих осей» — ось детали в осях родителя.
    axis: Option<[f64; 3]>,
}

/// Строки окна «История правок»: «Начало», сделанные шаги, отменённые. Ответ — на сколько
/// шагов уйти от текущего (минус — назад), если щёлкнули.
fn history_rows(ui: &mut Ui, done: &[&str], undone: &[&str]) -> Option<i64> {
    let mut jump = None;
    let now = done.len();
    let row = |ui: &mut Ui, text: &str, at: usize| {
        let current = at == now;
        let color = if at > now { MUTED } else { TEXT };
        let label = if current {
            RichText::new(text).color(ACCENT).strong()
        } else {
            RichText::new(text).color(color)
        };
        ui.selectable_label(current, label).clicked() && !current
    };
    if row(ui, "Начало (как открыли)", 0) {
        jump = Some(-(now as i64));
    }
    for (i, l) in done.iter().enumerate() {
        let at = i + 1;
        let text = if l.is_empty() { "правка" } else { l };
        if row(ui, text, at) {
            jump = Some(at as i64 - now as i64);
        }
    }
    for (j, l) in undone.iter().enumerate() {
        let at = now + j + 1;
        let text = if l.is_empty() { "правка" } else { l };
        if row(ui, text, at) {
            jump = Some(at as i64 - now as i64);
        }
    }
    jump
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
    /// Шаг сетки сдвига с Ctrl, м: у модели 1 см, у уровня 3D (Жн.27) — 25 см.
    grid: f64,
    /// Ещё выбранные предметы уровня и где они стояли (Ур.2): едут вместе с главным.
    others: Vec<(Vec<usize>, [f64; 3])>,
    /// Шаг поворота с привязкой, градусы (Ур.4).
    angle: f64,
    /// Шаг размера с привязкой, доля (Ур.4).
    size: f64,
    /// Своя ось детали в осях родителя: стрелка «своих осей» двигает вдоль неё (Ур.4).
    axis: Option<[f64; 3]>,
    /// Садиться на поверхность при сдвиге по X и Z (Ур.4).
    surface: bool,
}

/// Действие над деталью модели из меню дерева или с клавиатуры.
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
    /// Выровнять или расставить несколько предметов уровня (Ур.6).
    Align(Align3),
}

/// Как выровнять несколько предметов 3D-уровня (Ур.6): по оси 0 — X, 1 — Y, 2 — Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align3 {
    /// По меньшему краю (левому, нижнему, дальнему).
    Min(usize),
    /// По середине общей рамки.
    Mid(usize),
    /// По большему краю.
    Max(usize),
    /// Ровные промежутки вдоль оси: крайние стоят, остальные между ними.
    Spread(usize),
}

/// Куда встанут предметы (путь, новое `at`). `items` — путь, рамка в мире и `at`.
pub(crate) fn arrange3(
    items: &[(Vec<usize>, glam::Vec3, glam::Vec3, [f64; 3])],
    how: Align3,
) -> Vec<(Vec<usize>, [f64; 3])> {
    if items.len() < 2 {
        return Vec::new();
    }
    let lo_all = items.iter().fold(glam::Vec3::MAX, |m, i| m.min(i.1));
    let hi_all = items.iter().fold(glam::Vec3::MIN, |m, i| m.max(i.2));
    let shifted = |a: usize, at: [f64; 3], d: f32| {
        let mut at = at;
        at[a] = ((at[a] + f64::from(d)) * 1000.0).round() / 1000.0;
        at
    };
    match how {
        Align3::Min(a) => items
            .iter()
            .map(|(p, lo, _, at)| (p.clone(), shifted(a, *at, lo_all[a] - lo[a])))
            .collect(),
        Align3::Max(a) => items
            .iter()
            .map(|(p, _, hi, at)| (p.clone(), shifted(a, *at, hi_all[a] - hi[a])))
            .collect(),
        Align3::Mid(a) => {
            let mid = (lo_all[a] + hi_all[a]) * 0.5;
            items
                .iter()
                .map(|(p, lo, hi, at)| (p.clone(), shifted(a, *at, mid - (lo[a] + hi[a]) * 0.5)))
                .collect()
        }
        Align3::Spread(a) => {
            let mut sorted: Vec<_> = items.iter().collect();
            sorted.sort_by(|x, y| (x.1[a] + x.2[a]).total_cmp(&(y.1[a] + y.2[a])));
            let sizes: f32 = sorted.iter().map(|i| i.2[a] - i.1[a]).sum();
            let first = sorted[0].1[a];
            let last = sorted[sorted.len() - 1].2[a];
            let gap = (last - first - sizes) / (sorted.len() - 1) as f32;
            let mut edge = first;
            sorted
                .iter()
                .map(|(p, lo, hi, at)| {
                    let out = (p.clone(), shifted(a, *at, edge - lo[a]));
                    edge += hi[a] - lo[a] + gap;
                    out
                })
                .collect()
        }
    }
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
    /// Ещё выбранные предметы уровня (Ур.2).
    more: &'a [Vec<usize>],
    closed: &'a HashSet<Vec<usize>>,
    hidden: &'a [Vec<usize>],
    locked: &'a HashSet<Vec<usize>>,
    materials: &'a [String],
    /// Есть ли скопированная деталь (Ctrl+V в меню).
    can_paste: bool,
    /// Поиск в иерархии маленькими буквами (Ур.3): пусто — все строки.
    query: String,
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
            idle: false,
            frame_ms: 6.9,
            gpu_ms: Some(1.2),
            adapter: "Тестовая видеокарта",
            level_conflict: None,
            scene,
            scene_text: None,
            parts_moved: &[],
            scene_name: "first-room.rscene",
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
            undo_label: None,
            redo_label: None,
            history: (Vec::new(), Vec::new()),
            can_save: true,
            hidden: &NO_HIDDEN,
            can_paste: false,
            scenes: &[],
            level: None,
            can_restore: false,
            scene_path: None,
            ejected: false,
            travel_note: None,
            time_scale: 1.0,
            simulating: false,
            shape: None,
            shapes_side: false,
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

    /// Проверка Д.4: SVG, брошенный в окно при открытой библиотеке значков, едет в
    /// ui/icons, даже когда открыты «Ассеты» (они иначе кладут его к картинкам).
    #[test]
    fn dropped_svg_goes_to_the_open_icon_library_not_to_assets() {
        #[derive(Debug)]
        struct Dropped(std::path::PathBuf);
        impl egui::DroppedFile for Dropped {
            fn path(&self) -> &Path {
                &self.0
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                std::fs::read(&self.0).map_err(|e| e.to_string())
            }
        }
        let root = std::env::temp_dir().join(format!("reyvec-lib-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scenes")).unwrap();
        std::fs::create_dir_all(root.join("ui")).unwrap();
        let svg = std::env::temp_dir().join(format!("reyvec-lib-drop-{}.svg", std::process::id()));
        std::fs::write(&svg, r#"<svg><path d="M0 0L4 4"/></svg>"#).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(Some(&root));
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let info = info(Some(&file), PlayState::Edit);
        ui.open_workspace("Ассеты");
        frame(&ctx, &mut ui, &info, Vec::new());
        super::super::icon_library::ask_open(&ctx);
        frame(&ctx, &mut ui, &info, Vec::new());
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(ui.icon_library().open, "библиотека открыта");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            dropped_files: vec![
                std::sync::Arc::new(Dropped(svg.clone())) as egui::DroppedFileHandle
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |u| ui.draw(u, &info));
        out.textures_delta.clear();
        frame(&ctx, &mut ui, &info, Vec::new());
        let name = svg.file_name().unwrap();
        assert!(
            root.join("ui/icons").join(name).exists(),
            "значок в ui/icons"
        );
        assert!(
            !root.join("assets/pictures").join(name).exists(),
            "не в картинках"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&svg);
    }

    fn new_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        apply(&ctx);
        ctx
    }

    /// Заметки на карте (тред «режим бога»): значок заметки открытого уровня открывает
    /// окошко правки; выбор заметки другого уровня в списке открывает тот уровень, а
    /// когда он открылся — камера встаёт на заметку.
    #[test]
    fn notes_open_from_the_map_and_from_the_list() {
        let root = std::env::temp_dir().join(format!("reyvec-notes-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scenes")).unwrap();
        let mut notes = crate::editor::notes::Notes::load(&root);
        let here = notes.add("scenes/a.rscene".into(), [0.5, 0.25], "прыжок".into());
        let there = notes.add("scenes/b.rscene".into(), [3.0, -1.0], "сундук".into());
        notes.save();

        let ctx = new_ctx();
        let mut ui = EditorUi::new(Some(&root));
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let level_a = root.join("scenes/a.rscene");
        let mut info = info(Some(&file), PlayState::Edit);
        info.level = Some(&level_a);
        frame(&ctx, &mut ui, &info, Vec::new());
        assert_eq!(
            ui.world.notes.notes.list.len(),
            2,
            "заметки проекта прочитаны"
        );
        let pin = info.view.unwrap().to_ui([0.5, 0.25]);
        let click = |at: Pos2, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut ui, &info, vec![egui::Event::PointerMoved(pin)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![click(pin, true), click(pin, false)],
        );
        frame(&ctx, &mut ui, &info, Vec::new());
        assert_eq!(ui.world.notes.editing, Some(here), "окошко правки открыто");
        assert_eq!(
            ui.world.selected, None,
            "щелчок по значку не выбирает предмет"
        );

        let _ = ui.take_actions();
        let pick = world::notes::Pick::for_test("scenes/b.rscene", [3.0, -1.0], there);
        ui.notes_go(pick, &info);
        assert_eq!(
            ui.take_actions(),
            vec![Action::OpenScene(root.join("scenes/b.rscene"))]
        );
        let level_b = root.join("scenes/b.rscene");
        info.level = Some(&level_b);
        frame(&ctx, &mut ui, &info, Vec::new());
        let actions = ui.take_actions();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::SetCamera { .. })),
            "камера на заметку: {actions:?}"
        );
        assert!(ui.world.notes.jump.is_none());
        let _ = std::fs::remove_dir_all(&root);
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

    /// Ссылка на скрипт из любой вкладки ведёт в «Логику», на страницу «Поведения» (решение
    /// Романа 2026-12-06: редакторы — во вкладках по делу, «Ассеты» — только файлы; ЛК.1).
    #[test]
    fn script_links_open_in_logic() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        ui.open_workspace(ASSETS_WORKSPACE);
        assert_eq!(ui.logic_page, Page::Level);
        let script = root.join("scenes/scripts/coin.luau");
        ui.handle_requests_for_test(vec![Request::Go(Link::file(script.clone()))]);
        assert_eq!(ui.workspace_name(), LOGIC_WORKSPACE);
        assert_eq!(ui.code.as_ref().map(|c| c.path.clone()), Some(script));
        assert_eq!(ui.logic_page, Page::Behaviours);
        assert!(ui.script_shown(), "страница «Поведения» со скриптом");
        // Модель — во «Формы» (через действие, модель открывает сам редактор).
        let model = root.join("scenes/3d/models/завод/стеллаж.rshape");
        ui.handle_requests_for_test(vec![Request::Go(Link::file(model.clone()))]);
        assert_eq!(ui.take_actions(), vec![Action::OpenShape(model)]);
    }

    /// КМ.3: общий пункт меню «Показать в «Ассетах»» из любой вкладки открывает «Ассеты»
    /// с выбранным файлом.
    #[test]
    fn show_in_assets_selects_the_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        ui.open_workspace(LOGIC_WORKSPACE);
        let script = root.join("scenes/scripts/coin.luau");
        ui.handle_requests_for_test(vec![Request::ShowInAssets(script.clone())]);
        assert_eq!(ui.workspace_name(), ASSETS_WORKSPACE);
        assert_eq!(ui.explorer.selected, vec![script.clone()]);
        assert_eq!(ui.explorer.dir(), script.parent().unwrap());
    }

    /// ЛК.1: у «Логики» три страницы; «Поведения» и «Журнал игры» — без сцены, «Играть»
    /// возвращает на «Уровень».
    #[test]
    fn logic_pages_switch() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        ui.open_workspace(LOGIC_WORKSPACE);
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        assert!(ui.viewport().is_some(), "«Уровень» — со сценой");
        for page in [Page::Behaviours, Page::Journal] {
            ui.logic_page = page;
            frame(
                &ctx,
                &mut ui,
                &info(Some(&file), PlayState::Edit),
                Vec::new(),
            );
            assert!(ui.viewport().is_none() && ui.scene_hidden(), "{page:?}");
        }
        ui.logic_page = Page::Behaviours;
        ui.show_script(&root.join("scenes/scripts/coin.luau"));
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        assert!(ui.script_shown());
        ui.actions.push(Action::Play);
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        assert_eq!(ui.logic_page, Page::Level);
    }

    /// ЛВ.2: поведение узлами открывается холстом; «Как код» показывает Luau.
    #[test]
    fn nodes_behaviour_opens_as_canvas() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        let ctx = new_ctx();
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        ui.show_script(&root.join("scenes/scripts/trap-nodes.rlogic"));
        for brief in [false, true, false] {
            ui.code.as_mut().unwrap().brief = brief;
            for _ in 0..3 {
                frame(
                    &ctx,
                    &mut ui,
                    &info(Some(&file), PlayState::Edit),
                    Vec::new(),
                );
            }
        }
        assert!(ui.script_shown());
        let c = ui.code.as_ref().unwrap();
        assert!(c.has_nodes(), "холст, а не текст");
        assert!(!c.dirty(), "показ не правит файл");
    }

    /// ЛК.5: файлы поведений открываются вкладками; правки другой вкладки не теряются, а
    /// закрытая вкладка уступает место соседней.
    #[test]
    fn behaviour_files_open_as_tabs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut ui = EditorUi::new(Some(&root));
        let coin = root.join("scenes/scripts/coin.luau");
        let trap = root.join("scenes/scripts/trap.luau");
        ui.show_script(&coin);
        ui.code.as_mut().unwrap().text.push_str("\n-- правка");
        ui.show_script(&trap);
        assert_eq!(ui.code.as_ref().map(|c| c.path.clone()), Some(trap.clone()));
        assert_eq!(ui.code_order, vec![coin.clone(), trap.clone()]);
        assert!(ui.code_dirty(), "правка монеты жива в соседней вкладке");
        ui.show_script(&coin);
        assert!(ui.code.as_ref().unwrap().dirty());
        assert_eq!(ui.code_tabs.len(), 1);
        assert_eq!(
            ui.code_order,
            vec![coin.clone(), trap.clone()],
            "порядок тот же"
        );
        // Закрыть монету (правку бросили): текущей становится ловушка.
        let c = ui.code.as_mut().unwrap();
        c.text = std::fs::read_to_string(&coin).unwrap();
        c.ask_close();
        let ctx = new_ctx();
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        assert_eq!(ui.code.as_ref().map(|c| c.path.clone()), Some(trap.clone()));
        assert!(ui.code_tabs.is_empty());
        assert_eq!(ui.code_order, vec![trap]);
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
                || space.name == SPEECH_WORKSPACE
                || space.name == BUILD_WORKSPACE
                || space.name == SHAPES_WORKSPACE
            {
                // Во «Ассетах» — проводник вместо сцены, в «Сюжете» — заметки сюжета
                // (Сю.2), в «Речи» — мастерская разговоров (Рч.3), в «Формах» без модели —
                // список моделей.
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
        ui.world.selected = Some(vec![hero]);
        frame(
            &ctx,
            &mut ui,
            &info(Some(&file), PlayState::Edit),
            Vec::new(),
        );
        ui.scene_changed(Some(&file));
        assert_eq!(ui.world.selected, Some(vec![hero]));
        let empty = SceneFile::parse("(format: \"reyvec-scene\", version: 1)").unwrap();
        ui.scene_changed(Some(&empty));
        assert_eq!(
            ui.world.selected, None,
            "пропавший предмет больше не выбран"
        );
    }

    /// Пр.6: «Симуляция» дошла до выхода на другой уровень — над сценой надпись.
    #[test]
    fn simulation_shows_travel_note() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let texts = |ui: &mut EditorUi, note: Option<&str>| {
            let mut info = info(Some(&file), PlayState::Playing);
            info.travel_note = note;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |u| ui.draw(u, &info));
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let note = "Здесь переход на уровень «зал.rscene»";
        assert!(!texts(&mut ui, None).iter().any(|t| t == note));
        assert!(texts(&mut ui, Some(note)).iter().any(|t| t == note));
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: Some("нет такого файла"),
            text: "(format: \"reyvec-shape\", version: 1, shape: Union(shapes: [Sphere(radius: 0.3), Box(size: (0.2, 0.2, 0.2))]))",
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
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
        // «Играть» из «Форм» с открытой моделью — переход в «Мир».
        ui.open_workspace(SHAPES_WORKSPACE);
        assert!(ui.in_shapes());
        let f5 = key(egui::Key::F5, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![f5]);
        assert_eq!(ui.take_actions(), vec![Action::Play]);
        assert!(!ui.in_shapes());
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

    /// Середина вкладки панели с подписью `label` (по дереву accesskit).
    fn tab_center(ctx: &egui::Context, ui_state: &mut EditorUi, info: &Info, label: &str) -> Pos2 {
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ui_state.draw(ui, info));
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.unwrap();
        let b = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::Tab && n.label() == Some(label))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| panic!("нет вкладки «{label}»"));
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    /// Панели на `egui_dock`: щелчок по вкладке внизу открывает её, по открытой —
    /// сворачивает область до строки вкладок и обратно, как прежние панели.
    #[test]
    fn bottom_tabs_open_and_fold_by_click() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let info = info(Some(&file), PlayState::Edit);
        frame(&ctx, &mut ui, &info, Vec::new());
        let w = ui.workspace;
        assert!(!docks::shown(&ui.docks[w], Tab::Console));
        let click = |at: Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let at = tab_center(&ctx, &mut ui, &info, "Консоль");
        frame(&ctx, &mut ui, &info, click(at));
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(docks::shown(&ui.docks[w], Tab::Console), "открыта");
        let at = tab_center(&ctx, &mut ui, &info, "Консоль");
        frame(&ctx, &mut ui, &info, click(at));
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(docks::folded(&ui.docks[w], Tab::Console), "свёрнута");
        let tall = ui.viewport().unwrap().height();
        let at = tab_center(&ctx, &mut ui, &info, "Консоль");
        frame(&ctx, &mut ui, &info, click(at));
        frame(&ctx, &mut ui, &info, Vec::new());
        assert!(docks::shown(&ui.docks[w], Tab::Console), "развёрнута");
        assert!(
            ui.viewport().unwrap().height() < tall - 100.0,
            "сцена стала ниже"
        );
    }

    /// КМ.5: правая кнопка по вкладке панели — наше меню по-русски («Свернуть область»,
    /// «Вернуть раскладку»), без английского «Hide tab bar» из `egui_dock`.
    #[test]
    fn panel_tab_menu_folds_the_bottom_area() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let info = info(Some(&file), PlayState::Edit);
        frame(&ctx, &mut ui, &info, Vec::new());
        let w = ui.workspace;
        let press = |at: Pos2, button, pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let at = tab_center(&ctx, &mut ui, &info, "Консоль");
        frame(&ctx, &mut ui, &info, vec![egui::Event::PointerMoved(at)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![press(at, egui::PointerButton::Secondary, true)],
        );
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![press(at, egui::PointerButton::Secondary, false)],
        );
        let seen = labels(&ctx, &mut ui, &info);
        assert!(
            !seen.iter().any(|l| l == "Hide tab bar" || l == "Eject"),
            "{seen:?}"
        );
        assert!(seen.iter().any(|l| l == "Вернуть раскладку"), "{seen:?}");
        let fold = if docks::folded(&ui.docks[w], Tab::Console) {
            "Развернуть область"
        } else {
            "Свернуть область"
        };
        let was = docks::folded(&ui.docks[w], Tab::Console);
        let item = tab_center_role(&ctx, &mut ui, &info, fold);
        frame(&ctx, &mut ui, &info, vec![egui::Event::PointerMoved(item)]);
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![press(item, egui::PointerButton::Primary, true)],
        );
        frame(
            &ctx,
            &mut ui,
            &info,
            vec![press(item, egui::PointerButton::Primary, false)],
        );
        frame(&ctx, &mut ui, &info, Vec::new());
        assert_ne!(docks::folded(&ui.docks[w], Tab::Console), was);
    }

    /// Середина виджета-кнопки с подписью `label` (по дереву accesskit).
    fn tab_center_role(
        ctx: &egui::Context,
        ui_state: &mut EditorUi,
        info: &Info,
        label: &str,
    ) -> Pos2 {
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| ui_state.draw(ui, info));
        out.textures_delta.clear();
        let update = out.platform_output.accesskit_update.unwrap();
        let b = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .and_then(|(_, n)| n.bounds())
            .unwrap_or_else(|| panic!("нет «{label}»"));
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }

    /// Вкладку тащат мышью в другую область: «Консоль» снизу — в строку вкладок слева.
    #[test]
    fn tab_moves_to_another_area_by_drag() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let info = info(Some(&file), PlayState::Edit);
        frame(&ctx, &mut ui, &info, Vec::new());
        let w = ui.workspace;
        let leaf_of =
            |ui: &EditorUi, tab: Tab| ui.docks[w].find_tab(&docks::Pane::Tab(tab)).unwrap().node;
        assert_ne!(leaf_of(&ui, Tab::Console), leaf_of(&ui, Tab::Hierarchy));
        let from = tab_center(&ctx, &mut ui, &info, "Консоль");
        let to = tab_center(&ctx, &mut ui, &info, "Иерархия") + vec2(60.0, 0.0);
        let press = |at: Pos2, pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Время идёт: перетаскивание egui начинается не в тот же миг, что нажатие.
        let mut t = 0.0;
        let mut step = |ui: &mut EditorUi, events: Vec<egui::Event>| {
            t += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |u| ui.draw(u, &info));
            out.textures_delta.clear();
        };
        step(&mut ui, vec![egui::Event::PointerMoved(from)]);
        step(&mut ui, vec![press(from, true)]);
        for k in 1..=20 {
            let at = from + (to - from) * (k as f32 / 20.0);
            step(&mut ui, vec![egui::Event::PointerMoved(at)]);
        }
        step(&mut ui, vec![press(to, false)]);
        step(&mut ui, Vec::new());
        assert_eq!(leaf_of(&ui, Tab::Console), leaf_of(&ui, Tab::Hierarchy));
    }

    /// Роман (2026-12-06): панель, брошенная у края сцены, выходила в полэкрана. Теперь
    /// она встаёт прежней ширины — справа 320 точек.
    #[test]
    fn panel_dropped_by_the_scene_keeps_its_width() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let info = info(Some(&file), PlayState::Edit);
        frame(&ctx, &mut ui, &info, Vec::new());
        let w = ui.workspace;
        let from = tab_center(&ctx, &mut ui, &info, "Консоль");
        let scene = ui.viewport().unwrap();
        // Кнопка «вправо» в знаке посередине сцены (`OverlayType::Widgets`): кнопка до
        // 100 точек, между кнопками отступ значков.
        let to = scene.center() + vec2(100.0 + ctx.global_style().spacing.icon_spacing, 0.0);
        let press = |at: Pos2, pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut t = 0.0;
        let mut step = |ui: &mut EditorUi, events: Vec<egui::Event>| {
            t += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |u| ui.draw(u, &info));
            out.textures_delta.clear();
        };
        step(&mut ui, vec![egui::Event::PointerMoved(from)]);
        step(&mut ui, vec![press(from, true)]);
        for k in 1..=20 {
            let at = from + (to - from) * (k as f32 / 20.0);
            step(&mut ui, vec![egui::Event::PointerMoved(at)]);
        }
        step(&mut ui, vec![press(to, false)]);
        for _ in 0..3 {
            step(&mut ui, Vec::new());
        }
        let path = ui.docks[w]
            .find_tab(&docks::Pane::Tab(Tab::Console))
            .unwrap();
        let leaf = ui.docks[w].main_surface()[path.node].get_leaf().unwrap();
        let width = leaf.rect.width();
        assert!(
            (width - RIGHT_WIDTH).abs() < 30.0,
            "ширина панели {width}, а не {RIGHT_WIDTH}"
        );
    }

    /// Кб.3: в режиме «стройка» щелчок по клетке уровня из блоков ставит метку кисти
    /// в строку этажа, «комната» тянет стены по краю; мазок — один шаг истории, срез
    /// уходит окну.
    #[test]
    fn build_mode_paints_cells_of_the_block_level() {
        let ctx = new_ctx();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(root.join("blocks.rspace")).unwrap();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        let camera = reyvec_sdf::Camera3D {
            eye: glam::Vec3::new(0.0, 30.0, 0.0),
            yaw: 0.0,
            pitch: -reyvec_sdf::camera3d::MAX_PITCH,
            ..reyvec_sdf::Camera3D::default()
        };
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text: &text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: &root,
            live: None,
            terrain: None,
        });
        ui.open_workspace("Мир");
        frame(&ctx, &mut ui, &level, Vec::new());
        ui.world.build.on = true;
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        assert!(
            seen.iter().any(|l| l == "Срез: этажи выше спрятаны"),
            "карточка стройки: {seen:?}"
        );
        assert!(
            seen.iter().any(|l| l.contains("лестница")),
            "метки набора: {seen:?}"
        );
        let actions = ui.take_actions();
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::ShapeSlice(Some(0)))),
            "срез по этажу 0"
        );
        let view = ui.viewport().unwrap();
        let at = view.center();
        let press = |pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut t = 0.0;
        let mut step = |ui: &mut EditorUi, events: Vec<egui::Event>| {
            t += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |u| ui.draw(u, &level));
            out.textures_delta.clear();
        };
        // Кисть: метка «опора» (P) в клетку под серединой окна.
        ui.world.build.label = 'P';
        step(&mut ui, vec![egui::Event::PointerMoved(at)]);
        step(&mut ui, vec![press(true)]);
        step(&mut ui, Vec::new());
        step(&mut ui, vec![press(false)]);
        step(&mut ui, Vec::new());
        let actions = ui.take_actions();
        let stroke = actions
            .iter()
            .find_map(|a| match a {
                Action::TerrainStroke { text, label } => Some((text.clone(), label.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("мазок: {actions:?}"));
        assert!(stroke.1.contains("стройка"), "{}", stroke.1);
        let before = crate::editor::blocks_edit::entries(&text);
        let after = crate::editor::blocks_edit::entries(&stroke.0);
        let rows = |e: &[reyvec_blocks::BlocksEntry]| e[0].floors[0].rows.clone();
        let changed: Vec<(usize, usize)> = rows(&before)
            .iter()
            .zip(rows(&after))
            .enumerate()
            .flat_map(|(z, (a, b))| {
                a.chars()
                    .zip(b.chars())
                    .enumerate()
                    .filter(|(_, (x, y))| x != y)
                    .map(move |(x, _)| (x, z))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(changed.len(), 1, "одна клетка: {changed:?}");
        let (x, z) = changed[0];
        assert_eq!(rows(&after)[z].chars().nth(x), Some('P'));
        // Под камерой над (0, 0) — клетка 6·3 первого этажа (сетка с −6,5; −4,5).
        assert_eq!((x, z), (6, 3));
        assert_eq!(after[0].floors.len(), before[0].floors.len());
        // Комната на третьем этаже (Page Up дважды): стены по краю, пол внутри — новый
        // этаж в файле.
        ui.world.build.tool = build::BuildTool::Room;
        let up = egui::Event::Key {
            key: egui::Key::PageUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        step(&mut ui, vec![up.clone()]);
        step(&mut ui, vec![up]);
        assert_eq!(ui.world.build.level, 2);
        let far = at + vec2(120.0, 120.0);
        step(&mut ui, vec![press(true)]);
        for k in 1..=6 {
            step(
                &mut ui,
                vec![egui::Event::PointerMoved(
                    at + (far - at) * (k as f32 / 6.0),
                )],
            );
        }
        step(
            &mut ui,
            vec![egui::Event::PointerButton {
                pos: far,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        step(&mut ui, Vec::new());
        let actions = ui.take_actions();
        let (room, label) = actions
            .iter()
            .find_map(|a| match a {
                Action::TerrainStroke { text, label } => Some((text.clone(), label.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("комната: {actions:?}"));
        assert!(label.contains("комната"), "{label}");
        let e = crate::editor::blocks_edit::entries(&room);
        let top = e[0].floors.iter().find(|f| f.level == 2).unwrap();
        let walls = top
            .rows
            .iter()
            .flat_map(|r| r.chars())
            .filter(|c| *c == '#')
            .count();
        let floor = top
            .rows
            .iter()
            .flat_map(|r| r.chars())
            .filter(|c| *c == '.')
            .count();
        assert!(walls >= 8 && floor >= 1, "{:?}", top.rows);
        // Линия (Кб.7в): тот же мазок по диагонали — метка кисти по прямой, одна
        // клетка на шаг.
        ui.world.build.tool = build::BuildTool::Line;
        let label = ui.world.build.label;
        step(&mut ui, vec![egui::Event::PointerMoved(at)]);
        step(&mut ui, vec![press(true)]);
        for k in 1..=6 {
            step(
                &mut ui,
                vec![egui::Event::PointerMoved(
                    at + (far - at) * (k as f32 / 6.0),
                )],
            );
        }
        step(
            &mut ui,
            vec![egui::Event::PointerButton {
                pos: far,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        step(&mut ui, Vec::new());
        let actions = ui.take_actions();
        let (line, stroke) = actions
            .iter()
            .find_map(|a| match a {
                Action::TerrainStroke { text, label } => Some((text.clone(), label.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("линия: {actions:?}"));
        assert!(stroke.contains("линия"), "{stroke}");
        let e = crate::editor::blocks_edit::entries(&line);
        let top = e[0].floors.iter().find(|f| f.level == 2).unwrap();
        let mut cells: Vec<(usize, usize)> = Vec::new();
        for (z, r) in top.rows.iter().enumerate() {
            for (x, c) in r.chars().enumerate() {
                if c == label {
                    cells.push((x, z));
                }
            }
        }
        assert!(cells.len() >= 3, "{:?}", top.rows);
        // Ни одной строки с двумя клетками рядом не по прямой: в каждой строке клеток
        // линии немного (наклонная линия, не прямоугольник).
        assert!(cells.len() < walls, "{:?}", top.rows);
        // Кб.5: Alt-щелчок — «Почему тут это?» о клетке под мышью, окно набора открылось.
        let alt = egui::Modifiers::ALT;
        for (k, pressed) in [(0, None), (1, Some(true)), (2, Some(false)), (3, None)] {
            let mut events = vec![egui::Event::ModifiersChanged(alt)];
            events.push(match pressed {
                Some(p) => egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: p,
                    modifiers: alt,
                },
                None => egui::Event::PointerMoved(at),
            });
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                time: Some(100.0 + f64::from(k) * 0.05),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |u| ui.draw(u, &level));
            out.textures_delta.clear();
        }
        let cell = ui.world.build.why.expect("почему тут это");
        // Этаж 2 выше: камера чуть наклонена, клетка под той же точкой экрана сдвинута.
        assert_eq!((cell[0], cell[1]), (6, 2), "{cell:?}");
        assert!((3..=4).contains(&cell[2]), "{cell:?}");
        assert!(ui.world.build.kit_window.is_some(), "окно набора открылось");
        assert!(
            !ui.take_actions()
                .iter()
                .any(|a| matches!(a, Action::ShapeText { .. } | Action::TerrainStroke { .. })),
            "Alt-щелчок не рисует"
        );
    }

    /// Кб.4: окно набора показывает правила с числом срабатываний, правка пишется в файл
    /// набора и перечитывает уровень, «Отменить» возвращает прошлый текст.
    #[test]
    fn kit_window_lists_rules_and_writes_the_kit() {
        let ctx = new_ctx();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let root = std::env::temp_dir().join(format!("reyvec-kit-window-{}", std::process::id()));
        std::fs::create_dir_all(root.join("наборы")).unwrap();
        let kit_path = root.join("наборы/бетонный-склад.rkit");
        let original = std::fs::read_to_string(src.join("наборы/бетонный-склад.rkit")).unwrap();
        std::fs::write(&kit_path, &original).unwrap();
        let text = std::fs::read_to_string(src.join("blocks.rspace")).unwrap();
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: &text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: &root,
            live: None,
            terrain: None,
        });
        ui.open_workspace("Мир");
        ui.world.build.on = true;
        ui.world.build.kit_window = Some(kit_window::KitWindow::open(kit_path.clone()).unwrap());
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        assert!(
            seen.iter()
                .any(|l| l.starts_with("1. ") && l.contains(" · ")),
            "правила с числом срабатываний: {seen:?}"
        );
        assert!(
            seen.iter().any(|l| l == "Этот этаж"),
            "сетки образца: {seen:?}"
        );
        let rules = |t: &str| super::super::kit_edit::rules(t);
        let n = rules(&original).len();
        ui.take_actions();
        let mut w = ui.world.build.kit_window.take().unwrap();
        ui.kit_apply(&mut w, kit_window::Edit::Move(false));
        assert_eq!(w.rule, 1);
        let moved = std::fs::read_to_string(&kit_path).unwrap();
        assert_eq!(rules(&moved)[1].name, rules(&original)[0].name);
        assert_eq!(rules(&moved).len(), n);
        assert!(
            ui.take_actions()
                .iter()
                .any(|a| matches!(a, Action::ShapeSlice(_))),
            "уровень перечитывается"
        );
        ui.kit_apply(&mut w, kit_window::Edit::Field("turns", "Mirror".into()));
        assert_eq!(
            rules(&std::fs::read_to_string(&kit_path).unwrap())[1].turns,
            reyvec_blocks::Turns::Mirror
        );
        ui.kit_apply(&mut w, kit_window::Edit::Undo);
        ui.kit_apply(&mut w, kit_window::Edit::Undo);
        assert_eq!(std::fs::read_to_string(&kit_path).unwrap(), original);
        // Кб.5: «Все случаи» для лестницы — окно уровня показывает стенд, у лестницы
        // есть случаи без правила.
        let kit = super::super::blocks_edit::parse_kit(&original).unwrap();
        w.cases = true;
        w.cases_label = kit
            .labels
            .iter()
            .position(|l| l.name == "лестница")
            .unwrap();
        ui.world.build.kit_window = Some(w);
        frame(&ctx, &mut ui, &level, Vec::new());
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        assert!(
            seen.iter().any(|l| l.starts_with("Нет правила для")),
            "случаи без правила: {seen:?}"
        );
        assert!(
            ui.take_actions().iter().any(
                |a| matches!(a, Action::ShapeCases(Some(t)) if t.contains("level: 0") && !t.contains("level: 1"))
            ),
            "стенд вместо уровня"
        );
        let mut w = ui.world.build.kit_window.take().unwrap();
        let case = super::super::blocks_cases::cases(&kit.rules().unwrap(), w.cases_label as u16)
            .unwrap()
            .into_iter()
            .find(|c| c.missing())
            .unwrap();
        ui.kit_apply(
            &mut w,
            kit_window::Edit::NewRule("лестница".into(), case.near("лестница")),
        );
        let added = rules(&std::fs::read_to_string(&kit_path).unwrap());
        assert_eq!(added.len(), n + 1);
        assert_eq!(added[n].on, "лестница");
        assert!(added[n].name.starts_with("лестница: "), "{}", added[n].name);
        // Кб.6: закрепить в углу склада опору, потом «научить»: правило в начале набора,
        // закрепление снято.
        ui.kit_apply(&mut w, kit_window::Edit::Undo);
        let cell = [0, 0, 0];
        ui.take_actions();
        ui.level_apply(
            &mut w,
            level.shape.as_ref().unwrap(),
            0,
            kit_window::LevelEdit::Pin(cell, Some(("опора".into(), 90.0))),
        );
        let pinned = ui
            .take_actions()
            .into_iter()
            .find_map(|a| match a {
                Action::ShapeText { text, commit: true } => Some(text),
                _ => None,
            })
            .expect("закрепление — шаг истории уровня");
        let entry = super::super::blocks_edit::entries(&pinned).remove(0);
        assert_eq!(entry.pinned.len(), 1);
        let lessons = super::super::blocks_cases::lessons(&kit, &entry);
        assert_eq!(lessons.len(), 1);
        let shape2 = ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: &pinned,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: &root,
            live: None,
            terrain: None,
        };
        ui.level_apply(&mut w, &shape2, 0, kit_window::LevelEdit::Teach(lessons));
        let taught = rules(&std::fs::read_to_string(&kit_path).unwrap());
        assert_eq!(taught.len(), n + 1);
        assert!(taught[0].name.contains("по примеру"), "{}", taught[0].name);
        assert_eq!(taught[0].place[0].piece, "опора");
        let level_now = ui
            .take_actions()
            .into_iter()
            .find_map(|a| match a {
                Action::ShapeText { text, commit: true } => Some(text),
                _ => None,
            })
            .expect("закрепления сняты");
        assert!(
            super::super::blocks_edit::entries(&level_now)[0]
                .pinned
                .is_empty()
        );
        // Закрыли окно — окно уровня снова показывает уровень.
        frame(&ctx, &mut ui, &level, Vec::new());
        assert!(
            ui.take_actions()
                .iter()
                .any(|a| matches!(a, Action::ShapeCases(None))),
            "уровень вместо стенда"
        );
        let _ = std::fs::remove_dir_all(&root);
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: "(format: \"reyvec-space\", version: 1, materials: [(name: \"пол\")], objects: [\
                   (name: \"пол\", shape: Box(size: (4, 0.1, 4))),\
                   (name: \"дверь 1\", shape: Box(size: (1, 2, 0.1)), door: (by: Slide))])",
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: &root,
            live: None,
            terrain: None,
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
    fn switch_to_shapes_does_not_flash_level() {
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text: "(format: \"reyvec-shape\", version: 1, shape: Sphere(radius: 0.3))",
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        ui.open_workspace("Мир");
        frame(&ctx, &mut ui, &level, Vec::new());
        assert!(ui.viewport().is_some(), "в «Мире» уровень на месте");
        ui.open_workspace(SHAPES_WORKSPACE);
        frame(&ctx, &mut ui, &level, Vec::new());
        assert!(
            ui.viewport().is_none() && ui.scene_hidden(),
            "уровень мелькнул"
        );
        // Следующий кадр: уровень отложен, в «Формах» без модели — список моделей.
        let mut files = info(None, PlayState::Edit);
        files.shapes_side = true;
        frame(&ctx, &mut ui, &files, Vec::new());
        assert!(ui.viewport().is_none() && ui.scene_hidden());
    }

    /// Ctrl+Z и Delete во вкладках со своей историей («Сюжет», «Данные», «Интерфейс») не
    /// уходят в сцену, которой там не видно; меню «Правка» там про саму вкладку.
    #[test]
    fn story_keys_do_not_touch_scene() {
        let file = SceneFile::parse(reyvec_scene::EXAMPLE).unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        for ws in TOOLS {
            ui.open_workspace(ws);
            let z = key(egui::Key::Z, egui::Modifiers::COMMAND);
            let del = key(egui::Key::Delete, egui::Modifiers::NONE);
            frame(
                &ctx,
                &mut ui,
                &info(Some(&file), PlayState::Edit),
                vec![z, del],
            );
            assert!(ui.take_actions().is_empty(), "{ws}");
            let h = ui.tool(ws).unwrap().history();
            assert_eq!(h, tab::Undo::default(), "{ws}: своя пустая история");
        }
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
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
        ui.world.shape_selected = vec![1];
        let f = key(egui::Key::F, egui::Modifiers::NONE);
        frame(&ctx, &mut ui, &shape_info, vec![f]);
        assert!(
            ui.take_actions()
                .contains(&Action::ShapeCamera(ShapeCam::Focus(vec![1])))
        );
        ui.shape_command(text, PartCmd::Duplicate);
        assert_eq!(ui.world.shape_selected, vec![2]);
        let Some(Action::ShapeText { text: t, commit }) = ui.take_actions().pop() else {
            panic!("нет правки");
        };
        assert!(commit && t.matches("Box(").count() == 2, "{t}");
        ui.world.shape_selected = vec![1];
        ui.shape_command(text, PartCmd::Up);
        assert_eq!(ui.world.shape_selected, vec![0]);
        ui.take_actions();
        ui.world.shape_selected = vec![0];
        ui.shape_command(text, PartCmd::Up);
        assert!(ui.take_actions().is_empty(), "первую выше не поднять");
    }

    /// Фб.4, «Тяни и прилипай»: в «Формах» «+ Точка» ставит точку крепления на модель,
    /// её кружок тянут мышью; в уровне модель, которую тянут из «Ассетов» к точке
    /// домика, встаёт на эту точку (`on: (…)`).
    #[test]
    fn sockets_are_added_dragged_and_catch_dropped_details() {
        use glam::Vec3;
        let camera =
            reyvec_sdf::Camera3D::looking_at(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 0.5, 0.0));
        let screen_of = |vp: Rect, p: Vec3| {
            let n = camera.project(p, vp.width() / vp.height()).unwrap();
            Pos2::new(
                vp.left() + (n.x * 0.5 + 0.5) * vp.width(),
                vp.top() + (0.5 - n.y * 0.5) * vp.height(),
            )
        };
        let shape = |text: &'static str, scene: bool, root: &'static Path| ShapeInfo {
            name: "домик",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene,
            root,
            live: None,
            terrain: None,
        };
        // «Формы»: новая точка — на поверхности модели посреди окна.
        let model: &'static str = "(\n    format: \"reyvec-shape\",\n    version: 1,\n    shape: Move(at: (0.0, 0.5, 0.0), shape: Box(size: (1.0, 1.0, 1.0))),\n)\n";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut info_m = info(None, PlayState::Edit);
        info_m.shape = Some(shape(model, false, Path::new(".")));
        frame(&ctx, &mut ui, &info_m, Vec::new());
        frame(&ctx, &mut ui, &info_m, Vec::new());
        let vp = ui.viewport().expect("окно подставки");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |u| ui.add_socket(u, info_m.shape.as_ref().unwrap()));
        let Some(Action::ShapeText { text, commit: true }) = ui.take_actions().pop() else {
            panic!("нет новой точки");
        };
        let added = crate::editor::socket_edit::sockets(&text);
        let p = added["точка"].at;
        assert!((p[2] - 0.5).abs() < 0.02, "точка на передней грани: {p:?}");
        assert_eq!(ui.world.sockets.selected.as_deref(), Some("точка"));
        // Кружок точки тянут вправо: точка едет по грани, правка без записи в историю.
        let text: &'static str = Box::leak(text.into_boxed_str());
        info_m.shape = Some(shape(text, false, Path::new(".")));
        frame(&ctx, &mut ui, &info_m, Vec::new());
        let dot = screen_of(vp, Vec3::from(p));
        frame(&ctx, &mut ui, &info_m, pointer(dot, Some(true)));
        for k in 1..=4 {
            frame(
                &ctx,
                &mut ui,
                &info_m,
                pointer(dot + vec2(10.0 * k as f32, 0.0), None),
            );
        }
        let moved = ui.take_actions().into_iter().rev().find_map(|a| match a {
            Action::ShapeText {
                text,
                commit: false,
            } => Some(text),
            _ => None,
        });
        let moved = crate::editor::socket_edit::sockets(&moved.expect("точку тянут"));
        assert!(moved["точка"].at[0] > p[0] + 0.05, "{:?}", moved["точка"]);
        frame(
            &ctx,
            &mut ui,
            &info_m,
            pointer(dot + vec2(40.0, 0.0), Some(false)),
        );
        frame(&ctx, &mut ui, &info_m, Vec::new());
        assert!(ui.take_actions().contains(&Action::EndEdit));

        // Уровень: дверь из «Ассетов» отпускают у точки «дверь» первого домика.
        let root: &'static Path = Box::leak(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../scenes/3d")
                .into_boxed_path(),
        );
        let level: &'static str = Box::leak(
            std::fs::read_to_string(root.join("sockets.rspace"))
                .unwrap()
                .into_boxed_str(),
        );
        let target = crate::editor::socket_edit::scene_sockets(level, root)
            .into_iter()
            .find(|p| p.socket == "дверь")
            .unwrap();
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut info_l = info(None, PlayState::Edit);
        info_l.shape = Some(shape(level, true, root));
        frame(&ctx, &mut ui, &info_l, Vec::new());
        frame(&ctx, &mut ui, &info_l, Vec::new());
        let vp = ui.viewport().expect("окно уровня");
        let near = screen_of(vp, target.at) + vec2(12.0, -8.0);
        let door = crate::editor::assets::AssetFile(root.join("models/детали/дверь.rshape"));
        egui::DragAndDrop::set_payload(&ctx, door);
        frame(&ctx, &mut ui, &info_l, pointer(near, None));
        frame(&ctx, &mut ui, &info_l, pointer(near, Some(false)));
        let dropped = ui.take_actions().into_iter().find_map(|a| match a {
            Action::ShapeText { text, commit: true } => Some(text),
            _ => None,
        });
        let dropped = dropped.expect("деталь встала");
        let objects: Vec<_> = crate::editor::space_edit::objects(&dropped)
            .into_iter()
            .flatten()
            .collect();
        let last = objects.last().unwrap();
        let on = last.on.as_ref().expect("деталь на точке");
        assert_eq!(
            (on.object.as_str(), on.socket.as_str()),
            (target.object.as_str(), "дверь")
        );
        assert_eq!(last.at, [0.0; 3]);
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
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
            ui.world.gizmo_mode,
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
        assert_eq!(ui.world.gizmo_mode, GizmoMode::Turn);
    }

    /// Ур.2: в уровне 3D щелчок выбирает предмет целиком, двойной — деталь внутри.
    #[test]
    fn click_in_level_selects_the_whole_object() {
        let text = "(format: \"reyvec-space\", version: 1, camera: (eye: (0.0, 0.0, 3.0), look_at: (0.0, 0.0, 0.0)), \
                    materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], objects: [\
                    (name: \"башня\", material: \"м\", shape: Union(shapes: [Sphere(radius: 0.3), Move(at: (30.0, 0.0, 0.0), shape: Sphere(radius: 0.1))]))])";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        let mut camera =
            reyvec_sdf::Camera3D::looking_at(glam::Vec3::new(0.0, 0.0, 3.0), glam::Vec3::ZERO);
        camera.far = 100.0;
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &level, Vec::new());
        let mid = ui.viewport().unwrap().center();
        frame(&ctx, &mut ui, &level, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &level, pointer(mid, Some(false)));
        assert_eq!(ui.world.shape_selected, vec![0], "башня целиком");
        // Второй щелчок сразу же — двойной: деталь внутри башни.
        frame(&ctx, &mut ui, &level, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &level, pointer(mid, Some(false)));
        assert_eq!(ui.world.shape_selected, vec![0, 0], "двойной щелчок — шар");
        // Ур.3: меню предмета 3D — те же действия, что у предмета 2D.
        let right = |pressed| egui::Event::PointerButton {
            pos: mid,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            &mut ui,
            &level,
            vec![egui::Event::PointerMoved(mid), right(true)],
        );
        frame(&ctx, &mut ui, &level, vec![right(false)]);
        let seen = labels(&ctx, &mut ui, &level);
        for want in ["Копировать", "Вырезать", "Скрыть в редакторе", "Закрепить"]
        {
            assert!(
                seen.iter().any(|l| l.starts_with(want)),
                "нет «{want}»: {seen:?}"
            );
        }
        assert_eq!(
            ui.world.shape_selected,
            vec![0],
            "правая кнопка — предмет целиком"
        );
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        // Середина экрана — шар (камера смотрит на него).
        let mid = ui.viewport().unwrap().center();
        assert!(ui.viewport().unwrap().contains(mid));
        ui.world.shape_selected = vec![1];
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert_eq!(ui.world.shape_selected, vec![0]);
        // Щелчок мимо модели — выбрана вся модель.
        let empty = ui.viewport().unwrap().left_bottom() + vec2(20.0, -20.0);
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(empty, Some(false)));
        assert!(ui.world.shape_selected.is_empty());
        // Закреплённый шар щелчком не выбирается.
        ui.world.shape_locked.insert(vec![0]);
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert!(ui.world.shape_selected.is_empty());
        ui.world.shape_locked.clear();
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
        assert_eq!(ui.world.shape_menu, Some(vec![0]));
        assert_eq!(ui.world.shape_selected, vec![0]);
        ui.world.shape_menu = None;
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: false,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let mid = ui.viewport().unwrap().center();
        // Щелчок по глине выбирает её, пока она не выбрана.
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert_eq!(ui.world.shape_selected, vec![0]);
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
        assert_eq!(ui.world.shape_selected, vec![0]);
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
        assert!(ui.world.shape_selected.is_empty());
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
            grid: 0.01,
            others: Vec::new(),
            angle: 15.0,
            size: 0.05,
            axis: None,
            surface: false,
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
        // Уровень 3D (Жн.27): с Ctrl предмет встаёт по сетке 25 см.
        let mut g = drag(Handle::Move(0), vec2(1.0, 0.0), vec2(37.0, 0.0));
        g.grid = 0.25;
        let t = g.edit(&part, true).unwrap();
        assert!(t.contains("Move(at: (0.25, 0.0, 0.0), shape: Box"), "{t}");
        let t = g.edit(&part, false).unwrap();
        assert!(t.contains("Move(at: (0.37, 0.0, 0.0), shape: Box"), "{t}");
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        ui.take_actions();
        ui.world.shape_selected = vec![0];
        frame(&ctx, &mut ui, &shape_info, vec![egui::Event::Copy]);
        assert!(ui.take_actions().is_empty(), "копия файл не меняет");
        assert!(ui.world.shape_clipboard.is_some(), "скопировано");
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
        assert_eq!(ui.world.shape_selected, vec![1]);
        let file: reyvec_space::space_file::SpaceFile = ron::from_str(&pasted).unwrap();
        assert_eq!(file.objects.len(), 3);
        // Вырезать — копия в буфере, предмета в файле нет.
        ui.world.shape_selected = vec![1];
        frame(&ctx, &mut ui, &shape_info, vec![egui::Event::Cut]);
        let cut = match ui.take_actions().as_slice() {
            [Action::ShapeText { text, .. }] => text.clone(),
            other => panic!("{other:?}"),
        };
        assert!(!cut.contains("\"шар\""));
        assert!(
            ui.world
                .shape_clipboard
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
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
        assert!(ui.world.shape_selected.is_empty(), "в игре не выбирают");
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: cam,
            shift: [0.0; 3],
            error: None,
            text: &text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        // Раскладка окна устанавливается за пару кадров.
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let at = ui.viewport().expect("окно сцены").center();
        // Щелчок по кружку лампы выбирает её.
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(at, Some(false)));
        assert_eq!(ui.world.space.lamp(), Some(0));
        assert!(ui.world.shape_selected.is_empty());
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
            .unwrap_or_else(|| panic!("лампа не сдвинулась: {acts:?} {:?}", ui.world.space.lamp()));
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
        assert_eq!(ui.world.space.lamp(), None);
    }

    /// Ур.2: Ctrl + щелчок добавляет предмет уровня к выбранным, стрелка двигает всех,
    /// рамка мышью выбирает всех внутри, Delete убирает всех.
    /// Ур.14: окно «История правок» показывает все шаги, щелчок по «Началу» отменяет все.
    #[test]
    fn history_window_lists_and_jumps() {
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        level.can_undo = true;
        level.history = (vec!["сдвиг «а»", "поворот «б»"], vec!["удаление «в»"]);
        ui.history_open = true;
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        for want in [
            "Начало (как открыли)",
            "сдвиг «а»",
            "поворот «б»",
            "удаление «в»",
        ] {
            assert!(
                seen.iter().any(|l| l.contains(want)),
                "нет «{want}»: {seen:?}"
            );
        }
        ui.take_actions();
        let (done, undone) = &level.history;
        let mut jump = None;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            jump = history_rows(ui, done, undone);
        });
        assert_eq!(jump, None, "без щелчка никуда");
    }

    #[test]
    fn local_axis_move_and_surface_settle() {
        // Плита-пол сверху на y = 0 и шар, висящий над ней в стороне.
        let text = "(format: \"reyvec-space\", version: 1, materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], objects: [\
                    (name: \"пол\", material: \"м\", at: (0.0, -0.5, 0.0), shape: Box(size: (10.0, 1.0, 10.0))),\
                    (name: \"шар\", material: \"м\", at: (0.0, 2.0, 0.0), turn: (0.0, 90.0, 0.0), shape: Sphere(radius: 0.5))])";
        let root = shape_edit::parse(text).unwrap();
        let part = root.at(&[1]).unwrap();
        let mut g = GizmoDrag {
            handle: Handle::Move(0),
            path: vec![1],
            text: text.to_owned(),
            start: GizmoStart {
                at: [0.0, 2.0, 0.0],
                turn: [0.0, 90.0, 0.0],
                scale: 1.0,
            },
            dir: vec2(1.0, 0.0),
            px_per_unit: 100.0,
            origin: pos2(0.0, 0.0),
            pointer: pos2(0.0, 0.0),
            moved: vec2(100.0, 0.0),
            grid: 0.25,
            others: Vec::new(),
            angle: 15.0,
            size: 0.05,
            axis: Some([0.0, 0.0, -1.0]),
            surface: false,
        };
        // Своя ось X повёрнутого шара смотрит в мировую -Z: метр по ней — z = -1.
        let t = g.edit(part, false).unwrap();
        assert!(t.contains("at: (0.0, 2.0, -1.0)"), "{t}");
        // На поверхность: шар садится на пол низом (центр на 0.5).
        g.surface = true;
        let t = g.settle_all(t, &[]);
        assert!(t.contains("at: (0.0, 0.5, -1.0)"), "{t}");
        // Стрелка Y в осях мира не сажает: подняли — висит.
        g.axis = None;
        g.handle = Handle::Move(1);
        let up = g.edit(part, false).unwrap();
        assert_eq!(g.settle_all(up.clone(), &[]), up);
    }

    #[test]
    fn level_selects_many_moves_and_deletes_them() {
        let text = "(format: \"reyvec-space\", version: 1, camera: (eye: (0.0, 0.0, 3.0), look_at: (0.0, 0.0, 0.0)), \
                    materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], objects: [\
                    (name: \"а\", material: \"м\", at: (-0.6, 0.0, 0.0), shape: Sphere(radius: 0.2)),\
                    (name: \"б\", material: \"м\", at: (0.0, 0.0, 0.0), shape: Sphere(radius: 0.2)),\
                    (name: \"в\", material: \"м\", at: (0.6, 0.0, 0.0), shape: Sphere(radius: 0.2))])";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        let mut camera =
            reyvec_sdf::Camera3D::looking_at(glam::Vec3::new(0.0, 0.0, 3.0), glam::Vec3::ZERO);
        camera.far = 100.0;
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: false,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera,
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        let ctrl = |ui: &mut EditorUi, mut events: Vec<egui::Event>| {
            events.insert(0, egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
            frame(&ctx, ui, &level, events);
            frame(
                &ctx,
                ui,
                &level,
                vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
            );
        };
        frame(&ctx, &mut ui, &level, Vec::new());
        let screen = ui.viewport().unwrap();
        let aspect = screen.width() / screen.height();
        let at = |x: f32| {
            let n = camera
                .project(glam::Vec3::new(x, 0.0, 0.0), aspect)
                .unwrap();
            pos2(
                screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                screen.top() + (0.5 - n.y * 0.5) * screen.height(),
            )
        };
        frame(&ctx, &mut ui, &level, pointer(at(0.0), Some(true)));
        frame(&ctx, &mut ui, &level, pointer(at(0.0), Some(false)));
        assert_eq!(ui.world.shape_selected, vec![1]);
        // Ждём, пока второй щелчок не станет двойным.
        for _ in 0..40 {
            frame(&ctx, &mut ui, &level, Vec::new());
        }
        ctrl(&mut ui, pointer(at(-0.6), Some(true)));
        ctrl(&mut ui, pointer(at(-0.6), Some(false)));
        assert_eq!(ui.world.shape_selected, vec![1]);
        assert_eq!(ui.world.shape_more, vec![vec![0]]);
        // Стрелка X главного предмета: «а» едет вместе с «б».
        let g = GizmoDrag {
            handle: Handle::Move(0),
            path: vec![1],
            text: text.to_owned(),
            start: GizmoStart {
                at: [0.0; 3],
                turn: [0.0; 3],
                scale: 1.0,
            },
            dir: vec2(1.0, 0.0),
            px_per_unit: 100.0,
            origin: at(0.0),
            pointer: at(0.0),
            moved: vec2(50.0, 0.0),
            grid: 0.25,
            others: vec![(vec![0], [-0.6, 0.0, 0.0])],
            angle: 15.0,
            size: 0.05,
            axis: None,
            surface: false,
        };
        let root = shape_edit::parse(text).unwrap();
        let moved = g
            .edit(root.at(&[1]).unwrap(), false)
            .and_then(|t| g.carry(t))
            .unwrap();
        assert!(moved.contains("at: (-0.1, 0.0, 0.0)"), "{moved}");
        assert!(moved.contains("at: (0.5, 0.0, 0.0)"), "{moved}");
        // Рамка с пустого места над всеми тремя.
        let from = at(-1.2) + vec2(0.0, -60.0);
        let to = at(1.2) + vec2(0.0, 60.0);
        frame(&ctx, &mut ui, &level, pointer(from, Some(true)));
        for k in 1..=5 {
            let p = from + (to - from) * (k as f32 / 5.0);
            frame(&ctx, &mut ui, &level, pointer(p, None));
        }
        frame(&ctx, &mut ui, &level, pointer(to, Some(false)));
        let mut all = ui.world.shape_more.clone();
        all.push(ui.world.shape_selected.clone());
        all.sort();
        assert_eq!(all, vec![vec![0], vec![1], vec![2]]);
        ui.take_actions();
        frame(
            &ctx,
            &mut ui,
            &level,
            vec![key(egui::Key::Delete, egui::Modifiers::NONE)],
        );
        let Some(Action::ShapeText {
            text: t,
            commit: true,
        }) = ui.take_actions().pop()
        else {
            panic!("не убрались");
        };
        let file = crate::editor::shapes::read_space(&t).expect("сцена читается");
        assert!(file.objects.is_empty(), "{t}");
    }

    /// Ур.6: выравнивание и ровные промежутки предметов уровня.
    #[test]
    fn arrange3_aligns_and_spreads() {
        use glam::Vec3;
        let item = |i: usize, x: f32, w: f32| {
            (
                vec![i],
                Vec3::new(x - w, 0.0, 0.0),
                Vec3::new(x + w, 1.0, 0.0),
                [f64::from(x), 0.5, 0.0],
            )
        };
        let items = [item(0, 0.0, 0.5), item(1, 3.0, 0.25), item(2, 10.0, 1.0)];
        let left = arrange3(&items, Align3::Min(0));
        assert_eq!(left[1].1[0], 0.25 - 0.5 + 0.0, "{left:?}");
        let right = arrange3(&items, Align3::Max(0));
        assert_eq!(right[0].1[0], 10.5);
        // Промежутки: всего 11,5 м, предметы 3,5 м — по 4 м между ними.
        let spread = arrange3(&items, Align3::Spread(0));
        assert_eq!(spread[0].1[0], 0.0);
        assert_eq!(spread[1].1[0], 4.75);
        assert_eq!(spread[2].1[0], 10.0);
        assert!(arrange3(&items[..1], Align3::Mid(0)).is_empty());
    }

    /// Ур.5: Ctrl+3 запоминает вид камеры уровня, 3 — возвращает к нему.
    #[test]
    fn level_camera_bookmarks_keys() {
        let text = "(format: \"reyvec-space\", version: 1, materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], \
                    objects: [(name: \"а\", material: \"м\", shape: Sphere(radius: 0.2))])";
        let ctx = new_ctx();
        let mut ui = EditorUi::new(None);
        let mut level = info(None, PlayState::Edit);
        level.shape = Some(ShapeInfo {
            name: "уровень",
            spin: false,
            free: true,
            hidden: &[],
            scale: reyvec_gpu::SpaceScale::Full,
            triangles: false,
            post_aa: false,
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &level, Vec::new());
        ui.take_actions();
        frame(
            &ctx,
            &mut ui,
            &level,
            vec![key(egui::Key::Num3, egui::Modifiers::COMMAND)],
        );
        assert!(
            ui.take_actions()
                .contains(&Action::ShapeCamera(ShapeCam::Mark(2)))
        );
        frame(
            &ctx,
            &mut ui,
            &level,
            vec![key(egui::Key::Num3, egui::Modifiers::NONE)],
        );
        assert!(
            ui.take_actions()
                .contains(&Action::ShapeCamera(ShapeCam::Recall(2)))
        );
    }

    /// Ур.4: End ставит предмет уровня низом на пол под ним; полоса привязок есть.
    #[test]
    fn end_drops_level_object_to_the_floor() {
        let text = "(format: \"reyvec-space\", version: 1, camera: (eye: (0.0, 2.0, 6.0), look_at: (0.0, 0.0, 0.0)), \
                    materials: [(name: \"м\", color: (1.0, 1.0, 1.0))], objects: [\
                    (name: \"пол\", material: \"м\", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),\
                    (name: \"ящик\", material: \"м\", at: (0.0, 2.0, 0.0), shape: Box(size: (0.5, 0.5, 0.5)))])";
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: reyvec_sdf::Camera3D::default(),
            shift: [0.0; 3],
            error: None,
            text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &level, Vec::new());
        let seen = labels(&ctx, &mut ui, &level);
        // Привязки — значками с числами шагов (Ур.8).
        for want in ["25 см", "15°", "5%"] {
            assert!(seen.iter().any(|l| l == want), "нет «{want}»: {seen:?}");
        }
        ui.world.shape_selected = vec![1];
        frame(
            &ctx,
            &mut ui,
            &level,
            vec![key(egui::Key::End, egui::Modifiers::NONE)],
        );
        let Some(Action::ShapeText { text: t, .. }) = ui.take_actions().pop() else {
            panic!("ящик не опустился");
        };
        let file = crate::editor::shapes::read_space(&t).expect("сцена читается");
        let y = file.objects[1].at[1];
        assert!(
            (y - 0.25).abs() < 0.01,
            "ящик стоит на полу серединой на 25 см: {y} {t}"
        );
    }

    /// Ур.3: модель из файла и герой — строки в иерархии и значки в окне: щелчок выбирает,
    /// протяжка двигает по полу, Delete убирает модель.
    #[test]
    fn scene_meshes_and_hero_are_in_hierarchy_and_move() {
        let cam = reyvec_sdf::Camera3D::default();
        let (o, d) = cam.ray([0.0, 0.0], 1.0);
        let at = o + d * 3.0;
        let text = format!(
            r##"(format: "reyvec-space", version: 1,
    materials: [(name: "серый", color: "#808080")],
    hero: (at: (40.0, 0.0, 0.0)),
    meshes: [(name: "страж", mesh: Model(file: "m.glb"), at: ({}, {}, {}))],
    objects: [(name: "ящик", material: "серый", at: (-40.0, 0.0, 0.0), shape: Box(size: (0.2, 0.2, 0.2)))],
)"##,
            at.x, at.y, at.z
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
            fsr1: false,
            occlusion: true,
            in_view: true,
            passes: &[],
            camera: cam,
            shift: [0.0; 3],
            error: None,
            text: &text,
            preview: &NO_PREVIEW,
            state: "",
            cost: None,
            scene: true,
            root: std::path::Path::new("."),
            live: None,
            terrain: None,
        });
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let seen = labels(&ctx, &mut ui, &shape_info);
        for want in ["Модели", "страж", "Герой"] {
            assert!(
                seen.iter().any(|l| l.trim() == want),
                "нет «{want}»: {seen:?}"
            );
        }
        assert!(seen.iter().any(|l| l.starts_with("ящик")), "{seen:?}");
        // Поиск в иерархии оставляет только подходящее.
        ui.world.shape_search = "стр".into();
        let seen = labels(&ctx, &mut ui, &shape_info);
        assert!(seen.iter().any(|l| l.trim() == "страж"), "{seen:?}");
        assert!(!seen.iter().any(|l| l.starts_with("ящик")), "{seen:?}");
        assert!(!seen.iter().any(|l| l.trim() == "Герой"), "{seen:?}");
        ui.world.shape_search.clear();
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let mid = ui.viewport().expect("окно сцены").center();
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(false)));
        assert_eq!(ui.world.space.mark, Some(space::Mark::Mesh(0)));
        ui.take_actions();
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        frame(&ctx, &mut ui, &shape_info, Vec::new());
        let mid = ui.viewport().expect("окно сцены").center();
        frame(&ctx, &mut ui, &shape_info, pointer(mid, Some(true)));
        for k in 1..=6 {
            frame(
                &ctx,
                &mut ui,
                &shape_info,
                pointer(mid + vec2(10.0 * k as f32, 0.0), None),
            );
        }
        frame(
            &ctx,
            &mut ui,
            &shape_info,
            pointer(mid + vec2(60.0, 0.0), Some(false)),
        );
        let moved = ui
            .take_actions()
            .into_iter()
            .rev()
            .find_map(|a| match a {
                Action::ShapeText { text, .. } => Some(text),
                _ => None,
            })
            .expect("модель не сдвинулась");
        let m = &crate::editor::space_edit::meshes(&moved)[0];
        let now = glam::Vec3::from(m.as_ref().unwrap().at);
        assert!(now.x > at.x + 0.05, "{now} {at}");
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
            panic!("модель не убралась");
        };
        assert!(crate::editor::space_edit::meshes(&t).is_empty());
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
        ui.world.selected = Some(vec![0]);
        let empty = vp.left_top() + vec2(4.0, 4.0);
        frame(&ctx, &mut ui, &info, pointer(empty, Some(true)));
        frame(&ctx, &mut ui, &info, pointer(empty, Some(false)));
        let picked = geom::pick(&placed, view.to_scene(empty), false);
        assert_eq!(ui.world.selected, picked);
        frame(&ctx, &mut ui, &info, pointer(origin, Some(true)));
        frame(&ctx, &mut ui, &info, pointer(origin, Some(false)));
        let at_hero = geom::pick(&placed, view.to_scene(origin), false);
        assert!(at_hero.is_some());
        assert_eq!(ui.world.selected, at_hero);
        ui.take_actions();

        // Стрелка x: тянем на 100 точек вправо.
        ui.world.selected = Some(vec![hero]);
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
        assert_eq!(ui.world.vp.tool, Tool::Rotate);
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
            ui.world.selected = Some(vec![i]);
            frame(&ctx, &mut ui, &info, Vec::new());
        }
        ui.world.selected = None;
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
        assert_eq!(ui.world.vp.tool, Tool::Measure);
        ui.world.ruler = Some(([0.0, 0.0], [0.3, 0.4]));
        ui.world.pinned = Some(vec![0]);
        ui.select(Some(vec![1]));
        frame(&ctx, &mut ui, &info, Vec::new());
        assert_eq!(ui.world.pinned, Some(vec![0]));
        ui.structure_changed();
        assert!(ui.world.pinned.is_none() && ui.world.more.is_empty());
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
        ui.world.selected = Some(vec![1]);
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
        assert_eq!(
            ui.world.renaming.as_ref().map(|r| r.0.clone()),
            Some(vec![1])
        );
        ui.world.renaming = None;
        ui.world.search = "нога".into();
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
        ui.world.selected = Some(vec![hero]);
        ui.world.open.insert(vec![hero]);
        // Один предмет скрыт, другой закреплён: в иерархии видны глаз и замок.
        let hidden: HashSet<Vec<usize>> = [vec![4]].into();
        ui.world.locked.insert(vec![5]);
        let (w, h) = (1600usize, 900usize);
        let mut textures: HashMap<egui::TextureId, (usize, usize, Vec<Color32>)> = HashMap::new();
        // Время только растёт: egui считает по нему анимации и частоту кадров.
        let mut clock = 0.0f64;
        // Мир, Мир во время игры, Ассеты, Сюжет, Логика и Мир с раскрытым меню «ReyVec → Вид».
        // Стеллаж склада для «Форм» (М.3): выбрана коробка ящика.
        let rack =
            std::fs::read_to_string(root.join("scenes/3d/models/склад/стеллаж.rshape")).unwrap();
        // Цена стеллажа (М.7) для карточки «Цена модели».
        let rack_cost = crate::editor::cost::measure(
            &reyvec_sdf::shape_model::ModelFile::parse(&rack)
                .unwrap()
                .shape,
        );
        let at = |name: &str| WORKSPACES.iter().position(|w| w.name == name).unwrap();
        for (ws, play, menu, shape) in [
            (START_WORKSPACE, PlayState::Edit, false, false),
            (START_WORKSPACE, PlayState::Playing, false, false),
            (at(DATA_WORKSPACE), PlayState::Edit, false, false),
            (at(ASSETS_WORKSPACE), PlayState::Edit, false, false),
            (at(STORY_WORKSPACE), PlayState::Edit, false, false),
            // «Сюжет» ещё дважды: задание и персонаж (вид заметок, Сю.2).
            (at(STORY_WORKSPACE), PlayState::Paused, false, false),
            (at(STORY_WORKSPACE), PlayState::Playing, false, false),
            (at(LOGIC_WORKSPACE), PlayState::Edit, false, false),
            (at(UI_WORKSPACE), PlayState::Edit, false, false),
            // Пауза в «Мире» снимается с профайлером внизу: широкая панель, много колонок.
            (START_WORKSPACE, PlayState::Paused, false, false),
            (START_WORKSPACE, PlayState::Edit, true, false),
            (at(SHAPES_WORKSPACE), PlayState::Edit, false, true),
        ] {
            ui.world.shape_selected = vec![3, 0];
            // «Формы» — с ручками размера по осям у выбранной части (М.4г).
            ui.world.gizmo_mode = GizmoMode::Size;
            if play == PlayState::Paused {
                docks::show(&mut ui.docks[ws], Tab::Profiler);
            }
            // Пауза — заодно режим «Физика» со сводкой, игра — «Контуры» с метками.
            ui.world.ov.mode = match play {
                PlayState::Edit => ViewMode::Lit,
                PlayState::Paused => ViewMode::Physics,
                PlayState::Playing => ViewMode::Outlines,
            };
            ui.world.ov.show.stats = play != PlayState::Edit;
            ui.world.ov.show.lights = play == PlayState::Playing;
            ui.world.ov.show.bones = play == PlayState::Playing;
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
            ui.world.selected = Some(vec![pick]);
            // В первой картинке выбраны ещё две монеты: видна полоса выравнивания.
            ui.world.more = if ws == START_WORKSPACE && play == PlayState::Edit && !menu {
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
            if WORKSPACES[ws].name == ASSETS_WORKSPACE {
                // Проводник «Ассетов» (Э.1): модели цеха плитками с миниатюрами, выбран
                // конвейер — справа его крупная миниатюра и в какой сцене он используется.
                let dir = root.join("scenes/3d/models/завод");
                ui.explorer.go(dir.clone());
                ui.explorer.view = super::super::explorer::ViewKind::Tiles;
                ui.explorer.selected = vec![dir.join("конвейер.rshape")];
            }
            if WORKSPACES[ws].name == STORY_WORKSPACE {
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
                } else {
                    ui.story.preview_sheet();
                }
            }
            if WORKSPACES[ws].name == BUILD_WORKSPACE {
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
                    fsr1: false,
                    occlusion: true,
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
                    state: "",
                    cost: Some(rack_cost.clone()),
                    scene: false,
                    root: std::path::Path::new("."),
                    live: None,
                    terrain: None,
                });
                info.shapes_side = true;
            }
            let mut out = None;
            // Ассетам дать время: миниатюры снимаются в своём потоке.
            let assets = WORKSPACES[ws].name == ASSETS_WORKSPACE;
            let frames: u32 = if assets { 40 } else { 12 };
            for frame in 0..frames {
                if assets {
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
            } else if WORKSPACES[ws].name == STORY_WORKSPACE {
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
