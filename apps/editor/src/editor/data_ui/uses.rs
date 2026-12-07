//! Кто ещё пользуется строкой таблицы (Д.6), кроме других таблиц: скрипты
//! (`data.<таблица>.<строка>` в `.luau`) и персонажи «Сюжета» (ссылки в их блоках).
//!
//! Ссылки на файлы проекта собирает указатель каркаса (`refs.rs`, К.4б); строки таблиц
//! он не знает, поэтому их ищет вкладка сама — вместе с именами сюжета, раз в 3 с.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use reyvec_data::{Column, Data, Kind, Value};

use super::super::link::Link;

/// Одно место, где строка используется.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Use {
    /// Подпись для людей: «scenes/scripts/ruda.luau:18», «персонаж kuznec · Торговля».
    pub label: String,
    pub link: Link,
}

/// (таблица, строка) → где используется.
#[derive(Clone, Debug, Default)]
pub(super) struct Uses {
    rows: BTreeMap<(String, String), Vec<Use>>,
}

impl Uses {
    pub fn of(&self, table: &str, row: &str) -> &[Use] {
        self.rows
            .get(&(table.to_string(), row.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    fn push(&mut self, table: &str, row: &str, u: Use) {
        self.rows
            .entry((table.to_string(), row.to_string()))
            .or_default()
            .push(u);
    }
}

/// Собрать места: скрипты из `files` (пути от проекта) и блоки персонажей.
pub(super) fn build(
    root: Option<&Path>,
    files: &[String],
    data: &Data,
    story: &reyvec_story::Story,
) -> Uses {
    let mut uses = Uses::default();
    let Some(root) = root else {
        return uses;
    };
    for rel in files.iter().filter(|f| f.ends_with(".luau")) {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        for (line, table, row) in script_refs(&text) {
            if data
                .tables
                .get(&table)
                .is_some_and(|t| t.row(&row).is_some())
            {
                uses.push(
                    &table,
                    &row,
                    Use {
                        label: format!("{rel}:{line}"),
                        link: Link::line(root.join(rel), line),
                    },
                );
            }
        }
    }
    for (cid, ch) in &story.characters {
        // Файл персонажа: новое окончание `.rchar`, у старого проекта — ещё `.ron`.
        let dir = root.join("story/characters");
        let new = dir.join(format!("{cid}.{}", super::super::ext::CHARACTER));
        let old = dir.join(format!("{cid}.ron"));
        let file: PathBuf = if !new.exists() && old.exists() {
            old
        } else {
            new
        };
        for (kind, values) in &ch.blocks {
            let Some(t) = data.tables.get(kind) else {
                continue;
            };
            let title = if t.title.is_empty() { kind } else { &t.title };
            let title = title.strip_prefix("Блок: ").unwrap_or(title);
            walk(&t.columns, values, &mut |table, row| {
                uses.push(
                    table,
                    row,
                    Use {
                        label: format!("персонаж {cid} · {title}"),
                        link: Link::file(file.clone()),
                    },
                );
            });
        }
    }
    for list in uses.rows.values_mut() {
        list.dedup();
    }
    uses
}

/// Значения столбцов-ссылок в блоке (и во вложенных списках): (таблица, строка).
fn walk(cols: &[Column], values: &BTreeMap<String, Value>, found: &mut dyn FnMut(&str, &str)) {
    for c in cols {
        match (&c.kind, values.get(&c.id)) {
            (Kind::Ref(t), Some(Value::Text(v))) if !v.is_empty() => found(t, v),
            (Kind::Refs(t), Some(Value::Text(v))) => {
                for id in reyvec_data::split_refs(v) {
                    found(t, id);
                }
            }
            (Kind::List(inner), Some(Value::List(items))) => {
                for item in items {
                    walk(inner, item, found);
                }
            }
            _ => {}
        }
    }
}

/// `data.<таблица>.<строка>` в тексте скрипта: (строка файла с 1, таблица, строка).
/// Комментарии `--` и текст в кавычках не считаются.
fn script_refs(text: &str) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let code = strip_line(line);
        let bytes = code.as_bytes();
        let mut from = 0;
        while let Some(at) = code[from..].find("data.").map(|i| i + from) {
            from = at + 5;
            let before_ok = at == 0 || {
                let b = bytes[at - 1];
                !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
            };
            if !before_ok {
                continue;
            }
            let rest = &code[at + 5..];
            let ident = |s: &str| -> usize {
                s.bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                    .count()
            };
            let t_len = ident(rest);
            if t_len == 0 || rest.as_bytes().get(t_len) != Some(&b'.') {
                continue;
            }
            let after = &rest[t_len + 1..];
            let r_len = ident(after);
            if r_len > 0 {
                out.push((n + 1, rest[..t_len].to_string(), after[..r_len].to_string()));
            }
        }
    }
    out
}

/// Строка без комментария и без текста в кавычках (кавычки заменены пробелами).
fn strip_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
                out.push(' ');
            }
            None => {
                if c == '-' && chars.peek() == Some(&'-') {
                    break;
                }
                if c == '"' || c == '\'' {
                    quote = Some(c);
                    out.push(' ');
                } else {
                    out.push(c);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_refs_skip_comments_strings_and_longer_names() {
        let text = "local r = data.predmety.ruda.cena\n\
                    -- data.eda.yabloko в комментарии\n\
                    print(\"data.eda.hleb\") x = mydata.eda.pirog\n\
                    y = data.eda.pirog -- и ещё data.eda.hleb\n\
                    z = data.eda";
        assert_eq!(
            script_refs(text),
            [
                (1, "predmety".to_string(), "ruda".to_string()),
                (4, "eda".to_string(), "pirog".to_string()),
            ]
        );
    }

    /// На проекте движка: скрипт руды берёт `data.predmety.ruda`, кузнец торгует ножом.
    #[test]
    fn engine_project_uses_are_found() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (data, _) = Data::load_dir(&root.join("data"));
        let (story, _) = reyvec_story::Story::load_dir(&root.join("story"));
        let files = super::super::files::scan(&root);
        let uses = build(Some(&root), &files, &data, &story);
        let ruda: Vec<&str> = uses
            .of("predmety", "ruda")
            .iter()
            .map(|u| u.label.as_str())
            .collect();
        assert!(
            ruda.iter()
                .any(|l| l.starts_with("scenes/scripts/ruda.luau:")),
            "{ruda:?}"
        );
        let nozh: Vec<&str> = uses
            .of("predmety", "nozh")
            .iter()
            .map(|u| u.label.as_str())
            .collect();
        assert_eq!(nozh, ["персонаж kuznec · Торговля"]);
        let to = &uses.of("predmety", "nozh")[0].link.file;
        assert!(to.is_file(), "ссылка ведёт на файл персонажа: {to:?}");
        assert!(uses.of("predmety", "net").is_empty());
    }
}
