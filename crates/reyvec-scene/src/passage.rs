//! Проверки автора (Жн.21): проходится ли игра по уровням — без запуска, по файлам.
//!
//! Уровни — сцены `.rscene` в `scenes/` проекта, связи — их выходы (`exit`). Начала —
//! первая сцена проекта и сцены, которые открывают экраны меню (`start_scene("…")` в
//! `ui/`) и списки задачек (`.rpuzzles`). Проход от входа в уровень до выхода ждёт
//! преград (`barrier`), стоящих между ними по горизонтали; условие преграды считается
//! тем же Luau, что в игре (`has`, `can`, `flag`), на памяти, которую дают найденные к
//! этому моменту находки: предметы (`item`, умения из таблицы), отметки (`remember`) и
//! «Места», где подходящий предмет ставит отметку (`uses.flag`). Повторяем, пока что-то
//! открывается, — получаем, до каких уровней дойти и дойти ли до финиша.
//!
//! Это грубая модель: находки уровня считаются доступными сразу, как в него вошли; что
//! открывают скрипты, проверке не видно, поэтому такие преграды — предупреждение, а не
//! ошибка. Ещё проверяется: у пола `walk` до каждого «Места» и выхода можно дойти от
//! героя, у каждого уровня есть записанное прохождение (`tests/replays`, Дт.7).

use crate::world_map::{relative, walk};
use crate::{NodeDesc, SceneFile};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Что нашла проверка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Предупреждение (может быть задумано) или ошибка (точно не пройти).
    pub warning: bool,
    /// Файл уровня от папки проекта; пусто — про весь проект.
    pub file: String,
    pub text: String,
}

/// Выход уровня.
#[derive(Clone, Debug)]
struct Exit {
    name: String,
    /// Куда: путь уровня; пусто — финиш (конец игры или уровня).
    to: String,
    point: String,
    at: [f64; 2],
}

/// Что известно об уровне.
#[derive(Clone, Debug, Default)]
struct Level {
    title: String,
    hero: Option<[f64; 2]>,
    /// Имена предметов и где они (точки появления).
    points: BTreeMap<String, [f64; 2]>,
    exits: Vec<Exit>,
    /// Условие преграды, где она и половина её высоты.
    barriers: Vec<(String, [f64; 2], f64)>,
    /// Что даёт уровень, когда в него вошли: ключи памяти игры и сколько.
    gives: Vec<(String, i64)>,
    /// Отметки «Мест»: какой предмет нужен (пусто — никакой) и какая отметка ставится.
    flags: Vec<(String, String)>,
    /// Станции варки уровня (`craft`, Иг.4) по именам.
    stations: Vec<String>,
    /// Рецепты этих станций: варятся, когда всех входов хватает.
    crafts: Vec<reyvec_data::crafting::Recipe>,
}

/// Уровень на карте проекта (Жн.8): путь, название, начало ли и дойти ли до него.
#[derive(Clone, Debug, PartialEq)]
pub struct MapLevel {
    pub path: String,
    pub title: String,
    pub start: bool,
    pub reached: bool,
}

/// Связь на карте: выход уровня `from` в уровень `to` (`None` — финиш); чего ждёт
/// проход (условия преград) и откроется ли оно находками игры.
#[derive(Clone, Debug, PartialEq)]
pub struct MapLink {
    pub from: usize,
    pub to: Option<usize>,
    pub exit: String,
    pub wait: Vec<String>,
    pub open: bool,
}

/// Карта уровней проекта (Жн.8): граф для редактора — уровни и выходы между ними.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelMap {
    pub levels: Vec<MapLevel>,
    pub links: Vec<MapLink>,
}

/// Карта уровней проекта в папке `project`: те же уровни, выходы и преграды, что у
/// [`check`]. Выход в несуществующий уровень на карту не попадает.
pub fn map(project: &Path) -> LevelMap {
    let (levels, _) = load(project);
    let starts = starts(project, &levels);
    let walked = travel(&levels, &starts);
    let paths: Vec<&String> = levels.keys().collect();
    let index = |p: &str| paths.iter().position(|q| q.as_str() == p);
    let mut out = LevelMap {
        levels: levels
            .iter()
            .map(|(p, l)| MapLevel {
                path: p.clone(),
                title: if l.title.is_empty() {
                    p.clone()
                } else {
                    l.title.clone()
                },
                start: starts.contains(p),
                reached: walked.entered.iter().any(|(e, _)| e == p),
            })
            .collect(),
        links: Vec::new(),
    };
    for (from, (p, l)) in levels.iter().enumerate() {
        for x in &l.exits {
            let to = if x.to.is_empty() {
                None
            } else {
                match index(&x.to) {
                    Some(i) => Some(i),
                    None => continue,
                }
            };
            let gate = walked
                .gates
                .iter()
                .find(|g| &g.0 == p && g.1.name == x.name);
            out.links.push(MapLink {
                from,
                to,
                exit: x.name.clone(),
                wait: gate.map(|g| g.2.clone()).unwrap_or_default(),
                open: gate.is_none_or(|g| g.3),
            });
        }
    }
    out
}

