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
//! ([`reyvec_ui::edit`]) — одна строка, остальное как было; крестик убирает своё значение, и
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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reyvec_text::GlyphAtlas;
use reyvec_ui::edit::Place;
use reyvec_ui::model::{Element, Kind};
use reyvec_ui::{QuadKind, Texts, UiAction, UiDraw, UiEvent, UiKey, UiScreen};

use crate::editor::explorer::chevron;
use crate::editor::history::Steps;
use crate::editor::icons::button as named_icon;
use crate::editor::link::Link;
use crate::editor::theme::*;
use crate::editor::ui::{paint_eye, paint_lock};
use text::RuiText;

pub(crate) mod actions;
mod add_menu;
mod args_card;
mod behaviour_card;
mod canvas;
#[cfg(test)]
mod coverage;
pub(crate) mod debug;
mod dialogs;
mod ease_pick;
mod edit;
mod elements;
mod files;
pub(crate) mod fx_card;
mod langs;
mod layers_card;
mod lens;
mod live;
mod logic;
mod motion;
mod panels;
mod screen_card;
mod script_help;
// Показ экрана для «Сюжета» (МС.5): им пользуется «Тест» сюжета, следующим PR.
#[allow(dead_code)]
pub(crate) mod preview;
mod quick;
pub(crate) use quick::thumb as quick_thumb;
mod quick_card;
mod quick_more;
mod sample;
#[cfg(test)]
pub(crate) use style_card::SECTIONS_OPEN;
mod shelf;
mod shots;
mod signs;
mod states_card;
mod style;
mod style_card;
mod styles;
mod tabs;
mod templates;
pub(crate) mod text;
mod text_mode;
mod theme_table;
mod tree;
mod view;

pub(crate) use add_menu::AddGroup;
use canvas::*;
use edit::*;
pub(crate) use files::screen_files;
use files::*;
use shots::*;
use style::*;
use tree::*;
use view::*;

/// Как часто смотреть, не поменялись ли файлы.
const POLL: Duration = Duration::from_millis(250);
/// Главный язык: его слова видны, если в другом языке ключа нет.
const MAIN_LANG: &str = "ru";

/// Сколько ждать после последнего движения ползунка, прежде чем записать файл.
const SETTLE: Duration = Duration::from_millis(150);
/// Сколько правок помнит «Отменить».
const UNDO: usize = 100;

/// Блоки, в которые кладут другие блоки (и сам экран).
const CONTAINERS: [&str; 9] = [
    "Column", "Row", "Grid", "Scroll", "Stack", "Rect", "Layer", "screen", "overlay",
];

/// Блок библиотеки «Добавить блок»: название, подсказка, текст блока для файла, группа
/// в меню и значок Lucide плитки.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Block {
    pub(crate) name: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) text: &'static str,
    pub(crate) group: AddGroup,
    pub(crate) icon: &'static str,
}

/// Библиотека: простые блоки.
pub(crate) const LIBRARY: [Block; 16] = [
    Block {
        name: "Текст",
        hint: "Надпись",
        text: "Text(\"Текст\")",
        group: AddGroup::Text,
        icon: "type",
    },
    Block {
        name: "Значок",
        hint: "Значок Lucide цветом букв; имя — Ctrl+щелчок по нему",
        text: "Icon(\"star\").size(32)",
        group: AddGroup::Text,
        icon: "star",
    },
    Block {
        name: "Кнопка",
        hint: "Нажатие пишет в консоль; действие правится в файле",
        text: "Button(\"Кнопка\") { log(\"нажата\") }",
        group: AddGroup::Buttons,
        icon: "mouse-pointer-click",
    },
    Block {
        name: "Кнопка со значком",
        hint: "Значок слева от надписи; значок — в панели «Стиль»",
        text: "Button(\"Играть\", icon: \"play\") { log(\"нажата\") }",
        group: AddGroup::Buttons,
        icon: "square-play",
    },
    Block {
        name: "Кнопка-значок",
        hint: "Только значок, без надписи",
        text: "Button(icon: \"settings\") { log(\"нажата\") }",
        group: AddGroup::Buttons,
        icon: "settings",
    },
    Block {
        name: "Столбец",
        hint: "Блоки сверху вниз",
        text: "Column(spacing: 12) {\n}",
        group: AddGroup::Layout,
        icon: "rows-3",
    },
    Block {
        name: "Строка",
        hint: "Блоки слева направо",
        text: "Row(spacing: 12) {\n}",
        group: AddGroup::Layout,
        icon: "columns-3",
    },
    Block {
        name: "Стопка",
        hint: "Блоки друг на друге",
        text: "Stack {\n}",
        group: AddGroup::Layout,
        icon: "layers",
    },
    Block {
        name: "Сетка",
        hint: "Ячейки по 3 в ряд",
        text: "Grid(columns: 3, spacing: 8) {\n}",
        group: AddGroup::Layout,
        icon: "grid-3x3",
    },
    Block {
        name: "Прокрутка",
        hint: "Что не влезло — прокручивается колесом",
        text: "Scroll {\n}\n.height(300)",
        group: AddGroup::Layout,
        icon: "scroll",
    },
    Block {
        name: "Прямоугольник",
        hint: "Цветная плашка",
        text: "Rect().size(200, 100).background(#3A3F4A)",
        group: AddGroup::Text,
        icon: "rectangle-horizontal",
    },
    Block {
        name: "Пустое место",
        hint: "Раздвигает соседей",
        text: "Spacer()",
        group: AddGroup::Layout,
        icon: "move-horizontal",
    },
    Block {
        name: "Полоска",
        hint: "Заполнена на долю: здоровье, загрузка",
        text: "Bar(0.6).size(300, 16)",
        group: AddGroup::Bars,
        icon: "battery-medium",
    },
    Block {
        name: "Ползунок",
        hint: "Громкость из настроек игрока",
        text: "Slider($settings.audio.volume, from: 0, to: 1, step: 0.05).width(200)",
        group: AddGroup::Input,
        icon: "sliders-horizontal",
    },
    Block {
        name: "Переключатель",
        hint: "Музыка из настроек игрока",
        text: "Toggle($settings.audio.music)",
        group: AddGroup::Input,
        icon: "toggle-right",
    },
    Block {
        name: "Поле ввода",
        hint: "Имя игрока из настроек",
        text: "TextField($settings.player.name, max: 16)",
        group: AddGroup::Input,
        icon: "text-cursor-input",
    },
];

