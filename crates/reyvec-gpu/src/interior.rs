//! Фейковые интерьеры за окнами (проба, `docs/roadmap/interery.md`): проход
//! «интерьеры 3D» рисует стёкла окон сцены `interery.rspace` поверх освещённого кадра.
//! Комнат в сцене нет: их снимки запекает `reyvec-interior` на процессоре при первом
//! включении (одна картинка коробок и 25 снимков витрины с глубиной), шейдер
//! `interior.slang` считает цвет каждой точки стекла.
//!
//! Модуль отдельный: в кадр он входит словами окон в конце слов сцены (как эффекты в
//! мире) и одним проходом после «стекла 3D».

use ash::vk;
use glam::Mat4;
use reyvec_interior::bake::{self, BoxAtlas, Views};
use reyvec_interior::facade::{self, Mode, Window};

use crate::GpuError;
use crate::context::GpuContext;
use crate::resources::{GpuResources, TextureId};

/// Слов в начале (`INTERIOR_HEADER` в шейдере): матрица «мир → экран» и картинки.
pub const HEADER: usize = 32;
/// Слов на окно (`INTERIOR_WORDS`).
pub const WORDS: usize = 20;
/// Точек в клетке снимка коробки (квадрат; степень двойки — уровни уменьшения не
/// смешивают соседние клетки).
pub const BOX_CELL: u32 = 256;
/// Точек в одном из 25 снимков витрины (как на плакате).
pub const VIEW: [u32; 2] = [480, 384];

/// Запечённые снимки на видеокарте.
struct Baked {
    boxes: TextureId,
    box_atlas: [u32; 4],
    box_levels: u32,
    views_rgba: TextureId,
    views_depth: TextureId,
    /// Сколько байт снимков на видеокарте и сколько секунд шло запекание (для панели и
    /// журнала).
    bytes: usize,
    seconds: f32,
}

/// Проба интерьеров: режим, снимки, окна.
#[derive(Default)]
pub struct Interiors {
    /// `None` — выключено.
    mode: Option<Mode>,
    baked: Option<Baked>,
    /// Запекание не удалось: больше не пробовать до перезапуска.
    failed: bool,
    windows: Vec<Window>,
}

/// Уровни уменьшения картинки RGBA8 sRGB (среднее четырёх точек в линейном цвете).
fn mip_levels(rgba: &[u8], width: u32, height: u32, count: u32) -> Vec<Vec<u8>> {
    let mut levels = vec![rgba.to_vec()];
    let (mut w, mut h) = (width, height);
    for _ in 1..count {
        let prev = levels.last().expect("уровень 0 есть");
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
                            bake::srgb_value(b)
                        };
                    }
                    let v = sum * 0.25;
                    next[((y * nw + x) * 4 + ch) as usize] = if ch == 3 {
                        (v * 255.0 + 0.5) as u8
                    } else {
                        bake::srgb_byte(v)
                    };
                }
            }
        }
        levels.push(next);
        w = nw;
        h = nh;
    }
    levels
}

impl Interiors {
    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Option<Mode>) {
        self.mode = mode;
    }

    /// Байт снимков на видеокарте и время запекания (после первого включения).
    pub fn stats(&self) -> Option<(usize, f32)> {
        self.baked.as_ref().map(|b| (b.bytes, b.seconds))
    }

    /// Запекает и загружает снимки, если их ещё нет. Ждёт видеокарту (один раз).
    fn ensure_baked(&mut self, ctx: &GpuContext, res: &mut GpuResources) -> Result<(), GpuError> {
        if self.baked.is_some() {
            return Ok(());
        }
        let started = std::time::Instant::now();
        let rooms = facade::box_rooms();
        let atlas: BoxAtlas = bake::box_atlas(&rooms, [BOX_CELL, BOX_CELL], 4);
        let views: Views = bake::views(&facade::shop_room(), VIEW);
        let seconds = started.elapsed().as_secs_f32();
        let levels = BOX_CELL.trailing_zeros();
        let mips = mip_levels(&atlas.rgba, atlas.width(), atlas.height(), levels);
        let boxes = res.create_texture_levels(
            ctx,
            atlas.width(),
            atlas.height(),
            &mips,
            true,
            "интерьеры: коробки",
        )?;
        let views_rgba = res.create_texture_rgba8(
            ctx,
            views.width(),
            views.height(),
            &views.rgba,
            true,
            "интерьеры: 25 снимков",
        )?;
        let views_depth = res.create_texture_format(
            ctx,
            views.width(),
            views.height(),
            vk::Format::R16_SFLOAT,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            "интерьеры: глубины снимков",
        )?;
        let depth_bytes: Vec<u8> = views.depth.iter().flat_map(|d| d.to_ne_bytes()).collect();
        res.upload_texture_bytes(
            ctx,
            views_depth,
            vk::Extent2D {
                width: views.width(),
                height: views.height(),
            },
            &depth_bytes,
        )?;
        let bytes = mips.iter().map(Vec::len).sum::<usize>() + views.gpu_bytes();
        tracing::info!(
            "Интерьеры: снимки запечены за {seconds:.2} с, на видеокарте {:.1} МиБ",
            bytes as f64 / (1024.0 * 1024.0)
        );
        self.baked = Some(Baked {
            boxes,
            box_atlas: [atlas.columns, atlas.rows, atlas.width(), atlas.height()],
            box_levels: levels,
            views_rgba,
            views_depth,
            bytes,
            seconds,
        });
        self.windows = facade::probe_windows();
        Ok(())
    }

    /// Слова окон кадра (шапка и окна) или `None`, если выключено. При первом включении
    /// запекает снимки.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        view_proj: Mat4,
    ) -> Option<Vec<u32>> {
        let mode = self.mode?;
        if self.failed {
            return None;
        }
        if let Err(e) = self.ensure_baked(ctx, res) {
            tracing::warn!("Интерьеры: снимки не загрузились: {e}");
            self.failed = true;
            return None;
        }
        let baked = self.baked.as_ref()?;
        Some(words(
            &self.windows,
            mode,
            view_proj,
            Slots {
                boxes: baked.boxes.index(),
                box_atlas: baked.box_atlas,
                box_levels: baked.box_levels,
                views_rgba: baked.views_rgba.index(),
                views_depth: baked.views_depth.index(),
            },
        ))
    }
}

