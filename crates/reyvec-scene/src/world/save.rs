//! Сохранение и загрузка (9.12): состояние мира сцены в файл RON и обратно.
//!
//! Сохраняется то, что меняется по ходу игры: герой (место, скорость, здоровье, точка
//! появления), двери, кнопки, платформы по пути, контрольные точки, счётчики, таймеры,
//! что спрятано, свойства предметов, враги и тела физики. Сам мир строится из файла
//! сцены как обычно, а сохранение кладётся поверх.
//!
//! Предмет узнаётся по ключу ([`SaveKey`], Сб.1): постоянный номер из файла (`id`,
//! его пишет редактор) или путь имён от корня (`сцена/комната/ящик`), одинаковые имена
//! рядом различаются по порядку (`~2`, `~3`). Поэтому сохранение переживает правку
//! уровня: предмет, которого больше нет, пропускается с заметкой; новый предмет
//! берётся из файла; остальное загружается. Тела физики и герои узнаются по ключу своего
//! предмета.
//!
//! Версии (Сб.2): [`SAVE_VERSION`] — текущая, читаются все с [`SAVE_OLDEST`]. Старое
//! сохранение сначала поднимается до текущей версии шаг за шагом ([`SceneWorld::upgrade`]),
//! потом кладётся как обычно. Версия 1 узнавала предметы по номеру сборки
//! ([`SaveId`]) и имени, поэтому её можно поднять, только если файл сцены с тех пор
//! не менялся (как и раньше). Сохранения прошлых версий лежат в `tests/saves/` и
//! загружаются тестом.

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

/// Постоянный номер предмета из файла сцены (`id`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FileId(pub(super) u64);

/// Ключ предмета в сохранении (Сб.1): `#номер` из файла или путь имён.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SaveKey(pub String);

/// Что пишет файл сохранения.
pub const SAVE_FORMAT: &str = "reyvec-save";
/// Версия, которую пишет движок. 2 — ключи предметов (Сб.1).
pub const SAVE_VERSION: u32 = 2;
/// Самая старая версия, которую движок ещё читает.
pub const SAVE_OLDEST: u32 = 1;

/// Предмет для раздачи ключей: порядок сборки, сущность, имя, родитель, номер из файла.
type KeySource = (u32, Entity, String, Option<Entity>, Option<u64>);

/// Ключи сохранения всем предметам мира (после сборки): по порядку сборки, родитель
/// раньше детей.
pub(super) fn assign_keys(w: &mut World) {
    let mut q = w.query::<(Entity, &SaveId, &Name, Option<&ChildOf>, Option<&FileId>)>();
    let mut list: Vec<KeySource> = q
        .iter(w)
        .map(|(e, id, n, parent, file)| {
            (
                id.0,
                e,
                n.as_str().to_owned(),
                parent.map(ChildOf::parent),
                file.map(|f| f.0),
            )
        })
        .collect();
    list.sort_by_key(|x| x.0);
    let mut keys: std::collections::HashMap<Entity, String> = Default::default();
    let mut used: BTreeMap<String, u32> = BTreeMap::new();
    let mut out = Vec::with_capacity(list.len());
    for (_, e, name, parent, file) in list {
        let base = match (file, parent.and_then(|p| keys.get(&p))) {
            (Some(id), _) => format!("#{id}"),
            (None, Some(pk)) => format!("{pk}/{name}"),
            (None, None) => name,
        };
        let n = used.entry(base.clone()).or_insert(0);
        *n += 1;
        let key = if *n == 1 { base } else { format!("{base}~{n}") };
        keys.insert(e, key.clone());
        out.push((e, key));
    }
    for (e, key) in out {
        w.entity_mut(e).insert(SaveKey(key));
    }
}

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
    /// Память игры и забега (Жн.1): текст [`reyvec_script::Progress::save`]. Профиль
    /// игрока сюда не пишется — у него свой файл.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<String>,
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
    /// Ключ предмета героя (Сб.1); в версии 1 его нет, герои шли по порядку.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub at: [f64; 2],
    pub vel: [f64; 2],
    pub facing: f64,
    pub hp: u32,
    pub spawn: [f64; 2],
    /// Им управляли (9.13б).
    #[serde(default)]
    pub controlled: bool,
    /// Ключи в руках (Дм.4); без ключей не пишется.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub keys: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Предмет: номер сборки, имя и что у него есть из меняющегося.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemState {
    /// Ключ предмета (Сб.1); в версии 1 его нет.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Номер сборки: нужен только для сохранений версии 1.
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
    /// Предмет из материала (Тв): горит ли, жар, холод, влажность, прочность.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matter: Option<MatterState>,
    /// Источник `emit` работает (Тв).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emit: Option<bool>,
    /// Режиссёр событий (Сц.5): случайность, что было и что отменить.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub director: Option<DirectorState>,
    /// Станция варки (Иг.4): что варится и сколько секунд осталось.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub craft: Option<(String, f64)>,
}

