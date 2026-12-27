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
    /// С какой привычкой играл бот (Пв.2).
    pub habit: Habit,
    /// Где дольше всего стоял на месте без врагов рядом (3 с и больше) и сколько секунд:
    /// так видно, где уровень держит героя (дверь не открылась, яма без выхода).
    pub stuck: Option<([f64; 2], f64)>,
    /// Сколько клеток по полметра обошёл: исследователь обходит больше.
    pub cells: usize,
    /// С каким оружием из таблицы предметов начал (Пв.3), если дали.
    pub weapon: Option<String>,
}

/// Привычка бота (Пв.2): как он играет. Один уровень разные игроки проходят по-разному —
/// пять привычек ловят разные ошибки уровня.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum Habit {
    /// Как раньше: бьёт врагов, берёт награду, идёт к выходу.
    #[default]
    Usual,
    /// Агрессор: лезет в драку вплотную и бьёт чаще, не увёртывается.
    Fighter,
    /// Исследователь: сначала бродит по уровню и заходит ко всем находкам, потом к выходу.
    Explorer,
    /// Собиратель: собирает всё, что берётся, и держится от врагов подальше.
    Collector,
    /// Спидраннер: прямо к выходу, награды не берёт, дерётся, только если враг на пути,
    /// часто делает рывок.
    Speedrunner,
    /// Ломатель: идёт не по порядку — то мечется и прыгает в стены, то бежит к выходу
    /// без ключа. Ищет, где уровень можно сломать.
    Breaker,
}

impl Habit {
    /// Все привычки по порядку.
    pub const ALL: [Habit; 6] = [
        Habit::Usual,
        Habit::Fighter,
        Habit::Explorer,
        Habit::Collector,
        Habit::Speedrunner,
        Habit::Breaker,
    ];

    /// Имя по-русски (так его пишут в консоли и в `--bots`).
    pub fn name(self) -> &'static str {
        match self {
            Habit::Usual => "обычный",
            Habit::Fighter => "агрессор",
            Habit::Explorer => "исследователь",
            Habit::Collector => "собиратель",
            Habit::Speedrunner => "спидраннер",
            Habit::Breaker => "ломатель",
        }
    }

    /// Привычка по имени (по-русски или по-английски, без учёта регистра).
    pub fn parse(text: &str) -> Option<Habit> {
        let t = text.to_lowercase();
        let eng = [
            "usual",
            "fighter",
            "explorer",
            "collector",
            "speedrunner",
            "breaker",
        ];
        Habit::ALL
            .iter()
            .zip(eng)
            .find(|(h, e)| t == h.name() || t == *e)
            .map(|(h, _)| *h)
    }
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
#[derive(Clone)]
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
    /// Оружие стреляет (лук, Жн.16): бот держится поодаль.
    ranged: bool,
}

