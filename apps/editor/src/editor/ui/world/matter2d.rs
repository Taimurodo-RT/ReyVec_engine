//! Карточка «Вещество и события» у предмета 2D (Пд.8): то, что движок умеет с этапов
//! Тв, Сц.5 и Иг.4, а ставилось только в файле сцены. Материал из таблицы `materialy`
//! (горит, мокнет, тает, проводит ток), источник воздействия (`emit`: огонь, вода, холод,
//! ток), станция варки (`craft`) и режиссёр событий (`director`).

use std::path::Path;

use egui::{RichText, Ui};
use reyvec_data::materials::Effect;
use reyvec_scene::NodeDesc;

use super::super::*;

/// Названия воздействий.
fn effect_label(e: Effect) -> &'static str {
    match e {
        Effect::Fire => "огонь",
        Effect::Water => "вода",
        Effect::Cold => "холод",
        Effect::Power => "ток",
    }
}

/// Имя воздействия в файле.
fn effect_word(e: Effect) -> &'static str {
    match e {
        Effect::Fire => "Fire",
        Effect::Water => "Water",
        Effect::Cold => "Cold",
        Effect::Power => "Power",
    }
}

/// Запись `emit` для файла.
pub(in crate::editor::ui) fn emit_text(what: Effect, size: (f64, f64), run: bool) -> String {
    let run = if run { "" } else { ", run: false" };
    format!(
        "(what: {}, size: ({}, {}){run})",
        effect_word(what),
        crate::editor::ron_edit::num(size.0),
        crate::editor::ron_edit::num(size.1)
    )
}

/// Запись `director` для файла.
pub(in crate::editor::ui) fn director_text(table: &str, every: (f64, f64), seed: u64) -> String {
    format!(
        "(table: {}, every: ({}, {}), seed: {seed})",
        crate::editor::shape_edit::quoted(table),
        crate::editor::ron_edit::num(every.0),
        crate::editor::ron_edit::num(every.1.max(every.0))
    )
}

/// Папка «Данных» проекта сцены: `data` рядом с папкой сцен или выше.
fn data_dir(scene: Option<&Path>) -> Option<std::path::PathBuf> {
    let mut dir = scene?.parent();
    for _ in 0..4 {
        let d = dir?;
        if d.join("data").is_dir() {
            return Some(d.join("data"));
        }
        dir = d.parent();
    }
    None
}

/// Материалы на выбор: полка движка и таблица проекта (имя строки, подпись).
fn material_choices(scene: Option<&Path>) -> Vec<(String, String)> {
    let project = data_dir(scene)
        .map(|d| reyvec_data::Data::load_dir(&d).0)
        .unwrap_or_default();
    reyvec_data::materials::materials(&project)
        .into_iter()
        .map(|m| {
            let label = if m.name.is_empty() || m.name == m.id {
                m.id.clone()
            } else {
                format!("{} ({})", m.name, m.id)
            };
            (m.id, label)
        })
        .collect()
}

