//! Граница с движком: что игра даёт модулю и что модуль возвращает игре.

use serde::{Deserialize, Serialize};

use crate::{Act, CharId, ChoiceId, ConceptId, Fact, FactQuery, GameTime, PlotId};

/// Черты характера и показатели персонажа, 0..=100 (среднее 50).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traits {
    pub caution: u8,
    pub greed: u8,
    pub pride: u8,
    pub honesty: u8,
    pub credulity: u8,
    pub sociability: u8,
    pub intelligence: u8,
    pub wisdom: u8,
}

impl Default for Traits {
    fn default() -> Self {
        Traits {
            caution: 50,
            greed: 50,
            pride: 50,
            honesty: 50,
            credulity: 50,
            sociability: 50,
            intelligence: 50,
            wisdom: 50,
        }
    }
}

/// Пара «ключ, значение» состояния персонажа от движка: («ситуация», «работает»),
/// («настроение», «зол»). Смысла ключей модуль не знает, на них ссылаются правила.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StateKv {
    pub key: String,
    pub value: String,
}

impl StateKv {
    pub fn new(key: &str, value: &str) -> StateKv {
        StateKv {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Снимок персонажа, который отдаёт движок.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterSnapshot {
    pub traits: Traits,
    /// Навыки по областям знаний: (область, 0..=100).
    pub skills: Vec<(ConceptId, u8)>,
    /// Навык обмана — для чутья собеседника.
    pub deception: u8,
    /// Оси контекста и прочее состояние: ситуация, состояние, настроение, место.
    pub state: Vec<StateKv>,
    /// Роли: представитель власти, торговец.
    pub roles: Vec<ConceptId>,
    /// Близкие: семья и начальник (близость 70 в значимости факта).
    pub close: Vec<ConceptId>,
    /// Поселение, где он живёт.
    pub settlement: Option<ConceptId>,
}

impl CharacterSnapshot {
    pub fn state(&self, key: &str) -> Option<&str> {
        self.state
            .iter()
            .find(|kv| kv.key == key)
            .map(|kv| kv.value.as_str())
    }

    pub fn skill(&self, area: ConceptId) -> u8 {
        self.skills
            .iter()
            .find(|(a, _)| *a == area)
            .map_or(0, |(_, v)| *v)
    }
}

/// Отношение одного персонажа к другому. Хранит движок.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    /// −100..=100.
    pub trust: i32,
    pub sympathy: i32,
}

/// Всё, что ядро знает об игре, приходит отсюда. Только чтение.
pub trait WorldView {
    /// Истина мира: факты по запросу. Заполняет буфер вызывающего.
    fn facts(&self, query: &FactQuery, out: &mut Vec<Fact>);
    fn character(&self, id: CharId) -> CharacterSnapshot;
    fn relation(&self, from: CharId, to: CharId) -> Relation;
    /// Связи персонажа: кому он перескажет слух и к кому отошлёт.
    fn acquaintances(&self, id: CharId, out: &mut Vec<CharId>);
    fn now(&self) -> GameTime;
    /// Сюжетные переменные и флаги игры (стадия квеста и т. п.). Неизвестный ключ = 0.
    fn var(&self, key: &str) -> i32;
    /// Давление угрозы от `from` на `to` и защита `to` (стража, свидетели), 0..=100.
    /// Условие-выражение из содержимого (`Flag("quest.done and day > 3")`).
    /// Вычисляет игра; модуль только читает ответ. Неизвестное = false.
    fn flag(&self, expr: &str) -> bool {
        let _ = expr;
        false
    }
    fn threat(&self, from: CharId, to: CharId) -> (u8, u8) {
        let _ = (from, to);
        (0, 50)
    }
}

/// События мира, которые движок присылает модулю.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldEvent {
    /// В мире что-то произошло. Свидетели узнают сразу, поселение — с задержкой канала.
    FactHappened {
        fact: Fact,
        witnesses: Vec<CharId>,
        settlement: Option<ConceptId>,
    },
    /// Состояние персонажа изменилось посреди разговора.
    StateChanged { who: CharId },
    /// Разговор с персонажем прерван миром (тревога, бой).
    Interrupt { who: CharId },
    /// Ложь `liar` раскрыта персонажем `to`.
    LieRevealed { liar: CharId, to: CharId },
    /// Обещание выполнено или нарушено.
    PromiseResolved { who: CharId, to: CharId, kept: bool },
    /// Исход побуждения: выполнено или нет.
    UrgeResolved { who: CharId, done: bool },
}

/// Вид побуждения. Неизвестный вид движок игнорирует.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum UrgeKind {
    Tell,
    Ask,
    Demand,
    Warn,
    Verify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum UrgeTarget {
    Char(CharId),
    Role(ConceptId),
    AnyAcquaintance,
}

/// О чём побуждение: факт или понятие.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Topic {
    Fact(Fact),
    Concept(ConceptId),
}

