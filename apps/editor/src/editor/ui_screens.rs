//! Пространство «Интерфейс» (шаг И.5а, `docs/game-ui.md`): экраны игры из папки `ui/`
//! проекта.
//!
//! Слева — файлы `.rui`, экраны выбранного файла и дерево его блоков. Посередине — сам
//! экран, нарисованный движком поверх сцены, как в игре (тот же проход «интерфейс», те же
//! буквы). Щелчок по экрану выбирает блок под мышью, выбранный обведён. Справа — свойства
//! выбранного блока и откуда взялось каждое (стиль с файлом и строкой или сам блок).
//! Файлы перечитываются, когда меняются: правка в VS Code сразу видна здесь.
//!
//! Экран показан отдельно от уровня: на ровном фоне, в рамке выбранного размера окна
//! (16:9, 4:3, телефон…). Галочка «Уровень позади» возвращает уровень под экран.
//!
//! Правка мышью (И.5б): в «Свойствах элемента» текст, цвета, шрифт, отступ, скругление,
//! размер и прозрачность блока. Меняется свой модификатор блока в файле
//! ([`reyvec_ui::edit`]) — одна строка, остальное как было; «✕» убирает своё значение, и
//! снова видно значение из стиля. «Отменить» возвращает файл, каким он был до правки.
//!
//! Компоновка как в Figma (И.11в, И.11д): над экраном — вкладки открытых файлов с
//! видимым экраном («demo.rui · Main»), крестик закрывает (правки и так уже записаны).
//! Слева панель «Экран»: в строке вкладки справа значки «Открыть» (окно с файлами экранов
//! проекта и экранами в каждом, стандартная папка `ui/`), «Создать», «Импорт» (файлы
//! экранов из другого проекта со стилями и темами — в `ui/`) и «Добавить блок»
//! (библиотека). Ниже — дерево блоков, как дерево папок в «Ассетах»: значок вида, имя,
//! справа глаз (спрятать в редакторе) и замок (не выбирать щелчком по экрану); правая
//! кнопка — «Фокус», «Переименовать» (`.id`), «Удалить». Справа сверху — свойства
//! выбранного блока, снизу — «Настройки просмотра»: размер окна игры, тема, язык, уровень
//! позади. Кнопки — значки с названием при наведении.
//!
//! Строение экрана мышкой (И.11б): «Добавить блок» — библиотека блоков (простые и готовые
//! наборы); щелчок ставит блок внутрь выбранного столбца или после выбранного блока, а
//! можно перетащить его на строку дерева или прямо на экран. Строки дерева и блоки на
//! экране тоже перетаскиваются: верх строки — перед блоком, низ — после, середина
//! столбца — внутрь. У выбранного блока — «Копия», «Выше», «Ниже», «Убрать». «+ Файл» и
//! «+ Экран» начинают с пустого. Файл меняется строками ([`reyvec_ui::edit`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reyvec_text::GlyphAtlas;
use reyvec_ui::edit::Place;
use reyvec_ui::model::{Element, Kind};
use reyvec_ui::{QuadKind, Texts, UiAction, UiDraw, UiEvent, UiKey, UiScreen};

use super::explorer::{Glyph, chevron, named_icon};
use super::history::Steps;
use super::link::Link;
use super::theme::*;
use super::ui::{paint_eye, paint_lock};
use super::ui_text::RuiText;

/// Как часто смотреть, не поменялись ли файлы.
const POLL: Duration = Duration::from_millis(250);
/// Главный язык: его слова видны, если в другом языке ключа нет.
const MAIN_LANG: &str = "ru";

/// Сколько ждать после последнего движения ползунка, прежде чем записать файл.
const SETTLE: Duration = Duration::from_millis(150);
/// Сколько правок помнит «Отменить».
const UNDO: usize = 100;

/// Блоки, в которые кладут другие блоки (и сам экран).
const CONTAINERS: [&str; 8] = [
    "Column", "Row", "Grid", "Scroll", "Stack", "Rect", "screen", "layer",
];

/// Библиотека: название, подсказка, текст блока для файла.
pub(crate) const LIBRARY: [(&str, &str, &str); 13] = [
    ("Текст", "Надпись", "Text(\"Текст\")"),
    (
        "Кнопка",
        "Нажатие пишет в консоль; действие правится в файле",
        "Button(\"Кнопка\") { log(\"нажата\") }",
    ),
    ("Столбец", "Блоки сверху вниз", "Column(spacing: 12) {\n}"),
    ("Строка", "Блоки слева направо", "Row(spacing: 12) {\n}"),
    ("Стопка", "Блоки друг на друге", "Stack {\n}"),
    (
        "Сетка",
        "Ячейки по 3 в ряд",
        "Grid(columns: 3, spacing: 8) {\n}",
    ),
    (
        "Прокрутка",
        "Что не влезло — прокручивается колесом",
        "Scroll {\n}\n.height(300)",
    ),
    (
        "Прямоугольник",
        "Цветная плашка",
        "Rect().size(200, 100).background(#3A3F4A)",
    ),
    ("Пустое место", "Раздвигает соседей", "Spacer()"),
    (
        "Полоска",
        "Заполнена на долю: здоровье, загрузка",
        "Bar(0.6).size(300, 16)",
    ),
    (
        "Ползунок",
        "Громкость из настроек игрока",
        "Slider($settings.audio.volume, from: 0, to: 1, step: 0.05).width(200)",
    ),
    (
        "Переключатель",
        "Музыка из настроек игрока",
        "Toggle($settings.audio.music)",
    ),
    (
        "Поле ввода",
        "Имя игрока из настроек",
        "TextField($settings.player.name, max: 16)",
    ),
];

/// Готовые наборы блоков.
pub(crate) const READY: [(&str, &str, &str); 4] = [
    (
        "Меню",
        "Заголовок и три кнопки столбцом",
        "Column(spacing: 12, align: stretch) {\n    Text(\"Меню\").font(48)\n    Button(\"Играть\") { close() }\n    Button(\"Настройки\") { log(\"настройки\") }\n    Button(\"Выйти\") { quit() }\n}\n.padding(24)",
    ),
    (
        "Окно",
        "Плашка с заголовком и кнопкой «Закрыть»",
        "Column(spacing: 16) {\n    Text(\"Заголовок\").font(32)\n    Text(\"Текст окна\")\n    Button(\"Закрыть\") { back() }\n}\n.padding(24)\n.radius(12)\n.background(#1E2230E6)",
    ),
    (
        "Здоровье героя",
        "Подпись и полоска от здоровья героя",
        "Row(spacing: 8, align: center) {\n    Text(\"Здоровье\")\n    Bar(game.hero.hp / game.hero.hp_max).size(240, 14)\n}",
    ),
    (
        "Громкость",
        "Подпись и ползунок громкости",
        "Row(spacing: 12, align: center) {\n    Text(\"Громкость\")\n    Slider($settings.audio.volume, from: 0, to: 1, step: 0.05).width(200)\n}",
    ),
];

/// Новый файл экрана.
const NEW_FILE: &str = "// Новый экран. Блоки добавляются мышкой: «Интерфейс» → «Добавить блок» (+) слева.\n\nscreen Main {\n}\n";

