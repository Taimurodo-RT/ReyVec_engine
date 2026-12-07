//! Рабочее пространство «Сюжет» (Сю.2): персонажи, диалоги, задания, переменные мира и
//! переводы из папки `story/` проекта.
//!
//! Вид и раскладка — как у Obsidian (пожелание Романа): узкая полоса значков слева, дерево
//! заметок с поиском, вкладки открытых заметок посередине, крупный заголовок прямо в тексте,
//! блок «Свойства» и текст под ним, справа — «Ссылки сюда» и «Структура», внизу — панель
//! «Тест / Проверка», как терминал в редакторе кода.
//! Правки сохраняются сами через секунду после последней, как в Obsidian (Ctrl+S — сразу).
//! Схема карточек диалога — шаг Сю.3; пока диалог виден как сценарий.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Pos2, Rect,
    RichText, Sense, Stroke, TextEdit, Ui, UiBuilder, vec2,
};
use reyvec_story::format::{self, Change, Choice, Goal, Stage, Value, VarsFile};
use reyvec_story::{Character, Dialog, LineSettings, Node, Problem, Quest, Story, View};

use super::dialog_graph::{Around, DialogGraph, KINDS as NODE_KINDS, Speaker, change_row};
use super::link::Link;
use super::story_play::Player;
use super::story_refs::{self, Rename, RenameAnswer, Script};
use super::theme::*;

mod board;
mod bottom;
mod chapter_text;
mod character;
mod folders;
mod lanes;
mod lang;
mod lens;
mod machine;
mod map;
mod page;
mod place;
mod places_map;
pub(crate) mod portrait;
mod schema;
mod split;
mod summary;
mod tree;
mod undo;
mod voice;
mod web;
use bottom::Bottom;
use reyvec_story::rename::Kind;
use reyvec_story::text::{TextError, from_text, to_text};
use reyvec_story::writer::Suggest;

/// Варианты от модели (Сю.11): для какой реплики, что просили, что пришло.
pub(crate) struct Suggested {
    dialog: String,
    node: String,
    what: Suggest,
    got: Result<Vec<String>, String>,
}

/// Диалог текстом (Сю.13): что набрано и почему оно пока не стало диалогом.
pub(crate) struct Typed {
    dialog: String,
    text: String,
    errors: Vec<TextError>,
}

/// Поле «диалог текстом». Правка без ошибок сразу становится диалогом; с ошибками —
/// диалог не меняется, ошибки видны под полем. `true` — диалог поменялся.
fn typed_dialog(ui: &mut Ui, d: &mut Dialog, typed: &mut Option<Typed>) -> bool {
    let mut changed = false;
    let t = typed.get_or_insert_with(|| Typed {
        dialog: d.id.clone(),
        text: to_text(d),
        errors: Vec::new(),
    });
    if t.dialog != d.id {
        *t = Typed {
            dialog: d.id.clone(),
            text: to_text(d),
            errors: Vec::new(),
        };
    }
    callout(
        ui,
        "Диалог как пьеса. Карточка начинается строкой «== имя». Реплика — «кто: текст», \
         варианты — «* текст [если условие] -> куда», стрелка дальше — «-> куда», развилка — \
         «если условие -> куда» и «иначе -> куда», переменная — «имя = значение» или \
         «имя += 1», ещё: «событие quest.start(\"mech\")», «выполнить имя(…)», «пауза 2», \
         «наугад -> a, b», «процент 30 -> a | b», «перейти диалог», «конец». Места на \
         схеме и настройки реплик сохраняются.",
    );
    let r = ui.add(
        TextEdit::multiline(&mut t.text)
            .font(FontId::monospace(FONT_MONO + 1.0))
            .code_editor()
            .desired_width(f32::INFINITY)
            .desired_rows(24)
            .margin(PAD_FIELD),
    );
    if r.changed() {
        match from_text(&t.text, d) {
            Ok(nd) => {
                *d = nd;
                t.errors.clear();
                changed = true;
            }
            Err(e) => t.errors = e,
        }
    } else if !r.has_focus() && t.errors.is_empty() {
        // Диалог поменяли на схеме или отменой — текст вслед за ним.
        let now = to_text(d);
        if now != t.text {
            t.text = now;
        }
    }
    for e in &t.errors {
        ui.label(RichText::new(e.to_string()).color(BAD).size(FONT_SMALL));
    }
    changed
}

/// Сколько вариантов просить у модели за раз.
const SUGGESTIONS: usize = 3;

/// Через сколько секунд после последней правки заметка сохраняется сама.
const AUTOSAVE_S: f64 = 1.0;
/// Полоса значков слева.
const RIBBON: f32 = 44.0;
/// Дерево заметок.
const SIDEBAR: f32 = 260.0;
/// Правая панель.
const RIGHTBAR: f32 = 290.0;
/// Ширина текста посередине (как «читаемая длина строки» Obsidian).
const READABLE: f32 = 720.0;
/// Заголовок заметки.
const FONT_INLINE_TITLE: f32 = 28.0;
/// Подзаголовки в тексте.
const FONT_H2: f32 = 18.0;
/// Основной текст заметки — чуть крупнее, чем у панелей: с ним работают подолгу.
const FONT_NOTE: f32 = 15.0;

/// Что попросили у окна редактора: общий разъём вкладок (К.2, `tool.rs`).
pub(crate) use super::tool::Request as StoryOut;

/// Заметка: что можно открыть во вкладке.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Item {
    Vars,
    Character(String),
    Dialog(String),
    Quest(String),
    Lang(String),
    /// Свободная заметка (Сю.14): `story/notes/<имя>.md`.
    Page(String),
    /// Место (Сю.16): `story/places/<id>.ron`.
    Location(String),
}

/// Папки дерева.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Folder {
    Pages,
    Characters,
    Dialogs,
    Quests,
    Locations,
    Lang,
}

const FOLDERS: [(Folder, &str); 6] = [
    (Folder::Pages, "Заметки"),
    (Folder::Characters, "Персонажи"),
    (Folder::Dialogs, "Диалоги"),
    (Folder::Quests, "Задания"),
    (Folder::Locations, "Места"),
    (Folder::Lang, "Переводы"),
];

/// Вкладка правой панели.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Links,
    Outline,
    Schema,
}

/// Значки, нарисованные линиями.
/// Широкий вид посередине вместо заметки.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Wide {
    #[default]
    Off,
    /// Карта сюжета (Сх.3).
    Map,
    /// Доска глав (Сю.27).
    Board,
    /// Живая карта мест (Сю.29).
    Places,
    /// Паутина отношений (Сю.30).
    Web,
    /// Озвучка: реплики и их звук (Сю.22).
    Voice,
}

impl Wide {
    /// Щелчок по значку вида: открыть его или закрыть, если уже открыт.
    fn toggle(self, to: Wide) -> Wide {
        if self == to { Wide::Off } else { to }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Map,
    Board,
    Pin,
    Web,
    Mic,
    Person,
    Bubble,
    Flag,
    Globe,
    Lang,
    Search,
    Switch,
    Plus,
    Back,
    Forward,
    Close,
    Pencil,
    Chevron(bool),
}

pub(crate) struct StoryUi {
    /// Папка `story/` проекта.
    dir: Option<PathBuf>,
    /// Таблицы данных проекта (`data/`): виды блоков персонажей и ссылки в них (Бл.1).
    data: reyvec_data::Data,
    data_at: f64,
    /// Что посередине вместо заметки: карта сюжета (Сх.3), доска глав (Сю.27)…
    wide: Wide,
    /// Фильтры и поиск карты сюжета.
    map_hidden: BTreeSet<&'static str>,
    map_find: String,
    map_hover: Option<schema::SNode>,
    /// Для какого проекта прочитан сюжет.
    loaded_for: Option<PathBuf>,
    story: Story,
    problems: Vec<Problem>,
    tabs: Vec<Item>,
    active: usize,
    dirty: BTreeSet<Item>,
    last_edit: f64,
    filter: String,
    closed: BTreeSet<u8>,
    /// Подпапки разделов на диске (Сю.18): папка раздела → пути подпапок.
    subdirs: std::collections::HashMap<&'static str, Vec<String>>,
    /// Свёрнутые подпапки: `dialogs/Глава 1`.
    closed_dirs: BTreeSet<String>,
    /// Окно «имя папки».
    folder_ask: Option<folders::FolderAsk>,
    /// Порядок доски глав (Сю.27) и выбранная на ней сцена.
    board: board::BoardFile,
    board_sel: Option<String>,
    /// Глава, у которой открыта сводка (Сю.31).
    board_summary: Option<String>,
    /// Глава, открытая одним текстом (Сю.33).
    chapter_typed: Option<chapter_text::ChapterTyped>,
    /// Линза (Сю.28): через какую главу или персонажа смотреть, и её набор заметок.
    lens: Option<lens::Lens>,
    lens_set: Option<BTreeSet<Item>>,
    lens_at: f64,
    /// Карта мест (Сю.29): расстановка и час; часы идут сами.
    places: places_map::PlacesFile,
    places_play: bool,
    /// Паутина отношений (Сю.30): выбранная стрелка (кто, к кому).
    web_sel: Option<(String, String)>,
    side: Side,
    /// Окно быстрого перехода (Ctrl+O): строка поиска.
    switcher: Option<String>,
    /// Выбранное в окне перехода откроется в новой вкладке (окно открыто кнопкой «+»).
    switch_new_tab: bool,
    back: Vec<Item>,
    forward: Vec<Item>,
    /// Прокрутить к карточке диалога или стадии задания.
    scroll_to: Option<String>,
    new_var: (String, usize),
    out: Vec<StoryOut>,
    /// Схема карточек диалога (Сю.3).
    graph: DialogGraph,
    /// Проигрыватель диалога (Сю.4).
    player: Player,
    /// Диалог показан сценарием, а не схемой.
    script: bool,
    /// Скрипты проекта (Сю.8): где имена сюжета используются в коде.
    scripts: Vec<Script>,
    /// Когда скрипты перечитаны.
    scripts_at: f64,
    /// Открытое окно переименования.
    renaming: Option<Rename>,
    /// Заметка перевода: исходный язык, фильтр, итог загрузки таблицы.
    lang: lang::LangView,
    /// Вкладка нижней панели «Тест / Проверка».
    bottom: Bottom,
    /// Нижняя панель развёрнута (по умолчанию — свёрнута в строку вкладок).
    bottom_open: bool,
    /// Высота развёрнутой нижней панели.
    bottom_h: f32,
    /// Диалог открыт текстом, как пьеса (Сю.13).
    text_view: bool,
    /// Набранный текст диалога и его ошибки.
    typed: Option<Typed>,
    /// Что предложила модель для выбранной реплики (Сю.11).
    suggested: Option<Suggested>,
    /// Открыто окно «Удалить?» для этой заметки.
    deleting: Option<Item>,
    /// Избранные заметки (внизу левой панели).
    favorites: Vec<Item>,
    /// Просьбы дерева этого кадра (меню, звёздочки).
    tree_todo: Vec<tree::TreeAction>,
    /// Схема сюжета: для какой заметки, выбранный на схеме узел, сколько шагов, крупно ли.
    schema_for: Option<schema::SNode>,
    schema_focus: Option<schema::SNode>,
    schema_hops: i32,
    schema_big: bool,
    /// Задание открыто дорожками (Сх.2), а не описанием.
    quest_lanes: bool,
    /// Какие сцены подключают скрипты проекта (уровни на схеме).
    levels: BTreeMap<PathBuf, Vec<PathBuf>>,
    /// Предметы сцен с разговором (Сх.4): уровень → предмет → диалог на схеме.
    talkers: Vec<schema::Talker>,
    /// «Избранное» развёрнуто.
    fav_open: bool,
    /// Высота развёрнутого «Избранного».
    fav_h: f32,
    /// Следит за `story/`: заметки могли поменять в другой вкладке или программе (К.1б).
    watch: crate::editor::disk::FolderWatch,
    /// Папку поменяли в другом месте, а здесь есть незаписанные правки: видна плашка,
    /// запись ждёт выбора.
    conflict: bool,
    /// Отмена в заметках персонажа, задания, переменных (К.3в).
    notes_undo: undo::NoteUndo,
    /// Свободная заметка: вид, подсказка, набранный заголовок (Сю.14).
    page: page::PageView,
    /// Вторая заметка справа (Сю.19) и её вид заметки (свой, чтобы не мешать основной).
    split: Option<Item>,
    /// Вид «Озвучка» (Сю.22).
    voice: voice::VoiceView,
    split_page: page::PageView,
    /// Картинки портретов (Сю.17).
    portraits: portrait::Portraits,
    /// Следит за текстами свободных заметок (`.md`) в `story/`.
    watch_md: crate::editor::disk::FolderWatch,
    /// Время кадра (для автосохранения после отмены из меню).
    now: f64,
}

impl Default for StoryUi {
    fn default() -> Self {
        Self {
            dir: None,
            loaded_for: None,
            story: Story::default(),
            problems: Vec::new(),
            tabs: Vec::new(),
            active: 0,
            dirty: BTreeSet::new(),
            last_edit: 0.0,
            filter: String::new(),
            closed: BTreeSet::new(),
            subdirs: std::collections::HashMap::new(),
            closed_dirs: BTreeSet::new(),
            folder_ask: None,
            board: board::BoardFile::default(),
            board_sel: None,
            board_summary: None,
            chapter_typed: None,
            lens: None,
            lens_set: None,
            lens_at: 0.0,
            places: places_map::PlacesFile::default(),
            places_play: false,
            web_sel: None,
            side: Side::Links,
            switcher: None,
            switch_new_tab: false,
            back: Vec::new(),
            forward: Vec::new(),
            scroll_to: None,
            new_var: (String::new(), 0),
            out: Vec::new(),
            graph: DialogGraph::default(),
            notes_undo: undo::NoteUndo::default(),
            page: page::PageView::default(),
            split: None,
            voice: voice::VoiceView::default(),
            split_page: page::PageView::default(),
            portraits: portrait::Portraits::default(),
            watch_md: crate::editor::disk::FolderWatch::default(),
            now: 0.0,
            player: Player::default(),
            script: false,
            scripts: Vec::new(),
            scripts_at: f64::NEG_INFINITY,
            data: reyvec_data::Data::default(),
            data_at: f64::NEG_INFINITY,
            wide: Wide::Off,
            map_hidden: BTreeSet::new(),
            map_find: String::new(),
            map_hover: None,
            renaming: None,
            lang: lang::LangView::default(),
            bottom: Bottom::Test,
            bottom_open: false,
            bottom_h: bottom::OPEN_H,
            text_view: false,
            typed: None,
            suggested: None,
            deleting: None,
            favorites: Vec::new(),
            schema_for: None,
            schema_focus: None,
            schema_hops: 1,
            schema_big: false,
            quest_lanes: false,
            levels: BTreeMap::new(),
            talkers: Vec::new(),
            tree_todo: Vec::new(),
            fav_open: false,
            fav_h: tree::FAV_H,
            watch: crate::editor::disk::FolderWatch::default(),
            conflict: false,
        }
    }
}

impl Drop for StoryUi {
    fn drop(&mut self) {
        self.save_dirty();
    }
}

impl StoryUi {
    /// Прочитать сюжет проекта, если проект сменился.
    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let project = project.map(Path::to_path_buf);
        if project == self.loaded_for {
            return;
        }
        self.save_dirty();
        self.loaded_for = project.clone();
        self.dir = project.map(|p| p.join("story"));
        self.reload();
    }

