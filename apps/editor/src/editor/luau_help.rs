//! Подсказки при наборе Luau (ЛБ.4): что ждёт функция движка, пока пишешь её скобки, и
//! поиск возможностей по-русски («откр» → `scene.open`).
//!
//! Всё берётся из каталога возможностей (ЛА.1): новая функция движка подсказывается сама.

use super::luau_text::{FUNC_TABLES, Tok, tokens};
use reyvec_app::for_editor::catalog::{self, Cap};

/// Вызов функции движка вокруг курсора: `scene.open("door"|`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Call {
    /// Как пишется: `scene.open`, `wait`.
    pub name: String,
    /// Имена аргументов из каталога: `["name", "fast?"]`.
    pub args: Vec<String>,
    /// Какой аргумент сейчас набирается (с 0).
    pub arg: usize,
    pub title: &'static str,
    pub about: &'static str,
}

/// Самое большее, на сколько байт назад искать открытую скобку.
const LOOK_BACK: usize = 2000;

/// Функция движка, в скобках которой стоит курсор.
pub(crate) fn call_at(text: &str, cursor: usize) -> Option<Call> {
    let cursor = cursor.min(text.len());
    let from = text.floor_char_boundary(cursor.saturating_sub(LOOK_BACK));
    let toks: Vec<_> = tokens(&text[from..cursor])
        .into_iter()
        .map(|(r, t)| (r.start + from..r.end + from, t))
        .collect();
    // Назад до открытой скобки, считая запятые на её уровне.
    let mut depth = 0usize;
    let mut commas = 0;
    let mut open = None;
    for (i, (r, t)) in toks.iter().enumerate().rev() {
        if *t != Tok::Punct {
            continue;
        }
        match &text[r.clone()] {
            ")" | "]" | "}" => depth += 1,
            "(" if depth == 0 => {
                open = Some(i);
                break;
            }
            "[" | "{" if depth == 0 => return None,
            "(" | "[" | "{" => depth -= 1,
            "," if depth == 0 => commas += 1,
            _ => {}
        }
    }
    // Перед скобкой: имя, а перед ним, может быть, `таблица.`.
    let before: Vec<_> = toks[..open?]
        .iter()
        .rev()
        .filter(|(_, t)| *t != Tok::Space)
        .take(3)
        .map(|(r, t)| (&text[r.clone()], *t))
        .collect();
    let (name, _) = *before.first()?;
    let path = match (before.get(1), before.get(2)) {
        (Some((".", _)), Some((base, _))) if FUNC_TABLES.contains(base) => {
            format!("{base}.{name}")
        }
        (Some((".", _)), _) | (Some((":", _)), _) => return None,
        _ => name.to_owned(),
    };
    let cap = catalog::find(&path).filter(|c| c.kind == catalog::Kind::Function)?;
    Some(Call {
        name: path,
        args: args_of(cap),
        arg: commas,
        title: cap.title,
        about: cap.about,
    })
}

/// Имена аргументов из записи каталога `(name, fast?)`.
fn args_of(cap: &Cap) -> Vec<String> {
    let inner = cap
        .args
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')');
    inner
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Где искать по-русски: таблица и её возможности.
fn russian_sources() -> Vec<(&'static str, &'static [Cap])> {
    let mut out: Vec<(&'static str, &'static [Cap])> = vec![
        ("me", catalog::ME),
        ("hero", catalog::HERO),
        ("", catalog::GLOBAL),
    ];
    for t in FUNC_TABLES {
        if let Some(s) = catalog::section(t) {
            out.push((t, s.caps));
        }
    }
    out
}

