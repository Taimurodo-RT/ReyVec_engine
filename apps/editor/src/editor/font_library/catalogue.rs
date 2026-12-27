//! Встроенный список шрифтов Google Fonts (`google-fonts.tsv`, его пишет
//! `make-catalogue.py` из репозитория github.com/google/fonts). Поиск по нему работает
//! без интернета.

use std::sync::OnceLock;

/// Какой коммит google/fonts лёг в список (для подписи в окне).
pub(crate) const SNAPSHOT: &str = "google/fonts, 25.12.2026";

/// Шрифт из списка.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    /// Семейство, как на сайте: `PT Sans`.
    pub(crate) family: String,
    /// Папка в репозитории google/fonts: `ofl/ptsans`.
    pub(crate) dir: String,
    /// Лицензия: `OFL-1.1`, `Apache-2.0`, `UFL-1.0`.
    pub(crate) license: String,
    /// Файл лицензии в папке репозитория: `OFL.txt`.
    pub(crate) license_file: String,
    /// Вид: `SANS_SERIF`, `SERIF`, `DISPLAY`, `HANDWRITING`, `MONOSPACE`.
    pub(crate) category: String,
    /// Авторы.
    pub(crate) designer: String,
    /// Наборы букв: `latin`, `cyrillic`…
    pub(crate) subsets: Vec<String>,
    /// Толщины обычного (не наклонного) начертания по возрастанию.
    pub(crate) weights: Vec<u16>,
}

/// Виды шрифтов: имя в списке и по-русски.
pub(crate) const CATEGORIES: [(&str, &str); 5] = [
    ("SANS_SERIF", "Без засечек"),
    ("SERIF", "С засечками"),
    ("DISPLAY", "Декоративные"),
    ("HANDWRITING", "Рукописные"),
    ("MONOSPACE", "Моноширинные"),
];

/// Названия толщин: так называются файлы (`Rubik-Bold.ttf`).
const WEIGHT_NAMES: [(u16, &str, &str); 9] = [
    (100, "Thin", "тонкий"),
    (200, "ExtraLight", "очень светлый"),
    (300, "Light", "светлый"),
    (400, "Regular", "обычный"),
    (500, "Medium", "средний"),
    (600, "SemiBold", "полужирный"),
    (700, "Bold", "жирный"),
    (800, "ExtraBold", "очень жирный"),
    (900, "Black", "чёрный"),
];

/// Английское имя толщины для файла: `Bold`.
pub(crate) fn weight_file_name(w: u16) -> String {
    WEIGHT_NAMES
        .iter()
        .find(|(n, ..)| *n == w)
        .map_or_else(|| format!("W{w}"), |(_, name, _)| (*name).to_owned())
}

/// Толщина по-русски: `жирный`.
pub(crate) fn weight_ru(w: u16) -> String {
    WEIGHT_NAMES
        .iter()
        .find(|(n, ..)| *n == w)
        .map_or_else(|| w.to_string(), |(.., ru)| (*ru).to_owned())
}

/// Вид по-русски.
pub(crate) fn category_ru(c: &str) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(k, _)| *k == c)
        .map_or("Другие", |(_, ru)| ru)
}

impl Entry {
    /// Есть ли русские буквы.
    pub(crate) fn cyrillic(&self) -> bool {
        self.subsets.iter().any(|s| s == "cyrillic")
    }

    /// Обычная толщина: 400 или ближайшая к ней.
    pub(crate) fn main_weight(&self) -> u16 {
        self.weights
            .iter()
            .copied()
            .min_by_key(|w| (i32::from(*w) - 400).abs())
            .unwrap_or(400)
    }

    /// Имя файла без окончания: семейство без пробелов и знаков (`PTSans`).
    pub(crate) fn stem(&self) -> String {
        self.family
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    }

    /// Имя файла шрифта толщины `w`: обычная — без приставки (`PTSans.ttf`), другие —
    /// с именем толщины (`PTSans-Bold.ttf`).
    pub(crate) fn font_file(&self, w: u16) -> String {
        if w == self.main_weight() {
            format!("{}.ttf", self.stem())
        } else {
            format!("{}-{}.ttf", self.stem(), weight_file_name(w))
        }
    }

    /// Имя файла лицензии рядом со шрифтом: `PTSans-OFL.txt`.
    pub(crate) fn license_copy(&self) -> String {
        let tag = match self.license.as_str() {
            "OFL-1.1" => "OFL",
            "UFL-1.0" => "UFL",
            _ => "LICENSE",
        };
        format!("{}-{tag}.txt", self.stem())
    }

    /// Лицензия по-человечески.
    pub(crate) fn license_name(&self) -> &'static str {
        match self.license.as_str() {
            "OFL-1.1" => "SIL Open Font License 1.1",
            "Apache-2.0" => "Apache License 2.0",
            "UFL-1.0" => "Ubuntu Font Licence 1.0",
            _ => "открытая лицензия",
        }
    }

    /// Страница шрифта на сайте.
    pub(crate) fn page(&self) -> String {
        format!(
            "https://fonts.google.com/specimen/{}",
            self.family.replace(' ', "+")
        )
    }

    /// Файл лицензии в репозитории google/fonts.
    pub(crate) fn license_url(&self) -> String {
        format!(
            "https://raw.githubusercontent.com/google/fonts/main/{}/{}",
            self.dir, self.license_file
        )
    }
}

