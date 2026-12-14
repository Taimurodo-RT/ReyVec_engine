//! Русская морфология по индексу Зализняка.
//!
//! Сохраняется то, что влияет на написание окончаний:
//! тип склонения (1–8), беглая гласная (`*`) и схема ударения (`a`–`f`), от которой
//! зависят о/е/ё после шипящих и ц и мягких основ (ножом / сторожем, конём / учителем).
//! Пометы: ① — особый им. мн. (дома), ② — особый род. мн. (сапог), ° — слова на -мя
//! (времени), П2 — второй предложный (в лесу), тип 0 — несклоняемые (кофе), «фам» — фамилии
//! на -ов/-ин (Петровым, Петровой), «мн с 1a» — только множественное со
//! склонением своего рода (ворота — ворот). Мужской род на -а/-я (староста) склоняется
//! как женский. Остальные исключения (сестёр, люди) задаются в словаре вручную: сборщик
//! подставляет их поверх построенной парадигмы. Эталон форм — `dlg-build/tests/data`.

use dlg_lang::{
    AdjParadigm, Case, Gender, LangError, Language, NounParadigm, Number, VerbForms, VerbSpec,
};

pub struct Russian;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stress {
    A,
    B,
    C,
    D,
    E,
    F,
}

impl Stress {
    /// Ударно ли окончание в единственном числе (кроме нулевого).
    fn sg_end(self) -> bool {
        matches!(self, Stress::B | Stress::D | Stress::F)
    }
    /// Ударно ли окончание в косвенных падежах множественного числа.
    fn pl_obl_end(self) -> bool {
        matches!(self, Stress::B | Stress::C | Stress::E | Stress::F)
    }
}

#[derive(Clone, Copy, Debug)]
struct Index {
    gender: Gender,
    animate: bool,
    adjectival: bool,
    typ: u8,
    star: bool,
    stress: Stress,
    /// Помета «П2»: второй предложный («в лесу»).
    loc2: bool,
    /// По какому роду склоняется: для «мн с 1a» (ворота) — средний, для «староста» — женский.
    class: Gender,
    /// Помета ①: особый им. мн. (дома, края).
    one: bool,
    /// Помета ②: особый род. мн. (сапог, солдат).
    two: bool,
    /// Помета «°»: особое чередование основы (время — времени).
    circle: bool,
    /// Помета «фам»: фамилия на -ов/-ев/-ин/-ын (Петров — Петровым, Петрова — Петровой).
    surname: bool,
}

fn parse_index(index: &str) -> Result<Index, LangError> {
    let mut gender = None;
    let mut animate = false;
    let mut adjectival = false;
    let mut typ = None;
    let mut star = false;
    let mut stress = Stress::A;
    let mut loc2 = false;
    let mut plural = false;
    let mut one = false;
    let mut two = false;
    let mut circle = false;
    let mut surname = false;
    for tok in index.split_whitespace() {
        match tok {
            "фам" => surname = true,
            "П2" | "п2" => loc2 = true,
            "м" => gender = Some(Gender::M),
            "мо" => {
                gender = Some(Gender::M);
                animate = true
            }
            "ж" => gender = Some(Gender::F),
            "жо" => {
                gender = Some(Gender::F);
                animate = true
            }
            "с" => gender = Some(Gender::N),
            "со" => {
                gender = Some(Gender::N);
                animate = true
            }
            "мн" => plural = true,
            "мно" => {
                plural = true;
                animate = true
            }
            "п" => adjectival = true,
            _ => {
                let mut chars = tok.chars().peekable();
                let Some(d) = chars.next().and_then(|c| c.to_digit(10)) else {
                    return Err(LangError(format!(
                        "непонятная часть индекса «{tok}» в «{index}»"
                    )));
                };
                typ = Some(d as u8);
                for c in chars {
                    match c {
                        '*' => star = true,
                        'a' | 'а' => stress = Stress::A,
                        'b' => stress = Stress::B,
                        'c' | 'с' => stress = Stress::C,
                        'd' => stress = Stress::D,
                        'e' | 'е' => stress = Stress::E,
                        'f' => stress = Stress::F,
                        '①' => one = true,
                        '②' => two = true,
                        '°' => circle = true,
                        '\'' | '③' => {}
                        _ => {
                            return Err(LangError(format!(
                                "непонятный знак «{c}» в индексе «{index}»"
                            )));
                        }
                    }
                }
            }
        }
    }
    let typ = if surname { typ.or(Some(1)) } else { typ };
    let Some(typ) = typ else {
        return Err(LangError(format!("в индексе «{index}» нет типа склонения")));
    };
    if typ > 8 {
        return Err(LangError(format!(
            "тип склонения {typ} вне 0–8 в «{index}»"
        )));
    }
    let class = gender.unwrap_or(Gender::M);
    Ok(Index {
        gender: if plural { Gender::Plural } else { class },
        class,
        one,
        two,
        circle,
        surname,
        animate,
        adjectival,
        typ,
        star,
        stress,
        loc2,
    })
}

fn is_vowel(c: char) -> bool {
    "аеёиоуыэюя".contains(c)
}

fn hushing(c: char) -> bool {
    "жшчщц".contains(c)
}

