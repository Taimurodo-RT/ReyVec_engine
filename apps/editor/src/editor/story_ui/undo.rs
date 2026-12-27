//! Отмена в заметках «Сюжета» (К.3в, `docs/editor-growth.md`): персонаж, задание и
//! переменные мира помнят свои прошлые состояния с подписью («правка «Лиса»»). Буквы
//! одного поля подряд — один шаг, как в «Данных». У диалога своя история схемы
//! (`dialog_graph.rs`), у перевода — таблица строк, её правят по ячейке.

use std::collections::BTreeMap;

use egui::Id;
use reyvec_story::format::Value;
use reyvec_story::{Character, Quest, Story};

use super::Item;
use crate::editor::history::Steps;

/// Сколько шагов помнит каждая заметка.
const LIMIT: usize = 100;

/// Заметка, какой она была.
#[derive(Clone)]
enum Snap {
    Vars(BTreeMap<String, Value>),
    Character(Character),
    Quest(Quest),
    Page(String),
    Location(reyvec_story::Location),
}

fn snap(story: &Story, item: &Item) -> Option<Snap> {
    match item {
        Item::Vars => Some(Snap::Vars(story.vars.clone())),
        Item::Character(id) => story.characters.get(id).cloned().map(Snap::Character),
        Item::Quest(id) => story.quests.get(id).cloned().map(Snap::Quest),
        Item::Page(n) => story.pages.get(n).cloned().map(Snap::Page),
        Item::Location(id) => story.locations.get(id).cloned().map(Snap::Location),
        Item::Dialog(_) | Item::Lang(_) => None,
    }
}

fn put(story: &mut Story, item: &Item, s: Snap) {
    match (item, s) {
        (Item::Vars, Snap::Vars(v)) => story.vars = v,
        (Item::Character(id), Snap::Character(c)) => {
            story.characters.insert(id.clone(), c);
        }
        (Item::Quest(id), Snap::Quest(q)) => {
            story.quests.insert(id.clone(), q);
        }
        (Item::Page(n), Snap::Page(t)) => {
            story.pages.insert(n.clone(), t);
        }
        (Item::Location(id), Snap::Location(l)) => {
            story.locations.insert(id.clone(), l);
        }
        _ => {}
    }
}

/// Истории заметок: у каждой своя, пока редактор открыт.
#[derive(Default)]
pub(super) struct NoteUndo {
    steps: BTreeMap<Item, Steps<Snap>>,
    /// Заметка после прошлой правки и поле, в котором печатают.
    shadow: Option<(Item, Snap)>,
    focus: Option<Id>,
}

impl NoteUndo {
    /// Своя ли история у заметки (у диалога и перевода — нет).
    pub(super) fn covers(item: &Item) -> bool {
        matches!(
            item,
            Item::Vars | Item::Character(_) | Item::Quest(_) | Item::Page(_) | Item::Location(_)
        )
    }

    /// Кадр заметки `item` нарисован; `changed` — её поправили в этом кадре, `focus` — поле
    /// ввода. Правка другого поля — новый шаг с подписью `label`.
    pub(super) fn track(
        &mut self,
        story: &Story,
        item: &Item,
        focus: Option<Id>,
        changed: bool,
        label: impl FnOnce() -> String,
    ) {
        if !self.shadow.as_ref().is_some_and(|(i, _)| i == item) {
            self.shadow = snap(story, item).map(|s| (item.clone(), s));
            self.focus = None;
            return;
        }
        if changed {
            let same_field = focus.is_some() && focus == self.focus;
            if !same_field && let Some((_, before)) = self.shadow.take() {
                self.steps
                    .entry(item.clone())
                    .or_insert_with(|| Steps::new(LIMIT))
                    .push(label(), before);
            }
            self.focus = focus;
            self.shadow = snap(story, item).map(|s| (item.clone(), s));
        } else if focus != self.focus {
            self.focus = None;
        }
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в заметке.
    pub(super) fn labels(&self, item: &Item) -> (Option<&str>, Option<&str>) {
        let s = self.steps.get(item);
        (s.and_then(Steps::undo_label), s.and_then(Steps::redo_label))
    }

    /// Отменить (`back`) или вернуть правку заметки. `true` — заметка поменялась.
    pub(super) fn step(&mut self, story: &mut Story, item: &Item, back: bool) -> bool {
        let (Some(steps), Some(mut now)) = (self.steps.get_mut(item), snap(story, item)) else {
            return false;
        };
        let done = if back {
            steps.undo(&mut now)
        } else {
            steps.redo(&mut now)
        };
        if done.is_none() {
            return false;
        }
        put(story, item, now.clone());
        self.shadow = Some((item.clone(), now));
        true
    }

    /// Сюжет перечитали с диска или переименовали имена: прошлые состояния больше не
    /// подходят.
    pub(super) fn clear(&mut self) {
        self.steps.clear();
        self.shadow = None;
        self.focus = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_story::LineSettings;

    fn fox() -> Character {
        Character {
            format: "reyvec-character".into(),
            version: reyvec_story::format::VERSION,
            id: "lisa".into(),
            name: "Лиса".into(),
            color: "#AEB5C4".into(),
            about: String::new(),
            lines: LineSettings::default(),
            relations: BTreeMap::new(),
            day: Vec::new(),
            chats: Vec::new(),
            blocks: BTreeMap::new(),
            parts: Vec::new(),
            gone: String::new(),
        }
    }

    /// Правки персонажа: буквы одного поля — один шаг, другое поле — новый; отмена и
    /// повтор с подписью.
    #[test]
    fn character_edits_undo_by_field() {
        let mut story = Story::default();
        story.characters.insert("lisa".into(), fox());
        let item = Item::Character("lisa".into());
        let mut u = NoteUndo::default();
        let label = || "правка «Лиса»".to_string();
        let name = Some(Id::unique("name"));
        let about = Some(Id::unique("about"));
        u.track(&story, &item, None, false, label);
        for typed in ["Лиса Алиса", "Лиса Алиса!"] {
            story.characters.get_mut("lisa").unwrap().name = typed.into();
            u.track(&story, &item, name, true, label);
        }
        story.characters.get_mut("lisa").unwrap().about = "хитрая".into();
        u.track(&story, &item, about, true, label);
        assert_eq!(u.labels(&item), (Some("правка «Лиса»"), None));
        assert!(u.step(&mut story, &item, true));
        assert_eq!(story.characters["lisa"].about, "");
        assert_eq!(story.characters["lisa"].name, "Лиса Алиса!");
        assert!(u.step(&mut story, &item, true));
        assert_eq!(
            story.characters["lisa"].name, "Лиса",
            "буквы имени — один шаг"
        );
        assert!(!u.step(&mut story, &item, true));
        assert!(u.step(&mut story, &item, false));
        assert_eq!(story.characters["lisa"].name, "Лиса Алиса!");
        assert_eq!(u.labels(&item).1, Some("правка «Лиса»"));
        u.clear();
        assert_eq!(u.labels(&item), (None, None));
    }
}
