//! Переводы сюжета: какие строки переводятся и файл для переводчика.
//!
//! Строка перевода — реплика, вариант ответа или запасной текст живой реплики. Ключ —
//! `<диалог>.<карточка>`, у варианта ещё `.<номер>` (или свой ключ из карточки); так же
//! ищет перевод игра.
//!
//! Файл для переводчика — таблица CSV (открывается в Excel и Google Таблицах): ключ, кто
//! говорит, исходный текст, перевод. Её выгружают ([`to_csv`]), переводят где угодно и
//! загружают обратно ([`from_csv`], [`apply`]): строки находятся по ключу, порядок и
//! лишние столбцы не важны. Разделитель — точка с запятой (так файл сразу открывается
//! русским Excel), при чтении подходят и запятая, и табуляция.

use std::collections::{BTreeSet, HashMap};

use crate::Story;
use crate::format::{Dialog, Node};

/// Строка, которую переводят.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    /// Диалог (имя в коде).
    pub dialog: String,
    /// Кто говорит (имя в коде); у варианта ответа — герой (`hero`).
    pub who: String,
    /// Основной текст.
    pub text: String,
}

/// Строки перевода одного диалога по порядку карточек: реплика, за ней её варианты.
pub fn dialog_entries(d: &Dialog) -> Vec<Entry> {
    let mut out = Vec::new();
    let entry = |key: String, who: &str, text: &str| Entry {
        key,
        dialog: d.id.clone(),
        who: who.to_string(),
        text: text.to_string(),
    };
    for n in &d.nodes {
        match n {
            Node::Line {
                id,
                who,
                text,
                choices,
                key,
                ..
            } => {
                let k = if key.is_empty() {
                    format!("{}.{id}", d.id)
                } else {
                    key.clone()
                };
                out.push(entry(k.clone(), who, text));
                for (i, c) in choices.iter().enumerate() {
                    let ck = if c.key.is_empty() {
                        format!("{k}.{}", i + 1)
                    } else {
                        c.key.clone()
                    };
                    out.push(entry(ck, "hero", &c.text));
                }
            }
            Node::Generate {
                id,
                who,
                fallback,
                key,
                ..
            } => {
                let k = if key.is_empty() {
                    format!("{}.{id}", d.id)
                } else {
                    key.clone()
                };
                out.push(entry(k, who, fallback));
            }
            _ => {}
        }
    }
    out
}

/// Все строки перевода сюжета: диалоги по имени, внутри — по порядку карточек.
pub fn entries(story: &Story) -> Vec<Entry> {
    story.dialogs.values().flat_map(dialog_entries).collect()
}

/// Текст строки на языке `lang`: пусто — основной; перевода нет — тоже основной.
/// Второе значение — `true`, если текст взят из перевода.
pub fn text_in<'a>(story: &'a Story, e: &'a Entry, lang: &str) -> (&'a str, bool) {
    if lang.is_empty() {
        return (&e.text, true);
    }
    match story.lang.get(lang).and_then(|m| m.get(&e.key)) {
        Some(t) if !t.trim().is_empty() => (t, true),
        _ => (&e.text, false),
    }
}

/// Сколько строк переведено на `lang` из всех.
pub fn progress(story: &Story, lang: &str) -> (usize, usize) {
    let all = entries(story);
    let done = all.iter().filter(|e| text_in(story, e, lang).1).count();
    (done, all.len())
}

/// Подстановки `{…}` в тексте: перевод должен сохранить их как есть.
pub fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else {
            break;
        };
        out.insert(rest[a..a + b + 1].to_string());
        rest = &rest[a + b + 1..];
    }
    out
}

/// Текст для машинного перевода в виде HTML: подстановки `{…}` обёрнуты в
/// `<span translate="no">`, чтобы служба их не переводила и не ломала.
pub fn protect(text: &str) -> String {
    let esc = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\n', "<br>")
    };
    let mut out = String::new();
    let mut rest = text;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else {
            break;
        };
        out.push_str(&esc(&rest[..a]));
        out.push_str(&format!(
            "<span translate=\"no\">{}</span>",
            esc(&rest[a..a + b + 1])
        ));
        rest = &rest[a + b + 1..];
    }
    out.push_str(&esc(rest));
    out
}