fn velar(c: char) -> bool {
    "кгх".contains(c)
}

fn strip_suffix<'a>(s: &'a str, suf: &[&str]) -> &'a str {
    for x in suf {
        if let Some(r) = s.strip_suffix(x) {
            return r;
        }
    }
    s
}

/// Убрать беглую гласную в основе мужского рода: замок → замк, боец → бойц, палец → пальц,
/// ручей (основа «руче») → ручь.
fn drop_fleeting(stem: &str) -> String {
    let chars: Vec<char> = stem.chars().collect();
    let n = chars.len();
    if n < 2 {
        return stem.to_string();
    }
    // Беглая гласная — последняя гласная основы, на последнем или предпоследнем месте.
    let pos = if is_vowel(chars[n - 1]) {
        n - 1
    } else if n >= 3 && is_vowel(chars[n - 2]) {
        n - 2
    } else {
        return stem.to_string();
    };
    let v = chars[pos];
    let before = if pos > 0 { Some(chars[pos - 1]) } else { None };
    let mut out: Vec<char> = chars[..pos].to_vec();
    let at_end = pos == n - 1;
    match (v, before) {
        (_, _) if at_end => out.push('ь'),
        ('е' | 'ё' | 'я', Some(b)) if is_vowel(b) => out.push('й'),
        ('е' | 'ё', Some('л')) => out.push('ь'),
        _ => {}
    }
    out.extend_from_slice(&chars[pos + 1..]);
    out.into_iter().collect()
}

/// Вставить беглую гласную в родительном множественного с нулевым окончанием:
/// девушк → девушек, окн → окон, копейк → копеек.
fn insert_fleeting(stem: &str, stressed: bool) -> String {
    let chars: Vec<char> = stem.chars().collect();
    let n = chars.len();
    if n < 2 || is_vowel(chars[n - 1]) || is_vowel(chars[n - 2]) {
        return stem.to_string();
    }
    let c1 = chars[n - 2];
    let c2 = chars[n - 1];
    let mut out: Vec<char> = chars[..n - 2].to_vec();
    // Перед ц под ударением пишется «е»: колец, сердец, огурец.
    let stressed = stressed && c2 != 'ц';
    if c1 == 'й' || c1 == 'ь' {
        out.push(if stressed { 'ё' } else { 'е' });
        out.push(c2);
        return out.into_iter().collect();
    }
    out.push(c1);
    let v = if velar(c1) || (c2 == 'к' && !hushing(c1)) || (stressed && hushing(c1)) {
        'о'
    } else if stressed {
        'ё'
    } else {
        'е'
    };
    out.push(v);
    out.push(c2);
    out.into_iter().collect()
}

