//! Акустика места (Зф.1): эхо помещения и глухой звук — эффекты библиотеки `fundsp`.
//!
//! Игра называет, где звучат звуки ([`Acoustics`]: сколько эха, какое помещение, насколько
//! глухо; заготовки «пещера», «зал» и зоны уровня — у мира, `reyvec_frame::Acoustics`),
//! служба собирает из этого цепочку эффектов `fundsp` в обычном потоке и
//! отдаёт смесителю через «гнездо» (`fundsp::slot`): старая цепочка плавно затихает,
//! новая нарастает, а в потоке звука ничего не выделяется и не освобождается — старые
//! цепочки возвращаются назад и освобождаются здесь же, при следующей смене.
//!
//! Эффекты действуют на шину звуков игры ([`crate::Bus::Sfx`]): шаги, удары, звуки из
//! скриптов. Музыка и голос реплик звучат как записаны — это не звуки «в комнате».

use fundsp::audiounit::AudioUnit;
use fundsp::prelude32::{Fade, U2, lowpass_hz, multipass, reverb_stereo};
use fundsp::slot::{Slot, SlotBackend};

/// Где звучат звуки игры: эхо и глухота.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Acoustics {
    /// Сколько эха подмешано к звуку: 0 — нет, 1 — эхо громкое, как сам звук.
    pub echo: f32,
    /// Размер помещения, м (от [`ROOM_MIN`] до [`ROOM_MAX`]): чем больше, тем реже и
    /// дальше отражения.
    pub room: f32,
    /// Сколько секунд эхо затихает (до тишины −60 дБ).
    pub time: f32,
    /// Насколько глухо: 0 — как есть, 1 — как сквозь толщу воды или стену (остаются
    /// только низкие частоты).
    pub muffle: f32,
}

/// Наименьший и наибольший размер помещения, м: столько умеет эхо `fundsp`.
pub const ROOM_MIN: f32 = 10.0;
pub const ROOM_MAX: f32 = 30.0;
/// Самое долгое эхо, с.
pub const TIME_MAX: f32 = 10.0;

/// Частота среза при полной глухоте и без неё, Гц.
const CUT_DEEP: f32 = 300.0;
const CUT_OPEN: f32 = 20_000.0;

/// За сколько секунд одна акустика сменяет другую.
pub const FADE_SECONDS: f64 = 0.6;

impl Default for Acoustics {
    fn default() -> Self {
        Self::DRY
    }
}

impl Acoustics {
    /// Открытое место: ни эха, ни глухоты.
    pub const DRY: Self = Self {
        echo: 0.0,
        room: ROOM_MIN,
        time: 0.5,
        muffle: 0.0,
    };
    /// Те же значения, но в допустимых пределах (не число — как у [`Self::DRY`]).
    pub fn clamped(self) -> Self {
        let fix = |v: f32, lo: f32, hi: f32, or: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { or }
        };
        Self {
            echo: fix(self.echo, 0.0, 1.0, 0.0),
            room: fix(self.room, ROOM_MIN, ROOM_MAX, ROOM_MIN),
            time: fix(self.time, 0.1, TIME_MAX, 0.5),
            muffle: fix(self.muffle, 0.0, 1.0, 0.0),
        }
    }

    /// Нет ни эха, ни глухоты: звук проходит как есть.
    pub fn is_dry(&self) -> bool {
        self.echo <= 0.0 && self.muffle <= 0.0
    }

    /// Частота среза глухоты, Гц: от 20 кГц (как есть) до 300 Гц, ровно по слуху
    /// (по степени, а не по прямой).
    pub fn cutoff_hz(&self) -> f32 {
        CUT_OPEN * (CUT_DEEP / CUT_OPEN).powf(self.muffle.clamp(0.0, 1.0))
    }

    /// Похожи настолько, что смена не слышна: тогда цепочка не пересобирается
    /// (зона плавно меняет акустику каждый кадр).
    pub fn near(&self, other: &Self) -> bool {
        (self.echo - other.echo).abs() < 0.01
            && (self.room - other.room).abs() < 0.25
            && (self.time - other.time).abs() < 0.05
            && (self.muffle - other.muffle).abs() < 0.01
    }
}

