//! Ядро диалоговой системы.
//!
//! Неизменяемый пакет данных, изменяемое состояние и функции между ними.
//! Движок общается с ядром через [`WorldView`] (запросы о мире) и список
//! [`Effect`] (предложенные изменения). Мир меняет только игра.
//!
//! Один ход: контекст → разбор (шаг 2) → маршрут (шаг 3) → решение (шаг 4)
//! → фразы (шаг 5) → эффекты (шаг 6).

// Ядро детерминировано: дробная арифметика под запретом (решение 0027).
#![warn(clippy::float_arithmetic)]

pub mod decision;
pub mod parser;
pub mod realizer;
pub mod save;
pub mod state;

use std::collections::BTreeSet;
use std::sync::Arc;

use decision::{BeliefInput, BeliefOutcome, ReadyInput, Terms};
use dlg_lang::Language;
use dlg_types::pack::*;
use dlg_types::rng::{Pcg32, Stream};
use dlg_types::*;
use realizer::{Bind, Realizer};
use state::*;

/// Выбрать язык по коду пакета.
/// Результат проверки одного правила на примере.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleCheck {
    pub key: String,
    pub layer: u8,
    pub specificity: usize,
    pub passed: bool,
    /// Условие и его результат.
    pub conds: Vec<(String, bool)>,
}

pub fn language_for(code: &str) -> Box<dyn Language> {
    match code {
        "en" => Box::new(dlg_lang_en::English),
        _ => Box::new(dlg_lang_ru::Russian),
    }
}

/// Контекст хода: всё, что ядро прочитало у движка один раз за ход.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub speaker: CharId,
    pub listener: CharId,
    pub snap: CharacterSnapshot,
    pub roles: Vec<ConceptId>,
    pub trust: i32,
    pub mood: i32,
    pub urgency: u8,
    pub openness: u8,
    pub now: GameTime,
}

/// Реплика в сборке: части текста одного говорящего и его скрытые метки.
#[derive(Default)]
struct Draft {
    parts: Vec<String>,
    kind: Option<String>,
    marks: LineMarks,
}

/// Сборка хода.
struct TurnBuild {
    speaker: CharId,
    draft: Draft,
    lines: Vec<Line>,
    effects: Vec<Effect>,
    trace: Option<Trace>,
    ended: bool,
    rng: Pcg32,
}

impl TurnBuild {
    fn note(&mut self, section: &str, text: impl Into<String>) {
        if let Some(t) = &mut self.trace {
            t.push(section, text);
        }
    }
}

pub struct DialogSystem {
    pack: Arc<Pack>,
    lang: Box<dyn Language>,
    state: DialogState,
    /// Собирать трассировку (консоль, отладка). В игре выключено и ничего не стоит.
    pub trace: bool,
    /// Заметки о событиях вне хода (подмена пакета и т. п.) для консоли и журнала.
    pub last_notes: Vec<String>,
    /// Пакет, ждущий подмены на границе хода.
    queued: Option<Arc<Pack>>,
}

impl DialogSystem {
    /// Загрузить пакет из байтов `.dlgpack`.
    pub fn load(bytes: &[u8], seed: u64) -> Result<DialogSystem, String> {
        let pack = decode(bytes)?;
        Ok(Self::from_pack(Arc::new(pack), seed))
    }

    pub fn from_pack(pack: Arc<Pack>, seed: u64) -> DialogSystem {
        let lang = language_for(&pack.lang);
        let state = DialogState::new(&pack, seed);
        DialogSystem {
            pack,
            lang,
            state,
            trace: false,
            last_notes: Vec::new(),
            queued: None,
        }
    }

    pub fn pack(&self) -> &Pack {
        &self.pack
    }

    pub fn state(&self) -> &DialogState {
        &self.state
    }

    pub fn language(&self) -> &dyn Language {
        self.lang.as_ref()
    }

    /// Заменить пакет (горячая перезагрузка на границе хода). Состояние переносится
    /// через сохранение, чтобы идентификаторы пересчитались по именам.
    pub fn swap_pack(&mut self, pack: Arc<Pack>) -> Result<(), String> {
        let bytes = self.save();
        let mut next = DialogSystem::from_pack(pack, self.state.seed);
        next.trace = self.trace;
        let report = next.restore(&bytes)?;
        for d in &report.dropped {
            next.last_notes.push(format!("подмена пакета: {d}"));
        }
        *self = next;
        Ok(())
    }

    /// Кто в игре герой: ему адресуются побуждения и он подслушивает разговоры NPC.
    pub fn set_hero(&mut self, id: CharId) {
        self.state.hero_id_set(id);
    }

    /// Поставить новый пакет в очередь: подменится на границе хода (в начале
    /// следующего `begin`, `input` или `tick`), а не посреди фразы. Так редактор
    /// может пересобирать содержимое из другого потока.
    pub fn queue_pack(&mut self, pack: Arc<Pack>) {
        self.queued = Some(pack);
    }

    fn apply_queued_pack(&mut self) {
        if let Some(p) = self.queued.take() {
            match self.swap_pack(p) {
                Ok(()) => self
                    .last_notes
                    .push("пакет подменён на границе хода".into()),
                Err(e) => self
                    .last_notes
                    .push(format!("подмена пакета не удалась: {e}")),
            }
        }
    }

    /// Герою заранее известные темы (стартовые знания игры).
    pub fn hero_knows(&mut self, topic: ConceptId) {
        self.state.hero.topics.insert(topic);
    }

    // -----------------------------------------------------------------------
    // Шаг 1: начало разговора

    pub fn begin(
        &mut self,
        world: &dyn WorldView,
        speaker: CharId,
        listener: CharId,
        mode: ConvMode,
    ) -> (ConvId, Turn) {
        self.apply_queued_pack();
        let now = world.now();
        let snap = world.character(speaker);
        let pack = self.pack.clone();
        self.state.persona_mut(&pack, speaker, snap.settlement, now);
        let id = ConvId(self.state.next_conv);
        self.state.next_conv += 1;
        self.state.convs.insert(
            id,
            Conversation {
                id,
                speaker,
                listener,
                mode,
                stack: vec![StackItem::Free],
                last_subject: None,
                last_place: None,
                said: Vec::new(),
                said_facts: BTreeSet::new(),
                used_rules: Vec::new(),
                turn: 0,
                eventful: false,
                ended: false,
                started: now,
            },
        );
        let ctx = self.collect(world, speaker, listener);
        let mut tb = self.turn_build(id, 0, speaker);
        tb.note(
            "контекст",
            format!(
                "доверие {}, настроение {:+}, срочность {}, откровенность {}",
                ctx.trust, ctx.mood, ctx.urgency, ctx.openness
            ),
        );
        if ctx.urgency >= 2 {
            self.phrase(&mut tb, id, &ctx, "busy_end", Bind::new(speaker, listener));
            tb.ended = true;
            return (id, self.finish(world, id, &ctx, tb));
        }
        // Приветствие: правила (авторские приветствия) или системная фраза.
        let greet = Frame {
            act: Some(Act::Greet),
            ..Frame::empty(FrameSource::Npc)
        };
        let talks = self.memory(speaker, listener).map_or(0, |m| m.talks);
        if let Some(rule) = self.select_rule(world, id, &ctx, &greet, &mut tb) {
            self.run_rule(world, id, &ctx, &greet, rule, &mut tb);
        } else {
            let kind = if talks > 0 { "greet_again" } else { "greet" };
            self.phrase(&mut tb, id, &ctx, kind, Bind::new(speaker, listener));
        }
        // Новости по темам, которыми игрок интересовался раньше.
        self.news(id, &ctx, &mut tb);
        // Активная сцена.
        self.maybe_start_scene(world, id, &ctx, &mut tb);
        let turn = self.finish(world, id, &ctx, tb);
        (id, turn)
    }

    // -----------------------------------------------------------------------
    // Шаги 2–6

