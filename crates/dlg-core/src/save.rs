//! Сохранение и загрузка состояния. Файл хранит таблицы имён пакета, на котором
//! сделано сохранение: если пакет изменился (добавили понятие, убрали сцену),
//! идентификаторы пересчитываются по именам, а неизвестное отбрасывается.

use std::collections::{BTreeMap, BTreeSet};

use dlg_types::*;
use serde::{Deserialize, Serialize};

use crate::DialogSystem;
use crate::state::*;

pub const SAVE_FORMAT: u32 = 1;

/// Итог загрузки: пересчитывались ли идентификаторы и что потерялось.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// Пакет отличался от того, на котором сделано сохранение.
    pub remapped: bool,
    /// Что не нашлось в новом пакете и отброшено (по-русски, для журнала).
    pub dropped: Vec<String>,
}

fn count(s: &DialogState) -> [usize; 6] {
    [
        s.personas.len(),
        s.personas
            .values()
            .map(|p| p.knows.len() + p.believes.len())
            .sum::<usize>()
            + s.settlements.values().map(Vec::len).sum::<usize>(),
        s.hero.facts.len(),
        s.rumors.len(),
        s.convs.len(),
        s.personas
            .values()
            .map(|p| p.urges.len() + p.lies.len())
            .sum::<usize>(),
    ]
}
const MAGIC: &[u8; 8] = b"DLGSAVE\0";

#[derive(Serialize, Deserialize)]
struct SaveFile {
    format: u32,
    concepts: Vec<String>,
    relations: Vec<String>,
    scenes: Vec<String>,
    plots: Vec<String>,
    templates: u32,
    rules: u32,
    state: DialogState,
}

/// Таблица пересчёта старых идентификаторов в новые.
struct Remap {
    c: Vec<Option<ConceptId>>,
    r: Vec<Option<RelationId>>,
    s: Vec<Option<SceneId>>,
    p: Vec<Option<PlotId>>,
}

fn table<T: Copy>(old: &[String], new: &[String], make: impl Fn(u32) -> T) -> Vec<Option<T>> {
    let idx: BTreeMap<&str, u32> = new
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i as u32))
        .collect();
    old.iter()
        .map(|k| idx.get(k.as_str()).map(|&i| make(i)))
        .collect()
}

