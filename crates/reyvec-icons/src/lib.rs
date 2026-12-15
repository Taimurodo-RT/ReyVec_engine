//! Библиотека значков ReyVec (И.14в, `docs/roadmap/interfeys.md`).
//!
//! Значки не рисуются кодом: редактор и интерфейсы игры берут их отсюда по имени.
//! Стандарт системы — [Lucide](https://lucide.dev) (лицензия ISC, часть значков — MIT
//! от Feather, `lucide/LICENSE`): 24×24, линии толщиной 2, концы скруглены. Толщину
//! линий можно менять ([`svg`], `weight`) — так у значков темы появляется «вес».
//! Вторым набором для интерфейсов игры будет Phosphor (с весами thin…bold, fill, duotone).
//!
//! Данные лежат текстом внутри программы: `lucide/icons.txt` — строка на значок,
//! `имя|<элементы SVG>`; `lucide/tags.txt` — `имя|слово,слово` для поиска;
//! `lucide/categories.txt` — категории (по-русски их сводит [`CATEGORY_LIST`]). Файлы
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
const CATEGORIES: &str = include_str!("../lucide/categories.txt");
const RU: &str = include_str!("../ru.txt");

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

fn categories_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| table(CATEGORIES))
}

/// Категория значков по-русски (Зн.1): одна на оба набора. `lucide` и `phosphor` —
/// названия категорий в исходниках наборов (`lucide/categories.txt`,
/// `icons/phosphor/categories.txt` на полке), пусто — у набора такой нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Category {
    /// Как называется в окне выбора.
    pub name: &'static str,
    /// Категории Lucide, которые сюда входят.
    pub lucide: &'static [&'static str],
    /// Категории Phosphor, которые сюда входят.
    pub phosphor: &'static [&'static str],
}

const fn cat(
    name: &'static str,
    lucide: &'static [&'static str],
    phosphor: &'static [&'static str],
) -> Category {
    Category {
        name,
        lucide,
        phosphor,
    }
}

/// Все категории по алфавиту; «Игры» первой — движок для игр.
pub const CATEGORY_LIST: &[Category] = &[
    cat("Игры", &["gaming"], &["games"]),
    cat("Безопасность", &["security"], &[]),
    cat("Бренды", &[], &["brands"]),
    cat("Буквы и цифры", &["letters-digits"], &[]),
    cat("Время", &["time"], &[]),
    cat("Графики", &["charts"], &[]),
    cat("Деньги", &["finance"], &["finances"]),
    cat("Дизайн", &["design"], &["design"]),
    cat("Дом", &["home"], &[]),
    cat("Доставка", &["logistics"], &[]),
    cat("Доступность", &["accessibility"], &[]),
    cat("Еда и напитки", &["food-beverage"], &[]),
    cat("Животные", &["animals"], &[]),
    cat("Здания", &["buildings"], &[]),
    cat("ИИ", &["ai"], &[]),
    cat("Инструменты", &["tools"], &[]),
    cat("Курсоры", &["cursors"], &[]),
    cat("Люди", &["people"], &["people"]),
    cat("Математика", &["math"], &[]),
    cat("Медиа", &["multimedia"], &["media"]),
    cat("Медицина", &["medical"], &["health & wellness"]),
    cat("Навигация", &["navigation"], &[]),
    cat("Наука", &["science"], &[]),
    cat("Общение", &["communication"], &["communications"]),
    cat("Офис", &[], &["office"]),
    cat("Погода", &["weather"], &["weather"]),
    cat("Почта", &["mail"], &[]),
    cat("Предметы", &[], &["objects"]),
    cat("Природа", &["nature"], &["nature"]),
    cat("Путешествия", &["travel"], &["maps & travel"]),
    cat("Раскладка", &["layout"], &[]),
    cat(
        "Разработка",
        &["development"],
        &["technology & development"],
    ),
    cat("Связь", &["connectivity"], &[]),
    cat("Система", &[], &["system"]),
    cat("Соцсети", &["social"], &[]),
    cat("Спорт", &["sports"], &[]),
    cat("Стрелки", &["arrows"], &["arrows"]),
    cat("Текст", &["text"], &["editor"]),
    cat("Транспорт", &["transportation"], &[]),
    cat("Уведомления", &["notifications"], &[]),
    cat("Устройства", &["devices"], &[]),
    cat("Учёба", &["education"], &[]),
    cat("Учётная запись", &["account"], &[]),
    cat("Файлы", &["files"], &[]),
    cat("Фигуры", &["shapes"], &[]),
    cat("Фото", &["photography"], &[]),
    cat("Покупки", &["shopping"], &["commerce"]),
    cat("Экология", &["sustainability"], &[]),
    cat("Эмодзи", &["emoji"], &[]),
];

