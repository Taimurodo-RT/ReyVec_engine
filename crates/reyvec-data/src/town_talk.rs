//! Слухи города (Жм.5, `docs/roadmap/posle-fabriki.md`): события прогона
//! [`crate::town_life`] расходятся по жителям — кто видел сам, кто слышал от родни и
//! соседей, — и житель рассказывает о них: «Вчера Фёдор Воронов и Анна Ильина
//! подрались прямо на улице (слышала от мужа)».
//!
//! Правило: участники знают сразу; взрослые того же района видят с шансом
//! [`SEE`]. Каждый день, пока новости не больше [`FRESH`] дней, знающий пересказывает
//! её родне (шанс 60 %) и двум случайным соседям по району (шанс 50 %). Ссоры не
//! пересказывают — их слишком много; драки, переезды, смены работы, бедность и
//! закрытые ремёсла — да.
//!
//! Это сторона города; разговор с жителем в игре ведёт «Речь» (`dlg-*`), куда эти
//! знания пойдут фактами отдельным шагом.

use std::collections::BTreeMap;

use crate::residents::Town;
use crate::town_life::{Chronicle, Kind};

/// Шанс увидеть событие своего района.
pub const SEE: f64 = 0.25;
/// Сколько дней новость пересказывают.
pub const FRESH: u32 = 7;

/// Что знает житель: событие (номер в журнале), с какого дня и от кого (`None` —
/// видел сам или участвовал).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub event: usize,
    pub day: u32,
    pub from: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rumors {
    pub days: u32,
    /// Житель → что он знает.
    pub knows: Vec<Vec<Heard>>,
}

fn news(kind: &Kind) -> bool {
    !matches!(kind, Kind::Quarrel)
}

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

/// Слухи по журналу `life` за все его дни.
pub fn spread(life: &Chronicle, seed: u64) -> Rumors {
    let town: &Town = &life.town;
    let n = town.people.len();
    let mut rng = Rng(seed ^ 0x510e_527f_ade6_82d1);
    let mut knows: Vec<Vec<Heard>> = vec![Vec::new(); n];
    let mut known: BTreeMap<(usize, usize), ()> = BTreeMap::new();
    let mut by_district: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in town.people.iter().enumerate() {
        if p.age >= 12 {
            by_district.entry(p.district.as_str()).or_default().push(i);
        }
    }
    let mut learn = |knows: &mut Vec<Vec<Heard>>, who: usize, h: Heard| {
        if known.insert((who, h.event), ()).is_none() {
            knows[who].push(h);
        }
    };
    for day in 1..=life.days {
        for (e, ev) in life.events.iter().enumerate() {
            if ev.day != day || !news(&ev.kind) {
                continue;
            }
            for &w in &ev.who {
                learn(
                    &mut knows,
                    w,
                    Heard {
                        event: e,
                        day,
                        from: None,
                    },
                );
            }
            for &w in by_district.get(ev.place.as_str()).into_iter().flatten() {
                if rng.unit() < SEE {
                    learn(
                        &mut knows,
                        w,
                        Heard {
                            event: e,
                            day,
                            from: None,
                        },
                    );
                }
            }
        }
        // Пересказы: только то, что знали до сегодняшнего дня.
        let mut told = Vec::new();
        for (who, list) in knows.iter().enumerate() {
            for h in list {
                if h.day >= day || day - life.events[h.event].day > FRESH {
                    continue;
                }
                for &k in &town.people[who].kin {
                    if rng.unit() < 0.6 {
                        told.push((k, h.event, who));
                    }
                }
                if let Some(near) = by_district.get(town.people[who].district.as_str()) {
                    for _ in 0..2 {
                        let k = near[rng.below(near.len())];
                        if k != who && rng.unit() < 0.5 {
                            told.push((k, h.event, who));
                        }
                    }
                }
            }
        }
        for (k, event, from) in told {
            learn(
                &mut knows,
                k,
                Heard {
                    event,
                    day,
                    from: Some(from),
                },
            );
        }
    }
    Rumors {
        days: life.days,
        knows,
    }
}

/// «сегодня», «вчера», «3 дня назад».
fn when(today: u32, day: u32) -> String {
    match today.saturating_sub(day) {
        0 => "Сегодня".into(),
        1 => "Вчера".into(),
        d => crate::town_life::plural(d as usize, "день назад", "дня назад", "дней назад"),
    }
}

impl Rumors {
    /// Сколько жителей знает о событии.
    pub fn known_by(&self, event: usize) -> usize {
        self.knows
            .iter()
            .filter(|l| l.iter().any(|h| h.event == event))
            .count()
    }

