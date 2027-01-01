//! Фейковые интерьеры за окнами (`docs/roadmap/interery.md`): проход «интерьеры 3D»
//! рисует стёкла окон сцены `interery.rspace` поверх освещённого кадра. Комнат в сцене
//! нет: их снимки запекает и сжимает `reyvec-interior` на процессоре при первом
//! включении (картинка коробок и 25 снимков с глубиной каждой комнаты), шейдер
//! `interior.slang` считает цвет каждой точки стекла.
//!
//! Модуль отдельный: в кадр он входит словами окон в конце слов сцены (как эффекты в
//! мире) и одним проходом после «стекла 3D».

use ash::vk;
use glam::Mat4;
use reyvec_interior::facade::{self, Mode, Window};
use reyvec_interior::pack::{Kind, Packed};

use crate::GpuError;
use crate::context::GpuContext;
use crate::resources::{GpuResources, TextureId};

/// Слов в начале (`INTERIOR_HEADER` в шейдере): матрица «мир → экран», коробки,
/// расстояния смешанного способа.
pub const HEADER: usize = 32;
/// Слов на окно (`INTERIOR_WORDS`).
pub const WORDS: usize = 24;
/// Точек в клетке снимка коробки (квадрат; степень двойки — уровни уменьшения не
/// смешивают соседние клетки).
pub const BOX_CELL: u32 = 256;

/// 25 снимков одной комнаты на видеокарте.
struct ViewTextures {
    color: TextureId,
    depth: TextureId,
    view: [u32; 2],
    levels: u32,
    eye: f32,
}

/// Запечённые снимки на видеокарте.
struct Baked {
    boxes: TextureId,
    box_atlas: [u32; 4],
    box_levels: u32,
    views: Vec<ViewTextures>,
    /// Сколько байт снимков на видеокарте и сколько секунд шло запекание (для панели и
    /// журнала).
    bytes: usize,
    seconds: f32,
}

/// Фейковые интерьеры: режим, снимки, окна.
#[derive(Default)]
pub struct Interiors {
    /// `None` — выключено.
    mode: Option<Mode>,
    baked: Option<Baked>,
    /// Запекание не удалось: больше не пробовать до перезапуска.
    failed: bool,
    windows: Vec<Window>,
}

/// Загружает сжатую картинку: блоками, если видеокарта умеет, иначе распакованной
/// (точки те же). Ответ — текстура и байт на видеокарте.
fn upload(
    ctx: &GpuContext,
    res: &mut GpuResources,
    packed: &Packed,
    bc: bool,
    name: &str,
) -> Result<(TextureId, usize), GpuError> {
    let size = [packed.width(), packed.height()];
    if bc {
        let format = match packed.kind {
            Kind::Color => vk::Format::BC7_SRGB_BLOCK,
            Kind::Depth => vk::Format::BC4_UNORM_BLOCK,
        };
        let levels: Vec<&[u8]> = packed.levels.iter().map(|l| l.blocks.as_slice()).collect();
        let id = res.create_texture_levels_format(ctx, size, format, &levels, name)?;
        return Ok((id, packed.bytes()));
    }
    let format = match packed.kind {
        Kind::Color => vk::Format::R8G8B8A8_SRGB,
        Kind::Depth => vk::Format::R8_UNORM,
    };
    let unpacked = packed.unpacked();
    let levels: Vec<&[u8]> = unpacked.iter().map(Vec::as_slice).collect();
    let id = res.create_texture_levels_format(ctx, size, format, &levels, name)?;
    Ok((id, unpacked.iter().map(Vec::len).sum()))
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
        let bundle = facade::bake_bundle(BOX_CELL);
        let seconds = started.elapsed().as_secs_f32();
        let bc = ctx.bc_textures();
        let (boxes, mut bytes) = upload(ctx, res, &bundle.boxes, bc, "интерьеры: коробки")?;
        let mut views = Vec::with_capacity(bundle.views.len());
        for (set, packed) in facade::view_sets().iter().zip(&bundle.views) {
            let (color, b1) = upload(ctx, res, &packed.color, bc, "интерьеры: 25 снимков")?;
            let (depth, b2) = upload(ctx, res, &packed.depth, bc, "интерьеры: глубины")?;
            bytes += b1 + b2;
            views.push(ViewTextures {
                color,
                depth,
                view: packed.view,
                levels: packed.color.levels.len() as u32,
                eye: set.eye,
            });
        }
        let mib = |b: usize| b as f64 / (1024.0 * 1024.0);
        tracing::info!(
            "Интерьеры: снимки запечены и сжаты за {seconds:.2} с, на видеокарте {:.1} МиБ \
             (без сжатия было бы {:.1}){}",
            mib(bytes),
            mib(bundle.raw_bytes),
            if bc {
                ""
            } else {
                ", видеокарта без сжатых картинок"
            }
        );
        self.baked = Some(Baked {
            boxes,
            box_atlas: [
                bundle.box_grid[0],
                bundle.box_grid[1],
                bundle.boxes.width(),
                bundle.boxes.height(),
            ],
            box_levels: bundle.boxes.levels.len() as u32,
            views,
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
        let slots = Slots {
            boxes: baked.boxes.index(),
            box_atlas: baked.box_atlas,
            box_levels: baked.box_levels,
            views: baked
                .views
                .iter()
                .map(|v| ViewSlots {
                    color: v.color.index(),
                    depth: v.depth.index(),
                    view: v.view,
                    levels: v.levels,
                    eye: v.eye,
                })
                .collect(),
        };
        Some(words(&self.windows, mode, view_proj, &slots))
    }
}

/// 25 снимков комнаты в словах окна.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViewSlots {
    pub color: u32,
    pub depth: u32,
    pub view: [u32; 2],
    pub levels: u32,
    pub eye: f32,
}