/// Русские слова поиска (Зн.2): `ru.txt` — `слово,слово|english,english`, общий для
/// обоих наборов. Набранное по-русски ищется по английским словам строки.
type RuRow = (Vec<&'static str>, Vec<&'static str>);

fn ru_table() -> &'static [RuRow] {
    static T: OnceLock<Vec<RuRow>> = OnceLock::new();
    T.get_or_init(|| {
        RU.lines()
            .filter_map(|l| l.split_once('|'))
            .map(|(ru, en)| (ru.split(',').collect(), en.split(',').collect()))
            .collect()
    })
}

/// Набрано по-русски (есть кириллица).
pub fn is_russian(query: &str) -> bool {
    query
        .chars()
        .any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'))
}

fn ru_norm(s: &str) -> String {
    s.trim().to_lowercase().replace('ё', "е")
}

/// Русское слово `key` подходит к набранному `q`: начинается с него, или набранное —
/// то же слово с другим окончанием («мечи» → «меч»).
fn ru_fits(key: &str, q: &str) -> bool {
    let key = ru_norm(key);
    key.starts_with(q) || (key.chars().count() >= 3 && q.starts_with(&key))
}

/// Английские слова для набранного по-русски.
pub fn ru_terms(query: &str) -> Vec<&'static str> {
    let q = ru_norm(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&'static str> = Vec::new();
    for (ru, en) in ru_table() {
        if ru.iter().any(|k| ru_fits(k, &q)) {
            for e in en {
                if !out.contains(e) {
                    out.push(e);
                }
            }
        }
    }
    out
}

/// Категории, чьё русское имя подходит к набранному.
pub fn ru_categories(query: &str) -> Vec<&'static Category> {
    let q = ru_norm(query);
    if q.is_empty() {
        return Vec::new();
    }
    CATEGORY_LIST
        .iter()
        .filter(|c| ru_norm(c.name).split(' ').any(|w| ru_fits(w, &q)))
        .collect()
}

/// Насколько значок подходит к английским словам: 0 — слово и есть имя или часть
/// имени, 1 — среди слов значка; `None` — не подходит.
fn term_rank<'a>(
    name: &str,
    mut words: impl Iterator<Item = &'a str>,
    terms: &[&str],
) -> Option<u8> {
    let in_name = terms.iter().any(|t| {
        name == *t || name.starts_with(&format!("{t}-")) || name.split('-').any(|p| p == *t)
    });
    if in_name {
        return Some(0);
    }
    words.any(|w| terms.contains(&w)).then_some(1)
}

/// Поиск по-русски среди `names`: по словам `ru.txt`, потом по категории.
fn search_ru<'a>(
    query: &str,
    names: impl Iterator<Item = &'a str>,
    words: impl Fn(&str) -> Vec<&'a str>,
    in_cat: impl Fn(&str, &Category) -> bool,
) -> Vec<&'a str> {
    let terms = ru_terms(query);
    let cats = ru_categories(query);
    let mut found: Vec<(u8, usize, &'a str)> = names
        .filter_map(|n| {
            let rank = term_rank(n, words(n).into_iter(), &terms)
                .or_else(|| cats.iter().any(|c| in_cat(n, c)).then_some(2))?;
            Some((rank, n.len(), n))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, _, n)| n).collect()
}

