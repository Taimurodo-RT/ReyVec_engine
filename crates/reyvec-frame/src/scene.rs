//! Снимок мира 2D для рисования и события игры.

use std::sync::Arc;

use reyvec_vector::{Affine, SceneItem};
use serde::Deserialize;

use crate::{Collider, Obstacle, PhysicsStats};

/// Фон сцены.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Background {
    /// Светло-серый пол: его красит свет, так лучше видно источники и тени.
    #[default]
    Plain,
    /// Каменная стена и дощатый пол, как в «лаборатории мага».
    Lab,
}

/// Материал тела в файле сцены (9.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Material {
    /// Дерево: стук, щепки.
    #[default]
    Wood,
    /// Металл: звон, искры; тяжёлый и скользкий.
    Metal,
    /// Камень: тяжёлый удар, пыль; не отскакивает.
    Stone,
    /// Резина: шлепок; прыгает и не скользит.
    Rubber,
}

/// Вода сцены для панели (10.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterInfo {
    /// Водоёмов, клеток всего и в неспящих кусках.
    pub bodies: usize,
    pub cells: usize,
    pub awake: usize,
    /// Время воды за шаг логики, мс (сглаженное).
    pub step_ms: f64,
}

/// Земля сцены для панели (10.7).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EarthInfo {
    /// Клеток всего и непустых кусков.
    pub cells: usize,
    pub chunks: usize,
    /// Сколько кусков перестроено после копания и время последней перестройки, мс.
    pub rebuilt: usize,
    pub rebuild_ms: f64,
}

/// Своё действие игры (9.13в): `(name: "фонарь", keys: ["F"])`. Клавиши — как в файле
/// настроек управления (`"F"`, `"Space"`, `"Mouse4"`…); встроенные действия главнее.
#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameActionDesc {
    pub name: String,
    #[serde(default)]
    pub keys: Vec<String>,
}

/// Вид источника для видеокарты.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    /// Лампа (`a == b`) или трубка от `a` до `b`.
    Local,
    /// Свет издалека, `a` — единичное направление на источник.
    Directional,
}

/// Источник, готовый для видеокарты (как `Light` в `reyvec-gpu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLight {
    pub kind: LightKind,
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Линейный цвет, умноженный на яркость.
    pub color: [f32; 3],
    pub reach: f32,
    pub softness: f32,
}

/// Часть объекта: капсула от `a` до `b` толщиной `r` (у круга `a == b`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScenePart {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub r: f32,
}

/// Объект из SDF, готовый для видеокарты.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneObject {
    pub parts: Vec<ScenePart>,
    pub k: f32,
    /// Линейный цвет (у светящихся умножен на яркость) и прозрачность.
    pub color: [f32; 4],
    pub glow: bool,
    pub shadow: bool,
}

