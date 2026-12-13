//! Исходный формат слоёв (RON). Эти типы видит только инструмент подготовки.

use std::collections::BTreeMap;

use dlg_types::pack::{Attitude, Cmp, ConceptKind, Gate, ModKind};
use dlg_types::{Act, TimeRef, UrgeKind};
use serde::Deserialize;

/// `layer.ron` в папке слоя.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerManifest {
    pub name: String,
    pub version: u32,
    /// 0 — ядро языка, 1 — жанр, 2 — автор.
    pub level: u8,
    /// Под какие слои написан: `["core@1"]`.
    #[serde(default)]
    pub requires: Vec<String>,
    /// Язык (задаёт слой ядра).
    #[serde(default)]
    pub lang: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourceFile {
    pub concepts: Vec<ConceptSrc>,
    pub relations: Vec<RelationSrc>,
    pub verbs: Vec<VerbSrc>,
    pub adjs: Vec<AdjSrc>,
    pub phrases: Vec<PhraseSrc>,
    pub rules: Vec<RuleSrc>,
    pub scenes: Vec<SceneSrc>,
    pub personas: Vec<PersonaSrc>,
    pub settlements: Vec<SettlementSrc>,
    pub plots: Vec<PlotSrc>,
    pub modifiers: Vec<ModifierSrc>,
    pub parser: Option<ParserSrc>,
    /// Параметры: поле → значение; поверх значений нижних слоёв.
    pub params: BTreeMap<String, ron::Value>,
    /// Убрать сущности нижних слоёв по ключу.
    pub remove: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameSrc {
    pub text: String,
    /// Индекс склонения: `мо 1a`.
    pub index: String,
    #[serde(default = "neutral")]
    pub attitude: Attitude,
    /// Род для согласования, если отличается от грамматического («его милость» — м).
    #[serde(default)]
    pub agree: Option<String>,
    /// Исключения: «род мн» → «сестёр».
    #[serde(default)]
    pub forms: BTreeMap<String, String>,
}

fn neutral() -> Attitude {
    Attitude::Neutral
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConceptSrc {
    pub key: String,
    pub kind: ConceptKind,
    pub name: String,
    pub index: String,
    #[serde(default)]
    pub forms: BTreeMap<String, String>,
    /// Род для согласования, если отличается от грамматического.
    #[serde(default)]
    pub agree: Option<String>,
    #[serde(default)]
    pub names: Vec<NameSrc>,
    /// Синонимы только для парсера (без склонения): «его светлость», «барона».
    #[serde(default)]
    pub syn: Vec<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub gate: Gate,
    #[serde(default = "yes")]
    pub topic: bool,
    /// Место с предлогом «на»: на мельнице, на рынке.
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationSrc {
    pub key: String,
    #[serde(default)]
    pub tell: Vec<TemplateSrc>,
    #[serde(default)]
    pub ask: Vec<TemplateSrc>,
    /// Рассказ о себе: «Я живу [O:мест]».
    #[serde(default)]
    pub tell_self: Vec<TemplateSrc>,
    #[serde(default = "fifty")]
    pub importance: u8,
    #[serde(default)]
    pub risk: u8,
    #[serde(default)]
    pub functional: bool,
    /// Слова, по которым парсер узнаёт отношение: «возит», «служит».
    #[serde(default)]
    pub words: Vec<String>,
    #[serde(default)]
    pub gate: Gate,
    #[serde(default)]
    pub domain: Option<String>,
    /// Виды субъекта и объекта: `s_kind: [Thing], o_kind: [Person, Group]`.
    #[serde(default)]
    pub s_kind: Vec<ConceptKind>,
    #[serde(default)]
    pub o_kind: Vec<ConceptKind>,
    #[serde(default)]
    pub replace: bool,
}

fn fifty() -> u8 {
    50
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerbSrc {
    pub key: String,
    #[serde(default)]
    pub inf: Option<String>,
    #[serde(default)]
    pub past: Vec<String>,
    #[serde(default)]
    pub present: Vec<String>,
    /// Класс спряжения по Зализняку: `1a` (читать), `2a` (рисовать), `3a` (крикнуть),
    /// `4a`/`4b` (говорить), `5a`/`5b` (видеть, лежать).
    #[serde(default)]
    pub class: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdjSrc {
    pub key: String,
    pub index: String,
    #[serde(default)]
    pub lemma: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum TemplateSrc {
    Text(String),
    Full {
        text: String,
        #[serde(default)]
        tone: Option<String>,
        #[serde(default)]
        manner: Vec<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        rare: bool,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhraseSrc {
    pub kind: String,
    pub templates: Vec<TemplateSrc>,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub enum CondSrc {
    Speaker(String),
    Role(String),
    Subject(String),
    SubjectKind(ConceptKind),
    SubjectLinked(String),
    State(String, String),
    Var(String, Cmp, i32),
    Trust(Cmp, i32),
    Openness(u8),
    PlotStage(String, String),
    HeroKnows(String),
    Flag(String),
    Not(Box<CondSrc>),
}

#[derive(Clone, Debug, Deserialize)]
pub enum EffectSrc {
    HeroLearns(String),
    SetVar(String, i32),
    Trust(i32),
    /// (вид, о чём, герою?, сила, дней)
    Urge(UrgeKind, String, bool, u8, u16),
    Commitment(String, u16),
    PlotStage(String),
    End,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum ActionSrc {
    Answer,
    Say,
    Greet,
    Farewell,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleSrc {
    pub key: String,
    pub act: Act,
    #[serde(default)]
    pub rel: Option<String>,
    #[serde(default)]
    pub when: Vec<CondSrc>,
    #[serde(rename = "do")]
    pub action: ActionSrc,
    #[serde(default)]
    pub say: Vec<TemplateSrc>,
    /// После авторской реплики ещё ответить по фактам.
    #[serde(default)]
    pub answer: bool,
    #[serde(default)]
    pub effects: Vec<EffectSrc>,
    #[serde(default = "one")]
    pub weight: u16,
    #[serde(default)]
    pub replace: bool,
}

fn one() -> u16 {
    1
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameMatchSrc {
    #[serde(default)]
    pub act: Option<Act>,
    #[serde(default)]
    pub subject: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceSrc {
    pub label: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub frames: Vec<FrameMatchSrc>,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub reply: Vec<TemplateSrc>,
    #[serde(default)]
    pub effects: Vec<EffectSrc>,
    #[serde(default)]
    pub when: Vec<CondSrc>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSrc {
    pub key: String,
    #[serde(default)]
    pub say: Vec<TemplateSrc>,
    #[serde(default)]
    pub choices: Vec<ChoiceSrc>,
    #[serde(default)]
    pub topics: Vec<(String, Vec<TemplateSrc>)>,
    #[serde(default = "yes")]
    pub interruptible: bool,
    #[serde(default)]
    pub closed: Vec<String>,
    #[serde(default)]
    pub effects: Vec<EffectSrc>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneSrc {
    pub key: String,
    pub speaker: String,
    #[serde(default)]
    pub when: Vec<CondSrc>,
    pub start: String,
    pub nodes: Vec<NodeSrc>,
    #[serde(default)]
    pub done_var: Option<String>,
    #[serde(default)]
    pub replace: bool,
}

/// Факт в исходниках: кортеж или запись с подробностями.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum FactSrc {
    Short(String, String, String),
    Full {
        s: String,
        r: String,
        o: String,
        /// Сколько дней назад произошло (от начала игры).
        #[serde(default)]
        ago: u32,
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        certainty: Option<u8>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcernSrc {
    pub about: String,
    pub say: Vec<TemplateSrc>,
    #[serde(default = "two")]
    pub level: u8,
}

fn two() -> u8 {
    2
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretSrc {
    pub fact: FactSrc,
    #[serde(default)]
    pub cover: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonaSrc {
    pub who: String,
    #[serde(default)]
    pub settlement: Option<String>,
    #[serde(default)]
    pub manner: Vec<String>,
    #[serde(default)]
    pub catchphrases: Vec<String>,
    #[serde(default)]
    pub concerns: Vec<ConcernSrc>,
    #[serde(default)]
    pub opinions: Vec<(String, i32)>,
    #[serde(default)]
    pub secret: Option<SecretSrc>,
    #[serde(default)]
    pub knows: Vec<FactSrc>,
    #[serde(default)]
    pub unknown: Vec<(String, String)>,
    #[serde(default)]
    pub believes: Vec<FactSrc>,
    #[serde(default)]
    pub plot: Option<String>,
    #[serde(default)]
    pub plot_x: Option<String>,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettlementSrc {
    pub id: String,
    #[serde(default)]
    pub facts: Vec<FactSrc>,
    #[serde(default = "day_minutes")]
    pub rumor_delay: u64,
    #[serde(default)]
    pub replace: bool,
}

fn day_minutes() -> u64 {
    24 * 60
}

#[derive(Clone, Debug, Deserialize)]
pub enum TriggerSrc {
    AfterDays(u16),
    Var(String, Cmp, i32),
    PlayerAct(Act, Option<String>),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionSrc {
    pub to: String,
    pub when: TriggerSrc,
    #[serde(default)]
    pub effects: Vec<EffectSrc>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageSrc {
    pub key: String,
    #[serde(default)]
    pub lines: Vec<(u8, Vec<TemplateSrc>)>,
    #[serde(default)]
    pub next: Vec<TransitionSrc>,
    /// (вид, о чём, сила). «о чём» может быть `X` — второе лицо сюжета.
    #[serde(default)]
    pub urge: Option<(UrgeKind, String, u8)>,
    #[serde(default)]
    pub outcome: Option<FactSrc>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlotSrc {
    pub key: String,
    pub stages: Vec<StageSrc>,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModifierSrc {
    pub key: String,
    pub state: String,
    pub steps: Vec<String>,
    pub kind: ModKind,
    #[serde(default)]
    pub texts: Vec<String>,
    #[serde(default = "default_freq")]
    pub freq: Vec<u8>,
    #[serde(default)]
    pub incompatible: Vec<String>,
    #[serde(default)]
    pub manner: Vec<String>,
    #[serde(default)]
    pub replace: bool,
}

fn default_freq() -> Vec<u8> {
    vec![25, 50, 90]
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ParserSrc {
    pub stop: Vec<String>,
    /// (слово, акт, отношение, открытый вопрос)
    pub acts: Vec<(String, Act, Option<String>, bool)>,
    /// (слово, род: "м" "ж" "с" "мн" или "место")
    pub pronouns: Vec<(String, String)>,
    pub times: Vec<(String, TimeRef)>,
    pub bye: Vec<String>,
    /// Слова отрицания: «не», «нет», «никогда».
    pub negation: Vec<String>,
    /// Слова о собеседнике: «ты», «тебе», «служишь». Вопрос без предмета
    /// с таким словом — о самом персонаже.
    pub you: Vec<String>,
}
