//! Анимация персонажа из костей (6.8), позы из файла (9.13а).
//!
//! Персонаж собран из частей-костей: тело, голова, руки, ноги, плащ — или любые свои.
//! Каждая кость поворачивается вокруг своей точки крепления (плечо, бедро, шея) и чуть
//! сдвигается. Поза ([`Pose`]) — поворот и сдвиг каждой кости. Какие кости есть и какие
//! у них позы, написано в файле анимации ([`Rig`], `*.anim.ron`); без своего файла
//! берётся встроенный `anims/hero.anim.ron`.
//!
//! Позы выбираются по состоянию тела (стоит, бежит, прыгает, падает, рывок, стена, край,
//! забирается) — это клипы ([`Clip`]). В клипе несколько поз-ключей по времени, между
//! ними поза идёт плавно (по кругу — через кривую Катмулла — Рома, без остановок в
//! ключах). Между клипами поза переходит плавно, удар накладывается поверх (бежит и бьёт —
//! ноги бегут, руки бьют).
//!
//! События анимации: шаг ноги — в тот миг, когда нога ставится на землю. Фаза бега
//! идёт от пройденного пути, а не от времени, поэтому ноги не скользят по полу: быстрее
//! бежит — чаще шаги. Удар берёт фазы удара ([`Fighter::progress`]), поэтому взмах руки
//! и хитбокс совпадают по времени.
//!
//! Углы в градусах против часовой стрелки, для персонажа, который смотрит вправо (влево
//! он отражается целиком).
//!
//! [`Fighter::progress`]: crate::Fighter::progress

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use crate::{AttackTuning, Body, Fighter, Tuning};

/// Встроенный файл поз героя.
pub const HERO_ANIM: &str = include_str!("../anims/hero.anim.ron");

/// Сколько костей можно в одном файле.
pub const MAX_BONES: usize = 64;

/// Поворот (градусы) и сдвиг (единицы сцены) кости от её места в файле.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BonePose {
    pub angle: f64,
    pub offset: [f64; 2],
}

impl BonePose {
    fn add(&mut self, o: BonePose, k: f64) {
        self.angle += o.angle * k;
        self.offset[0] += o.offset[0] * k;
        self.offset[1] += o.offset[1] * k;
    }
}

/// Поза: поворот и сдвиг каждой кости (по номеру кости в [`Rig::bones`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose(Vec<BonePose>);

impl Pose {
    fn zero(n: usize) -> Self {
        Self(vec![BonePose::default(); n])
    }

    /// Поза кости номер `i`; кости вне позы — без поворота.
    pub fn bone(&self, i: usize) -> BonePose {
        self.0.get(i).copied().unwrap_or_default()
    }

    /// Поза между `self` (k = 0) и `to` (k = 1).
    pub fn lerp(&self, to: &Pose, k: f64) -> Pose {
        let mut out = self.clone();
        for (o, t) in out.0.iter_mut().zip(&to.0) {
            o.angle += (t.angle - o.angle) * k;
            o.offset[0] += (t.offset[0] - o.offset[0]) * k;
            o.offset[1] += (t.offset[1] - o.offset[1]) * k;
        }
        out
    }

    fn scaled(&self, k: f64) -> Pose {
        Pose::zero(self.0.len()).lerp(self, k)
    }
}

/// Что делает персонаж: от этого зависит поза.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Run,
    Jump,
    Fall,
    Dash,
    Slide,
    Hang,
    Climb,
}

impl Clip {
    pub const ALL: [Clip; 8] = [
        Clip::Idle,
        Clip::Run,
        Clip::Jump,
        Clip::Fall,
        Clip::Dash,
        Clip::Slide,
        Clip::Hang,
        Clip::Climb,
    ];

    /// Как назвать на панели и в файле анимации.
    pub fn label(self) -> &'static str {
        match self {
            Clip::Idle => "стоит",
            Clip::Run => "бежит",
            Clip::Jump => "прыгает",
            Clip::Fall => "падает",
            Clip::Dash => "рывок",
            Clip::Slide => "скользит по стене",
            Clip::Hang => "висит",
            Clip::Climb => "забирается",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.label() == name)
    }
}

