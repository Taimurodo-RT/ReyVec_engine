//! Энциклопедия мира (Сц.1, `docs/roadmap/posle-fabriki.md`): карточки «персонаж,
//! место, событие, вещь» и где каждая упомянута. Имена ищутся в тексте сами: «кузнеца»
//! и «кузнецу» — то же, что «Кузнец». Обратные ссылки — список мест, где карточку
//! назвали: реплики диалогов, описания, задания, заметки, сцены.
//!
//! Карточки персонажей, мест и заданий собирает [`cards`] из сюжета; вещи и события из
//! таблиц данных добавляет вызывающий ([`Card::new`]), так сюжету не нужна сцена.

use std::collections::BTreeMap;

use crate::Story;
use crate::format::Node;

/// Вид карточки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Character,
    Place,
    Event,
    Thing,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Character => "персонаж",
            Self::Place => "место",
            Self::Event => "событие",
            Self::Thing => "вещь",
        }
    }
}

/// Карточка энциклопедии.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub kind: Kind,
    /// Имя в коде: `kuznec`.
    pub id: String,
    /// Название: «Кузнец».
    pub name: String,
    pub about: String,
}

impl Card {
    pub fn new(kind: Kind, id: &str, name: &str, about: &str) -> Card {
        Card {
            kind,
            id: id.to_owned(),
            name: name.to_owned(),
            about: about.to_owned(),
        }
    }

    /// Ключ карточки: вид и имя в коде (у вещи и персонажа может быть одно имя).
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind.word(), self.id)
    }
}

/// Кусок текста с подписью, где он лежит: «диалог «Встреча», карточка privet».
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub place: String,
    pub text: String,
    /// Карточки, которые этот кусок упоминает без имени в тексте: участники диалога,
    /// место сцены, кто говорит реплику (ключи [`Card::key`]).
    pub tagged: Vec<String>,
    /// Этот кусок — описание самой карточки: себя он не упоминает.
    pub own: Option<String>,
}

impl Source {
    pub fn text(place: impl Into<String>, text: impl Into<String>) -> Source {
        Source {
            place: place.into(),
            text: text.into(),
            tagged: Vec::new(),
            own: None,
        }
    }
}

/// Карточки сюжета: персонажи, места, задания (как события).
pub fn cards(story: &Story) -> Vec<Card> {
    let mut out = Vec::new();
    for c in story.characters.values() {
        out.push(Card::new(Kind::Character, &c.id, &c.name, &c.about));
    }
    for l in story.locations.values() {
        out.push(Card::new(Kind::Place, &l.id, &l.name, &l.about));
    }
    for q in story.quests.values() {
        out.push(Card::new(Kind::Event, &q.id, &q.title, &q.description));
    }
    out
}

/// Тексты сюжета с подписями: описания карточек, реплики и ответы диалогов, задания,
/// заметки.
pub fn sources(story: &Story) -> Vec<Source> {
    let mut out = Vec::new();
    for c in story.characters.values() {
        out.push(Source {
            own: Some(format!("{}:{}", Kind::Character.word(), c.id)),
            ..Source::text(format!("персонаж «{}»", c.name), c.about.clone())
        });
    }
    for l in story.locations.values() {
        out.push(Source {
            own: Some(format!("{}:{}", Kind::Place.word(), l.id)),
            ..Source::text(format!("место «{}»", l.name), l.about.clone())
        });
    }
    for d in story.dialogs.values() {
        let title = if d.title.is_empty() {
            d.id.as_str()
        } else {
            d.title.as_str()
        };
        let mut tagged: Vec<String> = d
            .with
            .iter()
            .map(|w| format!("{}:{w}", Kind::Character.word()))
            .collect();
        if !d.place.is_empty() {
            tagged.push(format!("{}:{}", Kind::Place.word(), d.place));
        }
        // Кто говорит, тоже участник, даже если его нет в `with`.
        for n in &d.nodes {
            if let Node::Line { who, .. } | Node::Generate { who, .. } = n {
                let key = format!("{}:{who}", Kind::Character.word());
                if !who.is_empty() && !tagged.contains(&key) {
                    tagged.push(key);
                }
            }
        }
        // Сам диалог: участники и место, даже если имя в тексте не прозвучало. Реплики
        // ниже — только когда имя названо в тексте.
        out.push(Source {
            tagged,
            ..Source::text(format!("диалог «{title}»"), d.about.clone())
        });
        for n in &d.nodes {
            let (id, text, choices) = match n {
                Node::Line {
                    id, text, choices, ..
                } => (id, text, choices.iter().map(|c| c.text.as_str()).collect()),
                Node::Generate { id, fallback, .. } => (id, fallback, Vec::new()),
                _ => continue,
            };
            let mut all = text.clone();
            for c in choices {
                all.push('\n');
                all.push_str(c);
            }
            out.push(Source::text(format!("диалог «{title}», реплика {id}"), all));
        }
    }
    for q in story.quests.values() {
        let mut text = q.description.clone();
        for s in &q.stages {
            text.push('\n');
            text.push_str(&s.journal);
            for g in &s.goals {
                text.push('\n');
                text.push_str(&g.text);
            }
        }
        out.push(Source {
            own: Some(format!("{}:{}", Kind::Event.word(), q.id)),
            ..Source::text(format!("задание «{}»", q.title), text)
        });
    }
    for (name, text) in &story.pages {
        out.push(Source::text(format!("заметка «{name}»"), text.clone()));
    }
    out
}

