//! Спокойная вода: уровень в прямоугольнике. Пока её не тронули, ничего не считает.
//! Рябь (10.8) — пружинки по столбикам поверхности (в 2D): упавший герой или ящик толкает
//! столбики, волна бежит в стороны и затухает, потом вода засыпает. Волны по формуле
//! (10.19) лягут поверх.

use crate::Sample;

/// Шаг столбиков ряби, единиц сцены.
const COLUMN: f32 = 0.04;
/// Скорость волны ряби, единиц в секунду.
const WAVE: f32 = 0.9;
/// Пружина к уровню (1/с²) и затухание (1/с).
const SPRING: f32 = 30.0;
const DAMP: f32 = 1.6;
/// Рябь меньше этого — вода засыпает.
const QUIET: f32 = 2e-4;

#[derive(Clone, Debug)]
pub struct Still {
    x: (f32, f32),
    z: Option<(f32, f32)>,
    bottom: f32,
    level: f32,
    /// Рябь в 2D: высота и скорость столбиков (пусто, пока вода спит).
    height: Vec<f32>,
    speed: Vec<f32>,
}

impl Still {
    /// Вода от `x.0` до `x.1` (и от `z.0` до `z.1` в 3D), от `bottom` до `level`.
    pub fn new(x: (f32, f32), z: Option<(f32, f32)>, bottom: f32, level: f32) -> Self {
        let order = |(a, b): (f32, f32)| (a.min(b), a.max(b));
        Still {
            x: order(x),
            z: z.map(order),
            bottom,
            level,
            height: Vec::new(),
            speed: Vec::new(),
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Новый уровень (насос, шлюз, сохранение).
    pub fn set_level(&mut self, level: f32) {
        self.level = level;
    }

    /// Столбиков ряби: по краям по одному.
    fn columns(&self) -> usize {
        (((self.x.1 - self.x.0) / COLUMN).round() as usize).max(1) + 1
    }

    fn column_x(&self, k: usize) -> f32 {
        let n = self.columns() - 1;
        self.x.0 + (self.x.1 - self.x.0) * k as f32 / n as f32
    }

    /// Рябь идёт (не спит).
    pub fn rippling(&self) -> bool {
        !self.height.is_empty()
    }

    /// Толкнуть поверхность в `x` со скоростью `speed` (вниз — меньше 0): упал герой,
    /// ящик, камень. Только у 2D-воды.
    pub fn splash(&mut self, x: f32, speed: f32) {
        if self.z.is_some() || x < self.x.0 || x > self.x.1 || speed == 0.0 {
            return;
        }
        if self.height.is_empty() {
            let n = self.columns();
            self.height = vec![0.0; n];
            self.speed = vec![0.0; n];
        }
        let n = self.columns() - 1;
        let f = (x - self.x.0) / (self.x.1 - self.x.0) * n as f32;
        let k = f.round() as usize;
        // На три столбика: середина сильнее.
        for (d, w) in [(-1isize, 0.25f32), (0, 0.5), (1, 0.25)] {
            if let Some(i) = k.checked_add_signed(d).filter(|&i| i <= n) {
                self.speed[i] += speed * w * 2.0;
            }
        }
    }

    /// Шаг ряби на `dt` секунд.
    pub fn step(&mut self, dt: f32) {
        if self.height.is_empty() || dt <= 0.0 {
            return;
        }
        let dx = (self.x.1 - self.x.0) / (self.columns() - 1) as f32;
        // Подшаги: волна за подшаг проходит не больше половины столбика.
        let n = ((WAVE * dt / (0.5 * dx)).ceil() as usize).max(1);
        let h = dt / n as f32;
        let c2 = WAVE * WAVE / (dx * dx);
        let last = self.height.len() - 1;
        for _ in 0..n {
            for i in 0..=last {
                // У стенок волна отражается: сосед за краем — сам столбик.
                let l = self.height[i.saturating_sub(1)];
                let r = self.height[(i + 1).min(last)];
                let y = self.height[i];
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

    /// Высота поверхности над `x` (с рябью).
    fn surface(&self, x: f32) -> f32 {
        if self.height.is_empty() {
            return self.level;
        }
        let n = self.columns() - 1;
        let f = ((x - self.x.0) / (self.x.1 - self.x.0) * n as f32).clamp(0.0, n as f32);
        let k = (f.floor() as usize).min(n.saturating_sub(1));
        let t = f - k as f32;
        let k1 = (k + 1).min(n);
        self.level + self.height[k] * (1.0 - t) + self.height[k1] * t
    }

    /// Прямоугольник воды `[x0, y0, x1, y1]` для рисования в 2D без ряби (у 3D-воды —
    /// нет).
    pub fn rect(&self) -> Option<[f32; 4]> {
        (self.z.is_none() && self.level > self.bottom).then_some([
            self.x.0,
            self.bottom,
            self.x.1,
            self.level,
        ])
    }

    /// Вода для рисования в 2D: один прямоугольник, а пока идёт рябь — по столбику.
    pub fn rects(&self, out: &mut Vec<[f32; 4]>) {
        let Some(r) = self.rect() else { return };
        if self.height.is_empty() {
            out.push(r);
            return;
        }
        let n = self.columns() - 1;
        let half = (self.x.1 - self.x.0) / n as f32 * 0.5;
        for k in 0..=n {
            let x = self.column_x(k);
            let top = (self.level + self.height[k]).max(self.bottom);
            out.push([
                (x - half).max(self.x.0),
                self.bottom,
                (x + half).min(self.x.1),
                top,
            ]);
        }
    }

    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        let inside = |v: f32, (a, b): (f32, f32)| v >= a && v <= b;
        if !inside(at[0], self.x) || self.z.is_some_and(|z| !inside(at[2], z)) {
            return None;
        }
        let surface = if self.z.is_some() {
            self.level
        } else {
            self.surface(at[0])
        };
        if at[1] < self.bottom || at[1] >= surface {
            return None;
        }
        Some(Sample {
            surface,
            depth: surface - at[1],
            flow: [0.0; 3],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splash_runs_both_ways_and_calms_down() {
        let mut s = Still::new((0.0, 4.0), None, -1.0, 0.0);
        assert!(!s.rippling());
        let mut one = Vec::new();
        s.rects(&mut one);
        assert_eq!(one.len(), 1, "спит — один прямоугольник");
        s.splash(2.0, -1.5);
        assert!(s.rippling());
        // Через полсекунды волна ушла от места на ~0,45 в обе стороны.
        for _ in 0..30 {
            s.step(1.0 / 60.0);
        }
        let near = |x: f32| (s.surface(x) - s.level).abs();
        assert!(near(1.6) > 1e-3 && near(2.4) > 1e-3, "волна не пошла");
        assert!((near(1.6) - near(2.4)).abs() < 1e-3, "волна не симметрична");
        assert!(near(0.2) < 1e-4, "волна обогнала саму себя");
        let mut many = Vec::new();
        s.rects(&mut many);
        assert_eq!(many.len(), s.columns());
        // Точка чуть ниже поднятой поверхности — в воде, глубина от ряби.
        let sample = s.sample([2.0, -0.5, 0.0]).expect("в воде");
        assert!((sample.surface - s.surface(2.0)).abs() < 1e-6);
        // Затухает и засыпает.
        for _ in 0..60 * 8 {
            s.step(1.0 / 60.0);
        }
        assert!(!s.rippling(), "рябь не уснула");
        assert_eq!(s.sample([2.0, -0.5, 0.0]).unwrap().surface, 0.0);
    }
}
