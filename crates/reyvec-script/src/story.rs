//! Сюжет для скриптов (Сю.5): таблицы `story` и `quest` в Luau.
//!
//! ```lua
//! function update(me, hero, dt)
//!     if me.touching and not story.busy() then
//!         story.talk("kuznec.privet")
//!     end
//! end
//! ```
//!
//! Сюжет и его состояние лежат в [`StoryHost`]: скрипты меняют его своими вызовами, игра
//! (окно диалога, Сю.7) ведёт начатый разговор и сохраняет состояние. Неизвестное имя
//! (диалог, задание, переменная) — понятная ошибка Luau со строкой скрипта, а не падение.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mlua::{Lua, Table, Value as Lv};
use reyvec_story::life::LifeEvent;
use reyvec_story::{Shown, State, Step, Story, Talk, Value};

/// Функции `story.*`, `quest.*`, `npc.*` описаны в каталоге ([`crate::catalog`]); здесь —
/// прежние имена. Тест `story_functions_match_engine` сверяет их с тем, что движок кладёт
/// в Luau.
pub use crate::catalog::Func;
/// `story.*`.
pub const STORY_FUNCS: &[Func] = crate::catalog::STORY;
/// `quest.*`.
pub const QUEST_FUNCS: &[Func] = crate::catalog::QUEST;
/// `npc.*` (Сю.9).
pub const NPC_FUNCS: &[Func] = crate::catalog::NPC;

/// Подслушанная реплика (Сю.12): персонажи говорят между собой рядом с героем.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub who: String,
    pub name: String,
    pub color: String,
    pub text: String,
    /// До какого времени игры показывать.
    pub until: f64,
}

/// Живой разговор (Рч.2): реплики даёт не граф диалога, а другой поставщик — диалоговая
/// система `dlg-*`. Окно разговора то же: реплика и варианты в [`StoryHost::screen`],
/// ответ игрока — в [`StoryHost::answer`] или набранной строкой ([`StoryHost::say`]).
///
/// Поставщику дают состояние сюжета: из него он берёт переменные и часы игры и в него
/// кладёт переменные, которые предложил ход (Рч.2в) — мир меняет игра, а не модуль.
pub trait LiveTalk: Send {
    /// Ответ игрока на реплику на экране. `None` — разговор кончился.
    fn answer(&mut self, answer: Answer, state: &mut State) -> Option<Shown>;
    /// Игрок написал свою реплику. `None` — разговор кончился.
    fn say(&mut self, text: &str, state: &mut State) -> Option<Shown>;
}

/// Сюжет игры, его состояние и идущий разговор.
#[derive(Default)]
pub struct StoryHost {
    pub story: Story,
    pub state: State,
    /// Начатый разговор (его ведёт [`StoryHost::advance`] в шаге логики).
    pub talk: Option<Talk>,
    /// Что сейчас на экране: реплика или пауза до нажатия (рисует окно диалога).
    pub screen: Option<Screen>,
    /// Ответ игрока на то, что на экране; забирает следующий шаг логики.
    pub answer: Option<Answer>,
    /// Пауза карточки «Подождать» с секундами: сколько ещё ждать.
    wait: f32,
    /// Живой разговор (Рч.2), если идёт он, а не граф диалога.
    live: Option<Box<dyn LiveTalk>>,
    /// Набранная игроком строка для живого разговора; забирает следующий шаг логики.
    typed: Option<String>,
    /// События сюжета для игры (`Event` не `quest.*`), последние [`KEEP`]: «имя(аргументы)».
    pub events: Vec<String>,
    /// Ошибки разговоров и функций сюжета (последние [`KEEP`]) — для консоли и окна диалога.
    pub problems: Vec<String>,
    /// Как далеко персонажи от героя, метры (пишут скрипты через `npc.near`).
    pub distances: HashMap<String, f64>,
    /// Что герой сейчас слышит от персонажей, говорящих между собой (Сю.12).
    pub heard: Vec<Heard>,
    /// Виды блоков персонажей из `data/bloki` (Бл.1): вид → поля. `None` — данных нет,
    /// блоки отдаются как записаны.
    pub block_kinds: Option<std::collections::BTreeMap<String, Vec<reyvec_data::Column>>>,
    /// Откат назад (Нв.3): сюжет и разговор в миг показа каждой реплики этого
    /// разговора, последняя — та, что на экране. Событие для игры или карточка «Скрипт»
    /// тронули мир — откатиться за них нельзя, список начинается заново.
    back: Vec<Back>,
    /// Игровая вставка (Нв.8): сцена, в которой игрок сейчас играет, пока разговор ждёт
    /// `story.resume()`.
    pub play: Option<String>,
    /// Память игры (Жн.1): условия сюжета видят её (`has`, `can`, `flag`, Жн.4).
    pub progress: Option<crate::SharedProgress>,
}

/// Сколько реплик назад можно откатиться.
pub const BACK_MAX: usize = 100;

/// Миг показа реплики для отката.
struct Back {
    state: State,
    talk: Talk,
    shown: Shown,
}

/// Сколько последних событий и ошибок сюжета хранить.
pub const KEEP: usize = 20;

/// Что окно диалога показывает игроку.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // одна штука на игру, копируется раз за реплику
pub enum Screen {
    /// Реплика; если у неё есть варианты — ждём выбор.
    Line(Shown),
    /// Карточка «Подождать» без секунд: до нажатия.
    Pause,
}

/// Ответ игрока окну диалога.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Дальше (реплика без вариантов или пауза).
    Next,
    /// Вариант ответа (с 0).
    Choose(usize),
}

fn keep(list: &mut Vec<String>, text: String) {
    list.push(text);
    if list.len() > KEEP {
        list.remove(0);
    }
}

impl StoryHost {
    pub fn new(story: Story) -> Self {
        let state = story.new_state();
        Self {
            story,
            state,
            ..Self::default()
        }
    }

    /// Идёт ли разговор.
    pub fn busy(&self) -> bool {
        self.live.is_some() || self.talk.as_ref().is_some_and(|t| !t.ended())
    }

