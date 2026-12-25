//! Детали логики сцены «3D» (9.17б, 9.18): кнопки, двери, ленты, моторы, провода между
//! ними и отладочный показ. Вынесено из `space_physics.rs` (шаг С.1в,
//! `docs/world-merge.md`): шаг С.2 сводит эту логику с логикой листа, и телам физики
//! она мешать не должна.

use glam::Vec3;
use reyvec_frame::{ButtonMode, Signal, WireAction};
use reyvec_game::debug_view::{DebugKind, DebugLines, Line3};
use reyvec_game::physics3d::BodyId3;

use super::SpacePhysics;
use super::shapes::*;

/// Куда идёт провод: к детали (номер в `parts`), к скрипту предмета (номер в списке
/// скриптов, 10.4), за границу объёма — на лист (номер в `far`, шаг С.2) или к любому
/// предмету — показать и спрятать (номер в файле, Жн.27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Part(usize),
    Script(usize),
    Far(usize),
    Object(usize),
}

/// Кнопка или дверь 3D (9.17б).
#[derive(Clone, Debug)]
pub(super) enum PartKind {
    Button {
        mode: ButtonMode,
        pressed: bool,
    },
    Door {
        home: Vec3,
        by: Vec3,
        time: f32,
        /// Насколько открыта: 0 — закрыта, 1 — открыта.
        amount: f32,
        /// Куда едет: открываться или закрываться.
        opening: bool,
    },
    /// Лента (9.18): скорость груза, когда включена.
    Belt {
        velocity: Vec3,
        on: bool,
    },
    /// Мотор (9.18): где стоит, градусы в секунду и нынешний поворот.
    Motor {
        home: Vec3,
        spin: Vec3,
        turn: Vec3,
        on: bool,
    },
}

/// Предмет-деталь логики: номер предмета, тело, что это.
#[derive(Clone, Debug)]
pub(super) struct Part {
    pub(super) object: usize,
    pub(super) name: String,
    pub(super) turn: [f32; 3],
    pub(super) id: BodyId3,
    pub(super) kind: PartKind,
}

impl Part {
    /// Место и поворот для кадра — у тех, кто двигается (дверь, мотор).
    pub(super) fn place(&self) -> Option<(Vec3, [f32; 3])> {
        match self.kind {
            PartKind::Door {
                home, by, amount, ..
            } => Some((home + by * amount, self.turn)),
            PartKind::Motor { home, turn, .. } => Some((home, turn.to_array())),
            PartKind::Button { .. } | PartKind::Belt { .. } => None,
        }
    }

    /// Состояние для подписи отладочного показа.
    pub(super) fn state(&self) -> &'static str {
        match self.kind {
            PartKind::Button { pressed: true, .. } => "нажата",
            PartKind::Button { .. } => "отпущена",
            PartKind::Door { amount, .. } if amount >= 1.0 => "открыта",
            PartKind::Door { amount, .. } if amount <= 0.0 => "закрыта",
            PartKind::Door { opening: true, .. } => "открывается",
            PartKind::Door { .. } => "закрывается",
            PartKind::Belt { on: true, .. } => "едет",
            PartKind::Belt { .. } => "стоит",
            PartKind::Motor { on: true, .. } => "крутится",
            PartKind::Motor { .. } => "стоит",
        }
    }

    pub(super) fn moving(&self) -> bool {
        match self.kind {
            PartKind::Door {
                amount, opening, ..
            } => (opening && amount < 1.0) || (!opening && amount > 0.0),
            PartKind::Motor { spin, on, .. } => on && spin != Vec3::ZERO,
            PartKind::Button { .. } | PartKind::Belt { .. } => false,
        }
    }
}

/// Связь детали с сюжетом (С.2в): деталь, связь из файла, прошлый ответ условия (нет —
/// ещё не считалось) и показана ли уже ошибка условия.
#[derive(Clone, Debug)]
pub(super) struct StoryLink3 {
    part: usize,
    link: reyvec_frame::StoryLink,
    last: Option<bool>,
    failed: bool,
}

/// Сигнал детали логики 3D: имя предмета и что случилось (для подсказок и проверок).
#[derive(Clone, Debug, PartialEq)]
pub struct Event3 {
    pub name: String,
    pub signal: Signal,
}

/// Сколько секунд провод светится после сигнала в отладочном показе (9.19).
pub const WIRE_FLASH: f32 = 1.0;

/// Отладочный показ сцены «3D» (9.19): отрезки физики и проводов, подписи деталей.
#[derive(Clone, Debug, Default)]
pub struct SpaceDebug {
    pub lines: DebugLines<Line3>,
    /// Над деталью логики: где (м) и что написать — имя и состояние.
    pub labels: Vec<([f32; 3], String)>,
}