impl Remap {
    fn c(&self, id: ConceptId) -> Option<ConceptId> {
        if id.0 == u32::MAX {
            return Some(id);
        }
        self.c.get(id.index()).copied().flatten()
    }
    fn r(&self, id: RelationId) -> Option<RelationId> {
        self.r.get(id.index()).copied().flatten()
    }
    fn fact(&self, f: &Fact) -> Option<Fact> {
        let source = match f.source {
            Some(s) => Some(self.c(s)?),
            None => None,
        };
        Some(Fact {
            subject: self.c(f.subject)?,
            relation: self.r(f.relation)?,
            object: self.c(f.object)?,
            source,
            ..*f
        })
    }
    fn facts(&self, v: &[Fact]) -> Vec<Fact> {
        v.iter().filter_map(|f| self.fact(f)).collect()
    }
    fn key(&self, k: &FactKey) -> Option<FactKey> {
        Some(FactKey {
            subject: self.c(k.subject)?,
            relation: self.r(k.relation)?,
        })
    }
    fn triple(
        &self,
        t: &(ConceptId, RelationId, ConceptId),
    ) -> Option<(ConceptId, RelationId, ConceptId)> {
        Some((self.c(t.0)?, self.r(t.1)?, self.c(t.2)?))
    }
    fn triples(
        &self,
        v: &BTreeSet<(ConceptId, RelationId, ConceptId)>,
    ) -> BTreeSet<(ConceptId, RelationId, ConceptId)> {
        v.iter().filter_map(|t| self.triple(t)).collect()
    }
    fn concepts(&self, v: &BTreeSet<ConceptId>) -> BTreeSet<ConceptId> {
        v.iter().filter_map(|&c| self.c(c)).collect()
    }
    fn topic(&self, t: &Topic) -> Option<Topic> {
        Some(match t {
            Topic::Fact(f) => Topic::Fact(self.fact(f)?),
            Topic::Concept(c) => Topic::Concept(self.c(*c)?),
        })
    }
    fn urge(&self, u: &Urge) -> Option<Urge> {
        let target = match u.target {
            UrgeTarget::Char(c) => UrgeTarget::Char(self.c(c)?),
            UrgeTarget::Role(c) => UrgeTarget::Role(self.c(c)?),
            UrgeTarget::AnyAcquaintance => UrgeTarget::AnyAcquaintance,
        };
        Some(Urge {
            who: self.c(u.who)?,
            about: self.topic(&u.about)?,
            target,
            ..*u
        })
    }
    fn memory(&self, m: &Memory) -> Memory {
        Memory {
            talks: m.talks,
            trust_from_talks: m.trust_from_talks,
            topics: self.concepts(&m.topics),
            told: self.triples(&m.told),
            refusals: m.refusals,
            threats: m.threats,
            last_talk: m.last_talk,
            news_given: self.triples(&m.news_given),
            promises: m.promises.iter().filter_map(|&c| self.c(c)).collect(),
            broken_promises: m.broken_promises,
            // Номера стадий и реплик сюжета могли сдвинуться: забываем.
            plot_lines_said: BTreeSet::new(),
            concerns_said: self.concepts(&m.concerns_said),
        }
    }
    fn persona(&self, p: &Persona) -> Persona {
        let plot = p.plot.and_then(|ps| {
            Some(PlotState {
                plot: self.p.get(ps.plot.index()).copied().flatten()?,
                x: match ps.x {
                    Some(x) => Some(self.c(x)?),
                    None => None,
                },
                ..ps
            })
        });
        Persona {
            settlement: p.settlement.and_then(|s| self.c(s)),
            knows: self.facts(&p.knows),
            unknown: p.unknown.iter().filter_map(|k| self.key(k)).collect(),
            believes: self.facts(&p.believes),
            opinions: p
                .opinions
                .iter()
                .filter_map(|(&c, &v)| Some((self.c(c)?, v)))
                .collect(),
            memory: p
                .memory
                .iter()
                .filter_map(|(&c, m)| Some((self.c(c)?, self.memory(m))))
                .collect(),
            plot,
            urges: p.urges.iter().filter_map(|u| self.urge(u)).collect(),
            lies: p
                .lies
                .iter()
                .filter_map(|l| {
                    Some(Lie {
                        to: self.c(l.to)?,
                        truth: self.fact(&l.truth)?,
                        said: self.c(l.said)?,
                    })
                })
                .collect(),
            heard: p
                .heard
                .iter()
                .filter_map(|h| {
                    Some(Heard {
                        fact: self.fact(&h.fact)?,
                        from: self.c(h.from)?,
                    })
                })
                .collect(),
        }
    }
    fn conversation(&self, c: &Conversation) -> Option<Conversation> {
        let stack = c
            .stack
            .iter()
            .filter_map(|it| match *it {
                StackItem::Free => Some(StackItem::Free),
                StackItem::Scene { scene, node } => {
                    let scene = self.s.get(scene.index()).copied().flatten()?;
                    Some(StackItem::Scene { scene, node })
                }
            })
            .collect::<Vec<_>>();
        Some(Conversation {
            id: c.id,
            speaker: self.c(c.speaker)?,
            listener: self.c(c.listener)?,
            mode: c.mode,
            stack: if stack.is_empty() {
                vec![StackItem::Free]
            } else {
                stack
            },
            last_subject: c.last_subject.and_then(|x| self.c(x)),
            last_place: c.last_place.and_then(|x| self.c(x)),
            said: Vec::new(),
            said_facts: c.said_facts.iter().filter_map(|k| self.key(k)).collect(),
            used_rules: Vec::new(),
            turn: c.turn,
            eventful: c.eventful,
            ended: c.ended,
            started: c.started,
        })
    }
    fn state(&self, s: &DialogState) -> DialogState {
        DialogState {
            seed: s.seed,
            next_conv: s.next_conv,
            convs: s
                .convs
                .iter()
                .filter_map(|(&id, c)| Some((id, self.conversation(c)?)))
                .collect(),
            settlements: s
                .settlements
                .iter()
                .filter_map(|(&id, v)| Some((self.c(id)?, self.facts(v))))
                .collect(),
            personas: s
                .personas
                .iter()
                .filter_map(|(&id, p)| Some((self.c(id)?, self.persona(p))))
                .collect(),
            hero: HeroKnowledge {
                topics: self.concepts(&s.hero.topics),
                facts: self.facts(&s.hero.facts),
            },
            rumors: s
                .rumors
                .iter()
                .filter_map(|r| {
                    let to = match r.to {
                        RumorTo::Char(c) => RumorTo::Char(self.c(c)?),
                        RumorTo::Settlement(c) => RumorTo::Settlement(self.c(c)?),
                    };
                    Some(Rumor {
                        fact: self.fact(&r.fact)?,
                        from: self.c(r.from)?,
                        to,
                        ..*r
                    })
                })
                .collect(),
            world_recent: Vec::new(),
            unrecognized: s.unrecognized.clone(),
            pending: Vec::new(),
            last_day: s.last_day,
            ticks: s.ticks,
            hero_char: s.hero_char.and_then(|h| self.c(h)),
        }
    }
}