/// Режиссёр событий в сохранении (Сц.5). Времена — секунды от минуты сохранения:
/// часы сцены после загрузки идут заново.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DirectorState {
    /// Состояние своей случайности: после загрузки события идут те же.
    pub rng: u64,
    /// Через сколько секунд следующий выбор.
    #[serde(default)]
    pub next_in: Option<f64>,
    /// Строка таблицы прошлого события.
    #[serde(default)]
    pub last: Option<usize>,
    /// Сколько секунд назад было каждое событие (по строкам таблицы).
    #[serde(default)]
    pub ago: Vec<Option<f64>>,
    /// Отмены: через сколько секунд и какую строку.
    #[serde(default)]
    pub undo: Vec<(f64, usize)>,
    /// Последние события: сколько секунд назад и название.
    #[serde(default)]
    pub log: Vec<(f64, String)>,
}

/// Что с предметом из материала (Тв): только то, что отличается от начала уровня.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatterState {
    /// `burning`, `frozen`, `gone` или пусто (спокоен).
    #[serde(default)]
    pub state: MatterMode,
    #[serde(default)]
    pub heat: f64,
    #[serde(default)]
    pub cold: f64,
    #[serde(default)]
    pub wet: f64,
    /// Сколько уже сгорело (0…1).
    #[serde(default)]
    pub burnt: f64,
    /// Сколько ударов ещё выдержит.
    pub hits: u32,
}

/// Состояние предмета из материала в сохранении.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatterMode {
    #[default]
    Calm,
    Burning,
    Frozen,
    Gone,
}

