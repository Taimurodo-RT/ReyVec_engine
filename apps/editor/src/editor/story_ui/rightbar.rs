//! Правая панель: «Ссылки сюда», «Схема», «Структура» и ссылки из скриптов.

use super::*;

impl StoryUi {
    pub(super) fn rightbar(&mut self, ui: &mut Ui) {
        // На схеме диалога «Структура» не нужна: карточки видны сами, есть мини-карта.
        let schema = matches!(self.current(), Some(Item::Dialog(_))) && !self.script;
        if schema && self.side == Side::Outline {
            self.side = Side::Links;
        }
        ui.horizontal(|ui| {
            for (s, t) in [
                (Side::Links, "Ссылки"),
                (Side::Schema, "Схема"),
                (Side::Outline, "Структура"),
            ] {
                if s == Side::Outline && schema {
                    continue;
                }
                let on = self.side == s;
                let color = if on { TEXT } else { MUTED };
                if ui
                    .add(egui::Button::new(RichText::new(t).color(color).size(FONT_CHIP)).frame(on))
                    .clicked()
                {
                    self.side = s;
                }
            }
        });
        ui.separator();
        let Some(item) = self.current() else {
            return;
        };
        if self.side == Side::Schema {
            if self.schema_big {
                muted(ui, "Схема открыта посередине.");
                if ui.button("Свернуть").clicked() {
                    self.schema_big = false;
                }
            } else {
                Self::schema_hint(ui);
                self.schema_view(ui, false);
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("story-right")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.side {
                Side::Links => {
                    let links = backlinks(&self.story, &item);
                    caption(ui, "Ссылки сюда");
                    let linked = !links.is_empty();
                    for (it, why) in links {
                        let r = ui.add(
                            egui::Button::new(
                                RichText::new(item_title(&self.story, &it)).color(TEXT),
                            )
                            .frame(false),
                        );
                        ui.label(RichText::new(why).color(MUTED).size(FONT_SMALL));
                        if r.clicked() {
                            self.open(it, false);
                        }
                    }
                    if !self.script_links(ui, &item) && !linked {
                        muted(ui, "Нигде не используется");
                    }
                    let out = outlinks(&self.story, &item);
                    if !out.is_empty() {
                        ui.add_space(GAP_L);
                        caption(ui, "Ссылки отсюда");
                        for it in out {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(item_title(&self.story, &it)).color(TEXT_DIM),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.open(it, false);
                            }
                        }
                    }
                }
                Side::Schema => {}
                Side::Outline => {
                    caption(ui, "Структура");
                    let marks: Vec<(String, String)> = match &item {
                        Item::Dialog(id) => self.story.dialogs.get(id).map_or_else(Vec::new, |d| {
                            d.nodes
                                .iter()
                                .map(|n| (n.id().to_string(), node_kind(n).to_string()))
                                .collect()
                        }),
                        Item::Quest(id) => self.story.quests.get(id).map_or_else(Vec::new, |q| {
                            q.stages
                                .iter()
                                .map(|s| (s.id.clone(), s.journal.chars().take(40).collect()))
                                .collect()
                        }),
                        Item::Page(name) => self.story.pages.get(name).map_or_else(Vec::new, |t| {
                            reyvec_story::pages::headings(t)
                                .into_iter()
                                .map(|(level, title, _)| (title, "#".repeat(level)))
                                .collect()
                        }),
                        _ => Vec::new(),
                    };
                    if marks.is_empty() {
                        muted(ui, "У этой заметки нет частей");
                    }
                    for (id, kind) in marks {
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::Button::new(RichText::new(&id).color(TEXT)).frame(false))
                                .clicked()
                            {
                                self.scroll_to = Some(id.clone());
                            }
                            ui.label(RichText::new(kind).color(MUTED).size(FONT_SMALL));
                        });
                    }
                }
            });
    }

    /// «В скриптах»: строки скриптов проекта, где стоит имя заметки (у «Мира» — имена
    /// переменных). Щелчок открывает скрипт на этой строке.
    /// Где заметку используют скрипты и уровни проекта; `false` — нигде.
    pub(super) fn script_links(&mut self, ui: &mut Ui, item: &Item) -> bool {
        let mut uses = Vec::new();
        match story_refs::name_of(item) {
            Some((kind, id)) => {
                for u in story_refs::script_uses(&self.scripts, kind, id) {
                    uses.push((String::new(), u));
                }
            }
            None if *item == Item::Vars => {
                for var in self.story.vars.keys() {
                    for u in story_refs::script_uses(&self.scripts, Kind::Var, var) {
                        uses.push((format!("{var}: "), u));
                    }
                }
            }
            None => {}
        }
        let in_scenes = match item {
            Item::Dialog(id) => story_refs::scene_uses(&self.scenes, id),
            _ => Vec::new(),
        };
        if !in_scenes.is_empty() {
            ui.add_space(GAP_L);
            caption(ui, "Запускают предметы уровней");
            for u in &in_scenes {
                self.use_link(ui, "", u);
            }
        }
        if !uses.is_empty() {
            ui.add_space(GAP_L);
            caption(ui, "В скриптах");
            for (what, u) in &uses {
                self.use_link(ui, what, u);
            }
        }
        !(uses.is_empty() && in_scenes.is_empty())
    }

    /// Строка «файл:строка» и сама строка; щелчок открывает файл на ней.
    fn use_link(&mut self, ui: &mut Ui, what: &str, u: &story_refs::ScriptUse) {
        let file = self
            .loaded_for
            .as_deref()
            .and_then(|p| u.path.strip_prefix(p).ok())
            .unwrap_or(&u.path)
            .display()
            .to_string();
        let r = ui.add(
            egui::Button::new(RichText::new(format!("{what}{file}:{}", u.line)).color(TEXT))
                .frame(false),
        );
        ui.label(
            RichText::new(&u.text)
                .monospace()
                .color(MUTED)
                .size(FONT_SMALL),
        );
        if r.clicked() {
            self.out
                .push(StoryOut::Go(Link::line(u.path.clone(), u.line)));
        }
    }
}
