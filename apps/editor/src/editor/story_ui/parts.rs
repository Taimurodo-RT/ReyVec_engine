//! Конструктор персонажа (Сю.34): лист собирается из блоков. Новый персонаж — пустая
//! страница с именем и цветом; разделы сюжета (характер, портреты, отношения…) и
//! игровые блоки из `data/bloki` добавляются кнопкой «+ Блок», порядок меняется
//! перетаскиванием за ручку. Порядок хранится в `Character::parts`; у старых файлов без
//! него лист показывает заполненное.

use egui::Color32;
use reyvec_story::Character;

use crate::editor::theme::*;

/// Раздел сюжета на листе персонажа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    About,
    Lines,
    Portraits,
    Relations,
    Day,
    Chats,
    Memory,
}

impl Section {
    pub(super) const ALL: [Section; 7] = [
        Section::About,
        Section::Lines,
        Section::Portraits,
        Section::Relations,
        Section::Day,
        Section::Chats,
        Section::Memory,
    ];

    /// Имя в файле (`parts`).
    pub(super) fn id(self) -> &'static str {
        match self {
            Section::About => "harakter",
            Section::Lines => "rech",
            Section::Portraits => "portrety",
            Section::Relations => "otnosheniya",
            Section::Day => "rasporyadok",
            Section::Chats => "razgovory",
            Section::Memory => "pamyat",
        }
    }

    pub(super) fn of(id: &str) -> Option<Section> {
        Section::ALL.into_iter().find(|s| s.id() == id)
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Section::About => "Характер",
            Section::Lines => "Как говорит",
            Section::Portraits => "Портреты",
            Section::Relations => "Отношения",
            Section::Day => "Распорядок дня",
            Section::Chats => "Разговоры с другими",
            Section::Memory => "Память",
        }
    }

    /// Одна строка для меню «+ Блок».
    pub(super) fn about(self) -> &'static str {
        match self {
            Section::About => "кто он, чего хочет, как держится",
            Section::Lines => "окно реплик, настроение, голос по умолчанию",
            Section::Portraits => "картинки по настроениям",
            Section::Relations => "как относится к другим в начале игры",
            Section::Day => "где и чем занят по часам",
            Section::Chats => "о чём говорит с другими без игрока",
            Section::Memory => "что запоминает в игре",
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Section::About => "scroll-text",
            Section::Lines => "message-square",
            Section::Portraits => "image",
            Section::Relations => "heart-handshake",
            Section::Day => "clock",
            Section::Chats => "messages-square",
            Section::Memory => "brain",
        }
    }

    /// Цвет полоски карточки (кроме характера и портретов — они цвета персонажа).
    pub(super) fn accent(self, own: Color32) -> Color32 {
        match self {
            Section::About | Section::Portraits => own,
            Section::Lines => KIND_SCRIPT,
            Section::Relations => GOOD,
            Section::Day => ACCENT,
            Section::Chats => SELECT,
            Section::Memory => KIND_PLAYER,
        }
    }

    /// Есть ли в разделе что-то своё (такой раздел на листе виден всегда). Портреты —
    /// картинки на диске: `portraits` — их у персонажа есть.
    pub(super) fn filled(self, c: &Character, portraits: bool) -> bool {
        match self {
            Section::About => !c.about.trim().is_empty(),
            Section::Lines => c.lines != reyvec_story::LineSettings::default(),
            Section::Portraits => portraits,
            Section::Relations => !c.relations.is_empty(),
            Section::Day => !c.day.is_empty(),
            Section::Chats => !c.chats.is_empty(),
            Section::Memory => false,
        }
    }

    /// Стереть то, что раздел хранит в файле персонажа (картинки портретов остаются).
    pub(super) fn clear(self, c: &mut Character) {
        match self {
            Section::About => c.about.clear(),
            Section::Lines => c.lines = reyvec_story::LineSettings::default(),
            Section::Relations => c.relations.clear(),
            Section::Day => c.day.clear(),
            Section::Chats => c.chats.clear(),
            Section::Portraits | Section::Memory => {}
        }
    }
}

/// Блок на листе: раздел сюжета или игровой блок вида из `data/bloki`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Story(Section),
    Block(String),
}

impl Part {
    pub(super) fn of(id: &str) -> Part {
        Section::of(id).map_or_else(|| Part::Block(id.to_string()), Part::Story)
    }

