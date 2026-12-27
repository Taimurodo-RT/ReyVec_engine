//! Что значат блоки и модификаторы: из разобранного файла ([`crate::syntax`]) — дерево
//! элементов с готовыми размерами, отступами и оформлением.
//!
//! Понимает блоки `Column`, `Row`, `Stack`, `Rect`, `Text`, `Spacer`, модификаторы
//! раскладки и оформления (И.1), стили, классы, переменные и наследование текста (И.2а,
//! [`crate::style`]). Незнакомое имя — ошибка с местом в файле и подсказкой
//! («может, .padding?»), а не молчаливый пропуск: иначе опечатку не найти.

use reyvec_ease::Ease;
use reyvec_vector::Color;

use crate::UiError;
use crate::data::{UiData, compute, is_live, show, truth};
use crate::lang::Texts;
use crate::style::{Info, StyleSet, Vars};
use crate::syntax::{Arg, Modifier, Node, Pos, ScreenDecl, ScreenKind, Value};

/// Длина: пиксели экрана 1920×1080 (на другом экране умножаются на высоту / 1080) или
/// доля родителя.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Len {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

/// Край или середина по одной оси.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    Center,
    End,
    Stretch,
}

/// Как ряд или столбец раскладывает детей вдоль себя.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    Between,
    Around,
}

/// Раскладка элемента: размеры, отступы, место у родителя.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Внутренние отступы: верх, право, низ, лево.
    pub padding: [f32; 4],
    /// Внешние отступы: верх, право, низ, лево.
    pub margin: [f32; 4],
    pub width: Len,
    pub height: Len,
    /// Доля свободного места вдоль ряда или столбца родителя (`Spacer` — 1).
    pub grow: f32,
    /// Место у родителя: по горизонтали и по вертикали. `None` — как решит родитель.
    pub align: (Option<Edge>, Option<Edge>),
    /// Промежуток между детьми ряда или столбца.
    pub spacing: f32,
    /// Как ряд или столбец ставит детей поперёк себя.
    pub cross: Edge,
    pub justify: Justify,
    /// `.visible(false)`: блока нет ни на экране, ни в раскладке.
    pub visible: bool,
    /// `.free(x, y)` (круг 6): блок вне раскладки, на `x`, `y` пикселях от левого верхнего
    /// угла родителя (у корня — экрана), как `position: absolute` в CSS.
    pub free: Option<[f32; 2]>,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            padding: [0.0; 4],
            margin: [0.0; 4],
            width: Len::Auto,
            height: Len::Auto,
            grow: 0.0,
            align: (None, None),
            spacing: 0.0,
            cross: Edge::Start,
            justify: Justify::Start,
            visible: true,
            free: None,
        }
    }
}

/// Оформление прямоугольника элемента.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub background: Option<Color>,
    pub radius: f32,
    /// Обводка: цвет и толщина (внутрь прямоугольника).
    pub border: Option<(Color, f32)>,
    /// Прозрачность элемента и всего внутри него.
    pub opacity: f32,
    /// У `Bar`: цвет заполненной части и сколько заполнено, от 0 до 1.
    pub fill: Option<Color>,
    /// `.fill(gradient(#от, #до, 90))`: заполнение перетекает от `fill` к этому цвету.
    pub fill_gradient: Option<(Color, f32)>,
    pub value: f32,
    /// У `Slider` и `Toggle`: цвет кружка, который тянут.
    pub knob: Option<Color>,
    /// `.transition(…)` (И.4б): за сколько секунд вид плавно перетекает в новый и какие
    /// свойства ([`ANIMATED`], биты по порядку); 0 — сразу.
    pub transition: f32,
    pub transition_mask: u16,
    /// Плавность перехода (`.transition(0.2, ease: out_back)`), общая кривая движка.
    pub transition_ease: Ease,
    /// `.enter(right, 0.3)`: как блок появляется, когда его экран открыли.
    pub enter: Option<(Enter, f32)>,
    /// Плавность появления (`.enter(left, 0.3, ease: out_bounce)`).
    pub enter_ease: Ease,
    /// `.background(gradient(#верх, #низ, 90))` (И.6а): фон перетекает от `background`
    /// к этому цвету; число — угол в градусах (0 — сверху вниз, 90 — слева направо).
    pub gradient: Option<(Color, f32)>,
    /// `.shadow(#000000AA, 16, y: 6)`: мягкая тень под блоком.
    pub shadow: Option<Shadow>,
    /// `.glow(#F5A54A, 12)`: свечение вокруг блока — тень без сдвига, цветная.
    pub glow: Option<(Color, f32)>,
    /// `.background(image("images/icon.png"))` или рамка `frame(…, slice: 12)` (И.6б):
    /// картинка вместо цвета фона.
    pub image: Option<crate::image::ImageUse>,
    /// `.background(shader("fx/sparks.slang"))` (И.6г): живой фон — своя программа
    /// видеокарты из файла игры. Номер — из того же списка путей, что у картинок.
    pub effect: Option<crate::image::ImageId>,
    /// Настройки живого фона по именам (Эф.1): `shader("…", speed: 2, tint: #FF8000)`.
    /// Какие имена есть у эффекта, знает шапка его файла ([`crate::effect`]).
    pub effect_args: crate::effect::EffectArgs,
    /// `.offset(x: 0, y: -6)` (И.6д): сдвиг блока и всего внутри в пикселях экрана
    /// 1920×1080, без перемены раскладки соседей. Чаще всего — в кадрах анимации.
    pub offset: [f32; 2],
    /// `.rotate(15)` (И.11ж): поворот блока и всего внутри вокруг его середины, градусы
    /// по часовой стрелке. Раскладку соседей не меняет, как `.offset`.
    pub rotate: f32,
    /// `.scale(1.1)` (АН.1): увеличение блока и всего внутри вокруг его середины.
    /// Раскладку соседей не меняет, как `.rotate`.
    pub scale: f32,
    /// `.animation(Pulse, 1.5, repeat)` (И.6д): какая анимация блока играет.
    pub motion: Option<MotionUse>,
    /// `.weight(1.5)` у значка `Icon` (И.14в2): толщина линий в клетках 24×24; 0 — как
    /// у темы (`icon_weight`) или набора.
    pub weight: f32,
    /// `.sound("…")` внутри состояния (Вз.6): номер в [`Element::sounds`]; звучит,
    /// когда блок входит в это состояние.
    pub sound: Option<u8>,
    /// `.z(5)` (Вт.13): кто сверху среди соседей. Больше — рисуется позже и ловит мышь
    /// первым; равные — по порядку в файле. Раскладку не меняет; можно в состояниях:
    /// `.hover { .z(10) }` поднимает наведённую карту веера.
    pub z: f32,
}

/// Как блок играет анимацию: номер в [`Element::motions`], длина, задержка, по кругу.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionUse {
    pub index: u8,
    pub secs: f32,
    pub delay: f32,
    pub repeat: bool,
    /// Плавность между кадрами (`.animation(Pulse, 1, ease: in_out_sine)`).
    pub ease: Ease,
}

/// Анимация, найденная для блока: кадры с подставленными переменными блока и какие
/// свойства они меняют (биты [`ANIMATED`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    pub name: String,
    pub keys: Vec<(f32, Vec<Modifier>)>,
    pub mask: u16,
}

/// Модификаторы, которые можно писать в кадрах анимации, и бит свойства у каждого.
const KEYFRAMED: &[(&str, usize)] = &[
    ("background", 0),
    ("border", 1),
    ("opacity", 2),
    ("fill", 3),
    ("value", 4),
    ("knob", 5),
    ("color", 6),
    ("shadow", 7),
    ("glow", 7),
    ("offset", 8),
    ("rotate", 9),
    ("scale", 10),
];

/// Тень блока: цвет, размытие в пикселях экрана 1920×1080 и сдвиг.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub blur: f32,
    pub offset: [f32; 2],
}

/// Свойства, которые умеют плавно меняться: номер в списке — бит в `transition_mask`.
pub const ANIMATED: &[&str] = &[
    "background",
    "border",
    "opacity",
    "fill",
    "value",
    "knob",
    "color",
    "shadow",
    "offset",
    "rotate",
    "scale",
];

/// Откуда блок въезжает, когда открылся экран; `Fade` — только проявляется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    Fade,
    Left,
    Right,
    Top,
    Bottom,
    /// Вырастает из чуть меньшего (АН.1) и проявляется.
    Zoom,
}

/// Что видно сейчас, пока вид плавно перетекает (И.4б): `look`/`color` у элемента —
/// куда он идёт, здесь — откуда и где он сейчас.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anim {
    pub ready: bool,
    pub now: Look,
    pub now_color: Color,
    from: Look,
    from_color: Color,
    target: Look,
    target_color: Color,
    t: f32,
    dur: f32,
    /// Сколько секунд прошло с открытия экрана (для `.enter`).
    pub entered: f32,
    /// Сколько секунд играет анимация `.animation` и какая (номер).
    pub played: f32,
    motion_on: Option<u8>,
}

impl Default for Anim {
    fn default() -> Self {
        Self {
            ready: false,
            now: Look::default(),
            now_color: Color::WHITE,
            from: Look::default(),
            from_color: Color::WHITE,
            target: Look::default(),
            target_color: Color::WHITE,
            t: 0.0,
            dur: 0.0,
            entered: f32::INFINITY,
            played: 0.0,
            motion_on: None,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            background: None,
            radius: 0.0,
            border: None,
            opacity: 1.0,
            fill: None,
            value: 0.0,
            knob: None,
            transition: 0.0,
            transition_mask: 0,
            transition_ease: Ease::OutCubic,
            enter: None,
            enter_ease: Ease::OutCubic,
            gradient: None,
            fill_gradient: None,
            shadow: None,
            glow: None,
            image: None,
            effect: None,
            effect_args: crate::effect::EffectArgs::default(),
            offset: [0.0, 0.0],
            rotate: 0.0,
            scale: 1.0,
            motion: None,
            weight: 0.0,
            sound: None,
            z: 0.0,
        }
    }
}

/// Текст элемента `Text`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpec {
    pub text: String,
    /// Текст с данными игры (`"Монеты: \(game.hero.coins)"`): куски и значения, из
    /// которых `text` собирается заново, когда данные меняются.
    pub parts: Option<Vec<Arg>>,
    /// Высота буквы (em) в пикселях экрана 1920×1080.
    pub size: f32,
    pub color: Color,
    /// Толщина букв, 100–900 (`.weight(bold)`), и выравнивание строк (`.text_align`).
    pub weight: u16,
    pub align: TextAlign,
    /// Свой шрифт (`.font("Pixel")`, ТК.1); `None` — встроенный.
    pub family: Option<crate::fonts::FontName>,
    /// Строки и буквы (ТК.4): интервалы, отступ, «не больше N строк», регистр, перенос.
    pub lines: TextLines,
}

/// Как ставить строки и буквы текста (ТК.4). Наследуется, как цвет, кроме `max_lines`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLines {
    /// `.line_height(1.4)`: расстояние между строками в долях размера букв.
    pub line_height: f32,
    /// `.letter_spacing(2)`: добавка между буквами, пиксели экрана.
    pub letter_spacing: f32,
    /// `.indent(24)`: отступ первой строки абзаца, пиксели экрана.
    pub indent: f32,
    /// `.max_lines(2)`: не больше стольких строк, дальше «…»; 0 — сколько выйдет.
    pub max_lines: u16,
    /// `.text_case(upper)`.
    pub case: reyvec_text::Case,
    /// `.line_break(anywhere)`.
    pub line_break: reyvec_text::Break,
    /// `.vertical(true)` или `.vertical(400)` (ТК.9): столбцы сверху вниз, справа
    /// налево; число — длина столбца в пикселях, 0 — столбцы только по переносам.
    pub vertical: Option<f32>,
}

impl Default for TextLines {
    fn default() -> Self {
        Self {
            line_height: 1.25,
            letter_spacing: 0.0,
            indent: 0.0,
            max_lines: 0,
            case: reyvec_text::Case::AsIs,
            line_break: reyvec_text::Break::Strict,
            vertical: None,
        }
    }
}

/// Слова `.text_case(…)`.
pub const TEXT_CASES: &[(&str, reyvec_text::Case)] = &[
    ("none", reyvec_text::Case::AsIs),
    ("upper", reyvec_text::Case::Upper),
    ("lower", reyvec_text::Case::Lower),
];

/// Слова `.line_break(…)`.
pub const LINE_BREAKS: &[(&str, reyvec_text::Break)] = &[
    ("strict", reyvec_text::Break::Strict),
    ("normal", reyvec_text::Break::Normal),
    ("loose", reyvec_text::Break::Loose),
    ("anywhere", reyvec_text::Break::Anywhere),
];

pub use reyvec_text::Align as TextAlign;

/// Толщины букв по словам (`.weight(bold)`), как в CSS.
pub const TEXT_WEIGHTS: &[(&str, u16)] = &[
    ("thin", 100),
    ("light", 300),
    ("regular", 400),
    ("medium", 500),
    ("semibold", 600),
    ("bold", 700),
    ("black", 900),
];

/// Выравнивание строк по словам (`.text_align(center)`).
pub const TEXT_ALIGNS: &[(&str, TextAlign)] = &[
    ("left", TextAlign::Left),
    ("center", TextAlign::Center),
    ("right", TextAlign::Right),
    ("justify", TextAlign::Justify),
];

/// Что тексты берут у предка, как в CSS: размер, цвет, толщина и выравнивание букв.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub font: f32,
    pub color: Color,
    pub weight: u16,
    pub align: TextAlign,
    pub family: Option<crate::fonts::FontName>,
    /// Обводка, тень и свечение букв (ТК.2).
    pub fx: TextFx,
    /// Строки и буквы (ТК.4).
    pub lines: TextLines,
}

/// Обводка, тень и свечение букв (ТК.2): `.text_outline`, `.text_shadow`, `.text_glow`.
/// Все размеры — в пикселях экрана 1920×1080. Рисуются под буквой из того же поля
/// расстояний, что и сама буква, поэтому шире примерно 1/7 размера букв не бывают.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextFx {
    /// До трёх обводок: цвет и толщина. Рисуются от самой толстой к тонкой.
    pub outlines: [Option<(Color, f32)>; MAX_OUTLINES],
    /// Тень букв: цвет, размытие и сдвиг.
    pub shadow: Option<Shadow>,
    /// Свечение: цвет и размер.
    pub glow: Option<(Color, f32)>,
    /// Цвет ссылок `{a=…}` (ТК.8, `.link_color`); `None` — цвет букв.
    pub link_color: Option<Color>,
    /// Ссылки без черты (`.link_line(false)`): тогда их выделяет только цвет.
    pub link_plain: bool,
}

/// Сколько обводок можно дать буквам сразу, как `outlines` у Ren'Py.
pub const MAX_OUTLINES: usize = 3;

impl TextFx {
    /// Ничего, кроме самих букв.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl Ink {
    /// Начало экрана: размер и цвет темы, обычные буквы по левому краю.
    pub fn base(font: f32, color: Color) -> Self {
        Self {
            font,
            color,
            weight: reyvec_text::NORMAL_WEIGHT,
            align: TextAlign::Left,
            family: None,
            fx: TextFx::default(),
            lines: TextLines::default(),
        }
    }
}

/// Вид элемента.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Column,
    Row,
    /// Дети друг на друге; каждый ставится по своему `.align` (по умолчанию — в середину).
    Stack,
    Text(TextSpec),
    Spacer,
    /// Полоска: фон — пустая часть, `.fill` — заполненная слева на `look.value`.
    Bar,
    /// Сетка (И.8а): дети слева направо по `columns` в строке, дальше — следующая
    /// строка. Ширина столбца — по самому широкому блоку в нём.
    Grid {
        columns: u16,
        /// `Grid(cell: 300)` (Вт.13): столбцов сколько влезет, каждый не уже `cell`
        /// пикселей, поровну по ширине сетки. Окно уже — столбцов меньше. `columns` тогда
        /// не пишется (здесь 0).
        cell: Option<u16>,
    },
    /// Прокрутка (И.8б): дети столбцом, как у `Column`; что не влезло в высоту блока,
    /// прокручивается колесом мыши, а выбранная клавишами кнопка сама въезжает в окно.
    Scroll,
    /// Значок (И.14в2): `Icon("sword")` — из библиотеки Lucide (`reyvec-icons`) или своим
    /// файлом `ui/icons/sword.svg` (свой файл важнее). Рисуется цветом букв (`.color`),
    /// размер по умолчанию — размер букв (`.font`), толщина линий — `.weight`.
    Icon(IconSpec),
}

/// Значок `Icon("…")`.
#[derive(Clone, Debug, PartialEq)]
pub struct IconSpec {
    /// Имя без приставки набора: `sword`.
    pub name: String,
    /// Толщина линий из темы (`icon_weight`); 0 — как у набора.
    pub weight: f32,
    /// `Icon(b.icon)` (Вт.14): имя берётся из данных по этому пути, когда блок рисуется;
    /// `name` тогда пусто.
    pub from: Option<String>,
}

/// Толщина линий значка Lucide по словам, как у весов Phosphor.
/// `fill` и `duotone` — веса только Phosphor (залитый и двухцветный); у Lucide вместо
/// них обычная толщина.
pub const WEIGHTS: &[(&str, f32)] = &[
    ("thin", 1.0),
    ("light", 1.5),
    ("regular", 2.0),
    ("bold", 2.5),
    ("fill", 10.0),
    ("duotone", 11.0),
];

impl Element {
    /// Что тексты внутри берут у этого элемента.
    pub fn ink(&self) -> Ink {
        Ink {
            font: self.font,
            color: self.color,
            weight: self.weight,
            align: self.text_align,
            family: self.family,
            fx: self.text_fx,
            // «Не больше N строк» у каждого текста своё.
            lines: TextLines {
                max_lines: 0,
                ..self.text_lines
            },
        }
    }
}

/// Элемент экрана.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub placement: Placement,
    pub look: Look,
    /// Размер и цвет текста этого элемента и (по наследству) его детей.
    pub font: f32,
    pub color: Color,
    /// Толщина и выравнивание букв этого элемента и (по наследству) его детей.
    pub weight: u16,
    pub text_align: TextAlign,
    /// Свой шрифт этого элемента и (по наследству) его детей (ТК.1).
    pub family: Option<crate::fonts::FontName>,
    /// Обводка, тень и свечение букв этого элемента и (по наследству) его детей (ТК.2).
    pub text_fx: TextFx,
    /// Строки и буквы этого элемента и (по наследству) его детей (ТК.4).
    pub text_lines: TextLines,
    pub children: Vec<Element>,
    pub pos: Pos,
    /// Вид блока, как написан в файле (`Rect`, `Button`), и классы.
    pub type_name: String,
    pub classes: Vec<String>,
    /// Откуда взялось каждое свойство: имя модификатора и источник, последний победил.
    pub origins: Vec<(String, String)>,
    /// Раскладка до модификаторов (у `Spacer` — рост 1, у корня — весь экран).
    pub initial: Placement,
    /// Модификаторы по лестнице, с подставленными переменными: по ним вид блока
    /// пересчитывается, когда меняется состояние (наведение, нажатие, фокус).
    pub script: Vec<Step>,
    /// Место среди соседей (с нуля) и сколько соседей всего: для `.first`, `.odd`, `.nth`.
    pub index: usize,
    pub siblings: usize,
    /// Блок нажимается мышью и выбирается клавиатурой (`Button`).
    pub interactive: bool,
    /// `.disabled()` и `.checked()` у самого блока.
    pub disabled: bool,
    pub checked: bool,
    /// `.id(имя)`: как блок назван в событиях нажатия.
    pub id: Option<String>,
    /// `.hotkey(действие)` (Вз.3): клавиша действия игры (`pause`, `jump`, своё действие)
    /// нажимает блок, пока экран виден.
    pub hotkey: Option<String>,
    /// `.tip("…")` (Вз.3б): подсказка пузырём под блоком, когда мышь задержалась над ним.
    /// Со вставками данных (Вт.14): `.tip("\(m.name): \(m.value) тыс.")`, текст — в
    /// [`tip_text`].
    pub tip: Option<Vec<Arg>>,
    /// `.alt("…")` (ТК.10): что сказать озвучке вместо текстов блока; со вставками
    /// данных `\(путь)`.
    pub alt: Option<Vec<Arg>>,
    /// `.announce()` (ТК.10): озвучка сама читает блок, когда его слова меняются
    /// (реплика диалога), а не только когда на него навели.
    pub announce: bool,
    /// Что озвучка сказала про блок `.announce()` последним.
    pub heard: Option<String>,
    /// `.sound("…")` у самого блока или в его стиле (Вз.6): звук нажатия.
    pub press_sound: Option<String>,
    /// Звуки состояний блока (Вз.6): на них ссылается [`Look::sound`].
    pub sounds: Vec<String>,
    /// Какой звук состояния был в прошлый раз (`None` — блок ещё не смотрели: звуки
    /// состояний, в которых блок уже стоит при открытии экрана, не играют).
    pub sound_was: Option<Option<u8>>,
    /// `Layer("Имя") { … }` (СЛ.1): слой экрана — холст на всё окно; дети ставятся по
    /// своему `.align`. Непрозрачное в слое закрывает кнопки слоёв ниже от мыши.
    pub layer_name: Option<String>,
    /// `.passthrough()` у слоя (СЛ.1): его плашки не ловят мышь — нажатие уходит к
    /// слоям ниже и в игру. Кнопки самого слоя нажимаются как обычно.
    pub passthrough: bool,
    /// `.show_on(hover)` (Ст.6б): биты состояний, в которых часть видна; 0 — видна
    /// всегда. Состояния берутся с родителя: часть кнопки появляется при наведении на
    /// кнопку.
    pub show_on: u16,
    /// Часть с `.show_on` сейчас спрятана: прозрачна, место держит, мышь не ловит (ни
    /// она, ни её дети). Считается в каждом пересчёте вида.
    pub state_hidden: bool,
    /// `.modal()` у слоя (СЛ.5): пока слой виден, мышь и клавиши достаются только ему и
    /// тому, что над ним; слои ниже не нажимаются, нажатие мимо в игру не уходит.
    pub modal: bool,
    /// `.repeat(с)` (Вз.4): зажатый блок нажимается снова каждые `с` секунд после
    /// `REPEAT_DELAY` — как кнопки «+» и «−» у счётчика.
    pub repeat: Option<f32>,
    /// `.hold(с)` (Вз.4): блок нажимается, только если его держали `с` секунд.
    pub hold: Option<f32>,
    /// `.double(функция, значения…)` (Вз.4): что делает двойной щелчок.
    pub double: Option<Action>,
    /// `.drag_limit(x | y | parent)` (Вз.5): куда можно тащить блок.
    pub drag_limit: DragLimit,
    /// Номер строки ближайшего повтора `for` вокруг блока (ЛЭ.1): кнопка «Купить» в
    /// строке товара сообщает, в какой строке её нажали.
    pub row: Option<usize>,
    /// Сейчас: наведена мышь, нажат, выбран клавиатурой ([`HOVER`], [`PRESSED`], [`FOCUS`]).
    pub dynamic: u16,
    /// Слой состояния (МЭ.4): силы наведения, фокуса, нажатия и перетаскивания — доля
    /// цвета содержимого поверх фона. `None` — у блока без поведения или `.state_layer(off)`.
    pub layer: Option<[f32; 4]>,
    /// Что делает кнопка при нажатии, по порядку.
    pub actions: Vec<Action>,
    /// У `Slider` и `Toggle`: куда в данных игры они смотрят и пишут (`$settings.…`).
    pub bind: Option<Bind>,
    /// `.drag(значение)` (И.8в): блок можно тащить мышью; значение — что несут
    /// (номер предмета). Посчитается, когда блок отпустят.
    pub drag: Option<Arg>,
    /// `.drop(функция, значение)`: сюда можно бросить; брошенное зовёт
    /// `функция(что несли, значение)`.
    pub drop: Option<Action>,
    /// `.follow(путь)` (И.9): блок висит над предметом мира — игра даёт точку на
    /// экране по этому пути ([`crate::UiScreen::set_point`]), блок встаёт над ней серединой
    /// нижнего края. Раскладывается один раз, а точка двигает его каждый кадр.
    pub follow: Option<Follow>,
    /// У `TextField` (И.10в): подсказка и предел длины.
    pub field: Option<Field>,
    /// Плавные перемены вида и появление (И.4б).
    pub anim: Anim,
    /// Анимации, которые упомянуты в модификаторах блока (И.6д).
    pub motions: Vec<Motion>,
    /// Кадры играющей анимации, посчитанные от нынешнего вида: доля, вид, цвет текста.
    pub frames: Vec<(f32, Look, Color)>,
    /// С чем блок пересчитан в последний раз (Ст.3): пересчёт пропускает блок, если
    /// ничего из этого не поменялось.
    pub memo: StyleMemo,
}