    /// Разговор ждёт игрока: реплика или пауза на экране, ответа ещё нет. Только на это
    /// время игра вправе остановить мир (`talk_pauses_world`): ответ забирает и следующую
    /// реплику ставит шаг логики, а на паузе шагов нет.
    pub fn waits(&self) -> bool {
        self.busy() && self.screen.is_some() && self.answer.is_none() && self.typed.is_none()
    }

    /// Начать живой разговор (Рч.2) с первой репликой персонажа. `false` — уже идёт другой.
    pub fn talk_live(&mut self, live: Box<dyn LiveTalk>, first: Shown) -> bool {
        if self.busy() {
            return false;
        }
        self.live = Some(live);
        self.screen = Some(Screen::Line(first));
        self.answer = None;
        self.typed = None;
        true
    }

    /// Идёт живой разговор: окно может предложить строку ввода.
    pub fn live(&self) -> bool {
        self.live.is_some()
    }

    /// Игрок набрал реплику (строка ввода окна разговора). Без живого разговора — ничего.
    pub fn say(&mut self, text: &str) {
        if self.live.is_some() && !text.trim().is_empty() {
            self.typed = Some(text.trim().to_string());
        }
    }

    /// Начать разговор. `Ok(false)` — уже идёт другой.
    /// Память игры — в состояние сюжета, для условий (Жн.4).
    pub fn sync_game(&mut self) {
        if let Some(p) = &self.progress {
            let p = crate::lock_progress(p);
            if self.state.game != p.game {
                self.state.game.clone_from(&p.game);
            }
        }
    }

    pub fn talk(&mut self, dialog: &str) -> Result<bool, String> {
        if self.busy() {
            return Ok(false);
        }
        self.sync_game();
        let t = self.story.talk(dialog)?;
        self.state.talked.insert(dialog.to_string());
        self.talk = Some(t);
        self.screen = None;
        self.answer = None;
        self.wait = 0.0;
        self.back.clear();
        Ok(true)
    }

    /// Новый мир того же проекта (Нв.3): начатый разговор, то, что на экране, и откат
    /// назад — из прошлого сюжета.
    pub fn continue_talk(&mut self, old: &StoryHost) {
        self.talk.clone_from(&old.talk);
        self.screen.clone_from(&old.screen);
        self.play.clone_from(&old.play);
        self.back = old
            .back
            .iter()
            .map(|b| Back {
                state: b.state.clone(),
                talk: b.talk.clone(),
                shown: b.shown.clone(),
            })
            .collect();
    }

    /// Можно ли откатиться на реплику назад.
    pub fn can_step_back(&self) -> bool {
        self.back.len() > 1 && self.live.is_none() && self.waits()
    }

    /// Откат на реплику назад (Нв.3): сюжет и разговор — как в миг показа прошлой
    /// реплики, она снова на экране. Что игрок уже прочитал, выбирал и до каких
    /// концовок дошёл, остаётся: это память игрока, а не мира. `false` — некуда.
    pub fn step_back(&mut self) -> bool {
        if !self.can_step_back() {
            return false;
        }
        self.back.pop();
        let Some(b) = self.back.last() else {
            return false;
        };
        let mut state = b.state.clone();
        state.read.clone_from(&self.state.read);
        state.chosen.clone_from(&self.state.chosen);
        state.endings.clone_from(&self.state.endings);
        state.lang.clone_from(&self.state.lang);
        state.time = self.state.time;
        self.state = state;
        self.talk = Some(b.talk.clone());
        self.screen = Some(Screen::Line(b.shown.clone()));
        self.answer = None;
        self.wait = 0.0;
        true
    }

    /// Сохранение сюжета (RON). Разговор с репликой на экране сохраняется местом
    /// ([`reyvec_story::Resume`], Нв.3б); пауза, живой разговор и шаги между репликами — нет.
    pub fn save(&self) -> Result<String, String> {
        let talk = match (&self.talk, &self.screen) {
            (Some(t), Some(Screen::Line(_))) if self.live.is_none() => t.resume(),
            _ => None,
        };
        if talk.is_none() {
            return self.story.save(&self.state);
        }
        let mut state = self.state.clone();
        state.talk = talk;
        self.story.save(&state)
    }

    /// Загрузить сохранение: идущий разговор обрывается, состояние — из текста. Если
    /// сохранились на реплике (Нв.3б), разговор начинается снова с неё.
    pub fn load(&mut self, text: &str) -> Result<(), String> {
        self.state = self.story.restore(text)?;
        self.stop();
        if let Some(r) = self.state.talk.take() {
            match self.story.resume(&r) {
                Ok(t) => self.talk = Some(t),
                Err(e) => keep(&mut self.problems, format!("сохранение: {e}")),
            }
        }
        Ok(())
    }

    /// Новая игра (Нв.5): сюжет с начала — переменные, задания, память персонажей.
    /// Что игрок прочитал и выбирал и язык остаются: это память игрока. С `chapter` сразу
    /// начинается этот диалог («Выбор главы»).
    pub fn restart(&mut self, chapter: Option<&str>) -> Result<(), String> {
        self.stop();
        let mut state = self.story.new_state();
        state.read = std::mem::take(&mut self.state.read);
        state.chosen = std::mem::take(&mut self.state.chosen);
        state.lang = std::mem::take(&mut self.state.lang);
        self.state = state;
        match chapter {
            Some(d) => self.talk(d).map(|_| ()),
            None => Ok(()),
        }
    }

    /// Оборвать разговор (загрузка, смена сцены).
    pub fn stop(&mut self) {
        self.play = None;
        self.live = None;
        self.typed = None;
        self.talk = None;
        self.screen = None;
        self.answer = None;
        self.wait = 0.0;
        self.back.clear();
    }