/// Карта уровней проекта для бота (Жн.20): читается один раз, дальше бот спрашивает
/// дорогу ([`Planner::next_exit`]).
#[derive(Clone, Debug, Default)]
pub struct Planner {
    levels: BTreeMap<String, Level>,
}

impl Planner {
    pub fn new(project: &Path) -> Self {
        Self {
            levels: load(project).0,
        }
    }

    /// Путь уровня с названием `title` (у уровня в файле нет своего пути), если из
    /// него есть выход в другой уровень: одиночному уровню карта не нужна.
    pub fn level_titled(&self, title: &str) -> Option<String> {
        self.levels
            .iter()
            .find(|(_, l)| l.title == title && l.exits.iter().any(|x| !x.to.is_empty()))
            .map(|(p, _)| p.clone())
    }

    /// Куда идти боту, который стоит в уровне `level` (путь от папки проекта) в точке
    /// `at`, когда в памяти игры то, что говорит `have` (число по ключу памяти): имя
    /// выхода по пути к финишу, а если финиш пока закрыт — по пути к ближайшему уровню
    /// с находками, которых ещё нет. Ключ в одном уровне, дверь в другом: бот идёт за
    /// ключом и возвращается. `None` — пути нет (бот решает сам).
    pub fn next_exit(
        &self,
        level: &str,
        at: [f64; 2],
        have: &dyn Fn(&str) -> f64,
    ) -> Option<String> {
        next_exit(&self.levels, level, at, have)
    }
}

fn next_exit(
    levels: &BTreeMap<String, Level>,
    level: &str,
    at: [f64; 2],
    have: &dyn Fn(&str) -> f64,
) -> Option<String> {
    let key = |p: [f64; 2]| {
        (
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
        )
    };
    let mut game: BTreeMap<String, reyvec_story::format::Value> = BTreeMap::new();
    for l in levels.values() {
        for (k, _) in &l.gives {
            let n = have(k);
            if n > 0.0 {
                game.insert(k.clone(), reyvec_story::format::Value::Int(n as i64));
            }
        }
        for (_, flag) in &l.flags {
            if have(flag) > 0.0 {
                game.insert(flag.clone(), reyvec_story::format::Value::Bool(true));
            }
        }
    }
    let state = reyvec_story::State {
        game,
        ..Default::default()
    };
    let mut cond = reyvec_story::cond::Conditions::new();
    let untaken = |l: &Level| {
        l.gives
            .iter()
            .any(|(k, n)| !k.starts_with("ability.") && have(k) < *n as f64)
    };
    // Поиск в ширину по (уровень, вход); у каждого — первый выход пути.
    levels.get(level)?;
    let mut seen: BTreeSet<(String, Spot)> = BTreeSet::new();
    let mut queue: std::collections::VecDeque<(String, Spot, Option<String>)> =
        std::collections::VecDeque::new();
    seen.insert((level.to_owned(), key(at)));
    queue.push_back((level.to_owned(), key(at), None));
    let mut fallback: Option<String> = None;
    while let Some((p, from, first)) = queue.pop_front() {
        let l = &levels[&p];
        if first.is_some() && fallback.is_none() && untaken(l) {
            fallback.clone_from(&first);
        }
        for x in &l.exits {
            let open = between(l, from, x)
                .iter()
                .all(|c| cond.eval(c, &state).unwrap_or(false));
            if !open {
                continue;
            }
            let first = first.clone().or_else(|| Some(x.name.clone()));
            if x.to.is_empty() {
                return first;
            }
            let Some(t) = levels.get(&x.to) else {
                continue;
            };
            let spot = t
                .points
                .get(&x.point)
                .copied()
                .or(t.hero)
                .map_or(NOWHERE, key);
            if seen.insert((x.to.clone(), spot)) {
                queue.push_back((x.to.clone(), spot, first));
            }
        }
    }
    fallback
}

