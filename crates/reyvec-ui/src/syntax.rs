//! Разбор текста `.rui` в дерево блоков (вид как у SwiftUI, решение 0022).
//!
//! ```text
//! screen Demo {
//!     Column(spacing: 16, align: center) {
//!         Text("Привет").font(32)
//!         Rect().size(200, 40).background(#F5A54A).radius(8)
//!     }
//!     .align(center)
//! }
//! ```
//!
//! Блок — имя с большой буквы, в скобках главные значения (по порядку или `имя: значение`),
//! в фигурных скобках вложенные блоки, дальше модификаторы `.имя(...)` через точку, каждый
//! можно с новой строки. Модификатор может нести свой блок модификаторов:
//! `.hover { .background(#fff) }` (состояния, шаг И.2). Комментарии — `//` до конца строки.
//!
//! Здесь только разбор: что значат имена и значения, решает [`crate::model`].

use crate::UiError;

/// Место в файле: строка и столбец (с единицы), для понятных ошибок.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    pub line: u32,
    pub column: u32,
    /// Какой файл: 0 — сам экран, дальше — подключённые в `head` по порядку чтения.
    pub file: u16,
}

impl std::fmt::Display for Pos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "строка {}, столбец {}", self.line, self.column)
    }
}

/// Значение в скобках.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Число: пиксели экрана 1920×1080, доли, секунды — как поймёт модификатор.
    Number(f32),
    /// Число со знаком `%`: доля от размера родителя.
    Percent(f32),
    /// Строка в кавычках.
    Text(String),
    /// Цвет `#RRGGBB` или `#RRGGBBAA` в sRGB, как в редакторах.
    Color([u8; 4]),
    /// Имя или путь через точку: `center`, `theme.accent`, `game.hero.stamina`.
    Name(String),
    /// Вызов: `tr("menu.title")`, `image("...")`, `var(accent)`.
    Call(String, Vec<Arg>),
    /// Формула: `var(gap) * 2`, `100% - 32`. Знак: `+`, `-`, `*`, `/`; сравнения `<`,
    /// `>`, `≤`, `≥`, `=` (`==`) и `≠` (`!=`).
    Op(Box<Value>, char, Box<Value>),
    /// Выбор: `game.hero.hp < 2 ? var(danger) : var(accent)`.
    If(Box<Value>, Box<Value>, Box<Value>),
    /// Связь в обе стороны: `$settings.audio.volume`. Ползунок показывает значение по
    /// пути и сам пишет туда новое.
    Bind(String),
}

impl Value {
    /// Как значение называется в ошибках.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Number(_) => "число",
            Value::Percent(_) => "проценты",
            Value::Text(_) => "строка",
            Value::Color(_) => "цвет",
            Value::Name(_) => "имя",
            Value::Call(..) => "вызов",
            Value::Op(..) => "формула",
            Value::If(..) => "выбор ? :",
            Value::Bind(_) => "связь $",
        }
    }
}

/// Значение в скобках с необязательным именем: `16` или `spacing: 16`.
#[derive(Clone, Debug, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Value,
    pub pos: Pos,
}

/// Модификатор `.имя(аргументы) { модификаторы }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub name: String,
    pub args: Vec<Arg>,
    /// Модификаторы в фигурных скобках: для состояний (`.hover { ... }`).
    pub inner: Option<Vec<Modifier>>,
    pub pos: Pos,
}

/// Блок: `Имя(аргументы) { блоки }` и модификаторы.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: String,
    pub args: Vec<Arg>,
    /// Вложенные блоки; `None` — фигурных скобок не было.
    pub children: Option<Vec<Node>>,
    pub modifiers: Vec<Modifier>,
    pub pos: Pos,
}

/// Чем объявлен экран: `screen` (экран со стопкой «Назад») или `overlay` (экран поверх
/// игры, без стопки; старое слово — `layer`, Ст.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    Screen,
    Overlay,
}

/// Объявление верхнего уровня: `screen Имя { блоки }` и модификаторы экрана.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenDecl {
    pub kind: ScreenKind,
    pub name: String,
    pub children: Vec<Node>,
    pub modifiers: Vec<Modifier>,
    pub pos: Pos,
}

/// Что подключает строка блока `head`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncludeKind {
    /// `theme("themes/forge")`: файл с темами (наборами переменных).
    Theme,
    /// `styles("styles/menu")`: файл со стилями.
    Styles,
}

/// Строка блока `head`: что и откуда подключить. Путь — от папки `ui/`, без `.rui`.
#[derive(Clone, Debug, PartialEq)]
pub struct Include {
    pub kind: IncludeKind,
    pub path: String,
    pub pos: Pos,
}

/// `script("путь")` из `head` и где он написан.
pub type Script = (String, Pos);

/// Путь логики экранов: файл узлов `.rlogic` или код `.luau`.
pub fn is_script_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !path.trim().is_empty() && (lower.ends_with(".rlogic") || lower.ends_with(".luau"))
}

/// Звено селектора стиля: вид блока или экран (с большой буквы) и классы (с маленькой).
/// `Button`, `danger`, `Button.big.red`.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    pub kind: Option<String>,
    pub classes: Vec<String>,
    pub pos: Pos,
}

impl std::fmt::Display for Selector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut first = true;
        if let Some(k) = &self.kind {
            f.write_str(k)?;
            first = false;
        }
        for c in &self.classes {
            if !first {
                f.write_str(".")?;
            }
            f.write_str(c)?;
            first = false;
        }
        Ok(())
    }
}

/// Стиль: `style Селектор { модификаторы и вложенные стили }`.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleRule {
    pub selector: Selector,
    pub modifiers: Vec<Modifier>,
    /// Вложенные стили: действуют на блоки внутри блока этого селектора.
    pub nested: Vec<StyleRule>,
    pub pos: Pos,
}

/// Тема: `theme Имя { имя = значение ... style Вид { ... } }` — переменные и базовые
/// стили (И.14г). Базовые стили действуют, только пока тема включена, и слабее всех
/// остальных стилей: файл стилей и стили экрана правят их поверх.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDecl {
    pub name: String,
    pub vars: Vec<(String, Value, Pos)>,
    pub styles: Vec<StyleRule>,
    pub pos: Pos,
}

/// Ключевой кадр анимации: доля пути от 0 до 1 и модификаторы вида в этот миг.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    pub at: f32,
    pub modifiers: Vec<Modifier>,
    pub pos: Pos,
}

/// Анимация (И.6д): `animation Pulse { 0% { .glow(#F5A54A, 8) } 50% { ... } }`.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationDecl {
    pub name: String,
    /// Кадры по возрастанию доли.
    pub keys: Vec<Keyframe>,
    pub pos: Pos,
}

