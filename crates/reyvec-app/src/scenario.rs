//! Сценарии игры: песочница сама играет по шагам из файла, без мыши и клавиатуры.
//!
//! Нужны для проверок на настоящей видеокарте: пройти меню, пробежать, прыгнуть, снять
//! кадр, померить скорость. Кнопки экранов игры находятся по надписям. Такие же сценарии
//! есть у редактора (`apps/editor/src/editor/scenario.rs`): общие шаги называются одинаково.
//! Запуск: `reyvec-sandbox --project <папка> --scenario <файл> --out <папка>`.
//!
//! Файл — шаг на строку, `#` — пояснение:
//!
//! ```text
//! щелчок Новая игра          кнопка или надпись целиком; «#2» — вторая такая сверху
//! щелчок Прод*               «*» в конце — хватит начала надписи
//! навести @640,360           точка окна
//! щелчок сцена:-0.2,0.35      точка сцены (через камеру): щелчок герою «по щелчку»
//! клавиша Пробел             нажать и отпустить
//! держать → 1.5              держать столько секунд; несколько сразу — «→+Пробел»
//! нажать →                   держать, пока не «отпустить →»
//! отпустить →
//! ждать 1.5                  секунды
//! дождаться Готово           пока надпись не появится (до 20 с)
//! есть Монеты*               проверка: надпись на экране
//! нет Ошибка                 проверка: такой надписи нет
//! герой x > 4                проверка героя: x, y, жизни, монеты, ключи; > < =
//! снимок прыжок              прыжок.png
//! осмотр прыжок              прыжок.txt: герой и все надписи на экране
//! замер 5 бег                скорость кадра за 5 секунд и время проходов видеокарты
//! камера 1.5,2,10 30 -10     сцена «3D»: глаз x,y,z, поворот и наклон в градусах
//! камера дом                 камера сцены «3D» из файла
//! полёт 8 вперёд 12 поворот 90 облёт   8 секунд лететь от нынешней точки на 12 м
//!                            вперёд, поворачивая на 90°, и мерить, как «замер»
//! режим треугольники         режим 3D «треугольники» (или «режим лучи»; «режим по
//!                            предметам» — треугольники, но слушая `draw` предметов, Тр.4)
//! ждать сетки                пока сетки форм режима «треугольники» не построятся
//! ждать комнаты              пока движок не снимет комнаты за окнами сцены (ФИ.2)
//! тени картами              тени моделей из файлов картами (Тр.1; «тени ядрами» — по
//!                           треугольникам через RT-ядра, Тр.1б; «тени лучами» — лучами по кирпичам; обычный режим — ядрами, без них картами)
//! земля треугольниками      земля карты высот кусками сетки (Тр.3б; «земля лучами» — как
//!                            обычно)
//! интерьеры смешанно         окна с интерьером как в сцене («коробка», «снимки» — все
//!                            окна одним способом, «выкл»), пример — interery.rspace
//! ```
//!
//! Клавиши зовутся, как в меню управления; ещё есть Esc, F1 (панель счётчиков, при сценарии
//! спрятана), F5, F9 и F6 (отладочный показ: рамки на кадре, а сигналы предметов —
//! строками «Сигнал: …» в журнале запуска). Шаг не удался — сценарий останавливается, снимает
//! `ошибка.png` и `ошибка.txt`. Итог по шагам — в `result.json`. Здесь только решения «что
//! нажать в этом кадре»; окно и видеокарту обслуживает `app.rs`, поэтому тесты гоняют
//! сценарий без окна.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use winit::keyboard::KeyCode;

use crate::controls::{Input, parse_scene_key};
use crate::frame_pace::PaceSummary;

/// Сколько ждать, пока надпись появится, секунд.
const FIND_WAIT: f64 = 5.0;
/// То же для «дождаться».
const LONG_WAIT: f64 = 20.0;
/// Сколько ждать снимок от видеокарты, секунд.
const SHOT_WAIT: f64 = 10.0;
/// Короткое нажатие, секунд: мир шагает реже кадров и должен его заметить.
const TAP: f64 = 0.08;
/// Пустых кадров после каждого шага.
const SETTLE: u32 = 3;
/// Сколько ждать сетки форм режима «треугольники», секунд: у больших сцен это минута.
const MESH_WAIT: f64 = 300.0;

/// Надпись или кнопка экрана игры.
#[derive(Clone, Debug)]
pub(crate) struct Label {
    pub button: bool,
    pub text: String,
    /// Слева, сверху, справа, снизу: пиксели окна.
    pub rect: [f32; 4],
}

/// Герой, каким его видит сценарий.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hero {
    pub at: [f32; 2],
    pub hp: u32,
    pub coins: u32,
    pub keys: u32,
    pub on_ground: bool,
    pub anim: &'static str,
}

/// Камера сцены «3D»: глаз, поворот вокруг вертикали и наклон, радианы (как
/// `reyvec_sdf::Camera3D`: поворот 0 смотрит вдоль −Z, π/2 — вдоль +X).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cam3 {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Cam3 {
    /// Куда камера смотрит по земле (без наклона).
    fn ahead(&self) -> [f32; 3] {
        [self.yaw.sin(), 0.0, -self.yaw.cos()]
    }

    /// Точка полёта: доля `t` пути `forward` метров вперёд с поворотом на `turn` радиан.
    fn flown(&self, forward: f32, turn: f32, t: f32) -> Self {
        let d = self.ahead();
        Self {
            eye: [0, 1, 2].map(|i| self.eye[i] + d[i] * forward * t),
            yaw: self.yaw + turn * t,
            pitch: self.pitch,
        }
    }
}

/// Что видно в этом кадре.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    pub labels: Vec<Label>,
    pub hero: Option<Hero>,
    /// Мышь стоит над тем, что нажимается.
    pub over: bool,
    /// Время видеокарты на кадр, мс.
    pub gpu_ms: Option<f64>,
    /// Камера сцены и размер окна: центр, приближение, ширина и высота в точках.
    /// Нужна, чтобы щёлкнуть в точку сцены (`щелчок сцена:x,y`).
    pub camera: Option<([f64; 2], f64, [f64; 2])>,
    /// Камера сцены «3D»; `None` — сейчас не «3D».
    pub space_camera: Option<Cam3>,
    /// Проходы видеокарты последнего готового кадра: имя и миллисекунды.
    pub passes: Vec<(String, f64)>,
    /// Сетки форм режима «треугольники» построены (или режим выключен).
    pub meshes_ready: bool,
    /// Снимки комнат за окнами сцены готовы (или окон нет).
    pub rooms_ready: bool,
}

