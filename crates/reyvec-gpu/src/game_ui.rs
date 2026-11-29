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
use crate::graph::{Access, ImageHandle, ImageState, RenderGraph};
use crate::pipeline::{Blend, graphics_pipeline};
use crate::resources::{BufferId, BufferMemory, GpuResources, TextureId};
use crate::shaders::ShaderLibrary;

/// Байт на прямоугольник: пять `float4`, как `Quad` в `game_ui.slang`.
pub(crate) const QUAD_BYTES: usize = 80;

/// Что проходу нужно в этом кадре. Готовится в [`GameUiRenderer::prepare`].
pub(crate) struct GameUiData {
    screen: [f32; 2],
    /// Секунды с запуска: для живых фонов (И.6г).
    time: f32,
    /// Слои снизу вверх: где их прямоугольники в буфере кадра, сколько их и атлас.
    layers: Vec<LayerData>,
    /// Экраны в мире, которые перерисовать (И.7).
    world: Vec<WorldData>,
}

/// Экран интерфейса в мире (И.7) для [`GameUiRenderer::set_world`]: имя (как `ui` у
/// экрана в файле сцены), список рисования под размер `pixels`, атлас букв и его ключ.
pub struct WorldUi<'a> {
    pub name: &'a str,
    pub draw: &'a UiDraw,
    pub atlas: &'a GlyphAtlas,
    pub key: u64,
    pub pixels: [u32; 2],
}

/// Экран в мире у видеокарты: своя картинка, атлас, прямоугольники.
struct World {
    name: String,
    format: vk::Format,
    pixels: [u32; 2],
    texture: TextureId,
    atlas: Option<Atlas>,
    /// Ключи картинок интерфейса, которые экран использует.
    images: Vec<u64>,
    bytes: Vec<u8>,
    runs: Vec<Run>,
    /// На экране живой фон: картинка перерисовывается каждый кадр.
    live: bool,
    /// Картинку пора перерисовать.
    dirty: bool,
    /// Картинка уже нарисована хоть раз (лежит в раскладке чтения).
    rendered: bool,
}

/// Перерисовка экрана в мире в этом кадре.
struct WorldData {
    image: vk::Image,
    view: vk::ImageView,
    extent: vk::Extent2D,
    initial: ImageState,
    layer: LayerData,
}

struct LayerData {
    address: vk::DeviceAddress,
    atlas: u32,
    atlas_size: [f32; 2],
    runs: Vec<Run>,
}

/// Подряд идущие прямоугольники слоя с одной программой: `pipeline` — живой фон (И.6г),
/// `None` — общая программа интерфейса. Начало — номер прямоугольника в слое.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    first: u32,
    count: u32,
    pipeline: Option<vk::Pipeline>,
}

/// Слой этого кадра: с какого байта его прямоугольники и какими командами рисовать.
struct Layer {
    offset: usize,
    runs: Vec<Run>,
    /// Номер атласа в `atlases` (пустые слои пропускаются, номера не сдвигаются).
    atlas: usize,
}

