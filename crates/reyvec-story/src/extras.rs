//! Дополнительно (Нв.5): галерея картинок, концовки, главы и комната музыки.
//!
//! [`Extras`] — что вообще есть в истории (все фоны и музыка карточек «Сцена», все
//! концовки, главы), [`Unlocked`] — что игрок уже видел за все свои игры. Открытое не
//! пропадает с новой игрой и с загрузкой: оно лежит отдельным файлом рядом с
//! сохранениями ([`Unlocked::FILE`]).

use std::collections::BTreeSet;

use crate::format::Node;
use crate::{Shot, State, Story};

/// Глава для «Выбора главы»: диалог с карточкой «Сцена».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter {
    pub dialog: String,
    pub title: String,
}

/// Что есть в истории для экранов «Дополнительно».
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// Пути фонов (как в карточках), по порядку диалогов и карточек, без повторов.
    pub pictures: Vec<String>,
    /// Пути музыки так же.
    pub music: Vec<String>,
    /// Названия концовок (по ним открытое помнится в [`Unlocked`]).
    pub endings: Vec<String>,
    /// Названия концовок на экране, по порядку `endings` (Нв.10: на языке игрока,
    /// [`Extras::translate`]). Пусто — как `endings`.
    pub ending_names: Vec<String>,
    pub chapters: Vec<Chapter>,
}

impl Extras {
    pub fn of(story: &Story) -> Extras {
        let mut out = Extras::default();
        let mut pictures = BTreeSet::new();
        let mut music = BTreeSet::new();
        for d in story.dialogs.values() {
            let mut novel = false;
            for n in &d.nodes {
                if let Node::Scene { shot, .. } = n {
                    novel = true;
                    // Живой фон (сцена) в галерею не идёт: смотреть его не на чем.
                    if !shot.background.is_empty()
                        && shot.live().is_none()
                        && pictures.insert(shot.background.clone())
                    {
                        out.pictures.push(shot.background.clone());
                    }
                    if !shot.music.is_empty() && music.insert(shot.music.clone()) {
                        out.music.push(shot.music.clone());
                    }
                }
            }
            if novel {
                out.chapters.push(Chapter {
                    dialog: d.id.clone(),
                    title: if d.title.trim().is_empty() {
                        d.id.clone()
                    } else {
                        d.title.clone()
                    },
                });
            }
        }
        out.endings = crate::endings::endings(story)
            .into_iter()
            .map(|e| e.title)
            .collect();
        out
    }

    /// Названия на языке игрока (Нв.10): концовка — ключ перевода `ending.<название>`,
    /// глава — `chapter.<диалог>`; нет перевода — как в файлах.
    pub fn translate(&mut self, story: &Story, state: &State) {
        self.ending_names = self
            .endings
            .iter()
            .map(|e| story.text(&format!("ending.{e}"), e, state).to_owned())
            .collect();
        for c in &mut self.chapters {
            c.title = story
                .text(&format!("chapter.{}", c.dialog), &c.title, state)
                .to_owned();
        }
    }

    /// Название концовки `i` на экране.
    pub fn ending_name(&self, i: usize) -> &str {
        self.ending_names
            .get(i)
            .or_else(|| self.endings.get(i))
            .map_or("", String::as_str)
    }

    /// Есть ли что показывать: история новеллы (с карточками «Сцена» или концовками).
    pub fn any(&self) -> bool {
        !self.chapters.is_empty() || !self.endings.is_empty()
    }
}

/// Что игрок уже открыл за все игры.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Unlocked {
    pub pictures: BTreeSet<String>,
    pub music: BTreeSet<String>,
    pub endings: BTreeSet<String>,
    /// Диалоги, которые начинались.
    pub chapters: BTreeSet<String>,
}

impl Unlocked {
    /// Имя файла в папке сохранений игры.
    pub const FILE: &'static str = "otkryto.ron";

    /// Добавить увиденное: концовки и начатые диалоги из состояния, фон и музыку кадра.
    /// `true` — открылось новое.
    pub fn take(&mut self, state: &State, shot: Option<&Shot>) -> bool {
        let mut new = false;
        for e in &state.endings {
            new |= self.endings.insert(e.clone());
        }
        for d in &state.talked {
            new |= self.chapters.insert(d.clone());
        }
        if let Some(s) = shot {
            if !s.background.is_empty() && s.live().is_none() {
                new |= self.pictures.insert(s.background.clone());
            }
            if !s.music.is_empty() {
                new |= self.music.insert(s.music.clone());
            }
        }
        new
    }

    /// Прочитать из текста файла; испорченный файл — ничего не открыто.
    pub fn parse(text: &str) -> Unlocked {
        ron::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story() -> Story {
        let (story, problems) = Story::from_texts(crate::EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        story
    }

    #[test]
    fn extras_list_what_the_story_has_and_unlocked_remembers_what_was_seen() {
        let mut story = story();
        let mut d = story.dialogs.values().next().unwrap().clone();
        d.id = "glava1".into();
        d.title = "Глава 1".into();
        d.nodes.insert(
            0,
            Node::Scene {
                id: "kadr".into(),
                at: Default::default(),
                shot: Shot::parse_line("фон=les.png музыка=les.ogg").unwrap(),
                next: String::new(),
            },
        );
        story.dialogs.insert(d.id.clone(), d);
        let x = Extras::of(&story);
        assert_eq!(x.pictures, ["les.png"]);
        assert_eq!(x.music, ["les.ogg"]);
        assert_eq!(
            x.chapters,
            [Chapter {
                dialog: "glava1".into(),
                title: "Глава 1".into()
            }]
        );
        assert!(x.any());

        let mut open = Unlocked::default();
        let mut state = story.new_state();
        assert!(!open.take(&state, None));
        state.talked.insert("glava1".into());
        state.endings.insert("Бор".into());
        let shot = Shot::parse_line("фон=les.png").unwrap();
        assert!(open.take(&state, Some(&shot)));
        assert!(!open.take(&state, Some(&shot)), "второй раз нового нет");
        let back = Unlocked::parse(&open.to_text());
        assert_eq!(back, open);
        assert!(back.pictures.contains("les.png") && back.endings.contains("Бор"));
        assert_eq!(Unlocked::parse("мусор"), Unlocked::default());
    }
}
