//! Шаг 2: набранный текст → фрейм.
//! Нормализация, служебные слова, составные названия, опечатки, акт и отношение,
//! ссылки «он/она/там», уверенность = доля распознанных слов.

use dlg_lang::Language;
use dlg_types::pack::dlg_lang_types::GGender;
use dlg_types::pack::{self, Pack};
use dlg_types::{Act, ConceptId, Frame, FrameSource, RelationId, TimeRef};

pub struct ParseCtx {
    pub last_subject: Option<ConceptId>,
    pub last_place: Option<ConceptId>,
    /// С кем говорят: «ты» без другого предмета — о нём.
    pub addressee: Option<ConceptId>,
    pub max_chars: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub frame: Frame,
    pub recognized: Vec<String>,
    pub unknown: Vec<String>,
    /// Исправленные опечатки: (набрано, понято как).
    pub fixed: Vec<(String, String)>,
    pub concepts: Vec<ConceptId>,
    /// В строке несколько предложений — разобрано первое.
    pub several: bool,
    pub too_long: bool,
    pub bye: bool,
}

/// Расстояние редактирования с перестановкой соседних букв (OSA).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m]
}

/// Допустимое расстояние зависит от длины слова.
pub fn allowed_typos(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

fn fuzzy<'a, I>(word: &str, keys: I) -> Option<(String, usize)>
where
    I: Iterator<Item = &'a String>,
{
    let len = word.chars().count();
    let max = allowed_typos(len);
    if max == 0 {
        return None;
    }
    let mut best: Option<(String, usize)> = None;
    for k in keys {
        let kl = k.chars().count();
        if kl.abs_diff(len) > max {
            continue;
        }
        let d = distance(word, k);
        if d <= max && best.as_ref().is_none_or(|(_, bd)| d < *bd) {
            best = Some((k.clone(), d));
        }
    }
    best
}

enum Tok {
    Concept(ConceptId),
    Act(Act, Option<RelationId>, bool),
    Rel(RelationId),
    Time(TimeRef),
    Bye,
}

fn classify(pack: &Pack, w: &str) -> Option<Tok> {
    let p = &pack.parser;
    if let Some(c) = p.acts.get(w) {
        return Some(Tok::Act(c.act, c.relation, c.open));
    }
    if let Some(r) = p.relations.get(w) {
        return Some(Tok::Rel(*r));
    }
    if let Some(t) = p.times.get(w) {
        return Some(Tok::Time(*t));
    }
    if p.bye.contains(w) {
        return Some(Tok::Bye);
    }
    if let Some(cs) = p.words.get(w)
        && let Some(&c) = cs.first()
    {
        return Some(Tok::Concept(c));
    }
    None
}

pub fn parse(pack: &Pack, lang: &dyn Language, text: &str, ctx: &ParseCtx) -> Parsed {
    let mut too_long = false;
    let mut text: String = text.to_string();
    if text.chars().count() > ctx.max_chars {
        text = text.chars().take(ctx.max_chars).collect();
        too_long = true;
    }
    // Один ввод — один фрейм: берём первое предложение.
    let sentences: Vec<&str> = text
        .split(['.', '!', '?', ';'])
        .filter(|s| !s.trim().is_empty())
        .collect();
    let several = sentences.len() > 1;
    let first = sentences.first().copied().unwrap_or("");
    let norm = lang.normalize(first);
    let words: Vec<String> = norm
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();

    let mut out = Parsed {
        frame: Frame::empty(FrameSource::Text),
        recognized: Vec::new(),
        unknown: Vec::new(),
        fixed: Vec::new(),
        concepts: Vec::new(),
        several,
        too_long,
        bye: false,
    };
    let mut act: Option<(Act, Option<RelationId>, bool)> = None;
    let mut relation: Option<RelationId> = None;
    let mut you_ref = false;
    let mut i = 0;
    while i < words.len() {
        // Составные названия первыми.
        let mut matched = false;
        for (ph, c) in &pack.parser.phrases {
            if i + ph.len() <= words.len() && words[i..i + ph.len()] == ph[..] {
                out.concepts.push(*c);
                out.recognized.push(ph.join(" "));
                i += ph.len();
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        let w = &words[i];
        i += 1;
        if pack.parser.negation.contains(w) {
            out.frame.negated = true;
            out.recognized.push(w.clone());
            continue;
        }
        if pack.parser.you.contains(w) {
            you_ref = true;
            if pack.parser.stop.contains(w) {
                out.recognized.push(w.clone());
                continue;
            }
        }
        if pack.parser.stop.contains(w) {
            continue;
        }
        if let Some(g) = pack.parser.pronouns.get(w) {
            let target = match g {
                None => ctx.last_place,
                Some(g) => ctx.last_subject.filter(|c| {
                    let cg = pack.concept(*c).name.gender;
                    cg == *g || (*g == GGender::M && cg == GGender::N)
                }),
            };
            if let Some(c) = target {
                out.concepts.push(c);
                out.recognized.push(w.clone());
            } else {
                // «он», когда не о ком: слово понято, но предмета нет.
                out.recognized.push(w.clone());
            }
            continue;
        }
        let tok = classify(pack, w).or_else(|| {
            let p = &pack.parser;
            let keys = p
                .words
                .keys()
                .chain(p.acts.keys())
                .chain(p.relations.keys());
            let (k, _) = fuzzy(w, keys)?;
            out.fixed.push((w.clone(), k.clone()));
            classify(pack, &k)
        });
        match tok {
            Some(Tok::Concept(c)) => {
                if !out.concepts.contains(&c) {
                    out.concepts.push(c);
                }
                out.recognized.push(w.clone());
            }
            Some(Tok::Act(a, r, open)) => {
                if act.is_none() || (act.is_some_and(|x| x.2) && !open) {
                    act = Some((a, r, open));
                }
                out.recognized.push(w.clone());
            }
            Some(Tok::Rel(r)) => {
                relation = Some(r);
                out.recognized.push(w.clone());
            }
            Some(Tok::Time(t)) => {
                out.frame.time = Some(t);
                out.recognized.push(w.clone());
            }
            Some(Tok::Bye) => {
                out.bye = true;
                out.recognized.push(w.clone());
            }
            None => out.unknown.push(w.clone()),
        }
    }
    let total = out.recognized.len() + out.unknown.len();
    out.frame.confidence = (out.recognized.len() * 100)
        .checked_div(total)
        .map_or(0, |v| v as u8);
    if out.concepts.is_empty()
        && you_ref
        && let Some(me) = ctx.addressee
    {
        // «Кому ты должен?» — вопрос о самом собеседнике.
        out.concepts.push(me);
    }
    out.frame.subject = out.concepts.first().copied();
    out.frame.object = out.concepts.get(1).copied();
    match act {
        Some((a, r, _open)) => {
            out.frame.act = Some(a);
            // Явное слово отношения точнее, чем отношение вопросительного слова:
            // «где живёт травница» — про жильё, а не про то, где она сейчас.
            out.frame.relation = relation.or(r);
        }
        None => {
            if relation.is_some() && out.concepts.len() >= 2 {
                // «купец возит контрабанду» — сообщение.
                out.frame.act = Some(Act::Tell);
                out.frame.relation = relation;
            } else if out.frame.subject.is_some() {
                // Предмет без акта — просьба рассказать о предмете.
                out.frame.act = Some(Act::Ask);
                out.frame.relation = relation;
            } else if out.bye {
                out.frame.act = Some(Act::Farewell);
            }
        }
    }
    // Порядок ролей по видам понятий отношения.
    if let Some(r) = out.frame.relation {
        let def = pack.relation(r);
        let fits = |c: ConceptId, kinds: &[pack::ConceptKind]| {
            kinds.is_empty() || kinds.contains(&pack.concept(c).kind)
        };
        match (out.frame.act, out.frame.subject, out.frame.object) {
            (Some(Act::Tell), Some(s), Some(o))
                if !fits(s, &def.s_kind) && fits(o, &def.s_kind) && fits(s, &def.o_kind) =>
            {
                out.frame.subject = Some(o);
                out.frame.object = Some(s);
            }
            (Some(Act::Ask), Some(s), None)
                if !def.s_kind.is_empty() && !fits(s, &def.s_kind) && fits(s, &def.o_kind) =>
            {
                // «Кто живёт в лесу?» — спрашивают о субъекте по объекту.
                out.frame.subject = None;
                out.frame.object = Some(s);
                return out;
            }
            _ => {}
        }
    }
    // Акт без предмета — последний предмет разговора.
    if out.frame.act.is_some()
        && out.frame.subject.is_none()
        && !matches!(out.frame.act, Some(Act::Greet | Act::Farewell))
    {
        out.frame.subject = ctx.last_subject;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_basics() {
        assert_eq!(distance("барон", "барон"), 0);
        assert_eq!(distance("барон", "баорн"), 1);
        assert_eq!(distance("барон", "брон"), 1);
        assert_eq!(distance("стражник", "стржаник"), 1);
        assert_eq!(allowed_typos(3), 0);
        assert_eq!(allowed_typos(5), 1);
        assert_eq!(allowed_typos(8), 2);
    }
}