/// Живой фон (И.6г): собранная программа или ошибка (тогда блок пустой).
struct Effect {
    shaders: Option<(Vec<u8>, Vec<u8>)>,
    pipeline: Option<vk::Pipeline>,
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
    /// Живые фоны (И.6г) по [`reyvec_ui::image::UiEffect::key`]. Программы не удаляются до
    /// [`Self::destroy`]: кадр в работе может их рисовать, а правка файла фона добавляет
    /// одну маленькую программу.
    effects: std::collections::HashMap<u64, Effect>,
    /// Экраны в мире (И.7).
    world: Vec<World>,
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
            effects: std::collections::HashMap::new(),
            world: Vec::new(),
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
        // Картинки экранов в мире — в формате окна: прежние создаются заново в
        // следующем `set_world`, до того не рисуются.
        for fx in self.effects.values_mut() {
            if let Some(old) = fx.pipeline.take() {
                // SAFETY: условие функции.
                unsafe { ctx.device.destroy_pipeline(old, None) };
            }
            if let Some((vs, fs)) = &fx.shaders {
                fx.pipeline = Some(effect_pipeline(ctx, res, vs, fs, format)?);
            }
        }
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
            let (textures, programs) = self.layer_parts(ctx, res, draw, &mut used)?;
            let size = sync_atlas(ctx, res, &mut self.atlases[i], atlas, *key)?;
            let bytes = quad_bytes(draw, size, &textures);
            if bytes.is_empty() {
                continue;
            }
            self.layers.push(Layer {
                offset: self.quads.len(),
                runs: runs(draw, &programs),
                atlas: i,
            });
            self.quads.extend_from_slice(&bytes);
        }
        // Картинки экранов в мире тоже нужны.
        for w in &self.world {
            used.extend(w.images.iter().copied());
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

    /// Картинки и живые фоны списка `draw`: новые загружаются и собираются, прежние
    /// берутся готовыми. Номера текстур картинок и программы фонов по порядку списка;
    /// ключи картинок — в `used`.
    fn layer_parts(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        draw: &UiDraw,
        used: &mut std::collections::HashSet<u64>,
    ) -> Result<(Vec<u32>, Vec<Option<vk::Pipeline>>), GpuError> {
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
        // Живые фоны: новые собираются (ждёт slangc — только при правке файла).
        let mut programs = Vec::with_capacity(draw.effects.len());
        for fx in &draw.effects {
            if !self.effects.contains_key(&fx.key) {
                let shaders = match crate::game_ui_fx::compile(&fx.path, &fx.source) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        tracing::warn!("интерфейс: живой фон {} не собран: {e}", fx.path);
                        None
                    }
                };
                let pipeline = match &shaders {
                    Some((vs, fs)) => match effect_pipeline(ctx, res, vs, fs, self.format) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            tracing::warn!("интерфейс: живой фон {}: {e}", fx.path);
                            None
                        }
                    },
                    None => None,
                };
                self.effects.insert(fx.key, Effect { shaders, pipeline });
            }
            programs.push(self.effects.get(&fx.key).and_then(|e| e.pipeline));
        }
        Ok((textures, programs))
    }

    /// Экраны интерфейса в мире (И.7): каждый рисуется в свою картинку `pixels`, которую
    /// 3D кладёт на экран в сцене. Картинка перерисовывается, только когда список
    /// поменялся (или на нём живой фон). Экранов, которых нет в списке, больше нет.
    pub fn set_world(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        screens: &[WorldUi<'_>],
    ) -> Result<(), GpuError> {
        // Ушедшие экраны: картинку может читать кадр в работе, удаление отложенное.
        self.world.retain(|w| {
            let keep = w.format == self.format
                && screens
                    .iter()
                    .any(|s| s.name == w.name && s.pixels == w.pixels);
            if !keep {
                res.destroy_texture(w.texture);
                if let Some(a) = &w.atlas {
                    res.destroy_texture(a.id);
                }
            }
            keep
        });
        for s in screens {
            let at = match self.world.iter().position(|w| w.name == s.name) {
                Some(at) => at,
                None => {
                    let [w, h] = s.pixels.map(|p| p.max(1));
                    let texture = res.create_texture_format(
                        ctx,
                        w,
                        h,
                        self.format,
                        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                        &format!("экран в мире «{}»", s.name),
                    )?;
                    self.world.push(World {
                        name: s.name.to_owned(),
                        format: self.format,
                        pixels: [w, h],
                        texture,
                        atlas: None,
                        images: Vec::new(),
                        bytes: Vec::new(),
                        runs: Vec::new(),
                        live: false,
                        dirty: true,
                        rendered: false,
                    });
                    self.world.len() - 1
                }
            };
            let mut used = std::collections::HashSet::new();
            let (textures, programs) = self.layer_parts(ctx, res, s.draw, &mut used)?;
            let w = &mut self.world[at];
            let size = sync_atlas(ctx, res, &mut w.atlas, s.atlas, s.key)?;
            let bytes = quad_bytes(s.draw, size, &textures);
            w.images = used.into_iter().collect();
            w.live = !s.draw.effects.is_empty();
            if bytes != w.bytes || w.live {
                w.bytes = bytes;
                w.runs = runs(s.draw, &programs);
                w.dirty = true;
            }
        }
        Ok(())
    }

    /// Номера картинок экранов в мире в общем списке текстур по именам экранов: их 3D
    /// ставит в материалы экранов сцены.
    /// Нарисованные или те, что нарисуются в следующем кадре до сцены
    /// ([`Self::add_world_passes`]).
    pub fn world_textures(&self) -> Vec<(String, u32)> {
        self.world
            .iter()
            .filter(|w| (w.rendered || w.dirty) && w.format == self.format)
            .map(|w| (w.name.clone(), w.texture.0))
            .collect()
    }

    /// Пишет прямоугольники в буфер кадра `slot`. `None`, если рисовать нечего.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
        time: f32,
    ) -> Result<Option<GameUiData>, GpuError> {
        let redraw: Vec<usize> = (0..self.world.len())
            .filter(|&i| {
                let w = &self.world[i];
                w.dirty && w.format == self.format
            })
            .collect();
        if self.quads.is_empty() && redraw.is_empty() {
            return Ok(None);
        }
        let world_bytes: usize = redraw.iter().map(|&i| self.world[i].bytes.len()).sum();
        let bytes = self.quads.len() + world_bytes;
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
        let mut offset = self.quads.len();
        let mut world = Vec::with_capacity(redraw.len());
        for i in redraw {
            let w = &mut self.world[i];
            res.write_buffer(buffer, offset, &w.bytes);
            let (atlas, atlas_size) = w.atlas.as_ref().map_or((0, [1.0, 1.0]), |a| {
                (a.id.0, [a.size[0] as f32, a.size[1] as f32])
            });
            let (Some(image), Some(view)) =
                (res.texture_image(w.texture), res.texture_view(w.texture))
            else {
                continue;
            };
            world.push(WorldData {
                image,
                view,
                extent: vk::Extent2D {
                    width: w.pixels[0],
                    height: w.pixels[1],
                },
                initial: if w.rendered {
                    Access::Sampled.state()
                } else {
                    ImageState::UNDEFINED
                },
                layer: LayerData {
                    address: base + offset as vk::DeviceAddress,
                    atlas,
                    atlas_size,
                    runs: w.runs.clone(),
                },
            });
            offset += w.bytes.len();
            w.dirty = w.live;
            w.rendered = true;
        }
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
                    atlas,
                    atlas_size,
                    runs: l.runs.clone(),
                }
            })
            .collect();
        Ok(Some(GameUiData {
            screen: [extent.width as f32, extent.height as f32],
            time,
            layers,
            world,
        }))
    }

    /// Добавляет проходы «экран в мире» (И.7): каждый перерисованный экран — в свою
    /// картинку, потом все они готовятся к чтению шейдерами 3D. Звать до проходов сцены.
    pub fn add_world_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        data: &mut GameUiData,
    ) {
        let mut handles = Vec::new();
        for w in std::mem::take(&mut data.world) {
            let target = graph.import(
                "экран в мире",
                w.image,
                w.view,
                w.extent,
                self.format,
                w.initial,
                None,
            );
            handles.push((target, Access::Sampled));
            let (pipeline, layout, time) = (self.pipeline, bindless.pipeline_layout, data.time);
            let screen = [w.extent.width as f32, w.extent.height as f32];
            graph.add_pass(
                "экран в мире",
                &[(target, Access::ColorAttachment)],
                move |p| {
                    // SAFETY: как у прохода «интерфейс».
                    unsafe {
                        record_layers(
                            p,
                            target,
                            bindless,
                            pipeline,
                            layout,
                            std::slice::from_ref(&w.layer),
                            screen,
                            time,
                            Some([0.0, 0.0, 0.0, 1.0]),
                        );
                    }
                },
            );
        }
        if !handles.is_empty() {
            // Пустой проход: перед ним граф переводит картинки в раскладку чтения.
            graph.add_pass("экраны в мире: к чтению", &handles, |_| {});
        }
    }

    /// Добавляет проход «интерфейс»: рисует поверх `target` (содержимое сохраняется).
    pub fn add_pass<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        data: GameUiData,
        target: ImageHandle,
    ) {
        if data.layers.is_empty() {
            return;
        }
        let layout = bindless.pipeline_layout;
        let pipeline = self.pipeline;
        graph.add_pass(
            "интерфейс",
            &[(target, Access::ColorAttachment)],
            move |p| {
                // SAFETY: буфер кадра удаляется только после окончания кадра; граф перевёл
                // цель в раскладку рисования; конвейер жив, пока кадр рисуется.
                unsafe {
                    record_layers(
                        p,
                        target,
                        bindless,
                        pipeline,
                        layout,
                        &data.layers,
                        data.screen,
                        data.time,
                        None,
                    );
                }
            },
        );
    }

    /// Уничтожает конвейер. Атлас и буферы уходят вместе с [`GpuResources`].
    pub fn destroy(self, ctx: &GpuContext) {
        // SAFETY: вызывается, когда видеокарта простаивает.
        unsafe { ctx.device.destroy_pipeline(self.pipeline, None) };
        for fx in self.effects.values() {
            if let Some(p) = fx.pipeline {
                // SAFETY: то же.
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
        }
    }
}

