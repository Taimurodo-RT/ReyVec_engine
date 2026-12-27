//! Материалы предметов (Тв.2–Тв.5, `docs/roadmap/posle-fabriki.md`): таблица
//! взаимодействий в мире сцены.
//!
//! У предмета с `material` четыре числа: жар (`heat`, до 1 — загорится, растает или
//! раскалится), холод (`cold`, до 1 — замёрзнет), влажность (`wet`) и прочность (сколько
//! ударов осталось), плюс «под током». Каждый шаг сигналов мир смотрит, что касается
//! предмета: источники `emit`, соседи, которые сами что-то дают (вода мочит, лёд
//! холодит), горящие и раскалённые соседи (огонь идёт дальше), удары героя. Реакцию
//! на воздействие берёт из строки материала ([`reyvec_data::materials`]).
//!
//! Ток идёт по проводникам, которые касаются друг друга, от источника `emit: (what:
//! Power)`: проводник — металл или вода, дерево и ткань — только мокрые.
//!
//! Вид: горящее мерцает оранжевым и светит лампой, к концу темнеет; нагретое краснеет,
//! мокрое темнее, замёрзшее голубеет. Сгоревшее, растаявшее и сломанное прячется.
//! Состояние материалов в сохранение пока не пишется.

use bevy_ecs::hierarchy::Children;
use bevy_ecs::prelude::*;
use reyvec_data::materials::{Conducts, Effect, Material, OnFire};
use reyvec_frame::{GameEvent, LightKind, MatterFx, Signal};

use super::props::{Hazard, area_in};
use super::{
    Dynamic, GlobalPlacement, Hidden, LightSource, Placement, SceneTime, TouchArea, VectorShape,
};
use crate::SceneLight;
use reyvec_game::Aabb;
use reyvec_vector::Color;

/// Материалы проекта: полка движка и таблица `materialy` из «Данных».
#[derive(Resource, Clone)]
pub(crate) struct Materials(pub(crate) std::sync::Arc<Vec<Material>>);

impl Default for Materials {
    fn default() -> Self {
        Self::of(&reyvec_data::Data::default())
    }
}

impl Materials {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(reyvec_data::materials::materials(data)))
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Material> {
        self.0.iter().find(|m| m.id == id.trim())
    }
}

/// Удары героев этого шага: кто бьёт (номер героя), какой по счёту удар, где.
#[derive(Resource, Default)]
pub(super) struct Swings(pub(super) Vec<(u64, u32, Aabb)>);

/// Источник воздействия (`emit`): прямоугольник вокруг места предмета.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Emitter {
    pub(super) what: Effect,
    pub(super) half: [f64; 2],
    pub(super) run: bool,
    /// Как было в файле уровня: сохранение пишет только перемену.
    pub(super) start: bool,
}

impl Emitter {
    pub(super) fn changed(&self) -> bool {
        self.run != self.start
    }
}

/// Что сейчас с предметом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Calm,
    Burning,
    Frozen,
    /// Сгорел, растаял или сломан: спрятан.
    Gone,
}

/// Предмет с материалом.
#[derive(Component, Clone, Debug)]
pub(super) struct Matter {
    pub(super) mat: Material,
    pub(super) state: State,
    pub(super) heat: f64,
    pub(super) cold: f64,
    pub(super) wet: f64,
    /// Сколько уже сгорело (от 0 до 1), пока горит.
    pub(super) burnt: f64,
    pub(super) hits: u32,
    pub(super) powered: bool,
    /// Удары, что уже задели предмет (герой, номер удара).
    seen: Vec<(u64, u32)>,
    flash: f32,
    /// Фигуры предмета и детей с их цветом из файла (собираются на первом шаге).
    tints: Option<Vec<(Entity, Color)>>,
    /// Лампа огня поставлена этим кодом (у предмета не было своей).
    lamp: bool,
    /// Опасность огня (`Hazard`) поставлена этим кодом.
    hurts: bool,
}

impl Matter {
    pub(super) fn new(mat: Material) -> Self {
        Self {
            hits: mat.strength.max(1),
            mat,
            state: State::Calm,
            heat: 0.0,
            cold: 0.0,
            wet: 0.0,
            burnt: 0.0,
            powered: false,
            seen: Vec::new(),
            flash: 0.0,
            tints: None,
            lamp: false,
            hurts: false,
        }
    }

