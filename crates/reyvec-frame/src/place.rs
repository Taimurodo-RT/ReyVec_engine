//! Место в объёме и лист (шаг С.0, `docs/world-merge.md`).
//!
//! **Лист** — плоский уровень, у которого есть место в объёме: где стоит, куда повёрнут
//! и во сколько раз его единицы больше метров объёма. Пересчёт точек «лист ↔ объём»
//! живёт только здесь: мир режет объём плоскостью листа, графика ставит фигуры листа в
//! кадр объёма, и оба считают одинаково.

use glam::{EulerRot, Quat, Vec2, Vec3};
use serde::Deserialize;

/// Во сколько раз плоский уровень больше в объёме, если у листа не сказано иначе: герой
/// ростом 0,28 единицы листа — около 1,1 м.
pub const SHEET_SCALE: f32 = 4.0;

/// Номера твёрдого листа, которое пришло из сечения объёма (С.3): у него нет своей
/// картинки на листе — его рисует сам объём, лист в кадре объёма такие бруски не строит.
pub const SECTION_IDS: std::ops::Range<u64> = (1 << 61)..(1 << 62);

/// Место в объёме: сдвиг (м), поворот (градусы вокруг X, Y, Z, как `turn` у предметов
/// сцены «3D») и размер.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Place3 {
    pub at: [f32; 3],
    pub turn: [f32; 3],
    pub scale: f32,
}

impl Default for Place3 {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            turn: [0.0; 3],
            scale: 1.0,
        }
    }
}

impl Place3 {
    /// Поворот: сначала вокруг X, потом Y, потом Z.
    pub fn rotation(&self) -> Quat {
        let [x, y, z] = self.turn.map(f32::to_radians);
        Quat::from_euler(EulerRot::ZYX, z, y, x)
    }

    /// Точка из своих координат в объём.
    pub fn to_space(&self, p: Vec3) -> Vec3 {
        Vec3::from(self.at) + self.rotation() * (p * self.scale)
    }

    /// Точка объёма в свои координаты.
    pub fn to_local(&self, p: Vec3) -> Vec3 {
        (self.rotation().inverse() * (p - Vec3::from(self.at))) / self.scale
    }
}

/// Лист: плоский уровень в объёме. Его X и Y — оси плоской сцены (вправо и вверх), Z —
/// от листа к зрителю. Лист без поворота и сдвига стоит так, как 2.5D-вид всегда ставил
/// уровень: в плоскости XY объёма.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sheet {
    pub name: String,
    /// Где в объёме начало координат листа, м.
    pub at: [f32; 3],
    /// Поворот листа, градусы вокруг X, Y, Z.
    pub turn: [f32; 3],
    /// Сколько метров объёма в единице листа.
    pub scale: f32,
    /// Сгибы (С.7): лист идёт по дорожке с поворотами. По возрастанию `at`; без сгибов
    /// лист плоский.
    pub bends: Vec<Bend>,
}

/// Сгиб листа (С.7): на отметке `at` по X листа (единицы плоской сцены) лист
/// поворачивает на `turn` градусов вокруг своей вертикали. Плюс — дальняя часть листа
/// уходит от зрителя, минус — к зрителю.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bend {
    pub at: f32,
    pub turn: f32,
}

/// Ровный кусок листа со сгибами (С.7): по X листа от `from` до `to` (у крайних —
/// бесконечность) лист стоит как плоский лист `sheet`. Координаты листа у куска те же,
/// что у целого листа, поэтому всё, что умеет плоский лист, годится для куска.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetPart {
    pub from: f32,
    pub to: f32,
    pub sheet: Sheet,
}

impl SheetPart {
    /// Лежит ли отметка `x` листа на этом куске.
    pub fn holds(&self, x: f32) -> bool {
        x >= self.from && x <= self.to
    }
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            name: String::new(),
            at: [0.0; 3],
            turn: [0.0; 3],
            scale: SHEET_SCALE,
            bends: Vec::new(),
        }
    }
}

impl Sheet {
    /// Место листа в объёме (у листа со сгибами — место его первого куска, до первого
    /// сгиба; место куска у отметки `x` даёт [`Self::part_at`]).
    pub fn place(&self) -> Place3 {
        Place3 {
            at: self.at,
            turn: self.turn,
            scale: self.scale,
        }
    }

