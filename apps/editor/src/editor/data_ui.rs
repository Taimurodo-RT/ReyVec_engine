//! Вкладка «Данные» (Д.1, docs/game-data.md): таблицы данных игры, как CastleDB у Dead
//! Cells. Слева — дерево таблиц папки `data/` с поиском, посередине — открытая таблица
//! листом (строки и столбцы) или карточкой одной строки, справа — столбцы таблицы и
//! настройка выбранного столбца, ниже — ошибки таблицы.
//!
//! Правки сохраняются сами через секунду. Ctrl+Z / Ctrl+Y вне поля — шаг назад и вперёд
//! (буквы одного поля подряд — один шаг).

mod bulk;
pub(super) mod cells;
mod columns;
mod files;
mod formula;
mod order;
mod paste;
mod uses;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, Frame, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, UiBuilder,
    vec2,
};
use reyvec_data::{Data, Kind, Problem, Row, StoryKind, Table, Value, valid_id, write_table};

use super::history::Steps;
use super::link::{At, Link};
use super::menu;
use super::theme::*;

/// Образец новой таблицы (Д.11): «+ таблица» → «Еда», «Оружие»… Виды блоков (Бл.2)
/// ложатся в `data/bloki/`.
struct Obrazec {
    title: &'static str,
    hint: &'static str,
    /// Имя в коде новой таблицы (если занято — `_2`, `_3`…).
    id: &'static str,
    /// Папка внутри `data/`: `""` или `"bloki/"`.
    folder: &'static str,
    text: &'static str,
}

const OBRAZCY: &[Obrazec] = &[
    Obrazec {
        title: "Предметы",
        hint: "Ключи, оружие, награды, умения: их берёт деталь «item» уровня",
        id: "predmety",
        folder: "",
        text: include_str!("data_ui/obrazcy/predmety.rtable"),
    },
    Obrazec {
        title: "Еда",
        hint: "Лечит, сытость, цена, значок",
        id: "eda",
        folder: "",
        text: include_str!("data_ui/obrazcy/eda.rtable"),
    },
    Obrazec {
        title: "Оружие",
        hint: "Урон, ударов в секунду, дальность, вид, цена",
        id: "oruzhie",
        folder: "",
        text: include_str!("data_ui/obrazcy/oruzhie.rtable"),
    },
    Obrazec {
        title: "Враги",
        hint: "Здоровье, урон, скорость, поведение, добыча, опыт",
        id: "vragi",
        folder: "",
        text: include_str!("data_ui/obrazcy/vragi.rtable"),
    },
    Obrazec {
        title: "Добыча",
        hint: "Наборы предметов с шансом выпасть",
        id: "dobycha",
        folder: "",
        text: include_str!("data_ui/obrazcy/dobycha.rtable"),
    },
    Obrazec {
        title: "Здоровье и защита",
        hint: "Здоровье, броня, стойкость к огню и яду, что при смерти",
        id: "zdorovie",
        folder: "bloki/",
        text: include_str!("data_ui/obrazcy/blok-zdorovie.rtable"),
    },
    Obrazec {
        title: "Бой",
        hint: "Оружие, дальность, перезарядка, умения",
        id: "boy",
        folder: "bloki/",
        text: include_str!("data_ui/obrazcy/blok-boy.rtable"),
    },
    Obrazec {
        title: "Инвентарь",
        hint: "Что с собой, в руках, надето, деньги",
        id: "inventar",
        folder: "bloki/",
        text: include_str!("data_ui/obrazcy/blok-inventar.rtable"),
    },
    Obrazec {
        title: "Рост",
        hint: "Уровень, опыт, формула опыта до следующего уровня",
        id: "rost",
        folder: "bloki/",
        text: include_str!("data_ui/obrazcy/blok-rost.rtable"),
    },
];

/// Ширина левой и правой панелей.
const SIDEBAR: f32 = 260.0;
const RIGHTBAR: f32 = 320.0;
/// Через сколько секунд после правки сохранять.
const AUTOSAVE_S: f64 = 1.0;
/// Сколько шагов отмены помнить у таблицы.
const UNDO_LIMIT: usize = 100;

/// Что вкладка просит у редактора: общий разъём вкладок (К.2, `tool.rs`).
pub(crate) use super::tool::Request as DataOut;

/// Как показана таблица.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Sheet,
    Card,
}

/// Состояние вкладки «Данные».
pub(crate) struct DataUi {
    /// Папка `data/` проекта.
    dir: Option<PathBuf>,
    loaded_for: Option<PathBuf>,
    data: Data,
    problems: Vec<Problem>,
    /// Открытая таблица.
    open: Option<String>,
    view: View,
    /// Строка карточки.
    row: usize,
    /// Столбец, который настраивают справа.
    column: Option<usize>,
    /// Сортировка и поиск в листе (Д.4): только вид, файл не меняют.
    sheet: order::SheetView,
    /// Сколько строк листа нарисовано в прошлом кадре (Д.8: только видимые).
    drawn: usize,
    /// Полоса «Задать поле» для выбранных строк (Д.10).
    bulk: bulk::Bulk,
    dirty: BTreeSet<String>,
    last_edit: f64,
    filter: String,
    out: Vec<DataOut>,
    /// Отмена: таблица → её история правок с подписями (К.3б).
    steps: BTreeMap<String, Steps<Table>>,
    /// Время кадра (для автосохранения после отмены из меню).
    now: f64,
    /// Таблица после прошлой правки и поле, в котором печатают (см. `track`).
    shadow: Option<(String, Table)>,
    edit_focus: Option<Id>,
    /// Окно «Удалить таблицу?».
    deleting: Option<String>,
    /// Окно «Удалить строки?» (Д.6): таблица и строки, которые где-то используют.
    deleting_rows: Option<(String, Vec<String>)>,
    /// Имена из сюжета для полей «из сюжета» (Д.2) и когда их читали.
    story: StoryNames,
    story_at: f64,
    /// Следит за `data/`: таблицы могли поменять в другой вкладке или программе (К.1б).
    watch: super::disk::FolderWatch,
    /// Папку поменяли в другом месте, а здесь есть незаписанные правки: видна плашка,
    /// запись ждёт выбора.
    conflict: bool,
}

/// Имена сюжета проекта: персонажи, диалоги, задания, переменные. Здесь же файлы
/// проекта для ячеек «файл проекта» (Д.5): без папки проекта они не проверяются.
#[derive(Default)]
pub(super) struct StoryNames {
    pub characters: Vec<String>,
    pub dialogs: Vec<String>,
    pub quests: Vec<String>,
    pub vars: Vec<String>,
    /// Папка проекта и её файлы путями от неё (`files::scan`).
    pub project: Option<PathBuf>,
    pub files: Vec<String>,
    /// Таблицы, строки и поля для ячеек «условие Luau» (Д.9): подсказки и опечатки.
    pub data: super::luau_text::DataNames,
    /// Где строки таблиц используются вне таблиц: скрипты, персонажи (Д.6).
    uses: uses::Uses,
}

impl StoryNames {
    /// Имена сюжета, файлы проекта, имена таблиц `data` и где строки используются.
    fn load(project: Option<&Path>, data: &Data) -> Self {
        let root = files::root_of(project);
        let story = match project.map(|p| p.join("story")).filter(|d| d.is_dir()) {
            Some(dir) => reyvec_story::Story::load_dir(&dir).0,
            None => reyvec_story::Story::default(),
        };
        let mut names = Self::of(&story);
        names.files = root.as_deref().map(files::scan).unwrap_or_default();
        names.data = formula::names_of(data);
        names.uses = uses::build(root.as_deref(), &names.files, data, &story);
        names.project = root;
        names
    }

    /// Имена из уже прочитанного сюжета.
    pub(super) fn of(story: &reyvec_story::Story) -> Self {
        Self {
            characters: story.characters.keys().cloned().collect(),
            dialogs: story.dialogs.keys().cloned().collect(),
            quests: story.quests.keys().cloned().collect(),
            vars: story.vars.keys().cloned().collect(),
            project: None,
            files: Vec::new(),
            data: Default::default(),
            uses: Default::default(),
        }
    }

    pub fn get(&self, k: StoryKind) -> &[String] {
        match k {
            StoryKind::Character => &self.characters,
            StoryKind::Dialog => &self.dialogs,
            StoryKind::Quest => &self.quests,
            StoryKind::Var => &self.vars,
        }
    }

    /// В проекте нет сюжета (файлы проекта не в счёт).
    fn is_empty(&self) -> bool {
        self.characters.is_empty()
            && self.dialogs.is_empty()
            && self.quests.is_empty()
            && self.vars.is_empty()
    }
}

