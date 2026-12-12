//! Эффекты по буквам (ТК.7): `{wave}`, `{shake}`, `{fade}`, `{grow}`, `{rainbow}`.
//!
//! Раскладка их не видит: буквы стоят на своих местах, а каждый кадр интерфейс
//! сдвигает, увеличивает или перекрашивает уже разложенную букву по [`LetterFx::at`].
//! Слова не прыгают, строки не переносятся заново.

use reyvec_vector::Color;

/// Какой эффект.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxKind {
    /// Буквы качаются вверх-вниз волной слева направо.
    Wave,
    /// Буквы дрожат на месте (страх, холод, злость).
    Shake,
    /// Буквы то гаснут, то проявляются волной.
    Fade,
    /// Буквы по очереди чуть увеличиваются.
    Grow,
    /// Цвет букв бежит по радуге.
    Rainbow,
    /// Свой эффект шейдером `{fx=имя}` (ТК.7б): файл `ui/fx/имя.slang` с функцией
    /// `letter`, считает видеокарта; здесь — номер имени в [`shader_name`].
    Shader(u16),
}

impl FxKind {
    /// Имя тега.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Wave => "wave",
            Self::Shake => "shake",
            Self::Fade => "fade",
            Self::Grow => "grow",
            Self::Rainbow => "rainbow",
            Self::Shader(_) => "fx",
        }
    }

    /// По имени тега.
    pub fn of_tag(tag: &str) -> Option<Self> {
        ALL.iter().copied().find(|k| k.tag() == tag)
    }
}

/// Номер имени своего эффекта `{fx=имя}`: одно имя — один номер на всю программу.
pub fn shader_id(name: &str) -> u16 {
    let mut names = SHADERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(i) = names.iter().position(|n| n == name) {
        return i as u16;
    }
    names.push(name.to_owned());
    (names.len() - 1).min(u16::MAX as usize) as u16
}

/// Имя своего эффекта по номеру из [`shader_id`].
pub fn shader_name(id: u16) -> Option<String> {
    let names = SHADERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    names.get(id as usize).cloned()
}

/// Путь файла своего эффекта от папки экрана: `fx/имя.slang`.
pub fn shader_path(name: &str) -> String {
    format!("fx/{name}.slang")
}

static SHADERS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Все эффекты по порядку (для подсказок и редактора).
pub const ALL: [FxKind; 5] = [
    FxKind::Wave,
    FxKind::Shake,
    FxKind::Fade,
    FxKind::Grow,
    FxKind::Rainbow,
];

/// Эффект куска строки: вид и сила (`{wave=2}` — вдвое сильнее, без числа — 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LetterFx {
    pub kind: FxKind,
    pub amount: f32,
}

/// Высота волны в долях размера шрифта при силе 1.
pub const WAVE_HEIGHT: f32 = 0.12;
/// Волн в секунду.
pub const WAVE_SPEED: f32 = 1.2;
/// Длина волны в размерах шрифта (сколько букв на одну волну примерно вдвое больше).
pub const WAVE_LENGTH: f32 = 3.5;
/// Размах дрожи в долях размера шрифта.
pub const SHAKE_SIZE: f32 = 0.05;
/// Сколько раз в секунду буква дёргается на новое место.
pub const SHAKE_RATE: f32 = 20.0;
/// Самая низкая прозрачность у `{fade}` при силе 1.
pub const FADE_LOW: f32 = 0.25;
/// Насколько увеличивается буква у `{grow}` при силе 1.
pub const GROW_BY: f32 = 0.18;
/// Оборотов радуги в секунду.
pub const RAINBOW_SPEED: f32 = 0.35;

/// Что сделать с буквой в этот миг.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxNow {
    /// Сдвиг в долях размера шрифта: x вправо, y вверх.
    pub shift: [f32; 2],
    /// Увеличение вокруг середины буквы.
    pub scale: f32,
    /// Множитель прозрачности.
    pub alpha: f32,
    /// Свой цвет (радуга): заменяет цвет буквы, прозрачность — её.
    pub color: Option<Color>,
}

impl FxNow {
    /// Буква как есть.
    pub const NONE: Self = Self {
        shift: [0.0; 2],
        scale: 1.0,
        alpha: 1.0,
        color: None,
    };
}

impl LetterFx {
    /// Буква с левым краем `x` (в размерах шрифта от начала блока) и номером `seq` в
    /// момент `time` секунд.
    pub fn at(self, x: f32, seq: u32, time: f32) -> FxNow {
        use std::f32::consts::TAU;
        let k = self.amount.max(0.0);
        // Фаза волны: бежит слева направо.
        let phase = TAU * (time * WAVE_SPEED - x / WAVE_LENGTH);
        let mut now = FxNow::NONE;
        match self.kind {
            FxKind::Wave => now.shift[1] = WAVE_HEIGHT * k * phase.sin(),
            FxKind::Shake => {
                // Новое место SHAKE_RATE раз в секунду, у каждой буквы своё.
                let tick = (time * SHAKE_RATE).floor() as u32;
                now.shift = [
                    SHAKE_SIZE * k * noise(seq, tick, 0),
                    SHAKE_SIZE * k * noise(seq, tick, 1),
                ];
            }
            FxKind::Fade => {
                let low = (1.0 - (1.0 - FADE_LOW) * k).clamp(0.0, 1.0);
                now.alpha = low + (1.0 - low) * (0.5 + 0.5 * phase.sin());
            }
            FxKind::Grow => now.scale = 1.0 + GROW_BY * k * (0.5 + 0.5 * phase.sin()).powi(3),
            // Свой шейдер: буква на месте, считает видеокарта.
            FxKind::Shader(_) => {}
            FxKind::Rainbow => {
                let hue =
                    (time * RAINBOW_SPEED * k.max(0.01) - x / (WAVE_LENGTH * 3.0)).rem_euclid(1.0);
                now.color = Some(rainbow(hue));
            }
        }
        now
    }
}

