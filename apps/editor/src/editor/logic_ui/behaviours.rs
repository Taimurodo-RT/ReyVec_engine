//! Карточка «Поведения» предмета на странице «Уровень» (ЛК.2, формат ЛА.2): какие
//! поведения стоят на предмете и их настройки.
//!
//! Настройки поведение объявляет вверху своего файла: `params { delay = seconds(0.5,
//! "Задержка") }`. Редактор читает это деревом, без запуска (`luau_tree::declared`), и
//! показывает поле по виду: секунды и числа — тянуть мышью, да/нет — флажок, текст и звук —
//! поле, предмет — список предметов сцены. Значение пишется в файл уровня:
//! `behaviours: [(file: "scripts/lovushka.luau", params: {"delay": 1.0})]`. Не трогали —
//! в файле его нет, берётся значение по умолчанию из скрипта.

use std::collections::BTreeMap;
use std::path::Path;

use egui::{Id, RichText, Ui};
use reyvec_scene::Behaviour;
use reyvec_scene::{NodeDesc, Prop, SceneFile};

use super::super::doc::{Change, Edit};
use super::super::luau_tree::{self, Declared, ParamSeen};
use super::super::ron_edit::string;
use super::super::theme::*;
use super::super::ui::{Action, FieldEdit, card, num_field};
use super::scripts::{TEMPLATES, create_script, new_script_name, scripts};
use super::{commit_field, prop_text};

/// Поле `behaviours` целиком; пусто — поле убрать.
pub(crate) fn behaviours_text(list: &[Behaviour]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let items: Vec<String> = list
        .iter()
        .map(|b| {
            if b.params.is_empty() {
                format!("(file: {})", string(&b.file))
            } else {
                let params: Vec<String> = b
                    .params
                    .iter()
                    .map(|(k, v)| format!("{}: {}", string(k), prop_text(v)))
                    .collect();
                format!(
                    "(file: {}, params: {{{}}})",
                    string(&b.file),
                    params.join(", ")
                )
            }
        })
        .collect();
    Some(format!("[{}]", items.join(", ")))
}

/// Поле `knobs` целиком (Ил.9б); пусто — поле убрать.
pub(crate) fn knobs_text(all: &BTreeMap<String, Prop>) -> Option<String> {
    if all.is_empty() {
        return None;
    }
    let items: Vec<String> = all
        .iter()
        .map(|(k, v)| format!("{}: {}", string(k), prop_text(v)))
        .collect();
    Some(format!("{{{}}}", items.join(", ")))
}

/// Значение по умолчанию из текста `params { }`: `0.5`, `true`, `"дверь"`.
pub(crate) fn default_of(p: &ParamSeen) -> Prop {
    let d = p.default.trim();
    match p.kind {
        "flag" => Prop::Flag(d == "true"),
        "seconds" | "number" => Prop::Number(d.parse().unwrap_or(0.0)),
        _ => Prop::Text(d.trim_matches('"').to_owned()),
    }
}

/// Объявления файла поведения, перечитываются раз в 2 с.
fn declared_of(ui: &Ui, path: &Path) -> Option<Declared> {
    let id = Id::unique(("behaviour-declared", path));
    let now = ui.input(|i| i.time);
    type Cached = (f64, Option<Declared>);
    if let Some((at, d)) = ui.data(|d| d.get_temp::<Cached>(id))
        && now - at < 2.0
    {
        return d;
    }
    let d = std::fs::read_to_string(path).ok().map(|t| {
        let text = crate::editor::logic_nodes::luau_text(path, &t).unwrap_or_default();
        luau_tree::declared(&text)
    });
    ui.data_mut(|m| m.insert_temp::<Cached>(id, (now, d.clone())));
    d
}

/// Имя поведения для показа: файл без папки и `.luau` (`.rlogic`).
fn short(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.strip_suffix(".luau")
        .or_else(|| name.strip_suffix(".rlogic"))
        .unwrap_or(name)
}

