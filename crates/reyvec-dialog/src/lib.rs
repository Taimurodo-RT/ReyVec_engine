//! Хозяин диалоговой системы в движке (Рч.2, решение 0027).
//!
//! [`DialogHost`] держит собранный пакет, систему `dlg-core` и мир разговоров —
//! что игра знает о жителях: поселения, черты, доверие, истину мира, переменные.
//! Жители, их знания и доверие читаются из `fixture.ron` набора содержимого и живут здесь же.
//! Переменные сюжета и часы — игры (Рч.2в): перед ходом игра отдаёт их в
//! [`DialogHost::sync_game`], а после хода забирает [`Reply::set_vars`] — модуль мир не
//! меняет, только предлагает.
//!
//! Где искать содержимое: папка `dialog/` проекта (рядом со сценой или выше),
//! иначе полка движка `engine:/dialog/ru`.

use std::path::{Path, PathBuf};

use dlg_core::DialogSystem;
use dlg_testkit::{FixtureWorld, build_content};
use dlg_types::{CharId, ChoiceId, ConceptId, ConvId, ConvMode, Effect, PlayerInput, Turn};

/// Что показать игроку после хода: кто говорит, что сказал и что можно ответить.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// Ключ персонажа в содержимом (`demo.guard`).
    pub who: String,
    /// Имя на экране («Бран»).
    pub name: String,
    pub text: String,
    /// Варианты ответа: сначала выборы сцены, потом темы, последним — «Попрощаться».
    pub options: Vec<String>,
    /// Разговор кончился (после этой реплики).
    pub ended: bool,
    /// Переменные сюжета, которые ход предлагает игре поставить (`quest.bandits.taken = 1`).
    pub set_vars: Vec<(String, i32)>,
}

/// Вариант ответа: выбор сцены, тема или прощание.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Choice(ChoiceId),
    Topic(ConceptId),
    Bye,
}

/// Подпись прощания среди вариантов.
pub const BYE: &str = "Попрощаться";

pub struct DialogHost {
    sys: DialogSystem,
    world: FixtureWorld,
    content: PathBuf,
    conv: Option<(ConvId, CharId)>,
    options: Vec<Pick>,
    /// Часы игры (минуты) при прошлой сверке; `None` — сверки ещё не было.
    clock: Option<u64>,
    /// Переменные, которые предложило течение времени вне хода: уйдут со следующей репликой.
    pending: Vec<(String, i32)>,
}

/// Папка содержимого разговоров для сцены из `scene_dir`: `dialog/` рядом или выше,
/// иначе набор с полки движка.
pub fn find_content(scene_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = scene_dir {
        for d in dir.ancestors() {
            let c = d.join("dialog");
            if c.join("layers.ron").is_file() {
                return c;
            }
        }
    }
    reyvec_files::engine_root().join("dialog").join("ru")
}

impl DialogHost {
    /// Собрать пакет из папки содержимого и прочитать мир разговоров (`fixture.ron`).
    pub fn open(content: &Path, seed: u64) -> Result<DialogHost, String> {
        let (pack, _) = build_content(content)?;
        let world = FixtureWorld::from_file(pack.clone(), &content.join("fixture.ron"))?;
        let mut sys = DialogSystem::from_pack(pack, seed);
        sys.set_hero(world.hero);
        Ok(DialogHost {
            sys,
            world,
            content: content.to_path_buf(),
            conv: None,
            options: Vec::new(),
            clock: None,
            pending: Vec::new(),
        })
    }

    pub fn content(&self) -> &Path {
        &self.content
    }

    /// Есть ли такой житель (ключ `demo.guard` или слово «стражник»).
    pub fn has(&self, who: &str) -> bool {
        self.world.find(who).is_some()
    }

    /// Идёт ли разговор.
    pub fn talking(&self) -> bool {
        self.conv.is_some()
    }

    /// Начать разговор героя с жителем.
    pub fn begin(&mut self, who: &str) -> Result<Reply, String> {
        let npc = self
            .world
            .find(who)
            .ok_or_else(|| format!("в содержимом разговоров нет жителя «{who}»"))?;
        if let Some((c, _)) = self.conv.take() {
            let t = self.sys.input(&self.world, c, PlayerInput::Bye);
            self.world.apply(&t.effects);
        }
        let (c, t) = self
            .sys
            .begin(&self.world, npc, self.world.hero, ConvMode::Spoken);
        self.conv = Some((c, npc));
        Ok(self.reply(npc, t))
    }

    /// Игрок выбрал вариант `i` из [`Reply::options`].
    pub fn choose(&mut self, i: usize) -> Option<Reply> {
        let input = match self.options.get(i).copied()? {
            Pick::Choice(ch) => PlayerInput::Choice(ch),
            Pick::Topic(t) => PlayerInput::Topic(t),
            Pick::Bye => PlayerInput::Bye,
        };
        self.send(input)
    }

    /// Игрок написал свою реплику.
    pub fn say(&mut self, text: &str) -> Option<Reply> {
        self.send(PlayerInput::Text(text.to_string()))
    }

    /// Время игры идёт: слухи, микросюжеты, память.
    pub fn advance_minutes(&mut self, minutes: u64) {
        if minutes == 0 {
            return;
        }
        self.world.advance_minutes(minutes);
        let fx = self.sys.tick(&self.world, 64);
        self.world.apply(&fx);
        self.pending.extend(vars_of(&fx));
    }