/// Параметр элемента библиотеки: имя, связь ли (`$value`) и значение по умолчанию
/// (`enabled: true`).
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub bind: bool,
    pub default: Option<Value>,
    pub pos: Pos,
}

/// Элемент библиотеки (Б.1): `piece Checkbox(label, $value) { Row { … } }` — один
/// корневой блок с параметрами. Вызов `Checkbox("Музыка", $settings.music)` в экране
/// раскрывается в этот блок при сборке, `Slot()` в теле — дети из места вызова.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub body: Node,
    pub pos: Pos,
}

/// Разобранный файл.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    /// Подключения из блока `head` по порядку.
    pub head: Vec<Include>,
    /// Логика экранов файла (ЛЭ.1): `script("scenes/scripts/ekrany/shop.rlogic")` в
    /// `head`. Путь от папки проекта, файл узлов `.rlogic` или код `.luau`. Один на файл.
    pub script: Option<(String, Pos)>,
    pub screens: Vec<ScreenDecl>,
    pub themes: Vec<ThemeDecl>,
    pub styles: Vec<StyleRule>,
    pub animations: Vec<AnimationDecl>,
    /// Переменные по умолчанию `vars { имя = значение }` (раунд 6): берутся, когда
    /// у включённой темы такой переменной нет. Так файл стилей несёт свои переменные
    /// с собой и работает с любой темой.
    pub vars: Vec<(String, Value, Pos)>,
    /// Элементы библиотеки `piece Имя(…) { … }` (Б.1).
    pub pieces: Vec<PieceDecl>,
    /// Старые слова языка, которые разбор понял по-новому (Ст.6): предупреждения и
    /// правка файла редактором ([`crate::lexicon::modernize`]).
    pub old_words: Vec<crate::lexicon::OldWord>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Number(f32),
    Percent(f32),
    Text(String),
    Color([u8; 4]),
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Dot,
    Eq,
    Plus,
    Minus,
    Star,
    Slash,
    /// Сравнение для `.when`: `<`, `>`, `≤` (`<=`), `≥` (`>=`).
    Cmp(char),
    /// `?` в выборе `a ? b : c`.
    Question,
    /// `$` перед путём: связь в обе стороны.
    Dollar,
    /// Строка со вставками `"Монеты: \(game.hero.coins)"`: куски и значения.
    Interp(Vec<Arg>),
    Eof,
}

impl Tok {
    fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("«{s}»"),
            Tok::Number(n) => format!("число {n}"),
            Tok::Percent(n) => format!("{n}%"),
            Tok::Text(_) => "строка".into(),
            Tok::Color(_) => "цвет".into(),
            Tok::LParen => "«(»".into(),
            Tok::RParen => "«)»".into(),
            Tok::LBrace => "«{»".into(),
            Tok::RBrace => "«}»".into(),
            Tok::Comma => "запятая".into(),
            Tok::Colon => "двоеточие".into(),
            Tok::Dot => "точка".into(),
            Tok::Eq => "«=»".into(),
            Tok::Plus => "«+»".into(),
            Tok::Minus => "«-»".into(),
            Tok::Star => "«*»".into(),
            Tok::Slash => "«/»".into(),
            Tok::Cmp(c) => format!("«{c}»"),
            Tok::Question => "«?»".into(),
            Tok::Dollar => "«$»".into(),
            Tok::Interp(_) => "строка".into(),
            Tok::Eof => "конец файла".into(),
        }
    }
}

/// Значение вставки `\(…)` в строке; места — от начала вставки в файле. После
/// запятой — формат числа (ТК.3б): `\(game.hero.coins, 000)`, `\(game.time, m:ss)`.
fn inserted(src: &str, at: Pos, file: u16) -> Result<Value, UiError> {
    if let Some(comma) = top_comma(src) {
        let spec = src[comma + 1..].trim();
        crate::data::NumberFormat::parse(spec).map_err(|message| UiError::Syntax {
            pos: at,
            message: format!("формат во вставке \\(…, {spec}): {message}"),
        })?;
        let value = inserted_value(&src[..comma], at, file)?;
        let pos = at;
        let args = vec![
            Arg {
                name: None,
                value,
                pos,
            },
            Arg {
                name: None,
                value: Value::Text(spec.to_owned()),
                pos,
            },
        ];
        return Ok(Value::Call(crate::data::FORMAT.into(), args));
    }
    inserted_value(src, at, file)
}

