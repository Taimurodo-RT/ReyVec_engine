//! Инструмент подготовки данных.
//!
//! Сливает слои (ядро → жанр → автор) операциями «добавить, заменить, убрать»,
//! строит все формы слов, индекс парсера, компилирует шаблоны и правила,
//! проверяет дыры в данных и пишет пакет `.dlgpack`.

pub mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use dlg_lang::{Case, Gender, Language, Number};
use dlg_types::pack::dlg_lang_types::{GCase, GGender, GNumber, Tense};
use dlg_types::pack::*;
use dlg_types::*;
use source::*;

/// Итог сборки: пакет и отчёт.
pub struct Build {
    pub pack: Pack,
    pub report: Report,
}

#[derive(Debug, Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub stats: Vec<(String, usize)>,
    /// Темы, на которые есть только общий ответ.
    pub generic_only: Vec<String>,
    /// «Дыры» в содержимом: не ошибки, но игрок их заметит.
    pub holes: Vec<String>,
}

impl Report {
    pub fn print(&self) -> String {
        let mut s = String::new();
        for (k, v) in &self.stats {
            s += &format!("  {k}: {v}\n");
        }
        if !self.generic_only.is_empty() {
            s += &format!(
                "  темы только с общим ответом ({}): {}\n",
                self.generic_only.len(),
                self.generic_only.join(", ")
            );
        }
        for w in &self.warnings {
            s += &format!("предупреждение: {w}\n");
        }
        for h in &self.holes {
            s += &format!("дыра: {h}\n");
        }
        for e in &self.errors {
            s += &format!("ошибка: {e}\n");
        }
        s
    }
}

pub use dlg_types::pack::{decode, encode};

