//! Сохранение и загрузка (9.12): состояние мира сцены в файл RON и обратно.
//!
//! Сохраняется то, что меняется по ходу игры: герой (место, скорость, здоровье, точка
//! появления), двери, кнопки, платформы по пути, контрольные точки, счётчики, таймеры,
//! что спрятано, свойства предметов, враги и тела физики. Сам мир строится из файла
//! сцены как обычно, а сохранение кладётся поверх.
//!
//! Предмет узнаётся по номеру сборки ([`SaveId`]) и имени: мир из того же файла сцены
//! собирается в том же порядке. Если имя под номером другое — файл сцены с тех пор
//! поменяли, и сохранение не подходит (ошибка, мир не тронут).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::earth::EarthRes;
use super::script_api::set_prop;
use super::signals::{Checkpoint, Counter, Door, Mover, Timer};
use super::*;
use crate::Prop;
use crate::PropScript as _;
use reyvec_script::lock_story;

/// Номер предмета по порядку сборки мира.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveId(pub u32);

/// Что пишет файл сохранения.
pub const SAVE_FORMAT: &str = "reyvec-save";
pub const SAVE_VERSION: u32 = 1;

/// Состояние мира сцены для файла сохранения.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveState {
    pub format: String,
    pub version: u32,
    /// Имя файла сцены (пишет программа).
    #[serde(default)]
    pub scene: String,
    /// Герой сохранений до 9.13б (один); теперь пишется `heroes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<HeroState>,
    /// Все герои по порядку в файле сцены (9.13б).
    #[serde(default)]
    pub heroes: Vec<HeroState>,
    #[serde(default)]
    pub items: Vec<ItemState>,
    #[serde(default)]
    pub bodies: Vec<BodyState>,
    /// Сюжет (9.12б): его собственный текст сохранения.
    #[serde(default)]
    pub story: Option<String>,
    /// Водоёмы по порядку в файле сцены (10.11): байты `Water::save` шестнадцатеричной
    /// строкой.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub water: Vec<String>,
    /// Земля по порядку в файле сцены (10.11): байты `Earth2D::save` так же.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earth: Vec<String>,
    /// Объём мира (С.2г): тела и детали сцены «3D», если лист стоит в объёме.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<crate::space_physics::SpaceSave>,
}

/// Байты строкой: две шестнадцатеричные цифры на байт.
fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("нечётное число цифр".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| {
            text.get(i..i + 2)
                .and_then(|d| u8::from_str_radix(d, 16).ok())
                .ok_or_else(|| format!("не цифра в знаке {}", i + 1))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeroState {
    pub at: [f64; 2],
    pub vel: [f64; 2],
    pub facing: f64,
    pub hp: u32,
    pub spawn: [f64; 2],
    /// Им управляли (9.13б).
    #[serde(default)]
    pub controlled: bool,
}

/// Предмет: номер сборки, имя и что у него есть из меняющегося.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemState {
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub place: Option<([f64; 2], f64, bool)>,
    #[serde(default)]
    pub props: Option<BTreeMap<String, Prop>>,
    /// Насколько открыта и открывается ли.
    #[serde(default)]
    pub door: Option<(f64, bool)>,
    #[serde(default)]
    pub pressed: Option<bool>,
    /// Едет ли, к какой точке, обратно ли, сколько стоять, где.
    #[serde(default)]
    pub mover: Option<(bool, usize, bool, f64, [f64; 2])>,
    #[serde(default)]
    pub checkpoint: Option<bool>,
    #[serde(default)]
    pub counter: Option<(u32, bool)>,
    #[serde(default)]
    pub timer: Option<f64>,
    /// Враг: место, скорость, здоровье, сколько ещё разбит.
    #[serde(default)]
    pub enemy: Option<([f64; 2], [f64; 2], u32, f64)>,
    /// Свои простые поля `me` скрипта (9.12б): первого поведения.
    #[serde(default)]
    pub script: Option<BTreeMap<String, Prop>>,
    /// Поля `me` следующих поведений предмета (ЛА.2), по порядку списка. Старые
    /// сохранения без них — состояние только первого поведения.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_scripts: Vec<BTreeMap<String, Prop>>,
    /// Насос работает (10.12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pump: Option<bool>,
    /// Датчик уровня мокрый (10.12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<bool>,
}

/// Тело физики по порядку тел предметов: место, поворот (градусы), скорость.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyState {
    pub index: usize,
    pub at: [f64; 2],
    pub angle: f64,
    pub vel: [f64; 2],
}

