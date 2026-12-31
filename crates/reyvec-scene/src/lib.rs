//! Сцена из файла (этап 5, задача 5.1).
//!
//! Сцена описывается текстовым файлом в формате RON (похож на запись данных в Rust, но
//! без кода): векторные фигуры в слоях (слой может отбрасывать тень), источники света и
//! объекты из SDF (капли, слизь, светящиеся трубки). Файл правится в любом блокноте, а
//! [`SceneWatcher`] замечает сохранение, и песочница сразу показывает новую сцену.
//!
//! Устройство:
//!
//! - [`SceneFile::parse`] читает текст и проверяет его: формат и версия файла, числа в
//!   допустимых пределах, не больше источников и объектов, чем берёт видеокарта. Ошибка
//!   приходит со строкой и столбцом и по-русски ([`SceneError`]).
//! - [`SceneFile::build`] превращает описание в то, что рисует движок: список
//!   [`SceneItem`] для векторного слоя и короткие списки источников и объектов.
//!   Фигуры нарезаются на треугольники один раз: [`ShapeCache`] помнит каждую форму
//!   (без места, поворота и цвета), поэтому сдвиг или перекраска фигуры при правке файла
//!   новых фигур не создаёт.
//!
//! Координаты как у камеры 2D: y вверх, кадр по высоте от −1 до 1, углы в градусах
//! против часовой стрелки. Цвета — строки `"#rrggbb"` или `"#rrggbbaa"` (sRGB, как в
//! редакторах); яркость источников и светящихся объектов задаёт `power`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use reyvec_vector::kurbo::{self, Shape as _};
use reyvec_vector::{
    Affine, BezPath, Color, LineCap, LineJoin, Shape, ShapeBatch, ShapeId, ShapeLibrary, ShapeSink,
    Stroke, Tessellator,
};
use serde::Deserialize;

/// Пример сцены «первая комната» (`scenes/first-room.rscene`): его показывает песочница,
/// если своего файла нет рядом.
pub const EXAMPLE: &str = include_str!("../../../scenes/first-room.rscene");

/// Папка примера в исходниках: от неё считаются пути к рисункам примера (5.5), когда
/// пример берётся встроенным, а не из файла.
pub const EXAMPLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes");

/// Отметка формата в начале файла.
pub const FORMAT: &str = "reyvec-scene";
/// Версия формата, которую понимает этот движок.
pub const VERSION: u32 = 1;
/// Сколько источников света, объектов и их частей берёт видеокарта за кадр (договор
/// `reyvec-frame`).
pub use reyvec_frame::{MAX_LIGHTS, MAX_OBJECTS, MAX_PARTS};
/// Сколько источников и объектов можно задать во всей сцене: в кадр идут только те, что
/// на экране (5.5в), не больше [`MAX_LIGHTS`] и [`MAX_OBJECTS`]. Предел всей сцены — от
/// опечаток (времени процессора на тысячу источников уходит немного).
pub const MAX_SCENE_LIGHTS: usize = 1024;
pub const MAX_SCENE_OBJECTS: usize = 1024;
/// Самая большая координата и размер: сцена 2D в единицах камеры (кадр — 2 единицы по
/// высоте), дальше почти наверняка опечатка.
const MAX_COORD: f64 = 1000.0;

/// Ошибка в файле сцены: где (строка и столбец, если известны) и что не так.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}{message}", place(*.line, *.col))]
pub struct SceneError {
    pub line: Option<usize>,
    pub col: Option<usize>,
    pub message: String,
}

fn place(line: Option<usize>, col: Option<usize>) -> String {
    match (line, col) {
        (Some(l), Some(c)) => format!("строка {l}, столбец {c}: "),
        (Some(l), None) => format!("строка {l}: "),
        _ => String::new(),
    }
}

impl SceneError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            line: None,
            col: None,
            message: message.into(),
        }
    }
}

/// Акустика из `scene.acoustics(заготовка, {echo, room, time, muffle})` (Зф.1): `None`
/// — без заготовки и чисел, то есть «как в файле уровня».
pub(crate) fn script_acoustics(
    like: Option<String>,
    [echo, room, time, muffle]: [Option<f64>; 4],
) -> Result<Option<reyvec_frame::Acoustics>, String> {
    if like.is_none() && [echo, room, time, muffle].iter().all(Option::is_none) {
        return Ok(None);
    }
    let f = |v: Option<f64>| v.map(|v| v as f32);
    reyvec_frame::AcousticsDesc::Custom(reyvec_frame::AcousticsFields {
        like,
        echo: f(echo),
        room: f(room),
        time: f(time),
        muffle: f(muffle),
    })
    .resolve()
    .map(Some)
}

/// Цвет sRGB из строки `"#rgb"`, `"#rrggbb"` или `"#rrggbbaa"`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hex(pub Color);

impl Hex {
    /// Разбирает строку цвета.
    pub fn parse(s: &str) -> Result<Self, String> {
        let bad = || {
            format!(
                "цвет «{s}»: нужна строка вида \"#rrggbb\" или \"#rrggbbaa\" (например \"#ffcc88\")"
            )
        };
        let digits = s.strip_prefix('#').ok_or_else(bad)?;
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).map_err(|_| bad());
        let (r, g, b, a) = match digits.len() {
            3 => {
                let n = |i: usize| {
                    u8::from_str_radix(&digits[i..=i], 16)
                        .map(|v| v * 17)
                        .map_err(|_| bad())
                };
                (n(0)?, n(1)?, n(2)?, 255)
            }
            6 => (byte(0)?, byte(2)?, byte(4)?, 255),
            8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
            _ => return Err(bad()),
        };
        Ok(Self(
            Color::from_srgb8(r, g, b).with_alpha(f32::from(a) / 255.0),
        ))
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Hex::parse(&s).map_err(serde::de::Error::custom)
    }
}

pub use reyvec_frame::Background;

/// Файл сцены целиком.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneFile {
    /// Должно быть [`FORMAT`].
    pub format: String,
    /// Версия формата (сейчас [`VERSION`]).
    pub version: u32,
    #[serde(default)]
    pub background: Background,
    /// Общий тусклый свет, который есть везде, даже в тени.
    #[serde(default = "default_ambient")]
    pub ambient: Hex,
    /// Предметы сцены (5.2): у каждого место, глубина, поворот, размер, свои фигуры,
    /// источники и SDF-объекты, а также вложенные предметы, которые двигаются вместе с ним.
    #[serde(default)]
    pub nodes: Vec<NodeDesc>,
    /// Слои векторных фигур снизу вверх (способ 5.1; слой — это предмет без места).
    #[serde(default)]
    pub layers: Vec<LayerDesc>,
    /// Название уровня для игрока (Дм.5): его показывает экран «Уровень пройден»
    /// (`game.level.name`). Без поля — имя файла.
    #[serde(default)]
    pub title: Option<String>,
    /// Место уровня на карте мира (Жн.8): `map: (at: (0, 0), size: (2, 1))` — в клетках
    /// карты, y вверх. Уровни с `map` — комнаты карты, выходы между ними — связи.
    #[serde(default)]
    pub map: Option<MapDesc>,
    /// Где ходить герою по щелчку и тем, кто ходит сам (Жн.12): многоугольник `area`
    /// (точки по кругу) без дыр `holes`. Путь идёт по углам на `margin` от краёв.
    /// `near` и `far` — `(y, размер)`: ближе к низу кадра герой крупнее (Жн.14).
    #[serde(default)]
    pub walk: Option<WalkDesc>,
    /// Камера (Жн.15): `camera: (lead: (0.35, 0), zones: [(area: (0, -1, 6, 1.5),
    /// mode: Frame)])`. Без поля — камера идёт за героем, как раньше.
    #[serde(default)]
    pub camera: Option<CameraDesc>,
    /// Автопрохождение (Жн.20): уровень играет сам бот с этим зерном
    /// ([`bots`]), нажатия игрока не нужны. `autoplay: 3`.
    #[serde(default)]
    pub autoplay: Option<u64>,
    /// Уровень-задачка (Жн.11): счёт ходов, отмена хода, звёзды за `par` ходов.
    #[serde(default)]
    pub puzzle: Option<PuzzleDesc>,
    /// Музыка уровня (Зв.3): файл WAV или OGG, путь от папки сцены
    /// (`music: "sounds/yard.ogg"`). Играет по кругу; при переходе на уровень с другой
    /// музыкой одна плавно сменяет другую. Без поля — встроенная музыка.
    #[serde(default)]
    pub music: Option<String>,
    /// Акустика уровня (Зф.1): эхо и глухота звуков игры — имя заготовки
    /// (`acoustics: "cave"`: open, room, hall, cave, underwater) или числа
    /// (`acoustics: (like: "hall", echo: 0.5)`). Без поля — открытое место.
    #[serde(default)]
    pub acoustics: Option<reyvec_frame::AcousticsDesc>,
    /// Слои столкновений (9.6а): кто с кем не сталкивается.
    #[serde(default)]
    pub collision: Vec<CollisionLayer>,
    #[serde(default)]
    pub lights: Vec<LightDesc>,
    /// Объекты из SDF: рисуются под векторными фигурами.
    #[serde(default)]
    pub objects: Vec<ObjectDesc>,
    /// Эффекты из библиотеки (Эф.3б), которые стоят сами по себе. Эффект, который едет
    /// за предметом, пишется в его `effects`.
    #[serde(default)]
    pub effects: Vec<EffectDesc>,
    /// Свои действия игры (9.13в): имя и клавиши по умолчанию. Скрипты читают их
    /// `input.held("имя")` и `input.pressed("имя")`, игрок перенастраивает в файле
    /// настроек управления.
    #[serde(default)]
    pub actions: Vec<GameActionDesc>,
    /// Вода (10.5): водоёмы, каждый своим способом.
    #[serde(default)]
    pub water: Vec<WaterEntry>,
    /// Земля (10.6): сетки вещества с гладким краем.
    #[serde(default)]
    pub earth: Vec<EarthEntry>,
    /// Папка файла сцены: от неё считаются пути к рисункам (5.5). В файле не пишется.
    #[serde(skip)]
    pub dir: Option<PathBuf>,
}

/// Эффект из библиотеки шейдерных эффектов (Эф.3б) в сцене 2D:
/// `(fx: "engine:/fx/ogon.slang", at: (0, 0.2), size: (0.3, 0.45), args: {"height": 1.1})`.
/// Рисуется поверх фигур сцены, прозрачно, и свет сцены его не затемняет.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectDesc {
    /// Файл эффекта: `engine:/fx/ogon.slang` — с полки движка, иначе от папки сцены.
    pub fx: String,
    /// Середина прямоугольника — от места предмета (у эффекта сцены — от начала).
    #[serde(default)]
    pub at: P,
    /// Ширина и высота, единицы сцены.
    #[serde(default = "effect_size")]
    pub size: P,
    /// Поворот, градусы (больше 0 — против часовой).
    #[serde(default)]
    pub angle: f64,
    /// Настройки эффекта по именам из шапки файла: `{"height": 1.2, "tint": "#FF8000"}`.
    /// Вариант выбора — словом: `{"form": "Струйка"}`.
    #[serde(default)]
    pub args: BTreeMap<String, reyvec_frame::EffectArg>,
    /// Во сколько раз ярче.
    #[serde(default = "one")]
    pub glow: f32,
    /// Края гаснут на эту долю ширины и высоты (0 — не гаснут, 0,3 — почти круг).
    #[serde(default)]
    pub fade: f32,
}

fn effect_size() -> P {
    (0.4, 0.4)
}

/// Водоём в файле сцены (10.5): `(name: "пруд", color: "#3a78c8b0", method: Still(...))`.
/// Способы и их поля — [`reyvec_water::WaterDesc`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterEntry {
    #[serde(default)]
    pub name: String,
    /// Цвет воды (с прозрачностью).
    #[serde(default = "default_water_color")]
    pub color: Hex,
    /// Глубина рисования, как у предметов: больше — ближе к зрителю. По умолчанию 1 —
    /// перед героем, поэтому он виден сквозь воду.
    #[serde(default = "default_water_depth")]
    pub depth: f64,
    pub method: reyvec_water::WaterDesc,
}

/// Земля в файле сцены (10.6): `(name: "холм", shape: Noise(at: ..., cell: 0.02, size:
/// (400, 120), seed: 7))`. Способы задать сетку и их поля — [`reyvec_terrain::EarthDesc`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarthEntry {
    #[serde(default)]
    pub name: String,
    /// Глубина рисования, как у предметов. По умолчанию −0,1: за героем.
    #[serde(default = "default_earth_depth")]
    pub depth: f64,
    /// Отбрасывает тень от источников света.
    #[serde(default = "yes")]
    pub shadow: bool,
    /// Цвета веществ и кромки.
    #[serde(default = "default_earth_color")]
    pub earth: Hex,
    #[serde(default = "default_stone_color")]
    pub stone: Hex,
    #[serde(default = "default_sand_color")]
    pub sand: Hex,
    #[serde(default = "default_edge_color")]
    pub edge: Hex,
    /// Толщина кромки, единицы сцены; 0 — без кромки.
    #[serde(default = "default_edge_width")]
    pub edge_width: f64,
    pub shape: reyvec_terrain::EarthDesc,
}

fn default_earth_depth() -> f64 {
    -0.1
}
fn default_earth_color() -> Hex {
    Hex(Color::from_srgb8(122, 84, 52))
}
fn default_stone_color() -> Hex {
    Hex(Color::from_srgb8(104, 106, 112))
}
fn default_sand_color() -> Hex {
    Hex(Color::from_srgb8(214, 184, 120))
}
fn default_edge_color() -> Hex {
    Hex(Color::from_srgb8(70, 128, 58))
}
fn default_edge_width() -> f64 {
    0.012
}

fn default_water_color() -> Hex {
    Hex(Color::from_srgb8(58, 120, 200).with_alpha(0.6))
}

fn default_water_depth() -> f64 {
    1.0
}

pub use reyvec_frame::{
    ACOUSTICS_PRESETS, Acoustics, AcousticsDesc, AcousticsFields, EarthInfo, WaterInfo,
};

fn default_ambient() -> Hex {
    // Как у сцен этапа 4 (линейный 0,06 / 0,065 / 0,08).
    Hex(Color::linear(0.06, 0.065, 0.08, 1.0))
}

fn one() -> f32 {
    1.0
}

fn one_f64() -> f64 {
    1.0
}

/// Слой фигур.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerDesc {
    /// Имя для сообщений об ошибках.
    #[serde(default)]
    pub name: String,
    /// Фигуры слоя отбрасывают тень от источников света.
    #[serde(default)]
    pub shadow: bool,
    /// Общая прозрачность слоя (1 — непрозрачный).
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default)]
    pub shapes: Vec<ShapeDesc>,
}

type P = (f64, f64);

