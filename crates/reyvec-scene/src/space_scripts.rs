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
//! - свойства и метки (С.2д): `props` и `tags` из файла видны в `me.props`, `me.tags`,
//!   `scene.get`, `scene.tagged`; `scene.set` меняет свойство для всех скриптов, и оно
//!   попадает в сохранение;
//! - сюжет и данные (С.2д): таблицы `story`, `quest` и `data`, как на листе. Сюжет у
//!   мира один: в мире из файла уровня — сюжет листа.
//!
//! `scene.hide` и `scene.show` (С.6) прячут и возвращают предмет: спрятанный не рисуется
//! и ни с чем не сталкивается.
//!
//! `scene.ray(x, y, z, dx, dy, dz, длина)` (С.6б) — луч в объёме: `{ x, y, z, nx, ny, nz,
//! dist, name, id }` или `nil`. Видит тела, детали, неподвижные предметы и землю;
//! человечка и спрятанное не видит.
//!
//! `scene.sound("hit", x, y, сила)` и `scene.shake(размах, секунды)` (С.6в) — те же звуки
//! и та же тряска камеры, что на листе (размах — в метрах).
//!
//! `scene.camera("имя", секунды)` (Кам.1) — кадр показывает камеру уровня из `cameras`
//! сцены, переход за столько секунд; `scene.camera()` — обратно к камере героя.
//!
//! `scene.acoustics("cave", {echo = 0.6})` (Зф.2) — акустика сцены, как на листе;
//! `scene.acoustics()` — снова как в файле. Зоны `sound_zones` и вода важнее её.
//!
//! `scene.spawn("образец", x, y, z, vx, vy, vz)` (С.6г) бросает в мир копию предмета с
//! телом и полем `spawn` в файле.
//!
//! Чего в 3D пока нет: частицы (`scene.burst`) — их нет в кадре 3D. Такой вызов не
//! ломает скрипт: движок один раз пишет в журнал, что в 3D это не работает.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::{Prop, PropScript as _};
use glam::Vec3;
use reyvec_game::physics3d::{BodyId3, Physics3D};
use reyvec_script::{
    Actor, ActorIn, HeroIn, PropValue, SceneCommand, ScriptEvent, Scripts, ViewItem,
};
use reyvec_space::{ObjectPlace, SpaceScene};

use super::{PartKind, SpacePhysics, Target};

/// Раз в столько шагов скрипты проверяют, не правили ли их файлы (раз в секунду).
const CHECK_STEPS: u32 = 60;

/// Предмет со скриптом.
struct ScriptActor {
    object: usize,
    name: String,
    /// Поведения предмета по порядку (ЛА.2), не пусто.
    actors: Vec<Actor>,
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
    /// Свойства и метки предметов по номеру (С.2д): из файла, потом `scene.set`.
    pub(super) props: Vec<BTreeMap<String, Prop>>,
    tags: Vec<Vec<String>>,
    until_check: u32,
    time: f64,
    /// Сглаженное время скриптов за шаг, мс.
    step_ms: f64,
    /// Что уже сказали в журнал о вызовах, которых в 3D нет.
    warned: Vec<&'static str>,
    /// Пустой мир-заглушка на время, пока настоящий отдан лучу (`lend_world`).
    spare: Option<Physics3D>,
    /// Таблицы «Данные» на лету (Д.15): поменялся файл — скрипты получают новые.
    data: Option<crate::world::live::FolderWatch>,
}

impl ScriptSys {
    /// Память игры скриптов сцены (Жн.24: умения героя).
    pub(super) fn progress(&self) -> &reyvec_script::SharedProgress {
        self.scripts.progress()
    }

