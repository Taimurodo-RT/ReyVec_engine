//! Скрипты Luau в сцене «3D» (10.4): те же `update(me, hero, dt)`, обработчики и таблица
//! `scene`, что в 2D.
//!
//! `me` знает место и скорость предмета по трём осям (`x`, `y`, `z`, `vx`, `vy`, `vz`),
//! `hero` — человечка (ступни; без человечка все нули). Скрипт может:
//! - записать в `me.x`, `me.y`, `me.z` новое место предмета без тела и не детали — так
//!   ездят табло, лампы, метки. Для физики такой предмет пустое место, как предметы с
//!   `bob`, `circle`, `spin`;
//! - `scene.open`, `scene.close`, `scene.toggle` — дверь, а ленту и мотор включить,
//!   выключить, переключить;
//! - `scene.push(тело, vx, vy, vz)` — толкнуть тело;
//! - `scene.signal(предмет, "имя")` — `on_signal` скрипта другого предмета;
//! - получать `on_signal(me, сигнал, от кого)` от провода `do: Signal`.
//!
//! Чего в 3D пока нет: свойства (`scene.set` меняет только то, что видят скрипты),
//! `scene.hide`, заготовки, звуки, тряска, луч. Такие вызовы не ломают скрипт: движок
//! один раз пишет в журнал, что в 3D это не работает.

use glam::Vec3;
use reyvec_script::{Actor, ActorIn, HeroIn, SceneCommand, ScriptEvent, Scripts, ViewItem};
use reyvec_space::{ObjectPlace, SpaceScene};

use super::{PartKind, SpacePhysics, Target};

/// Раз в столько шагов скрипты проверяют, не правили ли их файлы (раз в секунду).
const CHECK_STEPS: u32 = 60;

/// Предмет со скриптом.
struct ScriptActor {
    object: usize,
    name: String,
    actor: Actor,
    /// Место, если скрипт двигает предмет сам (не тело и не деталь).
    at: Vec3,
    turn: [f32; 3],
    /// Скрипт сдвинул предмет в последнем шаге.
    moved: bool,
    /// Тело физики предмета, если есть.
    body: bool,
    /// Сигналы к обработчику: имя, от кого.
    inbox: Vec<(String, String)>,
}

/// Скрипты сцены «3D».
pub(super) struct ScriptSys {
    scripts: Scripts,
    actors: Vec<ScriptActor>,
    /// Имена и места из файла всех предметов (для `scene.find`).
    names: Vec<String>,
    homes: Vec<Vec3>,
    until_check: u32,
    time: f64,
    /// Сглаженное время скриптов за шаг, мс.
    step_ms: f64,
    /// Что уже сказали в журнал о вызовах, которых в 3D нет.
    warned: Vec<&'static str>,
}

impl ScriptSys {
    /// Скрипты предметов сцены; `None` — их нет.
    pub(super) fn new(scene: &SpaceScene, physics: &SpacePhysics) -> Option<Self> {
        let objects = scene.objects();
        if objects.iter().all(|o| o.script.is_none()) {
            return None;
        }
        let mut scripts = Scripts::new();
        let mut actors = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            let Some(file) = &o.script else {
                continue;
            };
            let path = match &scene.dir {
                Some(dir) => dir.join(file),
                None => std::path::PathBuf::from(file),
            };
            let id = scripts.load(&path);
            let Some(actor) = scripts.actor(id) else {
                continue;
            };
            scripts.set_actor_name(&actor, &o.name, i as u64);
            actors.push(ScriptActor {
                object: i,
                name: o.name.clone(),
                actor,
                at: Vec3::from(o.at),
                turn: o.turn,
                moved: false,
                body: physics.bodies.iter().any(|&(object, _)| object == i),
                inbox: Vec::new(),
            });
        }
        for e in scripts.errors() {
            tracing::warn!("Скрипт 3D: {e}");
        }
        Some(Self {
            scripts,
            actors,
            names: objects.iter().map(|o| o.name.clone()).collect(),
            homes: objects.iter().map(|o| Vec3::from(o.at)).collect(),
            until_check: CHECK_STEPS,
            time: 0.0,
            step_ms: 0.0,
            warned: Vec::new(),
        })
    }

    /// Номер скрипта предмета с именем `name`.
    pub(super) fn by_name(&self, name: &str) -> Option<usize> {
        self.actors.iter().position(|a| a.name == name)
    }

    /// Предмет скрипта `k`.
    pub(super) fn object_of(&self, k: usize) -> Option<usize> {
        self.actors.get(k).map(|a| a.object)
    }

    /// Сигнал скрипту `k`: его `on_signal(me, name, from)` в начале следующего шага скриптов.
    pub(super) fn send(&mut self, k: usize, name: &str, from: &str) {
        if let Some(a) = self.actors.get_mut(k) {
            a.inbox.push((name.to_owned(), from.to_owned()));
        }
    }

    /// Места предметов, которые скрипты двигают сами.
    pub(super) fn places(&self) -> impl Iterator<Item = ObjectPlace> + '_ {
        self.actors
            .iter()
            .filter(|a| !a.body && a.at != self.homes[a.object])
            .map(|a| ObjectPlace {
                object: a.object,
                at: a.at.to_array(),
                turn: a.turn,
                still: !a.moved,
            })
    }

    /// Сколько скриптов и время их шага, мс.
    pub(super) fn stats(&self) -> (usize, f64) {
        (self.actors.len(), self.step_ms)
    }

    /// Тексты ошибок скриптов (для панели и проверок).
    pub(super) fn errors(&self) -> Vec<String> {
        self.scripts.errors()
    }

    fn warn_once(&mut self, what: &'static str) {
        if !self.warned.contains(&what) {
            self.warned.push(what);
            tracing::warn!("Скрипт 3D: {what} в 3D-сцене пока не работает");
        }
    }
}

