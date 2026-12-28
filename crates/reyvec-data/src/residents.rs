//! Фабрика жителей (Жм.1, `docs/roadmap/posle-fabriki.md`): N жителей города по
//! таблицам правил и числу случайности. Одно и то же число — те же люди на любом
//! компьютере.
//!
//! Таблица [`JOBS`] (`professii`): профессия, с какого и до какого возраста (`ot`,
//! `do`), как часто встречается (`ves`), в каком районе работа (`rajon`), доход в день
//! (`dohod`), часы работы (`nachalo`, `konec`, Жм.2). Таблица [`NAMES`] (`imena`): строка — имя (`vid` «муж» или «жен») или
//! фамилия (`vid` «фамилия», мужская форма: «Кузнецов» → «Кузнецова»).
//!
//! Жители появляются семьями: глава (20–65 лет), у большинства супруг(а) близкого
//! возраста, у части дети. Каждому взрослому достаётся профессия по весам среди тех,
//! что подходят по возрасту; дом семьи — в районе работы главы. Итог — таблица
//! [`RESIDENTS`] (`zhiteli`), которую видно в «Данных»: имя, возраст, профессия, район,
//! дом, родня.

use std::collections::BTreeMap;

use crate::{Column, Data, Kind, Row, Table, Value};

/// Имя таблицы профессий.
pub const JOBS: &str = "professii";
/// Имя таблицы имён и фамилий.
pub const NAMES: &str = "imena";
/// Имя таблицы, куда ложатся жители.
pub const RESIDENTS: &str = "zhiteli";

/// Больше жителей за раз не делаем: таблица в «Данных» должна открываться быстро.
pub const MAX_RESIDENTS: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub from: u32,
    pub to: u32,
    pub weight: f64,
    pub district: String,
    pub income: f64,
    /// Часы работы (Жм.2): с `start` до `end`, по умолчанию 8–17.
    pub start: u32,
    pub end: u32,
}

/// Правила фабрики из таблиц.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rules {
    pub jobs: Vec<Job>,
    pub male: Vec<String>,
    pub female: Vec<String>,
    pub surnames: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resident {
    pub id: String,
    pub name: String,
    pub age: u32,
    pub male: bool,
    /// Номер профессии в [`Rules::jobs`]; `None` — ребёнок или нет подходящей работы.
    pub job: Option<usize>,
    pub district: String,
    pub home: u32,
    pub family: usize,
    /// Родня: номера в списке жителей.
    pub kin: Vec<usize>,
}

