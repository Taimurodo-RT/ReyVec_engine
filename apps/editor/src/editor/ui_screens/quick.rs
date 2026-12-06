//! Быстрые панели текстового режима (И.14б): правой панели в тексте нет, значения правят
//! маленькие всплывающие окна прямо у кода.
//!
//! Открыть: квадратик цвета перед `#RRGGBB` в тексте, Ctrl+щелчок по значению или
//! Ctrl+Пробел, когда курсор стоит на значении. Esc или щелчок мимо — закрыть. Правка в
//! панели сразу меняет текст (через [`super::text::CHECK_AFTER`] он проверится и
//! запишется, как набранный руками), поэтому Ctrl+Z отменяет её как обычную правку.
//!
//! Панели: цвет (№1 плана) и число (№2) — И.14б; в скобках модификаторов (И.14е1):
//! размер `.size` (№3), место `.align` (№4), отступы `.padding` / `.margin` (№5), тень и
//! свечение (№9), плавность `.transition` (№15). В скобках вызова (И.14е2): `gradient`
//! (№8), `image` / `shape` / `frame` — плитки картинок `ui/images` (№7), `var` —
//! переменные темы экрана (№10); `.class` — стили-классы файла и его стилей (№14).
//! Панель шрифта (№6) не нужна: в `.rui` у `.font` только размер, шрифты — запасные
//! из `ui/fonts`. Переводы, переходы, функции кнопок и подсказка после точки (И.14е3) —
//! [`super::quick_more`].

use std::ops::Range;

use egui::{Color32, Pos2, RichText, Ui, vec2};

use super::text::{Tok, tokens};
use crate::editor::theme::*;

/// Ширина места под квадратик цвета перед `#RRGGBB` (доля высоты строки).
pub(super) const SWATCH: f32 = 1.1;

/// Что правит открытая панель.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Color(Color32),
    Number(Num),
    /// `.size(ш, в)` (№3): каждое — число или проценты.
    Size(Num, Num),
    /// `.align(место)` (№4): слово места.
    Align(String),
    /// `.padding(…)` и `.margin(…)` (№5): верх, право, низ, лево.
    Sides([Num; 4]),
    /// `.shadow(…)` и `.glow(…)` (№9): цвет, размытие, сдвиг (у свечения сдвига нет).
    Shadow(Shade),
    /// `.transition(…)` (№15): что перетекает (пусто — всё) и за сколько секунд.
    Transition(Vec<String>, Num),
    /// `gradient(#верх, #низ, угол)` (№8).
    Gradient(Paint, Paint, Num),
    /// `image("…")`, `shape("…")`, `frame("…", slice: N)` (№7): путь от `ui/`.
    Picture(Picture),
    /// `var(имя)` (№10): имя и переменные темы экрана (имя, значение).
    Var(String, Vec<(String, String)>),
    /// `.class(a, b)` (№14): включённые классы и все стили-классы рядом.
    Class(Vec<String>, Vec<String>),
    /// `open(Экран)` (№12): экран и все экраны файла.
    Screen(String, Vec<String>),
    /// Функция кнопки `имя()` (№13).
    Func(Func),
    /// `tr("ключ")` (№11): слова пишутся прямо в файлы языков, текст экрана не меняется.
    Tr(Tr),
    /// Подсказка после точки (№17): набранное начало и какая строка выбрана.
    Hint(String, usize),
    /// `Icon("имя")` (№16, И.14в2): поиск значка Lucide и свои `ui/icons/*.svg`.
    Icon(IconPick),
}

/// Значок и поиск по библиотеке.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconPick {
    name: String,
    /// Что набрано в поиске (англ. слова Lucide: «sword», «heart», «settings»).
    query: String,
    /// Свои значки игры: имена файлов `ui/icons/*.svg` без `.svg`.
    own: Vec<String>,
    ui_dir: Option<std::path::PathBuf>,
}

/// Сколько значков панель показывает за раз.
const ICON_RESULTS: usize = 60;

/// Функция кнопки и что есть рядом.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Func {
    name: String,
    /// Функции скриптов рядом: имя и файл.
    choices: Vec<(String, std::path::PathBuf)>,
    /// Имя новой функции, пока его набирают.
    new_name: String,
    /// Файл экрана: рядом с ним ищутся и пишутся скрипты.
    screen: std::path::PathBuf,
    note: Option<String>,
}

/// Ключ перевода и его слова на всех языках.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tr {
    key: String,
    /// Что в скобках `tr(…)` — пишется обратно как было.
    inside: String,
    /// Язык, файл и слово (`None` — перевода нет).
    langs: Vec<(String, std::path::PathBuf, Option<String>)>,
    note: Option<String>,
}

/// Цвет и как он написан в файле (пишется как был, пока его не трогали).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paint {
    color: Color32,
    hex: String,
}

impl Paint {
    fn parse(text: &str) -> Option<Self> {
        Some(Self {
            color: color_of(text)?,
            hex: text.to_owned(),
        })
    }

    /// Кнопка цвета; `true` — поменяли.
    fn button(&mut self, ui: &mut Ui) -> bool {
        let ch = egui::color_picker::color_edit_button_srgba(
            ui,
            &mut self.color,
            egui::color_picker::Alpha::OnlyBlend,
        )
        .changed();
        if ch {
            self.hex = reyvec_ui::edit::hex(self.color.to_srgba_unmultiplied());
        }
        ch
    }
}

/// Картинка в скобках `image`, `shape`, `frame`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    /// `image`, `shape` или `frame`.
    kind: String,
    path: String,
    /// Край рамки из 9 частей (только у `frame`).
    slice: Option<Num>,
    /// Файлы папки `ui/images` нужного вида (пути от `ui/`).
    choices: Vec<String>,
    /// Папка `ui/` проекта: для миниатюр.
    ui_dir: Option<std::path::PathBuf>,
}

/// Тень или свечение.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shade {
    glow: bool,
    color: Color32,
    /// Цвет, как написан в файле: пока его не трогали, пишется как был (`Color32`
    /// с прозрачностью не возвращает те же цифры).
    hex: String,
    blur: f64,
    x: f64,
    y: f64,
}

/// Места `.align(…)` сеткой 3×3: слово и подсказка.
const PLACES: [[(&str, &str); 3]; 3] = [
    [
        ("top_left", "Сверху слева"),
        ("top", "Сверху"),
        ("top_right", "Сверху справа"),
    ],
    [
        ("left", "Слева"),
        ("center", "Посередине"),
        ("right", "Справа"),
    ],
    [
        ("bottom_left", "Снизу слева"),
        ("bottom", "Снизу"),
        ("bottom_right", "Снизу справа"),
    ],
];

/// Что может перетекать у `.transition(…)`.
const FLOWS: [(&str, &str); 8] = [
    ("background", "фон"),
    ("color", "цвет текста"),
    ("border", "рамка"),
    ("opacity", "прозрачность"),
    ("shadow", "тень"),
    ("fill", "заливка полоски"),
    ("value", "значение"),
    ("knob", "ручка"),
];

/// Число в тексте и как его писать обратно.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Num {
    pub(crate) value: f64,
    /// Знаков после точки (0 — целое).
    decimals: usize,
    /// Со знаком `%`.
    percent: bool,
}