/// Что тащат мышью: блок экрана (путь в дереве) или новый блок из библиотеки.
#[derive(Clone, Debug)]
enum Dragged {
    Block(Vec<usize>),
    New(&'static str),
}

/// Правка строения экрана.
#[derive(Clone, Debug)]
enum Op {
    Insert(Place, String),
    Move(Vec<usize>, Place),
    Remove(Vec<usize>),
    Duplicate(Vec<usize>),
    /// Имя блока (`.id`); пустое — убрать.
    Rename(Vec<usize>, String),
    NewScreen,
}

/// Правка выбранного блока.
#[derive(Clone, Debug, PartialEq)]
enum Edit {
    /// Свой модификатор `.name(args)`.
    Set(&'static str, String),
    /// Убрать свой модификатор.
    Remove(&'static str),
    /// Строка в скобках `Text("…")`.
    Text(String),
    /// Новая ширина и (или) высота от ручек рамки, пиксели экрана 1920×1080: если у
    /// блока свой `.size(…)`, правится он, иначе `.width` и `.height`.
    Size(Option<f32>, Option<f32>),
    /// Действия кнопки в фигурных скобках, строками (И.11и).
    Actions(Vec<String>),
}

/// Правки кадра: что поменять и записать ли сразу (а не когда отпустят ползунок).
type Edits = Vec<(Edit, bool)>;

/// Размеры окна игры для просмотра экрана: название и стороны (ширина, высота).
/// `None` — по окну просмотра редактора.
const FRAMES: [(&str, Option<[f32; 2]>); 7] = [
    ("По окну редактора", None),
    ("16:9 — 1920×1080", Some([1920.0, 1080.0])),
    ("16:10 — 1920×1200", Some([1920.0, 1200.0])),
    ("4:3 — 1024×768", Some([1024.0, 768.0])),
    ("21:9 — 2560×1080", Some([2560.0, 1080.0])),
    ("Телефон лёжа — 2340×1080", Some([2340.0, 1080.0])),
    ("Телефон стоя — 1080×2340", Some([1080.0, 2340.0])),
];

/// Ровный фон под экраном (линейный цвет): тёмно-серый, как пустое окно игры.
const BACKDROP: [f32; 4] = [0.018, 0.02, 0.025, 1.0];
/// Полоса над экраном: вкладки открытых файлов.
const BAR_HEIGHT: f32 = 36.0;
/// Кнопка-значок панели и маленькая (у строк и вкладок).
const ICON: f32 = 30.0;
const SMALL_ICON: f32 = 20.0;
/// Сколько мигает блок после «Фокуса».
const FLASH: Duration = Duration::from_millis(1200);
/// Стандартная папка файлов экранов в проекте.
const UI_FOLDER: &str = "ui";
/// Папки, куда «Открыть» не заглядывает: сборка, корзина, скрытые.
const SKIP_DIRS: [&str; 3] = ["target", "node_modules", "build"];
/// Служебные папки внутри `ui/`: стили, темы, шрифты, языки, картинки, эффекты. Экраны
/// в них не кладут, в списке экранов их нет (И.11п).
const SERVICE_DIRS: [&str; 6] = ["styles", "themes", "fonts", "lang", "images", "fx"];

/// Окно поверх редактора.
enum Dialog {
    /// «Открыть»: поиск, файлы экранов в `ui/` со снимками экранов, файлы экранов вне
    /// `ui/` (игра их не видит; пути от папки проекта) и итог переноса.
    Open {
        find: String,
        files: Vec<ScreenFile>,
        outside: Vec<PathBuf>,
        note: Option<String>,
    },
    /// «Создать»: имя файла, папка внутри `ui/` (пусто — сама `ui/`), что не так.
    Create {
        name: String,
        folder: String,
        note: Option<String>,
    },
    /// «Импорт»: папка, которую смотрят, её путь в поле, отмеченные файлы, итог.
    Import {
        at: PathBuf,
        typed: String,
        picked: Vec<PathBuf>,
        note: Option<String>,
    },
}

/// Слой для видеокарты: список рисования, атлас букв, ключ атласа.
pub(crate) type Layer<'a> = (&'a UiDraw, &'a GlyphAtlas, u64);

/// Открытый файл экрана.
struct Open {
    /// Номер вкладки (у одного файла может быть несколько вкладок — по экрану на каждую).
    id: u64,
    /// Папка файла: от неё ищутся стили, темы и языки экрана.
    dir: PathBuf,
    /// Имя файла в папке.
    file: String,
    screen: Option<UiScreen>,
    /// Ошибка разбора: место и текст. Прежний экран (если был) остаётся виден.
    error: Option<String>,
    watched: Vec<(PathBuf, Option<SystemTime>)>,
    /// Растёт при каждом разборе: по нему видеокарта перезагружает атлас букв.
    key: u64,
    selected: Option<Vec<usize>>,
    hovered: Option<Vec<usize>>,
    /// Свёрнутые ветки дерева.
    closed: HashSet<Vec<usize>>,
    drawn: Option<Instant>,
    /// Правка, которая ждёт, пока ползунок перестанут тянуть.
    pending: Option<(Edit, reyvec_ui::Pos, Instant)>,
    /// Текст файла до каждой правки с подписью, что сделали: для «Отменить» и
    /// «Повторить» (Ctrl+Y, Ctrl+Shift+Z).
    steps: Steps<String>,
    /// Поле текста блока, пока его набирают: для какого блока и что набрано.
    typing: Option<(Vec<usize>, String)>,
    /// Текст файла экрана, каким его прочитали в последний раз.
    src: String,
    /// Что не вышло с последней правкой.
    note: Option<String>,
    /// Для отладчика (И.11г): функции скриптов `.luau` рядом с экраном (`None` — скриптов
    /// нет), пробелы переводов, последний размер раскладки и стоит ли экран на месте.
    functions: Option<Vec<String>>,
    gaps: Vec<String>,
    size: Option<[f32; 2]>,
    settled: bool,
    /// «Глаз» и «замок» дерева (И.11д): спрятанные в редакторе блоки и те, что не
    /// выбираются щелчком по экрану. В файл не пишутся.
    hidden: HashSet<Vec<usize>>,
    locked: HashSet<Vec<usize>>,
    /// Строка дерева, которую переименовывают: путь и набранное имя.
    renaming: Option<(Vec<usize>, String)>,
    /// «Фокус»: выбранный блок мигает на экране до этого времени.
    flash: Option<Instant>,
    /// Ручку рамки выбранного блока тянут (И.11з).
    grab: Option<Grab>,
}

/// Ручка рамки, которую тянут: какая и что было в начале (пиксели окна).
#[derive(Clone, Copy, Debug)]
struct Grab {
    handle: Handle,
    /// Прямоугольник блока до поворота и поворот.
    rect: [f32; 4],
    turn: reyvec_ui::Turn,
    /// Угол блока в начале (`.rotate`) и угол мыши вокруг середины.
    degrees: f32,
    from_angle: f32,
}

/// Режим «Интерфейса» (И.11о).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Экран мышью: рамки, ручки, библиотека.
    #[default]
    Visual,
    /// Файл текстом, рядом экран.
    Text,
}

/// Ручка рамки: угол или середина стороны (`-1, 0, 1` по x и y) или поворот.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Side(i8, i8),
    Turn,
}

#[derive(Default)]
pub(crate) struct UiScreens {
    /// Где в прошлом кадре была рамка экрана (окно просмотра движка).
    shown: Option<Rect>,
    /// Папка проекта.
    project: Option<PathBuf>,
    /// Папка `ui/` проекта: стандартная для новых и перенесённых файлов.
    dir: Option<PathBuf>,
    /// Открытые вкладки, кроме видимой (она в `open`).
    parked: Vec<Open>,
    /// Порядок вкладок: их номера.
    order: Vec<u64>,
    /// Номер следующей новой вкладки.
    next_tab: u64,
    /// Первый файл уже открывался сам: закрытые вкладки сами не возвращаются.
    started: bool,
    /// Окно «Открыть», «Создать» или «Импорт».
    dialog: Option<Dialog>,
    /// Файлы `.rui` в ней (без подпапок: темы и стили лежат в `themes/`, `styles/`).
    files: Vec<String>,
    open: Option<Open>,
    checked: Option<Instant>,
    /// Выбранный размер окна игры (номер в [`FRAMES`]).
    frame: usize,
    /// Рисовать уровень позади экрана (как в игре), а не ровный фон.
    level_behind: bool,
    /// «Логика»: имя новой функции, пока его набирают, и что не вышло.
    new_fn: Option<String>,
    logic_note: Option<String>,
    /// «Симуляция» экрана (И.11к): экран живёт, как в игре; имя экрана, с которого
    /// начали.
    live: Option<String>,
    /// Строки для «Консоли»: что сделали нажатые в симуляции кнопки.
    said: Vec<(Color32, String)>,
    /// Проект, экраны которого уже разобраны заранее в своём потоке.
    warmed: Option<PathBuf>,
    /// Пока тянут ручку рамки (И.11м): текст файла с правкой и экран по нему. Его и видно
    /// в окне, файл пишется, только когда отпустили.
    preview: Option<(String, UiScreen)>,
    /// Режим (И.11о), открытый текстом файл, доля ширины под левую часть и текст справа.
    mode: Mode,
    text: Option<RuiText>,
    split: f32,
    text_right: bool,
}

impl UiScreens {
    /// Заранее, в своём потоке, разобрать экраны папки `ui/` проекта: буквы их текстов
    /// готовятся один раз на всю программу (это самое долгое), и переход на «Интерфейс»
    /// потом не подвисает.
    pub(crate) fn warm(&mut self, project: Option<&Path>) {
        let Some(project) = project else {
            return;
        };
        if self.warmed.as_deref() == Some(project) {
            return;
        }
        self.warmed = Some(project.to_path_buf());
        let dir = project.join("ui");
        let _ = std::thread::Builder::new()
            .name("ui-warm".into())
            .spawn(move || {
                let Ok(list) = std::fs::read_dir(&dir) else {
                    return;
                };
                let mut files: Vec<String> = list
                    .filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".rui"))
                    .collect();
                files.sort();
                for f in files {
                    let _ = load(&dir, &f);
                }
            });
    }

    /// Папка проекта; файлы и открытый экран перечитываются, если поменялись.
    /// Текст экрана в «Текстовом» режиме набран, но не записан (с ошибкой он не пишется):
    /// имя файла.
    pub(crate) fn unsaved_text(&self) -> Option<String> {
        self.text
            .as_ref()
            .filter(|t| t.dirty())
            .map(|t| super::project_files::file_name(&t.path))
    }

    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let dir = project.map(|p| p.join("ui"));
        if dir != self.dir {
            self.dir = dir;
            self.project = project.map(Path::to_path_buf);
            self.open = None;
            self.parked.clear();
            self.order.clear();
            self.started = false;
            self.dialog = None;
            self.checked = None;
        }
        if let Some(open) = self.open.as_mut()
            && open
                .pending
                .as_ref()
                .is_some_and(|(.., t)| t.elapsed() >= SETTLE)
            && let Some((edit, pos, _)) = open.pending.take()
        {
            self.apply(&edit, pos);
        }
        if self.checked.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.checked = Some(Instant::now());
        self.files = self.dir.as_deref().map(rui_files).unwrap_or_default();
        if !self.started
            && self.open.is_none()
            && let Some(first) = self.files.first().cloned()
        {
            self.started = true;
            self.open_file(&first);
        }
        let changed = self.open.as_ref().is_some_and(|o| {
            o.watched
                .iter()
                .any(|(p, at)| modified(p).is_some_and(|m| Some(m) != *at))
        });
        if changed {
            self.reload();
        }
    }

    /// Открыть файл папки `ui/` во вкладке.
    fn open_file(&mut self, file: &str) {
        if let Some(dir) = self.dir.clone() {
            self.open_at(&dir, file);
        }
    }

    /// Открытый экран — ссылкой (К.4).
    pub(crate) fn here(&self) -> Option<Link> {
        self.open.as_ref().map(|o| Link::file(Self::path_of(o)))
    }

    /// Открыть файл экрана по ссылке (файл из папки `ui/` проекта или движка).
    pub(crate) fn open_link(&mut self, link: &Link) -> bool {
        let (Some(dir), Some(file)) = (link.file.parent(), link.file.file_name()) else {
            return false;
        };
        if !link.file.extension().is_some_and(|e| e == "rui") {
            return false;
        }
        self.open_at(dir, &file.to_string_lossy());
        true
    }

    /// Путь файла вкладки.
    fn path_of(o: &Open) -> PathBuf {
        o.dir.join(&o.file)
    }

    /// Открыть файл `dir/file` во вкладке: уже открытый становится видимым, новый
    /// встаёт последней вкладкой.
    fn open_at(&mut self, dir: &Path, file: &str) {
        let path = dir.join(file);
        if self.open.as_ref().is_some_and(|o| Self::path_of(o) == path) {
            return;
        }
        self.started = true;
        if let Some(o) = self.parked.iter().find(|o| Self::path_of(o) == path) {
            let id = o.id;
            self.activate(id);
            return;
        }
        self.new_tab(dir, file);
    }

    /// Экран `screen` файла `dir/file` в своей вкладке: уже открытая с ним становится
    /// видимой, иначе — новая вкладка (И.11н, «открыть все экраны во вкладках»).
    fn open_screen_tab(&mut self, dir: &Path, file: &str, screen: &str) {
        let path = dir.join(file);
        let shows = |o: &Open| {
            Self::path_of(o) == path && o.screen.as_ref().is_some_and(|s| s.current() == screen)
        };
        self.started = true;
        if self.open.as_ref().is_some_and(shows) {
            return;
        }
        if let Some(o) = self.parked.iter().find(|o| shows(o)) {
            let id = o.id;
            self.activate(id);
            return;
        }
        self.new_tab(dir, file);
        self.show_screen(screen);
    }

    /// Сделать видимой вкладку `id`.
    fn activate(&mut self, id: u64) {
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            return;
        }
        let Some(i) = self.parked.iter().position(|o| o.id == id) else {
            return;
        };
        let next = self.parked.remove(i);
        if let Some(now) = self.open.replace(next) {
            self.parked.push(now);
        }
        self.reload();
    }

    /// Новая последняя вкладка с файлом `dir/file`.
    fn new_tab(&mut self, dir: &Path, file: &str) {
        if let Some(now) = self.open.take() {
            self.parked.push(now);
        }
        let id = self.next_tab;
        self.next_tab += 1;
        self.order.push(id);
        self.open = Some(Open {
            id,
            dir: dir.to_path_buf(),
            file: file.to_owned(),
            screen: None,
            error: None,
            watched: Vec::new(),
            key: 0,
            selected: None,
            hovered: None,
            closed: HashSet::new(),
            drawn: None,
            pending: None,
            steps: Steps::new(UNDO),
            typing: None,
            src: String::new(),
            note: None,
            functions: None,
            gaps: Vec::new(),
            size: None,
            settled: false,
            hidden: HashSet::new(),
            locked: HashSet::new(),
            renaming: None,
            flash: None,
            grab: None,
        });
        self.reload();
    }

    /// Закрыть вкладку `id`: видимой становится соседняя.
    fn close(&mut self, id: u64) {
        let Some(i) = self.order.iter().position(|t| *t == id) else {
            return;
        };
        self.order.remove(i);
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            self.open = None;
            if let Some(next) = self.order.get(i.min(self.order.len().saturating_sub(1)))
                && let Some(k) = self.parked.iter().position(|o| o.id == *next)
            {
                self.open = Some(self.parked.remove(k));
                self.reload();
            }
        } else {
            self.parked.retain(|o| o.id != id);
        }
    }

    /// Вкладки по порядку: номер, файл и экран, который в ней виден.
    fn tab_list(&self) -> Vec<(u64, PathBuf, Option<String>)> {
        self.order
            .iter()
            .filter_map(|id| {
                let o = self.open.iter().chain(&self.parked).find(|o| o.id == *id)?;
                let screen = o.screen.as_ref().map(|s| s.current().to_owned());
                Some((*id, Self::path_of(o), screen))
            })
            .collect()
    }

    /// Открыт ли файл `path` хоть в одной вкладке.
    fn is_open(&self, path: &Path) -> bool {
        self.open
            .iter()
            .chain(&self.parked)
            .any(|o| Self::path_of(o) == path)
    }

    /// Разобрать файл заново: экран, выбранный в нём, тема и язык сохраняются.
    fn reload(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let (dir, file) = (open.dir.clone(), open.file.clone());
        let file = file.as_str();
        open.key = open.key.wrapping_add(1);
        let main = dir.join(file);
        open.src = std::fs::read_to_string(&main).unwrap_or_default();
        match load(&dir, file) {
            Ok((mut screen, langs, gaps)) => {
                open.gaps = gaps;
                open.functions = folder_functions(&dir);
                if let Some(old) = &open.screen {
                    let lang = old.lang().to_owned();
                    let _ = screen.set_lang(&lang);
                    if let Some(t) = old.theme().map(str::to_owned) {
                        let _ = screen.set_theme(&t);
                    }
                    let name = old.current().to_owned();
                    screen.show(&name);
                }
                open.watched = screen
                    .files()
                    .iter()
                    .cloned()
                    .chain(langs)
                    .map(|p| {
                        let at = modified(&p);
                        (p, at)
                    })
                    .collect();
                if open
                    .selected
                    .as_ref()
                    .is_some_and(|p| screen.element(p).is_none())
                {
                    open.selected = None;
                }
                open.hidden.retain(|p| screen.element(p).is_some());
                open.locked.retain(|p| screen.element(p).is_some());
                open.screen = Some(screen);
                open.error = None;
            }
            Err(e) => {
                if open.watched.is_empty() {
                    open.watched.push((main.clone(), modified(&main)));
                }
                for (path, at) in &mut open.watched {
                    *at = modified(path);
                }
                open.error = Some(e);
            }
        }
        // Текст файла в текстовом режиме — каким файл стал (если своих правок нет); текст
        // экрана другого файла сменяется текстом видимой вкладки.
        let active = self.open.as_ref().map(Self::path_of);
        if self.mode == Mode::Text
            && let Some(p) = active
            && let Some(t) = self.text.as_ref()
            && t.path != p
            && !t.dirty()
            && has_screen(&t.path)
        {
            self.text = RuiText::open(&p).ok();
        }
        if let Some(t) = self.text.as_mut() {
            t.follow_file();
        }
    }

    /// Фон окна просмотра для видеокарты: ровный цвет или `None` — уровень позади.
    pub(crate) fn backdrop(&self) -> Option<[f32; 4]> {
        (!self.level_behind).then_some(BACKDROP)
    }

    /// Вкладки открытых файлов над экраном и рамка экрана в `full`: возвращает
    /// прямоугольник, где движок рисует экран. Поля вокруг рамки закрашены.
    pub(crate) fn frame_rect(&mut self, ui: &mut Ui, full: Rect) -> Rect {
        let bar = Rect::from_min_size(full.min, vec2(full.width(), BAR_HEIGHT));
        let mut area = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        if self.mode == Mode::Text {
            area = self.text_panes(ui, area);
        }
        let rect = fit(area.shrink(GAP_L), FRAMES[self.frame].1).unwrap_or(area);
        let painter = ui.painter();
        painter.rect_filled(bar, 0, PANEL);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(LINE, BORDER));
        // Поля вокруг рамки: движок рисует только в рамке, остальное — фон редактора.
        for side in margins(area, rect) {
            painter.rect_filled(side, 0, BG);
        }
        if rect != area {
            painter.rect_stroke(
                rect,
                0,
                Stroke::new(LINE, BORDER_STRONG),
                StrokeKind::Outside,
            );
        }
        self.file_tabs(ui, bar);
        self.shown = Some(rect);
        rect
    }

    /// Рамка экрана в прошлом кадре.
    pub(crate) fn shown_rect(&self) -> Option<Rect> {
        self.shown
    }

    /// Вкладки открытых файлов: щелчок — показать, «×» или средняя кнопка — закрыть.
    fn file_tabs(&mut self, ui: &mut Ui, bar: Rect) {
        let now = self.open.as_ref().map(|o| o.id);
        let (mut pick, mut shut) = (None, None);
        let tabs = self.tab_list();
        // Справа в конце строки — шестерёнка «Настройки просмотра» (И.11н).
        let gear_rect = Rect::from_center_size(
            pos2(bar.right() - GAP_L - ICON * 0.5, bar.center().y),
            vec2(ICON + 6.0, ICON + 6.0),
        );
        // Перед ней — режимы (И.11о).
        let modes_w = if self.mode == Mode::Text {
            290.0
        } else {
            262.0
        };
        let modes = Rect::from_min_max(
            pos2(gear_rect.left() - GAP_M - modes_w, bar.top()),
            pos2(gear_rect.left() - GAP_M, bar.bottom()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(modes)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| self.mode_switch(ui),
        );
        let strip = Rect::from_min_max(bar.min, pos2(modes.left() - GAP_M, bar.max.y));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip.shrink2(vec2(GAP_L, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                if tabs.is_empty() {
                    ui.label(
                        RichText::new("Файл экрана не открыт: «Открыть» или «Создать» слева")
                            .color(MUTED),
                    );
                    return;
                }
                egui::ScrollArea::horizontal()
                    .id_salt("ui-file-tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (id, path, screen) in &tabs {
                                let name = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let on = now == Some(*id);
                                // У вкладки — и экран, который в ней виден.
                                let name = match screen {
                                    Some(c) => format!("{name} · {c}"),
                                    None => name,
                                };
                                let r = ui
                                    .selectable_label(on, name)
                                    .on_hover_text(path.display().to_string());
                                if r.clicked() {
                                    pick = Some(*id);
                                }
                                if r.middle_clicked() {
                                    shut = Some(*id);
                                }
                                if named_icon(
                                    ui,
                                    Glyph::Close,
                                    SMALL_ICON,
                                    "Закрыть вкладку",
                                    "Файл уже сохранён: правки пишутся сразу",
                                    true,
                                )
                                .clicked()
                                {
                                    shut = Some(*id);
                                }
                                ui.add_space(GAP_M);
                            }
                        });
                    });
            },
        );
        let gear = ui.put(gear_rect, |ui: &mut Ui| {
            named_icon(
                ui,
                Glyph::Gear,
                ICON,
                "Настройки просмотра",
                "Окно игры, тема, язык, что позади экрана",
                true,
            )
        });
        egui::Popup::from_toggle_button_response(&gear)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(300.0);
                self.settings(ui);
            });
        if let Some(id) = shut {
            self.close(id);
        } else if let Some(id) = pick {
            self.activate(id);
        }
    }

    /// Слой для видеокарты: экран, разложенный под окно просмотра `size` (пиксели).
    pub(crate) fn layer(&mut self, size: [f32; 2]) -> Option<Layer<'_>> {
        let open = self.open.as_mut()?;
        let screen = match self.preview.as_mut() {
            Some((_, p)) => p,
            None => open.screen.as_mut()?,
        };
        let now = Instant::now();
        let dt = open
            .drawn
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        open.drawn = Some(now);
        open.settled = !screen.advance(dt);
        open.size = Some(size);
        // В симуляции экран как в игре: «глаз» редактора ничего не прячет.
        screen.set_editor_hidden(if self.live.is_some() {
            HashSet::new()
        } else {
            open.hidden.clone()
        });
        let key = (open.key << 40) ^ screen.generation();
        let (draw, atlas) = screen.draw_with_atlas(size);
        Some((draw, atlas, key))
    }

    /// Пока тянут ручку рамки, в окне — экран с этой правкой (файл не пишется): блок
    /// растёт и поворачивается вместе с мышью.
    fn show_preview(&mut self, now: Option<(Vec<Edit>, reyvec_ui::Pos)>) {
        let Some(open) = self.open.as_mut() else {
            self.preview = None;
            return;
        };
        let Some((edits, pos)) = now else {
            if self.preview.take().is_some() {
                // Видеокарта снова берёт атлас букв настоящего экрана.
                open.key = open.key.wrapping_add(1);
            }
            return;
        };
        let Ok(text) = edit_text(&open.src, &edits, pos) else {
            return;
        };
        if self.preview.as_ref().is_some_and(|(t, _)| *t == text) {
            return;
        }
        let Ok((mut screen, ..)) = load_src(&open.dir, &open.file, Some(&text)) else {
            return;
        };
        if let Some(old) = &open.screen {
            let _ = screen.set_lang(old.lang());
            if let Some(t) = old.theme() {
                let _ = screen.set_theme(t);
            }
            screen.show(old.current());
        }
        // Появление экрана уже отыграно: виден он сам, а не начало анимации.
        for _ in 0..30 {
            if !screen.advance(0.1) {
                break;
            }
        }
        open.key = open.key.wrapping_add(1);
        self.preview = Some((text, screen));
    }

    /// Переключатель режимов в строке вкладок: «Визуальный», «Текстовый», «Анимация» (позже).
    fn mode_switch(&mut self, ui: &mut Ui) {
        let mut pick = None;
        for (m, name, hint) in [
            (
                Mode::Visual,
                "Визуальный",
                "Экран мышью: рамки, ручки, библиотека блоков",
            ),
            (
                Mode::Text,
                "Текстовый",
                "Файл .rui текстом, рядом — экран по этому тексту",
            ),
        ] {
            if ui
                .selectable_label(self.mode == m, name)
                .on_hover_text(hint)
                .clicked()
            {
                pick = Some(m);
            }
        }
        ui.add_enabled(false, egui::Button::selectable(false, "Анимация"))
            .on_disabled_hover_text("Режим анимации экранов — следующим шагом");
        if self.mode == Mode::Text
            && named_icon(
                ui,
                Glyph::Forward,
                SMALL_ICON,
                "Поменять местами текст и экран",
                "",
                true,
            )
            .clicked()
        {
            self.text_right = !self.text_right;
        }
        if let Some(m) = pick {
            self.set_mode(m);
        }
    }

    /// Сменить режим. В текстовом открывается текст файла видимой вкладки.
    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        self.live = None;
        if m == Mode::Text {
            let path = self.open.as_ref().map(Self::path_of);
            if let Some(p) = path
                && self.text.as_ref().is_none_or(|t| t.path != p)
            {
                self.text = RuiText::open(&p).ok();
            }
        }
    }

    /// Текстовый режим: текст и экран рядом в `area`; ответ — где рисовать экран.
    fn text_panes(&mut self, ui: &mut Ui, area: Rect) -> Rect {
        let split = if self.split <= 0.0 { 0.5 } else { self.split };
        let x = area.left() + area.width() * split;
        let (left, right) = (
            Rect::from_min_max(area.min, pos2(x - 3.0, area.bottom())),
            Rect::from_min_max(pos2(x + 3.0, area.top()), area.max),
        );
        let (text_rect, screen_rect) = if self.text_right {
            (right, left)
        } else {
            (left, right)
        };
        // Черта между ними: тянуть — менять ширину.
        let bar = Rect::from_min_max(pos2(x - 3.0, area.top()), pos2(x + 3.0, area.bottom()));
        let r = ui.interact(bar, ui.scope_id().with("ui-text-split"), Sense::drag());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Граница текста и экрана")
        });
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            self.split = ((p.x - area.left()) / area.width().max(1.0)).clamp(0.2, 0.8);
        }
        ui.painter().rect_filled(bar, 0, PANEL);
        ui.painter().vline(
            x,
            area.y_range(),
            Stroke::new(LINE, if r.hovered() { ACCENT } else { BORDER }),
        );
        match self.text.as_mut() {
            Some(t) => {
                let mut text_rect = text_rect;
                if t.disk.other.is_some() {
                    // Файл поменяли в другом месте, а здесь незаписанный текст.
                    let strip = Rect::from_min_size(text_rect.min, vec2(text_rect.width(), 44.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(strip), |ui| {
                        t.disk_banner(ui);
                    });
                    text_rect.min.y = strip.bottom();
                }
                t.draw(ui, text_rect);
            }
            None => {
                ui.painter().rect_filled(text_rect, 0, BG);
                hint(ui, text_rect, "Выберите файл .rui слева");
            }
        }
        self.check_text();
        screen_rect
    }

    /// Набранный текст пора проверить: файл видимой вкладки разбирается в памяти и
    /// записывается, только если разобрался; стили, темы и другие файлы записываются
    /// сразу (ошибку в них покажет экран).
    fn check_text(&mut self) {
        let Some(t) = self.text.as_mut() else {
            return;
        };
        if !t.due() {
            return;
        }
        t.checked();
        if !t.dirty() {
            return;
        }
        // Файл поменяли не отсюда: не перезаписывать молча, а спросить плашкой.
        if !t.disk.may_write(&t.path, &t.written) {
            return;
        }
        let text = t.text.clone();
        let path = t.path.clone();
        let active = self
            .open
            .as_ref()
            .filter(|o| Self::path_of(o) == path)
            .map(|o| (o.dir.clone(), o.file.clone()));
        if let Some((dir, file)) = active {
            if let Err(e) = UiScreen::load_text(&dir, &file, &text) {
                let line = super::ui_text::error_line(&e);
                if let Some(t) = self.text.as_mut() {
                    t.error = Some((line, show(&e, &file)));
                }
                return;
            }
            match self.write("правка текста", text.clone()) {
                Ok(()) => {
                    if let Some(t) = self.text.as_mut() {
                        t.written = text;
                        t.error = None;
                    }
                }
                Err(e) => {
                    if let Some(t) = self.text.as_mut() {
                        t.error = Some((0, e));
                    }
                }
            }
            return;
        }
        let res = crate::editor::disk::write(&path, &text);
        if let Some(t) = self.text.as_mut() {
            match res {
                Ok(()) => {
                    t.written = text;
                    t.error = None;
                }
                Err(e) => t.error = Some((0, format!("Не записать {}: {e}", path.display()))),
            }
        }
    }

    /// Слева в текстовом режиме: файлы `.rui` папки `ui/` проекта по папкам (экраны,
    /// стили, темы); щелчок открывает файл текстом, а файл с экранами — и во вкладке.
    fn file_tree(&mut self, ui: &mut Ui) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let now = self.text.as_ref().map(|t| t.path.clone());
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt("ui-text-files")
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut folder: Option<PathBuf> = None;
                // Сначала экраны, ниже служебные папки — стили и темы (И.11п).
                let service = |p: &Path| {
                    p.components().count() > 1
                        && p.components().next().is_some_and(|c| {
                            SERVICE_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref())
                        })
                };
                let (screens, rest): (Vec<PathBuf>, Vec<PathBuf>) =
                    all_rui_files(&dir).into_iter().partition(|p| !service(p));
                let first_service = rest.first().cloned();
                for rel in screens.into_iter().chain(rest) {
                    if first_service.as_ref() == Some(&rel) {
                        ui.add_space(GAP_M);
                        ui.separator();
                        ui.label(RichText::new("Стили и темы").small().color(MUTED));
                    }
                    let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                    if folder.as_ref() != Some(&parent) {
                        let name = if parent.as_os_str().is_empty() {
                            "ui/".to_owned()
                        } else {
                            format!("ui/{}/", parent.to_string_lossy().replace('\\', "/"))
                        };
                        ui.add_space(GAP_S);
                        ui.label(RichText::new(name).small().color(TEXT_DIM));
                        folder = Some(parent);
                    }
                    let path = dir.join(&rel);
                    let name = rel
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.add_space(GAP_M);
                        paint_file(ui);
                        if ui
                            .selectable_label(now.as_ref() == Some(&path), name)
                            .clicked()
                        {
                            pick = Some(path.clone());
                        }
                    });
                }
            });
        if let Some(p) = pick {
            if has_screen(&p)
                && let (Some(d), Some(f)) = (p.parent(), p.file_name())
            {
                self.open_at(d, &f.to_string_lossy());
            }
            self.text = match RuiText::open(&p) {
                Ok(t) => Some(t),
                Err(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.note = Some(e);
                    }
                    None
                }
            };
        }
    }

    /// Идёт «Симуляция» экрана (И.11к).
    pub(crate) fn live(&self) -> bool {
        self.live.is_some()
    }

    /// Начать или кончить «Симуляцию» экрана: экран живёт, как в игре — кнопки
    /// нажимаются, `open` и `back` переходят, остальное пишется в «Консоль». В конце
    /// снова виден экран, с которого начали, такой, как в файле.
    pub(crate) fn set_live(&mut self, on: bool) {
        if on == self.live.is_some() {
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        if on {
            let name = screen.current().to_owned();
            screen.show(&name);
            open.grab = None;
            self.said.push((
                ACCENT,
                format!(
                    "▶ Симуляция экрана «{name}»: кнопки работают, как в игре. Esc или «Стоп» — \
                     к правке"
                ),
            ));
            self.live = Some(name);
        } else {
            let start = self.live.take().unwrap_or_default();
            screen.pointer_leave();
            screen.show(&start);
            self.reload();
            self.said
                .push((TEXT_DIM, "■ Симуляция экрана закончена".to_owned()));
        }
    }

    /// Середина кнопки с надписью `text` в пикселях раскладки (для тестов).
    #[cfg(test)]
    pub(crate) fn button_center(&self, text: &str) -> Option<[f32; 2]> {
        let screen = self.open.as_ref()?.screen.as_ref()?;
        fn walk(
            s: &UiScreen,
            el: &Element,
            path: &mut Vec<usize>,
            text: &str,
        ) -> Option<Vec<usize>> {
            if el.type_name == "Button" && s.text_inside(path).as_deref() == Some(text) {
                return Some(path.clone());
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                let found = walk(s, c, path, text);
                path.pop();
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        let path = walk(screen, screen.root()?, &mut Vec::new(), text)?;
        let r = screen.block_rect(&path)?;
        Some([(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5])
    }

    /// Ширина и высота блока `path` на показе правки, пока тянут (для тестов).
    #[cfg(test)]
    pub(crate) fn preview_rect(&self, path: &[usize]) -> Option<[f32; 4]> {
        self.preview.as_ref()?.1.block_rect(path)
    }

    /// Строки для «Консоли», накопленные с прошлого раза.
    pub(crate) fn take_said(&mut self) -> Vec<(Color32, String)> {
        std::mem::take(&mut self.said)
    }

    /// Мышь и клавиши симуляции достаются экрану, как в игре; нажатые кнопки пишут в
    /// «Консоль», что сделала бы игра.
    fn live_input(&mut self, ui: &mut Ui, rect: Rect, ppp: f32, response: &egui::Response) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        let to_px = |p: egui::Pos2| [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp];
        match response.hover_pos() {
            Some(p) => {
                screen.pointer_move(to_px(p));
            }
            None => screen.pointer_leave(),
        }
        // Клавиши — экрану, только если ни одно поле редактора их не ждёт.
        let free = ui.ctx().memory(|m| m.focused().is_none());
        let (down, up, scroll, keys, text, esc) = ui.input(|i| {
            let keys: Vec<UiKey> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => live_key(*key, modifiers.shift),
                    _ => None,
                })
                .collect();
            let text: String = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.smooth_scroll_delta.y,
                keys,
                text,
                i.key_pressed(egui::Key::Escape),
            )
        });
        let mut events = Vec::new();
        if down && response.hovered() {
            screen.pointer_down();
        }
        if up && let Some(e) = screen.pointer_up() {
            events.push(e);
        }
        if scroll != 0.0 && response.hovered() {
            screen.wheel(-scroll / 40.0);
        }
        let typing = screen.typing();
        if free {
            if typing && !text.is_empty() {
                screen.type_text(&text);
            }
            for k in keys {
                if let Some(e) = screen.key(k) {
                    events.push(e);
                }
            }
        }
        for UiEvent::Click { name, actions } in events {
            self.said.push((TEXT, format!("Нажата кнопка «{name}»")));
            for a in &actions {
                let line = react(screen, a, &open.dir);
                self.said.push(line);
            }
        }
        // Плашка поверх экрана: идёт симуляция, а не правка.
        let painter = ui.painter_at(rect);
        let chip = "Симуляция экрана · Esc — к правке";
        let font = egui::FontId::proportional(FONT_BODY);
        let galley = painter.layout_no_wrap(chip.to_owned(), font, Color32::WHITE);
        let r = Rect::from_min_size(
            rect.left_top() + vec2(12.0, 12.0),
            galley.size() + vec2(2.0 * GAP_M, 2.0 * GAP_XS),
        );
        painter.rect_filled(r, 6, ACCENT);
        painter.galley(r.min + vec2(GAP_M, GAP_XS), galley, Color32::WHITE);
        painter.rect_stroke(
            rect.shrink(1.0),
            0,
            Stroke::new(2.0, ACCENT),
            StrokeKind::Inside,
        );
        ui.ctx().request_repaint();
        if esc && free && !typing {
            self.set_live(false);
        }
    }

    /// Проблемы открытого экрана для «Отладчика экрана».
    fn problems(&self) -> Vec<super::ui_debug::Problem> {
        let Some(open) = self.open.as_ref() else {
            return Vec::new();
        };
        let facts = super::ui_debug::Facts {
            error: open.error.as_deref(),
            functions: open.functions.as_deref(),
            gaps: &open.gaps,
            size: open.size,
            settled: open.settled,
        };
        super::ui_debug::check(open.screen.as_ref(), &facts)
    }

    /// Сколько проблем у открытого экрана (число на вкладке отладчика).
    pub(crate) fn problem_count(&self) -> usize {
        self.problems().len()
    }

    /// Нижняя вкладка «Отладчик экрана»: проблемы открытого экрана; щелчок по строке
    /// выбирает блок.
    pub(crate) fn debugger(&mut self, ui: &mut Ui) {
        use super::ui_debug::Level;
        let found = self.problems();
        let Some(open) = self.open.as_mut() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        if found.is_empty() {
            ui.label(RichText::new("Проблем не нашлось").color(GOOD));
            ui.label(
                RichText::new(
                    "Проверяется: кнопки без действия, переходы на несуществующие экраны, \
                     функции, которых нет в скриптах .luau рядом, тексты, что не влезли, \
                     блоки за краем окна игры, пробелы в переводах.",
                )
                .small()
                .color(MUTED),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("ui-debug")
            .auto_shrink(false)
            .show(ui, |ui| {
                for p in &found {
                    let (mark, color) = match p.level {
                        Level::Error => ("Ошибка", BAD),
                        Level::Warn => ("Внимание", WARN),
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(mark).small().color(color));
                        let r = ui.selectable_label(
                            p.path.is_some() && open.selected == p.path,
                            p.text.as_str(),
                        );
                        if r.clicked()
                            && let Some(path) = &p.path
                        {
                            open.selected = Some(path.clone());
                            for n in 1..path.len() {
                                open.closed.remove(&path[..n]);
                            }
                        }
                    });
                }
            });
    }

    /// Значки в строке вкладки «Экран», справа: «Открыть» (файлы и экраны проекта),
    /// «Создать», «Импорт» и «Добавить блок» (библиотека).
    pub(crate) fn header(&mut self, ui: &mut Ui, strip: Rect) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let mut open_lib = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip.shrink2(vec2(GAP_S, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let add = named_icon(
                    ui,
                    Glyph::Plus,
                    SMALL_ICON + 4.0,
                    "Добавить блок",
                    "Библиотека блоков и готовых наборов",
                    self.open.as_ref().is_some_and(|o| o.screen.is_some()),
                );
                open_lib = Some(add);
                if named_icon(
                    ui,
                    Glyph::Import,
                    SMALL_ICON + 4.0,
                    "Импорт",
                    "Перенести файлы экранов из другого проекта",
                    true,
                )
                .clicked()
                {
                    let at = project
                        .canonicalize()
                        .ok()
                        .and_then(|p| p.parent().map(Path::to_path_buf))
                        .unwrap_or_else(|| project.clone());
                    self.dialog = Some(Dialog::Import {
                        typed: at.display().to_string(),
                        at,
                        picked: Vec::new(),
                        note: None,
                    });
                }
                if named_icon(
                    ui,
                    Glyph::NewFile,
                    SMALL_ICON + 4.0,
                    "Создать",
                    "Новый файл экрана с пустым экраном Main",
                    true,
                )
                .clicked()
                {
                    self.dialog = Some(Dialog::Create {
                        name: free_name(&project.join(UI_FOLDER)),
                        folder: String::new(),
                        note: None,
                    });
                }
                if named_icon(
                    ui,
                    Glyph::Folder,
                    SMALL_ICON + 4.0,
                    "Открыть",
                    "Файлы экранов (.rui) этого проекта и экраны в них",
                    true,
                )
                .clicked()
                {
                    self.dialog = Some(open_list(&project, String::new(), None));
                }
            },
        );
        // Библиотека открывается справа от панели, поверх экрана: блок из неё тащат и на
        // дерево, и прямо на экран.
        if let Some(add) = open_lib {
            egui::Popup::from_toggle_button_response(&add)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .align(egui::RectAlign::RIGHT_START)
                .width(300.0)
                .show(|ui| self.library(ui));
        }
    }

    /// Библиотека: простые блоки и готовые наборы. Щелчок — внутрь выбранного или после
    /// него; можно перетащить на дерево или на экран.
    fn library(&mut self, ui: &mut Ui) {
        let mut ops = Vec::new();
        let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
            return;
        };
        let selected = self.open.as_ref().and_then(|o| o.selected.clone());
        let target = default_place(screen, selected.as_deref());
        ui.label(
            RichText::new("Щелчок — внутрь выбранного или после него; можно перетащить")
                .small()
                .color(MUTED),
        );
        for (group, list) in [("Блоки", &LIBRARY[..]), ("Готовые", &READY[..])] {
            ui.add_space(GAP_M);
            ui.label(RichText::new(group).small().color(TEXT_DIM));
            ui.horizontal_wrapped(|ui| {
                for (name, hint, text) in list {
                    let r = ui
                        .add(
                            egui::Button::new(*name)
                                .small()
                                .sense(Sense::click_and_drag()),
                        )
                        .on_hover_text(*hint);
                    r.dnd_set_drag_payload(Dragged::New(text));
                    if r.clicked()
                        && let Some(place) = target
                    {
                        ops.push(Op::Insert(place, (*text).to_owned()));
                    }
                }
            });
        }
        self.run(ops);
    }

    /// Левая панель «Экран»: дерево блоков открытого экрана, как дерево папок в
    /// «Ассетах»: значок вида блока, имя, справа глаз и замок. Правая кнопка —
    /// «Фокус», «Переименовать», «Удалить».
    pub(crate) fn list(&mut self, ui: &mut Ui) {
        self.dialogs(ui.ctx());
        if self.project.is_none() {
            ui.label(RichText::new("Проект не открыт").color(MUTED));
            return;
        }
        if self.mode == Mode::Text {
            self.file_tree(ui);
            return;
        }
        let mut ops: Vec<Op> = Vec::new();
        let Some(Open {
            screen,
            error,
            selected,
            hovered,
            closed,
            hidden,
            locked,
            renaming,
            flash,
            ..
        }) = self.open.as_mut()
        else {
            ui.label(
                RichText::new(
                    "Файл экрана не открыт. Значки справа вверху: «Открыть» — файлы экранов \
                     проекта, «Создать» — новый файл.",
                )
                .color(MUTED),
            );
            return;
        };
        if let Some(e) = error {
            ui.label(RichText::new(e.as_str()).color(BAD));
            ui.add_space(GAP_L);
        }
        let Some(screen) = screen.as_mut() else {
            return;
        };
        if screen.root().is_some_and(|r| r.children.is_empty()) {
            ui.label(
                RichText::new("Экран пуст: блоки — значок «+» (Добавить блок) справа вверху")
                    .color(MUTED),
            );
        }
        if let Some(root) = screen.root() {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut path = Vec::new();
            for (i, child) in root.children.iter().enumerate() {
                path.push(i);
                let view = TreeView {
                    selected,
                    hovered,
                    closed,
                    hidden,
                    locked,
                    renaming,
                    flash,
                    ops: &mut ops,
                };
                tree(ui, child, &mut path, view, screen);
                path.pop();
            }
        }
        self.run(ops);
    }

    /// Правая вкладка «Логика» (И.11и): что делает выбранная кнопка. Действия по порядку
    /// (выше, ниже, убрать), «+ Действие» — команды движка (открыть экран, назад,
    /// спрятать, выйти, язык, тема, в консоль), функции скриптов `.luau` рядом с экраном и
    /// новая функция (дописывается в скрипт). Без выбранной кнопки — список кнопок экрана.
    pub(crate) fn logic(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let button = open
            .selected
            .clone()
            .map(|p| own_block(screen, p))
            .filter(|p| screen.element(p).is_some_and(|e| e.type_name == "Button"));
        let Some(path) = button else {
            self.button_list(ui);
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let pos = el.pos;
        let from_here = pos.file == 0;
        let actions = super::ui_actions::action_texts(&open.src, el);
        let names: Vec<String> = screen.names().map(str::to_owned).collect();
        let functions = open.functions.clone();
        let disabled = el.disabled;
        let problems: Vec<String> = self
            .problems()
            .into_iter()
            .filter(|p| p.path.as_deref() == Some(path.as_slice()))
            .map(|p| p.text)
            .collect();
        ui.label(
            RichText::new(title(el, screen, &path))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        if !from_here {
            ui.label(RichText::new("Кнопка из другого файла: её правят там").color(MUTED));
            return;
        }
        let mut list = actions.clone();
        let mut new_fn = None;
        ui.add_space(GAP_L);
        heading(ui, "ПРИ НАЖАТИИ");
        if list.is_empty() {
            ui.label(RichText::new("Ничего: добавьте действие ниже").color(MUTED));
        }
        let mut change: Option<Vec<String>> = None;
        for (i, a) in actions.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(
                    RichText::new(format!("{}. ", i + 1))
                        .monospace()
                        .color(MUTED),
                );
                ui.label(RichText::new(a).monospace().color(TEXT))
                    .on_hover_text(action_hint(a));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if named_icon(ui, Glyph::Close, SMALL_ICON, "Убрать действие", "", true)
                        .clicked()
                    {
                        list.remove(i);
                        change = Some(list.clone());
                    }
                    if named_icon(
                        ui,
                        Glyph::Down,
                        SMALL_ICON,
                        "Позже",
                        "",
                        i + 1 < actions.len(),
                    )
                    .clicked()
                    {
                        list.swap(i, i + 1);
                        change = Some(list.clone());
                    }
                    if named_icon(ui, Glyph::Up, SMALL_ICON, "Раньше", "", i > 0).clicked() {
                        list.swap(i, i - 1);
                        change = Some(list.clone());
                    }
                });
            });
        }
        ui.add_space(GAP_M);
        let mut add: Option<String> = None;
        ui.menu_button("+ Действие", |ui| {
            ui.label(RichText::new("Команды").small().color(TEXT_DIM));
            ui.menu_button("Открыть экран", |ui| {
                for n in &names {
                    if ui.button(n.as_str()).clicked() {
                        add = Some(format!("open({n})"));
                    }
                }
            });
            for (text, call) in [
                ("Назад", "back()"),
                ("Спрятать интерфейс", "close()"),
                ("Выйти из игры", "quit()"),
                ("Следующий язык", "next_lang()"),
                ("Следующая тема", "next_theme()"),
                ("Написать в консоль", "log(\"нажата\")"),
            ] {
                if ui.button(text).on_hover_text(call).clicked() {
                    add = Some(call.to_owned());
                }
            }
            ui.separator();
            ui.label(RichText::new("Функции скриптов").small().color(TEXT_DIM));
            match &functions {
                Some(f) if !f.is_empty() => {
                    for name in f {
                        if ui.button(format!("{name}()")).clicked() {
                            add = Some(format!("{name}()"));
                        }
                    }
                }
                _ => {
                    ui.label(RichText::new("рядом с экраном нет скриптов .luau").color(MUTED));
                }
            }
            if ui
                .button("Новая функция…")
                .on_hover_text("Пустая функция в скрипте рядом с экраном, кнопка её зовёт")
                .clicked()
            {
                new_fn = Some(String::new());
            }
        });
        if let Some(a) = add {
            list.push(a);
            change = Some(list.clone());
        }
        let fresh = new_fn.is_some();
        if fresh {
            self.new_fn = new_fn;
            self.logic_note = None;
        }
        let mut create = None;
        if let Some(name) = self.new_fn.as_mut() {
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(egui::Id::unique("ui-new-fn"))
                        .hint_text("имя функции: start_game")
                        .desired_width(180.0),
                );
                if fresh {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Создать").clicked() || enter {
                    create = Some(name.trim().to_owned());
                }
            });
        }
        if let Some(name) = create {
            let (dir, file) = (open.dir.clone(), open.file.clone());
            match super::ui_actions::add_function(&dir, &file, &name) {
                Ok(script) => {
                    self.new_fn = None;
                    let script = script
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.logic_note = Some(format!(
                        "Функция {name}() — в {script}: что она делает, пишется там"
                    ));
                    list.push(format!("{name}()"));
                    change = Some(list.clone());
                    if let Some(o) = self.open.as_mut() {
                        o.functions = folder_functions(&dir);
                    }
                }
                Err(e) => self.logic_note = Some(e),
            }
        }
        if let Some(n) = &self.logic_note {
            ui.label(RichText::new(n.as_str()).small().color(TEXT_DIM));
        }
        ui.add_space(GAP_L);
        heading(ui, "КНОПКА");
        let mut off = disabled;
        if ui
            .checkbox(&mut off, "Выключена")
            .on_hover_text(".disabled(): видна бледной, не нажимается")
            .changed()
        {
            let e = if off {
                Edit::Set("disabled", String::new())
            } else {
                Edit::Remove("disabled")
            };
            self.apply(&e, pos);
        }
        if !problems.is_empty() {
            ui.add_space(GAP_L);
            heading(ui, "ОТЛАДЧИК");
            for p in problems {
                ui.label(RichText::new(p).small().color(WARN));
            }
        }
        if let Some(list) = change {
            self.apply(&Edit::Actions(list), pos);
        }
    }

    /// Кнопки открытого экрана и что они делают: щелчок выбирает кнопку.
    fn button_list(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        ui.label(
            RichText::new("Выберите кнопку на экране или в дереве: здесь — что она делает")
                .color(MUTED),
        );
        ui.add_space(GAP_L);
        heading(ui, "КНОПКИ ЭКРАНА");
        let mut buttons = Vec::new();
        fn walk(el: &Element, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if el.type_name == "Button" {
                out.push(path.clone());
                return;
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                walk(c, path, out);
                path.pop();
            }
        }
        if let Some(root) = screen.root() {
            for (i, c) in root.children.iter().enumerate() {
                walk(c, &mut vec![i], &mut buttons);
            }
        }
        if buttons.is_empty() {
            ui.label(RichText::new("На экране нет кнопок").color(MUTED));
        }
        let mut pick = None;
        for p in buttons {
            let Some(el) = screen.element(&p) else {
                continue;
            };
            let does = if el.actions.is_empty() {
                "ничего".to_owned()
            } else {
                el.actions
                    .iter()
                    .map(|a| format!("{}()", a.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let r = ui.selectable_label(false, title(el, screen, &p));
            r.clone().on_hover_text(does.clone());
            ui.label(
                RichText::new(format!("    → {does}"))
                    .small()
                    .color(TEXT_DIM),
            );
            if r.clicked() {
                pick = Some(p);
            }
        }
        if let Some(p) = pick {
            for n in 1..p.len() {
                open.closed.remove(&p[..n]);
            }
            open.selected = Some(p);
        }
    }

    /// Правая панель «Стиль»: свойства выбранного блока (настройки просмотра — под
    /// шестерёнкой в строке вкладок, И.11н).
    pub(crate) fn props(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt("ui-props")
            .auto_shrink(false)
            .show(ui, |ui| self.block_props(ui));
    }

    /// Свойства выбранного блока.
    fn block_props(&mut self, ui: &mut Ui) {
        // «Отменить» видно и без выбранного блока: после «Убрать» выбора уже нет.
        if let Some(open) = self.open.as_ref() {
            let can = open.steps.can_undo();
            if named_icon(
                ui,
                Glyph::Undo,
                ICON,
                "Отменить",
                "Вернуть файл, каким он был до последней правки отсюда",
                can,
            )
            .clicked()
            {
                self.undo();
            }
            ui.add_space(GAP_M);
        }
        if self.about(ui) {
            self.block_buttons(ui);
            self.edit_card(ui);
            self.origins(ui);
        }
    }

    /// «Настройки»: в каком окне, теме и языке смотреть экран и что позади.
    fn settings(&mut self, ui: &mut Ui) {
        heading(ui, "НАСТРОЙКИ ПРОСМОТРА");
        let (frame, level) = (&mut self.frame, &mut self.level_behind);
        let screen = self.open.as_mut().and_then(|o| o.screen.as_mut());
        egui::Grid::new("ui-settings")
            .num_columns(2)
            .spacing([GAP_L, GAP_M])
            .show(ui, |ui| {
                ui.label("Окно игры");
                egui::ComboBox::from_id_salt("ui_frame")
                    .selected_text(FRAMES[*frame].0)
                    .width(200.0)
                    .height(400.0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in FRAMES.iter().enumerate() {
                            ui.selectable_value(frame, i, *name);
                        }
                    })
                    .response
                    .on_hover_text(
                        "Как экран выглядит в окне такого размера. Раскладка та же, что в игре",
                    );
                ui.end_row();
                if let Some(screen) = screen {
                    // Тема и язык: как экран выглядит в других темах и как помещаются слова.
                    let themes: Vec<String> =
                        screen.themes().iter().map(|t| (*t).to_owned()).collect();
                    if !themes.is_empty() {
                        let now = screen.theme().unwrap_or("—").to_owned();
                        ui.label("Тема");
                        egui::ComboBox::from_id_salt("ui-theme")
                            .selected_text(now.as_str())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for t in &themes {
                                    if ui.selectable_label(*t == now, t.as_str()).clicked() {
                                        let _ = screen.set_theme(t);
                                    }
                                }
                            });
                        ui.end_row();
                    }
                    let langs: Vec<(String, String)> = screen
                        .languages()
                        .map(|(c, n)| (c.to_owned(), n.to_owned()))
                        .collect();
                    if langs.len() > 1 {
                        let now = screen.lang().to_owned();
                        let label = langs
                            .iter()
                            .find(|(c, _)| *c == now)
                            .map_or(now.clone(), |(_, n)| n.clone());
                        ui.label("Язык");
                        egui::ComboBox::from_id_salt("ui-lang")
                            .selected_text(label)
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for (code, name) in &langs {
                                    if ui.selectable_label(*code == now, name.as_str()).clicked() {
                                        let _ = screen.set_lang(code);
                                    }
                                }
                            });
                        ui.end_row();
                    }
                }
                ui.label("Позади");
                ui.checkbox(level, "Уровень").on_hover_text(
                    "Показать экран поверх открытого уровня, как в игре. Без галочки — \
                     ровный фон",
                );
                ui.end_row();
            });
    }

    /// Окна «Открыть», «Создать», «Импорт» поверх редактора.
    fn dialogs(&mut self, ctx: &egui::Context) {
        let (Some(mut dialog), Some(project)) = (self.dialog.take(), self.project.clone()) else {
            return;
        };
        let mut keep = true;
        let mut reopen = None;
        let modal = egui::Modal::new(egui::Id::unique("ui-dialog")).show(ctx, |ui| {
            // «Открыть» шире: в строку встают четыре снимка экранов.
            ui.set_width(if matches!(dialog, Dialog::Open { .. }) {
                1000.0
            } else {
                560.0
            });
            keep = match &mut dialog {
                Dialog::Open {
                    find,
                    files,
                    outside,
                    note,
                } => {
                    let (keep, moved) = self.open_dialog(ui, &project, find, files, outside, note);
                    if let Some(moved) = moved {
                        // Файл перенесён в ui/: списки — заново.
                        reopen = Some(open_list(&project, std::mem::take(find), Some(moved)));
                    }
                    keep
                }
                Dialog::Create { name, folder, note } => {
                    self.create_dialog(ui, &project, name, folder, note)
                }
                Dialog::Import {
                    at,
                    typed,
                    picked,
                    note,
                } => self.import_dialog(ui, at, typed, picked, note),
            };
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(d) = reopen {
            dialog = d;
        }
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// «Открыть»: все файлы `.rui` проекта по папкам, `ui/` первой, и экраны в каждом.
    /// Щелчок по экрану открывает файл и показывает этот экран.
    fn open_dialog(
        &mut self,
        ui: &mut Ui,
        project: &Path,
        find: &mut String,
        files: &[ScreenFile],
        outside: &[PathBuf],
        note: &Option<String>,
    ) -> (bool, Option<String>) {
        ui.label(RichText::new("Открыть экран").size(FONT_TITLE).color(TEXT));
        ui.label(
            RichText::new(
                "Все экраны игры лежат в папке ui/ проекта, свои папки внутри неё — группы. \
                 Стили, темы, шрифты и языки — в служебных папках ui/, здесь их нет.",
            )
            .small()
            .color(MUTED),
        );
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(TEXT_DIM));
        }
        ui.add(
            egui::TextEdit::singleline(find)
                .id(egui::Id::unique("ui-open-find"))
                .hint_text("найти файл или экран")
                .desired_width(f32::INFINITY),
        );
        let needle = find.to_lowercase();
        let now = self.open.as_ref().map(|o| {
            let screen = o.screen.as_ref().map(|s| s.current().to_owned());
            (Self::path_of(o), screen)
        });
        let mut keep = true;
        let mut chosen: Option<(PathBuf, String, Option<String>)> = None;
        let mut all_tabs: Option<(PathBuf, String, Vec<String>)> = None;
        let mut to_move: Option<PathBuf> = None;
        let tall = (ui.ctx().content_rect().height() - 260.0).clamp(300.0, 820.0);
        egui::ScrollArea::vertical()
            .max_height(tall)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut folder: Option<&Path> = None;
                let shown: Vec<&ScreenFile> = files
                    .iter()
                    .filter(|f| {
                        f.rel.to_string_lossy().to_lowercase().contains(&needle)
                            || f.shots
                                .iter()
                                .any(|s| s.name.to_lowercase().contains(&needle))
                    })
                    .collect();
                if shown.is_empty() {
                    ui.label(RichText::new("Экранов в ui/ не нашлось").color(MUTED));
                }
                for ScreenFile { rel, shots, used } in shown {
                    let parent = rel.parent().unwrap_or(Path::new(""));
                    if folder != Some(parent) {
                        folder = Some(parent);
                        ui.add_space(GAP_M);
                        let name = format!("{}/", parent.to_string_lossy().replace('\\', "/"));
                        ui.label(RichText::new(name).small().color(TEXT_DIM));
                    }
                    let file = rel
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let path = project.join(rel);
                    let this = now.as_ref().filter(|(p, _)| *p == path);
                    let text = if self.is_open(&path) {
                        format!("{file} · открыт")
                    } else {
                        file.clone()
                    };
                    ui.horizontal(|ui| {
                        paint_file(ui);
                        // Связь с игрой — в коде; здесь только справка, откуда файл зовут.
                        let hint = if used.is_empty() {
                            format!(
                                "{}\nВ сценах и скриптах проекта этот файл не упоминается",
                                rel.display()
                            )
                        } else {
                            format!("{}\nУпоминается в: {}", rel.display(), used.join(", "))
                        };
                        if ui
                            .selectable_label(false, RichText::new(text).color(TEXT))
                            .on_hover_text(hint)
                            .clicked()
                        {
                            chosen = Some((project.join(parent), file.clone(), None));
                        }
                        // Все экраны файла — каждый в своей вкладке (И.11н).
                        if shots.len() > 1
                            && named_icon(
                                ui,
                                Glyph::Tiles,
                                SMALL_ICON,
                                "Открыть все экраны во вкладках",
                                "Каждый экран этого файла — в своей вкладке",
                                true,
                            )
                            .clicked()
                        {
                            all_tabs = Some((
                                project.join(parent),
                                file.clone(),
                                shots.iter().map(|s| s.name.clone()).collect(),
                            ));
                        }
                    });
                    // Экраны файла плитками со снимком, как модели в «Ассетах».
                    ui.horizontal_wrapped(|ui| {
                        for shot in shots {
                            let on = this.is_some_and(|(_, s)| s.as_deref() == Some(&shot.name));
                            if shot_tile(ui, shot, on)
                                .on_hover_text(format!("Экран {} из {file}", shot.name))
                                .clicked()
                            {
                                chosen = Some((
                                    project.join(parent),
                                    file.clone(),
                                    Some(shot.name.clone()),
                                ));
                            }
                        }
                    });
                }
                // Экраны вне ui/ игра не найдёт: предупредить и предложить перенести.
                if !outside.is_empty() {
                    ui.add_space(GAP_L);
                    ui.label(
                        RichText::new("Вне папки ui/ — игра эти экраны не видит")
                            .small()
                            .color(BAD),
                    );
                    for rel in outside {
                        ui.horizontal(|ui| {
                            paint_file(ui);
                            ui.label(
                                RichText::new(rel.to_string_lossy().replace('\\', "/"))
                                    .color(TEXT_DIM),
                            );
                            if ui
                                .button("Перенести в ui/")
                                .on_hover_text(
                                    "Файл и его стили и темы переедут в ui/ \
                                     (занятые имена получат номер)",
                                )
                                .clicked()
                            {
                                to_move = Some(rel.clone());
                            }
                        });
                    }
                }
            });
        if let Some((dir, file, screen)) = chosen {
            self.open_at(&dir, &file);
            if let Some(name) = screen {
                self.show_screen(&name);
            }
            keep = false;
        }
        if let Some((dir, file, names)) = all_tabs {
            for n in &names {
                self.open_screen_tab(&dir, &file, n);
            }
            keep = false;
        }
        let moved = to_move.map(|rel| {
            let done = move_into_ui(project, &rel);
            if let Some(dir) = self.dir.clone() {
                self.files = rui_files(&dir);
            }
            done
        });
        ui.add_space(GAP_M);
        if ui.button("Закрыть").clicked() {
            keep = false;
        }
        (keep, moved)
    }

    /// Показать экран `name` открытого файла: выбор и свёрнутые ветки — с нуля.
    fn show_screen(&mut self, name: &str) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        if screen.current() == name || !screen.names().any(|n| n == name) {
            return;
        }
        screen.show(name);
        screen.restart_enter();
        open.selected = None;
        open.closed.clear();
        open.hidden.clear();
        open.locked.clear();
        open.renaming = None;
    }

    /// «Создать»: имя и папка нового файла (стандартная — `ui/`).
    fn create_dialog(
        &mut self,
        ui: &mut Ui,
        project: &Path,
        name: &mut String,
        folder: &mut String,
        note: &mut Option<String>,
    ) -> bool {
        ui.label(
            RichText::new("Новый файл экрана")
                .size(FONT_TITLE)
                .color(TEXT),
        );
        let mut go = false;
        egui::Grid::new("ui-create")
            .num_columns(2)
            .spacing([GAP_L, GAP_M])
            .show(ui, |ui| {
                ui.label("Имя");
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(egui::Id::unique("ui-create-name"))
                        .hint_text("menu")
                        .desired_width(300.0),
                );
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
                ui.label("Папка");
                // Экраны живут только в ui/ (И.11п): вписывают лишь папку внутри неё.
                ui.horizontal(|ui| {
                    ui.label(RichText::new("ui/").color(TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(folder)
                            .id(egui::Id::unique("ui-create-folder"))
                            .hint_text("пусто — сама ui/, или menu, hud…")
                            .desired_width(260.0),
                    )
                    .on_hover_text("Своя папка внутри ui/ — группа экранов. Пусто — сама ui/");
                });
                ui.end_row();
            });
        ui.label(
            RichText::new(format!("Будет файл {}", ui_path(folder, &rui_name(name))))
                .small()
                .color(MUTED),
        );
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(BAD));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            go |= ui.button("Создать файл").clicked();
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        // Не новый файл, а ещё один экран в открытом (раньше — плитка в «Открыть»).
        if let Some(o) = self.open.as_ref() {
            ui.separator();
            let file = o.file.clone();
            if ui
                .button("Новый экран в открытом файле")
                .on_hover_text(format!("Пустой экран в конце {file}"))
                .clicked()
            {
                self.run(vec![Op::NewScreen]);
                keep = false;
            }
        }
        if go {
            match new_file(project, folder, name) {
                Ok((dir, file)) => {
                    if Some(&dir) == self.dir.as_ref() {
                        self.files = rui_files(&dir);
                    }
                    self.open_at(&dir, &file);
                    keep = false;
                }
                Err(e) => *note = Some(e),
            }
        }
        keep
    }

    /// «Импорт»: выбрать файлы `.rui` в другой папке; они и их стили и темы копируются в
    /// `ui/` проекта.
    fn import_dialog(
        &mut self,
        ui: &mut Ui,
        at: &mut PathBuf,
        typed: &mut String,
        picked: &mut Vec<PathBuf>,
        note: &mut Option<String>,
    ) -> bool {
        ui.label(
            RichText::new("Перенести экраны из другого проекта")
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Отметьте файлы .rui: они вместе со своими стилями и темами скопируются в ui/ \
                 этого проекта. Что там уже есть, не перезаписывается.",
            )
            .small()
            .color(MUTED),
        );
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(typed)
                    .id(egui::Id::unique("ui-import-path"))
                    .desired_width(400.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Перейти").clicked() || enter) && Path::new(typed.trim()).is_dir()
            {
                *at = PathBuf::from(typed.trim());
            }
        });
        let up = at.parent().map(Path::to_path_buf);
        if ui
            .add_enabled(up.is_some(), egui::Button::new("Папка выше"))
            .clicked()
            && let Some(up) = up
        {
            *at = up;
            *typed = at.display().to_string();
        }
        let (dirs, files) = folder_entries(at);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for d in &dirs {
                    let name = d
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if ui.selectable_label(false, format!("{name}/")).clicked() {
                        *at = d.clone();
                        *typed = at.display().to_string();
                    }
                }
                for f in &files {
                    let name = f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut on = picked.contains(f);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            picked.push(f.clone());
                        } else {
                            picked.retain(|p| p != f);
                        }
                    }
                }
                if dirs.is_empty() && files.is_empty() {
                    ui.label(RichText::new("Здесь нет папок и файлов .rui").color(MUTED));
                }
            });
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(TEXT_DIM));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            let go = ui
                .add_enabled(
                    !picked.is_empty() && self.dir.is_some(),
                    egui::Button::new(format!("Перенести ({})", picked.len())),
                )
                .clicked();
            if go && let Some(dir) = self.dir.clone() {
                let done = import(&dir, picked);
                for f in &done.opened {
                    self.open_at(&dir, f);
                }
                self.files = rui_files(&dir);
                *note = Some(done.report());
                picked.clear();
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }

    /// Что за блок: имя, файл, место, классы. `false` — блок не выбран.
    fn about(&self, ui: &mut Ui) -> bool {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return false;
        };
        let Some(screen) = open.screen.as_ref() else {
            return false;
        };
        let Some(path) = &open.selected else {
            ui.label(RichText::new("Щёлкните блок на экране или в дереве слева.").color(TEXT_DIM));
            return false;
        };
        let Some(el) = screen.element(path) else {
            return false;
        };
        ui.label(
            RichText::new(title(el, screen, path))
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        let file = screen.file_name(usize::from(el.pos.file)).unwrap_or("?");
        ui.label(
            RichText::new(format!("{file}, строка {}", el.pos.line))
                .small()
                .color(MUTED),
        );
        ui.add_space(GAP_L);
        let row = |ui: &mut Ui, name: &str, value: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).color(MUTED));
                ui.label(RichText::new(value).color(TEXT));
            });
        };
        if let Some(r) = screen.block_rect(path) {
            let scale = 1080.0 / screen_height(screen);
            row(
                ui,
                "Место и размер:",
                format!(
                    "{:.0}, {:.0} — {:.0} × {:.0}",
                    r[0] * scale,
                    r[1] * scale,
                    (r[2] - r[0]) * scale,
                    (r[3] - r[1]) * scale
                ),
            );
        } else {
            row(ui, "На экране:", "не виден".into());
        }
        if !el.classes.is_empty() {
            row(ui, "Классы:", el.classes.join(", "));
        }
        if let Some(id) = &el.id {
            row(ui, "Имя (.id):", id.clone());
        }
        if let Kind::Text(_) = &el.kind
            && let Some(t) = screen.text_inside(path)
        {
            row(ui, "Текст:", format!("«{t}»"));
        }
        if !el.actions.is_empty() {
            let acts: Vec<String> = el
                .actions
                .iter()
                .map(|a| format!("{}({})", a.name, a.args.len()))
                .collect();
            row(ui, "Нажатие:", acts.join(", "));
        }
        if let Some(b) = &el.bind {
            row(ui, "Связь:", format!("${}", b.path));
        }
        true
    }

    /// «Откуда взялось»: каждое свойство и его источник, перебитые зачёркнуты.
    fn origins(&self, ui: &mut Ui) {
        let Some(el) = self
            .open
            .as_ref()
            .and_then(|o| o.screen.as_ref()?.element(o.selected.as_ref()?))
        else {
            return;
        };
        ui.add_space(GAP_L);
        heading(ui, "ОТКУДА ВЗЯЛОСЬ");
        ui.ctx().request_repaint_after(SETTLE);
        if el.origins.is_empty() {
            ui.label(RichText::new("Свойств нет: всё как у блока по умолчанию.").color(MUTED));
        }
        // Последний источник победил: он сверху.
        let mut seen = HashSet::new();
        for (name, from) in el.origins.iter().rev() {
            let won = seen.insert(name.clone());
            let color = if won { TEXT } else { MUTED };
            ui.horizontal_wrapped(|ui| {
                let mut n = RichText::new(format!(".{name}")).monospace().color(color);
                if !won {
                    n = n.strikethrough();
                }
                ui.label(n);
                ui.label(RichText::new(from).small().color(MUTED));
            });
        }
    }

    /// «Копия», «Выше», «Ниже», «Убрать» у выбранного блока.
    fn block_buttons(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.clone()) else {
            return;
        };
        if inside_button(screen, &path) {
            return;
        }
        let sibling = |d: isize| {
            let (last, parent) = path.split_last()?;
            let i = last.checked_add_signed(d)?;
            let mut p = parent.to_vec();
            p.push(i);
            screen.element(&p).map(|e| (e.pos.line, e.pos.column))
        };
        let (up, down) = (sibling(-1), sibling(1));
        let mut ops = Vec::new();
        ui.horizontal_wrapped(|ui| {
            if named_icon(
                ui,
                Glyph::Copy,
                ICON,
                "Копия",
                "Такой же блок сразу после этого",
                true,
            )
            .clicked()
            {
                ops.push(Op::Duplicate(path.clone()));
            }
            if named_icon(
                ui,
                Glyph::Up,
                ICON,
                "Выше",
                "Поменять местами с блоком перед ним",
                up.is_some(),
            )
            .clicked()
                && let Some((l, c)) = up
            {
                ops.push(Op::Move(path.clone(), Place::Before(l, c)));
            }
            if named_icon(
                ui,
                Glyph::Down,
                ICON,
                "Ниже",
                "Поменять местами с блоком после него",
                down.is_some(),
            )
            .clicked()
                && let Some((l, c)) = down
            {
                ops.push(Op::Move(path.clone(), Place::After(l, c)));
            }
            if named_icon(
                ui,
                Glyph::Trash,
                ICON,
                "Убрать",
                "Убрать блок со всем, что внутри (можно отменить)",
                true,
            )
            .clicked()
            {
                ops.push(Op::Remove(path.clone()));
            }
        });
        ui.add_space(GAP_M);
        self.run(ops);
    }

    /// Правки строения экрана: каждая пишет файл, перечитывает его и выбирает блок.
    fn run(&mut self, ops: Vec<Op>) {
        for op in ops {
            let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
                return;
            };
            let pos_of = |p: &[usize]| {
                screen
                    .element(p)
                    .filter(|e| e.pos.file == 0)
                    .map(|e| (e.pos.line, e.pos.column))
            };
            let names: Vec<String> = screen.names().map(str::to_owned).collect();
            let done: Result<(String, Option<(u32, u32)>), String> = match &op {
                Op::Insert(place, text) => self.with_src(|src| {
                    reyvec_ui::edit::insert_block(src, *place, text)
                        .map(|p| (p.text, Some((p.line, p.column))))
                }),
                Op::Move(from, place) => match pos_of(from) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::move_block(src, l, c, *place)
                            .map(|p| (p.text, Some((p.line, p.column))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Duplicate(path) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::duplicate_block(src, l, c)
                            .map(|p| (p.text, Some((p.line, p.column))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Remove(path) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::remove_block(src, l, c).map(|t| (t, None))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Rename(path, name) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        let name = name.trim();
                        let t = if name.is_empty() {
                            reyvec_ui::edit::remove_modifier(src, l, c, "id")
                        } else {
                            reyvec_ui::edit::set_modifier(src, l, c, "id", &id_arg(name))
                        };
                        t.map(|t| (t, Some((l, c))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::NewScreen => {
                    let name = (2..)
                        .map(|i| format!("Screen{i}"))
                        .find(|n| !names.contains(n))
                        .unwrap_or_default();
                    self.with_src(|src| {
                        let sep = if src.ends_with('\n') { "" } else { "\n" };
                        Ok((format!("{src}{sep}\nscreen {name} {{\n}}\n"), None))
                    })
                }
            };
            let label = op_label(&op);
            let result = done.and_then(|(text, at)| self.write(label, text).map(|()| at));
            let Some(open) = self.open.as_mut() else {
                return;
            };
            match result {
                Ok(at) => {
                    open.note = None;
                    if matches!(op, Op::NewScreen)
                        && let Some(screen) = open.screen.as_mut()
                        && let Some(last) = screen.names().last().map(str::to_owned)
                    {
                        screen.show(&last);
                    }
                    let screen = open.screen.as_ref();
                    open.selected = at.and_then(|(l, c)| screen.and_then(|s| find_at(s, l, c)));
                    if let Some(p) = &open.selected {
                        for n in 1..p.len() {
                            open.closed.remove(&p[..n]);
                        }
                    }
                }
                Err(e) => open.note = Some(e),
            }
        }
    }

    /// Текст файла открытого экрана, пропущенный через правку `f`.
    fn with_src<T>(&self, f: impl FnOnce(&str) -> Result<T, String>) -> Result<T, String> {
        let Some(open) = self.open.as_ref() else {
            return Err("файл не открыт".into());
        };
        let path = Self::path_of(open);
        let src = std::fs::read_to_string(&path)
            .map_err(|e| format!("Не прочитать {}: {e}", path.display()))?;
        f(&src)
    }

    /// Записать новый текст файла открытого экрана (прежний — в «Отменить») и перечитать.
    fn write(&mut self, label: &str, text: String) -> Result<(), String> {
        let Some(open) = self.open.as_mut() else {
            return Err("файл не открыт".into());
        };
        let path = Self::path_of(open);
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        if old == text {
            return Ok(());
        }
        crate::editor::disk::write(&path, &text)
            .map_err(|e| format!("Не записать {}: {e}", path.display()))?;
        open.steps.push(label, old);
        self.reload();
        Ok(())
    }

    /// Записать правку выбранного блока в файл и сразу перечитать его.
    fn apply(&mut self, edit: &Edit, pos: reyvec_ui::Pos) {
        self.apply_many(std::slice::from_ref(edit), pos);
    }

    /// Несколько правок одного блока одной записью файла (и одним шагом «Отменить»).
    fn apply_many(&mut self, edits: &[Edit], pos: reyvec_ui::Pos) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if pos.file != 0 {
            open.note = Some("Блок из другого файла: его правят там".into());
            return;
        }
        let path = Self::path_of(open);
        let src = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                open.note = Some(format!("Не прочитать {}: {e}", path.display()));
                return;
            }
        };
        let done = edit_text(&src, edits, pos);
        match done {
            Ok(out) if out == src => {}
            Ok(out) => match crate::editor::disk::write(&path, &out) {
                Ok(()) => {
                    let label = edits
                        .first()
                        .map_or_else(|| "правка блока".into(), edit_label);
                    open.steps.push(label, src);
                    open.note = None;
                    self.reload();
                }
                Err(e) => open.note = Some(format!("Не записать {}: {e}", path.display())),
            },
            Err(e) => open.note = Some(e),
        }
    }

    /// «Отменить»: файл, каким он был до последней правки отсюда.
    fn undo(&mut self) {
        self.step_back(true);
    }

    /// Отменить (`back`) или повторить отменённое: нынешний текст файла уходит в другой
    /// список.
    fn step_back(&mut self, back: bool) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let path = Self::path_of(open);
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        let done = if back {
            open.steps.undo(&mut text)
        } else {
            open.steps.redo(&mut text)
        };
        if done.is_none() {
            return;
        }
        match crate::editor::disk::write(&path, &text) {
            Ok(()) => self.reload(),
            Err(e) => {
                // Не записалось: шаг обратно в свой список.
                if back {
                    open.steps.redo(&mut text);
                } else {
                    open.steps.undo(&mut text);
                }
                open.note = Some(format!("Не записать {}: {e}", path.display()));
            }
        }
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в открытом экране (К.3б).
    pub(crate) fn history(&self) -> super::tool::Undo<'_> {
        let steps = self.open.as_ref().map(|o| &o.steps);
        super::tool::Undo {
            undo: steps.and_then(Steps::undo_label),
            redo: steps.and_then(Steps::redo_label),
        }
    }

    /// Отменить (`back`) или вернуть правку экрана — из меню «Правка».
    pub(crate) fn step(&mut self, back: bool) {
        if self.live.is_none() {
            self.step_back(back);
        }
    }

    /// Клавиши правки экрана (И.11м): Ctrl+Z, Ctrl+Y (Ctrl+Shift+Z), Delete, Ctrl+D.
    pub(crate) fn shortcut(&mut self, undo: bool, redo: bool, delete: bool, copy: bool) {
        if self.live.is_some() {
            return;
        }
        if undo {
            self.step_back(true);
        } else if redo {
            self.step_back(false);
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(path) = open.selected.clone() else {
            return;
        };
        if path.is_empty()
            || inside_button(screen, &path)
            || screen.element(&path).is_none_or(|e| e.pos.file != 0)
        {
            return;
        }
        if delete {
            self.run(vec![Op::Remove(path)]);
        } else if copy {
            self.run(vec![Op::Duplicate(path)]);
        }
    }

    /// Карточка «Своё у блока»: что можно поменять мышью. Правка ползунком ждёт
    /// [`SETTLE`], остальные пишутся в файл сразу.
    fn edit_card(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.clone()) else {
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let src = open.src.clone();
        let block = reyvec_ui::edit::block_at(&src, el.pos.line, el.pos.column);
        let own: HashSet<String> = block
            .as_ref()
            .map(|b| {
                b.mods
                    .iter()
                    .filter(|m| !m.inner)
                    .map(|m| m.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut edits: Edits = Vec::new();
        heading(ui, "СВОЁ У БЛОКА");
        // Текст: только строка в кавычках, ключи языка правят в файле.
        let literal = block
            .as_ref()
            .and_then(|b| b.args.clone())
            .is_some_and(|r| src[r].trim_start().starts_with('"'));
        if matches!(el.kind, Kind::Text(_)) || el.type_name == "Button" {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Текст").color(MUTED));
                if literal {
                    let now = screen.text_inside(&path).unwrap_or_default();
                    // Набранное для другого блока не переносится на этот.
                    if open.typing.as_ref().is_some_and(|(p, _)| *p != path) {
                        open.typing = None;
                    }
                    let (_, text) = open
                        .typing
                        .get_or_insert_with(|| (path.clone(), now.clone()));
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    if r.lost_focus() {
                        let (_, t) = open.typing.take().unwrap_or_default();
                        if t != now {
                            edits.push((Edit::Text(t), true));
                        }
                    } else if !r.has_focus() {
                        open.typing = None;
                    }
                } else {
                    ui.label(
                        RichText::new("ключ языка или данные игры — правится в файле")
                            .small()
                            .color(MUTED),
                    );
                }
            });
        }
        let mut chip = |ui: &mut Ui, name: &'static str, edits: &mut Edits| {
            if own.contains(name) {
                if ui
                    .small_button("✕")
                    .on_hover_text("Убрать своё значение: будет как в стиле")
                    .clicked()
                {
                    edits.push((Edit::Remove(name), true));
                }
            } else {
                ui.label(RichText::new("из стиля").small().color(MUTED));
            }
        };
        let color_row =
            |ui: &mut Ui,
             label: &str,
             name: &'static str,
             now: Option<reyvec_vector::Color>,
             edits: &mut Edits,
             chip: &mut dyn FnMut(&mut Ui, &'static str, &mut Edits)| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).color(MUTED));
                    let rgba = now.map_or([0, 0, 0, 0], |c| {
                        c.to_srgb_array()
                            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
                    });
                    let mut c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
                    if egui::color_picker::color_edit_button_srgba(
                        ui,
                        &mut c,
                        egui::color_picker::Alpha::OnlyBlend,
                    )
                    .changed()
                    {
                        let hex = reyvec_ui::edit::hex(c.to_srgba_unmultiplied());
                        edits.push((Edit::Set(name, hex), false));
                    }
                    chip(ui, name, edits);
                });
            };
        color_row(
            ui,
            "Фон",
            "background",
            el.look.background,
            &mut edits,
            &mut chip,
        );
        color_row(
            ui,
            "Цвет текста",
            "color",
            Some(el.color),
            &mut edits,
            &mut chip,
        );
        let number_row = |ui: &mut Ui,
                          label: &str,
                          name: &'static str,
                          now: f32,
                          range: std::ops::RangeInclusive<f32>,
                          edits: &mut Edits| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).color(MUTED));
                let mut v = now;
                let speed = if *range.end() <= 1.0 { 0.01 } else { 0.5 };
                let r = ui.add(egui::DragValue::new(&mut v).range(range).speed(speed));
                if r.changed() {
                    edits.push((Edit::Set(name, reyvec_ui::edit::number(v)), !r.dragged()));
                }
                chip(ui, name, edits);
            });
        };
        number_row(ui, "Шрифт", "font", el.font, 4.0..=200.0, &mut edits);
        number_row(
            ui,
            "Отступ",
            "padding",
            el.placement.padding[0],
            0.0..=400.0,
            &mut edits,
        );
        number_row(
            ui,
            "Скругление",
            "radius",
            el.look.radius,
            0.0..=400.0,
            &mut edits,
        );
        number_row(
            ui,
            "Прозрачность",
            "opacity",
            el.look.opacity,
            0.0..=1.0,
            &mut edits,
        );
        let px = |l: reyvec_ui::model::Len| match l {
            reyvec_ui::model::Len::Px(v) => Some(v),
            _ => None,
        };
        let size = screen.block_rect(&path).map(|r| {
            let scale = 1080.0 / screen_height(screen);
            [(r[2] - r[0]) * scale, (r[3] - r[1]) * scale]
        });
        for (label, name, len, i) in [
            ("Ширина", "width", el.placement.width, 0),
            ("Высота", "height", el.placement.height, 1),
        ] {
            let now = px(len).or(size.map(|s| s[i])).unwrap_or(0.0);
            number_row(ui, label, name, now, 0.0..=4000.0, &mut edits);
        }
        if let Some(n) = &open.note {
            ui.label(RichText::new(n.as_str()).small().color(BAD));
        }
        if block.is_none() && !src.is_empty() {
            ui.label(
                RichText::new("Блок не нашёлся в тексте файла: файл поменяли, он перечитается.")
                    .small()
                    .color(MUTED),
            );
        }
        ui.add_space(GAP_L);
        let pos = el.pos;
        for (edit, now) in edits {
            if now {
                if let Some(o) = self.open.as_mut() {
                    o.pending = None;
                }
                self.apply(&edit, pos);
            } else if let Some(o) = self.open.as_mut() {
                o.pending = Some((edit, pos, Instant::now()));
            }
        }
    }

    /// Окно просмотра: экран рисует движок, здесь — выбор щелчком и обводка. `ppp` —
    /// пикселей на точку интерфейса.
    /// Плавающая панель внизу экрана (И.11з): быстро добавить текст, кнопку, столбец,
    /// строку, прямоугольник (внутрь выбранного или после него), копия и удаление
    /// выбранного, «Отменить».
    fn toolbar(&mut self, ui: &mut Ui, area: Rect) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let selected = open.selected.clone();
        let target = default_place(screen, selected.as_deref());
        let own = selected
            .as_ref()
            .is_some_and(|p| !p.is_empty() && !inside_button(screen, p));
        let can_undo = open.steps.can_undo();
        const ADD: [(&str, &str, &str); 5] = [
            ("Text", "Текст", "Добавить текст"),
            ("Button", "Кнопка", "Добавить кнопку"),
            ("Column", "Столбец", "Добавить столбец"),
            ("Row", "Строка", "Добавить строку"),
            ("Rect", "Прямоугольник", "Добавить прямоугольник"),
        ];
        let width = 8.0 * 30.0 + 9.0 * 2.0 + 2.0 * 9.0 + 2.0 * GAP_M + 4.0;
        let bar = Rect::from_center_size(
            pos2(area.center().x, area.bottom() - GAP_L - 21.0),
            vec2(width, 42.0),
        );
        ui.painter().rect(
            bar,
            12,
            PANEL,
            Stroke::new(LINE, BORDER_STRONG),
            StrokeKind::Inside,
        );
        let mut ops = Vec::new();
        let mut undo = false;
        let hint = "Внутрь выбранного столбца или после выбранного блока";
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(GAP_M, 6.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (shape, lib, name) in ADD {
                    let r = tool_button(ui, name, hint, target.is_some(), |p, c, col| {
                        paint_shape(p, c, shape, col)
                    });
                    if r.clicked()
                        && let Some(place) = target
                        && let Some((.., text)) = LIBRARY.iter().find(|(n, ..)| *n == lib)
                    {
                        ops.push(Op::Insert(place, (*text).to_owned()));
                    }
                }
                tool_sep(ui);
                let glyph = |g: Glyph| {
                    move |p: &egui::Painter, c, col| super::explorer::paint_glyph(p, c, g, col)
                };
                let copy = tool_button(
                    ui,
                    "Копия выбранного",
                    "Такой же блок сразу после",
                    own,
                    glyph(Glyph::Copy),
                );
                let remove = tool_button(
                    ui,
                    "Удалить выбранное",
                    "Блок со всем, что внутри (можно отменить)",
                    own,
                    glyph(Glyph::Trash),
                );
                if let Some(path) = &selected {
                    if copy.clicked() {
                        ops.push(Op::Duplicate(path.clone()));
                    }
                    if remove.clicked() {
                        ops.push(Op::Remove(path.clone()));
                    }
                }
                tool_sep(ui);
                undo = tool_button(
                    ui,
                    "Отменить правку",
                    "Файл, каким он был до последней правки",
                    can_undo,
                    glyph(Glyph::Undo),
                )
                .clicked();
            },
        );
        self.run(ops);
        if undo {
            self.undo();
        }
    }

    pub(crate) fn view(&mut self, ui: &mut Ui, rect: Rect, ppp: f32) {
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        if self.live.is_some() {
            self.live_input(ui, rect, ppp, &response);
            return;
        }
        let Some(open) = self.open.as_mut() else {
            hint(ui, rect, "В папке ui/ проекта нет файлов .rui");
            return;
        };
        let to_px = |p: egui::Pos2| [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp];
        let to_rect = |r: [f32; 4]| {
            Rect::from_min_max(
                pos2(rect.left() + r[0] / ppp, rect.top() + r[1] / ppp),
                pos2(rect.left() + r[2] / ppp, rect.top() + r[3] / ppp),
            )
        };
        let Some(screen) = open.screen.as_ref() else {
            if let Some(e) = &open.error {
                hint(ui, rect, e);
            }
            return;
        };
        // Спрятанные и закреплённые блоки щелчок проходит насквозь: выбирается тот, в
        // ком они лежат.
        let (hidden, locked) = (&open.hidden, &open.locked);
        // Щелчок по надписи кнопки выбирает саму кнопку: у неё рамка и ручки.
        let pick = |p: egui::Pos2| {
            pick_through(screen, to_px(p), hidden, locked).map(|p| own_block(screen, p))
        };
        open.hovered = response.hover_pos().and_then(pick);
        let mut jump_to = None;
        if response.clicked() {
            open.selected = response.interact_pointer_pos().and_then(pick);
            // В текстовом режиме выбранный блок виден и в тексте (И.11о).
            jump_to = open
                .selected
                .as_ref()
                .and_then(|p| screen.element(p))
                .filter(|e| e.pos.file == 0)
                .map(|e| (Self::path_of(open), e.pos.line));
            if let Some(p) = &open.selected {
                // Ветки до выбранного блока раскрыты.
                for n in 1..p.len() {
                    open.closed.remove(&p[..n]);
                }
            }
        }
        // Блок тащат с экрана; бросают на блок (внутрь столбца, перед или после) или на
        // пустое место (в конец экрана).
        if response.drag_started()
            && let Some(p) = response
                .interact_pointer_pos()
                .and_then(pick)
                .map(|p| own_block(screen, p))
        {
            response.dnd_set_drag_payload(Dragged::Block(p));
        }
        let pointer = ui.ctx().pointer_latest_pos();
        let drop_at = |p: egui::Pos2| -> Option<(Place, Rect, Zone)> {
            match screen.block_at(to_px(p)).map(|p| own_block(screen, p)) {
                Some(path) if !path.is_empty() => {
                    let el = screen.element(&path)?;
                    let r = to_rect(screen.block_rect(&path)?);
                    let z = zone(r, p.y, is_container(el));
                    Some((z.place(el), r, z))
                }
                _ => {
                    let root = screen.root()?;
                    Some((Zone::Inside.place(root), rect, Zone::Inside))
                }
            }
        };
        let mut ops = Vec::new();
        if response.dnd_hover_payload::<Dragged>().is_some()
            && let Some((_, r, z)) = pointer.and_then(drop_at)
        {
            mark(&ui.painter_at(rect), r, z);
        }
        if let Some(d) = response.dnd_release_payload::<Dragged>()
            && let Some((place, ..)) = pointer.and_then(drop_at)
        {
            ops.push(op_for(&d, place));
        }
        let painter = ui.painter_at(rect);
        // Углы рамки блока на окне редактора: с поворотом (И.11ж) рамка повёрнута.
        let corners = |r: [f32; 4], t: reyvec_ui::Turn| {
            [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|p| {
                let q = reyvec_ui::turn_point(t, p);
                pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
            })
        };
        let outline = |pts: [egui::Pos2; 4], stroke: Stroke| {
            painter.add(egui::Shape::closed_line(pts.to_vec(), stroke));
        };
        // Блок, который тащат по экрану (И.11м), едет за мышью полупрозрачной копией рамки:
        // видно, что и куда несут; место в раскладке — по синей черте.
        if let Some(d) = egui::DragAndDrop::payload::<Dragged>(ui.ctx())
            && let Dragged::Block(p) = d.as_ref()
            && let (Some(at), Some(from)) = (pointer, ui.input(|i| i.pointer.press_origin()))
            && rect.contains(from)
            && let Some((r, t)) = screen.block_frame(p)
        {
            let shift = at - from;
            let pts = corners(r, t).map(|q| q + shift);
            painter.add(egui::Shape::convex_polygon(
                pts.to_vec(),
                SELECT.gamma_multiply(0.2),
                Stroke::new(1.5, SELECT),
            ));
        }
        if let Some((r, t)) = open.hovered.as_ref().and_then(|p| screen.block_frame(p))
            && open.hovered != open.selected
        {
            outline(corners(r, t), Stroke::new(1.0, SELECT.gamma_multiply(0.6)));
        }
        let mut frame_edit: Option<(Vec<Edit>, reyvec_ui::Pos)> = None;
        let mut frame_now: Option<(Vec<Edit>, reyvec_ui::Pos)> = None;
        if let Some(path) = open.selected.clone()
            && let Some((r, t)) = screen.block_frame(&path)
        {
            outline(corners(r, t), Stroke::new(2.0, ACCENT));
            // «Фокус»: рамка мигает, пока не выйдет время.
            if let Some(until) = open.flash {
                let left = until
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32();
                if left > 0.0 {
                    let pulse = (left * 10.0).sin().abs();
                    let grow = (3.0 + 3.0 * pulse) * ppp;
                    outline(
                        corners([r[0] - grow, r[1] - grow, r[2] + grow, r[3] + grow], t),
                        Stroke::new(2.0, SELECT.gamma_multiply(0.4 + 0.6 * pulse)),
                    );
                    ui.ctx().request_repaint();
                } else {
                    open.flash = None;
                }
            }
            // Ручки размера и поворота (И.11з): у своего блока этого файла, не у надписи
            // кнопки и не у закреплённого.
            let el = screen.element(&path);
            let can = el.is_some_and(|e| e.pos.file == 0)
                && !inside_button(screen, &path)
                && !(1..=path.len()).any(|n| open.locked.contains(&path[..n]));
            if can && let Some(el) = el {
                let k = 1080.0 / screen_height(screen);
                let (done, now) = frame_handles(
                    ui,
                    &painter,
                    FrameView {
                        rect,
                        ppp,
                        k,
                        block: r,
                        turn: t,
                        degrees: el.look.rotate,
                    },
                    &mut open.grab,
                );
                frame_edit = done.map(|e| (e, el.pos));
                frame_now = now.map(|e| (e, el.pos));
            }
        }
        if let Some(e) = &open.error {
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 28.0));
            painter.rect_filled(bar, 0, Color32::from_rgba_unmultiplied(60, 16, 16, 230));
            painter.text(
                bar.left_center() + vec2(GAP_L, 0.0),
                egui::Align2::LEFT_CENTER,
                e,
                egui::FontId::proportional(FONT_BODY),
                BAD,
            );
        }
        self.run(ops);
        if let Some((edits, pos)) = frame_edit {
            self.preview = None;
            self.apply_many(&edits, pos);
        }
        self.show_preview(frame_now);
        if let Some((path, line)) = jump_to
            && let Some(t) = self.text.as_mut().filter(|t| t.path == path)
        {
            t.go_line(line);
        }
        if self.mode == Mode::Visual {
            self.toolbar(ui, rect);
        }
    }
}

