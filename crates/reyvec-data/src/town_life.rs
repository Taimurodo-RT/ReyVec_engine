//! Город без игрока (Жм.3, `docs/roadmap/posle-fabriki.md`): жители фабрики
//! ([`crate::residents`]) живут N дней без графики, итог — журнал событий и сводка
//! «за месяц: 3 переезда, 1 драка, пекарня закрылась».
//!
//! Правила — простые, чтобы их можно было объяснить, а не настоящая модель города:
//! - деньги у семьи общие; каждый день работающие приносят доход профессии, каждый
//!   член семьи съедает [`FOOD`];
//! - доход профессии падает, когда работников в ней больше, чем было в начале (рынок
//!   насыщен): `доход × min(1, было / стало)`;
//! - семья без денег голодает; голодный взрослый раз в несколько дней ищет работу
//!   выгоднее (среди подходящих по возрасту) — «сменил работу»; если работа главы
//!   в другом районе, семья «переезжает»;
//! - профессия, где не осталось работников, «закрылась»; первый, кто снова в неё
//!   пошёл, — «открылась»;
//! - соседи по району встречаются: голодные чаще ссорятся, сытые дружат; три ссоры
//!   подряд без примирения или ссора двух голодных (через раз) — «драка».

use std::collections::BTreeMap;

use crate::residents::{Rules, Town};

/// Сколько съедает один житель в день (в деньгах).
pub const FOOD: f64 = 1.5;

/// Событие журнала.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Job,
    Move,
    Closed,
    Opened,
    Quarrel,
    Fight,
    Hungry,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub day: u32,
    pub kind: Kind,
    pub text: String,
    /// Кто участвовал (номера жителей) и где было (район) — для слухов (Жм.5).
    pub who: Vec<usize>,
    pub place: String,
    /// Как об этом рассказывают: «Фёдор Воронов подрался с Анной Ильиной».
    pub tell: String,
}

