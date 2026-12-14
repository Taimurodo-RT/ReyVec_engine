//! Слои: группа фигур, которая сначала рисуется отдельно, а потом целиком накладывается
//! на то, что под ней, с общей прозрачностью и режимом смешивания.
//!
//! Зачем: если сделать полупрозрачными по отдельности части персонажа, их перекрытия
//! станут темнее и сквозь тело будет видна рука. Слой с прозрачностью 0.5 делает
//! полупрозрачным персонажа целиком, как в редакторах («непрозрачность группы»).
//!
//! Кадр описывается плоским списком [`SceneItem`]: фигуры и скобки «начало слоя» и
//! «конец слоя». Слои можно вкладывать друг в друга.
//!
//! У слоя может быть маска: фигуры между [`SceneItem::BeginMask`] и
//! [`SceneItem::EndMask`] внутри слоя сами не видны, а решают, где слой виден. Маска
//! по прозрачности (обрезка по силуэту, как clip-path в SVG, или мягкий край градиентом)
//! или по яркости (белое видно, чёрное нет, как `mask` в SVG), можно обратную.

use crate::{Affine, Color, Instance};

/// Как слой накладывается на то, что под ним. Цвет слоя здесь уже умножен на его
/// прозрачность.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    /// Обычное наложение.
    #[default]
    Normal,
    /// Умножение: темнит, белый ничего не меняет (тени, краска поверх).
    Multiply,
    /// Экран: светлит, чёрный ничего не меняет (блики, свечение).
    Screen,
    /// Сложение: ярче экрана, быстро уходит в белый (огонь, искры, свет).
    Add,
}

impl BlendMode {
    /// Название для панели и лога.
    pub fn label(self) -> &'static str {
        match self {
            BlendMode::Normal => "обычное",
            BlendMode::Multiply => "умножение",
            BlendMode::Screen => "экран",
            BlendMode::Add => "сложение",
        }
    }
}

/// Что в маске решает, где слой виден.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaskMode {
    /// По прозрачности фигур маски: где они непрозрачны, слой виден. Обычная обрезка по
    /// силуэту (clip-path) и мягкие края.
    #[default]
    Alpha,
    /// По яркости фигур маски: белое видно, чёрное нет, прозрачное нет (как `mask` в SVG).
    Luminance,
}

impl MaskMode {
    /// Название для документов и лога.
    pub fn label(self) -> &'static str {
        match self {
            MaskMode::Alpha => "по прозрачности",
            MaskMode::Luminance => "по яркости",
        }
    }
}

/// Элемент кадра векторного слоя по порядку рисования.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneItem {
    /// Фигура.
    Shape(Instance),
    /// Готовый блок текста (см. крейт `reyvec-text`).
    Text(TextInstance),
    /// Кусок картинки из пикселей (кадр спрайта, Дм.1в). Сами пиксели лежат в списке
    /// картинок сцены ([`Bitmap`]), здесь только номер, кусок и место.
    Image(ImageInstance),
    /// Начало слоя: всё до парного [`SceneItem::EndLayer`] рисуется в слой.
    /// `casts_shadow`: фигуры слоя отбрасывают тень (этап 4): их силуэт попадает в поле
    /// расстояний света. Силуэт берётся из картинки слоя, поэтому фигуры рисуются один раз;
    /// маска слоя и его прозрачность на силуэт не влияют.
    BeginLayer {
        opacity: f32,
        blend: BlendMode,
        casts_shadow: bool,
    },
    /// Конец слоя. Лишний конец пропускается, незакрытые слои закрываются в конце кадра.
    EndLayer,
    /// Начало маски слоя, в котором она стоит: фигуры до [`SceneItem::EndMask`] рисуются
    /// в маску, а не на экран. `inverted`: слой виден там, где маски нет (дырка).
    /// Маска вне слоя пропускается вместе с её фигурами. У слоя одна маска: если их
    /// несколько, действует последняя.
    BeginMask { mode: MaskMode, inverted: bool },
    /// Конец маски.
    EndMask,
    /// Начало движущихся фигур: всё до парного [`SceneItem::EndDynamic`] двигается или
    /// меняется по ходу игры (герой, лифт, стрелки, обломки). 2D-рисование эти метки
    /// пропускает; объёмный вид (этап 7.18в) не запекает такие фигуры в поле уровня, а
    /// рисует их формами каждый кадр. Метки не скобки слоёв: они могут стоять внутри слоя
    /// и закрываться после его конца.
    BeginDynamic,
    /// Конец движущихся фигур.
    EndDynamic,
    /// Дальность следующих фигур, картинок и текста (Дм.8ж, параллакс): какую долю
    /// движения камеры они повторяют по x и y. `[1, 1]` — обычные предметы уровня,
    /// `[0, 0]` — стоят на экране (небо), `[0.3, 1]` — далёкие горы по горизонтали, больше 1 —
    /// передний план, бегущий быстрее камеры. Действует до следующей метки; кадр
    /// начинается с `[1, 1]`. Сдвиг считается от точки мира в середине экрана: при ней
    /// фигура стоит там, где записана. Объёмный вид и запись SVG метку пропускают.
    Parallax([f32; 2]),
}