/// Выбор и свёрнутые ветки дерева.
struct TreeView<'a> {
    selected: &'a mut Option<Vec<usize>>,
    hovered: &'a Option<Vec<usize>>,
    closed: &'a mut HashSet<Vec<usize>>,
    hidden: &'a mut HashSet<Vec<usize>>,
    locked: &'a mut HashSet<Vec<usize>>,
    renaming: &'a mut Option<(Vec<usize>, String)>,
    flash: &'a mut Option<Instant>,
    /// Что бросили на строку дерева.
    ops: &'a mut Vec<Op>,
}

/// Куда на строке или блоке бросили: верх — перед, низ — после, середина столбца — внутрь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Before,
    Inside,
    After,
}

impl Zone {
    fn place(self, el: &Element) -> Place {
        let (l, c) = (el.pos.line, el.pos.column);
        match self {
            Zone::Before => Place::Before(l, c),
            Zone::Inside => Place::Inside(l, c),
            Zone::After => Place::After(l, c),
        }
    }
}

fn zone(rect: Rect, y: f32, container: bool) -> Zone {
    let f = (y - rect.top()) / rect.height().max(1.0);
    match (container, f) {
        (true, f) if f < 0.25 => Zone::Before,
        (true, f) if f > 0.75 => Zone::After,
        (true, _) => Zone::Inside,
        (false, f) if f < 0.5 => Zone::Before,
        _ => Zone::After,
    }
}