/// Запятая вне скобок и кавычек.
fn top_comma(src: &str) -> Option<usize> {
    let (mut depth, mut quoted) = (0i32, false);
    for (i, c) in src.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn inserted_value(src: &str, at: Pos, file: u16) -> Result<Value, UiError> {
    let shift = |p: Pos| Pos {
        line: at.line + p.line - 1,
        column: if p.line == 1 {
            at.column + 1 + p.column
        } else {
            p.column
        },
        file,
    };
    let toks = lex(src, file)
        .map_err(|e| match e {
            UiError::Syntax { pos, message } => UiError::Syntax {
                pos: shift(pos),
                message,
            },
            other => other,
        })?
        .into_iter()
        .map(|(t, p)| (t, shift(p)))
        .collect();
    let mut p = Parser { toks, at: 0 };
    if *p.peek() == Tok::Eof {
        return Err(UiError::Syntax {
            pos: at,
            message: "пустая вставка \\(): внутри пишется значение, \\(game.hero.coins)".into(),
        });
    }
    let v = p.value()?;
    match p.next() {
        (Tok::Eof, _) => Ok(v),
        (t, pos) => Err(UiError::Syntax {
            pos,
            message: format!("во вставке \\(…) одно значение, а дальше {}", t.describe()),
        }),
    }
}

fn lex(src: &str, file: u16) -> Result<Vec<(Tok, Pos)>, UiError> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let (mut i, mut line, mut col) = (0usize, 1u32, 1u32);
    let err = |pos: Pos, message: String| UiError::Syntax { pos, message };
    while i < chars.len() {
        let c = chars[i];
        let pos = Pos {
            line,
            column: col,
            file,
        };
        // Минус перед числом — знак числа, если перед ним не стоит значение: `-4`, но
        // `100% - 4` и `var(a)-4` — вычитание.
        let after_value = matches!(
            out.last(),
            Some((
                Tok::Number(_) | Tok::Percent(_) | Tok::Ident(_) | Tok::RParen | Tok::Color(_),
                _
            ))
        );
        let step = |n: usize, i: &mut usize, col: &mut u32| {
            *i += n;
            *col += n as u32;
        };
        match c {
            '\n' => {
                i += 1;
                line += 1;
                col = 1;
            }
            c if c.is_whitespace() => step(1, &mut i, &mut col),
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '=' | '!' if chars.get(i + 1) == Some(&'=') => {
                out.push((Tok::Cmp(if c == '=' { '=' } else { '≠' }), pos));
                step(2, &mut i, &mut col);
            }
            '?' => {
                out.push((Tok::Question, pos));
                step(1, &mut i, &mut col);
            }
            '$' => {
                out.push((Tok::Dollar, pos));
                step(1, &mut i, &mut col);
            }
            '(' | ')' | '{' | '}' | ',' | ':' | '=' | '+' | '*' | '/' => {
                out.push((
                    match c {
                        '(' => Tok::LParen,
                        ')' => Tok::RParen,
                        '{' => Tok::LBrace,
                        '}' => Tok::RBrace,
                        ',' => Tok::Comma,
                        '=' => Tok::Eq,
                        '+' => Tok::Plus,
                        '*' => Tok::Star,
                        '/' => Tok::Slash,
                        _ => Tok::Colon,
                    },
                    pos,
                ));
                step(1, &mut i, &mut col);
            }
            '.' if !chars.get(i + 1).is_some_and(char::is_ascii_digit) => {
                out.push((Tok::Dot, pos));
                step(1, &mut i, &mut col);
            }
            '"' => {
                let mut text = String::new();
                // Вставки `\(…)`: куски строки и значения по порядку.
                let mut parts: Vec<Arg> = Vec::new();
                i += 1;
                col += 1;
                loop {
                    match chars.get(i) {
                        None | Some('\n') => {
                            return Err(err(pos, "строка не закрыта кавычкой \"".into()));
                        }
                        Some('"') => {
                            i += 1;
                            col += 1;
                            break;
                        }
                        Some('\\') if chars.get(i + 1) == Some(&'(') => {
                            let at = Pos {
                                line,
                                column: col,
                                file,
                            };
                            let start = i + 2;
                            let mut depth = 1;
                            let mut end = start;
                            while end < chars.len() && chars[end] != '\n' {
                                match chars[end] {
                                    '(' => depth += 1,
                                    ')' => {
                                        depth -= 1;
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                                end += 1;
                            }
                            if depth != 0 {
                                return Err(err(at, "вставка \\( в строке не закрыта «)»".into()));
                            }
                            let inner: String = chars[start..end].iter().collect();
                            let value = inserted(&inner, at, file)?;
                            if !text.is_empty() {
                                parts.push(Arg {
                                    name: None,
                                    value: Value::Text(std::mem::take(&mut text)),
                                    pos: at,
                                });
                            }
                            parts.push(Arg {
                                name: None,
                                value,
                                pos: at,
                            });
                            let n = end + 1 - i;
                            i += n;
                            col += n as u32;
                        }
                        Some('\\') => {
                            let e = chars.get(i + 1).copied();
                            text.push(match e {
                                Some('n') => '\n',
                                Some('"') => '"',
                                Some('\\') => '\\',
                                _ => {
                                    return Err(err(
                                        Pos {
                                            line,
                                            column: col,
                                            file,
                                        },
                                        "в строке после \\ бывает только n, \", \\ или вставка \\(…)".into(),
                                    ));
                                }
                            });
                            i += 2;
                            col += 2;
                        }
                        Some(&ch) => {
                            text.push(ch);
                            i += 1;
                            col += 1;
                        }
                    }
                }
                if parts.is_empty() {
                    out.push((Tok::Text(text), pos));
                } else {
                    if !text.is_empty() {
                        parts.push(Arg {
                            name: None,
                            value: Value::Text(text),
                            pos,
                        });
                    }
                    out.push((Tok::Interp(parts), pos));
                }
            }
            '#' => {
                let start = i + 1;
                let mut end = start;
                while end < chars.len() && chars[end].is_ascii_hexdigit() {
                    end += 1;
                }
                let hex: String = chars[start..end].iter().collect();
                let color = parse_hex(&hex).ok_or_else(|| {
                    err(
                        pos,
                        format!("цвет пишется #RRGGBB или #RRGGBBAA, а здесь «#{hex}»"),
                    )
                })?;
                out.push((Tok::Color(color), pos));
                let n = end - i;
                step(n, &mut i, &mut col);
            }
            '<' | '>' => {
                let eq = chars.get(i + 1) == Some(&'=');
                let op = match (c, eq) {
                    ('<', false) => '<',
                    ('>', false) => '>',
                    ('<', true) => '≤',
                    _ => '≥',
                };
                out.push((Tok::Cmp(op), pos));
                step(1 + usize::from(eq), &mut i, &mut col);
            }
            '-' if after_value
                || !chars
                    .get(i + 1)
                    .is_some_and(|n| n.is_ascii_digit() || *n == '.') =>
            {
                out.push((Tok::Minus, pos));
                step(1, &mut i, &mut col);
            }
            c if c.is_ascii_digit() || c == '-' || c == '.' => {
                let start = i;
                let mut end = i + 1;
                while end < chars.len() && (chars[end].is_ascii_digit() || chars[end] == '.') {
                    end += 1;
                }
                let text: String = chars[start..end].iter().collect();
                let value: f32 = text
                    .parse()
                    .map_err(|_| err(pos, format!("«{text}» — не число")))?;
                let percent = chars.get(end) == Some(&'%');
                out.push((
                    if percent {
                        Tok::Percent(value)
                    } else {
                        Tok::Number(value)
                    },
                    pos,
                ));
                let n = end - i + usize::from(percent);
                step(n, &mut i, &mut col);
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                let mut end = i;
                while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                out.push((Tok::Ident(chars[start..end].iter().collect()), pos));
                let n = end - i;
                step(n, &mut i, &mut col);
            }
            other => return Err(err(pos, format!("непонятный знак «{other}»"))),
        }
    }
    out.push((
        Tok::Eof,
        Pos {
            line,
            column: col,
            file,
        },
    ));
    Ok(out)
}

/// Цвет из текста данных игры: `#E07A5F` или `#E07A5F80` (решётка обязательна).
pub fn color_from_text(text: &str) -> Option<[u8; 4]> {
    parse_hex(text.trim().strip_prefix('#')?)
}

fn parse_hex(hex: &str) -> Option<[u8; 4]> {
    if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
        return None;
    }
    let byte = |k: usize| u8::from_str_radix(&hex[k..k + 2], 16).ok();
    Some([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if hex.len() == 8 { byte(6)? } else { 255 },
    ])
}

/// Переменные и базовые стили темы.
type ThemeBody = (Vec<(String, Value, Pos)>, Vec<StyleRule>);

struct Parser {
    toks: Vec<(Tok, Pos)>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.at].0
    }

    fn pos(&self) -> Pos {
        self.toks[self.at].1
    }

    fn next(&mut self) -> (Tok, Pos) {
        let t = self.toks[self.at].clone();
        if self.at + 1 < self.toks.len() {
            self.at += 1;
        }
        t
    }

    fn error(&self, message: String) -> UiError {
        UiError::Syntax {
            pos: self.pos(),
            message,
        }
    }

    fn expect(&mut self, tok: Tok, what: &str) -> Result<Pos, UiError> {
        if *self.peek() == tok {
            Ok(self.next().1)
        } else {
            Err(self.error(format!("ждал {what}, а здесь {}", self.peek().describe())))
        }
    }

    fn ident(&mut self, what: &str) -> Result<(String, Pos), UiError> {
        match self.next() {
            (Tok::Ident(s), pos) => Ok((s, pos)),
            (t, pos) => Err(UiError::Syntax {
                pos,
                message: format!("ждал {what}, а здесь {}", t.describe()),
            }),
        }
    }

    fn document(&mut self) -> Result<Document, UiError> {
        let mut doc = Document::default();
        loop {
            match self.peek().clone() {
                Tok::Eof => return Ok(doc),
                Tok::Ident(word) if word == "screen" || word == "overlay" => {
                    let pos = self.next().1;
                    let kind = if word == "screen" {
                        ScreenKind::Screen
                    } else {
                        ScreenKind::Overlay
                    };
                    let (name, _) = self.ident("имя экрана после «screen»")?;
                    let children = self.children()?;
                    let modifiers = self.modifiers()?;
                    if doc.screens.iter().any(|s| s.name == name) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("экран «{name}» уже есть в этом файле"),
                        });
                    }
                    doc.screens.push(ScreenDecl {
                        kind,
                        name,
                        children,
                        modifiers,
                        pos,
                    });
                }
                Tok::Ident(word) if word == "head" => {
                    let pos = self.next().1;
                    if !doc.head.is_empty()
                        || doc.script.is_some()
                        || !doc.screens.is_empty()
                        || !doc.themes.is_empty()
                        || !doc.styles.is_empty()
                        || !doc.animations.is_empty()
                    {
                        return Err(UiError::Syntax {
                            pos,
                            message: "head пишется один раз, в самом начале файла".into(),
                        });
                    }
                    (doc.head, doc.script) = self.head()?;
                }
                Tok::Ident(word) if word == "theme" => {
                    let pos = self.next().1;
                    let (name, _) = self.ident("имя темы после «theme»")?;
                    if doc.themes.iter().any(|t| t.name == name) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("тема «{name}» уже есть в этом файле"),
                        });
                    }
                    let (vars, styles) = self.theme_vars()?;
                    doc.themes.push(ThemeDecl {
                        name,
                        vars,
                        styles,
                        pos,
                    });
                }
                Tok::Ident(word) if word == "style" => {
                    self.next();
                    let rule = self.style_rule()?;
                    doc.styles.push(rule);
                }
                Tok::Ident(word) if word == "vars" => {
                    let pos = self.next().1;
                    let (vars, styles) = self.theme_vars()?;
                    if let Some(s) = styles.first() {
                        return Err(UiError::Syntax {
                            pos: s.pos,
                            message: "в vars { } только переменные «имя = значение»; стили — style Имя { } рядом".into(),
                        });
                    }
                    for (name, value, at) in vars {
                        if doc.vars.iter().any(|(n, ..)| *n == name) {
                            return Err(UiError::Syntax {
                                pos: at,
                                message: format!("переменная «{name}» уже есть в vars этого файла"),
                            });
                        }
                        doc.vars.push((name, value, at));
                    }
                    let _ = pos;
                }
                Tok::Ident(word) if word == "piece" => {
                    let pos = self.next().1;
                    let piece = self.piece(pos)?;
                    if doc.pieces.iter().any(|p| p.name == piece.name) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("элемент «{}» уже есть в этом файле", piece.name),
                        });
                    }
                    doc.pieces.push(piece);
                }
                Tok::Ident(word) if word == "animation" => {
                    let pos = self.next().1;
                    let (name, _) = self.ident("имя анимации после «animation»")?;
                    if doc.animations.iter().any(|a| a.name == name) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("анимация «{name}» уже есть в этом файле"),
                        });
                    }
                    let keys = self.keyframes(&name)?;
                    doc.animations.push(AnimationDecl { name, keys, pos });
                }
                other => {
                    return Err(self.error(format!(
                        "файл состоит из head {{ ... }}, «screen Имя {{ ... }}», «layer Имя {{ ... }}», «theme Имя {{ ... }}», «style Имя {{ ... }}», «vars {{ ... }}», «animation Имя {{ ... }}» и «piece Имя(…) {{ … }}», а здесь {}",
                        other.describe()
                    )));
                }
            }
        }
    }

    /// `{ theme("путь") styles("путь") }`
    fn head(&mut self) -> Result<(Vec<Include>, Option<Script>), UiError> {
        self.expect(Tok::LBrace, "«{» после head")?;
        let mut out = Vec::new();
        let mut script: Option<Script> = None;
        loop {
            match self.next() {
                (Tok::RBrace, _) => return Ok((out, script)),
                (Tok::Ident(word), pos) if word == "script" => {
                    let help = "script(\"scenes/scripts/ekrany/menu.rlogic\"): логика экранов этого файла, путь от папки проекта, файл .rlogic или .luau";
                    let args = self.args()?;
                    let path = match &args[..] {
                        [
                            Arg {
                                name: None,
                                value: Value::Text(t),
                                ..
                            },
                        ] if is_script_path(t) => t.clone(),
                        _ => {
                            return Err(UiError::Syntax {
                                pos,
                                message: help.into(),
                            });
                        }
                    };
                    if script.is_some() {
                        return Err(UiError::Syntax {
                            pos,
                            message: "script(…) в head пишется один раз: один файл логики на файл экранов (общее выносится в модуль и подключается require)".into(),
                        });
                    }
                    script = Some((path, pos));
                }
                (Tok::Ident(word), pos) => {
                    let kind = match word.as_str() {
                        "theme" => IncludeKind::Theme,
                        "styles" => IncludeKind::Styles,
                        "import" => {
                            return Err(UiError::Meaning {
                                pos,
                                message: "import (свои блоки из других файлов) появится вместе с компонентами, позже".into(),
                            });
                        }
                        other => {
                            return Err(UiError::Syntax {
                                pos,
                                message: format!(
                                    "в head бывают theme(\"путь\"), styles(\"путь\") и script(\"путь\"), а здесь «{other}»"
                                ),
                            });
                        }
                    };
                    let args = self.args()?;
                    let path = match &args[..] {
                        [
                            Arg {
                                name: None,
                                value: Value::Text(t),
                                ..
                            },
                        ] => t.clone(),
                        _ => {
                            return Err(UiError::Syntax {
                                pos,
                                message: format!(
                                    "{word}: один путь в кавычках от папки ui/, например {word}(\"styles/menu\")"
                                ),
                            });
                        }
                    };
                    out.push(Include { kind, path, pos });
                }
                (Tok::Eof, pos) => {
                    return Err(UiError::Syntax {
                        pos,
                        message: "не хватает «}»: head не закрыт".into(),
                    });
                }
                (t, pos) => {
                    return Err(UiError::Syntax {
                        pos,
                        message: format!(
                            "в head бывают theme(\"путь\"), styles(\"путь\") и script(\"путь\"), а здесь {}",
                            t.describe()
                        ),
                    });
                }
            }
        }
    }

    /// `{ имя = значение ... style Вид { ... } }`
    fn theme_vars(&mut self) -> Result<ThemeBody, UiError> {
        self.expect(Tok::LBrace, "«{» после имени темы")?;
        let mut vars: Vec<(String, Value, Pos)> = Vec::new();
        let mut styles = Vec::new();
        loop {
            match self.next() {
                (Tok::RBrace, _) => return Ok((vars, styles)),
                // Базовый стиль темы (И.14г): `style Button { ... }`. Переменная с именем
                // `style` по-прежнему пишется через «=».
                (Tok::Ident(name), _) if name == "style" && *self.peek() != Tok::Eq => {
                    styles.push(self.style_rule()?);
                }
                (Tok::Ident(name), pos) => {
                    self.expect(Tok::Eq, &format!("«=» после «{name}»: {name} = значение"))?;
                    let value = self.value()?;
                    if vars.iter().any(|(n, ..)| *n == name) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("переменная «{name}» уже есть в этой теме"),
                        });
                    }
                    vars.push((name, value, pos));
                }
                (Tok::Eof, pos) => {
                    return Err(UiError::Syntax {
                        pos,
                        message: "не хватает «}»: тема не закрыта".into(),
                    });
                }
                (t, pos) => {
                    return Err(UiError::Syntax {
                        pos,
                        message: format!(
                            "в теме пишутся переменные «имя = значение», а здесь {}",
                            t.describe()
                        ),
                    });
                }
            }
        }
    }

    /// `Button.big`, `danger`, `MainMenu`.
    fn selector(&mut self) -> Result<Selector, UiError> {
        let (first, pos) = self.ident("имя вида блока (Button) или класса (danger)")?;
        let mut sel = Selector {
            kind: None,
            classes: Vec::new(),
            pos,
        };
        if first.chars().next().is_some_and(char::is_uppercase) {
            sel.kind = Some(first);
        } else {
            sel.classes.push(first);
        }
        while *self.peek() == Tok::Dot {
            self.next();
            let (class, pos) = self.ident("имя класса после точки")?;
            if class.chars().next().is_some_and(char::is_uppercase) {
                return Err(UiError::Syntax {
                    pos,
                    message: format!(
                        "после точки в стиле — класс с маленькой буквы, а «{class}» с большой: вид блока пишется первым, Button.big"
                    ),
                });
            }
            sel.classes.push(class);
        }
        Ok(sel)
    }

    /// `Селектор { модификаторы и вложенные стили }` (слово `style` уже прочитано).
    fn style_rule(&mut self) -> Result<StyleRule, UiError> {
        let selector = self.selector()?;
        let pos = selector.pos;
        self.expect(Tok::LBrace, &format!("«{{» после «{selector}»"))?;
        let mut modifiers = Vec::new();
        let mut nested = Vec::new();
        loop {
            match self.peek() {
                Tok::RBrace => {
                    self.next();
                    return Ok(StyleRule {
                        selector,
                        modifiers,
                        nested,
                        pos,
                    });
                }
                Tok::Dot => modifiers.extend(self.modifiers()?),
                // `when(width < 1280) { ... }` — то же, что `.when(...) { ... }`.
                Tok::Ident(w)
                    if w == "when"
                        && matches!(self.toks.get(self.at + 1), Some((Tok::LParen, _))) =>
                {
                    let pos = self.next().1;
                    let args = self.args()?;
                    self.expect(Tok::LBrace, "«{» после when(...)")?;
                    let inner = self.modifiers()?;
                    self.expect(Tok::RBrace, "«}» после модификаторов when")?;
                    modifiers.push(Modifier {
                        name: "when".into(),
                        args,
                        inner: Some(inner),
                        pos,
                    });
                }
                Tok::Ident(_) => nested.push(self.style_rule()?),
                Tok::Eof => {
                    return Err(
                        self.error(format!("не хватает «}}»: стиль «{selector}» не закрыт"))
                    );
                }
                other => {
                    return Err(self.error(format!(
                        "в стиле пишутся модификаторы (.background(#262B36)) и вложенные стили (Button {{ ... }}), а здесь {}",
                        other.describe()
                    )));
                }
            }
        }
    }

    /// `{ 0% { модификаторы } 50% { ... } 100% { ... } }` (слово и имя уже прочитаны).
    fn keyframes(&mut self, name: &str) -> Result<Vec<Keyframe>, UiError> {
        self.expect(Tok::LBrace, &format!("«{{» после «animation {name}»"))?;
        let mut keys: Vec<Keyframe> = Vec::new();
        loop {
            match self.peek().clone() {
                Tok::RBrace => {
                    let pos = self.next().1;
                    if keys.is_empty() {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!(
                                "в анимации «{name}» нет кадров: 0% {{ .opacity(0) }} 100% {{ .opacity(1) }}"
                            ),
                        });
                    }
                    return Ok(keys);
                }
                Tok::Percent(p) => {
                    let pos = self.next().1;
                    if !(0.0..=100.0).contains(&p) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("кадр {p}%: доля от 0% до 100%"),
                        });
                    }
                    let at = p / 100.0;
                    if keys.last().is_some_and(|k| k.at >= at) {
                        return Err(UiError::Syntax {
                            pos,
                            message: format!("кадр {p}%: кадры пишутся по порядку, от 0% к 100%"),
                        });
                    }
                    self.expect(Tok::LBrace, &format!("«{{» после {p}%"))?;
                    let modifiers = self.modifiers()?;
                    self.expect(Tok::RBrace, &format!("«}}» после модификаторов кадра {p}%"))?;
                    keys.push(Keyframe { at, modifiers, pos });
                }
                Tok::Eof => {
                    return Err(
                        self.error(format!("не хватает «}}»: анимация «{name}» не закрыта"))
                    );
                }
                other => {
                    return Err(self.error(format!(
                        "в анимации пишутся кадры: 50% {{ .glow(#F5A54A, 24) }}, а здесь {}",
                        other.describe()
                    )));
                }
            }
        }
    }

    /// `{ блоки }`
    /// `Имя(параметры) { один блок }` после `piece`.
    fn piece(&mut self, pos: Pos) -> Result<PieceDecl, UiError> {
        let (name, name_pos) = self.ident("имя элемента после «piece»")?;
        if !name.chars().next().is_some_and(char::is_uppercase) {
            return Err(UiError::Syntax {
                pos: name_pos,
                message: format!(
                    "имя элемента — с большой буквы, как у блоков: piece {}…",
                    name.chars()
                        .next()
                        .map(|c| c.to_uppercase().collect::<String>() + &name[c.len_utf8()..])
                        .unwrap_or_default()
                ),
            });
        }
        let args = if *self.peek() == Tok::LParen {
            self.args()?
        } else {
            Vec::new()
        };
        let mut params: Vec<Param> = Vec::new();
        for a in args {
            let (pname, bind, default) = match (&a.name, a.value) {
                (None, Value::Name(n)) if !n.contains('.') => (n, false, None),
                (None, Value::Bind(n)) if !n.contains('.') => (n, true, None),
                (Some(n), v) => (n.clone(), false, Some(v)),
                _ => {
                    return Err(UiError::Syntax {
                        pos: a.pos,
                        message: format!(
                            "параметры элемента — имена: piece {name}(label, $value, size: 24); \
                             $ — связь в обе стороны, «имя: значение» — значение по умолчанию"
                        ),
                    });
                }
            };
            if params.iter().any(|p| p.name == pname) {
                return Err(UiError::Syntax {
                    pos: a.pos,
                    message: format!("параметр «{pname}» уже есть"),
                });
            }
            params.push(Param {
                name: pname,
                bind,
                default,
                pos: a.pos,
            });
        }
        let mut body = self.children()?;
        if *self.peek() == Tok::Dot {
            return Err(self.error(format!(
                "модификаторы элемента пишутся у его блока внутри: piece {name} {{ Row {{ … }}.padding(8) }}"
            )));
        }
        if body.len() != 1 {
            return Err(UiError::Syntax {
                pos,
                message: format!(
                    "в элементе {name} ровно один блок, а здесь {}: оберните их, например, в Column {{ … }}",
                    body.len()
                ),
            });
        }
        Ok(PieceDecl {
            name,
            params,
            body: body.remove(0),
            pos,
        })
    }

    fn children(&mut self) -> Result<Vec<Node>, UiError> {
        self.expect(Tok::LBrace, "«{»")?;
        let mut nodes = Vec::new();
        loop {
            match self.peek() {
                Tok::RBrace => {
                    self.next();
                    return Ok(nodes);
                }
                Tok::Eof => {
                    return Err(self.error("не хватает «}»: блок не закрыт".into()));
                }
                Tok::Dot => {
                    return Err(self.error(
                        "модификатор «.» без блока: он пишется сразу после блока, например Text(\"…\").font(24)".into(),
                    ));
                }
                _ => nodes.push(self.node()?),
            }
        }
    }

    fn node(&mut self) -> Result<Node, UiError> {
        let (kind, pos) = self.ident("имя блока, например Column, Row, Text")?;
        if kind == "for" || kind == "if" {
            return self.repeat(kind, pos);
        }
        if kind == "else" {
            return self.otherwise(pos);
        }
        let args = if *self.peek() == Tok::LParen {
            self.args()?
        } else {
            Vec::new()
        };
        let children = if *self.peek() == Tok::LBrace {
            Some(self.children()?)
        } else {
            None
        };
        let modifiers = self.modifiers()?;
        Ok(Node {
            kind,
            args,
            children,
            modifiers,
            pos,
        })
    }

    /// Повтор и условие (И.8а): `for item in game.inventory.items { … }` и
    /// `if game.hero.hp < 20 { … }`. Получается блок с именем `for` (значения — имя и
    /// путь) или `if` (значение — условие); его раскрывает [`crate::repeat`].
    fn repeat(&mut self, kind: String, pos: Pos) -> Result<Node, UiError> {
        let args = if kind == "for" {
            let (name, at) =
                self.ident("имя для каждого элемента: for item in game.inventory.items")?;
            if name.contains('.') {
                return Err(UiError::Syntax {
                    pos: at,
                    message: format!(
                        "for: имя элемента без точек, for item in …, а здесь «{name}»"
                    ),
                });
            }
            match self.ident("слово in: for item in game.inventory.items")? {
                (w, _) if w == "in" => {}
                (w, at) => {
                    return Err(UiError::Syntax {
                        pos: at,
                        message: format!("for {name} in путь: ждал in, а здесь «{w}»"),
                    });
                }
            }
            let list_at = self.pos();
            let list = self.sum()?;
            vec![
                Arg {
                    name: None,
                    value: Value::Name(name),
                    pos: at,
                },
                Arg {
                    name: None,
                    value: list,
                    pos: list_at,
                },
            ]
        } else {
            let at = self.pos();
            vec![Arg {
                name: None,
                value: self.value()?,
                pos: at,
            }]
        };
        if *self.peek() != Tok::LBrace {
            return Err(self.error(format!(
                "после {kind} — блоки в {{ }}: {kind} … {{ Text(\"…\") }}"
            )));
        }
        let children = Some(self.children()?);
        if *self.peek() == Tok::Dot {
            return Err(self.error(format!(
                "у {kind} нет модификаторов: они пишутся у блоков внутри"
            )));
        }
        Ok(Node {
            kind,
            args,
            children,
            modifiers: Vec::new(),
            pos,
        })
    }

    /// `else { … }` сразу после `if … { … }` (И.9б): блоки, которые есть, пока условие
    /// не выполнено. Получается блок с именем `else`; что перед ним `if`, проверяет
    /// [`crate::repeat`].
    fn otherwise(&mut self, pos: Pos) -> Result<Node, UiError> {
        if *self.peek() != Tok::LBrace {
            return Err(self.error(
                "после else — блоки в { }: if … { Text(\"да\") } else { Text(\"нет\") }".into(),
            ));
        }
        let children = Some(self.children()?);
        if *self.peek() == Tok::Dot {
            return Err(self.error("у else нет модификаторов: они пишутся у блоков внутри".into()));
        }
        Ok(Node {
            kind: "else".into(),
            args: Vec::new(),
            children,
            modifiers: Vec::new(),
            pos,
        })
    }

    fn modifiers(&mut self) -> Result<Vec<Modifier>, UiError> {
        let mut mods = Vec::new();
        while *self.peek() == Tok::Dot {
            let pos = self.next().1;
            let (name, _) = self.ident("имя модификатора после точки")?;
            let args = if *self.peek() == Tok::LParen {
                self.args()?
            } else {
                Vec::new()
            };
            let inner = if *self.peek() == Tok::LBrace {
                self.next();
                let inner = self.modifiers()?;
                // `Button("Да").id(yes) { open(S) }`: действия попали в скобки модификатора.
                if inner.is_empty() && matches!(self.peek(), Tok::Ident(_)) {
                    return Err(self.error(format!(
                        "в фигурных скобках после .{name} — модификаторы состояния (.hover {{ .background(…) }}); действия кнопки пишутся сразу после её скобок, до модификаторов: Button(\"Да\") {{ open(S) }}.{name}(…)"
                    )));
                }
                self.expect(Tok::RBrace, "«}» после модификаторов состояния")?;
                Some(inner)
            } else {
                None
            };
            mods.push(Modifier {
                name,
                args,
                inner,
                pos,
            });
        }
        Ok(mods)
    }

    /// `(значение, имя: значение, ...)`
    fn args(&mut self) -> Result<Vec<Arg>, UiError> {
        self.expect(Tok::LParen, "«(»")?;
        let mut args = Vec::new();
        if *self.peek() == Tok::RParen {
            self.next();
            return Ok(args);
        }
        loop {
            let pos = self.pos();
            let name = match (
                self.peek().clone(),
                self.toks.get(self.at + 1).map(|t| &t.0),
            ) {
                (Tok::Ident(n), Some(Tok::Colon)) => {
                    self.next();
                    self.next();
                    Some(n)
                }
                _ => None,
            };
            let value = self.value()?;
            args.push(Arg { name, value, pos });
            match self.next() {
                (Tok::Comma, _) => {}
                (Tok::RParen, _) => return Ok(args),
                (t, pos) => {
                    return Err(UiError::Syntax {
                        pos,
                        message: format!(
                            "между значениями ставится запятая, а в конце «)», а здесь {}",
                            t.describe()
                        ),
                    });
                }
            }
        }
    }

    /// Значение с формулой и, для `.when`, сравнением: `width < 1280`.
    fn value(&mut self) -> Result<Value, UiError> {
        let mut left = self.sum()?;
        if let Tok::Cmp(op) = *self.peek() {
            self.next();
            let right = self.sum()?;
            left = Value::Op(Box::new(left), op, Box::new(right));
        }
        if *self.peek() == Tok::Question {
            self.next();
            let yes = self.value()?;
            self.expect(Tok::Colon, "«:» между вариантами выбора, a ? b : c")?;
            let no = self.value()?;
            return Ok(Value::If(Box::new(left), Box::new(yes), Box::new(no)));
        }
        Ok(left)
    }

    /// Формула: `+` и `-` слабее `*` и `/`, как в школе.
    fn sum(&mut self) -> Result<Value, UiError> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => '+',
                Tok::Minus => '-',
                _ => return Ok(left),
            };
            self.next();
            let right = self.term()?;
            left = Value::Op(Box::new(left), op, Box::new(right));
        }
    }

    fn term(&mut self) -> Result<Value, UiError> {
        let mut left = self.atom()?;
        loop {
            let op = match self.peek() {
                Tok::Star => '*',
                Tok::Slash => '/',
                _ => return Ok(left),
            };
            self.next();
            let right = self.atom()?;
            left = Value::Op(Box::new(left), op, Box::new(right));
        }
    }

    fn atom(&mut self) -> Result<Value, UiError> {
        match self.next() {
            (Tok::Number(n), _) => Ok(Value::Number(n)),
            (Tok::Percent(n), _) => Ok(Value::Percent(n)),
            (Tok::Text(s), _) => Ok(Value::Text(s)),
            (Tok::Interp(parts), _) => Ok(Value::Call("text".into(), parts)),
            (Tok::Color(c), _) => Ok(Value::Color(c)),
            (Tok::Ident(first), _) => {
                let mut path = first;
                while *self.peek() == Tok::Dot {
                    self.next();
                    let (part, _) = self.ident("имя после точки")?;
                    path.push('.');
                    path.push_str(&part);
                }
                if *self.peek() == Tok::LParen {
                    let args = self.args()?;
                    Ok(Value::Call(path, args))
                } else {
                    Ok(Value::Name(path))
                }
            }
            (Tok::Dollar, _) => {
                let (first, _) = self.ident("путь после $, например $settings.audio.volume")?;
                let mut path = first;
                while *self.peek() == Tok::Dot {
                    self.next();
                    let (part, _) = self.ident("имя после точки")?;
                    path.push('.');
                    path.push_str(&part);
                }
                Ok(Value::Bind(path))
            }
            (Tok::LParen, _) => {
                let v = self.value()?;
                self.expect(Tok::RParen, "«)» после формулы")?;
                Ok(v)
            }
            (t, pos) => Err(UiError::Syntax {
                pos,
                message: format!("ждал значение, а здесь {}", t.describe()),
            }),
        }
    }
}

