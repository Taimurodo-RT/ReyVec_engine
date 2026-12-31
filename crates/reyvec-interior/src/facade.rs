//! Окна пробы: два дома через улицу в сцене `scenes/3d/interery.rspace`. Раскладка
//! задана здесь, а не в файле сцены: это проба способа, настоящий модуль «Окно с
//! интерьером» для редактора уровней будет после ответа Романа.
//!
//! - Дом А: фасад в плоскости z = 0 лицом к +z, 20 окон в ряд на 8 этажах (квартиры,
//!   коробка) и 4 витрины магазина на первом этаже.
//! - Дом Б: через улицу, фасад z = 30 лицом к −z, 20 × 7 окон квартир.

use glam::{Vec2, Vec3};

use crate::room::{Room, unit};
use crate::sample::Pane;

/// Квартир с разной обстановкой (клеток в снимках коробок).
pub const APARTMENTS: u32 = 8;
/// Клетка снимка магазина в картинке коробок (после квартир).
pub const SHOP_PHOTO: u32 = APARTMENTS;
/// Комната квартиры за окном: ширина и высота — шаг окон, глубина 4 м.
pub const APARTMENT: Vec3 = Vec3::new(3.0, 3.0, 4.0);
/// Окно квартиры на передней стене комнаты.
pub const APARTMENT_PANE: Pane = Pane {
    min: Vec2::new(0.8, 0.9),
    size: Vec2::new(1.4, 1.6),
};
/// Магазин за витриной (размер как на плакате «Shopfront parallax»).
pub const SHOP: Vec3 = Vec3::new(3.656, 2.897, 6.38);
/// Окна стоят на столько перед стеной (м), чтобы стена их не закрыла.
pub const LIFT: f32 = 0.004;

/// Чем рисовать витрины.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Две левые витрины коробкой, две правые — 25 снимками: сравнить рядом.
    #[default]
    Mixed,
    /// Всё коробкой.
    Box,
    /// Все витрины 25 снимками.
    Views,
}

/// Одно окно пробы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    /// Середина стекла в мире.
    pub center: Vec3,
    /// Единичные «вправо» и «вверх» по стеклу (глядя на фасад снаружи). Вглубь —
    /// `up × right`.
    pub right: Vec3,
    pub up: Vec3,
    /// Комната и место окна на её передней стене.
    pub room: Vec3,
    pub pane: Pane,
    /// Витрина магазина (иначе квартира).
    pub shop: bool,
    /// Клетка снимка в картинке коробок.
    pub photo: u32,
    /// Яркость комнаты: 1 — свет горит; около 0.1 — выключен.
    pub light: f32,
    /// Комната отражена слева направо (разнообразие без новых снимков).
    pub mirror: bool,
    /// Штора сверху: доля высоты окна (0 — нет).
    pub blinds: f32,
}

impl Window {
    /// Нормаль вглубь дома.
    pub fn inward(&self) -> Vec3 {
        self.up.cross(self.right)
    }
}

/// Комнаты для снимков коробок: квартиры, потом магазин.
pub fn box_rooms() -> Vec<Room> {
    let mut rooms: Vec<Room> = (0..APARTMENTS)
        .map(|i| Room::apartment(APARTMENT, 11 + i * 7))
        .collect();
    rooms.push(shop_room());
    rooms
}

/// Магазин витрин.
pub fn shop_room() -> Room {
    Room::shop(SHOP, 5)
}

fn apartment_window(center: Vec3, right: Vec3, seed: u32) -> Window {
    let r = |i: u32| unit(seed.wrapping_mul(97).wrapping_add(i));
    let lit = r(1) < 0.7;
    Window {
        center,
        right,
        up: Vec3::Y,
        room: APARTMENT,
        pane: APARTMENT_PANE,
        shop: false,
        photo: (r(2) * APARTMENTS as f32) as u32 % APARTMENTS,
        light: if lit {
            0.6 + 0.4 * r(3)
        } else {
            0.06 + 0.05 * r(3)
        },
        mirror: r(4) < 0.5,
        blinds: if r(5) < 0.3 { 0.15 + 0.45 * r(6) } else { 0.0 },
    }
}

/// Все окна пробы.
pub fn probe_windows() -> Vec<Window> {
    let mut out = Vec::new();
    let pane_mid = APARTMENT_PANE.min.y + APARTMENT_PANE.size.y * 0.5;
    // Дом А: квартиры на этажах 1–8.
    for floor in 1..=8u32 {
        for col in 0..20u32 {
            let x = -28.5 + 3.0 * col as f32;
            let y = 3.0 * floor as f32 + pane_mid;
            out.push(apartment_window(
                Vec3::new(x, y, LIFT),
                Vec3::X,
                floor * 100 + col,
            ));
        }
    }
    // Дом А: витрины на первом этаже.
    for (i, x) in [-15.0f32, -5.0, 5.0, 15.0].into_iter().enumerate() {
        out.push(Window {
            center: Vec3::new(x, 0.3 + SHOP.y * 0.5, LIFT),
            right: Vec3::X,
            up: Vec3::Y,
            room: SHOP,
            pane: Pane::whole(SHOP),
            shop: true,
            photo: SHOP_PHOTO,
            light: 1.0,
            mirror: i % 2 == 1,
            blinds: 0.0,
        });
    }
    // Дом Б через улицу: лицом к −z, «вправо» снаружи — к −x.
    for floor in 0..7u32 {
        for col in 0..20u32 {
            let x = 28.5 - 3.0 * col as f32;
            let y = 3.0 * floor as f32 + pane_mid;
            out.push(apartment_window(
                Vec3::new(x, y, 30.0 - LIFT),
                Vec3::NEG_X,
                5000 + floor * 100 + col,
            ));
        }
    }
    out
}

/// Рисовать ли витрину `index` (среди витрин, слева направо) 25 снимками.
pub fn shop_uses_views(mode: Mode, index: usize) -> bool {
    match mode {
        Mode::Mixed => index >= 2,
        Mode::Box => false,
        Mode::Views => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_face_the_street() {
        let w = probe_windows();
        assert_eq!(w.len(), 160 + 4 + 140);
        // Дом А: вглубь — к −z; дом Б — к +z.
        assert!((w[0].inward() - Vec3::NEG_Z).length() < 1e-6);
        assert!((w.last().unwrap().inward() - Vec3::Z).length() < 1e-6);
        assert_eq!(w.iter().filter(|w| w.shop).count(), 4);
    }
}
