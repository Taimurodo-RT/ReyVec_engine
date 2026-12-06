//! Библиотека значков ReyVec (И.14в, `docs/roadmap/interfeys.md`).
//!
//! Значки не рисуются кодом: редактор и интерфейсы игры берут их отсюда по имени.
//! Стандарт системы — [Lucide](https://lucide.dev) (лицензия ISC, часть значков — MIT
//! от Feather, `lucide/LICENSE`): 24×24, линии толщиной 2, концы скруглены. Толщину
//! линий можно менять ([`svg`], `weight`) — так у значков темы появляется «вес».
//! Вторым набором для интерфейсов игры будет Phosphor (с весами thin…bold, fill, duotone).
//!
//! Данные лежат текстом внутри программы: `lucide/icons.txt` — строка на значок,
//! `имя|<элементы SVG>`; `lucide/tags.txt` — `имя|слово,слово` для поиска. Оба файла
//! собраны из пакета `lucide-static` (версия в [`LUCIDE_VERSION`]); обновить — тем же
//! способом, что в `lucide/README.md`.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Версия Lucide, из которой собраны значки.
pub const LUCIDE_VERSION: &str = "1.88.0";
/// Толщина линий Lucide по умолчанию (в клетках 24×24).
pub const DEFAULT_WEIGHT: f32 = 2.0;

const ICONS: &str = include_str!("../lucide/icons.txt");
const TAGS: &str = include_str!("../lucide/tags.txt");

fn table(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines().filter_map(|l| l.split_once('|')).collect()
}

fn icons() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(ICONS))
}

fn tags() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(TAGS))
}

/// Имя без приставки набора: `lucide:settings` и `settings` — один значок.
fn bare(name: &str) -> &str {
    name.strip_prefix("lucide:").unwrap_or(name)
}

/// Есть такой значок.
pub fn has(name: &str) -> bool {
    icons().contains_key(bare(name))
}

/// Все имена значков по алфавиту.
pub fn names() -> impl Iterator<Item = &'static str> {
    ICONS
        .lines()
        .filter_map(|l| l.split_once('|').map(|(n, _)| n))
}

/// Слова для поиска значка (англ.): «settings» → cog, edit, gear, preferences…
pub fn words(name: &str) -> impl Iterator<Item = &'static str> {
    tags()
        .get(bare(name))
        .copied()
        .unwrap_or("")
        .split(',')
        .filter(|w| !w.is_empty())
}

/// Значки, у которых в имени или словах есть `query` (без учёта регистра): сначала
/// совпадения по имени, потом по словам; не больше `limit`.
pub fn search(query: &str, limit: usize) -> Vec<&'static str> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return names().take(limit).collect();
    }
    let mut by_name: Vec<&'static str> = names().filter(|n| n.contains(&q)).collect();
    by_name.sort_by_key(|n| (!n.starts_with(&q), n.len()));
    let by_word = names().filter(|n| !n.contains(&q) && words(n).any(|w| w.contains(&q)));
    by_name.into_iter().chain(by_word).take(limit).collect()
}

/// Значок `name` как SVG 24×24: линии цвета `color` (`#RRGGBB`, `currentColor`…)
/// толщиной `weight` (у Lucide по умолчанию [`DEFAULT_WEIGHT`]). `None` — нет такого.
pub fn svg(name: &str, weight: f32, color: &str) -> Option<String> {
    let body = icons().get(bare(name))?;
    let weight = if weight.is_finite() && weight > 0.0 {
        weight
    } else {
        DEFAULT_WEIGHT
    };
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" \
         fill=\"none\" stroke=\"{color}\" stroke-width=\"{weight}\" stroke-linecap=\"round\" \
         stroke-linejoin=\"round\">{body}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_there_and_whole() {
        assert!(names().count() > 2000);
        assert!(has("settings") && has("lucide:settings") && !has("no-such-icon"));
        let s = svg("settings", 1.5, "#FFFFFF").unwrap();
        assert!(s.starts_with("<svg") && s.ends_with("</svg>"));
        assert!(s.contains("stroke-width=\"1.5\"") && s.contains("<circle"));
        // Плохая толщина — обычная.
        assert!(
            svg("x", f32::NAN, "red")
                .unwrap()
                .contains("stroke-width=\"2\"")
        );
        // Каждая строка — имя и хотя бы один элемент.
        for l in ICONS.lines() {
            let (n, body) = l.split_once('|').unwrap();
            assert!(
                !n.is_empty() && body.starts_with('<') && body.ends_with("/>"),
                "{l}"
            );
        }
    }

    #[test]
    fn search_by_name_then_words() {
        let found = search("gear", 50);
        assert!(found.contains(&"settings"), "{found:?}");
        let found = search("trash", 5);
        assert_eq!(found.first(), Some(&"trash"));
        assert_eq!(search("", 3).len(), 3);
    }
}