/// Побуждение персонажа. Система не двигает персонажей: она выдаёт побуждение,
/// а движок решает, когда и как ему последовать.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Urge {
    pub who: CharId,
    pub kind: UrgeKind,
    pub about: Topic,
    pub target: UrgeTarget,
    pub strength: u8,
    pub expires: GameTime,
}

/// Почему изменилось доверие.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrustReason {
    Conversation,
    FactConfirmed,
    PromiseKept,
    PlotHelp,
    PromiseBroken,
    LieRevealed,
    Threat,
    Authored,
}

/// Кто применяет эффект.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectOwner {
    /// Модуль уже применил к своему состоянию; движку — для сведения.
    Module,
    /// Применяет движок: мир меняет только игра.
    Engine,
}

/// Эффекты хода. Модуль возвращает их игре вместе с репликой.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    /// Персонаж узнал факт (его личные знания).
    CharLearned {
        who: CharId,
        fact: Fact,
    },
    /// Герою открыта тема.
    HeroLearnedTopic {
        concept: ConceptId,
    },
    /// Герой узнал факт (запись в журнал игры).
    HeroLearnedFact {
        fact: Fact,
    },
    /// Слух запущен: дойдёт до знакомых и поселения с задержкой.
    RumorStarted {
        fact: Fact,
        from: CharId,
    },
    /// Стадия микросюжета сдвинута.
    PlotAdvanced {
        who: CharId,
        plot: PlotId,
        stage: u16,
    },
    /// Доверие `from` к `to` изменилось.
    TrustChanged {
        from: CharId,
        to: CharId,
        delta: i32,
        reason: TrustReason,
    },
    /// Обязательство: кто, кому, что и к какому сроку.
    Commitment {
        who: CharId,
        to: CharId,
        what: ConceptId,
        due: GameTime,
    },
    Urge(Urge),
    /// Сюжетная переменная игры.
    SetVar {
        key: String,
        value: i32,
    },
    /// Персонаж зовёт на помощь (исход угрозы).
    CallForHelp {
        who: CharId,
    },
}

impl Effect {
    pub fn owner(&self) -> EffectOwner {
        match self {
            Effect::CharLearned { .. }
            | Effect::HeroLearnedTopic { .. }
            | Effect::RumorStarted { .. }
            | Effect::PlotAdvanced { .. } => EffectOwner::Module,
            Effect::HeroLearnedFact { .. }
            | Effect::TrustChanged { .. }
            | Effect::Commitment { .. }
            | Effect::Urge(_)
            | Effect::SetVar { .. }
            | Effect::CallForHelp { .. } => EffectOwner::Engine,
        }
    }
}

/// Скрытые метки реплики. Игроку не показываются; игровое средство раскрытия лжи
/// видит только намеренную ложь.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineMarks {
    /// Намеренная ложь: настоящий факт.
    pub lie: Option<Fact>,
    /// Пересказ слуха.
    pub rumor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub speaker: CharId,
    pub text: String,
    pub marks: LineMarks,
}

/// Подсказки ввода: темы и варианты сцены.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputHints {
    pub topics: Vec<(ConceptId, String)>,
    pub choices: Vec<(ChoiceId, String)>,
}

/// Режим разговора: Spoken — игрок слышит, строятся фразы; Silent — обмен фреймами.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConvMode {
    Spoken,
    Silent,
}

/// Ввод игрока.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerInput {
    Text(String),
    Topic(ConceptId),
    Choice(ChoiceId),
    /// Готовый фрейм (кнопки «пригрозить», «предложить плату» в интерфейсе игры).
    Frame(crate::Frame),
    Bye,
}

/// Трассировка хода: каждая запись — раздел и строка. Собирается только по флагу.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trace {
    pub entries: Vec<(String, String)>,
}

impl Trace {
    pub fn push(&mut self, section: &str, text: impl Into<String>) {
        self.entries.push((section.to_string(), text.into()));
    }
}

/// Результат одного хода разговора.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub lines: Vec<Line>,
    pub effects: Vec<Effect>,
    pub hints: InputHints,
    pub ended: bool,
    pub trace: Option<Trace>,
}

/// Акт игрока для переходов микросюжета и условий.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActOn {
    pub act: Act,
    pub subject: Option<ConceptId>,
}