impl Num {
    fn whole(value: f64) -> Self {
        Self {
            value,
            decimals: 0,
            percent: false,
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let (body, percent) = match s.strip_suffix('%') {
            Some(b) => (b, true),
            None => (s, false),
        };
        let value: f64 = body.parse().ok()?;
        let decimals = body.split_once('.').map_or(0, |(_, d)| d.len().clamp(1, 3));
        Some(Self {
            value,
            decimals,
            percent,
        })
    }

    /// Текст числа для файла (без лишних нулей).
    pub(crate) fn text(&self) -> String {
        let mut s = if self.decimals == 0 {
            format!("{}", self.value.round() as i64)
        } else {
            // Дробное пишется до сотых, даже если было `0.5`: ползунок даёт `0.25`.
            let s = format!("{:.*}", self.decimals.max(2), self.value);
            let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
            if s == "-0" { "0".to_owned() } else { s }
        };
        if self.percent {
            s.push('%');
        }
        s
    }

    /// Число `v` как в файле: целое без точки, дробное до сотых.
    fn text_any(&self, v: f64) -> String {
        let decimals = if v.fract().abs() < 1e-9 { 0 } else { 2 };
        Self {
            value: v,
            decimals,
            percent: false,
        }
        .text()
    }

    /// Пределы ползунка: проценты 0…100, доли 0…1, остальное — от нуля до вдвое больше.
    pub(crate) fn range(&self) -> (f64, f64) {
        if self.percent {
            (0.0, 100.0_f64.max(self.value))
        } else if self.decimals > 0 && (0.0..=1.0).contains(&self.value) {
            (0.0, 1.0)
        } else if self.value < 0.0 {
            (self.value * 2.0, -self.value * 2.0)
        } else {
            (0.0, (self.value * 2.0).max(100.0))
        }
    }

    /// Шаг кнопок «−» и «+».
    fn step(&self) -> f64 {
        match self.decimals {
            0 => 1.0,
            1 => 0.1,
            _ => 0.01,
        }
    }
}

/// Цвет `#RRGGBB[AA]` для квадратика и панели.
pub(super) fn color_of(text: &str) -> Option<Color32> {
    let [r, g, b, a] = super::styles::parse_hex(text)?;
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// Самый внутренний вызов, в скобках которого стоит байт `at`: имя, что в скобках
/// (байты) и модификатор ли это (`.имя(…)`, а не `имя(…)`).
fn call_at(text: &str, at: usize) -> Option<(&str, Range<usize>, bool)> {
    let b = text.as_bytes();
    let mut depth = 0;
    let mut i = at.min(b.len());
    // Назад до своей «(»: закрытые по дороге скобки пропускаются.
    let open = loop {
        if i == 0 {
            return None;
        }
        i -= 1;
        match b[i] {
            b')' => depth += 1,
            b'(' if depth == 0 => break i,
            b'(' => depth -= 1,
            b'\n' | b'{' | b'}' => return None,
            _ => {}
        }
    };
    let name_start = word_start(text, open);
    if name_start == 0 || name_start == open {
        return None;
    }
    let dotted = b[name_start - 1] == b'.';
    let mut depth = 0;
    let close = text[open..].char_indices().find_map(|(n, c)| {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + n);
                }
            }
            '\n' => return Some(usize::MAX),
            _ => {}
        }
        None
    })?;
    (close != usize::MAX).then(|| (&text[name_start..open], open + 1..close, dotted))
}

/// Начало слова (буквы a–z, цифры, `_`), которое кончается на байте `at`: сразу за
/// последним знаком не из слова. Знак может быть русской буквой в два байта — поэтому
/// не `+ 1`, а его длина (иначе срез попадёт в середину буквы).
pub(super) fn word_start(text: &str, at: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map_or(0, |(i, c)| i + c.len_utf8())
}

/// Части в скобках через запятую (без вложенных скобок): имя (`x:`) и значение.
fn args(text: &str) -> Option<Vec<(Option<&str>, &str)>> {
    if text.contains(['(', '"']) {
        return None;
    }
    Some(
        text.split(',')
            .map(|a| match a.split_once(':') {
                Some((n, v)) => (Some(n.trim()), v.trim()),
                None => (None, a.trim()),
            })
            .filter(|(_, v)| !v.is_empty())
            .collect(),
    )
}

/// Панель модификатора по тексту его скобок (только простые значения, без `var(…)`).
fn modifier_value(name: &str, inside: &str) -> Option<Value> {
    let a = args(inside)?;
    let plain = |i: usize| a.get(i).filter(|(n, _)| n.is_none()).map(|(_, v)| *v);
    match name {
        "size" if a.len() <= 2 => {
            let w = Num::parse(plain(0)?)?;
            let h = plain(1).map_or(Some(w.clone()), Num::parse)?;
            Some(Value::Size(w, h))
        }
        "align" if a.len() == 1 => {
            let w = plain(0)?;
            (PLACES.iter().flatten().any(|(p, _)| *p == w) || w == "stretch")
                .then(|| Value::Align(w.to_owned()))
        }
        "padding" | "margin" => {
            let n: Vec<Num> = a
                .iter()
                .map(|(k, v)| if k.is_none() { Num::parse(v) } else { None })
                .collect::<Option<_>>()?;
            let [t, r, b, l] = match &n[..] {
                [x] => [x, x, x, x],
                [v, h] => [v, h, v, h],
                [t, r, b, l] => [t, r, b, l],
                _ => return None,
            };
            Some(Value::Sides([t, r, b, l].map(Clone::clone)))
        }
        "shadow" | "glow" => {
            let glow = name == "glow";
            let hex = plain(0)?.to_owned();
            let color = color_of(&hex)?;
            let mut sh = Shade {
                glow,
                color,
                hex,
                blur: 12.0,
                x: 0.0,
                y: if glow { 0.0 } else { 4.0 },
            };
            let mut at = 0;
            for (k, v) in &a[1..] {
                let v: f64 = v.parse().ok()?;
                match (k, at) {
                    (Some("blur" | "size"), _) | (None, 0) => sh.blur = v,
                    (Some("x"), _) | (None, 1) if !glow => sh.x = v,
                    (Some("y"), _) | (None, 2) if !glow => sh.y = v,
                    _ => return None,
                }
                if k.is_none() {
                    at += 1;
                }
            }
            Some(Value::Shadow(sh))
        }
        "class" => {
            let names: Vec<String> = a
                .iter()
                .map(|(k, v)| (k.is_none()).then(|| v.to_string()))
                .collect::<Option<_>>()?;
            Some(Value::Class(names, Vec::new()))
        }
        "transition" => {
            let (time, props) = a.split_last()?;
            if time.0.is_some() {
                return None;
            }
            let t = Num::parse(time.1)?;
            let props: Vec<String> = props
                .iter()
                .map(|(k, v)| {
                    (k.is_none() && FLOWS.iter().any(|(f, _)| f == v)).then(|| v.to_string())
                })
                .collect::<Option<_>>()?;
            Some(Value::Transition(props, t))
        }
        _ => None,
    }
}