/// Сцена, готовая к рисованию.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// Номер мира, из которого снят снимок: новый при каждой загрузке и правке файла
    /// сцены, 0 — пустая сцена. Объёмный вид по смене номера перепекает поле уровня.
    pub generation: u64,
    pub background: Background,
    /// Линейный цвет общего света.
    pub ambient: [f32; 3],
    pub items: Vec<SceneItem>,
    pub lights: Vec<SceneLight>,
    pub objects: Vec<SceneObject>,
    /// Сколько векторных фигур в сцене.
    pub shapes: usize,
    /// Сколько сущностей в мире сцены (предметы, фигуры, источники, объекты).
    pub entities: usize,
    /// Персонаж игрока, если он есть в сцене (6.1): за ним идёт камера.
    pub player: Option<PlayerView>,
    /// Камера сцены (Жн.15, поле `camera`): упреждение и зоны. Нет — камера идёт за
    /// героем, как раньше (рамка посередине экрана).
    pub camera: Option<std::sync::Arc<crate::CameraRig>>,
    /// Файлы звука, которые просили скрипты (Зв.1): полные пути; на них ссылается
    /// [`GameEvent::Sound`] по номеру. Список только растёт, пока жив мир сцены.
    pub sounds: Arc<Vec<String>>,
    /// Картинки из пикселей (листы спрайтов, Дм.1в): на них ссылается
    /// [`reyvec_vector::SceneItem::Image`] по номеру. Список живёт, пока жив мир сцены.
    pub images: Arc<Vec<Arc<reyvec_vector::Bitmap>>>,
    /// Музыка уровня (Зв.3): полный путь файла WAV или OGG; нет — музыка встроенная.
    pub music: Option<Arc<str>>,
    /// Акустика места (Зф.1): эхо и глухота звуков игры там, где сейчас герой.
    pub acoustics: crate::Acoustics,
    /// Состояние игры для окна (Ар.3а): плашки, подсказка, монеты, переходы, меню,
    /// действия. Рисование кадра его не читает; хозяин берёт его отсюда целиком.
    pub game: GameView,
    /// Последнее нажатие, которое логика уже взяла в шаг (отметка времени ввода, 0 —
    /// не было): кадр с этим снимком — первый, где видно ответ на нажатие (6.3).
    pub input_stamp: u64,
    /// Тряска камеры сейчас: размах в единицах сцены (6.5).
    pub shake: f32,
    /// События игры за последние шаги логики (6.6): номер шага и что случилось. По
    /// ним рисование запускает частицы; номер шага нужен, чтобы не взять одно событие
    /// дважды (снимок один и тот же может рисоваться в нескольких кадрах).
    pub events: Vec<(u64, GameEvent)>,
    /// Твёрдое уровня на последнем шаге (6.6): от него отскакивают частицы.
    pub solids: Vec<Collider>,
    /// Для каждого из `solids`: двигается ли он (лифт, тело, скрипт). Неподвижные
    /// объёмный вид запекает в поле уровня (7.18в).
    pub solids_dynamic: Vec<bool>,
    /// Препятствия для частиц (9.5): уровень, фигуры, тела и мягкие тела настоящей
    /// формой, со скоростью (едущий ящик отбрасывает частицы).
    pub obstacles: Vec<Obstacle>,
    /// Скрипты (6.9): сколько файлов, сколько раз перечитаны, ошибки.
    pub scripts: ScriptInfo,
    /// Физика для панели (6.13), если в сцене есть тела.
    pub physics: Option<PhysicsStats>,
    /// Вода для панели (10.5), если в сцене есть водоёмы.
    pub water: Option<WaterInfo>,
    /// Земля для панели (10.7), если в сцене есть земля.
    pub earth: Option<EarthInfo>,
    /// Эффекты из библиотеки (Эф.3б): огонь, дым, портал прямо в сцене 2D, по глубине
    /// снизу вверх. Спрятанных предметов здесь нет.
    pub effects: Vec<FlatEffect>,
}

/// Состояние игры для окна и интерфейса (Ар.3а): то, что хозяин показывает поверх
/// кадра и по чему решает, что делать дальше. Видеокарте для рисования не нужно.
/// Пока живёт в снимке сцены; на шаге Ар.3б уходит к игре (`reyvec-scene`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameView {
    /// Цели и враги сцены (И.9): где они и сколько у них здоровья — для плашек над
    /// ними в интерфейсе игры.
    pub targets: Vec<TargetView>,
    /// Предметы с разговором (поле `talk`, МС.4): над кем рисовать пузырь реплики.
    pub talkers: Vec<TalkerView>,
    /// «Места», подсвеченные по Пробелу у героя по щелчку (Жн.5): подписи над ними.
    pub spots: Vec<SpotView>,
    /// Курсор над готовым «Местом» у героя по щелчку (Жн.14): окно показывает руку.
    pub cursor_on_spot: bool,
    /// Хозяин уровня (Дм.8, `boss: true` у врага): первый целый — для большой полоски
    /// здоровья; разбит или его нет — `None`.
    pub boss: Option<BossView>,
    /// Подсказка (Дм.8с, поле `hint`): текст предмета, в касании которого стоит
    /// управляемый герой; имена действий в `{}` ещё не заменены клавишами.
    pub hint: Option<String>,
    /// Монеты уровня (Дм.8): сколько взято и сколько всего (поле `coin` у предметов).
    /// Считает мир, поэтому после загрузки сохранения счёт верный.
    pub coins: [u32; 2],
    /// Герой уходит на другой уровень (Пр.2): куда. Просьба стоит, пока хозяин не
    /// откроет тот уровень; тот же `Arc` — та же просьба.
    pub travel: Option<Arc<Travel>>,
    /// Сколько раз скрипты мира просили главное меню (`scene.menu`, Нв.2): хозяин
    /// открывает меню, когда число выросло.
    pub menu: u32,
    /// Свои действия игры из файла сцены (9.13в): окно назначает им клавиши.
    pub actions: Arc<Vec<GameActionDesc>>,
}