/// Как далеко дотягивается E (9.17б), м от глаз.
pub const REACH: f32 = 2.5;

impl SpacePhysics {
    /// Логика кадра (9.17б): плиты, отложенные провода, двери.
    pub(super) fn logic(&mut self, dt: f32) {
        for f in &mut self.flash {
            *f = (*f - dt).max(0.0);
        }
        self.receive_far();
        for k in 0..self.parts.len() {
            if let PartKind::Button {
                mode: ButtonMode::Plate,
                pressed,
            } = self.parts[k].kind
            {
                let on = self.world.anything_on(self.parts[k].id);
                if on != pressed {
                    self.parts[k].kind = PartKind::Button {
                        mode: ButtonMode::Plate,
                        pressed: on,
                    };
                    self.signal(
                        k,
                        if on {
                            Signal::Pressed
                        } else {
                            Signal::Released
                        },
                    );
                }
            }
        }
        let mut due = Vec::new();
        self.pending
            .retain_mut(|(left, target, action, from, signal)| {
                *left -= dt;
                if *left <= 0.0 {
                    due.push((*target, *action, *from, *signal));
                    false
                } else {
                    true
                }
            });
        for (target, action, from, signal) in due {
            self.act(target, action, from, signal);
        }
        for part in &mut self.parts {
            if let PartKind::Motor {
                home,
                spin,
                turn,
                on: true,
            } = &mut part.kind
                && *spin != Vec3::ZERO
            {
                // Градусы держим в пределах круга: за долгую игру не растут.
                *turn = (*turn + *spin * dt).map(|a| a.rem_euclid(360.0));
                let (at, t) = (*home, *turn);
                self.world
                    .move_kinematic_turned(part.id, at.to_array(), xyzw(quat(t.to_array())));
            }
        }
        for k in 0..self.parts.len() {
            let part = &mut self.parts[k];
            let PartKind::Door {
                time,
                amount,
                opening,
                ..
            } = &mut part.kind
            else {
                continue;
            };
            let was = *amount;
            let step = dt / time.max(1e-3);
            *amount = if *opening {
                (*amount + step).min(1.0)
            } else {
                (*amount - step).max(0.0)
            };
            if *amount == was {
                continue;
            }
            let done = match (*opening, *amount) {
                (true, a) if a >= 1.0 => Some(Signal::Opened),
                (false, a) if a <= 0.0 => Some(Signal::Closed),
                _ => None,
            };
            if let Some((at, _)) = part.place() {
                let id = part.id;
                self.world.move_kinematic(id, at.to_array());
            }
            if let Some(signal) = done {
                self.signal(k, signal);
            }
        }
        self.story_links();
        self.run_scripts(dt);
    }

    /// Деталь `k` подала сигнал: провода с него.
    pub(super) fn signal(&mut self, k: usize, signal: Signal) {
        self.events.push(Event3 {
            name: self.parts[k].name.clone(),
            signal,
        });
        self.tell_story(k, signal);
        self.fire(self.parts[k].object, signal);
    }

    /// Провода с предмета `object` (номер в файле) на сигнал `signal`: деталь, «Место»
    /// (`Used`) или враг (`Broken`).
    pub(super) fn fire(&mut self, object: usize, signal: Signal) {
        let k = object;
        self.flash.resize(self.wires.len(), 0.0);
        let wires: Vec<_> = self
            .wires
            .iter()
            .enumerate()
            .filter(|(_, w)| w.0 == k && w.1 == signal)
            .map(|(n, w)| (n, w.2, w.3, w.4))
            .collect();
        for (n, target, action, after) in wires {
            self.flash[n] = WIRE_FLASH;
            if after > 0.0 {
                self.pending.push((after, target, action, k, signal));
            } else {
                self.act(target, action, k, signal);
            }
        }
    }

    /// Провод с предмета `from` (номер в файле) делает `action` с `target`.
    pub(super) fn act(&mut self, target: Target, action: WireAction, from: usize, signal: Signal) {
        let target = match target {
            Target::Part(k) => k,
            Target::Object(o) => {
                self.set_hidden(o, action == WireAction::Hide);
                return;
            }
            Target::Script(k) => {
                let from = self.names[from].clone();
                if let Some(s) = self.scripts.as_mut() {
                    s.send(k, &format!("{signal:?}"), &from);
                }
                return;
            }
            Target::Far(k) => {
                if let (Some(mail), Some((part, to))) = (&self.mail, self.far.get(k)) {
                    mail.send(part, to, action, signal, &self.names[from]);
                }
                return;
            }
        };
        self.act_on(target, action);
    }

