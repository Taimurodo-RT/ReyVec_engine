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
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            name: String::new(),
            at: [0.0; 3],
            turn: [0.0; 3],
            scale: SHEET_SCALE,
        }
    }
}

impl Sheet {
    /// Место листа в объёме.
    pub fn place(&self) -> Place3 {
        Place3 {
            at: self.at,
            turn: self.turn,
            scale: self.scale,
        }
    }

    /// Точка листа (единицы плоской сцены) и её вынос перед листом (м) — в объём.
    pub fn to_space(&self, p: Vec2, front: f32) -> Vec3 {
        let flat = self.place().to_space(p.extend(0.0));
        flat + self.normal() * front
    }

    /// Точка объёма — на лист: место в единицах плоской сцены и расстояние перед листом
    /// (м; меньше нуля — за листом).
    pub fn to_sheet(&self, p: Vec3) -> (Vec2, f32) {
        let local = self.place().to_local(p);
        (local.truncate(), local.z * self.scale)
    }

    /// Куда смотрит лицо листа (к зрителю).
    pub fn normal(&self) -> Vec3 {
        self.place().rotation() * Vec3::Z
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
}