/// Обратно из HTML службы перевода в обычный текст: убрать `<span …>`, `<br>` — в перевод
/// строки, разобрать `&amp;`, `&#39;` и подобные.
pub fn unprotect(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(a) = rest.find('<') {
        out.push_str(&rest[..a]);
        let Some(b) = rest[a..].find('>') else {
            out.push_str(&rest[a..]);
            rest = "";
            break;
        };
        let tag = rest[a + 1..a + b].trim().to_lowercase();
        if tag.starts_with("br") {
            out.push('\n');
        }
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    unescape(&out)
}

fn unescape(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(a) = rest.find('&') {
        out.push_str(&rest[..a]);
        let tail = &rest[a..];
        let end = tail.find(';').filter(|e| *e <= 10);
        let Some(e) = end else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let name = &tail[1..e];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Заголовок таблицы. Первые четыре столбца читаются по месту, подписи — для человека.
fn header(src: &str, dst: &str) -> [String; 4] {
    let src = if src.is_empty() {
        "основной"
    } else {
        src
    };
    [
        "ключ".into(),
        "кто".into(),
        format!("исходный ({src})"),
        format!("перевод ({dst})"),
    ]
}

/// Таблица для переводчика: исходный текст на языке `src` (пусто — основной), уже
/// сделанный перевод на `dst` — в последнем столбце. Начинается с метки UTF-8 (BOM), чтобы
/// Excel не испортил кириллицу.
pub fn to_csv(story: &Story, src: &str, dst: &str) -> String {
    let mut out = String::from("\u{feff}");
    let mut row = |cells: &[&str]| {
        let line: Vec<String> = cells.iter().map(|c| quote(c)).collect();
        out.push_str(&line.join(";"));
        out.push_str("\r\n");
    };
    let h = header(src, dst);
    row(&[&h[0], &h[1], &h[2], &h[3]]);
    for e in entries(story) {
        let who = story
            .characters
            .get(&e.who)
            .map_or(e.who.as_str(), |c| c.name.as_str());
        let source = text_in(story, &e, src).0;
        let done = story
            .lang
            .get(dst)
            .and_then(|m| m.get(&e.key))
            .map_or("", String::as_str);
        row(&[&e.key, who, source, done]);
    }
    out
}

pub(crate) fn quote(s: &str) -> String {
    if s.contains([';', ',', '\t', '"', '\n', '\r']) || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Строка из таблицы переводчика.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    /// Исходный текст, каким он был при выгрузке.
    pub source: String,
    pub translation: String,
}

/// Прочитать таблицу. Разделитель узнаётся по заголовку (`;`, `,` или табуляция).
pub fn from_csv(text: &str) -> Result<Vec<Row>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| first.matches(*c).count())
        .filter(|c| first.contains(*c))
        .ok_or("в первой строке нет столбцов: ожидается «ключ;кто;исходный;перевод»")?;
    let rows = parse(text, sep)?;
    let mut out = Vec::new();
    for (i, cells) in rows.into_iter().enumerate().skip(1) {
        if cells.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if cells.len() < 4 {
            return Err(format!(
                "строка {}: {} столбца вместо четырёх (ключ, кто, исходный, перевод)",
                i + 1,
                cells.len()
            ));
        }
        out.push(Row {
            key: cells[0].trim().to_string(),
            source: cells[2].clone(),
            translation: cells[3].clone(),
        });
    }
    Ok(out)
}

/// Разбор CSV по правилам RFC 4180: поле в кавычках может содержать разделитель,
/// перевод строки и удвоенную кавычку.
pub(crate) fn parse(text: &str, sep: char) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut line = 1;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    cell.push('\n');
                }
                '\r' => {}
                _ => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            '\r' => {}
            '\n' => {
                line += 1;
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c if c == sep => row.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    if quoted {
        return Err(format!("строка {line}: не закрыта кавычка"));
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

/// Что получилось при загрузке таблицы.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Сколько переводов записано или поменялось.
    pub updated: usize,
    /// Ключи, которых в сюжете нет (карточку удалили или переименовали).
    pub unknown: Vec<String>,
    /// Ключи, у которых исходный текст поменялся после выгрузки: перевод записан, но его
    /// стоит перечитать.
    pub stale: Vec<String>,
    /// Ключи, где перевод потерял или добавил подстановку `{…}`.
    pub placeholders: Vec<String>,
}

/// Записать переводы из таблицы в язык `dst`. Пустой перевод в таблице не стирает уже
/// сделанный. `src` — язык исходного текста при выгрузке (для проверки «текст поменялся»).
pub fn apply(story: &mut Story, rows: &[Row], src: &str, dst: &str) -> Report {
    let all: HashMap<String, Entry> = entries(story)
        .into_iter()
        .map(|e| (e.key.clone(), e))
        .collect();
    let mut report = Report::default();
    let mut write = Vec::new();
    for r in rows {
        let Some(e) = all.get(&r.key) else {
            report.unknown.push(r.key.clone());
            continue;
        };
        let t = r.translation.trim_end_matches(['\r', '\n']);
        if t.trim().is_empty() {
            continue;
        }
        if text_in(story, e, src).0.trim() != r.source.trim() {
            report.stale.push(r.key.clone());
        }
        if placeholders(t) != placeholders(&e.text) {
            report.placeholders.push(r.key.clone());
        }
        write.push((r.key.clone(), t.to_string()));
    }
    let lang = story.lang.entry(dst.to_string()).or_default();
    for (k, t) in write {
        if lang.get(&k) != Some(&t) {
            lang.insert(k, t);
            report.updated += 1;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EXAMPLE;

    fn story() -> Story {
        Story::from_texts(EXAMPLE).0
    }

    #[test]
    fn every_translated_key_is_an_entry() {
        let s = story();
        let keys: BTreeSet<String> = entries(&s).into_iter().map(|e| e.key).collect();
        for k in s.lang["en"].keys() {
            assert!(keys.contains(k), "{k}");
        }
        let (done, all) = progress(&s, "en");
        assert!(done > 0 && done <= all);
    }

    #[test]
    fn csv_roundtrip_keeps_quotes_and_line_breaks() {
        let mut s = story();
        s.dialogs
            .get_mut("kuznec.privet")
            .unwrap()
            .nodes
            .iter_mut()
            .for_each(|n| {
                if let Node::Line { id, text, .. } = n
                    && id == "vopros"
                {
                    *text = "Что тебе \"нужно\";\nговори.".into();
                }
            });
        let csv = to_csv(&s, "", "de");
        assert!(csv.starts_with('\u{feff}'));
        let rows = from_csv(&csv).unwrap();
        let row = rows
            .iter()
            .find(|r| r.key == "kuznec.privet.vopros")
            .unwrap();
        assert_eq!(row.source, "Что тебе \"нужно\";\nговори.");
        assert_eq!(rows.len(), entries(&s).len());
    }

    #[test]
    fn import_fills_translation_and_reports_problems() {
        let mut s = story();
        let csv = "ключ,кто,исходный,перевод\n\
                   kuznec.privet.vopros,Кузнец,Что тебе нужно?,Was brauchst du?\n\
                   kuznec.privet.po_imeni,Кузнец,\"А, {hero.name}! Заходи.\",\"Ah, Held! Komm rein.\"\n\
                   kuznec.privet.chuzhak,Кузнец,Старый текст,Was willst du?\n\
                   net.takogo,,x,y\n\
                   kuznec.privet.spasibo,,,\n";
        let rows = from_csv(csv).unwrap();
        let r = apply(&mut s, &rows, "", "de");
        assert_eq!(r.updated, 3);
        assert_eq!(r.unknown, vec!["net.takogo".to_string()]);
        assert_eq!(r.stale, vec!["kuznec.privet.chuzhak".to_string()]);
        assert_eq!(r.placeholders, vec!["kuznec.privet.po_imeni".to_string()]);
        assert_eq!(s.lang["de"]["kuznec.privet.vopros"], "Was brauchst du?");
        assert!(!s.lang["de"].contains_key("kuznec.privet.spasibo"));
        // Тот же файл ещё раз — ничего не меняется.
        assert_eq!(apply(&mut s, &rows, "", "de").updated, 0);
    }

    #[test]
    fn placeholders_survive_machine_translation_wrapping() {
        let t = "A, {hero.name}! <Заходи> & садись.\nДа.";
        let html = protect(t);
        assert!(html.contains("<span translate=\"no\">{hero.name}</span>"));
        assert!(html.contains("&lt;Заходи&gt; &amp;"));
        assert_eq!(unprotect(&html), t);
        // Так отвечает служба: свои кавычки и пробелы вокруг тегов.
        assert_eq!(
            unprotect(
                "Ah, <span translate=\"no\">{hero.name}</span>! Don&#39;t &quot;go&quot;<br>Yes."
            ),
            "Ah, {hero.name}! Don't \"go\"\nYes."
        );
        assert_eq!(unprotect("a & b &unknown; c"), "a & b &unknown; c");
    }

    #[test]
    fn source_can_be_another_translation() {
        let s = story();
        let csv = to_csv(&s, "en", "de");
        let rows = from_csv(&csv).unwrap();
        let row = rows
            .iter()
            .find(|r| r.key == "kuznec.privet.vopros")
            .unwrap();
        assert_eq!(row.source, "What do you need?");
        assert!(from_csv("одна колонка\nи всё").is_err());
        assert!(from_csv("a;b;c;d\n\"не закрыта;x;y;z").is_err());
    }
}
