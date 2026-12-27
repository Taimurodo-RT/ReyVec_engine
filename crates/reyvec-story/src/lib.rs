//! `reyvec-story`: сюжет ReyVec без окна и видеокарты (решение 0023, `docs/story.md`).
//!
//! Сюжет — данные проекта в папке `story/`:
//!
//! ```text
//! story/
//!   vars.rvars               переменные мира и их значения в начале игры
//!   characters/*.ron       персонажи: имя, характер, настройки реплик по умолчанию
//!   dialogs/*.ron          диалоги: карточки (реплика, развилка, событие, …) и стрелки
//!   quests/*.ron           задания: стадии, цели, записи журнала
//!   places/*.ron           места: куда ходят персонажи по распорядку дня
//!   lang/<язык>.ron        переводы: ключ реплики → текст
//!   notes/*.md             свободные заметки автора со ссылками [[…]] (игра не читает)
//! ```
//!
//! [`Story::load_dir`] читает папку и проверяет её ([`check`]). [`Story::talk`] начинает
//! разговор, [`Story::step`] ведёт его до следующей реплики или события, [`Talk::choose`]
//! передаёт выбор игрока. Всё, что меняется по ходу игры (переменные, задания, выборы),
//! лежит в [`State`] — это часть сохранения.

pub mod alive;
pub mod bridge;
pub mod chapter;
pub mod check;
pub mod cond;
pub mod endings;
pub mod extras;
pub mod format;
pub mod life;
pub mod lore;
pub mod memory;
pub mod pages;
pub mod play;
pub mod portraits;
pub mod quest;
pub mod reach;
pub mod rename;
pub mod sides;
pub mod staging;
pub mod text;
pub mod timeline;
pub mod traces;
pub mod translate;
pub mod typing;
pub mod voice;
pub mod writer;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

pub use check::Problem;
pub use format::{
    Actor, Character, Dialog, LineSettings, Location, Node, Quest, SceneEvent, Shot, Spot, Value,
    VarsFile, View,
};
pub use play::{Generated, Resume, Shown, ShownChoice, Step, Talk};
pub use quest::{QuestState, Status};

/// Пример сюжета «кузнец и руда» (папка `story/` в корне репозитория), для тестов.
pub const EXAMPLE: &[(&str, &str)] = &[
    ("vars.rvars", include_str!("../../../story/vars.rvars")),
    (
        "characters/hero.rchar",
        include_str!("../../../story/characters/hero.rchar"),
    ),
    (
        "characters/kuznec.rchar",
        include_str!("../../../story/characters/kuznec.rchar"),
    ),
    (
        "characters/uchenik.rchar",
        include_str!("../../../story/characters/uchenik.rchar"),
    ),
    (
        "dialogs/kuznec.privet.rdlg",
        include_str!("../../../story/dialogs/kuznec.privet.rdlg"),
    ),
    (
        "dialogs/kuznec.ruda.rdlg",
        include_str!("../../../story/dialogs/kuznec.ruda.rdlg"),
    ),
    (
        "dialogs/kuznec.uchenik.rdlg",
        include_str!("../../../story/dialogs/kuznec.uchenik.rdlg"),
    ),
    (
        "dialogs/uchenik.privet.rdlg",
        include_str!("../../../story/dialogs/uchenik.privet.rdlg"),
    ),
    (
        "quests/mech.rquest",
        include_str!("../../../story/quests/mech.rquest"),
    ),
    (
        "quests/dver.rquest",
        include_str!("../../../story/quests/dver.rquest"),
    ),
    (
        "lang/en.rlang",
        include_str!("../../../story/lang/en.rlang"),
    ),
    (
        "places/kuznya.rplace",
        include_str!("../../../story/places/kuznya.rplace"),
    ),
    (
        "places/ploshad.rplace",
        include_str!("../../../story/places/ploshad.rplace"),
    ),
    (
        "places/dom.rplace",
        include_str!("../../../story/places/dom.rplace"),
    ),
    (
        "notes/Кузня.md",
        include_str!("../../../story/notes/Кузня.md"),
    ),
];

