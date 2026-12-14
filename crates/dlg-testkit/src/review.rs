//! Прогон реплик жителей и проверки-линтеры (Рч.6г).
//!
//! Перебираются все жители набора, все темы, доверие −50, 0, 30, 80 и три тона (спокоен,
//! зол, пьян). Каждая реплика проходит проверки: нет незаполненных шаблонов, двойных
//! пробелов и повторов слова подряд; заглавная в начале и знак в конце; предлог в верной
//! форме (об амулете, со стражником); прошедшее время после «я» по роду говорящего.
//! Из прогона берётся выборка для глаз носителя языка.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use dlg_core::DialogSystem;
use dlg_lang::Language;
use dlg_types::pack::Pack;
use dlg_types::pack::dlg_lang_types::GGender;
use dlg_types::*;

use crate::{Bench, FixtureWorld, build_content};

/// Одна реплика прогона.
#[derive(Clone, Debug)]
pub struct Reply {
    pub who: String,
    pub trust: i32,
    pub tone: &'static str,
    /// Что спросили: «приветствие», «прощание» или ключ темы.
    pub asked: String,
    pub text: String,
}

/// Найденная проблема.
#[derive(Clone, Debug)]
pub struct Lint {
    pub reply: usize,
    pub problem: String,
}

pub struct Sweep {
    pub replies: Vec<Reply>,
    pub lints: Vec<Lint>,
}

pub const TRUSTS: [i32; 4] = [-50, 0, 30, 80];
/// Тон: подпись и состояние жителя (ключ, значение).
pub const TONES: [(&str, Option<(&str, &str)>); 3] = [
    ("спокоен", None),
    ("зол", Some(("mood", "зол"))),
    ("пьян", Some(("drunk", "пьян"))),
];

/// Прогнать всех жителей набора по всем темам.
pub fn sweep(content: &Path) -> Result<Sweep, String> {
    let (pack, _) = build_content(content)?;
    let lang = dlg_core::language_for(&pack.lang);
    let fixture = std::fs::read_to_string(content.join("fixture.ron"))
        .map_err(|e| format!("fixture.ron: {e}"))?;
    let topics: Vec<ConceptId> = (0..pack.concepts.len())
        .map(|i| ConceptId(i as u32))
        .filter(|&c| pack.concept(c).topic)
        .collect();
    let past = past_forms(&pack);
    let mut replies = Vec::new();
    let mut lints = Vec::new();
    for persona in &pack.personas {
        let who = persona.who;
        let gender = pack.concept(who).name.gender;
        for (ti, &trust) in TRUSTS.iter().enumerate() {
            for (ni, &(tone, state)) in TONES.iter().enumerate() {
                let seed = 1 + who.0 as u64 * 16 + ti as u64 * 4 + ni as u64;
                let mut b = bench(pack.clone(), &fixture, seed)?;
                let hero = b.world.hero;
                b.world.set_trust(who, hero, trust);
                if let Some((k, v)) = state {
                    b.world.set_state(who, k, Some(v));
                }
                let mut push = |asked: String, t: &Turn, lints: &mut Vec<Lint>| {
                    for line in t.lines.iter().filter(|l| l.speaker == who) {
                        let idx = replies.len();
                        for problem in lint_text(lang.as_ref(), &past, gender, &line.text) {
                            lints.push(Lint {
                                reply: idx,
                                problem,
                            });
                        }
                        replies.push(Reply {
                            who: pack.concept(who).key.clone(),
                            trust,
                            tone,
                            asked: asked.clone(),
                            text: line.text.clone(),
                        });
                    }
                };
                let (conv, hello) = b.talk(&pack.concept(who).key);
                push("приветствие".into(), &hello, &mut lints);
                for &topic in &topics {
                    if topic == who {
                        continue;
                    }
                    let t = b.send(conv, PlayerInput::Topic(topic));
                    push(pack.concept(topic).key.clone(), &t, &mut lints);
                    if t.ended {
                        break;
                    }
                }
                let bye = b.send(conv, PlayerInput::Bye);
                push("прощание".into(), &bye, &mut lints);
            }
        }
    }
    Ok(Sweep { replies, lints })
}

fn bench(pack: Arc<Pack>, fixture: &str, seed: u64) -> Result<Bench, String> {
    let world = FixtureWorld::from_str(pack.clone(), fixture)?;
    let mut sys = DialogSystem::from_pack(pack, seed);
    sys.set_hero(world.hero);
    Ok(Bench {
        sys,
        world,
        content: Default::default(),
    })
}

/// Формы прошедшего времени: (мужская, женская) из словаря набора и самые частые глаголы.
pub struct PastForms {
    masc: BTreeSet<String>,
    fem: BTreeSet<String>,
}