    /// Что рассказывает житель `who`: свежие новости первыми, не больше `limit`.
    pub fn says(&self, life: &Chronicle, who: usize, limit: usize) -> Vec<String> {
        let town = &life.town;
        let male = town.people[who].male;
        let g = |m: &'static str, f: &'static str| if male { m } else { f };
        // О себе житель сплетен не рассказывает.
        let mut list: Vec<Heard> = self.knows[who]
            .iter()
            .copied()
            .filter(|h| !life.events[h.event].who.contains(&who))
            .collect();
        list.sort_by_key(|h| std::cmp::Reverse(life.events[h.event].day));
        list.iter()
            .take(limit)
            .map(|h| {
                let ev = &life.events[h.event];
                let source = match h.from {
                    None => format!(" ({} своими глазами)", g("видел", "видела")),
                    Some(f) if ev.who.contains(&f) => {
                        let them = if town.people[f].male {
                            "от него самого"
                        } else {
                            "от неё самой"
                        };
                        format!(
                            " ({} {them}, {})",
                            g("слышал", "слышала"),
                            town.people[f].name
                        )
                    }
                    Some(f) => {
                        let rel = if town.people[who].kin.contains(&f) {
                            "от родни"
                        } else {
                            "от соседей"
                        };
                        format!(
                            " ({} {rel}: {})",
                            g("слышал", "слышала"),
                            town.people[f].name
                        )
                    }
                };
                format!("{} {}{source}", when(self.days, ev.day), ev.tell)
            })
            .collect()
    }

    /// Отчёт: сколько знают о каждой новости и что говорят те, кто знает больше всех.
    pub fn report(&self, life: &Chronicle, people: usize) -> String {
        let mut s = String::from("Кто сколько знает о новостях:\n");
        for (e, ev) in life.events.iter().enumerate() {
            if !news(&ev.kind) {
                continue;
            }
            s.push_str(&format!(
                "  день {:>3}: {} — знают {}\n",
                ev.day,
                ev.text,
                self.known_by(e)
            ));
        }
        // По одному рассказчику на район — тот, кто знает больше всех.
        let mut best: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, p) in life.town.people.iter().enumerate() {
            let b = best.entry(p.district.as_str()).or_insert(i);
            if self.knows[i].len() > self.knows[*b].len() {
                *b = i;
            }
        }
        let gossips: Vec<usize> = best.into_values().collect();
        s.push_str("\nЧто рассказывают:\n");
        for &who in gossips.iter().take(people) {
            if self.knows[who].is_empty() {
                break;
            }
            let p = &life.town.people[who];
            s.push_str(&format!("  {} ({}, {}):\n", p.name, p.age, p.district));
            for line in self.says(life, who, 3) {
                s.push_str(&format!("    — {line}\n"));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Data;

    const JOBS: &str = r#"(format: "reyvec-table", version: 1, title: "Профессии",
        columns: [(id: "name", kind: Text), (id: "ot", kind: Int()), (id: "do", kind: Int()),
            (id: "ves", kind: Float()), (id: "rajon", kind: Text), (id: "dohod", kind: Float())],
        rows: [
            (id: "fermer", values: {"name": "Фермер", "ot": 16.0, "do": 70.0, "ves": 3.0, "rajon": "поля", "dohod": 2.0}),
            (id: "kuznec", values: {"name": "Кузнец", "ot": 20.0, "do": 60.0, "ves": 1.0, "rajon": "слобода", "dohod": 8.0}),
        ])"#;

    #[test]
    fn news_spreads_from_witnesses_to_kin_and_neighbours() {
        let rules = crate::residents::rules(&Data::from_texts(&[("professii.rtable", JOBS)]).0)
            .unwrap()
            .0;
        let life = crate::town_life::live(&rules, rules.town(150, 3), 30, 1);
        let r = spread(&life, 1);
        assert_eq!(r, spread(&life, 1));
        let (e, ev) = life
            .events
            .iter()
            .enumerate()
            .find(|(_, ev)| news(&ev.kind) && ev.day + FRESH < 30)
            .expect("за месяц есть новости");
        // Участники знают, и знают не только они.
        for &w in &ev.who {
            assert!(r.knows[w].iter().any(|h| h.event == e && h.from.is_none()));
        }
        assert!(r.known_by(e) > ev.who.len(), "{}", r.report(&life, 3));
        // Пересказ — всегда от того, кто знал раньше.
        for list in &r.knows {
            for h in list {
                if let Some(f) = h.from {
                    let src = r.knows[f].iter().find(|x| x.event == h.event).unwrap();
                    assert!(src.day < h.day);
                }
            }
        }
        // Ссоры не пересказывают.
        assert!(
            r.knows
                .iter()
                .flatten()
                .all(|h| news(&life.events[h.event].kind))
        );
        let rep = r.report(&life, 3);
        assert!(
            rep.contains("Что рассказывают") && rep.contains("назад") || rep.contains("Вчера"),
            "{rep}"
        );
    }

    #[test]
    fn days_ago_in_words() {
        assert_eq!(when(10, 10), "Сегодня");
        assert_eq!(when(10, 9), "Вчера");
        assert_eq!(when(10, 7), "3 дня назад");
        assert_eq!(when(10, 4), "6 дней назад");
    }
}
