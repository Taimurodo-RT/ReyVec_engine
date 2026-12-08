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
    const ALL: [Group; 3] = [Group::Objects, Group::Modules, Group::Screens];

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
                let uses = super::super::refs::users_of(root, &p)
                    .map(|u| super::super::refs::by_file(&u).len());
                out.push(Entry {
                    group: group_of(&rel, &text),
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
    })
    .response
    .on_hover_text("Новое поведение из образца или узлами");
}

/// Левая колонка страницы «Поведения»: поиск и поведения проекта по группам. Щелчок
/// открывает файл в коде справа.
pub(crate) fn library(
    ui: &mut Ui,
    project: Option<&Path>,
    open: Option<&Path>,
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
            egui::TextEdit::singleline(&mut search)
                .hint_text("Поиск поведения")
                .desired_width(f32::INFINITY),
        );
    });
    ui.data_mut(|d| d.insert_temp(id, search.clone()));
    let needle = search.trim().to_lowercase();
    let list: Vec<Entry> = cached(ui, project)
        .into_iter()
        .filter(|e| needle.is_empty() || e.rel.to_lowercase().contains(&needle))
        .collect();
    if list.is_empty() {
        ui.add_space(GAP_L);
        let text = if needle.is_empty() {
            "В проекте нет поведений. Новое — кнопкой «+» выше или «+ Поведение» в карточке \
             предмета на странице «Уровень»."
        } else {
            "Ничего не нашлось."
        };
        ui.label(RichText::new(text).color(MUTED));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("logic-library")
        .auto_shrink(false)
        .show(ui, |ui| {
            for g in Group::ALL {
                let items: Vec<&Entry> = list.iter().filter(|e| e.group == g).collect();
                if items.is_empty() {
                    continue;
                }
                ui.add_space(GAP_L);
                ui.label(RichText::new(g.title()).small().color(MUTED));
                for e in items {
                    let on = open == Some(e.path.as_path());
                    let uses = match e.uses {
                        Some(0) => "нигде".to_owned(),
                        Some(n) if n % 10 == 1 && n % 100 != 11 => format!("в {n} файле"),
                        Some(n) => format!("в {n} файлах"),
                        None => String::new(),
                    };
                    let r = ui
                        .horizontal(|ui| {
                            let r = ui.selectable_label(
                                on,
                                RichText::new(e.name()).color(if on { ACCENT } else { TEXT }),
                            );
                            if e.is_nodes() {
                                ui.label(RichText::new("узлы").small().color(MUTED));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| ui.label(RichText::new(uses).small().color(MUTED)),
                            );
                            r
                        })
                        .inner;
                    if r.on_hover_text(&e.rel).clicked() {
                        actions.push(Action::OpenScript(e.path.clone()));
                    }
                }
            }
        });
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
}