    pub fn input(&mut self, world: &dyn WorldView, conv: ConvId, input: PlayerInput) -> Turn {
        self.apply_queued_pack();
        let Some(c) = self.state.convs.get_mut(&conv) else {
            return Turn {
                ended: true,
                ..Default::default()
            };
        };
        if c.ended {
            return Turn {
                ended: true,
                ..Default::default()
            };
        }
        c.turn += 1;
        let (speaker, listener, turn_no) = (c.speaker, c.listener, c.turn);
        let ctx = self.collect(world, speaker, listener);
        let mut tb = self.turn_build(conv, u64::from(turn_no), speaker);
        tb.note(
            "контекст",
            format!(
                "доверие {}, настроение {:+}, срочность {}, откровенность {}",
                ctx.trust, ctx.mood, ctx.urgency, ctx.openness
            ),
        );
        if ctx.urgency >= 2 {
            self.phrase(
                &mut tb,
                conv,
                &ctx,
                "busy_end",
                Bind::new(speaker, listener),
            );
            tb.ended = true;
            return self.finish(world, conv, &ctx, tb);
        }
        // Шаг 2: ввод → фрейм.
        let mut text_input = None;
        let frame = match input {
            PlayerInput::Bye => Frame {
                act: Some(Act::Farewell),
                ..Frame::empty(FrameSource::Text)
            },
            PlayerInput::Topic(t) => Frame::topic(t),
            PlayerInput::Choice(ch) => Frame {
                confidence: 100,
                ..Frame::empty(FrameSource::Choice(ch))
            },
            PlayerInput::Frame(f) => f,
            PlayerInput::Text(s) => {
                let c = &self.state.convs[&conv];
                let pctx = parser::ParseCtx {
                    last_subject: c.last_subject,
                    last_place: c.last_place,
                    addressee: Some(c.speaker),
                    max_chars: self.pack.params.max_input_chars,
                };
                let p = parser::parse(&self.pack, self.lang.as_ref(), &s, &pctx);
                tb.note(
                    "разбор",
                    format!(
                        "понято: [{}], не понято: [{}]{}",
                        p.recognized.join(", "),
                        p.unknown.join(", "),
                        if p.fixed.is_empty() {
                            String::new()
                        } else {
                            format!(
                                ", опечатки: {}",
                                p.fixed
                                    .iter()
                                    .map(|(a, b)| format!("{a}→{b}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        }
                    ),
                );
                if p.several {
                    self.phrase(
                        &mut tb,
                        conv,
                        &ctx,
                        "one_at_a_time",
                        Bind::new(speaker, listener),
                    );
                }
                if !p.unknown.is_empty()
                    && (p.frame.act.is_none() || p.concepts.is_empty() || p.frame.confidence < 50)
                {
                    self.state.unrecognized.push(Unrecognized {
                        text: s.clone(),
                        speaker,
                        partial: p.recognized.join(" "),
                    });
                    if self.state.unrecognized.len() > 200 {
                        self.state.unrecognized.remove(0);
                    }
                }
                text_input = Some(self.lang.normalize(&s));
                p.frame
            }
        };
        tb.note("фрейм", self.show_frame(&frame));
        if let Some(s) = frame.subject {
            let pack = self.pack.clone();
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.last_subject = Some(s);
                if pack.concept(s).kind == ConceptKind::Place {
                    c.last_place = Some(s);
                }
            }
            if let Some(m) = self.memory_mut(speaker, listener) {
                m.topics.insert(s);
            }
        }
        // Акт игрока двигает микросюжет.
        if let Some(act) = frame.act {
            self.plot_player_act(world, speaker, listener, act, frame.subject, &mut tb);
        }
        // Шаг 3: маршрут.
        self.route(world, conv, &ctx, &frame, text_input.as_deref(), &mut tb);
        self.finish(world, conv, &ctx, tb)
    }

    fn turn_build(&self, conv: ConvId, turn: u64, speaker: CharId) -> TurnBuild {
        TurnBuild {
            speaker,
            draft: Draft::default(),
            lines: Vec::new(),
            effects: Vec::new(),
            trace: self.trace.then(Trace::default),
            ended: false,
            rng: Pcg32::for_turn(self.state.seed, u64::from(conv.0), turn, Stream::Template),
        }
    }

    /// Собрать контекст хода.
    pub fn collect(&self, world: &dyn WorldView, speaker: CharId, listener: CharId) -> Ctx {
        let snap = world.character(speaker);
        let mut roles = snap.roles.clone();
        for r in &self.pack.concept(speaker).roles {
            if !roles.contains(r) {
                roles.push(*r);
            }
        }
        let trust = world.relation(speaker, listener).trust;
        let p = &self.pack.params;
        let mut mood = 0;
        let mut urgency = 0;
        for kv in &snap.state {
            for (k, v, m) in &p.mood {
                if *k == kv.key && *v == kv.value {
                    mood += m;
                }
            }
            for (k, v, u) in &p.urgency {
                if *k == kv.key && *v == kv.value {
                    urgency = urgency.max(*u);
                }
            }
        }
        let mood = mood.clamp(-20, 20);
        Ctx {
            speaker,
            listener,
            openness: decision::openness(trust, p),
            snap,
            roles,
            trust,
            mood,
            urgency,
            now: world.now(),
        }
    }

    fn memory(&self, who: CharId, of: CharId) -> Option<&Memory> {
        self.state.personas.get(&who)?.memory.get(&of)
    }

    fn memory_mut(&mut self, who: CharId, of: CharId) -> Option<&mut Memory> {
        Some(
            self.state
                .personas
                .get_mut(&who)?
                .memory
                .entry(of)
                .or_default(),
        )
    }

    fn show_frame(&self, f: &Frame) -> String {
        let name = |c: Option<ConceptId>| {
            c.map_or("—".to_string(), |c| self.pack.concept(c).key.clone())
        };
        format!(
            "акт {}, предмет {}, отношение {}, объект {}, время {:?}, источник {:?}, уверенность {}",
            f.act.map_or("—", |a| a.name_ru()),
            name(f.subject),
            f.relation
                .map_or("—".to_string(), |r| self.pack.relation(r).key.clone()),
            name(f.object),
            f.time,
            f.source,
            f.confidence
        )
    }

    // -----------------------------------------------------------------------
    // Шаг 3: менеджер разговора

    fn route(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        text: Option<&str>,
        tb: &mut TurnBuild,
    ) {
        let top = self.state.convs[&conv].stack.last().copied();
        if frame.act == Some(Act::Farewell) {
            self.farewell(world, conv, ctx, frame, tb);
            return;
        }
        if let Some(StackItem::Scene { scene, node }) = top {
            let pack = self.pack.clone();
            let sc = &pack.scenes[scene.index()];
            let nd = &sc.nodes[node as usize];
            // 1. Вариант сцены.
            if let Some(choice) = self.match_choice(world, ctx, nd, frame, text) {
                tb.note(
                    "маршрут",
                    format!("сцена {}: вариант «{}»", sc.key, choice.label),
                );
                self.apply_choice(world, conv, ctx, scene, choice, tb);
                return;
            }
            // 2. Особая тема узла.
            if let Some(subj) = frame.subject
                && let Some((_, ts)) = nd.topics.iter().find(|(t, _)| *t == subj)
            {
                tb.note("маршрут", format!("сцена {}: особая тема узла", sc.key));
                let b = Bind::new(ctx.speaker, ctx.listener).s(subj);
                self.say_one(tb, conv, ctx, ts, b);
                return;
            }
            // 3. Запрет прерывания.
            let closed = frame.subject.is_some_and(|s| nd.closed.contains(&s));
            if !nd.interruptible || closed {
                tb.note("маршрут", format!("сцена {}: перебивать нельзя", sc.key));
                self.phrase(
                    tb,
                    conv,
                    ctx,
                    "back_to_business",
                    Bind::new(ctx.speaker, ctx.listener),
                );
                return;
            }
            // 4. Побочный вопрос: на стек, ответ правилами, снять, связка возврата.
            tb.note("маршрут", format!("сцена {}: побочный вопрос", sc.key));
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.stack.push(StackItem::Free);
            }
            self.answer_by_rules(world, conv, ctx, frame, tb);
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.stack.pop();
            }
            if !tb.ended {
                self.phrase(
                    tb,
                    conv,
                    ctx,
                    "return_link",
                    Bind::new(ctx.speaker, ctx.listener),
                );
            }
            return;
        }
        self.answer_by_rules(world, conv, ctx, frame, tb);
        if !tb.ended {
            self.maybe_start_scene(world, conv, ctx, tb);
        }
    }

    fn match_choice<'p>(
        &self,
        world: &dyn WorldView,
        ctx: &Ctx,
        node: &'p SceneNode,
        frame: &Frame,
        text: Option<&str>,
    ) -> Option<&'p Choice> {
        let available = |c: &&Choice| c.conds.iter().all(|x| self.cond_ok(world, ctx, x, None));
        if let FrameSource::Choice(id) = frame.source {
            return node.choices.iter().filter(available).find(|c| c.id == id);
        }
        if let Some(t) = text {
            let words: Vec<&str> = t.split(' ').collect();
            if let Some(c) = node.choices.iter().filter(available).find(|c| {
                c.keywords.iter().any(|k| {
                    words.contains(&k.as_str()) || (k.contains(' ') && t.contains(k.as_str()))
                })
            }) {
                return Some(c);
            }
        }
        node.choices.iter().filter(available).find(|c| {
            c.frames.iter().any(|m| {
                m.act.is_some_and(|a| Some(a) == frame.act)
                    && m.subject.is_none_or(|s| Some(s) == frame.subject)
            })
        })
    }

    fn apply_choice(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        scene: SceneId,
        choice: &Choice,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let b = Bind::new(ctx.speaker, ctx.listener);
        self.say_one(tb, conv, ctx, &choice.reply, b);
        self.apply_effects(world, conv, ctx, &choice.effects, tb);
        let sc = &pack.scenes[scene.index()];
        match choice.next {
            Some(n) => {
                if let Some(c) = self.state.convs.get_mut(&conv)
                    && let Some(top) = c.stack.last_mut()
                {
                    *top = StackItem::Scene { scene, node: n };
                }
                let nd = &sc.nodes[n as usize];
                self.say_all(tb, conv, ctx, &nd.lines, b);
                self.apply_effects(world, conv, ctx, &nd.effects, tb);
            }
            None => {
                if let Some(c) = self.state.convs.get_mut(&conv) {
                    c.stack.pop();
                    if c.stack.is_empty() {
                        c.stack.push(StackItem::Free);
                    }
                }
                if let Some(v) = &sc.done_var {
                    tb.effects.push(Effect::SetVar {
                        key: v.clone(),
                        value: 1,
                    });
                }
                tb.note("маршрут", format!("сцена {} завершена", sc.key));
            }
        }
    }

    fn maybe_start_scene(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let in_stack: Vec<SceneId> = self.state.convs[&conv]
            .stack
            .iter()
            .filter_map(|s| match s {
                StackItem::Scene { scene, .. } => Some(*scene),
                StackItem::Free => None,
            })
            .collect();
        for (i, sc) in pack.scenes.iter().enumerate() {
            let id = SceneId(i as u32);
            if sc.speaker != ctx.speaker || in_stack.contains(&id) {
                continue;
            }
            if sc.done_var.as_ref().is_some_and(|v| world.var(v) != 0) {
                continue;
            }
            if !sc.conds.iter().all(|c| self.cond_ok(world, ctx, c, None)) {
                continue;
            }
            tb.note("сцена", format!("начата сцена {}", sc.key));
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.stack.push(StackItem::Scene {
                    scene: id,
                    node: sc.start,
                });
            }
            let nd = &sc.nodes[sc.start as usize];
            let b = Bind::new(ctx.speaker, ctx.listener);
            self.say_all(tb, conv, ctx, &nd.lines, b);
            self.apply_effects(world, conv, ctx, &nd.effects, tb);
            break;
        }
    }

    // -----------------------------------------------------------------------
    // Выбор правила

    fn cond_ok(
        &self,
        world: &dyn WorldView,
        ctx: &Ctx,
        c: &Cond,
        subject: Option<ConceptId>,
    ) -> bool {
        match c {
            Cond::Speaker(s) => *s == ctx.speaker,
            Cond::Role(r) => ctx.roles.contains(r),
            Cond::Subject(s) => subject == Some(*s),
            Cond::SubjectKind(k) => subject.is_some_and(|s| self.pack.concept(s).kind == *k),
            Cond::SubjectLinked(rel) => {
                let Some(s) = subject else { return false };
                let mut known = Vec::new();
                self.state.known_facts(&self.pack, ctx.speaker, &mut known);
                if known
                    .iter()
                    .any(|f| f.subject == ctx.speaker && f.relation == *rel && f.object == s)
                {
                    return true;
                }
                let mut truth = Vec::new();
                world.facts(
                    &FactQuery {
                        subject: Some(ctx.speaker),
                        relation: Some(*rel),
                        object: Some(s),
                    },
                    &mut truth,
                );
                !truth.is_empty()
            }
            Cond::State { key, value } => ctx.snap.state(key) == Some(value.as_str()),
            Cond::Var { key, cmp, value } => cmp.test(world.var(key), *value),
            Cond::Trust { cmp, value } => cmp.test(ctx.trust, *value),
            Cond::Openness(l) => ctx.openness >= *l,
            Cond::PlotStage { plot, stage } => self
                .state
                .personas
                .get(&ctx.speaker)
                .and_then(|p| p.plot)
                .is_some_and(|ps| ps.plot == *plot && ps.stage == *stage),
            Cond::HeroKnows(t) => self.state.hero.topics.contains(t),
            Cond::Flag(e) => world.flag(e),
            Cond::Not(c) => !self.cond_ok(world, ctx, c, subject),
            Cond::Outcome(_) => true,
        }
    }

    /// Проверка правил на примере (для редактора): разобрать фразу и показать
    /// каждое правило-кандидат с результатом каждого условия. Состояние не меняется.
    pub fn explain_rules(
        &self,
        world: &dyn WorldView,
        speaker: CharId,
        listener: CharId,
        text: &str,
    ) -> (Frame, Vec<RuleCheck>) {
        let pctx = parser::ParseCtx {
            last_subject: None,
            last_place: None,
            addressee: Some(speaker),
            max_chars: self.pack.params.max_input_chars,
        };
        let frame = parser::parse(&self.pack, self.lang.as_ref(), text, &pctx).frame;
        let ctx = self.collect(world, speaker, listener);
        let Some(act) = frame.act else {
            return (frame, Vec::new());
        };
        let mut cands: Vec<RuleId> = Vec::new();
        if frame.relation.is_some()
            && let Some(l) = self.pack.rule_index.get(&(act, frame.relation))
        {
            cands.extend(l);
        }
        if let Some(l) = self.pack.rule_index.get(&(act, None)) {
            cands.extend(l);
        }
        let rules = &self.pack.rules;
        cands.sort_by(|a, b| {
            let (ra, rb) = (&rules[a.index()], &rules[b.index()]);
            rb.specificity()
                .cmp(&ra.specificity())
                .then(rb.layer.cmp(&ra.layer))
                .then(a.cmp(b))
        });
        let checks = cands
            .iter()
            .map(|id| {
                let r = &rules[id.index()];
                let conds: Vec<(String, bool)> = r
                    .conds
                    .iter()
                    .map(|c| {
                        (
                            self.show_cond(c),
                            self.cond_ok(world, &ctx, c, frame.subject),
                        )
                    })
                    .collect();
                RuleCheck {
                    key: r.key.clone(),
                    layer: r.layer,
                    specificity: r.specificity(),
                    passed: conds.iter().all(|(_, ok)| *ok),
                    conds,
                }
            })
            .collect();
        (frame, checks)
    }

    /// Условие правила по-человечески: «роль fantasy.guard», «доверие ≥ 20».
    pub fn show_cond(&self, c: &Cond) -> String {
        let k = |id: ConceptId| self.pack.concept(id).key.clone();
        match c {
            Cond::Speaker(s) => format!("говорит {}", k(*s)),
            Cond::Role(r) => format!("роль {}", k(*r)),
            Cond::Subject(s) => format!("предмет {}", k(*s)),
            Cond::SubjectKind(kind) => format!("предмет вида {kind:?}"),
            Cond::SubjectLinked(r) => {
                format!("говорящий {} предмет", self.pack.relation(*r).key)
            }
            Cond::State { key, value } => format!("состояние {key} = {value}"),
            Cond::Var { key, cmp, value } => format!("переменная {key} {cmp:?} {value}"),
            Cond::Trust { cmp, value } => format!("доверие {cmp:?} {value}"),
            Cond::Openness(l) => format!("откровенность ≥ {l}"),
            Cond::PlotStage { plot, stage } => {
                let pl = &self.pack.plots[plot.index()];
                format!(
                    "микросюжет {} на стадии {}",
                    pl.key,
                    pl.stages
                        .get(usize::from(*stage))
                        .map_or("?", |s| s.key.as_str())
                )
            }
            Cond::HeroKnows(t) => format!("герой знает тему {}", k(*t)),
            Cond::Flag(e) => format!("условие игры «{e}»"),
            Cond::Not(c) => format!("НЕ ({})", self.show_cond(c)),
            Cond::Outcome(o) => format!("исход {o:?}"),
        }
    }

    fn select_rule(
        &self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) -> Option<RuleId> {
        let act = frame.act?;
        let mut cands: Vec<RuleId> = Vec::new();
        if frame.relation.is_some()
            && let Some(l) = self.pack.rule_index.get(&(act, frame.relation))
        {
            cands.extend(l);
        }
        if let Some(l) = self.pack.rule_index.get(&(act, None)) {
            cands.extend(l);
        }
        let rules = &self.pack.rules;
        cands.sort_by(|a, b| {
            let (ra, rb) = (&rules[a.index()], &rules[b.index()]);
            rb.specificity()
                .cmp(&ra.specificity())
                .then(rb.layer.cmp(&ra.layer))
                .then(a.cmp(b))
        });
        let mut passing = Vec::new();
        for id in &cands {
            let r = &rules[id.index()];
            let ok = r
                .conds
                .iter()
                .all(|c| self.cond_ok(world, ctx, c, frame.subject));
            tb.note(
                "правила",
                format!(
                    "{} {} (условий {}, слой {})",
                    if ok { "✓" } else { "·" },
                    r.key,
                    r.specificity(),
                    r.layer
                ),
            );
            if ok {
                passing.push(*id);
            }
        }
        let first = *passing.first()?;
        let fr = &rules[first.index()];
        let ties: Vec<RuleId> = passing
            .iter()
            .copied()
            .filter(|id| {
                let r = &rules[id.index()];
                r.specificity() == fr.specificity() && r.layer == fr.layer
            })
            .collect();
        let chosen = if ties.len() == 1 {
            first
        } else {
            // Взвешенный случай по зерну без недавно использованных правил.
            let used = &self.state.convs[&conv].used_rules;
            let fresh: Vec<RuleId> = ties
                .iter()
                .copied()
                .filter(|r| !used.iter().rev().take(3).any(|u| u == r))
                .collect();
            let pool = if fresh.is_empty() { ties } else { fresh };
            let weights: Vec<u32> = pool
                .iter()
                .map(|r| u32::from(rules[r.index()].weight))
                .collect();
            let mut rng = Pcg32::for_turn(
                self.state.seed,
                u64::from(conv.0),
                u64::from(self.state.convs[&conv].turn),
                Stream::RuleTie,
            );
            pool[rng.weighted(&weights).unwrap_or(0)]
        };
        tb.note(
            "правила",
            format!("победитель: {}", rules[chosen.index()].key),
        );
        Some(chosen)
    }

    fn answer_by_rules(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        if frame.act.is_none() {
            tb.note("решение", "акт не распознан: переспросить");
            self.phrase(
                tb,
                conv,
                ctx,
                "clarify",
                Bind::new(ctx.speaker, ctx.listener),
            );
            return;
        }
        match self.select_rule(world, conv, ctx, frame, tb) {
            Some(rule) => self.run_rule(world, conv, ctx, frame, rule, tb),
            None => {
                tb.note("решение", "ни одно правило не подошло: запасной ответ");
                let b = Bind::new(ctx.speaker, ctx.listener).x(frame.subject);
                self.phrase(tb, conv, ctx, "fallback", b);
            }
        }
    }

    fn run_rule(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        rule: RuleId,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let r = &pack.rules[rule.index()];
        if let Some(c) = self.state.convs.get_mut(&conv) {
            c.used_rules.push(rule);
            if c.used_rules.len() > 16 {
                c.used_rules.remove(0);
            }
        }
        match &r.action {
            RuleAction::Answer => self.decide(world, conv, ctx, frame, tb),
            RuleAction::Say { templates, answer } => {
                let mut b = Bind::new(ctx.speaker, ctx.listener);
                b.s = frame.subject;
                b.o = frame.object;
                self.say_one(tb, conv, ctx, templates, b);
                if *answer {
                    self.decide(world, conv, ctx, frame, tb);
                }
            }
            RuleAction::Greet => {
                let talks = self
                    .memory(ctx.speaker, ctx.listener)
                    .map_or(0, |m| m.talks);
                let kind = if talks > 0 { "greet_again" } else { "greet" };
                self.phrase(tb, conv, ctx, kind, Bind::new(ctx.speaker, ctx.listener));
            }
            RuleAction::Farewell => self.farewell(world, conv, ctx, frame, tb),
        }
        self.apply_effects(world, conv, ctx, &r.effects, tb);
    }

    // -----------------------------------------------------------------------
    // Шаг 4: решение персонажа

    fn decide(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        match frame.act {
            Some(Act::Ask) => self.ask(world, conv, ctx, frame, false, tb),
            Some(Act::Tell) => self.tell(world, conv, ctx, frame, tb),
            Some(Act::Request) => self.request(conv, ctx, frame, tb),
            Some(Act::Offer) => self.offer(world, conv, ctx, frame, tb),
            Some(Act::Threaten) => self.threaten(world, conv, ctx, frame, tb),
            Some(Act::Promise) => self.promise(conv, ctx, frame, tb),
            Some(Act::Greet) => {
                self.phrase(tb, conv, ctx, "greet", Bind::new(ctx.speaker, ctx.listener));
            }
            Some(Act::Farewell) => self.farewell(world, conv, ctx, frame, tb),
            None => {
                self.phrase(
                    tb,
                    conv,
                    ctx,
                    "clarify",
                    Bind::new(ctx.speaker, ctx.listener),
                );
            }
        }
    }

    fn closeness(&self, ctx: &Ctx, f: &Fact) -> i32 {
        let p = &self.pack.params;
        let settlement = self
            .state
            .personas
            .get(&ctx.speaker)
            .and_then(|x| x.settlement)
            .or(ctx.snap.settlement);
        let v = if f.subject == ctx.speaker {
            p.closeness_self
        } else if ctx.snap.close.contains(&f.subject) {
            p.closeness_close
        } else if settlement.is_some_and(|s| f.object == s || f.subject == s)
            // Люди из прототипа живут рядом: считаем их «своим поселением».
            || self.pack.concept(f.subject).kind == ConceptKind::Person
        {
            p.closeness_settlement
        } else {
            p.closeness_far
        };
        i32::from(v)
    }

    fn significance(
        &self,
        ctx: &Ctx,
        f: &Fact,
        told: &BTreeSet<(ConceptId, RelationId, ConceptId)>,
    ) -> i32 {
        let p = &self.pack.params;
        let fresh = decision::freshness(ctx.now.days_since(f.when), p.freshness_halflife_days);
        let importance = i32::from(self.pack.relation(f.relation).importance);
        let novelty = if told.contains(&(f.subject, f.relation, f.object)) {
            0
        } else {
            100
        };
        decision::significance(fresh.max(5), importance, self.closeness(ctx, f), novelty)
    }

    /// Спросить: знает ли он это; хочет ли сказать.
    fn ask(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        forced: bool,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let p = &pack.params;
        let me = ctx.speaker;
        let you = ctx.listener;
        if frame.subject.is_none()
            && let (Some(o), Some(r)) = (frame.object, frame.relation)
        {
            self.ask_reverse(conv, ctx, o, r, tb);
            return;
        }
        let Some(subject) = frame.subject else {
            tb.note("решение", "предмета нет: переспросить");
            self.phrase(tb, conv, ctx, "clarify", Bind::new(me, you));
            return;
        };
        let concept = pack.concept(subject);
        // Врата интеллекта: навык перебивает врата в своей области.
        let rel_def = frame.relation.map(|r| pack.relation(r));
        let required = concept.gate.max(rel_def.map_or(Gate::All, |r| r.gate));
        let domain = rel_def.and_then(|r| r.domain).or(concept.domain);
        let score = domain.map_or(ctx.snap.traits.intelligence, |d| {
            ctx.snap.traits.intelligence.max(ctx.snap.skill(d))
        });
        if !decision::gate_open(required, score, p) {
            tb.note(
                "врата",
                format!("нужно {required:?}, показатель {score}: закрыто"),
            );
            // Отсылка к знакомому с высоким навыком в этой области.
            let mut acq = Vec::new();
            world.acquaintances(me, &mut acq);
            let expert = domain.and_then(|d| {
                acq.iter()
                    .copied()
                    .filter(|a| decision::gate_open(required, world.character(*a).skill(d), p))
                    .max_by_key(|a| (world.character(*a).skill(d), std::cmp::Reverse(*a)))
            });
            match expert {
                Some(x) => {
                    self.phrase(
                        tb,
                        conv,
                        ctx,
                        "ask_someone",
                        Bind::new(me, you).s(subject).x(Some(x)),
                    );
                    self.hero_topic(x, tb);
                }
                None => {
                    self.phrase(
                        tb,
                        conv,
                        ctx,
                        "not_my_business",
                        Bind::new(me, you).s(subject),
                    );
                }
            }
            return;
        }
        let mut known = Vec::new();
        self.state.known_facts(&pack, me, &mut known);
        let persona = self.state.personas.get(&me);
        let secret = pack.persona(me).and_then(|d| d.secret.clone());
        let told = persona
            .and_then(|x| x.memory.get(&you))
            .map(|m| m.told.clone())
            .unwrap_or_default();
        let mut facts: Vec<Fact> = known
            .iter()
            .copied()
            .filter(|f| f.subject == subject && frame.relation.is_none_or(|r| f.relation == r))
            .collect();
        // Тайна исключается, пока откровенность ниже 3, если не спросили прямо о ней.
        let is_secret = |f: &Fact| secret.as_ref().is_some_and(|s| s.fact.key() == f.key());
        // Уже солгал этому собеседнику об этом предмете — держится своей версии
        // и на общий вопрос («а что амулет?»).
        let lied_before = persona.is_some_and(|x| {
            x.lies.iter().any(|l| {
                l.to == you
                    && l.truth.subject == subject
                    && frame.relation.is_none_or(|r| r == l.truth.relation)
            })
        });
        let asked_secret = facts.iter().any(is_secret) && (frame.relation.is_some() || lied_before);
        if frame.relation.is_none() && ctx.openness < 3 && !lied_before {
            facts.retain(|f| !is_secret(f));
        }
        if facts.is_empty() {
            tb.note("решение", "персонаж этого не знает");
            if frame.relation.is_some() && known.iter().any(|f| f.subject == subject) {
                self.phrase(
                    tb,
                    conv,
                    ctx,
                    "dont_know_that",
                    Bind::new(me, you).s(subject),
                );
            } else {
                self.phrase(tb, conv, ctx, "dont_know", Bind::new(me, you).s(subject));
            }
            self.additions(world, conv, ctx, subject, tb);
            return;
        }
        // Отбор фактов по значимости.
        facts.sort_by(|a, b| {
            self.significance(ctx, b, &told)
                .cmp(&self.significance(ctx, a, &told))
                .then(b.when.cmp(&a.when))
                .then(a.cmp(b))
        });
        let limit = match decision::gate_level(ctx.snap.traits.intelligence, p) {
            Gate::All => 1,
            Gate::Middle => 2,
            Gate::High => usize::from(p.max_facts),
        };
        let limit = if frame.relation.is_some() { 1 } else { limit };
        facts.truncate(limit.max(1));
        for f in &facts {
            tb.note(
                "факты",
                format!(
                    "{} {} {} (значимость {})",
                    pack.concept(f.subject).key,
                    pack.relation(f.relation).key,
                    pack.concept(f.object).key,
                    self.significance(ctx, f, &told)
                ),
            );
        }
        let touches_secret = facts.iter().any(is_secret);
        let risk = facts
            .iter()
            .map(|f| i32::from(pack.relation(f.relation).risk))
            .max()
            .unwrap_or(0);
        let input = ReadyInput {
            trust: ctx.trust,
            benefit: 0,
            risk,
            cost: 0,
            secret_cost: if touches_secret && ctx.openness < 3 {
                50
            } else {
                0
            },
            mood: ctx.mood,
        };
        let (ready, terms) = decision::readiness(input, &ctx.snap.traits);
        let mut out = decision::outcome(ready, p);
        if forced {
            out = Outcome::Answer;
        }
        if ctx.urgency == 1 && out == Outcome::Answer && facts.len() > 1 {
            facts.truncate(1);
        }
        tb.note(
            "решение",
            format!("готовность {ready} = {} → {out:?}", terms.show()),
        );
        // Ложь вместо уклонения: тайна и честность ниже порога.
        let wants_lie = touches_secret
            && ctx.openness < 3
            && ctx.snap.traits.honesty < p.lie_honesty_below
            && (asked_secret || out != Outcome::Answer);
        if wants_lie {
            let truth = *facts
                .iter()
                .find(|f| is_secret(f))
                .expect("тайна среди фактов");
            // Держится своей версии.
            let earlier = self
                .state
                .personas
                .get(&me)
                .and_then(|x| x.lies.iter().find(|l| l.truth.key() == truth.key()))
                .map(|l| l.said);
            let said = earlier.or(secret.as_ref().and_then(|s| s.cover));
            if let Some(said) = said {
                tb.note("решение", "намеренная ложь: тайна, честность низкая");
                let fake = Fact {
                    object: said,
                    ..truth
                };
                self.say_fact(tb, conv, ctx, &fake, false);
                tb.draft.marks.lie = Some(truth);
                if let Some(c) = self.state.convs.get_mut(&conv) {
                    c.eventful = true;
                }
                if let Some(per) = self.state.personas.get_mut(&me)
                    && !per
                        .lies
                        .iter()
                        .any(|l| l.to == you && l.truth.key() == truth.key())
                {
                    per.lies.push(Lie {
                        to: you,
                        truth,
                        said,
                    });
                }
                let heard = Fact {
                    source: Some(me),
                    learned: ctx.now,
                    ..fake
                };
                self.state.hero_learn_fact(&pack, heard);
                tb.effects.push(Effect::HeroLearnedFact { fact: heard });
                return;
            }
        }
        match out {
            Outcome::Answer => {
                self.tell_facts(conv, ctx, &facts, &told, tb);
                self.additions(world, conv, ctx, subject, tb);
            }
            Outcome::Partial => {
                if facts.len() > 1 {
                    let mut f = facts.clone();
                    f.sort_by_key(|x| pack.relation(x.relation).risk);
                    f.truncate(1);
                    self.tell_facts(conv, ctx, &f, &told, tb);
                } else {
                    self.phrase(tb, conv, ctx, "evade", Bind::new(me, you).s(subject));
                }
            }
            Outcome::Refuse => {
                let reason = decision::refuse_reason(input, &ctx.snap.traits, p, ctx.urgency == 1);
                tb.note("решение", format!("отказ, причина: {reason:?}"));
                self.phrase(
                    tb,
                    conv,
                    ctx,
                    reason.phrase(),
                    Bind::new(me, you).s(subject),
                );
                self.refused(conv, ctx);
            }
        }
    }

    /// Обратный вопрос: «кто живёт в лесу?» — субъекты по объекту и отношению.
    fn ask_reverse(
        &mut self,
        conv: ConvId,
        ctx: &Ctx,
        object: ConceptId,
        rel: RelationId,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let p = &pack.params;
        let (me, you) = (ctx.speaker, ctx.listener);
        let mut known = Vec::new();
        self.state.known_facts(&pack, me, &mut known);
        let secret = pack.persona(me).and_then(|d| d.secret.clone());
        let mut facts: Vec<Fact> = known
            .into_iter()
            .filter(|f| f.object == object && f.relation == rel)
            .filter(|f| {
                ctx.openness >= 3 || !secret.as_ref().is_some_and(|s| s.fact.key() == f.key())
            })
            .collect();
        tb.note(
            "решение",
            format!(
                "обратный вопрос: кто {} {} — известно {}",
                pack.relation(rel).key,
                pack.concept(object).key,
                facts.len()
            ),
        );
        if facts.is_empty() {
            self.phrase(tb, conv, ctx, "dont_know", Bind::new(me, you).s(object));
            return;
        }
        facts.sort_by(|a, b| b.when.cmp(&a.when).then(a.cmp(b)));
        facts.truncate(usize::from(p.max_facts));
        let input = ReadyInput {
            trust: ctx.trust,
            benefit: 0,
            risk: i32::from(pack.relation(rel).risk),
            cost: 0,
            secret_cost: 0,
            mood: ctx.mood,
        };
        let (ready, terms) = decision::readiness(input, &ctx.snap.traits);
        let out = decision::outcome(ready, p);
        tb.note(
            "решение",
            format!("готовность {ready} = {} → {out:?}", terms.show()),
        );
        let told = self
            .memory(me, you)
            .map(|m| m.told.clone())
            .unwrap_or_default();
        match out {
            Outcome::Answer => self.tell_facts(conv, ctx, &facts, &told, tb),
            Outcome::Partial => {
                facts.truncate(1);
                self.tell_facts(conv, ctx, &facts, &told, tb);
            }
            Outcome::Refuse => {
                let reason = decision::refuse_reason(input, &ctx.snap.traits, p, ctx.urgency == 1);
                self.phrase(tb, conv, ctx, reason.phrase(), Bind::new(me, you).s(object));
                self.refused(conv, ctx);
            }
        }
    }

    fn refused(&mut self, conv: ConvId, ctx: &Ctx) {
        if let Some(c) = self.state.convs.get_mut(&conv) {
            c.eventful = true;
        }
        if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
            m.refusals += 1;
        }
    }

    fn tell_facts(
        &mut self,
        conv: ConvId,
        ctx: &Ctx,
        facts: &[Fact],
        told: &BTreeSet<(ConceptId, RelationId, ConceptId)>,
        tb: &mut TurnBuild,
    ) {
        let all_told = facts
            .iter()
            .all(|f| told.contains(&(f.subject, f.relation, f.object)));
        if all_told {
            // Вместо повтора — «я же говорил».
            self.phrase(
                tb,
                conv,
                ctx,
                "told_before",
                Bind::new(ctx.speaker, ctx.listener),
            );
        }
        for (i, f) in facts.iter().enumerate() {
            self.say_fact(tb, conv, ctx, f, i > 0);
            let fact = Fact {
                source: Some(ctx.speaker),
                learned: ctx.now,
                ..*f
            };
            if !told.contains(&(f.subject, f.relation, f.object)) {
                self.state.hero_learn_fact(&self.pack, fact);
                tb.effects.push(Effect::HeroLearnedFact { fact });
            }
            self.hero_topic(f.object, tb);
            if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
                m.told.insert((f.subject, f.relation, f.object));
            }
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.said_facts.insert(f.key());
                if self.pack.concept(f.object).kind == ConceptKind::Place {
                    c.last_place = Some(f.object);
                }
            }
        }
    }

    /// Произнести факт по шаблону рассказа отношения. `joined` — второй факт о том же
    /// предмете: подлежащее заменяется местоимением.
    fn say_fact(&mut self, tb: &mut TurnBuild, conv: ConvId, ctx: &Ctx, f: &Fact, joined: bool) {
        let pack = self.pack.clone();
        let rel = pack.relation(f.relation);
        // О себе — от первого лица, если у отношения есть такие шаблоны.
        let list = if f.subject == ctx.speaker && !rel.tell_self.is_empty() {
            &rel.tell_self
        } else {
            &rel.tell
        };
        let Some(t) = self.pick(tb, conv, ctx, list) else {
            tb.note(
                "фраза",
                format!("у отношения {} нет шаблона рассказа", rel.key),
            );
            return;
        };
        let rumor = f.source.is_some_and(|s| s != ctx.listener) && f.certainty < 95;
        let b = Bind::new(ctx.speaker, ctx.listener)
            .s(f.subject)
            .o(f.object);
        let mut text = self.render(ctx, t, b, joined, tb);
        if rumor {
            tb.draft.marks.rumor = true;
            if let Some(rt) = self.pick_kind(tb, conv, ctx, "rumor_mark") {
                let mark = self.render(ctx, rt, Bind::new(ctx.speaker, ctx.listener), false, tb);
                // «Болтают, что сейчас барон…»: строчная буква, если фраза начинается
                // не с имени (имена собственные не трогаем).
                let starts_lit = matches!(
                    pack.templates[t.index()].parts.first(),
                    Some(dlg_types::pack::Part::Lit(_))
                );
                if starts_lit {
                    let mut cs = text.chars();
                    if let Some(c) = cs.next() {
                        text = c.to_lowercase().chain(cs).collect();
                    }
                }
                text = format!("{mark} {text}");
            }
        }
        if tb.draft.kind.is_none() {
            tb.draft.kind = Some(pack.templates[t.index()].kind.clone());
        }
        tb.draft.parts.push(text);
    }

    /// Добавки: забота персонажа, реплика микросюжета, зацепка.
    fn additions(
        &mut self,
        _world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        subject: ConceptId,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let Some(def) = pack.persona(ctx.speaker) else {
            return;
        };
        if ctx.urgency >= 1 {
            return;
        }
        let said = self
            .memory(ctx.speaker, ctx.listener)
            .map(|m| m.concerns_said.clone())
            .unwrap_or_default();
        // Забота: о том же предмете или любая, если откровенность позволяет.
        let concern = def
            .concerns
            .iter()
            .filter(|c| c.level <= ctx.openness && !said.contains(&c.about))
            .min_by_key(|c| (c.about != subject, c.level));
        if let Some(c) = concern {
            tb.note("добавка", format!("забота о {}", pack.concept(c.about).key));
            let b = Bind::new(ctx.speaker, ctx.listener)
                .s(c.about)
                .x(Some(subject));
            self.say_one(tb, conv, ctx, &c.lines, b);
            self.hero_topic(c.about, tb);
            if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
                m.concerns_said.insert(c.about);
            }
            return;
        }
        // Микросюжет: реплика стадии на уровне откровенности.
        let plot = self.state.personas.get(&ctx.speaker).and_then(|p| p.plot);
        if let Some(ps) = plot
            && (ps.x == Some(subject) || subject == ctx.speaker)
        {
            self.plot_line(conv, ctx, ps, tb);
        }
    }

    fn plot_line(&mut self, conv: ConvId, ctx: &Ctx, ps: PlotState, tb: &mut TurnBuild) {
        let pack = self.pack.clone();
        let stage = &pack.plots[ps.plot.index()].stages[ps.stage as usize];
        let said = self
            .memory(ctx.speaker, ctx.listener)
            .map(|m| m.plot_lines_said.clone())
            .unwrap_or_default();
        let line = stage
            .lines
            .iter()
            .filter(|(lvl, _)| *lvl <= ctx.openness && !said.contains(&(ps.stage, *lvl)))
            .max_by_key(|(lvl, _)| *lvl);
        if let Some((lvl, ts)) = line {
            tb.note(
                "добавка",
                format!(
                    "микросюжет {}, стадия {}",
                    pack.plots[ps.plot.index()].key,
                    stage.key
                ),
            );
            let b = Bind::new(ctx.speaker, ctx.listener).x(ps.x).s(ctx.speaker);
            self.say_one(tb, conv, ctx, ts, b);
            if let Some(x) = ps.x {
                self.hero_topic(x, tb);
            }
            let key = (ps.stage, *lvl);
            if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
                m.plot_lines_said.insert(key);
            }
        }
    }

    /// Новость по теме, которой игрок интересовался раньше.
    fn news(&mut self, conv: ConvId, ctx: &Ctx, tb: &mut TurnBuild) {
        let pack = self.pack.clone();
        let Some(mem) = self.memory(ctx.speaker, ctx.listener).cloned() else {
            return;
        };
        if mem.talks == 0 {
            return;
        }
        let mut known = Vec::new();
        self.state.known_facts(&pack, ctx.speaker, &mut known);
        let news = known.iter().find(|f| {
            mem.topics.contains(&f.subject)
                && f.learned > mem.last_talk
                && !mem.told.contains(&(f.subject, f.relation, f.object))
                && !mem.news_given.contains(&(f.subject, f.relation, f.object))
        });
        if let Some(f) = news.copied() {
            tb.note(
                "новость",
                format!("по теме {}", pack.concept(f.subject).key),
            );
            self.phrase(
                tb,
                conv,
                ctx,
                "news",
                Bind::new(ctx.speaker, ctx.listener).s(f.subject),
            );
            let told = mem.told.clone();
            self.tell_facts(conv, ctx, &[f], &told, tb);
            if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
                m.news_given.insert((f.subject, f.relation, f.object));
            }
        }
    }

    /// Сообщить: доверие говорящему, сходится ли с его знаниями, важно ли это.
    fn tell(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let p = &pack.params;
        let (me, you) = (ctx.speaker, ctx.listener);
        let (Some(s), Some(r), Some(o)) = (frame.subject, frame.relation, frame.object) else {
            tb.note("решение", "сообщение неполное: переспросить");
            self.phrase(tb, conv, ctx, "clarify", Bind::new(me, you));
            return;
        };
        let fact = Fact {
            subject: s,
            relation: r,
            object: o,
            when: ctx.now,
            learned: ctx.now,
            source: Some(you),
            certainty: 100,
        };
        let mut known = Vec::new();
        self.state.known_facts(&pack, me, &mut known);
        if frame.negated {
            // «Барон не уехал в столицу»: отрицательных фактов персонаж не хранит.
            // Знает обратное — не согласен; не знает — примет к сведению с сомнением.
            let b = Bind::new(me, you).s(s).o(o);
            if known.iter().any(|f| f.same_content(&fact)) {
                tb.note("решение", "отрицание противоречит знанию: не согласен");
                self.phrase(tb, conv, ctx, "reject", b);
            } else {
                tb.note("решение", "отрицание: знания не меняются");
                self.phrase(tb, conv, ctx, "doubt", b);
            }
            return;
        }
        if known.iter().any(|f| f.same_content(&fact)) {
            tb.note("решение", "персонаж это уже знает");
            self.phrase(tb, conv, ctx, "already_know", Bind::new(me, you).s(s));
            return;
        }
        let functional = pack.relation(r).functional;
        let conflict = known
            .iter()
            .find(|f| functional && f.key() == fact.key() && f.object != o)
            .copied();
        let plausibility = if conflict.is_some() {
            p.plausible_conflict
        } else if known.iter().any(|f| f.subject == s || f.object == s) {
            p.plausible_match
        } else {
            p.plausible_unknown
        };
        let stubborn = match conflict {
            Some(c) if c.certainty >= 80 => decision::stubbornness(ctx.snap.traits.wisdom),
            _ => 0,
        };
        // Чутьё: собеседник говорит то, что противоречит истине мира.
        let mut truth = Vec::new();
        world.facts(
            &FactQuery {
                subject: Some(s),
                relation: Some(r),
                object: None,
            },
            &mut truth,
        );
        let lying = functional && truth.iter().any(|t| t.object != o)
            || !functional && !truth.is_empty() && !truth.iter().any(|t| t.object == o);
        let hero = world.character(you);
        let insight = if lying {
            decision::insight(ctx.snap.traits.wisdom, hero.deception)
        } else {
            0
        };
        let (v, terms) = decision::belief(BeliefInput {
            trust: ctx.trust,
            plausibility,
            credulity: i32::from(ctx.snap.traits.credulity),
            stubbornness: stubborn,
            insight,
        });
        let out = decision::belief_outcome(v, p);
        tb.note("решение", format!("вера {v} = {} → {out:?}", terms.show()));
        let b = Bind::new(me, you).s(s).o(o);
        match out {
            BeliefOutcome::Believe => {
                let learned = Fact {
                    certainty: v.clamp(0, 100) as u8,
                    ..fact
                };
                self.phrase(tb, conv, ctx, "believe", b);
                self.char_learns(world, me, learned, Some(you), tb);
            }
            BeliefOutcome::Doubt => {
                let learned = Fact {
                    certainty: (v / 2).clamp(0, 100) as u8,
                    ..fact
                };
                self.phrase(tb, conv, ctx, "doubt", b);
                self.char_learns(world, me, learned, Some(you), tb);
                let urge = Urge {
                    who: me,
                    kind: UrgeKind::Verify,
                    about: Topic::Fact(learned),
                    target: UrgeTarget::AnyAcquaintance,
                    strength: 40,
                    expires: ctx.now.plus_minutes(u64::from(p.urge_days) * GameTime::DAY),
                };
                self.push_urge(urge, tb);
            }
            BeliefOutcome::Reject => {
                self.phrase(tb, conv, ctx, "reject", b);
                if let Some(c) = self.state.convs.get_mut(&conv) {
                    c.eventful = true;
                }
            }
        }
    }

    /// Персонаж узнал факт: личные знания, слух дальше, запись «от кого услышал».
    fn char_learns(
        &mut self,
        world: &dyn WorldView,
        who: CharId,
        fact: Fact,
        from: Option<CharId>,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        if !self.state.learn(&pack, who, fact) {
            return;
        }
        tb.effects.push(Effect::CharLearned { who, fact });
        if let (Some(from), Some(per)) = (from, self.state.personas.get_mut(&who)) {
            per.heard.push(Heard { fact, from });
        }
        // Слух: к знакомым по связям, в поселение — с задержкой канала.
        if fact.certainty >= 40 {
            self.spread(world, who, fact, 0);
            tb.effects.push(Effect::RumorStarted { fact, from: who });
        }
    }

    fn spread(&mut self, world: &dyn WorldView, from: CharId, fact: Fact, hops: u8) {
        let now = world.now();
        let hop = self.pack.params.rumor_hop_minutes;
        let mut acq = Vec::new();
        world.acquaintances(from, &mut acq);
        for (i, a) in acq.into_iter().enumerate() {
            self.state.rumors.push(Rumor {
                fact: Fact {
                    source: Some(from),
                    ..fact
                },
                from,
                to: RumorTo::Char(a),
                at: now.plus_minutes(hop * (1 + i as u64)),
                hops: hops + 1,
            });
        }
        if hops == 0 {
            let settlement = self.state.personas.get(&from).and_then(|p| p.settlement);
            if let Some(s) = settlement {
                let delay = self
                    .pack
                    .settlements
                    .iter()
                    .find(|d| d.id == s)
                    .map_or(GameTime::DAY, |d| d.rumor_delay);
                self.state.rumors.push(Rumor {
                    fact: Fact {
                        source: Some(from),
                        certainty: fact.certainty.min(70),
                        ..fact
                    },
                    from,
                    to: RumorTo::Settlement(s),
                    at: now.plus_minutes(delay),
                    hops: 1,
                });
            }
        }
    }

    /// Попросить: может ли выполнить; отношение; чего это ему стоит.
    fn request(&mut self, conv: ConvId, ctx: &Ctx, frame: &Frame, tb: &mut TurnBuild) {
        let p = &self.pack.params;
        let input = ReadyInput {
            trust: ctx.trust,
            benefit: 0,
            risk: frame.subject.map_or(0, |s| {
                if self.pack.concept(s).gate > Gate::All {
                    30
                } else {
                    0
                }
            }),
            cost: p.request_cost,
            secret_cost: 0,
            mood: ctx.mood,
        };
        let (ready, terms) = decision::readiness(input, &ctx.snap.traits);
        let out = decision::outcome(ready, p);
        tb.note(
            "решение",
            format!("готовность {ready} = {} → {out:?}", terms.show()),
        );
        let mut b = Bind::new(ctx.speaker, ctx.listener);
        b.s = frame.subject;
        match out {
            Outcome::Answer if ctx.urgency == 0 => {
                self.phrase(tb, conv, ctx, "agree", b);
                if let Some(s) = frame.subject {
                    tb.effects.push(Effect::Commitment {
                        who: ctx.speaker,
                        to: ctx.listener,
                        what: s,
                        due: ctx.now.plus_minutes(GameTime::DAY),
                    });
                }
            }
            Outcome::Answer | Outcome::Partial => self.phrase(tb, conv, ctx, "condition", b),
            Outcome::Refuse => {
                let reason = decision::refuse_reason(input, &ctx.snap.traits, p, ctx.urgency == 1);
                tb.note("решение", format!("отказ, причина: {reason:?}"));
                self.phrase(tb, conv, ctx, reason.phrase(), b);
                self.refused(conv, ctx);
            }
        }
    }

    /// Предложить: выгода против риска.
    fn offer(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        let p = &self.pack.params;
        let benefit = world.var("offer.value").max(0);
        let benefit = if benefit == 0 { 40 } else { benefit };
        let input = ReadyInput {
            trust: ctx.trust,
            benefit,
            risk: 10,
            cost: 0,
            secret_cost: 0,
            mood: ctx.mood,
        };
        let (ready, terms) = decision::readiness(input, &ctx.snap.traits);
        let out = decision::outcome(ready, p);
        tb.note(
            "решение",
            format!("готовность {ready} = {} → {out:?}", terms.show()),
        );
        let mut b = Bind::new(ctx.speaker, ctx.listener);
        b.s = frame.subject;
        let kind = match out {
            Outcome::Answer => "accept_offer",
            Outcome::Partial => "bargain",
            Outcome::Refuse => "decline_offer",
        };
        self.phrase(tb, conv, ctx, kind, b);
    }

    /// Пригрозить: страх против гордости и защиты.
    fn threaten(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        let p = &self.pack.params;
        let (pressure, protection) = world.threat(ctx.listener, ctx.speaker);
        let (v, terms) = decision::concession(pressure, ctx.snap.traits.pride, protection);
        tb.note("решение", format!("уступка {v} = {}", terms.show()));
        tb.effects.push(Effect::TrustChanged {
            from: ctx.speaker,
            to: ctx.listener,
            delta: p.trust_threat,
            reason: TrustReason::Threat,
        });
        if let Some(c) = self.state.convs.get_mut(&conv) {
            c.eventful = true;
        }
        if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
            m.threats += 1;
        }
        let b = Bind::new(ctx.speaker, ctx.listener);
        if v >= 0 {
            self.phrase(tb, conv, ctx, "yield", b);
            // Уступил: отвечает на вопрос без торга.
            let subject =
                frame
                    .subject
                    .or(self.state.convs.get(&conv).and_then(|c| c.last_subject));
            if let Some(s) = subject {
                let f = Frame {
                    act: Some(Act::Ask),
                    subject: Some(s),
                    ..frame.clone()
                };
                self.ask(world, conv, ctx, &f, true, tb);
            }
        } else if protection >= 50 {
            self.phrase(tb, conv, ctx, "call_help", b);
            tb.effects.push(Effect::CallForHelp { who: ctx.speaker });
            tb.ended = true;
        } else {
            self.phrase(tb, conv, ctx, "grudge", b);
        }
    }

    /// Пообещать: репутация говорящего.
    fn promise(&mut self, conv: ConvId, ctx: &Ctx, frame: &Frame, tb: &mut TurnBuild) {
        let broken = self
            .memory(ctx.speaker, ctx.listener)
            .map_or(0, |m| m.broken_promises);
        let rep = ctx.trust - 10 * broken as i32;
        tb.note(
            "решение",
            format!("репутация {rep} (нарушено обещаний: {broken})"),
        );
        let mut b = Bind::new(ctx.speaker, ctx.listener);
        b.s = frame.subject;
        if rep >= 0 {
            self.phrase(tb, conv, ctx, "accept_promise", b);
            let what = frame.subject.unwrap_or(ctx.speaker);
            tb.effects.push(Effect::Commitment {
                who: ctx.listener,
                to: ctx.speaker,
                what,
                due: ctx
                    .now
                    .plus_minutes(u64::from(self.pack.params.urge_days) * GameTime::DAY),
            });
            if let Some(m) = self.memory_mut(ctx.speaker, ctx.listener) {
                m.promises.push(what);
            }
        } else {
            self.phrase(tb, conv, ctx, "disbelieve_promise", b);
        }
    }

    fn farewell(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        frame: &Frame,
        tb: &mut TurnBuild,
    ) {
        // Авторское прощание, если есть правило.
        let bye = Frame {
            act: Some(Act::Farewell),
            ..frame.clone()
        };
        let pack = self.pack.clone();
        let authored = self
            .select_rule(world, conv, ctx, &bye, tb)
            .filter(|r| matches!(pack.rules[r.index()].action, RuleAction::Say { .. }));
        match authored {
            Some(r) => {
                if let RuleAction::Say { templates, .. } = &pack.rules[r.index()].action {
                    self.say_one(
                        tb,
                        conv,
                        ctx,
                        templates,
                        Bind::new(ctx.speaker, ctx.listener),
                    );
                }
            }
            None => self.phrase(
                tb,
                conv,
                ctx,
                "farewell",
                Bind::new(ctx.speaker, ctx.listener),
            ),
        }
        tb.ended = true;
    }

    fn hero_topic(&mut self, c: ConceptId, tb: &mut TurnBuild) {
        if self.pack.concept(c).topic && self.state.hero.topics.insert(c) {
            tb.effects.push(Effect::HeroLearnedTopic { concept: c });
        }
    }

    fn push_urge(&mut self, urge: Urge, tb: &mut TurnBuild) {
        let max = usize::from(self.pack.params.max_urges);
        if let Some(p) = self.state.personas.get_mut(&urge.who) {
            p.urges.push(urge);
            // Предел: не больше трёх, слабые отбрасываются.
            p.urges.sort_by_key(|u| std::cmp::Reverse(u.strength));
            p.urges.truncate(max);
        }
        tb.effects.push(Effect::Urge(urge));
    }

    fn apply_effects(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        effects: &[EffectSpec],
        tb: &mut TurnBuild,
    ) {
        let _ = world;
        for e in effects {
            match e {
                EffectSpec::HeroLearns(c) => self.hero_topic(*c, tb),
                EffectSpec::SetVar { key, value } => tb.effects.push(Effect::SetVar {
                    key: key.clone(),
                    value: *value,
                }),
                EffectSpec::Trust(d) => tb.effects.push(Effect::TrustChanged {
                    from: ctx.speaker,
                    to: ctx.listener,
                    delta: *d,
                    reason: TrustReason::Authored,
                }),
                EffectSpec::Urge {
                    kind,
                    about,
                    to_hero,
                    strength,
                    days,
                } => {
                    let urge = Urge {
                        who: ctx.speaker,
                        kind: *kind,
                        about: Topic::Concept(*about),
                        target: if *to_hero {
                            UrgeTarget::Char(ctx.listener)
                        } else {
                            UrgeTarget::AnyAcquaintance
                        },
                        strength: *strength,
                        expires: ctx.now.plus_minutes(u64::from(*days) * GameTime::DAY),
                    };
                    self.push_urge(urge, tb);
                }
                EffectSpec::Commitment { what, days } => tb.effects.push(Effect::Commitment {
                    who: ctx.speaker,
                    to: ctx.listener,
                    what: *what,
                    due: ctx.now.plus_minutes(u64::from(*days) * GameTime::DAY),
                }),
                EffectSpec::PlotStage { plot, stage } => {
                    self.set_plot_stage(ctx.speaker, *plot, *stage, ctx.now, tb);
                }
                EffectSpec::End => {
                    tb.ended = true;
                    let _ = conv;
                }
            }
        }
    }

    fn set_plot_stage(
        &mut self,
        who: CharId,
        plot: PlotId,
        stage: u16,
        now: GameTime,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let Some(p) = self.state.personas.get_mut(&who) else {
            return;
        };
        let Some(ps) = p.plot.as_mut().filter(|ps| ps.plot == plot) else {
            return;
        };
        if ps.stage == stage {
            return;
        }
        ps.stage = stage;
        ps.since = now;
        let x = ps.x;
        tb.effects.push(Effect::PlotAdvanced { who, plot, stage });
        let st = &pack.plots[plot.index()].stages[stage as usize];
        if let Some(outcome) = st.outcome {
            let f = Fact {
                when: now,
                learned: now,
                ..outcome
            };
            let functional = pack.relation(f.relation).functional;
            upsert(&mut p.knows, f, functional);
        }
        if let Some((kind, about, strength)) = st.urge {
            let about = if about.0 == u32::MAX {
                x.unwrap_or(who)
            } else {
                about
            };
            let urge = Urge {
                who,
                kind,
                about: Topic::Concept(about),
                target: match self.state.hero_id() {
                    Some(h) if matches!(kind, UrgeKind::Ask | UrgeKind::Demand) => {
                        UrgeTarget::Char(h)
                    }
                    _ => UrgeTarget::AnyAcquaintance,
                },
                strength,
                expires: now.plus_minutes(u64::from(pack.params.urge_days) * GameTime::DAY),
            };
            self.push_urge(urge, tb);
        }
    }

    fn plot_player_act(
        &mut self,
        world: &dyn WorldView,
        who: CharId,
        listener: CharId,
        act: Act,
        subject: Option<ConceptId>,
        tb: &mut TurnBuild,
    ) {
        let pack = self.pack.clone();
        let Some(ps) = self.state.personas.get(&who).and_then(|p| p.plot) else {
            return;
        };
        let st = &pack.plots[ps.plot.index()].stages[ps.stage as usize];
        for t in &st.next {
            if let Trigger::PlayerAct { act: a, subject: s } = &t.when {
                let subj_ok = match s {
                    Some(s) => subject == Some(*s),
                    // «Возьми деньги» — предмет предложения не мешает: предлагают вещь.
                    None => {
                        subject.is_none()
                            || subject == ps.x
                            || subject == Some(who)
                            || (act == Act::Offer
                                && subject.is_some_and(|c| {
                                    pack.concept(c).kind == pack::ConceptKind::Thing
                                }))
                    }
                };
                if *a == act && subj_ok {
                    tb.note(
                        "микросюжет",
                        format!("акт игрока сдвинул стадию → {}", t.to),
                    );
                    self.set_plot_stage(who, ps.plot, t.to, world.now(), tb);
                    let ctx = self.collect(world, who, listener);
                    let conv = ConvId(0);
                    self.apply_effects(world, conv, &ctx, &t.effects, tb);
                    break;
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Шаг 5: фразы

    /// Выбрать шаблон из списка: манера речи, тон, без недавно сказанных.
    fn pick(
        &self,
        tb: &mut TurnBuild,
        conv: ConvId,
        ctx: &Ctx,
        list: &[TemplateId],
    ) -> Option<TemplateId> {
        if list.is_empty() {
            return None;
        }
        let manner: Vec<String> = self
            .pack
            .persona(ctx.speaker)
            .map(|p| p.manner.clone())
            .unwrap_or_default();
        let tone = self.tone(ctx);
        let said: Vec<TemplateId> = self
            .state
            .convs
            .get(&conv)
            .map(|c| c.said.clone())
            .unwrap_or_default();
        let ok_manner = |t: &TemplateId| {
            let tpl = &self.pack.templates[t.index()];
            tpl.manner.is_empty() || tpl.manner.iter().any(|m| manner.contains(m))
        };
        let ok_tone = |t: &TemplateId| {
            let tpl = &self.pack.templates[t.index()];
            tpl.tone.as_deref().is_none_or(|x| x == tone)
        };
        let fresh = |t: &TemplateId| {
            !said.contains(t)
                && !(self.pack.templates[t.index()].rare && self.state.world_recent.contains(t))
        };
        let tiers: [&dyn Fn(&TemplateId) -> bool; 4] = [
            &|t| ok_manner(t) && ok_tone(t) && fresh(t),
            &|t| ok_manner(t) && ok_tone(t),
            &|t| ok_manner(t),
            &|_| true,
        ];
        for f in tiers {
            let pool: Vec<TemplateId> = list.iter().copied().filter(|t| f(t)).collect();
            // Шаблоны под манеру персонажа — в приоритете перед общими.
            let specific: Vec<TemplateId> = pool
                .iter()
                .copied()
                .filter(|t| !self.pack.templates[t.index()].manner.is_empty())
                .collect();
            let pool = if specific.is_empty() { pool } else { specific };
            if !pool.is_empty() {
                let t = pool[tb.rng.below(pool.len() as u32) as usize];
                return Some(t);
            }
        }
        None
    }

    fn pick_kind(
        &self,
        tb: &mut TurnBuild,
        conv: ConvId,
        ctx: &Ctx,
        kind: &str,
    ) -> Option<TemplateId> {
        let list = self.pack.phrases.get(kind)?;
        self.pick(tb, conv, ctx, list)
    }

    fn tone(&self, ctx: &Ctx) -> &'static str {
        if ctx.trust >= 40 && ctx.mood >= 0 {
            "тёплый"
        } else if ctx.trust < 0 || ctx.mood <= -10 {
            "грубый"
        } else {
            "сухой"
        }
    }

    fn render(
        &self,
        ctx: &Ctx,
        t: TemplateId,
        b: Bind,
        joined: bool,
        tb: &mut TurnBuild,
    ) -> String {
        let opinions = self.state.personas.get(&ctx.speaker).map(|p| &p.opinions);
        let mut r = Realizer::new(&self.pack, self.lang.as_ref(), opinions);
        if joined && let Some(s) = b.s {
            r.mentioned.insert(s);
        }
        let text = r.render(t, &b);
        tb.note("шаблон", self.pack.templates[t.index()].source.clone());
        text
    }

    fn remember_said(&mut self, conv: ConvId, t: TemplateId) {
        let window = usize::from(self.pack.params.repeat_window).max(1) * 3;
        if let Some(c) = self.state.convs.get_mut(&conv) {
            c.said.push(t);
            if c.said.len() > window {
                c.said.remove(0);
            }
        }
        if self.pack.templates[t.index()].rare {
            self.state.world_recent.push(t);
            if self.state.world_recent.len() > 32 {
                self.state.world_recent.remove(0);
            }
        }
    }

    /// Системная фраза вида `kind`.
    fn phrase(&mut self, tb: &mut TurnBuild, conv: ConvId, ctx: &Ctx, kind: &str, b: Bind) {
        match self.pick_kind(tb, conv, ctx, kind) {
            Some(t) => {
                let text = self.render(ctx, t, b, false, tb);
                self.remember_said(conv, t);
                if tb.draft.kind.is_none() {
                    tb.draft.kind = Some(self.pack.templates[t.index()].kind.clone());
                }
                tb.draft.parts.push(text);
            }
            None => tb.note("фраза", format!("нет фраз вида «{kind}»")),
        }
    }

    fn say_one(
        &mut self,
        tb: &mut TurnBuild,
        conv: ConvId,
        ctx: &Ctx,
        list: &[TemplateId],
        b: Bind,
    ) {
        if let Some(t) = self.pick(tb, conv, ctx, list) {
            let text = self.render(ctx, t, b, false, tb);
            self.remember_said(conv, t);
            if tb.draft.kind.is_none() {
                tb.draft.kind = Some(self.pack.templates[t.index()].kind.clone());
            }
            tb.draft.parts.push(text);
        }
    }

    fn say_all(
        &mut self,
        tb: &mut TurnBuild,
        conv: ConvId,
        ctx: &Ctx,
        list: &[TemplateId],
        b: Bind,
    ) {
        for t in list {
            let text = self.render(ctx, *t, b, false, tb);
            self.remember_said(conv, *t);
            tb.draft.parts.push(text);
        }
    }

    // -----------------------------------------------------------------------
    // Шаг 6: эффекты и возврат в игру

    fn finish(
        &mut self,
        world: &dyn WorldView,
        conv: ConvId,
        ctx: &Ctx,
        mut tb: TurnBuild,
    ) -> Turn {
        let pack = self.pack.clone();
        let draft = std::mem::take(&mut tb.draft);
        if !draft.parts.is_empty() {
            let text = realizer::join(&draft.parts);
            let manner: Vec<String> = pack
                .persona(tb.speaker)
                .map(|p| p.manner.clone())
                .unwrap_or_default();
            let snap = &ctx.snap;
            let state = |k: &str| snap.state(k).map(str::to_string);
            let mut rng = Pcg32::for_turn(
                self.state.seed,
                u64::from(conv.0),
                u64::from(self.state.convs.get(&conv).map_or(0, |c| c.turn)),
                Stream::Modifier,
            );
            let mut notes = Vec::new();
            let mut text = realizer::apply_modifiers(
                &pack,
                &text,
                draft.kind.as_deref().unwrap_or("statement"),
                &state,
                &manner,
                &mut rng,
                &mut notes,
            );
            // Любимые словечки персонажа.
            if let Some(def) = pack.persona(tb.speaker)
                && !def.catchphrases.is_empty()
                && rng.chance(20)
            {
                let w = &def.catchphrases[rng.below(def.catchphrases.len() as u32) as usize];
                if w.ends_with(['.', '!', '?']) {
                    // Законченная присказка — отдельной фразой в конце.
                    text = format!("{text} {w}");
                } else {
                    let mut cs = text.chars();
                    let rest: String = match cs.next() {
                        Some(c) => c.to_lowercase().chain(cs).collect(),
                        None => String::new(),
                    };
                    text = format!("{w} {rest}");
                }
                notes.push(format!("словечко «{w}»"));
            }
            for n in notes {
                tb.note("отделка", n);
            }
            tb.lines.push(Line {
                speaker: tb.speaker,
                text,
                marks: draft.marks,
            });
        }
        let mut ended = tb.ended;
        if let Some(c) = self.state.convs.get_mut(&conv)
            && ended
        {
            c.ended = true;
        }
        if ended {
            self.end_conversation(conv, ctx, &mut tb);
        }
        if !self.state.convs.contains_key(&conv) {
            ended = true;
        }
        let _ = world;
        let hints = self.hints(world, conv, ctx);
        Turn {
            lines: tb.lines,
            effects: tb.effects,
            hints,
            ended,
            trace: tb.trace,
        }
    }

    fn end_conversation(&mut self, conv: ConvId, ctx: &Ctx, tb: &mut TurnBuild) {
        let Some(c) = self.state.convs.remove(&conv) else {
            return;
        };
        if c.mode == ConvMode::Spoken {
            self.state.hero_id_set(c.listener);
        }
        let p = self.pack.params.clone();
        let speaker = c.speaker;
        let listener = c.listener;
        let Some(m) = self.memory_mut(speaker, listener) else {
            return;
        };
        m.talks += 1;
        m.last_talk = ctx.now;
        // Разговор без происшествий: +1 доверия, не больше +10 за счёт одних разговоров.
        if !c.eventful && m.trust_from_talks < p.trust_conversation_cap {
            m.trust_from_talks += p.trust_conversation;
            tb.effects.push(Effect::TrustChanged {
                from: speaker,
                to: listener,
                delta: p.trust_conversation,
                reason: TrustReason::Conversation,
            });
        }
    }

    fn hints(&self, world: &dyn WorldView, conv: ConvId, ctx: &Ctx) -> InputHints {
        let mut topics: Vec<(ConceptId, String)> = self
            .state
            .hero
            .topics
            .iter()
            .filter(|c| **c != ctx.speaker && self.pack.concept(**c).topic)
            .map(|c| (*c, self.pack.concept(*c).name.nominative().to_string()))
            .collect();
        topics.sort_by(|a, b| a.1.cmp(&b.1));
        let mut choices = Vec::new();
        if let Some(StackItem::Scene { scene, node }) = self
            .state
            .convs
            .get(&conv)
            .and_then(|c| c.stack.last().copied())
        {
            let nd = &self.pack.scenes[scene.index()].nodes[node as usize];
            for ch in &nd.choices {
                if ch.conds.iter().all(|x| self.cond_ok(world, ctx, x, None)) {
                    choices.push((ch.id, ch.label.clone()));
                }
            }
        }
        InputHints { topics, choices }
    }

    /// Автодополнение: только темы, известные герою (неуслышанные не подсказываются).
    /// Журнал непонятых фраз с подсказками: для каждого непонятого слова —
    /// ближайшее слово словаря (кандидат в синонимы) или «новое слово».
    pub fn unrecognized_report(&self) -> Vec<(String, Vec<String>)> {
        let p = &self.pack.parser;
        let mut out = Vec::new();
        for u in &self.state.unrecognized {
            let norm = self.lang.normalize(&u.text);
            let mut hints = Vec::new();
            for w in norm.split(' ').filter(|w| !w.is_empty()) {
                let known = p.words.contains_key(w)
                    || p.acts.contains_key(w)
                    || p.relations.contains_key(w)
                    || p.stop.contains(w)
                    || p.negation.contains(w)
                    || p.pronouns.contains_key(w)
                    || p.bye.contains(w);
                if known {
                    continue;
                }
                let best = p
                    .words
                    .iter()
                    .map(|(k, cs)| (parser::distance(w, k), k, cs))
                    .filter(|(d, k, _)| *d <= 3 && *d < k.chars().count())
                    .min_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)));
                hints.push(match best {
                    Some((d, k, cs)) => format!(
                        "«{w}» похоже на «{k}» ({}), расстояние {d}: добавить синонимом?",
                        cs.first()
                            .map_or("—".into(), |c| self.pack.concept(*c).key.clone())
                    ),
                    None => format!("«{w}» — новое слово: добавить в лексикон или стоп-слова"),
                });
            }
            out.push((u.text.clone(), hints));
        }
        out
    }

    pub fn complete(&self, prefix: &str) -> Vec<String> {
        let p = self.lang.normalize(prefix);
        let last = p.rsplit(' ').next().unwrap_or("");
        if last.is_empty() {
            return Vec::new();
        }
        let mut out = BTreeSet::new();
        for c in &self.state.hero.topics {
            let concept = self.pack.concept(*c);
            for f in concept
                .name
                .forms
                .iter()
                .chain(concept.names.iter().flat_map(|n| n.forms.forms.iter()))
            {
                if self.lang.normalize(f).starts_with(last) {
                    out.insert(f.to_lowercase());
                }
            }
        }
        out.into_iter().take(8).collect()
    }

    // -----------------------------------------------------------------------
    // События и ход времени

    /// Событие мира: новый факт, смена состояния, прерывание разговора.
    pub fn on_event(&mut self, world: &dyn WorldView, event: WorldEvent) {
        let pack = self.pack.clone();
        let p = pack.params.clone();
        let now = world.now();
        match event {
            WorldEvent::FactHappened {
                fact,
                witnesses,
                settlement,
            } => {
                for w in witnesses {
                    let snap = world.character(w);
                    self.state.persona_mut(&pack, w, snap.settlement, now);
                    self.check_heard(w, &fact, &p);
                    let f = Fact {
                        learned: now,
                        source: None,
                        certainty: 100,
                        ..fact
                    };
                    if self.state.learn(&pack, w, f) {
                        self.spread(world, w, f, 0);
                    }
                }
                if let Some(s) = settlement {
                    let delay = pack
                        .settlements
                        .iter()
                        .find(|d| d.id == s)
                        .map_or(GameTime::DAY, |d| d.rumor_delay);
                    self.state.rumors.push(Rumor {
                        fact,
                        from: fact.subject,
                        to: RumorTo::Settlement(s),
                        at: now.plus_minutes(delay),
                        hops: 1,
                    });
                }
            }
            WorldEvent::StateChanged { .. } => {}
            WorldEvent::Interrupt { who } => {
                for c in self.state.convs.values_mut() {
                    if c.speaker == who || c.listener == who {
                        c.ended = true;
                    }
                }
            }
            WorldEvent::LieRevealed { liar, to } => self.lie_revealed(liar, to, now, &p),
            WorldEvent::PromiseResolved { who, to, kept } => {
                let (delta, reason) = if kept {
                    (p.trust_promise_kept, TrustReason::PromiseKept)
                } else {
                    (p.trust_promise_broken, TrustReason::PromiseBroken)
                };
                if !kept
                    && let Some(m) = self
                        .state
                        .personas
                        .get_mut(&to)
                        .map(|x| x.memory.entry(who).or_default())
                {
                    m.broken_promises += 1;
                }
                self.state.pending.push(Effect::TrustChanged {
                    from: to,
                    to: who,
                    delta,
                    reason,
                });
            }
            WorldEvent::UrgeResolved { who, done } => {
                if done
                    && let Some(per) = self.state.personas.get_mut(&who)
                    && !per.urges.is_empty()
                {
                    per.urges.remove(0);
                }
            }
        }
    }

    /// Сверить истину с услышанным: подтвердилось (+10) или раскрыта ложь (−30).
    fn check_heard(&mut self, who: CharId, truth: &Fact, p: &Params) {
        let pack = self.pack.clone();
        let Some(per) = self.state.personas.get_mut(&who) else {
            return;
        };
        let functional = pack.relation(truth.relation).functional;
        let mut confirmed = Vec::new();
        let mut lied = Vec::new();
        per.heard.retain(|h| {
            if h.fact.same_content(truth) {
                confirmed.push(h.from);
                false
            } else if functional && h.fact.key() == truth.key() && h.fact.when <= truth.when {
                lied.push(h.from);
                false
            } else {
                true
            }
        });
        for from in confirmed {
            self.state.pending.push(Effect::TrustChanged {
                from: who,
                to: from,
                delta: p.trust_fact_confirmed,
                reason: TrustReason::FactConfirmed,
            });
        }
        for from in lied {
            self.lie_revealed(from, who, truth.learned, p);
        }
    }

    fn lie_revealed(&mut self, liar: CharId, to: CharId, now: GameTime, p: &Params) {
        self.state.pending.push(Effect::TrustChanged {
            from: to,
            to: liar,
            delta: p.trust_lie_revealed,
            reason: TrustReason::LieRevealed,
        });
        let urge = Urge {
            who: to,
            kind: UrgeKind::Demand,
            about: Topic::Concept(liar),
            target: UrgeTarget::Char(liar),
            strength: 70,
            expires: now.plus_minutes(u64::from(p.urge_days) * GameTime::DAY),
        };
        if let Some(per) = self.state.personas.get_mut(&to) {
            per.urges.push(urge);
            per.urges.sort_by_key(|u| std::cmp::Reverse(u.strength));
            per.urges.truncate(usize::from(p.max_urges));
        }
        self.state.pending.push(Effect::Urge(urge));
    }

    /// Ход времени: слухи, стадии микросюжетов, затухание побуждений.
    /// Бюджет — число обработанных слухов, а не часы: поведение не зависит от машины.
    pub fn tick(&mut self, world: &dyn WorldView, budget: usize) -> Vec<Effect> {
        self.apply_queued_pack();
        let pack = self.pack.clone();
        let p = pack.params.clone();
        let now = world.now();
        self.state.ticks += 1;
        let mut out = std::mem::take(&mut self.state.pending);
        let mut tb = TurnBuild {
            speaker: ConceptId(0),
            draft: Draft::default(),
            lines: Vec::new(),
            effects: Vec::new(),
            trace: None,
            ended: false,
            rng: Pcg32::for_turn(self.state.seed, 0, self.state.ticks, Stream::Rumor),
        };
        // Слухи по сроку.
        self.state
            .rumors
            .sort_by(|a, b| a.at.cmp(&b.at).then(a.to.cmp(&b.to)));
        let mut ops = 0;
        while ops < budget && self.state.rumors.first().is_some_and(|r| r.at <= now) {
            let r = self.state.rumors.remove(0);
            ops += 1;
            match r.to {
                RumorTo::Char(c) => {
                    let snap = world.character(c);
                    self.state.persona_mut(&pack, c, snap.settlement, now);
                    let f = Fact {
                        learned: now,
                        certainty: r.fact.certainty.saturating_sub(10),
                        ..r.fact
                    };
                    if self.state.learn(&pack, c, f) {
                        out.push(Effect::CharLearned { who: c, fact: f });
                        if r.hops < 2 {
                            self.spread(world, c, f, r.hops);
                        }
                        // Побуждение рассказать: значимость и общительность.
                        let ctx = Ctx {
                            speaker: c,
                            listener: c,
                            roles: Vec::new(),
                            trust: 0,
                            mood: 0,
                            urgency: 0,
                            openness: 0,
                            now,
                            snap: snap.clone(),
                        };
                        let sig = self.significance(&ctx, &f, &BTreeSet::new());
                        let strength = (sig * (50 + i32::from(snap.traits.sociability)) / 100)
                            .clamp(0, 100) as u8;
                        if strength >= 40 {
                            let urge = Urge {
                                who: c,
                                kind: UrgeKind::Tell,
                                about: Topic::Fact(f),
                                target: UrgeTarget::AnyAcquaintance,
                                strength,
                                expires: now.plus_minutes(u64::from(p.urge_days) * GameTime::DAY),
                            };
                            self.push_urge(urge, &mut tb);
                        }
                    }
                }
                RumorTo::Settlement(s) => {
                    self.state.settlement_learn(
                        &pack,
                        s,
                        Fact {
                            learned: now,
                            ..r.fact
                        },
                    );
                }
            }
        }
        // Раз в игровой день: стадии микросюжетов и затухание побуждений.
        let day = now.day();
        if day > self.state.last_day {
            let days = day - self.state.last_day;
            self.state.last_day = day;
            let whos: Vec<CharId> = self.state.personas.keys().copied().collect();
            for who in whos {
                let Some(ps) = self.state.personas.get(&who).and_then(|x| x.plot) else {
                    continue;
                };
                let st = &pack.plots[ps.plot.index()].stages[ps.stage as usize];
                for t in &st.next {
                    let fire = match &t.when {
                        Trigger::AfterDays(d) => now.days_since(ps.since) >= u64::from(*d),
                        Trigger::Var { key, cmp, value } => cmp.test(world.var(key), *value),
                        Trigger::PlayerAct { .. } => false,
                    };
                    if fire {
                        self.set_plot_stage(who, ps.plot, t.to, now, &mut tb);
                        break;
                    }
                }
                if let Some(per) = self.state.personas.get_mut(&who) {
                    for u in &mut per.urges {
                        u.strength = u.strength.saturating_sub((10 * days).min(100) as u8);
                    }
                    per.urges.retain(|u| u.strength > 0 && u.expires > now);
                }
            }
        }
        out.extend(tb.effects);
        out
    }

    // -----------------------------------------------------------------------
    // Разговоры между персонажами

    /// Разговор двух персонажей по тем же шагам. Silent — только обмен фреймами
    /// и эффекты; Spoken — ещё и фразы, а герой подслушивает.
    pub fn converse(
        &mut self,
        world: &dyn WorldView,
        a: CharId,
        b: CharId,
        mode: ConvMode,
    ) -> Turn {
        let pack = self.pack.clone();
        let p = pack.params.clone();
        let now = world.now();
        for w in [a, b] {
            let snap = world.character(w);
            self.state.persona_mut(&pack, w, snap.settlement, now);
        }
        let conv = ConvId(self.state.next_conv);
        self.state.next_conv += 1;
        self.state.convs.insert(
            conv,
            Conversation {
                id: conv,
                speaker: a,
                listener: b,
                mode,
                stack: vec![StackItem::Free],
                last_subject: None,
                last_place: None,
                said: Vec::new(),
                said_facts: BTreeSet::new(),
                used_rules: Vec::new(),
                turn: 0,
                eventful: false,
                ended: false,
                started: now,
            },
        );
        let mut lines = Vec::new();
        let mut effects = Vec::new();
        let (mut sp, mut ls) = (a, b);
        let mut quiet = 0;
        for half in 0..(u32::from(p.npc_exchanges) * 2) {
            if let Some(c) = self.state.convs.get_mut(&conv) {
                c.turn = half;
                c.speaker = sp;
                c.listener = ls;
            }
            let ctx = self.collect(world, sp, ls);
            let mut tb = self.turn_build(conv, u64::from(half), sp);
            // Говорящий берёт самое значимое для себя и новое для слушающего.
            let mut mine = Vec::new();
            self.state.known_facts(&pack, sp, &mut mine);
            let mut theirs = Vec::new();
            self.state.known_facts(&pack, ls, &mut theirs);
            let secret = pack
                .persona(sp)
                .and_then(|d| d.secret.as_ref().map(|s| s.fact.key()));
            let told = self
                .memory(sp, ls)
                .map(|m| m.told.clone())
                .unwrap_or_default();
            let best = mine
                .iter()
                .filter(|f| Some(f.key()) != secret)
                .filter(|f| !theirs.iter().any(|t| t.same_content(f)))
                .filter(|f| f.subject != ls)
                .max_by_key(|f| {
                    (
                        self.significance(&ctx, f, &told),
                        f.when,
                        std::cmp::Reverse(**f),
                    )
                })
                .copied();
            let Some(fact) = best else {
                quiet += 1;
                if quiet >= 2 {
                    break;
                }
                std::mem::swap(&mut sp, &mut ls);
                continue;
            };
            quiet = 0;
            if mode == ConvMode::Spoken {
                self.say_fact(&mut tb, conv, &ctx, &fact, false);
            }
            if let Some(m) = self.memory_mut(sp, ls) {
                m.told.insert((fact.subject, fact.relation, fact.object));
            }
            let draft = std::mem::take(&mut tb.draft);
            if mode == ConvMode::Spoken && !draft.parts.is_empty() {
                lines.push(Line {
                    speaker: sp,
                    text: realizer::join(&draft.parts),
                    marks: draft.marks,
                });
                // Подслушанное герой записывает как услышанное, источник — говорящий.
                if let Some(h) = self.state.hero_id() {
                    let heard = Fact {
                        source: Some(sp),
                        learned: now,
                        ..fact
                    };
                    self.state.hero_learn_fact(&pack, heard);
                    effects.push(Effect::HeroLearnedFact { fact: heard });
                    let _ = h;
                }
            }
            // Слушающий проходит решение «сообщить».
            let lctx = self.collect(world, ls, sp);
            let mut ltb = self.turn_build(conv, u64::from(half) + 1000, ls);
            let frame = Frame {
                act: Some(Act::Tell),
                subject: Some(fact.subject),
                relation: Some(fact.relation),
                object: Some(fact.object),
                time: None,
                source: FrameSource::Npc,
                confidence: 100,
                negated: false,
            };
            self.tell(world, conv, &lctx, &frame, &mut ltb);
            let ldraft = std::mem::take(&mut ltb.draft);
            if mode == ConvMode::Spoken && !ldraft.parts.is_empty() {
                lines.push(Line {
                    speaker: ls,
                    text: realizer::join(&ldraft.parts),
                    marks: ldraft.marks,
                });
            }
            effects.extend(tb.effects);
            effects.extend(ltb.effects);
            std::mem::swap(&mut sp, &mut ls);
        }
        self.state.convs.remove(&conv);
        Turn {
            lines,
            effects,
            hints: InputHints::default(),
            ended: true,
            trace: None,
        }
    }

    // -----------------------------------------------------------------------
    // Отладка

    /// Подменить знания персонажа (консоль): выучить факт.
    pub fn debug_learn(&mut self, world: &dyn WorldView, who: CharId, fact: Fact) {
        let pack = self.pack.clone();
        let snap = world.character(who);
        self.state
            .persona_mut(&pack, who, snap.settlement, world.now());
        self.state.learn(&pack, who, fact);
    }

    /// Что знает персонаж (для консоли и редактора).
    /// Что персонаж знает сейчас. Если с ним ещё не говорили (личное состояние
    /// не создано), знания считаются по описанию персонажа в пакете.
    pub fn knowledge_of(&self, who: CharId) -> Vec<Fact> {
        let mut out = Vec::new();
        if self.state.personas.contains_key(&who) {
            self.state.known_facts(&self.pack, who, &mut out);
        } else {
            let mut tmp = self.state.clone();
            let settlement = self.pack.persona(who).and_then(|d| d.settlement);
            tmp.persona_mut(&self.pack, who, settlement, GameTime(0));
            tmp.known_facts(&self.pack, who, &mut out);
        }
        out
    }

    pub fn conversation(&self, id: ConvId) -> Option<&Conversation> {
        self.state.convs.get(&id)
    }

    /// Факт словами (для консоли): «барон — находится в — замок».
    pub fn show_fact(&self, f: &Fact) -> String {
        format!(
            "{} — {} — {} (день {}, достоверность {}{})",
            self.pack.concept(f.subject).name.nominative(),
            self.pack.relation(f.relation).key,
            self.pack.concept(f.object).name.nominative(),
            f.when.day(),
            f.certainty,
            f.source
                .map(|s| format!(", от: {}", self.pack.concept(s).name.nominative()))
                .unwrap_or_default()
        )
    }

    #[doc(hidden)]
    pub fn terms_show(t: &Terms) -> String {
        t.show()
    }
}

impl DialogState {
    pub fn hero_id(&self) -> Option<CharId> {
        self.hero_char
    }

    pub fn hero_id_set(&mut self, id: CharId) {
        self.hero_char = Some(id);
    }
}