    /// Перечитать папку `story/` (правки, которых нет на диске, теряются — их нет, потому что
    /// перед этим всё сохраняется).
    pub(crate) fn reload(&mut self) {
        let Some(dir) = self.dir.clone() else {
            self.story = Story::default();
            self.problems.clear();
            self.tabs.clear();
            return;
        };
        let (story, problems) = Story::load_dir(&dir);
        self.favorites = tree::load_favorites(&dir);
        self.board = board::BoardFile::load(&dir);
        self.player.worlds = super::story_play::Worlds::load(&dir);
        self.places = places_map::PlacesFile::load(&dir);
        self.story = story;
        self.problems = problems;
        let smart = self.smart_problems();
        self.problems.extend(smart);
        self.notes_undo.clear();
        self.dirty.clear();
        self.conflict = false;
        self.rewatch();
        self.rescan_folders();
        self.tabs.retain(|t| exists(&self.story, t));
        if self.tabs.is_empty()
            && let Some(id) = self.story.dialogs.keys().next()
        {
            self.tabs.push(Item::Dialog(id.clone()));
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }

    /// Открытая заметка.
    fn current(&self) -> Option<Item> {
        self.tabs.get(self.active).cloned()
    }

    /// Открытая заметка — ссылкой (К.4).
    pub(crate) fn here(&self) -> Option<Link> {
        let item = self.current()?;
        Some(Link::file(
            self.dir.as_ref()?.join(file_of(&self.story, &item)),
        ))
    }

    /// Открыть заметку по ссылке на её файл; `#имя` у диалога — к этой карточке.
    pub(crate) fn open_link(&mut self, link: &Link) -> bool {
        let Some(rel) = self
            .dir
            .as_ref()
            .and_then(|d| link.file.strip_prefix(d).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
        else {
            return false;
        };
        let Some(item) = item_of_file(&self.story, &rel) else {
            return false;
        };
        self.wide = Wide::Off;
        self.open(item, false);
        if let super::link::At::Name(name) = &link.at {
            self.scroll_to = Some(name.clone());
        }
        true
    }

    /// Открыть заметку: уже открытую — сделать активной, иначе заменить текущую вкладку
    /// (как обычный щелчок в Obsidian; новая вкладка — с Ctrl).
    /// Открытая заметка встаёт на место доски, карты и других широких видов.
    pub(crate) fn open(&mut self, item: Item, new_tab: bool) {
        self.wide = Wide::Off;
        if let Some(cur) = self.current()
            && cur != item
        {
            self.back.push(cur);
            self.forward.clear();
        }
        self.show(item, new_tab);
    }

    fn show(&mut self, item: Item, new_tab: bool) {
        if let Some(i) = self.tabs.iter().position(|t| *t == item) {
            self.active = i;
        } else if new_tab || self.tabs.is_empty() {
            self.tabs.push(item);
            self.active = self.tabs.len() - 1;
        } else {
            self.tabs[self.active] = item;
        }
    }

    fn edited(&mut self, item: &Item, now: f64) {
        self.dirty.insert(item.clone());
        self.last_edit = now;
    }

    /// Есть правки заметок, которых ещё нет на диске.
    pub(crate) fn has_unsaved(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Запомнить `story/` как есть: свои записи не считаются чужими правками.
    fn rewatch(&mut self) {
        if let Some(dir) = &self.dir {
            self.watch.reset(dir, "ron");
            self.watch_md.reset(dir, reyvec_story::pages::EXT);
        }
    }

    /// Заметки поменяли в другом месте? Своих правок нет — перечитать молча, есть —
    /// показать плашку.
    fn poll_disk(&mut self) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        // Оба отпечатка снимаются в каждом кадре проверки: иначе второй запомнит
        // перемену позже и скажет о ней ещё раз.
        let ron = self.watch.poll(&dir, "ron");
        let md = self.watch_md.poll(&dir, reyvec_story::pages::EXT);
        if !ron && !md {
            return;
        }
        if self.dirty.is_empty() {
            self.reload();
        } else {
            self.conflict = true;
        }
    }

    /// Плашка поверх заметки: `story/` поменяли в другом месте, а здесь есть правки.
    fn conflict_banner(&mut self, ui: &Ui, center: Rect) {
        let width = (center.width() - 2.0 * GAP_M).max(200.0);
        let choice = egui::Area::new(egui::Id::unique("story-disk-conflict"))
            .order(egui::Order::Foreground)
            .fixed_pos(center.min + vec2(GAP_M, GAP_M))
            .show(ui.ctx(), |ui| {
                ui.set_max_width(width);
                crate::editor::disk_watch::conflict_banner(
                    ui,
                    "Заметки в папке story поменяли в другом месте (другая вкладка или \
                     программа), а здесь есть незаписанные правки.",
                )
            })
            .inner;
        match choice {
            Some(true) => {
                self.dirty.clear();
                self.reload();
                self.out.push(
                    (
                        TEXT_DIM,
                        "Сюжет: взяты заметки с диска, свои правки выброшены".to_string(),
                    )
                        .into(),
                );
            }
            Some(false) => {
                self.conflict = false;
                self.save_dirty();
            }
            None => {}
        }
    }

    /// Сохранить все правки и проверить сюжет заново.
    pub(crate) fn save_dirty(&mut self) {
        if self.dirty.is_empty() || self.conflict {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            return;
        };
        for item in std::mem::take(&mut self.dirty) {
            let (rel, text) = match &item {
                Item::Vars => (
                    reyvec_story::ext::VARS_FILE.to_string(),
                    format::write(&VarsFile {
                        format: "reyvec-story-vars".into(),
                        version: format::VERSION,
                        vars: self.story.vars.clone(),
                    }),
                ),
                Item::Character(id) => match self.story.characters.get(id) {
                    Some(c) => (file_of(&self.story, &item), format::write(c)),
                    None => continue,
                },
                Item::Dialog(id) => match self.story.dialogs.get(id) {
                    Some(d) => (file_of(&self.story, &item), format::write(d)),
                    None => continue,
                },
                Item::Quest(id) => match self.story.quests.get(id) {
                    Some(q) => (file_of(&self.story, &item), format::write(q)),
                    None => continue,
                },
                Item::Lang(code) => {
                    let words: BTreeMap<_, _> = self
                        .story
                        .lang
                        .get(code)
                        .map(|w| w.iter().filter(|(_, v)| !v.is_empty()).collect())
                        .unwrap_or_default();
                    (file_of(&self.story, &item), format::write(&words))
                }
                Item::Page(name) => match self.story.pages.get(name) {
                    Some(t) => (file_of(&self.story, &item), t.clone()),
                    None => continue,
                },
                Item::Location(id) => match self.story.locations.get(id) {
                    Some(l) => (file_of(&self.story, &item), format::write(l)),
                    None => continue,
                },
            };
            let path = dir.join(&rel);
            let res = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| crate::editor::disk::write(&path, text));
            if let Err(e) = res {
                self.out
                    .push((BAD, format!("Сюжет: не записать {rel}: {e}")).into());
            }
        }
        self.rewatch();
        self.problems = reyvec_story::check::check(&mut self.story);
        let smart = self.smart_problems();
        self.problems.extend(smart);
    }

    /// Умная проверка (Сю.15) поверх обычной: карточки, до которых не дойти, разговоры
    /// без конца, условия на переменные, которые никто не меняет (скрипты проекта тоже
    /// считаются), тупики заданий с дорожек (Сх.2). Всё — предупреждения.
    fn smart_problems(&mut self) -> Vec<Problem> {
        if self.scripts_at == f64::NEG_INFINITY {
            self.reload_scripts(self.now);
        }
        let mut outside = reyvec_story::check::Outside::default();
        for (_, text) in &self.scripts {
            if !text.contains("story.set") {
                continue;
            }
            for var in self.story.vars.keys() {
                let set = reyvec_story::rename::luau_lines(text, Kind::Var, var)
                    .iter()
                    .any(|(_, line)| !line.starts_with("--") && line.contains("story.set("));
                if set {
                    outside.writes.insert(var.clone());
                }
            }
        }
        let mut out = reyvec_story::check::deep(&self.story, &outside);
        for qid in self.story.quests.keys() {
            let file = file_of(&self.story, &Item::Quest(qid.clone()));
            let l = lanes::lanes(&self.story, &self.scripts, qid);
            if let Some(p) = &l.start_problem {
                out.push(Problem::warning(&file, "", p.clone()));
            }
            for lane in &l.lanes {
                for p in &lane.problems {
                    out.push(Problem::warning(&file, &lane.stage, p.clone()));
                }
            }
        }
        if let Some(dir) = &self.dir {
            out.extend(mood_problems(&self.story, dir));
            let root = dir.parent().unwrap_or(dir);
            let shelf = super::project_files::shelf_root();
            out.extend(role_problems(
                &self.story,
                &screen_roles_in(root, shelf.as_deref()),
            ));
        }
        out
    }

    fn reload_scripts(&mut self, now: f64) {
        self.scripts = self
            .loaded_for
            .as_deref()
            .map(story_refs::project_scripts)
            .unwrap_or_default();
        self.scripts_at = now;
        if self.side == Side::Schema || self.schema_big || (self.wide != Wide::Off) {
            self.refresh_levels();
        }
    }

    /// Перечитать `data/` проекта (виды блоков), не чаще раза в 3 с.
    fn refresh_data(&mut self, now: f64) {
        if now - self.data_at < 3.0 {
            return;
        }
        self.data_at = now;
        self.data = self
            .loaded_for
            .as_deref()
            .map(|p| reyvec_data::Data::load_dir(&p.join("data")).0)
            .unwrap_or_default();
    }

    /// Открыть окно переименования.
    fn ask_rename(&mut self, kind: Kind, old: &str) {
        self.renaming = Some(Rename::new(kind, old));
        self.scripts_at = f64::NEG_INFINITY;
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.renaming.take() else {
            return;
        };
        match story_refs::rename_window(
            ctx,
            &mut r,
            &self.story,
            &self.scripts,
            self.loaded_for.as_deref(),
        ) {
            RenameAnswer::Keep => self.renaming = Some(r),
            RenameAnswer::Cancel => {}
            RenameAnswer::Apply => self.rename(r.kind, &r.old, r.new.trim()),
        }
    }

    /// Переименовать во всём сюжете и в скриптах проекта (Сю.8) и сразу сохранить.
    pub(crate) fn rename(&mut self, kind: Kind, old: &str, new: &str) {
        // Имя меняется во многих заметках сразу: прошлые состояния заметок к нему не
        // подходят.
        self.notes_undo.clear();
        self.save_dirty();
        let r = match self.story.rename(kind, old, new) {
            Ok(r) => r,
            Err(e) => {
                self.out
                    .push((BAD, format!("Не переименовать «{old}»: {e}")).into());
                return;
            }
        };
        for id in &r.dialogs {
            self.dirty.insert(Item::Dialog(id.clone()));
        }
        for id in &r.quests {
            self.dirty.insert(Item::Quest(id.clone()));
        }
        for id in &r.characters {
            self.dirty.insert(Item::Character(id.clone()));
        }
        for code in &r.langs {
            self.dirty.insert(Item::Lang(code.clone()));
        }
        for name in &r.pages {
            self.dirty.insert(Item::Page(name.clone()));
        }
        for id in &r.locations {
            self.dirty.insert(Item::Location(id.clone()));
        }
        if r.vars {
            self.dirty.insert(Item::Vars);
        }
        self.save_dirty();
        if let (Some(dir), Some((from, to))) = (&self.dir, &r.moved)
            && from != to
            && let Err(e) = std::fs::remove_file(dir.join(from))
        {
            self.out
                .push((BAD, format!("Сюжет: не убрать старый файл {from}: {e}")).into());
        }
        // Папка портретов переезжает вместе с персонажем (Сю.17).
        if kind == Kind::Character
            && let Some(dir) = &self.dir
        {
            let (from, to) = (
                reyvec_story::portraits::folder(dir, old),
                reyvec_story::portraits::folder(dir, new),
            );
            if from.is_dir() && !to.exists() {
                match std::fs::rename(&from, &to) {
                    Ok(()) => self.portraits.dirty(),
                    Err(e) => self
                        .out
                        .push((BAD, format!("Сюжет: папка портретов не переехала: {e}")).into()),
                }
            }
        }
        // Скрипты проекта: свежие с диска, чтобы не затереть правки из редактора кода.
        self.reload_scripts(self.scripts_at.max(0.0));
        let mut in_scripts = 0;
        let mut files = 0;
        for (path, text) in &self.scripts {
            let (fixed, n) = reyvec_story::rename::luau_rename(text, kind, old, new);
            if n == 0 {
                continue;
            }
            match crate::editor::disk::write(path, fixed) {
                Ok(()) => {
                    in_scripts += n;
                    files += 1;
                }
                Err(e) => self
                    .out
                    .push((BAD, format!("Не записать {}: {e}", path.display())).into()),
            }
        }
        self.scripts_at = f64::NEG_INFINITY;
        // Открытые вкладки и история переходов — на новое имя.
        let swap = |it: &mut Item| {
            let new_item = match (&*it, kind) {
                (Item::Dialog(id), Kind::Dialog) if id == old => Item::Dialog(new.into()),
                (Item::Quest(id), Kind::Quest) if id == old => Item::Quest(new.into()),
                (Item::Character(id), Kind::Character) if id == old => Item::Character(new.into()),
                (Item::Location(id), Kind::Location) if id == old => Item::Location(new.into()),
                _ => return,
            };
            *it = new_item;
        };
        self.tabs.iter_mut().for_each(swap);
        self.back.iter_mut().for_each(swap);
        self.forward.iter_mut().for_each(swap);
        if kind != Kind::Var {
            self.favorites.iter_mut().for_each(swap);
            self.store_favorites();
        }
        let scripts = if in_scripts > 0 {
            format!(", в скриптах — {in_scripts} (файлов: {files})")
        } else {
            String::new()
        };
        self.out.push(
            (
                GOOD,
                format!(
                    "Переименовано «{old}» → «{new}»: мест в сюжете — {}{scripts}",
                    r.places
                ),
            )
                .into(),
        );
        self.rewatch();
    }

    /// Рисует всё пространство «Сюжет» на месте `ui`.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Vec<StoryOut> {
        let now = ui.input(|i| i.time);
        self.now = now;
        self.keys(ui);
        self.poll_disk();
        self.refresh_lens(now, false);
        if let Some(dir) = self.dir.clone() {
            self.portraits
                .refresh(&dir, self.story.characters.keys(), now);
        }
        if !self.dirty.is_empty() {
            if now - self.last_edit > AUTOSAVE_S {
                self.save_dirty();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, BG);
        let ribbon = Rect::from_min_size(full.min, vec2(RIBBON, full.height()));
        let left = Rect::from_min_size(
            Pos2::new(ribbon.max.x, full.min.y),
            vec2(SIDEBAR, full.height()),
        );
        let rw = RIGHTBAR;
        let right = Rect::from_min_max(Pos2::new(full.max.x - rw, full.min.y), full.max);
        let center = Rect::from_min_max(
            Pos2::new(left.max.x, full.min.y),
            Pos2::new(right.min.x, full.max.y),
        );
        ui.painter().rect_filled(ribbon, 0, BAR);
        ui.painter().rect_filled(left, 0, PANEL);
        ui.painter().rect_filled(right, 0, PANEL);
        for x in [ribbon.max.x, left.max.x, right.min.x] {
            ui.painter()
                .vline(x, full.y_range(), Stroke::new(LINE, BORDER));
        }
        self.ribbon(&mut ui.new_child(UiBuilder::new().max_rect(ribbon.shrink2(vec2(6.0, 8.0)))));
        let mut l = ui.new_child(
            UiBuilder::new()
                .max_rect(left.shrink2(vec2(8.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        self.sidebar(&mut l);
        self.tree_actions(ui.ctx());
        let mut c = ui.new_child(
            UiBuilder::new()
                .max_rect(center)
                .layout(Layout::top_down(Align::Min)),
        );
        self.center(&mut c, now);
        let mut r = ui.new_child(
            UiBuilder::new()
                .max_rect(right.shrink2(vec2(8.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        self.rightbar(&mut r);
        self.switcher(ui.ctx());
        self.rename_window(ui.ctx());
        self.delete_window(ui.ctx());
        self.folder_window(ui.ctx());
        // Скрипты могли поменяться в редакторе кода: перечитываются раз в пару секунд,
        // пока видны ссылки или открыто переименование.
        let schema = self.side == Side::Schema || self.schema_big;
        let lanes = self.quest_lanes && matches!(self.current(), Some(Item::Quest(_)));
        if (self.side == Side::Links
            || schema
            || lanes
            || (self.wide != Wide::Off)
            || self.renaming.is_some())
            && now - self.scripts_at > 2.0
        {
            self.reload_scripts(now);
        }
        if self.conflict {
            self.conflict_banner(ui, center);
        }
        std::mem::take(&mut self.out)
    }

    fn keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
            self.save_dirty();
            self.out.push((GOOD, "Сюжет сохранён".to_string()).into());
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.switcher = Some(String::new());
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::J)) {
            self.bottom_open = !self.bottom_open;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) && !self.tabs.is_empty() {
            self.close_tab(self.active);
        }
    }

    fn close_tab(&mut self, i: usize) {
        self.save_dirty();
        self.tabs.remove(i);
        if self.active >= i && self.active > 0 {
            self.active -= 1;
        }
    }

    // ---- Полоса значков.

    fn ribbon(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = GAP_S;
            if glyph_button(ui, Glyph::Switch, "Быстрый переход (Ctrl+O)", false).clicked()
            {
                self.switcher = Some(String::new());
            }
            if glyph_button(
                ui,
                Glyph::Search,
                "Поиск по сюжету: имена и тексты реплик",
                false,
            )
            .clicked()
            {
                self.filter.clear();
                ui.memory_mut(|m| m.request_focus(Id::unique("story-filter")));
            }
            if glyph_button(
                ui,
                Glyph::Map,
                "Карта сюжета: всё сразу — уровни, скрипты, персонажи, диалоги, задания, переменные",
                self.wide == Wide::Map,
            )
            .clicked()
            {
                self.wide = self.wide.toggle(Wide::Map);
            }
            if glyph_button(
                ui,
                Glyph::Board,
                "Доска глав: главы столбцами, сцены карточками",
                self.wide == Wide::Board,
            )
            .clicked()
            {
                self.wide = self.wide.toggle(Wide::Board);
            }
            if glyph_button(
                ui,
                Glyph::Pin,
                "Карта мест: где кто в этот час, по распорядку дня",
                self.wide == Wide::Places,
            )
            .clicked()
            {
                self.wide = self.wide.toggle(Wide::Places);
            }
            if glyph_button(
                ui,
                Glyph::Web,
                "Паутина отношений: кто к кому как относится и где это меняется",
                self.wide == Wide::Web,
            )
            .clicked()
            {
                self.wide = self.wide.toggle(Wide::Web);
            }
            if glyph_button(
                ui,
                Glyph::Mic,
                "Озвучка: какие реплики уже со звуком, таблица для актёров",
                self.wide == Wide::Voice,
            )
            .clicked()
            {
                self.wide = self.wide.toggle(Wide::Voice);
            }
            ui.add_space(GAP_L);
            let cur = self.current();
            for (g, hint, item) in [
                (
                    Glyph::Pencil,
                    "Заметки: мир, история, места, замыслы",
                    self.first(Folder::Pages),
                ),
                (Glyph::Globe, "Мир: переменные сюжета", Some(Item::Vars)),
                (Glyph::Person, "Персонажи", self.first(Folder::Characters)),
                (Glyph::Bubble, "Диалоги", self.first(Folder::Dialogs)),
                (Glyph::Flag, "Задания", self.first(Folder::Quests)),
                (Glyph::Lang, "Переводы", self.first(Folder::Lang)),
            ] {
                let on = match (&cur, &item) {
                    (Some(a), Some(b)) => std::mem::discriminant(a) == std::mem::discriminant(b),
                    _ => false,
                };
                if glyph_button(ui, g, hint, on).clicked()
                    && let Some(item) = item
                {
                    self.open(item, false);
                }
            }
        });
    }

    fn first(&self, f: Folder) -> Option<Item> {
        self.items(f).into_iter().next().map(|(i, _)| i)
    }

    // ---- Дерево заметок.

    fn items(&self, f: Folder) -> Vec<(Item, String)> {
        let s = &self.story;
        match f {
            Folder::Characters => s
                .characters
                .values()
                .map(|c| (Item::Character(c.id.clone()), c.name.clone()))
                .collect(),
            Folder::Dialogs => s
                .dialogs
                .values()
                .map(|d| (Item::Dialog(d.id.clone()), title_or_id(&d.title, &d.id)))
                .collect(),
            Folder::Quests => s
                .quests
                .values()
                .map(|q| (Item::Quest(q.id.clone()), title_or_id(&q.title, &q.id)))
                .collect(),
            Folder::Lang => s
                .lang
                .keys()
                .map(|code| (Item::Lang(code.clone()), lang_name(code)))
                .collect(),
            Folder::Pages => s
                .pages
                .keys()
                .map(|n| (Item::Page(n.clone()), n.clone()))
                .collect(),
            Folder::Locations => s
                .locations
                .values()
                .map(|l| (Item::Location(l.id.clone()), title_or_id(&l.name, &l.id)))
                .collect(),
        }
    }

    /// Подходит ли заметка под строку поиска: имя, заголовок или текст реплик.
    fn matches(&self, item: &Item, title: &str) -> bool {
        let q = self.filter.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        // Сю.18: «#метка» в поиске — заметки с этой меткой.
        if let Some(m) = folders::tag_match(&self.filter, item, &self.story) {
            return m;
        }
        let has = |t: &str| t.to_lowercase().contains(&q);
        if has(title) {
            return true;
        }
        match item {
            Item::Character(id) => {
                has(id) || self.story.characters.get(id).is_some_and(|c| has(&c.about))
            }
            Item::Dialog(id) => {
                has(id)
                    || self.story.dialogs.get(id).is_some_and(|d| {
                        d.nodes.iter().any(|n| match n {
                            Node::Line { text, choices, .. } => {
                                has(text) || choices.iter().any(|c| has(&c.text))
                            }
                            Node::Generate { task, fallback, .. } => has(task) || has(fallback),
                            _ => false,
                        })
                    })
            }
            Item::Quest(id) => {
                has(id)
                    || self
                        .story
                        .quests
                        .get(id)
                        .is_some_and(|q| q.stages.iter().any(|s| has(&s.journal)))
            }
            Item::Vars => self.story.vars.keys().any(|k| has(k)),
            Item::Lang(code) => has(code),
            Item::Page(name) => self.story.pages.get(name).is_some_and(|t| has(t)),
            Item::Location(id) => {
                has(id) || self.story.locations.get(id).is_some_and(|l| has(&l.about))
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space(GAP_S);
            ui.label(RichText::new("Сюжет").size(FONT_TITLE).color(TEXT).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let plus = glyph_button(
                    ui,
                    Glyph::Plus,
                    "Создать: заметку, персонажа, диалог, задание, язык перевода",
                    false,
                );
                egui::Popup::menu(&plus).show(|ui| {
                    ui.set_min_width(170.0);
                    if ui.button("Новая заметка").clicked() {
                        self.create(Folder::Pages);
                    }
                    if ui.button("Новый персонаж").clicked() {
                        self.create(Folder::Characters);
                    }
                    if ui.button("Новый диалог").clicked() {
                        self.create(Folder::Dialogs);
                    }
                    if ui.button("Новое задание").clicked() {
                        self.create(Folder::Quests);
                    }
                    if ui.button("Новое место").clicked() {
                        self.create(Folder::Locations);
                    }
                    ui.menu_button("Новый язык перевода", |ui| {
                        let free: Vec<&str> = lang::LANGS
                            .iter()
                            .copied()
                            .filter(|l| !self.story.lang.contains_key(*l))
                            .collect();
                        if free.is_empty() {
                            muted(ui, "Все языки из списка уже есть");
                        }
                        for l in free {
                            if ui.button(lang_name(l)).clicked() {
                                self.add_lang(l);
                            }
                        }
                    });
                });
            });
        });
        ui.add_space(GAP_S);
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .id(Id::unique("story-filter"))
                .hint_text("Поиск по сюжету")
                .desired_width(f32::INFINITY)
                .margin(PAD_FIELD),
        );
        ui.add_space(GAP_S);
        self.lens_bar(ui);
        ui.add_space(GAP_L);
        if self.dir.as_ref().is_none_or(|d| !d.exists()) {
            ui.label(
                RichText::new("В проекте ещё нет папки story.")
                    .color(MUTED)
                    .size(FONT_BODY),
            );
            if ui.button("Создать сюжет").clicked() {
                self.edited(&Item::Vars, 0.0);
                self.save_dirty();
                self.reload();
                self.open(Item::Vars, false);
            }
            return;
        }
        // Где именно нашлось: строки под заметкой, щелчок ведёт к карточке (как поиск Obsidian).
        let hits = story_refs::search(&self.story, &self.filter);
        let query = self.filter.trim().to_lowercase();
        if !hits.is_empty() {
            muted(ui, &format!("Совпадений: {}", hits.len()));
            ui.add_space(GAP_S);
        }
        let mut jump = None;
        // Внизу — «Избранное» и имя проекта; дерево — на остальном месте.
        let fav_h = self.favorites_height(ui.available_height() - FOOTER);
        egui::ScrollArea::vertical()
            .id_salt("story-tree")
            .auto_shrink([false, false])
            .max_height(ui.available_height() - FOOTER - fav_h)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let vars_title = format!("Мир · {} переменных", self.story.vars.len());
                if self.matches(&Item::Vars, &vars_title) {
                    let r = self.item_row(ui, "tree", &Item::Vars, &vars_title, 0.0);
                    self.item_clicks(ui, &r, &Item::Vars);
                    self.item_menu(&r, &Item::Vars);
                }
                for (i, (f, name)) in FOLDERS.iter().enumerate() {
                    let items: Vec<_> = self
                        .items(*f)
                        .into_iter()
                        .filter(|(it, t)| {
                            self.in_lens(it)
                                && (self.matches(it, t) || hits.iter().any(|h| h.item == *it))
                        })
                        .collect();
                    if items.is_empty() && !self.filter.trim().is_empty() {
                        continue;
                    }
                    let open = !self.closed.contains(&(i as u8)) || !self.filter.trim().is_empty();
                    let fr = folder_row(ui, name, items.len(), open);
                    self.folder_menu(&fr, *f);
                    // Заметку, брошенную на заголовок раздела, — обратно в корень.
                    self.drop_into(ui, &fr, *f, "");
                    if fr.clicked() {
                        if open {
                            self.closed.insert(i as u8);
                        } else {
                            self.closed.remove(&(i as u8));
                        }
                    }
                    if open {
                        self.section_rows(ui, *f, items, &hits, &query, &mut jump);
                    }
                }
            });
        if let Some(h) = jump {
            self.open(h.item, false);
            if !h.place.is_empty() {
                self.scroll_to = Some(h.place);
            }
        }
        let full = ui.max_rect();
        let fav = Rect::from_min_max(
            Pos2::new(full.min.x, full.max.y - FOOTER - fav_h),
            Pos2::new(full.max.x, full.max.y - FOOTER + 4.0),
        );
        self.favorites_panel(ui, fav);
        // Внизу — имя проекта, как имя хранилища в Obsidian.
        let name = self
            .loaded_for
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| "проект".into(), |n| n.to_string_lossy().into_owned());
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                mark(ui, "house", MUTED);
                ui.label(RichText::new(name).color(MUTED).size(FONT_SMALL));
            });
        });
    }

    /// Новый язык перевода: пустой файл `lang/<код>.ron`.
    fn add_lang(&mut self, code: &str) {
        self.story.lang.entry(code.to_string()).or_default();
        let item = Item::Lang(code.to_string());
        self.edited(&item, 0.0);
        self.save_dirty();
        self.open(item, false);
    }

    /// Новая заметка с именем, которого ещё нет.
    fn create(&mut self, f: Folder) {
        let s = &mut self.story;
        let free = |base: &str, taken: &dyn Fn(&str) -> bool| {
            (1..)
                .map(|n| {
                    if n == 1 {
                        base.to_string()
                    } else {
                        format!("{base}_{n}")
                    }
                })
                .find(|id| !taken(id))
                .unwrap_or_default()
        };
        let item = match f {
            Folder::Characters => {
                let id = free("novyi_personazh", &|id| s.characters.contains_key(id));
                s.characters.insert(
                    id.clone(),
                    Character {
                        format: "reyvec-character".into(),
                        version: format::VERSION,
                        id: id.clone(),
                        name: "Новый персонаж".into(),
                        color: "#AEB5C4".into(),
                        about: String::new(),
                        lines: LineSettings::default(),
                        relations: BTreeMap::new(),
                        day: Vec::new(),
                        chats: Vec::new(),
                        blocks: BTreeMap::new(),
                    },
                );
                s.files.insert(
                    format!("c:{id}"),
                    format!("characters/{id}.{}", reyvec_story::ext::CHARACTER),
                );
                Item::Character(id)
            }
            Folder::Dialogs => {
                let id = free("novyi_dialog", &|id| s.dialogs.contains_key(id));
                let who = s
                    .characters
                    .keys()
                    .find(|k| *k != "hero")
                    .cloned()
                    .unwrap_or_default();
                s.dialogs.insert(
                    id.clone(),
                    Dialog {
                        format: "reyvec-dialog".into(),
                        version: format::VERSION,
                        id: id.clone(),
                        title: "Новый диалог".into(),
                        with: if who.is_empty() {
                            Vec::new()
                        } else {
                            vec![who.clone()]
                        },
                        about: String::new(),
                        place: String::new(),
                        start: String::new(),
                        lines: LineSettings::default(),
                        notes: Default::default(),
                        groups: Vec::new(),
                        nodes: vec![
                            Node::Line {
                                id: "nachalo".into(),
                                at: (0.0, 0.0),
                                who,
                                text: "Привет.".into(),
                                settings: LineSettings::default(),
                                choices: Vec::new(),
                                next: "konec".into(),
                                key: String::new(),
                            },
                            Node::End {
                                id: "konec".into(),
                                at: (380.0, 0.0),
                            },
                        ],
                    },
                );
                s.files.insert(
                    format!("d:{id}"),
                    format!("dialogs/{id}.{}", reyvec_story::ext::DIALOG),
                );
                Item::Dialog(id)
            }
            Folder::Quests => {
                let id = free("novoe_zadanie", &|id| s.quests.contains_key(id));
                s.quests.insert(
                    id.clone(),
                    Quest {
                        format: "reyvec-quest".into(),
                        version: format::VERSION,
                        id: id.clone(),
                        title: "Новое задание".into(),
                        description: String::new(),
                        stages: vec![new_stage("nachalo")],
                        rewards: Vec::new(),
                        fail_when: String::new(),
                        start_on: None,
                    },
                );
                s.files.insert(
                    format!("q:{id}"),
                    format!("quests/{id}.{}", reyvec_story::ext::QUEST),
                );
                Item::Quest(id)
            }
            Folder::Locations => {
                let id = free("novoe_mesto", &|id| s.locations.contains_key(id));
                s.locations.insert(
                    id.clone(),
                    reyvec_story::Location {
                        format: "reyvec-place".into(),
                        version: format::VERSION,
                        id: id.clone(),
                        name: "Новое место".into(),
                        color: String::new(),
                        about: String::new(),
                    },
                );
                s.files.insert(
                    format!("m:{id}"),
                    format!("places/{id}.{}", reyvec_story::ext::PLACE),
                );
                Item::Location(id)
            }
            Folder::Lang => return,
            Folder::Pages => {
                self.create_page(None);
                return;
            }
        };
        self.edited(&item, 0.0);
        self.save_dirty();
        self.open(item, false);
    }

    // ---- Середина: вкладки, путь, текст.

    fn center(&mut self, ui: &mut Ui, now: f64) {
        self.tab_bar(ui);
        // Ниже вкладок — заметка, под ней — панель «Тест / Проверка».
        let rest = ui.available_rect_before_wrap();
        let h = self.bottom_height(rest.height());
        let note = Rect::from_min_max(rest.min, Pos2::new(rest.max.x, rest.max.y - h));
        let panel = Rect::from_min_max(note.left_bottom(), rest.max);
        let mut n = ui.new_child(
            UiBuilder::new()
                .max_rect(note)
                .layout(Layout::top_down(Align::Min)),
        );
        n.set_clip_rect(note);
        self.note_undo_keys(ui.ctx());
        if let Some((left, right)) = self.split_rects(note) {
            let mut n = ui.new_child(
                UiBuilder::new()
                    .max_rect(left)
                    .layout(Layout::top_down(Align::Min)),
            );
            n.set_clip_rect(left);
            self.note(&mut n, now);
            self.split_pane(ui, right, now);
        } else {
            self.note(&mut n, now);
        }
        self.track_note(ui.ctx(), now);
        self.bottom_panel(ui, panel);
        ui.advance_cursor_after_rect(rest);
    }

    /// Заметка (персонаж, задание, переменные) нарисована: её правка — шаг отмены (К.3в).
    fn track_note(&mut self, ctx: &egui::Context, now: f64) {
        let Some(item) = self
            .current()
            .filter(|i| !(self.wide != Wide::Off) && undo::NoteUndo::covers(i))
        else {
            return;
        };
        let changed = self.last_edit == now && self.dirty.contains(&item);
        let focus = ctx.memory(|m| m.focused());
        let story = &self.story;
        self.notes_undo.track(story, &item, focus, changed, || {
            format!("правка «{}»", item_title(story, &item))
        });
    }

    /// Ctrl+Z и Ctrl+Y (Ctrl+Shift+Z) в заметке, когда не печатают в поле (буквы в поле
    /// отменяет само поле).
    fn note_undo_keys(&mut self, ctx: &egui::Context) {
        if self.current().is_none_or(|i| !undo::NoteUndo::covers(&i))
            || (self.wide != Wide::Off)
            || ctx.memory(|m| m.focused().is_some())
        {
            return;
        }
        let (y, z) = ctx.input_mut(|i| {
            let y = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y);
            (y, i.consume_key(Modifiers::COMMAND, Key::Z))
        });
        if y {
            self.step_note(false);
        } else if z {
            self.step_note(true);
        }
    }

    /// Отменить (`back`) или вернуть правку открытой заметки: диалога — на схеме, остальных
    /// — в их истории.
    pub(crate) fn step_note(&mut self, back: bool) {
        let Some(item) = self.current() else {
            return;
        };
        let changed = match &item {
            Item::Dialog(id) => match self.story.dialogs.get_mut(id) {
                Some(d) if back => self.graph.undo(d),
                Some(d) => self.graph.redo(d),
                None => false,
            },
            _ => self.notes_undo.step(&mut self.story, &item, back),
        };
        if changed {
            let now = self.now;
            self.edited(&item, now);
        }
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в открытой заметке (меню «Правка»).
    pub(crate) fn history(&self) -> super::tool::Undo<'_> {
        let (undo, redo) = match self.current() {
            Some(Item::Dialog(id)) => self.graph.labels(&id),
            Some(item) => self.notes_undo.labels(&item),
            None => (None, None),
        };
        super::tool::Undo { undo, redo }
    }

    /// Открытая заметка под вкладками.
    fn note(&mut self, ui: &mut Ui, now: f64) {
        if self.wide != Wide::Off {
            let mut s = ui.new_child(
                UiBuilder::new()
                    .max_rect(
                        ui.available_rect_before_wrap()
                            .shrink2(vec2(GAP_XXL, GAP_L)),
                    )
                    .layout(Layout::top_down(Align::Min)),
            );
            match self.wide {
                Wide::Board => self.board_view(&mut s),
                Wide::Places => self.places_view(&mut s),
                Wide::Web => self.web_view(&mut s),
                Wide::Voice => self.voice_view(&mut s),
                _ => self.map_view(&mut s),
            }
            return;
        }
        let Some(item) = self.current() else {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Нет открытых заметок")
                        .size(FONT_H2)
                        .color(TEXT_DIM),
                );
                ui.label(RichText::new("Выберите заметку слева или нажмите Ctrl+O").color(MUTED));
            });
            return;
        };
        self.nav_bar(ui, &item);
        if self.schema_big {
            let mut s = ui.new_child(
                UiBuilder::new()
                    .max_rect(
                        ui.available_rect_before_wrap()
                            .shrink2(vec2(GAP_XXL, GAP_L)),
                    )
                    .layout(Layout::top_down(Align::Min)),
            );
            self.schema_view(&mut s, true);
            return;
        }
        if let Item::Quest(id) = &item {
            self.quest_bar(ui);
            if self.quest_lanes {
                let mut l = ui.new_child(
                    UiBuilder::new()
                        .max_rect(
                            ui.available_rect_before_wrap()
                                .shrink2(vec2(GAP_XXL, GAP_L)),
                        )
                        .layout(Layout::top_down(Align::Min)),
                );
                self.lanes_view(&mut l, id);
                return;
            }
        }
        if let Item::Dialog(id) = &item {
            self.dialog_bar(ui, id, now);
            if !self.script {
                if let Some(node) = self.scroll_to.take() {
                    self.graph.focus(id, &node);
                }
                let changed = self.dialog_schema(ui, id);
                self.track_dialog(ui, id, changed);
                if changed {
                    self.edited(&item, now);
                }
                return;
            }
            if let Some(d) = self.story.dialogs.get_mut(id)
                && self.graph.undo_keys(ui.ctx(), d)
            {
                self.edited(&item, now);
            }
        }
        self.sheet(ui, &item, now, "story-note");
    }

    /// Заметка листом с прокруткой: персонаж, задание, переменные, перевод, заметка, место,
    /// диалог «Сценарием». `salt` различает основную половину и правую (Сю.19).
    fn sheet(&mut self, ui: &mut Ui, item: &Item, now: f64, salt: &str) {
        let item = item.clone();
        let width = ui.available_width();
        // Лист персонажа шире обычной заметки: в нём две колонки карточек.
        let readable = if matches!(item, Item::Character(_)) {
            character::SHEET
        } else {
            READABLE
        };
        let pad = ((width - readable) / 2.0).max(GAP_XXL * 2.0);
        egui::ScrollArea::vertical()
            .id_salt((salt, format!("{item:?}")))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin {
                        left: pad as i8,
                        right: pad as i8,
                        top: 20,
                        bottom: 60,
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(readable.min(width - 2.0 * pad));
                        ui.spacing_mut().item_spacing.y = GAP_L;
                        let changed = match &item {
                            Item::Vars => self.vars_view(ui),
                            Item::Character(id) => self.character_view(ui, id),
                            Item::Dialog(id) => self.dialog_view(ui, id),
                            Item::Quest(id) => self.quest_view(ui, id),
                            Item::Lang(code) => self.lang_view(ui, code),
                            Item::Page(name) => self.page_view(ui, name),
                            Item::Location(id) => self.location_view(ui, id),
                        };
                        if let Item::Dialog(id) = &item {
                            self.track_dialog(ui, id, changed);
                        }
                        if changed {
                            self.edited(&item, now);
                        }
                    });
            });
    }

    /// Правки полей диалога — в шаги Ctrl+Z (на схеме и в «Сценарии»).
    fn track_dialog(&mut self, ui: &Ui, id: &str, changed: bool) {
        let focus = ui.ctx().memory(|m| m.focused());
        if let Some(d) = self.story.dialogs.get(id) {
            self.graph.track(d, focus, changed);
        }
    }

    /// Полоса над заданием: «Описание / Дорожки» (Сх.2).
    fn quest_bar(&mut self, ui: &mut Ui) {
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            ui.add_space(GAP_L);
            for (lanes, name, hint) in [
                (false, "Описание", "Стадии, цели и награда"),
                (
                    true,
                    "Дорожки",
                    "Стадии слева направо: кто даёт задание, кто переводит на стадию и что проверяет",
                ),
            ] {
                if ui
                    .selectable_label(self.quest_lanes == lanes, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.quest_lanes = lanes;
                }
            }
        });
        ui.add_space(GAP_S);
    }

    /// Полоса над диалогом: «Схема / Сценарий» и, на схеме, кнопки новых карточек.
    fn dialog_bar(&mut self, ui: &mut Ui, id: &str, now: f64) {
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            ui.add_space(GAP_L);
            for (script, text, name, hint) in [
                (false, false, "Схема", "Карточки и стрелки"),
                (
                    true,
                    false,
                    "Сценарий",
                    "Реплики по порядку, тексты правятся",
                ),
                (
                    true,
                    true,
                    "Текст",
                    "Весь диалог текстом, как пьеса: правится целиком (Сю.13)",
                ),
            ] {
                if ui
                    .selectable_label(self.script == script && self.text_view == text, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.script = script;
                    self.text_view = text;
                    self.typed = None;
                }
            }
            if icon_text(ui, "pencil", id, TEXT, true)
                .on_hover_text("Переименовать диалог везде: в других диалогах и скриптах")
                .clicked()
            {
                self.ask_rename(Kind::Dialog, id);
            }
            if self.script {
                return;
            }
            if ui
                .button("Разложить")
                .on_hover_text("Расставить карточки столбцами от начала разговора")
                .clicked()
                && let Some(d) = self.story.dialogs.get_mut(id)
            {
                self.graph.arrange(d);
                self.edited(&Item::Dialog(id.to_string()), now);
            }
            // Выбрана реплика — модель может предложить варианты (Сю.11).
            let line = self.graph.selected.clone().filter(|n| {
                self.story
                    .dialogs
                    .get(id)
                    .and_then(|d| d.node(n))
                    .is_some_and(|n| matches!(n, Node::Line { .. }))
            });
            if let Some(node) = line {
                for (what, name, hint) in [
                    (
                        Suggest::Line,
                        "Другими словами",
                        "Модель предложит, как ещё сказать эту реплику",
                    ),
                    (
                        Suggest::Answers,
                        "Ответы игрока",
                        "Модель предложит варианты ответа игрока на реплику",
                    ),
                ] {
                    if icon_text(ui, "sparkles", name, TEXT, true)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        self.suggest(id, &node, what);
                    }
                }
            }
        });
        if self.script {
            ui.add_space(GAP_S);
            return;
        }
        if self.suggestions_strip(ui, id) {
            self.edited(&Item::Dialog(id.to_string()), now);
        }
        ui.add_space(GAP_S);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(GAP_L);
            ui.label(RichText::new("Добавить:").color(MUTED).size(FONT_CHIP));
            ui.spacing_mut().button_padding = vec2(GAP_M, 2.0);
            ui.spacing_mut().item_spacing.x = GAP_S;
            let who = self
                .story
                .dialogs
                .get(id)
                .and_then(|d| d.with.first().cloned())
                .unwrap_or_default();
            for kind in NODE_KINDS {
                let b = egui::Button::new(
                    RichText::new(kind.title())
                        .size(FONT_SMALL + 1.0)
                        .color(Color32::WHITE),
                )
                .fill(kind.color())
                .corner_radius(RADIUS_M);
                if ui.add(b).on_hover_text(kind.hint()).clicked()
                    && let Some(d) = self.story.dialogs.get_mut(id)
                {
                    self.graph.add(d, kind, &who);
                    self.edited(&Item::Dialog(id.to_string()), now);
                }
            }
        });
        ui.add_space(GAP_S);
    }

    /// Спросить модель о вариантах для реплики `node`.
    pub(crate) fn suggest(&mut self, dialog: &str, node: &str, what: Suggest) {
        let got = self.story.suggest(dialog, node, what, SUGGESTIONS);
        self.suggested = Some(Suggested {
            dialog: dialog.into(),
            node: node.into(),
            what,
            got,
        });
    }

    /// Взять вариант `i`: заменить текст реплики или добавить ответ игрока.
    pub(crate) fn take_suggestion(&mut self, i: usize) -> bool {
        let Some(sg) = &self.suggested else {
            return false;
        };
        let Some(text) = sg.got.as_ref().ok().and_then(|v| v.get(i)).cloned() else {
            return false;
        };
        let Some(Node::Line {
            text: line,
            choices,
            next,
            ..
        }) = self
            .story
            .dialogs
            .get_mut(&sg.dialog)
            .and_then(|d| d.nodes.iter_mut().find(|n| n.id() == sg.node))
        else {
            return false;
        };
        match sg.what {
            Suggest::Line => *line = text,
            Suggest::Answers => {
                // Первый ответ забирает стрелку «дальше», остальные пока никуда не ведут.
                choices.push(Choice {
                    text,
                    when: String::new(),
                    next: std::mem::take(next),
                    key: String::new(),
                });
            }
        }
        if let Some(Suggested { got: Ok(v), .. }) = &mut self.suggested {
            v.remove(i);
        }
        true
    }

    /// Полоса с вариантами модели под кнопками диалога. `true` — диалог поменялся.
    fn suggestions_strip(&mut self, ui: &mut Ui, id: &str) -> bool {
        let Some(sg) = &self.suggested else {
            return false;
        };
        if sg.dialog != id || self.graph.selected.as_deref() != Some(sg.node.as_str()) {
            return false;
        }
        let mut take = None;
        let mut close = false;
        ui.add_space(GAP_S);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(GAP_L);
            match &sg.got {
                Err(e) if e == "модель не подключена" => {
                    muted(
                        ui,
                        "Модель не подключена: варианты появятся, когда выберем модель \
                         (облако по ключу или своя на ПК).",
                    );
                }
                Err(e) => {
                    ui.label(RichText::new(format!("Модель не помогла: {e}")).color(BAD));
                }
                Ok(v) if v.is_empty() => muted(ui, "Все варианты взяты."),
                Ok(v) => {
                    muted(ui, "Взять:");
                    for (i, t) in v.iter().enumerate() {
                        if ui.button(t).clicked() {
                            take = Some(i);
                        }
                    }
                }
            }
            if icon_only(ui, "x", "Убрать варианты").clicked() {
                close = true;
            }
        });
        if close {
            self.suggested = None;
        }
        take.is_some_and(|i| self.take_suggestion(i))
    }

    /// Схема карточек на всё оставшееся место. `true` — диалог поменялся.
    fn dialog_schema(&mut self, ui: &mut Ui, id: &str) -> bool {
        let speakers: Vec<Speaker> = self
            .story
            .characters
            .values()
            .map(|c| {
                let moods = self.portraits.moods(&c.id).to_vec();
                let faces = moods
                    .iter()
                    .map(|m| self.portraits.texture(ui.ctx(), &m.file))
                    .collect();
                Speaker {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    color: parse_hex(&c.color).unwrap_or(TEXT),
                    moods,
                    faces,
                }
            })
            .collect();
        let dialogs: Vec<String> = self.story.dialogs.keys().cloned().collect();
        let Some(d) = self.story.dialogs.get_mut(id) else {
            return false;
        };
        self.graph.playing = self
            .player
            .at()
            .filter(|(dlg, _)| *dlg == id)
            .map(|(_, n)| n.to_string());
        let around = Around {
            speakers: &speakers,
            dialogs: &dialogs,
        };
        let changed = self.graph.draw(ui, d, &around);
        if let Some(node) = self.graph.play_from.take() {
            self.play_from(id, Some(&node));
        }
        changed
    }

    /// Для снимка вида: проигрыватель справа, разговор дошёл до вариантов.
    #[cfg(test)]
    pub(crate) fn preview_play(&mut self, dialog: &str) {
        self.test_dialog(dialog);
        self.player.go_on(&mut self.story);
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let (bar, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), TAB_HEIGHT + 6.0), Sense::hover());
        ui.painter().rect_filled(bar, 0, PANEL);
        ui.painter()
            .hline(bar.x_range(), bar.max.y - 0.5, Stroke::new(LINE, BORDER));
        let mut x = bar.min.x + GAP_L;
        let mut close = None;
        let mut pick = None;
        let mut beside = None;
        for (i, item) in self.tabs.iter().enumerate() {
            let title = item_title(&self.story, item);
            let font = FontId::proportional(FONT_BODY);
            let galley = ui.painter().layout_no_wrap(title, font, TEXT);
            let w = (galley.size().x + 44.0).clamp(110.0, 220.0);
            let rect = Rect::from_min_size(Pos2::new(x, bar.min.y + 6.0), vec2(w, TAB_HEIGHT));
            let r = ui.interact(rect, Id::unique(("story-tab", i)), Sense::click());
            let on = i == self.active;
            if on {
                ui.painter().rect_filled(
                    rect,
                    CornerRadius {
                        nw: RADIUS_M,
                        ne: RADIUS_M,
                        sw: 0,
                        se: 0,
                    },
                    BG,
                );
            } else if r.hovered() {
                ui.painter().rect_filled(rect.shrink(3.0), RADIUS_S, HOVER);
            }
            let color = if on { TEXT } else { TEXT_DIM };
            ui.painter()
                .with_clip_rect(rect.shrink2(vec2(12.0, 0.0)))
                .galley(
                    Pos2::new(rect.min.x + 12.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    color,
                );
            let xr = Rect::from_center_size(
                Pos2::new(rect.max.x - 15.0, rect.center().y),
                vec2(18.0, 18.0),
            );
            if self.dirty.contains(item) && !r.hovered() {
                ui.painter().circle_filled(xr.center(), 3.5, TEXT_DIM);
            } else if r.hovered() || on {
                let xresp = ui.interact(xr, Id::unique(("story-tab-x", i)), Sense::click());
                if xresp.hovered() {
                    ui.painter().rect_filled(xr, RADIUS_S, HOVER);
                }
                paint_glyph(ui.painter(), xr.center(), Glyph::Close, MUTED);
                if xresp.clicked() {
                    close = Some(i);
                }
            }
            if r.clicked() {
                pick = Some(i);
            }
            if r.middle_clicked() {
                close = Some(i);
            }
            if !on {
                r.context_menu(|ui| {
                    if ui
                        .button("Открыть рядом")
                        .on_hover_text("Справа от открытой заметки: две заметки сразу")
                        .clicked()
                    {
                        beside = Some(item.clone());
                        ui.close();
                    }
                });
            }
            x += w + 2.0;
        }
        // «+» — открыть ещё одну заметку рядом, в новой вкладке.
        let plus = Rect::from_center_size(
            Pos2::new(x + 16.0, bar.min.y + 6.0 + TAB_HEIGHT / 2.0),
            vec2(24.0, 24.0),
        );
        let pr = ui
            .interact(plus, Id::unique("story-tab-plus"), Sense::click())
            .on_hover_text("Открыть ещё заметку в новой вкладке (Ctrl+щелчок в дереве — тоже)");
        if pr.hovered() {
            ui.painter().rect_filled(plus, RADIUS_S, HOVER);
        }
        paint_glyph(ui.painter(), plus.center(), Glyph::Plus, MUTED);
        if pr.clicked() {
            self.switcher = Some(String::new());
            self.switch_new_tab = true;
        }
        // «▶ Тест» справа: проиграть открытый диалог в нижней панели.
        let dialog = match self.current() {
            Some(Item::Dialog(id)) => Some(id),
            _ => None,
        };
        let mut right = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    Pos2::new(bar.max.x - 120.0, bar.min.y + 4.0),
                    Pos2::new(bar.max.x - GAP_L, bar.max.y - 4.0),
                ))
                .layout(Layout::right_to_left(Align::Center)),
        );
        let test = icon_text(&mut right, "play", "Тест", GOOD, dialog.is_some())
            .on_hover_text(
                "Проиграть открытый диалог внизу, как в игре (Ctrl+J — показать или скрыть панель)",
            )
            .on_disabled_hover_text("Откройте вкладку диалога");
        if test.clicked()
            && let Some(id) = dialog
        {
            self.test_dialog(&id);
        }
        if let Some(i) = close {
            self.close_tab(i);
        } else if let Some(i) = pick {
            self.active = i;
        } else if let Some(item) = beside {
            self.open_beside(item);
        }
    }

    fn nav_bar(&mut self, ui: &mut Ui, item: &Item) {
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            ui.add_space(GAP_L);
            if glyph_enabled(ui, Glyph::Back, "Назад", !self.back.is_empty()).clicked()
                && let Some(prev) = self.back.pop()
            {
                if let Some(cur) = self.current() {
                    self.forward.push(cur);
                }
                self.show(prev, false);
            }
            if glyph_enabled(ui, Glyph::Forward, "Вперёд", !self.forward.is_empty()).clicked()
                && let Some(next) = self.forward.pop()
            {
                if let Some(cur) = self.current() {
                    self.back.push(cur);
                }
                self.show(next, false);
            }
            let folder = match item {
                Item::Vars => "Мир",
                Item::Character(_) => "Персонажи",
                Item::Dialog(_) => "Диалоги",
                Item::Quest(_) => "Задания",
                Item::Lang(_) => "Переводы",
                Item::Page(_) => "Заметки",
                Item::Location(_) => "Места",
            };
            let title = item_title(&self.story, item);
            ui.with_layout(
                Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.label(
                        RichText::new(format!("{folder}  /  {title}"))
                            .color(MUTED)
                            .size(FONT_CHIP),
                    );
                },
            );
        });
    }

    fn vars_view(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        inline_title_static(ui, "Мир");
        ui.label(
            RichText::new(
                "Переменные сюжета: что произошло и что известно. Условия в диалогах читают их \
                 по имени: kuznec.znakom, hero.money >= 10. Здесь — значения в начале игры.",
            )
            .color(TEXT_DIM)
            .size(FONT_NOTE),
        );
        ui.add_space(GAP_L);
        let mut remove = None;
        let mut rename = None;
        egui::Grid::new("story-vars")
            .num_columns(4)
            .spacing(vec2(GAP_XL, GAP_M))
            .striped(false)
            .show(ui, |ui| {
                for h in ["Имя", "Тип", "В начале игры", ""] {
                    ui.label(RichText::new(h).color(MUTED).size(FONT_SMALL));
                }
                ui.end_row();
                let names: Vec<String> = self.story.vars.keys().cloned().collect();
                for name in names {
                    ui.label(RichText::new(&name).monospace().color(TEXT));
                    let v = self.story.vars.get_mut(&name).expect("имя из списка");
                    let mut kind = kind_index(v);
                    egui::ComboBox::from_id_salt(("var-kind", &name))
                        .width(110.0)
                        .selected_text(KINDS[kind])
                        .show_ui(ui, |ui| {
                            for (i, k) in KINDS.iter().enumerate() {
                                ui.selectable_value(&mut kind, i, *k);
                            }
                        });
                    if kind != kind_index(v) {
                        *v = convert(v, kind);
                        changed = true;
                    }
                    changed |= value_edit(ui, v, &name);
                    ui.horizontal(|ui| {
                        if rename_button(ui) {
                            rename = Some(name.clone());
                        }
                        if glyph_button(ui, Glyph::Close, "Удалить переменную", false).clicked()
                        {
                            remove = Some(name.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some(name) = remove {
            self.story.vars.remove(&name);
            changed = true;
        }
        if let Some(name) = rename {
            self.ask_rename(Kind::Var, &name);
        }
        ui.add_space(GAP_L);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.new_var.0)
                    .hint_text("новая.переменная")
                    .desired_width(200.0)
                    .font(FontId::monospace(FONT_MONO))
                    .margin(PAD_FIELD),
            );
            egui::ComboBox::from_id_salt("new-var-kind")
                .width(110.0)
                .selected_text(KINDS[self.new_var.1])
                .show_ui(ui, |ui| {
                    for (i, k) in KINDS.iter().enumerate() {
                        ui.selectable_value(&mut self.new_var.1, i, *k);
                    }
                });
            let name = self.new_var.0.trim().to_string();
            let ok = reyvec_story::valid_id(&name) && !self.story.vars.contains_key(&name);
            if ui.add_enabled(ok, egui::Button::new("Добавить")).clicked() {
                self.story
                    .vars
                    .insert(name, convert(&Value::Bool(false), self.new_var.1));
                self.new_var.0.clear();
                changed = true;
            }
        });
        if !self.new_var.0.trim().is_empty() && !reyvec_story::valid_id(self.new_var.0.trim()) {
            ui.label(
                RichText::new("Имя: латиница в нижнем регистре, цифры, _ и точка (kuznec.znakom)")
                    .color(BAD)
                    .size(FONT_SMALL),
            );
        }
        changed
    }

    fn dialog_view(&mut self, ui: &mut Ui, id: &str) -> bool {
        let mut changed = false;
        let names: BTreeMap<String, (String, Color32)> = self
            .story
            .characters
            .values()
            .map(|c| {
                (
                    c.id.clone(),
                    (c.name.clone(), parse_hex(&c.color).unwrap_or(TEXT)),
                )
            })
            .collect();
        let dialogs: Vec<String> = self.story.dialogs.keys().cloned().collect();
        let mut rename = false;
        let Some(d) = self.story.dialogs.get_mut(id) else {
            return false;
        };
        changed |= inline_title(ui, &mut d.title, "Заголовок диалога");
        let node_ids: Vec<String> = d.nodes.iter().map(|n| n.id().to_string()).collect();
        properties(ui, |ui| {
            prop(ui, "Имя в коде", |ui| {
                ui.label(RichText::new(&d.id).monospace().color(TEXT_DIM));
                rename |= rename_button(ui);
            });
            prop(ui, "Участники", |ui| {
                let mut with = d.with.join(", ");
                if ui
                    .add(
                        TextEdit::singleline(&mut with)
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    d.with = with
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    changed = true;
                }
            });
            prop(ui, "Начало", |ui| {
                let shown = d.start_node().unwrap_or("").to_string();
                egui::ComboBox::from_id_salt("dialog-start")
                    .selected_text(&shown)
                    .show_ui(ui, |ui| {
                        for n in &node_ids {
                            if ui.selectable_label(*n == shown, n).clicked() {
                                d.start = n.clone();
                                changed = true;
                            }
                        }
                    });
            });
            prop(ui, "Карточек", |ui| {
                ui.label(RichText::new(d.nodes.len().to_string()).color(TEXT_DIM));
            });
            changed |= line_settings(ui, &mut d.lines, "dialog");
        });
        let text_view = self.text_view;
        if text_view {
            changed |= typed_dialog(ui, d, &mut self.typed);
        } else {
            callout(
                ui,
                "Сценарий — тот же диалог текстом: реплики и варианты можно править здесь. \
                 Новые карточки и стрелки — на схеме.",
            );
        }
        let mut jump_to = None;
        let mut open = None;
        for node in d.nodes.iter_mut().filter(|_| !text_view) {
            let nid = node.id().to_string();
            let anchor = ui.label(
                RichText::new(format!("#{nid}"))
                    .monospace()
                    .size(FONT_SMALL)
                    .color(MUTED),
            );
            if self.scroll_to.as_deref() == Some(nid.as_str()) {
                anchor.scroll_to_me(Some(Align::Min));
                self.scroll_to = None;
            }
            match node {
                Node::Line {
                    who,
                    text,
                    choices,
                    next,
                    ..
                } => {
                    let (name, color) = names
                        .get(who.as_str())
                        .cloned()
                        .unwrap_or_else(|| (who.clone(), BAD));
                    ui.label(RichText::new(name).color(color).strong().size(FONT_NOTE));
                    changed |= ui
                        .add(
                            TextEdit::multiline(text)
                                .frame(Frame::NONE)
                                .font(FontId::proportional(FONT_NOTE))
                                .desired_width(f32::INFINITY)
                                .desired_rows(1),
                        )
                        .changed();
                    for (i, c) in choices.iter_mut().enumerate() {
                        changed |= choice_row(ui, c, i, &nid, &mut jump_to);
                    }
                    if !next.is_empty() {
                        arrow(ui, "дальше", next, &mut jump_to);
                    }
                }
                Node::Generate {
                    who,
                    task,
                    fallback,
                    next,
                    ..
                } => {
                    let (name, color) = names
                        .get(who.as_str())
                        .cloned()
                        .unwrap_or_else(|| (who.clone(), BAD));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(name).color(color).strong().size(FONT_NOTE));
                        mark(ui, "sparkles", MUTED);
                        muted(ui, "скажет своими словами:");
                        ui.label(RichText::new(task.as_str()).italics().color(TEXT_DIM));
                    });
                    ui.horizontal(|ui| {
                        muted(ui, "без модели:");
                        changed |= ui
                            .add(
                                TextEdit::multiline(fallback)
                                    .frame(Frame::NONE)
                                    .font(FontId::proportional(FONT_NOTE))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(1),
                            )
                            .changed();
                    });
                    if !next.is_empty() {
                        arrow(ui, "дальше", next, &mut jump_to);
                    }
                }
                Node::Check { when, yes, no, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "split", MUTED);
                        muted(ui, "если");
                        code(ui, when);
                        link(ui, &format!("да → {yes}"), yes, &mut jump_to);
                        link(ui, &format!("нет → {no}"), no, &mut jump_to);
                    });
                }
                Node::Set { changes, next, .. } => {
                    for ch in changes.iter() {
                        ui.horizontal_wrapped(|ui| {
                            muted(ui, "=");
                            code(ui, &change_text(ch));
                        });
                    }
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Event {
                    name, args, next, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ событие");
                        code(ui, &format!("{name}({})", args_text(args)));
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Run {
                    func, args, next, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ выполнить");
                        code(ui, &format!("{func}({})", args_text(args)));
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Jump { dialog, node, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ перейти в диалог");
                        let known = dialogs.contains(dialog);
                        let label = if node.is_empty() {
                            dialog.clone()
                        } else {
                            format!("{dialog} #{node}")
                        };
                        if ui
                            .link(RichText::new(label).color(if known { SELECT } else { BAD }))
                            .clicked()
                            && known
                        {
                            open = Some(Item::Dialog(dialog.clone()));
                        }
                    });
                }
                Node::Random { next, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "dices", MUTED);
                        muted(ui, "наугад:");
                        for n in next.iter() {
                            link(ui, n, n, &mut jump_to);
                        }
                    });
                }
                Node::Chance {
                    percent, yes, no, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "percent", MUTED);
                        muted(ui, &format!("с вероятностью {percent}%"));
                        link(ui, &format!("да → {yes}"), yes, &mut jump_to);
                        link(ui, &format!("нет → {no}"), no, &mut jump_to);
                    });
                }
                Node::Wait { seconds, next, .. } => {
                    let t = seconds.map_or_else(|| "до нажатия".to_string(), |s| format!("{s} с"));
                    ui.horizontal_wrapped(|ui| muted(ui, &format!("… пауза {t}")));
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::End { .. } => {
                    muted(ui, "■ конец разговора");
                }
            }
            ui.add_space(GAP_M);
        }
        if let Some(n) = jump_to {
            self.scroll_to = Some(n);
        }
        if let Some(item) = open {
            self.open(item, false);
        }
        if rename {
            self.ask_rename(Kind::Dialog, id);
        }
        changed
    }

    fn quest_view(&mut self, ui: &mut Ui, id: &str) -> bool {
        let mut changed = false;
        let mut rename_quest = false;
        let Some(q) = self.story.quests.get_mut(id) else {
            return false;
        };
        changed |= inline_title(ui, &mut q.title, "Название задания");
        properties(ui, |ui| {
            prop(ui, "Имя в коде", |ui| {
                ui.label(RichText::new(&q.id).monospace().color(TEXT_DIM));
                rename_quest |= rename_button(ui);
            });
            prop(ui, "Описание", |ui| {
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut q.description)
                            .frame(Frame::NONE)
                            .desired_rows(1)
                            .desired_width(f32::INFINITY)
                            .hint_text("О чём задание — видно в журнале"),
                    )
                    .changed();
            });
            prop(ui, "Провал, если", |ui| {
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut q.fail_when)
                            .frame(Frame::NONE)
                            .font(FontId::monospace(FONT_MONO))
                            .desired_width(f32::INFINITY)
                            .hint_text("условие Luau, например kuznec.zloy"),
                    )
                    .on_hover_text("Стало верным, пока задание идёт, — задание провалено")
                    .changed();
            });
        });

        ui.add_space(GAP_M);
        h2(ui, "Награда");
        muted(ui, "Что меняется в мире, когда задание выполнено");
        let mut drop = None;
        for (i, c) in q.rewards.iter_mut().enumerate() {
            let (ch, del) = change_row(ui, c, ("reward", i), 180.0);
            changed |= ch;
            if del {
                drop = Some(i);
            }
        }
        if let Some(i) = drop {
            q.rewards.remove(i);
            changed = true;
        }
        if add_button(ui, "+ награда") {
            q.rewards.push(format::Change {
                var: String::new(),
                to: Some(Value::Bool(true)),
                add: None,
            });
            changed = true;
        }

        ui.add_space(GAP_M);
        h2(ui, "Стадии");
        let ids: Vec<String> = q.stages.iter().map(|s| s.id.clone()).collect();
        let n = q.stages.len();
        let mut action = None;
        let mut rename = None;
        for (i, s) in q.stages.iter_mut().enumerate() {
            ui.add_space(GAP_S);
            let r = ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}.", i + 1))
                        .size(FONT_H2)
                        .color(TEXT)
                        .strong(),
                );
                let mut sid = s.id.clone();
                if ui
                    .add(
                        TextEdit::singleline(&mut sid)
                            .id_salt(("stage-id", i))
                            .frame(Frame::NONE)
                            .font(FontId::monospace(FONT_H2 - 2.0))
                            .desired_width(180.0),
                    )
                    .on_hover_text("Имя стадии в коде: quest.stage(\"задание\") его вернёт")
                    .changed()
                {
                    rename = Some((s.id.clone(), sid.clone()));
                    s.id = sid;
                    changed = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_only(ui, "x", "Удалить стадию").clicked() {
                        action = Some(StageAction::Remove(i));
                    }
                    if ui
                        .add_enabled(i + 1 < n, egui::Button::new("↓").frame(false))
                        .on_hover_text("Ниже")
                        .clicked()
                    {
                        action = Some(StageAction::Swap(i, i + 1));
                    }
                    if ui
                        .add_enabled(i > 0, egui::Button::new("↑").frame(false))
                        .on_hover_text("Выше")
                        .clicked()
                    {
                        action = Some(StageAction::Swap(i - 1, i));
                    }
                });
            });
            if self.scroll_to.as_deref() == Some(s.id.as_str()) {
                r.response.scroll_to_me(Some(Align::Min));
                self.scroll_to = None;
            }
            changed |= ui
                .add(
                    TextEdit::multiline(&mut s.journal)
                        .id_salt(("stage-journal", i))
                        .frame(Frame::NONE)
                        .font(FontId::proportional(FONT_NOTE))
                        .desired_width(f32::INFINITY)
                        .desired_rows(1)
                        .hint_text("Запись в журнале игрока"),
                )
                .changed();
            let mut drop = None;
            for (gi, g) in s.goals.iter_mut().enumerate() {
                let (ch, del) = goal_row(ui, g);
                changed |= ch;
                if del {
                    drop = Some(gi);
                }
            }
            if let Some(gi) = drop {
                s.goals.remove(gi);
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.add_space(GAP_L);
                if add_button(ui, "+ цель") {
                    let gid = (1..)
                        .map(|k| format!("cel_{k}"))
                        .find(|g| !s.goals.iter().any(|x| x.id == *g))
                        .unwrap_or_default();
                    s.goals.push(format::Goal {
                        id: gid,
                        text: String::new(),
                        count: 1,
                        on: None,
                    });
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(GAP_L);
                muted(ui, "и если");
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut s.done_when)
                            .id_salt(("stage-when", i))
                            .font(FontId::monospace(FONT_MONO))
                            .desired_width(260.0)
                            .margin(PAD_FIELD)
                            .hint_text("условие Luau (можно пусто)"),
                    )
                    .on_hover_text(
                        "Стадия закончится, когда выполнены цели и это условие верно. \
                         Без целей и условия стадию заканчивает скрипт или событие \
                         quest.stage / quest.complete",
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.add_space(GAP_L);
                muted(ui, "↓ дальше");
                let shown = if s.next.is_empty() {
                    "■ задание выполнено".to_string()
                } else {
                    s.next.clone()
                };
                egui::ComboBox::from_id_salt(("stage-next", i))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(s.next.is_empty(), "■ задание выполнено")
                            .clicked()
                        {
                            s.next.clear();
                            changed = true;
                        }
                        for other in ids.iter().filter(|o| **o != ids[i]) {
                            if ui.selectable_label(s.next == *other, other).clicked() {
                                s.next = other.clone();
                                changed = true;
                            }
                        }
                    });
            });
        }
        if let Some((old, new)) = rename {
            for s in &mut q.stages {
                if s.next == old {
                    s.next = new.clone();
                }
            }
        }
        match action {
            Some(StageAction::Remove(i)) => {
                let gone = q.stages.remove(i).id;
                for s in &mut q.stages {
                    if s.next == gone {
                        s.next.clear();
                    }
                }
                changed = true;
            }
            Some(StageAction::Swap(a, b)) => {
                q.stages.swap(a, b);
                changed = true;
            }
            None => {}
        }
        if add_button(ui, "+ стадия") {
            let sid = (1..)
                .map(|k| format!("stadiya_{k}"))
                .find(|x| q.stage(x).is_none())
                .unwrap_or_default();
            // Новая стадия встаёт в конец цепочки: последняя теперь ведёт в неё.
            if let Some(last) = q.stages.iter_mut().find(|s| s.next.is_empty()) {
                last.next = sid.clone();
            }
            q.stages.push(new_stage(&sid));
            changed = true;
        }

        ui.add_space(GAP_L);
        h2(ui, "Как увидит игрок");
        journal_preview(ui, q);
        if rename_quest {
            self.ask_rename(Kind::Quest, id);
        }
        changed
    }

    // ---- Правая панель.

    fn rightbar(&mut self, ui: &mut Ui) {
        // На схеме диалога «Структура» не нужна: карточки видны сами, есть мини-карта.
        let schema = matches!(self.current(), Some(Item::Dialog(_))) && !self.script;
        if schema && self.side == Side::Outline {
            self.side = Side::Links;
        }
        ui.horizontal(|ui| {
            for (s, t) in [
                (Side::Links, "Ссылки"),
                (Side::Schema, "Схема"),
                (Side::Outline, "Структура"),
            ] {
                if s == Side::Outline && schema {
                    continue;
                }
                let on = self.side == s;
                let color = if on { TEXT } else { MUTED };
                if ui
                    .add(egui::Button::new(RichText::new(t).color(color).size(FONT_CHIP)).frame(on))
                    .clicked()
                {
                    self.side = s;
                }
            }
        });
        ui.separator();
        let Some(item) = self.current() else {
            return;
        };
        if self.side == Side::Schema {
            if self.schema_big {
                muted(ui, "Схема открыта посередине.");
                if ui.button("Свернуть").clicked() {
                    self.schema_big = false;
                }
            } else {
                Self::schema_hint(ui);
                self.schema_view(ui, false);
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("story-right")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.side {
                Side::Links => {
                    let links = backlinks(&self.story, &item);
                    caption(ui, "Ссылки сюда");
                    if links.is_empty() {
                        muted(ui, "Нигде не используется");
                    }
                    for (it, why) in links {
                        let r = ui.add(
                            egui::Button::new(
                                RichText::new(item_title(&self.story, &it)).color(TEXT),
                            )
                            .frame(false),
                        );
                        ui.label(RichText::new(why).color(MUTED).size(FONT_SMALL));
                        if r.clicked() {
                            self.open(it, false);
                        }
                    }
                    self.script_links(ui, &item);
                    let out = outlinks(&self.story, &item);
                    if !out.is_empty() {
                        ui.add_space(GAP_L);
                        caption(ui, "Ссылки отсюда");
                        for it in out {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(item_title(&self.story, &it)).color(TEXT_DIM),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.open(it, false);
                            }
                        }
                    }
                }
                Side::Schema => {}
                Side::Outline => {
                    caption(ui, "Структура");
                    let marks: Vec<(String, String)> = match &item {
                        Item::Dialog(id) => self.story.dialogs.get(id).map_or_else(Vec::new, |d| {
                            d.nodes
                                .iter()
                                .map(|n| (n.id().to_string(), node_kind(n).to_string()))
                                .collect()
                        }),
                        Item::Quest(id) => self.story.quests.get(id).map_or_else(Vec::new, |q| {
                            q.stages
                                .iter()
                                .map(|s| (s.id.clone(), s.journal.chars().take(40).collect()))
                                .collect()
                        }),
                        Item::Page(name) => self.story.pages.get(name).map_or_else(Vec::new, |t| {
                            reyvec_story::pages::headings(t)
                                .into_iter()
                                .map(|(level, title, _)| (title, "#".repeat(level)))
                                .collect()
                        }),
                        _ => Vec::new(),
                    };
                    if marks.is_empty() {
                        muted(ui, "У этой заметки нет частей");
                    }
                    for (id, kind) in marks {
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Button::new(RichText::new(&id).color(TEXT)).frame(false))
                                .clicked()
                            {
                                self.scroll_to = Some(id.clone());
                            }
                            ui.label(RichText::new(kind).color(MUTED).size(FONT_SMALL));
                        });
                    }
                }
            });
    }

    /// «В скриптах»: строки скриптов проекта, где стоит имя заметки (у «Мира» — имена
    /// переменных). Щелчок открывает скрипт на этой строке.
    fn script_links(&mut self, ui: &mut Ui, item: &Item) {
        let mut uses = Vec::new();
        match story_refs::name_of(item) {
            Some((kind, id)) => {
                for u in story_refs::script_uses(&self.scripts, kind, id) {
                    uses.push((String::new(), u));
                }
            }
            None if *item == Item::Vars => {
                for var in self.story.vars.keys() {
                    for u in story_refs::script_uses(&self.scripts, Kind::Var, var) {
                        uses.push((format!("{var}: "), u));
                    }
                }
            }
            None => {}
        }
        if uses.is_empty() {
            return;
        }
        ui.add_space(GAP_L);
        caption(ui, "В скриптах");
        for (what, u) in uses {
            let file = self
                .loaded_for
                .as_deref()
                .and_then(|p| u.path.strip_prefix(p).ok())
                .unwrap_or(&u.path)
                .display()
                .to_string();
            let r = ui.add(
                egui::Button::new(RichText::new(format!("{what}{file}:{}", u.line)).color(TEXT))
                    .frame(false),
            );
            ui.label(
                RichText::new(&u.text)
                    .monospace()
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
            if r.clicked() {
                self.out
                    .push(StoryOut::Go(Link::line(u.path.clone(), u.line)));
            }
        }
    }

    // ---- Быстрый переход.

    fn switcher(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.switcher.take() else {
            return;
        };
        let mut all: Vec<(Item, String)> = vec![(Item::Vars, "Мир".into())];
        for (f, _) in FOLDERS {
            all.extend(self.items(f));
        }
        let ql = q.to_lowercase();
        let found: Vec<(Item, String)> = all
            .into_iter()
            .filter(|(i, t)| {
                ql.is_empty()
                    || t.to_lowercase().contains(&ql)
                    || format!("{i:?}").to_lowercase().contains(&ql)
            })
            .take(12)
            .collect();
        let mut keep = true;
        let mut pick = None;
        let modal = egui::Modal::new(Id::unique("story-switcher")).show(ctx, |ui| {
            ui.set_width(480.0);
            let r = ui.add(
                TextEdit::singleline(&mut q)
                    .hint_text("Найти заметку…")
                    .desired_width(f32::INFINITY)
                    .margin(PAD_FIELD),
            );
            r.request_focus();
            ui.add_space(GAP_S);
            for (i, (item, title)) in found.iter().enumerate() {
                let folder = match item {
                    Item::Vars => "Мир",
                    Item::Character(_) => "Персонажи",
                    Item::Dialog(_) => "Диалоги",
                    Item::Quest(_) => "Задания",
                    Item::Lang(_) => "Переводы",
                    Item::Page(_) => "Заметки",
                    Item::Location(_) => "Места",
                };
                let r = ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::Button::new(RichText::new(title).color(if i == 0 {
                            TEXT
                        } else {
                            TEXT_DIM
                        }))
                        .frame(i == 0),
                    );
                    ui.label(RichText::new(folder).color(MUTED).size(FONT_SMALL));
                    r
                });
                if r.inner.clicked() {
                    pick = Some(item.clone());
                }
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                pick = found.first().map(|(i, _)| i.clone());
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                keep = false;
            }
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(item) = pick {
            let new_tab = std::mem::take(&mut self.switch_new_tab);
            self.open(item, new_tab);
            keep = false;
        }
        if keep {
            self.switcher = Some(q);
        } else {
            self.switch_new_tab = false;
        }
    }
}