    /// Ровные куски листа по порядку (С.7). У плоского листа кусок один — он сам.
    pub fn parts(&self) -> Vec<SheetPart> {
        let mut flat = Sheet {
            bends: Vec::new(),
            ..self.clone()
        };
        let mut out = Vec::with_capacity(self.bends.len() + 1);
        let mut from = f32::NEG_INFINITY;
        let mut rotation = flat.place().rotation();
        for bend in &self.bends {
            out.push(SheetPart {
                from,
                to: bend.at,
                sheet: flat.clone(),
            });
            // Точка сгиба на линии листа остаётся на месте, дальше лист повёрнут.
            let pivot = flat.place().to_space(Vec3::new(bend.at, 0.0, 0.0));
            rotation = (rotation * Quat::from_rotation_y(bend.turn.to_radians())).normalize();
            let (z, y, x) = rotation.to_euler(EulerRot::ZYX);
            flat.turn = [x, y, z].map(f32::to_degrees);
            flat.at = (pivot - rotation * Vec3::new(bend.at * flat.scale, 0.0, 0.0)).to_array();
            from = bend.at;
        }
        out.push(SheetPart {
            from,
            to: f32::INFINITY,
            sheet: flat,
        });
        out
    }

    /// Кусок листа, на котором лежит отметка `x` (на самом сгибе — кусок до него).
    pub fn part_at(&self, x: f32) -> SheetPart {
        let mut parts = self.parts();
        let k = parts.iter().position(|p| x <= p.to).unwrap_or(0);
        parts.swap_remove(k)
    }

    fn flat_to_space(&self, p: Vec2, front: f32) -> Vec3 {
        let place = self.place();
        place.to_space(p.extend(0.0)) + place.rotation() * Vec3::Z * front
    }

    fn flat_to_sheet(&self, p: Vec3) -> (Vec2, f32) {
        let local = self.place().to_local(p);
        (local.truncate(), local.z * self.scale)
    }

    /// Точка листа (единицы плоской сцены) и её вынос перед листом (м) — в объём.
    pub fn to_space(&self, p: Vec2, front: f32) -> Vec3 {
        if self.bends.is_empty() {
            return self.flat_to_space(p, front);
        }
        self.part_at(p.x).sheet.flat_to_space(p, front)
    }

    /// Точка объёма — на лист: место в единицах плоской сцены и расстояние перед листом
    /// (м; меньше нуля — за листом). У листа со сгибами — по тому куску, на который точка
    /// падает и к которому она ближе; у внутреннего угла сгиба таких кусков два.
    pub fn to_sheet(&self, p: Vec3) -> (Vec2, f32) {
        if self.bends.is_empty() {
            return self.flat_to_sheet(p);
        }
        let mut best: Option<(f32, (Vec2, f32))> = None;
        for part in self.parts() {
            let (at, front) = part.sheet.flat_to_sheet(p);
            // Насколько точка мимо куска вдоль листа (м) плюс её расстояние до листа.
            let miss = (part.from - at.x).max(at.x - part.to).max(0.0) * self.scale;
            let score = miss * 4.0 + front.abs();
            if best.as_ref().is_none_or(|(s, _)| score < *s) {
                let x = at.x.clamp(part.from, part.to);
                best = Some((score, (Vec2::new(x, at.y), front)));
            }
        }
        best.map_or_else(|| self.flat_to_sheet(p), |(_, hit)| hit)
    }

    /// Куда смотрит лицо листа (к зрителю); у листа со сгибами — лицо первого куска.
    pub fn normal(&self) -> Vec3 {
        self.place().rotation() * Vec3::Z
    }

    /// Куда смотрит лицо листа у отметки `x` (С.7).
    pub fn normal_at(&self, x: f32) -> Vec3 {
        self.part_at(x).sheet.normal()
    }