/// Разобрать строки списка; кривые строки пропускаются.
pub(crate) fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() != 8 || c[0].is_empty() {
                return None;
            }
            let list = |s: &str| -> Vec<String> {
                s.split(',')
                    .filter(|x| !x.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            let weights: Vec<u16> = c[7].split(',').filter_map(|w| w.parse().ok()).collect();
            if weights.is_empty() {
                return None;
            }
            Some(Entry {
                family: c[0].to_owned(),
                dir: c[1].to_owned(),
                license: c[2].to_owned(),
                license_file: c[3].to_owned(),
                category: c[4].to_owned(),
                designer: c[5].to_owned(),
                subsets: list(c[6]),
                weights,
            })
        })
        .collect()
}

/// Весь встроенный список.
pub(crate) fn all() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| parse(include_str!("google-fonts.tsv")))
}

/// Что показать: в имени или у авторов есть все слова запроса, вид подходит
/// (`None` — любой), при `cyrillic` — только с русскими буквами.
pub(crate) fn search<'a>(
    list: &'a [Entry],
    query: &str,
    category: Option<&str>,
    cyrillic: bool,
) -> Vec<&'a Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut found: Vec<(bool, &Entry)> = list
        .iter()
        .filter(|e| category.is_none_or(|c| e.category == c))
        .filter(|e| !cyrillic || e.cyrillic())
        .filter_map(|e| {
            let name = e.family.to_lowercase();
            let who = e.designer.to_lowercase();
            words
                .iter()
                .all(|w| name.contains(w.as_str()) || who.contains(w.as_str()))
                .then(|| (words.iter().all(|w| name.starts_with(w.as_str())), e))
        })
        .collect();
    // Имена, которые начинаются с запроса, — выше.
    if !words.is_empty() {
        found.sort_by_key(|(starts, _)| !*starts);
    }
    found.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_has_known_fonts_with_cyrillic() {
        let all = all();
        assert!(all.len() > 1500, "в списке {} шрифтов", all.len());
        let pt = all.iter().find(|e| e.family == "PT Sans").unwrap();
        assert!(pt.cyrillic());
        assert_eq!(pt.license, "OFL-1.1");
        assert_eq!(pt.weights, vec![400, 700]);
        assert_eq!(pt.font_file(400), "PTSans.ttf");
        assert_eq!(pt.font_file(700), "PTSans-Bold.ttf");
        assert_eq!(pt.license_copy(), "PTSans-OFL.txt");
        assert_eq!(
            pt.license_url(),
            "https://raw.githubusercontent.com/google/fonts/main/ofl/ptsans/OFL.txt"
        );
        assert_eq!(pt.page(), "https://fonts.google.com/specimen/PT+Sans");
        let with_ru = all.iter().filter(|e| e.cyrillic()).count();
        assert!(with_ru > 200, "с кириллицей {with_ru}");
    }

    #[test]
    fn search_by_words_kind_and_cyrillic() {
        let list = parse(
            "Rubik\tofl/rubik\tOFL-1.1\tOFL.txt\tSANS_SERIF\tHubert and Fischer\tcyrillic,latin\t300,400,700\n\
             Lobster\tofl/lobster\tOFL-1.1\tOFL.txt\tDISPLAY\tImpallari Type\tcyrillic,latin\t400\n\
             Pacifico\tofl/pacifico\tOFL-1.1\tOFL.txt\tHANDWRITING\tVernon Adams\tlatin\t400\n\
             Rubik Mono One\tofl/rubikmonoone\tOFL-1.1\tOFL.txt\tSANS_SERIF\tHubert\tcyrillic\t400\n\
             broken line\n",
        );
        assert_eq!(list.len(), 4);
        let names = |v: Vec<&Entry>| v.iter().map(|e| e.family.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(search(&list, "rub", None, false)),
            ["Rubik", "Rubik Mono One"]
        );
        assert_eq!(
            names(search(&list, "mono rub", None, false)),
            ["Rubik Mono One"]
        );
        assert_eq!(names(search(&list, "impallari", None, false)), ["Lobster"]);
        assert_eq!(
            names(search(&list, "", Some("DISPLAY"), false)),
            ["Lobster"]
        );
        assert_eq!(search(&list, "", None, true).len(), 3);
        assert!(search(&list, "pacifico", None, true).is_empty());
        // Обычная толщина — ближайшая к 400.
        let r = &list[0];
        assert_eq!(r.main_weight(), 400);
        assert_eq!(r.font_file(300), "Rubik-Light.ttf");
        assert_eq!(weight_ru(700), "жирный");
        assert_eq!(category_ru("HANDWRITING"), "Рукописные");
    }
}
