//! Звуки по рецепту (Зф.3): файл `.rsound` описывает звук словами — волна, высота,
//! огибающая, фильтр, — а служба собирает его библиотекой `fundsp` в отсчёты один раз,
//! в фоне, как читает файл WAV. Игре всё равно: `scene.sound("sounds/coin.rsound", x, y)`
//! звучит так же, как `.wav`.
//!
//! ```ron
//! (
//!     format: "reyvec-sound",
//!     version: 1,
//!     length: 0.35,
//!     layers: [
//!         // Монетка: высокий тон скачком вверх, быстро гаснет.
//!         (wave: Square, pitch: (988.0, 1319.0), envelope: (attack: 0.002, release: 0.3), volume: 0.4),
//!         (wave: Noise, start: 0.0, envelope: (attack: 0.0, release: 0.03), volume: 0.2,
//!          filter: (kind: High, hz: 4000.0)),
//!     ],
//! )
//! ```
//!
//! Слои звучат вместе. У слоя: `wave` — `Sine`, `Triangle`, `Saw`, `Square`, `Noise`
//! (белый шум), `Pink` (мягкий шум), `Brown` (глухой гул); `pitch` — высота, Гц: одно
//! число или `(от, до)` — плавно за время слоя (по слуху ровно, по степени); `start` —
//! с какой секунды слой вступает; `envelope` — нарастание `attack`, держание `hold`,
//! затухание `release`, с (громкость слоя вверх, ровно, вниз); `volume` — громкость;
//! `filter` — `(kind: Low | High | Band, hz: число или (от, до), q: 0.7)`; `drive` —
//! перегруз 0…1 (звук грязнее и громче). `seed` у рецепта — зерно шума: тот же рецепт
//! звучит одинаково при каждой сборке.

use std::fmt::Write as _;

use serde::Deserialize;

use fundsp::audiounit::AudioUnit;
use fundsp::prelude32::{
    bandpass, brown, highpass, lowpass, noise, pink, saw, sine, square, triangle,
};

/// Расширение файла рецепта.
pub const EXTENSION: &str = "rsound";
/// Это файл рецепта звука (по расширению).
pub fn is_recipe(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Самый длинный звук по рецепту, с.
pub const MAX_SECONDS: f32 = 30.0;
const FORMAT: &str = "reyvec-sound";
const VERSION: u32 = 1;

/// Рецепт звука.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub format: String,
    pub version: u32,
    /// Длина звука, с; без неё — пока не затихнет последний слой.
    #[serde(default)]
    pub length: Option<f32>,
    /// Общая громкость.
    #[serde(default = "one")]
    pub volume: f32,
    /// Зерно шума.
    #[serde(default)]
    pub seed: u64,
    pub layers: Vec<Layer>,
}

fn one() -> f32 {
    1.0
}

fn half_q() -> f32 {
    0.7
}

/// Слой рецепта: одна волна со своей высотой, огибающей и фильтром.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub wave: Wave,
    #[serde(default = "a440")]
    pub pitch: Sweep,
    #[serde(default)]
    pub start: f32,
    #[serde(default)]
    pub envelope: Envelope,
    #[serde(default = "one")]
    pub volume: f32,
    #[serde(default)]
    pub filter: Option<Filter>,
    #[serde(default)]
    pub drive: f32,
}

fn a440() -> Sweep {
    Sweep::Fixed(440.0)
}

impl Layer {
    /// Новый слой: ровный тон 440 Гц, короткий звук.
    pub fn new(wave: Wave) -> Self {
        Self {
            wave,
            pitch: a440(),
            start: 0.0,
            envelope: Envelope::default(),
            volume: 1.0,
            filter: None,
            drive: 0.0,
        }
    }

