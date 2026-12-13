//! Общие типы диалоговой системы.
//!
//! Ни от чего не зависят (кроме serde): идентификаторы, фрейм, факт, эффекты,
//! граница с движком ([`WorldView`]), формат пакета данных ([`pack::Pack`]) и свой
//! генератор случайных чисел ([`rng`]), который не меняется между версиями.

// Ядро детерминировано: дробная арифметика под запретом (решение 0027).
#![warn(clippy::float_arithmetic)]

pub mod pack;
pub mod rng;
mod world;

pub use world::*;

use serde::{Deserialize, Serialize};

macro_rules! id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(
    /// Понятие из лексикона: персонаж, место, вещь, роль, область знаний.
    ConceptId
);
id!(
    /// Отношение между понятиями: находится_в, служит, возит.
    RelationId
);
id!(RuleId);
id!(TemplateId);
id!(SceneId);
id!(
    /// Вариант ответа в сцене. Уникален в пределах пакета.
    ChoiceId
);
id!(PlotId);
id!(VerbId);
id!(AdjId);
id!(
    /// Разговор, открытый в ядре.
    ConvId
);

/// Персонаж — это понятие лексикона: у него есть имя, род и формы.
pub type CharId = ConceptId;

/// Игровое время в минутах от начала мира.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct GameTime(pub u64);

impl GameTime {
    pub const MINUTE: u64 = 1;
    pub const HOUR: u64 = 60;
    pub const DAY: u64 = 24 * 60;

    pub fn day(self) -> u64 {
        self.0 / Self::DAY
    }

    pub fn plus_minutes(self, m: u64) -> GameTime {
        GameTime(self.0 + m)
    }

    pub fn days_since(self, earlier: GameTime) -> u64 {
        self.0.saturating_sub(earlier.0) / Self::DAY
    }
}

/// Речевой акт. Шесть актов из дизайна плюс два служебных: приветствие и прощание.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Act {
    Ask,
    Tell,
    Request,
    Offer,
    Threaten,
    Promise,
    Greet,
    Farewell,
}

impl Act {
    pub fn name_ru(self) -> &'static str {
        match self {
            Act::Ask => "спросить",
            Act::Tell => "сообщить",
            Act::Request => "попросить",
            Act::Offer => "предложить",
            Act::Threaten => "пригрозить",
            Act::Promise => "пообещать",
            Act::Greet => "поприветствовать",
            Act::Farewell => "попрощаться",
        }
    }
}

/// Уточнение времени во фрейме.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TimeRef {
    Now,
    Recent,
    Past,
    Future,
}

/// Откуда пришёл фрейм.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameSource {
    Text,
    Topic,
    Choice(ChoiceId),
    /// Фрейм создал сам персонаж: инициатива или разговор с другим персонажем.
    Npc,
}

/// Фрейм — единый формат ввода. Набранный текст, клик по теме и выбор в сцене
/// сводятся к нему.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub act: Option<Act>,
    pub subject: Option<ConceptId>,
    pub relation: Option<RelationId>,
    /// Второе понятие: для «сообщить» — объект факта, для «попросить» — что просят.
    pub object: Option<ConceptId>,
    pub time: Option<TimeRef>,
    pub source: FrameSource,
    /// Надёжность разбора, 0..=100.
    pub confidence: u8,
    /// В вводе было отрицание («барон не уехал»).
    #[serde(default)]
    pub negated: bool,
}

impl Frame {
    pub fn empty(source: FrameSource) -> Frame {
        Frame {
            act: None,
            subject: None,
            relation: None,
            object: None,
            time: None,
            source,
            confidence: 0,
            negated: false,
        }
    }

    pub fn topic(subject: ConceptId) -> Frame {
        Frame {
            act: Some(Act::Ask),
            subject: Some(subject),
            relation: None,
            object: None,
            time: None,
            source: FrameSource::Topic,
            confidence: 100,
            negated: false,
        }
    }
}

/// Факт: субъект — отношение — объект. Текста в фактах нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Fact {
    pub subject: ConceptId,
    pub relation: RelationId,
    pub object: ConceptId,
    /// Когда произошло.
    pub when: GameTime,
    /// Когда узнано знающим.
    pub learned: GameTime,
    /// От кого узнано (None — видел сам или знал всегда).
    pub source: Option<CharId>,
    /// Достоверность с точки зрения знающего, 0..=100.
    pub certainty: u8,
}

impl Fact {
    pub fn key(&self) -> FactKey {
        FactKey {
            subject: self.subject,
            relation: self.relation,
        }
    }

    /// Совпадает ли содержание (без времени и источника).
    pub fn same_content(&self, other: &Fact) -> bool {
        self.subject == other.subject
            && self.relation == other.relation
            && self.object == other.object
    }
}

/// Ключ факта для однозначных отношений («где находится» — одно место за раз).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactKey {
    pub subject: ConceptId,
    pub relation: RelationId,
}

/// Запрос к истине мира.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactQuery {
    pub subject: Option<ConceptId>,
    pub relation: Option<RelationId>,
    pub object: Option<ConceptId>,
}