    /// Для сохранения: `None`, если предмет как в начале уровня.
    pub(super) fn save(&self) -> Option<super::save::MatterState> {
        use super::save::{MatterMode, MatterState};
        let s = MatterState {
            state: match self.state {
                State::Calm => MatterMode::Calm,
                State::Burning => MatterMode::Burning,
                State::Frozen => MatterMode::Frozen,
                State::Gone => MatterMode::Gone,
            },
            heat: self.heat,
            cold: self.cold,
            wet: self.wet,
            burnt: self.burnt,
            hits: self.hits,
        };
        let fresh = MatterState {
            hits: self.mat.strength.max(1),
            ..MatterState::default()
        };
        (s != fresh).then_some(s)
    }

    /// Из сохранения (`None` — как в начале уровня).
    pub(super) fn load(&mut self, s: Option<super::save::MatterState>) {
        use super::save::MatterMode;
        let s = s.unwrap_or(super::save::MatterState {
            hits: self.mat.strength.max(1),
            ..Default::default()
        });
        self.state = match s.state {
            MatterMode::Calm => State::Calm,
            MatterMode::Burning => State::Burning,
            MatterMode::Frozen => State::Frozen,
            MatterMode::Gone => State::Gone,
        };
        self.heat = s.heat;
        self.cold = s.cold;
        self.wet = s.wet;
        self.burnt = s.burnt;
        self.hits = s.hits.max(1).min(self.mat.strength.max(1));
        self.powered = false;
        self.seen.clear();
    }

    /// Подпись для отладочного показа (F6): материал, состояние и ненулевые числа.
    pub(super) fn describe(&self) -> String {
        let name = if self.mat.name.is_empty() {
            self.mat.id.as_str()
        } else {
            self.mat.name.as_str()
        };
        let mut out = name.to_lowercase();
        match self.state {
            State::Burning => out += &format!(", горит {:.0} %", self.burnt * 100.0),
            State::Frozen => out += ", замёрз",
            State::Gone => out += ", нет",
            State::Calm => {}
        }
        let pct = |v: f64| (v.min(1.0) * 100.0).round();
        if self.heat > 0.005 && self.state != State::Burning {
            out += &format!(", жар {:.0} %", pct(self.heat));
        }
        if self.cold > 0.005 && self.state != State::Frozen {
            out += &format!(", холод {:.0} %", pct(self.cold));
        }
        if self.wet > 0.005 {
            out += &format!(", мокрый {:.0} %", pct(self.wet));
        }
        if self.powered {
            out += ", ток";
        }
        if self.mat.breaks && self.hits < self.mat.strength.max(1) {
            out += &format!(", ударов осталось {}", self.hits);
        }
        out
    }

    fn conducts(&self) -> bool {
        match self.mat.power {
            Conducts::Always => true,
            Conducts::WhenWet => self.wet >= 0.5,
            Conducts::Never => false,
        }
    }
}

/// Сколько секунд сохнет намокшее.
const DRY: f64 = 20.0;
/// На сколько огонь горящего предмета выходит за его край.
const FLAME_REACH: f64 = 0.12;
/// Касание соседей: зазор, при котором предметы ещё «трогают» друг друга.
const TOUCH: f64 = 0.03;
/// Как часто горящее пускает язычки огня (секунд).
const FLAME_EVERY: f64 = 0.08;

/// Что одно воздействие откуда-то: прямоугольник и чей (свой огонь себя не жжёт).
struct Source {
    what: Effect,
    area: Aabb,
    owner: Option<Entity>,
}

