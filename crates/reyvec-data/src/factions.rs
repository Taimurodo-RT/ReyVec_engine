//! Фракции (Жм.4, `docs/roadmap/posle-fabriki.md`): кто держит какие районы, кто с кем
//! враждует, и как карта меняется день за днём без игрока.
//!
//! Таблица [`FACTIONS`] (`frakcii`): фракция, её районы в начале (`rajony`, через
//! запятую), сила (`sila`), враги и союзники (`vragi`, `soyuzniki` — имена строк этой
//! же таблицы через запятую).
//!
//! Ход раз в игровой день: каждый район приносит фракции силу ([`DISTRICT_POWER`]);
//! отношения врагов понемногу остывают к нулю, а пока они ниже [`WAR`], враги
//! нападают: нападающий выбирает район защитника, шанс победы — сила нападающего (с
//! половиной силы его союзников) к сумме сил. Победа отбирает район, обе стороны теряют
//! силу, вражда снова растёт. Защитнику помогает половина силы его союзников, а
//! последний свой район он держит вдвое упорнее. Фракция без районов распалась. Это правило, не модель
//! войны: оно отвечает на вопрос «не съест ли одна банда весь город за месяц».

use std::collections::BTreeMap;

use crate::{Data, Value};

/// Имя таблицы фракций.
pub const FACTIONS: &str = "frakcii";
/// Сила в день за каждый район.
pub const DISTRICT_POWER: f64 = 1.0;
/// Ниже этого отношения враги воюют.
pub const WAR: f64 = -30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Faction {
    pub id: String,
    pub name: String,
    pub power: f64,
    pub enemies: Vec<usize>,
    pub allies: Vec<usize>,
}

/// Карта фракций: фракции, кто держит район, отношения.
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    pub factions: Vec<Faction>,
    /// Район → номер фракции (или никто).
    pub owner: BTreeMap<String, Option<usize>>,
    /// Отношения пар (меньший номер, больший) от −100 до 100.
    pub relation: BTreeMap<(usize, usize), f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub day: u32,
    pub text: String,
}

/// Итог прогона.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub days: u32,
    pub start: World,
    pub end: World,
    pub events: Vec<Event>,
    /// Сколько стычек было и сколько районов сменило хозяина.
    pub battles: usize,
    pub taken: usize,
}

