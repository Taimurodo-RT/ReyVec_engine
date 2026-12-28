//! Распорядок дня жителей (Жм.2, `docs/roadmap/posle-fabriki.md`): где каждый житель
//! фабрики ([`crate::residents`]) в каждый час суток и чем занят. Без графики: ответ
//! на вопрос «в 8 утра улица полна, ночью пусто, кузнец у горна».
//!
//! Правило дня: ночью (22–6) все дома, кроме тех, у кого работа ночью; работающие — на работе в районе профессии
//! с часа `nachalo` до `konec` (столбцы таблицы «Профессии», по умолчанию 8 и 17);
//! дети 7–15 лет с 9 до 14 в школе (район «центр»); после работы взрослый час на
//! рынке (район «рынок») и вечер у кого-то — в трактире («центр»); остальное время
//! — дома. Кто идёт на рынок и в трактир, решает число случайности: одно число —
//! тот же день.

use std::collections::BTreeMap;

use crate::residents::{Resident, Rules, Town};

/// Чем житель занят в этот час.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Doing {
    Sleep,
    Home,
    Work,
    School,
    Market,
    Tavern,
}

impl Doing {
    pub fn name(self) -> &'static str {
        match self {
            Doing::Sleep => "спит",
            Doing::Home => "дома",
            Doing::Work => "на работе",
            Doing::School => "в школе",
            Doing::Market => "на рынке",
            Doing::Tavern => "в трактире",
        }
    }
}

/// Где и чем занят житель в час `hour` (0–23).
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub district: String,
    pub doing: Doing,
}

/// Часы работы профессии `job` из правил: (начало, конец).
pub fn hours(rules: &Rules, job: usize) -> (u32, u32) {
    rules.jobs.get(job).map_or((8, 17), |j| (j.start, j.end))
}

fn mix(seed: u64, a: u64, b: u64) -> f64 {
    let mut z =
        seed ^ a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Распорядок одного жителя `who` (номер в городе) на 24 часа.
pub fn routine(rules: &Rules, p: &Resident, who: usize, seed: u64) -> Vec<Spot> {
    let home = |doing| Spot {
        district: p.district.clone(),
        doing,
    };
    let at = |d: &str, doing| Spot {
        district: d.to_string(),
        doing,
    };
    let market = mix(seed, who as u64, 1) < 0.35;
    let tavern = p.age >= 18 && mix(seed, who as u64, 2) < 0.2;
    (0..24)
        .map(|h| {
            // Работа раньше сна: пекарь встаёт в 4, трактирщик закрывает в 23.
            if let Some(j) = p.job
                && (hours(rules, j).0..hours(rules, j).1).contains(&h)
            {
                let d = &rules.jobs[j].district;
                return if d.is_empty() {
                    home(Doing::Work)
                } else {
                    at(d, Doing::Work)
                };
            }
            if !(6..22).contains(&h) {
                return home(Doing::Sleep);
            }
            if (7..=15).contains(&p.age) && p.job.is_none() && (9..14).contains(&h) {
                return at("центр", Doing::School);
            }
            if let Some(j) = p.job {
                let end = hours(rules, j).1;
                if market && h == end {
                    return at("рынок", Doing::Market);
                }
                if tavern && (19..21).contains(&h) {
                    return at("центр", Doing::Tavern);
                }
                return home(Doing::Home);
            }
            if p.age >= 18 && market && h == 11 {
                return at("рынок", Doing::Market);
            }
            if tavern && (19..21).contains(&h) {
                return at("центр", Doing::Tavern);
            }
            home(Doing::Home)
        })
        .collect()
}

/// Сутки города: для каждого часа — сколько людей в каждом районе вне дома (не спят и
/// не сидят дома) и кто из профессий на работе.
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// Час → район → сколько людей на улице, в работе, на рынке, в школе, в трактире.
    pub out: Vec<BTreeMap<String, usize>>,
    /// Час → сколько спят.
    pub asleep: Vec<usize>,
    /// Час → профессия → сколько на работе.
    pub working: Vec<Vec<usize>>,
    pub districts: Vec<String>,
}