/// Значения «из сюжета», которых в сюжете нет (Д.2; пустой сюжет не проверяется), и
/// «файл проекта», которого нет (Д.5).
fn story_problems(data: &Data, names: &StoryNames) -> Vec<Problem> {
    fn walk(
        file: &str,
        at: &str,
        cols: &[reyvec_data::Column],
        values: &BTreeMap<String, Value>,
        names: &StoryNames,
        out: &mut Vec<Problem>,
    ) {
        for c in cols {
            match (&c.kind, values.get(&c.id)) {
                (Kind::Story(k), Some(Value::Text(t)))
                    if !t.is_empty() && !names.is_empty() && !names.get(*k).contains(t) =>
                {
                    out.push(Problem::error(
                        file,
                        &format!("{at}.{}", c.id),
                        format!("в сюжете нет имени «{t}»"),
                    ));
                }
                (Kind::Code, Some(Value::Text(t))) => {
                    if let Some(p) = formula::problem(t, &names.data) {
                        out.push(Problem::error(file, &format!("{at}.{}", c.id), p));
                    }
                }
                (Kind::Asset, Some(Value::Text(t))) => {
                    if let Some(p) = files::problem(names.project.as_deref(), t) {
                        out.push(Problem::error(file, &format!("{at}.{}", c.id), p));
                    }
                }
                (Kind::List(inner), Some(Value::List(items))) => {
                    for (i, item) in items.iter().enumerate() {
                        walk(
                            file,
                            &format!("{at}.{}.{}", c.id, i + 1),
                            inner,
                            item,
                            names,
                            out,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for (id, t) in &data.tables {
        let file = data.file(id);
        for r in &t.rows {
            walk(&file, &r.id, &t.columns, &r.values, names, &mut out);
        }
    }
    out
}

impl Default for DataUi {
    fn default() -> Self {
        Self {
            dir: None,
            loaded_for: None,
            data: Data::default(),
            problems: Vec::new(),
            open: None,
            view: View::Sheet,
            row: 0,
            column: None,
            sheet: order::SheetView::default(),
            drawn: 0,
            bulk: bulk::Bulk::default(),
            dirty: BTreeSet::new(),
            last_edit: 0.0,
            filter: String::new(),
            out: Vec::new(),
            steps: BTreeMap::new(),
            now: 0.0,
            shadow: None,
            edit_focus: None,
            deleting: None,
            deleting_rows: None,
            story: StoryNames::default(),
            story_at: f64::NEG_INFINITY,
            watch: super::disk::FolderWatch::default(),
            conflict: false,
        }
    }
}

impl DataUi {
    /// Проект поменялся: перечитать `data/`.
    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let project = project.map(Path::to_path_buf);
        if project == self.loaded_for {
            return;
        }
        self.save_dirty();
        self.loaded_for = project.clone();
        self.dir = project.map(|p| p.join("data"));
        self.reload();
    }

    pub(crate) fn reload(&mut self) {
        let Some(dir) = self.dir.clone() else {
            self.data = Data::default();
            self.problems.clear();
            return;
        };
        let (data, mut problems) = Data::load_dir(&dir);
        self.data = data;
        self.story = StoryNames::load(self.loaded_for.as_deref(), &self.data);
        problems.extend(story_problems(&self.data, &self.story));
        self.problems = problems;
        self.dirty.clear();
        self.shadow = None;
        self.conflict = false;
        self.rewatch();
        if self
            .open
            .as_ref()
            .is_none_or(|t| !self.data.tables.contains_key(t))
        {
            self.open = self.data.tables.keys().next().cloned();
        }
    }

    /// Открыть таблицу по пути файла (двойной щелчок в «Ассетах»).
    pub(crate) fn open_path(&mut self, path: &Path) {
        if self.dir.is_none() {
            return;
        }
        self.save_dirty();
        self.reload();
        let rel = self
            .dir
            .as_ref()
            .and_then(|d| path.strip_prefix(d).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        if let Some(id) = rel.and_then(|r| {
            self.data
                .files
                .iter()
                .find(|(_, f)| **f == r)
                .map(|(id, _)| id.clone())
        }) {
            self.show(&id);
        }
    }

    /// Открытая таблица — ссылкой (К.4).
    pub(crate) fn here(&self) -> Option<Link> {
        let (dir, id) = (self.dir.as_ref()?, self.open.as_ref()?);
        Some(Link::file(dir.join(self.data.files.get(id)?)))
    }

    /// Открыть таблицу по ссылке; `#yabloko` — сразу на этой строке.
    pub(crate) fn open_link(&mut self, link: &Link) -> bool {
        if !self.dir.as_ref().is_some_and(|d| link.file.starts_with(d)) {
            return false;
        }
        if self.here().as_ref().is_none_or(|h| !h.same_file(link)) {
            self.open_path(&link.file);
        }
        if let (At::Name(row), Some(t)) = (
            &link.at,
            self.open.as_ref().and_then(|id| self.data.tables.get(id)),
        ) && let Some(i) = t.rows.iter().position(|r| &r.id == row)
        {
            self.row = i;
            self.view = View::Card;
        }
        true
    }

    fn show(&mut self, id: &str) {
        self.open = Some(id.to_string());
        self.row = 0;
        self.column = None;
        self.sheet = order::SheetView::default();
    }

    fn edited(&mut self, id: &str, now: f64) {
        self.dirty.insert(id.to_string());
        self.last_edit = now;
    }

    /// Запомнить `data/` как есть: свои записи не считаются чужими правками.
    fn rewatch(&mut self) {
        if let Some(dir) = &self.dir {
            self.watch.reset(dir, "ron");
        }
    }

    /// Таблицы поменяли в другом месте? Своих правок нет — перечитать молча, есть —
    /// показать плашку.
    fn poll_disk(&mut self) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        if !self.watch.poll(&dir, "ron") {
            return;
        }
        if self.dirty.is_empty() {
            self.reload();
        } else {
            self.conflict = true;
        }
    }

    /// Есть правки таблиц, которых ещё нет на диске.
    pub(crate) fn has_unsaved(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Есть ли незаписанные правки, которые ждут выбора на плашке.
    #[cfg(test)]
    fn held_back(&self) -> bool {
        self.conflict && !self.dirty.is_empty()
    }

    /// Сохранить правки и проверить таблицы заново.
    pub(crate) fn save_dirty(&mut self) {
        if self.dirty.is_empty() || self.conflict {
            return;
        }
        let Some(dir) = self.dir.clone() else {
            return;
        };
        for id in std::mem::take(&mut self.dirty) {
            let Some(t) = self.data.tables.get(&id) else {
                continue;
            };
            let rel = self.data.file(&id);
            let path = dir.join(&rel);
            let res = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| crate::editor::disk::write(&path, write_table(t)));
            if let Err(e) = res {
                self.out
                    .push(DataOut::Log(BAD, format!("Данные: не записать {rel}: {e}")));
            }
        }
        self.rewatch();
        self.recheck();
    }

    /// Проверить таблицы заново: свои ошибки и имена из сюжета.
    fn recheck(&mut self) {
        self.problems = self.data.check();
        self.problems
            .extend(story_problems(&self.data, &self.story));
    }

    /// Новая таблица с именем, которого ещё нет.
    fn create(&mut self) {
        self.add_table("novaya_tablica", "", Table::new("Новая таблица"));
    }

    /// Новая таблица по образцу (Д.11): `OBRAZCY[i]`.
    fn create_from(&mut self, i: usize) {
        let Some(o) = OBRAZCY.get(i) else {
            return;
        };
        match reyvec_data::parse_table(o.text) {
            Ok(t) => self.add_table(o.id, o.folder, t),
            Err(e) => self.out.push(DataOut::Log(
                BAD,
                format!("Образец «{}» не читается: {e}", o.title),
            )),
        }
    }

    /// Положить таблицу в `data/<папка>/<имя>.rtable` со свободным именем и открыть её.
    fn add_table(&mut self, base: &str, folder: &str, t: Table) {
        let id = (1..)
            .map(|n| {
                if n == 1 {
                    base.to_string()
                } else {
                    format!("{base}_{n}")
                }
            })
            .find(|id| !self.data.tables.contains_key(id))
            .unwrap_or_default();
        self.data.tables.insert(id.clone(), t);
        self.data
            .files
            .insert(id.clone(), format!("{folder}{id}.{}", super::ext::TABLE));
        self.edited(&id, 0.0);
        self.save_dirty();
        self.show(&id);
    }

    /// Удалить таблицу: файл — в корзину проекта.
    fn delete(&mut self, id: &str) {
        self.save_dirty();
        let rel = self.data.file(id);
        if self.data.tables.remove(id).is_none() {
            return;
        }
        self.data.files.remove(id);
        if let (Some(project), Some(dir)) = (&self.loaded_for, &self.dir) {
            let path = dir.join(&rel);
            if path.exists()
                && let Err(e) = super::project_files::trash(project, &[path])
            {
                self.out
                    .push(DataOut::Log(BAD, format!("Данные: не убрать {rel}: {e}")));
            }
        }
        if self.open.as_deref() == Some(id) {
            self.open = self.data.tables.keys().next().cloned();
        }
        self.rewatch();
        self.recheck();
        self.out.push(DataOut::Log(
            GOOD,
            format!("Удалено: data/{rel} (в корзине проекта)"),
        ));
    }

    /// Переименовать строку и поправить ссылки на неё во всех таблицах.
    pub(crate) fn rename_row(&mut self, table: &str, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        if !valid_id(new) {
            return Err(format!("«{new}»: только латиница, цифры и _"));
        }
        let t = self.data.tables.get(table).ok_or("нет таблицы")?;
        if t.row(new).is_some() {
            return Err(format!("строка «{new}» уже есть"));
        }
        if let Some(r) = self
            .data
            .tables
            .get_mut(table)
            .and_then(|t| t.rows.iter_mut().find(|r| r.id == old))
        {
            r.id = new.to_string();
        }
        // Д.13: строки, у которых она образец, смотрят на новое имя.
        if let Some(t) = self.data.tables.get_mut(table) {
            for r in &mut t.rows {
                if r.base.as_deref() == Some(old) {
                    r.base = Some(new.to_string());
                }
            }
        }
        self.dirty.insert(table.to_string());
        let ids: Vec<String> = self.data.tables.keys().cloned().collect();
        for id in ids {
            let Some(t) = self.data.tables.get_mut(&id) else {
                continue;
            };
            let cols = t.columns.clone();
            let mut n = 0;
            for r in &mut t.rows {
                n += fix_refs(&cols, &mut r.values, table, old, new);
            }
            if n > 0 {
                self.dirty.insert(id);
            }
        }
        Ok(())
    }

    /// Переименовать таблицу: файл переезжает, ссылки `Ref` во всех таблицах правятся.
    pub(crate) fn rename_table(&mut self, old: &str, new: &str) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        if !valid_id(new) {
            return Err(format!("«{new}»: только латиница, цифры и _"));
        }
        if self.data.tables.contains_key(new) {
            return Err(format!("таблица «{new}» уже есть"));
        }
        self.save_dirty();
        let dir = self.dir.clone().ok_or("нет проекта")?;
        let old_rel = self.data.file(old);
        let new_rel = match old_rel.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{new}.{}", super::ext::TABLE),
            None => format!("{new}.{}", super::ext::TABLE),
        };
        if dir.join(&new_rel).exists() {
            return Err(format!("файл data/{new_rel} уже есть"));
        }
        let t = self.data.tables.remove(old).ok_or("нет таблицы")?;
        if dir.join(&old_rel).exists() {
            std::fs::rename(dir.join(&old_rel), dir.join(&new_rel))
                .map_err(|e| format!("не переименовать файл data/{old_rel}: {e}"))?;
        }
        self.data.tables.insert(new.to_string(), t);
        self.data.files.remove(old);
        self.data.files.insert(new.to_string(), new_rel.clone());
        for (id, t) in &mut self.data.tables {
            if retarget(&mut t.columns, old, new) {
                self.dirty.insert(id.clone());
            }
        }
        // История отмены относится к прежнему имени.
        self.steps.remove(old);
        self.shadow = None;
        if self.open.as_deref() == Some(old) {
            self.open = Some(new.to_string());
        }
        self.save_dirty();
        self.rewatch();
        self.recheck();
        self.out.push(DataOut::Log(
            GOOD,
            format!("Таблица data/{old_rel} → data/{new_rel}"),
        ));
        Ok(())
    }

    /// Шаг отмены: запомнить таблицу до правки (буквы одного поля подряд — один шаг).
    fn track(&mut self, id: &str, focus: Option<Id>, changed: bool) {
        let Some(t) = self.data.tables.get(id) else {
            return;
        };
        if self.shadow.as_ref().is_none_or(|(sid, _)| sid != id) {
            self.shadow = Some((id.to_string(), t.clone()));
            self.edit_focus = None;
            return;
        }
        if changed {
            let same_field = focus.is_some() && focus == self.edit_focus;
            if !same_field && let Some((_, before)) = self.shadow.take() {
                let label = table_label(&before, t);
                self.steps
                    .entry(id.to_string())
                    .or_insert_with(|| Steps::new(UNDO_LIMIT))
                    .push(label, before);
            }
            self.edit_focus = focus;
            self.shadow = Some((id.to_string(), t.clone()));
        } else if focus != self.edit_focus {
            self.edit_focus = None;
        }
    }

    fn step(&mut self, id: &str, back: bool) -> bool {
        let (Some(steps), Some(cur)) = (self.steps.get_mut(id), self.data.tables.get_mut(id))
        else {
            return false;
        };
        let done = if back {
            steps.undo(cur)
        } else {
            steps.redo(cur)
        };
        if done.is_none() {
            return false;
        }
        self.shadow = Some((id.to_string(), cur.clone()));
        true
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в открытой таблице.
    pub(crate) fn history(&self) -> super::tool::Undo<'_> {
        let steps = self.open.as_ref().and_then(|id| self.steps.get(id));
        super::tool::Undo {
            undo: steps.and_then(Steps::undo_label),
            redo: steps.and_then(Steps::redo_label),
        }
    }

    /// Отменить (`back`) или вернуть правку открытой таблицы (из меню «Правка»).
    pub(crate) fn step_open(&mut self, back: bool) {
        let Some(id) = self.open.clone() else {
            return;
        };
        if self.step(&id, back) {
            self.edited(&id, self.now);
        }
    }

    fn keys(&mut self, ui: &Ui, now: f64) {
        let ctx = ui.ctx();
        let save = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        if save {
            self.save_dirty();
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let Some(id) = self.open.clone() else {
            return;
        };
        let (y, z) = ctx.input_mut(|i| {
            let y = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            (y, i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        });
        if (y && self.step(&id, false)) | (z && self.step(&id, true)) {
            self.edited(&id, now);
        }
        // Ctrl+C / Ctrl+V вне поля — лист в буфер и из буфера (Д.7): Excel, Google-таблицы.
        if self.view == View::Sheet {
            let (copy, pasted) = ctx.input_mut(|i| {
                let mut copy = false;
                let mut pasted = None;
                i.events.retain(|e| match e {
                    egui::Event::Copy => {
                        copy = true;
                        false
                    }
                    egui::Event::Paste(text) => {
                        pasted = Some(text.clone());
                        false
                    }
                    _ => true,
                });
                (copy, pasted)
            });
            if copy {
                self.copy_sheet(ctx);
            }
            if let Some(text) = pasted
                && self.paste(&id, &text)
            {
                let focus = ctx.memory(|m| m.focused());
                self.track(&id, focus, true);
                self.edited(&id, now);
            }
        }
        // Ctrl+D — копия выбранной строки под ней (Д.4). Шаг отмены пишет `track`.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D))
            && self.copy_row(&id)
        {
            let focus = ctx.memory(|m| m.focused());
            self.track(&id, focus, true);
            self.edited(&id, now);
        }
    }

    /// Полоса правки выбранных строк (Д.10). `true` — таблица поменялась.
    fn bulk_bar(&mut self, ui: &mut Ui, id: &str) -> bool {
        // Строки, которых больше нет (удалили, переименовали), из выбора уходят.
        let Some(t) = self.data.tables.get(id) else {
            return false;
        };
        self.sheet.selected.retain(|r| t.row(r).is_some());
        if self.sheet.selected.is_empty() {
            return false;
        }
        let act = bulk::bar(
            ui,
            t,
            &self.data,
            &self.story,
            self.sheet.selected.len(),
            &mut self.bulk,
        );
        ui.add_space(GAP_S);
        if ui.ctx().will_discard() {
            return false;
        }
        let Some(t) = self.data.tables.get_mut(id) else {
            return false;
        };
        match act {
            Some(bulk::Action::Apply) => {
                let Some(col) = self.bulk.column.clone() else {
                    return false;
                };
                let n = bulk::apply(
                    t,
                    &self.sheet.selected,
                    &col,
                    self.bulk.op,
                    self.bulk.value.get(&col),
                );
                self.out
                    .push(DataOut::Log(GOOD, format!("Поле задано строкам: {n}")));
                n > 0
            }
            Some(bulk::Action::Delete) => {
                let rows: Vec<String> = self.sheet.selected.iter().cloned().collect();
                self.delete_rows(id, rows)
            }
            Some(bulk::Action::Clear) => {
                self.sheet.selected.clear();
                false
            }
            None => false,
        }
    }

    /// Где строка используется: другие таблицы, скрипты, персонажи — подписями.
    fn row_users(&self, table: &str, row: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .data
            .refs_to(table, row)
            .into_iter()
            .map(|(t, place, col)| format!("data.{t}.{place} · {col}"))
            .collect();
        out.extend(
            self.story
                .uses
                .of(table, row)
                .iter()
                .map(|u| u.label.clone()),
        );
        out
    }

    /// Удалить строки (Д.6): никем не используемые — сразу (`true`), иначе окно
    /// «Удалить строки?» со списком мест.
    fn delete_rows(&mut self, table: &str, rows: Vec<String>) -> bool {
        if rows.iter().any(|r| !self.row_users(table, r).is_empty()) {
            self.deleting_rows = Some((table.to_string(), rows));
            return false;
        }
        self.remove_rows(table, &rows)
    }

    fn remove_rows(&mut self, table: &str, rows: &[String]) -> bool {
        let Some(t) = self.data.tables.get_mut(table) else {
            return false;
        };
        let before = t.rows.len();
        t.rows.retain(|r| !rows.contains(&r.id));
        for r in rows {
            self.sheet.selected.remove(r);
        }
        self.row = self.row.min(t.rows.len().saturating_sub(1));
        t.rows.len() != before
    }

    /// Окно «Удалить строки?»: строки где-то используются (Д.6).
    fn delete_rows_window(&mut self, ctx: &egui::Context, now: f64) {
        let Some((table, rows)) = self.deleting_rows.clone() else {
            return;
        };
        let users: Vec<(String, Vec<String>)> = rows
            .iter()
            .map(|r| (r.clone(), self.row_users(&table, r)))
            .filter(|(_, u)| !u.is_empty())
            .collect();
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("data-delete-rows")).show(ctx, |ui| {
            ui.set_width(440.0);
            let title = if rows.len() == 1 {
                format!("Удалить строку «{}»?", rows[0])
            } else {
                format!("Удалить строки: {}?", rows.len())
            };
            ui.label(
                RichText::new(title)
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.label(
                RichText::new("Её используют — после удаления эти места станут ошибками:")
                    .color(ACCENT),
            );
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for (row, places) in &users {
                        for p in places.iter().take(20) {
                            ui.label(
                                RichText::new(format!("{row} ← {p}"))
                                    .monospace()
                                    .size(FONT_SMALL)
                                    .color(TEXT_DIM),
                            );
                        }
                    }
                });
            ui.label(RichText::new("Ctrl+Z вернёт строки.").color(MUTED));
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Удалить").color(Color32::WHITE)).fill(BAD),
                    )
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if ctx.will_discard() {
            return;
        }
        match answer {
            Some(true) => {
                self.deleting_rows = None;
                if self.remove_rows(&table, &rows) {
                    let focus = ctx.memory(|m| m.focused());
                    self.track(&table, focus, true);
                    self.edited(&table, now);
                }
            }
            Some(false) => self.deleting_rows = None,
            None => {}
        }
    }

    /// Видимые строки листа (с поиском и сортировкой) — в буфер текстом для Excel.
    fn copy_sheet(&mut self, ctx: &egui::Context) {
        let Some(t) = self.open.as_ref().and_then(|id| self.data.tables.get(id)) else {
            return;
        };
        let rows = order::visible(t, &self.sheet);
        ctx.copy_text(paste::to_tsv(t, &rows));
        self.out.push(DataOut::Log(
            GOOD,
            format!(
                "Скопировано строк: {} — вставьте в Excel или Google-таблицы",
                rows.len()
            ),
        ));
    }

    /// Вставка из буфера в таблицу `id` (Д.7). `true`, если таблица поменялась.
    fn paste(&mut self, id: &str, text: &str) -> bool {
        let grid = paste::parse_grid(text);
        let Some(t) = self.data.tables.get_mut(id) else {
            return false;
        };
        if grid.is_empty() {
            return false;
        }
        let before = t.clone();
        let done = paste::apply(t, &grid);
        let color = if done.unknown.is_empty() {
            GOOD
        } else {
            ACCENT
        };
        self.out.push(DataOut::Log(color, done.summary()));
        *t != before
    }

    /// Копия выбранной строки открытой таблицы сразу под ней; выбор переходит на копию.
    fn copy_row(&mut self, id: &str) -> bool {
        let Some(t) = self.data.tables.get_mut(id) else {
            return false;
        };
        match order::copy_row(t, self.row) {
            Some(n) => {
                self.row = n;
                true
            }
            None => false,
        }
    }

    /// Рисует всю вкладку на месте `ui`.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Vec<DataOut> {
        let now = ui.input(|i| i.time);
        self.now = now;
        self.keys(ui, now);
        self.poll_disk();
        // Сюжет правят в соседней вкладке: имена перечитываются раз в 3 с.
        if now - self.story_at > 3.0 {
            self.story_at = now;
            self.story = StoryNames::load(self.loaded_for.as_deref(), &self.data);
            if self.dirty.is_empty() {
                self.recheck();
            }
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
        let left = Rect::from_min_size(full.min, vec2(SIDEBAR, full.height()));
        let right = Rect::from_min_max(Pos2::new(full.max.x - RIGHTBAR, full.min.y), full.max);
        let center = Rect::from_min_max(
            Pos2::new(left.max.x, full.min.y),
            Pos2::new(right.min.x, full.max.y),
        );
        ui.painter().rect_filled(left, 0, PANEL);
        ui.painter().rect_filled(right, 0, PANEL);
        for x in [left.max.x, right.min.x] {
            ui.painter()
                .vline(x, full.y_range(), Stroke::new(LINE, BORDER));
        }
        let mut l = ui.new_child(
            UiBuilder::new()
                .max_rect(left.shrink2(vec2(8.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        self.sidebar(&mut l);
        let mut c = ui.new_child(
            UiBuilder::new()
                .max_rect(center.shrink2(vec2(GAP_XXL, GAP_L)))
                .layout(Layout::top_down(Align::Min)),
        );
        let changed = self.center(&mut c);
        let mut r = ui.new_child(
            UiBuilder::new()
                .max_rect(right.shrink2(vec2(10.0, 8.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        let changed = changed | self.rightbar(&mut r);
        if let Some(id) = self.open.clone() {
            let focus = ui.ctx().memory(|m| m.focused());
            self.track(&id, focus, changed);
            if changed {
                self.edited(&id, now);
            }
        }
        self.delete_window(ui.ctx());
        self.delete_rows_window(ui.ctx(), now);
        if self.conflict {
            self.conflict_banner(ui, center);
        }
        std::mem::take(&mut self.out)
    }

    /// Плашка поверх таблицы: `data/` поменяли в другом месте, а здесь есть правки.
    fn conflict_banner(&mut self, ui: &Ui, center: Rect) {
        let width = (center.width() - 2.0 * GAP_M).max(200.0);
        let choice = egui::Area::new(Id::unique("data-disk-conflict"))
            .order(egui::Order::Foreground)
            .fixed_pos(center.min + vec2(GAP_M, GAP_M))
            .show(ui.ctx(), |ui| {
                ui.set_max_width(width);
                super::disk_watch::conflict_banner(
                    ui,
                    "Таблицы в папке data поменяли в другом месте (другая вкладка или \
                     программа), а здесь есть незаписанные правки.",
                )
            })
            .inner;
        match choice {
            Some(true) => {
                self.dirty.clear();
                self.reload();
                self.out.push(DataOut::Log(
                    TEXT_DIM,
                    "Данные: взяты таблицы с диска, свои правки выброшены".into(),
                ));
            }
            Some(false) => {
                self.conflict = false;
                self.save_dirty();
            }
            None => {}
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let mut create = false;
        let mut from = None;
        ui.horizontal(|ui| {
            ui.add_space(GAP_S);
            ui.label(
                RichText::new("Данные")
                    .size(FONT_TITLE)
                    .color(TEXT)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Справа налево: меню образцов стоит правее «+ таблица».
                let more = icon(ui, "chevron-down", "Таблица по образцу").on_hover_text(
                    "Новая таблица по образцу: еда, оружие, враги, добыча, блоки RPG",
                );
                egui::Popup::menu(&more).show(|ui| {
                    ui.label(
                        RichText::new("Таблица по образцу")
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                    let mut blocks = false;
                    for (i, o) in OBRAZCY.iter().enumerate() {
                        if !o.folder.is_empty() && !blocks {
                            blocks = true;
                            ui.separator();
                            ui.label(
                                RichText::new("Вид блока персонажа")
                                    .color(MUTED)
                                    .size(FONT_SMALL),
                            );
                        }
                        if ui.button(o.title).on_hover_text(o.hint).clicked() {
                            from = Some(i);
                            ui.close();
                        }
                    }
                });
                if ui
                    .button("+ таблица")
                    .on_hover_text("Новая пустая таблица в папке data")
                    .clicked()
                {
                    create = true;
                }
            });
        });
        ui.add_space(GAP_S);
        ui.add(
            crate::editor::widgets::line(&mut self.filter)
                .id(Id::unique("data-filter"))
                .hint_text("Поиск по таблицам")
                .desired_width(f32::INFINITY)
                .margin(PAD_FIELD),
        );
        ui.add_space(GAP_L);
        if self.dir.as_ref().is_none_or(|d| !d.exists()) && self.data.tables.is_empty() {
            ui.label(
                RichText::new("В проекте ещё нет папки data.")
                    .color(MUTED)
                    .size(FONT_BODY),
            );
            if ui.button("Создать таблицу").clicked() {
                create = true;
            }
        }
        let query = self.filter.trim().to_lowercase();
        // Папки: таблицы из `data/predmety/…` — под «predmety».
        let mut groups: BTreeMap<String, Vec<(String, String, usize)>> = BTreeMap::new();
        for (id, t) in &self.data.tables {
            let file = self.data.file(id);
            let folder = file
                .rsplit_once('/')
                .map(|(d, _)| d.to_string())
                .unwrap_or_default();
            let title = if t.title.trim().is_empty() {
                id.clone()
            } else {
                t.title.clone()
            };
            let hit = query.is_empty()
                || title.to_lowercase().contains(&query)
                || id.contains(&query)
                || t.rows.iter().any(|r| {
                    r.id.contains(&query)
                        || r.values.values().any(|v| {
                            v.as_text()
                                .is_some_and(|s| s.to_lowercase().contains(&query))
                        })
                });
            if hit {
                groups
                    .entry(folder)
                    .or_default()
                    .push((id.clone(), title, t.rows.len()));
            }
        }
        let mut open = None;
        let mut delete = None;
        egui::ScrollArea::vertical()
            .id_salt("data-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (folder, tables) in groups {
                    let indent = if folder.is_empty() {
                        0.0
                    } else {
                        let label = if folder == "bloki" {
                            "Виды блоков персонажа".to_string()
                        } else {
                            folder.clone()
                        };
                        ui.label(RichText::new(label).color(TEXT_DIM).size(FONT_BODY))
                            .on_hover_text(format!("data/{folder}"));
                        INDENT
                    };
                    for (id, title, rows) in tables {
                        let on = self.open.as_deref() == Some(id.as_str());
                        let errors = self
                            .problems
                            .iter()
                            .any(|p| !p.warning && p.file == self.data.file(&id));
                        let r = table_row(ui, &title, rows, indent, on, errors);
                        if r.clicked() {
                            open = Some(id.clone());
                        }
                        let file = self.dir.as_ref().map(|d| d.join(self.data.file(&id)));
                        menu::show(&r, |m| {
                            if m.item("table", "Открыть").clicked() {
                                open = Some(id.clone());
                            }
                            if let Some(file) = &file {
                                menu::file_items(m, file, &mut self.out, false);
                            }
                            m.separator();
                            if m.item("trash", "Удалить…").danger().clicked() {
                                delete = Some(id.clone());
                            }
                        });
                    }
                }
            });
        if ui.ctx().will_discard() {
            return;
        }
        if let Some(i) = from {
            self.create_from(i);
        }
        if create {
            self.create();
        }
        if let Some(id) = open {
            self.save_dirty();
            self.show(&id);
        }
        if delete.is_some() {
            self.deleting = delete;
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.deleting.clone() else {
            return;
        };
        let refs: usize = self.data.tables.get(&id).map_or(0, |t| {
            t.rows
                .iter()
                .map(|r| self.data.refs_to(&id, &r.id).len())
                .sum()
        });
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("data-delete")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new(format!("Удалить таблицу «{id}»?"))
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.label(
                RichText::new(format!(
                    "Файл data/{} уедет в корзину проекта: вернуть его можно в «Ассетах» → «Корзина».",
                    self.data.file(&id)
                ))
                .color(TEXT_DIM),
            );
            if refs > 0 {
                ui.label(
                    RichText::new(format!(
                        "На её строки ссылаются другие таблицы: {refs}. Эти ссылки станут ошибками."
                    ))
                    .color(ACCENT),
                );
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("Удалить").color(Color32::WHITE)).fill(BAD))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if ctx.will_discard() {
            return;
        }
        match answer {
            Some(true) => {
                self.deleting = None;
                self.delete(&id);
            }
            Some(false) => self.deleting = None,
            None => {}
        }
    }

    /// Середина: заголовок таблицы, «Лист / Карточка» и сама таблица. `true` — правка.
    fn center(&mut self, ui: &mut Ui) -> bool {
        let Some(id) = self.open.clone() else {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Нет открытой таблицы")
                        .size(18.0)
                        .color(TEXT_DIM),
                );
                ui.label(RichText::new("Выберите таблицу слева или создайте новую").color(MUTED));
            });
            return false;
        };
        let mut changed = false;
        let mut copy_now = false;
        let mut rename_to = None;
        let file = self.data.file(&id);
        let Some(t) = self.data.tables.get_mut(&id) else {
            return false;
        };
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    crate::editor::widgets::line(&mut t.title)
                        .font(egui::FontId::proportional(22.0))
                        .frame(Frame::NONE)
                        .hint_text("Название таблицы")
                        .desired_width(360.0),
                )
                .changed();
            ui.label(RichText::new("data.").monospace().color(MUTED));
            if let Some(new) = cells::id_field(ui, Id::unique(("data-table-id", &id)), &id, 140.0) {
                rename_to = Some(new);
            }
            ui.label(
                RichText::new(format!("data/{file}"))
                    .monospace()
                    .color(MUTED)
                    .size(FONT_SMALL),
            )
            .on_hover_text("Имя в коде таблицы — это имя её файла");
        });
        changed |= ui
            .add(
                crate::editor::widgets::line(&mut t.note)
                    .frame(Frame::NONE)
                    .hint_text("Зачем эта таблица")
                    .desired_width(f32::INFINITY),
            )
            .changed();
        if file.starts_with("bloki/") {
            ui.label(
                RichText::new(
                    "Это вид блока персонажа (Бл.1): столбцы справа — поля блока, строки не нужны. \
                     Блок добавляют персонажу в «Сюжете» кнопкой «+ блок».",
                )
                .color(KIND_SCRIPT)
                .size(FONT_SMALL),
            );
        }
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            for (v, name, hint) in [
                (View::Sheet, "Лист", "Все строки таблицей"),
                (
                    View::Card,
                    "Карточка",
                    "Одна строка крупно, со вложенными списками",
                ),
            ] {
                if ui
                    .selectable_label(self.view == v, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.view = v;
                }
            }
            ui.add_space(GAP_XL);
            if ui.button("+ строка").clicked() {
                let rid = free_row_id(t);
                let mut values = BTreeMap::new();
                for c in &t.columns {
                    if c.required || matches!(c.kind, Kind::Text) {
                        values.insert(c.id.clone(), c.kind.empty());
                    }
                }
                t.rows.push(Row {
                    id: rid,
                    base: None,
                    values,
                });
                self.row = t.rows.len() - 1;
                changed = true;
            }
            if self.view == View::Sheet {
                ui.add_space(GAP_XL);
                ui.add(
                    crate::editor::widgets::line(&mut self.sheet.query)
                        .id(Id::unique(("data-rows-filter", &id)))
                        .hint_text("Найти строку")
                        .desired_width(200.0),
                );
                let total = t.rows.len();
                if !self.sheet.query.trim().is_empty() {
                    let found = order::visible(t, &self.sheet).len();
                    ui.label(
                        RichText::new(format!("{found} из {total}"))
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                    if icon(ui, "x", "Убрать поиск").clicked() {
                        self.sheet.query.clear();
                    }
                }
                if ui
                    .button("Копировать")
                    .on_hover_text(
                        "Видимые строки в буфер (Ctrl+C вне поля) — вставляются в Excel и \
                         Google-таблицы клетками. Обратно — Ctrl+V вне поля: строки с тем же \
                         именем в коде обновятся, новые добавятся",
                    )
                    .clicked()
                {
                    copy_now = true;
                }
                if self.sheet.sort.is_some()
                    && ui
                        .add(crate::editor::widgets::mini("как в файле"))
                        .on_hover_text("Убрать сортировку")
                        .clicked()
                {
                    self.sheet.sort = None;
                }
            }
        });
        ui.add_space(GAP_M);
        if self.view == View::Sheet {
            changed |= self.bulk_bar(ui, &id);
        }
        let mut renames = Vec::new();
        let out = match self.view {
            View::Sheet => cells::sheet(
                ui,
                &id,
                &mut self.data,
                &self.story,
                &mut self.sheet,
                &mut self.column,
                &mut self.row,
            ),
            View::Card => cells::card(ui, &id, &mut self.data, &self.story, &mut self.row),
        };
        changed |= out.changed;
        self.drawn = out.drawn;
        if !ui.ctx().will_discard() {
            if let Some(link) = out.go {
                self.out.push(DataOut::Go(link));
            }
            if let Some(row) = out.ask_delete {
                changed |= self.delete_rows(&id, vec![row]);
            }
        }
        renames.extend(out.renames);
        if out.select_card {
            self.view = View::Card;
        }
        let goto = out.goto;
        if copy_now {
            self.copy_sheet(ui.ctx());
        }
        if ui.ctx().will_discard() {
            renames.clear();
            rename_to = None;
        }
        if let Some((table, row)) = goto.filter(|_| !ui.ctx().will_discard()) {
            self.show(&table);
            self.view = View::Card;
            self.row = self
                .data
                .tables
                .get(&table)
                .and_then(|t| t.rows.iter().position(|r| r.id == row))
                .unwrap_or(0);
            return changed;
        }
        if let Some(new) = rename_to {
            match self.rename_table(&id, &new) {
                Ok(()) => return false,
                Err(e) => self
                    .out
                    .push(DataOut::Log(BAD, format!("Не переименовать: {e}"))),
            }
        }
        for (old, new) in renames {
            match self.rename_row(&id, &old, &new) {
                Ok(()) => changed = true,
                Err(e) => self
                    .out
                    .push(DataOut::Log(BAD, format!("Не переименовать: {e}"))),
            }
        }
        changed
    }

    /// Справа: столбцы таблицы, настройка выбранного, ошибки. `true` — правка.
    fn rightbar(&mut self, ui: &mut Ui) -> bool {
        let Some(id) = self.open.clone() else {
            return false;
        };
        let tables: Vec<String> = self.data.tables.keys().cloned().collect();
        let mut changed = false;
        let problems: Vec<Problem> = {
            let file = self.data.file(&id);
            self.problems
                .iter()
                .filter(|p| p.file == file)
                .cloned()
                .collect()
        };
        egui::ScrollArea::vertical()
            .id_salt("data-right")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(t) = self.data.tables.get_mut(&id) {
                    changed |= columns::panel(ui, t, &mut self.column, &tables);
                }
                ui.add_space(GAP_XL);
                caption(ui, "Проверка");
                if problems.is_empty() {
                    ui.horizontal(|ui| {
                        mark(ui, "circle-check", GOOD);
                        ui.label(RichText::new("Без ошибок").color(GOOD));
                    });
                }
                for p in problems {
                    let color = if p.warning { ACCENT } else { BAD };
                    ui.horizontal_wrapped(|ui| {
                        let name = if p.warning {
                            "triangle-exclamation-point"
                        } else {
                            "circle-x"
                        };
                        mark(ui, name, color);
                        ui.label(RichText::new(&p.text).color(TEXT));
                        if !p.place.is_empty() {
                            ui.label(
                                RichText::new(&p.place)
                                    .monospace()
                                    .color(MUTED)
                                    .size(FONT_SMALL),
                            );
                        }
                    });
                }
            });
        changed
    }
}

/// Поправить ссылки на строку `old` таблицы `table` в значениях. Возвращает, сколько.
fn fix_refs(
    cols: &[reyvec_data::Column],
    values: &mut BTreeMap<String, Value>,
    table: &str,
    old: &str,
    new: &str,
) -> usize {
    let mut n = 0;
    for c in cols {
        match (&c.kind, values.get_mut(&c.id)) {
            (Kind::Ref(t), Some(Value::Text(v))) if t == table && v == old => {
                *v = new.to_string();
                n += 1;
            }
            (Kind::Refs(t), Some(Value::Text(v)))
                if t == table && reyvec_data::split_refs(v).contains(&old) =>
            {
                let ids: Vec<&str> = reyvec_data::split_refs(v)
                    .into_iter()
                    .map(|id| if id == old { new } else { id })
                    .collect();
                *v = reyvec_data::join_refs(&ids);
                n += 1;
            }
            (Kind::List(inner), Some(Value::List(items))) => {
                for item in items {
                    n += fix_refs(inner, item, table, old, new);
                }
            }
            _ => {}
        }
    }
    n
}

/// Ссылки на таблицу `old` в столбцах (и во вложенных списках) — на `new`.
fn retarget(cols: &mut [reyvec_data::Column], old: &str, new: &str) -> bool {
    let mut any = false;
    for c in cols {
        match &mut c.kind {
            Kind::Ref(t) | Kind::Refs(t) if t == old => {
                *t = new.to_string();
                any = true;
            }
            Kind::List(inner) => any |= retarget(inner, old, new),
            _ => {}
        }
    }
    any
}

fn free_row_id(t: &Table) -> String {
    (1..)
        .map(|n| format!("stroka_{n}"))
        .find(|id| t.row(id).is_none())
        .unwrap_or_default()
}

/// Сторона кнопки-значка вкладки (как маленькие значки «Интерфейса»).
pub(super) const ICON: f32 = 20.0;

/// Кнопка-значок Lucide (`name` — имя на lucide.dev) с подписью при наведении.
pub(super) fn icon(ui: &mut Ui, name: &str, label: &str) -> egui::Response {
    super::icons::button(ui, name, ICON, label, "", true)
}

/// Значок Lucide без нажатия: метка в строке, цветом `color`.
pub(super) fn mark(ui: &mut Ui, name: &str, color: Color32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
    super::icons::paint(ui.painter(), rect.center(), name, color);
    r
}

pub(super) fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .color(MUTED)
            .size(FONT_SMALL),
    );
}

