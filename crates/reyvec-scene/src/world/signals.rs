//! События и сигналы (9.9, решение 0025): кнопки, двери, таймеры и провода между
//! предметами — без строчки кода.
//!
//! Каждый шаг система [`signals`] смотрит, что случилось с предметами: кнопку нажали или
//! отпустили, героя коснулись, герой вошёл в зону или вышел, врага разбили, таймер
//! сработал. Провода предмета (`wires` в файле сцены) превращают сигнал в действие с
//! другим предметом: открыть, закрыть или переключить дверь, показать или спрятать
//! предмет. С задержкой `after` действие ждёт в очереди.
//!
//! Готовые детали 9.11: платформа по пути ([`Mover`], едет в [`travel`] до шага героя),
//! контрольная точка ([`Checkpoint`]) и счётчик-замок ([`Counter`]).
//!
//! Имена и метки проводов находятся один раз, при сборке мира ([`resolve`]): ошибка в
//! имени — ошибка файла сцены, а не тихо молчащий провод.

use std::collections::{HashMap, VecDeque};

use super::props::{area_in, touch_box};
use super::*;
use crate::bridge::Mailbox;
use crate::{ButtonMode, Signal, StoryLinkDesc, WireAction, WireDesc};
use reyvec_script::{StoryHost, lock_story};

/// Кнопка: плита или переключатель (`button` в файле).
#[derive(Component, Clone, Copy, Debug)]
pub struct Button {
    pub half: [f64; 2],
    pub mode: ButtonMode,
    pub pressed: bool,
    /// Место из файла: нажатая плита проседает от него, переключатель отражается.
    pub(super) base: Placement,
}

/// Насколько проседает нажатая плита (доля её высоты).
const PLATE_SINK: f64 = 0.6;
/// Плиту давят и чуть сверху: стоящий на твёрдой плите герой её касается.
const PLATE_REACH: f64 = 0.01;

impl Button {
    /// Прямоугольник кнопки в мире — на месте из файла, без проседания.
    pub(super) fn area(&self, g: &GlobalPlacement, place: &Placement) -> Aabb {
        let a = area_in(g, [0.0, 0.0], self.half);
        let dy = (self.base.at[1] - place.at[1]) * g.scale;
        Aabb {
            min: [a.min[0], a.min[1] + dy],
            max: [a.max[0], a.max[1] + dy + PLATE_REACH],
        }
    }
}

/// Дверь (`door` в файле): `open` — насколько открыта (0…1), `want` — открывается ли.
#[derive(Component, Clone, Copy, Debug)]
pub struct Door {
    pub by: [f64; 2],
    pub time: f64,
    pub open: f64,
    pub want: bool,
    pub(super) base: [f64; 2],
}

impl Door {
    pub(super) fn place(&self) -> [f64; 2] {
        // Плавно трогается и плавно встаёт.
        let k = self.open * self.open * (3.0 - 2.0 * self.open);
        [self.base[0] + self.by[0] * k, self.base[1] + self.by[1] * k]
    }
}

/// Таймер (`timer` в файле): сколько осталось до сигнала.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Timer {
    pub(super) every: f64,
    pub(super) left: f64,
}

/// Платформа по пути (`path` в файле, 9.11): точки в координатах родителя, к какой
/// едет, в какую сторону по списку, сколько ещё стоять.
#[derive(Component, Clone, Debug)]
pub struct Mover {
    pub(super) points: Vec<[f64; 2]>,
    pub(super) speed: f64,
    pub(super) wait: f64,
    pub(super) stops: Vec<f64>,
    pub(super) looped: bool,
    pub run: bool,
    pub(super) next: usize,
    pub(super) back: bool,
    pub(super) pause: f64,
    pub(super) pos: [f64; 2],
    pub(super) time: Option<f64>,
}

impl Mover {
    pub(super) fn of(d: &crate::PathDesc, base: [f64; 2]) -> Self {
        let points: Vec<[f64; 2]> = d
            .points
            .iter()
            .map(|p| [base[0] + p.0, base[1] + p.1])
            .collect();
        Self {
            pos: points[0],
            points,
            speed: d.speed,
            wait: d.wait,
            stops: d.stops.clone(),
            looped: d.looped,
            run: d.run,
            next: 1,
            back: false,
            pause: 0.0,
            time: None,
        }
    }

    /// Шаг на `dt` секунд; `true` — доехала до точки.
    fn step(&mut self, dt: f64) -> bool {
        if !self.run {
            return false;
        }
        if self.pause > 0.0 {
            self.pause -= dt;
            return false;
        }
        let goal = self.points[self.next];
        let d = [goal[0] - self.pos[0], goal[1] - self.pos[1]];
        let len = d[0].hypot(d[1]);
        let go = self.speed * dt;
        if go < len {
            self.pos = [self.pos[0] + d[0] / len * go, self.pos[1] + d[1] / len * go];
            return false;
        }
        self.pos = goal;
        self.pause = self.wait + self.stops.get(self.next).copied().unwrap_or(0.0);
        let last = self.points.len() - 1;
        self.next = if self.looped {
            (self.next + 1) % self.points.len()
        } else {
            if self.next == last {
                self.back = true;
            } else if self.next == 0 {
                self.back = false;
            }
            if self.back {
                self.next - 1
            } else {
                self.next + 1
            }
        };
        true
    }
}

/// Платформы по пути едут — до шага героя, чтобы везти его в том же шаге.
pub(super) fn travel(
    time: Res<SceneTime>,
    mut logic: ResMut<Logic>,
    mut q: Query<(Entity, &mut Mover, &mut Placement)>,
) {
    let now = time.0;
    for (e, mut m, mut place) in &mut q {
        let dt = m.time.map_or(0.0, |t| (now - t).clamp(0.0, 0.25));
        m.time = Some(now);
        if m.step(dt) {
            logic.arrived.push(e);
        }
        place.at = m.pos;
    }
}

/// Контрольная точка (`checkpoint` в файле, 9.11): текущая ли она.
#[derive(Component, Clone, Copy, Debug)]
pub struct Checkpoint {
    pub(super) half: [f64; 2],
    pub current: bool,
}

/// Выход на другой уровень (`exit` в файле, Пр.2): прямоугольник касания и куда ведёт.
#[derive(Component, Clone, Debug)]
pub struct Exit {
    pub(super) half: [f64; 2],
    pub(super) to: Arc<reyvec_frame::Travel>,
    /// Был ли герой внутри на прошлом шаге (`None` — ещё не смотрели).
    pub(super) inside: Option<bool>,
}

/// Звук предмета (`sound` в файле, Зв.4): файл от папки сцены и сила.
#[derive(Component, Clone, Debug)]
pub struct Speaker {
    pub(super) file: String,
    pub(super) power: f32,
}

/// Просьба перейти на другой уровень (Пр.2): её ставит выход или скрипт
/// (`scene.travel`), хозяин видит её в снимке. Одна на мир: первая и остаётся.
#[derive(Resource, Default)]
pub struct TravelWish(pub Option<Arc<reyvec_frame::Travel>>);

/// Сколько раз скрипты просили главное меню (`scene.menu`, Нв.2): хозяин открывает меню,
/// когда число в снимке выросло.
#[derive(Resource, Default)]
pub struct MenuWish(pub u32);

