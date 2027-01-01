//! Фейковые интерьеры за окнами (`docs/roadmap/interery.md`): проход «интерьеры 3D»
//! рисует стёкла окон сцены поверх освещённого кадра. Комнат в кадре нет: окна и
//! готовые снимки их комнат приходят в описании сцены (`SpaceLook::interiors`; снимает
//! их хранилище файлов на процессоре, ФИ.2), здесь снимки только загружаются на
//! видеокарту, а шейдер `interior.slang` считает цвет каждой точки стекла.
//!
//! Модуль отдельный: в кадр он входит словами окон в конце слов сцены (как эффекты в
//! мире) и одним проходом после «стекла 3D».

use std::collections::HashMap;
use std::sync::Arc;

use ash::vk;
use glam::Mat4;
use reyvec_interior::draw::{InteriorDraw, Method};
use reyvec_interior::facade::{self, Mode};
use reyvec_interior::pack::{Kind, Packed, RoomBake};

use crate::GpuError;
use crate::context::GpuContext;
use crate::resources::{GpuResources, TextureId};

/// Слов в начале (`INTERIOR_HEADER` в шейдере): матрица «мир → экран», размер снимка
/// коробки, расстояния смешанного способа.
pub const HEADER: usize = 32;
/// Слов на окно (`INTERIOR_WORDS`).
pub const WORDS: usize = 24;

/// Снимки одной комнаты на видеокарте.
struct RoomTextures {
    /// Держит снимки, пока они загружены: по адресу узнаётся та же комната.
    bake: Arc<RoomBake>,
    photo: TextureId,
    color: TextureId,
    depth: TextureId,
    bytes: usize,
    /// Кадр, в котором комнату видели последней (старые снимаются).
    seen: u64,
}

impl RoomTextures {
    fn slots(&self) -> RoomSlots {
        RoomSlots {
            photo: self.photo.index(),
            photo_size: [self.bake.photo.width(), self.bake.photo.height()],
            photo_levels: self.bake.photo.levels.len() as u32,
            color: self.color.index(),
            depth: self.depth.index(),
            view: self.bake.views.view,
            levels: self.bake.views.color.levels.len() as u32,
            eye: self.bake.eye,
        }
    }
}

/// Фейковые интерьеры: режим и снимки комнат на видеокарте.
pub struct Interiors {
    /// `None` — выключено; `Mixed` — как записано у окон в сцене.
    mode: Option<Mode>,
    rooms: HashMap<usize, RoomTextures>,
    frame: u64,
    /// Загрузка не удалась: больше не пробовать до перезапуска.
    failed: bool,
}

impl Default for Interiors {
    fn default() -> Self {
        Self {
            mode: Some(Mode::Mixed),
            rooms: HashMap::new(),
            frame: 0,
            failed: false,
        }
    }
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

/// Комнату перестали рисовать столько кадров назад — снимки снимаются с видеокарты.
const FORGET_AFTER: u64 = 120;

impl Interiors {
    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Option<Mode>) {
        self.mode = mode;
    }

    /// Байт снимков на видеокарте и сколько комнат загружено.
    pub fn stats(&self) -> Option<(usize, usize)> {
        (!self.rooms.is_empty())
            .then(|| (self.rooms.values().map(|r| r.bytes).sum(), self.rooms.len()))
    }

    /// Загружает снимки комнаты, если их ещё нет.
    fn room(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        bake: &Arc<RoomBake>,
    ) -> Result<RoomSlots, GpuError> {
        let key = Arc::as_ptr(bake) as usize;
        if let Some(r) = self.rooms.get_mut(&key) {
            r.seen = self.frame;
            return Ok(r.slots());
        }
        let bc = ctx.bc_textures();
        let (photo, b0) = upload(ctx, res, &bake.photo, bc, "интерьеры: коробка")?;
        let (color, b1) = upload(ctx, res, &bake.views.color, bc, "интерьеры: 25 снимков")?;
        let (depth, b2) = upload(ctx, res, &bake.views.depth, bc, "интерьеры: глубины")?;
        let room = RoomTextures {
            bake: bake.clone(),
            photo,
            color,
            depth,
            bytes: b0 + b1 + b2,
            seen: self.frame,
        };
        tracing::info!(
            "Интерьеры: снимки комнаты {:.1}×{:.1}×{:.1} м на видеокарте, {:.1} МиБ{}",
            bake.size.x,
            bake.size.y,
            bake.size.z,
            room.bytes as f64 / (1024.0 * 1024.0),
            if bc {
                ""
            } else {
                " (видеокарта без сжатых картинок)"
            }
        );
        let slots = room.slots();
        self.rooms.insert(key, room);
        Ok(slots)
    }

    /// Снимает с видеокарты снимки комнат, которых давно нет в кадре.
    fn forget_old(&mut self, res: &mut GpuResources) {
        let frame = self.frame;
        self.rooms.retain(|_, r| {
            let keep = frame.saturating_sub(r.seen) < FORGET_AFTER;
            if !keep {
                res.destroy_texture(r.photo);
                res.destroy_texture(r.color);
                res.destroy_texture(r.depth);
            }
            keep
        });
    }

    /// Слова окон кадра (шапка и окна) или `None`, если выключено или окон с готовыми
    /// снимками нет.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        windows: &[InteriorDraw],
        view_proj: Mat4,
    ) -> Option<Vec<u32>> {
        // Выключенные окна снимков не теряют: иначе «Выкл» → «Коробка» грузит их на
        // видеокарту заново (замер на 5080: кадр 0,4 с при переключении).
        let mode = self.mode?;
        self.frame += 1;
        self.forget_old(res);
        if self.failed {
            return None;
        }
        let mut drawn = Vec::with_capacity(windows.len());
        for win in windows {
            let Some(bake) = &win.bake else { continue };
            match self.room(ctx, res, bake) {
                Ok(slots) => drawn.push((win, slots)),
                Err(e) => {
                    tracing::warn!("Интерьеры: снимки не загрузились: {e}");
                    self.failed = true;
                    return None;
                }
            }
        }
        (!drawn.is_empty()).then(|| words(&drawn, mode, view_proj))
    }
}

