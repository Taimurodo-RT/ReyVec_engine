//! Спокойная вода: уровень в прямоугольнике. Пока её не тронули, ничего не считает.
//! Рябь (10.8) — пружинки по столбикам поверхности (в 2D): упавший герой или ящик толкает
//! столбики, волна бежит в стороны и затухает, потом вода засыпает. Волны по формуле
//! (10.19) лягут поверх. Сама рябь — в `ripples.rs`, общая с клетками.

use crate::ripples::Ripples;
use crate::{Sample, Slice};

/// Шаг столбиков ряби, единиц сцены.
const COLUMN: f32 = 0.04;

#[derive(Clone, Debug)]
pub struct Still {
    x: (f32, f32),
    z: Option<(f32, f32)>,
    bottom: f32,
    level: f32,
    /// Рябь в 2D: столбики от края до края (спят, пока воду не тронули).
    ripples: Ripples,
}

impl Still {
    /// Вода от `x.0` до `x.1` (и от `z.0` до `z.1` в 3D), от `bottom` до `level`.
    pub fn new(x: (f32, f32), z: Option<(f32, f32)>, bottom: f32, level: f32) -> Self {
        let order = |(a, b): (f32, f32)| (a.min(b), a.max(b));
        let x = order(x);
        // Столбиков ряби: по краям по одному.
        let n = (((x.1 - x.0) / COLUMN).round() as usize).max(1);
        Still {
            x,
            z: z.map(order),
            bottom,
            level,
            ripples: Ripples::new(x.0, (x.1 - x.0) / n as f32, n + 1),
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Новый уровень (насос, шлюз, сохранение).
    pub fn set_level(&mut self, level: f32) {
        self.level = level;
    }

    /// Забрать до `area` м² воды у точки `at` (насос, 10.12): уровень опускается, но не
    /// ниже дна. Только 2D. Возвращает, сколько забрано.
    pub fn take(&mut self, at: [f32; 2], area: f32) -> f32 {
        let width = self.x.1 - self.x.0;
        if self.z.is_some() || at[0] < self.x.0 || at[0] > self.x.1 || width <= 0.0 {
            return 0.0;
        }
        if at[1] > self.level || at[1] < self.bottom {
            return 0.0;
        }
        let drop = (area / width).min(self.level - self.bottom).max(0.0);
        self.level -= drop;
        drop * width
    }

    /// Добавить `area` м² воды (насос, 10.12), если точка над водой по `x`: уровень
    /// поднимается. Возвращает, сколько добавлено.
    pub fn give(&mut self, at: [f32; 2], area: f32) -> f32 {
        let width = self.x.1 - self.x.0;
        if self.z.is_some() || at[0] < self.x.0 || at[0] > self.x.1 || width <= 0.0 || area <= 0.0 {
            return 0.0;
        }
        self.level += area / width;
        area
    }

    #[cfg(test)]
    fn columns(&self) -> usize {
        self.ripples.columns()
    }

    /// Рябь идёт (не спит).
    pub fn rippling(&self) -> bool {
        self.ripples.active()
    }

    /// Толкнуть поверхность в `x` со скоростью `speed` (вниз — меньше 0): упал герой,
    /// ящик, камень. Только у 2D-воды.
    pub fn splash(&mut self, x: f32, speed: f32) {
        if self.z.is_some() || x < self.x.0 || x > self.x.1 {
            return;
        }
        self.ripples.splash(x, speed);
    }

    /// Шаг ряби на `dt` секунд.
    pub fn step(&mut self, dt: f32) {
        self.ripples.step(dt, &|_| false);
    }

    /// Высота поверхности над `x` (с рябью).
    fn surface(&self, x: f32) -> f32 {
        self.level + self.ripples.offset(x)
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
        if !self.ripples.active() {
            out.push(r);
            return;
        }
        let n = self.ripples.columns();
        let half = (self.x.1 - self.x.0) / (n - 1) as f32 * 0.5;
        for k in 0..n {
            let x = self.ripples.column_x(k);
            let top = (self.level + self.ripples.at(k)).max(self.bottom);
            out.push([
                (x - half).max(self.x.0),
                self.bottom,
                (x + half).min(self.x.1),
                top,
            ]);
        }
    }

    /// Вода для рисования в 2D гладко (10.10): один срез, а пока идёт рябь — по срезу
    /// между соседними столбиками, верх по их высотам.
    pub fn slices(&self, out: &mut Vec<Slice>) {
        let Some(r) = self.rect() else { return };
        if !self.ripples.active() {
            out.push(Slice {
                x: [r[0], r[2]],
                bottom: r[1],
                top: [r[3], r[3]],
                open: true,
            });
            return;
        }
        let top = |k: usize| (self.level + self.ripples.at(k)).max(self.bottom);
        for k in 0..self.ripples.columns() - 1 {
            out.push(Slice {
                x: [self.ripples.column_x(k), self.ripples.column_x(k + 1)],
                bottom: self.bottom,
                top: [top(k), top(k + 1)],
                open: true,
            });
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
