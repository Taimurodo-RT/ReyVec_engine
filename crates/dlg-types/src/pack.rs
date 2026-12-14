//! Пакет данных: неизменяемый результат сборки слоёв.
//!
//! Ядро не видит исходных файлов: всё приходит сюда уже слитым, с готовыми формами
//! слов, индексом парсера и правилами, упорядоченными по числу условий.

use std::collections::{BTreeMap, BTreeSet};

use dlg_lang_types::*;
use serde::{Deserialize, Serialize};

use crate::{
    Act, AdjId, ChoiceId, ConceptId, Fact, PlotId, RelationId, RuleId, SceneId, TemplateId,
    TimeRef, UrgeKind, VerbId,
};

/// Грамматика нужна пакету как данные; сами типы — в `dlg-lang`, но чтобы
/// `dlg-types` ни от чего не зависел, здесь лежат их зеркала.
pub mod dlg_lang_types {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub enum GCase {
        Nom,
        Gen,
        Dat,
        Acc,
        Ins,
        Prep,
        /// Второй предложный: «в лесу».
        Loc,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub enum GNumber {
        Sg,
        Pl,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub enum GGender {
        M,
        F,
        N,
        Plural,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub enum Tense {
        Past,
        Present,
        Infinitive,
    }
}

/// Виды системных реплик, которые ядро произносит само. Сборщик проверяет,
/// что у каждого есть хотя бы один шаблон.
pub const PHRASE_KINDS: &[&str] = &[
    "greet",
    "greet_again",
    "farewell",
    "busy_end",
    "clarify",
    "one_at_a_time",
    "fallback",
    "dont_know",
    "dont_know_that",
    "ask_someone",
    "not_my_business",
    "evade",
    "refuse_trust",
    "refuse_fear",
    "refuse_benefit",
    "refuse_busy",
    "told_before",
    "rumor_mark",
    "news",
    "already_know",
    "believe",
    "doubt",
    "reject",
    "agree",
    "condition",
    "accept_offer",
    "bargain",
    "decline_offer",
    "yield",
    "call_help",
    "grudge",
    "accept_promise",
    "disbelieve_promise",
    "back_to_business",
    "return_link",
];

pub const PACK_FORMAT: u32 = 1;

/// День начала игры. Факты «N дней назад» в исходниках отсчитываются от него.
pub const EPOCH_DAY: u64 = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pack {
    pub format: u32,
    pub lang: String,
    /// Слои в порядке наложения, с версиями: `core@1`, `fantasy@1`, `demo@1`.
    pub layers: Vec<String>,
    pub concepts: Vec<Concept>,
    pub relations: Vec<RelationDef>,
    pub verbs: Vec<VerbLex>,
    pub adjs: Vec<AdjLex>,
    pub templates: Vec<Template>,
    /// Системные фразы по видам: greet, refuse_trust, dont_know …
    pub phrases: BTreeMap<String, Vec<TemplateId>>,
    pub rules: Vec<Rule>,
    /// Индекс правил по (акт, отношение); внутри — по убыванию числа условий, затем слоя.
    pub rule_index: BTreeMap<(Act, Option<RelationId>), Vec<RuleId>>,
    pub scenes: Vec<Scene>,
    pub personas: Vec<PersonaDef>,
    pub settlements: Vec<SettlementDef>,
    pub plots: Vec<PlotDef>,
    pub modifiers: Vec<Modifier>,
    pub parser: ParserIndex,
    pub params: Params,
}

impl Pack {
    pub fn concept(&self, id: ConceptId) -> &Concept {
        &self.concepts[id.index()]
    }

    pub fn relation(&self, id: RelationId) -> &RelationDef {
        &self.relations[id.index()]
    }

    pub fn concept_by_key(&self, key: &str) -> Option<ConceptId> {
        self.concepts
            .iter()
            .position(|c| c.key == key)
            .map(|i| ConceptId(i as u32))
    }

    pub fn relation_by_key(&self, key: &str) -> Option<RelationId> {
        self.relations
            .iter()
            .position(|r| r.key == key)
            .map(|i| RelationId(i as u32))
    }

    pub fn persona(&self, who: ConceptId) -> Option<&PersonaDef> {
        self.personas.iter().find(|p| p.who == who)
    }

    pub fn scene_by_key(&self, key: &str) -> Option<SceneId> {
        self.scenes
            .iter()
            .position(|s| s.key == key)
            .map(|i| SceneId(i as u32))
    }

    pub fn choice(&self, id: ChoiceId) -> Option<(SceneId, u16, &Choice)> {
        for (si, s) in self.scenes.iter().enumerate() {
            for (ni, n) in s.nodes.iter().enumerate() {
                if let Some(c) = n.choices.iter().find(|c| c.id == id) {
                    return Some((SceneId(si as u32), ni as u16, c));
                }
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ConceptKind {
    Person,
    Place,
    Thing,
    Group,
    Event,
    Abstract,
    Role,
    Domain,
}

/// Уровень сложности для врат интеллекта и мудрости.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Gate {
    #[default]
    All,
    Middle,
    High,
}

/// Отношение говорящего к понятию, от него зависит именование.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Attitude {
    Neutral,
    Respect,
    Rude,
}

/// Все формы одного названия.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forms {
    pub gender: GGender,
    pub animate: bool,
    /// число * 6 + падеж
    pub forms: Vec<String>,
}

impl Forms {
    pub fn get(&self, case: GCase, number: GNumber) -> &str {
        let n = if self.gender == GGender::Plural || number == GNumber::Pl {
            1
        } else {
            0
        };
        if case == GCase::Loc {
            if n == 0
                && let Some(f) = self.forms.get(12)
            {
                return f;
            }
            return &self.forms[n * 6 + GCase::Prep as usize];
        }
        &self.forms[n * 6 + case as usize]
    }

    pub fn nominative(&self) -> &str {
        self.get(GCase::Nom, GNumber::Sg)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameVariant {
    pub attitude: Attitude,
    pub forms: Forms,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concept {
    /// Ключ с пространством имён: `demo.baron`.
    pub key: String,
    pub kind: ConceptKind,
    /// Основное название (нейтральное).
    pub name: Forms,
    /// Другие названия по отношению говорящего: «его милость», «старый лис».
    pub names: Vec<NameVariant>,
    pub roles: Vec<ConceptId>,
    pub domain: Option<ConceptId>,
    pub gate: Gate,
    /// Показывать ли как тему, когда герой о нём узнал.
    pub topic: bool,
    /// Место с предлогом «на» («на мельнице», «на мельницу», «с мельницы»);
    /// иначе «в / в / из». Для `{где}`, `{куда}`, `{откуда}` в шаблонах.
    #[serde(default)]
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationDef {
    pub key: String,
    /// Шаблоны рассказа: «[S:им] сейчас в [O:пр]».
    pub tell: Vec<TemplateId>,
    /// Шаблоны вопроса: «Где [S:им]?».
    pub ask: Vec<TemplateId>,
    /// Рассказ о себе (субъект — сам говорящий): «Я живу в лесу».
    #[serde(default)]
    pub tell_self: Vec<TemplateId>,
    /// Важность по типу события, 0..=100.
    pub importance: u8,
    /// Чувствительность (риск), 0..=100.
    pub risk: u8,
    /// Однозначное отношение: новый факт заменяет старый (где находится).
    pub functional: bool,
    pub gate: Gate,
    pub domain: Option<ConceptId>,
    /// Какого вида бывает субъект и объект (пусто — любой). Парсер по ним
    /// понимает порядок: «купец украл амулет» → амулет украден купцом,
    /// «кто живёт в лесу» → вопрос об объекте.
    #[serde(default)]
    pub s_kind: Vec<ConceptKind>,
    #[serde(default)]
    pub o_kind: Vec<ConceptKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbLex {
    pub key: String,
    pub infinitive: String,
    /// м, ж, с, мн
    pub past: Vec<String>,
    /// 3 л. ед, мн
    pub present: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjLex {
    pub key: String,
    /// род(м ж с мн) * 6 + падеж
    pub forms: Vec<String>,
}

/// На что ссылается место в шаблоне.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Var {
    /// Субъект факта или предмет разговора.
    S,
    /// Объект факта.
    O,
    /// Дополнительное понятие (зацепка, знакомый, причина).
    X,
    /// Говорящий.
    Me,
    /// Собеседник.
    You,
    /// Конкретное понятие.
    C(ConceptId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Lit(String),
    /// Название понятия в падеже.
    Slot {
        var: Var,
        case: GCase,
        number: Option<GNumber>,
        force_name: bool,
    },
    /// Предлог с вариантами (о/об/обо), форма выбирается по следующему слову.
    Prep(String),
    Verb {
        verb: VerbId,
        tense: Tense,
        agree: Var,
    },
    Adj {
        adj: AdjId,
        agree: Var,
        case: GCase,
    },
    /// «5 стражников».
    /// Число со словом: «5 монет»; в косвенных падежах — «пяти монетам» (цифрами: «5 монетам»).
    Count {
        n: u64,
        noun: ConceptId,
        case: GCase,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    /// Исходная запись для трассировки.
    pub source: String,
    pub parts: Vec<Part>,
    /// Тон: тёплый, сухой, грубый. Пусто — любой.
    pub tone: Option<String>,
    /// Манеры речи, для которых подходит (пусто — для всех).
    pub manner: Vec<String>,
    /// Тип фразы для совместимости модификаторов.
    pub kind: String,
    /// Редкая яркая заготовка: учитывается в повторах по миру.
    pub rare: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Cmp {
    Eq,
    Ne,
    Ge,
    Le,
    Gt,
    Lt,
}

impl Cmp {
    pub fn test(self, a: i32, b: i32) -> bool {
        match self {
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
            Cmp::Ge => a >= b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Lt => a < b,
        }
    }
}

/// Условие правила, сцены или перехода. Тройка «ключ, сравнение, значение».
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cond {
    /// Говорит этот персонаж.
    Speaker(ConceptId),
    /// У говорящего есть роль.
    Role(ConceptId),
    /// Предмет разговора — это понятие.
    Subject(ConceptId),
    /// Предмет разговора этого вида.
    SubjectKind(ConceptKind),
    /// Говорящий знает факт (говорящий, отношение, предмет): «предмет — его господин».
    SubjectLinked(RelationId),
    /// Пара состояния от движка.
    State { key: String, value: String },
    /// Сюжетная переменная игры.
    Var { key: String, cmp: Cmp, value: i32 },
    /// Доверие говорящего к собеседнику.
    Trust { cmp: Cmp, value: i32 },
    /// Уровень откровенности не ниже.
    Openness(u8),
    /// Стадия микросюжета говорящего.
    PlotStage { plot: PlotId, stage: u16 },
    /// Герой знает тему.
    HeroKnows(ConceptId),
    /// Условие-выражение игры: модуль не вычисляет его сам, а спрашивает
    /// `WorldView::flag` (там может стоять Luau или любая логика движка).
    Flag(String),
    /// Отрицание условия.
    Not(Box<Cond>),
    /// Готовность (решение) — выставляется при выборе исхода, не при отборе правила.
    Outcome(Outcome),
}

/// Исход решения персонажа.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Answer,
    Partial,
    Refuse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleAction {
    /// Обычное решение: знает ли, хочет ли, что сказать.
    Answer,
    /// Авторская реплика. `answer` — после неё ещё ответить по фактам.
    Say {
        templates: Vec<TemplateId>,
        answer: bool,
    },
    Greet,
    Farewell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectSpec {
    HeroLearns(ConceptId),
    SetVar {
        key: String,
        value: i32,
    },
    Trust(i32),
    Urge {
        kind: UrgeKind,
        about: ConceptId,
        to_hero: bool,
        strength: u8,
        days: u16,
    },
    Commitment {
        what: ConceptId,
        days: u16,
    },
    /// Сдвинуть микросюжет говорящего на стадию.
    PlotStage {
        plot: PlotId,
        stage: u16,
    },
    End,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub key: String,
    /// 0 — ядро, 1 — жанр, 2 — автор. При равенстве условий побеждает старший слой.
    pub layer: u8,
    pub act: Act,
    pub relation: Option<RelationId>,
    pub conds: Vec<Cond>,
    pub action: RuleAction,
    pub effects: Vec<EffectSpec>,
    pub weight: u16,
}

impl Rule {
    /// Число условий для выбора самого конкретного правила (акт и отношение тоже считаются).
    pub fn specificity(&self) -> usize {
        1 + usize::from(self.relation.is_some()) + self.conds.len()
    }
}

/// Что ловит вариант сцены во фрейме.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameMatch {
    pub act: Option<Act>,
    pub subject: Option<ConceptId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: ChoiceId,
    pub label: String,
    /// Нормализованные ключевые слова.
    pub keywords: Vec<String>,
    pub frames: Vec<FrameMatch>,
    /// Узел, куда ведёт; None — сцена закончена.
    pub next: Option<u16>,
    pub effects: Vec<EffectSpec>,
    pub conds: Vec<Cond>,
    /// Реплика персонажа в ответ на выбор (перед следующим узлом).
    pub reply: Vec<TemplateId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneNode {
    pub key: String,
    pub lines: Vec<TemplateId>,
    pub choices: Vec<Choice>,
    /// Особые темы узла: авторский ответ, сцена остаётся на месте.
    pub topics: Vec<(ConceptId, Vec<TemplateId>)>,
    /// Можно ли перебить побочным вопросом.
    pub interruptible: bool,
    /// Закрытые темы: «Потом. Сначала ответь».
    pub closed: Vec<ConceptId>,
    pub effects: Vec<EffectSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    pub key: String,
    pub speaker: ConceptId,
    pub conds: Vec<Cond>,
    pub start: u16,
    pub nodes: Vec<SceneNode>,
    /// Переменная, которую игра выставит в 1, когда сцена пройдена (эффект SetVar).
    pub done_var: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcernDef {
    pub about: ConceptId,
    pub lines: Vec<TemplateId>,
    /// Минимальный уровень откровенности.
    pub level: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretDef {
    pub fact: Fact,
    /// Что говорить вместо правды, если персонаж лжёт.
    pub cover: Option<ConceptId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonaDef {
    pub who: ConceptId,
    pub settlement: Option<ConceptId>,
    /// Манера речи: стражник, придворный, крестьянин.
    pub manner: Vec<String>,
    /// Любимые словечки.
    pub catchphrases: Vec<String>,
    pub concerns: Vec<ConcernDef>,
    /// Мнение о понятиях, −100..=100: выбирает именование («его милость» / «старый лис»).
    pub opinions: Vec<(ConceptId, i32)>,
    pub secret: Option<SecretDef>,
    /// Личные отличия от знания поселения.
    pub knows: Vec<Fact>,
    pub unknown: Vec<(ConceptId, RelationId)>,
    pub believes: Vec<Fact>,
    pub plot: Option<PlotId>,
    /// Второе лицо микросюжета (начальник, кредитор): `[X:…]` в репликах сюжета.
    pub plot_x: Option<ConceptId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementDef {
    pub id: ConceptId,
    /// Общий набор известного в поселении.
    pub facts: Vec<Fact>,
    /// Задержка слуха до поселения, минуты.
    pub rumor_delay: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    AfterDays(u16),
    Var {
        key: String,
        cmp: Cmp,
        value: i32,
    },
    PlayerAct {
        act: Act,
        subject: Option<ConceptId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    pub to: u16,
    pub when: Trigger,
    pub effects: Vec<EffectSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotStage {
    pub key: String,
    /// Реплики по уровню откровенности: (уровень, шаблоны).
    pub lines: Vec<(u8, Vec<TemplateId>)>,
    pub next: Vec<Transition>,
    /// Побуждение, которое стадия даёт персонажу.
    pub urge: Option<(UrgeKind, ConceptId, u8)>,
    /// Развязка: факт биографии.
    pub outcome: Option<Fact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotDef {
    pub key: String,
    pub stages: Vec<PlotStage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModKind {
    InsertStart,
    InsertEnd,
    Truncate,
    Break,
    Exclaim,
}

/// Модификатор фразы от настроения или состояния.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifier {
    pub key: String,
    /// Значения состояния по ступеням: [раздражён, зол, в ярости].
    pub state_key: String,
    pub steps: Vec<String>,
    pub kind: ModKind,
    pub texts: Vec<String>,
    /// Частота по ступеням, проценты.
    pub freq: Vec<u8>,
    /// С какими типами фраз не сочетается.
    pub incompatible: Vec<String>,
    /// Для каких манер (пусто — для всех).
    pub manner: Vec<String>,
}

/// Подсказка акта по слову.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActCue {
    pub act: Act,
    pub relation: Option<RelationId>,
    /// Слово задаёт отношение «не задано: персонаж выбирает сам».
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParserIndex {
    /// Нормализованная форма или синоним → понятия.
    pub words: BTreeMap<String, Vec<ConceptId>>,
    /// Составные названия (2+ слова) → понятие. Проверяются первыми.
    pub phrases: Vec<(Vec<String>, ConceptId)>,
    /// Вопросительные слова и глаголы → акт.
    pub acts: BTreeMap<String, ActCue>,
    /// Слова отношений: «возит» → возит.
    pub relations: BTreeMap<String, RelationId>,
    pub stop: BTreeSet<String>,
    /// Местоимения-ссылки: слово → род (None — место: «там»).
    pub pronouns: BTreeMap<String, Option<GGender>>,
    pub times: BTreeMap<String, TimeRef>,
    /// Слова прощания.
    pub bye: BTreeSet<String>,
    /// Слова отрицания.
    #[serde(default)]
    pub negation: BTreeSet<String>,
    /// Слова, указывающие на собеседника: «ты», «тебя», «живёшь».
    #[serde(default)]
    pub you: BTreeSet<String>,
}

/// Числовые параметры. Лежат в жанровом наборе, автор переопределяет в своём слое.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    pub ready_answer: i32,
    pub ready_partial: i32,
    pub refuse_distrust_below: i32,
    pub lie_honesty_below: u8,
    pub believe_at: i32,
    pub doubt_at: i32,
    pub plausible_match: i32,
    pub plausible_unknown: i32,
    pub plausible_conflict: i32,
    pub openness: [i32; 3],
    pub gate_middle: u8,
    pub gate_high: u8,
    pub trust_conversation: i32,
    pub trust_conversation_cap: i32,
    pub trust_fact_confirmed: i32,
    pub trust_promise_kept: i32,
    pub trust_plot_help: i32,
    pub trust_promise_broken: i32,
    pub trust_lie_revealed: i32,
    pub trust_threat: i32,
    pub freshness_halflife_days: u32,
    pub closeness_self: u8,
    pub closeness_close: u8,
    pub closeness_settlement: u8,
    pub closeness_far: u8,
    pub max_facts: u8,
    pub max_urges: u8,
    pub urge_days: u16,
    pub rumor_hop_minutes: u64,
    /// Сдвиг настроения от пар состояния: (ключ, значение, −20..=20).
    pub mood: Vec<(String, String, i32)>,
    /// Срочность от пар состояния: 1 — занят (короткие ответы), 2 — не разговаривает.
    pub urgency: Vec<(String, String, u8)>,
    /// Цена просьбы для персонажа по умолчанию.
    pub request_cost: i32,
    pub max_input_chars: usize,
    pub npc_exchanges: u8,
    /// Ходов в разговоре, за которые шаблон не повторяется.
    pub repeat_window: u8,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            ready_answer: 0,
            ready_partial: -30,
            refuse_distrust_below: 10,
            lie_honesty_below: 40,
            believe_at: 40,
            doubt_at: 0,
            plausible_match: 50,
            plausible_unknown: 0,
            plausible_conflict: -70,
            openness: [10, 40, 70],
            gate_middle: 35,
            gate_high: 65,
            trust_conversation: 1,
            trust_conversation_cap: 10,
            trust_fact_confirmed: 10,
            trust_promise_kept: 15,
            trust_plot_help: 20,
            trust_promise_broken: -25,
            trust_lie_revealed: -30,
            trust_threat: -30,
            freshness_halflife_days: 7,
            closeness_self: 100,
            closeness_close: 70,
            closeness_settlement: 40,
            closeness_far: 10,
            max_facts: 3,
            max_urges: 3,
            urge_days: 2,
            rumor_hop_minutes: 120,
            mood: Vec::new(),
            urgency: Vec::new(),
            request_cost: 20,
            max_input_chars: 200,
            npc_exchanges: 3,
            repeat_window: 6,
        }
    }
}

pub const MAGIC: &[u8; 8] = b"DLGPACK\0";

/// Записать пакет в байты: магия, формат, postcard.
pub fn encode(pack: &Pack) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&pack.format.to_le_bytes());
    out.extend(postcard::to_stdvec(pack).expect("пакет сериализуется"));
    out
}

/// Прочитать пакет из байтов.
pub fn decode(bytes: &[u8]) -> Result<Pack, String> {
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err("это не пакет диалогов (нет заголовка DLGPACK)".into());
    }
    let fmt = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if fmt != PACK_FORMAT {
        return Err(format!(
            "формат пакета {fmt}, а модуль понимает {PACK_FORMAT}: пересоберите пакет"
        ));
    }
    postcard::from_bytes(&bytes[12..]).map_err(|e| format!("пакет повреждён: {e}"))
}