/// Русские буквы перед курсором (≥ 2): поиск возможности по названию. Возвращает, откуда
/// заменить, что набрано, и что вставить: `scene.open` (а после `scene.` — просто `open`).
pub(crate) fn russian_complete(text: &str, cursor: usize) -> Option<(usize, String, Vec<String>)> {
    let before = text.get(..cursor)?;
    let start = before
        .char_indices()
        .rev()
        .find(|&(_, c)| !is_russian(c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let typed = &before[start..];
    if typed.chars().count() < 2 || inside_text(text, start) {
        return None;
    }
    // После `scene.` ищем только в ней и вставляем одно имя.
    let base = before[..start].strip_suffix('.').map(|b| {
        let s = b
            .char_indices()
            .rev()
            .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |(i, c)| i + c.len_utf8());
        &b[s..]
    });
    let want = typed.to_lowercase();
    let mut found = Vec::new();
    for (table, caps) in russian_sources() {
        if base.is_some_and(|b| b != table) || (base.is_some() && table.is_empty()) {
            continue;
        }
        for c in caps {
            if !matches(c, &want) {
                continue;
            }
            let item = match (base, table) {
                (Some(_), _) | (None, "") => c.name.to_owned(),
                (None, t) => format!("{t}.{}", c.name),
            };
            if !found.contains(&item) {
                found.push(item);
            }
        }
    }
    (!found.is_empty()).then(|| (start, typed.to_owned(), found))
}

/// Название или описание содержит слово, которое начинается с набранного.
fn matches(c: &Cap, want: &str) -> bool {
    let words = |s: &str| {
        s.to_lowercase()
            .split(|ch: char| !ch.is_alphanumeric())
            .any(|w| w.starts_with(want))
    };
    words(c.title) || words(c.about)
}

fn is_russian(c: char) -> bool {
    matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}

/// Курсор внутри строки или комментария (там русские буквы — просто текст).
fn inside_text(text: &str, at: usize) -> bool {
    tokens(text)
        .into_iter()
        .any(|(r, t)| matches!(t, Tok::Str | Tok::Comment) && r.start < at && at <= r.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(text: &str) -> Option<Call> {
        call_at(text, text.len())
    }

    #[test]
    fn call_follows_brackets_and_commas() {
        let c = call("scene.open(").expect("scene.open");
        assert_eq!(c.name, "scene.open");
        assert_eq!(c.arg, 0);
        assert!(!c.args.is_empty());
        // Вторая запятая на уровне скобки, вложенные скобки и таблицы не считаются.
        let c = call("  scene.open(\"a\", f(1, 2), {x = 1, y = 2}, ").expect("вызов");
        assert_eq!(c.arg, 3);
        // Внутри строки аргумента — тоже подсказка.
        assert_eq!(call("scene.open(\"do").map(|c| c.arg), Some(0));
        // Скобка закрыта — подсказки нет; своя функция — нет; метод — нет.
        assert!(call("scene.open(\"a\") ").is_none());
        assert!(call("my_func(").is_none());
        assert!(call("me:open(").is_none());
        assert!(call("t = { scene.open").is_none());
        // Глобальная функция каталога.
        assert_eq!(call("wait(").map(|c| c.name), Some("wait".to_owned()));
    }

    #[test]
    fn every_catalog_function_gets_a_hint() {
        for t in FUNC_TABLES {
            for c in catalog::section(t).expect("раздел").caps {
                if c.kind != catalog::Kind::Function {
                    continue;
                }
                let text = format!("{t}.{}(", c.name);
                let got = call(&text).unwrap_or_else(|| panic!("{text}"));
                assert_eq!(got.args.len(), args_of(c).len());
            }
        }
    }

    #[test]
    fn russian_search_finds_by_title() {
        let (at, typed, items) = russian_complete("  откр", 8 + 2).expect("найдено");
        assert_eq!((at, typed.as_str()), (2, "откр"));
        assert!(items.contains(&"scene.open".to_owned()), "{items:?}");
        // После `scene.` — только её имена, без приставки.
        let text = "scene.откр";
        let (_, _, items) = russian_complete(text, text.len()).expect("найдено");
        assert!(items.contains(&"open".to_owned()), "{items:?}");
        assert!(items.iter().all(|i| !i.contains('.')), "{items:?}");
        // В строке и в комментарии — просто текст.
        let text = "print(\"откр";
        assert!(russian_complete(text, text.len()).is_none());
        let text = "-- откр";
        assert!(russian_complete(text, text.len()).is_none());
        // Одна буква — рано.
        assert!(russian_complete("о", "о".len()).is_none());
    }
}
