//! Правка карты высот 3D (10.17): кисти «поднять, опустить, сгладить, выкопать,
//! насыпать» и воронка взрыва. Правка — маленькое описание ([`TerrainEdit`]): одно и то
//! же описание, применённое к двум одинаковым картам, даёт одинаковые карты. Так правка
//! попадает и в землю рисования, и в землю физики (у потока логики своя копия карты):
//! кто правил, тот применяет у себя и передаёт описание другому.
//!
//! Правка помечает задетые куски ([`HeightMap::take_dirty`]): лучи видеокарты и физика
//! перестраивают только их.

use crate::height::HeightMap;

/// Кисть правки земли.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Brush {
    /// Поднять: середина круга на `strength` метров, к краю плавно меньше.
    Raise,
    /// Опустить, как `Raise`, вниз.
    Lower,
    /// Сгладить: каждая точка тянется к среднему соседей (`strength` от 0 до 1 — на какую
    /// долю за мазок).
    Smooth,
    /// Выкопать шар: земля опускается до низа шара с серединой `at` (лопата, яма).
    Dig,
    /// Насыпать шар: земля поднимается до верха шара с серединой `at`.
    Fill,
    /// Выровнять (Ур.10, как Flatten у Unreal): точки тянутся к высоте `at[1]`
    /// (`strength` от 0 до 1 — на какую долю за мазок, к краю круга слабее).
    Flatten,
}

/// Одна правка земли.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TerrainEdit {
    /// Кисть в круге `radius` около (x, z) точки `at`; высота `at` нужна шару
    /// `Dig` и `Fill`.
    Brush {
        brush: Brush,
        at: [f32; 3],
        radius: f32,
        strength: f32,
    },
    /// Воронка взрыва около (x, z): чаша глубиной `depth` повторяет склон (на склоне
    /// воронка тоже наклонная), вокруг — невысокий вал до полутора радиусов.
    Crater {
        at: [f32; 2],
        radius: f32,
        depth: f32,
    },
    /// Вырез (10.18): пустота под землёй — пещера, туннель. Карта высот не меняется.
    Cut(crate::Cut),
}

/// Вал воронки: высота в долях глубины и докуда он доходит (в радиусах).
const RIM: f32 = 0.2;
const RIM_OUT: f32 = 1.5;

impl TerrainEdit {
    /// Числа правки годятся: всё конечно, радиус больше нуля.
    pub fn is_valid(&self) -> bool {
        match *self {
            TerrainEdit::Brush {
                at,
                radius,
                strength,
                ..
            } => at.iter().all(|v| v.is_finite()) && radius > 0.0 && strength.is_finite(),
            TerrainEdit::Crater { at, radius, depth } => {
                at.iter().all(|v| v.is_finite()) && radius > 0.0 && depth.is_finite()
            }
            TerrainEdit::Cut(c) => c.is_valid(),
        }
    }
}

impl HeightMap {
    /// Применяет правку. Возвращает, сколько точек изменилось (негодная правка — 0).
    pub fn apply(&mut self, edit: &TerrainEdit) -> usize {
        if !edit.is_valid() {
            return 0;
        }
        let (x, z, reach) = match *edit {
            TerrainEdit::Brush { at, radius, .. } => (at[0], at[2], radius),
            TerrainEdit::Crater { at, radius, .. } => (at[0], at[1], radius * RIM_OUT),
            // Вырез — одна запись: «изменилась» одна точка, если он принят.
            TerrainEdit::Cut(c) => return usize::from(self.add_cut(c).is_ok()),
        };
        // Сначала новые высоты всех точек (сглаживание читает старые), потом запись.
        let near = self.points_near(x, z, reach);
        let fresh: Vec<f32> = near
            .iter()
            .map(|&(gi, gj)| {
                let [px, pz] = self.point_xz(gi, gj);
                let d = ((px - x).powi(2) + (pz - z).powi(2)).sqrt();
                let old = self.point(gi as isize, gj as isize);
                match *edit {
                    TerrainEdit::Brush {
                        brush,
                        at,
                        radius,
                        strength,
                    } => {
                        let w = falloff(d / radius);
                        let ball = (radius * radius - d * d).max(0.0).sqrt();
                        match brush {
                            Brush::Raise => old + strength * w,
                            Brush::Lower => old - strength * w,
                            Brush::Smooth => {
                                let (i, j) = (gi as isize, gj as isize);
                                let mut sum = 0.0;
                                for dj in -1..=1 {
                                    for di in -1..=1 {
                                        sum += self.point(i + di, j + dj);
                                    }
                                }
                                let k = (strength.clamp(0.0, 1.0) * w).clamp(0.0, 1.0);
                                old + (sum / 9.0 - old) * k
                            }
                            Brush::Dig => old.min(at[1] - ball),
                            Brush::Fill => old.max(at[1] + ball),
                            Brush::Flatten => {
                                let k = (strength.clamp(0.0, 1.0) * w).clamp(0.0, 1.0);
                                old + (at[1] - old) * k
                            }
                        }
                    }
                    TerrainEdit::Cut(_) => old,
                    TerrainEdit::Crater { radius, depth, .. } => {
                        let q = d / radius;
                        if q < 1.0 {
                            old - depth * (1.0 - q * q)
                        } else if q >= RIM_OUT {
                            old
                        } else {
                            let s = ((q - 1.0) / (RIM_OUT - 1.0)).clamp(0.0, 1.0);
                            old + depth * RIM * (std::f32::consts::PI * s).sin()
                        }
                    }
                }
            })
            .collect();
        let mut changed = 0;
        for (&(gi, gj), y) in near.iter().zip(fresh) {
            if y != self.point(gi as isize, gj as isize) {
                self.set_point(gi, gj, y);
                changed += 1;
            }
        }
        changed
    }
}