/// Рисует слои `layers` в `target`. `clear` — сначала залить цветом, `None` — рисовать
/// поверх.
///
/// # Safety
/// Буфер кадра и конвейеры живы, пока кадр рисуется; граф перевёл цель в раскладку
/// рисования.
#[allow(clippy::too_many_arguments)]
unsafe fn record_layers(
    p: &crate::graph::PassContext,
    target: ImageHandle,
    bindless: &Bindless,
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    layers: &[LayerData],
    screen: [f32; 2],
    time: f32,
    clear: Option<[f32; 4]>,
) {
    let (d, cmd) = (p.device, p.cmd);
    let extent = p.extent(target);
    // SAFETY: условие функции.
    unsafe {
        let (load, value) = match clear {
            Some(c) => (
                vk::AttachmentLoadOp::CLEAR,
                vk::ClearValue {
                    color: vk::ClearColorValue { float32: c },
                },
            ),
            None => (vk::AttachmentLoadOp::LOAD, vk::ClearValue::default()),
        };
        let attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(p.view(target))
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(load)
            .clear_value(value)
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
        // Слой — свои команды: свой кусок буфера и свой атлас букв. Живой фон рисует
        // своя программа, поэтому слой делится на куски по программам.
        let mut bound = pipeline;
        for l in layers {
            let push = push_constants(l, screen, time);
            d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
            for r in &l.runs {
                let want = r.pipeline.unwrap_or(pipeline);
                if want != bound {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, want);
                    bound = want;
                }
                d.cmd_draw(cmd, 6, r.count, 0, r.first);
            }
        }
        d.cmd_end_rendering(cmd);
    }
}

