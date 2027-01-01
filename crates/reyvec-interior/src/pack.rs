//! Снимки для видеокарты: уровни уменьшения и сжатие блоками 4 × 4 (ФИ.2а).
//!
//! - Цвет — BC7 (байт на точку вместо четырёх), уровни уменьшения в линейном цвете.
//!   Режим сжатия «очень быстрый»: снимки магазина (6 млн точек с уровнями) — 3 с на
//!   4 ядрах. Самый быстрый режим в 7 раз быстрее и на глаз не отличается, но портит
//!   края корешков книг: точек с заметной ошибкой на 3–5 % больше (тест
//!   `packed_views_close_to_room`). Когда запекание уйдёт в склад ассетов (ФИ.2), время
//!   сжатия станет неважно.
//! - Глубина — BC4 (полбайта на точку вместо двух): доля глубины комнаты, 8 бит на
//!   концах блока (у комнаты 4 м — шаг 1,6 см; этого хватает весам снимков, тесты
//!   `tests/reference.rs` идут и по распакованным снимкам).
//!
//! Видеокарта без сжатых картинок получает те же точки распакованными
//! ([`Packed::unpacked`]): картинка одна и та же, только памяти больше.

use block_compression::{BC7Settings, CompressionVariant, decode, encode};

use crate::bake::{self, BoxAtlas, Views, srgb_byte, srgb_value};
use crate::{f16_bits, f16_value};

/// Как сжата картинка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Цвет sRGB, BC7.
    Color,
    /// Одно число 0…1, BC4.
    Depth,
}

impl Kind {
    fn variant(self) -> CompressionVariant {
        match self {
            Kind::Color => CompressionVariant::BC7(BC7Settings::opaque_very_fast()),
            Kind::Depth => CompressionVariant::BC4,
        }
    }
}

/// Один уровень: размер в точках и блоки (строками блоков сверху вниз).
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub width: u32,
    pub height: u32,
    pub blocks: Vec<u8>,
}

/// Сжатая картинка с уровнями уменьшения.
#[derive(Clone, Debug, PartialEq)]
pub struct Packed {
    pub kind: Kind,
    pub levels: Vec<Level>,
}

impl Packed {
    pub fn width(&self) -> u32 {
        self.levels[0].width
    }

    pub fn height(&self) -> u32 {
        self.levels[0].height
    }

    /// Байт на видеокарте.
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.blocks.len()).sum()
    }

    /// Все уровни распакованными: RGBA8 (цвет) или по байту на точку (глубина) — для
    /// видеокарты без сжатых картинок и для тестов.
    pub fn unpacked(&self) -> Vec<Vec<u8>> {
        self.levels
            .iter()
            .map(|l| {
                let rgba = unpack_rgba(self.kind, l);
                match self.kind {
                    Kind::Color => rgba,
                    Kind::Depth => rgba.chunks_exact(4).map(|p| p[0]).collect(),
                }
            })
            .collect()
    }
}

