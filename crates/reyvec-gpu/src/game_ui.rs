//! Проход «интерфейс»: интерфейс игры из `reyvec-ui` (решение 0022) поверх кадра.
//!
//! Процессор отдаёт готовый список прямоугольников и букв в пикселях окна
//! ([`reyvec_ui::UiDraw`]). Здесь он ложится в буфер кадра (80 байт на прямоугольник,
//! `Quad` в `game_ui.slang`) и рисуется командой на слой: шесть вершин на прямоугольник.
//! Слоёв несколько (И.4а: полоска здоровья под меню), у каждого свой атлас букв; атлас
//! загружается, только когда поменялся файл экрана.

use ash::vk;
use reyvec_text::GlyphAtlas;
use reyvec_ui::{QuadKind, UiDraw};

use crate::GpuError;
use crate::bindless::Bindless;
use crate::context::GpuContext;
use crate::graph::{Access, ImageHandle, RenderGraph};
use crate::pipeline::{Blend, graphics_pipeline};
use crate::resources::{BufferId, BufferMemory, GpuResources, TextureId};
use crate::shaders::ShaderLibrary;

/// Байт на прямоугольник: пять `float4`, как `Quad` в `game_ui.slang`.
pub(crate) const QUAD_BYTES: usize = 80;

/// Что проходу нужно в этом кадре. Готовится в [`GameUiRenderer::prepare`].
pub(crate) struct GameUiData {
    screen: [f32; 2],
    /// Слои снизу вверх: где их прямоугольники в буфере кадра, сколько их и атлас.
    layers: Vec<LayerData>,
}

#[derive(Clone, Copy)]
struct LayerData {
    address: vk::DeviceAddress,
    count: u32,
    atlas: u32,
    atlas_size: [f32; 2],
}

/// Слой этого кадра: с какого байта его прямоугольники и сколько их.
struct Layer {
    offset: usize,
    count: u32,
    /// Номер атласа в `atlases` (пустые слои пропускаются, номера не сдвигаются).
    atlas: usize,
}

struct Atlas {
    id: TextureId,
    size: [u32; 2],
    key: u64,
}

pub(crate) struct GameUiRenderer {
    pipeline: vk::Pipeline,
    format: vk::Format,
    /// Атлас букв каждого слоя (по номеру слоя снизу).
    atlases: Vec<Option<Atlas>>,
    layers: Vec<Layer>,
    /// Буфер прямоугольников каждого кадра в работе и его размер в байтах.
    frames: Vec<Option<(BufferId, usize)>>,
    /// Прямоугольники, которые рисовать (уже в байтах для видеокарты).
    quads: Vec<u8>,
    /// Картинки интерфейса (И.6б) по [`reyvec_ui::image::UiImage::key`].
    images: std::collections::HashMap<u64, TextureId>,
}

impl GameUiRenderer {
    pub fn new(
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        format: vk::Format,
        frames_in_flight: usize,
    ) -> Result<Self, GpuError> {
        Ok(Self {
            pipeline: build(ctx, res, shaders, format)?,
            format,
            atlases: Vec::new(),
            layers: Vec::new(),
            frames: (0..frames_in_flight).map(|_| None).collect(),
            quads: Vec::new(),
            images: std::collections::HashMap::new(),
        })
    }

    /// Пересобирает конвейер под новый формат окна. Видеокарта не должна использовать старый.
    pub fn set_format(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        format: vk::Format,
    ) -> Result<(), GpuError> {
        if format == self.format {
            return Ok(());
        }
        let new = build(ctx, res, shaders, format)?;
        // SAFETY: условие функции.
        unsafe { ctx.device.destroy_pipeline(self.pipeline, None) };
        self.pipeline = new;
        self.format = format;
        Ok(())
    }

    /// Пересобирает конвейер после перезагрузки `game_ui.slang`. Видеокарта простаивает.
    pub fn reload(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &mut ShaderLibrary,
        names: &[String],
    ) {
        if !names.iter().any(|n| n == "game_ui") {
            return;
        }
        match build(ctx, res, shaders, self.format) {
            Ok(new) => {
                // SAFETY: видеокарта простаивает (условие функции).
                unsafe { ctx.device.destroy_pipeline(self.pipeline, None) };
                self.pipeline = new;
            }
            Err(e) => shaders.set_error("game_ui", e.to_string()),
        }
    }