/// Уровни проекта по путям и замечания про пол `walk`.
fn load(project: &Path) -> (BTreeMap<String, Level>, Vec<Note>) {
    let mut notes = Vec::new();
    let mut files = Vec::new();
    collect(&project.join("scenes"), &mut files);
    files.sort();
    let mut levels: BTreeMap<String, Level> = BTreeMap::new();
    let recipes = {
        let dir = project.join("data");
        if dir.is_dir() {
            reyvec_data::crafting::recipes(&reyvec_data::Data::load_dir(&dir).0)
        } else {
            Vec::new()
        }
    };
    for file in &files {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        let Ok(scene) = SceneFile::parse_in(&text, file.parent()) else {
            continue;
        };
        let path = relative(project, file);
        notes.extend(walk_notes(&path, &scene));
        let items = crate::project_items(file.parent().unwrap_or(project));
        let mut l = level(&scene, &items);
        l.crafts = recipes
            .iter()
            .filter(|r| {
                !r.combo
                    && l.stations
                        .iter()
                        .any(|s| s.trim().to_lowercase() == r.station.trim().to_lowercase())
            })
            .cloned()
            .collect();
        levels.insert(path, l);
    }
    (levels, notes)
}

/// Все проверки проходимости проекта в папке `project`.
pub fn check(project: &Path) -> Vec<Note> {
    let (levels, mut notes) = load(project);
    if levels.is_empty() {
        return notes;
    }

    // Выходы в никуда и к несуществующей точке.
    for (path, l) in &levels {
        for x in &l.exits {
            if x.to.is_empty()
                || x.to.starts_with('@')
                || x.to.ends_with(".rfloor")
                || x.to.contains(".rfloor@")
            {
                continue;
            }
            match levels.get(&x.to) {
                None => notes.push(Note {
                    warning: false,
                    file: path.clone(),
                    text: format!("выход «{}» ведёт в «{}», а такого уровня нет", x.name, x.to),
                }),
                Some(t) if !x.point.is_empty() && !t.points.contains_key(&x.point) => {
                    notes.push(Note {
                        warning: false,
                        file: path.clone(),
                        text: format!(
                            "выход «{}»: в «{}» нет предмета «{}», где появиться",
                            x.name, t.title, x.point
                        ),
                    })
                }
                _ => {}
            }
        }
    }

    let starts = starts(project, &levels);
    if starts.is_empty() {
        notes.push(Note {
            warning: true,
            file: String::new(),
            text: "не нашлось, с какого уровня начинается игра (первая сцена проекта)".into(),
        });
        return notes;
    }
    let walked = travel(&levels, &starts);

    // Уровни, до которых не дойти.
    for (path, l) in &levels {
        if !walked.entered.iter().any(|(p, _)| p == path) {
            notes.push(Note {
                warning: true,
                file: path.clone(),
                text: format!(
                    "до уровня «{}» не дойти ни из первой сцены, ни из меню",
                    l.title
                ),
            });
        }
    }
    // Чего ждут проходы.
    for (path, exit, conds, open) in &walked.gates {
        let l = &levels[path];
        let wait = conds.join(", ");
        let to = if exit.to.is_empty() {
            "финиш".to_owned()
        } else {
            levels
                .get(&exit.to)
                .map_or(exit.to.clone(), |t| format!("«{}»", t.title))
        };
        notes.push(if *open {
            Note {
                warning: true,
                file: path.clone(),
                text: format!(
                    "проход «{}» → {to} ждёт {wait}: откроется тем, что находится в игре раньше",
                    l.title
                ),
            }
        } else {
            Note {
                warning: true,
                file: path.clone(),
                text: format!(
                    "проход «{}» → {to} ждёт {wait}, а ни один уровень этого не даёт (если открывает скрипт — всё в порядке)",
                    l.title
                ),
            }
        });
    }
    notes.extend(broken_chains(project, &levels));
    notes.extend(director_waits(project, &levels));

    let has_finish = levels
        .values()
        .any(|l| l.exits.iter().any(|x| x.to.is_empty()));
    if has_finish && !walked.finished {
        notes.push(Note {
            warning: walked.gates.iter().any(|g| !g.3),
            file: String::new(),
            text: "по уровням до финиша не дойти".into(),
        });
    }

    // Записанные прохождения (Дт.7).
    let recorded = recorded(project);
    let missing: Vec<&str> = levels
        .iter()
        .filter(|(p, l)| l.hero.is_some() && !recorded.contains(*p))
        .map(|(_, l)| l.title.as_str())
        .collect();
    if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().copied().take(6).collect();
        let more = missing.len().saturating_sub(shown.len());
        notes.push(Note {
            warning: true,
            file: "tests/replays".into(),
            text: format!(
                "нет записанного прохождения у {} уровн{}: {}{} (консоль игры: «запись тест»)",
                missing.len(),
                if missing.len() == 1 { "я" } else { "ей" },
                shown.join(", "),
                if more > 0 {
                    format!(" и ещё {more}")
                } else {
                    String::new()
                }
            ),
        });
    }
    notes
}