/// Панель вызова внутри значения: `gradient(…)`, `image(…)`, `var(…)`.
fn call_value(name: &str, inside: &str) -> Option<Value> {
    match name {
        "gradient" => {
            let a = args(inside)?;
            if a.iter().any(|(k, _)| k.is_some()) || !(2..=3).contains(&a.len()) {
                return None;
            }
            let angle = a
                .get(2)
                .map_or(Some(Num::whole(0.0)), |(_, v)| Num::parse(v))?;
            Some(Value::Gradient(
                Paint::parse(a[0].1)?,
                Paint::parse(a[1].1)?,
                angle,
            ))
        }
        "image" | "shape" | "frame" => {
            let t = inside.trim();
            let q = t.strip_prefix('"')?;
            let end = q.find('"')?;
            let path = q[..end].to_owned();
            let rest = q[end + 1..].trim();
            let slice = match (name, rest) {
                (_, "") => None,
                ("frame", r) => {
                    let r = r.strip_prefix(',')?.trim();
                    let r = r.strip_prefix("slice:").unwrap_or(r).trim();
                    Some(Num::parse(r)?)
                }
                _ => return None,
            };
            Some(Value::Picture(Picture {
                kind: name.to_owned(),
                path,
                slice,
                choices: Vec::new(),
                ui_dir: None,
            }))
        }
        "open" => {
            let n = inside.trim();
            (!n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'))
                .then(|| Value::Screen(n.to_owned(), Vec::new()))
        }
        "tr" => {
            let key = super::langs::tr_key(&format!("tr({inside})"))?;
            Some(Value::Tr(Tr {
                key,
                inside: inside.trim().to_owned(),
                langs: Vec::new(),
                note: None,
            }))
        }
        "var" => {
            let n = inside.trim();
            (!n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .then(|| Value::Var(n.to_owned(), Vec::new()))
        }
        "Icon" => {
            let q = inside.trim().strip_prefix('"')?;
            let name = q.strip_suffix('"')?;
            (!name.contains('"')).then(|| {
                Value::Icon(IconPick {
                    name: name.to_owned(),
                    query: String::new(),
                    own: Vec::new(),
                    ui_dir: None,
                })
            })
        }
        _ => None,
    }
}

/// Значение под байтом `at` текста: где оно и что это. В скобках модификатора с
/// панелью (`.size`, `.align`, `.padding`, `.shadow`, `.transition`…) — панель
/// модификатора на всё, что в скобках; иначе число или цвет. Минус перед числом —
/// часть числа.
pub(crate) fn value_at(text: &str, at: usize) -> Option<(Range<usize>, Value)> {
    if let Some((name, inside, dotted)) = call_at(text, at)
        && let Some(v) = if dotted {
            modifier_value(name, &text[inside.clone()])
        } else {
            call_value(name, &text[inside.clone()])
        }
    {
        // Без пробелов по краям: правка не трогает их.
        let lead = text[inside.clone()].len() - text[inside.clone()].trim_start().len();
        let r = inside.start + lead..inside.start + lead + text[inside].trim().len();
        return Some((r, v));
    }
    if let Some(r) = super::quick_more::function_at(text, at) {
        let name = text[r.clone()].to_owned();
        return Some((
            r,
            Value::Func(Func {
                name,
                choices: Vec::new(),
                new_name: String::new(),
                screen: std::path::PathBuf::new(),
                note: None,
            }),
        ));
    }
    token_at(text, at)
}

/// Число или цвет под байтом `at`.
fn token_at(text: &str, at: usize) -> Option<(Range<usize>, Value)> {
    // Курсор внутри значения или сразу за ним (`12|)`).
    let all = tokens(text);
    let value = |t: &Tok| matches!(t, Tok::Color | Tok::Number);
    let (r, tok) = all
        .iter()
        .find(|(r, t)| r.start <= at && at < r.end && value(t))
        .or_else(|| all.iter().find(|(r, t)| r.end == at && value(t)))
        .cloned()?;
    match tok {
        Tok::Color => Some((r.clone(), Value::Color(color_of(&text[r])?))),
        Tok::Number => {
            let mut r = r;
            if r.start > 0 && text.as_bytes()[r.start - 1] == b'-' {
                r.start -= 1;
            }
            Some((r.clone(), Value::Number(Num::parse(&text[r])?)))
        }
        _ => None,
    }
}

/// Текст значения для файла.
pub(crate) fn write(v: &Value) -> String {
    let num = |v: f64| Num::whole(v).text_any(v);
    match v {
        Value::Color(c) => reyvec_ui::edit::hex(c.to_srgba_unmultiplied()),
        Value::Number(n) => n.text(),
        Value::Size(w, h) if w == h => w.text(),
        Value::Size(w, h) => format!("{}, {}", w.text(), h.text()),
        Value::Align(w) => w.clone(),
        Value::Sides([t, r, b, l]) => {
            let [t, r, b, l] = [t, r, b, l].map(Num::text);
            if t == r && r == b && b == l {
                t
            } else if t == b && r == l {
                format!("{t}, {r}")
            } else {
                format!("{t}, {r}, {b}, {l}")
            }
        }
        Value::Shadow(s) => {
            let c = &s.hex;
            if s.glow {
                format!("{c}, {}", num(s.blur))
            } else {
                format!("{c}, {}, x: {}, y: {}", num(s.blur), num(s.x), num(s.y))
            }
        }
        Value::Transition(props, t) => {
            let mut parts = props.clone();
            parts.push(t.text());
            parts.join(", ")
        }
        Value::Gradient(a, b, angle) if angle.value == 0.0 => format!("{}, {}", a.hex, b.hex),
        Value::Gradient(a, b, angle) => format!("{}, {}, {}", a.hex, b.hex, angle.text()),
        Value::Picture(p) => match &p.slice {
            Some(n) => format!("{}, slice: {}", reyvec_ui::edit::quote(&p.path), n.text()),
            None => reyvec_ui::edit::quote(&p.path),
        },
        Value::Var(name, _) => name.clone(),
        Value::Class(names, _) => names.join(", "),
        Value::Screen(n, _) => n.clone(),
        Value::Func(f) => f.name.clone(),
        Value::Tr(t) => t.inside.clone(),
        Value::Icon(i) => reyvec_ui::edit::quote(&i.name),
        Value::Hint(prefix, chosen) => super::quick_more::hints_for(prefix)
            .get(*chosen)
            .map_or_else(
                || prefix.clone(),
                |(n, _)| super::quick_more::hint_insert(n).0,
            ),
    }
}

/// Свои значки игры: `ui/icons/*.svg`, имена без `.svg`, по алфавиту.
fn own_icons(ui_dir: Option<&std::path::Path>) -> Vec<String> {
    let Some(Ok(rd)) = ui_dir.map(|d| std::fs::read_dir(d.join("icons"))) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
                .then(|| p.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    out.sort();
    out
}

/// Значки по поиску: свои (имя содержит набранное), потом Lucide.
fn icon_results(i: &IconPick) -> Vec<(String, bool)> {
    let q = i.query.trim().to_lowercase();
    let own = i
        .own
        .iter()
        .filter(|n| n.contains(&q))
        .map(|n| (n.clone(), true));
    // Набор — как у значка сейчас; `ph:` в начале поиска переключает на Phosphor.
    let ph = reyvec_icons::phosphor::PREFIX;
    let phosphor = q.starts_with(ph) || (q.is_empty() && i.name.starts_with(ph));
    let set: Vec<String> = if phosphor {
        let q = q.strip_prefix(ph).unwrap_or(&q);
        reyvec_icons::phosphor::search(reyvec_files::engine_root(), q, ICON_RESULTS)
            .into_iter()
            .map(|n| format!("{ph}{n}"))
            .collect()
    } else {
        reyvec_icons::search(&q, ICON_RESULTS)
            .into_iter()
            .filter(|n| !i.own.iter().any(|o| o == n))
            .map(str::to_owned)
            .collect()
    };
    own.chain(set.into_iter().map(|n| (n, false)))
        .take(ICON_RESULTS)
        .collect()
}

/// Папка `ui/` проекта, где лежит файл `path` (ближайшая вверх).
fn ui_dir_of(path: &std::path::Path) -> Option<std::path::PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|p| p.file_name().is_some_and(|n| n == "ui"))
        .map(std::path::Path::to_path_buf)
}

/// Текст файла из `head` (путь от папки файла `dir`): системная тема, с расширением или
/// первый, что есть, из `.ruit`, `.ruis`, `.rui`.
fn head_file(dir: &std::path::Path, written: &str) -> Option<String> {
    if let Some(name) = written.strip_prefix(reyvec_ui::SYSTEM) {
        return reyvec_ui::system_theme(name).map(str::to_owned);
    }
    let has_ext = reyvec_ui::EXTENSIONS
        .iter()
        .any(|e| written.ends_with(&format!(".{e}")));
    let tries: Vec<String> = if has_ext {
        vec![written.to_owned()]
    } else {
        reyvec_ui::EXTENSIONS
            .iter()
            .rev()
            .map(|e| format!("{written}.{e}"))
            .collect()
    };
    tries
        .iter()
        .find_map(|p| std::fs::read_to_string(dir.join(p)).ok())
}

/// Дополнить панель тем, что знает проект: картинки `ui/images`, переменные темы из
/// `head` файла (или его собственные), стили-классы файла и его файлов стилей.
pub(crate) fn fill(v: &mut Value, path: &std::path::Path, text: &str) {
    let dir = path.parent().unwrap_or(std::path::Path::new("."));
    match v {
        Value::Picture(p) => {
            p.ui_dir = ui_dir_of(path);
            let ext = if p.kind == "shape" { "svg" } else { "png" };
            p.choices = images(p.ui_dir.as_deref(), ext);
        }
        Value::Var(_, list) => {
            let (theme, _) = super::theme_table::head_of(text);
            let src = theme
                .and_then(|t| head_file(dir, &t))
                .unwrap_or_else(|| text.to_owned());
            *list = super::styles::theme_vars(&src)
                .into_iter()
                .map(|var| (var.name.clone(), src[var.value].to_owned()))
                .collect();
        }
        Value::Screen(_, list) => *list = super::quick_more::screens_in(text),
        Value::Func(f) => {
            f.choices = super::quick_more::functions_near(dir);
            f.screen = path.to_path_buf();
        }
        Value::Icon(i) => {
            i.ui_dir = ui_dir_of(path);
            i.own = own_icons(i.ui_dir.as_deref());
        }
        Value::Tr(t) => {
            if let Some(ui) = ui_dir_of(path) {
                t.langs = super::quick_more::tr_values(&ui, &t.key);
            }
        }
        Value::Class(_, list) => {
            let (_, styles) = super::theme_table::head_of(text);
            let mut all: Vec<String> = std::iter::once(text.to_owned())
                .chain(styles.iter().filter_map(|s| head_file(dir, s)))
                .flat_map(|src| {
                    super::styles::rules(&src)
                        .into_iter()
                        .map(|r| r.selector)
                        .collect::<Vec<_>>()
                })
                .filter(|s| s.starts_with(|c: char| c.is_ascii_lowercase()))
                .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .collect();
            all.sort();
            all.dedup();
            *list = all;
        }
        _ => {}
    }
}

/// Картинки папки `ui/images` (и подпапок) с окончанием `ext`: пути от `ui/`.
fn images(ui_dir: Option<&std::path::Path>, ext: &str) -> Vec<String> {
    let Some(root) = ui_dir else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![root.join("images")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext))
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Миниатюра картинки проекта (одна на файл, хранится в памяти egui).
fn thumb(ctx: &egui::Context, file: &std::path::Path) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("rui-quick-thumb", file));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let bytes = std::fs::read(file).ok()?;
    let pic = if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        reyvec_ui::image::UiVector::parse(&bytes)
            .ok()?
            .raster(96, 96)
    } else {
        reyvec_ui::image::UiImage::decode_png(&bytes).ok()?
    };
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [pic.size[0] as usize, pic.size[1] as usize],
        &pic.pixels,
    );
    let t = ctx.load_texture(
        format!("rui-quick-{}", file.display()),
        img,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    Some(t)
}