pub fn day(rules: &Rules, town: &Town, seed: u64) -> Day {
    let mut out = vec![BTreeMap::new(); 24];
    let mut asleep = vec![0; 24];
    let mut working = vec![vec![0; rules.jobs.len()]; 24];
    let mut districts: Vec<String> = town.people.iter().map(|p| p.district.clone()).collect();
    districts.extend(["рынок".to_string(), "центр".to_string()]);
    for (who, p) in town.people.iter().enumerate() {
        for (h, s) in routine(rules, p, who, seed).into_iter().enumerate() {
            match s.doing {
                Doing::Sleep => asleep[h] += 1,
                Doing::Home => {}
                doing => {
                    *out[h].entry(s.district.clone()).or_insert(0) += 1;
                    if doing == Doing::Work
                        && let Some(j) = p.job
                    {
                        working[h][j] += 1;
                    }
                    districts.push(s.district);
                }
            }
        }
    }
    districts.sort();
    districts.dedup();
    Day {
        out,
        asleep,
        working,
        districts,
    }
}

impl Day {
    /// Таблица по часам: сколько спят и сколько вне дома в каждом районе.
    pub fn report(&self, rules: &Rules) -> String {
        let mut s = format!("{:>5} {:>5}", "час", "спят");
        for d in &self.districts {
            s.push_str(&format!(" {:>9}", short(d)));
        }
        s.push('\n');
        for h in 0..24 {
            s.push_str(&format!("{h:>2}:00 {:>5}", self.asleep[h]));
            for d in &self.districts {
                let n = self.out[h].get(d).copied().unwrap_or(0);
                s.push_str(&format!(" {n:>9}"));
            }
            s.push('\n');
        }
        let busiest = (0..24)
            .max_by_key(|&h| self.out[h].values().sum::<usize>())
            .unwrap_or(0);
        let total: usize = self.out[busiest].values().sum();
        s.push_str(&format!(
            "\nБольше всего людей на улицах в {busiest}:00 — {total}.\n"
        ));
        s.push_str("\nКто на работе в 10:00:\n");
        for (j, n) in self.working[10].iter().enumerate() {
            if *n > 0 {
                let (a, b) = hours(rules, j);
                s.push_str(&format!(
                    "  {:<14} {n:>3}  ({}, {a}–{b})\n",
                    rules.jobs[j].name, rules.jobs[j].district
                ));
            }
        }
        s
    }
}

fn short(d: &str) -> String {
    d.chars().take(9).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Data;

    const JOBS: &str = r#"(format: "reyvec-table", version: 1, title: "Профессии",
        columns: [(id: "name", kind: Text), (id: "ot", kind: Int()), (id: "do", kind: Int()),
            (id: "ves", kind: Float()), (id: "rajon", kind: Text), (id: "dohod", kind: Float()),
            (id: "nachalo", kind: Int()), (id: "konec", kind: Int())],
        rows: [
            (id: "kuznec", values: {"name": "Кузнец", "ot": 20.0, "do": 60.0, "ves": 1.0, "rajon": "слобода", "nachalo": 6.0, "konec": 15.0}),
            (id: "pekar", values: {"name": "Пекарь", "ot": 18.0, "do": 65.0, "ves": 1.0, "rajon": "рынок", "nachalo": 6.0, "konec": 14.0}),
            (id: "strazh", values: {"name": "Стражник", "ot": 18.0, "do": 50.0, "ves": 1.0, "rajon": "центр"}),
        ])"#;

    #[test]
    fn busy_morning_empty_night_smith_at_the_forge() {
        let (r, problems) =
            crate::residents::rules(&Data::from_texts(&[("professii.rtable", JOBS)]).0).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(hours(&r, 0), (6, 15));
        assert_eq!(hours(&r, 2), (8, 17), "без часов — 8–17");
        let town = r.town(120, 4);
        let d = day(&r, &town, 1);
        let outside = |h: usize| d.out[h].values().sum::<usize>();
        assert_eq!(outside(3), 0, "ночью пусто");
        assert_eq!(d.asleep[3], 120);
        // Кузнецы начинают в 6 — до общего подъёма.
        assert!(d.working[6][0] > 0);
        assert!(
            outside(10) > outside(20) && outside(10) > 30,
            "{}",
            d.report(&r)
        );
        // Кузнецы в 10 — в слободе, все до одного; в 16 — уже нет.
        let smiths = town.people.iter().filter(|p| p.job == Some(0)).count();
        assert!(smiths > 0);
        assert_eq!(d.working[10][0], smiths);
        assert_eq!(d.working[16][0], 0);
        assert_eq!(d, day(&r, &town, 1), "одно число — тот же день");
        assert!(d.report(&r).contains("Кузнец"));
    }
}