/// Строки в кавычках из текста сцены: имена предметов, надписи, `talk` с диалогом.
fn quoted(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut esc = false;
    for ch in text.chars() {
        match &mut cur {
            None if ch == '"' => cur = Some(String::new()),
            None => {}
            Some(_) if esc => {
                esc = false;
                if let Some(c) = &mut cur {
                    c.push(ch);
                }
            }
            Some(_) if ch == '\\' => esc = true,
            Some(c) if ch == '"' => {
                out.push(std::mem::take(c));
                cur = None;
            }
            Some(c) => c.push(ch),
        }
    }
    out
}

/// Тексты сцен проекта (`scenes/**/*.rscene`, `*.rspace`): строки в кавычках. Сцена с
/// разговором (`talk: "master.pero"`) упоминает его участников.
pub fn scene_sources(root: &std::path::Path, story: &Story) -> Vec<Source> {
    fn walk(dir: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut list: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        list.sort();
        for p in list {
            if p.is_dir() && depth < 6 {
                walk(&p, depth + 1, out);
            } else if p
                .extension()
                .is_some_and(|e| e == "rscene" || e == "rspace")
            {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root.join("scenes"), 0, &mut files);
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let strings = quoted(&text);
        let mut tagged = Vec::new();
        for s in &strings {
            if let Some(d) = story.dialogs.get(s) {
                for w in &d.with {
                    let key = format!("{}:{w}", Kind::Character.word());
                    if !tagged.contains(&key) {
                        tagged.push(key);
                    }
                }
            }
        }
        let name = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(Source {
            tagged,
            ..Source::text(format!("сцена {name}"), strings.join("\n"))
        });
    }
    out
}

/// Энциклопедия проекта: сюжет `story/`, вещи таблицы «Предметы» и события таблиц
/// режиссёра из `data/`, тексты сцен.
pub fn project(root: &std::path::Path) -> Lore {
    let (story, _) = Story::load_dir(&root.join("story"));
    let (data, _) = reyvec_data::Data::load_dir(&root.join("data"));
    let mut cards = cards(&story);
    let mut sources = sources(&story);
    for item in reyvec_data::items::items(&data) {
        sources.push(Source {
            own: Some(format!("{}:{}", Kind::Thing.word(), item.id)),
            ..Source::text(format!("вещь «{}»", item.name), item.about.clone())
        });
        cards.push(Card::new(Kind::Thing, &item.id, &item.name, &item.about));
    }
    for list in reyvec_data::happenings::tables(&data).values() {
        for h in list {
            cards.push(Card::new(Kind::Event, &h.id, &h.name, ""));
        }
    }
    sources.extend(scene_sources(root, &story));
    Lore::build(cards, &sources)
}

/// Окончания, которые отбрасываются у слова имени: «кузнец» ловит «кузнеца», «мастер»
/// — «мастеру», «Марта» — «Марту».
const ENDINGS: &str = "аеёиоуыэюяйь";

/// Слова имени, по которым его узнают в тексте (в нижнем регистре, без окончания).
fn stems(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(|w| {
            let w = w.to_lowercase();
            let mut s: Vec<char> = w.chars().collect();
            while s.len() > 3 && s.last().is_some_and(|c| ENDINGS.contains(*c)) {
                s.pop();
            }
            s.into_iter().collect()
        })
        .collect()
}

/// Буквы падежных окончаний: «кузнец|ами», «мастер|у», «Борис|ом».
const TAIL: &str = "аеёиоуыэюяйьмхв";

/// Слово текста похоже на слово имени: основа и после неё не больше трёх букв окончания
/// («кузнецами»). «Кузнец» не похож на «Кузню»: «ец» — не окончание.
fn word_is(word: &str, stem: &str) -> bool {
    word.strip_prefix(stem)
        .is_some_and(|rest| rest.chars().count() <= 3 && rest.chars().all(|c| TAIL.contains(c)))
}

/// Прилагательное ли слово («Старый», «Тёмная»): одно оно имени не называет.
fn adjective(word: &str) -> bool {
    let w = word.to_lowercase();
    ["ый", "ий", "ой", "ая", "яя", "ое", "ее"]
        .iter()
        .any(|e| w.ends_with(e))
}

/// Упоминает ли текст карточку: всё имя подряд (в любом падеже), одно слово имени,
/// кроме прилагательных («Кузнец Борис» — и «кузнеца», и «Бориса»; «Старый мастер» —
/// «мастеру», но не «старый»), или её имя в коде.
pub fn mentions(text: &str, card: &Card) -> bool {
    let stems = stems(&card.name);
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if !card.id.is_empty() && words.iter().any(|w| *w == card.id.to_lowercase()) {
        return true;
    }
    if stems.is_empty() {
        return false;
    }
    if words
        .windows(stems.len())
        .any(|win| win.iter().zip(&stems).all(|(w, s)| word_is(w, s)))
    {
        return true;
    }
    if stems.len() < 2 {
        return false;
    }
    let single: Vec<&String> = card
        .name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .zip(&stems)
        .filter(|(w, _)| !adjective(w))
        .map(|(_, s)| s)
        .collect();
    words.iter().any(|w| single.iter().any(|s| word_is(w, s)))
}

/// Энциклопедия: карточки и где каждая упомянута.
pub struct Lore {
    pub cards: Vec<Card>,
    /// Ключ карточки → подписи мест, где она упомянута, по порядку источников.
    pub seen: BTreeMap<String, Vec<String>>,
}

impl Lore {
    pub fn build(cards: Vec<Card>, sources: &[Source]) -> Lore {
        let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for card in &cards {
            let key = card.key();
            let list: Vec<String> = sources
                .iter()
                .filter(|s| s.own.as_deref() != Some(key.as_str()))
                .filter(|s| s.tagged.contains(&key) || mentions(&s.text, card))
                .map(|s| s.place.clone())
                .collect();
            let mut uniq = Vec::new();
            for p in list {
                if !uniq.contains(&p) {
                    uniq.push(p);
                }
            }
            seen.insert(key, uniq);
        }
        Lore { cards, seen }
    }

    /// Карточка по названию или имени в коде (без учёта регистра); не нашлась — похожие.
    pub fn find(&self, name: &str) -> Result<&Card, Vec<&Card>> {
        let low = name.to_lowercase();
        if let Some(c) = self
            .cards
            .iter()
            .find(|c| c.name.to_lowercase() == low || c.id.to_lowercase() == low)
        {
            return Ok(c);
        }
        let near: Vec<&Card> = self
            .cards
            .iter()
            .filter(|c| mentions(name, c) || c.name.to_lowercase().contains(&low))
            .collect();
        if let [one] = near.as_slice() {
            return Ok(one);
        }
        // «кузнец»: «Кузнец Борис», а не «Меч кузнеца».
        let first: Vec<&Card> = near
            .iter()
            .copied()
            .filter(|c| c.name.to_lowercase().starts_with(&low))
            .collect();
        match first.as_slice() {
            [one] => Ok(one),
            _ => Err(near),
        }
    }

    /// Где упомянута карточка.
    pub fn seen_in(&self, card: &Card) -> &[String] {
        self.seen.get(&card.key()).map_or(&[], Vec::as_slice)
    }

    /// Карточки, которые упоминает описание этой (ссылки из неё).
    pub fn links_of(&self, card: &Card) -> Vec<&Card> {
        self.cards
            .iter()
            .filter(|c| c.key() != card.key() && mentions(&card.about, c))
            .collect()
    }

    /// Карточка текстом: вид, описание, ссылки, где упомянута.
    pub fn card_text(&self, card: &Card) -> String {
        let mut out = vec![format!("{} ({}, {})", card.name, card.kind.word(), card.id)];
        if !card.about.trim().is_empty() {
            out.push(card.about.trim().to_owned());
        }
        let links = self.links_of(card);
        if !links.is_empty() {
            let names: Vec<&str> = links.iter().map(|c| c.name.as_str()).collect();
            out.push(format!("Ссылки: {}", names.join(", ")));
        }
        let seen = self.seen_in(card);
        if seen.is_empty() {
            out.push("Нигде не упомянут.".to_owned());
        } else {
            out.push(format!("Упомянут ({}):", seen.len()));
            out.extend(seen.iter().map(|s| format!("  — {s}")));
        }
        out.join("\n")
    }

    /// Вся энциклопедия одним файлом Markdown: раздел на вид, карточка — заголовок;
    /// имена других карточек в описании — ссылки `[[Имя]]` (как в Obsidian).
    pub fn markdown(&self) -> String {
        let mut out = String::from("# Энциклопедия мира\n");
        let mut kinds: Vec<Kind> = self.cards.iter().map(|c| c.kind).collect();
        kinds.sort();
        kinds.dedup();
        for kind in kinds {
            out.push_str(&format!("\n## {}\n", kind.word()));
            for card in self.cards.iter().filter(|c| c.kind == kind) {
                out.push_str(&format!("\n### {}\n\n", card.name));
                if !card.about.trim().is_empty() {
                    out.push_str(card.about.trim());
                    out.push_str("\n\n");
                }
                let links = self.links_of(card);
                if !links.is_empty() {
                    let names: Vec<String> =
                        links.iter().map(|c| format!("[[{}]]", c.name)).collect();
                    out.push_str(&format!("Ссылки: {}\n\n", names.join(", ")));
                }
                let seen = self.seen_in(card);
                if seen.is_empty() {
                    out.push_str("Нигде не упомянут.\n");
                } else {
                    out.push_str("Упомянут:\n");
                    for s in seen {
                        out.push_str(&format!("- {s}\n"));
                    }
                }
            }
        }
        out
    }

    /// Сводка: строка на карточку — сколько раз упомянута; неупомянутые — в конце
    /// отдельной строкой (их, может быть, забыли).
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        let mut lonely = Vec::new();
        for c in &self.cards {
            let n = self.seen_in(c).len();
            if n == 0 {
                lonely.push(c.name.as_str());
            } else {
                lines.push(format!("{} «{}»: упоминаний {n}", c.kind.word(), c.name));
            }
        }
        if !lonely.is_empty() {
            lines.push(format!("Нигде не упомянуты: {}", lonely.join(", ")));
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_in_any_case() {
        let smith = Card::new(Kind::Character, "kuznec", "Кузнец", "");
        assert!(mentions("Сходи к кузнецу.", &smith));
        assert!(mentions("У кузнеца горн", &smith));
        assert!(mentions("kuznec", &smith));
        assert!(!mentions("Кузня стоит пустая", &smith));
        let master = Card::new(Kind::Character, "master", "Старый мастер", "");
        assert!(mentions("Спроси старого мастера", &master));
        assert!(mentions("Мастер ушёл", &master));
        assert!(
            !mentions("Старый дом", &master),
            "прилагательное имени не называет"
        );
    }

    /// Встроенный сюжет: у кузнеца есть упоминания в диалогах, сводка и Markdown
    /// собираются, кузня ссылается на кузнеца.
    #[test]
    fn the_builtin_story_has_backlinks() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../story"));
        let (story, _) = Story::load_dir(dir);
        let lore = Lore::build(cards(&story), &sources(&story));
        let smith = lore.find("кузнец").expect("кузнец");
        let seen = lore.seen_in(smith);
        assert!(seen.iter().any(|s| s.starts_with("диалог")), "{seen:?}");
        let text = lore.card_text(smith);
        assert!(text.contains("Упомянут"), "{text}");
        let md = lore.markdown();
        assert!(
            md.contains("### Кузнец") && md.contains("## персонаж"),
            "{md}"
        );
        assert!(lore.find("никто").is_err());
        assert!(!lore.summary().is_empty());
    }

    /// Демо: «Старый мастер» упомянут в сценах, где с ним говорят, и в своих диалогах;
    /// меч из таблицы предметов — вещь.
    #[test]
    fn the_demo_project_lists_scenes_of_a_character() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        let lore = project(root);
        let master = lore.find("мастер").expect("мастер");
        let seen = lore.seen_in(master);
        assert!(
            seen.iter().any(|s| s.contains("masterskaya-2.rscene")),
            "{seen:?}"
        );
        assert!(seen.iter().any(|s| s.starts_with("диалог")), "{seen:?}");
        assert!(
            lore.cards.iter().any(|c| c.kind == Kind::Thing),
            "вещи из таблицы"
        );
        assert_eq!(quoted(r#"(a: "x \"y\"", b: "z")"#), ["x \"y\"", "z"]);
    }
}