/// Подсветка, куда ляжет брошенный блок.
fn mark(p: &egui::Painter, r: Rect, z: Zone) {
    let s = Stroke::new(2.0, ACCENT);
    match z {
        Zone::Before => {
            p.hline(r.x_range(), r.top(), s);
        }
        Zone::After => {
            p.hline(r.x_range(), r.bottom(), s);
        }
        Zone::Inside => {
            p.rect_stroke(r, 2, s, StrokeKind::Inside);
        }
    }
}

fn is_container(el: &Element) -> bool {
    CONTAINERS.contains(&el.type_name.as_str())
}

/// Блок внутри кнопки — её надпись, а не блок файла: его не тащат и не убирают.
fn inside_button(s: &UiScreen, path: &[usize]) -> bool {
    (1..path.len()).any(|n| {
        s.element(&path[..n])
            .is_some_and(|e| e.type_name == "Button")
    })
}

/// Блок файла под мышью: надпись кнопки — это сама кнопка.
/// Текст файла после правок `edits` блока на месте `pos`.
fn edit_text(src: &str, edits: &[Edit], pos: reyvec_ui::Pos) -> Result<String, String> {
    edits
        .iter()
        .try_fold(src.to_owned(), |text, edit| match edit {
            Edit::Set(name, args) => {
                reyvec_ui::edit::set_modifier(&text, pos.line, pos.column, name, args)
            }
            Edit::Remove(name) => {
                reyvec_ui::edit::remove_modifier(&text, pos.line, pos.column, name)
            }
            Edit::Text(t) => reyvec_ui::edit::set_text(&text, pos.line, pos.column, t),
            Edit::Size(w, h) => set_size(&text, pos, *w, *h),
            Edit::Actions(list) => {
                super::ui_actions::set_actions(&text, pos.line, pos.column, list)
            }
        })
}