pub fn past_forms(pack: &Pack) -> PastForms {
    let mut masc = BTreeSet::new();
    let mut fem = BTreeSet::new();
    for v in &pack.verbs {
        if v.past.len() == 4 {
            masc.insert(v.past[0].to_lowercase());
            fem.insert(v.past[1].to_lowercase());
        }
    }
    for (m, f) in [
        ("был", "была"),
        ("видел", "видела"),
        ("слышал", "слышала"),
        ("знал", "знала"),
        ("сказал", "сказала"),
        ("говорил", "говорила"),
        ("жил", "жила"),
        ("служил", "служила"),
        ("понял", "поняла"),
        ("пришёл", "пришла"),
        ("ушёл", "ушла"),
        ("выследил", "выследила"),
        ("задолжал", "задолжала"),
        ("должен", "должна"),
        ("рад", "рада"),
        ("готов", "готова"),
    ] {
        masc.insert(m.into());
        fem.insert(f.into());
    }
    PastForms { masc, fem }
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphabetic() || c == '-' || c == 'ё'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Проверить одну реплику. Пустой список — замечаний нет.
pub fn lint_text(
    lang: &dyn Language,
    past: &PastForms,
    speaker: GGender,
    text: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    if text.trim().is_empty() {
        out.push("пустая реплика".into());
        return out;
    }
    if text.contains(['[', ']', '{', '}']) {
        out.push("незаполненный шаблон".into());
    }
    if text.contains("  ") {
        out.push("двойной пробел".into());
    }
    if text != text.trim() {
        out.push("пробел в начале или в конце".into());
    }
    for p in [" ,", " .", " !", " ?", " :", " ;"] {
        if text.contains(p) {
            out.push(format!("пробел перед «{}»", p.trim()));
        }
    }
    let chars: Vec<char> = text.chars().collect();
    for w in chars.windows(2) {
        if matches!(w[0], ',' | ';' | ':') && w[1].is_alphabetic() {
            out.push(format!("нет пробела после «{}»", w[0]));
            break;
        }
    }
    let first = chars
        .iter()
        .find(|c| !matches!(c, '«' | '"' | '—' | '-' | ' ' | '('));
    if first.is_some_and(|c| c.is_alphabetic() && c.is_lowercase()) {
        out.push("строчная буква в начале".into());
    }
    let last = chars
        .iter()
        .rev()
        .find(|c| !matches!(c, '»' | '"' | ')' | ' '));
    if !last.is_some_and(|c| matches!(c, '.' | '!' | '?' | '…')) {
        out.push("нет знака в конце".into());
    }
    // Заглавная после конца предложения.
    for (i, w) in chars.windows(3).enumerate() {
        // После многоточия строчная — норма: «Бывай... ик.»
        let ellipsis = w[0] == '.' && i > 0 && chars[i - 1] == '.';
        if matches!(w[0], '.' | '!' | '?') && !ellipsis && w[1] == ' ' && w[2].is_lowercase() {
            out.push("строчная буква после точки".into());
            break;
        }
    }
    let ws = words(text);
    for pair in ws.windows(2) {
        if pair[0] == pair[1] && pair[0] != "ик" {
            out.push(format!("слово подряд дважды: «{}»", pair[0]));
        }
    }
    // Предлог перед словом: о/об/обо, с/со, в/во, к/ко.
    let raw: Vec<&str> = text.split_whitespace().collect();
    for pair in raw.windows(2) {
        let prep = pair[0].to_lowercase();
        let base = match prep.as_str() {
            "о" | "об" | "обо" => "о",
            "с" | "со" => "с",
            "в" | "во" => "в",
            "к" | "ко" => "к",
            _ => continue,
        };
        let next: String = pair[1]
            .chars()
            .take_while(|c| c.is_alphabetic() || *c == '-')
            .collect();
        if next.is_empty() {
            continue; // «О, …» — восклицание, а не предлог
        }
        let want = lang.preposition(base, &next);
        if want != prep {
            out.push(format!("«{prep} {next}» — нужно «{want} {next}»"));
        }
    }
    // Прошедшее время рядом с «я» — по роду говорящего.
    for sentence in text.split(['.', '!', '?', '…']) {
        let sw = words(sentence);
        if !sw.iter().any(|w| w == "я") {
            continue;
        }
        let wrong = match speaker {
            GGender::F => &past.masc,
            GGender::M => &past.fem,
            _ => continue,
        };
        if let Some(w) = sw.iter().find(|w| wrong.contains(*w)) {
            out.push(format!("«я … {w}» не по роду говорящего"));
        }
    }
    out
}

/// Выборка для отсмотра: около `n` реплик, равномерно по прогону, без повторов текста.
pub fn sample(s: &Sweep, n: usize) -> String {
    let mut seen = BTreeSet::new();
    let unique: Vec<&Reply> = s
        .replies
        .iter()
        .filter(|r| seen.insert(r.text.clone()))
        .collect();
    let step = (unique.len() / n.max(1)).max(1);
    let mut out = String::new();
    for r in unique.iter().step_by(step).take(n) {
        out += &format!(
            "{} · доверие {} · {} · {}\n  {}\n",
            r.who, r.trust, r.tone, r.asked, r.text
        );
    }
    out
}

/// Сводка прогона и первые `limit` замечаний.
pub fn summary(s: &Sweep, limit: usize) -> String {
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for l in &s.lints {
        let kind = l
            .problem
            .split('«')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        *kinds.entry(kind).or_default() += 1;
    }
    let mut out = format!(
        "Реплик: {}, разных: {}, замечаний: {}\n",
        s.replies.len(),
        s.replies
            .iter()
            .map(|r| r.text.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        s.lints.len()
    );
    for (k, n) in &kinds {
        out += &format!("  {n} × {k}\n");
    }
    let mut shown = BTreeSet::new();
    for l in s
        .lints
        .iter()
        .filter(|l| shown.insert((s.replies[l.reply].text.clone(), l.problem.clone())))
        .take(limit)
    {
        let r = &s.replies[l.reply];
        out += &format!(
            "  {} ({} · доверие {} · {}): {}\n    {}\n",
            r.who, r.asked, r.trust, r.tone, l.problem, r.text
        );
    }
    out
}
