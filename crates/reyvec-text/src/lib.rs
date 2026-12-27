//! `reyvec-text`: текст векторного слоя ReyVec без видеокарты.
//!
//! Как и с фигурами, процессор работает с текстом один раз, а не каждый кадр:
//!
//! - когда блок текста появляется или меняется, [`TextLibrary`] раскладывает его по
//!   строкам (библиотека `parley`: формы букв, переносы по словам, выравнивание) и
//!   превращает в список прямоугольников букв ([`GlyphQuad`]);
//! - каждая новая буква один раз попадает в атлас ([`GlyphAtlas`]): поле расстояний MSDF
//!   (библиотека `fdsm`), по которому шейдер рисует её чёткой при любом размере;
//! - каждый кадр на сцене стоит только запись «блок N здесь, такого цвета»
//!   ([`reyvec_vector::TextInstance`]), сколько бы букв в блоке ни было.
//!
//! Шрифт по умолчанию — Inter (лицензия OFL, тот же, что у панели отладки): латиница и
//! кириллица. Свои шрифты добавляются через [`TextLibrary::add_font`]. Системные шрифты
//! не читаются: игра должна выглядеть одинаково на любом компьютере.
//!
//! Запасные шрифты (И.10б, [`TextLibrary::add_fallback_font`]): буквы, которых нет в
//! шрифте блока (японские, китайские, арабские), берутся из первого запасного шрифта,
//! где они есть. Так японский язык игры работает без правки экранов.

mod atlas;
pub mod fx;
pub mod markup;

use parley::fontique::Blob;
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontFamilyName,
    FontStyle, FontWeight, InlineBox, InlineBoxKind, Layout, LayoutContext, LineBreak, LineHeight,
    PositionedLayoutItem, StyleProperty, VerticalAlign,
};
use reyvec_vector::{Color, TextId};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub use atlas::{
    ATLAS_WIDTH, AtlasGlyph, EM_PIXELS, GlyphAtlas, MAX_GROW, MAX_HEIGHT, RANGE, cover,
};

/// Встроенный шрифт Inter (OFL-1.1, файл лицензии рядом со шрифтом).
const INTER: &[u8] = include_bytes!("../../../engine-content/fonts/Inter-Regular.otf");
/// Он же полужирный (600): его берут блоки с [`TextBlock::weight`] больше 500.
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../engine-content/fonts/Inter-SemiBold.otf");
/// Обычная толщина букв (как в CSS: 100 — тонкие, 400 — обычные, 700 — жирные).
pub const NORMAL_WEIGHT: u16 = 400;
/// Имя встроенного шрифта.
pub const DEFAULT_FAMILY: &str = "Inter";
/// Размер шрифта, в котором parley раскладывает строки. Потом всё масштабируется до
/// размера блока: так раскладка не зависит от мелких чисел сцены (высота экрана — 2).
const LAYOUT_SIZE: f32 = 64.0;

/// Ошибки текста.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("в файле шрифта нет ни одного шрифта, который можно прочитать")]
    BadFont,
}

/// Выравнивание строк в блоке.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    /// По ширине: пробелы растягиваются до краёв блока (последняя строка абзаца по
    /// левому краю, как в книгах).
    Justify,
}

impl Align {
    /// Название для панели и лога.
    pub fn label(self) -> &'static str {
        match self {
            Align::Left => "по левому краю",
            Align::Center => "по центру",
            Align::Right => "по правому краю",
            Align::Justify => "по ширине",
        }
    }
}

/// Блок текста: что написать и как разложить.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBlock {
    /// Текст. `\n` — новый абзац.
    pub text: String,
    /// Размер шрифта (высота «em») в единицах сцены: высота экрана — 2.
    pub size: f32,
    /// Ширина блока в единицах сцены: длинные строки переносятся по словам. `None` — без
    /// переносов, только по `\n`.
    pub max_width: Option<f32>,
    pub align: Align,
    /// Расстояние между строками в долях размера шрифта.
    pub line_height: f32,
    /// Цвет (линейный, с прозрачностью). На сцене умножается на оттенок экземпляра.
    pub color: Color,
    /// Шрифт по имени семейства. `None` — Inter.
    pub family: Option<String>,
    /// Толщина букв, 100–900 как в CSS. Берётся ближайшее начертание шрифта: у Inter
    /// есть обычное (400) и полужирное (600).
    pub weight: u16,
    /// Посчитать места курсора между буквами ([`LaidOutText::carets`]): для поля ввода.
    pub carets: bool,
    /// Разбирать теги разметки в тексте (`{b}`, `{color=…}`, ТК.3, [`markup`]).
    /// Ошибочный тег остаётся текстом.
    pub markup: bool,
    /// Добавка к расстоянию между буквами, в единицах размера (ТК.4).
    pub letter_spacing: f32,
    /// Отступ первой строки каждого абзаца, в единицах размера (ТК.4).
    pub indent: f32,
    /// Не больше стольких строк: что не влезло, заменяется многоточием (ТК.4).
    pub max_lines: Option<u16>,
    /// Большие или маленькие буквы (ТК.4).
    pub case: Case,
    /// Где можно переносить строку (ТК.4): по умолчанию строго, с японскими правилами.
    pub line_break: Break,
    /// Названия клавиш действий для `{key=…}` (ТК.5): действие → «Пробел», «A».
    /// Действия нет — пишется само его имя.
    pub keys: Arc<BTreeMap<String, String>>,
    /// Ширина к высоте картинок `{image=…}` по пути (ТК.5); нет — квадрат.
    pub aspects: Arc<BTreeMap<String, f32>>,
    /// Вертикальный текст (ТК.9): строки идут столбцами сверху вниз, столбцы — справа
    /// налево, буквы стоят прямо. `max_width` тогда — длина столбца.
    pub vertical: bool,
}

/// Регистр букв блока (ТК.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Case {
    #[default]
    AsIs,
    Upper,
    Lower,
}

/// Правила переноса строк (ТК.4), как `line-break` в CSS. `Strict` — по умолчанию: в
/// японском и китайском строка не начинается с «。」ー» и маленьких кан.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Break {
    #[default]
    Strict,
    Normal,
    Loose,
    /// Где угодно, даже посреди слова.
    Anywhere,
}

/// Есть ли в файле шрифта (у `.ttc` — в первом шрифте) все буквы `text`: пробелы, цифры
/// и знаки не считаются. Для списка шрифтов, подходящих языку.
pub fn font_covers(data: &[u8], text: &str) -> bool {
    use skrifa::MetadataProvider;
    let Ok(font) = skrifa::FontRef::from_index(data, 0) else {
        return false;
    };
    let map = font.charmap();
    text.chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| map.map(c).is_some())
}

/// Многоточие вместо того, что не влезло в `max_lines`.
pub const ELLIPSIS: &str = "…";

impl TextBlock {
    /// Белый текст Inter размером `size`, без переносов, по левому краю.
    pub fn new(text: impl Into<String>, size: f32) -> Self {
        Self {
            text: text.into(),
            size,
            max_width: None,
            align: Align::Left,
            line_height: 1.25,
            color: Color::WHITE,
            family: None,
            weight: NORMAL_WEIGHT,
            carets: false,
            markup: false,
            letter_spacing: 0.0,
            indent: 0.0,
            max_lines: None,
            case: Case::AsIs,
            line_break: Break::Strict,
            keys: Arc::default(),
            aspects: Arc::default(),
            vertical: false,
        }
    }

    /// Вертикальный текст (ТК.9): столбцы сверху вниз, справа налево; ширина блока
    /// ([`TextBlock::width`]) — длина столбца.
    #[must_use]
    pub fn with_vertical(mut self, on: bool) -> Self {
        self.vertical = on;
        self
    }

    /// Названия клавиш действий для `{key=…}` (ТК.5).
    #[must_use]
    pub fn with_keys(mut self, keys: Arc<BTreeMap<String, String>>) -> Self {
        self.keys = keys;
        self
    }

    /// Ширина к высоте картинок `{image=…}` (ТК.5).
    #[must_use]
    pub fn with_aspects(mut self, aspects: Arc<BTreeMap<String, f32>>) -> Self {
        self.aspects = aspects;
        self
    }

    /// Посчитать места курсора (для поля ввода текста).
    #[must_use]
    pub fn with_carets(mut self) -> Self {
        self.carets = true;
        self
    }

    #[must_use]
    pub fn width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    #[must_use]
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    #[must_use]
    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    /// Толщина букв, 100–900 ([`NORMAL_WEIGHT`] — обычные).
    #[must_use]
    pub fn weight(mut self, weight: u16) -> Self {
        self.weight = weight.clamp(1, 1000);
        self
    }

    /// Не больше `n` строк, дальше многоточие (ТК.4).
    #[must_use]
    pub fn with_max_lines(mut self, n: u16) -> Self {
        self.max_lines = Some(n);
        self
    }

    #[must_use]
    pub fn with_case(mut self, case: Case) -> Self {
        self.case = case;
        self
    }

    /// Отступ первой строки абзаца (ТК.4).
    #[must_use]
    pub fn with_indent(mut self, indent: f32) -> Self {
        self.indent = indent.max(0.0);
        self
    }