/// Сила кисти по расстоянию в долях радиуса: 1 в середине, плавно 0 на краю.
fn falloff(q: f32) -> f32 {
    let t = (1.0 - q).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::height::{HeightDesc, POINTS};

    fn map(shape: &str, chunks: u32) -> HeightMap {
        let d: HeightDesc = ron::from_str(&format!(
            "(chunks: ({chunks}, {chunks}), step: 0.5, shape: {shape})"
        ))
        .unwrap();
        HeightMap::new(&d, Vec::new()).unwrap()
    }

    fn brush(brush: Brush, at: [f32; 3], radius: f32, strength: f32) -> TerrainEdit {
        TerrainEdit::Brush {
            brush,
            at,
            radius,
            strength,
        }
    }

    #[test]
    fn flatten_pulls_ground_to_the_height() {
        let mut m = map("Flat(height: 2.0)", 2);
        m.apply(&brush(Brush::Raise, [0.0, 0.0, 0.0], 6.0, 3.0));
        m.apply(&brush(Brush::Flatten, [0.0, 2.5, 0.0], 3.0, 1.0));
        assert!(
            (m.height(0.0, 0.0) - 2.5).abs() < 1e-4,
            "в середине — ровно 2,5"
        );
        let edge = m.height(2.5, 0.0);
        assert!(edge > 2.5, "к краю круга слабее: {edge}");
        assert_eq!(m.height(10.0, 10.0), 2.0, "за кругом не тронуто");
    }

    #[test]
    fn raise_lower_dig_and_fill_shape_the_ground() {
        let mut m = map("Flat(height: 2.0)", 2);
        m.take_dirty();
        assert!(m.apply(&brush(Brush::Raise, [0.0, 0.0, 0.0], 4.0, 1.5)) > 100);
        assert!((m.height(0.0, 0.0) - 3.5).abs() < 1e-4);
        assert!(m.height(2.0, 0.0) > 2.0 && m.height(2.0, 0.0) < 3.5);
        assert_eq!(m.height(4.5, 0.0), 2.0, "за кругом не тронуто");
        m.apply(&brush(Brush::Lower, [0.0, 0.0, 0.0], 4.0, 1.5));
        assert!((m.height(0.0, 0.0) - 2.0).abs() < 1e-4);
        // Яма шаром: дно — низ шара, край — где шар выходит из земли.
        m.apply(&brush(Brush::Dig, [10.0, 2.0, 10.0], 3.0, 0.0));
        assert!((m.height(10.0, 10.0) + 1.0).abs() < 1e-4);
        assert_eq!(m.height(13.5, 10.0), 2.0);
        // Насыпь шаром выше земли: горка до верха шара.
        m.apply(&brush(Brush::Fill, [-10.0, 2.0, -10.0], 2.0, 0.0));
        assert!((m.height(-10.0, -10.0) - 4.0).abs() < 1e-4);
        // Середины карты (0, 0) касаются все четыре куска; правка у (10, 10) — один.
        assert_eq!(m.take_dirty(), vec![0, 1, 2, 3]);
        m.apply(&brush(Brush::Dig, [10.0, 2.0, 10.0], 1.0, 0.0));
        assert!(
            m.take_dirty().is_empty(),
            "та же яма меньше — ничего не изменилось"
        );
        m.apply(&brush(Brush::Dig, [10.0, -1.0, 10.0], 1.0, 0.0));
        assert_eq!(m.take_dirty(), vec![3]);
    }

    #[test]
    fn smooth_flattens_a_spike() {
        let mut m = map("Flat(height: 0.0)", 1);
        let c = POINTS / 2;
        m.set_point(c, c, 4.0);
        let [x, z] = m.point_xz(c, c);
        for _ in 0..6 {
            m.apply(&brush(Brush::Smooth, [x, 0.0, z], 2.0, 1.0));
        }
        let top = m.point(c as isize, c as isize);
        assert!(top < 1.0, "{top}");
        assert!(
            m.point(c as isize + 1, c as isize) > 0.0,
            "пик растёкся к соседям"
        );
    }

    #[test]
    fn crater_follows_the_slope_with_a_rim() {
        let mut m = map("Flat(height: 0.0)", 2);
        // Склон: 30 см подъёма на метр по x.
        let [w, h] = m.points();
        for gj in 0..h {
            for gi in 0..w {
                let [x, _] = m.point_xz(gi, gj);
                m.set_point(gi, gj, 0.3 * x);
            }
        }
        let before = m.clone();
        m.take_dirty();
        let changed = m.apply(&TerrainEdit::Crater {
            at: [5.0, 0.0],
            radius: 3.0,
            depth: 1.2,
        });
        assert!(changed > 200, "{changed}");
        let dy = |x: f32, z: f32| m.height(x, z) - before.height(x, z);
        assert!(
            (dy(5.0, 0.0) + 1.2).abs() < 1e-4,
            "середина на глубину ниже склона"
        );
        assert!(
            dy(3.5, 0.0) < -0.5 && dy(6.5, 0.0) < -0.5,
            "чаша вверх и вниз по склону"
        );
        assert!(dy(8.75, 0.0) > 0.2, "вал");
        assert_eq!(dy(9.6, 0.0), 0.0, "дальше вала не тронуто");
        // Воронка у (5, 0) в кусках (1, 0) и (1, 1): точки z = 0 — первая строка куска
        // (1, 1), её треугольники и в куске (1, 0).
        assert_eq!(m.take_dirty(), vec![1, 3]);
        assert_eq!(
            m.apply(&TerrainEdit::Crater {
                at: [f32::NAN, 0.0],
                radius: 3.0,
                depth: 1.0
            }),
            0
        );
    }
}