/// Число от −1 до 1, одно и то же для одних и тех же входов.
fn noise(seq: u32, tick: u32, axis: u32) -> f32 {
    let mut h = seq
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(tick.wrapping_mul(0x85EB_CA77))
        .wrapping_add(axis.wrapping_mul(0xC2B2_AE3D));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Яркий цвет радуги по доле круга `hue` (0..1), линейный.
fn rainbow(hue: f32) -> Color {
    let s = |c: f32| {
        let v = (((hue + c) * 6.0).rem_euclid(6.0) - 3.0).abs() - 1.0;
        // sRGB → линейный (приблизительно, γ 2.2): цвета разметки линейные.
        v.clamp(0.0, 1.0).powf(2.2)
    };
    Color {
        r: s(0.0),
        g: s(2.0 / 3.0),
        b: s(1.0 / 3.0),
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(kind: FxKind) -> LetterFx {
        LetterFx { kind, amount: 1.0 }
    }

    #[test]
    fn wave_runs_left_to_right_and_stays_small() {
        let w = fx(FxKind::Wave);
        let mut top: f32 = 0.0;
        for i in 0..200 {
            let t = i as f32 * 0.01;
            let a = w.at(0.0, 0, t).shift[1];
            top = top.max(a.abs());
            // Буква правее повторяет движение левой чуть позже.
            let later = w.at(1.0, 1, t + 1.0 / (WAVE_LENGTH * WAVE_SPEED)).shift[1];
            assert!((a - later).abs() < 1e-4, "{a} {later}");
        }
        assert!((top - WAVE_HEIGHT).abs() < 0.01, "{top}");
        assert_eq!(w.at(0.0, 0, 0.3).scale, 1.0);
    }

    #[test]
    fn shake_is_steady_within_a_tick_and_differs_between_letters() {
        let s = fx(FxKind::Shake);
        let a = s.at(0.0, 3, 0.501);
        assert_eq!(a, s.at(0.0, 3, 0.502));
        assert_ne!(a.shift, s.at(0.0, 4, 0.501).shift);
        assert_ne!(a.shift, s.at(0.0, 3, 0.501 + 1.0 / SHAKE_RATE).shift);
        for i in 0..500 {
            let n = s.at(0.0, i, i as f32 * 0.013).shift;
            assert!(n[0].abs() <= SHAKE_SIZE && n[1].abs() <= SHAKE_SIZE);
        }
    }

    #[test]
    fn fade_grow_and_rainbow_stay_in_range() {
        for i in 0..300 {
            let t = i as f32 * 0.017;
            let f = fx(FxKind::Fade).at(0.5, 0, t);
            assert!((FADE_LOW - 1e-4..=1.0 + 1e-4).contains(&f.alpha), "{f:?}");
            let g = fx(FxKind::Grow).at(0.5, 0, t);
            assert!((1.0..=1.0 + GROW_BY + 1e-4).contains(&g.scale), "{g:?}");
            let c = fx(FxKind::Rainbow).at(0.5, 0, t).color.unwrap();
            assert!([c.r, c.g, c.b].iter().all(|v| (0.0..=1.0).contains(v)));
            // Яркий: хотя бы одна составляющая полная.
            assert!(c.r.max(c.g).max(c.b) > 0.99, "{c:?}");
        }
        // Сила 0 — буква как есть.
        let none = LetterFx {
            kind: FxKind::Wave,
            amount: 0.0,
        };
        assert_eq!(none.at(2.0, 1, 0.7), FxNow::NONE);
    }

    #[test]
    fn tags_name_every_effect() {
        for k in ALL {
            assert_eq!(FxKind::of_tag(k.tag()), Some(k));
        }
        assert_eq!(FxKind::of_tag("b"), None);
        // Свой эффект — по имени файла, номер один на имя.
        let a = shader_id("blesk");
        assert_eq!(shader_id("blesk"), a);
        assert_ne!(shader_id("drugoy"), a);
        assert_eq!(shader_name(a).as_deref(), Some("blesk"));
        assert_eq!(shader_path("blesk"), "fx/blesk.slang");
        let f = LetterFx {
            kind: FxKind::Shader(a),
            amount: 1.0,
        };
        assert_eq!(f.at(1.0, 2, 0.5), FxNow::NONE);
    }
}