impl Russian {
    fn noun_forms(&self, lemma: &str, ix: Index) -> Result<NounParadigm, LangError> {
        if ix.adjectival {
            let adj_ix = Index {
                adjectival: true,
                ..ix
            };
            let p = adjective_forms(lemma, adj_ix)?;
            let mut forms = Vec::with_capacity(12);
            for c in Case::ALL {
                forms.push(p.form(ix.gender, Number::Sg, c, ix.animate).to_string());
            }
            for c in Case::ALL {
                forms.push(
                    p.form(Gender::Plural, Number::Pl, c, ix.animate)
                        .to_string(),
                );
            }
            return Ok(NounParadigm {
                gender: ix.gender,
                animate: ix.animate,
                forms,
            });
        }
        if ix.typ == 0 {
            // Несклоняемые: кофе, пальто, кенгуру.
            return Ok(NounParadigm {
                gender: ix.gender,
                animate: ix.animate,
                forms: vec![lemma.to_string(); 12],
            });
        }
        if ix.surname {
            return Ok(surname_forms(lemma, ix));
        }
        if ix.circle && ix.class == Gender::N && lemma.ends_with("мя") {
            return Ok(neuter_men(lemma, ix));
        }
        let t = ix.typ;
        let soft = matches!(t, 2 | 6 | 7);
        let plural_only = ix.gender == Gender::Plural;
        // Склонение по классу: «староста» — мужского рода, но склоняется как «сестра»;
        // «ворота» — только множественное, склоняется как слово среднего рода.
        let class = ix.class;
        let stem: String = if plural_only {
            strip_suffix(lemma, &["ы", "и", "а", "я"]).to_string()
        } else {
            match class {
                Gender::M => {
                    if let Some(s) = lemma.strip_suffix('ь') {
                        s.to_string()
                    } else if let Some(s) = lemma.strip_suffix('й') {
                        s.to_string()
                    } else if let Some(s) = lemma.strip_suffix('о').filter(|_| t != 1) {
                        // «домишко» и подобные — редкость, считаем как есть
                        s.to_string()
                    } else {
                        lemma.to_string()
                    }
                }
                Gender::F => strip_suffix(lemma, &["а", "я", "ь"]).to_string(),
                _ => strip_suffix(lemma, &["о", "е", "ё"]).to_string(),
            }
        };
        let st = ix.stress;
        let sg_e = st.sg_end();
        let pl_e = st.pl_obl_end();
        let last = stem.chars().last().unwrap_or('а');
        let after_hush = hushing(last) && last != 'ц';
        let ins_hard = |hard: &'static str, soft_e: &'static str, soft_u: &'static str| match t {
            1 | 3 => hard,
            4 | 5 => {
                if sg_e {
                    hard
                } else {
                    soft_u
                }
            }
            2 | 6 if sg_e => soft_e,
            _ => soft_u,
        };
        let (pd, pi, pp) = if soft || (t == 8 && !after_hush) {
            ("ям", "ями", "ях")
        } else {
            ("ам", "ами", "ах")
        };
        // Окончания по таблице (без учёта одушевлённости для вин.).
        let (sg, mut pl): ([&str; 6], [&str; 6]) = match class {
            Gender::F => {
                if t == 8 {
                    (["", "и", "и", "ь", "ью", "и"], ["и", "ей", pd, "", pi, pp])
                } else {
                    let gen_sg = if matches!(t, 1 | 5) { "ы" } else { "и" };
                    let dat = if t == 7 { "и" } else { "е" };
                    let acc = if soft { "ю" } else { "у" };
                    let ins = ins_hard("ой", "ёй", "ей");
                    let gen_pl = match t {
                        // Мужской род на -я/-а мягкого и шипящего типа: дядей, юношей.
                        2 | 4 if ix.gender == Gender::M => "ей",
                        2 if !ix.star => "ь",
                        6 | 7 => "й",
                        _ => "",
                    };
                    let nom_pl = if matches!(t, 1 | 5) { "ы" } else { "и" };
                    (
                        ["", gen_sg, dat, acc, ins, dat],
                        [nom_pl, gen_pl, pd, "", pi, pp],
                    )
                }
            }
            Gender::N => {
                let (g, d) = if soft { ("я", "ю") } else { ("а", "у") };
                let prep = if t == 7 { "и" } else { "е" };
                let gen_pl = match t {
                    2 => "ей",
                    6 | 7 => "й",
                    _ => "",
                };
                let nom_pl = if soft { "я" } else { "а" };
                (
                    ["", g, d, "", ins_hard("ом", "ём", "ем"), prep],
                    [nom_pl, gen_pl, pd, "", pi, pp],
                )
            }
            _ => {
                let gen_pl = match t {
                    1 | 3 => "ов",
                    4 | 2 | 8 => "ей",
                    5 => {
                        if pl_e {
                            "ов"
                        } else {
                            "ев"
                        }
                    }
                    6 if pl_e => "ёв",
                    _ => "ев",
                };
                let nom_pl = if matches!(t, 1 | 5) { "ы" } else { "и" };
                let (g, d) = if soft { ("я", "ю") } else { ("а", "у") };
                let prep = if t == 7 { "и" } else { "е" };
                (
                    ["", g, d, "", ins_hard("ом", "ём", "ем"), prep],
                    [nom_pl, gen_pl, pd, "", pi, pp],
                )
            }
        };
        // Помета ① — особый им. мн.: дома, леса, края (м. р.); яблоки, плечи (ср. р.).
        if ix.one {
            pl[0] = match class {
                Gender::M => {
                    if soft {
                        "я"
                    } else {
                        "а"
                    }
                }
                Gender::N => {
                    if matches!(t, 1 | 5) {
                        "ы"
                    } else {
                        "и"
                    }
                }
                _ => pl[0],
            };
        }
        // Помета ② — особый род. мн.: сапог, солдат (м. р.); облаков, долей (ж. и ср. р.).
        if ix.two {
            pl[1] = match class {
                Gender::M => "",
                _ if matches!(t, 1 | 3 | 5) => "ов",
                _ => "ей",
            };
        }
        // Основа косвенных падежей: замок → замк-, любовь → любв-.
        let oblique = if ix.star && (class == Gender::M || (class == Gender::F && t == 8)) {
            drop_fleeting(&stem)
        } else {
            stem.clone()
        };
        let mut forms = vec![String::new(); 12];
        for c in Case::ALL {
            let i = c.index();
            forms[i] = match (class, c) {
                _ if plural_only => String::new(),
                (_, Case::Nom) => lemma.to_string(),
                (Gender::N, Case::Acc) => lemma.to_string(),
                (Gender::F, Case::Acc) if t == 8 => lemma.to_string(),
                (Gender::F, Case::Ins) if t == 8 => format!("{stem}ью"),
                (Gender::M, _) if sg[i].is_empty() => lemma.to_string(),
                _ => format!("{oblique}{}", sg[i]),
            };
        }
        // Мужской класс: вин. ед. по одушевлённости.
        if class == Gender::M && !plural_only {
            forms[Case::Acc.index()] = if ix.animate {
                forms[Case::Gen.index()].clone()
            } else {
                lemma.to_string()
            };
        }
        let pl_stem = if class == Gender::M || t == 8 {
            oblique.clone()
        } else {
            stem.clone()
        };
        for c in Case::ALL {
            let i = c.index();
            if c == Case::Acc {
                continue;
            }
            let end = pl[i];
            let f = if plural_only && c == Case::Nom {
                lemma.to_string()
            } else if c == Case::Gen && end.is_empty() {
                // Нулевое окончание: у мужского — как им. ед. (сапог), иначе возможна
                // вставка беглой гласной (девушек, окон).
                if class == Gender::M && !plural_only {
                    lemma.to_string()
                } else if ix.star && class == Gender::F && t == 2 && !stem.ends_with('н') {
                    // Мягкость сохраняется: земель, сабель, торговель (но песен, басен);
                    // перед мягкой согласной «ё» не пишется.
                    insert_fleeting(&stem, pl_e).replace('ё', "е") + "ь"
                } else if ix.star {
                    insert_fleeting(&stem, pl_e)
                } else {
                    stem.clone()
                }
            } else if c == Case::Gen && ix.star && t == 6 && class != Gender::M {
                // семья → семей, гостья → гостий: ь перед й становится е под ударением, и без.
                // При схеме d ударение уходит на вставленную гласную (судей, свиней, ружей).
                let stressed = pl_e || st == Stress::D;
                match stem.strip_suffix('ь') {
                    Some(s) => format!("{s}{}й", if stressed { "е" } else { "и" }),
                    None => format!("{stem}{end}"),
                }
            } else {
                format!("{pl_stem}{end}")
            };
            forms[6 + i] = f;
        }
        forms[6 + Case::Acc.index()] = if ix.animate {
            forms[6 + Case::Gen.index()].clone()
        } else {
            forms[6].clone()
        };
        if plural_only {
            for c in Case::ALL {
                forms[c.index()] = forms[6 + c.index()].clone();
            }
        }
        if ix.loc2 {
            // «в лесу», «в краю»; у 3-го склонения («в степи») совпадает с предложным,
            // меняется только ударение.
            let f = match class {
                Gender::M => format!("{oblique}{}", if soft { "ю" } else { "у" }),
                _ => forms[Case::Prep.index()].clone(),
            };
            forms.push(f);
        }
        Ok(NounParadigm {
            gender: ix.gender,
            animate: ix.animate,
            forms,
        })
    }
}