    /// Запоминает, что рисовать: слои снизу вверх. `key` слоя меняется вместе с файлом
    /// экрана: тогда атлас букв загружается заново (ждёт загрузку — это бывает только при
    /// правке файла). Пусто — интерфейса нет.
    pub fn set(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        layers: &[(&UiDraw, &GlyphAtlas, u64)],
    ) -> Result<(), GpuError> {
        self.quads.clear();
        self.layers.clear();
        if self.atlases.len() < layers.len() {
            self.atlases.resize_with(layers.len(), || None);
        }
        let mut used = std::collections::HashSet::new();
        for (i, (draw, atlas, key)) in layers.iter().enumerate() {
            // Картинки слоя: новые загружаются, прежние берутся готовыми.
            let mut textures = Vec::with_capacity(draw.images.len());
            for img in &draw.images {
                used.insert(img.key);
                let id = match self.images.get(&img.key) {
                    Some(id) => *id,
                    None => {
                        let [w, h] = img.size;
                        let id = res.create_texture_rgba8(
                            ctx,
                            w,
                            h,
                            &img.pixels,
                            true,
                            "картинка интерфейса",
                        )?;
                        self.images.insert(img.key, id);
                        id
                    }
                };
                textures.push(id.0);
            }
            let (aw, ah) = atlas.size();
            let slot = &mut self.atlases[i];
            if slot.as_ref().is_none_or(|a| a.key != *key) && aw > 0 && ah > 0 {
                let id = res.create_texture_rgba8(
                    ctx,
                    aw,
                    ah,
                    atlas.pixels(),
                    false,
                    "атлас букв интерфейса",
                )?;
                // Старый атлас может читать кадр в работе: удаление отложенное.
                if let Some(old) = slot.replace(Atlas {
                    id,
                    size: [aw, ah],
                    key: *key,
                }) {
                    res.destroy_texture(old.id);
                }
            }
            let size = slot
                .as_ref()
                .map_or([1.0, 1.0], |a| [a.size[0] as f32, a.size[1] as f32]);
            let bytes = quad_bytes(draw, size, &textures);
            if bytes.is_empty() {
                continue;
            }
            self.layers.push(Layer {
                offset: self.quads.len(),
                count: (bytes.len() / QUAD_BYTES) as u32,
                atlas: i,
            });
            self.quads.extend_from_slice(&bytes);
        }
        // Картинки, которых больше нет ни в одном слое: удаление отложенное, кадр в работе
        // ещё может их читать.
        self.images.retain(|key, id| {
            let keep = used.contains(key);
            if !keep {
                res.destroy_texture(*id);
            }
            keep
        });
        Ok(())
    }