/// Счётчик-замок (`counter` в файле, 9.11).
#[derive(Component, Clone, Copy, Debug)]
pub struct Counter {
    pub need: u32,
    pub count: u32,
    pub(super) start: u32,
    /// Открыт ли замок на прошлом шаге: сигнал — перемена.
    pub(super) open: bool,
}

impl Counter {
    pub(super) fn of(d: crate::CounterDesc) -> Self {
        Self {
            need: d.need,
            count: d.count,
            start: d.count,
            open: d.count >= d.need,
        }
    }
}

/// Предмет с проводами: провода, их найденные цели и что было на прошлом шаге (сигналы —
/// это перемены: «начал касаться», «вошёл», «разбит»).
#[derive(Component, Clone, Debug)]
pub(super) struct Sender {
    pub(super) wires: Vec<WireDesc>,
    pub(super) targets: Vec<Vec<Entity>>,
    pub(super) touch: ([f64; 2], [f64; 2]),
    pub(super) touching: bool,
    pub(super) inside: bool,
    pub(super) alive: bool,
    /// Сюжет слушает этот предмет (9.14): касание отслеживается и без провода.
    pub(super) heard: bool,
}

impl Sender {
    pub(super) fn of(n: &NodeDesc, heard: bool) -> Self {
        Self {
            heard,
            wires: n.wires.clone(),
            targets: Vec::new(),
            touch: touch_box(n),
            touching: false,
            inside: false,
            alive: true,
        }
    }
}

/// Ящик этого листа на общей почте частей мира (шаг С.2): провода к предметам объёма и
/// других листов (`объём/ворота`). Нет ящика — лист играет один, такие провода молчат.
#[derive(Resource, Default)]
pub(crate) struct Mail(pub(crate) Option<Mailbox>);

/// Часть мира и имя предмета в ней, если провод ведёт за границу листа (`объём/ворота`).
/// `./имя` — свой вложенный предмет, а не другая часть.
pub(super) fn far_target(w: &WireDesc) -> Option<(&str, &str)> {
    match reyvec_frame::split_name(w.to.as_deref()?) {
        (Some(part), name) => Some((part, name)),
        (None, _) => None,
    }
}

/// Провод за границу листа, который ждёт своего `after`.
#[derive(Clone, Debug)]
struct FarLater {
    part: String,
    to: String,
    action: WireAction,
    signal: Signal,
    from: String,
}

/// Сколько последних сигналов помнит мир (для проверок и скриптов 9.10).
const RECENT: usize = 64;

/// Логика сигналов: время прошлого шага, отложенные действия и последние сигналы.
#[derive(Resource, Default)]
pub(super) struct Logic {
    time: Option<f64>,
    delayed: Vec<(f64, Act)>,
    pub(super) recent: VecDeque<(u64, Entity, Signal)>,
    /// Сигналы скриптам (9.10): кому, имя, от кого. Забирает шаг скриптов.
    pub(super) to_scripts: Vec<(Entity, String, String)>,
    /// Платформы, доехавшие до точки в этом шаге (9.11).
    arrived: Vec<Entity>,
    /// Двери, доехавшие до конца в прошлом шаге: открылась ли (9.14).
    doors_done: Vec<(Entity, bool)>,
    /// «Места», у которых в этом шаге сделали действие (Жн.5).
    used: Vec<Entity>,
    /// Провода за границу листа с задержкой (С.2): когда отправить и что.
    far_later: Vec<(f64, FarLater)>,
    /// До этого времени провода `Enter` молчат (С.7г): герой только что вошёл и стоит в
    /// зоне двери — иначе дверь обратно тут же унесла бы его назад.
    quiet_until: f64,
    /// Герой пришёл с другого уровня (Пр.2) и на ближайшем шаге встанет у этого предмета:
    /// место предмета в мире известно только после первого шага.
    pub(super) arrive: Option<Entity>,
}

impl Logic {
    /// Забыть отложенные действия (после загрузки сохранения, 9.12).
    pub(super) fn clear_delayed(&mut self) {
        self.delayed.clear();
        self.arrived.clear();
        self.doors_done.clear();
        self.far_later.clear();
        self.time = None;
    }
}

/// Действие провода: с кем, что, от какого сигнала и чьего.
#[derive(Clone, Copy, Debug)]
struct Act {
    target: Entity,
    action: WireAction,
    signal: Signal,
    from: Entity,
}

/// Находит цели проводов по именам и меткам. Ошибка — нет такого предмета или дверное
/// действие ведёт не к двери.
pub(super) fn resolve(world: &mut World) -> Result<(), SceneError> {
    let mut names: HashMap<String, Vec<Entity>> = HashMap::new();
    let mut q = world.query::<(Entity, &Name)>();
    for (e, n) in q.iter(world) {
        names.entry(n.as_str().to_owned()).or_default().push(e);
    }
    let mut tags: HashMap<String, Vec<(u32, Entity)>> = HashMap::new();
    let mut q = world.query::<(Entity, &Props)>();
    for (e, p) in q.iter(world) {
        for t in &p.tags {
            tags.entry(t.clone()).or_default().push((p.order, e));
        }
    }
    for list in tags.values_mut() {
        list.sort_by_key(|(o, _)| *o);
    }
    let mut q = world.query::<(Entity, &Name, &Sender)>();
    let senders: Vec<(Entity, String, Vec<WireDesc>)> = q
        .iter(world)
        .map(|(e, n, s)| (e, n.as_str().to_owned(), s.wires.clone()))
        .collect();
    for (e, name, wires) in senders {
        let mut targets = Vec::with_capacity(wires.len());
        for (i, w) in wires.iter().enumerate() {
            let here =
                |m: String| SceneError::new(format!("предмет «{name}», провод {}: {m}", i + 1));
            if far_target(w).is_some() {
                // За границу листа (С.2): цель найдёт та часть мира, когда придёт письмо.
                targets.push(Vec::new());
                continue;
            }
            let found: Vec<Entity> = match (&w.to, &w.tag) {
                // «./имя» — свой вложенный предмет (9.11б): у каждой копии детали свой.
                (Some(to), _) if to.starts_with("./") => {
                    let mut out = Vec::new();
                    inner(world, e, &to[2..], &mut out);
                    out
                }
                (Some(to), _) => names.get(to).cloned().unwrap_or_default(),
                (None, Some(tag)) => tags
                    .get(tag)
                    .map(|l| l.iter().map(|(_, e)| *e).collect())
                    .unwrap_or_default(),
                (None, None) => Vec::new(),
            };
            if found.is_empty() {
                return Err(here(match (&w.to, &w.tag) {
                    (Some(to), _) => format!("нет предмета «{to}»"),
                    (_, Some(tag)) => format!("нет предметов с меткой «{tag}»"),
                    _ => "нет цели".into(),
                }));
            }
            if let Some(t) = found.iter().find(|t| !fits(world, **t, w.action)) {
                let t = world.get::<Name>(*t).map_or("?", |n| n.as_str());
                return Err(here(unfit(w.action, t)));
            }
            if matches!(w.action, WireAction::Show | WireAction::Hide) {
                // Показ и прятанье меняют вид по ходу игры: объёмный вид не запекает
                // такой предмет в поле уровня.
                for &t in &found {
                    world.entity_mut(t).insert(Dynamic);
                }
            }
            targets.push(found);
        }
        if let Some(mut s) = world.get_mut::<Sender>(e) {
            s.targets = targets;
        }
    }
    Ok(())
}