    pub(super) fn id(&self) -> &str {
        match self {
            Part::Story(s) => s.id(),
            Part::Block(b) => b,
        }
    }
}

/// Блоки листа по порядку: записанные в `parts`, а за ними всё заполненное, чего там
/// нет (данные не прячутся никогда; портреты — только у старых файлов без `parts`).
pub(super) fn order(c: &Character, portraits: bool) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for id in &c.parts {
        let p = Part::of(id);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    let fresh = c.parts.is_empty();
    for s in Section::ALL {
        let has = match s {
            Section::Portraits => fresh && portraits,
            _ => s.filled(c, portraits),
        };
        if has && !out.contains(&Part::Story(s)) {
            out.push(Part::Story(s));
        }
    }
    for b in c.blocks.keys() {
        let p = Part::Block(b.clone());
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Что сделать с блоками листа (после кадра).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Change {
    Add(Part),
    /// Блоки набора (Сю.34б), которых ещё нет.
    AddMany(Vec<Part>),
    Remove(Part),
    /// Блок с места `from` встаёт перед блоком на месте `to` (`to` = длина — в конец).
    Move {
        from: usize,
        to: usize,
    },
}

/// Применяет правку и записывает порядок в `parts`. `portraits` — есть ли картинки.
pub(super) fn apply(c: &mut Character, portraits: bool, change: Change) {
    let mut list = order(c, portraits);
    match change {
        Change::Add(p) => {
            if let Part::Block(b) = &p {
                c.blocks.entry(b.clone()).or_default();
            }
            if !list.contains(&p) {
                list.push(p);
            }
        }
        Change::AddMany(many) => {
            for p in many {
                if let Part::Block(b) = &p {
                    c.blocks.entry(b.clone()).or_default();
                }
                if !list.contains(&p) {
                    list.push(p);
                }
            }
        }
        Change::Remove(p) => {
            match &p {
                Part::Story(s) => s.clear(c),
                Part::Block(b) => {
                    c.blocks.remove(b);
                }
            }
            list.retain(|x| *x != p);
        }
        Change::Move { from, to } => {
            if from < list.len() && to <= list.len() && from != to && from + 1 != to {
                let p = list.remove(from);
                let to = if to > from { to - 1 } else { to };
                list.insert(to, p);
            }
        }
    }
    c.parts = list.iter().map(|p| p.id().to_string()).collect();
}

/// Набор блоков под жанр игры (Сю.34б): с ним создаётся новый персонаж, его же можно
/// добавить готовому («+ Блок» → «Набор»). Набор проекта — в `story/nabor.ron`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum Preset {
    #[default]
    Empty,
    Novel,
    Rpg,
}

/// Файл набора проекта (читает только редактор).
const PRESET_FILE: &str = "nabor.ron";

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct PresetFile {
    nabor: Preset,
}

impl Preset {
    pub(super) const ALL: [Preset; 3] = [Preset::Novel, Preset::Rpg, Preset::Empty];

    pub(super) fn title(self) -> &'static str {
        match self {
            Preset::Empty => "Пустой",
            Preset::Novel => "Визуальная новелла",
            Preset::Rpg => "РПГ",
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Preset::Empty => "square",
            Preset::Novel => "book-open",
            Preset::Rpg => "swords",
        }
    }

    /// Блоки набора. Игровые блоки — только те, чей вид есть в `data/bloki` (`kinds`).
    pub(super) fn parts(self, kinds: &[String]) -> Vec<Part> {
        let story = |s: &[Section]| s.iter().copied().map(Part::Story).collect::<Vec<_>>();
        match self {
            Preset::Empty => Vec::new(),
            Preset::Novel => story(&[Section::Portraits, Section::About, Section::Lines]),
            Preset::Rpg => {
                let mut out = story(&[
                    Section::Portraits,
                    Section::About,
                    Section::Relations,
                    Section::Day,
                    Section::Memory,
                ]);
                out.extend(
                    ["harakteristiki"]
                        .into_iter()
                        .filter(|k| kinds.iter().any(|x| x == k))
                        .map(|k| Part::Block(k.to_string())),
                );
                out
            }
        }
    }

    /// Что в наборе, одной строкой (для меню).
    pub(super) fn about(self, kinds: &[String]) -> String {
        let p = self.parts(kinds);
        if p.is_empty() {
            return "только имя и цвет".into();
        }
        p.iter()
            .map(|p| match p {
                Part::Story(s) => s.title().to_lowercase(),
                Part::Block(b) => b.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub(super) fn load(story: &std::path::Path) -> Preset {
        std::fs::read_to_string(story.join(PRESET_FILE))
            .ok()
            .and_then(|t| ron::from_str::<PresetFile>(&t).ok())
            .map(|f| f.nabor)
            .unwrap_or_default()
    }

    pub(super) fn save(self, story: &std::path::Path) -> std::io::Result<()> {
        let text =
            ron::ser::to_string(&PresetFile { nabor: self }).map_err(std::io::Error::other)?;
        crate::editor::disk::write(
            story.join(PRESET_FILE),
            format!(
                "// Набор блоков для новых персонажей «Сюжета» (Сю.34б): читает только редактор.\n{text}\n"
            ),
        )
    }
}

/// Добавляет персонажу блоки набора, которых у него ещё нет (свои не трогает).
pub(super) fn add_preset(c: &mut Character, portraits: bool, preset: Preset, kinds: &[String]) {
    apply(c, portraits, Change::AddMany(preset.parts(kinds)));
}

/// Каких разделов не хватает персонажу `id`, судя по сюжету (Сю.34в): диалог меняет
/// его отношения или память, условие их читает, реплика или сцена просит настроение
/// портрета. Раздел и почему, первая причина на раздел; уже стоящие на листе (`have`) —
/// не в счёт.
pub(super) fn wanted(
    story: &reyvec_story::Story,
    id: &str,
    have: &[Part],
) -> Vec<(Section, String)> {
    use reyvec_story::{Node, Value};
    let mut out: Vec<(Section, String)> = Vec::new();
    let mut want = |s: Section, why: String| {
        if !have.contains(&Part::Story(s)) && !out.iter().any(|(x, _)| *x == s) {
            out.push((s, why));
        }
    };
    let reads = |when: &str, what: &str| when.contains(&format!("{what}.{id}."));
    for d in story.dialogs.values() {
        let title = if d.title.is_empty() { &d.id } else { &d.title };
        for n in &d.nodes {
            match n {
                Node::Event { name, args, .. } => {
                    let about_me = matches!(args.first(), Some(Value::Text(t)) if t == id);
                    if about_me && name.starts_with("relation.") {
                        want(
                            Section::Relations,
                            format!("диалог «{title}» меняет его отношения"),
                        );
                    }
                    if about_me && name.starts_with("memory.") {
                        want(
                            Section::Memory,
                            format!("диалог «{title}» пишет ему в память"),
                        );
                    }
                }
                Node::Check { when, .. } => {
                    if reads(when, "relation") {
                        want(
                            Section::Relations,
                            format!("условие в «{title}» читает его отношения"),
                        );
                    }
                    if reads(when, "memory") {
                        want(
                            Section::Memory,
                            format!("условие в «{title}» читает его память"),
                        );
                    }
                }
                Node::Line {
                    who,
                    settings,
                    choices,
                    ..
                } => {
                    if who == id && settings.mood.as_deref().is_some_and(|m| !m.is_empty()) {
                        want(
                            Section::Portraits,
                            format!("в «{title}» он говорит с настроением портрета"),
                        );
                    }
                    for c in choices {
                        if reads(&c.when, "relation") {
                            want(
                                Section::Relations,
                                format!("ответ в «{title}» зависит от его отношений"),
                            );
                        }
                        if reads(&c.when, "memory") {
                            want(
                                Section::Memory,
                                format!("ответ в «{title}» зависит от его памяти"),
                            );
                        }
                    }
                }
                Node::Scene { shot, .. }
                    if shot
                        .actors()
                        .any(|(_, a)| a.who == id && !a.mood.is_empty()) =>
                {
                    want(
                        Section::Portraits,
                        format!("сцена в «{title}» ставит его портрет"),
                    );
                }
                _ => {}
            }
        }
    }
    out.sort_by_key(|(s, _)| Section::ALL.iter().position(|x| x == s));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Кузнец примера как старый файл, без `parts`.
    fn kuznec() -> Character {
        let (story, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        let mut c = story.characters["kuznec"].clone();
        c.parts.clear();
        c
    }

    /// Старый файл без `parts`: на листе заполненное в обычном порядке и блоки; память
    /// не видна, пока её не добавили.
    #[test]
    fn old_files_show_what_is_filled() {
        let c = kuznec();
        let ids: Vec<String> = order(&c, true).iter().map(|p| p.id().to_string()).collect();
        assert_eq!(
            ids,
            [
                "harakter",
                "rech",
                "portrety",
                "otnosheniya",
                "rasporyadok",
                "razgovory",
                "harakteristiki",
                "torgovlya"
            ]
        );
    }

    /// Добавить, передвинуть, убрать: порядок пишется в `parts`, убранный раздел
    /// стирает свои данные, а пустой добавленный остаётся на листе.
    #[test]
    fn parts_are_added_moved_and_removed() {
        let mut c = kuznec();
        apply(&mut c, false, Change::Add(Part::Story(Section::Memory)));
        assert_eq!(c.parts.last().map(String::as_str), Some("pamyat"));
        // Память (в конце) — наверх.
        let last = c.parts.len() - 1;
        apply(&mut c, false, Change::Move { from: last, to: 0 });
        assert_eq!(c.parts[0], "pamyat");
        // Портреты без картинок и без строки в parts не видны.
        assert!(!c.parts.iter().any(|p| p == "portrety"));
        apply(
            &mut c,
            false,
            Change::Remove(Part::Story(Section::Relations)),
        );
        assert!(c.relations.is_empty());
        assert!(!c.parts.iter().any(|p| p == "otnosheniya"));
        apply(
            &mut c,
            false,
            Change::Remove(Part::Block("torgovlya".into())),
        );
        assert!(!c.blocks.contains_key("torgovlya"));
        apply(&mut c, false, Change::Add(Part::Block("torgovlya".into())));
        assert!(c.blocks.contains_key("torgovlya"));
        // Пустой персонаж: только то, что добавили.
        let mut empty = kuznec();
        for s in Section::ALL {
            s.clear(&mut empty);
        }
        empty.blocks.clear();
        empty.parts.clear();
        assert!(order(&empty, false).is_empty());
        apply(&mut empty, false, Change::Add(Part::Story(Section::Day)));
        assert_eq!(order(&empty, false), [Part::Story(Section::Day)]);
    }

    /// Сю.34б: набор добавляет свои блоки (игровые — только если вид есть), чужие и
    /// порядок не трогает; набор проекта пишется в файл и читается обратно.
    #[test]
    fn presets_add_their_blocks() {
        let mut c = kuznec();
        for s in Section::ALL {
            s.clear(&mut c);
        }
        c.blocks.clear();
        c.parts = vec!["pamyat".into()];
        add_preset(&mut c, false, Preset::Novel, &[]);
        assert_eq!(c.parts, ["pamyat", "portrety", "harakter", "rech"]);
        let kinds = ["harakteristiki".to_string()];
        add_preset(&mut c, false, Preset::Rpg, &kinds);
        assert!(c.parts.ends_with(&["harakteristiki".to_string()]));
        assert!(c.blocks.contains_key("harakteristiki"));
        assert!(
            Preset::Rpg
                .parts(&[])
                .iter()
                .all(|p| matches!(p, Part::Story(_)))
        );
        let dir = std::env::temp_dir().join(format!("reyvec-nabor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            Preset::load(&dir),
            Preset::Empty,
            "по умолчанию — пустая страница"
        );
        Preset::Rpg.save(&dir).unwrap();
        assert_eq!(Preset::load(&dir), Preset::Rpg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Сю.34в: диалоги примера меняют отношения кузнеца и пишут ему память, его реплики
    /// просят настроение — пустому листу всего этого не хватает; стоящее на листе — нет.
    #[test]
    fn story_asks_for_missing_blocks() {
        let (story, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        let all: Vec<Section> = wanted(&story, "kuznec", &[])
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert!(all.contains(&Section::Relations), "{all:?}");
        assert!(all.contains(&Section::Memory), "{all:?}");
        let have = [
            Part::Story(Section::Relations),
            Part::Story(Section::Memory),
        ];
        assert!(
            wanted(&story, "kuznec", &have)
                .iter()
                .all(|(s, _)| !matches!(s, Section::Relations | Section::Memory))
        );
        assert!(wanted(&story, "nikto", &[]).is_empty());
    }
}