    /// Сверка с игрой перед ходом: её переменные сюжета (истина — у игры) и часы в
    /// минутах игры. Часы идут только вперёд: сколько минут прошло с прошлой сверки,
    /// столько и проживает мир разговоров (слухи, микросюжеты).
    pub fn sync_game(&mut self, vars: impl IntoIterator<Item = (String, i32)>, minutes: u64) {
        for (k, v) in vars {
            self.world.vars.insert(k, v);
        }
        if let Some(prev) = self.clock {
            self.advance_minutes(minutes.saturating_sub(prev));
        }
        self.clock = Some(minutes.max(self.clock.unwrap_or(0)));
    }

    /// Переменная мира разговоров (для проверок): что модуль видит сейчас.
    pub fn var(&self, key: &str) -> i32 {
        self.world.vars.get(key).copied().unwrap_or(0)
    }

    /// Доверие жителя к герою (для проверок и отладки).
    pub fn trust(&self, who: &str) -> Option<i32> {
        let id = self.world.find(who)?;
        Some(self.world.trust_of(id, self.world.hero))
    }

    fn send(&mut self, input: PlayerInput) -> Option<Reply> {
        let (c, npc) = self.conv?;
        let t = self.sys.input(&self.world, c, input);
        Some(self.reply(npc, t))
    }

    fn reply(&mut self, npc: CharId, t: Turn) -> Reply {
        self.world.apply(&t.effects);
        let text = t
            .lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        self.options.clear();
        let mut options = Vec::new();
        if !t.ended {
            for (id, label) in &t.hints.choices {
                self.options.push(Pick::Choice(*id));
                options.push(label.clone());
            }
            for (id, label) in &t.hints.topics {
                self.options.push(Pick::Topic(*id));
                options.push(format!("Про: {label}"));
            }
            self.options.push(Pick::Bye);
            options.push(BYE.to_string());
        } else {
            self.conv = None;
        }
        let mut set_vars = std::mem::take(&mut self.pending);
        set_vars.extend(vars_of(&t.effects));
        Reply {
            who: self.world.pack().concept(npc).key.clone(),
            name: self.world.name(npc),
            text,
            options,
            ended: t.ended,
            set_vars,
        }
    }
}

/// Переменные сюжета из эффектов хода: их ставит игра.
fn vars_of(effects: &[Effect]) -> impl Iterator<Item = (String, i32)> + '_ {
    effects.iter().filter_map(|e| match e {
        Effect::SetVar { key, value } => Some((key.clone(), *value)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> DialogHost {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/dialog/ru");
        DialogHost::open(&dir, 1).expect("содержимое собирается")
    }

    #[test]
    fn talk_by_options_and_text() {
        let mut h = host();
        let r = h.begin("demo.miller").unwrap();
        assert_eq!(r.name, "Ждан");
        assert_eq!(r.options.last().map(String::as_str), Some(BYE));
        let r = h.say("кому ты должен?").unwrap();
        assert!(r.text.contains("купцу"), "{}", r.text);
        // Темы появились: щелчок по теме — тот же вопрос, что и текстом.
        let i = r
            .options
            .iter()
            .position(|o| o.starts_with("Про: "))
            .expect("есть темы");
        assert!(h.choose(i).is_some());
        let bye = h.options.len() - 1;
        let r = h.choose(bye).unwrap();
        assert!(r.ended && r.options.is_empty());
        assert!(!h.talking());
    }

    #[test]
    fn offer_raises_trust() {
        let mut h = host();
        let before = h.trust("demo.miller").unwrap();
        h.begin("мельник").unwrap();
        h.say("возьми деньги").unwrap();
        assert_eq!(h.trust("demo.miller").unwrap(), before + 15);
    }

    /// Игра отдаёт свои переменные — условие правила их видит; выбор в сцене
    /// предлагает игре переменную задания.
    #[test]
    fn game_vars_go_in_and_quest_vars_come_out() {
        let mut h = host();
        h.sync_game([("guard.off_duty".to_string(), 1)], 0);
        h.begin("demo.guard").unwrap();
        let r = h.say("где барон?").unwrap();
        assert!(r.text.contains("не на посту"), "{}", r.text);

        // Доверие 20+: стражник просит помочь с разбойниками, согласие предлагает игре
        // переменную задания.
        let mut h = host();
        let guard = h.world.find("demo.guard").unwrap();
        let hero = h.world.hero;
        h.world.set_trust(guard, hero, 40);
        let r = h.begin("demo.guard").unwrap();
        assert!(r.options.iter().any(|o| o == "Помогу"), "{:?}", r.options);
        let r = h.say("помогу").unwrap();
        assert!(r.text.contains("мельниц"), "{}", r.text);
        assert_eq!(r.set_vars, vec![("quest.bandits.taken".to_string(), 1)]);
    }

    #[test]
    fn clock_only_moves_forward() {
        let mut h = host();
        h.sync_game([], 600);
        h.sync_game([], 300);
        assert_eq!(h.clock, Some(600));
        h.sync_game([], 660);
        assert_eq!(h.clock, Some(660));
    }

    #[test]
    fn unknown_npc_is_an_error() {
        let mut h = host();
        assert!(h.begin("demo.nobody").is_err());
    }

    #[test]
    fn engine_shelf_is_the_fallback() {
        assert!(find_content(None).ends_with("dialog/ru"));
    }
}