    /// Пишет прямоугольники в буфер кадра `slot`. `None`, если рисовать нечего.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
    ) -> Result<Option<GameUiData>, GpuError> {
        if self.quads.is_empty() {
            return Ok(None);
        }
        let bytes = self.quads.len();
        let buffer = match self.frames[slot] {
            Some((id, capacity)) if capacity >= bytes => id,
            _ => {
                if let Some((old, _)) = self.frames[slot].take() {
                    res.destroy_buffer(old);
                }
                let capacity = bytes.next_power_of_two().max(16 * 1024);
                let id = res.create_buffer(
                    ctx,
                    capacity as u64,
                    vk::BufferUsageFlags::STORAGE_BUFFER,
                    BufferMemory::CpuToGpu,
                    &format!("интерфейс, кадр {slot}"),
                )?;
                self.frames[slot] = Some((id, capacity));
                id
            }
        };
        res.write_buffer(buffer, 0, &self.quads);
        let base = res.buffer_address(buffer);
        let layers = self
            .layers
            .iter()
            .map(|l| {
                let (atlas, atlas_size) =
                    self.atlases[l.atlas].as_ref().map_or((0, [1.0, 1.0]), |a| {
                        (a.id.0, [a.size[0] as f32, a.size[1] as f32])
                    });
                LayerData {
                    address: base + l.offset as vk::DeviceAddress,
                    count: l.count,
                    atlas,
                    atlas_size,
                }
            })
            .collect();
        Ok(Some(GameUiData {
            screen: [extent.width as f32, extent.height as f32],
            layers,
        }))
    }

    /// Добавляет проход «интерфейс»: рисует поверх `target` (содержимое сохраняется).
    pub fn add_pass<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        data: GameUiData,
        target: ImageHandle,
    ) {
        let layout = bindless.pipeline_layout;
        let pipeline = self.pipeline;
        graph.add_pass(
            "интерфейс",
            &[(target, Access::ColorAttachment)],
            move |p| {
                let (d, cmd) = (p.device, p.cmd);
                let extent = p.extent(target);
                // SAFETY: буфер кадра удаляется только после окончания кадра; граф перевёл
                // цель в раскладку рисования; конвейер жив, пока кадр рисуется.
                unsafe {
                    let attachments = [vk::RenderingAttachmentInfo::default()
                        .image_view(p.view(target))
                        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                        .load_op(vk::AttachmentLoadOp::LOAD)
                        .store_op(vk::AttachmentStoreOp::STORE)];
                    let rendering = vk::RenderingInfo::default()
                        .render_area(vk::Rect2D::default().extent(extent))
                        .layer_count(1)
                        .color_attachments(&attachments);
                    d.cmd_begin_rendering(cmd, &rendering);
                    d.cmd_set_viewport(
                        cmd,
                        0,
                        &[vk::Viewport::default()
                            .width(extent.width as f32)
                            .height(extent.height as f32)
                            .max_depth(1.0)],
                    );
                    d.cmd_set_scissor(cmd, 0, &[vk::Rect2D::default().extent(extent)]);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    // Слой — своя команда: свой кусок буфера и свой атлас букв.
                    for l in &data.layers {
                        let push = push_constants(l, data.screen);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_draw(cmd, 6, l.count, 0, 0);
                    }
                    d.cmd_end_rendering(cmd);
                }
            },
        );
    }

    /// Уничтожает конвейер. Атлас и буферы уходят вместе с [`GpuResources`].
    pub fn destroy(self, ctx: &GpuContext) {
        // SAFETY: вызывается, когда видеокарта простаивает.
        unsafe { ctx.device.destroy_pipeline(self.pipeline, None) };
    }
}

/// Прямоугольники в байтах `Quad` из `game_ui.slang`. `atlas`: размер атласа в пикселях
/// (места букв переводятся в доли атласа); `textures`: номера текстур картинок
/// [`UiDraw::images`] в общем списке.
pub(crate) fn quad_bytes(draw: &UiDraw, atlas: [f32; 2], textures: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(draw.quads.len() * QUAD_BYTES);
    for q in &draw.quads {
        let (extra, params, end) = match q.kind {
            QuadKind::Block {
                radius,
                border,
                border_color,
                gradient,
            } => {
                // Без градиента конец — тот же цвет: шейдеру не нужно различать.
                let (end, angle) = gradient.unwrap_or((q.color, 0.0));
                (border_color, [radius, border, 0.0, angle], end)
            }
            QuadKind::Shadow { radius, blur } => ([0.0; 4], [radius, blur, 2.0, 0.0], [0.0; 4]),
            QuadKind::Image { image, uv, radius } => {
                // Номер текстуры — целым числом в битах `w` (шейдер читает `asuint`).
                let Some(&tex) = textures.get(image as usize) else {
                    continue;
                };
                (uv, [radius, 0.0, 3.0, f32::from_bits(tex)], [0.0; 4])
            }
            QuadKind::Glyph { uv } => (
                [
                    uv[0] / atlas[0],
                    uv[1] / atlas[1],
                    uv[2] / atlas[0],
                    uv[3] / atlas[1],
                ],
                [0.0, 0.0, 1.0, 0.0],
                [0.0; 4],
            ),
        };
        for f in q
            .rect
            .iter()
            .chain(&q.color)
            .chain(&extra)
            .chain(&params)
            .chain(&end)
        {
            out.extend_from_slice(&f.to_ne_bytes());
        }
    }
    out
}

