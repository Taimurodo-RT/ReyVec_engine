//! Рябь пружинками по столбикам поверхности в 2D (10.8, на клетках — 10.10): упавший
//! герой или ящик толкает столбики, волна бежит в стороны, затухает, и рябь засыпает.
//! Общая для спокойной воды и клеток: у спокойной столбики через 4 см, у клеток — по
//! столбцу клеток. Рябь только добавляется к поверхности, воды она не переносит.

/// Скорость волны ряби, единиц в секунду.
pub(crate) const WAVE: f32 = 0.9;
/// Пружина к уровню (1/с²) и затухание (1/с).
const SPRING: f32 = 30.0;
const DAMP: f32 = 1.6;
/// Рябь меньше этого — засыпает.
const QUIET: f32 = 2e-4;

/// Столбики `n` штук: первый в `x0`, дальше через `dx`.
#[derive(Clone, Debug)]
pub(crate) struct Ripples {
    x0: f32,
    dx: f32,
    n: usize,
    /// Высота и скорость столбиков (пусто, пока рябь спит).
    height: Vec<f32>,
    speed: Vec<f32>,
}

impl Ripples {
    pub(crate) fn new(x0: f32, dx: f32, n: usize) -> Self {
        Ripples {
            x0,
            dx: dx.max(1e-6),
            n: n.max(1),
            height: Vec::new(),
            speed: Vec::new(),
        }
    }

    pub(crate) fn columns(&self) -> usize {
        self.n
    }

    pub(crate) fn column_x(&self, k: usize) -> f32 {
        self.x0 + self.dx * k as f32
    }

    pub(crate) fn active(&self) -> bool {
        !self.height.is_empty()
    }

    /// Высота ряби в столбике `k` (ноль, пока спит).
    pub(crate) fn at(&self, k: usize) -> f32 {
        self.height.get(k).copied().unwrap_or(0.0)
    }

    /// Толкнуть поверхность в `x` со скоростью `speed` (вниз — меньше 0).
    pub(crate) fn splash(&mut self, x: f32, speed: f32) {
        let f = (x - self.x0) / self.dx;
        if speed == 0.0 || f < -0.5 || f > self.n as f32 - 0.5 {
            return;
        }
        if self.height.is_empty() {
            self.height = vec![0.0; self.n];
            self.speed = vec![0.0; self.n];
        }
        let k = (f.round().max(0.0) as usize).min(self.n - 1);
        // На три столбика: середина сильнее.
        for (d, w) in [(-1isize, 0.25f32), (0, 0.5), (1, 0.25)] {
            if let Some(i) = k.checked_add_signed(d).filter(|&i| i < self.n) {
                self.speed[i] += speed * w * 2.0;
            }
        }
    }

    /// Шаг ряби на `dt` секунд. `wall(k)` — столбик за стенкой (у клеток — сухой
    /// столбец): от него волна отражается, сам он не качается.
    pub(crate) fn step(&mut self, dt: f32, wall: &dyn Fn(usize) -> bool) {
        if self.height.is_empty() || dt <= 0.0 {
            return;
        }
        // Подшаги: волна за подшаг проходит не больше половины столбика.
        let subs = ((WAVE * dt / (0.5 * self.dx)).ceil() as usize).max(1);
        let h = dt / subs as f32;
        let c2 = WAVE * WAVE / (self.dx * self.dx);
        let last = self.n - 1;
        let walls: Vec<bool> = (0..self.n).map(wall).collect();
        for _ in 0..subs {
            for i in 0..=last {
                if walls[i] {
                    self.height[i] = 0.0;
                    self.speed[i] = 0.0;
                    continue;
                }
                // У стенок волна отражается: сосед за краем — сам столбик.
                let y = self.height[i];
                let l = if i > 0 && !walls[i - 1] {
                    self.height[i - 1]
                } else {
                    y
                };
                let r = if i < last && !walls[i + 1] {
                    self.height[i + 1]
                } else {
                    y
                };
                let a = c2 * (l + r - 2.0 * y) - SPRING * y - DAMP * self.speed[i];
                self.speed[i] += a * h;
            }
            for i in 0..=last {
                self.height[i] += self.speed[i] * h;
            }
        }
        let calm = self
            .height
            .iter()
            .zip(&self.speed)
            .all(|(y, v)| y.abs() < QUIET && v.abs() < QUIET * 10.0);
        if calm {
            self.height.clear();
            self.speed.clear();
        }
    }

    /// Рябь над `x` между столбиками (ноль, пока спит).
    pub(crate) fn offset(&self, x: f32) -> f32 {
        if self.height.is_empty() {
            return 0.0;
        }
        let last = self.n - 1;
        let f = ((x - self.x0) / self.dx).clamp(0.0, last as f32);
        let k = (f.floor() as usize).min(last.saturating_sub(1));
        let t = f - k as f32;
        let k1 = (k + 1).min(last);
        self.height[k] * (1.0 - t) + self.height[k1] * t
    }
}
