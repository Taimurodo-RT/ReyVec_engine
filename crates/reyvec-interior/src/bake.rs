//! Запекание снимков комнаты: один снимок на комнату для «коробки» и 25 снимков с
//! глубиной для «витрины». Считается на процессоре один раз (при включении пробы),
//! все ядра процессора — строками картинки.
//!
//! Цвет пишется как sRGB по 8 бит (картинка R8G8B8A8_SRGB: видеокарта при чтении сама
//! переводит в линейный), глубина — f16 в метрах вдоль нормали стекла (R16_SFLOAT).

use glam::{Vec2, Vec3};

use crate::room::Room;
use crate::sample::{Pane, pane_point};
use crate::{KX, KY, f16_bits};

/// Сжатие яркости (кривая как у ACES, приближение Нарковица): свет ламп в комнате ярче
/// 1, а снимок — 8 бит.
pub fn tone(c: Vec3) -> Vec3 {
    let f = |x: f32| {
        let x = x.max(0.0);
        ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
    };
    Vec3::new(f(c.x), f(c.y), f(c.z))
}

/// Линейный цвет 0…1 → байт sRGB.
pub fn srgb_byte(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

/// Байт sRGB → линейный цвет 0…1 (так читает картинка R8G8B8A8_SRGB).
pub fn srgb_value(b: u8) -> f32 {
    let s = b as f32 / 255.0;
    if s <= 0.040_45 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Строки картинки на всех ядрах: `row(y)` отдаёт точки строки `y`, ответ — все строки
/// подряд.
pub(crate) fn rows<T: Send>(height: u32, row: impl Fn(u32) -> Vec<T> + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(height.max(1) as usize);
    let mut parts: Vec<(u32, Vec<T>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|k| {
                let row = &row;
                s.spawn(move || {
                    (k as u32..height)
                        .step_by(threads)
                        .map(|y| (y, row(y)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("поток запекания"))
            .collect()
    });
    parts.sort_by_key(|(y, _)| *y);
    parts.into_iter().flat_map(|(_, r)| r).collect()
}

/// Снимки комнат-коробок одной картинкой: `columns` × `rows` клеток по
/// `cell` точек. Клетка `i` — по строкам слева направо.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxAtlas {
    pub cell: [u32; 2],
    pub columns: u32,
    pub rows: u32,
    /// RGBA8 sRGB, строками сверху вниз, ширина `columns * cell[0]`.
    pub rgba: Vec<u8>,
}

impl BoxAtlas {
    pub fn width(&self) -> u32 {
        self.columns * self.cell[0]
    }

    pub fn height(&self) -> u32 {
        self.rows * self.cell[1]
    }

    /// Начало клетки `i` и её размер в долях картинки.
    pub fn cell_rect(&self, i: u32) -> (Vec2, Vec2) {
        let size = Vec2::new(1.0 / self.columns as f32, 1.0 / self.rows as f32);
        let at = Vec2::new((i % self.columns) as f32, (i / self.columns) as f32) * size;
        (at, size)
    }
}

/// Снимок комнаты для «коробки»: глаз посередине передней стены на расстоянии глубины
/// комнаты перед стеклом, кадр — ровно передняя стена комнаты. Точка снимка `q` (0…1,
/// вправо и вниз) — луч из глаза через точку передней стены `q`; задняя стена занимает
/// середину снимка в половину размера (формула в [`crate::sample::box_color`]).
pub fn box_photo(room: &Room, [width, height]: [u32; 2]) -> Vec<u8> {
    let size = room.size;
    let eye = Vec3::new(size.x * 0.5, size.y * 0.5, -size.z);
    rows(height, |y| {
        let mut out = Vec::with_capacity(width as usize * 4);
        for x in 0..width {
            let q = Vec2::new(
                (x as f32 + 0.5) / width as f32,
                (y as f32 + 0.5) / height as f32,
            );
            let front = Vec3::new(q.x * size.x, (1.0 - q.y) * size.y, 0.0);
            let (c, _) = room.radiance(front, front - eye);
            let c = tone(c);
            out.extend([srgb_byte(c.x), srgb_byte(c.y), srgb_byte(c.z), 255]);
        }
        out
    })
}

/// Снимки нескольких комнат одной картинкой (`columns` в ряд).
pub fn box_atlas(rooms: &[Room], cell: [u32; 2], columns: u32) -> BoxAtlas {
    let columns = columns.max(1);
    let n_rows = (rooms.len() as u32).div_ceil(columns).max(1);
    let width = columns * cell[0];
    let mut rgba = vec![0u8; (width * n_rows * cell[1] * 4) as usize];
    for (i, room) in rooms.iter().enumerate() {
        let photo = box_photo(room, cell);
        let (cx, cy) = (i as u32 % columns * cell[0], i as u32 / columns * cell[1]);
        for y in 0..cell[1] {
            let src = (y * cell[0] * 4) as usize;
            let dst = (((cy + y) * width + cx) * 4) as usize;
            rgba[dst..dst + (cell[0] * 4) as usize]
                .copy_from_slice(&photo[src..src + (cell[0] * 4) as usize]);
        }
    }
    BoxAtlas {
        cell,
        columns,
        rows: n_rows,
        rgba,
    }
}

/// 25 снимков комнаты с глубиной: картинки 5 × 5 снимков по `view` точек (снимок
/// `iy * 5 + ix` — сдвиг `(KX[ix], KY[iy])`). Снимки смотрят через окно `pane` на
/// передней стене (у витрины — вся стена).
#[derive(Clone, Debug, PartialEq)]
pub struct Views {
    /// Ширина, высота и глубина комнаты, м.
    pub size: Vec3,
    /// Окно на передней стене комнаты.
    pub pane: Pane,
    /// На сколько метров перед стеклом стоят точки съёмки (на плакате — глубина
    /// комнаты). Ближе — шире углы, под которыми окно выглядит верно.
    pub eye: f32,
    /// Точек в одном снимке.
    pub view: [u32; 2],
    /// RGBA8 sRGB, ширина `5 * view[0]`.
    pub rgba: Vec<u8>,
    /// Глубина (f16, метры от стекла вдоль его нормали; 0 — пусто), та же раскладка.
    pub depth: Vec<u16>,
}

impl Views {
    pub fn width(&self) -> u32 {
        5 * self.view[0]
    }

    pub fn height(&self) -> u32 {
        5 * self.view[1]
    }

    /// Байт на видеокарте (цвет RGBA8 и глубина f16).
    pub fn gpu_bytes(&self) -> usize {
        self.rgba.len() + self.depth.len() * 2
    }
}

/// Луч снимка `(ix, iy)` через точку окна `u` (0…1 вправо и вниз): откуда (на стекле)
/// и куда, в метрах комнаты (z луча — 1). Глаз — `(c − k, −E)`: по стеклу в долях
/// окна, `E` — метры перед стеклом (на плакате `E` — глубина комнаты).
pub fn view_ray(pane: Pane, eye: f32, k: Vec2, u: Vec2) -> (Vec3, Vec3) {
    let from = pane_point(pane, u);
    let slope = u - Vec2::splat(0.5) + k;
    let dir = Vec3::new(slope.x * pane.size.x, -slope.y * pane.size.y, eye);
    (from, dir / eye)
}

/// Снимает 25 снимков комнаты с глубиной через окно `pane` с точек в `eye` метрах
/// перед стеклом.
pub fn views(room: &Room, pane: Pane, eye: f32, view: [u32; 2]) -> Views {
    let width = 5 * view[0];
    let height = 5 * view[1];
    let pixels = rows(height, |y| {
        let iy = (y / view[1]) as usize;
        let ly = y % view[1];
        let mut out = Vec::with_capacity(width as usize);
        for x in 0..width {
            let ix = (x / view[0]) as usize;
            let lx = x % view[0];
            let u = Vec2::new(
                (lx as f32 + 0.5) / view[0] as f32,
                (ly as f32 + 0.5) / view[1] as f32,
            );
            let (from, dir) = view_ray(pane, eye, Vec2::new(KX[ix], KY[iy]), u);
            let (c, hit) = room.radiance(from, dir);
            let c = tone(c);
            let z = hit.map_or(0.0, |h| h.at.z);
            out.push((
                [srgb_byte(c.x), srgb_byte(c.y), srgb_byte(c.z), 255],
                f16_bits(z),
            ));
        }
        out
    });
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    let mut depth = Vec::with_capacity(pixels.len());
    for (c, d) in pixels {
        rgba.extend(c);
        depth.push(d);
    }
    Views {
        size: room.size,
        pane,
        eye,
        view,
        rgba,
        depth,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_round_trip() {
        for b in [0u8, 1, 20, 128, 200, 255] {
            assert_eq!(srgb_byte(srgb_value(b)), b);
        }
    }

    #[test]
    fn rows_keep_order() {
        let v = rows(37, |y| vec![y; 3]);
        assert_eq!(v.len(), 111);
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn view_ray_at_center_view_points_from_eye() {
        // Снимок без сдвига: луч через середину стекла идёт прямо вглубь.
        let size = Vec3::new(3.0, 2.0, 6.0);
        let pane = Pane::whole(size);
        let (from, dir) = view_ray(pane, size.z, Vec2::ZERO, Vec2::splat(0.5));
        assert!((from - Vec3::new(1.5, 1.0, 0.0)).length() < 1e-6);
        assert!((dir - Vec3::Z).length() < 1e-6);
        // Через угол: продолжение назад приходит в глаз (середина, −D).
        let (from, dir) = view_ray(pane, size.z, Vec2::ZERO, Vec2::new(0.0, 0.0));
        let eye = from - dir * size.z;
        assert!((eye - Vec3::new(1.5, 1.0, -6.0)).length() < 1e-5, "{eye}");
    }
}