/// Память пересчёта вида блока (стабилизация UI, Ст.3). Вид блока — чистое следствие
/// его модификаторов, того, что дал предок (`Ink`), состояний и данных игры, которые он
/// читает. Если ни одно не поменялось, пересчитывать его незачем.
#[derive(Clone, Debug, Default)]
pub struct StyleMemo {
    /// Предок и состояния при прошлом пересчёте; `None` — ещё не считался.
    styled: Option<(Ink, u16)>,
    /// Ошибка данных прошлого пересчёта: пока блок не пересчитан, она та же (путь
    /// появится — он среди читаемых, и блок пересчитается).
    failed: Option<UiError>,
    /// Пути данных игры, которые блок читает (из модификаторов, текста, связи).
    reads: Option<Vec<String>>,
}

impl StyleMemo {
    /// Забыть: блок пересчитается в следующий раз в любом случае.
    pub fn forget(&mut self) {
        self.styled = None;
    }
}

// Память не часть смысла блока: два одинаковых блока равны, что бы они ни помнили.
impl PartialEq for StyleMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Что поменялось с прошлого пересчёта вида (Ст.3): `all` — всё (окно, язык, ввод,
/// другой экран), иначе только данные игры по путям `paths`.
#[derive(Clone, Copy, Debug)]
pub struct Changed<'a> {
    pub all: bool,
    pub paths: &'a [String],
}

impl Changed<'_> {
    /// Пересчитать всё.
    pub const ALL: Changed<'static> = Changed {
        all: true,
        paths: &[],
    };
}

/// Пути связаны: один и тот же или один внутри другого (`game.bag` и `game.bag.3.name`).
fn related(a: &str, b: &str) -> bool {
    let inside = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|r| r.is_empty() || r.starts_with('.'))
    };
    inside(a, b) || inside(b, a)
}

/// Пути данных игры в значении.
fn value_paths(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Name(n) if crate::data::is_path(n) => {
            if !out.iter().any(|o| o == n) {
                out.push(n.clone());
            }
        }
        Value::Call(_, args) => {
            for a in args {
                value_paths(&a.value, out);
            }
        }
        Value::Op(a, _, b) => {
            value_paths(a, out);
            value_paths(b, out);
        }
        Value::If(c, a, b) => {
            value_paths(c, out);
            value_paths(a, out);
            value_paths(b, out);
        }
        _ => {}
    }
}

fn modifier_paths(m: &Modifier, out: &mut Vec<String>) {
    for a in &m.args {
        value_paths(&a.value, out);
    }
    for i in m.inner.iter().flatten() {
        modifier_paths(i, out);
    }
}

/// Какие пути данных читает пересчёт вида блока: модификаторы (с состояниями и
/// условиями), аргументы, кадры анимаций, вставки в тексте, связь поля или ползунка.
fn reads_of(el: &Element) -> Vec<String> {
    let mut out = Vec::new();
    for step in &el.script {
        match step {
            Step::Mod(m, _) => modifier_paths(m, &mut out),
            Step::Args(args, _) => {
                for a in args {
                    value_paths(&a.value, &mut out);
                }
            }
        }
    }
    for m in &el.motions {
        for (_, mods) in &m.keys {
            for x in mods {
                modifier_paths(x, &mut out);
            }
        }
    }
    if let Kind::Text(spec) = &el.kind {
        for a in spec.parts.iter().flatten() {
            value_paths(&a.value, &mut out);
        }
    }
    if let Some(b) = &el.bind {
        if !out.contains(&b.path) {
            out.push(b.path.clone());
        }
        if let Some(c) = &b.choice {
            value_paths(c, &mut out);
        }
    }
    out
}

/// Куда смотрит `.follow` (И.9) и что делать блоку, когда предмет за стеной.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    pub path: String,
    pub behind: Behind,
}

/// Блок над предметом, загороженным от камеры (`.follow(путь, behind: …)`, И.9б).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Behind {
    /// Пропадает (так по умолчанию).
    #[default]
    Hide,
    /// Остаётся бледным.
    Dim,
    /// Виден как обычно.
    Show,
}

/// Связь в обе стороны (И.3в): путь в данных и как его меняют.
#[derive(Clone, Debug, PartialEq)]
pub struct Bind {
    pub path: String,
    pub control: Control,
    /// Значение, которое ставит выбор (`.choose($settings.level, "easy")`).
    pub choice: Option<Value>,
}

/// Чем меняется значение по связи.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// Ползунок: число от `from` до `to` шагами `step` (0 — без шагов).
    Slider { from: f32, to: f32, step: f32 },
    /// Переключатель: да или нет.
    Toggle,
    /// Поле ввода текста (И.10в): строка.
    Field,
    /// Один из группы (МЭ.1): нажатие ставит в путь своё значение [`Bind::choice`];
    /// выбранный — в состоянии `selected`.
    Choose,
    /// Раскрывашка (МЭ.6): нажатие переключает да/нет, раскрытый — в состоянии `open`.
    Expand,
}

/// Поведения (МЭ.1, документ «Модель элемента»): модификаторы, которые делают любой блок
/// нажимаемым, переключаемым или выбираемым. Вид они не меняют — только что блок
/// делает с мышью, клавишами и геймпадом и какие состояния получает.
pub const BEHAVIOURS: &[&str] = &["press", "toggle", "choose", "slide", "expand", "focusable"];

/// Поведение блока из его модификаторов: нажимается ли он (`.press()`), связь
/// (`.toggle($путь)`, `.choose($путь, значение)`) и только ли фокус (`.focusable()`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Behaviour {
    pub(crate) press: bool,
    pub(crate) focusable: bool,
    pub(crate) bind: Option<Bind>,
}

fn behaviour(modifiers: &[Modifier], vars: &Vars) -> Result<Behaviour, UiError> {
    let mut out = Behaviour::default();
    for m in modifiers
        .iter()
        .filter(|m| BEHAVIOURS.contains(&m.name.as_str()))
    {
        if m.inner.is_some() {
            return Err(meaning(
                m.pos,
                format!(
                    ".{}: без фигурных скобок; что делать по нажатию — в скобках самого блока: Row {{ … open(Settings) }}.press()",
                    m.name
                ),
            ));
        }
        let args = vars.resolve_args(&m.args)?;
        let path = |a: Option<&Arg>, help: &str| -> Result<String, UiError> {
            match a {
                Some(Arg {
                    name: None,
                    value: Value::Bind(p),
                    pos,
                }) => {
                    if crate::data::is_path(p) {
                        Ok(p.clone())
                    } else {
                        Err(meaning(
                            *pos,
                            format!(
                                "${p}: связь — это путь в данных игры, $settings.… или $game.…"
                            ),
                        ))
                    }
                }
                _ => Err(meaning(m.pos, help)),
            }
        };
        let bind = match m.name.as_str() {
            "press" | "focusable" => {
                if !args.is_empty() {
                    return Err(meaning(
                        m.pos,
                        format!(".{}() пишется без значений", m.name),
                    ));
                }
                if m.name == "press" {
                    out.press = true;
                } else {
                    out.focusable = true;
                }
                None
            }
            "toggle" | "expand" => {
                let help = if m.name == "toggle" {
                    ".toggle($путь): переключает да/нет в данных игры, Row { … }.toggle($settings.audio.music)"
                } else {
                    ".expand($путь): заголовок раскрывает тело, Row { … }.expand($game.ui.more), а тело — .visible(game.ui.more)"
                };
                if args.len() != 1 {
                    return Err(meaning(m.pos, help));
                }
                Some(Bind {
                    path: path(args.first(), help)?,
                    control: if m.name == "toggle" {
                        Control::Toggle
                    } else {
                        Control::Expand
                    },
                    choice: None,
                })
            }
            "slide" => {
                let help = ".slide($путь, from: 0, to: 1, step: 0.1): тянется мышью, стрелками и стиком, Stack { … }.slide($settings.audio.volume)";
                let (mut from, mut to, mut step) = (0.0, 1.0, 0.0);
                for a in args.iter().skip(1) {
                    let slot = match a.name.as_deref() {
                        Some("from") => &mut from,
                        Some("to") => &mut to,
                        Some("step") => &mut step,
                        _ => return Err(meaning(a.pos, help)),
                    };
                    *slot = number(a, help)?;
                }
                if to <= from || step < 0.0 {
                    return Err(meaning(
                        m.pos,
                        ".slide: to больше from, а шаг step не меньше нуля",
                    ));
                }
                Some(Bind {
                    path: path(args.first(), help)?,
                    control: Control::Slider { from, to, step },
                    choice: None,
                })
            }
            _ => {
                let help = ".choose($путь, значение): ставит значение в данные игры, Row { … }.choose($settings.level, \"easy\")";
                match &args[..] {
                    [_, v] if v.name.is_none() => Some(Bind {
                        path: path(args.first(), help)?,
                        control: Control::Choose,
                        choice: Some(v.value.clone()),
                    }),
                    _ => return Err(meaning(m.pos, help)),
                }
            }
        };
        if let Some(b) = bind {
            if out.bind.is_some() {
                return Err(meaning(
                    m.pos,
                    "у блока одна связь: .toggle, .choose, .slide или .expand",
                ));
            }
            out.bind = Some(b);
        }
    }
    Ok(out)
}

/// Поле ввода `TextField($settings.player.name, hint: tr("…"), max: 16)` (И.10в).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Бледная подсказка, пока поле пустое.
    pub hint: String,
    /// Сколько букв можно ввести.
    pub max: usize,
    /// Сейчас видна подсказка, а не текст (поле пустое).
    pub hinted: bool,
}

/// Букв в поле ввода, если `max:` не написан.
pub const FIELD_MAX: usize = 64;

/// Действие кнопки: команда движка (`open(Settings)`, `close()`) или функция Luau
/// рядом с экраном (`new_game()`). Значения посчитаются в момент нажатия: в них могут
/// быть данные игры.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub args: Vec<Arg>,
    pub pos: Pos,
}

/// Команды движка: имя и сколько значений в скобках. Другие имена — функции Luau.
pub const COMMANDS: &[(&str, usize, &str)] = &[
    (
        "open",
        1,
        "открыть экран: open(Settings) — этого файла, open(\"kalkulyator.rui\") — другого файла",
    ),
    ("back", 0, "вернуться на прошлый экран: back()"),
    ("close", 0, "спрятать интерфейс: close()"),
    ("quit", 0, "выйти из игры: quit()"),
    ("next_lang", 0, "следующий язык: next_lang()"),
    ("next_theme", 0, "следующая тема: next_theme()"),
    ("log", 1, "написать в консоль: log(\"текст\")"),
    ("url", 1, "открыть сайт: url(\"https://…\")"),
];

/// Модификаторы, у которых первое значение — цвет (его можно взять из данных игры).
const COLOR_FIRST: &[&str] = &[
    "color",
    "background",
    "fill",
    "knob",
    "border",
    "glow",
    "shadow",
];

/// Шаг пересчёта вида блока: модификатор (с источником) или значения в скобках у
/// `Column` и `Row`.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Mod(Modifier, String),
    Args(Vec<Arg>, String),
}

/// Состояния блока (биты).
pub const HOVER: u16 = 1;
pub const PRESSED: u16 = 2;
pub const FOCUS: u16 = 4;
pub const DISABLED: u16 = 8;
/// Включён: `.toggle`, `Toggle`, `.checked()`.
pub const CHECKED: u16 = 16;
/// Выбран из группы: `.choose` (МЭ.2).
pub const SELECTED: u16 = 32;
/// Тянется мышью: ползунок или блок с `.drag` в пути (МЭ.2).
pub const DRAGGED: u16 = 64;
/// Раскрыт: `.expand` (МЭ.6).
pub const OPEN: u16 = 128;
/// Удерживают: кнопку мыши держат на блоке дольше [`HOLD_SECS`] (Вз.2).
pub const HELD: u16 = 256;
/// Над ним несут: блок с `.drop`, над которым мышь несёт блок с `.drag` (Вз.2).
pub const DROP_HOVER: u16 = 512;
/// Сколько секунд держать кнопку мыши, чтобы нажатие стало удержанием (Вз.2).
pub const HOLD_SECS: f32 = 0.5;

/// Экран: корень — `Stack` на весь экран.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub kind: ScreenKind,
    pub root: Element,
    /// Пути данных, при перемене которых экран собирается заново: числа элементов
    /// списков у `for` и значения в условиях `if` (И.8а).
    pub deps: Vec<String>,
    /// Размер и цвет букв, с которых начинается экран: у темы с базовыми стилями —
    /// её `font` и `text` (И.14г), иначе обычные.
    pub base_font: f32,
    pub base_color: Color,
    /// Роль экрана для сюжета (МС.3): `screen Say { … }.role(say)` — этот экран
    /// показывает реплики с видом «окно»; своя роль — любое слово, `role(phone)`.
    pub role: Option<String>,
    /// Слой экрана (МЭ.6): `.tier(menu)` (старое слово `.layer`) или по роли.
    pub layer: Layer,
    /// Первая ошибка строки `for`, которую пропустили при сборке (Вт.15).
    pub skipped: Option<UiError>,
}

/// Слои экранов сверху вниз (МЭ.6, одна таблица с сюжетными): верхний первым получает
/// клавиши и мышь. Слой задаёт `.tier(…)` у экрана; без него экран сюжетной роли — в
/// `story` (пузырь `bubble` — в `world`), остальные — в `hud`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// Системное поверх всего: «Сохранение…», ошибки.
    System,
    /// Всплывающее у блока: подсказка, выпадающий список.
    Popup,
    /// Уведомления очередью; ввод не берут.
    Toast,
    /// Окно поверх: вопрос, подтверждение. Модальное.
    Dialog,
    /// Меню: главное, пауза. Модальное.
    Menu,
    /// Панель игры: сумка, карта, журнал. Модальная.
    Panel,
    /// Разговор: say, choice, history, nvl, voiceover.
    Story,
    /// Постоянное поверх мира: полоски, монеты.
    #[default]
    Hud,
    /// Таблички и пузыри над предметами мира.
    World,
}

/// Слои по порядку сверху вниз и их слова для `.tier(…)`.
pub const LAYERS: [(Layer, &str); 9] = [
    (Layer::System, "system"),
    (Layer::Popup, "popup"),
    (Layer::Toast, "toast"),
    (Layer::Dialog, "dialog"),
    (Layer::Menu, "menu"),
    (Layer::Panel, "panel"),
    (Layer::Story, "story"),
    (Layer::Hud, "hud"),
    (Layer::World, "world"),
];

impl Layer {
    /// Слово слоя, как в `.tier(…)`.
    pub fn word(self) -> &'static str {
        LAYERS
            .iter()
            .find(|(l, _)| *l == self)
            .map_or("hud", |(_, w)| w)
    }

    /// Модальный слой: пока экран открыт, клавиши и мышь ниже не уходят, а игра решает,
    /// стоит ли мир (системное, окно, меню, панель).
    pub fn modal(self) -> bool {
        matches!(
            self,
            Layer::System | Layer::Dialog | Layer::Menu | Layer::Panel
        )
    }

    /// Слой по роли экрана, если `.layer` не написан.
    pub fn of_role(role: Option<&str>) -> Self {
        match role {
            Some("bubble") => Layer::World,
            Some(_) => Layer::Story,
            None => Layer::Hud,
        }
    }
}

/// Слой экрана из его модификаторов: `.tier(menu)`; без него — по роли.
pub(crate) fn layer_of(modifiers: &[Modifier], role: Option<&str>) -> Result<Layer, UiError> {
    let help = || {
        format!(
            ".tier: ярус экрана в стопке игры — {}; пишется после экрана: screen Pause {{ … }}.tier(menu)",
            LAYERS
                .iter()
                .map(|(_, w)| *w)
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "tier") {
        let layer = match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(w),
                    ..
                },
            ] => LAYERS
                .iter()
                .find(|(_, n)| n == w)
                .map(|(l, _)| *l)
                .ok_or_else(|| meaning(m.pos, help()))?,
            _ => return Err(meaning(m.pos, help())),
        };
        if out.is_some() {
            return Err(meaning(m.pos, "у экрана один ярус: .tier(…) уже есть"));
        }
        out = Some(layer);
    }
    Ok(out.unwrap_or_else(|| Layer::of_role(role)))
}

/// Подсказка к `.role`.
const ROLE_HELP: &str = ".role(say): роль экрана для сюжета — say, choice, bubble, voiceover, heard, history, journal, nvl или своё слово; пишется после экрана: screen Say { … }.role(say)";

/// Роль экрана из его модификаторов: `None` — роли нет.
pub(crate) fn role_of(modifiers: &[Modifier]) -> Result<Option<String>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "role") {
        let word = match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(w),
                    ..
                },
            ] if m.inner.is_none()
                && !w.contains('.')
                && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
            {
                w.clone()
            }
            _ => return Err(meaning(m.pos, ROLE_HELP)),
        };
        if out.is_some() {
            return Err(meaning(m.pos, "у экрана одна роль: .role(…) уже есть"));
        }
        out = Some(word);
    }
    Ok(out)
}

pub(crate) const KINDS: &[&str] = &[
    "Column",
    "Row",
    "Grid",
    "Scroll",
    "Stack",
    "Rect",
    "Layer",
    "Text",
    "Spacer",
    "Button",
    "Bar",
    "Icon",
    "Slider",
    "Toggle",
    "TextField",
];
pub(crate) const MODIFIERS: &[&str] = &[
    "class",
    "var",
    "tone",
    "state_layer",
    "look",
    "spacing",
    "padding",
    "margin",
    "size",
    "width",
    "height",
    "grow",
    "align",
    "anchor",
    "background",
    "radius",
    "border",
    "opacity",
    "z",
    "visible",
    "value",
    "fill",
    "knob",
    "shadow",
    "glow",
    "transition",
    "enter",
    "offset",
    "free",
    "role",
    "rotate",
    "scale",
    "animation",
    "font",
    "text_size",
    "color",
    "weight",
    "text_align",
    "text_outline",
    "text_shadow",
    "text_glow",
    "link_color",
    "link_line",
    "line_height",
    "letter_spacing",
    "indent",
    "max_lines",
    "text_case",
    "line_break",
    "vertical",
    "id",
    "drag",
    "drop",
    "follow",
    "hotkey",
    "sound",
    "tip",
    "alt",
    "announce",
    "passthrough",
    "show_on",
    "modal",
    "repeat",
    "hold",
    "double",
    "drag_limit",
    "press",
    "toggle",
    "choose",
    "slide",
    "focusable",
    "hover",
    "pressed",
    "focus",
    "disabled",
    "checked",
    "selected",
    "dragged",
    "open",
    "held",
    "drop_hover",
    "tier",
    "expand",
    "first",
    "last",
    "odd",
    "even",
    "nth",
    "when",
];
/// Модификаторы состояний и места среди соседей: `.hover { ... }` действует, только когда
/// условие выполнено.
const STATES: &[&str] = &[
    "hover",
    "pressed",
    "focus",
    "disabled",
    "checked",
    "selected",
    "dragged",
    "open",
    "held",
    "drop_hover",
    "first",
    "last",
    "odd",
    "even",
    "nth",
    "when",
];
/// Модификатор состояния или места среди соседей (`.hover`, `.when`, `.first`…).
pub(crate) fn is_state(name: &str) -> bool {
    STATES.contains(&name)
}

/// Размер текста без `.font`.
pub const DEFAULT_FONT: f32 = 24.0;

