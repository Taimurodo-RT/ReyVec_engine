//! Документы (Сц.6, `docs/roadmap/posle-fabriki.md`): газета, письмо, удостоверение —
//! строка таблицы `dokumenty` с текстом-шаблоном. Текст собирается из памяти игры в
//! момент чтения: газета сама пишет о пожаре, если сарай сгорел.
//!
//! Шаблон — строки через `\n`:
//! - `{ключ}` — значение из памяти игры (`{item.ruda}`, `{dvor.grozy}`); нет ключа — `0`;
//! - строка, которая начинается с `[если ключ]`, видна, только если ключ в памяти есть
//!   и не ноль; `[если не ключ]` — наоборот. Так в одной газете несколько заметок, и
//!   печатаются только те, что про случившееся;
//! - строка `[> id] Заголовок` — ссылка на другой документ (Ин.1): на экране это
//!   кнопка, по ней открывается страница `id`, «Назад» возвращает. Так из документов
//!   вида `sajt` собираются сайты внутри игры: форум, новости, почта.

use crate::{Data, Problem, Value};

/// Имя таблицы документов.
pub const DOCUMENTS: &str = "dokumenty";

/// Виды документов (столбец `vid`): для оформления экрана.
pub const KINDS: [&str; 5] = ["gazeta", "pismo", "udostoverenie", "zapiska", "sajt"];

/// Ссылка в тексте документа (Ин.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    pub title: String,
}

/// Разбирает строку `[> id] Заголовок`.
fn link(line: &str) -> Option<Link> {
    let rest = line.trim_start().strip_prefix("[>")?;
    let (id, title) = rest.split_once(']')?;
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    let title = title.trim();
    Some(Link {
        id: id.to_owned(),
        title: if title.is_empty() { id } else { title }.to_owned(),
    })
}

/// Текст без строк-ссылок и сами ссылки по порядку.
pub fn links(text: &str) -> (String, Vec<Link>) {
    let mut found = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        match link(line) {
            Some(l) => found.push(l),
            None => body.push(line),
        }
    }
    while body.last().is_some_and(|l| l.trim().is_empty()) {
        body.pop();
    }
    (body.join("\n"), found)
}

/// Документ из таблицы.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    /// Имя строки: `gazeta_vestnik`.
    pub id: String,
    /// Заголовок: «Вестник долины».
    pub name: String,
    /// Вид из [`KINDS`]; пусто — записка.
    pub kind: String,
    /// Шаблон текста.
    pub text: String,
}

fn text(v: &std::collections::BTreeMap<String, Value>, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_text)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Все документы проекта.
pub fn documents(data: &Data) -> Vec<Document> {
    let Some(table) = data.tables.get(DOCUMENTS) else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .map(|row| {
            let v = table.resolved(row);
            let name = text(&v, "name");
            Document {
                name: if name.is_empty() {
                    row.id.clone()
                } else {
                    name
                },
                id: row.id.clone(),
                kind: text(&v, "vid").to_lowercase(),
                text: v
                    .get("tekst")
                    .and_then(Value::as_text)
                    .unwrap_or_default()
                    .to_owned(),
            }
        })
        .collect()
}

/// Документ по имени строки.
pub fn document(data: &Data, id: &str) -> Option<Document> {
    documents(data).into_iter().find(|d| d.id == id)
}

/// Разбирает `[если ключ] текст`: (ключ, нужно ли «нет», остаток строки).
fn condition(line: &str) -> Option<(&str, bool, &str)> {
    let rest = line
        .trim_start()
        .strip_prefix("[если ")
        .or_else(|| line.trim_start().strip_prefix("[if "))?;
    let (cond, after) = rest.split_once(']')?;
    let cond = cond.trim();
    let (key, not) = match cond
        .strip_prefix("не ")
        .or_else(|| cond.strip_prefix("not "))
    {
        Some(k) => (k.trim(), true),
        None => (cond, false),
    };
    Some((key, not, after.trim_start()))
}