/// Что окну сделать в этом кадре.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    Key(Input, bool),
    Move([f32; 2]),
    Click(bool),
    /// Попросить у видеокарты снимок окна.
    Shot,
    /// Поставить камеру сцены «3D».
    Camera(Cam3),
    /// Камера сцены «3D» из файла сцены.
    CameraHome,
    /// Включить (`true`) или выключить режим 3D «треугольники».
    Triangles(bool),
    /// Слушать ли в режиме «треугольники» поле `draw` предметов (Тр.4).
    ByObject(bool),
    /// Включить или выключить тени моделей картами (Тр.1).
    ModelMaps(bool),
    /// Включить или выключить тени моделей через RT-ядра (Тр.1б).
    ModelRt(bool),
    /// Земля треугольниками (`true`, Тр.3б) или лучами.
    TerrainMesh(bool),
    /// Фейковые интерьеры (проба): режим или `None` — выключить.
    Interiors(Option<reyvec_gpu::InteriorMode>),
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    /// Надпись и которая по счёту сверху (с нуля).
    Label(String, usize),
    Point([f32; 2]),
    /// Точка сцены (Жн.14: щелчок герою «по щелчку»).
    Scene([f64; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum HeroField {
    X,
    Y,
    Hp,
    Coins,
    Keys,
}

#[derive(Clone, Debug, PartialEq)]
enum Cmd {
    Click(Target),
    Hover(Target),
    Hold(Vec<Input>, f64),
    Down(Vec<Input>),
    Up(Vec<Input>),
    Wait(f64),
    Text {
        text: String,
        present: bool,
        wait: f64,
    },
    Hero(HeroField, char, f32),
    Shot(String),
    Look(String),
    Measure(f64, String),
    /// `None` — камера из файла сцены.
    Camera(Option<Cam3>),
    Fly {
        secs: f64,
        forward: f32,
        turn: f32,
        name: String,
    },
    /// Режим 3D: треугольники ли и слушать ли поле `draw` предметов (Тр.4).
    Mode(bool, bool),
    /// Тени моделей: картами (Тр.1), через RT-ядра (Тр.1б) или лучами по кирпичам.
    ModelShadows {
        maps: bool,
        rt: bool,
    },
    Interiors(Option<reyvec_gpu::InteriorMode>),
    /// Земля треугольниками (Тр.3б) или лучами.
    Terrain(bool),
    Meshes,
    Rooms,
}

#[derive(Clone, Debug)]
struct Step {
    line: usize,
    text: String,
    cmd: Cmd,
}

fn target(s: &str) -> Result<Target, String> {
    if s.is_empty() {
        return Err("не сказано, где: нужна надпись или @x,y".into());
    }
    if let Some(p) = s.strip_prefix("сцена:") {
        let at = p
            .split_once(',')
            .and_then(|(x, y)| Some([f64::from(number(x)?), f64::from(number(y)?)]))
            .ok_or(format!("точка сцены «{s}» пишется как сцена:-0.2,0.35"))?;
        return Ok(Target::Scene(at));
    }
    if let Some(p) = s.strip_prefix('@') {
        let at = p
            .split_once(',')
            .and_then(|(x, y)| Some([number(x)?, number(y)?]))
            .ok_or(format!("место «{s}» пишется как @640,360"))?;
        return Ok(Target::Point(at));
    }
    if let Some((label, n)) = s.rsplit_once(" #")
        && let Ok(n @ 1..) = n.parse::<usize>()
    {
        return Ok(Target::Label(label.trim().to_owned(), n - 1));
    }
    Ok(Target::Label(s.to_owned(), 0))
}

fn number(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

fn seconds(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| (0.0..=600.0).contains(v))
        .ok_or(format!("«{s}» — не число секунд от 0 до 600"))
}

/// Камера «x,y,z поворот наклон» (градусы) или «дом».
fn camera(s: &str) -> Result<Option<Cam3>, String> {
    if s == "дом" {
        return Ok(None);
    }
    let bad = || format!("«{s}»: нужно «x,y,z поворот наклон» (градусы) или «дом»");
    let mut words = s.split_whitespace();
    let eye: Vec<f32> = words
        .next()
        .ok_or_else(bad)?
        .split(',')
        .map(|v| v.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    let mut angle = || {
        words
            .next()
            .and_then(|w| w.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or_else(bad)
    };
    let (yaw, pitch) = (angle()?, angle()?);
    let [x, y, z] = eye[..] else {
        return Err(bad());
    };
    if !(x.is_finite() && y.is_finite() && z.is_finite()) || !(-89.0..=89.0).contains(&pitch) {
        return Err(bad());
    }
    Ok(Some(Cam3 {
        eye: [x, y, z],
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
    }))
}

/// «8 вперёд 12 поворот 90 имя»: секунды, метры вперёд, градусы поворота, имя замера.
fn fly(s: &str) -> Result<Cmd, String> {
    let bad = || format!("«{s}»: нужно «<секунды> вперёд <метры> поворот <градусы> <имя>»");
    let mut words = s.split_whitespace().peekable();
    let secs = seconds(words.next().ok_or_else(bad)?)?;
    if secs <= 0.0 {
        return Err(bad());
    }
    let (mut forward, mut turn) = (0.0f32, 0.0f32);
    while let Some(&w) = words.peek() {
        let slot = match w {
            "вперёд" | "вперед" => &mut forward,
            "поворот" => &mut turn,
            _ => break,
        };
        words.next();
        *slot = words
            .next()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or_else(bad)?;
    }
    let name: Vec<&str> = words.collect();
    Ok(Cmd::Fly {
        secs,
        forward,
        turn: turn.to_radians(),
        name: name.join(" "),
    })
}

/// Имя файла без папок и знаков, которых Windows в именах не терпит.
fn file_name(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Err("нужно имя файла без окончания".into());
    }
    if s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || s.starts_with('.') {
        return Err(format!("«{s}» не годится в имя файла"));
    }
    Ok(s.to_owned())
}

fn keys(s: &str) -> Result<Vec<Input>, String> {
    s.split('+')
        .map(|k| {
            let k = k.trim();
            // Служебные клавиши в меню не назначить, поэтому среди его имён их нет.
            for (name, code) in [
                ("esc", KeyCode::Escape),
                ("f1", KeyCode::F1),
                ("f5", KeyCode::F5),
                ("f6", KeyCode::F6),
                ("f9", KeyCode::F9),
            ] {
                if k.eq_ignore_ascii_case(name) {
                    return Ok(Input::Key(code));
                }
            }
            parse_scene_key(k).ok_or(format!(
                "нет клавиши «{k}»: имена как в меню управления, например D, Пробел, Esc"
            ))
        })
        .collect()
}

fn hero(s: &str) -> Result<Cmd, String> {
    let help = "пишется как: герой x > 4 (x, y, жизни, монеты, ключи; > < =)";
    let mut parts = s.split_whitespace();
    let (Some(field), Some(sign), Some(n), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(help.into());
    };
    let field = match field.to_lowercase().as_str() {
        "x" => HeroField::X,
        "y" => HeroField::Y,
        "жизни" => HeroField::Hp,
        "монеты" => HeroField::Coins,
        "ключи" => HeroField::Keys,
        _ => return Err(help.into()),
    };
    let sign = match sign {
        ">" => '>',
        "<" => '<',
        "=" => '=',
        _ => return Err(help.into()),
    };
    Ok(Cmd::Hero(field, sign, number(n).ok_or(help)?))
}

fn command(text: &str) -> Result<Cmd, String> {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let rest = rest.trim();
    let label = |present, wait| match rest {
        "" => Err("нужна надпись".to_owned()),
        s => Ok(Cmd::Text {
            text: s.to_owned(),
            present,
            wait,
        }),
    };
    match word.to_lowercase().as_str() {
        "щелчок" => target(rest).map(Cmd::Click),
        "навести" => target(rest).map(Cmd::Hover),
        "клавиша" => keys(rest).map(|k| Cmd::Hold(k, TAP)),
        "держать" => {
            let (k, s) = rest
                .rsplit_once(char::is_whitespace)
                .ok_or("пишется как: держать D 1.5")?;
            Ok(Cmd::Hold(keys(k)?, seconds(s)?))
        }
        "нажать" => keys(rest).map(Cmd::Down),
        "отпустить" => keys(rest).map(Cmd::Up),
        "ждать" if rest == "сетки" => Ok(Cmd::Meshes),
        "ждать" if rest == "комнаты" => Ok(Cmd::Rooms),
        "ждать" => seconds(rest).map(Cmd::Wait),
        "дождаться" => label(true, LONG_WAIT),
        "есть" => label(true, FIND_WAIT),
        "нет" => label(false, 0.0),
        "герой" => hero(rest),
        "снимок" => file_name(rest).map(Cmd::Shot),
        "осмотр" => file_name(rest).map(Cmd::Look),
        "замер" => {
            let (n, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            Ok(Cmd::Measure(seconds(n)?, name.trim().to_owned()))
        }
        "камера" => camera(rest).map(Cmd::Camera),
        "полёт" | "полет" => fly(rest),
        "режим" => match rest {
            "треугольники" => Ok(Cmd::Mode(true, false)),
            "по предметам" => Ok(Cmd::Mode(true, true)),
            "лучи" => Ok(Cmd::Mode(false, false)),
            _ => Err(format!(
                "«{rest}»: режим бывает «треугольники», «по предметам» или «лучи»"
            )),
        },
        "тени" => match rest {
            "картами" => Ok(Cmd::ModelShadows {
                maps: true,
                rt: false,
            }),
            "лучами" => Ok(Cmd::ModelShadows {
                maps: false,
                rt: false,
            }),
            "ядрами" => Ok(Cmd::ModelShadows {
                maps: false,
                rt: true,
            }),
            _ => Err(format!(
                "«{rest}»: тени бывают «картами», «ядрами» или «лучами»"
            )),
        },
        "земля" => match rest {
            "треугольниками" => Ok(Cmd::Terrain(true)),
            "лучами" => Ok(Cmd::Terrain(false)),
            _ => Err(format!(
                "«{rest}»: земля бывает «треугольниками» или «лучами»"
            )),
        },
        "интерьеры" => {
            use reyvec_gpu::InteriorMode as M;
            match rest {
                "выкл" => Ok(Cmd::Interiors(None)),
                "смешанно" => Ok(Cmd::Interiors(Some(M::Mixed))),
                "коробка" => Ok(Cmd::Interiors(Some(M::Box))),
                "снимки" => Ok(Cmd::Interiors(Some(M::Views))),
                _ => Err(format!(
                    "«{rest}»: интерьеры бывают «выкл», «смешанно», «коробка» или «снимки»"
                )),
            }
        }
        _ => Err(format!("не знаю шага «{word}»")),
    }
}

/// Разбирает файл сценария; ошибка — с номером строки.
fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let s = raw.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let cmd = command(s).map_err(|e| format!("строка {}: {e}", i + 1))?;
        out.push(Step {
            line: i + 1,
            text: s.to_owned(),
            cmd,
        });
    }
    if out.is_empty() {
        return Err("в сценарии нет ни одного шага".into());
    }
    Ok(out)
}

enum Outcome {
    Done,
    Again,
    Fail(String),
}

/// Выполняет сценарий кадр за кадром.
pub(crate) struct Scenario {
    out: PathBuf,
    steps: Vec<Step>,
    at: usize,
    /// Когда начался нынешний шаг.
    since: Option<f64>,
    settle: u32,
    queue: VecDeque<Vec<Act>>,
    /// Что сейчас зажато: в конце всё отпускается.
    held: Vec<Input>,
    mouse: Option<[f32; 2]>,
    ignored: Option<String>,
    /// Настенное время прошлого кадра: замер меряет, как быстро рисуется, даже при
    /// ровном шаге часов игры (Бп.1).
    last_frame: Option<std::time::Instant>,
    /// Первый кадр: секунды игры и настенный момент; и секунды игры последнего кадра.
    /// По ним итог говорит, во сколько раз прогон быстрее жизни (Бп.1).
    began: Option<(f64, std::time::Instant)>,
    game_now: f64,
    frames_ms: Vec<f32>,
    /// Замер: сумма и число кадров по каждому проходу видеокарты (в порядке кадра) и
    /// время видеокарты на весь кадр.
    pass_ms: Vec<(String, f64, u32)>,
    gpu_ms: Vec<f64>,
    /// Откуда начался полёт.
    fly_from: Option<Cam3>,
    /// Куда сохранить снимок, который ждём.
    shot: Option<PathBuf>,
    shot_result: Option<Result<(), String>>,
    results: Vec<serde_json::Value>,
    error: Option<String>,
    /// Шаг не удался: осталось снять, что было на экране.
    failing: bool,
    finished: bool,
}

impl Scenario {
    fn new(text: &str, out: &Path) -> Result<Self, String> {
        Ok(Self {
            out: out.to_path_buf(),
            steps: parse(text)?,
            at: 0,
            since: None,
            // Первые кадры: шейдеры, шрифты, сцена.
            settle: 20,
            queue: VecDeque::new(),
            held: Vec::new(),
            mouse: None,
            ignored: None,
            last_frame: None,
            began: None,
            game_now: 0.0,
            frames_ms: Vec::new(),
            pass_ms: Vec::new(),
            gpu_ms: Vec::new(),
            fly_from: None,
            shot: None,
            shot_result: None,
            results: Vec::new(),
            error: None,
            failing: false,
            finished: false,
        })
    }

    /// Читает сценарий и готовит папку итогов.
    pub(crate) fn open(file: &Path, out: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("не прочитать «{}»: {e}", file.display()))?;
        let scenario = Self::new(&text, out).map_err(|e| format!("{}: {e}", file.display()))?;
        std::fs::create_dir_all(out)
            .map_err(|e| format!("не создать папку «{}»: {e}", out.display()))?;
        // Итог прошлого прогона не должен сойти за нынешний.
        for old in ["result.json", "ошибка.png", "ошибка.txt"] {
            let _ = std::fs::remove_file(out.join(old));
        }
        Ok(scenario)
    }

    /// `Some(удался ли)`, когда всё выполнено.
    pub(crate) fn finished(&self) -> Option<bool> {
        self.finished.then_some(self.error.is_none())
    }

    /// Куда сохранить снимок, когда видеокарта его отдаст.
    pub(crate) fn shot_path(&self) -> Option<&Path> {
        self.shot.as_deref()
    }

    pub(crate) fn shot_done(&mut self, result: Result<(), String>) {
        self.shot_result = Some(result);
    }

    /// Клавишу никто не взял: в игре она ничего не делает. Чаще всего это ошибка в
    /// сценарии, и дальше он проверял бы не то.
    pub(crate) fn ignored(&mut self, key: Input) {
        let name = key.label().unwrap_or("?");
        self.ignored = Some(format!("клавиша «{name}» в игре ничего не делает"));
    }

    /// Идёт замер: собирать надписи в это время не нужно.
    pub(crate) fn measuring(&self) -> bool {
        let now = self.steps.get(self.at).map(|s| &s.cmd);
        self.since.is_some() && matches!(now, Some(Cmd::Measure(..) | Cmd::Fly { .. }))
    }

    /// Надписи с текстом `text` (со звёздочкой в конце — с таким началом), сверху вниз.
    /// Есть кнопки — простые надписи не в счёт.
    fn all<'a>(seen: &'a Seen, text: &str) -> Vec<&'a Label> {
        let start = text.strip_suffix('*').filter(|t| !t.is_empty());
        let same = |s: &str| start.map_or(s == text, |t| s.starts_with(t));
        let mut v: Vec<&Label> = seen.labels.iter().filter(|l| same(&l.text)).collect();
        if v.iter().any(|l| l.button) {
            v.retain(|l| l.button);
        }
        v.sort_by(|a, b| (a.rect[1].total_cmp(&b.rect[1])).then(a.rect[0].total_cmp(&b.rect[0])));
        v
    }

    fn locate(seen: &Seen, t: &Target) -> Result<[f32; 2], String> {
        match t {
            Target::Point(p) => Ok(*p),
            Target::Scene(p) => {
                let (c, zoom, [w, h]) = seen.camera.ok_or("камеры сцены нет")?;
                // Обратно к `to_screen` и `Camera2D::to_scene`.
                let s = [(p[0] - c[0]) * zoom, (p[1] - c[1]) * zoom];
                Ok([((s[0] * h + w) * 0.5) as f32, ((h - s[1] * h) * 0.5) as f32])
            }
            Target::Label(text, nth) => {
                let all = Self::all(seen, text);
                let l = all.get(*nth).ok_or_else(|| match all.len() {
                    0 => format!("на экране нет «{text}»"),
                    n => format!("«{text}» на экране только {n}, а нужна №{}", nth + 1),
                })?;
                let [x0, y0, x1, y1] = l.rect;
                Ok([(x0 + x1) / 2.0, (y0 + y1) / 2.0])
            }
        }
    }

    fn down(&mut self, keys: &[Input]) {
        for k in keys {
            if !self.held.contains(k) {
                self.held.push(*k);
            }
        }
        let acts = keys.iter().map(|k| Act::Key(*k, true)).collect();
        self.queue.push_back(acts);
    }

    fn up(&mut self, keys: &[Input]) {
        self.held.retain(|k| !keys.contains(k));
        let acts = keys.iter().map(|k| Act::Key(*k, false)).collect();
        self.queue.push_back(acts);
    }

    /// Что сделать в этом кадре. `now` — секунды игры с начала работы окна (при ровном
    /// шаге, Бп.1, они идут кадрами, а не в жизни).
    pub(crate) fn drive(&mut self, now: f64, seen: &Seen) -> Vec<Act> {
        let wall = std::time::Instant::now();
        self.began.get_or_insert((now, wall));
        self.game_now = now;
        if let Some(before) = self.last_frame.replace(wall) {
            self.frames_ms
                .push((wall - before).as_secs_f64() as f32 * 1000.0);
        }
        if self.finished {
            return Vec::new();
        }
        if self.measuring() {
            self.count_passes(seen);
        }
        if let Some(e) = self.ignored.take()
            && !self.failing
        {
            return self.stop(e);
        }
        if let Some(acts) = self.queue.pop_front() {
            return acts;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return Vec::new();
        }
        if self.failing {
            return self.capture_failure(now, seen);
        }
        let Some(step) = self.steps.get(self.at).cloned() else {
            return self.finish();
        };
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if first {
            tracing::info!("Сценарий, строка {}: {}", step.line, step.text);
            self.frames_ms.clear();
            self.pass_ms.clear();
            self.gpu_ms.clear();
        }
        let mut extra = serde_json::Map::new();
        let error = match self.perform(&step.cmd, first, now - since, seen, &mut extra) {
            Outcome::Again => return self.queue.pop_front().unwrap_or_default(),
            Outcome::Done => None,
            Outcome::Fail(e) => Some(e),
        };
        extra.insert("line".into(), step.line.into());
        extra.insert("step".into(), step.text.into());
        extra.insert("ok".into(), error.is_none().into());
        extra.insert("seconds".into(), (now - since).into());
        self.results.push(extra.into());
        self.since = None;
        self.at += 1;
        self.settle = SETTLE;
        if let Some(e) = error {
            return self.stop(format!("строка {}: {e}", step.line));
        }
        self.queue.pop_front().unwrap_or_default()
    }

    /// Дальше не идём: снимем, что на экране, и закончим.
    fn stop(&mut self, error: String) -> Vec<Act> {
        tracing::error!("Сценарий остановлен, {error}");
        self.error = Some(error);
        self.failing = true;
        self.since = None;
        self.queue.pop_front().unwrap_or_default()
    }

    fn perform(
        &mut self,
        cmd: &Cmd,
        first: bool,
        passed: f64,
        seen: &Seen,
        extra: &mut serde_json::Map<String, serde_json::Value>,
    ) -> Outcome {
        match cmd {
            Cmd::Click(t) | Cmd::Hover(t) => {
                let at = match Self::locate(seen, t) {
                    Ok(at) => at,
                    Err(_) if passed < FIND_WAIT => return Outcome::Again,
                    Err(e) => return Outcome::Fail(e),
                };
                if first || self.mouse != Some(at) {
                    self.mouse = Some(at);
                    self.queue.push_back(vec![Act::Move(at)]);
                    // Кнопка ещё едет на место — вести мышь за ней.
                    if matches!(cmd, Cmd::Click(_)) && passed < FIND_WAIT {
                        return Outcome::Again;
                    }
                }
                let Cmd::Click(t) = cmd else {
                    return Outcome::Done;
                };
                // Нажатие мимо кнопки (её закрыл другой экран, она выключена) не должно
                // сойти за удачное.
                if let Target::Label(text, _) = t
                    && !seen.over
                    && Self::all(seen, text).iter().any(|l| l.button)
                {
                    if passed < FIND_WAIT {
                        return Outcome::Again;
                    }
                    return Outcome::Fail(format!("«{text}» на экране есть, но не нажимается"));
                }
                self.queue.push_back(vec![Act::Click(true)]);
                self.queue.push_back(vec![Act::Click(false)]);
                Outcome::Done
            }
            Cmd::Hold(keys, _) if first => {
                self.down(keys);
                Outcome::Again
            }
            Cmd::Hold(_, secs) if passed < *secs => Outcome::Again,
            Cmd::Hold(keys, _) | Cmd::Up(keys) => {
                self.up(keys);
                Outcome::Done
            }
            Cmd::Down(keys) => {
                self.down(keys);
                Outcome::Done
            }
            Cmd::Wait(secs) if passed < *secs => Outcome::Again,
            Cmd::Wait(_) => Outcome::Done,
            Cmd::Text {
                text,
                present,
                wait,
            } => match (*present, !Self::all(seen, text).is_empty()) {
                (true, true) | (false, false) => Outcome::Done,
                (true, false) if passed < *wait => Outcome::Again,
                (true, false) => Outcome::Fail(format!("на экране нет «{text}»")),
                (false, true) => Outcome::Fail(format!("на экране есть «{text}»")),
            },
            Cmd::Hero(field, sign, want) => {
                let Some(h) = seen.hero else {
                    return Outcome::Fail("героя в сцене нет".into());
                };
                let got = match field {
                    HeroField::X => h.at[0],
                    HeroField::Y => h.at[1],
                    HeroField::Hp => h.hp as f32,
                    HeroField::Coins => h.coins as f32,
                    HeroField::Keys => h.keys as f32,
                };
                extra.insert("value".into(), got.into());
                let ok = match sign {
                    '>' => got > *want,
                    '<' => got < *want,
                    _ => (got - want).abs() < 0.01,
                };
                if ok {
                    Outcome::Done
                } else {
                    Outcome::Fail(format!("у героя {got}, а нужно {sign} {want}"))
                }
            }
            Cmd::Shot(name) => self.shoot(&format!("{name}.png"), first, passed),
            Cmd::Look(name) => {
                let path = self.out.join(format!("{name}.txt"));
                match std::fs::write(&path, describe(seen)) {
                    Ok(()) => Outcome::Done,
                    Err(e) => Outcome::Fail(format!("{}: {e}", path.display())),
                }
            }
            Cmd::Measure(secs, _) if passed < *secs => Outcome::Again,
            Cmd::Measure(_, name) => self.measured(name, seen, extra),
            Cmd::Camera(c) => {
                self.queue
                    .push_back(vec![c.map_or(Act::CameraHome, Act::Camera)]);
                Outcome::Done
            }
            Cmd::Mode(on, by_object) => {
                self.queue
                    .push_back(vec![Act::ByObject(*by_object), Act::Triangles(*on)]);
                Outcome::Done
            }
            Cmd::ModelShadows { maps, rt } => {
                self.queue
                    .push_back(vec![Act::ModelMaps(*maps), Act::ModelRt(*rt)]);
                Outcome::Done
            }
            Cmd::Interiors(mode) => {
                self.queue.push_back(vec![Act::Interiors(*mode)]);
                Outcome::Done
            }
            Cmd::Terrain(on) => {
                self.queue.push_back(vec![Act::TerrainMesh(*on)]);
                Outcome::Done
            }
            Cmd::Meshes if seen.meshes_ready => Outcome::Done,
            Cmd::Meshes if passed < MESH_WAIT => Outcome::Again,
            Cmd::Meshes => Outcome::Fail(format!("сетки форм не построились за {MESH_WAIT} с")),
            Cmd::Rooms if seen.rooms_ready => Outcome::Done,
            Cmd::Rooms if passed < MESH_WAIT => Outcome::Again,
            Cmd::Rooms => Outcome::Fail(format!("комнаты за окнами не снялись за {MESH_WAIT} с")),
            Cmd::Fly { .. } if first => match seen.space_camera {
                Some(c) => {
                    self.fly_from = Some(c);
                    Outcome::Again
                }
                None => Outcome::Fail("камеры 3D нет: сейчас не сцена «3D»".into()),
            },
            Cmd::Fly {
                secs,
                forward,
                turn,
                name,
            } => {
                let from = self.fly_from.unwrap_or_default();
                let t = (passed / secs).min(1.0) as f32;
                self.queue
                    .push_back(vec![Act::Camera(from.flown(*forward, *turn, t))]);
                if passed < *secs {
                    return Outcome::Again;
                }
                self.fly_from = None;
                self.measured(name, seen, extra)
            }
        }
    }

    /// Копит время проходов видеокарты за кадр замера.
    fn count_passes(&mut self, seen: &Seen) {
        if let Some(ms) = seen.gpu_ms {
            self.gpu_ms.push(ms);
        }
        for (name, ms) in &seen.passes {
            match self.pass_ms.iter_mut().find(|p| &p.0 == name) {
                Some(p) => {
                    p.1 += ms;
                    p.2 += 1;
                }
                None => self.pass_ms.push((name.clone(), *ms, 1)),
            }
        }
    }

    /// Итог замера: скорость кадра, видеокарта в среднем и по проходам.
    fn measured(
        &self,
        name: &str,
        seen: &Seen,
        extra: &mut serde_json::Map<String, serde_json::Value>,
    ) -> Outcome {
        let Some(p) = PaceSummary::of(&self.frames_ms) else {
            return Outcome::Fail("за время замера не было кадров".into());
        };
        let total: f32 = self.frames_ms.iter().sum();
        extra.insert("name".into(), name.into());
        extra.insert("gpu_ms".into(), seen.gpu_ms.into());
        if !self.gpu_ms.is_empty() {
            let mean = self.gpu_ms.iter().sum::<f64>() / self.gpu_ms.len() as f64;
            let worst = self.gpu_ms.iter().copied().fold(0.0, f64::max);
            extra.insert("gpu_mean_ms".into(), mean.into());
            extra.insert("gpu_worst_ms".into(), worst.into());
        }
        if !self.pass_ms.is_empty() {
            // Порядок проходов — как в кадре: таблица читается сверху вниз.
            let passes: Vec<serde_json::Value> = self
                .pass_ms
                .iter()
                .map(|(n, sum, k)| serde_json::json!({"pass": n, "ms": sum / f64::from(*k)}))
                .collect();
            extra.insert("passes".into(), passes.into());
        }
        extra.insert(
            "pace".into(),
            serde_json::json!({
                "frames": p.frames,
                "fps": p.frames as f32 * 1000.0 / total.max(f32::EPSILON),
                "median_ms": p.median_ms,
                "p99_ms": p.p99_ms,
                "worst_ms": p.worst_ms,
            }),
        );
        Outcome::Done
    }

    fn shoot(&mut self, name: &str, first: bool, passed: f64) -> Outcome {
        if first {
            self.shot = Some(self.out.join(name));
            self.shot_result = None;
            self.queue.push_back(vec![Act::Shot]);
            return Outcome::Again;
        }
        let result = match self.shot_result.take() {
            Some(result) => result.map_err(|e| format!("снимок не вышел: {e}")),
            None if passed < SHOT_WAIT => return Outcome::Again,
            None => Err("видеокарта не отдала снимок".into()),
        };
        self.shot = None;
        result.map_or_else(Outcome::Fail, |()| Outcome::Done)
    }

    /// Шаг не удался: снять, что было на экране, и закончить.
    fn capture_failure(&mut self, now: f64, seen: &Seen) -> Vec<Act> {
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if first {
            let _ = std::fs::write(self.out.join("ошибка.txt"), describe(seen));
        }
        match self.shoot("ошибка.png", first, now - since) {
            Outcome::Again => self.queue.pop_front().unwrap_or_default(),
            Outcome::Done | Outcome::Fail(_) => self.finish(),
        }
    }

    fn finish(&mut self) -> Vec<Act> {
        self.finished = true;
        let path = self.out.join("result.json");
        let (game_seconds, wall_seconds) = self.began.map_or((0.0, 0.0), |(t, wall)| {
            (self.game_now - t, wall.elapsed().as_secs_f64())
        });
        // Во сколько раз быстрее жизни шла игра (с ровным шагом часов, Бп.1, бывает
        // больше 1; с настенными — около 1).
        let speed = (wall_seconds > 0.0).then(|| game_seconds / wall_seconds);
        if let Some(k) = speed {
            tracing::info!(
                "Сценарий: {game_seconds:.1} с игры за {wall_seconds:.1} с, в {k:.1} раза быстрее жизни"
            );
        }
        let result = serde_json::json!({
            "ok": self.error.is_none(),
            "error": self.error,
            "not_run": self.steps.len() - self.at,
            "game_seconds": game_seconds,
            "wall_seconds": wall_seconds,
            "speed": speed,
            "fixed_fps": crate::clock::fixed_fps(),
            "steps": self.results,
        });
        match std::fs::write(&path, format!("{result:#}\n")) {
            Ok(()) => tracing::info!("Сценарий закончен, итог: {}", path.display()),
            Err(e) => {
                tracing::error!("Итог сценария не записан: {}: {e}", path.display());
                self.error.get_or_insert(format!("итог не записан: {e}"));
            }
        }
        let held = std::mem::take(&mut self.held);
        held.into_iter().map(|k| Act::Key(k, false)).collect()
    }
}