/// Снимки комнаты в словах окна: номера картинок в общем списке и их размеры.
#[derive(Clone, Copy, Debug, Default)]
pub struct RoomSlots {
    pub photo: u32,
    pub photo_size: [u32; 2],
    pub photo_levels: u32,
    pub color: u32,
    pub depth: u32,
    pub view: [u32; 2],
    pub levels: u32,
    pub eye: f32,
}

/// Способ окна в словах (`interior.slang`): 0 — коробка, 1 — снимки, 2 — по
/// расстоянию. Режим панели, кроме «как в сцене», заменяет способ окон.
fn method(mode: Mode, win: Method) -> u32 {
    match (mode, win) {
        (Mode::Box, _) | (Mode::Mixed, Method::Box) => 0,
        (Mode::Views, _) | (Mode::Mixed, Method::Views) => 1,
        (Mode::Mixed, Method::Auto) => 2,
    }
}

/// Слова кадра по раскладке шейдера `interior.slang`.
pub fn words(windows: &[(&InteriorDraw, RoomSlots)], mode: Mode, view_proj: Mat4) -> Vec<u32> {
    let mut w = Vec::with_capacity(HEADER + windows.len() * WORDS);
    w.extend(view_proj.to_cols_array().map(f32::to_bits));
    // Снимки коробок у всех комнат одного размера: шапка берёт его у первой.
    let first = windows.first().map(|w| w.1).unwrap_or_default();
    w.extend([
        0,
        1,
        1,
        first.photo_size[0],
        first.photo_size[1],
        (first.photo_levels.saturating_sub(1) as f32).to_bits(),
        facade::VIEWS_NEAR.to_bits(),
        facade::VIEWS_FAR.to_bits(),
    ]);
    w.resize(HEADER, 0);
    for (win, v) in windows {
        let half_right = win.right * (win.pane.size.x * 0.5);
        let half_up = win.up * (win.pane.size.y * 0.5);
        let flags = u32::from(win.mirror) | if win.framed() { 2 } else { 0 };
        let f = f32::to_bits;
        w.extend([
            f(win.center.x),
            f(win.center.y),
            f(win.center.z),
            method(mode, win.method),
            f(half_right.x),
            f(half_right.y),
            f(half_right.z),
            v.photo,
            f(half_up.x),
            f(half_up.y),
            f(half_up.z),
            f(win.light),
            f(win.size.x),
            f(win.size.y),
            f(win.size.z),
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
    use glam::{Vec2, Vec3};
    use reyvec_interior::Pane;

    fn window(method: Method, pane: Vec2) -> InteriorDraw {
        InteriorDraw {
            center: Vec3::new(1.0, 2.0, 3.0),
            right: Vec3::X,
            up: Vec3::Y,
            size: Vec3::new(3.0, 3.0, 4.0),
            pane: Pane {
                min: Vec2::new(0.8, 0.7),
                size: pane,
            },
            method,
            light: 1.0,
            mirror: true,
            blinds: 0.0,
            bake: None,
        }
    }

    #[test]
    fn words_follow_the_shader_layout() {
        let flat = window(Method::Auto, Vec2::new(1.4, 1.6));
        let shop = window(Method::Views, Vec2::new(3.0, 3.0));
        let slots = |i: u32| RoomSlots {
            photo: 10 + i,
            photo_size: [256, 256],
            photo_levels: 9,
            color: 100 + i,
            depth: 200 + i,
            view: [200, 224],
            levels: 4,
            eye: 1.5,
        };
        let list = [(&flat, slots(0)), (&shop, slots(1))];
        let w = words(&list, Mode::Mixed, Mat4::IDENTITY);
        assert_eq!(w.len(), HEADER + 2 * WORDS);
        assert_eq!([w[17], w[18], w[19], w[20]], [1, 1, 256, 256]);
        assert_eq!(f32::from_bits(w[21]), 8.0);
        assert_eq!(f32::from_bits(w[22]), facade::VIEWS_NEAR);
        let first = &w[HEADER..HEADER + WORDS];
        let f = |i: usize| f32::from_bits(first[i]);
        // Как в сцене: квартира по расстоянию, витрина снимками.
        assert_eq!(first[3], 2);
        assert_eq!(w[HEADER + WORDS + 3], 1);
        assert_eq!([f(4), f(5), f(6)], [0.7, 0.0, 0.0]);
        assert_eq!([f(8), f(9), f(10)], [0.0, 0.8, 0.0]);
        assert_eq!([f(12), f(13), f(14)], [3.0, 3.0, 4.0]);
        // Квартира: рама с переплётом, отражена; своя коробка и снимки.
        assert_eq!(first[15], 3);
        assert_eq!(first[7], 10);
        assert_eq!([first[19], first[20]], [100, 200]);
        assert_eq!(first[21], 200 | (224 << 16));
        assert_eq!(f(23), 1.5);
        // Витрина во всю стену — без рамы.
        assert_eq!(w[HEADER + WORDS + 15] & 2, 0);
        // Коробкой — способ 0 у всех.
        let b = words(&list, Mode::Box, Mat4::IDENTITY);
        assert!((0..2).all(|i| b[HEADER + i * WORDS + 3] == 0));
    }
}
