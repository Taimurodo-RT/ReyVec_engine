//! Глава одним текстом (Сю.33): все сцены главы подряд, как одна пьеса.
//!
//! Сцена начинается строкой `=== Название [имя]`, под ней по желанию `место: kuznya` и
//! `о чём: …`, дальше — сам диалог в текстовом виде Сю.13 ([`crate::text`]):
//!
//! ```text
//! === Кузнец: приветствие [kuznec.privet]
//! место: kuznya
//! о чём: Герой знакомится с кузнецом
//!
//! == nachalo
//! kuznec: Чего надо, чужак?
//! -> konec
//!
//! == konec
//! конец
//!
//! === Кузнец прощается
//! == nachalo
//! kuznec: Ступай.
//! ```
//!
//! Сцена без `[имя]` — новая: имя ей придумывается из названия латиницей. Чего в тексте
//! нет (места карточек на схеме, настройки реплик, ключи перевода), берётся из старого
//! диалога, как в Сю.13.

use std::collections::{BTreeMap, BTreeSet};

use crate::format::{Dialog, LineSettings, Node, VERSION};
use crate::text::{TextError, from_text, to_text};
use crate::valid_id;

/// Начало сцены в тексте главы.
pub const SCENE: &str = "===";
const PLACE: &str = "место:";
const ABOUT: &str = "о чём:";

/// Глава текстом: сцены по порядку.
pub fn chapter_to_text(dialogs: &[&Dialog]) -> String {
    let mut out = String::new();
    for d in dialogs {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{SCENE} {} [{}]\n", d.title, d.id));
        if !d.place.is_empty() {
            out.push_str(&format!("{PLACE} {}\n", d.place));
        }
        if !d.about.is_empty() {
            out.push_str(&format!("{ABOUT} {}\n", d.about.replace('\n', " ")));
        }
        out.push('\n');
        out.push_str(to_text(d).trim_end());
        out.push('\n');
    }
    out
}

/// Сцена, как её набрали.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneText {
    /// Имя в коде из `[…]`; нет — сцена новая.
    pub id: Option<String>,
    pub title: String,
    pub place: String,
    pub about: String,
    pub body: String,
    /// Номер строки заголовка `=== …` (с 1).
    pub header_line: usize,
    /// Номер строки текста главы, с которой начинается `body` (с 1).
    pub first_line: usize,
}

fn err(line: usize, text: impl Into<String>) -> TextError {
    TextError {
        line,
        text: text.into(),
    }
}

/// Разрезать текст главы на сцены.
pub fn split(text: &str) -> Result<Vec<SceneText>, Vec<TextError>> {
    let mut out: Vec<SceneText> = Vec::new();
    let mut errors = Vec::new();
    // Ещё читаем строки «место:» и «о чём:» сразу под заголовком.
    let mut in_head = false;
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let t = raw.trim();
        if let Some(rest) = t.strip_prefix(SCENE) {
            let rest = rest.trim();
            let (title, id) = match rest.strip_suffix(']').and_then(|r| r.rsplit_once('[')) {
                Some((title, id)) => (title.trim(), Some(id.trim().to_string())),
                None => (rest, None),
            };
            if title.is_empty() {
                errors.push(err(line, "у сцены нет названия: «=== Название»"));
            }
            if let Some(id) = &id
                && !valid_id(id)
            {
                errors.push(err(
                    line,
                    format!("имя сцены «{id}»: только латиница, цифры, «_» и «.»"),
                ));
            }
            out.push(SceneText {
                id,
                title: title.to_string(),
                header_line: line,
                first_line: line + 1,
                ..Default::default()
            });
            in_head = true;
            continue;
        }
        let Some(scene) = out.last_mut() else {
            if !t.is_empty() {
                errors.push(err(line, "глава начинается со сцены: «=== Название»"));
            }
            continue;
        };
        if in_head {
            if let Some(p) = t.strip_prefix(PLACE) {
                scene.place = p.trim().to_string();
                scene.first_line = line + 1;
                continue;
            }
            if let Some(a) = t.strip_prefix(ABOUT) {
                scene.about = a.trim().to_string();
                scene.first_line = line + 1;
                continue;
            }
            in_head = false;
        }
        scene.body.push_str(raw);
        scene.body.push('\n');
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// Русские буквы латиницей — для имени новой сцены.
fn latin(c: char) -> &'static str {
    match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' | 'ё' | 'э' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' | 'й' | 'ы' => "i",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "h",
        'ц' => "c",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ю' => "yu",
        'я' => "ya",
        _ => "",
    }
}

/// Имя новой сцены из названия: «Кузнец прощается» → `kuznec_proshchaetsya`.
pub fn scene_id(title: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut s = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            s.push(c);
        } else if !latin(c).is_empty() {
            s.push_str(latin(c));
        } else if !s.ends_with('_') {
            s.push('_');
        }
    }
    let mut base = s.trim_matches('_').to_string();
    if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
        base = format!("scena_{base}").trim_end_matches('_').to_string();
    }
    (1..)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base}_{n}")
            }
        })
        .find(|id| !taken(id))
        .unwrap_or(base)
}