/// Правила из таблиц `professii` и `imena`; нет таблицы профессий — `None`.
pub fn rules(data: &Data) -> Option<(Rules, Vec<String>)> {
    let t = data.tables.get(JOBS)?;
    let mut problems = Vec::new();
    let text = |v: &BTreeMap<String, Value>, k: &str| {
        v.get(k)
            .and_then(Value::as_text)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let num = |v: &BTreeMap<String, Value>, k: &str, d: f64| {
        v.get(k)
            .and_then(Value::as_number)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(d)
    };
    let mut jobs = Vec::new();
    for row in &t.rows {
        let v = t.resolved(row);
        let name = text(&v, "name");
        let (from, to) = (num(&v, "ot", 18.0) as u32, num(&v, "do", 65.0) as u32);
        if num(&v, "nachalo", 8.0) >= num(&v, "konec", 17.0) {
            problems.push(format!(
                "{}: работа начинается не раньше, чем кончается",
                row.id
            ));
        }
        if from > to {
            problems.push(format!(
                "{}: возраст «с {from}» больше, чем «до {to}»",
                row.id
            ));
        }
        jobs.push(Job {
            id: row.id.clone(),
            name: if name.is_empty() {
                row.id.clone()
            } else {
                name
            },
            from,
            to,
            weight: num(&v, "ves", 1.0),
            district: text(&v, "rajon"),
            income: num(&v, "dohod", 0.0),
            start: (num(&v, "nachalo", 8.0) as u32).min(23),
            end: (num(&v, "konec", 17.0) as u32).min(24),
        });
    }
    let mut r = Rules {
        jobs,
        ..Rules::default()
    };
    if let Some(t) = data.tables.get(NAMES) {
        for row in &t.rows {
            let v = t.resolved(row);
            let name = text(&v, "imya");
            if name.is_empty() {
                continue;
            }
            match text(&v, "vid").as_str() {
                "муж" => r.male.push(name),
                "жен" => r.female.push(name),
                "фамилия" => r.surnames.push(name),
                other => problems.push(format!(
                    "{NAMES}.{}: вид «{other}» — нужно «муж», «жен» или «фамилия»",
                    row.id
                )),
            }
        }
    }
    if r.male.is_empty() {
        r.male = ["Иван", "Пётр", "Фёдор", "Григорий", "Степан"]
            .map(String::from)
            .into();
    }
    if r.female.is_empty() {
        r.female = ["Анна", "Мария", "Дарья", "Ольга", "Вера"]
            .map(String::from)
            .into();
    }
    if r.surnames.is_empty() {
        r.surnames = ["Кузнецов", "Мельников", "Иванов"].map(String::from).into();
    }
    Some((r, problems))
}

/// Правила из папки `data` проекта (как [`rules`]); ошибки чтения таблиц — тоже словами.
pub fn load(dir: &std::path::Path) -> Option<(Rules, Vec<String>)> {
    let (data, _) = Data::load_dir(dir);
    rules(&data)
}

/// Женская форма фамилии: «Кузнецов» → «Кузнецова», «Ильин» → «Ильина»,
/// «Толстой» → «Толстая»; остальные не меняются.
pub fn surname_for(surname: &str, male: bool) -> String {
    if male {
        return surname.to_string();
    }
    for end in ["ов", "ев", "ёв", "ин", "ын"] {
        if surname.ends_with(end) {
            return format!("{surname}а");
        }
    }
    for end in ["ский", "цкий", "ой", "ый"] {
        if let Some(stem) = surname.strip_suffix(end) {
            let tail = match end {
                "ский" => "ская",
                "цкий" => "цкая",
                _ => "ая",
            };
            return format!("{stem}{tail}");
        }
    }
    surname.to_string()
}

/// Фамилия семьи во множественном числе для подписи: «Кузнецовы».
fn surname_plural(surname: &str) -> String {
    for end in ["ов", "ев", "ёв", "ин", "ын"] {
        if surname.ends_with(end) {
            return format!("{surname}ы");
        }
    }
    for end in ["ский", "цкий"] {
        if let Some(stem) = surname.strip_suffix(end) {
            return format!(
                "{stem}{}",
                if end == "ский" {
                    "ские"
                } else {
                    "цкие"
                }
            );
        }
    }
    surname.to_string()
}

/// Свои маленькие случайные числа (SplitMix64), как у генераторов моделей: вывод не
/// поменяется с обновлением библиотек.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }
    fn between(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below((hi.max(lo) - lo + 1) as usize) as u32
    }
}

/// Город: жители и семьи (фамилия, район, номер дома).
#[derive(Clone, Debug, PartialEq)]
pub struct Town {
    pub people: Vec<Resident>,
    pub families: Vec<(String, String, u32)>,
}

impl Rules {
    /// Профессия по весам среди подходящих по возрасту.
    fn pick_job(&self, age: u32, rng: &mut Rng) -> Option<usize> {
        let fit: Vec<usize> = (0..self.jobs.len())
            .filter(|&i| {
                let j = &self.jobs[i];
                j.weight > 0.0 && (j.from..=j.to).contains(&age)
            })
            .collect();
        let total: f64 = fit.iter().map(|&i| self.jobs[i].weight).sum();
        if total <= 0.0 {
            return None;
        }
        let mut x = rng.unit() * total;
        for &i in &fit {
            x -= self.jobs[i].weight;
            if x < 0.0 {
                return Some(i);
            }
        }
        fit.last().copied()
    }

