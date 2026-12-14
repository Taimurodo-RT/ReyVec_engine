//! Таблица согласования русского: прилагательное с существительным, число с существительным,
//! прошедшее время с родом, местоимения после предлога, о/об/обо, с/со, в/во, к/ко.
//!
//! Таблица пишется в снимок `snapshots/agreement.txt`; любое изменение видно диффом.
//! Снимок отсматривает носитель языка. Обновить: `UPDATE_SNAPSHOTS=1 cargo test -p dlg-build`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use dlg_build::make_forms;
use dlg_lang::{Case, Gender, Language, Number, VerbSpec};
use dlg_lang_ru::Russian;

/// Опорные слова: по одушевлённому и неодушевлённому на каждый род, только множественное
/// и трудные случаи (мужской род на -а, третье склонение, второй предложный, несклоняемое,
/// фамилия).
const WORDS: [(&str, &str); 12] = [
    ("мельник", "мо 3a"),
    ("амулет", "м 1a"),
    ("травница", "жо 5a"),
    ("монета", "ж 1a"),
    ("чудовище", "со 4a"),
    ("зелье", "с 6*a"),
    ("ворота", "мн с 1a"),
    ("староста", "мо 1a"),
    ("дверь", "ж 8e"),
    ("лес", "м 1c① П2"),
    ("кофе", "м 0"),
    ("Петров", "мо фам"),
];

const CASES: [(Case, &str); 6] = [
    (Case::Nom, "им"),
    (Case::Gen, "род"),
    (Case::Dat, "дат"),
    (Case::Acc, "вин"),
    (Case::Ins, "тв"),
    (Case::Prep, "пр"),
];

fn render() -> String {
    let ru = Russian;
    let old = ru.adjective("старый", "п 1a").unwrap();
    let big = ru.adjective("большой", "п 4b").unwrap();
    let blue = ru.adjective("синий", "п 2a").unwrap();
    let go = ru
        .verb(&VerbSpec {
            infinitive: "уйти".into(),
            past: vec!["ушёл".into(), "ушла".into(), "ушло".into(), "ушли".into()],
            present: vec!["уйдёт".into(), "уйдут".into()],
            class: None,
        })
        .unwrap();
    let mut out = String::new();
    for (lemma, index) in WORDS {
        let f = make_forms(&ru, lemma, index, &BTreeMap::new(), &None).unwrap();
        let p = ru.noun(lemma, index).unwrap();
        let (g, anim) = (p.gender, p.animate);
        let form = |c: Case, n: Number| f.forms[n as usize * 6 + c.index()].clone();
        let _ = writeln!(out, "== {lemma} ({index})");
        // Прилагательное + существительное.
        for (num, name) in [(Number::Sg, "ед"), (Number::Pl, "мн")] {
            if g == Gender::Plural && num == Number::Sg {
                continue;
            }
            let row: Vec<String> = CASES
                .iter()
                .map(|&(c, _)| {
                    let a = old.form(g, num, c, anim);
                    format!("{a} {}", form(c, num))
                })
                .collect();
            let _ = writeln!(out, "  старый, {name}: {}", row.join(" · "));
        }
        let gsg = if g == Gender::Plural {
            Number::Pl
        } else {
            Number::Sg
        };
        let _ = writeln!(
            out,
            "  большой/синий: {} {} · {} {} · {} {}",
            big.form(g, gsg, Case::Nom, anim),
            form(Case::Nom, gsg),
            big.form(g, gsg, Case::Ins, anim),
            form(Case::Ins, gsg),
            blue.form(g, gsg, Case::Gen, anim),
            form(Case::Gen, gsg),
        );
        // Число + существительное.
        let counts: Vec<String> = [1u64, 2, 3, 5, 11, 12, 21, 22, 25, 101, 111]
            .iter()
            .map(|&n| {
                let (c, num) = ru.count_form(n);
                let num = if g == Gender::Plural { Number::Pl } else { num };
                format!("{n} {}", form(c, num))
            })
            .collect();
        let _ = writeln!(out, "  числа: {}", counts.join(", "));
        // Прошедшее время по роду.
        let _ = writeln!(
            out,
            "  прош.: {} {} · мн.: {} {}",
            form(Case::Nom, gsg),
            go.past(g, gsg),
            form(Case::Nom, Number::Pl),
            go.past(g, Number::Pl)
        );
        // Предлоги перед формами.
        let pr = |base: &str, w: String| format!("{} {w}", ru.preposition(base, &w));
        let loc = f.forms.get(12).cloned();
        let _ = writeln!(
            out,
            "  предлоги: {} · {} · {} · {} · {}{}",
            pr("о", form(Case::Prep, gsg)),
            pr("с", form(Case::Ins, gsg)),
            pr("к", form(Case::Dat, gsg)),
            pr("в", form(Case::Acc, gsg)),
            pr("у", form(Case::Gen, gsg)),
            loc.map_or(String::new(), |l| format!(" · {}", pr("в", l))),
        );
        // Местоимение вместо слова.
        let pron = |c: Case, prep: bool| ru.pronoun(g, gsg, c, prep);
        let _ = writeln!(
            out,
            "  местоим.: {} · {} · у {} · с {} · о {} · к {}",
            pron(Case::Nom, false),
            pron(Case::Acc, false),
            pron(Case::Gen, true),
            pron(Case::Ins, true),
            pron(Case::Prep, true),
            pron(Case::Dat, true),
        );
    }
    // Варианты предлогов перед трудными словами.
    let _ = writeln!(out, "== варианты предлогов");
    let pairs: [(&str, &[&str]); 4] = [
        (
            "о",
            &[
                "амулете",
                "озере",
                "ухе",
                "игре",
                "эльфе",
                "ёлке",
                "юге",
                "яблоке",
                "мне",
                "всём",
                "всех",
                "барон",
            ],
        ),
        (
            "с",
            &[
                "стражником",
                "сестрой",
                "щитом",
                "звоном",
                "шумом",
                "жрецом",
                "мной",
                "всеми",
                "севера",
                "ним",
            ],
        ),
        (
            "в",
            &[
                "вторник",
                "Владимире",
                "Франции",
                "фонаре",
                "всём",
                "мне",
                "лесу",
                "воде",
                "что",
            ],
        ),
        ("к", &["мне", "всему", "кузнецу", "барону"]),
    ];
    for (base, words) in pairs {
        let row: Vec<String> = words
            .iter()
            .map(|w| format!("{} {w}", ru.preposition(base, w)))
            .collect();
        let _ = writeln!(out, "  {base}: {}", row.join(" · "));
    }
    let _ = writeln!(out, "== я и ты");
    for person in [1u8, 2] {
        let row: Vec<String> = CASES
            .iter()
            .map(|&(c, n)| format!("{n} {}", ru.personal(person, c)))
            .collect();
        let _ = writeln!(out, "  {person}-е лицо: {}", row.join(" · "));
    }
    out
}

#[test]
fn agreement_table_matches_snapshot() {
    let got = render();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots/agreement.txt");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/snapshots")).unwrap();
        std::fs::write(path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).unwrap_or_default();
    if got != want {
        let diff: Vec<String> = got
            .lines()
            .zip(want.lines().chain(std::iter::repeat("")))
            .filter(|(g, w)| g != w)
            .take(20)
            .map(|(g, w)| format!("  было: {w}\n  стало: {g}"))
            .collect();
        panic!(
            "таблица согласования изменилась (UPDATE_SNAPSHOTS=1 — принять):\n{}",
            diff.join("\n")
        );
    }
}