/// Пустой диалог для новой сцены.
fn fresh(id: &str) -> Dialog {
    Dialog {
        format: "reyvec-dialog".into(),
        version: VERSION,
        id: id.to_string(),
        title: String::new(),
        with: Vec::new(),
        about: String::new(),
        place: String::new(),
        start: String::new(),
        lines: LineSettings::default(),
        nodes: Vec::new(),
        notes: BTreeMap::new(),
        groups: Vec::new(),
    }
}

/// Диалоги главы из текста. `old` — все диалоги сюжета (имена новых сцен не должны с ними
/// совпасть). Ошибки — все сразу, с номерами строк текста главы.
pub fn chapter_from_text(
    text: &str,
    old: &BTreeMap<String, Dialog>,
) -> Result<Vec<Dialog>, Vec<TextError>> {
    let scenes = split(text)?;
    let mut errors = Vec::new();
    let mut out: Vec<Dialog> = Vec::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    for sc in scenes {
        let id = match &sc.id {
            Some(id) => id.clone(),
            None => scene_id(&sc.title, &|id| old.contains_key(id) || used.contains(id)),
        };
        if !used.insert(id.clone()) {
            errors.push(err(
                sc.first_line.saturating_sub(1),
                format!("сцена «{id}» в главе дважды"),
            ));
            continue;
        }
        let base = old.get(&id).cloned().unwrap_or_else(|| fresh(&id));
        let is_new = !old.contains_key(&id);
        match from_text(&sc.body, &base) {
            Ok(mut d) => {
                d.id = id;
                d.title = sc.title;
                d.place = sc.place;
                d.about = sc.about;
                if is_new {
                    // Кто говорит в новой сцене — её участники.
                    for n in &d.nodes {
                        if let Node::Line { who, .. } | Node::Generate { who, .. } = n
                            && !d.with.contains(who)
                        {
                            d.with.push(who.clone());
                        }
                    }
                }
                out.push(d);
            }
            Err(es) => errors.extend(es.into_iter().map(|e| TextError {
                line: e.line + sc.first_line - 1,
                text: e.text,
            })),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Story;

    #[test]
    fn chapter_goes_to_text_and_back_unchanged() {
        let (s, _) = Story::from_texts(crate::EXAMPLE);
        let ds: Vec<&Dialog> = s.dialogs.values().collect();
        let text = chapter_to_text(&ds);
        assert!(text.contains("=== Кузнец: приветствие [kuznec.privet]"));
        assert!(text.contains("место: kuznya"));
        let back = chapter_from_text(&text, &s.dialogs).unwrap();
        assert_eq!(back.len(), ds.len());
        for (a, b) in ds.iter().zip(&back) {
            assert_eq!(to_text(a), to_text(b), "{}", a.id);
            assert_eq!(
                (&a.title, &a.place, &a.about),
                (&b.title, &b.place, &b.about)
            );
            assert_eq!(a.with, b.with);
        }
    }

    #[test]
    fn new_scene_written_in_text_becomes_a_dialog() {
        let (s, _) = Story::from_texts(crate::EXAMPLE);
        let d = &s.dialogs["kuznec.ruda"];
        let mut text = chapter_to_text(&[d]);
        text.push_str(
            "\n=== Кузнец прощается\nместо: kuznya\n\n== nachalo\nkuznec: Ступай.\n-> konec\n\n== konec\nконец\n",
        );
        let back = chapter_from_text(&text, &s.dialogs).unwrap();
        assert_eq!(back.len(), 2);
        let new = &back[1];
        assert_eq!(new.id, "kuznec_proshchaetsya");
        assert_eq!(new.title, "Кузнец прощается");
        assert_eq!(new.place, "kuznya");
        assert_eq!(new.with, vec!["kuznec".to_string()]);
        assert_eq!(new.nodes.len(), 2);
    }

    #[test]
    fn errors_point_to_lines_of_the_whole_chapter() {
        let (s, _) = Story::from_texts(crate::EXAMPLE);
        let text = "=== Первая [a]\n\n== x\nkuznec: да\n-> a -> b -> c\n";
        let e = chapter_from_text(text, &s.dialogs).unwrap_err();
        // Лишняя стрелка — пятая строка главы, а не третья строка сцены.
        assert!(e.iter().any(|e| e.line == 5), "{e:?}");
        let e = chapter_from_text("просто текст\n", &s.dialogs).unwrap_err();
        assert_eq!(e[0].line, 1);
        let e = chapter_from_text("=== А [a]\n=== Б [a]\n", &s.dialogs).unwrap_err();
        assert!(e[0].text.contains("дважды"), "{e:?}");
        assert_eq!(scene_id("123", &|_| false), "scena_123");
        assert_eq!(scene_id("Сцена", &|id| id == "scena"), "scena_2");
    }
}