    /// `count` жителей из числа случайности `seed`.
    pub fn town(&self, count: usize, seed: u64) -> Town {
        let count = count.min(MAX_RESIDENTS);
        let mut rng = Rng(seed ^ 0x6a09_e667_f3bc_c908);
        let mut people: Vec<Resident> = Vec::with_capacity(count);
        let mut families = Vec::new();
        let mut homes: BTreeMap<String, u32> = BTreeMap::new();
        let first_district = self
            .jobs
            .iter()
            .map(|j| j.district.clone())
            .find(|d| !d.is_empty())
            .unwrap_or_else(|| "центр".into());
        while people.len() < count {
            let family = families.len();
            let surname = self.surnames[rng.below(self.surnames.len())].clone();
            let mut members = Vec::new();
            let start = people.len();
            let add = |people: &mut Vec<Resident>, rng: &mut Rng, age: u32, male: bool| {
                let names = if male { &self.male } else { &self.female };
                // В одной семье имена не повторяются (пока хватает имён).
                let mut first = &names[rng.below(names.len())];
                for _ in 0..8 {
                    let taken = people[start..]
                        .iter()
                        .any(|p: &Resident| p.name.split(' ').next() == Some(first.as_str()));
                    if !taken {
                        break;
                    }
                    first = &names[rng.below(names.len())];
                }
                let job = self.pick_job(age, rng);
                let i = people.len();
                people.push(Resident {
                    id: format!("zh{:04}", i + 1),
                    name: format!("{first} {}", surname_for(&surname, male)),
                    age,
                    male,
                    job,
                    district: String::new(),
                    home: 0,
                    family,
                    kin: Vec::new(),
                });
                i
            };
            let head_age = rng.between(20, 65);
            let head_male = rng.unit() < 0.5;
            members.push(add(&mut people, &mut rng, head_age, head_male));
            if people.len() < count && rng.unit() < 0.7 {
                let age = (head_age as i64 + rng.between(0, 10) as i64 - 5).clamp(18, 80) as u32;
                members.push(add(&mut people, &mut rng, age, !head_male));
            }
            if head_age >= 22 {
                let kids = [0, 0, 1, 1, 2, 2, 3][rng.below(7)];
                for _ in 0..kids {
                    if people.len() >= count {
                        break;
                    }
                    let oldest = (head_age - 20).min(17);
                    let age = rng.between(0, oldest);
                    let male = rng.unit() < 0.5;
                    members.push(add(&mut people, &mut rng, age, male));
                }
            }
            // Дом — в районе работы первого работающего; никто не работает — в первом.
            let district = members
                .iter()
                .find_map(|&m| people[m].job)
                .map(|j| self.jobs[j].district.clone())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| first_district.clone());
            let home = homes.entry(district.clone()).or_insert(0);
            *home += 1;
            for &m in &members {
                people[m].district = district.clone();
                people[m].home = *home;
                people[m].kin = members.iter().copied().filter(|&o| o != m).collect();
            }
            families.push((surname_plural(&surname), district, *home));
        }
        Town { people, families }
    }
}

impl Town {
    /// Таблица `zhiteli` для «Данных».
    pub fn table(&self, rules: &Rules) -> Table {
        let col = |id: &str, title: &str, kind: Kind| Column {
            id: id.into(),
            title: title.into(),
            kind,
            required: false,
            note: String::new(),
        };
        let mut t = Table::new("Жители");
        t.note = "Сделано фабрикой жителей (Жм.1) из таблиц «Профессии» и «Имена»: \
                  `run.bat --residents <проект> [сколько] [число]`. Правка руками \
                  пропадёт при следующем запуске."
            .into();
        t.columns.extend([
            col(
                "vozrast",
                "Возраст",
                Kind::Int {
                    min: Some(0.0),
                    max: None,
                },
            ),
            col("pol", "Пол", Kind::Choice(vec!["муж".into(), "жен".into()])),
            col("professiya", "Профессия", Kind::Ref(JOBS.into())),
            col("rajon", "Район", Kind::Text),
            col("dom", "Дом", Kind::Text),
            col("rodnya", "Родня", Kind::Refs(RESIDENTS.into())),
        ]);
        for p in &self.people {
            let mut v = BTreeMap::new();
            v.insert("name".into(), Value::Text(p.name.clone()));
            v.insert("vozrast".into(), Value::Number(f64::from(p.age)));
            let pol = if p.male { "муж" } else { "жен" };
            v.insert("pol".into(), Value::Text(pol.into()));
            if let Some(j) = p.job {
                v.insert("professiya".into(), Value::Text(rules.jobs[j].id.clone()));
            }
            v.insert("rajon".into(), Value::Text(p.district.clone()));
            let (fam, _, _) = &self.families[p.family];
            v.insert("dom".into(), Value::Text(format!("{fam}, дом {}", p.home)));
            let kin: Vec<&str> = p.kin.iter().map(|&k| self.people[k].id.as_str()).collect();
            v.insert("rodnya".into(), Value::Text(crate::join_refs(&kin)));
            t.rows.push(Row {
                id: p.id.clone(),
                base: None,
                values: v,
            });
        }
        t
    }