impl SpacePhysics {
    /// Где предмет `object` сейчас и его скорость.
    pub(super) fn object_now(&self, object: usize) -> (Vec3, Vec3) {
        self.object_with(self.scripts.as_ref(), object)
    }

    /// То же, но со скриптами в руках (в шаге скриптов они вынуты из `self`).
    fn object_with(&self, s: Option<&ScriptSys>, object: usize) -> (Vec3, Vec3) {
        if let Some(&(_, id)) = self.bodies.iter().find(|(o, _)| *o == object) {
            let at = self
                .world
                .place(id)
                .map_or(Vec3::ZERO, |(a, _)| Vec3::from(a));
            let v = self.world.velocity(id).map_or(Vec3::ZERO, Vec3::from);
            return (at, v);
        }
        if let Some(p) = self.parts.iter().find(|p| p.object == object) {
            let at = p
                .place()
                .map_or_else(
                    || self.world.place(p.id).map(|(a, _)| Vec3::from(a)),
                    |(a, _)| Some(a),
                )
                .unwrap_or(Vec3::ZERO);
            return (at, Vec3::ZERO);
        }
        let at = s
            .and_then(|s| s.actors.iter().find(|a| a.object == object).map(|a| a.at))
            .or_else(|| s.map(|s| s.homes[object]))
            .unwrap_or(Vec3::ZERO);
        (at, Vec3::ZERO)
    }