/// Значение настройки эффекта: число или текст (вариант выбора, цвет «#RRGGBB»).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum EffectArg {
    Number(f32),
    Text(String),
}

/// Текст файла эффекта и настройки записи: общие у всех кадров.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatEffectFile {
    /// Путь, как в файле сцены: для сообщений.
    pub path: String,
    /// Текст файла эффекта.
    pub source: Arc<str>,
    /// Настройки по именам из шапки файла.
    pub args: std::collections::BTreeMap<String, EffectArg>,
    /// Во сколько раз ярче.
    pub glow: f32,
    /// Края гаснут на эту долю ширины и высоты.
    pub fade: f32,
    /// Ширина и высота, единицы сцены (для «пикселей» эффекта).
    pub size: [f32; 2],
}

/// Эффект в снимке сцены 2D (Эф.3б): прямоугольник в координатах сцены.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatEffect {
    pub file: Arc<FlatEffectFile>,
    /// Середина и половины сторон (вправо и вверх по картинке эффекта) — с поворотом и
    /// размером предмета, за которым он едет.
    pub center: [f32; 2],
    pub right: [f32; 2],
    pub up: [f32; 2],
    /// Прозрачность предмета (0…1).
    pub opacity: f32,
}

/// Цель или враг в снимке сцены (И.9).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TargetView {
    /// Середина прямоугольника столкновений и его размер, единицы сцены.
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub hp: u32,
    pub max_hp: u32,
    /// Цел (разбитый не виден и ждёт появления снова).
    pub alive: bool,
}

/// Хозяин уровня в снимке сцены (Дм.8): имя предмета, где он и здоровье.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BossView {
    pub name: String,
    pub target: TargetView,
}

/// Предмет с разговором (поле `talk` в файле сцены) для пузыря реплики над ним (МС.4).
#[derive(Clone, Debug, PartialEq)]
pub struct TalkerView {
    /// Имя предмета в сцене.
    pub name: String,
    /// Его диалог (`uchenik.privet`).
    pub dialog: String,
    /// Точка над предметом: середина верхнего края области касания, единицы сцены.
    pub at: [f32; 2],
}

/// «Место» (Жн.5) с подписью над ним: что с ним сделать и где.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotView {
    /// «открыть сундук».
    pub text: String,
    /// Середина верхнего края области касания, единицы сцены.
    pub at: [f32; 2],
}

/// Скрипты сцены для панели (6.9).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptInfo {
    /// Файлов скриптов и предметов со скриптами.
    pub files: usize,
    pub actors: usize,
    /// Сколько раз файлы перечитаны после правки.
    pub reloads: u32,
    /// Ошибки (файл:строка: что не так), по одной на файл.
    pub errors: Vec<String>,
    /// Память скриптов, байт.
    pub memory: usize,
    /// Время скриптов за шаг логики, мс (сглаженное).
    pub step_ms: f64,
}

