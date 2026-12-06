//! Разговор для экранов интерфейса (МС.2): что сюжет сейчас показывает, выкладывается
//! ключами `story.*` в экран `ui/story.rui`, а кнопки экрана и клавиши отвечают сюжету.
//!
//! Сюжет ведёт поток логики ([`reyvec_scene::SharedStory`]): он кладёт реплику в
//! `screen` и ждёт `answer`. Здесь раз в кадр на это смотрит [`StoryScreen::sync`] и
//! ведёт [`Stage`] — модель «что на экране» из `reyvec-story` (МС.1): текущая реплика,
//! ждёт ли она игрока, история. Сами ключи перечислены в `reyvec_story::bridge::KEYS`.
//!
//! «Пропуск» отвечает «дальше» сам, пока не встретит выбор; «Авто» — тоже сам, но дав
//! время прочитать. Оба выключаются, когда разговор кончился.

use std::time::{Duration, Instant};

use reyvec_scene::{Answer, Screen, SharedStory, lock_story};
use reyvec_story::bridge::{Action, Slot, Stage};

/// «Авто»: сколько держать реплику — столько и ещё столько же за каждую букву.
const AUTO_BASE: Duration = Duration::from_millis(1200);
const AUTO_PER_LETTER: Duration = Duration::from_millis(45);

#[derive(Default)]
pub(crate) struct StoryScreen {
    stage: Stage,
    /// Что сюжет показывал в прошлый раз: по смене видно новую реплику.
    last: Option<Screen>,
    /// Игрок уже ответил на то, что на экране; сюжет ответ ещё не забрал.
    answered: bool,
    /// На экране карточка «Подождать» без реплики.
    pause: bool,
    skip: bool,
    auto: bool,
    /// Когда показана нынешняя реплика (для «Авто»).
    since: Option<Instant>,
}

impl StoryScreen {
    /// Раз в кадр: что сюжет показывает сейчас.
    pub(crate) fn sync(&mut self, host: &SharedStory) {
        self.sync_at(host, Instant::now());
    }

    fn sync_at(&mut self, host: &SharedStory, now: Instant) {
        let mut h = lock_story(host);
        if !h.busy() {
            if self.stage.talking() || self.pause {
                self.stage.end();
            }
            self.last = None;
            self.answered = false;
            self.pause = false;
            self.skip = false;
            self.auto = false;
            return;
        }
        let taken = self.answered && h.answer.is_none();
        if h.screen != self.last || (taken && h.screen.is_some()) {
            self.last.clone_from(&h.screen);
            self.answered = false;
            self.since = Some(now);
            match &h.screen {
                Some(Screen::Line(shown)) => {
                    self.pause = false;
                    self.stage.show(shown);
                }
                Some(Screen::Pause) => self.pause = true,
                // Между репликами: прошлая остаётся на экране, но уже не ждёт.
                None => self.pause = false,
            }
        } else if taken {
            self.answered = false;
        }
        // «Пропуск» и «Авто» отвечают сами, выбор всегда за игроком.
        let waits = h.screen.is_some() && !self.answered && h.answer.is_none();
        let choices = matches!(&h.screen, Some(Screen::Line(s)) if !s.choices.is_empty());
        if waits && !choices && (self.skip || self.auto) {
            let read = match (&h.screen, self.since) {
                _ if self.skip => true,
                (Some(Screen::Line(s)), Some(since)) => {
                    let letters = s.text.chars().count() as u32;
                    now.duration_since(since) >= AUTO_BASE + AUTO_PER_LETTER * letters
                }
                _ => true,
            };
            if read {
                h.answer = Some(Answer::Next);
                self.answered = true;
                self.stage.next();
            }
        }
        if choices {
            self.skip = false;
        }
    }

    /// Действие кнопки экрана, клавиши или скрипта. `true` — сюжет его принял.
    pub(crate) fn act(&mut self, host: &SharedStory, action: Action) -> bool {
        // Между кадрами сюжет мог показать новую реплику: ответ — на неё.
        let (skip, auto) = (self.skip, self.auto);
        (self.skip, self.auto) = (false, false);
        self.sync(host);
        (self.skip, self.auto) = (skip && self.talking(), auto && self.talking());
        let mut h = lock_story(host);
        if !h.busy() {
            return false;
        }
        let choices = match &h.screen {
            Some(Screen::Line(s)) => s.choices.len(),
            _ => 0,
        };
        match action {
            Action::Next => {
                if h.screen.is_none() || choices > 0 || self.answered {
                    return false;
                }
                h.answer = Some(Answer::Next);
                self.stage.next();
            }
            Action::Choose(i) => {
                if i >= choices || self.answered {
                    return false;
                }
                h.answer = Some(Answer::Choose(i));
                self.stage.choose(i);
            }
            Action::Skip => {
                self.skip = !self.skip;
                self.auto = false;
                return true;
            }
            Action::Auto => {
                self.auto = !self.auto;
                self.skip = false;
                self.since = Some(Instant::now());
                return true;
            }
            // Историю открывает сам экран (у него свой экран History).
            Action::History => return false,
        }
        self.answered = true;
        true
    }