// ---- Связи между заметками.

fn exists(s: &Story, item: &Item) -> bool {
    match item {
        Item::Vars => true,
        Item::Character(id) => s.characters.contains_key(id),
        Item::Dialog(id) => s.dialogs.contains_key(id),
        Item::Quest(id) => s.quests.contains_key(id),
        Item::Lang(c) => s.lang.contains_key(c),
        Item::Page(n) => s.pages.contains_key(n),
        Item::Location(id) => s.locations.contains_key(id),
    }
}

/// Файл заметки в `story/`.
fn file_of(s: &Story, item: &Item) -> String {
    let (key, dir, id) = match item {
        Item::Vars => return reyvec_story::ext::VARS_FILE.into(),
        Item::Lang(code) => return format!("lang/{code}.{}", reyvec_story::ext::LANG),
        Item::Page(name) => return s.page_file(name),
        Item::Character(id) => ("c", "characters", id),
        Item::Dialog(id) => ("d", "dialogs", id),
        Item::Quest(id) => ("q", "quests", id),
        Item::Location(id) => ("m", "places", id),
    };
    s.files
        .get(&format!("{key}:{id}"))
        .cloned()
        .unwrap_or_else(|| {
            let ext = reyvec_story::ext::of_dir(dir).unwrap_or(reyvec_story::ext::OLD);
            format!("{dir}/{id}.{ext}")
        })
}