pub(in crate::editor::ui) fn matter_card(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    scene: Option<&Path>,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let field = |field: &'static str, value: Option<String>, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: Change::Field { field, value },
        },
        commit,
    };
    card(ui, "Вещество и события", |ui| {
        ui.add_enabled_ui(editing, |ui| {
            ui.label(
                RichText::new(
                    "Из чего предмет (горит, мокнет, тает, проводит ток — по таблице \
                     «materialy» в «Данных»), что он сам даёт соседям, варит ли он и \
                     устраивает ли события.",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            // Материал (Тв.1).
            ui.horizontal(|ui| {
                prop(ui, "Материал");
                let now = node.material.clone().unwrap_or_default();
                let choices = material_choices(scene);
                let shown = if now.is_empty() {
                    "нет".to_owned()
                } else {
                    choices
                        .iter()
                        .find(|(id, _)| *id == now)
                        .map_or(format!("{now} (нет в таблице)"), |(_, l)| {
                            l.clone()
                        })
                };
                crate::editor::widgets::combo(("matter2d", path.to_vec()))
                    .selected_text(shown)
                    .width(160.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(now.is_empty(), "нет").clicked() && !now.is_empty()
                        {
                            actions.push(field("material", None, true));
                        }
                        for (id, label) in &choices {
                            if ui.selectable_label(*id == now, label.as_str()).clicked()
                                && *id != now
                            {
                                let v = crate::editor::shape_edit::quoted(id);
                                actions.push(field("material", Some(v), true));
                            }
                        }
                    });
            });
            // Источник воздействия (Тв.2).
            ui.horizontal(|ui| {
                prop(ui, "Даёт соседям");
                let now = node.emit.as_ref().map(|e| e.what);
                crate::editor::widgets::combo(("emit2d", path.to_vec()))
                    .selected_text(now.map_or("ничего", effect_label))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(now.is_none(), "ничего").clicked() && now.is_some()
                        {
                            actions.push(field("emit", None, true));
                        }
                        for e in Effect::ALL {
                            if ui
                                .selectable_label(now == Some(e), effect_label(e))
                                .clicked()
                                && now != Some(e)
                            {
                                let (size, run) = node
                                    .emit
                                    .as_ref()
                                    .map_or(((0.3, 0.3), true), |x| (x.size, x.run));
                                actions.push(field("emit", Some(emit_text(e, size, run)), true));
                            }
                        }
                    });
            });
            if let Some(e) = &node.emit {
                ui.horizontal(|ui| {
                    prop(ui, "Где действует");
                    let w = num_field(ui, e.size.0, 0.005, Some(BAD), "", editing);
                    let h = num_field(ui, e.size.1, 0.005, Some(GOOD), "", editing);
                    for (k, f) in [w, h].into_iter().enumerate() {
                        if let Some(f) = f {
                            actions.push(f.action(|v| {
                                let mut s = e.size;
                                if k == 0 {
                                    s.0 = v.max(0.01);
                                } else {
                                    s.1 = v.max(0.01);
                                }
                                field("emit", Some(emit_text(e.what, s, e.run)), true)
                            }));
                        }
                    }
                });
                let mut run = e.run;
                if ui
                    .checkbox(&mut run, "Работает с начала")
                    .on_hover_text("Без галочки включают провода Start и Stop")
                    .changed()
                {
                    actions.push(field("emit", Some(emit_text(e.what, e.size, run)), true));
                }
            }
            // Станция варки (Иг.4).
            ui.horizontal(|ui| {
                prop(ui, "Станция варки");
                let mut s = node
                    .craft
                    .as_ref()
                    .map(|c| c.station.clone())
                    .unwrap_or_default();
                let r = ui
                    .add(crate::editor::widgets::line(&mut s).desired_width(120.0))
                    .on_hover_text(
                        "Имя станции из столбца stanciya таблицы recepty: «печь», «наковальня». \
                         Пусто — не станция",
                    );
                if r.lost_focus() {
                    let s = s.trim();
                    let now = node.craft.as_ref().map(|c| c.station.as_str());
                    if now.unwrap_or("") != s {
                        let v = (!s.is_empty()).then(|| {
                            format!("(station: {})", crate::editor::shape_edit::quoted(s))
                        });
                        actions.push(field("craft", v, true));
                    }
                }
            });
            // Режиссёр событий (Сц.5).
            ui.horizontal(|ui| {
                prop(ui, "События из таблицы");
                let mut t = node
                    .director
                    .as_ref()
                    .map(|d| d.table.clone())
                    .unwrap_or_default();
                let r = ui
                    .add(crate::editor::widgets::line(&mut t).desired_width(120.0))
                    .on_hover_text(
                        "Таблица событий «Данных» (sobytiya): раз в несколько секунд предмет \
                         выбирает из неё событие и делает его. Пусто — без событий",
                    );
                if r.lost_focus() {
                    let t = t.trim();
                    let now = node.director.as_ref().map(|d| d.table.as_str());
                    if now.unwrap_or("") != t {
                        let (every, seed) = node
                            .director
                            .as_ref()
                            .map_or(((10.0, 20.0), 1), |d| (d.every, d.seed));
                        let v = (!t.is_empty()).then(|| director_text(t, every, seed));
                        actions.push(field("director", v, true));
                    }
                }
            });
            if let Some(d) = &node.director {
                ui.horizontal(|ui| {
                    prop(ui, "Раз в, с");
                    let a = num_field(ui, d.every.0, 0.05, None, " от", editing);
                    let b = num_field(ui, d.every.1, 0.05, None, " до", editing);
                    for (k, f) in [a, b].into_iter().enumerate() {
                        if let Some(f) = f {
                            actions.push(f.action(|v| {
                                let mut e = d.every;
                                if k == 0 {
                                    e.0 = v.max(0.1);
                                } else {
                                    e.1 = v.max(0.1);
                                }
                                field("director", Some(director_text(&d.table, e, d.seed)), true)
                            }));
                        }
                    }
                });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пд.8: записи, которые пишет карточка, читает движок: материал, источник, станция и
    /// режиссёр в предмете сцены 2D.
    #[test]
    fn matter_fields_are_read_by_the_engine() {
        let text = format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [(name: \"костёр\", material: \"derevo\", \
             emit: {}, craft: (station: \"печь\"), director: {})])",
            emit_text(Effect::Fire, (0.4, 0.5), false),
            director_text("sobytiya", (8.0, 5.0), 3)
        );
        let file = reyvec_scene::SceneFile::parse(&text).unwrap();
        let n = &file.nodes[0];
        assert_eq!(n.material.as_deref(), Some("derevo"));
        let e = n.emit.as_ref().unwrap();
        assert_eq!((e.what, e.size, e.run), (Effect::Fire, (0.4, 0.5), false));
        assert_eq!(n.craft.as_ref().unwrap().station, "печь");
        let d = n.director.as_ref().unwrap();
        assert_eq!((d.every, d.seed), ((8.0, 8.0), 3), "«до» не меньше «от»");
        assert!(
            material_choices(None).iter().any(|(id, _)| id == "derevo"),
            "полка движка даёт материалы и без проекта"
        );
    }
}