/// Шаг материалов: воздействия, реакции, вид; возвращает сигналы проводам.
pub(super) fn matter(world: &mut World, dt: f64) -> Vec<(Entity, Signal)> {
    let mut q = world.query_filtered::<(Entity, &Matter, &TouchArea, &GlobalPlacement), ()>();
    let items: Vec<(Entity, Aabb, State, bool)> = q
        .iter(world)
        .filter(|(_, m, _, g)| !g.hidden && m.state != State::Gone)
        .map(|(e, m, t, g)| (e, area_in(g, t.0, t.1), m.state, m.conducts()))
        .collect();
    if items.is_empty() {
        return Vec::new();
    }
    let now = world.resource::<SceneTime>().0;

    // Источники: детали `emit`, соседи, которые что-то дают, горящее и раскалённое.
    let mut sources: Vec<Source> = Vec::new();
    let mut q = world.query::<(&Emitter, &TouchArea, &GlobalPlacement)>();
    for (s, t, g) in q.iter(world) {
        if s.run && !g.hidden {
            sources.push(Source {
                what: s.what,
                area: area_in(g, t.0, s.half).grow(TOUCH),
                owner: None,
            });
        }
    }
    // Огонь и холод способностей героя (Иг.2).
    if let Some(b) = world.get_resource::<super::skills::Bursts>() {
        for &(what, area, until) in &b.0 {
            if until > now {
                sources.push(Source {
                    what,
                    area,
                    owner: None,
                });
            }
        }
    }
    let mut q = world.query::<(Entity, &Matter)>();
    for (e, m) in q.iter(world) {
        let Some(&(_, area, state, _)) = items.iter().find(|i| i.0 == e) else {
            continue;
        };
        if let Some(what) = m.mat.gives
            && state != State::Burning
        {
            // Замёрзшая вода холодит, а не мочит.
            let what = if state == State::Frozen && what == Effect::Water {
                Effect::Cold
            } else {
                what
            };
            sources.push(Source {
                what,
                area: area.grow(TOUCH),
                owner: Some(e),
            });
        }
        if state == State::Burning {
            sources.push(Source {
                what: Effect::Fire,
                area: area.grow(FLAME_REACH),
                owner: Some(e),
            });
        }
        if m.mat.fire == OnFire::Heats && m.heat >= 1.0 {
            sources.push(Source {
                what: Effect::Fire,
                area: area.grow(TOUCH),
                owner: Some(e),
            });
        }
    }

    // Ток: от источников по касающимся проводникам.
    let mut powered = vec![false; items.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if it.3
            && sources
                .iter()
                .any(|s| s.what == Effect::Power && s.area.overlaps(&it.1.grow(TOUCH)))
        {
            powered[i] = true;
            stack.push(i);
        }
    }
    while let Some(i) = stack.pop() {
        let near = items[i].1.grow(TOUCH);
        for (j, it) in items.iter().enumerate() {
            if !powered[j] && it.3 && it.1.overlaps(&near) {
                powered[j] = true;
                stack.push(j);
            }
        }
    }

    let swings = std::mem::take(&mut world.resource_mut::<Swings>().0);
    let mut fired = Vec::new();
    let mut gone = Vec::new();
    let mut fx: Vec<(Aabb, MatterFx)> = Vec::new();
    let flame_tick = (now / FLAME_EVERY).floor() != ((now - dt) / FLAME_EVERY).floor();
    for (i, &(e, area, _, _)) in items.iter().enumerate() {
        let touches = |what: Effect| {
            sources
                .iter()
                .any(|s| s.what == what && s.owner != Some(e) && s.area.overlaps(&area))
        };
        let (fire, water, cold) = (
            touches(Effect::Fire),
            touches(Effect::Water),
            touches(Effect::Cold),
        );
        let hit: Vec<(u64, u32)> = swings
            .iter()
            .filter(|s| s.2.overlaps(&area))
            .map(|s| (s.0, s.1))
            .collect();
        let Some(mut m) = world.get_mut::<Matter>(e) else {
            continue;
        };
        let before = m.state;
        let was_wet = m.wet >= 0.5;
        let react = m.mat.react.max(0.01);

        // Вода: мочит, горящее тушит.
        if water {
            if m.mat.soaks {
                m.wet = 1.0;
            }
            if m.state == State::Burning {
                m.state = State::Calm;
                m.heat = 0.0;
                fx.push((area, MatterFx::Steam));
            }
        } else {
            let dry = if fire { DRY * 0.1 } else { DRY };
            m.wet = (m.wet - dt / dry).max(0.0);
        }

        // Огонь.
        if fire {
            m.cold = (m.cold - dt / react).max(0.0);
            if m.state == State::Frozen && m.cold <= 0.0 {
                m.state = State::Calm;
            }
            match m.mat.fire {
                OnFire::Burns if m.state == State::Calm && m.wet < 0.3 => {
                    m.heat += dt / react;
                    if m.heat >= 1.0 {
                        m.state = State::Burning;
                        fired.push((e, Signal::Ignited));
                        fx.push((area, MatterFx::Flame));
                    }
                }
                OnFire::Heats => m.heat = (m.heat + dt / react).min(1.5),
                OnFire::Melts if m.state != State::Frozen => {
                    m.heat += dt / react;
                    if m.heat >= 1.0 {
                        m.state = State::Gone;
                        fired.push((e, Signal::Melted));
                        fx.push((area, MatterFx::Steam));
                    }
                }
                _ => {}
            }
        } else if m.state != State::Burning {
            m.heat = (m.heat - dt / (react * 2.0)).max(0.0);
        }

        // Холод: остужает, замораживает.
        if cold {
            m.heat = (m.heat - dt / react).max(0.0);
            if m.mat.freezes && m.state == State::Calm {
                m.cold += dt / react;
                if m.cold >= 1.0 {
                    m.cold = 1.0;
                    m.state = State::Frozen;
                    fired.push((e, Signal::Frozen));
                }
            }
        } else if m.state != State::Frozen {
            m.cold = (m.cold - dt / (react * 2.0)).max(0.0);
        }

        // Горит: догорает.
        if m.state == State::Burning {
            m.burnt += dt / m.mat.burn.max(0.1);
            if m.burnt >= 1.0 {
                m.state = State::Gone;
                fired.push((e, Signal::Burnt));
                fx.push((area, MatterFx::Smoke));
            } else if flame_tick {
                fx.push((area, MatterFx::Flame));
            }
        }

        // Удары героя.
        for key in hit {
            if m.seen.contains(&key) {
                continue;
            }
            m.seen.push(key);
            if m.seen.len() > 8 {
                m.seen.remove(0);
            }
            m.flash = 1.0;
            if m.mat.breaks && m.state != State::Gone {
                m.hits = m.hits.saturating_sub(1);
                if m.hits == 0 {
                    m.state = State::Gone;
                    fired.push((e, Signal::Broken));
                }
                fx.push((area, MatterFx::Chips));
            }
        }
        m.flash = (m.flash - dt as f32 * 6.0).max(0.0);

        if !was_wet && m.wet >= 0.5 {
            fired.push((e, Signal::Soaked));
            fx.push((area, MatterFx::Splash));
        }
        if m.powered != powered[i] {
            m.powered = powered[i];
            if powered[i] {
                fx.push((area, MatterFx::Spark));
            }
            fired.push((
                e,
                if powered[i] {
                    Signal::Powered
                } else {
                    Signal::Unpowered
                },
            ));
        }
        if m.state == State::Gone && before != State::Gone {
            gone.push(e);
        }
        look(world, e, now);
    }
    if !fx.is_empty() {
        let mut events = world.resource_mut::<super::Events>();
        let step = events.step;
        for (a, fx) in fx {
            let c = a.center();
            let at = [c[0] as f32, c[1] as f32];
            let half = [
                ((a.max[0] - a.min[0]) * 0.5) as f32,
                ((a.max[1] - a.min[1]) * 0.5) as f32,
            ];
            events
                .list
                .push_back((step, GameEvent::Matter { at, half, fx }));
        }
    }
    remember(world, &fired);
    for e in gone {
        let lamp = world.get::<Matter>(e).is_some_and(|m| m.lamp);
        let mut ent = world.entity_mut(e);
        ent.insert((Hidden, Dynamic));
        if lamp {
            ent.remove::<LightSource>();
            if let Some(mut m) = ent.get_mut::<Matter>() {
                m.lamp = false;
            }
        }
    }
    fired
}