/// Событие игры для частиц и звука (6.6, 6.7). Места в координатах сцены.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GameEvent {
    /// Герой приземлился: место под ногами и скорость падения.
    Landed { at: [f32; 2], speed: f32 },
    /// Оттолкнулся для прыжка (с земли или от стены).
    Jumped { at: [f32; 2] },
    /// Шаг бега: место под ногами и куда бежит.
    Run { at: [f32; 2], dir: f32 },
    /// Начал рывок.
    Dashed { at: [f32; 2], dir: f32 },
    /// Начал удар (взмах): середина героя и куда бьёт.
    Swing { at: [f32; 2], dir: f32 },
    /// Удар попал: место попадания и куда бил.
    Hit { at: [f32; 2], dir: f32 },
    /// Герой подобрал предмет (скрипт отметил `collected`, 6.9).
    Pickup { at: [f32; 2] },
    /// Враг получил урон (6.10б): над ним, сколько и осталось ли здоровье.
    Damage {
        at: [f32; 2],
        amount: u32,
        left: u32,
    },
    /// Враг задел героя (6.10б): середина героя, урон и откуда удар.
    Hurt { at: [f32; 2], amount: u32, dir: f32 },
    /// Здоровье героя кончилось: где он был (появится снова в начале).
    Died { at: [f32; 2] },
    /// Герой вошёл в зону или вышел из неё (9.6б): середина героя, номер зоны по порядку
    /// в файле.
    Zone {
        at: [f32; 2],
        zone: u32,
        enter: bool,
    },
    /// Удар тел (9.6): место, сила (скорость сближения, единиц в секунду) и материал,
    /// который звучит.
    Impact {
        at: [f32; 2],
        speed: f32,
        material: Material,
    },
    /// Звук или частицы по просьбе скрипта (9.10, `scene.sound`, `scene.burst`): какой
    /// отклик, сила (0…1 и больше), направление (−1, 0, 1); звучит ли и сыплются ли
    /// частицы.
    Cue {
        at: [f32; 2],
        cue: Cue,
        power: f32,
        dir: f32,
        sound: bool,
        burst: bool,
    },
    /// Герой дошёл до новой контрольной точки (Пр.5): её середина. Хозяин игры по
    /// этому событию сохраняет игру.
    Checkpoint { at: [f32; 2] },
    /// Звук из файла по просьбе скрипта (Зв.1, `scene.sound("sounds/clack.wav", x, y)`):
    /// номер файла в [`Scene::sounds`] и сила (0…2, 1 — как записан).
    Sound { at: [f32; 2], file: u32, power: f32 },
    /// Что случилось с предметом из материала (Тв.4): середина, половины сторон и вид
    /// частиц (огонь, дым, пар, брызги, искры, щепки).
    Matter {
        at: [f32; 2],
        half: [f32; 2],
        fx: MatterFx,
    },
}

/// Частицы предмета из материала (Тв.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatterFx {
    /// Горит: язычки и искры вверх (событие идёт часто, пока горит).
    Flame,
    /// Сгорел или потушен: клуб дыма.
    Smoke,
    /// Растаял или испарился: пар.
    Steam,
    /// Намок: брызги.
    Splash,
    /// Пошёл ток: голубые искры.
    Spark,
    /// Сломан: щепки и пыль.
    Chips,
}

/// Переход на другой уровень (Пр.2): файл уровня (путь от папки проекта) и имя предмета
/// в нём, у которого герой появится (пусто — на точке появления уровня).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Travel {
    pub level: String,
    pub point: String,
    /// Финиш уровня (Дм.5): перед переходом игра показывает «Уровень пройден» и ждёт
    /// кнопку «Дальше» (`game.next_level()`).
    pub finish: bool,
}

/// Расширения файлов звука, которые играет игра (Зв.1).
pub const SOUND_EXTENSIONS: &[&str] = &["wav", "ogg", "rsound"];

/// Имя — файл звука (`sounds/clack.wav`), а не готовый отклик (`metal`): по расширению.
pub fn is_sound_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| SOUND_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Готовый отклик для скрипта (9.10): звук и частицы того же события игры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Step,
    Pickup,
    Jump,
    Land,
    Dash,
    Swing,
    Hit,
    Hurt,
    Puff,
    Wood,
    Metal,
    Stone,
    Rubber,
}

impl Cue {
    /// Имена для скрипта.
    pub const NAMES: &[(&str, Cue)] = &[
        ("step", Cue::Step),
        ("pickup", Cue::Pickup),
        ("jump", Cue::Jump),
        ("land", Cue::Land),
        ("dash", Cue::Dash),
        ("swing", Cue::Swing),
        ("hit", Cue::Hit),
        ("hurt", Cue::Hurt),
        ("puff", Cue::Puff),
        ("wood", Cue::Wood),
        ("metal", Cue::Metal),
        ("stone", Cue::Stone),
        ("rubber", Cue::Rubber),
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| *c)
    }
}