/// Язык по коду.
pub fn language(code: &str) -> Option<Box<dyn Language>> {
    match code {
        "ru" => Some(Box::new(dlg_lang_ru::Russian)),
        "en" => Some(Box::new(dlg_lang_en::English)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Слияние слоёв

struct Entry<T> {
    item: T,
    level: u8,
    origin: String,
}

/// Упорядоченный по первому появлению набор сущностей с ключами.
struct Ordered<T> {
    order: Vec<String>,
    map: BTreeMap<String, Entry<T>>,
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Ordered {
            order: Vec::new(),
            map: BTreeMap::new(),
        }
    }
}

impl<T> Ordered<T> {
    fn put(
        &mut self,
        key: String,
        item: T,
        replace: bool,
        level: u8,
        origin: &str,
        errors: &mut Vec<String>,
    ) {
        match (self.map.contains_key(&key), replace) {
            (true, false) => errors.push(format!(
                "{origin}: «{key}» уже есть ({}); чтобы заменить, добавьте replace: true",
                self.map[&key].origin
            )),
            (false, true) => errors.push(format!(
                "{origin}: replace для «{key}», но такого ключа в нижних слоях нет"
            )),
            (true, true) => {
                self.map.insert(
                    key,
                    Entry {
                        item,
                        level,
                        origin: origin.into(),
                    },
                );
            }
            (false, false) => {
                self.order.push(key.clone());
                self.map.insert(
                    key,
                    Entry {
                        item,
                        level,
                        origin: origin.into(),
                    },
                );
            }
        }
    }

    fn remove(&mut self, key: &str) -> bool {
        if self.map.remove(key).is_some() {
            self.order.retain(|k| k != key);
            true
        } else {
            false
        }
    }

    fn iter(&self) -> impl Iterator<Item = (&String, &Entry<T>)> {
        self.order.iter().map(|k| (k, &self.map[k]))
    }
}

#[derive(Default)]
struct Merged {
    concepts: Ordered<ConceptSrc>,
    relations: Ordered<RelationSrc>,
    verbs: Ordered<VerbSrc>,
    adjs: Ordered<AdjSrc>,
    phrases: BTreeMap<String, Vec<(TemplateSrc, String)>>,
    rules: Ordered<RuleSrc>,
    scenes: Ordered<SceneSrc>,
    personas: Ordered<PersonaSrc>,
    settlements: Ordered<SettlementSrc>,
    plots: Ordered<PlotSrc>,
    modifiers: Ordered<ModifierSrc>,
    parser: ParserSrc,
    params: BTreeMap<String, ron::Value>,
}

fn ron_options() -> ron::Options {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .with_default_extension(ron::extensions::Extensions::UNWRAP_NEWTYPES)
}

/// Собрать пакет из папок слоёв (в порядке наложения).
pub fn build_from_dirs(dirs: &[PathBuf]) -> Build {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut merged = Merged::default();
    let mut layers: Vec<String> = Vec::new();
    let mut lang = None;
    let mut sources: Vec<(String, String)> = Vec::new();
    for dir in dirs {
        let manifest_path = dir.join("layer.ron");
        let manifest: LayerManifest = match std::fs::read_to_string(&manifest_path)
            .map_err(|e| e.to_string())
            .and_then(|t| ron_options().from_str(&t).map_err(|e| e.to_string()))
        {
            Ok(m) => m,
            Err(e) => {
                errors.push(format!("{}: {e}", manifest_path.display()));
                continue;
            }
        };
        for req in &manifest.requires {
            if !layers.contains(req) {
                errors.push(format!(
                    "слой {}@{} написан под {req}, а загружены: {}",
                    manifest.name,
                    manifest.version,
                    if layers.is_empty() {
                        "ничего".to_string()
                    } else {
                        layers.join(", ")
                    }
                ));
            }
        }
        if let Some(l) = &manifest.lang {
            lang = Some(l.clone());
        }
        layers.push(format!("{}@{}", manifest.name, manifest.version));
        let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension().is_some_and(|x| x == "ron")
                        && p.file_name().is_some_and(|n| n != "layer.ron")
                })
                .collect(),
            Err(e) => {
                errors.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        files.sort();
        for f in files {
            let text = match std::fs::read_to_string(&f) {
                Ok(t) => t,
                Err(e) => {
                    errors.push(format!("{}: {e}", f.display()));
                    continue;
                }
            };
            let origin = format!(
                "{}/{}",
                manifest.name,
                f.file_name().unwrap_or_default().to_string_lossy()
            );
            match ron_options().from_str::<SourceFile>(&text) {
                Ok(src) => merge(&mut merged, src, manifest.level, &origin, &mut errors),
                Err(e) => errors.push(format!("{origin}: {e}")),
            }
            sources.push((origin, text));
        }
    }
    let lang_code = lang.unwrap_or_else(|| "ru".into());
    let Some(language) = language(&lang_code) else {
        errors.push(format!("неизвестный язык «{lang_code}»"));
        return Build {
            pack: empty_pack(),
            report: Report {
                errors,
                ..Default::default()
            },
        };
    };
    let mut b = compile(
        merged,
        layers,
        &lang_code,
        language.as_ref(),
        errors,
        &mut warnings,
    );
    for list in [
        &mut b.report.errors,
        &mut b.report.warnings,
        &mut b.report.holes,
    ] {
        for m in list.iter_mut() {
            *m = locate(m, &sources);
        }
    }
    b
}

/// Привязать сообщение к строке исходника: «demo/world.ron:42: …» и сама строка.
/// Ищется первый ключ в «ёлочках» в файле, названном в начале сообщения
/// (или во всех файлах, если файл не назван).
pub fn locate(msg: &str, sources: &[(String, String)]) -> String {
    // Позиция от парсера RON: «file: 12:5: …».
    let key = msg
        .split('«')
        .nth(1)
        .and_then(|r| r.split('»').next())
        .filter(|k| !k.is_empty());
    let named = sources
        .iter()
        .find(|(o, _)| msg.starts_with(&format!("{o}: ")));
    let ron_pos = named.and_then(|(o, text)| {
        let rest = &msg[o.len() + 2..];
        let (pos, _) = rest.split_once(": ")?;
        let (l, _) = pos.split_once(':')?;
        let l: usize = l.parse().ok()?;
        Some((o, l, text.lines().nth(l.checked_sub(1)?)?.to_string()))
    });
    if let Some((o, l, line)) = ron_pos {
        let rest = &msg[o.len() + 2..];
        return format!("{o}:{rest}\n    {l:>4} | {}", line.trim_end());
    }
    let _ = key;
    // Ключи сообщения с конца: последний обычно самый точный («…неизвестное «x»»).
    let keys: Vec<&str> = msg
        .split('«')
        .skip(1)
        .filter_map(|r| r.split('»').next())
        .filter(|k| !k.is_empty())
        .collect();
    let pool: Vec<&(String, String)> = match named {
        Some(n) => vec![n],
        None => sources.iter().collect(),
    };
    for key in keys.iter().rev() {
        let needle = format!("\"{key}\"");
        for (o, text) in &pool {
            if let Some((i, line)) = text.lines().enumerate().find(|(_, l)| l.contains(&needle)) {
                let body = msg.strip_prefix(&format!("{o}: ")).unwrap_or(msg);
                return format!("{o}:{}: {body}\n    {:>4} | {}", i + 1, i + 1, line.trim());
            }
        }
    }
    msg.to_string()
}

fn merge(m: &mut Merged, src: SourceFile, level: u8, origin: &str, errors: &mut Vec<String>) {
    for c in src.concepts {
        m.concepts
            .put(c.key.clone(), c.clone(), c.replace, level, origin, errors);
    }
    for r in src.relations {
        m.relations
            .put(r.key.clone(), r.clone(), r.replace, level, origin, errors);
    }
    for v in src.verbs {
        m.verbs.put(v.key.clone(), v, false, level, origin, errors);
    }
    for a in src.adjs {
        m.adjs.put(a.key.clone(), a, false, level, origin, errors);
    }
    for p in src.phrases {
        let list = m.phrases.entry(p.kind.clone()).or_default();
        if p.replace {
            list.clear();
        }
        list.extend(p.templates.into_iter().map(|t| (t, origin.to_string())));
    }
    for r in src.rules {
        m.rules
            .put(r.key.clone(), r.clone(), r.replace, level, origin, errors);
    }
    for s in src.scenes {
        m.scenes
            .put(s.key.clone(), s.clone(), s.replace, level, origin, errors);
    }
    for p in src.personas {
        m.personas
            .put(p.who.clone(), p.clone(), p.replace, level, origin, errors);
    }
    for s in src.settlements {
        m.settlements
            .put(s.id.clone(), s.clone(), s.replace, level, origin, errors);
    }
    for p in src.plots {
        m.plots
            .put(p.key.clone(), p.clone(), p.replace, level, origin, errors);
    }
    for md in src.modifiers {
        m.modifiers.put(
            md.key.clone(),
            md.clone(),
            md.replace,
            level,
            origin,
            errors,
        );
    }
    if let Some(p) = src.parser {
        m.parser.stop.extend(p.stop);
        m.parser.acts.extend(p.acts);
        m.parser.pronouns.extend(p.pronouns);
        m.parser.times.extend(p.times);
        m.parser.bye.extend(p.bye);
        m.parser.negation.extend(p.negation);
        m.parser.you.extend(p.you);
    }
    for (k, v) in src.params {
        m.params.insert(k, v);
    }
    for key in src.remove {
        let removed = m.concepts.remove(&key)
            | m.relations.remove(&key)
            | m.rules.remove(&key)
            | m.scenes.remove(&key)
            | m.personas.remove(&key)
            | m.plots.remove(&key)
            | m.modifiers.remove(&key)
            | m.settlements.remove(&key)
            | m.phrases.remove(&key).is_some();
        if !removed {
            errors.push(format!("{origin}: remove «{key}», но такого ключа нет"));
        }
    }
}

fn empty_pack() -> Pack {
    Pack {
        format: PACK_FORMAT,
        lang: String::new(),
        layers: Vec::new(),
        concepts: Vec::new(),
        relations: Vec::new(),
        verbs: Vec::new(),
        adjs: Vec::new(),
        templates: Vec::new(),
        phrases: BTreeMap::new(),
        rules: Vec::new(),
        rule_index: BTreeMap::new(),
        scenes: Vec::new(),
        personas: Vec::new(),
        settlements: Vec::new(),
        plots: Vec::new(),
        modifiers: Vec::new(),
        parser: ParserIndex::default(),
        params: Params::default(),
    }
}

// ---------------------------------------------------------------------------
// Компиляция

pub fn g_case(c: Case) -> GCase {
    match c {
        Case::Nom => GCase::Nom,
        Case::Gen => GCase::Gen,
        Case::Dat => GCase::Dat,
        Case::Acc => GCase::Acc,
        Case::Ins => GCase::Ins,
        Case::Prep => GCase::Prep,
        Case::Loc => GCase::Loc,
    }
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

pub fn g_gender(g: Gender) -> GGender {
    match g {
        Gender::M => GGender::M,
        Gender::F => GGender::F,
        Gender::N => GGender::N,
        Gender::Plural => GGender::Plural,
    }
}

pub fn l_gender(g: GGender) -> Gender {
    match g {
        GGender::M => Gender::M,
        GGender::F => Gender::F,
        GGender::N => Gender::N,
        GGender::Plural => Gender::Plural,
    }
}

pub fn l_number(n: GNumber) -> Number {
    match n {
        GNumber::Sg => Number::Sg,
        GNumber::Pl => Number::Pl,
    }
}

fn parse_gender(s: &str) -> Option<GGender> {
    Some(match s {
        "м" | "m" => GGender::M,
        "ж" | "f" => GGender::F,
        "с" | "n" => GGender::N,
        "мн" | "pl" => GGender::Plural,
        _ => return None,
    })
}

/// Построить формы названия: парадигма языка + исключения + род согласования.
pub fn make_forms(
    lang: &dyn Language,
    text: &str,
    index: &str,
    overrides: &BTreeMap<String, String>,
    agree: &Option<String>,
) -> Result<Forms, String> {
    let p = lang.noun(text, index).map_err(|e| e.0)?;
    let mut forms = p.forms.clone();
    for (k, v) in overrides {
        let mut it = k.split_whitespace();
        let case = it.next().and_then(Case::from_tag);
        let num = match it.next() {
            Some("мн" | "pl") => 1,
            Some("ед" | "sg") | None => 0,
            Some(x) => return Err(format!("непонятное число «{x}» в исключении «{k}»")),
        };
        let Some(case) = case else {
            return Err(format!("непонятный падеж в исключении «{k}»"));
        };
        if case == Case::Loc {
            if forms.len() < 13 {
                forms.push(String::new());
            }
            forms[12] = v.clone();
            continue;
        }
        forms[num * 6 + case.index()] = v.clone();
        // Винительный повторяет именительный или родительный — обновить вслед.
        if case == Case::Nom && !p.animate && num == 1 {
            forms[6 + Case::Acc.index()] = v.clone();
        }
        if case == Case::Gen && p.animate && num == 1 {
            forms[6 + Case::Acc.index()] = v.clone();
        }
    }
    let mut gender = g_gender(p.gender);
    if let Some(a) = agree {
        gender = parse_gender(a).ok_or_else(|| format!("непонятный род согласования «{a}»"))?;
    }
    Ok(Forms {
        gender,
        animate: p.animate,
        forms,
    })
}

struct Ctx<'a> {
    lang: &'a dyn Language,
    concepts: BTreeMap<String, ConceptId>,
    relations: BTreeMap<String, RelationId>,
    verbs: BTreeMap<String, VerbId>,
    adjs: BTreeMap<String, AdjId>,
    plots: BTreeMap<String, (PlotId, Vec<String>)>,
    templates: Vec<Template>,
    errors: Vec<String>,
    choice_seq: u32,
}

impl Ctx<'_> {
    fn concept(&mut self, key: &str, at: &str) -> Option<ConceptId> {
        match self.concepts.get(key) {
            Some(&c) => Some(c),
            None => {
                self.errors
                    .push(format!("{at}: ссылка на неизвестное понятие «{key}»"));
                None
            }
        }
    }

    fn relation(&mut self, key: &str, at: &str) -> Option<RelationId> {
        match self.relations.get(key) {
            Some(&r) => Some(r),
            None => {
                self.errors
                    .push(format!("{at}: ссылка на неизвестное отношение «{key}»"));
                None
            }
        }
    }

    fn plot_stage(&mut self, spec: &str, at: &str) -> Option<(PlotId, u16)> {
        let Some((plot, stage)) = spec.split_once('/') else {
            self.errors.push(format!(
                "{at}: стадия сюжета пишется как «сюжет/стадия», а не «{spec}»"
            ));
            return None;
        };
        let Some((pid, stages)) = self.plots.get(plot).cloned() else {
            self.errors
                .push(format!("{at}: неизвестный микросюжет «{plot}»"));
            return None;
        };
        match stages.iter().position(|s| s == stage) {
            Some(i) => Some((pid, i as u16)),
            None => {
                self.errors
                    .push(format!("{at}: в сюжете «{plot}» нет стадии «{stage}»"));
                None
            }
        }
    }

    fn fact(&mut self, f: &FactSrc, at: &str) -> Option<Fact> {
        let (s, r, o, ago, from, cert) = match f {
            FactSrc::Short(s, r, o) => (s, r, o, 0, None, None),
            FactSrc::Full {
                s,
                r,
                o,
                ago,
                from,
                certainty,
            } => (s, r, o, *ago, from.as_ref(), *certainty),
        };
        let subject = self.concept(s, at)?;
        let relation = self.relation(r, at)?;
        let object = self.concept(o, at)?;
        let source = match from {
            Some(k) => Some(self.concept(k, at)?),
            None => None,
        };
        let when = GameTime((EPOCH_DAY.saturating_sub(u64::from(ago))) * GameTime::DAY);
        Some(Fact {
            subject,
            relation,
            object,
            when,
            learned: when,
            source,
            certainty: cert.unwrap_or(100),
        })
    }

    fn var(&mut self, s: &str, at: &str) -> Option<Var> {
        Some(match s {
            "S" => Var::S,
            "O" => Var::O,
            "X" => Var::X,
            "Я" | "I" => Var::Me,
            "ТЫ" | "YOU" => Var::You,
            k if k.contains('.') => Var::C(self.concept(k, at)?),
            other => {
                self.errors.push(format!(
                    "{at}: «{other}» — не переменная (S, O, X, Я, ТЫ) и не ключ понятия"
                ));
                return None;
            }
        })
    }

    /// Скомпилировать шаблон: `[S:им] вчера [вернуться:прош:S] {из} [O:род]`.
    fn template(&mut self, t: &TemplateSrc, at: &str) -> TemplateId {
        let (text, tone, manner, kind, rare) = match t {
            TemplateSrc::Text(s) => (s.clone(), None, Vec::new(), None, false),
            TemplateSrc::Full {
                text,
                tone,
                manner,
                kind,
                rare,
            } => (
                text.clone(),
                tone.clone(),
                manner.clone(),
                kind.clone(),
                *rare,
            ),
        };
        let at = format!("{at}: шаблон «{text}»");
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '[' | '{' => {
                    let close = if c == '[' { ']' } else { '}' };
                    let mut tok = String::new();
                    let mut closed = false;
                    for d in chars.by_ref() {
                        if d == close {
                            closed = true;
                            break;
                        }
                        tok.push(d);
                    }
                    if !closed {
                        self.errors.push(format!("{at}: нет закрывающей «{close}»"));
                        break;
                    }
                    if !lit.is_empty() {
                        parts.push(Part::Lit(std::mem::take(&mut lit)));
                    }
                    if c == '{' {
                        parts.push(Part::Prep(tok.trim().to_string()));
                    } else if let Some(p) = self.slot(tok.trim(), &at) {
                        parts.push(p);
                    }
                }
                _ => lit.push(c),
            }
        }
        if !lit.is_empty() {
            parts.push(Part::Lit(lit));
        }
        // Тон — внутренний ключ ядра; латинские имена для нерусских слоёв.
        let tone = tone.map(|t| match t.as_str() {
            "warm" => "тёплый".to_string(),
            "dry" => "сухой".to_string(),
            "rude" => "грубый".to_string(),
            _ => t,
        });
        self.templates.push(Template {
            source: text,
            parts,
            tone,
            manner,
            kind: kind.unwrap_or_else(|| "statement".into()),
            rare,
        });
        TemplateId((self.templates.len() - 1) as u32)
    }

    fn slot(&mut self, tok: &str, at: &str) -> Option<Part> {
        if tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let mut it = tok.split_whitespace();
            let n: u64 = it.next()?.parse().ok()?;
            let rest = it.next().unwrap_or("");
            let (key, case) = match rest.split_once(':') {
                Some((k, c)) => match Case::from_tag(c) {
                    Some(c) => (k, c),
                    None => {
                        self.errors
                            .push(format!("{at}: непонятный падеж «{c}» в счёте"));
                        return None;
                    }
                },
                None => (rest, Case::Nom),
            };
            let noun = self.concept(key, at)?;
            return Some(Part::Count {
                n,
                noun,
                case: g_case(case),
            });
        }
        let (tok, force_name) = match tok.strip_suffix("!имя") {
            Some(t) => (t, true),
            None => (tok, false),
        };
        let parts: Vec<&str> = tok.split(':').collect();
        let head = parts[0];
        if let Some(&verb) = self.verbs.get(head) {
            let tense = match parts.get(1).copied().unwrap_or("прош") {
                "прош" | "past" => Tense::Past,
                "наст" | "pres" => Tense::Present,
                "инф" | "inf" => Tense::Infinitive,
                x => {
                    self.errors.push(format!("{at}: непонятное время «{x}»"));
                    return None;
                }
            };
            let agree = self.var(parts.get(2).copied().unwrap_or("S"), at)?;
            return Some(Part::Verb { verb, tense, agree });
        }
        if let Some(&adj) = self.adjs.get(head) {
            let agree = self.var(parts.get(1).copied().unwrap_or("S"), at)?;
            let case = match parts.get(2).copied().map(Case::from_tag) {
                None => Case::Nom,
                Some(Some(c)) => c,
                Some(None) => {
                    self.errors
                        .push(format!("{at}: непонятный падеж в «{tok}»"));
                    return None;
                }
            };
            return Some(Part::Adj {
                adj,
                agree,
                case: g_case(case),
            });
        }
        let var = self.var(head, at)?;
        let case = match parts.get(1).map(|t| Case::from_tag(t)) {
            Some(Some(c)) => c,
            None => Case::Nom,
            Some(None) => {
                self.errors
                    .push(format!("{at}: непонятный падеж «{}»", parts[1]));
                return None;
            }
        };
        let number = match parts.get(2).copied() {
            Some("мн" | "pl") => Some(GNumber::Pl),
            Some("ед" | "sg") => Some(GNumber::Sg),
            None => None,
            Some(x) => {
                self.errors.push(format!("{at}: непонятное число «{x}»"));
                return None;
            }
        };
        Some(Part::Slot {
            var,
            case: g_case(case),
            number,
            force_name,
        })
    }

    fn cond(&mut self, c: &CondSrc, at: &str) -> Option<Cond> {
        Some(match c {
            CondSrc::Speaker(k) => Cond::Speaker(self.concept(k, at)?),
            CondSrc::Role(k) => Cond::Role(self.concept(k, at)?),
            CondSrc::Subject(k) => Cond::Subject(self.concept(k, at)?),
            CondSrc::SubjectKind(k) => Cond::SubjectKind(*k),
            CondSrc::SubjectLinked(r) => Cond::SubjectLinked(self.relation(r, at)?),
            CondSrc::State(k, v) => Cond::State {
                key: k.clone(),
                value: v.clone(),
            },
            CondSrc::Var(k, cmp, v) => Cond::Var {
                key: k.clone(),
                cmp: *cmp,
                value: *v,
            },
            CondSrc::Trust(cmp, v) => Cond::Trust {
                cmp: *cmp,
                value: *v,
            },
            CondSrc::Openness(l) => Cond::Openness(*l),
            CondSrc::PlotStage(p, s) => {
                let (plot, stage) = self.plot_stage(&format!("{p}/{s}"), at)?;
                Cond::PlotStage { plot, stage }
            }
            CondSrc::HeroKnows(k) => Cond::HeroKnows(self.concept(k, at)?),
            CondSrc::Flag(e) => {
                if e.trim().is_empty() {
                    self.errors.push(format!("{at}: пустое условие Flag"));
                    return None;
                }
                Cond::Flag(e.clone())
            }
            CondSrc::Not(inner) => Cond::Not(Box::new(self.cond(inner, at)?)),
        })
    }

    fn effect(&mut self, e: &EffectSrc, at: &str) -> Option<EffectSpec> {
        Some(match e {
            EffectSrc::HeroLearns(k) => EffectSpec::HeroLearns(self.concept(k, at)?),
            EffectSrc::SetVar(k, v) => EffectSpec::SetVar {
                key: k.clone(),
                value: *v,
            },
            EffectSrc::Trust(d) => EffectSpec::Trust(*d),
            EffectSrc::Urge(kind, about, to_hero, strength, days) => EffectSpec::Urge {
                kind: *kind,
                about: self.concept(about, at)?,
                to_hero: *to_hero,
                strength: *strength,
                days: *days,
            },
            EffectSrc::Commitment(what, days) => EffectSpec::Commitment {
                what: self.concept(what, at)?,
                days: *days,
            },
            EffectSrc::PlotStage(spec) => {
                let (plot, stage) = self.plot_stage(spec, at)?;
                EffectSpec::PlotStage { plot, stage }
            }
            EffectSrc::End => EffectSpec::End,
        })
    }

    fn conds(&mut self, cs: &[CondSrc], at: &str) -> Vec<Cond> {
        cs.iter().filter_map(|c| self.cond(c, at)).collect()
    }

    fn effects(&mut self, es: &[EffectSrc], at: &str) -> Vec<EffectSpec> {
        es.iter().filter_map(|e| self.effect(e, at)).collect()
    }

    fn templates_of(&mut self, ts: &[TemplateSrc], at: &str) -> Vec<TemplateId> {
        ts.iter().map(|t| self.template(t, at)).collect()
    }
}

