//! Сценарии: редактор сам выполняет шаги из файла, без мыши и клавиатуры.
//!
//! Нужны для проверок на настоящей видеокарте: открыть вкладку, нажать кнопку, подождать,
//! снять кадр, померить скорость. Кнопки и поля находятся по надписям (дерево доступности
//! egui, как у программы чтения с экрана), поэтому сценарий переживает перестановку панелей.
//! Запуск: `reyvec-editor --project <папка> --scenario <файл> --out <папка>`. Проект при этом
//! открывается копией во временной папке (`main.rs`): сценарий не портит чужую работу.
//!
//! Файл — шаг на строку, `#` — пояснение:
//!
//! ```text
//! щелчок Логика              надпись целиком; «#2» — вторая такая сверху
//! щелчок Text*               «*» в конце — хватит начала надписи
//! щелчок @640,360            точка окна; так же: правый, двойной, навести
//! тащить @100,200 -> Корзина
//! зажать Играть              кнопка мыши остаётся нажатой, пока нет «отпустить»
//! отпустить
//! колесо -3 @640,360         без места — где мышь
//! текст привет               в поле, где курсор
//! клавиша Ctrl+Shift+S
//! ждать 1.5                  секунды
//! дождаться Готово           пока надпись не появится (до 20 с)
//! есть Сохранить             проверка: надпись на экране
//! нет Ошибка                 проверка: такой надписи нет
//! снимок калькулятор         калькулятор.png
//! осмотр калькулятор         калькулятор.txt: всё, что на экране, и что обрезано
//! замер 5 логика             скорость кадра за 5 секунд
//! ```
//!
//! Кнопки и надписи экрана игры, живущего в «Симуляции» «Интерфейса», тоже находятся по
//! надписи. Прокрученное за край не в счёт: человек этого не видит и не нажмёт.
//!
//! Шаг не удался — сценарий останавливается, снимает `ошибка.png` и `ошибка.txt`. Итог по
//! шагам лежит в `result.json`. Здесь только решения «что сделать в этом кадре»; окно и
//! видеокарту обслуживает `mod.rs`, поэтому тесты гоняют сценарий без окна.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use egui::accesskit::{Node, Role};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};

use reyvec_ui::UiLabel;

/// Сколько ждать, пока нужная надпись появится и станет доступна, секунд.
const FIND_WAIT: f64 = 5.0;
/// То же для «дождаться».
const LONG_WAIT: f64 = 20.0;
/// Сколько ждать снимок от видеокарты, секунд.
const SHOT_WAIT: f64 = 10.0;
/// Пустых кадров после каждого шага: интерфейс успокоился.
const SETTLE: u32 = 4;

/// Что нашлось на экране: роль, надпись, значение, место.
#[derive(Clone, Debug)]
pub(super) struct Widget {
    pub role: Role,
    pub label: String,
    pub value: String,
    pub rect: Rect,
    pub disabled: bool,
    /// Виден ли человеку: прокрученное за край egui тоже перечисляет.
    seen: bool,
}

pub(super) fn widget(n: &Node) -> Option<Widget> {
    let b = n.bounds()?;
    Some(Widget {
        role: n.role(),
        label: n.label().unwrap_or_default().to_owned(),
        value: n.value().unwrap_or_default().to_owned(),
        rect: Rect::from_min_max(
            pos2(b.x0 as f32, b.y0 as f32),
            pos2(b.x1 as f32, b.y1 as f32),
        ),
        disabled: n.is_disabled(),
        seen: true,
    })
}

/// Куда нажать.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    /// Надпись и которая по счёту сверху (с нуля).
    Label(String, usize),
    Point(Pos2),
}

#[derive(Clone, Debug, PartialEq)]
enum Cmd {
    Click {
        at: Target,
        button: PointerButton,
        times: u32,
    },
    Hover(Target),
    Drag(Target, Target),
    /// Нажать и держать кнопку мыши.
    Hold(Target),
    Release,
    Wheel(f32, Option<Target>),
    Type(String),
    Press(Modifiers, Key),
    /// Держать клавишу столько секунд (герой 3D в «Тесте» уровня, Жн.27).
    HoldKey(Key, f64),
    Wait(f64),
    WaitFor(String),
    Check {
        label: String,
        present: bool,
    },
    Shot(String),
    Look(String),
    Measure(f64, String),
}

#[derive(Clone, Debug)]
struct Step {
    line: usize,
    text: String,
    cmd: Cmd,
}