/// Номера картинок в общем списке и раскладка снимков.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slots {
    pub boxes: u32,
    /// Клеток в ряд, рядов, ширина и высота картинки коробок в точках.
    pub box_atlas: [u32; 4],
    pub box_levels: u32,
    pub views_rgba: u32,
    pub views_depth: u32,
}

/// Слова кадра по раскладке шейдера `interior.slang`.
pub fn words(windows: &[Window], mode: Mode, view_proj: Mat4, slots: Slots) -> Vec<u32> {
    let mut w = Vec::with_capacity(HEADER + windows.len() * WORDS);
    w.extend(view_proj.to_cols_array().map(f32::to_bits));
    w.extend([
        slots.boxes,
        slots.box_atlas[0],
        slots.box_atlas[1],
        slots.views_rgba,
        slots.views_depth,
        VIEW[0],
        VIEW[1],
        slots.box_atlas[2],
        slots.box_atlas[3],
        (slots.box_levels.saturating_sub(1) as f32).to_bits(),
    ]);
    w.resize(HEADER, 0);
    let mut shop = 0;
    for win in windows {
        let views = win.shop && facade::shop_uses_views(mode, shop);
        if win.shop {
            shop += 1;
        }
        let half_right = win.right * (win.pane.size.x * 0.5);
        let half_up = win.up * (win.pane.size.y * 0.5);
        let f = f32::to_bits;
        w.extend([
            f(win.center.x),
            f(win.center.y),
            f(win.center.z),
            u32::from(views),
            f(half_right.x),
            f(half_right.y),
            f(half_right.z),
            win.photo,
            f(half_up.x),
            f(half_up.y),
            f(half_up.z),
            f(win.light),
            f(win.room.x),
            f(win.room.y),
            f(win.room.z),
            u32::from(win.mirror),
            f(win.pane.min.x),
            f(win.pane.min.y),
            f(win.blinds),
            0,
        ]);
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_follow_the_shader_layout() {
        let windows = facade::probe_windows();
        let w = words(&windows, Mode::Mixed, Mat4::IDENTITY, Slots::default());
        assert_eq!(w.len(), HEADER + windows.len() * WORDS);
        assert_eq!([w[21], w[22]], VIEW);
        // Витрины: две левые коробкой, две правые снимками.
        let kinds: Vec<u32> = windows
            .iter()
            .enumerate()
            .filter(|(_, win)| win.shop)
            .map(|(i, _)| w[HEADER + i * WORDS + 3])
            .collect();
        assert_eq!(kinds, [0, 0, 1, 1]);
        let first = &w[HEADER..HEADER + WORDS];
        let f = |i: usize| f32::from_bits(first[i]);
        assert_eq!([f(4), f(5), f(6)], [0.7, 0.0, 0.0]);
        assert_eq!([f(8), f(9), f(10)], [0.0, 0.8, 0.0]);
        assert_eq!([f(12), f(13), f(14)], [3.0, 3.0, 4.0]);
    }

    #[test]
    fn mips_average_in_linear_light() {
        // Чёрное и белое пополам — серый 0.5 в линейном цвете (sRGB 188), а не 128.
        let px = [0, 0, 0, 255, 255, 255, 255, 255];
        let row: Vec<u8> = px.iter().chain(px.iter()).copied().collect();
        let levels = mip_levels(&row, 2, 2, 2);
        assert_eq!(levels[1].len(), 4);
        assert_eq!(levels[1][0], bake::srgb_byte(0.5));
    }
}