fn key(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Мир из таблицы `frakcii`; нет таблицы — `None`. Ошибки (враг, которого нет; район у
/// двух фракций) — словами.
pub fn world(data: &Data) -> Option<(World, Vec<String>)> {
    let t = data.tables.get(FACTIONS)?;
    let mut problems = Vec::new();
    let text = |v: &BTreeMap<String, Value>, k: &str| {
        v.get(k)
            .and_then(Value::as_text)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let ids: Vec<&str> = t.rows.iter().map(|r| r.id.as_str()).collect();
    let mut factions = Vec::new();
    let mut owner = BTreeMap::new();
    for (i, row) in t.rows.iter().enumerate() {
        let v = t.resolved(row);
        let name = text(&v, "name");
        let refs = |col: &str, problems: &mut Vec<String>| -> Vec<usize> {
            let list = text(&v, col);
            crate::split_refs(&list)
                .into_iter()
                .filter_map(|r| {
                    let found = ids.iter().position(|x| *x == r);
                    if found.is_none() {
                        problems.push(format!("{}: {col} «{r}» — такой фракции нет", row.id));
                    }
                    found.filter(|&j| j != i)
                })
                .collect()
        };
        let enemies = refs("vragi", &mut problems);
        let allies = refs("soyuzniki", &mut problems);
        let districts = text(&v, "rajony");
        for d in crate::split_refs(&districts) {
            if let Some(Some(other)) = owner.insert(d.to_string(), Some(i)) {
                problems.push(format!(
                    "район «{d}» и у {}, и у {}",
                    t.rows[other].id, row.id
                ));
            }
        }
        factions.push(Faction {
            id: row.id.clone(),
            name: if name.is_empty() {
                row.id.clone()
            } else {
                name
            },
            power: v
                .get("sila")
                .and_then(Value::as_number)
                .filter(|n| n.is_finite() && *n > 0.0)
                .unwrap_or(10.0),
            enemies,
            allies,
        });
    }
    let mut relation = BTreeMap::new();
    for (i, f) in factions.iter().enumerate() {
        for &e in &f.enemies {
            relation.insert(key(i, e), -60.0);
        }
        for &a in &f.allies {
            relation.insert(key(i, a), 60.0);
        }
    }
    Some((
        World {
            factions,
            owner,
            relation,
        },
        problems,
    ))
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
}

impl World {
    pub fn districts_of(&self, f: usize) -> Vec<&str> {
        self.owner
            .iter()
            .filter(|(_, o)| **o == Some(f))
            .map(|(d, _)| d.as_str())
            .collect()
    }

    pub fn relation(&self, a: usize, b: usize) -> f64 {
        self.relation.get(&key(a, b)).copied().unwrap_or(0.0)
    }

    /// Прогон на `days` дней.
    pub fn run(&self, days: u32, seed: u64) -> Run {
        let mut w = self.clone();
        let mut rng = Rng(seed ^ 0xa54f_f53a_5f1d_36f1);
        let mut events = Vec::new();
        let (mut battles, mut taken) = (0, 0);
        let n = w.factions.len();
        let mut alive: Vec<bool> = (0..n).map(|f| !w.districts_of(f).is_empty()).collect();
        for day in 1..=days {
            for f in 0..n {
                let held = w.districts_of(f).len() as f64;
                w.factions[f].power = (w.factions[f].power + held * DISTRICT_POWER).min(500.0);
            }
            // Вражда остывает на 1 в день, союз — тоже понемногу.
            for r in w.relation.values_mut() {
                *r -= r.signum() * 1.0_f64.min(r.abs());
            }
            for a in 0..n {
                for b in 0..n {
                    if a == b || !alive[a] || !alive[b] || w.relation(a, b) >= WAR {
                        continue;
                    }
                    if rng.unit() > 0.15 {
                        continue;
                    }
                    let targets = w.districts_of(b);
                    if targets.is_empty() {
                        continue;
                    }
                    let target = targets
                        [(rng.unit() * targets.len() as f64) as usize % targets.len()]
                    .to_string();
                    let help: f64 = w.factions[a]
                        .allies
                        .iter()
                        .filter(|&&x| alive[x])
                        .map(|&x| w.factions[x].power * 0.5)
                        .sum();
                    // Защитнику помогают его союзники; последний район держат вдвое
                    // упорнее.
                    let guard: f64 = w.factions[b]
                        .allies
                        .iter()
                        .filter(|&&x| alive[x] && x != a)
                        .map(|&x| w.factions[x].power * 0.5)
                        .sum();
                    let last = if targets.len() == 1 { 2.0 } else { 1.0 };
                    let (pa, pb) = (
                        w.factions[a].power + help,
                        (w.factions[b].power + guard) * last,
                    );
                    battles += 1;
                    let win = rng.unit() < pa / (pa + pb).max(1e-6);
                    let (an, bn) = (w.factions[a].name.clone(), w.factions[b].name.clone());
                    if win {
                        w.owner.insert(target.clone(), Some(a));
                        taken += 1;
                        w.factions[a].power *= 0.9;
                        w.factions[b].power *= 0.75;
                        events.push(Event {
                            day,
                            text: format!("район «{target}»: «{bn}» → «{an}»"),
                        });
                    } else {
                        w.factions[a].power *= 0.75;
                        w.factions[b].power *= 0.9;
                        events.push(Event {
                            day,
                            text: format!("нападение «{an}» на «{target}» отбито, район у «{bn}»"),
                        });
                    }
                    let r = w.relation.entry(key(a, b)).or_insert(0.0);
                    *r = (*r - 15.0).max(-100.0);
                }
            }
            for (f, live) in alive.iter_mut().enumerate() {
                if *live && w.districts_of(f).is_empty() {
                    *live = false;
                    events.push(Event {
                        day,
                        text: format!("фракция «{}» без районов — распалась", w.factions[f].name),
                    });
                }
            }
        }
        Run {
            days,
            start: self.clone(),
            end: w,
            events,
            battles,
            taken,
        }
    }

    /// Карта словами: район — хозяин.
    pub fn map(&self) -> String {
        self.owner
            .iter()
            .map(|(d, o)| {
                let who = o.map_or("никто", |f| self.factions[f].name.as_str());
                format!("  {d:<14} {who}\n")
            })
            .collect()
    }
}

impl Run {
    pub fn report(&self, limit: usize) -> String {
        let mut s = format!(
            "За {} дней: {}, районов сменило хозяина: {}\n\nКарта в начале:\n{}\nКарта в конце:\n{}\nСилы в конце:\n",
            self.days,
            crate::town_life::plural(self.battles, "стычка", "стычки", "стычек"),
            self.taken,
            self.start.map(),
            self.end.map()
        );
        for (i, f) in self.end.factions.iter().enumerate() {
            s.push_str(&format!(
                "  {:<14} сила {:>5.0}, районов {}\n",
                f.name,
                f.power,
                self.end.districts_of(i).len()
            ));
        }
        s.push_str("\nЖурнал:\n");
        for e in self.events.iter().take(limit) {
            s.push_str(&format!("  день {:>3}: {}\n", e.day, e.text));
        }
        if self.events.len() > limit {
            s.push_str(&format!("  … ещё {} событий\n", self.events.len() - limit));
        }
        s
    }
}

/// Мир из папки `data` проекта.
pub fn load(dir: &std::path::Path) -> Option<(World, Vec<String>)> {
    world(&Data::load_dir(dir).0)
}

/// Проверка таблицы (в «Проверить проект»).
pub fn check(data: &Data) -> Vec<crate::Problem> {
    let Some((_, problems)) = world(data) else {
        return Vec::new();
    };
    let file = data.file(FACTIONS);
    problems
        .into_iter()
        .map(|p| crate::Problem::error(&file, "", p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = r#"(format: "reyvec-table", version: 1, title: "Фракции",
        columns: [(id: "name", kind: Text), (id: "rajony", kind: Text), (id: "sila", kind: Float()),
            (id: "vragi", kind: Text), (id: "soyuzniki", kind: Text)],
        rows: [
            (id: "krasnye", values: {"name": "Красные", "rajony": "слобода, доки", "sila": 30.0, "vragi": "rzhavye"}),
            (id: "rzhavye", values: {"name": "Ржавые", "rajony": "поля", "sila": 20.0, "vragi": "krasnye"}),
            (id: "strazha", values: {"name": "Стража", "rajony": "центр, рынок", "sila": 40.0}),
        ])"#;

    fn world_of(text: &str) -> (World, Vec<String>) {
        world(&Data::from_texts(&[("frakcii.rtable", text)]).0).unwrap()
    }

    #[test]
    fn two_gangs_fight_the_guard_stays_out() {
        let (w, problems) = world_of(TABLE);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(w.districts_of(0), vec!["доки", "слобода"]);
        assert!(w.relation(0, 1) < WAR);
        let run = w.run(30, 1);
        assert_eq!(run, w.run(30, 1), "одно число — тот же месяц");
        assert!(run.battles > 0, "{}", run.report(50));
        // Стража ни с кем не враждует: её районы на месте.
        assert_eq!(run.end.districts_of(2), vec!["рынок", "центр"]);
        // Районов столько же, все у кого-то.
        assert_eq!(run.end.owner.len(), 5);
        assert!(run.report(10).contains("Карта в конце"));
        // Вражда остывает: через год без стычек отношения выше порога войны или
        // кто-то распался.
        let long = w.run(365, 2);
        let calm = long.end.relation(0, 1) >= WAR;
        let gone = long.end.districts_of(0).is_empty() || long.end.districts_of(1).is_empty();
        assert!(calm || gone || long.battles > 0);
    }

    #[test]
    fn table_mistakes_are_named() {
        let bad = TABLE
            .replace(r#""vragi": "rzhavye""#, r#""vragi": "sinie""#)
            .replace(r#""rajony": "поля""#, r#""rajony": "поля, доки""#);
        let (_, problems) = world_of(&bad);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("«sinie» — такой фракции нет")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("район «доки»")),
            "{problems:?}"
        );
    }
}

#[cfg(test)]
mod demo {
    /// Таблицы живого мира демо (Жм.1–Жм.4) читаются без ошибок: жители ссылаются на
    /// профессии и друг на друга, фракции — на фракции.
    #[test]
    fn demo_world_tables_have_no_errors() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo/data");
        let (data, problems) = crate::Data::load_dir(std::path::Path::new(dir));
        let errors: Vec<_> = problems
            .iter()
            .filter(|p| !p.warning)
            .filter(|p| {
                ["zhiteli", "professii", "imena", "frakcii"]
                    .iter()
                    .any(|t| p.file.contains(t))
            })
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(super::world(&data).is_some());
        assert!(crate::residents::rules(&data).is_some());
    }
}