/// Сюжет проекта: всё прочитанное из `story/` и разобранные условия.
#[derive(Default)]
pub struct Story {
    pub vars: BTreeMap<String, Value>,
    pub characters: BTreeMap<String, Character>,
    pub dialogs: BTreeMap<String, Dialog>,
    pub quests: BTreeMap<String, Quest>,
    /// Места (Сю.16).
    pub locations: BTreeMap<String, Location>,
    /// Язык → ключ → текст.
    pub lang: BTreeMap<String, HashMap<String, String>>,
    /// Свободные заметки (Сю.14): имя → текст. Игра их не читает.
    pub pages: BTreeMap<String, String>,
    /// Из какого файла пришёл персонаж, диалог, задание или заметка (для сообщений).
    pub files: HashMap<String, String>,
    /// Как назван прочитанный файл переменных (`vars.rvars` или старое `vars.ron`).
    /// Пусто — файла не было.
    pub vars_file: String,
    pub(crate) conds: cond::Conditions,
    /// Модель для карточек «Сгенерировать» (Сю.10). Нет — звучит запасной текст.
    pub writer: Option<Box<dyn writer::Writer>>,
    /// Папка `story/`, из которой прочитан сюжет ([`Story::load_dir`]); у сюжета из
    /// текстов её нет. По ней игра находит портреты для кадра новеллы (Нв.1).
    pub dir: Option<std::path::PathBuf>,
}

/// Состояние сюжета в игре — часть сохранения ([`Story::save`], [`Story::restore`]).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct State {
    pub vars: BTreeMap<String, Value>,
    pub quests: BTreeMap<String, QuestState>,
    /// Какие варианты ответа игрок уже выбирал (ключи вариантов).
    pub chosen: BTreeSet<String>,
    /// Язык текстов; пусто — основной (как написано в диалогах).
    pub lang: String,
    /// Зерно случайных карточек: одинаковое зерно — одинаковый путь.
    pub seed: u64,
    /// Какие диалоги уже начинались (`story.seen` в скриптах).
    pub talked: BTreeSet<String>,
    /// Память и отношения персонажей (Сю.9): имя персонажа → что помнит.
    pub memory: BTreeMap<String, memory::Memory>,
    /// Сколько секунд идёт игра (по этому времени забываются факты и идут часы).
    pub time: f64,
    /// Жизнь персонажей (Сю.12): где каждый, с кем говорил, что ещё скажет.
    pub life: BTreeMap<String, life::Life>,
    /// До каких концовок игрок дошёл (Сю.25): названия из карточек «Конец».
    pub endings: BTreeSet<String>,
    /// Какие реплики игрок уже видел (МС.6): ключи реплик, для «пропустить прочитанное».
    pub read: BTreeSet<String>,
    /// Разговор, на реплике которого сохранились (Нв.3б): после загрузки он идёт с неё.
    /// Есть только в тексте сохранения, в игре — `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub talk: Option<Resume>,
    /// Память игры (Жн.1, `progress` скриптов) для условий (Жн.4): её кладёт игра перед
    /// шагом сюжета. В сохранение сюжета не пишется — у неё своё место.
    #[serde(skip)]
    pub game: BTreeMap<String, Value>,
}

impl Story {
    /// Имя файла переменных для сообщений и записи: прочитанное, а если файла не было —
    /// новое ([`ext::VARS_FILE`]).
    pub fn vars_file_name(&self) -> &str {
        if self.vars_file.is_empty() {
            ext::VARS_FILE
        } else {
            &self.vars_file
        }
    }

    /// Читает сюжет из текстов «путь в `story/` → содержимое». Ошибки чтения и проверки —
    /// в списке; сюжет собирается из того, что прочиталось.
    pub fn from_texts(files: &[(&str, &str)]) -> (Story, Vec<Problem>) {
        let mut story = Story::default();
        let mut problems = Vec::new();
        for (path, text) in files {
            let path = path.replace('\\', "/");
            if let Err(e) = story.add(&path, text) {
                problems.push(Problem::error(&path, "", e));
            }
        }
        problems.extend(check::check(&mut story));
        (story, problems)
    }