    /// Ведёт разговор на шаг логики `dt` секунд: берёт ответ игрока, идёт по карточкам до
    /// реплики, паузы или конца. Возвращает функцию скрипта, которую позвала карточка
    /// «Скрипт»: её надо позвать без замка на сюжете и снова вызвать `advance(0)`.
    pub fn advance(&mut self, dt: f32) -> Option<(String, Vec<Value>)> {
        if self.busy() {
            self.sync_game();
        }
        let Self {
            story,
            state,
            talk,
            screen,
            answer,
            wait,
            events,
            problems,
            distances,
            heard,
            back,
            play,
            progress,
            ..
        } = self;
        // Время игры идёт и без разговора: слабые факты памяти забываются.
        story.memory_tick(state, f64::from(dt));
        // Жизнь персонажей: распорядок и разговоры между собой (Сю.12).
        let far = |id: &str| distances.get(id).copied().unwrap_or(f64::INFINITY);
        for e in story.life_tick(state, f64::from(dt), &far) {
            if let LifeEvent::Said {
                who,
                name,
                color,
                text,
            } = e
            {
                heard.retain(|h| h.who != who);
                heard.push(Heard {
                    who,
                    name,
                    color,
                    text,
                    until: state.time + reyvec_story::life::LINE_SECONDS,
                });
            }
        }
        heard.retain(|h| h.until > state.time);
        if let Some(l) = self.live.as_mut() {
            // Живой разговор: ответ игрока — поставщику, его реплика — на экран.
            let next = if let Some(text) = self.typed.take() {
                self.answer = None;
                Some(l.say(&text, state))
            } else {
                self.answer.take().map(|a| l.answer(a, state))
            };
            match next {
                Some(Some(shown)) => self.screen = Some(Screen::Line(shown)),
                Some(None) => {
                    self.live = None;
                    self.screen = None;
                }
                None => {}
            }
            return None;
        }
        let Some(t) = talk.as_mut() else {
            *screen = None;
            return None;
        };
        // Вставка (Нв.8): играет игрок, разговор ждёт `story.resume()`.
        if play.is_some() {
            return None;
        }
        if screen.is_some() {
            let a = answer.take()?;
            if t.waiting() {
                // Реплика с вариантами: «дальше» не годится, нужен выбор.
                let Answer::Choose(i) = a else {
                    return None;
                };
                if !t.choose(i, state) {
                    return None;
                }
            }
            *screen = None;
        }
        *answer = None;
        if *wait > 0.0 {
            *wait -= dt;
            if *wait > 0.0 {
                return None;
            }
            *wait = 0.0;
        }
        // Предел на случай сюжета из одних событий по кругу (сам проигрыватель
        // ловит только круги из тихих карточек).
        for _ in 0..64 {
            match story.step(t, state) {
                Step::Line(s) => {
                    back.push(Back {
                        state: state.clone(),
                        talk: t.clone(),
                        shown: s.clone(),
                    });
                    if back.len() > BACK_MAX {
                        back.remove(0);
                    }
                    *screen = Some(Screen::Line(s));
                    return None;
                }
                Step::Event { name, args } => {
                    back.clear();
                    // Вещи (Жн.6): `item.give("ключ")` — выдать игроку, `item.take("ключ")` —
                    // забрать (отдал персонажу). Память игры меняется сразу.
                    if let Some(p) = progress.as_ref() {
                        // Замок памяти — только на это время (иначе второй замок ниже
                        // ждал бы первого вечно).
                        let mut memory = crate::lock_progress(p);
                        if let Some(r) = item_event(&mut memory, &name, &args) {
                            if let Err(e) = r {
                                keep(problems, format!("диалог «{}»: {e}", t.dialog));
                            }
                            state.game.clone_from(&memory.game);
                        }
                    }
                    let args: Vec<String> = args.iter().map(Value::show).collect();
                    let text = format!("{name}({})", args.join(", "));
                    tracing::info!("событие сюжета: {text}");
                    keep(events, text);
                }
                Step::Run { func, args } => {
                    back.clear();
                    return Some((func, args));
                }
                Step::Wait { seconds: Some(s) } => {
                    *wait = s;
                    if s > 0.0 {
                        return None;
                    }
                }
                Step::Wait { seconds: None } => {
                    *screen = Some(Screen::Pause);
                    return None;
                }
                Step::Play { scene } => {
                    // Мир сменится: откатиться за вставку нельзя.
                    back.clear();
                    tracing::info!("сюжет: игровая вставка «{scene}»");
                    *play = Some(scene);
                    return None;
                }
                Step::End => {
                    if let Some(e) = &t.error {
                        keep(problems, format!("диалог «{}»: {e}", t.dialog));
                    }
                    *talk = None;
                    *screen = None;
                    back.clear();
                    return None;
                }
            }
        }
        keep(
            problems,
            format!("диалог «{}»: события идут по кругу без реплик", t.dialog),
        );
        *talk = None;
        *screen = None;
        None
    }

    /// Игра вернула сюжет из вставки (Нв.8, `story.resume()`): разговор идёт дальше со
    /// следующего шага логики. `false` — вставки не было.
    pub fn resume(&mut self) -> bool {
        self.play.take().is_some()
    }

    /// Ошибка функции сюжета (карточка «Скрипт»).
    pub fn problem(&mut self, text: String) {
        tracing::warn!("сюжет: {text}");
        keep(&mut self.problems, text);
    }
}

/// Идёт ли разговор (для игры: герой стоит, клавиши — окну диалога).
pub fn talking(s: &SharedStory) -> bool {
    lock(s).busy()
}

/// Разговор ждёт игрока ([`StoryHost::waits`]): мир можно остановить.
pub fn talk_waits(s: &SharedStory) -> bool {
    lock(s).waits()
}

/// Общий сюжет: скрипты и игра держат одну и ту же копию.
pub type SharedStory = Arc<Mutex<StoryHost>>;

pub fn lock(s: &SharedStory) -> MutexGuard<'_, StoryHost> {
    // Скрипт, упавший посреди вызова, не должен навсегда закрыть сюжет.
    s.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn to_lua(lua: &Lua, v: &Value) -> mlua::Result<Lv> {
    Ok(match v {
        Value::Bool(b) => Lv::Boolean(*b),
        Value::Int(i) => Lv::Integer(*i),
        Value::Float(f) => Lv::Number(*f),
        Value::Text(t) => Lv::String(lua.create_string(t)?),
    })
}