/// Цепочка эффектов шины звуков (два канала на входе и выходе) под частоту `rate`:
/// глухота (фильтр низких частот на каждый канал), потом звук и его эхо вместе.
pub(crate) fn chain(acoustics: Acoustics, rate: u32) -> Box<dyn AudioUnit> {
    let a = acoustics.clamped();
    let mut unit: Box<dyn AudioUnit> = match (a.muffle > 0.0, a.echo > 0.0) {
        (false, false) => Box::new(multipass::<U2>()),
        (true, false) => {
            let cut = a.cutoff_hz();
            Box::new(lowpass_hz(cut, 0.6) | lowpass_hz(cut, 0.6))
        }
        (muffled, true) => {
            // Глухота до эха: под водой глухо и само эхо.
            let cut = if muffled { a.cutoff_hz() } else { CUT_OPEN };
            Box::new(
                (lowpass_hz(cut, 0.6) | lowpass_hz(cut, 0.6))
                    >> (multipass::<U2>() & (a.echo * reverb_stereo(a.room, a.time, 0.5))),
            )
        }
    };
    unit.set_sample_rate(f64::from(rate.max(1)));
    // Вся память (линии задержки эха) — здесь, а не в потоке звука.
    unit.allocate();
    unit
}

/// Гнездо эффектов: передняя часть у службы, задняя — у смесителя.
pub(crate) fn slot(rate: u32) -> (Slot, Box<SlotBackend>) {
    let (front, mut back) = Slot::new(chain(Acoustics::DRY, rate));
    back.set_sample_rate(f64::from(rate.max(1)));
    back.allocate();
    (front, Box::new(back))
}

/// Сменить цепочку в гнезде на акустику `to` с плавным переходом.
pub(crate) fn set(front: &mut Slot, to: Acoustics, rate: u32) {
    front.set(Fade::Smooth, FADE_SECONDS, chain(to, rate));
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const ROOM: Acoustics = Acoustics {
        echo: 0.15,
        room: 10.0,
        time: 0.6,
        muffle: 0.0,
    };
    const CAVE: Acoustics = Acoustics {
        echo: 0.45,
        room: 30.0,
        time: 3.5,
        muffle: 0.0,
    };

    /// Щелчок в начале и тишина потом: что выходит из цепочки за `seconds` секунд.
    fn impulse(a: Acoustics, seconds: f32) -> Vec<(f32, f32)> {
        let mut unit = chain(a, RATE);
        let n = (seconds * RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let x = if i == 0 { 1.0 } else { 0.0 };
                let mut out = [0.0; 2];
                unit.tick(&[x, x], &mut out);
                (out[0], out[1])
            })
            .collect()
    }

    fn energy(s: &[(f32, f32)]) -> f32 {
        s.iter().map(|(l, r)| l * l + r * r).sum()
    }

    #[test]
    fn dry_passes_the_sound_as_is() {
        let out = impulse(Acoustics::DRY, 0.1);
        assert_eq!(out[0], (1.0, 1.0));
        assert!(out[1..].iter().all(|s| *s == (0.0, 0.0)));
    }

    /// В пещере после щелчка ещё долго слышно эхо, в комнате оно короче и тише, а
    /// ничего не уходит в бесконечность.
    #[test]
    fn cave_echoes_longer_than_a_room() {
        let tail = |a| {
            let out = impulse(a, 2.0);
            let half = RATE as usize / 2;
            assert!(out.iter().all(|(l, r)| l.is_finite() && r.is_finite()));
            assert!(out.iter().all(|(l, r)| l.abs() < 4.0 && r.abs() < 4.0));
            energy(&out[half..])
        };
        let cave = tail(CAVE);
        let room = tail(ROOM);
        assert!(cave > 1e-4, "в пещере нет эха: {cave}");
        assert!(cave > room * 10.0, "пещера {cave}, комната {room}");
    }

    /// Глухой звук: высокий тон почти пропадает, низкий проходит.
    #[test]
    fn muffle_keeps_low_and_drops_high_tones() {
        let tone = |hz: f32| {
            let a = Acoustics {
                muffle: 1.0,
                ..Acoustics::DRY
            };
            let mut unit = chain(a, RATE);
            let n = RATE as usize / 4;
            let mut e = 0.0;
            for i in 0..n {
                let x = (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin();
                let mut out = [0.0; 2];
                unit.tick(&[x, x], &mut out);
                if i > n / 2 {
                    e += out[0] * out[0];
                }
            }
            e / (n / 2) as f32
        };
        let low = tone(100.0);
        let high = tone(5_000.0);
        assert!(low > 0.3, "низкий тон пропал: {low}");
        assert!(
            high < low * 0.01,
            "высокий тон слышен: {high} при низком {low}"
        );
    }

    #[test]
    fn limits() {
        let wild = Acoustics {
            echo: 5.0,
            room: 1.0,
            time: f32::NAN,
            muffle: -1.0,
        }
        .clamped();
        assert_eq!(wild.echo, 1.0);
        assert_eq!(wild.room, ROOM_MIN);
        assert_eq!(wild.time, 0.5);
        assert_eq!(wild.muffle, 0.0);
        assert!((Acoustics::DRY.cutoff_hz() - 20_000.0).abs() < 1.0);
        assert!(Acoustics::DRY.is_dry() && !CAVE.is_dry());
    }
}