    /// Действие провода с деталью `target`: дверь, лента, мотор.
    fn act_on(&mut self, target: usize, action: WireAction) {
        let id = self.parts[target].id;
        let switch = |on: bool| match action {
            WireAction::Open | WireAction::Start => true,
            WireAction::Close | WireAction::Stop => false,
            // Других действий в объёме нет: их не принимает чтение файла.
            _ => !on,
        };
        match &mut self.parts[target].kind {
            PartKind::Door { opening, .. } => *opening = switch(*opening),
            PartKind::Belt { velocity, on } => {
                *on = switch(*on);
                let v = if *on { *velocity } else { Vec3::ZERO };
                self.world.set_belt(id, v.to_array());
            }
            PartKind::Motor { on, .. } => *on = switch(*on),
            PartKind::Button { .. } => {}
        }
    }

    /// Связи с сюжетом из файла (С.2в) и свой сюжет: папка `story/` рядом со сценой или
    /// выше. Свой сюжет нужен, только когда объём играет без листа (у листа он главный).
    pub(super) fn load_story(&mut self, scene: &reyvec_space::SpaceScene) {
        for (k, part) in self.parts.iter().enumerate() {
            for link in &scene.objects()[part.object].story {
                self.story_links.push(StoryLink3 {
                    part: k,
                    link: link.clone(),
                    last: None,
                    failed: false,
                });
            }
        }
        let Some(dir) = scene.dir.as_deref().and_then(crate::world::find_story_dir) else {
            return;
        };
        let (story, problems) = reyvec_story::Story::load_dir(&dir);
        for p in &problems {
            tracing::warn!("сюжет (объём): {} {}: {}", p.file, p.place, p.text);
        }
        self.own_story = Some(std::sync::Arc::new(std::sync::Mutex::new(
            reyvec_script::StoryHost::new(story),
        )));
    }

    /// Сюжет, который слышит объём: сюжет листа с почты, иначе свой.
    pub fn story(&self) -> Option<reyvec_script::SharedStory> {
        self.mail
            .as_ref()
            .and_then(|m| m.post.story())
            .or_else(|| self.own_story.clone())
    }

    /// Сюжет слышит сигналы деталей (С.2в): задания, которые ждут «Pressed от рычаг»,
    /// идут дальше, как от предметов листа.
    fn tell_story(&self, k: usize, signal: Signal) {
        let Some(host) = self.story() else {
            return;
        };
        // Задание может звать деталь просто по имени или полным именем «объём/имя».
        let short = self.parts[k].name.clone();
        let full = format!("{}/{short}", reyvec_frame::SPACE_NAME);
        let mut h = reyvec_script::lock_story(&host);
        let ears = h.story.scene_ears();
        let names: Vec<&String> = [&short, &full]
            .into_iter()
            .filter(|n| ears.iter().any(|e| e.is(signal.name(), n)))
            .collect();
        if names.is_empty() {
            return;
        }
        let names: Vec<String> = names.into_iter().cloned().collect();
        let reyvec_script::StoryHost { story, state, .. } = &mut *h;
        let mut problems = Vec::new();
        for name in names {
            if let Err(e) = story.scene_event(state, signal.name(), &name) {
                problems.push(format!("событие {} «{name}»: {e}", signal.name()));
            }
        }
        for p in problems {
            h.problem(p);
        }
    }

    /// Условия связей с сюжетом (С.2в): перемена ответа — действие с деталью, как у
    /// предметов листа (`story_links` в `world/signals.rs`).
    fn story_links(&mut self) {
        if self.story_links.is_empty() {
            return;
        }
        let Some(host) = self.story() else {
            return;
        };
        let mut acts = Vec::new();
        {
            let mut h = reyvec_script::lock_story(&host);
            let mut problems = Vec::new();
            let reyvec_script::StoryHost { story, state, .. } = &mut *h;
            for (i, l) in self.story_links.iter_mut().enumerate() {
                match story.eval(&l.link.when, state) {
                    Ok(now) => {
                        l.failed = false;
                        let was = l.last.replace(now);
                        if was == Some(now) {
                            continue;
                        }
                        if now {
                            acts.push((l.part, l.link.action));
                        } else if was == Some(true)
                            && let Some(a) = l.link.otherwise
                        {
                            acts.push((l.part, a));
                        }
                    }
                    Err(err) if !l.failed => {
                        l.failed = true;
                        problems.push(format!(
                            "предмет «{}» (объём), связь с сюжетом {}: {err}",
                            self.parts[l.part].name,
                            i + 1
                        ));
                    }
                    Err(_) => {}
                }
            }
            for p in problems {
                h.problem(p);
            }
        }
        for (k, a) in acts {
            self.act_on(k, a);
        }
    }

    /// Забыть прошлые ответы связей с сюжетом: верные условия сделают своё ещё раз (после
    /// загрузки сохранения).
    pub(super) fn forget_story_answers(&mut self) {
        for l in &mut self.story_links {
            l.last = None;
        }
    }