/// Новый размер блока в тексте файла: свой `.size(ш, в)` правится (и свои `.width` /
/// `.height` той же стороны, которые перебили бы его, убираются), без него — `.width`
/// и `.height`.
fn set_size(
    src: &str,
    pos: reyvec_ui::Pos,
    w: Option<f32>,
    h: Option<f32>,
) -> Result<String, String> {
    let (l, c) = (pos.line, pos.column);
    let block = reyvec_ui::edit::block_at(src, l, c).ok_or("блок не найден в файле")?;
    let size = block
        .mods
        .iter()
        .rev()
        .find(|m| m.name == "size" && !m.inner)
        .and_then(|m| m.args.clone())
        .map(|r| src[r].to_owned());
    let num = reyvec_ui::edit::number;
    let Some(old) = size else {
        let mut t = src.to_owned();
        if let Some(w) = w {
            t = reyvec_ui::edit::set_modifier(&t, l, c, "width", &num(w))?;
        }
        if let Some(h) = h {
            t = reyvec_ui::edit::set_modifier(&t, l, c, "height", &num(h))?;
        }
        return Ok(t);
    };
    let mut parts = old.split(',').map(|p| p.trim().to_owned());
    let ow = parts.next().unwrap_or_default();
    let oh = parts.next().unwrap_or_else(|| ow.clone());
    let args = format!("{}, {}", w.map_or(ow, num), h.map_or(oh, num));
    let mut t = reyvec_ui::edit::set_modifier(src, l, c, "size", &args)?;
    if w.is_some() {
        t = reyvec_ui::edit::remove_modifier(&t, l, c, "width")?;
    }
    if h.is_some() {
        t = reyvec_ui::edit::remove_modifier(&t, l, c, "height")?;
    }
    Ok(t)
}

