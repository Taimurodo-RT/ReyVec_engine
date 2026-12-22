//! Редактор скриптов Luau (С.1): живёт на странице «Поведения» «Логики» (ЛК.1); туда же ведёт
//! двойной щелчок по `.luau` в «Ассетах» и любая ссылка на скрипт.
//!
//! Слева номера строк, посередине код с подсветкой, справа подсказка, какие поля `me` и
//! `hero` даёт движок и где скрипт используется. Код проверяется прямо при наборе
//! (Luau переводит его в байт-код без запуска): строка с ошибкой подсвечена, текст
//! ошибки внизу, щелчок по нему ведёт к строке. После `me.` и `hero.` всплывает список
//! полей. Ctrl+S сохраняет файл, и запущенная игра подхватывает его на лету (движок сам
//! следит за файлами скриптов).

use std::path::{Path, PathBuf};

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Rect, RichText, Sense,
    Stroke, Ui, pos2, vec2,
};

use super::code_book::Snippet;
use super::code_stand;
use super::logic_library::{self, Picked};
use super::logic_nodes::NodeGraph;
use super::luau_brief::{self, StepKind};
use super::luau_check;
use super::luau_help;
use super::luau_text::{self, Problem, Tok, Warning};
use super::luau_tree::{self, Outline};
use super::menu;
use super::project_files as pf;
use super::theme::*;

/// Через сколько секунд после последней буквы проверять код.
const CHECK_AFTER_S: f64 = 0.3;
/// Размер шрифта кода.
const CODE_FONT: f32 = 14.0;
/// Высота свёрнутой консоли — строка состояния.
const STATUS_H: f32 = 28.0;
/// Сколько ошибок из игры держит консоль.
const GAME_ERRORS_KEPT: usize = 100;

/// Что показано в консоли под кодом.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ConsoleTab {
    /// Ошибки и замечания этого файла.
    Problems,
    /// Ошибки скриптов из идущей игры.
    Game,
    /// Стенд поведения (только у кода).
    Stand,
}

/// Что редактор кода просит у окна.
#[derive(Debug)]
pub(crate) enum CodeOut {
    /// Закрыть и вернуться к проводнику.
    Close,
    /// Файл записан (проводнику — перечитать папку).
    Saved,
    /// Показать файл в проводнике Windows.
    Reveal(PathBuf),
    Log(Color32, String),
    /// Открыть уровень на странице «Уровень» (из «Где используется», ЛК.5).
    OpenScene(PathBuf),
    /// «Записать» в узле «Поехать» (Ил.8в): путь предмета `name` сцены `scene` — мышью.
    Record {
        scene: PathBuf,
        name: String,
    },
}

/// Предметы уровня `scene` для полей «предмет» узлов: имена по порядку, потом «#метки».
fn things_of(scene: &Path) -> Vec<String> {
    let items = code_stand::items_of(scene);
    let mut out: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
    let mut tags: Vec<String> = items
        .iter()
        .flat_map(|i| i.tags.iter().map(|t| format!("#{t}")))
        .collect();
    tags.sort();
    tags.dedup();
    out.extend(tags);
    out
}

impl CodeEditor {
    /// Открытая в редакторе сцена (путь и разбор с несохранёнными правками): если узлы
    /// смотрят на неё, пути платформ берутся отсюда, а не с диска.
    pub(crate) fn set_open_scene(&mut self, open: Option<(&Path, &reyvec_scene::SceneFile)>) {
        let key = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        self.open_rides = match (open, &self.level) {
            (Some((path, file)), Some(level)) if key(path) == key(level) => {
                Some(rides_in(&file.nodes))
            }
            _ => None,
        };
    }
}

