//! Точечная правка файла `.rui` (шаг И.5б): редактор меняет одно свойство блока, а
//! остальной текст — комментарии, отступы, порядок — остаётся, как его написал человек.
//!
//! Блок находится по месту его имени в файле ([`crate::Pos`] элемента: строка и столбец).
//! От него разбирается только сам блок: `Имя(…) { … }` и цепочка модификаторов после
//! него, `.padding(12)` или `.hover { … }`, на той же строке или на следующих.
//!
//! - [`set_modifier`] меняет значения своего модификатора блока или дописывает новый —
//!   перед модификаторами со скобками `{ }` (состояния, `.when`), чтобы они по-прежнему
//!   перебивали его;
//! - [`remove_modifier`] убирает свой модификатор: снова видно значение из стиля;
//! - [`set_text`] меняет строку в кавычках у `Text("…")` и `Button("…")`.
//!
//! Строение экрана (И.11б): [`insert_block`] ставит новый блок перед блоком, после него
//! или внутрь (последним), [`remove_block`] убирает блок со всеми его строками,
//! [`move_block`] переносит, [`duplicate_block`] ставит копию следом. Отступы
//! подстраиваются под новое место, комментарий в конце строки блока едет с ним.

use std::ops::Range;

/// Модификатор блока в тексте.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSource {
    pub name: String,
    /// Весь модификатор: от точки до конца скобок.
    pub span: Range<usize>,
    /// Что внутри круглых скобок; `None` — скобок нет (`.hover { … }`).
    pub args: Option<Range<usize>>,
    /// Есть фигурные скобки: состояние или `.when`.
    pub inner: bool,
    /// Номер строки начала (с нуля).
    pub line: usize,
}

/// Блок в тексте файла.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockSource {
    /// Имя блока: `Text`, `Button`.
    pub kind: String,
    /// Что внутри круглых скобок после имени; `None` — скобок нет.
    pub args: Option<Range<usize>>,
    /// Конец имени, скобок и фигурных скобок блока (без модификаторов).
    pub head_end: usize,
    /// Что внутри фигурных скобок блока (дети или действия кнопки); `None` — скобок нет.
    pub body: Option<Range<usize>>,
    pub head_line: usize,
    pub mods: Vec<ModSource>,
    /// Отступ строки, на которой начинается блок.
    pub indent: String,
}

/// Блок, имя которого стоит на строке `line` и в столбце `column` (с единицы, в буквах,
/// как в [`crate::Pos`]).
pub fn block_at(src: &str, line: u32, column: u32) -> Option<BlockSource> {
    let start = offset(src, line, column)?;
    let s = Scan { src };
    let name_end = s.ident(start)?;
    let kind = src[start..name_end].to_owned();
    let mut at = name_end;
    // `screen Main { … }`: после слова — имя экрана, потом дети.
    if kind == "screen" || kind == "overlay" || kind == "layer" {
        let p = s.skip_space(at);
        at = s.ident(p)?;
    }
    let mut args = None;
    let p = s.skip_space(at);
    if s.at(p) == Some('(') {
        let close = s.matching(p, '(', ')')?;
        args = Some(p + 1..close);
        at = close + 1;
    }
    let p = s.skip_space(at);
    let mut body = None;
    if s.at(p) == Some('{') {
        let close = s.matching(p, '{', '}')?;
        body = Some(p + 1..close);
        at = close + 1;
    }
    let head_end = at;
    let mut mods = Vec::new();
    loop {
        let p = s.skip_space(at);
        if s.at(p) != Some('.') {
            break;
        }
        let Some(name_end) = s.ident(p + 1) else {
            break;
        };
        let name = src[p + 1..name_end].to_owned();
        let mut end = name_end;
        let mut margs = None;
        let q = s.skip_space(end);
        if s.at(q) == Some('(') {
            let close = s.matching(q, '(', ')')?;
            margs = Some(q + 1..close);
            end = close + 1;
        }
        let q = s.skip_space(end);
        let mut inner = false;
        if s.at(q) == Some('{') {
            end = s.matching(q, '{', '}')? + 1;
            inner = true;
        }
        mods.push(ModSource {
            name,
            span: p..end,
            args: margs,
            inner,
            line: line_of(src, p),
        });
        at = end;
    }
    let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line_start..start]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    Some(BlockSource {
        kind,
        args,
        head_end,
        body,
        head_line: line_of(src, start),
        mods,
        indent,
    })
}

/// Ставит блоку свой модификатор `.name(args)`: меняет значения последнего такого (без
/// фигурных скобок) или дописывает новый. Возвращает новый текст файла.
pub fn set_modifier(
    src: &str,
    line: u32,
    column: u32,
    name: &str,
    args: &str,
) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    if let Some(m) = b.mods.iter().rev().find(|m| m.name == name && !m.inner) {
        let mut out = src.to_owned();
        match &m.args {
            Some(r) => out.replace_range(r.clone(), args),
            None => out.insert_str(m.span.end, &format!("({args})")),
        }
        return Ok(out);
    }
    let text = format!(".{name}({args})");
    let multiline = b.mods.iter().any(|m| m.line != b.head_line);
    let mut out = src.to_owned();
    match b.mods.iter().find(|m| m.inner) {
        // Перед первым `.hover { … }` или `.when(…) { … }`: они перебивают своё значение.
        Some(first) if multiline && first.line != b.head_line => {
            let line_start = src[..first.span.start].rfind('\n').map_or(0, |i| i + 1);
            let pad: String = src[line_start..first.span.start]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            out.insert_str(line_start, &format!("{pad}{text}\n"));
        }
        Some(first) => out.insert_str(first.span.start, &text),
        None => {
            let end = b.mods.last().map_or(b.head_end, |m| m.span.end);
            if multiline {
                let last = b.mods.last().map_or(b.head_end, |m| m.span.start);
                let line_start = src[..last].rfind('\n').map_or(0, |i| i + 1);
                let pad: String = src[line_start..last]
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .collect();
                out.insert_str(end, &format!("\n{pad}{text}"));
            } else {
                out.insert_str(end, &text);
            }
        }
    }
    Ok(out)
}