/// Значение из Luau того же вида, что переменная в `story/vars.rvars`.
fn from_lua(name: &str, was: &Value, v: &Lv) -> Result<Value, String> {
    let bad = |want: &str| format!("story.set: «{name}» — {want}, а пришло {}", v.type_name());
    Ok(match (was, v) {
        (Value::Bool(_), Lv::Boolean(b)) => Value::Bool(*b),
        (Value::Bool(_), _) => return Err(bad("да/нет")),
        (Value::Int(_), Lv::Integer(i)) => Value::Int(*i),
        (Value::Int(_), Lv::Number(n)) if n.fract() == 0.0 => Value::Int(*n as i64),
        (Value::Int(_), _) => return Err(bad("целое число")),
        (Value::Float(_), Lv::Integer(i)) => Value::Float(*i as f64),
        (Value::Float(_), Lv::Number(n)) => Value::Float(*n),
        (Value::Float(_), _) => return Err(bad("число")),
        (Value::Text(_), Lv::String(s)) => Value::Text(s.to_string_lossy()),
        (Value::Text(_), _) => return Err(bad("текст")),
    })
}

/// Ошибка со строкой скрипта, откуда позвали: «kuznec.luau:4: нет диалога …».
pub(crate) fn err(lua: &Lua, e: String) -> mlua::Error {
    let at = (1..6).find_map(|level| {
        lua.inspect_stack(level, |d| {
            let line = d.current_line()?;
            let src = d.source().short_src?.into_owned();
            Some(format!("{src}:{line}: "))
        })
        .flatten()
    });
    mlua::Error::runtime(format!("{}{e}", at.unwrap_or_default()))
}

/// Кладёт таблицы `story` и `quest` в глобальные имена Luau.
pub(crate) fn install(lua: &Lua, host: &SharedStory) -> mlua::Result<()> {
    let story = lua.create_table()?;
    let quest = lua.create_table()?;
    let h = Arc::clone(host);
    story.set(
        "talk",
        lua.create_function(move |lua, (dialog, _who): (String, Lv)| {
            lock(&h).talk(&dialog).map_err(|e| err(lua, e))
        })?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "resume",
        lua.create_function(move |_, ()| Ok(lock(&h).resume()))?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "playing",
        lua.create_function(move |_, ()| Ok(lock(&h).play.is_some()))?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "busy",
        lua.create_function(move |_, ()| Ok(lock(&h).busy()))?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "get",
        lua.create_function(move |lua, name: String| {
            let h = lock(&h);
            let v = h.state.vars.get(&name).ok_or_else(|| {
                err(
                    lua,
                    format!("story.get: нет переменной «{name}» в story/vars.rvars"),
                )
            })?;
            to_lua(lua, v)
        })?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "set",
        lua.create_function(move |lua, (name, v): (String, Lv)| {
            let mut h = lock(&h);
            let was = h.state.vars.get(&name).ok_or_else(|| {
                err(
                    lua,
                    format!("story.set: нет переменной «{name}» в story/vars.rvars"),
                )
            })?;
            let new = from_lua(&name, was, &v).map_err(|e| err(lua, e))?;
            h.state.vars.insert(name, new);
            // Переменная могла закончить стадию или провалить задание.
            let StoryHost { story, state, .. } = &mut *h;
            story.quest_tick(state).map_err(|e| err(lua, e))
        })?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "seen",
        lua.create_function(move |lua, dialog: String| {
            let h = lock(&h);
            if !h.story.dialogs.contains_key(&dialog) {
                return Err(err(lua, format!("story.seen: нет диалога «{dialog}»")));
            }
            Ok(h.state.talked.contains(&dialog))
        })?,
    )?;

    // quest.*: одно и то же «нет задания» для всех.
    fn known(lua: &Lua, h: &StoryHost, f: &str, id: &str) -> mlua::Result<()> {
        if h.story.quests.contains_key(id) {
            Ok(())
        } else {
            Err(err(lua, format!("quest.{f}: нет задания «{id}»")))
        }
    }
    let h = Arc::clone(host);
    quest.set(
        "start",
        lua.create_function(move |lua, id: String| {
            let mut g = lock(&h);
            known(lua, &g, "start", &id)?;
            let StoryHost { story, state, .. } = &mut *g;
            story.quest_start(state, &id).map_err(|e| err(lua, e))
        })?,
    )?;
    let h = Arc::clone(host);
    quest.set(
        "add",
        lua.create_function(move |lua, (id, goal, n): (String, String, Option<u32>)| {
            let mut g = lock(&h);
            known(lua, &g, "add", &id)?;
            let StoryHost { story, state, .. } = &mut *g;
            story
                .quest_add(state, &id, &goal, n.unwrap_or(1))
                .and_then(|()| story.quest_tick(state))
                .map_err(|e| err(lua, e))
        })?,
    )?;
    let h = Arc::clone(host);
    quest.set(
        "stage",
        lua.create_function(move |lua, (id, stage): (String, Option<String>)| {
            let mut g = lock(&h);
            known(lua, &g, "stage", &id)?;
            let StoryHost { story, state, .. } = &mut *g;
            if let Some(stage) = stage {
                story
                    .quest_stage(state, &id, &stage)
                    .map_err(|e| err(lua, e))?;
            }
            Ok(story.quest_state(state, &id).stage)
        })?,
    )?;
    let h = Arc::clone(host);
    quest.set(
        "state",
        lua.create_function(move |lua, id: String| {
            let g = lock(&h);
            known(lua, &g, "state", &id)?;
            Ok(g.story.quest_state(&g.state, &id).status.name())
        })?,
    )?;
    let h = Arc::clone(host);
    quest.set(
        "complete",
        lua.create_function(move |lua, id: String| {
            let mut g = lock(&h);
            known(lua, &g, "complete", &id)?;
            let StoryHost { story, state, .. } = &mut *g;
            story.quest_complete(state, &id).map_err(|e| err(lua, e))
        })?,
    )?;
    let h = Arc::clone(host);
    quest.set(
        "fail",
        lua.create_function(move |lua, id: String| {
            let mut g = lock(&h);
            known(lua, &g, "fail", &id)?;
            let StoryHost { story, state, .. } = &mut *g;
            story.quest_fail(state, &id).map_err(|e| err(lua, e))
        })?,
    )?;
    // npc.*: память и отношения (Сю.9).
    let npc = lua.create_table()?;
    let h = Arc::clone(host);
    npc.set(
        "remember",
        lua.create_function(
            move |lua, (who, key, text, imp): (String, String, Option<String>, Option<f64>)| {
                let mut g = lock(&h);
                let StoryHost { story, state, .. } = &mut *g;
                let imp = imp.unwrap_or(5.0).clamp(1.0, 10.0) as u8;
                story
                    .remember(state, &who, &key, text.as_deref().unwrap_or(""), imp)
                    .map_err(|e| err(lua, format!("npc.remember: {e}")))
            },
        )?,
    )?;
    let h = Arc::clone(host);
    npc.set(
        "knows",
        lua.create_function(move |lua, (who, key): (String, String)| {
            let g = lock(&h);
            if !g.story.characters.contains_key(&who) {
                return Err(err(lua, format!("npc.knows: нет персонажа «{who}»")));
            }
            Ok(g.state.memory.get(&who).is_some_and(|m| m.knows(&key)))
        })?,
    )?;
    let h = Arc::clone(host);
    npc.set(
        "forget",
        lua.create_function(move |lua, (who, key): (String, String)| {
            let mut g = lock(&h);
            let StoryHost { story, state, .. } = &mut *g;
            story
                .forget(state, &who, &key)
                .map_err(|e| err(lua, format!("npc.forget: {e}")))
        })?,
    )?;
    let h = Arc::clone(host);
    npc.set(
        "relation",
        lua.create_function(
            move |lua, (who, whom, add): (String, String, Option<i64>)| {
                let mut g = lock(&h);
                let StoryHost { story, state, .. } = &mut *g;
                let r = story
                    .relate(state, &who, &whom, add.unwrap_or(0), true)
                    .map_err(|e| err(lua, format!("npc.relation: {e}")))?;
                // Отношение могло закончить стадию задания.
                story.quest_tick(state).map_err(|e| err(lua, e))?;
                Ok(r)
            },
        )?,
    )?;
    // Блоки персонажа (Бл.1): только читать.
    let h = Arc::clone(host);
    npc.set(
        "block",
        lua.create_function(move |lua, (who, block): (String, String)| {
            let g = lock(&h);
            let Some(c) = g.story.characters.get(&who) else {
                return Err(err(lua, format!("npc.block: нет персонажа «{who}»")));
            };
            let columns = match &g.block_kinds {
                Some(kinds) => match kinds.get(&block) {
                    Some(cols) => Some(cols.as_slice()),
                    // Вида блока нет в data/bloki: игра такой блок не загружает.
                    None => return Ok(Lv::Nil),
                },
                None => None,
            };
            let Some(values) = c.blocks.get(&block) else {
                return Ok(Lv::Nil);
            };
            let at = format!("{who}.{block}");
            crate::data::block_table(lua, columns, values, &at).map(Lv::Table)
        })?,
    )?;
    // Жизнь персонажей (Сю.12).
    let h = Arc::clone(host);
    npc.set(
        "place",
        lua.create_function(move |lua, who: String| {
            let g = lock(&h);
            if !g.story.characters.contains_key(&who) {
                return Err(err(lua, format!("npc.place: нет персонажа «{who}»")));
            }
            Ok(g.story.now_of(&g.state, &who).map(|r| r.place.clone()))
        })?,
    )?;
    let h = Arc::clone(host);
    npc.set(
        "doing",
        lua.create_function(move |lua, who: String| {
            let g = lock(&h);
            if !g.story.characters.contains_key(&who) {
                return Err(err(lua, format!("npc.doing: нет персонажа «{who}»")));
            }
            Ok(g.story.now_of(&g.state, &who).map(|r| r.doing.clone()))
        })?,
    )?;
    let h = Arc::clone(host);
    npc.set(
        "near",
        lua.create_function(move |lua, (who, m): (String, f64)| {
            let mut g = lock(&h);
            if !g.story.characters.contains_key(&who) {
                return Err(err(lua, format!("npc.near: нет персонажа «{who}»")));
            }
            g.distances.insert(who, m.max(0.0));
            Ok(())
        })?,
    )?;
    let h = Arc::clone(host);
    story.set(
        "hour",
        lua.create_function(move |_, ()| {
            let g = lock(&h);
            Ok(reyvec_story::life::hour(g.state.time))
        })?,
    )?;
    story.set_readonly(true);
    quest.set_readonly(true);
    npc.set_readonly(true);
    let g: Table = lua.globals();
    g.raw_set("story", story)?;
    g.raw_set("quest", quest)?;
    g.raw_set("npc", npc)?;
    Ok(())
}