/// Платформы среди предметов `nodes` (и вложенных) по имени.
fn rides_in(
    nodes: &[reyvec_scene::NodeDesc],
) -> std::collections::BTreeMap<String, super::logic_nodes::Ride> {
    fn walk(
        nodes: &[reyvec_scene::NodeDesc],
        out: &mut std::collections::BTreeMap<String, super::logic_nodes::Ride>,
    ) {
        for n in nodes {
            if let Some(p) = &n.path
                && !n.name.is_empty()
            {
                out.insert(
                    n.name.clone(),
                    super::logic_nodes::Ride {
                        points: p.points.clone(),
                        stops: p.stops.clone(),
                    },
                );
            }
            walk(&n.children, out);
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(nodes, &mut out);
    out
}

/// Платформы сцены `scene` по имени (Ил.8в): точки и паузы пути, читаются раз в 2 с.
fn rides_of(scene: &Path) -> std::collections::BTreeMap<String, super::logic_nodes::Ride> {
    type Cache = (
        PathBuf,
        std::time::Instant,
        std::collections::BTreeMap<String, super::logic_nodes::Ride>,
    );
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((p, at, map)) = cache.as_ref()
        && p == scene
        && at.elapsed() < std::time::Duration::from_secs(2)
    {
        return map.clone();
    }
    let map = std::fs::read_to_string(scene)
        .ok()
        .and_then(|text| reyvec_scene::SceneFile::parse_in(&text, scene.parent()).ok())
        .map(|file| rides_in(&file.nodes))
        .unwrap_or_default();
    *cache = Some((scene.to_path_buf(), std::time::Instant::now(), map.clone()));
    map
}

/// Имена предметов сцены `scene`, у которых скрипт `script` стоит поведением.
fn holders_in(scene: &Path, script: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(scene) else {
        return Vec::new();
    };
    let dir = scene.parent();
    let Ok(file) = reyvec_scene::SceneFile::parse_in(&text, dir) else {
        return Vec::new();
    };
    let want = std::fs::canonicalize(script).ok();
    let same = |rel: &str| {
        dir.and_then(|d| std::fs::canonicalize(d.join(rel)).ok())
            .is_some_and(|p| Some(p) == want)
    };
    fn walk(nodes: &[reyvec_scene::NodeDesc], same: &dyn Fn(&str) -> bool, out: &mut Vec<String>) {
        for n in nodes {
            if n.behaviour_list()
                .unwrap_or_default()
                .iter()
                .any(|b| same(&b.file))
            {
                out.push(super::outline::display_name(n));
            }
            walk(&n.children, same, out);
        }
    }
    let mut out = Vec::new();
    walk(&file.nodes, &same, &mut out);
    out
}

/// Поиск и замена (Ctrl+F, Ctrl+H).
#[derive(Clone, Debug, Default)]
struct Find {
    query: String,
    replace: String,
    /// Показана строка замены.
    replacing: bool,
    /// Поставить фокус в поле поиска в следующем кадре.
    focus: bool,
}

/// Список подсказки под курсором.
#[derive(Clone, Debug)]
struct Popup {
    /// Где начинается набираемое слово (байт).
    at: usize,
    items: Vec<String>,
    pick: usize,
}

pub(crate) struct CodeEditor {
    pub(crate) path: PathBuf,
    project: Option<PathBuf>,
    pub(crate) text: String,
    saved: String,
    problem: Option<Problem>,
    /// Похоже на опечатку (С.2).
    warnings: Vec<Warning>,
    /// Функции файла по дереву разбора (ЛБ.1).
    outline: Vec<Outline>,
    /// Параметры и сигналы поведения из `params { }`/`emits { }` (ЛА.2).
    declared: luau_tree::Declared,
    /// Имена диалогов, заданий и переменных сюжета проекта (Сю.5).
    story: luau_text::StoryNames,
    /// Таблицы данных проекта для `data.*` (Д.3).
    data: luau_text::DataNames,
    find: Option<Find>,
    /// Окошко «Перейти к строке» (Ctrl+G) и что в нём набрано.
    goto_input: Option<String>,
    /// Показать место: строка (с 1) и что выделить (байты).
    jump: Option<(usize, std::ops::Range<usize>)>,
    /// Текст, который уже проверен.
    checked: Option<String>,
    edited_at: f64,
    lua: mlua::Lua,
    /// Окно «Сохранить правки?» перед закрытием.
    asking_close: bool,
    popup: Option<Popup>,
    used: Option<Vec<(PathBuf, usize)>>,
    /// Предметы сцен, у которых этот скрипт стоит поведением (ЛК.5): сцена → имена.
    holders: Vec<(PathBuf, Vec<String>)>,
    /// Предметы уровня, где поведение стоит (имена и «#метки»): выбор в полях узлов.
    things: Vec<String>,
    /// Сцена, предметы которой видны в узлах (первая, где стоит поведение).
    level: Option<PathBuf>,
    /// Платформы открытой сцены с несохранёнными правками, если это `level` (Ил.8в).
    open_rides: Option<std::collections::BTreeMap<String, super::logic_nodes::Ride>>,
    /// Экран, к которому привязан граф узлов (Вт.11): ищется один раз при показе.
    sight: Option<Option<super::logic_nodes::ScreenSight>>,
    /// Где курсор: строка и столбец (с 1).
    at: (usize, usize),
    /// Поиск в справочнике под кодом (ЛК.5).
    book_find: String,
    /// Слово справочника, которое вставить у курсора (двойной щелчок).
    book_insert: Option<Snippet>,
    /// Консоль под кодом развёрнута (Роман 2026-12-09, п. 11). Свёрнута — одна строка
    /// состояния.
    console_open: bool,
    /// Что показано в развёрнутой консоли.
    console_tab: ConsoleTab,
    /// Ошибки скриптов из идущей игры (все файлы, старые сверху), пока не очистили.
    game_errors: Vec<String>,
    /// Стенд поведения: собирается при первом показе и по «Заново».
    stand: Option<code_stand::Stand>,
    /// Вид «Кратко» вместо кода (ЛК.6).
    pub(crate) brief: bool,
    /// Поведение узлами показано правилами «Когда → Делай» (Ил.6).
    pub(crate) rules: bool,
    /// Блоки «Кратко» и текст, по которому они собраны.
    brief_cache: Option<(String, Vec<luau_brief::Block>)>,
    out: Vec<CodeOut>,
    /// Файл поменяли не отсюда (другая вкладка, другая программа).
    disk: super::disk_watch::DiskWatch,
    /// Поведение узлами (`.rlogic`, ЛВ.2): холст вместо текста. `None` у `.luau` и у
    /// файла узлов, который не прочитать (тогда правится как текст, ошибка внизу).
    nodes: Option<NodeGraph>,
}

/// Куда ведёт строка консоли.
enum Goto {
    Nowhere,
    Line(usize),
    Range(usize, std::ops::Range<usize>),
    Node(u32),
}

/// Файл поведения узлами.
pub(crate) fn is_nodes(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "rlogic")
}

impl CodeEditor {
    pub(crate) fn open(path: &Path, project: Option<&Path>) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Скрипт «{}» не открыть: {e}", pf::file_name(path)))?;
        let nodes = is_nodes(path)
            .then(|| NodeGraph::parse(&text).ok())
            .flatten();
        Ok(Self {
            nodes,
            path: path.to_path_buf(),
            project: project.map(Path::to_path_buf),
            saved: text.clone(),
            text,
            problem: None,
            warnings: Vec::new(),
            outline: Vec::new(),
            declared: luau_tree::Declared::default(),
            story: project
                .map(luau_text::StoryNames::of_project)
                .unwrap_or_default(),
            data: project
                .map(luau_text::DataNames::of_project)
                .unwrap_or_default(),
            find: None,
            goto_input: None,
            jump: None,
            checked: None,
            edited_at: f64::NEG_INFINITY,
            lua: mlua::Lua::new(),
            asking_close: false,
            popup: None,
            used: None,
            holders: Vec::new(),
            things: Vec::new(),
            level: None,
            open_rides: None,
            sight: None,
            at: (1, 1),
            book_find: String::new(),
            book_insert: None,
            brief: false,
            rules: false,
            brief_cache: None,
            console_open: false,
            console_tab: ConsoleTab::Problems,
            game_errors: Vec::new(),
            stand: None,
            out: Vec::new(),
            disk: Default::default(),
        })
    }

    /// Поле кода.
    pub(crate) fn text_id(&self) -> egui::Id {
        egui::Id::unique(("code-text", self.path.clone()))
    }

    /// Сработавшие узлы (Ил.3): у поведения узлами те, что из этого файла, вспыхивают.
    pub(crate) fn light_nodes(&mut self, hits: &[reyvec_script::NodeHit], now: f64) {
        let name = pf::file_name(&self.path);
        if let Some(g) = self.nodes.as_mut() {
            let mine: Vec<u32> = hits
                .iter()
                .filter(|h| h.file == name && h.wire.is_none())
                .map(|h| h.node)
                .collect();
            if !mine.is_empty() {
                g.light(&mine, now);
            }
            for h in hits.iter().filter(|h| h.file == name) {
                if let Some((pin, value)) = &h.wire {
                    g.wire_value(h.node, pin, value, now);
                }
            }
        }
    }

    /// Ошибки скриптов из идущей игры: у поведения узлами те, что про этот файл, встают
    /// на свои узлы.
    pub(crate) fn set_game_errors(&mut self, errors: &[String]) {
        let name = pf::file_name(&self.path);
        if let Some(g) = self.nodes.as_mut() {
            g.set_game_errors(&name, errors);
        }
        // В консоль — каждая новая ошибка один раз (подписи висят много кадров).
        for e in errors {
            if !self.game_errors.contains(e) {
                self.game_errors.push(e.clone());
            }
        }
        let extra = self.game_errors.len().saturating_sub(GAME_ERRORS_KEPT);
        self.game_errors.drain(..extra);
    }

    /// Граф узлов, если открыт холст.
    #[cfg(test)]
    pub(crate) fn nodes(&self) -> Option<&NodeGraph> {
        self.nodes.as_ref()
    }

    /// Открыт холст узлов (`.rlogic`), а не текст.
    #[cfg(test)]
    pub(crate) fn has_nodes(&self) -> bool {
        self.nodes.is_some()
    }

    pub(crate) fn dirty(&self) -> bool {
        self.text != self.saved
    }

    fn name(&self) -> String {
        pf::file_name(&self.path)
    }

    /// Записать файл.
    pub(crate) fn save(&mut self) -> Result<(), String> {
        if !self.disk.may_write(&self.path, &self.saved) {
            return Err(format!(
                "Скрипт «{}» не сохранён: его поменяли в другом месте — выберите на плашке \
                 сверху, чей текст оставить",
                self.name()
            ));
        }
        crate::editor::disk::write(&self.path, &self.text)
            .map_err(|e| format!("Скрипт «{}» не сохранён: {e}", self.name()))?;
        self.saved = self.text.clone();
        let note = match &self.problem {
            Some(p) => {
                format!(
                    "Скрипт «{}» сохранён, но в нём ошибка: игра пока работает по прежней версии",
                    self.name()
                ) + &line_note(p)
            }
            None => format!(
                "Скрипт «{}» сохранён: игра подхватит его на лету",
                self.name()
            ),
        };
        let color = if self.problem.is_some() {
            BAD
        } else {
            TEXT_DIM
        };
        self.out.push(CodeOut::Log(color, note));
        self.out.push(CodeOut::Saved);
        Ok(())
    }

    /// Файл поменяли не отсюда: без своих правок — взять молча, со своими — плашка.
    fn follow_disk(&mut self, ui: &mut Ui) {
        let dirty = self.dirty();
        if let Some(t) = self.disk.poll(&self.path, &self.saved, dirty) {
            self.take_disk(t);
            self.out.push(CodeOut::Log(
                TEXT_DIM,
                format!(
                    "Скрипт «{}» поменяли в другом месте: показан новый текст",
                    self.name()
                ),
            ));
        }
        let name = self.name();
        if self.disk.other.is_some() {
            egui::Panel::top("code-disk").show(ui, |ui| match self.disk.banner(ui, &name) {
                Some(super::disk_watch::Choice::TakeDisk(t)) => self.take_disk(t),
                Some(super::disk_watch::Choice::KeepMine(t)) => self.saved = t,
                None => {}
            });
        }
    }

    /// Файл поменяли из другой вкладки редактора (помощник «В скрипт» дописал
    /// обработчик, Вт.6): без своих правок новый текст берётся сразу, не через секунду.
    pub(crate) fn refresh(&mut self) {
        if self.dirty() {
            return;
        }
        if let Ok(t) = std::fs::read_to_string(&self.path)
            && t != self.saved
        {
            self.take_disk(t);
        }
    }

    fn take_disk(&mut self, text: String) {
        if is_nodes(&self.path) {
            let view = self.nodes.as_ref().map(|g| g.view);
            self.nodes = NodeGraph::parse(&text).ok();
            self.sight = None;
            if let (Some(g), Some(v)) = (self.nodes.as_mut(), view) {
                g.view = v;
            }
        }
        self.text = text.clone();
        self.saved = text;
        self.checked = None;
    }

    fn save_or_say(&mut self) {
        if let Err(e) = self.save() {
            self.out.push(CodeOut::Log(BAD, e));
        }
    }

    /// Закрыть: с несохранёнными правками сначала спросить.
    pub(crate) fn ask_close(&mut self) {
        if self.dirty() {
            self.asking_close = true;
        } else {
            self.out.push(CodeOut::Close);
        }
    }

    /// Скрипт экрана: лежит в папке `ui` проекта.
    fn of_screen(&self) -> bool {
        self.project
            .as_deref()
            .and_then(|p| self.path.strip_prefix(p).ok())
            .is_some_and(|rel| rel.starts_with("ui"))
    }

    /// Что не так в файле — для тестов других частей редактора.
    #[cfg(test)]
    pub(crate) fn problem_text(&self) -> Option<&str> {
        self.problem.as_ref().map(|p| p.text.as_str())
    }

    /// Проверить код, если его поменяли и печатать перестали.
    fn recheck(&mut self, now: f64) {
        if self.checked.as_deref() == Some(self.text.as_str()) {
            return;
        }
        if self.checked.is_some() && now - self.edited_at < CHECK_AFTER_S {
            return;
        }
        if is_nodes(&self.path) {
            self.recheck_nodes();
            return;
        }
        let check = if self.of_screen() {
            luau_text::check_screen
        } else {
            luau_text::check
        };
        self.problem = check(&self.lua, &self.name(), &self.text).map(|mut p| {
            p.text = luau_text::russian(&p.text);
            p
        });
        self.warnings = luau_text::warnings(&self.text);
        self.warnings
            .extend(luau_text::story_warnings(&self.text, &self.story));
        self.warnings
            .extend(luau_text::data_warnings(&self.text, &self.data));
        self.declared = luau_tree::declared(&self.text);
        self.warnings.extend(
            self.declared
                .unseen
                .iter()
                .map(|(range, line, text)| Warning {
                    range: range.clone(),
                    line: *line,
                    text: text.clone(),
                }),
        );
        if self.problem.is_none() && self.path.extension().is_some_and(|e| e == "luau") {
            for w in luau_check::check(&self.text) {
                let overlaps = self
                    .warnings
                    .iter()
                    .any(|o| o.range.start < w.range.end && w.range.start < o.range.end);
                if !overlaps {
                    self.warnings.push(w);
                }
            }
        }
        self.warnings.sort_by_key(|w| w.range.start);
        self.outline = luau_tree::outline(&self.text);
        self.checked = Some(self.text.clone());
    }

    /// Проверка файла узлов: прочитать граф; настройки и сигналы — из его текста Luau.
    fn recheck_nodes(&mut self) {
        self.warnings.clear();
        self.outline.clear();
        self.problem = None;
        if self.nodes.is_none() {
            match NodeGraph::parse(&self.text) {
                Ok(g) => {
                    self.nodes = Some(g);
                    self.sight = None;
                }
                Err(e) => {
                    self.problem = Some(Problem {
                        line: 0,
                        text: format!("файл узлов не прочитать: {e}"),
                    })
                }
            }
        }
        self.declared = match self.nodes.as_ref().map(|g| &g.luau) {
            Some(Ok(l)) => luau_tree::declared(&l.text),
            _ => luau_tree::Declared::default(),
        };
        self.checked = Some(self.text.clone());
    }

    /// Рисует редактор на всё место `ui`.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Vec<CodeOut> {
        let now = ui.input(|i| i.time);
        self.follow_disk(ui);
        self.recheck(now);
        let ctx = ui.ctx().clone();
        if !self.asking_close {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
                self.save_or_say();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                self.open_find(&ctx, false);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::H)) {
                self.open_find(&ctx, true);
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G)) {
                self.goto_input = Some(String::new());
            }
            if self.popup.is_none()
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                if self.find.is_some() || self.goto_input.is_some() {
                    self.find = None;
                    self.goto_input = None;
                    ctx.memory_mut(|m| m.request_focus(self.text_id()));
                } else {
                    self.ask_close();
                }
            }
        }
        let frame = Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(GAP_XL as i8, 0));
        if self.console_open {
            egui::Panel::bottom("code-console-open")
                .resizable(true)
                .default_size(240.0)
                .size_range(120.0..=520.0)
                .frame(frame)
                .show(ui, |ui| self.console(ui));
        } else {
            egui::Panel::bottom("code-console")
                .exact_size(STATUS_H)
                .resizable(false)
                .frame(frame)
                .show(ui, |ui| self.console(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ui, |ui| {
                if self.nodes.is_some() {
                    self.nodes_view(ui);
                } else if self.rules {
                    self.code_rules(ui);
                } else if self.brief {
                    self.brief_view(ui);
                } else {
                    self.code(ui);
                }
            });
        self.close_dialog(&ctx);
        std::mem::take(&mut self.out)
    }

    /// Библиотека справа (ЛН.2): узлы или слова каталога. Рисует страница «Поведения»
    /// на всю высоту, как дерево слева.
    pub(crate) fn library(&mut self, ui: &mut Ui) {
        let nodes = self.nodes.is_some();
        match logic_library::panel(ui, nodes, &mut self.book_find) {
            Some(Picked::Code(s)) => self.book_insert = Some(s),
            Some(Picked::Node(kind)) => {
                let ctx = ui.ctx().clone();
                if let Some(g) = self.nodes.as_mut()
                    && g.add_next(&ctx, &kind).is_some()
                {
                    self.brief = false;
                    self.text = g.text();
                    self.edited_at = ui.input(|i| i.time);
                    self.checked = None;
                }
            }
            None => {}
        }
    }

    /// Кнопки файла справа в полосе вкладок (строки «← Файлы» больше нет): «Узлы / Как
    /// код» или «Код / Кратко», «Стенд», «?», «В проводнике». Полоса раскладывает их
    /// справа налево — поэтому порядок обратный. Сохранение — Ctrl+S (и общие кнопки
    /// редактора).
    pub(crate) fn tools(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = GAP_M;
        let nodes = is_nodes(&self.path);
        if ui
            .button("В проводнике")
            .on_hover_text("Показать файл в проводнике Windows")
            .clicked()
        {
            self.out.push(CodeOut::Reveal(self.path.clone()));
        }
        ui.menu_button(RichText::new(" ? ").color(TEXT_DIM), |ui| {
            ui.set_max_width(380.0);
            self.help(ui);
        })
        .response
        .on_hover_text(if nodes {
            "Как собирать узлами"
        } else {
            "Как устроен скрипт"
        });
        let stand = self.console_open && self.console_tab == ConsoleTab::Stand;
        if !nodes
            && ui
                .add(egui::Button::selectable(stand, "Стенд"))
                .on_hover_text("Проверить поведение без запуска уровня: время, касание, сигнал")
                .clicked()
        {
            self.show_console(ConsoleTab::Stand, !stand);
        }
        // Код или «Кратко» (ЛК.6): то же поведение словами, только читать.
        let modes = if nodes {
            [
                (false, "Узлы", "Собирать поведение узлами"),
                (
                    true,
                    "Как код",
                    "Тот же граф текстом Luau — так его исполняет движок. Только чтение",
                ),
            ]
        } else {
            [
                (false, "Код", "Править текст скрипта"),
                (
                    true,
                    "Кратко",
                    "Обработчики блоками, шаги словами. Только чтение: щелчок по шагу — \
                     к его строке в коде",
                ),
            ]
        };
        for (brief, text, hint) in modes.into_iter().rev() {
            if ui
                .add(egui::Button::selectable(
                    self.brief == brief && !self.rules,
                    text,
                ))
                .on_hover_text(hint)
                .clicked()
            {
                self.brief = brief;
                self.rules = false;
            }
        }
        if ui
            .add(egui::Button::selectable(self.rules, "Правила"))
            .on_hover_text("То же поведение списком «Когда → Делай»: событие и действия по порядку")
            .clicked()
        {
            self.rules = true;
            self.brief = false;
        }
    }

    fn status(&mut self, ui: &mut Ui) {
        if let Some(g) = &self.nodes {
            {
                let errors = g.error_count();
                if errors == 0 {
                    ui.label(RichText::new("Ошибок в узлах нет").small().color(GOOD));
                } else {
                    let first = match &g.luau {
                        Err(list) => list.first().map(|e| e.text.clone()).unwrap_or_default(),
                        Ok(_) => String::new(),
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Ошибок в узлах: {errors}. {first}"))
                                .small()
                                .color(BAD),
                        )
                        .truncate(),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Правый щелчок — новый узел; провод в пустоту — подходящие")
                            .small()
                            .color(MUTED),
                    );
                });
            }
            return;
        }
        {
            match self.problem.clone() {
                Some(p) => {
                    let text = format!("Ошибка{}: {}", line_note(&p), p.text);
                    let r = ui.add(
                        egui::Label::new(RichText::new(text).small().color(BAD))
                            .truncate()
                            .sense(Sense::click()),
                    );
                    if p.line > 0 && r.on_hover_text("Перейти к строке").clicked() {
                        self.go_line(p.line);
                    }
                }
                None => match self.warnings.first().cloned() {
                    Some(w) => {
                        let more = if self.warnings.len() > 1 {
                            format!("  (и ещё {})", self.warnings.len() - 1)
                        } else {
                            String::new()
                        };
                        let text = format!("Строка {}: {}{more}", w.line, w.text);
                        let r = ui.add(
                            egui::Label::new(RichText::new(text).small().color(WARN))
                                .truncate()
                                .sense(Sense::click()),
                        );
                        if r.on_hover_text("Показать это место").clicked() {
                            self.jump = Some((w.line, w.range.clone()));
                        }
                    }
                    None => {
                        ui.label(RichText::new("Ошибок нет").small().color(GOOD));
                    }
                },
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Строка {}, столбец {}", self.at.0, self.at.1))
                        .small()
                        .color(MUTED),
                );
            });
        }
    }

    /// Карточка открытого файла под деревом скриптов (ЛН.2): функции файла, настройки
    /// поведения, где используется.
    pub(crate) fn card(&mut self, ui: &mut Ui) {
        self.outline_list(ui);
        self.declared_list(ui);
        self.used_list(ui);
    }

    /// Справка по кнопке «?» над холстом или кодом (ЛН.2: раньше — правая панель).
    fn help(&mut self, ui: &mut Ui) {
        if self.nodes.is_some() {
            ui.label(
                RichText::new("Как собирать узлами")
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_S);
            for line in [
                "Поведение начинается с события (фиолетовые узлы) и идёт по белым проводам \
                 слева направо.",
                "Правый щелчок по пустому месту — найти и поставить узел. Провод, брошенный в \
                 пустоту, предложит только подходящие узлы и сразу подключится.",
                "Значение без провода пишется прямо в карточке. «▾» рядом с полем берёт \
                 настройку поведения, своё поле или поле героя — они встают прямо в поле. \
                 Синие «пилюли» на холсте нужны только для расчёта.",
                "Справа — все узлы по группам: тяните узел на холст или щёлкните дважды — \
                 встанет следом за выделенным и сразу с проводом. Щелчки подряд собирают \
                 цепочку.",
                "«Как код» — тот же граф текстом Luau: так его исполняет движок.",
            ] {
                ui.label(RichText::new(line).small().color(TEXT_DIM));
                ui.add_space(GAP_S);
            }
            return;
        }
        ui.label(
            RichText::new("Как устроен скрипт")
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        ui.add_space(GAP_S);
        ui.label(
            RichText::new(
                "Движок 60 раз в секунду зовёт update(me, hero, dt). Скрипт читает поля и \
                 пишет, что делать. После «me.» и «hero.» появится список полей.",
            )
            .small()
            .color(TEXT_DIM),
        );
        ui.add_space(GAP_S);
        ui.label(
            RichText::new(
                "Поля me и hero, функции движка — в справочнике справа: их можно перетащить \
                 в код. dt — шаг игры, секунды.",
            )
            .small()
            .color(TEXT_DIM),
        );
        ui.add_space(GAP_L);
        if !self.story.dialogs.is_empty() {
            ui.label(
                RichText::new("Имена диалогов и заданий подсказываются прямо в кавычках")
                    .small()
                    .color(MUTED),
            );
        }
        if !self.data.tables.is_empty() {
            ui.add_space(GAP_L);
            ui.label(RichText::new("data — данные игры").color(TEXT));
            ui.label(
                RichText::new(
                    "data.таблица.строка.поле, только читать. После «data.» появится список.",
                )
                .small()
                .color(TEXT_DIM),
            );
            for (t, (rows, _)) in &self.data.tables {
                ui.label(
                    RichText::new(format!("data.{t}  ({} строк)", rows.len()))
                        .monospace()
                        .small()
                        .color(MUTED),
                );
            }
        }
    }

    /// «Где используется»: уровни, где поведение стоит у предметов.
    fn used_list(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Где используется").color(TEXT).strong());
        ui.add_space(GAP_S);
        if self.used.is_none() {
            let used = self
                .project
                .as_deref()
                .map(|p| pf::used_in(p, &self.path))
                .unwrap_or_default();
            self.holders = used
                .iter()
                .filter_map(|(scene, _)| {
                    let names = holders_in(scene, &self.path);
                    (!names.is_empty()).then(|| (scene.clone(), names))
                })
                .collect();
            let level = self
                .holders
                .first()
                .map(|(scene, _)| scene.clone())
                .or_else(|| used.first().map(|(scene, _)| scene.clone()));
            self.things = level.as_deref().map(things_of).unwrap_or_default();
            self.level = level;
            self.used = Some(used);
        }
        let used = self.used.clone().unwrap_or_default();
        if used.is_empty() {
            ui.label(
                RichText::new("Ни одна сцена на него не ссылается")
                    .small()
                    .color(MUTED),
            );
        }
        for (file, n) in used {
            let name = self
                .project
                .as_deref()
                .and_then(|p| file.strip_prefix(p).ok())
                .map_or_else(
                    || pf::file_name(&file),
                    |r| r.to_string_lossy().replace('\\', "/"),
                );
            let text = if n > 1 {
                format!("{name}  ×{n}")
            } else {
                name
            };
            let holders = self
                .holders
                .iter()
                .find(|(f, _)| *f == file)
                .map(|(_, names)| names.join(", "));
            let hint = match &holders {
                Some(h) => format!("Открыть уровень. Поведение стоит у: {h}"),
                None => "Открыть уровень".to_owned(),
            };
            let is_scene = holders.is_some();
            let r = ui.add(
                egui::Label::new(RichText::new(text).small().color(SELECT)).sense(if is_scene {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                }),
            );
            if is_scene && r.on_hover_text(hint).clicked() {
                self.out.push(CodeOut::OpenScene(file.clone()));
            }
            if let Some(h) = holders {
                ui.label(RichText::new(format!("    у: {h}")).small().color(TEXT_DIM));
            }
        }
    }

    /// Низ редактора кода: стенд (ЛК.8), открывается кнопкой «Стенд» над кодом.
    /// Справочник переехал в библиотеку справа (ЛН.2).
    /// Развернуть консоль на вкладке `tab` (`open = false` — свернуть).
    pub(crate) fn show_console(&mut self, tab: ConsoleTab, open: bool) {
        self.console_tab = tab;
        self.console_open = open;
    }

    /// Консоль под кодом (Роман 2026-12-09, п. 11): свёрнута — строка состояния с
    /// вкладками; развёрнута — список проблем файла, ошибки из игры или стенд.
    fn console(&mut self, ui: &mut Ui) {
        let nodes = self.nodes.is_some();
        if nodes && self.console_tab == ConsoleTab::Stand {
            self.console_tab = ConsoleTab::Problems;
        }
        let problems = self.problem_rows().len();
        let game = self.game_errors.len();
        let full = egui::vec2(ui.available_width(), STATUS_H);
        ui.allocate_ui_with_layout(full, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(full);
            let (arrow, hint) = if self.console_open {
                ("chevron-down", "Свернуть консоль")
            } else {
                (
                    "chevron-right",
                    "Развернуть консоль: проблемы файла, ошибки из игры",
                )
            };
            if crate::editor::widgets::mini_icon(ui, arrow, true, hint).clicked() {
                self.console_open = !self.console_open;
            }
            let count = |n: usize| {
                if n == 0 {
                    String::new()
                } else {
                    format!(" {n}")
                }
            };
            let mut tabs = vec![
                (ConsoleTab::Problems, format!("Проблемы{}", count(problems))),
                (ConsoleTab::Game, format!("Из игры{}", count(game))),
            ];
            if !nodes {
                tabs.push((ConsoleTab::Stand, "Стенд".to_owned()));
            }
            for (tab, text) in tabs {
                let on = self.console_open && self.console_tab == tab;
                let color = match tab {
                    ConsoleTab::Game if game > 0 => BAD,
                    _ => TEXT_DIM,
                };
                if ui
                    .add(egui::Button::selectable(
                        on,
                        RichText::new(text).small().color(color),
                    ))
                    .clicked()
                {
                    self.show_console(tab, !on);
                }
            }
            ui.separator();
            self.status(ui);
        });
        if !self.console_open {
            return;
        }
        ui.separator();
        match self.console_tab {
            ConsoleTab::Problems => {
                egui::ScrollArea::vertical()
                    .id_salt("console-problems")
                    .auto_shrink(false)
                    .show(ui, |ui| self.problems_view(ui));
            }
            ConsoleTab::Game => self.game_view(ui),
            ConsoleTab::Stand => {
                egui::ScrollArea::vertical()
                    .id_salt("console-stand")
                    .auto_shrink(false)
                    .show(ui, |ui| self.stand_view(ui));
            }
        }
    }

    /// Строки «Проблем»: текст, цвет и куда вести по щелчку.
    fn problem_rows(&self) -> Vec<(String, Color32, Goto)> {
        let mut out = Vec::new();
        if let Some(g) = &self.nodes {
            for (node, text) in g.remarks() {
                out.push((text, BAD, node.map_or(Goto::Nowhere, Goto::Node)));
            }
            return out;
        }
        if let Some(p) = &self.problem {
            out.push((
                format!("Ошибка{}: {}", line_note(p), p.text),
                BAD,
                if p.line > 0 {
                    Goto::Line(p.line)
                } else {
                    Goto::Nowhere
                },
            ));
        }
        for w in &self.warnings {
            out.push((
                format!("Строка {}: {}", w.line, w.text),
                WARN,
                Goto::Range(w.line, w.range.clone()),
            ));
        }
        out
    }

    fn problems_view(&mut self, ui: &mut Ui) {
        let rows = self.problem_rows();
        if rows.is_empty() {
            ui.label(RichText::new("Ошибок и замечаний нет").small().color(GOOD));
            return;
        }
        for (text, color, goto) in rows {
            self.console_row(ui, &text, color, goto);
        }
    }

    /// Ошибки скриптов из игры: свежие снизу; про этот файл — ярче, щелчок ведёт к узлу.
    fn game_view(&mut self, ui: &mut Ui) {
        let file = pf::file_name(&self.path);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Ошибки скриптов, пока идёт уровень («Играть» или «Симуляция»)")
                    .small()
                    .color(MUTED),
            );
            if !self.game_errors.is_empty()
                && ui.add(crate::editor::widgets::mini("Очистить")).clicked()
            {
                self.game_errors.clear();
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("console-game")
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.game_errors.is_empty() {
                    ui.label(RichText::new("Пока пусто").small().color(GOOD));
                }
                for e in self.game_errors.clone() {
                    let goto = match crate::editor::logic_nodes::game_error_node(&file, &e) {
                        Some((id, _)) if self.nodes.is_some() => Goto::Node(id),
                        _ => Goto::Nowhere,
                    };
                    let ours = e.contains(file.as_str());
                    self.console_row(ui, &e, if ours { BAD } else { TEXT_DIM }, goto);
                }
            });
    }

    /// Строка консоли; с местом — щелчок ведёт туда.
    fn console_row(&mut self, ui: &mut Ui, text: &str, color: Color32, goto: Goto) {
        let label = egui::Label::new(RichText::new(text).small().color(color)).wrap();
        if matches!(goto, Goto::Nowhere) {
            ui.add(label);
            return;
        }
        let r = ui.add(label.sense(Sense::click()));
        if r.on_hover_text("Показать это место").clicked() {
            match goto {
                Goto::Line(line) => self.go_line(line),
                Goto::Range(line, range) => {
                    self.brief = false;
                    self.jump = Some((line, range));
                }
                Goto::Node(id) => {
                    self.brief = false;
                    if let Some(g) = self.nodes.as_mut() {
                        g.show_node(id);
                    }
                }
                Goto::Nowhere => {}
            }
        }
    }

    fn stand_view(&mut self, ui: &mut Ui) {
        if self.dirty() {
            ui.label(
                RichText::new("Стенд берёт сохранённый файл: Ctrl+S, потом «Заново»")
                    .small()
                    .color(WARN),
            );
            ui.add_space(GAP_S);
        }
        if self.stand.is_none() {
            self.stand = Some(self.new_stand());
        }
        if let Some(stand) = self.stand.as_mut()
            && stand.draw(ui)
        {
            self.stand = Some(self.new_stand());
        }
    }

    /// Стенд для этого файла; предметы для `scene.*` — с первого уровня, где поведение
    /// стоит.
    fn new_stand(&self) -> code_stand::Stand {
        let holder = self.holders.first().and_then(|(scene, names)| {
            let name = names.first()?.clone();
            let level = pf::file_name(scene);
            Some((level, name, code_stand::items_of(scene)))
        });
        code_stand::Stand::new(&self.path, holder)
    }

    /// Холст узлов или «Как код» (ЛВ.2).
    fn nodes_view(&mut self, ui: &mut Ui) {
        let Some(g) = self.nodes.as_mut() else {
            return;
        };
        g.set_things(self.things.clone());
        if let Some(rides) = self.open_rides.take() {
            g.set_rides(rides);
        } else if let Some(l) = &self.level {
            g.set_rides(rides_of(l));
        }
        if self.sight.is_none() {
            let found = self
                .project
                .as_deref()
                .and_then(|p| super::logic_nodes::ScreenSight::find(p, &self.path));
            g.set_sight(found.clone());
            self.sight = Some(found);
        }
        if self.rules {
            let out = super::logic_rules::view(ui, g);
            if out.changed {
                self.text = g.text();
                self.edited_at = ui.input(|i| i.time);
                self.checked = None;
            }
            if out.open_nodes {
                self.rules = false;
            }
            return;
        }
        if !self.brief {
            if g.draw(ui) {
                self.text = g.text();
                self.edited_at = ui.input(|i| i.time);
                self.checked = None;
            }
            if let (Some(name), Some(scene)) = (g.record.take(), self.level.clone()) {
                self.out.push(CodeOut::Record { scene, name });
            }
            return;
        }
        let general = g.general_errors();
        let text = match &g.luau {
            Ok(l) => l.text.clone(),
            Err(list) => {
                let mut t = String::from("-- Граф пока не собирается в Luau:\n");
                for e in list {
                    let at = e.node.map(|n| format!("узел {n}: ")).unwrap_or_default();
                    t.push_str(&format!("--   {at}{}\n", e.text));
                }
                t
            }
        };
        egui::ScrollArea::both()
            .id_salt("nodes-as-code")
            .auto_shrink(false)
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::symmetric(GAP_XL as i8, GAP_L as i8))
                    .show(ui, |ui| {
                        for e in general {
                            ui.label(RichText::new(e).color(BAD));
                        }
                        ui.label(
                            RichText::new(text)
                                .font(FontId::monospace(CODE_FONT))
                                .color(TEXT_DIM),
                        );
                    });
            });
    }

    /// «Кратко» (ЛК.6): настройки, сигналы и обработчики карточками, шаги словами.
    /// Щелчок по шагу или заголовку — к строке в коде.
    /// «Правила» у поведения на коде (Ил.6б3): правилами его не показать, зато видно, на
    /// что оно отвечает, и есть дорога к коду.
    fn code_rules(&mut self, ui: &mut Ui) {
        let blocks = luau_brief::brief(&self.text);
        let mut go: Option<Option<usize>> = None;
        Frame::NONE
            .inner_margin(Margin::symmetric(GAP_XL as i8, GAP_L as i8))
            .show(ui, |ui| {
                ui.set_max_width(720.0);
                Frame::NONE
                    .fill(CARD)
                    .corner_radius(RADIUS_M)
                    .inner_margin(Margin::same(GAP_M as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Собрано кодом")
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(
                                "Это поведение написано на Luau: правилами «Когда → Делай» его \
                                 не показать. Вот на что оно отвечает:",
                            )
                            .color(TEXT_DIM),
                        );
                        ui.add_space(GAP_S);
                        let engine: Vec<&luau_brief::Block> =
                            blocks.iter().filter(|b| b.engine).collect();
                        if engine.is_empty() {
                            ui.label(
                                RichText::new("Обработчиков движка нет: только свои функции.")
                                    .small()
                                    .color(MUTED),
                            );
                        }
                        for b in engine {
                            let r = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!(
                                            "{} · шагов: {}",
                                            b.title,
                                            b.steps.len()
                                        ))
                                        .color(ACCENT),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_text(format!("{}\nЩелчок — к строке {}", b.code, b.line));
                            if r.clicked() {
                                go = Some(Some(b.line));
                            }
                        }
                        ui.add_space(GAP_S);
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Открыть код").strong()).clicked()
                            {
                                go = Some(None);
                            }
                            if ui
                                .button("Кратко")
                                .on_hover_text("Обработчики блоками, шаги словами")
                                .clicked()
                            {
                                self.rules = false;
                                self.brief = true;
                            }
                        });
                    });
            });
        if let Some(line) = go {
            self.rules = false;
            self.brief = false;
            if let Some(line) = line {
                self.go_line(line);
            }
        }
    }

    fn brief_view(&mut self, ui: &mut Ui) {
        if self
            .brief_cache
            .as_ref()
            .is_none_or(|(t, _)| *t != self.text)
        {
            self.brief_cache = Some((self.text.clone(), luau_brief::brief(&self.text)));
        }
        let blocks = self
            .brief_cache
            .as_ref()
            .map(|(_, b)| b.clone())
            .unwrap_or_default();
        let mut go = None;
        egui::ScrollArea::vertical()
            .id_salt("code-brief")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.add_space(GAP_XL);
                let card = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
                    ui.horizontal(|ui| {
                        ui.add_space(GAP_XL);
                        Frame::NONE
                            .fill(PANEL)
                            .stroke(Stroke::new(LINE, BORDER))
                            .corner_radius(RADIUS_S)
                            .inner_margin(PAD_CARD)
                            .show(ui, |ui| {
                                ui.set_width((ui.available_width() - GAP_XL).clamp(200.0, 760.0));
                                ui.vertical(|ui| add(ui));
                            });
                    });
                    ui.add_space(GAP_L);
                };
                if !self.declared.params.is_empty() || !self.declared.emits.is_empty() {
                    let params = self.declared.params.clone();
                    let emits = self.declared.emits.clone();
                    card(ui, &mut |ui| {
                        if !params.is_empty() {
                            ui.label(RichText::new("Настройки").color(TEXT).strong());
                            for p in &params {
                                let title = if p.title.is_empty() {
                                    &p.name
                                } else {
                                    &p.title
                                };
                                ui.label(
                                    RichText::new(format!(
                                        "{title} = {}   ({})",
                                        p.default,
                                        kind_word(p.kind)
                                    ))
                                    .color(SELECT),
                                );
                            }
                        }
                        if !emits.is_empty() {
                            ui.add_space(GAP_S);
                            ui.label(RichText::new("Шлёт сигналы").color(TEXT).strong());
                            ui.label(RichText::new(emits.join(", ")).color(KIND_SCRIPT));
                        }
                    });
                }
                if blocks.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(GAP_XL);
                        ui.label(
                            RichText::new("В файле нет функций — смотрите «Код»").color(MUTED),
                        );
                    });
                }
                for b in &blocks {
                    card(ui, &mut |ui| {
                        let head = ui.add(
                            egui::Label::new(
                                RichText::new(&b.title)
                                    .size(FONT_HEADING)
                                    .color(if b.engine { KIND_SCRIPT } else { TEXT }),
                            )
                            .sense(Sense::click()),
                        );
                        if head.on_hover_text(&b.code).clicked() {
                            go = Some(b.line);
                        }
                        if b.steps.is_empty() {
                            ui.label(RichText::new("ничего не делает").small().color(MUTED));
                        }
                        for st in &b.steps {
                            ui.horizontal(|ui| {
                                ui.add_space(GAP_XL * st.depth as f32);
                                let color = match st.kind {
                                    StepKind::Engine => SELECT,
                                    StepKind::Branch => ACCENT,
                                    StepKind::Set => TEXT,
                                    StepKind::Plain => TEXT_DIM,
                                };
                                let r = ui.add(
                                    egui::Label::new(RichText::new(&st.text).color(color))
                                        .sense(Sense::click()),
                                );
                                if r.on_hover_text(format!("Строка {}", st.line)).clicked() {
                                    go = Some(st.line);
                                }
                            });
                        }
                    });
                }
            });
        if let Some(line) = go {
            self.brief = false;
            self.go_line(line);
        }
    }

    /// «В этом файле»: функции скрипта, щелчок — к строке (ЛБ.1).
    fn outline_list(&mut self, ui: &mut Ui) {
        if self.outline.is_empty() {
            return;
        }
        ui.label(
            RichText::new("В этом файле")
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        ui.add_space(GAP_S);
        let mut go = None;
        for f in &self.outline {
            // Фиолетовые зовёт движок сам, обычные — свои, серые — только внутри файла.
            let color = if f.engine {
                KIND_SCRIPT
            } else if f.local {
                TEXT_DIM
            } else {
                SELECT
            };
            let row = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP_M;
                    ui.label(
                        RichText::new(format!("{:>4}", f.line))
                            .monospace()
                            .small()
                            .color(MUTED),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&f.name)
                                .monospace()
                                .size(FONT_MONO)
                                .color(color),
                        )
                        .sense(Sense::click()),
                    )
                })
                .inner;
            let row = if f.engine {
                row.on_hover_text("Эту функцию движок зовёт сам")
            } else {
                row
            };
            if row.clicked() {
                go = Some(f.line);
            }
        }
        if let Some(line) = go {
            self.go_line(line);
        }
        ui.add_space(GAP_XL);
    }

    /// Параметры поведения, как их увидит карточка предмета (ЛА.2).
    fn declared_list(&self, ui: &mut Ui) {
        let d = &self.declared;
        if d.params.is_empty() && d.emits.is_empty() {
            return;
        }
        ui.label(RichText::new("Настройки поведения").color(TEXT).strong());
        ui.label(
            RichText::new("Их видно у предмета в уровне; значения — в me.params")
                .small()
                .color(TEXT_DIM),
        );
        ui.add_space(GAP_XS);
        for p in &d.params {
            let title = if p.title.is_empty() {
                &p.name
            } else {
                &p.title
            };
            let range = match (p.min, p.max) {
                (Some(a), Some(b)) => format!("  {a}…{b}"),
                _ => String::new(),
            };
            ui.label(
                RichText::new(format!("{title}: {} ({}){range}", p.default, p.kind))
                    .small()
                    .color(SELECT),
            );
        }
        if !d.emits.is_empty() {
            ui.label(
                RichText::new(format!("Шлёт сигналы: {}", d.emits.join(", ")))
                    .small()
                    .color(KIND_SCRIPT),
            );
        }
        ui.add_space(GAP_XL);
    }

    /// Перейти к строке: курсор в её начало.
    pub(crate) fn go_line(&mut self, line: usize) {
        let at = line_start(&self.text, line);
        self.jump = Some((line, at..at));
    }

    /// Открыть поиск: искать выделенное, если оно в одну строку.
    fn open_find(&mut self, ctx: &egui::Context, replacing: bool) {
        let picked = egui::TextEdit::load_state(ctx, self.text_id())
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let (a, b) = (r.primary.index.0, r.secondary.index.0);
                let (a, b) = (byte_of(&self.text, a.min(b)), byte_of(&self.text, a.max(b)));
                self.text[a..b].to_owned()
            })
            .filter(|t| !t.is_empty() && !t.contains('\n'));
        let find = self.find.get_or_insert_with(Find::default);
        if let Some(t) = picked {
            find.query = t;
        }
        find.replacing |= replacing;
        find.focus = true;
    }

    /// Где в тексте найденное (байты).
    fn found(&self) -> Vec<std::ops::Range<usize>> {
        match &self.find {
            Some(f) if !f.query.is_empty() => self
                .text
                .match_indices(f.query.as_str())
                .map(|(i, m)| i..i + m.len())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Следующее (или прошлое) найденное от курсора: выделить и показать.
    fn find_next(&mut self, ctx: &egui::Context, back: bool) {
        let found = self.found();
        if found.is_empty() {
            return;
        }
        let at = egui::TextEdit::load_state(ctx, self.text_id())
            .and_then(|s| s.cursor.char_range())
            .map_or(0, |r| byte_of(&self.text, r.primary.index.0));
        let pick = if back {
            found.iter().rev().find(|r| r.end < at).or(found.last())
        } else {
            found.iter().find(|r| r.start >= at).or(found.first())
        };
        if let Some(r) = pick.cloned() {
            let line = self.text[..r.start].matches('\n').count() + 1;
            self.jump = Some((line, r));
        }
    }

    /// Полоса поиска и замены над кодом.
    fn find_bar(&mut self, ui: &mut Ui) {
        let Some(mut find) = self.find.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let n = self.found().len();
        let mut next = None;
        let mut replace_one = false;
        let mut replace_all = false;
        let mut close = false;
        Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(GAP_XL as i8, GAP_M as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Найти").small().color(MUTED));
                    let r = ui.add(
                        crate::editor::widgets::line(&mut find.query)
                            .id(egui::Id::unique("code-find"))
                            .desired_width(220.0),
                    );
                    if find.focus {
                        r.request_focus();
                        find.focus = false;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        next = Some(ui.input(|i| i.modifiers.shift));
                        r.request_focus();
                    }
                    let count = if find.query.is_empty() {
                        String::new()
                    } else if n == 0 {
                        "не найдено".to_owned()
                    } else {
                        format!("найдено: {n}")
                    };
                    ui.label(
                        RichText::new(count)
                            .small()
                            .color(if n == 0 { BAD } else { MUTED }),
                    );
                    if crate::editor::widgets::mini_icon(
                        ui,
                        "chevron-up",
                        true,
                        "Прошлое (Shift+Enter)",
                    )
                    .clicked()
                    {
                        next = Some(true);
                    }
                    if crate::editor::widgets::mini_icon(
                        ui,
                        "chevron-down",
                        true,
                        "Следующее (Enter)",
                    )
                    .clicked()
                    {
                        next = Some(false);
                    }
                    if !find.replacing
                        && ui.add(crate::editor::widgets::mini("Заменить…")).clicked()
                    {
                        find.replacing = true;
                    }
                    if crate::editor::widgets::cross(ui, true, "Закрыть (Esc)").clicked() {
                        close = true;
                    }
                });
                if find.replacing {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("На").small().color(MUTED));
                        ui.add(
                            crate::editor::widgets::line(&mut find.replace)
                                .id(egui::Id::unique("code-replace"))
                                .desired_width(220.0),
                        );
                        if ui
                            .add(crate::editor::widgets::mini("Заменить"))
                            .on_hover_text("Выделенное найденное")
                            .clicked()
                        {
                            replace_one = true;
                        }
                        if ui
                            .add(crate::editor::widgets::mini("Заменить все"))
                            .clicked()
                        {
                            replace_all = true;
                        }
                    });
                }
            });
        if close {
            self.find = None;
            return;
        }
        self.find = Some(find.clone());
        if replace_all && n > 0 {
            self.text = self.text.replace(&find.query, &find.replace);
            self.edited_at = ui.input(|i| i.time);
            self.out
                .push(CodeOut::Log(TEXT_DIM, format!("Заменено: {n}")));
        } else if replace_one {
            let picked = egui::TextEdit::load_state(&ctx, self.text_id())
                .and_then(|s| s.cursor.char_range())
                .map(|r| {
                    let (a, b) = (r.primary.index.0, r.secondary.index.0);
                    (byte_of(&self.text, a.min(b)), byte_of(&self.text, a.max(b)))
                });
            if let Some((a, b)) = picked
                && self.text[a..b] == find.query
            {
                self.text.replace_range(a..b, &find.replace);
                self.place_cursor(&ctx, self.text_id(), a + find.replace.len());
                self.edited_at = ui.input(|i| i.time);
            }
            self.find_next(&ctx, false);
        } else if let Some(back) = next {
            self.find_next(&ctx, back);
        }
    }

    /// Окошко «Перейти к строке».
    fn goto_bar(&mut self, ui: &mut Ui) {
        let Some(mut text) = self.goto_input.clone() else {
            return;
        };
        let mut go = None;
        Frame::NONE
            .fill(PANEL)
            .inner_margin(Margin::symmetric(GAP_XL as i8, GAP_M as i8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Перейти к строке").small().color(MUTED));
                    let r = ui.add(
                        crate::editor::widgets::line(&mut text)
                            .id(egui::Id::unique("code-goto"))
                            .desired_width(80.0),
                    );
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        go = text.trim().parse::<usize>().ok();
                    }
                });
            });
        self.goto_input = Some(text);
        if let Some(line) = go {
            self.goto_input = None;
            self.go_line(line.max(1));
        }
    }

    /// Код: номера строк, текст с подсветкой, подсветка строки с ошибкой, подсказка.
    fn code(&mut self, ui: &mut Ui) {
        let id = self.text_id();
        let font = FontId::monospace(CODE_FONT);
        let row_h = ui.fonts_mut(|f| f.row_height(&font));
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            self.keys_before_text(ui, id);
        }
        let lines = self.text.split('\n').count().max(1);
        let digits = lines.to_string().len().max(2);
        let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter_w = digits as f32 * char_w + 2.0 * GAP_XL;
        self.find_bar(ui);
        self.goto_bar(ui);
        let found = self.found();
        let jump = self.jump.take();
        let mut scroll = egui::ScrollArea::both()
            .id_salt("code-scroll")
            .auto_shrink(false);
        if let Some((line, _)) = &jump {
            let line = *line;
            // Строку с ошибкой — в середину окна.
            let y = (line.saturating_sub(1) as f32 * row_h - ui.available_height() / 2.0).max(0.0);
            scroll = scroll.vertical_scroll_offset(y);
        }
        let problem_line = self.problem.as_ref().map_or(0, |p| p.line);
        let warn_lines: Vec<usize> = self.warnings.iter().map(|w| w.line).collect();
        let warn_ranges: Vec<std::ops::Range<usize>> =
            self.warnings.iter().map(|w| w.range.clone()).collect();
        // Что подсветить у курсора (по прошлому кадру): то же имя и пару блока.
        let cursor_byte = egui::TextEdit::load_state(ui.ctx(), id)
            .and_then(|s| s.cursor.char_range())
            .filter(|r| r.primary.index == r.secondary.index)
            .map(|r| byte_of(&self.text, r.primary.index.0));
        let (same, pair) = match cursor_byte.filter(|_| focused) {
            Some(at) => (
                luau_text::word_at(&self.text, at)
                    .map(|(w, _)| luau_text::same_words(&self.text, &w))
                    .filter(|v| v.len() > 1)
                    .unwrap_or_default(),
                luau_text::pair_at(&self.text, at),
            ),
            None => (Vec::new(), None),
        };
        // Что ждёт функция движка, в скобках которой курсор (ЛБ.4).
        let call = cursor_byte
            .filter(|_| focused)
            .and_then(|at| luau_help::call_at(&self.text, at));
        let mut hover_text = None;
        let mut edited = false;
        let mut cursor_after = None;
        let mut popup_at = None;
        let mut dropped: Option<(Snippet, usize)> = None;
        let mut text_resp = None;
        scroll.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (gutter, _) = ui.allocate_exact_size(
                    vec2(gutter_w, lines as f32 * row_h + 2.0 * GAP_L),
                    Sense::hover(),
                );
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
                    let job = highlight(buf.as_str(), &font);
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let output = egui::TextEdit::multiline(&mut self.text)
                    .id(id)
                    .code_editor()
                    .frame(Frame::NONE)
                    .margin(Margin::symmetric(GAP_L as i8, GAP_L as i8))
                    .desired_width(f32::INFINITY)
                    .desired_rows(lines.max(30))
                    .layouter(&mut layouter)
                    .show(ui);
                edited = output.response.changed();
                cursor_after = output.cursor_range;
                text_resp = Some(output.response.clone());
                // Слово из справочника отпустили над кодом: вставить там, где мышь (ЛК.5).
                if output.response.dnd_hover_payload::<Snippet>().is_some()
                    && let Some(pos) = ui.ctx().pointer_interact_pos()
                {
                    let c = output.galley.cursor_from_pos(pos - output.galley_pos);
                    let r = output.galley.pos_from_cursor(c);
                    let x = output.galley_pos.x + r.min.x;
                    ui.painter().vline(
                        x,
                        (output.galley_pos.y + r.min.y)..=(output.galley_pos.y + r.max.y),
                        Stroke::new(2.0, ACCENT),
                    );
                }
                if let Some(s) = output.response.dnd_release_payload::<Snippet>()
                    && let Some(pos) = ui.ctx().pointer_interact_pos()
                {
                    let c = output.galley.cursor_from_pos(pos - output.galley_pos);
                    dropped = Some(((*s).clone(), c.index.0));
                }
                let p = ui.painter();
                // Подсветка мест: прямоугольник куска текста (в одну строку).
                let galley = output.galley.clone();
                let origin = output.galley_pos;
                let text_now = self.text.clone();
                let rect_of = |r: &std::ops::Range<usize>| {
                    let a = text_now[..r.start.min(text_now.len())].chars().count();
                    let b = text_now[..r.end.min(text_now.len())].chars().count();
                    let ra = galley.pos_from_cursor(CCursor::new(a));
                    let rb = galley.pos_from_cursor(CCursor::new(b));
                    Rect::from_min_max(origin + ra.min.to_vec2(), origin + vec2(rb.max.x, ra.max.y))
                };
                for r in &found {
                    p.rect_filled(rect_of(r), 2, ACCENT.gamma_multiply(0.22));
                }
                for r in &same {
                    p.rect_filled(rect_of(r), 2, SELECT.gamma_multiply(0.22));
                }
                if let Some((a, b)) = &pair {
                    for r in [a, b] {
                        p.rect_stroke(
                            rect_of(r).expand(1.0),
                            2,
                            Stroke::new(LINE, ACCENT),
                            egui::StrokeKind::Outside,
                        );
                    }
                }
                for r in &warn_ranges {
                    zigzag(p, rect_of(r), WARN);
                }
                // Подсказка при наведении на слово.
                if let Some(pos) = output.response.hover_pos() {
                    let c = galley.cursor_from_pos(pos - origin);
                    let at = byte_of(&self.text, c.index.0);
                    hover_text = luau_text::hover(&self.text, at).or_else(|| {
                        self.warnings
                            .iter()
                            .find(|w| w.range.start <= at && at < w.range.end)
                            .map(|w| w.text.clone())
                    });
                }
                p.rect_filled(gutter, 0, PANEL);
                // Номера строк: по строкам раскладки (перенос выключен — строка = ряд).
                let mut line = 1;
                let mut new_line = true;
                let cur_line = self.at.0;
                for row in &output.galley.rows {
                    let y = output.galley_pos.y + row.pos.y;
                    if new_line {
                        let color = if line == problem_line {
                            BAD
                        } else if warn_lines.contains(&line) {
                            WARN
                        } else if line == cur_line {
                            TEXT
                        } else {
                            MUTED
                        };
                        p.text(
                            pos2(gutter.right() - GAP_XL, y + row_h / 2.0),
                            Align2::RIGHT_CENTER,
                            line.to_string(),
                            font.clone(),
                            color,
                        );
                        if line == problem_line {
                            let band = Rect::from_min_size(
                                pos2(gutter.left(), y),
                                vec2(ui.clip_rect().right() - gutter.left(), row_h),
                            );
                            p.rect_filled(band, 0, BAD.gamma_multiply(0.12));
                        }
                        line += 1;
                    }
                    new_line = row.ends_with_newline;
                }
                if let Some(range) = output.cursor_range
                    && focused
                {
                    let r = output.galley.pos_from_cursor(range.primary);
                    popup_at = Some(output.galley_pos + r.left_bottom().to_vec2());
                }
            });
        });
        if let Some((_, range)) = jump {
            self.select(ui.ctx(), id, range);
            ui.memory_mut(|m| m.request_focus(id));
        }
        // Меню правой кнопки по коду (КМ.5): правка текста, поиск, переход к строке.
        if let Some(r) = &text_resp {
            let mut want = None;
            let picked = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|st| st.cursor.char_range())
                .is_some_and(|r| !r.is_empty());
            menu::show(r, |m| {
                if let Some(cmd) = menu::text_items(m, picked, true) {
                    menu::text_cmd(m.ui().ctx(), id, cmd);
                }
                m.separator();
                if m.item("search", "Найти").key("Ctrl+F").clicked() {
                    want = Some(0);
                }
                if m.item("replace", "Заменить").key("Ctrl+H").clicked() {
                    want = Some(1);
                }
                if m.item("arrow-down-to-line", "Перейти к строке…")
                    .key("Ctrl+G")
                    .clicked()
                {
                    want = Some(2);
                }
            });
            match want {
                Some(0) => self.open_find(ui.ctx(), false),
                Some(1) => self.open_find(ui.ctx(), true),
                Some(2) => self.goto_input = Some(String::new()),
                _ => {}
            }
        }
        // Двойной щелчок в справочнике: у курсора (по прошлому кадру), иначе в конец.
        if let Some(s) = self.book_insert.take() {
            let at = egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|st| st.cursor.char_range())
                .map_or(self.text.chars().count(), |r| r.primary.index.0);
            dropped = Some((s, at));
        }
        if let Some((s, at)) = dropped {
            self.insert_snippet(ui.ctx(), id, &s, at);
            edited = true;
        }
        if let Some(text) = hover_text {
            egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                egui::Id::unique("code-hover"),
                egui::PopupAnchor::Pointer,
            )
            .show(|ui| {
                ui.set_max_width(360.0);
                ui.label(RichText::new(text).small());
            });
        }
        if edited {
            self.edited_at = ui.input(|i| i.time);
        }
        if let Some(range) = cursor_after {
            let at = byte_of(&self.text, range.primary.index.0);
            let before = &self.text[..at];
            let line = before.matches('\n').count() + 1;
            let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
            self.at = (line, col);
            if edited {
                self.popup = luau_text::data_complete(&self.text, at, &self.data)
                    .or_else(|| luau_text::complete(&self.text, at))
                    .or_else(|| luau_help::russian_complete(&self.text, at))
                    .or_else(|| luau_text::story_complete(&self.text, at, &self.story))
                    .map(|(at, _, items)| Popup { at, items, pick: 0 });
            } else if range.primary.index.0 != range.secondary.index.0 {
                self.popup = None;
            }
        }
        if !focused {
            self.popup = None;
        }
        if let (Some(popup), Some(at)) = (self.popup.clone(), popup_at) {
            self.popup_list(ui, id, &popup, at);
        } else if let (Some(call), Some(at)) = (call, popup_at) {
            call_card(ui, &call, at);
        }
    }

    /// Вставить слово справочника на место `at` (символы) и поставить курсор куда просит
    /// слово (в скобки функции).
    fn insert_snippet(&mut self, ctx: &egui::Context, id: egui::Id, s: &Snippet, at: usize) {
        let b = byte_of(&self.text, at);
        self.text.insert_str(b, &s.text);
        let caret: usize = s.text.chars().take(s.caret).map(char::len_utf8).sum();
        self.place_cursor(ctx, id, b + caret);
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// Клавиши, которые редактор забирает у поля: подсказка (стрелки, Enter, Tab, Esc),
    /// Tab — четыре пробела, Enter — новая строка с тем же отступом.
    fn keys_before_text(&mut self, ui: &Ui, id: egui::Id) {
        let ctx = ui.ctx().clone();
        let Some(state) = egui::TextEdit::load_state(&ctx, id) else {
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            return;
        };
        let k = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if let Some(popup) = self.popup.as_mut() {
            if k(Key::ArrowDown) {
                popup.pick = (popup.pick + 1) % popup.items.len();
            }
            if k(Key::ArrowUp) {
                popup.pick = (popup.pick + popup.items.len() - 1) % popup.items.len();
            }
            if k(Key::Escape) {
                self.popup = None;
                return;
            }
            if k(Key::Enter) || k(Key::Tab) {
                let popup = self.popup.take().unwrap_or_else(|| unreachable!());
                let at = byte_of(&self.text, range.primary.index.0);
                self.text
                    .replace_range(popup.at..at, &popup.items[popup.pick]);
                let end = popup.at + popup.items[popup.pick].len();
                self.place_cursor(ui.ctx(), id, end);
                self.edited_at = ui.input(|i| i.time);
            }
            return;
        }
        let one = range.primary.index.0 == range.secondary.index.0;
        let (sel_a, sel_b) = {
            let (a, b) = (range.primary.index.0, range.secondary.index.0);
            (byte_of(&self.text, a.min(b)), byte_of(&self.text, a.max(b)))
        };
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Slash)) {
            let (text, end) = luau_text::toggle_comment(&self.text, sel_a, sel_b);
            self.text = text;
            self.place_cursor(&ctx, id, end);
            self.edited_at = ui.input(|i| i.time);
            return;
        }
        // Скобки и кавычки закрываются сами; выделенное берётся в них.
        let typed = ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| {
                matches!(e, egui::Event::Text(t) if matches!(t.as_str(), "(" | "[" | "{" | "\"" | "'" | ")" | "]" | "}"))
            })?;
            match i.events.remove(at) {
                egui::Event::Text(t) => Some(t),
                _ => None,
            }
        });
        if let Some(t) = typed {
            self.type_pair(&ctx, id, &t, sel_a, sel_b);
            self.edited_at = ui.input(|i| i.time);
        }
        if one && k(Key::Tab) {
            let at = byte_of(&self.text, range.primary.index.0);
            self.text.insert_str(at, "    ");
            self.place_cursor(ui.ctx(), id, at + 4);
            self.edited_at = ui.input(|i| i.time);
        }
        if one && k(Key::Enter) {
            let at = byte_of(&self.text, range.primary.index.0);
            let line = self.text[line_start_of(&self.text, at)..at].to_owned();
            let indent = luau_text::next_indent(&line);
            let base: String = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let code = line.split("--").next().unwrap_or("").trim_end();
            let opens_block = code.ends_with("then")
                || code.ends_with("do")
                || (code.contains("function") && code.ends_with(')'));
            let rest_empty = self.text[at..]
                .split('\n')
                .next()
                .unwrap_or("")
                .trim()
                .is_empty();
            let insert = format!("\n{indent}");
            self.text.insert_str(at, &insert);
            // Новый блок без end: end ставится сам, курсор — внутрь блока.
            if opens_block && rest_empty && luau_text::needs_end(&self.text) {
                self.text
                    .insert_str(at + insert.len(), &format!("\n{base}end"));
            }
            self.place_cursor(&ctx, id, at + insert.len());
            self.edited_at = ui.input(|i| i.time);
        }
    }

    /// Набрали скобку или кавычку.
    fn type_pair(&mut self, ctx: &egui::Context, id: egui::Id, t: &str, a: usize, b: usize) {
        let close = match t {
            "(" => Some(")"),
            "[" => Some("]"),
            "{" => Some("}"),
            "\"" | "'" => Some(t),
            _ => None,
        };
        let next = self.text[b..].chars().next();
        // Закрывающая, а следом уже такая же: просто шагнуть через неё.
        if a == b
            && next.is_some_and(|c| c.to_string() == t)
            && (close.is_none() || close == Some(t))
        {
            self.place_cursor(ctx, id, b + t.len());
            return;
        }
        match close {
            Some(c) if a != b => {
                let inner = self.text[a..b].to_owned();
                self.text.replace_range(a..b, &format!("{t}{inner}{c}"));
                self.select(ctx, id, a + t.len()..b + t.len());
            }
            // Пара только перед пробелом, концом строки или закрывающей.
            Some(c) if next.is_none_or(|n| n.is_whitespace() || ")]},".contains(n)) => {
                self.text.insert_str(a, &format!("{t}{c}"));
                self.place_cursor(ctx, id, a + t.len());
            }
            _ => {
                self.text.replace_range(a..b, t);
                self.place_cursor(ctx, id, a + t.len());
            }
        }
    }

    /// Поставить курсор на байт `at`.
    fn place_cursor(&self, ctx: &egui::Context, id: egui::Id, at: usize) {
        self.select(ctx, id, at..at);
    }

    /// Выделить кусок (байты).
    fn select(&self, ctx: &egui::Context, id: egui::Id, r: std::ops::Range<usize>) {
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        let chars = |b: usize| CCursor::new(self.text[..b.min(self.text.len())].chars().count());
        state
            .cursor
            .set_char_range(Some(CCursorRange::two(chars(r.start), chars(r.end))));
        state.store(ctx, id);
    }

    /// Список подсказки под курсором; щелчок выбирает.
    fn popup_list(&mut self, ui: &Ui, id: egui::Id, popup: &Popup, at: egui::Pos2) {
        let mut chosen = None;
        // Чья подсказка: слово перед точкой (`scene.` → функции `scene`).
        let base = self
            .text
            .get(..popup.at)
            .and_then(|b| b.strip_suffix('.'))
            .and_then(|b| {
                b.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
            });
        egui::Area::new(egui::Id::unique("code-popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(at + vec2(0.0, GAP_S))
            .show(ui.ctx(), |ui| {
                Frame::NONE
                    .fill(RAISED)
                    .stroke(Stroke::new(LINE, BORDER_STRONG))
                    .corner_radius(RADIUS_S)
                    .inner_margin(Margin::same(GAP_S as i8))
                    .show(ui, |ui| {
                        ui.set_min_width(200.0);
                        for (i, name) in popup.items.iter().enumerate() {
                            // `scene.open` из поиска по-русски — описание по полному имени.
                            let about = luau_text::about_of(base, name.as_str())
                                .or_else(|| {
                                    reyvec_app::for_editor::catalog::find(name).map(|c| c.about)
                                })
                                .unwrap_or("");
                            let picked = i == popup.pick;
                            let text = RichText::new(name.as_str()).monospace().color(if picked {
                                Color32::WHITE
                            } else {
                                TEXT
                            });
                            let r = ui.add(
                                egui::Button::new(text)
                                    .fill(if picked {
                                        SELECT_BG
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(Stroke::NONE)
                                    .min_size(vec2(ui.available_width(), 0.0)),
                            );
                            if picked && !about.is_empty() {
                                ui.label(RichText::new(about).small().color(MUTED));
                            }
                            if r.clicked() {
                                chosen = Some(i);
                            }
                        }
                    });
            });
        if let Some(i) = chosen
            && let Some(state) = egui::TextEdit::load_state(ui.ctx(), id)
            && let Some(range) = state.cursor.char_range()
        {
            let at = byte_of(&self.text, range.primary.index.0);
            self.text.replace_range(popup.at..at, &popup.items[i]);
            self.place_cursor(ui.ctx(), id, popup.at + popup.items[i].len());
            self.popup = None;
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    /// «Сохранить правки в скрипте?»
    fn close_dialog(&mut self, ctx: &egui::Context) {
        if !self.asking_close {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("code-close")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new("Сохранить правки?")
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_M);
            ui.label(
                RichText::new(format!(
                    "В скрипте {} есть несохранённые правки. Без сохранения они пропадут.",
                    self.name()
                ))
                .color(TEXT_DIM),
            );
            ui.add_space(GAP_XL);
            ui.horizontal(|ui| {
                let save =
                    egui::Button::new(RichText::new("Сохранить").color(ON_ACCENT)).fill(ACCENT);
                if ui.add(save).clicked() {
                    self.asking_close = false;
                    if self.save().is_ok() {
                        self.out.push(CodeOut::Close);
                    }
                }
                if ui.button("Не сохранять").clicked() {
                    self.asking_close = false;
                    self.out.push(CodeOut::Close);
                }
                if ui.button("Отмена").clicked() {
                    self.asking_close = false;
                }
            });
        });
        if modal.should_close() {
            self.asking_close = false;
        }
    }
}

/// « в строке N» для сообщения (пусто, если строка не известна).
fn line_note(p: &Problem) -> String {
    if p.line > 0 {
        format!(" в строке {}", p.line)
    } else {
        String::new()
    }
}

/// Вид настройки поведения по-русски.
fn kind_word(kind: &str) -> &'static str {
    match kind {
        "seconds" => "секунды",
        "number" => "число",
        "flag" => "да/нет",
        "thing" => "предмет",
        "sound" => "звук",
        _ => "текст",
    }
}

/// Карточка под курсором: `scene.open(name, fast?)`, набираемый аргумент выделен (ЛБ.4).
fn call_card(ui: &Ui, call: &luau_help::Call, at: egui::Pos2) {
    egui::Area::new(egui::Id::unique("code-call"))
        .order(egui::Order::Foreground)
        .fixed_pos(at + vec2(0.0, GAP_S))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(RAISED)
                .stroke(Stroke::new(LINE, BORDER_STRONG))
                .corner_radius(RADIUS_S)
                .inner_margin(Margin::same(GAP_S as i8))
                .show(ui, |ui| {
                    ui.set_max_width(380.0);
                    let mono = FontId::monospace(FONT_MONO);
                    let mut job = LayoutJob::default();
                    let mut put = |s: &str, color: Color32| {
                        job.append(s, 0.0, TextFormat::simple(mono.clone(), color));
                    };
                    put(&call.name, SELECT);
                    put("(", TEXT_DIM);
                    for (i, a) in call.args.iter().enumerate() {
                        if i > 0 {
                            put(", ", TEXT_DIM);
                        }
                        put(a, if i == call.arg { Color32::WHITE } else { MUTED });
                    }
                    put(")", TEXT_DIM);
                    ui.label(job);
                    ui.label(RichText::new(call.title).small().color(TEXT));
                    ui.add(egui::Label::new(RichText::new(call.about).small().color(MUTED)).wrap());
                });
        });
}