/// Карточка «Поведения» выбранного предмета.
pub(crate) fn behaviours_card(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    file: &SceneFile,
    knobs: Option<&BTreeMap<String, Prop>>,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let Some(dir) = file.dir.as_deref() else {
        return;
    };
    // Копия детали (Ил.9б): поведения — детали, настройки — ручки этой копии.
    let copy = knobs.is_some();
    let mut next_knobs: Option<(BTreeMap<String, Prop>, bool)> = None;
    card(
        ui,
        if copy {
            "Поведения и ручки"
        } else {
            "Поведения"
        },
        |ui| {
            if copy && !node.behaviour_list().unwrap_or_default().is_empty() {
                ui.label(
                    RichText::new(
                        "Поведения из детали. Их настройки — ручки: меняются только у этой копии, \
                     оранжевые заданы здесь.",
                    )
                    .small()
                    .color(TEXT_DIM),
                );
            }
            if path.len() != 1 {
                ui.label(
                    RichText::new("Поведения бывают только у предмета верхнего уровня.")
                        .small()
                        .color(MUTED),
                );
                return;
            }
            // Мозг (Ил.10б): снять поведения, не стирая их; у копии детали — её поведения.
            let brain = |value: Option<&str>| Action::Edit {
                edit: Edit {
                    path: path.to_vec(),
                    change: Change::Field {
                        field: "brain",
                        value: value.map(str::to_owned),
                    },
                },
                commit: true,
            };
            if !node.brain {
                let n = node.behaviours.len() + usize::from(node.script.is_some());
                ui.label(
                    RichText::new(format!(
                        "Мозг снят: предмет только выглядит. Поведений в файле: {n}, они не \
                         работают."
                    ))
                    .small()
                    .color(WARN),
                );
                if ui
                    .add_enabled(editing, crate::editor::widgets::mini("Вернуть мозг"))
                    .clicked()
                {
                    actions.push(brain(None));
                }
                return;
            }
            let list = node.behaviour_list().unwrap_or_default();
            if !list.is_empty()
                && ui
                    .add_enabled(editing, crate::editor::widgets::mini("Снять мозг"))
                    .on_hover_text(
                        "Поведения перестают работать, но остаются: «Вернуть мозг» включит их",
                    )
                    .clicked()
            {
                actions.push(brain(Some("false")));
            }
            let mut next: Option<(Vec<Behaviour>, bool)> = None;
            if list.is_empty() {
                ui.label(
                    RichText::new(
                        "Нет поведений. Простое — проводом, хитрое — поведением: скрипт решает, \
                     что делает предмет.",
                    )
                    .small()
                    .color(MUTED),
                );
            }
            let names: Vec<&str> = file
                .nodes
                .iter()
                .map(|n| n.name.as_str())
                .filter(|n| !n.is_empty())
                .collect();
            for (i, b) in list.iter().enumerate() {
                let full = dir.join(&b.file);
                egui::Frame::NONE
                    .fill(RAISED)
                    .corner_radius(RADIUS_S)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new(format!("{{}} {}", short(&b.file))).color(ACCENT),
                                )
                                .on_hover_text(format!(
                                    "{} — открыть на странице «Поведения»",
                                    b.file
                                ))
                                .clicked()
                            {
                                actions.push(Action::OpenScript(full.clone()));
                            }
                            // Поведение узлами (Ил.9б): то же текстом Luau.
                            if b.file.ends_with(".rlogic")
                                && ui
                                    .add(crate::editor::widgets::mini("Как код"))
                                    .on_hover_text(
                                        "Тот же граф текстом Luau — так его исполняет движок",
                                    )
                                    .clicked()
                            {
                                actions.push(Action::OpenScriptCode(full.clone()));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !copy
                                        && crate::editor::widgets::cross(
                                            ui,
                                            editing,
                                            "Убрать поведение с предмета (файл остаётся)",
                                        )
                                        .clicked()
                                    {
                                        let mut all = list.clone();
                                        all.remove(i);
                                        next = Some((all, true));
                                    }
                                },
                            );
                        });
                        let Some(declared) = declared_of(ui, &full) else {
                            ui.label(
                                RichText::new(format!("Файла {} нет рядом со сценой", b.file))
                                    .small()
                                    .color(BAD),
                            );
                            return;
                        };
                        // Ошибки скрипта (проверка типов) — прямо у предмета (ЛК.4).
                        let remarks = super::problems::script_remarks(&full).unwrap_or_default();
                        for (line, text) in remarks.iter().take(3) {
                            if ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(if *line > 0 {
                                            format!("строка {line}: {text}")
                                        } else {
                                            text.clone()
                                        })
                                        .small()
                                        .color(BAD),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Открыть код")
                                .clicked()
                            {
                                actions.push(Action::OpenScript(full.clone()));
                            }
                        }
                        if remarks.len() > 3 {
                            ui.label(
                                RichText::new(format!(
                                    "и ещё {} — во вкладке «Проблемы»",
                                    remarks.len() - 3
                                ))
                                .small()
                                .color(BAD),
                            );
                        }
                        if declared.params.is_empty() && b.params.is_empty() {
                            ui.label(
                                RichText::new("Настроек нет: их объявляют в скрипте, params { }.")
                                    .small()
                                    .color(MUTED),
                            );
                        }
                        let set = |key: &str, value: Option<Prop>| {
                            let mut all = list.clone();
                            match value {
                                Some(v) => all[i].params.insert(key.to_owned(), v),
                                None => all[i].params.remove(key),
                            };
                            all
                        };
                        egui::Grid::new(("behaviour-params", path, i))
                            .num_columns(3)
                            .spacing(egui::vec2(6.0, 4.0))
                            .show(ui, |ui| {
                                for p in &declared.params {
                                    let title = if p.title.is_empty() {
                                        &p.name
                                    } else {
                                        &p.title
                                    };
                                    let own = knobs.and_then(|k| k.get(&p.name)).cloned();
                                    let color = if own.is_some() { ACCENT } else { TEXT };
                                    ui.label(RichText::new(title).color(color)).on_hover_text(
                                        format!(
                                            "{} ({}), в скрипте: me.params.{}",
                                            title, p.kind, p.name
                                        ),
                                    );
                                    let value = match knobs {
                                        Some(_) => own.clone(),
                                        None => b.params.get(&p.name).cloned(),
                                    };
                                    let shown = value
                                        .clone()
                                        .or_else(|| node.knobs.get(&p.name).cloned())
                                        .or_else(|| b.params.get(&p.name).cloned())
                                        .unwrap_or_else(|| default_of(p));
                                    if let Some(edit) = param_field(
                                        ui,
                                        (path, i, &p.name),
                                        p,
                                        &shown,
                                        &names,
                                        editing,
                                    ) {
                                        match (edit, knobs) {
                                            (ParamEdit::Set(v, commit), Some(k)) => {
                                                let mut all = k.clone();
                                                all.insert(p.name.clone(), v);
                                                next_knobs = Some((all, commit));
                                            }
                                            (ParamEdit::Set(v, commit), None) => {
                                                next = Some((set(&p.name, Some(v)), commit))
                                            }
                                            (ParamEdit::End, _) => actions.push(Action::EndEdit),
                                        }
                                    }
                                    if let (Some(k), Some(_)) = (knobs, &own) {
                                        if ui
                                            .add_enabled(editing, crate::editor::widgets::mini("↺"))
                                            .on_hover_text("Как у детали")
                                            .clicked()
                                        {
                                            let mut all = k.clone();
                                            all.remove(&p.name);
                                            next_knobs = Some((all, true));
                                        }
                                    } else if knobs.is_some() {
                                        ui.label("");
                                    } else if value.is_some() {
                                        if ui
                                            .add_enabled(editing, crate::editor::widgets::mini("↺"))
                                            .on_hover_text(format!("Как в скрипте: {}", p.default))
                                            .clicked()
                                        {
                                            next = Some((set(&p.name, None), true));
                                        }
                                    } else {
                                        ui.label("");
                                    }
                                    ui.end_row();
                                }
                            });
                        for key in b.params.keys() {
                            if declared.params.iter().any(|p| &p.name == key) {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                ui.label(
                                RichText::new(format!(
                                    "«{key}» — такой настройки в скрипте нет, движок её пропустит"
                                ))
                                .small()
                                .color(WARN),
                            );
                                if crate::editor::widgets::cross(ui, editing, "Убрать из уровня")
                                    .clicked()
                                {
                                    next = Some((set(key, None), true));
                                }
                            });
                        }
                    });
                ui.add_space(GAP_S);
            }
            if !copy {
                add_menu(ui, dir, node, &list, editing, actions, &mut next);
            }
            if let Some((all, commit)) = next_knobs.take()
                && !ui.ctx().will_discard()
            {
                actions.push(Action::Edit {
                    edit: Edit {
                        path: path.to_vec(),
                        change: Change::Field {
                            field: "knobs",
                            value: knobs_text(&all),
                        },
                    },
                    commit,
                });
            }
            if let Some((all, commit)) = next
                && !ui.ctx().will_discard()
            {
                write(path, node, &all, commit, actions);
            }
        },
    );
}