/// Подсказка к действию кнопки: что делает команда движка или что это функция скрипта.
fn action_hint(action: &str) -> String {
    let name = action.split('(').next().unwrap_or(action).trim();
    reyvec_ui::model::COMMANDS
        .iter()
        .find(|(c, ..)| *c == name)
        .map_or_else(
            || format!("функция {name}() из скрипта .luau (или игры)"),
            |(.., hint)| (*hint).to_owned(),
        )
}

/// Рамка выбранного блока на окне просмотра: где окно, пикселей окна на точку egui,
/// пикселей экрана 1920×1080 на пиксель окна, прямоугольник блока до поворота, поворот и
/// угол `.rotate` блока.
struct FrameView {
    rect: Rect,
    ppp: f32,
    k: f32,
    block: [f32; 4],
    turn: reyvec_ui::Turn,
    degrees: f32,
}

/// Ручка поворота — над серединой верхней стороны, точек egui.
const TURN_REACH: f32 = 26.0;

/// Ручки рамки выбранного блока (И.11з): восемь квадратиков меняют ширину и высоту,
/// кружок над верхней стороной поворачивает. Пока тянут — видна новая рамка и правка
/// для показа (вторая в ответе); когда отпустили — правки для файла (первая) (`.width`, `.height` в пикселях экрана 1920×1080 или
/// `.rotate` в градусах; с Shift поворот шагами по 15°).
fn frame_handles(
    ui: &mut Ui,
    painter: &egui::Painter,
    v: FrameView,
    grab: &mut Option<Grab>,
) -> (Option<Vec<Edit>>, Option<Vec<Edit>>) {
    let FrameView {
        rect,
        ppp,
        k,
        block: r,
        turn,
        degrees,
    } = v;
    let to_ui = |p: [f32; 2]| {
        let q = reyvec_ui::turn_point(turn, p);
        pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
    };
    let to_local = |p: egui::Pos2| {
        reyvec_ui::unturn_point(turn, [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp])
    };
    let mid = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
    let center = to_ui(mid);
    let at = |sx: i8, sy: i8| {
        [
            mid[0] + f32::from(sx) * (r[2] - r[0]) * 0.5,
            mid[1] + f32::from(sy) * (r[3] - r[1]) * 0.5,
        ]
    };
    // Кружок поворота: от середины верхней стороны наружу (вверх в повёрнутой рамке).
    let top = to_ui(at(0, -1));
    let up = (top - center).normalized();
    let up = if up.is_finite() && up.length() > 0.5 {
        up
    } else {
        vec2(0.0, -1.0)
    };
    let knob = top + up * TURN_REACH;
    painter.line_segment([top, knob], Stroke::new(1.0, ACCENT));
    let pointer = ui.ctx().pointer_latest_pos();
    let mut handles: Vec<(Handle, egui::Pos2)> = Vec::new();
    for sy in -1..=1_i8 {
        for sx in -1..=1_i8 {
            if sx != 0 || sy != 0 {
                handles.push((Handle::Side(sx, sy), to_ui(at(sx, sy))));
            }
        }
    }
    handles.push((Handle::Turn, knob));
    let mut out = None;
    let mut now = None;
    for (h, c) in handles {
        let hit = Rect::from_center_size(c, vec2(12.0, 12.0));
        let id = ui.scope_id().with(("ui-frame", format!("{h:?}")));
        let resp = ui.interact(hit, id, Sense::drag());
        let label = match h {
            Handle::Turn => "Повернуть".to_owned(),
            Handle::Side(sx, sy) => format!("Размер {sx} {sy}"),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let hot = resp.hovered() || resp.dragged();
        if hot {
            ui.ctx().set_cursor_icon(match h {
                Handle::Turn => egui::CursorIcon::Alias,
                Handle::Side(0, _) => egui::CursorIcon::ResizeVertical,
                Handle::Side(_, 0) => egui::CursorIcon::ResizeHorizontal,
                Handle::Side(x, y) if x == y => egui::CursorIcon::ResizeNwSe,
                Handle::Side(..) => egui::CursorIcon::ResizeNeSw,
            });
        }
        let fill = if hot { ACCENT } else { Color32::WHITE };
        match h {
            Handle::Turn => {
                painter.circle(c, 4.5, fill, Stroke::new(1.5, ACCENT));
            }
            Handle::Side(..) => {
                painter.rect(
                    Rect::from_center_size(c, vec2(7.0, 7.0)),
                    1,
                    fill,
                    Stroke::new(1.5, ACCENT),
                    StrokeKind::Middle,
                );
            }
        }
        if resp.drag_started()
            && let Some(p) = pointer
        {
            let d = p - center;
            *grab = Some(Grab {
                handle: h,
                rect: r,
                turn,
                degrees,
                from_angle: d.y.atan2(d.x),
            });
        }
        let Some(g) = grab.filter(|g| g.handle == h) else {
            continue;
        };
        let Some(p) = pointer else {
            continue;
        };
        // Новая рамка, пока тянут, и правки, когда отпустили.
        match h {
            Handle::Turn => {
                let d = p - center;
                let mut deg = g.degrees + (d.y.atan2(d.x) - g.from_angle).to_degrees();
                let step = if ui.input(|i| i.modifiers.shift) {
                    15.0
                } else {
                    1.0
                };
                deg = (deg / step).round() * step;
                let deg = (deg + 180.0).rem_euclid(360.0) - 180.0;
                let extra = reyvec_ui::turn_about(deg - g.degrees, mid);
                let pts = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|q| {
                    let q = reyvec_ui::turn_point(g.turn, q);
                    let q = reyvec_ui::turn_point(extra, q);
                    pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
                });
                painter.add(egui::Shape::closed_line(
                    pts.to_vec(),
                    Stroke::new(1.5, SELECT),
                ));
                painter.text(
                    knob + up * 14.0,
                    egui::Align2::CENTER_CENTER,
                    format!("{deg:.0}°"),
                    egui::FontId::proportional(FONT_SMALL),
                    SELECT,
                );
                let edit = vec![if deg.abs() < 0.5 {
                    Edit::Remove("rotate")
                } else {
                    Edit::Set("rotate", reyvec_ui::edit::number(deg))
                }];
                if resp.drag_stopped() {
                    *grab = None;
                    out = Some(edit);
                } else {
                    now = Some(edit);
                }
            }
            Handle::Side(sx, sy) => {
                let lp = to_local(p);
                let mut nr = g.rect;
                match sx {
                    -1 => nr[0] = lp[0].min(nr[2] - 1.0),
                    1 => nr[2] = lp[0].max(nr[0] + 1.0),
                    _ => {}
                }
                match sy {
                    -1 => nr[1] = lp[1].min(nr[3] - 1.0),
                    1 => nr[3] = lp[1].max(nr[1] + 1.0),
                    _ => {}
                }
                let pts = [
                    [nr[0], nr[1]],
                    [nr[2], nr[1]],
                    [nr[2], nr[3]],
                    [nr[0], nr[3]],
                ]
                .map(to_ui);
                painter.add(egui::Shape::closed_line(
                    pts.to_vec(),
                    Stroke::new(1.5, SELECT),
                ));
                let (w, h) = (((nr[2] - nr[0]) * k).round(), ((nr[3] - nr[1]) * k).round());
                painter.text(
                    to_ui([(nr[0] + nr[2]) * 0.5, nr[3]]) + vec2(0.0, 14.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{w:.0} × {h:.0}"),
                    egui::FontId::proportional(FONT_SMALL),
                    SELECT,
                );
                let edit = vec![Edit::Size((sx != 0).then_some(w), (sy != 0).then_some(h))];
                if resp.drag_stopped() {
                    *grab = None;
                    out = Some(edit);
                } else {
                    now = Some(edit);
                }
            }
        }
    }
    if grab.is_some() && !ui.input(|i| i.pointer.any_down()) {
        *grab = None;
    }
    (out, now)
}

/// Блок под точкой `px`; спрятанные и закреплённые щелчок проходит насквозь — выбирается
/// тот, в ком они лежат.
fn pick_through(
    s: &UiScreen,
    px: [f32; 2],
    hidden: &HashSet<Vec<usize>>,
    locked: &HashSet<Vec<usize>>,
) -> Option<Vec<usize>> {
    let path = s.block_at(px)?;
    let n = (1..=path.len())
        .find(|&n| hidden.contains(&path[..n]) || locked.contains(&path[..n]))
        .map_or(path.len(), |n| n - 1);
    (n > 0).then(|| path[..n].to_vec())
}

fn own_block(s: &UiScreen, mut path: Vec<usize>) -> Vec<usize> {
    while inside_button(s, &path) {
        path.pop();
    }
    path
}

fn op_for(d: &Dragged, place: Place) -> Op {
    match d {
        Dragged::Block(from) => Op::Move(from.clone(), place),
        Dragged::New(text) => Op::Insert(place, (*text).to_owned()),
    }
}

/// Куда ставить блок из библиотеки по щелчку: внутрь выбранного столбца, после
/// выбранного блока, а без выбора — в конец экрана.
fn default_place(s: &UiScreen, selected: Option<&[usize]>) -> Option<Place> {
    match selected
        .filter(|p| !inside_button(s, p))
        .and_then(|p| s.element(p))
    {
        Some(el) if el.pos.file != 0 => None,
        Some(el) if is_container(el) => Some(Zone::Inside.place(el)),
        Some(el) => Some(Zone::After.place(el)),
        None => s.root().map(|r| Zone::Inside.place(r)),
    }
}

/// Путь блока, имя которого стоит на строке `line` и в столбце `column` файла экрана.
fn find_at(s: &UiScreen, line: u32, column: u32) -> Option<Vec<usize>> {
    fn walk(el: &Element, path: &mut Vec<usize>, at: (u32, u32)) -> Option<Vec<usize>> {
        for (i, c) in el.children.iter().enumerate() {
            path.push(i);
            if c.pos.file == 0 && (c.pos.line, c.pos.column) == at {
                return Some(path.clone());
            }
            if let Some(p) = walk(c, path, at) {
                return Some(p);
            }
            path.pop();
        }
        None
    }
    walk(s.root()?, &mut Vec::new(), (line, column))
}

fn tree(ui: &mut Ui, el: &Element, path: &mut Vec<usize>, view: TreeView<'_>, s: &UiScreen) {
    let depth = path.len() - 1;
    let has_children = !el.children.is_empty();
    let closed = view.closed.contains(path.as_slice());
    let selected = view.selected.as_deref() == Some(path.as_slice());
    let lit = view.hovered.as_deref() == Some(path.as_slice());
    let hidden = view.hidden.contains(path.as_slice());
    let locked = view.locked.contains(path.as_slice());
    let name = title(el, s, path);
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW_HEIGHT),
        Sense::click_and_drag(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() || lit {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let x = rect.left() + GAP_S + depth as f32 * INDENT;
    let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(INDENT, rect.height()));
    if has_children {
        chevron(p, arrow.center(), !closed);
    }
    let dim = hidden || !el.placement.visible;
    let icon_at = pos2(arrow.right() + 8.0, rect.center().y);
    paint_kind(
        p,
        icon_at,
        el,
        if selected {
            ACCENT
        } else if dim {
            MUTED.gamma_multiply(0.6)
        } else {
            TEXT_DIM
        },
    );
    // Справа глаз и замок: видны всегда, включённые — ярче.
    let lock_r = Rect::from_center_size(
        pos2(rect.right() - 12.0, rect.center().y),
        vec2(18.0, ROW_HEIGHT),
    );
    let eye_r = lock_r.translate(vec2(-20.0, 0.0));
    let text_r = Rect::from_min_max(
        pos2(icon_at.x + 12.0, rect.top()),
        pos2(eye_r.left() - GAP_S, rect.bottom()),
    );
    let editing = view
        .renaming
        .as_ref()
        .is_some_and(|(p, _)| p.as_slice() == path.as_slice());
    if editing {
        let mut done = None;
        if let Some((_, typed)) = view.renaming.as_mut() {
            let field = ui.put(
                text_r.shrink2(vec2(0.0, 2.0)),
                egui::TextEdit::singleline(typed)
                    .id(egui::Id::unique(("ui-rename", path.clone())))
                    .hint_text("имя блока (.id)"),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() {
                let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                done = Some((!cancel).then(|| typed.clone()));
            }
        }
        if let Some(name) = done {
            *view.renaming = None;
            if let Some(name) = name
                && Some(name.trim()) != el.id.as_deref()
                && !(name.trim().is_empty() && el.id.is_none())
            {
                view.ops.push(Op::Rename(path.clone(), name));
            }
        }
    } else {
        p.with_clip_rect(text_r).text(
            pos2(text_r.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            &name,
            egui::FontId::proportional(FONT_BODY),
            if selected {
                Color32::WHITE
            } else if dim {
                MUTED
            } else {
                TEXT
            },
        );
    }
    let icon = |ui: &mut Ui, r: Rect, id: &str, on: bool| {
        let resp = ui.interact(r, ui.scope_id().with((id, path.clone())), Sense::click());
        let color = if resp.hovered() {
            Color32::WHITE
        } else if on {
            ACCENT
        } else if ui.rect_contains_pointer(rect) {
            MUTED
        } else {
            MUTED.gamma_multiply(0.35)
        };
        (resp, color)
    };
    let (resp, color) = icon(ui, lock_r, "lock", locked);
    resp.widget_info(|| {
        let what = if locked {
            "Открепить"
        } else {
            "Закрепить"
        };
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what}: {name}"))
    });
    paint_lock(ui.painter(), lock_r.center(), locked, color);
    if resp
        .on_hover_text(if locked {
            "Закреплён: на экране щелчком не выбирается. Щёлкните, чтобы открепить"
        } else {
            "Закрепить: на экране щелчком не выбирать и не тащить"
        })
        .clicked()
        && !view.locked.remove(path.as_slice())
    {
        view.locked.insert(path.clone());
    }
    let (resp, color) = icon(ui, eye_r, "eye", hidden);
    resp.widget_info(|| {
        let what = if hidden {
            "Показать"
        } else {
            "Спрятать"
        };
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what}: {name}"))
    });
    paint_eye(ui.painter(), eye_r.center(), !hidden, color);
    if resp
        .on_hover_text(if hidden {
            "Спрятан в редакторе (в игре виден). Щёлкните, чтобы показать"
        } else {
            "Спрятать в редакторе: в игре блок останется"
        })
        .clicked()
        && !view.hidden.remove(path.as_slice())
    {
        view.hidden.insert(path.clone());
    }
    if r.clicked() {
        let on_arrow = r.interact_pointer_pos().is_some_and(|p| arrow.contains(p));
        if on_arrow && has_children {
            if closed {
                view.closed.remove(path.as_slice());
            } else {
                view.closed.insert(path.clone());
            }
        } else {
            *view.selected = Some(path.clone());
        }
    }
    if r.double_clicked() {
        *view.renaming = Some((path.clone(), el.id.clone().unwrap_or_default()));
    }
    if r.secondary_clicked() {
        *view.selected = Some(path.clone());
    }
    let in_button = inside_button(s, path);
    r.context_menu(|ui| {
        if ui.button("Фокус").clicked() {
            *view.selected = Some(path.clone());
            *view.flash = Some(Instant::now() + FLASH);
            ui.close();
        }
        if ui
            .button("Переименовать")
            .on_hover_text("Имя блока (.id): по нему игра узнаёт, какую кнопку нажали")
            .clicked()
        {
            *view.renaming = Some((path.clone(), el.id.clone().unwrap_or_default()));
            ui.close();
        }
        if ui
            .add_enabled(!in_button, egui::Button::new("Удалить"))
            .on_disabled_hover_text("Надпись кнопки убирается вместе с кнопкой")
            .clicked()
        {
            view.ops.push(Op::Remove(path.clone()));
            ui.close();
        }
    });
    if !in_button {
        r.dnd_set_drag_payload(Dragged::Block(path.clone()));
        let pointer = ui.ctx().pointer_latest_pos();
        if r.dnd_hover_payload::<Dragged>().is_some()
            && let Some(p) = pointer
        {
            let zone = zone(r.rect, p.y, is_container(el));
            mark(ui.painter(), r.rect, zone);
        }
        if let (Some(d), Some(p)) = (r.dnd_release_payload::<Dragged>(), pointer) {
            let place = zone(r.rect, p.y, is_container(el)).place(el);
            view.ops.push(op_for(&d, place));
        }
    }
    if has_children && !closed {
        for (i, child) in el.children.iter().enumerate() {
            path.push(i);
            tree(
                ui,
                child,
                path,
                TreeView {
                    selected: view.selected,
                    hovered: view.hovered,
                    closed: view.closed,
                    hidden: view.hidden,
                    locked: view.locked,
                    renaming: view.renaming,
                    flash: view.flash,
                    ops: view.ops,
                },
                s,
            );
            path.pop();
        }
    }
}

/// Значок вида блока в строке дерева: столбец — полоски друг под другом, строка — рядом,
/// текст — «T», кнопка — плашка, и так далее.
fn paint_kind(p: &egui::Painter, c: egui::Pos2, el: &Element, color: Color32) {
    let shape = match el.type_name.as_str() {
        "Button" => "Button",
        "Rect" => "Rect",
        "Image" | "Icon" => "Image",
        _ => match &el.kind {
            Kind::Column => "Column",
            Kind::Scroll => "Scroll",
            Kind::Row => "Row",
            Kind::Stack => "Stack",
            Kind::Grid { .. } => "Grid",
            Kind::Text(_) => "Text",
            Kind::Spacer => "Spacer",
            Kind::Bar => "Bar",
        },
    };
    paint_shape(p, c, shape, color);
}

/// Значок вида блока по имени: `Button`, `Rect`, `Image`, `Column`, `Scroll`, `Row`,
/// `Stack`, `Grid`, `Text`, `Spacer`, `Bar`.
fn paint_shape(p: &egui::Painter, c: egui::Pos2, shape: &str, color: Color32) {
    let s = Stroke::new(1.3, color);
    let v = |x: f32, y: f32| c + vec2(x, y);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(v(x0, y0), v(x1, y1));
    match shape {
        "Button" => {
            p.rect_stroke(r(-7.0, -4.5, 7.0, 4.5), 3, s, StrokeKind::Middle);
            p.line_segment([v(-3.0, 0.0), v(3.0, 0.0)], s);
        }
        "Rect" => {
            p.rect_stroke(r(-6.0, -6.0, 6.0, 6.0), 2, s, StrokeKind::Middle);
        }
        "Image" => {
            p.rect_stroke(r(-7.0, -5.5, 7.0, 5.5), 1, s, StrokeKind::Middle);
            let pts = [
                (-5.0, 3.5),
                (-1.5, -0.5),
                (1.0, 2.0),
                (3.0, 0.0),
                (5.0, 3.5),
            ];
            p.line(pts.iter().map(|&(x, y)| v(x, y)).collect(), s);
        }
        "Column" | "Scroll" => {
            for y in [-4.0, 0.0, 4.0] {
                p.rect_filled(r(-6.0, y - 1.2, 4.0, y + 1.2), 1, color);
            }
            if shape == "Scroll" {
                p.line_segment([v(6.5, -5.5), v(6.5, 5.5)], s);
            }
        }
        "Row" => {
            for x in [-4.5, 0.0, 4.5] {
                p.rect_filled(r(x - 1.2, -6.0, x + 1.2, 6.0), 1, color);
            }
        }
        "Stack" => {
            p.rect_stroke(r(-6.5, -6.5, 2.5, 2.5), 1, s, StrokeKind::Middle);
            p.rect_filled(r(-2.5, -2.5, 6.5, 6.5), 1, color);
        }
        "Grid" => {
            for (x, y) in [(-6.0, -6.0), (1.0, -6.0), (-6.0, 1.0), (1.0, 1.0)] {
                p.rect_filled(r(x, y, x + 5.0, y + 5.0), 1, color);
            }
        }
        "Text" => {
            p.line_segment([v(-5.5, -5.5), v(5.5, -5.5)], s);
            p.line_segment([v(0.0, -5.5), v(0.0, 6.0)], s);
        }
        "Spacer" => {
            p.line_segment([v(-6.0, 0.0), v(6.0, 0.0)], s);
            p.line_segment([v(-6.0, -4.0), v(-6.0, 4.0)], s);
            p.line_segment([v(6.0, -4.0), v(6.0, 4.0)], s);
        }
        "Bar" => {
            p.rect_stroke(r(-7.0, -3.0, 7.0, 3.0), 2, s, StrokeKind::Middle);
            p.rect_filled(r(-7.0, -3.0, 0.0, 3.0), 2, color);
        }
        _ => {}
    }
}

/// Кнопка-значок плавающей панели: рисунок `draw` в середине, название при наведении.
fn tool_button(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    enabled: bool,
    draw: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    draw(ui.painter(), rect.center(), color);
    r.on_hover_text(format!("{name}\n{hint}"))
}

/// Черта между группами плавающей панели.
fn tool_sep(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), Stroke::new(LINE, BORDER));
}