fn meaning(pos: Pos, message: impl Into<String>) -> UiError {
    UiError::Meaning {
        pos,
        message: message.into(),
    }
}

/// Самое похожее имя из списка, если оно правда похоже: для подсказки при опечатке.
pub fn suggest<'a>(word: &str, known: &[&'a str]) -> Option<&'a str> {
    let distance = |a: &str, b: &str| {
        let a: Vec<char> = a.to_lowercase().chars().collect();
        let b: Vec<char> = b.to_lowercase().chars().collect();
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut row = vec![i + 1];
            for (j, cb) in b.iter().enumerate() {
                let cost = usize::from(ca != cb);
                row.push((prev[j] + cost).min(prev[j + 1] + 1).min(row[j] + 1));
            }
            prev = row;
        }
        prev[b.len()]
    };
    known
        .iter()
        .map(|k| (distance(word, k), *k))
        .filter(|(d, k)| *d <= 2.max(k.len() / 3))
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k)
}

fn unknown(pos: Pos, what: &str, word: &str, known: &[&str], dot: &str) -> UiError {
    let hint = match suggest(word, known) {
        Some(s) => format!(" Может, {dot}{s}?"),
        None => format!(
            " Известны: {}.",
            known
                .iter()
                .map(|k| format!("{dot}{k}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    meaning(pos, format!("незнакомый {what} «{dot}{word}».{hint}"))
}

fn number(arg: &Arg, what: &str) -> Result<f32, UiError> {
    match arg.value {
        Value::Number(n) => Ok(n),
        ref v => Err(meaning(
            arg.pos,
            format!("{what}: ждал число, а здесь {}", v.kind()),
        )),
    }
}

/// Настройки живого фона после пути (Эф.1): только по именам. Число, цвет или вариант
/// выбора словом (`"Сетка"` или `Сетка`).
fn effect_args(args: &[Arg]) -> Result<crate::effect::EffectArgs, UiError> {
    use crate::effect::ArgValue;
    let mut out = crate::effect::EffectArgs::default();
    for a in args {
        let Some(name) = &a.name else {
            return Err(meaning(
                a.pos,
                "shader(…): настройки после пути пишутся по именам — speed: 2",
            ));
        };
        let value = match &a.value {
            Value::Number(n) => ArgValue::Number(*n),
            // Цвет из данных приходит текстом «#RRGGBB».
            Value::Text(t) if t.starts_with('#') => ArgValue::Color(color(a, "shader")?),
            Value::Text(t) | Value::Name(t) => ArgValue::Word(crate::image::intern(t)),
            Value::Color(_) => ArgValue::Color(color(a, "shader")?),
            v => {
                return Err(meaning(
                    a.pos,
                    format!(
                        "shader(…) {name}: ждал число, цвет или вариант, а здесь {}",
                        v.kind()
                    ),
                ));
            }
        };
        if !out.push(name, value) {
            return Err(meaning(
                a.pos,
                format!("shader(…): настроек не больше {}", crate::effect::MAX_ARGS),
            ));
        }
    }
    Ok(out)
}

fn len(arg: &Arg, what: &str) -> Result<Len, UiError> {
    match &arg.value {
        Value::Number(n) => Ok(Len::Px(*n)),
        Value::Percent(p) => Ok(Len::Percent(*p)),
        Value::Name(n) if n == "fill" => Ok(Len::Percent(100.0)),
        Value::Name(n) if n == "auto" => Ok(Len::Auto),
        v => Err(meaning(
            arg.pos,
            format!(
                "{what}: ждал пиксели (200), проценты (50%) или fill, а здесь {}",
                v.kind()
            ),
        )),
    }
}

fn color(arg: &Arg, what: &str) -> Result<Color, UiError> {
    let srgb = |[r, g, b, a]: [u8; 4]| {
        let mut c = Color::from_srgb8(r, g, b);
        c.a = f32::from(a) / 255.0;
        c
    };
    match arg.value {
        Value::Color(c) => Ok(srgb(c)),
        // Цвет из данных игры приходит текстом: `.color(story.say.color)`.
        Value::Text(ref t) => crate::syntax::color_from_text(t).map(srgb).ok_or_else(|| {
            meaning(
                arg.pos,
                format!("{what}: ждал цвет вида #F5A54A, а в данных «{t}»"),
            )
        }),
        ref v => Err(meaning(
            arg.pos,
            format!(
                "{what}: ждал цвет вида #F5A54A, а здесь {}{}",
                v.kind(),
                if matches!(v, Value::Name(n) if n.starts_with("theme.")) {
                    " (переменные темы пишутся var(имя))"
                } else {
                    ""
                }
            ),
        )),
    }
}

/// 1, 2 или 4 числа, как в CSS: все стороны; верх-низ и лево-право; верх, право, низ, лево.
fn sides(m: &Modifier) -> Result<[f32; 4], UiError> {
    let n: Vec<f32> = m
        .args
        .iter()
        .map(|a| number(a, &format!(".{}", m.name)))
        .collect::<Result<_, _>>()?;
    match n[..] {
        [a] => Ok([a; 4]),
        [v, h] => Ok([v, h, v, h]),
        [t, r, b, l] => Ok([t, r, b, l]),
        _ => Err(meaning(
            m.pos,
            format!(
                ".{}: 1, 2 или 4 числа (все стороны; верх-низ и лево-право; верх, право, низ, лево)",
                m.name
            ),
        )),
    }
}

fn edge_word(word: &str) -> Option<Edge> {
    match word {
        "start" | "left" | "top" | "leading" => Some(Edge::Start),
        "center" => Some(Edge::Center),
        "end" | "right" | "bottom" | "trailing" => Some(Edge::End),
        "stretch" | "fill" => Some(Edge::Stretch),
        _ => None,
    }
}

/// `center`, `top`, `bottom_left`, … → (по горизонтали, по вертикали).
fn align_word(arg: &Arg) -> Result<(Option<Edge>, Option<Edge>), UiError> {
    let bad = || {
        meaning(
            arg.pos,
            "место: center, top, bottom, left, right, top_left, top_right, bottom_left, bottom_right, stretch",
        )
    };
    let Value::Name(word) = &arg.value else {
        return Err(bad());
    };
    Ok(match word.as_str() {
        "center" => (Some(Edge::Center), Some(Edge::Center)),
        "stretch" | "fill" => (Some(Edge::Stretch), Some(Edge::Stretch)),
        "top" => (Some(Edge::Center), Some(Edge::Start)),
        "bottom" => (Some(Edge::Center), Some(Edge::End)),
        "left" | "leading" | "start" => (Some(Edge::Start), Some(Edge::Center)),
        "right" | "trailing" | "end" => (Some(Edge::End), Some(Edge::Center)),
        "top_left" => (Some(Edge::Start), Some(Edge::Start)),
        "top_right" => (Some(Edge::End), Some(Edge::Start)),
        "bottom_left" => (Some(Edge::Start), Some(Edge::End)),
        "bottom_right" => (Some(Edge::End), Some(Edge::End)),
        _ => return Err(bad()),
    })
}

fn apply(m: &Modifier, el: &mut Element) -> Result<(), UiError> {
    let name = m.name.as_str();
    if STATES.contains(&name)
        || matches!(
            name,
            "class"
                | "look"
                | "var"
                | "tone"
                | "state_layer"
                | "tier"
                | "id"
                | "drag"
                | "drop"
                | "follow"
                | "hotkey"
                | "tip"
                | "alt"
                | "announce"
                | "passthrough"
                | "show_on"
                | "modal"
                | "repeat"
                | "hold"
                | "double"
                | "drag_limit"
                | "role"
                | crate::piece::MARK
                | crate::repeat::ROW
        )
        || BEHAVIOURS.contains(&name)
    {
        // Состояния — в [`replay`]; классы, переменные и имя — до сопоставления стилей.
        return Ok(());
    }
    if !MODIFIERS.contains(&name) {
        return Err(unknown(m.pos, "модификатор", name, MODIFIERS, "."));
    }
    let what = format!(".{name}");
    let count = |n: std::ops::RangeInclusive<usize>| {
        if n.contains(&m.args.len()) {
            Ok(())
        } else {
            Err(meaning(
                m.pos,
                format!(
                    "{what}: нужно {} значения, а здесь {}",
                    if n.start() == n.end() {
                        n.start().to_string()
                    } else {
                        format!("от {} до {}", n.start(), n.end())
                    },
                    m.args.len()
                ),
            ))
        }
    };
    let p = &mut el.placement;
    match name {
        "spacing" => {
            if !matches!(
                el.kind,
                Kind::Column | Kind::Row | Kind::Grid { .. } | Kind::Scroll
            ) {
                return Err(meaning(
                    m.pos,
                    format!("{what} бывает только у Column, Row, Grid и Scroll"),
                ));
            }
            count(1..=1)?;
            p.spacing = number(&m.args[0], &what)?;
        }
        "padding" => p.padding = sides(m)?,
        "margin" => p.margin = sides(m)?,
        "size" => {
            count(1..=2)?;
            p.width = len(&m.args[0], &what)?;
            p.height = len(m.args.get(1).unwrap_or(&m.args[0]), &what)?;
        }
        "width" => {
            count(1..=1)?;
            p.width = len(&m.args[0], &what)?;
        }
        "height" => {
            count(1..=1)?;
            p.height = len(&m.args[0], &what)?;
        }
        "grow" => {
            count(0..=1)?;
            p.grow = m.args.first().map_or(Ok(1.0), |a| number(a, &what))?;
        }
        "align" | "anchor" => {
            if m.args.is_empty() {
                return Err(meaning(
                    m.pos,
                    format!("{what}: куда ставить, например center"),
                ));
            }
            p.align = align_word(&m.args[0])?;
            for a in &m.args[1..] {
                match a.name.as_deref() {
                    Some("margin") => p.margin = [number(a, &what)?; 4],
                    _ => {
                        return Err(meaning(
                            a.pos,
                            format!("{what}: после места бывает только margin: 24"),
                        ));
                    }
                }
            }
        }
        "background" => {
            count(1..=1)?;
            let a = &m.args[0];
            el.look.image = None;
            el.look.effect = None;
            el.look.effect_args = Default::default();
            if let Value::Call(f, args) = &a.value
                && f == "shader"
            {
                let help = "shader(\"fx/sparks.slang\", speed: 2): файл с функцией effect(uv, size, time) от папки ui/ (с полки движка — \"engine:/fx/…\"), дальше настройки из его шапки по именам";
                match &args[..] {
                    [
                        Arg {
                            value: Value::Text(p),
                            name: None,
                            ..
                        },
                        rest @ ..,
                    ] if p.to_ascii_lowercase().ends_with(".slang") => {
                        el.look.effect_args = effect_args(rest)?;
                        el.look.effect = Some(crate::image::intern(p));
                        el.look.background = None;
                        el.look.gradient = None;
                    }
                    _ => return Err(meaning(a.pos, help)),
                }
            } else if let Value::Call(f, args) = &a.value
                && (f == "image" || f == "frame" || f == "shape" || f == "video")
            {
                let help = if f == "video" {
                    "video(\"videos/intro.webm\", loop: true): путь к ролику от папки ui/"
                } else if f == "image" {
                    "image(\"images/icon.png\", fit: cover): путь к картинке PNG от папки ui/; fit — как лечь в блок: stretch, cover, contain, stand"
                } else if f == "shape" {
                    "shape(\"images/shield.svg\"): путь к рисунку SVG от папки ui/"
                } else {
                    "frame(\"images/plate.png\", slice: 12): картинка и ширина края в её пикселях"
                };
                // Путь строкой или вставкой из данных (Нв.1): `image("\(story.scene.background)")`
                // — к этому месту вставки уже посчитаны (`run`), остаётся склеить.
                let joined;
                let dynamic = matches!(args.first(), Some(Arg { value: Value::Call(t, _), .. }) if t == "text");
                let (path, rest) = match &args[..] {
                    [
                        Arg {
                            value: Value::Text(p),
                            name: None,
                            ..
                        },
                        rest @ ..,
                    ] => (p, rest),
                    [
                        Arg {
                            value: Value::Call(t, parts),
                            name: None,
                            ..
                        },
                        rest @ ..,
                    ] if t == "text" && f != "video" => {
                        joined = parts
                            .iter()
                            .map(|p| crate::data::show(&p.value))
                            .collect::<String>();
                        (&joined, rest)
                    }
                    _ => return Err(meaning(a.pos, help)),
                };
                // Путь из данных, где картинки нет (пусто, игра ещё ничего не дала, не тот
                // файл), — блок без картинки, а не ошибка экрана: данные меняются по ходу.
                // Такой блок прозрачный: цвет из стиля под пустой картинкой не нужен.
                if dynamic
                    && !path.to_ascii_lowercase().ends_with(if f == "shape" {
                        ".svg"
                    } else {
                        ".png"
                    })
                {
                    el.look.image = None;
                    el.look.background = None;
                    el.look.gradient = None;
                    return Ok(());
                }
                // `fit:` — как картинка ложится в блок (Нв.1).
                let mut fit = crate::image::Fit::Stretch;
                let rest: Vec<Arg> = rest
                    .iter()
                    .filter(|r| {
                        if f != "image" || r.name.as_deref() != Some("fit") {
                            return true;
                        }
                        if let Value::Name(w) | Value::Text(w) = &r.value
                            && let Some(got) = crate::image::Fit::of_word(w)
                        {
                            fit = got;
                            return false;
                        }
                        true
                    })
                    .cloned()
                    .collect();
                let rest = &rest[..];
                let slice = match (f.as_str(), rest) {
                    ("image" | "shape", []) => 0.0,
                    ("video", [])
                    | (
                        "video",
                        [
                            Arg {
                                value: Value::Name(_),
                                ..
                            },
                        ],
                    ) if rest.iter().all(crate::image::is_loop_arg) => 0.0,
                    ("frame", [n]) if matches!(n.name.as_deref(), None | Some("slice")) => {
                        number(n, help)?.max(0.0)
                    }
                    _ => return Err(meaning(a.pos, help)),
                };
                let vector = f == "shape";
                let video = f == "video";
                let ext = if vector { ".svg" } else { ".png" };
                if video {
                    if !crate::image::is_video(path) {
                        return Err(meaning(
                            a.pos,
                            format!(
                                "{help}; ролик — файл {}",
                                crate::image::VIDEO_EXTENSIONS.join(", ")
                            ),
                        ));
                    }
                } else if !path.to_ascii_lowercase().ends_with(ext) {
                    return Err(meaning(
                        a.pos,
                        if vector {
                            format!("{help}; здесь нужен файл .svg")
                        } else {
                            format!(
                                "{help}; пока читаются только файлы .png (рисунки .svg — shape)"
                            )
                        },
                    ));
                }
                el.look.image = Some(crate::image::ImageUse {
                    id: crate::image::intern(path),
                    slice,
                    vector,
                    video,
                    fit,
                });
                el.look.background = None;
                el.look.gradient = None;
            } else if let Value::Call(f, args) = &a.value
                && f == "gradient"
            {
                let help = "gradient(#верх, #низ) или gradient(#верх, #низ, 90): угол в градусах";
                if !(2..=3).contains(&args.len()) {
                    return Err(meaning(a.pos, help));
                }
                el.look.background = Some(color(&args[0], help)?);
                let angle = args.get(2).map_or(Ok(0.0), |a| number(a, help))?;
                el.look.gradient = Some((color(&args[1], help)?, angle));
            } else {
                el.look.background = Some(color(a, &what)?);
                el.look.gradient = None;
            }
        }
        "shadow" | "glow" => {
            let help = if name == "shadow" {
                ".shadow(#000000AA, 16, x: 0, y: 6): цвет, размытие, сдвиг"
            } else {
                ".glow(#F5A54A, 12): цвет и размер свечения"
            };
            let Some(first) = m.args.first() else {
                return Err(meaning(m.pos, help));
            };
            let c = color(first, help)?;
            let mut blur = 12.0;
            let mut offset = [0.0, if name == "shadow" { 4.0 } else { 0.0 }];
            let mut at = 0;
            for a in &m.args[1..] {
                let v = number(a, help)?;
                match (a.name.as_deref(), name) {
                    (Some("blur" | "size"), _) => blur = v,
                    (Some("x"), "shadow") => offset[0] = v,
                    (Some("y"), "shadow") => offset[1] = v,
                    (None, _) => {
                        match (at, name) {
                            (0, _) => blur = v,
                            (1, "shadow") => offset[0] = v,
                            (2, "shadow") => offset[1] = v,
                            _ => return Err(meaning(a.pos, help)),
                        }
                        at += 1;
                    }
                    _ => return Err(meaning(a.pos, help)),
                }
            }
            let blur = blur.max(0.0);
            if name == "shadow" {
                el.look.shadow = Some(Shadow {
                    color: c,
                    blur,
                    offset,
                });
            } else {
                el.look.glow = Some((c, blur));
            }
        }
        "radius" => {
            count(1..=1)?;
            el.look.radius = number(&m.args[0], &what)?.max(0.0);
        }
        "border" => {
            count(1..=2)?;
            let c = color(&m.args[0], &what)?;
            let w = m.args.get(1).map_or(Ok(1.0), |a| number(a, &what))?;
            el.look.border = Some((c, w.max(0.0)));
        }
        "opacity" => {
            count(1..=1)?;
            el.look.opacity = number(&m.args[0], &what)?.clamp(0.0, 1.0);
        }
        "z" => {
            count(1..=1)?;
            el.look.z = number(&m.args[0], &what)?;
        }
        // `.transition(0.15)` — всё плавно; `.transition(background, color, 0.15)` — только
        // названное.
        "transition" => {
            let help = ".transition(0.15) или .transition(background, opacity, 0.15, ease: out_back): \
                        секунды последними, плавность — по имени";
            let mut args: Vec<&Arg> = Vec::new();
            el.look.transition_ease = Ease::OutCubic;
            for a in &m.args {
                if a.name.as_deref() == Some("ease") {
                    el.look.transition_ease = ease_arg(a)?;
                } else {
                    args.push(a);
                }
            }
            let Some((last, names)) = args.split_last() else {
                return Err(meaning(m.pos, help));
            };
            el.look.transition = number(last, help)?.max(0.0);
            el.look.transition_mask = if names.is_empty() { u16::MAX } else { 0 };
            for a in names {
                let bit = match &a.value {
                    Value::Name(n) => ANIMATED.iter().position(|p| p == n),
                    _ => None,
                };
                match bit {
                    Some(b) => el.look.transition_mask |= 1 << b,
                    None => {
                        let name = match &a.value {
                            Value::Name(n) => n.clone(),
                            other => other.kind().to_owned(),
                        };
                        return Err(unknown(a.pos, "плавное свойство", &name, ANIMATED, ""));
                    }
                }
            }
        }
        "enter" => {
            count(1..=3)?;
            let help = ".enter(fade | left | right | top | bottom | zoom, секунды, ease: out_back): \
                        как блок появляется";
            el.look.enter_ease = Ease::OutCubic;
            let mut plain = Vec::new();
            for a in &m.args {
                if a.name.as_deref() == Some("ease") {
                    el.look.enter_ease = ease_arg(a)?;
                } else {
                    plain.push(a);
                }
            }
            if plain.is_empty() || plain.len() > 2 {
                return Err(meaning(m.pos, help));
            }
            let kind = match &plain[0].value {
                Value::Name(n) => match n.as_str() {
                    "fade" => Enter::Fade,
                    "left" => Enter::Left,
                    "right" => Enter::Right,
                    "top" => Enter::Top,
                    "bottom" => Enter::Bottom,
                    "zoom" => Enter::Zoom,
                    _ => return Err(meaning(plain[0].pos, help)),
                },
                _ => return Err(meaning(plain[0].pos, help)),
            };
            let secs = plain.get(1).map_or(Ok(0.25), |a| number(a, help))?;
            el.look.enter = Some((kind, secs.max(0.01)));
        }
        "free" => {
            let help = ".free(x: 40, y: 120) или .free(40, 120): блок вне раскладки, в пикселях \
                        от левого верхнего угла родителя";
            let mut at = 0;
            let mut xy = [0.0, 0.0];
            for a in &m.args {
                let v = number(a, help)?;
                match (a.name.as_deref(), at) {
                    (Some("x"), _) => xy[0] = v,
                    (Some("y"), _) => xy[1] = v,
                    (None, 0 | 1) => {
                        xy[at] = v;
                        at += 1;
                    }
                    _ => return Err(meaning(a.pos, help)),
                }
            }
            if m.args.is_empty() {
                return Err(meaning(m.pos, help));
            }
            el.placement.free = Some(xy);
        }
        "offset" => {
            let help = ".offset(x: 0, y: -6) или .offset(0, -6): сдвиг в пикселях";
            let mut at = 0;
            let mut off = [0.0, 0.0];
            for a in &m.args {
                let v = number(a, help)?;
                match (a.name.as_deref(), at) {
                    (Some("x"), _) => off[0] = v,
                    (Some("y"), _) => off[1] = v,
                    (None, 0 | 1) => {
                        off[at] = v;
                        at += 1;
                    }
                    _ => return Err(meaning(a.pos, help)),
                }
            }
            if m.args.is_empty() {
                return Err(meaning(m.pos, help));
            }
            el.look.offset = off;
        }
        "scale" => {
            let help = ".scale(1.1): во сколько раз больше, вокруг середины блока (0.1…10)";
            match &m.args[..] {
                [a] if a.name.is_none() => {
                    el.look.scale = number(a, help)?;
                    if !(0.1..=10.0).contains(&el.look.scale) {
                        return Err(meaning(a.pos, help));
                    }
                }
                _ => return Err(meaning(m.pos, help)),
            }
        }
        "rotate" => {
            let help = ".rotate(15): поворот в градусах по часовой стрелке, вокруг середины блока";
            match &m.args[..] {
                [a] if a.name.is_none() => el.look.rotate = number(a, help)?,
                _ => return Err(meaning(m.pos, help)),
            }
        }
        "sound" => el.press_sound = Some(sound_path(m)?),
        "animation" => {
            let help = ".animation(Pulse, 1.5, repeat, delay: 0.2, ease: in_out_sine): имя анимации, \
                        секунды, по кругу ли, задержка, плавность между кадрами";
            let Some(Arg {
                value: Value::Name(name),
                name: None,
                ..
            }) = m.args.first()
            else {
                return Err(meaning(m.pos, help));
            };
            let Some(index) = el.motions.iter().position(|x| x.name == *name) else {
                return Err(meaning(m.pos, format!("нет анимации «{name}»")));
            };
            let mut secs = 1.0;
            let mut delay = 0.0;
            let mut repeat = false;
            let mut ease = Ease::OutCubic;
            for a in &m.args[1..] {
                match (a.name.as_deref(), &a.value) {
                    (Some("delay"), _) => delay = number(a, help)?.max(0.0),
                    (Some("ease"), _) => ease = ease_arg(a)?,
                    (None, Value::Name(w)) if w == "repeat" => repeat = true,
                    (None, Value::Name(w)) if w == "once" => repeat = false,
                    (None, Value::Number(_)) => secs = number(a, help)?,
                    _ => return Err(meaning(a.pos, help)),
                }
            }
            el.look.motion = Some(MotionUse {
                index: index as u8,
                secs: secs.max(0.01),
                delay,
                repeat,
                ease,
            });
        }
        "visible" => {
            count(1..=1)?;
            p.visible = truth(&m.args[0].value, m.args[0].pos)?;
        }
        "knob" => {
            if el.bind.is_none() {
                return Err(meaning(
                    m.pos,
                    format!("{what} бывает только у Slider и Toggle"),
                ));
            }
            count(1..=1)?;
            el.look.knob = Some(color(&m.args[0], &what)?);
        }
        "value" | "fill" => {
            if el.kind != Kind::Bar {
                return Err(meaning(m.pos, format!("{what} бывает только у Bar")));
            }
            count(1..=1)?;
            if name == "value" {
                el.look.value = number(&m.args[0], &what)?.clamp(0.0, 1.0);
            } else if let Value::Call(f, args) = &m.args[0].value
                && f == "gradient"
            {
                let help =
                    ".fill(gradient(#от, #до)) или .fill(gradient(#от, #до, 90)): угол в градусах";
                if !(2..=3).contains(&args.len()) {
                    return Err(meaning(m.args[0].pos, help));
                }
                el.look.fill = Some(color(&args[0], help)?);
                let angle = args.get(2).map_or(Ok(0.0), |a| number(a, help))?;
                el.look.fill_gradient = Some((color(&args[1], help)?, angle));
            } else {
                el.look.fill = Some(color(&m.args[0], &what)?);
                el.look.fill_gradient = None;
            }
        }
        "weight" => {
            count(1..=1)?;
            if matches!(el.kind, Kind::Icon(_)) {
                let help = ".weight: толщина линий значка Icon — число от 0.5 до 4 (у Lucide 2) или thin, light, regular, bold";
                el.look.weight =
                    weight_of(&m.args[0].value).ok_or_else(|| meaning(m.args[0].pos, help))?;
            } else {
                // У текста и (по наследству) у текстов внутри контейнера (СП.2).
                el.weight = text_weight(&m.args[0].value)
                    .ok_or_else(|| meaning(m.args[0].pos, TEXT_WEIGHT_HELP))?;
            }
        }
        // Строки и буквы (ТК.4): у текста и (по наследству) у текстов внутри.
        "line_height" | "letter_spacing" | "indent" | "max_lines" => {
            count(1..=1)?;
            let help = match name {
                "line_height" => {
                    ".line_height(1.4): расстояние между строками в долях размера букв"
                }
                "letter_spacing" => ".letter_spacing(2): добавка между буквами в пикселях",
                "indent" => ".indent(24): отступ первой строки абзаца в пикселях",
                _ => {
                    ".max_lines(2): не больше стольких строк, дальше многоточие; 0 — сколько выйдет"
                }
            };
            let v = number(&m.args[0], help)?;
            let lines = &mut el.text_lines;
            match name {
                "line_height" => lines.line_height = v.clamp(0.5, 4.0),
                "letter_spacing" => lines.letter_spacing = v.clamp(-20.0, 100.0),
                "indent" => lines.indent = v.clamp(0.0, 1000.0),
                _ => lines.max_lines = v.clamp(0.0, 1000.0).round() as u16,
            }
        }
        "text_case" | "line_break" => {
            count(1..=1)?;
            let word = match &m.args[0].value {
                Value::Name(n) => Some(n.as_str()),
                _ => None,
            };
            if name == "text_case" {
                el.text_lines.case = word
                    .and_then(|w| TEXT_CASES.iter().find(|(n, _)| *n == w))
                    .map(|(_, c)| *c)
                    .ok_or_else(|| {
                        meaning(
                            m.args[0].pos,
                            ".text_case: upper (ЗАГЛАВНЫЕ), lower (строчные) или none",
                        )
                    })?;
            } else {
                el.text_lines.line_break = word
                    .and_then(|w| LINE_BREAKS.iter().find(|(n, _)| *n == w))
                    .map(|(_, c)| *c)
                    .ok_or_else(|| {
                        meaning(
                            m.args[0].pos,
                            ".line_break: strict (по умолчанию, японские правила), normal, loose или anywhere (даже посреди слова)",
                        )
                    })?;
            }
        }
        // Обводка, тень и свечение букв (ТК.2): у текста и (по наследству) у текстов
        // внутри контейнера. `none` снимает то, что пришло от предка.
        "text_outline" | "text_shadow" | "text_glow" => {
            let help = match name {
                "text_outline" => {
                    ".text_outline(#000000, 2) или до трёх обводок: .text_outline(#000000, 2, #FFFFFF, 4); none — без обводки"
                }
                "text_shadow" => {
                    ".text_shadow(#000000AA, 2, 3) или .text_shadow(#000000AA, x: 2, y: 3, blur: 2): цвет, сдвиг, размытие; none — без тени"
                }
                _ => ".text_glow(#F5A54A, 4): цвет и размер свечения букв; none — без свечения",
            };
            let Some(first) = m.args.first() else {
                return Err(meaning(m.pos, help));
            };
            if matches!(&first.value, Value::Name(n) if n == "none") {
                if m.args.len() > 1 {
                    return Err(meaning(m.args[1].pos, help));
                }
                match name {
                    "text_outline" => el.text_fx.outlines = [None; MAX_OUTLINES],
                    "text_shadow" => el.text_fx.shadow = None,
                    _ => el.text_fx.glow = None,
                }
            } else if name == "text_outline" {
                if !m.args.len().is_multiple_of(2) || m.args.len() > 2 * MAX_OUTLINES {
                    return Err(meaning(m.pos, help));
                }
                let mut outlines = [None; MAX_OUTLINES];
                for (slot, pair) in outlines.iter_mut().zip(m.args.chunks(2)) {
                    *slot = Some((color(&pair[0], help)?, number(&pair[1], help)?.max(0.0)));
                }
                // Толстые под тонкими: порядок в файле не важен.
                outlines.sort_by(|a, b| {
                    let w = |o: &Option<(Color, f32)>| o.map_or(-1.0, |(_, w)| w);
                    w(b).total_cmp(&w(a))
                });
                el.text_fx.outlines = outlines;
            } else if name == "text_shadow" {
                let c = color(first, help)?;
                let mut shadow = Shadow {
                    color: c,
                    blur: 0.0,
                    offset: [2.0, 2.0],
                };
                let mut at = 0;
                for a in &m.args[1..] {
                    let v = number(a, help)?;
                    match a.name.as_deref() {
                        Some("x") => shadow.offset[0] = v,
                        Some("y") => shadow.offset[1] = v,
                        Some("blur") => shadow.blur = v.max(0.0),
                        None => {
                            match at {
                                0 => shadow.offset[0] = v,
                                1 => shadow.offset[1] = v,
                                2 => shadow.blur = v.max(0.0),
                                _ => return Err(meaning(a.pos, help)),
                            }
                            at += 1;
                        }
                        _ => return Err(meaning(a.pos, help)),
                    }
                }
                el.text_fx.shadow = Some(shadow);
            } else {
                if let Some(extra) = m.args.get(2) {
                    return Err(meaning(extra.pos, help));
                }
                let size = m.args.get(1).map_or(Ok(4.0), |a| number(a, help))?;
                el.text_fx.glow = Some((color(first, help)?, size.max(0.0)));
            }
        }
        // Вид ссылок в тексте (ТК.8), по наследству, как обводка.
        "link_color" => {
            count(1..=1)?;
            let help = ".link_color(#4FA3FF): цвет ссылок {a=…} в тексте; none — цвет букв";
            el.text_fx.link_color = match &m.args[0].value {
                Value::Name(n) if n == "none" => None,
                _ => Some(color(&m.args[0], help)?),
            };
        }
        "vertical" => {
            count(1..=1)?;
            let help = ".vertical(true): текст столбцами сверху вниз, справа налево; .vertical(400) — столбец не длиннее 400 пикселей; false — обычные строки";
            el.text_lines.vertical = match &m.args[0].value {
                Value::Name(n) if n == "true" => Some(0.0),
                Value::Name(n) if n == "false" => None,
                _ => Some(number(&m.args[0], help)?.clamp(0.0, 10000.0)),
            };
        }
        "link_line" => {
            count(1..=1)?;
            let help =
                ".link_line(false): ссылки без черты (выделяет только цвет), true — с чертой";
            el.text_fx.link_plain = match &m.args[0].value {
                Value::Name(n) if n == "false" => true,
                Value::Name(n) if n == "true" => false,
                _ => return Err(meaning(m.args[0].pos, help)),
            };
        }
        "text_align" => {
            count(1..=1)?;
            let help = ".text_align: как ставить строки — left, center, right или justify";
            el.text_align = match &m.args[0].value {
                Value::Name(n) => TEXT_ALIGNS.iter().find(|(w, _)| w == n).map(|(_, a)| *a),
                _ => None,
            }
            .ok_or_else(|| meaning(m.args[0].pos, help))?;
        }
        // У контейнера — для текстов внутри него (наследование, как в CSS).
        "font" => {
            // `.font("Pixel")` — только шрифт (Ст.6); размер — `.text_size(32)`. Старое
            // `.font(32)` разбор уже перевёл в `.text_size(32)` ([`crate::lexicon`]).
            count(1..=1)?;
            let help = ".font(\"шрифт\"): Inter или файл из ui/fonts без окончания; размер букв — .text_size(32)";
            match &m.args[0].value {
                Value::Text(t) if !t.trim().is_empty() => {
                    el.family = Some(crate::fonts::intern(t.trim()));
                }
                _ => return Err(meaning(m.args[0].pos, help)),
            }
        }
        "text_size" => {
            count(1..=1)?;
            el.font = number(&m.args[0], ".text_size(32): размер букв в пикселях")?.max(1.0);
        }
        "color" => {
            count(1..=1)?;
            if !matches!(&m.args[0].value, Value::Text(t) if t.trim().is_empty()) {
                // Пустой текст из данных (у говорящего нет своего цвета) — цвет как был.
                el.color = color(&m.args[0], &what)?;
            }
        }
        _ => unreachable!("имя проверено выше"),
    }
    Ok(())
}

/// Толщина линий значка: число от 0.5 до 4 или слово из [`WEIGHTS`].
const TEXT_WEIGHT_HELP: &str = ".weight: толщина букв — regular, medium, semibold, bold (thin, light, black) или число от 100 до 900";

/// Толщина букв из `.weight(…)` у текста: слово или число 100–900.
fn text_weight(v: &Value) -> Option<u16> {
    match v {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Value::Number(n) if (100.0..=900.0).contains(n) => Some(n.round() as u16),
        Value::Name(w) => TEXT_WEIGHTS.iter().find(|(n, _)| n == w).map(|(_, x)| *x),
        _ => None,
    }
}

fn weight_of(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) if (0.5..=4.0).contains(n) => Some(*n),
        Value::Name(w) => WEIGHTS.iter().find(|(n, _)| n == w).map(|(_, x)| *x),
        _ => None,
    }
}

/// Имя значка: `sword`, `lucide:sword`, `ph:sword`, `gi:broadsword`; буквы a–z, цифры и `-`.
fn icon_name(arg: &Arg) -> Result<String, UiError> {
    let help = "Icon: имя значка в кавычках, Icon(\"sword\"); имена — как на lucide.dev, ph:имя — Phosphor, gi:имя — game-icons.net, свои значки — файлы ui/icons/имя.svg";
    let Value::Text(t) = &arg.value else {
        return Err(meaning(arg.pos, help));
    };
    // Phosphor (И.14в2б) `ph:` и game-icons.net `gi:` — приставка остаётся в имени.
    let (set, name) = match (t.strip_prefix("ph:"), t.strip_prefix("gi:")) {
        (Some(n), _) => ("ph:", n),
        (_, Some(n)) => ("gi:", n),
        _ => ("", t.strip_prefix("lucide:").unwrap_or(t)),
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(meaning(arg.pos, help));
    }
    Ok(format!("{set}{name}"))
}

fn container_args(node: &Node, p: &mut Placement) -> Result<(), UiError> {
    for a in &node.args {
        match a.name.as_deref() {
            Some("spacing") => p.spacing = number(a, "spacing")?,
            Some("align") => {
                let Value::Name(w) = &a.value else {
                    return Err(meaning(a.pos, "align: start, center, end или stretch"));
                };
                p.cross = edge_word(w)
                    .ok_or_else(|| meaning(a.pos, "align: start, center, end или stretch"))?;
            }
            Some("justify") => {
                let Value::Name(w) = &a.value else {
                    return Err(meaning(
                        a.pos,
                        "justify: start, center, end, between, around",
                    ));
                };
                p.justify = match w.as_str() {
                    "start" | "top" | "left" => Justify::Start,
                    "center" => Justify::Center,
                    "end" | "bottom" | "right" => Justify::End,
                    "between" => Justify::Between,
                    "around" => Justify::Around,
                    _ => {
                        return Err(meaning(
                            a.pos,
                            "justify: start, center, end, between, around",
                        ));
                    }
                };
            }
            // Число столбцов сетки берёт сам блок (`Kind::Grid`).
            Some("columns" | "cell") if node.kind == "Grid" => {}
            Some(other) => {
                let known: &[&str] = if node.kind == "Grid" {
                    &["columns", "cell", "spacing", "align", "justify"]
                } else {
                    &["spacing", "align", "justify"]
                };
                return Err(unknown(
                    a.pos,
                    &format!("параметр {}", node.kind),
                    other,
                    known,
                    "",
                ));
            }
            None if a == &node.args[0] && matches!(a.value, Value::Number(_)) => {
                // `Column(16)` — короткая запись промежутка.
                p.spacing = number(a, "spacing")?;
            }
            None => {
                return Err(meaning(
                    a.pos,
                    format!(
                        "{}: значения пишутся с именем: spacing: 16, align: center",
                        node.kind
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Что блок получает от предков: переменные, текст по наследству и цепочку предков для
/// вложенных стилей.
#[derive(Clone)]
struct Ctx<'a> {
    styles: &'a StyleSet,
    /// Имена экранов файла: для `open(Имя)`.
    screens: &'a [String],
    /// Слова для `tr("ключ")` и язык, на котором их брать.
    texts: &'a Texts,
    lang: &'a str,
    vars: Vars,
    ink: Ink,
    /// Постоянные состояния предков (`.disabled()`, `.checked()`).
    states: u16,
    ancestors: Vec<Info>,
    /// Номер строки ближайшего повтора вокруг ([`Element::row`]).
    row: Option<usize>,
    /// Первая ошибка строки повтора, которую пропустили (Вт.15): сломанная строка
    /// убирается одна, остальные блоки экрана собираются.
    skipped: std::rc::Rc<std::cell::RefCell<Option<UiError>>>,
}

/// Дети блока; ребёнок из строки `for` с ошибкой пропускается, ошибка — в `skipped`.
fn children_of(nodes: &[Node], ctx: &Ctx<'_>) -> Result<Vec<Element>, UiError> {
    let n = nodes.len();
    let mut out = Vec::with_capacity(n);
    for (i, c) in nodes.iter().enumerate() {
        match element(c, ctx, i, n) {
            Ok(el) => out.push(el),
            Err(e) if c.modifiers.iter().any(|m| m.name == crate::repeat::ROW) => {
                ctx.skipped.borrow_mut().get_or_insert(e);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Классы из `.class(a, b)` у самого блока.
/// Имя элемента библиотеки, если блок — корень раскрытого элемента ([`crate::piece`]).
pub fn piece_name(modifiers: &[Modifier]) -> Option<&str> {
    let m = modifiers.iter().find(|m| m.name == crate::piece::MARK)?;
    match &m.args.first()?.value {
        Value::Name(n) => Some(n),
        _ => None,
    }
}

fn classes_of(modifiers: &[Modifier]) -> Result<Vec<String>, UiError> {
    let mut out = Vec::new();
    // `.look(outlined)` (МЭ.5, как стили одного элемента у Apple): вид элемента из темы,
    // для стилей — класс: `style Button.outlined { … }`. Вид у блока один.
    let mut looks = modifiers.iter().filter(|m| m.name == "look");
    if let Some(m) = looks.next() {
        match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(n),
                    ..
                },
            ] if !n.contains('.') && !n.chars().next().is_some_and(char::is_uppercase) => {
                out.push(n.clone());
            }
            _ => {
                return Err(meaning(
                    m.pos,
                    ".look: один вид элемента из темы, .look(filled), .look(outlined), .look(text)",
                ));
            }
        }
        if let Some(again) = looks.next() {
            return Err(meaning(again.pos, "у блока один вид: .look(…) уже есть"));
        }
    }
    for m in modifiers.iter().filter(|m| m.name == "class") {
        if m.args.is_empty() {
            return Err(meaning(
                m.pos,
                ".class: имена классов, например .class(danger)",
            ));
        }
        for a in &m.args {
            match &a.value {
                Value::Name(n)
                    if a.name.is_none()
                        && !n.contains('.')
                        && !n.chars().next().is_some_and(char::is_uppercase) =>
                {
                    out.push(n.clone());
                }
                _ => {
                    return Err(meaning(
                        a.pos,
                        ".class: имя класса с маленькой буквы без кавычек, .class(danger)",
                    ));
                }
            }
        }
    }
    Ok(out)
}

/// Модификатор и откуда он: «style Button (styles/menu.rui, строка 3)» или «у блока».
type Sourced<'m> = (&'m Modifier, String);

/// Модификаторы блока по лестнице: стили (слабые первыми), потом свои. Вместе с
/// источником для «откуда взялось». Переменные `.var` собираются в `vars`.
fn styled<'m>(
    ctx: &Ctx<'m>,
    me: &Info,
    own: &'m [Modifier],
) -> Result<(Vec<Sourced<'m>>, Vec<Sourced<'m>>), UiError> {
    let mut from_styles = Vec::new();
    for r in ctx.styles.matching(me, &ctx.ancestors) {
        for m in &r.modifiers {
            if m.name == "class" || m.name == "look" {
                return Err(meaning(
                    m.pos,
                    format!(
                        ".{} пишется у блока, а не в стиле: стиль сам выбирает блоки по классам",
                        m.name
                    ),
                ));
            }
            from_styles.push((m, r.origin.clone()));
        }
    }
    let own = own
        .iter()
        .map(|m| (m, format!("у блока (строка {})", m.pos.line)))
        .collect();
    Ok((from_styles, own))
}

/// Переменные блока: родительские и `.var(имя: значение)` из стилей и своих модификаторов
/// по лестнице. Значения считаются от переменных родителя.
fn own_vars(ctx: &Ctx<'_>, mods: &[&Sourced<'_>]) -> Result<Vars, UiError> {
    let mut set: Vec<(String, Value)> = Vec::new();
    for (m, _) in mods.iter().map(|x| (x.0, &x.1)) {
        if m.name == "tone" {
            for (n, v) in tone(m, &ctx.vars, &set)? {
                set.retain(|(k, _)| *k != n);
                set.push((n, v));
            }
            continue;
        }
        if m.name != "var" {
            continue;
        }
        if m.args.is_empty() {
            return Err(meaning(
                m.pos,
                ".var: имя и значение, .var(accent: #6BB8F5)",
            ));
        }
        for a in &m.args {
            let Some(name) = &a.name else {
                return Err(meaning(
                    a.pos,
                    ".var: имя и значение, .var(accent: #6BB8F5)",
                ));
            };
            let v = ctx.vars.resolve(&a.value, a.pos)?;
            set.retain(|(n, _)| n != name);
            set.push((name.clone(), v));
        }
    }
    Ok(ctx.vars.with(set))
}

/// Силы слоя состояния блока с поведением (МЭ.4): из переменных темы `state_hover`,
/// `state_focus`, `state_pressed`, `state_dragged`; `.state_layer(off)` в стиле или у
/// блока выключает слой (последнее слово главнее).
fn state_layer(
    from_styles: &[Sourced<'_>],
    own: &[Sourced<'_>],
    vars: &Vars,
) -> Result<Option<[f32; 4]>, UiError> {
    let mut on = true;
    for (m, _) in from_styles.iter().chain(own) {
        if m.name != "state_layer" {
            continue;
        }
        on = match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(v),
                    ..
                },
            ] if v == "on" || v == "off" => v == "on",
            _ => {
                return Err(meaning(
                    m.pos,
                    ".state_layer(off) — без подсветки наведения и нажатия, .state_layer(on) — вернуть",
                ));
            }
        };
    }
    if !on {
        return Ok(None);
    }
    let mut k = [0.0; 4];
    for (i, name) in [
        "state_hover",
        "state_focus",
        "state_pressed",
        "state_dragged",
    ]
    .iter()
    .enumerate()
    {
        k[i] = match vars.get(name) {
            Some(Value::Number(v)) => *v,
            _ => 0.0,
        };
    }
    Ok((k != [0.0; 4]).then_some(k))
}

/// Слой состояния поверх фона: цвет содержимого с силой самого сильного из включённых
/// состояний (перетаскивание, нажатие, фокус, наведение), как у Material 3.
fn lay_state(el: &mut Element, states: u16) {
    let Some([hover, focus, pressed, dragged]) = el.layer else {
        return;
    };
    if states & DISABLED != 0 || el.look.image.is_some() || el.look.effect.is_some() {
        return;
    }
    let k = [
        (DRAGGED, dragged),
        (PRESSED, pressed),
        (FOCUS, focus),
        (HOVER, hover),
    ]
    .iter()
    .filter(|(bit, _)| states & bit != 0)
    .map(|(_, k)| *k)
    .fold(0.0_f32, f32::max);
    if k <= 0.0 {
        return;
    }
    let top = Color {
        a: el.color.a * k,
        ..el.color
    };
    el.look.background = Some(match el.look.background {
        None => top,
        Some(bg) => over(top, bg),
    });
}

/// Цвет `top` поверх `bottom`. Смешивается в sRGB, как у Material и в вебе: в линейных
/// каналах 8 % белого выглядят втрое ярче задуманного.
fn over(top: Color, bottom: Color) -> Color {
    // Непрозрачный низ остаётся непрозрачным ровно, без 0.9999997.
    let a = if bottom.a >= 1.0 {
        1.0
    } else {
        top.a + bottom.a * (1.0 - top.a)
    };
    if a <= 0.0 {
        return bottom;
    }
    let (t, b) = (top.to_srgb_array(), bottom.to_srgb_array());
    let mix = |i: usize| (t[i] * top.a + b[i] * bottom.a * (1.0 - top.a)) / a;
    let lin = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Color::linear(lin(mix(0)), lin(mix(1)), lin(mix(2)), a)
}

/// `.tone(error)` (МЭ.3): внутри блока роли `primary`, `on_primary`, `primary_container`,
/// `on_primary_container` берутся у роли или своего цвета темы. Чего у своего цвета нет,
/// считается по его тоновой палитре.
fn tone(
    m: &Modifier,
    vars: &Vars,
    set: &[(String, Value)],
) -> Result<Vec<(String, Value)>, UiError> {
    let get = |n: &str| {
        set.iter()
            .rev()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
            .or_else(|| vars.get(n).cloned())
    };
    let [
        Arg {
            name: None,
            value: Value::Name(x),
            pos,
        },
    ] = &m.args[..]
    else {
        return Err(meaning(
            m.pos,
            ".tone: роль или свой цвет темы, .tone(error), .tone(secondary), .tone(success)",
        ));
    };
    let Some(Value::Color(base)) = get(x) else {
        return Err(meaning(
            *pos,
            format!(
                ".tone({x}): в теме нет цвета «{x}». Роли есть у темы с seed: primary, secondary, tertiary, error; свой цвет — строкой темы: {x} = #2E7D32"
            ),
        ));
    };
    let dark = !matches!(get("scheme"), Some(Value::Name(n)) if n == "light");
    let made = crate::colors::tone_group(base, dark);
    let names = [
        format!("on_{x}"),
        format!("{x}_container"),
        format!("on_{x}_container"),
    ];
    let mut out = vec![("primary".to_owned(), Value::Color(base))];
    for ((role, own), made) in ["on_primary", "primary_container", "on_primary_container"]
        .into_iter()
        .zip(&names)
        .zip(made)
    {
        let v = match get(own) {
            Some(v @ Value::Color(_)) => v,
            _ => Value::Color(made),
        };
        out.push((role.to_owned(), v));
    }
    Ok(out)
}

fn record(origins: &mut Vec<(String, String)>, name: &str, from: &str) {
    origins.retain(|(n, _)| n != name);
    origins.push((name.to_owned(), from.to_owned()));
}

/// Выполнено ли условие состояния `m` (`.hover`, `.nth(3)`, …) у блока `el` при
/// состояниях `states`.
fn state_on(m: &Modifier, el: &Element, states: u16, env: &Env) -> Result<bool, UiError> {
    let n = el.index + 1;
    Ok(match m.name.as_str() {
        "when" => when(m, states, env)?,
        "hover" => states & HOVER != 0,
        "pressed" => states & PRESSED != 0,
        "focus" => states & FOCUS != 0,
        "disabled" => states & DISABLED != 0,
        "checked" => states & CHECKED != 0,
        "selected" => states & SELECTED != 0,
        "dragged" => states & DRAGGED != 0,
        "open" => states & OPEN != 0,
        "held" => states & HELD != 0,
        "drop_hover" => states & DROP_HOVER != 0,
        "first" => el.index == 0,
        "last" => n == el.siblings,
        "odd" => !n.is_multiple_of(2),
        "even" => n.is_multiple_of(2),
        "nth" => match m.args.first() {
            Some(a) if m.args.len() == 1 => number(a, ".nth")? as usize == n,
            _ => {
                return Err(meaning(
                    m.pos,
                    ".nth: номер среди соседей с единицы, .nth(3) { ... }",
                ));
            }
        },
        _ => false,
    })
}

/// Меняется ли блок от мыши над ним: у него есть `.hover { … }` или `.when(hover)`, или
/// часть `.show_on(hover)`. Наведение такому блоку нужно, даже если он не нажимается.
pub(crate) fn watches_hover(el: &Element) -> bool {
    el.children.iter().any(|c| c.show_on & HOVER != 0)
        || el.script.iter().any(|s| match s {
            Step::Mod(m, _) => {
                m.name == "hover"
                    || (m.name == "when"
                        && m.args
                            .iter()
                            .any(|a| matches!(&a.value, Value::Name(n) if n == "hover")))
            }
            Step::Args(..) => false,
        })
}

/// `.show_on(hover)` или `.show_on(hover, focus)` (Ст.6б): в каких состояниях часть
/// видна. Пишется у самого блока, не в стиле.
fn show_on_of(modifiers: &[Modifier]) -> Result<u16, UiError> {
    let help = ".show_on(состояние): часть видна, только пока блок или его родитель в состоянии — hover, pressed, focus, checked, selected, held, open, dragged, drop_hover, disabled";
    let mut bits = 0;
    for m in modifiers.iter().filter(|m| m.name == "show_on") {
        if m.args.is_empty() || m.inner.is_some() {
            return Err(meaning(m.pos, help));
        }
        for a in &m.args {
            bits |= match &a.value {
                Value::Name(n) if a.name.is_none() => state_bit(n),
                _ => None,
            }
            .ok_or_else(|| meaning(a.pos, help))?;
        }
    }
    Ok(bits)
}

/// Бит состояния взаимодействия по имени: для `.when(hover, …)`.
pub(crate) fn state_bit(name: &str) -> Option<u16> {
    Some(match name {
        "hover" => HOVER,
        "pressed" => PRESSED,
        "focus" => FOCUS,
        "disabled" => DISABLED,
        "checked" => CHECKED,
        "selected" => SELECTED,
        "dragged" => DRAGGED,
        "open" => OPEN,
        "held" => HELD,
        "drop_hover" => DROP_HOVER,
        _ => return None,
    })
}

/// Окно и игра, от которых зависят условия `.when(…)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    /// Размер окна в пикселях.
    pub width: f32,
    pub height: f32,
    /// Язык игры: `ru`, `en`.
    pub lang: String,
    /// Чем игрок пользуется сейчас: `mouse`, `keyboard`, `gamepad`.
    pub input: String,
    /// Данные игры: `game.hero.hp` и другие.
    pub data: UiData,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            width: 1920.0,
            height: 1080.0,
            lang: "ru".into(),
            input: "mouse".into(),
            data: UiData::default(),
        }
    }
}

/// Условие `.when(width < 1280, lang: en)`: все части должны выполняться.
fn when(m: &Modifier, states: u16, env: &Env) -> Result<bool, UiError> {
    let bad = |pos| {
        meaning(
            pos,
            ".when: hover, checked, narrow, wide, portrait, width < 1280, aspect < 1.5, lang: en, input: gamepad, game.hero.hp < 2 — через запятую",
        )
    };
    if m.args.is_empty() {
        return Err(bad(m.pos));
    }
    let mut all = true;
    for a in &m.args {
        let ok = match (&a.name, &a.value) {
            (None, Value::Name(n)) if state_bit(n).is_some() => {
                states & state_bit(n).unwrap_or(0) != 0
            }
            // Форма окна (Ад.2): `.when(narrow) { … }`.
            (None, Value::Name(n)) if matches!(n.as_str(), "narrow" | "wide" | "portrait") => {
                let aspect = env.width / env.height.max(1.0);
                match n.as_str() {
                    "narrow" => aspect < crate::data::NARROW_ASPECT,
                    "wide" => aspect > crate::data::WIDE_ASPECT,
                    _ => aspect < 1.0,
                }
            }
            (None, v) if is_live(v) => truth(&compute(v, a.pos, &env.data)?, a.pos)?,
            (Some(k), Value::Name(v)) if k == "lang" => env.lang == *v,
            (Some(k), Value::Name(v)) if k == "input" => {
                if !matches!(v.as_str(), "mouse" | "keyboard" | "gamepad") {
                    return Err(meaning(a.pos, "input: mouse, keyboard или gamepad"));
                }
                env.input == *v
            }
            (None, Value::Op(l, op, r)) => {
                let side = match l.as_ref() {
                    Value::Name(n) if n == "width" => env.width,
                    Value::Name(n) if n == "height" => env.height,
                    Value::Name(n) if n == "aspect" => env.width / env.height.max(1.0),
                    _ => return Err(bad(a.pos)),
                };
                let Value::Number(v) = r.as_ref() else {
                    return Err(bad(a.pos));
                };
                match op {
                    '<' => side < *v,
                    '>' => side > *v,
                    '≤' => side <= *v,
                    '≥' => side >= *v,
                    _ => return Err(bad(a.pos)),
                }
            }
            _ => return Err(bad(a.pos)),
        };
        all &= ok;
    }
    Ok(all)
}

/// Применяет модификаторы с состояниями: внутренние — только если состояние включено.
fn run(
    m: &Modifier,
    from: &str,
    el: &mut Element,
    states: u16,
    env: &Env,
    origins: bool,
) -> Result<(), UiError> {
    if STATES.contains(&m.name.as_str()) {
        let Some(inner) = &m.inner else {
            if matches!(m.name.as_str(), "disabled" | "checked") {
                // Флаг блока: `.disabled()`, разобран при сборке.
                return Ok(());
            }
            return Err(meaning(
                m.pos,
                format!(
                    ".{0} — состояние: что меняется, пишется в фигурных скобках, .{0} {{ .background(#3A4150) }}",
                    m.name
                ),
            ));
        };
        if state_on(m, el, states, env)? {
            let from = format!("{from}, .{}", m.name);
            for i in inner {
                // Звук в состоянии (Вз.6) — не нажатия, а входа в состояние.
                if i.name == "sound" {
                    let path = sound_path(i)?;
                    let n = match el.sounds.iter().position(|x| *x == path) {
                        Some(n) => n,
                        None => {
                            el.sounds.push(path);
                            el.sounds.len() - 1
                        }
                    };
                    el.look.sound = u8::try_from(n).ok();
                    continue;
                }
                run(i, &from, el, states, env, origins)?;
            }
        }
        return Ok(());
    }
    // Номер строки повтора — служебный, в «откуда свойство» его не пишем.
    if m.name == crate::repeat::ROW {
        return Ok(());
    }
    // Пути у `.follow`, `.drag` и `.drop` считаются не здесь: это имя точки и значения
    // на момент броска, а не вид блока.
    if matches!(
        m.name.as_str(),
        "follow"
            | "drag"
            | "drop"
            | "hotkey"
            | "tip"
            | "alt"
            | "announce"
            | "passthrough"
            | "show_on"
            | "modal"
            | "role"
            | "tone"
            | "state_layer"
            | "look"
            | "tier"
            | crate::piece::MARK
    ) || BEHAVIOURS.contains(&m.name.as_str())
    {
        if origins {
            record(&mut el.origins, &m.name, from);
        }
        return Ok(());
    }
    // Настройки живого фона из данных (Эф.1): пути ещё нет — настройка по умолчанию,
    // а не пропуск всего фона.
    if m.name == "background"
        && let [
            Arg {
                value: Value::Call(f, args),
                pos,
                name,
            },
        ] = &m.args[..]
        && f == "shader"
        && args.iter().any(|a| is_live(&a.value))
    {
        let args = args
            .iter()
            .filter_map(|a| {
                let value = compute(&a.value, a.pos, &env.data).ok()?;
                Some(Arg { value, ..a.clone() })
            })
            .collect();
        let mut m = m.clone();
        m.args = vec![Arg {
            value: Value::Call(f.clone(), args),
            pos: *pos,
            name: name.clone(),
        }];
        apply(&m, el)?;
        if origins {
            record(&mut el.origins, &m.name, from);
        }
        return Ok(());
    }
    if m.args.iter().any(|a| is_live(&a.value)) {
        // Цвет из данных (`.color(story.say.color)`), а игра ещё ничего не дала: путь
        // без данных считается нулём, а ноль — не цвет. Экран смотрят и без игры,
        // поэтому такой модификатор пока пропускается: цвет остаётся прежним.
        if env.data.is_empty()
            && COLOR_FIRST.contains(&m.name.as_str())
            && matches!(m.args.first(), Some(Arg { value: Value::Name(n), .. }) if crate::data::is_path(n))
        {
            return Ok(());
        }
        let mut m = m.clone();
        for a in &mut m.args {
            a.value = compute(&a.value, a.pos, &env.data)?;
        }
        apply(&m, el)?;
    } else {
        apply(m, el)?;
    }
    if origins {
        record(&mut el.origins, &m.name, from);
    }
    Ok(())
}

/// Вид блока заново по его модификаторам при состояниях `states` (без детей).
fn replay(el: &mut Element, ink: Ink, states: u16, env: &Env) -> Result<(), UiError> {
    el.placement = el.initial;
    el.look = Look::default();
    el.press_sound = None;
    el.font = ink.font;
    el.color = ink.color;
    el.weight = ink.weight;
    el.text_align = ink.align;
    el.family = ink.family;
    el.text_fx = ink.fx;
    el.text_lines = ink.lines;
    el.origins.clear();
    // Ошибка одного модификатора (нет пути в данных игры) не обрывает пересчёт
    // (стабилизация UI, Ст.2): он пропускается, остальные применяются, а первая ошибка
    // возвращается в конце — экран показывает её, но живёт дальше.
    let mut first: Option<UiError> = None;
    let mut keep = |r: Result<(), UiError>| {
        if let Err(e) = r {
            first.get_or_insert(e);
        }
    };
    let script = std::mem::take(&mut el.script);
    for step in &script {
        let r = (|| {
            match step {
                Step::Mod(m, from) => run(m, from, el, states, env, true)?,
                Step::Args(args, from) => {
                    let node = Node {
                        kind: el.type_name.clone(),
                        args: args.clone(),
                        children: None,
                        modifiers: Vec::new(),
                        pos: el.pos,
                    };
                    container_args(&node, &mut el.placement)?;
                    for a in args {
                        record(
                            &mut el.origins,
                            a.name.as_deref().unwrap_or("spacing"),
                            from,
                        );
                    }
                }
            }
            Ok(())
        })();
        keep(r);
    }
    el.script = script;
    keep(keyframe_looks(el, states, env));
    lay_state(el, states);
    // `.show_on(hover)` (Ст.6б): вне своих состояний часть прозрачна (с `.transition`
    // проявляется плавно) и не ловит мышь — это смотрит рисование по `state_hidden`.
    el.state_hidden = el.show_on != 0 && states & el.show_on == 0;
    if el.state_hidden {
        el.look.opacity = 0.0;
    }
    // Значок без своего размера — размером с буквы.
    if let Kind::Icon(_) = el.kind {
        for len in [&mut el.placement.width, &mut el.placement.height] {
            if *len == Len::Auto {
                *len = Len::Px(el.font);
            }
        }
    }
    if let Kind::Text(spec) = &mut el.kind {
        spec.size = el.font;
        spec.color = el.color;
        spec.weight = el.weight;
        spec.align = el.text_align;
        spec.family = el.family;
        spec.lines = el.text_lines;
        if let Some(parts) = &spec.parts {
            spec.text = joined_lenient(parts, &env.data, &mut keep);
        }
        // Поле ввода: что по связи, а пустое — подсказка (или пробел, чтобы у строки
        // была высота).
        if let (Some(f), Some(b)) = (&mut el.field, &el.bind) {
            let value = field_value(&env.data, &b.path);
            f.hinted = value.is_empty() && !f.hint.is_empty();
            spec.text = if !value.is_empty() {
                value
            } else if f.hinted {
                f.hint.clone()
            } else {
                " ".into()
            };
        }
    }
    first.map_or(Ok(()), Err)
}

/// Кадры играющей анимации от нынешнего вида блока: каждый кадр — вид блока с
/// модификаторами кадра поверх. Без кадра на 0% или 100% там нынешний вид.
fn keyframe_looks(el: &mut Element, states: u16, env: &Env) -> Result<(), UiError> {
    el.frames.clear();
    let Some(u) = el.look.motion else {
        return Ok(());
    };
    let Some(keys) = el.motions.get(usize::from(u.index)).map(|m| m.keys.clone()) else {
        return Ok(());
    };
    let (look, color) = (el.look, el.color);
    let mut frames = Vec::with_capacity(keys.len() + 2);
    if keys.first().is_none_or(|k| k.0 > 0.0) {
        frames.push((0.0, look, color));
    }
    let result = (|| {
        for (at, mods) in &keys {
            (el.look, el.color) = (look, color);
            for m in mods {
                run(m, "", el, states, env, false)?;
            }
            frames.push((*at, el.look, el.color));
        }
        Ok(())
    })();
    (el.look, el.color) = (look, color);
    result?;
    if keys.last().is_none_or(|k| k.0 < 1.0) {
        frames.push((1.0, look, color));
    }
    el.frames = frames;
    Ok(())
}

/// Что сейчас в поле ввода по пути `path`: строка из данных (число — как число), пусто,
/// если игра ничего не дала.
pub fn field_value(data: &UiData, path: &str) -> String {
    match data.get(path) {
        Some(Value::Text(t)) => t.clone(),
        Some(Value::Number(n)) => show(&Value::Number(*n)),
        _ => String::new(),
    }
}

/// Текст из кусков, как [`joined`], но кусок с ошибкой (нет пути) — «?», а ошибка
/// уходит в `keep`: остальной текст виден (Ст.2).
fn joined_lenient(
    parts: &[Arg],
    data: &UiData,
    keep: &mut impl FnMut(Result<(), UiError>),
) -> String {
    let mut out = String::new();
    for p in parts {
        match compute(&p.value, p.pos, data) {
            Ok(v) => out.push_str(&show(&v)),
            Err(e) => {
                out.push('?');
                keep(Err(e));
            }
        }
    }
    out
}

/// Текст из кусков и значений по данным игры.
fn joined(parts: &[Arg], data: &UiData) -> Result<String, UiError> {
    let mut out = String::new();
    for p in parts {
        out.push_str(&show(&compute(&p.value, p.pos, data)?));
    }
    Ok(out)
}

/// Состояния блока при состояниях родителя `inherited`: свои флаги и то, что сейчас с ним
/// делают мышь и клавиатура. Наведение и нажатие кнопки действуют и на всё внутри неё.
fn states_of(el: &Element, inherited: u16) -> u16 {
    inherited
        | el.dynamic
        | if el.disabled { DISABLED } else { 0 }
        | if el.checked { CHECKED } else { 0 }
}

/// Вид блока и всего внутри него заново: после наведения, нажатия или смены фокуса.
/// Размер текста при этом не меняется (его в состояниях менять нельзя).
///
/// Ошибка в одном блоке не останавливает пересчёт остальных (Ст.2): дерево
/// пересчитывается целиком, возвращается первая ошибка.
pub fn restyle(el: &mut Element, ink: Ink, inherited: u16, env: &Env) -> Result<(), UiError> {
    restyle_changed(el, ink, inherited, env, Changed::ALL, &mut 0)
}

/// Пересчёт вида только там, где он может стать другим (Ст.3): у блока поменялись
/// состояния или то, что дал предок, он читает поменявшиеся данные или в прошлый раз
/// споткнулся об ошибку. Остальные блоки остаются, как были; их дети проверяются так же.
/// `count` растёт на число пересчитанных блоков.
pub fn restyle_changed(
    el: &mut Element,
    ink: Ink,
    inherited: u16,
    env: &Env,
    changed: Changed<'_>,
    count: &mut u32,
) -> Result<(), UiError> {
    let states = states_of(el, inherited);
    if el.memo.reads.is_none() {
        el.memo.reads = Some(reads_of(el));
    }
    let reads = el.memo.reads.as_deref().unwrap_or_default();
    let need = changed.all
        || el.memo.styled != Some((ink, states))
        || reads
            .iter()
            .any(|r| changed.paths.iter().any(|p| related(r, p)));
    if need {
        *count += 1;
        el.memo.failed = replay(el, ink, states, env).err();
        el.memo.styled = Some((ink, states));
    }
    let mut first = el.memo.failed.clone();
    let ink = el.ink();
    for c in &mut el.children {
        if let Err(e) = restyle_changed(c, ink, states, env, changed, count) {
            first.get_or_insert(e);
        }
    }
    // Спрятанный блок (`.visible(false)`, Вт.14) своих данных не требует: карточка
    // невыбранного заказа молчит, пока её не показали. Пересчитается, когда покажут
    // (ошибка запомнена в `memo.failed`).
    if !el.placement.visible {
        return Ok(());
    }
    first.map_or(Ok(()), Err)
}

/// Проверяет модификаторы в состояниях сразу при сборке, а не при первом наведении:
/// ошибка должна быть видна, как только сохранён файл.
fn check_states(m: &Modifier, el: &Element) -> Result<(), UiError> {
    let Some(inner) = &m.inner else {
        return Ok(());
    };
    if !STATES.contains(&m.name.as_str()) {
        return Err(meaning(
            m.pos,
            format!(
                "фигурные скобки бывают у состояний (.hover {{ }}, .pressed {{ }}, …), а .{} — не состояние",
                m.name
            ),
        ));
    }
    state_on(m, el, 0, &Env::default())?;
    let mut scratch: Option<Element> = None;
    for i in inner {
        match i.name.as_str() {
            "text_size" | "font" => {
                return Err(meaning(
                    i.pos,
                    format!(
                        ".{} в состоянии пока нельзя: текст раскладывается заранее. Цвет (.color) — можно",
                        i.name
                    ),
                ));
            }
            "text_align" | "line_height" | "letter_spacing" | "indent" | "max_lines"
            | "text_case" | "line_break" | "vertical" => {
                return Err(meaning(
                    i.pos,
                    format!(
                        ".{} в состоянии нельзя: строки раскладываются заранее",
                        i.name
                    ),
                ));
            }
            "weight" if !matches!(el.kind, Kind::Icon(_)) => {
                return Err(meaning(
                    i.pos,
                    ".weight у текста в состоянии нельзя: буквы раскладываются заранее. У значка — можно",
                ));
            }
            n if matches!(
                n,
                "var"
                    | "tone"
                    | "state_layer"
                    | "look"
                    | "tier"
                    | "class"
                    | "id"
                    | "drag"
                    | "drop"
                    | "follow"
                    | "hotkey"
                    | "tip"
                    | "alt"
                    | "announce"
                    | "passthrough"
                    | "show_on"
                    | "modal"
                    | "role"
            ) || BEHAVIOURS.contains(&n) =>
            {
                return Err(meaning(
                    i.pos,
                    format!(
                        ".{} в состоянии не бывает: он нужен ещё до наведения",
                        i.name
                    ),
                ));
            }
            _ => {}
        }
        // Пробная копия блока одна на всё состояние (копия на каждый модификатор была
        // заметной частью сборки экрана); её дети не нужны.
        let scratch = scratch.get_or_insert_with(|| {
            let mut c = el.clone();
            c.children.clear();
            c
        });
        if STATES.contains(&i.name.as_str()) {
            check_states(i, scratch)?;
        } else {
            apply(i, scratch)?;
        }
    }
    Ok(())
}

/// Номер строки повтора, который [`crate::repeat`] ставит строке (`ROW`).
fn row_of(modifiers: &[Modifier]) -> Option<usize> {
    let m = modifiers.iter().rfind(|m| m.name == crate::repeat::ROW)?;
    match m.args.first()?.value {
        Value::Number(n) if n >= 0.0 => Some(n as usize),
        _ => None,
    }
}

/// `.sound("assets/sounds/klik.ogg")` (Вз.6): путь к звуку — от папки экрана или
/// от папки проекта (её родителя), `engine:/…` — с полки движка.
fn sound_path(m: &Modifier) -> Result<String, UiError> {
    let help = ".sound(\"assets/sounds/klik.ogg\"): файл звука; у блока — при нажатии, в состоянии (.hover { .sound(…) }) — когда блок в него входит";
    match &m.args[..] {
        [
            Arg {
                name: None,
                value: Value::Text(t),
                ..
            },
        ] if !t.trim().is_empty() && m.inner.is_none() => Ok(t.trim().to_owned()),
        _ => Err(meaning(m.pos, help)),
    }
}

/// Звуки входа в состояния (Вз.6): у блоков, чей звук состояния сменился с прошлого
/// раза, — путь в `out`. В первый раз блок только запоминается.
pub fn state_sounds(el: &mut Element, out: &mut Vec<String>) {
    let now = el.look.sound;
    match el.sound_was {
        Some(was) if was != now => {
            if let Some(n) = now
                && let Some(p) = el.sounds.get(n as usize)
            {
                out.push(p.clone());
            }
        }
        _ => {}
    }
    el.sound_was = Some(now);
    for c in &mut el.children {
        state_sounds(c, out);
    }
}

/// `.hotkey(pause)` или `.hotkey("пауза")` (Вз.3): имя действия игры.
fn hotkey_of(modifiers: &[Modifier]) -> Result<Option<String>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "hotkey") {
        match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(n) | Value::Text(n),
                    ..
                },
            ] if m.inner.is_none() => out = Some(n.clone()),
            _ => {
                return Err(meaning(
                    m.pos,
                    ".hotkey: имя действия игры — .hotkey(pause), .hotkey(jump) или своё действие; клавиша действия нажимает блок",
                ));
            }
        }
    }
    Ok(out)
}