/// Роли экранов проекта (`ui/**/*.rui`) и полки движка (`ui/*.rui`), МС.5: какие
/// `.role(…)` кто-то объявил. Экран с ошибкой пропускается — о нём скажет «Интерфейс».
fn screen_roles_in(root: &Path, shelf: Option<&Path>) -> std::collections::BTreeSet<String> {
    fn walk(dir: &Path, depth: usize, out: &mut std::collections::BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                let hidden = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'));
                if depth < 4 && !hidden {
                    walk(&path, depth + 1, out);
                }
            } else if path.extension().is_some_and(|x| x == "rui")
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(roles) = reyvec_ui::screen_roles(&text)
            {
                out.extend(roles.into_iter().map(|(_, role)| role));
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(&root.join("ui"), 0, &mut out);
    if let Some(shelf) = shelf {
        walk(&shelf.join("ui"), 0, &mut out);
    }
    out
}

/// Свой экран реплики (МС.5), которого не объявил ни один экран: реплика уйдёт в окно
/// разговора. Проверяются только свои роли (`phone`); стандартные есть на полке движка.
fn role_problems(s: &Story, roles: &std::collections::BTreeSet<String>) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut check = |settings: &reyvec_story::LineSettings, file: &str, place: &str| {
        let Some(screen) = settings.screen.as_deref().map(str::trim) else {
            return;
        };
        if screen.is_empty() || reyvec_story::bridge::screen_problem(screen).is_some() {
            return;
        }
        let own = matches!(
            reyvec_story::bridge::Role::parse(screen),
            reyvec_story::bridge::Role::Own(_)
        );
        if own && !roles.contains(screen) {
            out.push(Problem::warning(
                file,
                place,
                format!(
                    "свой экран «{screen}»: ни один экран не объявил .role({screen}) — реплика \
                     покажется в окне разговора"
                ),
            ));
        }
    };
    for c in s.characters.values() {
        check(&c.lines, &file_of(s, &Item::Character(c.id.clone())), "");
    }
    for d in s.dialogs.values() {
        let file = file_of(s, &Item::Dialog(d.id.clone()));
        check(&d.lines, &file, "");
        for n in &d.nodes {
            if let Node::Line { id, settings, .. } | Node::Generate { id, settings, .. } = n {
                check(settings, &file, id);
            }
        }
    }
    out
}

