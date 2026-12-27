//! Библиотека значков ReyVec (И.14в, `docs/roadmap/interfeys.md`).
//!
//! Значки не рисуются кодом: редактор и интерфейсы игры берут их отсюда по имени.
//! Стандарт системы — [Lucide](https://lucide.dev) (лицензия ISC, часть значков — MIT
//! от Feather, `lucide/LICENSE`): 24×24, линии толщиной 2, концы скруглены. Толщину
//! линий можно менять ([`svg`], `weight`) — так у значков темы появляется «вес».
//! Второй набор для интерфейсов игры — [`phosphor`] (`ph:`, веса thin…bold, fill, duotone),
//! третий — игровые силуэты [`game_icons`] (`gi:`, game-icons.net, CC BY 3.0). Значок
//! любого набора по имени — [`svg_any`], [`has_any`].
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

/// Категория значков по-русски (Зн.1): одна на все наборы. `lucide` и `phosphor` —
/// названия категорий в исходниках наборов (`lucide/categories.txt`,
/// `icons/phosphor/categories.txt` на полке), пусто — у набора такой нет. У game-icons.net
/// категорий нет, поэтому `game` — слова в имени значка (`crossed-swords` → `swords`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Category {
    /// Как называется в окне выбора.
    pub name: &'static str,
    /// Категории Lucide, которые сюда входят.
    pub lucide: &'static [&'static str],
    /// Категории Phosphor, которые сюда входят.
    pub phosphor: &'static [&'static str],
    /// Слова в имени значка game-icons.net (`gi:`), по которым он входит сюда.
    pub game: &'static [&'static str],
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
        game: &[],
    }
}

/// Категория со словами для game-icons.net.
const fn catg(
    name: &'static str,
    lucide: &'static [&'static str],
    phosphor: &'static [&'static str],
    game: &'static [&'static str],
) -> Category {
    Category {
        name,
        lucide,
        phosphor,
        game,
    }
}

