//! Состояния модели в редакторе (Пд.6, движок — Сс.1). Во «Формах» — карточка
//! «Состояния»: кнопка состояния показывает его на подставке (ручки, убранные детали,
//! модели на точках), «+ Состояние» запоминает то, что сейчас на подставке (ручки из
//! «Посмотреть» и спрятанные детали). В уровне у предмета-модели — выбор состояния.

use egui::{RichText, Ui};

use super::super::model_states;
use super::super::ron_edit::{self, EditError};
use super::super::shape_edit;
use super::super::theme::*;
use super::{Action, EditorUi, ShapeInfo, card};

/// Что помнит карточка между кадрами: имя состояния в поле правки (старое, текст).
#[derive(Default)]
pub(crate) struct StatesUi {
    pub rename: Option<(String, String)>,
}

impl EditorUi {
    /// Карточка «Состояния» модели во «Формах».
    pub(super) fn states_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let text = shape.text;
        let all = model_states::states(text);
        let mut show: Option<String> = None;
        let mut out: Option<Result<String, EditError>> = None;
        let st = &mut self.world.model_states;
        card(ui, "Состояния", |ui| {
            ui.label(
                RichText::new(
                    "Состояние — вариант той же модели правилом: «открыт», «пустой», \
                     «заполненный». В уровне предмету выбирают его состояние.",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(shape.state.is_empty(), "как нарисована")
                    .clicked()
                {
                    show = Some(String::new());
                }
                for name in all.keys() {
                    if ui
                        .selectable_label(shape.state == name, name.as_str())
                        .on_hover_text("Показать модель в этом состоянии на подставке")
                        .clicked()
                    {
                        show = Some(name.clone());
                    }
                }
            });
            if let Some(s) = all.get(shape.state) {
                let name = shape.state.to_owned();
                let mut what = Vec::new();
                for (k, v) in &s.params {
                    what.push(format!("{k} = {}", ron_edit::num(f64::from(*v))));
                }
                if !s.hide.is_empty() {
                    what.push(format!("убрано деталей: {}", s.hide.len()));
                }
                for (k, v) in &s.put {
                    what.push(format!("на «{k}» — {v}"));
                }
                ui.label(RichText::new(what.join("; ")).color(MUTED).size(FONT_SMALL));
                ui.horizontal(|ui| {
                    let buf = match &st.rename {
                        Some((from, b)) if *from == name => b.clone(),
                        _ => name.clone(),
                    };
                    let mut b = buf.clone();
                    let r = ui.add(crate::editor::widgets::line(&mut b).desired_width(140.0));
                    if r.changed() {
                        st.rename = Some((name.clone(), b.clone()));
                    }
                    if r.lost_focus() {
                        if b.trim() != name && !b.trim().is_empty() {
                            out = Some(model_states::rename_state(text, &name, &b));
                            show = Some(b.trim().to_owned());
                        }
                        st.rename = None;
                    }
                    if ui
                        .button("Из подставки")
                        .on_hover_text(
                            "Записать в это состояние ручки из «Посмотреть» и спрятанные \
                             детали (модели на точках остаются)",
                        )
                        .clicked()
                    {
                        let mut new = s.clone();
                        new.params = shape.preview.clone();
                        new.hide = shape.hidden.to_vec();
                        out = Some(model_states::set_state(text, &name, &new));
                    }
                    if crate::editor::icons::button(ui, "x", 22.0, "Убрать состояние", "", true)
                        .clicked()
                    {
                        out = Some(model_states::remove_state(text, &name));
                        show = Some(String::new());
                    }
                });
            }
            if ui
                .button("+ Состояние")
                .on_hover_text(
                    "Новое состояние из того, что сейчас на подставке: ручки из «Посмотреть» \
                     и спрятанные (глаз в иерархии) детали",
                )
                .clicked()
            {
                match model_states::add_state(text, shape.preview, shape.hidden) {
                    Ok((t, name)) => {
                        out = Some(Ok(t));
                        show = Some(name);
                    }
                    Err(e) => out = Some(Err(e)),
                }
            }
        });
        match out {
            Some(Ok(t)) => self.actions.push(Action::ShapeText {
                text: t,
                commit: true,
            }),
            Some(Err(e)) => tracing::warn!("Состояние не записалось: {e}"),
            None => {}
        }
        if let Some(s) = show {
            // Состояние показывает всё само: ручки «Посмотреть» — как в файле.
            if !shape.preview.is_empty() {
                self.actions
                    .push(Action::ShapePreview(std::collections::BTreeMap::new()));
            }
            self.actions.push(Action::ShapeState(s));
        }
    }
}