/// Push-константы, как `Push` в `game_ui.slang`.
fn push_constants(data: &LayerData, screen: [f32; 2]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0..8].copy_from_slice(&data.address.to_ne_bytes());
    out[8..12].copy_from_slice(&screen[0].to_ne_bytes());
    out[12..16].copy_from_slice(&screen[1].to_ne_bytes());
    out[16..20].copy_from_slice(&data.atlas.to_ne_bytes());
    out[20..24].copy_from_slice(&reyvec_text::RANGE.to_ne_bytes());
    out[24..28].copy_from_slice(&data.atlas_size[0].to_ne_bytes());
    out[28..32].copy_from_slice(&data.atlas_size[1].to_ne_bytes());
    out
}

fn build(
    ctx: &GpuContext,
    res: &GpuResources,
    shaders: &ShaderLibrary,
    format: vk::Format,
) -> Result<vk::Pipeline, GpuError> {
    let pair = shaders.get("game_ui");
    graphics_pipeline(
        &ctx.device,
        res.bindless.pipeline_layout,
        &pair.vs,
        &pair.fs,
        format,
        Blend::Premultiplied,
        vk::SampleCountFlags::TYPE_1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_ui::UiQuad;

    #[test]
    fn quads_pack_like_the_shader() {
        let draw = UiDraw {
            quads: vec![
                UiQuad {
                    rect: [1.0, 2.0, 3.0, 4.0],
                    color: [0.1, 0.2, 0.3, 0.4],
                    kind: QuadKind::Block {
                        radius: 5.0,
                        border: 6.0,
                        border_color: [0.5, 0.6, 0.7, 0.8],
                        gradient: Some(([0.9, 0.8, 0.7, 0.6], 1.5)),
                    },
                },
                UiQuad {
                    rect: [0.0; 4],
                    color: [0.2; 4],
                    kind: QuadKind::Shadow {
                        radius: 3.0,
                        blur: 9.0,
                    },
                },
                UiQuad {
                    rect: [0.0; 4],
                    color: [1.0; 4],
                    kind: QuadKind::Glyph {
                        uv: [64.0, 32.0, 128.0, 64.0],
                    },
                },
            ],
            targets: Vec::new(),
            solid: Vec::new(),
            viewport: [10.0, 10.0],
            blocks: Vec::new(),
            images: Vec::new(),
        };
        let bytes = quad_bytes(&draw, [256.0, 128.0], &[]);
        assert_eq!(bytes.len(), 3 * QUAD_BYTES);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!(
            (
                f(0),
                f(3),
                f(7),
                f(8),
                f(12),
                f(13),
                f(14),
                f(15),
                f(16),
                f(19)
            ),
            (1.0, 4.0, 0.4, 0.5, 5.0, 6.0, 0.0, 1.5, 0.9, 0.6)
        );
        assert_eq!((f(20 + 12), f(20 + 13), f(20 + 14)), (3.0, 9.0, 2.0));
        let g = 40;
        assert_eq!(
            (f(g + 8), f(g + 9), f(g + 10), f(g + 11), f(g + 14)),
            (0.25, 0.25, 0.5, 0.5, 1.0)
        );
        // Картинка: номер текстуры — битами в `w`; картинка без текстуры пропускается.
        let mut draw = draw;
        draw.quads = vec![
            UiQuad {
                rect: [0.0; 4],
                color: [1.0; 4],
                kind: QuadKind::Image {
                    image: 0,
                    uv: [0.0, 0.25, 0.5, 1.0],
                    radius: 2.0,
                },
            };
            2
        ];
        draw.quads[1].kind = QuadKind::Image {
            image: 1,
            uv: [0.0; 4],
            radius: 0.0,
        };
        let bytes = quad_bytes(&draw, [1.0, 1.0], &[7]);
        assert_eq!(bytes.len(), QUAD_BYTES);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((f(9), f(11), f(12), f(14)), (0.25, 1.0, 2.0, 3.0));
        assert_eq!(f(15).to_bits(), 7);
    }
}
