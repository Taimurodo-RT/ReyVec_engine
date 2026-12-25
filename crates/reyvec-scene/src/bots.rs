//! Массовый прогон ботом без графики (Жн.20): бот играет уровень за игрока много раз
//! подряд, каждый забег со своим зерном, и пишет отчёт — сколько забегов прошли уровень,
//! за сколько секунд, сколько раз герой погибал, какие награды брали.
//!
//! Бот — простое правило, а не ИИ: идёт к ближайшему целому врагу и бьёт его, когда тот
//! близко; при малом здоровье иногда увёртывается рывком; врагов нет — идёт к арене
//! (предмет с `arena`) или к награде (имена `"награда: …"`, выбирает по зерну), а потом
//! к выходу: предмет «выход», а без него — выход, дальний от начала. Есть закрытая
//! запертая дверь — сначала за ключом, потом к двери. У героя по щелчку бот не жмёт
//! стрелки, а щёлкает по цели. Зерно меняет решения бота (куда свернуть, когда ударить), поэтому забеги
//! разные, а один и тот же забег с тем же зерном повторяется до бита.
//!
//! Каждый забег — это ещё и запись ([`crate::replay`]): её можно положить в
//! `tests/replays` и смотреть в игре (автопрохождение, [`SceneWorld::watch`]).

use crate::logic::STEP;
use crate::replay::{Recorder, ReplayFile};
use crate::world::{GlobalPlacement, Player, Target};
use crate::{Pointer, SceneFile, SceneWorld, ShapeCache, ShapeLibrary};
use reyvec_game::{Action, InputFrame};

/// Итог одного забега.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub seed: u64,
    /// Дошёл до выхода.
    pub passed: bool,
    /// Секунды до выхода или до конца забега.
    pub seconds: f64,
    /// Сколько раз погибал.
    pub deaths: u32,
    /// Здоровье в конце.
    pub hp: u32,
    /// Какую награду взял (имя предмета без «награда: »), если брал.
    pub reward: Option<String>,
}

/// Простой счётчик случайных чисел (xorshift): бот не зависит от часов и ОС.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// От 0 до 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Что видит бот.
struct View {
    hero: [f64; 2],
    hp: u32,
    /// Платформер (вид сбоку): вверх — прыжком, а не клавишей «вверх».
    side: bool,
    /// Герой по щелчку (Жн.14): бот не жмёт стрелки, а щёлкает туда, куда идёт.
    click: bool,
    on_ground: bool,
    enemies: Vec<[f64; 2]>,
    rewards: Vec<(String, [f64; 2])>,
    arena: Option<[f64; 2]>,
    /// Выходы с именами: «выход» главный, иначе — дальний от начала.
    exits: Vec<(String, [f64; 2])>,
    /// Сколько ключей у героя, ключи на виду, закрытые запертые двери.
    keys_held: u32,
    keys: Vec<[f64; 2]>,
    /// Ключи в сундуках у «Мест»: подойти и нажать «взять».
    chests: Vec<[f64; 2]>,
    locks: Vec<[f64; 2]>,
    /// Находки на виду: где и берутся ли действием.
    items: Vec<([f64; 2], bool)>,
}

fn look(world: &mut SceneWorld) -> Option<View> {
    let w = world.world_mut();
    let mut q = w.query::<&Player>();
    let p = q.iter(w).max_by_key(|p| p.controlled)?;
    let (hero, hp) = (p.body.pos, p.health.hp);
    let (side, on_ground) = (p.view == crate::HeroView::Side, p.body.on_ground);
    let keys_held = p.keys;
    let click = p.view == crate::HeroView::Click;
    let mut q = w.query::<&Target>();
    let enemies = q
        .iter(w)
        .filter(|t| t.dummy.alive())
        .map(|t| t.dummy.body.pos)
        .collect();
    let mut q = w.query::<(&bevy_ecs::name::Name, &GlobalPlacement)>();
    let mut rewards = Vec::new();
    let mut arena = None;
    for (n, g) in q.iter(w) {
        let c = g.affine.translation();
        let at = [c.x, c.y];
        if let Some(r) = n.as_str().strip_prefix("награда: ") {
            if !g.hidden {
                rewards.push((r.to_owned(), at));
            }
        } else if n.as_str() == "арена" {
            arena = Some(at);
        }
    }
    let sight = crate::world::bot_sight(w);
    Some(View {
        hero,
        hp,
        side,
        click,
        on_ground,
        enemies,
        rewards,
        arena,
        exits: sight.exits,
        keys_held,
        keys: sight.keys,
        chests: sight.chests,
        locks: sight.locks,
        items: sight.items,
    })
}