    /// Текст файла таблицы `zhiteli`.
    pub fn table_text(&self, rules: &Rules) -> String {
        crate::write_table(&self.table(rules))
    }

    /// Сводка словами: сколько семей, кто кем работает, по районам, кому не нашлось
    /// работы.
    pub fn report(&self, rules: &Rules) -> String {
        let mut out = String::new();
        let n = self.people.len();
        let fam = self.families.len().max(1);
        out.push_str(&format!(
            "Жителей: {n}, семей: {}, в семье в среднем {:.1}\n",
            self.families.len(),
            n as f64 / fam as f64
        ));
        let kids = self.people.iter().filter(|p| p.age < 18).count();
        let idle: Vec<&Resident> = self
            .people
            .iter()
            .filter(|p| p.age >= 18 && p.job.is_none())
            .collect();
        out.push_str(&format!("Детей до 18: {kids}\n\nКем работают:\n"));
        let mut by_job = vec![0usize; rules.jobs.len()];
        for p in &self.people {
            if let Some(j) = p.job {
                by_job[j] += 1;
            }
        }
        for (j, c) in rules.jobs.iter().zip(&by_job) {
            out.push_str(&format!("  {:<14} {c:>4}\n", j.name));
        }
        if !idle.is_empty() {
            out.push_str(&format!(
                "  без работы (взрослые, ни одна профессия не подходит по возрасту): {}\n",
                idle.len()
            ));
        }
        out.push_str("\nРайоны (жители, дома, доход в день):\n");
        let mut districts: BTreeMap<&str, (usize, u32, f64)> = BTreeMap::new();
        for p in &self.people {
            let d = districts.entry(p.district.as_str()).or_default();
            d.0 += 1;
            d.1 = d.1.max(p.home);
            d.2 += p.job.map_or(0.0, |j| rules.jobs[j].income);
        }
        for (name, (people, homes, income)) in &districts {
            out.push_str(&format!(
                "  {name:<14} {people:>4} {homes:>4} {income:>8.0}\n"
            ));
        }
        out.push_str("\nПервые семьи:\n");
        for (i, (surname, district, home)) in self.families.iter().take(5).enumerate() {
            let members: Vec<String> = self
                .people
                .iter()
                .filter(|p| p.family == i)
                .map(|p| {
                    let job = p.job.map_or_else(
                        || {
                            if p.age < 18 {
                                "ребёнок".into()
                            } else {
                                "без работы".into()
                            }
                        },
                        |j| rules.jobs[j].name.to_lowercase(),
                    );
                    format!("{} ({}, {job})", p.name, p.age)
                })
                .collect();
            out.push_str(&format!(
                "  {surname}, {district}, дом {home}: {}\n",
                members.join("; ")
            ));
        }
        out
    }
}

