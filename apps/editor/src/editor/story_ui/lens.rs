//! Линза (Сю.28): смотреть на сюжет через одну главу или одного персонажа.
//!
//! Выбрал «Глава 1» — дерево, карта сюжета, доска глав и «Проверка» показывают только
//! её сцены и то, что с ними связано на шаг: кто говорит, какие задания и переменные они
//! трогают, где идут, какие заметки на них ссылаются. Выбрал «Кузнец» — его лист, диалоги,
//! где он говорит, и их связи. Сто диалогов перестают мешать друг другу.

use std::collections::BTreeSet;

use egui::{Color32, RichText, Stroke, Ui};
use reyvec_story::Node;

use super::super::theme::*;
use super::board::chapter_of;
use super::{Item, StoryUi, backlinks, outlinks, title_or_id};

/// Через что смотреть.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Lens {
    /// Глава доски: папка первого уровня в «Диалогах» (`""` — диалоги без главы).
    Chapter(String),
    /// Персонаж (имя в коде).
    Character(String),
}

/// Как часто пересчитывать набор линзы, секунды: сюжет мог поменяться.
const REFRESH: f64 = 1.0;

/// Что видно через линзу: начальные заметки и всё, что с ними связано на шаг.
pub(super) fn lens_items(s: &reyvec_story::Story, lens: &Lens) -> BTreeSet<Item> {
    let seeds: Vec<Item> = match lens {
        Lens::Chapter(ch) => s
            .dialogs
            .keys()
            .filter(|id| chapter_of(s, id) == *ch)
            .map(|id| Item::Dialog(id.clone()))
            .collect(),
        Lens::Character(who) => std::iter::once(Item::Character(who.clone()))
            .chain(
                s.dialogs
                    .values()
                    .filter(|d| {
                        d.with.contains(who)
                            || d.nodes.iter().any(|n| {
                                matches!(n, Node::Line { who: w, .. }
                                    | Node::Generate { who: w, .. } if w == who)
                            })
                    })
                    .map(|d| Item::Dialog(d.id.clone())),
            )
            .collect(),
    };
    let mut out: BTreeSet<Item> = seeds.iter().cloned().collect();
    for seed in &seeds {
        out.extend(outlinks(s, seed));
        out.extend(backlinks(s, seed).into_iter().map(|(i, _)| i));
        // Место сцены и кто в ней говорит.
        if let Item::Dialog(id) = seed
            && let Some(d) = s.dialogs.get(id)
        {
            if !d.place.is_empty() {
                out.insert(Item::Location(d.place.clone()));
            }
            for n in &d.nodes {
                if let Node::Line { who, .. } | Node::Generate { who, .. } = n {
                    out.insert(Item::Character(who.clone()));
                }
            }
        }
    }
    out.retain(|i| super::exists(s, i));
    out
}

impl StoryUi {
    /// Пересчитать набор линзы, если пора (или линза сменилась — тогда `force`).
    pub(super) fn refresh_lens(&mut self, now: f64, force: bool) {
        let Some(lens) = &self.lens else {
            self.lens_set = None;
            return;
        };
        if !force && self.lens_set.is_some() && (0.0..REFRESH).contains(&(now - self.lens_at)) {
            return;
        }
        self.lens_set = Some(lens_items(&self.story, lens));
        self.lens_at = now;
    }

    /// Видна ли заметка через линзу (без линзы — всё видно).
    pub(super) fn in_lens(&self, item: &Item) -> bool {
        match (&self.lens_set, item) {
            (None, _) | (_, Item::Vars) => true,
            (Some(set), _) => set.contains(item),
        }
    }

    /// Строки «Проверки», видные через линзу: по файлам заметок набора (мир — всегда).
    pub(super) fn lens_problems(&self) -> Vec<&reyvec_story::Problem> {
        let Some(set) = &self.lens_set else {
            return self.problems.iter().collect();
        };
        let files: BTreeSet<String> = set
            .iter()
            .chain(std::iter::once(&Item::Vars))
            .map(|i| super::file_of(&self.story, i))
            .collect();
        self.problems
            .iter()
            .filter(|p| files.contains(&p.file))
            .collect()
    }

