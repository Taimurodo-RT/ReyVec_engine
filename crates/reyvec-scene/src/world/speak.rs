//! Живой разговор (Рч.2, решение 0027): предмет с полем `speak` — житель диалоговой
//! системы `dlg-*`. Герой рядом нажимает E — персонаж отвечает из своих знаний.
//!
//! Окно то же, что у диалогов сюжета: реплика и варианты идут в
//! [`StoryHost::screen`] через [`LiveTalk`]. Варианты — выборы сцены модуля, темы
//! («Про: барон») и «Попрощаться»; набранная строка — [`StoryHost::say`].

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use reyvec_dialog::{DialogHost, Reply};
use reyvec_script::{Answer, LiveTalk, lock_story};
use reyvec_story::Shown;

use super::*;

/// Житель диалоговой системы: ключ в содержимом (`demo.guard`).
#[derive(Component, Clone)]
pub(super) struct Speaker(pub(super) String);

/// Хозяин диалоговой системы сцены; `None` — живых разговоров в сцене нет.
#[derive(Resource, Default)]
pub(super) struct DialogRes(pub(super) Option<Arc<Mutex<DialogHost>>>);

fn lock(host: &Mutex<DialogHost>) -> MutexGuard<'_, DialogHost> {
    host.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// После появления предметов: если в сцене есть жители, собрать содержимое разговоров
/// и проверить ключи. Окну нужен сюжет — без папки `story/` он заводится пустым.
pub(super) fn setup(world: &mut World, scene_dir: Option<&Path>) -> Result<(), SceneError> {
    let mut q = world.query::<(Option<&Name>, &Speaker)>();
    let speakers: Vec<(String, String)> = q
        .iter(world)
        .map(|(n, s)| (n.map_or("?", |n| n.as_str()).to_owned(), s.0.clone()))
        .collect();
    if speakers.is_empty() {
        world.insert_resource(DialogRes(None));
        return Ok(());
    }
    let content = reyvec_dialog::find_content(scene_dir);
    let host = DialogHost::open(&content, 0x5eed).map_err(|e| {
        SceneError::new(format!(
            "разговоры ({}): содержимое не собирается: {e}",
            content.display()
        ))
    })?;
    for (name, who) in &speakers {
        if !host.has(who) {
            return Err(SceneError::new(format!(
                "предмет «{name}»: speak «{who}» — такого жителя нет в {}",
                content.display()
            )));
        }
    }
    let mut res = world.resource_mut::<ScriptRes>();
    if res.scripts.story().is_none() {
        res.scripts.set_story(reyvec_story::Story::default());
    }
    world.insert_resource(DialogRes(Some(Arc::new(Mutex::new(host)))));
    Ok(())
}

/// Начать живой разговор с жителем, если другой разговор не идёт.
pub(super) fn start(world: &World, who: &str) {
    let Some(host) = world.resource::<DialogRes>().0.clone() else {
        return;
    };
    let Some(story) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return;
    };
    let mut h = lock_story(&story);
    if h.busy() {
        return;
    }
    let first = {
        let mut d = lock(&host);
        sync(&mut d, &h.state);
        d.begin(who)
    };
    match first {
        Ok(reply) => {
            take_vars(&reply, &mut h.state);
            let shown = shown(&reply);
            h.talk_live(
                Box::new(Live {
                    host,
                    last: shown.clone(),
                    ended: reply.ended,
                }),
                shown,
            );
        }
        Err(e) => h.problem(format!("разговор с «{who}»: {e}")),
    }
}

/// Перед ходом: переменные сюжета (да/нет — 1/0, числа) и часы игры — модулю.
/// Минута игры — секунда настоящего времени (как у распорядка жителей, `life::HOUR`).
fn sync(d: &mut DialogHost, state: &reyvec_story::State) {
    let vars = state.vars.iter().filter_map(|(k, v)| {
        let n = match v {
            reyvec_story::Value::Bool(b) => i32::from(*b),
            reyvec_story::Value::Int(i) => {
                (*i).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
            }
            _ => return None,
        };
        Some((k.clone(), n))
    });
    let minutes = (reyvec_story::life::START_HOUR * 60.0 + state.time.max(0.0)) as u64;
    d.sync_game(vars, minutes);
}

/// После хода: переменные, которые предложил модуль, ставит игра. Тип переменной
/// сохраняется: да/нет остаётся да/нет.
fn take_vars(r: &Reply, state: &mut reyvec_story::State) {
    for (k, v) in &r.set_vars {
        let value = match state.vars.get(k) {
            Some(reyvec_story::Value::Bool(_)) => reyvec_story::Value::Bool(*v != 0),
            _ => reyvec_story::Value::Int(i64::from(*v)),
        };
        state.vars.insert(k.clone(), value);
    }
}

/// Реплика модуля для окна разговора.
fn shown(r: &Reply) -> Shown {
    Shown {
        who: r.who.clone(),
        name: r.name.clone(),
        color: String::new(),
        text: r.text.clone(),
        // Живая реплика каждый раз своя: ключа перевода у неё нет, прочитанной она не бывает.
        key: String::new(),
        settings: reyvec_story::LineSettings::default(),
        generated: None,
        read: false,
        choices: r
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| reyvec_story::ShownChoice {
                text: o.clone(),
                key: format!("{}.{i}", r.who),
                seen: false,
            })
            .collect(),
    }
}

/// Идущий живой разговор: ответы игрока — хозяину, его реплики — окну.
struct Live {
    host: Arc<Mutex<DialogHost>>,
    /// Что на экране сейчас: «Дальше» на реплике с вариантами её не пролистывает.
    last: Shown,
    /// Последняя реплика прощальная: «Дальше» закрывает окно.
    ended: bool,
}

impl Live {
    fn next(&mut self, reply: Option<Reply>, state: &mut reyvec_story::State) -> Option<Shown> {
        let reply = reply?;
        take_vars(&reply, state);
        self.ended = reply.ended;
        self.last = shown(&reply);
        Some(self.last.clone())
    }
}

impl LiveTalk for Live {
    fn answer(&mut self, answer: Answer, state: &mut reyvec_story::State) -> Option<Shown> {
        if self.ended {
            return None;
        }
        match answer {
            Answer::Choose(i) => {
                let reply = {
                    let mut d = lock(&self.host);
                    sync(&mut d, state);
                    d.choose(i)
                };
                self.next(reply, state)
            }
            Answer::Next => Some(self.last.clone()),
        }
    }

    fn say(&mut self, text: &str, state: &mut reyvec_story::State) -> Option<Shown> {
        if self.ended {
            return None;
        }
        let reply = {
            let mut d = lock(&self.host);
            sync(&mut d, state);
            d.say(text)
        };
        self.next(reply, state)
    }
}