/// Сколько фазы в начале бега: первый шаг — почти сразу.
const RUN_START: f64 = 0.15;
/// Удар идёт по фазам 0–3 ([`Fighter::progress`]).
const ATTACK_LENGTH: f64 = 3.0;

/// Ключи одного клипа: позы по времени (или по доле шага у бега).
#[derive(Clone, Debug, PartialEq)]
struct Track {
    /// Длина круга (клип повторяется); 0 — ключи по времени, последний держится.
    length: f64,
    keys: Vec<(f64, Pose)>,
    /// Вращение костей за круг (градусы, колёса): копится, а не возвращается назад.
    spin: Vec<(usize, f64)>,
}

impl Track {
    fn at(&self, t: f64, bones: usize) -> Pose {
        let keys = &self.keys;
        match keys.len() {
            0 => return Pose::zero(bones),
            1 => return keys[0].1.clone(),
            _ => {}
        }
        if self.length > 0.0 {
            return self.looped(t.rem_euclid(self.length));
        }
        if t <= keys[0].0 {
            return keys[0].1.clone();
        }
        let i = keys.iter().rposition(|(at, _)| *at <= t).unwrap_or(0);
        let Some((b, to)) = keys.get(i + 1) else {
            return keys[i].1.clone();
        };
        let (a, from) = &keys[i];
        from.lerp(to, smooth((t - a) / (b - a)))
    }

    /// Добавляет вращение `spin` к позе в момент `t` (поворот копится от начала клипа).
    fn spun(&self, t: f64, p: &mut Pose) {
        // Поворот в пределах ±180°: переход в другой клип возвращает колесо не больше
        // чем на полоборота.
        for &(i, deg) in &self.spin {
            p.0[i].angle += (deg * t / self.length + 180.0).rem_euclid(360.0) - 180.0;
        }
    }

    /// По кругу: кривая Катмулла — Рома через ключи, без остановок в них.
    fn looped(&self, t: f64) -> Pose {
        let (keys, n, len) = (&self.keys, self.keys.len(), self.length);
        // Отрезок i → i+1 (последний замыкается на первый через конец круга).
        let i = keys.iter().rposition(|(at, _)| *at <= t).unwrap_or(n - 1);
        let j = (i + 1) % n;
        let start = keys[i].0;
        let mut end = keys[j].0;
        if j <= i {
            end += len;
        }
        let mut tt = t;
        if tt < start {
            tt += len;
        }
        let x = ((tt - start) / (end - start).max(1e-9)).clamp(0.0, 1.0);
        let p0 = &keys[(i + n - 1) % n].1;
        let (p1, p2) = (&keys[i].1, &keys[j].1);
        let p3 = &keys[(j + 1) % n].1;
        let cr = |a: f64, b: f64, c: f64, d: f64| {
            0.5 * (2.0 * b
                + (c - a) * x
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * x * x
                + (3.0 * b - a - 3.0 * c + d) * x * x * x)
        };
        let mut out = p1.clone();
        for (k, o) in out.0.iter_mut().enumerate() {
            let (a, b, c, d) = (p0.0[k], p1.0[k], p2.0[k], p3.0[k]);
            o.angle = cr(a.angle, b.angle, c.angle, d.angle);
            for m in 0..2 {
                o.offset[m] = cr(a.offset[m], b.offset[m], c.offset[m], d.offset[m]);
            }
        }
        out
    }
}

/// Позы персонажа из файла анимации: кости, клипы, удар, присед после приземления.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    /// Имена костей; в сцене у частей персонажа `bone: "имя"`.
    pub bones: Vec<String>,
    blend: f64,
    clips: Vec<Track>,
    /// Бег: путь на полный шаг, где нога встаёт, растёт ли размах со скоростью.
    stride: f64,
    steps: Vec<f64>,
    speed: bool,
    attack: Option<(Track, f64, f64, Vec<bool>)>,
    landing: (f64, Pose),
}

impl Rig {
    /// Встроенные позы героя.
    pub fn hero() -> Arc<Rig> {
        static HERO: OnceLock<Arc<Rig>> = OnceLock::new();
        HERO.get_or_init(|| Arc::new(Rig::parse(HERO_ANIM).expect("встроенный файл поз")))
            .clone()
    }

