//! Вкладка «Управление» внизу «Логики» (Л.6): свои действия сцены и клавиши встроенных.
//!
//! Свои действия — поле `actions` файла сцены (9.13в): имя и до 4 клавиш по умолчанию.
//! Скрипт узнаёт нажатие так: `input.pressed("фара")`, `input.held("фара")`. Клавиша,
//! которую уже держит встроенное действие героя (прыжок, удар…), своему действию не
//! достанется — такие клавиши в списке серые. Встроенные действия меняются в настройках
//! управления игрока (`controls.ron`), здесь они только показаны.

use egui::{Id, RichText, Ui, vec2};
use reyvec_app::for_editor::{Controls, builtin_keys, key_taken_by, scene_key_names};
use reyvec_scene::{GameActionDesc, SceneFile};

use super::super::doc::{Change, Edit};
use super::super::ron_edit::string;
use super::super::theme::*;
use super::super::ui::{Action, card};
use super::commit_field;

/// Сколько своих действий может быть у сцены (как в движке).
const MAX_ACTIONS: usize = reyvec_scene::game::GAME_ACTIONS;
/// Сколько клавиш у одного действия.
const MAX_KEYS: usize = 4;

/// Текст поля `actions`: `[(name: "фара", keys: ["F"])]`.
pub(crate) fn actions_text(list: &[GameActionDesc]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|a| {
            let keys: Vec<String> = a.keys.iter().map(|k| string(k)).collect();
            format!("(name: {}, keys: [{}])", string(&a.name), keys.join(", "))
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// Что не так с именем действия `name` среди `list` (кроме номера `skip`).
pub(crate) fn name_problem(
    list: &[GameActionDesc],
    skip: Option<usize>,
    name: &str,
) -> Option<String> {
    if name.is_empty() || name.chars().count() > 32 || name.trim() != name {
        return Some("Имя — от 1 до 32 знаков без пробелов по краям".into());
    }
    if reyvec_scene::game::Action::parse(name).is_some() {
        return Some(format!("«{name}» — уже встроенное действие"));
    }
    if list
        .iter()
        .enumerate()
        .any(|(i, a)| Some(i) != skip && a.name == name)
    {
        return Some(format!("Действие «{name}» уже есть"));
    }
    None
}

/// Свободное имя нового действия: «действие», «действие2»…
fn free_name(list: &[GameActionDesc]) -> String {
    (1..)
        .map(|i| match i {
            1 => "действие".to_owned(),
            i => format!("действие{i}"),
        })
        .find(|n| list.iter().all(|a| &a.name != n))
        .unwrap_or_default()
}

/// Кто держит клавишу `key`: встроенное действие или другое своё (не `skip`).
fn key_holder(
    controls: Option<&Controls>,
    list: &[GameActionDesc],
    skip: usize,
    key: &str,
) -> Option<String> {
    if let Some(a) = controls.and_then(|c| key_taken_by(c, key)) {
        return Some(format!("у встроенного «{a}»"));
    }
    let low = key.to_lowercase();
    list.iter()
        .enumerate()
        .find(|(i, a)| *i != skip && a.keys.iter().any(|k| k.to_lowercase() == low))
        .map(|(_, a)| format!("у своего «{}»", a.name))
}

/// Вкладка «Управление».
pub(crate) fn controls_tab(
    ui: &mut Ui,
    file: Option<&SceneFile>,
    controls: Option<&Controls>,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() * 0.6).max(320.0));
            match file {
                Some(file) => own_actions(ui, file, controls, editing, actions),
                None => {
                    ui.label(RichText::new("Откройте уровень 2D.").color(MUTED));
                }
            }
        });
        ui.add_space(GAP_L);
        ui.vertical(|ui| builtin(ui, controls));
    });
}