/// Бот: решает, что нажать, по тому, что видит. В мире он — ресурс уровня с полем
/// `autoplay` (Жн.20).
#[derive(bevy_ecs::resource::Resource)]
pub struct Bot {
    rng: Rng,
    /// Шагов до следующего удара.
    cool: u32,
    /// Какую награду хочет (имя).
    want: Option<String>,
    /// Цель уже пройдена: награды кончились или взяты.
    took: Option<String>,
    /// Арена пройдена (видел награды).
    cleared: bool,
    /// Время сцены последнего решения.
    last: f64,
    /// Здоровье на прошлом шаге и сколько раз герой погибал.
    last_hp: Option<u32>,
    deaths: u32,
    /// Платформер: сколько шагов идёт и не сдвинулся, где был, сколько ещё держать
    /// прыжок.
    stuck: u32,
    last_x: f64,
    jump: u32,
    /// Где герой был в начале: выход без имени «выход» — дальний от этого места.
    start: Option<[f64; 2]>,
    /// Герой по щелчку: куда щёлкнул в последний раз и сколько шагов назад.
    clicked: Option<([f64; 2], u32)>,
    /// Путь по уровням (Жн.20): собирать находки уровня и идти в этот выход.
    collect: bool,
    exit: Option<String>,
    /// Карта проекта и путь уровня: выход — по ней, заново раз в секунду (`replan`).
    plan: Option<(std::sync::Arc<crate::passage::Planner>, String)>,
    replan: u32,
}