/// Настроения без картинки (Сю.17): реплика просит «zloy», а у персонажа есть картинки,
/// но не эта. У персонажа совсем без картинок портрет рисуется буквами — это не ошибка.
fn mood_problems(s: &Story, dir: &Path) -> Vec<Problem> {
    let mut known: std::collections::HashMap<String, Vec<reyvec_story::portraits::Mood>> =
        std::collections::HashMap::new();
    let mut out = Vec::new();
    let mut check = |who: &str, mood: Option<&String>, file: &str, place: &str| {
        let Some(mood) = mood else { return };
        let moods = known
            .entry(who.to_string())
            .or_insert_with(|| reyvec_story::portraits::moods(dir, who));
        if !moods.is_empty() && !moods.iter().any(|m| m.name.eq_ignore_ascii_case(mood)) {
            out.push(Problem::warning(
                file,
                place,
                format!("у «{who}» нет картинки настроения «{mood}» — покажется обычная"),
            ));
        }
    };
    for c in s.characters.values() {
        let file = file_of(s, &Item::Character(c.id.clone()));
        check(&c.id, c.lines.mood.as_ref(), &file, "");
    }
    for d in s.dialogs.values() {
        let file = file_of(s, &Item::Dialog(d.id.clone()));
        for n in &d.nodes {
            if let Node::Line {
                id, who, settings, ..
            } = n
            {
                check(who, settings.mood.as_ref(), &file, id);
            }
        }
    }
    out
}