/// Убирает свои модификаторы `.name(…)` блока (без фигурных скобок). Если модификатор
/// стоял на своей строке, строка уходит целиком.
pub fn remove_modifier(src: &str, line: u32, column: u32, name: &str) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let mut out = src.to_owned();
    for m in b.mods.iter().rev().filter(|m| m.name == name && !m.inner) {
        let line_start = src[..m.span.start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = src[m.span.end..]
            .find('\n')
            .map_or(src.len(), |i| m.span.end + i);
        let alone = src[line_start..m.span.start].trim().is_empty()
            && src[m.span.end..line_end].trim().is_empty();
        if alone && line_start > 0 {
            out.replace_range(line_start - 1..line_end, "");
        } else {
            out.replace_range(m.span.clone(), "");
        }
    }
    Ok(out)
}

/// Состояние блока `.hover { … }` (без своих скобок) и что у него внутри.
struct StateSource {
    /// Весь модификатор состояния.
    span: Range<usize>,
    /// Между фигурными скобками.
    inner: Range<usize>,
    mods: Vec<ModSource>,
}

/// Модификаторы подряд от `at` до `limit`: `.a(1) .b { … }`.
fn chain(src: &str, mut at: usize, limit: usize) -> Vec<ModSource> {
    let s = Scan { src: &src[..limit] };
    let mut out = Vec::new();
    loop {
        let p = s.skip_space(at);
        if s.at(p) != Some('.') {
            break;
        }
        let Some(name_end) = s.ident(p + 1) else {
            break;
        };
        let mut end = name_end;
        let mut args = None;
        let q = s.skip_space(end);
        if s.at(q) == Some('(') {
            let Some(close) = s.matching(q, '(', ')') else {
                break;
            };
            args = Some(q + 1..close);
            end = close + 1;
        }
        let q = s.skip_space(end);
        let mut inner = false;
        if s.at(q) == Some('{') {
            let Some(close) = s.matching(q, '{', '}') else {
                break;
            };
            end = close + 1;
            inner = true;
        }
        out.push(ModSource {
            name: src[p + 1..name_end].to_owned(),
            span: p..end,
            args,
            inner,
            line: line_of(src, p),
        });
        at = end;
    }
    out
}

/// Последнее состояние `state` блока: `hover` — `.hover { … }` без своих скобок,
/// `when(narrow)` или `nth(3)` — с теми же значениями в скобках (СВ.4).
fn state_of(src: &str, b: &BlockSource, state: &str) -> Option<StateSource> {
    let (name, want) = split_state(state);
    let m = b.mods.iter().rev().find(|m| {
        m.name == name
            && m.inner
            && match (&m.args, want) {
                (None, None) => true,
                (Some(r), Some(w)) => same_args(&src[r.clone()], w),
                _ => false,
            }
    })?;
    let open = m.span.start + src[m.span.clone()].find('{')?;
    let inner = open + 1..m.span.end - 1;
    Some(StateSource {
        span: m.span.clone(),
        mods: chain(src, inner.start, inner.end),
        inner,
    })
}

/// `when(narrow)` → (`when`, `Some("narrow")`), `hover` → (`hover`, `None`).
fn split_state(state: &str) -> (&str, Option<&str>) {
    match state.split_once('(') {
        Some((n, rest)) => (n.trim(), Some(rest.strip_suffix(')').unwrap_or(rest))),
        None => (state.trim(), None),
    }
}

/// Значения в скобках одинаковы без учёта пробелов.
fn same_args(a: &str, b: &str) -> bool {
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    squash(a) == squash(b)
}

/// Условия блока со своими скобками (СВ.4): `.when(narrow) { … }`, `.nth(3) { … }` —
/// строками `when(narrow)`, `nth(3)`, по порядку.
pub fn conditions(src: &str, line: u32, column: u32) -> Vec<String> {
    let Some(b) = block_at(src, line, column) else {
        return Vec::new();
    };
    b.mods
        .iter()
        .filter(|m| m.inner)
        .filter_map(|m| Some(format!("{}({})", m.name, src[m.args.clone()?].trim())))
        .collect()
}

/// Убирает состояние или условие `state` блока целиком, со всем, что внутри.
pub fn remove_state(src: &str, line: u32, column: u32, state: &str) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let Some(st) = state_of(src, &b, state) else {
        return Ok(src.to_owned());
    };
    let mut out = src.to_owned();
    let ls = line_start(src, st.span.start);
    let le = line_end(src, st.span.end);
    let alone = src[ls..st.span.start].trim().is_empty() && src[st.span.end..le].trim().is_empty();
    if alone && ls > 0 {
        out.replace_range(ls - 1..le, "");
    } else {
        out.replace_range(st.span, "");
    }
    Ok(out)
}

/// Меняет условие в скобках: `when(narrow)` → `when(wide)`, внутри всё остаётся.
pub fn rename_state(
    src: &str,
    line: u32,
    column: u32,
    state: &str,
    new: &str,
) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let st = state_of(src, &b, state).ok_or("такого условия у блока нет")?;
    let (_, args) = split_state(new);
    let args = args.ok_or("условие пишется в скобках: when(narrow)")?;
    let m = b
        .mods
        .iter()
        .find(|m| m.span == st.span)
        .and_then(|m| m.args.clone())
        .ok_or("у условия нет скобок")?;
    let mut out = src.to_owned();
    out.replace_range(m, args);
    Ok(out)
}