    /// Скрипты предметов сцены; `None` — их нет.
    pub(super) fn new(scene: &SpaceScene, physics: &SpacePhysics) -> Option<Self> {
        let objects = scene.objects();
        if objects.iter().all(|o| !o.has_script()) {
            return None;
        }
        let mut scripts = Scripts::new();
        // Данные игры (Д.3): папка `data/` рядом со сценой или выше, как у листа.
        let data_dir = scene.dir.as_deref().and_then(crate::world::find_data_dir);
        if let Some(dir) = &data_dir {
            crate::world::live::load_data(&mut scripts, dir);
        }
        let mut actors = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            // Поведения (ЛА.2): у каждого своя `me`, `props` и `tags` общие. Список
            // проверен при чтении файла.
            let list = o.behaviour_list().unwrap_or_default();
            let props: Vec<(String, PropValue)> = o
                .props
                .iter()
                .map(|(k, v)| (k.clone(), v.script()))
                .collect();
            let mut own: Vec<Actor> = Vec::new();
            for b in &list {
                let path = reyvec_files::path_of(scene.dir.as_deref(), &b.file);
                let id = scripts.load(&path);
                let actor = match own.first() {
                    Some(first) => scripts.actor_beside(id, first),
                    None => scripts.actor(id),
                };
                let Some(actor) = actor else { continue };
                if own.is_empty() {
                    scripts.set_actor_name(&actor, &o.name, i as u64);
                    scripts.set_props(&actor, &props, &o.tags);
                }
                let level: Vec<(String, PropValue)> = b
                    .params
                    .iter()
                    .map(|(k, v)| (k.clone(), v.script()))
                    .collect();
                // Не тот вид — в ошибках скриптов (их положил set_params), как у листа.
                for p in scripts.set_params(&actor, &level) {
                    if !p.is_error() {
                        tracing::warn!("Скрипт 3D: {}, {}: {p}", o.name, b.file);
                    }
                }
                own.push(actor);
            }
            if own.is_empty() {
                continue;
            }
            actors.push(ScriptActor {
                object: i,
                name: o.name.clone(),
                actors: own,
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
        // Имена откликов для `scene.sound` (С.6в): те же, что у листа.
        scripts
            .view()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cues = crate::Cue::NAMES.iter().map(|(n, _)| *n).collect();
        scripts
            .view()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sound_files = reyvec_frame::SOUND_EXTENSIONS;
        {
            let view = scripts.view().clone();
            let mut view = view.lock().unwrap_or_else(|e| e.into_inner());
            view.volume = true;
            view.spawners = scene.spawn_pools().iter().map(|p| p.name.clone()).collect();
        }
        Some(Self {
            scripts,
            actors,
            names: objects.iter().map(|o| o.name.clone()).collect(),
            homes: objects.iter().map(|o| Vec3::from(o.at)).collect(),
            props: objects.iter().map(|o| o.props.clone()).collect(),
            tags: objects.iter().map(|o| o.tags.clone()).collect(),
            until_check: CHECK_STEPS,
            time: 0.0,
            step_ms: 0.0,
            warned: Vec::new(),
            spare: None,
            data: data_dir
                .map(|d| crate::world::live::FolderWatch::new(&d, reyvec_data::is_table_file)),
        })
    }

    /// Свойства из сохранения (С.2д): у предметов из списка — ровно они, у остальных —
    /// пусто; `me.props` скриптов — заново.
    pub(super) fn load_props(&mut self, saved: &[(usize, String, BTreeMap<String, Prop>)]) {
        for p in &mut self.props {
            p.clear();
        }
        for (object, _, props) in saved {
            if let Some(p) = self.props.get_mut(*object) {
                p.clone_from(props);
            }
        }
        for a in &self.actors {
            let props: Vec<_> = self.props[a.object]
                .iter()
                .map(|(k, v)| (k.clone(), v.script()))
                .collect();
            // props и tags общие у поведений предмета: хватит первого.
            if let Some(first) = a.actors.first() {
                self.scripts.set_props(first, &props, &self.tags[a.object]);
            }
        }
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

    /// Луч скриптам (С.6б): на время шага скриптов мир столкновений уходит в общий
    /// ящик, из которого его читает `scene.ray`; на его месте — пустой запасной. После
    /// шага мир возвращается (`run_scripts`).
    fn lend_world(&mut self, sys: &mut ScriptSys) -> Arc<Mutex<Option<Physics3D>>> {
        let mut names: Vec<(BodyId3, u64, String)> = Vec::new();
        let owners = self
            .bodies
            .iter()
            .chain(&self.fixed_of)
            .copied()
            .chain(self.parts.iter().map(|p| (p.object, p.id)));
        for (object, id) in owners {
            if let Some(name) = sys.names.get(object).filter(|n| !n.is_empty()) {
                names.push((id, object as u64, name.clone()));
            }
        }
        let spare = sys.spare.take().unwrap_or_else(|| Physics3D::new(0.0));
        let lent = Arc::new(Mutex::new(Some(std::mem::replace(&mut self.world, spare))));
        let world = Arc::clone(&lent);
        let ray: reyvec_script::Ray3Fn = Box::new(move |at, dir, max| {
            let guard = world.lock().unwrap_or_else(|e| e.into_inner());
            let from = at.map(|v| v as f32);
            let d = Vec3::from(dir.map(|v| v as f32)).normalize_or(Vec3::Z);
            let (body, dist, normal) = guard.as_ref()?.ray_hit(from, d.to_array(), max as f32)?;
            let hit = Vec3::from(from) + d * dist;
            Some(reyvec_script::Ray3Hit {
                at: hit.to_array().map(f64::from),
                normal: normal.map(f64::from),
                dist: f64::from(dist),
                item: body.and_then(|b| {
                    names
                        .iter()
                        .find(|(id, _, _)| *id == b)
                        .map(|(_, object, name)| (*object, name.clone()))
                }),
            })
        });
        let view = sys.scripts.view().clone();
        view.lock().unwrap_or_else(|e| e.into_inner()).ray3 = Some(ray);
        lent
    }

    /// Шаг скриптов (в конце логики шага): вид сцены, обработчики, `update`, команды.
    pub(super) fn run_scripts(&mut self, dt: f32) {
        let Some(mut sys) = self.scripts.take() else {
            return;
        };
        let started = std::time::Instant::now();
        // Сюжет мира (С.2д): тот, что слышит объём (с листа или свой).
        if let Some(story) = self.story() {
            sys.scripts.share_story(story);
        }
        sys.time += f64::from(dt);
        sys.until_check = sys.until_check.saturating_sub(1);
        if sys.until_check == 0 {
            sys.until_check = CHECK_STEPS;
            if let Some(w) = sys.data.as_mut()
                && w.changed()
            {
                tracing::info!("таблицы «Данные» поменялись (объём): перечитываю");
                crate::world::live::load_data(&mut sys.scripts, w.dir());
            }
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
                    rides: part.is_some_and(|p| {
                        matches!(p.kind, PartKind::Belt { .. } | PartKind::Motor { .. })
                    }),
                    body: self.bodies.iter().any(|&(o, _)| o == i),
                    scripted: sys.actors.iter().any(|a| a.object == i),
                    props: sys.props[i]
                        .iter()
                        .map(|(k, v)| (k.clone(), v.script()))
                        .collect(),
                    tags: sys.tags[i].clone(),
                    hidden: self.is_hidden(i),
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
        // Места предметов со скриптами: скрипты мир не двигают (их команды — после шага),
        // так что места можно узнать заранее и на время шага отдать мир лучу.
        let nows: Vec<(Vec3, Vec3)> = sys
            .actors
            .iter()
            .map(|a| self.object_with(Some(&sys), a.object))
            .collect();
        let lent = self.lend_world(&mut sys);
        for (k, &(at, vel)) in nows.iter().enumerate() {
            let object = sys.actors[k].object;
            let events: Vec<ScriptEvent> = std::mem::take(&mut sys.actors[k].inbox)
                .into_iter()
                .map(|(name, from)| ScriptEvent::Signal { name, from })
                .collect();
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
            let out = sys.scripts.step_object(
                &sys.actors[k].actors,
                &events,
                &input,
                &hero,
                f64::from(dt),
            );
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
            v.ray3 = None;
            v.take_commands()
        };
        if let Some(world) = lent.lock().unwrap_or_else(|e| e.into_inner()).take() {
            sys.spare = Some(std::mem::replace(&mut self.world, world));
        }
        for c in commands {
            match c {
                SceneCommand::Door { id, open } => {
                    let Some(k) = self.parts.iter().position(|p| p.object as u64 == id) else {
                        continue;
                    };
                    let action = match open {
                        Some(true) => reyvec_frame::WireAction::Open,
                        Some(false) => reyvec_frame::WireAction::Close,
                        None => reyvec_frame::WireAction::Toggle,
                    };
                    // Лента и мотор понимают Start/Stop: открыть — включить.
                    let action = match (&self.parts[k].kind, action) {
                        (PartKind::Door { .. }, a) => a,
                        (_, reyvec_frame::WireAction::Open) => reyvec_frame::WireAction::Start,
                        (_, reyvec_frame::WireAction::Close) => reyvec_frame::WireAction::Stop,
                        (_, a) => a,
                    };
                    self.act(
                        Target::Part(k),
                        action,
                        id as usize,
                        reyvec_frame::Signal::Pressed,
                    );
                }
                SceneCommand::Ride { id, run } => {
                    let Some(k) = self.parts.iter().position(|p| p.object as u64 == id) else {
                        continue;
                    };
                    let action = if run {
                        reyvec_frame::WireAction::Start
                    } else {
                        reyvec_frame::WireAction::Stop
                    };
                    self.act(
                        Target::Part(k),
                        action,
                        id as usize,
                        reyvec_frame::Signal::Pressed,
                    );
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
                SceneCommand::Set { id, key, value } => {
                    if let Some(props) = sys.props.get_mut(id as usize) {
                        match value {
                            Some(v) => {
                                props.insert(key, Prop::from_script(&v));
                            }
                            None => {
                                props.remove(&key);
                            }
                        }
                    }
                }
                SceneCommand::Show { id, shown } => self.set_hidden(id as usize, !shown),
                SceneCommand::Spawn { .. } | SceneCommand::Shoot { .. } => {}
                // Блоки (Кб.8): клетка меняет метку, сетка раскладывается заново.
                SceneCommand::Block { at, label } => {
                    let edit = reyvec_space::block_world::BlockEdit {
                        at: at.map(|v| v as f32),
                        label,
                    };
                    if let Err(e) = self.edit_blocks(&edit) {
                        tracing::warn!("Скрипт 3D: блоки не перестроились: {e}");
                    }
                }
                SceneCommand::Spawn3 { name, at, vel } => {
                    self.spawn(&name, at.map(|v| v as f32), vel.map(|v| v as f32));
                }
                SceneCommand::Cue {
                    cue,
                    at,
                    power,
                    dir,
                    sound,
                    burst,
                } => {
                    if burst {
                        sys.warn_once("scene.burst");
                    }
                    if sound && reyvec_frame::is_sound_file(&cue) {
                        sys.warn_once("звук из файла");
                    }
                    if let (true, Some(cue)) = (sound, crate::Cue::named(&cue)) {
                        self.cues.push(crate::GameEvent::Cue {
                            at: [at[0] as f32, at[1] as f32],
                            cue,
                            power: power as f32,
                            dir: dir as f32,
                            sound: true,
                            burst: false,
                        });
                    }
                }
                SceneCommand::Travel { .. } => sys.warn_once("scene.travel"),
                SceneCommand::Music { .. } => sys.warn_once("scene.music"),
                SceneCommand::Acoustics {
                    like,
                    echo,
                    room,
                    time,
                    muffle,
                } => match crate::script_acoustics(like, [echo, room, time, muffle]) {
                    Ok(a) => self.acoustics = a,
                    Err(e) => tracing::warn!("Скрипт 3D: scene.acoustics: {e}"),
                },
                SceneCommand::Menu => sys.warn_once("scene.menu"),
                SceneCommand::Shake { power, time } => {
                    if time > 0.0 && power > 0.0 {
                        self.shake = [power as f32, time as f32, time as f32];
                    }
                }
                SceneCommand::Camera { name, time } => {
                    self.shot = name.map(|n| (n, time.map(|t| t as f32)));
                }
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
                // След на предмете (Мт.8/9): форма у физики та же, рисование кладёт след
                // на свою копию предмета.
                SceneCommand::Mark { id, at, size, mark } => {
                    let kind = match mark {
                        reyvec_script::Mark::Hole { cheap } => {
                            reyvec_space::MarkKind::Hole { cheap }
                        }
                        reyvec_script::Mark::Stain { kind, amount } => {
                            use reyvec_sdf::solid_material::StainKind;
                            reyvec_space::MarkKind::Stain {
                                kind: match kind.as_str() {
                                    "dirt" => StainKind::Dirt,
                                    "soot" => StainKind::Soot,
                                    "water" => StainKind::Water,
                                    "scorch" => StainKind::Scorch,
                                    _ => StainKind::Blood,
                                },
                                amount: amount as f32,
                            }
                        }
                    };
                    self.marks.push(reyvec_space::SpaceMark {
                        object: id as usize,
                        at: at.map(|v| v as f32),
                        size: size as f32,
                        kind,
                    });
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