/// Цвет предупреждения (похоже на опечатку).
const WARN: Color32 = FILE_SOUND;

/// Волнистая черта под куском текста.
fn zigzag(p: &egui::Painter, r: Rect, color: Color32) {
    let y = r.bottom() - 1.0;
    let step = 3.0;
    let mut x = r.left();
    let mut up = true;
    let mut points = vec![pos2(x, y)];
    while x < r.right() {
        x = (x + step).min(r.right());
        points.push(pos2(x, if up { y - 2.0 } else { y }));
        up = !up;
    }
    p.add(egui::Shape::line(points, Stroke::new(LINE, color)));
}

/// Цвет куска кода.
fn color_of(tok: Tok) -> Color32 {
    match tok {
        Tok::Keyword => KIND_SCRIPT,
        Tok::Literal | Tok::Number => FILE_SHAPE,
        Tok::Str => GOOD,
        Tok::Comment => MUTED,
        Tok::Known => KIND_PLAYER,
        Tok::Field => TEXT_DIM,
        Tok::FnName => ACCENT,
        Tok::Ident | Tok::Space => TEXT,
        Tok::Punct => TEXT_DIM,
    }
}

/// Раскладка текста с подсветкой.
fn highlight(text: &str, font: &FontId) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_owned(),
        wrap: egui::text::TextWrapping {
            max_width: f32::INFINITY,
            ..Default::default()
        },
        ..Default::default()
    };
    for (range, tok) in luau_tree::tokens(text) {
        job.sections.push(egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: egui::text::ByteIndex(range.start)..egui::text::ByteIndex(range.end),
            format: TextFormat::simple(font.clone(), color_of(tok)),
        });
    }
    job
}