/// Итог прогона.
#[derive(Clone, Debug, PartialEq)]
pub struct Chronicle {
    pub days: u32,
    pub events: Vec<Event>,
    /// Работников профессии в начале и в конце.
    pub jobs_start: Vec<usize>,
    pub jobs_end: Vec<usize>,
    /// Семьи, голодные в последний день.
    pub hungry_end: usize,
    pub town: Town,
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

fn count_jobs(rules: &Rules, town: &Town) -> Vec<usize> {
    let mut c = vec![0; rules.jobs.len()];
    for p in &town.people {
        if let Some(j) = p.job {
            c[j] += 1;
        }
    }
    c
}

/// `town` живёт `days` дней; случайность встреч и поиска работы — из `seed`.
pub fn live(rules: &Rules, mut town: Town, days: u32, seed: u64) -> Chronicle {
    let mut rng = Rng(seed ^ 0x3c6e_f372_fe94_f82b);
    let start = count_jobs(rules, &town);
    let mut money: Vec<f64> = town
        .families
        .iter()
        .enumerate()
        .map(|(f, _)| 5.0 * town.people.iter().filter(|p| p.family == f).count() as f64)
        .collect();
    let mut hungry_days = vec![0u32; town.families.len()];
    let mut quarrels: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    let mut events = Vec::new();
    let mut now = start.clone();
    for day in 1..=days {
        // Деньги семьи: доход минус еда.
        let pay: Vec<f64> = (0..rules.jobs.len())
            .map(|j| {
                let base = start[j].max(1) as f64;
                rules.jobs[j].income * (base / now[j].max(1) as f64).min(1.0)
            })
            .collect();
        for (f, m) in money.iter_mut().enumerate() {
            let members = town.people.iter().filter(|p| p.family == f);
            let (mut income, mut eaters) = (0.0, 0.0);
            for p in members {
                income += p.job.map_or(0.0, |j| pay[j]);
                eaters += 1.0;
            }
            *m = (*m + income - eaters * FOOD).max(-20.0);
            if *m < 0.0 {
                hungry_days[f] += 1;
                if hungry_days[f] == 3 {
                    let (name, place, _) = &town.families[f];
                    let who = town
                        .people
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.family == f)
                        .map(|(i, _)| i)
                        .collect();
                    events.push(Event {
                        day,
                        kind: Kind::Hungry,
                        text: format!("{name} голодают третий день"),
                        who,
                        place: place.clone(),
                        tell: format!("{name} совсем обеднели, сидят без хлеба"),
                    });
                }
            } else {
                hungry_days[f] = 0;
            }
        }
        // Голодные взрослые ищут работу выгоднее.
        for i in 0..town.people.len() {
            let f = town.people[i].family;
            if hungry_days[f] == 0 || town.people[i].age < 16 || rng.unit() > 0.25 {
                continue;
            }
            let age = town.people[i].age;
            let mine = town.people[i].job.map_or(0.0, |j| pay[j]);
            let better = (0..rules.jobs.len())
                .filter(|&j| {
                    let r = &rules.jobs[j];
                    r.weight > 0.0 && (r.from..=r.to).contains(&age)
                })
                .map(|j| {
                    // Сколько дала бы работа, если прийти туда ещё одному.
                    let base = start[j].max(1) as f64;
                    (
                        j,
                        rules.jobs[j].income * (base / (now[j] + 1) as f64).min(1.0),
                    )
                })
                .filter(|&(_, p)| p > mine + 0.5)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((j, _)) = better else { continue };
            let old = town.people[i].job;
            if let Some(o) = old {
                now[o] -= 1;
                if now[o] == 0 {
                    events.push(Event {
                        day,
                        kind: Kind::Closed,
                        text: format!("{}: работников не осталось — закрылась", rules.jobs[o].name),
                        who: vec![i],
                        place: rules.jobs[o].district.clone(),
                        tell: format!(
                            "последний {} ушёл — некому больше работать",
                            rules.jobs[o].name.to_lowercase()
                        ),
                    });
                }
            }
            if now[j] == 0 {
                events.push(Event {
                    day,
                    kind: Kind::Opened,
                    text: format!("{}: снова есть работник — открылась", rules.jobs[j].name),
                    who: vec![i],
                    place: rules.jobs[j].district.clone(),
                    tell: format!(
                        "{} теперь {} — снова есть кому работать",
                        town.people[i].name,
                        rules.jobs[j].name.to_lowercase()
                    ),
                });
            }
            now[j] += 1;
            town.people[i].job = Some(j);
            let was = old.map_or_else(
                || "без работы".to_string(),
                |o| rules.jobs[o].name.to_lowercase(),
            );
            events.push(Event {
                day,
                kind: Kind::Job,
                text: format!(
                    "{} ({}): {was} → {}",
                    town.people[i].name,
                    town.people[i].age,
                    rules.jobs[j].name.to_lowercase()
                ),
                who: vec![i],
                place: town.people[i].district.clone(),
                tell: format!(
                    "{} {} своё дело, теперь {}",
                    town.people[i].name,
                    if town.people[i].male {
                        "бросил"
                    } else {
                        "бросила"
                    },
                    rules.jobs[j].name.to_lowercase()
                ),
            });
            // Глава семьи (первый в ней) сменил район работы — семья переезжает.
            let head = town.people.iter().position(|p| p.family == f) == Some(i);
            let to = rules.jobs[j].district.clone();
            if head && !to.is_empty() && to != town.families[f].1 {
                let from = std::mem::replace(&mut town.families[f].1, to.clone());
                let home = 1 + town.families.iter().filter(|x| x.1 == to).count() as u32;
                town.families[f].2 = home;
                for p in town.people.iter_mut().filter(|p| p.family == f) {
                    p.district = to.clone();
                    p.home = home;
                }
                events.push(Event {
                    day,
                    kind: Kind::Move,
                    text: format!("{} переехали: {from} → {to}", town.families[f].0),
                    who: vec![i],
                    place: from.clone(),
                    tell: format!("{} перебрались на новое место — {to}", town.families[f].0),
                });
            }
        }
        // Встречи соседей.
        let mut by_district: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, p) in town.people.iter().enumerate() {
            if p.age >= 16 {
                by_district.entry(p.district.as_str()).or_default().push(i);
            }
        }
        let mut met = Vec::new();
        for list in by_district.values() {
            if list.len() < 2 {
                continue;
            }
            for _ in 0..list.len() / 10 + 1 {
                let a = list[rng.below(list.len())];
                let b = list[rng.below(list.len())];
                if a != b && town.people[a].family != town.people[b].family {
                    met.push((a.min(b), a.max(b)));
                }
            }
        }
        for (a, b) in met {
            let hunger = [a, b]
                .iter()
                .filter(|&&x| hungry_days[town.people[x].family] > 0)
                .count() as f64;
            let n = quarrels.entry((a, b)).or_insert(0);
            if rng.unit() < 0.02 + 0.2 * hunger {
                *n += 1;
                let (pa, pb) = (&town.people[a].name, &town.people[b].name);
                if *n >= 3 || (hunger >= 2.0 && rng.unit() < 0.5) {
                    *n = 0;
                    events.push(Event {
                        day,
                        kind: Kind::Fight,
                        text: format!("драка: {pa} и {pb} ({})", town.people[a].district),
                        who: vec![a, b],
                        place: town.people[a].district.clone(),
                        tell: format!("{pa} и {pb} подрались прямо на улице"),
                    });
                } else {
                    events.push(Event {
                        day,
                        kind: Kind::Quarrel,
                        text: format!("ссора: {pa} и {pb}"),
                        who: vec![a, b],
                        place: town.people[a].district.clone(),
                        tell: format!("{pa} и {pb} разругались"),
                    });
                }
            } else if rng.unit() < 0.3 {
                *n = n.saturating_sub(1);
            }
        }
    }
    let hungry_end = hungry_days.iter().filter(|&&d| d > 0).count();
    Chronicle {
        days,
        events,
        jobs_start: start,
        jobs_end: now,
        hungry_end,
        town,
    }
}