    /// Ключи `story.*` и их значения для экрана.
    pub(crate) fn slots(&self) -> Vec<(String, Slot)> {
        let mut slots = self.stage.slots();
        if self.pause {
            // Карточка «Подождать»: реплики нет, но экран ждёт нажатия.
            for (path, slot) in &mut slots {
                match path.as_str() {
                    "story.talking" | "story.say.waiting" => *slot = Slot::Flag(true),
                    "story.say.text" => *slot = Slot::Text("…".to_owned()),
                    "story.say.name" | "story.say.who" => *slot = Slot::Text(String::new()),
                    "story.role" => *slot = Slot::Text("say".to_owned()),
                    _ => {}
                }
            }
        }
        slots.push(("story.skip".to_owned(), Slot::Flag(self.skip)));
        slots.push(("story.auto".to_owned(), Slot::Flag(self.auto)));
        slots
    }

    /// Идёт ли разговор, который видно на экране.
    pub(crate) fn talking(&self) -> bool {
        self.stage.talking() || self.pause
    }

    /// Новая игра или загрузка: история разговоров забывается.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_scene::StoryHost;
    use reyvec_scene::story::Story;
    use std::sync::{Arc, Mutex};

    /// Пример «кузнец и руда»: реплика, реплика с выбором, реплика, конец.
    fn host() -> SharedStory {
        let (story, problems) = Story::from_texts(reyvec_scene::story::EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        let mut h = StoryHost::new(story);
        assert_eq!(h.talk("kuznec.privet"), Ok(true));
        h.advance(0.016);
        Arc::new(Mutex::new(h))
    }

    fn step(h: &SharedStory) {
        lock_story(h).advance(0.016);
    }

    fn slot(s: &StoryScreen, path: &str) -> Option<Slot> {
        s.slots()
            .into_iter()
            .find(|(p, _)| p == path)
            .map(|(_, v)| v)
    }

    fn flag(s: &StoryScreen, path: &str) -> bool {
        slot(s, path) == Some(Slot::Flag(true))
    }

    fn text(s: &StoryScreen, path: &str) -> String {
        match slot(s, path) {
            Some(Slot::Text(t)) => t,
            other => panic!("{path}: {other:?}"),
        }
    }

    #[test]
    fn lines_choices_and_history_reach_the_keys() {
        let h = host();
        let mut s = StoryScreen::default();
        s.sync(&h);
        assert!(flag(&s, "story.talking") && flag(&s, "story.say.waiting"));
        for (path, _) in s.slots() {
            assert!(
                reyvec_story::bridge::key_of(&path).is_some(),
                "{path} нет в KEYS"
            );
        }
        assert_eq!(
            text(&s, "story.say.text"),
            "Чего надо, чужак? Я кузнец, если что."
        );
        assert_eq!(text(&s, "story.say.who"), "kuznec");
        assert!(s.act(&h, Action::Next));
        assert!(!s.act(&h, Action::Next), "второй ответ на ту же реплику");
        s.sync(&h);
        assert!(!flag(&s, "story.say.waiting"));
        step(&h);
        s.sync(&h);
        assert_eq!(text(&s, "story.say.text"), "Что тебе нужно?");
        assert_eq!(slot(&s, "story.choices"), Some(Slot::Count(2)));
        assert_eq!(text(&s, "story.choices.0.text"), "Мне нужен меч.");
        assert!(!s.act(&h, Action::Next), "на выбор «дальше» не отвечает");
        assert!(!s.act(&h, Action::Choose(5)));
        assert!(s.act(&h, Action::Choose(0)));
        step(&h);
        s.sync(&h);
        assert_eq!(
            text(&s, "story.say.text"),
            "Меч? Принеси три куска руды — выкую."
        );
        assert!(s.act(&h, Action::Next));
        for _ in 0..3 {
            step(&h);
        }
        s.sync(&h);
        assert!(!flag(&s, "story.talking"));
        assert!(!s.talking());
        // История осталась: две реплики, выбор, реплика.
        assert_eq!(slot(&s, "story.history"), Some(Slot::Count(4)));
        assert_eq!(text(&s, "story.history.2.text"), "Мне нужен меч.");
        assert!(flag(&s, "story.history.2.chosen"));
    }

    #[test]
    fn skip_stops_at_a_choice_and_auto_waits_to_read() {
        let h = host();
        let mut s = StoryScreen::default();
        s.sync(&h);
        assert!(s.act(&h, Action::Skip));
        for _ in 0..6 {
            s.sync(&h);
            step(&h);
        }
        s.sync(&h);
        assert_eq!(text(&s, "story.say.text"), "Что тебе нужно?");
        assert!(flag(&s, "story.say.waiting"), "выбор ждёт игрока");
        assert!(!flag(&s, "story.skip"), "на выборе пропуск выключился");
        assert!(s.act(&h, Action::Choose(0)));
        step(&h);
        let start = Instant::now();
        s.sync_at(&h, start);
        assert!(s.act(&h, Action::Auto));
        s.since = Some(start);
        s.sync_at(&h, start + Duration::from_millis(300));
        assert!(flag(&s, "story.say.waiting"), "ещё читает");
        s.sync_at(&h, start + Duration::from_secs(5));
        assert!(!flag(&s, "story.say.waiting"), "прочитано: дальше само");
        for _ in 0..3 {
            step(&h);
        }
        s.sync(&h);
        assert!(!s.talking() && !flag(&s, "story.auto"));
    }
}
