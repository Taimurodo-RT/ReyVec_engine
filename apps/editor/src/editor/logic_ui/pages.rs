//! Три страницы вкладки «Логика» (ЛК.1, компоновка «В», выбор Романа 2026-12-07):
//!
//! - «Уровень» — сцена с панелями: предметы, их провода, детали, поведения и настройки;
//! - «Поведения» — библиотека поведений проекта слева и код открытого на всё место;
//! - «Журнал игры» — что происходило во время игры (ЛК.7, пока описание).
//!
//! Поведение — один файл (`.luau`; узлы и Rust встанут сюда же). Своего хранилища у
//! библиотеки нет: она показывает такие файлы проекта по группам, рядом — сколько раз их
//! используют уровни (указатель ссылок `refs`).

use std::path::{Path, PathBuf};

use egui::{Id, RichText, Ui};

use super::super::luau_tree;
use super::super::menu;
use super::super::theme::*;
use super::super::ui::Action;

/// Страница вкладки «Логика».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Level,
    Behaviours,
    Journal,
}

impl Page {
    pub(crate) const ALL: [Page; 3] = [Page::Level, Page::Behaviours, Page::Journal];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Page::Level => "Уровень",
            Page::Behaviours => "Поведения",
            Page::Journal => "Журнал игры",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Page::Level => "Предметы уровня: провода, детали, поведения и их настройки",
            Page::Behaviours => "Поведения проекта: код и где они стоят",
            Page::Journal => "Что происходило во время игры: сигналы и значения",
        }
    }
}

/// Полоса страниц над вкладкой. Ответ — выбранная страница, если её сменили.
pub(crate) fn page_bar(ui: &mut Ui, page: Page) -> Option<Page> {
    let mut out = None;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_M;
        for p in Page::ALL {
            let on = p == page;
            let text = RichText::new(p.title()).color(if on { TEXT } else { TEXT_DIM });
            if ui
                .selectable_label(on, text)
                .on_hover_text(p.hint())
                .clicked()
                && !on
            {
                out = Some(p);
            }
        }
        ui.add_space(GAP_XL);
        ui.label(RichText::new(page.hint()).small().color(MUTED));
    });
    out
}

/// Группа библиотеки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    /// Скрипт предмета: движок зовёт его функции сам (`update`, `on_touch`…).
    Objects,
    /// Общий модуль: функции для других скриптов.
    Modules,
    /// Скрипт экрана интерфейса (`ui/*.luau`).
    Screens,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Group::Objects => "Поведения предметов",
            Group::Modules => "Общие модули",
            Group::Screens => "Скрипты экранов",
        }
    }
}

/// Поведение в библиотеке.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub path: PathBuf,
    /// Путь от папки проекта через `/`.
    pub rel: String,
    pub group: Group,
    /// Сколько файлов (уровней, других скриптов) на него ссылается; `None` — указатель ещё
    /// строится.
    pub uses: Option<usize>,
}

impl Entry {
    /// Имя без папки и `.luau` / `.rlogic`.
    pub(crate) fn name(&self) -> &str {
        let file = self.rel.rsplit('/').next().unwrap_or(&self.rel);
        file.strip_suffix(".luau")
            .or_else(|| file.strip_suffix(".rlogic"))
            .unwrap_or(file)
    }

    /// Поведение собрано узлами (`.rlogic`).
    pub(crate) fn is_nodes(&self) -> bool {
        self.rel.ends_with(".rlogic")
    }
}

/// Папки, где поведений не ищем: служебные и сборка.
fn skipped(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "dist" || name == "node_modules"
}

/// Группа файла по месту и тексту.
fn group_of(rel: &str, text: &str) -> Group {
    if rel.ends_with(".rlogic") {
        Group::Objects
    } else if rel.starts_with("ui/") || rel.contains("/ui/") {
        Group::Screens
    } else if luau_tree::outline(text).iter().any(|f| f.engine) || text.contains("params") {
        Group::Objects
    } else {
        Group::Modules
    }
}