/// Предмет сцены. Место `at`, поворот `angle` и размер `scale` действуют на всё, что в
/// нём: фигуры, источники, SDF-объекты и вложенные предметы (`children`). Глубина
/// `depth` складывается с глубиной родителя: что глубже (больше), то рисуется поверх.
/// `shadow` — фигуры отбрасывают тень; если не задано, берётся у родителя.
/// `opacity` — общая прозрачность, умножается на прозрачность родителя.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDesc {
    /// Постоянный номер предмета (Сб.1): по нему сохранение узнаёт предмет, даже если его
    /// переименовали или переставили в файле. Пишет редактор, один раз; номера в файле не
    /// повторяются. Без номера предмет узнаётся по пути имён (`комната/ящик`).
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub at: P,
    #[serde(default)]
    pub depth: f64,
    #[serde(default)]
    pub angle: f64,
    #[serde(default = "one_f64")]
    pub scale: f64,
    #[serde(default)]
    pub shadow: Option<bool>,
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default)]
    pub shapes: Vec<ShapeDesc>,
    #[serde(default)]
    pub lights: Vec<LightDesc>,
    #[serde(default)]
    pub objects: Vec<ObjectDesc>,
    /// Эффекты из библиотеки (Эф.3б): огонь, дым, портал. Едут вместе с предметом и
    /// прячутся вместе с ним.
    #[serde(default)]
    pub effects: Vec<EffectDesc>,
    #[serde(default)]
    pub children: Vec<NodeDesc>,
    /// Движение (5.3): вращение, градусов в секунду (больше 0 — против часовой).
    #[serde(default)]
    pub spin: f64,
    /// Качание вокруг своего места, как у маятника.
    #[serde(default)]
    pub swing: Option<Swing>,
    /// Покачивание туда-обратно на `by` от своего места.
    #[serde(default)]
    pub bob: Option<Bob>,
    /// Рисунки SVG из файлов (5.5).
    #[serde(default)]
    pub pictures: Vec<PictureDesc>,
    /// Перетекающие фигуры из файлов Motif (5.5).
    #[serde(default)]
    pub morphs: Vec<MorphDesc>,
    /// Невидимые твёрдые прямоугольники (6.1): пол, стены, края уровня.
    #[serde(default)]
    pub solids: Vec<SolidDesc>,
    /// Уровень из тайлов (6.4): клетки буквами, левый верхний угол сетки — место
    /// предмета.
    #[serde(default)]
    pub tiles: Option<TilesDesc>,
    /// Этот предмет — персонаж игрока (6.1): его двигает управление, `at` — середина
    /// прямоугольника столкновений. Только у предмета верхнего уровня, один на сцену.
    #[serde(default)]
    pub player: Option<PlayerDesc>,
    /// Фигуры, видные только в фазе удара героя (6.5): взмах. Только у предмета с
    /// `player`, в его координатах (смотрит влево — отражаются вместе с ним).
    #[serde(default)]
    pub strike: Vec<ShapeDesc>,
    /// Этот предмет — манекен (6.5): его можно бить, от удара его отбрасывает. `at` —
    /// середина его прямоугольника столкновений. Только у предмета верхнего уровня.
    #[serde(default)]
    pub dummy: Option<DummyDesc>,
    /// Этот предмет — кость героя (6.8): «тело», «голова», «рука», «рука_сзади», «нога»,
    /// «нога_сзади», «плащ». Только внутри предмета с `player`. `at` — точка крепления
    /// (плечо, бедро, шея): вокруг неё кость поворачивается, фигуры кости рисуются от неё.
    #[serde(default)]
    pub bone: Option<String>,
    /// Скрипт поведения на Luau (6.9): путь к файлу `.luau` от папки сцены. У манекена
    /// скрипт решает, куда идти и когда прыгать (враг); у других предметов — где
    /// предмет и виден ли он (монета). Только у предмета верхнего уровня.
    /// Старая запись одного поведения; новая — `behaviours` (ЛА.2), читается как список из
    /// одного.
    #[serde(default)]
    pub script: Option<String>,
    /// Поведения (ЛА.2): несколько скриптов с параметрами, по порядку списка.
    /// `behaviours: [(file: "scripts/trap.luau", params: {"delay": 0.5})]`.
    #[serde(default)]
    pub behaviours: Vec<reyvec_frame::Behaviour>,
    /// Размер прямоугольника касания героя для предмета со скриптом (`me.touching`),
    /// середина — место предмета. У манекена — его прямоугольник.
    #[serde(default)]
    pub touch: Option<P>,
    /// Физическое тело (6.10): предмет падает, катится, его толкает герой и отбрасывает
    /// удар. Только у предмета верхнего уровня, не у героя и не у манекена.
    #[serde(default)]
    pub body: Option<BodyDesc>,
    /// Сочленения (6.13): шарниры, сварка, ползуны, верёвки, пружины. Только у предмета
    /// с `body`.
    #[serde(default)]
    pub joints: Vec<JointSpec>,
    /// Мягкое тело (6.13): верёвка, желе, сетка. Предмет — только место, где оно
    /// появляется, и его вид.
    #[serde(default)]
    pub soft: Option<SoftSpec>,
    /// Повтор (6.13): предмет становится рядом копий (пирамида, мост из досок).
    #[serde(default)]
    pub repeat: Option<RepeatDesc>,
    /// Выброс тел (6.13): предмет с `body` — образец, такие тела вылетают из его места.
    #[serde(default)]
    pub spawn: Option<SpawnDesc>,
    /// Слой столкновений (9.6а): имя из `collision` файла или встроенное («уровень»,
    /// «герой», «враг», «тело»). Без него — по тому, что это за предмет.
    #[serde(default)]
    pub layer: Option<String>,
    /// Зона (9.6б): невидимый прямоугольник вокруг места предмета — датчик «вошёл /
    /// вышел» и поле сил (ветер, другая тяжесть, магнит).
    #[serde(default)]
    pub zone: Option<ZoneDesc>,
    /// Свойства (9.8): имя → да/нет, число или текст (цвет — текстом `"#rrggbb"`).
    /// Встроенные: `damage` (касание ранит героя на столько), `burns` (горит: ранит на
    /// 1 и мерцает), `grab: false` (руками не взять), `glow` (SDF-объекты предмета
    /// светятся). Остальные — свои: их читают скрипты (`me.props`).
    #[serde(default)]
    pub props: BTreeMap<String, Prop>,
    /// Метки (9.8): слова, по которым предмет узнают скрипты и сигналы (`me.tags`).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Кнопка (9.9): плита, которая нажата, пока на ней герой или тело, или
    /// переключатель, который щёлкает от удара.
    #[serde(default)]
    pub button: Option<ButtonDesc>,
    /// Дверь (9.9): открытая сдвигается на `by` за `time` секунд, закрытая — обратно.
    #[serde(default)]
    pub door: Option<DoorDesc>,
    /// Таймер (9.9): сигнал `Timer` каждые `every` секунд.
    #[serde(default)]
    pub timer: Option<TimerDesc>,
    /// Провода (9.9): на какой сигнал этого предмета что сделать с другим предметом —
    /// `(on: Pressed, to: "дверь", do: Open)`. Без скрипта.
    #[serde(default)]
    pub wires: Vec<WireDesc>,
    /// Платформа по пути (9.11): едет по точкам `points` (сдвиги от своего места) со
    /// скоростью `speed`, на каждой стоит `wait` секунд. Провода `Start` и `Stop`.
    #[serde(default)]
    pub path: Option<PathDesc>,
    /// Контрольная точка (9.11): герой коснулся прямоугольника `size` — после гибели
    /// появляется здесь (на нижнем краю прямоугольника). Сигнал `Reached`.
    #[serde(default)]
    pub checkpoint: Option<CheckpointDesc>,
    /// Ключ (Дм.4): герой подбирает касанием (предмет прячется), запертая дверь
    /// (`door` с `needs_key: true`) открывается, когда герой с ключом её коснётся.
    #[serde(default)]
    pub key: bool,
    /// Монета (Дм.8б): герой подбирает касанием — предмет прячется, монета в счёт
    /// (событие `Pickup`). Спрятанная монета в сохранении: после гибели и «Продолжить»
    /// подобранные до флажка не возвращаются.
    #[serde(default)]
    pub coin: bool,
    /// Сердце (Дм.8у): герой касается — здоровье прибавляется на `heal` (не выше
    /// полного), предмет прячется. С полным здоровьем сердце остаётся лежать. 0 — не
    /// сердце.
    #[serde(default)]
    pub heal: u32,
    /// Находка (Жн.3): герой касается — предмет прячется, а в памяти игры появляется
    /// запись с этим именем (да). `remember: "ability.dash"` открывает рывок,
    /// `"found.map"` — просто отметка для скриптов и условий.
    #[serde(default)]
    pub remember: Option<String>,
    /// Предмет из таблицы «Данных» `predmety` (Жн.2): герой касается — предмет прячется,
    /// у игрока его на один больше (`item.<имя>` в памяти игры); если у строки есть
    /// `umenie`, открывается и умение.
    #[serde(default)]
    pub item: Option<String>,
    /// Преграда (Жн.4): предмет стоит (виден и твёрд), пока условие не выполнено, потом
    /// пропадает и больше не встаёт. Условие — как в сюжете: `"has(\"klyuch\")"`,
    /// `"can(\"dash\")"`, `"flag(\"rychag\") and kuznec.znakom"`.
    #[serde(default)]
    pub barrier: Option<String>,
    /// Место (Жн.5): герой подходит — видна подсказка «E — открыть сундук», нажал —
    /// действие: сигнал `Used` проводам и сюжету, текст «смотреть», а предмет `item`
    /// берётся только так, не касанием.
    #[serde(default)]
    pub spot: Option<SpotDesc>,
    /// Ящик по клеткам (Жн.7): герой упирается в твёрдое предмета и идёт дальше — ящик
    /// сдвигается на одну клетку, если она свободна; под ним пусто — падает по клеткам.
    /// Решение задачки повторяется шаг в шаг. Нужно твёрдое (`solids`).
    #[serde(default)]
    pub block: Option<BlockDesc>,
    /// Станция (Жн.9): «Место» «отдохнуть»: герой здоров, появляется здесь, игра
    /// сохраняется, станция открыта для быстрого перехода с карты мира.
    #[serde(default)]
    pub station: Option<StationDesc>,
    /// Батут (Дм.8ц): герой, вставший на твёрдое предмета сверху, взлетает на столько
    /// единиц (0,3–5), нажат прыжок или нет.
    #[serde(default)]
    pub spring: Option<f64>,
    /// Дальность (Дм.8ж, параллакс): какую долю движения камеры повторяет предмет с детьми,
    /// по x и y. `(1, 1)` — как все (нет поля — так же), `(0, 0)` — стоит на экране,
    /// `(0.3, 0.9)` — далёкие горы. Только для декораций: твёрдого, героя и врагов у
    /// такого предмета быть не может — касания считаются по месту в мире, а нарисован он
    /// в другом месте.
    #[serde(default)]
    pub parallax: Option<P>,
    /// Падающая платформа (Дм.4): герой встал на её твёрдое — через `after` секунд она
    /// дрожит и падает, через `back` секунд после падения появляется снова на месте.
    #[serde(default)]
    pub crumble: Option<CrumbleDesc>,
    /// Выход на другой уровень (Пр.2): герой коснулся прямоугольника `size` — игра
    /// открывает уровень `to` (путь от папки проекта), герой появляется у предмета
    /// `point` того уровня.
    #[serde(default)]
    pub exit: Option<ExitDesc>,
    /// Звук предмета (Зв.4): файл WAV или OGG (путь от папки сцены) и сила. Его играет
    /// провод `Play` — из места предмета: дальше от героя — тише.
    #[serde(default)]
    pub sound: Option<SoundDesc>,
    /// Точка появления (9.11): герой начинает сцену здесь, стоя ногами на месте
    /// предмета. Одна на сцену, только у предмета верхнего уровня.
    #[serde(default)]
    pub start: bool,
    /// Счётчик-замок (9.11): провода `Count` и `Uncount` прибавляют и отнимают по
    /// одному, набралось `need` — сигнал `Unlocked`, стало меньше — `Locked`.
    #[serde(default)]
    pub counter: Option<CounterDesc>,
    /// Готовая деталь (9.11б): путь к файлу предмета от папки сцены
    /// (`"parts/door.rpart"`). Поля этого предмета, отличные от значений по умолчанию,
    /// заменяют поля детали; `props`, `tags` и `children` дописываются.
    #[serde(default)]
    pub part: Option<String>,
    /// Связи с сюжетом (9.14): по условию сюжета открыть, показать, спрятать этот
    /// предмет — `[(when: "quest.dver.state == 'done'", do: Show)]`.
    #[serde(default)]
    pub story: Vec<StoryLinkDesc>,
    /// Разговор (Л.4): имя диалога сюжета (`"kuznec.privet"`). Герой касается предмета и
    /// нажимает «Взять» (E) — начинается этот диалог; провод `Talk` начинает его сам
    /// («вошёл в комнату — NPC заговорил»).
    #[serde(default)]
    pub talk: Option<String>,
    /// Подсказка (Дм.8с): текст, который игра показывает, пока управляемый герой в
    /// прямоугольнике касания предмета (`touch`, без него — по фигурам). Имя действия в
    /// фигурных скобках (`{прыжок}`, `{удар}`) окно заменяет нынешней клавишей.
    #[serde(default)]
    pub hint: Option<String>,
    /// Живой разговор (Рч.2): ключ жителя в содержимом диалоговой системы
    /// (`"demo.guard"`). Герой касается предмета и нажимает E — персонаж отвечает из своих
    /// знаний: темы-кнопки и строка ввода. Содержимое — папка `dialog/` проекта или полка
    /// движка `engine:/dialog/ru`. Вместе с `talk`: сначала звучит авторский диалог, а когда
    /// его уже слышали — живой разговор (решение 0027, два пути диалогов).
    #[serde(default)]
    pub speak: Option<String>,
    /// Насос (10.12): переносит воду из точки `from` в точку `to` (сдвиги от места
    /// предмета), `rate` м² в секунду. Без `from` — источник (вода берётся ниоткуда),
    /// без `to` — сток (вода уходит). Провода `Start` и `Stop`.
    #[serde(default)]
    pub pump: Option<PumpDesc>,
    /// Датчик уровня воды (10.12): прямоугольник `size`, залит водой на долю `full` и
    /// больше — сигнал `Flooded`, стало меньше — `Drained`.
    #[serde(default)]
    pub sensor: Option<SensorDesc>,
    /// Датчик света (Жн.18): в точке `at` (сдвиг от места предмета) света ламп `level`
    /// и больше — сигнал `Lit`, стало меньше — `Dark`. Свет считается процессором по
    /// тому же правилу, что тени в кадре: лампа гаснет к краю `reach`, фигуры с
    /// `shadow: true` загораживают её.
    #[serde(default)]
    pub light_sensor: Option<LightSensorDesc>,
    /// Луч (Жн.19): светит из места предмета вдоль его оси x (поворачивается вместе с
    /// ним) на `reach`, рисуется светом. Стена или фигура с тенью его останавливает,
    /// зеркало отражает, линза поворачивает. Датчик света видит луч, как лампу.
    #[serde(default)]
    pub beam: Option<BeamDesc>,
    /// Зеркало (Жн.19): отрезок длиной `size` вдоль оси x предмета, отражает луч с обеих
    /// сторон. Повернуть — «Место» с `turn` на этом же предмете.
    #[serde(default)]
    pub mirror: Option<MirrorDesc>,
    /// Линза (Жн.19): отрезок длиной `size` вдоль оси x предмета; луч проходит сквозь
    /// неё и поворачивается на `bend` градусов (больше 0 — против часовой).
    #[serde(default)]
    pub lens: Option<LensDesc>,
    /// Ходит сам (Жн.13): `steer: (speed: 0.9, act: Follow(to: "герой", near: 0.4))`.
    /// Действия — `Goto`, `Follow`, `Keep`, `Circle`, `Patrol`, `Flee` ([`SteerAct`]).
    /// Если у сцены есть `walk`, ходит по нему в обход препятствий (Жн.12), иначе
    /// напрямую. Цель `"герой"` — управляемый герой, иначе предмет с таким именем.
    #[serde(default)]
    pub steer: Option<SteerDesc>,
    /// Арена (Жн.17): `arena: (size: (3, 2), waves: [["враг 1"], ["враг 2", "враг 3"]],
    /// doors: ["дверь"], reward: ["меч", "лук"], pick: true)`.
    #[serde(default)]
    pub arena: Option<ArenaDesc>,
    /// Ручки (Ил.9б): значения настроек поведений по имени, `knobs: {"delay": 0.3}`.
    /// Ручка ставится в каждое поведение предмета, которое объявило настройку с этим
    /// именем в `params { }`, поверх `params` поведения. У детали — значения для всех её
    /// копий, у копии — свои поверх них.
    #[serde(default)]
    pub knobs: BTreeMap<String, Prop>,
    /// Мозг включён (Ил.10б): `brain: false` — поведения (`behaviours`, `script`)
    /// остаются в файле, но не работают: предмет только выглядит. У копии детали так
    /// снимают поведение детали, не трогая её файл.
    #[serde(default = "yes")]
    pub brain: bool,
    /// Материал (Тв.1): имя строки таблицы `materialy` из «Данных» (`"derevo"`) или полки
    /// движка. Предмет сам горит, мокнет, тает, замерзает, проводит ток и ломается, как
    /// сказано в таблице; размер — прямоугольник касания (`touch`, без него — по
    /// фигурам). Сигналы `Ignited`, `Burnt`, `Melted`, `Frozen`, `Soaked`, `Powered`,
    /// `Unpowered`, `Broken`.
    #[serde(default)]
    pub material: Option<String>,
    /// Источник воздействия (Тв.2): `emit: (what: Fire, size: (0.3, 0.4))` — огонь, вода,
    /// холод или ток в прямоугольнике `size` вокруг места предмета. Провода `Start` и
    /// `Stop` включают и выключают его.
    #[serde(default)]
    pub emit: Option<EmitDesc>,
    /// Режиссёр событий (Сц.5): раз в `every` секунд (случайно от и до) выбирает событие
    /// из таблицы `table` «Данных» — по весам, условиям и паузам — и делает его:
    /// `director: (table: "sobytiya", every: (8.0, 15.0))`.
    #[serde(default)]
    pub director: Option<DirectorDesc>,
    /// Станция варки (Иг.4): «Место» «варить», берёт рецепты таблицы `recepty` со
    /// столбцом `stanciya`, равным `station`: `craft: (station: "печь")`.
    #[serde(default)]
    pub craft: Option<CraftDesc>,
}

/// Станция варки (Иг.4): её имя в столбце `stanciya` рецептов.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CraftDesc {
    pub station: String,
}

/// Режиссёр событий (Сц.5): какая таблица, как часто, с каким зерном случайности.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectorDesc {
    pub table: String,
    #[serde(default = "director_every")]
    pub every: P,
    #[serde(default = "director_seed")]
    pub seed: u64,
}

fn director_every() -> P {
    (10.0, 20.0)
}

fn director_seed() -> u64 {
    1
}

/// Источник воздействия (Тв.2): что, где и работает ли с начала.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmitDesc {
    pub what: reyvec_data::materials::Effect,
    #[serde(default = "emit_size")]
    pub size: P,
    #[serde(default = "yes")]
    pub run: bool,
}

fn emit_size() -> P {
    (0.3, 0.3)
}

/// Насос: откуда и куда (сдвиги от места предмета), сколько м² воды в секунду, работает
/// ли с начала. Нет `from` — источник, нет `to` — сток.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PumpDesc {
    pub from: Option<P>,
    pub to: Option<P>,
    pub rate: f64,
    pub run: bool,
}

impl Default for PumpDesc {
    fn default() -> Self {
        Self {
            from: None,
            to: None,
            rate: 0.1,
            run: false,
        }
    }
}

/// Датчик уровня: прямоугольник вокруг места предмета и доля, залитая водой, с которой
/// он «мокрый».
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SensorDesc {
    pub size: P,
    pub full: f64,
}

/// Датчик света (Жн.18): точка и сколько света нужно.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LightSensorDesc {
    pub at: P,
    pub level: f32,
}

/// Луч (Жн.19): цвет, яркость, длина и ширина свечения.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeamDesc {
    pub color: Hex,
    #[serde(default = "beam_power")]
    pub power: f32,
    #[serde(default = "beam_reach")]
    pub reach: f64,
    #[serde(default = "beam_glow")]
    pub glow: f32,
}

fn beam_power() -> f32 {
    1.5
}

fn beam_reach() -> f64 {
    8.0
}

fn beam_glow() -> f32 {
    0.12
}

impl BeamDesc {
    /// Линейный цвет луча с яркостью.
    pub(crate) fn light(&self) -> [f32; 3] {
        light_color(self.color, self.power)
    }
}

/// Арена (Жн.17): где (прямоугольник `size` вокруг места предмета), волны врагов
/// (имена предметов с `target`), двери и награды (имена спрятанных предметов).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ArenaDesc {
    pub size: P,
    pub waves: Vec<Vec<String>>,
    pub doors: Vec<String>,
    pub reward: Vec<String>,
    /// Награда одна на выбор: взял одну — остальные пропадают.
    pub pick: bool,
}

/// Кто ходит сам (Жн.13): скорость и что делает.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteerDesc {
    #[serde(default = "steer_speed")]
    pub speed: f64,
    pub act: SteerAct,
}

fn steer_speed() -> f64 {
    0.8
}

/// Что делает тот, кто ходит сам (Жн.13).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum SteerAct {
    /// Идти к точке и стоять там.
    Goto { at: P },
    /// Идти за целью, пока до неё дальше `near`.
    Follow { to: String, near: f64 },
    /// Держать дистанцию: ближе `near` — отходить, дальше `far` — догонять.
    Keep { to: String, near: f64, far: f64 },
    /// Ходить вокруг цели по кругу радиуса `r`.
    Circle { to: String, r: f64 },
    /// Обходить точки по кругу.
    Patrol { points: Vec<P> },
    /// Убегать от цели, пока она ближе `far`.
    Flee { to: String, far: f64 },
}

/// Зеркало (Жн.19): длина отрезка.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorDesc {
    pub size: f64,
}

/// Линза (Жн.19): длина отрезка и поворот луча в градусах.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LensDesc {
    pub size: f64,
    pub bend: f64,
}

