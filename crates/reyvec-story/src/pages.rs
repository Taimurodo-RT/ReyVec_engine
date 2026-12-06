//! Свободные заметки (Сю.14), как в Obsidian: `story/notes/<имя>.md` — обычный текст с
//! заголовками, списками и ссылками `[[имя]]`. Игра их не читает: это записи автора о мире,
//! истории, местах и замыслах. Ссылка ведёт на другую заметку, персонажа, диалог,
//! задание или место; `[[kuznec|Кузнец]]` — ссылка с подписью, `[[Кузня#Утро]]` — к заголовку.
//!
//! Имя заметки — имя её файла: любые буквы (и кириллица), без знаков, которые Windows не
//! пускает в имена файлов, и без `[ ] # | ^`, которые значат что-то в ссылке.

use std::ops::Range;

use crate::Story;

/// Папка заметок в `story/`.
pub const DIR: &str = "notes";

/// Окончание файла заметки.
pub const EXT: &str = "md";

/// Ссылка в тексте заметки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageLink {
    /// Где стоит вся ссылка `[[…]]` (байты текста).
    pub range: Range<usize>,
    /// Куда ведёт: имя без `#части` и `|подписи`.
    pub target: String,
    /// Заголовок после `#`.
    pub part: Option<String>,
    /// Подпись после `|`.
    pub label: Option<String>,
}

impl PageLink {
    /// Что показать вместо ссылки при чтении.
    pub fn shown(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.target)
    }
}

/// Куда ведёт ссылка.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    Page(String),
    Character(String),
    Dialog(String),
    Quest(String),
    Location(String),
}

/// Все ссылки `[[…]]` текста по порядку. Ссылка не переходит на новую строку.
pub fn links(text: &str) -> Vec<PageLink> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("[[") {
        let start = from + i;
        let inner_from = start + 2;
        let Some(j) = text[inner_from..].find("]]") else {
            break;
        };
        let inner = &text[inner_from..inner_from + j];
        if inner.contains('\n') || inner.contains("[[") {
            // Незакрытая ссылка: ищем дальше со следующего `[[`.
            from = inner_from;
            continue;
        }
        let end = inner_from + j + 2;
        let (head, label) = match inner.split_once('|') {
            Some((h, l)) => (h, Some(l.trim().to_string()).filter(|l| !l.is_empty())),
            None => (inner, None),
        };
        let (target, part) = match head.split_once('#') {
            Some((t, p)) => (t, Some(p.trim().to_string()).filter(|p| !p.is_empty())),
            None => (head, None),
        };
        let target = target.trim().to_string();
        if !target.is_empty() {
            out.push(PageLink {
                range: start..end,
                target,
                part,
                label,
            });
        }
        from = end;
    }
    out
}

/// Недописанная ссылка перед курсором: `[[куз|` → (где начинается то, что набрано после
/// `[[`, набранное). Для подсказки имён при наборе.
pub fn typing_link(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let cursor = cursor.min(text.len());
    if !text.is_char_boundary(cursor) {
        return None;
    }
    let before = &text[..cursor];
    let open = before.rfind("[[")?;
    let typed = &before[open + 2..];
    if typed.contains("]]") || typed.contains('\n') || typed.contains('|') || typed.contains('#') {
        return None;
    }
    Some((open + 2, typed))
}

/// Можно ли так назвать заметку: `Err` — почему нельзя.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("пустое имя".into());
    }
    if name != name.trim() {
        return Err("пробел в начале или в конце имени".into());
    }
    if name.starts_with('.') {
        return Err("имя не может начинаться с точки".into());
    }
    let bad: &[char] = &[
        '/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']',
    ];
    if let Some(c) = name.chars().find(|c| bad.contains(c) || c.is_control()) {
        return Err(format!("знак «{c}» нельзя в имени заметки"));
    }
    if name.chars().count() > 120 {
        return Err("слишком длинное имя".into());
    }
    Ok(())
}

/// Поменять в тексте ссылки на `old` (то, куда ведут, целиком, без учёта регистра) на `new`;
/// подпись и `#часть` остаются. Сколько ссылок поменялось.
pub fn rename_links(text: &mut String, old: &str, new: &str) -> usize {
    let found = links(text)
        .into_iter()
        .filter(|l| same(&l.target, old))
        .collect();
    rewrite(text, found, new)
}

