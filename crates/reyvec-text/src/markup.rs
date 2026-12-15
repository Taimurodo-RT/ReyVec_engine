//! Разметка внутри строки (ТК.3), как теги Ren'Py: `{b}жирный{/b}`, `{i}`, `{u}`, `{s}`,
//! `{color=#F5A54A}`, `{alpha=0.5}`, `{size=40}` / `{size=+8}` / `{size=*1.5}`,
//! `{font=Pixel}`, `{k=2}` (расстояние между буквами), `{plain}` (снять b, i, u, s),
//! `{cap}` (слова в рамке, как клавиша); вставки без закрывающего тега (ТК.5):
//! `{icon=sword}` — значок, `{image=images/coin.png}` — картинка, `{key=прыжок}` —
//! клавиша, которой это действие делают сейчас; печать по буквам (ТК.6): `{w}` /
//! `{w=0.5}` — ждать нажатия или полсекунды, `{p}` — то же и с новой строки, `{nw}` — не
//! ждать в конце, `{fast}` — всё до него сразу, `{cps=20}…{/cps}` / `{cps=*2}` — скорость
//! печати; раскладка их не видит, кроме `{p}` (перенос строки). `{typed}` ставит печать:
//! всё за ним раскладывается, но не видно — слова не прыгают; `{{` — просто скобка. Один разборщик для всех, кто показывает текст: экранов `.rui`,
//! файлов языков, диалогов.
//!
//! [`parse`] строгий: неизвестный или неверный тег — ошибка с местом в строке (её
//! показывает редактор). [`parse_lenient`] для раскладки: ошибочный тег остаётся в
//! тексте как есть, чтобы строка из данных игры с `{` не пропала.

use reyvec_vector::Color;
use std::ops::Range;

/// Строка без тегов и куски с особым видом (по байтам этой строки).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub spans: Vec<Span>,
    /// Вставки в строку (ТК.5) по порядку.
    pub atoms: Vec<Atom>,
    /// Фуригана (ТК.9): мелкие буквы над словом.
    pub rubies: Vec<Ruby>,
    /// Только для озвучки (ТК.10): `{alt}…{/alt}` — что произнести перед байтом `at`;
    /// на экране этого нет.
    pub alts: Vec<(usize, String)>,
}

/// Фуригана `{rb}漢字{/rb}{rt}かんじ{/rt}` (ТК.9): над байтами `base` строки без тегов
/// мелко пишется `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruby {
    pub base: Range<usize>,
    pub text: String,
}

/// Вставка в строку (ТК.5): стоит перед байтом `at` строки без тегов.
#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    pub at: usize,
    pub kind: AtomKind,
}

/// Что вставлено.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum AtomKind {
    /// `{icon=…}`: значок по имени (Lucide, Phosphor `ph:…` или свой из `ui/icons`).
    Icon(String),
    /// `{image=…}`: картинка по пути от папки экрана.
    Image(String),
    /// `{key=…}`: клавиша или кнопка действия игрока; раскладка ставит вместо неё
    /// название в рамке.
    Key(String),
}

/// Кусок строки с особым видом. Куски могут вкладываться друг в друга: внутренний
/// перебивает внешний.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: SpanStyle,
}

/// Вид куска.
#[derive(Clone, Debug, PartialEq)]
pub enum SpanStyle {
    /// `{b}`: жирный (700); `{plain}` даёт обычный (400).
    Weight(u16),
    /// `{i}`: наклонный.
    Italic(bool),
    Underline(bool),
    Strike(bool),
    /// `{color=#…}`: цвет букв (линейный).
    Color(Color),
    /// `{alpha=0.5}`: множитель прозрачности.
    Alpha(f32),
    /// `{size=…}`: размер относительно окружающего.
    Size(SizeChange),
    /// `{font=…}`: шрифт по имени (имя файла из `ui/fonts` или семейства).
    Font(String),
    /// `{k=2}`: добавка к расстоянию между буквами, в единицах размера блока.
    Spacing(f32),
    /// `{cap}`: слова в рамке, как надпись на клавише.
    Cap,
    /// `{cps=…}` (ТК.6): скорость печати куска (букв в секунду или во сколько раз
    /// быстрее); раскладка её не видит, печать считает сама.
    Speed(SizeChange),
    /// `{wave}`, `{shake}`, `{fade}`, `{grow}`, `{rainbow}` (ТК.7): эффект по буквам;
    /// раскладка его не видит, буквы двигает интерфейс каждый кадр.
    Fx(crate::fx::LetterFx),
    /// `{a=…}` (ТК.8): ссылка — номер цели в [`link_target`]; раскладка её не видит,
    /// интерфейс делает из её букв место для мыши и клавиш, как у кнопки.
    Link(u32),
    /// `{rb}…{/rb}` (ТК.9): слово, над которым пойдёт фуригана `{rt}…{/rt}`; само по
    /// себе вид не меняет.
    RubyBase,
    /// `{noalt}…{/noalt}` (ТК.10): видно, но озвучка пропускает.
    NoAlt,
}