impl Default for LightSensorDesc {
    fn default() -> Self {
        Self {
            at: (0.0, 0.0),
            level: 0.3,
        }
    }
}

impl Default for SensorDesc {
    fn default() -> Self {
        Self {
            size: (0.2, 0.2),
            full: 0.5,
        }
    }
}

/// Платформа по пути: точки — сдвиги от места предмета (первая обычно `(0, 0)`),
/// `speed` — метров в секунду, `wait` — секунд стоять на каждой точке, `looped` — после
/// последней ехать к первой (иначе обратно по тем же точкам), `run` — едет ли с начала.
/// `stops` — сколько ещё стоять на каждой точке по порядку, сверх `wait` (Ил.8б: запись
/// мышью ставит паузы там, где мышь стояла); короче списка точек — остальным 0.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathDesc {
    pub points: Vec<P>,
    #[serde(default = "one_f64")]
    pub speed: f64,
    #[serde(default)]
    pub wait: f64,
    #[serde(default)]
    pub looped: bool,
    #[serde(default = "yes")]
    pub run: bool,
    #[serde(default)]
    pub stops: Vec<f64>,
}

fn yes() -> bool {
    true
}

/// Контрольная точка: размер прямоугольника касания (середина — место предмета).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CheckpointDesc {
    pub size: P,
}

impl Default for CheckpointDesc {
    fn default() -> Self {
        Self { size: (0.4, 0.8) }
    }
}

/// Выход на другой уровень (Пр.2): файл уровня `to` (путь от папки проекта), имя
/// предмета `point` в нём, у которого герой появится (без него — на точке появления
/// уровня), и размер прямоугольника касания (середина — место предмета). `finish: true`
/// (Дм.5) — финиш уровня: перед переходом экран «Уровень пройден».
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ExitDesc {
    pub to: String,
    pub point: String,
    pub size: P,
    pub finish: bool,
}

impl Default for ExitDesc {
    fn default() -> Self {
        Self {
            to: String::new(),
            point: String::new(),
            size: (0.6, 1.2),
            finish: false,
        }
    }
}

/// Звук предмета (Зв.4): файл (путь от папки сцены) и сила (1 — как записан, 0,5 —
/// вдвое тише, до 2).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SoundDesc {
    pub file: String,
    pub power: f64,
}

impl Default for SoundDesc {
    fn default() -> Self {
        Self {
            file: String::new(),
            power: 1.0,
        }
    }
}

/// Счётчик-замок: сколько нужно (`need`) и сколько уже есть с начала (`count`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterDesc {
    pub need: u32,
    #[serde(default)]
    pub count: u32,
}

/// Кнопка: `size` — ширина и высота (середина — место предмета), `mode` — плита или
/// переключатель.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ButtonDesc {
    pub size: P,
    pub mode: ButtonMode,
}

impl Default for ButtonDesc {
    fn default() -> Self {
        Self {
            size: (0.2, 0.05),
            mode: ButtonMode::Plate,
        }
    }
}

/// Плита нажата, пока на ней стоит герой или лежит тело (`Pressed`, сошли — `Released`);
/// переключатель от удара героя по очереди нажат и отпущен; нажатие от удара каждый раз
/// `Pressed`. Одни слова с объёмом (шаг С.2).
pub use reyvec_frame::ButtonMode;

/// Дверь: насколько сдвигается открытая (`by`), за сколько секунд (`time`), открыта ли с
/// начала (`open`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DoorDesc {
    pub by: P,
    pub time: f64,
    pub open: bool,
    /// Заперта (Дм.4): открывается, только когда герой с ключом её коснётся (ключ
    /// тратится). Провода открывают и запертую.
    pub needs_key: bool,
}

impl Default for DoorDesc {
    fn default() -> Self {
        Self {
            by: (0.0, 0.5),
            time: 0.6,
            open: false,
            needs_key: false,
        }
    }
}

/// Падающая платформа (Дм.4): сколько секунд дрожит под героем до падения (`after`) и
/// через сколько секунд после падения появляется снова (`back`).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CrumbleDesc {
    pub after: f64,
    pub back: f64,
}

impl Default for CrumbleDesc {
    fn default() -> Self {
        Self {
            after: 0.5,
            back: 3.0,
        }
    }
}

/// Таймер: каждые `every` секунд.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimerDesc {
    pub every: f64,
}

/// Провод: сигнал `on` этого предмета делает `do` с предметом по имени `to` или со всеми
/// с меткой `tag`, через `after` секунд.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDesc {
    pub on: Signal,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(rename = "do")]
    pub action: WireAction,
    #[serde(default)]
    pub after: f64,
}

pub use reyvec_frame::{Behaviour, Signal, WireAction};

impl NodeDesc {
    /// Поведения предмета (ЛА.2): из `behaviours` или старого `script`.
    pub fn behaviour_list(&self) -> Result<Vec<Behaviour>, String> {
        if !self.brain {
            return Ok(Vec::new());
        }
        reyvec_frame::behaviours_of(self.script.as_ref(), &self.behaviours)
    }

    /// Есть ли у предмета скрипт (старый `script` или поведения), и мозг не снят.
    pub fn has_script(&self) -> bool {
        self.brain && (self.script.is_some() || !self.behaviours.is_empty())
    }

    /// Файл первого поведения (`script` или `behaviours[0]`).
    pub fn first_script(&self) -> Option<&str> {
        self.script
            .as_deref()
            .or_else(|| self.behaviours.first().map(|b| b.file.as_str()))
    }
}

/// Связь предмета с сюжетом (9.14): условие сюжета `when` стало верным — с предметом
/// делается `do`, снова неверным — `else` (если есть). Общая с объёмом (С.2в).
pub use reyvec_frame::StoryLink as StoryLinkDesc;

/// Значение свойства предмета (9.8): общее с объёмом (С.2в).
pub use reyvec_frame::Prop;

/// Свойство и значение скрипта (9.10): туда и обратно.
pub trait PropScript {
    /// Из скрипта.
    fn from_script(v: &reyvec_script::PropValue) -> Self;
    /// Для скрипта.
    fn script(&self) -> reyvec_script::PropValue;
}

impl PropScript for Prop {
    fn from_script(v: &reyvec_script::PropValue) -> Self {
        match v {
            reyvec_script::PropValue::Flag(b) => Self::Flag(*b),
            reyvec_script::PropValue::Number(n) => Self::Number(*n),
            reyvec_script::PropValue::Text(t) => Self::Text(t.clone()),
        }
    }

    fn script(&self) -> reyvec_script::PropValue {
        match self {
            Self::Flag(b) => reyvec_script::PropValue::Flag(*b),
            Self::Number(n) => reyvec_script::PropValue::Number(*n),
            Self::Text(t) => reyvec_script::PropValue::Text(t.clone()),
        }
    }
}

/// Встроенные свойства и какого они вида: число, да/нет.
const BUILTIN_PROPS: &[(&str, &str)] = &[
    ("damage", "число от 0 до 100"),
    ("burns", "да/нет (true или false)"),
    ("grab", "да/нет (true или false)"),
    ("glow", "да/нет (true или false)"),
    ("hidden", "да/нет (true или false)"),
];

/// Свойства и метки предмета без ошибок: встроенные — своего вида, имена не пустые.
fn check_props(props: &BTreeMap<String, Prop>, tags: &[String]) -> Result<(), String> {
    for (k, v) in props {
        if k.trim().is_empty() {
            return Err("props: пустое имя свойства".into());
        }
        if let Prop::Number(n) = v
            && !n.is_finite()
        {
            return Err(format!("props: {k} — нужно число"));
        }
        let Some((_, kind)) = BUILTIN_PROPS.iter().find(|(name, _)| name == k) else {
            continue;
        };
        let ok = match k.as_str() {
            "damage" => v.number().is_some_and(|n| (0.0..=100.0).contains(&n)),
            _ => v.flag().is_some(),
        };
        if !ok {
            return Err(format!("props: {k} — нужно {kind}"));
        }
    }
    if let Some(t) = tags.iter().find(|t| t.trim().is_empty()) {
        return Err(format!("tags: пустая метка «{t}»"));
    }
    Ok(())
}

/// Зона: `size` — ширина и высота, `wind` — скорость ветра или течения (x, y), `gravity`
/// — во сколько раз тяжесть (1 — как везде, 0 — невесомость), `magnet` — с какой силой
/// тянет железо к середине, `acoustics` (Зф.2) — акустика, пока герой внутри зоны
/// (`acoustics: "cave"` или `(like: "hall", echo: 0.5)`, как у сцены).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ZoneDesc {
    pub size: P,
    pub wind: P,
    pub gravity: f64,
    pub magnet: f64,
    pub acoustics: Option<reyvec_frame::AcousticsDesc>,
}

impl Default for ZoneDesc {
    fn default() -> Self {
        Self {
            size: (1.0, 1.0),
            wind: (0.0, 0.0),
            gravity: 1.0,
            magnet: 0.0,
            acoustics: None,
        }
    }
}

impl ZoneDesc {
    pub fn field(&self) -> reyvec_game::physics::Field {
        reyvec_game::physics::Field {
            wind: [self.wind.0, self.wind.1],
            gravity: self.gravity,
            magnet: self.magnet,
        }
    }
}

/// Слой столкновений сцены (9.6а): имя и с какими слоями он не сталкивается. «Не
/// сталкивается» действует в обе стороны.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollisionLayer {
    pub name: String,
    #[serde(default)]
    pub ignores: Vec<String>,
}

/// Встроенные слои столкновений и их биты.
pub const BUILTIN_LAYERS: [(&str, u32); 4] = [
    ("уровень", reyvec_game::layer::LEVEL),
    ("герой", reyvec_game::layer::HERO),
    ("враг", reyvec_game::layer::ENEMY),
    ("тело", reyvec_game::layer::BODY),
];

/// Слои столкновений сцены: бит и маска по имени.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    names: Vec<(String, u32)>,
    /// Пары слоёв (биты), которые не сталкиваются.
    ignored: Vec<(u32, u32)>,
}

impl Layers {
    pub fn of(list: &[CollisionLayer]) -> Result<Self, String> {
        let mut names: Vec<(String, u32)> = BUILTIN_LAYERS
            .iter()
            .map(|(n, b)| ((*n).to_string(), *b))
            .collect();
        for l in list {
            if names.iter().any(|(n, _)| *n == l.name) {
                if BUILTIN_LAYERS.iter().any(|(n, _)| *n == l.name) {
                    continue;
                }
                return Err(format!("collision: слой «{}» назван дважды", l.name));
            }
            let bit = reyvec_game::layer::FIRST_CUSTOM + (names.len() as u32 - 4);
            if bit >= 32 {
                return Err("collision: слоёв больше 32".into());
            }
            names.push((l.name.clone(), 1 << bit));
        }
        let mut out = Self {
            names,
            ignored: Vec::new(),
        };
        for l in list {
            let a = out.bit(&l.name).unwrap_or(0);
            for other in &l.ignores {
                let b = out
                    .bit(other)
                    .ok_or_else(|| format!("collision: у слоя «{}» нет слоя «{other}»", l.name))?;
                out.ignored.push((a, b));
            }
        }
        Ok(out)
    }

    /// Бит слоя по имени.
    pub fn bit(&self, name: &str) -> Option<u32> {
        self.names.iter().find(|(n, _)| n == name).map(|(_, b)| *b)
    }

    /// С какими слоями сталкивается слой `bit`.
    pub fn mask(&self, bit: u32) -> u32 {
        let mut m = reyvec_game::layer::ALL;
        for &(a, b) in &self.ignored {
            if a == bit {
                m &= !b;
            }
            if b == bit {
                m &= !a;
            }
        }
        m
    }

    /// Слой и маска предмета: его `layer` или встроенный `default`.
    pub fn of_node(&self, layer: Option<&str>, default: u32) -> (u32, u32) {
        let bit = layer.and_then(|n| self.bit(n)).unwrap_or(default);
        (bit, self.mask(bit))
    }
}

/// Физическое тело предмета: `size` — ширина и высота (у круглого `round: true` —
/// диаметр по ширине; у капсулы `capsule: true` — прямоугольник, в который она вписана),
/// `points` — выпуклый многоугольник по точкам вместо прямоугольника, `material` —
/// материал (9.6: `Wood`, `Metal`, `Stone`, `Rubber`; звук и искры удара, плотность,
/// упругость и трение по умолчанию), `density` — плотность (тяжелее — труднее толкнуть),
/// `bounce` — упругость от 0 до 1, `friction` — трение, `fixed: true` — неподвижное
/// (опора), `damping` — сопротивление воздуха, `gravity` — во сколько раз действует
/// тяжесть, `bullet: true` — быстрое тело (не пролетает сквозь тонкое; выброшенные
/// `spawn` тела — всегда такие).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(from = "BodyFile")]
pub struct BodyDesc {
    pub size: P,
    pub round: bool,
    pub capsule: bool,
    pub points: Vec<P>,
    pub material: Material,
    pub density: f64,
    pub bounce: f64,
    pub friction: f64,
    pub fixed: bool,
    pub damping: f64,
    pub gravity: f64,
    pub bullet: bool,
}

pub use reyvec_frame::Material;

/// Материал файла сцены и материал физики — одни и те же четыре значения: [`Material`]
/// живёт в договоре `reyvec-frame` (его слышит звук), а физика — в `reyvec-game`.
pub trait MaterialPhysics {
    fn of_physics(m: reyvec_game::physics::Material) -> Self;
    fn physics(self) -> reyvec_game::physics::Material;
}

impl MaterialPhysics for Material {
    fn of_physics(m: reyvec_game::physics::Material) -> Self {
        use reyvec_game::physics::Material as M;
        match m {
            M::Wood => Material::Wood,
            M::Metal => Material::Metal,
            M::Stone => Material::Stone,
            M::Rubber => Material::Rubber,
        }
    }

    fn physics(self) -> reyvec_game::physics::Material {
        use reyvec_game::physics::Material as M;
        match self {
            Material::Wood => M::Wood,
            Material::Metal => M::Metal,
            Material::Stone => M::Stone,
            Material::Rubber => M::Rubber,
        }
    }
}

/// Тело как оно записано в файле: чего не указано, берётся от материала.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct BodyFile {
    size: Option<P>,
    round: bool,
    capsule: bool,
    points: Vec<P>,
    material: Material,
    density: Option<f64>,
    bounce: Option<f64>,
    friction: Option<f64>,
    fixed: bool,
    damping: Option<f64>,
    gravity: Option<f64>,
    bullet: bool,
}

impl From<BodyFile> for BodyDesc {
    fn from(f: BodyFile) -> Self {
        let d = Self::of(f.material);
        Self {
            size: f.size.unwrap_or(d.size),
            round: f.round,
            capsule: f.capsule,
            points: f.points,
            material: f.material,
            density: f.density.unwrap_or(d.density),
            bounce: f.bounce.unwrap_or(d.bounce),
            friction: f.friction.unwrap_or(d.friction),
            fixed: f.fixed,
            damping: f.damping.unwrap_or(d.damping),
            gravity: f.gravity.unwrap_or(d.gravity),
            bullet: f.bullet,
        }
    }
}

impl Default for BodyDesc {
    fn default() -> Self {
        Self::of(Material::Wood)
    }
}

impl BodyDesc {
    /// Тело из материала `m` со свойствами по умолчанию.
    pub fn of(m: Material) -> Self {
        let d = reyvec_game::physics::BodyDesc::default();
        let pm = m.physics();
        Self {
            size: (d.size[0], d.size[1]),
            round: false,
            capsule: false,
            points: Vec::new(),
            material: m,
            density: pm.density(),
            bounce: pm.bounce(),
            friction: pm.friction(),
            fixed: d.fixed,
            damping: d.damping,
            gravity: d.gravity,
            bullet: d.bullet,
        }
    }
}

impl BodyDesc {
    pub fn physics(&self) -> reyvec_game::physics::BodyDesc {
        use reyvec_game::physics::BodyShape;
        let shape = if !self.points.is_empty() {
            BodyShape::Polygon(self.points.iter().map(|p| [p.0, p.1]).collect())
        } else if self.round {
            BodyShape::Ball
        } else if self.capsule {
            BodyShape::Capsule
        } else {
            BodyShape::Box
        };
        reyvec_game::physics::BodyDesc {
            size: [self.size.0, self.size.1],
            shape,
            density: self.density,
            bounce: self.bounce,
            friction: self.friction,
            fixed: self.fixed,
            damping: self.damping,
            gravity: self.gravity,
            bullet: self.bullet,
            material: self.material.physics(),
            ..reyvec_game::physics::BodyDesc::default()
        }
    }

    fn check(&self) -> Result<(), String> {
        check_size("ширина size", self.size.0)?;
        check_size("высота size", self.size.1)?;
        let shapes = [self.round, self.capsule, !self.points.is_empty()];
        if shapes.iter().filter(|s| **s).count() > 1 {
            return Err("round, capsule и points — выбери одно".into());
        }
        if !self.points.is_empty() {
            if !(3..=32).contains(&self.points.len()) {
                return Err(format!(
                    "points: точек {} — у многоугольника от 3 до 32",
                    self.points.len()
                ));
            }
            for p in &self.points {
                check_point("points", *p)?;
            }
        }
        if !(self.density.is_finite() && self.density > 0.0 && self.density <= 1000.0) {
            return Err(format!(
                "density {} — нужно больше 0 и до 1000",
                self.density
            ));
        }
        if !(0.0..=1.0).contains(&self.bounce) {
            return Err(format!("bounce {} — нужно от 0 до 1", self.bounce));
        }
        if !(self.friction.is_finite() && (0.0..=10.0).contains(&self.friction)) {
            return Err(format!("friction {} — нужно от 0 до 10", self.friction));
        }
        if !(self.damping.is_finite() && (0.0..=100.0).contains(&self.damping)) {
            return Err(format!("damping {} — нужно от 0 до 100", self.damping));
        }
        if !(self.gravity.is_finite() && self.gravity.abs() <= 100.0) {
            return Err(format!("gravity {} — нужно от −100 до 100", self.gravity));
        }
        Ok(())
    }
}