/// «1 драка», «3 драки», «5 драк».
pub(crate) fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => many,
        (1, _) => one,
        (2..=4, _) => few,
        _ => many,
    };
    format!("{n} {word}")
}

impl Chronicle {
    pub fn count(&self, kind: Kind) -> usize {
        self.events.iter().filter(|e| e.kind == kind).count()
    }

    /// Одна строка итога: «за 30 дней: 3 переезда, 1 драка, пекарь: закрылась».
    pub fn summary(&self, rules: &Rules) -> String {
        let mut parts = vec![
            plural(
                self.count(Kind::Job),
                "смена работы",
                "смены работы",
                "смен работы",
            ),
            plural(self.count(Kind::Move), "переезд", "переезда", "переездов"),
            plural(self.count(Kind::Quarrel), "ссора", "ссоры", "ссор"),
            plural(self.count(Kind::Fight), "драка", "драки", "драк"),
        ];
        for (j, (&a, &b)) in self.jobs_start.iter().zip(&self.jobs_end).enumerate() {
            if a > 0 && b == 0 {
                parts.push(format!("{} — закрылась", rules.jobs[j].name.to_lowercase()));
            }
        }
        format!("За {} дней: {}", self.days, parts.join(", "))
    }

    /// Отчёт: итог, профессии было → стало, голодные семьи, журнал (первые `limit`).
    pub fn report(&self, rules: &Rules, limit: usize) -> String {
        let mut out = format!("{}\n\nПрофессии (было → стало):\n", self.summary(rules));
        for (j, (a, b)) in self.jobs_start.iter().zip(&self.jobs_end).enumerate() {
            out.push_str(&format!("  {:<14} {a:>4} → {b}\n", rules.jobs[j].name));
        }
        out.push_str(&format!(
            "Голодных семей в последний день: {} из {}\n\nЖурнал:\n",
            self.hungry_end,
            self.town.families.len()
        ));
        for e in self.events.iter().take(limit) {
            out.push_str(&format!("  день {:>3}: {}\n", e.day, e.text));
        }
        if self.events.len() > limit {
            out.push_str(&format!("  … ещё {} событий\n", self.events.len() - limit));
        }
        out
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
            (id: "pekar", values: {"name": "Пекарь", "ot": 18.0, "do": 65.0, "ves": 1.0, "rajon": "рынок", "dohod": 4.0}),
        ])"#;

    fn rules() -> Rules {
        crate::residents::rules(&Data::from_texts(&[("professii.rtable", JOBS)]).0)
            .unwrap()
            .0
    }

    #[test]
    fn a_month_of_town_life_is_the_same_for_the_same_seed() {
        let r = rules();
        let town = r.town(150, 3);
        let a = live(&r, town.clone(), 30, 1);
        assert_eq!(a, live(&r, town.clone(), 30, 1));
        // Фермерам платят мало: голодные уходят в работу выгоднее.
        assert!(a.count(Kind::Job) > 0, "{}", a.report(&r, 40));
        assert!(a.jobs_end[0] < a.jobs_start[0], "{}", a.report(&r, 40));
        // Работа не пропадает: работающих не меньше, чем было.
        assert!(a.jobs_end.iter().sum::<usize>() >= a.jobs_start.iter().sum::<usize>());
        assert_eq!(a.town.people.len(), 150);
        assert!(a.count(Kind::Quarrel) > 0, "соседи встречаются");
        let s = a.summary(&r);
        assert!(s.starts_with("За 30 дней:"), "{s}");
        // Кузнец сменил район — семья переехала и сменила район у всех своих.
        for e in a.events.iter().filter(|e| e.kind == Kind::Move) {
            assert!(e.text.contains("переехали"), "{e:?}");
        }
        for (f, fam) in a.town.families.iter().enumerate() {
            for p in a.town.people.iter().filter(|p| p.family == f) {
                assert_eq!(p.district, fam.1);
            }
        }
    }

    #[test]
    fn plural_words() {
        assert_eq!(plural(1, "драка", "драки", "драк"), "1 драка");
        assert_eq!(plural(3, "драка", "драки", "драк"), "3 драки");
        assert_eq!(plural(12, "драка", "драки", "драк"), "12 драк");
        assert_eq!(plural(21, "драка", "драки", "драк"), "21 драка");
    }

    #[test]
    fn nobody_works_where_saturation_kills_the_pay() {
        // Доход падает, когда в профессию пришло больше, чем было: никто не уходит
        // в кузнецы бесконечно.
        let r = rules();
        let a = live(&r, r.town(150, 3), 120, 2);
        assert!(
            a.jobs_end[1] <= a.jobs_start[1] * 3 + 3,
            "{}",
            a.report(&r, 10)
        );
    }
}