/// «+ Поведение»: скрипт из папки сцены или новый из образца.
fn add_menu(
    ui: &mut Ui,
    dir: &Path,
    node: &NodeDesc,
    list: &[Behaviour],
    editing: bool,
    actions: &mut Vec<Action>,
    next: &mut Option<(Vec<Behaviour>, bool)>,
) {
    let with = |file: String| {
        let mut all = list.to_vec();
        all.push(Behaviour {
            file,
            params: BTreeMap::new(),
            params_from: None,
        });
        all
    };
    ui.add_enabled_ui(editing, |ui| {
        ui.menu_button(RichText::new("+ Поведение").color(ACCENT), |ui| {
            ui.set_min_width(240.0);
            // Поиск по имени, как у «+ Провод»: скриптов рядом со сценой бывает много.
            let find = Id::unique(("behaviour-find", dir));
            let mut query: String = ui.data(|d| d.get_temp(find)).unwrap_or_default();
            let r = ui.add(
                crate::editor::widgets::line(&mut query)
                    .hint_text("найти скрипт")
                    .desired_width(220.0),
            );
            if !r.has_focus() && query.is_empty() {
                r.request_focus();
            }
            ui.data_mut(|d| d.insert_temp(find, query.clone()));
            let low = query.to_lowercase();
            let free: Vec<String> = scripts(ui, Some(dir))
                .into_iter()
                .filter(|s| !list.iter().any(|b| &b.file == s))
                .filter(|s| s.to_lowercase().contains(&low))
                .collect();
            if !free.is_empty() {
                ui.label(
                    RichText::new("Готовые рядом со сценой")
                        .small()
                        .color(MUTED),
                );
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        for s in free {
                            if ui.button(&s).clicked() {
                                ui.data_mut(|d| d.remove_temp::<String>(find));
                                *next = Some((with(s), true));
                                ui.close();
                            }
                        }
                    });
                ui.separator();
            }
            // Самое простое — правилами «Когда → Делай» (Ил.6б): без кода и проводов.
            let rules_rel = super::scripts::new_file_name(dir, &node.name, "rlogic");
            if ui
                .button(RichText::new("Правилами: Когда → Делай").color(ACCENT))
                .on_hover_text(format!(
                    "Новое поведение списком правил: «Когда коснулся» и что делать → {rules_rel}"
                ))
                .clicked()
            {
                if !ui.ctx().will_discard() {
                    let made = super::scripts::create_file(
                        dir,
                        &rules_rel,
                        crate::editor::logic_nodes::STARTER,
                    );
                    match made {
                        Ok(p) => {
                            super::scripts::forget(ui);
                            *next = Some((with(rules_rel.clone()), true));
                            actions.push(Action::OpenScriptRules(p));
                        }
                        Err(e) => actions.push(Action::Log(e)),
                    }
                }
                ui.close();
            }
            ui.separator();
            let rel = new_script_name(dir, &node.name);
            ui.label(
                RichText::new(format!("Новое из образца → {rel}"))
                    .small()
                    .color(MUTED),
            );
            for t in &TEMPLATES {
                if ui.button(t.title).on_hover_text(t.hint).clicked() {
                    if !ui.ctx().will_discard() {
                        match create_script(dir, &rel, t) {
                            Ok(p) => {
                                super::scripts::forget(ui);
                                *next = Some((with(rel.clone()), true));
                                actions.push(Action::OpenScript(p));
                            }
                            Err(e) => actions.push(Action::Log(e)),
                        }
                    }
                    ui.close();
                }
            }
        });
    });
}