    #[must_use]
    pub fn with_letter_spacing(mut self, spacing: f32) -> Self {
        self.letter_spacing = spacing;
        self
    }

    #[must_use]
    pub fn with_break(mut self, rule: Break) -> Self {
        self.line_break = rule;
        self
    }

    /// Разбирать теги разметки (ТК.3).
    #[must_use]
    pub fn with_markup(mut self) -> Self {
        self.markup = true;
        self
    }

    #[must_use]
    pub fn family(mut self, family: impl Into<String>) -> Self {
        self.family = Some(family.into());
        self
    }
}

/// Буква блока, готовая к рисованию.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphQuad {
    /// Прямоугольник в координатах блока (единицы сцены, y вверх, левый верхний угол
    /// блока в нуле): левый, верхний, правый, нижний.
    pub rect: [f32; 4],
    /// Тот же прямоугольник в пикселях атласа: левый, верхний, правый, нижний.
    pub uv: [f32; 4],
    /// Свой цвет и прозрачность из разметки (`{color=…}`, `{alpha=…}`).
    pub paint: Paint,
    /// Наклон (`{i}` у шрифта без наклонного начертания): на сколько сдвигается вправо
    /// точка на единицу высоты над строкой `baseline` (y блока, вверх).
    pub skew: f32,
    pub baseline: f32,
    /// Размер шрифта буквы в единицах блока (для эффектов по буквам, ТК.7).
    pub em: f32,
    /// Номер буквы в блоке по порядку.
    pub seq: u32,
}

/// Цвет куска текста из разметки: свой цвет (или цвет блока) и множитель прозрачности.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub color: Option<Color>,
    pub alpha: f32,
    /// Кусок в рамке (`{cap}`, `{key=…}`, ТК.5).
    pub cap: bool,
    /// Эффект по буквам (`{wave}` и др., ТК.7).
    pub fx: Option<fx::LetterFx>,
    /// Ссылка `{a=…}` (ТК.8): номер цели в [`markup::link_target`].
    pub link: Option<u32>,
}

impl Paint {
    /// Цвет блока как есть.
    pub const PLAIN: Self = Self {
        color: None,
        alpha: 1.0,
        cap: false,
        fx: None,
        link: None,
    };

    /// Итоговый цвет при цвете блока `base`.
    pub fn over(self, base: Color) -> Color {
        let mut c = self.color.unwrap_or(base);
        c.a *= self.alpha;
        c
    }
}

impl Default for Paint {
    fn default() -> Self {
        Self::PLAIN
    }
}

/// Черта под буквами или через них (`{u}`, `{s}`): прямоугольник, как у буквы. У
/// рамки `{cap}` (`paint.cap`) прямоугольник — сама рамка вокруг слов.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub rect: [f32; 4],
    pub paint: Paint,
}

/// Место вставки в строке (ТК.5): что рисовать, где (как у буквы: левый, верхний,
/// правый, нижний, y вверх) и каким цветом букв.
#[derive(Clone, Debug, PartialEq)]
pub struct AtomBox {
    pub kind: markup::AtomKind,
    pub rect: [f32; 4],
    pub paint: Paint,
}

/// Высота вставки в долях размера букв.
pub const ATOM_HEIGHT: f32 = 1.0;
/// Насколько вставка опущена ниже строки букв, в долях её высоты.
const ATOM_DROP: f32 = 0.2;
/// Поля рамки `{cap}` слева и справа, в долях размера букв.
pub const CAP_PAD: f32 = 0.3;
/// Первый номер вставки parley у значков и картинок; у полей рамки — следующий.
const ATOM_IDS: u64 = 1 << 32;
const CAP_IDS: u64 = 2 << 32;
/// Номера пустых вставок над словами с фуриганой: они поднимают строку.
const RUBY_IDS: u64 = 3 << 32;
/// Размер букв фуриганы (ТК.9) в долях размера слова под ней.
pub const RUBY_SIZE: f32 = 0.5;
/// Высота строки над словом с фуриганой в долях размера букв: верх букв и сама фуригана.
const RUBY_LIFT: f32 = 0.95 + RUBY_SIZE * 1.2;

/// Разложенный блок.
#[derive(Clone, Debug, PartialEq)]
pub struct LaidOutText {
    pub glyphs: Vec<GlyphQuad>,
    /// Рамка блока в его координатах: левый, нижний, правый, верхний (0). Ширина — ширина
    /// блока (или самой длинной строки, если ширина не задана).
    pub bounds: [f32; 4],
    /// Сколько получилось строк.
    pub lines: usize,
    /// Самое длинное слово (кусок без места для переноса), единицы сцены: уже этого
    /// блок не сжать, перенос не поможет.
    pub min_width: f32,
    pub color: Color,
    /// Места курсора, если их просили ([`TextBlock::with_carets`]): по одному на каждую
    /// границу букв по порядку, первый — перед текстом, последний — после.
    pub carets: Vec<Caret>,
    /// Черты подчёркивания и зачёркивания (ТК.3), рамки `{cap}` (ТК.5).
    pub rules: Vec<Rule>,
    /// Значки и картинки в строке (ТК.5).
    pub atoms: Vec<AtomBox>,
}

/// Место курсора в тексте.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    /// Байт текста, перед которым стоит курсор.
    pub index: usize,
    /// Где рисовать черту: по горизонтали от левого края блока, сверху и снизу — вниз
    /// от верха блока (в единицах сцены, как размер шрифта).
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

impl LaidOutText {
    /// Ширина и высота блока в единицах сцены.
    pub fn size(&self) -> (f32, f32) {
        (
            self.bounds[2] - self.bounds[0],
            self.bounds[3] - self.bounds[1],
        )
    }
}

/// Все блоки текста и атлас их букв.
pub struct TextLibrary {
    fonts: FontContext,
    layouts: LayoutContext<u16>,
    atlas: GlyphAtlas,
    blocks: Vec<(TextBlock, LaidOutText)>,
    revision: u64,
    /// Семейства запасных шрифтов по порядку (И.10б).
    fallbacks: Vec<String>,
    /// Другие имена шрифтов для `{font=…}` (имя файла → семейство), без больших букв.
    aliases: HashMap<String, String>,
    /// Сколько файлов запасных шрифтов добавлено.
    fallback_files: usize,
    /// Сколько файлов шрифтов добавлено всего (со встроенными и запасными).
    font_files: usize,
    /// Блоки, убранные последним [`Self::clear_blocks`], по тексту: такой же блок в
    /// следующей сборке берётся готовым, без новой раскладки.
    kept: HashMap<String, Vec<(TextBlock, LaidOutText)>>,
}

impl Default for TextLibrary {
    fn default() -> Self {
        Self::new()
    }
}

/// Копия: те же шрифты, атлас (с той же отметкой) и готовые блоки; место для
/// раскладки — своё, пустое.
impl Clone for TextLibrary {
    fn clone(&self) -> Self {
        Self {
            fonts: self.fonts.clone(),
            layouts: LayoutContext::new(),
            atlas: self.atlas.clone(),
            blocks: self.blocks.clone(),
            revision: self.revision,
            fallbacks: self.fallbacks.clone(),
            aliases: self.aliases.clone(),
            fallback_files: self.fallback_files,
            font_files: self.font_files,
            kept: self.kept.clone(),
        }
    }
}

impl TextLibrary {
    /// Пустая библиотека со встроенным шрифтом Inter.
    pub fn new() -> Self {
        let mut lib = Self {
            fonts: FontContext::new(),
            layouts: LayoutContext::new(),
            atlas: GlyphAtlas::new(),
            blocks: Vec::new(),
            revision: 0,
            fallbacks: Vec::new(),
            aliases: HashMap::new(),
            fallback_files: 0,
            font_files: 0,
            kept: HashMap::new(),
        };
        // Байты встроенных шрифтов общие на все библиотеки: экран интерфейса делает
        // новую библиотеку при каждой сборке.
        static BUILT_IN: std::sync::OnceLock<[Arc<Vec<u8>>; 2]> = std::sync::OnceLock::new();
        let [regular, semibold] =
            BUILT_IN.get_or_init(|| [Arc::new(INTER.to_vec()), Arc::new(INTER_SEMIBOLD.to_vec())]);
        lib.add_font_shared(regular.clone())
            .expect("встроенный шрифт Inter читается");
        lib.add_font_shared(semibold.clone())
            .expect("встроенный шрифт Inter SemiBold читается");
        lib
    }

    /// Заглушка, которая только держит место (её не рисуют и в неё не добавляют
    /// тексты): без шрифтов и атласа, ничего не копирует и не выделяет. Нужна, когда
    /// библиотеку на время забирают у владельца (`std::mem::replace`), — настоящая
    /// [`Self::new`] копирует встроенный шрифт и чистит атлас, а это заметная часть
    /// пересборки экрана интерфейса (Роман, 2026-12-08: рывки при правке экранов).
    pub fn placeholder() -> Self {
        Self {
            fonts: FontContext::new(),
            layouts: LayoutContext::new(),
            atlas: GlyphAtlas::empty(),
            blocks: Vec::new(),
            revision: 0,
            fallbacks: Vec::new(),
            aliases: HashMap::new(),
            fallback_files: 0,
            font_files: 0,
            kept: HashMap::new(),
        }
    }

