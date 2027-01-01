//! `reyvec-ui`: интерфейс игры ReyVec без видеокарты (решение 0022, `docs/game-ui.md`).
//!
//! Экран пишется в файле `.rui` в виде SwiftUI:
//!
//! ```text
//! screen Demo {
//!     Column(spacing: 16, align: center) {
//!         Text("ReyVec").text_size(48)
//!         Rect().size(240, 12).background(#7FD36B).radius(6)
//!     }
//!     .padding(32)
//!     .background(#171A21E0)
//!     .radius(16)
//! }
//! ```
//!
//! Путь от файла до рисования:
//!
//! 1. [`syntax`] разбирает текст в дерево блоков с местами в файле;
//! 2. [`model`] проверяет имена и значения и строит элементы с раскладкой и оформлением;
//! 3. [`UiScreen::draw`] раскладывает элементы библиотекой `taffy` (flexbox и сетка, как
//!    в вебе) под размер окна и отдаёт список прямоугольников и букв ([`UiDraw`]);
//! 4. видеокарта (`reyvec-gpu`, проход «интерфейс») рисует список одной командой.
//!
//! Процессор раскладывает экран заново, только когда меняется размер окна или файл:
//! неподвижный экран каждый кадр ничего не пересчитывает.
//!
//! Единицы: пиксели экрана 1920×1080. На другом окне всё умножается на высоту / 1080,
//! поэтому экран выглядит одинаково на любом размере.

pub mod bake;
pub mod colors;
pub mod cost;
pub mod data;
pub mod edit;
pub mod effect;
pub mod facts;
pub mod fonts;
pub mod image;
pub mod lang;
pub mod lexicon;
pub mod model;
pub mod piece;
pub mod repeat;
pub mod scales;
pub mod schema;
pub mod style;
pub mod syntax;
#[cfg(test)]
mod tests_data_fit;
#[cfg(test)]
mod tests_input_fit;
#[cfg(test)]
mod tests_layout_fit;
#[cfg(test)]
mod tests_screen_logic;

use std::path::{Path, PathBuf};

use reyvec_text::{GlyphAtlas, TextBlock, TextLibrary};
use reyvec_vector::{Color, TextId};
use taffy::prelude::*;

pub use cost::UiCost;
pub use data::UiData;
pub use facts::{ElementFact, ScreenFacts};
pub use lang::Texts;
use model::{Edge, Element, Justify, Kind, Len};
pub use syntax::Pos;

/// Высота экрана, под которую пишутся размеры в `.rui` (основной размер по умолчанию).
pub const DESIGN_HEIGHT: f32 = 1080.0;

/// Основной размер холста по умолчанию (Ад.1): под него рисуют экраны проекта. Окно
/// любой формы показывает холст не меньше этого — лишнее место добавляется сбоку или
/// сверху и снизу, а не сжимает раскладку.
pub const DESIGN_SIZE: [f32; 2] = [1920.0, DESIGN_HEIGHT];

/// Ошибка файла `.rui`: место и что не так, по-русски.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum UiError {
    /// Текст не складывается в блоки (скобка, кавычка, знак).
    #[error("{pos}: {message}")]
    Syntax { pos: Pos, message: String },
    /// Блоки сложились, но имя или значение непонятно.
    #[error("{pos}: {message}")]
    Meaning { pos: Pos, message: String },
    /// В файле нет ни одного экрана.
    #[error("в файле нет ни одного экрана: начните с «screen Имя {{ ... }}»")]
    Empty,
    /// Ошибка в подключённом файле темы или стилей.
    #[error("{file}: {source}")]
    File {
        file: String,
        #[source]
        source: Box<UiError>,
    },
}

impl UiError {
    fn pos(&self) -> Option<Pos> {
        match self {
            UiError::Syntax { pos, .. } | UiError::Meaning { pos, .. } => Some(*pos),
            _ => None,
        }
    }
}

/// Что рисовать: прямоугольник со скруглением и обводкой или букву из атласа.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QuadKind {
    Block {
        /// Скругление углов в пикселях окна.
        radius: f32,
        /// Толщина обводки в пикселях окна (0 — без обводки).
        border: f32,
        /// Цвет обводки: линейный, прозрачность не умножена.
        border_color: [f32; 4],
        /// Градиент (И.6а): цвет на другом конце и угол в радианах (0 — сверху вниз,
        /// π/2 — слева направо); `None` — заливка одним цветом.
        gradient: Option<([f32; 4], f32)>,
    },
    /// Мягкая тень или свечение (И.6а): скруглённый прямоугольник `rect`, размытый на
    /// `blur` пикселей окна наружу и внутрь края. Рисуется шире `rect` на `blur`.
    Shadow { radius: f32, blur: f32 },
    /// Живой фон (И.6г): `effect` — номер в [`UiDraw::effects`]; рисует его своя
    /// программа видеокарты. `color` — белый с прозрачностью блока.
    ///
    /// `numbers` и `tint` (Эф.1) — настройки из шапки файла эффекта: по умолчанию, поверх
    /// названные в экране; в шейдере — `fx_numbers`, `fx_tint`.
    Effect {
        effect: u32,
        radius: f32,
        numbers: [f32; effect::MAX_NUMBERS],
        tint: [f32; 3],
    },
    /// Картинка (И.6б): `image` — номер в [`UiDraw::images`], `uv` — её часть в долях
    /// (у рамки из девяти частей — своя часть на каждый прямоугольник), `radius` —
    /// скругление углов (у частей рамки 0). `color` — множитель (белый с прозрачностью).
    Image {
        image: u32,
        uv: [f32; 4],
        radius: f32,
    },
    Glyph {
        /// Прямоугольник буквы в пикселях атласа: левый, верхний, правый, нижний.
        uv: [f32; 4],
        /// Обводка, тень, свечение (ТК.2): насколько буква толще и насколько размыт её
        /// край, в пикселях атласа (не больше [`reyvec_text::MAX_GROW`] вместе). У самой
        /// буквы оба 0. Как считать покрытие — [`reyvec_text::cover`].
        grow: f32,
        soft: f32,
        /// Наклон `{i}` (ТК.3): сдвиг вправо на пиксель высоты над строкой и где строка
        /// (y окна). Без наклона `[0, 0]`.
        skew: [f32; 2],
        /// Свой эффект шейдером `{fx=имя}` (ТК.7б): номер в [`UiDraw::effects`]; `None` —
        /// обычная буква.
        effect: Option<u32>,
        /// Номер буквы в блоке: эффекту, чтобы буквы двигались не все разом.
        index: u32,
    },
}

/// Что дать экрану до первой сборки ([`UiScreen::load_before`]).
#[derive(Default)]
pub struct Before<'a> {
    /// Слова на языках, как в [`UiScreen::set_texts`].
    pub texts: Option<Texts>,
    /// Язык, как в [`UiScreen::set_lang`].
    pub lang: Option<&'a str>,
    /// Тема по имени, как в [`UiScreen::set_theme`] (нет такой — первая).
    pub theme: Option<&'a str>,
    /// Прежний экран того же файла, который новый заменит: его готовые буквы и
    /// разложенные тексты и данные игры переходят в новый. После удачной загрузки
    /// прежний экран рисовать нельзя (его тексты ушли); при ошибке он цел.
    pub old: Option<&'a mut UiScreen>,
    /// Экран того же файла, который остаётся на виду (редактор показывает поверх него
    /// правку, пока тянут рамку): новый берёт копии его букв, картинок и фонов, сам он
    /// ничего не теряет. Копия атласа с той же отметкой — видеокарте нечего грузить.
    /// Действует, только если `old` нет.
    pub like: Option<&'a UiScreen>,
}

/// Один прямоугольник списка рисования.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiQuad {
    /// В пикселях окна, (0, 0) — левый верхний угол: левый, верхний, правый, нижний.
    pub rect: [f32; 4],
    /// Цвет заливки или буквы: линейный, прозрачность не умножена.
    pub color: [f32; 4],
    pub kind: QuadKind,
    /// Что из прямоугольника видно (И.8б): часть внутри `clip`, пиксели окна. У блоков
    /// вне прокрутки — [`NO_CLIP`].
    pub clip: [f32; 4],
    /// Поворот (И.11ж, `.rotate`): прямоугольник и `clip` — как без поворота, а на окне
    /// точка `p` встаёт в [`turn_point`]. Без поворота — [`NO_TURN`].
    pub turn: Turn,
}

/// Поворот со сдвигом в пикселях окна: `[cos, sin, x, y]`, точка `p` переходит в
/// `(cos·px − sin·py + x, sin·px + cos·py + y)` (y вниз: положительный угол — по часовой).
/// С увеличением `.scale(k)` (АН.1) первые два — `k·cos`, `k·sin`: видеокарта считает
/// так же.
pub type Turn = [f32; 4];

/// Без поворота.
pub const NO_TURN: Turn = [1.0, 0.0, 0.0, 0.0];

/// Куда поворот `t` переносит точку `p`.
pub fn turn_point(t: Turn, p: [f32; 2]) -> [f32; 2] {
    [
        t[0] * p[0] - t[1] * p[1] + t[2],
        t[1] * p[0] + t[0] * p[1] + t[3],
    ]
}

/// Откуда поворот `t` перенёс точку `p` (обратный поворот).
pub fn unturn_point(t: Turn, p: [f32; 2]) -> [f32; 2] {
    let (x, y) = (p[0] - t[2], p[1] - t[3]);
    // С увеличением (АН.1) обратное ещё делится на квадрат увеличения.
    let k2 = (t[0] * t[0] + t[1] * t[1]).max(1e-12);
    [(t[0] * x + t[1] * y) / k2, (-t[1] * x + t[0] * y) / k2]
}

/// Поворот на `degrees` по часовой стрелке вокруг точки `c`.
pub fn turn_about(degrees: f32, c: [f32; 2]) -> Turn {
    let (s, k) = degrees.to_radians().sin_cos();
    [
        k,
        s,
        c[0] - (k * c[0] - s * c[1]),
        c[1] - (s * c[0] + k * c[1]),
    ]
}

/// Поворот на `degrees` и увеличение в `scale` раз вокруг точки `c` (АН.1).
pub fn turn_scale_about(degrees: f32, scale: f32, c: [f32; 2]) -> Turn {
    let (s, k) = degrees.to_radians().sin_cos();
    let (s, k) = (s * scale, k * scale);
    [
        k,
        s,
        c[0] - (k * c[0] - s * c[1]),
        c[1] - (s * c[0] + k * c[1]),
    ]
}

/// Сначала `inner`, потом `outer`.
fn turn_then(inner: Turn, outer: Turn) -> Turn {
    let [ki, si, ..] = inner;
    let [ko, so, ..] = outer;
    let t = turn_point(outer, [inner[2], inner[3]]);
    [ko * ki - so * si, so * ki + ko * si, t[0], t[1]]
}

/// Прямоугольник, в который влезает повёрнутый `r`.
fn turned_bounds(t: Turn, r: [f32; 4]) -> [f32; 4] {
    if t == NO_TURN {
        return r;
    }
    let pts = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|p| turn_point(t, p));
    let xs = pts.map(|p| p[0]);
    let ys = pts.map(|p| p[1]);
    [
        xs.iter().copied().fold(f32::INFINITY, f32::min),
        ys.iter().copied().fold(f32::INFINITY, f32::min),
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    ]
}

/// Точка `p` внутри прямоугольника `r`, повёрнутого `t`.
fn inside_turned(t: Turn, r: [f32; 4], p: [f32; 2], closed: bool) -> bool {
    let p = if t == NO_TURN { p } else { unturn_point(t, p) };
    if closed {
        p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3]
    } else {
        p[0] >= r[0] && p[0] < r[2] && p[1] >= r[1] && p[1] < r[3]
    }
}

/// Ширина курсора поля ввода, пиксели экрана 1920×1080.
const CARET_WIDTH: f32 = 2.0;
/// Подсказка в пустом поле бледнее текста.
const FIELD_HINT: f32 = 0.45;

/// «Видно всё»: `clip` блоков вне прокрутки.
pub const NO_CLIP: [f32; 4] = [-1.0e9, -1.0e9, 1.0e9, 1.0e9];

/// Прокрутка на экране (И.8б): где она, пиксели окна, и на сколько её можно прокрутить
/// (пиксели экрана 1920×1080).
#[derive(Clone, Debug, PartialEq)]
pub struct UiScroll {
    pub path: Vec<usize>,
    pub rect: [f32; 4],
    pub max: f32,
    /// На сколько она была прокручена, когда раскладывали этот список.
    pub at: f32,
}

/// Нажимаемый блок на экране: где он и как называется.
#[derive(Clone, Debug, PartialEq)]
pub struct UiTarget {
    /// Путь в дереве: номера детей от корня экрана.
    pub path: Vec<usize>,
    /// В пикселях окна: левый, верхний, правый, нижний.
    pub rect: [f32; 4],
    /// Поворот блока (И.11ж), как у [`UiQuad::turn`].
    pub turn: Turn,
    pub disabled: bool,
    /// `.id(…)` блока или, если его нет, первая надпись внутри.
    pub name: String,
    /// Имя для логики экрана (ЛЭ.1): `.id(…)` блока; без него блок событий скрипту не шлёт.
    pub id: Option<String>,
    /// Номер строки `for`, в которой стоит блок (ЛЭ.1): скрипт узнаёт, какую строку нажали.
    pub row: Option<usize>,
    /// Действия кнопки; значения ещё не посчитаны по данным игры.
    pub actions: Vec<model::Action>,
    /// У ползунка и переключателя: связь с данными.
    pub bind: Option<model::Bind>,
    /// `.drag(…)` и `.drop(…)` блока (И.8в): что он несёт и что зовёт брошенное на него.
    pub drag: Option<syntax::Arg>,
    pub drop: Option<model::Action>,
    /// `.hotkey(действие)` (Вз.3): действие игры, клавиша которого нажимает блок.
    pub hotkey: Option<String>,
    /// `.repeat`, `.hold` и `.double` блока (Вз.4).
    pub repeat: Option<f32>,
    pub hold: Option<f32>,
    pub double: Option<model::Action>,
    /// `.drag_limit(…)` (Вз.5): куда можно тащить.
    pub drag_limit: model::DragLimit,
    /// `.sound("…")` (Вз.6): звук нажатия.
    pub sound: Option<String>,
}

/// Ползунок или переключатель поменял значение по связи (`$settings.audio.volume`):
/// экран уже записал его в свои данные, игре — применить у себя.
#[derive(Clone, Debug, PartialEq)]
pub struct UiChange {
    pub path: String,
    /// Число у ползунка, `true`/`false` (имя) у переключателя.
    pub value: syntax::Value,
}

/// Что случилось с интерфейсом от мыши или клавиатуры.
#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    /// Нажата кнопка: её `.id` (или надпись, если `.id` нет) и её действия по порядку,
    /// со значениями, посчитанными в момент нажатия. `open` и `back` экран уже сделал
    /// сам; остальное (`close`, `quit`, функции Luau) — дело игры.
    Click {
        name: String,
        actions: Vec<UiAction>,
    },
}

/// Событие для логики экрана (ЛЭ.1): что случилось с блоком, у которого есть `.id(…)`,
/// или с экраном. Игра забирает их [`UiScreen::take_events`] и отдаёт скрипту экрана
/// (`ui.on_click("buy", …)`). Одно нажатие может дать несколько событий подряд:
/// `Click` кнопки, потом `Closed` прежнего экрана и `Opened` нового, — поэтому это
/// очередь, а не ответ [`UiScreen::pointer_up`].
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenEvent {
    /// Экран `screen` показан.
    Opened { screen: String },
    /// Экран `screen` убран (до `Opened` следующего в том же кадре).
    Closed { screen: String },
    /// Нажата кнопка (или блок с `.press`).
    Click { id: String, row: Option<usize> },
    /// Ползунок, переключатель или выбор поменял значение.
    Change {
        id: String,
        row: Option<usize>,
        value: syntax::Value,
    },
    /// Мышь пришла на блок (Вз.7): `ui.on_hover`.
    Hover { id: String, row: Option<usize> },
    /// Мышь ушла с блока (Вз.7): `ui.on_leave`.
    Leave { id: String, row: Option<usize> },
    /// Блок держат нажатым дольше `HOLD_SECS` (Вз.7): `ui.on_hold`.
    Hold { id: String, row: Option<usize> },
    /// В поле ввода нажали Enter: текст поля.
    Submit {
        id: String,
        row: Option<usize>,
        text: String,
    },
    /// На блок с `.drop(…)` бросили то, что несли (`what` — значение `.drag(…)`).
    Drop {
        id: String,
        row: Option<usize>,
        what: syntax::Value,
    },
    /// Нажата клавиша (Вт.1): имя по месту на клавиатуре, а не по раскладке — `up`,
    /// `space`, `w`, `7`, `f2` ([`KEY_NAMES`]). `ui.on_key("up", …)`.
    Key { key: String },
}

/// Переход между файлами экранов (витрина UI), его делает хозяин экрана.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileGo {
    /// `open("kalkulyator.rui")` или `open("menu.rui#Settings")`: файл от папки
    /// нынешнего файла, после `#` — экран в нём.
    To(String),
    /// `back()` с первого экрана файла, открытого переходом: в прежний файл.
    Back,
}

/// Файл и экран из `open("файл.rui#Экран")`: `None` — это не файл экрана.
pub fn screen_file(target: &str) -> Option<(&str, Option<&str>)> {
    let (file, screen) = match target.split_once('#') {
        Some((f, s)) => (f, Some(s.trim()).filter(|s| !s.is_empty())),
        None => (target, None),
    };
    let file = file.trim();
    (file.len() > 4 && file.ends_with(".rui")).then_some((file, screen))
}

/// Имена клавиш для `ui.on_key` (Вт.1). Буквы и цифры — латиницей по месту на
/// клавиатуре: `w` — та же клавиша и в русской раскладке.
pub const KEY_NAMES: &[&str] = &[
    "up",
    "down",
    "left",
    "right",
    "space",
    "enter",
    "escape",
    "tab",
    "backspace",
    "delete",
    "home",
    "end",
    "page_up",
    "page_down",
    "insert",
    "shift",
    "ctrl",
    "alt",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "minus",
    "plus",
    "equals",
    "comma",
    "period",
    "slash",
];

/// Действие нажатой кнопки: `close()`, `log("…")`, `new_game(3)`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiAction {
    pub name: String,
    pub args: Vec<syntax::Value>,
    /// Где действие записано (для ошибок функций Luau).
    pub pos: Pos,
}

impl UiAction {
    /// Команда движка (`model::COMMANDS`), а не функция Luau.
    pub fn is_command(&self) -> bool {
        model::COMMANDS.iter().any(|(n, ..)| *n == self.name)
    }
}

/// Клавиши, которые понимает интерфейс.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKey {
    /// Tab, стрелки вниз и вправо: следующая кнопка.
    Next,
    /// Shift+Tab, стрелка вверх: прежняя.
    Prev,
    /// Стрелки влево и вправо: у ползунка — значение на шаг, иначе как `Prev` и `Next`.
    Left,
    Right,
    /// Enter или пробел: нажать выбранную. В поле ввода — Enter: ввод закончен.
    Activate,
    /// В поле ввода (И.10в): стереть букву перед курсором и после него, курсор в начало
    /// и в конец.
    Backspace,
    Delete,
    Home,
    End,
    /// Esc или B геймпада (МЭ.6): назад. Модальный экран уходит назад или просит закрыть
    /// себя (`close()`), поле ввода — перестаёт писать.
    Back,
}

/// Кнопки геймпада, которые понимает меню (И.12): стик или крестовина и A.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPad {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    /// B (МЭ.6): как [`UiKey::Back`].
    Back,
}

/// Ближняя кнопка от прямоугольника `from` в сторону `dir` (пиксели окна): чем дальше
/// вбок от направления, тем «дальше» она считается; дальше 45° вбок — не в ту сторону. Пустые (за краем прокрутки) — мимо.
fn nearest(order: &[&UiTarget], from: [f32; 4], dir: [f32; 2]) -> Option<Vec<usize>> {
    let mid = |r: [f32; 4]| [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
    let a = mid(from);
    order
        .iter()
        .filter(|t| t.rect[2] > t.rect[0] && t.rect[3] > t.rect[1] && t.rect != from)
        .filter_map(|t| {
            let b = mid(t.rect);
            let d = [b[0] - a[0], b[1] - a[1]];
            let along = d[0] * dir[0] + d[1] * dir[1];
            let aside = (d[0] * dir[1] - d[1] * dir[0]).abs();
            // Только в конусе 45° вокруг направления: вправо — не то, что ниже.
            (along > 1.0 && along >= aside).then(|| (along + aside * NAV_ASIDE, t.path.clone()))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, p)| p)
}

/// Насколько уход вбок хуже шага вперёд при выборе кнопки стиком.
const NAV_ASIDE: f32 = 2.5;

/// Поле ввода, в которое сейчас пишут (И.10в).
#[derive(Clone, Debug, PartialEq)]
struct Typing {
    /// Экран и путь поля в его дереве.
    screen: usize,
    path: Vec<usize>,
    /// Курсор: байт в тексте поля.
    caret: usize,
    /// Набираемое через IME (японский, китайский): ещё не текст поля, видно под
    /// курсором с чертой снизу. Курсор внутри набираемого — байт в нём.
    preedit: String,
    preedit_caret: Option<usize>,
    /// Сколько секунд курсор мигает с последнего нажатия.
    blink: f32,
}

/// Курсор мигает: столько секунд виден, столько же нет.
const CARET_BLINK: f32 = 0.53;
/// Часы эффектов по буквам идут по кругу: за минуту целое число волн, оборотов радуги
/// и дрожаний, так что круг не виден, а точность `f32` не тает.
const FX_PERIOD: f32 = 60.0;

/// Насколько видны чужие слои, пока в редакторе правят один (СЛ.4).
const LAYER_PALE: f32 = 0.35;

/// Список рисования экрана: в порядке «снизу вверх».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiDraw {
    pub quads: Vec<UiQuad>,
    /// Нажимаемые блоки в порядке файла (по нему ходит Tab).
    pub targets: Vec<UiTarget>,
    /// Где у экрана есть фон или рамка (окна, плашки): нажатие туда забирает интерфейс,
    /// а не игра или камера за ним, даже мимо кнопок.
    pub solid: Vec<[f32; 4]>,
    /// Непрозрачное в слоях (СЛ.1): прямоугольник и номер слоя среди детей экрана.
    /// Кнопку слоя ниже под ним мышь не нажимает.
    pub covers: Vec<([f32; 4], usize)>,
    /// Верхний видимый слой-окно (СЛ.5, номер среди детей экрана): кнопки до него не
    /// нажимаются ни мышью, ни клавишами.
    pub modal_layer: Option<usize>,
    /// Размер окна, под который разложен экран.
    pub viewport: [f32; 2],
    /// Все видимые блоки с путями в дереве, родитель раньше детей (И.5: редактор выбирает
    /// блок щелчком и обводит выбранный).
    pub blocks: Vec<UiBlock>,
    /// Картинки, на которые ссылаются [`QuadKind::Image`] (И.6б).
    pub images: Vec<std::sync::Arc<image::UiImage>>,
    /// Живые фоны, на которые ссылаются [`QuadKind::Effect`] (И.6г).
    pub effects: Vec<std::sync::Arc<image::UiEffect>>,
    /// Прокрутки, внешние раньше вложенных (И.8б).
    pub scrolls: Vec<UiScroll>,
    /// Блоки над предметами мира (И.9), как они разложены: в [`UiScreen::draw`] они уже
    /// стоят над своими точками.
    pub follows: Vec<UiFollow>,
    /// Поля ввода (И.10в): где начало их текста, чтобы щелчок ставил курсор к букве.
    pub fields: Vec<UiFieldAt>,
    /// Курсор поля, в которое пишут, пиксели окна: туда игра ставит окно подсказок IME.
    pub caret: Option<[f32; 4]>,
}

/// Поле ввода на экране: путь, левый край текста (с учётом сдвига длинного текста) и
/// масштаб, пиксели окна.
#[derive(Clone, Debug, PartialEq)]
pub struct UiFieldAt {
    pub path: Vec<usize>,
    pub left: f32,
    pub scale: f32,
    pub text: TextId,
}

/// Блок над предметом мира (`.follow`, И.9): какие прямоугольники, кнопки, блоки и окна
/// списка его, и где середина его нижнего края в раскладке (пиксели окна).
#[derive(Clone, Debug, PartialEq)]
pub struct UiFollow {
    pub path: String,
    pub quads: std::ops::Range<usize>,
    pub targets: std::ops::Range<usize>,
    pub blocks: std::ops::Range<usize>,
    pub solid: std::ops::Range<usize>,
    pub anchor: [f32; 2],
    /// Что делать, когда предмет за стеной (И.9б).
    pub behind: model::Behind,
}

/// Кнопка или надпись экрана ([`UiScreen::labels`]).
#[derive(Clone, Debug, PartialEq)]
pub struct UiLabel {
    pub button: bool,
    pub text: String,
    /// Слева, сверху, справа, снизу: пиксели раскладки.
    pub rect: [f32; 4],
    /// Надпись вылезает за свою кнопку.
    pub sticks_out: bool,
}

/// Видимый блок экрана: путь в дереве и где он, пиксели окна.
#[derive(Clone, Debug, PartialEq)]
pub struct UiBlock {
    pub path: Vec<usize>,
    pub rect: [f32; 4],
    /// Поворот блока (И.11ж), как у [`UiQuad::turn`].
    pub turn: Turn,
    /// Непрозрачность вместе с родителями: 0 — место занято, но на глаз пусто.
    pub opacity: f32,
}

/// Блок, который тащат мышью (И.8в).
#[derive(Clone, Debug, PartialEq)]
struct Carry {
    path: Vec<usize>,
    start: [f32; 2],
    moving: bool,
}

/// На сколько пикселей окна мышь должна уйти с зажатой кнопкой, чтобы щелчок стал
/// перетаскиванием.
const CARRY_START: f32 = 6.0;

/// Экран из файла `.rui`, готовый к рисованию.
pub struct UiScreen {
    decls: Vec<syntax::ScreenDecl>,
    /// Старые слова языка в файле экрана и подключённых файлах (Ст.6).
    old_words: Vec<lexicon::OldWord>,
    /// Элементы библиотеки, которые видит файл (Б.1): системные, свои, файла.
    pieces: piece::Pieces,
    styles: style::StyleSet,
    /// Имена файлов по номерам [`Pos::file`]: 0 — сам экран.
    names: Vec<String>,
    /// Пути прочитанных файлов (для слежки за правкой); пусто, если файл дан текстом.
    files: Vec<PathBuf>,
    theme: Option<usize>,
    /// Слова для `tr("ключ")`; язык — в `env.lang`.
    texts: Texts,
    screens: Vec<model::Screen>,
    current: usize,
    text: TextLibrary,
    /// Запасные шрифты (И.10б): из них берутся буквы, которых нет в шрифте текста.
    /// Библиотека текста новая при каждой сборке, шрифты добавляются в неё заново.
    fallback_fonts: Vec<std::sync::Arc<Vec<u8>>>,
    /// Свои шрифты игры из `ui/fonts` (ТК.1): `.text_size(32).font("Pixel")`.
    project_fonts: Vec<std::sync::Arc<fonts::ProjectFont>>,
    /// Названия клавиш действий для `{key=…}` в текстах (ТК.5), их даёт игра.
    key_names: std::sync::Arc<std::collections::BTreeMap<String, String>>,
    /// Перенесённые тексты (И.10б): ширина переноса и ширина текста в одну строку,
    /// пиксели экрана 1920×1080.
    wraps: std::collections::HashMap<TextId, (f32, f32)>,
    /// Блоки текста элементов `Text` в порядке обхода дерева.
    text_ids: Vec<TextId>,
    draw: UiDraw,
    /// Разложен ли экран под `draw.viewport` после последней правки.
    fresh: bool,
    /// Блоки текущего экрана, спрятанные в редакторе («глаз», И.11д): место в раскладке
    /// за ними остаётся, их просто не видно. Игра этим не пользуется.
    editor_hidden: std::collections::HashSet<Vec<usize>>,
    /// Растёт при каждой сборке экранов: тогда меняется и атлас букв.
    generation: u64,
    /// Над какой кнопкой мышь, какая нажата и какая выбрана клавиатурой (пути в дереве).
    hover: Option<Vec<usize>>,
    pressed: Option<Vec<usize>>,
    /// Сколько секунд держат нажатым `pressed` (Вз.2): с [`model::HOLD_SECS`] — удержание.
    held: f32,
    /// О каком наведённом блоке скрипт уже знает (Вз.7): экран и путь.
    hover_told: Option<(usize, Vec<usize>)>,
    /// Блоки без действия под мышью, которым нужно наведение (`.hover { … }`): мышь и
    /// выбор они не забирают, только меняют вид.
    over: Vec<Vec<usize>>,
    /// Озвучка (ТК.10): включена ли, про какой блок сказано последним и что сказать.
    speech_on: bool,
    spoken_at: Option<(usize, Vec<usize>)>,
    speech: Vec<String>,
    /// Подсказка `.tip` (Вз.3б): над каким блоком мышь, сколько секунд, сколько букв было
    /// в рисунке до пузыря и разложенный текст подсказки.
    tip_at: Option<Vec<usize>>,
    tip_for: f32,
    tip_drawn: Option<usize>,
    /// Часы экрана (Вз.4), секунды от `advance`: двойной щелчок.
    clock: f64,
    /// Сколько уже держат нажатую кнопку (Вз.4: `.repeat`, `.hold`).
    pressed_for: f32,
    /// Когда зажатая кнопка с `.repeat` нажмётся снова (по `pressed_for`), и нажималась
    /// ли она уже повтором (тогда отпускание её не нажимает).
    next_repeat: f32,
    repeated: bool,
    /// Нажатия повтором с прошлого раза; забирает игра ([`Self::take_repeats`]).
    repeats: Vec<UiEvent>,
    /// Звуки нажатий и входа в состояния (Вз.6) с прошлого раза: файлы; играет игра
    /// ([`Self::take_sounds`]).
    sounds: Vec<PathBuf>,
    /// Прошлый щелчок: кнопка и время по `clock` (для `.double`).
    last_click: Option<(Vec<usize>, f64)>,
    tip_text: Option<(String, TextId)>,
    /// Блок, показанный в состоянии для редактора (СП.3): путь и биты состояний.
    shown_state: Option<(Vec<usize>, u16)>,
    /// Блоки, всегда показанные в состояниях (таблица темы в редакторе, раунд 9).
    preview_states: Vec<(Vec<usize>, u16)>,
    focus: Option<Vec<usize>>,
    /// Просьба хозяину перейти в другой файл экранов (витрина UI).
    file_go: Option<FileGo>,
    /// Файл открыт переходом из другого: `back()` с первого экрана — туда.
    came_from_file: bool,
    /// Клавиши, у которых в скрипте экрана свой `ui.on_key` (Вт.1): их не трогает
    /// навигация экрана (Enter не нажимает кнопку под мышью).
    script_keys: Vec<String>,
    /// Состояния поменялись: вид блоков пересчитать перед рисованием.
    restyle: bool,
    /// Ст.3: пути данных, поменявшиеся с прошлого пересчёта вида, — пересчитываются только
    /// блоки, которые их читают.
    restyle_paths: Vec<String>,
    /// Ст.3: пересчитать вид всех блоков (другой экран).
    restyle_all: bool,
    /// Ст.3: окно, язык, ввод и «данных нет» при прошлом пересчёте: другое — всё заново.
    restyle_env: Option<(f32, f32, String, String, bool)>,
    /// Поменялось число элементов списка у `for` или значение в условии `if` (И.8а):
    /// экраны собираются заново перед следующим рисованием.
    reshape: bool,
    /// Блоки сдвинулись (пересборка, прокрутка): после раскладки найти кнопку под мышью
    /// заново.
    rehit: bool,
    /// Мышь за окном (или ещё не входила).
    pointer_out: bool,
    /// Раскладка с блоками над предметами мира на своих местах в раскладке (И.9) — из
    /// неё [`Self::draw`] каждый раз ставит их над точками; без таких блоков пуста.
    laid: UiDraw,
    /// Точки предметов мира на экране (пиксели окна) по путям `.follow`.
    /// Второе — видна ли точка из камеры (не за стеной, И.9б).
    points: std::collections::HashMap<String, ([f32; 2], bool)>,
    /// Точки поменялись после последней расстановки.
    placed: bool,
    /// Сколько `.follow` вокруг рисуемого блока: вложенный следует за внешним.
    following: std::cell::Cell<u32>,
    /// Что тащат мышью (И.8в): путь блока с `.drag`, где нажали и где был блок (пиксели
    /// окна), и сдвинулась ли мышь настолько, что это уже перетаскивание, а не щелчок.
    carry: Option<Carry>,
    /// Где в последней раскладке нашёлся тащимый блок: его узел, начало родителя и номер
    /// первого текста — чтобы нарисовать его ещё раз под мышью.
    ghost_at: std::cell::Cell<Option<(NodeId, [f32; 2], usize)>>,
    /// Тексты последней раскладки, которые не влезли в своё место (И.10б): перевод
    /// длиннее, чем блок для него.
    overflow: std::cell::RefCell<Vec<String>>,
    /// Ст.4: дерево прошлой раскладки и то, от чего она зависела. Если ничего из этого
    /// не поменялось (бегут буквы, играет анимация, мигает курсор), блоки стоят на
    /// прежних местах: рисунок собирается заново, а раскладка — нет.
    laid_tree: Option<(LayoutKey, TaffyTree<usize>, NodeId)>,
    /// На сколько прокручена каждая прокрутка (И.8б): номер экрана и путь блока →
    /// пиксели экрана 1920×1080 от верха.
    scroll: std::collections::HashMap<(usize, Vec<usize>), f32>,
    /// Окно, язык, способ ввода и данные игры для `.when(…)` и живых значений.
    env: model::Env,
    /// Ошибка последнего пересчёта по данным игры (нет такого пути, формула не
    /// считается). Экран при этом показывает прежний вид.
    problem: Option<UiError>,
    /// Ошибка последней сборки по данным игры (`for` по не тому пути, неизвестный блок
    /// внутри `for`): держится до следующей удачной сборки, пересчёт её не стирает.
    built_problem: Option<UiError>,
    /// Масштаб интерфейса из настроек игры (И.10а): 1 — как задумано для 1920×1080.
    ui_scale: f32,
    /// Основной размер холста (Ад.1, [`Self::set_design_size`]).
    design: [f32; 2],
    /// Окно, для которого записаны `window.*` (Ад.2).
    window_seen: [f32; 2],
    /// Экраны, с которых ушли через `open(…)`: `back()` возвращает на последний.
    history: Vec<usize>,
    /// В прошлый [`Self::advance`] что-то двигалось.
    animating: bool,
    /// Экран, который уходит (И.6д): его блоки с `.enter` уезжают обратно, потом
    /// появляется [`Self::current`]. Пока он уходит, нажать на нём ничего нельзя.
    leaving: Option<usize>,
    /// Папка экрана (`ui/`): от неё пути картинок. `None` — экран дан текстом.
    dir: Option<PathBuf>,
    /// Прочитанные картинки (И.6б) и для какой сборки экранов они проверены.
    images: std::collections::HashMap<image::ImageId, std::sync::Arc<image::UiImage>>,
    images_checked: Option<u64>,
    /// Векторные рисунки (И.6в) и их картинки под размер блока на экране (пиксели).
    vectors: std::collections::HashMap<image::ImageId, std::sync::Arc<image::UiVector>>,
    /// Живые фоны (И.6г): прочитанные файлы программ.
    effects: std::collections::HashMap<image::ImageId, std::sync::Arc<image::UiEffect>>,
    /// Вставки `{icon=…}` / `{image=…}`, которые текст попросил во время игры, а их
    /// не прочитали заранее (их нет в текстах файлов): дочитываются в начале кадра.
    atoms_wanted: std::cell::RefCell<Vec<reyvec_text::markup::AtomKind>>,
    /// Какие такие вставки уже пробовали читать и какие прочитались.
    atoms_seen: std::collections::HashSet<reyvec_text::markup::AtomKind>,
    atoms_loaded: std::collections::HashSet<reyvec_text::markup::AtomKind>,
    /// Часы эффектов по буквам (ТК.7), секунды.
    text_time: f32,
    /// В последней раскладке видны буквы с эффектом: рисунок новый каждый кадр.
    fx_live: std::cell::Cell<bool>,
    /// Видны буквы со своим шейдером (ТК.7б): раскладка та же, но кадр нужен каждый раз.
    gpu_live: std::cell::Cell<bool>,
    /// Замечания к живым фонам (Эф.1): незнакомая настройка, ошибка шапки файла.
    fx_notes: std::cell::RefCell<Vec<String>>,
    /// Во сколько раз подробнее собирать картинки SVG и значки, чем их размер в пикселях
    /// окна (`set_detail`): редактор увеличивает экран лупой после раскладки.
    detail: f32,
    /// Слой, который правят в редакторе (СЛ.4): остальные слои рисуются бледно.
    focus_layer: Option<usize>,
    /// Разобранные цели ссылок `{a=…}` (ТК.8).
    links: std::cell::RefCell<std::collections::HashMap<String, Vec<model::Action>>>,
    rasters: std::cell::RefCell<
        std::collections::HashMap<(image::ImageId, u32, u32), std::sync::Arc<image::UiImage>>,
    >,
    /// Свои значки игры (И.14в2): `ui/icons/<имя>.svg` текстом, `currentColor` уже белый,
    /// и был ли он там (тогда значок красится цветом букв).
    icon_files: std::collections::HashMap<String, (String, bool)>,
    /// Готовые значки по имени и толщине: номер, рисунок и красить ли его.
    icons: std::cell::RefCell<std::collections::HashMap<(String, u32), Option<IconDrawing>>>,
    /// Отметки файлов прочитанных картинок, рисунков, живых фонов и значков: по ним
    /// новая сборка того же файла берёт готовое у прежней (видеокарта тогда не грузит
    /// картинки и не собирает фоны заново), пока файл не поменялся.
    read_stamps: std::collections::HashMap<Carried, Vec<(PathBuf, Option<FileStamp>)>>,
    /// Где мышь (пиксели окна) и какой ползунок она тянет.
    pointer: [f32; 2],
    drag: Option<Vec<usize>>,
    /// Что ползунки и переключатели поменяли с прошлого [`Self::take_changes`].
    changes: Vec<UiChange>,
    /// Поле ввода, в которое пишут (И.10в).
    typing: Option<Typing>,
    /// `script("…")` из `head` (ЛЭ.1): файл логики экранов, путь от корня проекта.
    script: Option<(String, Pos)>,
    /// События для логики экрана с прошлого [`Self::take_events`].
    events: Vec<ScreenEvent>,
    /// Время процессора на экран (стабилизация UI, шаг 1): [`Self::take_cost`].
    cost: cost::CostMeter,
}

impl UiScreen {
    /// Разбирает файл. Ошибка — с местом в файле; прежний экран при этом не трогается
    /// (его хранит тот, кто вызывает). Файлы из `head` здесь подключить нельзя — для них
    /// [`Self::load`].
    pub fn parse(src: &str) -> Result<Self, UiError> {
        Self::parse_with(src, "экран", &mut |path| {
            Err(format!(
                "файл «{path}» не подключить: экран дан текстом, а не из папки ui/"
            ))
        })
    }

    /// Читает экран `file` из папки `dir` (обычно `ui/`) вместе с темами и стилями из его
    /// `head`. Пути в `head` — от `dir`, `.rui` можно не писать.
    pub fn load(dir: &Path, file: &str) -> Result<Self, UiError> {
        Self::load_before(dir, file, None, Before::default())
    }

    /// Как [`Self::load`], но текст файла `file` дан готовым (редактор показывает правку,
    /// пока её тянут мышью, не записывая файл). Стили, темы и картинки — из папки `dir`.
    pub fn load_text(dir: &Path, file: &str, src: &str) -> Result<Self, UiError> {
        Self::load_before(dir, file, Some(src), Before::default())
    }

    /// Как [`Self::load`] (или [`Self::load_text`], если `src` дан), но слова, язык, тема
    /// и прежний экран ставятся до сборки: экран собирается один раз, а не заново после
    /// каждого `set_texts`, `set_lang`, `set_theme`. Так редактор перечитывает файл после
    /// каждой правки. Язык или тема, с которыми экран не собрать, заменяются первыми
    /// (как при отдельном `set_lang` или `set_theme`, которые оставляют прежние).
    pub fn load_before(
        dir: &Path,
        file: &str,
        src: Option<&str>,
        before: Before<'_>,
    ) -> Result<Self, UiError> {
        let main = reyvec_files::path_of(Some(dir), file);
        let owned;
        let src = match src {
            Some(s) => s,
            None => {
                owned = std::fs::read_to_string(&main).map_err(|e| UiError::File {
                    file: file.to_owned(),
                    source: Box::new(UiError::Meaning {
                        pos: Pos::default(),
                        message: format!("файл не прочитать: {}", read_error(file, &main, &e)),
                    }),
                })?;
                owned.as_str()
            }
        };
        let mut read = Vec::new();
        let mut names = vec![file.to_owned()];
        // Свои элементы проекта (Б.1): файлы `library/*.rui` рядом с экранами.
        let own = own_library(dir);
        let mut screen = Self::assemble(src, &mut names, &own, &mut |path| {
            let p = rui_path(dir, path);
            let text = std::fs::read_to_string(&p)
                .map_err(|e| format!("файл не прочитать: {}", read_error(path, &p, &e)))?;
            read.push(p);
            Ok(text)
        })
        .map_err(|e| match e.pos() {
            Some(pos) if pos.file > 0 => UiError::File {
                file: names
                    .get(usize::from(pos.file))
                    .cloned()
                    .unwrap_or_default(),
                source: Box::new(e),
            },
            _ => e,
        })?;
        screen.files.push(main);
        screen.files.extend(read);
        screen.dir = Some(dir.to_path_buf());
        // Шрифты нужны уже при сборке: тексты раскладываются ими.
        screen.project_fonts = fonts::read_dir(dir);
        screen.build_before(before)?;
        // Картинки читаются сразу: тогда их файлы тоже в `files()`, и правку картинки
        // видно, как правку экрана.
        screen.read_images()?;
        Ok(screen)
    }

    /// Первая сборка с тем, что дано в `before`.
    fn build_before(&mut self, before: Before<'_>) -> Result<(), UiError> {
        let Before {
            texts,
            lang,
            theme,
            old,
            like,
        } = before;
        if let Some(t) = texts {
            self.texts = t;
        }
        let chosen = theme
            .and_then(|name| self.styles.themes.iter().position(|t| t.name == name))
            .or(self.first_theme());
        let default_lang = std::mem::take(&mut self.env.lang);
        self.env.lang = lang.map_or_else(|| default_lang.clone(), str::to_owned);
        let mut old = old;
        if let Some(o) = old.as_deref_mut() {
            // Готовые буквы и разложенные тексты прежней сборки (самое долгое в сборке)
            // и данные игры, которые ему дали (иначе их кладут заново и экран
            // собирается ещё раз).
            self.text = std::mem::replace(&mut o.text, TextLibrary::placeholder());
            self.share_with(o);
        } else if let Some(l) = like {
            self.text = l.text.clone();
            self.share_with(l);
        }
        let mut built = self.rebuild_keep_theme_at(chosen);
        if built.is_err() && (self.env.lang != default_lang || chosen != self.first_theme()) {
            self.env.lang = default_lang;
            built = self.rebuild_keep_theme_at(self.first_theme());
        }
        if built.is_err()
            && let Some(o) = old
        {
            // Прежний экран остаётся на виду: буквы возвращаются ему.
            o.text = std::mem::replace(&mut self.text, TextLibrary::placeholder());
        }
        built
    }

    /// Берёт у экрана `o` того же файла данные игры, запасные шрифты и прочитанные
    /// картинки, рисунки, фоны и значки — копиями ссылок, `o` их не теряет. С теми же
    /// ключами видеокарта не грузит картинки и не собирает фоны заново; поменявшиеся
    /// файлы `read_images` прочитает снова.
    fn share_with(&mut self, o: &UiScreen) {
        self.fallback_fonts = o.fallback_fonts.clone();
        self.key_names = o.key_names.clone();
        self.env.data = o.env.data.clone();
        if self.dir.is_some() && self.dir == o.dir {
            self.images = o.images.clone();
            self.vectors = o.vectors.clone();
            self.effects = o.effects.clone();
            self.rasters = o.rasters.clone();
            self.icon_files = o.icon_files.clone();
            self.icons = o.icons.clone();
            self.read_stamps = o.read_stamps.clone();
        }
    }

    /// Даёт экрану картинку по пути, как он написан в файле (для экранов, данных текстом,
    /// и для проверок).
    pub fn set_image(&mut self, path: &str, img: std::sync::Arc<image::UiImage>) {
        self.images.insert(image::intern(path), img);
        self.fresh = false;
    }

    /// Названия клавиш действий игрока для `{key=…}` в текстах (ТК.5): имя действия
    /// (`прыжок`, `jump`) → что нажать сейчас («Пробел», «A»). Новые названия
    /// раскладывают тексты заново.
    pub fn set_key_names(&mut self, names: std::collections::BTreeMap<String, String>) {
        if *self.key_names != names {
            self.key_names = std::sync::Arc::new(names);
            self.resync_texts();
        }
    }

    /// Разложить тексты заново (названия клавиш или размеры картинок поменялись).
    fn resync_texts(&mut self) {
        let mut text = std::mem::replace(&mut self.text, TextLibrary::placeholder());
        let mut wraps = std::mem::take(&mut self.wraps);
        let ctx = self.text_ctx();
        let mut next = 0;
        for s in &self.screens {
            sync_text(
                &s.root,
                &mut text,
                &self.text_ids,
                &mut wraps,
                &mut next,
                &ctx,
            );
        }
        self.text = text;
        self.wraps = wraps;
        self.fresh = false;
    }

    /// Что нужно текстам кроме самого текста: шрифты, клавиши, размеры картинок.
    fn text_ctx(&self) -> TextCtx<'_> {
        TextCtx {
            fonts: &self.project_fonts,
            swap: self.texts.fonts_of(&self.env.lang),
            keys: &self.key_names,
            images: &self.images,
            vectors: &self.vectors,
        }
    }

    /// Ролики экранов файла (`video("…")`, Вд.2): путь и как показывать, каждый путь
    /// один раз. Кадры им кладёт игра через [`Self::set_video_frame`].
    pub fn videos(&self) -> Vec<(String, image::VideoUse)> {
        let mut out = Vec::new();
        for s in &self.screens {
            video_uses(&s.root, &mut out);
        }
        out.into_iter().map(|(p, v, _)| (p, v)).collect()
    }

    /// Новый кадр ролика `path` (Вд.2). Кадр того же размера встаёт на место прежнего
    /// и в готовом рисунке: экран не перекладывается, так что ролик не тормозит
    /// интерфейс. Первый кадр и кадр другого размера раскладывают экран заново. У кадра
    /// всегда есть [`image::UiImage::stream`]: если его нет, ставится номер пути.
    pub fn set_video_frame(&mut self, path: &str, img: std::sync::Arc<image::UiImage>) {
        let id = image::intern(path);
        let img = if img.stream.is_some() {
            img
        } else {
            let mut own = std::sync::Arc::try_unwrap(img).unwrap_or_else(|a| image::UiImage {
                key: a.key,
                stream: None,
                size: a.size,
                pixels: a.pixels.clone(),
                pixel: a.pixel,
            });
            own.stream = Some(u64::from(id.0));
            std::sync::Arc::new(own)
        };
        match self.images.insert(id, img.clone()) {
            Some(old) if old.size == img.size => {
                for slot in &mut self.draw.images {
                    if slot.key == old.key {
                        *slot = img.clone();
                    }
                }
            }
            _ => self.fresh = false,
        }
    }

    /// То же для живого фона (`shader("…")`): текст программы.
    pub fn set_effect(&mut self, path: &str, source: &str) {
        self.effects.insert(
            image::intern(path),
            image::UiEffect::new(path, source.to_owned()),
        );
        self.fresh = false;
    }

    /// То же для векторного рисунка SVG (`shape("…")`).
    pub fn set_vector(&mut self, path: &str, vector: std::sync::Arc<image::UiVector>) {
        let id = image::intern(path);
        self.vectors.insert(id, vector);
        self.rasters.borrow_mut().retain(|k, _| k.0 != id);
        self.fresh = false;
    }

    /// Читает картинки, которые упоминают модификаторы экранов (и их состояния), если
    /// их ещё нет. Без папки экрана ничего не делает.
    fn read_images(&mut self) -> Result<(), UiError> {
        self.images_checked = Some(self.generation);
        let Some(dir) = self.dir.clone() else {
            // Экран без папки (встроенный в программу) читает только картинки по полным
            // путям из данных игры (кадр новеллы, Нв.1).
            self.read_wanted(std::path::Path::new(""));
            return Ok(());
        };
        let mut found = Vec::new();
        let mut icons = Vec::new();
        for s in &self.screens {
            image_paths(&s.root, &mut found);
            icon_names(&s.root, &mut icons);
        }
        // Вставки, дочитанные во время игры, нужны, хоть их и нет в файлах.
        let mut keep = (found.clone(), icons.clone());
        for kind in &self.atoms_loaded {
            match kind {
                reyvec_text::markup::AtomKind::Image(p) => keep.0.push((p.clone(), Pos::default())),
                reyvec_text::markup::AtomKind::Icon(n) => keep.1.push((n.clone(), Pos::default())),
                reyvec_text::markup::AtomKind::Key(_) => {}
            }
        }
        self.forget_changed_reads(&keep.0, &keep.1);
        // Ролики читает игра (Вд.2); здесь только проверка, что файл на месте.
        let mut videos = Vec::new();
        for s in &self.screens {
            video_uses(&s.root, &mut videos);
        }
        for (path, _, pos) in videos {
            if !reyvec_files::path_of(Some(&dir), &path).is_file() {
                return Err(self.at_file(pos, format!("ролика ui/{path} нет")));
            }
        }
        for (name, pos) in icons {
            if let Err(e) = self.read_icon(&dir, &name) {
                return Err(self.at_file(pos, e));
            }
        }
        for (path, pos) in found {
            if let Err(e) = self.read_image(&dir, &path) {
                return Err(self.at_file(pos, e));
            }
        }
        self.read_wanted(&dir);
        Ok(())
    }

    /// Вставки из текстов, которых нет в файлах (реплики, данные игры): чего нет —
    /// пропускаем молча, один раз.
    fn read_wanted(&mut self, dir: &std::path::Path) {
        for kind in std::mem::take(self.atoms_wanted.get_mut()) {
            use reyvec_text::markup::AtomKind;
            let read = match &kind {
                AtomKind::Icon(n) => self.read_icon(dir, n),
                AtomKind::Image(p) => self.read_image(dir, p),
                AtomKind::Key(_) => Ok(()),
            };
            if read.is_ok() {
                self.atoms_loaded.insert(kind.clone());
            }
            self.atoms_seen.insert(kind);
        }
    }

    /// Читает свой значок `ui/icons/<name>.svg`, если его ещё нет (Lucide, Phosphor и
    /// game-icons.net рисуются без файла).
    fn read_icon(&mut self, dir: &std::path::Path, name: &str) -> Result<(), String> {
        if self.icon_files.contains_key(name) {
            return Ok(());
        }
        // game-icons.net — тоже только с полки движка.
        if let Some(bare) = reyvec_icons::game_icons::bare(name) {
            let shelf = reyvec_files::engine_root();
            if !reyvec_icons::game_icons::has(shelf, bare) {
                return Err(format!(
                    "значка «{name}» нет в game-icons.net на полке движка {}",
                    shelf.join(reyvec_icons::game_icons::FOLDER).display()
                ));
            }
            return Ok(());
        }
        // Phosphor — только с полки движка, своих файлов у него нет.
        if let Some(bare) = reyvec_icons::phosphor::bare(name) {
            let shelf = reyvec_files::engine_root();
            if !reyvec_icons::phosphor::has(shelf, bare) {
                return Err(format!(
                    "значка «{name}» нет в Phosphor (phosphoricons.com) на полке движка {}",
                    shelf.join(reyvec_icons::phosphor::FOLDER).display()
                ));
            }
            return Ok(());
        }
        let path = format!("icons/{name}.svg");
        let file = reyvec_files::path_of(Some(dir), &path);
        if !file.is_file() {
            if reyvec_icons::has(name) {
                return Ok(());
            }
            return Err(format!(
                "значка «{name}» нет ни в Lucide (lucide.dev), ни файлом ui/{path}"
            ));
        }
        let text = std::fs::read(&file)
            .map_err(|e| read_error(&path, &file, &e))
            .and_then(|b| String::from_utf8(b).map_err(|_| "файл не в UTF-8".to_owned()))
            .and_then(|t| {
                let tint = t.contains("currentColor");
                let t = t.replace("currentColor", "#FFFFFF");
                image::UiVector::parse(t.as_bytes()).map(|_| (t, tint))
            });
        match text {
            Ok(t) => {
                self.icon_files.insert(name.to_owned(), t);
                self.icons.borrow_mut().retain(|k, _| k.0 != name);
                self.read_stamps.insert(
                    Carried::Icon(name.to_owned()),
                    vec![(file.clone(), file_stamp(&file))],
                );
                if !self.files.contains(&file) {
                    self.files.push(file);
                }
            }
            Err(e) => {
                return Err(format!("значок «{path}» не прочитан: {e}"));
            }
        }
        Ok(())
    }

    /// Читает картинку, рисунок SVG или шейдер `path` от папки экрана, если их ещё нет.
    fn read_image(&mut self, dir: &std::path::Path, path: &str) -> Result<(), String> {
        let id = image::intern(path);
        let lower = path.to_ascii_lowercase();
        let vector = lower.ends_with(".svg");
        let file = reyvec_files::path_of(Some(dir), path);
        if self.images.contains_key(&id)
            || self.vectors.contains_key(&id)
            || self.effects.contains_key(&id)
        {
            // Взято у прежней сборки (`share_with`): файл всё равно в списке слежки.
            if !self.files.contains(&file) {
                self.files.push(file);
            }
            return Ok(());
        }
        let bytes = std::fs::read(&file).map_err(|e| read_error(path, &file, &e));
        let read = if lower.ends_with(".slang") {
            bytes.and_then(|b| {
                let text = String::from_utf8(b).map_err(|_| "файл не в UTF-8".to_owned())?;
                self.effects.insert(id, image::UiEffect::new(path, text));
                Ok(())
            })
        } else if vector {
            bytes.and_then(|b| image::UiVector::parse(&b)).map(|v| {
                self.vectors.insert(id, v);
            })
        } else {
            // Настройки импорта (записка `.rset` рядом с картинкой): чёткие пиксели
            // и уменьшение при чтении. За запиской следим, как за самой картинкой.
            let note = reyvec_files::import::note_path(&file);
            if !self.files.contains(&note) {
                self.files.push(note);
            }
            bytes
                .and_then(|b| image::UiImage::decode_png(&b))
                .and_then(|img| {
                    use reyvec_files::import::{Filter, ImportSettings, settings_of};
                    Ok(match settings_of(&file)? {
                        Some(ImportSettings::Image(s)) => {
                            img.imported(s.filter == Filter::Pixel, s.max_side)
                        }
                        _ => img,
                    })
                })
                .map(|img| {
                    self.images.insert(id, img);
                })
        };
        match read {
            Ok(()) => {
                let note = reyvec_files::import::note_path(&file);
                self.read_stamps.insert(
                    Carried::Image(id),
                    vec![
                        (file.clone(), file_stamp(&file)),
                        (note.clone(), file_stamp(&note)),
                    ],
                );
                if !self.files.contains(&file) {
                    self.files.push(file);
                }
            }
            Err(e) => {
                return Err(format!("картинка «{path}» не прочитана: {e}"));
            }
        }
        Ok(())
    }

    /// Забывает взятое у прежней сборки, если файл с тех пор поменялся или экранам
    /// больше не нужен: тогда [`Self::read_images`] прочитает его заново.
    fn forget_changed_reads(&mut self, found: &[(String, Pos)], icons: &[(String, Pos)]) {
        let need: std::collections::HashSet<Carried> = found
            .iter()
            .map(|(p, _)| Carried::Image(image::intern(p)))
            .chain(icons.iter().map(|(n, _)| Carried::Icon(n.clone())))
            .collect();
        let stale: Vec<Carried> = self
            .read_stamps
            .iter()
            .filter(|(what, files)| {
                !need.contains(*what) || files.iter().any(|(f, st)| file_stamp(f) != *st)
            })
            .map(|(what, _)| what.clone())
            .collect();
        for what in stale {
            self.read_stamps.remove(&what);
            match what {
                Carried::Image(id) => {
                    self.images.remove(&id);
                    self.vectors.remove(&id);
                    self.effects.remove(&id);
                    self.rasters.borrow_mut().retain(|k, _| k.0 != id);
                }
                Carried::Icon(name) => {
                    self.icon_files.remove(&name);
                    let mut gone = Vec::new();
                    self.icons.borrow_mut().retain(|k, d| {
                        let keep = k.0 != name;
                        if !keep && let Some(d) = d {
                            gone.push(d.id);
                        }
                        keep
                    });
                    self.rasters
                        .borrow_mut()
                        .retain(|k, _| !gone.contains(&k.0));
                }
            }
        }
    }

    /// Ошибка смысла на месте `pos`, с именем подключённого файла, если она в нём.
    fn at_file(&self, pos: Pos, message: String) -> UiError {
        let err = UiError::Meaning { pos, message };
        match self.names.get(usize::from(pos.file)) {
            Some(f) if pos.file > 0 => UiError::File {
                file: f.clone(),
                source: Box::new(err),
            },
            _ => err,
        }
    }

    /// Значок или картинка в строке текста (ТК.5) в прямоугольнике `rect` (пиксели
    /// окна): значок — цветом букв `tint`, картинка — как есть (с их прозрачностью).
    fn push_atom(
        &self,
        atom: &reyvec_text::AtomBox,
        rect: [f32; 4],
        tint: [f32; 4],
        clip: [f32; 4],
        out: &mut UiDraw,
    ) {
        use reyvec_text::markup::AtomKind;
        let px = |v: f32| (v * self.detail).round().clamp(1.0, 4096.0) as u32;
        let (pw, ph) = (px(rect[2] - rect[0]), px(rect[3] - rect[1]));
        let raster = |id: image::ImageId, v: &image::UiVector| {
            self.rasters
                .borrow_mut()
                .entry((id, pw, ph))
                .or_insert_with(|| v.raster(pw, ph))
                .clone()
        };
        let (img, color) = match &atom.kind {
            AtomKind::Icon(name) => {
                let Some(icon) = self.icon(name, 0.0) else {
                    self.want_atom(&atom.kind);
                    return;
                };
                let color = if icon.tint {
                    tint
                } else {
                    [1.0, 1.0, 1.0, tint[3]]
                };
                (raster(icon.id, &icon.vector), color)
            }
            AtomKind::Image(path) => {
                let id = image::intern(path);
                let img = match (self.images.get(&id), self.vectors.get(&id)) {
                    (Some(i), _) => i.clone(),
                    (_, Some(v)) => raster(id, v),
                    _ => {
                        self.want_atom(&atom.kind);
                        return;
                    }
                };
                (img, [1.0, 1.0, 1.0, tint[3]])
            }
            AtomKind::Key(_) => return,
        };
        let index = match out.images.iter().position(|i| i.key == img.key) {
            Some(i) => i,
            None => {
                out.images.push(img);
                out.images.len() - 1
            }
        } as u32;
        out.quads.push(UiQuad {
            turn: NO_TURN,
            clip,
            rect,
            color,
            kind: QuadKind::Image {
                image: index,
                uv: [0.0, 0.0, 1.0, 1.0],
                radius: 0.0,
            },
        });
    }

    /// Текст попросил вставку, которой нет: дочитать в начале следующего кадра (один
    /// раз — чего нет на диске, то и дальше пропускается).
    /// Картинки SVG и значки собираются в `k` раз подробнее своего места в окне (от 1 до
    /// 8): редактор, увеличивая экран лупой, просит чёткие, а не растянутые. Игре не нужно.
    pub fn set_detail(&mut self, k: f32) {
        let k = if k.is_finite() {
            k.clamp(1.0, 8.0)
        } else {
            1.0
        };
        if k != self.detail {
            self.detail = k;
            self.fresh = false;
        }
    }

    /// Редактор правит слой `i` (СЛ.4, номер среди детей экрана): остальные слои
    /// рисуются бледно, чтобы было видно, что чьё. `None` — все как в игре.
    pub fn set_focus_layer(&mut self, i: Option<usize>) {
        if i != self.focus_layer {
            self.focus_layer = i;
            self.fresh = false;
        }
    }

    /// Действия ссылки `{a=цель}` (ТК.8): `open(Settings)`, `buy("меч")` — как в скобках
    /// кнопки; адрес `https://…` — действие `url("…")`, его открывает игра. Цель, которую
    /// не разобрать, — ссылка без действий. Разобранное помнится.
    fn link_actions(&self, target: &str) -> Vec<model::Action> {
        if let Some(a) = self.links.borrow().get(target) {
            return a.clone();
        }
        let actions = if target.starts_with("https://") || target.starts_with("http://") {
            vec![model::Action {
                name: "url".to_owned(),
                args: vec![syntax::Arg {
                    name: None,
                    value: syntax::Value::Text(target.to_owned()),
                    pos: Pos::default(),
                }],
                pos: Pos::default(),
            }]
        } else {
            syntax::parse(&format!("screen L {{ {target} }}"))
                .ok()
                .and_then(|d| d.screens.into_iter().next())
                .map(|s| {
                    s.children
                        .into_iter()
                        .filter(|c| c.children.is_none() && c.modifiers.is_empty())
                        .map(|c| model::Action {
                            name: c.kind,
                            args: c.args,
                            pos: Pos::default(),
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        self.links
            .borrow_mut()
            .insert(target.to_owned(), actions.clone());
        actions
    }

    /// Имя значка блока: своё или из данных (Вт.14). Из данных — свой файл
    /// `ui/icons/имя.svg` дочитывается, как значок из текста; неверное имя — пусто.
    fn icon_of(&self, spec: &model::IconSpec) -> String {
        let Some(path) = &spec.from else {
            return spec.name.clone();
        };
        let name = match self.env.data.get(path) {
            Some(syntax::Value::Text(t) | syntax::Value::Name(t)) => t.clone(),
            _ => return String::new(),
        };
        let bare = name
            .strip_prefix("ph:")
            .or(name.strip_prefix("gi:"))
            .unwrap_or(name.strip_prefix("lucide:").unwrap_or(&name));
        if bare.is_empty()
            || !bare
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return String::new();
        }
        let name = name.strip_prefix("lucide:").unwrap_or(&name).to_owned();
        self.want_atom(&reyvec_text::markup::AtomKind::Icon(name.clone()));
        name
    }

    fn want_atom(&self, kind: &reyvec_text::markup::AtomKind) {
        let mut wanted = self.atoms_wanted.borrow_mut();
        if !self.atoms_seen.contains(kind) && !wanted.contains(kind) {
            wanted.push(kind.clone());
        }
    }

    /// Рисунок значка `name` толщиной `weight` (0 — как у набора): свой файл игры,
    /// Lucide, Phosphor или game-icons.net. `None` — такого нет.
    fn icon(&self, name: &str, weight: f32) -> Option<IconDrawing> {
        let key = (name.to_owned(), weight.to_bits());
        self.icons
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let (text, tint) = match self.icon_files.get(name) {
                    Some((t, tint)) => (t.clone(), *tint),
                    // Phosphor и game-icons.net — с полки движка.
                    None if reyvec_icons::Set::of(name) != reyvec_icons::Set::Lucide => (
                        reyvec_icons::svg_any(
                            reyvec_files::engine_root(),
                            name,
                            weight,
                            "#FFFFFF",
                        )?,
                        true,
                    ),
                    // `fill` и `duotone` у Lucide — обычная толщина.
                    None => {
                        let w = if weight > 4.0 { 0.0 } else { weight };
                        (reyvec_icons::svg(name, w, "#FFFFFF")?, true)
                    }
                };
                let vector = image::UiVector::parse(text.as_bytes()).ok()?;
                let id = image::intern(&format!("icon:{name}@{weight}"));
                Some(IconDrawing { id, vector, tint })
            })
            .clone()
    }

    /// Разбирает экран `src` (его имя для ошибок — `name`); файлы из `head` даёт `read`
    /// по пути, как он написан.
    pub fn parse_with(
        src: &str,
        name: &str,
        read: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Self, UiError> {
        let mut names = vec![name.to_owned()];
        let result = Self::assemble(src, &mut names, &[], read).and_then(|mut ui| {
            ui.rebuild(ui.first_theme())?;
            Ok(ui)
        });
        result.map_err(|e| match e.pos() {
            Some(pos) if pos.file > 0 => UiError::File {
                file: names
                    .get(usize::from(pos.file))
                    .cloned()
                    .unwrap_or_default(),
                source: Box::new(e),
            },
            _ => e,
        })
    }

    fn assemble(
        src: &str,
        names: &mut Vec<String>,
        own: &[String],
        read: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Self, UiError> {
        let mut doc = syntax::parse_file(src, 0)?;
        let script = doc.script.take();
        let mut old_words = std::mem::take(&mut doc.old_words);
        if doc.screens.is_empty() {
            return Err(UiError::Empty);
        }
        let mut styles = style::StyleSet::default();
        // Типы текста движка (`Text("…").look(h1)`): слабее всего, что ниже.
        {
            let id = u16::try_from(names.len()).unwrap_or(u16::MAX);
            names.push("system:text-types".to_owned());
            let part = syntax::parse_file(SYSTEM_TEXT_TYPES, id)?;
            styles.add_system_rules(&part.styles, "system:text-types");
        }
        for inc in &doc.head {
            let file = with_rui(&inc.path);
            if names.contains(&file) {
                return Err(UiError::Meaning {
                    pos: inc.pos,
                    message: format!("«{}» уже подключён выше", inc.path),
                });
            }
            // Системная тема (И.14г) — внутри движка, а не файлом проекта.
            let text = match inc.path.strip_prefix(SYSTEM) {
                Some(name) => {
                    if inc.kind != syntax::IncludeKind::Theme {
                        return Err(UiError::Meaning {
                            pos: inc.pos,
                            message: "«system:…» — системные темы, их подключают через theme(...)"
                                .into(),
                        });
                    }
                    system_theme(name)
                        .ok_or_else(|| UiError::Meaning {
                            pos: inc.pos,
                            message: format!(
                                "нет системной темы «{name}». Есть: {}",
                                SYSTEM_THEMES
                                    .iter()
                                    .map(|(n, _)| format!("system:{n}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        })?
                        .to_owned()
                }
                None => read(&inc.path).map_err(|message| UiError::Meaning {
                    pos: inc.pos,
                    message: format!("{}: {message}", file),
                })?,
            };
            let id = u16::try_from(names.len()).unwrap_or(u16::MAX);
            names.push(file.clone());
            let part = syntax::parse_file(&text, id)?;
            old_words.extend(&part.old_words);
            let bad = |pos: Pos, what: &str| UiError::Meaning {
                pos,
                message: format!("{what} пишется в файле экрана, а это подключённый файл"),
            };
            if let Some(s) = part.screens.first() {
                return Err(bad(s.pos, "screen"));
            }
            if let Some(h) = part.head.first() {
                return Err(bad(h.pos, "head"));
            }
            match inc.kind {
                syntax::IncludeKind::Theme => {
                    if let Some(r) = part.styles.first() {
                        return Err(UiError::Meaning {
                            pos: r.pos,
                            message: "в файле темы только theme { }; стили — в файле, подключённом через styles(...)".into(),
                        });
                    }
                }
                syntax::IncludeKind::Styles => {
                    if let Some(t) = part.themes.first() {
                        return Err(UiError::Meaning {
                            pos: t.pos,
                            message: "в файле стилей только style { }; темы — в файле, подключённом через theme(...)".into(),
                        });
                    }
                }
            }
            for t in part.themes {
                if styles.themes.iter().any(|o| o.name == t.name) {
                    return Err(UiError::Meaning {
                        pos: t.pos,
                        message: format!("тема «{}» уже есть в другом подключённом файле", t.name),
                    });
                }
                styles.add_theme(t, &file);
            }
            styles.add_rules(&part.styles, &file);
            styles.add_animations(&part.animations);
            styles.add_defaults(&part.vars);
        }
        // Темы и стили самого экрана — последними: при равенстве они сильнее.
        for t in &doc.themes {
            if styles.themes.iter().any(|o| o.name == t.name) {
                return Err(UiError::Meaning {
                    pos: t.pos,
                    message: format!("тема «{}» уже есть в подключённом файле", t.name),
                });
            }
            styles.add_theme(t.clone(), &names[0]);
        }
        styles.add_rules(&doc.styles, &names[0]);
        styles.add_animations(&doc.animations);
        styles.add_defaults(&doc.vars);
        // Готовые движения движка (АН.1): `.animation(pulse, 1.2, repeat)` без своего
        // `animation`; анимации проекта и файла с тем же именем сильнее.
        {
            let id = u16::try_from(names.len()).unwrap_or(u16::MAX);
            names.push("system:motions".to_owned());
            let part = syntax::parse_file(SYSTEM_MOTIONS, id)?;
            let fresh: Vec<_> = part
                .animations
                .into_iter()
                .filter(|a| !styles.animations.iter().any(|o| o.name == a.name))
                .collect();
            styles.add_animations(&fresh);
        }
        // Элементы библиотеки (Б.1): системные, поверх — свои проекта, поверх — файла
        // экрана. Вызовы раскрываются здесь, один раз на чтение файла.
        let mut pieces = piece::Pieces::default();
        let screen_names: Vec<String> = doc.screens.iter().map(|s| s.name.clone()).collect();
        let clash = |list: &[syntax::PieceDecl]| -> Result<(), UiError> {
            for p in list {
                let what = if model::KINDS.contains(&p.name.as_str()) || p.name == piece::SLOT {
                    "блок движка"
                } else if screen_names.contains(&p.name) {
                    "экран этого файла"
                } else {
                    continue;
                };
                return Err(UiError::Syntax {
                    pos: p.pos,
                    message: format!("элемент «{}» назван как {what}: дайте ему своё имя", p.name),
                });
            }
            Ok(())
        };
        // Переменные библиотек `vars { }` — слабее всех: и темы, и `vars` файлов.
        let mut lib_vars: Vec<(String, syntax::Value, Pos)> = Vec::new();
        let mut lib_old: Vec<lexicon::OldWord> = Vec::new();
        let mut add_lib = |text: &str, name: &str, pieces: &mut piece::Pieces| {
            let id = u16::try_from(names.len()).unwrap_or(u16::MAX);
            names.push(name.to_owned());
            let part = syntax::parse_file(text, id)?;
            lib_old.extend(&part.old_words);
            if let Some(s) = part.screens.first() {
                return Err(UiError::Meaning {
                    pos: s.pos,
                    message:
                        "в файле библиотеки только piece Имя(…) { … }; экраны — в своих файлах"
                            .into(),
                });
            }
            clash(&part.pieces)?;
            pieces.add(part.pieces);
            lib_vars.extend(part.vars);
            Ok(())
        };
        add_lib(SYSTEM_LIBRARY, "system:library", &mut pieces)?;
        for path in own {
            let text = read(path).map_err(|message| UiError::Meaning {
                pos: Pos::default(),
                message: format!("{path}: {message}"),
            })?;
            // Старые «куски» (вставка копией) — без piece: их не трогаем.
            if !text.lines().any(|l| l.trim_start().starts_with("piece ")) {
                continue;
            }
            add_lib(&text, path, &mut pieces)?;
        }
        clash(&doc.pieces)?;
        pieces.add(std::mem::take(&mut doc.pieces));
        styles.defaults.splice(0..0, lib_vars);
        old_words.extend(lib_old);
        for d in &mut doc.screens {
            d.children = pieces.expand(&d.children)?;
        }
        let ui = Self {
            cost: cost::CostMeter::default(),
            old_words,
            pieces,
            decls: doc.screens,
            styles,
            names: names.clone(),
            files: Vec::new(),
            theme: None,
            texts: Texts::default(),
            screens: Vec::new(),
            current: 0,
            // Настоящая библиотека — при первой сборке (или прежнего экрана).
            text: TextLibrary::placeholder(),
            fallback_fonts: Vec::new(),
            project_fonts: Vec::new(),
            key_names: std::sync::Arc::default(),
            wraps: std::collections::HashMap::new(),
            text_ids: Vec::new(),
            draw: UiDraw::default(),
            fresh: false,
            editor_hidden: std::collections::HashSet::new(),
            generation: 0,
            hover: None,
            pressed: None,
            shown_state: None,
            preview_states: Vec::new(),
            focus: None,
            script_keys: Vec::new(),
            file_go: None,
            came_from_file: false,
            restyle: false,
            restyle_paths: Vec::new(),
            restyle_all: false,
            restyle_env: None,
            reshape: false,
            rehit: false,
            pointer_out: true,
            laid: UiDraw::default(),
            points: std::collections::HashMap::new(),
            placed: true,
            following: std::cell::Cell::new(0),
            carry: None,
            held: 0.0,
            hover_told: None,
            over: Vec::new(),
            speech_on: false,
            spoken_at: None,
            speech: Vec::new(),
            tip_at: None,
            tip_for: 0.0,
            tip_drawn: None,
            clock: 0.0,
            pressed_for: 0.0,
            next_repeat: 0.0,
            repeated: false,
            repeats: Vec::new(),
            sounds: Vec::new(),
            last_click: None,
            tip_text: None,
            ghost_at: std::cell::Cell::new(None),
            overflow: std::cell::RefCell::new(Vec::new()),
            laid_tree: None,
            scroll: std::collections::HashMap::new(),
            env: model::Env::default(),
            problem: None,
            built_problem: None,
            ui_scale: 1.0,
            design: DESIGN_SIZE,
            window_seen: [0.0, 0.0],
            history: Vec::new(),
            animating: false,
            leaving: None,
            dir: None,
            images: std::collections::HashMap::new(),
            images_checked: None,
            vectors: std::collections::HashMap::new(),
            effects: std::collections::HashMap::new(),
            atoms_wanted: std::cell::RefCell::new(Vec::new()),
            atoms_seen: std::collections::HashSet::new(),
            atoms_loaded: std::collections::HashSet::new(),
            text_time: 0.0,
            fx_live: std::cell::Cell::new(false),
            gpu_live: std::cell::Cell::new(false),
            fx_notes: Default::default(),
            detail: 1.0,
            focus_layer: None,
            links: std::cell::RefCell::new(std::collections::HashMap::new()),
            rasters: std::cell::RefCell::new(std::collections::HashMap::new()),
            icon_files: std::collections::HashMap::new(),
            icons: std::cell::RefCell::new(std::collections::HashMap::new()),
            read_stamps: std::collections::HashMap::new(),
            pointer: [0.0; 2],
            drag: None,
            changes: Vec::new(),
            typing: None,
            script,
            events: Vec::new(),
        };
        Ok(ui)
    }

    /// Пары цветов включённой темы, на которых текст читается плохо (МЭ.3): «текст на
    /// фоне: контраст». Пусто — у темы нет ролей или все пары не меньше 4.5 (WCAG AA).
    pub fn weak_colors(&self) -> Vec<String> {
        let Ok(vars) = self.styles.theme_vars(self.styles.active) else {
            return Vec::new();
        };
        colors::weak_pairs(|n| match vars.get(n) {
            Some(syntax::Value::Color(c)) => Some(*c),
            _ => None,
        })
        .into_iter()
        .map(|(bg, fg, k)| {
            format!(
                "{fg} на {bg}: контраст {k:.1}, нужно не меньше {}",
                colors::MIN_CONTRAST
            )
        })
        .collect()
    }

    /// Первая тема файла (её включает [`Self::parse_with`]).
    fn first_theme(&self) -> Option<usize> {
        (!self.styles.themes.is_empty()).then_some(0)
    }

    /// Строит экраны с темой `theme`. При ошибке прежние экраны остаются.
    fn rebuild(&mut self, theme: Option<usize>) -> Result<(), UiError> {
        let vars = self.styles.theme_vars(theme)?;
        // Базовые стили действуют только у включённой темы (И.14г).
        let was = std::mem::replace(&mut self.styles.active, theme);
        let names: Vec<String> = self.decls.iter().map(|d| d.name.clone()).collect();
        let screens = self
            .decls
            .iter()
            .map(|d| {
                model::screen(
                    d,
                    &self.styles,
                    &vars,
                    &self.texts,
                    &self.env.lang,
                    &names,
                    &self.env.data,
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .inspect_err(|_| self.styles.active = was)?;
        // Шрифты и готовые буквы атласа прежней сборки остаются: подготовка букв —
        // самое долгое в сборке, а после правки или смены языка буквы почти те же.
        let mut text = std::mem::replace(&mut self.text, TextLibrary::placeholder());
        // Шрифты те же, если их столько же: встроенные, свои и запасные.
        let same_fonts = text.fallback_count() == self.fallback_fonts.len()
            && text.font_count()
                == BUILT_IN_FONT_FILES + self.project_fonts.len() + self.fallback_fonts.len();
        if !text.is_placeholder() && same_fonts {
            text.clear_blocks();
        } else {
            text = TextLibrary::new();
            for f in &self.project_fonts {
                // Файл прочитан в fonts::read_dir.
                let _ = text.add_font_shared(f.data.clone());
                // `{font=Pixel}` в разметке — по имени файла, как `.font("Pixel")`.
                if let Some(family) = f.families.first() {
                    text.alias(&f.name, family);
                }
                // Букв нет в шрифте текста (японские в Inter) — они берутся из шрифтов
                // `ui/fonts`, как в игре: редактор не рисует пустые квадраты.
                for family in &f.families {
                    text.use_as_fallback(family);
                }
            }
            for f in &self.fallback_fonts {
                // Файл проверен в add_fallback_font.
                let _ = text.add_fallback_font(f.clone());
            }
        }
        // Неизвестный шрифт (Вт.15) — не повод ломать экран: надпись пишется обычным
        // шрифтом, ошибка видна в `problem()`.
        let mut font_problem = None;
        for s in &screens {
            check_fonts(&s.root, &self.project_fonts, &mut font_problem)?;
        }
        let mut text_ids = Vec::new();
        let ctx = self.text_ctx();
        for s in &screens {
            collect_text(&s.root, &mut text, &mut text_ids, &ctx);
        }
        self.screens = screens;
        self.text = text;
        self.wraps.clear();
        self.text_ids = text_ids;
        self.theme = theme;
        self.fresh = false;
        // Сломанная строка списка (Вт.15) убрана одна; её ошибка — в `problem()`.
        self.built_problem =
            font_problem.or_else(|| self.screens.iter().find_map(|s| s.skipped.clone()));
        // Деревья новые: уходящий экран просто исчезает.
        self.leaving = None;
        self.generation += 1;
        // Дерево то же (другие тема или язык), поэтому наведение и фокус остаются:
        // язык можно сменить кнопкой, не теряя её.
        // Условия `.when` при сборке считались для окна 1920×1080: пересчитать под своё.
        self.restyle = true;
        Ok(())
    }

    /// Язык игры: слова для `tr("ключ")` и `.when(lang: en)`. Экраны собираются заново
    /// (у текста другая длина). При ошибке остаются прежние язык и экраны.
    pub fn set_lang(&mut self, lang: &str) -> Result<(), UiError> {
        if self.env.lang == lang {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.env.lang, lang.to_owned());
        if let Err(e) = self.rebuild_keep_theme() {
            self.env.lang = old;
            return Err(e);
        }
        Ok(())
    }

    /// Язык игры (`ru` по умолчанию).
    pub fn lang(&self) -> &str {
        &self.env.lang
    }

    /// Слова на языках для `tr("ключ")`. Без них `tr` показывает сам ключ. При ошибке
    /// (ключа нет в главном языке) остаются прежние слова.
    pub fn set_texts(&mut self, texts: Texts) -> Result<(), UiError> {
        let old = std::mem::replace(&mut self.texts, texts);
        if let Err(e) = self.rebuild_keep_theme() {
            self.texts = old;
            return Err(e);
        }
        Ok(())
    }

    /// Все буквы текстов нынешнего языка (из файла языка): по ним редактор отбирает
    /// шрифты, в которых есть буквы языка.
    pub fn lang_letters(&self) -> String {
        self.texts.letters(&self.env.lang)
    }

    /// Шрифты нынешнего языка вместо общих (`fonts` файла языка).
    pub fn lang_fonts(&self) -> std::collections::BTreeMap<String, String> {
        self.texts.fonts_of(&self.env.lang)
    }

    /// Шрифты, которые называет включённая тема (`.font("…")` в её стилях), по порядку,
    /// каждый один раз; встроенный Inter — первым.
    pub fn theme_fonts(&self) -> Vec<String> {
        let mut out = vec![reyvec_text::DEFAULT_FAMILY.to_owned()];
        for r in self
            .styles
            .rules
            .iter()
            .filter(|r| r.theme.is_some() && r.theme == self.styles.active)
        {
            for m in r.modifiers.iter().filter(|m| m.name == "font") {
                for a in &m.args {
                    if let syntax::Value::Text(t) = &a.value
                        && !out.iter().any(|o| o.eq_ignore_ascii_case(t.trim()))
                    {
                        out.push(t.trim().to_owned());
                    }
                }
            }
        }
        out
    }

    /// Языки из [`Self::set_texts`]: код и имя для игрока.
    pub fn languages(&self) -> impl Iterator<Item = (&str, &str)> {
        self.texts.languages()
    }

    fn rebuild_keep_theme(&mut self) -> Result<(), UiError> {
        self.rebuild_keep_theme_at(self.theme)
    }

    /// Сборка с темой `theme`; ошибка в подключённом файле — с его именем.
    fn rebuild_keep_theme_at(&mut self, theme: Option<usize>) -> Result<(), UiError> {
        let names = self.names.clone();
        self.rebuild(theme).map_err(|e| match e.pos() {
            Some(pos) if pos.file > 0 => UiError::File {
                file: names[usize::from(pos.file)].clone(),
                source: Box::new(e),
            },
            _ => e,
        })
    }

    /// Чем игрок пользуется сейчас, для `.when(input: keyboard)`: `mouse`, `keyboard`,
    /// `gamepad`. Мышь и клавиши интерфейса ставят его сами.
    pub fn set_input(&mut self, input: &str) {
        if self.env.input != input {
            input.clone_into(&mut self.env.input);
            self.restyle = true;
        }
    }

    /// Мышь в точке окна `p` (пиксели, как у [`Self::draw`]). `true` — она над кнопкой.
    pub fn pointer_move(&mut self, p: [f32; 2]) -> bool {
        self.set_input("mouse");
        self.pointer = p;
        self.pointer_out = false;
        if let Some(path) = self.drag.clone() {
            self.slide_to(&path, p[0]);
            return true;
        }
        if let Some(c) = &mut self.carry {
            let far = (p[0] - c.start[0]).hypot(p[1] - c.start[1]) >= CARRY_START;
            if c.moving || far {
                c.moving = true;
                // Блок едет за мышью: рисунок новый каждый раз.
                self.fresh = false;
                // Подсвечено то, куда бросят: блок с `.drop` под мышью.
                let to = self
                    .drop_at(self.carry_point())
                    .map(|i| self.draw.targets[i].path.clone());
                if to != self.hover {
                    self.hover = to;
                    self.restyle = true;
                }
                return true;
            }
        }
        let tip = self.tip_under(p);
        if tip != self.tip_at {
            self.tip_at = tip;
            self.tip_for = 0.0;
        }
        let hit = self.hit(p);
        if hit != self.hover {
            // Как в меню игр: наведённая мышью кнопка становится и выбранной. Пока пишут
            // в поле, выбранным остаётся оно.
            if hit.is_some() && self.typing.is_none() {
                self.focus.clone_from(&hit);
            }
            self.hover = hit;
            self.restyle = true;
        }
        self.look_over();
        self.hover.is_some()
    }

    /// Пересчитывает [`Self::over`] по мыши.
    fn look_over(&mut self) {
        let over = self.over_now();
        if over != self.over {
            self.over = over;
            self.restyle = true;
        }
    }

    /// Блоки без действия под мышью, которые меняются от наведения: верхний и его
    /// родители. Под чужой кнопкой, под слоем выше и за краем прокрутки не считаются.
    fn over_now(&self) -> Vec<Vec<usize>> {
        let p = self.pointer;
        if self.pointer_out
            || self.carrying()
            || self.leaving.is_some()
            || self.env.input != "mouse"
        {
            return Vec::new();
        }
        let Some(root) = self.screens.get(self.current).map(|s| &s.root) else {
            return Vec::new();
        };
        let wants = |path: &[usize]| {
            element_at(root, path)
                .is_some_and(|e| !e.interactive && !e.disabled && model::watches_hover(e))
        };
        let hidden = |path: &[usize]| {
            (0..=path.len()).any(|n| element_at(root, &path[..n]).is_some_and(|e| e.state_hidden))
        };
        let scrolled_out = |path: &[usize]| {
            self.draw.scrolls.iter().any(|s| {
                path.len() > s.path.len()
                    && path.starts_with(&s.path)
                    && !inside_turned(NO_TURN, s.rect, p, false)
            })
        };
        let blocks = &self.draw.blocks;
        let button = self
            .hover
            .as_ref()
            .and_then(|h| Some((blocks.iter().position(|b| &b.path == h)?, h)));
        let top = blocks.iter().enumerate().rev().find(|(i, b)| {
            inside_turned(b.turn, b.rect, p, false)
                && button.is_none_or(|(at, h)| *i > at || h.starts_with(&b.path))
                && wants(&b.path)
                && !hidden(&b.path)
                && !scrolled_out(&b.path)
                && !self.covered(&b.path, p)
        });
        top.map_or_else(Vec::new, |(_, b)| {
            (0..=b.path.len())
                .map(|n| b.path[..n].to_vec())
                .filter(|path| wants(path))
                .collect()
        })
    }

    /// Кнопка под точкой `p` по последней раскладке.
    fn hit(&self, p: [f32; 2]) -> Option<Vec<usize>> {
        self.draw
            .targets
            .iter()
            .rev()
            .find(|t| {
                !t.disabled && inside_turned(t.turn, t.rect, p, false) && !self.covered(&t.path, p)
            })
            .map(|t| t.path.clone())
    }

    /// Под слоем-окном ли кнопка (СЛ.5): всё, что в экране раньше него.
    fn under_modal(&self, path: &[usize]) -> bool {
        match (self.draw.modal_layer, path.first()) {
            (Some(m), Some(&i)) => i < m,
            _ => false,
        }
    }

    /// Закрыта ли кнопка слоя (СЛ.1) в точке `p` непрозрачным из слоя выше или лежит
    /// под слоем-окном (СЛ.5).
    fn covered(&self, path: &[usize], p: [f32; 2]) -> bool {
        if self.under_modal(path) {
            return true;
        }
        let Some(&i) = path.first() else {
            return false;
        };
        let shown = self.leaving.unwrap_or(self.current);
        let in_layer = self
            .screens
            .get(shown)
            .and_then(|s| s.root.children.get(i))
            .is_some_and(|c| c.layer_name.is_some());
        in_layer
            && self
                .draw
                .covers
                .iter()
                .any(|(r, j)| *j > i && p[0] >= r[0] && p[0] < r[2] && p[1] >= r[1] && p[1] < r[3])
    }

    /// Блок с `.drop` под точкой `p` (номер в целях последней раскладки).
    fn drop_at(&self, p: [f32; 2]) -> Option<usize> {
        self.draw.targets.iter().rposition(|t| {
            t.drop.is_some()
                && !t.disabled
                && inside_turned(t.turn, t.rect, p, false)
                && !self.covered(&t.path, p)
        })
    }

    /// Где сейчас «рука» с тащимым блоком (Вз.5): мышь, но по `.drag_limit` — только по
    /// оси и так, чтобы блок не вышел из родителя. Без тащимого — мышь.
    fn carry_point(&self) -> [f32; 2] {
        let p = self.pointer;
        let Some(c) = &self.carry else {
            return p;
        };
        let Some(limit) = self
            .draw
            .targets
            .iter()
            .find(|t| t.path == c.path)
            .map(|t| t.drag_limit)
        else {
            return p;
        };
        let mut d = [p[0] - c.start[0], p[1] - c.start[1]];
        if let Some(axis) = limit.axis {
            d[1 - axis] = 0.0;
        }
        if limit.parent
            && let Some((_, parent)) = c.path.split_last()
        {
            let rect = |path: &[usize]| {
                self.draw
                    .blocks
                    .iter()
                    .find(|b| b.path == path)
                    .map(|b| b.rect)
            };
            if let (Some(own), Some(par)) = (rect(&c.path), rect(parent)) {
                for k in 0..2 {
                    let (lo, hi) = (par[k] - own[k], par[k + 2] - own[k + 2]);
                    d[k] = if lo <= hi { d[k].clamp(lo, hi) } else { 0.0 };
                }
            }
        }
        [c.start[0] + d[0], c.start[1] + d[1]]
    }

    /// Тащат ли сейчас что-то мышью (И.8в): тогда колесо и щелчки — интерфейса.
    pub fn carrying(&self) -> bool {
        self.carry.as_ref().is_some_and(|c| c.moving)
    }

    /// Мышь ушла из окна.
    pub fn pointer_leave(&mut self) {
        self.pointer_out = true;
        self.tip_at = None;
        if self.carry.take().is_some_and(|c| c.moving) {
            self.fresh = false;
        }
        self.drag = None;
        if self.hover.take().is_some() || self.pressed.take().is_some() {
            self.restyle = true;
        }
        self.look_over();
    }

    /// Кнопка мыши нажата. `true` — над кнопкой интерфейса: нажатие его, не игры.
    pub fn pointer_down(&mut self) -> bool {
        // Нажали — подсказка (Вз.3б) уходит.
        self.tip_at = None;
        if let Some(t) = &self.typing {
            if self.hover.as_ref() == Some(&t.path) {
                let path = t.path.clone();
                self.start_typing(&path, Some(self.pointer[0]));
            } else {
                self.stop_typing();
            }
        }
        if self.hover.is_none() {
            // Мимо кнопок, но по окну: нажатие всё равно интерфейса.
            return self.covers(self.pointer);
        }
        self.pressed.clone_from(&self.hover);
        self.held = 0.0;
        self.pressed_for = 0.0;
        self.next_repeat = model::REPEAT_DELAY;
        self.repeated = false;
        self.restyle = true;
        // Ползунок: значение сразу под мышью, дальше он тянется за ней.
        if let Some(path) = self.hover.clone()
            && self.slider(&path).is_some()
        {
            self.slide_to(&path, self.pointer[0]);
            self.drag = Some(path);
        }
        // Блок с `.drag`: пока мышь не ушла, это щелчок; ушла — перетаскивание.
        if let Some(path) = self.hover.clone()
            && self
                .draw
                .targets
                .iter()
                .any(|t| t.path == path && t.drag.is_some() && !t.disabled)
        {
            self.carry = Some(Carry {
                path,
                start: self.pointer,
                moving: false,
            });
        }
        true
    }

    /// Кнопка мыши отпущена: если над той же кнопкой, что была нажата, — это нажатие.
    pub fn pointer_up(&mut self) -> Option<UiEvent> {
        let hand = self.carry_point();
        if let Some(c) = self.carry.take()
            && c.moving
        {
            self.pressed = None;
            self.restyle = true;
            self.fresh = false;
            self.rehit = true;
            return self.dropped(&c.path, hand);
        }
        let pressed = self.pressed.take()?;
        self.restyle = true;
        if self.drag.take().is_some() {
            return None;
        }
        if self.hover.as_ref() != Some(&pressed) {
            return None;
        }
        let i = self.draw.targets.iter().position(|t| t.path == pressed)?;
        // Вз.4: повтор уже нажимал кнопку; `.hold` — только если держали долго.
        if self.repeated {
            return None;
        }
        if self.draw.targets[i]
            .hold
            .is_some_and(|need| self.pressed_for < need)
        {
            return None;
        }
        // Двойной щелчок: второй щелчок по той же кнопке вскоре после первого.
        let now = self.clock;
        let double = self.draw.targets[i].double.clone().filter(|_| {
            self.last_click
                .as_ref()
                .is_some_and(|(p, at)| *p == pressed && now - at <= f64::from(model::DOUBLE_SECS))
        });
        if let Some(a) = double {
            self.last_click = None;
            return self.run_actions(i, std::slice::from_ref(&a));
        }
        self.last_click = Some((pressed, now));
        self.click(i)
    }

    /// Нажатия кнопок повтором (`.repeat`, Вз.4) с прошлого раза: игра выполняет их, как
    /// нажатия мышью.
    pub fn take_repeats(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.repeats)
    }

    /// Имя блока для скрипта (`.id`) и строка `for`; `None` — блок без `.id`.
    fn script_name(&self, screen: usize, path: &[usize]) -> Option<(String, Option<usize>)> {
        let el = element_at(&self.screens.get(screen)?.root, path)?;
        Some((el.id.clone()?, el.row))
    }

    /// Озвучка текста для незрячих (ТК.10): экран сам говорит, на какой блок навели или
    /// перешли клавишами, и читает блоки `.announce()`, когда их слова меняются.
    pub fn set_speech(&mut self, on: bool) {
        if on != self.speech_on {
            self.speech_on = on;
            self.spoken_at = None;
            self.restyle = true;
        }
    }

    /// Что озвучке сказать с прошлого раза, по порядку.
    pub fn take_speech(&mut self) -> Vec<String> {
        std::mem::take(&mut self.speech)
    }

    /// Звуки (Вз.6), которые экран просит сыграть с прошлого раза: нажатия блоков с
    /// `.sound(…)` и входы в состояния со звуком. Файлы — полные пути.
    pub fn take_sounds(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.sounds)
    }

    /// Файл звука `path` из `.sound(…)`: от папки экрана, а если там нет — от папки
    /// проекта (родителя `ui`), чтобы писать `assets/sounds/klik.ogg`.
    pub fn sound_file(&self, path: &str) -> PathBuf {
        let dir = self.dir.as_deref();
        let near = reyvec_files::path_of(dir, path);
        if near.exists() {
            return near;
        }
        dir.and_then(Path::parent)
            .map(|p| reyvec_files::path_of(Some(p), path))
            .filter(|p| p.exists())
            .unwrap_or(near)
    }

    /// Нажатие кнопки `i` из `draw.targets`: значения действий считаются по данным
    /// игры, `open` и `back` выполняются здесь же.
    /// Тащимый блок `from` отпустили: если под мышью блок с `.drop`, его функция со
    /// значениями «что несли» и «куда бросили». Мимо — ничего: блок на месте.
    fn dropped(&mut self, from: &[usize], hand: [f32; 2]) -> Option<UiEvent> {
        let carry = self
            .draw
            .targets
            .iter()
            .find(|t| t.path == from)?
            .drag
            .clone()?;
        let t = &self.draw.targets[self.drop_at(hand)?];
        let drop = t.drop.clone()?;
        let name = t.name.clone();
        let (id, row) = (t.id.clone(), t.row);
        let mut args = Vec::new();
        for a in std::iter::once(&carry).chain(&drop.args) {
            match data::compute(&a.value, a.pos, &self.env.data) {
                Ok(v) => args.push(v),
                Err(e) => {
                    self.problem = Some(e);
                    return None;
                }
            }
        }
        if let Some(id) = id {
            self.events.push(ScreenEvent::Drop {
                id,
                row,
                what: args[0].clone(),
            });
        }
        // `.drop()` без функции: брошенное — только скрипту экрана.
        if drop.name.is_empty() {
            return None;
        }
        Some(UiEvent::Click {
            name,
            actions: vec![UiAction {
                name: drop.name,
                args,
                pos: drop.pos,
            }],
        })
    }

    fn click(&mut self, i: usize) -> Option<UiEvent> {
        if let Some(s) = self.draw.targets.get(i).and_then(|t| t.sound.clone()) {
            let f = self.sound_file(&s);
            self.sounds.push(f);
        }
        let t = self.draw.targets.get(i)?;
        if t.bind
            .as_ref()
            .is_some_and(|b| b.control == model::Control::Field)
        {
            let path = t.path.clone();
            let at = (self.env.input == "mouse").then_some(self.pointer[0]);
            self.start_typing(&path, at);
            return None;
        }
        if let Some(b) = t.bind.clone() {
            let has_actions = !t.actions.is_empty();
            // Переключатель нажатием меняется на обратный; ползунок нажатием не меняется.
            if matches!(b.control, model::Control::Toggle | model::Control::Expand) {
                let path = b.path.clone();
                let on =
                    matches!(self.env.data.get(&path), Some(syntax::Value::Name(n)) if n == "true");
                self.set_bound_by(&path, syntax::Value::Name((!on).to_string()), Some(i));
            }
            if b.control == model::Control::Choose
                && let Some(v) = b.choice.clone()
            {
                let path = b.path.clone();
                match data::compute(&v, Pos::default(), &self.env.data) {
                    Ok(v) => self.set_bound_by(&path, choice_value(v), Some(i)),
                    Err(e) => self.problem = Some(e),
                }
            }
            // Выбор или переключатель с действиями (`.press()` вместе с `.toggle`) ещё
            // и выполняет их.
            if !has_actions {
                return None;
            }
        }
        self.actions_of(i)
    }

    /// Действия блока `i` из `draw.targets` со значениями по данным игры; `open` и `back`
    /// выполняются здесь же.
    fn actions_of(&mut self, i: usize) -> Option<UiEvent> {
        let list = self.draw.targets.get(i)?.actions.clone();
        self.run_actions(i, &list)
    }

    /// Действия `list` от имени блока `i`: значения по данным игры, `open` и `back`
    /// выполняются здесь же.
    fn run_actions(&mut self, i: usize, list: &[model::Action]) -> Option<UiEvent> {
        let t = self.draw.targets.get(i)?;
        let name = t.name.clone();
        let (id, row) = (t.id.clone(), t.row);
        let mut actions = Vec::new();
        for a in list {
            let mut args = Vec::new();
            for arg in &a.args {
                match data::compute(&arg.value, arg.pos, &self.env.data) {
                    Ok(v) => args.push(v),
                    Err(e) => {
                        self.problem = Some(e);
                        return None;
                    }
                }
            }
            actions.push(UiAction {
                name: a.name.clone(),
                args,
                pos: a.pos,
            });
        }
        // Скрипт узнаёт о нажатии раньше, чем `open`/`back` сменят экран.
        if let Some(id) = id {
            self.events.push(ScreenEvent::Click { id, row });
        }
        for a in &actions {
            match (a.name.as_str(), a.args.first()) {
                ("open", Some(syntax::Value::Name(to) | syntax::Value::Text(to))) => {
                    self.open(to);
                }
                ("back", _) => {
                    self.back();
                }
                _ => {}
            }
        }
        Some(UiEvent::Click { name, actions })
    }

    /// Клавиша. `None` — ничего не нажато (фокус мог сдвинуться).
    pub fn key(&mut self, key: UiKey) -> Option<UiEvent> {
        self.set_input("keyboard");
        self.press(key)
    }

    /// Кнопка геймпада в меню (И.12): стик и крестовина выбирают ближнюю кнопку в ту
    /// сторону (по сетке сумки — и вбок, и вверх), у ползунка влево и вправо меняют
    /// значение; A нажимает. `.when(input: gamepad)` после этого верно.
    pub fn pad(&mut self, pad: UiPad) -> Option<UiEvent> {
        self.set_input("gamepad");
        let dir = match pad {
            UiPad::Confirm => return self.press(UiKey::Activate),
            UiPad::Back => return self.press(UiKey::Back),
            UiPad::Left => [-1.0, 0.0],
            UiPad::Right => [1.0, 0.0],
            UiPad::Up => [0.0, -1.0],
            UiPad::Down => [0.0, 1.0],
        };
        // Пишут в поле — геймпадом не написать: ввод закончен, выбор дальше.
        self.stop_typing();
        let now = self.focus.clone();
        if let Some(path) = &now
            && matches!(pad, UiPad::Left | UiPad::Right)
            && self.slider(path).is_some()
        {
            return self.press(if pad == UiPad::Left {
                UiKey::Left
            } else {
                UiKey::Right
            });
        }
        let order = self.focusable();
        let from = now
            .as_ref()
            .and_then(|f| order.iter().find(|t| t.path == *f))
            .map(|t| t.rect);
        let to = match from {
            None => order.first().map(|t| t.path.clone()),
            Some(r) => nearest(&order, r, dir),
        };
        let Some(to) = to else {
            // В эту сторону кнопок не видно (они за краем прокрутки): по порядку файла.
            return match pad {
                UiPad::Down => self.press(UiKey::Next),
                UiPad::Up => self.press(UiKey::Prev),
                _ => None,
            };
        };
        self.focus = Some(to.clone());
        self.reveal(&to);
        self.hover = None;
        self.restyle = true;
        None
    }

    /// Кнопки, которые выбирают клавиатурой и геймпадом, в порядке файла. Блоки, которые
    /// только тащат и на которые только бросают (ячейки сумки), пропускаются: клавишами
    /// их не перетащить.
    fn focusable(&self) -> Vec<&UiTarget> {
        self.draw
            .targets
            .iter()
            .filter(|t| {
                !t.disabled
                    && !self.under_modal(&t.path)
                    && (!t.actions.is_empty()
                        || t.bind.is_some()
                        || t.drag.is_none() && t.drop.is_none())
            })
            .collect()
    }

    /// Клавиша от движка, который раздаёт ввод по слоям сверху вниз (МЭ.6): событие и
    /// съел ли экран клавишу. Модальный экран (окно, меню, панель, системное) съедает
    /// всё; остальные — только то, что что-то сделало: сдвинуло выбор, нажало, поменяло
    /// значение или пишут в поле. Несъеденная клавиша идёт в слой ниже или в игру.
    pub fn take_key(&mut self, key: UiKey) -> (bool, Option<UiEvent>) {
        let before = (
            self.focus.clone(),
            self.typing.is_some(),
            self.changes.len(),
            self.current,
        );
        let event = self.key(key);
        let did = event.is_some()
            || before
                != (
                    self.focus.clone(),
                    self.typing.is_some(),
                    self.changes.len(),
                    self.current,
                );
        (
            did || self.modal() || self.draw.modal_layer.is_some(),
            event,
        )
    }

    /// То же для кнопок геймпада.
    pub fn take_pad(&mut self, pad: UiPad) -> (bool, Option<UiEvent>) {
        let before = (
            self.focus.clone(),
            self.typing.is_some(),
            self.changes.len(),
            self.current,
        );
        let event = self.pad(pad);
        let did = event.is_some()
            || before
                != (
                    self.focus.clone(),
                    self.typing.is_some(),
                    self.changes.len(),
                    self.current,
                );
        (
            did || self.modal() || self.draw.modal_layer.is_some(),
            event,
        )
    }

    /// Слой экрана, который сейчас рисуется (МЭ.6): `.tier(…)` или по роли.
    pub fn layer(&self) -> model::Layer {
        self.screens
            .get(self.current)
            .map_or(model::Layer::Hud, |s| s.layer)
    }

    /// Модальный ли экран сейчас: ввод ниже не уходит, игра решает про паузу мира.
    pub fn modal(&self) -> bool {
        self.layer().modal()
    }

    fn press(&mut self, key: UiKey) -> Option<UiEvent> {
        // Назад (МЭ.6): модальный экран возвращается на прежний, а с первого просит
        // закрыть себя — `close()`, как кнопка «Закрыть».
        if key == UiKey::Back && self.typing_field().is_none() {
            if !self.modal() {
                return None;
            }
            if self.back() {
                return None;
            }
            return Some(UiEvent::Click {
                name: "back".into(),
                actions: vec![UiAction {
                    name: "close".into(),
                    args: Vec::new(),
                    pos: Pos::default(),
                }],
            });
        }
        if self.typing_field().is_some() {
            match key {
                UiKey::Left | UiKey::Right | UiKey::Home | UiKey::End => {
                    self.move_caret(key);
                    return None;
                }
                UiKey::Backspace | UiKey::Delete => {
                    self.erase(key == UiKey::Delete);
                    return None;
                }
                // Enter: ввод закончен — действия поля из { }, выбранным оно остаётся.
                UiKey::Activate => {
                    let path = self.typing.take()?.path;
                    self.restyle = true;
                    let i = self.draw.targets.iter().position(|t| t.path == path)?;
                    let t = &self.draw.targets[i];
                    if let Some(id) = t.id.clone() {
                        let row = t.row;
                        let text = t
                            .bind
                            .as_ref()
                            .and_then(|b| match self.env.data.get(&b.path) {
                                Some(syntax::Value::Text(s)) => Some(s.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        self.events.push(ScreenEvent::Submit { id, row, text });
                    }
                    let t = &self.draw.targets[i];
                    if t.actions.is_empty() {
                        return None;
                    }
                    let event = self.actions_of(i);
                    return event;
                }
                UiKey::Next | UiKey::Prev => {
                    self.stop_typing();
                }
                UiKey::Back => {
                    self.stop_typing();
                    return None;
                }
            }
        } else if matches!(
            key,
            UiKey::Backspace | UiKey::Delete | UiKey::Home | UiKey::End
        ) {
            return None;
        }
        let order = self.focusable();
        if order.is_empty() {
            return None;
        }
        let now = self
            .focus
            .as_ref()
            .and_then(|f| order.iter().position(|t| t.path == *f));
        let step = |forward: bool| match now {
            None => {
                if forward {
                    0
                } else {
                    order.len() - 1
                }
            }
            Some(i) if forward => (i + 1) % order.len(),
            Some(i) => (i + order.len() - 1) % order.len(),
        };
        // Стрелки вбок двигают выбранный ползунок.
        if matches!(key, UiKey::Left | UiKey::Right)
            && let Some(path) = now.map(|i| order[i].path.clone())
            && let Some((from, to, step)) = self.slider(&path)
        {
            let bind = self.bind_at(&path)?.path.clone();
            let at = match self.env.data.get(&bind) {
                Some(syntax::Value::Number(n)) => *n,
                _ => from,
            };
            let by = if step > 0.0 { step } else { (to - from) / 20.0 };
            let v = if key == UiKey::Right {
                at + by
            } else {
                at - by
            };
            self.set_bound(&bind, syntax::Value::Number(snap(v, from, to, step)));
            return None;
        }
        match key {
            UiKey::Next | UiKey::Prev | UiKey::Left | UiKey::Right => {
                let i = step(matches!(key, UiKey::Next | UiKey::Right));
                let path = order[i].path.clone();
                // Пришли в поле ввода — можно сразу писать.
                let field = order[i]
                    .bind
                    .as_ref()
                    .is_some_and(|b| b.control == model::Control::Field);
                self.focus = Some(path.clone());
                self.reveal(&path);
                // Подсветка одна: выбранная клавиатурой, а не та, где осталась мышь.
                self.hover = None;
                self.restyle = true;
                if field {
                    self.start_typing(&path, None);
                }
                None
            }
            UiKey::Activate => {
                let path = order[now?].path.clone();
                let i = self.draw.targets.iter().position(|t| t.path == path)?;
                self.click(i)
            }
            UiKey::Backspace | UiKey::Delete | UiKey::Home | UiKey::End | UiKey::Back => None,
        }
    }

    /// Клавиша действия игры (Вз.3): `names` — имена нажатого действия (`pause`,
    /// `пауза`, своё). Нажимает верхний видимый не выключенный блок с `.hotkey` одного
    /// из этих имён. Первое — нашёлся ли такой блок (клавиша съедена).
    pub fn hotkey(&mut self, names: &[String]) -> (bool, Option<UiEvent>) {
        if self.typing.is_some() || names.is_empty() {
            return (false, None);
        }
        let Some(i) = self.draw.targets.iter().rposition(|t| {
            !t.disabled
                && !self.under_modal(&t.path)
                && t.hotkey.as_ref().is_some_and(|h| names.contains(h))
        }) else {
            return (false, None);
        };
        (true, self.click(i))
    }

    /// Пишут ли сейчас в поле ввода (И.10в): тогда клавиши с буквами — его, а не игры.
    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    /// Закончить ввод (Esc, щелчок мимо). `true` — в поле писали.
    pub fn stop_typing(&mut self) -> bool {
        if self.typing.take().is_none() {
            return false;
        }
        self.restyle = true;
        true
    }

    /// Буквы с клавиатуры или готовое слово IME: в поле на место курсора. Знаки
    /// управления (Enter, Tab) пропускаются, лишнее за пределом `max:` — тоже. `true` —
    /// в поле писали (буквы его, даже если не влезли).
    pub fn type_text(&mut self, text: &str) -> bool {
        let Some((path, max)) = self.typing_field() else {
            return false;
        };
        let Some(t) = &mut self.typing else {
            return false;
        };
        t.preedit.clear();
        t.preedit_caret = None;
        t.blink = 0.0;
        let mut value = model::field_value(&self.env.data, &path);
        let caret = clamp_caret(&value, t.caret);
        let room = max.saturating_sub(value.chars().count());
        let add: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(room)
            .collect();
        value.insert_str(caret, &add);
        t.caret = caret + add.len();
        self.restyle = true;
        if !add.is_empty() {
            self.set_bound(&path, syntax::Value::Text(value));
        }
        true
    }

    /// Набираемое через IME (И.10в): ещё не текст поля, видно на месте курсора с чертой
    /// снизу; `cursor` — байт в нём, где курсор набора. Пустое — набор кончился.
    pub fn set_preedit(&mut self, text: &str, cursor: Option<usize>) {
        if self.typing_field().is_none() {
            return;
        }
        let Some(t) = &mut self.typing else {
            return;
        };
        if t.preedit == text && t.preedit_caret == cursor {
            return;
        }
        text.clone_into(&mut t.preedit);
        t.preedit_caret = cursor.map(|c| clamp_caret(text, c));
        t.blink = 0.0;
        self.restyle = true;
    }

    /// Курсор поля, в которое пишут, пиксели окна (по последнему рисунку): рядом с ним
    /// игра показывает окно IME.
    pub fn caret_rect(&self) -> Option<[f32; 4]> {
        self.typing.as_ref().and(self.draw.caret)
    }

    /// Начать ввод в поле по пути: курсор в конец, а щелчком (`x` мыши) — к ближней букве.
    fn start_typing(&mut self, path: &[usize], x: Option<f32>) {
        let Some(bind) = self.bind_at(path).map(|b| b.path.clone()) else {
            return;
        };
        let value = model::field_value(&self.env.data, &bind);
        let caret = x
            .and_then(|x| self.caret_at(path, x, &value))
            .unwrap_or(value.len());
        self.focus = Some(path.to_vec());
        self.typing = Some(Typing {
            screen: self.current,
            path: path.to_vec(),
            caret,
            preedit: String::new(),
            preedit_caret: None,
            blink: 0.0,
        });
        self.restyle = true;
    }

    /// Место курсора у точки `x` окна в поле `path` (по последнему рисунку).
    fn caret_at(&self, path: &[usize], x: f32, value: &str) -> Option<usize> {
        let f = self.draw.fields.iter().find(|f| f.path == path)?;
        let laid = self.text.get(f.text)?;
        let local = (x - f.left) / f.scale;
        laid.carets
            .iter()
            .filter(|c| c.index <= value.len())
            .min_by(|a, b| (a.x - local).abs().total_cmp(&(b.x - local).abs()))
            .map(|c| c.index)
    }

    /// Путь в данных и предел длины поля, в которое пишут. Поля больше нет (другой
    /// экран, блок пропал) — ввод закончен.
    fn typing_field(&mut self) -> Option<(String, usize)> {
        let t = self.typing.as_ref()?;
        let found = (t.screen == self.current)
            .then(|| {
                let bind = self.bind_at(&t.path)?;
                (bind.control == model::Control::Field).then(|| bind.path.clone())
            })
            .flatten()
            .and_then(|bind| {
                let el = element_at(&self.screens.get(self.current)?.root, &t.path)?;
                Some((bind, el.field.as_ref()?.max))
            });
        if found.is_none() {
            self.stop_typing();
        }
        found
    }

    /// Стрелки, Home и End в поле ввода.
    fn move_caret(&mut self, key: UiKey) {
        let Some((path, _)) = self.typing_field() else {
            return;
        };
        let value = model::field_value(&self.env.data, &path);
        let Some(t) = &mut self.typing else {
            return;
        };
        let at = clamp_caret(&value, t.caret);
        t.caret = match key {
            UiKey::Left => value[..at].char_indices().last().map_or(0, |(i, _)| i),
            UiKey::Right => value[at..].chars().next().map_or(at, |c| at + c.len_utf8()),
            UiKey::Home => 0,
            _ => value.len(),
        };
        t.blink = 0.0;
        self.restyle = true;
    }

    /// Backspace (`forward` — нет) и Delete в поле ввода.
    fn erase(&mut self, forward: bool) {
        let Some((path, _)) = self.typing_field() else {
            return;
        };
        let mut value = model::field_value(&self.env.data, &path);
        let Some(t) = &mut self.typing else {
            return;
        };
        let at = clamp_caret(&value, t.caret);
        let range = if forward {
            value[at..].chars().next().map(|c| at..at + c.len_utf8())
        } else {
            value[..at].char_indices().last().map(|(i, _)| i..at)
        };
        t.blink = 0.0;
        self.restyle = true;
        let Some(range) = range else {
            return;
        };
        t.caret = range.start;
        value.replace_range(range, "");
        self.set_bound(&path, syntax::Value::Text(value));
    }

    /// Колесо мыши (И.8б): прокрутить прокрутку под мышью на `lines` щелчков колеса,
    /// больше нуля — дальше вниз. `true` — прокрутка под мышью есть: колесо её, не камеры.
    pub fn wheel(&mut self, lines: f32) -> bool {
        let p = self.pointer;
        let inside = |r: &[f32; 4]| p[0] >= r[0] && p[0] < r[2] && p[1] >= r[1] && p[1] < r[3];
        // Самая вложенная под мышью, которую ещё можно крутить в эту сторону; иначе —
        // внешняя.
        let shown = self.current;
        let mut found = false;
        for s in self.draw.scrolls.iter().rev().filter(|s| inside(&s.rect)) {
            found = true;
            let key = (shown, s.path.clone());
            let at = self.scroll.get(&key).copied().unwrap_or(0.0).min(s.max);
            let to = (at + lines * WHEEL_STEP).clamp(0.0, s.max);
            if to != at {
                self.scroll.insert(key, to);
                self.fresh = false;
                self.rehit = true;
                break;
            }
        }
        found
    }

    /// Выбранная клавишами кнопка `path` за краем прокрутки — прокрутить так, чтобы она
    /// стала видна целиком (насколько влезает).
    fn reveal(&mut self, path: &[usize]) {
        let Some(block) = self.draw.blocks.iter().find(|b| b.path == path) else {
            return;
        };
        let mut rect = block.rect;
        let scale = self.scale_for(self.draw.viewport);
        if scale <= 0.0 {
            return;
        }
        // Раскладка могла быть до прошлой прокрутки (две клавиши за кадр): место блока —
        // с поправкой на то, что прокрутили с тех пор.
        let current = self.current;
        let now = |s: &UiScroll| {
            self.scroll
                .get(&(current, s.path.clone()))
                .copied()
                .unwrap_or(0.0)
                .min(s.max)
        };
        let inside: Vec<&UiScroll> = self
            .draw
            .scrolls
            .iter()
            .filter(|s| path.starts_with(&s.path) && s.path.len() < path.len())
            .collect();
        let late: f32 = inside.iter().map(|s| now(s) - s.at).sum();
        rect[1] -= late * scale;
        rect[3] -= late * scale;
        let mut set = Vec::new();
        // Изнутри наружу: сперва ближняя прокрутка, потом те, что вокруг неё.
        for s in inside.into_iter().rev() {
            let key = (current, s.path.clone());
            let at = now(s);
            let dy = if rect[1] < s.rect[1] {
                rect[1] - s.rect[1]
            } else if rect[3] > s.rect[3] {
                (rect[3] - s.rect[3]).min(rect[1] - s.rect[1])
            } else {
                0.0
            };
            let to = (at + dy / scale).clamp(0.0, s.max);
            if to != at {
                set.push((key, to));
                let moved = (to - at) * scale;
                rect[1] -= moved;
                rect[3] -= moved;
            }
        }
        if !set.is_empty() {
            self.scroll.extend(set);
            self.fresh = false;
        }
    }

    /// Лежит ли точка окна на чём-то видимом у экрана (фон, рамка, кнопка).
    pub fn covers(&self, p: [f32; 2]) -> bool {
        let inside = |r: &[f32; 4]| p[0] >= r[0] && p[0] < r[2] && p[1] >= r[1] && p[1] < r[3];
        self.draw.solid.iter().any(inside) || self.draw.targets.iter().any(|t| inside(&t.rect))
    }

    /// Мышь сейчас над интерфейсом: колесо и нажатия здесь — его, не камеры.
    pub fn pointer_over(&self) -> bool {
        self.covers(self.pointer)
    }

    /// Мышь над кнопкой или другим блоком, который нажимается.
    pub fn over_button(&self) -> bool {
        self.hover.is_some()
    }

    /// Время интерфейса идёт на `dt` секунд: плавные переходы (`.transition`) и
    /// появление блоков (`.enter`). Звать каждый кадр перед [`Self::draw`]. `true` —
    /// что-то ещё движется.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.cost.next_frame();
        let started = std::time::Instant::now();
        let moving = self.advance_inner(dt);
        self.cost.spent(started);
        moving
    }

    /// Время процессора на экран с прошлого вызова (кадры, худший кадр, сборка, стили,
    /// раскладка): панель F1 и замер забирают его раз в секунду.
    pub fn take_cost(&mut self) -> UiCost {
        self.cost.take()
    }

    fn advance_inner(&mut self, dt: f32) -> bool {
        // Уход быстрее въезда в полтора раза: игрок ждёт новый экран, а не старый.
        if let Some(old) = self.leaving {
            let gone = self
                .screens
                .get_mut(old)
                .is_none_or(|s| !model::retreat(&mut s.root, dt * 1.5));
            self.fresh = false;
            self.animating = true;
            if !gone {
                return true;
            }
            self.leaving = None;
            if let Some(s) = self.screens.get_mut(self.current) {
                model::restart_enter(&mut s.root);
            }
            return true;
        }
        let edge = self.edge_scroll(dt);
        // Удержание (Вз.2): нажатую кнопку держат — с HOLD_SECS у неё состояние `.held`.
        let holding = self.pressed.is_some() && !self.carrying() && self.drag.is_none();
        if holding && self.held < model::HOLD_SECS {
            self.held += dt;
            if self.held >= model::HOLD_SECS {
                self.restyle = true;
                self.fresh = false;
                // Скрипту (Вз.7): `ui.on_hold`.
                if let Some(p) = self.pressed.clone()
                    && let Some((id, row)) = self.script_name(self.current, &p)
                {
                    self.events.push(ScreenEvent::Hold { id, row });
                }
            }
        }
        // Вз.4: кнопку держат — `.hold` ждёт своё время, `.repeat` нажимает снова.
        let mut repeating = false;
        if holding {
            self.pressed_for += dt;
            let over = self.hover == self.pressed;
            let at = self
                .pressed
                .as_ref()
                .and_then(|p| self.draw.targets.iter().position(|t| &t.path == p));
            if let Some(i) = at {
                let t = &self.draw.targets[i];
                let (every, hold) = (t.repeat.filter(|_| over && !t.disabled), t.hold);
                if let Some(every) = every {
                    repeating = true;
                    while self.pressed_for >= self.next_repeat {
                        self.next_repeat += every;
                        self.repeated = true;
                        if let Some(e) = self.click(i) {
                            self.repeats.push(e);
                        }
                    }
                }
                repeating |= hold.is_some_and(|h| self.pressed_for < h);
            }
        }
        self.clock += f64::from(dt);
        let holding = (holding && self.held < model::HOLD_SECS) || repeating;
        // Подсказка (Вз.3б) появляется, когда мышь задержалась над блоком с `.tip`.
        let tip_wait = self.tip_at.is_some() && self.tip_for < TIP_SECS;
        if tip_wait {
            self.tip_for += dt;
        }
        // Эффекты по буквам (ТК.7): буквы двигаются, пока их видно.
        self.text_time = (self.text_time + dt) % FX_PERIOD;
        let fx = self.fx_live.get();
        if fx {
            self.fresh = false;
        }
        // Курсор поля мигает: рисунок новый, когда он появился или пропал.
        let blinked = self.typing.as_mut().is_some_and(|t| {
            let was = (t.blink / CARET_BLINK) as u32;
            t.blink += dt;
            (t.blink / CARET_BLINK) as u32 != was
        });
        if blinked {
            self.fresh = false;
        }
        let Some(s) = self.screens.get_mut(self.current) else {
            return false;
        };
        let moving = model::advance(&mut s.root, dt);
        // И последний шаг движения нужно нарисовать.
        if moving || self.animating {
            self.fresh = false;
        }
        self.animating = moving;
        moving || edge || fx || holding || tip_wait || self.gpu_live.get() || self.typing.is_some()
    }

    /// Блок тащат к краю прокрутки (И.8в): она сама едет туда, чтобы донести его до
    /// ячеек за краем. `true` — поехала.
    fn edge_scroll(&mut self, dt: f32) -> bool {
        if !self.carrying() {
            return false;
        }
        let scale = self.scale_for(self.draw.viewport);
        let p = self.pointer;
        let band = EDGE_BAND * scale;
        for s in self.draw.scrolls.iter().rev() {
            let r = s.rect;
            if p[0] < r[0] || p[0] >= r[2] || p[1] < r[1] - band || p[1] >= r[3] + band {
                continue;
            }
            // Ближе к краю — быстрее; за краем — во всю скорость.
            let toward = if p[1] < r[1] + band {
                -((r[1] + band - p[1]) / band).min(1.0)
            } else if p[1] > r[3] - band {
                ((p[1] - (r[3] - band)) / band).min(1.0)
            } else {
                return false;
            };
            let key = (self.current, s.path.clone());
            let at = self.scroll.get(&key).copied().unwrap_or(0.0).min(s.max);
            let to = (at + toward * EDGE_SPEED * dt).clamp(0.0, s.max);
            if to == at {
                continue;
            }
            self.scroll.insert(key, to);
            self.fresh = false;
            // Под мышью приехала другая ячейка: подсветить её (после раскладки).
            self.rehit = true;
            return true;
        }
        false
    }

    /// Экран снова показали (меню открыли F3): блоки с `.enter` появляются заново.
    pub fn restart_enter(&mut self) {
        if let Some(s) = self.screens.get_mut(self.current) {
            model::restart_enter(&mut s.root);
            self.fresh = false;
        }
    }

    /// Связь блока по пути в дереве (из последней раскладки).
    fn bind_at(&self, path: &[usize]) -> Option<&model::Bind> {
        self.draw
            .targets
            .iter()
            .find(|t| t.path == path)
            .and_then(|t| t.bind.as_ref())
    }

    /// Пределы и шаг ползунка по пути; `None` — там не ползунок.
    fn slider(&self, path: &[usize]) -> Option<(f32, f32, f32)> {
        match self.bind_at(path)?.control {
            model::Control::Slider { from, to, step } => Some((from, to, step)),
            model::Control::Toggle
            | model::Control::Field
            | model::Control::Choose
            | model::Control::Expand => None,
        }
    }

    /// Ставит ползунок по пути туда, где мышь по горизонтали.
    fn slide_to(&mut self, path: &[usize], x: f32) {
        let Some(t) = self.draw.targets.iter().find(|t| t.path == path) else {
            return;
        };
        let Some(b) = &t.bind else {
            return;
        };
        let model::Control::Slider { from, to, step } = b.control else {
            return;
        };
        let w = (t.rect[2] - t.rect[0]).max(1.0);
        let part = ((x - t.rect[0]) / w).clamp(0.0, 1.0);
        let path = b.path.clone();
        self.set_bound(
            &path,
            syntax::Value::Number(snap(from + part * (to - from), from, to, step)),
        );
    }

    /// Записывает значение по связи в данные экрана и в список перемен для игры.
    fn set_bound(&mut self, path: &str, value: syntax::Value) {
        self.set_bound_by(path, value, None);
    }

    /// Как [`Self::set_bound`]; `by` — нажатый блок из `draw.targets`: у выбора
    /// (`.choose`) один путь на всю группу, и событие логике — от нажатого варианта.
    fn set_bound_by(&mut self, path: &str, value: syntax::Value, by: Option<usize>) {
        let changed = match &value {
            syntax::Value::Number(n) => self.env.data.set_number(path, f64::from(*n)),
            syntax::Value::Name(n) => self.env.data.set_flag(path, n == "true"),
            syntax::Value::Text(t) => self.env.data.set_text(path, t),
            _ => false,
        };
        if changed {
            self.changed(path);
            // Имя для логики — у блока, связанного с этим путём. Поле шлёт `change` на
            // каждую букву (Вт.15: живой поиск), а Enter — ещё и `submit`.
            let named =
                |t: &&UiTarget| t.id.is_some() && t.bind.as_ref().is_some_and(|b| b.path == path);
            let source = match by {
                Some(i) => self.draw.targets.get(i).filter(named),
                None => self.draw.targets.iter().find(named),
            };
            if let Some(t) = source {
                self.events.push(ScreenEvent::Change {
                    id: t.id.clone().unwrap_or_default(),
                    row: t.row,
                    value: value.clone(),
                });
            }
            self.changes.push(UiChange {
                path: path.to_owned(),
                value,
            });
        }
    }

    /// Что ползунки и переключатели поменяли с прошлого раза, по порядку. Экран уже
    /// показывает новые значения; игра применяет их у себя (громкость, музыка). Когда
    /// игра сама поменяет значение, она пишет его, как любые данные: `set_number`.
    pub fn take_changes(&mut self) -> Vec<UiChange> {
        std::mem::take(&mut self.changes)
    }

    /// События для логики экрана (ЛЭ.1) с прошлого раза, по порядку: нажатия, перемены,
    /// Enter в полях, броски, смена экранов. Игра отдаёт их скрипту из `script("…")`.
    pub fn take_events(&mut self) -> Vec<ScreenEvent> {
        std::mem::take(&mut self.events)
    }

    /// Клавиша `name` нажата (Вт.1): событие `Key` для `ui.on_key`. Пока пишут в поле,
    /// клавиши его, а не скрипта. Возвращает, забрал ли клавишу скрипт своим
    /// `ui.on_key("имя", …)` (см. [`Self::set_script_keys`]): тогда навигация экрана её
    /// не трогает. `ui.on_key("*", …)` клавишу слышит, но не забирает.
    pub fn press_key(&mut self, name: &str) -> bool {
        if self.typing() || !KEY_NAMES.contains(&name) {
            return false;
        }
        self.events.push(ScreenEvent::Key {
            key: name.to_owned(),
        });
        self.script_takes(name)
    }

    /// Клавиши со своим обработчиком в скрипте экрана; их даёт хозяин скрипта.
    pub fn set_script_keys(&mut self, keys: Vec<String>) {
        self.script_keys = keys;
    }

    /// Забирает ли скрипт клавишу `name` (свой `ui.on_key`). Пока пишут в поле — нет.
    pub fn script_takes(&self, name: &str) -> bool {
        !self.typing() && self.script_keys.iter().any(|k| k == name)
    }

    /// Экран показан игрой впервые (или снова после `close()`): событие `Opened` для
    /// текущего экрана. Смену экранов внутри файла (`open`, `back`, `show`) экран
    /// сообщает сам; сборка заново (правка файла) событий не шлёт.
    pub fn announce_opened(&mut self) {
        let screen = self.current().to_owned();
        self.events.push(ScreenEvent::Opened { screen });
    }

    /// Игра убрала экраны этого файла (`close()`): событие `Closed` текущего экрана.
    pub fn announce_closed(&mut self) {
        let screen = self.current().to_owned();
        self.events.push(ScreenEvent::Closed { screen });
    }

    /// Файл логики экранов из `script("…")` в `head` (ЛЭ.1): путь от корня проекта.
    pub fn script(&self) -> Option<&str> {
        self.script.as_ref().map(|(p, _)| p.as_str())
    }

    /// Что видно логике экрана (ЛЭ.1): экраны файла, блоки с `.id(…)` и их события,
    /// ключи `screen.*`, которые файл читает. Для вкладки «Логика» и проверок.
    pub fn facts(&self) -> ScreenFacts {
        facts::of(&self.decls)
    }

    /// Что на открытом экране можно запечь в картинку для финальной сборки и почему
    /// нельзя остальное ([`bake`]). Пусто, если экрана нет.
    pub fn bake_plan(&self) -> bake::BakePlan {
        self.root().map(bake::plan).unwrap_or_default()
    }

    /// Открывает экран `name` этого файла так, что `back()` вернёт на текущий.
    /// `false` — такого экрана нет.
    ///
    /// Имя файла (`"kalkulyator.rui"`, `"menu.rui#Settings"`, путь от папки этого файла)
    /// — переход в другой файл: экран просит его у хозяина ([`Self::take_file_go`]).
    pub fn open(&mut self, name: &str) -> bool {
        if screen_file(name).is_some() {
            self.file_go = Some(FileGo::To(name.to_owned()));
            return true;
        }
        let from = self.current;
        if !self.show(name) {
            return false;
        }
        if self.current != from {
            self.history.push(from);
        }
        true
    }

    /// Назад на экран, с которого ушли через `open`. `false` — уходить некуда.
    /// С первого экрана файла, в который пришли из другого файла, — назад в тот файл
    /// (просьба хозяину, [`Self::take_file_go`]).
    pub fn back(&mut self) -> bool {
        match self.history.pop() {
            Some(i) => {
                self.switch(i);
                true
            }
            None if self.came_from_file => {
                self.file_go = Some(FileGo::Back);
                true
            }
            None => false,
        }
    }

    /// Переход в другой файл экранов, о котором экран просит хозяина: `open("x.rui")`
    /// или `back()` с первого экрана файла, открытого так. Хозяин читает новый файл.
    pub fn take_file_go(&mut self) -> Option<FileGo> {
        self.file_go.take()
    }

    /// Хозяин открыл этот файл переходом из другого: `back()` с первого экрана просит
    /// вернуться туда.
    pub fn set_came_from_file(&mut self, yes: bool) {
        self.came_from_file = yes;
    }

    /// Имя экрана, который сейчас рисуется.
    pub fn current(&self) -> &str {
        self.screens
            .get(self.current)
            .map_or("", |s| s.name.as_str())
    }

    /// Можно ли вернуться назад (`back()`): экраны, открытые через `open`.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    /// Какая кнопка сейчас выбрана (её имя, как в [`UiEvent::Click`]).
    pub fn focused(&self) -> Option<String> {
        self.focus.as_ref().and_then(|f| self.target_name(f))
    }

    fn target_name(&self, path: &[usize]) -> Option<String> {
        self.draw
            .targets
            .iter()
            .find(|t| t.path == path)
            .map(|t| t.name.clone())
    }

    /// Показать блок `path` в состояниях `states` (биты [`model::HOVER`]…), как будто мышь
    /// над ним или он нажат: редактор так показывает правку состояния (СП.3). `None` —
    /// как обычно.
    pub fn show_state(&mut self, at: Option<(Vec<usize>, u16)>) {
        if self.shown_state != at {
            self.shown_state = at;
            self.restyle = true;
        }
    }

    /// Блоки, которые всегда показаны в состояниях (биты [`model::HOVER`]…), что бы ни
    /// делала мышь: таблица темы в редакторе рисует кнопку «под мышью», «нажатой»,
    /// «в фокусе» рядом (раунд 9). Пустой список — как обычно.
    pub fn preview_states(&mut self, list: Vec<(Vec<usize>, u16)>) {
        if self.preview_states != list {
            self.preview_states = list;
            self.restyle = true;
        }
    }

    /// Бит состояния по имени модификатора (`hover` → [`model::HOVER`]); у места среди
    /// соседей (`first`, `odd`) и условий бита нет.
    pub fn state_bit(name: &str) -> Option<u16> {
        model::state_bit(name)
    }

    /// Ставит блокам их состояния и пересчитывает вид.
    fn apply_states(&mut self) {
        let Some(screen) = self.screens.get_mut(self.current) else {
            return;
        };
        model::prime(&mut screen.root);
        clear_dynamic(&mut screen.root, &self.env.data);
        let typing = self
            .typing
            .as_ref()
            .filter(|t| t.screen == self.current)
            .map(|t| t.path.clone());
        // Тянут ползунок или несут блок с `.drag` (МЭ.2).
        let dragged = self.drag.clone().or_else(|| {
            self.carry
                .as_ref()
                .filter(|c| c.moving)
                .map(|c| c.path.clone())
        });
        // Фокус виден только у клавиш и геймпада (МЭ.2, как `:focus-visible`): мышь
        // запоминает, откуда продолжат стрелками, но рамку фокуса не рисует.
        let shown = self.focus.clone().filter(|_| self.env.input != "mouse");
        let forced = self
            .shown_state
            .iter()
            .chain(&self.preview_states)
            .map(|(p, bits)| (p, *bits));
        // Удерживают (Вз.2): нажата дольше HOLD_SECS, и это не перетаскивание.
        let held = self
            .pressed
            .clone()
            .filter(|_| self.held >= model::HOLD_SECS && dragged.is_none());
        // Над ним несут (Вз.2): пока тащат, «наведён» блок с `.drop` под мышью.
        let carrying = self.carry.as_ref().is_some_and(|c| c.moving);
        let drop_over = self.hover.clone().filter(|_| carrying);
        // Подсветка одна: с клавиш и с предметом в руке карточки под мышью не светятся.
        let over = self
            .over
            .iter()
            .filter(|_| !carrying && self.env.input == "mouse")
            .map(|p| (p, model::HOVER));
        let marks = [
            (self.hover.as_ref(), model::HOVER),
            (held.as_ref(), model::HELD),
            (drop_over.as_ref(), model::DROP_HOVER),
            (self.pressed.as_ref(), model::PRESSED),
            (shown.as_ref(), model::FOCUS),
            (typing.as_ref(), model::FOCUS),
            (dragged.as_ref(), model::DRAGGED),
        ];
        for (path, bit) in marks
            .into_iter()
            .flat_map(|(p, b)| p.map(|p| (p, b)))
            .chain(over)
            .chain(forced)
        {
            let mut el = &mut screen.root;
            let mut ok = true;
            for i in path {
                match el.children.get_mut(*i) {
                    Some(c) => el = c,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                el.dynamic |= bit;
            }
        }
        // Поле, в которое пишут, показывает набираемое поверх данных: считается всегда.
        if let Some(p) = &typing
            && let Some(el) = element_at_mut(&mut screen.root, p)
        {
            el.memo.forget();
        }
        // Ст.3: пересчитываются только блоки, у которых что-то поменялось.
        let sig = (
            self.env.width,
            self.env.height,
            self.env.lang.clone(),
            self.env.input.clone(),
            self.env.data.is_empty(),
        );
        let all = std::mem::take(&mut self.restyle_all) || self.restyle_env.as_ref() != Some(&sig);
        self.restyle_env = Some(sig);
        let paths = std::mem::take(&mut self.restyle_paths);
        let mut blocks = 0;
        // Модификаторы проверены при сборке; ошибка бывает только от данных игры.
        let done = model::restyle_changed(
            &mut screen.root,
            model::Ink::base(screen.base_font, screen.base_color),
            0,
            &self.env,
            model::Changed { all, paths: &paths },
            &mut blocks,
        );
        self.cost.blocks(blocks);
        self.problem = done.err();
        // Наведение для скрипта (Вз.7): ушли с прежнего блока, пришли на новый.
        let now = self.hover.clone().map(|p| (self.current, p));
        if now != self.hover_told {
            if let Some((sc, p)) = self.hover_told.take()
                && let Some((id, row)) = self.script_name(sc, &p)
            {
                self.events.push(ScreenEvent::Leave { id, row });
            }
            if let Some((sc, p)) = &now
                && let Some((id, row)) = self.script_name(*sc, p)
            {
                self.events.push(ScreenEvent::Hover { id, row });
            }
            self.hover_told = now;
        }
        // Озвучка (ТК.10): блок под фокусом или мышью и блоки `.announce()`.
        if self.speech_on {
            let at = self
                .focus
                .clone()
                .or_else(|| self.hover.clone())
                .map(|p| (self.current, p));
            if at != self.spoken_at {
                if let Some((sc, p)) = &at
                    && let Some(el) = self.screens.get(*sc).and_then(|s| element_at(&s.root, p))
                    && let Some(said) = model::spoken_of(el, &self.env.data)
                {
                    self.speech.push(said);
                }
                self.spoken_at = at;
            }
            let root = &mut self.screens[self.current].root;
            announce(root, &self.env.data, &mut self.speech);
        }
        // Звуки входа в состояния (Вз.6).
        let mut heard = Vec::new();
        model::state_sounds(&mut self.screens[self.current].root, &mut heard);
        for h in heard {
            let f = self.sound_file(&h);
            self.sounds.push(f);
        }
        // В поле пишут: в нём текст с набираемым через IME на месте курсора.
        if let Some(t) = &mut self.typing
            && t.screen == self.current
            && let Some(el) = element_at_mut(&mut self.screens[self.current].root, &t.path)
            && let (Some(f), Some(b), Kind::Text(spec)) = (&mut el.field, &el.bind, &mut el.kind)
        {
            let mut value = model::field_value(&self.env.data, &b.path);
            t.caret = clamp_caret(&value, t.caret);
            if !t.preedit.is_empty() {
                value.insert_str(t.caret, &t.preedit);
                f.hinted = false;
                spec.text = value;
            }
        }
        model::begin_transitions(&mut self.screens[self.current].root);
        // Живые тексты: раскладываются заново только поменявшиеся.
        let first: usize = self.screens[..self.current]
            .iter()
            .map(|s| count_text(&s.root))
            .sum();
        let mut next = first;
        let mut text = std::mem::replace(&mut self.text, TextLibrary::placeholder());
        let mut wraps = std::mem::take(&mut self.wraps);
        let ctx = self.text_ctx();
        sync_text(
            &self.screens[self.current].root,
            &mut text,
            &self.text_ids,
            &mut wraps,
            &mut next,
            &ctx,
        );
        self.text = text;
        self.wraps = wraps;
        self.fresh = false;
    }

    /// Файлы, из которых собран экран: сам экран и подключённые. Правка любого —
    /// повод перечитать.
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Имена тем из подключённых файлов по порядку.
    pub fn themes(&self) -> Vec<&str> {
        self.styles.theme_names().collect()
    }

    /// Активная тема (по умолчанию — первая подключённая).
    pub fn theme(&self) -> Option<&str> {
        self.theme.map(|i| self.styles.themes[i].name.as_str())
    }

    /// Включает тему по имени. `Ok(false)` — такой темы нет; ошибка — в теме что-то не так
    /// (тогда остаётся прежняя).
    pub fn set_theme(&mut self, name: &str) -> Result<bool, UiError> {
        let Some(i) = self.styles.themes.iter().position(|t| t.name == name) else {
            return Ok(false);
        };
        if Some(i) != self.theme {
            let names = self.names.clone();
            self.rebuild(Some(i)).map_err(|e| match e.pos() {
                Some(pos) if pos.file > 0 => UiError::File {
                    file: names[usize::from(pos.file)].clone(),
                    source: Box::new(e),
                },
                _ => e,
            })?;
        }
        Ok(true)
    }

    /// Элементы библиотеки, которые видит этот файл (Б.1), по имени.
    pub fn pieces(&self) -> &piece::Pieces {
        &self.pieces
    }

    /// Номер сборки: меняется, когда экраны собраны заново (другая тема) — тогда
    /// видеокарте нужен новый атлас букв.
    pub fn generation(&self) -> u64 {
        // Новые буквы живых текстов тоже попадают в атлас.
        (self.generation << 32) ^ self.text.revision()
    }

    /// Число из игры по пути `game.…`: `Bar(game.hero.hp / game.hero.hp_max)`.
    pub fn set_number(&mut self, path: &str, v: f64) {
        if self.env.data.set_number(path, v) {
            self.changed(path);
        }
    }

    /// Строка из игры по пути.
    pub fn set_text(&mut self, path: &str, v: &str) {
        if self.env.data.set_text(path, v) {
            self.changed(path);
        }
    }

    /// Да или нет из игры по пути: `.when(game.hero.hurt) { … }`.
    pub fn set_flag(&mut self, path: &str, v: bool) {
        if self.env.data.set_flag(path, v) {
            self.changed(path);
        }
    }

    /// Стирает данные по пути `prefix` и под ним (ЛЭ.2: `screen` при открытии нового
    /// экрана, `screen.items` перед новым списком).
    pub fn clear_data(&mut self, prefix: &str) {
        for path in self.env.data.remove_under(prefix) {
            self.changed(&path);
        }
    }

    /// Данные по пути `path` поменялись: пересчитать вид, а если от пути зависит набор
    /// блоков (`for`, `if`), — собрать экраны заново.
    fn changed(&mut self, path: &str) {
        self.restyle = true;
        if !self.restyle_paths.iter().any(|p| p == path) {
            self.restyle_paths.push(path.to_owned());
        }
        if self
            .screens
            .iter()
            .any(|s| s.deps.iter().any(|d| d == path))
        {
            self.reshape = true;
        }
    }

    /// Тексты, которые в последней раскладке не влезли в своё место (И.10б): длинный
    /// перевод в узкой кнопке. Пусто — всё влезает.
    pub fn overflowing(&self) -> Vec<String> {
        self.overflow.borrow().clone()
    }

    /// Запасной шрифт (И.10б, файл TTF или OTF): буквы, которых нет в основном шрифте
    /// (японские, китайские, арабские), берутся из него. Шрифты проверяются в порядке
    /// добавления. Экраны собираются заново. Возвращает имена семейств шрифта.
    pub fn add_fallback_font(
        &mut self,
        data: std::sync::Arc<Vec<u8>>,
    ) -> Result<Vec<String>, UiError> {
        let names = TextLibrary::new()
            .add_font_shared(data.clone())
            .map_err(|e| UiError::Meaning {
                pos: Pos::default(),
                message: format!("запасной шрифт не читается: {e}"),
            })?;
        self.fallback_fonts.push(data);
        self.rebuild_keep_theme()?;
        Ok(names)
    }

    /// Масштаб интерфейса (И.10а, ползунок в настройках игры): 1 — как задумано, 1.25 —
    /// всё на четверть крупнее, 0.75 — мельче. От 0.5 до 2. Блоки раскладываются заново:
    /// крупнее — значит меньше места, длинная строка переносится.
    pub fn set_ui_scale(&mut self, scale: f32) {
        let scale = if scale.is_finite() {
            scale.clamp(0.5, 2.0)
        } else {
            1.0
        };
        if scale != self.ui_scale {
            self.ui_scale = scale;
            self.fresh = false;
            self.rehit = true;
            self.window_seen = [0.0, 0.0];
        }
    }

    /// Масштаб интерфейса из [`Self::set_ui_scale`].
    pub fn ui_scale(&self) -> f32 {
        self.ui_scale
    }

    /// Основной размер холста проекта (Ад.1): под него рисуют экраны, размеры в `.rui` —
    /// в его точках. По умолчанию 1920×1080. Окно масштабирует холст по меньшей стороне:
    /// в окне 2560×1080 холст 2560×1080 точек, в окне 1440×1080 (4:3) — 1920×1440, в 4K
    /// — 1920×1080, нарисованный вдвое крупнее. Каждая сторона от 320 до 7680.
    pub fn set_design_size(&mut self, size: [f32; 2]) {
        let fit = |v: f32, or: f32| {
            if v.is_finite() {
                v.clamp(320.0, 7680.0)
            } else {
                or
            }
        };
        let size = [fit(size[0], DESIGN_SIZE[0]), fit(size[1], DESIGN_SIZE[1])];
        if size != self.design {
            self.design = size;
            self.fresh = false;
            self.rehit = true;
            self.window_seen = [0.0, 0.0];
        }
    }

    /// Окно для экрана (Ад.2): `window.width` и `window.height` — холст в точках,
    /// `window.aspect` — ширина к высоте, флаги `window.narrow`, `window.wide`,
    /// `window.portrait`. По ним `if window.narrow { … } else { … }` перестраивает экран.
    fn set_window(&mut self, viewport: [f32; 2]) {
        if viewport[0] <= 0.0 || viewport[1] <= 0.0 {
            return;
        }
        let [w, h] = self.canvas_size(viewport);
        let aspect = viewport[0] / viewport[1];
        for (path, v) in [
            ("window.width", w.round()),
            ("window.height", h.round()),
            ("window.aspect", (aspect * 100.0).round() / 100.0),
        ] {
            self.set_number(path, f64::from(v));
        }
        self.set_flag("window.narrow", aspect < data::NARROW_ASPECT);
        self.set_flag("window.wide", aspect > data::WIDE_ASPECT);
        self.set_flag("window.portrait", aspect < 1.0);
    }

    /// Основной размер холста из [`Self::set_design_size`].
    pub fn design_size(&self) -> [f32; 2] {
        self.design
    }

    /// Во сколько раз пиксели окна `viewport` больше точек холста: по меньшей стороне
    /// (Ад.1), так что холст не меньше основного размера, и с масштабом интерфейса.
    pub fn scale_for(&self, viewport: [f32; 2]) -> f32 {
        (viewport[0] / self.design[0]).min(viewport[1] / self.design[1]) * self.ui_scale
    }

    /// Размер холста в точках для окна `viewport` (Ад.1): основной размер, вытянутый по
    /// форме окна (и делённый на масштаб интерфейса).
    pub fn canvas_size(&self, viewport: [f32; 2]) -> [f32; 2] {
        let k = self.scale_for(viewport).max(1e-6);
        [viewport[0] / k, viewport[1] / k]
    }

    /// Точка предмета мира на экране для блоков с `.follow(path)` (И.9): пиксели окна,
    /// как у [`Self::draw`]; `None` — предмет не виден (за краем, за спиной камеры,
    /// разбит), и его блоков нет. Раскладка от этого не пересчитывается: блоки только
    /// переезжают, поэтому точки можно давать каждый кадр.
    pub fn set_point(&mut self, path: &str, at: Option<[f32; 2]>) {
        self.set_point_seen(path, at, true);
    }

    /// То же, что [`Self::set_point`], и видна ли точка из камеры (И.9б): `seen: false`
    /// — предмет за стеной, блок с `.follow(path, behind: …)` пропадает, бледнеет или
    /// остаётся, как сказано в разметке (по умолчанию пропадает).
    pub fn set_point_seen(&mut self, path: &str, at: Option<[f32; 2]>, seen: bool) {
        let changed = match at {
            Some(p) => self.points.insert(path.to_owned(), (p, seen)) != Some((p, seen)),
            None => self.points.remove(path).is_some(),
        };
        if changed && !self.laid.follows.is_empty() {
            self.placed = false;
        }
    }

    /// Спрятать в редакторе блоки текущего экрана (пути в дереве, И.11д): их не видно
    /// вместе со всем, что внутри, но раскладка та же — соседи не съезжают. Для
    /// «глаза» редактора; в игре не нужен.
    pub fn set_editor_hidden(&mut self, hidden: std::collections::HashSet<Vec<usize>>) {
        if hidden != self.editor_hidden {
            self.editor_hidden = hidden;
            self.fresh = false;
        }
    }

    /// Число элементов списка для `for item in path` (И.8а): то же, что
    /// `set_number("path.count", n)`. Поля элементов — `path.0.name`, `path.1.name`…
    pub fn set_count(&mut self, path: &str, n: usize) {
        self.set_number(&format!("{path}.count"), n as f64);
    }

    /// Данные игры, которые видит экран.
    pub fn data(&self) -> &UiData {
        &self.env.data
    }

    /// Пути точек мира, которые игра дала экрану ([`Self::set_point`]).
    pub fn point_paths(&self) -> impl Iterator<Item = &str> {
        self.points.keys().map(String::as_str)
    }

    /// Пути данных в экранах файла, которых схема игры не знает (стабилизация UI, шаг 5):
    /// место в файле экрана и что сказать. Пустая схема — проверки нет.
    pub fn data_problems(&self, schema: &schema::Schema) -> Vec<(Pos, String)> {
        schema.check_screens(&self.decls)
    }

    /// Старые слова языка (Ст.6) в файле экрана и подключённых файлах: работают, но
    /// редактор перепишет их по-новому ([`lexicon::modernize`]).
    pub fn old_words(&self) -> &[lexicon::OldWord] {
        &self.old_words
    }

    /// Предупреждения о старых словах: имя файла (кроме самого экрана) и что поменять.
    pub fn old_word_problems(&self) -> Vec<String> {
        self.old_words
            .iter()
            .map(|w| match w.from.file {
                0 => w.message(),
                f => format!(
                    "{}, {}",
                    self.names.get(usize::from(f)).map_or("?", String::as_str),
                    w.message()
                ),
            })
            .collect()
    }

    /// Ошибка последнего пересчёта по данным игры: путь, которого игра не даёт, или
    /// формула, которая не считается. `None` — всё хорошо.
    /// Замечания к живым фонам экрана (Эф.1): настройка, которой у эффекта нет, или
    /// ошибка в шапке его файла. Экран при этом рисуется дальше.
    pub fn effect_notes(&self) -> Vec<String> {
        self.fx_notes.borrow().clone()
    }

    pub fn problem(&self) -> Option<&UiError> {
        self.built_problem.as_ref().or(self.problem.as_ref())
    }

    /// «Откуда взялось»: дерево текущего экрана, у каждого блока — его свойства и
    /// источник каждого (стиль с файлом и строкой или сам блок).
    pub fn explain(&self) -> String {
        let mut out = String::new();
        if let Some(s) = self.screens.get(self.current) {
            explain(&s.root, 0, &mut out);
        }
        out
    }

    /// Корень экрана, который сейчас рисуется: дерево блоков для редактора (И.5).
    pub fn root(&self) -> Option<&Element> {
        self.screens.get(self.current).map(|s| &s.root)
    }

    /// Блок по пути в дереве (номера детей от корня).
    pub fn element(&self, path: &[usize]) -> Option<&Element> {
        let mut el = self.root()?;
        for &i in path {
            el = el.children.get(i)?;
        }
        Some(el)
    }

    /// Самый верхний блок под точкой `p` (пиксели окна последнего [`Self::draw`]), кроме
    /// корня; `None` — под точкой только корень экрана.
    pub fn block_at(&self, p: [f32; 2]) -> Option<Vec<usize>> {
        self.draw
            .blocks
            .iter()
            .rev()
            .find(|b| !b.path.is_empty() && inside_turned(b.turn, b.rect, p, true))
            .map(|b| b.path.clone())
    }

    /// Первая надпись внутри блока (сам `Text` или первый текст среди детей).
    pub fn text_inside(&self, path: &[usize]) -> Option<String> {
        self.element(path).and_then(first_text)
    }

    /// Кнопки и надписи экрана с местами: по ним сценарии находят, куда нажать.
    pub fn labels(&self) -> Vec<UiLabel> {
        fn walk(
            s: &UiScreen,
            el: &Element,
            path: &mut Vec<usize>,
            button: Option<[f32; 4]>,
            out: &mut Vec<UiLabel>,
        ) {
            // Погасшая надпись (`.opacity(0)`) место занимает, но её не видно.
            let block = s.draw.blocks.iter().find(|b| b.path == *path);
            let rect = block.filter(|b| b.opacity > 0.05).map(|b| b.rect);
            let mut inside = button;
            if let Some(r) = rect {
                let is_button = el.type_name == "Button";
                if (is_button || el.type_name == "Text")
                    && let Some(text) = s.text_inside(path)
                {
                    // Реплика по буквам: ненапечатанное за `{typed}` ещё не видно.
                    let text = match text.split_once("{typed}") {
                        Some((shown, _)) => shown.to_owned(),
                        None => text,
                    };
                    out.push(UiLabel {
                        button: is_button,
                        text,
                        rect: r,
                        sticks_out: button.is_some_and(|b| {
                            r[0] < b[0] - 1.0
                                || r[1] < b[1] - 1.0
                                || r[2] > b[2] + 1.0
                                || r[3] > b[3] + 1.0
                        }),
                    });
                }
                if is_button {
                    inside = rect;
                }
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                walk(s, c, path, inside, out);
                path.pop();
            }
        }
        let mut out = Vec::new();
        // Пока уходит прошлый экран, на виду он, а не нынешний.
        if self.leaving.is_none()
            && let Some(root) = self.root()
        {
            walk(self, root, &mut Vec::new(), None, &mut out);
        }
        out
    }

    /// Где блок `path` на экране после последнего [`Self::draw`].
    pub fn block_rect(&self, path: &[usize]) -> Option<[f32; 4]> {
        self.draw
            .blocks
            .iter()
            .find(|b| b.path == path)
            .map(|b| b.rect)
    }

    /// Прямоугольник блока до поворота и его поворот (И.11ж): углы рамки на окне —
    /// [`turn_point`] от углов прямоугольника.
    pub fn block_frame(&self, path: &[usize]) -> Option<([f32; 4], Turn)> {
        self.draw
            .blocks
            .iter()
            .find(|b| b.path == path)
            .map(|b| (b.rect, b.turn))
    }

    /// Имя файла по номеру из [`Pos::file`]: 0 — сам экран, дальше файлы из `head`.
    pub fn file_name(&self, file: usize) -> Option<&str> {
        self.names.get(file).map(String::as_str)
    }

    /// Имена экранов файла по порядку.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.screens.iter().map(|s| s.name.as_str())
    }

    /// Роли экранов файла для сюжета (МС.3): имя экрана и его роль из `.role(…)`.
    pub fn roles(&self) -> impl Iterator<Item = (&str, &str)> {
        self.screens
            .iter()
            .filter_map(|s| Some((s.name.as_str(), s.role.as_deref()?)))
    }

    /// Экран файла с ролью `role`; первый, если их несколько.
    pub fn screen_with_role(&self, role: &str) -> Option<&str> {
        self.roles().find(|(_, r)| *r == role).map(|(n, _)| n)
    }

    /// Какой экран рисовать. `false`, если такого нет.
    pub fn show(&mut self, name: &str) -> bool {
        match self.screens.iter().position(|s| s.name == name) {
            Some(i) => {
                self.switch(i);
                true
            }
            None => false,
        }
    }

    fn switch(&mut self, i: usize) {
        if i == self.current {
            return;
        }
        // Прежний экран уезжает обратно, если ему есть чем; уход во время ухода —
        // сразу на новый.
        let from = self.current;
        let name = |k: usize| {
            self.screens
                .get(k)
                .map_or("", |s| s.name.as_str())
                .to_owned()
        };
        let (closed, opened) = (name(from), name(i));
        self.events.push(ScreenEvent::Closed { screen: closed });
        self.events.push(ScreenEvent::Opened { screen: opened });
        self.leaving = match self.leaving {
            None if model::has_enter(&self.screens[from].root) => Some(from),
            _ => None,
        };
        self.current = i;
        self.fresh = false;
        // Открытый заново экран — прокручен к началу.
        self.scroll.retain(|(screen, _), _| *screen != i);
        if self.leaving.is_none() {
            model::restart_enter(&mut self.screens[i].root);
        }
        // Пути наведения и фокуса вели в дерево прежнего экрана.
        self.typing = None;
        self.hover = None;
        self.over.clear();
        self.pressed = None;
        self.focus = None;
        self.drag = None;
        self.carry = None;
        self.restyle = true;
        // Блоки того экрана пересчитывались давно: данные с тех пор могли поменяться.
        self.restyle_all = true;
        // Новый экран: кнопки найдутся после раскладки.
        self.draw.targets.clear();
    }

    /// Атлас букв всех текстов файла: его загружает видеокарта. Меняется только при
    /// разборе файла.
    pub fn atlas(&self) -> &GlyphAtlas {
        self.text.atlas()
    }

    /// Список рисования под окно `viewport` (пиксели). Раскладка считается заново,
    /// только если размер окна поменялся.
    pub fn draw(&mut self, viewport: [f32; 2]) -> &UiDraw {
        let started = std::time::Instant::now();
        // Пузырь подсказки дописан в конец прошлого рисунка: рисунок — снова без него.
        if let Some(n) = self.tip_drawn.take() {
            self.draw.quads.truncate(n);
        }
        if self.env.width != viewport[0] || self.env.height != viewport[1] {
            self.env.width = viewport[0];
            self.env.height = viewport[1];
            self.restyle = true;
        }
        if self.window_seen != viewport {
            self.window_seen = viewport;
            self.set_window(viewport);
        }
        if self.reshape {
            self.reshape = false;
            self.rehit = true;
            // Ошибка сборки (например, `for` по не тому пути) — плашкой, как ошибка
            // пересчёта; экраны остаются прежними.
            let t = std::time::Instant::now();
            // Успешная сборка сама ставит свою мягкую ошибку (шрифт, строка списка).
            if let Err(e) = self.rebuild_keep_theme() {
                self.built_problem = Some(e);
            }
            self.cost.part(cost::Part::Rebuild, t);
        }
        if self.restyle {
            self.restyle = false;
            let t = std::time::Instant::now();
            self.apply_states();
            self.cost.part(cost::Part::Restyle, t);
        }
        // После смены темы или языка в экранах могут быть новые картинки.
        if self.images_checked != Some(self.generation)
            && let Err(e) = self.read_images()
        {
            self.problem = Some(e);
        }
        // Значки и картинки из текстов игры, которых не было в файлах (реплики, данные).
        if !self.atoms_wanted.get_mut().is_empty() {
            let had = self.atoms_loaded.len();
            if let Err(e) = self.read_images() {
                self.problem = Some(e);
            }
            if self.atoms_loaded.len() != had {
                // Ширина картинки в строке — по её пропорциям: строки раскладываются заново.
                self.resync_texts();
                // Картинка блока по пути из данных (Нв.1) появится только в новом рисунке.
                self.fresh = false;
            }
        }
        if !self.fresh || self.laid.viewport != viewport {
            // Картинки рисунков под старые размеры не копятся без конца.
            if self.rasters.borrow().len() > 64 {
                self.rasters.borrow_mut().clear();
            }
            let t = std::time::Instant::now();
            let laid = self.lay_out(viewport);
            self.cost.part(cost::Part::Layout, t);
            self.fresh = true;
            if laid.follows.is_empty() {
                self.draw = laid;
                self.laid = UiDraw {
                    viewport,
                    ..UiDraw::default()
                };
                self.placed = true;
            } else {
                self.laid = laid;
                self.placed = false;
            }
        }
        if !self.placed {
            self.placed = true;
            self.draw = place(&self.laid, &self.points);
        }
        if self.rehit {
            self.rehit = false;
            self.recheck_pointer();
        }
        if self.tip_at.is_some() && self.tip_for >= TIP_SECS {
            self.paint_tip();
        }
        self.cost.spent(started);
        &self.draw
    }

    /// Блок с `.tip` под точкой `p` (Вз.3б): верхний из видимых; пока тащат или игрок не
    /// у мыши — нет.
    fn tip_under(&self, p: [f32; 2]) -> Option<Vec<usize>> {
        if self.carrying() || self.env.input != "mouse" {
            return None;
        }
        let root = &self.screens.get(self.current)?.root;
        self.draw
            .blocks
            .iter()
            .rev()
            .filter(|b| inside_turned(b.turn, b.rect, p, false))
            .find(|b| element_at(root, &b.path).is_some_and(|e| e.tip.is_some()))
            .map(|b| b.path.clone())
    }

    /// Пузырь подсказки (Вз.3б) под блоком (не влезает — над ним) поверх всего рисунка.
    fn paint_tip(&mut self) {
        let Some(path) = self.tip_at.clone() else {
            return;
        };
        let Some(text) = self
            .screens
            .get(self.current)
            .and_then(|s| element_at(&s.root, &path))
            .and_then(|e| model::tip_text(e, &self.env.data))
        else {
            return;
        };
        let Some(rect) = self
            .draw
            .blocks
            .iter()
            .find(|b| b.path == path)
            .map(|b| b.rect)
        else {
            return;
        };
        let id = match &self.tip_text {
            Some((t, id)) if *t == text && self.text.block(*id).is_some_and(|b| b.text == text) => {
                *id
            }
            _ => {
                let block = TextBlock::new(text.clone(), TIP_FONT)
                    .width(TIP_WIDTH)
                    .with_markup();
                let id = self.text.add(block);
                self.tip_text = Some((text, id));
                id
            }
        };
        let Some(laid) = self.text.get(id) else {
            return;
        };
        let vp = self.draw.viewport;
        let s = self.scale_for(vp);
        // Ширина пузыря — по самой длинной строке, а не вся разрешённая: у блока с
        // заданной шириной рамка раскладки всегда во всю ширину.
        let w = laid.glyphs.iter().map(|g| g.rect[2]).fold(0.0, f32::max);
        let h = -laid.bounds[1];
        let (bw, bh) = ((w + 2.0 * TIP_PAD) * s, (h + 2.0 * TIP_PAD) * s);
        let mut x = rect[0].min(vp[0] - bw).max(0.0);
        let mut y = rect[3] + TIP_GAP * s;
        if y + bh > vp[1] {
            y = (rect[1] - TIP_GAP * s - bh).max(0.0);
        }
        x = x.round();
        y = y.round();
        let n = self.draw.quads.len();
        self.draw.quads.push(UiQuad {
            rect: [x, y, x + bw, y + bh],
            color: TIP_BACK,
            kind: QuadKind::Block {
                radius: TIP_RADIUS * s,
                border: 1.0,
                border_color: TIP_BORDER,
                gradient: None,
            },
            clip: NO_CLIP,
            turn: NO_TURN,
        });
        let (ox, oy) = (x + TIP_PAD * s, y + TIP_PAD * s);
        for g in laid.glyphs.iter().filter(|g| g.paint.alpha > 0.0) {
            let [l, t, r, b] = g.rect;
            self.draw.quads.push(UiQuad {
                rect: [ox + l * s, oy - t * s, ox + r * s, oy - b * s],
                color: painted([1.0, 1.0, 1.0, 1.0], g.paint),
                kind: QuadKind::Glyph {
                    uv: g.uv,
                    grow: 0.0,
                    soft: 0.0,
                    skew: [g.skew, oy - g.baseline * s],
                    effect: None,
                    index: g.seq,
                },
                clip: NO_CLIP,
                turn: NO_TURN,
            });
        }
        self.tip_drawn = Some(n);
    }

    /// Блоки сдвинулись (набор поменялся у `for` и `if`, прокрутили): наведение — заново
    /// по мыши, нажатие сбрасывается, выбор остаётся, только если там всё ещё кнопка.
    fn recheck_pointer(&mut self) {
        if self.carrying() {
            let to = self
                .drop_at(self.pointer)
                .map(|i| self.draw.targets[i].path.clone());
            if to != self.hover {
                self.hover = to;
                self.restyle = true;
            }
            return;
        }
        let hover = (self.env.input == "mouse" && !self.pointer_out)
            .then(|| self.hit(self.pointer))
            .flatten();
        self.look_over();
        let focus_ok = self
            .focus
            .as_ref()
            .is_some_and(|f| self.draw.targets.iter().any(|t| &t.path == f));
        if hover != self.hover || self.pressed.is_some() || !focus_ok {
            if hover.is_some() && self.typing.is_none() {
                self.focus.clone_from(&hover);
            } else if !focus_ok {
                self.focus = None;
            }
            self.hover = hover;
            self.pressed = None;
            self.drag = None;
            self.restyle = true;
        }
    }

    /// То же, что [`Self::draw`], вместе с атласом букв: для того, кто отдаёт оба
    /// видеокарте сразу.
    pub fn draw_with_atlas(&mut self, viewport: [f32; 2]) -> (&UiDraw, &GlyphAtlas) {
        self.draw(viewport);
        (&self.draw, self.text.atlas())
    }

    fn lay_out(&mut self, viewport: [f32; 2]) -> UiDraw {
        self.fx_live.set(false);
        self.gpu_live.set(false);
        let out = UiDraw {
            quads: Vec::new(),
            targets: Vec::new(),
            solid: Vec::new(),
            covers: Vec::new(),
            modal_layer: None,
            viewport,
            blocks: Vec::new(),
            images: Vec::new(),
            effects: Vec::new(),
            scrolls: Vec::new(),
            follows: Vec::new(),
            fields: Vec::new(),
            caret: None,
        };
        if viewport[0] <= 0.0 || viewport[1] <= 0.0 {
            return out;
        }
        let scale = self.scale_for(viewport);
        // Пока прежний экран уходит, виден он.
        let shown = self.leaving.unwrap_or(self.current);
        // Тексты экранов до показанного: номера их блоков идут раньше.
        let mut first_text = 0;
        for s in &self.screens[..shown] {
            first_text += count_text(&s.root);
        }
        // Ст.4: всё, от чего зависят места блоков, как в прошлый раз — прежнее дерево.
        let key = self.layout_key(shown, first_text, viewport, scale);
        if let Some((k, tree, node)) = self.laid_tree.take()
            && k == key
        {
            self.cost.reused_layout();
            let out = self.paint_laid(&tree, node, shown, first_text, scale, out);
            self.laid_tree = Some((k, tree, node));
            return out;
        }
        self.overflow.borrow_mut().clear();
        // Длинные тексты переносятся по ширине своего места (И.10б): раскладка, перенос
        // тех, что не влезли, и раскладка заново (не больше трёх раз).
        let mut laid = None;
        for _ in 0..WRAP_PASSES {
            let Some((tree, node)) = self.compute_tree(shown, first_text, viewport, scale) else {
                return out;
            };
            let mut changes = Vec::new();
            let mut next = first_text;
            let mut wide = Vec::new();
            self.wrap_changes(
                &tree,
                node,
                &self.screens[shown].root,
                &mut next,
                viewport[0] / scale,
                (&mut changes, &mut wide),
            );
            *self.overflow.borrow_mut() = wide;
            laid = Some((tree, node));
            if changes.is_empty() {
                break;
            }
            for (id, wrap) in changes {
                let Some(block) = self.text.block(id).cloned() else {
                    continue;
                };
                let mut block = block;
                block.max_width = wrap.map(|(w, _)| w);
                self.text.set(id, block);
                match wrap {
                    Some(w) => self.wraps.insert(id, w),
                    None => self.wraps.remove(&id),
                };
            }
        }
        let Some((tree, node)) = laid else {
            return out;
        };
        // Ключ — после переносов: размеры текстов теперь те, под которые разложено.
        let key = self.layout_key(shown, first_text, viewport, scale);
        let out = self.paint_laid(&tree, node, shown, first_text, scale, out);
        self.laid_tree = Some((key, tree, node));
        out
    }

    /// Ст.4: от чего зависят места блоков показанного экрана — окно, масштаб, какой экран,
    /// у каждого блока его раскладка, вид (столбец, текст…), число детей, `.follow`, и
    /// размеры текстов. Цвет, прозрачность, сдвиг, поворот, анимации и буквы — не здесь:
    /// они меняют только рисунок.
    fn layout_key(
        &self,
        shown: usize,
        first_text: usize,
        viewport: [f32; 2],
        scale: f32,
    ) -> LayoutKey {
        let mut blocks = Vec::new();
        layout_blocks(&self.screens[shown].root, &mut blocks);
        let texts = self
            .text_ids
            .iter()
            .map(|id| self.text.get(*id).map_or((0.0, 0.0), |t| t.size()))
            .collect();
        LayoutKey {
            viewport,
            scale,
            shown,
            first_text,
            blocks,
            texts,
        }
    }

    /// Рисунок по готовому дереву раскладки: блоки, тащимый блок, кнопки.
    fn paint_laid(
        &mut self,
        tree: &TaffyTree<usize>,
        node: NodeId,
        shown: usize,
        first_text: usize,
        scale: f32,
        mut out: UiDraw,
    ) -> UiDraw {
        let root = &self.screens[shown].root;
        let mut next_text = first_text;
        self.paint(
            tree,
            node,
            root,
            [0.0, 0.0],
            1.0,
            scale,
            &mut next_text,
            &mut Vec::new(),
            false,
            &mut out,
        );
        // Тащимый блок — поверх всего, там, куда увела его мышь, и ничем не обрезан.
        if let (Some(c), Some((at, parent, text))) = (&self.carry, self.ghost_at.take())
            && let Some(el) = element_at(root, &c.path)
        {
            let hand = self.carry_point();
            let parent = [
                parent[0] + (hand[0] - c.start[0]) / scale,
                parent[1] + (hand[1] - c.start[1]) / scale,
            ];
            let (t0, b0, s0, sc0) = (
                out.targets.len(),
                out.blocks.len(),
                out.solid.len(),
                out.scrolls.len(),
            );
            let mut next = text;
            self.paint(
                tree,
                at,
                el,
                parent,
                CARRY_GHOST,
                scale,
                &mut next,
                &mut c.path.clone(),
                true,
                &mut out,
            );
            // Это рисунок, а не блоки: кнопок и окон у него нет.
            out.targets.truncate(t0);
            out.blocks.truncate(b0);
            out.solid.truncate(s0);
            out.scrolls.truncate(sc0);
        }
        if self.leaving.is_some() {
            // Кнопки уходящего экрана уже не нажимаются, а нового ещё не видно.
            out.targets.clear();
        }
        out
    }

    /// Рисует блок `el` и детей. Часть с `.show_on`, спрятанная сейчас (Ст.6б), мышь не
    /// ловит: её места для мыши и детей убираются, рисуется она прозрачной.
    #[allow(clippy::too_many_arguments)]
    fn paint(
        &self,
        tree: &TaffyTree<usize>,
        node: NodeId,
        el: &Element,
        origin: [f32; 2],
        opacity: f32,
        scale: f32,
        next_text: &mut usize,
        path: &mut Vec<usize>,
        ghost: bool,
        out: &mut UiDraw,
    ) {
        let (t0, s0, f0) = (out.targets.len(), out.solid.len(), out.follows.len());
        self.paint_one(
            tree, node, el, origin, opacity, scale, next_text, path, ghost, out,
        );
        if el.state_hidden {
            if out.follows.len() == f0 {
                out.targets.truncate(t0);
                out.solid.truncate(s0);
            } else {
                // Внутри плашки над точками мира: их места в списках сдвигать нельзя.
                for t in &mut out.targets[t0..] {
                    t.disabled = true;
                }
            }
        }
    }

    /// Рисует блок `el` и детей; блок с `.follow` (И.9) запоминает, что из списка его.
    #[allow(clippy::too_many_arguments)]
    fn paint_one(
        &self,
        tree: &TaffyTree<usize>,
        node: NodeId,
        el: &Element,
        origin: [f32; 2],
        opacity: f32,
        scale: f32,
        next_text: &mut usize,
        path: &mut Vec<usize>,
        ghost: bool,
        out: &mut UiDraw,
    ) {
        let (q0, t0, b0, s0) = (
            out.quads.len(),
            out.targets.len(),
            out.blocks.len(),
            out.solid.len(),
        );
        if el.layer_name.is_some() && !ghost && path.len() == 1 {
            let f0 = out.follows.len();
            let opacity = match self.focus_layer {
                Some(f) if f != path[0] => opacity * LAYER_PALE,
                _ => opacity,
            };
            self.paint_inner(
                tree, node, el, origin, opacity, scale, next_text, path, ghost, out,
            );
            turn_since(el, path, out, (q0, t0, b0, s0));
            // Слой-окно (СЛ.5): видимый — забирает мышь со всего окна.
            if el.modal && out.blocks.len() > b0 {
                out.modal_layer = Some(path[0]);
                out.solid.push([0.0, 0.0, out.viewport[0], out.viewport[1]]);
            }
            if el.passthrough {
                // Плашки слоя-насквозь мышь не ловят: ни интерфейс, ни игра за ним.
                // Если в слое есть плашки над точками мира, их места в списке
                // сдвигать нельзя — тогда плашки остаются.
                if out.follows.len() == f0 {
                    out.solid.truncate(s0);
                }
            } else {
                let i = path[0];
                let covers: Vec<_> = out.solid[s0..].iter().map(|r| (*r, i)).collect();
                out.covers.extend(covers);
            }
            return;
        }
        let Some(follow) = el
            .follow
            .as_ref()
            .filter(|_| !ghost && self.following.get() == 0)
        else {
            self.paint_inner(
                tree, node, el, origin, opacity, scale, next_text, path, ghost, out,
            );
            return turn_since(el, path, out, (q0, t0, b0, s0));
        };
        self.following.set(1);
        self.paint_inner(
            tree, node, el, origin, opacity, scale, next_text, path, ghost, out,
        );
        self.following.set(0);
        turn_since(el, path, out, (q0, t0, b0, s0));
        let Some(own) = out.blocks.get(b0) else {
            return;
        };
        let r = own.rect;
        out.follows.push(UiFollow {
            path: follow.path.clone(),
            behind: follow.behind,
            quads: q0..out.quads.len(),
            targets: t0..out.targets.len(),
            blocks: b0..out.blocks.len(),
            solid: s0..out.solid.len(),
            // `.offset` сдвигает плашку от точки: место в раскладке — без него.
            anchor: [
                (r[0] + r[2]) * 0.5 - el.look.offset[0] * scale,
                r[3] - el.look.offset[1] * scale,
            ],
        });
    }

    /// Дерево раскладки экрана `shown` под окно `viewport`.
    fn compute_tree(
        &self,
        shown: usize,
        first_text: usize,
        viewport: [f32; 2],
        scale: f32,
    ) -> Option<(TaffyTree<usize>, NodeId)> {
        let root = &self.screens[shown].root;
        let mut tree: TaffyTree<usize> = TaffyTree::new();
        let mut next_text = first_text;
        let node = build(&mut tree, root, None, &mut next_text).ok()?;
        // У текста три ширины (Вт.13): какой он сейчас, без переносов и самое длинное
        // слово. Резиновая колонка и клетка сетки сжимаются до слова, а не до строки.
        let sizes: Vec<TextFit> = self
            .text_ids
            .iter()
            .map(|id| {
                let Some(t) = self.text.get(*id) else {
                    return TextFit::default();
                };
                let (w, h) = t.size();
                let natural = self.wraps.get(id).map_or(w, |&(_, n)| n.max(w));
                TextFit {
                    size: (w, h),
                    natural,
                    word: t.min_width.min(natural),
                }
            })
            .collect();
        let available = Size {
            width: AvailableSpace::Definite(viewport[0] / scale),
            height: AvailableSpace::Definite(viewport[1] / scale),
        };
        tree.compute_layout_with_measure(node, available, |inputs, _, context, style| {
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known, room| {
                    let fit = context.map_or(TextFit::default(), |i| sizes[*i]);
                    let width = known.width.unwrap_or(match room.width {
                        AvailableSpace::MinContent => fit.word,
                        AvailableSpace::MaxContent => fit.natural,
                        // Как `fit-content` в CSS: строка, но не шире места и не уже слова.
                        AvailableSpace::Definite(r) => fit.natural.min(r).max(fit.word),
                    });
                    Size {
                        width,
                        height: known.height.unwrap_or(fit.size.1),
                    }
                },
            )
        })
        .ok()?;
        Some((tree, node))
    }

    /// Какие тексты перенести по-новому (И.10б): шире своего места — перенести по его
    /// ширине (место — блок текста, но не шире родителя); место выросло так, что текст
    /// влезает в одну строку, — снять перенос. `room` — ширина места внутри родителя.
    #[allow(clippy::type_complexity)]
    fn wrap_changes(
        &self,
        tree: &TaffyTree<usize>,
        node: NodeId,
        el: &Element,
        next_text: &mut usize,
        room: f32,
        (out, wide): (&mut Vec<(TextId, Option<(f32, f32)>)>, &mut Vec<String>),
    ) {
        if !el.placement.visible {
            *next_text += count_text(el);
            return;
        }
        let Ok(layout) = tree.layout(node) else {
            *next_text += count_text(el);
            return;
        };
        let inner = layout.size.width - layout.padding.left - layout.padding.right;
        if let Kind::Text(spec) = &el.kind {
            let id = self.text_ids[*next_text];
            *next_text += 1;
            // Поле ввода не переносит строки: длинный текст едет за курсором. Подсказка
            // же должна влезать целиком.
            if let Some(f) = &el.field {
                if f.hinted
                    && let Some(laid) = self.text.get(id)
                    && laid.size().0 > inner + 1.0
                {
                    wide.push(format!(
                        "подсказка поля «{}» шире поля на {} пикс.",
                        spec.text,
                        (laid.size().0 - inner).ceil()
                    ));
                }
                return;
            }
            // Вертикальный текст (ТК.9) режет столбцы по своей длине, не по ширине.
            if spec.lines.vertical.is_some() {
                return;
            }
            let room = inner.min(room).max(WRAP_MIN);
            let Some(laid) = self.text.get(id) else {
                return;
            };
            match self.wraps.get(&id) {
                None if laid.size().0 > room + 1.0 => out.push((id, Some((room, laid.size().0)))),
                Some(&(_, natural)) if natural <= room + 1.0 => out.push((id, None)),
                Some(&(w, natural)) if (w - room).abs() > 1.0 => {
                    out.push((id, Some((room, natural))));
                }
                // Перенесён по этому месту, а всё равно шире: слово длиннее места.
                Some(_) if laid.size().0 > room + 1.0 => wide.push(format!(
                    "«{}» не влезает: шире своего места на {} пикс.",
                    spec.text,
                    (laid.size().0 - room).ceil()
                )),
                _ => {}
            }
            return;
        }
        let Ok(children) = tree.children(node) else {
            *next_text += el.children.iter().map(count_text).sum::<usize>();
            return;
        };
        for (child, c) in children.iter().zip(&el.children) {
            self.wrap_changes(tree, *child, c, next_text, inner, (&mut *out, &mut *wide));
        }
    }

    /// Курсор и черта под набираемым через IME, если в поле `path` пишут (И.10в).
    /// Возвращает, на сколько сдвинуть текст влево, чтобы курсор был виден в поле
    /// шириной `[left, _, right]`.
    #[allow(clippy::too_many_arguments)]
    fn paint_caret(
        &self,
        laid: &reyvec_text::LaidOutText,
        path: &[usize],
        [left, top, right]: [f32; 3],
        color: Color,
        opacity: f32,
        scale: f32,
        out: &mut UiDraw,
    ) -> f32 {
        let shown = self.leaving.unwrap_or(self.current);
        let Some(t) = self
            .typing
            .as_ref()
            .filter(|t| t.screen == shown && t.path == path)
        else {
            return 0.0;
        };
        let stop = |i: usize| {
            laid.carets
                .iter()
                .find(|c| c.index >= i)
                .or(laid.carets.last())
                .copied()
        };
        // С набором IME курсор — внутри набора, без него — на своём месте.
        let at = t.caret + t.preedit_caret.unwrap_or(t.preedit.len());
        let Some(c) = stop(at) else {
            return 0.0;
        };
        let room = (right - left - CARET_WIDTH).max(0.0);
        let shift = (c.x - room).max(0.0);
        let x = left - shift + c.x;
        let rect = [x, top + c.top, x + CARET_WIDTH, top + c.bottom].map(|v| v * scale);
        let clip = [left, top + c.top, right, top + c.bottom + 4.0].map(|v| v * scale);
        out.caret = Some(rect);
        let block = |rect: [f32; 4]| UiQuad {
            turn: NO_TURN,
            clip,
            rect,
            color: faded(color, opacity),
            kind: QuadKind::Block {
                radius: 0.0,
                border: 0.0,
                border_color: [0.0; 4],
                gradient: None,
            },
        };
        if !t.preedit.is_empty()
            && let (Some(a), Some(b)) = (stop(t.caret), stop(t.caret + t.preedit.len()))
        {
            let y = top + a.bottom;
            out.quads.push(block(
                [left - shift + a.x, y, left - shift + b.x, y + 2.0].map(|v| v * scale),
            ));
        }
        if ((t.blink / CARET_BLINK) as u32).is_multiple_of(2) {
            out.quads.push(block(rect));
        }
        shift
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_inner(
        &self,
        tree: &TaffyTree<usize>,
        node: NodeId,
        el: &Element,
        origin: [f32; 2],
        opacity: f32,
        scale: f32,
        next_text: &mut usize,
        path: &mut Vec<usize>,
        ghost: bool,
        out: &mut UiDraw,
    ) {
        if !el.placement.visible {
            *next_text += count_text(el);
            return;
        }
        let Ok(layout) = tree.layout(node) else {
            return;
        };
        // Что видно сейчас: пока идёт `.transition`, вид где-то между старым и новым.
        let (look, text_color) = if el.anim.ready {
            (el.anim.now, el.anim.now_color)
        } else {
            (el.look, el.color)
        };
        // `.animation(…)` (И.6д): кадры поверх того, что видно сейчас.
        let (look, text_color) = model::with_motion(el, look, text_color);
        // `.enter(…)`: блок въезжает и проявляется, когда открыли экран.
        let (mut dx, mut dy, mut shown) = (0.0, 0.0, 1.0);
        if let Some((from, secs)) = look.enter {
            let k = look.enter_ease.at(el.anim.entered / secs);
            let away = (1.0 - k) * ENTER_DISTANCE;
            match from {
                model::Enter::Fade => {}
                model::Enter::Left => dx = -away,
                model::Enter::Right => dx = away,
                model::Enter::Top => dy = -away,
                model::Enter::Bottom => dy = away,
                // Растёт в `turn_since`, здесь только проявляется.
                model::Enter::Zoom => {}
            }
            shown = k;
        }
        let x = origin[0] + layout.location.x + dx + look.offset[0];
        let y = origin[1] + layout.location.y + dy + look.offset[1];
        let (w, h) = (layout.size.width, layout.size.height);
        let mut opacity = opacity * look.opacity * shown;
        if self.editor_hidden.contains(path.as_slice()) {
            opacity = 0.0;
        }
        // Тащимый блок (И.8в): на месте — бледный след, сам он рисуется под мышью.
        if !ghost
            && let Some(c) = &self.carry
            && c.moving
            && c.path == *path
        {
            self.ghost_at.set(Some((node, origin, *next_text)));
            opacity *= CARRY_TRACE;
        }
        let rect = [x * scale, y * scale, (x + w) * scale, (y + h) * scale];
        out.blocks.push(UiBlock {
            turn: NO_TURN,
            path: path.clone(),
            rect,
            opacity,
        });
        if el.interactive {
            // Тонкий ползунок ловит мышь и чуть выше и ниже себя.
            let grab = if el.bind.is_some() && h < 32.0 {
                let mid = y + h * 0.5;
                [
                    x * scale,
                    (mid - 16.0) * scale,
                    (x + w) * scale,
                    (mid + 16.0) * scale,
                ]
            } else {
                rect
            };
            out.targets.push(UiTarget {
                turn: NO_TURN,
                path: path.clone(),
                rect: grab,
                disabled: el.disabled,
                name: el.id.clone().or_else(|| first_text(el)).unwrap_or_default(),
                id: el.id.clone(),
                row: el.row,
                actions: el.actions.clone(),
                bind: el.bind.clone(),
                drag: el.drag.clone(),
                drop: el.drop.clone(),
                hotkey: el.hotkey.clone(),
                repeat: el.repeat,
                hold: el.hold,
                double: el.double.clone(),
                drag_limit: el.drag_limit,
                sound: el.press_sound.clone(),
            });
        }
        // Ползунок и переключатель без своих цветов всё равно видны.
        // Кружок и дорожка — только у полоски (`Toggle`, `Slider`); у блока с поведением
        // `.toggle` или `.choose` вид задают его стили.
        let bound = el
            .bind
            .as_ref()
            .filter(|_| el.kind == Kind::Bar)
            .map(|b| b.control);
        let background = look
            .background
            .or(bound.map(|_| Color::WHITE.with_alpha(0.2)));
        let fill = look.fill.or(bound.map(|_| Color::WHITE.with_alpha(0.8)));
        let border = look.border.map_or((0.0, [0.0; 4]), |(c, width)| {
            (width * scale, faded(c, opacity))
        });
        // Свечение и тень (И.6а) — под блоком, в его форме.
        if w > 0.0 && h > 0.0 {
            let glow = look.glow.map(|(c, size)| (c, size, [0.0, 0.0]));
            let shadow = look.shadow.map(|s| (s.color, s.blur, s.offset));
            for (c, blur, [ox, oy]) in glow.into_iter().chain(shadow) {
                if c.a <= 0.0 || opacity <= 0.0 {
                    continue;
                }
                out.quads.push(UiQuad {
                    turn: NO_TURN,
                    clip: NO_CLIP,
                    rect: [x + ox, y + oy, x + ox + w, y + oy + h].map(|v| v * scale),
                    color: faded(c, opacity),
                    kind: QuadKind::Shadow {
                        radius: look.radius * scale,
                        blur: blur * scale,
                    },
                });
            }
        }
        // Значок (И.14в2) — тот же векторный рисунок, только из библиотеки или ui/icons/.
        let icon = match &el.kind {
            Kind::Icon(spec) => self.icon(
                &self.icon_of(spec),
                if look.weight > 0.0 {
                    look.weight
                } else {
                    spec.weight
                },
            ),
            _ => None,
        };
        let shown_image = icon
            .as_ref()
            .map(|i| image::ImageUse {
                id: i.id,
                slice: 0.0,
                vector: true,
                video: false,
                fit: image::Fit::Stretch,
            })
            .or(look.image);
        let picture = shown_image.and_then(|use_| {
            // Картинки, которой нет в файлах экрана (путь из данных, Нв.1), ещё не читали:
            // дочитать к следующему кадру, как вставку из текста.
            let want = |have: bool| {
                if !have && !use_.video && icon.is_none() {
                    self.want_atom(&reyvec_text::markup::AtomKind::Image(image::path(use_.id)));
                }
            };
            if !use_.vector {
                let got = self.images.get(&use_.id).cloned();
                want(got.is_some());
                return got;
            }
            let vector = match &icon {
                Some(i) => &i.vector,
                None => {
                    let got = self.vectors.get(&use_.id);
                    want(got.is_some());
                    got?
                }
            };
            // Рамку из девяти частей режут по пикселям картинки: её не подробнее.
            let detail = if use_.slice > 0.0 { 1.0 } else { self.detail };
            let px = |v: f32| (v * scale * detail).round().clamp(1.0, 4096.0) as u32;
            let key = (use_.id, px(w), px(h));
            let mut rasters = self.rasters.borrow_mut();
            Some(
                rasters
                    .entry(key)
                    .or_insert_with(|| vector.raster(key.1, key.2))
                    .clone(),
            )
        });
        if let (Some(use_), Some(img)) = (shown_image, picture.as_ref())
            && w > 0.0
            && h > 0.0
        {
            // Значок — не плашка: нажатие мимо его линий не забирается у игры.
            if opacity > 0.0 && icon.is_none() {
                out.solid.push(rect);
            }
            let index = match out.images.iter().position(|i| i.key == img.key) {
                Some(i) => i,
                None => {
                    out.images.push(img.clone());
                    out.images.len() - 1
                }
            } as u32;
            let color = match &icon {
                Some(i) if i.tint => faded(text_color, opacity),
                _ => [1.0, 1.0, 1.0, opacity],
            };
            if use_.slice > 0.0 {
                for (r, uv) in image::nine_parts(rect, use_.slice * scale, use_.slice, img.size) {
                    out.quads.push(UiQuad {
                        turn: NO_TURN,
                        clip: NO_CLIP,
                        rect: r,
                        color,
                        kind: QuadKind::Image {
                            image: index,
                            uv,
                            radius: 0.0,
                        },
                    });
                }
            } else {
                let (rect, uv) = use_.fit.place(rect, img.size);
                out.quads.push(UiQuad {
                    turn: NO_TURN,
                    clip: NO_CLIP,
                    rect,
                    color,
                    kind: QuadKind::Image {
                        image: index,
                        uv,
                        radius: look.radius * scale,
                    },
                });
            }
        }
        if let Some(id) = look.effect
            && let Some(fx) = self.effects.get(&id)
            && w > 0.0
            && h > 0.0
        {
            // Живой фон двигается по времени видеокарты: экран не «успокоился».
            self.gpu_live.set(true);
            let (numbers, tint, unknown) = effect::resolve(&fx.spec, &look.effect_args);
            let mut notes = self.fx_notes.borrow_mut();
            let mut note = |text: String| {
                if !notes.contains(&text) {
                    notes.push(text);
                }
            };
            for u in unknown {
                note(format!("{}: настройки «{u}» у эффекта нет", fx.path));
            }
            if let Some(e) = &fx.spec_error {
                note(format!("{}: шапка эффекта: {e}", fx.path));
            }
            drop(notes);
            if opacity > 0.0 {
                out.solid.push(rect);
            }
            let index = match out.effects.iter().position(|e| e.key == fx.key) {
                Some(i) => i,
                None => {
                    out.effects.push(fx.clone());
                    out.effects.len() - 1
                }
            } as u32;
            out.quads.push(UiQuad {
                turn: NO_TURN,
                clip: NO_CLIP,
                rect,
                color: [1.0, 1.0, 1.0, opacity],
                kind: QuadKind::Effect {
                    effect: index,
                    radius: look.radius * scale,
                    numbers,
                    tint,
                },
            });
        }
        if (background.is_some() || border.0 > 0.0) && w > 0.0 && h > 0.0 {
            if opacity > 0.0 {
                out.solid.push(rect);
            }
            let gradient = match (look.gradient, background) {
                (Some((end, angle)), Some(_)) => Some((faded(end, opacity), angle.to_radians())),
                _ => None,
            };
            out.quads.push(UiQuad {
                turn: NO_TURN,
                clip: NO_CLIP,
                rect,
                color: background.map_or([0.0; 4], |c| faded(c, opacity)),
                kind: QuadKind::Block {
                    radius: look.radius * scale,
                    border: border.0,
                    border_color: border.1,
                    gradient,
                },
            });
        }
        if let (Kind::Bar, Some(fill)) = (&el.kind, fill)
            && look.value > 0.0
            && w > 0.0
            && h > 0.0
        {
            let r = [x, y, x + w * look.value, y + h];
            out.quads.push(UiQuad {
                turn: NO_TURN,
                clip: NO_CLIP,
                rect: r.map(|v| v * scale),
                color: faded(fill, opacity),
                kind: QuadKind::Block {
                    radius: look.radius.min(w * look.value * 0.5) * scale,
                    border: 0.0,
                    border_color: [0.0; 4],
                    gradient: look
                        .fill_gradient
                        .map(|(end, angle)| (faded(end, opacity), angle.to_radians())),
                },
            });
        }
        if let Some(control) = bound.filter(|c| *c != model::Control::Field)
            && w > 0.0
            && h > 0.0
        {
            let v = look.value;
            // Кружок переключателя — внутри дорожки, ползунка — больше её, на конце
            // заполнения.
            let (d, cx) = match control {
                model::Control::Toggle
                | model::Control::Field
                | model::Control::Choose
                | model::Control::Expand => {
                    let d = (h - 6.0).max(2.0);
                    (d, x + 3.0 + d * 0.5 + v * (w - 6.0 - d).max(0.0))
                }
                model::Control::Slider { .. } => ((h * 2.5).max(20.0), x + v * w),
            };
            let cy = y + h * 0.5;
            let knob = look.knob.unwrap_or(Color::WHITE);
            out.quads.push(UiQuad {
                turn: NO_TURN,
                clip: NO_CLIP,
                rect: [cx - d * 0.5, cy - d * 0.5, cx + d * 0.5, cy + d * 0.5].map(|v| v * scale),
                color: faded(knob, opacity),
                kind: QuadKind::Block {
                    radius: d * 0.5 * scale,
                    border: 0.0,
                    border_color: [0.0; 4],
                    gradient: None,
                },
            });
        }
        if let Kind::Text(spec) = &el.kind {
            let id = self.text_ids[*next_text];
            *next_text += 1;
            if let Some(laid) = self.text.get(id) {
                let mut color = faded(text_color, opacity);
                let mut left = x + layout.padding.left;
                // Блок шире своих строк (`.width(fill)`): строки по `.text_align`.
                if el.field.is_none() {
                    let room = w - layout.padding.left - layout.padding.right - laid.size().0;
                    left += room.max(0.0)
                        * match spec.align {
                            model::TextAlign::Center => 0.5,
                            model::TextAlign::Right => 1.0,
                            _ => 0.0,
                        };
                }
                let top = y + layout.padding.top;
                let mut clip = NO_CLIP;
                if let Some(f) = &el.field {
                    let right = x + w - layout.padding.right;
                    clip = [left, y, right, y + h].map(|v| v * scale);
                    if f.hinted {
                        color[3] *= FIELD_HINT;
                    }
                    left -= self.paint_caret(
                        laid,
                        path,
                        [left, top, right],
                        text_color,
                        opacity,
                        scale,
                        out,
                    );
                    out.fields.push(UiFieldAt {
                        path: path.clone(),
                        left: left * scale,
                        scale,
                        text: id,
                    });
                }
                // Ссылки (ТК.8): буквы одной ссылки в одной строке — место для мыши и
                // клавиш, как у кнопки; путь — путь текста и номер цели после `LINK_PATH`.
                let hovered = self
                    .hover
                    .iter()
                    .chain(&self.pressed)
                    .filter(|p| p.len() == path.len() + 1 && p.starts_with(path))
                    .filter_map(|p| p.last()?.checked_sub(LINK_PATH))
                    .map(|l| l as u32)
                    .collect::<Vec<u32>>();
                for (link, [l, t, r, b]) in link_rects(&laid.glyphs) {
                    let mut at = path.clone();
                    at.push(LINK_PATH + link as usize);
                    let target = reyvec_text::markup::link_target(link).unwrap_or_default();
                    out.targets.push(UiTarget {
                        turn: NO_TURN,
                        path: at,
                        rect: [
                            (left + l) * scale,
                            (top - t) * scale,
                            (left + r) * scale,
                            (top - b) * scale,
                        ],
                        disabled: el.disabled,
                        name: target.clone(),
                        // Скрипт экрана слышит ссылку по её цели: `ui.on_click("меч", …)`.
                        id: Some(target.clone()),
                        row: el.row,
                        actions: self.link_actions(&target),
                        bind: None,
                        drag: None,
                        drop: None,
                        hotkey: None,
                        repeat: None,
                        hold: None,
                        double: None,
                        drag_limit: model::DragLimit::default(),
                        sound: None,
                    });
                }
                // Цвет ссылок (`.link_color`), если у куска нет своего `{color}`;
                // наведённая — светлее.
                let link_color = el.text_fx.link_color;
                let lit = |paint: reyvec_text::Paint, c: [f32; 4]| match paint.link {
                    Some(l) => {
                        let c = match link_color {
                            Some(k) if paint.color.is_none() => [k.r, k.g, k.b, k.a * c[3]],
                            _ => c,
                        };
                        if hovered.contains(&l) { lighter(c) } else { c }
                    }
                    None => c,
                };
                // Под буквами — свечение, тень и обводки (ТК.2), слой за слоем по всей
                // строке, чтобы обводка следующей буквы не ложилась на предыдущую.
                let mut layers = text_layers(&el.text_fx, opacity);
                let fill = layers.len();
                layers.push(GlyphLayer {
                    color,
                    offset: [0.0; 2],
                    grow: 0.0,
                    soft: 0.0,
                });
                for (n, layer) in layers.iter().enumerate() {
                    // Подчёркивание и зачёркивание — вместе с самими буквами.
                    if n == fill {
                        // Ненапечатанное (`{typed}`, ТК.6) разложено, но не рисуется.
                        for rule in laid.rules.iter().filter(|r| {
                            // `.link_line(false)`: черты под ссылками нет.
                            r.paint.alpha > 0.0
                                && !(el.text_fx.link_plain && r.paint.link.is_some())
                        }) {
                            let [l, t, r, b] = rule.rect;
                            let c = lit(rule.paint, painted(layer.color, rule.paint));
                            // Рамка `{cap}` (ТК.5): обводка цветом букв, внутри чуть темнее.
                            let kind = if rule.paint.cap {
                                QuadKind::Block {
                                    radius: CAP_RADIUS * scale,
                                    border: CAP_BORDER * scale,
                                    border_color: c,
                                    gradient: None,
                                }
                            } else {
                                QuadKind::Block {
                                    radius: 0.0,
                                    border: 0.0,
                                    border_color: [0.0; 4],
                                    gradient: None,
                                }
                            };
                            out.quads.push(UiQuad {
                                turn: NO_TURN,
                                clip,
                                rect: [
                                    (left + l) * scale,
                                    (top - t) * scale,
                                    (left + r) * scale,
                                    (top - b) * scale,
                                ],
                                color: if rule.paint.cap {
                                    [c[0], c[1], c[2], c[3] * CAP_FILL]
                                } else {
                                    c
                                },
                                kind,
                            });
                        }
                        // Значки и картинки в строке (ТК.5).
                        for atom in laid.atoms.iter().filter(|a| a.paint.alpha > 0.0) {
                            let [l, t, r, b] = atom.rect;
                            let rect = [
                                (left + l) * scale,
                                (top - t) * scale,
                                (left + r) * scale,
                                (top - b) * scale,
                            ];
                            self.push_atom(atom, rect, painted(layer.color, atom.paint), clip, out);
                        }
                    }
                    for g in laid.glyphs.iter().filter(|g| g.paint.alpha > 0.0) {
                        let [l, t, r, b] = g.rect;
                        let [u0, v0, u1, v1] = g.uv;
                        // Пикселей экрана 1920×1080 на пиксель атласа у этой буквы.
                        let k = if u1 > u0 { (r - l) / (u1 - u0) } else { 0.0 };
                        if k <= 0.0 && (layer.grow > 0.0 || layer.soft > 0.0) {
                            continue;
                        }
                        // Обводка и свечение — внутри запаса картинки буквы: в атласе
                        // буквы стоят вплотную, и место за запасом — уже соседняя буква
                        // (её поле давало зазубрины обводки и полосы свечения).
                        let (grow, soft) = layer.in_atlas(k);
                        let [mut dx, mut dy] = layer.offset;
                        // Эффект по буквам (ТК.7): разложенная буква сдвигается,
                        // растёт или меняет цвет; обводка и тень идут за ней.
                        let mut paint = g.paint;
                        let mut grown = 0.0;
                        // Свой эффект шейдером (ТК.7б): у самой буквы — программа из
                        // `ui/fx`, её считает видеокарта по времени и номеру буквы.
                        let mut effect = None;
                        if let Some(reyvec_text::fx::LetterFx {
                            kind: reyvec_text::fx::FxKind::Shader(id),
                            ..
                        }) = g.paint.fx
                        {
                            self.gpu_live.set(true);
                            if n == fill
                                && let Some(name) = reyvec_text::fx::shader_name(id)
                            {
                                let path = reyvec_text::fx::shader_path(&name);
                                match self.effects.get(&image::intern(&path)) {
                                    Some(fx) => {
                                        let i = match out
                                            .effects
                                            .iter()
                                            .position(|e| e.key == fx.key)
                                        {
                                            Some(i) => i,
                                            None => {
                                                out.effects.push(fx.clone());
                                                out.effects.len() - 1
                                            }
                                        };
                                        effect = Some(i as u32);
                                    }
                                    None => {
                                        self.want_atom(&reyvec_text::markup::AtomKind::Image(path))
                                    }
                                }
                            }
                        } else if let Some(fx) = g.paint.fx {
                            self.fx_live.set(true);
                            let em = g.em.max(1e-3);
                            let now = fx.at(l / em, g.seq, self.text_time);
                            dx += now.shift[0] * em;
                            dy -= now.shift[1] * em;
                            paint.alpha *= now.alpha;
                            if now.color.is_some() {
                                paint.color = now.color;
                            }
                            grown = now.scale - 1.0;
                        }
                        // Увеличение вокруг середины буквы, в единицах блока.
                        let gx = (r - l) * 0.5 * grown;
                        let gy = (t - b) * 0.5 * grown;
                        // Буквы разложены с y вверх от верха блока: на экране y вниз.
                        out.quads.push(UiQuad {
                            turn: NO_TURN,
                            clip,
                            rect: [
                                (left + l - gx + dx) * scale,
                                (top - t - gy + dy) * scale,
                                (left + r + gx + dx) * scale,
                                (top - b + gy + dy) * scale,
                            ],
                            // Свой цвет куска из разметки — только у самих букв; у
                            // обводки и тени своя краска, прозрачность — общая.
                            color: if n == fill {
                                lit(paint, painted(layer.color, paint))
                            } else {
                                let mut c = layer.color;
                                c[3] *= paint.alpha;
                                c
                            },
                            kind: QuadKind::Glyph {
                                uv: [u0, v0, u1, v1],
                                grow,
                                soft,
                                skew: [g.skew, (top - g.baseline + dy) * scale],
                                effect,
                                index: g.seq,
                            },
                        });
                    }
                }
            }
        }
        let Ok(children) = tree.children(node) else {
            return;
        };
        // Прокрутка (И.8б): дети сдвинуты вверх на прокрученное и видны только внутри.
        let scrolled = if matches!(el.kind, Kind::Scroll) {
            let bottom = children
                .iter()
                .filter_map(|c| tree.layout(*c).ok())
                .map(|l| l.location.y + l.size.height)
                .fold(0.0_f32, f32::max)
                + layout.padding.bottom;
            let max = (bottom - h).max(0.0);
            let shown = self.leaving.unwrap_or(self.current);
            let at = self
                .scroll
                .get(&(shown, path.clone()))
                .copied()
                .unwrap_or(0.0)
                .min(max);
            out.scrolls.push(UiScroll {
                path: path.clone(),
                rect,
                max,
                at,
            });
            Some((at, out.quads.len(), out.targets.len(), out.solid.len()))
        } else {
            None
        };
        let inner = [x, y - scrolled.map_or(0.0, |s| s.0)];
        if el.children.iter().any(|c| c.look.z != 0.0) {
            // `.z` (Вт.13): соседи по возрастанию z, равные — по порядку. Номера текстов
            // у каждого — свои, как без перестановки.
            let mut first = Vec::with_capacity(el.children.len());
            let mut at = *next_text;
            for c in &el.children {
                first.push(at);
                at += count_text(c);
            }
            let mut order: Vec<usize> = (0..el.children.len()).collect();
            order.sort_by(|a, b| el.children[*a].look.z.total_cmp(&el.children[*b].look.z));
            for i in order {
                let (Some(child), Some(c)) = (children.get(i), el.children.get(i)) else {
                    continue;
                };
                let mut n = first[i];
                path.push(i);
                self.paint(
                    tree, *child, c, inner, opacity, scale, &mut n, path, ghost, out,
                );
                path.pop();
            }
            *next_text = at;
        } else {
            for (i, (child, el)) in children.into_iter().zip(&el.children).enumerate() {
                path.push(i);
                self.paint(
                    tree, child, el, inner, opacity, scale, next_text, path, ghost, out,
                );
                path.pop();
            }
        }
        if let Some((_, q0, t0, s0)) = scrolled {
            clip_since(out, q0, t0, s0, rect);
        }
    }
}

/// Подсказка `.tip` (Вз.3б): через сколько секунд наведения появляется, размер букв,
/// наибольшая ширина, поля, скругление, зазор до блока (пиксели экрана 1920×1080) и фон.
const TIP_SECS: f32 = 0.6;
const TIP_FONT: f32 = 18.0;
const TIP_WIDTH: f32 = 360.0;
const TIP_PAD: f32 = 8.0;
const TIP_RADIUS: f32 = 6.0;
const TIP_GAP: f32 = 6.0;
const TIP_BACK: [f32; 4] = [0.02, 0.02, 0.03, 0.96];
/// Тонкая рамка: на тёмном экране без неё пузырь сливается с фоном.
const TIP_BORDER: [f32; 4] = [0.2, 0.2, 0.22, 1.0];

/// Полоса у края прокрутки, где тащимый блок её крутит, и наибольшая скорость
/// (пиксели экрана 1920×1080 и в секунду).
const EDGE_BAND: f32 = 60.0;
const EDGE_SPEED: f32 = 900.0;

/// Сколько раз раскладка пробует перенести длинные тексты (И.10б) и уже какой ширины
/// текст не переносится (пиксели экрана 1920×1080).
const WRAP_PASSES: usize = 3;

/// Ширины текста для раскладки (Вт.13): сейчас, без переносов, самое длинное слово.
#[derive(Clone, Copy, Default)]
struct TextFit {
    size: (f32, f32),
    natural: f32,
    word: f32,
}
const WRAP_MIN: f32 = 24.0;

/// Прозрачность следа тащимого блока на его месте и самого блока под мышью (И.8в).
const CARRY_TRACE: f32 = 0.35;
const CARRY_GHOST: f32 = 0.9;

/// Насколько прозрачен блок `.follow(…, behind: dim)` над предметом за стеной (И.9б).
const FOLLOW_DIM: f32 = 0.35;

/// Список рисования `laid` с блоками над предметами мира (И.9), поставленными над их
/// точками; блоки без точки убраны.
fn place(laid: &UiDraw, points: &std::collections::HashMap<String, ([f32; 2], bool)>) -> UiDraw {
    let mut out = laid.clone();
    let mut gone = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for f in &laid.follows {
        let point = points
            .get(&f.path)
            .filter(|(_, seen)| *seen || f.behind != model::Behind::Hide);
        let Some(&(p, seen)) = point else {
            gone.0.push(f.quads.clone());
            gone.1.push(f.targets.clone());
            gone.2.push(f.blocks.clone());
            gone.3.push(f.solid.clone());
            continue;
        };
        let [dx, dy] = [p[0] - f.anchor[0], p[1] - f.anchor[1]];
        let shift = |r: &mut [f32; 4]| {
            r[0] += dx;
            r[1] += dy;
            r[2] += dx;
            r[3] += dy;
        };
        let dim = !seen && f.behind == model::Behind::Dim;
        for q in &mut out.quads[f.quads.clone()] {
            shift(&mut q.rect);
            shift_turn(&mut q.turn, [dx, dy]);
            // Строка наклонных букв `{i}` — в пикселях окна: едет вместе с плашкой.
            if let QuadKind::Glyph { skew, .. } = &mut q.kind {
                skew[1] += dy;
            }
            if dim {
                q.color[3] *= FOLLOW_DIM;
            }
            if q.clip != NO_CLIP {
                shift(&mut q.clip);
            }
        }
        out.targets[f.targets.clone()].iter_mut().for_each(|t| {
            shift(&mut t.rect);
            shift_turn(&mut t.turn, [dx, dy]);
        });
        out.blocks[f.blocks.clone()].iter_mut().for_each(|b| {
            shift(&mut b.rect);
            shift_turn(&mut b.turn, [dx, dy]);
        });
        out.solid[f.solid.clone()].iter_mut().for_each(shift);
    }
    fn keep<T>(v: &mut Vec<T>, gone: &[std::ops::Range<usize>]) {
        if gone.is_empty() {
            return;
        }
        let mut i = 0;
        v.retain(|_| {
            let k = !gone.iter().any(|r| r.contains(&i));
            i += 1;
            k
        });
    }
    keep(&mut out.quads, &gone.0);
    keep(&mut out.targets, &gone.1);
    keep(&mut out.blocks, &gone.2);
    keep(&mut out.solid, &gone.3);
    out
}

/// Блок по пути от корня.
fn element_at<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
    path.iter().try_fold(root, |el, &i| el.children.get(i))
}

/// Сколько пикселей экрана 1920×1080 прокручивает один щелчок колеса.
const WHEEL_STEP: f32 = 60.0;

/// Общая часть двух прямоугольников (может выйти пустой: левый край правее правого).
fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Всё нарисованное начиная с `q0`, `t0`, `s0` видно только внутри `clip`: что целиком
/// снаружи, не рисуется вовсе (длинный список рисует только видимые ячейки), кнопки
/// ловят мышь только видимой частью.
/// `.rotate` блока (И.11ж): всё, что блок нарисовал с отметок `(квадраты, цели, блоки,
/// сплошные)`, поворачивается вокруг его середины. Вложенные повороты складываются.
fn turn_since(el: &Element, path: &[usize], out: &mut UiDraw, from: (usize, usize, usize, usize)) {
    let (q0, t0, b0, s0) = from;
    let look = if el.anim.ready { el.anim.now } else { el.look };
    let (look, _) = model::with_motion(el, look, el.color);
    let degrees = look.rotate;
    // `.scale` и появление `.enter(zoom)` — увеличение вокруг середины (АН.1).
    let mut grow = look.scale;
    if let Some((model::Enter::Zoom, secs)) = look.enter {
        grow *= ENTER_ZOOM + (1.0 - ENTER_ZOOM) * look.enter_ease.at(el.anim.entered / secs);
    }
    if degrees.abs() < 1e-4 && (grow - 1.0).abs() < 1e-4 {
        return;
    }
    let Some(own) = out.blocks.get(b0).filter(|b| b.path == path) else {
        return;
    };
    let r = own.rect;
    let turn = turn_scale_about(degrees, grow, [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5]);
    for q in &mut out.quads[q0..] {
        q.turn = turn_then(q.turn, turn);
    }
    for t in &mut out.targets[t0..] {
        t.turn = turn_then(t.turn, turn);
    }
    for b in &mut out.blocks[b0..] {
        b.turn = turn_then(b.turn, turn);
    }
    for r in &mut out.solid[s0..] {
        *r = turned_bounds(turn, *r);
    }
}

/// Сдвиг повёрнутого: прямоугольник сдвигается на `d` до поворота, а поворот
/// поправляется так, чтобы на окне всё ушло ровно на `d`.
fn shift_turn(t: &mut Turn, d: [f32; 2]) {
    if *t == NO_TURN {
        return;
    }
    let r = [t[0] * d[0] - t[1] * d[1], t[1] * d[0] + t[0] * d[1]];
    t[2] += d[0] - r[0];
    t[3] += d[1] - r[1];
}

fn clip_since(out: &mut UiDraw, q0: usize, t0: usize, s0: usize, clip: [f32; 4]) {
    let tail = out.quads.split_off(q0);
    out.quads.extend(tail.into_iter().filter_map(|mut q| {
        q.clip = intersect(q.clip, clip);
        let grow = match q.kind {
            QuadKind::Shadow { blur, .. } => blur + 1.0,
            QuadKind::Block { .. } => 1.0,
            _ => 0.0,
        };
        let bounds = [
            q.rect[0] - grow,
            q.rect[1] - grow,
            q.rect[2] + grow,
            q.rect[3] + grow,
        ];
        overlaps(bounds, q.clip).then_some(q)
    }));
    for t in &mut out.targets[t0..] {
        t.rect = intersect(t.rect, clip);
    }
    let tail = out.solid.split_off(s0);
    out.solid.extend(
        tail.into_iter()
            .map(|r| intersect(r, clip))
            .filter(|r| r[0] < r[2] && r[1] < r[3]),
    );
}

/// Состояния от мыши и клавиш снимаются; `checked` у блоков с `.toggle` и `selected`
/// у блоков с `.choose` ставятся по данным игры (МЭ.1, МЭ.2).
fn clear_dynamic(el: &mut Element, data: &UiData) {
    el.dynamic = 0;
    if let Some(b) = &el.bind {
        el.dynamic |= match b.control {
            model::Control::Toggle
                if el.kind != Kind::Bar
                    && matches!(data.get(&b.path), Some(syntax::Value::Name(n)) if n == "true") =>
            {
                model::CHECKED
            }
            model::Control::Expand if matches!(data.get(&b.path), Some(syntax::Value::Name(n)) if n == "true") => {
                model::OPEN
            }
            model::Control::Choose => match (&b.choice, data.get(&b.path)) {
                (Some(want), Some(now))
                    if data::compute(want, el.pos, data)
                        .is_ok_and(|w| data::show(&choice_value(w)) == data::show(now)) =>
                {
                    model::SELECTED
                }
                _ => 0,
            },
            _ => 0,
        };
    }
    for c in &mut el.children {
        clear_dynamic(c, data);
    }
}

/// Значение выбора для данных: слово, кроме `true`/`false`, — текст.
fn choice_value(v: syntax::Value) -> syntax::Value {
    match v {
        syntax::Value::Name(n) if n != "true" && n != "false" => syntax::Value::Text(n),
        v => v,
    }
}

/// Готовый значок: номер для картинок под размер, рисунок и красить ли его цветом букв.
/// Что прочитано из файла папки `ui/`: картинка, рисунок или фон по пути, свой значок по имени.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Carried {
    Image(image::ImageId),
    Icon(String),
}

/// Отметка файла: время правки и длина (`None` — файла нет).
type FileStamp = (std::time::SystemTime, u64);

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Clone)]
struct IconDrawing {
    id: image::ImageId,
    vector: std::sync::Arc<image::UiVector>,
    tint: bool,
}

/// Имена значков `Icon("…")` в блоке и внутри, с местом в файле, без повторов.
fn icon_names(el: &Element, out: &mut Vec<(String, Pos)>) {
    if let Kind::Icon(spec) = &el.kind
        && spec.from.is_none()
        && !out.iter().any(|(n, _)| *n == spec.name)
    {
        out.push((spec.name.clone(), el.pos));
    }
    for (kind, pos) in text_atoms(el) {
        if let reyvec_text::markup::AtomKind::Icon(n) = kind
            && !out.iter().any(|(m, _)| *m == n)
        {
            out.push((n, pos));
        }
    }
    for c in &el.children {
        icon_names(c, out);
    }
}

/// Ролики из модификаторов блока и всего внутри (с состояниями): путь и `loop`.
type VideoAt = (String, image::VideoUse, Pos);

fn video_uses(el: &Element, out: &mut Vec<VideoAt>) {
    fn value(v: &syntax::Value, pos: Pos, out: &mut Vec<VideoAt>) {
        match v {
            syntax::Value::Call(f, list) => {
                if let (
                    "video",
                    Some(syntax::Arg {
                        value: syntax::Value::Text(p),
                        ..
                    }),
                ) = (f.as_str(), list.first())
                    && !out.iter().any(|(q, ..)| q == p)
                {
                    let looped = list[1..].iter().any(|a| {
                        a.name.as_deref() == Some("loop")
                            && matches!(&a.value, syntax::Value::Name(v) if v == "true")
                    });
                    out.push((p.clone(), image::VideoUse { looped }, pos));
                }
                for a in list {
                    value(&a.value, a.pos, out);
                }
            }
            syntax::Value::If(_, a, b) => {
                value(a, pos, out);
                value(b, pos, out);
            }
            _ => {}
        }
    }
    fn modifier(m: &syntax::Modifier, out: &mut Vec<VideoAt>) {
        for a in &m.args {
            value(&a.value, a.pos, out);
        }
        for i in m.inner.iter().flatten() {
            modifier(i, out);
        }
    }
    for step in &el.script {
        match step {
            model::Step::Mod(m, _) => modifier(m, out),
            model::Step::Args(a, _) => {
                for x in a {
                    value(&x.value, x.pos, out);
                }
            }
        }
    }
    for c in &el.children {
        video_uses(c, out);
    }
}

/// Пути картинок из модификаторов блока и всего внутри (с состояниями), с местом в файле.
fn image_paths(el: &Element, out: &mut Vec<(String, Pos)>) {
    fn args(list: &[syntax::Arg], out: &mut Vec<(String, Pos)>) {
        for a in list {
            value(&a.value, a.pos, out);
        }
    }
    fn value(v: &syntax::Value, pos: Pos, out: &mut Vec<(String, Pos)>) {
        match v {
            syntax::Value::Call(f, list) => {
                if let (
                    "image" | "frame" | "shape" | "shader",
                    Some(syntax::Arg {
                        value: syntax::Value::Text(p),
                        ..
                    }),
                ) = (f.as_str(), list.first())
                    && !out.iter().any(|(q, _)| q == p)
                {
                    out.push((p.clone(), pos));
                }
                args(list, out);
            }
            syntax::Value::If(_, a, b) => {
                value(a, pos, out);
                value(b, pos, out);
            }
            _ => {}
        }
    }
    fn modifier(m: &syntax::Modifier, out: &mut Vec<(String, Pos)>) {
        args(&m.args, out);
        for i in m.inner.iter().flatten() {
            modifier(i, out);
        }
    }
    for step in &el.script {
        match step {
            model::Step::Mod(m, _) => modifier(m, out),
            model::Step::Args(a, _) => args(a, out),
        }
    }
    // Картинки в строке (`{image=…}`, ТК.5).
    for (kind, pos) in text_atoms(el) {
        if let reyvec_text::markup::AtomKind::Image(p) = kind
            && !out.iter().any(|(q, _)| *q == p)
        {
            out.push((p, pos));
        }
    }
    for c in &el.children {
        image_paths(c, out);
    }
}

/// Вставки (`{icon=…}`, `{image=…}`, ТК.5) в тексте блока, если он не поле ввода и
/// написан в файле. Текст с данными игры (`"\(story.say.text)"`) меняется во время игры:
/// его вставки экран дочитывает сам, когда их впервые рисует (`want_atom`).
fn text_atoms(el: &Element) -> Vec<(reyvec_text::markup::AtomKind, Pos)> {
    match &el.kind {
        Kind::Text(spec)
            if el.field.is_none() && spec.parts.is_none() && spec.text.contains('{') =>
        {
            reyvec_text::markup::parse_lenient(&spec.text)
                .atoms
                .into_iter()
                .map(|a| (a.kind, el.pos))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn first_text(el: &Element) -> Option<String> {
    if let Kind::Text(t) = &el.kind {
        return Some(t.text.clone());
    }
    el.children.iter().find_map(first_text)
}

/// Текст ошибки чтения. Для пути с полки движка (`engine:/…`) называет и место на диске:
/// по самому пути не видно, где движок искал файл.
fn read_error(written: &str, on_disk: &Path, e: &std::io::Error) -> String {
    // Самое частое — словами: Windows ответила бы по-английски.
    let why = if e.kind() == std::io::ErrorKind::NotFound {
        "такого файла нет".to_owned()
    } else {
        e.to_string()
    };
    if reyvec_files::is_engine(written) {
        format!("{why} (искал в {})", on_disk.display())
    } else {
        why
    }
}

/// Приставка системных тем в `head`: `theme("system:forge")` (И.14г).
pub const SYSTEM: &str = "system:";

/// Системная библиотека элементов (Б.1): `piece Имя(…) { … }` для всех игр. Свой
/// элемент проекта с тем же именем (`ui/library/*.rui`) главнее.
pub const SYSTEM_LIBRARY: &str = include_str!("../../../engine-content/ui/library.rui");
/// Готовые движения движка (АН.1): `animation pulse`, `shake`, `float`, `swing`.
pub const SYSTEM_MOTIONS: &str = include_str!("../../../engine-content/ui/motions.rui");
/// Типы текста движка (H1, H2, H3, абзац, мелкий, подпись): `Text("…").look(h1)`.
pub const SYSTEM_TEXT_TYPES: &str = include_str!("../../../engine-content/ui/text-types.rui");
/// Слова типов текста по порядку и их подписи.
pub const TEXT_TYPES: [(&str, &str); 6] = [
    ("h1", "Заголовок 1"),
    ("h2", "Заголовок 2"),
    ("h3", "Заголовок 3"),
    ("p", "Текст"),
    ("small", "Мелкий"),
    ("caption", "Подпись"),
];
/// Имена готовых движений: для панели «Движение» редактора.
pub const MOTION_PRESETS: [&str; 4] = ["pulse", "shake", "float", "swing"];

/// Элемент системной библиотеки для редактора: имя, подсказка (первая строка
/// комментария над ним), вставка (строка `// вставка: …` или вызов с параметрами по
/// именам) и весь текст объявления с комментариями — для «Сделать своим».
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryPiece {
    pub name: String,
    pub hint: String,
    pub call: String,
    pub text: String,
}

/// Элементы системной библиотеки по порядку в файле.
pub fn system_pieces() -> Vec<LibraryPiece> {
    library_pieces(SYSTEM_LIBRARY)
}

/// Элементы файла библиотеки `src` (объявление кончается строкой `}` с начала строки).
pub fn library_pieces(src: &str) -> Vec<LibraryPiece> {
    let decls: std::collections::HashMap<String, syntax::PieceDecl> = syntax::parse(src)
        .map(|d| d.pieces.into_iter().map(|p| (p.name.clone(), p)).collect())
        .unwrap_or_default();
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some(rest) = lines[i].strip_prefix("piece ") else {
            i += 1;
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let mut top = i;
        while top > 0 && lines[top - 1].starts_with("//") {
            top -= 1;
        }
        let mut end = i;
        while end + 1 < lines.len() && lines[end] != "}" {
            end += 1;
        }
        let notes: Vec<&str> = lines[top..i]
            .iter()
            .map(|l| l.trim_start_matches('/').trim())
            .collect();
        let hint = notes
            .iter()
            .find(|l| !l.is_empty() && !l.starts_with("вставка:"))
            .map(|l| (*l).to_owned())
            .unwrap_or_default();
        let call = notes
            .iter()
            .find_map(|l| l.strip_prefix("вставка:"))
            .map(|l| l.trim().to_owned())
            .or_else(|| {
                let d = decls.get(&name)?;
                let args: Vec<String> = d
                    .params
                    .iter()
                    .filter(|p| p.default.is_none())
                    .map(|p| {
                        if p.bind {
                            format!("${}", p.name)
                        } else {
                            format!("\"{}\"", p.name)
                        }
                    })
                    .collect();
                Some(format!("{name}({})", args.join(", ")))
            })
            .unwrap_or_else(|| format!("{name}()"));
        out.push(LibraryPiece {
            name,
            hint,
            call,
            text: lines[top..=end].join("\n"),
        });
        i = end + 1;
    }
    out
}

/// Свои файлы библиотеки проекта: `library/*.rui` в папке экранов `dir`, по имени.
fn own_library(dir: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir.join("library")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = read
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "rui"))
        .map(|e| format!("library/{}", e.file_name().to_string_lossy()))
        .collect();
    out.sort();
    out
}

/// Системные темы: имя и текст. Каждая задаёт переменные и базовые стили всех видов
/// блоков; тема проекта может взять любую за образец.
pub const SYSTEM_THEMES: &[(&str, &str)] = &[
    ("forge", include_str!("../themes/forge.ruit")),
    ("light", include_str!("../themes/light.ruit")),
];

/// Роли экранов в тексте `.rui` без сборки экранов (для проверок редактора и сюжета):
/// имя экрана и роль из `.role(…)`. Ошибка — текст не разбирается или роль записана
/// неверно.
pub fn screen_roles(src: &str) -> Result<Vec<(String, String)>, UiError> {
    let doc = syntax::parse(src)?;
    let mut out = Vec::new();
    for s in &doc.screens {
        if let Some(r) = model::role_of(&s.modifiers)? {
            out.push((s.name.clone(), r));
        }
    }
    Ok(out)
}

/// Виды блоков языка `.rui` (`Column`, `Rect`…): для подсказок редактора.
pub fn block_kinds() -> &'static [&'static str] {
    model::KINDS
}

/// Имена модификаторов языка `.rui` (`padding`, `hover`…): для подсказок редактора.
pub fn modifier_names() -> &'static [&'static str] {
    model::MODIFIERS
}

/// Текст системной темы по имени (без приставки `system:`).
pub fn system_theme(name: &str) -> Option<&'static str> {
    SYSTEM_THEMES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| *t)
}

/// Расширения файлов интерфейса (И.14г): экраны `.rui`, темы `.ruit`, стили `.ruis`.
/// Старые темы и стили в `.rui` читаются, как раньше.
pub const EXTENSIONS: [&str; 3] = ["rui", "ruit", "ruis"];

/// Файл, на который указывает путь из `head` (`theme("…")`, `styles("…")`) экрана в
/// папке `dir`, — тот же поиск, что при чтении экрана. `None` — тема или стили с полки
/// движка (`system:…`): своего файла у них нет. Редактор открывает его по Ctrl+щелчку.
pub fn head_file(dir: &Path, path: &str) -> Option<PathBuf> {
    (!path.starts_with(SYSTEM)).then(|| rui_path(dir, path))
}

/// Путь из `head` к файлу: с расширением — как есть, без него — первый, что есть на
/// диске, из `.ruit`, `.ruis`, `.rui` (нет ни одного — `.rui`, ошибку скажет чтение).
fn rui_path(dir: &Path, path: &str) -> PathBuf {
    if has_ext(path) {
        return reyvec_files::path_of(Some(dir), path);
    }
    ["ruit", "ruis"]
        .iter()
        .map(|e| reyvec_files::path_of(Some(dir), &format!("{path}.{e}")))
        .find(|p| p.is_file())
        .unwrap_or_else(|| reyvec_files::path_of(Some(dir), &format!("{path}.rui")))
}

fn has_ext(path: &str) -> bool {
    EXTENSIONS.iter().any(|e| path.ends_with(&format!(".{e}")))
}

fn with_rui(path: &str) -> String {
    if has_ext(path) || path.starts_with(SYSTEM) {
        path.to_owned()
    } else {
        format!("{path}.rui")
    }
}

fn explain(el: &Element, depth: usize, out: &mut String) {
    use std::fmt::Write;
    let pad = "  ".repeat(depth);
    let classes: String = el.classes.iter().map(|c| format!(".{c}")).collect();
    let _ = writeln!(
        out,
        "{pad}{}{classes} (строка {})",
        el.type_name, el.pos.line
    );
    for (name, from) in &el.origins {
        let _ = writeln!(out, "{pad}  .{name} ← {from}");
    }
    for c in &el.children {
        explain(c, depth + 1, out);
    }
}

/// На сколько пикселей экрана 1920×1080 блок с `.enter(right)` отъезжает в начале.
const ENTER_DISTANCE: f32 = 80.0;
/// С какой доли размера вырастает блок с `.enter(zoom)` (АН.1).
const ENTER_ZOOM: f32 = 0.85;

/// Значение ползунка: в пределах и на шаге (`step` 0 — без шагов).
fn snap(v: f32, from: f32, to: f32, step: f32) -> f32 {
    let v = if step > 0.0 {
        from + ((v - from) / step).round() * step
    } else {
        v
    };
    // Шаг 0.1 в числах с плавающей точкой даёт 0.30000001: округляем до миллионных.
    ((v.clamp(from, to)) * 1e6).round() / 1e6
}

/// Слой букв: сама буква или её обводка, тень, свечение (ТК.2). Сдвиг, толщина и
/// размытие — в пикселях экрана 1920×1080.
struct GlyphLayer {
    color: [f32; 4],
    offset: [f32; 2],
    grow: f32,
    soft: f32,
}

impl GlyphLayer {
    /// Толщина и размытие в пикселях атласа при `k` пикселях экрана на пиксель атласа.
    /// Поле знает расстояния только на [`reyvec_text::MAX_GROW`] от края: что шире,
    /// урезается (сначала размытие).
    fn in_atlas(&self, k: f32) -> (f32, f32) {
        if k <= 0.0 {
            return (0.0, 0.0);
        }
        let room = reyvec_text::MAX_GROW - 0.5;
        let grow = (self.grow / k).min(room);
        let soft = (self.soft / k).min(room - grow);
        (grow, soft)
    }
}

/// Слои под буквами снизу вверх: свечение, тень, обводки от толстой к тонкой.
fn text_layers(fx: &model::TextFx, opacity: f32) -> Vec<GlyphLayer> {
    let mut layers = Vec::new();
    // Свечение и тень начинаются от края самой толстой обводки: иначе обводка
    // закрывает их собой (проверки на ПК, А.2 — свечения под обводкой не было видно).
    let outer = fx.outlines[0].map_or(0.0, |(_, w)| w);
    if let Some((c, size)) = fx.glow {
        layers.push(GlyphLayer {
            color: faded(c, opacity),
            offset: [0.0; 2],
            grow: outer,
            soft: size,
        });
    }
    if let Some(sh) = fx.shadow {
        // Тень повторяет обводку: под толстой обводкой тень тоже толстая.
        layers.push(GlyphLayer {
            color: faded(sh.color, opacity),
            offset: sh.offset,
            grow: outer,
            soft: sh.blur,
        });
    }
    for (c, w) in fx.outlines.iter().flatten() {
        layers.push(GlyphLayer {
            color: faded(*c, opacity),
            offset: [0.0; 2],
            grow: *w,
            soft: 0.0,
        });
    }
    layers
}

/// Цвет куска текста из разметки (`{color=…}`, `{alpha=…}`) поверх цвета букв `base`
/// (уже с прозрачностью блока).
fn painted(base: [f32; 4], paint: reyvec_text::Paint) -> [f32; 4] {
    let a = base[3] * paint.alpha;
    match paint.color {
        // Своя прозрачность цвета умножается на прозрачность блока: `base` её уже несёт.
        Some(c) => [c.r, c.g, c.b, c.a * a],
        None => [base[0], base[1], base[2], a],
    }
}

/// Наведённая ссылка (ТК.8): цвет на треть ближе к белому.
fn lighter(c: [f32; 4]) -> [f32; 4] {
    let k = LINK_HOVER_LIGHT;
    [
        c[0] + (1.0 - c[0]) * k,
        c[1] + (1.0 - c[1]) * k,
        c[2] + (1.0 - c[2]) * k,
        c[3],
    ]
}

/// Наведённая ссылка светлее на эту долю пути к белому.
const LINK_HOVER_LIGHT: f32 = 0.35;

/// Номер в пути цели ссылки (ТК.8): путь текста, потом `LINK_PATH` + номер цели. Таких
/// детей у блока не бывает, поэтому поиск блока по этому пути ничего не находит.
pub const LINK_PATH: usize = 1 << 30;

/// Места ссылок в разложенном тексте (единицы блока, как у букв): буквы одной ссылки
/// подряд на одной строке — один прямоугольник.
fn link_rects(glyphs: &[reyvec_text::GlyphQuad]) -> Vec<(u32, [f32; 4])> {
    let mut out: Vec<(u32, f32, [f32; 4])> = Vec::new();
    for g in glyphs.iter().filter(|g| g.paint.alpha > 0.0) {
        let Some(link) = g.paint.link else {
            continue;
        };
        let [l, t, r, b] = g.rect;
        match out.last_mut() {
            Some((k, base, rect)) if *k == link && (*base - g.baseline).abs() < 0.5 => {
                rect[0] = rect[0].min(l);
                rect[1] = rect[1].max(t);
                rect[2] = rect[2].max(r);
                rect[3] = rect[3].min(b);
            }
            _ => out.push((link, g.baseline, [l, t, r, b])),
        }
    }
    out.into_iter().map(|(k, _, r)| (k, r)).collect()
}

fn faded(c: Color, opacity: f32) -> [f32; 4] {
    [c.r, c.g, c.b, c.a * opacity]
}

// Цвет букв берётся из элемента при рисовании, поэтому в блоке текста его нет: смена
// цвета при наведении не раскладывает текст заново.
fn collect_text(el: &Element, text: &mut TextLibrary, ids: &mut Vec<TextId>, ctx: &TextCtx) {
    if let Kind::Text(spec) = &el.kind {
        ids.push(text.add(text_block(el, spec, ctx)));
    }
    for c in &el.children {
        collect_text(c, text, ids, ctx);
    }
}

/// Что нужно блоку текста кроме самого текста (ТК.1, ТК.5).
struct TextCtx<'a> {
    fonts: &'a [std::sync::Arc<fonts::ProjectFont>],
    /// Шрифты языка вместо общих (`fonts` файла языка): имя → имя.
    swap: std::collections::BTreeMap<String, String>,
    keys: &'a std::sync::Arc<std::collections::BTreeMap<String, String>>,
    images: &'a std::collections::HashMap<image::ImageId, std::sync::Arc<image::UiImage>>,
    vectors: &'a std::collections::HashMap<image::ImageId, std::sync::Arc<image::UiVector>>,
}

impl TextCtx<'_> {
    /// Ширина к высоте картинок `{image=…}` строки `text`, которые уже прочитаны.
    fn aspects(&self, text: &str) -> std::sync::Arc<std::collections::BTreeMap<String, f32>> {
        if !text.contains("{image") {
            return std::sync::Arc::default();
        }
        let rich = reyvec_text::markup::parse_lenient(text);
        let mut out = std::collections::BTreeMap::new();
        for a in &rich.atoms {
            if let reyvec_text::markup::AtomKind::Image(p) = &a.kind {
                let id = image::intern(p);
                let aspect = match (self.images.get(&id), self.vectors.get(&id)) {
                    (Some(i), _) if i.size[1] > 0 => i.size[0] as f32 / i.size[1] as f32,
                    (_, Some(v)) => v.aspect(),
                    _ => continue,
                };
                out.insert(p.clone(), aspect);
            }
        }
        std::sync::Arc::new(out)
    }
}

/// Отдаёт библиотеке поменявшиеся тексты (`TextLibrary::set` сам пропускает прежние).
fn sync_text(
    el: &Element,
    text: &mut TextLibrary,
    ids: &[TextId],
    wraps: &mut std::collections::HashMap<TextId, (f32, f32)>,
    next: &mut usize,
    ctx: &TextCtx,
) {
    if let Kind::Text(spec) = &el.kind {
        if let Some(id) = ids.get(*next) {
            let same = text.block(*id).is_some_and(|b| {
                b.text == spec.text && b.size == spec.size && b.weight == spec.weight
            });
            // Перенос (И.10б) остаётся, пока текст тот же; новый текст — снова в одну
            // строку, раскладка перенесёт его заново, если не влезет.
            let block = text_block(el, spec, ctx);
            let block = match wraps.get(id) {
                Some((w, _)) if same => block.width(*w),
                _ => {
                    wraps.remove(id);
                    block
                }
            };
            text.set(*id, block);
        }
        *next += 1;
    }
    for c in &el.children {
        sync_text(c, text, ids, wraps, next, ctx);
    }
}

/// Блоки `.announce()` (ТК.10), чьи слова поменялись с прошлого раза: в очередь озвучки.
fn announce(el: &mut Element, data: &UiData, out: &mut Vec<String>) {
    if !el.placement.visible {
        return;
    }
    if el.announce {
        let now = model::spoken_of(el, data);
        if now != el.heard {
            out.extend(now.clone());
            el.heard = now;
        }
    }
    for c in &mut el.children {
        announce(c, data, out);
    }
}

/// Блок текста для библиотеки: у поля ввода — с местами курсора.
fn text_block(el: &Element, spec: &model::TextSpec, ctx: &TextCtx) -> TextBlock {
    let fonts = ctx.fonts;
    let l = spec.lines;
    let mut block = TextBlock::new(spec.text.clone(), spec.size)
        .weight(spec.weight)
        .align(spec.align)
        .line_height(l.line_height)
        .with_letter_spacing(l.letter_spacing)
        .with_break(l.line_break);
    // У поля ввода курсор стоит по набранным буквам: регистр, отступ и обрезка — нет.
    if el.field.is_none() {
        block = block.with_indent(l.indent).with_case(l.case);
    }
    if l.max_lines > 0 && el.field.is_none() {
        block = block.with_max_lines(l.max_lines);
    }
    // Вертикальный текст (ТК.9): длина столбца — из `.vertical(…)`, перенос по ширине
    // места его не трогает.
    if let Some(column) = l.vertical.filter(|_| el.field.is_none()) {
        block = block.with_vertical(true);
        if column > 0.0 {
            block = block.width(column);
        }
    }
    // Шрифт языка (`fonts` файла языка) вместо того, что написал экран.
    let wanted = spec
        .family
        .map_or_else(|| reyvec_text::DEFAULT_FAMILY.to_owned(), fonts::name);
    let swapped = ctx
        .swap
        .iter()
        .find(|(from, _)| from.eq_ignore_ascii_case(&wanted))
        .map(|(_, to)| to.clone());
    if let Some(f) = swapped
        .or_else(|| spec.family.map(|_| wanted))
        .and_then(|w| fonts::family_of(fonts, &w))
    {
        block = block.family(f);
    }
    // Поле ввода показывает набранное как есть; остальные тексты понимают разметку
    // (`{b}`, `{color=…}`, ТК.3).
    if el.field.is_some() {
        block.with_carets()
    } else {
        block
            .with_keys(ctx.keys.clone())
            .with_aspects(ctx.aspects(&spec.text))
            .with_markup()
    }
}

/// Рамка `{cap}` вокруг названия клавиши (ТК.5): скругление и толщина в пикселях
/// экрана 1920×1080, заливка — доля прозрачности цвета букв.
const CAP_RADIUS: f32 = 5.0;
const CAP_BORDER: f32 = 1.5;
const CAP_FILL: f32 = 0.12;

/// Файлов встроенных шрифтов в новой библиотеке текста: Inter обычный и полужирный.
const BUILT_IN_FONT_FILES: usize = 2;

/// Каждый свой шрифт текстов (`.font("Pixel")`) есть: встроенный или в `ui/fonts`.
/// Ошибка разметки ломает сборку; нет шрифта (Вт.15) — первая такая в `missing`, текст
/// пишется обычным шрифтом.
fn check_fonts(
    el: &Element,
    fonts: &[std::sync::Arc<fonts::ProjectFont>],
    missing: &mut Option<UiError>,
) -> Result<(), UiError> {
    // Разметка текста (ТК.3): ошибка тега видна сразу. Текст из данных игры не
    // проверяется — ошибочный тег там остаётся текстом.
    if let Kind::Text(spec) = &el.kind
        && spec.parts.is_none()
        && el.field.is_none()
    {
        let bad = |message: String| UiError::Meaning {
            pos: el.pos,
            message,
        };
        let rich = reyvec_text::markup::parse(&spec.text).map_err(|e| {
            bad(format!(
                "в тексте «{}»: {} (с {}-го знака)",
                spec.text,
                e.message,
                spec.text[..e.at].chars().count() + 1
            ))
        })?;
        for span in &rich.spans {
            if let reyvec_text::markup::SpanStyle::Font(name) = &span.style
                && fonts::family_of(fonts, name).is_none()
            {
                missing.get_or_insert(bad(format!(
                    "в тексте «{}»: шрифта «{name}» нет: есть {}",
                    spec.text,
                    fonts::names(fonts).join(", ")
                )));
            }
        }
    }
    if let Some(f) = el.family {
        let wanted = fonts::name(f);
        if fonts::family_of(fonts, &wanted).is_none() {
            missing.get_or_insert(UiError::Meaning {
                pos: el.pos,
                message: format!(
                    "шрифта «{wanted}» нет: есть {} (свои шрифты — файлы .ttf и .otf в папке ui/fonts); надпись — обычным шрифтом",
                    fonts::names(fonts).join(", ")
                ),
            });
        }
    }
    el.children
        .iter()
        .try_for_each(|c| check_fonts(c, fonts, missing))
}

/// Курсор не дальше конца текста и на границе буквы.
fn clamp_caret(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn element_at_mut<'a>(root: &'a mut Element, path: &[usize]) -> Option<&'a mut Element> {
    path.iter().try_fold(root, |el, i| el.children.get_mut(*i))
}

fn count_text(el: &Element) -> usize {
    usize::from(matches!(el.kind, Kind::Text(_)))
        + el.children.iter().map(count_text).sum::<usize>()
}

fn dimension(len: Len) -> Dimension {
    match len {
        Len::Auto => Dimension::auto(),
        Len::Px(px) => Dimension::length(px),
        Len::Percent(p) => Dimension::percent(p / 100.0),
    }
}

fn self_align(edge: Edge) -> AlignSelf {
    match edge {
        Edge::Start => AlignSelf::START,
        Edge::Center => AlignSelf::CENTER,
        Edge::End => AlignSelf::END,
        Edge::Stretch => AlignSelf::STRETCH,
    }
}

/// Какой родитель у элемента: от этого зависит, что значит `.align`.
#[derive(Clone, Copy)]
enum Parent {
    /// `true` — у колонки есть резиновый (`.grow`) ребёнок: остальные не сжимаются, всё
    /// лишнее отдаёт он (Вт.13).
    Column(bool),
    /// В прокрутке дети не сжимаются под её высоту: лишнее прокручивается.
    Scroll,
    Row,
    Stack,
    Grid,
}

/// Ст.4: от чего зависела раскладка (см. [`UiScreen::layout_key`]).
#[derive(Clone, Debug, PartialEq)]
struct LayoutKey {
    viewport: [f32; 2],
    scale: f32,
    shown: usize,
    first_text: usize,
    blocks: Vec<LayoutBlock>,
    texts: Vec<(f32, f32)>,
}

/// Что из блока читает [`build`]: раскладка, вид, `.follow`, число детей.
#[derive(Clone, Debug, PartialEq)]
struct LayoutBlock {
    placement: model::Placement,
    kind: u8,
    columns: usize,
    follow: bool,
    children: usize,
}

fn layout_blocks(el: &Element, out: &mut Vec<LayoutBlock>) {
    let (kind, columns) = match &el.kind {
        Kind::Column => (0, 0),
        Kind::Row => (1, 0),
        Kind::Scroll => (2, 0),
        Kind::Grid { columns, cell } => (
            3,
            *columns as usize + (usize::from(cell.unwrap_or(0)) << 16),
        ),
        Kind::Stack => (4, 0),
        Kind::Text(_) => (5, 0),
        Kind::Spacer => (6, 0),
        Kind::Bar => (7, 0),
        Kind::Icon(_) => (8, 0),
    };
    out.push(LayoutBlock {
        placement: el.placement,
        kind,
        columns,
        follow: el.follow.is_some(),
        children: el.children.len(),
    });
    for c in &el.children {
        layout_blocks(c, out);
    }
}

fn build(
    tree: &mut TaffyTree<usize>,
    el: &Element,
    parent: Option<Parent>,
    next_text: &mut usize,
) -> taffy::TaffyResult<NodeId> {
    let p = &el.placement;
    let [pt, pr, pb, pl] = p.padding;
    let [mt, mr, mb, ml] = p.margin;
    let mut style = Style {
        size: Size {
            width: dimension(p.width),
            height: dimension(p.height),
        },
        padding: Rect {
            left: LengthPercentage::length(pl),
            right: LengthPercentage::length(pr),
            top: LengthPercentage::length(pt),
            bottom: LengthPercentage::length(pb),
        },
        margin: Rect {
            left: LengthPercentageAuto::length(ml),
            right: LengthPercentageAuto::length(mr),
            top: LengthPercentageAuto::length(mt),
            bottom: LengthPercentageAuto::length(mb),
        },
        flex_grow: p.grow,
        ..Style::default()
    };
    let (h, v) = p.align;
    match parent {
        Some(Parent::Column(grows)) => {
            style.align_self = h.map(self_align);
            // Резиновый по высоте (Вт.13) отдаёт место, когда окна мало: прокрутка внутри
            // сжимается, а не выталкивает соседей ниже за край окна. Соседи без `.grow`
            // при этом держат свою высоту (шапка таблицы не сплющивается).
            if p.grow > 0.0 {
                style.min_size.height = length(0.0);
            } else if grows {
                style.flex_shrink = 0.0;
            }
        }
        Some(Parent::Scroll) => {
            style.align_self = h.map(self_align);
            style.flex_shrink = 0.0;
        }
        Some(Parent::Row) => style.align_self = v.map(self_align),
        // В клетке сетки: `.align` ставит блок внутри клетки.
        Some(Parent::Grid) => {
            style.justify_self = h.map(self_align);
            style.align_self = v.map(self_align);
        }
        Some(Parent::Stack) => {
            // Как ZStack у SwiftUI: без `.align` — в середину.
            style.justify_self = Some(self_align(h.unwrap_or(Edge::Center)));
            style.align_self = Some(self_align(v.unwrap_or(Edge::Center)));
            style.grid_row = Line {
                start: line(1),
                end: span(1),
            };
            style.grid_column = Line {
                start: line(1),
                end: span(1),
            };
        }
        None => {}
    }
    // Свободный блок (`.free`, круг 6) не занимает места среди соседей и стоит на x, y от
    // угла родителя. В стопке и сетке тоже: клетка ему не нужна.
    if let Some([x, y]) = p.free {
        style.position = taffy::Position::Absolute;
        style.inset = Rect {
            left: LengthPercentageAuto::length(x),
            top: LengthPercentageAuto::length(y),
            right: LengthPercentageAuto::auto(),
            bottom: LengthPercentageAuto::auto(),
        };
        style.justify_self = None;
        style.align_self = None;
        style.grid_row = Line::default();
        style.grid_column = Line::default();
    }
    // Блок над предметом мира (И.9) не занимает места среди соседей: его ставит точка.
    if el.follow.is_some() {
        style.position = taffy::Position::Absolute;
        style.inset = Rect {
            left: LengthPercentageAuto::length(0.0),
            top: LengthPercentageAuto::length(0.0),
            right: LengthPercentageAuto::auto(),
            bottom: LengthPercentageAuto::auto(),
        };
    }
    let me = match &el.kind {
        Kind::Column | Kind::Row | Kind::Scroll => {
            style.display = Display::Flex;
            style.flex_direction = if matches!(el.kind, Kind::Column | Kind::Scroll) {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            };
            style.gap = Size {
                width: LengthPercentage::length(p.spacing),
                height: LengthPercentage::length(p.spacing),
            };
            style.align_items = match p.cross {
                Edge::Start => AlignItems::START,
                Edge::Center => AlignItems::CENTER,
                Edge::End => AlignItems::END,
                Edge::Stretch => AlignItems::STRETCH,
            };
            style.justify_content = match p.justify {
                Justify::Start => JustifyContent::START,
                Justify::Center => JustifyContent::CENTER,
                Justify::End => JustifyContent::END,
                Justify::Between => JustifyContent::SPACE_BETWEEN,
                Justify::Around => JustifyContent::SPACE_AROUND,
            };
            if matches!(el.kind, Kind::Scroll) {
                // Высота — своя (`.height`), а не по детям: лишнее прокручивается.
                style.overflow = taffy::Point {
                    x: taffy::Overflow::Visible,
                    y: taffy::Overflow::Scroll,
                };
                style.scrollbar_width = 0.0;
            }
            Some(if matches!(el.kind, Kind::Column) {
                Parent::Column(el.children.iter().any(|c| c.placement.grow > 0.0))
            } else if matches!(el.kind, Kind::Scroll) {
                Parent::Scroll
            } else {
                Parent::Row
            })
        }
        Kind::Grid { columns, cell } => {
            style.display = Display::Grid;
            style.grid_template_columns = match cell {
                // Столбцов сколько влезет, не уже клетки, поровну (Вт.13).
                Some(w) => vec![repeat(
                    "auto-fill",
                    vec![minmax(length(f32::from(*w)), fr(1.0))],
                )],
                // Столбцы по самому широкому блоку, строки — сколько понадобится.
                None => vec![auto(); usize::from(*columns)],
            };
            style.gap = Size {
                width: LengthPercentage::length(p.spacing),
                height: LengthPercentage::length(p.spacing),
            };
            style.justify_content = match p.justify {
                Justify::Start => JustifyContent::START,
                Justify::Center => JustifyContent::CENTER,
                Justify::End => JustifyContent::END,
                Justify::Between => JustifyContent::SPACE_BETWEEN,
                Justify::Around => JustifyContent::SPACE_AROUND,
            };
            style.align_items = match p.cross {
                Edge::Start => AlignItems::START,
                Edge::Center => AlignItems::CENTER,
                Edge::End => AlignItems::END,
                Edge::Stretch => AlignItems::STRETCH,
            };
            Some(Parent::Grid)
        }
        Kind::Stack => {
            style.display = Display::Grid;
            // Клетка — ровно стопка (Вт.13): `minmax(0, 1fr)`, а не `1fr`. Иначе блок
            // больше стопки (свечение больше окна, длинный список) растит клетку, и всё,
            // что прижато к низу или к середине, уезжает за край.
            style.grid_template_columns = vec![minmax(length(0.0), fr(1.0))];
            style.grid_template_rows = vec![minmax(length(0.0), fr(1.0))];
            Some(Parent::Stack)
        }
        Kind::Text(_) => {
            let index = *next_text;
            *next_text += 1;
            if !p.visible {
                style.display = Display::None;
            }
            return tree.new_leaf_with_context(style, index);
        }
        Kind::Spacer | Kind::Bar | Kind::Icon(_) => None,
    };
    if !p.visible {
        style.display = Display::None;
    }
    let mut children = Vec::with_capacity(el.children.len());
    for c in &el.children {
        children.push(build(tree, c, me, next_text)?);
    }
    tree.new_with_children(style, &children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(draw: &UiDraw) -> Vec<&UiQuad> {
        draw.quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Block { .. }))
            .collect()
    }

    /// `.scale` (АН.1): блок и всё внутри больше вокруг середины, мышь ловит по
    /// увеличенному; `.enter(zoom)` вырастает из меньшего; в кадрах и состояниях тоже.
    #[test]
    fn labels_show_only_the_typed_part_of_a_line() {
        // Реплика печатается по буквам: ненапечатанное за `{typed}` не видно и сценарию.
        let src = r#"screen S { Text("Заплутал{typed}, путник?") }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        ui.draw([1280.0, 720.0]);
        let texts: Vec<String> = ui.labels().into_iter().map(|l| l.text).collect();
        assert_eq!(texts, ["Заплутал"]);
    }

    #[test]
    fn scale_grows_the_block_and_everything_inside() {
        let src = r#"screen S {
            Button("Ок") { log("ок") }.size(200, 100).align(center).scale(2)
        }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let d = ui.draw([1920.0, 1080.0]).clone();
        let t = d.targets[0].clone();
        // Прямоугольник — как без увеличения, увеличение — в `turn`.
        assert_eq!(t.rect, [860.0, 490.0, 1060.0, 590.0]);
        let p = turn_point(t.turn, [860.0, 490.0]);
        assert!(
            (p[0] - 760.0).abs() < 0.01 && (p[1] - 440.0).abs() < 0.01,
            "{p:?}"
        );
        // Мышь в увеличенной части (вне прежнего прямоугольника) попадает в кнопку.
        assert!(inside_turned(t.turn, t.rect, [780.0, 460.0], false));
        assert!(!inside_turned(t.turn, t.rect, [740.0, 460.0], false));
        // Появление «вырастает»: в начале меньше, в конце — как есть.
        let src = r#"screen S { Rect().size(100, 100).align(center).background(#FFFFFF).enter(zoom, 1) }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        ui.restart_enter();
        let k = |ui: &mut UiScreen| ui.draw([1920.0, 1080.0]).quads[0].turn[0];
        assert!(k(&mut ui) < 0.9, "{}", k(&mut ui));
        ui.advance(2.0);
        assert!((k(&mut ui) - 1.0).abs() < 1e-3);
        // В состоянии и с плавностью — можно.
        UiScreen::parse(
            r#"screen S { Button("a") { log(1) }.transition(0.2).pressed { .scale(0.96) } }"#,
        )
        .unwrap();
        assert!(UiScreen::parse(r#"screen S { Rect().scale(0) }"#).is_err());
    }

    /// Готовые движения движка (АН.1) есть в любом экране; своя анимация с тем же
    /// именем сильнее.
    #[test]
    fn built_in_motions_play_everywhere() {
        for name in MOTION_PRESETS {
            let src = format!("screen S {{ Text(\"a\").animation({name}, 1, repeat) }}");
            UiScreen::parse(&src).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let own = r#"animation pulse { 50% { .opacity(0.1) } }
            screen S { Text("a").animation(pulse, 1, repeat) }"#;
        let mut ui = UiScreen::parse(own).unwrap();
        // Половина круга: своя пульсация гасит до 0.1 (готовая только увеличивает).
        ui.advance(0.5);
        let d = ui.draw([1920.0, 1080.0]);
        let q = d
            .quads
            .iter()
            .find(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .unwrap();
        assert!(q.color[3] < 0.3, "{:?}", q.color);
    }

    /// Редактор показывает блок в состоянии (СП.3) без мыши над ним.
    #[test]
    fn editor_shows_a_block_in_a_state() {
        let src = r#"screen S { Text("a").color(#FFFFFF).hover { .color(#FF0000) } }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let red = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]);
            let q = d
                .quads
                .iter()
                .find(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .unwrap();
            q.color[1] < 0.5
        };
        assert!(!red(&mut ui));
        let bit = UiScreen::state_bit("hover").unwrap();
        ui.show_state(Some((vec![0], bit)));
        assert!(red(&mut ui));
        ui.show_state(None);
        assert!(!red(&mut ui));
        assert_eq!(UiScreen::state_bit("odd"), None);
    }

    /// Строки и буквы (ТК.4): модификаторы наследуются (кроме `.max_lines`), доходят до
    /// раскладки; в состоянии — ошибка.
    #[test]
    fn text_lines_modifiers() {
        let long = "Очень длинная строка, которая не влезет в две строки узкого блока никак";
        let src = format!(
            r#"screen S {{
            Column {{
                Text("{long}").width(160).font(20)
                Text("{long}").width(160).font(20).max_lines(2)
                Text("ааа").font(20)
            }}.letter_spacing(4).text_case(upper).line_height(1.6)
        }}"#
        );
        let mut ui = UiScreen::parse(&src).unwrap();
        ui.draw([1920.0, 1080.0]);
        let lines = |p: &[usize]| match &el(&ui, p).kind {
            Kind::Text(t) => t.lines,
            k => panic!("{k:?}"),
        };
        assert_eq!(lines(&[0, 0]).letter_spacing, 4.0);
        assert_eq!(lines(&[0, 0]).case, reyvec_text::Case::Upper);
        assert_eq!(lines(&[0, 0]).max_lines, 0);
        assert_eq!(lines(&[0, 1]).max_lines, 2);
        assert_eq!(lines(&[0, 2]).line_height, 1.6);
        let laid: Vec<_> = ui.text.iter().map(|(_, l)| l.lines).collect();
        assert!(laid[0] > 2 && laid[1] == 2, "{laid:?}");
        let Err(err) = UiScreen::parse(r#"screen S { Text("a").hover { .max_lines(1) } }"#) else {
            panic!("собрался");
        };
        assert!(err.to_string().contains("в состоянии нельзя"), "{err}");
        assert!(UiScreen::parse(r#"screen S { Text("a").text_case(big) }"#).is_err());
    }

    /// Разметка в тексте (ТК.3): теги не рисуются, кусок `{color=…}` своего цвета, черта
    /// `{u}` — прямоугольником, наклон `{i}` уходит в четырёхугольник буквы; поле ввода
    /// показывает набранное как есть; ошибочный тег — ошибка сборки с подсказкой.
    #[test]
    fn icons_images_and_keys_in_text() {
        let src = r#"screen S {
            Text("Жми {key=прыжок} {icon=sword} {image=\"a.png\"}").color(#FF0000)
        }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        ui.set_image("a.png", image::UiImage::new(2, 1, vec![255; 8]));
        let images = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]).clone();
            let pics: Vec<_> = d
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Image { .. }))
                .map(|q| (q.rect, q.color))
                .collect();
            let caps = d
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Block { border, .. } if border > 0.0))
                .count();
            let letters = d
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .count();
            (pics, caps, letters)
        };
        let (pics, caps, letters) = images(&mut ui);
        assert_eq!(pics.len(), 2, "значок и картинка");
        assert_eq!(caps, 1, "рамка клавиши");
        assert_eq!(
            letters,
            "Жмипрыжок".chars().count(),
            "без названия — имя действия"
        );
        let (icon, img) = (pics[0], pics[1]);
        assert!(icon.1[0] > 0.9 && icon.1[1] < 0.1, "значок цветом букв");
        assert_eq!(img.1[..3], [1.0; 3], "картинка как есть");
        let w = |r: [f32; 4]| r[2] - r[0];
        let h = |r: [f32; 4]| r[3] - r[1];
        assert!((w(img.0) - 2.0 * h(img.0)).abs() < 1.0, "2:1: {:?}", img.0);
        assert!(img.0[0] > icon.0[2]);
        ui.set_key_names([("прыжок".to_owned(), "Пробел".to_owned())].into());
        let (_, _, letters) = images(&mut ui);
        assert_eq!(letters, "ЖмиПробел".chars().count());
    }

    /// Значки и картинки из текста, пришедшего из данных игры (реплика), а не из файла:
    /// экран дочитывает их сам, на следующем кадре они видны. Чего нет — пропускается.
    #[test]
    fn atoms_from_game_data_are_read_on_the_fly() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-atoms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(
            dir.join("icons/monetka.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="currentColor"/></svg>"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S { Text("\(story.say.text)") }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let count = |ui: &mut UiScreen, image: bool| {
            ui.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| match q.kind {
                    QuadKind::Image { .. } => image,
                    QuadKind::Glyph { .. } => !image,
                    _ => false,
                })
                .count()
        };
        ui.set_text("story.say.text", "Держи {icon=monetka} и {icon=netu}");
        assert_eq!(
            count(&mut ui, false),
            "Держии".chars().count(),
            "теги из данных — разметка"
        );
        assert_eq!(count(&mut ui, true), 1, "дочитан к следующему кадру");
        assert!(ui.problem().is_none(), "несуществующий значок не ошибка");
        assert_eq!(count(&mut ui, true), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markup_in_text() {
        let src = r#"screen S {
            Column {
                Text("ab").color(#FFFFFF)
                Text("{b}a{/b}{color=#FF0000}b{/color}").color(#FFFFFF)
                Text("{u}ab{/u}")
                Text("a{i}b{/i}")
                TextField($settings.name)
            }
        }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        ui.set_text("settings.name", "{b}x");
        let d = ui.draw([1920.0, 1080.0]).clone();
        let glyphs: Vec<_> = d
            .quads
            .iter()
            .filter_map(|q| match q.kind {
                QuadKind::Glyph { skew, .. } => Some((q.color, skew)),
                _ => None,
            })
            .collect();
        // 2 + 2 + 2 + 2 буквы и «{b}x» в поле как есть.
        assert_eq!(glyphs.len(), 8 + 4, "{glyphs:?}");
        assert!(glyphs[2].0[1] > 0.9, "после {{/b}} снова белый");
        assert!(
            glyphs[3].0[0] > 0.9 && glyphs[3].0[1] < 0.1,
            "кусок красный"
        );
        assert_eq!(glyphs[6].1[0], 0.0);
        assert!(glyphs[7].1[0] > 0.1, "наклонная буква");
        let rules = d
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Block { .. }) && q.rect[3] - q.rect[1] < 6.0)
            .count();
        assert!(rules >= 1, "черта подчёркивания");

        for (bad, says) in [
            (r#"Text("ok {zap}")"#, "незнакомый тег {zap}"),
            (r#"Text("{color=red}a")"#, "#F5A54A"),
        ] {
            let Err(err) = UiScreen::parse(&format!("screen S {{ {bad} }}")) else {
                panic!("{bad} собрался");
            };
            assert!(err.to_string().contains(says), "{bad}: {err}");
        }
        // Нет шрифта (Вт.15) — экран собран, ошибка видна в problem().
        let ui = UiScreen::parse(r#"screen S { Text("{font=Nope}a") }"#).unwrap();
        let p = ui.problem().map(|e| e.to_string()).unwrap_or_default();
        assert!(p.contains("шрифта «Nope» нет"), "{p}");
    }

    /// Эффекты по буквам (ТК.7): `{wave}` двигает только свои буквы, и только пока
    /// идёт время; раскладка (ширина строки) та же.
    #[test]
    fn letter_effects_move_only_their_letters() {
        let src = r#"screen S { Text("ab {wave}cd{/wave} {rainbow}e{/rainbow}").color(#FFFFFF) }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let glyphs = |ui: &mut UiScreen| -> Vec<UiQuad> {
            ui.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .copied()
                .collect()
        };
        let a = glyphs(&mut ui);
        assert_eq!(a.len(), 5);
        assert!(ui.advance(0.2), "буквы с эффектом двигаются — кадр новый");
        let b = glyphs(&mut ui);
        // «ab» на месте, «cd» качнулись вверх-вниз, но не вбок.
        assert_eq!(a[0].rect, b[0].rect);
        assert_eq!(a[1].rect, b[1].rect);
        let mut most: f32 = 0.0;
        for i in [2, 3] {
            assert_eq!(a[i].rect[0], b[i].rect[0]);
            assert_ne!(a[i].rect[1], b[i].rect[1], "{i}");
            most = most.max((a[i].rect[1] - b[i].rect[1]).abs());
        }
        assert!(most > 2.0, "{a:?} {b:?}");
        // Радуга: цвет не белый и меняется.
        assert!(b[4].color[..3].iter().any(|c| *c < 0.9), "{:?}", b[4].color);
        ui.advance(0.4);
        let c = glyphs(&mut ui);
        assert_ne!(b[4].color, c[4].color);

        // Без эффектов время интерфейс не будит.
        let mut plain = UiScreen::parse(r#"screen S { Text("ab") }"#).unwrap();
        plain.draw([1920.0, 1080.0]);
        assert!(!plain.advance(0.2));
    }

    /// Значок под лупой редактора (Роман, 2026-12-13): `set_detail(4)` собирает его в 4
    /// раза подробнее, место в окне то же.
    #[test]
    fn icons_are_rastered_finer_under_the_lens() {
        let mut ui = UiScreen::parse(r#"screen S { Icon("settings").size(32, 32) }"#).unwrap();
        let size = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]);
            let rect = d
                .quads
                .iter()
                .find(|q| matches!(q.kind, QuadKind::Image { .. }))
                .unwrap()
                .rect;
            (d.images[0].size, rect)
        };
        let (plain, rect) = size(&mut ui);
        ui.set_detail(4.0);
        let (fine, rect4) = size(&mut ui);
        assert_eq!(rect, rect4, "место то же");
        assert_eq!([fine[0], fine[1]], [plain[0] * 4, plain[1] * 4]);
        ui.set_detail(100.0);
        assert_eq!(size(&mut ui).0[0], plain[0] * 8, "не больше 8 раз");
    }

    /// Обводка и свечение букв берут поле только из картинки своей буквы: в атласе буквы
    /// стоят вплотную, и место за картинкой — соседняя буква (зазубрины обводки и полосы
    /// свечения на ПК Романа, 2026-12-13).
    #[test]
    fn letter_glow_stays_inside_its_atlas_picture() {
        let src = r#"screen S { Text("Текст").size(120).text_glow(#FFAA00, 30).text_outline(#FF0000, 12) }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let d = ui.draw([1920.0, 1080.0]).clone();
        let glyphs: Vec<(f32, [f32; 4], [f32; 4])> = d
            .quads
            .iter()
            .filter_map(|q| match q.kind {
                QuadKind::Glyph { uv, soft, grow, .. } => Some((soft + grow, uv, q.rect)),
                _ => None,
            })
            .collect();
        let letters: Vec<_> = glyphs.iter().filter(|g| g.0 == 0.0).collect();
        let fx: Vec<_> = glyphs.iter().filter(|g| g.0 > 0.0).collect();
        assert_eq!(letters.len(), 5);
        assert_eq!(fx.len(), 10, "свечение и обводка у каждой буквы");
        for (i, f) in fx.iter().enumerate() {
            let own = letters[i % 5];
            assert_eq!(f.1, own.1, "место в атласе — как у самой буквы");
            assert_eq!(f.2, own.2, "прямоугольник — как у самой буквы");
            assert!(f.0 <= reyvec_text::MAX_GROW, "{}", f.0);
        }
    }

    /// Вид ссылок (ТК.8, просьба Романа): `.link_color` красит ссылки, `.link_line(false)`
    /// убирает черту; по наследству от контейнера.
    #[test]
    fn link_look_is_set_on_the_text() {
        let quads = |src: &str| {
            let mut ui = UiScreen::parse(src).unwrap();
            let d = ui.draw([1920.0, 1080.0]).clone();
            let glyphs: Vec<[f32; 4]> = d
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .map(|q| q.color)
                .collect();
            let rules = d
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Block { .. }))
                .count();
            (glyphs, rules)
        };
        let (plain, lines) = quads(r#"screen S { Text("a {a=back()}b{/a}").color(#FFFFFF) }"#);
        assert_eq!(lines, 1, "по умолчанию черта");
        assert_eq!(plain[1], [1.0, 1.0, 1.0, 1.0]);
        let (blue, lines) = quads(
            r#"screen S { Column { Text("a {a=back()}b{/a}").color(#FFFFFF) }.link_color(#0000FF).link_line(false) }"#,
        );
        assert_eq!(lines, 0, "без черты");
        assert_eq!(blue[0], [1.0, 1.0, 1.0, 1.0], "обычные буквы своего цвета");
        assert_eq!(blue[1], [0.0, 0.0, 1.0, 1.0], "ссылка — цветом ссылок");
        assert!(UiScreen::parse(r#"screen S { Text("a").link_line(2) }"#).is_err());
    }

    /// Ссылки в тексте (ТК.8): буквы ссылки — место для мыши, наведённая ссылка светлее,
    /// нажатие делает действие, как у кнопки; адрес сайта — команда `url`.
    #[test]
    fn links_in_text_work_like_buttons() {
        let src = r#"screen A {
            Text("Открыть {a=open(B)}настройки{/a} или {a=https://example.com}сайт{/a}").color(#808080)
        }
        screen B { Text("Б") }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let d = ui.draw([1920.0, 1080.0]).clone();
        let links: Vec<&UiTarget> = d
            .targets
            .iter()
            .filter(|t| t.path.last() >= Some(&LINK_PATH))
            .collect();
        assert_eq!(links.len(), 2, "{:?}", d.targets);
        assert_eq!(links[0].actions[0].name, "open");
        assert_eq!(links[1].actions[0].name, "url");
        assert!(links[0].rect[2] < links[1].rect[0], "по порядку в строке");
        let colors = |d: &UiDraw| -> Vec<[f32; 4]> {
            d.quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .map(|q| q.color)
                .collect()
        };
        let before = colors(&d);
        let r = links[0].rect;
        let at = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
        assert!(ui.pointer_move(at), "мышь над ссылкой");
        let after = colors(ui.draw([1920.0, 1080.0]));
        let first = "Открыть ".chars().filter(|c| !c.is_whitespace()).count();
        assert_eq!(before[0], after[0], "обычные буквы те же");
        assert!(
            after[first][0] > before[first][0],
            "наведённая ссылка светлее"
        );
        assert!(ui.pointer_down());
        let Some(UiEvent::Click { actions, .. }) = ui.pointer_up() else {
            panic!("нажатие ссылки");
        };
        assert_eq!(actions[0].name, "open");
        assert_eq!(ui.current(), "B", "open сделан, как у кнопки");
    }

    /// Свой эффект букв шейдером (ТК.7б): `{fx=blesk}` дочитывает `fx/blesk.slang`,
    /// у своих букв — программа эффекта и номер буквы; раскладка каждый кадр не нужна,
    /// но кадр новый. Файла нет — буквы обычные и ошибки нет.
    #[test]
    fn a_live_background_keeps_the_screen_moving() {
        // Проверка Б.7: экран с живым фоном не «успокаивается» — фон двигается по времени
        // видеокарты, и редактор должен рисовать его дальше.
        let dir = std::env::temp_dir().join(format!("reyvec-ui-live-bg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fx")).unwrap();
        std::fs::write(dir.join("fx/f.slang"), "float4 effect() { return 1; }").unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S { Rect().size(64, 64).background(shader("fx/f.slang")) }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let _ = ui.draw([400.0, 300.0]);
        assert!(!ui.draw([400.0, 300.0]).effects.is_empty());
        assert!(ui.advance(0.016), "живой фон — экран в движении");
        std::fs::write(dir.join("s.rui"), r#"screen S { Rect().size(64, 64) }"#).unwrap();
        let mut still = UiScreen::load(&dir, "s.rui").unwrap();
        let _ = still.draw([400.0, 300.0]);
        assert!(!still.advance(0.016));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn letter_shader_effect_is_read_and_drawn() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-letter-fx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fx")).unwrap();
        std::fs::write(
            dir.join("fx/blesk.slang"),
            "float4 letter(float4 c, float2 p, float i, float t) { return c; }",
        )
        .unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S { Text("ab {fx=blesk}cd{/fx} {fx=netu}e{/fx}").text_outline(#000000, 2) }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let fill = |d: &UiDraw| -> Vec<(Option<u32>, u32)> {
            d.quads
                .iter()
                .filter_map(|q| match q.kind {
                    QuadKind::Glyph {
                        effect,
                        index,
                        grow: 0.0,
                        ..
                    } => Some((effect, index)),
                    _ => None,
                })
                .collect()
        };
        let first = ui.draw([1920.0, 1080.0]);
        assert!(
            fill(first).iter().all(|g| g.0.is_none()),
            "файл ещё не прочитан"
        );
        let d = ui.draw([1920.0, 1080.0]).clone();
        assert!(ui.problem().is_none(), "нет файла — не ошибка");
        let got = fill(&d);
        assert_eq!(got.len(), 5);
        assert_eq!(got[0].0, None);
        assert_eq!(got[2], (Some(0), got[2].1));
        assert_eq!(got[3].0, Some(0));
        assert_ne!(got[2].1, got[3].1, "у букв свои номера");
        assert_eq!(got[4].0, None, "нет файла — обычная буква");
        assert_eq!(d.effects.len(), 1);
        assert_eq!(d.effects[0].path, "fx/blesk.slang");
        // Обводка — обычными буквами: эффект только у самой буквы.
        assert!(d.quads.iter().all(|q| !matches!(
            q.kind,
            QuadKind::Glyph { effect: Some(_), grow, .. } if grow > 0.0
        )));
        assert!(ui.advance(0.1), "эффект идёт по времени — кадр новый");
        // А.11: файл эффекта под слежкой, его правка доходит до новой сборки экрана.
        let watched = |ui: &UiScreen| ui.files().iter().any(|f| f.ends_with("fx/blesk.slang"));
        assert!(watched(&ui));
        std::fs::write(
            dir.join("fx/blesk.slang"),
            "float4 letter(float4 c, float2 p, float i, float t) { return c * 0.5; }",
        )
        .unwrap();
        let before = Before {
            old: Some(&mut ui),
            ..Before::default()
        };
        let mut again = UiScreen::load_before(&dir, "s.rui", None, before).unwrap();
        again.draw([1920.0, 1080.0]);
        let d = again.draw([1920.0, 1080.0]).clone();
        assert_eq!(d.effects.len(), 1);
        assert!(d.effects[0].source.contains("0.5"), "новый текст эффекта");
        assert!(watched(&again), "и после перезагрузки под слежкой");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Обводка, тень и свечение букв (ТК.2): слои под буквами снизу вверх — свечение,
    /// тень, обводки от толстой к тонкой, сама буква; по наследству от контейнера,
    /// `none` снимает, в состоянии можно, ошибки с подсказкой.
    #[test]
    fn text_outline_shadow_and_glow() {
        let src = r#"screen S {
            Column {
                Text("Ой").text_outline(#FFFFFF, 1, #000000, 3).text_shadow(#00000080, 4, 5)
                Text("Ой").text_outline(none)
                Text("Ой").hover { .text_glow(#FFAA00, 2) }
            }.text_outline(#FF0000, 2)
        }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let fx = |ui: &UiScreen, p: &[usize]| el(ui, p).text_fx;
        let red = Color::from_srgb8(255, 0, 0);
        assert_eq!(fx(&ui, &[0, 1]).outlines[0], None, "none снимает обводку");
        assert_eq!(fx(&ui, &[0, 2]).outlines[0], Some((red, 2.0)), "от столбца");
        let first = fx(&ui, &[0, 0]);
        assert_eq!(first.outlines[0].map(|o| o.1), Some(3.0), "толстая первой");
        assert_eq!(first.outlines[1].map(|o| o.1), Some(1.0));
        let glyphs = |ui: &mut UiScreen| {
            ui.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter_map(|q| match q.kind {
                    QuadKind::Glyph { grow, soft, .. } => Some((q.rect, q.color, grow, soft)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let all = glyphs(&mut ui);
        // Первый текст: 2 буквы × (тень, две обводки, буква); второй — только буквы;
        // третий — обводка столбца и буквы.
        assert_eq!(all.len(), 8 + 2 + 4);
        let (shadow, thick, thin, fill) = (all[0], all[2], all[4], all[6]);
        assert!(
            shadow.1[3] < 0.6 && shadow.2 > 0.0,
            "тень под толстой обводкой"
        );
        assert!(thick.2 > thin.2 && thin.2 > 0.0 && fill.2 == 0.0);
        assert_eq!(thick.1[0], 0.0, "толстая — чёрная");
        // Тень сдвинута на (4, 5): у неё та же толщина, что у толстой обводки.
        assert!((shadow.0[0] - thick.0[0] - 4.0).abs() < 1e-3);
        assert!((shadow.0[1] - thick.0[1] - 5.0).abs() < 1e-3);
        // Обводка рисуется в том же прямоугольнике, что буква: запас картинки буквы в
        // атласе вмещает её толщину (за ним — соседняя буква).
        assert_eq!(fill.0, thick.0);
        ui.show_state(Some((vec![0, 2], UiScreen::state_bit("hover").unwrap())));
        let lit = glyphs(&mut ui);
        assert!(lit.iter().any(|g| g.3 > 0.0), "свечение при наведении");

        for (bad, says) in [
            (
                "Text(\"a\").text_outline(#000000)",
                ".text_outline(#000000, 2)",
            ),
            ("Text(\"a\").text_shadow(1)", ".text_shadow(#000000AA"),
            (
                "Text(\"a\").text_glow(#000000, 1, 2)",
                ".text_glow(#F5A54A, 4)",
            ),
        ] {
            let Err(err) = UiScreen::parse(&format!("screen S {{ {bad} }}")) else {
                panic!("{bad} собрался");
            };
            assert!(err.to_string().contains(says), "{bad}: {err}");
        }
    }

    /// Толщина и выравнивание букв (СП.2): `.weight` у текста и по наследству от
    /// контейнера, `.text_align` ставит строки в широком блоке; в состоянии — ошибка.
    #[test]
    fn text_weight_and_alignment() {
        let src = r#"screen S {
            Column {
                Text("Слово").width(600)
                Text("Слово").width(600).weight(bold)
                Text("Слово").width(600).text_align(center)
                Text("Слово").width(600).text_align(right)
                Text("Слово").weight(300)
            }.weight(semibold)
            Text("Слово")
            Icon("sword").weight(bold)
        }"#;
        let mut ui = UiScreen::parse(src).unwrap();
        let spec = |ui: &UiScreen, p: &[usize]| match &el(ui, p).kind {
            Kind::Text(t) => (t.weight, t.align),
            k => panic!("{k:?}"),
        };
        use model::TextAlign as A;
        assert_eq!(spec(&ui, &[0, 0]), (600, A::Left), "от столбца");
        assert_eq!(spec(&ui, &[0, 1]), (700, A::Left));
        assert_eq!(spec(&ui, &[0, 2]), (600, A::Center));
        assert_eq!(spec(&ui, &[0, 4]), (300, A::Left));
        assert_eq!(spec(&ui, &[1]), (400, A::Left), "вне столбца обычный");
        assert_eq!(
            el(&ui, &[2]).look.weight,
            2.5,
            "у значка .weight — толщина линий"
        );
        let draw = ui.draw([1920.0, 1080.0]).clone();
        // Первая буква каждой строки: по центру и справа она дальше, чем слева.
        let firsts: Vec<f32> = {
            let mut rows: Vec<(f32, f32)> = Vec::new();
            for q in draw
                .quads
                .iter()
                .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            {
                match rows.iter_mut().find(|r| (r.0 - q.rect[1]).abs() < 8.0) {
                    Some(r) => r.1 = r.1.min(q.rect[0]),
                    None => rows.push((q.rect[1], q.rect[0])),
                }
            }
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows.into_iter().map(|r| r.1).collect()
        };
        assert!(firsts.len() >= 4, "{firsts:?}");
        let (left, center, right) = (firsts[0], firsts[2], firsts[3]);
        assert!(center > left + 100.0, "{firsts:?}");
        assert!(right > center + 100.0, "{firsts:?}");
        for bad in [
            r#"screen S { Text("a").hover { .weight(bold) } }"#,
            r#"screen S { Text("a").hover { .text_align(center) } }"#,
            r#"screen S { Text("a").weight(heavy) }"#,
            r#"screen S { Text("a").text_align(middle) }"#,
        ] {
            assert!(UiScreen::parse(bad).is_err(), "{bad}");
        }
    }

    /// `.free(x, y)` (круг 6): блок вне раскладки на x, y от угла родителя; соседи
    /// стоят, будто его нет; с окном другого размера всё растёт вместе, как `.size`.
    /// Роль экрана для сюжета (МС.3): `.role(…)` после экрана; у блока — ошибка.
    #[test]
    fn screens_tell_their_story_role() {
        let src = "screen Say { Text(\"a\") }.role(say)\nscreen Phone { Text(\"b\") }.role(phone)\nscreen Menu { Text(\"c\") }\n";
        let ui = UiScreen::parse(src).unwrap();
        assert_eq!(
            ui.roles().collect::<Vec<_>>(),
            [("Say", "say"), ("Phone", "phone")]
        );
        assert_eq!(ui.screen_with_role("phone"), Some("Phone"));
        assert_eq!(ui.screen_with_role("bubble"), None);
        assert_eq!(
            screen_roles(src).unwrap(),
            [
                ("Say".to_owned(), "say".to_owned()),
                ("Phone".to_owned(), "phone".to_owned())
            ]
        );
        let err = |src: &str| UiScreen::parse(src).err().map(|e| e.to_string());
        assert!(
            err("screen A { Text(\"a\").role(say) }")
                .is_some_and(|e| e.contains("только у экрана")),
            "у блока роли нет"
        );
        assert!(err("screen A { }.role(\"say\")").is_some_and(|e| e.contains(".role(say)")));
        assert!(err("screen A { }.role(game.x)").is_some());
        assert!(
            err("screen A { }.role(say).role(choice)").is_some_and(|e| e.contains("одна роль"))
        );
        assert!(screen_roles("screen A { }.role(1)").is_err());
    }

    #[test]
    fn free_block_stands_from_parent_corner() {
        let src = r##"screen A {
            Column {
                Rect().size(100, 50).background(#FF0000)
                Rect().size(20, 20).background(#00FF00).free(x: 30, y: 200)
                Rect().size(100, 50).background(#0000FF)
            }.padding(10).free(400, 100)
        }"##;
        let mut ui = UiScreen::parse(src).unwrap();
        let at = |ui: &mut UiScreen, size: [f32; 2]| {
            let d = ui.draw(size);
            let mut b: Vec<[f32; 4]> = blocks(d).iter().map(|q| q.rect).collect();
            b.sort_by(|a, c| a[1].total_cmp(&c[1]).then(a[0].total_cmp(&c[0])));
            b
        };
        let full = at(&mut ui, [1920.0, 1080.0]);
        // Столбец на 400, 100 от угла экрана; красный и синий — подряд (зелёный не
        // занимает места); зелёный — на 30, 200 от угла столбца.
        assert_eq!(full[0], [410.0, 110.0, 510.0, 160.0]);
        assert_eq!(full[1], [410.0, 160.0, 510.0, 210.0]);
        assert_eq!(full[2], [430.0, 300.0, 450.0, 320.0]);
        // Окно вдвое больше — всё вдвое дальше и больше, блок не уезжает.
        let big = at(&mut ui, [3840.0, 2160.0]);
        for (a, b) in full.iter().zip(&big) {
            for k in 0..4 {
                assert!((a[k] * 2.0 - b[k]).abs() < 0.01, "{full:?} {big:?}");
            }
        }
        let Err(e) = UiScreen::parse("screen A { Text(\"!\").follow(game.boss).free(1, 2) }")
        else {
            panic!(".free и .follow вместе разобрались");
        };
        assert!(e.to_string().contains(".free и .follow"), "{e}");
        assert!(UiScreen::parse("screen A { }.free(1, 2)").is_err());
    }

    #[test]
    fn centered_panel_scales_with_window() {
        let mut ui =
            UiScreen::parse("screen A { Rect().size(400, 200).background(#FFFFFF).radius(10) }")
                .unwrap();
        let full = *blocks(ui.draw([1920.0, 1080.0]))[0];
        assert_eq!(full.rect, [760.0, 440.0, 1160.0, 640.0]);
        let QuadKind::Block { radius, .. } = full.kind else {
            unreachable!()
        };
        assert_eq!(radius, 10.0);
        // Вдвое меньшее окно — вдвое меньше и панель, всё так же в середине.
        let half = *blocks(ui.draw([960.0, 540.0]))[0];
        assert_eq!(half.rect, [380.0, 220.0, 580.0, 320.0]);
    }

    #[test]
    fn column_stacks_children_with_spacing_and_padding() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Column(spacing: 10) {
                    Rect().size(100, 20).background(#FF0000)
                    Rect().size(50, 30).background(#00FF00)
                }
                .padding(5)
                .background(#000000)
                .align(top_left)
            }"##,
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let b = blocks(&draw);
        assert_eq!(b.len(), 3);
        // Фон столбца: 5 + 100 + 5 по ширине, 5 + 20 + 10 + 30 + 5 по высоте.
        assert_eq!(b[0].rect, [0.0, 0.0, 110.0, 70.0]);
        assert_eq!(b[1].rect, [5.0, 5.0, 105.0, 25.0]);
        assert_eq!(b[2].rect, [5.0, 35.0, 55.0, 65.0]);
    }

    #[test]
    fn row_with_spacer_pushes_to_the_edges() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row {
                    Rect().size(10, 10).background(#FF0000)
                    Spacer()
                    Rect().size(10, 10).background(#00FF00)
                }
                .width(fill)
                .align(top)
            }"##,
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let b = blocks(&draw);
        assert_eq!(b[0].rect[0], 0.0);
        assert_eq!(b[1].rect[2], 1920.0);
    }

    #[test]
    fn grid_puts_cells_into_rows() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Grid(columns: 3, spacing: 4) {
                    Rect().size(10, 10).background(#FF0000)
                    Rect().size(10, 10).background(#FF0000)
                    Rect().size(10, 10).background(#FF0000)
                    Rect().size(10, 10).background(#FF0000)
                }
                .align(top_left)
            }"##,
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let b = blocks(&draw);
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].rect, [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(b[2].rect, [28.0, 0.0, 38.0, 10.0]);
        // Четвёртая — во второй строке, под первой.
        assert_eq!(b[3].rect, [0.0, 14.0, 10.0, 24.0]);
    }

    #[test]
    fn for_follows_the_list_count_and_item_fields_live() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Grid(columns: 2) {
                    for item in game.bag.items {
                        Rect().size(item.size, 10).background(#FFFFFF)
                    }
                }
                .align(top_left)
            }"##,
        )
        .unwrap();
        assert!(blocks(ui.draw([1920.0, 1080.0])).is_empty());
        ui.set_count("game.bag.items", 3);
        for i in 0..3 {
            ui.set_number(&format!("game.bag.items.{i}.size"), 20.0);
        }
        let draw = ui.draw([1920.0, 1080.0]).clone();
        assert_eq!(blocks(&draw).len(), 3);
        assert_eq!(ui.problem(), None);
        // Поле элемента — живое: экран не собирается заново.
        let built = ui.generation();
        ui.set_number("game.bag.items.1.size", 30.0);
        let draw = ui.draw([1920.0, 1080.0]).clone();
        assert_eq!(ui.generation(), built);
        assert_eq!(blocks(&draw)[1].rect[2] - blocks(&draw)[1].rect[0], 30.0);
        // Меньше элементов — меньше ячеек.
        ui.set_count("game.bag.items", 1);
        assert_eq!(blocks(ui.draw([1920.0, 1080.0])).len(), 1);
    }

    #[test]
    fn if_shows_blocks_only_while_true() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                if game.hero.hp < 20 { Rect().size(10, 10).background(#FF0000) }
            }"##,
        )
        .unwrap();
        ui.set_number("game.hero.hp", 50.0);
        assert!(blocks(ui.draw([1920.0, 1080.0])).is_empty());
        ui.set_number("game.hero.hp", 10.0);
        assert_eq!(blocks(ui.draw([1920.0, 1080.0])).len(), 1);
    }

    #[test]
    fn scroll_wheel_moves_content_and_hides_what_is_outside() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Scroll(spacing: 10) {
                    for item in game.list {
                        Button("\(item.index)").size(200, 90)
                    }
                }
                .size(200, 300)
                .align(top_left)
            }"##,
        )
        .unwrap();
        ui.set_count("game.list", 100);
        let view = [1920.0, 1080.0];
        let draw = ui.draw(view).clone();
        // Сто кнопок по 100 пикселей с промежутком: видно четыре (последняя — частью),
        // остальные не рисуются.
        assert_eq!(draw.scrolls.len(), 1);
        assert_eq!(draw.scrolls[0].max, 100.0 * 90.0 + 99.0 * 10.0 - 300.0);
        let glyph_rows: Vec<f32> = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .map(|q| q.rect[1])
            .collect();
        assert!(
            !glyph_rows.is_empty() && glyph_rows.len() < 10,
            "{glyph_rows:?}"
        );
        assert!(draw.quads.iter().all(|q| q.clip[3] <= 300.0));
        // Кнопка за краем есть (Tab до неё дойдёт), но мышь её не ловит.
        assert_eq!(draw.targets.len(), 100);
        assert!(draw.targets[50].rect[1] >= draw.targets[50].rect[3]);
        // Колесо над прокруткой крутит её, мимо — нет.
        ui.pointer_move([100.0, 150.0]);
        assert!(ui.wheel(2.0));
        let draw = ui.draw(view).clone();
        assert_eq!(draw.targets[0].rect[3], 90.0 - 2.0 * WHEEL_STEP);
        // Мышь осталась на месте, а под ней другая кнопка: подсвечена она.
        assert_eq!(ui.hover, ui.hit([100.0, 150.0]));
        ui.pointer_move([900.0, 900.0]);
        assert!(!ui.wheel(2.0));
        // Дальше конца не крутится.
        ui.pointer_move([100.0, 150.0]);
        ui.wheel(10_000.0);
        let draw = ui.draw(view).clone();
        assert_eq!(draw.targets[99].rect[3], 300.0);
        assert!(ui.wheel(-10_000.0));
        assert_eq!(ui.draw(view).targets[0].rect[1], 0.0);
    }

    #[test]
    fn keyboard_choice_scrolls_into_view() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Scroll {
                    for item in game.list { Button("\(item.index)").size(200, 100) }
                }
                .size(200, 300)
                .align(top_left)
            }"##,
        )
        .unwrap();
        ui.set_count("game.list", 10);
        let view = [1920.0, 1080.0];
        ui.draw(view);
        for _ in 0..5 {
            ui.key(UiKey::Next);
        }
        // Пятая кнопка (400..500) въехала: её низ — у нижнего края окна.
        let draw = ui.draw(view).clone();
        assert_eq!(draw.targets[4].rect, [0.0, 200.0, 200.0, 300.0]);
        ui.key(UiKey::Prev);
        ui.key(UiKey::Prev);
        ui.key(UiKey::Prev);
        ui.key(UiKey::Prev);
        let draw = ui.draw(view).clone();
        assert_eq!(draw.targets[0].rect, [0.0, 0.0, 200.0, 100.0]);
    }

    /// Типы текста: `.look(h1)` берёт размер из стилей движка; тема или файл стилей с
    /// тем же `Text.h1` сильнее; без типа — как раньше.
    #[test]
    fn text_types_come_from_the_engine_and_yield_to_themes() {
        let font = |src: &str| {
            let ui = UiScreen::parse(src).unwrap();
            let el = ui.element(&[0]).unwrap().clone();
            (el.font, el.weight)
        };
        assert_eq!(font(r#"screen A { Text("Глава").look(h1) }"#), (64.0, 700));
        assert_eq!(font(r#"screen A { Text("Мелко").look(small) }"#).0, 20.0);
        let plain = font(r#"screen A { Text("Просто") }"#).0;
        assert!(plain != 64.0);
        assert_eq!(
            font(
                r#"theme T { style Text.h1 { .font(80) } }
                screen A { Text("Глава").look(h1) }"#
            )
            .0,
            80.0,
            "тема сильнее движка"
        );
        assert_eq!(
            font(r#"screen A { Text("Глава").look(h1).font(30) }"#).0,
            30.0,
            "своё у блока сильнее"
        );
        for (word, _) in TEXT_TYPES {
            UiScreen::parse(&format!("screen A {{ Text(\"x\").look({word}) }}")).unwrap();
        }
    }

    /// Вз.3б: `.tip("…")` — пузырь под блоком после задержки мыши, уходит с мышью и
    /// при нажатии.
    #[test]
    fn tip_shows_after_the_mouse_rests() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Icon("heart").size(40, 40).tip("Здоровье героя")
                    .align(top_left)
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        let base = ui.draw(view).quads.len();
        ui.pointer_move([20.0, 20.0]);
        assert!(ui.advance(0.3), "ждёт подсказку");
        assert_eq!(ui.draw(view).quads.len(), base, "ещё рано");
        ui.advance(0.4);
        let draw = ui.draw(view).clone();
        let glyphs = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .count();
        assert!(glyphs >= 10, "буквы подсказки: {glyphs}");
        let bubble = &draw.quads[base];
        assert!(bubble.rect[1] >= 40.0, "под блоком: {:?}", bubble.rect);
        // Пузырь по тексту: раньше он всегда был во всю разрешённую ширину.
        let wide = bubble.rect[2] - bubble.rect[0];
        assert!(wide < 200.0, "ширина пузыря {wide}");
        assert_eq!(ui.draw(view).quads.len(), draw.quads.len(), "не копится");
        ui.pointer_move([600.0, 600.0]);
        assert_eq!(ui.draw(view).quads.len(), base, "мышь ушла");
        ui.pointer_move([20.0, 20.0]);
        ui.advance(0.7);
        assert!(ui.draw(view).quads.len() > base);
        ui.pointer_down();
        assert_eq!(ui.draw(view).quads.len(), base, "нажали");
        assert!(UiScreen::parse("screen A { Text(\"x\").tip(1) }").is_err());
    }

    /// Нет файла темы: ошибка по-русски, а не словами Windows.
    #[test]
    fn missing_theme_is_told_in_russian() {
        let dir = std::env::temp_dir().join(format!("reyvec-no-theme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = "head { theme(\"themes/les\") }\nscreen A { Text(\"а\") }";
        let e = UiScreen::load_text(&dir, "a.rui", src)
            .err()
            .expect("темы нет")
            .to_string();
        assert!(e.contains("такого файла нет"), "{e}");
        assert!(!e.contains("os error"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Вз.3: `.hotkey(действие)` — клавиша действия нажимает верхний видимый блок;
    /// выключенный и чужое действие клавишу не съедают.
    #[test]
    fn hotkey_presses_the_block() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row {
                    Button("Пауза") { open(B) }.hotkey(pause)
                    Button("Карта") { log("карта") }.hotkey("карта").disabled()
                }
            }
            screen B {
                Text("Пауза")
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        ui.draw(view);
        let names = |n: &[&str]| n.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(ui.hotkey(&names(&["jump", "прыжок"])), (false, None));
        assert_eq!(ui.hotkey(&names(&["карта"])), (false, None), "выключена");
        let (took, _) = ui.hotkey(&names(&["pause", "пауза"]));
        assert!(took);
        assert_eq!(ui.current(), "B", "open(B) сделал сам экран");
        assert!(UiScreen::parse("screen A { Button(\"x\").hotkey(1, 2) }").is_err());
    }

    /// Вз.4: зажатая кнопка с `.repeat` нажимается снова, `.hold` — только после
    /// долгого удержания, `.double` — своё действие на двойной щелчок.
    /// Вз.6: `.sound` у блока звучит при нажатии, в состоянии — при входе в него;
    /// путь — от папки экрана или проекта.
    #[test]
    fn press_and_state_sounds() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("assets/sounds")).unwrap();
        std::fs::write(dir.join("assets/sounds/klik.ogg"), b"x").unwrap();
        let file = dir.join("ui/s.rui");
        std::fs::write(
            &file,
            r##"style Button { .sound("assets/sounds/klik.ogg") }
            screen A {
                Button("A") { log("a") }
                    .hover { .sound("navod.ogg") }
                    .size(100, 100)
                    .align(top_left)
            }"##,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir.join("ui"), "s.rui").unwrap();
        let view = [1920.0, 1080.0];
        ui.draw(view);
        assert!(ui.take_sounds().is_empty(), "при открытии тихо");
        ui.pointer_move([50.0, 50.0]);
        ui.draw(view);
        assert_eq!(ui.take_sounds(), [dir.join("ui/navod.ogg")], "наведение");
        ui.draw(view);
        assert!(ui.take_sounds().is_empty(), "звук один раз");
        ui.pointer_down();
        ui.pointer_up();
        ui.draw(view);
        let got = ui.take_sounds();
        assert!(got.contains(&dir.join("assets/sounds/klik.ogg")), "{got:?}");
        ui.pointer_move([900.0, 900.0]);
        ui.draw(view);
        ui.take_sounds();
        ui.pointer_move([50.0, 50.0]);
        ui.draw(view);
        assert_eq!(ui.take_sounds().len(), 1, "снова навели — снова звук");
        assert!(UiScreen::parse("screen A { Text(\"a\").sound(1) }").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeat_hold_and_double_click() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row {
                    Button("+") { log("плюс") }.repeat(0.1).size(100, 100)
                    Button("Пропустить") { log("пропуск") }.hold(0.8).size(100, 100)
                    Button("Карта") { log("один") }.double(open, B).size(100, 100)
                }
                .align(top_left)
            }
            screen B { Text("Карта") }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        ui.draw(view);
        let at = |ui: &mut UiScreen, name: &str| {
            let t = ui
                .draw(view)
                .targets
                .iter()
                .find(|t| t.name == name)
                .cloned()
                .unwrap();
            [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5]
        };
        let logged = |e: &Option<UiEvent>| match e {
            Some(UiEvent::Click { actions, .. }) => actions.first().map(|a| a.name.clone()),
            _ => None,
        };
        // Повтор: 0,4 с ничего, потом каждые 0,1 с; отпускание уже не нажимает.
        let plus = at(&mut ui, "+");
        ui.pointer_move(plus);
        ui.pointer_down();
        for _ in 0..7 {
            assert!(ui.advance(0.1), "пока держат, время идёт");
        }
        assert_eq!(ui.take_repeats().len(), 4, "0.4, 0.5, 0.6, 0.7");
        assert_eq!(ui.pointer_up(), None);
        // Короткий щелчок по кнопке с повтором — обычное нажатие.
        ui.pointer_down();
        ui.advance(0.1);
        assert_eq!(logged(&ui.pointer_up()).as_deref(), Some("log"));
        assert!(ui.take_repeats().is_empty());
        // Удержание: коротко — ничего, долго — нажатие.
        let skip = at(&mut ui, "Пропустить");
        ui.pointer_move(skip);
        ui.pointer_down();
        ui.advance(0.3);
        assert_eq!(ui.pointer_up(), None, "отпустили рано");
        ui.pointer_down();
        for _ in 0..9 {
            ui.advance(0.1);
        }
        assert_eq!(logged(&ui.pointer_up()).as_deref(), Some("log"));
        // Двойной щелчок: первый — обычное действие, второй вскоре — своё.
        let map = at(&mut ui, "Карта");
        ui.pointer_move(map);
        ui.pointer_down();
        assert_eq!(logged(&ui.pointer_up()).as_deref(), Some("log"));
        ui.advance(0.1);
        ui.pointer_down();
        ui.pointer_up();
        assert_eq!(ui.current(), "B", "двойной щелчок открыл карту");
        assert!(UiScreen::parse("screen A { Button(\"x\").repeat(50) }").is_err());
        assert!(UiScreen::parse("screen A { Button(\"x\").double() }").is_err());
    }

    /// Наведение работает и у блока без действия: карточка с `.hover` светится, часть
    /// `.show_on(hover)` видна. Нажатие такой блок не забирает: оно уходит в игру.
    #[test]
    fn hover_works_on_blocks_without_an_action() {
        let view = [1920.0, 1080.0];
        let mut ui = UiScreen::parse(
            r#"screen A {
                Stack {
                    Text("Меч")
                    Text("×").show_on(hover)
                    Button("Взять") { log("взять") }.size(50, 50).align(bottom_right)
                }.size(200, 200).opacity(0.5).hover { .opacity(1) }.align(top_left)
            }"#,
        )
        .unwrap();
        ui.draw(view);
        let look = |ui: &UiScreen| (el(ui, &[0]).look.opacity, el(ui, &[0, 1]).state_hidden);
        assert_eq!(look(&ui), (0.5, true));
        assert!(!ui.pointer_move([20.0, 100.0]), "карточка мышь не забирает");
        ui.draw(view);
        assert_eq!(look(&ui), (1.0, false));
        assert!(!ui.pointer_down(), "нажатие мимо кнопки — не интерфейса");
        ui.pointer_up();
        // Над кнопкой внутри карточки карточка остаётся наведённой, как в CSS.
        assert!(ui.pointer_move([180.0, 180.0]));
        ui.draw(view);
        assert_eq!(look(&ui), (1.0, false));
        ui.pointer_move([500.0, 500.0]);
        ui.draw(view);
        assert_eq!(look(&ui), (0.5, true));
        ui.pointer_move([20.0, 100.0]);
        ui.pointer_leave();
        ui.draw(view);
        assert_eq!(look(&ui), (0.5, true), "мышь ушла из окна");
    }

    /// Блок под кнопкой другого окна не светится, а прокрученный за край — не ловит мышь.
    #[test]
    fn hover_without_an_action_is_not_seen_through_buttons_and_scroll() {
        let view = [1920.0, 1080.0];
        let card = ".opacity(0.5).hover { .opacity(1) }";
        let mut ui = UiScreen::parse(&format!(
            r#"screen A {{
                Rect().size(200, 200){card}.align(top_left)
                Button("Окно") {{ log("окно") }}.size(100, 100).align(top_left)
                Scroll {{
                    Rect().size(100, 100)
                    Rect().size(100, 100){card}
                }}.size(100, 100).align(top_right)
            }}"#
        ))
        .unwrap();
        ui.draw(view);
        ui.pointer_move([50.0, 50.0]);
        ui.draw(view);
        assert_eq!(el(&ui, &[0]).look.opacity, 0.5, "под кнопкой");
        ui.pointer_move([150.0, 150.0]);
        ui.draw(view);
        assert_eq!(el(&ui, &[0]).look.opacity, 1.0);
        ui.pointer_move([1870.0, 150.0]);
        ui.draw(view);
        assert_eq!(el(&ui, &[2, 1]).look.opacity, 0.5, "за краем прокрутки");
    }

    /// Подсветка одна: пока управляют с клавиш или несут предмет, карточка без действия
    /// под мышью не светится.
    #[test]
    fn hover_without_an_action_rests_while_keys_or_a_drag_lead() {
        let view = [1920.0, 1080.0];
        let mut ui = UiScreen::parse(
            r#"screen A {
                Stack {
                    Rect().size(50, 50).drag(1).align(top_left)
                }.size(200, 200).opacity(0.5).hover { .opacity(1) }.align(top_left)
            }"#,
        )
        .unwrap();
        ui.draw(view);
        let seen = |ui: &mut UiScreen| {
            ui.draw(view);
            el(ui, &[0]).look.opacity
        };
        ui.pointer_move([150.0, 150.0]);
        assert_eq!(seen(&mut ui), 1.0);
        ui.set_input("keyboard");
        assert_eq!(seen(&mut ui), 0.5, "клавиши");
        ui.pointer_move([151.0, 150.0]);
        assert_eq!(seen(&mut ui), 1.0, "снова мышь");
        ui.pointer_move([20.0, 20.0]);
        ui.pointer_down();
        ui.pointer_move([120.0, 120.0]);
        assert!(ui.carrying());
        assert_eq!(seen(&mut ui), 0.5, "несут предмет");
        ui.pointer_up();
        assert_eq!(seen(&mut ui), 1.0, "отпустили над карточкой");
    }

    /// СЛ.1: слой — холст на весь экран; непрозрачное в слое выше закрывает кнопки
    /// слоёв ниже от мыши, а слой `.passthrough()` пропускает нажатия насквозь.
    /// Ст.6б: `.show_on(hover)` прячет часть, пока родитель не под мышью; спрятанная
    /// часть место держит, но мышь не ловит — нажатие уходит к тому, что под ней.
    #[test]
    fn show_on_hover_hides_a_part_until_its_parent_is_hovered() {
        let view = [1920.0, 1080.0];
        let mut ui = UiScreen::parse(
            r#"screen A {
                Column {
                    Stack {
                        Button("Низ") { log("низ") }.size(200, 200)
                        Button("Верх") { log("верх") }.size(200, 200).show_on(hover)
                    }
                    Button {
                        Row {
                            Text("Карта")
                            Text("×").show_on(hover, focus).transition(0.2)
                        }
                    }.size(300, 60)
                }.align(top_left)
            }"#,
        )
        .unwrap();
        ui.draw(view);
        let cross = el(&ui, &[0, 1, 0, 1]);
        assert!(cross.state_hidden && cross.look.opacity == 0.0);
        assert!(el(&ui, &[0, 0, 1]).state_hidden, "мыши над Stack ещё нет");
        // Спрятанная «Верх» лежит поверх «Низ», но нажимается «Низ».
        assert!(ui.pointer_move([100.0, 100.0]));
        ui.draw(view);
        assert!(ui.pointer_down());
        let e = ui.pointer_up();
        assert!(format!("{e:?}").contains("низ"), "{e:?}");
        // Наведение на карточку показывает крестик.
        assert!(ui.pointer_move([20.0, 230.0]));
        ui.draw(view);
        let cross = el(&ui, &[0, 1, 0, 1]);
        assert!(!cross.state_hidden && cross.look.opacity == 1.0);
        // Мышь ушла — крестик снова спрятан.
        ui.pointer_move([1000.0, 1000.0]);
        ui.draw(view);
        assert!(el(&ui, &[0, 1, 0, 1]).state_hidden);
        let err = UiScreen::parse("screen A { Text(\"a\").show_on(hovr) }")
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains(".show_on(состояние)"), "{err}");
    }

    #[test]
    fn layers_cover_buttons_below_unless_passthrough() {
        let screen = |upper: &str| {
            format!(
                r##"screen A {{
                    Layer("Низ") {{
                        Button("Играть") {{ log("играть") }}.size(200, 100).align(top_left)
                    }}
                    Layer("Окно") {{
                        Rect().size(300, 300).background(#000000).align(top_left)
                        Button("Закрыть") {{ log("закрыть") }}.size(100, 50).align(bottom_right)
                    }}{upper}
                }}"##
            )
        };
        let view = [1920.0, 1080.0];
        let mut ui = UiScreen::parse(&screen("")).unwrap();
        ui.draw(view);
        assert!(
            !ui.pointer_move([50.0, 50.0]),
            "кнопку нижнего слоя закрыла плашка"
        );
        assert!(
            ui.covers([50.0, 50.0]),
            "нажатие забирает интерфейс, не игра"
        );
        assert!(
            ui.pointer_move([1870.0, 1050.0]),
            "кнопка верхнего слоя в углу"
        );
        let mut ui = UiScreen::parse(&screen(".passthrough()")).unwrap();
        ui.draw(view);
        assert!(
            ui.pointer_move([50.0, 50.0]),
            "слой насквозь: кнопка ниже нажимается"
        );
        assert!(
            ui.pointer_move([1870.0, 1050.0]),
            "свои кнопки слоя — как обычно"
        );
        assert!(
            !ui.covers([250.0, 250.0]),
            "плашка слоя насквозь не мешает игре"
        );
        // СЛ.4: редактор правит нижний слой — плашка окна бледнеет.
        let black = |ui: &mut UiScreen| {
            ui.draw(view)
                .quads
                .iter()
                .find(|q| q.color[0] < 0.01 && q.color[1] < 0.01 && q.color[2] < 0.01)
                .map(|q| q.color[3])
        };
        assert!(black(&mut ui).is_some_and(|a| a > 0.99));
        ui.set_focus_layer(Some(0));
        assert!(black(&mut ui).is_some_and(|a| (a - LAYER_PALE).abs() < 0.01));
        ui.set_focus_layer(Some(1));
        assert!(black(&mut ui).is_some_and(|a| a > 0.99));
        // СЛ.5: слой-окно — кнопки ниже не нажимаются ни мышью, ни клавишами.
        let mut ui = UiScreen::parse(
            r##"screen A {
                Layer("Низ") {
                    Button("Играть") { log("играть") }.size(200, 100).align(top_left)
                }
                Layer("Окно") {
                    Button("Закрыть") { log("закрыть") }.size(100, 50).align(bottom_right)
                }.modal()
            }"##,
        )
        .unwrap();
        ui.draw(view);
        assert!(!ui.pointer_move([50.0, 50.0]), "под окном не нажимается");
        assert!(ui.covers([900.0, 500.0]), "окно забирает мышь у игры везде");
        assert!(ui.pointer_move([1870.0, 1050.0]));
        assert_eq!(ui.focusable().len(), 1, "клавишами — только кнопки окна");
        assert!(ui.take_key(UiKey::Home).0, "окно съедает и пустые клавиши");
        assert!(UiScreen::parse("screen A { Rect().modal() }").is_err());
        // Окно, спрятанное до данных (скрипт пишет `screen.okno = true`), не мешает.
        let mut ui = UiScreen::parse(
            r##"screen A {
                Layer("Низ") {
                    Button("Играть") { log("играть") }.size(200, 100).align(top_left)
                }
                Layer("Окно") {
                    Button("Закрыть") { log("закрыть") }.size(100, 50).align(bottom_right)
                }.modal().visible(false).when(screen.okno) { .visible(true) }
            }"##,
        )
        .unwrap();
        ui.draw(view);
        assert!(
            ui.pointer_move([50.0, 50.0]),
            "окно спрятано — кнопка ниже нажимается"
        );
        ui.set_flag("screen.okno", true);
        ui.draw(view);
        assert!(
            !ui.pointer_move([60.0, 60.0]),
            "окно показали — под ним не нажимается"
        );
        assert!(UiScreen::parse("screen A { Column { Layer(\"x\") { } } }").is_err());
        assert!(UiScreen::parse("screen A { Layer() { } }").is_err());
        assert!(UiScreen::parse("screen A { Rect().passthrough() }").is_err());
    }

    /// Вз.2: движение в состоянии играет один раз при входе в него и заново при
    /// следующем входе; дочерний блок с `.opacity(0)` виден, пока родитель наведён.
    #[test]
    fn state_motion_plays_on_entry_and_parts_show_on_hover() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Column {
                    Rect().size(100, 50).background(#FFFFFF)
                    Rect().size(100, 50).background(#00FF00).opacity(0)
                        .hover { .opacity(1) }
                }
                .size(100, 100).background(#000000).press()
                .hover { .animation(pulse, 0.6) }
                .align(top_left)
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        let green = |ui: &mut UiScreen| {
            ui.draw(view)
                .quads
                .iter()
                .find(|q| q.color[1] > 0.9 && q.color[0] < 0.1)
                .map_or(0.0, |q| q.color[3])
        };
        ui.draw(view);
        assert!(!ui.advance(0.1), "без наведения ничего не движется");
        assert!(green(&mut ui) < 0.01, "часть спрятана");
        ui.pointer_move([50.0, 30.0]);
        ui.draw(view);
        assert!(ui.advance(0.3), "вошли в наведение — движение играет");
        assert!(green(&mut ui) > 0.99, "часть видна при наведении");
        ui.advance(0.4);
        assert!(!ui.advance(0.1), "один раз, не по кругу");
        ui.pointer_move([500.0, 500.0]);
        ui.draw(view);
        ui.advance(0.1);
        ui.pointer_move([50.0, 30.0]);
        ui.draw(view);
        assert!(ui.advance(0.1), "снова вошли — играет заново");
    }

    /// Вз.2: `.held { }` — после полсекунды удержания, `.drop_hover { }` — у места,
    /// над которым несут блок.
    #[test]
    fn held_and_drop_hover_states_follow_the_mouse() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row(spacing: 10) {
                    Rect().size(100, 100).background(#FFFFFF).press()
                        .held { .background(#FF0000) }
                    Rect().size(100, 100).background(#FFFFFF).drag(1)
                    Rect().size(100, 100).background(#FFFFFF).drop(put, 2)
                        .drop_hover { .background(#00FF00) }
                }
                .align(top_left)
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        let color = |ui: &mut UiScreen, x: f32| {
            ui.draw(view)
                .quads
                .iter()
                .find(|q| q.rect[0] <= x && x < q.rect[2] && q.rect[1] < 50.0)
                .map(|q| q.color)
                .unwrap()
        };
        ui.draw(view);
        ui.pointer_move([50.0, 50.0]);
        ui.pointer_down();
        assert!(ui.advance(0.3), "удержание ещё ждёт кадров");
        assert!(color(&mut ui, 50.0)[1] > 0.9, "0.3 с — ещё не удержание");
        ui.advance(0.3);
        let c = color(&mut ui, 50.0);
        assert!(c[0] > 0.9 && c[1] < 0.1, "удерживают: {c:?}");
        ui.pointer_up();
        assert!(color(&mut ui, 50.0)[1] > 0.9, "отпустили");
        // Несут второй блок над третьим.
        ui.pointer_move([160.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([200.0, 50.0]);
        ui.pointer_move([270.0, 50.0]);
        assert!(ui.carrying());
        ui.advance(0.6);
        let c = color(&mut ui, 270.0);
        assert!(c[0] < 0.1 && c[1] > 0.9, "над ним несут: {c:?}");
        ui.pointer_up();
        assert!(color(&mut ui, 270.0)[0] > 0.9, "бросили");
    }

    /// Вз.5: `.drag_limit(x)` — блок едет только по горизонтали, `parent` — не выходит
    /// из родителя; бросают туда, где «рука», а не мышь.
    #[test]
    fn drag_limit_keeps_the_block_on_its_rail() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row {
                    Rect().size(100, 100).background(#FFFFFF).drag(1).drag_limit(x, parent)
                    Rect().size(100, 100).background(#FF0000).drop(put, "место")
                }
                .size(400, 100)
                .align(top_left)
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        ui.draw(view);
        ui.pointer_move([50.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([60.0, 60.0]);
        // Мышь ушла вниз и далеко вправо: блок — по рельсу, у правого края родителя.
        ui.pointer_move([900.0, 500.0]);
        let ghost = ui.draw(view).quads.last().unwrap().rect;
        assert_eq!(ghost, [300.0, 0.0, 400.0, 100.0]);
        // Мышь над красным только по x, но ниже него: рука на рельсе — над ним.
        ui.pointer_move([150.0, 400.0]);
        let Some(UiEvent::Click { actions, .. }) = ui.pointer_up() else {
            panic!("брошено на место по рельсу");
        };
        assert_eq!(actions[0].name, "put");
        assert!(UiScreen::parse("screen A { Rect().drag_limit(x) }").is_err());
        assert!(UiScreen::parse("screen A { Rect().drag(1).drag_limit(z) }").is_err());
    }

    #[test]
    fn drag_and_drop_calls_the_function_with_both_values() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Row(spacing: 10) {
                    for item in game.bag {
                        Rect().size(100, 100).background(#FFFFFF)
                            .drag(item.index).drop(move_item, item.index)
                    }
                    Rect().size(100, 100).background(#FF0000).drop(trash, "bin")
                }
                .align(top_left)
            }"##,
        )
        .unwrap();
        ui.set_count("game.bag", 3);
        let view = [1920.0, 1080.0];
        let before = ui.draw(view).quads.len();
        // Щелчок без движения — не перетаскивание.
        ui.pointer_move([50.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([52.0, 51.0]);
        assert!(!ui.carrying());
        assert!(
            matches!(ui.pointer_up(), Some(UiEvent::Click { actions, .. }) if actions.is_empty())
        );
        // Первый предмет — на третий.
        ui.pointer_move([50.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([150.0, 60.0]);
        ui.pointer_move([270.0, 60.0]);
        assert!(ui.carrying());
        let draw = ui.draw(view).clone();
        // Под мышью — ещё один рисунок блока (поверх всего), на месте — бледный след.
        assert_eq!(draw.quads.len(), before + 1);
        let ghost = draw.quads.last().unwrap();
        assert_eq!(ghost.rect, [220.0, 10.0, 320.0, 110.0]);
        assert!(
            draw.quads[0].color[3] < 0.5,
            "след {:?}",
            draw.quads[0].color
        );
        assert_eq!(draw.targets.len(), 4);
        let Some(UiEvent::Click { actions, .. }) = ui.pointer_up() else {
            panic!("брошено на ячейку");
        };
        assert_eq!(actions[0].name, "move_item");
        assert_eq!(
            actions[0].args,
            [syntax::Value::Number(0.0), syntax::Value::Number(2.0)]
        );
        assert!(!ui.carrying());
        assert_eq!(ui.draw(view).quads.len(), before);
        // В корзину.
        ui.pointer_move([150.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([350.0, 50.0]);
        let Some(UiEvent::Click { actions, .. }) = ui.pointer_up() else {
            panic!("брошено в корзину");
        };
        assert_eq!(actions[0].name, "trash");
        assert_eq!(
            actions[0].args,
            [
                syntax::Value::Number(1.0),
                syntax::Value::Text("bin".into())
            ]
        );
        // Мимо — ничего.
        ui.pointer_move([150.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([900.0, 900.0]);
        assert_eq!(ui.pointer_up(), None);
    }

    #[test]
    fn carried_block_scrolls_the_list_at_its_edge() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Scroll {
                    for item in game.bag {
                        Rect().size(200, 100).background(#FFFFFF)
                            .drag(item.index).drop(move_item, item.index)
                    }
                }
                .size(200, 300)
                .align(top_left)
            }"##,
        )
        .unwrap();
        ui.set_count("game.bag", 20);
        let view = [1920.0, 1080.0];
        ui.draw(view);
        ui.pointer_move([100.0, 50.0]);
        ui.pointer_down();
        ui.pointer_move([100.0, 295.0]);
        assert!(ui.carrying());
        // Секунда у нижнего края: прокрутка уехала вниз, под мышью — дальняя ячейка.
        for _ in 0..10 {
            ui.advance(0.1);
            ui.draw(view);
        }
        let Some(UiEvent::Click { actions, .. }) = ui.pointer_up() else {
            panic!("брошено");
        };
        let syntax::Value::Number(to) = actions[0].args[1] else {
            panic!("номер");
        };
        assert!(to >= 8.0, "донесли до {to}");
    }

    #[test]
    fn follow_blocks_hang_over_their_points_without_new_layout() {
        let mut ui = UiScreen::parse(
            r##"layer Hud {
                Rect().size(300, 20).background(#000000).anchor(top_left)
                for enemy in game.enemies {
                    Bar(enemy.hp).size(80, 10).background(#330000).fill(#FF0000)
                        .follow(enemy).offset(0, -8)
                }
            }"##,
        )
        .unwrap();
        ui.set_count("game.enemies", 3);
        for i in 0..3 {
            ui.set_number(&format!("game.enemies.{i}.hp"), 0.5);
        }
        let view = [1920.0, 1080.0];
        // Точек ещё нет — плашек нет, есть только полоса сверху.
        assert_eq!(blocks(ui.draw(view)).len(), 1);
        ui.set_point("game.enemies.0", Some([500.0, 400.0]));
        ui.set_point("game.enemies.2", Some([900.0, 700.0]));
        let draw = ui.draw(view).clone();
        let b = blocks(&draw);
        // Полоса, у каждой видимой плашки фон и заполнение; полоса на месте.
        assert_eq!(b.len(), 1 + 2 * 2);
        assert_eq!(b[0].rect, [0.0, 0.0, 300.0, 20.0]);
        // Середина нижнего края плашки — в точке, и ещё на 8 выше (`.offset`).
        assert_eq!(b[1].rect, [460.0, 382.0, 540.0, 392.0]);
        assert_eq!(b[2].rect, [460.0, 382.0, 500.0, 392.0]);
        assert_eq!(b[3].rect, [860.0, 682.0, 940.0, 692.0]);
        // Точка поехала — плашка за ней, а раскладка та же.
        let built = ui.generation();
        ui.set_point("game.enemies.0", Some([510.0, 380.0]));
        assert!(ui.fresh);
        let draw = ui.draw(view).clone();
        assert_eq!(blocks(&draw)[1].rect, [470.0, 362.0, 550.0, 372.0]);
        assert_eq!(ui.generation(), built);
        // Предмет пропал из виду — его плашки нет.
        ui.set_point("game.enemies.2", None);
        assert_eq!(blocks(ui.draw(view)).len(), 3);
        let e = UiScreen::parse("screen A { Rect().follow(5) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains(".follow(enemy)"), "{e}");
    }

    /// А.2: свечение начинается снаружи обводки и видно из-под неё.
    #[test]
    fn glow_starts_outside_the_outline() {
        let mut ui = UiScreen::parse(
            r##"screen S { Text("Т").font(120).text_outline(#000000, 12).text_glow(#F5A54A, 30) }"##,
        )
        .unwrap();
        let mut layers: Vec<(f32, f32)> = ui
            .draw([1920.0, 1080.0])
            .quads
            .iter()
            .filter_map(|q| match q.kind {
                QuadKind::Glyph { grow, soft, .. } => Some((grow, soft)),
                _ => None,
            })
            .collect();
        assert_eq!(layers.len(), 3, "свечение, обводка, буква");
        let letter = layers.pop().unwrap();
        let outline = layers.pop().unwrap();
        let glow = layers.pop().unwrap();
        assert_eq!(letter, (0.0, 0.0));
        assert!(outline.0 > 0.0 && outline.1 == 0.0, "{outline:?}");
        assert!(
            (glow.0 - outline.0).abs() < 1e-4,
            "свечение — от края обводки: {glow:?}"
        );
        assert!(glow.1 > 0.5, "и выходит за неё: {glow:?}");
    }

    #[test]
    fn a_data_error_in_one_block_does_not_stop_the_others() {
        // Ст.2: у первого блока пути в данных нет, а второй всё равно слушается `.when`.
        let mut ui = UiScreen::parse(
            "screen S { Column { \
             Rect().size(10, 10).background(#000000).opacity(game.missing) \
             Rect().size(10, 10).background(#000000).when(game.on) { .size(50, 50) } \
             } }",
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        ui.draw(view);
        ui.set_flag("game.on", true);
        let draw = ui.draw(view).clone();
        let e = ui.problem().map(ToString::to_string).unwrap_or_default();
        assert!(
            e.contains("game.missing"),
            "ошибка первого блока видна: {e}"
        );
        let widths: Vec<f32> = blocks(&draw)
            .iter()
            .map(|b| b.rect[2] - b.rect[0])
            .collect();
        assert!(widths.contains(&50.0), "второй блок вырос: {widths:?}");
    }

    #[test]
    fn a_number_restyles_only_the_blocks_that_read_it() {
        // Ст.3: новое число пересчитывает вид только у блоков, которые его читают; условие
        // другого блока всё равно срабатывает, когда меняется его путь.
        let mut ui = UiScreen::parse(
            "screen S { Column { \
             Text(\"Монет: \\(game.a)\") \
             Rect().size(10, 10).background(#000000).when(game.b) { .size(50, 50) } \
             Rect().size(10, 10).background(#000000) \
             Text(\"просто текст\") \
             } }",
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        ui.set_number("game.a", 1.0);
        ui.set_flag("game.b", false);
        ui.draw(view);
        ui.take_cost();
        ui.set_number("game.a", 7.0);
        ui.draw(view);
        assert_eq!(ui.take_cost().restyled_blocks, 1);
        assert_eq!(ui.text_inside(&[0, 0]).as_deref(), Some("Монет: 7"));
        ui.set_flag("game.b", true);
        let draw = ui.draw(view).clone();
        assert_eq!(ui.take_cost().restyled_blocks, 1);
        let widths: Vec<f32> = blocks(&draw)
            .iter()
            .map(|b| b.rect[2] - b.rect[0])
            .collect();
        assert!(widths.contains(&50.0), "блок с условием вырос: {widths:?}");
        // Ничего не поменялось — никто не пересчитан.
        ui.set_number("game.a", 7.0);
        ui.draw(view);
        assert_eq!(ui.take_cost().restyled_blocks, 0);
    }

    #[test]
    fn a_screen_shown_again_sees_data_changed_while_away() {
        // Ст.3: данные поменялись, пока был открыт другой экран, — вернувшийся экран
        // показывает новое, а не то, что запомнил.
        let mut ui =
            UiScreen::parse("screen A { Text(\"\\(game.a)\") } screen B { Text(\"b\") }").unwrap();
        let view = [1920.0, 1080.0];
        ui.set_number("game.a", 1.0);
        ui.draw(view);
        assert_eq!(ui.text_inside(&[0]).as_deref(), Some("1"));
        assert!(ui.show("B"));
        ui.draw(view);
        ui.set_number("game.a", 5.0);
        ui.draw(view);
        assert!(ui.show("A"));
        ui.draw(view);
        assert_eq!(ui.text_inside(&[0]).as_deref(), Some("5"));
    }

    #[test]
    fn a_missing_path_stays_reported_until_it_appears() {
        // Ст.3: блок с ошибкой данных не пересчитывается каждый кадр, но ошибка видна,
        // пока путь не появится; появился — блок пересчитан, ошибки нет.
        let mut ui =
            UiScreen::parse("screen S { Column { Text(\"\\(game.nety)\") Text(\"\\(game.a)\") } }")
                .unwrap();
        let view = [1920.0, 1080.0];
        ui.set_number("game.a", 1.0);
        ui.draw(view);
        ui.set_number("game.a", 2.0);
        ui.draw(view);
        assert!(
            ui.problem()
                .is_some_and(|e| e.to_string().contains("game.nety"))
        );
        assert_eq!(ui.text_inside(&[0, 1]).as_deref(), Some("2"));
        ui.set_number("game.nety", 3.0);
        ui.draw(view);
        assert!(ui.problem().is_none());
        assert_eq!(ui.text_inside(&[0, 0]).as_deref(), Some("3"));
    }

    #[test]
    fn mistake_inside_for_stays_visible_after_restyle() {
        // Ошибка в блоках повтора видна, пока её не исправят: пересчёт её не стирает.
        let mut ui = UiScreen::parse("layer M { for m in game.ms { Foo() } }").unwrap();
        ui.set_count("game.ms", 1);
        ui.draw([1920.0, 1080.0]);
        let e = ui.problem().map(ToString::to_string).unwrap_or_default();
        assert!(e.contains("Foo"), "{e}");
        ui.set_count("game.ms", 0);
        ui.draw([1920.0, 1080.0]);
        assert!(ui.problem().is_none());
    }

    #[test]
    fn follow_blocks_behind_a_wall_hide_dim_or_stay() {
        let mut ui = UiScreen::parse(
            r##"layer Hud {
                Rect().size(10, 10).background(#FF0000).follow(game.a)
                Rect().size(10, 10).background(#00FF00).follow(game.b, behind: dim)
                Rect().size(10, 10).background(#0000FF).follow(game.c, behind: show)
            }"##,
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        for (i, p) in ["game.a", "game.b", "game.c"].iter().enumerate() {
            ui.set_point_seen(p, Some([100.0 * (i + 1) as f32, 100.0]), true);
        }
        let alphas = |ui: &mut UiScreen| -> Vec<f32> {
            ui.draw(view).quads.iter().map(|q| q.color[3]).collect()
        };
        assert_eq!(alphas(&mut ui), vec![1.0, 1.0, 1.0]);
        // Все трое за стеной: первый пропал, второй бледный, третий как был.
        for p in ["game.a", "game.b", "game.c"] {
            let at = ui.points[p].0;
            ui.set_point_seen(p, Some(at), false);
        }
        assert_eq!(alphas(&mut ui), vec![FOLLOW_DIM, 1.0]);
        let e = UiScreen::parse("screen A { Rect().follow(game.a, behind: half) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("behind: dim"), "{e}");
    }

    #[test]
    fn drop_needs_a_function_and_a_value() {
        let e = UiScreen::parse("screen A { Rect().drop(5) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains(".drop(move_item, item.index)"), "{e}");
        let e = UiScreen::parse("screen A { Rect().drop(close, 1) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("функция и значение"), "{e}");
    }

    #[test]
    fn anchored_hud_bar_sits_in_the_corner() {
        let mut ui = UiScreen::parse(
            "layer Hud { Rect().size(260, 10).background(#7FD36B).anchor(bottom_left, margin: 24) }",
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        assert_eq!(blocks(&draw)[0].rect, [24.0, 1046.0, 284.0, 1056.0]);
    }

    #[test]
    fn text_is_measured_and_its_letters_sit_inside() {
        let mut ui = UiScreen::parse(
            r##"screen A {
                Column {
                    Text("Играть").font(40).color(#F5A54A)
                }
                .padding(20)
                .background(#000000)
                .align(top_left)
                .opacity(0.5)
            }"##,
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let panel = blocks(&draw)[0].rect;
        let glyphs: Vec<_> = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .collect();
        assert_eq!(glyphs.len(), 6);
        // Панель обнимает текст: ширина текста плюс два отступа, высота строки 40 × 1.25.
        assert!(panel[2] > 100.0 && panel[2] < 300.0, "{panel:?}");
        assert!((panel[3] - (40.0 + 50.0)).abs() < 1.0, "{panel:?}");
        for g in &glyphs {
            // С запасом поля вокруг буквы (несколько пикселей).
            assert!(g.rect[0] > 15.0 && g.rect[2] < panel[2], "{:?}", g.rect);
            assert!(g.rect[1] > 10.0 && g.rect[3] < panel[3], "{:?}", g.rect);
            assert!((g.color[3] - 0.5).abs() < 1e-6, "прозрачность родителя");
        }
        assert!(!ui.atlas().is_empty());
    }

    #[test]
    fn blocks_are_found_under_the_pointer() {
        let mut s = UiScreen::parse(
            "screen Main {\n    Column {\n        Rect().size(100, 50).background(#FF0000)\n        Text(\"Привет\")\n    }\n}",
        )
        .unwrap();
        let draw = s.draw([1920.0, 1080.0]).clone();
        // Корень, столбец, прямоугольник, текст: родитель раньше детей.
        let paths: Vec<Vec<usize>> = draw.blocks.iter().map(|b| b.path.clone()).collect();
        assert_eq!(paths, [vec![], vec![0], vec![0, 0], vec![0, 1]]);
        let r = s.block_rect(&[0, 0]).unwrap();
        let mid = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
        assert_eq!(s.block_at(mid), Some(vec![0, 0]));
        assert_eq!(s.block_at([1.0, 1.0]), None, "мимо всего — только корень");
        assert_eq!(s.text_inside(&[0]).as_deref(), Some("Привет"));
        assert_eq!(s.element(&[0, 1]).unwrap().type_name, "Text");
        assert!(s.element(&[5]).is_none());
    }

    #[test]
    fn layout_is_cached_until_the_window_changes() {
        let mut ui =
            UiScreen::parse("screen A { Rect().size(10, 10).background(#FFFFFF) }").unwrap();
        let a = ui.draw([800.0, 600.0]) as *const UiDraw;
        let b = ui.draw([800.0, 600.0]) as *const UiDraw;
        assert_eq!(a, b);
        assert!(ui.fresh);
    }

    #[test]
    fn second_screen_keeps_its_own_texts() {
        let mut ui = UiScreen::parse(
            r#"screen A { Text("один") }
               screen B { Text("два слова") }"#,
        )
        .unwrap();
        assert_eq!(ui.names().collect::<Vec<_>>(), ["A", "B"]);
        let a = ui.draw([1920.0, 1080.0]).quads.len();
        assert!(ui.show("B"));
        let b = ui.draw([1920.0, 1080.0]).quads.len();
        assert_eq!((a, b), (4, 8));
        assert!(!ui.show("C"));
    }

    #[test]
    fn empty_file_is_an_error() {
        assert_eq!(UiScreen::parse("// пусто").err(), Some(UiError::Empty));
    }

    /// Экран с подключёнными файлами из памяти: путь → текст.
    fn with_files(src: &str, files: &[(&str, &str)]) -> Result<UiScreen, UiError> {
        UiScreen::parse_with(src, "экран.rui", &mut |path| {
            files
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, t)| (*t).to_owned())
                .ok_or_else(|| "нет такого файла".to_owned())
        })
    }

    fn el<'a>(ui: &'a UiScreen, path: &[usize]) -> &'a Element {
        let mut e = &ui.screens[ui.current].root;
        for i in path {
            e = &e.children[*i];
        }
        e
    }

    fn bg(e: &Element) -> [u8; 3] {
        let c = e.look.background.expect("есть фон");
        let to = |v: f32| {
            let s = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0).round() as u8
        };
        [to(c.r), to(c.g), to(c.b)]
    }

    const THEMES: &str = r##"
        theme Forge {
            panel = #111111
            accent = #F5A54A
            gap = 12
            gap_big = var(gap) * 2
        }
        theme Ice {
            panel = #0A1A2A
            accent = #6BB8F5
            gap = 8
            gap_big = var(gap) * 2
        }
    "##;

    #[test]
    fn ladder_kind_class_nested_own() {
        let styles = r##"
            style Rect { .background(#010101).radius(4) }
            style big { .background(#020202) }
            style Menu {
                Rect { .background(#030303) }
            }
            style Rect { .radius(9) }
        "##;
        let ui = with_files(
            r##"
            head { styles("styles/a") }
            screen Menu {
                Column {
                    Rect().size(10)
                    Rect().class(big).size(10)
                    Rect().class(big).background(#040404)
                }
            }
            "##,
            &[("styles/a", styles)],
        )
        .unwrap();
        // Вложенный «Menu Rect» сильнее и класса, и вида.
        assert_eq!(bg(el(&ui, &[0, 0])), [3, 3, 3]);
        assert_eq!(bg(el(&ui, &[0, 1])), [3, 3, 3]);
        // Модификатор у самого блока сильнее всех.
        assert_eq!(bg(el(&ui, &[0, 2])), [4, 4, 4]);
        // На одной ступени побеждает записанное позже.
        assert_eq!(el(&ui, &[0, 0]).look.radius, 9.0);
        // «Откуда взялось».
        let why = ui.explain();
        assert!(
            why.contains(".background ← style Menu Rect (styles/a.rui, строка 5)"),
            "{why}"
        );
        assert!(why.contains(".background ← у блока (строка 7)"), "{why}");
    }

    #[test]
    fn theme_base_styles_sit_under_everything() {
        // Системная тема: базовые стили всех видов блоков и буквы экрана.
        let ui = with_files(
            r#"head { theme("system:forge") }
            screen S { Column { Button("Да") Rect().size(4) Text("т") } }"#,
            &[],
        )
        .unwrap();
        assert_eq!(ui.theme(), Some("Forge"));
        // Цвета forge — роли Material 3 из оранжевого seed (МЭ.4).
        let roles = colors::scheme_vars(colors::SchemeOf {
            seed: [0xF5, 0xA5, 0x4A, 255],
            dark: true,
            variant: material_colors::dynamic_color::Variant::Fidelity,
            contrast: 0.0,
        });
        let role = |n: &str| match roles.iter().find(|(k, _)| k == n) {
            Some((_, syntax::Value::Color([r, g, b, _]))) => [*r, *g, *b],
            other => panic!("{n}: {other:?}"),
        };
        assert_eq!(bg(el(&ui, &[0, 0])), role("surface_container_high"));
        assert_eq!(el(&ui, &[0, 1]).look.radius, 12.0, "radius_s");
        let Kind::Text(t) = &el(&ui, &[0, 2]).kind else {
            panic!("ждали текст")
        };
        assert_eq!(t.size, 24.0);
        let [r, g, b] = role("on_surface");
        assert!(
            (t.color.r - Color::from_srgb8(r, g, b).r).abs() < 1e-4,
            "{:?} {:?}",
            t.color,
            Color::from_srgb8(r, g, b)
        );
        assert!(ui.weak_colors().is_empty(), "{:?}", ui.weak_colors());
        let light = with_files(r#"head { theme("system:light") } screen S { }"#, &[]).unwrap();
        assert!(light.weak_colors().is_empty(), "{:?}", light.weak_colors());
        // Файл стилей поверх: даже стиль вида сильнее класса из темы; модификатор у
        // блока — сильнее всех.
        let theme = r##"
            theme Mine {
                accent = #0000FF
                style Rect { .background(var(accent)).radius(7) }
                style Rect.big { .background(#050505) }
            }
            theme Other {
                accent = #00FF00
                style Rect { .radius(2) }
            }
        "##;
        let mut ui = with_files(
            r#"head { theme("t") styles("s") }
            screen S { Rect().size(4) Rect().class(big).size(4) Rect().size(4).radius(1) Text("т") }"#,
            &[("t", theme), ("s", "style Rect.big { .radius(3) } style Rect { .background(#020202) }")],
        )
        .unwrap();
        assert_eq!(bg(el(&ui, &[0])), [2, 2, 2]);
        assert_eq!(bg(el(&ui, &[1])), [2, 2, 2]);
        assert_eq!(el(&ui, &[0]).look.radius, 7.0);
        assert_eq!(el(&ui, &[1]).look.radius, 3.0);
        assert_eq!(el(&ui, &[2]).look.radius, 1.0);
        assert!(ui.explain().contains("тема Mine"), "{}", ui.explain());
        // Другая тема — её базовые стили, прежние не действуют.
        assert!(ui.set_theme("Other").unwrap());
        assert_eq!(el(&ui, &[0]).look.radius, 2.0);
        // У темы без переменных font/text буквы экрана обычные.
        let Kind::Text(t) = &el(&ui, &[3]).kind else {
            panic!("ждали текст")
        };
        assert_eq!(t.size, model::DEFAULT_FONT);
    }

    /// Слои и ввод (МЭ.6а): слой экрана из `.layer` или роли; модальный экран съедает
    /// все клавиши, а «Назад» с первого экрана просит `close()`; остальные съедают только
    /// то, что что-то сделало. `.expand` раскрывает и даёт состояние `open`.
    #[test]
    fn layers_decide_who_eats_a_key() {
        let mut menu = UiScreen::parse(
            r#"screen Pause {
                Column { Button("Дальше") Button("Настройки") { open(Options) } }
            }.layer(menu)
            screen Options { Column { Button("Звук") } }.layer(menu)"#,
        )
        .unwrap();
        menu.draw([1920.0, 1080.0]);
        assert_eq!(menu.layer(), model::Layer::Menu);
        assert!(menu.modal());
        assert_eq!(menu.take_key(UiKey::Next), (true, None));
        assert_eq!(menu.take_key(UiKey::Next), (true, None));
        let (eaten, _) = menu.take_key(UiKey::Activate);
        assert!(eaten);
        assert_eq!(menu.current(), "Options");
        menu.draw([1920.0, 1080.0]);
        assert_eq!(menu.take_key(UiKey::Back), (true, None), "назад на Pause");
        assert_eq!(menu.current(), "Pause");
        match menu.take_pad(UiPad::Back) {
            (true, Some(UiEvent::Click { actions, .. })) => assert_eq!(actions[0].name, "close"),
            other => panic!("{other:?}"),
        }
        // HUD: пустой ничего не ест, «Назад» пропускает к паузе.
        let mut hud = UiScreen::parse("screen Hud { Text(\"100\") }").unwrap();
        hud.draw([1920.0, 1080.0]);
        assert_eq!(hud.layer(), model::Layer::Hud);
        assert_eq!(hud.take_key(UiKey::Next), (false, None));
        assert_eq!(hud.take_key(UiKey::Back), (false, None));
        // Роли сюжета — в слое story, пузырь — в world.
        let story = UiScreen::parse(
            "screen Say { Text(\"…\") }.role(say) screen B { Text(\"…\") }.role(bubble)",
        )
        .unwrap();
        assert_eq!(story.layer(), model::Layer::Story);
        assert!(!story.modal());
        let s = |name: &str| story.screens.iter().find(|s| s.name == name).unwrap().layer;
        assert_eq!(s("B"), model::Layer::World);
        // Раскрывашка.
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column {
                    Row { Text("Ещё") }.expand($game.more).background(#000000).state_layer(off)
                        .open { .background(#00FF00) }
                    Text("Тело").visible(game.more)
                }.align(top_left)
            }"#,
        )
        .unwrap();
        ui.set_flag("game.more", false);
        let r = ui.draw([1920.0, 1080.0]).targets[0].rect;
        ui.pointer_move([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]);
        ui.pointer_down();
        ui.pointer_up();
        assert_eq!(
            ui.take_changes()[0].value,
            syntax::Value::Name("true".into())
        );
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [0, 255, 0], "раскрыто — open");
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        assert!(e("screen S { }.layer(top)").contains("ярус экрана в стопке игры — system, popup"));
        assert!(e("screen S { Row { }.layer(menu) }").contains("только у экрана"));
        assert!(e("screen S { }.layer(menu).layer(hud)").contains("один ярус"));
        // Окно затемняет мир под собой.
        let dialog = UiScreen::parse("screen Ask { Text(\"Выйти?\") }.layer(dialog)").unwrap();
        let scrim = dialog.screens[0].root.look.background.unwrap();
        assert!(
            (scrim.a - 82.0 / 255.0).abs() < 1e-3 && scrim.r == 0.0,
            "{scrim:?}"
        );
    }

    /// Виды элемента (МЭ.5): `.look(filled)` выбирает вид из темы, как стиль по классу;
    /// с `.tone(error)` — опасная кнопка.
    #[test]
    fn looks_pick_a_style_of_the_same_element() {
        let ui = with_files(
            r#"head { theme("system:light") }
            screen S {
                Column {
                    Button("Обычная")
                    Button("Главная").look(filled)
                    Button("Рамка").look(outlined)
                    Button("Удалить").look(filled).tone(error)
                }
            }"#,
            &[],
        )
        .unwrap();
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        let roles = colors::scheme_vars(colors::SchemeOf {
            seed: [0x2F, 0x6F, 0xEB, 255],
            dark: false,
            variant: material_colors::dynamic_color::Variant::Fidelity,
            contrast: 0.0,
        });
        let role = |n: &str| match roles.iter().find(|(k, _)| k == n) {
            Some((_, syntax::Value::Color([r, g, b, _]))) => [*r, *g, *b],
            other => panic!("{n}: {other:?}"),
        };
        assert_eq!(bg(el(&ui, &[0, 0])), role("surface_container_high"));
        assert_eq!(bg(el(&ui, &[0, 1])), role("primary"));
        let outlined = el(&ui, &[0, 2]);
        assert_eq!(outlined.look.background.map(|c| c.a), Some(0.0));
        assert!(outlined.look.border.is_some_and(|(_, w)| w == 1.0));
        assert_eq!(bg(el(&ui, &[0, 3])), role("error"), "опасная кнопка");
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        assert!(e("screen S { Button(\"a\").look(filled).look(text) }").contains("один вид"));
        assert!(e("style Button { .look(filled) } screen S { Button(\"a\") }").contains("у блока"));
        assert!(e("screen S { Button(\"a\").look(Big) }").contains(".look: один вид"));
    }

    /// Слой состояния (МЭ.4): у блока с поведением наведение и нажатие сами подсвечивают
    /// фон цветом содержимого (8 % и 10 %, смешение в sRGB); тема меняет силы,
    /// `.state_layer(off)` выключает.
    #[test]
    fn state_layer_lights_up_anything_interactive() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column(spacing: 10) {
                    Rect().size(40, 40).press().background(#000000).color(#FFFFFF)
                    Rect().size(40, 40).press().background(#000000).color(#FFFFFF)
                        .var(state_hover: 0.5)
                    Rect().size(40, 40).press().background(#000000).color(#FFFFFF)
                        .state_layer(off)
                    Rect().size(40, 40).background(#000000).color(#FFFFFF)
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        let targets = ui.draw([1920.0, 1080.0]).targets.clone();
        assert_eq!(targets.len(), 3);
        let mid = |r: [f32; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let at = |ui: &mut UiScreen, i: usize| {
            ui.pointer_move(mid(targets[i].rect));
            ui.draw([1920.0, 1080.0]);
            bg(el(ui, &[0, i]))
        };
        assert_eq!(at(&mut ui, 0), [20, 20, 20], "наведение 8 %");
        ui.pointer_down();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [26, 26, 26], "нажатие 10 %");
        ui.pointer_up();
        assert_eq!(at(&mut ui, 1), [127, 127, 127], "сила из переменной");
        assert_eq!(bg(el(&ui, &[0, 0])), [0, 0, 0], "мышь ушла");
        assert_eq!(at(&mut ui, 2), [0, 0, 0], ".state_layer(off)");
        let e = UiScreen::parse("screen S { Rect().press().state_layer(maybe) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains(".state_layer(off)"), "{e}");
    }

    /// Цвета темы (МЭ.3): палитра Material видна всегда; тема с `seed` получает роли
    /// M3 и тоновые палитры; `.tone(…)` подменяет `primary` внутри блока, в том числе
    /// своим цветом темы; роль, заданная темой, сильнее посчитанной.
    #[test]
    fn theme_colors_come_from_one_seed() {
        let ui = UiScreen::parse("screen S { Rect().size(4).background(var(teal_700)) }").unwrap();
        assert_eq!(bg(el(&ui, &[0])), [0x00, 0x79, 0x6B]);
        let theme = r##"
            theme Seed {
                seed = var(blue_500)
                scheme = dark
                surface = #101010
                success = #2E7D32
                style Rect { .background(var(primary)) }
            }
        "##;
        let ui = with_files(
            r#"head { theme("t") }
            screen S {
                Rect().size(4)
                Rect().size(4).tone(error)
                Rect().size(4).tone(success)
                Rect().size(4).background(var(surface))
                Rect().size(4).tone(success).background(var(on_primary))
                Rect().size(4).background(var(primary_80))
            }"#,
            &[("t", theme)],
        )
        .unwrap();
        let ours = colors::scheme_vars(colors::SchemeOf {
            seed: [0x21, 0x96, 0xF3, 255],
            dark: true,
            variant: material_colors::dynamic_color::Variant::TonalSpot,
            contrast: 0.0,
        });
        let role = |n: &str| match ours.iter().find(|(k, _)| k == n) {
            Some((_, syntax::Value::Color([r, g, b, _]))) => [*r, *g, *b],
            other => panic!("{n}: {other:?}"),
        };
        assert_eq!(bg(el(&ui, &[0])), role("primary"));
        assert_eq!(bg(el(&ui, &[1])), role("error"), ".tone(error)");
        assert_eq!(bg(el(&ui, &[2])), [0x2E, 0x7D, 0x32], "свой цвет");
        assert_eq!(
            bg(el(&ui, &[3])),
            [0x10, 0x10, 0x10],
            "роль из темы сильнее"
        );
        let on = colors::tone_group([0x2E, 0x7D, 0x32, 255], true)[0];
        assert_eq!(bg(el(&ui, &[4])), [on[0], on[1], on[2]]);
        assert_eq!(bg(el(&ui, &[5])), role("primary_80"));
        assert!(
            ui.weak_colors().is_empty(),
            "тёмная surface из темы и светлый on_surface схемы читаются: {:?}",
            ui.weak_colors()
        );
        let grey = with_files(
            r#"head { theme("t") } screen S { }"#,
            &[(
                "t",
                "theme G { seed = #2196F3 scheme = light on_primary = var(primary_50) }",
            )],
        )
        .unwrap();
        let weak = grey.weak_colors();
        assert!(
            weak.len() == 1 && weak[0].starts_with("on_primary на primary: контраст"),
            "{weak:?}"
        );
        let e = |t: &str, src: &str| {
            with_files(src, &[("t", t)])
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default()
        };
        assert!(
            e(
                "theme A { seed = #F5A54A scheme = dusk }",
                r#"head { theme("t") } screen S { }"#
            )
            .contains("dark или light")
        );
        assert!(
            e(
                "theme A { seed = 5 }",
                r#"head { theme("t") } screen S { }"#
            )
            .contains("seed")
        );
        assert!(
            e(
                "theme A { accent = #FF0000 }",
                r#"head { theme("t") } screen S { Rect().tone(warn) }"#
            )
            .contains("нет цвета «warn»")
        );
    }

    /// Переменные по умолчанию `vars { }` (раунд 6): файл стилей несёт свои цвета и
    /// работает с любой темой; переменная темы сильнее.
    #[test]
    fn file_vars_fill_what_the_theme_lacks() {
        let styles = "vars {\n    stamina = #7FD36B\n    bar = var(stamina)\n    pad = var(gap) * 2\n}\nstyle Rect { .background(var(bar)) .padding(var(pad)) }\n";
        let bg = |ui: &UiScreen| {
            let c = el(ui, &[0]).look.background.unwrap().to_srgb_array();
            c.map(|v| (v * 255.0).round() as u8)
        };
        // Системная тема ничего не знает о выносливости — берётся из vars.
        let ui = with_files(
            r#"head { theme("system:forge") styles("s") } screen S { Rect() }"#,
            &[("s", styles)],
        )
        .unwrap();
        assert_eq!(bg(&ui)[..3], [0x7F, 0xD3, 0x6B]);
        assert_eq!(
            el(&ui, &[0]).placement.padding[0],
            28.0,
            "vars видят переменные темы"
        );
        // Тема со своей переменной сильнее.
        let ui = with_files(
            r#"head { theme("t") styles("s") } screen S { Rect() }"#,
            &[
                ("t", "theme T { stamina = #010203 gap = 5 }"),
                ("s", styles),
            ],
        )
        .unwrap();
        assert_eq!(bg(&ui)[..3], [1, 2, 3]);
        assert_eq!(el(&ui, &[0]).placement.padding[0], 10.0);
        // Без темы — тоже работают; нет нигде — прежняя ошибка.
        let ui = UiScreen::parse("vars { c = #102030 }\nscreen S { Rect().background(var(c)) }")
            .unwrap();
        assert_eq!(bg(&ui)[..3], [0x10, 0x20, 0x30]);
        let e = UiScreen::parse("vars { c = #102030 }\nscreen S { Rect().background(var(d)) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("нет переменной «d»"), "{e}");
        let e = UiScreen::parse("vars { c = 1 c = 2 }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("уже есть"), "{e}");
    }

    #[test]
    fn system_themes_cover_every_block_kind() {
        for (name, text) in SYSTEM_THEMES {
            let doc = syntax::parse_file(text, 0).unwrap();
            assert_eq!(doc.themes.len(), 1, "{name}");
            let t = &doc.themes[0];
            for kind in model::KINDS {
                assert!(
                    t.styles
                        .iter()
                        .any(|r| r.selector.kind.as_deref() == Some(*kind)),
                    "в теме {name} нет базового стиля {kind}"
                );
            }
            // Тема собирается: экран со всеми видами блоков.
            let ui = with_files(
                &format!(
                    r#"head {{ theme("system:{name}") }}
                    screen S {{ Column {{ Text("a") Button("b") Bar(0.5)
                        Slider($settings.v, from: 0, to: 1) Toggle($settings.on) TextField($settings.name)
                        Rect().size(4) Spacer() Icon("star") }} }}"#
                ),
                &[],
            );
            assert!(ui.is_ok(), "{name}: {:?}", ui.err());
        }
        let e = with_files(
            r#"head { theme("system:nope") } screen S { Text("a") }"#,
            &[],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(
            e.contains("system:forge") && e.contains("system:light"),
            "{e}"
        );
        let e = with_files(
            r#"head { styles("system:forge") } screen S { Text("a") }"#,
            &[],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.contains("theme(...)"), "{e}");
    }

    #[test]
    fn theme_and_styles_files_have_own_extensions() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::create_dir_all(dir.join("styles")).unwrap();
        std::fs::write(
            dir.join("themes/t.ruit"),
            "theme T { c = #030303 style Rect { .background(var(c)) } }",
        )
        .unwrap();
        std::fs::write(dir.join("styles/s.ruis"), "style big { .radius(5) }").unwrap();
        std::fs::write(dir.join("styles/old.rui"), "style old { .radius(6) }").unwrap();
        std::fs::write(
            dir.join("a.rui"),
            r#"head { theme("themes/t") styles("styles/s") styles("styles/old.rui") }
            screen S { Rect().size(4).class(big) Rect().size(4).class(old) }"#,
        )
        .unwrap();
        let ui = UiScreen::load(&dir, "a.rui").unwrap();
        assert_eq!(bg(el(&ui, &[0])), [3, 3, 3]);
        assert_eq!(el(&ui, &[0]).look.radius, 5.0);
        assert_eq!(el(&ui, &[1]).look.radius, 6.0);
        let files: Vec<String> = ui
            .files()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, ["a.rui", "t.ruit", "s.ruis", "old.rui"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn class_beats_kind_and_later_file_wins() {
        let a = "style Rect { .background(#010101) } style big { .background(#020202) }";
        let b = "style Rect { .background(#050505) }";
        let ui = with_files(
            r#"head { styles("a") styles("b") }
            screen S { Rect().size(4) Rect().class(big).size(4) }"#,
            &[("a", a), ("b", b)],
        )
        .unwrap();
        assert_eq!(bg(el(&ui, &[0])), [5, 5, 5]);
        assert_eq!(bg(el(&ui, &[1])), [2, 2, 2]);
    }

    #[test]
    fn nested_styles_reach_any_depth_but_only_inside() {
        let styles = r##"
            style Menu { Button { .background(#0A0A0A) } }
            style Menu.wide { Rect { .width(500) } }
        "##;
        // Button — пока просто имя вида блока: в стилях это любое слово с большой буквы.
        let ui = with_files(
            r#"head { styles("s") }
            screen S {
                Column { Rect().size(4) }
                Stack { Column { Rect().size(4) } }.class(menu)
            }"#,
            &[("s", styles)],
        )
        .unwrap();
        // Экран не Menu — вложенные стили не действуют.
        assert!(el(&ui, &[0, 0]).look.background.is_none());
        let ui = with_files(
            r#"head { styles("s") }
            screen Menu { Stack { Column { Rect().size(4) } } }"#,
            &[("s", "style Menu { Rect { .background(#0B0B0B) } }")],
        )
        .unwrap();
        assert_eq!(bg(el(&ui, &[0, 0, 0])), [11, 11, 11]);
    }

    #[test]
    fn variables_come_from_theme_and_can_be_overridden_inside() {
        let styles = r##"
            style Rect { .background(var(accent)).radius(var(gap_big)) }
            style ice { .var(accent: #6BB8F5) }
        "##;
        let mut ui = with_files(
            r#"head { theme("themes/base") styles("styles/s") }
            screen S {
                Column(spacing: var(gap)) { Rect().size(4) }
                Column { Stack { Rect().size(4) } }.class(ice)
            }"#,
            &[("themes/base", THEMES), ("styles/s", styles)],
        )
        .unwrap();
        assert_eq!(ui.themes(), ["Forge", "Ice"]);
        assert_eq!(ui.theme(), Some("Forge"));
        assert_eq!(bg(el(&ui, &[0, 0])), [0xF5, 0xA5, 0x4A]);
        assert_eq!(el(&ui, &[0, 0]).look.radius, 24.0);
        assert_eq!(el(&ui, &[0]).placement.spacing, 12.0);
        // Переопределение действует на всё внутри, на любой глубине.
        assert_eq!(bg(el(&ui, &[1, 0, 0])), [0x6B, 0xB8, 0xF5]);
        // Смена темы — другие значения, новая сборка (и атлас букв).
        let g = ui.generation();
        assert!(ui.set_theme("Ice").unwrap());
        assert!(ui.generation() > g);
        assert_eq!(bg(el(&ui, &[0, 0])), [0x6B, 0xB8, 0xF5]);
        assert_eq!(el(&ui, &[0]).placement.spacing, 8.0);
        assert!(!ui.set_theme("Нет").unwrap());
    }

    /// Редактор перечитывает файл после каждой правки (Роман, 2026-12-06: «кадры
    /// падают»): язык, тема и прежний экран даются до сборки, и экран собирается один раз,
    /// забирая у прежнего готовые тексты.
    #[test]
    fn load_before_builds_once_with_old_letters() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-before-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(dir.join("themes/base.rui"), THEMES).unwrap();
        let src = r#"head { theme("themes/base") }
            screen S { Column(spacing: var(gap)) { Text("Привет") } }"#;
        std::fs::write(dir.join("a.rui"), src).unwrap();
        let mut old = UiScreen::load(&dir, "a.rui").unwrap();
        old.set_number("game.hp", 7.0);
        old.draw([800.0, 600.0]);
        let before = Before {
            lang: Some("en"),
            theme: Some("Ice"),
            old: Some(&mut old),
            ..Before::default()
        };
        let mut new = UiScreen::load_before(&dir, "a.rui", None, before).unwrap();
        assert_eq!(new.generation() >> 32, 1, "одна сборка");
        assert_eq!((new.lang(), new.theme()), ("en", Some("Ice")));
        assert_eq!(el(&new, &[0]).placement.spacing, 8.0);
        assert!(
            new.data().get("game.hp").is_some(),
            "данные прежнего экрана"
        );
        assert!(!new.text.atlas().is_empty(), "буквы прежнего экрана");
        assert!(new.files().iter().any(|f| f.ends_with("base.rui")));
        // Тема, которой нет, — первая; ошибка в тексте оставляет буквы прежнему экрану.
        let before = Before {
            theme: Some("Нет"),
            old: Some(&mut new),
            ..Before::default()
        };
        let other = UiScreen::load_before(&dir, "a.rui", None, before).unwrap();
        assert_eq!(other.theme(), Some("Forge"));
        let mut kept = other;
        let letters = kept.text.atlas().len();
        let before = Before {
            old: Some(&mut kept),
            ..Before::default()
        };
        let bad = "screen S { Column(spacing: var(nope)) { Text(\"а\") } }";
        assert!(UiScreen::load_before(&dir, "a.rui", Some(bad), before).is_err());
        assert_eq!(kept.text.atlas().len(), letters);
        assert!(!kept.text.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.1: свой шрифт из `ui/fonts` зовут по имени файла; моноширинный шрифт делает
    /// строку узких букв шире, чем встроенный Inter; неизвестное имя — ошибка со списком.
    #[test]
    fn project_fonts_are_called_by_file_name() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        let mono = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../engine-content/fonts/JetBrainsMono-Regular.ttf"
        );
        std::fs::copy(mono, dir.join("fonts/Mono.ttf")).unwrap();
        let src = r#"screen S {
            Column {
                Text("iiiiiiii").font(30)
                Text("iiiiiiii").font(30, "Mono")
                Column { Text("iiiiiiii").font(30) }.font("mono")
            }.align(top_left)
        }"#;
        std::fs::write(dir.join("s.rui"), src).unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        ui.draw([1920.0, 1080.0]);
        let w = |ui: &UiScreen, p: &[usize]| {
            let r = ui.block_rect(p).unwrap();
            r[2] - r[0]
        };
        let (inter, mono, inherited) = (w(&ui, &[0, 0]), w(&ui, &[0, 1]), w(&ui, &[0, 2, 0]));
        assert!(mono > inter * 1.5, "Mono {mono} против Inter {inter}");
        assert!(
            (inherited - mono).abs() < 1.0,
            "шрифт берётся у предка: {inherited}"
        );
        let bad = src.replace("\"Mono\"", "\"Pixel\"");
        // Нет шрифта (Вт.15): экран собран, ошибка — в problem().
        let ui = UiScreen::load_text(&dir, "s.rui", &bad).unwrap();
        let err = ui.problem().map(|e| e.to_string()).unwrap_or_default();
        assert!(err.contains("Pixel") && err.contains("Mono"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Букв нет в Inter — они берутся из шрифта в `ui/fonts`, даже если он не выбран:
    /// редактор рисовал вместо японских пустые квадраты, а игра — буквы.
    #[test]
    fn letters_missing_in_inter_come_from_project_fonts() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-jp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        let jp = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../ui/fonts/NotoSansJP-ui.ttf"
        );
        std::fs::copy(jp, dir.join("fonts/Jp.ttf")).unwrap();
        std::fs::write(dir.join("s.rui"), "screen S { Text(\"設定\") }").unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let letters: Vec<_> = ui
            .draw([1920.0, 1080.0])
            .quads
            .iter()
            .filter_map(|q| match q.kind {
                QuadKind::Glyph { uv, .. } => Some(uv),
                _ => None,
            })
            .collect();
        assert_eq!(letters.len(), 2);
        assert_ne!(letters[0], letters[1], "оба знака — один и тот же квадрат");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Шрифт языка: `fonts: { "Inter": "Mono" }` в файле языка — при этом языке тексты,
    /// где написан Inter или ничего, берут Mono; при другом языке — снова Inter.
    #[test]
    fn a_language_can_swap_the_font() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-langfont-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        std::fs::create_dir_all(dir.join("lang")).unwrap();
        let mono = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../engine-content/fonts/JetBrainsMono-Regular.ttf"
        );
        std::fs::copy(mono, dir.join("fonts/Mono.ttf")).unwrap();
        std::fs::write(
            dir.join("lang/ru.ron"),
            r#"( name: "Русский", texts: { "w": "iiiiiiii" } )"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("lang/en.ron"),
            r#"( name: "English", texts: { "w": "iiiiiiii" }, fonts: { "Inter": "Mono" } )"#,
        )
        .unwrap();
        let src = r#"screen S { Text(tr("w")).font(30).align(top_left) }"#;
        std::fs::write(dir.join("s.rui"), src).unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        ui.set_texts(Texts::load(&dir.join("lang"), "ru").unwrap())
            .unwrap();
        let w = |ui: &mut UiScreen| {
            ui.draw([1920.0, 1080.0]);
            let r = ui.block_rect(&[0]).unwrap();
            r[2] - r[0]
        };
        let inter = w(&mut ui);
        ui.set_lang("en").unwrap();
        let mono = w(&mut ui);
        assert!(mono > inter * 1.5, "en берёт Mono: {mono} против {inter}");
        ui.set_lang("ru").unwrap();
        assert!((w(&mut ui) - inter).abs() < 1.0, "ru — снова Inter");
        let mono_data = std::fs::read(dir.join("fonts/Mono.ttf")).unwrap();
        assert!(reyvec_text::font_covers(&mono_data, "Hello"));
        assert!(!reyvec_text::font_covers(&mono_data, "日本"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Правка экрана в редакторе (Роман, 2026-12-08: «изменение экранов сильно садит
    /// фпс»): новая сборка того же файла берёт у прежней прочитанные картинки и живые
    /// фоны с теми же ключами — видеокарта не грузит их и не собирает фон заново. Файл,
    /// который поменялся, читается снова.
    #[test]
    fn reload_keeps_images_and_effects_until_their_files_change() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("images")).unwrap();
        std::fs::create_dir_all(dir.join("fx")).unwrap();
        let png = |v: u8, side: u32| {
            let mut bytes = Vec::new();
            let mut enc = png::Encoder::new(&mut bytes, side, side);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&vec![v; (side * side * 4) as usize])
                .unwrap();
            drop(w);
            bytes
        };
        std::fs::write(dir.join("images/p.png"), png(200, 4)).unwrap();
        std::fs::write(dir.join("fx/f.slang"), "float4 effect() { return 1; }").unwrap();
        let src = r#"screen S {
            Rect().size(64, 64).background(image("images/p.png"))
            Rect().size(64, 64).background(shader("fx/f.slang"))
        }"#;
        std::fs::write(dir.join("s.rui"), src).unwrap();
        let keys = |ui: &mut UiScreen| {
            let d = ui.draw([400.0, 300.0]);
            (d.images[0].key, d.effects[0].key)
        };
        let mut old = UiScreen::load(&dir, "s.rui").unwrap();
        let first = keys(&mut old);
        let edited = src.replace("64, 64", "80, 64");
        let before = Before {
            old: Some(&mut old),
            ..Before::default()
        };
        let mut new = UiScreen::load_before(&dir, "s.rui", Some(&edited), before).unwrap();
        assert_eq!(keys(&mut new), first, "картинка и фон те же");
        // Картинку перерисовали: её читают заново, фон остаётся.
        std::fs::write(dir.join("images/p.png"), png(90, 8)).unwrap();
        let before = Before {
            old: Some(&mut new),
            ..Before::default()
        };
        let mut again = UiScreen::load_before(&dir, "s.rui", Some(&edited), before).unwrap();
        let (img, fx) = keys(&mut again);
        assert_ne!(img, first.0, "новая картинка");
        assert_eq!(again.draw([400.0, 300.0]).images[0].size, [8, 8]);
        assert_eq!(fx, first.1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вд.2: ролик в экране. Файл проверяется, пути отдаются игре, кадр того же размера
    /// встаёт на место без раскладки, кадр без номера потока его получает.
    #[test]
    fn video_frames_replace_in_place() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("videos")).unwrap();
        let src = r#"screen S {
            Rect().size(64, 64).background(video("videos/intro.webm", loop: true))
            Rect().size(32, 32).background(video("videos/b.mp4"))
        }"#;
        std::fs::write(dir.join("s.rui"), src).unwrap();
        let err = UiScreen::load(&dir, "s.rui").err().expect("ролика нет");
        assert!(err.to_string().contains("ролика"), "{err}");
        std::fs::write(dir.join("videos/intro.webm"), b"").unwrap();
        std::fs::write(dir.join("videos/b.mp4"), b"").unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        assert_eq!(
            ui.videos(),
            vec![
                (
                    "videos/intro.webm".to_owned(),
                    image::VideoUse { looped: true }
                ),
                ("videos/b.mp4".to_owned(), image::VideoUse { looped: false }),
            ]
        );
        // Кадра ещё нет: блок пустой.
        assert!(ui.draw([400.0, 300.0]).images.is_empty());
        ui.set_video_frame("videos/intro.webm", image::UiImage::new(2, 2, vec![9; 16]));
        let first = ui.draw([400.0, 300.0]).images[0].clone();
        let stream = first.stream.expect("номер потока");
        assert!(ui.fresh);
        ui.set_video_frame("videos/intro.webm", image::UiImage::new(2, 2, vec![7; 16]));
        assert!(ui.fresh, "кадр того же размера — без раскладки");
        let next = ui.draw([400.0, 300.0]).images[0].clone();
        assert_ne!(next.key, first.key);
        assert_eq!(next.stream, Some(stream));
        assert_eq!(next.pixels[0], 7);
        ui.set_video_frame("videos/intro.webm", image::UiImage::new(4, 4, vec![1; 64]));
        assert!(!ui.fresh, "другой размер — раскладка заново");
        assert_eq!(ui.draw([400.0, 300.0]).images[0].size, [4, 4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn video_needs_a_video_file_and_only_loop() {
        for bad in [
            r#"video("a.png")"#,
            r#"video("a.webm", 3)"#,
            r#"video("a.webm", loop: 1)"#,
            r#"video("a.webm", speed: true)"#,
        ] {
            let src = format!("screen S {{ Rect().background({bad}) }}");
            assert!(UiScreen::parse(&src).is_err(), "{bad}");
        }
        assert!(
            UiScreen::parse(r#"screen S { Rect().background(video("a.MKV", loop: false)) }"#)
                .is_ok()
        );
    }

    #[test]
    fn text_inherits_font_and_color() {
        let ui = UiScreen::parse(
            r##"screen S {
                Column { Text("a") Text("b").color(#FF0000) Stack { Text("c") } }
                    .font(40).color(#00FF00)
            }"##,
        )
        .unwrap();
        let spec = |e: &Element| match &e.kind {
            Kind::Text(t) => (t.size, t.color.g > 0.9, t.color.r > 0.9),
            _ => panic!("ждали текст"),
        };
        assert_eq!(spec(el(&ui, &[0, 0])), (40.0, true, false));
        assert_eq!(spec(el(&ui, &[0, 1])), (40.0, false, true));
        assert_eq!(spec(el(&ui, &[0, 2, 0])), (40.0, true, false));
    }

    #[test]
    fn style_errors_name_the_file_and_line() {
        let e = with_files(
            r#"head { styles("s") }
            screen S { Rect() }"#,
            &[("s", "style Rect {\n  .backgrond(#000000)\n}")],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.starts_with("s.rui: строка 2"), "{e}");
        assert!(e.contains("Может, .background?"), "{e}");
        let e = with_files(r#"head { styles("нет") } screen S { }"#, &[])
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("нет.rui: нет такого файла"), "{e}");
        let e = with_files(
            r#"head { theme("t") } screen S { Rect().background(var(acent)) }"#,
            &[("t", THEMES)],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.contains("Может, var(accent)?"), "{e}");
        let e = with_files(
            r#"head { theme("t") } screen S { }"#,
            &[("t", "theme A { a = var(b) b = var(a) }")],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.contains("по кругу: a → b → a"), "{e}");
        let e = with_files(
            r#"head { styles("s") } screen S { }"#,
            &[("s", "screen X { }")],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.contains("пишется в файле экрана"), "{e}");
        let e = with_files(
            r#"head { styles("s") } screen S { Rect() }"#,
            &[("s", "style Rect { .class(big) }")],
        )
        .err()
        .unwrap()
        .to_string();
        assert!(e.contains(".class пишется у блока"), "{e}");
        let e = UiScreen::parse(r#"head { styles("s") } screen S { }"#)
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("экран дан текстом"), "{e}");
    }

    /// Б.1: элементы библиотеки — системные, свои проекта (главнее) и файла; стиль
    /// находит корень по имени элемента; имя вида блока или экрана — ошибка.
    #[test]
    fn library_pieces_expand_and_take_their_styles() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-pieces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library")).unwrap();
        std::fs::write(
            dir.join("a.rui"),
            "style Checkbox { .padding(10) label { .color(#FF0000) } }\n\
             screen A {\n    Checkbox(\"Музыка\", $settings.music).margin(2)\n}\n",
        )
        .unwrap();
        let ui = UiScreen::load(&dir, "a.rui")
            .map_err(|e| e.to_string())
            .unwrap();
        let el = ui.element(&[0]).unwrap();
        assert_eq!(
            el.type_name, "Checkbox",
            "дерево и стили видят имя элемента"
        );
        assert_eq!(el.placement.padding, [10.0; 4], "style Checkbox");
        assert_eq!(el.placement.margin, [2.0; 4], "модификатор вызова");
        assert_eq!(el.pos.file, 0, "корень правится в файле экрана");
        assert_eq!(el.children.len(), 2);
        assert_ne!(el.children[1].pos.file, 0, "части — в файле библиотеки");
        assert!(ui.pieces().names().contains(&"Checkbox".to_owned()));
        // Свой элемент проекта с тем же именем главнее; старый «кусок» без piece не мешает.
        std::fs::write(
            dir.join("library/mine.rui"),
            "piece Checkbox(label, $value) { Column { Text(label) } }\n",
        )
        .unwrap();
        std::fs::write(dir.join("library/old.rui"), "Button(\"Кусок\") { }\n").unwrap();
        let ui = UiScreen::load(&dir, "a.rui").unwrap();
        assert_eq!(ui.element(&[0]).unwrap().children.len(), 1, "свой Checkbox");
        // Имя блока движка или экрана — ошибка, а не тихая замена.
        let err = |src: &str| UiScreen::parse(src).err().map(|e| e.to_string());
        assert!(
            err("piece Row { Column { } }\nscreen A { }")
                .unwrap()
                .contains("блок движка")
        );
        assert!(
            err("piece A { Column { } }\nscreen A { }")
                .unwrap()
                .contains("экран")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Каждый системный элемент ставится своей вставкой, а его текст — готовый файл
    /// своей библиотеки («Сделать своим»).
    #[test]
    fn every_system_piece_inserts_and_copies() {
        let list = system_pieces();
        assert!(list.iter().any(|p| p.name == "Checkbox"));
        let dir = std::env::temp_dir().join(format!("reyvec-ui-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("library")).unwrap();
        for p in &list {
            assert!(!p.hint.is_empty(), "{}: подсказка", p.name);
            assert!(p.text.contains(&format!("piece {}", p.name)), "{}", p.name);
            let src = format!("screen A {{\n    {}\n}}\n", p.call);
            let ui = UiScreen::parse(&src)
                .map_err(|e| format!("{}: {e}", p.name))
                .unwrap();
            assert_eq!(ui.element(&[0]).unwrap().type_name, p.name);
            std::fs::write(dir.join(format!("library/{}.rui", p.name)), &p.text).unwrap();
            std::fs::write(dir.join("a.rui"), &src).unwrap();
            UiScreen::load(&dir, "a.rui")
                .map_err(|e| format!("{} своя копия: {e}", p.name))
                .unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_reads_files_from_the_folder() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("styles")).unwrap();
        std::fs::write(
            dir.join("a.rui"),
            r#"head { styles("styles/s") } screen A { Rect().size(4) }"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("styles/s.rui"),
            "style Rect { .background(#070707) }",
        )
        .unwrap();
        let ui = UiScreen::load(&dir, "a.rui").unwrap();
        assert_eq!(bg(el(&ui, &[0])), [7, 7, 7]);
        assert_eq!(ui.files().len(), 2);
        assert!(ui.files()[1].ends_with("styles/s.rui"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Витрина UI: новый экран редактора берёт системную тему — кнопка сразу кнопка
    /// (с фоном), а не надпись.
    #[test]
    fn a_new_screen_with_the_system_theme_has_real_buttons() {
        let src = "head {\n    theme(\"system:forge\")\n}\nscreen Main {\n    Button(\"Да\")\n}\n";
        let mut ui = UiScreen::parse(src).unwrap();
        assert_eq!(ui.theme(), Some("Forge"));
        let draw = ui.draw([800.0, 600.0]);
        assert!(
            draw.quads.iter().any(|q| q.color[3] > 0.0),
            "у кнопки есть фон"
        );
    }

    /// Полка движка (Дв.2): заготовка экрана читается по пути `engine:/…` из любой папки.
    #[test]
    fn the_screen_template_of_the_engine_shelf_works() {
        let dir = std::env::temp_dir();
        let mut ui = UiScreen::load(&dir, "engine:/ui/screen.rui").unwrap();
        assert!(!ui.draw([1920.0, 1080.0]).quads.is_empty());
        let Err(e) = UiScreen::load(&dir, "engine:/ui/нет-такого.rui") else {
            panic!("файла нет, а экран прочитан");
        };
        assert!(e.to_string().contains(reyvec_files::ENGINE_FOLDER), "{e}");
    }

    #[test]
    fn the_demo_file_works() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let mut ui = UiScreen::load(&dir, "demo.rui").unwrap();
        assert!(ui.themes().len() >= 2, "{:?}", ui.themes());
        assert!(!ui.draw([1920.0, 1080.0]).quads.is_empty());
        let other = ui.themes()[1].to_owned();
        assert!(ui.set_theme(&other).unwrap());
        assert!(!ui.draw([1920.0, 1080.0]).quads.is_empty());
    }

    const MENU: &str = r##"
        style Button {
            .background(#101010).padding(10).state_layer(off)
            .hover { .background(#202020).color(#FF0000) }
            .pressed { .background(#303030) }
            .focus { .border(#FFFFFF, 2) }
            .disabled { .opacity(0.5) }
        }
        screen M {
            Column {
                Button("Играть").id(play).size(200, 40)
                Button("Настройки").size(200, 40)
                Button("Выход").size(200, 40).disabled()
                Button("Мой цвет").size(200, 40).background(#050505)
            }.align(top_left)
        }
    "##;

    fn click(name: &str) -> UiEvent {
        UiEvent::Click {
            name: name.into(),
            actions: Vec::new(),
        }
    }

    fn center(ui: &UiScreen, i: usize) -> [f32; 2] {
        let r = ui.draw.targets[i].rect;
        [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
    }

    fn text_color(e: &Element) -> [bool; 3] {
        match &e.kind {
            Kind::Text(t) => [t.color.r > 0.9, t.color.g > 0.9, t.color.b > 0.9],
            _ => panic!("ждали текст"),
        }
    }

    #[test]
    fn hover_and_press_restyle_the_button_and_its_text() {
        let mut ui = UiScreen::parse(MENU).unwrap();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(ui.draw.targets.len(), 4);
        assert_eq!(ui.draw.targets[0].name, "play");
        assert_eq!(ui.draw.targets[1].name, "Настройки");
        assert_eq!(bg(el(&ui, &[0, 0])), [16, 16, 16]);
        // Мышь над первой кнопкой: её фон и цвет надписи внутри меняются.
        assert!(ui.pointer_move(center(&ui, 0)));
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [32, 32, 32]);
        assert_eq!(text_color(el(&ui, &[0, 0, 0])), [true, false, false]);
        // Наведённая кнопка запомнена для стрелок, но рамку фокуса мышь не рисует (МЭ.2).
        assert!(el(&ui, &[0, 0]).look.border.is_none());
        assert_eq!(bg(el(&ui, &[0, 1])), [16, 16, 16]);
        // Нажатие: свой вид, а отпускание над той же кнопкой — событие.
        assert!(ui.pointer_down());
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [48, 48, 48]);
        assert_eq!(ui.pointer_up(), Some(click("play")));
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [32, 32, 32]);
        // Нажал и увёл мышь — не нажатие.
        assert!(ui.pointer_down());
        ui.pointer_move(center(&ui, 1));
        assert_eq!(ui.pointer_up(), None);
        // Мимо кнопок: нажатие не интерфейса.
        ui.pointer_move([1900.0, 1000.0]);
        assert!(!ui.pointer_down());
        // Свой фон у блока сильнее наведения из стиля (ступень важнее состояния).
        ui.pointer_move(center(&ui, 3));
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 3])), [5, 5, 5]);
    }

    #[test]
    fn disabled_buttons_are_skipped() {
        let mut ui = UiScreen::parse(MENU).unwrap();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(el(&ui, &[0, 2]).look.opacity, 0.5);
        assert!(!ui.pointer_move(center(&ui, 2)));
        assert_eq!(ui.key(UiKey::Next), None);
        assert_eq!(ui.focused().as_deref(), Some("play"));
        ui.key(UiKey::Next);
        ui.key(UiKey::Next);
        assert_eq!(ui.focused().as_deref(), Some("Мой цвет"));
        ui.key(UiKey::Next);
        assert_eq!(ui.focused().as_deref(), Some("play"));
        ui.key(UiKey::Prev);
        assert_eq!(ui.key(UiKey::Activate), Some(click("Мой цвет")));
        ui.draw([1920.0, 1080.0]);
        assert!(el(&ui, &[0, 3]).look.border.is_some());
        assert!(el(&ui, &[0, 0]).look.border.is_none());
    }

    #[test]
    fn place_among_siblings() {
        let ui = UiScreen::parse(
            r##"screen S { Column {
                Rect().size(4).first { .background(#010101) }
                Rect().size(4).even { .background(#020202) }
                Rect().size(4).nth(3) { .background(#030303) }
                Rect().size(4).last { .background(#040404) }
            } }"##,
        )
        .unwrap();
        assert_eq!(bg(el(&ui, &[0, 0])), [1, 1, 1]);
        assert_eq!(bg(el(&ui, &[0, 1])), [2, 2, 2]);
        assert_eq!(bg(el(&ui, &[0, 2])), [3, 3, 3]);
        assert_eq!(bg(el(&ui, &[0, 3])), [4, 4, 4]);
        // Нечётные тексты: первый и третий.
        let ui = UiScreen::parse(
            r#"style Text { .odd { .color(#00FF00) } }
            screen S { Column { Text("a") Text("b") Text("c") } }"#,
        )
        .unwrap();
        assert_eq!(text_color(el(&ui, &[0, 0])), [false, true, false]);
        assert_eq!(text_color(el(&ui, &[0, 1])), [true, true, true]);
    }

    #[test]
    fn state_mistakes_are_found_when_the_file_is_saved() {
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let m = e("screen S { Button(\"a\").hover { .font(30) } }");
        assert!(m.contains(".text_size в состоянии пока нельзя"), "{m}");
        let m = e("screen S { Button(\"a\").hover { .backgrund(#000000) } }");
        assert!(m.contains("Может, .background?"), "{m}");
        let m = e("screen S { Button(\"a\").hover }");
        assert!(m.contains("в фигурных скобках"), "{m}");
        let m = e("screen S { Button(\"a\").padding(4) { .opacity(1) } }");
        assert!(m.contains("не состояние"), "{m}");
        let m = e("screen S { Button(12) }");
        assert!(m.contains("надпись в кавычках"), "{m}");
    }

    #[test]
    fn when_follows_the_window_language_and_input() {
        let mut ui = UiScreen::parse(
            r##"
            style Rect {
                .background(#010101)
                when(width < 1280) { .background(#020202) }
            }
            screen S {
                Rect().size(10)
                Rect().size(10).when(lang: en) { .background(#030303) }
                Rect().size(10).when(input: keyboard, height >= 700) { .background(#040404) }
                Button("a").size(10)
            }
            "##,
        )
        .unwrap();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0])), [1, 1, 1]);
        ui.draw([1000.0, 600.0]);
        assert_eq!(bg(el(&ui, &[0])), [2, 2, 2]);
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0])), [1, 1, 1]);
        assert_eq!(bg(el(&ui, &[1])), [1, 1, 1]);
        ui.set_lang("en").unwrap();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[1])), [3, 3, 3]);
        // Клавиша интерфейса — значит, игрок на клавиатуре.
        assert_eq!(bg(el(&ui, &[2])), [1, 1, 1]);
        ui.key(UiKey::Next);
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[2])), [4, 4, 4]);
        ui.draw([1920.0, 600.0]);
        assert_eq!(bg(el(&ui, &[2])), [1, 1, 1]);
        let e = UiScreen::parse("screen S { Rect().when(depth < 3) { .opacity(1) } }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("width < 1280"), "{e}");
    }

    fn texts() -> Texts {
        let mut t = Texts::default();
        t.add(
            "ru",
            r#"(name: "Русский", texts: { "play": "Играть", "coins": "Монеты: {n}", "quit": "Выход" })"#,
            "lang/ru.ron",
        )
        .unwrap();
        t.add(
            "en",
            r#"(name: "English", texts: { "play": "Play", "coins": "Coins: {n}" })"#,
            "lang/en.rlang",
        )
        .unwrap();
        t
    }

    fn label(ui: &UiScreen, path: &[usize]) -> String {
        first_text(el(ui, path)).unwrap()
    }

    #[test]
    fn tr_takes_words_from_the_language_and_keeps_focus() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column {
                    Button(tr("play")).size(200, 40)
                    Button(tr("quit")).size(200, 40)
                    Text(tr("coins", n: 12))
                }
            }"#,
        )
        .unwrap();
        // Без файлов языков виден сам ключ.
        assert_eq!(label(&ui, &[0, 0]), "play");
        ui.set_texts(texts()).unwrap();
        assert_eq!(label(&ui, &[0, 0]), "Играть");
        assert_eq!(label(&ui, &[0, 2]), "Монеты: 12");
        ui.draw([1920.0, 1080.0]);
        ui.key(UiKey::Next);
        assert_eq!(ui.focused().as_deref(), Some("Играть"));
        let before = ui.draw([1920.0, 1080.0]).targets[0].rect;
        ui.set_lang("en").unwrap();
        assert_eq!(ui.lang(), "en");
        assert_eq!(label(&ui, &[0, 0]), "Play");
        assert_eq!(label(&ui, &[0, 2]), "Coins: 12");
        // В английском нет «quit»: слово главного языка.
        assert_eq!(label(&ui, &[0, 1]), "Выход");
        assert_eq!(ui.draw([1920.0, 1080.0]).targets[0].rect, before);
        // Фокус остался на той же кнопке, у которой теперь другое имя.
        assert_eq!(ui.focused().as_deref(), Some("Play"));
        assert_eq!(
            ui.languages().collect::<Vec<_>>(),
            [("ru", "Русский"), ("en", "English")]
        );
    }

    #[test]
    fn number_forms_pick_the_word_for_the_count() {
        let mut t = Texts::default();
        t.add(
            "ru",
            r#"(name: "Русский", texts: { "c": "{n} {n|монета|монеты|монет}", "q": "{n|раз|раза|раз}" })"#,
            "lang/ru.ron",
        )
        .unwrap();
        t.add(
            "en",
            r#"(name: "English", texts: { "c": "{n} {n|coin|coins}" })"#,
            "lang/en.rlang",
        )
        .unwrap();
        let mut ui = UiScreen::parse(
            r#"screen S { Column { Text(tr("c", n: game.coins)) Text(tr("q", n: 3)) } }"#,
        )
        .unwrap();
        ui.set_texts(t).unwrap();
        for (n, word) in [
            (1.0, "1 монета"),
            (3.0, "3 монеты"),
            (11.0, "11 монет"),
            (21.0, "21 монета"),
        ] {
            ui.set_number("game.coins", n);
            ui.draw([1920.0, 1080.0]);
            assert!(ui.problem().is_none(), "{:?}", ui.problem());
            assert_eq!(label(&ui, &[0, 0]), word);
        }
        assert_eq!(label(&ui, &[0, 1]), "раза");
        ui.set_lang("en").unwrap();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(label(&ui, &[0, 0]), "21 coins");
        // В английском нет «q»: текст и правила — русские.
        assert_eq!(label(&ui, &[0, 1]), "раза");
        let mut bad = Texts::default();
        bad.add(
            "en",
            r#"(name: "English", texts: { "c": "{n|coin}" })"#,
            "lang/en.rlang",
        )
        .unwrap();
        let mut ui = UiScreen::parse(r#"screen S { Text(tr("c", n: 2)) }"#).unwrap();
        let e = ui.set_texts(bad).unwrap_err().to_string();
        assert!(e.contains("2 формы") && e.contains("{n|coin|coins}"), "{e}");
    }

    /// Цвет из данных игры: текст вида `#E07A5F` у `.color` и `.background`.
    #[test]
    fn color_comes_from_game_data_as_text() {
        let mut ui = UiScreen::parse(
            r#"screen S { Column { Text("А").color(game.who.color) Rect().size(10, 10).background(game.who.color) } }"#,
        )
        .unwrap();
        let glyph = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]);
            d.quads
                .iter()
                .find(|q| matches!(q.kind, QuadKind::Glyph { .. }))
                .map(|q| q.color)
                .unwrap()
        };
        ui.set_text("game.who.color", "#FF0000");
        let red = glyph(&mut ui);
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert!(red[0] > 0.99 && red[1] < 0.01 && red[2] < 0.01, "{red:?}");
        ui.set_text("game.who.color", "#0000FF80");
        let blue = glyph(&mut ui);
        assert!(
            blue[2] > 0.99 && blue[0] < 0.01 && (blue[3] - 128.0 / 255.0).abs() < 0.01,
            "{blue:?}"
        );
        // Не цвет — понятная ошибка, а не падение.
        ui.set_text("game.who.color", "красный");
        ui.draw([1920.0, 1080.0]);
        let e = ui.problem().map(ToString::to_string).unwrap_or_default();
        assert!(e.contains("#F5A54A") && e.contains("красный"), "{e}");
        // Пустой текст у цвета букв — цвет остаётся прежним (своего цвета нет).
        let mut ui =
            UiScreen::parse(r##"screen S { Text("А").color(#00FF00).color(game.who.color) }"##)
                .unwrap();
        ui.set_text("game.who.color", "");
        let green = glyph(&mut ui);
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert!(green[1] > 0.99 && green[0] < 0.01, "{green:?}");
    }

    #[test]
    fn long_text_wraps_to_its_place_and_too_long_word_is_reported() {
        let mut ui = UiScreen::parse(
            r#"screen S { Column(align: start) { Row { Text("Очень длинная надпись кнопки") }.width(120) Text("Ниже") }.anchor(top_left) }"#,
        )
        .unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let glyphs: Vec<[f32; 4]> = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .map(|q| q.rect)
            .collect();
        // Надпись перенесена: не правее своих 120 пикселей и в несколько строк.
        let long = &glyphs[..glyphs.len() - 4];
        assert!(long.iter().all(|r| r[2] <= 122.0), "{long:?}");
        let rows = long
            .iter()
            .map(|r| r[1] as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(rows.len() >= 3, "{rows:?}");
        // «Ниже» стоит под всеми строками надписи.
        let below = &glyphs[glyphs.len() - 4..];
        let bottom = long.iter().map(|r| r[3]).fold(0.0, f32::max);
        assert!(
            below.iter().all(|r| r[1] >= bottom - 2.0),
            "{bottom} {below:?}"
        );
        assert!(ui.overflowing().is_empty(), "{:?}", ui.overflowing());
        // Слово длиннее места не переносится — об этом сказано.
        let mut ui =
            UiScreen::parse(r#"screen S { Row { Text("Длиннющеесловобезпробелов") }.width(60) }"#)
                .unwrap();
        ui.draw([1920.0, 1080.0]);
        let o = ui.overflowing();
        assert_eq!(o.len(), 1, "{o:?}");
        assert!(o[0].contains("Длиннющее"), "{o:?}");
    }

    #[test]
    fn ui_scale_makes_blocks_bigger_and_layout_narrower() {
        let mut ui = UiScreen::parse(
            "screen S { Rect().size(200, 100).background(#FFFFFF).anchor(top_left) }",
        )
        .unwrap();
        let view = [1920.0, 1080.0];
        assert_eq!(blocks(ui.draw(view))[0].rect, [0.0, 0.0, 200.0, 100.0]);
        ui.set_ui_scale(1.5);
        assert_eq!(blocks(ui.draw(view))[0].rect, [0.0, 0.0, 300.0, 150.0]);
        ui.set_ui_scale(9.0);
        assert_eq!(ui.ui_scale(), 2.0);
    }

    /// Ад.1: холст масштабируется по меньшей стороне окна — раскладка под 1920×1080 не
    /// сжимается в узком окне, лишнее место добавляется; основной размер задаёт проект.
    #[test]
    fn canvas_scales_by_the_shorter_side() {
        let mut ui = UiScreen::parse(
            "screen S { Rect().size(1800, 100).background(#FFFFFF).anchor(top_left) }",
        )
        .unwrap();
        // 16:9 и 4K — как раньше: масштаб по высоте.
        assert_eq!(ui.canvas_size([1920.0, 1080.0]), [1920.0, 1080.0]);
        assert_eq!(ui.scale_for([3840.0, 2160.0]), 2.0);
        // Широкое окно: холст шире, не крупнее.
        assert_eq!(ui.canvas_size([2560.0, 1080.0]), [2560.0, 1080.0]);
        // 4:3: холст 1920×1440 — полоса 1800 точек влезает (раньше холст был 1440 в
        // ширину и полоса вылезала за край).
        assert_eq!(ui.canvas_size([1440.0, 1080.0]), [1920.0, 1440.0]);
        let r = blocks(ui.draw([1440.0, 1080.0]))[0].rect;
        assert_eq!(r, [0.0, 0.0, 1350.0, 75.0]);
        // Окно на боку (телефон стоя): ширина та же 1920 точек.
        assert_eq!(ui.canvas_size([1080.0, 2340.0])[0], 1920.0);
        // Свой основной размер проекта.
        ui.set_design_size([1280.0, 720.0]);
        assert_eq!(ui.design_size(), [1280.0, 720.0]);
        assert_eq!(ui.scale_for([1920.0, 1080.0]), 1.5);
        ui.set_design_size([f32::NAN, 1.0]);
        assert_eq!(ui.design_size(), [1920.0, 320.0]);
    }

    /// Ад.2: экран знает форму окна — `.when(narrow)` и `if window.narrow` перестраивают
    /// его, как на сайтах; пути игры без данных по-прежнему считаются нулём.
    /// Кнопка со значком (раунд 9): значок и надпись строкой, только значок; значок —
    /// слева от надписи, обе кнопки нажимаются.
    #[test]
    fn button_with_an_icon() {
        let src = "screen Main {\n    Column(spacing: 20) {\n        Button(\"Играть\", icon: \"play\") { quit() }\n        Button(icon: \"settings\") { close() }.id(gear)\n    }\n}\n";
        let mut s = UiScreen::parse(src).unwrap();
        let draw = s.draw([1920.0, 1080.0]).clone();
        let icons: Vec<[f32; 4]> = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Image { .. }))
            .map(|q| q.rect)
            .collect();
        let glyphs: Vec<[f32; 4]> = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Glyph { .. }))
            .map(|q| q.rect)
            .collect();
        assert_eq!(icons.len(), 2, "{icons:?}");
        assert_eq!(
            glyphs.len(),
            "Играть".chars().count(),
            "у второй кнопки надписи нет"
        );
        assert!(icons[0][2] <= glyphs[0][0], "значок левее надписи");
        assert!(icons[1][1] > icons[0][3], "вторая кнопка ниже");
        assert_eq!(draw.targets.len(), 2);
        // Надпись и блоки сразу, чужое имя — ошибка с подсказкой.
        for bad in [
            "screen M { Button(\"a\", icon: \"play\") { Text(\"b\") } }",
            "screen M { Button(\"a\", picture: \"play\") }",
            "screen M { Button(icon: \"Play!\") }",
        ] {
            assert!(UiScreen::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn window_shape_rebuilds_the_screen() {
        let mut ui = UiScreen::parse(
            "screen S {\n\
               if window.narrow { Column { Rect().size(100) Rect().size(100) } }\n\
               else { Row { Rect().size(100) Rect().size(100) } }\n\
               Rect().size(50).background(#FFFFFF).when(wide) { .size(80) }\n\
               Text(\"\\(game.hero.hp)\")\n\
             }",
        )
        .unwrap();
        let kind = |ui: &mut UiScreen, view: [f32; 2]| {
            ui.draw(view);
            ui.root().unwrap().children[0].kind.clone()
        };
        assert!(matches!(kind(&mut ui, [1920.0, 1080.0]), Kind::Row));
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert_eq!(
            ui.data().get("window.aspect"),
            Some(&syntax::Value::Number(1.78))
        );
        assert!(matches!(kind(&mut ui, [1024.0, 768.0]), Kind::Column));
        assert_eq!(
            ui.data().get("window.height"),
            Some(&syntax::Value::Number(1440.0))
        );
        assert_eq!(
            ui.data().get("window.portrait"),
            Some(&syntax::Value::Name("false".into()))
        );
        // Широкое окно: свой размер по .when(wide).
        ui.draw([2560.0, 1080.0]);
        let last = blocks(ui.draw([2560.0, 1080.0]))
            .iter()
            .map(|b| b.rect)
            .find(|r| (r[2] - r[0] - 80.0).abs() < 0.5);
        assert!(last.is_some(), "в широком окне 80 точек");
        // Стоя — узкое и portrait.
        assert!(matches!(kind(&mut ui, [1080.0, 2340.0]), Kind::Column));
        assert_eq!(
            ui.data().get("window.portrait"),
            Some(&syntax::Value::Name("true".into()))
        );
    }

    #[test]
    fn missing_key_is_an_error_and_keeps_the_old_words() {
        let mut ui = UiScreen::parse("screen S {\n Text(tr(\"pley\"))\n}").unwrap();
        let e = ui.set_texts(texts()).unwrap_err().to_string();
        assert!(
            e.starts_with("строка 2") && e.contains("tr(\"play\")"),
            "{e}"
        );
        assert_eq!(label(&ui, &[0]), "pley");
        let e = UiScreen::parse("screen S { Text(tr(\"a\", 5)) }")
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("с именем"), "{e}");
    }

    #[test]
    fn bar_text_and_conditions_follow_game_data() {
        let mut ui = UiScreen::parse(
            r##"screen Hud {
                Column(spacing: 4) {
                    Bar(game.hero.hp / game.hero.hp_max)
                        .size(200, 10).background(#101010).fill(#E04040)
                        .when(game.hero.hp < 2) { .fill(#FF0000) }
                    Text("Монеты: \(game.hero.coins)")
                    Text(tr("coins", n: game.hero.coins * 2))
                    Rect().size(10).background(#202020).visible(game.hero.hp > 0)
                }.align(top_left)
            }"##,
        )
        .unwrap();
        ui.set_texts(texts()).unwrap();
        ui.set_number("game.hero.hp", 3.0);
        ui.set_number("game.hero.hp_max", 4.0);
        ui.set_number("game.hero.coins", 7.0);
        let fill = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]);
            let b = blocks(d);
            (b[1].rect[2] - b[1].rect[0], b[1].color, b.len())
        };
        ui.draw([1920.0, 1080.0]);
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        let (w, c, n) = fill(&mut ui);
        assert!((w - 150.0).abs() < 0.5, "{w}");
        assert!(c[1] > 0.01, "обычный цвет: {c:?}");
        assert_eq!(n, 3, "фон полоски, заполнение и квадрат");
        assert_eq!(label(&ui, &[0, 1]), "Монеты: 7");
        assert_eq!(label(&ui, &[0, 2]), "Монеты: 14");
        let before = ui.generation();
        ui.set_number("game.hero.hp", 1.0);
        ui.set_number("game.hero.coins", 12.0);
        let (w, c, _) = fill(&mut ui);
        assert!((w - 50.0).abs() < 0.5, "{w}");
        assert!(c[1] < 0.001, "мало здоровья — красная: {c:?}");
        assert_eq!(label(&ui, &[0, 1]), "Монеты: 12");
        assert_ne!(ui.generation(), before, "новые буквы — новый атлас");
        ui.set_number("game.hero.hp", 0.0);
        let n = blocks(ui.draw([1920.0, 1080.0])).len();
        assert_eq!(n, 1, "пустая полоска без заполнения, квадрат спрятан");
        assert!(ui.problem().is_none());
        // Опечатка в пути видна, когда игра дала данные.
        let mut bad = UiScreen::parse("screen S { Bar(game.hero.hpp) }").unwrap();
        bad.set_number("game.hero.hp", 1.0);
        bad.draw([1920.0, 1080.0]);
        let e = bad.problem().unwrap().to_string();
        assert!(e.contains("Может, game.hero.hp?"), "{e}");
    }

    #[test]
    fn transitions_and_enter_move_smoothly() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Button("Да").size(200, 100).background(#000000).transition(background, 0.2).state_layer(off)
                    .hover { .background(#FFFFFF) }
                    .enter(right, 0.5)
                    .align(top_left)
            }"#,
        )
        .unwrap();
        let block = |ui: &mut UiScreen| {
            let q = ui.draw([1920.0, 1080.0]).quads[0];
            (q.color[0], q.rect[0], q.color[3])
        };
        assert_eq!(block(&mut ui).0, 0.0);
        ui.pointer_move([10.0, 10.0]);
        // Наведение: цвет не прыгает, а перетекает за 0.2 с.
        assert_eq!(block(&mut ui).0, 0.0);
        assert!(ui.advance(0.1));
        let mid = block(&mut ui).0;
        assert!(mid > 0.05 && mid < 0.95, "{mid}");
        assert!(!ui.advance(0.2));
        assert_eq!(block(&mut ui).0, 1.0);
        // Экран открыли заново: кнопка въезжает справа и проявляется.
        ui.restart_enter();
        let (_, x0, a0) = block(&mut ui);
        assert!(x0 > 70.0 && a0 < 0.01, "{x0} {a0}");
        ui.advance(0.25);
        let (_, x1, a1) = block(&mut ui);
        assert!(x1 < x0 && x1 > 0.0 && a1 > 0.3, "{x1} {a1}");
        ui.advance(1.0);
        ui.advance(0.0);
        let (_, x2, a2) = block(&mut ui);
        assert!(x2.abs() < 0.01 && a2 == 1.0, "{x2} {a2}");
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("screen M { Rect().transition(colour, 0.2) }");
        assert!(bad.contains("Может, color?"), "{bad}");
        let bad = e("screen M { Rect().enter(sideways) }");
        assert!(bad.contains(".enter(fade"), "{bad}");
    }

    /// `ease:` у `.transition`, `.enter` и `.animation` — кривая из общего набора движка;
    /// без него — `out_cubic`, как было всегда.
    #[test]
    fn ease_argument_picks_a_curve() {
        use reyvec_ease::Ease;
        let look = |src: &str| {
            let ui = UiScreen::parse(src).unwrap();
            ui.element(&[0]).unwrap().look
        };
        let l = look("screen S { Rect().transition(0.2) }");
        assert_eq!(l.transition_ease, Ease::OutCubic);
        let l = look("screen S { Rect().transition(background, 0.2, ease: in_out_back) }");
        assert_eq!(l.transition_ease, Ease::InOutBack);
        assert!((l.transition - 0.2).abs() < 1e-6 && l.transition_mask == 1);
        let l = look(r#"screen S { Rect().enter(left, 0.4, ease: "easeOutBounce") }"#);
        assert_eq!(l.enter_ease, Ease::OutBounce);
        assert_eq!(l.enter.map(|e| e.1), Some(0.4));
        let l = look(
            r#"animation P { 50% { .scale(1.1) } }
            screen S { Rect().animation(P, 1, repeat, ease: linear) }"#,
        );
        assert_eq!(l.motion.unwrap().ease, Ease::Linear);
        // Ровная кривая: на середине пути цвет ровно посередине.
        let mut ui = UiScreen::parse(
            r#"screen S {
                Rect().size(100, 100).background(#000000).transition(background, 1, ease: linear)
                    .hover { .background(#FFFFFF) }.align(top_left)
            }"#,
        )
        .unwrap();
        ui.draw([1920.0, 1080.0]);
        ui.pointer_move([10.0, 10.0]);
        ui.draw([1920.0, 1080.0]);
        ui.advance(0.5);
        let mid = ui.draw([1920.0, 1080.0]).quads[0].color[0];
        assert!((mid - 0.5).abs() < 0.02, "{mid}");
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("screen M { Rect().transition(0.2, ease: out_bonce) }");
        assert!(bad.contains("Может, out_bounce?"), "{bad}");
    }

    #[test]
    fn keyframes_play_on_top_of_the_look() {
        let mut ui = UiScreen::parse(
            r#"animation Pulse {
                50% { .opacity(0.5) .offset(y: -10) .glow(#FF0000, 20) }
            }
            screen S {
                Rect().size(100, 100).background(#FFFFFF).glow(#FF0000, 4)
                    .animation(Pulse, 1, repeat)
                    .align(top_left)
            }"#,
        )
        .unwrap();
        // Свечение — первый прямоугольник, блок — второй.
        let block = |ui: &mut UiScreen| {
            let d = ui.draw([1920.0, 1080.0]);
            let glow = match d.quads[0].kind {
                QuadKind::Shadow { blur, .. } => blur,
                _ => -1.0,
            };
            (d.quads[1].rect[1], d.quads[1].color[3], glow)
        };
        let (y0, a0, g0) = block(&mut ui);
        assert!(y0.abs() < 0.01 && (a0 - 1.0).abs() < 0.01, "{y0} {a0}");
        // На середине круга — кадр 50%: блок выше, прозрачнее, свечение шире.
        assert!(ui.advance(0.5));
        let (y1, a1, g1) = block(&mut ui);
        assert!(
            (y1 + 10.0).abs() < 0.01 && (a1 - 0.5).abs() < 0.01,
            "{y1} {a1}"
        );
        assert!(g1 > g0 && g0 > 0.0, "{g1} {g0}");
        // Круг замкнулся: снова как в начале, и анимация не кончается.
        assert!(ui.advance(0.5));
        let (y2, a2, _) = block(&mut ui);
        assert!(y2.abs() < 0.01 && (a2 - 1.0).abs() < 0.01, "{y2} {a2}");
        assert!(ui.advance(0.1));

        // Один раз и с задержкой: до начала — как было, после конца — последний кадр.
        let mut ui = UiScreen::parse(
            r#"animation Rise { 0% { .offset(0, 40) } 100% { .offset(0, 0) } }
            screen S { Rect().size(10, 10).background(#FFFFFF).animation(Rise, 0.5, delay: 0.5).align(top_left) }"#,
        )
        .unwrap();
        let y = |ui: &mut UiScreen| ui.draw([1920.0, 1080.0]).quads[0].rect[1];
        assert!((y(&mut ui) - 40.0).abs() < 0.01);
        ui.advance(0.4);
        assert!((y(&mut ui) - 40.0).abs() < 0.01);
        ui.advance(0.35);
        let mid = y(&mut ui);
        assert!(mid > 1.0 && mid < 39.0, "{mid}");
        ui.advance(0.5);
        assert!(!ui.advance(0.1));
        assert!(y(&mut ui).abs() < 0.01);

        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("animation Pulse { 50% { .opacity(0) } } screen M { Rect().animation(Pulce) }");
        assert!(bad.contains("Может, Pulse?"), "{bad}");
        let bad = e("animation P { 50% { .size(10, 10) } } screen M { Rect().animation(P) }");
        assert!(bad.contains(".size не бывает"), "{bad}");
        let bad = e("animation P { 50% { .opacity(0) } 20% { .opacity(1) } } screen M { }");
        assert!(bad.contains("по порядку"), "{bad}");
        let bad = e("screen M { Rect().animation(P) }");
        assert!(bad.contains("animation P {"), "{bad}");
    }

    #[test]
    fn screen_leaves_the_way_it_came() {
        let mut ui = UiScreen::parse(
            r#"screen A {
                Button("Дальше") { open(B) }.size(200, 100).background(#000000).enter(left, 0.3).align(top_left)
            }
            screen B {
                Button("Назад") { back() }.size(200, 100).background(#000000).enter(right, 0.3).align(top_right)
            }"#,
        )
        .unwrap();
        ui.advance(1.0);
        ui.draw([1920.0, 1080.0]);
        ui.pointer_move([10.0, 10.0]);
        ui.pointer_down();
        assert!(ui.pointer_up().is_some());
        // Открыт уже B, но виден A: он уезжает влево, и нажать на нём нечего.
        assert_eq!(ui.current(), "B");
        let d = ui.draw([1920.0, 1080.0]);
        assert!(d.targets.is_empty());
        assert!(d.quads[0].rect[0] < 1.0);
        ui.advance(0.1);
        let x = ui.draw([1920.0, 1080.0]).quads[0].rect[0];
        assert!(x < -1.0, "{x}");
        // Уехал: теперь въезжает B справа.
        ui.advance(0.2);
        ui.advance(0.0);
        let d = ui.draw([1920.0, 1080.0]);
        assert_eq!(d.targets.len(), 1);
        assert!(
            d.quads[0].rect[0] > 1920.0 - 200.0,
            "{}",
            d.quads[0].rect[0]
        );
        ui.advance(1.0);
        ui.advance(0.0);
        let x = ui.draw([1920.0, 1080.0]).quads[0].rect[0];
        assert!((x - 1720.0).abs() < 0.01, "{x}");
    }

    #[test]
    fn press_on_the_panel_belongs_to_the_ui() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column { Button("Да").size(100, 40) }
                    .padding(50).background(#202020).align(top_left)
            }"#,
        )
        .unwrap();
        ui.draw([1920.0, 1080.0]);
        // Мимо кнопки, но по окну: нажатие интерфейса, камера за окном не тянется.
        assert!(!ui.pointer_move([10.0, 10.0]));
        assert!(ui.pointer_over());
        assert!(ui.pointer_down());
        assert_eq!(ui.pointer_up(), None);
        // Вне окна — нажатие игры.
        assert!(!ui.pointer_move([900.0, 900.0]));
        assert!(!ui.pointer_over());
        assert!(!ui.pointer_down());
    }

    #[test]
    fn text_field_types_erases_and_finishes_on_enter() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column(spacing: 20) {
                    TextField($settings.player.name, hint: "Имя", max: 5) { done() }
                        .padding(8).width(200)
                    Button("Ок") { log("ok") }
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        let shown = |ui: &mut UiScreen| {
            ui.draw([1920.0, 1080.0]);
            ui.text_inside(&[0, 0])
        };
        let field = ui.draw([1920.0, 1080.0]).targets[0].rect;
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        // Пустое поле — с бледной подсказкой.
        assert_eq!(shown(&mut ui).as_deref(), Some("Имя"));
        assert!(!ui.typing());
        assert!(!ui.type_text("a"), "пока в поле не пишут, буквы — игре");
        // Tab в поле — можно писать; лишнее за max: 5 не влезает.
        ui.key(UiKey::Next);
        assert!(ui.typing());
        assert!(ui.type_text("Ромаs1\n"));
        assert_eq!(shown(&mut ui).as_deref(), Some("Ромаs"));
        let last = ui.take_changes().pop().unwrap();
        assert_eq!(last.path, "settings.player.name");
        assert_eq!(last.value, syntax::Value::Text("Ромаs".into()));
        // Стрелки и стирание: курсор по буквам, не по байтам.
        ui.key(UiKey::Left);
        ui.key(UiKey::Left);
        ui.key(UiKey::Backspace);
        ui.key(UiKey::Delete);
        assert_eq!(shown(&mut ui).as_deref(), Some("Роs"));
        ui.key(UiKey::Home);
        ui.type_text("X");
        assert_eq!(shown(&mut ui).as_deref(), Some("XРоs"));
        // Курсор виден внутри поля, после «X».
        ui.draw([1920.0, 1080.0]);
        let caret = ui.caret_rect().unwrap();
        assert!(
            caret[0] > field[0] + 8.0 && caret[2] < field[2],
            "{caret:?} {field:?}"
        );
        // Набор IME виден на месте курсора, но в данные не пишется, пока не готов.
        ui.take_changes();
        ui.set_preedit("にほ", Some(6));
        ui.draw([1920.0, 1080.0]);
        assert_eq!(shown(&mut ui).as_deref(), Some("XにほРоs"));
        assert!(ui.take_changes().is_empty());
        let with_ime = ui.caret_rect().unwrap();
        assert!(with_ime[0] > caret[0] + 10.0, "курсор после набора");
        ui.set_preedit("", None);
        ui.type_text("日");
        assert_eq!(shown(&mut ui).as_deref(), Some("X日Роs"));
        // Enter — ввод закончен: действия поля, поле остаётся выбранным.
        match ui.key(UiKey::Activate) {
            Some(UiEvent::Click { actions, .. }) => assert_eq!(actions[0].name, "done"),
            e => panic!("{e:?}"),
        }
        assert!(!ui.typing());
        // Щелчок у левого края поля — курсор в начало; щелчок мимо — ввод закончен.
        let mid = (field[1] + field[3]) / 2.0;
        ui.pointer_move([field[0] + 9.0, mid]);
        ui.pointer_down();
        ui.pointer_up();
        assert!(ui.typing());
        // Поле полно (max: 5): буква не влезает, пока одну не сотрут.
        ui.type_text("Z");
        assert_eq!(shown(&mut ui).as_deref(), Some("X日Роs"));
        ui.key(UiKey::Delete);
        ui.type_text("Z");
        assert_eq!(shown(&mut ui).as_deref(), Some("Z日Роs"));
        ui.pointer_move([1500.0, 900.0]);
        ui.pointer_down();
        assert!(!ui.typing());
        // Пустое поле снова с подсказкой; Esc (stop_typing) заканчивает ввод.
        ui.set_text("settings.player.name", "");
        ui.draw([1920.0, 1080.0]);
        assert_eq!(shown(&mut ui).as_deref(), Some("Имя"));
        ui.key(UiKey::Next);
        ui.key(UiKey::Prev);
        assert!(ui.typing());
        assert!(ui.stop_typing());
        assert!(!ui.typing());
    }

    #[test]
    fn gamepad_moves_focus_by_direction_on_a_grid() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column(spacing: 20) {
                    Grid(columns: 3, spacing: 10) {
                        Button("1") { log("1") }
                        Button("2") { log("2") }
                        Button("3") { log("3") }
                        Button("4") { log("4") }
                        Button("5") { log("5") }
                        Button("6") { log("6") }
                    }
                    Slider($settings.v, from: 0, to: 1, step: 0.1).width(120)
                    Text("геймпад").opacity(0).when(input: gamepad) { .opacity(1) }
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        ui.set_number("settings.v", 0.5);
        ui.draw([1920.0, 1080.0]);
        let at = |ui: &UiScreen| ui.focused().unwrap_or_default();
        // Первое нажатие — первая кнопка, дальше по сетке в стороны.
        ui.pad(UiPad::Right);
        assert_eq!(at(&ui), "1");
        ui.pad(UiPad::Right);
        assert_eq!(at(&ui), "2");
        ui.pad(UiPad::Down);
        assert_eq!(at(&ui), "5", "вниз — под кнопкой, а не следующая по файлу");
        ui.pad(UiPad::Right);
        ui.pad(UiPad::Right);
        assert_eq!(at(&ui), "6", "за краем сетки кнопок нет — выбор на месте");
        ui.pad(UiPad::Up);
        assert_eq!(at(&ui), "3");
        // Вниз до ползунка: влево и вправо меняют значение, а не выбор.
        ui.pad(UiPad::Down);
        ui.pad(UiPad::Down);
        assert!(
            ui.focused().is_some_and(|f| f.is_empty()),
            "ползунок без надписи"
        );
        ui.pad(UiPad::Left);
        assert_eq!(ui.take_changes()[0].value, syntax::Value::Number(0.4));
        // A нажимает выбранную кнопку; подсказка для геймпада видна.
        ui.pad(UiPad::Up);
        match ui.pad(UiPad::Confirm) {
            Some(UiEvent::Click { name, .. }) => assert!(["4", "5", "6"].contains(&name.as_str())),
            e => panic!("{e:?}"),
        }
        ui.draw([1920.0, 1080.0]);
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert_eq!(ui.env.input, "gamepad");
    }

    #[test]
    fn text_field_mistakes_are_explained() {
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        assert!(e("screen M { TextField(settings.player.name) }").contains("TextField:"));
        assert!(e("screen M { TextField($settings.n, max: 0) }").contains("max:"));
        assert!(e("screen M { TextField($settings.n, size: 3) }").contains("TextField:"));
    }

    /// Состояния (МЭ.2): состояние поведения ставится корню элемента, части видят его
    /// через стиль; `selected` у выбора, `dragged` у ползунка, `.when(hover, …)`.
    #[test]
    fn states_reach_parts_of_an_element() {
        let mut ui = UiScreen::parse(
            r#"piece Check($value) {
                Row { Rect().size(20, 20).class(mark) }.toggle($value)
            }
            style Check { mark { .background(#101010) .checked { .background(#00FF00) } } }
            screen S {
                Column(spacing: 20) {
                    Check($settings.music)
                    Stack { Bar(settings.v) }.slide($settings.v, from: 0, to: 10)
                        .size(400, 40).background(#101010).state_layer(off)
                        .dragged { .background(#0000FF) }
                    Rect().size(40, 40).press().background(#101010).state_layer(off)
                        .when(hover, input: mouse) { .background(#FF0000) }
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        ui.set_flag("settings.music", true);
        ui.set_number("settings.v", 2.0);
        let targets = ui.draw([1920.0, 1080.0]).targets.clone();
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert_eq!(
            bg(el(&ui, &[0, 0, 0])),
            [0, 255, 0],
            "часть mark видит checked корня"
        );
        let mid = |r: [f32; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        // Тянут ползунок: dragged, отпустили — нет.
        ui.pointer_move(mid(targets[1].rect));
        ui.pointer_down();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 1])), [0, 0, 255], "ползунок тянут");
        ui.pointer_up();
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 1])), [16, 16, 16]);
        // Наведение через .when.
        ui.pointer_move(mid(targets[2].rect));
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 2])), [255, 0, 0], ".when(hover)");
        ui.set_input("gamepad");
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 2])), [16, 16, 16], "input: mouse уже нет");
    }

    /// Поведения (МЭ.1): любой блок нажимается, переключается и выбирается; состояние
    /// `checked` — по данным игры; действия из скобок вызова элемента уходят его корню.
    #[test]
    fn behaviours_make_any_block_interactive() {
        let mut ui = UiScreen::parse(
            r#"piece Choice(label, $value, is) {
                Row { Text(label) }.choose($value, is).padding(8).background(#101010)
                    .state_layer(off).selected { .background(#FF0000) }
            }
            piece Press(label) { Row { Text(label) }.press() }
            screen S {
                Column(spacing: 20) {
                    Row { Text("Музыка") }.toggle($settings.music).background(#101010)
                        .state_layer(off).checked { .background(#00FF00) }
                    Choice("Легко", $settings.level, "easy")
                    Choice("Трудно", $settings.level, "hard")
                    Press("Играть") { new_game() }
                    Rect().size(10, 10).focusable()
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        ui.set_flag("settings.music", false);
        ui.set_text("settings.level", "easy");
        let targets = ui.draw([1920.0, 1080.0]).targets.clone();
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        assert_eq!(
            targets.len(),
            5,
            "все пять блоков нажимаются или берут фокус"
        );
        assert_eq!(bg(el(&ui, &[0, 1])), [255, 0, 0], "выбрано «Легко»");
        assert_eq!(bg(el(&ui, &[0, 2])), [16, 16, 16]);
        // Щелчок по переключателю и по «Трудно».
        let tap = |ui: &mut UiScreen, r: [f32; 4]| {
            ui.pointer_move([(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]);
            ui.pointer_down();
            ui.pointer_up()
        };
        assert_eq!(tap(&mut ui, targets[0].rect), None);
        assert_eq!(tap(&mut ui, targets[2].rect), None);
        let changes = ui.take_changes();
        assert_eq!(
            changes
                .iter()
                .map(|c| (c.path.as_str(), c.value.clone()))
                .collect::<Vec<_>>(),
            [
                ("settings.music", syntax::Value::Name("true".into())),
                ("settings.level", syntax::Value::Text("hard".into()))
            ]
        );
        ui.draw([1920.0, 1080.0]);
        assert_eq!(bg(el(&ui, &[0, 0])), [0, 255, 0], "переключатель включён");
        assert_eq!(bg(el(&ui, &[0, 1])), [16, 16, 16]);
        assert_eq!(bg(el(&ui, &[0, 2])), [255, 0, 0], "выбрано «Трудно»");
        // Нажатие элемента выполняет действие из скобок вызова.
        match tap(&mut ui, targets[3].rect) {
            Some(UiEvent::Click { actions, .. }) => assert_eq!(actions[0].name, "new_game"),
            other => panic!("{other:?}"),
        }
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        assert!(e("screen M { Row { open(M) } }").contains(".press()"));
        assert!(e("screen M { Row { }.toggle(settings.music) }").contains(".toggle($"));
        assert!(e("screen M { Row { }.choose($settings.l) }").contains(".choose($"));
        assert!(
            e("screen M { Toggle($settings.a).toggle($settings.b) }").contains("уже есть связь")
        );
        assert!(e("screen M { Row { }.press(1) }").contains("без значений"));
        // Свой ползунок: любой блок тянется мышью, значение — в данных.
        let mut ui = UiScreen::parse(
            r#"screen S { Stack { Bar(settings.v) }.slide($settings.v, from: 0, to: 10, step: 1).size(400, 40).align(top_left) }"#,
        )
        .unwrap();
        ui.set_number("settings.v", 0.0);
        let r = ui.draw([1920.0, 1080.0]).targets[0].rect;
        ui.pointer_move([r[0] + 0.62 * (r[2] - r[0]), (r[1] + r[3]) / 2.0]);
        ui.pointer_down();
        ui.pointer_up();
        assert_eq!(ui.take_changes()[0].value, syntax::Value::Number(6.0));
        assert!(e("screen M { Row { }.slide($settings.v, to: 0) }").contains("to больше"));
        assert!(e("style Row { .press() } screen M { Row { } }").contains("в стиле"));
    }

    #[test]
    fn sliders_and_toggles_write_back_through_dollar() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column(spacing: 20) {
                    Slider($settings.audio.volume, from: 0, to: 1, step: 0.05).width(400)
                    Toggle($settings.audio.music).knob(#FFCC00)
                }.align(top_left).padding(0)
            }"#,
        )
        .unwrap();
        ui.set_number("settings.audio.volume", 0.5);
        ui.set_flag("settings.audio.music", false);
        let slider = ui.draw([1920.0, 1080.0]).targets[0].rect;
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        // Мышь на трёх четвертях ползунка: громкость 0.75, и ползунок тянется дальше.
        let mid = (slider[1] + slider[3]) / 2.0;
        assert!(ui.pointer_move([slider[0] + 0.75 * (slider[2] - slider[0]), mid]));
        assert!(ui.pointer_down());
        ui.pointer_move([slider[0] + 0.21 * (slider[2] - slider[0]), mid + 100.0]);
        assert_eq!(ui.pointer_up(), None);
        let changes = ui.take_changes();
        assert_eq!(
            changes.iter().map(|c| c.value.clone()).collect::<Vec<_>>(),
            [syntax::Value::Number(0.75), syntax::Value::Number(0.2)]
        );
        assert_eq!(changes[0].path, "settings.audio.volume");
        // Стрелка вправо у выбранного ползунка — шаг вверх.
        ui.key(UiKey::Right);
        assert_eq!(ui.take_changes()[0].value, syntax::Value::Number(0.25));
        // Переключатель: Tab к нему, Enter меняет; игра пишет обратно — кружок на месте.
        ui.key(UiKey::Next);
        assert_eq!(ui.key(UiKey::Activate), None);
        assert_eq!(
            ui.take_changes()[0].value,
            syntax::Value::Name("true".into())
        );
        let knob = |ui: &mut UiScreen| {
            ui.draw([1920.0, 1080.0])
                .quads
                .iter()
                .rev()
                .find(|q| q.color[2] < 0.1)
                .map(|q| q.rect[0])
                .unwrap()
        };
        let on = knob(&mut ui);
        ui.set_flag("settings.audio.music", false);
        assert!(knob(&mut ui) < on, "кружок ушёл влево");
        assert!(
            ui.take_changes().is_empty(),
            "игра поменяла сама — это не перемена"
        );
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("screen M { Slider(settings.audio.volume) }");
        assert!(bad.contains("Slider:"), "{bad}");
        let bad = e("screen M { Toggle($music) }");
        assert!(bad.contains("путь в данных"), "{bad}");
        let bad = e("screen M { Rect().knob(#FFFFFF) }");
        assert!(bad.contains("Slider и Toggle"), "{bad}");
    }

    #[test]
    fn buttons_run_actions_and_switch_screens() {
        let mut ui = UiScreen::parse(
            r#"screen Menu {
                Column {
                    Button("Настройки") { open(Settings) log("ушли") }.size(200, 40)
                    Button("Монеты") { give(game.hero.coins + 1, "x") }.size(200, 40)
                }.align(top_left)
            }
            screen Settings {
                Button("Назад") { back() }.size(200, 40).align(top_left)
            }"#,
        )
        .unwrap();
        ui.set_number("game.hero.coins", 4.0);
        ui.draw([1920.0, 1080.0]);
        ui.key(UiKey::Next);
        ui.key(UiKey::Next);
        let Some(UiEvent::Click { name, actions }) = ui.key(UiKey::Activate) else {
            panic!("нажатие");
        };
        assert_eq!(name, "Монеты");
        assert_eq!(actions[0].name, "give");
        assert!(!actions[0].is_command());
        assert_eq!(
            actions[0].args,
            [syntax::Value::Number(5.0), syntax::Value::Text("x".into())]
        );
        ui.key(UiKey::Prev);
        let Some(UiEvent::Click { actions, .. }) = ui.key(UiKey::Activate) else {
            panic!("нажатие");
        };
        assert_eq!(actions.len(), 2);
        assert!(actions[1].is_command());
        assert!(ui.can_go_back());
        assert_eq!(ui.screens[ui.current].name, "Settings");
        ui.draw([1920.0, 1080.0]);
        ui.key(UiKey::Next);
        assert_eq!(ui.focused().as_deref(), Some("Назад"));
        ui.key(UiKey::Activate);
        assert_eq!(ui.screens[ui.current].name, "Menu");
        assert!(!ui.can_go_back());
        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("screen M { Button(\"a\") { open(Setings) } }\nscreen Settings { }");
        assert!(bad.contains("Может, Settings?"), "{bad}");
        let bad = e("screen M { Column { quit() } }");
        assert!(bad.contains("в скобках кнопки"), "{bad}");
        let bad = e("screen M { Button(\"a\") { close(1) } }");
        assert!(bad.contains("close: спрятать"), "{bad}");
    }

    /// Оформление (И.6а): градиент — у самого блока, тень и свечение — отдельными
    /// прямоугольниками под ним; ошибки — понятные.
    #[test]
    fn gradient_shadow_and_glow_become_quads() {
        let mut ui = UiScreen::parse(
            "screen A { Rect().size(400, 200).radius(10)
                .background(gradient(#FFFFFF, #000000, 90))
                .shadow(#00000080, 20, y: 8).glow(#FF000080, 6) }",
        )
        .unwrap();
        let draw = ui.draw([960.0, 540.0]);
        let kinds: Vec<_> = draw.quads.iter().map(|q| q.kind).collect();
        let [
            QuadKind::Shadow {
                radius: r1,
                blur: glow,
            },
            QuadKind::Shadow { blur: shadow, .. },
            QuadKind::Block {
                gradient: Some((end, angle)),
                ..
            },
        ] = kinds[..]
        else {
            panic!("{kinds:?}");
        };
        // Окно вдвое меньше: и размеры вдвое меньше.
        assert_eq!((r1, glow, shadow), (5.0, 3.0, 10.0));
        assert_eq!(end, [0.0, 0.0, 0.0, 1.0]);
        assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Тень сдвинута вниз на 8 пикселей экрана 1920×1080, свечение — нет.
        assert_eq!(draw.quads[0].rect, draw.quads[2].rect);
        assert_eq!(draw.quads[1].rect[1], draw.quads[2].rect[1] + 4.0);

        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e("screen A { Rect().background(gradient(#FFFFFF)) }");
        assert!(bad.contains("gradient(#верх, #низ)"), "{bad}");
        let bad = e("screen A { Rect().shadow(16) }");
        assert!(bad.contains(".shadow(#000000AA"), "{bad}");
        let bad = e("screen A { Rect().glow(#FFFFFF, 4, 5) }");
        assert!(bad.contains(".glow(#F5A54A, 12)"), "{bad}");
    }

    /// Простой фон после градиента (например, в `.hover`) — снова один цвет.
    #[test]
    fn plain_background_after_gradient_is_one_color() {
        let mut ui = UiScreen::parse(
            "screen A { Rect().size(10, 10).background(gradient(#FFFFFF, #000000)).background(#FF0000) }",
        )
        .unwrap();
        assert!(el(&ui, &[0]).look.gradient.is_none());
        let draw = ui.draw([1920.0, 1080.0]);
        assert!(matches!(
            draw.quads[0].kind,
            QuadKind::Block { gradient: None, .. }
        ));
    }

    /// «Глаз» редактора (И.11д): спрятанный блок не виден вместе с детьми, а место
    /// в раскладке и рамки блоков те же.
    #[test]
    fn editor_hidden_blocks_vanish_but_keep_their_place() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column {
                    Rect().size(100, 40).background(#FF0000)
                    Column { Rect().size(50, 50).background(#00FF00) }
                    Rect().size(100, 40).background(#0000FF)
                }
            }"#,
        )
        .unwrap();
        let seen = |d: &UiDraw| d.quads.iter().filter(|q| q.color[3] > 0.0).count();
        let before = seen(ui.draw([1920.0, 1080.0]));
        let rect = ui.block_rect(&[0, 2]).unwrap();
        ui.set_editor_hidden([vec![0, 1]].into_iter().collect());
        let after = seen(ui.draw([1920.0, 1080.0]));
        assert_eq!(
            after,
            before - 1,
            "зелёный внутри спрятанного столбца пропал"
        );
        assert_eq!(ui.block_rect(&[0, 2]).unwrap(), rect, "синий не съехал");
        ui.set_editor_hidden(Default::default());
        assert_eq!(seen(ui.draw([1920.0, 1080.0])), before);
    }

    /// `.rotate` (И.11ж): блок и всё внутри повёрнуты вокруг его середины, вложенные
    /// повороты складываются, щелчок попадает в повёрнутую кнопку, соседи не съезжают.
    #[test]
    fn rotate_turns_the_block_and_everything_inside() {
        let mut ui = UiScreen::parse(
            r#"screen S {
                Column {
                    Rect().size(100, 40)
                    Stack {
                        Button("Ок") { log("ок") }.size(200, 20).rotate(90)
                    }
                    .size(200, 200)
                    .rotate(90)
                    Rect().size(100, 40)
                }
            }"#,
        )
        .unwrap();
        ui.draw([1920.0, 1080.0]);
        let (stack, t) = ui.block_frame(&[0, 1]).unwrap();
        assert!((t[0]).abs() < 1e-5 && (t[1] - 1.0).abs() < 1e-5, "{t:?}");
        let mid = [(stack[0] + stack[2]) * 0.5, (stack[1] + stack[3]) * 0.5];
        // Середина на месте.
        let m = turn_point(t, mid);
        assert!((m[0] - mid[0]).abs() < 1e-3 && (m[1] - mid[1]).abs() < 1e-3);
        // Кнопка повёрнута дважды по 90: вверх ногами, как полоса 200×20 по середине.
        let (button, bt) = ui.block_frame(&[0, 1, 0]).unwrap();
        assert!((bt[0] + 1.0).abs() < 1e-5 && bt[1].abs() < 1e-4, "{bt:?}");
        let quads = &ui.draw([1920.0, 1080.0]).quads;
        assert!(quads.iter().any(|q| q.turn == bt));
        assert!(ui.block_at(mid).unwrap().starts_with(&[0, 1, 0]));
        assert!(button[2] - button[0] > 150.0);
        // Повёрнутая полоса 200×20 занимает середину, а над ней пусто: там уже стопка.
        assert_eq!(ui.block_at([mid[0], mid[1] - 50.0]), Some(vec![0, 1]));
        let below = ui.block_rect(&[0, 2]).unwrap();
        assert_eq!(below[1], stack[3], "соседи не съехали");
    }

    /// Значки (И.14в2): `Icon("…")` из Lucide размером с буквы и цветом букв; `.weight`
    /// и переменная темы `icon_weight` — толщина линий; свой `ui/icons/<имя>.svg` важнее.
    #[test]
    fn icons_come_from_lucide_or_the_game_and_take_the_text_color() {
        let mut ui = UiScreen::parse(
            r#"screen A {
                Row {
                    Icon("sword")
                    Icon("lucide:heart").font(48).color(#FF0000)
                    Icon("sword").weight(1)
                    Icon("sword").size(10, 10).weight(bold)
                    Icon("ph:sword").weight(fill)
                    Icon("sword").weight(fill)
                    Icon("gi:broadsword")
                }
            }"#,
        )
        .unwrap();
        let d = ui.draw([1920.0, 1080.0]);
        let icons: Vec<&UiQuad> = d
            .quads
            .iter()
            .filter(|q| matches!(q.kind, QuadKind::Image { .. }))
            .collect();
        assert_eq!(
            icons.len(),
            7,
            "Phosphor и game-icons — с полки движка в репозитории"
        );
        let size = |q: &UiQuad| (q.rect[2] - q.rect[0], q.rect[3] - q.rect[1]);
        assert_eq!(size(icons[0]), (model::DEFAULT_FONT, model::DEFAULT_FONT));
        assert_eq!(size(icons[1]), (48.0, 48.0));
        assert_eq!(size(icons[3]), (10.0, 10.0));
        assert_eq!(icons[0].color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(icons[1].color[0], 1.0);
        assert_eq!(icons[1].color[1], 0.0, "значок красится цветом букв");
        // Другая толщина — другой рисунок; одинаковые значки — одна картинка.
        // Меч 2, сердце, меч 1, мелкий меч 2.5, меч Phosphor fill, меч Lucide fill —
        // обычной толщины, но со своим номером; меч game-icons.
        assert_eq!(d.images.len(), 7);
        assert!(d.solid.is_empty(), "значок не забирает нажатия, как плашка");

        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        assert!(e(r#"screen A { Icon(sword) }"#).contains("имя значка в кавычках"));
        assert!(e(r#"screen A { Icon("ph:") }"#).contains("имя значка"));
        assert!(e(r#"screen A { Icon("gi:") }"#).contains("имя значка"));
        assert!(e(r#"screen A { Icon("sword").weight(9) }"#).contains("thin, light"));
        // У других блоков .weight — толщина букв внутри (СП.2), число 100–900.
        assert!(e(r#"screen A { Rect().weight(1) }"#).contains("от 100 до 900"));

        // Тема задаёт толщину всем значкам; свой файл игры важнее Lucide.
        let dir = std::env::temp_dir().join(format!("reyvec-ui-icons-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(
            dir.join("icons/sword.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 2 L22 22" stroke="currentColor"/></svg>"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"theme T { icon_weight = 1.5 }
            screen S { Row { Icon("sword") Icon("heart") } }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        assert!(ui.files().iter().any(|f| f.ends_with("icons/sword.svg")));
        let d = ui.draw([1920.0, 1080.0]);
        assert_eq!(d.images.len(), 2);
        let screen = &ui.screens[0];
        let Kind::Icon(heart) = &screen.root.children[0].children[1].kind else {
            panic!("не значок");
        };
        assert_eq!(heart.weight, 1.5);
        assert!(ui.icon_files.contains_key("sword"));
        std::fs::write(dir.join("t.rui"), r#"screen T { Icon("нет-такого-x") }"#).unwrap();
        let e = UiScreen::load(&dir, "t.rui").err().unwrap().to_string();
        assert!(e.contains("имя значка"), "{e}");
        std::fs::write(dir.join("t.rui"), r#"screen T { Icon("ph:no-such-icon") }"#).unwrap();
        let e = UiScreen::load(&dir, "t.rui").err().unwrap().to_string();
        assert!(e.contains("нет в Phosphor"), "{e}");
        std::fs::write(dir.join("t.rui"), r#"screen T { Icon("gi:no-such-icon") }"#).unwrap();
        let e = UiScreen::load(&dir, "t.rui").err().unwrap().to_string();
        assert!(e.contains("нет в game-icons.net"), "{e}");
        std::fs::write(dir.join("t.rui"), r#"screen T { Icon("no-such-icon") }"#).unwrap();
        let e = UiScreen::load(&dir, "t.rui").err().unwrap().to_string();
        assert!(e.contains("ни в Lucide"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Настройки импорта картинки (записка `.rset` рядом с ней): чёткие пиксели и
    /// уменьшение при чтении; за запиской экран следит, как за картинкой.
    #[test]
    fn image_import_note_is_read_with_the_image() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-rset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("images")).unwrap();
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[200; 64]).unwrap();
        }
        std::fs::write(dir.join("images/p.png"), &bytes).unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S { Rect().size(64, 64).background(image("images/p.png")) }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        assert!(ui.files().iter().any(|f| f.ends_with("images/p.png.rset")));
        let draw = ui.draw([1920.0, 1080.0]);
        assert!(!draw.images[0].pixel && draw.images[0].size == [4, 4]);
        std::fs::write(
            dir.join("images/p.png.rset"),
            "(filter: pixel, max_side: 2)",
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let draw = ui.draw([1920.0, 1080.0]);
        assert!(draw.images[0].pixel);
        assert_eq!(draw.images[0].size, [2, 2]);
        // Записка с ошибкой — ошибка экрана с её именем.
        std::fs::write(dir.join("images/p.png.rset"), "(filter: sharp)").unwrap();
        let e = UiScreen::load(&dir, "s.rui").err().unwrap().to_string();
        assert!(e.contains("p.png.rset"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Картинки (И.6б): читаются из папки экрана вместе с файлом и попадают в `files()`;
    /// рамка режется на девять частей, простая картинка — один прямоугольник.
    #[test]
    fn an_image_path_from_data_is_read_when_the_game_gives_it() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-live-image-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bg")).unwrap();
        let png = |side: u32| {
            let mut bytes = Vec::new();
            let mut enc = png::Encoder::new(&mut bytes, side, side);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&vec![120; (side * side * 4) as usize])
                .unwrap();
            drop(w);
            bytes
        };
        std::fs::write(dir.join("bg/les.png"), png(4)).unwrap();
        std::fs::write(dir.join("bg/dom.png"), png(8)).unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S {
                Rect().size(100%, 100%).background(image("bg/\(story.scene.background).png"))
            }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        let images = |ui: &mut UiScreen| {
            let mut sizes = Vec::new();
            for _ in 0..3 {
                let d = ui.draw([1920.0, 1080.0]);
                sizes = d.images.iter().map(|i| i.size).collect::<Vec<_>>();
            }
            sizes
        };
        assert!(
            images(&mut ui).is_empty(),
            "игра ещё ничего не дала: без картинки"
        );
        ui.set_text("story.scene.background", "les");
        assert_eq!(images(&mut ui), vec![[4, 4]]);
        ui.set_text("story.scene.background", "dom");
        assert_eq!(
            images(&mut ui),
            vec![[8, 8]],
            "другой путь — другая картинка"
        );
        ui.set_text("story.scene.background", "net-takoy");
        assert!(images(&mut ui).is_empty(), "нет файла — блок без картинки");
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn images_are_read_with_the_screen_and_frames_split_in_nine() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-images-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("images")).unwrap();
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[200; 64]).unwrap();
        }
        std::fs::write(dir.join("images/p.png"), &bytes).unwrap();
        std::fs::write(
            dir.join("s.rui"),
            r#"screen S {
                Column {
                    Rect().size(64, 64).background(image("images/p.png")).radius(8)
                    Rect().size(200, 60).background(frame("images/p.png", slice: 1))
                        .hover { .background(#FF0000) }
                }
            }"#,
        )
        .unwrap();
        let mut ui = UiScreen::load(&dir, "s.rui").unwrap();
        assert!(ui.files().iter().any(|f| f.ends_with("images/p.png")));
        let draw = ui.draw([1920.0, 1080.0]);
        assert_eq!(draw.images.len(), 1, "одна картинка на два блока");
        assert_eq!(draw.images[0].size, [4, 4]);
        let kinds: Vec<_> = draw.quads.iter().map(|q| q.kind).collect();
        assert_eq!(kinds.len(), 1 + 9, "{kinds:?}");
        assert!(matches!(
            kinds[0],
            QuadKind::Image {
                image: 0,
                radius: 8.0,
                ..
            }
        ));
        // Угол рамки — квадрат шириной края (1 пиксель экрана 1920×1080).
        let r = draw.quads[1].rect;
        assert_eq!((r[2] - r[0], r[3] - r[1]), (1.0, 1.0));

        std::fs::write(
            dir.join("t.rui"),
            r#"screen T { Rect().background(image("images/нет.png")) }"#,
        )
        .unwrap();
        let e = UiScreen::load(&dir, "t.rui").err().unwrap().to_string();
        assert!(e.contains("картинка «images/нет.png» не прочитана"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);

        let e = |src: &str| UiScreen::parse(src).err().unwrap().to_string();
        let bad = e(r#"screen A { Rect().background(frame("a.png")) }"#);
        assert!(bad.contains("slice: 12"), "{bad}");
        let bad = e(r#"screen A { Rect().background(image("a.jpg")) }"#);
        assert!(bad.contains("только файлы .png"), "{bad}");
        let bad = e(r#"screen A { Rect().background(shape("a.png")) }"#);
        assert!(bad.contains("нужен файл .svg"), "{bad}");
        // Рисунок SVG рисуется под размер блока в пикселях окна и берётся готовым, пока
        // размер тот же.
        let mut ui =
            UiScreen::parse(r#"screen A { Rect().size(200, 100).background(shape("v.svg")) }"#)
                .unwrap();
        ui.set_vector(
            "v.svg",
            image::UiVector::parse(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1"><rect width="2" height="1"/></svg>"#,
            )
            .unwrap(),
        );
        let key = {
            let d = ui.draw([960.0, 540.0]);
            assert_eq!(d.images[0].size, [100, 50]);
            d.images[0].key
        };
        ui.draw([961.0, 540.0]);
        assert_eq!(ui.draw([960.0, 540.0]).images[0].key, key);
        assert_eq!(ui.draw([1920.0, 1080.0]).images[0].size, [200, 100]);
        // Экран, данный текстом, без своей картинки просто её не рисует.
        let mut ui =
            UiScreen::parse(r#"screen A { Rect().size(9, 9).background(image("x.png")) }"#)
                .unwrap();
        assert!(ui.draw([1920.0, 1080.0]).quads.is_empty());
        ui.set_image("x.png", image::UiImage::new(1, 1, vec![255; 4]));
        assert_eq!(ui.draw([1920.0, 1080.0]).quads.len(), 1);
    }
}