/// Строка блока: вид, классы и надпись — `Button.danger «Выйти»`.
fn title(el: &Element, s: &UiScreen, path: &[usize]) -> String {
    let classes: String = el.classes.iter().map(|c| format!(".{c}")).collect();
    let text = match &el.kind {
        Kind::Text(_) => s.text_inside(path),
        _ if el.interactive => s.text_inside(path),
        _ => None,
    };
    let mut t = format!("{}{classes}", el.type_name);
    if let Some(id) = &el.id {
        t.push_str(&format!(" #{id}"));
    }
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let short: String = text.chars().take(28).collect();
        let more = if text.chars().count() > 28 { "…" } else { "" };
        t.push_str(&format!(" «{short}{more}»"));
    }
    t
}

/// Самая большая рамка со сторонами `size`, которая влезает в `area`, по центру.
/// `None` — без рамки (по окну).
fn fit(area: Rect, size: Option<[f32; 2]>) -> Option<Rect> {
    let [w, h] = size?;
    let k = (area.width() / w).min(area.height() / h).max(0.0);
    Some(Rect::from_center_size(area.center(), vec2(w * k, h * k)))
}

/// Части `area` вокруг `inner`: сверху, снизу, слева, справа.
fn margins(area: Rect, inner: Rect) -> [Rect; 4] {
    [
        Rect::from_min_max(area.min, pos2(area.right(), inner.top())),
        Rect::from_min_max(pos2(area.left(), inner.bottom()), area.max),
        Rect::from_min_max(
            pos2(area.left(), inner.top()),
            pos2(inner.left(), inner.bottom()),
        ),
        Rect::from_min_max(
            pos2(inner.right(), inner.top()),
            pos2(area.right(), inner.bottom()),
        ),
    ]
}

/// Высота окна, под которое разложен экран (для размеров в пикселях экрана 1920×1080).
fn screen_height(s: &UiScreen) -> f32 {
    s.root()
        .and_then(|_| s.block_rect(&[]))
        .map_or(1080.0, |r| (r[3] - r[1]).max(1.0))
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(FONT_SMALL).color(MUTED));
}

fn hint(ui: &Ui, rect: Rect, text: &str) {
    ui.painter_at(rect).text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(FONT_BODY),
        TEXT_DIM,
    );
}

/// Экран с языками из `ui/lang` и файлы языков (за ними тоже следим).
/// Экран, файлы языков и пробелы в переводах.
type Loaded = (UiScreen, Vec<PathBuf>, Vec<String>);

fn load(dir: &Path, file: &str) -> Result<Loaded, String> {
    load_src(dir, file, None)
}

/// Как [`load`], но текст файла может быть дан готовым (правка, пока её тянут).
fn load_src(dir: &Path, file: &str, src: Option<&str>) -> Result<Loaded, String> {
    let screen = match src {
        Some(t) => UiScreen::load_text(dir, file, t),
        None => UiScreen::load(dir, file),
    };
    let mut screen = screen.map_err(|e| show(&e, file))?;
    let lang_dir = dir.join("lang");
    let mut langs = Vec::new();
    let mut gaps = Vec::new();
    if lang_dir.is_dir() {
        let texts = Texts::load(&lang_dir, MAIN_LANG).map_err(|e| show(&e, file))?;
        langs = texts.files().to_vec();
        gaps = texts.gaps();
        screen.set_texts(texts).map_err(|e| show(&e, file))?;
        // Язык по умолчанию — главный.
        let _ = screen.set_lang(MAIN_LANG);
    }
    Ok((screen, langs, gaps))
}

/// Клавиша редактора — клавиша экрана в симуляции (как в игре).
fn live_key(key: egui::Key, shift: bool) -> Option<UiKey> {
    use egui::Key as K;
    Some(match key {
        K::Tab if shift => UiKey::Prev,
        K::Tab | K::ArrowDown => UiKey::Next,
        K::ArrowUp => UiKey::Prev,
        K::ArrowLeft => UiKey::Left,
        K::ArrowRight => UiKey::Right,
        K::Enter | K::Space => UiKey::Activate,
        K::Backspace => UiKey::Backspace,
        K::Delete => UiKey::Delete,
        K::Home => UiKey::Home,
        K::End => UiKey::End,
        _ => return None,
    })
}

/// Значение действия, как его пишут в файле: `3`, `"текст"`, `Settings`.
fn value_text(v: &reyvec_ui::syntax::Value) -> String {
    use reyvec_ui::syntax::Value;
    match v {
        Value::Number(n) => reyvec_ui::edit::number(*n),
        Value::Percent(n) => format!("{}%", reyvec_ui::edit::number(*n)),
        Value::Text(t) => format!("\"{t}\""),
        Value::Name(n) => n.clone(),
        other => format!("{other:?}"),
    }
}

/// Что нажатие сделало бы в игре — строка «Консоли» (И.11к). `open` и `back` экран уже
/// сделал сам, язык и тема переключаются здесь же; функции скриптов в редакторе не
/// выполняются — видно, какую и с чем позвала бы игра и в каком она скрипте.
fn react(screen: &mut UiScreen, a: &UiAction, dir: &Path) -> (Color32, String) {
    let args: Vec<String> = a.args.iter().map(value_text).collect();
    let first = args.first().cloned().unwrap_or_default();
    match a.name.as_str() {
        "open" => (ACCENT, format!("→ переход на экран «{first}»")),
        "back" => (ACCENT, format!("← назад, на экран «{}»", screen.current())),
        "close" => (
            WARN,
            "close(): в игре интерфейс спрячется, игра пойдёт дальше".to_owned(),
        ),
        "quit" => (WARN, "quit(): в игре здесь игра закроется".to_owned()),
        "next_lang" => {
            let langs: Vec<String> = screen.languages().map(|(c, _)| c.to_owned()).collect();
            let now = langs.iter().position(|l| l == screen.lang());
            match now.and_then(|i| langs.get((i + 1) % langs.len())).cloned() {
                Some(next) if langs.len() > 1 => {
                    let _ = screen.set_lang(&next);
                    (TEXT, format!("язык: {next}"))
                }
                _ => (TEXT_DIM, "next_lang(): у экрана один язык".to_owned()),
            }
        }
        "next_theme" => {
            let themes: Vec<String> = screen.themes().into_iter().map(str::to_owned).collect();
            let now = screen
                .theme()
                .and_then(|t| themes.iter().position(|x| x == t));
            let next = now.map_or(0, |i| i + 1) % themes.len().max(1);
            match themes.get(next).cloned() {
                Some(t) => {
                    let _ = screen.set_theme(&t);
                    (TEXT, format!("тема: {t}"))
                }
                None => (TEXT_DIM, "next_theme(): тем нет".to_owned()),
            }
        }
        "log" => (TEXT, format!("консоль: {}", args.join(" "))),
        name => {
            let call = format!("{name}({})", args.join(", "));
            match script_with(dir, name) {
                Some(file) => (
                    ACCENT,
                    format!(
                        "{call}: в игре выполнится функция из {file} (переход на уровень, \
                         сохранение — что в ней написано)"
                    ),
                ),
                None => (
                    WARN,
                    format!("{call}: такой функции нет в скриптах рядом с экраном"),
                ),
            }
        }
    }
}

/// Скрипт `.luau` в папке, где есть функция `name`.
fn script_with(dir: &Path, name: &str) -> Option<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "luau"))
        .collect();
    found.sort();
    let has = |p: &PathBuf| {
        std::fs::read_to_string(p).is_ok_and(|src| {
            super::ui_debug::luau_functions(&src)
                .iter()
                .any(|f| f == name)
        })
    };
    let file = found.into_iter().find(has)?;
    Some(file.file_name()?.to_string_lossy().into_owned())
}

/// Функции всех скриптов `.luau` папки; `None` — скриптов нет.
fn folder_functions(dir: &Path) -> Option<Vec<String>> {
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "luau")
            && let Ok(src) = std::fs::read_to_string(&p)
        {
            found
                .get_or_insert_with(Vec::new)
                .extend(super::ui_debug::luau_functions(&src));
        }
    }
    found
}

fn show(e: &reyvec_ui::UiError, file: &str) -> String {
    match e {
        reyvec_ui::UiError::File { .. } => e.to_string(),
        _ => format!("{file}: {e}"),
    }
}

/// Все файлы `.rui` папки `dir` и её подпапок (экраны, стили, темы), пути от `dir`:
/// сначала файлы самой папки, потом подпапки по имени.
fn all_rui_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 6 && !name.starts_with('.') {
                    walk(root, &path, depth + 1, out);
                }
            } else if name.ends_with(".rui")
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort_by_key(|p| (p.parent().map(Path::to_path_buf), p.clone()));
    out
}

/// Файлы экранов проекта, пути от папки проекта: в `ui/` (кроме служебных папок) и вне
/// неё — их игра не видит. Файлы только со стилями и темами — не экраны. Скрытые папки и
/// папки сборки пропускаются.
pub(crate) fn screen_files(project: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 8 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    walk(root, &path, depth + 1, out);
                }
            } else if name.ends_with(".rui")
                && has_screen(&path)
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_path_buf());
            }
        }
    }
    let mut all = Vec::new();
    walk(project, project, 0, &mut all);
    let service = |p: &Path| {
        p.strip_prefix(UI_FOLDER).is_ok_and(|r| {
            r.components().count() > 1
                && r.components().next().is_some_and(|c| {
                    SERVICE_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref())
                })
        })
    };
    let (mut inside, mut outside): (Vec<PathBuf>, Vec<PathBuf>) =
        all.into_iter().partition(|p| p.starts_with(UI_FOLDER));
    inside.retain(|p| !service(p));
    inside.sort_by_key(|p| (p.parent().map(Path::to_path_buf), p.clone()));
    outside.sort();
    (inside, outside)
}

/// Файл экрана в «Открыть»: путь от папки проекта, снимки его экранов и где в проекте он
/// упоминается.
struct ScreenFile {
    rel: PathBuf,
    shots: Vec<Shot>,
    used: Vec<String>,
}

/// Окно «Открыть» с поиском `find` и строкой итога `note`.
fn open_list(project: &Path, find: String, note: Option<String>) -> Dialog {
    let (inside, outside) = screen_files(project);
    let used = used_by(project, &inside);
    let files = inside
        .into_iter()
        .zip(used)
        .map(|(rel, used)| ScreenFile {
            shots: shots(&project.join(&rel)),
            rel,
            used,
        })
        .collect();
    Dialog::Open {
        find,
        files,
        outside,
        note,
    }
}

/// Где в проекте (сцены, скрипты, другие экраны, код) упоминается каждый файл экрана
/// `files`: ищется его путь от `ui/`, например `menu/pause.rui`. Сам файл не в счёт.
fn used_by(project: &Path, files: &[PathBuf]) -> Vec<Vec<String>> {
    const TEXT: [&str; 5] = ["ron", "luau", "rui", "rs", "toml"];
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 8 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    walk(&path, depth + 1, out);
                }
            } else if path
                .extension()
                .is_some_and(|x| TEXT.contains(&x.to_string_lossy().as_ref()))
                && e.metadata().is_ok_and(|m| m.len() < 2_000_000)
            {
                out.push(path);
            }
        }
    }
    let mut texts = Vec::new();
    walk(project, 0, &mut texts);
    texts.sort();
    let texts: Vec<(PathBuf, String)> = texts
        .into_iter()
        .filter_map(|p| Some((p.clone(), std::fs::read_to_string(&p).ok()?)))
        .collect();
    files
        .iter()
        .map(|rel| {
            let me = project.join(rel);
            let key = rel
                .strip_prefix(UI_FOLDER)
                .unwrap_or(rel)
                .to_string_lossy()
                .replace('\\', "/");
            texts
                .iter()
                .filter(|(p, t)| *p != me && t.contains(&key))
                .filter_map(|(p, _)| {
                    let r = p.strip_prefix(project).ok()?;
                    Some(r.to_string_lossy().replace('\\', "/"))
                })
                .collect()
        })
        .collect()
}

/// Перенести файл экрана `rel` (путь от папки проекта, вне `ui/`) в `ui/` вместе с его
/// стилями и темами; старый файл экрана удаляется (стили остаются: их может звать кто-то
/// ещё). Ответ — строка итога для окна.
fn move_into_ui(project: &Path, rel: &Path) -> String {
    let from = project.join(rel);
    let done = import(&project.join(UI_FOLDER), std::slice::from_ref(&from));
    if !done.opened.is_empty()
        && let Err(e) = std::fs::remove_file(&from)
    {
        return format!("{} Старый файл не удалён: {e}", done.report());
    }
    done.report()
}

/// В файле есть экран или слой (`screen Имя {`, `layer Имя {`), а не только стили или
/// тема.
fn has_screen(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| {
        t.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with("screen ") || l.starts_with("layer ")
        })
    })
}

/// Свободное имя нового файла в папке: `new_screen`, `new_screen2`…
fn free_name(dir: &Path) -> String {
    (1..)
        .map(|i| match i {
            1 => "new_screen".to_owned(),
            i => format!("new_screen{i}"),
        })
        .find(|n| !dir.join(format!("{n}.rui")).exists())
        .unwrap_or_default()
}

/// Имя файла экрана из набранного: без пробелов по краям, с `.rui` на конце.
fn rui_name(name: &str) -> String {
    let n = name.trim();
    if n.ends_with(".rui") {
        n.to_owned()
    } else {
        format!("{n}.rui")
    }
}

/// Путь файла `file` в папке `folder` внутри `ui/`, как его показывают: `ui/menu/a.rui`.
fn ui_path(folder: &str, file: &str) -> String {
    let folder = folder.trim().trim_matches(['/', '\\']);
    if folder.is_empty() {
        format!("{UI_FOLDER}/{file}")
    } else {
        format!("{UI_FOLDER}/{folder}/{file}")
    }
}

/// Новый файл экрана с пустым экраном Main в папке `folder` внутри `ui/` проекта (пусто —
/// сама `ui/`): папка и имя файла. Служебные папки (`styles`, `themes`…) не для экранов.
fn new_file(project: &Path, folder: &str, name: &str) -> Result<(PathBuf, String), String> {
    let base = name.trim().trim_end_matches(".rui");
    if base.is_empty() {
        return Err("Впишите имя файла".into());
    }
    if base.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("В имени файла не бывает / \\ : * ? \" < > |".into());
    }
    let folder = folder.trim().trim_matches(['/', '\\']);
    let rel = Path::new(folder);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Папка — внутри ui/, например menu или menu/settings".into());
    }
    if let Some(first) = rel.components().next()
        && SERVICE_DIRS.contains(&first.as_os_str().to_string_lossy().as_ref())
    {
        return Err(format!(
            "Папка ui/{folder} служебная (стили, темы, шрифты…), экран положите в другую"
        ));
    }
    let dir = project.join(UI_FOLDER).join(rel);
    let file = rui_name(base);
    if dir.join(&file).exists() {
        return Err(format!("Файл {} уже есть", ui_path(folder, &file)));
    }
    std::fs::create_dir_all(&dir)
        .and_then(|()| crate::editor::disk::write(dir.join(&file), NEW_FILE))
        .map_err(|e| format!("Файл не создан: {e}"))?;
    Ok((dir, file))
}

/// Папки и файлы `.rui` в папке, по алфавиту, без скрытых.
fn folder_entries(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    if let Ok(read) = std::fs::read_dir(dir) {
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "rui") {
                files.push(path);
            }
        }
    }
    dirs.sort();
    files.sort();
    (dirs, files)
}

/// Итог «Импорта».
#[derive(Debug, Default)]
struct Imported {
    /// Файлы экранов, как они названы в `ui/` (их открывают во вкладках).
    opened: Vec<String>,
    /// Скопированные стили и темы (пути от `ui/`).
    copied: Vec<String>,
    /// Что уже было в `ui/` и осталось как было.
    kept: Vec<String>,
    /// Что не вышло.
    failed: Vec<String>,
}