/// Условия режиссёра событий (Сц.5), которых никто не ставит: ключ `nuzhno` таблицы
/// событий не даёт ни один уровень (находки, `remember`, отметки «Мест») и не пишет ни
/// одно событие (`zapis`) — такое событие не случится. Ставить может скрипт или сюжет,
/// поэтому это предупреждение.
fn director_waits(project: &Path, levels: &BTreeMap<String, Level>) -> Vec<Note> {
    let dir = project.join("data");
    if !dir.is_dir() {
        return Vec::new();
    }
    let data = reyvec_data::Data::load_dir(&dir).0;
    let tables = reyvec_data::happenings::tables(&data);
    let mut set: BTreeSet<String> = levels
        .values()
        .flat_map(|l| {
            l.gives
                .iter()
                .map(|(k, _)| k.clone())
                .chain(l.flags.iter().map(|(_, f)| f.clone()))
        })
        .collect();
    set.extend(
        tables
            .values()
            .flatten()
            .filter(|h| !h.mark.is_empty())
            .map(|h| h.mark.clone()),
    );
    let mut out = Vec::new();
    for (name, rows) in &tables {
        for h in rows
            .iter()
            .filter(|h| !h.need.is_empty() && !set.contains(&h.need))
        {
            out.push(Note {
                warning: true,
                file: format!("data/{}", data.file(name)),
                text: format!(
                    "событие «{}» ждёт «{}» в памяти игры, а этого не ставит ни один уровень и ни одно событие (если ставит скрипт или сюжет — всё в порядке)",
                    h.name, h.need
                ),
            });
        }
    }
    out
}

/// Где рвутся цепочки крафта (Иг.4): сырьё рецептов, которого нет ни на одном уровне
/// (деталь `item`) и которое ничто не делает. Выдать его может и скрипт — поэтому это
/// предупреждение.
fn broken_chains(project: &Path, levels: &BTreeMap<String, Level>) -> Vec<Note> {
    let dir = project.join("data");
    if !dir.is_dir() {
        return Vec::new();
    }
    let data = reyvec_data::Data::load_dir(&dir).0;
    let recipes = reyvec_data::crafting::recipes(&data);
    if recipes.iter().all(|r| r.combo) {
        return Vec::new();
    }
    let names: BTreeMap<String, String> = reyvec_data::items::items(&data)
        .into_iter()
        .map(|i| (i.id, i.name))
        .collect();
    let title = |id: &str| names.get(id).cloned().unwrap_or_else(|| id.to_owned());
    let given: BTreeSet<&str> = levels
        .values()
        .flat_map(|l| l.gives.iter().map(|(k, _)| k.as_str()))
        .collect();
    let file = format!("data/{}", data.file(reyvec_data::crafting::RECIPES));
    reyvec_data::crafting::raw(&recipes)
        .into_iter()
        .filter(|(id, _)| !given.contains(reyvec_data::items::memory_key(id).as_str()))
        .map(|(id, for_what)| {
            let what: Vec<String> = for_what.iter().map(|o| format!("«{}»", title(o))).collect();
            Note {
                warning: true,
                file: file.clone(),
                text: format!(
                    "цепочка рвётся: для {} нужно «{}», а на уровнях этого нет и ни один рецепт это не делает (если выдаёт скрипт — всё в порядке)",
                    what.join(", "),
                    title(&id)
                ),
            }
        })
        .collect()
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(list) = std::fs::read_dir(dir) else {
        return;
    };
    for e in list.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "rscene") {
            out.push(p);
        }
    }
}