    /// Читает папку `story/`. Нет папки — пустой сюжет без ошибок.
    pub fn load_dir(dir: &Path) -> (Story, Vec<Problem>) {
        let mut texts = Vec::new();
        let mut problems = Vec::new();
        // Файл переменных: новое имя, а если его нет — старое.
        for name in [ext::VARS_FILE, ext::OLD_VARS_FILE] {
            let vars = dir.join(name);
            if vars.exists() {
                match std::fs::read_to_string(&vars) {
                    Ok(t) => texts.push((name.to_string(), t)),
                    Err(e) => problems.push(Problem::error(name, "", e.to_string())),
                }
                break;
            }
        }
        for (sub, ext) in [
            ("characters", ext::CHARACTER),
            ("dialogs", ext::DIALOG),
            ("quests", ext::QUEST),
            ("places", ext::PLACE),
            ("lang", ext::LANG),
            (pages::DIR, pages::EXT),
        ] {
            // Сю.18: в разделах можно заводить подпапки (главы, деревни) — до 4 уровней.
            // Переводы — по одному файлу на язык, без подпапок.
            let depth = if sub == "lang" { 0 } else { MAX_DEPTH };
            for (name, p) in files_in(dir, sub, ext, depth) {
                match std::fs::read_to_string(&p) {
                    Ok(t) => texts.push((name, t)),
                    Err(e) => problems.push(Problem::error(&name, "", e.to_string())),
                }
            }
        }
        let refs: Vec<(&str, &str)> = texts
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (mut story, more) = Story::from_texts(&refs);
        story.dir = Some(dir.to_path_buf());
        problems.extend(more);
        (story, problems)
    }

    fn add(&mut self, path: &str, text: &str) -> Result<(), String> {
        let kind = path.split('/').next().unwrap_or("");
        match kind {
            ext::VARS_FILE | ext::OLD_VARS_FILE => {
                self.vars_file = kind.to_string();
                let f: VarsFile = format::parse(text)?;
                expect_format(&f.format, "reyvec-story-vars")?;
                self.vars = f.vars;
            }
            "characters" => {
                let c: Character = format::parse(text)?;
                expect_format(&c.format, "reyvec-character")?;
                self.files.insert(format!("c:{}", c.id), path.into());
                if self.characters.insert(c.id.clone(), c).is_some() {
                    return Err("персонаж с таким именем уже есть".into());
                }
            }
            "dialogs" => {
                let d: Dialog = format::parse(text)?;
                expect_format(&d.format, "reyvec-dialog")?;
                self.files.insert(format!("d:{}", d.id), path.into());
                if self.dialogs.insert(d.id.clone(), d).is_some() {
                    return Err("диалог с таким именем уже есть".into());
                }
            }
            "quests" => {
                let q: Quest = format::parse(text)?;
                expect_format(&q.format, "reyvec-quest")?;
                self.files.insert(format!("q:{}", q.id), path.into());
                if self.quests.insert(q.id.clone(), q).is_some() {
                    return Err("задание с таким именем уже есть".into());
                }
            }
            "places" => {
                let l: Location = format::parse(text)?;
                expect_format(&l.format, "reyvec-place")?;
                self.files.insert(format!("m:{}", l.id), path.into());
                if self.locations.insert(l.id.clone(), l).is_some() {
                    return Err("место с таким именем уже есть".into());
                }
            }
            "lang" => {
                let words: HashMap<String, String> = format::parse(text)?;
                let code = path.rsplit('/').next().unwrap_or("");
                let code = ext::stem(code).to_string();
                self.lang.insert(code, words);
            }
            pages::DIR => {
                let file = path.rsplit('/').next().unwrap_or("");
                let name = file
                    .strip_suffix(&format!(".{}", pages::EXT))
                    .unwrap_or(file)
                    .to_string();
                pages::check_name(&name)?;
                if self.pages.contains_key(&name) {
                    return Err("заметка с таким именем уже есть в другой папке".into());
                }
                self.files.insert(format!("p:{name}"), path.into());
                // Блокнот Windows пишет переводы строк как \r\n; в памяти — \n.
                self.pages.insert(name, text.replace("\r\n", "\n"));
            }
            _ => return Err("неизвестная папка сюжета".into()),
        }
        Ok(())
    }

