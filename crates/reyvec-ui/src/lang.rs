//! Тексты на языках (шаг И.2в, `docs/game-ui.md`).
//!
//! В экране пишется ключ: `Text(tr("menu.title"))`, а слова лежат в файлах языков
//! `ui/lang/ru.rlang`, `ui/lang/en.rlang` (старые `.ron` тоже читаются) — по файлу на язык, имя файла и есть код языка
//! (тот же, что в `.when(lang: en)`):
//!
//! ```text
//! (
//!     name: "English",
//!     texts: {
//!         "menu.title": "Main menu",
//!         "hud.coins": "Coins: {n}",
//!     },
//! )
//! ```
//!
//! Формы числа (И.10а): `{n|монета|монеты|монет}` в тексте — слово в нужной форме для
//! числа `n` по правилам языка: «1 монета, 2 монеты, 5 монет», «1 coin, 2 coins». Сколько
//! форм у языка и какая когда — [`plural_forms`] и [`plural_form`].
//!
//! Один язык главный (обычно русский): если в другом языке ключа нет, берётся слово
//! главного, а список таких пропусков виден в консоли. Ключа нет и в главном — это
//! ошибка в экране, с местом `tr` в файле.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::UiError;
use crate::syntax::Pos;

/// Все языки игры.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    /// Первый — главный.
    langs: Vec<Lang>,
    files: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
struct Lang {
    code: String,
    name: String,
    file: String,
    words: HashMap<String, String>,
    fonts: BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LangFile {
    name: String,
    texts: BTreeMap<String, String>,
    /// Шрифты этого языка вместо общих: `fonts: { "Inter": "NotoSansJP" }` — где экран
    /// пишет Inter (или ничего), при этом языке берётся NotoSansJP.
    #[serde(default)]
    fonts: BTreeMap<String, String>,
}

/// Расширение файла языка: `ui/lang/ru.rlang`. Старые `ru.ron` читаются, как раньше.
pub const LANG_EXT: &str = "rlang";

/// Файлы языков в папке `dir`: код языка (имя файла) и путь, по имени. Есть и
/// `ru.rlang`, и старый `ru.ron` — берётся `.rlang`.
pub fn lang_files(dir: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut out: BTreeMap<String, PathBuf> = BTreeMap::new();
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        let Some(ext) = p.extension().and_then(|x| x.to_str()) else {
            continue;
        };
        if ext != LANG_EXT && ext != "ron" {
            continue;
        }
        let Some(code) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        let newer = out
            .get(&code)
            .is_some_and(|q| q.extension().is_some_and(|x| x == LANG_EXT));
        if !newer {
            out.insert(code, p);
        }
    }
    Ok(out.into_iter().collect())
}