/// Манекен: размер прямоугольника столкновений, здоровье (сколько попаданий выдержит)
/// и через сколько секунд разбитый появляется снова.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DummyDesc {
    pub size: P,
    pub hp: u32,
    /// Через сколько секунд разбитый появляется снова (0,1–60); 0 — не появляется
    /// (хозяин уровня, Дм.8е).
    pub respawn: f64,
    /// Сколько здоровья отнимает у героя касание (6.10б): 0 — безобидный манекен.
    pub contact: u32,
    /// Как падает разбитый (9.6г): разлетается обломками или оседает куклой.
    pub fall: Fall,
    /// Летает (Дм.3): тяжести нет, скрипт ведёт его `me.move` и `me.move_y`.
    pub fly: bool,
    /// Хозяин уровня (Дм.8): пока цел и рядом с экраном, игра показывает его большую
    /// полоску здоровья с именем предмета (`game.boss.*`).
    pub boss: bool,
}

/// Как падает разбитый враг (9.6г).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Fall {
    /// Разлетается квадратными обломками своего цвета.
    #[default]
    Break,
    /// Оседает тряпичной куклой из своих фигур на шарнирах.
    Ragdoll,
}

impl Default for DummyDesc {
    fn default() -> Self {
        Self {
            size: (0.16, 0.3),
            hp: 5,
            respawn: 2.0,
            contact: 0,
            fall: Fall::Break,
            fly: false,
            boss: false,
        }
    }
}

impl DummyDesc {
    fn check(&self) -> Result<(), String> {
        check_size("ширина size", self.size.0)?;
        check_size("высота size", self.size.1)?;
        if !(1..=1000).contains(&self.hp) {
            return Err(format!("hp {} — нужно от 1 до 1000", self.hp));
        }
        if self.contact > 100 {
            return Err(format!("contact {} — нужно от 0 до 100", self.contact));
        }
        if !(self.respawn == 0.0 || (0.1..=60.0).contains(&self.respawn)) {
            return Err(format!(
                "respawn {} — нужно от 0,1 до 60 секунд или 0 (не появляется снова)",
                self.respawn
            ));
        }
        Ok(())
    }
}

/// Удар героя (6.5). Всё можно не писать: тогда берётся как в
/// [`reyvec_game::AttackTuning::default`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AttackDesc {
    /// Ширина и высота хитбокса перед героем.
    pub reach: P,
    /// Замах, удар, возврат (секунды).
    pub windup: f64,
    pub active: f64,
    pub recover: f64,
    pub damage: u32,
    /// Скорость отброса цели: вбок и вверх.
    pub knockback: P,
    /// Стоп-кадр при попадании, секунды (0 — без него).
    pub hit_stop: f64,
    /// Тряска камеры: размах и длительность (0 — без неё).
    pub shake: f64,
    pub shake_time: f64,
}

impl Default for AttackDesc {
    fn default() -> Self {
        let t = reyvec_game::AttackTuning::default();
        Self {
            reach: (t.reach[0], t.reach[1]),
            windup: t.windup,
            active: t.active,
            recover: t.recover,
            damage: t.damage,
            knockback: (t.knockback[0], t.knockback[1]),
            hit_stop: t.hit_stop,
            shake: t.shake,
            shake_time: t.shake_time,
        }
    }
}

impl AttackDesc {
    pub(crate) fn tuning(&self) -> reyvec_game::AttackTuning {
        reyvec_game::AttackTuning {
            reach: [self.reach.0, self.reach.1],
            windup: self.windup,
            active: self.active,
            recover: self.recover,
            damage: self.damage,
            knockback: [self.knockback.0, self.knockback.1],
            hit_stop: self.hit_stop,
            shake: self.shake,
            shake_time: self.shake_time,
        }
    }

    fn check(&self) -> Result<(), String> {
        check_size("ширина reach", self.reach.0)?;
        check_size("высота reach", self.reach.1)?;
        for (name, v, lo) in [
            ("windup", self.windup, 0.0),
            ("active", self.active, 0.01),
            ("recover", self.recover, 0.0),
            ("hit_stop", self.hit_stop, 0.0),
            ("shake_time", self.shake_time, 0.0),
        ] {
            if !(v.is_finite() && (lo..=1.0).contains(&v)) {
                return Err(format!("attack: {name} {v} — нужно от {lo} до 1 секунды"));
            }
        }
        for (name, v) in [
            ("knockback", self.knockback.0),
            ("knockback", self.knockback.1),
            ("shake", self.shake),
        ] {
            if !(v.is_finite() && (0.0..=100.0).contains(&v)) {
                return Err(format!("attack: {name} {v} — нужно от 0 до 100"));
            }
        }
        Ok(())
    }
}

/// Место (Жн.5): что игрок может сделать с предметом, подойдя к нему.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SpotDesc {
    /// Как назвать предмет в подсказке: «сундук». Пусто — имя предмета.
    pub name: String,
    /// Что с ним сделать: «открыть», «прочитать». Пусто — «взять» у предмета с `item`,
    /// иначе «осмотреть».
    pub verb: String,
    /// Текст, который виден после действия несколько секунд: «Пусто. Только пыль».
    pub look: String,
    /// Что видно, если «смотреть» правой кнопкой мыши у героя по щелчку: «Старый сундук,
    /// крышка в пыли». Пусто — «Это {name}».
    pub see: String,
    /// Действие одно на всю игру: после него подсказки больше нет.
    pub once: bool,
    /// Предмет остаётся на месте, когда из него взяли `item` (сундук, полка). Без этого
    /// взятый предмет пропадает, как поднятый с пола.
    pub stays: bool,
    /// «Использовать на» (Жн.6): какие предметы из руки здесь подходят. Есть список —
    /// сигнал `Used` бывает только от подходящего предмета, без предмета в руке видно
    /// `look` («Заперто»), с неподходящим — `wrong`.
    pub uses: Vec<UseDesc>,
    /// Что сказать, когда в руке не тот предмет. Пусто — «Это здесь не пригодится».
    pub wrong: String,
    /// Повернуть предмет (Жн.7) на столько градусов при каждом действии: рычаг, вентиль,
    /// зеркало. Больше 0 — против часовой.
    pub turn: f64,
    /// Документ (Сц.6): имя строки таблицы `dokumenty`. Действие открывает его на экране,
    /// текст собирается из памяти игры; отошёл — закрылся. Пусто — не документ.
    pub document: String,
}

/// Уровень-задачка (Жн.11). Ход — толчок ящика или действие у «Места». Отмена хода
/// возвращает мир, каким он был до хода. Звёзды: 3 — не больше `par` ходов, 2 — не
/// больше полутора `par`, 1 — решено. С `time` так же по секундам, и звёзд — меньшее из
/// двух.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PuzzleDesc {
    /// Имя задачки для лучшего результата в профиле: `masterskaya-1`.
    pub id: String,
    /// За сколько ходов — три звезды.
    pub par: u32,
    /// За сколько секунд — три звезды; 0 — время не считается.
    pub time: f64,
}

impl PuzzleDesc {
    /// Звёзды за решение в `moves` ходов за `seconds` секунд.
    pub fn stars(&self, moves: u32, seconds: f64) -> u32 {
        let by = |got: f64, best: f64| {
            if got <= best {
                3
            } else if got <= best * 1.5 {
                2
            } else {
                1
            }
        };
        let moves = by(f64::from(moves), f64::from(self.par.max(1)));
        if self.time > 0.0 {
            moves.min(by(seconds, self.time))
        } else {
            moves
        }
    }
}

/// Ключи памяти задачки: ходы сейчас (игра) и лучшие звёзды (профиль).
pub const PUZZLE_MOVES: &str = "puzzle.moves";
pub fn puzzle_stars_key(id: &str) -> String {
    format!("puzzle.{id}.stars")
}

/// Ключ профиля «уровень пройден» (Жн.11): экран выбора открывает следующий за ним.
/// Комната этажа (`floors/x.rfloor@42#3`) считается этажом целиком.
pub fn level_done_key(level: &str) -> String {
    let file = level.split(['@', '#']).next().unwrap_or(level);
    format!("level.{}.done", file.replace('\\', "/"))
}

/// Камера сцены (Жн.15): упреждение по ходу героя, приближение, скорость и зоны.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CameraDesc {
    pub lead: P,
    pub zoom: f64,
    pub rate: f64,
    pub zones: Vec<CameraZoneDesc>,
}

impl Default for CameraDesc {
    fn default() -> Self {
        Self {
            lead: (0.35, 0.0),
            zoom: 1.0,
            rate: 4.0,
            zones: Vec::new(),
        }
    }
}

/// Зона камеры: прямоугольник (x0, y0, x1, y1), где она действует, режим и приближение.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraZoneDesc {
    pub area: (f64, f64, f64, f64),
    #[serde(default)]
    pub mode: CameraModeDesc,
    #[serde(default)]
    pub zoom: Option<f64>,
}

/// Режим зоны камеры: `Frame` — вид не выходит за зону, `Fixed((x, y))` — стоит,
/// `Rail([(x, y), …])` — ходит по ломаной.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub enum CameraModeDesc {
    #[default]
    Frame,
    Fixed(P),
    Rail(Vec<P>),
}

impl CameraDesc {
    /// Камера для кадра.
    pub fn rig(&self) -> reyvec_frame::CameraRig {
        let p = |p: &P| [p.0 as f32, p.1 as f32];
        reyvec_frame::CameraRig {
            lead: p(&self.lead),
            zoom: self.zoom as f32,
            rate: self.rate as f32,
            zones: self
                .zones
                .iter()
                .map(|z| reyvec_frame::CameraZone {
                    area: [
                        z.area.0 as f32,
                        z.area.1 as f32,
                        z.area.2 as f32,
                        z.area.3 as f32,
                    ],
                    mode: match &z.mode {
                        CameraModeDesc::Frame => reyvec_frame::CameraMode::Frame,
                        CameraModeDesc::Fixed(at) => reyvec_frame::CameraMode::Fixed(p(at)),
                        CameraModeDesc::Rail(v) => {
                            reyvec_frame::CameraMode::Rail(v.iter().map(p).collect())
                        }
                    },
                    zoom: z.zoom.map(|z| z as f32),
                })
                .collect(),
        }
    }
}

/// Где ходить (Жн.12) и как герой меняет размер с глубиной (Жн.14).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WalkDesc {
    pub area: Vec<P>,
    pub holes: Vec<Vec<P>>,
    pub margin: f64,
    pub near: Option<P>,
    pub far: Option<P>,
}

impl Default for WalkDesc {
    fn default() -> Self {
        Self {
            area: Vec::new(),
            holes: Vec::new(),
            margin: 0.06,
            near: None,
            far: None,
        }
    }
}

impl WalkDesc {
    /// Область для поиска пути.
    pub(crate) fn area(&self) -> reyvec_game::walk::WalkArea {
        let pts = |v: &[P]| v.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>();
        reyvec_game::walk::WalkArea::new(
            pts(&self.area),
            self.holes.iter().map(|h| pts(h)).collect(),
            self.margin,
        )
    }

    /// Размер героя на высоте `y`: от `far` к `near` по прямой, за краями — как у края.
    pub fn scale_at(&self, y: f64) -> f64 {
        match (self.near, self.far) {
            (Some(n), Some(f)) if (f.0 - n.0).abs() > 1e-9 => {
                let k = ((y - n.0) / (f.0 - n.0)).clamp(0.0, 1.0);
                n.1 + (f.1 - n.1) * k
            }
            (Some(n), _) => n.1,
            (_, Some(f)) => f.1,
            _ => 1.0,
        }
    }
}

/// Как герой ходит (Жн.14).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HeroView {
    /// Платформер: сбоку, с тяжестью и прыжком.
    #[default]
    Side,
    /// Вид сверху: восемь сторон без тяжести, рывок.
    Top,
    /// По щелчку: идёт к точке щелчка по пути вокруг препятствий (`walk` сцены);
    /// щелчок по «Месту» — дойти и сделать его действие.
    Click,
}

/// Место комнаты на карте мира (Жн.8).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MapDesc {
    /// Левый нижний угол комнаты, в клетках карты.
    pub at: P,
    /// Ширина и высота, в клетках.
    pub size: P,
    /// Как подписать комнату на карте. Пусто — `title` уровня.
    pub name: String,
}

impl Default for MapDesc {
    fn default() -> Self {
        Self {
            at: (0.0, 0.0),
            size: (1.0, 1.0),
            name: String::new(),
        }
    }
}

/// Станция (Жн.9).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct StationDesc {
    /// Имя станции на карте и в списке перехода: «У входа». Одно на всю игру.
    pub name: String,
    /// Хаб (Жн.9): домик на карте; к открытому хабу переходят с карты откуда угодно,
    /// не только от станции.
    pub hub: bool,
}

/// Ящик по клеткам (Жн.7).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct BlockDesc {
    /// Клетка: на сколько сдвигается за раз. 0 — на свою ширину.
    pub step: f64,
    /// За сколько секунд проезжает клетку.
    pub time: f64,
    /// Сколько секунд надо упираться, чтобы ящик поехал.
    pub push: f64,
    /// Падает, если под ним пусто.
    pub fall: bool,
    /// Двигается мышью (Жн.7): взять ящик кнопкой мыши и повести в сторону — он едет
    /// по клетке за раз, когда мышь ушла дальше полклетки, в занятое не едет.
    pub mouse: bool,
}

impl Default for BlockDesc {
    fn default() -> Self {
        Self {
            step: 0.0,
            time: 0.2,
            push: 0.15,
            fall: true,
            mouse: false,
        }
    }
}

/// Сочетание «предмет + место» (Жн.6).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct UseDesc {
    /// Имя строки таблицы `predmety`.
    pub item: String,
    /// Что сказать после действия: «Ключ подошёл».
    pub say: String,
    /// Предмет тратится: у игрока его на один меньше.
    pub spend: bool,
    /// Запись памяти игры, которая станет «да»: для преград (`flag("...")`) и скриптов.
    pub flag: String,
}

/// Невидимый твёрдый прямоугольник с серединой `at` и размером `size`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolidDesc {
    pub at: P,
    pub size: P,
    /// Платформа: держит только сверху.
    #[serde(default)]
    pub oneway: bool,
}

/// Сколько героев (предметов с `player`) можно в одной сцене (9.13б): управляется один,
/// клавиша «Сменить героя» передаёт управление следующему.
pub const MAX_HEROES: usize = 8;

/// Настройки персонажа игрока. Всё можно не писать: тогда берётся как в
/// [`reyvec_game::Tuning::default`]. Расстояния в единицах сцены (высота кадра — 2),
/// время в секундах.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PlayerDesc {
    /// Ширина и высота прямоугольника столкновений.
    pub size: P,
    /// Скорость бега.
    pub speed: f64,
    /// Разгон и торможение на земле, разгон в воздухе (единиц в секунду за секунду).
    pub accel: f64,
    pub decel: f64,
    pub air_accel: f64,
    /// Высота прыжка с зажатой кнопкой и время до верхней точки.
    pub jump: f64,
    pub jump_time: f64,
    /// Во сколько раз сильнее тянет вниз при падении или отпущенной кнопке.
    pub fall: f64,
    pub max_fall: f64,
    /// Время койота и запоминание нажатия прыжка, секунды.
    pub coyote: f64,
    pub buffer: f64,
    /// Рывок: скорость и длительность (секунды; 0 — без рывка).
    pub dash_speed: f64,
    pub dash_time: f64,
    /// Скорость скольжения по стене вниз.
    pub wall_slide: f64,
    /// Прыжок от стены: во сколько раз скорости бега отталкивает вбок (0 — нельзя).
    pub wall_jump: f64,
    /// Можно цепляться за край (6.4).
    pub ledge: bool,
    /// Прыжков в воздухе (Дм.1б): `air_jumps: 1` — двойной прыжок. По умолчанию 0.
    pub air_jumps: u32,
    /// Удар (6.5).
    pub attack: AttackDesc,
    /// Здоровье героя (6.10б).
    pub hp: u32,
    /// Файл поз (9.13а) рядом со сценой: `"anims/hero.ranim"`. Без него — встроенные
    /// позы героя ([`reyvec_game::anim::HERO_ANIM`]).
    pub anim: Option<String>,
    /// Персонаж из листов кадров (Дм.1в): файл `*.rsprite` от папки сцены. С ним герой
    /// рисуется кадрами листов, а не фигурами (фигуры героя тогда лучше не писать).
    pub sprite: Option<String>,
    /// Закрытые умения (Жн.3): `["dash", "double_jump"]` — их нет, пока в памяти игры
    /// не появится `ability.<имя>` ([`abilities`]).
    pub locked: Vec<String>,
    /// Как ходит (Жн.14): `Side` (платформер), `Top` (сверху), `Click` (по щелчку).
    pub view: HeroView,
    /// Уворот (Жн.16): во время рывка герой неуязвим.
    pub dodge: bool,
    /// Оружие в руках с начала (Жн.16): имя строки таблицы предметов (`predmety`).
    pub weapon: Option<String>,
    /// Мана для способностей (Иг.2, таблица `sposobnosti`): сколько всего (0 — нет) и
    /// сколько прибавляется в секунду.
    pub mana: f64,
    pub mana_regen: f64,
}

impl Default for PlayerDesc {
    fn default() -> Self {
        let t = reyvec_game::Tuning::default();
        Self {
            size: (t.size[0], t.size[1]),
            speed: t.speed,
            accel: t.accel,
            decel: t.decel,
            air_accel: t.air_accel,
            jump: t.jump,
            jump_time: t.jump_time,
            fall: t.fall,
            max_fall: t.max_fall,
            coyote: t.coyote,
            buffer: t.buffer,
            dash_speed: t.dash_speed,
            dash_time: t.dash_time,
            wall_slide: t.wall_slide,
            wall_jump: t.wall_jump,
            ledge: t.ledge,
            air_jumps: t.air_jumps,
            attack: AttackDesc::default(),
            hp: 5,
            anim: None,
            sprite: None,
            locked: Vec::new(),
            view: HeroView::Side,
            dodge: false,
            weapon: None,
            mana: 0.0,
            mana_regen: 1.0,
        }
    }
}

impl PlayerDesc {
    pub(crate) fn tuning(&self) -> reyvec_game::Tuning {
        reyvec_game::Tuning {
            size: [self.size.0, self.size.1],
            speed: self.speed,
            accel: self.accel,
            decel: self.decel,
            air_accel: self.air_accel,
            jump: self.jump,
            jump_time: self.jump_time,
            fall: self.fall,
            max_fall: self.max_fall,
            coyote: self.coyote,
            buffer: self.buffer,
            dash_speed: self.dash_speed,
            dash_time: self.dash_time,
            wall_slide: self.wall_slide,
            wall_jump: self.wall_jump,
            ledge: self.ledge,
            air_jumps: self.air_jumps,
        }
    }