/// Все категории по алфавиту; «Игры» первой — движок для игр.
pub const CATEGORY_LIST: &[Category] = &[
    catg(
        "Игры",
        &["gaming"],
        &["games"],
        &[
            "dice", "card", "chess", "meeple", "tarot", "poker", "ace", "joker", "domino", "pawn",
            "rook", "bishop", "token", "gamepad", "joystick", "puzzle",
        ],
    ),
    cat("Безопасность", &["security"], &[]),
    cat("Бренды", &[], &["brands"]),
    catg(
        "Броня",
        &[],
        &[],
        &[
            "shield",
            "helmet",
            "helm",
            "armor",
            "gauntlet",
            "breastplate",
            "boots",
        ],
    ),
    cat("Буквы и цифры", &["letters-digits"], &[]),
    catg(
        "Время",
        &["time"],
        &[],
        &["hourglass", "clock", "stopwatch", "sundial"],
    ),
    cat("Графики", &["charts"], &[]),
    catg(
        "Деньги",
        &["finance"],
        &["finances"],
        &[
            "coin", "coins", "gold", "money", "cash", "wallet", "purse", "gem", "gems", "jewel",
            "treasure", "bank",
        ],
    ),
    catg(
        "Дизайн",
        &["design"],
        &["design"],
        &["brush", "paint", "palette", "pencil", "quill"],
    ),
    catg(
        "Дом",
        &["home"],
        &[],
        &[
            "bed",
            "chair",
            "table",
            "lamp",
            "candle",
            "sofa",
            "bathtub",
            "kitchen",
            "fireplace",
        ],
    ),
    cat("Доставка", &["logistics"], &[]),
    cat("Доступность", &["accessibility"], &[]),
    catg(
        "Еда и напитки",
        &["food-beverage"],
        &[],
        &[
            "apple", "bread", "meat", "cheese", "cake", "carrot", "food", "mug", "beer", "wine",
            "cup", "banana", "grapes", "pizza", "egg", "sausage", "ham", "honey", "pie", "cookie",
            "milk", "coffee", "pear", "cherry", "lemon", "corn",
        ],
    ),
    catg(
        "Животные",
        &["animals"],
        &[],
        &[
            "wolf",
            "bear",
            "cat",
            "dog",
            "horse",
            "bird",
            "fish",
            "snake",
            "spider",
            "bat",
            "rat",
            "fox",
            "owl",
            "deer",
            "pig",
            "cow",
            "bull",
            "rabbit",
            "frog",
            "crab",
            "eagle",
            "raven",
            "crow",
            "beetle",
            "bee",
            "butterfly",
            "scorpion",
            "lion",
            "tiger",
            "shark",
            "whale",
            "octopus",
            "paw",
            "hound",
            "boar",
            "goat",
            "sheep",
            "turtle",
            "lizard",
            "monkey",
            "elephant",
            "mouse",
            "duck",
            "chicken",
            "rooster",
            "squid",
            "ant",
            "fly",
            "worm",
            "snail",
        ],
    ),
    catg(
        "Здания",
        &["buildings"],
        &[],
        &[
            "castle",
            "tower",
            "house",
            "temple",
            "church",
            "gate",
            "bridge",
            "fort",
            "hut",
            "tent",
            "barn",
            "pyramid",
            "mill",
            "lighthouse",
            "village",
            "city",
            "factory",
            "shop",
            "tavern",
            "ruins",
            "dungeon",
            "windmill",
        ],
    ),
    cat("ИИ", &["ai"], &[]),
    catg(
        "Инструменты",
        &["tools"],
        &[],
        &[
            "hammer", "saw", "wrench", "anvil", "screw", "gear", "chisel", "spanner", "rake",
            "trowel", "crowbar", "nail", "drill",
        ],
    ),
    cat("Курсоры", &["cursors"], &[]),
    catg(
        "Люди",
        &["people"],
        &["people"],
        &[
            "person",
            "man",
            "woman",
            "king",
            "queen",
            "knight",
            "wizard",
            "ninja",
            "pirate",
            "viking",
            "face",
            "head",
            "hand",
            "prince",
            "monk",
            "priest",
            "farmer",
            "soldier",
            "archer",
            "character",
        ],
    ),
    catg(
        "Магия",
        &[],
        &[],
        &[
            "magic",
            "spell",
            "wand",
            "staff",
            "potion",
            "orb",
            "crystal",
            "rune",
            "scroll",
            "pentagram",
            "aura",
            "portal",
            "fairy",
            "totem",
            "cauldron",
            "witch",
        ],
    ),
    cat("Математика", &["math"], &[]),
    cat("Медиа", &["multimedia"], &["media"]),
    catg(
        "Медицина",
        &["medical"],
        &["health & wellness"],
        &[
            "medical",
            "pill",
            "pills",
            "syringe",
            "bandage",
            "health",
            "healing",
            "medicine",
            "stethoscope",
        ],
    ),
    cat("Навигация", &["navigation"], &[]),
    catg(
        "Наука",
        &["science"],
        &[],
        &[
            "atom",
            "molecule",
            "flask",
            "microscope",
            "magnet",
            "telescope",
            "chemical",
            "radioactive",
        ],
    ),
    cat("Общение", &["communication"], &["communications"]),
    catg(
        "Оружие",
        &[],
        &[],
        &[
            "sword", "swords", "dagger", "knife", "axe", "spear", "bow", "crossbow", "arrow",
            "arrows", "mace", "flail", "gun", "pistol", "rifle", "revolver", "cannon", "grenade",
            "bomb", "shuriken", "blade", "saber", "katana", "scythe", "trident", "halberd", "whip",
            "sling", "missile", "sickle", "musket", "bullet", "bullets",
        ],
    ),
    cat("Офис", &[], &["office"]),
    catg(
        "Погода",
        &["weather"],
        &["weather"],
        &[
            "sun",
            "cloud",
            "rain",
            "snow",
            "snowflake",
            "tornado",
            "wind",
            "storm",
            "moon",
            "cloudy",
        ],
    ),
    cat("Почта", &["mail"], &[]),
    cat("Предметы", &[], &["objects"]),
    catg(
        "Природа",
        &["nature"],
        &["nature"],
        &[
            "tree", "leaf", "flower", "plant", "mushroom", "rock", "stone", "mountain", "grass",
            "forest", "wave", "water", "oak", "pine", "rose", "seed", "sprout", "vine",
        ],
    ),
    catg(
        "Путешествия",
        &["travel"],
        &["maps & travel"],
        &["map", "compass", "backpack"],
    ),
    cat("Раскладка", &["layout"], &[]),
    cat(
        "Разработка",
        &["development"],
        &["technology & development"],
    ),
    cat("Связь", &["connectivity"], &[]),
    cat("Система", &[], &["system"]),
    cat("Соцсети", &["social"], &[]),
    catg(
        "Спорт",
        &["sports"],
        &[],
        &[
            "ball",
            "soccer",
            "basketball",
            "football",
            "tennis",
            "bowling",
            "golf",
            "boxing",
            "trophy",
        ],
    ),
    catg(
        "Стихии и эффекты",
        &[],
        &[],
        &[
            "fire",
            "flame",
            "ice",
            "lightning",
            "bolt",
            "explosion",
            "blast",
            "splash",
            "energy",
            "beam",
            "burst",
            "impact",
            "frozen",
            "burning",
            "sparkles",
            "smoke",
            "poison",
            "acid",
        ],
    ),
    cat("Стрелки", &["arrows"], &["arrows"]),
    catg(
        "Существа",
        &[],
        &[],
        &[
            "dragon", "monster", "skull", "skeleton", "ghost", "zombie", "troll", "orc", "goblin",
            "vampire", "werewolf", "tentacle", "kraken", "golem", "ogre", "imp", "devil", "beast",
            "cyclops", "minotaur", "griffin", "unicorn", "mummy", "evil", "cultist",
        ],
    ),
    cat("Текст", &["text"], &["editor"]),
    catg(
        "Транспорт",
        &["transportation"],
        &[],
        &[
            "car",
            "truck",
            "ship",
            "boat",
            "train",
            "plane",
            "airplane",
            "rocket",
            "jeep",
            "wagon",
            "cart",
            "submarine",
            "helicopter",
        ],
    ),
    cat("Уведомления", &["notifications"], &[]),
    catg(
        "Устройства",
        &["devices"],
        &[],
        &[
            "phone",
            "smartphone",
            "computer",
            "laptop",
            "battery",
            "radio",
        ],
    ),
    cat("Учёба", &["education"], &[]),
    cat("Учётная запись", &["account"], &[]),
    cat("Файлы", &["files"], &[]),
    catg(
        "Фигуры",
        &["shapes"],
        &[],
        &["circle", "triangle", "square", "spiral", "abstract", "cube"],
    ),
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
    words: impl Fn(&'a str) -> Vec<&'a str>,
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
    use std::path::Path;

    /// Версия Phosphor, из которой собраны файлы полки.
    pub const VERSION: &str = "2.1.1";
    /// Приставка имени: `ph:sword`.
    pub const PREFIX: &str = "ph:";
    /// Веса Phosphor: линии от тонких к толстым, потом залитый и двухцветный.
    pub const WEIGHTS: [&str; 6] = ["thin", "light", "regular", "bold", "fill", "duotone"];
    /// Папка набора от корня полки.
    pub const FOLDER: &str = "icons/phosphor";

    use super::shelf::Table;

    fn table(shelf: &Path, file: &str) -> Option<&'static Table> {
        super::shelf::table(&shelf.join(FOLDER).join(file))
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

/// Файлы наборов на полке движка: строка `имя|значение`, читаются один раз.
mod shelf {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    pub(crate) type Table = HashMap<String, String>;

    /// Прочитанные файлы полки: путь → таблица (`None` — файла нет).
    fn tables() -> &'static Mutex<HashMap<PathBuf, Option<&'static Table>>> {
        static T: OnceLock<Mutex<HashMap<PathBuf, Option<&'static Table>>>> = OnceLock::new();
        T.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub(crate) fn table(path: &Path) -> Option<&'static Table> {
        let mut all = tables().lock().unwrap_or_else(|e| e.into_inner());
        *all.entry(path.to_path_buf()).or_insert_with(|| {
            let text = std::fs::read_to_string(path).ok()?;
            let t: Table = text
                .lines()
                .filter_map(|l| l.split_once('|'))
                .map(|(n, b)| (n.to_owned(), b.to_owned()))
                .collect();
            // Таблица живёт до конца программы: значки нужны всё время.
            Some(&*Box::leak(Box::new(t)))
        })
    }
}

/// Игровые значки [game-icons.net](https://game-icons.net) — третий набор, для прототипов
/// игр: оружие, броня, зелья, чудовища, карты и кости. Имена с приставкой `gi:`
/// (`gi:broadsword`, `gi:health-potion`). Каждый значок — залитый силуэт одного цвета на
/// клетке 512×512, веса у него нет.
///
/// Около 4200 значков (6,5 МБ текста) лежат на полке движка, как Phosphor:
/// `engine-content/icons/game-icons/icons.txt` — `имя|<path d=…/>`, `authors.txt` —
/// `имя|папка автора`, `people.txt` — `папка|имя|сайт|лицензия`, `LICENSE.txt` — лицензия
/// набора. Лицензия **CC BY 3.0**: в игре нужно назвать авторов значков; список даёт
/// [`game_icons::credits`], сборка игры кладёт его в `CREDITS.txt` рядом с программой.
/// Собраны скриптом `tools/game_icons.py` из пакета npm `game-icons-transparent`
/// (версия в [`game_icons::SOURCE`]). Своих слов для поиска у набора нет: ищется по словам
/// имени и по русскому словарю `ru.txt`.
pub mod game_icons {
    use std::path::Path;

    use super::shelf::Table;

    /// Откуда собраны файлы полки.
    pub const SOURCE: &str =
        "game-icons-transparent 1.0.2 (npm), рисунки github.com/game-icons/icons";
    /// Приставка имени: `gi:broadsword`.
    pub const PREFIX: &str = "gi:";
    /// Папка набора от корня полки.
    pub const FOLDER: &str = "icons/game-icons";
    /// Сайт набора — для титров.
    pub const SITE: &str = "https://game-icons.net";

    fn table(shelf: &Path, file: &str) -> Option<&'static Table> {
        super::shelf::table(&shelf.join(FOLDER).join(file))
    }

    /// Имя без `gi:`; `None` — не значок game-icons.net.
    pub fn bare(name: &str) -> Option<&str> {
        name.strip_prefix(PREFIX)
    }

    /// Есть значок `name` (без приставки) на полке `shelf`.
    pub fn has(shelf: &Path, name: &str) -> bool {
        table(shelf, "icons.txt").is_some_and(|t| t.contains_key(name))
    }

    /// Значок `name` (без приставки) как SVG 512×512 цвета `color`. `None` — нет полки
    /// или значка.
    pub fn svg(shelf: &Path, name: &str, color: &str) -> Option<String> {
        let body = table(shelf, "icons.txt")?.get(name)?;
        Some(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"512\" height=\"512\" viewBox=\"0 0 512 512\" fill=\"{color}\">{body}</svg>"
        ))
    }

    /// Все имена значков по алфавиту (без приставки).
    pub fn names(shelf: &Path) -> Vec<&'static str> {
        let mut v: Vec<&str> = table(shelf, "icons.txt")
            .map(|t| t.keys().map(String::as_str).collect())
            .unwrap_or_default();
        v.sort_unstable();
        v
    }

    /// Слова для поиска: части имени (`crossed-swords` → crossed, swords).
    pub fn words(name: &str) -> Vec<&str> {
        name.split('-').filter(|w| !w.is_empty()).collect()
    }

    /// Слова для русского поиска: части имени и хвосты длинных слов от четырёх букв
    /// (`broadsword` → sword, word…), чтобы «меч» находил и `broadsword`, и `shortsword`.
    fn search_words(name: &str) -> Vec<&str> {
        let mut out = Vec::new();
        for w in words(name) {
            out.push(w);
            if w.len() >= 7 {
                out.extend((1..=w.len() - 4).filter_map(|i| w.get(i..)));
            }
        }
        out
    }

    /// Значок `name` (без приставки) входит в категорию `c`: в имени есть её слово или
    /// слово, которое им кончается (`broadsword` — `sword`; от четырёх букв, чтобы `ant`
    /// не находил `giant`).
    pub fn in_category(name: &str, c: &super::Category) -> bool {
        words(name).iter().any(|w| {
            c.game
                .iter()
                .any(|k| w == k || (k.len() >= 4 && w.ends_with(k)))
        })
    }

    /// Автор значка `name` (без приставки): имя, сайт (может быть пустым) и лицензия
    /// (`CC BY 3.0` или `CC0`). `None` — нет полки или значка.
    pub fn author(shelf: &Path, name: &str) -> Option<(String, String, String)> {
        let folder = table(shelf, "authors.txt")?.get(name)?;
        let row = table(shelf, "people.txt")?.get(folder)?;
        let mut it = row.splitn(3, '|');
        let who = it.next()?.to_owned();
        let site = it.next().unwrap_or("").to_owned();
        let kind = it.next().unwrap_or("CC BY 3.0").to_owned();
        Some((who, site, kind))
    }

    /// Текст титров: кто нарисовал значки `used` (имена с `gi:` или без; пусто — весь
    /// набор, он целиком лежит на полке готовой игры). Строка на автора, по алфавиту.
    pub fn credits(shelf: &Path, used: &[&str]) -> String {
        let all;
        let used: Vec<&str> = if used.is_empty() {
            all = names(shelf);
            all.clone()
        } else {
            used.iter().map(|n| bare(n).unwrap_or(n)).collect()
        };
        let mut who: Vec<(String, String, String)> =
            used.iter().filter_map(|n| author(shelf, n)).collect();
        who.sort_by_key(|(n, _, _)| n.to_lowercase());
        who.dedup();
        let mut out = format!(
            "Игровые значки: {SITE}, лицензия CC BY 3.0 (https://creativecommons.org/licenses/by/3.0/).\n\
             Icons made by the authors below, from {SITE}.\n"
        );
        for (n, site, kind) in who {
            let site = if site.is_empty() {
                String::new()
            } else {
                format!(", {site}")
            };
            let kind = if kind == "CC0" { " (CC0)" } else { "" };
            out.push_str(&format!("- {n}{site}{kind}\n"));
        }
        out
    }

    /// Значки, у которых в имени есть `query`: сначала начинающиеся с него и короткие.
    /// По-русски — по словарю `ru.txt` и категориям.
    pub fn search(shelf: &Path, query: &str, limit: usize) -> Vec<String> {
        let names = names(shelf);
        if super::is_russian(query) {
            let mut out: Vec<String> =
                super::search_ru(query, names.into_iter(), search_words, |n, c| {
                    in_category(n, c)
                })
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.truncate(limit);
            return out;
        }
        let q = query.trim().to_lowercase();
        let mut found: Vec<&str> = names.into_iter().filter(|n| n.contains(&q)).collect();
        // Целое слово имени — выше, чем кусок слова (`axe` не тонет в `relaxed`).
        found.sort_by_key(|n| (!words(n).contains(&q.as_str()), !n.starts_with(&q), n.len()));
        found.into_iter().take(limit).map(str::to_owned).collect()
    }
}