    /// Шаг скриптов (в конце логики шага): вид сцены, обработчики, `update`, команды.
    pub(super) fn run_scripts(&mut self, dt: f32) {
        let Some(mut sys) = self.scripts.take() else {
            return;
        };
        let started = std::time::Instant::now();
        sys.time += f64::from(dt);
        sys.until_check = sys.until_check.saturating_sub(1);
        if sys.until_check == 0 {
            sys.until_check = CHECK_STEPS;
            if sys.scripts.reload_changed() > 0 {
                for e in sys.scripts.errors() {
                    tracing::warn!("Скрипт 3D: {e}");
                }
            }
        }
        // Вид сцены: все предметы с именем.
        let items: Vec<ViewItem> = sys
            .names
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_empty())
            .map(|(i, name)| {
                let (at, _) = self.object_with(Some(&sys), i);
                let part = self.parts.iter().find(|p| p.object == i);
                ViewItem {
                    id: i as u64,
                    name: name.clone(),
                    at: [f64::from(at.x), f64::from(at.y)],
                    z: f64::from(at.z),
                    door: part.is_some_and(|p| {
                        matches!(
                            p.kind,
                            PartKind::Door { .. } | PartKind::Belt { .. } | PartKind::Motor { .. }
                        )
                    }),
                    body: self.bodies.iter().any(|&(o, _)| o == i),
                    scripted: sys.actors.iter().any(|a| a.object == i),
                    ..ViewItem::default()
                }
            })
            .collect();
        {
            let view = sys.scripts.view().clone();
            let mut v = view.lock().unwrap_or_else(|e| e.into_inner());
            v.set_items(items);
        }
        let hero = match self.walker.and_then(|w| self.world.walker_feet(w)) {
            Some((feet, _)) => HeroIn {
                x: f64::from(feet[0]),
                y: f64::from(feet[1]),
                z: f64::from(feet[2]),
                ..HeroIn::default()
            },
            None => HeroIn::default(),
        };
        for k in 0..sys.actors.len() {
            let object = sys.actors[k].object;
            let (at, vel) = self.object_with(Some(&sys), object);
            for (name, from) in std::mem::take(&mut sys.actors[k].inbox) {
                let event = ScriptEvent::Signal { name, from };
                sys.scripts
                    .event(&sys.actors[k].actor, &event, &hero, sys.time);
            }
            let input = ActorIn {
                x: f64::from(at.x),
                y: f64::from(at.y),
                z: f64::from(at.z),
                vx: f64::from(vel.x),
                vy: f64::from(vel.y),
                vz: f64::from(vel.z),
                alive: true,
                time: sys.time,
                ..ActorIn::default()
            };
            let out = sys
                .scripts
                .run(&sys.actors[k].actor, &input, &hero, f64::from(dt));
            let a = &mut sys.actors[k];
            let movable = !a.body && !self.parts.iter().any(|p| p.object == object);
            let next = Vec3::new(
                out.x.unwrap_or(input.x) as f32,
                out.y.unwrap_or(input.y) as f32,
                out.z.unwrap_or(input.z) as f32,
            );
            a.moved = movable && next.is_finite() && next != a.at;
            if a.moved {
                a.at = next;
            }
        }
        let commands = {
            let view = sys.scripts.view().clone();
            let mut v = view.lock().unwrap_or_else(|e| e.into_inner());
            v.take_commands()
        };
        for c in commands {
            match c {
                SceneCommand::Door { id, open } => {
                    let Some(k) = self.parts.iter().position(|p| p.object as u64 == id) else {
                        continue;
                    };
                    let action = match open {
                        Some(true) => reyvec_space::Wire3Action::Open,
                        Some(false) => reyvec_space::Wire3Action::Close,
                        None => reyvec_space::Wire3Action::Toggle,
                    };
                    // Лента и мотор понимают Start/Stop: открыть — включить.
                    let action = match (&self.parts[k].kind, action) {
                        (PartKind::Door { .. }, a) => a,
                        (_, reyvec_space::Wire3Action::Open) => reyvec_space::Wire3Action::Start,
                        (_, reyvec_space::Wire3Action::Close) => reyvec_space::Wire3Action::Stop,
                        (_, a) => a,
                    };
                    self.act(Target::Part(k), action, k, reyvec_space::Signal3::Pressed);
                }
                SceneCommand::Push { id, vel } => {
                    if let Some(&(_, body)) = self.bodies.iter().find(|(o, _)| *o as u64 == id) {
                        self.world
                            .push(body, [vel[0] as f32, vel[1] as f32, vel[2] as f32]);
                    }
                }
                SceneCommand::Signal { id, name, from } => {
                    if let Some(k) = sys.actors.iter().position(|a| a.object as u64 == id) {
                        sys.send(k, &name, &from);
                    }
                }
                SceneCommand::Set { .. } => sys.warn_once("scene.set (свойства)"),
                SceneCommand::Show { .. } => sys.warn_once("scene.show и scene.hide"),
                SceneCommand::Spawn { .. } => sys.warn_once("scene.spawn"),
                SceneCommand::Cue { .. } => sys.warn_once("scene.sound и scene.burst"),
                SceneCommand::Shake { .. } => sys.warn_once("scene.shake"),
                SceneCommand::Dig { .. } => {
                    sys.warn_once("scene.dig и scene.fill с тремя числами (в 3D — x, y, z, радиус)")
                }
                // Земля 3D (10.17): правка своей карты и кусков физики; рисование возьмёт
                // её из очереди правок.
                SceneCommand::Dig3 { at, r, fill } => {
                    let edit = reyvec_terrain::TerrainEdit::Brush {
                        brush: if fill {
                            reyvec_terrain::Brush::Fill
                        } else {
                            reyvec_terrain::Brush::Dig
                        },
                        at: at.map(|v| v as f32),
                        radius: r as f32,
                        strength: 0.0,
                    };
                    match self.edit_terrain(&edit) {
                        Ok(true) => self.terrain_edits.push(edit),
                        Ok(false) => {}
                        Err(e) => tracing::warn!("Скрипт 3D: земля не перестроилась: {e}"),
                    }
                }
            }
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        sys.step_ms = if sys.step_ms == 0.0 {
            ms
        } else {
            sys.step_ms * 0.95 + ms * 0.05
        };
        self.scripts = Some(sys);
    }
}