fn names(pack: &dlg_types::pack::Pack) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    (
        pack.concepts.iter().map(|c| c.key.clone()).collect(),
        pack.relations.iter().map(|r| r.key.clone()).collect(),
        pack.scenes.iter().map(|s| s.key.clone()).collect(),
        pack.plots.iter().map(|p| p.key.clone()).collect(),
    )
}

impl DialogSystem {
    /// Записать состояние в байты (postcard).
    pub fn save(&self) -> Vec<u8> {
        let pack = self.pack();
        let (concepts, relations, scenes, plots) = names(pack);
        let file = SaveFile {
            format: SAVE_FORMAT,
            concepts,
            relations,
            scenes,
            plots,
            templates: pack.templates.len() as u32,
            rules: pack.rules.len() as u32,
            state: self.state.clone(),
        };
        let mut out = MAGIC.to_vec();
        out.extend(postcard::to_stdvec(&file).expect("состояние сериализуется"));
        out
    }

    /// Загрузить состояние. Если пакет другой, идентификаторы пересчитываются.
    pub fn restore(&mut self, bytes: &[u8]) -> Result<RestoreReport, String> {
        let body = bytes
            .strip_prefix(MAGIC.as_slice())
            .ok_or_else(|| "это не файл сохранения диалогов".to_string())?;
        let file: SaveFile =
            postcard::from_bytes(body).map_err(|e| format!("сохранение повреждено: {e}"))?;
        // Миграции: каждая версия формата поднимается до текущей по шагу.
        // Пока версия одна; новая добавит ветку `1 => migrate_v1_to_v2(...)`.
        match file.format {
            SAVE_FORMAT => {}
            f if f > SAVE_FORMAT => {
                return Err(format!(
                    "сохранение сделано более новой версией (формат {f}, поддерживается до {SAVE_FORMAT})"
                ));
            }
            f => return Err(format!("формат сохранения {f} больше не поддерживается")),
        }
        let (concepts, relations, scenes, plots) = names(self.pack());
        let same = file.concepts == concepts
            && file.relations == relations
            && file.scenes == scenes
            && file.plots == plots
            && file.templates as usize == self.pack().templates.len()
            && file.rules as usize == self.pack().rules.len();
        if same {
            self.state = file.state;
            return Ok(RestoreReport::default());
        }
        let remap = Remap {
            c: table(&file.concepts, &concepts, ConceptId),
            r: table(&file.relations, &relations, RelationId),
            s: table(&file.scenes, &scenes, SceneId),
            p: table(&file.plots, &plots, PlotId),
        };
        let before = count(&file.state);
        self.state = remap.state(&file.state);
        let after = count(&self.state);
        let names = [
            "персонажей",
            "фактов в знаниях",
            "фактов героя",
            "слухов",
            "разговоров",
            "побуждений и лжи",
        ];
        let dropped = names
            .iter()
            .zip(before.iter().zip(after.iter()))
            .filter(|(_, (b, a))| b > a)
            .map(|(n, (b, a))| format!("отброшено {n}: {}", b - a))
            .collect();
        Ok(RestoreReport {
            remapped: true,
            dropped,
        })
    }
}