    /// Это заглушка [`Self::placeholder`]: ей нужна настоящая библиотека взамен.
    pub fn is_placeholder(&self) -> bool {
        self.atlas.size() == (0, 0)
    }

    /// Добавляет шрифт из файла (OTF, TTF или коллекция). Возвращает имена его семейств
    /// для [`TextBlock::family`].
    pub fn add_font(&mut self, data: Vec<u8>) -> Result<Vec<String>, TextError> {
        self.add_font_shared(Arc::new(data))
    }

    /// То же, что [`Self::add_font`], без копии данных: один файл шрифта можно отдать
    /// многим библиотекам (у экрана интерфейса библиотека новая при каждой сборке).
    pub fn add_font_shared(&mut self, data: Arc<Vec<u8>>) -> Result<Vec<String>, TextError> {
        // С новым шрифтом прежняя раскладка может стать другой.
        self.kept.clear();
        let families = self.fonts.collection.register_fonts(Blob::new(data), None);
        let names: Vec<String> = families
            .iter()
            .filter_map(|(id, _)| self.fonts.collection.family_name(*id).map(str::to_owned))
            .collect();
        if names.is_empty() {
            return Err(TextError::BadFont);
        }
        self.font_files += 1;
        Ok(names)
    }

    /// Добавляет запасной шрифт (И.10б): из него берутся буквы, которых нет в шрифте
    /// блока и в запасных шрифтах, добавленных раньше. Блоки, разложенные до этого, не
    /// меняются. Возвращает имена семейств шрифта.
    pub fn add_fallback_font(&mut self, data: Arc<Vec<u8>>) -> Result<Vec<String>, TextError> {
        let names = self.add_font_shared(data)?;
        self.fallback_files += 1;
        for n in &names {
            if !self.fallbacks.contains(n) {
                self.fallbacks.push(n.clone());
            }
        }
        Ok(names)
    }

    /// Уже добавленный шрифт `family` — ещё и запасной: буквы, которых нет в шрифте
    /// блока, берутся и из него.
    pub fn use_as_fallback(&mut self, family: &str) {
        if !self.fallbacks.iter().any(|f| f == family) {
            self.fallbacks.push(family.to_owned());
        }
    }

    /// Ещё одно имя шрифта для тега `{font=…}`: например, имя файла `Pixel` для
    /// семейства из этого файла.
    pub fn alias(&mut self, name: &str, family: &str) {
        self.aliases.insert(name.to_lowercase(), family.to_owned());
        self.kept.clear();
    }

    /// Раскладывает блок и добавляет его в библиотеку.
    pub fn add(&mut self, block: TextBlock) -> TextId {
        let ready = self.kept.get_mut(&block.text).and_then(|same| {
            let i = same.iter().position(|(b, _)| *b == block)?;
            Some(same.swap_remove(i).1)
        });
        let laid = match ready {
            Some(l) => l,
            None => self.lay_out(&block),
        };
        self.blocks.push((block, laid));
        self.revision += 1;
        TextId(self.blocks.len() as u32 - 1)
    }

    /// Меняет блок `id` (новый текст, размер, ширина…) и раскладывает его заново. Делать
    /// это стоит, когда текст правда изменился, а не каждый кадр: раскладка и загрузка на
    /// видеокарту стоят времени процессора. Неизвестный `id` пропускается.
    pub fn set(&mut self, id: TextId, block: TextBlock) {
        if self
            .blocks
            .get(id.0 as usize)
            .is_none_or(|(b, _)| *b == block)
        {
            return;
        }
        let laid = self.lay_out(&block);
        self.blocks[id.0 as usize] = (block, laid);
        self.revision += 1;
    }

    /// Разложенный блок `id`.
    pub fn get(&self, id: TextId) -> Option<&LaidOutText> {
        self.blocks.get(id.0 as usize).map(|(_, l)| l)
    }

    /// Описание блока `id`.
    pub fn block(&self, id: TextId) -> Option<&TextBlock> {
        self.blocks.get(id.0 as usize).map(|(b, _)| b)
    }