/// Годится ли предмет `t` для действия `a`: у двери есть `door`, у скрипта `script`…
pub(super) fn fits(world: &World, t: Entity, a: WireAction) -> bool {
    match a.needs() {
        None => true,
        Some("door") => world.get::<Door>(t).is_some(),
        Some("script") => world.get::<Scripted>(t).is_some(),
        Some("path") => {
            world.get::<Mover>(t).is_some()
                || world.get::<super::water::Pump>(t).is_some()
                || world.get::<super::matter::Emitter>(t).is_some()
        }
        Some("talk") => world.get::<Talker>(t).is_some(),
        Some("exit") => world.get::<Exit>(t).is_some(),
        Some("sound") => world.get::<Speaker>(t).is_some(),
        Some(_) => world.get::<Counter>(t).is_some(),
    }
}

/// Почему предмет `t` не годится для действия `a`.
pub(super) fn unfit(a: WireAction, t: &str) -> String {
    let need = a.needs().unwrap_or("?");
    let what = match need {
        "door" => "двери",
        "script" => "предмета со скриптом",
        "path" => "платформы по пути, насоса или источника (emit)",
        "talk" => "предмета с разговором",
        "exit" => "предмета с выходом на другой уровень",
        "sound" => "предмета со звуком",
        _ => "счётчика-замка",
    };
    format!("{a:?} — только для {what}, а у «{t}» нет {need}")
}

/// Вложенные предметы `e` (на любой глубине) с именем `name`.
fn inner(world: &World, e: Entity, name: &str, out: &mut Vec<Entity>) {
    let Some(children) = world.get::<Children>(e) else {
        return;
    };
    for &c in children {
        if world.get::<Name>(c).is_some_and(|n| n.as_str() == name) {
            out.push(c);
        }
        inner(world, c, name, out);
    }
}