/// Свои модификаторы блока в состоянии `state` (`.hover { .color(#FFFFFF) }`): имя и текст в
/// скобках, по порядку. Пусто — состояния у блока нет.
pub fn state_modifiers(src: &str, line: u32, column: u32, state: &str) -> Vec<(String, String)> {
    block_at(src, line, column)
        .and_then(|b| state_of(src, &b, state))
        .map(|st| {
            st.mods
                .iter()
                .filter(|m| !m.inner)
                .map(|m| {
                    let args = m.args.clone().map_or(String::new(), |r| src[r].to_owned());
                    (m.name.clone(), args)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Ставит модификатор `.name(args)` в состояние `state` блока (СП.3): меняет значения
/// прежнего, дописывает новый внутрь фигурных скобок, а нет состояния — дописывает
/// `.state { .name(args) }` после модификаторов блока.
pub fn set_state_modifier(
    src: &str,
    line: u32,
    column: u32,
    state: &str,
    name: &str,
    args: &str,
) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let text = format!(".{name}({args})");
    let mut out = src.to_owned();
    let Some(st) = state_of(src, &b, state) else {
        out.insert_str(end_of(&b), &format!(".{state} {{ {text} }}"));
        return Ok(out);
    };
    if let Some(m) = st.mods.iter().rev().find(|m| m.name == name && !m.inner) {
        match &m.args {
            Some(r) => out.replace_range(r.clone(), args),
            None => out.insert_str(m.span.end, &format!("({args})")),
        }
    } else if let Some(last) = st.mods.last() {
        out.insert_str(last.span.end, &format!(" {text}"));
    } else {
        out.replace_range(st.inner, &format!(" {text} "));
    }
    Ok(out)
}

/// Убирает `.name(…)` из состояния `state` блока; опустевшее состояние уходит целиком.
pub fn remove_state_modifier(
    src: &str,
    line: u32,
    column: u32,
    state: &str,
    name: &str,
) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let Some(st) = state_of(src, &b, state) else {
        return Ok(src.to_owned());
    };
    let left: Vec<&ModSource> = st
        .mods
        .iter()
        .filter(|m| m.inner || m.name != name)
        .collect();
    let mut out = src.to_owned();
    if left.is_empty() && src[st.inner.clone()].trim_start().starts_with('.') {
        // Внутри были только эти модификаторы (без комментариев): состояние не нужно.
        let ls = line_start(src, st.span.start);
        let le = line_end(src, st.span.end);
        let alone =
            src[ls..st.span.start].trim().is_empty() && src[st.span.end..le].trim().is_empty();
        if alone && ls > 0 {
            out.replace_range(ls - 1..le, "");
        } else {
            out.replace_range(st.span, "");
        }
        return Ok(out);
    }
    for m in st.mods.iter().rev().filter(|m| m.name == name && !m.inner) {
        // Вместе с пробелом перед ним, чтобы не копились пустые места.
        let mut start = m.span.start;
        while start > st.inner.start && src[..start].ends_with(' ') {
            start -= 1;
        }
        out.replace_range(start..m.span.end, "");
    }
    Ok(out)
}

/// Меняет первую строку в кавычках в скобках блока: `Text("Привет")`. Ключ языка
/// (`tr("menu.play")`) и вставки данных так не меняются — их правят в файле.
pub fn set_text(src: &str, line: u32, column: u32, text: &str) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let args = b
        .args
        .ok_or_else(|| format!("у {} нет текста в скобках", b.kind))?;
    let inner = src[args.clone()].trim_start();
    let start = args.start + (src[args.clone()].len() - inner.len());
    if !inner.starts_with('"') {
        return Err(
            "текст задан не строкой в кавычках (ключ языка или данные игры): его правят в файле"
                .into(),
        );
    }
    let s = Scan { src };
    let end = s.string_end(start).ok_or("строка не закрыта")?;
    if src[start..end].contains("\\(") {
        return Err("в строке есть вставки данных \\( ): её правят в файле".into());
    }
    let mut out = src.to_owned();
    out.replace_range(start..end, &quote(text));
    Ok(out)
}

/// Именованное значение в скобках блока (раунд 9: значок кнопки `icon: "play"`):
/// `Some` — поставить или заменить, `None` — убрать. Остальное в скобках не трогается.
pub fn set_named_arg(
    src: &str,
    line: u32,
    column: u32,
    name: &str,
    value: Option<&str>,
) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let mut out = src.to_owned();
    let Some(args) = b.args else {
        if let Some(v) = value {
            let at = offset(src, line, column).ok_or_else(not_found)? + b.kind.len();
            out.insert_str(at, &format!("({name}: {v})"));
        }
        return Ok(out);
    };
    let parts = arg_parts(src, args.clone())?;
    let named = |r: &Range<usize>| {
        let t = src[r.clone()].trim_start();
        t.strip_prefix(name)
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
    };
    let mut items: Vec<String> = parts
        .iter()
        .map(|r| src[r.clone()].trim().to_owned())
        .collect();
    match (parts.iter().position(named), value) {
        (Some(i), Some(v)) => items[i] = format!("{name}: {v}"),
        (Some(i), None) => {
            items.remove(i);
        }
        (None, Some(v)) => items.push(format!("{name}: {v}")),
        (None, None) => return Ok(out),
    }
    out.replace_range(args, &items.join(", "));
    Ok(out)
}

/// Значения в скобках блока по запятым верхнего уровня (строки и вложенные скобки —
/// целиком): места в тексте.
fn arg_parts(src: &str, args: Range<usize>) -> Result<Vec<Range<usize>>, String> {
    let s = Scan { src };
    let mut parts: Vec<Range<usize>> = Vec::new();
    let (mut from, mut k, mut depth) = (args.start, args.start, 0i32);
    while k < args.end {
        match s.at(k) {
            Some('"') => {
                k = s.string_end(k).ok_or("строка не закрыта")?;
                continue;
            }
            Some('(' | '[' | '{') => depth += 1,
            Some(')' | ']' | '}') => depth -= 1,
            Some(',') if depth == 0 => {
                parts.push(from..k);
                from = k + 1;
            }
            _ => {}
        }
        k += src[k..].chars().next().map_or(1, char::len_utf8);
    }
    if !src[from..args.end].trim().is_empty() {
        parts.push(from..args.end);
    }
    Ok(parts)
}

/// Значения в скобках блока: имя (у `from: 0`) или `None` (у первого `$settings.x`) и
/// текст значения. Нет скобок или блока — пусто.
pub fn block_args(src: &str, line: u32, column: u32) -> Vec<(Option<String>, String)> {
    match block_at(src, line, column).and_then(|b| b.args) {
        Some(args) => named_parts(src, args),
        None => Vec::new(),
    }
}

/// Значения через запятую (то, что внутри скобок модификатора или блока): имя или `None`
/// и текст значения.
pub fn split_args(text: &str) -> Vec<(Option<String>, String)> {
    named_parts(text, 0..text.len())
}

fn named_parts(src: &str, args: Range<usize>) -> Vec<(Option<String>, String)> {
    let Ok(parts) = arg_parts(src, args) else {
        return Vec::new();
    };
    parts
        .into_iter()
        .map(|r| {
            let t = src[r].trim();
            let name_len = t
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(t.len());
            let rest = t[name_len..].trim_start();
            if name_len > 0 && !t.starts_with('"') && rest.starts_with(':') {
                (Some(t[..name_len].to_owned()), rest[1..].trim().to_owned())
            } else {
                (None, t.to_owned())
            }
        })
        .collect()
}

/// Первое значение без имени в скобках блока (связь `Slider($settings.x, …)`, имя
/// значка `Icon("sword")`, значение `Bar(x)`): заменить или поставить первым.
pub fn set_first_arg(src: &str, line: u32, column: u32, value: &str) -> Result<String, String> {
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let mut out = src.to_owned();
    let Some(args) = b.args else {
        let at = offset(src, line, column).ok_or_else(not_found)? + b.kind.len();
        out.insert_str(at, &format!("({value})"));
        return Ok(out);
    };
    let parts = arg_parts(src, args.clone())?;
    let mut items: Vec<String> = parts
        .iter()
        .map(|r| src[r.clone()].trim().to_owned())
        .collect();
    let first_named = items.first().is_some_and(|t| {
        let n = t
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(t.len());
        n > 0 && !t.starts_with('"') && t[n..].trim_start().starts_with(':')
    });
    if items.is_empty() || first_named {
        items.insert(0, value.to_owned());
    } else {
        items[0] = value.to_owned();
    }
    out.replace_range(args, &items.join(", "));
    Ok(out)
}

/// Куда поставить блок: перед блоком, после него или внутрь последним. Блок задан местом
/// его имени (строка и столбец, как в [`crate::Pos`]); корень экрана — место слова
/// `screen`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Before(u32, u32),
    After(u32, u32),
    Inside(u32, u32),
}