/// События вещей сюжета (Жн.6): `item.give(id, n)` прибавляет игроку `n` (по умолчанию 1)
/// вещей `id`, `item.take(id, n)` забирает (не меньше нуля; кончилась — из руки тоже).
/// `None` — событие не про вещи.
pub(crate) fn item_event(
    memory: &mut crate::Progress,
    name: &str,
    args: &[Value],
) -> Option<Result<(), String>> {
    let sign = match name {
        "item.give" => 1.0,
        "item.take" => -1.0,
        _ => return None,
    };
    let Some(Value::Text(id)) = args.first() else {
        return Some(Err(format!("{name}: первым нужно имя вещи")));
    };
    let n = args.get(1).and_then(Value::number).unwrap_or(1.0).max(0.0);
    let key = format!("item.{id}");
    let now = (memory.number(&key) + sign * n).max(0.0);
    memory.set(crate::Layer::Game, &key, Value::Int(now.round() as i64));
    if now < 1.0 && matches!(memory.game.get("hand"), Some(Value::Text(h)) if h == id) {
        memory.remove(crate::Layer::Game, "hand");
    }
    Some(Ok(()))
}

#[cfg(test)]
mod tests {
    use crate::{ActorIn, HeroIn, Scripts};

    use super::*;

    /// Жн.6: сюжет выдаёт и забирает вещи; забранная из руки уходит и из руки.
    #[test]
    fn story_gives_and_takes_items() {
        let mut m = crate::Progress::default();
        let text = |s: &str| Value::Text(s.into());
        assert!(item_event(&mut m, "quest.start", &[]).is_none());
        item_event(&mut m, "item.give", &[text("yabloko"), Value::Int(2)])
            .unwrap()
            .unwrap();
        assert_eq!(m.number("item.yabloko"), 2.0);
        m.set(crate::Layer::Game, "hand", text("yabloko"));
        item_event(&mut m, "item.take", &[text("yabloko")])
            .unwrap()
            .unwrap();
        assert!(m.game.contains_key("hand"));
        item_event(&mut m, "item.take", &[text("yabloko"), Value::Int(5)])
            .unwrap()
            .unwrap();
        assert_eq!(m.number("item.yabloko"), 0.0);
        assert!(!m.game.contains_key("hand"));
        assert!(item_event(&mut m, "item.give", &[]).unwrap().is_err());
    }