/// Сигналы шага и их действия; двери едут.
pub(super) fn signals(world: &mut World) {
    let now = world.resource::<SceneTime>().0;
    let step = world.resource::<Events>().step;
    let dt = {
        let mut logic = world.resource_mut::<Logic>();
        let dt = logic.time.map_or(0.0, |t| (now - t).clamp(0.0, 0.25));
        logic.time = Some(now);
        dt
    };
    let mut fired: Vec<(Entity, Signal)> = Vec::new();
    let arrived = std::mem::take(&mut world.resource_mut::<Logic>().arrived);
    fired.extend(arrived.into_iter().map(|e| (e, Signal::Arrived)));
    let used = std::mem::take(&mut world.resource_mut::<Logic>().used);
    fired.extend(used.into_iter().map(|e| (e, Signal::Used)));
    let doors = std::mem::take(&mut world.resource_mut::<Logic>().doors_done);
    fired.extend(
        doors
            .into_iter()
            .map(|(e, open)| (e, if open { Signal::Opened } else { Signal::Closed })),
    );
    // Поднятые тела (9.14): тело физики → предмет.
    let taken = std::mem::take(&mut world.resource_mut::<PhysicsRes>().taken);
    if !taken.is_empty() {
        let mut q = world.query::<(Entity, &PhysBody)>();
        for (e, b) in q.iter(world) {
            if taken.contains(&b.id) {
                fired.push((e, Signal::Taken));
            }
        }
    }

    // Счётчики: перемена с прошлого шага (провода прошлого шага их сдвинули).
    let mut q = world.query::<(Entity, &mut Counter)>();
    for (e, mut c) in q.iter_mut(world) {
        let open = c.count >= c.need;
        if open != c.open {
            c.open = open;
            fired.push((
                e,
                if open {
                    Signal::Unlocked
                } else {
                    Signal::Locked
                },
            ));
        }
    }

    // Герои: прямоугольники и удары.
    let mut q = world.query::<&Player>();
    let heroes: Vec<Aabb> = q.iter(world).map(|p| p.body.bounds(&p.tuning)).collect();

    // Контрольные точки: коснулся новой — она текущая, герой появится у её низа.
    let mut q = world.query::<(Entity, &Checkpoint, &GlobalPlacement)>();
    let reached: Option<(Entity, Aabb)> = q.iter(world).find_map(|(e, c, g)| {
        let area = area_in(g, [0.0, 0.0], c.half);
        (!c.current && !g.hidden && heroes.iter().any(|h| h.overlaps(&area))).then_some((e, area))
    });
    if let Some((e, area)) = reached {
        let mut q = world.query::<(Entity, &mut Checkpoint)>();
        for (other, mut c) in q.iter_mut(world) {
            c.current = other == e;
        }
        let mut q = world.query::<&mut Player>();
        for mut p in q.iter_mut(world) {
            let half = p.tuning.half();
            p.spawn = [(area.min[0] + area.max[0]) * 0.5, area.min[1] + half[1]];
        }
        fired.push((e, Signal::Reached));
        // Хозяин игры по этому событию сохраняет игру (Пр.5).
        let at = [
            ((area.min[0] + area.max[0]) * 0.5) as f32,
            ((area.min[1] + area.max[1]) * 0.5) as f32,
        ];
        let mut events = world.resource_mut::<Events>();
        let step = events.step;
        events.list.push_back((step, GameEvent::Checkpoint { at }));
    }
    if let Some(e) = world.resource_mut::<Logic>().arrive.take() {
        enter(world, e);
    }
    // Выходы на другой уровень (Пр.2): управляемый герой вошёл в прямоугольник —
    // просьба хозяину. Срабатывает вход, а не стояние: герой, который появился в
    // выходе (пришёл с другого уровня), не уходит обратно, пока не выйдет и не вернётся.
    {
        let mut q = world.query::<&Player>();
        let hero = q
            .iter(world)
            .find(|p| p.controlled)
            .map(|p| p.body.bounds(&p.tuning));
        let mut wish = None;
        let mut q = world.query::<(&mut Exit, &GlobalPlacement)>();
        for (mut x, g) in q.iter_mut(world) {
            let inside =
                !g.hidden && hero.is_some_and(|h| h.overlaps(&area_in(g, [0.0, 0.0], x.half)));
            if inside && x.inside == Some(false) && wish.is_none() {
                wish = Some(x.to.clone());
            }
            x.inside = Some(inside);
        }
        if let Some(to) = wish
            && world.resource::<TravelWish>().0.is_none()
        {
            tracing::info!("Выход: на уровень «{}», к «{}»", to.level, to.point);
            world.resource_mut::<TravelWish>().0 = Some(to);
        }
    }
    let mut bodies: Vec<Aabb> = world
        .resource::<PhysicsRes>()
        .surfaces
        .iter()
        .map(|s| s.aabb)
        .collect();
    // Ящики по клеткам (Жн.7) давят плиты, как тела физики.
    {
        let mut owners = world.query_filtered::<(Entity, Option<&ChildOf>), With<Solid>>();
        let blocks: Vec<u64> = owners
            .iter(world)
            .filter(|(e, parent)| {
                let owner = parent.map_or(*e, |p| p.parent());
                world.get::<super::blocks::Block>(owner).is_some()
            })
            .map(|(e, _)| e.to_bits())
            .collect();
        bodies.extend(
            world
                .resource::<Solids>()
                .2
                .iter()
                .filter(|s| blocks.contains(&s.id))
                .map(|s| s.aabb),
        );
    }

    // Кнопки.
    let mut q = world.query::<(Entity, &Button, &GlobalPlacement, &Placement)>();
    let buttons: Vec<(Entity, ButtonMode, bool, Aabb, bool)> = q
        .iter(world)
        .map(|(e, b, g, p)| (e, b.mode, b.pressed, b.area(g, p), g.hidden))
        .collect();
    let mut q = world.query::<&mut Player>();
    let mut struck: Vec<Entity> = Vec::new();
    for mut p in q.iter_mut(world) {
        let p = &mut *p;
        let Some(hitbox) = p.fighter.hitbox(&p.attack, p.body.pos, p.tuning.half()) else {
            continue;
        };
        for (e, mode, _, area, hidden) in &buttons {
            if *mode != ButtonMode::Plate
                && !hidden
                && hitbox.overlaps(area)
                && p.fighter.first_hit(e.to_bits())
            {
                struck.push(*e);
            }
        }
    }
    for (e, mode, was, area, hidden) in buttons {
        let now_pressed = match mode {
            ButtonMode::Plate => {
                !hidden
                    && (heroes.iter().any(|h| h.overlaps(&area))
                        || bodies.iter().any(|b| b.overlaps(&area)))
            }
            ButtonMode::Switch => was ^ struck.contains(&e),
            // Нажатие (С.2): каждый удар — `Pressed`, само не держится нажатым.
            ButtonMode::Push => {
                if struck.contains(&e) {
                    fired.push((e, Signal::Pressed));
                }
                continue;
            }
        };
        if now_pressed == was {
            continue;
        }
        fired.push((
            e,
            if now_pressed {
                Signal::Pressed
            } else {
                Signal::Released
            },
        ));
        let mut entity = world.entity_mut(e);
        let Some(mut b) = entity.get_mut::<Button>() else {
            continue;
        };
        b.pressed = now_pressed;
        let (base, half) = (b.base, b.half);
        if let Some(mut place) = entity.get_mut::<Placement>() {
            match mode {
                ButtonMode::Plate => {
                    let sink = if now_pressed {
                        2.0 * half[1] * PLATE_SINK
                    } else {
                        0.0
                    };
                    place.at = [base.at[0], base.at[1] - sink];
                }
                ButtonMode::Switch => place.flip = base.flip ^ now_pressed,
                ButtonMode::Push => {}
            }
        }
    }

    // Касание, зона, «разбит».
    let mut q = world.query::<(
        Entity,
        &mut Sender,
        &GlobalPlacement,
        Option<&Zone>,
        Option<&Target>,
    )>();
    for (e, mut s, g, zone, target) in q.iter_mut(world) {
        let wants = |sig: Signal| s.heard || s.wires.iter().any(|w| w.on == sig);
        if wants(Signal::Touched) {
            let area = area_in(g, s.touch.0, s.touch.1);
            let now = !g.hidden && heroes.iter().any(|h| h.overlaps(&area));
            if now && !s.touching {
                fired.push((e, Signal::Touched));
            }
            s.touching = now;
        }
        if let Some(z) = zone {
            let now = !z.inside.is_empty();
            if now != s.inside {
                fired.push((e, if now { Signal::Entered } else { Signal::Left }));
            }
            s.inside = now;
        }
        if let Some(t) = target {
            let now = t.dummy.alive();
            if s.alive && !now {
                fired.push((e, Signal::Broken));
            }
            s.alive = now;
        }
    }

    // Датчики света (Жн.18): свет ламп в точке датчика против его порога.
    super::beams::trace(world);
    fired.extend(super::lit::light_sensors(world));

    // Материалы (Тв.2): огонь, вода, холод, ток и удары по таблице взаимодействий.
    // Способности (Иг.2): до материалов, чтобы их огонь и холод взялись в этом шаге.
    super::skills::cast(world, now, dt);
    fired.extend(super::matter::matter(world, dt));
    super::director::direct(world, now);
    super::craft::finish(world, now);
    super::levelup::experience(world);

    // Датчики уровня воды (10.12): перемену заметил шаг воды.
    let mut q = world.query::<(Entity, &mut super::water::Sensor)>();
    for (e, mut s) in q.iter_mut(world) {
        if let Some(wet) = s.changed.take() {
            fired.push((
                e,
                if wet {
                    Signal::Flooded
                } else {
                    Signal::Drained
                },
            ));
        }
    }

    // Таймеры.
    let mut q = world.query::<(Entity, &mut Timer)>();
    for (e, mut t) in q.iter_mut(world) {
        t.left -= dt;
        if t.left <= 0.0 {
            fired.push((e, Signal::Timer));
            t.left = (t.left + t.every).max(t.every * 0.5);
        }
    }

    tell_story(world, &fired);

    // Провода: сигнал → действие сейчас или в очередь.
    let mut act: Vec<Act> = Vec::new();
    let mut later: Vec<(f64, Act)> = Vec::new();
    let mut far: Vec<(f64, FarLater)> = Vec::new();
    let quiet_until = world.resource::<Logic>().quiet_until;
    for &(e, sig) in &fired {
        let Some(s) = world.get::<Sender>(e) else {
            continue;
        };
        for (w, targets) in s.wires.iter().zip(&s.targets) {
            if w.on != sig {
                continue;
            }
            if w.action == WireAction::Enter && now < quiet_until {
                continue;
            }
            if let Some((part, to)) = far_target(w) {
                let from = world.get::<Name>(e).map_or("", |n| n.as_str());
                far.push((
                    now + w.after.max(0.0),
                    FarLater {
                        part: part.to_owned(),
                        to: to.to_owned(),
                        action: w.action,
                        signal: sig,
                        from: from.to_owned(),
                    },
                ));
                continue;
            }
            for &target in targets {
                let a = Act {
                    target,
                    action: w.action,
                    signal: sig,
                    from: e,
                };
                if w.after <= 0.0 {
                    act.push(a);
                } else {
                    later.push((now + w.after, a));
                }
            }
        }
    }
    {
        let mut logic = world.resource_mut::<Logic>();
        logic.delayed.extend(later);
        let mut due = Vec::new();
        logic.delayed.retain(|&(at, a)| {
            if at <= now {
                due.push((at, a));
                false
            } else {
                true
            }
        });
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        act.extend(due.into_iter().map(|(_, a)| a));
        logic.far_later.extend(far);
        for &(e, sig) in &fired {
            logic.recent.push_back((step, e, sig));
        }
        while logic.recent.len() > RECENT {
            logic.recent.pop_front();
        }
    }
    for a in act {
        if a.action == WireAction::Signal {
            let from = world
                .get::<Name>(a.from)
                .map_or(String::new(), |n| n.as_str().to_owned());
            let name = format!("{:?}", a.signal);
            world
                .resource_mut::<Logic>()
                .to_scripts
                .push((a.target, name, from));
        } else {
            apply(world, a.target, a.action);
        }
    }

    post_far(world, now);
    receive_far(world);

    // Двери едут.
    let mut done = Vec::new();
    let mut q = world.query::<(Entity, &mut Door, &mut Placement)>();
    for (e, mut d, mut place) in q.iter_mut(world) {
        let goal = if d.want { 1.0 } else { 0.0 };
        if d.open == goal {
            continue;
        }
        let k = dt / d.time;
        d.open = if d.open < goal {
            (d.open + k).min(goal)
        } else {
            (d.open - k).max(goal)
        };
        place.at = d.place();
        if d.open == goal {
            done.push((e, d.want));
        }
    }
    world.resource_mut::<Logic>().doors_done = done;
}