/// Готовые наборы блоков.
pub(crate) const READY: [Block; 4] = [
    Block {
        name: "Меню",
        hint: "Заголовок и три кнопки столбцом",
        text: "Column(spacing: 12, align: stretch) {\n    Text(\"Меню\").text_size(48)\n    Button(\"Играть\") { close() }\n    Button(\"Настройки\") { log(\"настройки\") }\n    Button(\"Выйти\") { quit() }\n}\n.padding(24)",
        group: AddGroup::Ready,
        icon: "menu",
    },
    Block {
        name: "Окно",
        hint: "Плашка с заголовком и кнопкой «Закрыть»",
        text: "Column(spacing: 16) {\n    Text(\"Заголовок\").text_size(32)\n    Text(\"Текст окна\")\n    Button(\"Закрыть\") { back() }\n}\n.padding(24)\n.radius(12)\n.background(#1E2230E6)",
        group: AddGroup::Ready,
        icon: "app-window",
    },
    Block {
        name: "Здоровье героя",
        hint: "Подпись и полоска от здоровья героя",
        text: "Row(spacing: 8, align: center) {\n    Icon(\"heart\").color(#E5484D)\n    Text(\"Здоровье\")\n    Bar(game.hero.hp / game.hero.hp_max).size(240, 14)\n}",
        group: AddGroup::Ready,
        icon: "heart",
    },
    Block {
        name: "Громкость",
        hint: "Подпись и ползунок громкости",
        text: "Row(spacing: 12, align: center) {\n    Text(\"Громкость\")\n    Slider($settings.audio.volume, from: 0, to: 1, step: 0.05).width(200)\n}",
        group: AddGroup::Ready,
        icon: "volume-2",
    },
];

/// Новый файл экрана: пустой `head` и экран-холст. Холст — корень экрана: прозрачный,
/// на всё окно игры (размер берётся из окна; основное разрешение проекта — позже, см.
/// `docs/roadmap/interfeys.md`), без отступов. Его свойства правятся строкой «Холст» в
/// дереве.
const NEW_FILE: &str = "// Новый экран. Холст прозрачный и занимает всё окно игры.\n// Блоки кладутся мышкой (значок «+» справа вверху) или пишутся внутри screen.\n\nhead {\n    theme(\"system:forge\")\n}\n\nscreen Main {\n}.background(#00000000).padding(0)\n";

/// Свойства нового холста, как в [`NEW_FILE`]: то же у «Новый экран в открытом файле».
const CANVAS_MODS: &str = ".background(#00000000).padding(0)";

/// Что тащат мышью: блок экрана (путь в дереве) или новый блок из библиотеки.
#[derive(Clone, Debug)]
enum Dragged {
    Block(Vec<usize>),
    New(String),
}