/// Текст документа по памяти игры: `get(ключ)` — значение ключа текстом (`None` —
/// ключа нет). Пустые строки подряд схлопываются.
pub fn render(template: &str, get: impl Fn(&str) -> Option<String>) -> String {
    let set = |key: &str| get(key).is_some_and(|v| !v.is_empty() && v != "0" && v != "нет");
    let mut out: Vec<String> = Vec::new();
    for line in template.split('\n') {
        let line = match condition(line) {
            Some((key, not, rest)) => {
                if set(key) == not {
                    continue;
                }
                rest
            }
            None => line,
        };
        let mut text = String::new();
        let mut rest = line;
        while let Some(open) = rest.find('{') {
            text.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find('}') {
                Some(close) => {
                    let key = after[..close].trim();
                    text.push_str(&get(key).unwrap_or_else(|| "0".to_owned()));
                    rest = &after[close + 1..];
                }
                None => {
                    text.push('{');
                    rest = after;
                }
            }
        }
        text.push_str(rest);
        let text = text.trim_end().to_owned();
        if text.is_empty() && out.last().is_none_or(String::is_empty) {
            continue;
        }
        out.push(text);
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.join("\n")
}

/// Проверка таблицы документов: пустой текст, неизвестный вид, незакрытое условие.
pub fn check(data: &Data) -> Vec<Problem> {
    if !data.tables.contains_key(DOCUMENTS) {
        return Vec::new();
    }
    let file = data.file(DOCUMENTS);
    let mut out = Vec::new();
    let all = documents(data);
    let ids: Vec<String> = all.iter().map(|d| d.id.clone()).collect();
    for d in all {
        if d.text.trim().is_empty() {
            out.push(Problem::error(&file, &d.id, "tekst пусто — нечего читать"));
        }
        if !d.kind.is_empty() && !KINDS.contains(&d.kind.as_str()) {
            out.push(Problem::warning(
                &file,
                &d.id,
                format!("вид «{}» не из списка: {}", d.kind, KINDS.join(", ")),
            ));
        }
        for line in d.text.split('\n') {
            let t = line.trim_start();
            if t.starts_with("[>") {
                match link(line) {
                    Some(l) if !ids.contains(&l.id) => out.push(Problem::error(
                        &file,
                        &d.id,
                        format!("ссылка на «{}» — такого документа нет", l.id),
                    )),
                    Some(_) => {}
                    None => out.push(Problem::error(
                        &file,
                        &d.id,
                        format!("«{t}»: ссылка пишется так: [> имя_документа] Заголовок"),
                    )),
                }
            }
            if (t.starts_with("[если") || t.starts_with("[if")) && condition(line).is_none() {
                out.push(Problem::error(
                    &file,
                    &d.id,
                    format!("«{t}»: условие пишется так: [если ключ] текст"),
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Заметка о пожаре печатается, только когда сарай сгорел; число подставляется.
    #[test]
    fn a_newspaper_writes_what_happened() {
        let t = "ВЕСТНИК\n\n[если mir.sgorel.сарай] Сгорел сарай!\n[если не mir.sgorel.сарай] В долине тихо.\nГроз за неделю: {dvor.grozy}";
        let calm = render(t, |_| None);
        assert_eq!(calm, "ВЕСТНИК\n\nВ долине тихо.\nГроз за неделю: 0");
        let fire = render(t, |k| match k {
            "mir.sgorel.сарай" => Some("1".into()),
            "dvor.grozy" => Some("3".into()),
            _ => None,
        });
        assert_eq!(fire, "ВЕСТНИК\n\nСгорел сарай!\nГроз за неделю: 3");
        assert_eq!(render("{незакрыто", |_| None), "{незакрыто");
    }

    #[test]
    fn link_lines_become_buttons() {
        let (body, l) = links("ФОРУМ\nТемы:\n[> tema_pozhar] Кто поджёг сарай?\n[>pravila]\n");
        assert_eq!(body, "ФОРУМ\nТемы:");
        assert_eq!(
            l,
            vec![
                Link {
                    id: "tema_pozhar".into(),
                    title: "Кто поджёг сарай?".into()
                },
                Link {
                    id: "pravila".into(),
                    title: "pravila".into()
                },
            ]
        );
        // Ссылка может стоять под условием: видна, только когда случилось.
        let t = "[если mir.sgorel.сарай] [> tema] Пожар!";
        assert!(links(&render(t, |_| None)).1.is_empty());
        assert_eq!(links(&render(t, |_| Some("1".into()))).1.len(), 1);
    }

    #[test]
    fn the_table_is_checked() {
        let table = r#"(format: "reyvec-table", version: 1, title: "Документы",
            columns: [
                (id: "name", title: "Название", kind: Text),
                (id: "vid", title: "Вид", kind: Text),
                (id: "tekst", title: "Текст", kind: Text),
            ],
            rows: [
                (id: "pusto", values: {"name": "Пусто"}),
                (id: "krivo", values: {"vid": "plakat", "tekst": "[если ключ без скобки"}),
                (id: "gazeta", values: {"vid": "gazeta", "tekst": "Новости\n[> pusto] Пусто"}),
                (id: "sajt", values: {"vid": "sajt", "tekst": "Сайт\n[> nigde] Куда-то"}),
            ])"#;
        let (data, _) = Data::from_texts(&[("dokumenty.rtable", table)]);
        let p = check(&data);
        assert!(p.iter().any(|p| p.place == "pusto"), "{p:?}");
        assert!(
            p.iter()
                .any(|p| p.place == "krivo" && p.text.contains("plakat")),
            "{p:?}"
        );
        assert!(
            p.iter()
                .any(|p| p.place == "krivo" && p.text.contains("условие")),
            "{p:?}"
        );
        assert!(!p.iter().any(|p| p.place == "gazeta"), "{p:?}");
        assert!(
            p.iter()
                .any(|p| p.place == "sajt" && p.text.contains("«nigde»")),
            "{p:?}"
        );
        assert_eq!(document(&data, "gazeta").unwrap().kind, "gazeta");
    }
}