/// Записать список поведений. Старое поле `script` уходит первым: оба сразу — ошибка
/// уровня.
fn write(
    path: &[usize],
    node: &NodeDesc,
    all: &[Behaviour],
    commit: bool,
    actions: &mut Vec<Action>,
) {
    let edit = |field: &'static str, value: Option<String>, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: Change::Field { field, value },
        },
        commit,
    };
    if node.script.is_some() {
        actions.push(edit("script", None, false));
    }
    actions.push(edit("behaviours", behaviours_text(all), commit));
}

/// Что сделали с полем настройки.
enum ParamEdit {
    Set(Prop, bool),
    End,
}

/// Поле настройки по виду.
fn param_field(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    p: &ParamSeen,
    value: &Prop,
    names: &[&str],
    editing: bool,
) -> Option<ParamEdit> {
    let id = Id::unique(("behaviour-param", salt));
    match (p.kind, value) {
        ("flag", _) => {
            let mut on = matches!(value, Prop::Flag(true));
            let r = ui.add_enabled(editing, egui::Checkbox::without_text(&mut on));
            r.changed().then_some(ParamEdit::Set(Prop::Flag(on), true))
        }
        ("seconds" | "number", _) => {
            let v = match value {
                Prop::Number(n) => *n,
                _ => 0.0,
            };
            let suffix = if p.kind == "seconds" { " с" } else { "" };
            match num_field(ui, v, 0.01, None, suffix, editing)? {
                FieldEdit::Value(x, commit) => {
                    let lo = p
                        .min
                        .unwrap_or(if p.kind == "seconds" { 0.0 } else { f64::MIN });
                    let hi = p.max.unwrap_or(f64::MAX);
                    Some(ParamEdit::Set(Prop::Number(x.clamp(lo, hi)), commit))
                }
                FieldEdit::End => Some(ParamEdit::End),
            }
        }
        ("thing", _) => {
            let now = match value {
                Prop::Text(t) => t.clone(),
                _ => String::new(),
            };
            let mut pick = now.clone();
            ui.add_enabled_ui(editing, |ui| {
                crate::editor::widgets::combo(id)
                    .selected_text(if now.is_empty() { "—" } else { now.as_str() })
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut pick, String::new(), "—");
                        for n in names {
                            ui.selectable_value(&mut pick, (*n).to_owned(), *n);
                        }
                    });
            });
            (pick != now).then_some(ParamEdit::Set(Prop::Text(pick), true))
        }
        _ => {
            let now = match value {
                Prop::Text(t) => t.clone(),
                other => prop_text(other),
            };
            commit_field(ui, id, &now, 150.0, editing).map(|t| ParamEdit::Set(Prop::Text(t), true))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(file: &str, params: &[(&str, Prop)]) -> Behaviour {
        Behaviour {
            file: file.into(),
            params: params
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
            params_from: None,
        }
    }

    #[test]
    fn behaviours_text_round_trips() {
        assert_eq!(behaviours_text(&[]), None);
        let list = vec![
            b("scripts/trap.luau", &[]),
            b(
                "scripts/blink.luau",
                &[
                    ("delay", Prop::Number(0.5)),
                    ("on", Prop::Flag(true)),
                    ("who", Prop::Text("дверь".into())),
                ],
            ),
        ];
        let text = behaviours_text(&list).unwrap();
        let scene = format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [(name: \"a\", shapes: [], behaviours: {text})])"
        );
        let file = SceneFile::parse(&scene).unwrap();
        assert_eq!(file.nodes[0].behaviours, list, "{text}");
    }

    #[test]
    fn knobs_text_writes_a_map() {
        assert_eq!(knobs_text(&BTreeMap::new()), None);
        let all = BTreeMap::from([
            ("delay".to_owned(), Prop::Number(0.3)),
            ("on".to_owned(), Prop::Flag(true)),
        ]);
        let text = knobs_text(&all).unwrap();
        let back: BTreeMap<String, Prop> = ron::from_str(&text).unwrap();
        assert_eq!(back, all);
    }

    #[test]
    fn defaults_follow_kind() {
        let p = |kind: &'static str, default: &str| ParamSeen {
            name: "x".into(),
            kind,
            default: default.into(),
            title: String::new(),
            min: None,
            max: None,
        };
        assert_eq!(default_of(&p("seconds", "0.5")), Prop::Number(0.5));
        assert_eq!(default_of(&p("flag", "true")), Prop::Flag(true));
        assert_eq!(
            default_of(&p("thing", "\"дверь\"")),
            Prop::Text("дверь".into())
        );
        assert_eq!(short("scripts/trap.luau"), "trap");
        assert_eq!(short("scripts/trap-nodes.rlogic"), "trap-nodes");
    }
}
