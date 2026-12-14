//! Изменяемое состояние модуля. Всё, что меняется в игре, лежит здесь,
//! и сохранение записывает только эту структуру.

use std::collections::{BTreeMap, BTreeSet};

use dlg_types::pack::Pack;
use dlg_types::*;
use serde::{Deserialize, Serialize};

/// Элемент стека разговора: свободная беседа, сцена, побочный вопрос.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StackItem {
    Free,
    Scene { scene: SceneId, node: u16 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: ConvId,
    pub speaker: CharId,
    pub listener: CharId,
    pub mode: ConvMode,
    pub stack: Vec<StackItem>,
    /// Последний предмет: для «он», «она», «там».
    pub last_subject: Option<ConceptId>,
    pub last_place: Option<ConceptId>,
    /// Шаблоны, прозвучавшие в этой беседе (окно повторов).
    pub said: Vec<TemplateId>,
    /// Факты, рассказанные в этой беседе.
    pub said_facts: BTreeSet<FactKey>,
    pub used_rules: Vec<RuleId>,
    pub turn: u32,
    /// Был ли отказ, угроза или ложь: «разговор без происшествий» даёт +1 доверия.
    pub eventful: bool,
    pub ended: bool,
    pub started: GameTime,
}

/// Память персонажа о собеседнике.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub talks: u32,
    pub trust_from_talks: i32,
    /// Темы, которые собеседник поднимал.
    pub topics: BTreeSet<ConceptId>,
    /// Что персонаж ему уже рассказал (содержание факта).
    pub told: BTreeSet<(ConceptId, RelationId, ConceptId)>,
    pub refusals: u32,
    pub threats: u32,
    pub last_talk: GameTime,
    /// Темы, по которым новость уже передана.
    pub news_given: BTreeSet<(ConceptId, RelationId, ConceptId)>,
    pub promises: Vec<ConceptId>,
    pub broken_promises: u32,
    pub plot_lines_said: BTreeSet<(u16, u8)>,
    pub concerns_said: BTreeSet<ConceptId>,
}

/// Что персонаж услышал от другого (для раскрытия лжи).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub fact: Fact,
    pub from: CharId,
}

/// Ложь, которую персонаж сказал: держится своей версии.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lie {
    pub to: CharId,
    pub truth: Fact,
    pub said: ConceptId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotState {
    pub plot: PlotId,
    pub stage: u16,
    pub since: GameTime,
    pub x: Option<ConceptId>,
}

/// Личное состояние персонажа. Создаётся при первом разговоре или первом слухе.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Persona {
    pub settlement: Option<ConceptId>,
    /// Знает сверх общего набора поселения.
    pub knows: Vec<Fact>,
    /// Не знает из общего набора.
    pub unknown: BTreeSet<FactKey>,
    /// Верит ошибочно (заменяет факт с тем же ключом).
    pub believes: Vec<Fact>,
    pub opinions: BTreeMap<ConceptId, i32>,
    pub memory: BTreeMap<CharId, Memory>,
    pub plot: Option<PlotState>,
    pub urges: Vec<Urge>,
    pub lies: Vec<Lie>,
    pub heard: Vec<Heard>,
}