/// Сколько отступа у детей блока сверх его собственного.
const STEP: &str = "    ";

fn end_of(b: &BlockSource) -> usize {
    b.mods.last().map_or(b.head_end, |m| m.span.end)
}

fn line_start(src: &str, at: usize) -> usize {
    src[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(src: &str, at: usize) -> usize {
    src[at..].find('\n').map_or(src.len(), |i| at + i)
}

/// Блок целиком: если он стоит на своих строках — эти строки с переводом строки и
/// комментарием в конце; иначе — от имени до конца модификаторов.
pub fn block_range(src: &str, line: u32, column: u32) -> Option<Range<usize>> {
    let start = offset(src, line, column)?;
    let b = block_at(src, line, column)?;
    let end = end_of(&b);
    let ls = line_start(src, start);
    let le = line_end(src, end);
    let tail = src[end..le].trim();
    if src[ls..start].trim().is_empty() && (tail.is_empty() || tail.starts_with("//")) {
        Some(ls..(le + 1).min(src.len()))
    } else {
        Some(start..end)
    }
}

/// Текст блока без отступа его строки (вложенные строки — с отступом относительно блока),
/// без перевода строки в конце.
pub fn block_text(src: &str, line: u32, column: u32) -> Result<String, String> {
    let start = offset(src, line, column).ok_or_else(not_found)?;
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let r = block_range(src, line, column).ok_or_else(not_found)?;
    let end = if r.start < start { r.end } else { end_of(&b) };
    let text = src[start..end].trim_end();
    let lines: Vec<&str> = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| {
            if i == 0 {
                l
            } else {
                l.strip_prefix(b.indent.as_str()).unwrap_or(l.trim_start())
            }
        })
        .collect();
    Ok(lines.join("\n"))
}

/// Условие или повтор вокруг блока (СВ.6): `if game.hero.dead { … }`,
/// `for heart in game.hero.hp_max { … }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrap {
    /// `if` или `for`.
    pub kind: String,
    /// Что после слова до `{`: условие или `heart in game.hero.hp_max`.
    pub head: String,
    /// Место слова `if`/`for`.
    pub at: usize,
    /// От слова до `{` включительно.
    head_span: Range<usize>,
    /// Закрывающая `}`.
    close: usize,
    /// Сразу после `}` идёт `else`.
    pub has_else: bool,
}

/// Условия и повторы, внутри которых стоит блок на `line`, `column`: от внешнего к
/// внутреннему.
pub fn wraps(src: &str, line: u32, column: u32) -> Vec<Wrap> {
    let Some(at) = offset(src, line, column) else {
        return Vec::new();
    };
    let s = Scan { src };
    let mut out = Vec::new();
    let mut ls = 0;
    while ls < src.len() {
        let le = line_end(src, ls);
        let t = src[ls..le].trim_start();
        let kw = ls + (le - ls - t.len());
        let kind = ["if ", "for "].into_iter().find(|k| t.starts_with(k));
        if let Some(k) = kind
            && kw < at
        {
            // `{` заголовка: первая вне строк.
            let mut k2 = kw + k.len();
            let mut open = None;
            while k2 < src.len() {
                match s.at(k2) {
                    Some('"') => {
                        let Some(e) = s.string_end(k2) else { break };
                        k2 = e;
                        continue;
                    }
                    Some('{') => {
                        open = Some(k2);
                        break;
                    }
                    Some('\n') | None => break,
                    Some(c) => k2 += c.len_utf8(),
                }
            }
            if let Some(open) = open
                && let Some(close) = s.matching(open, '{', '}')
                && open < at
                && at < close
            {
                let after = s.skip_space(close + 1);
                out.push(Wrap {
                    kind: k.trim().to_owned(),
                    head: src[kw + k.len()..open].trim().to_owned(),
                    at: kw,
                    head_span: kw..open + 1,
                    close,
                    has_else: src[after..].starts_with("else"),
                });
            }
        }
        ls = le + 1;
    }
    out
}