/// Провода за границу листа (С.2), чьё время пришло, — письмами на почту. Без ящика
/// (лист играет один) они пропадают.
fn post_far(world: &mut World, now: f64) {
    let mut logic = world.resource_mut::<Logic>();
    if logic.far_later.is_empty() {
        return;
    }
    let mut due = Vec::new();
    logic.far_later.retain(|(at, f)| {
        if *at <= now {
            due.push((*at, f.clone()));
            false
        } else {
            true
        }
    });
    due.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(mail) = world.resource::<Mail>().0.clone() else {
        for (_, f) in due {
            tracing::warn!(
                "Провод «{}» → «{}/{}» пропал: лист играет один, без уровня",
                f.from,
                f.part,
                f.to
            );
        }
        return;
    };
    for (_, f) in due {
        mail.send(&f.part, &f.to, f.action, f.signal, &f.from);
    }
}

/// Письма этому листу (С.2): провода из объёма и других листов делают с его предметами
/// то же, что провода внутри листа.
fn receive_far(world: &mut World) {
    let Some(mail) = world.resource::<Mail>().0.clone() else {
        return;
    };
    let letters = mail.take();
    if letters.is_empty() {
        return;
    }
    let mut q = world.query::<(Entity, &Name)>();
    let named: Vec<(Entity, String)> = q
        .iter(world)
        .map(|(e, n)| (e, n.as_str().to_owned()))
        .collect();
    for far in letters {
        let found: Vec<Entity> = named
            .iter()
            .filter(|(_, n)| *n == far.to)
            .map(|(e, _)| *e)
            .collect();
        if found.is_empty() {
            mail.problem(&far, "на листе нет такого предмета");
            continue;
        }
        for t in found {
            if !fits(world, t, far.action) {
                mail.problem(&far, &unfit(far.action, &far.to));
                continue;
            }
            if far.action == WireAction::Signal {
                let name = format!("{:?}", far.signal);
                world
                    .resource_mut::<Logic>()
                    .to_scripts
                    .push((t, name, far.from.clone()));
            } else {
                if matches!(far.action, WireAction::Show | WireAction::Hide) {
                    world.entity_mut(t).insert(Dynamic);
                }
                apply(world, t, far.action);
            }
        }
    }
}

/// Сюжет слышит сигналы предметов с именами (9.14): задания начинаются и идут дальше.
fn tell_story(world: &World, fired: &[(Entity, Signal)]) {
    if fired.is_empty() {
        return;
    }
    let Some(host) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return;
    };
    let ears = &world.resource::<StoryEars>().0;
    let heard: Vec<(Signal, &str)> = fired
        .iter()
        .filter_map(|&(e, sig)| {
            let n = world.get::<Name>(e)?.as_str();
            ears.contains(n).then_some((sig, n))
        })
        .collect();
    if heard.is_empty() {
        return;
    }
    let mut h = lock_story(&host);
    let mut problems = Vec::new();
    {
        let StoryHost { story, state, .. } = &mut *h;
        for (sig, from) in heard {
            if let Err(e) = story.scene_event(state, sig.name(), from) {
                problems.push(format!("событие {} «{from}»: {e}", sig.name()));
            }
        }
    }
    for p in problems {
        h.problem(p);
    }
}

/// Связи предмета с сюжетом (9.14) и что условие давало в прошлый раз.
#[derive(Component, Clone, Debug)]
pub(super) struct StoryLinks {
    links: Vec<StoryLinkDesc>,
    /// Прошлый ответ условия; нет — ещё не считалось (после загрузки — заново).
    last: Vec<Option<bool>>,
    /// Ошибка условия уже показана: не повторять её каждый шаг.
    failed: Vec<bool>,
}

impl StoryLinks {
    pub(super) fn of(links: &[StoryLinkDesc]) -> Self {
        Self {
            links: links.to_vec(),
            last: vec![None; links.len()],
            failed: vec![false; links.len()],
        }
    }

    /// Забыть прошлые ответы (после загрузки сохранения): верные условия сделают своё
    /// действие ещё раз.
    pub(super) fn forget(&mut self) {
        self.last.fill(None);
    }
}

/// Проверка при сборке мира: связи с сюжетом есть — есть и сюжет, условия разбираются.
pub(super) fn check_story_links(world: &mut World) -> Result<(), SceneError> {
    let mut q = world.query::<(Option<&Name>, &StoryLinks)>();
    let links: Vec<(String, Vec<String>)> = q
        .iter(world)
        .map(|(n, l)| {
            (
                n.map_or("?", |n| n.as_str()).to_owned(),
                l.links.iter().map(|l| l.when.clone()).collect(),
            )
        })
        .collect();
    if links.is_empty() {
        return Ok(());
    }
    let Some(host) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return Err(SceneError::new(format!(
            "предмет «{}»: связи story есть, а сюжета нет (нужна папка story/ рядом со сценой \
             или выше)",
            links[0].0
        )));
    };
    let mut h = lock_story(&host);
    for (name, whens) in links {
        for (i, when) in whens.iter().enumerate() {
            h.story.check_cond(when).map_err(|e| {
                SceneError::new(format!(
                    "предмет «{name}», story, связь {}: условие «{when}»: {e}",
                    i + 1
                ))
            })?;
        }
    }
    Ok(())
}

/// Место (Жн.5): подсказка у предмета и действие клавишей «взять».
#[derive(Component, Clone, Debug)]
pub(crate) struct Spot {
    /// Как назвать предмет и что с ним сделать: «сундук», «открыть».
    pub(crate) name: String,
    pub(crate) verb: String,
    pub(crate) look: String,
    /// Что видно по «смотреть» (правая кнопка у героя по щелчку).
    pub(crate) see: String,
    pub(crate) once: bool,
    /// Остаётся, когда из него взяли предмет (сундук).
    pub(crate) stays: bool,
    /// Сочетания с предметом в руке (Жн.6) и фраза для неподходящего.
    pub(crate) uses: Vec<crate::UseDesc>,
    pub(crate) wrong: String,
    /// Поворот предмета при действии, градусов (Жн.7).
    pub(crate) turn: f64,
    /// Текст, видный после последнего действия (`look`, `say` или `wrong`).
    pub(crate) said: String,
    /// Где герой должен стоять: прямоугольник касания предмета.
    pub(super) center: [f64; 2],
    pub(super) half: [f64; 2],
    /// Действие уже было.
    pub(crate) used: bool,
    /// До этого времени сцены вместо подсказки виден текст `look`.
    pub(super) look_until: f64,
    /// Действие было в этом шаге: предмет `item` берётся (`keys_and_locks`).
    pub(super) take_now: bool,
    /// Документ (Сц.6) и открыт ли он сейчас.
    pub(crate) document: String,
    pub(super) reading: bool,
}