/// Блоки 4 × 4 строками на всех ядрах: картинка дополняется до кратной 4 повтором
/// крайних точек.
fn pack_rgba(kind: Kind, rgba: &[u8], width: u32, height: u32) -> Level {
    let variant = kind.variant();
    let (pw, ph) = (width.div_ceil(4) * 4, height.div_ceil(4) * 4);
    let band_bytes = variant.blocks_byte_size(pw, 4);
    let blocks = bake::rows(ph / 4, |band| {
        let mut strip = vec![0u8; (pw * 4 * 4) as usize];
        for y in 0..4 {
            let sy = (band * 4 + y).min(height - 1);
            for x in 0..pw {
                let sx = x.min(width - 1);
                let src = ((sy * width + sx) * 4) as usize;
                let dst = ((y * pw + x) * 4) as usize;
                strip[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
        let mut out = vec![0u8; band_bytes];
        encode::compress_rgba8(variant, &strip, &mut out, pw, 4, pw * 4);
        out
    });
    Level {
        width,
        height,
        blocks,
    }
}

/// Распаковка уровня в RGBA8 размера уровня (дополнение до 4 отрезается).
fn unpack_rgba(kind: Kind, level: &Level) -> Vec<u8> {
    let (pw, ph) = (level.width.div_ceil(4) * 4, level.height.div_ceil(4) * 4);
    let mut padded = vec![0u8; (pw * ph * 4) as usize];
    decode::decompress_blocks_as_rgba8(kind.variant(), pw, ph, &level.blocks, &mut padded);
    let mut out = Vec::with_capacity((level.width * level.height * 4) as usize);
    for y in 0..level.height {
        let at = (y * pw * 4) as usize;
        out.extend_from_slice(&padded[at..at + (level.width * 4) as usize]);
    }
    out
}

/// Уровни уменьшения картинки RGBA8 sRGB: среднее четырёх точек в линейном цвете.
pub fn mip_levels(rgba: &[u8], width: u32, height: u32, count: u32) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(width, height, rgba.to_vec())];
    for _ in 1..count {
        let (w, h, prev) = levels.last().expect("уровень 0 есть");
        let (w, h) = (*w, *h);
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for ch in 0..4 {
                    let mut sum = 0.0;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (2 * x + dx).min(w - 1);
                        let sy = (2 * y + dy).min(h - 1);
                        let b = prev[((sy * w + sx) * 4 + ch) as usize];
                        sum += if ch == 3 {
                            b as f32 / 255.0
                        } else {
                            srgb_value(b)
                        };
                    }
                    let v = sum * 0.25;
                    next[((y * nw + x) * 4 + ch) as usize] = if ch == 3 {
                        (v * 255.0 + 0.5) as u8
                    } else {
                        srgb_byte(v)
                    };
                }
            }
        }
        levels.push((nw, nh, next));
    }
    levels
}

/// Сжимает цветную картинку с `count` уровнями уменьшения.
pub fn pack_color(rgba: &[u8], width: u32, height: u32, count: u32) -> Packed {
    Packed {
        kind: Kind::Color,
        levels: mip_levels(rgba, width, height, count)
            .iter()
            .map(|(w, h, px)| pack_rgba(Kind::Color, px, *w, *h))
            .collect(),
    }
}

/// Сколько уровней уменьшения у снимков: пока клетка снимка делится ровно пополам и не
/// меньше 24 точек (дальше за окном всё равно коробка или пара точек).
pub fn view_levels(view: [u32; 2]) -> u32 {
    let mut n = 1;
    while view[0].is_multiple_of(1 << n)
        && view[1].is_multiple_of(1 << n)
        && (view[0] >> n) >= 24
        && (view[1] >> n) >= 24
    {
        n += 1;
    }
    n
}

/// 25 снимков для видеокарты: цвет с уровнями и глубина (доля глубины комнаты).
#[derive(Clone, Debug, PartialEq)]
pub struct PackedViews {
    pub view: [u32; 2],
    pub color: Packed,
    pub depth: Packed,
}

impl PackedViews {
    pub fn bytes(&self) -> usize {
        self.color.bytes() + self.depth.bytes()
    }
}

/// Сжимает снимки.
pub fn pack_views(views: &Views) -> PackedViews {
    let (w, h) = (views.width(), views.height());
    let color = pack_color(&views.rgba, w, h, view_levels(views.view));
    let scale = views.size.z;
    let depth_rgba: Vec<u8> = views
        .depth
        .iter()
        .flat_map(|&d| {
            let v = (f16_value(d) / scale).clamp(0.0, 1.0);
            [(v * 255.0 + 0.5) as u8, 0, 0, 255]
        })
        .collect();
    PackedViews {
        view: views.view,
        color,
        depth: Packed {
            kind: Kind::Depth,
            levels: vec![pack_rgba(Kind::Depth, &depth_rgba, w, h)],
        },
    }
}

/// Снимки такими, какими их видит видеокарта (распакованные уровень 0): для эталона на
/// процессоре.
pub fn unpack_views(packed: &PackedViews, like: &Views) -> Views {
    let rgba = packed.color.unpacked().swap_remove(0);
    let depth = packed.depth.unpacked().swap_remove(0);
    let scale = like.size.z;
    Views {
        size: like.size,
        pane: like.pane,
        eye: like.eye,
        view: packed.view,
        rgba,
        depth: depth
            .iter()
            .map(|&b| f16_bits(b as f32 / 255.0 * scale))
            .collect(),
    }
}