/// Оборачивает блок в `head { … }` (`if game.hero.dead`, `for item in 3`): блок уходит
/// на шаг вправо.
pub fn wrap_block(src: &str, line: u32, column: u32, head: &str) -> Result<String, String> {
    let start = offset(src, line, column).ok_or_else(not_found)?;
    let b = block_at(src, line, column).ok_or_else(not_found)?;
    let r = block_range(src, line, column).ok_or_else(not_found)?;
    if r.start == start {
        return Err("блок стоит в строке с другими: оберни его в файле".into());
    }
    let body = src[r.clone()].trim_end_matches('\n');
    let shifted: String = body
        .split('\n')
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("{STEP}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = src.to_owned();
    out.replace_range(
        r.clone(),
        &format!("{ind}{head} {{\n{shifted}\n{ind}}}\n", ind = b.indent),
    );
    Ok(out)
}

/// Убирает условие или повтор `wrap` (из [`wraps`]): что было внутри, остаётся на шаг
/// левее. Условие с `else` так не снимается.
pub fn unwrap_block(src: &str, wrap: &Wrap) -> Result<String, String> {
    if wrap.has_else {
        return Err("у условия есть else: его правят в файле".into());
    }
    let head_ls = line_start(src, wrap.at);
    let head_le = line_end(src, wrap.head_span.end);
    let close_ls = line_start(src, wrap.close);
    let close_le = line_end(src, wrap.close);
    if src[wrap.head_span.end..head_le].trim().is_empty()
        && src[close_ls..wrap.close].trim().is_empty()
        && src[wrap.close + 1..close_le].trim().is_empty()
        && head_le < close_ls
    {
        let inner = &src[head_le + 1..close_ls];
        let left: String = inner
            .split_inclusive('\n')
            .map(|l| l.strip_prefix(STEP).unwrap_or(l).to_owned())
            .collect();
        let mut out = src.to_owned();
        out.replace_range(head_ls..(close_le + 1).min(src.len()), &left);
        return Ok(out);
    }
    // В одну строку: просто убрать заголовок и скобку.
    let mut out = src.to_owned();
    out.replace_range(wrap.close..wrap.close + 1, "");
    out.replace_range(wrap.head_span.clone(), "");
    Ok(out)
}

/// Новое условие или повтор у `wrap`: `head` — то, что после слова до `{`.
pub fn set_wrap_head(src: &str, wrap: &Wrap, head: &str) -> String {
    let mut out = src.to_owned();
    let from = wrap.at + wrap.kind.len();
    out.replace_range(from..wrap.head_span.end, &format!(" {head} {{"));
    out
}

/// Текст с отступом `indent` у всех строк, кроме первой (пустые строки — пустые).
fn reindent(text: &str, indent: &str) -> String {
    text.split('\n')
        .enumerate()
        .map(|(i, l)| {
            if i == 0 || l.trim().is_empty() {
                l.trim_end().to_owned()
            } else {
                format!("{indent}{}", l.trim_end())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Где и что вставить, чтобы блок `text` встал на место `place`.
fn insertion(src: &str, place: Place, text: &str) -> Result<(usize, String), String> {
    match place {
        Place::Before(line, column) => {
            let start = offset(src, line, column).ok_or_else(not_found)?;
            let b = block_at(src, line, column).ok_or_else(not_found)?;
            let ls = line_start(src, start);
            let body = reindent(text, &b.indent);
            if src[ls..start].trim().is_empty() {
                Ok((ls, format!("{}{body}\n", b.indent)))
            } else {
                Ok((start, format!("{body} ")))
            }
        }
        Place::After(line, column) => {
            let start = offset(src, line, column).ok_or_else(not_found)?;
            let b = block_at(src, line, column).ok_or_else(not_found)?;
            let r = block_range(src, line, column).ok_or_else(not_found)?;
            let body = reindent(text, &b.indent);
            if r.start < start {
                let lead = if src[..r.end].ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                Ok((r.end, format!("{lead}{}{body}\n", b.indent)))
            } else {
                Ok((end_of(&b), format!(" {body}")))
            }
        }
        Place::Inside(line, column) => {
            let b = block_at(src, line, column).ok_or_else(not_found)?;
            let child = format!("{}{STEP}", b.indent);
            let body = reindent(text, &child);
            match b.body {
                Some(r) => {
                    let close = r.end;
                    let ls = line_start(src, close);
                    if ls > r.start && src[ls..close].trim().is_empty() {
                        Ok((ls, format!("{child}{body}\n")))
                    } else {
                        Ok((close, format!("\n{child}{body}\n{}", b.indent)))
                    }
                }
                None => Ok((b.head_end, format!(" {{\n{child}{body}\n{}}}", b.indent))),
            }
        }
    }
}

/// Новый текст файла и где теперь стоит поставленный блок (место его имени).
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub text: String,
    pub line: u32,
    pub column: u32,
}

impl Placed {
    fn at(text: String, name: usize) -> Self {
        let ls = line_start(&text, name);
        let line = text[..name].matches('\n').count() as u32 + 1;
        let column = text[ls..name].chars().count() as u32 + 1;
        Self { text, line, column }
    }
}

/// Сколько байт в начале вставки до имени блока (пробелы, переводы строк, `{`).
fn lead(piece: &str) -> usize {
    piece.len() - piece.trim_start_matches([' ', '\t', '\n', '\r', '{']).len()
}

/// Ставит блок `text` (например `Text("Привет")`) на место `place`.
pub fn insert_block(src: &str, place: Place, text: &str) -> Result<Placed, String> {
    let (at, piece) = insertion(src, place, text)?;
    let mut out = src.to_owned();
    out.insert_str(at, &piece);
    Ok(Placed::at(out, at + lead(&piece)))
}

/// Убирает блок со всеми вложенными и его модификаторами.
pub fn remove_block(src: &str, line: u32, column: u32) -> Result<String, String> {
    let r = block_range(src, line, column).ok_or_else(not_found)?;
    let mut out = src.to_owned();
    out.replace_range(r, "");
    Ok(out)
}

/// Переносит блок на место `place`. Внутрь самого себя нельзя.
pub fn move_block(src: &str, line: u32, column: u32, place: Place) -> Result<Placed, String> {
    let r = block_range(src, line, column).ok_or_else(not_found)?;
    let text = block_text(src, line, column)?;
    let (at, piece) = insertion(src, place, &text)?;
    if at > r.start && at < r.end {
        return Err("блок нельзя положить внутрь самого себя".into());
    }
    let mut out = src.to_owned();
    if at >= r.end {
        out.insert_str(at, &piece);
        out.replace_range(r.clone(), "");
        Ok(Placed::at(out, at - r.len() + lead(&piece)))
    } else {
        out.replace_range(r, "");
        out.insert_str(at, &piece);
        Ok(Placed::at(out, at + lead(&piece)))
    }
}

/// Копия блока сразу после него.
pub fn duplicate_block(src: &str, line: u32, column: u32) -> Result<Placed, String> {
    let text = block_text(src, line, column)?;
    insert_block(src, Place::After(line, column), &text)
}

/// Строка в кавычках для файла.
pub fn quote(text: &str) -> String {
    let body = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{body}\"")
}

/// Цвет для файла: `#RRGGBB` или `#RRGGBBAA`.
pub fn hex(rgba: [u8; 4]) -> String {
    let [r, g, b, a] = rgba;
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Число для файла: без лишних нулей.
pub fn number(v: f32) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

fn not_found() -> String {
    "блок не нашёлся в файле: файл поменяли? Он перечитается сам".into()
}

/// Байт строки `line` и столбца `column` (с единицы; столбец — в буквах).
pub(crate) fn offset(src: &str, line: u32, column: u32) -> Option<usize> {
    let mut at = 0;
    for _ in 1..line {
        at += src[at..].find('\n')? + 1;
    }
    let rest = &src[at..];
    let col = column.checked_sub(1)? as usize;
    let skip = rest.char_indices().nth(col).map(|(i, _)| i)?;
    Some(at + skip)
}

fn line_of(src: &str, at: usize) -> usize {
    src[..at].matches('\n').count()
}

struct Scan<'a> {
    src: &'a str,
}

impl Scan<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.src[i..].chars().next()
    }

    /// Конец имени, если с `i` начинается имя.
    fn ident(&self, i: usize) -> Option<usize> {
        let mut it = self.src[i..].char_indices();
        let (_, c) = it.next()?;
        if !(c.is_alphabetic() || c == '_') {
            return None;
        }
        for (k, c) in it {
            if !(c.is_alphanumeric() || c == '_') {
                return Some(i + k);
            }
        }
        Some(self.src.len())
    }

    /// Пропускает пробелы, переводы строк и комментарии `//`.
    fn skip_space(&self, mut i: usize) -> usize {
        loop {
            let rest = &self.src[i..];
            let trimmed = rest.trim_start();
            i += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                i += trimmed.find('\n').unwrap_or(trimmed.len());
            } else {
                return i;
            }
        }
    }

    /// Закрывающая скобка к открывающей на `i`: строки и комментарии внутри пропускаются.
    fn matching(&self, i: usize, open: char, close: char) -> Option<usize> {
        let mut depth = 0usize;
        let mut k = i;
        while k < self.src.len() {
            let c = self.at(k)?;
            if c == '"' {
                k = self.string_end(k)?;
                continue;
            }
            if self.src[k..].starts_with("//") {
                k += self.src[k..].find('\n').unwrap_or(self.src.len() - k);
                continue;
            }
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            k += c.len_utf8();
        }
        None
    }

    /// Конец строки в кавычках, начатой на `i` (после закрывающей кавычки). Вставки
    /// `\( … )` могут сами содержать строки.
    fn string_end(&self, i: usize) -> Option<usize> {
        let mut k = i + 1;
        while k < self.src.len() {
            let c = self.at(k)?;
            match c {
                '"' => return Some(k + 1),
                '\\' if self.src[k + 1..].starts_with('(') => {
                    k = self.matching(k + 1, '(', ')')? + 1;
                }
                '\\' => {
                    k += 1;
                    k += self.at(k)?.len_utf8();
                }
                _ => k += c.len_utf8(),
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    /// Состояния мышью (СП.3): правка внутри `.hover { }`, новое состояние, удаление.
    #[test]
    fn state_modifiers_are_edited() {
        let src = "screen S {\n    Text(\"Да\").color(#FFFFFF).hover { .color(#FF0000) }\n}\n";
        let (l, c) = (2, 5);
        assert_eq!(
            state_modifiers(src, l, c, "hover"),
            [("color".to_owned(), "#FF0000".to_owned())]
        );
        let a = set_state_modifier(src, l, c, "hover", "color", "#00FF00").unwrap();
        assert!(a.contains(".hover { .color(#00FF00) }"), "{a}");
        let b = set_state_modifier(&a, l, c, "hover", "opacity", "0.5").unwrap();
        assert!(
            b.contains(".hover { .color(#00FF00) .opacity(0.5) }"),
            "{b}"
        );
        let p = set_state_modifier(&b, l, c, "pressed", "rotate", "5").unwrap();
        assert!(p.contains(".opacity(0.5) }.pressed { .rotate(5) }"), "{p}");
        crate::UiScreen::parse(&p).expect("читается");
        let r = remove_state_modifier(&p, l, c, "hover", "color").unwrap();
        assert!(r.contains(".hover { .opacity(0.5) }"), "{r}");
        let r = remove_state_modifier(&r, l, c, "hover", "opacity").unwrap();
        assert!(!r.contains(".hover"), "{r}");
        assert!(
            r.contains("\").color(#FFFFFF).pressed { .rotate(5) }"),
            "{r}"
        );
        crate::UiScreen::parse(&r).expect("читается");
        // Своё значение вне состояния ставится перед состояниями, как раньше.
        let o = set_modifier(&r, l, c, "opacity", "1").unwrap();
        assert!(o.contains(".opacity(1).pressed {"), "{o}");
    }

    use super::*;

    const SRC: &str = "screen Main {
    // меню
    Column(align: stretch) {
        Text(\"Привет\").font(20)   // заголовок
        Button(\"Играть\") { play() }
            .padding(12)
            .hover { .background(#FF0000) }
        Rect().size(10)
    }
    .class(menu)
}
";

    #[test]
    fn finds_the_block_and_its_modifiers() {
        let b = block_at(SRC, 5, 9).unwrap();
        assert_eq!(b.kind, "Button");
        assert_eq!(&SRC[b.args.clone().unwrap()], "\"Играть\"");
        let names: Vec<&str> = b.mods.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["padding", "hover"]);
        assert!(b.mods[1].inner);
        let col = block_at(SRC, 3, 5).unwrap();
        assert_eq!(
            col.mods.len(),
            1,
            "модификатор после фигурных скобок столбца"
        );
        assert!(block_at(SRC, 2, 5).is_none(), "комментарий — не блок");
    }

    #[test]
    fn changes_own_value_and_keeps_the_rest() {
        let out = set_modifier(SRC, 4, 9, "font", "26").unwrap();
        assert!(out.contains("Text(\"Привет\").font(26)   // заголовок"));
        let out = set_modifier(SRC, 5, 9, "padding", "8, 16").unwrap();
        assert!(out.contains("            .padding(8, 16)\n"));
        assert_eq!(out.lines().count(), SRC.lines().count());
    }

    #[test]
    fn new_modifier_goes_before_states() {
        let out = set_modifier(SRC, 5, 9, "radius", "6").unwrap();
        assert!(
            out.contains("            .padding(12)\n            .radius(6)\n            .hover {"),
            "{out}"
        );
        // Блок без модификаторов: дописывается на ту же строку.
        let out = set_modifier(SRC, 8, 9, "background", "#202020").unwrap();
        assert!(
            out.contains("Rect().size(10).background(#202020)\n"),
            "{out}"
        );
        let out = set_modifier(SRC, 4, 9, "color", "#FFFFFF").unwrap();
        assert!(out.contains("Text(\"Привет\").font(20).color(#FFFFFF)   // заголовок"));
    }

    #[test]
    fn removes_own_modifier_with_its_line() {
        let out = remove_modifier(SRC, 5, 9, "padding").unwrap();
        assert!(out.contains("{ play() }\n            .hover {"), "{out}");
        let out = remove_modifier(SRC, 4, 9, "font").unwrap();
        assert!(out.contains("Text(\"Привет\")   // заголовок"));
    }

    #[test]
    fn text_in_quotes_changes_only_there() {
        let out = set_text(SRC, 4, 9, "Здравствуй, \"друг\"").unwrap();
        assert!(out.contains("Text(\"Здравствуй, \\\"друг\\\"\").font(20)"));
        let tr = "screen A {\n    Text(tr(\"menu.play\"))\n}\n";
        assert!(set_text(tr, 2, 5, "x").is_err());
        let data = "screen A {\n    Text(\"\\(game.hero.hp) / 5\")\n}\n";
        assert!(set_text(data, 2, 5, "x").is_err());
    }

    #[test]
    fn edited_files_still_parse() {
        for out in [
            set_modifier(SRC, 5, 9, "radius", "6").unwrap(),
            remove_modifier(SRC, 5, 9, "padding").unwrap(),
            set_text(SRC, 4, 9, "Ой").unwrap(),
            set_modifier(SRC, 3, 5, "padding", "4").unwrap(),
        ] {
            crate::syntax::parse(&out).unwrap_or_else(|e| panic!("{e}\n{out}"));
        }
    }

    #[test]
    fn element_places_point_at_their_blocks() {
        let screen = crate::UiScreen::parse(SRC).unwrap();
        for path in [vec![0], vec![0, 0], vec![0, 1], vec![0, 2]] {
            let el = screen.element(&path).unwrap();
            let b = block_at(SRC, el.pos.line, el.pos.column).unwrap();
            assert_eq!(b.kind, el.type_name, "{path:?}");
        }
    }

    /// Значок кнопки из панели (раунд 9): поставить, заменить, убрать; надпись и
    /// запятые внутри строк не трогаются.
    #[test]
    fn named_args_are_set_and_removed() {
        let src =
            "screen M {\n    Button(\"Да, вперёд\") { quit() }\n    Button { Text(\"b\") }\n}\n";
        let one = set_named_arg(src, 2, 5, "icon", Some("\"play\"")).unwrap();
        assert!(
            one.contains("Button(\"Да, вперёд\", icon: \"play\") { quit() }"),
            "{one}"
        );
        let two = set_named_arg(&one, 2, 5, "icon", Some("\"check\"")).unwrap();
        assert!(
            two.contains("Button(\"Да, вперёд\", icon: \"check\")"),
            "{two}"
        );
        let back = set_named_arg(&two, 2, 5, "icon", None).unwrap();
        assert_eq!(back, src);
        let bare = set_named_arg(src, 3, 5, "icon", Some("\"x\"")).unwrap();
        assert!(bare.contains("Button(icon: \"x\") { Text"), "{bare}");
        assert!(crate::UiScreen::parse(&one).is_ok());
    }

    #[test]
    fn first_args_are_read_and_set() {
        let src = "screen M {\n    Slider($settings.a, from: 0, to: 1)\n    Grid(columns: 3) { }\n    Icon\n}\n";
        assert_eq!(
            block_args(src, 2, 5),
            [
                (None, "$settings.a".to_owned()),
                (Some("from".to_owned()), "0".to_owned()),
                (Some("to".to_owned()), "1".to_owned())
            ]
        );
        let one = set_first_arg(src, 2, 5, "$settings.b").unwrap();
        assert!(one.contains("Slider($settings.b, from: 0, to: 1)"), "{one}");
        // Первым — именованное: новое значение встаёт перед ним.
        let two = set_first_arg(src, 3, 5, "x").unwrap();
        assert!(two.contains("Grid(x, columns: 3)"), "{two}");
        let three = set_first_arg(src, 4, 5, "\"sword\"").unwrap();
        assert!(three.contains("Icon(\"sword\")"), "{three}");
        assert_eq!(block_args(&three, 4, 5), [(None, "\"sword\"".to_owned())]);
    }

    #[test]
    fn conditions_are_listed_set_renamed_and_removed() {
        let src = "screen M {\n    Text(\"a\")\n        .when(narrow) { .opacity(0.5) }\n        .hover { .color(#FFFFFF) }\n}\n";
        assert_eq!(conditions(src, 2, 5), ["when(narrow)"]);
        assert_eq!(
            state_modifiers(src, 2, 5, "when(narrow)"),
            [("opacity".to_owned(), "0.5".to_owned())]
        );
        let one = set_state_modifier(src, 2, 5, "when( narrow )", "rotate", "4").unwrap();
        assert!(
            one.contains(".when(narrow) { .opacity(0.5) .rotate(4) }"),
            "{one}"
        );
        let two = set_state_modifier(&one, 2, 5, "when(wide)", "scale", "2").unwrap();
        assert!(two.contains(".when(wide) { .scale(2) }"), "{two}");
        assert_eq!(conditions(&two, 2, 5), ["when(narrow)", "when(wide)"]);
        let three = rename_state(&two, 2, 5, "when(wide)", "when(portrait)").unwrap();
        assert!(three.contains(".when(portrait) { .scale(2) }"), "{three}");
        let four = remove_state(&three, 2, 5, "when(narrow)").unwrap();
        assert!(!four.contains("narrow"), "{four}");
        assert!(four.contains(".hover { .color(#FFFFFF) }"), "{four}");
        if let Err(e) = crate::UiScreen::parse(&four) {
            panic!("{e:?}\n{four}");
        }
    }

    #[test]
    fn blocks_are_wrapped_and_unwrapped() {
        let src = "screen M {\n    Column {\n        Text(\"a\")\n            .font(20)\n        Text(\"b\")\n    }\n}\n";
        let one = wrap_block(src, 3, 9, "if game.hero.dead").unwrap();
        assert!(
            one.contains("        if game.hero.dead {\n            Text(\"a\")\n                .font(20)\n        }\n        Text(\"b\")"),
            "{one}"
        );
        crate::UiScreen::parse(&one).unwrap();
        let w = wraps(&one, 4, 13);
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(
            (w[0].kind.as_str(), w[0].head.as_str()),
            ("if", "game.hero.dead")
        );
        assert!(wraps(&one, 7, 9).is_empty(), "b не внутри");
        let two = set_wrap_head(&one, &w[0], "game.hero.hp < 2");
        assert!(two.contains("if game.hero.hp < 2 {\n"), "{two}");
        let w = wraps(&two, 4, 13);
        assert_eq!(unwrap_block(&two, &w[0]).unwrap(), src);
        let rep = wrap_block(src, 3, 9, "for heart in 3").unwrap();
        crate::UiScreen::parse(&rep).unwrap();
        assert_eq!(wraps(&rep, 4, 13)[0].head, "heart in 3");
    }

    #[test]
    fn numbers_and_colours_for_the_file() {
        assert_eq!(number(12.0), "12");
        assert_eq!(number(0.333), "0.33");
        assert_eq!(hex([255, 165, 74, 255]), "#FFA54A");
        assert_eq!(hex([0, 0, 0, 128]), "#00000080");
    }

    /// Виды блоков экрана по порядку, со вложенными в скобках.
    fn shape(src: &str) -> String {
        fn walk(el: &crate::model::Element) -> String {
            let kids: Vec<String> = el.children.iter().map(walk).collect();
            // Надпись кнопки — её внутренний текст, не блок файла.
            if kids.is_empty() || el.type_name == "Button" {
                el.type_name.clone()
            } else {
                format!("{}({})", el.type_name, kids.join(" "))
            }
        }
        let screen = crate::UiScreen::parse(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
        walk(screen.root().unwrap())
    }

    #[test]
    fn blocks_are_inserted_removed_moved_and_copied() {
        assert_eq!(shape(SRC), "Main(Column(Text Button Rect))");
        // Внутрь корня экрана и внутрь столбца — последним, с отступом.
        let out = insert_block(SRC, Place::Inside(1, 1), "Text(\"Низ\")")
            .unwrap()
            .text;
        assert!(
            out.contains("    .class(menu)\n    Text(\"Низ\")\n}"),
            "{out}"
        );
        assert_eq!(shape(&out), "Main(Column(Text Button Rect) Text)");
        let out = insert_block(SRC, Place::Inside(3, 5), "Row {\n    Text(\"a\")\n}")
            .unwrap()
            .text;
        assert!(
            out.contains(
                "        Rect().size(10)\n        Row {\n            Text(\"a\")\n        }\n    }"
            ),
            "{out}"
        );
        assert_eq!(shape(&out), "Main(Column(Text Button Rect Row(Text)))");
        // Внутрь блока без скобок: скобки появляются.
        let out = insert_block(SRC, Place::Inside(8, 9), "Text(\"в\")")
            .unwrap()
            .text;
        assert_eq!(shape(&out), "Main(Column(Text Button Rect(Text)))");
        // Перед и после.
        let out = insert_block(SRC, Place::Before(5, 9), "Spacer()")
            .unwrap()
            .text;
        assert_eq!(shape(&out), "Main(Column(Text Spacer Button Rect))");
        let out = insert_block(SRC, Place::After(5, 9), "Spacer()")
            .unwrap()
            .text;
        assert!(
            out.contains(".hover { .background(#FF0000) }\n        Spacer()\n"),
            "{out}"
        );
        assert_eq!(shape(&out), "Main(Column(Text Button Spacer Rect))");
        // Убрать кнопку — уходят и её строки модификаторов.
        let out = remove_block(SRC, 5, 9).unwrap();
        assert_eq!(shape(&out), "Main(Column(Text Rect))");
        assert!(!out.contains("padding") && !out.contains("hover"), "{out}");
        assert_eq!(out.lines().count(), SRC.lines().count() - 3);
        // Перенести кнопку в начало и наружу, копия текста — с комментарием.
        let out = move_block(SRC, 5, 9, Place::Before(4, 9)).unwrap().text;
        assert_eq!(shape(&out), "Main(Column(Button Text Rect))");
        let out = move_block(SRC, 8, 9, Place::Inside(1, 1)).unwrap().text;
        assert_eq!(shape(&out), "Main(Column(Text Button) Rect)");
        assert!(out.contains("\n    Rect().size(10)\n}"), "{out}");
        let out = move_block(SRC, 4, 9, Place::After(8, 9)).unwrap().text;
        assert_eq!(shape(&out), "Main(Column(Button Rect Text))");
        assert!(out.contains("Text(\"Привет\").font(20)   // заголовок"));
        assert!(move_block(SRC, 3, 5, Place::Inside(3, 5)).is_err());
        let out = duplicate_block(SRC, 5, 9).unwrap().text;
        // Где встал поставленный блок: место его имени.
        let p = insert_block(SRC, Place::Inside(1, 1), "Text(\"Низ\")").unwrap();
        assert_eq!((p.line, p.column), (11, 5));
        let p = move_block(SRC, 4, 9, Place::After(8, 9)).unwrap();
        assert_eq!(block_at(&p.text, p.line, p.column).unwrap().kind, "Text");
        let p = move_block(SRC, 8, 9, Place::Before(4, 9)).unwrap();
        assert_eq!((p.line, p.column), (4, 9));
        assert_eq!(block_at(&p.text, p.line, p.column).unwrap().kind, "Rect");
        let p = insert_block(SRC, Place::Inside(8, 9), "Text(\"в\")").unwrap();
        assert_eq!(block_at(&p.text, p.line, p.column).unwrap().kind, "Text");
        assert_eq!(shape(&out), "Main(Column(Text Button Button Rect))");
        // Блок в одной строке с другими.
        let row = "screen A {\n    Row { Text(\"a\") Text(\"b\") }\n}\n";
        let out = remove_block(row, 2, 11).unwrap();
        assert_eq!(shape(&out), "A(Row(Text))");
        let out = insert_block(row, Place::After(2, 11), "Spacer()")
            .unwrap()
            .text;
        assert_eq!(shape(&out), "A(Row(Text Spacer Text))");
        let out = insert_block(row, Place::Inside(2, 5), "Spacer()")
            .unwrap()
            .text;
        assert_eq!(shape(&out), "A(Row(Text Text Spacer))");
    }
}