    fn check(&self) -> Result<(), String> {
        check_size("ширина size", self.size.0)?;
        check_size("высота size", self.size.1)?;
        if self.air_jumps > 5 {
            return Err(format!("air_jumps {} — нужно от 0 до 5", self.air_jumps));
        }
        abilities::check(&self.locked)?;
        if !(1..=100).contains(&self.hp) {
            return Err(format!("hp {} — нужно от 1 до 100", self.hp));
        }
        let positive = [
            ("speed", self.speed),
            ("accel", self.accel),
            ("decel", self.decel),
            ("air_accel", self.air_accel),
            ("jump", self.jump),
            ("jump_time", self.jump_time),
            ("max_fall", self.max_fall),
            ("dash_speed", self.dash_speed),
            ("wall_slide", self.wall_slide),
        ];
        for (name, v) in positive {
            if !(v.is_finite() && v > 0.0 && v <= 1000.0) {
                return Err(format!("{name} {v} — нужно больше 0 и не больше 1000"));
            }
        }
        if !(self.fall.is_finite() && (1.0..=10.0).contains(&self.fall)) {
            return Err(format!("fall {} — нужно от 1 до 10", self.fall));
        }
        if !(self.wall_jump.is_finite() && (0.0..=10.0).contains(&self.wall_jump)) {
            return Err(format!("wall_jump {} — нужно от 0 до 10", self.wall_jump));
        }
        self.attack.check()?;
        for (name, v) in [
            ("coyote", self.coyote),
            ("buffer", self.buffer),
            ("dash_time", self.dash_time),
        ] {
            if !(v.is_finite() && (0.0..=1.0).contains(&v)) {
                return Err(format!("{name} {v} — нужно от 0 до 1 секунды"));
            }
        }
        Ok(())
    }
}

/// Качание: на `angle` градусов в обе стороны, полный взмах за `period` секунд.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Swing {
    pub angle: f64,
    pub period: f64,
}

/// Покачивание: сдвиг до `by` в обе стороны, туда и обратно за `period` секунд.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bob {
    pub by: P,
    pub period: f64,
}

impl NodeDesc {
    /// Предмет из слоя способа 5.1: без места, на глубине по номеру слоя.
    fn from_layer(i: usize, layer: &LayerDesc) -> Self {
        Self {
            id: None,
            name: layer.name.clone(),
            at: (0.0, 0.0),
            depth: i as f64,
            angle: 0.0,
            scale: 1.0,
            shadow: Some(layer.shadow),
            opacity: layer.opacity,
            shapes: layer.shapes.clone(),
            lights: Vec::new(),
            objects: Vec::new(),
            effects: Vec::new(),
            children: Vec::new(),
            spin: 0.0,
            swing: None,
            bob: None,
            pictures: Vec::new(),
            morphs: Vec::new(),
            solids: Vec::new(),
            tiles: None,
            player: None,
            strike: Vec::new(),
            dummy: None,
            bone: None,
            script: None,
            behaviours: Vec::new(),
            touch: None,
            body: None,
            joints: Vec::new(),
            soft: None,
            repeat: None,
            spawn: None,
            layer: None,
            zone: None,
            props: BTreeMap::new(),
            tags: Vec::new(),
            button: None,
            door: None,
            timer: None,
            wires: Vec::new(),
            path: None,
            checkpoint: None,
            key: false,
            coin: false,
            heal: 0,
            remember: None,
            item: None,
            barrier: None,
            spot: None,
            block: None,
            station: None,
            light_sensor: None,
            material: None,
            emit: None,
            director: None,
            craft: None,
            beam: None,
            mirror: None,
            lens: None,
            steer: None,
            arena: None,
            spring: None,
            parallax: None,
            crumble: None,
            exit: None,
            sound: None,
            start: false,
            counter: None,
            part: None,
            story: Vec::new(),
            talk: None,
            hint: None,
            speak: None,
            pump: None,
            sensor: None,
            knobs: Default::default(),
            brain: true,
        }
    }

    /// Кнопка, дверь, таймер и провода (9.9) без ошибок; сигнал провода есть у предмета.
    fn check_logic(&self) -> Result<(), String> {
        if let Some(b) = self.button {
            check_size("button: size.0", b.size.0)?;
            check_size("button: size.1", b.size.1)?;
        }
        let moves = self.body.is_some()
            || self.path.is_some()
            || self.spin != 0.0
            || self.swing.is_some()
            || self.bob.is_some()
            || self.player.is_some()
            || self.dummy.is_some();
        if (self.button.is_some() || self.door.is_some()) && moves {
            return Err(
                "button и door — у неподвижного предмета (без body, path, spin, swing, bob, player, dummy)"
                    .into(),
            );
        }
        if let Some(p) = &self.path {
            if self.body.is_some()
                || self.spin != 0.0
                || self.swing.is_some()
                || self.bob.is_some()
                || self.player.is_some()
                || self.dummy.is_some()
            {
                return Err("path — у предмета без body, spin, swing, bob, player, dummy".into());
            }
            if !(2..=64).contains(&p.points.len()) {
                return Err(format!(
                    "path: points — нужно от 2 до 64 точек, а их {}",
                    p.points.len()
                ));
            }
            for (i, &pt) in p.points.iter().enumerate() {
                check_point(&format!("path: точка {}", i + 1), pt)?;
            }
            if !(p.speed.is_finite() && (0.01..=100.0).contains(&p.speed)) {
                return Err(format!(
                    "path: speed {} — нужно от 0,01 до 100 метров в секунду",
                    p.speed
                ));
            }
            if !(p.wait.is_finite() && (0.0..=600.0).contains(&p.wait)) {
                return Err(format!("path: wait {} — нужно от 0 до 600 секунд", p.wait));
            }
            if p.stops.len() > p.points.len() {
                return Err(format!(
                    "path: stops — {} пауз на {} точек, нужно не больше, чем точек",
                    p.stops.len(),
                    p.points.len()
                ));
            }
            for (i, s) in p.stops.iter().enumerate() {
                if !(s.is_finite() && (0.0..=600.0).contains(s)) {
                    return Err(format!(
                        "path: stops, точка {}: {s} — нужно от 0 до 600 секунд",
                        i + 1
                    ));
                }
            }
        }
        if let Some(c) = self.checkpoint {
            check_size("checkpoint: size.0", c.size.0)?;
            check_size("checkpoint: size.1", c.size.1)?;
        }
        if let Some(x) = &self.exit {
            check_size("exit: size.0", x.size.0)?;
            check_size("exit: size.1", x.size.1)?;
            // Без `to` — только финиш последнего уровня (конец игры, Дм.5).
            if x.to.trim().is_empty() && !x.finish {
                return Err(
                    "exit: нужен уровень, куда идти — to: \"scenes/next.rscene\" (или finish: true — конец игры)".to_owned(),
                );
            }
        }
        if let Some(s) = &self.sound {
            if !reyvec_frame::is_sound_file(s.file.trim()) {
                return Err(format!(
                    "sound: «{}» — нужен файл звука (.wav или .ogg), путь от папки сцены",
                    s.file
                ));
            }
            if !(s.power.is_finite() && (0.0..=2.0).contains(&s.power)) {
                return Err(format!("sound: power {} — нужно от 0 до 2", s.power));
            }
        }
        if let Some(c) = self.counter
            && !(1..=1000).contains(&c.need)
        {
            return Err(format!("counter: need {} — нужно от 1 до 1000", c.need));
        }
        if self.button.is_some() && self.door.is_some() {
            return Err("button и door — у разных предметов".into());
        }
        if let Some(d) = self.door {
            check_point("door: by", d.by)?;
            if !(d.time.is_finite() && (0.01..=60.0).contains(&d.time)) {
                return Err(format!(
                    "door: time {} — нужно от 0,01 до 60 секунд",
                    d.time
                ));
            }
        }
        if let Some(c) = self.crumble {
            if !(c.after.is_finite() && (0.0..=60.0).contains(&c.after)) {
                return Err(format!(
                    "crumble: after {} — нужно от 0 до 60 секунд",
                    c.after
                ));
            }
            if !(c.back.is_finite() && (0.1..=600.0).contains(&c.back)) {
                return Err(format!(
                    "crumble: back {} — нужно от 0,1 до 600 секунд",
                    c.back
                ));
            }
            if self.solids.is_empty()
                && !self.shapes.iter().any(|s| {
                    let (solid, oneway) = s.solid_flags();
                    solid || oneway
                })
            {
                return Err("crumble: у падающей платформы нет твёрдого (solids)".into());
            }
        }
        if self.key && self.door.is_some() {
            return Err("key и door — у разных предметов".into());
        }
        if self.coin && (self.key || self.door.is_some()) {
            return Err("coin — без key и door у того же предмета".into());
        }
        if self.heal > 20 {
            return Err(format!("heal {} — нужно от 0 до 20", self.heal));
        }
        if self.heal > 0 && (self.key || self.coin || self.door.is_some()) {
            return Err("heal — без key, coin и door у того же предмета".into());
        }
        if let Some(r) = &self.remember {
            if r.trim().is_empty() {
                return Err("remember — пустое имя записи".into());
            }
            if self.key || self.coin || self.heal > 0 || self.item.is_some() {
                return Err("remember — без key, coin, heal и item у того же предмета".into());
            }
        }
        if let Some(i) = &self.item
            && (i.trim().is_empty() || self.key || self.coin || self.heal > 0)
        {
            return Err("item — имя строки таблицы predmety, без key, coin и heal".into());
        }
        if let Some(h) = self.spring {
            if !(h.is_finite() && (0.3..=5.0).contains(&h)) {
                return Err(format!("spring {h} — нужно от 0,3 до 5"));
            }
            let solid = !self.solids.is_empty()
                || self
                    .shapes
                    .iter()
                    .any(|s| s.solid_flags() != (false, false));
            if !solid {
                return Err("spring: у батута нет твёрдого (solids)".into());
            }
        }
        if let Some(h) = &self.hint
            && (h.trim().is_empty() || h.chars().count() > 200)
        {
            return Err(format!(
                "hint: {} букв — нужно от 1 до 200",
                h.chars().count()
            ));
        }
        if let Some((x, y)) = self.parallax {
            if !(x.is_finite()
                && y.is_finite()
                && (0.0..=2.0).contains(&x)
                && (0.0..=2.0).contains(&y))
            {
                return Err(format!(
                    "parallax ({x}, {y}) — нужно от 0 до 2 по каждой оси"
                ));
            }
            let busy = !self.solids.is_empty()
                || self.shapes.iter().any(|s| {
                    let (solid, oneway) = s.solid_flags();
                    solid || oneway
                })
                || self.player.is_some()
                || self.dummy.is_some()
                || self.body.is_some()
                || self.touch.is_some()
                || self.zone.is_some();
            if busy {
                return Err(
                    "parallax — только у декораций: без твёрдого, героя, врагов, тел, касаний и зон"
                        .into(),
                );
            }
        }
        if let Some(t) = self.timer
            && !(t.every.is_finite() && (0.05..=3600.0).contains(&t.every))
        {
            return Err(format!(
                "timer: every {} — нужно от 0,05 до 3600 секунд",
                t.every
            ));
        }
        for (i, w) in self.wires.iter().enumerate() {
            let here = format!("провод {}", i + 1);
            match (&w.to, &w.tag) {
                (Some(_), None) | (None, Some(_)) => {}
                _ => return Err(format!("{here}: нужно одно из to (имя) или tag (метка)")),
            }
            if !(w.after.is_finite() && (0.0..=600.0).contains(&w.after)) {
                return Err(format!(
                    "{here}: after {} — нужно от 0 до 600 секунд",
                    w.after
                ));
            }
            let has = match w.on {
                Signal::Pressed | Signal::Released => self.button.is_some(),
                Signal::Entered | Signal::Left => self.zone.is_some(),
                Signal::Timer => self.timer.is_some(),
                Signal::Arrived => self.path.is_some(),
                Signal::Reached => self.checkpoint.is_some(),
                Signal::Unlocked | Signal::Locked => self.counter.is_some(),
                Signal::Opened | Signal::Closed => self.door.is_some(),
                Signal::Taken => self.body.is_some(),
                Signal::Flooded | Signal::Drained => self.sensor.is_some(),
                Signal::Lit | Signal::Dark => self.light_sensor.is_some(),
                Signal::Broken => self.dummy.is_some() || self.material.is_some(),
                Signal::Ignited
                | Signal::Burnt
                | Signal::Melted
                | Signal::Frozen
                | Signal::Soaked
                | Signal::Powered
                | Signal::Unpowered => self.material.is_some(),
                Signal::Touched => true,
                Signal::Used => self.spot.is_some(),
            };
            if !has {
                let what = match w.on {
                    Signal::Pressed | Signal::Released => "button",
                    Signal::Entered | Signal::Left => "zone",
                    Signal::Broken => "dummy или material",
                    Signal::Ignited
                    | Signal::Burnt
                    | Signal::Melted
                    | Signal::Frozen
                    | Signal::Soaked
                    | Signal::Powered
                    | Signal::Unpowered => "material",
                    Signal::Arrived => "path",
                    Signal::Reached => "checkpoint",
                    Signal::Unlocked | Signal::Locked => "counter",
                    Signal::Opened | Signal::Closed => "door",
                    Signal::Taken => "body",
                    Signal::Flooded | Signal::Drained => "sensor",
                    Signal::Lit | Signal::Dark => "light_sensor",
                    Signal::Used => "spot",
                    _ => "timer",
                };
                return Err(format!(
                    "{here}: сигнал {:?} бывает только у предмета с {what}",
                    w.on
                ));
            }
        }
        for (i, l) in self.story.iter().enumerate() {
            let here = format!("story, связь {}", i + 1);
            if l.when.trim().is_empty() {
                return Err(format!("{here}: пустое условие when"));
            }
            for a in std::iter::once(l.action).chain(l.otherwise) {
                if a == WireAction::Signal {
                    return Err(format!(
                        "{here}: Signal — только для проводов; скрипт сам читает сюжет (story.get)"
                    ));
                }
                let has = match a.needs() {
                    Some("door") => self.door.is_some(),
                    Some("path") => {
                        self.path.is_some() || self.pump.is_some() || self.emit.is_some()
                    }
                    Some("counter") => self.counter.is_some(),
                    Some("exit") => self.exit.is_some(),
                    Some("sound") => self.sound.is_some(),
                    _ => true,
                };
                if !has {
                    return Err(format!(
                        "{here}: {a:?} — у предмета нет {}",
                        a.needs().unwrap_or_default()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Все предметы файла: слои 5.1 (как предметы) и предметы 5.2.
    pub(crate) fn all(file: &SceneFile) -> Vec<NodeDesc> {
        file.layers
            .iter()
            .enumerate()
            .map(|(i, l)| Self::from_layer(i, l))
            .chain(file.nodes.iter().cloned())
            .collect()
    }

    fn count(&self, f: &dyn Fn(&NodeDesc) -> usize) -> usize {
        f(self) + self.children.iter().map(|c| c.count(f)).sum::<usize>()
    }

    /// Наибольшее `f` по предмету и всем вложенным.
    fn count_max(&self, f: &dyn Fn(&NodeDesc) -> usize) -> usize {
        self.children
            .iter()
            .map(|c| c.count_max(f))
            .fold(f(self), usize::max)
    }

    /// Кости бывают только внутри героя.
    fn no_bones(&self, path: &str) -> Result<(), SceneError> {
        if self.bone.is_some() {
            return Err(SceneError::new(format!(
                "{path}: bone (кость) бывает только внутри предмета с player"
            )));
        }
        for (j, child) in self.children.iter().enumerate() {
            child.no_bones(&format!("{path} → предмет {}", j + 1))?;
        }
        Ok(())
    }

    fn check(&self, path: &str) -> Result<(), SceneError> {
        let here = if self.name.is_empty() {
            path.to_string()
        } else {
            format!("{path} «{}»", self.name)
        };
        let fail = |m: String| SceneError::new(format!("{here}: {m}"));
        check_point("at", self.at).map_err(fail)?;
        check_props(&self.props, &self.tags).map_err(fail)?;
        self.check_logic().map_err(fail)?;
        if !(self.depth.is_finite() && self.depth.abs() <= MAX_COORD) {
            return Err(fail(format!(
                "depth {} — нужно от −{MAX_COORD} до {MAX_COORD}",
                self.depth
            )));
        }
        if !self.angle.is_finite() {
            return Err(fail(format!("angle {} — нужно число", self.angle)));
        }
        check_size("scale", self.scale).map_err(fail)?;
        if !(self.spin.is_finite() && self.spin.abs() <= 36_000.0) {
            return Err(fail(format!(
                "spin {} — нужно от −36000 до 36000 градусов в секунду",
                self.spin
            )));
        }
        if let Some(w) = self.swing {
            if !(w.angle.is_finite() && w.angle.abs() <= 360.0) {
                return Err(fail(format!(
                    "swing: angle {} — нужно от −360 до 360",
                    w.angle
                )));
            }
            check_period(w.period).map_err(fail)?;
        }
        if let Some(b) = self.bob {
            check_point("bob: by", b.by).map_err(fail)?;
            check_period(b.period).map_err(fail)?;
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err(fail(format!("opacity {} — нужно от 0 до 1", self.opacity)));
        }
        for (j, shape) in self.shapes.iter().enumerate() {
            shape
                .check()
                .map_err(|m| SceneError::new(format!("{here}, фигура {}: {m}", j + 1)))?;
        }
        for (j, light) in self.lights.iter().enumerate() {
            light
                .check()
                .map_err(|m| SceneError::new(format!("{here}, источник света {}: {m}", j + 1)))?;
        }
        for (j, object) in self.objects.iter().enumerate() {
            object.check().map_err(|m| {
                SceneError::new(format!("{here}, {}: {m}", object_name(j, &object.name)))
            })?;
        }
        for (j, p) in self.pictures.iter().enumerate() {
            p.check()
                .map_err(|m| SceneError::new(format!("{here}, рисунок {}: {m}", j + 1)))?;
        }
        for (j, m) in self.morphs.iter().enumerate() {
            m.check()
                .map_err(|e| SceneError::new(format!("{here}, фигура Motif {}: {e}", j + 1)))?;
        }
        for (j, solid) in self.solids.iter().enumerate() {
            check_point("at", solid.at)
                .and_then(|()| check_size("ширина size", solid.size.0))
                .and_then(|()| check_size("высота size", solid.size.1))
                .map_err(|m| SceneError::new(format!("{here}, твёрдое {}: {m}", j + 1)))?;
        }
        if let Some(t) = &self.tiles {
            t.check()
                .map_err(|m| SceneError::new(format!("{here}, tiles: {m}")))?;
        }
        if let Some(p) = &self.player {
            p.check()
                .map_err(|m| SceneError::new(format!("{here}, player: {m}")))?;
        }
        if !self.strike.is_empty() && self.player.is_none() {
            return Err(SceneError::new(format!(
                "{here}: strike (взмах удара) бывает только у предмета с player"
            )));
        }
        if let Some(d) = &self.dummy {
            if self.player.is_some() {
                return Err(SceneError::new(format!(
                    "{here}: предмет не может быть сразу героем (player) и манекеном (dummy)"
                )));
            }
            d.check()
                .map_err(|m| SceneError::new(format!("{here}, dummy: {m}")))?;
        }
        self.behaviour_list()
            .map_err(|m| SceneError::new(format!("{here}: {m}")))?;
        if self.has_script() && self.player.is_some() {
            return Err(SceneError::new(format!(
                "{here}: героем управляет игрок, скрипт (script) бывает у манекенов и \
                 предметов"
            )));
        }
        if let Some(b) = &self.body {
            if self.player.is_some() || self.dummy.is_some() {
                return Err(SceneError::new(format!(
                    "{here}: body (физическое тело) не бывает у героя и манекена: их \
                     двигает свой контроллер"
                )));
            }
            b.check()
                .map_err(|m| SceneError::new(format!("{here}, body: {m}")))?;
        }
        for (j, joint) in self.joints.iter().enumerate() {
            if self.body.is_none() {
                return Err(SceneError::new(format!(
                    "{here}: joints (сочленения) бывают только у предмета с body"
                )));
            }
            joint
                .check()
                .map_err(|m| SceneError::new(format!("{here}, сочленение {}: {m}", j + 1)))?;
            if joint.kind == JointKindDesc::Weld && joint.motor.is_some() {
                return Err(SceneError::new(format!(
                    "{here}, сочленение {}: у сварки нет мотора",
                    j + 1
                )));
            }
        }
        if let Some(soft) = &self.soft {
            if self.body.is_some() || self.player.is_some() || self.dummy.is_some() {
                return Err(SceneError::new(format!(
                    "{here}: soft (мягкое тело) — отдельный предмет, без body, player и dummy"
                )));
            }
            soft.check()
                .map_err(|m| SceneError::new(format!("{here}, soft: {m}")))?;
        }
        if let Some(r) = &self.repeat {
            if self.player.is_some() || self.has_script() || self.spawn.is_some() {
                return Err(SceneError::new(format!(
                    "{here}: repeat (повтор) не бывает у героя, предмета со скриптом и spawn"
                )));
            }
            r.check()
                .map_err(|m| SceneError::new(format!("{here}, repeat: {m}")))?;
        }
        if let Some(sp) = &self.spawn {
            if self.body.is_none() || !self.joints.is_empty() {
                return Err(SceneError::new(format!(
                    "{here}: spawn (выброс тел) — у предмета с body и без joints"
                )));
            }
            sp.check()
                .map_err(|m| SceneError::new(format!("{here}, spawn: {m}")))?;
        }
        if let Some(t) = self.touch {
            check_size("ширина touch", t.0)
                .and_then(|()| check_size("высота touch", t.1))
                .map_err(|m| SceneError::new(format!("{here}: {m}")))?;
        }
        for (j, child) in self.children.iter().enumerate() {
            for (what, set) in [
                ("player", child.player.is_some()),
                ("dummy", child.dummy.is_some()),
                ("script", child.has_script()),
                ("body", child.body.is_some()),
                ("joints", !child.joints.is_empty()),
                ("soft", child.soft.is_some()),
                ("repeat", child.repeat.is_some()),
                ("spawn", child.spawn.is_some()),
                ("start", child.start),
            ] {
                if set {
                    return Err(SceneError::new(format!(
                        "{here} → предмет {}: {what} можно только у предмета верхнего уровня \
                         (прямо в nodes), а не внутри другого",
                        j + 1
                    )));
                }
            }
            child.check(&format!("{here} → предмет {}", j + 1))?;
        }
        Ok(())
    }
}

/// Векторная фигура. У всех: `at` — место, `angle` — поворот в градусах, `color`, и
/// `stroke` — если задан, фигура рисуется контуром этой толщины, а не заливкой.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ShapeDesc {
    /// Прямоугольник с серединой в `at`, размером `size`, скруглением углов `corner`.
    ///
    /// У всех фигур: `solid: true` — твёрдая: персонаж на неё встаёт и сквозь неё не
    /// проходит (6.1), тела физики о неё ударяются; форма столкновения — настоящая
    /// форма фигуры (9.3). `oneway: true` — платформа: держит только сверху, снизу и
    /// сбоку проходишь (6.2).
    Rect {
        at: P,
        size: P,
        #[serde(default)]
        angle: f64,
        #[serde(default)]
        corner: f64,
        color: Hex,
        #[serde(default)]
        stroke: Option<f64>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        oneway: bool,
    },
    /// Круг с центром `at` и радиусом `r`.
    Circle {
        at: P,
        r: f64,
        color: Hex,
        #[serde(default)]
        stroke: Option<f64>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        oneway: bool,
    },
    /// Многоугольник по точкам `points` (относительно `at`).
    Polygon {
        points: Vec<P>,
        #[serde(default)]
        at: P,
        #[serde(default)]
        angle: f64,
        color: Hex,
        #[serde(default)]
        stroke: Option<f64>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        oneway: bool,
    },
    /// Ломаная линия толщиной `width` по точкам `points` (концы и углы круглые).
    Line {
        points: Vec<P>,
        width: f64,
        #[serde(default)]
        at: P,
        #[serde(default)]
        angle: f64,
        color: Hex,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        oneway: bool,
    },
    /// Контур в записи SVG (`"M 0 0 Q 0.5 1 1 0 Z"`), но y вверх, как во всей сцене.
    /// `scale` увеличивает контур (толщина `stroke` не меняется).
    Path {
        svg: String,
        #[serde(default)]
        at: P,
        #[serde(default)]
        angle: f64,
        #[serde(default = "one_f64")]
        scale: f64,
        color: Hex,
        #[serde(default)]
        stroke: Option<f64>,
        #[serde(default)]
        solid: bool,
        #[serde(default)]
        oneway: bool,
    },
}

/// Источник света. `color` и `power` (яркость, может быть больше 1), `reach` — докуда
/// достаёт свет, `size` — размер источника: чем больше, тем мягче края теней.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LightDesc {
    /// Лампа в точке.
    Point {
        at: P,
        color: Hex,
        #[serde(default = "one")]
        power: f32,
        reach: f32,
        #[serde(default = "default_light_size")]
        size: f32,
    },
    /// Светящийся отрезок (неоновая трубка).
    Tube {
        from: P,
        to: P,
        color: Hex,
        #[serde(default = "one")]
        power: f32,
        reach: f32,
        #[serde(default = "default_light_size")]
        size: f32,
    },
    /// Свет издалека (солнце, луна) со стороны `from` (направление на источник). Не
    /// гаснет; `reach` — длина теней.
    Sun {
        from: P,
        color: Hex,
        #[serde(default = "one")]
        power: f32,
        reach: f32,
        #[serde(default = "default_light_size")]
        size: f32,
    },
}

fn default_light_size() -> f32 {
    0.02
}

/// Объект из SDF: части, слитые плавно (где части рядом, между ними перемычка, как у
/// капель). `blend` — размер перемычки, `glow` — светится сам (не затеняется, даёт
/// свечение), `shadow` — отбрасывает тень.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectDesc {
    #[serde(default)]
    pub name: String,
    pub parts: Vec<PartDesc>,
    #[serde(default = "default_blend")]
    pub blend: f32,
    pub color: Hex,
    #[serde(default = "one")]
    pub power: f32,
    #[serde(default)]
    pub glow: bool,
    #[serde(default)]
    pub shadow: bool,
    /// Твёрдый (9.3): герой встаёт, тела ударяются; форма — круги и капсулы частей.
    #[serde(default)]
    pub solid: bool,
}

impl ObjectDesc {
    /// Форма столкновения из частей.
    pub(crate) fn form(&self) -> reyvec_game::Form {
        let p = |q: P| [q.0, q.1];
        reyvec_game::Form::Parts(
            self.parts
                .iter()
                .map(|part| match part {
                    PartDesc::Circle { at, r } => reyvec_game::Form::Capsule {
                        a: p(*at),
                        b: p(*at),
                        r: f64::from(*r),
                    },
                    PartDesc::Capsule { from, to, r } => reyvec_game::Form::Capsule {
                        a: p(*from),
                        b: p(*to),
                        r: f64::from(*r),
                    },
                })
                .collect(),
        )
    }
}

fn default_blend() -> f32 {
    0.04
}

/// Часть SDF-объекта.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PartDesc {
    /// Круг.
    Circle { at: P, r: f32 },
    /// Капсула: отрезок от `from` до `to` толщиной `r`.
    Capsule { from: P, to: P, r: f32 },
}

pub use reyvec_frame::{
    Cue, GameEvent, LightKind, PlayerView, Scene, SceneLight, SceneObject, ScenePart, ScriptInfo,
};

/// Готовые формы фигур: одна форма нарезается на треугольники один раз за работу
/// программы, сколько бы раз файл ни сохраняли.
#[derive(Debug, Default)]
pub struct ShapeCache {
    shapes: HashMap<String, ShapeId>,
    /// Рисунки SVG и файлы Motif (5.5) по пути, размеру и времени изменения файла.
    svgs: HashMap<String, Arc<SvgDrawing>>,
    motifs: HashMap<String, Arc<MorphFile>>,
    /// Персонажи из листов кадров (Дм.1в) по пути, размеру и времени изменения файла.
    sprites: HashMap<String, Arc<sprite::SpriteSet>>,
    /// Ключи, которые спросил последний построенный мир ([`SceneWorld::new`]): всё
    /// остальное можно выбросить ([`Self::release_unused`], 5.5б).
    used: HashSet<String>,
}

/// Что выброшено из библиотеки ([`ShapeCache::release_unused`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Released {
    /// Фигур (вместе с уровнями детализации).
    pub shapes: usize,
    /// Рисунков SVG и файлов Motif.
    pub files: usize,
}

impl ShapeCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Сколько разных форм уже в библиотеке.
    pub fn len(&self) -> usize {
        self.shapes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    /// Ключи готовых форм: загрузчику в фоне, чтобы не резать их снова
    /// ([`SceneFile::prepare`]).
    pub fn keys(&self) -> HashSet<String> {
        self.shapes
            .keys()
            .chain(self.svgs.keys())
            .chain(self.motifs.keys())
            .cloned()
            .collect()
    }

    /// Сколько разных рисунков SVG и файлов Motif уже загружено.
    pub fn files(&self) -> usize {
        self.svgs.len() + self.motifs.len()
    }

    /// Начало постройки мира: отметки «нужно» сбрасываются, мир ставит их заново.
    pub(crate) fn begin_use(&mut self) {
        self.used.clear();
    }

    /// Отметка: форма или файл с ключом `key` нужны строящемуся миру.
    pub(crate) fn sprite(&self, key: &str) -> Option<Arc<sprite::SpriteSet>> {
        self.sprites.get(key).cloned()
    }

    pub(crate) fn keep_sprite(&mut self, key: String, set: Arc<sprite::SpriteSet>) {
        self.sprites.insert(key, set);
    }

    pub(crate) fn mark_used(&mut self, key: &str) {
        if !self.used.contains(key) {
            self.used.insert(key.to_owned());
        }
    }

    /// Удаляет из кэша и из `library` формы, рисунки и файлы Motif, которые не спросил
    /// последний построенный мир. Звать после того, как этот мир принят (стал рисоваться):
    /// пока рисуется старый мир, его формы нужны. Если постройка не удалась, отметки
    /// неполные — тогда не звать, а дождаться следующего удачного мира.
    pub fn release_unused(&mut self, library: &mut ShapeLibrary) -> Released {
        let mut released = Released::default();
        let used = &self.used;
        self.shapes.retain(|key, id| {
            let keep = used.contains(key);
            if !keep {
                released.shapes += library.remove(*id);
            }
            keep
        });
        self.svgs.retain(|key, drawing| {
            let keep = used.contains(key);
            if !keep {
                released.files += 1;
                released.shapes += drawing.shapes().map(|id| library.remove(id)).sum::<usize>();
            }
            keep
        });
        self.motifs.retain(|key, file| {
            let keep = used.contains(key);
            if !keep {
                released.files += 1;
                released.shapes += file.shape_ids().map(|id| library.remove(id)).sum::<usize>();
            }
            keep
        });
        self.sprites.retain(|key, _| {
            let keep = used.contains(key);
            if !keep {
                released.files += 1;
            }
            keep
        });
        if released != Released::default() {
            tracing::info!(
                "Сцена: выброшено ненужное — {} фигур, {} файлов",
                released.shapes,
                released.files
            );
        }
        released
    }
}

/// Файл сцены, разобранный в фоне, с уже нарезанными новыми формами (этап 5.4). Потоку
/// кадра остаётся положить формы в набор и построить мир ([`Self::finish`]).
pub struct PreparedScene {
    file: SceneFile,
    batch: ShapeBatch,
    /// Ключ формы и её номер в пачке.
    keys: Vec<(String, ShapeId)>,
    svgs: Vec<(String, SvgDrawing)>,
    motifs: Vec<(String, MorphFile)>,
}

impl PreparedScene {
    /// Сколько новых форм нарезано.
    pub fn new_shapes(&self) -> usize {
        self.batch.len()
    }