fn item_of_file(s: &Story, file: &str) -> Option<Item> {
    if file == reyvec_story::ext::VARS_FILE || file == reyvec_story::ext::OLD_VARS_FILE {
        return Some(Item::Vars);
    }
    if let Some(code) = file.strip_prefix("lang/") {
        let code = code.rsplit_once('.').map_or(code, |(c, _)| c);
        return Some(Item::Lang(code.into()));
    }
    if let Some((key, _)) = s
        .files
        .iter()
        .find(|(k, f)| k.starts_with("p:") && *f == file)
    {
        return Some(Item::Page(key[2..].into()));
    }
    s.files.iter().find(|(_, f)| *f == file).and_then(|(k, _)| {
        let (kind, id) = k.split_once(':')?;
        Some(match kind {
            "c" => Item::Character(id.into()),
            "d" => Item::Dialog(id.into()),
            "m" => Item::Location(id.into()),
            _ => Item::Quest(id.into()),
        })
    })
}

fn item_title(s: &Story, item: &Item) -> String {
    match item {
        Item::Vars => "Мир".into(),
        Item::Character(id) => s
            .characters
            .get(id)
            .map_or_else(|| id.clone(), |c| c.name.clone()),
        Item::Dialog(id) => s
            .dialogs
            .get(id)
            .map_or_else(|| id.clone(), |d| title_or_id(&d.title, &d.id)),
        Item::Quest(id) => s
            .quests
            .get(id)
            .map_or_else(|| id.clone(), |q| title_or_id(&q.title, &q.id)),
        Item::Lang(code) => lang_name(code),
        Item::Page(name) => name.clone(),
        Item::Location(id) => s
            .locations
            .get(id)
            .map_or_else(|| id.clone(), |l| title_or_id(&l.name, &l.id)),
    }
}

/// Где упоминается заметка: (заметка, чем именно).
pub(crate) fn backlinks(s: &Story, item: &Item) -> Vec<(Item, String)> {
    let mut out = Vec::new();
    for d in s.dialogs.values() {
        let mut why = Vec::new();
        for n in &d.nodes {
            match (item, n) {
                (Item::Character(id), Node::Line { who, .. } | Node::Generate { who, .. })
                    if who == id =>
                {
                    why.push(format!("говорит в #{}", n.id()));
                }
                (Item::Quest(id), Node::Event { name, args, .. })
                    if name.starts_with("quest.")
                        && matches!(args.first(), Some(Value::Text(t)) if t == id) =>
                {
                    why.push(format!("{name} в #{}", n.id()));
                }
                (Item::Character(id), Node::Event { name, args, .. })
                    if reyvec_story::memory::texts_needed(name).is_some()
                        && args
                            .iter()
                            .take(2)
                            .any(|a| matches!(a, Value::Text(t) if t == id)) =>
                {
                    why.push(format!("{name} в #{}", n.id()));
                }
                (Item::Dialog(id), Node::Jump { dialog, .. }) if dialog == id && d.id != *id => {
                    why.push(format!("переход в #{}", n.id()));
                }
                (Item::Vars, _) => {
                    for var in s.vars.keys() {
                        let reads = node_conditions(n).iter().any(|t| t.contains(var.as_str()))
                            || matches!(n, Node::Line { text, .. } if text.contains(&format!("{{{var}}}")));
                        let writes = matches!(n, Node::Set { changes, .. } if changes.iter().any(|c| c.var == *var));
                        if writes {
                            why.push(format!("меняет {var} в #{}", n.id()));
                        } else if reads {
                            why.push(format!("читает {var} в #{}", n.id()));
                        }
                    }
                }
                (Item::Quest(id), _) => {
                    let needle = format!("quest.{id}");
                    if node_conditions(n).iter().any(|t| t.contains(&needle)) {
                        why.push(format!("условие в #{}", n.id()));
                    }
                }
                _ => {}
            }
        }
        if let Item::Character(id) = item
            && why.is_empty()
            && d.with.contains(id)
        {
            why.push("среди участников".into());
        }
        if !why.is_empty() {
            // «говорит в #a», «говорит в #b» → «говорит: #a, #b».
            let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
            for w in why {
                let (what, place) = w
                    .rsplit_once(" в #")
                    .map_or((w.clone(), String::new()), |(a, b)| {
                        (a.to_string(), format!("#{b}"))
                    });
                match grouped.iter_mut().find(|(k, _)| *k == what) {
                    Some((_, v)) => v.push(place),
                    None => grouped.push((what, vec![place])),
                }
            }
            let text = grouped
                .into_iter()
                .map(|(k, v)| {
                    let v: Vec<_> = v.into_iter().filter(|p| !p.is_empty()).collect();
                    if v.is_empty() {
                        k
                    } else {
                        format!("{k}: {}", v.join(", "))
                    }
                })
                .collect::<Vec<_>>()
                .join("; ");
            out.push((Item::Dialog(d.id.clone()), text));
        }
    }
    // Разговоры персонажей между собой (Сю.12).
    for c in s.characters.values() {
        let why: Vec<String> = c
            .chats
            .iter()
            .filter_map(|ch| match item {
                Item::Dialog(id) if ch.dialog == *id => Some("разговор".to_string()),
                Item::Character(id) if ch.with == *id => Some(format!("разговор «{}»", ch.dialog)),
                _ => None,
            })
            .collect();
        if !why.is_empty() {
            out.push((Item::Character(c.id.clone()), why.join(", ")));
        }
    }
    // Места в распорядке дня (Сю.16).
    if let Item::Location(id) = item {
        for c in s.characters.values() {
            let hours: Vec<String> = c
                .day
                .iter()
                .filter(|r| r.place == *id)
                .map(|r| character::clock(r.from))
                .collect();
            if !hours.is_empty() {
                out.push((
                    Item::Character(c.id.clone()),
                    format!("бывает здесь: с {}", hours.join(", с ")),
                ));
            }
        }
    }
    // Ссылки `[[…]]` из свободных заметок (Сю.14).
    if let Some(t) = page::target_of(item) {
        for (name, n) in s.pages_linking(&t) {
            let why = if n == 1 {
                "ссылка в тексте".to_string()
            } else {
                format!("ссылок в тексте: {n}")
            };
            out.push((Item::Page(name), why));
        }
    }
    out
}

