//! Разговор для экранов интерфейса (МС.2): что сюжет сейчас показывает, выкладывается
//! ключами `story.*` в экран `ui/story.rui`, а кнопки экрана и клавиши отвечают сюжету.
//!
//! Сюжет ведёт поток логики ([`reyvec_scene::SharedStory`]): он кладёт реплику в
//! `screen` и ждёт `answer`. Здесь раз в кадр на это смотрит [`StoryScreen::sync`] и
//! ведёт [`Stage`] — модель «что на экране» из `reyvec-story` (МС.1): текущая реплика,
//! ждёт ли она игрока, история. Сами ключи перечислены в `reyvec_story::bridge::KEYS`.
//!
//! «Пропуск» отвечает «дальше» сам, пока не встретит выбор (а в игре и непрочитанную
//! реплику, Нв.3); «Авто» — тоже сам, но дав время прочитать. Оба выключаются, когда
//! разговор кончился. «Назад» (колесо вверх) откатывает на прошлую реплику.

use std::time::{Duration, Instant};

use reyvec_scene::story::quest::{JournalEntry, Status};
use reyvec_scene::{Answer, Heard, Screen, SharedStory, lock_story};
use reyvec_story::bridge::{Action, Slot, Stage};

/// «Авто»: сколько держать реплику — столько и ещё столько же за каждую букву. Первое
/// игрок меняет в «Настройках» (Нв.3г), это — как было до них.
pub(crate) const AUTO_BASE: Duration = Duration::from_millis(1200);
const AUTO_PER_LETTER: Duration = Duration::from_millis(45);

#[derive(Default)]
pub(crate) struct StoryScreen {
    stage: Stage,
    /// Что игрок открыл за все игры (Нв.5): фоны, музыка, концовки, главы.
    unlocked: reyvec_story::extras::Unlocked,
    /// С прошлого [`Self::take_unlocked`] открылось новое.
    unlocked_new: bool,
    /// Что сюжет показывал в прошлый раз: по смене видно новую реплику.
    last: Option<Screen>,
    /// Игрок уже ответил на то, что на экране; сюжет ответ ещё не забрал.
    answered: bool,
    /// На экране карточка «Подождать» без реплики.
    pause: bool,
    skip: bool,
    auto: bool,
    /// «Пропуск» листает только прочитанное (Нв.3): на новой реплике он гаснет.
    skip_read_only: bool,
    /// «Авто» держит реплику столько и ещё по [`AUTO_PER_LETTER`] на букву; `None` —
    /// [`AUTO_BASE`].
    auto_base: Option<Duration>,
    /// Сюжет может откатиться на реплику назад, и игрок попросил отката: следующую
    /// реплику на экране показать как вернувшуюся.
    can_back: bool,
    backed: bool,
    /// Когда показана нынешняя реплика (для «Авто»).
    since: Option<Instant>,
    /// Что герой слышит от персонажей, говорящих между собой (Сю.12).
    heard: Vec<Heard>,
    /// Журнал заданий открыт (клавиша J или кнопка экрана) и его записи.
    journal: bool,
    quests: Vec<JournalEntry>,
    /// Последняя ошибка разговора.
    problem: String,
    /// Кто говорит нынешнюю реплику (МС.4): над кем рисовать пузырь.
    speaker: Option<Speaker>,
    /// Голос нынешней реплики (Зв.5): номер растёт с каждой новой репликой и с концом
    /// разговора, файл — путь от папки проекта (пусто — реплика без голоса).
    voice: (u64, String),
    /// Печать реплики по буквам (МС.6): скорость, букв в секунду (0 — текст сразу), и
    /// когда печать двигали в прошлый раз.
    type_speed: f32,
    typed_at: Option<Instant>,
    /// Голос реплики ещё звучит (Зв.5): «Авто» ждёт его конца, как конца печати.
    voice_on: bool,
    /// Идёт живой разговор (Рч.2): экран показывает строку ввода.
    live: bool,
}