/// Правка строения экрана.
#[derive(Clone, Debug)]
enum Op {
    Insert(Place, String),
    Move(Vec<usize>, Place),
    /// Свободный блок, брошенный с Ctrl в другой контейнер (круг 6): переносится туда, и
    /// его `.free` — новые x, y от угла нового родителя (блок остаётся на месте экрана).
    MoveFree(Vec<usize>, Place, [f32; 2]),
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
    /// Модификатор `.name(args)` внутри состояния `.state { … }` (СП.3).
    StateSet(String, &'static str, String),
    /// Убрать `.name` из состояния; пустое состояние уходит.
    StateRemove(String, &'static str),
    /// Новое условие вместо прежнего: `when(narrow)` → `when(wide)` (СВ.4).
    StateRename(String, String),
    /// Убрать состояние или условие целиком.
    StateDrop(String),
    /// Именованное значение в скобках блока (`icon: "play"` у кнопки); `None` — убрать.
    Arg(&'static str, Option<String>),
    /// Первое значение без имени в скобках блока: связь `$путь`, имя значка, значение
    /// полоски (СВ.1).
    First(String),
    /// Строка `head` файла (СВ.5): `script("…")`; `None` — убрать.
    Head(&'static str, Option<String>),
    /// Обернуть блок в `if …`/`for …` (СВ.6): что после слова, со словом.
    Wrap(String),
    /// Убрать условие или повтор номер N вокруг блока (от внешнего).
    Unwrap(usize),
    /// Новое условие или повтор номер N: что после слова до `{`.
    WrapHead(usize, String),
    /// Другой вид раскладки (Ир.7): `Column` → `Row`, `Grid`, `Stack`; лишнее для
    /// нового вида в скобках уходит, сетке нужное ставится.
    Kind(&'static str),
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

/// Вкладки панели «Стиль» у блока (СП.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StyleTab {
    /// Что блок из себя представляет: текст, раскладка, заливка, эффекты.
    #[default]
    Look,
    /// Как блок меняется при наведении, нажатии, фокусе… (СП.3).
    States,
    /// Откуда взялось каждое свойство.
    Origins,
}

/// Ровный фон под экраном (линейный цвет): тёмно-серый, как пустое окно игры.
const BACKDROP: [f32; 4] = [0.018, 0.02, 0.025, 1.0];
/// Полоса над экраном: вкладки открытых файлов.
const BAR_HEIGHT: f32 = 36.0;
/// Полоса инструментов под холстом: блоки, выравнивание и форма окна.
const TOOLS_HEIGHT: f32 = 46.0;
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
const SERVICE_DIRS: [&str; 7] = [
    "styles", "themes", "fonts", "lang", "images", "fx", "library",
];

/// Окно поверх редактора.
enum Dialog {
    /// «Создать»: имя файла, папка внутри `ui/` (пусто — сама `ui/`), что не так.
    Create {
        name: String,
        folder: String,
        /// В списке папок выбрано «Новая папка…»: имя вписывают в поле.
        new_folder: bool,
        note: Option<String>,
        /// Готовый экран, с которого начать (И.13ж); `None` — пустой.
        template: Option<usize>,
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
    /// Растёт при каждом разборе файла: по нему пересчитываются снимки размеров и пример
    /// данных. Атлас букв видеокарта сверяет по его собственной отметке.
    key: u64,
    selected: Option<Vec<usize>>,
    /// Ещё выбранные блоки (Shift+щелчок, И.13и), кроме главного `selected`.
    also: Vec<Vec<usize>>,
    /// С чего начинается Shift-выбор подряд в дереве (раунд 10).
    anchor: Option<Vec<usize>>,
    /// Рамка выбора мышью по пустому месту холста (раунд 10).
    marquee: crate::editor::select::Marquee,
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
    /// Что выделено в поле текста блока (буквы по порядку): кнопки разметки (ТК.3)
    /// оборачивают его тегом.
    text_pick: Option<(Vec<usize>, std::ops::Range<usize>)>,
    /// Поле «Значок» кнопки, пока его набирают (раунд 9).
    typing_icon: Option<(Vec<usize>, String)>,
    /// Окно «▾» выбора значка кнопки (раунд 10): блок и поиск в нём.
    icon_pick: Option<(Vec<usize>, quick::IconPick)>,
    /// Поле значения в скобках блока, пока его набирают (СВ.1).
    typing_arg: args_card::Typing,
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
    /// Это файл темы: в окне таблица всех видов блоков в этой теме (И.14д), блоки
    /// таблицы мышью не правятся.
    table: bool,
    /// Ручку рамки выбранного блока тянут (И.11з).
    grab: Option<Grab>,
    /// Лупа холста (круг 6): масштаб и сдвиг, куда она плавно едет («Фокус»), для какого
    /// «Фокуса» уже ехала и пикселей на точку окна в прошлом кадре.
    lens: lens::Lens,
    lens_to: Option<lens::Lens>,
    lens_for: Option<Instant>,
    /// Режим только что сменили (Роман, 2026-12-28): окно холста стало другим, и
    /// приближенный выбранный блок встаёт посередине нового окна. Сколько кадров ещё
    /// ждать, пока экран разложится под новое окно, и где блок был в прошлом кадре.
    refocus: u8,
    refocus_at: Option<[f32; 4]>,
    ppp: f32,
    /// Свободный блок тянут мышью (круг 6): какой, его `.free` в начале и сдвиг мыши
    /// (пиксели экрана) в прошлом кадре.
    free_drag: Option<(Vec<usize>, [f32; 2], egui::Vec2)>,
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
    /// Движение экрана (Роман, 2026-12-28): справа «Движение» блока и темы.
    Motion,
}

/// Ручка рамки: угол или середина стороны (`-1, 0, 1` по x и y) или поворот.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Side(i8, i8),
    Turn,
}

#[derive(Default)]
pub(crate) struct UiScreens {
    /// Прочитанные файлы стилей, языков и тем для панели свойств.
    shelf: shelf::Shelf,
    /// Где в прошлом кадре была рамка экрана (окно просмотра движка).
    shown: Option<Rect>,
    /// Полоса инструментов под холстом (только в режиме правки мышью).
    tools: Option<Rect>,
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
    /// Окно «Создать» или «Импорт».
    dialog: Option<Dialog>,
    /// Список «Открыть» под значком (собирается, когда список открывают).
    opener: Option<Opener>,
    /// Файлы `.rui` в ней (без подпапок: темы и стили лежат в `themes/`, `styles/`).
    files: Vec<String>,
    open: Option<Open>,
    checked: Option<Instant>,
    /// Выбранный размер окна игры (номер в [`FRAMES`]).
    frame: usize,
    /// Свой размер окна игры, вписанный числами; `None` — по [`Self::frame`].
    custom_frame: Option<[f32; 2]>,
    /// Окно «Настройки просмотра» под шестерёнкой открыто.
    settings_open: bool,
    /// Вкладка панели «Стиль» у выбранного блока (СП.1): «Вид» или «Откуда».
    style_tab: StyleTab,
    /// Состояние, которое правится во вкладке «Состояния» (`hover`, `pressed`…; пусто —
    /// наведение).
    style_state: String,
    /// Поле условия во вкладке «Состояния», пока его набирают (СВ.4).
    cond_typing: args_card::Typing,
    /// Не показывать выбранный блок на холсте в этом состоянии.
    hide_state: bool,
    /// Рисовать уровень позади экрана (как в игре), а не ровный фон.
    level_behind: bool,
    /// «Поведение»: имя новой функции, пока его набирают, и что не вышло.
    new_fn: Option<String>,
    logic_note: Option<String>,
    /// «Симуляция» экрана (И.11к): экран живёт, как в игре; имя экрана, с которого
    /// начали.
    live: Option<String>,
    /// Строки для «Консоли»: что сделали нажатые в симуляции кнопки.
    said: Vec<(Color32, String)>,
    /// Карточка быстрых настроек у блока на холсте свёрнута (Роман, 2026-12-28).
    quick_folded: bool,
    /// «Симуляция» перешла в другие файлы экранов (`open("x.rui")`): откуда пришли,
    /// по порядку; `back()` с первого экрана возвращает в последний.
    live_trail: Vec<PathBuf>,
    /// Файлы, которые открыть в своей вкладке (новый скрипт экрана — в редакторе кода).
    go: Vec<Link>,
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
    /// Пример данных игры для просмотра (И.13б): значения проекта, что читает открытый
    /// экран (по вкладке и разбору), переложить ли пример заново, открыто ли окно.
    sample: sample::Sample,
    sample_found: Option<((u64, u64), sample::Found)>,
    sample_dirty: bool,
    sample_open: bool,
    /// Скрипты рядом с экраном на время «Симуляции» (И.13в).
    scripts: Option<live::LiveScripts>,
    /// Скрипт экрана из `script(…)` на время «Симуляции» (`ui.on_*`, `screen.*`) — тот
    /// же хозяин логики, что в игре, и ошибки, уже сказанные в «Консоль».
    screen_logic: Option<(reyvec_screen::ScreenLogic, Vec<String>)>,
    /// Узлы скрипта экрана, сработавшие в «Симуляции» (Ил.3): их забирает поведение
    /// узлами, чтобы подсветить.
    node_hits: Vec<reyvec_script::NodeHit>,
    /// «Сделать стилем…» (И.13д): набираемое имя нового стиля.
    style_name: Option<String>,
    /// «Сделать переводимым…» (И.13е): набираемый ключ.
    tr_key: Option<String>,
    /// «В библиотеку…» (И.13ж): набираемое имя своего куска.
    piece_name: Option<String>,
    /// Меню «Добавить блок»: группа, поиск, показанный справа пункт.
    add_menu: add_menu::AddMenu,
    /// Буфер блоков (И.13и): тексты скопированных блоков, общий для всех экранов.
    clip: Vec<String>,
    /// Буфер оформления (раунд 10, Ctrl+Alt+C): модификаторы и состояния блока.
    look_clip: Option<canvas::LookClip>,
    /// Окно «Все размеры окна» и его снимки (ключ — разбор и длина текста файла).
    sizes_open: bool,
    sizes: Option<((u64, u64), Vec<SizeShot>)>,
    /// Список рисования с лупой для видеокарты (пока лупа не «как есть»).
    lensed: UiDraw,
}

/// Сколько точек холста (размеры в `.rui`) в одном пикселе окна, где разложен экран
/// (с лупой — увеличенного): масштаб по меньшей стороне, как в игре (Ад.1).
fn points_per_px(s: &UiScreen) -> f32 {
    s.root().and_then(|_| s.block_rect(&[])).map_or(1.0, |r| {
        1.0 / s
            .scale_for([(r[2] - r[0]).max(1.0), (r[3] - r[1]).max(1.0)])
            .max(1e-6)
    })
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(FONT_SMALL).color(MUTED));
}

fn hint(ui: &Ui, rect: Rect, text: &str) {
    // Длинная ошибка переносится по строкам: одной строкой она уходила за оба края.
    let wide = (rect.width() - 48.0).clamp(80.0, 720.0);
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(FONT_BODY),
        TEXT_DIM,
        wide,
    );
    job.halign = egui::Align::Center;
    let painter = ui.painter_at(rect);
    let galley = painter.layout_job(job);
    let top = rect.center().y - galley.size().y * 0.5;
    painter.galley(egui::pos2(rect.center().x, top), galley, TEXT_DIM);
}

/// Экран с языками из `ui/lang` и файлы языков (за ними тоже следим).
/// Экран, файлы языков и пробелы в переводах.
type Loaded = (UiScreen, Vec<PathBuf>, Vec<String>);

fn load(dir: &Path, file: &str) -> Result<Loaded, String> {
    load_src(dir, file, None)
}

/// Как [`load`], но текст файла может быть дан готовым (правка, пока её тянут).
fn load_src(dir: &Path, file: &str, src: Option<&str>) -> Result<Loaded, String> {
    load_as(dir, file, src, None, None, None, None)
}

/// Как [`load_src`], но взамен экрана `old`: его язык, тема, данные для просмотра и
/// готовые буквы переходят в новый, и экран собирается один раз (правка блока не
/// дёргает кадр, Роман, 2026-12-06). После удачной загрузки `old` рисовать нельзя.
fn load_over(
    dir: &Path,
    file: &str,
    src: Option<&str>,
    old: Option<&mut UiScreen>,
) -> Result<Loaded, String> {
    let lang = old.as_ref().map(|o| o.lang().to_owned());
    let theme = old.as_ref().and_then(|o| o.theme().map(str::to_owned));
    load_as(dir, file, src, lang.as_deref(), theme.as_deref(), old, None)
}

/// Как [`load_src`], но сразу с языком и темой экрана `like` (показ правки, пока её
/// тянут). Готовые буквы берутся у `old` — прошлого показа, который новый заменит, а без
/// него — копией у `like`: первый кадр показа не грузит в видеокарту атлас, картинки и
/// фоны заново (Роман, 2026-12-08: «при старте растягивания контейнера рывок»).
fn load_like(
    dir: &Path,
    file: &str,
    src: Option<&str>,
    like: Option<&UiScreen>,
    old: Option<&mut UiScreen>,
) -> Result<Loaded, String> {
    let lang = like.map(UiScreen::lang);
    let theme = like.and_then(UiScreen::theme);
    load_as(dir, file, src, lang, theme, old, like)
}

/// Папка переводов экранов `dir`: своя `lang`, если она есть, иначе общая папка движка —
/// как в игре (`RuiDemo::load`). Без этого у демо, где своих переводов нет, кнопки на
/// холсте были подписаны ключами (`menu.new_game`), а в игре — словами.
pub(crate) fn lang_dir(dir: &Path) -> PathBuf {
    let own = dir.join("lang");
    if own.is_dir() {
        return own;
    }
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/lang");
    if engine.is_dir() { engine } else { own }
}

fn load_as(
    dir: &Path,
    file: &str,
    src: Option<&str>,
    lang: Option<&str>,
    theme: Option<&str>,
    old: Option<&mut UiScreen>,
    like: Option<&UiScreen>,
) -> Result<Loaded, String> {
    if theme_table::is_theme_file(&dir.join(file)) {
        return Ok((
            theme_table::load_table(dir, file, src)?,
            Vec::new(),
            Vec::new(),
        ));
    }
    let lang_dir = lang_dir(dir);
    let mut langs = Vec::new();
    let mut gaps = Vec::new();
    let mut texts = None;
    if lang_dir.is_dir() {
        let t = Texts::load(&lang_dir, MAIN_LANG).map_err(|e| show(&e, file))?;
        langs = t.files().to_vec();
        gaps = t.gaps();
        texts = Some(t);
    }
    let before = reyvec_ui::Before {
        // Язык по умолчанию — главный.
        lang: lang.or(texts.as_ref().map(|_| MAIN_LANG)),
        texts,
        theme,
        old,
        like,
    };
    let screen = UiScreen::load_before(dir, file, src, before).map_err(|e| show(&e, file))?;
    Ok((screen, langs, gaps))
}

fn show(e: &reyvec_ui::UiError, file: &str) -> String {
    match e {
        reyvec_ui::UiError::File { .. } => e.to_string(),
        _ => format!("{file}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    /// Рывок в начале растягивания рамки (Роман, 2026-12-08): первый кадр показа правки
    /// собирался с нуля — новый атлас букв, новые ключи картинок и живого фона, и
    /// видеокарта грузила всё заново (и ещё раз, когда показ уходил). Теперь показ берёт
    /// копии у открытого экрана: ключи те же.
    #[test]
    fn first_preview_reuses_letters_pictures_and_effects() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let (mut open, ..) = load_src(&dir, "demo.rui", None).unwrap();
        let keys = |s: &mut UiScreen| {
            let (d, atlas) = s.draw_with_atlas([1600.0, 900.0]);
            let images: Vec<u64> = d.images.iter().map(|i| i.key).collect();
            let effects: Vec<u64> = d.effects.iter().map(|e| e.key).collect();
            (atlas.stamp(), images, effects)
        };
        let before = keys(&mut open);
        assert!(!before.2.is_empty(), "в demo.rui есть живой фон");
        let src = std::fs::read_to_string(dir.join("demo.rui")).unwrap();
        let (mut preview, ..) = load_like(&dir, "demo.rui", Some(&src), Some(&open), None).unwrap();
        assert_eq!(keys(&mut preview), before, "атлас, картинки и фон те же");
        // Открытый экран цел и рисуется, как раньше.
        assert_eq!(keys(&mut open), before);
    }

    use super::*;

    /// Правка блока перечитывает экран (Роман, 2026-12-06: «при добавлении элементов
    /// кадры падают»): экран собирается один раз, с прежними языком и темой.
    #[test]
    fn reload_builds_the_screen_once() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-reload-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(ui_dir.join("lang")).unwrap();
        let lang = |name: &str, word: &str| {
            format!("(name: \"{name}\", texts: {{ \"hi\": \"{word}\" }})\n")
        };
        std::fs::write(ui_dir.join("lang/ru.ron"), lang("Русский", "Привет")).unwrap();
        std::fs::write(ui_dir.join("lang/en.ron"), lang("English", "Hello")).unwrap();
        std::fs::write(
            ui_dir.join("main.rui"),
            "theme A { c = #111111 }\ntheme B { c = #222222 }\nscreen Main { Text(tr(\"hi\")) }\n",
        )
        .unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        s.open_file("main.rui");
        let screen = s.open.as_mut().unwrap().screen.as_mut().unwrap();
        screen.set_lang("en").unwrap();
        assert!(screen.set_theme("B").unwrap());
        s.reload();
        let screen = s.open.as_ref().unwrap().screen.as_ref().unwrap();
        assert_eq!(screen.generation() >> 32, 1, "одна сборка на перечитывание");
        assert_eq!((screen.lang(), screen.theme()), ("en", Some("B")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ст.5: путь данных, которого нет в схеме игры, — в «Отладчике экрана» с местом и
    /// подсказкой; свой путь проекта из `ui/dannye.ruid` — нет; в списке путей для
    /// вставки — пути схемы, даже те, что экран ещё не читает.
    #[test]
    fn unknown_data_paths_show_in_the_debugger() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-schema-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(
            ui_dir.join("main.rui"),
            "screen Main {\n    Text(\"\\(game.hero.cions)\")\n    Text(\"\\(game.farm.wheat)\")\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui_dir.join(reyvec_ui::schema::FILE),
            "game.farm.wheat: число\n",
        )
        .unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        s.open_file("main.rui");
        let texts: Vec<String> = s.problems().into_iter().map(|p| p.text).collect();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("строка 2") && t.contains("Может, game.hero.coins?")),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("wheat")), "{texts:?}");
        let found = args_card::known("", &ui_dir);
        assert!(found.values.iter().any(|(p, _)| p == "game.boss.hp"));
        assert!(found.values.iter().any(|(p, _)| p == "game.farm.wheat"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ЛЭ.7: `ui.on_click` с именем, которого нет у блоков, — в «Отладчике экрана» с
    /// подсказкой; правка скрипта видна без перечитывания экрана.
    #[test]
    fn handler_names_show_in_the_debugger() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-handlers-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(
            ui_dir.join("main.rui"),
            "head { script(\"ui/main.luau\") }\nscreen Main {\n    Button(\"Купить\").id(buy)\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui_dir.join("main.luau"),
            "ui.on_click(\"bye\", function() end)\n",
        )
        .unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        s.open_file("main.rui");
        let texts: Vec<String> = s.problems().into_iter().map(|p| p.text).collect();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Скрипт ui/main.luau") && t.contains("Может, buy?")),
            "{texts:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вставка блока без новых букв не гонит атлас букв на видеокарту заново (Роман,
    /// 2026-12-07: «при добавлении кнопки в экран кадры падают»). Загрузка атласа ждёт
    /// видеокарту — это и был рывок; новая буква атлас, конечно, меняет.
    #[test]
    fn insert_keeps_the_letter_atlas() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-atlas-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(
            ui_dir.join("main.rui"),
            "screen Main {\n    Column {\n        Button(\"Кнопка\") { log(\"нажата\") }\n    }\n}\n",
        )
        .unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        s.open_file("main.rui");
        let o = s.open.as_ref().expect("файл открыт");
        assert!(o.screen.is_some(), "{:?}", o.error);
        let key = |s: &mut UiScreens| s.layer([1920.0, 1080.0]).map(|(_, _, k)| k).unwrap();
        let insert = |s: &mut UiScreens, text: &str| {
            let o = s.open.as_mut().unwrap();
            o.selected = Some(vec![0]);
            let place = edit::default_place(o.screen.as_ref().unwrap(), Some(&[0])).unwrap();
            s.run(vec![Op::Insert(place, text.into())]);
            assert_eq!(s.open.as_ref().unwrap().note, None);
        };
        let before = key(&mut s);
        insert(&mut s, "Button(\"Кнопка\") { log(\"нажата\") }");
        assert_eq!(key(&mut s), before, "буквы те же — атлас прежний");
        insert(&mut s, "Rect().size(10, 10)");
        assert_eq!(key(&mut s), before);
        insert(&mut s, "Text(\"Жёлудь\")");
        assert_ne!(key(&mut s), before, "новые буквы — новый атлас");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Значок «записано / не записано» на вкладке (Роман, 2026-12-06).
    #[test]
    fn tab_shows_whether_the_file_is_written() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-saved-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        let path = ui_dir.join("main.rui");
        std::fs::write(&path, "screen Main { Text(\"a\") }\n").unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        assert_eq!(s.saved(&path), view::Saved::Yes, "нечего писать");
        s.text = text::RuiText::open(&path).ok();
        assert_eq!(s.saved(&path), view::Saved::Yes);
        s.text.as_mut().unwrap().text.push_str("// ещё\n");
        assert_eq!(
            s.saved(&path),
            view::Saved::Pending,
            "набрано, но не записано"
        );
        s.text.as_mut().unwrap().error = Some((1, "ошибка".into()));
        assert_eq!(s.saved(&path), view::Saved::Error, "с ошибкой не пишется");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ctrl+щелчок по пути в head (Роман, раунд 9): есть файл — открывается текстом,
    /// нет — создаётся по этому пути вместе с папкой, с окончанием `.ruit` или `.ruis`.
    #[test]
    fn head_path_opens_or_creates_the_file() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-head-{}", std::process::id()));
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(ui_dir.join("styles")).unwrap();
        std::fs::write(ui_dir.join("styles/hud.rui"), "style a { .padding(4) }\n").unwrap();
        let path = ui_dir.join("main.rui");
        std::fs::write(
            &path,
            "head { styles(\"styles/hud\") styles(\"styles/new\") theme(\"themes/forest\") }\nscreen Main { }\n",
        )
        .unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        s.text = text::RuiText::open(&path).ok();
        s.follow_head_file("styles/hud", false);
        assert_eq!(s.text.as_ref().unwrap().path, ui_dir.join("styles/hud.rui"));
        s.text = text::RuiText::open(&path).ok();
        s.follow_head_file("themes/forest", true);
        // Новая тема — `.ruit`, новые стили — `.ruis` (Роман 2026-12-11).
        let made = ui_dir.join("themes/forest.ruit");
        assert_eq!(s.text.as_ref().unwrap().path, made);
        assert!(
            std::fs::read_to_string(&made)
                .unwrap()
                .contains("theme Forest")
        );
        s.text = text::RuiText::open(&path).ok();
        s.follow_head_file("styles/new", false);
        assert_eq!(
            s.text.as_ref().unwrap().path,
            ui_dir.join("styles/new.ruis")
        );
        assert!(
            UiScreen::load(&ui_dir, "main.rui").is_ok(),
            "экран с новой темой читается"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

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

    /// Ст.6: файл со старыми словами языка переписывается по-новому при открытии
    /// вкладки — сам экран и подключённые к нему стили; экран выглядит так же.
    #[test]
    fn old_words_are_rewritten_when_the_file_is_opened() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-old-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ui_dir = dir.join("ui");
        std::fs::create_dir_all(ui_dir.join("styles")).unwrap();
        std::fs::write(
            ui_dir.join("main.rui"),
            "head { styles(\"styles/my\") }\n// мой HUD\nlayer Hud {\n    Text(\"Привет\").font(40, \"Inter\").class(big)\n}.layer(hud)\n",
        )
        .unwrap();
        std::fs::write(ui_dir.join("styles/my.rui"), "style big { .font(50) }\n").unwrap();
        let mut s = UiScreens::default();
        s.sync(Some(&dir));
        let open = s.open.as_ref().unwrap();
        assert!(open.error.is_none(), "{:?}", open.error);
        assert_eq!(
            std::fs::read_to_string(ui_dir.join("main.rui")).unwrap(),
            "head { styles(\"styles/my\") }\n// мой HUD\noverlay Hud {\n    Text(\"Привет\").text_size(40).font(\"Inter\").class(big)\n}.tier(hud)\n"
        );
        assert_eq!(
            std::fs::read_to_string(ui_dir.join("styles/my.rui")).unwrap(),
            "style big { .text_size(50) }\n"
        );
        assert!(
            open.note
                .as_deref()
                .is_some_and(|n| n.contains("Обновил старые слова языка в файле (4)")),
            "{:?}",
            open.note
        );
        let screen = open.screen.as_ref().unwrap();
        assert_eq!(
            screen.element(&[0]).unwrap().font,
            40.0,
            "свой размер сильнее стиля"
        );
        assert!(screen.old_words().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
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
        s.apply(&Edit::Set("text_size", "30".into()), pos);
        s.apply(&Edit::Text("Здравствуй".into()), pos);
        let file = std::fs::read_to_string(ui_dir.join("main.rui")).unwrap();
        assert!(
            file.contains("Text(\"Здравствуй\").text_size(30)   // заголовок"),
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
        s.step_back(true);
        assert_eq!(s.history().undo, Some("свойство «text_size»"));
        s.step_back(true);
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

    /// У демо своих переводов нет: холст берёт общие движка, как игра, и кнопки меню
    /// подписаны словами, а не ключами (находка проверки на 5080).
    #[test]
    fn demo_menu_takes_engine_translations() {
        let ui = project().join("games/demo/ui");
        assert!(!ui.join("lang").exists(), "у демо появились свои переводы");
        let (_, langs, _) = load_as(&ui, "menu.rui", None, None, None, None, None).unwrap();
        assert!(!langs.is_empty(), "переводы не нашлись");
        let texts = Texts::load(&lang_dir(&ui), MAIN_LANG).unwrap();
        assert!(texts.letters(MAIN_LANG).contains('Н'));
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
        assert_ne!(shots[0].quads, shots[1].quads);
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
        assert!(new_file(&dir, "", " ", NEW_FILE).is_err());
        assert!(new_file(&dir, "../x", "m", NEW_FILE).is_err());
        assert!(new_file(&dir, "", "a/b", NEW_FILE).is_err());
        assert!(new_file(&dir, "", "a", NEW_FILE).is_err(), "a.rui уже есть");
        assert!(
            new_file(&dir, "styles", "m", NEW_FILE).is_err(),
            "служебная папка"
        );
        assert_eq!(ui_path("", "a.rui"), "ui/a.rui");
        assert_eq!(ui_path("/hud/", "a.rui"), "ui/hud/a.rui");
        let (d, f) = new_file(&dir, "hud", "life.rui", NEW_FILE).unwrap();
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
        let refs = crate::editor::refs::Index::build(&dir);
        let used = refs.users_of(&dir.join("ui/menus/b.rui"));
        assert_eq!(used.len(), 1);
        assert!(used[0].file.ends_with("scenes/s.ron"));
        assert!(refs.users_of(&dir.join("ui/a.rui")).is_empty());
        assert!(!done.report().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_library_block_goes_into_an_empty_screen() {
        // Новый файл: пустой head и холст со своими свойствами после «}».
        let empty = NEW_FILE;
        let root = UiScreen::parse(NEW_FILE).unwrap().root().unwrap().pos;
        for Block { name, text, .. } in LIBRARY.iter().chain(&READY) {
            let p =
                reyvec_ui::edit::insert_block(empty, Place::Inside(root.line, root.column), text)
                    .unwrap();
            let s = UiScreen::parse(&p.text).unwrap_or_else(|e| panic!("{name}: {e}\n{}", p.text));
            let path = find_at(&s, p.line, p.column).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(path, [0], "{name}");
        }
        let s = UiScreen::parse(NEW_FILE).unwrap();
        assert!(s.root().unwrap().children.is_empty());
        assert_eq!(s.root().unwrap().look.background.map(|c| c.a), Some(0.0));
        // Свойства холста правятся, как у блока: строка экрана с «}.…» после детей.
        let t = reyvec_ui::edit::set_modifier(NEW_FILE, root.line, root.column, "padding", "24")
            .unwrap();
        assert!(t.contains("}.background(#00000000).padding(24)"), "{t}");
    }
}