fn level(scene: &SceneFile, items: &[reyvec_data::items::Item]) -> Level {
    let mut l = Level {
        title: scene.title.clone().unwrap_or_default(),
        ..Default::default()
    };
    walk(&scene.nodes, [0.0, 0.0], &mut |n: &NodeDesc, at| {
        if !n.name.is_empty() {
            l.points.entry(n.name.clone()).or_insert(at);
        }
        if n.player.is_some() && l.hero.is_none() {
            l.hero = Some(at);
        }
        if let Some(x) = &n.exit {
            l.exits.push(Exit {
                name: n.name.clone(),
                to: x.to.replace('\\', "/"),
                point: x.point.clone(),
                at,
            });
        }
        if let Some(c) = &n.barrier {
            let half = n
                .solids
                .iter()
                .map(|s| s.at.1.abs() + s.size.1 / 2.0)
                .fold(0.0, f64::max);
            l.barriers
                .push((c.clone(), at, if half > 0.0 { half } else { 0.3 }));
        }
        if let Some(id) = &n.item {
            l.gives.push((reyvec_data::items::memory_key(id), 1));
            if let Some(a) = items
                .iter()
                .find(|i| &i.id == id)
                .map(|i| i.ability.trim())
                .filter(|a| !a.is_empty())
            {
                l.gives.push((format!("ability.{a}"), 1));
            }
        }
        if let Some(r) = &n.remember {
            l.gives.push((r.clone(), 1));
        }
        if let Some(c) = &n.craft {
            l.stations.push(c.station.clone());
        }
        if let Some(s) = &n.spot {
            for u in &s.uses {
                if !u.flag.trim().is_empty() {
                    l.flags.push((u.item.clone(), u.flag.trim().to_owned()));
                }
            }
        }
    });
    if l.title.is_empty() {
        l.title = "без названия".into();
    }
    l
}

/// Начала игры: первая сцена проекта, сцены из меню и задачек, комнаты этажей (их
/// собирает игра по зерну, Жн.10).
fn starts(project: &Path, levels: &BTreeMap<String, Level>) -> Vec<String> {
    let mut out = BTreeSet::new();
    if let Ok(p) = reyvec_files::project::Project::open(project)
        && let Some((first, _)) = p.first
    {
        out.insert(relative(project, &first));
    }
    let mut texts = Vec::new();
    let mut dirs = vec![
        project.to_path_buf(),
        project.join("ui"),
        project.join("data"),
        project.join("floors"),
    ];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if d.ends_with("ui") && d != project {
                    dirs.push(p);
                }
            } else if p
                .extension()
                .is_some_and(|x| x == "rui" || x == "rpuzzles" || x == "rfloor")
            {
                texts.extend(std::fs::read_to_string(&p).ok());
            }
        }
    }
    for t in &texts {
        for piece in t.split('"').skip(1).step_by(2) {
            let piece = piece.replace('\\', "/");
            if levels.contains_key(&piece) {
                out.insert(piece);
            }
        }
    }
    out.into_iter().collect()
}

/// Итог обхода: куда вошли (уровень и x входа), дошли ли до финиша и чего ждут проходы
/// (уровень, выход, условия, открылись ли в конце).
struct Walked {
    entered: BTreeSet<(String, Spot)>,
    finished: bool,
    gates: Vec<(String, Exit, Vec<String>, bool)>,
}