    /// Сколько рисунков SVG и файлов Motif прочитано.
    pub fn new_files(&self) -> usize {
        self.svgs.len() + self.motifs.len()
    }

    /// Кладёт нарезанные формы в `library` и строит мир сцены. Резать уже нечего:
    /// все формы найдутся в `cache` (кроме тех, что разбить не удалось — тогда ошибка
    /// та же, что у [`SceneWorld::new`]).
    pub fn finish(
        self,
        library: &mut ShapeLibrary,
        cache: &mut ShapeCache,
    ) -> Result<SceneWorld, SceneError> {
        use std::collections::hash_map::Entry;
        let first = library.append(self.batch);
        // Если такую форму успели положить раньше (сцену сохранили дважды подряд),
        // лишняя копия сразу удаляется.
        for (key, id) in self.keys {
            let id = id.offset(first);
            match cache.shapes.entry(key) {
                Entry::Occupied(_) => _ = library.remove(id),
                Entry::Vacant(v) => _ = v.insert(id),
            }
        }
        for (key, mut drawing) in self.svgs {
            drawing.offset_shapes(first);
            match cache.svgs.entry(key) {
                Entry::Occupied(_) => drawing.shapes().for_each(|id| _ = library.remove(id)),
                Entry::Vacant(v) => _ = v.insert(Arc::new(drawing)),
            }
        }
        for (key, mut motif) in self.motifs {
            motif.offset_shapes(first);
            match cache.motifs.entry(key) {
                Entry::Occupied(_) => motif.shape_ids().for_each(|id| _ = library.remove(id)),
                Entry::Vacant(v) => _ = v.insert(Arc::new(motif)),
            }
        }
        SceneWorld::new(&self.file, library, cache)
    }
}

impl SceneFile {
    fn check_actions(&self) -> Result<(), String> {
        let n = reyvec_game::GAME_ACTIONS;
        if self.actions.len() > n {
            return Err(format!(
                "actions: своих действий {}, а можно до {n}",
                self.actions.len()
            ));
        }
        for (i, a) in self.actions.iter().enumerate() {
            let name = a.name.trim();
            if name.is_empty() || name.chars().count() > 32 || name != a.name {
                return Err(format!(
                    "actions, действие {}: имя «{}» — нужно от 1 до 32 знаков без пробелов по краям",
                    i + 1,
                    a.name
                ));
            }
            if reyvec_game::Action::parse(name).is_some() {
                return Err(format!(
                    "actions: «{name}» — уже встроенное действие, своё назови иначе"
                ));
            }
            if self.actions[..i].iter().any(|b| b.name == a.name) {
                return Err(format!("actions: действие «{name}» повторяется"));
            }
            if a.keys.len() > 4 {
                return Err(format!("actions, «{name}»: клавиш можно до 4"));
            }
        }
        Ok(())
    }

    /// Имена действий для скриптов: свои действия игры, потом встроенные.
    pub fn action_names(&self) -> Vec<String> {
        self.actions
            .iter()
            .map(|a| a.name.clone())
            .chain(reyvec_game::Action::ALL.iter().map(|a| a.key().to_owned()))
            .collect()
    }

    /// Тяжёлая часть загрузки, которой не нужен набор фигур: разбор текста, проверка и
    /// нарезка форм, которых нет среди `known` ([`ShapeCache::keys`]). Годится для
    /// фонового потока; потом [`PreparedScene::finish`] в потоке кадра.
    pub fn prepare(
        text: &str,
        dir: Option<&Path>,
        tessellator: Tessellator,
        known: &HashSet<String>,
    ) -> Result<PreparedScene, SceneError> {
        let file = Self::parse_in(text, dir)?;
        let mut batch = ShapeBatch::new(tessellator);
        let mut keys = Vec::new();
        let mut svgs = Vec::new();
        let mut motifs = Vec::new();
        let mut seen = HashSet::new();
        fn walk(node: &NodeDesc, f: &mut dyn FnMut(&NodeDesc)) {
            f(node);
            for child in &node.children {
                walk(child, f);
            }
        }
        // Что не удалось (нет файла, не разбилась форма), не страшно: `finish` попробует
        // ещё раз и скажет, где ошибка.
        let mut units = !file.water.is_empty();
        for node in NodeDesc::all(&file) {
            walk(&node, &mut |n| {
                units |= needs_units(n);
                let tiles = n
                    .tiles
                    .as_ref()
                    .and_then(|t| t.build().ok())
                    .map(|level| level.shapes)
                    .unwrap_or_default();
                // У манекена ещё квадрат обломков (6.10): в том же порядке, что и при
                // постройке мира (до фигур манекена).
                let debris: Vec<ShapeDesc> = n.dummy.map(|_| debris_square()).into_iter().collect();
                for shape in debris
                    .iter()
                    .chain(&n.shapes)
                    .chain(&tiles)
                    .chain(&n.strike)
                {
                    let (key, path, stroke) = shape.geometry();
                    if known.contains(&key) || !seen.insert(key.clone()) {
                        continue;
                    }
                    if let Ok(id) = batch.add(white_shape(path, stroke)) {
                        keys.push((key, id));
                    }
                }
                for p in &n.pictures {
                    let Ok(f) = assets::picture_file(file.dir.as_deref(), p) else {
                        continue;
                    };
                    if known.contains(&f.key) || !seen.insert(f.key.clone()) {
                        continue;
                    }
                    if let Ok(d) = assets::load_picture(&f, p.height, &mut batch) {
                        svgs.push((f.key, d));
                    }
                }
                for m in &n.morphs {
                    let Ok(f) = assets::motif_file(file.dir.as_deref(), m) else {
                        continue;
                    };
                    if known.contains(&f.key) || !seen.insert(f.key.clone()) {
                        continue;
                    }
                    if let Ok(motif) = assets::load_motif(&f, &mut batch) {
                        motifs.push((f.key, motif));
                    }
                }
            });
        }
        // Единичные фигуры — после всех, как при сборке мира.
        if units {
            for shape in unit_shapes() {
                let (key, path, stroke) = shape.geometry();
                if known.contains(&key) || !seen.insert(key.clone()) {
                    continue;
                }
                if let Ok(id) = batch.add(white_shape(path, stroke)) {
                    keys.push((key, id));
                }
            }
        }
        Ok(PreparedScene {
            file,
            batch,
            keys,
            svgs,
            motifs,
        })
    }

