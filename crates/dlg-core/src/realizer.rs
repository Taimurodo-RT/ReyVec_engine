//! Шаг 5: план → текст. Шаблон описывает требования к формам, а не готовый текст.
//! Проходы: выбор шаблона, именование, морфология, склейка, модификаторы, отделка.

use std::collections::{BTreeMap, BTreeSet};

use dlg_lang::{Case, Gender, Language, Number};
use dlg_types::pack::dlg_lang_types::{GCase, GGender, GNumber, Tense};
use dlg_types::pack::{Attitude, ModKind, Pack, Part, Var};
use dlg_types::rng::Pcg32;
use dlg_types::{CharId, ConceptId, TemplateId};

fn count_nom(lang: &dyn Language, n: u64) -> (GCase, Number) {
    let (case, num) = lang.count_form(n);
    let gc = if case == Case::Nom {
        GCase::Nom
    } else {
        GCase::Gen
    };
    (gc, num)
}

pub fn l_case(c: GCase) -> Case {
    match c {
        GCase::Nom => Case::Nom,
        GCase::Gen => Case::Gen,
        GCase::Dat => Case::Dat,
        GCase::Acc => Case::Acc,
        GCase::Ins => Case::Ins,
        GCase::Prep => Case::Prep,
        GCase::Loc => Case::Loc,
    }
}

fn l_gender(g: GGender) -> Gender {
    match g {
        GGender::M => Gender::M,
        GGender::F => Gender::F,
        GGender::N => Gender::N,
        GGender::Plural => Gender::Plural,
    }
}

fn g_number(n: Number) -> GNumber {
    match n {
        Number::Sg => GNumber::Sg,
        Number::Pl => GNumber::Pl,
    }
}

/// Кого подставлять в переменные шаблона.
#[derive(Clone, Copy, Debug)]
pub struct Bind {
    pub s: Option<ConceptId>,
    pub o: Option<ConceptId>,
    pub x: Option<ConceptId>,
    pub me: CharId,
    pub you: CharId,
}

impl Bind {
    pub fn new(me: CharId, you: CharId) -> Bind {
        Bind {
            s: None,
            o: None,
            x: None,
            me,
            you,
        }
    }

    pub fn s(mut self, s: ConceptId) -> Bind {
        self.s = Some(s);
        self
    }

    pub fn o(mut self, o: ConceptId) -> Bind {
        self.o = Some(o);
        self
    }

    pub fn x(mut self, x: Option<ConceptId>) -> Bind {
        self.x = x;
        self
    }

    fn get(&self, v: Var) -> Option<ConceptId> {
        match v {
            Var::S => self.s,
            Var::O => self.o,
            Var::X => self.x,
            Var::Me => Some(self.me),
            Var::You => Some(self.you),
            Var::C(c) => Some(c),
        }
    }
}

/// Генератор фраз одной реплики: помнит, кто уже назван (для местоимений).
pub struct Realizer<'a> {
    pub pack: &'a Pack,
    pub lang: &'a dyn Language,
    pub opinions: Option<&'a BTreeMap<ConceptId, i32>>,
    pub mentioned: BTreeSet<ConceptId>,
}

impl<'a> Realizer<'a> {
    pub fn new(
        pack: &'a Pack,
        lang: &'a dyn Language,
        opinions: Option<&'a BTreeMap<ConceptId, i32>>,
    ) -> Self {
        Realizer {
            pack,
            lang,
            opinions,
            mentioned: BTreeSet::new(),
        }
    }