    /// Ящик объёма на почте частей мира (шаг С.2): провода к листам и обратно.
    pub fn set_mailbox(&mut self, mail: Option<crate::bridge::Mailbox>) {
        self.mail = mail;
    }

    /// Письма объёму (С.2): провода с листов делают с деталями и скриптами объёма то же,
    /// что провода внутри него.
    fn receive_far(&mut self) {
        let Some(mail) = self.mail.clone() else {
            return;
        };
        for far in mail.take() {
            if far.action == WireAction::Signal {
                let script = self.scripts.as_mut().and_then(|s| {
                    let k = s.by_name(&far.to)?;
                    Some((s, k))
                });
                match script {
                    Some((s, k)) => s.send(k, &format!("{:?}", far.signal), &far.from),
                    None => mail.problem(&far, "в объёме нет предмета со скриптом"),
                }
                continue;
            }
            let Some(k) = self.parts.iter().position(|p| p.name == far.to) else {
                mail.problem(
                    &far,
                    "в объёме нет кнопки, двери, ленты или мотора с таким именем",
                );
                continue;
            };
            let fits = matches!(
                (&self.parts[k].kind, far.action),
                (
                    PartKind::Door { .. },
                    WireAction::Open | WireAction::Close | WireAction::Toggle,
                ) | (
                    PartKind::Belt { .. } | PartKind::Motor { .. },
                    WireAction::Start | WireAction::Stop | WireAction::Toggle,
                )
            );
            if fits {
                self.act_on(k, far.action);
            } else {
                mail.problem(
                    &far,
                    "в объёме двери понимают Open, Close, Toggle; ленты и моторы — Start, Stop, Toggle",
                );
            }
        }
    }

    /// E (9.17б): нажать кнопку, на которую смотрят глаза `eye` по `dir`, не дальше
    /// [`REACH`]. Возвращает имя нажатой кнопки; плиту рукой не нажать.
    pub fn press(&mut self, eye: [f32; 3], dir: [f32; 3]) -> Option<String> {
        let (id, _) = self.world.cast_ray(eye, dir, REACH)?;
        let k = self.parts.iter().position(|p| p.id == id)?;
        let PartKind::Button { mode, pressed } = self.parts[k].kind else {
            return None;
        };
        let signal = match mode {
            ButtonMode::Plate => return None,
            ButtonMode::Push => Signal::Pressed,
            ButtonMode::Switch if pressed => Signal::Released,
            ButtonMode::Switch => Signal::Pressed,
        };
        if mode == ButtonMode::Switch {
            self.parts[k].kind = PartKind::Button {
                mode,
                pressed: !pressed,
            };
        }
        self.signal(k, signal);
        Some(self.parts[k].name.clone())
    }

    /// Отладочный показ (9.19): формы тел ближе `radius` к `eye`, касания, человечек,
    /// провода логики (только что сработавший светится [`WIRE_FLASH`] секунд) и
    /// подписи деталей с их состоянием.
    pub fn debug_view(&self, eye: [f32; 3], radius: f32) -> SpaceDebug {
        let mut lines = self.world.debug_lines(eye, radius);
        let at = |k: usize| self.world.place(self.parts[k].id).map(|(p, _)| p);
        for (n, w) in self.wires.iter().enumerate() {
            let to = match w.2 {
                Target::Part(k) => at(k),
                Target::Object(o) => Some(self.object_now(o).0.to_array()),
                // Провод на лист: его конец рисует вид листа, а не объём.
                Target::Far(_) => None,
                Target::Script(k) => self.scripts.as_ref().and_then(|s| {
                    let object = s.object_of(k)?;
                    Some(self.object_now(object).0.to_array())
                }),
            };
            let (Some(a), Some(b)) = (Some(self.object_now(w.0).0.to_array()), to) else {
                continue;
            };
            let live = self.flash.get(n).is_some_and(|&f| f > 0.0);
            lines.lines.push(Line3 {
                a,
                b,
                kind: if live {
                    DebugKind::WireLive
                } else {
                    DebugKind::Wire
                },
            });
        }
        let labels = self
            .parts
            .iter()
            .enumerate()
            .filter_map(|(k, p)| {
                let a = at(k)?;
                let near = Vec3::from_array(a).distance(Vec3::from_array(eye)) <= radius;
                near.then(|| {
                    (
                        [a[0], a[1] + 0.25, a[2]],
                        format!("{}: {}", p.name, p.state()),
                    )
                })
            })
            .collect();
        SpaceDebug { lines, labels }
    }

    /// Сигналы деталей с прошлого вызова.
    pub fn take_events(&mut self) -> Vec<Event3> {
        std::mem::take(&mut self.events)
    }
}