    /// Как [`Self::parse`], но для файла из папки `dir`: от неё считаются пути к
    /// рисункам (5.5).
    pub fn parse_in(text: &str, dir: Option<&Path>) -> Result<Self, SceneError> {
        let mut file = Self::read(text)?;
        upgrade::level(&mut file)?;
        file.dir = dir.map(Path::to_path_buf);
        prefab::expand_all(&mut file.nodes, dir)?;
        tiles::lay_kits(&mut file.nodes, dir).map_err(SceneError::new)?;
        file.check()?;
        Ok(file)
    }

    /// Читает и проверяет текст файла сцены. Готовые детали (`part`) здесь не читаются:
    /// для них нужна папка сцены ([`SceneFile::parse_in`]).
    pub fn parse(text: &str) -> Result<Self, SceneError> {
        let mut file = Self::read(text)?;
        upgrade::level(&mut file)?;
        prefab::expand_all(&mut file.nodes, None)?;
        tiles::lay_kits(&mut file.nodes, None).map_err(SceneError::new)?;
        file.check()?;
        Ok(file)
    }

    /// Только читает текст, без деталей и проверки.
    fn read(text: &str) -> Result<Self, SceneError> {
        // Блокнот Windows может записать в начало файла отметку UTF-8 (BOM).
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let options = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
        let file: SceneFile = options.from_str(text).map_err(|e| SceneError {
            line: Some(e.span.start.line),
            col: Some(e.span.start.col),
            message: russian(&e.code),
        })?;
        Ok(file)
    }

    /// Акустика уровня из поля `acoustics` (нет поля — открытое место).
    pub fn acoustics(&self) -> Result<reyvec_frame::Acoustics, String> {
        self.acoustics
            .as_ref()
            .map_or(Ok(reyvec_frame::Acoustics::OPEN), |a| a.resolve())
    }

    fn check(&self) -> Result<(), SceneError> {
        self.check_actions().map_err(SceneError::new)?;
        self.acoustics()
            .map_err(|e| SceneError::new(format!("acoustics: {e}")))?;
        // Зоны с акустикой (Зф.2): имена заготовок известны.
        fn zone_sounds(nodes: &[NodeDesc]) -> Result<(), SceneError> {
            for n in nodes {
                if let Some(a) = n.zone.as_ref().and_then(|z| z.acoustics.as_ref()) {
                    a.resolve().map_err(|e| {
                        SceneError::new(format!("предмет «{}», zone.acoustics: {e}", n.name))
                    })?;
                }
                zone_sounds(&n.children)?;
            }
            Ok(())
        }
        zone_sounds(&self.nodes)?;
        if self.format != FORMAT {
            return Err(SceneError::new(format!(
                "format: «{}», а нужно \"{FORMAT}\"",
                self.format
            )));
        }
        if self.version != VERSION {
            return Err(SceneError::new(format!(
                "version: {} — эта версия движка понимает только версию {VERSION}",
                self.version
            )));
        }
        // Слои столкновений (9.6а): имена слоёв предметов известны.
        let layers = Layers::of(&self.collision).map_err(SceneError::new)?;
        fn unknown<'a>(nodes: &'a [NodeDesc], layers: &Layers) -> Option<(&'a str, &'a str)> {
            nodes.iter().find_map(|n| {
                n.layer
                    .as_deref()
                    .filter(|l| layers.bit(l).is_none())
                    .map(|l| (n.name.as_str(), l))
                    .or_else(|| unknown(&n.children, layers))
            })
        }
        if let Some((node, l)) = unknown(&self.nodes, &layers) {
            return Err(SceneError::new(format!(
                "предмет «{node}»: слоя столкновений «{l}» нет — назови его в collision или \
                 возьми встроенный (уровень, герой, враг, тело)"
            )));
        }
        let nodes: usize = self
            .nodes
            .iter()
            .map(|n| n.count(&|n| n.lights.len()))
            .sum();
        let lights = self.lights.len() + nodes;
        if lights > MAX_SCENE_LIGHTS {
            return Err(SceneError::new(format!(
                "источников света {lights}, а в сцене можно не больше {MAX_SCENE_LIGHTS}"
            )));
        }
        let nodes: usize = self
            .nodes
            .iter()
            .map(|n| n.count(&|n| n.objects.len()))
            .sum();
        let objects = self.objects.len() + nodes;
        if objects > MAX_SCENE_OBJECTS {
            return Err(SceneError::new(format!(
                "SDF-объектов {objects}, а в сцене можно не больше {MAX_SCENE_OBJECTS}"
            )));
        }
        // Частей у одного объекта не больше, чем видеокарта берёт за кадр на все объекты.
        let parts_of = |os: &[ObjectDesc]| os.iter().map(|o| o.parts.len()).max().unwrap_or(0);
        let parts: usize = parts_of(&self.objects).max(
            self.nodes
                .iter()
                .map(|n| n.count_max(&|n| parts_of(&n.objects)))
                .max()
                .unwrap_or(0),
        );
        if parts > MAX_PARTS {
            return Err(SceneError::new(format!(
                "частей у SDF-объекта {parts}, а видеокарта берёт за кадр не больше {MAX_PARTS}"
            )));
        }
        for (i, layer) in self.layers.iter().enumerate() {
            let at = || layer_name(i, &layer.name);
            if !(0.0..=1.0).contains(&layer.opacity) {
                return Err(SceneError::new(format!(
                    "{}: opacity {} — нужно от 0 до 1",
                    at(),
                    layer.opacity
                )));
            }
            for (j, shape) in layer.shapes.iter().enumerate() {
                shape
                    .check()
                    .map_err(|m| SceneError::new(format!("{}, фигура {}: {m}", at(), j + 1)))?;
            }
        }
        for (i, light) in self.lights.iter().enumerate() {
            light
                .check()
                .map_err(|m| SceneError::new(format!("источник света {}: {m}", i + 1)))?;
        }
        for (i, object) in self.objects.iter().enumerate() {
            object
                .check()
                .map_err(|m| SceneError::new(format!("{}: {m}", object_name(i, &object.name))))?;
        }
        for (i, node) in self.nodes.iter().enumerate() {
            node.check(&format!("предмет {}", i + 1))?;
            if node.player.is_none() {
                node.no_bones(&format!("предмет {}", i + 1))?;
            }
        }
        let players = self.nodes.iter().filter(|n| n.player.is_some()).count();
        if players > MAX_HEROES {
            return Err(SceneError::new(format!(
                "player задан у {players} предметов, а героев в сцене можно до {MAX_HEROES}"
            )));
        }
        let starts = self.nodes.iter().filter(|n| n.start).count();
        if starts > 1 {
            return Err(SceneError::new(format!(
                "start задан у {starts} предметов, а точка появления в сцене одна"
            )));
        }
        Ok(())
    }

    /// Превращает описание в сцену для рисования: строит мир сцены ([`SceneWorld`]),
    /// один раз прогоняет его системы и берёт снимок. Новые формы добавляются в `library`
    /// (там они нарезаются на треугольники), уже знакомые берутся из `cache`.
    pub fn build(
        &self,
        library: &mut ShapeLibrary,
        cache: &mut ShapeCache,
    ) -> Result<WorldFrame, SceneError> {
        let mut world = SceneWorld::new(self, library, cache)?;
        world.update();
        Ok(world.snapshot())
    }
}

fn layer_name(i: usize, name: &str) -> String {
    if name.is_empty() {
        format!("слой {}", i + 1)
    } else {
        format!("слой {} «{name}»", i + 1)
    }
}

fn object_name(i: usize, name: &str) -> String {
    if name.is_empty() {
        format!("SDF-объект {}", i + 1)
    } else {
        format!("SDF-объект {} «{name}»", i + 1)
    }
}

fn check_point(what: &str, p: P) -> Result<(), String> {
    if p.0.is_finite() && p.1.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD {
        Ok(())
    } else {
        Err(format!(
            "{what} ({}, {}) — координаты должны быть от −{MAX_COORD} до {MAX_COORD}",
            p.0, p.1
        ))
    }
}

/// Квадрат обломков (6.10): белый, 1 на 1, цвет и размер — у каждого обломка свои.
/// Отрезок 1×1, круг диаметром 1 и треугольник: из них рисуются нитки сочленений, мягкие
/// тела, вода и снаряды скриптов (`units` при сборке мира).
pub(crate) fn unit_shapes() -> [ShapeDesc; 3] {
    let white = Hex(Color::WHITE);
    [
        ShapeDesc::Rect {
            at: (0.0, 0.0),
            size: (1.0, 1.0),
            angle: 0.0,
            corner: 0.0,
            color: white,
            stroke: None,
            solid: false,
            oneway: false,
        },
        ShapeDesc::Circle {
            at: (0.0, 0.0),
            r: 0.5,
            color: white,
            stroke: None,
            solid: false,
            oneway: false,
        },
        ShapeDesc::Polygon {
            points: vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)],
            at: (0.0, 0.0),
            angle: 0.0,
            color: white,
            stroke: None,
            solid: false,
            oneway: false,
        },
    ]
}

/// Нужны ли предмету единичные фигуры ([`unit_shapes`]): нитки, мягкое тело, скрипт.
pub(crate) fn needs_units(n: &NodeDesc) -> bool {
    n.soft.is_some()
        || n.joints.iter().any(|j| j.line.is_some())
        || n.behaviour_list().is_ok_and(|l| !l.is_empty())
}

pub(crate) fn debris_square() -> ShapeDesc {
    ShapeDesc::Rect {
        at: (0.0, 0.0),
        size: (1.0, 1.0),
        angle: 0.0,
        corner: 0.12,
        color: Hex(Color::WHITE),
        stroke: None,
        solid: false,
        oneway: false,
    }
}

fn check_size(what: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v > 0.0 && v <= MAX_COORD {
        Ok(())
    } else {
        Err(format!(
            "{what} {v} — нужно больше 0 и не больше {MAX_COORD}"
        ))
    }
}

fn check_period(period: f64) -> Result<(), String> {
    if period.is_finite() && (0.01..=3600.0).contains(&period) {
        Ok(())
    } else {
        Err(format!("period {period} — нужно от 0.01 до 3600 секунд"))
    }
}

fn check_stroke(stroke: Option<f64>) -> Result<(), String> {
    stroke.map_or(Ok(()), |w| check_size("stroke", w))
}

impl ShapeDesc {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Rect {
                at,
                size,
                corner,
                stroke,
                ..
            } => {
                check_point("at", *at)?;
                check_size("ширина size", size.0)?;
                check_size("высота size", size.1)?;
                if !(corner.is_finite() && *corner >= 0.0) {
                    return Err(format!("corner {corner} — нужно 0 или больше"));
                }
                check_stroke(*stroke)
            }
            Self::Circle { at, r, stroke, .. } => {
                check_point("at", *at)?;
                check_size("r", *r)?;
                check_stroke(*stroke)
            }
            Self::Polygon {
                points, at, stroke, ..
            } => {
                check_point("at", *at)?;
                if points.len() < 3 {
                    return Err(format!(
                        "у многоугольника {} точек, нужно хотя бы 3",
                        points.len()
                    ));
                }
                points.iter().try_for_each(|p| check_point("точка", *p))?;
                check_stroke(*stroke)
            }
            Self::Line {
                points, width, at, ..
            } => {
                check_point("at", *at)?;
                if points.len() < 2 {
                    return Err(format!("у линии {} точек, нужно хотя бы 2", points.len()));
                }
                points.iter().try_for_each(|p| check_point("точка", *p))?;
                check_size("width", *width)
            }
            Self::Path {
                svg,
                at,
                scale,
                stroke,
                ..
            } => {
                check_point("at", *at)?;
                check_size("scale", *scale)?;
                BezPath::from_svg(svg).map_err(|e| format!("контур svg: {e}"))?;
                check_stroke(*stroke)
            }
        }
    }

    /// Форма без места, поворота и цвета: ключ для [`ShapeCache`] и контур.
    fn geometry(&self) -> (String, BezPath, Option<f64>) {
        match self {
            Self::Rect {
                size,
                corner,
                stroke,
                ..
            } => {
                let (w, h) = *size;
                let rect = kurbo::Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0);
                let path = if *corner > 0.0 {
                    kurbo::RoundedRect::from_rect(rect, corner.min(w.min(h) / 2.0)).to_path(1e-6)
                } else {
                    rect.to_path(1e-6)
                };
                (format!("rect {w} {h} {corner} {stroke:?}"), path, *stroke)
            }
            Self::Circle { r, stroke, .. } => (
                format!("circle {r} {stroke:?}"),
                kurbo::Circle::new((0.0, 0.0), *r).to_path(1e-6),
                *stroke,
            ),
            Self::Polygon { points, stroke, .. } => {
                let mut path = polyline(points);
                path.close_path();
                (format!("polygon {points:?} {stroke:?}"), path, *stroke)
            }
            Self::Line { points, width, .. } => (
                format!("line {points:?} {width}"),
                polyline(points),
                Some(*width),
            ),
            Self::Path {
                svg, scale, stroke, ..
            } => {
                let mut path = BezPath::from_svg(svg).unwrap_or_default();
                path.apply_affine(Affine::scale(*scale));
                (format!("path {svg} {scale} {stroke:?}"), path, *stroke)
            }
        }
    }

    /// Перекрашивает фигуру (копии повтора с `colors`).
    pub(crate) fn set_color(&mut self, c: Hex) {
        match self {
            Self::Rect { color, .. }
            | Self::Circle { color, .. }
            | Self::Polygon { color, .. }
            | Self::Line { color, .. }
            | Self::Path { color, .. } => *color = c,
        }
    }

    pub(crate) fn placement(&self) -> (P, f64, Hex) {
        match self {
            Self::Rect {
                at, angle, color, ..
            }
            | Self::Polygon {
                at, angle, color, ..
            }
            | Self::Line {
                at, angle, color, ..
            }
            | Self::Path {
                at, angle, color, ..
            } => (*at, *angle, *color),
            Self::Circle { at, color, .. } => (*at, 0.0, *color),
        }
    }

    /// Твёрдая ли фигура (`solid`) и платформа ли (`oneway`).
    pub(crate) fn solid_flags(&self) -> (bool, bool) {
        match self {
            Self::Rect { solid, oneway, .. }
            | Self::Circle { solid, oneway, .. }
            | Self::Polygon { solid, oneway, .. }
            | Self::Line { solid, oneway, .. }
            | Self::Path { solid, oneway, .. } => (*solid, *oneway),
        }
    }

    /// Форма столкновения в собственных координатах фигуры (9.3): прямоугольник и
    /// круг — точно, остальное — контур, разбитый на отрезки до 2 мм от кривой.
    pub(crate) fn form(&self) -> reyvec_game::Form {
        use reyvec_game::Form;
        match self {
            Self::Rect { size, corner, .. } => Form::Box {
                half: [size.0 * 0.5, size.1 * 0.5],
                corner: *corner,
            },
            Self::Circle {
                r, stroke: None, ..
            } => Form::Ball { r: *r },
            _ => {
                let (_, path, stroke) = self.geometry();
                let (loops, open) = flatten_path(&path, 0.002);
                match stroke {
                    Some(w) => Form::Stroke {
                        lines: loops
                            .into_iter()
                            .map(|mut l| {
                                if let Some(&first) = l.first() {
                                    l.push(first);
                                }
                                l
                            })
                            .chain(open)
                            .collect(),
                        r: w * 0.5,
                    },
                    // Незамкнутый залитый контур заливка замыкает сама.
                    None => Form::Fill {
                        loops: loops
                            .into_iter()
                            .chain(open.into_iter().filter(|l| l.len() > 2))
                            .collect(),
                    },
                }
            }
        }
    }

    /// Форма фигуры в библиотеке: знакомая из `cache` или новая (нарезается здесь).
    pub(crate) fn shape_id(
        &self,
        library: &mut ShapeLibrary,
        cache: &mut ShapeCache,
    ) -> Result<ShapeId, String> {
        let (key, path, stroke) = self.geometry();
        cache.mark_used(&key);
        let id = match cache.shapes.get(&key) {
            Some(id) => *id,
            None => {
                let id = library
                    .add(white_shape(path, stroke))
                    .map_err(|e| format!("не удалось разбить на треугольники: {e}"))?;
                cache.shapes.insert(key, id);
                id
            }
        };
        Ok(id)
    }
}

/// Ломаные контура.
type Lines = Vec<Vec<[f64; 2]>>;

/// Контур кривыми → ломаные: замкнутые (без повтора первой точки) и открытые.
fn flatten_path(path: &BezPath, tolerance: f64) -> (Lines, Lines) {
    let (mut closed, mut open) = (Vec::new(), Vec::new());
    let mut cur: Vec<[f64; 2]> = Vec::new();
    kurbo::flatten(path, tolerance, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            if cur.len() > 1 {
                open.push(std::mem::take(&mut cur));
            }
            cur = vec![[p.x, p.y]];
        }
        kurbo::PathEl::LineTo(p) => cur.push([p.x, p.y]),
        kurbo::PathEl::ClosePath => {
            if cur.len() > 2 {
                closed.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        _ => {}
    });
    if cur.len() > 1 {
        open.push(cur);
    }
    (closed, open)
}