/// На что ссылается заметка.
fn outlinks(s: &Story, item: &Item) -> Vec<Item> {
    let mut out = BTreeSet::new();
    if let Item::Page(name) = item {
        // По порядку в тексте, как написаны.
        return s
            .page_links(name)
            .into_iter()
            .map(page::item_of_target)
            .filter(|i| i != item)
            .collect();
    }
    if let Item::Character(id) = item
        && let Some(c) = s.characters.get(id)
    {
        for r in &c.day {
            out.insert(Item::Location(r.place.clone()));
        }
    }
    if let Item::Dialog(id) = item
        && let Some(d) = s.dialogs.get(id)
    {
        for w in &d.with {
            out.insert(Item::Character(w.clone()));
        }
        for n in &d.nodes {
            match n {
                Node::Line { who, .. } | Node::Generate { who, .. } => {
                    out.insert(Item::Character(who.clone()));
                }
                Node::Jump { dialog, .. } => {
                    out.insert(Item::Dialog(dialog.clone()));
                }
                Node::Event { name, args, .. } if name.starts_with("quest.") => {
                    if let Some(Value::Text(q)) = args.first() {
                        out.insert(Item::Quest(q.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    out.into_iter()
        .filter(|i| exists(s, i) && i != item)
        .collect()
}

fn node_conditions(n: &Node) -> Vec<&str> {
    match n {
        Node::Check { when, .. } => vec![when],
        Node::Line { choices, .. } => choices.iter().map(|c| c.when.as_str()).collect(),
        _ => Vec::new(),
    }
}

/// Ключи перевода диалога с основным текстом.
fn node_kind(n: &Node) -> &'static str {
    match n {
        Node::Line { .. } => "реплика",
        Node::Generate { .. } => "живая реплика",
        Node::Check { .. } => "развилка",
        Node::Set { .. } => "изменить мир",
        Node::Event { .. } => "событие",
        Node::Run { .. } => "выполнить",
        Node::Jump { .. } => "переход",
        Node::Random { .. } => "наугад",
        Node::Chance { .. } => "процент",
        Node::Wait { .. } => "пауза",
        Node::End { .. } => "конец",
    }
}

fn title_or_id(title: &str, id: &str) -> String {
    if title.trim().is_empty() {
        id.to_string()
    } else {
        title.to_string()
    }
}

pub(super) fn lang_name(code: &str) -> String {
    match code {
        "en" => "Английский".into(),
        "ru" => "Русский".into(),
        "de" => "Немецкий".into(),
        "fr" => "Французский".into(),
        "es" => "Испанский".into(),
        "it" => "Итальянский".into(),
        "pt" => "Португальский".into(),
        "pl" => "Польский".into(),
        "uk" => "Украинский".into(),
        "be" => "Белорусский".into(),
        "kk" => "Казахский".into(),
        "tr" => "Турецкий".into(),
        "zh" => "Китайский".into(),
        "ja" => "Японский".into(),
        "ko" => "Корейский".into(),
        other => format!("Язык {}", other.to_uppercase()),
    }
}

fn change_text(c: &Change) -> String {
    match (&c.to, c.add) {
        (Some(v), _) => format!("{} = {}", c.var, value_text(v)),
        (None, Some(a)) if a < 0.0 => format!("{} − {}", c.var, -a),
        (None, Some(a)) => format!("{} + {a}", c.var),
        _ => c.var.clone(),
    }
}

pub(super) fn value_text(v: &Value) -> String {
    match v {
        Value::Text(t) => format!("\"{t}\""),
        other => other.show(),
    }
}

pub(super) fn args_text(args: &[Value]) -> String {
    args.iter().map(value_text).collect::<Vec<_>>().join(", ")
}

pub(super) fn parse_hex(s: &str) -> Option<Color32> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

const KINDS: [&str; 4] = ["да/нет", "целое", "дробное", "текст"];

fn kind_index(v: &Value) -> usize {
    match v {
        Value::Bool(_) => 0,
        Value::Int(_) => 1,
        Value::Float(_) => 2,
        Value::Text(_) => 3,
    }
}

fn convert(v: &Value, kind: usize) -> Value {
    let n = v.number().unwrap_or(0.0);
    match kind {
        0 => Value::Bool(matches!(v, Value::Bool(true)) || n != 0.0),
        1 => Value::Int(n.round() as i64),
        2 => Value::Float(n),
        _ => Value::Text(match v {
            Value::Text(t) => t.clone(),
            _ => String::new(),
        }),
    }
}

// ---- Кусочки вида.

pub(super) fn value_edit(ui: &mut Ui, v: &mut Value, salt: &str) -> bool {
    match v {
        Value::Bool(b) => ui.checkbox(b, if *b { "да" } else { "нет" }).changed(),
        Value::Int(i) => ui.add(egui::DragValue::new(i).speed(0.2)).changed(),
        Value::Float(f) => ui.add(egui::DragValue::new(f).speed(0.05)).changed(),
        Value::Text(t) => ui
            .add(
                TextEdit::singleline(t)
                    .id_salt(("var-text", salt))
                    .desired_width(220.0)
                    .margin(PAD_FIELD),
            )
            .changed(),
    }
}

/// Крупный заголовок прямо в тексте (как «inline title» Obsidian).
fn inline_title(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    ui.add(
        TextEdit::singleline(text)
            .frame(Frame::NONE)
            .font(FontId::proportional(FONT_INLINE_TITLE))
            .text_color(Color32::WHITE)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    )
    .changed()
}

fn inline_title_static(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(FONT_INLINE_TITLE)
            .color(Color32::WHITE),
    );
}

fn h2(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text).size(FONT_H2).color(TEXT).strong())
}

pub(super) fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(FONT_SMALL).color(MUTED).strong());
}

pub(super) fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(FONT_BODY));
}

fn code(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .monospace()
            .size(FONT_MONO)
            .color(TEXT_DIM)
            .background_color(RAISED),
    );
}

/// Ссылка на карточку внутри заметки.
fn link(ui: &mut Ui, label: &str, target: &str, jump: &mut Option<String>) {
    if ui
        .link(RichText::new(label).color(SELECT).size(FONT_BODY))
        .clicked()
    {
        *jump = Some(target.to_string());
    }
}

fn arrow(ui: &mut Ui, what: &str, target: &str, jump: &mut Option<String>) {
    ui.horizontal(|ui| {
        muted(ui, &format!("↓ {what}"));
        link(ui, &format!("#{target}"), target, jump);
    });
}

/// Блок-выноска (как callout в Obsidian).
fn callout(ui: &mut Ui, text: &str) {
    Frame::NONE
        .fill(SELECT_BG.gamma_multiply(0.6))
        .stroke(Stroke::new(LINE, SELECT.gamma_multiply(0.5)))
        .corner_radius(RADIUS_M)
        .inner_margin(PAD_CARD)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(TEXT_DIM).size(FONT_BODY));
        });
}

/// Условие разговора одной строкой.
fn cond_line(ui: &mut Ui, when: &mut String, i: usize) -> bool {
    ui.push_id(("chat-when", i), |ui| {
        ui.add(
            TextEdit::singleline(when)
                .hint_text("если (пусто — всегда): quest.mech.state == \"active\"")
                .font(FontId::monospace(FONT_MONO))
                .desired_width(f32::INFINITY)
                .margin(PAD_FIELD),
        )
        .changed()
    })
    .inner
}

/// Маленькая кнопка «переименовать» рядом с именем в коде (карандаш рисуем сами: в шрифте
/// интерфейса нет знака ✎).
fn rename_button(ui: &mut Ui) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let color = if r.hovered() { TEXT } else { MUTED };
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    paint_glyph(ui.painter(), rect.center(), Glyph::Pencil, color);
    r.on_hover_text("Переименовать везде: в сюжете и в скриптах проекта")
        .clicked()
}

fn properties(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    caption(ui, "Свойства");
    Frame::NONE
        .inner_margin(Margin::symmetric(0, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP_XS;
            add(ui);
        });
    ui.add_space(GAP_XS);
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.cursor().min.y,
        Stroke::new(LINE, BORDER),
    );
}

fn prop(ui: &mut Ui, key: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(ROW_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(vec2(150.0, ROW_HEIGHT), Sense::hover());
        ui.painter().text(
            Pos2::new(rect.min.x, rect.center().y),
            egui::Align2::LEFT_CENTER,
            key,
            FontId::proportional(FONT_BODY),
            MUTED,
        );
        value(ui);
    });
}

/// Настройки реплик: вид, настроение, голос, камера, пауза. Пусто — «как у …».
fn line_settings(ui: &mut Ui, s: &mut LineSettings, salt: &str) -> bool {
    let mut changed = false;
    prop(ui, "Вид реплики", |ui| {
        let name = |v: Option<View>| match v {
            None => "—",
            Some(View::Window) => "окно внизу",
            Some(View::Bubble) => "над головой",
            Some(View::Voiceover) => "за кадром",
        };
        egui::ComboBox::from_id_salt(("view", salt))
            .selected_text(name(s.view))
            .show_ui(ui, |ui| {
                for v in [
                    None,
                    Some(View::Window),
                    Some(View::Bubble),
                    Some(View::Voiceover),
                ] {
                    changed |= ui.selectable_value(&mut s.view, v, name(v)).changed();
                }
            });
    });
    for (key, field, hint) in [
        ("Настроение", &mut s.mood, "—"),
        ("Голос", &mut s.voice, "—"),
        // Мост «диалог → интерфейс» (МС.5): роль своего экрана игры, например phone.
        ("Свой экран", &mut s.screen, "— (по виду реплики)"),
    ] {
        prop(ui, key, |ui| {
            let mut t = field.clone().unwrap_or_default();
            if ui
                .add(
                    TextEdit::singleline(&mut t)
                        .id_salt((key, salt))
                        .frame(Frame::NONE)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                *field = (!t.trim().is_empty()).then_some(t);
                changed = true;
            }
        });
    }
    prop(ui, "Камера к говорящему", |ui| {
        let name = |v: Option<bool>| match v {
            None => "—",
            Some(true) => "да",
            Some(false) => "нет",
        };
        egui::ComboBox::from_id_salt(("camera", salt))
            .selected_text(name(s.camera))
            .show_ui(ui, |ui| {
                for v in [None, Some(true), Some(false)] {
                    changed |= ui.selectable_value(&mut s.camera, v, name(v)).changed();
                }
            });
    });
    prop(ui, "Пауза после, с", |ui| {
        let mut on = s.pause.is_some();
        if ui.checkbox(&mut on, "").changed() {
            s.pause = on.then_some(0.5);
            changed = true;
        }
        if let Some(p) = s.pause.as_mut() {
            changed |= ui
                .add(egui::DragValue::new(p).speed(0.05).range(0.0..=30.0))
                .changed();
        }
    });
    changed
}

fn choice_row(
    ui: &mut Ui,
    c: &mut Choice,
    i: usize,
    node: &str,
    jump: &mut Option<String>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_space(GAP_XL);
        ui.label(
            RichText::new(format!("{}.", i + 1))
                .color(ACCENT)
                .size(FONT_NOTE),
        );
        let w = (ui.available_width() - 140.0).max(120.0);
        changed |= ui
            .add(
                TextEdit::singleline(&mut c.text)
                    .id_salt(("choice", node, i))
                    .frame(Frame::NONE)
                    .font(FontId::proportional(FONT_NOTE))
                    .desired_width(w),
            )
            .changed();
        link(ui, &format!("→ #{}", c.next), &c.next, jump);
    });
    if !c.when.trim().is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(GAP_XL + 18.0);
            muted(ui, "если");
            code(ui, &c.when);
        });
    }
    changed
}

fn goal_row(ui: &mut Ui, g: &mut Goal) -> (bool, bool) {
    let mut changed = false;
    let mut drop = false;
    ui.horizontal(|ui| {
        ui.add_space(GAP_L);
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        ui.painter().rect_stroke(
            Rect::from_center_size(r.center(), vec2(12.0, 12.0)),
            3,
            Stroke::new(1.3, TEXT_DIM),
            egui::StrokeKind::Middle,
        );
        changed |= ui
            .add(
                TextEdit::singleline(&mut g.text)
                    .id_salt(("goal", &g.id))
                    .frame(Frame::NONE)
                    .font(FontId::proportional(FONT_NOTE))
                    .hint_text("что сделать")
                    .desired_width(200.0),
            )
            .changed();
        muted(ui, "нужно");
        changed |= ui
            .add(egui::DragValue::new(&mut g.count).range(1..=9999))
            .changed();
        changed |= ui
            .add(
                TextEdit::singleline(&mut g.id)
                    .id_salt(("goal-id", &g.text))
                    .font(FontId::monospace(FONT_SMALL))
                    .desired_width(70.0),
            )
            .on_hover_text("Имя цели в коде: quest.add(\"задание\", \"цель\", 1)")
            .changed();
        if icon_only(ui, "x", "Убрать цель").clicked() {
            drop = true;
        }
    });
    (changed, drop)
}

/// Что делать со стадией после рисования списка.
enum StageAction {
    Remove(usize),
    Swap(usize, usize),
}

fn new_stage(id: &str) -> Stage {
    Stage {
        id: id.into(),
        journal: "Что нужно сделать.".into(),
        goals: Vec::new(),
        next: String::new(),
        done_when: String::new(),
    }
}

/// Кнопка-ссылка «+ …» зелёным.
fn add_button(ui: &mut Ui, text: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).color(GOOD)).frame(false))
        .clicked()
}

/// Журнал так, как его увидит игрок: задание по стадиям, цели с «0 из N», награда.
fn journal_preview(ui: &mut Ui, q: &Quest) {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, BORDER))
        .corner_radius(RADIUS_M)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&q.title).size(FONT_H2).color(TEXT).strong());
            if !q.description.is_empty() {
                ui.label(RichText::new(&q.description).color(TEXT_DIM));
            }
            ui.add_space(GAP_S);
            for (i, s) in q.stages.iter().enumerate() {
                let first = i == 0;
                let color = if first { TEXT } else { MUTED };
                ui.horizontal(|ui| {
                    mark(ui, if first { "play" } else { "dot" }, color);
                    ui.label(RichText::new(&s.journal).color(color));
                });
                for g in &s.goals {
                    ui.horizontal(|ui| {
                        ui.add_space(22.0);
                        mark(ui, "square", color);
                        ui.label(
                            RichText::new(format!("{} — 0 из {}", g.text, g.count))
                                .color(color)
                                .size(FONT_SMALL + 1.0),
                        );
                    });
                }
            }
            if !q.rewards.is_empty() {
                ui.add_space(GAP_S);
                let list: Vec<String> = q.rewards.iter().map(change_text).collect();
                ui.label(
                    RichText::new(format!("Награда: {}", list.join(", ")))
                        .color(GOOD)
                        .size(FONT_SMALL + 1.0),
                );
            }
            ui.label(
                RichText::new("Сначала видна только первая стадия; следующие открываются по ходу.")
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        });
}

fn folder_row(ui: &mut Ui, name: &str, count: usize, open: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    paint_glyph(
        ui.painter(),
        Pos2::new(rect.min.x + 10.0, rect.center().y),
        Glyph::Chevron(open),
        MUTED,
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 22.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        FontId::proportional(FONT_BODY),
        TEXT_DIM,
    );
    ui.painter().text(
        Pos2::new(rect.max.x - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(FONT_SMALL),
        MUTED,
    );
    r
}

/// Место под деревом для имени проекта.
const FOOTER: f32 = 28.0;

/// Сколько найденных строк показывать под заметкой в дереве.
const SNIPPETS: usize = 3;

/// Найденная строка под заметкой в дереве: кусок текста вокруг совпадения, совпадение
/// подсвечено.
fn snippet_row(ui: &mut Ui, text: &str, query: &str) -> egui::Response {
    use egui::text::{LayoutJob, TextFormat};
    let lower = text.to_lowercase();
    // Позиции в символах: у кириллицы нижний регистр той же длины, что и исходный.
    let chars: Vec<char> = text.chars().collect();
    let at = lower
        .find(query)
        .map_or(0, |b| lower[..b].chars().count())
        .min(chars.len());
    let len = query.chars().count().min(chars.len() - at);
    let from = at.saturating_sub(18);
    let to = (at + len + 40).min(chars.len());
    let piece = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    let font = FontId::proportional(FONT_SMALL);
    let plain = TextFormat::simple(font.clone(), TEXT_DIM);
    let mut job = LayoutJob::default();
    let head = if from > 0 { "…" } else { "" };
    job.append(&format!("{head}{}", piece(from, at)), 0.0, plain.clone());
    job.append(
        &piece(at, at + len),
        0.0,
        TextFormat {
            color: Color32::WHITE,
            background: SELECT_BG,
            ..TextFormat::simple(font, TEXT)
        },
    );
    let tail = if to < chars.len() { "…" } else { "" };
    job.append(&format!("{}{tail}", piece(at + len, to)), 0.0, plain);
    job.wrap.max_width = ui.available_width() - INDENT * 2.0 - 12.0;
    job.wrap.max_rows = 2;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let size = vec2(ui.available_width(), galley.size().y + 6.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().vline(
        rect.min.x + 10.0,
        rect.y_range(),
        Stroke::new(LINE, BORDER_STRONG),
    );
    ui.painter().galley(
        Pos2::new(rect.min.x + INDENT * 2.0 + 4.0, rect.min.y + 3.0),
        galley,
        TEXT_DIM,
    );
    r
}

fn tree_row(ui: &mut Ui, title: &str, indent: f32, on: bool, dirty: bool) -> egui::Response {
    // Тянуть можно: заметку перекладывают мышью в папку (Сю.18).
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW_HEIGHT),
        Sense::click_and_drag(),
    );
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    if indent > 0.0 {
        ui.painter().vline(
            rect.min.x + 10.0,
            rect.y_range(),
            Stroke::new(LINE, BORDER_STRONG),
        );
    }
    ui.painter()
        // Справа место под звёздочку избранного и точку несохранённого.
        .with_clip_rect(Rect::from_min_max(
            rect.min + vec2(4.0, 0.0),
            rect.max - vec2(36.0, 0.0),
        ))
        .text(
            Pos2::new(rect.min.x + 8.0 + indent + 6.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::proportional(FONT_BODY),
            if on { Color32::WHITE } else { TEXT },
        );
    if dirty {
        ui.painter()
            .circle_filled(Pos2::new(rect.max.x - 10.0, rect.center().y), 3.0, TEXT_DIM);
    }
    r
}

fn glyph_button(ui: &mut Ui, g: Glyph, hint: &str, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if on || r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    r.on_hover_text(hint)
}

fn glyph_enabled(ui: &mut Ui, g: Glyph, hint: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), sense);
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if enabled {
        TEXT_DIM
    } else {
        MUTED.gamma_multiply(0.5)
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    r.on_hover_text(hint)
}

