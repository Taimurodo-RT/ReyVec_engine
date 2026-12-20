//! Задание посередине: полоска «Описание / Дорожки» и лист задания (стадии, цели, журнал).

use super::*;

impl StoryUi {
    /// Полоса над заданием: «Описание / Дорожки» (Сх.2).
    pub(super) fn quest_bar(&mut self, ui: &mut Ui) {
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

    pub(super) fn quest_view(&mut self, ui: &mut Ui, id: &str) -> bool {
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
                        crate::editor::widgets::line(&mut q.fail_when)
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
                        crate::editor::widgets::line(&mut sid)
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
                        crate::editor::widgets::line(&mut s.done_when)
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
                crate::editor::widgets::combo(("stage-next", i))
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
}