fn target(s: &str) -> Result<Target, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("не сказано, где: нужна надпись или @x,y".into());
    }
    if let Some(p) = s.strip_prefix('@') {
        let (x, y) = p
            .split_once(',')
            .ok_or(format!("место «{s}» пишется как @640,360"))?;
        let n = |v: &str| {
            v.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(format!("место «{s}»: «{v}» не число"))
        };
        return Ok(Target::Point(pos2(n(x)?, n(y)?)));
    }
    if let Some((label, n)) = s.rsplit_once(" #")
        && let Ok(n @ 1..) = n.parse::<usize>()
    {
        return Ok(Target::Label(label.trim().to_owned(), n - 1));
    }
    Ok(Target::Label(s.to_owned(), 0))
}

fn seconds(s: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (0.0..=600.0).contains(v))
        .ok_or(format!("«{s}» — не число секунд от 0 до 600"))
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

fn key(s: &str) -> Result<(Modifiers, Key), String> {
    let mut mods = Modifiers::NONE;
    let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let last = parts.pop().unwrap_or_default();
    for p in parts {
        mods |= match p.to_lowercase().as_str() {
            "ctrl" => Modifiers::CTRL | Modifiers::COMMAND,
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            _ => return Err(format!("«{p}»: бывает Ctrl, Shift и Alt")),
        };
    }
    let key = Key::from_name(last).ok_or(format!("нет клавиши «{last}»"))?;
    Ok((mods, key))
}