/// Скорость печати реплики в игре, букв в секунду (МС.6).
pub(crate) const TYPE_SPEED: f32 = 40.0;
/// Длинный кадр (окно тащили, игра грузилась) печатает не больше этого, секунд.
const TYPE_STEP_MAX: f32 = 0.1;

/// Говорящий нынешней реплики: по нему игра ищет предмет сцены для пузыря.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Speaker {
    /// Имя персонажа (`uchenik`).
    pub who: String,
    /// Идущий диалог (`uchenik.privet`).
    pub dialog: String,
    /// Он хозяин диалога: первый в списке `with` (с ним и заговорили).
    pub owner: bool,
}

impl Speaker {
    /// Точка над говорящим среди предметов сцены с разговором: предмет с именем
    /// персонажа, иначе (если говорит хозяин диалога) предмет, чей это диалог.
    pub(crate) fn point(&self, talkers: &[reyvec_scene::TalkerView]) -> Option<[f32; 2]> {
        talkers
            .iter()
            .find(|t| t.name == self.who)
            .or_else(|| {
                talkers
                    .iter()
                    .find(|t| self.owner && t.dialog == self.dialog)
            })
            .map(|t| t.at)
    }
}

impl StoryScreen {
    /// Кто говорит реплику, которая сейчас на экране (МС.4); `None` — разговора нет.
    pub(crate) fn speaker(&self) -> Option<&Speaker> {
        self.speaker.as_ref()
    }

    /// Голос реплики на экране (Зв.5): номер и файл от папки проекта. Номер сменился —
    /// пора сыграть этот файл (или замолчать, если он пуст).
    pub(crate) fn voice(&self) -> (u64, &str) {
        (self.voice.0, &self.voice.1)
    }