    /// Слой одной строкой, как в файле; значения по умолчанию не пишутся.
    pub fn text(&self) -> String {
        let mut out = format!("(wave: {:?}", self.wave);
        if self.wave.tuned() {
            let _ = write!(out, ", pitch: {}", self.pitch.text());
        }
        if self.start != 0.0 {
            let _ = write!(out, ", start: {:?}", self.start);
        }
        let e = self.envelope;
        let _ = write!(
            out,
            ", envelope: (attack: {:?}, hold: {:?}, release: {:?})",
            e.attack, e.hold, e.release
        );
        if self.volume != 1.0 {
            let _ = write!(out, ", volume: {:?}", self.volume);
        }
        if let Some(f) = self.filter {
            let _ = write!(
                out,
                ", filter: (kind: {:?}, hz: {}, q: {:?})",
                f.kind,
                f.hz.text(),
                f.q
            );
        }
        if self.drive != 0.0 {
            let _ = write!(out, ", drive: {:?}", self.drive);
        }
        out.push(')');
        out
    }
}

/// Волна слоя.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    Noise,
    Pink,
    Brown,
}

/// Число или плавный переход `(от, до)` за время слоя.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Sweep {
    Fixed(f32),
    Glide(f32, f32),
}

impl Wave {
    pub const ALL: [Wave; 7] = [
        Wave::Sine,
        Wave::Triangle,
        Wave::Saw,
        Wave::Square,
        Wave::Noise,
        Wave::Pink,
        Wave::Brown,
    ];

    /// Есть ли у волны высота (у шумов нет).
    pub fn tuned(self) -> bool {
        !matches!(self, Wave::Noise | Wave::Pink | Wave::Brown)
    }

    /// Название по-русски.
    pub fn label(self) -> &'static str {
        match self {
            Wave::Sine => "ровный тон",
            Wave::Triangle => "мягкий тон",
            Wave::Saw => "пила",
            Wave::Square => "квадрат",
            Wave::Noise => "шум",
            Wave::Pink => "мягкий шум",
            Wave::Brown => "гул",
        }
    }
}

impl Sweep {
    /// Как в файле: `440.0` или `(440.0, 880.0)`.
    pub fn text(&self) -> String {
        match *self {
            Self::Fixed(v) => format!("{v:?}"),
            Self::Glide(a, b) => format!("({a:?}, {b:?})"),
        }
    }

    /// Начало и конец перехода (у числа — одно и то же).
    pub fn ends(&self) -> (f32, f32) {
        let [a, b] = self.values();
        (a, b)
    }

    /// Из начала и конца: равные — одно число.
    pub fn between(a: f32, b: f32) -> Self {
        if a == b {
            Self::Fixed(a)
        } else {
            Self::Glide(a, b)
        }
    }

    /// Значение в доле `t` (0…1) времени слоя: по степени (на слух ровно).
    fn at(&self, t: f32) -> f32 {
        match *self {
            Self::Fixed(v) => v,
            Self::Glide(a, b) if a > 0.0 && b > 0.0 => a * (b / a).powf(t.clamp(0.0, 1.0)),
            Self::Glide(a, b) => a + (b - a) * t.clamp(0.0, 1.0),
        }
    }

    fn values(&self) -> [f32; 2] {
        match *self {
            Self::Fixed(v) => [v, v],
            Self::Glide(a, b) => [a, b],
        }
    }
}

/// Огибающая: нарастание, держание, затухание, с.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Envelope {
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            attack: 0.005,
            hold: 0.0,
            release: 0.3,
        }
    }
}

impl Envelope {
    fn length(&self) -> f32 {
        self.attack + self.hold + self.release
    }

    /// Громкость в момент `t` от начала слоя.
    fn at(&self, t: f32) -> f32 {
        if t < 0.0 {
            0.0
        } else if t < self.attack {
            t / self.attack
        } else if t < self.attack + self.hold {
            1.0
        } else if self.release > 0.0 {
            let r = (t - self.attack - self.hold) / self.release;
            // Затухание по квадрату: на слух ровнее, чем по прямой.
            (1.0 - r).max(0.0).powi(2)
        } else {
            0.0
        }
    }
}