/// Все поведения проекта (`.luau` и узлы `.rlogic` до 5 уровней вглубь), по группам и
/// имени.
pub(crate) fn find(project: &Path) -> Vec<Entry> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Entry>) {
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for e in list.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if depth < 5 && !skipped(&name) {
                    walk(root, &p, depth + 1, out);
                }
            } else if p.extension().is_some_and(|x| x == "luau" || x == "rlogic")
                && let Ok(rel) = p.strip_prefix(root)
            {
                let rel = rel.to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                let users = super::super::refs::users_of(root, &p);
                let uses = users.as_ref().map(|u| super::super::refs::by_file(u).len());
                // Скрипт экрана — тот, что назван строкой `script(…)` в файле экрана.
                let screen = users
                    .iter()
                    .flatten()
                    .any(|u| u.file.extension().is_some_and(|x| x == "rui"));
                out.push(Entry {
                    group: if screen {
                        Group::Screens
                    } else {
                        group_of(&rel, &text)
                    },
                    path: p,
                    rel,
                    uses,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(project, project, 0, &mut out);
    out.sort_by(|a, b| (a.group, a.name()).cmp(&(b.group, b.name())));
    out
}

/// Библиотека, перечитывается раз в 2 с.
/// Забыть список: после нового файла он соберётся заново.
fn forget(ui: &Ui) {
    type Cached = (PathBuf, f64, Vec<Entry>);
    ui.data_mut(|d| d.remove_temp::<Cached>(Id::unique("logic-library")));
}

fn cached(ui: &Ui, project: &Path) -> Vec<Entry> {
    let id = Id::unique("logic-library");
    let now = ui.input(|i| i.time);
    type Cached = (PathBuf, f64, Vec<Entry>);
    if let Some((k, at, list)) = ui.data(|d| d.get_temp::<Cached>(id))
        && k == project
        && now - at < 2.0
    {
        return list;
    }
    let list = find(project);
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (project.to_path_buf(), now, list.clone())));
    list
}

/// Папка, где лежат поведения проекта: `scenes/` (скрипты лежат рядом со сценами и
/// ставятся предметам путём от папки сцены), иначе корень проекта.
fn scripts_home(project: &Path) -> PathBuf {
    let scenes = project.join("scenes");
    if scenes.is_dir() {
        scenes
    } else {
        project.to_owned()
    }
}

