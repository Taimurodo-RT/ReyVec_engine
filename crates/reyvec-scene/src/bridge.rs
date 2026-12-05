//! Провода через границу листа и объёма (шаг С.2, `docs/world-merge.md`).
//!
//! Лист и объём шагают каждый в своём потоке логики и друг друга не видят. Провод,
//! который ведёт в другую часть мира (`объём/ворота` с листа, `цех/дверь` из объёма),
//! не находит цель у себя: его действие уходит письмом [`Far`] на общую почту [`Post`]
//! в ящик той части. Часть забирает свои письма в начале следующего шага логики и
//! делает с предметом то же, что сделал бы провод внутри неё. Задержка — один шаг
//! логики (1/60 с); провод с `after` ждёт своё время у отправителя.
//!
//! Имена частей: лист зовётся своим именем из файла уровня, объём —
//! [`reyvec_frame::SPACE_NAME`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::{Signal, WireAction};

/// Больше писем в одном ящике — части нет или она не забирает почту: старые
/// выбрасываются, чтобы ящик не рос без конца.
pub const MAX_LETTERS: usize = 1024;

/// Действие провода из другой части мира.
#[derive(Clone, Debug, PartialEq)]
pub struct Far {
    /// Имя предмета внутри части, которой письмо.
    pub to: String,
    pub action: WireAction,
    /// На какой сигнал сработал провод (для скрипта: `on_signal`).
    pub signal: Signal,
    /// Кто подал сигнал, полным именем: `цех/кнопка` или `объём/рычаг`.
    pub from: String,
}

/// Общая почта частей мира: ящик на часть и замеченные ошибки проводов.
#[derive(Default)]
pub struct Post {
    boxes: Mutex<HashMap<String, Vec<Far>>>,
    problems: Mutex<Vec<String>>,
    /// Сюжет мира (С.2в): его кладёт лист, объём его слышит и спрашивает.
    story: Mutex<Option<reyvec_script::SharedStory>>,
}

impl std::fmt::Debug for Post {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Post")
            .field("boxes", &lock(&self.boxes).len())
            .field("story", &lock(&self.story).is_some())
            .finish()
    }
}

impl Post {
    /// Письмо части `part`.
    pub fn send(&self, part: &str, far: Far) {
        let mut boxes = lock(&self.boxes);
        let letters = boxes.entry(part.to_owned()).or_default();
        if letters.len() >= MAX_LETTERS {
            letters.remove(0);
        }
        letters.push(far);
    }

    /// Письма части `part`, ящик пустеет.
    pub fn take(&self, part: &str) -> Vec<Far> {
        lock(&self.boxes)
            .get_mut(part)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Провод через границу не сработал (нет предмета, не то действие). Одна и та же
    /// ошибка пишется в журнал один раз.
    pub fn problem(&self, text: String) {
        let mut all = lock(&self.problems);
        if !all.contains(&text) {
            tracing::warn!("Провод через границу: {text}");
            all.push(text);
        }
    }

    /// Сюжет мира: его кладёт лист, у которого есть папка `story/` (С.2в).
    pub fn set_story(&self, story: Option<reyvec_script::SharedStory>) {
        *lock(&self.story) = story;
    }

    /// Сюжет мира, если лист его положил.
    pub fn story(&self) -> Option<reyvec_script::SharedStory> {
        lock(&self.story).clone()
    }

    /// Ошибки проводов через границу с начала игры.
    pub fn problems(&self) -> Vec<String> {
        lock(&self.problems).clone()
    }
}

/// Ящик одной части мира: её имя и общая почта.
#[derive(Clone, Debug)]
pub struct Mailbox {
    /// Имя части: имя листа или [`reyvec_frame::SPACE_NAME`].
    pub name: String,
    pub post: Arc<Post>,
}

impl Mailbox {
    pub fn new(name: &str, post: Arc<Post>) -> Self {
        Self {
            name: name.to_owned(),
            post,
        }
    }

    /// Провод с предмета `from` этой части к `part/to`.
    pub fn send(&self, part: &str, to: &str, action: WireAction, signal: Signal, from: &str) {
        self.post.send(
            part,
            Far {
                to: to.to_owned(),
                action,
                signal,
                from: format!("{}/{from}", self.name),
            },
        );
    }

    /// Письма этой части.
    pub fn take(&self) -> Vec<Far> {
        self.post.take(&self.name)
    }

    /// Ошибка провода, пришедшего в эту часть.
    pub fn problem(&self, far: &Far, what: &str) {
        self.post.problem(format!(
            "провод «{}» → «{}/{}» ({:?}): {what}",
            far.from, self.name, far.to, far.action
        ));
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_reach_only_their_part() {
        let post = Arc::new(Post::default());
        let sheet = Mailbox::new("цех", post.clone());
        let space = Mailbox::new(reyvec_frame::SPACE_NAME, post.clone());
        sheet.send(
            reyvec_frame::SPACE_NAME,
            "ворота",
            WireAction::Open,
            Signal::Pressed,
            "кнопка",
        );
        assert!(sheet.take().is_empty());
        let got = space.take();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].to, "ворота");
        assert_eq!(got[0].from, "цех/кнопка");
        assert!(space.take().is_empty(), "письмо берётся один раз");
    }

    #[test]
    fn a_box_nobody_reads_does_not_grow_forever() {
        let post = Post::default();
        for i in 0..MAX_LETTERS + 10 {
            post.send(
                "нет",
                Far {
                    to: i.to_string(),
                    action: WireAction::Open,
                    signal: Signal::Pressed,
                    from: String::new(),
                },
            );
        }
        let got = post.take("нет");
        assert_eq!(got.len(), MAX_LETTERS);
        assert_eq!(got[0].to, "10");
    }

    #[test]
    fn the_same_problem_is_kept_once() {
        let post = Post::default();
        post.problem("а".into());
        post.problem("а".into());
        assert_eq!(post.problems(), vec!["а".to_owned()]);
    }
}