impl Texts {
    /// Читает все языки из папки `dir` (обычно `ui/lang`, см. [`lang_files`]). Главный язык — `main`, если
    /// такой файл есть, иначе первый по имени.
    pub fn load(dir: &Path, main: &str) -> Result<Self, UiError> {
        let folder = dir.file_name().map_or_else(
            || dir.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mut found: Vec<PathBuf> = lang_files(dir)
            .map_err(|e| file_error(&folder, &format!("папку не прочитать: {e}")))?
            .into_iter()
            .map(|(_, p)| p)
            .collect();
        if let Some(i) = found
            .iter()
            .position(|p| p.file_stem().is_some_and(|s| s == main))
        {
            let p = found.remove(i);
            found.insert(0, p);
        }
        let mut texts = Self::default();
        for p in found {
            let code = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ext = p
                .extension()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = format!("{folder}/{code}.{ext}");
            let src = std::fs::read_to_string(&p)
                .map_err(|e| file_error(&name, &format!("файл не прочитать: {e}")))?;
            texts.add(&code, &src, &name)?;
            texts.files.push(p);
        }
        Ok(texts)
    }

    /// Добавляет язык `code` из текста файла `src` (`file` — его имя для ошибок).
    /// Первый добавленный — главный.
    pub fn add(&mut self, code: &str, src: &str, file: &str) -> Result<(), UiError> {
        if self.langs.iter().any(|l| l.code == code) {
            return Err(file_error(file, &format!("язык «{code}» уже есть")));
        }
        let parsed: LangFile = ron::from_str(src).map_err(|e| UiError::File {
            file: file.to_owned(),
            source: Box::new(UiError::Syntax {
                pos: Pos {
                    line: u32::try_from(e.span.start.line).unwrap_or(u32::MAX),
                    column: u32::try_from(e.span.start.col).unwrap_or(u32::MAX),
                    file: 0,
                },
                message: format!(
                    "файл языка пишется так: ( name: \"English\", texts: {{ \"menu.title\": \"Main menu\", }} ). Не так: {}",
                    e.code
                ),
            }),
        })?;
        if let Some(k) = parsed.texts.keys().find(|k| k.trim().is_empty()) {
            return Err(file_error(file, &format!("пустой ключ «{k}»")));
        }
        self.langs.push(Lang {
            code: code.to_owned(),
            name: parsed.name,
            file: file.to_owned(),
            words: parsed.texts.into_iter().collect(),
            fonts: parsed.fonts,
        });
        Ok(())
    }

    /// Шрифты языка `code` вместо общих (`fonts` файла языка): имя → имя.
    pub fn fonts_of(&self, code: &str) -> BTreeMap<String, String> {
        self.langs
            .iter()
            .find(|l| l.code == code)
            .map(|l| l.fonts.clone())
            .unwrap_or_default()
    }

    /// Буквы языка `code`, каждая один раз: по ним видно, подходит ли шрифт. Только
    /// буквы его главного письма (того, в котором больше всего разных букв): латинские
    /// имена и слова в японском файле не требуют от японского шрифта латиницы — её
    /// возьмут из следующего шрифта (проверки на ПК, А.9).
    pub fn letters(&self, code: &str) -> String {
        let Some(l) = self.langs.iter().find(|l| l.code == code) else {
            return String::new();
        };
        let mut seen: std::collections::BTreeSet<char> = std::collections::BTreeSet::new();
        for w in l.words.values() {
            seen.extend(w.chars().filter(|c| c.is_alphabetic()));
        }
        main_script(seen.into_iter())
    }

    /// Нет ни одного языка.
    pub fn is_empty(&self) -> bool {
        self.langs.is_empty()
    }

    /// Языки по порядку: код (`ru`) и имя для игрока («Русский»). Первый — главный.
    pub fn languages(&self) -> impl Iterator<Item = (&str, &str)> {
        self.langs
            .iter()
            .map(|l| (l.code.as_str(), l.name.as_str()))
    }

    /// Прочитанные файлы (для слежки за правкой).
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Ключи главного языка, которых нет в других: «lang/en.ron: нет menu.save».
    /// Игра при этом покажет слово главного языка.
    pub fn gaps(&self) -> Vec<String> {
        let Some((main, rest)) = self.langs.split_first() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for l in rest {
            let mut missing: Vec<&str> = main
                .words
                .keys()
                .filter(|k| !l.words.contains_key(*k))
                .map(String::as_str)
                .collect();
            if !missing.is_empty() {
                missing.sort_unstable();
                out.push(format!(
                    "{}: нет {} (будет текст из {})",
                    l.file,
                    missing.join(", "),
                    main.file
                ));
            }
            let mut extra: Vec<&str> = l
                .words
                .keys()
                .filter(|k| !main.words.contains_key(*k))
                .map(String::as_str)
                .collect();
            if !extra.is_empty() {
                extra.sort_unstable();
                out.push(format!(
                    "{}: {} нет в главном языке {}",
                    l.file,
                    extra.join(", "),
                    main.file
                ));
            }
        }
        out
    }

    /// Слово по ключу на языке `lang` (нет языка или ключа в нём — из главного) и код
    /// языка, из которого оно взято (у формы числа правила того языка, чей текст, И.10а),
    /// с именем его файла. Языков нет совсем — сам ключ: экран можно смотреть и без
    /// файлов языков.
    pub(crate) fn get_from(
        &self,
        lang: &str,
        key: &str,
        pos: Pos,
    ) -> Result<(String, (String, String)), UiError> {
        let Some(main) = self.langs.first() else {
            return Ok((key.to_owned(), (lang.to_owned(), String::new())));
        };
        let chosen = self.langs.iter().find(|l| l.code == lang).unwrap_or(main);
        if let Some(w) = chosen.words.get(key) {
            return Ok((w.clone(), (chosen.code.clone(), chosen.file.clone())));
        }
        if let Some(w) = main.words.get(key) {
            return Ok((w.clone(), (main.code.clone(), main.file.clone())));
        }
        let known: Vec<&str> = main.words.keys().map(String::as_str).collect();
        let hint = match crate::model::suggest(key, &known) {
            Some(s) => format!(" Может, tr(\"{s}\")?"),
            None => format!(" Добавьте его в {}.", main.file),
        };
        Err(UiError::Meaning {
            pos,
            message: format!("нет текста «{key}» в {}.{hint}", main.file),
        })
    }
}

/// Язык без области: `pt_BR`, `pt-BR` → `pt`.
fn base(lang: &str) -> &str {
    lang.split(['_', '-']).next().unwrap_or(lang)
}

/// Сколько форм числа у языка `lang` (И.10а): у русского три (1 монета, 2 монеты,
/// 5 монет), у английского две (1 coin, 2 coins), у японского одна. Неизвестный язык —
/// как английский.
pub fn plural_forms(lang: &str) -> usize {
    match base(lang) {
        "ru" | "uk" | "be" | "pl" | "cs" | "sk" | "sr" | "hr" | "bs" => 3,
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => 1,
        _ => 2,
    }
}

/// Какая форма числа `n` нужна в языке `lang` (номер с нуля, меньше
/// [`plural_forms`]). Дробное число — вторая форма: «1,5 монеты», «1.5 coins».
pub fn plural_form(lang: &str, n: f64) -> usize {
    let forms = plural_forms(lang);
    if forms == 1 {
        return 0;
    }
    let n = n.abs();
    if n.fract() != 0.0 {
        return 1;
    }
    let i = n as u64;
    let (d, h) = (i % 10, i % 100);
    let few = (2..=4).contains(&d) && !(12..=14).contains(&h);
    match base(lang) {
        "ru" | "uk" | "be" | "sr" | "hr" | "bs" => {
            if d == 1 && h != 11 {
                0
            } else if few {
                1
            } else {
                2
            }
        }
        "pl" => {
            if i == 1 {
                0
            } else if few {
                1
            } else {
                2
            }
        }
        "cs" | "sk" => match i {
            1 => 0,
            2..=4 => 1,
            _ => 2,
        },
        "fr" => usize::from(i > 1),
        _ => usize::from(i != 1),
    }
}

fn file_error(file: &str, message: &str) -> UiError {
    UiError::File {
        file: file.to_owned(),
        source: Box::new(UiError::Meaning {
            pos: Pos::default(),
            message: message.to_owned(),
        }),
    }
}

/// Письмо буквы: латиница, кириллица, японское (кана и иероглифы), корейское,
/// греческое, прочее.
fn script_of(c: char) -> u8 {
    match u32::from(c) {
        0x0041..=0x024F | 0x1E00..=0x1EFF => 0,
        0x0400..=0x052F => 1,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F => {
            2
        }
        0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => 3,
        0x0370..=0x03FF => 4,
        _ => 5,
    }
}

/// Буквы главного письма: того, в котором больше всего разных букв.
pub fn main_script(letters: impl Iterator<Item = char>) -> String {
    let letters: Vec<char> = letters.collect();
    let mut count = [0usize; 6];
    for c in &letters {
        count[usize::from(script_of(*c))] += 1;
    }
    let Some(main) = (0..6u8).max_by_key(|i| (count[usize::from(*i)], std::cmp::Reverse(*i)))
    else {
        return String::new();
    };
    letters
        .into_iter()
        .filter(|c| script_of(*c) == main)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn main_script_drops_foreign_names() {
        // Японский файл с латинским «FPS» и русским именем: главное письмо — японское.
        let ja = main_script("FPSВаняあいう文字読速".chars());
        assert_eq!(ja, "あいう文字読速");
        assert_eq!(
            main_script("Привет OK".chars().filter(|c| c.is_alphabetic())),
            "Привет"
        );
        assert_eq!(main_script("Hello".chars()), "Hello");
    }

    /// Урезанный японский шрифт (А.9): в нём есть все японские знаки `ui/lang/ja.ron`,
    /// и копия в `engine-content` та же. Добавили знаки — пересобрать по
    /// `ui/fonts/get-fonts.md`.
    #[test]
    fn japanese_subset_font_has_every_letter_of_ja() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ja = std::fs::read_to_string(root.join("ui/lang/ja.ron")).unwrap();
        let need: String = ja.chars().filter(|c| u32::from(*c) >= 0x3000).collect();
        let font = std::fs::read(root.join("ui/fonts/NotoSansJP-ui.ttf")).unwrap();
        let missing: String = need
            .chars()
            .filter(|c| c.is_alphabetic() && !reyvec_text::font_covers(&font, &c.to_string()))
            .collect();
        assert!(missing.is_empty(), "нет в NotoSansJP-ui.ttf: {missing}");
        let copy = std::fs::read(root.join("engine-content/fonts/NotoSansJP-ui.ttf")).unwrap();
        assert!(copy == font, "engine-content/fonts — та же копия");
    }