fn own_actions(
    ui: &mut Ui,
    file: &SceneFile,
    controls: Option<&Controls>,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let list = &file.actions;
    let set = |next: Vec<GameActionDesc>| Action::Edit {
        edit: Edit {
            path: Vec::new(),
            change: Change::Scene {
                field: "actions",
                value: actions_text(&next),
            },
        },
        commit: true,
    };
    let salt = Id::unique("logic-own-actions");
    card(ui, "Свои действия сцены", |ui| {
        ui.label(
            RichText::new(
                "Кнопка, которую игрок жмёт, а скрипт узнаёт: input.pressed(\"имя\"). \
                 Клавиши — по умолчанию; игрок может поменять их в настройках.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(GAP_S);
        let mut problem: Option<String> = ui.data(|d| d.get_temp(salt.with("problem")));
        let names = scene_key_names();
        for (i, a) in list.iter().enumerate() {
            let row = salt.with(i);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if let Some(new) = commit_field(ui, row.with("name"), &a.name, 130.0, editing) {
                    match name_problem(list, Some(i), &new) {
                        Some(p) => problem = Some(p),
                        None => {
                            problem = None;
                            let mut next = list.clone();
                            next[i].name = new;
                            actions.push(set(next));
                        }
                    }
                }
                for (k, key) in a.keys.iter().enumerate() {
                    let held = key_holder(controls, list, i, key);
                    let text = RichText::new(format!("{key}  ×")).color(if held.is_some() {
                        BAD
                    } else {
                        TEXT
                    });
                    let mut b = ui.add_enabled(editing, crate::editor::widgets::mini(text));
                    b = match &held {
                        Some(h) => b.on_hover_text(format!(
                            "Клавиша уже {h}: этому действию не достанется. Щелчок — убрать"
                        )),
                        None => b.on_hover_text("Убрать клавишу"),
                    };
                    if b.clicked() {
                        let mut next = list.clone();
                        next[i].keys.remove(k);
                        actions.push(set(next));
                    }
                }
                if a.keys.len() < MAX_KEYS {
                    ui.add_enabled_ui(editing, |ui| {
                        ui.menu_button(RichText::new("+ клавиша").color(ACCENT), |ui| {
                            ui.set_min_width(200.0);
                            egui::ScrollArea::vertical()
                                .max_height(320.0)
                                .show(ui, |ui| {
                                    for name in &names {
                                        let held = key_holder(controls, list, i, name);
                                        let own =
                                            a.keys.iter().any(|k| k.eq_ignore_ascii_case(name));
                                        let r = ui.add_enabled(
                                            held.is_none() && !own,
                                            egui::Button::new(*name),
                                        );
                                        if let Some(h) = &held {
                                            r.clone()
                                                .on_disabled_hover_text(format!("Занята: {h}"));
                                        }
                                        if r.clicked() {
                                            let mut next = list.clone();
                                            next[i].keys.push((*name).to_owned());
                                            actions.push(set(next));
                                            ui.close();
                                        }
                                    }
                                });
                        });
                    });
                }
                if a.keys.is_empty() {
                    ui.label(RichText::new("без клавиши").small().color(MUTED));
                }
                if ui
                    .add_enabled(editing, crate::editor::widgets::mini("Убрать"))
                    .on_hover_text("Убрать действие из сцены (скрипты с ним перестанут его видеть)")
                    .clicked()
                {
                    let mut next = list.clone();
                    next.remove(i);
                    actions.push(set(next));
                }
            });
        }
        if list.is_empty() {
            ui.label(RichText::new("Своих действий нет.").color(MUTED));
        }
        if let Some(p) = &problem {
            ui.label(RichText::new(p).small().color(BAD));
        }
        ui.data_mut(|d| match &problem {
            Some(p) => {
                d.insert_temp(salt.with("problem"), p.clone());
            }
            None => {
                d.remove_temp::<String>(salt.with("problem"));
            }
        });
        ui.add_space(GAP_S);
        if ui
            .add_enabled(
                editing && list.len() < MAX_ACTIONS,
                egui::Button::new(RichText::new("+ Действие").color(ACCENT)),
            )
            .on_hover_text(format!("Своё действие игры (до {MAX_ACTIONS})"))
            .on_disabled_hover_text(format!("Можно до {MAX_ACTIONS} своих действий"))
            .clicked()
        {
            let mut next = list.clone();
            next.push(GameActionDesc {
                name: free_name(list),
                keys: Vec::new(),
            });
            actions.push(set(next));
        }
    });
}

fn builtin(ui: &mut Ui, controls: Option<&Controls>) {
    card(
        ui,
        "Встроенные действия героя",
        |ui| {
            ui.label(
            RichText::new("Клавиши из настроек управления игрока (controls.ron). Своему действию их не дать.")
                .small()
                .color(MUTED),
        );
            ui.add_space(GAP_S);
            let Some(c) = controls else {
                return;
            };
            egui::Grid::new("logic-builtin-keys")
                .num_columns(2)
                .spacing(vec2(12.0, 4.0))
                .show(ui, |ui| {
                    for (action, keys) in builtin_keys(c) {
                        ui.label(RichText::new(action).color(TEXT));
                        ui.label(RichText::new(keys.join(", ")).small().color(TEXT_DIM));
                        ui.end_row();
                    }
                });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(name: &str, keys: &[&str]) -> GameActionDesc {
        GameActionDesc {
            name: name.into(),
            keys: keys.iter().map(|k| (*k).to_owned()).collect(),
        }
    }

    #[test]
    fn actions_round_trip_through_the_scene_file() {
        let list = vec![
            act("фара", &["F"]),
            act("присесть", &["Z", "Левая кнопка мыши"]),
            act("тихо", &[]),
        ];
        let text = format!(
            "(format: \"reyvec-scene\", version: 1, actions: {}, nodes: [])",
            actions_text(&list)
        );
        let file = SceneFile::parse(&text).unwrap();
        assert_eq!(file.actions, list);
    }

    #[test]
    fn names_and_keys_are_checked_like_the_engine() {
        let list = vec![act("фара", &["F"]), act("гудок", &[])];
        assert!(name_problem(&list, Some(1), "фара").is_some());
        assert!(name_problem(&list, Some(0), "фара").is_none());
        assert!(name_problem(&list, None, " x").is_some());
        assert!(name_problem(&list, None, "прыжок").is_some(), "встроенное");
        assert_eq!(free_name(&list), "действие");
        let c = Controls::default();
        assert!(
            key_holder(Some(&c), &list, 1, "Пробел")
                .unwrap()
                .contains("встроенного")
        );
        assert!(
            key_holder(Some(&c), &list, 1, "f")
                .unwrap()
                .contains("фара")
        );
        assert!(
            key_holder(Some(&c), &list, 0, "F").is_none(),
            "своя клавиша не мешает"
        );
    }
}