/// Байт, на котором стоит символ номер `chars`.
fn byte_of(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// Начало строки `line` (с 1), байт.
fn line_start(text: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    text.match_indices('\n')
        .nth(line - 2)
        .map_or(text.len(), |(i, _)| i + 1)
}

/// Начало строки, в которой стоит байт `at`.
fn line_start_of(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ЛК.5: «Где используется» называет предметы уровня, у которых стоит поведение.
    #[test]
    fn holders_are_named_by_scene() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes");
        let names = holders_in(
            &root.join("logic-room.rscene"),
            &root.join("scripts/trap.luau"),
        );
        assert_eq!(names, vec!["плитка ловушки"]);
        let three = holders_in(
            &root.join("logic-room.rscene"),
            &root.join("scripts/props-demo.luau"),
        );
        assert_eq!(three.len(), 3, "{three:?}");
    }
    use egui::{Event, Pos2};

    fn frame(
        ctx: &egui::Context,
        ed: &mut CodeEditor,
        t: &mut f64,
        events: Vec<Event>,
    ) -> Vec<CodeOut> {
        *t += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 800.0))),
            time: Some(*t),
            events,
            ..Default::default()
        };
        let mut outs = Vec::new();
        let mut out = ctx.run_ui(input, |ui| outs = ed.draw(ui));
        out.textures_delta.clear();
        outs
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        super::super::theme::apply(&ctx);
        ctx
    }

    /// ЛК.5: слово справочника вставляется двойным щелчком у курсора и бросается мышью
    /// туда, где её отпустили; у функции курсор встаёт в скобки.
    #[test]
    fn book_words_are_inserted_and_dropped() {
        let dir = std::env::temp_dir().join(format!("reyvec-book-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("дверь.luau");
        std::fs::write(&file, "function update(me, hero, dt)\nend\n").unwrap();
        let ctx = ctx();
        let mut ed = CodeEditor::open(&file, Some(&dir)).unwrap();
        let mut t = 0.0;
        frame(&ctx, &mut ed, &mut t, vec![]);
        let end_line = ed.text.find("end").unwrap();
        ed.place_cursor(&ctx, ed.text_id(), end_line);
        let open = luau_text::funcs_of("scene")
            .unwrap()
            .iter()
            .find(|f| f.name == "open")
            .unwrap();
        ed.book_insert = Some(Snippet::of("scene", open, true));
        frame(&ctx, &mut ed, &mut t, vec![]);
        assert!(ed.text.contains("scene.open()end"), "{}", ed.text);
        let caret = egui::TextEdit::load_state(&ctx, ed.text_id())
            .and_then(|s| s.cursor.char_range())
            .unwrap()
            .primary
            .index
            .0;
        let before: String = ed.text.chars().take(caret).collect();
        assert!(
            before.ends_with("scene.open("),
            "курсор в скобках: {before}"
        );
        // Бросить «me.x» мышью в начало первой строки.
        let x = luau_text::ME.iter().find(|c| c.name == "x").unwrap();
        egui::DragAndDrop::set_payload(&ctx, Snippet::of("me", x, false));
        let first = ed.text.clone();
        for p in [pos2(200.0, 100.0), pos2(60.0, 58.0)] {
            frame(&ctx, &mut ed, &mut t, vec![Event::PointerMoved(p)]);
            egui::DragAndDrop::set_payload(&ctx, Snippet::of("me", x, false));
        }
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![Event::PointerButton {
                pos: pos2(60.0, 58.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_ne!(ed.text, first, "слово брошено в код");
        assert!(ed.text.contains("me.x"), "{}", ed.text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ЛК.6: «Кратко» собирается по тексту и пересобирается после правки.
    #[test]
    fn console_keeps_each_game_error_once() {
        let dir = std::env::temp_dir().join(format!("reyvec-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.luau");
        std::fs::write(&path, "function on_touch(me)\n    me.hide()\nend\n").unwrap();
        let mut c = CodeEditor::open(&path, None).unwrap();
        let e = vec!["a.luau:2: attempt to call nil".to_owned()];
        c.set_game_errors(&e);
        c.set_game_errors(&e);
        assert_eq!(
            c.game_errors.len(),
            1,
            "подпись висит много кадров — ошибка одна"
        );
        assert!(!c.console_open, "консоль свёрнута, пока не открыли");
        c.show_console(ConsoleTab::Game, true);
        let ctx = ctx();
        let mut t = 0.0;
        for _ in 0..3 {
            frame(&ctx, &mut c, &mut t, vec![]);
        }
        assert!(c.console_open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// «Правила» у скрипта на коде (Ил.6б3): карточка «Собрано кодом» с обработчиками,
    /// «Открыть код» возвращает к тексту.
    #[test]
    fn rules_of_a_code_script_lead_to_the_code() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ctx = ctx();
        let mut ed = CodeEditor::open(&root.join("scenes/scripts/trap.luau"), None).unwrap();
        ed.rules = true;
        let mut t = 0.0;
        frame(&ctx, &mut ed, &mut t, vec![]);
        let titles: Vec<String> = luau_brief::brief(&ed.text)
            .into_iter()
            .filter(|b| b.engine)
            .map(|b| b.title)
            .collect();
        assert!(titles.iter().any(|t| t.contains("коснул")), "{titles:?}");
        assert!(ed.rules, "карточка видна, пока не нажали");
    }

    #[test]
    fn brief_view_follows_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let ctx = ctx();
        let mut ed = CodeEditor::open(&root.join("scenes/scripts/trap.luau"), None).unwrap();
        ed.brief = true;
        let mut t = 0.0;
        frame(&ctx, &mut ed, &mut t, vec![]);
        let n = |ed: &CodeEditor| ed.brief_cache.as_ref().map(|(_, b)| b.len());
        assert_eq!(n(&ed), Some(2));
        ed.text
            .push_str("\nfunction on_signal(me, name)\n    wait(1)\nend\n");
        frame(&ctx, &mut ed, &mut t, vec![]);
        assert_eq!(n(&ed), Some(3));
        assert!(ed.brief, "«Кратко» не выключается само");
    }

    /// Скрипт поменяли в другом месте: без своих правок он подхватывается, со своими —
    /// не перезаписывается молча, а «Оставить моё» разрешает запись.
    #[test]
    fn script_changed_elsewhere_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("reyvec-code-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.luau");
        std::fs::write(&file, "-- 1\n").unwrap();
        let mut ed = CodeEditor::open(&file, Some(&dir)).unwrap();
        std::fs::write(&file, "-- 2\n").unwrap();
        if let Some(t) = ed.disk.check(&file, &ed.saved, ed.dirty()) {
            ed.take_disk(t);
        }
        assert_eq!(ed.text, "-- 2\n", "без своих правок — новый текст");
        ed.text.push_str("-- моё\n");
        std::fs::write(&file, "-- 3\n").unwrap();
        assert!(ed.save().is_err(), "файл поменяли — молча не пишем");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "-- 3\n");
        assert!(ed.disk.other.is_some(), "видна плашка");
        ed.saved = ed.disk.other.take().unwrap(); // «Оставить моё»
        ed.save().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "-- 2\n-- моё\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Поиск по-русски (ЛБ.4): «откр» и Enter — в коде `scene.open`.
    #[test]
    fn russian_search_inserts_engine_name() {
        let dir = std::env::temp_dir().join(format!("reyvec-code-ru-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("дверь.luau");
        std::fs::write(&file, "function update(me, hero, dt)\n    ").unwrap();
        let ctx = ctx();
        let mut ed = CodeEditor::open(&file, Some(&dir)).unwrap();
        let mut t = 0.0;
        ctx.memory_mut(|m| m.request_focus(ed.text_id()));
        frame(&ctx, &mut ed, &mut t, vec![]);
        let end = ed.text.len();
        ed.place_cursor(&ctx, ed.text_id(), end);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("откр".into())]);
        let items = ed
            .popup
            .as_ref()
            .map(|p| p.items.clone())
            .unwrap_or_default();
        let i = items.iter().position(|n| n == "scene.open");
        assert!(i.is_some(), "{items:?}");
        if let Some(p) = ed.popup.as_mut() {
            p.pick = i.unwrap_or(0);
        }
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        assert!(ed.text.ends_with("    scene.open"), "{:?}", ed.text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Набор кода: ошибка видна через долю секунды и с номером строки, подсказка после
    /// «me.» вставляет поле, Enter держит отступ, Ctrl+S пишет файл, Esc с правками
    /// спрашивает, без правок закрывает.
    #[test]
    fn type_check_complete_save_and_close() {
        let dir = std::env::temp_dir().join(format!("reyvec-code-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("жук.luau");
        std::fs::write(&file, "function update(me, hero, dt)\n    if me.alive then").unwrap();
        let ctx = ctx();
        let mut ed = CodeEditor::open(&file, Some(&dir)).unwrap();
        let mut t = 0.0;
        frame(&ctx, &mut ed, &mut t, vec![]);
        // Нет «end»: Luau находит ошибку сразу при открытии.
        assert!(ed.problem.is_some(), "незакрытый if — ошибка");
        // Список функций файла (ЛБ.1): update — её зовёт движок; щелчок ведёт к строке.
        assert_eq!(ed.outline.len(), 1);
        assert!(ed.outline[0].engine && ed.outline[0].name == "update");
        // Курсор в конец, Enter: новая строка с отступом на шаг больше.
        ctx.memory_mut(|m| m.request_focus(ed.text_id()));
        let end = ed.text.len();
        frame(&ctx, &mut ed, &mut t, vec![]);
        ed.place_cursor(&ctx, ed.text_id(), end);
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        // Новый if без end: end ставится сам, курсор внутри блока.
        assert!(
            ed.text.ends_with("then\n        \n    end"),
            "{:?}",
            ed.text
        );
        // «me.mo» — подсказки «move» и «move_y» (летун, Дм.3), Enter вставляет первую.
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("me.mo".into())]);
        assert_eq!(
            ed.popup.as_ref().map(|p| p.items.clone()),
            Some(vec!["move".to_owned(), "move_y".to_owned()])
        );
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        assert!(ed.text.ends_with("me.move\n    end"), "{:?}", ed.text);
        assert!(ed.popup.is_none());
        frame(&ctx, &mut ed, &mut t, vec![Event::Text(" = 1".into())]);
        let end = ed.text.len();
        ed.place_cursor(&ctx, ed.text_id(), end);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("\nend".into())]);
        // Проверка ждёт, пока перестанут печатать.
        for _ in 0..10 {
            frame(&ctx, &mut ed, &mut t, vec![]);
        }
        assert_eq!(ed.problem, None, "{:?}\n{}", ed.problem, ed.text);
        assert!(ed.dirty());
        // Esc с правками — вопрос, а не закрытие.
        ctx.memory_mut(|m| m.surrender_focus(ed.text_id()));
        let out = frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert!(ed.asking_close && !out.iter().any(|o| matches!(o, CodeOut::Close)));
        ed.asking_close = false;
        let out = frame(&ctx, &mut ed, &mut t, vec![key(Key::S, Modifiers::COMMAND)]);
        assert!(out.iter().any(|o| matches!(o, CodeOut::Saved)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ed.text);
        let out = frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert!(out.iter().any(|o| matches!(o, CodeOut::Close)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Скобки закрываются сами, Ctrl+/ комментирует строку, Ctrl+H меняет все, Ctrl+G
    /// ставит курсор на строку, опечатка в поле видна предупреждением.
    #[test]
    fn pairs_comment_find_goto_and_warnings() {
        let dir = std::env::temp_dir().join(format!("reyvec-code2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("монета.luau");
        std::fs::write(&file, "function update(me, hero, dt)\n    me.y = 1\nend\n").unwrap();
        let ctx = ctx();
        let mut ed = CodeEditor::open(&file, Some(&dir)).unwrap();
        let mut t = 0.0;
        let id = ed.text_id();
        frame(&ctx, &mut ed, &mut t, vec![]);
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&ctx, &mut ed, &mut t, vec![]);
        // В конец второй строки: «print(» даёт «print()», курсор внутри.
        let at = ed.text.find(" = 1").unwrap() + 4;
        ed.place_cursor(&ctx, id, at);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text(" print".into())]);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("(".into())]);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("me.mvoe".into())]);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text(")".into())]);
        assert!(
            ed.text.contains("me.y = 1 print(me.mvoe)\n"),
            "{:?}",
            ed.text
        );
        for _ in 0..10 {
            frame(&ctx, &mut ed, &mut t, vec![]);
        }
        assert_eq!(ed.problem, None);
        assert_eq!(ed.warnings.len(), 1);
        assert!(ed.warnings[0].text.contains("move"), "{:?}", ed.warnings);
        // Ctrl+/ — строка закомментирована, ещё раз — обратно.
        let before = ed.text.clone();
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Slash, Modifiers::COMMAND)],
        );
        assert!(ed.text.contains("    -- me.y = 1"), "{:?}", ed.text);
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Slash, Modifiers::COMMAND)],
        );
        assert_eq!(ed.text, before);
        // Ctrl+H: «mvoe» на «move» везде.
        frame(&ctx, &mut ed, &mut t, vec![key(Key::H, Modifiers::COMMAND)]);
        let f = ed.find.as_mut().unwrap();
        assert!(f.replacing);
        f.query = "mvoe".into();
        f.replace = "move".into();
        assert_eq!(ed.found().len(), 1);
        ed.text = ed.text.replace("mvoe", "move");
        for _ in 0..10 {
            frame(&ctx, &mut ed, &mut t, vec![]);
        }
        assert!(ed.warnings.is_empty());
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert!(
            ed.find.is_none() && !ed.asking_close,
            "Esc закрывает поиск, а не скрипт"
        );
        // Ctrl+G 3 Enter — курсор в начале третьей строки.
        frame(&ctx, &mut ed, &mut t, vec![key(Key::G, Modifiers::COMMAND)]);
        frame(&ctx, &mut ed, &mut t, vec![]);
        frame(&ctx, &mut ed, &mut t, vec![Event::Text("3".into())]);
        frame(
            &ctx,
            &mut ed,
            &mut t,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        frame(&ctx, &mut ed, &mut t, vec![]);
        frame(&ctx, &mut ed, &mut t, vec![]);
        assert!(ed.goto_input.is_none());
        assert_eq!(ed.at.0, 3, "курсор на третьей строке");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lines_and_bytes() {
        let t = "аб\nв\nгд";
        assert_eq!(byte_of(t, 2), 4);
        assert_eq!(byte_of(t, 100), t.len());
        assert_eq!(line_start(t, 1), 0);
        assert_eq!(line_start(t, 2), 5);
        assert_eq!(line_start(t, 3), 8);
        assert_eq!(line_start_of(t, 7), 5);
    }
}