/// Открытая быстрая панель.
pub(crate) struct Quick {
    /// Где в тексте значение (байты).
    pub(crate) range: Range<usize>,
    pub(crate) value: Value,
    /// Левый верхний угол панели.
    pub(crate) at: Pos2,
    /// Кадр, в котором открыли: щелчок, открывший панель, не закрывает её.
    pub(crate) opened: u64,
}

/// Что сделали в панели за кадр.
pub(crate) enum Did {
    Nothing,
    Changed,
    Close,
    /// В подсказке выбрали строку: вставить модификатор.
    Pick,
}

impl Quick {
    /// Панель у текста; меняет `self.value`.
    pub(crate) fn show(&mut self, ui: &Ui) -> Did {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        // Подсказка: выбрали строку щелчком — вставить.
        let mut pick = false;
        let mut close = false;
        let title = match &self.value {
            Value::Color(_) => "Быстрая панель: цвет",
            Value::Number(_) => "Быстрая панель: число",
            Value::Size(..) => "Быстрая панель: размер",
            Value::Align(_) => "Быстрая панель: место",
            Value::Sides(_) => "Быстрая панель: отступы",
            Value::Shadow(s) if s.glow => "Быстрая панель: свечение",
            Value::Shadow(_) => "Быстрая панель: тень",
            Value::Transition(..) => "Быстрая панель: плавность",
            Value::Gradient(..) => "Быстрая панель: градиент",
            Value::Picture(p) if p.kind == "frame" => "Быстрая панель: рамка из 9 частей",
            Value::Picture(p) if p.kind == "shape" => "Быстрая панель: рисунок SVG",
            Value::Picture(_) => "Быстрая панель: картинка",
            Value::Var(..) => "Быстрая панель: переменная темы",
            Value::Class(..) => "Быстрая панель: классы",
            Value::Screen(..) => "Быстрая панель: переход",
            Value::Func(_) => "Быстрая панель: функция кнопки",
            Value::Tr(_) => "Быстрая панель: перевод",
            Value::Hint(..) => "Подсказка: модификаторы",
            Value::Icon(_) => "Быстрая панель: значок",
        };
        let area = egui::Area::new(egui::Id::unique("rui-quick-panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.at)
            .constrain(true)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(260.0);
                    let r = ui.label(RichText::new(title).small().color(TEXT_DIM));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
                    match &mut self.value {
                        Value::Color(c) => {
                            changed |= egui::color_picker::color_picker_color32(
                                ui,
                                c,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.label(
                                RichText::new(reyvec_ui::edit::hex(c.to_srgba_unmultiplied()))
                                    .monospace()
                                    .color(TEXT),
                            );
                        }
                        Value::Number(n) => {
                            let (lo, hi) = n.range();
                            let step = n.step();
                            let digits = n.decimals;
                            ui.horizontal(|ui| {
                                ui.label("Значение");
                                if crate::editor::icons::button(
                                    ui,
                                    "minus",
                                    20.0,
                                    "Меньше на шаг",
                                    "",
                                    true,
                                )
                                .clicked()
                                {
                                    n.value -= step;
                                    changed = true;
                                }
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut n.value)
                                            .speed(step)
                                            .max_decimals(digits),
                                    )
                                    .changed();
                                if crate::editor::icons::button(
                                    ui,
                                    "plus",
                                    20.0,
                                    "Больше на шаг",
                                    "",
                                    true,
                                )
                                .clicked()
                                {
                                    n.value += step;
                                    changed = true;
                                }
                            });
                            ui.spacing_mut().slider_width = 220.0;
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut n.value, lo..=hi)
                                        .max_decimals(digits)
                                        .show_value(false)
                                        .clamping(egui::SliderClamping::Never),
                                )
                                .changed();
                        }
                        Value::Size(w, h) => {
                            egui::Grid::new("quick-size").num_columns(3).show(ui, |ui| {
                                for (label, n) in [("Ширина", w), ("Высота", h)] {
                                    ui.label(label);
                                    changed |= num_field(ui, n, label);
                                    let mut pct = n.percent;
                                    if ui.checkbox(&mut pct, "%").changed() {
                                        n.percent = pct;
                                        n.value = if pct { 100.0 } else { 100.0_f64.max(n.value) };
                                        changed = true;
                                    }
                                    ui.end_row();
                                }
                            });
                        }
                        Value::Align(word) => {
                            egui::Grid::new("quick-align")
                                .spacing(vec2(GAP_S, GAP_S))
                                .show(ui, |ui| {
                                    for row in PLACES {
                                        for (w, hint) in row {
                                            let on = word == w;
                                            let r = ui
                                                .add_sized(
                                                    [28.0, 28.0],
                                                    egui::Button::selectable(
                                                        on,
                                                        if on { "●" } else { "·" },
                                                    ),
                                                )
                                                .on_hover_text(hint);
                                            r.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Button,
                                                    true,
                                                    hint,
                                                )
                                            });
                                            if r.clicked() && !on {
                                                *word = w.to_owned();
                                                changed = true;
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                            if ui
                                .selectable_label(
                                    word == "stretch",
                                    "Растянуть во всю ширину и высоту",
                                )
                                .clicked()
                                && word != "stretch"
                            {
                                *word = "stretch".to_owned();
                                changed = true;
                            }
                        }
                        Value::Sides(n) => {
                            let [t, r, b, l] = n;
                            egui::Grid::new("quick-sides")
                                .num_columns(3)
                                .show(ui, |ui| {
                                    ui.label("");
                                    changed |= num_field(ui, t, "Сверху");
                                    ui.label("");
                                    ui.end_row();
                                    changed |= num_field(ui, l, "Слева");
                                    ui.label(RichText::new("▢").color(MUTED));
                                    changed |= num_field(ui, r, "Справа");
                                    ui.end_row();
                                    ui.label("");
                                    changed |= num_field(ui, b, "Снизу");
                                    ui.end_row();
                                });
                            if ui.button("Все как сверху").clicked() {
                                let v = t.clone();
                                *r = v.clone();
                                *b = v.clone();
                                *l = v;
                                changed = true;
                            }
                        }
                        Value::Shadow(sh) => {
                            if egui::color_picker::color_edit_button_srgba(
                                ui,
                                &mut sh.color,
                                egui::color_picker::Alpha::OnlyBlend,
                            )
                            .changed()
                            {
                                sh.hex = reyvec_ui::edit::hex(sh.color.to_srgba_unmultiplied());
                                changed = true;
                            }
                            let rows: Vec<(&str, &mut f64, f64, f64)> = if sh.glow {
                                vec![("Размер", &mut sh.blur, 0.0, 200.0)]
                            } else {
                                vec![
                                    ("Размытие", &mut sh.blur, 0.0, 200.0),
                                    ("Сдвиг x", &mut sh.x, -100.0, 100.0),
                                    ("Сдвиг y", &mut sh.y, -100.0, 100.0),
                                ]
                            };
                            for (label, v, lo, hi) in rows {
                                ui.horizontal(|ui| {
                                    ui.add_sized([70.0, 18.0], egui::Label::new(label));
                                    let r = ui.add(
                                        egui::Slider::new(v, lo..=hi)
                                            .max_decimals(1)
                                            .clamping(egui::SliderClamping::Never),
                                    );
                                    r.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Slider, true, label)
                                    });
                                    changed |= r.changed();
                                });
                            }
                            // Образец: квадратик с этой тенью.
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(240.0, 56.0), egui::Sense::hover());
                            let card =
                                egui::Rect::from_center_size(rect.center(), vec2(64.0, 32.0));
                            let shadow = egui::epaint::Shadow {
                                offset: [sh.x.round() as i8, sh.y.round() as i8],
                                blur: sh.blur.clamp(0.0, 255.0) as u8,
                                spread: 0,
                                color: sh.color,
                            };
                            ui.painter().add(shadow.as_shape(card, 6));
                            ui.painter().rect_filled(card, 6, HOVER);
                        }
                        Value::Transition(props, t) => {
                            ui.horizontal(|ui| {
                                ui.label("Время, с");
                                changed |= num_field(ui, t, "Время");
                            });
                            ui.spacing_mut().slider_width = 220.0;
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut t.value, 0.0..=2.0)
                                        .max_decimals(2)
                                        .show_value(false),
                                )
                                .changed();
                            if t.decimals == 0 && t.value.fract() != 0.0 {
                                t.decimals = 2;
                            }
                            ui.label(
                                RichText::new("Что перетекает (ничего не отмечено — всё):")
                                    .small()
                                    .color(TEXT_DIM),
                            );
                            for (f, name) in FLOWS {
                                let mut on = props.iter().any(|p| p == f);
                                if ui.checkbox(&mut on, name).changed() {
                                    if on {
                                        props.push(f.to_owned());
                                    } else {
                                        props.retain(|p| p != f);
                                    }
                                    changed = true;
                                }
                            }
                        }
                        Value::Gradient(a, b, angle) => {
                            // Полоса градиента сверху вниз (без угла) и точки цвета.
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(240.0, 22.0), egui::Sense::hover());
                            let mut mesh = egui::Mesh::default();
                            mesh.colored_vertex(rect.left_top(), a.color);
                            mesh.colored_vertex(rect.right_top(), b.color);
                            mesh.colored_vertex(rect.right_bottom(), b.color);
                            mesh.colored_vertex(rect.left_bottom(), a.color);
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            ui.painter().add(mesh);
                            ui.horizontal(|ui| {
                                ui.label("Начало");
                                changed |= a.button(ui);
                                ui.label("Конец");
                                changed |= b.button(ui);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Угол, °");
                                changed |= num_field(ui, angle, "Угол");
                                for (deg, hint) in [(0.0, "сверху вниз"), (90.0, "слева направо")]
                                {
                                    if ui
                                        .small_button(format!("{deg}"))
                                        .on_hover_text(hint)
                                        .clicked()
                                    {
                                        angle.value = deg;
                                        changed = true;
                                    }
                                }
                            });
                        }
                        Value::Picture(p) => {
                            if p.choices.is_empty() {
                                ui.label(
                                    RichText::new("В папке ui/images нет картинок этого вида")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        for c in p.choices.clone() {
                                            let on = c == p.path;
                                            let tex = p
                                                .ui_dir
                                                .as_ref()
                                                .and_then(|d| thumb(ui.ctx(), &d.join(&c)));
                                            let r = match tex {
                                                Some(t) => ui.add(
                                                    egui::Button::image(
                                                        egui::Image::new(&t)
                                                            .fit_to_exact_size(vec2(48.0, 48.0)),
                                                    )
                                                    .selected(on),
                                                ),
                                                None => {
                                                    ui.add(egui::Button::selectable(on, c.as_str()))
                                                }
                                            }
                                            .on_hover_text(c.as_str());
                                            let name = c.clone();
                                            r.widget_info(move || {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Button,
                                                    true,
                                                    &name,
                                                )
                                            });
                                            if r.clicked() && !on {
                                                p.path = c;
                                                changed = true;
                                            }
                                        }
                                    });
                                });
                            if let Some(n) = p.slice.as_mut() {
                                ui.horizontal(|ui| {
                                    ui.label("Край, пикселей картинки");
                                    changed |= num_field(ui, n, "Край");
                                });
                            }
                        }
                        Value::Var(name, list) => {
                            if list.is_empty() {
                                ui.label(
                                    RichText::new("У темы экрана нет переменных")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    for (n, raw) in list.iter() {
                                        ui.horizontal(|ui| {
                                            match color_of(raw) {
                                                Some(c) => {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        vec2(14.0, 14.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().rect_filled(r, 2, c);
                                                }
                                                None => {
                                                    ui.add_space(
                                                        14.0 + ui.spacing().item_spacing.x,
                                                    );
                                                }
                                            }
                                            let on = n == name;
                                            if ui
                                                .selectable_label(on, n.as_str())
                                                .on_hover_text(raw.as_str())
                                                .clicked()
                                                && !on
                                            {
                                                *name = n.clone();
                                                changed = true;
                                            }
                                            ui.label(
                                                RichText::new(raw.as_str()).small().color(MUTED),
                                            );
                                        });
                                    }
                                });
                        }
                        Value::Class(names, list) => {
                            if list.is_empty() {
                                ui.label(
                                    RichText::new("Стилей-классов в файле и его стилях нет")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            for c in list.iter() {
                                let mut on = names.contains(c);
                                if ui.checkbox(&mut on, c.as_str()).changed() {
                                    if on {
                                        names.push(c.clone());
                                    } else {
                                        names.retain(|n| n != c);
                                    }
                                    changed = true;
                                }
                            }
                            if names.is_empty() {
                                // Пустой .class() не читается: хоть один класс остаётся.
                                ui.label(
                                    RichText::new("Нужен хотя бы один класс").small().color(BAD),
                                );
                            }
                        }
                        Value::Screen(name, list) => {
                            for n in list.iter() {
                                let on = n == name;
                                if ui.selectable_label(on, n.as_str()).clicked() && !on {
                                    *name = n.clone();
                                    changed = true;
                                }
                            }
                        }
                        Value::Func(f) => {
                            if f.choices.is_empty() {
                                ui.label(
                                    RichText::new("Рядом с экраном нет скриптов .luau")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            for (n, file) in f.choices.clone() {
                                let on = n == f.name;
                                let hint = file
                                    .file_name()
                                    .map(|x| x.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                if ui
                                    .selectable_label(on, n.as_str())
                                    .on_hover_text(hint)
                                    .clicked()
                                    && !on
                                {
                                    f.name = n;
                                    changed = true;
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                let r = ui.add(
                                    egui::TextEdit::singleline(&mut f.new_name)
                                        .hint_text("new_game")
                                        .desired_width(140.0),
                                );
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::TextInput,
                                        true,
                                        "Имя новой функции",
                                    )
                                });
                                let enter =
                                    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("Новая функция").clicked() || enter {
                                    let dir =
                                        f.screen.parent().unwrap_or(std::path::Path::new("."));
                                    let file = f
                                        .screen
                                        .file_name()
                                        .map(|x| x.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    let name = f.new_name.trim().to_owned();
                                    match super::actions::add_function(dir, &file, &name) {
                                        Ok(_) => {
                                            f.choices = super::quick_more::functions_near(dir);
                                            f.name = name;
                                            f.new_name.clear();
                                            f.note = None;
                                            changed = true;
                                        }
                                        Err(e) => f.note = Some(e),
                                    }
                                }
                            });
                            if let Some(n) = &f.note {
                                ui.label(RichText::new(n.as_str()).small().color(BAD));
                            }
                        }
                        Value::Tr(t) => {
                            ui.label(RichText::new(t.key.as_str()).monospace().color(TEXT_DIM));
                            if t.langs.is_empty() {
                                ui.label(
                                    RichText::new("Нет папки ui/lang с языками")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            let key = t.key.clone();
                            let mut note = None;
                            egui::Grid::new("quick-tr").num_columns(2).show(ui, |ui| {
                                for (code, file, word) in t.langs.iter_mut() {
                                    let empty = word.as_deref().is_none_or(str::is_empty);
                                    ui.label(RichText::new(code.as_str()).color(if empty {
                                        BAD
                                    } else {
                                        TEXT
                                    }));
                                    let mut w = word.clone().unwrap_or_default();
                                    let r = ui.add(
                                        egui::TextEdit::singleline(&mut w)
                                            .hint_text("нет перевода")
                                            .desired_width(200.0),
                                    );
                                    let label = format!("Перевод {code}");
                                    r.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::TextInput,
                                            true,
                                            &label,
                                        )
                                    });
                                    if r.changed() {
                                        *word = Some(w.clone());
                                    }
                                    if r.lost_focus()
                                        && let Err(e) = super::quick_more::write_tr(file, &key, &w)
                                    {
                                        note = Some(e);
                                    }
                                    ui.end_row();
                                }
                            });
                            if note.is_some() {
                                t.note = note;
                            }
                            if let Some(n) = &t.note {
                                ui.label(RichText::new(n.as_str()).small().color(BAD));
                            }
                        }
                        Value::Icon(i) => {
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut i.query)
                                    .hint_text("Поиск: sword, heart; ph:sword — Phosphor")
                                    .desired_width(240.0),
                            );
                            r.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::TextInput,
                                    true,
                                    "Поиск значка",
                                )
                            });
                            if self.opened + 1 >= ctx.cumulative_pass_nr() {
                                r.request_focus();
                            }
                            let found = icon_results(i);
                            if found.is_empty() {
                                ui.label(
                                    RichText::new("Ничего не нашлось: слова Lucide английские")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        for (n, own) in found {
                                            let on = n == i.name;
                                            let label = if own {
                                                format!("{n} (свой, ui/icons)")
                                            } else {
                                                n.clone()
                                            };
                                            let r = if own {
                                                let tex = i.ui_dir.as_ref().and_then(|d| {
                                                    thumb(
                                                        ui.ctx(),
                                                        &d.join(format!("icons/{n}.svg")),
                                                    )
                                                });
                                                match tex {
                                                    Some(t) => ui.add(
                                                        egui::Button::image(
                                                            egui::Image::new(&t).fit_to_exact_size(
                                                                vec2(22.0, 22.0),
                                                            ),
                                                        )
                                                        .selected(on),
                                                    ),
                                                    None => ui.add(egui::Button::selectable(
                                                        on,
                                                        n.as_str(),
                                                    )),
                                                }
                                            } else {
                                                if on {
                                                    let rect = egui::Rect::from_min_size(
                                                        ui.cursor().min,
                                                        vec2(28.0, 28.0),
                                                    );
                                                    ui.painter()
                                                        .rect_filled(rect, RADIUS_S, SELECT_BG);
                                                }
                                                crate::editor::icons::button(
                                                    ui, &n, 28.0, &n, "", true,
                                                )
                                            };
                                            let r = r.on_hover_text(label.as_str());
                                            if own {
                                                r.widget_info(move || {
                                                    egui::WidgetInfo::labeled(
                                                        egui::Role::Button,
                                                        true,
                                                        &label,
                                                    )
                                                });
                                            }
                                            if r.clicked() && !on {
                                                i.name = n;
                                                changed = true;
                                            }
                                        }
                                    });
                                });
                            ui.label(
                                RichText::new("Цвет — .color, размер — .font, толщина — .weight")
                                    .small()
                                    .color(MUTED),
                            );
                        }
                        Value::Hint(prefix, chosen) => {
                            let list = super::quick_more::hints_for(prefix);
                            let rows = super::quick_more::HINT_ROWS;
                            let first = chosen.saturating_sub(rows - 1);
                            for (i, (n, about)) in list.iter().enumerate().skip(first).take(rows) {
                                let on = i == *chosen;
                                ui.horizontal(|ui| {
                                    let r = ui.selectable_label(
                                        on,
                                        RichText::new(format!(".{n}")).monospace(),
                                    );
                                    ui.label(RichText::new(*about).small().color(MUTED));
                                    if r.clicked() {
                                        *chosen = i;
                                        pick = true;
                                    }
                                });
                            }
                        }
                    }
                    ui.add_space(GAP_S);
                    ui.label(
                        RichText::new("Esc или щелчок мимо — закрыть")
                            .small()
                            .color(MUTED),
                    );
                });
            });
        let now = ctx.cumulative_pass_nr();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if now > self.opened
            && ctx.input(|i| i.pointer.any_pressed())
            && let Some(p) = ctx.input(|i| i.pointer.interact_pos())
            && !area.response.rect.expand(4.0).contains(p)
        {
            close = true;
        }
        if close {
            Did::Close
        } else if pick {
            Did::Pick
        } else if changed {
            Did::Changed
        } else {
            Did::Nothing
        }
    }
}

