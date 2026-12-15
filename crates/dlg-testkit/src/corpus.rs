//! Корпус фраз игрока (Рч.6в): у каждой фразы правильный фрейм, прогон считает точность
//! разбора по группам и слотам и пишет отчёт с промахами.

use std::collections::BTreeMap;
use std::path::Path;

use dlg_core::parser::{ParseCtx, parse};
use dlg_types::*;

use crate::build_content;

/// Корпус «Слободы», лежит рядом с тестами.
pub const SLOBODA: &str = include_str!("../tests/data/corpus.tsv");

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

pub struct Report {
    /// Отчёт целиком: итог, группы, промахи.
    pub text: String,
    /// Точность целой фразы и акта, в процентах.
    pub exact: u32,
    pub act: u32,
}

/// Прогнать корпус `data` (формат `corpus.tsv`) на наборе `content`.
pub fn run(content: &Path, data: &str) -> Result<Report, String> {
    let (pack, _) = build_content(content)?;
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
    for line in data.lines() {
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
    Ok(Report {
        text,
        exact: Score::pct(total.exact, total.rows),
        act: Score::pct(total.slots[0].0, total.slots[0].1),
    })
}