/// `.tip("…")` (Вз.3б): текст подсказки, с разметкой и (Вт.14) вставками данных.
fn tip_of(modifiers: &[Modifier], ctx: &Ctx<'_>) -> Result<Option<Vec<Arg>>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "tip") {
        match &m.args[..] {
            [a] if m.inner.is_none() && is_words(a) => {
                let parts = words(a, ctx)?;
                let empty = parts
                    .iter()
                    .all(|p| matches!(&p.value, Value::Text(t) if t.trim().is_empty()));
                out = (!empty).then_some(parts);
            }
            _ => {
                return Err(meaning(
                    m.pos,
                    ".tip: текст подсказки в кавычках — .tip(\"Сохранить игру\") или .tip(\"\\(m.name): \\(m.value)\")",
                ));
            }
        }
    }
    Ok(out)
}

/// Текст подсказки блока по данным (Вт.14); нет данных — то, что есть, без вставки.
pub fn tip_text(el: &Element, data: &UiData) -> Option<String> {
    let parts = el.tip.as_ref()?;
    let text = joined(parts, data).unwrap_or_else(|_| {
        parts
            .iter()
            .filter_map(|p| match &p.value {
                Value::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    });
    (!text.trim().is_empty()).then_some(text)
}

/// `.alt("…")` (ТК.10): слова для озвучки, со вставками данных и `tr(…)`.
fn alt_of(modifiers: &[Modifier], ctx: &Ctx<'_>) -> Result<Option<Vec<Arg>>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "alt") {
        match &m.args[..] {
            [a] if m.inner.is_none() && is_words(a) => out = Some(words(a, ctx)?),
            _ => {
                return Err(meaning(
                    m.pos,
                    ".alt: что сказать озвучке, в кавычках — .alt(\"Сохранить игру\") или .alt(\"Здоровье \\(game.hero.hp)\")",
                ));
            }
        }
    }
    Ok(out)
}

/// Что озвучка (ТК.10) скажет про блок: `.alt` с данными или слова видимых текстов
/// внутри; без разметки, `{noalt}` пропущен, `{alt}` прочитан.
pub fn spoken_of(el: &Element, data: &UiData) -> Option<String> {
    let said = match &el.alt {
        Some(parts) => joined(parts, data)
            .map(|t| reyvec_text::markup::spoken(&t))
            .unwrap_or_default(),
        None => {
            let mut all = Vec::new();
            texts_heard(el, data, &mut all);
            all.join(" ")
        }
    };
    let said = said.trim().to_owned();
    (!said.is_empty()).then_some(said)
}

fn texts_heard(el: &Element, data: &UiData, out: &mut Vec<String>) {
    if !el.placement.visible {
        return;
    }
    if let Kind::Text(spec) = &el.kind {
        let t = reyvec_text::markup::spoken(&spec.text);
        if !t.is_empty() {
            out.push(t);
        }
    }
    for c in &el.children {
        match &c.alt {
            Some(_) => out.extend(spoken_of(c, data)),
            None => texts_heard(c, data, out),
        }
    }
}

/// `.id(play)` или `.id("play")`.
fn id_of(modifiers: &[Modifier]) -> Result<Option<String>, UiError> {
    let mut id = None;
    for m in modifiers.iter().filter(|m| m.name == "id") {
        match &m.args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(n) | Value::Text(n),
                    ..
                },
            ] => id = Some(n.clone()),
            _ => return Err(meaning(m.pos, ".id: одно имя, .id(new_game)")),
        }
    }
    Ok(id)
}