/// «+»: новое поведение из образца в `scripts/` папки сцен; сразу открывается (ЛК.5).
fn new_behaviour(ui: &mut Ui, project: &Path, actions: &mut Vec<Action>) {
    ui.menu_button(RichText::new("+").color(ACCENT), |ui| {
        ui.set_min_width(240.0);
        let dir = scripts_home(project);
        let rel = super::scripts::new_script_name(&dir, "povedenie");
        ui.label(
            RichText::new(format!("Новое поведение → {rel}"))
                .small()
                .color(MUTED),
        );
        for t in &super::scripts::TEMPLATES {
            if ui.button(t.title).on_hover_text(t.hint).clicked() {
                if !ui.ctx().will_discard() {
                    match super::scripts::create_script(&dir, &rel, t) {
                        Ok(p) => {
                            super::scripts::forget(ui);
                            forget(ui);
                            actions.push(Action::OpenScript(p));
                        }
                        Err(e) => actions.push(Action::Log(e)),
                    }
                }
                ui.close();
            }
        }
        ui.separator();
        let nodes_rel = rel.replace(".luau", ".rlogic");
        if ui
            .button("Узлами")
            .on_hover_text(format!(
                "Пустой граф узлов с событием «Когда коснулся» → {nodes_rel}"
            ))
            .clicked()
        {
            if !ui.ctx().will_discard() {
                let t = super::scripts::Template {
                    title: "Узлами",
                    hint: "",
                    text: crate::editor::logic_nodes::STARTER,
                };
                match super::scripts::create_script(&dir, &nodes_rel, &t) {
                    Ok(p) => {
                        forget(ui);
                        actions.push(Action::OpenScript(p));
                    }
                    Err(e) => actions.push(Action::Log(e)),
                }
            }
            ui.close();
        }
        // Образцы врагов и ловушек узлами (демо-платформер): обычные узлы, можно менять.
        ui.label(RichText::new("Образцы узлами").small().color(MUTED));
        for sample in &crate::editor::logic_samples::SAMPLES {
            if ui.button(sample.title).on_hover_text(sample.hint).clicked() {
                if !ui.ctx().will_discard() {
                    let rel = super::scripts::new_file_name(&dir, sample.stem, "rlogic");
                    let made = crate::editor::logic_samples::file_text(sample)
                        .and_then(|text| super::scripts::create_file(&dir, &rel, &text));
                    match made {
                        Ok(p) => {
                            forget(ui);
                            actions.push(Action::OpenScript(p));
                        }
                        Err(e) => actions.push(Action::Log(e)),
                    }
                }
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Новое поведение из образца или узлами");
}

/// Папка скриптов проекта от его корня через `/`: `scenes/scripts`, если она есть (там
/// их создаёт «+»), иначе папка сцен или корень. Корень дерева слева (ЛН.2).
pub(crate) fn scripts_root(project: &Path) -> String {
    let home = scripts_home(project);
    let dir = if home.join("scripts").is_dir() {
        home.join("scripts")
    } else {
        home
    };
    dir.strip_prefix(project)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Папка дерева: вложенные папки и файлы.
#[derive(Default, Debug)]
pub(crate) struct Folder<'a> {
    pub(crate) dirs: std::collections::BTreeMap<String, Folder<'a>>,
    pub(crate) files: Vec<&'a Entry>,
}

/// Дерево файлов под папкой `root` (путь от корня проекта); остальные файлы — второй
/// ответ (лежат вне папки скриптов: так их видно, пока не переехали).
pub(crate) fn tree<'a>(list: &'a [Entry], root: &str) -> (Folder<'a>, Vec<&'a Entry>) {
    let mut top = Folder::default();
    let mut outside = Vec::new();
    let prefix = if root.is_empty() {
        String::new()
    } else {
        format!("{root}/")
    };
    for e in list {
        let Some(rest) = e.rel.strip_prefix(&prefix) else {
            outside.push(e);
            continue;
        };
        let mut at = &mut top;
        let parts: Vec<&str> = rest.split('/').collect();
        for dir in &parts[..parts.len() - 1] {
            at = at.dirs.entry((*dir).to_owned()).or_default();
        }
        at.files.push(e);
    }
    (top, outside)
}

/// Левая колонка страницы «Поведения» (ЛН.2): дерево папки скриптов, как в «Ассетах»,
/// только скрипты. Щелчок открывает файл в середине. Поиск — плоский список.
pub(crate) fn library(
    ui: &mut Ui,
    project: Option<&Path>,
    open: Option<&Path>,
    dirty: &[PathBuf],
    actions: &mut Vec<Action>,
) {
    let Some(project) = project else {
        ui.label(RichText::new("Откройте проект.").color(MUTED));
        return;
    };
    let id = Id::unique("logic-library-search");
    let mut search = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        new_behaviour(ui, project, actions);
        ui.add(
            crate::editor::widgets::line(&mut search)
                .hint_text("Найти скрипт")
                .desired_width(f32::INFINITY),
        );
    });
    ui.data_mut(|d| d.insert_temp(id, search.clone()));
    let needle = search.trim().to_lowercase();
    let mut list: Vec<Entry> = cached(ui, project)
        .into_iter()
        .filter(|e| needle.is_empty() || e.rel.to_lowercase().contains(&needle))
        .collect();
    if list.is_empty() {
        ui.add_space(GAP_L);
        let text = if needle.is_empty() {
            "В проекте нет скриптов. Новый — кнопкой «+» выше или «+ Поведение» в карточке \
             предмета на странице «Уровень»."
        } else {
            "Ничего не нашлось."
        };
        ui.label(RichText::new(text).color(MUTED));
        return;
    }
    list.sort_by(|a, b| a.rel.cmp(&b.rel));
    let root = scripts_root(project);
    let mut cx = Cx {
        project,
        open,
        dirty,
        actions,
    };
    egui::ScrollArea::vertical()
        .id_salt("logic-library")
        .auto_shrink(false)
        .show(ui, |ui| {
            if !needle.is_empty() {
                for e in &list {
                    file_row(ui, e, &mut cx, true);
                }
                return;
            }
            let (top, outside) = tree(&list, &root);
            let title = root.rsplit('/').next().unwrap_or("").to_owned();
            crate::editor::widgets::fold(RichText::new(if title.is_empty() {
                "Проект".to_owned()
            } else {
                title
            }))
            .id_salt(("logic-tree", root.as_str()))
            .default_open(true)
            .show(ui, |ui| folder_ui(ui, &top, &root, &mut cx))
            .header_response
            .on_hover_text(format!(
                "Папка скриптов проекта: {root}. В «Ассетах» это та же папка"
            ));
            if !outside.is_empty() {
                crate::editor::widgets::fold(RichText::new("Вне папки скриптов").color(TEXT_DIM))
                    .id_salt("logic-tree-outside")
                    .default_open(true)
                    .show(ui, |ui| {
                        for e in outside {
                            file_row(ui, e, &mut cx, true);
                        }
                    });
            }
        });
    delete_dialog(ui, &mut cx);
}

/// Что нужно строкам дерева: проект, открытый файл, файлы с несохранёнными правками и
/// куда класть просьбы.
struct Cx<'a> {
    project: &'a Path,
    open: Option<&'a Path>,
    dirty: &'a [PathBuf],
    actions: &'a mut Vec<Action>,
}

