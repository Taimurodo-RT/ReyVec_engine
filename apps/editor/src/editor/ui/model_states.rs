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

/// Поле `field` ссылки `Use`: `None` — убрать (вместе с запятой перед ним).
pub(in crate::editor::ui) fn write_use_field(
    text: &str,
    part: &shape_edit::Part,
    field: &str,
    value: Option<&str>,
) -> Result<String, EditError> {
    let open = part
        .open
        .ok_or_else(|| EditError("у ссылки нет скобок".into()))?;
    let Some(value) = value else {
        let s = text.as_bytes();
        let f = ron_edit::fields(s, open).ok_or_else(|| EditError("поля".into()))?;
        let Some(k) = f.iter().position(|f| f.name == field) else {
            return Ok(text.to_owned());
        };
        return Ok(match k.checked_sub(1) {
            Some(prev) => format!("{}{}", &text[..f[prev].value.end], &text[f[k].value.end..]),
            None => ron_edit::remove_span(text, f[k].name_start, f[k].value.end),
        });
    };
    ron_edit::set_field_at(text, open, field, value)
}

/// Число поля `field` ссылки `Use` (нет — 0).
fn use_number(text: &str, part: &shape_edit::Part, field: &str) -> f64 {
    let Some(open) = part.open else { return 0.0 };
    ron_edit::fields(text.as_bytes(), open)
        .and_then(|f| f.into_iter().find(|f| f.name == field))
        .and_then(|f| text[f.value].trim().parse().ok())
        .unwrap_or(0.0)
}

/// Износ и обгорелость копии модели (Пд.12, движок — Сс.2): сколы по поверхности, другие
/// сколы — новое число случайности; обгорелые материалы темнее. Ноль — поле убирается.
pub(in crate::editor::ui) fn use_wear_rows(
    ui: &mut Ui,
    text: &str,
    part: &shape_edit::Part,
    send: &mut impl FnMut(Result<String, EditError>, bool),
    end: &mut bool,
) {
    for (field, name, hint) in [
        (
            "wear",
            "Износ",
            "0 — целый, 1 — разбитый: сколы по краям и поверхности",
        ),
        (
            "burnt",
            "Обгорелость",
            "0 — как новый, 1 — весь в копоти: материалы темнее",
        ),
    ] {
        let now = use_number(text, part, field);
        ui.horizontal(|ui| {
            super::prop(ui, name);
            let mut v = now as f32;
            ui.spacing_mut().slider_width = 130.0;
            let r = ui
                .add(egui::Slider::new(&mut v, 0.0..=1.0))
                .on_hover_text(hint);
            if r.changed() {
                let v = (f64::from(v) * 100.0).round() / 100.0;
                let value = (v > 0.0).then(|| ron_edit::num(v));
                send(
                    write_use_field(text, part, field, value.as_deref()),
                    !r.dragged(),
                );
            }
            *end |= r.drag_stopped();
        });
    }
    if use_number(text, part, "wear") > 0.0
        && ui
            .button("Другие сколы")
            .on_hover_text("Тот же износ, сколы в других местах")
            .clicked()
    {
        let seed = use_number(text, part, "wear_seed") as u64 + 1;
        send(
            write_use_field(text, part, "wear_seed", Some(&seed.to_string())),
            true,
        );
    }
}

