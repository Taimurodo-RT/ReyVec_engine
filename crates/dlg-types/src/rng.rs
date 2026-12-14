//! Свой генератор случайных чисел.
//!
//! Алгоритмы закреплены навсегда: SplitMix64 для смешивания зёрен и PCG32 (XSH RR)
//! для потока чисел. Внешние крейты не обещают одинаковых чисел между версиями,
//! а нам нужно, чтобы сохранение и тест давали те же реплики через годы.
//! Зерно хода = mix(зерно мира, разговор, номер хода, поток).

/// Один шаг SplitMix64.
pub fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Смешать несколько чисел в одно зерно.
pub fn mix(parts: &[u64]) -> u64 {
    let mut h = 0x243F_6A88_85A3_08D3u64;
    for &p in parts {
        h = splitmix64(h ^ p);
    }
    h
}

/// Потоки случайности: у каждой цели свой, чтобы новая проверка в одном месте
/// не сдвигала числа в другом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Stream {
    RuleTie = 1,
    Template = 2,
    Modifier = 3,
    Naming = 4,
    Facts = 5,
    Lie = 6,
    Persona = 7,
    Rumor = 8,
    Npc = 9,
}

/// PCG32 (XSH RR, 64-битное состояние).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    const MUL: u64 = 6_364_136_223_846_793_005;

    pub fn new(seed: u64, stream: u64) -> Pcg32 {
        let mut r = Pcg32 {
            state: 0,
            inc: (stream << 1) | 1,
        };
        r.next_u32();
        r.state = r.state.wrapping_add(seed);
        r.next_u32();
        r
    }

    /// Генератор для одной цели одного хода.
    pub fn for_turn(world_seed: u64, conv: u64, turn: u64, stream: Stream) -> Pcg32 {
        Pcg32::new(mix(&[world_seed, conv, turn, stream as u64]), stream as u64)
    }

    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(Self::MUL).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    /// Равномерно в 0..n без смещения (метод Лемира с отбраковкой).
    pub fn below(&mut self, n: u32) -> u32 {
        if n <= 1 {
            return 0;
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let r = self.next_u32();
            let m = u64::from(r) * u64::from(n);
            if (m as u32) >= threshold {
                return (m >> 32) as u32;
            }
        }
    }

    /// Истина с вероятностью `percent` из 100.
    pub fn chance(&mut self, percent: u8) -> bool {
        self.below(100) < u32::from(percent)
    }

    /// Взвешенный выбор: индекс по весам. Пустой или нулевой список — None.
    pub fn weighted(&mut self, weights: &[u32]) -> Option<usize> {
        let total: u64 = weights.iter().map(|&w| u64::from(w)).sum();
        if total == 0 {
            return None;
        }
        let total = u32::try_from(total).unwrap_or(u32::MAX);
        let mut x = self.below(total);
        for (i, &w) in weights.iter().enumerate() {
            if x < w {
                return Some(i);
            }
            x -= w;
        }
        Some(weights.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Эталонные числа закреплены: если тест упал, сломан детерминизм сохранений.
    #[test]
    fn reference_values_are_fixed() {
        let mut r = Pcg32::new(42, 54);
        let v: Vec<u32> = (0..4).map(|_| r.next_u32()).collect();
        assert_eq!(v, [0xa15c_02b7, 0x7b47_f409, 0xba1d_3330, 0x83d2_f293]);
        assert_eq!(splitmix64(0), 0xe220_a839_7b1d_cdaf);
        assert_eq!(mix(&[1, 2, 3]), mix(&[1, 2, 3]));
        assert_ne!(mix(&[1, 2, 3]), mix(&[3, 2, 1]));
    }

    #[test]
    fn below_is_in_range_and_spread() {
        let mut r = Pcg32::new(7, 1);
        let mut counts = [0u32; 5];
        for _ in 0..5000 {
            counts[r.below(5) as usize] += 1;
        }
        assert!(counts.iter().all(|&c| c > 800 && c < 1200), "{counts:?}");
    }
}