/// Что спросили у файла из меню: переименовать (путь, новое имя без расширения) или
/// удалить (ждёт подтверждения).
#[derive(Clone, Debug)]
enum Ask {
    Rename(PathBuf, String),
    Delete(PathBuf),
}

fn ask_id() -> Id {
    Id::unique("logic-tree-ask")
}

fn asked(ui: &Ui) -> Option<Ask> {
    ui.data(|d| d.get_temp::<Ask>(ask_id()))
}

fn set_ask(ui: &Ui, ask: Option<Ask>) {
    ui.data_mut(|d| match ask {
        Some(a) => {
            d.insert_temp(ask_id(), a);
        }
        None => d.remove::<Ask>(ask_id()),
    });
}

/// Папка дерева: сначала вложенные папки, потом файлы.
fn folder_ui(ui: &mut Ui, f: &Folder<'_>, path: &str, cx: &mut Cx<'_>) {
    for (name, sub) in &f.dirs {
        let path = format!("{path}/{name}");
        crate::editor::widgets::fold(RichText::new(name).color(TEXT))
            .id_salt(("logic-tree", path.as_str()))
            .default_open(true)
            .show(ui, |ui| folder_ui(ui, sub, &path, cx));
    }
    for e in &f.files {
        file_row(ui, e, cx, false);
    }
}

/// Строка файла: значок (узлы или код), имя, «экран»/«модуль», сколько раз используют.
/// Щелчок — открыть на месте текущей вкладки (если в ней нет правок), правый щелчок —
/// меню: в новой вкладке, переименовать, показать в проводнике, удалить.
fn file_row(ui: &mut Ui, e: &Entry, cx: &mut Cx<'_>, full: bool) {
    if let Some(Ask::Rename(p, name)) = asked(ui)
        && p == e.path
    {
        rename_row(ui, e, name, cx);
        return;
    }
    let on = cx.open == Some(e.path.as_path());
    let uses = match e.uses {
        Some(0) => "нигде".to_owned(),
        Some(n) => format!("×{n}"),
        None => String::new(),
    };
    // Подсветка наведения под строкой: место под неё берётся до рисования строки.
    let hover_bg = ui.painter().add(egui::Shape::Noop);
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_S;
            let (icon_at, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            let (icon, color) = if e.is_nodes() {
                ("workflow", KIND_SCRIPT)
            } else {
                ("file-code", SELECT)
            };
            super::super::icons::paint(ui.painter(), icon_at.center(), icon, color);
            let name = if full { e.rel.as_str() } else { e.name() };
            let _ = ui.selectable_label(
                on,
                RichText::new(name).color(if on { ACCENT } else { TEXT }),
            );
            let tag = match e.group {
                Group::Objects => "",
                Group::Modules => "модуль",
                Group::Screens => "экран",
            };
            if !tag.is_empty() {
                ui.label(RichText::new(tag).small().color(MUTED));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(uses).small().color(MUTED))
                    .on_hover_text("Сколько файлов (уровней, экранов, скриптов) его используют")
            });
        })
        .response;
    // Щелчки и меню ловит вся строка, а не только имя (КМ.4): правый щелчок по значку,
    // подписи «экран» или пустому месту строки тоже открывает меню.
    let r = ui.interact(
        r.rect,
        Id::unique(("logic-file-row", &e.path)),
        egui::Sense::click(),
    );
    if r.hovered() || menu::is_open(&r) {
        ui.painter().set(
            hover_bg,
            egui::Shape::rect_filled(r.rect.expand(1.0), RADIUS_S, HOVER),
        );
    }
    let hint = format!("{}\n{}\nПравый щелчок — меню файла", e.rel, e.group.title());
    let r = r.on_hover_text(hint);
    if r.clicked() {
        cx.actions.push(Action::OpenScriptHere(e.path.clone()));
    }
    menu::show(&r, |m| {
        if m.item("square-plus", "Открыть в новой вкладке").clicked() {
            cx.actions.push(Action::OpenScript(e.path.clone()));
        }
        if m.item("pencil", "Переименовать…").clicked() {
            set_ask(
                m.ui(),
                Some(Ask::Rename(e.path.clone(), e.name().to_owned())),
            );
        }
        m.separator();
        if m.item("folder-search", "Показать в проводнике Windows")
            .clicked()
        {
            cx.actions.push(Action::ShowInFolder(e.path.clone()));
        }
        m.separator();
        if m.item("trash", "Удалить…").danger().clicked() {
            set_ask(m.ui(), Some(Ask::Delete(e.path.clone())));
        }
    });
}