/// Номер цели ссылки `{a=цель}`: одна цель — один номер на всю программу.
pub fn link_id(target: &str) -> u32 {
    let mut all = LINKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(i) = all.iter().position(|t| t == target) {
        return i as u32;
    }
    all.push(target.to_owned());
    (all.len() - 1) as u32
}

/// Цель ссылки по номеру из [`link_id`].
pub fn link_target(id: u32) -> Option<String> {
    let all = LINKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    all.get(id as usize).cloned()
}

static LINKS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Как `{size=…}` меняет размер.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeChange {
    /// `{size=40}`
    To(f32),
    /// `{size=+8}`, `{size=-4}`
    By(f32),
    /// `{size=*1.5}`
    Times(f32),
}

impl SizeChange {
    /// Новый размер при окружающем `around`.
    pub fn apply(self, around: f32) -> f32 {
        match self {
            Self::To(v) => v,
            Self::By(v) => around + v,
            Self::Times(v) => around * v,
        }
        .max(1.0)
    }
}

/// Ошибка разметки: что не так и с какого байта исходной строки.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkupError {
    pub at: usize,
    pub message: String,
}

impl std::fmt::Display for MarkupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Теги, которые понимает разборщик (для подсказок и ошибок).
pub const TAGS: &[&str] = &[
    "b", "i", "u", "s", "plain", "color", "alpha", "size", "font", "k", "cap", "icon", "image",
    "key", "w", "p", "nw", "fast", "cps", "typed", "wave", "shake", "fade", "grow", "rainbow",
    "fx", "a", "rb", "rt", "alt", "noalt",
];

/// Теги печати по буквам (ТК.6): без закрывающего, кроме `{cps}`.
pub const TYPING_TAGS: &[&str] = &["w", "p", "nw", "fast", "cps", "typed"];

/// Теги-вставки (ТК.5): без закрывающего тега.
pub const ATOM_TAGS: &[&str] = &["icon", "image", "key"];

/// Незнакомый тег: коротко и, если есть похожий, «Может, {…}?» (проверки на ПК, А.4:
/// раньше к ошибке приклеивалась справка по всем тегам на полэкрана). Вся справка —
/// [`HELP`], её показывает редактор у «Разметки».
fn unknown_tag(tag: &str, name: &str) -> String {
    let near = TAGS
        .iter()
        .map(|t| (distance(name, t), *t))
        .filter(|(d, t)| *d <= 2 && *d < t.chars().count())
        .min_by_key(|(d, _)| *d);
    match near {
        Some((_, t)) => format!("незнакомый тег {{{tag}}}. Может, {{{t}}}?"),
        None => format!("незнакомый тег {{{tag}}}"),
    }
}

/// Сколько букв поменять, вставить или убрать, чтобы из `a` получилось `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (prev + usize::from(ca != *cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// Подсказка: как пишутся теги.
pub const HELP: &str = "теги: {b}жирный{/b}, {i}, {u}, {s}, {color=#F5A54A}, {alpha=0.5}, {size=+8}, {font=Pixel}, {k=2}, {plain}, {cap}; вставки {icon=sword}, {image=images/coin.png}, {key=прыжок}; печать {w}, {w=0.5}, {p}, {nw}, {fast}, {cps=20}…{/cps}; эффекты {wave}, {shake}, {fade}, {grow}, {rainbow} (сила {wave=2}), свой {fx=имя} — файл ui/fx/имя.slang; ссылка {a=open(Settings)}…{/a}, {a=buy(\"меч\")}, {a=https://…}; фуригана {rb}漢字{/rb}{rt}かんじ{/rt}; озвучка {alt}только вслух{/alt}, {noalt}только видно{/noalt}; скобка — {{";