    /// Текст ключа `story.*` сейчас (пусто — нет такого или он не текст).
    pub(crate) fn text_of(&self, key: &str) -> String {
        self.stage
            .slots()
            .into_iter()
            .find_map(|(p, v)| match v {
                Slot::Text(t) if p == key => Some(t),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Музыка кадра новеллы (Нв.1): файл от папки проекта; пусто — играет своя музыка
    /// уровня.
    pub(crate) fn music(&self) -> &str {
        self.stage.shot().map_or("", |s| s.music.as_str())
    }

    /// Экран разговора игры: реплики печатаются по буквам со скоростью [`TYPE_SPEED`].
    pub(crate) fn typing() -> Self {
        let mut talk = Self::default();
        talk.set_type_speed(TYPE_SPEED);
        talk.skip_read_only = true;
        talk
    }

    /// Скорость печати реплик по буквам (МС.6): 0 — текст появляется сразу.
    pub(crate) fn set_type_speed(&mut self, letters_per_second: f32) {
        self.type_speed = letters_per_second.max(0.0);
        self.stage.set_speed(self.type_speed);
    }

    /// Настройки новеллы игрока (Нв.3г): «Пропуск» листает и непрочитанное (`skip_all`),
    /// «Авто» держит реплику `auto_seconds` и ещё немного на каждую букву.
    pub(crate) fn set_prefs(&mut self, skip_all: bool, auto_seconds: f32) {
        self.skip_read_only = !skip_all;
        self.auto_base = Some(Duration::from_secs_f32(auto_seconds.clamp(0.0, 10.0)));
    }

    fn auto_base(&self) -> Duration {
        self.auto_base.unwrap_or(AUTO_BASE)
    }

    /// Живой фон кадра (Нв.6): сцена `.rscene` от папки проекта, `None` — картинка.
    pub(crate) fn live_scene(&self) -> Option<&str> {
        self.stage.shot().and_then(reyvec_story::Shot::live)
    }

    /// Открытое прошлых игр (Нв.5) из файла.
    pub(crate) fn set_unlocked(&mut self, u: reyvec_story::extras::Unlocked) {
        self.unlocked = u;
    }

    /// Открылось новое — что открыто теперь (записать в файл).
    pub(crate) fn take_unlocked(&mut self) -> Option<reyvec_story::extras::Unlocked> {
        std::mem::take(&mut self.unlocked_new).then(|| self.unlocked.clone())
    }

    pub(crate) fn unlocked(&self) -> &reyvec_story::extras::Unlocked {
        &self.unlocked
    }

    /// Игра говорит, звучит ли ещё голос реплики (Зв.5): «Авто» его дослушивает.
    pub(crate) fn set_voice_playing(&mut self, on: bool) {
        self.voice_on = on;
    }

    /// Раз в кадр: что сюжет показывает сейчас.
    pub(crate) fn sync(&mut self, host: &SharedStory) {
        self.sync_at(host, crate::clock::now());
    }

    fn sync_at(&mut self, host: &SharedStory, now: Instant) {
        // Печать по буквам идёт по часам кадра; новая реплика начнёт с первой буквы.
        let dt = self
            .typed_at
            .map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        self.typed_at = Some(now);
        self.stage.tick(dt.min(TYPE_STEP_MAX));
        let mut h = lock_story(host);
        self.heard.clone_from(&h.heard);
        self.quests = if self.journal {
            h.story.journal(&h.state)
        } else {
            Vec::new()
        };
        self.problem = h.problems.last().cloned().unwrap_or_default();
        self.live = h.live();
        self.can_back = h.can_step_back();
        // Кадр визуальной новеллы (Нв.1): что задала последняя карточка «Сцена», и папка
        // проекта, от которой считаются картинки фона и портретов.
        self.stage
            .set_project(h.story.dir.as_deref().and_then(std::path::Path::parent));
        let shot = h.talk.as_ref().and_then(|t| t.shot.as_ref());
        self.unlocked_new |= self.unlocked.take(&h.state, shot);
        if self.stage.shot() != shot {
            self.stage.set_shot(shot);
        }
        // Игровая вставка (Нв.8): окно новеллы прячется, как без разговора.
        if !h.busy() || h.play.is_some() {
            if self.stage.talking() || self.pause {
                self.stage.end();
            }
            if !self.voice.1.is_empty() {
                self.voice = (self.voice.0 + 1, String::new());
            }
            self.speaker = None;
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
                    if std::mem::take(&mut self.backed) {
                        // Откат (Нв.3) ставит прошлый кадр сразу, без переходов.
                        self.stage.finish_staging();
                        self.stage.back_to(shown);
                    } else {
                        self.stage.show(shown);
                    }

                    let file = shown.settings.voice.clone().unwrap_or_default();
                    if !(file.is_empty() && self.voice.1.is_empty()) {
                        self.voice = (self.voice.0 + 1, file);
                    }
                    let dialog = h.talk.as_ref().map(|t| t.dialog.clone());
                    self.speaker = dialog.map(|dialog| Speaker {
                        owner: h
                            .story
                            .dialogs
                            .get(&dialog)
                            .is_some_and(|d| d.with.first() == Some(&shown.who)),
                        who: shown.who.clone(),
                        dialog,
                    });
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
        // «Пропуск» прочитанного (Нв.3) гаснет на новой реплике.
        if self.skip && self.skip_read_only && matches!(&h.screen, Some(Screen::Line(s)) if !s.read)
        {
            self.skip = false;
        }
        if self.skip {
            // «Пропуск» не ждёт ни печати, ни постановки кадра (Нв.4).
            self.stage.finish_staging();
            if self.stage.typing() || self.stage.paused() {
                self.stage.finish_all();
            }
        }
        // «Авто» отсчитывает время на чтение с конца печати, голоса и смены кадра.
        let busy = self.stage.typing() || self.voice_on || self.stage.staging_busy();
        if busy && !self.skip {
            self.since = Some(now);
        }
        // `{w}` (ТК.6): «Авто» после времени на чтение печатает дальше сам.
        if self.auto && self.stage.paused() {
            if let Some(since) = self.since
                && now.duration_since(since) >= self.auto_base()
            {
                self.stage.go_on();
                self.since = Some(now);
            }
            return;
        }
        // `{nw}`: допечатанная реплика листается без игрока.
        if waits && !choices && self.stage.no_wait() && !busy && !self.stage.paused() {
            h.answer = Some(Answer::Next);
            self.answered = true;
            self.stage.next();
            return;
        }
        if waits && !choices && (self.skip || self.auto) {
            let read = match (&h.screen, self.since) {
                _ if self.skip => true,
                _ if busy => false,
                (Some(Screen::Line(s)), Some(since)) => {
                    let letters = s.text.chars().count() as u32;
                    now.duration_since(since) >= self.auto_base() + AUTO_PER_LETTER * letters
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

    /// Своя реплика игрока в живом разговоре (Рч.2): строка ввода экрана. `true` — принято.
    pub(crate) fn say(&mut self, host: &SharedStory, text: &str) -> bool {
        self.sync(host);
        let mut h = lock_story(host);
        if !h.live() || text.trim().is_empty() {
            return false;
        }
        h.say(text);
        true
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
                if h.screen.is_none() || self.answered {
                    return false;
                }
                // Кадр ещё сменяется (Нв.4): нажатие доводит переходы до конца. В
                // затемнении этим всё и кончается: реплику игрок ещё не видел.
                if self.stage.staging_busy() {
                    let dark = self.stage.staging_fading();
                    self.stage.finish_staging();
                    if dark {
                        return true;
                    }
                }
                // Реплика ещё печатается: первое нажатие допечатывает её (до `{w}`), а
                // не листает; на `{w}` — печатает дальше (ТК.6).
                if self.stage.typing() {
                    self.stage.finish_typing();
                    return true;
                }
                if self.stage.go_on() {
                    return true;
                }
                if choices > 0 {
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
                self.since = Some(crate::clock::now());
                return true;
            }
            Action::Back => {
                if !h.step_back() {
                    return false;
                }
                (self.skip, self.auto) = (false, false);
                self.backed = true;
                return true;
            }
            // Историю открывает сам экран (у него свой экран History), журнал — игра.
            Action::History | Action::Journal => return false,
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
                    "story.say.text" | "story.say.shown" => *slot = Slot::Text("…".to_owned()),
                    "story.say.typing" => *slot = Slot::Flag(false),
                    "story.say.name" | "story.say.who" => *slot = Slot::Text(String::new()),
                    "story.role" => *slot = Slot::Text("say".to_owned()),
                    _ => {}
                }
            }
        }
        slots.push(("story.skip".to_owned(), Slot::Flag(self.skip)));
        slots.push(("story.live".to_owned(), Slot::Flag(self.live)));
        slots.push(("story.auto".to_owned(), Slot::Flag(self.auto)));
        slots.push(("story.back".to_owned(), Slot::Flag(self.can_back)));
        let text = |s: &str| Slot::Text(s.to_owned());
        slots.push(("story.problem".to_owned(), text(&self.problem)));
        slots.push(("story.heard".to_owned(), Slot::Count(self.heard.len())));
        for (i, h) in self.heard.iter().enumerate() {
            slots.push((format!("story.heard.{i}.name"), text(&h.name)));
            slots.push((format!("story.heard.{i}.color"), text(&h.color)));
            slots.push((format!("story.heard.{i}.text"), text(&h.text)));
        }
        slots.push(("story.journal".to_owned(), Slot::Flag(self.journal)));
        slots.push(("story.quests".to_owned(), Slot::Count(self.quests.len())));
        for (i, q) in self.quests.iter().enumerate() {
            let status = match q.status {
                Status::Done => "done",
                Status::Failed => "failed",
                Status::Active | Status::None => "active",
            };
            slots.push((format!("story.quests.{i}.title"), text(&q.title)));
            slots.push((format!("story.quests.{i}.text"), text(&q.text)));
            slots.push((format!("story.quests.{i}.status"), text(status)));
            slots.push((
                format!("story.quests.{i}.goals"),
                Slot::Count(q.goals.len()),
            ));
            for (k, (goal, done, need)) in q.goals.iter().enumerate() {
                let at = format!("story.quests.{i}.goals.{k}");
                slots.push((format!("{at}.text"), text(goal)));
                slots.push((format!("{at}.done"), Slot::Number(f64::from(*done))));
                slots.push((format!("{at}.need"), Slot::Number(f64::from(*need))));
            }
        }
        slots
    }

    /// Идёт ли разговор, который видно на экране.
    pub(crate) fn talking(&self) -> bool {
        self.stage.talking() || self.pause
    }

    /// Есть ли что показать экрану: разговор, подслушанное или открытый журнал.
    pub(crate) fn visible(&self) -> bool {
        self.talking() || !self.heard.is_empty() || self.journal
    }

    /// Открыть или закрыть журнал заданий; записи придут со следующим `sync`.
    pub(crate) fn set_journal(&mut self, open: bool) {
        self.journal = open;
    }

    /// Новая игра или загрузка: история разговоров забывается.
    pub(crate) fn clear(&mut self) {
        // Номер голоса только растёт: игра по его смене замолкает (Зв.5).
        let (voice, speed) = (self.voice.0 + 1, self.type_speed);
        *self = Self::default();
        self.voice.0 = voice;
        self.set_type_speed(speed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пузырь встаёт над предметом с именем персонажа, а у хозяина диалога — над
    /// предметом, с которого диалог начался; герою встать негде.
    #[test]
    fn speaker_point_is_found_among_scene_talkers() {
        let talker = |name: &str, dialog: &str, x: f32| reyvec_scene::TalkerView {
            name: name.into(),
            dialog: dialog.into(),
            at: [x, 1.0],
        };
        let talkers = [
            talker("Петька", "uchenik.privet", 1.0),
            talker("kuznec", "kuznec.privet", 2.0),
        ];
        let speaker = |who: &str, dialog: &str, owner: bool| Speaker {
            who: who.into(),
            dialog: dialog.into(),
            owner,
        };
        let at = |s: Speaker| s.point(&talkers).map(|p| p[0]);
        assert_eq!(at(speaker("uchenik", "uchenik.privet", true)), Some(1.0));
        assert_eq!(at(speaker("hero", "uchenik.privet", false)), None);
        // По имени — даже в чужом диалоге.
        assert_eq!(at(speaker("kuznec", "uchenik.privet", false)), Some(2.0));
        assert_eq!(at(speaker("uchenik", "kuznec.ruda", true)), None);
    }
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

    /// Зв.5: реплика с голосом даёт новый номер и файл, реплика без голоса и конец
    /// разговора — новый номер без файла (звук замолкает); без голосов номер стоит.
    #[test]
    fn a_voiced_line_asks_for_its_file_once() {
        let h = host();
        let mut s = StoryScreen::default();
        s.sync(&h);
        assert_eq!(s.voice(), (0, ""), "реплика без голоса ничего не просит");
        if let Some(Screen::Line(shown)) = &mut lock_story(&h).screen {
            shown.settings.voice = Some("assets/sounds/voice/kuznec/privet.ogg".into());
        }
        s.sync(&h);
        assert_eq!(s.voice(), (1, "assets/sounds/voice/kuznec/privet.ogg"));
        s.sync(&h);
        assert_eq!(s.voice().0, 1, "та же реплика второй раз не играется");
        // Следующая реплика без голоса: прошлый голос должен замолчать.
        assert!(s.act(&h, Action::Next));
        step(&h);
        s.sync(&h);
        assert_eq!(s.voice(), (2, ""));
        s.clear();
        assert_eq!(
            s.voice(),
            (3, ""),
            "после сброса номер не возвращается назад"
        );
    }

    /// ТК.6: на `{w}` «дальше» печатает дальше, а не листает; «Авто» после паузы на
    /// чтение продолжает сам.
    #[test]
    fn next_goes_on_after_a_wait() {
        let h = host();
        let mut s = StoryScreen::default();
        s.set_type_speed(10.0);
        let t0 = Instant::now();
        s.sync_at(&h, t0);
        let mut shown = match lock_story(&h).screen.clone() {
            Some(Screen::Line(shown)) => shown,
            other => panic!("{other:?}"),
        };
        shown.text = "Стой.{w} Кто идёт?".into();
        s.stage.show(&shown);
        s.stage.finish_typing();
        assert!(s.stage.paused());
        assert!(s.act(&h, Action::Next));
        assert!(lock_story(&h).answer.is_none(), "не листаем");
        assert!(s.stage.typing());
        s.stage.show(&shown);
        s.stage.finish_typing();
        s.auto = true;
        s.since = Some(t0);
        s.sync_at(&h, t0 + AUTO_BASE + Duration::from_millis(10));
        assert!(s.stage.typing(), "«Авто» продолжил печать");
        assert!(lock_story(&h).answer.is_none());
    }

    /// МС.6: реплика печатается по буквам; «дальше» сначала допечатывает её и только
    /// вторым нажатием листает; «Авто» не листает, пока идёт печать.
    #[test]
    fn a_line_types_by_letters_and_next_finishes_it_first() {
        let h = host();
        let mut s = StoryScreen::default();
        s.set_type_speed(10.0);
        let t0 = Instant::now();
        s.sync_at(&h, t0);
        // ТК.6: весь текст уже в строке, ненапечатанное — за `{typed}`.
        let whole = text(&s, "story.say.text");
        assert_eq!(text(&s, "story.say.shown"), format!("{{typed}}{whole}"));
        assert!(flag(&s, "story.say.typing"));
        s.sync_at(&h, t0 + Duration::from_millis(100));
        s.sync_at(&h, t0 + Duration::from_millis(200));
        let shown = text(&s, "story.say.shown");
        assert_eq!(shown.split("{typed}").next().unwrap().chars().count(), 2);
        // «Авто» ждёт конца печати, сколько бы времени ни прошло с показа.
        s.auto = true;
        s.since = Some(t0 - Duration::from_secs(60));
        s.sync_at(&h, t0 + Duration::from_millis(300));
        assert!(lock_story(&h).answer.is_none());
        s.auto = false;
        // Голос ещё звучит: «Авто» ждёт и его, хотя текст уже напечатан целиком.
        s.stage.finish_typing();
        s.auto = true;
        s.set_voice_playing(true);
        s.since = Some(t0 - Duration::from_secs(60));
        s.sync_at(&h, t0 + Duration::from_millis(400));
        assert!(lock_story(&h).answer.is_none(), "голос не дослушан");
        s.auto = false;
        s.set_voice_playing(false);
        s.set_type_speed(10.0);
        s.stage.show(&match lock_story(&h).screen.clone() {
            Some(Screen::Line(shown)) => shown,
            other => panic!("{other:?}"),
        });
        // Первое «дальше» допечатывает, второе — листает.
        let whole = text(&s, "story.say.text");
        assert!(s.act(&h, Action::Next));
        assert!(lock_story(&h).answer.is_none(), "ещё не листаем");
        assert_eq!(text(&s, "story.say.shown"), whole);
        assert!(!flag(&s, "story.say.typing"));
        assert!(s.act(&h, Action::Next));
        assert_eq!(lock_story(&h).answer, Some(Answer::Next));
        // Сброс разговора скорость не теряет.
        s.clear();
        assert_eq!(s.type_speed, 10.0);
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
        assert!(s.visible());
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

    /// Нв.3: «Назад» возвращает прошлую реплику, история теряет то, что было после неё.
    #[test]
    fn back_returns_the_last_line_and_trims_the_history() {
        let h = host();
        let mut s = StoryScreen::default();
        s.sync(&h);
        assert!(!flag(&s, "story.back"), "на первой реплике некуда");
        assert!(!s.act(&h, Action::Back));
        assert!(s.act(&h, Action::Next));
        step(&h);
        s.sync(&h);
        assert!(s.act(&h, Action::Choose(0)));
        step(&h);
        s.sync(&h);
        assert!(text(&s, "story.say.text").starts_with("Меч?"));
        assert!(flag(&s, "story.back"));
        assert_eq!(slot(&s, "story.history"), Some(Slot::Count(4)));
        assert!(s.act(&h, Action::Back));
        s.sync(&h);
        assert_eq!(text(&s, "story.say.text"), "Что тебе нужно?");
        assert_eq!(slot(&s, "story.choices"), Some(Slot::Count(2)));
        assert_eq!(slot(&s, "story.history"), Some(Slot::Count(2)));
        // Выбор снова за игроком.
        assert!(s.act(&h, Action::Choose(1)));
        step(&h);
        s.sync(&h);
        assert!(!text(&s, "story.say.text").starts_with("Меч?"));
    }

    /// Нв.3: в игре «Пропуск» листает только прочитанное.
    #[test]
    fn skip_in_the_game_stops_at_an_unread_line() {
        let h = host();
        let mut s = StoryScreen::typing();
        s.sync(&h);
        assert!(s.act(&h, Action::Skip));
        for _ in 0..4 {
            s.sync(&h);
            step(&h);
        }
        s.sync(&h);
        assert!(!flag(&s, "story.skip"), "новая реплика — пропуск погас");
        assert_eq!(
            text(&s, "story.say.text"),
            "Чего надо, чужак? Я кузнец, если что."
        );
    }

    /// Нв.3г: «Пропускать и непрочитанное» листает новые реплики, пауза «Авто» — своя.
    #[test]
    fn prefs_let_skip_read_new_lines_and_change_the_auto_pause() {
        let h = host();
        let mut s = StoryScreen::typing();
        s.set_prefs(true, 3.0);
        s.sync(&h);
        assert!(s.act(&h, Action::Skip));
        for _ in 0..4 {
            s.sync(&h);
            step(&h);
        }
        s.sync(&h);
        assert_eq!(
            text(&s, "story.say.text"),
            "Что тебе нужно?",
            "дошёл до выбора"
        );
        assert!(s.act(&h, Action::Choose(0)));
        step(&h);
        let t0 = Instant::now();
        s.sync_at(&h, t0);
        assert!(s.act(&h, Action::Auto));
        s.since = Some(t0);
        s.stage.finish_all();
        s.sync_at(&h, t0 + AUTO_BASE + AUTO_PER_LETTER * 40);
        assert!(flag(&s, "story.say.waiting"), "пауза «Авто» теперь 3 с");
        s.sync_at(&h, t0 + Duration::from_secs(6));
        assert!(!flag(&s, "story.say.waiting"), "прошло — дальше само");
    }

    #[test]
    fn journal_and_overheard_lines_reach_the_keys() {
        let h = host();
        {
            let mut g = lock_story(&h);
            let reyvec_scene::StoryHost { story, state, .. } = &mut *g;
            story.quest_start(state, "mech").unwrap();
            g.talk = None;
            g.screen = None;
            g.heard.push(Heard {
                who: "uchenik".into(),
                name: "Ученик".into(),
                color: "#81B29A".into(),
                text: "Мастер, уголь кончился.".into(),
                until: 10.0,
            });
        }
        let mut s = StoryScreen::default();
        s.sync(&h);
        assert!(
            s.visible() && !s.talking(),
            "подслушанное видно и без разговора"
        );
        assert_eq!(slot(&s, "story.heard"), Some(Slot::Count(1)));
        assert_eq!(text(&s, "story.heard.0.color"), "#81B29A");
        assert_eq!(
            slot(&s, "story.quests"),
            Some(Slot::Count(0)),
            "журнал закрыт"
        );
        s.set_journal(true);
        s.sync(&h);
        assert!(flag(&s, "story.journal"));
        assert_eq!(slot(&s, "story.quests"), Some(Slot::Count(1)));
        assert_eq!(text(&s, "story.quests.0.status"), "active");
        assert!(!text(&s, "story.quests.0.title").is_empty());
        // Каждый ключ есть в KEYS, и вид значения тот же.
        for (path, value) in s.slots() {
            use reyvec_story::bridge::{Kind, key_of};
            let key = key_of(&path).unwrap_or_else(|| panic!("{path} нет в KEYS"));
            let kind = match value {
                Slot::Text(_) => Kind::Text,
                Slot::Number(_) => Kind::Number,
                Slot::Flag(_) => Kind::Flag,
                Slot::Count(_) => Kind::Count,
            };
            assert_eq!(key.kind, kind, "{path}");
        }
        lock_story(&h).heard.clear();
        s.set_journal(false);
        s.sync(&h);
        assert!(!s.visible());
    }
}