/// Набор значка по имени: `ph:…` — Phosphor, `gi:…` — game-icons.net, иначе Lucide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Set {
    /// Lucide (`sword`, `lucide:sword`) — вшит в программу.
    Lucide,
    /// Phosphor (`ph:sword`) — с полки движка.
    Phosphor,
    /// game-icons.net (`gi:broadsword`) — с полки движка.
    Game,
}

impl Set {
    /// Набор имени `name`.
    pub fn of(name: &str) -> Set {
        if name.starts_with(phosphor::PREFIX) {
            Set::Phosphor
        } else if name.starts_with(game_icons::PREFIX) {
            Set::Game
        } else {
            Set::Lucide
        }
    }

    /// Приставка имени набора (у Lucide пустая).
    pub fn prefix(self) -> &'static str {
        match self {
            Set::Lucide => "",
            Set::Phosphor => phosphor::PREFIX,
            Set::Game => game_icons::PREFIX,
        }
    }
}

/// Есть значок `name` любого набора (Phosphor и game-icons.net — на полке `shelf`).
pub fn has_any(shelf: &std::path::Path, name: &str) -> bool {
    match Set::of(name) {
        Set::Lucide => has(name),
        Set::Phosphor => phosphor::has(shelf, &name[phosphor::PREFIX.len()..]),
        Set::Game => game_icons::has(shelf, &name[game_icons::PREFIX.len()..]),
    }
}