fn compile(
    m: Merged,
    layers: Vec<String>,
    lang_code: &str,
    lang: &dyn Language,
    errors: Vec<String>,
    warnings: &mut Vec<String>,
) -> Build {
    let mut cx = Ctx {
        lang,
        concepts: BTreeMap::new(),
        relations: BTreeMap::new(),
        verbs: BTreeMap::new(),
        adjs: BTreeMap::new(),
        plots: BTreeMap::new(),
        templates: Vec::new(),
        errors,
        choice_seq: 0,
    };
    // Идентификаторы по порядку появления.
    for (i, (k, _)) in m.concepts.iter().enumerate() {
        cx.concepts.insert(k.clone(), ConceptId(i as u32));
    }
    for (i, (k, _)) in m.relations.iter().enumerate() {
        cx.relations.insert(k.clone(), RelationId(i as u32));
    }
    for (i, (k, e)) in m.plots.iter().enumerate() {
        let stages = e.item.stages.iter().map(|s| s.key.clone()).collect();
        cx.plots.insert(k.clone(), (PlotId(i as u32), stages));
    }

    // Глаголы и прилагательные.
    let mut verbs = Vec::new();
    for (k, e) in m.verbs.iter() {
        let v = &e.item;
        let spec = dlg_lang::VerbSpec {
            infinitive: v.inf.clone().unwrap_or_else(|| k.clone()),
            past: v.past.clone(),
            present: v.present.clone(),
            class: v.class.clone(),
        };
        match cx.lang.verb(&spec) {
            Ok(f) => {
                cx.verbs.insert(k.clone(), VerbId(verbs.len() as u32));
                verbs.push(VerbLex {
                    key: k.clone(),
                    infinitive: f.infinitive,
                    past: f.past,
                    present: f.present,
                });
            }
            Err(err) => cx.errors.push(format!("{}: глагол «{k}»: {err}", e.origin)),
        }
    }
    let mut adjs = Vec::new();
    for (k, e) in m.adjs.iter() {
        let a = &e.item;
        match cx.lang.adjective(a.lemma.as_deref().unwrap_or(k), &a.index) {
            Ok(p) => {
                cx.adjs.insert(k.clone(), AdjId(adjs.len() as u32));
                adjs.push(AdjLex {
                    key: k.clone(),
                    forms: p.forms,
                });
            }
            Err(err) => cx
                .errors
                .push(format!("{}: прилагательное «{k}»: {err}", e.origin)),
        }
    }

    // Понятия: формы слов строятся здесь, в игре остаётся только поиск.
    let mut concepts = Vec::new();
    for (k, e) in m.concepts.iter() {
        let c = &e.item;
        let at = format!("{}: понятие «{k}»", e.origin);
        let name = match make_forms(cx.lang, &c.name, &c.index, &c.forms, &c.agree) {
            Ok(f) => f,
            Err(err) => {
                cx.errors.push(format!("{at}: {err}"));
                Forms {
                    gender: GGender::M,
                    animate: false,
                    forms: vec![c.name.clone(); 12],
                }
            }
        };
        let mut names = Vec::new();
        for n in &c.names {
            match make_forms(cx.lang, &n.text, &n.index, &n.forms, &n.agree) {
                Ok(mut f) => {
                    // Род согласования по умолчанию — как у основного названия.
                    if n.agree.is_none() {
                        f.gender = name.gender;
                    }
                    names.push(NameVariant {
                        attitude: n.attitude,
                        forms: f,
                    })
                }
                Err(err) => cx
                    .errors
                    .push(format!("{at}: название «{}»: {err}", n.text)),
            }
        }
        let roles = c.roles.iter().filter_map(|r| cx.concept(r, &at)).collect();
        let domain = c.domain.as_ref().and_then(|d| cx.concept(d, &at));
        concepts.push(Concept {
            key: k.clone(),
            kind: c.kind,
            name,
            names,
            roles,
            domain,
            gate: c.gate,
            topic: c.topic && !matches!(c.kind, ConceptKind::Role | ConceptKind::Domain),
            on: c.on,
        });
    }

    // Отношения.
    let mut relations = Vec::new();
    for (k, e) in m.relations.iter() {
        let r = &e.item;
        let at = format!("{}: отношение «{k}»", e.origin);
        let tell = cx.templates_of(&r.tell, &at);
        let ask = cx.templates_of(&r.ask, &at);
        let tell_self = cx.templates_of(&r.tell_self, &at);
        if tell.is_empty() {
            warnings.push(format!("{at}: нет шаблона рассказа"));
        }

        let domain = r.domain.as_ref().and_then(|d| cx.concept(d, &at));
        relations.push(RelationDef {
            key: k.clone(),
            tell,
            ask,
            tell_self,
            importance: r.importance,
            risk: r.risk,
            functional: r.functional,
            gate: r.gate,
            domain,
            s_kind: r.s_kind.clone(),
            o_kind: r.o_kind.clone(),
        });
    }

    // Системные фразы.
    let mut phrases = BTreeMap::new();
    for (kind, list) in &m.phrases {
        let ids = list
            .iter()
            .map(|(t, origin)| cx.template(t, &format!("{origin}: фраза «{kind}»")))
            .collect();
        phrases.insert(kind.clone(), ids);
    }

    // Правила.
    let mut rules = Vec::new();
    let mut rule_index: BTreeMap<(Act, Option<RelationId>), Vec<RuleId>> = BTreeMap::new();
    for (k, e) in m.rules.iter() {
        let r = &e.item;
        let at = format!("{}: правило «{k}»", e.origin);
        let relation = r.rel.as_ref().and_then(|x| cx.relation(x, &at));
        let conds = cx.conds(&r.when, &at);
        let action = match r.action {
            ActionSrc::Answer => RuleAction::Answer,
            ActionSrc::Greet => RuleAction::Greet,
            ActionSrc::Farewell => RuleAction::Farewell,
            ActionSrc::Say => {
                if r.say.is_empty() {
                    cx.errors.push(format!("{at}: do: Say без реплик say"));
                }
                RuleAction::Say {
                    templates: cx.templates_of(&r.say, &at),
                    answer: r.answer,
                }
            }
        };
        let effects = cx.effects(&r.effects, &at);
        let id = RuleId(rules.len() as u32);
        rule_index.entry((r.act, relation)).or_default().push(id);
        rules.push(Rule {
            key: k.clone(),
            layer: e.level,
            act: r.act,
            relation,
            conds,
            action,
            effects,
            weight: r.weight,
        });
    }
    for list in rule_index.values_mut() {
        list.sort_by(|a, b| {
            let ra = &rules[a.index()];
            let rb = &rules[b.index()];
            rb.specificity()
                .cmp(&ra.specificity())
                .then(rb.layer.cmp(&ra.layer))
                .then(a.cmp(b))
        });
    }

    // Микросюжеты.
    let mut plots = Vec::new();
    for (k, e) in m.plots.iter() {
        let p = &e.item;
        let at = format!("{}: сюжет «{k}»", e.origin);
        let mut stages = Vec::new();
        for s in &p.stages {
            let sat = format!("{at}, стадия «{}»", s.key);
            let lines = s
                .lines
                .iter()
                .map(|(lvl, ts)| (*lvl, cx.templates_of(ts, &sat)))
                .collect();
            let mut next = Vec::new();
            for t in &s.next {
                let Some(to) = p.stages.iter().position(|x| x.key == t.to) else {
                    cx.errors
                        .push(format!("{sat}: переход в неизвестную стадию «{}»", t.to));
                    continue;
                };
                let when = match &t.when {
                    TriggerSrc::AfterDays(d) => Trigger::AfterDays(*d),
                    TriggerSrc::Var(k, c, v) => Trigger::Var {
                        key: k.clone(),
                        cmp: *c,
                        value: *v,
                    },
                    TriggerSrc::PlayerAct(a, s) => Trigger::PlayerAct {
                        act: *a,
                        subject: s
                            .as_ref()
                            .and_then(|x| if x == "X" { None } else { cx.concept(x, &sat) }),
                    },
                };
                let effects = cx.effects(&t.effects, &sat);
                next.push(Transition {
                    to: to as u16,
                    when,
                    effects,
                });
            }
            let urge = s.urge.as_ref().and_then(|(kind, about, strength)| {
                let c = if about == "X" {
                    // Подставится при назначении сюжета персонажу.
                    ConceptId(u32::MAX)
                } else {
                    cx.concept(about, &sat)?
                };
                Some((*kind, c, *strength))
            });
            let outcome = s.outcome.as_ref().and_then(|f| cx.fact(f, &sat));
            stages.push(PlotStage {
                key: s.key.clone(),
                lines,
                next,
                urge,
                outcome,
            });
        }
        plots.push(PlotDef {
            key: k.clone(),
            stages,
        });
    }

    // Сцены.
    let mut scenes = Vec::new();
    for (k, e) in m.scenes.iter() {
        let s = &e.item;
        let at = format!("{}: сцена «{k}»", e.origin);
        let Some(speaker) = cx.concept(&s.speaker, &at) else {
            continue;
        };
        let conds = cx.conds(&s.when, &at);
        let node_index = |key: &str| s.nodes.iter().position(|n| n.key == key);
        let Some(start) = node_index(&s.start) else {
            cx.errors
                .push(format!("{at}: нет начального узла «{}»", s.start));
            continue;
        };
        let mut nodes = Vec::new();
        for n in &s.nodes {
            let nat = format!("{at}, узел «{}»", n.key);
            let lines = cx.templates_of(&n.say, &nat);
            let mut choices = Vec::new();
            for ch in &n.choices {
                let cat = format!("{nat}, вариант «{}»", ch.label);
                let next = match &ch.next {
                    None => None,
                    Some(key) => match node_index(key) {
                        Some(i) => Some(i as u16),
                        None => {
                            cx.errors
                                .push(format!("{cat}: переход в неизвестный узел «{key}»"));
                            None
                        }
                    },
                };
                let frames = ch
                    .frames
                    .iter()
                    .map(|f| FrameMatch {
                        act: f.act,
                        subject: f.subject.as_ref().and_then(|x| cx.concept(x, &cat)),
                    })
                    .collect();
                let keywords = ch.keywords.iter().map(|w| cx.lang.normalize(w)).collect();
                let reply = cx.templates_of(&ch.reply, &cat);
                let effects = cx.effects(&ch.effects, &cat);
                let conds = cx.conds(&ch.when, &cat);
                cx.choice_seq += 1;
                choices.push(Choice {
                    id: ChoiceId(cx.choice_seq),
                    label: ch.label.clone(),
                    keywords,
                    frames,
                    next,
                    effects,
                    conds,
                    reply,
                });
            }
            let mut topics = Vec::new();
            for (t, ts) in &n.topics {
                if let Some(c) = cx.concept(t, &nat) {
                    let ids = cx.templates_of(ts, &nat);
                    topics.push((c, ids));
                }
            }
            let closed = n
                .closed
                .iter()
                .filter_map(|c| cx.concept(c, &nat))
                .collect();
            let effects = cx.effects(&n.effects, &nat);
            nodes.push(SceneNode {
                key: n.key.clone(),
                lines,
                choices,
                topics,
                interruptible: n.interruptible,
                closed,
                effects,
            });
        }
        // Проверка: до каждого узла можно дойти.
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            if seen.insert(i) {
                for ch in &nodes[i].choices {
                    if let Some(n) = ch.next {
                        stack.push(n as usize);
                    }
                }
            }
        }
        for (i, n) in nodes.iter().enumerate() {
            if !seen.contains(&i) {
                warnings.push(format!("{at}: до узла «{}» нельзя дойти", n.key));
            }
        }
        scenes.push(Scene {
            key: k.clone(),
            speaker,
            conds,
            start: start as u16,
            nodes,
            done_var: s.done_var.clone(),
        });
    }

    // Поселения.
    let mut settlements = Vec::new();
    for (k, e) in m.settlements.iter() {
        let s = &e.item;
        let at = format!("{}: поселение «{k}»", e.origin);
        let Some(id) = cx.concept(k, &at) else {
            continue;
        };
        let facts = s.facts.iter().filter_map(|f| cx.fact(f, &at)).collect();
        settlements.push(SettlementDef {
            id,
            facts,
            rumor_delay: s.rumor_delay,
        });
    }

    // Личное состояние.
    let mut personas = Vec::new();
    for (k, e) in m.personas.iter() {
        let p = &e.item;
        let at = format!("{}: персонаж «{k}»", e.origin);
        let Some(who) = cx.concept(k, &at) else {
            continue;
        };
        let settlement = p.settlement.as_ref().and_then(|s| cx.concept(s, &at));
        let mut concerns = Vec::new();
        for c in &p.concerns {
            if let Some(about) = cx.concept(&c.about, &at) {
                let lines = cx.templates_of(&c.say, &at);
                concerns.push(ConcernDef {
                    about,
                    lines,
                    level: c.level,
                });
            }
        }
        let opinions = p
            .opinions
            .iter()
            .filter_map(|(c, v)| cx.concept(c, &at).map(|c| (c, *v)))
            .collect();
        let secret = p.secret.as_ref().and_then(|s| {
            let fact = cx.fact(&s.fact, &at)?;
            let cover = s.cover.as_ref().and_then(|c| cx.concept(c, &at));
            Some(SecretDef { fact, cover })
        });
        let knows = p.knows.iter().filter_map(|f| cx.fact(f, &at)).collect();
        let believes = p.believes.iter().filter_map(|f| cx.fact(f, &at)).collect();
        let unknown = p
            .unknown
            .iter()
            .filter_map(|(s, r)| Some((cx.concept(s, &at)?, cx.relation(r, &at)?)))
            .collect();
        let plot = p.plot.as_ref().and_then(|x| match cx.plots.get(x) {
            Some((id, _)) => Some(*id),
            None => {
                cx.errors.push(format!("{at}: неизвестный сюжет «{x}»"));
                None
            }
        });
        let plot_x = p.plot_x.as_ref().and_then(|x| cx.concept(x, &at));
        personas.push(PersonaDef {
            who,
            settlement,
            manner: p.manner.clone(),
            catchphrases: p.catchphrases.clone(),
            concerns,
            opinions,
            secret,
            knows,
            unknown,
            believes,
            plot,
            plot_x,
        });
    }

    // Модификаторы.
    let modifiers = m
        .modifiers
        .iter()
        .map(|(k, e)| {
            let x = &e.item;
            Modifier {
                key: k.clone(),
                state_key: x.state.clone(),
                steps: x.steps.clone(),
                kind: x.kind,
                texts: x.texts.clone(),
                freq: x.freq.clone(),
                incompatible: x.incompatible.clone(),
                manner: x.manner.clone(),
            }
        })
        .collect();

    // Индекс парсера.
    let mut parser = ParserIndex::default();
    let norm = |s: &str| cx.lang.normalize(s);
    for (i, c) in concepts.iter().enumerate() {
        let id = ConceptId(i as u32);
        let add = |text: &str, parser: &mut ParserIndex| {
            let n = norm(text);
            if n.is_empty() {
                return;
            }
            let words: Vec<String> = n.split(' ').map(str::to_string).collect();
            if words.len() > 1 {
                if !parser
                    .phrases
                    .iter()
                    .any(|(w, cid)| *w == words && *cid == id)
                {
                    parser.phrases.push((words, id));
                }
            } else {
                let e = parser.words.entry(n).or_default();
                if !e.contains(&id) {
                    e.push(id);
                }
            }
        };
        for f in &c.name.forms {
            add(f, &mut parser);
        }
        for nv in &c.names {
            for f in &nv.forms.forms {
                add(f, &mut parser);
            }
        }
        if let Some((_, e)) = m.concepts.iter().nth(i) {
            for s in &e.item.syn {
                add(s, &mut parser);
            }
        }
    }
    // Длинные составные названия проверяются первыми.
    parser
        .phrases
        .sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
    for (k, e) in m.relations.iter() {
        let id = cx.relations[k];
        for w in &e.item.words {
            parser.relations.insert(norm(w), id);
        }
    }
    let psrc = &m.parser;
    for w in &psrc.stop {
        parser.stop.insert(norm(w));
    }
    for w in &psrc.negation {
        parser.negation.insert(norm(w));
    }
    for w in &psrc.you {
        parser.you.insert(norm(w));
    }
    for w in &psrc.bye {
        parser.bye.insert(norm(w));
    }
    let mut act_errors = Vec::new();
    for (w, act, rel, open) in &psrc.acts {
        let relation = match rel {
            Some(r) => match cx.relations.get(r) {
                Some(&x) => Some(x),
                None => {
                    act_errors.push(format!(
                        "парсер: слово «{w}» ссылается на неизвестное отношение «{r}»"
                    ));
                    None
                }
            },
            None => None,
        };
        parser.acts.insert(
            norm(w),
            ActCue {
                act: *act,
                relation,
                open: *open,
            },
        );
    }
    cx.errors.extend(act_errors);
    for (w, g) in &psrc.pronouns {
        let gender = if g == "место" || g == "place" {
            None
        } else {
            match parse_gender(g) {
                Some(x) => Some(x),
                None => {
                    cx.errors
                        .push(format!("парсер: непонятный род «{g}» у местоимения «{w}»"));
                    continue;
                }
            }
        };
        parser.pronouns.insert(norm(w), gender);
    }
    for (w, t) in &psrc.times {
        parser.times.insert(norm(w), *t);
    }

    // Параметры.
    let params = if m.params.is_empty() {
        Params::default()
    } else {
        let mut map = ron::Map::new();
        for (k, v) in &m.params {
            map.insert(ron::Value::String(k.clone()), v.clone());
        }
        match <Params as serde::Deserialize>::deserialize(ron::Value::Map(map)) {
            Ok(p) => p,
            Err(e) => {
                cx.errors.push(format!("параметры: {e}"));
                Params::default()
            }
        }
    };

    // Проверка: на тему нет ни одного ответа; отчёт покрытия.
    let mut generic_only = Vec::new();
    for (i, c) in concepts.iter().enumerate() {
        if !c.topic || matches!(c.kind, ConceptKind::Abstract) {
            continue;
        }
        let id = ConceptId(i as u32);
        let has_fact = settlements
            .iter()
            .flat_map(|s| s.facts.iter())
            .chain(personas.iter().flat_map(|p| p.knows.iter()))
            .any(|f| f.subject == id || f.object == id);
        let has_rule = rules.iter().any(|r| r.conds.contains(&Cond::Subject(id)));
        let has_scene = scenes
            .iter()
            .flat_map(|s| s.nodes.iter())
            .any(|n| n.topics.iter().any(|(t, _)| *t == id));
        if !has_fact && !has_rule && !has_scene {
            warnings.push(format!("на тему «{}» нет ни одного ответа", c.key));
        } else if !has_rule && !has_scene {
            generic_only.push(c.key.clone());
        }
    }

    // Дыры: то, что соберётся, но в игре проявится странностью.
    let mut holes = Vec::new();
    for kind in PHRASE_KINDS {
        if phrases
            .get(*kind)
            .is_none_or(|v: &Vec<TemplateId>| v.is_empty())
        {
            holes.push(format!(
                "нет системных реплик вида «{kind}»: персонаж промолчит"
            ));
        }
    }
    let mut used_rel: BTreeSet<RelationId> = BTreeSet::new();
    for f in settlements.iter().flat_map(|s| s.facts.iter()).chain(
        personas
            .iter()
            .flat_map(|p| p.knows.iter().chain(p.believes.iter())),
    ) {
        used_rel.insert(f.relation);
    }
    for r in &used_rel {
        if relations[r.index()].tell.is_empty() {
            holes.push(format!(
                "факты с отношением «{}» есть, а рассказать их нечем (нет tell)",
                relations[r.index()].key
            ));
        }
    }
    for p in &personas {
        if p.settlement.is_none() {
            holes.push(format!(
                "у персонажа «{}» нет поселения: общих знаний и слухов у него не будет",
                concepts[p.who.index()].key
            ));
        }
    }
    for pl in &plots {
        for (i, st) in pl.stages.iter().enumerate().skip(1) {
            let reached = pl
                .stages
                .iter()
                .any(|s| s.next.iter().any(|t| usize::from(t.to) == i));
            if !reached {
                holes.push(format!(
                    "микросюжет «{}»: в стадию «{}» нет перехода",
                    pl.key, st.key
                ));
            }
        }
    }
    for (i, a) in rules.iter().enumerate() {
        for b in &rules[i + 1..] {
            if a.act == b.act
                && a.relation == b.relation
                && a.conds == b.conds
                && a.weight > 0
                && b.weight > 0
                && a.layer != b.layer
            {
                holes.push(format!(
                    "правила «{}» и «{}» с одинаковыми условиями: выбор между ними случаен \
                     (если нужна замена — replace: true)",
                    a.key, b.key
                ));
            }
        }
    }

    let stats = vec![
        ("слои".to_string(), layers.len()),
        ("понятия".into(), concepts.len()),
        ("отношения".into(), relations.len()),
        ("шаблоны".into(), cx.templates.len()),
        ("правила".into(), rules.len()),
        ("сцены".into(), scenes.len()),
        ("персонажи с личным состоянием".into(), personas.len()),
        ("микросюжеты".into(), plots.len()),
        (
            "словоформы в индексе парсера".into(),
            parser.words.len() + parser.phrases.len(),
        ),
    ];

    let pack = Pack {
        format: PACK_FORMAT,
        lang: lang_code.to_string(),
        layers,
        concepts,
        relations,
        verbs,
        adjs,
        templates: cx.templates,
        phrases,
        rules,
        rule_index,
        scenes,
        personas,
        settlements,
        plots,
        modifiers,
        parser,
        params,
    };
    Build {
        pack,
        report: Report {
            errors: cx.errors,
            warnings: std::mem::take(warnings),
            stats,
            generic_only,
            holes,
        },
    }
}

/// Найти папки слоёв по порядку из `content/layers.ron` (список имён).
pub fn layer_dirs(content: &Path) -> Result<Vec<PathBuf>, String> {
    let list_path = content.join("layers.ron");
    let text =
        std::fs::read_to_string(&list_path).map_err(|e| format!("{}: {e}", list_path.display()))?;
    let names: Vec<String> =
        ron::from_str(&text).map_err(|e| format!("{}: {e}", list_path.display()))?;
    Ok(names.into_iter().map(|n| content.join(n)).collect())
}