/// Атлас букв слоя: загружает новый, если `key` поменялся. Размер атласа в пикселях
/// (`[1, 1]`, если его нет).
fn sync_atlas(
    ctx: &GpuContext,
    res: &mut GpuResources,
    slot: &mut Option<Atlas>,
    atlas: &GlyphAtlas,
    key: u64,
) -> Result<[f32; 2], GpuError> {
    let (aw, ah) = atlas.size();
    if slot.as_ref().is_none_or(|a| a.key != key) && aw > 0 && ah > 0 {
        let id =
            res.create_texture_rgba8(ctx, aw, ah, atlas.pixels(), false, "атлас букв интерфейса")?;
        // Старый атлас может читать кадр в работе: удаление отложенное.
        if let Some(old) = slot.replace(Atlas {
            id,
            size: [aw, ah],
            key,
        }) {
            res.destroy_texture(old.id);
        }
    }
    Ok(slot
        .as_ref()
        .map_or([1.0, 1.0], |a| [a.size[0] as f32, a.size[1] as f32]))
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
            // Живой фон: место в блоке 0…1 — в `extra`, как у картинки.
            QuadKind::Effect { radius, .. } => {
                ([0.0, 0.0, 1.0, 1.0], [radius, 0.0, 4.0, 0.0], [0.0; 4])
            }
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

/// Куски слоя по программам: подряд идущие прямоугольники общей программы — один кусок,
/// живой фон со своей собранной программой — свой (`programs` — по номерам
/// [`UiDraw::effects`]). Живой фон без программы остаётся в общем куске: там он пустой.
fn runs(draw: &UiDraw, programs: &[Option<vk::Pipeline>]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, q) in draw.quads.iter().enumerate() {
        let pipeline = match q.kind {
            QuadKind::Effect { effect, .. } => programs.get(effect as usize).copied().flatten(),
            _ => None,
        };
        match out.last_mut() {
            Some(r) if r.pipeline == pipeline => r.count += 1,
            _ => out.push(Run {
                first: i as u32,
                count: 1,
                pipeline,
            }),
        }
    }
    out
}