    /// Номер кости по имени.
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b == name)
    }

    /// Все кости через запятую (для сообщения об ошибке).
    pub fn names(&self) -> String {
        self.bones.join(", ")
    }

    /// Файл анимации из текста; ошибка — по-русски, со строкой.
    pub fn parse(text: &str) -> Result<Rig, String> {
        let f: RigFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| format!("строка {}: {}", e.span.start.line, e.code))?;
        f.build()
    }

    fn track(&self, c: Clip) -> &Track {
        &self.clips[c as usize]
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum BoneValue {
    Angle(f64),
    Full(f64, f64, f64),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFile {
    at: f64,
    #[serde(default)]
    pose: BTreeMap<String, BoneValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipFile {
    #[serde(default)]
    length: Option<f64>,
    #[serde(default)]
    stride: Option<f64>,
    #[serde(default)]
    steps: Vec<f64>,
    #[serde(default)]
    speed: bool,
    #[serde(default)]
    spin: BTreeMap<String, f64>,
    keys: Vec<KeyFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttackFile {
    #[serde(default = "one")]
    fade_in: f64,
    #[serde(default = "one")]
    fade_out: f64,
    keys: Vec<KeyFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LandingFile {
    time: f64,
    pose: BTreeMap<String, BoneValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RigFile {
    bones: Vec<String>,
    #[serde(default = "blend")]
    blend: f64,
    #[serde(default)]
    landing: Option<LandingFile>,
    clips: BTreeMap<String, ClipFile>,
    #[serde(default)]
    attack: Option<AttackFile>,
}

fn one() -> f64 {
    1.0
}

fn blend() -> f64 {
    0.12
}

fn finite(what: &str, x: f64, range: std::ops::RangeInclusive<f64>) -> Result<f64, String> {
    if x.is_finite() && range.contains(&x) {
        Ok(x)
    } else {
        Err(format!(
            "{what} {x} — нужно от {} до {}",
            range.start(),
            range.end()
        ))
    }
}

impl RigFile {
    fn pose(&self, what: &str, m: &BTreeMap<String, BoneValue>) -> Result<Pose, String> {
        let mut p = Pose::zero(self.bones.len());
        for (name, v) in m {
            let Some(i) = self.bones.iter().position(|b| b == name) else {
                return Err(format!(
                    "{what}: кости «{name}» нет в bones; есть: {}",
                    self.bones.join(", ")
                ));
            };
            let (a, x, y) = match *v {
                BoneValue::Angle(a) => (a, 0.0, 0.0),
                BoneValue::Full(a, x, y) => (a, x, y),
            };
            p.0[i] = BonePose {
                angle: finite(&format!("{what}, «{name}»: поворот"), a, -3600.0..=3600.0)?,
                offset: [
                    finite(&format!("{what}, «{name}»: сдвиг"), x, -100.0..=100.0)?,
                    finite(&format!("{what}, «{name}»: сдвиг"), y, -100.0..=100.0)?,
                ],
            };
        }
        Ok(p)
    }

    fn keys(&self, what: &str, keys: &[KeyFile], end: f64) -> Result<Vec<(f64, Pose)>, String> {
        if keys.is_empty() || keys.len() > 256 {
            return Err(format!("{what}: нужно от 1 до 256 поз в keys"));
        }
        let mut out: Vec<(f64, Pose)> = Vec::with_capacity(keys.len());
        for (i, k) in keys.iter().enumerate() {
            let here = format!("{what}, поза {}", i + 1);
            let at = finite(&format!("{here}: at"), k.at, 0.0..=end)?;
            if out.last().is_some_and(|(prev, _)| *prev >= at) {
                return Err(format!(
                    "{here}: at {at} — позы идут по порядку, без повторов"
                ));
            }
            out.push((at, self.pose(&here, &k.pose)?));
        }
        Ok(out)
    }

    fn build(self) -> Result<Rig, String> {
        let n = self.bones.len();
        if n == 0 || n > MAX_BONES {
            return Err(format!("bones: нужно от 1 до {MAX_BONES} костей"));
        }
        for (i, b) in self.bones.iter().enumerate() {
            if b.trim().is_empty() || self.bones[..i].contains(b) {
                return Err(format!("bones: кость «{b}» пустая или повторяется"));
            }
        }
        let blend = finite("blend", self.blend, 0.0..=5.0)?;
        for name in self.clips.keys() {
            if Clip::parse(name).is_none() {
                return Err(format!(
                    "клипа «{name}» нет; бывают: {}",
                    Clip::ALL.map(Clip::label).join(", ")
                ));
            }
        }
        let Some(idle) = self.clips.get(Clip::Idle.label()) else {
            return Err("нужен клип «стоит»".into());
        };
        let _ = idle;
        let mut clips = Vec::with_capacity(Clip::ALL.len());
        let (mut stride, mut steps, mut speed) = (0.32, Vec::new(), false);
        for c in Clip::ALL {
            let name = c.label();
            let f = self
                .clips
                .get(name)
                .or_else(|| self.clips.get(Clip::Idle.label()))
                .expect("«стоит» есть");
            let here = format!("клип «{name}»");
            let length = if c == Clip::Run && self.clips.contains_key(name) {
                if f.length.is_some() {
                    return Err(format!("{here}: у бега вместо length — stride"));
                }
                stride = finite(
                    &format!("{here}: stride"),
                    f.stride.unwrap_or(0.32),
                    0.01..=100.0,
                )?;
                for s in &f.steps {
                    steps.push(finite(&format!("{here}: steps"), *s, 0.0..=1.0)?);
                }
                speed = f.speed;
                1.0
            } else {
                if f.stride.is_some() || !f.steps.is_empty() || f.speed {
                    return Err(format!("{here}: stride, steps и speed — только у «бежит»"));
                }
                match f.length {
                    Some(l) => finite(&format!("{here}: length"), l, 0.01..=600.0)?,
                    None => 0.0,
                }
            };
            let end = if length > 0.0 { length } else { 600.0 };
            let keys = self.keys(&here, &f.keys, end)?;
            if length > 0.0 && keys.last().is_some_and(|(at, _)| *at >= length) && keys.len() > 1 {
                return Err(format!(
                    "{here}: at последней позы меньше length (круг замыкается на первую)"
                ));
            }
            let mut spin = Vec::new();
            for (b, deg) in &f.spin {
                if length <= 0.0 {
                    return Err(format!(
                        "{here}: spin — только у клипа по кругу (length или бег)"
                    ));
                }
                let Some(i) = self.bones.iter().position(|x| x == b) else {
                    return Err(format!("{here}, spin: кости «{b}» нет в bones"));
                };
                spin.push((
                    i,
                    finite(&format!("{here}, spin «{b}»"), *deg, -36000.0..=36000.0)?,
                ));
            }
            clips.push(Track { length, keys, spin });
        }
        let attack = match &self.attack {
            Some(a) => {
                let keys = self.keys("attack", &a.keys, ATTACK_LENGTH)?;
                let fade_in = finite("attack: fade_in", a.fade_in, 0.0..=ATTACK_LENGTH)?;
                let fade_out = finite("attack: fade_out", a.fade_out, 0.0..=ATTACK_LENGTH)?;
                let mut used = vec![false; n];
                for k in &a.keys {
                    for name in k.pose.keys() {
                        if let Some(i) = self.bones.iter().position(|b| b == name) {
                            used[i] = true;
                        }
                    }
                }
                let track = Track {
                    length: 0.0,
                    keys,
                    spin: Vec::new(),
                };
                Some((track, fade_in, fade_out, used))
            }
            None => None,
        };
        let landing = match &self.landing {
            Some(l) => (
                finite("landing: time", l.time, 0.0..=5.0)?,
                self.pose("landing", &l.pose)?,
            ),
            None => (0.0, Pose::zero(n)),
        };
        Ok(Rig {
            bones: self.bones,
            blend,
            clips,
            stride,
            steps,
            speed,
            attack,
            landing,
        })
    }
}

/// Что случилось в анимации за шаг.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimEvents {
    /// Нога встала на землю (звук шага и пыль).
    pub step: bool,
}

/// Состояние тела и удара, от которого считается поза.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimInput {
    pub on_ground: bool,
    pub vel: [f64; 2],
    /// Наибольшая скорость бега (для размаха ног).
    pub run_speed: f64,
    pub wall: bool,
    pub dashing: bool,
    pub hanging: bool,
    pub climbing: bool,
    /// Удар: 0–1 замах, 1–2 удар, 2–3 возврат ([`Fighter::progress`]).
    pub attack: Option<f64>,
    /// Только что приземлился.
    pub landed: bool,
}

impl AnimInput {
    pub fn of(body: &Body, tuning: &Tuning, fighter: &Fighter, attack: &AttackTuning) -> Self {
        Self {
            on_ground: body.on_ground,
            vel: body.vel,
            run_speed: tuning.speed,
            wall: body.wall != 0.0,
            dashing: body.dashing,
            hanging: body.on_ledge() && !body.climbing(),
            climbing: body.climbing(),
            attack: fighter.progress(attack),
            landed: false,
        }
    }

    fn clip(&self) -> Clip {
        if self.climbing {
            Clip::Climb
        } else if self.hanging {
            Clip::Hang
        } else if self.dashing {
            Clip::Dash
        } else if !self.on_ground && self.wall {
            Clip::Slide
        } else if !self.on_ground {
            if self.vel[1] > 0.0 {
                Clip::Jump
            } else {
                Clip::Fall
            }
        } else if self.vel[0].abs() > 0.15 {
            Clip::Run
        } else {
            Clip::Idle
        }
    }
}

/// Анимация одного персонажа: его позы, какой клип, переход, фаза бега.
#[derive(Clone, Debug, PartialEq)]
pub struct Animator {
    rig: Arc<Rig>,
    clip: Clip,
    /// Время в клипе, секунды.
    time: f64,
    /// Фаза бега: целая часть — сколько полных шагов, дробная — где ноги.
    phase: f64,
    /// Поза, из которой идёт переход, и сколько он уже идёт.
    from: Pose,
    blend: f64,
    land_left: f64,
    pose: Pose,
    attacking: bool,
}

impl Default for Animator {
    fn default() -> Self {
        Self::new(Rig::hero())
    }
}

impl Animator {
    pub fn new(rig: Arc<Rig>) -> Self {
        let pose = rig.track(Clip::Idle).at(0.0, rig.bones.len());
        Self {
            clip: Clip::Idle,
            time: 0.0,
            phase: 0.0,
            from: pose.clone(),
            blend: rig.blend,
            land_left: 0.0,
            pose,
            attacking: false,
            rig,
        }
    }

    /// Позы этого персонажа.
    pub fn rig(&self) -> &Arc<Rig> {
        &self.rig
    }

    /// Текущая поза.
    pub fn pose(&self) -> &Pose {
        &self.pose
    }

    pub fn clip(&self) -> Clip {
        self.clip
    }

    /// Бьёт ли персонаж (поза удара наложена).
    pub fn attacking(&self) -> bool {
        self.attacking
    }

    /// Шаг анимации длиной `dt`.
    pub fn step(&mut self, input: &AnimInput, dt: f64) -> AnimEvents {
        let rig = self.rig.clone();
        let n = rig.bones.len();
        let mut events = AnimEvents::default();
        let clip = input.clip();
        if clip != self.clip {
            self.from = self.pose.clone();
            self.blend = 0.0;
            self.clip = clip;
            self.time = 0.0;
            if clip == Clip::Run {
                self.phase = RUN_START;
            }
        }
        self.time += dt;
        self.blend = (self.blend + dt).min(rig.blend);
        if input.landed {
            self.land_left = rig.landing.0;
        }
        self.land_left = (self.land_left - dt).max(0.0);

        let k = (input.vel[0].abs() / input.run_speed.max(1e-6)).min(1.0);
        let track = rig.track(clip);
        let mut target = if clip == Clip::Run {
            let before = self.phase;
            self.phase += input.vel[0].abs() * dt / rig.stride;
            let after = self.phase;
            events.step = rig
                .steps
                .iter()
                .any(|s| (after - s).floor() > (before - s).floor());
            let p = track.at(self.phase, n);
            let mut p = if rig.speed { p.scaled(k) } else { p };
            track.spun(self.phase, &mut p);
            p
        } else {
            let mut p = track.at(self.time, n);
            track.spun(self.time, &mut p);
            p
        };
        if self.land_left > 0.0 && rig.landing.0 > 0.0 {
            let s = self.land_left / rig.landing.0;
            for (t, l) in target.0.iter_mut().zip(&rig.landing.1.0) {
                t.add(*l, s);
            }
        }
        let mut pose = if rig.blend > 0.0 {
            self.from.lerp(&target, smooth(self.blend / rig.blend))
        } else {
            target
        };
        self.attacking = input.attack.is_some();
        if let (Some(p), Some((track, fade_in, fade_out, used))) = (input.attack, &rig.attack) {
            let w = if p < *fade_in {
                smooth(p / fade_in)
            } else if p > ATTACK_LENGTH - fade_out {
                smooth((ATTACK_LENGTH - p) / fade_out)
            } else {
                1.0
            };
            let over = track.at(p, n);
            for (i, b) in pose.0.iter_mut().enumerate() {
                if used[i] {
                    let o = over.0[i];
                    b.angle += (o.angle - b.angle) * w;
                    b.offset[0] += (o.offset[0] - b.offset[0]) * w;
                    b.offset[1] += (o.offset[1] - b.offset[1]) * w;
                }
            }
        }
        self.pose = pose;
        events
    }
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 60.0;

    fn bone(name: &str) -> usize {
        Rig::hero().bone(name).expect(name)
    }

    fn running(vx: f64) -> AnimInput {
        AnimInput {
            on_ground: true,
            vel: [vx, 0.0],
            run_speed: 1.6,
            ..AnimInput::default()
        }
    }

    #[test]
    fn steps_come_from_distance_not_time() {
        for vx in [0.8, 1.6] {
            let mut a = Animator::default();
            let steps = (0..120).filter(|_| a.step(&running(vx), DT).step).count() as f64;
            // За 2 с пройдено 2·vx, на шаг — половина stride.
            let expected = 2.0 * vx / (Rig::hero().stride * 0.5);
            assert!(
                (steps - expected).abs() <= 1.0,
                "{vx}: {steps} / {expected}"
            );
            assert_eq!(a.clip(), Clip::Run);
        }
        let mut a = Animator::default();
        assert!(
            (0..120).all(|_| !a.step(&running(0.0), DT).step),
            "стоит — без шагов"
        );
    }

    #[test]
    fn legs_swing_opposite_and_wider_when_faster() {
        let swing = |vx: f64| {
            let mut a = Animator::default();
            let mut most: f64 = 0.0;
            for _ in 0..90 {
                a.step(&running(vx), DT);
                let p = a.pose();
                assert!(
                    (p.bone(bone("нога")).angle + p.bone(bone("нога_сзади")).angle).abs() < 1e-6
                        || a.blend < a.rig.blend
                );
                most = most.max(p.bone(bone("нога")).angle.abs());
            }
            most
        };
        assert!(swing(1.6) > 35.0);
        assert!(swing(0.5) < swing(1.6) * 0.5);
    }

    #[test]
    fn attack_raises_then_swings_the_arm_and_keeps_legs_running() {
        let mut a = Animator::default();
        let t = AttackTuning::default();
        let mut input = running(1.6);
        for _ in 0..30 {
            a.step(&input, DT);
        }
        input.attack = Some(0.999);
        a.step(&input, DT);
        assert!(a.pose().bone(bone("рука")).angle > 180.0, "замах за голову");
        input.attack = Some(1.5);
        a.step(&input, DT);
        assert!(a.pose().bone(bone("рука")).angle < 90.0, "взмах вперёд");
        assert!(a.pose().bone(bone("нога")).angle.abs() > 1.0, "ноги бегут");
        assert!(a.attacking());
        // Фазы удара настоящего бойца.
        let mut f = Fighter::default();
        f.step(&t, true, true, 1.0, DT);
        let p = f.progress(&t).expect("удар начат");
        assert!((0.0..1.0).contains(&p));
        for _ in 0..3 {
            f.step(&t, false, true, 1.0, DT);
        }
        let p = f.progress(&t).unwrap();
        assert!((1.0..2.0).contains(&p) && f.striking(), "{p}");
    }

    #[test]
    fn switching_clips_blends_without_jumps() {
        let mut a = Animator::default();
        let states = [
            running(1.6),
            AnimInput {
                vel: [1.0, 2.0],
                run_speed: 1.6,
                ..AnimInput::default()
            },
            AnimInput {
                vel: [1.0, -2.0],
                run_speed: 1.6,
                ..AnimInput::default()
            },
            AnimInput {
                dashing: true,
                run_speed: 1.6,
                ..AnimInput::default()
            },
            AnimInput {
                hanging: true,
                run_speed: 1.6,
                ..AnimInput::default()
            },
            AnimInput {
                on_ground: true,
                landed: true,
                run_speed: 1.6,
                ..AnimInput::default()
            },
        ];
        let mut last = a.pose().clone();
        for s in &states {
            for i in 0..20 {
                let mut s = *s;
                s.landed &= i == 0;
                a.step(&s, DT);
                for b in 0..Rig::hero().bones.len() {
                    let d = (a.pose().bone(b).angle - last.bone(b).angle).abs();
                    // Резкие смены (падение → рывок, руки через голову) — до 60° за кадр.
                    assert!(d < 60.0, "{b:?} скачок {d}° в {:?}", a.clip());
                }
                last = a.pose().clone();
            }
        }
    }

    #[test]
    fn hero_file_names_its_bones() {
        let rig = Rig::hero();
        assert_eq!(rig.bones.len(), 7);
        assert!(rig.names().contains("рука_сзади"));
        assert_eq!(rig.bone("хвост"), None);
        assert_eq!(rig.bone("тело"), Some(0));
    }

    #[test]
    fn idle_breathes_smoothly_around_the_keys() {
        let mut a = Animator::default();
        let head = bone("голова");
        let mut most: f64 = 0.0;
        let mut last = a.pose().bone(head).angle;
        for _ in 0..144 {
            a.step(
                &AnimInput {
                    on_ground: true,
                    run_speed: 1.6,
                    ..AnimInput::default()
                },
                DT,
            );
            let h = a.pose().bone(head).angle;
            assert!((h - last).abs() < 0.5, "без рывков: {last} → {h}");
            last = h;
            most = most.max(h.abs());
        }
        // Ключ 2° — кривая через ключи чуть перелетает, но рядом.
        assert!((1.8..2.6).contains(&most), "{most}");
    }

    #[test]
    fn own_file_with_other_bones_and_mistakes() {
        let rig = Rig::parse(
            r#"(
                bones: ["корпус", "колесо"],
                clips: {
                    "стоит": (keys: [(at: 0, pose: {"колесо": 0})]),
                    "бежит": (stride: 0.5, steps: [0.5], keys: [
                        (at: 0, pose: {"колесо": 0}),
                        (at: 0.5, pose: {"колесо": -180, "корпус": (3, 0, 0.01)}),
                    ]),
                },
            )"#,
        )
        .unwrap();
        assert_eq!(rig.bone("колесо"), Some(1));
        let mut a = Animator::new(Arc::new(rig));
        let steps = (0..60).filter(|_| a.step(&running(1.0), DT).step).count();
        // 1 с со скоростью 1 — два круга по 0,5, нога «встаёт» раз за круг.
        assert!((1..=3).contains(&steps), "{steps}");
        assert!(
            a.pose().bone(5) == BonePose::default(),
            "кости вне позы — ноль"
        );
        // Нет «прыгает» — берётся «стоит».
        a.step(
            &AnimInput {
                vel: [0.0, 2.0],
                ..AnimInput::default()
            },
            DT,
        );
        assert_eq!(a.clip(), Clip::Jump);

        for (text, want) in [
            (r#"(bones: ["а"], clips: {})"#, "нужен клип «стоит»"),
            (
                r#"(bones: ["а"], clips: {"летит": (keys: [(at: 0)])})"#,
                "клипа «летит» нет",
            ),
            (
                r#"(bones: ["а"], clips: {"стоит": (keys: [(at: 0, pose: {"б": 1})])})"#,
                "кости «б» нет",
            ),
            (
                r#"(bones: ["а"], clips: {"стоит": (length: 1, keys: [(at: 0.5), (at: 0.2)])})"#,
                "по порядку",
            ),
            (
                r#"(bones: ["а", "а"], clips: {"стоит": (keys: [(at: 0)])})"#,
                "повторяется",
            ),
            (
                r#"(bones: ["а"], clips: {"стоит": (keys: [(at: 0)])}, лишнее: 1)"#,
                "строка 1",
            ),
            (
                r#"(bones: ["а"], clips: {"стоит": (stride: 1, keys: [(at: 0)])})"#,
                "только у «бежит»",
            ),
        ] {
            let e = Rig::parse(text).unwrap_err();
            assert!(e.contains(want), "{text}: {e}");
        }
    }
}