impl Bot {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            cool: 0,
            want: None,
            took: None,
            cleared: false,
            last: f64::NEG_INFINITY,
            last_hp: None,
            deaths: 0,
            stuck: 0,
            last_x: f64::NAN,
            jump: 0,
            start: None,
            clicked: None,
            collect: false,
            exit: None,
            plan: None,
            replan: 0,
        }
    }

    /// Автопрохождение по уровням проекта (Жн.20): бот уровня из папки `dir` с
    /// названием `title` собирает находки и выбирает выход по карте проекта. Уровень
    /// вне проекта — бот как был.
    pub(crate) fn in_project(mut self, dir: &std::path::Path, title: &str) -> Self {
        let Some(root) = reyvec_files::project::root_of(&dir.join("_")) else {
            return self;
        };
        let planner = crate::passage::Planner::new(&root);
        if let Some(level) = planner.level_titled(title) {
            self.collect = true;
            self.plan = Some((std::sync::Arc::new(planner), level));
        }
        self
    }

    /// Бот пути по уровням: собирает находки и уходит в выход `exit` (если он виден).
    pub fn on_journey(mut self, exit: Option<String>) -> Self {
        self.collect = true;
        self.exit = exit;
        self
    }

    /// Время сцены ушло вперёд с прошлого решения.
    pub(crate) fn due(&mut self, now: f64) -> bool {
        let due = now > self.last;
        self.last = now;
        due
    }

    /// Что нажать на этом шаге; нет героя — ничего.
    pub(crate) fn think(&mut self, world: &mut SceneWorld) -> Option<InputFrame> {
        let v = look(world)?;
        if let Some((planner, level)) = &self.plan {
            if self.replan == 0 {
                let progress = world.progress();
                let have = |key: &str| reyvec_script::lock_progress(&progress).number(key);
                self.exit = planner.next_exit(level, v.hero, &have);
                self.replan = 60;
            }
            self.replan -= 1;
        }
        // Здоровье выросло больше чем на сердце — погиб и появился снова.
        if self.last_hp.is_some_and(|h| v.hp > h + 1) {
            self.deaths += 1;
        }
        self.last_hp = Some(v.hp);
        Some(self.step(&v))
    }

    fn step(&mut self, v: &View) -> InputFrame {
        let mut held = Vec::new();
        let mut pressed = Vec::new();
        let toward = |held: &mut Vec<Action>, to: [f64; 2], from: [f64; 2]| {
            let d = [to[0] - from[0], to[1] - from[1]];
            if d[0] > 0.04 {
                held.push(Action::Right);
            } else if d[0] < -0.04 {
                held.push(Action::Left);
            }
            if d[1] > 0.04 {
                held.push(Action::Up);
            } else if d[1] < -0.04 {
                held.push(Action::Down);
            }
        };
        self.cool = self.cool.saturating_sub(1);
        let nearest = v
            .enemies
            .iter()
            .min_by(|a, b| dist(**a, v.hero).total_cmp(&dist(**b, v.hero)))
            .copied();
        if let Some(e) = nearest {
            let d = dist(e, v.hero);
            // Подходит, но не вплотную: удар длиннее касания.
            if d > 0.28 {
                toward(&mut held, e, v.hero);
            } else if self.rng.unit() < 0.3 {
                // Отходит вбок, чтобы не стоять под ударом.
                let side = [
                    v.hero[0] - (e[1] - v.hero[1]),
                    v.hero[1] + (e[0] - v.hero[0]),
                ];
                toward(&mut held, side, v.hero);
            }
            if d < 0.42 && self.cool == 0 {
                pressed.push(Action::Attack);
                self.cool = 10 + (self.rng.unit() * 10.0) as u32;
            }
            if v.hp <= 2 && d < 0.3 && self.rng.unit() < 0.05 {
                pressed.push(Action::Dash);
            }
        } else if let Some(want) = self
            .want
            .clone()
            .filter(|w| self.took.is_none() && !v.rewards.iter().any(|(n, _)| n == w))
        {
            // Хотел эту награду, и её больше нет: взял.
            self.took = Some(want);
        } else if !v.rewards.is_empty() && self.took.is_none() {
            self.cleared = true;
            let i = (self.rng.next() % v.rewards.len() as u64) as usize;
            let want = self
                .want
                .get_or_insert_with(|| v.rewards[i].0.clone())
                .clone();
            if let Some((_, at)) = v.rewards.iter().find(|(n, _)| *n == want) {
                toward(&mut held, *at, v.hero);
            }
        } else if let (false, Some(a)) = (self.cleared || self.took.is_some(), v.arena) {
            toward(&mut held, a, v.hero);
        } else if let Some(x) = self.next_goal(v) {
            if v.click {
                return self.click(x);
            }
            // У сундука с ключом или находкой «Места»: «взять», раз в треть секунды.
            let by_hand = v.chests.iter().any(|c| dist(*c, x) < 1e-6)
                || v.items.iter().any(|(c, h)| *h && dist(*c, x) < 1e-6);
            if by_hand && dist(x, v.hero) < 0.2 && self.cool == 0 {
                pressed.push(Action::Grab);
                self.cool = 20;
            }
            // Сверху: сначала на высоту выхода, потом к нему (двери на середине стен).
            // Сбоку высоту берут прыжком по пути — сразу к выходу.
            if !v.side && (x[1] - v.hero[1]).abs() > 0.06 {
                toward(&mut held, [v.hero[0], x[1]], v.hero);
            } else {
                toward(&mut held, x, v.hero);
            }
        }
        if v.side {
            self.platform(v, &mut held, &mut pressed);
        }
        InputFrame::new(&held, &pressed)
    }

    /// Герой по щелчку (Жн.14): щелчок по цели — путь герой найдёт сам. Щёлкает снова,
    /// когда цель сменилась или прошло две секунды (путь мог прерваться).
    fn click(&mut self, at: [f64; 2]) -> InputFrame {
        let again = match self.clicked {
            Some((was, n)) => dist(was, at) > 0.05 || n >= 120,
            None => true,
        };
        if again {
            self.clicked = Some((at, 0));
            return InputFrame::new(&[], &[Action::Attack]).with_aim(at, &[]);
        }
        if let Some((_, n)) = &mut self.clicked {
            *n += 1;
        }
        InputFrame::new(&[], &[]).with_aim(at, &[])
    }

    /// Куда идти, когда врагов и наград нет (Жн.20): есть закрытая запертая дверь — без
    /// ключа к ближайшему ключу, с ключом к двери; иначе к выходу.
    fn next_goal(&mut self, v: &View) -> Option<[f64; 2]> {
        let start = *self.start.get_or_insert(v.hero);
        let nearest = |list: &[[f64; 2]]| {
            list.iter()
                .min_by(|a, b| dist(**a, v.hero).total_cmp(&dist(**b, v.hero)))
                .copied()
        };
        if !v.locks.is_empty() {
            let goal = if v.keys_held == 0 {
                nearest(&v.keys).or_else(|| nearest(&v.chests))
            } else {
                nearest(&v.locks)
            };
            if goal.is_some() {
                return goal;
            }
        }
        if self.collect
            && let Some((at, _)) = v
                .items
                .iter()
                .min_by(|a, b| dist(a.0, v.hero).total_cmp(&dist(b.0, v.hero)))
        {
            return Some(*at);
        }
        let wanted = self.exit.as_deref();
        v.exits
            .iter()
            .find(|(n, _)| Some(n.as_str()) == wanted)
            .or_else(|| v.exits.iter().find(|(n, _)| n == "выход"))
            .or_else(|| {
                v.exits
                    .iter()
                    .max_by(|a, b| dist(a.1, start).total_cmp(&dist(b.1, start)))
            })
            .map(|(_, at)| *at)
    }

    /// Платформер (Жн.20): «вверх» и «вниз» не ходят — бот прыгает, когда упёрся
    /// (идёт, а с места не сдвинулся) или цель заметно выше и уже рядом по ходу.
    fn platform(&mut self, v: &View, held: &mut Vec<Action>, pressed: &mut Vec<Action>) {
        let up = held.contains(&Action::Up);
        held.retain(|a| !matches!(a, Action::Up | Action::Down));
        let walking = held.contains(&Action::Left) || held.contains(&Action::Right);
        let moved = (v.hero[0] - self.last_x).abs() > 0.002;
        self.last_x = v.hero[0];
        self.stuck = if walking && !moved && v.on_ground {
            self.stuck + 1
        } else {
            0
        };
        if self.jump > 0 {
            self.jump -= 1;
            held.push(Action::Jump);
        } else if v.on_ground && (self.stuck > 4 || (up && !walking)) {
            // Прыжок во всю высоту: держать, пока не кончится.
            self.jump = 18;
            self.stuck = 0;
            pressed.push(Action::Jump);
            held.push(Action::Jump);
        }
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Один забег бота со своим зерном: итог и запись (`scene` — имя уровня для записи).
pub fn run(
    file: &SceneFile,
    scene: &str,
    seed: u64,
    seconds: f64,
) -> Result<(Run, ReplayFile), String> {
    let mut world = SceneWorld::new(file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())?;
    let step = STEP.as_secs_f64();
    world.update_at(0.0);
    let mut rec = Recorder::new(0.0);
    let mut bot = Bot::new(seed);
    let mut steps = 0u64;
    let limit = (seconds / step) as u64;
    let mut passed = false;
    for i in 1..=limit {
        let Some(input) = bot.think(&mut world) else {
            return Err("в уровне нет героя".into());
        };
        world.set_input(input);
        world.set_pointer(Pointer::default());
        rec.step(input, Pointer::default());
        world.update_at(i as f64 * step);
        rec.observe(&mut world);
        steps = i;
        if world.travel().is_some() {
            passed = true;
            break;
        }
    }
    let hp = look(&mut world).map_or(0, |v| v.hp);
    let replay = rec.finish(scene, &mut world)?;
    Ok((
        Run {
            seed,
            passed,
            seconds: steps as f64 * step,
            deaths: bot.deaths,
            hp,
            reward: bot.took,
        },
        replay,
    ))
}

/// Путь бота по уровням проекта (Жн.20): какие уровни прошёл и дошёл ли до финиша.
#[derive(Clone, Debug, PartialEq)]
pub struct Journey {
    pub levels: Vec<String>,
    pub finished: bool,
    pub seconds: f64,
}

/// Бот идёт по уровням проекта `project` с уровня `first` (путь от папки проекта):
/// память игры одна на все уровни, выход выбирает [`crate::passage::next_exit`] —
/// за ключом в другой уровень и назад к двери. Не больше `max` переходов и `seconds`
/// секунд на уровень.
pub fn journey(
    project: &std::path::Path,
    first: &str,
    seed: u64,
    seconds: f64,
    max: usize,
) -> Result<Journey, String> {
    let step = STEP.as_secs_f64();
    let mut level = first.to_owned();
    let mut point: Option<String> = None;
    let mut out = Journey {
        levels: Vec::new(),
        finished: false,
        seconds: 0.0,
    };
    let mut old: Option<SceneWorld> = None;
    let planner = crate::passage::Planner::new(project);
    for k in 0..max {
        let mut file = read_scene(&project.join(&level))?;
        // Бот пути свой: бот уровня (`autoplay`) ему не мешает.
        file.autoplay = None;
        let mut world =
            SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
                .map_err(|e| e.to_string())?;
        if let Some(o) = &old {
            world.keep_progress_from(o);
        }
        if let Some(p) = &point {
            world.arrive(p);
        }
        world.update_at(0.0);
        out.levels.push(level.clone());
        let mut bot = Bot::new(seed.wrapping_add(k as u64)).on_journey(None);
        let mut replan = 0u32;
        let mut travel = None;
        for i in 1..=(seconds / step) as u64 {
            // Выход — заново раз в секунду: находки уровня меняют путь.
            if replan == 0 {
                let progress = world.progress();
                let hero = look(&mut world).map_or([0.0; 2], |v| v.hero);
                let have = |key: &str| reyvec_script::lock_progress(&progress).number(key);
                bot.exit = planner.next_exit(&level, hero, &have);
                replan = 60;
            }
            replan -= 1;
            let Some(input) = bot.think(&mut world) else {
                return Err(format!("в уровне {level} нет героя"));
            };
            world.set_input(input);
            world.set_pointer(Pointer::default());
            world.update_at(i as f64 * step);
            out.seconds += step;
            if let Some(t) = world.travel() {
                travel = Some(t);
                break;
            }
        }
        let Some(t) = travel else {
            return Ok(out);
        };
        if t.level.is_empty() {
            out.finished = true;
            return Ok(out);
        }
        level.clone_from(&t.level);
        point = Some(t.point.clone());
        old = Some(world);
    }
    Ok(out)
}

/// Забеги с зёрнами `1..=n` на всех ядрах; итоги по порядку зёрен.
pub fn many(file: &SceneFile, scene: &str, n: u64, seconds: f64) -> Result<Vec<Run>, String> {
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()) as u64;
    let threads = threads.clamp(1, n.max(1));
    let mut all: Vec<Result<Run, String>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads)
            .map(|t| {
                // Забеги молчат: тысяча «Выход: на уровень…» в журнале ничего не скажет.
                s.spawn(move || {
                    tracing::subscriber::with_default(
                        tracing::subscriber::NoSubscriber::default(),
                        || {
                            (1..=n)
                                .filter(|seed| seed % threads == t)
                                .map(|seed| run(file, scene, seed, seconds).map(|(r, _)| r))
                                .collect::<Vec<_>>()
                        },
                    )
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_default())
            .collect()
    });
    all.sort_by_key(|r| r.as_ref().map_or(0, |r| r.seed));
    all.into_iter().collect()
}