/// Переписать найденные ссылки на `new`, оставив подпись и `#часть`.
fn rewrite(text: &mut String, found: Vec<PageLink>, new: &str) -> usize {
    if found.is_empty() {
        return 0;
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for l in &found {
        out.push_str(&text[last..l.range.start]);
        out.push_str("[[");
        out.push_str(new);
        if let Some(p) = &l.part {
            out.push('#');
            out.push_str(p);
        }
        if let Some(lb) = &l.label {
            out.push('|');
            out.push_str(lb);
        }
        out.push_str("]]");
        last = l.range.end;
    }
    out.push_str(&text[last..]);
    *text = out;
    found.len()
}

/// Одно и то же имя без учёта регистра (`[[кузня]]` ведёт к «Кузня», как в Obsidian).
fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Метки заметки (Сю.18): `#глава1`, `#деревня/кузня` — решётка в начале слова, сразу за
/// ней буква. Заголовки (`# Текст`), код в обратных кавычках и блоки кода не считаются.
/// Без решётки, в нижнем регистре, без повторов, по порядку появления.
pub fn tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let mut code = false;
        let mut prev: Option<char> = None;
        let mut chars = line.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '`' {
                code = !code;
            } else if c == '#'
                && !code
                && !prev.is_some_and(|p| p.is_alphanumeric() || p == '#' || p == '&')
                && chars.peek().is_some_and(|(_, n)| n.is_alphabetic())
            {
                let rest = &line[i + 1..];
                let end = rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '/'))
                    .unwrap_or(rest.len());
                let tag = rest[..end].trim_end_matches('/').to_lowercase();
                if !tag.is_empty() && !out.contains(&tag) {
                    out.push(tag);
                }
            }
            prev = Some(c);
        }
    }
    out
}

/// Заголовки заметки (`#`, `##`, …): (уровень, текст, байт начала строки).
pub fn headings(text: &str) -> Vec<(usize, String, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut fence = false;
    for line in text.split_inclusive('\n') {
        let l = line.trim_end_matches(['\n', '\r']);
        if l.trim_start().starts_with("```") {
            fence = !fence;
        } else if !fence {
            let level = l.chars().take_while(|c| *c == '#').count();
            if (1..=6).contains(&level) && l[level..].starts_with(' ') {
                out.push((level, l[level..].trim().to_string(), at));
            }
        }
        at += line.len();
    }
    out
}

impl Story {
    /// Куда ведёт ссылка `[[target]]`: сначала заметка с таким именем, потом персонаж,
    /// диалог, задание по имени в коде, потом по имени персонажа и заголовкам (без учёта
    /// регистра).
    pub fn resolve_link(&self, target: &str) -> Option<Target> {
        let t = target.trim();
        if let Some(name) = self.pages.keys().find(|k| same(k, t)) {
            return Some(Target::Page(name.clone()));
        }
        if self.characters.contains_key(t) {
            return Some(Target::Character(t.into()));
        }
        if self.dialogs.contains_key(t) {
            return Some(Target::Dialog(t.into()));
        }
        if self.quests.contains_key(t) {
            return Some(Target::Quest(t.into()));
        }
        if self.locations.contains_key(t) {
            return Some(Target::Location(t.into()));
        }
        if let Some(c) = self.characters.values().find(|c| same(&c.name, t)) {
            return Some(Target::Character(c.id.clone()));
        }
        if let Some(d) = self
            .dialogs
            .values()
            .find(|d| !d.title.is_empty() && same(&d.title, t))
        {
            return Some(Target::Dialog(d.id.clone()));
        }
        if let Some(q) = self
            .quests
            .values()
            .find(|q| !q.title.is_empty() && same(&q.title, t))
        {
            return Some(Target::Quest(q.id.clone()));
        }
        if let Some(l) = self.locations.values().find(|l| same(&l.name, t)) {
            return Some(Target::Location(l.id.clone()));
        }
        None
    }

    /// На что ссылается заметка (без повторов, по порядку в тексте). Ссылки в никуда
    /// пропущены.
    pub fn page_links(&self, name: &str) -> Vec<Target> {
        let mut out: Vec<Target> = Vec::new();
        for l in links(self.pages.get(name).map_or("", String::as_str)) {
            if let Some(t) = self.resolve_link(&l.target)
                && !out.contains(&t)
                && t != Target::Page(name.into())
            {
                out.push(t);
            }
        }
        out
    }