/// Станция (Жн.9): имя на карте.
#[derive(Component, Clone, Debug)]
pub(crate) struct Station {
    pub(crate) name: String,
}

/// Ключ памяти игры: станция открыта. `station.here` — у какой станции герой отдыхает
/// сейчас (стирается, когда он отошёл).
pub fn station_key(name: &str) -> String {
    format!("station.{name}")
}
pub const STATION_HERE: &str = "station.here";

/// Отдых у станции: герой здоров и появится здесь, станция открыта, игра сохраняется
/// (событие контрольной точки, Пр.5).
fn rest(world: &mut World, e: Entity) {
    use reyvec_script::{Layer, Value};
    let Some(name) = world.get::<Station>(e).map(|s| s.name.clone()) else {
        return;
    };
    let Some((center, half)) = world.get::<Spot>(e).map(|s| (s.center, s.half)) else {
        return;
    };
    let Some(g) = world.get::<GlobalPlacement>(e).cloned() else {
        return;
    };
    let area = area_in(&g, center, half);
    let mut q = world.query::<&mut Checkpoint>();
    for mut c in q.iter_mut(world) {
        c.current = false;
    }
    let mut q = world.query::<&mut Player>();
    for mut p in q.iter_mut(world) {
        let half = p.tuning.half();
        p.spawn = [(area.min[0] + area.max[0]) * 0.5, area.min[1] + half[1]];
        p.health.hp = p.health.max;
    }
    {
        let shared = world.resource::<ScriptRes>().scripts.progress().clone();
        let mut m = reyvec_script::lock_progress(&shared);
        m.set(Layer::Game, &station_key(&name), Value::Bool(true));
        m.set(Layer::Game, STATION_HERE, Value::Text(name));
    }
    let at = [
        ((area.min[0] + area.max[0]) * 0.5) as f32,
        ((area.min[1] + area.max[1]) * 0.5) as f32,
    ];
    let mut events = world.resource_mut::<Events>();
    let step = events.step;
    events.list.push_back((step, GameEvent::Checkpoint { at }));
}

/// Герой отошёл от станции — `station.here` стирается.
pub(super) fn left_station(
    players: Query<&Player>,
    stations: Query<(&Station, &Spot, &GlobalPlacement)>,
    scripts: Res<ScriptRes>,
) {
    if stations.is_empty() {
        return;
    }
    let shared = scripts.scripts.progress();
    let mut m = reyvec_script::lock_progress(shared);
    let Some(reyvec_script::Value::Text(here)) = m.game.get(STATION_HERE).cloned() else {
        return;
    };
    let hero = players
        .iter()
        .find(|p| p.controlled)
        .map(|p| p.body.bounds(&p.tuning));
    let near = stations.iter().any(|(st, s, g)| {
        st.name == here && hero.is_some_and(|h| area_in(g, s.center, s.half).overlaps(&h))
    });
    if !near {
        m.remove(reyvec_script::Layer::Game, STATION_HERE);
    }
}

/// Сколько секунд виден текст «смотреть» после действия.
pub(super) const LOOK_SECONDS: f64 = 4.0;

impl Spot {
    pub(super) fn of(d: &crate::SpotDesc, n: &NodeDesc, center: [f64; 2], half: [f64; 2]) -> Self {
        let name = if d.name.trim().is_empty() {
            n.name.clone()
        } else {
            d.name.trim().to_owned()
        };
        let verb = match (d.verb.trim(), n.item.is_some()) {
            ("", true) => "взять".to_owned(),
            ("", false) => "осмотреть".to_owned(),
            (v, _) => v.to_owned(),
        };
        let see = match d.see.trim() {
            "" => format!("Это {name}"),
            s => s.to_owned(),
        };
        Self {
            name,
            verb,
            look: d.look.trim().to_owned(),
            see,
            once: d.once || (d.stays && n.item.is_some()),
            stays: d.stays,
            uses: d.uses.clone(),
            wrong: match d.wrong.trim() {
                "" => "Это здесь не пригодится".to_owned(),
                w => w.to_owned(),
            },
            turn: d.turn,
            said: String::new(),
            center,
            half,
            used: false,
            look_until: f64::NEG_INFINITY,
            take_now: false,
            document: d.document.trim().to_owned(),
            reading: false,
        }
    }

    /// Подсказка: «{взять} — открыть сундук» (окно ставит клавишу вместо `{взять}`).
    pub(super) fn prompt(&self) -> String {
        format!("{{взять}} — {} {}", self.verb, self.name)
            .trim_end()
            .to_owned()
    }

    /// Подсказка героя по щелчку (Жн.14), когда курсор над местом: «Щелчок — открыть
    /// сундук».
    /// Подпись над местом (Жн.5): «открыть сундук».
    pub(super) fn label(&self) -> String {
        format!("{} {}", self.verb, self.name).trim().to_owned()
    }

    /// Курсор над местом у героя по щелчку: что видно после «смотреть», иначе что сделает
    /// щелчок (`None` — делать нечего).
    pub(super) fn hover_text(&self, now: f64) -> Option<String> {
        if now < self.look_until {
            Some(self.said.clone())
        } else {
            self.ready().then(|| self.click_prompt())
        }
    }

    pub(super) fn click_prompt(&self) -> String {
        format!("Щелчок — {} {}", self.verb, self.name)
            .trim_end()
            .to_owned()
    }

    /// Что сейчас видно у места: текст «смотреть», подсказка или ничего.
    pub(super) fn text(&self, now: f64) -> Option<String> {
        if now < self.look_until {
            Some(self.said.clone())
        } else if self.once && self.used {
            None
        } else {
            Some(self.prompt())
        }
    }

    /// Можно ли действовать сейчас.
    pub(super) fn ready(&self) -> bool {
        !(self.once && self.used)
    }
}

/// «Смотреть» (Жн.5): у героя по щелчку правая кнопка (действие «рывок») над «Местом» —
/// его описание `see`, без действия и без подхода.
pub(super) fn look_at_spots(world: &mut World) {
    let input = world.resource::<GameInput>().0;
    let Some(at) = input.aim().filter(|_| input.pressed(Action::Dash)) else {
        return;
    };
    let mut heroes = world.query::<&Player>();
    if !heroes
        .iter(world)
        .any(|p| p.controlled && p.view == crate::HeroView::Click)
    {
        return;
    }
    let now = world.resource::<SceneTime>().0;
    let mut q = world.query::<(&mut Spot, &GlobalPlacement)>();
    for (mut s, g) in q.iter_mut(world) {
        let b = area_in(g, s.center, s.half);
        if !g.hidden
            && (b.min[0]..=b.max[0]).contains(&at[0])
            && (b.min[1]..=b.max[1]).contains(&at[1])
        {
            s.said = s.see.clone();
            s.look_until = now + LOOK_SECONDS;
            return;
        }
    }
}