    /// Название по отношению говорящего: «его милость» при уважении, прозвище при неприязни.
    pub fn name_forms(&self, c: ConceptId, force_name: bool) -> &'a dlg_types::pack::Forms {
        let concept = self.pack.concept(c);
        if !force_name && let Some(op) = self.opinions.and_then(|o| o.get(&c)) {
            let want = if *op >= 30 {
                Some(Attitude::Respect)
            } else if *op <= -30 {
                Some(Attitude::Rude)
            } else {
                None
            };
            if let Some(w) = want
                && let Some(v) = concept.names.iter().find(|n| n.attitude == w)
            {
                return &v.forms;
            }
        }
        &concept.name
    }

    fn agreement(&self, c: ConceptId, b: &Bind) -> (Gender, Number, bool) {
        let concept = self.pack.concept(c);
        let f = &concept.name;
        let _ = b;
        // Группа («разбойник» в словаре) говорится во множественном: «разбойники засели».
        if concept.kind == dlg_types::pack::ConceptKind::Group {
            return (Gender::Plural, Number::Pl, f.animate);
        }
        let g = l_gender(f.gender);
        (g, g.number(), f.animate)
    }

    /// Собрать текст шаблона.
    pub fn render(&mut self, t: TemplateId, b: &Bind) -> String {
        let tpl = &self.pack.templates[t.index()];
        let mut pieces: Vec<(String, bool, Option<ConceptId>)> =
            Vec::with_capacity(tpl.parts.len());
        let mut after_prep = false;
        for part in &tpl.parts {
            let piece = match part {
                Part::Lit(s) => {
                    // Пробел между предлогом и словом не отменяет «после предлога».
                    if !s.trim().is_empty() {
                        after_prep = false;
                    }
                    (s.clone(), false, None)
                }
                Part::Prep(p) => {
                    after_prep = true;
                    (p.clone(), true, None)
                }
                Part::Slot {
                    var,
                    case,
                    number,
                    force_name,
                } => {
                    let ap = after_prep;
                    after_prep = false;
                    let Some(c) = b.get(*var) else {
                        pieces.push(("…".into(), false, None));
                        continue;
                    };
                    let case = l_case(*case);
                    let text = if c == b.me && !matches!(var, Var::C(_)) && *var != Var::S {
                        self.lang.personal(1, case)
                    } else if c == b.you && !matches!(var, Var::C(_)) {
                        self.lang.personal(2, case)
                    } else if !force_name && self.mentioned.contains(&c) && number.is_none() {
                        let (g, n, _) = self.agreement(c, b);
                        self.lang.pronoun(g, n, case, ap)
                    } else {
                        self.mentioned.insert(c);
                        let f = self.name_forms(c, *force_name);
                        let group =
                            self.pack.concept(c).kind == dlg_types::pack::ConceptKind::Group;
                        let n = number.unwrap_or(if group {
                            GNumber::Pl
                        } else {
                            g_number(l_gender(f.gender).number())
                        });
                        let gc = match case {
                            Case::Nom => GCase::Nom,
                            Case::Gen => GCase::Gen,
                            Case::Dat => GCase::Dat,
                            Case::Acc => GCase::Acc,
                            Case::Ins => GCase::Ins,
                            Case::Prep => GCase::Prep,
                            Case::Loc => GCase::Loc,
                        };
                        f.get(gc, n).to_string()
                    };
                    (text, false, Some(c))
                }
                Part::Verb { verb, tense, agree } => {
                    after_prep = false;
                    let v = &self.pack.verbs[verb.index()];
                    let (g, n, _) = b
                        .get(*agree)
                        .map_or((Gender::M, Number::Sg, false), |c| self.agreement(c, b));
                    let idx = match (n, g) {
                        (Number::Pl, _) | (_, Gender::Plural) => 3,
                        (_, Gender::M) => 0,
                        (_, Gender::F) => 1,
                        (_, Gender::N) => 2,
                    };
                    let text = match tense {
                        Tense::Past => v.past.get(idx).cloned().unwrap_or_default(),
                        Tense::Present => {
                            let i = usize::from(idx == 3);
                            v.present
                                .get(i)
                                .cloned()
                                .unwrap_or_else(|| v.infinitive.clone())
                        }
                        Tense::Infinitive => v.infinitive.clone(),
                    };
                    (text, false, None)
                }
                Part::Adj { adj, agree, case } => {
                    after_prep = false;
                    let a = &self.pack.adjs[adj.index()];
                    let (g, n, anim) = b
                        .get(*agree)
                        .map_or((Gender::M, Number::Sg, false), |c| self.agreement(c, b));
                    let gi = match (n, g) {
                        (Number::Pl, _) | (_, Gender::Plural) => 3,
                        (_, Gender::M) => 0,
                        (_, Gender::F) => 1,
                        (_, Gender::N) => 2,
                    };
                    let mut c = l_case(*case);
                    if c == Case::Acc && anim && (gi == 0 || gi == 3) {
                        c = Case::Gen;
                    }
                    (a.forms[gi * 6 + c.index()].clone(), false, None)
                }
                Part::Count { n, noun, case } => {
                    after_prep = false;
                    let f = &self.pack.concept(*noun).name;
                    let one = n % 10 == 1 && n % 100 != 11;
                    let (gc, num) = match case {
                        // «5 монет», «2 монеты», «1 монета»; вин. неодуш. так же.
                        GCase::Nom => count_nom(self.lang, *n),
                        GCase::Acc if !f.animate => count_nom(self.lang, *n),
                        // Одушевлённые: «одного разбойника», «пять разбойников».
                        GCase::Acc => {
                            if one {
                                (GCase::Acc, Number::Sg)
                            } else {
                                (GCase::Gen, Number::Pl)
                            }
                        }
                        // Косвенные: слово в том же падеже, число по последней цифре.
                        c => (*c, if one { Number::Sg } else { Number::Pl }),
                    };
                    (
                        format!("{n} {}", f.get(gc, g_number(num))),
                        false,
                        Some(*noun),
                    )
                }
            };
            pieces.push(piece);
        }
        // Предлоги: форма по следующему слову.
        let mut out = String::new();
        for i in 0..pieces.len() {
            let (text, is_prep, _) = &pieces[i];
            if *is_prep {
                let next = pieces[i + 1..]
                    .iter()
                    .map(|(t, _, _)| t.trim_start())
                    .find(|t| !t.is_empty())
                    .unwrap_or("");
                let word: String = next.chars().take_while(|c| c.is_alphabetic()).collect();
                // {где} {куда} {откуда}: предлог по месту («на мельнице», «в замке»).
                let on = pieces[i + 1..]
                    .iter()
                    .find_map(|(_, _, c)| *c)
                    .is_some_and(|c| self.pack.concept(c).on);
                let base = self.lang.place_preposition(text, on).unwrap_or(text);
                out.push_str(&self.lang.preposition(base, &word));
            } else {
                out.push_str(text);
            }
        }
        out
    }
}