/// Фильтр слоя.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub kind: FilterKind,
    pub hz: Sweep,
    #[serde(default = "half_q")]
    pub q: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum FilterKind {
    Low,
    High,
    Band,
}

impl FilterKind {
    pub const ALL: [FilterKind; 3] = [FilterKind::Low, FilterKind::High, FilterKind::Band];

    /// Название по-русски.
    pub fn label(self) -> &'static str {
        match self {
            FilterKind::Low => "убрать высокие",
            FilterKind::High => "убрать низкие",
            FilterKind::Band => "только полоса",
        }
    }
}

impl Default for Recipe {
    fn default() -> Self {
        Self::new()
    }
}

impl Recipe {
    /// Читает рецепт и проверяет числа: ошибка — по-русски, с местом в файле.
    pub fn parse(text: &str) -> Result<Self, String> {
        let r: Self = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(text)
            .map_err(|e| format!("строка {}: {}", e.span.start.line, e.code))?;
        r.check()?;
        Ok(r)
    }

    fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("format: «{}», а нужно \"{FORMAT}\"", self.format));
        }
        if self.version != VERSION {
            return Err(format!(
                "version: {} — понимается только версия {VERSION}",
                self.version
            ));
        }
        if self.layers.is_empty() {
            return Err("layers: нет ни одного слоя".into());
        }
        let ok = |v: f32| v.is_finite() && v >= 0.0;
        for (i, l) in self.layers.iter().enumerate() {
            let n = i + 1;
            let e = l.envelope;
            if ![l.start, l.volume, l.drive, e.attack, e.hold, e.release]
                .into_iter()
                .all(ok)
            {
                return Err(format!(
                    "слой {n}: start, volume, drive и огибающая — числа не меньше 0"
                ));
            }
            if l.pitch
                .values()
                .into_iter()
                .any(|v| !v.is_finite() || v <= 0.0)
            {
                return Err(format!("слой {n}: pitch — высота в Гц больше 0"));
            }
            if let Some(f) = l.filter
                && (f
                    .hz
                    .values()
                    .into_iter()
                    .any(|v| !v.is_finite() || v <= 0.0)
                    || !f.q.is_finite()
                    || f.q <= 0.0)
            {
                return Err(format!("слой {n}: filter — hz и q больше 0"));
            }
        }
        if self.seconds() > MAX_SECONDS {
            return Err(format!(
                "звук длиной {:.1} с, а по рецепту можно не длиннее {MAX_SECONDS} с",
                self.seconds()
            ));
        }
        Ok(())
    }

    /// Новый рецепт: один слой ровного тона.
    pub fn new() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            length: None,
            volume: 1.0,
            seed: 0,
            layers: vec![Layer::new(Wave::Sine)],
        }
    }

    /// Проверяет рецепт, собранный не из файла (в редакторе).
    pub fn checked(&self) -> Result<(), String> {
        self.check()
    }

    /// Текст файла: комментарии из начала старого текста (`old`) и рецепт в одном виде.
    pub fn text(&self, old: &str) -> String {
        let mut out = String::new();
        for line in old.lines() {
            let t = line.trim_start();
            if !t.starts_with("//") && !t.is_empty() {
                break;
            }
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("(\n");
        let _ = writeln!(out, "    format: \"{FORMAT}\",");
        let _ = writeln!(out, "    version: {VERSION},");
        if let Some(l) = self.length {
            let _ = writeln!(out, "    length: {l:?},");
        }
        if self.volume != 1.0 {
            let _ = writeln!(out, "    volume: {:?},", self.volume);
        }
        if self.seed != 0 {
            let _ = writeln!(out, "    seed: {},", self.seed);
        }
        out.push_str("    layers: [\n");
        for l in &self.layers {
            let _ = writeln!(out, "        {},", l.text());
        }
        out.push_str("    ],\n)\n");
        out
    }

    /// Длина звука, с.
    pub fn seconds(&self) -> f32 {
        self.length.unwrap_or_else(|| {
            self.layers
                .iter()
                .map(|l| l.start + l.envelope.length())
                .fold(0.0, f32::max)
        })
    }

    /// Собирает звук в отсчёты одного канала с частотой `rate`.
    pub fn render(&self, rate: u32) -> Vec<f32> {
        let rate = rate.max(1);
        let n = (self.seconds() * rate as f32).ceil() as usize;
        let mut out = vec![0.0f32; n];
        for (i, layer) in self.layers.iter().enumerate() {
            render_layer(layer, self.seed.wrapping_add(i as u64), rate, &mut out);
        }
        for s in &mut out {
            *s = soft(*s * self.volume);
        }
        out
    }
}