/// Есть ли в строке что разбирать: без `{` разметки нет.
pub fn has_markup(src: &str) -> bool {
    src.contains('{')
}

/// Разбирает строку; первая ошибка — с местом.
pub fn parse(src: &str) -> Result<Rich, MarkupError> {
    run(src, true)
}

/// Разбирает строку, оставляя ошибочные теги текстом.
pub fn parse_lenient(src: &str) -> Rich {
    run(src, false).unwrap_or_else(|_| Rich {
        text: src.to_owned(),
        ..Rich::default()
    })
}

/// Открытый тег: имя, с какого байта выхода, вид.
struct Open {
    name: &'static str,
    from: usize,
    style: SpanStyle,
    /// Номер по порядку открытия: при равных границах внешний идёт раньше.
    seq: usize,
}

fn run(src: &str, strict: bool) -> Result<Rich, MarkupError> {
    let mut out = Rich::default();
    if !has_markup(src) {
        out.text = src.to_owned();
        return Ok(out);
    }
    let mut open: Vec<Open> = Vec::new();
    let mut spans: Vec<(usize, Span)> = Vec::new();
    let mut opened = 0;
    let mut rest = src;
    let mut at = 0;
    let mut hide_from: Option<usize> = None;
    while let Some(i) = rest.find('{') {
        out.text.push_str(&rest[..i]);
        at += i;
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix("{{") {
            out.text.push('{');
            rest = after;
            at += 2;
            continue;
        }
        let Some(end) = rest.find('}') else {
            if strict {
                return Err(MarkupError {
                    at,
                    message: "тег «{» не закрыт «}»".to_string(),
                });
            }
            break;
        };
        let tag = &rest[1..end];
        if tag.trim() == "typed" {
            // Печать дошла сюда: дальше всё раскладывается, но не видно (ТК.6).
            hide_from.get_or_insert(out.text.len());
            rest = &rest[end + 1..];
            at += end + 1;
            continue;
        }
        if tag.trim() == "alt" {
            // Только для озвучки (ТК.10): текст до `{/alt}` не показывается.
            let after = &rest[end + 1..];
            let (inside, skip) = match after.find("{/alt}") {
                Some(j) => (&after[..j], end + 1 + j + "{/alt}".len()),
                None if strict => {
                    return Err(MarkupError {
                        at,
                        message: "{alt} не закрыт {/alt}".to_string(),
                    });
                }
                None => (after, rest.len()),
            };
            out.alts.push((out.text.len(), plain_text(inside)));
            rest = &rest[skip..];
            at += skip;
            continue;
        }
        if tag.trim() == "rt" {
            // Фуригана (ТК.9): текст до `{/rt}` — не в строку, а над словом `{rb}`.
            let after = &rest[end + 1..];
            let (inside, skip) = match after.find("{/rt}") {
                Some(j) => (&after[..j], end + 1 + j + "{/rt}".len()),
                None if strict => {
                    return Err(MarkupError {
                        at,
                        message: "{rt} не закрыт {/rt}".to_string(),
                    });
                }
                None => (after, rest.len()),
            };
            let base = spans
                .iter()
                .rev()
                .find(|(_, s)| s.style == SpanStyle::RubyBase)
                .map(|(_, s)| s.range.clone())
                .filter(|r| r.end == out.text.len());
            match base {
                Some(base) => {
                    out.rubies.push(Ruby {
                        base,
                        text: plain_text(inside),
                    });
                    rest = &rest[skip..];
                    at += skip;
                }
                None if strict => {
                    return Err(MarkupError {
                        at,
                        message: "{rt} пишется сразу за словом {rb}…{/rb}".to_string(),
                    });
                }
                None => {
                    out.text.push_str(&rest[..skip]);
                    rest = &rest[skip..];
                    at += skip;
                }
            }
            continue;
        }
        if tag.trim() == "p" || tag.trim().starts_with("p=") {
            out.text.push('\n');
        }
        match tag_step(
            tag,
            out.text.len(),
            &mut open,
            &mut spans,
            &mut opened,
            &mut out.atoms,
        ) {
            Ok(()) => {}
            Err(message) if strict => return Err(MarkupError { at, message }),
            Err(_) => out.text.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
        at += end + 1;
    }
    out.text.push_str(rest);
    // Незакрытые теги действуют до конца строки, как в Ren'Py.
    let len = out.text.len();
    for o in open.into_iter().rev() {
        close(&mut spans, o, len);
    }
    // Ненапечатанное — последним куском: прозрачность перемножается с любой другой, а
    // закрывающие теги его не закрывают.
    if let Some(from) = hide_from.filter(|f| *f < len) {
        spans.push((
            usize::MAX,
            Span {
                range: from..len,
                style: SpanStyle::Alpha(0.0),
            },
        ));
    }
    // Внешние раньше внутренних: так parley даст внутренним перебить внешние.
    spans.sort_by(|(sa, a), (sb, b)| {
        a.range
            .start
            .cmp(&b.range.start)
            .then(b.range.end.cmp(&a.range.end))
            .then(sa.cmp(sb))
    });
    out.spans = spans.into_iter().map(|(_, s)| s).collect();
    Ok(out)
}

/// Закрывает тег на байте `to` выхода; пустой кусок не нужен.
fn close(spans: &mut Vec<(usize, Span)>, o: Open, to: usize) {
    if o.from < to {
        spans.push((
            o.seq,
            Span {
                range: o.from..to,
                style: o.style,
            },
        ));
    }
}

/// Один тег: открыть, закрыть или `{plain}`.
fn tag_step(
    tag: &str,
    here: usize,
    open: &mut Vec<Open>,
    spans: &mut Vec<(usize, Span)>,
    opened: &mut usize,
    atoms: &mut Vec<Atom>,
) -> Result<(), String> {
    let seq = *opened;
    *opened += 1;
    if let Some(name) = tag.strip_prefix('/') {
        let name = name.trim();
        let Some(mut i) = open.iter().rposition(|o| o.name == name) else {
            return Err(format!("закрывающий {{/{name}}} без открывающего"));
        };
        // Тег из нескольких кусков (`{plain}`, `{a}`) закрывается целиком.
        while i > 0 && open[i - 1].name == name && open[i - 1].seq == open[i].seq {
            i -= 1;
        }
        // Закрыть и всё, что открыто внутри него (`{b}{i}…{/b}` закрывает и `{i}`).
        for o in open.drain(i..).rev() {
            close(spans, o, here);
        }
        return Ok(());
    }
    let (name, value) = match tag.split_once('=') {
        Some((n, v)) => (n.trim(), Some(v.trim())),
        None => (tag.trim(), None),
    };
    let Some(&known) = TAGS.iter().find(|t| **t == name) else {
        return Err(unknown_tag(tag, name));
    };
    let given = value.filter(|v| !v.is_empty());
    let missing = || format!("у тега {{{name}}} нужно значение: {{{name}=…}}");
    let none = |v: Option<&str>| match v {
        Some(_) => Err(format!("у тега {{{name}}} нет значения")),
        None => Ok(()),
    };
    let number = |v: &str| {
        v.parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{{{name}=…}}: ждал число, а здесь «{v}»"))
    };
    let style = match known {
        "b" => {
            none(value)?;
            SpanStyle::Weight(700)
        }
        "i" => {
            none(value)?;
            SpanStyle::Italic(true)
        }
        "u" => {
            none(value)?;
            SpanStyle::Underline(true)
        }
        "s" => {
            none(value)?;
            SpanStyle::Strike(true)
        }
        "plain" => {
            none(value)?;
            for style in [
                SpanStyle::Weight(crate::NORMAL_WEIGHT),
                SpanStyle::Italic(false),
                SpanStyle::Underline(false),
                SpanStyle::Strike(false),
            ] {
                open.push(Open {
                    name: "plain",
                    from: here,
                    style,
                    seq,
                });
            }
            return Ok(());
        }
        "color" => {
            let v = given.ok_or_else(missing)?;
            SpanStyle::Color(hex(v).ok_or_else(|| {
                format!("{{color=…}}: ждал цвет вида #F5A54A или #F5A54A80, а здесь «{v}»")
            })?)
        }
        "alpha" => {
            let v = given.ok_or_else(missing)?;
            SpanStyle::Alpha(number(v.trim_start_matches('*'))?.clamp(0.0, 1.0))
        }
        "size" => {
            let v = given.ok_or_else(missing)?;
            SpanStyle::Size(if let Some(n) = v.strip_prefix('+') {
                SizeChange::By(number(n)?)
            } else if let Some(n) = v.strip_prefix('-') {
                SizeChange::By(-number(n)?)
            } else if let Some(n) = v.strip_prefix('*') {
                SizeChange::Times(number(n)?.max(0.01))
            } else {
                SizeChange::To(number(v)?)
            })
        }
        "font" => SpanStyle::Font(given.ok_or_else(missing)?.trim_matches('"').to_owned()),
        "k" => SpanStyle::Spacing(number(given.ok_or_else(missing)?)?),
        "cap" => {
            none(value)?;
            SpanStyle::Cap
        }
        "rb" => {
            none(value)?;
            SpanStyle::RubyBase
        }
        "noalt" => {
            none(value)?;
            SpanStyle::NoAlt
        }
        "alt" => return Err("{/alt} закрывает {alt}".to_string()),
        // `{rt}` разбирает сам `run`: сюда попадает только лишний.
        "rt" => {
            return Err("{rt} пишется сразу за словом {rb}…{/rb}".to_string());
        }
        "icon" | "image" | "key" => {
            let v = given.ok_or_else(missing)?.trim_matches('"').to_owned();
            atoms.push(Atom {
                at: here,
                kind: match known {
                    "icon" => AtomKind::Icon(v),
                    "image" => AtomKind::Image(v),
                    _ => AtomKind::Key(v),
                },
            });
            return Ok(());
        }
        // Печать по буквам (ТК.6): раскладке не нужны, только проверка значения.
        "w" | "p" => {
            if let Some(v) = given {
                let secs = number(v)?;
                if secs < 0.0 {
                    return Err(format!(
                        "{{{name}=…}}: секунды не меньше нуля, а здесь «{v}»"
                    ));
                }
            }
            return Ok(());
        }
        "nw" | "fast" | "typed" => {
            none(value)?;
            return Ok(());
        }
        "cps" => {
            let v = given.ok_or_else(missing)?;
            let change = match v.strip_prefix('*') {
                Some(n) => SizeChange::Times(number(n)?),
                None => SizeChange::To(number(v)?),
            };
            let n = match change {
                SizeChange::To(n) | SizeChange::Times(n) | SizeChange::By(n) => n,
            };
            if n <= 0.0 {
                return Err(format!("{{cps=…}}: скорость больше нуля, а здесь «{v}»"));
            }
            SpanStyle::Speed(change)
        }
        "wave" | "shake" | "fade" | "grow" | "rainbow" => {
            let amount = match given {
                Some(v) => number(v.trim_start_matches('*'))?,
                None => 1.0,
            };
            if !(0.0..=10.0).contains(&amount) {
                return Err(format!(
                    "{{{name}=…}}: сила от 0 до 10, а здесь «{}»",
                    given.unwrap_or_default()
                ));
            }
            SpanStyle::Fx(crate::fx::LetterFx {
                kind: crate::fx::FxKind::of_tag(known).expect("имя эффекта"),
                amount,
            })
        }
        // Свой эффект шейдером (ТК.7б): имя файла в ui/fx без «.slang».
        "fx" => {
            let v = given.ok_or_else(missing)?.trim_matches('"');
            let ok = !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '/');
            if !ok {
                return Err(format!(
                    "{{fx=…}}: имя файла эффекта из ui/fx без .slang, латиницей, а здесь «{v}»"
                ));
            }
            SpanStyle::Fx(crate::fx::LetterFx {
                kind: crate::fx::FxKind::Shader(crate::fx::shader_id(v)),
                amount: 1.0,
            })
        }
        // Ссылка (ТК.8): подчёркнута, цель — действие, как у кнопки, или адрес.
        "a" => {
            let v = given.ok_or_else(missing)?;
            for style in [SpanStyle::Underline(true), SpanStyle::Link(link_id(v))] {
                open.push(Open {
                    name: "a",
                    from: here,
                    style,
                    seq,
                });
            }
            return Ok(());
        }
        _ => unreachable!("все имена TAGS разобраны"),
    };
    open.push(Open {
        name: known,
        from: here,
        style,
        seq,
    });
    Ok(())
}