/// Слух в пути.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RumorTo {
    Char(CharId),
    Settlement(ConceptId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rumor {
    pub fact: Fact,
    pub from: CharId,
    pub to: RumorTo,
    pub at: GameTime,
    pub hops: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unrecognized {
    pub text: String,
    pub speaker: CharId,
    pub partial: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeroKnowledge {
    pub topics: BTreeSet<ConceptId>,
    pub facts: Vec<Fact>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogState {
    pub seed: u64,
    pub next_conv: u32,
    pub convs: BTreeMap<ConvId, Conversation>,
    /// Общий набор известного по поселениям.
    pub settlements: BTreeMap<ConceptId, Vec<Fact>>,
    pub personas: BTreeMap<CharId, Persona>,
    pub hero: HeroKnowledge,
    pub rumors: Vec<Rumor>,
    /// Редкие заготовки, которые игрок недавно слышал (повторы по миру).
    pub world_recent: Vec<TemplateId>,
    pub unrecognized: Vec<Unrecognized>,
    /// Эффекты, возникшие вне хода (раскрытая ложь): отдаются в следующем tick.
    pub pending: Vec<Effect>,
    pub last_day: u64,
    pub ticks: u64,
    /// Кто в игре герой (для разговоров NPC и подслушивания).
    pub hero_char: Option<CharId>,
}

/// Поставить факт в список знаний: для однозначных отношений новый заменяет старый.
pub fn upsert(list: &mut Vec<Fact>, fact: Fact, functional: bool) {
    if functional {
        list.retain(|f| f.key() != fact.key());
    } else {
        list.retain(|f| !f.same_content(&fact));
    }
    list.push(fact);
}

impl DialogState {
    pub fn new(pack: &Pack, seed: u64) -> DialogState {
        let mut s = DialogState {
            seed,
            next_conv: 1,
            ..Default::default()
        };
        for st in &pack.settlements {
            s.settlements.insert(st.id, st.facts.clone());
        }
        s
    }

    /// Личное состояние: создать при первом обращении.
    pub fn persona_mut(
        &mut self,
        pack: &Pack,
        who: CharId,
        settlement: Option<ConceptId>,
        now: GameTime,
    ) -> &mut Persona {
        self.personas.entry(who).or_insert_with(|| {
            let mut p = Persona {
                settlement,
                ..Default::default()
            };
            if let Some(def) = pack.persona(who) {
                p.settlement = def.settlement.or(settlement);
                p.knows = def.knows.clone();
                p.believes = def.believes.clone();
                p.unknown = def
                    .unknown
                    .iter()
                    .map(|&(subject, relation)| FactKey { subject, relation })
                    .collect();
                p.opinions = def.opinions.iter().copied().collect();
                if let Some(secret) = &def.secret {
                    upsert(&mut p.knows, secret.fact, true);
                }
                p.plot = def.plot.map(|plot| PlotState {
                    plot,
                    stage: 0,
                    since: now,
                    x: def.plot_x,
                });
            }
            p
        })
    }

    /// Что персонаж знает: общий набор поселения минус «не знает», плюс личное,
    /// с заменой ложными убеждениями.
    pub fn known_facts(&self, pack: &Pack, who: CharId, out: &mut Vec<Fact>) {
        out.clear();
        let persona = self.personas.get(&who);
        let settlement = persona.and_then(|p| p.settlement);
        if let Some(st) = settlement.and_then(|s| self.settlements.get(&s)) {
            for f in st {
                if persona.is_some_and(|p| p.unknown.contains(&f.key())) {
                    continue;
                }
                out.push(*f);
            }
        }
        if let Some(p) = persona {
            for f in &p.knows {
                upsert(out, *f, pack.relation(f.relation).functional);
            }
            for f in &p.believes {
                upsert(out, *f, true);
            }
        }
    }

    /// Персонаж узнал факт. Возвращает true, если это новое для него.
    pub fn learn(&mut self, pack: &Pack, who: CharId, fact: Fact) -> bool {
        let mut known = Vec::new();
        self.known_facts(pack, who, &mut known);
        if known.iter().any(|f| f.same_content(&fact)) {
            return false;
        }
        let functional = pack.relation(fact.relation).functional;
        if let Some(p) = self.personas.get_mut(&who) {
            p.unknown.remove(&fact.key());
            p.believes.retain(|b| b.key() != fact.key() || !functional);
            upsert(&mut p.knows, fact, functional);
        }
        true
    }

    pub fn settlement_learn(&mut self, pack: &Pack, settlement: ConceptId, fact: Fact) {
        let functional = pack.relation(fact.relation).functional;
        let list = self.settlements.entry(settlement).or_default();
        if list.iter().any(|f| f.same_content(&fact)) {
            return;
        }
        upsert(list, fact, functional);
    }

    pub fn hero_learn_fact(&mut self, pack: &Pack, fact: Fact) {
        let functional = pack.relation(fact.relation).functional;
        upsert(&mut self.hero.facts, fact, functional);
        self.hero.topics.insert(fact.subject);
    }
}