/// Номер картинки в списке картинок кадра (у сцены из файла — `Scene::images`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageId(pub u32);

/// Кусок картинки на сцене в этом кадре (Дм.1в): кадр из листа спрайтов.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageInstance {
    pub image: ImageId,
    /// Кусок картинки в долях её размера: левый, верхний, правый, нижний (y вниз, как в
    /// файле PNG). Левый больше правого — кусок отражён.
    pub uv: [f32; 4],
    /// Из квадрата 0..1 (y вверх: (0, 0) — левый нижний угол куска) в координаты сцены.
    pub transform: Affine,
    /// Множитель цвета (прозрачность в `a`).
    pub tint: Color,
    /// Сглаживать при растяжении. Пиксельный рисунок — без сглаживания (чёткие пиксели).
    pub smooth: bool,
}

/// Картинка из пикселей для слоя (Дм.1в): RGBA8 построчно сверху вниз, цвета в sRGB.
/// `key` у каждой загруженной картинки свой: по нему видеокарта узнаёт, что картинка уже
/// загружена.
#[derive(Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub key: u64,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Bitmap {
    /// Картинка с новым ключом. `rgba` — `width × height × 4` байт.
    pub fn new(name: impl Into<String>, width: u32, height: u32, rgba: Vec<u8>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        assert_eq!(
            rgba.len(),
            width as usize * height as usize * 4,
            "размер пикселей"
        );
        Self {
            key: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            name: name.into(),
            width,
            height,
            rgba,
        }
    }
}

/// Номер готового блока текста в библиотеке текста (`reyvec-text`). Здесь только номер:
/// раскладка строк и атлас букв живут в своём крейте, а сцене нужно знать лишь, какой блок
/// где стоит.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextId(pub u32);

/// Блок текста на сцене в этом кадре: как у фигуры, только место и оттенок. Буквы уже
/// разложены по строкам и лежат на видеокарте, процессор каждый кадр пишет одну запись на
/// блок, сколько бы в нём ни было букв.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInstance {
    pub text: TextId,
    /// Из координат блока (левый верхний угол в нуле, y вверх, текст уходит вниз) в
    /// координаты сцены.
    pub transform: Affine,
    /// Множитель цвета текста (прозрачность в `a`).
    pub tint: Color,
}

impl TextInstance {
    /// Блок `text` с левым верхним углом в точке `(x, y)` сцены, без поворота.
    pub fn at(text: TextId, x: f64, y: f64) -> Self {
        Self {
            text,
            transform: Affine::translate((x, y)),
            tint: Color::WHITE,
        }
    }
}

impl From<ImageInstance> for SceneItem {
    fn from(i: ImageInstance) -> Self {
        Self::Image(i)
    }
}

impl From<TextInstance> for SceneItem {
    fn from(t: TextInstance) -> Self {
        Self::Text(t)
    }
}

impl From<Instance> for SceneItem {
    fn from(i: Instance) -> Self {
        Self::Shape(i)
    }
}

impl SceneItem {
    /// Тот же элемент, сдвинутый преобразованием `place` (из его координат сцены в новые):
    /// у фигур и текста оно ставится перед их собственным, скобки слоёв не меняются.
    #[must_use]
    pub fn placed(self, place: Affine) -> Self {
        match self {
            Self::Shape(mut i) => {
                i.transform = place * i.transform;
                Self::Shape(i)
            }
            Self::Text(mut t) => {
                t.transform = place * t.transform;
                Self::Text(t)
            }
            other => other,
        }
    }

    /// Сдвигает номер фигуры на `first` (список кадра собран для пачки фигур, а пачку
    /// положили в набор начиная с номера `first`, см. `ShapeLibrary::append`).
    pub fn offset_shapes(&mut self, first: u32) {
        if let Self::Shape(i) = self {
            i.shape = i.shape.offset(first);
        }
    }

    /// Начало слоя с прозрачностью `opacity` и обычным наложением.
    pub fn layer(opacity: f32) -> Self {
        Self::BeginLayer {
            opacity,
            blend: BlendMode::Normal,
            casts_shadow: false,
        }
    }

    /// Начало слоя, фигуры которого отбрасывают тень (непрозрачный, обычное наложение).
    pub fn shadow_caster() -> Self {
        Self::BeginLayer {
            opacity: 1.0,
            blend: BlendMode::Normal,
            casts_shadow: true,
        }
    }

    /// Начало маски по прозрачности: обрезка слоя по силуэту фигур маски.
    pub fn clip() -> Self {
        Self::BeginMask {
            mode: MaskMode::Alpha,
            inverted: false,
        }
    }

    /// Начало маски с режимом `mode`.
    pub fn mask(mode: MaskMode, inverted: bool) -> Self {
        Self::BeginMask { mode, inverted }
    }

    /// Начало слоя с режимом смешивания `blend`.
    pub fn blend(blend: BlendMode, opacity: f32) -> Self {
        Self::BeginLayer {
            opacity,
            blend,
            casts_shadow: false,
        }
    }
}