/// Номера картинок в общем списке и раскладка снимков.
#[derive(Clone, Debug, Default)]
pub struct Slots {
    pub boxes: u32,
    /// Клеток в ряд, рядов, ширина и высота картинки коробок в точках.
    pub box_atlas: [u32; 4],
    pub box_levels: u32,
    /// Снимки комнаты с номером клетки коробки.
    pub views: Vec<ViewSlots>,
}

/// Слова кадра по раскладке шейдера `interior.slang`.
pub fn words(windows: &[Window], mode: Mode, view_proj: Mat4, slots: &Slots) -> Vec<u32> {
    let mut w = Vec::with_capacity(HEADER + windows.len() * WORDS);
    w.extend(view_proj.to_cols_array().map(f32::to_bits));
    w.extend([
        slots.boxes,
        slots.box_atlas[0],
        slots.box_atlas[1],
        slots.box_atlas[2],
        slots.box_atlas[3],
        (slots.box_levels.saturating_sub(1) as f32).to_bits(),
        facade::VIEWS_NEAR.to_bits(),
        facade::VIEWS_FAR.to_bits(),
    ]);
    w.resize(HEADER, 0);
    for win in windows {
        let half_right = win.right * (win.pane.size.x * 0.5);
        let half_up = win.up * (win.pane.size.y * 0.5);
        let v = slots
            .views
            .get(win.photo as usize)
            .copied()
            .unwrap_or_default();
        // Без снимков этой комнаты — коробкой.
        let method = if slots.views.is_empty() {
            0
        } else {
            mode.method()
        };
        let flags = u32::from(win.mirror) | if win.shop { 0 } else { 2 };
        let f = f32::to_bits;
        w.extend([
            f(win.center.x),
            f(win.center.y),
            f(win.center.z),
            method,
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
            flags,
            f(win.pane.min.x),
            f(win.pane.min.y),
            f(win.blinds),
            v.color,
            v.depth,
            v.view[0] | (v.view[1] << 16),
            f(v.levels.saturating_sub(1) as f32),
            f(v.eye),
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
        let views: Vec<ViewSlots> = facade::view_sets()
            .iter()
            .enumerate()
            .map(|(i, set)| ViewSlots {
                color: 100 + i as u32,
                depth: 200 + i as u32,
                view: set.view,
                levels: 4,
                eye: set.eye,
            })
            .collect();
        let slots = Slots {
            views,
            ..Slots::default()
        };
        let w = words(&windows, Mode::Mixed, Mat4::IDENTITY, &slots);
        assert_eq!(w.len(), HEADER + windows.len() * WORDS);
        assert_eq!(f32::from_bits(w[22]), facade::VIEWS_NEAR);
        // Смешанный способ у всех окон: по расстоянию.
        assert!((0..windows.len()).all(|i| w[HEADER + i * WORDS + 3] == 2));
        let first = &w[HEADER..HEADER + WORDS];
        let f = |i: usize| f32::from_bits(first[i]);
        assert_eq!([f(4), f(5), f(6)], [0.7, 0.0, 0.0]);
        assert_eq!([f(8), f(9), f(10)], [0.0, 0.8, 0.0]);
        assert_eq!([f(12), f(13), f(14)], [3.0, 3.0, 4.0]);
        // Квартира: рама с переплётом, снимки своей комнаты.
        assert_eq!(first[15] & 2, 2);
        let photo = windows[0].photo;
        assert_eq!([first[19], first[20]], [100 + photo, 200 + photo]);
        assert_eq!(first[21], 200 | (224 << 16));
        assert_eq!(f(23), facade::APARTMENT_EYE);
        // Витрина — снимки магазина.
        let shop = windows.iter().position(|w| w.shop).unwrap();
        let s = &w[HEADER + shop * WORDS..];
        assert_eq!(s[15] & 2, 0);
        assert_eq!(s[21], 480 | (384 << 16));
        // Коробкой — способ 0 у всех.
        let b = words(&windows, Mode::Box, Mat4::IDENTITY, &slots);
        assert!((0..windows.len()).all(|i| b[HEADER + i * WORDS + 3] == 0));
    }
}
