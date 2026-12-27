//! Случайность генераторов: одно и то же число случайности даёт одну и ту же форму на
//! любом компьютере. Своя маленькая формула SplitMix64, а не библиотека: её вывод не
//! поменяется с обновлением зависимостей, и старые рецепты останутся прежними.

/// Поток случайных чисел из числа случайности рецепта.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Отдельный поток для части генератора (`"доски"`, `"столбы"`): добавили новую
    /// часть — у старых частей случайность та же.
    pub fn split(&self, part: &str) -> Self {
        let mut h = self.0 ^ 0x9e37_79b9_7f4a_7c15;
        for b in part.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        Self(h)
    }

    /// Следующее 64-битное число (SplitMix64).
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Число от 0 до 1 (1 не бывает).
    pub fn unit(&mut self) -> f32 {
        // 24 старших бита: ровно столько f32 различает в [0, 1).
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Число от `lo` до `hi`.
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    /// Число от `-amount` до `amount`.
    pub fn jitter(&mut self, amount: f32) -> f32 {
        self.range(-amount, amount)
    }

    /// «Да» с вероятностью `p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    /// Номер от 0 до `n - 1` (`n` больше нуля).
    pub fn pick(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_numbers_forever() {
        // Числа записаны: если формула поменяется, старые рецепты дадут другие формы.
        let mut r = Rng::new(0);
        assert_eq!(r.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(r.next_u64(), 0x6e78_9e6a_a1b9_65f4);
        let mut a = Rng::new(58375).split("доски");
        let mut b = Rng::new(58375).split("доски");
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn parts_and_seeds_differ() {
        let base = Rng::new(7);
        assert_ne!(
            base.split("доски").next_u64(),
            base.split("столбы").next_u64()
        );
        assert_ne!(Rng::new(7).next_u64(), Rng::new(8).next_u64());
    }

    #[test]
    fn unit_stays_in_range() {
        let mut r = Rng::new(1);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            assert!(r.pick(3) < 3);
        }
    }
}