/// Фамилии на -ов/-ев/-ин/-ын: смешанное склонение (Петрова, Петрову, Петровым, о Петрове;
/// женская Петрова — Петровой, Петрову; мн. Петровы — Петровых).
fn surname_forms(lemma: &str, ix: Index) -> NounParadigm {
    let fem = ix.gender == Gender::F;
    let s = if fem {
        lemma.strip_suffix('а').unwrap_or(lemma)
    } else {
        lemma
    };
    let sg: [String; 6] = if fem {
        [
            lemma.to_string(),
            format!("{s}ой"),
            format!("{s}ой"),
            format!("{s}у"),
            format!("{s}ой"),
            format!("{s}ой"),
        ]
    } else {
        [
            lemma.to_string(),
            format!("{s}а"),
            format!("{s}у"),
            format!("{s}а"),
            format!("{s}ым"),
            format!("{s}е"),
        ]
    };
    let pl = [
        format!("{s}ы"),
        format!("{s}ых"),
        format!("{s}ым"),
        format!("{s}ых"),
        format!("{s}ыми"),
        format!("{s}ых"),
    ];
    NounParadigm {
        gender: ix.gender,
        animate: true,
        forms: sg.into_iter().chain(pl).collect(),
    }
}

/// Слова на «-мя» (время, имя, знамя): помета «°», основа с «-ен-» во всех формах,
/// кроме им. и вин. ед. Особые формы (семян, знамёна) — исключениями в словаре.
fn neuter_men(lemma: &str, ix: Index) -> NounParadigm {
    let s = lemma.strip_suffix('я').unwrap_or(lemma);
    let forms = vec![
        lemma.to_string(),
        format!("{s}ени"),
        format!("{s}ени"),
        lemma.to_string(),
        format!("{s}енем"),
        format!("{s}ени"),
        format!("{s}ена"),
        format!("{s}ён"),
        format!("{s}енам"),
        format!("{s}ена"),
        format!("{s}енами"),
        format!("{s}енах"),
    ];
    NounParadigm {
        gender: ix.gender,
        animate: ix.animate,
        forms,
    }
}