/// Переходы состояний по E (Пд.13, движок — Сс.4): у предмета уровня с «Местом» —
/// какие состояния модели идут по кругу после нажатия E. Пусто — поле убирается.
pub(in crate::editor::ui) fn states_cycle_card(
    ui: &mut Ui,
    text: &str,
    // Скобка записи предмета в файле сцены (`Part::moved`): раньше сюда шёл номер
    // предмета, и карточка не находила его и не показывалась.
    open: usize,
    file: Option<&str>,
    send: &mut impl FnMut(Result<String, EditError>, bool),
) {
    let all = file.map(model_states::states).unwrap_or_default();
    let Some(now) = cycle_of(text, open) else {
        return;
    };
    if all.is_empty() {
        return;
    }
    card(ui, "Переключать по E", |ui| {
        ui.label(
            RichText::new(
                "У предмета есть «Место»: E переключает его на следующее отмеченное \
                 состояние, после последнего — снова первое.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        for name in all.keys() {
            let mut on = now.contains(name);
            if ui.checkbox(&mut on, name.as_str()).changed() {
                let mut list = now.clone();
                if on {
                    list.push(name.clone());
                } else {
                    list.retain(|n| n != name);
                }
                send(write_cycle(text, open, &list), true);
            }
        }
    });
}

/// Переходы по E предмета со скобкой `open`: `None` — у предмета нет «Места» (`spot`).
fn cycle_of(text: &str, open: usize) -> Option<Vec<String>> {
    let f = ron_edit::fields(text.as_bytes(), open)?;
    if !f.iter().any(|f| f.name == "spot") {
        return None;
    }
    Some(
        f.iter()
            .find(|f| f.name == "states")
            .and_then(|f| ron::from_str(&text[f.value.clone()]).ok())
            .unwrap_or_default(),
    )
}

/// Записать переходы по E: пустой список — поле убирается.
fn write_cycle(text: &str, open: usize, list: &[String]) -> Result<String, EditError> {
    if list.is_empty() {
        let f = ron_edit::fields(text.as_bytes(), open).ok_or_else(|| EditError("поля".into()))?;
        return Ok(match f.iter().find(|x| x.name == "states") {
            Some(x) => ron_edit::remove_span(text, x.name_start, x.value.end),
            None => text.to_owned(),
        });
    }
    let v: Vec<String> = list.iter().map(|n| shape_edit::quoted(n)).collect();
    ron_edit::set_field_at(text, open, "states", &format!("[{}]", v.join(", ")))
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
    /// Пд.12–Пд.13: износ, обгорелость, другие сколы и переходы по E пишутся в файл
    /// уровня, и его читает движок.
    #[test]
    fn level_object_wear_and_cycle() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("states.rspace")).unwrap();
        let part_of = |t: &str| {
            let root = shape_edit::parse(t).unwrap();
            root.at(&[1]).unwrap().clone()
        };
        let t = write_use_field(&text, &part_of(&text), "wear", Some("0.6")).unwrap();
        let t = write_use_field(&t, &part_of(&t), "wear_seed", Some("3")).unwrap();
        let t = write_use_field(&t, &part_of(&t), "burnt", Some("0.4")).unwrap();
        assert!((use_number(&t, &part_of(&t), "wear") - 0.6).abs() < 1e-9);
        assert_eq!(use_number(&t, &part_of(&t), "wear_seed"), 3.0);
        let read =
            |t: &str| -> Result<reyvec_space::space_file::SpaceFile, ron::error::SpannedError> {
                ron::Options::default()
                    .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
                    .from_str(t)
            };
        let file = read(&t).unwrap();
        let o = &file.objects[1];
        match &o.shape {
            reyvec_sdf::Shape3::Use {
                wear,
                wear_seed,
                burnt,
                ..
            } => {
                assert!((wear - 0.6).abs() < 1e-6 && *wear_seed == 3 && (burnt - 0.4).abs() < 1e-6);
            }
            s => panic!("{s:?}"),
        }
        let t = write_use_field(&t, &part_of(&t), "burnt", None).unwrap();
        assert_eq!(use_number(&t, &part_of(&t), "burnt"), 0.0);
        assert!(read(&t).is_ok());
    }
    /// Находка проверки на 5080: у шкафа «Лесной башни» карточка «Переключать по E» не
    /// показывалась — ей давали номер предмета вместо скобки его записи. Теперь по
    /// скобке из дерева сцены (`Part::moved`) переходы читаются и пишутся.
    #[test]
    fn cabinet_cycle_is_found_by_its_entry() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/demo/scenes/vitrina/bashnya-1.rspace");
        let text = std::fs::read_to_string(path).unwrap();
        let open_of = |t: &str| {
            shape_edit::parse(t)
                .unwrap()
                .children
                .iter()
                .find(|p| p.name.as_deref() == Some("шкаф"))
                .and_then(|p| p.moved)
                .expect("шкаф в сцене")
        };
        let now = cycle_of(&text, open_of(&text)).expect("у шкафа есть «Место»");
        assert_eq!(now, ["открыт", "пустой", "заполненный"]);
        let t = write_cycle(
            &text,
            open_of(&text),
            &["открыт".into(), "заполненный".into()],
        )
        .unwrap();
        assert_eq!(
            cycle_of(&t, open_of(&t)).unwrap(),
            ["открыт", "заполненный"]
        );
        let t = write_cycle(&t, open_of(&t), &[]).unwrap();
        assert!(cycle_of(&t, open_of(&t)).unwrap().is_empty());
    }
}