    /// Состояние мира в начале игры.
    pub fn new_state(&self) -> State {
        State {
            vars: self.vars.clone(),
            // Все задания сразу, «не взятыми»: условие `quest.mech.state == "none"`
            // работает и до начала задания.
            quests: self
                .quests
                .keys()
                .map(|id| (id.clone(), QuestState::default()))
                .collect(),
            // Отношения в начале игры — из файлов персонажей.
            memory: self
                .characters
                .values()
                .filter(|c| !c.relations.is_empty())
                .map(|c| {
                    (
                        c.id.clone(),
                        memory::Memory {
                            facts: Vec::new(),
                            relations: c.relations.clone(),
                        },
                    )
                })
                .collect(),
            ..State::default()
        }
    }

    /// Сохранение сюжета: текст RON с переменными, заданиями и выборами игрока.
    pub fn save(&self, state: &State) -> Result<String, String> {
        ron::ser::to_string_pretty(state, ron::ser::PrettyConfig::default())
            .map_err(|e| format!("не сохранить сюжет: {e}"))
    }

    /// Состояние из сохранения. Сюжет мог поменяться после сохранения: новые переменные
    /// и задания берутся из начала игры, а исчезнувшие выбрасываются. Переменная,
    /// у которой поменялся вид (было число, стало да/нет), тоже берётся из начала.
    pub fn restore(&self, text: &str) -> Result<State, String> {
        let saved: State = ron::from_str(text).map_err(|e| format!("сохранение сюжета: {e}"))?;
        let mut state = self.new_state();
        for (name, v) in saved.vars {
            if let Some(now) = state.vars.get_mut(&name)
                && std::mem::discriminant(now) == std::mem::discriminant(&v)
            {
                *now = v;
            }
        }
        for (id, q) in saved.quests {
            if let Some(now) = state.quests.get_mut(&id) {
                *now = q;
            }
        }
        state.chosen = saved.chosen;
        state.lang = saved.lang;
        state.seed = saved.seed;
        state.talked = saved.talked;
        state.endings = saved.endings;
        state.read = saved.read;
        state.talk = saved.talk.filter(|r| {
            self.dialogs
                .get(&r.dialog)
                .is_some_and(|d| d.node(&r.node).is_some())
        });
        // Память — только тех, кто ещё есть в сюжете.
        for (npc, m) in saved.memory {
            if self.characters.contains_key(&npc) {
                state.memory.insert(npc, m);
            }
        }
        state.time = saved.time;
        for (npc, l) in saved.life {
            if self.characters.contains_key(&npc) {
                state.life.insert(npc, l);
            }
        }
        Ok(state)
    }

    /// Истинно ли условие Luau при этом состоянии.
    pub fn eval(&mut self, expr: &str, state: &State) -> Result<bool, String> {
        self.conds.eval(expr, state)
    }

    /// Разбирается ли условие (без проверки имён переменных: они видны только при счёте).
    pub fn check_cond(&mut self, expr: &str) -> Result<(), String> {
        self.conds.compile(expr)
    }

    /// Текст по ключу на языке состояния; нет перевода — основной текст.
    pub fn text<'a>(&'a self, key: &str, main: &'a str, state: &State) -> &'a str {
        if state.lang.is_empty() {
            return main;
        }
        self.lang
            .get(&state.lang)
            .and_then(|w| w.get(key))
            .map_or(main, String::as_str)
    }

    /// Имя персонажа `who` на языке состояния (Нв.10): ключ перевода `character.<who>`,
    /// нет перевода — имя из файла персонажа.
    pub fn character_name(&self, who: &str, main: &str, state: &State) -> String {
        self.text(&format!("character.{who}"), main, state)
            .to_owned()
    }