/// Ключ памяти игры о том, что случилось с предметом (Сц.6): `mir.sgorel.сарай` — 1, и
/// счётчик `mir.sgorel` — сколько раз за игру. Газета и письма читают их шаблонами.
pub(crate) fn memory_key(signal: Signal) -> Option<&'static str> {
    Some(match signal {
        Signal::Burnt => "mir.sgorel",
        Signal::Melted => "mir.rastayal",
        Signal::Frozen => "mir.zamerz",
        Signal::Broken => "mir.razbit",
        _ => return None,
    })
}

/// Записать в память игры, что сгорело, растаяло, замёрзло и разбилось (Сц.6).
fn remember(world: &mut World, fired: &[(Entity, Signal)]) {
    let marks: Vec<(&'static str, String)> = fired
        .iter()
        .filter_map(|&(e, sig)| {
            let key = memory_key(sig)?;
            let name = world.get::<Name>(e).map(|n| n.as_str().to_owned())?;
            Some((key, name))
        })
        .collect();
    if marks.is_empty() {
        return;
    }
    let shared = world
        .resource::<super::ScriptRes>()
        .scripts
        .progress()
        .clone();
    let mut m = reyvec_script::lock_progress(&shared);
    for (key, name) in marks {
        let _ = m.add(reyvec_script::Layer::Game, key, 1.0);
        m.set(
            reyvec_script::Layer::Game,
            &format!("{key}.{name}"),
            reyvec_script::Value::Int(1),
        );
    }
}

/// Вид предмета по его числам: оттенок фигур, вспышка удара, лампа огня.
fn look(world: &mut World, e: Entity, now: f64) {
    if world.get::<Matter>(e).is_some_and(|m| m.tints.is_none()) {
        let mut tints = Vec::new();
        gather_tints(world, e, &mut tints);
        if let Some(mut m) = world.get_mut::<Matter>(e) {
            m.tints = Some(tints);
        }
    }
    let Some(m) = world.get::<Matter>(e) else {
        return;
    };
    let flicker = 0.5 + 0.5 * ((now * 23.0 + (e.to_bits() % 97) as f64).sin() as f32);
    let (state, heat, cold, wet, burnt, flash) = (
        m.state,
        m.heat.min(1.0) as f32,
        m.cold.min(1.0) as f32,
        m.wet.min(1.0) as f32,
        m.burnt.min(1.0) as f32,
        m.flash,
    );
    let heats = m.mat.fire == OnFire::Heats;
    let tints = m.tints.clone().unwrap_or_default();
    let had_lamp = m.lamp;
    let paint = |c: Color| -> Color {
        let mut c = c;
        match state {
            State::Burning => {
                c = mix(c, Color::linear(1.0, 0.35, 0.06, c.a), 0.5 + 0.25 * flicker);
                c = scale(c, 1.0 - 0.75 * burnt);
            }
            _ if heats => c = mix(c, Color::linear(1.0, 0.18, 0.03, c.a), 0.75 * heat),
            // Перед тем как загореться — темнеет.
            _ => c = scale(c, 1.0 - 0.35 * heat),
        }
        c = scale(c, 1.0 - 0.35 * wet);
        mix(c, Color::linear(0.55, 0.8, 1.0, c.a), 0.6 * cold)
    };
    for (s, base) in tints {
        if let Some(mut v) = world.get_mut::<VectorShape>(s) {
            let want = paint(base);
            if v.tint != want {
                v.tint = want;
            }
        }
    }
    if let Some(mut p) = world.get_mut::<Placement>(e)
        && (p.flash < flash || p.flash > 0.0)
    {
        p.flash = flash;
    }
    // Огонь светит лампой: только если у предмета нет своей.
    let burning = state == State::Burning;
    if burning && (had_lamp || world.get::<LightSource>(e).is_none()) {
        let center = world.get::<TouchArea>(e).map_or([0.0, 0.0], |t| t.0);
        let power = (1.6 + 0.6 * flicker) * (1.0 - 0.6 * burnt);
        let light = SceneLight {
            kind: LightKind::Local,
            a: [center[0] as f32, center[1] as f32],
            b: [center[0] as f32, center[1] as f32],
            color: [power, 0.45 * power, 0.12 * power],
            reach: 1.4,
            softness: 0.05,
        };
        world.entity_mut(e).insert(LightSource { light, order: 0 });
        if let Some(mut m) = world.get_mut::<Matter>(e) {
            m.lamp = true;
        }
    } else if !burning && had_lamp {
        world.entity_mut(e).remove::<LightSource>();
        if let Some(mut m) = world.get_mut::<Matter>(e) {
            m.lamp = false;
        }
    }
    // Огонь ранит героя (как `damage` у жаровни), пока горит.
    let had_hazard = world.get::<Matter>(e).is_some_and(|m| m.hurts);
    if burning && !had_hazard && world.get::<Hazard>(e).is_none() {
        let (center, half) = world
            .get::<TouchArea>(e)
            .map_or(([0.0, 0.0], [0.05, 0.05]), |t| (t.0, t.1));
        world.entity_mut(e).insert(Hazard {
            damage: 1,
            burns: false,
            center,
            half: [half[0] + FLAME_REACH * 0.5, half[1] + FLAME_REACH * 0.5],
        });
        if let Some(mut m) = world.get_mut::<Matter>(e) {
            m.hurts = true;
        }
    } else if !burning && had_hazard {
        world.entity_mut(e).remove::<Hazard>();
        if let Some(mut m) = world.get_mut::<Matter>(e) {
            m.hurts = false;
        }
    }
}

/// Фигуры предмета и всех его детей с их цветом.
fn gather_tints(world: &World, e: Entity, out: &mut Vec<(Entity, Color)>) {
    if let Some(v) = world.get::<VectorShape>(e) {
        out.push((e, v.tint));
    }
    if let Some(children) = world.get::<Children>(e) {
        for &c in children {
            // Вложенный предмет со своим материалом красится сам.
            if world.get::<Matter>(c).is_none() {
                gather_tints(world, c, out);
            }
        }
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::linear(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a,
    )
}

fn scale(c: Color, k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color::linear(c.r * k, c.g * k, c.b * k, c.a)
}