/// Выбор состояния у ссылки `Use` в уровне: `file` — текст файла модели.
pub(in crate::editor::ui) fn use_state_row(
    ui: &mut Ui,
    text: &str,
    part: &shape_edit::Part,
    file: Option<&str>,
    send: &mut impl FnMut(Result<String, EditError>, bool),
) {
    let all = file.map(model_states::states).unwrap_or_default();
    let now = shape_edit::read_string(text, part.open, "state").unwrap_or_default();
    if all.is_empty() && now.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        super::prop(ui, "Состояние");
        let shown = if now.is_empty() {
            "как нарисована".to_owned()
        } else if all.contains_key(&now) {
            now.clone()
        } else {
            format!("{now} (нет в модели)")
        };
        crate::editor::widgets::combo("use-state")
            .selected_text(shown)
            .width(150.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(now.is_empty(), "как нарисована")
                    .clicked()
                    && !now.is_empty()
                {
                    send(write_use_state(text, part, ""), true);
                }
                for name in all.keys() {
                    if ui.selectable_label(*name == now, name.as_str()).clicked() && *name != now {
                        send(write_use_state(text, part, name), true);
                    }
                }
            });
    });
}

/// Поле `state` ссылки `Use`: пустое — поле убирается.
pub(in crate::editor::ui) fn write_use_state(
    text: &str,
    part: &shape_edit::Part,
    state: &str,
) -> Result<String, EditError> {
    let open = part
        .open
        .ok_or_else(|| EditError("у ссылки нет скобок".into()))?;
    if state.is_empty() {
        let s = text.as_bytes();
        let f = ron_edit::fields(s, open).ok_or_else(|| EditError("поля".into()))?;
        let Some(k) = f.iter().position(|f| f.name == "state") else {
            return Ok(text.to_owned());
        };
        // Вместе с запятой перед полем: `Use(model: "…")`.
        return Ok(match k.checked_sub(1) {
            Some(prev) => format!("{}{}", &text[..f[prev].value.end], &text[f[k].value.end..]),
            None => ron_edit::remove_span(text, f[k].name_start, f[k].value.end),
        });
    }
    ron_edit::set_field_at(text, open, "state", &shape_edit::quoted(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пд.6: у шкафа в уровне состояние ставится, меняется и убирается; сцену читает
    /// движок.
    #[test]
    fn level_object_state_is_chosen() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("states.rspace")).unwrap();
        let part_of = |t: &str, i: usize| {
            let root = shape_edit::parse(t).unwrap();
            let p = root.at(&[i]).unwrap().clone();
            assert_eq!(p.kind, "Use");
            p
        };
        let closed = part_of(&text, 1);
        let t = write_use_state(&text, &closed, "пустой").unwrap();
        assert!(
            t.contains("Use(model: \"мебель/шкаф\", state: \"пустой\")"),
            "{t}"
        );
        let t = write_use_state(&t, &part_of(&t, 2), "").unwrap();
        assert!(t.contains("(name: \"шкаф открыт\", material: \"пол\", at: (-1.1, 0.0, 0.0),\n            shape: Use(model: \"мебель/шкаф\"))"), "{t}");
        reyvec_space::SpaceScene::parse_in(&t, Some(&dir)).unwrap();
    }
}
