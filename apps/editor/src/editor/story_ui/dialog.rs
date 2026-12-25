//! Диалог посередине: полоска видов (Схема, Сценарий, Текст), подсказки модели, схема и «Сценарий».

use super::*;

impl StoryUi {
    /// Правки полей диалога — в шаги Ctrl+Z (на схеме и в «Сценарии»).
    pub(super) fn track_dialog(&mut self, ui: &Ui, id: &str, changed: bool) {
        let focus = ui.ctx().memory(|m| m.focused());
        if let Some(d) = self.story.dialogs.get(id) {
            self.graph.track(d, focus, changed);
        }
    }

    /// Полоса над диалогом: «Схема / Сценарий» и, на схеме, кнопки новых карточек.
    pub(super) fn dialog_bar(&mut self, ui: &mut Ui, id: &str, now: f64) {
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            ui.add_space(GAP_L);
            for (script, text, name, hint) in [
                (false, false, "Схема", "Карточки и стрелки"),
                (
                    true,
                    false,
                    "Сценарий",
                    "Реплики по порядку, тексты правятся",
                ),
                (
                    true,
                    true,
                    "Текст",
                    "Весь диалог текстом, как пьеса: правится целиком (Сю.13)",
                ),
            ] {
                if ui
                    .selectable_label(self.script == script && self.text_view == text, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.script = script;
                    self.text_view = text;
                    self.typed = None;
                }
            }
            if icon_text(ui, "pencil", id, TEXT, true)
                .on_hover_text("Переименовать диалог везде: в других диалогах и скриптах")
                .clicked()
            {
                self.ask_rename(Kind::Dialog, id);
            }
            if self.script {
                return;
            }
            if ui
                .button("Разложить")
                .on_hover_text("Расставить карточки столбцами от начала разговора")
                .clicked()
                && let Some(d) = self.story.dialogs.get_mut(id)
            {
                self.graph.arrange(d);
                self.edited(&Item::Dialog(id.to_string()), now);
            }
            // Выбрана реплика — модель может предложить варианты (Сю.11).
            let line = self.graph.selected.clone().filter(|n| {
                self.story
                    .dialogs
                    .get(id)
                    .and_then(|d| d.node(n))
                    .is_some_and(|n| matches!(n, Node::Line { .. }))
            });
            if let Some(node) = line {
                for (what, name, hint) in [
                    (
                        Suggest::Line,
                        "Другими словами",
                        "Модель предложит, как ещё сказать эту реплику",
                    ),
                    (
                        Suggest::Answers,
                        "Ответы игрока",
                        "Модель предложит варианты ответа игрока на реплику",
                    ),
                ] {
                    if icon_text(ui, "sparkles", name, TEXT, true)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        self.suggest(id, &node, what);
                    }
                }
            }
        });
        if self.script {
            ui.add_space(GAP_S);
            return;
        }
        if self.suggestions_strip(ui, id) {
            self.edited(&Item::Dialog(id.to_string()), now);
        }
        ui.add_space(GAP_S);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(GAP_L);
            ui.label(RichText::new("Добавить:").color(MUTED).size(FONT_CHIP));
            ui.spacing_mut().button_padding = vec2(GAP_M, 2.0);
            ui.spacing_mut().item_spacing.x = GAP_S;
            let who = self
                .story
                .dialogs
                .get(id)
                .and_then(|d| d.with.first().cloned())
                .unwrap_or_default();
            for kind in NODE_KINDS {
                let b = egui::Button::new(
                    RichText::new(kind.title())
                        .size(FONT_SMALL + 1.0)
                        .color(Color32::WHITE),
                )
                .fill(kind.color())
                .corner_radius(RADIUS_M);
                if ui.add(b).on_hover_text(kind.hint()).clicked()
                    && let Some(d) = self.story.dialogs.get_mut(id)
                {
                    self.graph.add(d, kind, &who);
                    self.edited(&Item::Dialog(id.to_string()), now);
                }
            }
        });
        ui.add_space(GAP_S);
    }

    /// Спросить модель о вариантах для реплики `node`.
    pub(crate) fn suggest(&mut self, dialog: &str, node: &str, what: Suggest) {
        let got = self.story.suggest(dialog, node, what, SUGGESTIONS);
        self.suggested = Some(Suggested {
            dialog: dialog.into(),
            node: node.into(),
            what,
            got,
        });
    }

    /// Взять вариант `i`: заменить текст реплики или добавить ответ игрока.
    pub(crate) fn take_suggestion(&mut self, i: usize) -> bool {
        let Some(sg) = &self.suggested else {
            return false;
        };
        let Some(text) = sg.got.as_ref().ok().and_then(|v| v.get(i)).cloned() else {
            return false;
        };
        let Some(Node::Line {
            text: line,
            choices,
            next,
            ..
        }) = self
            .story
            .dialogs
            .get_mut(&sg.dialog)
            .and_then(|d| d.nodes.iter_mut().find(|n| n.id() == sg.node))
        else {
            return false;
        };
        match sg.what {
            Suggest::Line => *line = text,
            Suggest::Answers => {
                // Первый ответ забирает стрелку «дальше», остальные пока никуда не ведут.
                choices.push(Choice {
                    text,
                    when: String::new(),
                    next: std::mem::take(next),
                    key: String::new(),
                });
            }
        }
        if let Some(Suggested { got: Ok(v), .. }) = &mut self.suggested {
            v.remove(i);
        }
        true
    }

    /// Полоса с вариантами модели под кнопками диалога. `true` — диалог поменялся.
    pub(super) fn suggestions_strip(&mut self, ui: &mut Ui, id: &str) -> bool {
        let Some(sg) = &self.suggested else {
            return false;
        };
        if sg.dialog != id || self.graph.selected.as_deref() != Some(sg.node.as_str()) {
            return false;
        }
        let mut take = None;
        let mut close = false;
        ui.add_space(GAP_S);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(GAP_L);
            match &sg.got {
                Err(e) if e == "модель не подключена" => {
                    muted(
                        ui,
                        "Модель не подключена: варианты появятся, когда выберем модель \
                         (облако по ключу или своя на ПК).",
                    );
                }
                Err(e) => {
                    ui.label(RichText::new(format!("Модель не помогла: {e}")).color(BAD));
                }
                Ok(v) if v.is_empty() => muted(ui, "Все варианты взяты."),
                Ok(v) => {
                    muted(ui, "Взять:");
                    for (i, t) in v.iter().enumerate() {
                        if ui.button(t).clicked() {
                            take = Some(i);
                        }
                    }
                }
            }
            if icon_only(ui, "x", "Убрать варианты").clicked() {
                close = true;
            }
        });
        if close {
            self.suggested = None;
        }
        take.is_some_and(|i| self.take_suggestion(i))
    }

    /// Схема карточек на всё оставшееся место. `true` — диалог поменялся.
    pub(super) fn dialog_schema(&mut self, ui: &mut Ui, id: &str) -> bool {
        let speakers: Vec<Speaker> = self
            .story
            .characters
            .values()
            .map(|c| {
                let moods = self.portraits.moods(&c.id).to_vec();
                let faces = moods
                    .iter()
                    .map(|m| self.portraits.texture(ui.ctx(), &m.file))
                    .collect();
                Speaker {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    color: parse_hex(&c.color).unwrap_or(TEXT),
                    moods,
                    faces,
                }
            })
            .collect();
        let dialogs: Vec<String> = self.story.dialogs.keys().cloned().collect();
        let Some(d) = self.story.dialogs.get_mut(id) else {
            return false;
        };
        self.graph.playing = self
            .player
            .at()
            .filter(|(dlg, _)| *dlg == id)
            .map(|(_, n)| n.to_string());
        let open = std::cell::Cell::new(None);
        let around = Around {
            speakers: &speakers,
            dialogs: &dialogs,
            open: &open,
        };
        let changed = self.graph.draw(ui, d, &around);
        if let Some(scene) = open.take() {
            self.out.push(StoryOut::Go(Link::file(scene)));
        }
        if let Some(node) = self.graph.play_from.take() {
            self.play_from(id, Some(&node));
        }
        changed
    }

    pub(super) fn dialog_view(&mut self, ui: &mut Ui, id: &str) -> bool {
        let mut changed = false;
        let names: BTreeMap<String, (String, Color32)> = self
            .story
            .characters
            .values()
            .map(|c| {
                (
                    c.id.clone(),
                    (c.name.clone(), parse_hex(&c.color).unwrap_or(TEXT)),
                )
            })
            .collect();
        let dialogs: Vec<String> = self.story.dialogs.keys().cloned().collect();
        let mut rename = false;
        let Some(d) = self.story.dialogs.get_mut(id) else {
            return false;
        };
        changed |= inline_title(ui, &mut d.title, "Заголовок диалога");
        let node_ids: Vec<String> = d.nodes.iter().map(|n| n.id().to_string()).collect();
        properties(ui, |ui| {
            prop(ui, "Имя в коде", |ui| {
                ui.label(RichText::new(&d.id).monospace().color(TEXT_DIM));
                rename |= rename_button(ui);
            });
            prop(ui, "Участники", |ui| {
                let mut with = d.with.join(", ");
                if ui
                    .add(
                        crate::editor::widgets::line(&mut with)
                            .frame(Frame::NONE)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    d.with = with
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    changed = true;
                }
            });
            prop(ui, "Начало", |ui| {
                let shown = d.start_node().unwrap_or("").to_string();
                crate::editor::widgets::combo("dialog-start")
                    .selected_text(&shown)
                    .show_ui(ui, |ui| {
                        for n in &node_ids {
                            if ui.selectable_label(*n == shown, n).clicked() {
                                d.start = n.clone();
                                changed = true;
                            }
                        }
                    });
            });
            prop(ui, "Карточек", |ui| {
                ui.label(RichText::new(d.nodes.len().to_string()).color(TEXT_DIM));
            });
            changed |= line_settings(ui, &mut d.lines, "dialog");
        });
        let text_view = self.text_view;
        if text_view {
            changed |= typed_dialog(ui, d, &mut self.typed);
        } else {
            callout(
                ui,
                "Сценарий — тот же диалог текстом: реплики и варианты можно править здесь. \
                 Новые карточки и стрелки — на схеме.",
            );
        }
        let mut jump_to = None;
        let mut open = None;
        for node in d.nodes.iter_mut().filter(|_| !text_view) {
            let nid = node.id().to_string();
            let anchor = ui.label(
                RichText::new(format!("#{nid}"))
                    .monospace()
                    .size(FONT_SMALL)
                    .color(MUTED),
            );
            if self.scroll_to.as_deref() == Some(nid.as_str()) {
                anchor.scroll_to_me(Some(Align::Min));
                self.scroll_to = None;
            }
            match node {
                Node::Line {
                    who,
                    text,
                    choices,
                    next,
                    ..
                } => {
                    let (name, color) = names
                        .get(who.as_str())
                        .cloned()
                        .unwrap_or_else(|| (who.clone(), BAD));
                    ui.label(RichText::new(name).color(color).strong().size(FONT_NOTE));
                    changed |= ui
                        .add(
                            TextEdit::multiline(text)
                                .frame(Frame::NONE)
                                .font(FontId::proportional(FONT_NOTE))
                                .desired_width(f32::INFINITY)
                                .desired_rows(1),
                        )
                        .changed();
                    for (i, c) in choices.iter_mut().enumerate() {
                        changed |= choice_row(ui, c, i, &nid, &mut jump_to);
                    }
                    if !next.is_empty() {
                        arrow(ui, "дальше", next, &mut jump_to);
                    }
                }
                Node::Generate {
                    who,
                    task,
                    fallback,
                    next,
                    ..
                } => {
                    let (name, color) = names
                        .get(who.as_str())
                        .cloned()
                        .unwrap_or_else(|| (who.clone(), BAD));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(name).color(color).strong().size(FONT_NOTE));
                        mark(ui, "sparkles", MUTED);
                        muted(ui, "скажет своими словами:");
                        ui.label(RichText::new(task.as_str()).italics().color(TEXT_DIM));
                    });
                    ui.horizontal(|ui| {
                        muted(ui, "без модели:");
                        changed |= ui
                            .add(
                                TextEdit::multiline(fallback)
                                    .frame(Frame::NONE)
                                    .font(FontId::proportional(FONT_NOTE))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(1),
                            )
                            .changed();
                    });
                    if !next.is_empty() {
                        arrow(ui, "дальше", next, &mut jump_to);
                    }
                }
                Node::Check { when, yes, no, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "split", MUTED);
                        muted(ui, "если");
                        code(ui, when);
                        link(ui, &format!("да → {yes}"), yes, &mut jump_to);
                        link(ui, &format!("нет → {no}"), no, &mut jump_to);
                    });
                }
                Node::Set { changes, next, .. } => {
                    for ch in changes.iter() {
                        ui.horizontal_wrapped(|ui| {
                            muted(ui, "=");
                            code(ui, &change_text(ch));
                        });
                    }
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Event {
                    name, args, next, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ событие");
                        code(ui, &format!("{name}({})", args_text(args)));
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Run {
                    func, args, next, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ выполнить");
                        code(ui, &format!("{func}({})", args_text(args)));
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Jump { dialog, node, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        muted(ui, "→ перейти в диалог");
                        let known = dialogs.contains(dialog);
                        let label = if node.is_empty() {
                            dialog.clone()
                        } else {
                            format!("{dialog} #{node}")
                        };
                        if ui
                            .link(RichText::new(label).color(if known { SELECT } else { BAD }))
                            .clicked()
                            && known
                        {
                            open = Some(Item::Dialog(dialog.clone()));
                        }
                    });
                }
                Node::Random { next, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "dices", MUTED);
                        muted(ui, "наугад:");
                        for n in next.iter() {
                            link(ui, n, n, &mut jump_to);
                        }
                    });
                }
                Node::Chance {
                    percent, yes, no, ..
                } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "percent", MUTED);
                        muted(ui, &format!("с вероятностью {percent}%"));
                        link(ui, &format!("да → {yes}"), yes, &mut jump_to);
                        link(ui, &format!("нет → {no}"), no, &mut jump_to);
                    });
                }
                Node::Wait { seconds, next, .. } => {
                    let t = seconds.map_or_else(|| "до нажатия".to_string(), |s| format!("{s} с"));
                    ui.horizontal_wrapped(|ui| muted(ui, &format!("… пауза {t}")));
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Play { scene, next, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "gamepad-2", MUTED);
                        muted(ui, &format!("игра: {scene}"));
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::Scene { shot, next, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "clapperboard", MUTED);
                        let line = shot.to_line();
                        muted(
                            ui,
                            &if line.is_empty() {
                                "сцена: пустой кадр".to_string()
                            } else {
                                format!("сцена: {line}")
                            },
                        );
                    });
                    arrow(ui, "дальше", next, &mut jump_to);
                }
                Node::End { ending, .. } if !ending.is_empty() => {
                    ui.horizontal_wrapped(|ui| {
                        mark(ui, "trophy", MUTED);
                        muted(ui, &format!("концовка «{ending}»"));
                    });
                }
                Node::End { .. } => {
                    muted(ui, "■ конец разговора");
                }
            }
            ui.add_space(GAP_M);
        }
        if let Some(n) = jump_to {
            self.scroll_to = Some(n);
        }
        if let Some(item) = open {
            self.open(item, false);
        }
        if rename {
            self.ask_rename(Kind::Dialog, id);
        }
        changed
    }
}