fn table_row(
    ui: &mut Ui,
    title: &str,
    rows: usize,
    indent: f32,
    on: bool,
    errors: bool,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    ui.painter()
        .with_clip_rect(Rect::from_min_max(
            rect.min,
            Pos2::new(rect.max.x - 30.0, rect.max.y),
        ))
        .text(
            Pos2::new(rect.min.x + 10.0 + indent, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(FONT_BODY),
            if on { Color32::WHITE } else { TEXT },
        );
    ui.painter().text(
        Pos2::new(rect.max.x - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        rows.to_string(),
        egui::FontId::proportional(FONT_SMALL),
        if errors { BAD } else { MUTED },
    );
    r
}

/// Рамка-подложка карточки.
pub(super) fn card_frame() -> Frame {
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, BORDER))
        .corner_radius(RADIUS_M)
        .inner_margin(Margin::symmetric(12, 10))
}

/// Подпись шага отмены таблицы: что поменялось между `before` и `after` («новая строка
/// «yabloko»», «yabloko · Лечит»).
fn table_label(before: &Table, after: &Table) -> String {
    let col_name = |c: &reyvec_data::Column| {
        if c.title.is_empty() {
            c.id.clone()
        } else {
            c.title.clone()
        }
    };
    if after.rows.len() > before.rows.len() + 1 {
        return format!(
            "вставка: новых строк {}",
            after.rows.len() - before.rows.len()
        );
    }
    if after.rows.len() > before.rows.len() {
        let new = after
            .rows
            .iter()
            .find(|r| !before.rows.iter().any(|b| b.id == r.id));
        return match new {
            Some(r) => format!("новая строка «{}»", r.id),
            None => "новая строка".into(),
        };
    }
    if after.rows.len() + 1 < before.rows.len() {
        return format!("удаление строк: {}", before.rows.len() - after.rows.len());
    }
    if after.rows.len() < before.rows.len() {
        let gone = before
            .rows
            .iter()
            .find(|r| !after.rows.iter().any(|a| a.id == r.id));
        return match gone {
            Some(r) => format!("удаление строки «{}»", r.id),
            None => "удаление строки".into(),
        };
    }
    if after.columns.len() > before.columns.len() {
        let c = after.columns.last().map(col_name).unwrap_or_default();
        return format!("новый столбец «{c}»");
    }
    if after.columns.len() < before.columns.len() {
        let gone = before
            .columns
            .iter()
            .find(|c| !after.columns.iter().any(|a| a.id == c.id));
        return match gone {
            Some(c) => format!("удаление столбца «{}»", col_name(c)),
            None => "удаление столбца".into(),
        };
    }
    if let Some((b, a)) = before
        .columns
        .iter()
        .zip(&after.columns)
        .find(|(b, a)| b != a)
    {
        return format!("столбец «{}»", col_name(if b.id == a.id { a } else { b }));
    }
    if before.title != after.title {
        return "название таблицы".into();
    }
    if before.note != after.note {
        return "описание таблицы".into();
    }
    let edited = before
        .rows
        .iter()
        .zip(&after.rows)
        .filter(|(b, a)| b.id == a.id && b.values != a.values)
        .count();
    if edited > 1 {
        return format!("правка строк: {edited}");
    }
    for (b, a) in before.rows.iter().zip(&after.rows) {
        if b.id != a.id {
            if before.rows.iter().any(|r| r.id == a.id) {
                return "порядок строк".into();
            }
            return format!("имя строки «{}»", a.id);
        }
        if b.values != a.values {
            let col = after
                .columns
                .iter()
                .find(|c| b.values.get(&c.id) != a.values.get(&c.id));
            return match col {
                Some(c) => format!("«{}» · {}", a.id, col_name(c)),
                None => format!("строка «{}»", a.id),
            };
        }
    }
    "правка таблицы".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!("reyvec-data-ui-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_data::EXAMPLE {
            let p = tmp.join("data").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        // Значки еды (Д.5): столбец «Значок» ссылается на них.
        let icons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/eda");
        std::fs::create_dir_all(tmp.join("assets/eda")).unwrap();
        for f in ["yabloko.png", "hleb.png", "pirog.png"] {
            std::fs::copy(icons.join(f), tmp.join("assets/eda").join(f)).unwrap();
        }
        tmp
    }

    /// Д.5: ячейка «файл проекта» — файла нет, это ошибка в «Проверке»; файлы проекта
    /// видны для выбора, служебные папки — нет; лист со значками рисуется.
    #[test]
    fn asset_cells_list_files_and_report_missing_ones() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        assert_eq!(
            d.story.files,
            [
                "assets/eda/hleb.png",
                "assets/eda/pirog.png",
                "assets/eda/yabloko.png"
            ],
            "таблицы data/ в выборе не нужны"
        );
        std::fs::remove_file(tmp.join("assets/eda/hleb.png")).unwrap();
        d.reload();
        let texts: Vec<_> = d
            .problems
            .iter()
            .map(|p| (p.place.as_str(), p.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [("hleb.znachok", "в проекте нет файла «assets/eda/hleb.png»")]
        );
        d.show("eda");
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        for view in [View::Sheet, View::Card] {
            d.view = view;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            out.textures_delta.clear();
        }
        assert!(d.dirty.is_empty(), "без нажатий правок нет");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rename_row_fixes_refs_and_saves() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        d.rename_row("predmety", "muka", "muka_pshenichnaya")
            .unwrap();
        d.save_dirty();
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        let eda = std::fs::read_to_string(tmp.join("data/eda.rtable")).unwrap();
        assert!(eda.contains("muka_pshenichnaya"), "{eda}");
        // Д.12: и в ячейке «несколько ссылок», и в ссылке во вложенном списке.
        let dobycha = std::fs::read_to_string(tmp.join("data/dobycha.rtable")).unwrap();
        assert!(dobycha.contains("\"nozh, muka_pshenichnaya\""), "{dobycha}");
        assert!(
            dobycha.contains("\"chto\": \"muka_pshenichnaya\""),
            "{dobycha}"
        );
        assert!(d.rename_row("predmety", "nozh", "Нож").is_err());
        assert!(d.rename_row("predmety", "nozh", "ruda").is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rename_table_moves_file_and_refs() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.rename_table("predmety", "veshchi").unwrap();
        assert!(tmp.join("data/veshchi.rtable").exists());
        assert!(!tmp.join("data/predmety.rtable").exists());
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        let eda = std::fs::read_to_string(tmp.join("data/eda.rtable")).unwrap();
        assert!(eda.contains("Ref(\"veshchi\")"), "{eda}");
        assert!(d.rename_table("veshchi", "eda").is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn story_names_are_checked() {
        let tmp = project();
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        assert!(!d.story.characters.is_empty());
        let t = d.data.tables.get_mut("eda").unwrap();
        t.columns.push(reyvec_data::Column {
            id: "kto".into(),
            title: "Кто продаёт".into(),
            kind: Kind::Story(StoryKind::Character),
            required: false,
            note: String::new(),
        });
        let who = d.story.characters[0].clone();
        t.rows[0].values.insert("kto".into(), Value::Text(who));
        t.rows[1]
            .values
            .insert("kto".into(), Value::Text("nikto".into()));
        d.recheck();
        assert_eq!(d.problems.len(), 1, "{:?}", d.problems);
        assert!(d.problems[0].text.contains("nikto"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn table_changed_elsewhere_is_reloaded_or_held_back() {
        let dir = std::env::temp_dir().join(format!("reyvec-data-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let mut d = DataUi::default();
        d.sync(Some(&dir));
        d.create();
        d.save_dirty();
        let id = d.open.clone().unwrap();
        let path = dir.join("data").join(d.data.file(&id));
        let mut table = d.data.tables[&id].clone();
        // Чужая правка без своих: перечитано молча.
        table.columns.clear();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&path, write_table(&table)).unwrap();
        d.watch = super::super::disk::FolderWatch::default();
        d.watch.reset(&dir.join("nowhere"), "ron");
        d.poll_disk();
        assert!(d.data.tables[&id].columns.is_empty(), "взят текст с диска");
        assert!(!d.conflict);
        // Чужая правка при своих: не пишем, ждём выбора.
        d.dirty.insert(id.clone());
        std::fs::write(&path, format!("{}\n", write_table(&table))).unwrap();
        d.watch = super::super::disk::FolderWatch::default();
        d.watch.reset(&dir.join("nowhere"), "ron");
        d.poll_disk();
        assert!(d.held_back());
        let before = std::fs::read_to_string(&path).unwrap();
        d.save_dirty();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            before,
            "не перезаписан"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn table_steps_say_what_changed() {
        let before = Table::new("Еда");
        let mut after = before.clone();
        after.rows.push(Row {
            id: "yabloko".into(),
            base: None,
            values: BTreeMap::new(),
        });
        assert_eq!(table_label(&before, &after), "новая строка «yabloko»");
        assert_eq!(table_label(&after, &before), "удаление строки «yabloko»");
        let mut named = after.clone();
        let col = named.columns[0].id.clone();
        named.rows[0]
            .values
            .insert(col, Value::Text("Яблоко".into()));
        let title = &named.columns[0].title;
        assert_eq!(table_label(&after, &named), format!("«yabloko» · {title}"));
        named.title = "Еда и питьё".into();
        assert_eq!(table_label(&after, &named), "название таблицы");
    }

    #[test]
    fn create_undo_delete() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.create();
        assert_eq!(d.open.as_deref(), Some("novaya_tablica"));
        assert!(tmp.join("data/novaya_tablica.rtable").exists());
        // Правка и отмена.
        d.track("novaya_tablica", None, false);
        d.data.tables.get_mut("novaya_tablica").unwrap().title = "Враги".into();
        d.track("novaya_tablica", None, true);
        d.open = Some("novaya_tablica".into());
        assert_eq!(d.history().undo, Some("название таблицы"));
        assert!(d.step("novaya_tablica", true));
        assert_eq!(d.data.tables["novaya_tablica"].title, "Новая таблица");
        assert_eq!(d.history().redo, Some("название таблицы"));
        assert!(d.step("novaya_tablica", false));
        assert_eq!(d.data.tables["novaya_tablica"].title, "Враги");
        d.delete("novaya_tablica");
        assert!(!tmp.join("data/novaya_tablica.rtable").exists());
        assert!(!d.data.tables.contains_key("novaya_tablica"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.4: лист с сортировкой и поиском рисуется, Ctrl+D копирует строку с отменой,
    /// перестановка подписана «порядок строк».
    #[test]
    fn sheet_sorts_searches_copies_and_moves() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.show("eda");
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let frame = |d: &mut DataUi, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            out.textures_delta.clear();
        };
        frame(&mut d, vec![]);
        d.sheet.cycle(order::SortBy::Column("lechit".into()));
        d.sheet.cycle(order::SortBy::Column("lechit".into()));
        d.sheet.query = "о".into();
        frame(&mut d, vec![]);
        assert!(d.dirty.is_empty(), "сортировка и поиск файл не меняют");
        let first = d.data.tables["eda"].rows[0].id.clone();
        d.row = 0;
        let ctrl_d = egui::Event::Key {
            key: egui::Key::D,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        frame(&mut d, vec![ctrl_d]);
        let t = &d.data.tables["eda"];
        assert_eq!(t.rows[1].id, format!("{first}_2"));
        assert_eq!(t.rows[1].values, t.rows[0].values);
        assert_eq!(d.row, 1, "выбрана копия");
        assert!(d.dirty.contains("eda"));
        assert_eq!(
            d.history().undo.map(str::to_string),
            Some(format!("новая строка «{first}_2»"))
        );
        assert!(d.step("eda", true));
        assert!(d.data.tables["eda"].row(&format!("{first}_2")).is_none());
        let before = d.data.tables["eda"].clone();
        let mut after = before.clone();
        assert!(order::move_row(&mut after, 0, 2));
        assert_eq!(table_label(&before, &after), "порядок строк");
        d.show("predmety");
        assert!(
            d.sheet.is_plain(),
            "другая таблица — без сортировки и поиска"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.7: Ctrl+V вне поля вставляет строки из Excel одним шагом отмены, Ctrl+C кладёт
    /// лист в буфер.
    #[test]
    fn paste_from_excel_is_one_undo_step_and_copy_fills_clipboard() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.show("eda");
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let frame = |d: &mut DataUi, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                events,
                ..Default::default()
            };
            let mut logs = Vec::new();
            let mut out = ctx.run_ui(input, |ui| {
                logs = d.draw(ui);
            });
            out.textures_delta.clear();
            (out.platform_output, logs)
        };
        frame(&mut d, vec![]);
        let n = d.data.tables["eda"].rows.len();
        let (_, logs) = frame(
            &mut d,
            vec![egui::Event::Paste("Морковь\t7\r\nСвёкла\t3\r\n".into())],
        );
        assert_eq!(d.data.tables["eda"].rows.len(), n + 2);
        assert!(d.data.tables["eda"].row("svekla").is_some());
        assert_eq!(d.history().undo, Some("вставка: новых строк 2"));
        assert!(
            logs.iter()
                .any(|r| matches!(r, DataOut::Log(_, t) if t.contains("новых строк 2"))),
            "итог в консоли"
        );
        assert!(d.step("eda", true));
        assert_eq!(
            d.data.tables["eda"].rows.len(),
            n,
            "один Ctrl+Z убирает всю вставку"
        );
        let (out, _) = frame(&mut d, vec![egui::Event::Copy]);
        let copied = out.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
        let copied = copied.expect("лист в буфере");
        assert!(copied.starts_with("имя в коде\tНазвание"), "{copied}");
        assert_eq!(copied.lines().count(), n + 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.8: таблица на 5000 строк рисует только видимые строки, правка в ней доходит до
    /// таблицы, поиск и сортировка по ней работают.
    #[test]
    fn big_table_draws_only_visible_rows() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.show("eda");
        let t = d.data.tables.get_mut("eda").unwrap();
        let sample = t.rows[0].clone();
        for i in 0..5000 {
            let mut r = sample.clone();
            r.id = format!("eda_{i}");
            r.values
                .insert("lechit".into(), Value::Number((i % 100) as f64));
            t.rows.push(r);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let mut times = Vec::new();
        for _ in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let start = std::time::Instant::now();
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            times.push(start.elapsed());
            out.textures_delta.clear();
        }
        println!("кадр листа на 5003 строки: {times:?}");
        assert!(d.drawn > 5 && d.drawn < 60, "нарисовано строк: {}", d.drawn);
        d.sheet.query = "eda_49".into();
        d.sheet.cycle(order::SortBy::Column("lechit".into()));
        let shown = order::visible(&d.data.tables["eda"], &d.sheet);
        assert_eq!(shown.len(), 111, "eda_49, eda_490…499 и eda_4900…4999");
        assert_eq!(
            d.data.tables["eda"].rows[shown[0]].id, "eda_4900",
            "меньше всех лечит"
        );
        assert!(d.dirty.is_empty(), "без нажатий правок нет");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.10: с выбранными строками рисуется полоса «Задать поле», правка многих строк —
    /// один шаг отмены с подписью, другая таблица снимает выбор.
    #[test]
    fn selected_rows_bar_and_bulk_labels() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.show("eda");
        d.sheet.selected = ["yabloko", "hleb", "net_takoy"]
            .into_iter()
            .map(String::from)
            .collect();
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        for op in [bulk::Op::Set, bulk::Op::Add] {
            d.bulk.op = op;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            out.textures_delta.clear();
        }
        assert_eq!(
            d.sheet.selected.len(),
            2,
            "строки, которой нет, в выборе нет"
        );
        assert_eq!(d.bulk.column.as_deref(), Some("name"), "первый столбец");
        let before = d.data.tables["eda"].clone();
        let mut after = before.clone();
        let n = bulk::apply(
            &mut after,
            &d.sheet.selected,
            "lechit",
            bulk::Op::Add,
            Some(&Value::Number(2.0)),
        );
        assert_eq!(n, 2);
        assert_eq!(table_label(&before, &after), "правка строк: 2");
        after.rows.retain(|r| !d.sheet.selected.contains(&r.id));
        assert_eq!(table_label(&before, &after), "удаление строк: 2");
        d.show("predmety");
        assert!(d.sheet.selected.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.11: все образцы читаются и проходят проверку, таблица по образцу ложится в свою
    /// папку со свободным именем, вид блока — в `data/bloki`.
    #[test]
    fn templates_parse_and_land_in_their_folders() {
        for o in OBRAZCY {
            let t = reyvec_data::parse_table(o.text)
                .unwrap_or_else(|e| panic!("образец «{}»: {e}", o.title));
            assert!(!t.columns.is_empty(), "{}", o.title);
            let (_, problems) = Data::from_texts(&[("x.rtable", o.text)]);
            assert!(problems.is_empty(), "«{}»: {problems:?}", o.title);
        }
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        let eda = OBRAZCY.iter().position(|o| o.id == "eda").unwrap();
        d.create_from(eda);
        assert_eq!(d.open.as_deref(), Some("eda_2"), "«eda» уже есть в примере");
        assert!(tmp.join("data/eda_2.rtable").is_file());
        let boy = OBRAZCY.iter().position(|o| o.id == "boy").unwrap();
        d.create_from(boy);
        assert!(tmp.join("data/bloki/boy.rtable").is_file());
        d.reload();
        assert!(d.data.tables.contains_key("boy"), "перечитывается из bloki");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.6: скрипт с `data.eda.hleb` виден в «Где используется»; строку, которую
    /// используют, вкладка удаляет только после вопроса, а ничью — сразу.
    #[test]
    fn used_rows_are_listed_and_asked_before_delete() {
        let tmp = project();
        let script = tmp.join("scenes/scripts/hleb.luau");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "-- хлеб\nlocal h = data.eda.hleb.lechit\n").unwrap();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        d.show("eda");
        let users = d.row_users("eda", "hleb");
        assert_eq!(users, ["scenes/scripts/hleb.luau:2"]);
        assert_eq!(
            d.story.uses.of("eda", "hleb")[0].link,
            Link::line(&script, 2),
            "переход к строке скрипта"
        );
        assert!(!d.delete_rows("eda", vec!["hleb".into()]), "сначала вопрос");
        assert!(d.deleting_rows.is_some());
        assert!(d.data.tables["eda"].row("hleb").is_some());
        // Окно рисуется, карточка с «Где используется» — тоже.
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        d.view = View::Card;
        d.row = 1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            d.draw(ui);
        });
        out.textures_delta.clear();
        assert!(d.remove_rows("eda", &["hleb".into()]));
        d.deleting_rows = None;
        assert!(
            d.delete_rows("eda", vec!["pirog".into()]),
            "ничья строка — сразу"
        );
        assert!(d.data.tables["eda"].row("pirog").is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Вкладка рисуется без окна: лист, карточка, выбранный столбец.
    #[test]
    fn draws_sheet_and_card() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        draw_table(&mut d, "eda");
        // Д.12: несколько ссылок, шанс и диапазон рисуются без правок.
        draw_table(&mut d, "dobycha");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Д.13: строка с образцом — рисуется, образец переименовывается вместе с ней,
    /// удаление образца спрашивает.
    #[test]
    fn row_base_is_drawn_renamed_and_guarded() {
        let tmp = project();
        let mut d = DataUi::default();
        d.sync(Some(&tmp));
        let t = d.data.tables.get_mut("predmety").unwrap();
        t.rows.insert(
            2,
            Row {
                id: "ognenny".into(),
                base: Some("mech".into()),
                values: [("cena".into(), Value::Number(90.0))].into(),
            },
        );
        // Строка с образцом третья: её рисуют и лист, и карточка (`draw_table`).
        draw_table(&mut d, "predmety");
        d.rename_row("predmety", "mech", "mech_kuzneca").unwrap();
        let t = &d.data.tables["predmety"];
        let o = t.row("ognenny").unwrap();
        assert_eq!(o.base.as_deref(), Some("mech_kuzneca"));
        let name = t.column("name").unwrap();
        assert_eq!(t.value(o, name), Value::Text("Меч кузнеца".into()));
        let users = d.row_users("predmety", "mech_kuzneca");
        assert!(
            users.iter().any(|u| u.contains("ognenny · образец")),
            "{users:?}"
        );
        assert!(!d.delete_rows("predmety", vec!["mech_kuzneca".into()]));
        d.save_dirty();
        let text = std::fs::read_to_string(tmp.join("data/predmety.rtable")).unwrap();
        assert!(text.contains("base: \"mech_kuzneca\""), "{text}");
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn draw_table(d: &mut DataUi, table: &str) {
        d.open = Some(table.into());
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        for (view, column) in [
            (View::Sheet, None),
            (View::Card, Some(4)),
            (View::Sheet, Some(1)),
        ] {
            d.view = view;
            d.column = column;
            d.row = 2;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                d.draw(ui);
            });
            out.textures_delta.clear();
        }
        assert!(d.dirty.is_empty(), "без нажатий правок нет");
    }
}
