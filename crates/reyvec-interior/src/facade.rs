//! Окна пробы: два дома через улицу в сцене `scenes/3d/interery.rspace`. Раскладка
//! задана здесь, а не в файле сцены: это проба способа, настоящий модуль «Окно с
//! интерьером» для редактора уровней будет после ответа Романа.
//!
//! - Дом А: фасад в плоскости z = 0 лицом к +z, 20 окон в ряд на 8 этажах (квартиры)
//!   и 4 витрины магазина на первом этаже.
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
/// Точки съёмки 25 снимков квартиры — в 1,5 м перед стеклом: окно верно под углом до
/// 54° вбок и до 69° вверх или вниз (с улицы на верхние этажи смотрят круто).
pub const APARTMENT_EYE: f32 = 1.5;
/// Точек в одном из 25 снимков квартиры (окно 1,4 × 1,6 м: столько же точек на метр,
/// сколько у витрины). Снимки квартиры со сжатием и уровнями — 2 МиБ.
pub const APARTMENT_VIEW: [u32; 2] = [200, 224];
/// Магазин за витриной (размер как на плакате «Shopfront parallax»).
pub const SHOP: Vec3 = Vec3::new(3.656, 2.897, 6.38);
/// Точек в одном из 25 снимков витрины (как на плакате).
pub const SHOP_VIEW: [u32; 2] = [480, 384];
/// Смешанный способ: ближе `VIEWS_NEAR` метров от глаза окно рисуется снимками, дальше
/// `VIEWS_FAR` — коробкой, между ними одно плавно переходит в другое.
pub const VIEWS_NEAR: f32 = 40.0;
pub const VIEWS_FAR: f32 = 55.0;
/// Окна стоят на столько перед стеной (м), чтобы стена их не закрыла.
pub const LIFT: f32 = 0.004;

/// Чем рисовать окна (Роман, 2027-01-01: основной способ — снимки, коробка только там,
/// где не приглядываются).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Вблизи 25 снимками, вдали коробкой (от `VIEWS_NEAR` до `VIEWS_FAR` — плавно).
    #[default]
    Mixed,
    /// Всё коробкой.
    Box,
    /// Всё 25 снимками.
    Views,
}

impl Mode {
    /// Способ в словах окна (`interior.slang`): 0 — коробка, 1 — снимки, 2 — по
    /// расстоянию.
    pub fn method(self) -> u32 {
        match self {
            Mode::Box => 0,
            Mode::Views => 1,
            Mode::Mixed => 2,
        }
    }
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
    /// Комната: клетка снимка в картинке коробок и номер 25 снимков ([`view_sets`]).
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

/// Что снимать 25 снимками для комнаты: окно, точки съёмки, размер снимка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSet {
    pub pane: Pane,
    /// Метры от стекла до точек съёмки.
    pub eye: f32,
    pub view: [u32; 2],
}

/// 25 снимков каждой комнаты из [`box_rooms`] (тот же номер, что клетка коробки).
pub fn view_sets() -> Vec<ViewSet> {
    let mut sets = vec![
        ViewSet {
            pane: APARTMENT_PANE,
            eye: APARTMENT_EYE,
            view: APARTMENT_VIEW,
        };
        APARTMENTS as usize
    ];
    sets.push(ViewSet {
        pane: Pane::whole(SHOP),
        eye: SHOP.z,
        view: SHOP_VIEW,
    });
    sets
}

/// Всё запечённое для пробы: коробки и 25 снимков каждой комнаты, сжатые.
pub struct Bundle {
    pub boxes: crate::pack::Packed,
    /// Клеток коробок в ряд и рядов.
    pub box_grid: [u32; 2],
    pub views: Vec<crate::pack::PackedViews>,
    /// Байт без сжатия (для сравнения на панели и в журнале).
    pub raw_bytes: usize,
}

/// Запекает и сжимает снимки всех комнат пробы (все ядра процессора).
pub fn bake_bundle(box_cell: u32) -> Bundle {
    let rooms = box_rooms();
    let atlas = crate::bake::box_atlas(&rooms, [box_cell, box_cell], 4);
    let mut raw_bytes = atlas.rgba.len();
    let views = rooms
        .iter()
        .zip(view_sets())
        .map(|(room, set)| {
            let v = crate::bake::views(room, set.pane, set.eye, set.view);
            raw_bytes += v.gpu_bytes();
            crate::pack::pack_views(&v)
        })
        .collect();
    Bundle {
        boxes: crate::pack::pack_boxes(&atlas),
        box_grid: [atlas.columns, atlas.rows],
        views,
        raw_bytes,
    }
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
        // У каждой комнаты есть снимки.
        assert_eq!(view_sets().len(), box_rooms().len());
        assert!(w.iter().all(|w| (w.photo as usize) < view_sets().len()));
    }
}