    /// Все блоки по порядку номеров.
    pub fn iter(&self) -> impl Iterator<Item = (TextId, &LaidOutText)> {
        self.blocks
            .iter()
            .enumerate()
            .map(|(i, (_, l))| (TextId(i as u32), l))
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Атлас букв всех блоков.
    /// Убрать все блоки, оставив шрифты и готовые буквы атласа: тексты собираются заново
    /// без повторной подготовки букв (у экрана интерфейса — при каждой сборке).
    /// Убранные блоки остаются в запасе до следующего вызова: такой же блок, добавленный
    /// снова, не раскладывается заново.
    pub fn clear_blocks(&mut self) {
        self.kept.clear();
        for (b, l) in self.blocks.drain(..) {
            self.kept.entry(b.text.clone()).or_default().push((b, l));
        }
        self.revision += 1;
    }

    /// Сколько файлов шрифтов добавлено всего: встроенные, свои и запасные.
    pub fn font_count(&self) -> usize {
        self.font_files
    }

    /// Сколько файлов запасных шрифтов добавлено (И.10б).
    pub fn fallback_count(&self) -> usize {
        self.fallback_files
    }

    pub fn atlas(&self) -> &GlyphAtlas {
        &self.atlas
    }

    /// Растёт при каждом изменении блоков или атласа: по нему видеокарта понимает, что
    /// пора загрузить текст заново.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Раскладка строки `rich` по ширине `max` (единицы раскладки) и цвета кусков.
    fn shape(
        &mut self,
        block: &TextBlock,
        rich: &markup::Rich,
        max: Option<f32>,
    ) -> (Layout<u16>, Vec<(std::ops::Range<usize>, Paint)>) {
        let scale = block.size / LAYOUT_SIZE;
        let family = block.family.as_deref().unwrap_or(DEFAULT_FAMILY);
        let text = rich.text.as_str();
        // Шрифт, за ним встроенный Inter (у своего шрифта игры может не быть, например,
        // кириллицы) и запасные (И.10б): буква берётся из первого, где она есть.
        let fallbacks = &self.fallbacks;
        let stack_of = |family: &str| -> Vec<FontFamilyName<'static>> {
            std::iter::once(family)
                .chain((family != DEFAULT_FAMILY).then_some(DEFAULT_FAMILY))
                .chain(
                    fallbacks
                        .iter()
                        .map(String::as_str)
                        .filter(|f| *f != family),
                )
                .map(|f| FontFamilyName::named(f).into_owned())
                .collect()
        };
        let paints = paints_of(&rich.spans, text.len());
        let mut builder = self
            .layouts
            .ranged_builder(&mut self.fonts, text, 1.0, false);
        builder.push_default(StyleProperty::FontSize(LAYOUT_SIZE));
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(
            stack_of(family).into(),
        )));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            block.weight,
        ))));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            block.line_height,
        )));
        if block.letter_spacing != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(block.letter_spacing / scale));
        }
        // Вертикальные начертания знаков (、。ー「」): шрифт сам ставит их как надо в
        // столбце, если они у него есть.
        if block.vertical {
            builder.push_default(StyleProperty::FontFeatures("\"vert\" 1".into()));
        }
        builder.push_default(StyleProperty::LineBreak(match block.line_break {
            Break::Strict => LineBreak::Strict,
            Break::Normal => LineBreak::Normal,
            Break::Loose => LineBreak::Loose,
            Break::Anywhere => LineBreak::Anywhere,
        }));
        // Размеры вложенных `{size=+8}` считаются от окружающего куска.
        let mut sizes: Vec<(std::ops::Range<usize>, f32)> = Vec::new();
        for span in &rich.spans {
            let r = span.range.clone();
            use markup::SpanStyle as S;
            match &span.style {
                S::Weight(w) => {
                    builder.push(StyleProperty::FontWeight(FontWeight::new(f32::from(*w))), r)
                }
                S::Italic(on) => builder.push(
                    StyleProperty::FontStyle(if *on {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    }),
                    r,
                ),
                S::Underline(on) => builder.push(StyleProperty::Underline(*on), r),
                S::Strike(on) => builder.push(StyleProperty::Strikethrough(*on), r),
                S::Size(change) => {
                    let around = sizes
                        .iter()
                        .rev()
                        .find(|(o, _)| o.start <= r.start && r.end <= o.end)
                        .map_or(block.size, |(_, v)| *v);
                    let size = change.apply(around);
                    sizes.push((r.clone(), size));
                    builder.push(StyleProperty::FontSize(size / scale), r);
                }
                S::Font(name) => {
                    let named = self
                        .aliases
                        .get(&name.to_lowercase())
                        .map_or(name.as_str(), String::as_str);
                    builder.push(
                        StyleProperty::FontFamily(FontFamily::List(stack_of(named).into())),
                        r,
                    );
                }
                S::Spacing(k) => builder.push(StyleProperty::LetterSpacing(k / scale), r),
                // Цвет, прозрачность и рамка — кистью по кускам ниже.
                S::Color(_) | S::Alpha(_) | S::Cap | S::Fx(_) | S::Link(_) => {}
                // Скорость печати (ТК.6) раскладку не меняет, слово фуриганы — тоже.
                S::Speed(_) | S::RubyBase | S::NoAlt => {}
            }
        }
        for (i, (range, _)) in paints.iter().enumerate().skip(1) {
            builder.push(StyleProperty::Brush(i as u16), range.clone());
        }
        // Размер букв у байта `at`: самый внутренний `{size=…}` вокруг него.
        let size_at = |at: usize| {
            sizes
                .iter()
                .rev()
                .find(|(o, _)| o.start <= at && at < o.end)
                .map_or(block.size, |(_, v)| *v)
        };
        // Значки и картинки (ТК.5): вставка высотой с буквы, немного ниже строки.
        for (i, atom) in rich.atoms.iter().enumerate() {
            let h = size_at(atom.at) * ATOM_HEIGHT / scale;
            let aspect = match &atom.kind {
                markup::AtomKind::Image(p) => block.aspects.get(p).copied().unwrap_or(1.0),
                _ => 1.0,
            };
            builder.push_inline_box(InlineBox {
                id: ATOM_IDS + i as u64,
                kind: InlineBoxKind::InFlow,
                index: atom.at,
                width: h * aspect.clamp(0.05, 20.0),
                height: h,
                baseline: Some(h * (1.0 - ATOM_DROP)),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        // Фуригана (ТК.9): пустая вставка в начале слова, высокая — строка над ним
        // становится выше на место мелких букв.
        for (i, ruby) in rich.rubies.iter().enumerate() {
            let h = size_at(ruby.base.start) * RUBY_LIFT / scale;
            builder.push_inline_box(InlineBox {
                id: RUBY_IDS + i as u64,
                kind: InlineBoxKind::InFlow,
                index: ruby.base.start,
                width: 0.0,
                height: h,
                baseline: Some(h),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        // Поля рамки `{cap}` слева и справа от слов.
        let caps = rich
            .spans
            .iter()
            .filter(|s| s.style == markup::SpanStyle::Cap);
        for (i, cap) in caps.enumerate() {
            let pad = size_at(cap.range.start) * CAP_PAD / scale;
            for (j, index) in [cap.range.start, cap.range.end].into_iter().enumerate() {
                builder.push_inline_box(InlineBox {
                    id: CAP_IDS + (2 * i + j) as u64,
                    kind: InlineBoxKind::InFlow,
                    index,
                    width: pad,
                    height: 0.0,
                    baseline: None,
                    vertical_align: VerticalAlign::BASELINE,
                });
            }
        }
        // Отступ абзаца (ТК.4): пустая вставка шириной в отступ в начале каждого абзаца.
        if block.indent > 0.0 && !block.carets {
            let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
            for (n, index) in starts.enumerate() {
                builder.push_inline_box(InlineBox {
                    id: n as u64,
                    kind: InlineBoxKind::InFlow,
                    index,
                    width: block.indent / scale,
                    height: 0.0,
                    baseline: None,
                    vertical_align: VerticalAlign::BASELINE,
                });
            }
        }
        let mut layout: Layout<u16> = builder.build(text);
        layout.break_all_lines(max);
        (layout, paints)
    }

    fn lay_out(&mut self, block: &TextBlock) -> LaidOutText {
        let scale = block.size / LAYOUT_SIZE;
        // Разметка (ТК.3): строка без тегов и куски с видом.
        let mut rich = if block.markup {
            markup::parse_lenient(&block.text)
        } else {
            markup::Rich {
                text: block.text.clone(),
                ..markup::Rich::default()
            }
        };
        rich = with_keys(rich, &block.keys);
        if block.case != Case::AsIs {
            rich = recase(&rich, block.case);
        }
        let max = block.max_width.filter(|w| *w > 0.0).map(|w| w / scale);
        let (mut layout, mut paints) = self.shape(block, &rich, max);
        let min_width = layout.calculate_content_widths().min * scale;
        // Не больше N строк (ТК.4): режем после последней видимой строки и ставим
        // многоточие; пока с ним строк больше — убираем по букве.
        if let Some(n) = block.max_lines.filter(|n| *n > 0)
            && layout.len() > usize::from(n)
        {
            let mut cut = layout
                .lines()
                .nth(usize::from(n) - 1)
                .map_or(0, |l| l.text_range().end);
            loop {
                let short = truncated(&rich, cut);
                let (l, p) = self.shape(block, &short, max);
                if l.len() <= usize::from(n) || cut == 0 {
                    rich = short;
                    (layout, paints) = (l, p);
                    break;
                }
                cut = rich.text[..cut]
                    .char_indices()
                    .next_back()
                    .map_or(0, |(i, _)| i);
            }
        }
        let text = rich.text.as_str();
        // Без заданной ширины выравниваем внутри самой длинной строки.
        let width = match max {
            Some(w) => w,
            None => {
                let w = layout.width();
                layout.break_all_lines(Some(w + 0.5));
                w
            }
        };
        let alignment = match block.align {
            Align::Left => Alignment::Left,
            Align::Center => Alignment::Center,
            Align::Right => Alignment::Right,
            Align::Justify => Alignment::Justify,
        };
        layout.align(alignment, AlignmentOptions::default());

        let mut glyphs = Vec::new();
        let mut rules = Vec::new();
        let paint_of = |brush: u16| paints.get(usize::from(brush)).map_or(Paint::PLAIN, |p| p.1);
        let mut atoms = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                let run = match item {
                    PositionedLayoutItem::GlyphRun(run) => run,
                    PositionedLayoutItem::InlineBox(b) => {
                        let Some(atom) = (b.id >= ATOM_IDS && b.id < CAP_IDS)
                            .then(|| rich.atoms.get((b.id - ATOM_IDS) as usize))
                            .flatten()
                        else {
                            continue;
                        };
                        let paint = paints
                            .iter()
                            .skip(1)
                            .find(|(r, _)| r.start <= atom.at && atom.at < r.end)
                            .map_or(Paint::PLAIN, |p| Paint { cap: false, ..p.1 });
                        atoms.push(AtomBox {
                            kind: atom.kind.clone(),
                            rect: [
                                b.x * scale,
                                -b.y * scale,
                                (b.x + b.width) * scale,
                                -(b.y + b.height) * scale,
                            ],
                            paint,
                        });
                        continue;
                    }
                };
                let font = run.run().font();
                let em = run.run().font_size();
                let data = font.data.as_ref();
                let key = font.data.id();
                let style = run.style();
                let paint = paint_of(style.brush);
                // Наклон, если у шрифта нет наклонного начертания (parley подсказывает угол).
                let skew = run
                    .run()
                    .synthesis()
                    .skew()
                    .map_or(0.0, |deg| deg.to_radians().tan());
                let baseline = -run.baseline() * scale;
                for g in run.positioned_glyphs() {
                    let Some(a) = self.atlas.glyph(data, font.index, key, g.id) else {
                        continue;
                    };
                    // parley: y вниз от верха блока; сцена: y вверх.
                    let [l, t, r, b] = a.plane;
                    glyphs.push(GlyphQuad {
                        rect: [
                            (g.x + l * em) * scale,
                            -(g.y - t * em) * scale,
                            (g.x + r * em) * scale,
                            -(g.y - b * em) * scale,
                        ],
                        uv: a.uv,
                        paint,
                        skew,
                        baseline,
                        em: em * scale,
                        seq: glyphs.len() as u32,
                    });
                }
                // Подчёркивание и зачёркивание (ТК.3): черта по всей длине куска.
                let m = run.run().font_metrics();
                let x0 = run.offset();
                let x1 = x0 + run.advance();
                // Рамка `{cap}` (ТК.5): от верха заглавных до низа хвостов, с полями.
                if paint.cap {
                    let pad = em * CAP_PAD * 0.8;
                    let top = run.baseline() - m.ascent * 0.95;
                    let bottom = run.baseline() + m.descent * 0.9;
                    let rect = [
                        (x0 - pad) * scale,
                        -top * scale,
                        (x1 + pad) * scale,
                        -bottom * scale,
                    ];
                    // Соседний кусок той же рамки (другой шрифт) — та же рамка.
                    match rules.last_mut() {
                        Some(Rule { rect: r, paint: p })
                            if p.cap
                                && (r[2] - rect[0]).abs() < 2.0 * pad * scale
                                && (r[1] - rect[1]).abs() < 1e-3 =>
                        {
                            r[2] = rect[2];
                        }
                        _ => rules.push(Rule { rect, paint }),
                    }
                }
                for (deco, offset, size) in [
                    (&style.underline, m.underline_offset, m.underline_size),
                    (
                        &style.strikethrough,
                        m.strikethrough_offset,
                        m.strikethrough_size,
                    ),
                ] {
                    let Some(d) = deco else {
                        continue;
                    };
                    let top = run.baseline() - d.offset.unwrap_or(offset);
                    let size = d.size.unwrap_or(size).max(LAYOUT_SIZE / 24.0);
                    rules.push(Rule {
                        rect: [x0 * scale, -top * scale, x1 * scale, -(top + size) * scale],
                        paint: paint_of(d.brush),
                    });
                }
            }
        }
        // Фуригана (ТК.9): мелкие буквы по центру над словом, в поднятой части строки.
        // Цвет и печать — как у последней буквы слова: фуригана видна, когда слово
        // допечатано.
        for ruby in &rich.rubies {
            let at = |index: usize, affinity| {
                Cursor::from_byte_index(&layout, index, affinity).geometry(&layout, 0.0)
            };
            let a = at(ruby.base.start, Affinity::Downstream);
            let b = at(ruby.base.end, Affinity::Upstream);
            let x0 = a.x0 as f32 * scale;
            let x1 = if (b.y0 - a.y0).abs() < 1e-3 {
                b.x0 as f32 * scale
            } else {
                x0
            };
            let last = rich.text[..ruby.base.end]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i);
            let paint = paints
                .iter()
                .skip(1)
                .find(|(r, _)| r.start <= last && last < r.end)
                .map_or(Paint::PLAIN, |p| Paint { cap: false, ..p.1 });
            let mut sub = TextBlock::new(
                ruby.text.clone(),
                size_at_end(&rich, block, last) * RUBY_SIZE,
            );
            sub.family = block.family.clone();
            sub.weight = block.weight;
            let small = self.lay_out(&sub);
            let w = small.bounds[2] - small.bounds[0];
            let dx = (x0 + x1) / 2.0 - w / 2.0;
            let dy = -(a.y0 as f32) * scale;
            for g in small.glyphs {
                let [l, t, r, bt] = g.rect;
                glyphs.push(GlyphQuad {
                    rect: [l + dx, t + dy, r + dx, bt + dy],
                    paint,
                    baseline: g.baseline + dy,
                    seq: glyphs.len() as u32,
                    ..g
                });
            }
        }
        let mut carets = Vec::new();
        if block.carets && !block.vertical {
            // Границы букв: курсор не встаёт внутрь буквы из нескольких байт.
            let stops = text
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(text.len()));
            for index in stops {
                let affinity = if index == text.len() {
                    Affinity::Upstream
                } else {
                    Affinity::Downstream
                };
                let at = Cursor::from_byte_index(&layout, index, affinity);
                // Кластер из нескольких букв (ё из двух знаков): курсор только на его начале.
                if at.index() != index && index != text.len() {
                    continue;
                }
                let r = at.geometry(&layout, 0.0);
                carets.push(Caret {
                    index,
                    x: r.x0 as f32 * scale,
                    top: r.y0 as f32 * scale,
                    bottom: r.y1 as f32 * scale,
                });
            }
        }
        // Атлас мог вырасти: блокам нужна новая загрузка, даже если этот пуст.
        self.revision += 1;
        // Слово длиннее ширины блока не переносится: блок шире, чтобы это было видно.
        let mut bounds = [
            0.0,
            -layout.height() * scale,
            width.max(layout.width()) * scale,
            0.0,
        ];
        if block.vertical {
            bounds = vertical(&mut glyphs, &mut rules, &mut atoms, bounds);
        }
        LaidOutText {
            carets,
            glyphs,
            rules,
            atoms,
            bounds,
            lines: layout.len(),
            min_width,
            color: block.color,
        }
    }
}