fn adjective_forms(lemma: &str, ix: Index) -> Result<AdjParadigm, LangError> {
    let stem = strip_suffix(
        lemma,
        &["ый", "ий", "ой", "ая", "яя", "ое", "ее", "ые", "ие"],
    );
    if stem.len() == lemma.len() {
        return Err(LangError(format!(
            "«{lemma}» не похоже на прилагательное (-ый, -ий, -ой)"
        )));
    }
    let stressed = lemma.ends_with("ой") || ix.stress != Stress::A;
    // m f n pl × им род дат вин тв пр (вин м/мн = им, одушевлённость — в AdjParadigm::form)
    let t: [[&str; 6]; 4] = match ix.typ {
        2 => [
            ["ий", "его", "ему", "ий", "им", "ем"],
            ["яя", "ей", "ей", "юю", "ей", "ей"],
            ["ее", "его", "ему", "ее", "им", "ем"],
            ["ие", "их", "им", "ие", "ими", "их"],
        ],
        3 => [
            [
                if stressed { "ой" } else { "ий" },
                "ого",
                "ому",
                if stressed { "ой" } else { "ий" },
                "им",
                "ом",
            ],
            ["ая", "ой", "ой", "ую", "ой", "ой"],
            ["ое", "ого", "ому", "ое", "ым", "ом"],
            ["ие", "их", "им", "ие", "ими", "их"],
        ],
        4 if !stressed => [
            ["ий", "его", "ему", "ий", "им", "ем"],
            ["ая", "ей", "ей", "ую", "ей", "ей"],
            ["ее", "его", "ему", "ее", "им", "ем"],
            ["ие", "их", "им", "ие", "ими", "их"],
        ],
        5 if !stressed => [
            ["ый", "его", "ему", "ый", "ым", "ем"],
            ["ая", "ей", "ей", "ую", "ей", "ей"],
            ["ее", "его", "ему", "ее", "ым", "ем"],
            ["ые", "ых", "ым", "ые", "ыми", "ых"],
        ],
        4 => [
            ["ой", "ого", "ому", "ой", "им", "ом"],
            ["ая", "ой", "ой", "ую", "ой", "ой"],
            ["ое", "ого", "ому", "ое", "им", "ом"],
            ["ие", "их", "им", "ие", "ими", "их"],
        ],
        _ => [
            [
                if stressed { "ой" } else { "ый" },
                "ого",
                "ому",
                if stressed { "ой" } else { "ый" },
                "ым",
                "ом",
            ],
            ["ая", "ой", "ой", "ую", "ой", "ой"],
            ["ое", "ого", "ому", "ое", "ым", "ом"],
            ["ые", "ых", "ым", "ые", "ыми", "ых"],
        ],
    };
    let mut forms = Vec::with_capacity(24);
    for row in t {
        for end in row {
            forms.push(format!("{stem}{end}"));
        }
    }
    // Тип 3, твёрдые окончания для среднего: «строгое», «строгим» (и после г/к/х — «им»).
    if ix.typ == 3 {
        for i in [4usize, 2 * 6 + 4] {
            forms[i] = format!("{stem}им");
        }
    }
    Ok(AdjParadigm { forms })
}

/// Настоящее время 3-го лица (ед, мн) по классу спряжения Зализняка.
/// Классы с чередованием в основе (6–16: писать → пишет) требуют явных форм.
fn present_by_class(inf: &str, class: &str) -> Result<Vec<String>, LangError> {
    let (base, refl) = match inf.strip_suffix("ся").or_else(|| inf.strip_suffix("сь")) {
        Some(b) => (b, true),
        None => (inf, false),
    };
    let n: u8 = class
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .map_err(|_| LangError(format!("непонятный класс спряжения «{class}»")))?;
    let err = || {
        LangError(format!(
            "глагол «{inf}» не подходит под класс {class}: задайте present явно"
        ))
    };
    let after_hush = |s: &str| s.chars().last().is_some_and(|c| "жшчщ".contains(c));
    let (sg, pl) = match n {
        1 => {
            let s = base.strip_suffix("ть").ok_or_else(err)?;
            (format!("{s}ет"), format!("{s}ют"))
        }
        2 => {
            let s = base
                .strip_suffix("овать")
                .map(|s| format!("{s}у"))
                .or_else(|| {
                    // После шипящих и ц — «у»: ночевать → ночует.
                    base.strip_suffix("евать").map(|s| {
                        let u = if s.chars().last().is_some_and(hushing) {
                            "у"
                        } else {
                            "ю"
                        };
                        format!("{s}{u}")
                    })
                })
                .ok_or_else(err)?;
            (format!("{s}ет"), format!("{s}ют"))
        }
        3 => {
            let s = base.strip_suffix("нуть").ok_or_else(err)?;
            (format!("{s}нет"), format!("{s}нут"))
        }
        4 => {
            let s = base.strip_suffix("ить").ok_or_else(err)?;
            let pl = if after_hush(s) { "ат" } else { "ят" };
            (format!("{s}ит"), format!("{s}{pl}"))
        }
        5 => {
            let s = base
                .strip_suffix("еть")
                .or_else(|| base.strip_suffix("ать"))
                .or_else(|| base.strip_suffix("ять"))
                .ok_or_else(err)?;
            let pl = if after_hush(s) { "ат" } else { "ят" };
            (format!("{s}ит"), format!("{s}{pl}"))
        }
        _ => return Err(err()),
    };
    let r = |s: String| if refl { s + "ся" } else { s };
    Ok(vec![r(sg), r(pl)])
}