/// Сделать предложение: заглавная буква и точка в конце.
pub fn sentence(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let mut cs = s.chars();
    let mut out: String = cs
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    out.push_str(cs.as_str());
    if !out.ends_with(['.', '!', '?', '…']) {
        out.push('.');
    }
    out
}

/// Склеить предложения реплики.
pub fn join(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .map(|p| sentence(p))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ступень модификатора по состоянию персонажа (1..=3), 0 — не действует.
pub fn modifier_step(steps: &[String], value: Option<&str>) -> usize {
    match value {
        Some(v) => steps.iter().position(|s| s == v).map_or(0, |i| i + 1),
        None => 0,
    }
}

/// Применить модификаторы к готовой реплике.
/// Порядок: (замена слов — уже при именовании), усечение, вставка, разрыв, пунктуация.
pub fn apply_modifiers(
    pack: &Pack,
    text: &str,
    kind: &str,
    state: &dyn Fn(&str) -> Option<String>,
    manner: &[String],
    rng: &mut Pcg32,
    notes: &mut Vec<String>,
) -> String {
    let mut text = text.to_string();
    let order = [
        ModKind::Truncate,
        ModKind::InsertStart,
        ModKind::InsertEnd,
        ModKind::Break,
        ModKind::Exclaim,
    ];
    for kind_now in order {
        for m in pack.modifiers.iter().filter(|m| m.kind == kind_now) {
            if m.incompatible.iter().any(|k| k == kind) {
                continue;
            }
            if !m.manner.is_empty() && !m.manner.iter().any(|x| manner.contains(x)) {
                continue;
            }
            let step = modifier_step(&m.steps, state(&m.state_key).as_deref());
            if step == 0 {
                continue;
            }
            let freq = m.freq.get(step - 1).copied().unwrap_or(50);
            if !rng.chance(freq) {
                continue;
            }
            notes.push(format!("модификатор {} (ступень {step})", m.key));
            text = match m.kind {
                ModKind::Truncate => {
                    let first = text
                        .split_inclusive(['.', '!', '?'])
                        .next()
                        .unwrap_or(&text)
                        .to_string();
                    first.trim().to_string()
                }
                ModKind::InsertStart => {
                    let ins = pick(&m.texts, rng);
                    let mut cs = text.chars();
                    let rest: String = match cs.next() {
                        Some(c) => c.to_lowercase().chain(cs).collect(),
                        None => String::new(),
                    };
                    format!("{ins} {rest}")
                }
                ModKind::InsertEnd => {
                    let ins = pick(&m.texts, rng);
                    let (body, end) = split_end(&text);
                    format!("{body}{ins}{end}")
                }
                ModKind::Break => {
                    let words: Vec<&str> = text.split(' ').collect();
                    let mut out = String::new();
                    for (i, w) in words.iter().enumerate() {
                        out.push_str(w);
                        if i + 1 < words.len() {
                            if i % 3 == 1 && !w.ends_with(['.', ',', '!', '?']) {
                                out.push_str("… ");
                            } else {
                                out.push(' ');
                            }
                        }
                    }
                    out
                }
                ModKind::Exclaim => {
                    let (body, end) = split_end(&text);
                    if end == "." { format!("{body}!") } else { text }
                }
            };
        }
    }
    text
}

fn pick(texts: &[String], rng: &mut Pcg32) -> String {
    if texts.is_empty() {
        return String::new();
    }
    texts[rng.below(texts.len() as u32) as usize].clone()
}

/// Разделить «Текст.» на «Текст» и «.» (последнее предложение).
fn split_end(text: &str) -> (&str, &str) {
    let t = text.trim_end();
    match t.char_indices().last() {
        Some((i, c)) if ['.', '!', '?', '…'].contains(&c) => (&t[..i], &t[i..]),
        _ => (t, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_and_join() {
        assert_eq!(sentence("барон в замке"), "Барон в замке.");
        assert_eq!(join(&["да".into(), "ну что ж!".into()]), "Да. Ну что ж!");
    }

    #[test]
    fn split_end_works() {
        assert_eq!(split_end("Он в замке."), ("Он в замке", "."));
        assert_eq!(split_end("Он в замке"), ("Он в замке", ""));
    }
}