/// Файл сцены для забегов.
pub fn read_scene(path: &std::path::Path) -> Result<SceneFile, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("не прочитать {}: {e}", path.display()))?;
    SceneFile::parse_in(&text, path.parent())
        .map_err(|e| format!("сцена {} не читается: {e}", path.display()))
}

/// Отчёт по забегам: сколько прошли, среднее время, гибели, награды.
pub fn report(runs: &[Run]) -> String {
    if runs.is_empty() {
        return "забегов нет".into();
    }
    let n = runs.len() as f64;
    let passed: Vec<&Run> = runs.iter().filter(|r| r.passed).collect();
    let mean = |v: &[f64]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    let time = mean(&passed.iter().map(|r| r.seconds).collect::<Vec<_>>());
    let deaths = mean(&runs.iter().map(|r| f64::from(r.deaths)).collect::<Vec<_>>());
    let hp = mean(&passed.iter().map(|r| f64::from(r.hp)).collect::<Vec<_>>());
    let mut rewards: std::collections::BTreeMap<&str, u32> = Default::default();
    for r in runs {
        *rewards
            .entry(r.reward.as_deref().unwrap_or("ничего"))
            .or_default() += 1;
    }
    let rewards: Vec<String> = rewards
        .iter()
        .map(|(k, v)| format!("{k} {:.0}%", f64::from(*v) * 100.0 / n))
        .collect();
    format!(
        "Забегов: {}. Прошли: {} ({:.0}%), в среднем за {:.1} с, здоровья в конце {:.1}. Гибелей на забег: {:.2}. Награды: {}.",
        runs.len(),
        passed.len(),
        passed.len() as f64 * 100.0 / n,
        time,
        hp,
        deaths,
        rewards.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vitrina(name: &str) -> SceneFile {
        let dir = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/scenes/vitrina"
        ));
        read_scene(&dir.join(name)).unwrap()
    }

    fn arena() -> SceneFile {
        vitrina("arena-1.rscene")
    }

    /// Витрина «Автопрохождение»: без единого нажатия игрока уровень с `autoplay`
    /// проходит бот, и мир, собранный дважды, проходит его одинаково.
    #[test]
    fn showcase_autoplay_clears_the_arena_without_input() {
        let file = vitrina("avto-1.rscene");
        let play = || {
            let mut w =
                SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
                    .unwrap();
            let step = STEP.as_secs_f64();
            for i in 0..60 * 60 {
                w.update_at(i as f64 * step);
                if w.travel().is_some() {
                    return Some((i, crate::repeat::world_fingerprint(&mut w)));
                }
            }
            None
        };
        let a = play().expect("бот дошёл до выхода за минуту");
        assert_eq!(play(), Some(a), "тот же забег");
    }

    /// Жн.20: ключ в одном уровне, дверь в другом. Бот в «Двух залах» видит закрытый
    /// финиш, идёт за ключом в комнату, возвращается и выходит.
    #[test]
    fn bot_fetches_a_key_from_another_level() {
        let project =
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        let j = journey(project, "scenes/vitrina/avto-2.rscene", 1, 30.0, 6).unwrap();
        assert!(j.finished, "{j:?}");
        assert_eq!(
            j.levels,
            [
                "scenes/vitrina/avto-2.rscene",
                "scenes/vitrina/avto-3.rscene",
                "scenes/vitrina/avto-2.rscene"
            ]
        );
    }

    /// Жн.20: в платформере бот перепрыгивает уступ на пути к выходу.
    #[test]
    fn bot_jumps_over_a_ledge_in_a_platformer() {
        let file = crate::SceneFile::parse(
            r##"(
    format: "reyvec-scene",
    version: 1,
    title: "уступ",
    nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "уступ", solids: [(at: (0.6, -0.68), size: (0.4, 0.25))]),
        (name: "стена", solids: [(at: (2.0, -0.4), size: (0.2, 0.8)), (at: (-1.6, -0.4), size: (0.2, 0.8))]),
        (name: "герой", at: (-1.0, -0.7), player: (size: (0.1, 0.2), jump: 0.6, jump_time: 0.36),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
        (name: "выход", at: (1.6, -0.6), exit: (finish: true, size: (0.3, 0.4))),
    ],
)"##,
        )
        .unwrap();
        let runs: Vec<Run> = (1..=4)
            .map(|s| run(&file, "уступ", s, 20.0).unwrap().0)
            .collect();
        assert!(runs.iter().all(|r| r.passed), "{}", report(&runs));
    }

    /// Жн.20: дверь к выходу заперта — бот сначала идёт назад за ключом, потом
    /// открывает дверь и выходит. Выход без имени «выход» — дальний от начала.
    #[test]
    fn bot_fetches_the_key_for_a_locked_door() {
        let file = crate::SceneFile::parse(
            r##"(
    format: "reyvec-scene",
    version: 1,
    title: "ключ",
    nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "стена", solids: [(at: (2.2, -0.4), size: (0.2, 0.8)), (at: (-2.2, -0.4), size: (0.2, 0.8))]),
        (name: "герой", at: (-0.6, -0.7), player: (size: (0.1, 0.2), jump: 0.6, jump_time: 0.36),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
        (name: "назад", at: (-1.9, -0.6), exit: (to: "scenes/a.rscene", size: (0.2, 0.4))),
        (name: "ключ", at: (-1.5, -0.7), key: true, touch: (0.1, 0.1),
            shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#ff0")]),
        (name: "решётка", at: (1.0, -0.4), door: (by: (0.0, 1.0), time: 0.3, needs_key: true),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.8), color: "#888", solid: true)]),
        (name: "дальше", at: (1.8, -0.6), exit: (finish: true, size: (0.2, 0.4))),
    ],
)"##,
        )
        .unwrap();
        let runs: Vec<Run> = (1..=4)
            .map(|s| run(&file, "ключ", s, 20.0).unwrap().0)
            .collect();
        assert!(runs.iter().all(|r| r.passed), "{}", report(&runs));
        // Прошёл через «дальше», а не сбежал назад.
        let mut w =
            SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
        let mut bot = Bot::new(1);
        let step = STEP.as_secs_f64();
        for i in 1..=60 * 20 {
            let input = bot.think(&mut w).unwrap();
            w.set_input(input);
            w.update_at(i as f64 * step);
            if w.travel().is_some() {
                break;
            }
        }
        assert!(w.player_body().unwrap().pos[0] > 1.2, "ушёл к «дальше»");
    }

    /// Жн.20: ключ в сундуке у «Места» — бот подходит, берёт его действием «взять» и
    /// открывает запертую дверь.
    #[test]
    fn bot_takes_the_key_from_a_chest() {
        let file = crate::SceneFile::parse(
            r##"(
    format: "reyvec-scene",
    version: 1,
    title: "сундук",
    nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (8.0, 0.2))]),
        (name: "стена", solids: [(at: (2.2, -0.4), size: (0.2, 0.8)), (at: (-2.2, -0.4), size: (0.2, 0.8))]),
        (name: "герой", at: (-0.6, -0.7), player: (size: (0.1, 0.2), jump: 0.6, jump_time: 0.36),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
        (name: "сундук", at: (-1.5, -0.72), key: true, touch: (0.2, 0.16),
            spot: (verb: "открыть", stays: true),
            shapes: [Rect(at: (0.0, 0.0), size: (0.2, 0.16), color: "#a60")]),
        (name: "решётка", at: (1.0, -0.4), door: (by: (0.0, 1.0), time: 0.3, needs_key: true),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.8), color: "#888", solid: true)]),
        (name: "дальше", at: (1.8, -0.6), exit: (finish: true, size: (0.2, 0.4))),
    ],
)"##,
        )
        .unwrap();
        let runs: Vec<Run> = (1..=3)
            .map(|s| run(&file, "сундук", s, 20.0).unwrap().0)
            .collect();
        assert!(runs.iter().all(|r| r.passed), "{}", report(&runs));
    }

    /// Жн.20: у героя по щелчку бот щёлкает по цели («Тропа по щелчку»), выход без имени
    /// «выход» находит сам («Подземные ходы»).
    #[test]
    fn bot_clicks_its_way_and_finds_unnamed_exits() {
        for name in ["tropa-1.rscene", "hody-1.rscene"] {
            let file = vitrina(name);
            let runs: Vec<Run> = (1..=2)
                .map(|s| run(&file, name, s, 30.0).unwrap().0)
                .collect();
            assert!(runs.iter().all(|r| r.passed), "{name}: {}", report(&runs));
        }
    }

    /// Жн.20: бот проходит арену почти всегда, один забег повторяется до бита, а запись
    /// забега проигрывается с тем же итогом.
    #[test]
    fn bots_clear_the_arena_and_runs_repeat() {
        let file = arena();
        let scene = "scenes/vitrina/arena-1.rscene";
        let runs: Vec<Run> = (1..=8)
            .map(|s| run(&file, scene, s, 90.0).unwrap().0)
            .collect();
        let text = report(&runs);
        let passed = runs.iter().filter(|r| r.passed).count();
        assert!(passed >= 6, "{text}");
        assert!(runs.iter().any(|r| r.reward.is_some()), "{text}");
        let (a, replay) = run(&file, scene, 3, 90.0).unwrap();
        assert_eq!(a, runs[2], "тот же забег");
        let played = crate::replay::play(&replay, &file).unwrap();
        assert!(played.passed(), "{:?}", played.problems);
    }
}