impl SaveState {
    pub fn to_text(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let s: Self = ron::from_str(text).map_err(|e| {
            format!(
                "строка {}, столбец {}: {}",
                e.span.start.line,
                e.span.start.col,
                crate::russian(&e.code)
            )
        })?;
        if s.format != SAVE_FORMAT {
            return Err(format!("format «{}», а нужно «{SAVE_FORMAT}»", s.format));
        }
        if s.version != SAVE_VERSION {
            return Err(format!(
                "version {} — эта версия понимает только {SAVE_VERSION}",
                s.version
            ));
        }
        Ok(s)
    }
}

impl SceneWorld {
    /// Состояние мира сейчас.
    pub fn save(&mut self) -> SaveState {
        let w = &mut self.world;
        let mut q = w.query::<(Entity, &Player)>();
        let mut heroes: Vec<(_, HeroState)> = q
            .iter(w)
            .map(|(e, p)| {
                let h = HeroState {
                    at: p.body.pos,
                    vel: p.body.vel,
                    facing: p.body.facing,
                    hp: p.health.hp,
                    spawn: p.spawn,
                    controlled: p.controlled,
                };
                (e.index(), h)
            })
            .collect();
        heroes.sort_by_key(|(i, _)| *i);
        let heroes = heroes.into_iter().map(|(_, h)| h).collect();
        let mut items = Vec::new();
        let mut q = w.query::<(Entity, &SaveId, &Name)>();
        let list: Vec<(Entity, u32, String)> = q
            .iter(w)
            .map(|(e, id, n)| (e, id.0, n.as_str().to_owned()))
            .collect();
        for (e, id, name) in list {
            let moves = w.get::<Door>(e).is_some()
                || w.get::<Mover>(e).is_some()
                || w.get::<Button>(e).is_some();
            let states: Vec<BTreeMap<String, Prop>> = w
                .get::<Scripted>(e)
                .zip(w.get_resource::<ScriptRes>())
                .map(|(s, r)| {
                    // По номеру поведения в уровне, а не по порядку живых.
                    let mut all = vec![BTreeMap::new(); s.behaviours];
                    for (a, &slot) in s.actors.iter().zip(&s.slots) {
                        if let Some(place) = all.get_mut(slot) {
                            *place = r
                                .scripts
                                .state(a)
                                .iter()
                                .map(|(k, v)| (k.clone(), Prop::from_script(v)))
                                .collect();
                        }
                    }
                    all
                })
                .unwrap_or_default();
            let item = ItemState {
                id,
                name,
                hidden: w.get::<Hidden>(e).is_some(),
                place: moves
                    .then(|| w.get::<Placement>(e).map(|p| (p.at, p.angle, p.flip)))
                    .flatten(),
                props: w.get::<Props>(e).map(|p| p.values.clone()),
                door: w.get::<Door>(e).map(|d| (d.open, d.want)),
                pressed: w.get::<Button>(e).map(|b| b.pressed),
                mover: w
                    .get::<Mover>(e)
                    .map(|m| (m.run, m.next, m.back, m.pause, m.pos)),
                checkpoint: w.get::<Checkpoint>(e).map(|c| c.current),
                counter: w.get::<Counter>(e).map(|c| (c.count, c.open)),
                timer: w.get::<Timer>(e).map(|t| t.left),
                enemy: w.get::<Target>(e).map(|t| {
                    let d = &t.dummy;
                    (d.body.pos, d.body.vel, d.hp, d.broken)
                }),
                script: states.first().cloned(),
                more_scripts: states.iter().skip(1).cloned().collect(),
                pump: w.get::<super::water::Pump>(e).map(|p| p.run),
                sensor: w.get::<super::water::Sensor>(e).map(|s| s.wet),
            };
            let interesting = item.hidden
                || item.place.is_some()
                || item.props.is_some()
                || item.door.is_some()
                || item.checkpoint.is_some()
                || item.counter.is_some()
                || item.timer.is_some()
                || item.enemy.is_some()
                || item.script.is_some()
                || item.pump.is_some()
                || item.sensor.is_some();
            if interesting {
                items.push(item);
            }
        }
        items.sort_by_key(|i| i.id);
        let res = w.resource::<PhysicsRes>();
        let bodies = res
            .bodies
            .iter()
            .enumerate()
            .filter_map(|(index, &b)| {
                let (at, angle) = res.physics.pose(b)?;
                Some(BodyState {
                    index,
                    at,
                    angle,
                    vel: res.physics.velocity(b).unwrap_or([0.0; 2]),
                })
            })
            .collect();
        let story = w
            .get_resource::<ScriptRes>()
            .and_then(|r| r.scripts.story().cloned())
            .and_then(|s| lock_story(&s).save().ok());
        let water = w
            .resource::<WaterRes>()
            .list
            .iter()
            .map(|b| to_hex(&b.water.save()))
            .collect();
        let earth = w
            .resource::<EarthRes>()
            .list
            .iter()
            .map(|b| to_hex(&b.earth.save()))
            .collect();
        // Объём (С.2г): спросить у его потока через почту, если лист стоит в объёме.
        let space = w
            .resource::<super::signals::Mail>()
            .0
            .as_ref()
            .and_then(|m| m.post.ask_space_save(crate::space_logic::REPLY_WAIT));
        SaveState {
            format: SAVE_FORMAT.into(),
            version: SAVE_VERSION,
            scene: String::new(),
            hero: None,
            heroes,
            items,
            bodies,
            story,
            water,
            earth,
            space,
        }
    }