    fn scripts() -> (Scripts, SharedStory) {
        let mut s = Scripts::new();
        let (story, problems) = Story::from_texts(reyvec_story::EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        let host = s.set_story(story);
        (s, host)
    }

    /// Запускает `update` скрипта один раз (предмет касается героя).
    fn run(s: &mut Scripts, name: &str, source: &str) {
        let id = s.load_text(name, source);
        let actor = s.actor(id).unwrap();
        let input = ActorIn {
            touching: true,
            alive: true,
            ..ActorIn::default()
        };
        s.run(&actor, &input, &HeroIn::default(), 0.016);
    }

    /// Жн.6: карточка-событие `item.give` в разговоре меняет память игры (и не виснет на
    /// замке памяти), условия видят вещь сразу.
    #[test]
    fn item_event_card_changes_game_memory() {
        use reyvec_story::format::Node;
        let mut h = StoryHost::new(Story::from_texts(reyvec_story::EXAMPLE).0);
        let memory: crate::SharedProgress = Default::default();
        h.progress = Some(memory.clone());
        let mut d = h.story.dialogs["kuznec.privet"].clone();
        d.id = "dar".into();
        d.nodes = vec![
            Node::Event {
                id: "e".into(),
                at: (0.0, 0.0),
                name: "item.give".into(),
                args: vec![Value::Text("yabloko".into())],
                next: "z".into(),
            },
            Node::End {
                id: "z".into(),
                at: (0.0, 0.0),
                ending: String::new(),
            },
        ];
        h.story.dialogs.insert("dar".into(), d);
        assert!(h.talk("dar").unwrap());
        h.advance(0.016);
        assert_eq!(crate::lock_progress(&memory).number("item.yabloko"), 1.0);
        assert!(h.state.game.contains_key("item.yabloko"));
    }

    /// Нв.8: карточка «Игра» прячет окно (на экране ничего), разговор ждёт, пока скрипт
    /// сцены не позовёт `story.resume()`; новый мир берёт вставку с собой.
    #[test]
    fn play_card_waits_for_the_scene_script_to_resume() {
        let (mut s, host) = scripts();
        {
            let mut h = lock(&host);
            let text = "== s\nигра scenes/les-1.rscene\n-> j\n\n== j\nkuznec: Вернулся.\n-> z\n\n== z\nконец\n";
            let old = h.story.dialogs["kuznec.privet"].clone();
            let mut d = reyvec_story::text::from_text(text, &old).unwrap();
            d.id = "vstavka".into();
            h.story.dialogs.insert("vstavka".into(), d);
            assert!(h.talk("vstavka").unwrap());
            h.advance(0.016);
            assert_eq!(h.play.as_deref(), Some("scenes/les-1.rscene"));
            assert!(h.screen.is_none(), "окно новеллы спрятано");
            assert!(h.busy(), "разговор не кончился");
            assert!(!h.waits(), "мир идёт: игрок играет");
            for _ in 0..10 {
                h.advance(0.1);
            }
            assert!(h.screen.is_none(), "без resume сюжет стоит");
            let mut next = StoryHost::new(Story::from_texts(reyvec_story::EXAMPLE).0);
            next.continue_talk(&h);
            assert_eq!(next.play, h.play, "новый мир — та же вставка");
        }
        run(
            &mut s,
            "vyhod.luau",
            "function update(me) assert(story.playing()); assert(story.resume()) end",
        );
        let mut h = lock(&host);
        assert!(h.play.is_none());
        h.advance(0.016);
        match &h.screen {
            Some(Screen::Line(l)) => assert_eq!(l.text, "Вернулся."),
            other => panic!("{other:?}"),
        }
        assert!(!h.resume(), "второй раз — вставки нет");
    }

    /// Всё, что лежит в `story` и `quest`, описано в STORY_FUNCS и QUEST_FUNCS (по ним
    /// подсказывает редактор кода), и наоборот.
    #[test]
    fn story_functions_match_engine() {
        let (s, _) = scripts();
        for (table, funcs) in [
            ("story", STORY_FUNCS),
            ("quest", QUEST_FUNCS),
            ("npc", NPC_FUNCS),
        ] {
            let t: Table = s.lua.globals().get(table).unwrap();
            let mut got: Vec<String> = t.pairs::<String, Lv>().map(|p| p.unwrap().0).collect();
            got.sort();
            let mut described: Vec<String> = funcs.iter().map(|f| f.name.to_owned()).collect();
            described.sort();
            assert_eq!(got, described, "{table}");
        }
    }

    #[test]
    fn smith_script_starts_a_talk_once() {
        let (mut s, host) = scripts();
        let smith = r#"
            function update(me, hero, dt)
                if me.touching and not story.busy() then
                    me.started = story.talk("kuznec.privet")
                end
            end
        "#;
        run(&mut s, "kuznec.luau", smith);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        {
            let h = lock(&host);
            assert!(h.busy());
            assert_eq!(h.talk.as_ref().unwrap().dialog, "kuznec.privet");
        }
        // Второй скрипт ждёт: разговор уже идёт.
        run(
            &mut s,
            "drugoi.luau",
            r#"function update(me) assert(story.talk("kuznec.ruda") == false) end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        // Игра довела разговор до конца — можно новый.
        lock(&host).talk = None;
        run(
            &mut s,
            "tretii.luau",
            r#"function update(me)
                assert(story.seen("kuznec.privet") and not story.seen("kuznec.ruda"))
                assert(story.talk("kuznec.ruda"))
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    #[test]
    fn quests_and_variables_from_a_script() {
        let (mut s, host) = scripts();
        run(
            &mut s,
            "ruda.luau",
            r#"function update(me)
                assert(quest.state("mech") == "none")
                quest.start("mech")
                assert(quest.stage("mech") == "ruda")
                quest.add("mech", "ruda", 2)
                quest.add("mech", "ruda")
                assert(quest.stage("mech") == "otnesti", quest.stage("mech"))
                story.set("hero.money", story.get("hero.money") + 2)
                story.set("kuznec.znakom", true)
                quest.stage("mech", "zhdat")
                quest.complete("mech")
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let h = lock(&host);
        assert_eq!(h.state.vars["hero.money"], Value::Int(7));
        assert_eq!(h.state.vars["kuznec.znakom"], Value::Bool(true));
        assert_eq!(
            h.story.quest_state(&h.state, "mech").status,
            reyvec_story::Status::Done
        );
    }

    /// Опечатка в имени — ошибка со строкой скрипта, игра идёт дальше.
    #[test]
    fn unknown_names_are_clear_errors() {
        for (code, want) in [
            (
                r#"story.talk("kuznec.privt")"#,
                "нет диалога «kuznec.privt»",
            ),
            (r#"quest.start("mesh")"#, "quest.start: нет задания «mesh»"),
            (r#"story.get("hero.gold")"#, "нет переменной «hero.gold»"),
            (
                r#"story.set("hero.money", "много")"#,
                "целое число, а пришло string",
            ),
            (r#"story.talk = nil"#, "readonly"),
        ] {
            let (mut s, _) = scripts();
            run(
                &mut s,
                "oshibka.luau",
                &format!("function update(me)\n  {code}\nend"),
            );
            let e = s.errors().join("");
            assert!(
                e.contains("oshibka.luau:2") && e.contains(want),
                "{code}: {e}"
            );
        }
    }

    /// Без сюжета (`set_story` не звали) таблиц нет: обычная ошибка «nil», не падение.
    #[test]
    fn without_story_tables_are_missing() {
        let mut s = Scripts::new();
        run(&mut s, "bez.luau", "function update(me) story.busy() end");
        assert!(s.errors()[0].contains("bez.luau:1"), "{:?}", s.errors());
    }

    /// Пример `scenes/scripts/kuznec.luau`: руда собрана — кузнец начинает «руду».
    #[test]
    fn example_smith_script_picks_the_dialog_by_quest_stage() {
        let src = include_str!("../../../scenes/scripts/kuznec.luau");
        let (mut s, host) = scripts();
        {
            let mut h = lock(&host);
            let StoryHost { story, state, .. } = &mut *h;
            story.quest_start(state, "mech").unwrap();
            story.quest_add(state, "mech", "ruda", 3).unwrap();
        }
        run(&mut s, "kuznec.luau", src);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(lock(&host).talk.as_ref().unwrap().dialog, "kuznec.ruda");
    }

    fn line(h: &StoryHost) -> (String, usize) {
        match &h.screen {
            Some(Screen::Line(s)) => (s.text.clone(), s.choices.len()),
            other => panic!("на экране {other:?}"),
        }
    }

    /// Мир стоит, пока разговор ждёт игрока (Дм.8д): после ответа он делает шаг, иначе
    /// разговор навсегда застрял бы на первой реплике.
    #[test]
    fn a_talk_that_pauses_the_world_still_goes_to_the_end() {
        let (_s, host) = scripts();
        let mut h = lock(&host);
        assert!(h.talk("kuznec.privet").unwrap());
        let mut steps = 0;
        for _ in 0..50 {
            if !h.waits() {
                // Мир идёт.
                h.advance(0.016);
                steps += 1;
            } else if h.answer.is_none() {
                // Мир стоит, игрок читает и отвечает.
                h.answer = Some(match &h.screen {
                    Some(Screen::Line(s)) if !s.choices.is_empty() => Answer::Choose(0),
                    _ => Answer::Next,
                });
            }
        }
        assert!(!h.busy(), "разговор застрял: {:?}", h.screen);
        assert!(steps > 5, "после разговора мир снова идёт: {steps}");
    }

    /// Окно диалога (Сю.7): реплика ждёт «дальше», варианты — выбор, событие
    /// `quest.start` берёт задание, конец закрывает окно. Сохранение помнит всё это.
    #[test]
    fn talk_runs_to_the_end_by_answers_and_is_saved() {
        let (_s, host) = scripts();
        let mut h = lock(&host);
        assert!(h.talk("kuznec.privet").unwrap());
        assert!(h.advance(0.016).is_none());
        assert_eq!(line(&h).0, "Чего надо, чужак? Я кузнец, если что.");
        // Без ответа ничего не меняется.
        h.advance(0.016);
        assert_eq!(line(&h).1, 0);
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        let (text, choices) = line(&h);
        assert_eq!((text.as_str(), choices), ("Что тебе нужно?", 2));
        // «Дальше» на вариантах не годится.
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        assert_eq!(line(&h).0, "Что тебе нужно?");
        h.answer = Some(Answer::Choose(0));
        h.advance(0.016);
        assert!(line(&h).0.starts_with("Меч?"));
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        assert!(!h.busy() && h.screen.is_none(), "{:?}", h.screen);
        assert_eq!(
            h.story.quest_state(&h.state, "mech").status,
            reyvec_story::Status::Active
        );
        assert!(h.problems.is_empty(), "{:?}", h.problems);

        let saved = h.save().unwrap();
        let (story, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let mut other = StoryHost::new(story);
        other.load(&saved).unwrap();
        assert_eq!(other.state, h.state);
        assert!(other.state.talked.contains("kuznec.privet"));
        assert!(other.load("(vars: 5)").is_err());
    }

    /// Нв.5: новая игра — сюжет с начала, прочитанное остаётся; с главой — она идёт.
    #[test]
    fn restart_begins_the_story_again_and_can_open_a_chapter() {
        let (_s, host) = scripts();
        let mut h = lock(&host);
        assert!(h.talk("kuznec.privet").unwrap());
        h.advance(0.016);
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        h.answer = Some(Answer::Choose(0));
        h.advance(0.016);
        let (read, chosen) = (h.state.read.clone(), h.state.chosen.clone());
        assert!(!chosen.is_empty());
        h.restart(None).unwrap();
        assert!(!h.busy());
        assert_eq!(h.state.chosen, chosen, "что выбирал, игрок помнит");
        assert_eq!(h.state.read, read, "прочитанное помнит игрок");
        assert!(h.state.talked.is_empty());
        h.restart(Some("kuznec.privet")).unwrap();
        assert!(h.busy());
        assert!(h.restart(Some("netu")).is_err());
    }

    /// Откат (Нв.3): прошлая реплика снова на экране, выбор и его задание отменены,
    /// а прочитанное игрок помнит.
    #[test]
    fn step_back_returns_the_last_line_and_undoes_the_choice() {
        let (_s, host) = scripts();
        let mut h = lock(&host);
        assert!(h.talk("kuznec.privet").unwrap());
        h.advance(0.016);
        assert!(!h.can_step_back(), "на первой реплике некуда");
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        h.answer = Some(Answer::Choose(0));
        h.advance(0.016);
        assert!(line(&h).0.starts_with("Меч?"));
        let read = h.state.read.clone();
        let mech = |h: &StoryHost| h.story.quest_state(&h.state, "mech").status;
        let active = mech(&h);
        // Новый мир того же проекта («Новая игра», сохранили сцену) откат не теряет.
        let (story, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let mut next = StoryHost::new(story);
        next.state = h.state.clone();
        next.continue_talk(&h);
        *h = next;

        assert!(h.step_back());
        assert_eq!(line(&h), ("Что тебе нужно?".to_owned(), 2));
        assert_eq!(h.state.read, read, "прочитанное остаётся");
        // Ответ на вернувшуюся реплику ведёт тем же путём.
        h.answer = Some(Answer::Choose(0));
        h.advance(0.016);
        assert!(line(&h).0.starts_with("Меч?"));
        assert_eq!(mech(&h), active);
        assert!(h.step_back() && h.step_back());
        assert_eq!(line(&h).0, "Чего надо, чужак? Я кузнец, если что.");
        assert!(!h.step_back());
        assert_ne!(mech(&h), reyvec_story::Status::Active, "выбор отменён");
    }

    /// Нв.3б: сохранились на выборе — после загрузки тот же выбор на экране.
    #[test]
    fn a_save_in_the_middle_of_a_talk_comes_back_to_the_same_line() {
        let (_s, host) = scripts();
        let mut h = lock(&host);
        assert!(h.talk("kuznec.privet").unwrap());
        h.advance(0.016);
        h.answer = Some(Answer::Next);
        h.advance(0.016);
        assert_eq!(line(&h), ("Что тебе нужно?".to_owned(), 2));
        let saved = h.save().unwrap();
        assert!(saved.contains("talk:"), "{saved}");

        let (story, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let mut other = StoryHost::new(story);
        other.load(&saved).unwrap();
        assert!(other.busy() && other.state.talk.is_none());
        other.advance(0.016);
        assert_eq!(line(&other), ("Что тебе нужно?".to_owned(), 2));
        assert!(line_read(&other), "реплика уже прочитана");
        other.answer = Some(Answer::Choose(0));
        other.advance(0.016);
        assert!(line(&other).0.starts_with("Меч?"));
        // Без разговора сохранение прежнее.
        other.stop();
        assert!(!other.save().unwrap().contains("talk:"));
    }

    fn line_read(h: &StoryHost) -> bool {
        matches!(&h.screen, Some(Screen::Line(s)) if s.read)
    }

    /// Карточка «Скрипт» зовёт функцию из файла скрипта, «Подождать» держит паузу.
    #[test]
    fn run_card_calls_a_script_function_and_wait_pauses() {
        let mut texts: Vec<(&str, &str)> = reyvec_story::EXAMPLE.to_vec();
        let dialog = r#"(
            format: "reyvec-dialog", version: 1, id: "proba", with: ["kuznec"],
            nodes: [
                Run(id: "a", func: "nagrada", args: [3], next: "b"),
                Wait(id: "b", seconds: Some(0.5), next: "c"),
                Event(id: "c", name: "zvuk", args: ["molot"], next: "d"),
                Wait(id: "d", next: "e"),
                Run(id: "e", func: "netu", next: "f"),
                End(id: "f"),
            ],
        )"#;
        texts.push(("dialogs/proba.ron", dialog));
        let (story, problems) = Story::from_texts(&texts);
        assert!(problems.iter().all(|p| p.warning), "{problems:?}");
        let mut s = Scripts::new();
        let host = s.set_story(story);
        s.load_text(
            "nagrada.luau",
            r#"function update(me) end
               function nagrada(n) story.set("hero.money", story.get("hero.money") + n) end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        lock(&host).talk("proba").unwrap();
        s.story_step(0.1);
        assert_eq!(lock(&host).state.vars["hero.money"], Value::Int(8));
        // Пауза полсекунды: событие ещё не случилось.
        s.story_step(0.3);
        assert!(lock(&host).events.is_empty());
        s.story_step(0.3);
        assert_eq!(lock(&host).events, ["zvuk(molot)"]);
        assert_eq!(lock(&host).screen, Some(Screen::Pause));
        lock(&host).answer = Some(Answer::Next);
        s.story_step(0.1);
        let h = lock(&host);
        assert!(!h.busy());
        assert!(
            h.problems[0].contains("нет функции netu()"),
            "{:?}",
            h.problems
        );
    }

    /// Сю.9: скрипт запоминает и меняет отношение, условие сюжета это видит.
    #[test]
    fn npc_memory_from_a_script_reaches_conditions() {
        let (mut s, host) = scripts();
        run(
            &mut s,
            "pamyat.luau",
            r#"function update(me)
                assert(not npc.knows("kuznec", "ruda_prinesena"))
                npc.remember("kuznec", "ruda_prinesena", "Герой принёс руду", 8)
                assert(npc.knows("kuznec", "ruda_prinesena"))
                -- В начале игры кузнец к герою −1 (story/characters/kuznec.rchar).
                assert(npc.relation("kuznec", "hero") == -1)
                assert(npc.relation("kuznec", "hero", 3) == 2)
            end"#,
        );
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        let mut h = lock(&host);
        let StoryHost { story, state, .. } = &mut *h;
        assert!(
            story
                .eval(
                    "memory.kuznec.ruda_prinesena and relation.kuznec.hero >= 2 \
                     and not memory.kuznec.drugoe",
                    state
                )
                .unwrap()
        );
        drop(h);
        run(
            &mut s,
            "oshibka.luau",
            r#"function update(me) npc.remember("boris", "x", "y") end"#,
        );
        assert!(
            s.errors().join("").contains("нет персонажа «boris»"),
            "{:?}",
            s.errors()
        );
    }
}