impl GameEvent {
    /// Отклик скрипта как обычное событие игры (те же звук и частицы); другое событие —
    /// само себя.
    pub fn plain(&self) -> GameEvent {
        let GameEvent::Cue {
            at,
            cue,
            power,
            dir,
            ..
        } = *self
        else {
            return *self;
        };
        let impact = |material| GameEvent::Impact {
            at,
            speed: 0.6 + 3.0 * power.clamp(0.0, 2.0),
            material,
        };
        match cue {
            Cue::Step => GameEvent::Run { at, dir },
            Cue::Pickup => GameEvent::Pickup { at },
            Cue::Jump => GameEvent::Jumped { at },
            Cue::Land => GameEvent::Landed {
                at,
                speed: 4.0 * power.clamp(0.0, 2.0),
            },
            Cue::Dash => GameEvent::Dashed { at, dir },
            Cue::Swing => GameEvent::Swing { at, dir },
            Cue::Hit => GameEvent::Hit { at, dir },
            Cue::Hurt => GameEvent::Hurt { at, amount: 0, dir },
            Cue::Puff => GameEvent::Died { at },
            Cue::Wood => impact(Material::Wood),
            Cue::Metal => impact(Material::Metal),
            Cue::Stone => impact(Material::Stone),
            Cue::Rubber => impact(Material::Rubber),
        }
    }
}

/// Что видно о персонаже игрока снаружи мира: для камеры и панели.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerView {
    /// Середина прямоугольника столкновений.
    pub at: [f32; 2],
    pub vel: [f32; 2],
    pub on_ground: bool,
    /// Висит на краю (6.4).
    pub hanging: bool,
    /// Твёрдых прямоугольников в сцене.
    pub solids: usize,
    /// Бьёт (идёт фаза удара, 6.5).
    pub striking: bool,
    /// Сколько ударов начато и сколько из них попало (попаданий по целям).
    pub swings: u32,
    pub hits: u32,
    /// Что показывает анимация (6.8): «бежит», «прыгает»…
    pub anim: &'static str,
    /// Здоровье и сколько его всего (6.10б).
    pub hp: u32,
    pub max_hp: u32,
    /// Неуязвим после удара.
    pub invulnerable: bool,
    /// Размер прямоугольника столкновений (для показа столкновений в консоли, 6.11).
    pub size: [f32; 2],
    /// Бессмертие из консоли разработчика.
    pub god: bool,
    /// Ключи в руках (Дм.4).
    pub keys: u32,
}

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn lerp_affine(a: Affine, b: Affine, t: f64) -> Affine {
    let (a, b) = (a.as_coeffs(), b.as_coeffs());
    Affine::new(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
}

impl Scene {
    /// Сцена между снимками `prev` и `cur` (`t` от 0 до 1). Сглаживаются места фигур,
    /// источников и SDF-объектов. Если снимки устроены по-разному (между ними сменился
    /// файл сцены), берётся `cur`.
    pub fn lerp(prev: &Scene, cur: &Scene, t: f32) -> Scene {
        let mut out = cur.clone();
        if prev.items.len() == cur.items.len() {
            for (o, p) in out.items.iter_mut().zip(&prev.items) {
                if let (SceneItem::Shape(o), SceneItem::Shape(p)) = (o, p)
                    && o.shape == p.shape
                {
                    o.transform = lerp_affine(p.transform, o.transform, f64::from(t));
                }
            }
        }
        if prev.lights.len() == cur.lights.len() {
            for (o, p) in out.lights.iter_mut().zip(&prev.lights) {
                if o.kind == p.kind {
                    o.a = lerp2(p.a, o.a, t);
                    o.b = lerp2(p.b, o.b, t);
                }
            }
        }
        if prev.objects.len() == cur.objects.len() {
            for (o, p) in out.objects.iter_mut().zip(&prev.objects) {
                if o.parts.len() == p.parts.len() {
                    for (op, pp) in o.parts.iter_mut().zip(&p.parts) {
                        op.a = lerp2(pp.a, op.a, t);
                        op.b = lerp2(pp.b, op.b, t);
                    }
                }
            }
        }
        if prev.effects.len() == cur.effects.len() {
            for (o, p) in out.effects.iter_mut().zip(&prev.effects) {
                if Arc::ptr_eq(&o.file, &p.file) {
                    o.center = lerp2(p.center, o.center, t);
                    o.right = lerp2(p.right, o.right, t);
                    o.up = lerp2(p.up, o.up, t);
                }
            }
        }
        if let (Some(o), Some(p)) = (out.player.as_mut(), prev.player) {
            o.at = lerp2(p.at, o.at, t);
        }
        out
    }
}