impl Imported {
    fn report(&self) -> String {
        let mut out = Vec::new();
        if !self.opened.is_empty() {
            out.push(format!("Перенесены экраны: {}.", self.opened.join(", ")));
        }
        if !self.copied.is_empty() {
            out.push(format!("Стили и темы: {}.", self.copied.join(", ")));
        }
        if !self.kept.is_empty() {
            out.push(format!(
                "Уже были, оставлены как есть: {}.",
                self.kept.join(", ")
            ));
        }
        if !self.failed.is_empty() {
            out.push(format!("Не вышло: {}.", self.failed.join("; ")));
        }
        out.join(" ")
    }
}

/// Скопировать файлы экранов `files` в папку `ui` вместе с подключёнными стилями и
/// темами (пути от папки файла сохраняются). Экран с занятым именем получает номер
/// (`menu2.rui`), занятые стили и темы не перезаписываются.
fn import(ui: &Path, files: &[PathBuf]) -> Imported {
    let mut done = Imported::default();
    for f in files {
        let (Some(src_dir), Some(name)) = (f.parent(), f.file_name()) else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        let deps = match UiScreen::load(src_dir, &name) {
            Ok(s) => s.files().to_vec(),
            Err(_) => Vec::new(),
        };
        let stem = name.trim_end_matches(".rui");
        let target = (1..)
            .map(|i| match i {
                1 => name.clone(),
                i => format!("{stem}{i}.rui"),
            })
            .find(|n| !ui.join(n).exists())
            .unwrap_or_default();
        let copied = std::fs::create_dir_all(ui).and_then(|()| std::fs::copy(f, ui.join(&target)));
        match copied {
            Ok(_) => done.opened.push(target),
            Err(e) => {
                done.failed.push(format!("{name}: {e}"));
                continue;
            }
        }
        for dep in deps {
            if dep == *f {
                continue;
            }
            let Ok(rel) = dep.strip_prefix(src_dir) else {
                continue;
            };
            let shown = rel.to_string_lossy().replace('\\', "/");
            let to = ui.join(rel);
            if to.exists() {
                if !done.kept.contains(&shown) {
                    done.kept.push(shown);
                }
                continue;
            }
            let copied = to
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::copy(&dep, &to));
            match copied {
                Ok(_) => done.copied.push(shown),
                Err(e) => done.failed.push(format!("{shown}: {e}")),
            }
        }
    }
    done
}

/// Файлы `.rui` папки по алфавиту.
/// Имена экранов и слоёв в файле: строки `screen Имя {` и `layer Имя {`.
fn screen_names(path: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(path).unwrap_or_default();
    src.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = l
                .strip_prefix("screen ")
                .or_else(|| l.strip_prefix("layer "))?;
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// Экран файла для окна «Открыть»: имя и снимок — прямоугольники и буквы экрана,
/// разложенного под 1920×1080, в долях окна (левый, верхний, правый, нижний), цвет и
/// скругление в долях ширины. Пустой снимок — файл не разобрать.
struct Shot {
    name: String,
    quads: Vec<([f32; 4], Color32, f32)>,
}

/// Размер снимка в окне «Открыть».
const SHOT: egui::Vec2 = egui::Vec2::new(224.0, 126.0);

/// Снимки экранов файла: файл разбирается один раз, каждый экран показывается, его
/// появление доигрывается до конца, и прямоугольники списка рисования запоминаются.
fn shots(path: &Path) -> Vec<Shot> {
    let names = screen_names(path);
    let loaded = match (path.parent(), path.file_name()) {
        (Some(dir), Some(file)) => load(dir, &file.to_string_lossy()).ok(),
        _ => None,
    };
    let Some((mut screen, ..)) = loaded else {
        return names
            .into_iter()
            .map(|name| Shot {
                name,
                quads: Vec::new(),
            })
            .collect();
    };
    const SIZE: [f32; 2] = [1920.0, 1080.0];
    names
        .into_iter()
        .map(|name| {
            screen.show(&name);
            screen.draw(SIZE);
            for _ in 0..100 {
                if !screen.advance(0.1) {
                    break;
                }
            }
            let quads = screen
                .draw(SIZE)
                .quads
                .iter()
                .filter_map(|q| {
                    let radius = match q.kind {
                        QuadKind::Block { radius, .. } => radius,
                        QuadKind::Image { radius, .. } => radius,
                        QuadKind::Glyph { .. } => 0.0,
                        QuadKind::Shadow { .. } | QuadKind::Effect { .. } => return None,
                    };
                    let color = match q.kind {
                        QuadKind::Image { .. } => [0.25, 0.27, 0.32, q.color[3]],
                        _ => q.color,
                    };
                    let [l, t, r, b] = q.rect;
                    let [cl, ct, cr, cb] = q.clip;
                    let rect = [l.max(cl), t.max(ct), r.min(cr), b.min(cb)];
                    (rect[2] > rect[0] && rect[3] > rect[1] && color[3] > 0.01).then(|| {
                        let c = egui::Rgba::from_rgba_unmultiplied(
                            color[0], color[1], color[2], color[3],
                        );
                        (
                            [
                                rect[0] / SIZE[0],
                                rect[1] / SIZE[1],
                                rect[2] / SIZE[0],
                                rect[3] / SIZE[1],
                            ],
                            Color32::from(c),
                            radius / SIZE[0],
                        )
                    })
                })
                .collect();
            Shot { name, quads }
        })
        .collect()
}

/// Плитка экрана: снимок и имя под ним. Выбранная (открытый экран) обведена.
fn shot_tile(ui: &mut Ui, shot: &Shot, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(SHOT + vec2(8.0, 30.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &shot.name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let pic = Rect::from_min_size(rect.min + vec2(4.0, 4.0), SHOT);
    p.rect_filled(pic, 3, Color32::from_rgb(14, 16, 21));
    let clip = p.with_clip_rect(pic);
    for (q, color, radius) in &shot.quads {
        let r = Rect::from_min_max(
            pos2(pic.left() + q[0] * SHOT.x, pic.top() + q[1] * SHOT.y),
            pos2(pic.left() + q[2] * SHOT.x, pic.top() + q[3] * SHOT.y),
        );
        clip.rect_filled(r, radius * SHOT.x, *color);
    }
    if shot.quads.is_empty() {
        p.text(
            pic.center(),
            egui::Align2::CENTER_CENTER,
            "нет снимка",
            egui::FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    p.rect_stroke(
        pic,
        3,
        Stroke::new(1.0, if on { ACCENT } else { BORDER }),
        StrokeKind::Outside,
    );
    p.text(
        pos2(rect.center().x, pic.bottom() + 13.0),
        egui::Align2::CENTER_CENTER,
        &shot.name,
        egui::FontId::proportional(FONT_BODY),
        if on { Color32::WHITE } else { TEXT },
    );
    r
}

/// Значок файла в окне «Открыть».
fn paint_file(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
    let p = ui.painter();
    let page = Rect::from_center_size(r.center(), vec2(10.0, 13.0));
    p.rect_stroke(page, 2, Stroke::new(1.3, TEXT_DIM), StrokeKind::Middle);
    for y in [-2.0, 1.0, 4.0] {
        p.line_segment(
            [page.center() + vec2(-2.5, y), page.center() + vec2(2.5, y)],
            Stroke::new(1.0, TEXT_DIM),
        );
    }
}

/// Имя блока для `.id(…)`: простое — как есть, с пробелами и знаками — в кавычках.
fn id_arg(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if plain {
        name.to_owned()
    } else {
        format!("{:?}", name)
    }
}

fn rui_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".rui"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Подпись шага отмены для правки строения экрана.
fn op_label(op: &Op) -> &'static str {
    match op {
        Op::Insert(..) => "новый блок",
        Op::Move(..) => "перенос блока",
        Op::Remove(_) => "удаление блока",
        Op::Duplicate(_) => "копия блока",
        Op::Rename(..) => "имя блока",
        Op::NewScreen => "новый экран",
    }
}

/// Подпись шага отмены для правки выбранного блока.
fn edit_label(edit: &Edit) -> String {
    match edit {
        Edit::Set(name, _) => format!("свойство «{name}»"),
        Edit::Remove(name) => format!("без «{name}»"),
        Edit::Text(_) => "текст".into(),
        Edit::Size(..) => "размер".into(),
        Edit::Actions(_) => "действия кнопки".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn frame_fits_in_the_view_and_keeps_its_sides() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(1000.0, 500.0));
        assert_eq!(fit(area, None), None);
        let r = fit(area, Some([1920.0, 1080.0])).unwrap();
        assert!(
            (r.height() - 500.0).abs() < 0.01 && (r.width() / r.height() - 16.0 / 9.0).abs() < 0.01
        );
        assert_eq!(r.center(), area.center());
        let r = fit(area, Some([1080.0, 2340.0])).unwrap();
        assert!(area.contains_rect(r) && r.width() < r.height());
        // Поля вокруг рамки вместе с ней покрывают всё окно.
        let sum: f32 = margins(area, r).iter().map(|m| m.area()).sum::<f32>() + r.area();
        assert!((sum - area.area()).abs() < 1.0);
    }

    #[test]
    fn edits_go_into_the_file_line_by_line_and_undo() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-edit-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        let src = "// мой экран\nscreen Main {\n    Column {\n        Text(\"Привет\")   // заголовок\n        Rect().size(10, 10)\n    }\n}\n";
        std::fs::write(ui_dir.join("main.rui"), src).unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        assert!(s.open.as_ref().unwrap().error.is_none());
        s.open.as_mut().unwrap().selected = Some(vec![0, 0]);
        let pos = s
            .open
            .as_ref()
            .unwrap()
            .screen
            .as_ref()
            .unwrap()
            .element(&[0, 0])
            .unwrap()
            .pos;
        s.apply(&Edit::Set("font", "30".into()), pos);
        s.apply(&Edit::Text("Здравствуй".into()), pos);
        let file = std::fs::read_to_string(ui_dir.join("main.rui")).unwrap();
        assert!(
            file.contains("Text(\"Здравствуй\").font(30)   // заголовок"),
            "{file}"
        );
        assert!(file.starts_with("// мой экран\n"), "комментарии на месте");
        // Экран перечитан сразу: шрифт уже новый.
        let open = s.open.as_ref().unwrap();
        assert_eq!(
            open.screen.as_ref().unwrap().element(&[0, 0]).unwrap().font,
            30.0
        );
        assert_eq!(open.steps.len(), 2);
        assert_eq!(s.history().undo, Some("текст"));
        s.undo();
        assert_eq!(s.history().undo, Some("свойство «font»"));
        s.undo();
        assert_eq!(
            std::fs::read_to_string(ui_dir.join("main.rui")).unwrap(),
            src
        );
        // Ключ языка так не правится: понятная строка вместо порчи файла.
        std::fs::write(
            ui_dir.join("main.rui"),
            src.replace("\"Привет\"", "tr(\"a.b\")"),
        )
        .unwrap();
        s.reload();
        let pos = s
            .open
            .as_ref()
            .unwrap()
            .screen
            .as_ref()
            .unwrap()
            .element(&[0, 0])
            .unwrap()
            .pos;
        s.apply(&Edit::Text("x".into()), pos);
        assert!(s.open.as_ref().unwrap().note.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn engine_ui_folder_opens_and_blocks_are_picked() {
        let mut s = UiScreens::default();
        s.sync(Some(&project()));
        assert!(s.files.iter().any(|f| f == "pause.rui"), "{:?}", s.files);
        s.open_file("pause.rui");
        let open = s.open.as_ref().unwrap();
        assert!(open.error.is_none(), "{:?}", open.error);
        assert!(s.layer([1920.0, 1080.0]).is_some());
        let screen = s.open.as_ref().unwrap().screen.as_ref().unwrap();
        // Посередине экрана паузы — окно меню, а не затемнение.
        let at = screen.block_at([960.0, 540.0]).unwrap();
        let el = screen.element(&at).unwrap();
        assert_ne!(
            at,
            vec![0],
            "под серединой не только затемнение: {}",
            el.type_name
        );
        assert!(!title(el, screen, &at).is_empty());
        // Свойства знают, откуда взялись: окно получило фон из стиля panel.
        let window = screen.element(&[1]).unwrap();
        assert!(
            window
                .origins
                .iter()
                .any(|(n, from)| n == "background" && from.contains("panel")),
            "{:?}",
            window.origins
        );
    }

    /// И.11д: щелчок по экрану проходит сквозь спрятанный и закреплённый блок к тому, в
    /// ком он лежит; имена экранов файла читаются для «Открыть»; имя блока для `.id`.
    #[test]
    fn hidden_and_locked_blocks_are_clicked_through() {
        let src = "screen Main {\n    Column {\n        Rect().size(200, 200)\n    }\n    .padding(20)\n}\nlayer Hud {\n}\n";
        let mut s = UiScreen::parse(src).unwrap();
        s.draw([1920.0, 1080.0]);
        let r = s.block_rect(&[0, 0]).unwrap();
        let at = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let none = HashSet::new();
        assert_eq!(pick_through(&s, at, &none, &none), Some(vec![0, 0]));
        let inner: HashSet<Vec<usize>> = [vec![0, 0]].into_iter().collect();
        assert_eq!(pick_through(&s, at, &inner, &none), Some(vec![0]));
        assert_eq!(pick_through(&s, at, &none, &inner), Some(vec![0]));
        let outer: HashSet<Vec<usize>> = [vec![0]].into_iter().collect();
        assert_eq!(pick_through(&s, at, &none, &outer), None);
        let file = std::env::temp_dir().join(format!("reyvec-names-{}.rui", std::process::id()));
        std::fs::write(&file, src).unwrap();
        assert_eq!(screen_names(&file), ["Main", "Hud"]);
        let _ = std::fs::remove_file(&file);
        assert_eq!(id_arg("play"), "play");
        assert_eq!(id_arg("новая игра"), "\"новая игра\"");
        assert_eq!(id_arg("1st"), "\"1st\"");
    }

    /// И.11е: в «Открыть» у каждого экрана снимок — прямоугольники и буквы экрана.
    #[test]
    fn open_dialog_has_shots_of_every_screen() {
        let shots = shots(&project().join("ui/demo.rui"));
        let names: Vec<&str> = shots.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Demo", "Settings", "Inventory"]);
        for s in &shots {
            assert!(s.quads.len() > 20, "{}: {}", s.name, s.quads.len());
            assert!(
                s.quads
                    .iter()
                    .all(|(q, ..)| q[0] < q[2] && q[1] < q[3] && q[2] > -0.5 && q[0] < 1.5),
                "{}",
                s.name
            );
        }
        // Разные экраны — разные снимки.
        assert_ne!(shots[0].quads.len(), shots[1].quads.len());
    }

    /// Вкладки: файлы открываются рядом, повторное открытие не плодит вкладку, закрытие
    /// показывает соседнюю; «Создать» и «Импорт» кладут файлы в `ui/`.
    #[test]
    fn tabs_create_and_import() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-tabs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(ui_dir.join("menus")).unwrap();
        std::fs::write(ui_dir.join("a.rui"), "screen A {\n}\n").unwrap();
        std::fs::write(ui_dir.join("menus/b.rui"), "screen B {\n}\n").unwrap();
        std::fs::create_dir_all(dir.join("target/x")).unwrap();
        std::fs::write(dir.join("target/x/skip.rui"), "screen S {\n}\n").unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        let paths: Vec<PathBuf> = s.tab_list().into_iter().map(|(_, p, _)| p).collect();
        assert_eq!(paths, [ui_dir.join("a.rui")], "первый файл открылся сам");
        let (files, outside) = screen_files(&dir);
        assert_eq!(
            files,
            [PathBuf::from("ui/a.rui"), PathBuf::from("ui/menus/b.rui")],
            "сборка пропущена"
        );
        assert!(outside.is_empty(), "{outside:?}");
        s.open_at(&ui_dir.join("menus"), "b.rui");
        s.open_at(&ui_dir, "a.rui");
        assert_eq!(s.order.len(), 2);
        assert_eq!(s.open.as_ref().unwrap().file, "a.rui");
        let id = s.open.as_ref().unwrap().id;
        s.close(id);
        assert_eq!(s.open.as_ref().unwrap().file, "b.rui");
        assert!(s.open.as_ref().unwrap().screen.is_some());
        let id = s.open.as_ref().unwrap().id;
        s.close(id);
        assert!(s.open.is_none() && s.order.is_empty() && s.parked.is_empty());
        s.checked = None;
        s.sync(Some(&dir));
        assert!(s.open.is_none(), "закрытые вкладки сами не возвращаются");

        // «Создать»: имя проверяется, папка — внутри проекта.
        assert_eq!(free_name(&ui_dir), "new_screen");
        assert!(new_file(&dir, "", " ").is_err());
        assert!(new_file(&dir, "../x", "m").is_err());
        assert!(new_file(&dir, "", "a/b").is_err());
        assert!(new_file(&dir, "", "a").is_err(), "a.rui уже есть");
        assert!(new_file(&dir, "styles", "m").is_err(), "служебная папка");
        assert_eq!(ui_path("", "a.rui"), "ui/a.rui");
        assert_eq!(ui_path("/hud/", "a.rui"), "ui/hud/a.rui");
        let (d, f) = new_file(&dir, "hud", "life.rui").unwrap();
        assert_eq!((d, f.as_str()), (ui_dir.join("hud"), "life.rui"));
        assert!(UiScreen::load(&ui_dir.join("hud"), "life.rui").is_ok());

        // «Импорт»: экран со стилем из другого проекта; занятое имя получает номер.
        let other = dir.join("other");
        std::fs::create_dir_all(other.join("styles")).unwrap();
        std::fs::write(
            other.join("styles/look.rui"),
            "style big {\n    .font(40)\n}\n",
        )
        .unwrap();
        std::fs::write(
            other.join("a.rui"),
            "head {\n    styles(\"styles/look\")\n}\nscreen A {\n    Text(\"x\").class(big)\n}\n",
        )
        .unwrap();
        if let Err(e) = UiScreen::load(&other, "a.rui") {
            panic!("{e}");
        }
        let done = import(&ui_dir, &[other.join("a.rui")]);
        assert_eq!(done.opened, ["a2.rui"], "{done:?}");
        assert!(done.failed.is_empty(), "{done:?}");
        assert_eq!(done.copied, ["styles/look.rui"], "{done:?}");
        assert!(UiScreen::load(&ui_dir, "a2.rui").is_ok());
        let again = import(&ui_dir, &[other.join("a.rui")]);
        assert_eq!(again.kept, ["styles/look.rui"], "{again:?}");
        // Стили и темы — не экраны: «Открыть» их не показывает.
        // Экраны вне ui/ — отдельно, «Перенести в ui/» переносит файл со стилем.
        let (inside, outside) = screen_files(&dir);
        assert!(
            !inside.iter().any(|f| f.ends_with("styles/look.rui")),
            "{inside:?}"
        );
        assert_eq!(outside, [PathBuf::from("other/a.rui")]);
        let moved = move_into_ui(&dir, &outside[0]);
        assert!(moved.contains("a4.rui"), "a2 и a3 уже заняты: {moved}");
        assert!(!other.join("a.rui").exists());
        assert!(
            other.join("styles/look.rui").exists(),
            "стиль остался на месте"
        );
        assert!(UiScreen::load(&ui_dir, "a4.rui").is_ok());
        assert!(screen_files(&dir).1.is_empty());
        // Справка «где упоминается»: сцена зовёт ui/menus/b.rui.
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(dir.join("scenes/s.ron"), "(ui: \"ui/menus/b.rui\")").unwrap();
        let (inside, _) = screen_files(&dir);
        let used = used_by(&dir, &inside);
        let at = inside
            .iter()
            .position(|p| p.ends_with("menus/b.rui"))
            .unwrap();
        assert_eq!(used[at], ["scenes/s.ron"]);
        let a = inside.iter().position(|p| p.ends_with("ui/a.rui")).unwrap();
        assert!(used[a].is_empty(), "{:?}", used[a]);
        assert!(!done.report().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_library_block_goes_into_an_empty_screen() {
        let empty = "screen Main {\n}\n";
        for (name, _, text) in LIBRARY.iter().chain(&READY) {
            let p = reyvec_ui::edit::insert_block(empty, Place::Inside(1, 1), text).unwrap();
            let s = UiScreen::parse(&p.text).unwrap_or_else(|e| panic!("{name}: {e}\n{}", p.text));
            let path = find_at(&s, p.line, p.column).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(path, [0], "{name}");
        }
        let s = UiScreen::parse(NEW_FILE).unwrap();
        assert!(s.root().unwrap().children.is_empty());
    }
}