/// «Места» (Жн.5): нажали «взять» у места — действие. `true` — клавиша ушла на место
/// (разговор по ней в этом шаге не начинается).
fn use_spots(world: &mut World) -> bool {
    let mut q = world.query::<&mut Spot>();
    for mut s in q.iter_mut(world) {
        if s.take_now {
            s.take_now = false;
        }
    }
    // Открытый документ (Сц.6) закрывается, когда герой отошёл от места.
    {
        let mut heroes = world.query::<&Player>();
        let hero = heroes
            .iter(world)
            .find(|p| p.controlled)
            .map(|p| p.body.bounds(&p.tuning));
        let mut q = world.query::<(&mut Spot, &GlobalPlacement)>();
        let mut open = false;
        for (mut s, g) in q.iter_mut(world) {
            if s.reading && !hero.is_some_and(|h| area_in(g, s.center, s.half).overlaps(&h)) {
                s.reading = false;
            }
            open |= s.reading;
        }
        // Ни одно место не читается (отошёл, или документ остался в памяти из
        // сохранения) — экран документа пустой.
        if !open {
            super::documents::close(world);
        }
    }
    // Герой по щелчку дошёл до «Места» (Жн.14) — как нажатая клавиша «взять».
    let clicked = std::mem::take(&mut world.resource_mut::<super::walking::ClickUse>().0);
    if !clicked && !world.resource::<GameInput>().0.pressed(Action::Grab) {
        return false;
    }
    let mut heroes = world.query::<&Player>();
    let Some(hero) = heroes
        .iter(world)
        .find(|p| p.controlled)
        .map(|p| p.body.bounds(&p.tuning))
    else {
        return false;
    };
    let now = world.resource::<SceneTime>().0;
    let shared = world.resource::<ScriptRes>().scripts.progress().clone();
    let mut memory = reyvec_script::lock_progress(&shared);
    // Предмет в руке (Жн.6), если он ещё есть у игрока.
    let hand = match memory.game.get(reyvec_data::items::HAND) {
        Some(reyvec_script::Value::Text(id))
            if memory.number(&reyvec_data::items::memory_key(id)) > 0.0 =>
        {
            Some(id.clone())
        }
        _ => None,
    };
    let mut q = world.query::<(
        Entity,
        &mut Spot,
        &GlobalPlacement,
        Has<super::details::KeyItem>,
    )>();
    let Some((e, fired, turn)) = q.iter_mut(world).find_map(|(e, mut s, g, item)| {
        if g.hidden || !s.ready() || !area_in(g, s.center, s.half).overlaps(&hero) {
            return None;
        }
        let mut say = s.look.clone();
        let mut fired = true;
        if !s.uses.is_empty() {
            // «Использовать на» (Жн.6): действует только подходящий предмет из руки.
            let found = hand
                .as_ref()
                .and_then(|h| s.uses.iter().find(|u| &u.item == h).cloned());
            match (found, &hand) {
                (Some(u), _) => {
                    use_item(&mut memory, &u);
                    if !u.say.is_empty() {
                        say = u.say;
                    }
                }
                (None, Some(_)) => {
                    say = s.wrong.clone();
                    fired = false;
                }
                (None, None) => fired = false,
            }
        }
        if fired {
            s.used = true;
            s.take_now = item;
        }
        if !say.is_empty() {
            s.said = say;
            s.look_until = now + LOOK_SECONDS;
        }
        Some((e, fired, s.turn))
    }) else {
        return false;
    };
    drop(memory);
    if fired {
        world.resource_mut::<Logic>().used.push(e);
        world.resource_mut::<super::puzzle::MoveMark>().0 = true;
        rest(world, e);
        super::craft::work(world, e);
        read(world, e);
        if turn != 0.0 {
            super::blocks::turn(world, e, turn);
        }
    }
    true
}

/// Документ у места (Сц.6): открыть его и сказать, что читаем. Второй раз — закрыть.
fn read(world: &mut World, e: Entity) {
    let Some((doc, reading)) = world
        .get::<Spot>(e)
        .filter(|s| !s.document.is_empty())
        .map(|s| (s.document.clone(), s.reading))
    else {
        return;
    };
    let now = world.resource::<SceneTime>().0;
    if reading {
        super::documents::close(world);
        if let Some(mut s) = world.get_mut::<Spot>(e) {
            s.reading = false;
            s.look_until = f64::NEG_INFINITY;
        }
        return;
    }
    let said = super::documents::open(world, &doc);
    if let Some(mut s) = world.get_mut::<Spot>(e) {
        s.reading = said.is_ok();
        s.said = match said {
            Ok(name) => format!("«{name}». Отойди — закроется"),
            Err(e) => e,
        };
        s.look_until = now + LOOK_SECONDS;
    }
}

/// Подходящий предмет использован (Жн.6): потратить, если надо, и поставить отметку.
fn use_item(memory: &mut reyvec_script::Progress, u: &crate::UseDesc) {
    use reyvec_script::{Layer, Value};
    if u.spend {
        let key = reyvec_data::items::memory_key(&u.item);
        let _ = memory.add(Layer::Game, &key, -1.0);
        if memory.number(&key) <= 0.0 {
            memory.remove(Layer::Game, &key);
            memory.remove(Layer::Game, reyvec_data::items::HAND);
        }
    }
    if !u.flag.trim().is_empty() {
        memory.set(Layer::Game, u.flag.trim(), Value::Bool(true));
    }
}

/// Подсказка предмета (Дм.8с): текст из поля `hint`, виден, пока герой в касании.
#[derive(Component, Clone)]
pub(super) struct Hint(pub(super) String);

/// Разговор предмета (Л.4): имя диалога из поля `talk`.
#[derive(Component, Clone)]
pub(super) struct Talker(pub(super) String);

/// Начать диалог, если сейчас не идёт другой. Ошибка — в проблемы сюжета.
fn start_talk(world: &World, dialog: &str) {
    let Some(host) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return;
    };
    let mut h = lock_story(&host);
    if let Err(e) = h.talk(dialog) {
        h.problem(format!("разговор «{dialog}»: {e}"));
    }
}

/// Диалог сюжета уже начинался в этой игре (`story.seen`).
fn talked(world: &World, dialog: &str) -> bool {
    world
        .resource::<ScriptRes>()
        .scripts
        .story()
        .is_some_and(|h| lock_story(h).state.talked.contains(dialog))
}

/// Разговоры предметов (Л.4) — на диалоги, которые есть в сюжете.
pub(super) fn check_talkers(world: &mut World) -> Result<(), SceneError> {
    let mut q = world.query::<(Option<&Name>, &Talker)>();
    let talkers: Vec<(String, String)> = q
        .iter(world)
        .map(|(n, t)| (n.map_or("?", |n| n.as_str()).to_owned(), t.0.clone()))
        .collect();
    if talkers.is_empty() {
        return Ok(());
    }
    let Some(host) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return Err(SceneError::new(format!(
            "предмет «{}»: talk есть, а сюжета нет (нужна папка story/ рядом со сценой или выше)",
            talkers[0].0
        )));
    };
    let h = lock_story(&host);
    for (name, dialog) in talkers {
        if !h.story.dialogs.contains_key(&dialog) {
            return Err(SceneError::new(format!(
                "предмет «{name}»: talk «{dialog}» — такого диалога нет в сюжете"
            )));
        }
    }
    Ok(())
}