/// `.follow(путь)` блока (И.9): путь к точке предмета мира в данных игры и
/// `behind: hide | dim | show` — что делать, когда предмет за стеной (И.9б).
fn follow_of(modifiers: &[Modifier]) -> Result<Option<Follow>, UiError> {
    const HELP: &str = ".follow: путь к предмету мира в данных игры, .follow(enemy) внутри for enemy in game.enemies или .follow(game.boss); за стеной: .follow(enemy, behind: dim) — hide (пропадает), dim (бледный) или show (виден)";
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "follow") {
        let (first, rest) = match m.args.split_first() {
            Some(a) if m.inner.is_none() => a,
            _ => return Err(meaning(m.pos, HELP)),
        };
        let path = match first {
            Arg {
                name: None,
                value: Value::Name(path),
                ..
            } if crate::data::is_path(path) => path.clone(),
            _ => return Err(meaning(first.pos, HELP)),
        };
        let behind = match rest {
            [] => Behind::Hide,
            [
                Arg {
                    name: Some(n),
                    value: Value::Name(w),
                    ..
                },
            ] if n == "behind" => match w.as_str() {
                "hide" => Behind::Hide,
                "dim" => Behind::Dim,
                "show" => Behind::Show,
                _ => return Err(meaning(rest[0].pos, HELP)),
            },
            [a, ..] => return Err(meaning(a.pos, HELP)),
        };
        out = Some(Follow { path, behind });
    }
    Ok(out)
}