    /// Файл, из которого пришёл диалог.
    pub fn dialog_file(&self, id: &str) -> &str {
        self.files
            .get(&format!("d:{id}"))
            .map_or("", String::as_str)
    }
}

fn expect_format(got: &str, want: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("format: \"{got}\", а ждали \"{want}\""))
    }
}

/// Годится ли имя: латиница в нижнем регистре, цифры, `_` и `.` (не в начале и конце).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        && !id.starts_with(|c: char| c.is_ascii_digit())
}

/// Сколько уровней подпапок читается в разделе сюжета (Сю.18).
pub const MAX_DEPTH: usize = 4;

/// Окончания файлов сюжета (внутри — RON). Старое окончание `.ron` движок тоже читает.
pub mod ext {
    /// Переменные мира: `vars.rvars`.
    pub const VARS: &str = "rvars";
    pub const VARS_FILE: &str = "vars.rvars";
    pub const OLD_VARS_FILE: &str = "vars.ron";
    /// Персонаж: `characters/*.rchar`.
    pub const CHARACTER: &str = "rchar";
    /// Диалог: `dialogs/*.rdlg`.
    pub const DIALOG: &str = "rdlg";
    /// Задание: `quests/*.rquest`.
    pub const QUEST: &str = "rquest";
    /// Место: `places/*.rplace`.
    pub const PLACE: &str = "rplace";
    /// Перевод: `lang/*.rlang`.
    pub const LANG: &str = "rlang";
    /// Прежнее окончание всех этих файлов.
    pub const OLD: &str = "ron";

    /// Окончание файлов раздела `dir` (`characters`, `dialogs`…), если раздел такой есть.
    pub fn of_dir(dir: &str) -> Option<&'static str> {
        Some(match dir {
            "characters" => CHARACTER,
            "dialogs" => DIALOG,
            "quests" => QUEST,
            "places" => PLACE,
            "lang" => LANG,
            _ => return None,
        })
    }

    /// Имя файла без окончания: `kuznec.privet.rdlg` → `kuznec.privet`.
    pub fn stem(file: &str) -> &str {
        file.rsplit_once('.').map_or(file, |(stem, _)| stem)
    }
}

/// Файлы раздела `sub` с расширением `ext`, с подпапками до `depth` уровней: путь от папки
/// сюжета (`dialogs/Глава 1/kuznec.privet.ron`) и полный путь. Порядок — по алфавиту,
/// сначала файлы папки, потом подпапки.
pub fn files_in(
    dir: &Path,
    sub: &str,
    ext: &str,
    depth: usize,
) -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    walk(&dir.join(sub), sub, ext, depth, &mut out);
    out
}

fn walk(
    at: &Path,
    rel: &str,
    ext: &str,
    depth: usize,
    out: &mut Vec<(String, std::path::PathBuf)>,
) {
    let Ok(rd) = std::fs::read_dir(at) else {
        return;
    };
    let mut paths: Vec<_> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    let mut dirs = Vec::new();
    for p in paths {
        let file = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if p.is_dir() {
            if depth > 0 && !file.starts_with('.') {
                dirs.push((format!("{rel}/{file}"), p));
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push((format!("{rel}/{file}"), p));
        } else if ext != pages::EXT
            && p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext::OLD))
        {
            // Старое окончание `.ron`: читается, пока рядом нет того же файла с новым.
            if p.with_extension(ext).is_file() {
                tracing::warn!(
                    "Сюжет: «{}» пропущен, рядом есть файл с новым окончанием .{ext}",
                    p.display()
                );
            } else {
                out.push((format!("{rel}/{file}"), p));
            }
        }
    }
    for (rel, p) in dirs {
        walk(&p, &rel, ext, depth - 1, out);
    }
}

/// Подпапка файла внутри раздела: `dialogs/Глава 1/a.ron` → `Глава 1`, `dialogs/a.ron` → ``.
pub fn subfolder(path: &str) -> &str {
    let inner = path.split_once('/').map_or("", |(_, r)| r);
    inner.rsplit_once('/').map_or("", |(d, _)| d)
}