/// Проверка таблиц фабрики (в «Проверить проект»): возраст «с» больше «до», неверный
/// вид имени.
pub fn check(data: &Data) -> Vec<crate::Problem> {
    let Some((_, problems)) = rules(data) else {
        return Vec::new();
    };
    let file = data.file(JOBS);
    problems
        .into_iter()
        .map(|p| crate::Problem::error(&file, "", p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOBS_TABLE: &str = r#"(format: "reyvec-table", version: 1, title: "Профессии",
        columns: [(id: "name", kind: Text), (id: "ot", kind: Int()), (id: "do", kind: Int()),
            (id: "ves", kind: Float()), (id: "rajon", kind: Text), (id: "dohod", kind: Float())],
        rows: [
            (id: "kuznec", values: {"name": "Кузнец", "ot": 20.0, "do": 60.0, "ves": 1.0, "rajon": "слобода", "dohod": 6.0}),
            (id: "pekar", values: {"name": "Пекарь", "ot": 18.0, "do": 65.0, "ves": 2.0, "rajon": "рынок", "dohod": 4.0}),
            (id: "uchenik", values: {"name": "Ученик", "ot": 12.0, "do": 17.0, "ves": 1.0, "rajon": "слобода", "dohod": 1.0}),
        ])"#;

    fn data() -> Data {
        Data::from_texts(&[("professii.rtable", JOBS_TABLE)]).0
    }

    #[test]
    fn same_seed_same_town_and_everyone_has_a_home() {
        let (r, problems) = rules(&data()).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let a = r.town(200, 7);
        assert_eq!(a.people.len(), 200);
        assert_eq!(a, r.town(200, 7));
        assert_ne!(a, r.town(200, 8));
        for p in &a.people {
            assert!(!p.district.is_empty() && p.home > 0, "{p:?}");
            if let Some(j) = p.job {
                let j = &r.jobs[j];
                assert!((j.from..=j.to).contains(&p.age), "{p:?} {j:?}");
            }
            // Родня взаимна и в одной семье.
            for &k in &p.kin {
                assert_eq!(a.people[k].family, p.family);
                assert!(
                    a.people[k]
                        .kin
                        .contains(&a.people.iter().position(|x| x == p).unwrap())
                );
            }
        }
        // Пекарей по весу вдвое больше кузнецов — хотя бы больше.
        let count = |id: &str| {
            a.people
                .iter()
                .filter(|p| p.job.is_some_and(|j| r.jobs[j].id == id))
                .count()
        };
        assert!(count("pekar") > count("kuznec"), "{}", a.report(&r));
        assert!(count("uchenik") > 0, "подростки идут в ученики");
        // Тёзок в одной семье нет.
        for f in 0..a.families.len() {
            let firsts: Vec<&str> = a
                .people
                .iter()
                .filter(|p| p.family == f)
                .map(|p| p.name.split(' ').next().unwrap())
                .collect();
            let mut uniq = firsts.clone();
            uniq.sort();
            uniq.dedup();
            assert_eq!(uniq.len(), firsts.len(), "{firsts:?}");
        }
    }

    #[test]
    fn table_and_report() {
        let (r, _) = rules(&data()).unwrap();
        let town = r.town(30, 1);
        let t = town.table(&r);
        assert_eq!(t.rows.len(), 30);
        let text = crate::write_table(&t);
        let (d, problems) =
            Data::from_texts(&[("professii.rtable", JOBS_TABLE), ("zhiteli.rtable", &text)]);
        let errors: Vec<_> = problems
            .iter()
            .filter(|p| p.text.contains("нет строки"))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(d.tables[RESIDENTS].rows.len(), 30);
        let rep = town.report(&r);
        assert!(
            rep.contains("Жителей: 30") && rep.contains("Кузнец"),
            "{rep}"
        );
    }

    #[test]
    fn surnames_change_for_women() {
        assert_eq!(surname_for("Кузнецов", false), "Кузнецова");
        assert_eq!(surname_for("Ильин", false), "Ильина");
        assert_eq!(surname_for("Вяземский", false), "Вяземская");
        assert_eq!(surname_for("Толстой", false), "Толстая");
        assert_eq!(surname_for("Ким", false), "Ким");
        assert_eq!(surname_for("Кузнецов", true), "Кузнецов");
        assert_eq!(surname_plural("Кузнецов"), "Кузнецовы");
    }
}