fn travel(levels: &BTreeMap<String, Level>, starts: &[String]) -> Walked {
    let key = |p: [f64; 2]| {
        (
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
        )
    };
    let mut entered: BTreeSet<(String, Spot)> = BTreeSet::new();
    for s in starts {
        entered.insert((s.clone(), levels[s].hero.map_or(NOWHERE, key)));
    }
    let mut game: BTreeMap<String, reyvec_story::format::Value> = BTreeMap::new();
    let mut cond = reyvec_story::cond::Conditions::new();
    let mut finished = false;
    loop {
        let before = (entered.len(), game.len(), finished);
        // Находки уровней, в которые вошли.
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        let mut flags = Vec::new();
        for (p, _) in &entered {
            for (k, n) in &levels[p].gives {
                *counts.entry(k.clone()).or_default() += n;
            }
            flags.extend(levels[p].flags.iter().cloned());
        }
        for (k, n) in counts {
            game.insert(k, reyvec_story::format::Value::Int(n));
        }
        for (item, flag) in flags {
            if item.is_empty() || game.contains_key(&reyvec_data::items::memory_key(&item)) {
                game.insert(flag, reyvec_story::format::Value::Bool(true));
            }
        }
        // Варка (Иг.4): у станции вошедшего уровня рецепт, всех входов которого хватает,
        // даёт свой результат (грубо: входы не тратятся, как и находки).
        for (p, _) in &entered {
            for r in &levels[p].crafts {
                let have = |k: &str| match game.get(&reyvec_data::items::memory_key(k)) {
                    Some(reyvec_story::format::Value::Int(n)) => *n as f64,
                    Some(_) => 1.0,
                    None => 0.0,
                };
                let out = reyvec_data::items::memory_key(&r.out);
                if !game.contains_key(&out) && r.inputs.iter().all(|(i, n)| have(i) >= *n) {
                    game.insert(
                        out,
                        reyvec_story::format::Value::Int(r.count.max(1.0) as i64),
                    );
                }
            }
        }
        let state = reyvec_story::State {
            game: game.clone(),
            ..Default::default()
        };
        let now: Vec<(String, Spot)> = entered.iter().cloned().collect();
        for (p, from) in now {
            let l = &levels[&p];
            for x in &l.exits {
                let open = between(l, from, x)
                    .iter()
                    .all(|c| cond.eval(c, &state).unwrap_or(false));
                if !open {
                    continue;
                }
                if x.to.is_empty() {
                    finished = true;
                } else if let Some(t) = levels.get(&x.to) {
                    let at = t
                        .points
                        .get(&x.point)
                        .copied()
                        .or(t.hero)
                        .map_or(NOWHERE, key);
                    entered.insert((x.to.clone(), at));
                }
            }
        }
        if (entered.len(), game.len(), finished) == before {
            break;
        }
    }
    // Проходы с преградами: из каждого входа, где они есть.
    let state = reyvec_story::State {
        game,
        ..Default::default()
    };
    let mut gates: Vec<(String, Exit, Vec<String>, bool)> = Vec::new();
    for (p, from) in &entered {
        let l = &levels[p];
        for x in &l.exits {
            let conds = between(l, *from, x);
            if conds.is_empty()
                || gates
                    .iter()
                    .any(|g| &g.0 == p && g.1.name == x.name && g.2 == conds)
            {
                continue;
            }
            let open = conds.iter().all(|c| cond.eval(c, &state).unwrap_or(false));
            gates.push((p.clone(), x.clone(), conds, open));
        }
    }
    Walked {
        entered,
        finished,
        gates,
    }
}

/// Место входа в уровень, тысячные доли единицы.
type Spot = (i64, i64);
/// Вход неизвестен (у уровня нет героя и точки появления).
const NOWHERE: Spot = (i64::MIN, i64::MIN);

/// Условия преград между входом `from` и выходом. Преграда закрывает проход, если стоит
/// у самой двери или между входом и дверью по горизонтали на высоте одного из них
/// (стена поперёк пути); решётка на полке в стороне путь не закрывает.
fn between(l: &Level, from: Spot, x: &Exit) -> Vec<String> {
    if from == NOWHERE {
        return Vec::new();
    }
    let a = [from.0 as f64 / 1000.0, from.1 as f64 / 1000.0];
    let b = x.at;
    let (lo, hi) = if a[0] < b[0] {
        (a[0], b[0])
    } else {
        (b[0], a[0])
    };
    let mut out: Vec<String> = l
        .barriers
        .iter()
        .filter(|(_, at, half)| {
            let near_door = (at[0] - b[0]).abs() < 0.35 && (at[1] - b[1]).abs() < half + 0.3;
            let across = at[0] > lo
                && at[0] < hi
                && ((at[1] - a[1]).abs() < half + 0.1 || (at[1] - b[1]).abs() < half + 0.1);
            near_door || across
        })
        .map(|(c, _, _)| c.clone())
        .collect();
    out.dedup();
    out
}

/// Уровни, у которых есть запись прохождения в `tests/replays` проекта.
fn recorded(project: &Path) -> BTreeSet<String> {
    crate::replay::replays_in(&project.join("tests/replays"))
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .filter_map(|t| crate::replay::ReplayFile::parse(&t).ok())
        .map(|f| f.scene.replace('\\', "/"))
        .collect()
}