/// Поворачивает разложенные строки в столбцы (ТК.9): строка идёт сверху вниз, следующая
/// встаёт левее, буквы и вставки не поворачиваются — переезжают их середины. Фуригана
/// над строкой оказывается справа от столбца, как в японских книгах. Буквы, которые
/// выше своего шага (латиница стоит прямо), раздвигаются, чтобы не налезать друг на
/// друга. Возвращает новую рамку блока.
fn vertical(
    glyphs: &mut [GlyphQuad],
    rules: &mut [Rule],
    atoms: &mut [AtomBox],
    bounds: [f32; 4],
) -> [f32; 4] {
    // (x, y) строки — (y + H, −x) столбца: по строке вправо — по столбцу вниз, к
    // следующей строке вниз — к следующему столбцу влево.
    let h = bounds[3] - bounds[1];
    let turn = |x: f32, y: f32| (y + h, -x);
    let move_box = |r: &mut [f32; 4]| {
        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        let (nx, ny) = turn(cx, cy);
        let (dx, dy) = (nx - cx, ny - cy);
        (r[0], r[2], r[1], r[3]) = (r[0] + dx, r[2] + dx, r[1] + dy, r[3] + dy);
        dy
    };
    // Буквы одной строки (одной высоты строки) по порядку: раздвинуть налезающие.
    let mut lines: Vec<(f32, Vec<usize>)> = Vec::new();
    for (i, g) in glyphs.iter().enumerate() {
        match lines
            .iter_mut()
            .find(|(b, _)| (b - g.baseline).abs() < 1e-5)
        {
            Some((_, all)) => all.push(i),
            None => lines.push((g.baseline, vec![i])),
        }
    }
    for g in glyphs.iter_mut() {
        let dy = move_box(&mut g.rect);
        g.baseline += dy;
        g.skew = 0.0;
    }
    let mut length = bounds[2] - bounds[0];
    for (_, all) in &lines {
        let mut push = 0.0;
        let mut floor = f32::MAX;
        for &i in all {
            let g = &mut glyphs[i];
            g.rect[1] -= push;
            g.rect[3] -= push;
            g.baseline -= push;
            let gap = g.em * 0.08;
            if g.rect[1] > floor - gap {
                let d = g.rect[1] - (floor - gap);
                g.rect[1] -= d;
                g.rect[3] -= d;
                g.baseline -= d;
                push += d;
            }
            floor = g.rect[3];
            length = length.max(-g.rect[3]);
        }
    }
    for r in rules.iter_mut() {
        let (a, b) = (turn(r.rect[0], r.rect[1]), turn(r.rect[2], r.rect[3]));
        r.rect = [a.0.min(b.0), a.1.max(b.1), a.0.max(b.0), a.1.min(b.1)];
    }
    for a in atoms.iter_mut() {
        move_box(&mut a.rect);
    }
    [0.0, -length, h, 0.0]
}

/// Размер букв у байта `at`: самый внутренний `{size=…}` вокруг него.
fn size_at_end(rich: &markup::Rich, block: &TextBlock, at: usize) -> f32 {
    let mut size = block.size;
    for s in &rich.spans {
        if let markup::SpanStyle::Size(change) = s.style
            && s.range.start <= at
            && at < s.range.end
        {
            size = change.apply(size);
        }
    }
    size
}

/// Строка `rich` до байта `cut` (без пробелов в конце) и многоточие (ТК.4).
fn truncated(rich: &markup::Rich, cut: usize) -> markup::Rich {
    let head = rich.text[..cut].trim_end();
    let end = head.len();
    markup::Rich {
        text: format!("{head}{ELLIPSIS}"),
        spans: rich
            .spans
            .iter()
            .filter(|s| s.range.start < end)
            .map(|s| markup::Span {
                range: s.range.start..s.range.end.min(end),
                style: s.style.clone(),
            })
            .collect(),
        atoms: rich.atoms.iter().filter(|a| a.at < end).cloned().collect(),
        rubies: rich
            .rubies
            .iter()
            .filter(|r| r.base.end <= end)
            .cloned()
            .collect(),
        alts: rich.alts.iter().filter(|a| a.0 <= end).cloned().collect(),
    }
}

/// Строка в другом регистре (ТК.4); границы кусков сдвигаются вместе с буквами
/// (у «ß» заглавная — две буквы).
fn recase(rich: &markup::Rich, case: Case) -> markup::Rich {
    let mut text = String::with_capacity(rich.text.len());
    let mut moved = vec![0; rich.text.len() + 1];
    for (i, c) in rich.text.char_indices() {
        moved[i..i + c.len_utf8()].fill(text.len());
        match case {
            Case::Upper => text.extend(c.to_uppercase()),
            Case::Lower => text.extend(c.to_lowercase()),
            Case::AsIs => text.push(c),
        }
    }
    moved[rich.text.len()] = text.len();
    markup::Rich {
        spans: rich
            .spans
            .iter()
            .map(|s| markup::Span {
                range: moved[s.range.start]..moved[s.range.end],
                style: s.style.clone(),
            })
            .collect(),
        atoms: rich
            .atoms
            .iter()
            .map(|a| markup::Atom {
                at: moved[a.at],
                kind: a.kind.clone(),
            })
            .collect(),
        rubies: rich
            .rubies
            .iter()
            .map(|r| markup::Ruby {
                base: moved[r.base.start]..moved[r.base.end],
                text: r.text.clone(),
            })
            .collect(),
        alts: rich
            .alts
            .iter()
            .map(|(at, a)| (moved[*at], a.clone()))
            .collect(),
        text,
    }
}

