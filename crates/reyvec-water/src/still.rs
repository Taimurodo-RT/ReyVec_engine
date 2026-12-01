//! Спокойная вода: уровень в прямоугольнике. Самая дешёвая — ничего не считает.
//! Рябь пружинками (10.8) и волны по формуле (10.19) лягут поверх неё.

use crate::Sample;

#[derive(Clone, Debug)]
pub struct Still {
    x: (f32, f32),
    z: Option<(f32, f32)>,
    bottom: f32,
    level: f32,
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
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Новый уровень (насос, шлюз, сохранение).
    pub fn set_level(&mut self, level: f32) {
        self.level = level;
    }

    pub fn sample(&self, at: [f32; 3]) -> Option<Sample> {
        let inside = |v: f32, (a, b): (f32, f32)| v >= a && v <= b;
        if !inside(at[0], self.x)
            || self.z.is_some_and(|z| !inside(at[2], z))
            || at[1] < self.bottom
            || at[1] >= self.level
        {
            return None;
        }
        Some(Sample {
            surface: self.level,
            depth: self.level - at[1],
            flow: [0.0; 3],
        })
    }
}