fn look(world: &mut SceneWorld) -> Option<View> {
    let w = world.world_mut();
    let mut q = w.query::<&Player>();
    let p = q.iter(w).max_by_key(|p| p.controlled)?;
    let (hero, hp) = (p.body.pos, p.health.hp);
    let (side, on_ground) = (p.view == crate::HeroView::Side, p.body.on_ground);
    let ranged = p.shot > 0.0;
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
        ranged,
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
    /// Привычка (Пв.2) и что ей нужно помнить.
    habit: Habit,
    /// Ломатель: сколько ещё шагов метаться и что держать; исследователь: куда бредёт
    /// и сколько ещё шагов.
    chaos: u32,
    chaos_held: Vec<Action>,
    wander: Option<[f64; 2]>,
    /// Исследователь: у каких находок уже был.
    toured: Vec<[f64; 2]>,
    /// Шаги с начала забега.
    steps: u32,
    /// Клетки по полметра, где был герой.
    visited: std::collections::HashSet<(i64, i64)>,
    /// Где стоит и сколько шагов (без врагов на виду); самое долгое такое место.
    anchor: Option<([f64; 2], u32)>,
    worst: Option<([f64; 2], u32)>,
    /// Где был полторы секунды назад; не сдвинулся с тех пор — дорога закрыта, и
    /// спидраннер с собирателем дерутся, как все.
    check: ([f64; 2], u32),
    blocked: bool,
    /// Сколько шагов стоит у награды, а она не берётся (сердце при полном здоровье).
    want_steps: u32,
    /// Находки, к которым не пройти (упёрся по дороге): больше к ним не идёт.
    skip: Vec<[f64; 2]>,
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
            habit: Habit::Usual,
            chaos: 0,
            chaos_held: Vec::new(),
            wander: None,
            toured: Vec::new(),
            steps: 0,
            visited: Default::default(),
            anchor: None,
            worst: None,
            check: ([f64::NAN; 2], 0),
            blocked: false,
            want_steps: 0,
            skip: Vec::new(),
        }
    }

    /// Бот с привычкой (Пв.2). Собиратель и исследователь собирают находки уровня.
    pub fn with_habit(mut self, habit: Habit) -> Self {
        self.habit = habit;
        if matches!(habit, Habit::Collector | Habit::Explorer) {
            self.collect = true;
        }
        self
    }

    /// Где дольше всего стоял без врагов на виду (от 3 с) и сколько секунд.
    pub fn stuck(&self) -> Option<([f64; 2], f64)> {
        let step = STEP.as_secs_f64();
        let (at, n) = self.worst?;
        (f64::from(n) * step >= 3.0).then_some((at, f64::from(n) * step))
    }

    /// Сколько клеток по полметра обошёл.
    pub fn cells(&self) -> usize {
        self.visited.len()
    }

    /// Запоминает, где герой: клетки и долгие стоянки.
    fn note(&mut self, v: &View) {
        self.steps += 1;
        if self.steps - self.check.1 >= 90 {
            self.blocked = dist(self.check.0, v.hero) < 0.3;
            self.check = (v.hero, self.steps);
        }
        self.visited.insert((
            (v.hero[0] / 0.5).floor() as i64,
            (v.hero[1] / 0.5).floor() as i64,
        ));
        if !v.enemies.is_empty() {
            self.anchor = None;
            return;
        }
        let a = match self.anchor {
            Some((at, n)) if dist(at, v.hero) < 0.3 => (at, n + 1),
            _ => (v.hero, 0),
        };
        self.anchor = Some(a);
        if self.worst.is_none_or(|(_, n)| a.1 > n) {
            self.worst = Some(a);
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
        self.note(&v);
        let habit = self.habit;
        Some(match habit {
            Habit::Breaker => self.breaker(&v),
            Habit::Explorer if self.wander_on(&v) => self.wander_step(&v),
            _ => self.step(&v),
        })
    }

    /// Ломатель (Пв.2): полсекунды — две мечется (случайное направление, прыжки, рывки,
    /// удары), потом столько же идёт к цели, но мимо ключей — сразу к выходу.
    fn breaker(&mut self, v: &View) -> InputFrame {
        if self.chaos == 0 {
            let calm = self.chaos_held.is_empty() && self.rng.unit() < 0.7;
            self.chaos = 30 + (self.rng.next() % 90) as u32;
            self.chaos_held.clear();
            if !calm {
                let dirs = [Action::Left, Action::Right, Action::Up, Action::Down];
                self.chaos_held
                    .push(dirs[(self.rng.next() % dirs.len() as u64) as usize]);
                if self.rng.unit() < 0.5 {
                    self.chaos_held
                        .push(dirs[(self.rng.next() % dirs.len() as u64) as usize]);
                }
            }
        }
        self.chaos -= 1;
        if self.chaos_held.is_empty() {
            // «Спокойный» отрезок: как обычный бот, но запертые двери не замечает.
            let mut blind = v.clone();
            blind.locks.clear();
            blind.keys.clear();
            return self.step(&blind);
        }
        let mut pressed = Vec::new();
        let r = self.rng.unit();
        if r < 0.06 {
            pressed.push(Action::Jump);
        } else if r < 0.09 {
            pressed.push(Action::Dash);
        } else if r < 0.12 {
            pressed.push(Action::Attack);
        } else if r < 0.14 {
            pressed.push(Action::Grab);
        }
        if v.click {
            // Герой по щелчку: щёлкает куда попало, по точке на отрезок.
            if self.wander.is_none() || self.chaos == 0 {
                let a = self.rng.unit() * std::f64::consts::TAU;
                self.wander = Some([v.hero[0] + 2.0 * a.cos(), v.hero[1] + 2.0 * a.sin()]);
                self.clicked = None;
            }
            return self.click(self.wander.unwrap_or(v.hero));
        }
        let mut held = self.chaos_held.clone();
        if pressed.contains(&Action::Jump) {
            held.push(Action::Jump);
        }
        InputFrame::new(&held, &pressed)
    }

    /// Исследователь бродит, пока есть куда: врагов нет, находки и ключи, у которых не
    /// был, или первые 10 секунд — случайные точки вокруг.
    fn wander_on(&mut self, v: &View) -> bool {
        if !v.enemies.is_empty() {
            return false;
        }
        for p in v
            .items
            .iter()
            .map(|(p, _)| *p)
            .chain(v.keys.iter().copied())
        {
            if dist(p, v.hero) < 0.25 && !self.toured.iter().any(|t| dist(*t, p) < 0.1) {
                self.toured.push(p);
            }
        }
        if let Some(w) = self.wander
            && (dist(w, v.hero) < 0.2 || self.chaos == 0)
        {
            self.wander = None;
        }
        if self.wander.is_none() {
            let unseen = v
                .items
                .iter()
                .map(|(p, _)| *p)
                .chain(v.keys.iter().copied())
                .chain(v.chests.iter().copied())
                .find(|p| !self.toured.iter().any(|t| dist(*t, *p) < 0.1));
            self.wander = unseen.or_else(|| {
                (self.steps < 600).then(|| {
                    let a = self.rng.unit() * std::f64::consts::TAU;
                    let r = 1.0 + self.rng.unit() * 2.0;
                    [v.hero[0] + r * a.cos(), v.hero[1] + r * a.sin()]
                })
            });
            self.chaos = 150;
            // Находку, к которой пошёл, второй раз не выбирает: дошёл или нет за
            // две с половиной секунды.
            if let Some(u) = unseen {
                self.toured.push(u);
            }
        }
        self.chaos = self.chaos.saturating_sub(1);
        self.wander.is_some()
    }

    fn wander_step(&mut self, v: &View) -> InputFrame {
        let Some(w) = self.wander else {
            return self.step(v);
        };
        let mut held = Vec::new();
        let mut pressed = Vec::new();
        let d = [w[0] - v.hero[0], w[1] - v.hero[1]];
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
        if dist(w, v.hero) < 0.2 && self.cool == 0 {
            pressed.push(Action::Grab);
            self.cool = 20;
        }
        self.cool = self.cool.saturating_sub(1);
        if v.side {
            self.platform(v, &mut held, &mut pressed);
        }
        if v.click {
            return self.click(w);
        }
        InputFrame::new(&held, &pressed)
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
            .copied()
            // Спидраннер дерётся, только если враг на пути; собиратель — если тот рядом.
            .filter(|e| match self.habit {
                _ if self.blocked => true,
                Habit::Speedrunner => dist(*e, v.hero) < 0.35,
                Habit::Collector => dist(*e, v.hero) < 0.6,
                _ => true,
            });
        let fighter = self.habit == Habit::Fighter;
        if self.habit == Habit::Speedrunner && !v.rewards.is_empty() {
            // Награды видны — арена пройдена, хоть он их и не берёт.
            self.cleared = true;
        }
        if let Some(e) = nearest {
            let d = dist(e, v.hero);
            // Подходит, но не вплотную: удар длиннее касания. Агрессор — вплотную, с луком —
            // на выстрел.
            let (close, reach) = match (v.ranged, fighter) {
                (true, _) => (1.2, 2.5),
                (false, true) => (0.18, 0.42),
                (false, false) => (0.28, 0.42),
            };
            if d > close {
                toward(&mut held, e, v.hero);
            } else if !fighter && self.rng.unit() < 0.3 {
                // Отходит вбок, чтобы не стоять под ударом.
                let side = [
                    v.hero[0] - (e[1] - v.hero[1]),
                    v.hero[1] + (e[0] - v.hero[0]),
                ];
                toward(&mut held, side, v.hero);
            }
            if d < reach && self.cool == 0 {
                pressed.push(Action::Attack);
                self.cool = if fighter {
                    4 + (self.rng.unit() * 6.0) as u32
                } else {
                    10 + (self.rng.unit() * 10.0) as u32
                };
            }
            if !fighter && v.hp <= 2 && d < 0.3 && self.rng.unit() < 0.05 {
                pressed.push(Action::Dash);
            }
        } else if let Some(want) = self.want.clone().filter(|w| {
            self.habit != Habit::Speedrunner
                && self.took.is_none()
                && !v.rewards.iter().any(|(n, _)| n == w)
        }) {
            // Хотел эту награду, и её больше нет: взял.
            self.took = Some(want);
        } else if self.habit != Habit::Speedrunner && !v.rewards.is_empty() && self.took.is_none() {
            self.cleared = true;
            let i = (self.rng.next() % v.rewards.len() as u64) as usize;
            let want = self
                .want
                .get_or_insert_with(|| v.rewards[i].0.clone())
                .clone();
            if let Some((_, at)) = v.rewards.iter().find(|(n, _)| *n == want) {
                toward(&mut held, *at, v.hero);
                // Стоит у награды, а она не берётся (сердце при полном здоровье) — за
                // соседней.
                self.want_steps = if dist(*at, v.hero) < 0.15 {
                    self.want_steps + 1
                } else {
                    0
                };
                if self.want_steps > 120 {
                    let k = v.rewards.iter().position(|(n, _)| *n == want).unwrap_or(0);
                    self.want = Some(v.rewards[(k + 1) % v.rewards.len()].0.clone());
                    self.want_steps = 0;
                }
            }
        } else if let (false, Some(a)) = (self.cleared || self.took.is_some(), v.arena) {
            toward(&mut held, a, v.hero);
        } else if let Some(x) = self.next_goal(v) {
            if self.blocked
                && self.habit != Habit::Usual
                && v.items.iter().any(|(c, _)| dist(*c, x) < 1e-6)
            {
                // Упёрся по дороге к находке — к ней не пройти, следующая.
                self.skip.push(x);
                self.blocked = false;
            }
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
        if self.habit == Habit::Speedrunner
            && self.chaos == 0
            && (held.contains(&Action::Left) || held.contains(&Action::Right))
        {
            // Рывок раз в секунду, пока бежит.
            pressed.push(Action::Dash);
            self.chaos = 60;
        }
        if self.habit == Habit::Speedrunner {
            self.chaos = self.chaos.saturating_sub(1);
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
                .filter(|(c, _)| !self.skip.iter().any(|s| dist(*s, *c) < 1e-6))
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
    run_habit(file, scene, seed, seconds, Habit::Usual)
}

/// Один забег бота с привычкой `habit` (Пв.2).
pub fn run_habit(
    file: &SceneFile,
    scene: &str,
    seed: u64,
    seconds: f64,
    habit: Habit,
) -> Result<(Run, ReplayFile), String> {
    run_armed(file, scene, seed, seconds, habit, None)
}

/// Один забег бота, герой с начала уровня с оружием `weapon` — строкой таблицы
/// предметов (Пв.3), как `player.weapon` в файле.
pub fn run_armed(
    file: &SceneFile,
    scene: &str,
    seed: u64,
    seconds: f64,
    habit: Habit,
    weapon: Option<&str>,
) -> Result<(Run, ReplayFile), String> {
    let mut file = file.clone();
    if let Some(w) = weapon {
        for n in &mut file.nodes {
            if let Some(p) = n.player.as_mut() {
                p.weapon = Some(w.to_owned());
            }
        }
    }
    let file = &file;
    let mut world = SceneWorld::new(file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())?;
    let step = STEP.as_secs_f64();
    world.update_at(0.0);
    let mut rec = Recorder::new(0.0);
    let mut bot = Bot::new(seed).with_habit(habit);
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
            habit,
            stuck: bot.stuck(),
            cells: bot.cells(),
            weapon: weapon.map(str::to_owned),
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
    many_habit(file, scene, n, seconds, Habit::Usual)
}

/// Забеги бота с привычкой `habit` (Пв.2), зёрна `1..=n` на всех ядрах.
pub fn many_habit(
    file: &SceneFile,
    scene: &str,
    n: u64,
    seconds: f64,
    habit: Habit,
) -> Result<Vec<Run>, String> {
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
                                .map(|seed| {
                                    run_habit(file, scene, seed, seconds, habit).map(|(r, _)| r)
                                })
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

/// Лаборатория баланса (Пв.3): каждое оружие таблицы предметов по `n` забегов (зёрна
/// `1..=n`, все ядра), герой с ним с начала уровня. Оружия нет — пусто.
pub fn balance(
    file: &SceneFile,
    scene: &str,
    n: u64,
    seconds: f64,
) -> Result<Vec<(String, Vec<Run>)>, String> {
    let world = SceneWorld::new(file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())?;
    let weapons = world.weapons();
    drop(world);
    let threads = std::thread::available_parallelism().map_or(4, |c| c.get()) as u64;
    let jobs: Vec<(usize, u64)> = (0..weapons.len())
        .flat_map(|w| (1..=n).map(move |s| (w, s)))
        .collect();
    let threads = threads.clamp(1, jobs.len().max(1) as u64) as usize;
    let mut all: Vec<(usize, Result<Run, String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (jobs, weapons) = (&jobs, &weapons);
                s.spawn(move || {
                    tracing::subscriber::with_default(
                        tracing::subscriber::NoSubscriber::default(),
                        || {
                            jobs.iter()
                                .skip(t)
                                .step_by(threads)
                                .map(|&(w, seed)| {
                                    let id = weapons[w].0.as_str();
                                    let r = run_armed(
                                        file,
                                        scene,
                                        seed,
                                        seconds,
                                        Habit::Usual,
                                        Some(id),
                                    )
                                    .map(|(r, _)| r);
                                    (w, r)
                                })
                                .collect::<Vec<_>>()
                        },
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    all.sort_by_key(|(w, r)| (*w, r.as_ref().map_or(0, |r| r.seed)));
    let mut out: Vec<(String, Vec<Run>)> = weapons
        .iter()
        .map(|(_, name)| (name.clone(), Vec::new()))
        .collect();
    for (w, r) in all {
        out[w].1.push(r?);
    }
    Ok(out)
}

/// Отчёт лаборатории баланса (Пв.3): строка на оружие — сколько прошли, за сколько,
/// гибели, здоровье в конце; внизу — какое лучше всех и какое хуже, и большой ли разрыв.
pub fn balance_report(groups: &[(String, Vec<Run>)]) -> String {
    let mut lines = Vec::new();
    let mut score: Vec<(&str, f64)> = Vec::new();
    for (name, runs) in groups {
        if runs.is_empty() {
            continue;
        }
        let n = runs.len() as f64;
        let passed: Vec<&Run> = runs.iter().filter(|r| r.passed).collect();
        let share = passed.len() as f64 * 100.0 / n;
        let mean = |v: Vec<f64>| {
            if v.is_empty() {
                0.0
            } else {
                v.iter().sum::<f64>() / v.len() as f64
            }
        };
        let time = mean(passed.iter().map(|r| r.seconds).collect());
        let hp = mean(passed.iter().map(|r| f64::from(r.hp)).collect());
        let deaths = mean(runs.iter().map(|r| f64::from(r.deaths)).collect());
        lines.push(format!(
            "{name}: прошли {share:.0} %, в среднем за {time:.1} с, гибелей {deaths:.2}, здоровья в конце {hp:.1}"
        ));
        // Лучше — кто чаще проходит, потом кто быстрее и с большим здоровьем.
        score.push((name, share * 1000.0 - time * 10.0 + hp - deaths * 50.0));
    }
    if score.len() >= 2 {
        score.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (best, worst) = (score[0].0, score[score.len() - 1].0);
        let share = |name: &str| {
            groups
                .iter()
                .find(|(n, _)| n == name)
                .map_or(0.0, |(_, r)| {
                    r.iter().filter(|r| r.passed).count() as f64 * 100.0 / r.len().max(1) as f64
                })
        };
        let deaths = |name: &str| {
            groups
                .iter()
                .find(|(n, _)| n == name)
                .map_or(0.0, |(_, r)| {
                    r.iter().map(|r| f64::from(r.deaths)).sum::<f64>() / r.len().max(1) as f64
                })
        };
        let gap = share(best) - share(worst);
        lines.push(format!("Лучше всех — {best}, хуже всех — {worst}."));
        if gap >= 40.0 {
            lines.push(format!(
                "Разрыв большой: {best} проходит на {gap:.0} % чаще. Стоит поправить урон или длину удара в таблице «Предметы»."
            ));
        } else if deaths(worst) - deaths(best) >= 0.25 {
            lines.push(format!(
                "Проходят все, но с оружием «{worst}» герой гибнет заметно чаще: {:.2} раза за забег против {:.2}.",
                deaths(worst),
                deaths(best)
            ));
        }
    }
    lines.join("\n")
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

/// Отчёт по привычкам (Пв.2): строка на привычку — сколько прошли, за сколько, гибели,
/// сколько обошёл, и где дольше всех стоял на месте (с зерном, чтобы посмотреть).
pub fn habits_report(groups: &[(Habit, Vec<Run>)]) -> String {
    let mut out = Vec::new();
    for (habit, runs) in groups {
        if runs.is_empty() {
            continue;
        }
        let n = runs.len();
        let passed: Vec<&Run> = runs.iter().filter(|r| r.passed).collect();
        let time = if passed.is_empty() {
            0.0
        } else {
            passed.iter().map(|r| r.seconds).sum::<f64>() / passed.len() as f64
        };
        let deaths = runs.iter().map(|r| f64::from(r.deaths)).sum::<f64>() / n as f64;
        let cells = runs.iter().map(|r| r.cells).sum::<usize>() as f64 / n as f64;
        let mut line = format!(
            "{}: прошли {} из {n}, в среднем за {:.1} с, гибелей {:.2}, клеток обошёл {:.0}",
            habit.name(),
            passed.len(),
            time,
            deaths,
            cells
        );
        let stuck: Vec<&Run> = runs.iter().filter(|r| r.stuck.is_some()).collect();
        if let Some(w) = stuck.iter().max_by(|a, b| {
            let t = |r: &Run| r.stuck.map_or(0.0, |s| s.1);
            t(a).total_cmp(&t(b))
        }) && let Some((at, secs)) = w.stuck
        {
            line.push_str(&format!(
                "; застревал в {} {}, дольше всех зерно {} — {:.0} с у ({:.1}, {:.1})",
                stuck.len(),
                if stuck.len() % 10 == 1 && stuck.len() % 100 != 11 {
                    "забеге"
                } else {
                    "забегах"
                },
                w.seed,
                secs,
                at[0],
                at[1]
            ));
        }
        out.push(line + ".");
    }
    out.join("\n")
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

#[cfg(test)]
mod habit_tests {
    use super::*;

    fn vitrina(name: &str) -> SceneFile {
        let dir = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../games/demo/scenes/vitrina"
        ));
        read_scene(&dir.join(name)).unwrap()
    }

    /// Пв.3: на арене бот проходит с каждым оружием таблицы «Предметы»; отчёт называет
    /// лучшее и худшее.
    #[test]
    fn the_balance_lab_tries_every_weapon() {
        let file = vitrina("arena-1.rscene");
        let groups = balance(&file, "arena", 1, 40.0).unwrap();
        let names: Vec<&str> = groups.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Лук", "Меч", "Палка", "Топор"]);
        for (name, runs) in &groups {
            assert_eq!(runs.len(), 1);
            assert!(runs[0].passed, "{name}: {:?}", runs[0]);
            assert!(runs[0].weapon.is_some());
        }
        let text = balance_report(&groups);
        assert!(text.starts_with("Лук: прошли 100 %"), "{text}");
        assert!(text.contains("Лучше всех — "), "{text}");
    }

    #[test]
    fn habits_have_russian_names() {
        for h in Habit::ALL {
            assert_eq!(Habit::parse(h.name()), Some(h));
        }
        assert_eq!(Habit::parse("Ломатель"), Some(Habit::Breaker));
        assert_eq!(Habit::parse("speedrunner"), Some(Habit::Speedrunner));
        assert_eq!(Habit::parse("лентяй"), None);
    }

    /// Пв.2: арену проходят все привычки, кроме ломателя, и каждая по-своему:
    /// спидраннер награду не берёт, исследователь обходит больше клеток.
    #[test]
    fn every_habit_but_the_breaker_clears_the_arena() {
        let file = vitrina("arena-1.rscene");
        let run = |h| run_habit(&file, "arena", 1, 60.0, h).unwrap().0;
        let usual = run(Habit::Usual);
        for h in [Habit::Fighter, Habit::Collector, Habit::Speedrunner] {
            let r = run(h);
            assert!(r.passed, "{}: {r:?}", h.name());
        }
        let fast = run(Habit::Speedrunner);
        assert_eq!(fast.reward, None, "спидраннер мимо наград");
        let explorer = run(Habit::Explorer);
        assert!(explorer.passed, "{explorer:?}");
        assert!(explorer.cells > usual.cells, "{explorer:?} / {usual:?}");
        assert!(usual.passed && usual.reward.is_some(), "{usual:?}");
    }

    /// Пв.2: где бот стоит на месте без врагов, отчёт говорит — с зерном и точкой.
    #[test]
    fn the_report_tells_where_the_bot_got_stuck() {
        let file = vitrina("kladovaya-1.rscene");
        let runs = many_habit(&file, "kladovaya", 2, 20.0, Habit::Usual).unwrap();
        let stuck = runs[0].stuck.expect("стоял у стены кладовой");
        assert!(stuck.1 >= 3.0, "{stuck:?}");
        let text = habits_report(&[(Habit::Usual, runs)]);
        assert!(text.starts_with("обычный: прошли 0 из 2"), "{text}");
        assert!(
            text.contains("застревал в 2 забегах, дольше всех зерно"),
            "{text}"
        );
    }

    /// Пв.2: команда консоли «бот агрессор» — героя ведёт бот без нажатий игрока;
    /// «бот выкл» — снова игрок.
    #[test]
    fn the_console_bot_drives_the_hero() {
        let file = vitrina("arena-1.rscene");
        let mut w =
            SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
        let step = STEP.as_secs_f64();
        w.update_at(0.0);
        let at = |w: &mut SceneWorld| look(w).unwrap().hero;
        let start = at(&mut w);
        let text = w
            .debug(&crate::DebugCommand::Bot(Some((Habit::Fighter, 3))))
            .unwrap();
        assert!(text.contains("агрессор"), "{text}");
        for i in 1..=120 {
            w.update_at(i as f64 * step);
        }
        let moved = at(&mut w);
        assert!(dist(start, moved) > 0.5, "{start:?} → {moved:?}");
        w.debug(&crate::DebugCommand::Bot(None)).unwrap();
        for i in 121..=180 {
            w.update_at(i as f64 * step);
        }
        let still = at(&mut w);
        for i in 181..=240 {
            w.update_at(i as f64 * step);
        }
        assert!(dist(still, at(&mut w)) < 0.05, "без бота герой стоит");
        assert!(w.debug(&crate::DebugCommand::Bot(None)).is_err());
    }
}