/// Сжимает картинку коробок с уровнями до клетки в 4 точки.
pub fn pack_boxes(atlas: &BoxAtlas) -> Packed {
    let count = atlas.cell[0]
        .min(atlas.cell[1])
        .trailing_zeros()
        .saturating_sub(1);
    pack_color(&atlas.rgba, atlas.width(), atlas.height(), count.max(1))
}

/// Всё запечённое для одной комнаты: снимок коробки и 25 снимков, сжатые (ФИ.2:
/// производная склада для комнаты из файла сцены).
#[derive(Clone, Debug, PartialEq)]
pub struct RoomBake {
    /// Ширина, высота и глубина комнаты, м.
    pub size: glam::Vec3,
    /// Окно на передней стене.
    pub pane: crate::Pane,
    /// Метры от стекла до точек съёмки 25 снимков.
    pub eye: f32,
    /// Снимок «коробки» (квадрат) с уровнями уменьшения.
    pub photo: Packed,
    pub views: PackedViews,
}

impl RoomBake {
    pub fn bytes(&self) -> usize {
        self.photo.bytes() + self.views.bytes()
    }
}

/// Снимает и сжимает комнату: снимок коробки `photo` × `photo` точек и 25 снимков по
/// `view` точек через окно `pane` с точек в `eye` метрах перед стеклом.
pub fn bake_room(
    room: &impl crate::Scene,
    pane: crate::Pane,
    eye: f32,
    view: [u32; 2],
    photo: u32,
) -> RoomBake {
    let rgba = bake::box_photo(room, [photo, photo]);
    let levels = photo.trailing_zeros().saturating_sub(1).max(1);
    RoomBake {
        size: room.size(),
        pane,
        eye,
        photo: pack_color(&rgba, photo, photo, levels),
        views: pack_views(&bake::views(room, pane, eye, view)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mips_average_in_linear_light() {
        // Чёрное и белое пополам — серый 0.5 в линейном цвете (sRGB 188), а не 128.
        let px = [0, 0, 0, 255, 255, 255, 255, 255];
        let row: Vec<u8> = px.iter().chain(px.iter()).copied().collect();
        let levels = mip_levels(&row, 2, 2, 2);
        assert_eq!(levels[1].2.len(), 4);
        assert_eq!(levels[1].2[0], srgb_byte(0.5));
    }

    #[test]
    fn levels_keep_cells_whole() {
        assert_eq!(view_levels([480, 384]), 5);
        assert_eq!(view_levels([240, 192]), 4);
        assert_eq!(view_levels([96, 76]), 2);
    }

    #[test]
    fn color_survives_packing() {
        // Плавный градиент и резкий край: после BC7 в среднем ошибка в несколько единиц (самый
        // быстрый режим сжатия; на снимках магазина разницы на глаз нет, средняя 1,1).
        let (w, h) = (22u32, 10u32);
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = (i % w, i / w);
                let v = if x < 11 { (x * 20) as u8 } else { 250 };
                [v, (y * 25) as u8, 40, 255]
            })
            .collect();
        let packed = pack_color(&rgba, w, h, 2);
        assert_eq!(packed.levels[1].width, 11);
        // Дополненная до 24 × 12 картинка: 6 × 3 блоков по 16 байт.
        assert_eq!(packed.levels[0].blocks.len(), 6 * 3 * 16);
        let back = &packed.unpacked()[0];
        let total: i32 = rgba
            .iter()
            .zip(back)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .sum();
        let mean = total as f32 / rgba.len() as f32;
        assert!(mean < 5.0, "средняя ошибка {mean}");
    }

    #[test]
    fn depth_keeps_centimetres() {
        let room = crate::Room::apartment(glam::Vec3::new(3.0, 3.0, 4.0), 3);
        let pane = crate::facade::APARTMENT_PANE;
        let views = bake::views(&room, pane, 1.5, [40, 32]);
        let packed = pack_views(&views);
        assert_eq!(packed.depth.bytes(), (200 * 160 / 2) as usize);
        let back = unpack_views(&packed, &views);
        let mut errors: Vec<f32> = views
            .depth
            .iter()
            .zip(&back.depth)
            .map(|(a, b)| (f16_value(*a) - f16_value(*b)).abs())
            .collect();
        errors.sort_by(f32::total_cmp);
        let median = errors[errors.len() / 2];
        let p95 = errors[errors.len() * 95 / 100];
        assert!(median < 0.01 && p95 < 0.05, "медиана {median}, 95 % {p95}");
    }
}