/// Разговор по кнопке (Л.4): управляемый герой касается предмета с `talk` и нажал
/// «Взять» — начинается его диалог, а «Взять» в этом шаге больше ничего не делает
/// (разговор идёт — шаг героя ввод не получает).
pub(super) fn talk_by_key(world: &mut World) {
    look_at_spots(world);
    if use_spots(world) || !world.resource::<GameInput>().0.pressed(Action::Grab) {
        return;
    }
    let mut heroes = world.query::<&Player>();
    let Some(hero) = heroes
        .iter(world)
        .find(|p| p.controlled)
        .map(|p| p.body.bounds(&p.tuning))
    else {
        return;
    };
    let mut q = world.query_filtered::<(
        &Talker,
        Option<&super::speak::Speaker>,
        &TouchArea,
        &GlobalPlacement,
    ), Without<Hidden>>();
    if let Some((dialog, speaker)) = q
        .iter(world)
        .find(|(_, _, a, g)| area_in(g, a.0, a.1).overlaps(&hero))
        .map(|(t, s, _, _)| (t.0.clone(), s.map(|s| s.0.clone())))
    {
        // Оба пути у одного жителя: авторский диалог `talk` звучит, пока его не слышали
        // (или сюжет сменил его на новый), дальше по E — живой разговор `speak`.
        match speaker {
            Some(who) if talked(world, &dialog) => super::speak::start(world, &who),
            _ => start_talk(world, &dialog),
        }
        return;
    }
    // Живой разговор (Рч.2): житель диалоговой системы рядом.
    let mut q = world
        .query_filtered::<(&super::speak::Speaker, &TouchArea, &GlobalPlacement), Without<Hidden>>(
        );
    if let Some(who) = q
        .iter(world)
        .find(|(_, a, g)| area_in(g, a.0, a.1).overlaps(&hero))
        .map(|(s, _, _)| s.0.clone())
    {
        super::speak::start(world, &who);
    }
}

/// Условия связей с сюжетом (9.14): перемена ответа — действие с предметом.
pub(super) fn story_links(world: &mut World) {
    let Some(host) = world.resource::<ScriptRes>().scripts.story().cloned() else {
        return;
    };
    let mut acts: Vec<(Entity, WireAction)> = Vec::new();
    {
        let mut h = lock_story(&host);
        let mut problems = Vec::new();
        let StoryHost { story, state, .. } = &mut *h;
        let mut q = world.query::<(Entity, Option<&Name>, &mut StoryLinks)>();
        for (e, name, mut l) in q.iter_mut(world) {
            let l = &mut *l;
            for (i, link) in l.links.iter().enumerate() {
                match story.eval(&link.when, state) {
                    Ok(now) => {
                        l.failed[i] = false;
                        let was = l.last[i].replace(now);
                        if was == Some(now) {
                            continue;
                        }
                        if now {
                            acts.push((e, link.action));
                        } else if was == Some(true)
                            && let Some(a) = link.otherwise
                        {
                            acts.push((e, a));
                        }
                    }
                    Err(err) if !l.failed[i] => {
                        l.failed[i] = true;
                        let name = name.map_or("?", |n| n.as_str());
                        problems.push(format!(
                            "предмет «{name}», связь с сюжетом {}: {err}",
                            i + 1
                        ));
                    }
                    Err(_) => {}
                }
            }
        }
        for p in problems {
            h.problem(p);
        }
    }
    for (e, a) in acts {
        apply(world, e, a);
    }
}

/// Сколько секунд после входа героя провода `Enter` молчат.
const ENTER_QUIET: f64 = 0.5;

/// Герой входит (С.7г): управляемый герой появляется у предмета `t` — посередине, а у
/// зоны ногами на её нижнем крае. Скорость гаснет, место появления после гибели — здесь же.
fn enter(world: &mut World, t: Entity) {
    let at = world
        .get::<GlobalPlacement>(t)
        .map(|g| g.affine.translation())
        .map(|c| [c.x, c.y])
        .or_else(|| world.get::<Placement>(t).map(|p| p.at));
    let Some(at) = at else {
        return;
    };
    let floor = world.get::<Zone>(t).map(|z| at[1] - z.half[1]);
    let mut q = world.query::<(&mut Player, &mut Placement)>();
    if let Some((mut p, mut place)) = q.iter_mut(world).find(|(p, _)| p.controlled) {
        let y = floor.map_or(at[1], |f| f + p.tuning.half()[1]);
        p.body.pos = [at[0], y];
        p.body.vel = [0.0, 0.0];
        p.spawn = p.body.pos;
        place.at = p.body.pos;
    }
    let mut logic = world.resource_mut::<Logic>();
    logic.quiet_until = logic.time.unwrap_or(0.0) + ENTER_QUIET;
}

/// Действие провода (или скрипта, 9.10) с предметом `t`.
pub(super) fn apply(world: &mut World, t: Entity, a: WireAction) {
    let Ok(mut e) = world.get_entity_mut(t) else {
        return;
    };
    match a {
        WireAction::Open | WireAction::Close | WireAction::Toggle => {
            if let Some(mut d) = e.get_mut::<Door>() {
                d.want = match a {
                    WireAction::Open => true,
                    WireAction::Close => false,
                    _ => !d.want,
                };
            }
        }
        WireAction::Show => {
            e.remove::<Hidden>();
        }
        WireAction::Hide => {
            e.insert((Hidden, Dynamic));
        }
        // Сигнал скрипту ставит в очередь сам шаг сигналов.
        WireAction::Signal => {}
        WireAction::Start | WireAction::Stop => {
            if let Some(mut m) = e.get_mut::<Mover>() {
                m.run = a == WireAction::Start;
            }
            if let Some(mut p) = e.get_mut::<super::water::Pump>() {
                p.run = a == WireAction::Start;
            }
            if let Some(mut s) = e.get_mut::<super::matter::Emitter>() {
                s.run = a == WireAction::Start;
            }
        }
        WireAction::Talk => {
            let Some(dialog) = e.get::<Talker>().map(|t| t.0.clone()) else {
                return;
            };
            start_talk(world, &dialog);
        }
        WireAction::Enter => enter(world, t),
        WireAction::Play => {
            let Some(s) = e.get::<Speaker>().cloned() else {
                return;
            };
            let at = e
                .get::<GlobalPlacement>()
                .map(|g| g.affine.translation())
                .map(|c| [c.x as f32, c.y as f32])
                .or_else(|| {
                    e.get::<Placement>()
                        .map(|p| [p.at[0] as f32, p.at[1] as f32])
                })
                .unwrap_or_default();
            let file = world.resource_mut::<SoundFiles>().index(&s.file);
            let mut events = world.resource_mut::<Events>();
            let step = events.step;
            events.list.push_back((
                step,
                GameEvent::Sound {
                    at,
                    file,
                    power: s.power,
                },
            ));
        }
        WireAction::Travel => {
            let Some(to) = e.get::<Exit>().map(|x| x.to.clone()) else {
                return;
            };
            if world.resource::<TravelWish>().0.is_none() {
                tracing::info!("Провод: на уровень «{}», к «{}»", to.level, to.point);
                world.resource_mut::<TravelWish>().0 = Some(to);
            }
        }
        WireAction::Count | WireAction::Uncount | WireAction::Reset => {
            if let Some(mut c) = e.get_mut::<Counter>() {
                c.count = match a {
                    WireAction::Count => (c.count + 1).min(1000),
                    WireAction::Uncount => c.count.saturating_sub(1),
                    _ => c.start,
                };
            }
        }
    }
}