    /// Заметки, которые ссылаются на `t`: (имя заметки, сколько раз).
    pub fn pages_linking(&self, t: &Target) -> Vec<(String, usize)> {
        self.pages
            .iter()
            .filter_map(|(name, text)| {
                let n = links(text)
                    .iter()
                    .filter(|l| self.resolve_link(&l.target).as_ref() == Some(t))
                    .count();
                (n > 0 && *t != Target::Page(name.clone())).then(|| (name.clone(), n))
            })
            .collect()
    }

    /// Файл заметки относительно `story/`.
    pub fn page_file(&self, name: &str) -> String {
        self.files
            .get(&format!("p:{name}"))
            .cloned()
            .unwrap_or_else(|| format!("{DIR}/{name}.{EXT}"))
    }

    /// Свободное имя для новой заметки: «Без названия», «Без названия 2», …
    pub fn free_page_name(&self, base: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    base.to_string()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|n| !self.pages.keys().any(|k| same(k, n)))
            .unwrap_or_default()
    }

    /// Можно ли переименовать заметку `old` в `new`.
    pub fn can_rename_page(&self, old: &str, new: &str) -> Result<(), String> {
        if !self.pages.contains_key(old) {
            return Err(format!("нет заметки «{old}»"));
        }
        check_name(new)?;
        if old != new && self.pages.keys().any(|k| k != old && same(k, new)) {
            return Err(format!("заметка «{new}» уже есть"));
        }
        Ok(())
    }

    /// Переименовать заметку: её файл переезжает, ссылки на неё в других заметках
    /// правятся. Ответ: какие заметки переписать (по новым именам) и (старый, новый)
    /// файл. Файлы не пишутся.
    pub fn rename_page(
        &mut self,
        old: &str,
        new: &str,
    ) -> Result<(Vec<String>, (String, String)), String> {
        self.can_rename_page(old, new)?;
        let from = self.page_file(old);
        let text = self.pages.remove(old).unwrap_or_default();
        self.files.remove(&format!("p:{old}"));
        // Сю.18: заметка в подпапке остаётся в ней.
        let folder = from.rsplit_once('/').map_or(DIR, |(d, _)| d);
        let to = format!("{folder}/{new}.{EXT}");
        self.pages.insert(new.into(), text);
        self.files.insert(format!("p:{new}"), to.clone());
        let mut touched = vec![new.to_string()];
        for (name, text) in &mut self.pages {
            if rename_links(text, old, new) > 0 && !touched.contains(name) {
                touched.push(name.clone());
            }
        }
        Ok((touched, (from, to)))
    }

    /// Переименовали персонажа, диалог или задание: ссылки по старому имени в заметках
    /// ведут на новое. Какие заметки поменялись.
    pub(crate) fn rename_in_pages(&mut self, old: &str, new: &str) -> (Vec<String>, usize) {
        let mut touched = Vec::new();
        let mut n = 0;
        for (name, text) in &mut self.pages {
            // Имя в коде совпадает точно: ссылку на заметку «Kuznec» не трогаем.
            let found: Vec<PageLink> = links(text)
                .into_iter()
                .filter(|l| l.target == old)
                .collect();
            if !found.is_empty() {
                n += rewrite(text, found, new);
                touched.push(name.clone());
            }
        }
        (touched, n)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tags_are_words_after_a_hash() {
        let text = "# Заголовок\n#глава1 и #Деревня/кузня, ещё #глава1.\n\
                    Не метка: a#b, `#код`, ## Тоже заголовок, #1, [[x#часть]]\n\
                    ```\n#внутри_кода\n```\n- [ ] #дело";
        assert_eq!(tags(text), ["глава1", "деревня/кузня", "дело"]);
    }

    use super::*;
    use crate::EXAMPLE;

    fn example() -> Story {
        Story::from_texts(EXAMPLE).0
    }

    #[test]
    fn links_with_labels_parts_and_broken_ones() {
        let t = "Кузнец [[kuznec|Кузнец]] живёт в [[Кузня#Утро]].\n[[не закрыта\n[[ ]] и [[mech]]";
        let l = links(t);
        let got: Vec<_> = l
            .iter()
            .map(|l| (l.target.as_str(), l.part.as_deref(), l.label.as_deref()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("kuznec", None, Some("Кузнец")),
                ("Кузня", Some("Утро"), None),
                ("mech", None, None),
            ]
        );
        assert_eq!(&t[l[0].range.clone()], "[[kuznec|Кузнец]]");
        assert_eq!(l[0].shown(), "Кузнец");
    }

    #[test]
    fn typing_link_before_cursor() {
        let t = "Идёт к [[куз";
        assert_eq!(
            typing_link(t, t.len()),
            Some((t.len() - "куз".len(), "куз"))
        );
        assert_eq!(typing_link("[[a]] b", 7), None);
        assert_eq!(typing_link("[[a|подпись", 11), None);
        assert_eq!(typing_link("нет ссылки", 5), None);
    }

    #[test]
    fn names_of_notes() {
        assert!(check_name("Кузня и окрестности").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name(" Кузня").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a#b").is_err());
        assert!(check_name(".скрытая").is_err());
    }

    /// Ссылка ведёт на заметку, персонажа, диалог, задание — по имени в коде и по
    /// названию; заметка примера знает свои ссылки, а персонаж — кто ссылается на него.
    #[test]
    fn example_note_links_resolve() {
        let s = example();
        assert!(s.pages.contains_key("Кузня"), "{:?}", s.pages.keys());
        assert_eq!(
            s.resolve_link("kuznec"),
            Some(Target::Character("kuznec".into()))
        );
        assert_eq!(
            s.resolve_link("кузнец борис"),
            Some(Target::Character("kuznec".into())),
            "по имени персонажа без учёта регистра"
        );
        assert_eq!(s.resolve_link("кузня"), Some(Target::Page("Кузня".into())));
        assert_eq!(s.resolve_link("mech"), Some(Target::Quest("mech".into())));
        assert_eq!(s.resolve_link("нет такого"), None);
        let out = s.page_links("Кузня");
        assert!(out.contains(&Target::Character("kuznec".into())), "{out:?}");
        assert!(out.contains(&Target::Quest("mech".into())), "{out:?}");
        assert_eq!(
            s.pages_linking(&Target::Character("uchenik".into())),
            vec![("Кузня".to_string(), 1)]
        );
    }

    /// Переименование заметки правит ссылки на неё (подпись и часть остаются), а
    /// переименование персонажа — ссылки по его имени в коде.
    #[test]
    fn renames_fix_links_in_notes() {
        let mut s = example();
        s.pages.insert(
            "Деревня".into(),
            "Рядом [[Кузня]], утром [[кузня#Утро|кузня с утра]].".into(),
        );
        let (touched, (from, to)) = s.rename_page("Кузня", "Старая кузня").unwrap();
        assert_eq!(from, "notes/Кузня.md");
        assert_eq!(to, "notes/Старая кузня.md");
        assert!(touched.contains(&"Деревня".to_string()));
        assert_eq!(
            s.pages["Деревня"],
            "Рядом [[Старая кузня]], утром [[Старая кузня#Утро|кузня с утра]]."
        );
        assert!(s.can_rename_page("Деревня", "старая КУЗНЯ").is_err());
        let r = s
            .rename(crate::rename::Kind::Character, "kuznec", "kuznec_ivan")
            .unwrap();
        assert!(r.pages.contains(&"Старая кузня".to_string()), "{r:?}");
        assert!(s.pages["Старая кузня"].contains("[[kuznec_ivan|"));
    }

    #[test]
    fn headings_skip_code() {
        let t = "# Кузня\nтекст\n## Утро\n```\n# не заголовок\n```\n###Тоже не\n";
        let h: Vec<_> = headings(t).into_iter().map(|(l, t, _)| (l, t)).collect();
        assert_eq!(h, vec![(1, "Кузня".into()), (2, "Утро".into())]);
    }

    #[test]
    fn free_names() {
        let mut s = Story::default();
        assert_eq!(s.free_page_name("Без названия"), "Без названия");
        s.pages.insert("Без названия".into(), String::new());
        assert_eq!(s.free_page_name("Без названия"), "Без названия 2");
    }
}