/// Что на экране, словами: герой и все надписи.
fn describe(seen: &Seen) -> String {
    let mut s = match seen.hero {
        Some(h) => format!(
            "Герой: x {:.2}, y {:.2}, {}, {}; жизни {}, монеты {}, ключи {}\n",
            h.at[0],
            h.at[1],
            if h.on_ground {
                "на земле"
            } else {
                "в воздухе"
            },
            h.anim,
            h.hp,
            h.coins,
            h.keys
        ),
        None => "Героя в сцене нет\n".to_owned(),
    };
    s.push_str("\nНа экране (место: слева, сверху, справа, снизу):\n");
    for l in &seen.labels {
        let kind = if l.button {
            "кнопка"
        } else {
            "надпись"
        };
        let [a, b, c, d] = l.rect;
        s.push_str(&format!(
            "{kind} «{}» {a:.0},{b:.0} {c:.0},{d:.0}\n",
            l.text
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-play-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Гоняет сценарий с кадром в 1/60 с; `world` получает действия и меняет, что видно.
    fn run(
        text: &str,
        dir: &Path,
        mut seen: Seen,
        mut world: impl FnMut(&Act, f64, &mut Seen),
    ) -> Scenario {
        let mut s = Scenario::new(text, dir).unwrap();
        for frame in 0..5000 {
            let now = f64::from(frame) / 60.0;
            for a in s.drive(now, &seen) {
                world(&a, now, &mut seen);
                if a == Act::Shot {
                    s.shot_done(Ok(()));
                }
            }
            if s.finished().is_some() {
                return s;
            }
        }
        panic!("сценарий не закончился: {:?}", s.results);
    }

    fn label(text: &str, button: bool, y: f32) -> Label {
        Label {
            button,
            text: text.into(),
            rect: [100.0, y, 300.0, y + 40.0],
        }
    }

    /// Нажимается кнопка, а не надпись с тем же словом; после нажатия — другой экран.
    #[test]
    fn clicks_the_button_by_its_text_and_waits_for_the_next_screen() {
        let dir = out("menu");
        let seen = Seen {
            labels: vec![label("Играть", false, 5.0), label("Играть", true, 200.0)],
            ..Seen::default()
        };
        let mut moves = Vec::new();
        let s = run(
            "# меню\nщелчок Играть\nдождаться Монеты*\nнет Играть\nснимок игра\nосмотр игра",
            &dir,
            seen,
            |a, _, seen| match a {
                Act::Move(p) => {
                    moves.push(*p);
                    seen.over = true;
                }
                Act::Click(false) => seen.labels = vec![label("Монеты: 0", false, 10.0)],
                _ => {}
            },
        );
        assert_eq!(s.finished(), Some(true), "{:?}", s.error);
        assert_eq!(moves, [[200.0, 220.0]]);
        let text = std::fs::read_to_string(dir.join("игра.txt")).unwrap();
        assert!(text.contains("надпись «Монеты: 0»"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_button_is_waited_for_and_then_reported() {
        let dir = out("none");
        let s = run(
            "щелчок Играть",
            &dir,
            Seen::default(),
            |a, now, _| {
                assert_eq!(*a, Act::Shot);
                assert!(now > FIND_WAIT, "{now}");
            },
        );
        assert_eq!(s.finished(), Some(false));
        assert_eq!(s.error.as_deref(), Some("строка 1: на экране нет «Играть»"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Кнопка едет на место: мышь ведётся за ней. Кнопка, которая не отзывается на мышь, —
    /// ошибка, а не удачный шаг.
    #[test]
    fn follows_a_moving_button_and_notices_a_dead_one() {
        let dir = out("dead");
        let seen = || Seen {
            labels: vec![label("Играть", true, 200.0)],
            ..Seen::default()
        };
        let mut clicked = Vec::new();
        let mut at = [0.0; 2];
        let s = run("щелчок Играть", &dir, seen(), |a, _, seen| match a {
            Act::Move(p) => {
                at = *p;
                seen.over = true;
                if p[1] < 225.0 {
                    seen.labels[0].rect[1] += 2.0;
                }
            }
            Act::Click(true) => clicked.push(at),
            _ => {}
        });
        assert_eq!(s.finished(), Some(true), "{:?}", s.error);
        assert_eq!(clicked, [[200.0, 225.0]]);
        let s = run("щелчок Играть", &dir, seen(), |a, _, _| {
            assert!(!matches!(a, Act::Click(_)));
        });
        let e = s.error.unwrap();
        assert!(e.contains("не нажимается"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn holds_keys_for_the_time_and_checks_the_hero() {
        let dir = out("hold");
        let (d, space) = (Input::Key(KeyCode::KeyD), Input::Key(KeyCode::Space));
        let seen = Seen {
            hero: Some(Hero {
                at: [5.0, 1.0],
                coins: 2,
                ..Hero::default()
            }),
            ..Seen::default()
        };
        let mut log = Vec::new();
        let s = run(
            "нажать D\nклавиша Пробел\nдержать A+Пробел 0.5\nотпустить D\nгерой x > 4\nгерой монеты = 2",
            &dir,
            seen,
            |a, now, _| {
                if let Act::Key(k, down) = a {
                    log.push((*k, *down, now));
                }
            },
        );
        assert_eq!(s.finished(), Some(true), "{:?}", s.error);
        let at = |k, down| -> Vec<f64> {
            let same = log.iter().filter(|(a, b, _)| (*a, *b) == (k, down));
            same.map(|(_, _, t)| *t).collect()
        };
        assert_eq!((at(d, true).len(), at(d, false).len()), (1, 1));
        let held = at(space, false)[1] - at(space, true)[1];
        assert!((0.45..0.6).contains(&held), "{held}");
        // D зажата всё это время.
        assert!(at(d, false)[0] > at(space, false)[1]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Проверка не прошла: дальше не идём, снимок и осмотр есть, зажатое отпущено.
    #[test]
    fn a_failed_check_stops_releases_keys_and_saves_the_screen() {
        let dir = out("fail");
        let (mut held, mut shots) = (0, 0);
        let s = run(
            "нажать D\nгерой жизни > 0\nждать 1",
            &dir,
            Seen::default(),
            |a, _, _| match a {
                Act::Key(_, down) => held += if *down { 1 } else { -1 },
                Act::Shot => shots += 1,
                _ => {}
            },
        );
        assert_eq!(s.finished(), Some(false));
        assert_eq!((held, shots), (0, 1));
        let json = std::fs::read_to_string(dir.join("result.json")).unwrap();
        assert!(json.contains("героя в сцене нет"), "{json}");
        assert!(json.contains("\"not_run\": 1"), "{json}");
        assert!(dir.join("ошибка.txt").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f6_turns_on_the_debug_view_with_its_signal_record() {
        // F6 — отладочный показ: сигналы предметов идут в журнал запуска.
        assert_eq!(keys("F6"), Ok(vec![Input::Key(KeyCode::F6)]));
    }

    #[test]
    fn a_key_the_game_does_not_know_is_an_error() {
        let dir = out("key");
        let mut s = Scenario::new("держать D 1\nждать 1", &dir).unwrap();
        for frame in 0..200 {
            for a in s.drive(f64::from(frame) / 60.0, &Seen::default()) {
                match a {
                    Act::Key(k, true) => s.ignored(k),
                    Act::Shot => s.shot_done(Ok(())),
                    _ => {}
                }
            }
        }
        assert_eq!(s.finished(), Some(false));
        assert!(
            s.error
                .unwrap()
                .contains("клавиша «D» в игре ничего не делает")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mistakes_in_the_file_name_the_line() {
        for (text, what) in [
            ("ждать 1\nпрыгнуть", "строка 2: не знаю шага «прыгнуть»"),
            ("держать Ы 1", "нет клавиши «Ы»"),
            ("клавиша F7", "нет клавиши «F7»"),
            ("держать D", "держать D 1.5"),
            ("герой рост > 2", "герой x > 4"),
            ("снимок ../x", "не годится"),
            ("щелчок @1", "@640,360"),
            ("щелчок сцена:1", "сцена:-0.2,0.35"),
            ("# пусто", "нет ни одного шага"),
        ] {
            let e = Scenario::new(text, Path::new(".")).err().unwrap();
            assert!(e.contains(what), "{text}: {e}");
        }
        assert!(Scenario::new("клавиша Esc\nклавиша KeyE", Path::new(".")).is_ok());
    }

    /// Шаги 3D: камера, режим, сетки и полёт с замером проходов видеокарты.
    #[test]
    fn flies_the_3d_camera_and_measures_passes() {
        let dir = out("fly3d");
        let seen = Seen {
            space_camera: Some(Cam3::default()),
            passes: vec![("тени 3D".into(), 2.0), ("края 3D".into(), 1.0)],
            gpu_ms: Some(3.0),
            rooms_ready: true,
            ..Seen::default()
        };
        let mut cams = Vec::new();
        let mut modes = Vec::new();
        let mut maps = Vec::new();
        let mut rts = Vec::new();
        let mut inner = Vec::new();
        let mut land = Vec::new();
        let mut objects = Vec::new();
        let s = run(
            "камера 1,2,3 90 -10\nрежим треугольники\nрежим по предметам\nждать сетки\nждать комнаты\nтени картами\nтени ядрами\n\
             интерьеры снимки\nинтерьеры выкл\nземля треугольниками\nкамера дом\nполёт 1 вперёд 10 поворот 90 облёт",
            &dir,
            seen,
            |a, _, seen| match a {
                Act::Camera(c) => {
                    cams.push(*c);
                    seen.space_camera = Some(*c);
                }
                Act::CameraHome => seen.space_camera = Some(Cam3::default()),
                Act::Triangles(on) => {
                    modes.push(*on);
                    seen.meshes_ready = true;
                }
                Act::ModelMaps(on) => maps.push(*on),
                Act::ModelRt(on) => rts.push(*on),
                Act::Interiors(m) => inner.push(*m),
                Act::ByObject(on) => objects.push(*on),
                Act::TerrainMesh(on) => land.push(*on),
                _ => {}
            },
        );
        assert_eq!(s.finished(), Some(true), "{:?}", s.error);
        assert_eq!(modes, [true, true]);
        assert_eq!(objects, [false, true]);
        assert_eq!(maps, [true, false]);
        assert_eq!(rts, [false, true]);
        assert_eq!(inner, [Some(reyvec_gpu::InteriorMode::Views), None]);
        assert_eq!(land, [true]);
        let first = cams[0];
        assert_eq!(first.eye, [1.0, 2.0, 3.0]);
        assert!((first.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Полёт начат с камеры «дом» (нуль): вдоль −Z 10 м и поворот на четверть.
        let last = *cams.last().unwrap();
        assert!((last.eye[2] + 10.0).abs() < 1e-4, "{last:?}");
        assert!((last.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let fly = s.results.last().unwrap();
        assert_eq!(fly["name"], "облёт");
        assert_eq!(fly["gpu_mean_ms"], 3.0);
        assert_eq!(fly["passes"][0]["pass"], "тени 3D");
        assert_eq!(fly["passes"][0]["ms"], 2.0);
        assert_eq!(fly["passes"][1]["pass"], "края 3D");
    }

    #[test]
    fn rejects_bad_3d_steps() {
        for bad in [
            "камера 1,2 0 0",
            "камера 1,2,3 0 95",
            "камера где-то",
            "полёт 0 вперёд 5 x",
            "полёт 3 вперёд",
            "режим ракеты",
            "тени пятнами",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