/// `.drag(значение)` и `.drop(функция, значение)` блока (И.8в).
fn drag_drop(
    modifiers: &[Modifier],
    vars: &Vars,
) -> Result<(Option<Arg>, Option<Action>), UiError> {
    let (mut drag, mut drop) = (None, None);
    for m in modifiers {
        match m.name.as_str() {
            "drag" => {
                let args = vars.resolve_args(&m.args)?;
                let [a] = &args[..] else {
                    return Err(meaning(
                        m.pos,
                        ".drag: одно значение — что несут, .drag(item.index)",
                    ));
                };
                drag = Some(a.clone());
            }
            "drop" => {
                let args = vars.resolve_args(&m.args)?;
                let bad = || {
                    meaning(
                        m.pos,
                        ".drop: функция и значение — .drop(move_item, item.index); брошенное зовёт move_item(что несли, значение). Со скриптом экрана — .drop() и .id(…)",
                    )
                };
                // `.drop()` (ЛЭ.3): только место, куда бросают; что делать, решает скрипт
                // экрана в `ui.on_drop(id, …)`, поэтому нужен `.id`.
                if args.is_empty() {
                    if !modifiers.iter().any(|m| m.name == "id") {
                        return Err(meaning(
                            m.pos,
                            ".drop() без функции — для скрипта экрана: дай блоку .id(…), брошенное придёт в ui.on_drop(\"id\", function(what, row) … end)",
                        ));
                    }
                    drop = Some(Action {
                        name: String::new(),
                        args: Vec::new(),
                        pos: m.pos,
                    });
                } else {
                    let [f, v] = &args[..] else {
                        return Err(bad());
                    };
                    let Value::Name(name) = &f.value else {
                        return Err(bad());
                    };
                    if crate::data::is_path(name) || COMMANDS.iter().any(|(c, ..)| c == name) {
                        return Err(bad());
                    }
                    drop = Some(Action {
                        name: name.clone(),
                        args: vec![v.clone()],
                        pos: m.pos,
                    });
                }
            }
            _ => {}
        }
        if m.inner.is_some() && matches!(m.name.as_str(), "drag" | "drop") {
            return Err(meaning(m.pos, format!(".{}: без фигурных скобок", m.name)));
        }
    }
    Ok((drag, drop))
}

/// Куда можно тащить блок с `.drag` (Вз.5): только по одной оси и (или) только внутри
/// родителя. Мимо места, которое принимает, блок и так возвращается на место.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragLimit {
    /// `Some(0)` — только по горизонтали, `Some(1)` — только по вертикали.
    pub axis: Option<usize>,
    pub parent: bool,
}

/// `.drag_limit(x)`, `.drag_limit(y)`, `.drag_limit(parent)`, `.drag_limit(x, parent)`.
fn drag_limit_of(modifiers: &[Modifier]) -> Result<DragLimit, UiError> {
    let mut out = DragLimit::default();
    for m in modifiers.iter().filter(|m| m.name == "drag_limit") {
        let bad = || {
            meaning(
                m.pos,
                ".drag_limit: x, y или parent — .drag_limit(x), .drag_limit(y, parent)",
            )
        };
        if m.inner.is_some() || m.args.is_empty() {
            return Err(bad());
        }
        if !modifiers.iter().any(|d| d.name == "drag") {
            return Err(meaning(
                m.pos,
                ".drag_limit — у блока, который тащится: .drag(…)",
            ));
        }
        out = DragLimit::default();
        for a in &m.args {
            match (&a.name, &a.value) {
                (None, Value::Name(w)) if w == "x" => out.axis = Some(0),
                (None, Value::Name(w)) if w == "y" => out.axis = Some(1),
                (None, Value::Name(w)) if w == "parent" => out.parent = true,
                _ => return Err(bad()),
            }
        }
    }
    Ok(out)
}

/// Повтор зажатого блока по умолчанию (Вз.4), секунды.
pub const REPEAT_SECS: f32 = 0.1;
/// Через сколько зажатый блок с `.repeat` начинает повторять (Вз.4).
pub const REPEAT_DELAY: f32 = 0.4;
/// Сколько держать блок с `.hold()` по умолчанию (Вз.4).
pub const HOLD_PRESS_SECS: f32 = 0.8;
/// Два щелчка за это время — двойной щелчок (Вз.4).
pub const DOUBLE_SECS: f32 = 0.35;

/// `.repeat(с)` и `.hold(с)` (Вз.4): секунды от 0,02 до 10; без числа — `default`.
fn seconds_of(modifiers: &[Modifier], name: &str, default: f32) -> Result<Option<f32>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == name) {
        let bad = || {
            meaning(
                m.pos,
                format!(".{name}: секунды от 0.02 до 10 или пусто — .{name}() или .{name}(0.5)"),
            )
        };
        if m.inner.is_some() {
            return Err(bad());
        }
        out = Some(match &m.args[..] {
            [] => default,
            [
                Arg {
                    name: None,
                    value: Value::Number(n),
                    ..
                },
            ] if (0.02..=10.0).contains(n) => *n,
            _ => return Err(bad()),
        });
    }
    Ok(out)
}

/// `.double(функция, значения…)` (Вз.4): функция скрипта или команда (`open`, `back`…).
fn double_of(modifiers: &[Modifier], vars: &Vars) -> Result<Option<Action>, UiError> {
    let mut out = None;
    for m in modifiers.iter().filter(|m| m.name == "double") {
        let bad = || {
            meaning(
                m.pos,
                ".double: что делает двойной щелчок — .double(open, Map) или .double(use_item, item.index)",
            )
        };
        if m.inner.is_some() {
            return Err(bad());
        }
        let args = vars.resolve_args(&m.args)?;
        let Some((f, rest)) = args.split_first() else {
            return Err(bad());
        };
        let Value::Name(name) = &f.value else {
            return Err(bad());
        };
        if crate::data::is_path(name) {
            return Err(bad());
        }
        out = Some(Action {
            name: name.clone(),
            args: rest.to_vec(),
            pos: m.pos,
        });
    }
    Ok(out)
}

/// `.disabled()` или `.checked()` без фигурных скобок — флаг блока.
fn flag(modifiers: &[Modifier], name: &str) -> Result<bool, UiError> {
    let mut on = false;
    for m in modifiers
        .iter()
        .filter(|m| m.name == name && m.inner.is_none())
    {
        on = match &m.args[..] {
            [] => true,
            [
                Arg {
                    name: None,
                    value: Value::Name(v),
                    ..
                },
            ] if v == "true" || v == "false" => v == "true",
            _ => {
                return Err(meaning(
                    m.pos,
                    format!(
                        ".{name}() или .{name}(false); вид в этом состоянии — .{name} {{ ... }}"
                    ),
                ));
            }
        };
    }
    Ok(on)
}

/// Надпись: строка в кавычках (можно со вставками `\(…)`) или `tr("ключ", имя: значение)`.
/// Блоки короткой записи кнопки (раунд 9): `Button("Играть")` — надпись,
/// `Button("Играть", icon: "play")` — значок и надпись строкой, `Button(icon: "settings")`
/// — только значок. `None` — у кнопки свои блоки в `{ }` или пусто.
fn button_parts(node: &Node, has_kids: bool) -> Result<Option<Vec<Node>>, UiError> {
    let help = "Button: надпись в кавычках или по ключу, Button(\"Играть\"), со значком — Button(\"Играть\", icon: \"play\"), только значок — Button(icon: \"settings\"), или блоки в { }; надпись и блоки сразу не пишутся";
    let mut text = None;
    let mut icon = None;
    for a in &node.args {
        match a.name.as_deref() {
            None if text.is_none() && is_words(a) => text = Some(a),
            Some("icon") if icon.is_none() => {
                icon_name(a)?;
                icon = Some(a);
            }
            _ => return Err(meaning(a.pos, help)),
        }
    }
    if text.is_none() && icon.is_none() {
        return Ok(None);
    }
    if has_kids {
        return Err(meaning(node.pos, help));
    }
    let leaf = |kind: &str, a: &Arg| Node {
        kind: kind.into(),
        args: vec![Arg {
            name: None,
            value: a.value.clone(),
            pos: a.pos,
        }],
        children: None,
        modifiers: Vec::new(),
        pos: a.pos,
    };
    Ok(Some(match (icon, text) {
        (Some(i), Some(t)) => vec![Node {
            kind: "Row".into(),
            args: vec![
                Arg {
                    name: Some("spacing".into()),
                    value: Value::Number(BUTTON_ICON_GAP),
                    pos: i.pos,
                },
                Arg {
                    name: Some("align".into()),
                    value: Value::Name("center".into()),
                    pos: i.pos,
                },
            ],
            children: Some(vec![leaf("Icon", i), leaf("Text", t)]),
            modifiers: Vec::new(),
            pos: node.pos,
        }],
        (Some(i), None) => vec![leaf("Icon", i)],
        (None, Some(t)) => vec![leaf("Text", t)],
        (None, None) => unreachable!(),
    }))
}

/// Промежуток между значком и надписью кнопки `Button("…", icon: "…")`.
const BUTTON_ICON_GAP: f32 = 10.0;

fn is_words(a: &Arg) -> bool {
    a.name.is_none()
        && match &a.value {
            Value::Text(_) => true,
            Value::Call(f, _) => f == "tr" || f == "text",
            // `Text(item.name)` (Вт.14) — то же, что `Text("\(item.name)")`.
            Value::Name(n) => crate::data::is_path(n),
            _ => false,
        }
}

/// Надпись кусками: строки и значения. У `tr` слова берутся из файла языка, а `{имя}`
/// в них — место для значения `имя:` из скобок: `tr("hud.coins", n: 5)` и «Монеты: {n}».
/// Значения с данными игры остаются живыми и считаются при каждом пересчёте.
fn words(a: &Arg, ctx: &Ctx<'_>) -> Result<Vec<Arg>, UiError> {
    let lit = |t: String, pos: Pos| Arg {
        name: None,
        value: Value::Text(t),
        pos,
    };
    let checked = |r: &Arg| -> Result<Arg, UiError> {
        let value = ctx.vars.resolve(&r.value, r.pos)?;
        if !is_live(&value)
            && !matches!(
                value,
                Value::Number(_) | Value::Percent(_) | Value::Text(_) | Value::Name(_)
            )
        {
            return Err(meaning(
                r.pos,
                format!(
                    "в текст вставляется число или строка, а здесь {}",
                    value.kind()
                ),
            ));
        }
        Ok(Arg {
            name: None,
            value,
            pos: r.pos,
        })
    };
    let args = match &a.value {
        Value::Text(t) => return Ok(vec![lit(t.clone(), a.pos)]),
        Value::Call(f, parts) if f == "text" => {
            return parts.iter().map(checked).collect();
        }
        Value::Name(_) => return Ok(vec![checked(a)?]),
        Value::Call(_, args) => args,
        _ => unreachable!("проверено в is_words"),
    };
    let (key, rest) = match &args[..] {
        [
            Arg {
                name: None,
                value: Value::Text(k),
                pos,
            },
            rest @ ..,
        ] => ((k, *pos), rest),
        _ => {
            return Err(meaning(
                a.pos,
                "tr: сначала ключ в кавычках, потом подстановки по именам: tr(\"hud.coins\", n: 5)",
            ));
        }
    };
    let (template, (lang, file)) = ctx.texts.get_from(ctx.lang, key.0, key.1)?;
    let mut values = Vec::new();
    for r in rest {
        let Some(name) = &r.name else {
            return Err(meaning(
                r.pos,
                "tr: подстановка пишется с именем, tr(\"hud.coins\", n: 5), а в тексте — {n}",
            ));
        };
        values.push((name.as_str(), checked(r)?));
    }
    // «Монеты: {n}» → «Монеты: », n.
    let mut out = Vec::new();
    let mut rest = template.as_str();
    let mut text = String::new();
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        // Форма числа (И.10а): {n|монета|монеты|монет}.
        if let Some(close) = after.find('}')
            && let Some((name, forms)) = after[..close].split_once('|')
        {
            let forms: Vec<&str> = forms.split('|').collect();
            let want = crate::lang::plural_forms(&lang);
            if forms.len() != want {
                return Err(meaning(
                    key.1,
                    format!(
                        "{file}, текст «{}»: {{{}}} — у языка «{lang}» {want} {} числа, а здесь {}. Например: {}",
                        key.0,
                        &after[..close],
                        plural_word(want),
                        forms.len(),
                        match want {
                            3 => "{n|монета|монеты|монет}",
                            1 => "{n|枚}",
                            _ => "{n|coin|coins}",
                        }
                    ),
                ));
            }
            let Some((_, v)) = values.iter().find(|(n, _)| *n == name) else {
                return Err(meaning(
                    key.1,
                    format!(
                        "{file}, текст «{}»: для {{{}}} нужна подстановка {name}: tr(\"{}\", {name}: 5)",
                        key.0,
                        &after[..close],
                        key.0
                    ),
                ));
            };
            text.push_str(&rest[..open]);
            if !text.is_empty() {
                out.push(lit(std::mem::take(&mut text), key.1));
            }
            let form = if is_live(&v.value) {
                let mut args = vec![v.clone(), lit(lang.clone(), key.1)];
                args.extend(forms.iter().map(|f| lit((*f).to_owned(), key.1)));
                Arg {
                    name: None,
                    value: Value::Call("plural".into(), args),
                    pos: v.pos,
                }
            } else {
                let i = match &v.value {
                    Value::Number(n) => crate::lang::plural_form(&lang, f64::from(*n)),
                    _ => forms.len() - 1,
                };
                lit(forms[i].to_owned(), key.1)
            };
            out.push(form);
            rest = &after[close + 1..];
            continue;
        }
        let found = after.find('}').and_then(|close| {
            let name = &after[..close];
            values
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (close, v.clone()))
        });
        match found {
            Some((close, v)) => {
                text.push_str(&rest[..open]);
                if !text.is_empty() {
                    out.push(lit(std::mem::take(&mut text), key.1));
                }
                out.push(v);
                rest = &after[close + 1..];
            }
            None => {
                text.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    text.push_str(rest);
    if !text.is_empty() || out.is_empty() {
        out.push(lit(text, key.1));
    }
    Ok(out)
}

/// «форма», «формы» или «форм» для числа форм в ошибке.
fn plural_word(n: usize) -> &'static str {
    ["форма", "формы", "форм"][crate::lang::plural_form("ru", n as f64)]
}