    /// Кладёт сохранение поверх мира. Ошибка — сохранение от другого файла сцены (мир
    /// тогда не тронут).
    pub fn load(&mut self, s: &SaveState) -> Result<(), String> {
        let w = &mut self.world;
        let mut q = w.query::<(Entity, &SaveId, &Name)>();
        let by_id: BTreeMap<u32, (Entity, String)> = q
            .iter(w)
            .map(|(e, id, n)| (id.0, (e, n.as_str().to_owned())))
            .collect();
        for i in &s.items {
            match by_id.get(&i.id) {
                Some((_, n)) if *n == i.name => {}
                _ => {
                    return Err(format!(
                        "в сцене нет предмета «{}» на его месте — файл сцены поменялся после сохранения",
                        i.name
                    ));
                }
            }
        }
        let bodies = w.resource::<PhysicsRes>().bodies.len();
        if let Some(b) = s.bodies.iter().find(|b| b.index >= bodies) {
            return Err(format!(
                "тела {} в сцене нет — файл сцены поменялся после сохранения",
                b.index + 1
            ));
        }
        let heroes_now = w.query::<&Player>().iter(w).count();
        if !s.heroes.is_empty() && s.heroes.len() != heroes_now {
            return Err(format!(
                "героев в сохранении {}, а в сцене {heroes_now} — файл сцены поменялся после сохранения",
                s.heroes.len()
            ));
        }
        // Вода и земля (10.11): сначала в копиях, чтобы ошибка ничего не тронула.
        let water = load_list(
            "водоём",
            &s.water,
            &w.resource::<WaterRes>().list,
            |b| b.water.clone(),
            |water, bytes| water.load(bytes),
        )?;
        let earth = load_list(
            "земля",
            &s.earth,
            &w.resource::<EarthRes>().list,
            |b| b.earth.clone(),
            |earth, bytes| earth.load(bytes),
        )?;
        // Сюжет — до первого изменения мира: его ошибка тоже ничего не трогает.
        let story = w
            .get_resource::<ScriptRes>()
            .and_then(|r| r.scripts.story().cloned());
        if let (Some(text), Some(story)) = (&s.story, &story) {
            lock_story(story)
                .load(text)
                .map_err(|e| format!("сюжет: {e}"))?;
        }

        // Прежнее сохранение с одним героем — он первый и управляемый.
        let old = s.hero.iter().map(|h| HeroState {
            controlled: true,
            ..h.clone()
        });
        let saved_heroes: Vec<HeroState> = if s.heroes.is_empty() {
            old.collect()
        } else {
            s.heroes.clone()
        };
        let mut q = w.query::<(Entity, &mut Player, &mut Placement)>();
        let mut heroes: Vec<_> = q.iter_mut(w).collect();
        heroes.sort_by_key(|(e, _, _)| e.index());
        for ((_, p, place), h) in heroes.iter_mut().zip(&saved_heroes) {
            let mut body = reyvec_game::Body::new(h.at);
            body.vel = h.vel;
            body.facing = h.facing;
            p.body = body;
            p.health.hp = h.hp.clamp(1, p.health.max);
            p.spawn = h.spawn;
            p.controlled = h.controlled;
            place.at = h.at;
            place.flip = h.facing < 0.0;
        }
        drop(heroes);
        // Спрятанное — ровно как в сохранении; свойства — до этого (их `hidden` тоже).
        let saved: BTreeMap<u32, &ItemState> = s.items.iter().map(|i| (i.id, i)).collect();
        for (id, (e, _)) in &by_id {
            let e = *e;
            let item = saved.get(id);
            if let Some(props) = item.and_then(|i| i.props.as_ref()) {
                let old: Vec<String> = w
                    .get::<Props>(e)
                    .map(|p| p.values.keys().cloned().collect())
                    .unwrap_or_default();
                for k in old.iter().filter(|k| !props.contains_key(*k)) {
                    set_prop(w, e, k, None);
                }
                for (k, v) in props {
                    set_prop(w, e, k, Some(v.clone()));
                }
            }
            let hidden = item.is_some_and(|i| i.hidden);
            let mut ent = w.entity_mut(e);
            if hidden {
                ent.insert((Hidden, Dynamic));
            } else {
                ent.remove::<Hidden>();
            }
            let Some(i) = item else { continue };
            if let (Some((at, angle, flip)), Some(mut p)) = (i.place, ent.get_mut::<Placement>()) {
                p.at = at;
                p.angle = angle;
                p.flip = flip;
            }
            if let (Some((open, want)), Some(mut d)) = (i.door, ent.get_mut::<Door>()) {
                d.open = open;
                d.want = want;
            }
            if let (Some(pressed), Some(mut b)) = (i.pressed, ent.get_mut::<Button>()) {
                b.pressed = pressed;
            }
            if let (Some((run, next, back, pause, pos)), Some(mut m)) =
                (i.mover, ent.get_mut::<Mover>())
            {
                m.run = run;
                m.next = next.min(m.points.len() - 1);
                m.back = back;
                m.pause = pause;
                m.pos = pos;
                m.time = None;
            }
            if let (Some(current), Some(mut c)) = (i.checkpoint, ent.get_mut::<Checkpoint>()) {
                c.current = current;
            }
            if let (Some((count, open)), Some(mut c)) = (i.counter, ent.get_mut::<Counter>()) {
                c.count = count;
                c.open = open;
            }
            if let (Some(left), Some(mut t)) = (i.timer, ent.get_mut::<Timer>()) {
                t.left = left;
            }
            if let (Some((at, vel, hp, broken)), Some(mut t)) = (i.enemy, ent.get_mut::<Target>()) {
                let d = &mut t.dummy;
                d.body = reyvec_game::Body::new(at);
                d.body.vel = vel;
                d.hp = hp.min(d.max_hp);
                d.broken = broken;
            }
            if let (Some(run), Some(mut p)) = (i.pump, ent.get_mut::<super::water::Pump>()) {
                p.run = run;
            }
            if let (Some(wet), Some(mut s)) = (i.sensor, ent.get_mut::<super::water::Sensor>()) {
                s.wet = wet;
                s.changed = None;
            }
            // Поля `me` по поведениям (ЛА.2): первое — `script`, дальше — `more_scripts`.
            let states: Vec<&BTreeMap<String, Prop>> =
                i.script.iter().chain(&i.more_scripts).collect();
            if !states.is_empty() && w.contains_resource::<ScriptRes>() {
                w.resource_scope::<ScriptRes, _>(|w, mut res| {
                    if let Some(s) = w.get::<Scripted>(e) {
                        for (actor, &slot) in s.actors.iter().zip(&s.slots) {
                            let Some(state) = states.get(slot) else {
                                continue;
                            };
                            let state: Vec<(String, reyvec_script::PropValue)> =
                                state.iter().map(|(k, v)| (k.clone(), v.script())).collect();
                            res.scripts.set_state(actor, &state);
                        }
                    }
                });
            }
        }
        // Земля перестроится на следующем шаге (изменённые куски помечены), вода
        // встанет по ней.
        if let Some(water) = water {
            for (b, v) in w.resource_mut::<WaterRes>().list.iter_mut().zip(water) {
                b.water = v;
            }
        }
        if let Some(earth) = earth {
            for (b, e) in w.resource_mut::<EarthRes>().list.iter_mut().zip(earth) {
                b.earth = e;
            }
        }
        // Твёрдое не должно «уехать» за шаг: прошлое место забываем.
        for mut solid in w.query::<&mut Solid>().iter_mut(w) {
            solid.last = None;
        }
        let mut res = w.resource_mut::<PhysicsRes>();
        let res = &mut *res;
        for b in &s.bodies {
            let id = res.bodies[b.index];
            res.physics.set_place(id, b.at, b.angle);
            res.physics.set_velocity(id, b.vel, 0.0);
        }
        // Плиты и герой видят тела уже на новых местах.
        let ids = res.bodies.clone();
        res.surfaces = res.physics.surfaces(&ids, PLATFORM_IDS);
        let soft = res.physics.soft_surfaces(SOFT_IDS);
        res.surfaces.extend(soft);
        w.resource_mut::<Logic>().clear_delayed();
        let mut q = w.query::<&mut StoryLinks>();
        for mut l in q.iter_mut(w) {
            l.forget();
        }
        // Объём (С.2г) живёт в своём потоке: он возьмёт своё сохранение с почты сам.
        if let (Some(space), Some(mail)) = (&s.space, &w.resource::<super::signals::Mail>().0) {
            mail.post.put_space_load(space.clone());
        }
        Ok(())
    }
}

/// Состояния по списку из сохранения в копиях `now`: `None` — в сохранении их нет
/// (сохранение до 10.11), мир остаётся как есть.
fn load_list<B, T>(
    what: &str,
    saved: &[String],
    now: &[B],
    copy: impl Fn(&B) -> T,
    load: impl Fn(&mut T, &[u8]) -> Result<(), String>,
) -> Result<Option<Vec<T>>, String> {
    if saved.is_empty() {
        return Ok(None);
    }
    if saved.len() != now.len() {
        return Err(format!(
            "{what}: в сохранении {}, а в сцене {} — файл сцены поменялся после сохранения",
            saved.len(),
            now.len()
        ));
    }
    saved
        .iter()
        .zip(now)
        .enumerate()
        .map(|(k, (text, b))| {
            let mut t = copy(b);
            let bytes = from_hex(text).map_err(|e| format!("{what} {}: {e}", k + 1))?;
            load(&mut t, &bytes).map_err(|e| format!("{what} {}: {e}", k + 1))?;
            Ok(t)
        })
        .collect::<Result<Vec<T>, String>>()
        .map(Some)
}
