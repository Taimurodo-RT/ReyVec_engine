//! Тестовый мир для диалоговой системы: заменяет движок в консоли и тестах.
//!
//! `FixtureWorld` читает `fixture.ron`, отвечает на вопросы модуля через
//! `WorldView` и применяет эффекты, которые принадлежат движку (доверие,
//! переменные, обязательства). Так проверяется главный принцип: мир меняет
//! только игра, модуль лишь предлагает эффекты.

pub mod corpus;
pub mod review;
pub mod synthetic;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dlg_core::DialogSystem;
use dlg_types::pack::Pack;
use dlg_types::*;
use serde::Deserialize;

// ---------------------------------------------------------------------------
// Исходный формат тестового мира

#[derive(Debug, Deserialize)]
#[serde(default)]
struct TraitsSrc {
    caution: u8,
    greed: u8,
    pride: u8,
    honesty: u8,
    credulity: u8,
    sociability: u8,
    intelligence: u8,
    wisdom: u8,
}

impl Default for TraitsSrc {
    fn default() -> Self {
        let t = Traits::default();
        TraitsSrc {
            caution: t.caution,
            greed: t.greed,
            pride: t.pride,
            honesty: t.honesty,
            credulity: t.credulity,
            sociability: t.sociability,
            intelligence: t.intelligence,
            wisdom: t.wisdom,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CharSrc {
    id: String,
    #[serde(default)]
    settlement: Option<String>,
    #[serde(default)]
    traits: TraitsSrc,
    #[serde(default)]
    skills: Vec<(String, u8)>,
    #[serde(default)]
    deception: u8,
    #[serde(default)]
    state: Vec<(String, String)>,
    #[serde(default)]
    close: Vec<String>,
    #[serde(default)]
    acquaintances: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureSrc {
    hero: String,
    #[serde(default = "start_day")]
    day: u64,
    #[serde(default)]
    hour: u64,
    characters: Vec<CharSrc>,
    #[serde(default)]
    trust: Vec<(String, String, i32)>,
    #[serde(default)]
    truth: Vec<(String, String, String)>,
    #[serde(default)]
    vars: Vec<(String, i32)>,
    #[serde(default)]
    flags: Vec<(String, bool)>,
}

fn start_day() -> u64 {
    pack::EPOCH_DAY
}

// ---------------------------------------------------------------------------
// Мир

#[derive(Clone, Debug, Default)]
pub struct CharData {
    pub snap: CharacterSnapshot,
    pub acquaintances: Vec<CharId>,
}

/// Журнал движка: всё, что модуль предложил и игра приняла.
#[derive(Clone, Debug, Default)]
pub struct EngineLog {
    pub hero_facts: Vec<Fact>,
    pub commitments: Vec<(CharId, CharId, ConceptId, GameTime)>,
    pub urges: Vec<Urge>,
    pub calls_for_help: Vec<CharId>,
}

#[derive(Clone, Debug)]
pub struct FixtureWorld {
    pack: Arc<Pack>,
    pub hero: CharId,
    pub now: GameTime,
    pub chars: BTreeMap<CharId, CharData>,
    pub trust: BTreeMap<(CharId, CharId), i32>,
    pub truth: Vec<Fact>,
    pub vars: BTreeMap<String, i32>,
    /// Готовые ответы на условия-выражения; остальное — простое `перем оп число`.
    pub flags: BTreeMap<String, bool>,
    /// Давление угрозы героя (оружие, репутация) и защита по умолчанию.
    pub threat_pressure: u8,
    pub log: EngineLog,
}

impl FixtureWorld {
    pub fn from_file(pack: Arc<Pack>, path: &Path) -> Result<FixtureWorld, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_str(pack, &text).map_err(|e| format!("{}: {e}", path.display()))
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(pack: Arc<Pack>, text: &str) -> Result<FixtureWorld, String> {
        let src: FixtureSrc = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| e.to_string())?;
        let c = |k: &str| {
            pack.concept_by_key(k)
                .ok_or_else(|| format!("неизвестное понятие «{k}»"))
        };
        let r = |k: &str| {
            pack.relation_by_key(k)
                .ok_or_else(|| format!("неизвестное отношение «{k}»"))
        };
        let now = GameTime(src.day * GameTime::DAY + src.hour * 60);
        let mut chars = BTreeMap::new();
        for ch in &src.characters {
            let id = c(&ch.id)?;
            let t = &ch.traits;
            let snap = CharacterSnapshot {
                traits: Traits {
                    caution: t.caution,
                    greed: t.greed,
                    pride: t.pride,
                    honesty: t.honesty,
                    credulity: t.credulity,
                    sociability: t.sociability,
                    intelligence: t.intelligence,
                    wisdom: t.wisdom,
                },
                skills: ch
                    .skills
                    .iter()
                    .map(|(k, v)| Ok((c(k)?, *v)))
                    .collect::<Result<_, String>>()?,
                deception: ch.deception,
                state: ch.state.iter().map(|(k, v)| StateKv::new(k, v)).collect(),
                roles: Vec::new(),
                close: ch.close.iter().map(|k| c(k)).collect::<Result<_, _>>()?,
                settlement: ch.settlement.as_deref().map(c).transpose()?,
            };
            let acquaintances = ch
                .acquaintances
                .iter()
                .map(|k| c(k))
                .collect::<Result<_, _>>()?;
            chars.insert(
                id,
                CharData {
                    snap,
                    acquaintances,
                },
            );
        }
        let mut trust = BTreeMap::new();
        for (a, b, v) in &src.trust {
            trust.insert((c(a)?, c(b)?), *v);
        }
        let truth = src
            .truth
            .iter()
            .map(|(s, rel, o)| {
                Ok(Fact {
                    subject: c(s)?,
                    relation: r(rel)?,
                    object: c(o)?,
                    when: now,
                    learned: now,
                    source: None,
                    certainty: 100,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(FixtureWorld {
            hero: c(&src.hero)?,
            now,
            chars,
            trust,
            truth,
            vars: src.vars.into_iter().collect(),
            flags: src.flags.into_iter().collect(),
            threat_pressure: 40,
            log: EngineLog::default(),
            pack,
        })
    }

    pub fn pack(&self) -> &Pack {
        &self.pack
    }

    pub fn set_pack(&mut self, pack: Arc<Pack>) {
        self.pack = pack;
    }

    pub fn id(&self, key: &str) -> Option<ConceptId> {
        self.pack.concept_by_key(key)
    }

    pub fn trust_of(&self, from: CharId, to: CharId) -> i32 {
        self.trust.get(&(from, to)).copied().unwrap_or(0)
    }

    pub fn set_trust(&mut self, from: CharId, to: CharId, v: i32) {
        self.trust.insert((from, to), v.clamp(-100, 100));
    }

    pub fn set_state(&mut self, who: CharId, key: &str, value: Option<&str>) {
        let ch = self.chars.entry(who).or_default();
        ch.snap.state.retain(|kv| kv.key != key);
        if let Some(v) = value {
            ch.snap.state.push(StateKv::new(key, v));
        }
    }

    pub fn advance_minutes(&mut self, m: u64) {
        self.now = self.now.plus_minutes(m);
    }

    /// Применить эффекты хода. Свои (Module) модуль уже учёл; движок берёт свои.
    pub fn apply(&mut self, effects: &[Effect]) {
        for e in effects {
            match e {
                Effect::TrustChanged {
                    from, to, delta, ..
                } => {
                    let v = self.trust_of(*from, *to) + delta;
                    self.set_trust(*from, *to, v);
                }
                Effect::SetVar { key, value } => {
                    self.vars.insert(key.clone(), *value);
                }
                Effect::HeroLearnedFact { fact } => self.log.hero_facts.push(*fact),
                Effect::Commitment { who, to, what, due } => {
                    self.log.commitments.push((*who, *to, *what, *due));
                }
                Effect::Urge(u) => self.log.urges.push(*u),
                Effect::CallForHelp { who } => self.log.calls_for_help.push(*who),
                Effect::CharLearned { .. }
                | Effect::HeroLearnedTopic { .. }
                | Effect::RumorStarted { .. }
                | Effect::PlotAdvanced { .. } => {}
            }
        }
    }

    /// Имя понятия в именительном падеже (для подписи реплик).
    pub fn name(&self, id: ConceptId) -> String {
        let c = self.pack.concept(id);
        match c.names.first() {
            Some(n) if n.attitude == pack::Attitude::Neutral => n.forms.nominative().to_string(),
            _ => {
                let mut s = c.name.nominative().to_string();
                if let Some(f) = s.get(..s.char_indices().nth(1).map_or(s.len(), |x| x.0)) {
                    s = f.to_uppercase() + &s[f.len()..];
                }
                s
            }
        }
    }

    /// Найти понятие по ключу или по слову («стражник», «Бран»).
    pub fn find(&self, word: &str) -> Option<ConceptId> {
        if let Some(c) = self.pack.concept_by_key(word) {
            return Some(c);
        }
        let w = word.to_lowercase().replace('ё', "е");
        let c = self.pack.parser.words.get(&w)?.first().copied();
        c.or_else(|| {
            self.pack
                .concepts
                .iter()
                .position(|c| c.key.ends_with(&format!(".{w}")))
                .map(|i| ConceptId(i as u32))
        })
    }
}

impl WorldView for FixtureWorld {
    fn facts(&self, q: &FactQuery, out: &mut Vec<Fact>) {
        out.extend(self.truth.iter().copied().filter(|f| {
            q.subject.is_none_or(|s| s == f.subject)
                && q.relation.is_none_or(|r| r == f.relation)
                && q.object.is_none_or(|o| o == f.object)
        }));
    }

    fn character(&self, id: CharId) -> CharacterSnapshot {
        self.chars
            .get(&id)
            .map(|c| c.snap.clone())
            .unwrap_or_default()
    }

    fn relation(&self, from: CharId, to: CharId) -> Relation {
        Relation {
            trust: self.trust_of(from, to),
            sympathy: 0,
        }
    }

    fn acquaintances(&self, id: CharId, out: &mut Vec<CharId>) {
        if let Some(c) = self.chars.get(&id) {
            out.extend(c.acquaintances.iter().copied());
        }
    }

    fn now(&self) -> GameTime {
        self.now
    }

    fn var(&self, key: &str) -> i32 {
        self.vars.get(key).copied().unwrap_or(0)
    }

    /// Игра вычисляет выражения сама (в ReyVec это Luau). Здесь — таблица
    /// ответов, голое имя (`guard.off_duty` — переменная не 0) и простейшее `ключ >= число`.
    fn flag(&self, expr: &str) -> bool {
        if let Some(v) = self.flags.get(expr) {
            return *v;
        }
        let p: Vec<&str> = expr.split_whitespace().collect();
        // Голое имя — флаг игры: истинно, если переменная не 0.
        if let [k] = p[..] {
            return self.var(k) != 0;
        }
        if let [k, op, n] = p[..]
            && let Ok(n) = n.parse::<i32>()
        {
            let v = self.var(k);
            return match op {
                "==" => v == n,
                "!=" => v != n,
                ">=" => v >= n,
                "<=" => v <= n,
                ">" => v > n,
                "<" => v < n,
                _ => false,
            };
        }
        false
    }

    fn threat(&self, _from: CharId, to: CharId) -> (u8, u8) {
        // Стражу защищают свои; остальных — только свидетели на улице.
        let guard = self.pack.concept_by_key("fantasy.guard");
        let protected = guard.is_some_and(|g| self.pack.concept(to).roles.contains(&g));
        (self.threat_pressure, if protected { 80 } else { 30 })
    }
}

// ---------------------------------------------------------------------------
// Сборка

/// Собрать пакет из папки содержимого (`content/layers.ron`).
pub fn build_content(content: &Path) -> Result<(Arc<Pack>, dlg_build::Report), String> {
    let dirs = dlg_build::layer_dirs(content)?;
    let b = dlg_build::build_from_dirs(&dirs);
    if !b.report.errors.is_empty() {
        return Err(b.report.errors.join("\n"));
    }
    // Пакет проходит через байты, как в игре: проверка формата заодно.
    let bytes = dlg_build::encode(&b.pack);
    let pack = dlg_build::decode(&bytes)?;
    Ok((Arc::new(pack), b.report))
}

/// Папка `content` рядом с корнем workspace (для тестов и консоли по умолчанию).
pub fn default_content() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/dialog/ru")
}

/// Готовый стенд: пакет, система и тестовый мир.
pub struct Bench {
    pub sys: DialogSystem,
    pub world: FixtureWorld,
    pub content: PathBuf,
}

impl Bench {
    pub fn new(content: &Path, seed: u64) -> Result<Bench, String> {
        let (pack, _) = build_content(content)?;
        let world = FixtureWorld::from_file(pack.clone(), &content.join("fixture.ron"))?;
        let mut sys = DialogSystem::from_pack(pack, seed);
        sys.set_hero(world.hero);
        Ok(Bench {
            sys,
            world,
            content: content.to_path_buf(),
        })
    }

    pub fn demo(seed: u64) -> Bench {
        Bench::new(&default_content(), seed).expect("демо-содержимое собирается")
    }

    pub fn id(&self, key: &str) -> CharId {
        self.world
            .id(key)
            .unwrap_or_else(|| panic!("нет понятия {key}"))
    }

    /// Начать разговор героя с персонажем.
    pub fn talk(&mut self, key: &str) -> (ConvId, Turn) {
        let who = self.id(key);
        let (c, t) = self
            .sys
            .begin(&self.world, who, self.world.hero, ConvMode::Spoken);
        self.world.apply(&t.effects);
        (c, t)
    }

    pub fn say(&mut self, conv: ConvId, text: &str) -> Turn {
        self.send(conv, PlayerInput::Text(text.to_string()))
    }

    pub fn send(&mut self, conv: ConvId, input: PlayerInput) -> Turn {
        let t = self.sys.input(&self.world, conv, input);
        self.world.apply(&t.effects);
        t
    }

    /// Прокрутить время: `hours` часов, по тику на каждый час.
    pub fn hours(&mut self, hours: u64) {
        for _ in 0..hours {
            self.world.advance_minutes(60);
            let fx = self.sys.tick(&self.world, 64);
            self.world.apply(&fx);
        }
    }

    pub fn set_trust(&mut self, key: &str, v: i32) {
        let who = self.id(key);
        let hero = self.world.hero;
        self.world.set_trust(who, hero, v);
    }

    pub fn fact(&self, s: &str, r: &str, o: &str) -> Fact {
        let p = self.world.pack();
        Fact {
            subject: p.concept_by_key(s).expect(s),
            relation: p.relation_by_key(r).expect(r),
            object: p.concept_by_key(o).expect(o),
            when: self.world.now,
            learned: self.world.now,
            source: None,
            certainty: 100,
        }
    }
}

/// Текст реплик хода одной строкой.
pub fn text(t: &Turn) -> String {
    t.lines
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Трассировка хода одной строкой (для проверок «почему»).
pub fn trace(t: &Turn) -> String {
    t.trace
        .as_ref()
        .map(|tr| {
            tr.entries
                .iter()
                .map(|(a, b)| format!("{a}: {b}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