/// Поле числа с подписью для бота; `true` — поменяли.
fn num_field(ui: &mut Ui, n: &mut Num, label: &str) -> bool {
    let speed = if n.decimals > 0 { 0.01 } else { 1.0 };
    let r = ui.add(
        egui::DragValue::new(&mut n.value)
            .speed(speed)
            .max_decimals(n.decimals),
    );
    let label = label.to_owned();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::SpinButton, true, &label));
    r.changed()
}

/// Сдвиг панели от места значения: под строкой.
pub(super) fn below(rect: egui::Rect) -> Pos2 {
    rect.left_bottom() + vec2(0.0, 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn values_under_the_cursor() {
        let src = "Text(\"x\").radius(12).opacity(0.5).width(40%).offset(-8).color(#FF8800)";
        let at = |s: &str| src.find(s).unwrap();
        let (r, v) = value_at(src, at("12") + 1).unwrap();
        assert_eq!(&src[r], "12");
        let Value::Number(n) = v else { panic!() };
        assert_eq!(
            (n.value, n.text(), n.range()),
            (12.0, "12".into(), (0.0, 100.0))
        );
        let (_, v) = value_at(src, at("0.5")).unwrap();
        let Value::Number(mut n) = v else { panic!() };
        assert_eq!(n.range(), (0.0, 1.0));
        n.value = 0.25;
        assert_eq!(n.text(), "0.25");
        n.value = 1.0;
        assert_eq!(n.text(), "1");
        let (r, v) = value_at(src, at("40%") + 2).unwrap();
        assert_eq!(&src[r], "40%");
        let Value::Number(n) = v else { panic!() };
        assert_eq!((n.text(), n.range()), ("40%".into(), (0.0, 100.0)));
        let (r, _) = value_at(src, at("8)")).unwrap();
        assert_eq!(&src[r], "-8");
        let (r, v) = value_at(src, at("#FF") + 3).unwrap();
        assert_eq!(&src[r.clone()], "#FF8800");
        assert_eq!(v, Value::Color(Color32::from_rgb(255, 136, 0)));
        assert_eq!(write(&v), "#FF8800");
        assert_eq!(
            write(&Value::Color(Color32::from_rgba_unmultiplied(
                255, 0, 0, 128
            ))),
            "#FF000080"
        );
        // Слова и тексты — не значения.
        assert!(value_at(src, at("radius")).is_none());
        assert!(value_at(src, at("\"x\"")).is_none());
        // Неверный цвет панели не открывает.
        assert!(value_at("#XYZ", 1).is_none());
    }

    #[test]
    fn modifier_panels_read_and_write_their_brackets() {
        let src = "Rect().size(300, 50%).align(top_left, margin: 4).align(left)\n.padding(8, 16).margin(4).shadow(#00000080, 16, x: 0, y: 6)\n.glow(#F5A54A66, 12).transition(background, 0.15).padding(var(gap)).size(  40 )";
        let at = |s: &str| src.find(s).unwrap();
        let open = |s: &str, k: usize| value_at(src, at(s) + k).map(|(r, v)| (&src[r], v));
        // Размер: проценты — по своему полю; одно число — квадрат.
        let (t, v) = open("300", 1).unwrap();
        assert_eq!(t, "300, 50%");
        let Value::Size(w, h) = v.clone() else {
            panic!("{v:?}")
        };
        assert_eq!((w.text(), h.text()), ("300".into(), "50%".into()));
        assert_eq!(write(&v), "300, 50%");
        let (t, v) = open("40 )", 0).unwrap();
        assert_eq!(t, "40");
        assert_eq!(write(&v), "40");
        // Место: с margin панели нет (там не только слово), просто слово — есть.
        assert!(open("top_left", 2).is_none());
        let (t, v) = open("left)", 1).unwrap();
        assert_eq!((t, v), ("left", Value::Align("left".into())));
        // Отступы: пишутся кратко.
        let (t, v) = open("8, 16", 0).unwrap();
        assert_eq!(t, "8, 16");
        let Value::Sides(mut n) = v else { panic!() };
        assert_eq!(write(&Value::Sides(n.clone())), "8, 16");
        n[3].value = 20.0;
        assert_eq!(write(&Value::Sides(n.clone())), "8, 16, 8, 20");
        n = [8.0; 4].map(Num::whole);
        assert_eq!(write(&Value::Sides(n)), "8");
        let (_, v) = open("4).shadow", 0).unwrap();
        assert!(matches!(v, Value::Sides(_)));
        // Тень и свечение: цвет, размытие, сдвиг.
        let (t, v) = open("16, x", 0).unwrap();
        assert_eq!(t, "#00000080, 16, x: 0, y: 6");
        let Value::Shadow(mut sh) = v else { panic!() };
        sh.y = 10.0;
        sh.blur = 20.5;
        assert_eq!(write(&Value::Shadow(sh)), "#00000080, 20.5, x: 0, y: 10");
        let (_, v) = open("#F5A54A66", 3).unwrap();
        assert_eq!(write(&v), "#F5A54A66, 12");
        // Плавность: что перетекает и время.
        let (t, v) = open("0.15", 1).unwrap();
        assert_eq!(t, "background, 0.15");
        let Value::Transition(mut p, tm) = v else {
            panic!()
        };
        p.push("color".into());
        assert_eq!(write(&Value::Transition(p, tm)), "background, color, 0.15");
        // var(…) в скобках — не панель отступов, а панель переменной (И.14е2).
        assert!(matches!(open("var(gap)", 5), Some((_, Value::Var(..)))));
        // Вне скобок — как раньше.
        assert!(open("Rect", 1).is_none());
    }

    #[test]
    fn icon_panel_searches_lucide_and_the_game_icons() {
        let dir = std::env::temp_dir().join(format!("reyvec-quick-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/icons")).unwrap();
        std::fs::write(dir.join("ui/icons/sword-gold.svg"), b"<svg/>").unwrap();
        let path = dir.join("ui/menu.rui");
        let src = "screen M {\n    Icon(\"star\").font(32)\n}\n";
        let (r, mut v) = value_at(src, src.find("star").unwrap() + 1).unwrap();
        assert_eq!(&src[r], "\"star\"");
        fill(&mut v, &path, src);
        let Value::Icon(mut i) = v else { panic!() };
        assert_eq!(i.own, ["sword-gold"]);
        i.query = "sword".into();
        let found = icon_results(&i);
        assert_eq!(found[0], ("sword-gold".to_owned(), true), "свои — первыми");
        assert!(found.iter().any(|(n, own)| n == "sword" && !own));
        // «ph:» — поиск по Phosphor с полки движка.
        i.query = "ph:dagger".into();
        assert!(icon_results(&i).iter().any(|(n, _)| n == "ph:sword"));
        i.name = "sword".into();
        assert_eq!(write(&Value::Icon(i)), "\"sword\"");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picture_gradient_var_and_class_panels_know_the_project() {
        let dir = std::env::temp_dir().join(format!("reyvec-quick-e2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/images/icons")).unwrap();
        std::fs::create_dir_all(dir.join("ui/themes")).unwrap();
        std::fs::create_dir_all(dir.join("ui/styles")).unwrap();
        for f in ["plate.png", "icons/sword.png", "line.svg"] {
            std::fs::write(dir.join("ui/images").join(f), b"x").unwrap();
        }
        std::fs::write(
            dir.join("ui/themes/my.ruit"),
            "theme My {\n    accent = #F5A54A\n    gap = 14\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/styles/s.ruis"),
            "style card { .radius(4) }\nstyle Button { }\n",
        )
        .unwrap();
        let path = dir.join("ui/menu.rui");
        let src = "head { theme(\"themes/my\") styles(\"styles/s\") }\nstyle big { .font(40) }\nscreen M {\n    Rect().background(gradient(#2A2F3A, #0C0E12, 90)).class(card)\n    Rect().background(frame(\"images/plate.png\", slice: 12)).padding(var(gap))\n    Rect().background(shape(\"images/line.svg\"))\n}\n";
        let at = |s: &str| src.find(s).unwrap();
        let open = |s: &str, k: usize| {
            let (r, mut v) = value_at(src, at(s) + k).unwrap();
            fill(&mut v, &path, src);
            (&src[r], v)
        };
        // Градиент: в скобках gradient, а не весь .background.
        let (t, v) = open("#2A2F3A", 1);
        assert_eq!(t, "#2A2F3A, #0C0E12, 90");
        let Value::Gradient(a, b, mut angle) = v else {
            panic!()
        };
        angle.value = 0.0;
        assert_eq!(write(&Value::Gradient(a, b, angle)), "#2A2F3A, #0C0E12");
        // Рамка: картинки .png из ui/images (и подпапок), край.
        let (t, v) = open("plate.png", 1);
        assert_eq!(t, "\"images/plate.png\", slice: 12");
        let Value::Picture(mut p) = v else { panic!() };
        assert_eq!(p.choices, ["images/icons/sword.png", "images/plate.png"]);
        p.path = "images/icons/sword.png".into();
        assert_eq!(
            write(&Value::Picture(p)),
            "\"images/icons/sword.png\", slice: 12"
        );
        let (_, v) = open("line.svg", 1);
        let Value::Picture(p) = v else { panic!() };
        assert_eq!(p.choices, ["images/line.svg"]);
        // Переменная: переменные темы из head экрана.
        let (t, v) = open("var(gap)", 5);
        assert_eq!(t, "gap");
        let Value::Var(_, list) = v else { panic!() };
        assert_eq!(
            list,
            [
                ("accent".into(), "#F5A54A".into()),
                ("gap".into(), "14".into())
            ]
        );
        // Классы: стили-классы файла и его стилей (виды блоков — не классы).
        let (t, v) = open("card)", 1);
        assert_eq!(t, "card");
        let Value::Class(mut names, list) = v else {
            panic!()
        };
        assert_eq!(list, ["big", "card"]);
        names.push("big".into());
        assert_eq!(write(&Value::Class(names, list)), "card, big");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn translation_screen_and_function_panels() {
        let dir = std::env::temp_dir().join(format!("reyvec-quick-e3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/lang")).unwrap();
        std::fs::write(
            dir.join("ui/lang/ru.rlang"),
            "(\n    name: \"Русский\",\n    texts: {\n        \"menu.play\": \"Играть\",\n    },\n)\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/lang/en.ron"),
            "(\n    name: \"English\",\n    texts: {\n    },\n)\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/menu.luau"),
            "function new_game()\nend\nlocal function hidden()\nend\n",
        )
        .unwrap();
        let path = dir.join("ui/menu.rui");
        let src = "screen Menu {\n    Button(tr(\"menu.play\")) { new_game() }\n    Button(\"b\") { open(Settings) }\n}\nscreen Settings { }\n";
        let at = |s: &str| src.find(s).unwrap();
        let open = |s: &str, k: usize| {
            let (r, mut v) = value_at(src, at(s) + k).unwrap();
            fill(&mut v, &path, src);
            (&src[r], v)
        };
        // Перевод: все языки, недостающий — пустой; текст экрана не меняется.
        let (t, v) = open("menu.play", 2);
        assert_eq!(t, "\"menu.play\"");
        assert_eq!(write(&v), "\"menu.play\"");
        let Value::Tr(tr) = v else { panic!() };
        let words: Vec<_> = tr
            .langs
            .iter()
            .map(|(c, _, w)| (c.as_str(), w.clone()))
            .collect();
        assert_eq!(words, [("ru", Some("Играть".into())), ("en", None)]);
        super::super::quick_more::write_tr(&tr.langs[1].1, "menu.play", "Play").unwrap();
        let en = std::fs::read_to_string(dir.join("ui/lang/en.ron")).unwrap();
        assert!(en.contains("\"menu.play\": \"Play\""), "{en}");
        // Переход: экраны файла.
        let (t, v) = open("Settings)", 2);
        assert_eq!(t, "Settings");
        assert_eq!(
            v,
            Value::Screen("Settings".into(), vec!["Menu".into(), "Settings".into()])
        );
        // Функция кнопки: функции скриптов рядом.
        let (t, v) = open("new_game", 3);
        assert_eq!(t, "new_game");
        let Value::Func(f) = v else { panic!() };
        let names: Vec<_> = f.choices.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["new_game", "hidden"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hint_after_a_dot_inserts_a_modifier() {
        use crate::editor::mouse_build::Bot;
        use egui::{Event, Key, Modifiers};
        let dir = std::env::temp_dir().join(format!("reyvec-quick-hint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hint.rui"),
            "screen HintScreen {\n    Text(\"x\").background(#FF8800)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("HintScreen");
        bot.click("Текстовый");
        // Курсор — в конец строки с текстом: щелчок правее последней буквы.
        let sw = bot.find("Цвет #FF8800").rect;
        bot.click_at(pos2(sw.right() + 300.0, sw.center().y));
        bot.frame(vec![Event::Text(".pa".into())]);
        bot.settle();
        bot.find("Подсказка: модификаторы");
        bot.find(".padding");
        let key = |bot: &mut Bot, k: Key| {
            bot.frame(vec![Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            bot.settle();
        };
        key(&mut bot, Key::Enter);
        let t = bot.ui.ui_screens().text.as_ref().unwrap();
        assert!(
            t.text
                .contains("Text(\"x\").background(#FF8800).padding()\n"),
            "{}",
            t.text
        );
        assert!(t.quick.is_none());
        // Курсор в скобках: набранное число встаёт туда.
        bot.frame(vec![Event::Text("12".into())]);
        bot.settle();
        let t = bot.ui.ui_screens().text.as_ref().unwrap();
        assert!(t.text.contains(".padding(12)\n"), "{}", t.text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn esc(bot: &mut crate::editor::mouse_build::Bot) {
        bot.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        bot.settle();
    }

    /// Ctrl+щелчок с зажатой Ctrl во всех кадрах.
    fn ctrl_click(bot: &mut crate::editor::mouse_build::Bot, at: Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        let m = Modifiers::COMMAND;
        bot.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(at)]);
        for pressed in [true, false] {
            bot.frame(vec![
                Event::ModifiersChanged(m),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: m,
                },
            ]);
        }
        bot.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        bot.settle();
    }

    #[test]
    fn quick_panels_in_text_mode_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-quick-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let file = dir.join("ui/quick.rui");
        std::fs::write(
            &file,
            "screen QuickPanels {\n    Text(\"x\").background(#FF8800).color(#000000)\n    .radius(12)\n    .padding(8, 16)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("QuickPanels");
        assert!(
            !bot.all("Стиль").is_empty(),
            "в визуальном режиме правая панель есть"
        );
        bot.click("Текстовый");
        // Правой панели в текстовом режиме нет: её место у быстрых панелей.
        assert!(bot.all("Стиль").is_empty(), "правая панель не спряталась");
        // Квадратик перед цветом открывает панель цвета; Esc закрывает.
        let a = bot.find("Цвет #FF8800").rect;
        let b = bot.find("Цвет #000000").rect;
        bot.click("Цвет #FF8800");
        bot.find("Быстрая панель: цвет");
        esc(&mut bot);
        assert!(bot.all("Быстрая панель: цвет").is_empty());
        // Где буквы: «#» первого цвета в столбце 25, второго — в 40, у каждого перед
        // ним место квадратика.
        let swatch = a.width() + 6.0;
        let row = a.height() + 6.0;
        let cw = (b.right() - a.right() - swatch) / 15.0;
        let x0 = a.right() + 3.0 - swatch - 25.0 * cw;
        // Ctrl+щелчок по самому цвету — та же панель.
        ctrl_click(&mut bot, pos2(a.right() + 3.0 + 2.5 * cw, a.center().y));
        bot.find("Быстрая панель: цвет");
        // Панель легла на строку ниже: закрыть, чтобы щёлкнуть по числу под ней.
        esc(&mut bot);
        // Ctrl+щелчок по числу 12 в следующей строке — панель числа; «+» правит текст.
        // (`.radius(12)`: «#» в столбце 25 → «1» в столбце 13.)
        ctrl_click(&mut bot, pos2(x0 + 13.5 * cw, a.center().y + row));
        bot.find("Быстрая панель: число");
        bot.click("Больше на шаг");
        bot.click("Больше на шаг");
        let t = bot.ui.ui_screens().text.as_ref().unwrap();
        assert!(t.text.contains(".radius(14)"), "{}", t.text);
        // Через паузу правка проверена и записана в файл.
        std::thread::sleep(super::super::text::CHECK_AFTER + std::time::Duration::from_millis(50));
        bot.settle();
        let disk = std::fs::read_to_string(&file).unwrap();
        assert!(disk.contains(".radius(14)"), "{disk}");
        bot.find("Быстрая панель: число");
        // И.14е1: Ctrl+щелчок в скобках .padding — панель отступов на четыре стороны.
        esc(&mut bot);
        // Над текстом могла появиться строка: место берётся заново.
        let a2 = bot.find("Цвет #FF8800").rect;
        ctrl_click(&mut bot, pos2(x0 + 14.5 * cw, a2.center().y + 2.0 * row));
        bot.find("Быстрая панель: отступы");
        let left = bot.find("Слева");
        bot.set_number(&left, 20.0);
        bot.settle();
        let t = bot.ui.ui_screens().text.as_ref().unwrap();
        assert!(t.text.contains(".padding(8, 16, 8, 20)"), "{}", t.text);
        bot.click("Визуальный");
        assert!(!bot.all("Стиль").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