/// Программа живого фона: общий вершинный шейдер и свой пиксельный, смешивание как у
/// интерфейса.
fn effect_pipeline(
    ctx: &GpuContext,
    res: &GpuResources,
    vs: &[u8],
    fs: &[u8],
    format: vk::Format,
) -> Result<vk::Pipeline, GpuError> {
    graphics_pipeline(
        &ctx.device,
        res.bindless.pipeline_layout,
        vs,
        fs,
        format,
        Blend::Premultiplied,
        vk::SampleCountFlags::TYPE_1,
    )
}

/// Push-константы, как `Push` в `include/game_ui_common.slang`.
fn push_constants(data: &LayerData, screen: [f32; 2], time: f32) -> [u8; 36] {
    let mut out = [0u8; 36];
    out[0..8].copy_from_slice(&data.address.to_ne_bytes());
    out[8..12].copy_from_slice(&screen[0].to_ne_bytes());
    out[12..16].copy_from_slice(&screen[1].to_ne_bytes());
    out[16..20].copy_from_slice(&data.atlas.to_ne_bytes());
    out[20..24].copy_from_slice(&reyvec_text::RANGE.to_ne_bytes());
    out[24..28].copy_from_slice(&data.atlas_size[0].to_ne_bytes());
    out[28..32].copy_from_slice(&data.atlas_size[1].to_ne_bytes());
    out[32..36].copy_from_slice(&time.to_ne_bytes());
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
            effects: Vec::new(),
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

    /// Живой фон со своей программой — свой кусок слоя; без программы (не собрался) —
    /// в общем куске, где общая программа рисует его пустым.
    #[test]
    fn effects_split_the_layer_into_runs() {
        use vk::Handle;
        let quad = |kind| UiQuad {
            rect: [0.0; 4],
            color: [1.0; 4],
            kind,
        };
        let block = QuadKind::Shadow {
            radius: 0.0,
            blur: 1.0,
        };
        let fx = |effect| QuadKind::Effect {
            effect,
            radius: 0.0,
        };
        let draw = UiDraw {
            quads: vec![
                quad(block),
                quad(fx(0)),
                quad(fx(0)),
                quad(fx(1)),
                quad(block),
            ],
            ..UiDraw::default()
        };
        let p = vk::Pipeline::from_raw(7);
        let got = runs(&draw, &[Some(p), None]);
        let run = |first, count, pipeline| Run {
            first,
            count,
            pipeline,
        };
        assert_eq!(got, [run(0, 1, None), run(1, 2, Some(p)), run(3, 2, None)]);
        // Живой фон пакуется с местом 0…1 и видом 4.
        let bytes = quad_bytes(&draw, [1.0, 1.0], &[]);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((f(20 + 10), f(20 + 11), f(20 + 14)), (1.0, 1.0, 4.0));
    }
}