    use super::*;

    #[test]
    fn new_lang_files_win_over_old_ones() {
        let dir = std::env::temp_dir().join(format!("reyvec-rlang-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, word: &str| {
            let text = format!(r#"(name: "{word}", texts: {{ "a": "{word}" }})"#);
            std::fs::write(dir.join(name), text).unwrap();
        };
        file("ru.rlang", "Новый");
        file("ru.ron", "Старый");
        file("en.ron", "Old");
        file("notes.txt", "-");
        let codes: Vec<_> = lang_files(&dir)
            .unwrap()
            .into_iter()
            .map(|(c, p)| format!("{c}:{}", p.extension().unwrap().to_string_lossy()))
            .collect();
        assert_eq!(codes, ["en:ron", "ru:rlang"]);
        let t = Texts::load(&dir, "ru").unwrap();
        assert_eq!(t.files.len(), 2);
        assert!(t.files[0].ends_with("ru.rlang"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    impl Texts {
        fn word(&self, lang: &str, key: &str, pos: Pos) -> Result<String, UiError> {
            self.get_from(lang, key, pos).map(|(w, _)| w)
        }
    }

    fn two() -> Texts {
        let mut t = Texts::default();
        t.add(
            "ru",
            r#"(name: "Русский", texts: { "a": "Привет", "b": "Пока" })"#,
            "lang/ru.ron",
        )
        .unwrap();
        t.add(
            "en",
            r#"(name: "English", texts: { "a": "Hello" })"#,
            "lang/en.ron",
        )
        .unwrap();
        t
    }

    #[test]
    fn words_come_from_the_language_or_the_main_one() {
        let t = two();
        let p = Pos::default();
        assert_eq!(t.word("en", "a", p).unwrap(), "Hello");
        assert_eq!(t.word("en", "b", p).unwrap(), "Пока");
        assert_eq!(t.word("de", "a", p).unwrap(), "Привет");
        let e = t.word("en", "aa", p).unwrap_err().to_string();
        assert!(
            e.contains("нет текста «aa»") && e.contains("tr(\"a\")"),
            "{e}"
        );
        assert_eq!(
            t.gaps(),
            ["lang/en.ron: нет b (будет текст из lang/ru.ron)"]
        );
        assert_eq!(
            t.languages().collect::<Vec<_>>(),
            [("ru", "Русский"), ("en", "English")]
        );
    }

    #[test]
    fn number_forms_follow_the_language() {
        let ru: Vec<usize> = [1, 2, 5, 11, 12, 21, 22, 25, 101, 111, 0]
            .iter()
            .map(|n| plural_form("ru", f64::from(*n)))
            .collect();
        assert_eq!(ru, [0, 1, 2, 2, 2, 0, 1, 2, 0, 2, 2]);
        assert_eq!(plural_form("ru", 1.5), 1);
        assert_eq!(plural_form("en", 1.0), 0);
        assert_eq!(plural_form("en", 0.0), 1);
        assert_eq!(plural_form("fr", 0.0), 0);
        assert_eq!(plural_form("pl", 22.0), 1);
        assert_eq!(plural_form("pl", 21.0), 2);
        assert_eq!(plural_form("ja", 5.0), 0);
        assert_eq!(plural_forms("pt_BR"), 2);
        assert_eq!(plural_forms("uk"), 3);
    }

    #[test]
    fn bad_file_names_the_file_and_line() {
        let mut t = Texts::default();
        let e = t
            .add(
                "en",
                "(\n name: \"English\",\n texts: { \"a\" \"b\" },\n)",
                "lang/en.ron",
            )
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("lang/en.ron: строка 3"), "{e}");
    }

    #[test]
    fn no_languages_shows_the_key() {
        let t = Texts::default();
        assert_eq!(
            t.word("ru", "menu.title", Pos::default()).unwrap(),
            "menu.title"
        );
    }
}