    /// Подпись линзы.
    pub(super) fn lens_name(&self, lens: &Lens) -> String {
        match lens {
            Lens::Chapter(c) if c.is_empty() => "Без главы".into(),
            Lens::Chapter(c) => c.clone(),
            Lens::Character(id) => self
                .story
                .characters
                .get(id)
                .map_or_else(|| id.clone(), |c| title_or_id(&c.name, &c.id)),
        }
    }

    /// Выбор линзы под поиском: список глав и персонажей; включённая видна цветом.
    pub(super) fn lens_bar(&mut self, ui: &mut Ui) {
        let chapters: Vec<String> = {
            let folders = self.subdirs.get("dialogs").cloned().unwrap_or_default();
            super::board::columns(&self.story, &folders, &self.board)
                .into_iter()
                .map(|c| c.chapter)
                .collect()
        };
        let people: Vec<(String, String)> = self
            .story
            .characters
            .values()
            .map(|c| (c.id.clone(), title_or_id(&c.name, &c.id)))
            .collect();
        let before = self.lens.clone();
        ui.horizontal(|ui| {
            let (text, color) = match &self.lens {
                None => ("Линза: весь сюжет".to_string(), TEXT_DIM),
                Some(l) => (format!("Линза: {}", self.lens_name(l)), Color32::WHITE),
            };
            let fill = if self.lens.is_some() {
                SELECT_BG
            } else {
                Color32::TRANSPARENT
            };
            let r = ui.add(
                egui::Button::new(RichText::new(text).color(color).size(FONT_SMALL + 1.0))
                    .fill(fill)
                    .stroke(Stroke::new(LINE, BORDER))
                    .corner_radius(RADIUS_M),
            );
            let r = r.on_hover_text(
                "Смотреть через одну главу или одного персонажа: дерево, карта, доска и \
                 проверка покажут только связанное с ним",
            );
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(200.0);
                if ui
                    .selectable_label(self.lens.is_none(), "Весь сюжет")
                    .clicked()
                {
                    self.lens = None;
                }
                ui.separator();
                ui.label(RichText::new("Главы").color(MUTED).size(FONT_SMALL));
                for ch in &chapters {
                    let l = Lens::Chapter(ch.clone());
                    let name = self.lens_name(&l);
                    if ui
                        .selectable_label(self.lens.as_ref() == Some(&l), name)
                        .clicked()
                    {
                        self.lens = Some(l);
                    }
                }
                ui.separator();
                ui.label(RichText::new("Персонажи").color(MUTED).size(FONT_SMALL));
                for (id, name) in &people {
                    let l = Lens::Character(id.clone());
                    if ui
                        .selectable_label(self.lens.as_ref() == Some(&l), name)
                        .clicked()
                    {
                        self.lens = Some(l);
                    }
                }
            });
            if self.lens.is_some()
                && ui
                    .add(egui::Button::new(RichText::new("×").color(MUTED)).frame(false))
                    .on_hover_text("Снять линзу")
                    .clicked()
            {
                self.lens = None;
            }
        });
        if self.lens != before {
            self.refresh_lens(self.now, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_keeps_a_chapter_or_a_person_with_their_links() {
        let (s, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        // Ученик: его лист, его диалоги, кузнец (говорит с ним), площадь (там здороваются).
        let set = lens_items(&s, &Lens::Character("uchenik".into()));
        for want in [
            Item::Character("uchenik".into()),
            Item::Dialog("uchenik.privet".into()),
            Item::Dialog("kuznec.uchenik".into()),
            Item::Character("kuznec".into()),
            Item::Location("ploshad".into()),
        ] {
            assert!(set.contains(&want), "нет {want:?} в {set:?}");
        }
        assert!(
            !set.contains(&Item::Dialog("kuznec.ruda".into())),
            "{set:?}"
        );
        // Глава без папок — все диалоги.
        let all = lens_items(&s, &Lens::Chapter(String::new()));
        for id in s.dialogs.keys() {
            assert!(all.contains(&Item::Dialog(id.clone())));
        }
        // Глава, которой нет, — пусто.
        assert!(lens_items(&s, &Lens::Chapter("Нет такой".into())).is_empty());
    }
}