/// Тело физики по порядку тел предметов: место, поворот (градусы), скорость.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyState {
    /// Ключ предмета тела (Сб.1); в версии 1 его нет, тела шли по порядку `index`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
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
        if s.version > SAVE_VERSION {
            return Err(format!(
                "version {} — сохранение из более новой версии движка, эта понимает {SAVE_OLDEST}–{SAVE_VERSION}",
                s.version
            ));
        }
        if s.version < SAVE_OLDEST {
            return Err(format!(
                "version {} — такие старые сохранения уже не читаются (самое старое — {SAVE_OLDEST})",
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
        let mut q = w.query::<(Entity, &Player, Option<&SaveKey>)>();
        let mut heroes: Vec<(_, HeroState)> = q
            .iter(w)
            .map(|(e, p, key)| {
                let h = HeroState {
                    key: key.map(|k| k.0.clone()).unwrap_or_default(),
                    at: p.body.pos,
                    vel: p.body.vel,
                    facing: p.body.facing,
                    hp: p.health.hp,
                    spawn: p.spawn,
                    controlled: p.controlled,
                    keys: p.keys,
                };
                (e.index(), h)
            })
            .collect();
        heroes.sort_by_key(|(i, _)| *i);
        let heroes = heroes.into_iter().map(|(_, h)| h).collect();
        let mut items = Vec::new();
        let mut q = w.query::<(Entity, &SaveId, &Name, &SaveKey)>();
        let list: Vec<(Entity, u32, String, String)> = q
            .iter(w)
            .map(|(e, id, n, k)| (e, id.0, n.as_str().to_owned(), k.0.clone()))
            .collect();
        for (e, id, name, key) in list {
            let moves = w.get::<Door>(e).is_some()
                || w.get::<Mover>(e).is_some()
                || w.get::<Button>(e).is_some()
                || w.get::<super::blocks::Block>(e).is_some()
                || w.get::<super::signals::Spot>(e)
                    .is_some_and(|s| s.turn != 0.0);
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
                key,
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
                matter: w.get::<super::matter::Matter>(e).and_then(|m| m.save()),
                emit: w
                    .get::<super::matter::Emitter>(e)
                    .and_then(|s| s.changed().then_some(s.run)),
                director: w
                    .get::<super::director::Director>(e)
                    .map(|d| d.save(w.resource::<SceneTime>().0)),
                craft: w
                    .get::<super::craft::Workbench>(e)
                    .and_then(|b| b.busy.clone())
                    .map(|(id, at)| (id, at - w.resource::<SceneTime>().0)),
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
                || item.sensor.is_some()
                || item.matter.is_some()
                || item.emit.is_some()
                || item.director.is_some()
                || item.craft.is_some();
            if interesting {
                items.push(item);
            }
        }
        items.sort_by_key(|i| i.id);
        let body_keys = body_keys(w);
        let res = w.resource::<PhysicsRes>();
        let bodies = res
            .bodies
            .iter()
            .enumerate()
            .filter_map(|(index, &b)| {
                let (at, angle) = res.physics.pose(b)?;
                Some(BodyState {
                    key: body_keys
                        .iter()
                        .find(|(_, id)| *id == b)
                        .map(|(k, _)| k.clone())
                        .unwrap_or_default(),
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
        let progress = w.get_resource::<ScriptRes>().and_then(|r| {
            let p = reyvec_script::lock_progress(r.scripts.progress());
            (!p.game.is_empty() || !p.run.is_empty()).then(|| p.save())
        });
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
            progress,
            water,
            earth,
            space,
        }
    }

    /// Поднимает сохранение старой версии до [`SAVE_VERSION`] (Сб.2), шаг за шагом.
    /// Сохранение текущей версии возвращается как есть.
    pub fn upgrade(&mut self, s: &SaveState) -> Result<SaveState, String> {
        let mut s = s.clone();
        if s.version < 2 {
            self.upgrade_1_to_2(&mut s)?;
        }
        Ok(s)
    }

    /// 1 → 2: ключи предметов. Версия 1 узнавала предметы по номеру сборки и имени,
    /// тела — по порядку, героев — по порядку; ключи берутся из этого же мира, поэтому
    /// файл сцены не должен был поменяться (как и раньше в версии 1).
    fn upgrade_1_to_2(&mut self, s: &mut SaveState) -> Result<(), String> {
        let w = &mut self.world;
        let mut q = w.query::<(&SaveId, &Name, &SaveKey)>();
        let by_id: BTreeMap<u32, (String, String)> = q
            .iter(w)
            .map(|(id, n, k)| (id.0, (n.as_str().to_owned(), k.0.clone())))
            .collect();
        for i in &mut s.items {
            match by_id.get(&i.id) {
                Some((n, key)) if *n == i.name => i.key = key.clone(),
                _ => {
                    return Err(format!(
                        "в сцене нет предмета «{}» на его месте — файл сцены поменялся после сохранения (сохранение версии 1)",
                        i.name
                    ));
                }
            }
        }
        let keys = body_keys(w);
        let bodies = w.resource::<PhysicsRes>().bodies.clone();
        for b in &mut s.bodies {
            let Some(id) = bodies.get(b.index) else {
                return Err(format!(
                    "тела {} в сцене нет — файл сцены поменялся после сохранения (сохранение версии 1)",
                    b.index + 1
                ));
            };
            b.key = keys
                .iter()
                .find(|(_, k)| k == id)
                .map(|(key, _)| key.clone())
                .unwrap_or_default();
        }
        // Прежнее сохранение с одним героем — он первый и управляемый.
        if s.heroes.is_empty()
            && let Some(h) = s.hero.take()
        {
            s.heroes.push(HeroState {
                controlled: true,
                ..h
            });
        }
        let mut q = w.query::<(Entity, &Player, &SaveKey)>();
        let mut now: Vec<(Entity, String)> = q.iter(w).map(|(e, _, k)| (e, k.0.clone())).collect();
        now.sort_by_key(|(e, _)| e.index());
        if !s.heroes.is_empty() && s.heroes.len() != now.len() {
            return Err(format!(
                "героев в сохранении {}, а в сцене {} — файл сцены поменялся после сохранения (сохранение версии 1)",
                s.heroes.len(),
                now.len()
            ));
        }
        for (h, (_, key)) in s.heroes.iter_mut().zip(&now) {
            h.key = key.clone();
        }
        s.version = 2;
        Ok(())
    }

    /// Кладёт сохранение поверх мира (Сб.1): предметы, тела и герои — по ключам.
    /// Чего в сцене больше нет, пропускается; ответ — заметки о пропущенном. Ошибка —
    /// сохранение от другой сцены или сломано (мир тогда не тронут).
    pub fn load(&mut self, s: &SaveState) -> Result<Vec<String>, String> {
        let s = self.upgrade(s)?;
        let w = &mut self.world;
        let mut notes = Vec::new();
        let mut q = w.query::<(Entity, &SaveKey)>();
        let by_key: BTreeMap<String, Entity> = q.iter(w).map(|(e, k)| (k.0.clone(), e)).collect();
        let mut saved: std::collections::HashMap<Entity, &ItemState> = Default::default();
        for i in &s.items {
            match by_key.get(&i.key) {
                Some(&e) => {
                    saved.insert(e, i);
                }
                None => notes.push(format!("предмета «{}» в сцене больше нет", i.name)),
            }
        }
        // Правка уровня убирает или переименовывает немногое; если не нашлась
        // даже половина сохранённых предметов, это сохранение другой сцены.
        if !s.items.is_empty() && saved.len() * 2 < s.items.len() {
            return Err(format!(
                "это сохранение другой сцены: из {} его предметов в ней нашлось {}",
                s.items.len(),
                saved.len()
            ));
        }
        let keys = body_keys(w);
        let mut bodies = Vec::with_capacity(s.bodies.len());
        for b in &s.bodies {
            match keys.iter().find(|(k, _)| *k == b.key) {
                Some(&(_, id)) => bodies.push((id, b)),
                None => notes.push(format!("тела «{}» в сцене больше нет", b.key)),
            }
        }
        // Вода и земля (10.11): сначала в копиях, чтобы ошибка ничего не тронула.
        let water = load_list(
            "водоём",
            &s.water,
            &w.resource::<WaterRes>().list,
            |b| b.water.clone(),
            |water, bytes| water.load(bytes),
            &mut notes,
        )?;
        let earth = load_list(
            "земля",
            &s.earth,
            &w.resource::<EarthRes>().list,
            |b| b.earth.clone(),
            |earth, bytes| earth.load(bytes),
            &mut notes,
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
        // Память игры (Жн.1): тоже до изменений мира. Сохранение без неё — память пуста
        // (флажок поставлен до первой записи); профиль не трогается.
        if let Some(r) = w.get_resource::<ScriptRes>() {
            let mut p = reyvec_script::lock_progress(r.scripts.progress());
            match &s.progress {
                Some(text) => p.load(text)?,
                None => p.new_game(),
            }
        }
        // Прокачка (Иг.6): здоровье героев по уровню из загруженной памяти.
        super::levelup::sync_health(w);

        let mut q = w.query::<(&mut Player, &mut Placement, &SaveKey)>();
        let mut found = 0;
        for (mut p, mut place, key) in q.iter_mut(w) {
            let Some(h) = s.heroes.iter().find(|h| h.key == key.0) else {
                continue;
            };
            found += 1;
            let mut body = reyvec_game::Body::new(h.at);
            body.vel = h.vel;
            body.facing = h.facing;
            p.body = body;
            p.health.hp = h.hp.clamp(1, p.health.max);
            p.spawn = h.spawn;
            p.controlled = h.controlled;
            p.keys = h.keys;
            place.at = h.at;
            place.flip = h.facing < 0.0;
        }
        if found < s.heroes.len() {
            notes.push(format!(
                "героев в сохранении {}, в сцене нашлось {found}",
                s.heroes.len()
            ));
        }
        // Спрятанное — ровно как в сохранении; свойства — до этого (их `hidden` тоже).
        for &e in by_key.values() {
            let item = saved.get(&e).copied();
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
            if let Some(mut m) = ent.get_mut::<super::matter::Matter>() {
                m.load(i.matter);
            }
            if let (Some(run), Some(mut s)) = (i.emit, ent.get_mut::<super::matter::Emitter>()) {
                s.run = run;
            }
            {
                let now = ent.world().resource::<SceneTime>().0;
                if let Some(mut b) = ent.get_mut::<super::craft::Workbench>() {
                    b.busy = i.craft.clone().map(|(id, left)| (id, now + left));
                }
            }
            if let Some(state) = &i.director {
                let now = ent.world().resource::<SceneTime>().0;
                if let Some(mut d) = ent.get_mut::<super::director::Director>() {
                    d.load(state, now);
                }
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
        for (id, b) in bodies {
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
        for n in &notes {
            tracing::warn!("загрузка: {n}");
        }
        Ok(notes)
    }
}

/// Тела физики предметов и ключи этих предметов.
fn body_keys(w: &mut World) -> Vec<(String, BodyId)> {
    let mut q = w.query::<(&SaveKey, &PhysBody)>();
    q.iter(w).map(|(k, b)| (k.0.clone(), b.id)).collect()
}

/// Состояния по списку из сохранения в копиях `now`: `None` — в сохранении их нет
/// (сохранение до 10.11), мир остаётся как есть.
fn load_list<B, T>(
    what: &str,
    saved: &[String],
    now: &[B],
    copy: impl Fn(&B) -> T,
    load: impl Fn(&mut T, &[u8]) -> Result<(), String>,
    notes: &mut Vec<String>,
) -> Result<Option<Vec<T>>, String> {
    if saved.is_empty() {
        return Ok(None);
    }
    if saved.len() != now.len() {
        notes.push(format!(
            "{what}: в сохранении {}, а в сцене {} — остаётся как в файле сцены",
            saved.len(),
            now.len()
        ));
        return Ok(None);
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