/// Значок `name` любого набора как SVG цвета `color`; `weight` — толщина линий Lucide
/// или вес Phosphor по толщине ([`phosphor::weight_name`]), у game-icons.net не важна.
pub fn svg_any(shelf: &std::path::Path, name: &str, weight: f32, color: &str) -> Option<String> {
    match Set::of(name) {
        Set::Lucide => svg(name, weight, color),
        Set::Phosphor => phosphor::svg(
            shelf,
            &name[phosphor::PREFIX.len()..],
            phosphor::weight_name(weight),
            color,
        ),
        Set::Game => game_icons::svg(shelf, &name[game_icons::PREFIX.len()..], color),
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
        // Каждая строка словаря что-то находит в Lucide или в игровых значках.
        let game = game_icons::names(&shelf);
        for (ru, en) in ru_table() {
            let hits = names()
                .filter(|n| term_rank(n, words(n), en).is_some())
                .count()
                + game
                    .iter()
                    .filter(|n| term_rank(n, game_icons::words(n).into_iter(), en).is_some())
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
            let gi = game_icons::names(&shelf)
                .iter()
                .filter(|n| game_icons::in_category(n, c))
                .count();
            assert!(lucide + ph + gi > 0, "пустая категория «{}»", c.name);
            assert_eq!(lucide > 0, !c.lucide.is_empty(), "{}", c.name);
            assert_eq!(ph > 0, !c.phosphor.is_empty(), "{}", c.name);
            assert_eq!(gi > 0, !c.game.is_empty(), "{}", c.name);
            // Каждое слово категории есть в именах игровых значков (список не врёт).
            for w in c.game {
                assert!(
                    game_icons::names(&shelf)
                        .iter()
                        .any(|n| game_icons::words(n).contains(w)),
                    "«{w}» в «{}» ничего не находит",
                    c.name
                );
            }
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
    fn game_icons_are_read_from_the_shelf() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        let all = game_icons::names(&shelf);
        assert!(all.len() > 4000, "{}", all.len());
        assert!(game_icons::has(&shelf, "broadsword") && !game_icons::has(&shelf, "no-such"));
        let s = game_icons::svg(&shelf, "broadsword", "#FFFFFF").unwrap();
        assert!(s.starts_with("<svg") && s.contains("viewBox=\"0 0 512 512\""));
        assert!(s.contains("fill=\"#FFFFFF\"") && s.contains("<path d="));
        // Свой цвет у рисунка не задан: красит обёртка.
        assert!(!s.contains("currentColor"));
        // Одинаковые имена у разных авторов: второй — с приставкой автора.
        assert!(game_icons::has(&shelf, "bat") && game_icons::has(&shelf, "bat-skoll"));
        // У каждого значка есть автор с именем.
        for n in &all {
            let (who, _, kind) = game_icons::author(&shelf, n).unwrap_or_else(|| panic!("{n}"));
            assert!(
                !who.is_empty() && (kind == "CC BY 3.0" || kind == "CC0"),
                "{n}"
            );
        }
        assert_eq!(game_icons::author(&shelf, "broadsword").unwrap().0, "Lorc");
        // Поиск: целое слово выше куска, по-русски — через словарь и категории.
        assert_eq!(game_icons::search(&shelf, "broadsword", 3)[0], "broadsword");
        assert!(
            game_icons::search(&shelf, "axe", 5)
                .iter()
                .all(|n| n.contains("axe"))
        );
        assert!(
            game_icons::search(&shelf, "дракон", 20)
                .iter()
                .any(|n| n.contains("dragon"))
        );
        assert!(game_icons::search(&shelf, "оружие", 400).contains(&"broadsword".to_owned()));
        assert!(game_icons::search(&shelf, "меч", 200).contains(&"broadsword".to_owned()));
        assert!(
            game_icons::search(&shelf, "зелье", 50)
                .iter()
                .any(|n| n.contains("potion"))
        );
        // Без полки — просто нет значков.
        assert!(game_icons::svg(std::path::Path::new("/нет"), "broadsword", "red").is_none());
        assert!(game_icons::search(std::path::Path::new("/нет"), "axe", 5).is_empty());
    }

    #[test]
    fn credits_name_the_authors() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        let some = game_icons::credits(&shelf, &["gi:broadsword", "bat-skoll", "gi:broadsword"]);
        assert!(
            some.contains("CC BY 3.0") && some.contains("game-icons.net"),
            "{some}"
        );
        assert!(
            some.contains("- Lorc, http://lorcblog.blogspot.com\n"),
            "{some}"
        );
        assert!(some.contains("- Skoll\n"), "{some}");
        assert_eq!(some.matches("- ").count(), 2, "автор один раз: {some}");
        // Пусто — весь набор: все 36 авторов, CC0 помечены.
        let all = game_icons::credits(&shelf, &[]);
        assert_eq!(all.matches("\n- ").count(), 36, "{all}");
        assert!(all.contains("Viscious Speed, http://viscious-speed.deviantart.com (CC0)"));
        // Файл титров на полке (его кладёт в готовую игру сборка) — тот же текст.
        let file = std::fs::read_to_string(shelf.join("icons/game-icons/CREDITS.txt")).unwrap();
        assert_eq!(file, all, "пересобери полку: tools/game_icons.py");
    }

    #[test]
    fn lucide_licence_goes_with_the_game() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        let here = include_str!("../lucide/LICENSE");
        let there = std::fs::read_to_string(shelf.join("icons/lucide/LICENSE")).unwrap();
        assert_eq!(
            here, there,
            "скопируй lucide/LICENSE в engine-content/icons/lucide"
        );
    }

    #[test]
    fn any_set_by_prefix() {
        let shelf = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content");
        assert_eq!(Set::of("sword"), Set::Lucide);
        assert_eq!(Set::of("ph:sword"), Set::Phosphor);
        assert_eq!(Set::of("gi:broadsword"), Set::Game);
        for n in ["sword", "lucide:sword", "ph:sword", "gi:broadsword"] {
            assert!(has_any(&shelf, n), "{n}");
            assert!(svg_any(&shelf, n, 2.0, "#FFFFFF").is_some(), "{n}");
        }
        assert!(!has_any(&shelf, "gi:sword-no-such") && !has_any(&shelf, "ph:broadsword"));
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