/// Имя значка Lucide для значка «Сюжета».
fn glyph_name(g: Glyph) -> &'static str {
    match g {
        Glyph::Map => "waypoints",
        Glyph::Board => "kanban",
        Glyph::Pin => "map-pin",
        Glyph::Web => "network",
        Glyph::Mic => "mic",
        Glyph::Person => "user",
        Glyph::Bubble => "message-square",
        Glyph::Flag => "flag",
        Glyph::Globe => "globe",
        Glyph::Lang => "languages",
        Glyph::Search => "search",
        Glyph::Switch => "arrow-left-right",
        Glyph::Plus => "plus",
        Glyph::Back => "arrow-left",
        Glyph::Forward => "arrow-right",
        Glyph::Close => "x",
        Glyph::Pencil => "pencil",
        Glyph::Chevron(true) => "chevron-down",
        Glyph::Chevron(false) => "chevron-right",
    }
}

/// Значок Lucide в строке текста (метка списка, приставка к подписи).
pub(crate) fn mark(ui: &mut Ui, icon: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    super::icons::paint_sized(ui.painter(), rect.center(), 14.0, icon, color);
}

/// Кнопка-значок Lucide без рамки, с подсказкой.
pub(crate) fn icon_only(ui: &mut Ui, icon: &str, hint: &str) -> egui::Response {
    super::icons::button(ui, icon, 22.0, hint, "", true)
}

/// Кнопка «значок Lucide + подпись» (вместо «▶ Тест» символами).
pub(crate) fn icon_text(
    ui: &mut Ui,
    icon: &str,
    text: &str,
    color: Color32,
    enabled: bool,
) -> egui::Response {
    let font = FontId::proportional(FONT_BODY);
    let color = if enabled {
        color
    } else {
        MUTED.gamma_multiply(0.6)
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = vec2(8.0 + 16.0 + 6.0 + galley.size().x + 10.0, 26.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    let fill = if enabled && r.hovered() { HOVER } else { CARD };
    ui.painter().rect_filled(rect, RADIUS_S, fill);
    ui.painter().rect_stroke(
        rect,
        RADIUS_S,
        Stroke::new(LINE, BORDER),
        egui::StrokeKind::Inside,
    );
    super::icons::paint_sized(
        ui.painter(),
        Pos2::new(rect.min.x + 16.0, rect.center().y),
        14.0,
        icon,
        color,
    );
    ui.painter().galley(
        Pos2::new(rect.min.x + 30.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    r
}

/// Значок «Сюжета»: Lucide из `reyvec-icons` (не рисунок кодом).
fn paint_glyph(p: &egui::Painter, c: Pos2, g: Glyph, color: Color32) {
    let size = match g {
        Glyph::Chevron(_) | Glyph::Close => 14.0,
        _ => super::icons::SIZE,
    };
    super::icons::paint_sized(p, c, size, glyph_name(g), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Умная проверка (Сю.15) на примере движка вместе с его скриптами и сценами: цели
    /// «Двое за дверью» засчитывает сцена, руду — скрипт. Найденную ею дыру примера
    /// (стадию «zhdat» задания «Меч для героя» никто не завершал) закрыл ответ «Меч готов?»
    /// в приветствии кузнеца — теперь пример чистый.
    #[test]
    fn smart_check_of_engine_example() {
        let mut ui = StoryUi::default();
        ui.sync(Some(&example_dir()));
        let smart: Vec<_> = ui
            .problems
            .iter()
            .filter(|p| p.warning)
            .map(|p| (p.file.as_str(), p.place.as_str()))
            .collect();
        assert!(smart.is_empty(), "{:#?}", ui.problems);
    }

    /// МС.5: свой экран реплики, которого не объявил ни один экран `.rui`, —
    /// предупреждение; объявили `.role(phone)` в `ui/` проекта — тихо.
    #[test]
    fn own_screen_needs_a_screen_with_that_role() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-roles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("ui/telefon")).unwrap();
        let (mut s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let d = s.dialogs.get_mut("kuznec.privet").unwrap();
        d.lines.screen = Some("phone".into());
        let warned = |s: &Story, tmp: &Path| {
            role_problems(s, &screen_roles_in(tmp, None))
                .iter()
                .any(|p| p.warning && p.text.contains(".role(phone)"))
        };
        assert!(warned(&s, &tmp));
        std::fs::write(
            tmp.join("ui/telefon/ekran.rui"),
            "screen Phone { Text(story.say.text) }.role(phone)\n",
        )
        .unwrap();
        assert!(!warned(&s, &tmp));
        // Стандартные роли не проверяются: их даёт полка движка.
        s.dialogs.get_mut("kuznec.privet").unwrap().lines.screen = Some("bubble".into());
        assert!(role_problems(&s, &Default::default()).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn backlinks_of_example() {
        let (s, problems) = Story::from_texts(reyvec_story::EXAMPLE);
        assert!(problems.is_empty());
        let smith = backlinks(&s, &Item::Character("kuznec".into()));
        assert_eq!(smith.len(), 4, "{smith:?}");
        assert!(
            smith.contains(&(Item::Page("Кузня".into()), "ссылка в тексте".into())),
            "свободная заметка ссылается на кузнеца: {smith:?}"
        );
        let boy = backlinks(&s, &Item::Character("uchenik".into()));
        assert!(
            boy.contains(&(
                Item::Character("kuznec".into()),
                "разговор «kuznec.uchenik»".into()
            )),
            "{boy:?}"
        );
        let vars = backlinks(&s, &Item::Vars);
        assert!(
            vars[0].1.contains("меняет kuznec.znakom: #znakomstvo"),
            "{vars:?}"
        );
        assert!(
            vars[0].1.contains("читает kuznec.znakom: #nachalo"),
            "{vars:?}"
        );
        let quest = backlinks(&s, &Item::Quest("mech".into()));
        let ids: Vec<_> = quest.iter().map(|(i, _)| i.clone()).collect();
        assert!(ids.contains(&Item::Dialog("kuznec.privet".into())));
        assert!(ids.contains(&Item::Dialog("kuznec.ruda".into())));
        let ruda = backlinks(&s, &Item::Dialog("kuznec.ruda".into()));
        assert_eq!(
            ruda.len(),
            2,
            "переход и ссылка из заметки «Кузня»: {ruda:?}"
        );
        assert!(ruda[0].1.contains("переход"), "{ruda:?}");
        assert_eq!(ruda[1].0, Item::Page("Кузня".into()));
        let page = outlinks(&s, &Item::Page("Кузня".into()));
        assert_eq!(
            page[..2],
            [
                Item::Character("kuznec".into()),
                Item::Character("uchenik".into())
            ],
            "ссылки отсюда — по порядку в тексте"
        );
        assert_eq!(
            smith[0].1,
            "говорит: #spasibo, #chuzhak, #po_imeni, #vopros, #pro_mech, #gotov, #proshchai"
        );
        let out = outlinks(&s, &Item::Dialog("kuznec.privet".into()));
        assert!(out.contains(&Item::Quest("mech".into())));
        assert!(out.contains(&Item::Dialog("kuznec.ruda".into())));
    }

    #[test]
    fn translation_keys_match_player() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let keys = reyvec_story::translate::dialog_entries(&s.dialogs["kuznec.privet"]);
        let names: Vec<&str> = keys.iter().map(|e| e.key.as_str()).collect();
        let at = names
            .iter()
            .position(|k| *k == "kuznec.privet.vopros")
            .unwrap();
        assert_eq!(names[at + 1], "kuznec.privet.vopros.1");
    }

    #[test]
    fn new_language_table_out_and_back() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-lang-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        ui.add_lang("de");
        assert_eq!(ui.current(), Some(Item::Lang("de".into())));
        assert!(tmp.join("story/lang/de.rlang").exists());
        // Немецкий переводят с английского: в таблице исходный текст английский.
        ui.lang.src = "en".into();
        ui.export_table("de", false);
        let table = tmp.join("story/perevod/de.csv");
        let text = std::fs::read_to_string(&table).unwrap();
        assert!(text.contains("What do you need?"), "{text}");
        // Переводчик заполнил одну строку — загрузили, сохранили, перечитали.
        let filled = text.replace(
            "kuznec.privet.vopros;Кузнец Борис;What do you need?;",
            "kuznec.privet.vopros;Кузнец Борис;What do you need?;Was brauchst du?",
        );
        assert_ne!(filled, text);
        std::fs::write(&table, filled).unwrap();
        ui.import_table("de");
        let (_, report) = ui.lang.report.clone().unwrap();
        assert_eq!(report.unwrap().updated, 1);
        ui.save_dirty();
        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        assert!(
            !again.problems.iter().any(|p| !p.warning),
            "{:?}",
            again.problems
        );
        assert_eq!(
            again.story.lang["de"]["kuznec.privet.vopros"],
            "Was brauchst du?"
        );
        // Заметка перевода рисуется.
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
            again.draw(u);
        });
        out.textures_delta.clear();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn edit_and_autosave_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let src = example_dir().join("story");
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        assert!(src.exists());
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        assert!(!ui.problems.iter().any(|p| !p.warning), "{:?}", ui.problems);
        assert_eq!(ui.current(), Some(Item::Dialog("kuznec.privet".into())));
        ui.story.characters.get_mut("kuznec").unwrap().about = "Новый характер".into();
        ui.story
            .vars
            .insert("derevnya.sgorela".into(), Value::Bool(false));
        ui.edited(&Item::Character("kuznec".into()), 0.0);
        ui.edited(&Item::Vars, 0.0);
        ui.create(Folder::Quests);
        assert_eq!(ui.current(), Some(Item::Quest("novoe_zadanie".into())));
        ui.save_dirty();
        // Перечитали с диска — правки на месте, проблем нет.
        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        assert!(
            !again.problems.iter().any(|p| !p.warning),
            "{:?}",
            again.problems
        );
        assert_eq!(again.story.characters["kuznec"].about, "Новый характер");
        assert_eq!(again.story.vars["derevnya.sgorela"], Value::Bool(false));
        assert!(again.story.quests.contains_key("novoe_zadanie"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// К.1б: заметку поправили в блокноте — без своих правок перечитано, со своими
    /// запись ждёт выбора на плашке.
    #[test]
    fn note_changed_elsewhere_is_reloaded_or_held_back() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        let item = Item::Character("kuznec".into());
        let path = tmp.join("story").join(file_of(&ui.story, &item));
        let mut c = ui.story.characters["kuznec"].clone();
        c.about = "Поправлено в блокноте".into();
        std::fs::write(&path, format::write(&c)).unwrap();
        ui.watch = crate::editor::disk::FolderWatch::default();
        ui.poll_disk();
        assert_eq!(ui.story.characters["kuznec"].about, "Поправлено в блокноте");
        assert!(!ui.conflict);
        ui.story.characters.get_mut("kuznec").unwrap().about = "Моя правка".into();
        ui.edited(&item, 0.0);
        c.about = "Снова в блокноте".into();
        std::fs::write(&path, format::write(&c)).unwrap();
        ui.watch = crate::editor::disk::FolderWatch::default();
        ui.poll_disk();
        assert!(ui.conflict, "видна плашка");
        ui.save_dirty();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("Снова в блокноте"),
            "чужая правка не затёрта"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Сю.8: переименовали диалог — поправились переход в другом диалоге, перевод, файл и
    /// скрипт кузнеца; перечитанный сюжет без ошибок.
    #[test]
    fn search_snippets_and_bottom_panel_are_drawn() {
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        ui.dir = Some(example_dir().join("story"));
        ui.open(Item::Dialog("kuznec.privet".into()), false);
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        // Буквы, у которых нижний регистр другой длины, не ломают кусок вокруг совпадения.
        for q in ["руд", "İ", "i̇", "ore", "я"] {
            ui.filter = q.into();
            frame(&mut ui);
        }
        assert!(!ui.bottom_open, "панель по умолчанию свёрнута");
        ui.test_dialog("kuznec.privet");
        frame(&mut ui);
        assert!(ui.bottom_open && ui.bottom == Bottom::Test);
        assert!(ui.player.active(), "диалог идёт в «Тесте»");
        ui.bottom = Bottom::Problems;
        frame(&mut ui);
        // На схеме диалога вкладки «Структура» нет.
        ui.side = Side::Outline;
        frame(&mut ui);
        assert_eq!(ui.side, Side::Links);
    }

    #[test]
    fn dialog_as_text_is_drawn_and_kept_in_step() {
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        ui.open(Item::Dialog("kuznec.privet".into()), false);
        ui.script = true;
        ui.text_view = true;
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        frame(&mut ui);
        let text = |ui: &StoryUi| ui.typed.as_ref().unwrap().text.clone();
        assert!(text(&ui).contains("== vopros\nkuznec: Что тебе нужно?"));
        // Поменяли на схеме — текст следом.
        if let Some(Node::Line { text, .. }) = ui
            .story
            .dialogs
            .get_mut("kuznec.privet")
            .unwrap()
            .nodes
            .iter_mut()
            .find(|n| n.id() == "vopros")
        {
            *text = "Ну?".into();
        }
        frame(&mut ui);
        assert!(text(&ui).contains("kuznec: Ну?"), "{}", text(&ui));
    }

    #[test]
    fn model_suggestions_replace_the_line_and_add_answers() {
        use reyvec_story::writer::{Canned, Reply};
        let mut ui = StoryUi::default();
        ui.story = Story::from_texts(reyvec_story::EXAMPLE).0;
        ui.suggest("kuznec.privet", "chuzhak", Suggest::Line);
        assert!(
            matches!(&ui.suggested, Some(Suggested { got: Err(e), .. }) if e.contains("не подключена"))
        );
        assert!(!ui.take_suggestion(0));
        ui.story.writer = Some(Box::new(Canned {
            reply: Ok(Reply {
                text: "Ну?".into(),
                events: Vec::new(),
            }),
            asked: Default::default(),
        }));
        ui.suggest("kuznec.privet", "chuzhak", Suggest::Answers);
        assert!(ui.take_suggestion(0));
        let node = |ui: &StoryUi| {
            ui.story.dialogs["kuznec.privet"]
                .node("chuzhak")
                .unwrap()
                .clone()
        };
        let Node::Line { choices, next, .. } = node(&ui) else {
            panic!()
        };
        assert_eq!(choices.len(), 1);
        assert_eq!(
            (choices[0].text.as_str(), choices[0].next.as_str()),
            ("Ну?", "vopros")
        );
        assert!(next.is_empty(), "стрелку «дальше» забрал ответ");
        ui.suggest("kuznec.privet", "chuzhak", Suggest::Line);
        assert!(ui.take_suggestion(0));
        let Node::Line { text, .. } = node(&ui) else {
            panic!()
        };
        assert_eq!(text, "Ну?");
    }

    /// Меню дерева: создать, в избранное, переименовать (избранное идёт следом), удалить
    /// (файл — в корзину проекта, вкладка и избранное убираются).
    #[test]
    fn create_favorite_rename_delete() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        ui.create(Folder::Dialogs);
        let item = Item::Dialog("novyi_dialog".into());
        assert_eq!(ui.current(), Some(item.clone()));
        assert!(tmp.join("story/dialogs/novyi_dialog.rdlg").exists());
        ui.toggle_favorite(&item);
        assert!(tmp.join("story/izbrannoe.txt").exists());
        ui.rename(Kind::Dialog, "novyi_dialog", "lishnii");
        let item = Item::Dialog("lishnii".into());
        assert_eq!(ui.favorites, vec![item.clone()]);
        ui.reload();
        assert_eq!(
            ui.favorites,
            vec![item.clone()],
            "избранное читается с диска"
        );
        ui.delete(&item);
        assert!(!ui.story.dialogs.contains_key("lishnii"));
        assert!(!tmp.join("story/dialogs/lishnii.rdlg").exists());
        assert!(ui.tabs.iter().all(|t| *t != item));
        assert!(ui.favorites.is_empty());
        assert!(!tmp.join("story/izbrannoe.txt").exists());
        let bin = crate::editor::project_files::trash_list(&tmp);
        assert_eq!(bin.len(), 1, "файл в корзине проекта");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rename_fixes_story_files_and_scripts() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let script = tmp.join("scenes/scripts/kuznec.luau");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(
            &script,
            include_str!("../../../../scenes/scripts/kuznec.luau"),
        )
        .unwrap();
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        ui.open(Item::Dialog("kuznec.ruda".into()), true);
        ui.rename(Kind::Dialog, "kuznec.ruda", "kuznec.ruda_prinesena");
        assert_eq!(
            ui.current(),
            Some(Item::Dialog("kuznec.ruda_prinesena".into()))
        );
        assert!(!tmp.join("story/dialogs/kuznec.ruda.rdlg").exists());
        assert!(
            tmp.join("story/dialogs/kuznec.ruda_prinesena.rdlg")
                .exists()
        );
        let code = std::fs::read_to_string(&script).unwrap();
        assert!(
            code.contains("story.talk(\"kuznec.ruda_prinesena\")"),
            "{code}"
        );
        ui.rename(Kind::Var, "hero.ruda", "hero.kuski_rudy");
        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        assert!(
            !again.problems.iter().any(|p| !p.warning),
            "{:?}",
            again.problems
        );
        assert!(again.story.lang["en"].contains_key("kuznec.ruda_prinesena.nachalo"));
        assert!(again.story.vars.contains_key("hero.kuski_rudy"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