/// Ставит вместо `{key=…}` название клавиши в рамке (ТК.5); пробелы в названии —
/// неразрывные, чтобы рамка не рвалась на две строки.
fn with_keys(mut rich: markup::Rich, keys: &BTreeMap<String, String>) -> markup::Rich {
    while let Some(i) = rich
        .atoms
        .iter()
        .position(|a| matches!(a.kind, markup::AtomKind::Key(_)))
    {
        let atom = rich.atoms.remove(i);
        let markup::AtomKind::Key(action) = atom.kind else {
            unreachable!("нашли Key");
        };
        let label = keys
            .get(&action)
            .or_else(|| keys.get(&action.to_lowercase()))
            .map_or(action.as_str(), String::as_str)
            .replace(' ', "\u{a0}");
        let (at, len) = (atom.at, label.len());
        rich.text.insert_str(at, &label);
        for s in &mut rich.spans {
            if s.range.start > at {
                s.range.start += len;
            }
            if s.range.end > at {
                s.range.end += len;
            }
        }
        for (j, a) in rich.atoms.iter_mut().enumerate() {
            if a.at > at || (a.at == at && j >= i) {
                a.at += len;
            }
        }
        for a in &mut rich.alts {
            if a.0 > at {
                a.0 += len;
            }
        }
        for r in &mut rich.rubies {
            if r.base.start >= at {
                r.base.start += len;
            }
            if r.base.end > at {
                r.base.end += len;
            }
        }
        rich.spans.push(markup::Span {
            range: at..at + len,
            style: markup::SpanStyle::Cap,
        });
    }
    rich
}