/// Мягкое ограничение: громкий рецепт не хрипит цифровым срезом.
fn soft(x: f32) -> f32 {
    if x.abs() <= 0.9 {
        x
    } else {
        let over = x.abs() - 0.9;
        (0.9 + 0.1 * (over / (over + 0.1))).copysign(x)
    }
}

/// Добавляет слой в `out`: волна → фильтр → перегруз → огибающая.
fn render_layer(layer: &Layer, seed: u64, rate: u32, out: &mut [f32]) {
    let sr = f64::from(rate);
    let mut osc: Box<dyn AudioUnit> = match layer.wave {
        Wave::Sine => Box::new(sine()),
        Wave::Triangle => Box::new(triangle()),
        Wave::Saw => Box::new(saw()),
        Wave::Square => Box::new(square()),
        Wave::Noise => Box::new(noise().seed(seed)),
        Wave::Pink => Box::new(pink().seed(seed)),
        Wave::Brown => Box::new(brown().seed(seed)),
    };
    let tuned = osc.inputs() == 1;
    osc.set_sample_rate(sr);
    let mut filter: Option<Box<dyn AudioUnit>> = layer.filter.map(|f| {
        let mut u: Box<dyn AudioUnit> = match f.kind {
            FilterKind::Low => Box::new(lowpass()),
            FilterKind::High => Box::new(highpass()),
            FilterKind::Band => Box::new(bandpass()),
        };
        u.set_sample_rate(sr);
        u
    });
    let env = layer.envelope;
    let span = env.length().max(1e-6);
    let first = (layer.start * rate as f32) as usize;
    let nyquist = rate as f32 * 0.45;
    for (k, slot) in out.iter_mut().enumerate().skip(first) {
        let t = (k - first) as f32 / rate as f32;
        if t > span {
            break;
        }
        let along = t / span;
        let mut x = [0.0f32];
        if tuned {
            osc.tick(&[layer.pitch.at(along).min(nyquist)], &mut x);
        } else {
            osc.tick(&[], &mut x);
        }
        let mut s = x[0];
        if let (Some(u), Some(f)) = (filter.as_mut(), layer.filter) {
            let mut y = [0.0f32];
            u.tick(&[s, f.hz.at(along).min(nyquist), f.q], &mut y);
            s = y[0];
        }
        if layer.drive > 0.0 {
            let g = 1.0 + layer.drive * 9.0;
            s = (s * g).tanh() / g.tanh();
        }
        *slot += s * env.at(t) * layer.volume;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn coin() -> Recipe {
        Recipe::parse(
            r#"(format: "reyvec-sound", version: 1, length: 0.35, layers: [
                (wave: Square, pitch: (988.0, 1319.0), envelope: (attack: 0.002, release: 0.3), volume: 0.4),
                (wave: Noise, envelope: (attack: 0.0, release: 0.03), volume: 0.2,
                 filter: (kind: High, hz: 4000.0)),
            ])"#,
        )
        .unwrap()
    }

    #[test]
    fn a_recipe_renders_a_sound_of_its_length() {
        let s = coin().render(RATE);
        assert_eq!(s.len(), (0.35 * RATE as f32).ceil() as usize);
        assert!(s.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        let loud: f32 = s[..RATE as usize / 20].iter().map(|v| v * v).sum();
        assert!(loud > 1.0, "в начале тихо: {loud}");
        // К концу огибающая погасила звук.
        let tail: f32 = s[s.len() - 200..].iter().map(|v| v.abs()).sum();
        assert!(tail < 0.5, "хвост громкий: {tail}");
        // Тот же рецепт — те же отсчёты (шум по зерну).
        assert_eq!(s, coin().render(RATE));
    }

    /// Низкий фильтр на шуме: высоких частот почти нет — соседние отсчёты похожи.
    #[test]
    fn a_low_filter_softens_noise() {
        let raw = |filter: &str| {
            Recipe::parse(&format!(
                r#"(format: "reyvec-sound", version: 1, layers: [
                    (wave: Noise, envelope: (attack: 0.0, hold: 0.5, release: 0.0) {filter})])"#
            ))
            .unwrap()
            .render(RATE)
        };
        let roughness = |s: &[f32]| {
            let e: f32 = s.iter().map(|v| v * v).sum();
            let d: f32 = s.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
            d / e.max(1e-9)
        };
        let open = roughness(&raw(""));
        let soft = roughness(&raw(", filter: (kind: Low, hz: 300.0)"));
        assert!(soft < open * 0.05, "открытый {open}, с фильтром {soft}");
    }

    #[test]
    fn mistakes_are_told_in_words() {
        let err = |text: &str| Recipe::parse(text).unwrap_err();
        assert!(err(r#"(format: "x", version: 1, layers: [])"#).contains("format"));
        assert!(err(r#"(format: "reyvec-sound", version: 1, layers: [])"#).contains("слоя"));
        let e = err(r#"(format: "reyvec-sound", version: 1, layers: [(wave: Sine, pitch: -5.0)])"#);
        assert!(e.contains("слой 1") && e.contains("pitch"), "{e}");
        let e =
            err(r#"(format: "reyvec-sound", version: 1, length: 99.0, layers: [(wave: Sine)])"#);
        assert!(e.contains("30"), "{e}");
        let e = err(r#"(format: "reyvec-sound", version: 1, layers: [(wave: Bell)])"#);
        assert!(e.contains("строка 1"), "{e}");
        // Без длины — пока не затихнет последний слой.
        let r = Recipe::parse(
            r#"(format: "reyvec-sound", version: 1, layers: [
                (wave: Sine, start: 0.5, envelope: (attack: 0.1, hold: 0.2, release: 0.2))])"#,
        )
        .unwrap();
        assert!((r.seconds() - 1.0).abs() < 1e-6);
    }

    /// Текст рецепта читается обратно тем же рецептом, комментарии в начале остаются.
    #[test]
    fn recipe_text_reads_back() {
        let old = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../scenes/sounds/bell.rsound"),
        )
        .unwrap();
        let mut r = Recipe::parse(&old).unwrap();
        r.layers[0].pitch = Sweep::between(262.0, 200.0);
        r.layers.push(Layer::new(Wave::Pink));
        r.seed = 7;
        r.length = Some(2.0);
        let text = r.text(&old);
        assert!(text.starts_with("// Колокол двора"), "{text}");
        assert_eq!(Recipe::parse(&text).unwrap(), r, "{text}");
        assert_eq!(Recipe::parse(&coin().text("")).unwrap(), coin());
        assert_eq!(
            Recipe::parse(&Recipe::new().text("")).unwrap(),
            Recipe::new()
        );
    }

    /// Все рецепты примеров читаются и звучат.
    #[test]
    fn recipes_of_the_examples_are_good() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/sounds");
        let mut found = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if is_recipe(&path) {
                let text = std::fs::read_to_string(&path).unwrap();
                let r = Recipe::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                assert!(
                    r.render(RATE).iter().any(|v| v.abs() > 0.1),
                    "{}",
                    path.display()
                );
                found += 1;
            }
        }
        assert!(found >= 1);
    }
}