/// Значок Lucide `name` входит в категорию `c`.
pub fn in_category(name: &str, c: &Category) -> bool {
    categories_table()
        .get(bare(name))
        .is_some_and(|cs| cs.split(',').any(|x| c.lucide.contains(&x)))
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
    if is_russian(query) {
        let mut out = search_ru(query, names(), |n| words(n).collect(), in_category);
        out.truncate(limit);
        return out;
    }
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

/// Phosphor (И.14в2б) — второй набор для интерфейсов игры, имена с приставкой `ph:`.
///
/// Он в шесть раз больше Lucide (1512 значков × 6 весов, около 4 МБ текста), поэтому не
/// вшит в программу, а лежит на полке движка: `engine-content/icons/phosphor/<вес>.txt`
/// (строка на значок, `имя|<элементы SVG 256×256>`), `tags.txt` — слова для поиска,
/// `categories.txt` — категории (пакет `@phosphor-icons/core`, поле `categories`),
/// `LICENSE` — MIT. Папку полки даёт вызывающий (`reyvec_files::engine_root`), так
/// крейт остаётся без зависимостей. Файл веса читается один раз, при первом значке.
pub mod phosphor {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    /// Версия Phosphor, из которой собраны файлы полки.
    pub const VERSION: &str = "2.1.1";
    /// Приставка имени: `ph:sword`.
    pub const PREFIX: &str = "ph:";
    /// Веса Phosphor: линии от тонких к толстым, потом залитый и двухцветный.
    pub const WEIGHTS: [&str; 6] = ["thin", "light", "regular", "bold", "fill", "duotone"];
    /// Папка набора от корня полки.
    pub const FOLDER: &str = "icons/phosphor";

    type Table = HashMap<String, String>;

    /// Прочитанные файлы полки: (папка, файл) → таблица (`None` — файла нет).
    fn tables() -> &'static Mutex<HashMap<PathBuf, Option<&'static Table>>> {
        static T: OnceLock<Mutex<HashMap<PathBuf, Option<&'static Table>>>> = OnceLock::new();
        T.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn table(shelf: &Path, file: &str) -> Option<&'static Table> {
        let path = shelf.join(FOLDER).join(file);
        let mut all = tables().lock().unwrap_or_else(|e| e.into_inner());
        *all.entry(path.clone()).or_insert_with(|| {
            let text = std::fs::read_to_string(&path).ok()?;
            let t: Table = text
                .lines()
                .filter_map(|l| l.split_once('|'))
                .map(|(n, b)| (n.to_owned(), b.to_owned()))
                .collect();
            // Таблица живёт до конца программы: значки нужны всё время.
            Some(&*Box::leak(Box::new(t)))
        })
    }

    /// Вес Phosphor по толщине линий Lucide (`.weight(1.5)` → light) или слову.
    pub fn weight_name(weight: f32) -> &'static str {
        match weight {
            w if w >= 10.5 => "duotone",
            w if w >= 9.5 => "fill",
            w if w <= 0.0 => "regular",
            w if w < 1.25 => "thin",
            w if w < 1.75 => "light",
            w if w < 2.25 => "regular",
            _ => "bold",
        }
    }

    /// Имя без `ph:`; `None` — не значок Phosphor.
    pub fn bare(name: &str) -> Option<&str> {
        name.strip_prefix(PREFIX)
    }

    /// Есть значок `name` (без приставки) на полке `shelf`.
    pub fn has(shelf: &Path, name: &str) -> bool {
        table(shelf, "regular.txt").is_some_and(|t| t.contains_key(name))
    }

    /// Значок `name` (без приставки) веса `weight` как SVG 256×256 цвета `color`.
    /// `None` — нет полки или значка.
    pub fn svg(shelf: &Path, name: &str, weight: &str, color: &str) -> Option<String> {
        let body = table(shelf, &format!("{weight}.txt"))?.get(name)?;
        Some(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"256\" height=\"256\" viewBox=\"0 0 256 256\" fill=\"{color}\">{body}</svg>"
        ))
    }

    /// Слова для поиска значка `name` (без приставки).
    pub fn words(shelf: &Path, name: &str) -> Vec<String> {
        table(shelf, "tags.txt")
            .and_then(|t| t.get(name))
            .map_or(Vec::new(), |t| {
                t.split(',')
                    .filter(|w| !w.is_empty() && !w.starts_with('*'))
                    .map(str::to_owned)
                    .collect()
            })
    }

    /// Значок `name` (без приставки) входит в категорию `c` (нет полки — нет).
    pub fn in_category(shelf: &Path, name: &str, c: &super::Category) -> bool {
        table(shelf, "categories.txt")
            .and_then(|t| t.get(name))
            .is_some_and(|cs| cs.split(',').any(|x| c.phosphor.contains(&x)))
    }

    /// Значки, у которых в имени или словах есть `query`: сначала по имени.
    pub fn search(shelf: &Path, query: &str, limit: usize) -> Vec<String> {
        let Some(tags) = table(shelf, "tags.txt") else {
            return Vec::new();
        };
        if super::is_russian(query) {
            let mut names: Vec<&str> = tags.keys().map(String::as_str).collect();
            names.sort();
            let words = |n: &str| tags.get(n).map_or(Vec::new(), |t| t.split(',').collect());
            let in_cat = |n: &str, c: &super::Category| in_category(shelf, n, c);
            let mut out: Vec<String> = super::search_ru(query, names.into_iter(), words, in_cat)
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.truncate(limit);
            return out;
        }
        let q = query.trim().to_lowercase();
        let mut names: Vec<&String> = tags.keys().collect();
        names.sort();
        let mut by_name: Vec<&String> = names.iter().copied().filter(|n| n.contains(&q)).collect();
        by_name.sort_by_key(|n| (!n.starts_with(&q), n.len()));
        let by_word = names
            .iter()
            .copied()
            .filter(|n| !n.contains(&q) && tags[*n].split(',').any(|w| w.contains(&q)));
        by_name
            .into_iter()
            .chain(by_word)
            .take(limit)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_words_find_icons() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        let first = |q: &str| search(q, 5);
        assert!(first("меч").contains(&"sword"), "{:?}", first("меч"));
        assert!(first("мечи").contains(&"sword"), "другое окончание");
        // Проверка Д.2: у блендера есть слово blade («лезвие») — к мечам он не относится.
        assert!(
            !search("меч", 50).iter().any(|n| n.contains("blender")),
            "{:?}",
            search("меч", 50)
        );
        assert!(
            !phosphor::search(&shelf, "меч", 50)
                .iter()
                .any(|n| n.contains("blender"))
        );
        assert!(search("сердце", 10).contains(&"heart"));
        assert!(search("Настройки", 10).contains(&"settings"));
        assert!(search("монет", 10).iter().any(|n| n.contains("coin")));
        // Имя категории: «погода» — значки категории тоже.
        assert!(search("погода", 400).contains(&"cloud-sun-rain"));
        assert!(phosphor::search(&shelf, "меч", 10).contains(&"sword".to_owned()));
        // Каждая строка словаря что-то находит.
        for (ru, en) in ru_table() {
            let hits = names()
                .filter(|n| term_rank(n, words(n), en).is_some())
                .count();
            assert!(hits > 0, "«{}» ничего не находит", ru.join(","));
        }
    }

    #[test]
    fn every_category_has_icons_and_every_source_category_is_used() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        for c in CATEGORY_LIST {
            let lucide = names().filter(|n| in_category(n, c)).count();
            let ph = phosphor::search(&shelf, "", 5000)
                .iter()
                .filter(|n| phosphor::in_category(&shelf, n, c))
                .count();
            assert!(lucide + ph > 0, "пустая категория «{}»", c.name);
            assert_eq!(lucide > 0, !c.lucide.is_empty(), "{}", c.name);
            assert_eq!(ph > 0, !c.phosphor.is_empty(), "{}", c.name);
        }
        // Каждая категория исходников попала в какую-то нашу.
        let used = |x: &str, ph: bool| {
            CATEGORY_LIST
                .iter()
                .any(|c| if ph { c.phosphor } else { c.lucide }.contains(&x))
        };
        for cs in CATEGORIES
            .lines()
            .filter_map(|l| l.split_once('|'))
            .map(|(_, c)| c)
        {
            for x in cs.split(',') {
                assert!(used(x, false), "категория Lucide «{x}» без русской");
            }
        }
        let text = std::fs::read_to_string(shelf.join("icons/phosphor/categories.txt")).unwrap();
        for cs in text
            .lines()
            .filter_map(|l| l.split_once('|'))
            .map(|(_, c)| c)
        {
            for x in cs.split(',').filter(|x| !x.is_empty()) {
                assert!(used(x, true), "категория Phosphor «{x}» без русской");
            }
        }
        assert!(in_category("heart", &CATEGORY_LIST[0]));
        assert!(phosphor::in_category(&shelf, "sword", &CATEGORY_LIST[0]));
    }

    #[test]
    fn phosphor_is_read_from_the_shelf() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        assert!(phosphor::has(&shelf, "sword") && !phosphor::has(&shelf, "no-such"));
        for w in phosphor::WEIGHTS {
            let s = phosphor::svg(&shelf, "sword", w, "#FFFFFF").unwrap();
            assert!(s.starts_with("<svg") && s.contains("<path"), "{w}");
        }
        assert_eq!(phosphor::weight_name(1.0), "thin");
        assert_eq!(phosphor::weight_name(2.0), "regular");
        assert_eq!(phosphor::weight_name(2.5), "bold");
        assert_eq!(phosphor::weight_name(10.0), "fill");
        assert_eq!(phosphor::search(&shelf, "sword", 3)[0], "sword");
        assert!(phosphor::search(&shelf, "dagger", 50).contains(&"sword".to_owned()));
        // Без полки — просто нет значков.
        assert!(phosphor::svg(std::path::Path::new("/нет"), "sword", "regular", "red").is_none());
    }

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