/// Действие кнопки из записи `имя(значения)` в её фигурных скобках.
fn action(c: &Node, vars: &Vars, screens: &[String]) -> Result<Action, UiError> {
    if c.children.is_some() || !c.modifiers.is_empty() {
        return Err(meaning(
            c.pos,
            format!(
                "{}(): у действия нет своих скобок {{ }} и модификаторов",
                c.kind
            ),
        ));
    }
    let args = vars.resolve_args(&c.args)?;
    if let Some((_, n, help)) = COMMANDS.iter().find(|(name, ..)| *name == c.kind) {
        if args.len() != *n || args.iter().any(|a| a.name.is_some()) {
            return Err(meaning(c.pos, format!("{}: {help}", c.kind)));
        }
        if c.kind == "open" {
            // Другой файл (витрина UI): `open("kalkulyator.rui")`, `open("menu.rui#Settings")`.
            if let Value::Text(t) = &args[0].value {
                if crate::screen_file(t).is_none() {
                    return Err(meaning(
                        args[0].pos,
                        "open: в кавычках — файл экрана: open(\"kalkulyator.rui\") или \
                         open(\"menu.rui#Settings\"); экран этого файла — без кавычек",
                    ));
                }
                return Ok(Action {
                    name: c.kind.clone(),
                    args,
                    pos: c.pos,
                });
            }
            let Value::Name(to) = &args[0].value else {
                return Err(meaning(
                    args[0].pos,
                    "open: имя экрана без кавычек, open(Settings), или файл в кавычках",
                ));
            };
            if !screens.contains(to) {
                let known: Vec<&str> = screens.iter().map(String::as_str).collect();
                return Err(unknown(args[0].pos, "экран", to, &known, ""));
            }
        }
    }
    Ok(Action {
        name: c.kind.clone(),
        args,
        pos: c.pos,
    })
}

/// Связь `Slider($settings.audio.volume, from: 0, to: 1, step: 0.1)` или
/// `Toggle($settings.audio.music)`.
fn control(node: &Node, ctx: &Ctx<'_>) -> Result<Bind, UiError> {
    let toggle = node.kind == "Toggle";
    let help = if toggle {
        "Toggle: связь с данными, Toggle($settings.audio.music)"
    } else {
        "Slider: связь с данными и пределы, Slider($settings.audio.volume, from: 0, to: 1, step: 0.1)"
    };
    let args = ctx.vars.resolve_args(&node.args)?;
    let Some(Arg {
        name: None,
        value: Value::Bind(path),
        pos,
    }) = args.first()
    else {
        return Err(meaning(node.pos, help));
    };
    if !crate::data::is_path(path) {
        return Err(meaning(
            *pos,
            format!("${path}: связь — это путь в данных игры, $settings.… или $game.…"),
        ));
    }
    let (mut from, mut to, mut step) = (0.0, 1.0, 0.0);
    for a in &args[1..] {
        let slot = match (toggle, a.name.as_deref()) {
            (false, Some("from")) => &mut from,
            (false, Some("to")) => &mut to,
            (false, Some("step")) => &mut step,
            _ => return Err(meaning(a.pos, help)),
        };
        *slot = number(a, help)?;
    }
    if !toggle && (to <= from || step < 0.0) {
        return Err(meaning(
            node.pos,
            "Slider: to больше from, а шаг step не меньше нуля",
        ));
    }
    Ok(Bind {
        path: path.clone(),
        control: if toggle {
            Control::Toggle
        } else {
            Control::Slider { from, to, step }
        },
        choice: None,
    })
}

/// `TextField($settings.player.name, hint: tr("settings.name_hint"), max: 16)`: связь,
/// подсказка и предел длины.
fn text_field(node: &Node, ctx: &Ctx<'_>) -> Result<(Bind, Field), UiError> {
    let help = "TextField: связь с данными, подсказка и предел длины, TextField($settings.player.name, hint: tr(\"settings.name_hint\"), max: 16)";
    let args = ctx.vars.resolve_args(&node.args)?;
    let Some(Arg {
        name: None,
        value: Value::Bind(path),
        pos,
    }) = args.first()
    else {
        return Err(meaning(node.pos, help));
    };
    if !crate::data::is_path(path) {
        return Err(meaning(
            *pos,
            format!("${path}: связь — это путь в данных игры, $settings.… или $game.…"),
        ));
    }
    let mut f = Field {
        hint: String::new(),
        max: FIELD_MAX,
        hinted: false,
    };
    for a in &node.args[1..] {
        match a.name.as_deref() {
            Some("hint") => {
                let plain = Arg {
                    name: None,
                    ..a.clone()
                };
                if !is_words(&plain) {
                    return Err(meaning(a.pos, help));
                }
                let parts = words(&plain, ctx)?;
                if parts.iter().any(|p| is_live(&p.value)) {
                    return Err(meaning(
                        a.pos,
                        "подсказка поля — без данных игры: hint: tr(\"settings.name_hint\")",
                    ));
                }
                f.hint = joined(&parts, &UiData::default())?;
            }
            Some("max") => {
                let n = number(a, help)?;
                if !(1.0..=10_000.0).contains(&n) || n.fract() != 0.0 {
                    return Err(meaning(a.pos, "max: целое число букв от 1, max: 16"));
                }
                f.max = n as usize;
            }
            _ => return Err(meaning(a.pos, help)),
        }
    }
    Ok((
        Bind {
            path: path.clone(),
            control: Control::Field,
            choice: None,
        },
        f,
    ))
}