/// Разбирает текст файла `.rui`.
pub fn parse(src: &str) -> Result<Document, UiError> {
    parse_file(src, 0)
}

/// Разбирает текст файла `.rui`; `file` попадает в места ошибок ([`Pos::file`]).
pub fn parse_file(src: &str, file: u16) -> Result<Document, UiError> {
    let mut toks = lex(src, file)?;
    let old_words = renew(&mut toks);
    let mut doc = Parser { toks, at: 0 }.document()?;
    doc.old_words = old_words;
    Ok(doc)
}

/// Старые слова языка (Ст.6) переводятся в новые прямо в потоке знаков, до разбора:
/// дальше весь движок и редактор знают только новые слова. Что переведено — в ответе,
/// с местом в файле.
///
/// - `layer Имя { }` верхнего уровня → `overlay Имя { }`;
/// - `.layer(menu)` → `.tier(menu)`;
/// - `.font(30)` → `.text_size(30)`, `.font(30, "Pixel")` → `.text_size(30).font("Pixel")`;
///   `.font("Pixel")` остаётся — это и есть новое значение слова.
///
/// Модификатор узнаётся по точке после `)` или `}` или после `{` (стиль, состояние):
/// путь `game.font` или вызов `game.layer()` в действии стоят после имени.
fn renew(toks: &mut Vec<(Tok, Pos)>) -> Vec<crate::lexicon::OldWord> {
    use crate::lexicon::{Change, OldWord};
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < toks.len() {
        let prev = i.checked_sub(1).map(|p| &toks[p].0);
        match &toks[i].0 {
            Tok::LBrace => depth += 1,
            Tok::RBrace => depth -= 1,
            Tok::Ident(w)
                if w == "layer"
                    && depth == 0
                    && !matches!(prev, Some(Tok::Dot))
                    && matches!(toks.get(i + 1), Some((Tok::Ident(_), _))) =>
            {
                let pos = toks[i].1;
                toks[i].0 = Tok::Ident("overlay".into());
                out.push(OldWord {
                    from: pos,
                    to: Pos {
                        column: pos.column + 4,
                        ..pos
                    },
                    change: Change::Overlay,
                });
            }
            Tok::Dot if matches!(prev, Some(Tok::RParen | Tok::RBrace | Tok::LBrace)) => {
                let word = match toks.get(i + 1) {
                    Some((Tok::Ident(w), _)) if w == "layer" || w == "font" => w.clone(),
                    _ => {
                        i += 1;
                        continue;
                    }
                };
                if toks.get(i + 2).map(|t| &t.0) != Some(&Tok::LParen) {
                    i += 1;
                    continue;
                }
                // Закрывающая скобка и значения через запятую на верхнем уровне скобок.
                let mut level = 0;
                let mut close = None;
                let mut parts: Vec<Vec<(Tok, Pos)>> = vec![Vec::new()];
                for (j, t) in toks.iter().enumerate().skip(i + 2) {
                    match t.0 {
                        Tok::LParen => {
                            level += 1;
                            if level == 1 {
                                continue;
                            }
                        }
                        Tok::RParen => {
                            level -= 1;
                            if level == 0 {
                                close = Some(j);
                                break;
                            }
                        }
                        Tok::Comma if level == 1 => {
                            parts.push(Vec::new());
                            continue;
                        }
                        Tok::Eof => break,
                        _ => {}
                    }
                    parts.last_mut().expect("есть").push(t.clone());
                }
                let Some(close) = close else {
                    i += 1;
                    continue;
                };
                let from = toks[i].1;
                let to = toks[close].1;
                if word == "layer" {
                    toks[i + 1].0 = Tok::Ident("tier".into());
                    out.push(OldWord {
                        from,
                        to,
                        change: Change::Tier,
                    });
                    i += 2;
                    continue;
                }
                let is_family = |p: &Vec<(Tok, Pos)>| matches!(&p[..], [(Tok::Text(_), _)]);
                let (family, size): (Vec<_>, Vec<_>) = parts
                    .into_iter()
                    .filter(|p| !p.is_empty())
                    .partition(is_family);
                if size.is_empty() {
                    i += 1;
                    continue;
                }
                let dot = toks[i].1;
                let mut fresh = vec![
                    (Tok::Dot, dot),
                    (Tok::Ident("text_size".into()), toks[i + 1].1),
                    (Tok::LParen, toks[i + 2].1),
                ];
                for (k, p) in size.into_iter().enumerate() {
                    if k > 0 {
                        fresh.push((Tok::Comma, p[0].1));
                    }
                    fresh.extend(p);
                }
                fresh.push((Tok::RParen, to));
                if !family.is_empty() {
                    fresh.push((Tok::Dot, to));
                    fresh.push((Tok::Ident("font".into()), to));
                    fresh.push((Tok::LParen, to));
                    for (k, p) in family.into_iter().enumerate() {
                        if k > 0 {
                            fresh.push((Tok::Comma, p[0].1));
                        }
                        fresh.extend(p);
                    }
                    fresh.push((Tok::RParen, to));
                }
                let n = fresh.len();
                toks.splice(i..=close, fresh);
                out.push(OldWord {
                    from,
                    to,
                    change: Change::TextSize,
                });
                i += n;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swiftui_like_screen_parses() {
        let doc = parse(
            r##"
            // главное меню
            screen MainMenu {
                Column(spacing: 16, align: center) {
                    Text("Играть").font(32).color(#F5A54A)
                    Rect()
                        .size(200, 50%)
                        .hover { .background(#FFFFFF80) }
                }
                .align(center)
            }
            layer Hud { }
            "##,
        )
        .unwrap();
        assert_eq!(doc.screens.len(), 2);
        let menu = &doc.screens[0];
        assert_eq!(menu.kind, ScreenKind::Screen);
        assert_eq!(menu.name, "MainMenu");
        let column = &menu.children[0];
        assert_eq!(column.kind, "Column");
        assert_eq!(column.args[0].name.as_deref(), Some("spacing"));
        assert_eq!(column.args[0].value, Value::Number(16.0));
        assert_eq!(column.args[1].value, Value::Name("center".into()));
        assert_eq!(column.modifiers[0].name, "align");
        assert_eq!(column.pos.line, 4);
        let kids = column.children.as_ref().unwrap();
        assert_eq!(kids[0].args[0].value, Value::Text("Играть".into()));
        assert_eq!(
            kids[0].modifiers[1].args[0].value,
            Value::Color([0xF5, 0xA5, 0x4A, 255])
        );
        let rect = &kids[1];
        assert_eq!(rect.modifiers[0].args[1].value, Value::Percent(50.0));
        let hover = rect.modifiers[1].inner.as_ref().unwrap();
        assert_eq!(hover[0].args[0].value, Value::Color([255, 255, 255, 0x80]));
        assert_eq!(doc.screens[1].kind, ScreenKind::Overlay);
        assert!(
            doc.old_words
                .iter()
                .any(|w| w.change == crate::lexicon::Change::Overlay),
            "layer Hud — старое слово"
        );
    }

    #[test]
    fn paths_and_calls_are_values() {
        let doc = parse(r#"screen A { Text(tr("menu.title")).color(theme.accent).opacity(-0.5) }"#)
            .unwrap();
        let text = &doc.screens[0].children[0];
        assert_eq!(
            text.args[0].value,
            Value::Call(
                "tr".into(),
                vec![Arg {
                    name: None,
                    value: Value::Text("menu.title".into()),
                    pos: Pos {
                        line: 1,
                        column: 20,
                        file: 0,
                    }
                }]
            )
        );
        assert_eq!(
            text.modifiers[0].args[0].value,
            Value::Name("theme.accent".into())
        );
        assert_eq!(text.modifiers[1].args[0].value, Value::Number(-0.5));
    }

    #[test]
    fn errors_name_the_line_in_russian() {
        let e = parse("screen A {\n  Text(\"x\"\n}")
            .unwrap_err()
            .to_string();
        assert!(e.contains("строка 3"), "{e}");
        assert!(e.contains("запятая"), "{e}");
        let e = parse("screen A {\n  Text(\"x\").font(24)\n")
            .unwrap_err()
            .to_string();
        assert!(e.contains("не хватает «}»"), "{e}");
        let e = parse("screen A { Rect().background(#12345) }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("#RRGGBB"), "{e}");
        let e = parse("Column { }").unwrap_err().to_string();
        assert!(e.contains("screen Имя"), "{e}");
        let e = parse("screen A { Text(\"нет конца) }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("не закрыта"), "{e}");
    }
}
