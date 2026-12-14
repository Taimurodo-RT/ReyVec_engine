//! Рч.6в: корпус фраз игрока (`data/corpus.tsv`) на мире «Слобода».
//!
//! У каждой фразы записан правильный фрейм: акт, предмет, отношение, объект, отрицание
//! (и тема — пока только метка для Рч.8). Тест считает точность по группам и по слотам,
//! пишет отчёт со списком промахов в `snapshots/corpus_report.txt` и не пускает падение
//! ниже порога. Порог можно только поднимать. Обновить отчёт:
//! `UPDATE_SNAPSHOTS=1 cargo test -p dlg-testkit --test corpus`.

use std::collections::BTreeMap;
use std::path::Path;

use dlg_core::parser::{ParseCtx, parse};
use dlg_testkit::build_content;
use dlg_types::*;

/// Порог точности целой фразы, в процентах. Только поднимать.
const MIN_EXACT: u32 = 87;
/// Порог точности акта, в процентах. Только поднимать.
const MIN_ACT: u32 = 96;

const DATA: &str = include_str!("data/corpus.tsv");

#[derive(Default)]
struct Score {
    rows: u32,
    exact: u32,
    slots: [(u32, u32); 5],
}

impl Score {
    fn pct(a: u32, b: u32) -> u32 {
        (a * 100).checked_div(b).unwrap_or(100)
    }
}

const SLOTS: [&str; 5] = ["акт", "предмет", "отношение", "объект", "отрицание"];

fn act_code(a: Option<Act>) -> &'static str {
    match a {
        None => "-",
        Some(Act::Ask) => "Ask",
        Some(Act::Tell) => "Tell",
        Some(Act::Request) => "Request",
        Some(Act::Offer) => "Offer",
        Some(Act::Threaten) => "Threaten",
        Some(Act::Promise) => "Promise",
        Some(Act::Greet) => "Greet",
        Some(Act::Farewell) => "Farewell",
    }
}

struct Report {
    text: String,
    exact: u32,
    act: u32,
}

fn run() -> Report {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/dialog/ru-test");
    let (pack, _) = build_content(&dir).expect("Слобода собирается");
    let lang = dlg_core::language_for(&pack.lang);
    let key = |c: Option<ConceptId>| c.map_or("-".to_string(), |c| pack.concept(c).key.clone());
    let rel = |r: Option<RelationId>| r.map_or("-".to_string(), |r| pack.relation(r).key.clone());
    let lookup = |k: &str| {
        (k != "-").then(|| {
            pack.concept_by_key(k)
                .unwrap_or_else(|| panic!("в корпусе неизвестное понятие {k}"))
        })
    };
    let mut ctx = ParseCtx {
        last_subject: None,
        last_place: None,
        addressee: None,
        max_chars: 200,
    };
    let mut groups: BTreeMap<String, Score> = BTreeMap::new();
    let mut total = Score::default();
    let mut misses = String::new();
    for line in DATA.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(k) = line.strip_prefix("@@") {
            ctx.addressee = lookup(k);
            continue;
        }
        if let Some(k) = line.strip_prefix('@') {
            ctx.last_subject = lookup(k);
            ctx.last_place = ctx
                .last_subject
                .filter(|&c| pack.concept(c).kind == pack::ConceptKind::Place);
            continue;
        }
        let c: Vec<&str> = line.split('\t').collect();
        assert!(c.len() >= 7, "строка корпуса без колонок: {line}");
        let (group, phrase) = (c[0], c[1]);
        let f = parse(&pack, lang.as_ref(), phrase, &ctx).frame;
        let got = [
            act_code(f.act).to_string(),
            key(f.subject),
            rel(f.relation),
            key(f.object),
            if f.negated { "не" } else { "-" }.to_string(),
        ];
        let want = [c[2], c[3], c[4], c[5], c[6]];
        // Мусор понят правильно, если акта нет или это пустой вопрос без предмета.
        let garbage_ok = want[0] == "-"
            && (f.act.is_none()
                || (f.act == Some(Act::Ask)
                    && f.subject.is_none()
                    && f.relation.is_none()
                    && f.object.is_none()));
        let g = groups.entry(group.to_string()).or_default();
        let mut ok_all = true;
        for i in 0..5 {
            if want[i] == "*" {
                continue;
            }
            let ok = if want[0] == "-" {
                garbage_ok
            } else {
                got[i] == want[i]
            };
            ok_all &= ok;
            for s in [&mut *g, &mut total] {
                s.slots[i].1 += 1;
                s.slots[i].0 += ok as u32;
            }
        }
        for s in [&mut *g, &mut total] {
            s.rows += 1;
            s.exact += ok_all as u32;
        }
        if !ok_all {
            misses += &format!(
                "  [{group}] {phrase}\n      ждали: {}\n      вышло: {}\n",
                want.join(" "),
                got.join(" ")
            );
        }
    }
    let mut text = format!(
        "Корпус фраз игрока: {} фраз, целиком верно {}%, акт {}%, предмет {}%, отношение {}%, объект {}%, отрицание {}%\n\n",
        total.rows,
        Score::pct(total.exact, total.rows),
        Score::pct(total.slots[0].0, total.slots[0].1),
        Score::pct(total.slots[1].0, total.slots[1].1),
        Score::pct(total.slots[2].0, total.slots[2].1),
        Score::pct(total.slots[3].0, total.slots[3].1),
        Score::pct(total.slots[4].0, total.slots[4].1),
    );
    text += "По группам (фраз, целиком верно):\n";
    for (name, s) in &groups {
        let worst = (0..5)
            .filter(|&i| s.slots[i].1 > 0 && s.slots[i].0 < s.slots[i].1)
            .map(|i| format!("{} {}%", SLOTS[i], Score::pct(s.slots[i].0, s.slots[i].1)))
            .collect::<Vec<_>>()
            .join(", ");
        text += &format!(
            "  {name}: {} — {}%{}\n",
            s.rows,
            Score::pct(s.exact, s.rows),
            if worst.is_empty() {
                String::new()
            } else {
                format!(" ({worst})")
            }
        );
    }
    text += "\nПромахи:\n";
    text += &misses;
    Report {
        text,
        exact: Score::pct(total.exact, total.rows),
        act: Score::pct(total.slots[0].0, total.slots[0].1),
    }
}

#[test]
fn corpus_accuracy_not_below_threshold() {
    let r = run();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/corpus_report.txt"
    );
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::write(path, &r.text).unwrap();
    }
    let head = r.text.lines().next().unwrap_or_default();
    assert!(
        r.exact >= MIN_EXACT && r.act >= MIN_ACT,
        "точность разбора упала ниже порога ({MIN_EXACT}% целиком, {MIN_ACT}% акт):\n{head}"
    );
    let want = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        r.text == want,
        "отчёт корпуса изменился (UPDATE_SNAPSHOTS=1 — принять):\n{head}"
    );
}