    /// Длина листа в метрах объёма.
    pub fn meters(&self, length: f32) -> f32 {
        length * self.scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_plain_sheet_stands_where_the_level_view_always_put_it() {
        let sheet = Sheet::default();
        // Как в 2.5D-виде: точка листа, умноженная на 4, в плоскости XY.
        assert!(near(
            sheet.to_space(Vec2::new(1.0, 0.5), 0.0),
            Vec3::new(4.0, 2.0, 0.0)
        ));
        assert!(near(
            sheet.to_space(Vec2::ZERO, 1.0),
            Vec3::new(0.0, 0.0, 1.0)
        ));
        assert!(near(sheet.normal(), Vec3::Z));
    }

    #[test]
    fn a_point_goes_to_the_volume_and_back() {
        let sheet = Sheet {
            name: "цех".into(),
            at: [3.0, 1.0, -2.0],
            turn: [10.0, 90.0, -25.0],
            scale: 2.5,
            bends: Vec::new(),
        };
        let p = Vec2::new(0.7, -1.3);
        let (back, front) = sheet.to_sheet(sheet.to_space(p, 0.4));
        assert!((back - p).length() < 1e-4);
        assert!((front - 0.4).abs() < 1e-4);
    }

    #[test]
    fn a_turned_sheet_faces_sideways() {
        let sheet = Sheet {
            turn: [0.0, 90.0, 0.0],
            ..Sheet::default()
        };
        assert!(near(sheet.normal(), Vec3::X));
        // Вправо по листу теперь вглубь объёма.
        assert!(near(
            sheet.to_space(Vec2::new(1.0, 0.0), 0.0),
            Vec3::new(0.0, 0.0, -4.0)
        ));
    }

    /// С.7: лист со сгибом. До сгиба он стоит как плоский, на сгибе не рвётся, после
    /// сгиба идёт под углом; точка объёма возвращается на ту же отметку листа.
    #[test]
    fn a_bent_sheet_keeps_its_line_and_turns() {
        let flat = Sheet {
            at: [1.0, 0.5, 2.0],
            scale: 2.0,
            ..Sheet::default()
        };
        let bent = Sheet {
            bends: vec![
                Bend {
                    at: 3.0,
                    turn: 90.0,
                },
                Bend {
                    at: 5.0,
                    turn: -90.0,
                },
            ],
            ..flat.clone()
        };
        let parts = bent.parts();
        assert_eq!(parts.len(), 3);
        assert!(parts[0].holds(-100.0) && parts[1].holds(4.0) && parts[2].holds(100.0));
        // До сгиба — как плоский.
        let p = Vec2::new(2.0, 1.0);
        assert!(near(bent.to_space(p, 0.3), flat.to_space(p, 0.3)));
        // На сгибах лист не рвётся.
        for (k, x) in [(0, 3.0), (1, 5.0)] {
            let a = parts[k].sheet.to_space(Vec2::new(x, 0.7), 0.0);
            let b = parts[k + 1].sheet.to_space(Vec2::new(x, 0.7), 0.0);
            assert!(near(a, b), "{a} {b}");
        }
        // После первого сгиба на 90° лист уходит от зрителя: вдоль −Z объёма, высота та же.
        let corner = bent.to_space(Vec2::new(3.0, 0.0), 0.0);
        let after = bent.to_space(Vec2::new(4.0, 0.0), 0.0);
        assert!(
            near(after - corner, Vec3::new(0.0, 0.0, -2.0)),
            "{}",
            after - corner
        );
        assert!(near(bent.normal_at(4.0), Vec3::X));
        // После второго сгиба лист снова идёт вдоль X.
        let end = bent.to_space(Vec2::new(6.0, 0.0), 0.0) - bent.to_space(Vec2::new(5.0, 0.0), 0.0);
        assert!(near(end, Vec3::new(2.0, 0.0, 0.0)), "{end}");
        assert!(near(bent.normal_at(6.0), Vec3::Z));
        // Туда и обратно: точка каждого куска возвращается на свою отметку.
        for x in [-2.0, 2.5, 3.5, 4.5, 5.5, 9.0] {
            let p = Vec2::new(x, 1.25);
            let (back, front) = bent.to_sheet(bent.to_space(p, 0.2));
            assert!((back - p).length() < 1e-3, "{p} → {back}");
            assert!((front - 0.2).abs() < 1e-3, "{front}");
        }
    }
}