/// Пол `walk` (Жн.12): от героя до каждого «Места» и выхода есть путь.
fn walk_notes(path: &str, scene: &SceneFile) -> Vec<Note> {
    let Some(desc) = &scene.walk else {
        return Vec::new();
    };
    let area = desc.area();
    let mut hero = None;
    let mut goals = Vec::new();
    walk(&scene.nodes, [0.0, 0.0], &mut |n: &NodeDesc, at| {
        if n.player.is_some() && hero.is_none() {
            hero = Some(at);
        }
        if n.spot.is_some() || n.exit.is_some() {
            goals.push((n.name.clone(), at));
        }
    });
    let Some(hero) = hero else {
        return Vec::new();
    };
    let from = area.nearest(hero);
    goals
        .into_iter()
        .filter(|(_, at)| area.find(from, area.nearest(*at)).is_none())
        .map(|(name, _)| Note {
            warning: false,
            file: path.to_owned(),
            text: format!("по полу (walk) от героя не дойти до «{name}»"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo")
    }

    /// Жн.21: в демо все уровни достижимы (из первой сцены или из меню), финиш есть,
    /// решётка Кладовой ждёт ключа, который лежит в той же комнате, а дверь ходов с
    /// ключом, которого нет нигде, — предупреждение, и до её комнаты не дойти.
    #[test]
    fn demo_passes_the_author_checks() {
        let notes = check(&demo());
        let errors: Vec<_> = notes.iter().filter(|n| !n.warning).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        let text: Vec<String> = notes
            .iter()
            .map(|n| format!("{}: {}", n.file, n.text))
            .collect();
        // Не дойти только до кладовой ходов: её ключа в витрине нет (так задумано).
        let lost: Vec<&String> = text
            .iter()
            .filter(|t| t.contains("не дойти ни из"))
            .collect();
        assert!(lost.len() == 1 && lost[0].contains("hody-4"), "{text:#?}");
        assert!(
            text.iter().any(|t| t.contains("kladovaya-1")
                && t.contains("flag(\"kladovaya.reshetka\")")
                && t.contains("откроется")),
            "{text:#?}"
        );
        assert!(
            text.iter().any(|t| t.contains("hody-2")
                && t.contains("klyuch_hody")
                && t.contains("ни один уровень")),
            "{text:#?}"
        );
        // Иг.4: сырьё рецептов (руда, меч) лежит в витрине «Ремесло» — цепочки целы.
        assert!(
            !text.iter().any(|t| t.contains("цепочка рвётся")),
            "{text:#?}"
        );
        // Сц.5: торговец двора ждёт грозы, а гроза пишет dvor.grozy — условие ставится.
        assert!(!text.iter().any(|t| t.contains("ждёт «")), "{text:#?}");
        let waits = director_waits(&demo(), &BTreeMap::new());
        assert!(waits.is_empty(), "{waits:#?}");
        // А без уровней всё сырьё — разрыв.
        let broken = broken_chains(&demo(), &BTreeMap::new());
        assert!(
            broken
                .iter()
                .any(|n| n.file.contains("recepty") && n.text.contains("для «Слиток» нужно «Руда»")),
            "{broken:#?}"
        );
    }

    /// Сц.5: событие ждёт ключа памяти, которого никто не ставит, — предупреждение у
    /// таблицы событий.
    #[test]
    fn a_director_waiting_for_nothing_is_named() {
        let dir = std::env::temp_dir().join(format!("reyvec-waits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("data/sob.rtable"),
            r#"(format: "reyvec-table", version: 1, title: "События",
                columns: [(id: "name", title: "Название", kind: Text), (id: "ves", title: "Вес", kind: Float(min: 0)),
                    (id: "nuzhno", title: "Только если", kind: Text), (id: "komu", title: "Кому", kind: Text),
                    (id: "delat", title: "Что", kind: Text), (id: "zapis", title: "Запомнить", kind: Text)],
                rows: [
                    (id: "a", values: {"name": "Дождь", "komu": "x", "delat": "show", "zapis": "bylo.dozhd"}),
                    (id: "b", values: {"name": "Радуга", "nuzhno": "bylo.dozhd", "komu": "x", "delat": "show"}),
                    (id: "c", values: {"name": "Дракон", "nuzhno": "bylo.nikogda", "komu": "x", "delat": "show"}),
                ])"#,
        )
        .unwrap();
        let waits = director_waits(&dir, &BTreeMap::new());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(waits.len(), 1, "{waits:#?}");
        assert!(
            waits[0].text.contains("«Дракон» ждёт «bylo.nikogda»"),
            "{waits:#?}"
        );
        assert_eq!(waits[0].file, "data/sob.rtable");
    }

    /// Жн.8: карта уровней демо — уровни с началом, связи «Кладовой» вперёд, проход
    /// ходов с ключом, которого нет, закрыт, а его комната недостижима.
    #[test]
    fn demo_level_map_shows_links_and_closed_gates() {
        let m = map(&demo());
        let at = |p: &str| m.levels.iter().position(|l| l.path.ends_with(p)).unwrap();
        assert!(m.levels.iter().any(|l| l.start), "есть начало");
        let (k1, k2) = (at("kladovaya-1.rscene"), at("kladovaya-2.rscene"));
        assert!(
            m.links.iter().any(|l| l.from == k1 && l.to == Some(k2)),
            "{:#?}",
            m.links
        );
        assert!(!m.levels[at("hody-4.rscene")].reached);
        assert!(
            m.links
                .iter()
                .any(|l| l.from == at("hody-2.rscene") && !l.open && !l.wait.is_empty()),
            "{:#?}",
            m.links
        );
    }

    /// Выход в несуществующий уровень и отрезанный финиш — ошибки; тупик по полу — тоже.
    #[test]
    fn broken_levels_are_reported() {
        let dir = std::env::temp_dir().join(format!("reyvec-passage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("project.ron"),
            "(name: \"t\", first_scene: \"scenes/a.rscene\")",
        )
        .unwrap();
        let level = |nodes: &str| {
            format!("(format: \"reyvec-scene\", version: 1, title: \"А\", nodes: [{nodes}])")
        };
        std::fs::write(
            dir.join("scenes/a.rscene"),
            level(
                "(name: \"герой\", at: (0, 0), player: ()),
                 (name: \"дверь\", at: (2, 0), exit: (to: \"scenes/net.rscene\")),
                 (name: \"стена\", at: (1, 0), barrier: \"has(\\\"zoloto\\\")\"),
                 (name: \"финиш\", at: (3, 0), exit: (finish: true))",
            ),
        )
        .unwrap();
        let notes = check(&dir);
        let has = |s: &str| notes.iter().any(|n| n.text.contains(s));
        assert!(has("такого уровня нет"), "{notes:#?}");
        assert!(has("ни один уровень"), "{notes:#?}");
        assert!(has("до финиша не дойти"), "{notes:#?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Иг.4: преграда ждёт слиток, которого нет на уровне, но его варят в печи из руды,
    /// что лежит рядом, — до финиша дойти; без руды — нет, и цепочка рвётся.
    #[test]
    fn a_crafted_item_opens_the_way() {
        let dir = std::env::temp_dir().join(format!("reyvec-craft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("project.ron"),
            "(name: \"t\", first_scene: \"scenes/a.rscene\")",
        )
        .unwrap();
        std::fs::write(
            dir.join("data/recepty.rtable"),
            r#"(format: "reyvec-table", version: 1, title: "Рецепты",
                columns: [(id: "vyhod", title: "Что", kind: Text),
                    (id: "iz", title: "Из", kind: List([(id: "chto", title: "Что", kind: Text), (id: "skolko", title: "Сколько", kind: Int(min: 1))])),
                    (id: "stanciya", title: "Где", kind: Text)],
                rows: [(id: "slitok", values: {"vyhod": "slitok", "iz": [{"chto": "ruda", "skolko": 2}], "stanciya": "печь"})])"#,
        )
        .unwrap();
        let write = |ore: usize| {
            let ores: String = (0..ore)
                .map(|i| format!("(name: \"руда {i}\", at: (0.{i}, 0), item: \"ruda\"),"))
                .collect();
            std::fs::write(
                dir.join("scenes/a.rscene"),
                format!(
                    "(format: \"reyvec-scene\", version: 1, title: \"А\", nodes: [
                     (name: \"герой\", at: (0, 0), player: ()), {ores}
                     (name: \"печь\", at: (0.5, 0), touch: (0.3, 0.3), craft: (station: \"печь\")),
                     (name: \"стена\", at: (1, 0), barrier: \"has(\\\"slitok\\\")\"),
                     (name: \"финиш\", at: (3, 0), exit: (finish: true))])"
                ),
            )
            .unwrap();
            check(&dir)
        };
        let notes = write(2);
        let has = |n: &[Note], s: &str| n.iter().any(|n| n.text.contains(s));
        assert!(!has(&notes, "до финиша не дойти"), "{notes:#?}");
        assert!(!has(&notes, "цепочка рвётся"), "{notes:#?}");
        let notes = write(1);
        assert!(has(&notes, "до финиша не дойти"), "{notes:#?}");
        let notes = write(0);
        assert!(has(&notes, "цепочка рвётся"), "{notes:#?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
