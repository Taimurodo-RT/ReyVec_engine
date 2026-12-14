//! Эталонные формы русских слов (`tests/data/paradigms.tsv`) и общие свойства склонения.
//!
//! Эталон сверен со словарём вне репозитория; здесь формы строятся заново и сравниваются.
//! Если строка разошлась — сломалось склонение (или поменялся индекс в эталоне).

use std::collections::BTreeMap;

use dlg_build::make_forms;
use dlg_lang::{Case, Gender, Language, Number, VerbSpec};
use dlg_lang_ru::Russian;

const DATA: &str = include_str!("data/paradigms.tsv");

fn overrides(s: &str) -> BTreeMap<String, String> {
    let mut ov = BTreeMap::new();
    if s != "-" {
        for kv in s.split(';') {
            let (k, v) = kv
                .trim()
                .split_once('=')
                .expect("исключение вида «падеж число=форма»");
            ov.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    ov
}

fn list(s: &str) -> Vec<String> {
    if s == "-" {
        Vec::new()
    } else {
        s.split(',').map(str::to_string).collect()
    }
}

/// Построить строку форм так же, как она записана в эталоне.
fn build(row: &[&str]) -> Result<String, String> {
    let ru = Russian;
    match row[0] {
        "N" => {
            make_forms(&ru, row[1], row[2], &overrides(row[3]), &None).map(|f| f.forms.join(" "))
        }
        "A" => ru
            .adjective(row[1], row[2])
            .map(|p| p.forms.join(" "))
            .map_err(|e| e.0),
        "V" => {
            let spec = VerbSpec {
                infinitive: row[1].to_string(),
                class: (row[2] != "-").then(|| row[2].to_string()),
                past: list(row[3]),
                present: list(row[4]),
            };
            ru.verb(&spec)
                .map(|v| format!("{} | {}", v.past.join(" "), v.present.join(" ")))
                .map_err(|e| e.0)
        }
        k => Err(format!("неизвестный вид строки «{k}»")),
    }
}

fn rows() -> Vec<Vec<&'static str>> {
    DATA.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split('\t').collect())
        .collect()
}

#[test]
fn etalon_forms_match() {
    let rows = rows();
    assert!(rows.len() >= 350, "эталон слишком мал: {}", rows.len());
    let mut bad = Vec::new();
    for row in &rows {
        let want = *row.last().unwrap();
        match build(row) {
            Ok(got) if got == want => {}
            Ok(got) => {
                let diff: Vec<String> = got
                    .split(' ')
                    .zip(want.split(' '))
                    .filter(|(g, w)| g != w)
                    .map(|(g, w)| format!("{g} вместо {w}"))
                    .collect();
                bad.push(format!("{} «{}»: {}", row[0], row[1], diff.join(", ")));
            }
            Err(e) => bad.push(format!("{} «{}»: ошибка {e}", row[0], row[1])),
        }
    }
    assert!(
        bad.is_empty(),
        "{} из {} слов разошлись с эталоном:\n{}",
        bad.len(),
        rows.len(),
        bad.join("\n")
    );
}

fn cyrillic_word(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| matches!(c, 'а'..='я' | 'ё' | 'А'..='Я' | 'Ё' | '-'))
}

/// Свойства, которые держатся для любого существительного эталона.
#[test]
fn noun_properties() {
    let ru = Russian;
    for row in rows().iter().filter(|r| r[0] == "N") {
        let (lemma, index) = (row[1], row[2]);
        let p = ru.noun(lemma, index).unwrap();
        assert!(p.forms.len() >= 12, "{lemma}: мало форм");
        for f in &p.forms {
            assert!(cyrillic_word(f), "{lemma}: странная форма «{f}»");
        }
        if p.gender == Gender::Plural {
            assert_eq!(p.form(Case::Nom, Number::Pl), lemma, "{lemma}: им. мн.");
            continue;
        }
        assert_eq!(
            p.form(Case::Nom, Number::Sg),
            lemma,
            "{lemma}: им. ед. = лемма"
        );
        let acc_pl = p.form(Case::Acc, Number::Pl);
        let by = if p.animate { Case::Gen } else { Case::Nom };
        assert_eq!(acc_pl, p.form(by, Number::Pl), "{lemma}: вин. мн.");
        if index.starts_with('м') && !lemma.ends_with('а') && !lemma.ends_with('я') {
            assert_eq!(
                p.form(Case::Acc, Number::Sg),
                p.form(by, Number::Sg),
                "{lemma}: вин. ед. мужского рода"
            );
        }
        if index
            .split_whitespace()
            .any(|t| t == "п" || t == "фам" || t == "0")
        {
            continue; // субстантивы (портной), фамилии и несклоняемые — по своим правилам
        }
        // Предложный и дательный множественного всегда на -ах/-ях и -ам/-ям.
        let prep = p.form(Case::Prep, Number::Pl);
        assert!(
            prep.ends_with("ах") || prep.ends_with("ях"),
            "{lemma}: {prep}"
        );
        let dat = p.form(Case::Dat, Number::Pl);
        assert!(dat.ends_with("ам") || dat.ends_with("ям"), "{lemma}: {dat}");
    }
}

/// Любой разумный индекс на подходящем слове даёт формы без паники и мусора.
#[test]
fn every_index_builds() {
    let ru = Russian;
    let words: [(&str, &str); 9] = [
        ("м", "стол"),
        ("м", "камень"),
        ("м", "герой"),
        ("ж", "лиса"),
        ("ж", "буря"),
        ("ж", "тень"),
        ("с", "окно"),
        ("с", "поле"),
        ("мн", "ворота"),
    ];
    let mut n = 0;
    for (g, w) in words {
        for t in 1..=8 {
            for star in ["", "*"] {
                for s in ["a", "b", "c", "d", "e", "f"] {
                    for mark in ["", "①", "②"] {
                        let ix = format!("{g} {t}{star}{s}{mark}");
                        let p = ru.noun(w, &ix).unwrap();
                        for f in &p.forms {
                            assert!(cyrillic_word(f), "{w} {ix}: «{f}»");
                        }
                        n += 1;
                    }
                }
            }
        }
    }
    assert!(n > 2000);
}