impl Language for Russian {
    fn code(&self) -> &'static str {
        "ru"
    }

    fn noun(&self, lemma: &str, index: &str) -> Result<NounParadigm, LangError> {
        let mut ix = parse_index(index)?;
        let lemma = lemma.trim();
        // Имена собственные и составные: склоняем последнее слово, начало оставляем
        // («Северный тракт» задаётся двумя словами через словарь, здесь — простое слово).
        let (head, word) = match lemma.rfind(' ') {
            Some(p) => (&lemma[..=p], &lemma[p + 1..]),
            None => ("", lemma),
        };
        let lower = word.to_lowercase();
        // Мужской род на -а/-я (староста, дядя) склоняется как женский.
        if ix.gender == Gender::M
            && !ix.adjectival
            && (lower.ends_with('а') || lower.ends_with('я'))
        {
            ix.class = Gender::F;
        }
        let cap = word.chars().next().is_some_and(char::is_uppercase);
        let mut p = self.noun_forms(&lower, ix)?;
        for f in &mut p.forms {
            let mut s = String::from(head);
            if cap {
                let mut cs = f.chars();
                if let Some(c) = cs.next() {
                    s.extend(c.to_uppercase());
                    s.push_str(cs.as_str());
                }
            } else {
                s.push_str(f);
            }
            *f = s;
        }
        Ok(p)
    }

    fn adjective(&self, lemma: &str, index: &str) -> Result<AdjParadigm, LangError> {
        let ix = parse_index(index)?;
        adjective_forms(lemma.trim(), ix)
    }

    fn verb(&self, spec: &VerbSpec) -> Result<VerbForms, LangError> {
        let inf = spec.infinitive.trim();
        let past = if spec.past.len() == 4 {
            spec.past.clone()
        } else if spec.past.len() == 1 {
            let m = &spec.past[0];
            let (base, refl) = match m.strip_suffix("ся") {
                Some(b) => (b, true),
                None => (m.as_str(), false),
            };
            let stem = if let Some(s) = base.strip_suffix("ёл") {
                s.to_string()
            } else if let Some(s) = base.strip_suffix('л') {
                s.to_string()
            } else {
                base.to_string()
            };
            let r = |s: String, first: bool| {
                if refl {
                    if first { s + "ся" } else { s + "сь" }
                } else {
                    s
                }
            };
            vec![
                r(base.to_string(), true),
                r(format!("{stem}ла"), false),
                r(format!("{stem}ло"), false),
                r(format!("{stem}ли"), false),
            ]
        } else {
            let (base, refl) = if let Some(b) = inf.strip_suffix("ся") {
                (b, true)
            } else if let Some(b) = inf.strip_suffix("сь") {
                (b, true)
            } else {
                (inf, false)
            };
            let Some(stem) = base.strip_suffix("ть") else {
                return Err(LangError(format!(
                    "для глагола «{inf}» нужно явное прошедшее время (past)"
                )));
            };
            let r = |s: String, first: bool| {
                if refl {
                    if first { s + "ся" } else { s + "сь" }
                } else {
                    s
                }
            };
            vec![
                r(format!("{stem}л"), true),
                r(format!("{stem}ла"), false),
                r(format!("{stem}ло"), false),
                r(format!("{stem}ли"), false),
            ]
        };
        let present = if !spec.present.is_empty() {
            spec.present.clone()
        } else if let Some(class) = &spec.class {
            present_by_class(inf, class)?
        } else {
            Vec::new()
        };
        Ok(VerbForms {
            infinitive: inf.to_string(),
            past,
            present,
        })
    }

    fn count_form(&self, n: u64) -> (Case, Number) {
        let h = n % 100;
        if (11..=14).contains(&h) {
            return (Case::Gen, Number::Pl);
        }
        match n % 10 {
            1 => (Case::Nom, Number::Sg),
            2..=4 => (Case::Gen, Number::Sg),
            _ => (Case::Gen, Number::Pl),
        }
    }

    fn place_preposition(&self, token: &str, on: bool) -> Option<&'static str> {
        Some(match (token, on) {
            ("где" | "куда", false) => "в",
            ("где" | "куда", true) => "на",
            ("откуда", false) => "из",
            ("откуда", true) => "с",
            _ => return None,
        })
    }

    fn preposition(&self, base: &str, next_word: &str) -> String {
        let next = next_word.to_lowercase();
        let mut cs = next.chars();
        let c0 = cs.next().unwrap_or(' ');
        let c1 = cs.next().unwrap_or(' ');
        let cons1 = c1 != ' ' && !is_vowel(c1) && c1 != 'ь' && c1 != 'ъ';
        let special = |words: &[&str]| words.iter().any(|w| next == *w);
        let out = match base {
            "о" => {
                if special(&["мне", "всём", "всем", "всех", "всё"]) {
                    "обо"
                } else if "аоуэи".contains(c0) {
                    "об"
                } else {
                    "о"
                }
            }
            "в" => {
                if special(&["мне", "всём", "всем", "всех", "всё", "что"])
                    || (matches!(c0, 'в' | 'ф') && cons1)
                {
                    "во"
                } else {
                    "в"
                }
            }
            "с" => {
                if special(&["мной", "мною", "всем", "всеми"])
                    || (matches!(c0, 'с' | 'з' | 'ш' | 'ж') && cons1)
                    || c0 == 'щ'
                {
                    "со"
                } else {
                    "с"
                }
            }
            "к" => {
                if special(&["мне", "всему", "всем"]) {
                    "ко"
                } else {
                    "к"
                }
            }
            other => other,
        };
        out.to_string()
    }

    fn pronoun(&self, gender: Gender, number: Number, case: Case, after_prep: bool) -> String {
        let pl = number == Number::Pl || gender == Gender::Plural;
        let (plain, prep): ([&str; 6], [&str; 6]) = if pl {
            (
                ["они", "их", "им", "их", "ими", "них"],
                ["они", "них", "ним", "них", "ними", "них"],
            )
        } else if gender == Gender::F {
            (
                ["она", "её", "ей", "её", "ей", "ней"],
                ["она", "неё", "ней", "неё", "ней", "ней"],
            )
        } else {
            let nom = if gender == Gender::N {
                "оно"
            } else {
                "он"
            };
            (
                [nom, "его", "ему", "его", "им", "нём"],
                [nom, "него", "нему", "него", "ним", "нём"],
            )
        };
        let t = if after_prep { prep } else { plain };
        t[case.index()].to_string()
    }

    fn personal(&self, person: u8, case: Case) -> String {
        let t = if person == 1 {
            ["я", "меня", "мне", "меня", "мной", "мне"]
        } else {
            ["ты", "тебя", "тебе", "тебя", "тобой", "тебе"]
        };
        t[case.index()].to_string()
    }

    fn normalize(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut space = true;
        for c in text.chars().flat_map(char::to_lowercase) {
            let c = if c == 'ё' { 'е' } else { c };
            if c.is_alphanumeric() || c == '-' {
                out.push(c);
                space = false;
            } else if !space {
                out.push(' ');
                space = true;
            }
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(lemma: &str, ix: &str) -> NounParadigm {
        Russian.noun(lemma, ix).unwrap()
    }

    fn all(p: &NounParadigm) -> String {
        p.forms.join(" ")
    }

    #[test]
    fn masculine_hard_animate() {
        assert_eq!(
            all(&n("барон", "мо 1a")),
            "барон барона барону барона бароном бароне бароны баронов баронам баронов баронами баронах"
        );
    }

    #[test]
    fn masculine_velar() {
        let p = n("стражник", "мо 3a");
        assert_eq!(p.form(Case::Nom, Number::Pl), "стражники");
        assert_eq!(p.form(Case::Gen, Number::Pl), "стражников");
        assert_eq!(p.form(Case::Acc, Number::Sg), "стражника");
    }

    #[test]
    fn fleeting_vowel_masculine() {
        let p = n("замок", "м 1*b");
        assert_eq!(p.form(Case::Gen, Number::Sg), "замка");
        assert_eq!(p.form(Case::Acc, Number::Sg), "замок");
        assert_eq!(p.form(Case::Prep, Number::Sg), "замке");
        let p = n("кузнец", "мо 5b");
        assert_eq!(p.form(Case::Ins, Number::Sg), "кузнецом");
        assert_eq!(p.form(Case::Gen, Number::Pl), "кузнецов");
        let p = n("палец", "м 5*a");
        assert_eq!(p.form(Case::Gen, Number::Sg), "пальца");
        assert_eq!(p.form(Case::Ins, Number::Sg), "пальцем");
        assert_eq!(p.form(Case::Gen, Number::Pl), "пальцев");
        let p = n("боец", "мо 5*b");
        assert_eq!(p.form(Case::Gen, Number::Sg), "бойца");
        let p = n("день", "м 2*b");
        assert_eq!(p.form(Case::Gen, Number::Sg), "дня");
        assert_eq!(p.form(Case::Ins, Number::Sg), "днём");
        assert_eq!(p.form(Case::Gen, Number::Pl), "дней");
    }

    #[test]
    fn hushing_stress_spelling() {
        let p = n("нож", "м 4b");
        assert_eq!(p.form(Case::Ins, Number::Sg), "ножом");
        let p = n("сторож", "мо 4a");
        assert_eq!(p.form(Case::Ins, Number::Sg), "сторожем");
        assert_eq!(p.form(Case::Gen, Number::Pl), "сторожей");
        let p = n("столица", "ж 5a");
        assert_eq!(p.form(Case::Ins, Number::Sg), "столицей");
        assert_eq!(p.form(Case::Gen, Number::Sg), "столицы");
    }

    #[test]
    fn soft_stems() {
        let p = n("конь", "мо 2b");
        assert_eq!(p.form(Case::Ins, Number::Sg), "конём");
        assert_eq!(p.form(Case::Gen, Number::Pl), "коней");
        let p = n("учитель", "мо 2a");
        assert_eq!(p.form(Case::Ins, Number::Sg), "учителем");
        let p = n("неделя", "ж 2a");
        assert_eq!(p.form(Case::Gen, Number::Pl), "недель");
        let p = n("поле", "с 2c");
        assert_eq!(p.form(Case::Gen, Number::Pl), "полей");
        assert_eq!(p.form(Case::Nom, Number::Pl), "поля");
    }

    #[test]
    fn types_6_7_8() {
        let p = n("герой", "мо 6a");
        assert_eq!(p.form(Case::Gen, Number::Pl), "героев");
        assert_eq!(p.form(Case::Ins, Number::Sg), "героем");
        let p = n("армия", "ж 7a");
        assert_eq!(p.form(Case::Prep, Number::Sg), "армии");
        assert_eq!(p.form(Case::Gen, Number::Pl), "армий");
        let p = n("здание", "с 7a");
        assert_eq!(p.form(Case::Prep, Number::Sg), "здании");
        assert_eq!(p.form(Case::Gen, Number::Pl), "зданий");
        let p = n("ночь", "ж 8e");
        assert_eq!(p.form(Case::Ins, Number::Sg), "ночью");
        assert_eq!(p.form(Case::Gen, Number::Pl), "ночей");
        assert_eq!(p.form(Case::Dat, Number::Pl), "ночам");
        let p = n("дверь", "ж 8e");
        assert_eq!(p.form(Case::Dat, Number::Pl), "дверям");
    }

    #[test]
    fn fleeting_vowel_feminine_neuter() {
        assert_eq!(
            n("девушка", "жо 3*a").form(Case::Gen, Number::Pl),
            "девушек"
        );
        assert_eq!(n("окно", "с 1*d").form(Case::Gen, Number::Pl), "окон");
        assert_eq!(n("копейка", "ж 3*a").form(Case::Gen, Number::Pl), "копеек");
        assert_eq!(n("песня", "ж 2*a").form(Case::Gen, Number::Pl), "песен");
    }

    #[test]
    fn feminine_animate_plural_acc() {
        let p = n("баронесса", "жо 1a");
        assert_eq!(p.form(Case::Acc, Number::Sg), "баронессу");
        assert_eq!(p.form(Case::Acc, Number::Pl), "баронесс");
        assert_eq!(p.form(Case::Ins, Number::Sg), "баронессой");
    }

    #[test]
    fn proper_names_keep_capital() {
        let p = n("Гарольд", "мо 1a");
        assert_eq!(p.form(Case::Dat, Number::Sg), "Гарольду");
        let p = n("Марта", "жо 1a");
        assert_eq!(p.form(Case::Gen, Number::Sg), "Марты");
    }

    #[test]
    fn adjectives() {
        let a = Russian.adjective("старый", "п 1a").unwrap();
        assert_eq!(a.form(Gender::M, Number::Sg, Case::Gen, false), "старого");
        assert_eq!(a.form(Gender::F, Number::Sg, Case::Acc, false), "старую");
        assert_eq!(a.form(Gender::M, Number::Sg, Case::Acc, true), "старого");
        assert_eq!(a.form(Gender::M, Number::Sg, Case::Acc, false), "старый");
        let a = Russian.adjective("синий", "п 2a").unwrap();
        assert_eq!(a.form(Gender::F, Number::Sg, Case::Nom, false), "синяя");
        let a = Russian.adjective("хороший", "п 4a").unwrap();
        assert_eq!(a.form(Gender::N, Number::Sg, Case::Nom, false), "хорошее");
        let a = Russian.adjective("большой", "п 4b").unwrap();
        assert_eq!(a.form(Gender::M, Number::Sg, Case::Prep, false), "большом");
        let a = Russian.adjective("строгий", "п 3a").unwrap();
        assert_eq!(a.form(Gender::M, Number::Sg, Case::Ins, false), "строгим");
        assert_eq!(a.form(Gender::F, Number::Sg, Case::Gen, false), "строгой");
    }

    #[test]
    fn adjectival_noun() {
        let p = n("часовой", "мо п 1b");
        assert_eq!(p.form(Case::Gen, Number::Sg), "часового");
        assert_eq!(p.form(Case::Nom, Number::Pl), "часовые");
        assert_eq!(p.form(Case::Acc, Number::Pl), "часовых");
    }

    #[test]
    fn verbs() {
        let v = Russian
            .verb(&VerbSpec {
                infinitive: "вернуться".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(v.past, ["вернулся", "вернулась", "вернулось", "вернулись"]);
        let v = Russian
            .verb(&VerbSpec {
                infinitive: "идти".into(),
                past: vec!["шёл".into()],
                present: vec!["идёт".into(), "идут".into()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(v.past, ["шёл", "шла", "шло", "шли"]);
        assert_eq!(v.present(Number::Pl), "идут");
        assert!(
            Russian
                .verb(&VerbSpec {
                    infinitive: "печь".into(),
                    ..Default::default()
                })
                .is_err()
        );
    }

    #[test]
    fn counts() {
        let p = n("стражник", "мо 3a");
        let say = |k: u64| {
            let (c, num) = Russian.count_form(k);
            format!("{k} {}", p.form(c, num))
        };
        assert_eq!(say(1), "1 стражник");
        assert_eq!(say(2), "2 стражника");
        assert_eq!(say(5), "5 стражников");
        assert_eq!(say(11), "11 стражников");
        assert_eq!(say(21), "21 стражник");
        assert_eq!(say(104), "104 стражника");
    }

    #[test]
    fn prepositions() {
        let r = Russian;
        assert_eq!(r.preposition("о", "бароне"), "о");
        assert_eq!(r.preposition("о", "отце"), "об");
        assert_eq!(r.preposition("о", "Эрике"), "об");
        assert_eq!(r.preposition("о", "мне"), "обо");
        assert_eq!(r.preposition("в", "Вроцлаве"), "во");
        assert_eq!(r.preposition("в", "замке"), "в");
        assert_eq!(r.preposition("с", "стражником"), "со");
        assert_eq!(r.preposition("с", "сыном"), "с");
        assert_eq!(r.preposition("к", "мне"), "ко");
    }

    #[test]
    fn pronouns_and_normalize() {
        let r = Russian;
        assert_eq!(r.pronoun(Gender::M, Number::Sg, Case::Prep, true), "нём");
        assert_eq!(r.pronoun(Gender::F, Number::Sg, Case::Gen, true), "неё");
        assert_eq!(r.pronoun(Gender::F, Number::Sg, Case::Gen, false), "её");
        assert_eq!(
            r.normalize("  А где Сейчас, ёлки, барон?! "),
            "а где сейчас елки барон"
        );
    }
}