fn command(text: &str) -> Result<Cmd, String> {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let rest = rest.trim();
    let click = |button, times| target(rest).map(|at| Cmd::Click { at, button, times });
    let label = || match rest {
        "" => Err("нужна надпись".to_owned()),
        s => Ok(s.to_owned()),
    };
    let check = |present| label().map(|label| Cmd::Check { label, present });
    match word.to_lowercase().as_str() {
        "щелчок" => click(PointerButton::Primary, 1),
        "двойной" => click(PointerButton::Primary, 2),
        "правый" => click(PointerButton::Secondary, 1),
        "навести" => target(rest).map(Cmd::Hover),
        "тащить" => {
            let (a, b) = rest
                .split_once("->")
                .ok_or("пишется как: тащить откуда -> куда")?;
            Ok(Cmd::Drag(target(a)?, target(b)?))
        }
        "зажать" => target(rest).map(Cmd::Hold),
        "отпустить" if rest.is_empty() => Ok(Cmd::Release),
        "отпустить" => Err("«отпустить» пишется без надписи".into()),
        "колесо" => {
            let (n, at) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let steps = n
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(format!("«{n}» — не число щелчков колеса"))?;
            let at = (!at.trim().is_empty()).then(|| target(at)).transpose()?;
            Ok(Cmd::Wheel(steps, at))
        }
        "текст" => label().map(Cmd::Type),
        "клавиша" => key(rest).map(|(m, k)| Cmd::Press(m, k)),
        "держать" => {
            let (k, s) = rest
                .rsplit_once(char::is_whitespace)
                .ok_or("пишется как: держать W 1.5")?;
            let (_, k) = key(k.trim())?;
            Ok(Cmd::HoldKey(k, seconds(s)?))
        }
        "ждать" => seconds(rest).map(Cmd::Wait),
        "дождаться" => label().map(Cmd::WaitFor),
        "есть" => check(true),
        "нет" => check(false),
        "снимок" => file_name(rest).map(Cmd::Shot),
        "осмотр" => file_name(rest).map(Cmd::Look),
        "замер" => {
            let (n, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            Ok(Cmd::Measure(seconds(n)?, name.trim().to_owned()))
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

/// Скорость кадра за время замера, миллисекунды.
fn pace(mut ms: Vec<f64>) -> Option<serde_json::Value> {
    if ms.is_empty() {
        return None;
    }
    ms.sort_by(f64::total_cmp);
    let total: f64 = ms.iter().sum();
    let at = |share: f64| ms[((ms.len() - 1) as f64 * share).round() as usize];
    Some(serde_json::json!({
        "frames": ms.len(),
        "fps": ms.len() as f64 * 1000.0 / total.max(f64::EPSILON),
        "median_ms": at(0.5),
        "p99_ms": at(0.99),
        "worst_ms": ms[ms.len() - 1],
    }))
}

/// Надпись, которую видно не целиком.
#[derive(Clone, Debug)]
struct Cut {
    text: String,
    rect: Rect,
    why: &'static str,
}

/// Ищет в нарисованном обрезанные надписи. По высоте не смотрим: строка у края прокрутки
/// видна наполовину всегда.
fn find_cuts(shape: &egui::Shape, clip: Rect, out: &mut Vec<Cut>) {
    match shape {
        egui::Shape::Vec(v) => v.iter().for_each(|s| find_cuts(s, clip, out)),
        egui::Shape::Text(t) => {
            let rect = t.galley.rect.translate(t.pos.to_vec2());
            let text = t.galley.text();
            if text.trim().is_empty() || !clip.intersects(rect) {
                return;
            }
            let why = if t.galley.elided {
                "сокращена многоточием"
            } else if rect.right() > clip.right() + 1.0 || rect.left() < clip.left() - 1.0 {
                "обрезана сбоку"
            } else {
                return;
            };
            out.push(Cut {
                text: text.lines().next().unwrap_or_default().to_owned(),
                rect,
                why,
            });
        }
        _ => {}
    }
}

/// Собирает нарисованное: где оно и какой частью видно.
fn find_drawn(shape: &egui::Shape, clip: Rect, out: &mut Vec<(Rect, Rect)>) {
    if let egui::Shape::Vec(v) = shape {
        v.iter().for_each(|s| find_drawn(s, clip, out));
        return;
    }
    let rect = shape.visual_bounding_rect();
    if rect.is_finite() && !rect.is_negative() {
        out.push((rect, rect.intersect(clip)));
    }
}

/// Видно ли виджет: его собственный рисунок (не фон под ним) попал в окно. `None` —
/// рисунка нет вовсе: спрятан целиком или рисовать нечего.
fn visible(w: Rect, drawn: &[(Rect, Rect)]) -> Option<bool> {
    let own = w.expand(6.0);
    let mut found = None;
    for (rect, shown) in drawn {
        if own.contains_rect(*rect) {
            let yes = shown.is_positive() && shown.intersect(w).is_positive();
            if yes {
                return Some(true);
            }
            found = Some(false);
        }
    }
    found
}

fn clickable(r: Role) -> bool {
    !matches!(
        r,
        Role::Label | Role::TextRun | Role::Window | Role::GenericContainer | Role::Unknown
    )
}

/// Сверху вниз, потом слева направо.
fn by_place(a: &Widget, b: &Widget) -> std::cmp::Ordering {
    (a.rect.top().total_cmp(&b.rect.top())).then(a.rect.left().total_cmp(&b.rect.left()))
}

fn place(r: Rect) -> String {
    format!(
        "{:.0},{:.0} {:.0}×{:.0}",
        r.left(),
        r.top(),
        r.width(),
        r.height()
    )
}

/// Что окну сделать в этом кадре.
#[derive(Debug, Default)]
pub(super) struct Orders {
    pub events: Vec<Event>,
    /// Попросить у видеокарты снимок окна.
    pub shot: bool,
    /// Щелчки колеса для сцены под мышью (её камеру двигает окно, а не egui).
    pub wheel: Option<(f64, Pos2)>,
}

enum Outcome {
    Done,
    Again,
    Fail(String),
}

/// Выполняет сценарий кадр за кадром.
pub(super) struct Runner {
    out: PathBuf,
    steps: Vec<Step>,
    at: usize,
    /// Когда начался нынешний шаг.
    since: Option<f64>,
    settle: u32,
    queue: VecDeque<Orders>,
    widgets: Vec<Widget>,
    cuts: Vec<Cut>,
    /// Надписи игры, которые вылезли из своих кнопок.
    stuck_out: Vec<(String, Rect)>,
    mouse: Pos2,
    /// Свой буфер обмена: буфер Windows сценарий не трогает.
    clipboard: String,
    last_frame: Option<f64>,
    frames_ms: Vec<f64>,
    gpu_ms: Option<f64>,
    /// Куда сохранить снимок, который ждём.
    shot: Option<PathBuf>,
    shot_result: Option<Result<(), String>>,
    results: Vec<serde_json::Value>,
    problems: Vec<String>,
    error: Option<String>,
    /// Шаг не удался: осталось снять, что было на экране.
    failing: bool,
    finished: bool,
}

impl Runner {
    fn new(text: &str, out: &Path) -> Result<Self, String> {
        Ok(Self {
            out: out.to_path_buf(),
            steps: parse(text)?,
            at: 0,
            since: None,
            // Первые кадры: шрифты, раскладка, камера.
            settle: 10,
            queue: VecDeque::new(),
            widgets: Vec::new(),
            cuts: Vec::new(),
            stuck_out: Vec::new(),
            mouse: Pos2::ZERO,
            clipboard: String::new(),
            last_frame: None,
            frames_ms: Vec::new(),
            gpu_ms: None,
            shot: None,
            shot_result: None,
            results: Vec::new(),
            problems: Vec::new(),
            error: None,
            failing: false,
            finished: false,
        })
    }

    /// Читает сценарий и готовит папку итогов.
    pub fn open(file: &Path, out: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("не прочитать сценарий «{}»: {e}", file.display()))?;
        let runner = Self::new(&text, out).map_err(|e| format!("{}: {e}", file.display()))?;
        std::fs::create_dir_all(out)
            .map_err(|e| format!("не создать папку «{}»: {e}", out.display()))?;
        // Итог прошлого прогона не должен сойти за нынешний.
        for old in ["result.json", "ошибка.png", "ошибка.txt"] {
            let _ = std::fs::remove_file(out.join(old));
        }
        Ok(runner)
    }

    /// `Some(удался ли)`, когда всё выполнено.
    pub fn finished(&self) -> Option<bool> {
        self.finished.then_some(self.error.is_none())
    }

    /// Куда сохранить снимок, когда видеокарта его отдаст.
    pub fn shot_path(&self) -> Option<&Path> {
        self.shot.as_deref()
    }

    pub fn shot_done(&mut self, result: Result<(), String>) {
        self.shot_result = Some(result);
    }

    /// Предупреждения и ошибки движка за время сценария — в итог.
    pub fn note_problem(&mut self, text: &str) {
        self.problems.push(text.to_owned());
    }

    pub fn note_gpu(&mut self, ms: Option<f64>) {
        self.gpu_ms = ms;
    }

    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    /// Идёт замер: лишнюю работу (дерево надписей) окно на это время выключает.
    pub fn measuring(&self) -> bool {
        let next = self.steps.get(self.at).map(|s| &s.cmd);
        self.since.is_some() && matches!(next, Some(Cmd::Measure(..)))
    }

    /// Текст, который интерфейс положил в буфер обмена.
    pub fn copied(&mut self, text: String) {
        self.clipboard = text;
    }

    /// Запоминает, что нарисовано в прошедшем кадре.
    pub fn see(&mut self, out: &egui::FullOutput) {
        if let Some(u) = &out.platform_output.accesskit_update {
            self.stuck_out.clear();
            self.widgets = u.nodes.iter().filter_map(|(_, n)| widget(n)).collect();
        }
        // Разбирать рисунок каждый кадр дорого и испортило бы замер: только перед осмотром.
        if !self.measuring() {
            self.cuts.clear();
            let mut drawn = Vec::new();
            for s in &out.shapes {
                find_cuts(&s.shape, s.clip_rect, &mut self.cuts);
                find_drawn(&s.shape, s.clip_rect, &mut drawn);
            }
            for w in &mut self.widgets {
                // За краем прокрутки egui не рисует вовсе: кнопка или надпись без рисунка
                // человеку не видна. Граница панелей и полоса прокрутки бывают без рисунка
                // и на виду.
                let bare = matches!(w.role, Role::Splitter | Role::ScrollBar | Role::Unknown);
                w.seen = w.rect.is_positive() && visible(w.rect, &drawn).unwrap_or(bare);
            }
        }
    }

    /// Кнопки и надписи экрана игры, живущего в «Симуляции»: egui о них не знает. Звать
    /// после [`Self::see`]; `at` — где экран в окне.
    pub fn see_game(&mut self, at: Rect, ppp: f32, blocks: Vec<UiLabel>) {
        for b in blocks {
            let [x0, y0, x1, y1] = b.rect.map(|v| v / ppp);
            let rect = Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)).translate(at.min.to_vec2());
            if b.sticks_out {
                self.stuck_out.push((b.text.clone(), rect));
            }
            self.widgets.push(Widget {
                role: if b.button { Role::Button } else { Role::Label },
                label: b.text,
                value: String::new(),
                rect,
                disabled: false,
                seen: true,
            });
        }
    }

    /// Видимые виджеты с надписью `text` (со звёздочкой в конце — с таким началом). Есть
    /// кнопки — простые подписи не в счёт.
    fn all(&self, text: &str) -> Vec<&Widget> {
        let start = text.strip_suffix('*').filter(|t| !t.is_empty());
        let same = |s: &str| start.map_or(s == text, |t| s.starts_with(t));
        let mut v: Vec<&Widget> = self
            .widgets
            .iter()
            .filter(|w| w.seen && w.role != Role::TextRun)
            .filter(|w| same(&w.label) || same(&w.value))
            .collect();
        if v.iter().any(|w| clickable(w.role)) {
            v.retain(|w| clickable(w.role));
        }
        v.sort_by(|a, b| by_place(a, b));
        v
    }

    fn locate(&self, t: &Target) -> Result<Pos2, String> {
        match t {
            Target::Point(p) => Ok(*p),
            Target::Label(text, nth) => {
                let all = self.all(text);
                let w = all.get(*nth).ok_or_else(|| match all.len() {
                    0 => format!("на экране нет «{text}»"),
                    n => format!("«{text}» на экране только {n}, а нужна №{}", nth + 1),
                })?;
                if w.disabled {
                    return Err(format!("«{text}» сейчас недоступна"));
                }
                Ok(w.rect.center())
            }
        }
    }

    fn events(&mut self, events: Vec<Event>) {
        self.queue.push_back(Orders {
            events,
            ..Default::default()
        });
    }

    fn button(&mut self, button: PointerButton, pressed: bool) {
        let pos = self.mouse;
        self.events(vec![Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn move_to(&mut self, at: Pos2) {
        self.mouse = at;
        self.events(vec![Event::PointerMoved(at)]);
    }

    fn press(&mut self, mods: Modifiers, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: mods,
        };
        // Буфер обмена окно отдаёт egui своими событиями, а не клавишами.
        let down = match key {
            Key::C if mods.command => Event::Copy,
            Key::X if mods.command => Event::Cut,
            Key::V if mods.command => Event::Paste(self.clipboard.clone()),
            _ => event(true),
        };
        self.events(vec![Event::ModifiersChanged(mods), down]);
        self.events(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }

    /// Что сделать в этом кадре. `now` — секунды с начала работы окна.
    pub fn drive(&mut self, now: f64) -> Orders {
        if let Some(before) = self.last_frame.replace(now) {
            self.frames_ms.push((now - before) * 1000.0);
        }
        if self.finished {
            return Orders::default();
        }
        if let Some(o) = self.queue.pop_front() {
            return o;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return Orders::default();
        }
        if self.failing {
            return self.capture_failure(now);
        }
        let Some(step) = self.steps.get(self.at).cloned() else {
            self.finish();
            return Orders::default();
        };
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if first {
            tracing::info!("Сценарий, строка {}: {}", step.line, step.text);
            self.frames_ms.clear();
        }
        match self.run(&step.cmd, first, now - since) {
            Outcome::Again => {
                return Orders {
                    shot: first && matches!(step.cmd, Cmd::Shot(_)),
                    ..Default::default()
                };
            }
            Outcome::Done => {
                self.record(&step, now - since, None);
                self.at += 1;
            }
            Outcome::Fail(e) => {
                tracing::error!("Сценарий остановлен, строка {}: {e}", step.line);
                self.record(&step, now - since, Some(&e));
                self.error = Some(format!("строка {}: {e}", step.line));
                self.failing = true;
            }
        }
        self.since = None;
        self.settle = SETTLE;
        self.queue.pop_front().unwrap_or_default()
    }

    fn record(&mut self, step: &Step, took: f64, error: Option<&str>) {
        let mut r = serde_json::json!({
            "line": step.line,
            "step": step.text,
            "ok": error.is_none(),
            "seconds": took,
        });
        if let Some(e) = error {
            r["error"] = e.into();
        }
        if let (Cmd::Measure(_, name), None) = (&step.cmd, error) {
            r["name"] = name.as_str().into();
            r["gpu_ms"] = self.gpu_ms.into();
            r["pace"] = pace(std::mem::take(&mut self.frames_ms)).into();
        }
        self.results.push(r);
    }

    fn run(&mut self, cmd: &Cmd, first: bool, waited: f64) -> Outcome {
        // Место ищем, пока не появится: вкладка могла ещё не открыться.
        macro_rules! find {
            ($t:expr) => {
                match self.locate($t) {
                    Ok(p) => p,
                    Err(_) if waited < FIND_WAIT => return Outcome::Again,
                    Err(e) => return Outcome::Fail(e),
                }
            };
        }
        match cmd {
            Cmd::Click { at, button, times } => {
                let p = find!(at);
                self.move_to(p);
                for _ in 0..*times {
                    self.button(*button, true);
                    self.button(*button, false);
                }
            }
            Cmd::Hover(at) => {
                let p = find!(at);
                self.move_to(p);
            }
            Cmd::Drag(from, to) => {
                let (a, b) = (find!(from), find!(to));
                self.move_to(a);
                self.button(PointerButton::Primary, true);
                for k in 1..=12 {
                    self.move_to(a + (b - a) * (k as f32 / 12.0));
                }
                self.button(PointerButton::Primary, false);
            }
            Cmd::Hold(t) => {
                let p = find!(t);
                self.move_to(p);
                self.button(PointerButton::Primary, true);
            }
            Cmd::Release => self.button(PointerButton::Primary, false),
            Cmd::Wheel(steps, at) => {
                if let Some(t) = at {
                    let p = find!(t);
                    self.move_to(p);
                }
                self.queue.push_back(Orders {
                    events: vec![Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0.0, *steps),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    }],
                    wheel: Some((f64::from(*steps), self.mouse)),
                    shot: false,
                });
            }
            Cmd::Type(text) => self.events(vec![Event::Text(text.clone())]),
            Cmd::Press(mods, key) => self.press(*mods, *key),
            Cmd::HoldKey(key, s) => {
                let event = |pressed| Event::Key {
                    key: *key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                if first {
                    self.events(vec![event(true)]);
                }
                if waited < *s {
                    return Outcome::Again;
                }
                self.events(vec![event(false)]);
            }
            Cmd::Wait(s) | Cmd::Measure(s, _) => {
                if waited < *s {
                    return Outcome::Again;
                }
            }
            Cmd::WaitFor(label) => {
                if self.all(label).is_empty() {
                    if waited < LONG_WAIT {
                        return Outcome::Again;
                    }
                    return Outcome::Fail(format!("не дождался «{label}» за {LONG_WAIT} с"));
                }
            }
            Cmd::Check { label, present } => {
                if self.all(label).is_empty() == *present {
                    if waited < FIND_WAIT {
                        return Outcome::Again;
                    }
                    return Outcome::Fail(if *present {
                        format!("на экране нет «{label}»")
                    } else {
                        format!("на экране есть «{label}», а не должно быть")
                    });
                }
            }
            Cmd::Shot(name) => return self.wait_shot(name, first, waited),
            Cmd::Look(name) => {
                if let Err(e) = self.write_look(name) {
                    return Outcome::Fail(e);
                }
            }
        }
        Outcome::Done
    }

    fn wait_shot(&mut self, name: &str, first: bool, waited: f64) -> Outcome {
        if first {
            self.shot = Some(self.out.join(format!("{name}.png")));
            self.shot_result = None;
            return Outcome::Again;
        }
        let result = match self.shot_result.take() {
            None if waited < SHOT_WAIT => return Outcome::Again,
            None => Err("видеокарта его не отдала".to_owned()),
            Some(r) => r,
        };
        self.shot = None;
        match result {
            Ok(()) => Outcome::Done,
            Err(e) => Outcome::Fail(format!("снимка «{name}» нет: {e}")),
        }
    }

    /// После сбоя: что было на экране — картинкой и списком.
    fn capture_failure(&mut self, now: f64) -> Orders {
        let first = self.since.is_none();
        let since = *self.since.get_or_insert(now);
        if first && let Err(e) = self.write_look("ошибка") {
            tracing::error!("{e}");
        }
        match self.wait_shot("ошибка", first, now - since) {
            Outcome::Again => {
                return Orders {
                    shot: first,
                    ..Default::default()
                };
            }
            Outcome::Done => {}
            Outcome::Fail(e) => tracing::error!("{e}"),
        }
        self.finish();
        Orders::default()
    }

    fn finish(&mut self) {
        let result = serde_json::json!({
            "ok": self.error.is_none(),
            "error": self.error,
            "steps": self.results,
            "not_run": self.steps.len() - self.results.len(),
            "log_problems": self.problems,
        });
        let path = self.out.join("result.json");
        let text = serde_json::to_string_pretty(&result).unwrap_or_default();
        if let Err(e) = super::disk::write(&path, text) {
            let e = format!("итог «{}» не записан: {e}", path.display());
            tracing::error!("{e}");
            self.error.get_or_insert(e);
        }
        self.finished = true;
        tracing::info!("Сценарий закончен, итог: {}", path.display());
    }

    fn write_look(&self, name: &str) -> Result<(), String> {
        let path = self.out.join(format!("{name}.txt"));
        super::disk::write(&path, self.look())
            .map_err(|e| format!("осмотр «{}» не записан: {e}", path.display()))
    }

    /// Осмотр экрана: сначала подозрительное, потом всё, что есть.
    fn look(&self) -> String {
        let mut out = String::from("Подозрительное:\n");
        let bad = self.suspicious();
        if bad.is_empty() {
            out.push_str("  ничего\n");
        }
        for b in bad {
            out.push_str(&format!("  {b}\n"));
        }
        out.push_str("\nНа экране (место: слева,сверху ширина×высота):\n");
        let mut all: Vec<&Widget> = self
            .widgets
            .iter()
            .filter(|w| w.seen && w.role != Role::TextRun)
            .filter(|w| !(w.label.is_empty() && w.value.is_empty()) || clickable(w.role))
            .collect();
        all.sort_by(|a, b| by_place(a, b));
        for w in all {
            out.push_str(&format!("  {:?} «{}»", w.role, w.label));
            if !w.value.is_empty() {
                out.push_str(&format!(" = «{}»", w.value));
            }
            out.push_str(&format!(" [{}]", place(w.rect)));
            if w.disabled {
                out.push_str(" недоступна");
            }
            out.push('\n');
        }
        out
    }

    fn suspicious(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .cuts
            .iter()
            .map(|c| format!("надпись «{}» {} [{}]", c.text, c.why, place(c.rect)))
            .collect();
        for (text, rect) in &self.stuck_out {
            out.push(format!(
                "надпись игры «{text}» вылезает из кнопки [{}]",
                place(*rect)
            ));
        }
        let buttons: Vec<&Widget> = self
            .widgets
            .iter()
            .filter(|w| w.seen && w.role == Role::Button)
            .collect();
        for (i, a) in buttons.iter().enumerate() {
            if a.label.is_empty() && a.value.is_empty() {
                out.push(format!("кнопка без надписи [{}]", place(a.rect)));
            }
            for b in &buttons[i + 1..] {
                let both = a.rect.intersect(b.rect);
                let inside = a.rect.contains_rect(b.rect) || b.rect.contains_rect(a.rect);
                let small = a.rect.area().min(b.rect.area());
                if both.is_positive() && !inside && both.area() > small * 0.25 {
                    out.push(format!(
                        "кнопки «{}» и «{}» наехали друг на друга [{}]",
                        a.label,
                        b.label,
                        place(both)
                    ));
                }
            }
        }
        out
    }
}

/// Папки, которых в копии проекта не нужно: сборка и снимки.
const NOT_COPIED: [&str; 3] = ["target", "dist", "snapshots"];

/// Копирует проект для сценария. Скрытые папки (`.git`, `.backups`) и сборка не нужны.
pub(crate) fn copy_project(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        let text = name.to_string_lossy();
        if e.file_type()?.is_dir() {
            if text.starts_with('.') || NOT_COPIED.contains(&text.as_ref()) {
                continue;
            }
            copy_project(&e.path(), &to.join(&name))?;
        } else {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("reyvec-scenario-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Маленькое окно: кнопка открывает надпись, поле, недоступная кнопка.
    struct App {
        ctx: egui::Context,
        pressed: u32,
        text: String,
    }

    impl App {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            Self {
                ctx,
                pressed: 0,
                text: String::new(),
            }
        }

        /// Гоняет сценарий до конца, по 20 мс на кадр; снимки «сохраняются» сразу.
        fn run(&mut self, r: &mut Runner) -> bool {
            for n in 0..20_000 {
                let orders = r.drive(f64::from(n) * 0.02);
                if orders.shot {
                    r.shot_done(Ok(()));
                }
                if let Some(ok) = r.finished() {
                    return ok;
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                    events: orders.events,
                    focused: true,
                    ..Default::default()
                };
                let (pressed, text) = (&mut self.pressed, &mut self.text);
                let mut out = self.ctx.run_ui(input, |ui| {
                    if ui.button("Открыть").clicked() {
                        *pressed += 1;
                    }
                    if *pressed > 0 {
                        ui.label("Открыто");
                    }
                    ui.add_enabled(false, egui::Button::new("Закрыто"));
                    let field = ui.text_edit_singleline(text);
                    field.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Имя")
                    });
                });
                r.see(&out);
                out.textures_delta.clear();
            }
            panic!("сценарий не закончился");
        }
    }

    fn result(dir: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.join("result.json")).unwrap()).unwrap()
    }

    #[test]
    fn steps_are_parsed() {
        let s =
            parse("# проба\n\nщелчок Играть #2\nтащить @1,2 -> Корзина\nклавиша Ctrl+S\n").unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].line, 3);
        assert_eq!(
            s[0].cmd,
            Cmd::Click {
                at: Target::Label("Играть".into(), 1),
                button: PointerButton::Primary,
                times: 1
            }
        );
        assert_eq!(
            s[1].cmd,
            Cmd::Drag(
                Target::Point(pos2(1.0, 2.0)),
                Target::Label("Корзина".into(), 0)
            )
        );
        assert!(matches!(s[2].cmd, Cmd::Press(m, Key::S) if m.command));
    }

    #[test]
    fn bad_steps_name_the_line() {
        for bad in [
            "прыгнуть",
            "щелчок",
            "щелчок @1",
            "ждать долго",
            "ждать -1",
            "клавиша Ctrl+Ы",
            "снимок ../чужое",
            "тащить А Б",
            "зажать",
            "отпустить Играть",
            "держать W",
            "держать Ы 1",
        ] {
            let e = parse(&format!("ждать 1\n{bad}")).unwrap_err();
            assert!(e.starts_with("строка 2:"), "{bad}: {e}");
        }
        assert!(parse("# пусто").is_err());
    }

    #[test]
    fn a_scenario_presses_types_and_measures() {
        let dir = out("ok");
        let mut app = App::new();
        let mut r = Runner::new(
            "нет Открыто\nщелчок Открыть\nдождаться Открыто\nщелчок Имя\nтекст привет\n\
             клавиша Backspace\nснимок кадр\nосмотр экран\nзамер 1 пусто",
            &dir,
        )
        .unwrap();
        assert!(app.run(&mut r), "{:?}", r.error);
        assert_eq!(app.pressed, 1);
        assert_eq!(app.text, "приве");
        let res = result(&dir);
        assert_eq!(res["ok"], true);
        let pace = &res["steps"][8]["pace"];
        assert!((pace["fps"].as_f64().unwrap() - 50.0).abs() < 1.0, "{pace}");
        let look = std::fs::read_to_string(dir.join("экран.txt")).unwrap();
        assert!(
            look.contains("«Закрыто»") && look.contains("недоступна"),
            "{look}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_step_stops_and_tells_why() {
        for (step, why) in [
            ("щелчок Нету", "на экране нет «Нету»"),
            ("щелчок Закрыто", "недоступна"),
            ("нет Открыть", "не должно быть"),
            ("щелчок Открыть #2", "только 1"),
        ] {
            let dir = out("fail");
            let mut app = App::new();
            let mut r = Runner::new(&format!("{step}\nщелчок Открыть"), &dir).unwrap();
            assert!(!app.run(&mut r), "{step}");
            assert_eq!(app.pressed, 0, "после сбоя шаги не идут");
            let res = result(&dir);
            assert_eq!(res["ok"], false);
            assert_eq!(res["not_run"], 1);
            let e = res["error"].as_str().unwrap();
            assert!(e.contains(why), "{step}: {e}");
            assert!(dir.join("ошибка.txt").is_file());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn the_look_finds_cut_text() {
        let dir = out("cut");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut r = Runner::new("осмотр экран", &dir).unwrap();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(80.0, 100.0))),
            ..Default::default()
        };
        let mut seen = ctx.run_ui(input, |ui| {
            ui.add(egui::Label::new("Очень длинная надпись, которой тесно").truncate());
            ui.label("ok");
        });
        r.see(&seen);
        seen.textures_delta.clear();
        let bad = r.suspicious();
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("многоточием"), "{bad:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Прокрученное за край не находится, начало надписи — только со звёздочкой, экран
    /// игры виден наравне с редактором.
    #[test]
    fn only_what_a_person_sees_is_found() {
        let dir = out("seen");
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut r = Runner::new("ждать 1", &dir).unwrap();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(60.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for i in 0..30 {
                            ui.label(format!("строка {i}"));
                            let _ = ui.button(format!("кнопка {i}"));
                        }
                    });
                let _ = ui.button("Готово к игре");
            });
            r.see(&out);
            out.textures_delta.clear();
        }
        assert!(r.all("строка 0").is_empty(), "прокручена за край");
        assert!(r.all("кнопка 0").is_empty(), "прокручена за край");
        assert_eq!(r.all("кнопка 29").len(), 1);
        assert!(r.all("Готово").is_empty());
        assert_eq!(r.all("Готово*").len(), 1);

        let block = |button, text: &str, rect, sticks_out| UiLabel {
            button,
            text: text.into(),
            rect,
            sticks_out,
        };
        r.see_game(
            Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 100.0)),
            2.0,
            vec![
                block(true, "7", [20.0, 20.0, 60.0, 60.0], false),
                block(false, "7", [20.0, 20.0, 80.0, 60.0], true),
            ],
        );
        let seven = r.locate(&Target::Label("7".into(), 0)).unwrap();
        assert_eq!(seven, pos2(120.0, 70.0), "середина кнопки в точках окна");
        let bad = r.suspicious();
        assert!(bad.iter().any(|b| b.contains("вылезает")), "{bad:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_copy_leaves_out_builds_and_history() {
        let dir = out("copy");
        let from = dir.join("проект");
        for d in ["scenes/a", "target", ".git", ".backups"] {
            std::fs::create_dir_all(from.join(d)).unwrap();
            std::fs::write(from.join(d).join("f.txt"), "x").unwrap();
        }
        std::fs::write(from.join("project.ron"), "()").unwrap();
        let to = dir.join("копия");
        copy_project(&from, &to).unwrap();
        assert!(to.join("scenes/a/f.txt").is_file() && to.join("project.ron").is_file());
        for d in ["target", ".git", ".backups"] {
            assert!(!to.join(d).exists(), "{d}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