/// Что произнести вслух (ТК.10): текст без тегов, без `{noalt}…{/noalt}` и фуриганы,
/// с `{alt}…{/alt}` на своих местах.
pub fn spoken(src: &str) -> String {
    let rich = parse_lenient(src);
    let quiet: Vec<&Range<usize>> = rich
        .spans
        .iter()
        .filter(|s| s.style == SpanStyle::NoAlt)
        .map(|s| &s.range)
        .collect();
    let mut out = String::new();
    let mut alts = rich.alts.iter().peekable();
    for (i, c) in rich.text.char_indices() {
        while let Some((_, a)) = alts.next_if(|(at, _)| *at <= i) {
            out.push_str(a);
        }
        if !quiet.iter().any(|r| r.contains(&i)) {
            out.push(c);
        }
    }
    for (_, a) in alts {
        out.push_str(a);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Текст без тегов: у фуриганы своих тегов нет, `{{` — скобка.
fn plain_text(src: &str) -> String {
    let mut out = String::new();
    let mut rest = src;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix("{{") {
            out.push('{');
            rest = after;
        } else if let Some(end) = rest.find('}') {
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

/// `#RRGGBB` или `#RRGGBBAA` (sRGB) — линейный цвет.
fn hex(v: &str) -> Option<Color> {
    let h = v.strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let mut c = Color::from_srgb8(byte(0)?, byte(2)?, byte(4)?);
    if h.len() == 8 {
        c.a = f32::from(byte(6)?) / 255.0;
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tag_error_is_short_and_suggests() {
        let e = parse("ok {zap}").unwrap_err().to_string();
        assert!(e.contains("незнакомый тег {zap}"), "{e}");
        assert!(!e.contains("теги:"), "без справки на полэкрана: {e}");
        assert!(e.len() < 120, "{e}");
        let e = parse("{wav}волна{/wav}").unwrap_err().to_string();
        assert!(e.contains("Может, {wave}?"), "{e}");
    }

    /// Озвучка (ТК.10): `{alt}` только вслух, `{noalt}` только на экране, фуригана не
    /// читается второй раз.
    #[test]
    fn alt_text_is_heard_and_not_seen() {
        let src = "{noalt}♥{/noalt}{alt}Здоровье{/alt} 3 из 5, {rb}本{/rb}{rt}ほん{/rt}";
        let r = parse(src).unwrap();
        assert_eq!(r.text, "♥ 3 из 5, 本");
        assert_eq!(spoken(src), "Здоровье 3 из 5, 本");
        assert_eq!(spoken("{b}Привет{/b}{alt}, герой{/alt}"), "Привет, герой");
        assert!(parse("{alt}без конца").is_err());
    }

    #[test]
    fn ruby_goes_over_its_word_and_not_into_the_line() {
        let r = parse("Это {rb}漢字{/rb}{rt}かんじ{/rt} и {rb}本{/rb}{rt}ほ{{ん{/rt}.").unwrap();
        assert_eq!(r.text, "Это 漢字 и 本.");
        assert_eq!(r.rubies.len(), 2);
        assert_eq!(&r.text[r.rubies[0].base.clone()], "漢字");
        assert_eq!(r.rubies[0].text, "かんじ");
        assert_eq!(&r.text[r.rubies[1].base.clone()], "本");
        assert_eq!(r.rubies[1].text, "ほ{ん");
        // Без слова перед ним и без закрывающего — ошибка, мягкий разбор оставляет текст.
        assert!(parse("{rt}かんじ{/rt}").is_err());
        assert!(parse("{rb}漢字{/rb}{rt}かんじ").is_err());
        assert_eq!(parse_lenient("а {rt}б{/rt}").text, "а {rt}б{/rt}");
    }

    #[test]
    fn tags_become_spans_of_plain_text() {
        let r = parse("Жми {b}{color=#FF0000}A{/color}{/b} {{не тег}").unwrap();
        assert_eq!(r.text, "Жми A {не тег}");
        let a = "Жми ".len();
        assert_eq!(r.spans.len(), 2);
        assert_eq!(r.spans[0].range, a..a + 1);
        assert_eq!(r.spans[0].style, SpanStyle::Weight(700));
        assert!(matches!(r.spans[1].style, SpanStyle::Color(c) if c.r > 0.9 && c.g < 0.1));
    }

    #[test]
    fn closing_an_outer_tag_closes_inner_ones_and_open_tags_run_to_the_end() {
        let r = parse("{b}раз {i}два{/b} три {u}четыре").unwrap();
        assert_eq!(r.text, "раз два три четыре");
        let styles: Vec<_> = r
            .spans
            .iter()
            .map(|s| (&r.text[s.range.clone()], &s.style))
            .collect();
        assert_eq!(
            styles,
            vec![
                ("раз два", &SpanStyle::Weight(700)),
                ("два", &SpanStyle::Italic(true)),
                ("четыре", &SpanStyle::Underline(true)),
            ]
        );
    }

    #[test]
    fn sizes_alpha_font_and_spacing() {
        let r = parse("{size=+8}a{/size}{size=*2}b{/size}{size=30}c{/size}{alpha=0.5}d{/alpha}{font=Pixel}e{/font}{k=3}f").unwrap();
        let s: Vec<_> = r.spans.iter().map(|s| s.style.clone()).collect();
        assert_eq!(s[0], SpanStyle::Size(SizeChange::By(8.0)));
        assert_eq!(s[1], SpanStyle::Size(SizeChange::Times(2.0)));
        assert_eq!(s[2], SpanStyle::Size(SizeChange::To(30.0)));
        assert_eq!(s[3], SpanStyle::Alpha(0.5));
        assert_eq!(s[4], SpanStyle::Font("Pixel".into()));
        assert_eq!(s[5], SpanStyle::Spacing(3.0));
        assert_eq!(SizeChange::By(8.0).apply(32.0), 40.0);
    }

    #[test]
    fn mistakes_have_a_place_strictly_and_stay_text_leniently() {
        let e = parse("ok {zap}x").unwrap_err();
        assert_eq!(e.at, 3);
        assert!(e.message.contains("незнакомый тег {zap}"), "{e}");
        assert!(
            parse("{/b}")
                .unwrap_err()
                .message
                .contains("без открывающего")
        );
        assert!(
            parse("{color=red}")
                .unwrap_err()
                .message
                .contains("#F5A54A")
        );
        assert!(parse("{b=1}").is_err() && parse("{size}").is_err() && parse("a {b").is_err());
        let r = parse_lenient("Игрок {zap} {b}x");
        assert_eq!(r.text, "Игрок {zap} x");
        assert_eq!(r.spans.len(), 1);
        assert_eq!(parse_lenient("нет {скобки").text, "нет {скобки");
    }

    /// ТК.5: вставки стоят между буквами и не закрываются; `{cap}` — кусок.
    #[test]
    fn atoms_stand_between_letters() {
        let r =
            parse("Жми {key=прыжок}, {icon=sword} и {image=\"images/coin.png\"}{cap}Esc").unwrap();
        assert_eq!(r.text, "Жми ,  и Esc");
        let at = |s: &str| r.text.find(s).unwrap();
        assert_eq!(
            r.atoms,
            vec![
                Atom {
                    at: at(","),
                    kind: AtomKind::Key("прыжок".into())
                },
                Atom {
                    at: at(",") + 2,
                    kind: AtomKind::Icon("sword".into())
                },
                Atom {
                    at: at("Esc"),
                    kind: AtomKind::Image("images/coin.png".into())
                },
            ]
        );
        assert_eq!(r.spans[0].style, SpanStyle::Cap);
        assert!(parse("{icon}").is_err() && parse("{cap=1}").is_err());
        assert!(parse("{icon=a}{/icon}").is_err(), "вставку не закрывают");
    }

    /// ТК.6: теги печати раскладке не видны, `{p}` — перенос строки; `{typed}` прячет
    /// всё за собой, и закрывающие теги этого не снимают.
    /// Ссылка (ТК.8): подчёркнутый кусок с номером цели; `{/a}` закрывает оба куска,
    /// цель может быть действием со скобками и кавычками.
    #[test]
    fn links_are_underlined_spans() {
        let r = parse(r#"Жми {a=buy("меч")}сюда{/a} и всё"#).unwrap();
        assert_eq!(r.text, "Жми сюда и всё");
        let id = link_id(r#"buy("меч")"#);
        let at = "Жми ".len();
        let span = |style: &SpanStyle| r.spans.iter().find(|s| &s.style == style).cloned();
        assert_eq!(
            span(&SpanStyle::Link(id)).unwrap().range,
            at..at + "сюда".len()
        );
        assert_eq!(
            span(&SpanStyle::Underline(true)).unwrap().range,
            at..at + "сюда".len(),
            "закрывающий тег закрыл и черту"
        );
        assert_eq!(link_target(id).as_deref(), Some(r#"buy("меч")"#));
        assert!(parse("{a}x{/a}").is_err(), "без цели нельзя");
        // `{plain}` тоже закрывается целиком.
        let p = parse("{b}a{plain}b{/plain}c{/b}").unwrap();
        assert!(p.spans.iter().all(|s| s.range.end <= 3), "{:?}", p.spans);
    }

    #[test]
    fn letter_effects_are_spans() {
        use crate::fx::{FxKind, LetterFx};
        let r = parse("a {wave}bc{/wave} {shake=2}d{/shake}").unwrap();
        assert_eq!(r.text, "a bc d");
        let fx: Vec<_> = r
            .spans
            .iter()
            .filter_map(|s| match s.style {
                SpanStyle::Fx(f) => Some((s.range.clone(), f)),
                _ => None,
            })
            .collect();
        assert_eq!(
            fx,
            vec![
                (
                    2..4,
                    LetterFx {
                        kind: FxKind::Wave,
                        amount: 1.0
                    }
                ),
                (
                    5..6,
                    LetterFx {
                        kind: FxKind::Shake,
                        amount: 2.0
                    }
                ),
            ]
        );
        let r = parse("{fx=blesk}ab{/fx}").unwrap();
        assert!(r.spans.iter().any(|s| matches!(
            s.style,
            SpanStyle::Fx(crate::fx::LetterFx {
                kind: crate::fx::FxKind::Shader(_),
                ..
            })
        )));
        assert!(parse("{fx=не так}x").is_err());
        let e = parse("{grow=99}x").unwrap_err();
        assert!(e.message.contains("от 0 до 10"), "{e}");
        for k in crate::fx::ALL {
            assert!(TAGS.contains(&k.tag()), "{}", k.tag());
        }
    }

    #[test]
    fn typing_tags_and_the_typed_mark() {
        let r = parse("Раз{w} два{w=0.5}{p}три{nw}{fast} {cps=*2}быстро{/cps}{cps=10}x").unwrap();
        assert_eq!(r.text, "Раз два\nтри быстроx");
        assert!(
            r.spans
                .iter()
                .all(|s| matches!(s.style, SpanStyle::Speed(_)))
        );
        assert!(parse("{w=-1}").is_err() && parse("{nw=1}").is_err());
        assert!(parse("{cps}").is_err() && parse("{cps=0}").is_err());
        assert!(parse("{typed=1}").is_err());
        let r = parse("{b}ab{typed}cd{/b}ef").unwrap();
        assert_eq!(r.text, "abcdef");
        let hidden: Vec<_> = r
            .spans
            .iter()
            .filter(|s| s.style == SpanStyle::Alpha(0.0))
            .map(|s| s.range.clone())
            .collect();
        assert_eq!(hidden, vec![2..6], "ef тоже не видно, хоть {{/b}} и закрыт");
        assert!(parse("ab{typed}").unwrap().spans.is_empty());
    }

    #[test]
    fn plain_resets_the_four_looks() {
        let r = parse("{b}{i}a{plain}b{/plain}c").unwrap();
        let at_b: Vec<_> = r
            .spans
            .iter()
            .filter(|s| s.range.contains(&1))
            .map(|s| s.style.clone())
            .collect();
        assert!(at_b.contains(&SpanStyle::Weight(400)) && at_b.contains(&SpanStyle::Italic(false)));
    }
}