/// Строка в режиме переименования: поле с именем без расширения. Enter — переименовать,
/// Esc — отмена.
fn rename_row(ui: &mut Ui, e: &Entry, mut name: String, cx: &mut Cx<'_>) {
    let r = ui
        .horizontal(|ui| {
            ui.add_space(16.0 + GAP_S);
            ui.add(
                crate::editor::widgets::line(&mut name)
                    .id(Id::unique("logic-tree-rename"))
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if !r.has_focus() && !r.lost_focus() {
        r.request_focus();
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        set_ask(ui, None);
        return;
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        set_ask(ui, None);
        match rename_script(cx.project, &e.path, &name, cx.dirty) {
            Ok((to, note)) => {
                forget(ui);
                cx.actions.push(Action::ScriptMoved {
                    from: e.path.clone(),
                    to: Some(to),
                    note,
                });
            }
            Err(why) => cx.actions.push(Action::Log(why)),
        }
        return;
    }
    if r.lost_focus() {
        // Щёлкнули мимо — передумали.
        set_ask(ui, None);
        return;
    }
    set_ask(ui, Some(Ask::Rename(e.path.clone(), name)));
}

/// Переименовать скрипт: новое имя без расширения, расширение остаётся. Ссылки в сценах
/// исправляются (как в «Ассетах»); места в скриптах и экранах, которые сами не правятся,
/// называются в ответе. Ответ — новый путь и строка для консоли.
pub(crate) fn rename_script(
    project: &Path,
    path: &Path,
    stem: &str,
    dirty: &[PathBuf],
) -> Result<(PathBuf, String), String> {
    let stem = stem.trim();
    let ext = path
        .extension()
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = if ext.is_empty() {
        stem.to_owned()
    } else {
        format!("{stem}.{ext}")
    };
    if path
        .file_name()
        .is_some_and(|n| n.to_string_lossy() == name)
    {
        return Err("Имя то же".into());
    }
    super::super::project_files::check_name(&name)?;
    if dirty.iter().any(|d| d == path) {
        return Err(format!(
            "В «{}» есть несохранённые правки: сохраните (Ctrl+S), потом переименуйте",
            super::super::project_files::file_name(path)
        ));
    }
    let to = path.with_file_name(&name);
    if to.exists() {
        return Err(format!("«{name}» уже есть в этой папке"));
    }
    let moves = vec![(path.to_path_buf(), to.clone())];
    let unfixed = super::super::project_files::unfixed_refs(project, &moves);
    super::super::project_files::move_all(project, moves)?;
    let mut note = format!("Переименовано в «{name}»");
    if !unfixed.is_empty() {
        let places: Vec<String> = unfixed
            .iter()
            .map(|(f, line)| {
                let rel = f
                    .strip_prefix(project)
                    .map(|r| r.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| super::super::project_files::file_name(f));
                format!("{rel}:{line}")
            })
            .collect();
        note.push_str(&format!(
            ". Пути в скриптах и экранах не правятся сами, поправьте руками: {}",
            places.join(", ")
        ));
    }
    super::super::refs::invalidate();
    Ok((to, note))
}

/// Подтверждение удаления: файл уходит в корзину проекта (`.trash`), его можно вернуть
/// в «Ассетах».
fn delete_dialog(ui: &mut Ui, cx: &mut Cx<'_>) {
    let Some(Ask::Delete(path)) = asked(ui) else {
        return;
    };
    let name = super::super::project_files::file_name(&path);
    let uses = super::super::refs::users_of(cx.project, &path)
        .map(|u| super::super::refs::by_file(&u).len())
        .unwrap_or(0);
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("logic-tree-delete")).show(ui.ctx(), |ui| {
        ui.set_width(380.0);
        ui.label(
            RichText::new(format!("Удалить «{name}»?"))
                .size(FONT_HEADING)
                .color(TEXT),
        );
        ui.add_space(GAP_S);
        ui.label(
            RichText::new("Файл уйдёт в корзину проекта, вернуть его можно в «Ассетах».")
                .color(TEXT_DIM),
        );
        if uses > 0 {
            ui.label(
                RichText::new(format!(
                    "Его используют файлов: {uses} — там он станет «нет файла»."
                ))
                .color(WARN),
            );
        }
        if cx.dirty.contains(&path) {
            ui.label(RichText::new("Несохранённые правки пропадут.").color(WARN));
        }
        ui.add_space(GAP_L);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Удалить").color(BAD)).clicked() {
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
    let Some(yes) = answer else {
        return;
    };
    set_ask(ui, None);
    if !yes {
        return;
    }
    match super::super::project_files::trash(cx.project, std::slice::from_ref(&path)) {
        Ok(_) => {
            forget(ui);
            super::super::refs::invalidate();
            cx.actions.push(Action::ScriptMoved {
                from: path,
                to: None,
                note: format!("«{name}» удалён в корзину проекта"),
            });
        }
        Err(e) => cx.actions.push(Action::Log(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_place_and_text() {
        assert_eq!(
            group_of("ui/demo.luau", "function back() end"),
            Group::Screens
        );
        assert_eq!(
            group_of("scenes/scripts/coin.luau", "function update(dt)\nend\n"),
            Group::Objects
        );
        assert_eq!(
            group_of("scenes/scripts/a.luau", "params { d = seconds(1) }"),
            Group::Objects
        );
        assert_eq!(
            group_of(
                "scenes/scripts/util.luau",
                "local M = {}\nfunction M.clamp(x) return x end\nreturn M\n"
            ),
            Group::Modules
        );
    }

    #[test]
    fn project_behaviours_are_found() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let list = find(&root);
        let names: Vec<&str> = list.iter().map(Entry::name).collect();
        assert!(
            names.contains(&"coin") && names.contains(&"beetle"),
            "{names:?}"
        );
        let demo = list.iter().find(|e| e.rel == "ui/demo.luau").unwrap();
        assert_eq!(demo.group, Group::Screens);
        let coin = list.iter().find(|e| e.name() == "coin").unwrap();
        assert_eq!(coin.group, Group::Objects);
        // Группы идут по порядку: предметы, модули, экраны.
        assert!(list.windows(2).all(|w| w[0].group <= w[1].group));
    }

    #[test]
    fn scripts_tree_has_folders_and_outside() {
        let e = |rel: &str| Entry {
            path: PathBuf::from(rel),
            rel: rel.to_owned(),
            group: Group::Objects,
            uses: None,
        };
        let list = vec![
            e("scenes/scripts/coin.luau"),
            e("scenes/scripts/ekrany/shop.rlogic"),
            e("ui/demo.luau"),
        ];
        let (top, outside) = tree(&list, "scenes/scripts");
        assert_eq!(top.files.len(), 1);
        assert_eq!(top.files[0].name(), "coin");
        assert_eq!(top.dirs["ekrany"].files[0].name(), "shop");
        assert_eq!(outside.len(), 1);
        assert_eq!(outside[0].rel, "ui/demo.luau");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(scripts_root(&root), "scenes/scripts");
    }

    #[test]
    fn renaming_a_script_keeps_extension_and_fixes_the_scene() {
        let dir = std::env::temp_dir().join(format!("reyvec-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let scripts = dir.join("scenes/scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        let old = scripts.join("lovushka.luau");
        std::fs::write(&old, "function update(me, hero, dt) end\n").unwrap();
        let scene = dir.join("scenes/room.rscene");
        std::fs::write(
            &scene,
            "(objects: [(name: \"a\", behaviours: [(file: \"scripts/lovushka.luau\")])])\n",
        )
        .unwrap();
        // С несохранёнными правками — не трогаем.
        let refused = rename_script(&dir, &old, "trap", std::slice::from_ref(&old));
        assert!(refused.unwrap_err().contains("несохранённые"));
        assert!(
            rename_script(&dir, &old, "lovushka", &[]).is_err(),
            "то же имя"
        );
        let (to, note) = rename_script(&dir, &old, "trap", &[]).unwrap();
        assert_eq!(to, scripts.join("trap.luau"));
        assert!(to.exists() && !old.exists());
        assert!(note.contains("trap.luau"), "{note}");
        let text = std::fs::read_to_string(&scene).unwrap();
        assert!(
            text.contains("scripts/trap.luau"),
            "ссылка в сцене исправлена: {text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
