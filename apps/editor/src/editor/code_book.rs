//! Слово каталога для вставки в код (ЛК.5). Сами слова показывает библиотека справа от
//! кода (`logic_library.rs`, ЛН.2): их перетаскивают в код или вставляют двойным
//! щелчком у курсора.

use super::luau_text::Hint;
#[cfg(test)]
use super::luau_text::{FUNC_TABLES, HERO, ME};

/// Что вставить в код: текст и где после него встанет курсор (символов от начала вставки).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snippet {
    pub(crate) text: String,
    pub(crate) caret: usize,
}

impl Snippet {
    /// Поле `me.x` — как есть; функция `scene.open(…)` — со скобками, курсор в них.
    pub(crate) fn of(table: &str, cap: &Hint, func: bool) -> Self {
        if func {
            let text = format!("{table}.{}()", cap.name);
            let empty = cap.args.trim().trim_matches(['(', ')']).trim().is_empty();
            let caret = text.chars().count() - usize::from(!empty);
            Self { text, caret }
        } else {
            let text = format!("{table}.{}", cap.name);
            Self {
                caret: text.chars().count(),
                text,
            }
        }
    }
}

/// Сколько слов было в справочнике (поля me, hero и функции таблиц): библиотека справа
/// показывает столько же.
#[cfg(test)]
pub(crate) fn count() -> usize {
    ME.len()
        + HERO.len()
        + FUNC_TABLES
            .iter()
            .filter_map(|t| super::luau_text::funcs_of(t))
            .map(<[Hint]>::len)
            .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_put_caret_inside_brackets() {
        let open = super::super::luau_text::funcs_of("scene")
            .unwrap()
            .iter()
            .find(|f| !f.args.trim_matches(['(', ')']).is_empty())
            .unwrap();
        let s = Snippet::of("scene", open, true);
        assert!(s.text.ends_with("()"));
        assert_eq!(s.caret, s.text.chars().count() - 1, "курсор между скобок");
        let x = ME.iter().find(|c| c.name == "x").unwrap();
        let s = Snippet::of("me", x, false);
        assert_eq!(s.text, "me.x");
        assert_eq!(s.caret, 4);
    }
}