/// Анимации, которые упомянуты в модификаторах блока (и в его состояниях): кадры с
/// переменными блока. Проверяет, что в кадрах только то, что умеет плавно меняться.
fn motions(script: &[Step], styles: &StyleSet, vars: &Vars) -> Result<Vec<Motion>, UiError> {
    fn walk<'m>(m: &'m Modifier, out: &mut Vec<&'m Modifier>) {
        if m.name == "animation" {
            out.push(m);
        }
        for i in m.inner.iter().flatten() {
            walk(i, out);
        }
    }
    let mut uses = Vec::new();
    for step in script {
        if let Step::Mod(m, _) = step {
            walk(m, &mut uses);
        }
    }
    let mut out: Vec<Motion> = Vec::new();
    for m in uses {
        let Some(Arg {
            value: Value::Name(name),
            ..
        }) = m.args.first()
        else {
            continue;
        };
        if out.iter().any(|x| x.name == *name) {
            continue;
        }
        let Some(decl) = styles.animations.iter().find(|a| a.name == *name) else {
            let known: Vec<&str> = styles.animations.iter().map(|a| a.name.as_str()).collect();
            if known.is_empty() {
                return Err(meaning(
                    m.pos,
                    format!(
                        "нет анимации «{name}»: её пишут отдельно, animation {name} {{ 0% {{ .opacity(0) }} 100% {{ .opacity(1) }} }}"
                    ),
                ));
            }
            let UiError::Meaning { pos, message } = unknown(m.pos, "анимации", name, &known, "")
            else {
                unreachable!("unknown даёт Meaning")
            };
            return Err(meaning(
                pos,
                format!(
                    "{message} Свою пишут отдельно: animation {name} {{ 50% {{ .opacity(0) }} }}"
                ),
            ));
        };
        if out.len() >= usize::from(u8::MAX) {
            return Err(meaning(m.pos, "у одного блока слишком много анимаций"));
        }
        let mut mask = 0u16;
        let mut keys = Vec::new();
        for k in &decl.keys {
            let mut mods = Vec::new();
            for km in &k.modifiers {
                let Some(&(_, bit)) = KEYFRAMED.iter().find(|(n, _)| *n == km.name) else {
                    let names: Vec<&str> = KEYFRAMED.iter().map(|(n, _)| *n).collect();
                    return Err(meaning(
                        km.pos,
                        format!(
                            "в кадре анимации .{} не бывает: только то, что меняется плавно, {}",
                            km.name,
                            names
                                .iter()
                                .map(|n| format!(".{n}"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                };
                if km.inner.is_some() {
                    return Err(meaning(
                        km.pos,
                        "в кадре анимации нет состояний в фигурных скобках",
                    ));
                }
                mask |= 1 << bit;
                mods.push(vars.resolve_modifier(km)?);
            }
            keys.push((k.at, mods));
        }
        out.push(Motion {
            name: name.clone(),
            keys,
            mask,
        });
    }
    Ok(out)
}

fn element(node: &Node, ctx: &Ctx<'_>, index: usize, siblings: usize) -> Result<Element, UiError> {
    let kind_name = node.kind.as_str();
    if !KINDS.contains(&kind_name) {
        return Err(unknown(node.pos, "блок", kind_name, KINDS, ""));
    }
    let mut initial = Placement::default();
    let mut patched: Option<Node> = None;
    let mut layer_name = None;
    if kind_name != "Layer"
        && let Some(m) = node
            .modifiers
            .iter()
            .find(|m| m.name == "passthrough" || m.name == "modal")
    {
        return Err(meaning(
            m.pos,
            format!(
                ".{}() — у слоя: Layer(\"Окно\") {{ … }}.{}()",
                m.name, m.name
            ),
        ));
    }
    let mut bind: Option<Bind> = None;
    let mut field: Option<Field> = None;
    // В фигурных скобках блоки пишутся с большой буквы, действия кнопки — с маленькой:
    // `Button("Настройки") { open(Settings) }`.
    let (mut kids, calls) = match &node.children {
        None => (None, Vec::new()),
        Some(all) => {
            let (calls, blocks): (Vec<&Node>, Vec<&Node>) = all
                .iter()
                .partition(|n| n.kind.starts_with(|c: char| c.is_lowercase()));
            let blocks: Vec<Node> = blocks.into_iter().cloned().collect();
            let kids = (!blocks.is_empty() || calls.is_empty()).then_some(blocks);
            (kids, calls)
        }
    };
    // Поведения (МЭ.1) пишутся у самого блока, не в стилях: что блок делает, видно
    // в файле экрана.
    let acts = behaviour(&node.modifiers, &ctx.vars)?;
    if let Some(c) = calls.first()
        && kind_name != "Button"
        && kind_name != "TextField"
        && !acts.press
    {
        return Err(meaning(
            c.pos,
            format!(
                "{}(): действие пишется в скобках кнопки, Button(\"…\") {{ {}() }}, или блока с .press(); блоки — с большой буквы",
                c.kind, c.kind
            ),
        ));
    }
    // `Button("Играть")` — короткая запись `Button { Text("Играть") }`.
    let kind = match kind_name {
        "Column" | "Row" => {
            if kind_name == "Column" {
                Kind::Column
            } else {
                Kind::Row
            }
        }
        "Scroll" => Kind::Scroll,
        "Grid" => {
            let columns = node
                .args
                .iter()
                .find(|a| a.name.as_deref() == Some("columns"));
            let cell = node.args.iter().find(|a| a.name.as_deref() == Some("cell"));
            let cell = match cell {
                None => None,
                Some(c) => {
                    if let Some(a) = columns {
                        return Err(meaning(
                            a.pos,
                            "у сетки либо число столбцов (columns), либо ширина клетки (cell): \
                         Grid(cell: 300) сама решит, сколько столбцов влезет",
                        ));
                    }
                    let w = match number(c, "cell") {
                        Ok(n) if (1.0..=10000.0).contains(&n) => n.round() as u16,
                        _ => {
                            return Err(meaning(
                                c.pos,
                                "cell: самая узкая ширина клетки в пикселях, Grid(cell: 300)",
                            ));
                        }
                    };
                    Some(w)
                }
            };
            let n = match columns.map(|a| (a, number(a, "columns"))) {
                None if cell.is_some() => 0,
                Some((_, Ok(n))) if (1.0..=1000.0).contains(&n) && n.fract() == 0.0 => n as u16,
                Some((a, _)) => {
                    return Err(meaning(
                        a.pos,
                        "columns: целое число столбцов от 1, Grid(columns: 6)",
                    ));
                }
                None => {
                    return Err(meaning(
                        node.pos,
                        "у сетки пишется число столбцов или ширина клетки: \
                         Grid(columns: 6, spacing: 8) или Grid(cell: 300) { … }",
                    ));
                }
            };
            Kind::Grid { columns: n, cell }
        }
        "Button" => {
            if let Some(k) = button_parts(node, kids.is_some())? {
                kids = Some(k);
            }
            Kind::Stack
        }
        "Layer" => {
            match &node.args[..] {
                [
                    Arg {
                        name: None,
                        value: Value::Text(t),
                        ..
                    },
                ] if !t.trim().is_empty() => layer_name = Some(t.clone()),
                _ => {
                    return Err(meaning(
                        node.pos,
                        "Layer: имя слоя в кавычках, Layer(\"Интерфейс\") { … }",
                    ));
                }
            }
            if ctx.ancestors.len() > 1 {
                return Err(meaning(
                    node.pos,
                    "слой лежит прямо в экране: screen Hud { Layer(\"Интерфейс\") { … } }",
                ));
            }
            initial.width = Len::Percent(100.0);
            initial.height = Len::Percent(100.0);
            Kind::Stack
        }
        "Stack" | "Rect" => {
            if let Some(a) = node.args.first() {
                return Err(meaning(
                    a.pos,
                    format!("у {kind_name} нет значений в скобках: размер и цвет — модификаторами"),
                ));
            }
            Kind::Stack
        }
        "Spacer" => {
            initial.grow = 1.0;
            Kind::Spacer
        }
        "Icon" => {
            if kids.is_some() {
                return Err(meaning(node.pos, "у Icon не бывает вложенных блоков в { }"));
            }
            let (name, from) = match &node.args[..] {
                // Имя из данных: путь (`screen.tabs.0.icon` после раскрытия `for`).
                [a] if a.name.is_none()
                    && matches!(&a.value, Value::Name(n) if crate::data::is_path(n)) =>
                {
                    let Value::Name(n) = &a.value else {
                        unreachable!()
                    };
                    (String::new(), Some(n.clone()))
                }
                [a] if a.name.is_none() => (icon_name(a)?, None),
                _ => {
                    return Err(meaning(
                        node.pos,
                        "Icon: одно имя значка в кавычках или из данных, Icon(\"sword\") или Icon(item.icon)",
                    ));
                }
            };
            let weight = match ctx.vars.get("icon_weight") {
                Some(v) => weight_of(v).unwrap_or(0.0),
                None => 0.0,
            };
            Kind::Icon(IconSpec { name, weight, from })
        }
        "Text" => {
            let text = match &node.args[..] {
                [a] if is_words(a) => words(a, ctx)?,
                _ => {
                    return Err(meaning(
                        node.pos,
                        "Text: одна строка в кавычках или ключ текста, Text(\"Играть\") или Text(tr(\"menu.play\"))",
                    ));
                }
            };
            let live = text.iter().any(|p| is_live(&p.value));
            Kind::Text(TextSpec {
                text: joined(&text, &UiData::default())?,
                parts: live.then_some(text),
                size: ctx.ink.font,
                color: ctx.ink.color,
                weight: ctx.ink.weight,
                align: ctx.ink.align,
                family: ctx.ink.family,
                lines: ctx.ink.lines,
            })
        }
        "Bar" => {
            if kids.is_some() {
                return Err(meaning(node.pos, "у Bar не бывает вложенных блоков в { }"));
            }
            match &node.args[..] {
                [] => {}
                [a] if a.name.is_none() => {
                    // `Bar(x)` — то же, что `.value(x)` у самого блока, первым.
                    let mut mods = vec![Modifier {
                        name: "value".into(),
                        args: vec![a.clone()],
                        inner: None,
                        pos: a.pos,
                    }];
                    mods.extend(node.modifiers.iter().cloned());
                    patched = Some(Node {
                        kind: node.kind.clone(),
                        args: Vec::new(),
                        children: None,
                        modifiers: mods,
                        pos: node.pos,
                    });
                }
                _ => {
                    return Err(meaning(
                        node.pos,
                        "Bar: одно значение от 0 до 1, Bar(game.hero.hp / game.hero.hp_max)",
                    ));
                }
            }
            initial.width = Len::Px(200.0);
            initial.height = Len::Px(12.0);
            Kind::Bar
        }
        // Ползунок и переключатель — полоска, которую можно тянуть и нажимать: её
        // заполнение считается из значения по связи, как `Bar(…)`.
        "Slider" | "Toggle" => {
            if kids.is_some() {
                return Err(meaning(
                    node.pos,
                    format!("у {kind_name} не бывает вложенных блоков в {{ }}"),
                ));
            }
            let b = control(node, ctx)?;
            let path = Box::new(Value::Name(b.path.clone()));
            let value = match b.control {
                Control::Slider { from, to, .. } => Value::Op(
                    Box::new(Value::Op(path, '-', Box::new(Value::Number(from)))),
                    '/',
                    Box::new(Value::Number(to - from)),
                ),
                // TextField собирается своей веткой, выбор — поведением.
                Control::Toggle | Control::Field | Control::Choose | Control::Expand => Value::If(
                    path,
                    Box::new(Value::Number(1.0)),
                    Box::new(Value::Number(0.0)),
                ),
            };
            let mut mods = vec![Modifier {
                name: "value".into(),
                args: vec![Arg {
                    name: None,
                    value,
                    pos: node.pos,
                }],
                inner: None,
                pos: node.pos,
            }];
            mods.extend(node.modifiers.iter().cloned());
            patched = Some(Node {
                kind: node.kind.clone(),
                args: Vec::new(),
                children: None,
                modifiers: mods,
                pos: node.pos,
            });
            if b.control == Control::Toggle {
                initial.width = Len::Px(56.0);
                initial.height = Len::Px(28.0);
            } else {
                initial.width = Len::Px(320.0);
                initial.height = Len::Px(8.0);
            }
            bind = Some(b);
            Kind::Bar
        }
        // Поле ввода — текст по связи с рамкой: что в нём, пишет игрок (И.10в).
        "TextField" => {
            if kids.is_some() {
                return Err(meaning(
                    node.pos,
                    "у TextField нет вложенных блоков; в { } — что сделать по Enter: TextField($settings.player.name) { save_name() }",
                ));
            }
            let (b, f) = text_field(node, ctx)?;
            bind = Some(b);
            field = Some(f);
            initial.width = Len::Px(320.0);
            patched = Some(Node {
                kind: node.kind.clone(),
                args: Vec::new(),
                children: None,
                modifiers: node.modifiers.clone(),
                pos: node.pos,
            });
            Kind::Text(TextSpec {
                text: " ".into(),
                parts: None,
                size: ctx.ink.font,
                color: ctx.ink.color,
                weight: ctx.ink.weight,
                align: ctx.ink.align,
                family: ctx.ink.family,
                lines: ctx.ink.lines,
            })
        }
        _ => unreachable!("имя проверено выше"),
    };
    if let Some(b) = acts.bind.clone() {
        if bind.is_some() {
            return Err(meaning(
                node.pos,
                format!(
                    "у {kind_name} уже есть связь в скобках; .toggle и .choose — для блоков без неё"
                ),
            ));
        }
        bind = Some(b);
    }
    let node = patched.as_ref().unwrap_or(node);
    // Корень элемента библиотеки (Б.1) стили и дерево редактора знают по имени
    // элемента: `style Checkbox { … }`.
    let me = Info {
        kind: piece_name(&node.modifiers).unwrap_or(kind_name).to_owned(),
        classes: classes_of(&node.modifiers)?,
    };
    let mut el = Element {
        kind,
        placement: initial,
        look: Look::default(),
        font: ctx.ink.font,
        color: ctx.ink.color,
        weight: ctx.ink.weight,
        text_align: ctx.ink.align,
        family: ctx.ink.family,
        text_fx: ctx.ink.fx,
        text_lines: ctx.ink.lines,
        children: Vec::new(),
        pos: node.pos,
        type_name: me.kind.clone(),
        classes: me.classes.clone(),
        origins: Vec::new(),
        initial,
        script: Vec::new(),
        index,
        siblings,
        interactive: kind_name == "Button"
            || acts.press
            || acts.focusable
            || bind.is_some()
            || node.modifiers.iter().any(|m| {
                matches!(
                    m.name.as_str(),
                    "drag" | "drop" | "hotkey" | "repeat" | "hold" | "double"
                )
            }),
        disabled: flag(&node.modifiers, "disabled")?,
        checked: flag(&node.modifiers, "checked")?,
        id: id_of(&node.modifiers)?,
        hotkey: hotkey_of(&node.modifiers)?,
        tip: tip_of(&node.modifiers, ctx)?,
        alt: alt_of(&node.modifiers, ctx)?,
        announce: flag(&node.modifiers, "announce")?,
        heard: None,
        press_sound: None,
        sounds: Vec::new(),
        sound_was: None,
        passthrough: flag(&node.modifiers, "passthrough")?,
        show_on: show_on_of(&node.modifiers)?,
        state_hidden: false,
        modal: flag(&node.modifiers, "modal")?,
        repeat: seconds_of(&node.modifiers, "repeat", REPEAT_SECS)?,
        hold: seconds_of(&node.modifiers, "hold", HOLD_PRESS_SECS)?,
        double: double_of(&node.modifiers, &ctx.vars)?,
        drag_limit: drag_limit_of(&node.modifiers)?,
        layer_name,
        row: row_of(&node.modifiers).or(ctx.row),
        dynamic: 0,
        layer: None,
        actions: Vec::new(),
        bind,
        drag: None,
        drop: None,
        follow: None,
        field,
        anim: Anim::default(),
        motions: Vec::new(),
        frames: Vec::new(),
        memo: StyleMemo::default(),
    };
    let (from_styles, own) = styled(ctx, &me, &node.modifiers)?;
    if let Some((m, from)) = from_styles
        .iter()
        .find(|(m, _)| BEHAVIOURS.contains(&m.name.as_str()))
    {
        return Err(meaning(
            m.pos,
            format!(
                ".{} в стиле ({from}) не действует: что блок делает, пишется у самого блока или в элементе библиотеки",
                m.name
            ),
        ));
    }
    if let Some((m, _)) = from_styles
        .iter()
        .chain(own.iter())
        .find(|(m, _)| m.name == "role")
    {
        return Err(meaning(
            m.pos,
            "роль бывает только у экрана: screen Say { … }.role(say)",
        ));
    }
    if let Some((m, _)) = from_styles
        .iter()
        .chain(own.iter())
        .find(|(m, _)| m.name == "tier")
    {
        return Err(meaning(
            m.pos,
            "ярус (.tier) бывает только у экрана: screen Pause { … }.tier(menu)",
        ));
    }
    let vars = own_vars(
        ctx,
        &from_styles.iter().chain(own.iter()).collect::<Vec<_>>(),
    )?;
    if el.interactive {
        el.layer = state_layer(&from_styles, &own, &vars)?;
    }
    // Лестница: стили, потом значения в скобках у Column/Row, потом свои модификаторы.
    for (m, from) in &from_styles {
        el.script
            .push(Step::Mod(vars.resolve_modifier(m)?, from.clone()));
    }
    if matches!(
        el.kind,
        Kind::Column | Kind::Row | Kind::Grid { .. } | Kind::Scroll
    ) && !node.args.is_empty()
    {
        el.script.push(Step::Args(
            vars.resolve_args(&node.args)?,
            format!("у блока (строка {})", node.pos.line),
        ));
    }
    for (m, from) in &own {
        el.script
            .push(Step::Mod(vars.resolve_modifier(m)?, from.clone()));
    }
    el.motions = motions(&el.script, ctx.styles, &vars)?;
    for step in &el.script {
        if let Step::Mod(m, _) = step {
            check_states(m, &el)?;
        }
    }
    let states = states_of(&el, ctx.states);
    replay(&mut el, ctx.ink, states, &Env::default())?;
    el.actions = calls
        .iter()
        .map(|c| action(c, &vars, ctx.screens))
        .collect::<Result<_, _>>()?;
    (el.drag, el.drop) = drag_drop(&node.modifiers, &vars)?;
    el.follow = follow_of(&node.modifiers)?;
    // Место свободного блока задаёт `.free`, а блока над предметом — `.follow`: вместе
    // непонятно, где он (`.align` и `.anchor` у свободного блока просто не действуют —
    // их часто даёт общий стиль).
    if el.placement.free.is_some() && el.follow.is_some() {
        return Err(meaning(
            node.pos,
            "у блока сразу .free и .follow: свободный блок стоит от угла родителя, а \
             .follow ставит его над предметом мира — оставьте одно",
        ));
    }
    if let Some(children) = &kids {
        if matches!(el.kind, Kind::Text(_) | Kind::Spacer) {
            return Err(meaning(
                node.pos,
                format!("у {kind_name} не бывает вложенных блоков в {{ }}"),
            ));
        }
        let mut inner = ctx.clone();
        inner.vars = vars;
        inner.ink = el.ink();
        inner.states = states;
        inner.row = el.row;
        inner.ancestors.push(me);
        el.children = children_of(children, &inner)?;
    }
    Ok(el)
}

/// Экран из объявления: корень — `Stack` на весь экран, модификаторы экрана — у корня.
/// Корень сопоставляется со стилями по имени экрана: `style MainMenu { ... }`.
pub fn screen(
    decl: &ScreenDecl,
    styles: &StyleSet,
    vars: &Vars,
    texts: &Texts,
    lang: &str,
    screens: &[String],
    data: &UiData,
) -> Result<Screen, UiError> {
    // Повторы и условия (И.8а) раскрываются по данным игры до сборки.
    let expanded = crate::repeat::expand(&decl.children, data)?;
    // Тема с базовыми стилями (И.14г) задаёт и буквы всего экрана: переменные `font`
    // и `text`. Цвет и размер букв наследуются вниз, поэтому базовый стиль `Text` их не
    // задаёт, иначе текст в кнопке или окне не взял бы их цвет. Старые темы (только
    // переменные) экран не трогают.
    let base = styles
        .active
        .and_then(|i| styles.themes.get(i))
        .is_some_and(|t| !t.styles.is_empty());
    let font = match vars.get("font") {
        Some(Value::Number(n)) if base && *n > 0.0 => *n,
        _ => DEFAULT_FONT,
    };
    let color = match vars.get("text") {
        Some(Value::Color([r, g, b, a])) if base => {
            let mut c = Color::from_srgb8(*r, *g, *b);
            c.a = f32::from(*a) / 255.0;
            c
        }
        _ => Color::WHITE,
    };
    let root_ctx = Ctx {
        styles,
        screens,
        texts,
        lang,
        vars: vars.clone(),
        ink: Ink::base(font, color),
        states: 0,
        ancestors: Vec::new(),
        row: None,
        skipped: Default::default(),
    };
    let me = Info {
        kind: decl.name.clone(),
        classes: classes_of(&decl.modifiers)?,
    };
    let initial = Placement {
        width: Len::Percent(100.0),
        height: Len::Percent(100.0),
        ..Placement::default()
    };
    let mut root = Element {
        kind: Kind::Stack,
        placement: initial,
        look: Look::default(),
        font: root_ctx.ink.font,
        color: root_ctx.ink.color,
        weight: root_ctx.ink.weight,
        text_align: root_ctx.ink.align,
        family: root_ctx.ink.family,
        text_fx: root_ctx.ink.fx,
        text_lines: root_ctx.ink.lines,
        children: Vec::new(),
        pos: decl.pos,
        type_name: decl.name.clone(),
        classes: me.classes.clone(),
        origins: Vec::new(),
        initial,
        script: Vec::new(),
        index: 0,
        siblings: 1,
        interactive: false,
        disabled: false,
        checked: false,
        id: None,
        hotkey: None,
        layer_name: None,
        passthrough: false,
        show_on: 0,
        state_hidden: false,
        modal: false,
        repeat: None,
        hold: None,
        double: None,
        drag_limit: DragLimit::default(),
        tip: None,
        alt: None,
        announce: false,
        heard: None,
        press_sound: None,
        sounds: Vec::new(),
        sound_was: None,
        row: None,
        dynamic: 0,
        layer: None,
        actions: Vec::new(),
        bind: None,
        drag: None,
        drop: None,
        follow: None,
        field: None,
        anim: Anim::default(),
        motions: Vec::new(),
        frames: Vec::new(),
        memo: StyleMemo::default(),
    };
    let (from_styles, own) = styled(&root_ctx, &me, &decl.modifiers)?;
    let vars = own_vars(
        &root_ctx,
        &from_styles.iter().chain(own.iter()).collect::<Vec<_>>(),
    )?;
    let role = role_of(&decl.modifiers)?;
    let layer = layer_of(&decl.modifiers, role.as_deref())?;
    // Окно (МЭ.6б, как у Material): мир под ним затемнён цветом `scrim` темы на 32 %.
    // Свой `.background` у экрана сильнее.
    if layer == Layer::Dialog {
        let [r, g, b, _] = match vars.get("scrim") {
            Some(Value::Color(c)) => *c,
            _ => [0, 0, 0, 255],
        };
        root.script.push(Step::Mod(
            Modifier {
                name: "background".into(),
                args: vec![Arg {
                    name: None,
                    value: Value::Color([r, g, b, 82]),
                    pos: decl.pos,
                }],
                inner: None,
                pos: decl.pos,
            },
            "окно: затемнение под ним (scrim)".into(),
        ));
    }
    for (m, from) in from_styles.iter().chain(own.iter()) {
        if m.name == "role" || m.name == "tier" {
            continue;
        }
        if matches!(
            m.name.as_str(),
            "size" | "width" | "height" | "align" | "anchor" | "free"
        ) {
            return Err(meaning(
                m.pos,
                format!("экран всегда на весь экран: .{} у него не бывает", m.name),
            ));
        }
        root.script
            .push(Step::Mod(vars.resolve_modifier(m)?, from.clone()));
    }
    root.motions = motions(&root.script, styles, &vars)?;
    for step in &root.script {
        if let Step::Mod(m, _) = step {
            check_states(m, &root)?;
        }
    }
    let (base_font, base_color) = (root_ctx.ink.font, root_ctx.ink.color);
    replay(&mut root, root_ctx.ink, 0, &Env::default())?;
    let inner = Ctx {
        vars,
        ink: root.ink(),
        ancestors: vec![me],
        ..root_ctx
    };
    root.children = children_of(&expanded.nodes, &inner)?;
    let skipped = inner.skipped.borrow_mut().take();
    Ok(Screen {
        name: decl.name.clone(),
        kind: decl.kind,
        root,
        deps: expanded.deps,
        base_font,
        base_color,
        role,
        layer,
        skipped,
    })
}

/// Плавность по умолчанию: быстро в начале, мягко в конце (`out_cubic` общего набора
/// [`reyvec_ease`]).
pub fn ease(x: f32) -> f32 {
    Ease::OutCubic.at(x)
}

/// Аргумент `ease: out_back` (или `ease: "easeOutBack"`): кривая из общего набора движка.
fn ease_arg(a: &Arg) -> Result<Ease, UiError> {
    let name = match &a.value {
        Value::Name(n) | Value::Text(n) => n.clone(),
        other => other.kind().to_owned(),
    };
    Ease::parse(&name).ok_or_else(|| unknown(a.pos, "плавность", &name, reyvec_ease::names(), ""))
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn mix_color(a: Color, b: Color, k: f32) -> Color {
    Color::linear(
        mix(a.r, b.r, k),
        mix(a.g, b.g, k),
        mix(a.b, b.b, k),
        mix(a.a, b.a, k),
    )
}

/// Цвет, которого нет, перетекает как тот же цвет, только прозрачный.
fn mix_opt(a: Option<Color>, b: Option<Color>, k: f32) -> Option<Color> {
    match (a, b) {
        (Some(a), Some(b)) => Some(mix_color(a, b, k)),
        (Some(a), None) => Some(mix_color(a, a.with_alpha(0.0), k)),
        (None, Some(b)) => Some(mix_color(b.with_alpha(0.0), b, k)),
        (None, None) => None,
    }
}

/// Вид на доле пути `k` от `a` к `b`: свойства из `mask` (биты [`ANIMATED`]) смешаны,
/// остальные — сразу как у `b`.
fn mix_look(
    a: &Look,
    a_color: Color,
    b: &Look,
    b_color: Color,
    k: f32,
    mask: u16,
) -> (Look, Color) {
    let on = |bit: usize| mask & (1 << bit) != 0;
    let (a, b) = (*a, *b);
    let mut now = b;
    if on(0) {
        now.background = mix_opt(a.background, b.background, k);
        // Конец градиента: у простого фона — тот же цвет, что начало.
        let end = |l: &Look| l.gradient.or(l.background.map(|c| (c, 0.0)));
        now.gradient = match (a.gradient, b.gradient) {
            (None, None) => None,
            _ => match (end(&a), end(&b)) {
                (Some((ca, ga)), Some((cb, gb))) => Some((mix_color(ca, cb, k), mix(ga, gb, k))),
                (_, g) => g,
            },
        };
    }
    if on(1) {
        now.border = match (a.border, b.border) {
            (Some((ca, wa)), Some((cb, wb))) => Some((mix_color(ca, cb, k), mix(wa, wb, k))),
            (Some((c, w)), None) => Some((mix_color(c, c.with_alpha(0.0), k), w)),
            (None, Some((c, w))) => Some((mix_color(c.with_alpha(0.0), c, k), w)),
            (None, None) => None,
        };
    }
    if on(2) {
        now.opacity = mix(a.opacity, b.opacity, k);
    }
    if on(3) {
        now.fill = mix_opt(a.fill, b.fill, k);
    }
    if on(4) {
        now.value = mix(a.value, b.value, k);
    }
    if on(5) {
        now.knob = mix_opt(a.knob, b.knob, k);
    }
    if on(7) {
        now.shadow = match (a.shadow, b.shadow) {
            (Some(x), Some(y)) => Some(Shadow {
                color: mix_color(x.color, y.color, k),
                blur: mix(x.blur, y.blur, k),
                offset: [
                    mix(x.offset[0], y.offset[0], k),
                    mix(x.offset[1], y.offset[1], k),
                ],
            }),
            (Some(x), None) => Some(Shadow {
                color: mix_color(x.color, x.color.with_alpha(0.0), k),
                ..x
            }),
            (None, Some(y)) => Some(Shadow {
                color: mix_color(y.color.with_alpha(0.0), y.color, k),
                ..y
            }),
            (None, None) => None,
        };
        now.glow = match (a.glow, b.glow) {
            (Some((ca, sa)), Some((cb, sb))) => Some((mix_color(ca, cb, k), mix(sa, sb, k))),
            (Some((c, s)), None) => Some((mix_color(c, c.with_alpha(0.0), k), s)),
            (None, Some((c, s))) => Some((mix_color(c.with_alpha(0.0), c, k), s)),
            (None, None) => None,
        };
    }
    if on(8) {
        now.offset = [
            mix(a.offset[0], b.offset[0], k),
            mix(a.offset[1], b.offset[1], k),
        ];
    }
    if on(9) {
        now.rotate = mix(a.rotate, b.rotate, k);
    }
    if on(10) {
        now.scale = mix(a.scale, b.scale, k);
    }
    let color = if on(6) {
        mix_color(a_color, b_color, k)
    } else {
        b_color
    };
    (now, color)
}

impl Anim {
    /// Вид на доле пути `k` от `from` к `target`: только свойства из `mask`, остальное —
    /// сразу новое.
    fn blend(&mut self, k: f32, mask: u16) {
        (self.now, self.now_color) = mix_look(
            &self.from,
            self.from_color,
            &self.target,
            self.target_color,
            k,
            mask,
        );
    }
}

/// Вид блока `look` (что видно сейчас) с играющей анимацией поверх: свойства, которые
/// меняют её кадры, берутся из кадров.
pub fn with_motion(el: &Element, look: Look, color: Color) -> (Look, Color) {
    let Some(u) = el.look.motion else {
        return (look, color);
    };
    let f = &el.frames;
    let Some(m) = el.motions.get(usize::from(u.index)) else {
        return (look, color);
    };
    if f.len() < 2 {
        return (look, color);
    }
    let t = ((el.anim.played - u.delay) / u.secs).max(0.0);
    let t = if u.repeat { t.fract() } else { t.min(1.0) };
    let j = f[..f.len() - 1].iter().rposition(|x| x.0 <= t).unwrap_or(0);
    let (a, b) = (&f[j], &f[j + 1]);
    let k = u.ease.at((t - a.0) / (b.0 - a.0).max(1e-6));
    let (key, key_color) = mix_look(&a.1, a.2, &b.1, b.2, k, m.mask);
    mix_look(&key, key_color, &look, color, 0.0, m.mask)
}

/// После пересчёта вида: где вид поменялся и у блока есть `.transition`, начинается
/// плавный переход от того, что видно сейчас.
pub fn begin_transitions(el: &mut Element) {
    let (look, color) = (el.look, el.color);
    let a = &mut el.anim;
    if !a.ready {
        a.ready = true;
        (a.now, a.now_color, a.target, a.target_color) = (look, color, look, color);
    } else if look != a.target || color != a.target_color {
        if look.transition > 0.0 {
            (a.from, a.from_color) = (a.now, a.now_color);
            a.t = 0.0;
            a.dur = look.transition;
        } else {
            (a.now, a.now_color, a.dur) = (look, color, 0.0);
        }
        (a.target, a.target_color) = (look, color);
    }
    for c in &mut el.children {
        begin_transitions(c);
    }
}

/// Перед пересчётом вида: блоки, у которых ещё нет «что видно сейчас», запоминают свой
/// нынешний вид — тогда первое же наведение перетекает плавно.
pub fn prime(el: &mut Element) {
    if !el.anim.ready {
        let (look, color) = (el.look, el.color);
        let a = &mut el.anim;
        a.ready = true;
        (a.now, a.now_color, a.target, a.target_color) = (look, color, look, color);
    }
    for c in &mut el.children {
        prime(c);
    }
}

/// Время идёт на `dt` секунд. `true` — что-то ещё движется (кадр нужен снова).
pub fn advance(el: &mut Element, dt: f32) -> bool {
    let mut moving = false;
    let a = &mut el.anim;
    if a.dur > 0.0 && a.t < a.dur {
        a.t = (a.t + dt).min(a.dur);
        let k = el.look.transition_ease.at(a.t / a.dur);
        a.blend(k, el.look.transition_mask);
        moving |= a.t < a.dur;
    }
    if let Some((_, secs)) = el.look.enter
        && a.entered < secs
    {
        a.entered += dt;
        moving = true;
    }
    if let Some(u) = el.look.motion {
        if a.motion_on != Some(u.index) {
            a.motion_on = Some(u.index);
            a.played = 0.0;
        }
        if u.repeat || a.played < u.delay + u.secs {
            a.played += dt;
            // По кругу: время не растёт без конца, точность не теряется.
            if u.repeat && a.played > u.delay + u.secs {
                a.played -= u.secs;
            }
            moving = true;
        }
    } else {
        a.motion_on = None;
    }
    for c in &mut el.children {
        moving |= advance(c, dt);
    }
    moving
}

/// Экран уходит (И.6д): блоки с `.enter` уезжают обратно, тем же путём. `true` — ещё
/// уезжают.
pub fn retreat(el: &mut Element, dt: f32) -> bool {
    let mut moving = false;
    if let Some((_, secs)) = el.look.enter {
        let a = &mut el.anim;
        a.entered = a.entered.min(secs);
        if a.entered > 0.0 {
            a.entered = (a.entered - dt).max(0.0);
            moving = true;
        }
    }
    for c in &mut el.children {
        moving |= retreat(c, dt);
    }
    moving
}

/// Есть ли у блока или внутри него `.enter`: тогда экрану есть чем уходить.
pub fn has_enter(el: &Element) -> bool {
    el.look.enter.is_some() || el.children.iter().any(has_enter)
}

/// Экран открылся: блоки с `.enter` появляются заново.
pub fn restart_enter(el: &mut Element) {
    if el.look.enter.is_some() {
        el.anim.entered = 0.0;
    }
    // Анимации тоже играют сначала.
    el.anim.played = 0.0;
    for c in &mut el.children {
        restart_enter(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    fn first(src: &str) -> Result<Screen, UiError> {
        let doc = parse(src)?;
        let mut styles = StyleSet::default();
        styles.add_rules(&doc.styles, "экран");
        styles.themes = doc.themes.clone();
        let vars = styles.theme_vars((!styles.themes.is_empty()).then_some(0))?;
        let names: Vec<String> = doc.screens.iter().map(|s| s.name.clone()).collect();
        screen(
            &doc.screens[0],
            &styles,
            &vars,
            &Texts::default(),
            "ru",
            &names,
            &UiData::default(),
        )
    }

    #[test]
    fn modifiers_fill_placement_and_look() {
        let s = first(
            r##"screen A {
                Column(spacing: 12, align: center, justify: between) {
                    Text("Привет").font(40).color(#FF0000)
                    Spacer()
                    Rect().size(200, 50%).background(#00000080).radius(8).border(#FFFFFF, 2)
                }
                .padding(10, 20)
                .align(bottom_left, margin: 24)
                .opacity(0.5)
            }"##,
        )
        .unwrap();
        let col = &s.root.children[0];
        assert_eq!(col.kind, Kind::Column);
        assert_eq!(col.placement.spacing, 12.0);
        assert_eq!(col.placement.cross, Edge::Center);
        assert_eq!(col.placement.justify, Justify::Between);
        assert_eq!(col.placement.padding, [10.0, 20.0, 10.0, 20.0]);
        assert_eq!(col.placement.margin, [24.0; 4]);
        assert_eq!(col.placement.align, (Some(Edge::Start), Some(Edge::End)));
        assert_eq!(col.look.opacity, 0.5);
        let Kind::Text(t) = &col.children[0].kind else {
            panic!("ждали текст");
        };
        assert_eq!((t.text.as_str(), t.size), ("Привет", 40.0));
        assert!(t.color.r > 0.99 && t.color.g < 0.01);
        assert_eq!(col.children[1].placement.grow, 1.0);
        let rect = &col.children[2];
        assert_eq!(rect.placement.width, Len::Px(200.0));
        assert_eq!(rect.placement.height, Len::Percent(50.0));
        assert!((rect.look.background.unwrap().a - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(rect.look.radius, 8.0);
        assert_eq!(rect.look.border.unwrap().1, 2.0);
    }

    #[test]
    fn typos_get_a_hint() {
        let e = first("screen A { Rect().paddng(4) }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("Может, .padding?"), "{e}");
        let e = first("screen A {\n  Colum { }\n}").unwrap_err().to_string();
        assert!(
            e.contains("строка 2") && e.contains("Может, Column?"),
            "{e}"
        );
        let e = first("screen A { Rect().spacing(20) }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("только у Column, Row, Grid и Scroll"), "{e}");
        let e = first("screen A { Rect().background(theme.panel) }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("var(имя)"), "{e}");
        let e = first("screen A { Text(\"a\") { Rect() } }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("не бывает вложенных"), "{e}");
    }

    #[test]
    fn states_are_parsed_but_wait_for_step_two() {
        let s = first("screen A { Rect().background(#000000).hover { .background(#FFFFFF) } }")
            .unwrap();
        assert!(s.root.children[0].look.background.unwrap().r < 0.01);
    }
}