/// Форма фигуры сцены: белая (цвет даёт оттенок экземпляра), обводка с круглыми
/// концами и углами.
/// Белая форма по ключу: нарезается один раз, повторный запрос берёт готовую.
pub(crate) fn cached_white_shape(
    library: &mut ShapeLibrary,
    cache: &mut ShapeCache,
    key: String,
    path: impl FnOnce() -> BezPath,
    stroke: Option<f64>,
) -> Result<ShapeId, String> {
    cache.mark_used(&key);
    if let Some(id) = cache.shapes.get(&key) {
        return Ok(*id);
    }
    let id = library
        .add(white_shape(path(), stroke))
        .map_err(|e| format!("не удалось разбить на треугольники: {e}"))?;
    cache.shapes.insert(key, id);
    Ok(id)
}

pub(crate) fn white_shape(path: BezPath, stroke: Option<f64>) -> Shape {
    match stroke {
        Some(w) => Shape::stroke(
            path,
            Stroke::new(w)
                .with_cap(LineCap::Round)
                .with_join(LineJoin::Round),
            Color::WHITE,
        ),
        None => Shape::fill(path, Color::WHITE),
    }
}

fn polyline(points: &[P]) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(*p);
        } else {
            path.line_to(*p);
        }
    }
    path
}

fn check_light_numbers(power: f32, reach: f32, size: f32) -> Result<(), String> {
    if !(power.is_finite() && (0.0..=100.0).contains(&power)) {
        return Err(format!("power {power} — нужно от 0 до 100"));
    }
    check_size("reach", f64::from(reach))?;
    if !(size.is_finite() && (0.0..=10.0).contains(&size)) {
        return Err(format!("size {size} — нужно от 0 до 10"));
    }
    Ok(())
}

fn f2(p: P) -> [f32; 2] {
    [p.0 as f32, p.1 as f32]
}

fn light_color(color: Hex, power: f32) -> [f32; 3] {
    let c = color.0;
    [c.r * power, c.g * power, c.b * power]
}

impl LightDesc {
    fn check(&self) -> Result<(), String> {
        match self {
            Self::Point {
                at,
                color: _,
                power,
                reach,
                size,
            } => {
                check_point("at", *at)?;
                check_light_numbers(*power, *reach, *size)
            }
            Self::Tube {
                from,
                to,
                color: _,
                power,
                reach,
                size,
            } => {
                check_point("from", *from)?;
                check_point("to", *to)?;
                check_light_numbers(*power, *reach, *size)
            }
            Self::Sun {
                from,
                color: _,
                power,
                reach,
                size,
            } => {
                check_point("from", *from)?;
                if from.0.hypot(from.1) < 1e-6 {
                    return Err(
                        "from (0, 0) — нужно направление на солнце, например (-1, 1)".into(),
                    );
                }
                check_light_numbers(*power, *reach, *size)
            }
        }
    }

    pub(crate) fn build(&self) -> SceneLight {
        match *self {
            Self::Point {
                at,
                color,
                power,
                reach,
                size,
            } => SceneLight {
                kind: LightKind::Local,
                a: f2(at),
                b: f2(at),
                color: light_color(color, power),
                reach,
                softness: size,
            },
            Self::Tube {
                from,
                to,
                color,
                power,
                reach,
                size,
            } => SceneLight {
                kind: LightKind::Local,
                a: f2(from),
                b: f2(to),
                color: light_color(color, power),
                reach,
                softness: size,
            },
            Self::Sun {
                from,
                color,
                power,
                reach,
                size,
            } => {
                let len = from.0.hypot(from.1).max(1e-6);
                SceneLight {
                    kind: LightKind::Directional,
                    a: [(from.0 / len) as f32, (from.1 / len) as f32],
                    b: [0.0, 0.0],
                    color: light_color(color, power),
                    reach,
                    softness: size,
                }
            }
        }
    }
}

impl ObjectDesc {
    fn check(&self) -> Result<(), String> {
        if self.parts.is_empty() {
            return Err("нет частей (parts)".into());
        }
        for part in &self.parts {
            let (points, r) = match *part {
                PartDesc::Circle { at, r } => (vec![at], r),
                PartDesc::Capsule { from, to, r } => (vec![from, to], r),
            };
            points.iter().try_for_each(|p| check_point("часть", *p))?;
            check_size("r", f64::from(r))?;
        }
        if !(self.blend.is_finite() && (0.0..=10.0).contains(&self.blend)) {
            return Err(format!("blend {} — нужно от 0 до 10", self.blend));
        }
        if !(self.power.is_finite() && (0.0..=100.0).contains(&self.power)) {
            return Err(format!("power {} — нужно от 0 до 100", self.power));
        }
        Ok(())
    }

    pub(crate) fn build(&self) -> SceneObject {
        let c = self.color.0;
        let p = self.power;
        SceneObject {
            parts: self
                .parts
                .iter()
                .map(|part| match *part {
                    PartDesc::Circle { at, r } => ScenePart {
                        a: f2(at),
                        b: f2(at),
                        r,
                    },
                    PartDesc::Capsule { from, to, r } => ScenePart {
                        a: f2(from),
                        b: f2(to),
                        r,
                    },
                })
                .collect(),
            k: self.blend,
            color: [c.r * p, c.g * p, c.b * p, c.a],
            glow: self.glow,
            shadow: self.shadow,
        }
    }
}

/// Ошибка разбора RON по-русски.
fn russian(e: &ron::Error) -> String {
    use ron::Error as E;
    let list = |names: &[&str]| {
        names
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match e {
        E::Message(m) => m.clone(),
        E::Eof => "файл кончился раньше времени: не хватает закрывающей скобки?".into(),
        E::ExpectedArray => "здесь нужен список в квадратных скобках `[ ... ]`".into(),
        E::ExpectedArrayEnd => "здесь нужна `]` (или запятая между элементами)".into(),
        E::ExpectedComma => "не хватает запятой".into(),
        E::ExpectedFloat | E::ExpectedInteger => "здесь нужно число".into(),
        E::ExpectedString | E::ExpectedStringEnd => {
            "здесь нужна строка в кавычках, например \"#ffcc88\"".into()
        }
        E::ExpectedStructLike | E::ExpectedNamedStructLike(_) => {
            "здесь нужны круглые скобки `( ... )`".into()
        }
        E::ExpectedStructLikeEnd => "здесь нужна `)` (или запятая между полями)".into(),
        E::ExpectedIdentifier => "здесь нужно имя поля или вида, например `at` или `Rect`".into(),
        E::ExpectedDifferentLength { expected, found } => {
            format!("нужно {expected}, а здесь {found} чисел")
        }
        E::NoSuchEnumVariant {
            expected, found, ..
        } => format!("«{found}»: такого нет, можно {}", list(expected)),
        E::NoSuchStructField {
            expected, found, ..
        } => format!("поле «{found}»: такого нет, можно {}", list(expected)),
        E::MissingStructField { field, outer } => match outer {
            Some(o) => format!("у {o} не хватает поля `{field}`"),
            None => format!("не хватает поля `{field}`"),
        },
        E::DuplicateStructField { field, .. } => format!("поле `{field}` записано дважды"),
        E::UnexpectedChar(c) => format!("лишний знак «{c}»"),
        E::UnclosedBlockComment => "комментарий /* не закрыт */".into(),
        E::TrailingCharacters => "после конца сцены ещё что-то написано".into(),
        E::InvalidValueForType { expected, found } => {
            format!("нужно {expected}, а здесь {found}")
        }
        other => other.to_string(),
    }
}

/// Следит за файлом сцены: после сохранения [`SceneWatcher::poll`] отдаёт новый текст.
///
/// Следим за папкой, а не за самим файлом: многие редакторы сохраняют через новый файл и
/// переименование, и слежка за старым файлом при этом теряется. Сохранение часто идёт
/// несколькими записями подряд, поэтому текст читается, когда записи стихли на
/// [`SceneWatcher::QUIET`].
pub struct SceneWatcher {
    path: PathBuf,
    _watcher: notify::RecommendedWatcher,
    events: Receiver<()>,
    pending: Option<Instant>,
}

impl SceneWatcher {
    /// Сколько ждать тишины после последней записи в файл.
    pub const QUIET: Duration = Duration::from_millis(120);

    pub fn new(path: &Path) -> Result<Self, notify::Error> {
        Self::watch(path, false)
    }

    /// То же для файла сцены «3D» (8.14): сохранение модели glTF (`.glb`, `.gltf`,
    /// `.bin`) или модели форм (`.shape.ron`, М.0) в его папке или вложенных папках тоже
    /// считается сохранением сцены — сцена перечитывается вместе с моделями. Так же —
    /// черновик модели, открытой в IsoClay (`.live`, С.3б): правка видна до сохранения.
    pub fn with_models(path: &Path) -> Result<Self, notify::Error> {
        Self::watch(path, true)
    }

    fn watch(path: &Path, models: bool) -> Result<Self, notify::Error> {
        use notify::Watcher as _;

        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = path.file_name().map(ToOwned::to_owned);
        let (tx, rx) = channel();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                // Черновик модели, открытой в IsoClay (С.3б): правка, появление и
                // удаление (IsoClay сохранил или закрыл модель) — всё перечитывается.
                let live = |p: &Path| {
                    models
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(reyvec_sdf::model_live::is_live_file)
                };
                if event.kind.is_remove() && event.paths.iter().any(|p| live(p)) {
                    let _ = tx.send(());
                    return;
                }
                if !(event.kind.is_modify() || event.kind.is_create()) {
                    return;
                }
                let model = |p: &Path| {
                    models
                        && (p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                            ["glb", "gltf", "bin"].contains(&e.to_lowercase().as_str())
                        }) || p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                            reyvec_sdf::shape_model::is_model_file(n)
                                || reyvec_sdf::recipe::is_recipe_file(n)
                                // Набор блоков (Кб.4): правка правил перестраивает уровень.
                                || reyvec_space::space_file::is_kit_file(n)
                                // Кисть мира (Кс.2): правка правил перезаполняет зоны.
                                || reyvec_space::brush::is_brush_file(n)
                        }))
                };
                // Готовые детали (9.11б) из папки `parts` рядом со сценой.
                let part = |p: &Path| {
                    p.extension()
                        .is_some_and(|e| e == ext::PART || e == ext::OLD)
                        && p.parent()
                            .and_then(Path::file_name)
                            .is_some_and(|d| d == "parts")
                };
                // Набор тайлов 2D (Кб.10) — тот же `.rkit`, что у блоков 3D.
                let kit = |p: &Path| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(reyvec_blocks::is_kit_file)
                };
                // Файлы поз (9.13а) где угодно рядом со сценой.
                let anim = |p: &Path| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(ext::is_anim_file)
                };
                if event.paths.iter().any(|p| {
                    p.file_name().map(ToOwned::to_owned) == name
                        || model(p)
                        || live(p)
                        || part(p)
                        || anim(p)
                        || kit(p)
                }) {
                    let _ = tx.send(());
                }
            })?;
        // Вложенные папки — для моделей и для папки деталей `parts`.
        watcher.watch(&dir, notify::RecursiveMode::Recursive)?;
        tracing::info!(
            "Слежу за файлом сцены {}: после сохранения сцена обновится сама",
            path.display()
        );
        Ok(Self {
            path,
            _watcher: watcher,
            events: rx,
            pending: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Новый текст файла, если его сохранили и записи стихли. Ошибка чтения тоже
    /// приходит сюда (её стоит показать человеку).
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let now = Instant::now();
        while self.events.try_recv().is_ok() {
            self.pending = Some(now);
        }
        let since = self.pending?;
        if now.duration_since(since) < Self::QUIET {
            return None;
        }
        self.pending = None;
        Some(
            std::fs::read_to_string(&self.path)
                .map_err(|e| format!("не прочитать {}: {e}", self.path.display())),
        )
    }
}

pub mod abilities;
mod assets;
pub mod bridge;

/// Окончания файлов мира игры (внутри — RON). Старое окончание `.ron` движок тоже
/// читает; по путям, записанным в файлах явно (`part:`, `file:`, `space:`), файл
/// открывается с любым окончанием.
pub mod ext {
    use std::path::Path;

    /// Сцена 2D: `first-room.rscene`.
    pub const SCENE: &str = "rscene";
    /// Уровень (объём и листы): `door-room.rlevel`.
    pub const LEVEL: &str = "rlevel";
    /// Готовая деталь из папки `parts`: `box.rpart`.
    pub const PART: &str = "rpart";
    /// Позы героя: `hero.ranim`.
    pub const ANIM: &str = "ranim";
    /// Прежнее окончание файла поз.
    pub const OLD_ANIM: &str = ".anim.ron";
    /// Прежнее окончание остальных файлов.
    pub const OLD: &str = "ron";
    /// Таблица данных: `eda.rtable`.
    pub use reyvec_data::EXT as TABLE;

    fn ends(path: &Path, ext: &str) -> bool {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext) || e.eq_ignore_ascii_case(OLD))
    }

    /// Файл с таким именем — сцена 2D (новое окончание или старое).
    pub fn is_scene_file(path: &Path) -> bool {
        ends(path, SCENE)
    }

    /// Файл с таким именем — уровень (новое окончание или старое).
    pub fn is_level_file(path: &Path) -> bool {
        ends(path, LEVEL)
    }

    /// Файл с таким именем — позы героя (`*.ranim` или старое `*.anim.ron`).
    pub fn is_anim_file(name: &str) -> bool {
        let name = name.to_lowercase();
        name.ends_with(".ranim") || name.ends_with(OLD_ANIM)
    }
}
mod game2d;
mod game3d;
mod game_save;
mod game_view;
mod level_game;
mod loader;
mod logic;
mod physics_desc;
mod prefab;
/// Редактор сохранений (Пв.4).
pub mod save_edit;
pub use assets::{MorphDesc, MorphTrack, PictureDesc};
pub use game_view::{
    BossView, GameActionDesc, GameView, SpotView, TalkerView, TargetView, Travel, WorldFrame,
};
pub use physics_desc::{
    JointKindDesc, JointOn, JointSpec, JointTo, LineDesc, MotorDesc, PinDesc, RepeatDesc,
    SoftShapeDesc, SoftSpec, SpawnDesc,
};
/// Хранилище файлов игры (Ар.4а): хозяин передаёт его фоновому чтению сцены.
pub use reyvec_assets::Assets;
use reyvec_motif::MorphFile;
use reyvec_svg::SvgDrawing;
pub mod bots;
/// Прогон экономики (Иг.5): рынок по таблицам «Данных» без графики.
/// Документы в мире (Сц.6): ключи памяти открытого документа.
pub mod documents {
    pub use crate::world::documents::{BACK, ID, KIND, LINKS, TEXT, TITLE};
}
pub use reyvec_data::crafting;
pub use reyvec_data::economy;
pub use reyvec_data::factions;
pub use reyvec_data::progression;
pub use reyvec_data::residents;
pub use reyvec_data::town_day;
pub use reyvec_data::town_life;
pub use reyvec_data::town_talk;
/// Способности героя (Иг.2): таблица и записи памяти с маной.
pub mod skills {
    pub use crate::world::skills::{MANA, MANA_MAX};
    pub use reyvec_data::skills::*;
}
pub mod floor;
pub mod nav3d;
pub mod passage;
pub mod repeat;
pub mod replay;
pub mod space_flow;
pub mod space_logic;
pub mod space_physics;
pub mod sprite;
mod tiles;
pub mod upgrade;
mod world;
mod world_file;
pub mod world_map;
pub use game_save::{GAME_SAVE_FORMAT, GAME_SAVE_VERSION, GameSave, Levels};
pub use game2d::{Accepted, Game2d, PlayInput, PlayScript, PlayStep, SceneLoadTime};
pub use game3d::{Game3d, shoulder_eye};
pub use level_game::Game;
pub use loader::{LoadJob, LoadResult, Loaded, Loader};
pub use logic::{STEP, SceneLogic, TIME_SCALE};
/// Предметы проекта (Жн.2): вид строки и имена записей памяти, для окна «Вещи».
pub use reyvec_data::items as reyvec_data_items;
/// Игровые системы (этап 6): ввод и контроллер персонажа.
pub use reyvec_game as game;
/// Сюжет (Сю.7): общий сюжет мира, реплика на экране и ответы игрока.
pub use reyvec_script::{Answer, Heard, Screen, SharedStory, StoryHost, lock_story};
/// Сюжет данными (решение 0023): журнал заданий, сохранение.
pub use reyvec_story as story;
pub use tiles::TilesDesc;
pub use world::{
    BodyState, Button, Carry, Checkpoint, Counter, DebugCommand, DirectorState, Door, Dynamic,
    GlobalPlacement, HeroCarry, HeroState, Hidden, ItemState, LightSource, Motion, Mover,
    Placement, Pointer, Props, SAVE_FORMAT, SAVE_VERSION, STATION_HERE, SaveId, SaveKey, SaveState,
    SceneDebug, SceneTime, SceneWorld, SdfShape, ShapeMail, SheetLink, SignalNote, SvgPicture,
    VectorShape, station_key,
};
pub use world_file::{MAX_SHEETS, SheetEntry, WORLD_FORMAT, WORLD_VERSION, WorldFile};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_bridge;
#[cfg(test)]
mod tests_catalog;
#[cfg(test)]
mod tests_combat_table;
#[cfg(test)]
mod tests_craft;
#[cfg(test)]
mod tests_director;
#[cfg(test)]
mod tests_levelup;
#[cfg(test)]
mod tests_logic;
#[cfg(test)]
mod tests_matter;
#[cfg(test)]
mod tests_phys;
#[cfg(test)]
mod tests_saves;
#[cfg(test)]
mod tests_skills;

/// Сочетания вещей проекта (Жн.6, таблица `sochetaniya`) для сцены в папке `scene_dir`.
pub fn project_combos(scene_dir: &std::path::Path) -> Vec<reyvec_data::items::Combo> {
    world::find_data_dir(scene_dir)
        .map(|d| reyvec_data::items::combos(&reyvec_data::Data::load_dir(&d).0))
        .unwrap_or_default()
}

/// Уровни героя проекта (Иг.6, таблица `urovni`) для полоски опыта на экране.
pub fn project_levels(scene_dir: &std::path::Path) -> Vec<reyvec_data::progression::Level> {
    world::find_data_dir(scene_dir)
        .map(|d| reyvec_data::progression::levels(&reyvec_data::Data::load_dir(&d).0))
        .unwrap_or_default()
}

/// Предметы проекта (Жн.2, таблица `predmety`) для сцены в папке `scene_dir`: та же
/// папка `data/`, которую найдёт мир. Нет таблицы — пусто. Для окна «Вещи» (Жн.6).
pub fn project_items(scene_dir: &std::path::Path) -> Vec<reyvec_data::items::Item> {
    world::find_data_dir(scene_dir)
        .map(|d| reyvec_data::items::items(&reyvec_data::Data::load_dir(&d).0))
        .unwrap_or_default()
}