/// Куски строки с цветом из разметки: `{color=…}` (внутренний перебивает внешний) и
/// `{alpha=…}` (вложенные перемножаются). Первый — всегда «как у блока», номер куска —
/// кисть parley.
fn paints_of(spans: &[markup::Span], len: usize) -> Vec<(std::ops::Range<usize>, Paint)> {
    use markup::SpanStyle as S;
    let painted: Vec<&markup::Span> = spans
        .iter()
        .filter(|s| {
            matches!(
                s.style,
                S::Color(_) | S::Alpha(_) | S::Cap | S::Fx(_) | S::Link(_)
            )
        })
        .collect();
    let mut out = vec![(0..0, Paint::PLAIN)];
    if painted.is_empty() {
        return out;
    }
    let mut cuts: Vec<usize> = painted
        .iter()
        .flat_map(|s| [s.range.start, s.range.end])
        .chain([0, len])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut paint = Paint::PLAIN;
        // Куски уже по порядку «внешний раньше внутреннего».
        for s in painted
            .iter()
            .filter(|s| s.range.start <= a && b <= s.range.end)
        {
            match s.style {
                S::Color(c) => paint.color = Some(c),
                S::Alpha(k) => paint.alpha *= k,
                S::Cap => paint.cap = true,
                S::Fx(f) => paint.fx = Some(f),
                S::Link(l) => paint.link = Some(l),
                _ => {}
            }
        }
        if paint != Paint::PLAIN && a < b {
            out.push((a..b, paint));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Обводка толщиной `g` делает краем точку в `g` пикселях атласа снаружи буквы;
    /// размытие гасит свет плавно и поровну по обе стороны края.
    #[test]
    fn grown_and_soft_edges_sit_where_asked() {
        let at = |out: f32| {
            let v = 0.5 - out / RANGE;
            [v, v, v, v]
        };
        assert!((cover(at(0.0), 4.0, 0.0, 0.0) - 0.5).abs() < 1e-5);
        assert!((cover(at(3.0), 4.0, 3.0, 0.0) - 0.5).abs() < 1e-5);
        assert_eq!(cover(at(5.0), 4.0, 3.0, 0.0), 0.0);
        assert_eq!(cover(at(1.0), 4.0, 3.0, 0.0), 1.0);
        let soft = |out| cover(at(out), 4.0, 0.0, 4.0);
        assert!((soft(0.0) - 0.5).abs() < 1e-5);
        assert!((soft(2.0) + soft(-2.0) - 1.0).abs() < 1e-5);
        assert!(soft(1.0) > soft(2.0) && soft(2.0) > soft(3.0) && soft(3.0) > 0.0);
    }

    /// Заглушка ничего не выделяет и отличима от настоящей; копия настоящей держит ту
    /// же отметку атласа (видеокарте нечего грузить), пока в неё не добавят букву.
    #[test]
    fn placeholder_and_copy() {
        let p = TextLibrary::placeholder();
        assert!(p.is_placeholder());
        assert!(p.atlas().pixels().is_empty());
        let mut a = TextLibrary::new();
        assert!(!a.is_placeholder());
        a.add(TextBlock::new("аб", 0.1));
        let mut b = a.clone();
        assert_eq!(b.atlas().stamp(), a.atlas().stamp());
        b.add(TextBlock::new("Ж", 0.1));
        assert_ne!(b.atlas().stamp(), a.atlas().stamp());
    }

    /// Буквы, готовые в одной библиотеке, во второй берутся из общего запаса: атлас тот
    /// же до пикселя.
    /// Жирные буквы (СП.2) берутся из Inter SemiBold: шире обычных и другие картинки.
    #[test]
    fn bold_text_takes_the_semibold_face() {
        let mut lib = TextLibrary::new();
        let thin = lib.add(TextBlock::new("Жирный текст", 0.1));
        let bold = lib.add(TextBlock::new("Жирный текст", 0.1).weight(700));
        let (a, b) = (lib.get(thin).unwrap(), lib.get(bold).unwrap());
        assert!(
            b.size().0 > a.size().0 * 1.02,
            "жирный не шире: {:?} / {:?}",
            a.size(),
            b.size()
        );
        assert_ne!(
            a.glyphs[0].uv, b.glyphs[0].uv,
            "буквы из того же начертания"
        );
    }

    #[test]
    fn second_library_reuses_ready_glyphs() {
        let text = "Запас букв: ЁЖЩ qwz 0123";
        let mut a = TextLibrary::new();
        a.add(TextBlock::new(text, 0.1));
        let mut b = TextLibrary::new();
        b.add(TextBlock::new(text, 0.1));
        assert_eq!(a.atlas().pixels(), b.atlas().pixels());
        assert_eq!(
            a.get(TextId(0)).unwrap().glyphs.len(),
            b.get(TextId(0)).unwrap().glyphs.len()
        );
        // Блоки убираются, буквы атласа остаются.
        let n = b.atlas().len();
        b.clear_blocks();
        assert!(b.is_empty());
        assert_eq!(b.atlas().len(), n);
    }

    /// Сборка экрана заново (правка в редакторе) берёт тот же блок готовым, а
    /// изменённый раскладывает по-новому.
    #[test]
    fn cleared_blocks_come_back_ready() {
        let mut lib = TextLibrary::new();
        let a = TextBlock::new("Привет", 0.1);
        let b = TextBlock::new("Пока", 0.1).width(0.5);
        let first = lib.add(a.clone());
        lib.add(b.clone());
        let laid = lib.get(first).unwrap().clone();
        lib.clear_blocks();
        assert!(lib.is_empty());
        let again = lib.add(a.clone());
        assert_eq!(lib.get(again), Some(&laid));
        let wider = lib.add(b.width(2.0));
        assert_eq!(lib.block(wider).unwrap().max_width, Some(2.0));
        // Запас держит только одну прошлую сборку.
        lib.clear_blocks();
        lib.clear_blocks();
        let id = lib.add(a);
        assert_eq!(lib.get(id), Some(&laid));
    }

    /// Фуригана (ТК.9): мелкие буквы над словом по его середине, строка выше, а
    /// печать до конца слова фуригану не показывает.
    #[test]
    fn ruby_sits_small_over_its_word() {
        let mut lib = TextLibrary::new();
        let plain = lib.add(TextBlock::new("Иди домой", 0.1).with_markup());
        let ruby = lib.add(TextBlock::new("Иди {rb}домой{/rb}{rt}ab{/rt}", 0.1).with_markup());
        let (plain, ruby) = (
            lib.get(plain).unwrap().clone(),
            lib.get(ruby).unwrap().clone(),
        );
        assert_eq!(ruby.glyphs.len(), plain.glyphs.len() + 2);
        assert!(ruby.size().1 > plain.size().1 * 1.3, "строка выше");
        let word = &ruby.glyphs[3..8];
        let small = &ruby.glyphs[8..];
        let left = word[0].rect[0];
        let right = word[4].rect[2];
        let mid = (small[0].rect[0] + small[1].rect[2]) / 2.0;
        assert!(
            (mid - (left + right) / 2.0).abs() < 0.02,
            "по середине слова"
        );
        let word_top = word.iter().map(|g| g.rect[1]).fold(f32::MIN, f32::max);
        for g in small {
            assert!(g.rect[3] >= word_top - 1e-4, "над словом");
            assert!(g.em < word[0].em * 0.6, "мельче");
        }
        let half =
            lib.add(TextBlock::new("Иди {rb}до{typed}мой{/rb}{rt}ab{/rt}", 0.1).with_markup());
        let half = lib.get(half).unwrap();
        assert!(half.glyphs[8..].iter().all(|g| g.paint.alpha == 0.0));
    }

    /// Вертикальный текст (ТК.9): первая строка — правый столбец сверху вниз, вторая —
    /// левее; блок высокий и узкий; буквы не налезают друг на друга.
    #[test]
    fn vertical_text_goes_in_columns_right_to_left() {
        let mut lib = TextLibrary::new();
        let id = lib.add(TextBlock::new("АБВ\nГД", 0.1).with_vertical(true));
        let laid = lib.get(id).unwrap();
        let (w, h) = laid.size();
        assert!(h > w, "высокий: {w} × {h}");
        let g = &laid.glyphs;
        let mid = |i: usize| (g[i].rect[0] + g[i].rect[2]) / 2.0;
        // А, Б, В — один столбец, сверху вниз.
        assert!((mid(0) - mid(1)).abs() < 1e-3 && (mid(1) - mid(2)).abs() < 1e-3);
        for i in 0..2 {
            assert!(
                g[i + 1].rect[1] <= g[i].rect[3] + 1e-4,
                "ниже и не налезает"
            );
        }
        // Г, Д — левее.
        assert!(mid(3) < mid(0) - 0.05);
        assert!(
            g.iter()
                .all(|q| q.rect[0] >= -1e-4 && q.rect[2] <= w + 1e-4)
        );
    }

    #[test]
    fn latin_and_cyrillic_have_glyphs() {
        let mut lib = TextLibrary::new();
        let id = lib.add(TextBlock::new("Привет, Hello!", 0.1));
        let laid = lib.get(id).unwrap();
        // Пробел без контура: 13 букв и знаков.
        assert_eq!(laid.glyphs.len(), 13);
        assert_eq!(laid.lines, 1);
        // Буквы идут слева направо и стоят на одной строке.
        for pair in laid.glyphs.windows(2) {
            assert!(pair[0].rect[0] < pair[1].rect[0]);
        }
        let (w, h) = laid.size();
        assert!(w > 0.5 && w < 1.0, "ширина {w}");
        assert!((h - 0.125).abs() < 1e-3, "высота строки {h}");
        // Все буквы внутри атласа.
        let (aw, ah) = lib.atlas().size();
        for g in &laid.glyphs {
            assert!(g.uv[2] <= aw as f32 && g.uv[3] <= ah as f32);
        }
        // Заглавная «П» выше строчной «р»: верх буквы ближе к верху блока.
        assert!(laid.glyphs[0].rect[1] > laid.glyphs[1].rect[1]);
    }

    #[test]
    fn carets_stand_between_letters() {
        let mut lib = TextLibrary::new();
        let id = lib.add(TextBlock::new("Ёж ok", 0.1).with_carets());
        let c = &lib.get(id).unwrap().carets;
        // «Ё» и «ж» по два байта: курсор перед каждой буквой и после последней.
        let at: Vec<usize> = c.iter().map(|c| c.index).collect();
        assert_eq!(at, vec![0, 2, 4, 5, 6, 7]);
        for pair in c.windows(2) {
            assert!(pair[0].x < pair[1].x, "{c:?}");
        }
        assert!(c[0].x.abs() < 1e-3);
        assert!(c[0].bottom > c[0].top && c[0].bottom <= 0.13);
        // Без просьбы мест курсора нет, а пустой текст даёт одно.
        let plain = lib.add(TextBlock::new("ok", 0.1));
        assert!(lib.get(plain).unwrap().carets.is_empty());
        let empty = lib.add(TextBlock::new("", 0.1).with_carets());
        assert_eq!(lib.get(empty).unwrap().carets.len(), 1);
    }

    #[test]
    fn missing_letters_come_from_the_fallback_font() {
        let jp = Arc::new(include_bytes!("../../../ui/fonts/NotoSansJP-ui.ttf").to_vec());
        let mut lib = TextLibrary::new();
        // В Inter японских букв нет: без запасного шрифта оба иероглифа — один и тот же
        // пустой квадрат («нет буквы»).
        let before = lib.add(TextBlock::new("設定 OK", 0.1));
        let g = &lib.get(before).unwrap().glyphs;
        assert_eq!(g[0].uv, g[1].uv);
        let names = lib.add_fallback_font(jp).unwrap();
        assert!(!names.is_empty());
        let after = lib.add(TextBlock::new("設定 OK", 0.1));
        let g = &lib.get(after).unwrap().glyphs;
        // Теперь у иероглифов свои буквы из запасного шрифта, «O» и «K» — из Inter.
        assert_eq!(g.len(), 4, "{names:?}");
        assert_ne!(g[0].uv, g[1].uv);
    }

    #[test]
    fn same_letters_share_atlas_space() {
        let mut lib = TextLibrary::new();
        lib.add(TextBlock::new("ааааа", 0.1));
        assert_eq!(lib.atlas().len(), 1);
        lib.add(TextBlock::new("аб", 0.3));
        assert_eq!(lib.atlas().len(), 2);
    }

    #[test]
    fn wraps_and_aligns() {
        let text = "Съешь же ещё этих мягких французских булок, да выпей чаю.";
        let mut lib = TextLibrary::new();
        let wide = lib.add(TextBlock::new(text, 0.1));
        let left = lib.add(TextBlock::new(text, 0.1).width(1.0));
        let right = lib.add(TextBlock::new(text, 0.1).width(1.0).align(Align::Right));
        let center = lib.add(TextBlock::new(text, 0.1).width(1.0).align(Align::Center));
        let justify = lib.add(TextBlock::new(text, 0.1).width(1.0).align(Align::Justify));
        assert_eq!(lib.get(wide).unwrap().lines, 1);
        let lines = lib.get(left).unwrap().lines;
        assert!(lines >= 3, "строк {lines}");
        for id in [left, right, center, justify] {
            let laid = lib.get(id).unwrap();
            assert_eq!(laid.lines, lines);
            assert_eq!(laid.size().0, 1.0);
            for g in &laid.glyphs {
                // Буквы не вылезают за ширину блока (с запасом поля вокруг буквы).
                assert!(g.rect[0] > -0.02 && g.rect[2] < 1.02, "{:?}", g.rect);
            }
        }
        let first = |id| lib.get(id).unwrap().glyphs[0].rect[0];
        let last_right = |id: TextId| {
            let laid = lib.get(id).unwrap();
            // Правый край первой строки: последняя буква перед переходом вниз.
            let y = laid.glyphs[0].rect[3];
            laid.glyphs
                .iter()
                .filter(|g| (g.rect[3] - y).abs() < 0.03)
                .map(|g| g.rect[2])
                .fold(f32::MIN, f32::max)
        };
        assert!(first(left) < 0.01);
        assert!(first(right) > first(center) && first(center) > first(left));
        // По ширине первая строка от левого края до правого.
        assert!(first(justify) < 0.01);
        assert!(last_right(justify) > 0.97, "{}", last_right(justify));
        assert!(last_right(left) < last_right(justify));
    }

    #[test]
    fn newline_makes_paragraphs_and_set_relays() {
        let mut lib = TextLibrary::new();
        let id = lib.add(TextBlock::new("один\nдва\nтри", 0.1));
        assert_eq!(lib.get(id).unwrap().lines, 3);
        let before = lib.revision();
        lib.set(id, TextBlock::new("один\nдва\nтри", 0.1));
        assert_eq!(
            lib.revision(),
            before,
            "тот же текст не раскладывается заново"
        );
        lib.set(id, TextBlock::new("один", 0.2));
        assert!(lib.revision() > before);
        let laid = lib.get(id).unwrap();
        assert_eq!(laid.lines, 1);
        assert!((laid.size().1 - 0.25).abs() < 1e-3);
    }

    #[test]
    fn atlas_field_is_inside_where_the_letter_is() {
        let mut lib = TextLibrary::new();
        let id = lib.add(TextBlock::new("I", 1.0));
        let g = lib.get(id).unwrap().glyphs[0];
        let (aw, _) = lib.atlas().size();
        let px = |x: f32, y: f32| {
            let at = ((y as u32 * aw + x as u32) * 4) as usize;
            let p = &lib.atlas().pixels()[at..at + 4];
            let mut rgb = [p[0], p[1], p[2]];
            rgb.sort_unstable();
            (rgb[1], p[3])
        };
        // Середина палочки «I» внутри (больше половины), угол картинки снаружи.
        let mid = ((g.uv[0] + g.uv[2]) / 2.0, (g.uv[1] + g.uv[3]) / 2.0);
        let (median, sdf) = px(mid.0, mid.1);
        assert!(median > 140 && sdf > 140, "внутри {median} {sdf}");
        let (median, sdf) = px(g.uv[0] + 0.5, g.uv[1] + 0.5);
        assert!(median < 100 && sdf < 100, "снаружи {median} {sdf}");
    }

    /// Разметка (ТК.3): теги не видны, у кусков свой вид — жирный шире, цвет и
    /// прозрачность у букв, черта под словом, наклон, размер, шрифт по имени файла.
    #[test]
    fn atoms_and_keys_take_room_in_the_line() {
        let mut lib = TextLibrary::new();
        let keys: Arc<BTreeMap<String, String>> = Arc::new(
            [("прыжок".to_owned(), "Пробел".to_owned())]
                .into_iter()
                .collect(),
        );
        let plain = lib.add(TextBlock::new("Жми Пробел и", 32.0));
        let id = lib.add(
            TextBlock::new("Жми {key=прыжок} и {icon=coin}{image=a.png}", 32.0)
                .with_markup()
                .with_keys(keys)
                .with_aspects(Arc::new([("a.png".to_owned(), 2.0)].into_iter().collect())),
        );
        let (p, l) = (lib.get(plain).unwrap(), lib.get(id).unwrap());
        assert_eq!(l.glyphs.len(), p.glyphs.len(), "вместо {{key}} — «Пробел»");
        assert_eq!(l.rules.len(), 1);
        let cap = l.rules[0];
        assert!(cap.paint.cap);
        // Рамка шире букв «Пробел» и выше их.
        let letters: Vec<_> = l.glyphs[3..9].iter().map(|g| g.rect).collect();
        let (left, right) = (letters[0][0], letters[5][2]);
        assert!(cap.rect[0] < left && cap.rect[2] > right, "{cap:?}");
        assert!(cap.rect[1] > letters[0][1] && cap.rect[3] < 0.0);
        assert_eq!(l.atoms.len(), 2);
        let [icon, image] = [&l.atoms[0], &l.atoms[1]];
        assert_eq!(icon.kind, markup::AtomKind::Icon("coin".into()));
        let w = |r: [f32; 4]| r[2] - r[0];
        let h = |r: [f32; 4]| r[1] - r[3];
        assert!(
            (h(icon.rect) - 32.0 * ATOM_HEIGHT).abs() < 0.5,
            "{:?}",
            icon.rect
        );
        assert!((w(icon.rect) - h(icon.rect)).abs() < 0.5);
        assert!(
            (w(image.rect) - 2.0 * h(image.rect)).abs() < 0.5,
            "картинка 2:1"
        );
        assert!(icon.rect[0] > cap.rect[2] && image.rect[0] >= icon.rect[2] - 0.01);
        assert!(l.size().0 > p.size().0 + w(icon.rect) + w(image.rect) - 1.0);
        // Ниже строки: низ вставки под линией букв.
        let base = l.glyphs[0].baseline;
        assert!(icon.rect[3] < base && icon.rect[1] > base);
        // Незнакомое действие — его имя; «не больше строк» не теряет вставок до обрезки.
        let id = lib.add(TextBlock::new("{key=рывок}", 32.0).with_markup());
        assert_eq!(lib.get(id).unwrap().glyphs.len(), "рывок".chars().count());
    }

    /// Печать (ТК.6): с `{typed}` строка раскладывается так же, как целая, — слова не
    /// прыгают на другую строку, — только ненапечатанные буквы прозрачные.
    #[test]
    fn typed_mark_keeps_words_in_place() {
        let mut lib = TextLibrary::new();
        let line = "Съешь же ещё этих мягких {b}французских{/b} булок, да выпей чаю";
        let whole = lib.add(TextBlock::new(line, 24.0).width(300.0).with_markup());
        let cut = line.find("французских").unwrap() + "фр".len();
        let typed = format!("{}{{typed}}{}", &line[..cut], &line[cut..]);
        let half = lib.add(TextBlock::new(typed, 24.0).width(300.0).with_markup());
        let (w, h) = (lib.get(whole).unwrap(), lib.get(half).unwrap());
        assert_eq!(w.lines, h.lines);
        assert_eq!(w.glyphs.len(), h.glyphs.len());
        for (a, b) in w.glyphs.iter().zip(&h.glyphs) {
            assert_eq!(a.rect, b.rect);
        }
        let shown = h.glyphs.iter().filter(|g| g.paint.alpha > 0.0).count();
        let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
        assert_eq!(shown, letters("Съешь же ещё этих мягких фр"));
    }

    #[test]
    fn markup_changes_the_look_of_pieces() {
        let mut lib = TextLibrary::new();
        let mono = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../engine-content/fonts/JetBrainsMono-Regular.ttf"
        ))
        .unwrap();
        let families = lib.add_font(mono).unwrap();
        lib.alias("Mono", &families[0]);
        let plain = lib.add(TextBlock::new("ab ab", 32.0));
        let raw = lib.add(TextBlock::new("{b}ab{/b} ab", 32.0));
        let id = lib.add(TextBlock::new("{b}ab{/b} ab", 32.0).with_markup());
        let (p, r, m) = (
            lib.get(plain).unwrap(),
            lib.get(raw).unwrap(),
            lib.get(id).unwrap(),
        );
        assert_eq!(m.glyphs.len(), p.glyphs.len(), "тегов не видно");
        assert!(r.glyphs.len() > p.glyphs.len(), "без разметки теги — текст");
        assert!(m.size().0 > p.size().0, "жирный кусок шире");
        assert_ne!(m.glyphs[0].uv, p.glyphs[0].uv);
        assert_eq!(m.glyphs[3].uv, p.glyphs[3].uv, "после {{/b}} как было");

        let id = lib.add(
            TextBlock::new("a{color=#FF0000}b{alpha=0.5}c{/alpha}{/color}d", 32.0).with_markup(),
        );
        let g = &lib.get(id).unwrap().glyphs;
        assert_eq!(g[0].paint, Paint::PLAIN);
        let red = g[1].paint.color.unwrap();
        assert!(red.r > 0.9 && red.g < 0.1 && g[1].paint.alpha == 1.0);
        assert_eq!((g[2].paint.color, g[2].paint.alpha), (Some(red), 0.5));
        assert_eq!(g[3].paint, Paint::PLAIN);

        let id = lib.add(TextBlock::new("{u}под{/u} и {s}через{/s}", 32.0).with_markup());
        let l = lib.get(id).unwrap();
        assert_eq!(l.rules.len(), 2);
        let [u, s] = [l.rules[0].rect, l.rules[1].rect];
        assert!(u[1] < s[1], "подчёркивание ниже зачёркивания: {u:?} {s:?}");
        assert!(u[2] > u[0] && u[1] > u[3], "у черты есть длина и толщина");

        let id = lib.add(TextBlock::new("a{i}a{/i}", 32.0).with_markup());
        let g = &lib.get(id).unwrap().glyphs;
        assert_eq!(g[0].skew, 0.0);
        assert!(g[1].skew > 0.1, "у Inter нет наклонного — наклон рисуется");

        let id = lib.add(TextBlock::new("a{size=*2}a{size=+8}a", 32.0).with_markup());
        let g = &lib.get(id).unwrap().glyphs;
        let h = |q: &GlyphQuad| q.rect[1] - q.rect[3];
        assert!((h(&g[1]) / h(&g[0]) - 2.0).abs() < 0.05);
        assert!(
            (h(&g[2]) / h(&g[0]) - 72.0 / 32.0).abs() < 0.05,
            "+8 к удвоенному"
        );

        let id = lib.add(TextBlock::new("iii{font=mono}iii", 32.0).with_markup());
        let g = &lib.get(id).unwrap().glyphs;
        let gap = |a: &GlyphQuad, b: &GlyphQuad| b.rect[0] - a.rect[0];
        assert!(
            gap(&g[4], &g[5]) > gap(&g[0], &g[1]) * 1.5,
            "моноширинный шире"
        );
    }

    /// Вид строк (ТК.4): «не больше N строк» с многоточием, заглавные с разметкой,
    /// отступ абзаца, расстояние между буквами, перенос посреди слова.
    #[test]
    fn line_rules_of_a_block() {
        let mut lib = TextLibrary::new();
        let long = "Очень длинная строка, которая не влезет в две строки узкого блока никак";
        let all = lib.add(TextBlock::new(long, 20.0).width(160.0));
        let two = lib.add(TextBlock::new(long, 20.0).width(160.0).with_max_lines(2));
        let (all, two) = (lib.get(all).unwrap(), lib.get(two).unwrap());
        assert!(all.lines > 2);
        assert_eq!(two.lines, 2);
        assert!(two.glyphs.len() < all.glyphs.len());
        // Последняя буква — многоточие: оно шире точки и стоит в конце второй строки.
        let last = two.glyphs.last().unwrap();
        assert!(
            last.rect[3] < two.glyphs[0].rect[3] - 10.0,
            "многоточие на второй строке"
        );

        let up = lib.add(
            TextBlock::new("{b}ß{/b}a", 20.0)
                .with_markup()
                .with_case(Case::Upper),
        );
        let up = lib.get(up).unwrap();
        assert_eq!(up.glyphs.len(), 3, "ß → SS");

        let plain = lib.add(TextBlock::new("а\nб", 20.0));
        let indented = lib.add(TextBlock::new("а\nб", 20.0).with_indent(30.0));
        let (p, i) = (lib.get(plain).unwrap(), lib.get(indented).unwrap());
        for k in 0..2 {
            let moved = i.glyphs[k].rect[0] - p.glyphs[k].rect[0];
            assert!((moved - 30.0).abs() < 0.5, "абзац {k}: {moved}");
        }

        let tight = lib.add(TextBlock::new("ааа", 20.0));
        let wide = lib.add(TextBlock::new("ааа", 20.0).with_letter_spacing(5.0));
        let (t, w) = (lib.get(tight).unwrap(), lib.get(wide).unwrap());
        assert!(
            (w.size().0 - t.size().0 - 15.0).abs() < 1.0,
            "{:?} {:?}",
            w.size(),
            t.size()
        );

        let word = "Неразрывноедлинноеслово";
        let keep = lib.add(TextBlock::new(word, 20.0).width(80.0));
        let any = lib.add(
            TextBlock::new(word, 20.0)
                .width(80.0)
                .with_break(Break::Anywhere),
        );
        assert_eq!(lib.get(keep).unwrap().lines, 1);
        assert!(lib.get(any).unwrap().lines > 1);
    }

    #[test]
    fn custom_font_is_rejected_when_broken() {
        let mut lib = TextLibrary::new();
        assert!(lib.add_font(b"not a font".to_vec()).is_err());
    }
}
