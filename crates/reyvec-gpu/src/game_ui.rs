//! Проход «интерфейс»: интерфейс игры из `reyvec-ui` (решение 0022) поверх кадра.
//!
//! Процессор отдаёт готовый список прямоугольников и букв в пикселях окна
//! ([`reyvec_frame::paint::UiPaint`], его даёт `UiDraw::paint` у `reyvec-ui`). Здесь он ложится в буфер кадра (80 байт на прямоугольник,
//! `Quad` в `game_ui.slang`) и рисуется командой на слой: шесть вершин на прямоугольник.
//! Слоёв несколько (И.4а: полоска здоровья под меню), у каждого свой атлас букв; атлас
//! загружается, только когда поменялся файл экрана.

use ash::vk;
use reyvec_frame::paint::{QuadKind, UiPaint};
use reyvec_text::GlyphAtlas;

use crate::GpuError;
use crate::bindless::Bindless;
use crate::context::GpuContext;
use crate::graph::{Access, ImageHandle, ImageState, RenderGraph};
use crate::pipeline::{Blend, graphics_pipeline, image_barrier};
use crate::resources::{BufferId, BufferMemory, GpuResources, TextureId, record_texture_upload};
use crate::shaders::ShaderLibrary;

/// Байт на прямоугольник: пять `float4`, как `Quad` в `game_ui.slang`.
pub(crate) const QUAD_BYTES: usize = 112;

/// Что проходу нужно в этом кадре. Готовится в [`GameUiRenderer::prepare`].
pub(crate) struct GameUiData {
    screen: [f32; 2],
    /// Секунды с запуска: для живых фонов (И.6г).
    time: f32,
    /// Слои снизу вверх: где их прямоугольники в буфере кадра, сколько их и атлас.
    layers: Vec<LayerData>,
    /// Экраны в мире, которые перерисовать (И.7).
    world: Vec<WorldData>,
    /// Новые кадры роликов (Вд.2): залить в их текстуры до всех проходов кадра.
    uploads: Vec<Upload>,
}

/// Загрузка кадра ролика в его текстуру командами кадра.
struct Upload {
    image: vk::Image,
    staging: vk::Buffer,
    extent: vk::Extent2D,
    /// Текстура ещё пустая (раскладка UNDEFINED).
    first: bool,
}

/// Текстура потока кадров ролика (Вд.2): одна на ролик, новые кадры того же размера
/// заливаются в неё же.
struct Stream {
    id: TextureId,
    size: [u32; 2],
    /// Ключ кадра, который уже залит (или ждёт заливки в этом кадре).
    key: u64,
    filled: bool,
}

/// Экран интерфейса в мире (И.7) для [`GameUiRenderer::set_world`]: имя (как `ui` у
/// экрана в файле сцены), список рисования под размер `pixels`, атлас букв и его ключ.
pub struct WorldUi<'a> {
    pub name: &'a str,
    pub draw: UiPaint<'a>,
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
    /// Ролики на экране (Вд.2): пока они есть, картинка перерисовывается каждый кадр.
    streams: Vec<u64>,
    bytes: Vec<u8>,
    runs: Vec<Run>,
    /// На экране живой фон: картинка перерисовывается каждый кадр.
    live: bool,
    /// Картинку пора перерисовать.
    dirty: bool,
    /// Картинка уже нарисована хоть раз (лежит в раскладке чтения).
    rendered: bool,
    /// Картинка с уменьшенными копиями (И.7д) и число уровней: её читает 3D, а в
    /// `texture` только рисуется. `None` — видеокарта не умеет уменьшать картинки этого
    /// формата, 3D читает `texture`.
    mips: Option<(TextureId, u32)>,
}

/// Перерисовка экрана в мире в этом кадре.
struct WorldData {
    image: vk::Image,
    view: vk::ImageView,
    extent: vk::Extent2D,
    initial: ImageState,
    layer: LayerData,
    /// Картинка с уменьшенными копиями, число уровней и лежит ли она уже в раскладке
    /// чтения.
    mips: Option<(vk::Image, u32, bool)>,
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
    /// Картинки интерфейса (И.6б) по [`reyvec_frame::paint::UiImage::key`].
    images: std::collections::HashMap<u64, TextureId>,
    /// Живые фоны (И.6г) по [`reyvec_frame::paint::UiShader::key`]. Программы не удаляются до
    /// [`Self::destroy`]: кадр в работе может их рисовать, а правка файла фона добавляет
    /// одну маленькую программу.
    effects: std::collections::HashMap<u64, Effect>,
    /// Экраны в мире (И.7).
    world: Vec<World>,
    /// Текстуры роликов по [`reyvec_frame::paint::UiImage::stream`] (Вд.2).
    streams: std::collections::HashMap<u64, Stream>,
    /// Кадры роликов, которые ждут заливки ближайшим кадром.
    pending: Vec<Upload>,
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
            streams: std::collections::HashMap::new(),
            pending: Vec::new(),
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
        layers: &[(UiPaint<'_>, &GlyphAtlas, u64)],
    ) -> Result<(), GpuError> {
        self.quads.clear();
        self.layers.clear();
        if self.atlases.len() < layers.len() {
            self.atlases.resize_with(layers.len(), || None);
        }
        let mut used = std::collections::HashSet::new();
        let mut streams = std::collections::HashSet::new();
        for (i, (draw, atlas, key)) in layers.iter().enumerate() {
            let (textures, programs) =
                self.layer_parts(ctx, res, *draw, &mut used, &mut streams)?;
            let size = sync_atlas(ctx, res, &mut self.atlases[i], atlas, *key)?;
            let bytes = quad_bytes(*draw, size, &textures);
            if bytes.is_empty() {
                continue;
            }
            self.layers.push(Layer {
                offset: self.quads.len(),
                runs: runs(*draw, &programs),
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
        // Ролики, которых больше нет на экранах (кадры экранов в мире тоже считаются).
        for w in &self.world {
            streams.extend(w.streams.iter().copied());
        }
        self.streams.retain(|key, st| {
            let keep = streams.contains(key);
            if !keep {
                res.destroy_texture(st.id);
            }
            keep
        });
        Ok(())
    }

    /// Текстура кадра ролика: прежняя, если размер тот же, иначе новая. Новый кадр
    /// (другой `key`) встаёт в очередь заливки командами ближайшего кадра.
    fn stream_texture(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        stream: u64,
        img: &reyvec_frame::paint::UiImage,
    ) -> Result<TextureId, GpuError> {
        let [w, h] = img.size;
        let fits = self
            .streams
            .get(&stream)
            .is_some_and(|st| st.size == img.size);
        if !fits {
            if let Some(old) = self.streams.remove(&stream) {
                if let Some(image) = res.texture_image(old.id) {
                    self.pending.retain(|u| u.image != image);
                }
                // Удаление отложенное: кадр в работе ещё может её читать.
                res.destroy_texture(old.id);
            }
            let id = res.create_texture_empty(ctx, w, h, true, "кадр ролика")?;
            self.streams.insert(
                stream,
                Stream {
                    id,
                    size: img.size,
                    key: 0,
                    filled: false,
                },
            );
        }
        let st = self.streams.get_mut(&stream).expect("только что положена");
        if st.key != img.key {
            st.key = img.key;
            // Временный буфер с точками удаляется, когда видеокарта закончит этот кадр.
            let staging = res.create_buffer(
                ctx,
                img.pixels.len() as u64,
                vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::CpuToGpu,
                "кадр ролика",
            )?;
            res.write_buffer(staging, 0, &img.pixels);
            let raw = res.buffer_raw(staging).expect("буфер только что создан");
            res.destroy_buffer(staging);
            let image = res.texture_image(st.id).expect("текстура жива");
            // Кадр, который не успели залить, заменяется новым того же ролика.
            self.pending.retain(|u| u.image != image);
            self.pending.push(Upload {
                image,
                staging: raw,
                extent: vk::Extent2D {
                    width: w,
                    height: h,
                },
                first: !st.filled,
            });
            st.filled = true;
        }
        Ok(st.id)
    }

    /// Картинки и живые фоны списка `draw`: новые загружаются и собираются, прежние
    /// берутся готовыми. Номера текстур картинок и программы фонов по порядку списка;
    /// ключи картинок — в `used`.
    fn layer_parts(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        draw: UiPaint<'_>,
        used: &mut std::collections::HashSet<u64>,
        streams: &mut std::collections::HashSet<u64>,
    ) -> Result<(Vec<u32>, Vec<Option<vk::Pipeline>>), GpuError> {
        let mut textures = Vec::with_capacity(draw.images.len());
        for img in draw.images {
            if let Some(stream) = img.stream {
                streams.insert(stream);
                textures.push(self.stream_texture(ctx, res, stream, img)?.index());
                continue;
            }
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
            textures.push(id.index());
        }
        // Живые фоны: новые собираются (ждёт slangc — только при правке файла).
        let mut programs = Vec::with_capacity(draw.effects.len());
        for fx in draw.effects {
            if !self.effects.contains_key(&fx.key) {
                let shaders = match crate::game_ui_fx::compile(&fx.path, &fx.prelude, &fx.source) {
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
                if let Some((m, _)) = w.mips {
                    res.destroy_texture(m);
                }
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
                    // Уменьшенные копии (И.7д): издалека и под углом мелкий текст не
                    // рябит. Рисуется в одну картинку, 3D читает вторую, с уровнями.
                    let levels = mip_levels([w, h]);
                    let mipped = levels > 1 && can_blit(ctx, self.format);
                    // SAMPLED и у первой: каждая текстура общего списка лежит в нём
                    // как картинка для чтения, без этого проверка Vulkan ругается.
                    let usage = if mipped {
                        vk::ImageUsageFlags::COLOR_ATTACHMENT
                            | vk::ImageUsageFlags::SAMPLED
                            | vk::ImageUsageFlags::TRANSFER_SRC
                    } else {
                        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED
                    };
                    let texture = res.create_texture_format(
                        ctx,
                        w,
                        h,
                        self.format,
                        usage,
                        &format!("экран в мире «{}»", s.name),
                    )?;
                    let mips = if mipped {
                        let made = res.create_texture_format_levels(
                            ctx,
                            [w, h],
                            self.format,
                            vk::ImageUsageFlags::SAMPLED
                                | vk::ImageUsageFlags::TRANSFER_SRC
                                | vk::ImageUsageFlags::TRANSFER_DST,
                            levels,
                            &format!("экран в мире «{}»: копии", s.name),
                        );
                        match made {
                            Ok(m) => Some((m, levels)),
                            Err(e) => {
                                res.destroy_texture(texture);
                                return Err(e);
                            }
                        }
                    } else {
                        None
                    };
                    self.world.push(World {
                        name: s.name.to_owned(),
                        format: self.format,
                        pixels: [w, h],
                        texture,
                        atlas: None,
                        images: Vec::new(),
                        streams: Vec::new(),
                        bytes: Vec::new(),
                        runs: Vec::new(),
                        live: false,
                        dirty: true,
                        rendered: false,
                        mips,
                    });
                    self.world.len() - 1
                }
            };
            let mut used = std::collections::HashSet::new();
            let mut streams = std::collections::HashSet::new();
            let (textures, programs) =
                self.layer_parts(ctx, res, s.draw, &mut used, &mut streams)?;
            let w = &mut self.world[at];
            let size = sync_atlas(ctx, res, &mut w.atlas, s.atlas, s.key)?;
            let bytes = quad_bytes(s.draw, size, &textures);
            w.images = used.into_iter().collect();
            w.live = !s.draw.effects.is_empty() || !streams.is_empty();
            w.streams = streams.into_iter().collect();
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
            .map(|w| (w.name.clone(), w.mips.map_or(w.texture, |(m, _)| m).index()))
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
            // Кадры роликов ждут кадра, в котором интерфейс рисуется.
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
                (a.id.index(), [a.size[0] as f32, a.size[1] as f32])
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
                // С копиями картинка, в которую рисуют, после кадра лежит для копирования.
                initial: match (w.rendered, w.mips) {
                    (false, _) => ImageState::UNDEFINED,
                    (true, None) => Access::Sampled.state(),
                    (true, Some(_)) => Access::TransferSrc.state(),
                },
                layer: LayerData {
                    address: base + offset as vk::DeviceAddress,
                    atlas,
                    atlas_size,
                    runs: w.runs.clone(),
                },
                mips: None,
            });
            let mips = w
                .mips
                .and_then(|(m, levels)| Some((res.texture_image(m)?, levels, w.rendered)));
            world.last_mut().expect("только что положен").mips = mips;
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
                        (a.id.index(), [a.size[0] as f32, a.size[1] as f32])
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
            uploads: std::mem::take(&mut self.pending),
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
        // Кадры роликов — раньше всех проходов, которые их читают (экраны в мире, сцена,
        // интерфейс поверх кадра).
        let uploads = std::mem::take(&mut data.uploads);
        if !uploads.is_empty() {
            graph.add_pass("кадры роликов", &[], move |p| {
                for u in &uploads {
                    // SAFETY: картинка жива (удаление текстур отложено до конца кадров в
                    // работе), временный буфер удаляется после окончания этого кадра.
                    unsafe {
                        record_texture_upload(
                            p.device,
                            p.cmd,
                            u.image,
                            u.staging,
                            [0, 0],
                            u.extent,
                            u.first,
                        );
                    }
                }
            });
        }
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
            if w.mips.is_none() {
                handles.push((target, Access::Sampled));
            }
            let (pipeline, layout, time) = (self.pipeline, bindless.pipeline_layout, data.time);
            let screen = [w.extent.width as f32, w.extent.height as f32];
            let (mips, extent) = (w.mips, w.extent);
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
            if let Some((image, levels, ready)) = mips {
                graph.add_pass(
                    "экран в мире: копии",
                    &[(target, Access::TransferSrc)],
                    move |p| {
                        // SAFETY: граф перевёл нарисованную картинку в раскладку копирования;
                        // картинка с копиями живёт до конца кадра (удаление отложенное), и
                        // её раскладку ведёт только этот проход.
                        unsafe {
                            record_mips(
                                p.device,
                                p.cmd,
                                p.image(target),
                                image,
                                extent,
                                levels,
                                ready,
                            );
                        }
                    },
                );
            }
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

/// Сколько уровней уменьшения у картинки `size`: до 1×1.
fn mip_levels(size: [u32; 2]) -> u32 {
    32 - size[0].max(size[1]).max(1).leading_zeros()
}

/// Умеет ли видеокарта копировать и уменьшать картинки формата `format` с фильтром.
fn can_blit(ctx: &GpuContext, format: vk::Format) -> bool {
    // SAFETY: physical получен из этого экземпляра.
    let features = unsafe {
        ctx.instance()
            .get_physical_device_format_properties(ctx.physical, format)
    }
    .optimal_tiling_features;
    features.contains(
        vk::FormatFeatureFlags::BLIT_SRC
            | vk::FormatFeatureFlags::BLIT_DST
            | vk::FormatFeatureFlags::TRANSFER_SRC
            | vk::FormatFeatureFlags::TRANSFER_DST
            | vk::FormatFeatureFlags::SAMPLED_IMAGE
            | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR,
    )
}

/// Копирует нарисованную картинку экрана `src` (в раскладке копирования) в уровень 0
/// картинки `dst` и уменьшает её по уровням до 1×1; в конце все уровни `dst` — в
/// раскладке чтения для шейдеров. `ready` — `dst` уже лежит в раскладке чтения (её
/// читал прошлый кадр).
///
/// # Safety
///
/// `src` и `dst` — живые картинки размера `extent` (у `dst` — `levels` уровней), `cmd`
/// записывается.
#[allow(clippy::too_many_arguments)]
unsafe fn record_mips(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    src: vk::Image,
    dst: vk::Image,
    extent: vk::Extent2D,
    levels: u32,
    ready: bool,
) {
    use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
    let range = |base: u32, count: u32| {
        vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(base)
            .level_count(count)
            .layer_count(1)
    };
    let layer = |level: u32| {
        vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .mip_level(level)
            .layer_count(1)
    };
    let size = |level: u32| {
        [
            (extent.width >> level).max(1) as i32,
            (extent.height >> level).max(1) as i32,
        ]
    };
    let readers = S::FRAGMENT_SHADER | S::COMPUTE_SHADER;
    let barrier = |b: vk::ImageMemoryBarrier2<'static>| {
        let list = [b];
        let dep = vk::DependencyInfo::default().image_memory_barriers(&list);
        // SAFETY: буфер команд записывается (условие функции).
        unsafe { d.cmd_pipeline_barrier2(cmd, &dep) };
    };
    // Все уровни — под запись; прошлый кадр мог их читать.
    barrier(
        image_barrier(
            dst,
            if ready {
                L::SHADER_READ_ONLY_OPTIMAL
            } else {
                L::UNDEFINED
            },
            L::TRANSFER_DST_OPTIMAL,
            readers,
            A::NONE,
            S::COPY | S::BLIT,
            A::TRANSFER_WRITE,
        )
        .subresource_range(range(0, levels)),
    );
    let full = vk::Extent3D {
        width: extent.width,
        height: extent.height,
        depth: 1,
    };
    let copy = vk::ImageCopy::default()
        .src_subresource(layer(0))
        .dst_subresource(layer(0))
        .extent(full);
    // SAFETY: обе картинки в нужных раскладках (граф и барьер выше).
    unsafe {
        d.cmd_copy_image(
            cmd,
            src,
            L::TRANSFER_SRC_OPTIMAL,
            dst,
            L::TRANSFER_DST_OPTIMAL,
            &[copy],
        );
    }
    for level in 0..levels {
        if level > 0 {
            let [sw, sh] = size(level - 1);
            let [w, h] = size(level);
            let blit = vk::ImageBlit::default()
                .src_subresource(layer(level - 1))
                .src_offsets([vk::Offset3D::default(), vk::Offset3D { x: sw, y: sh, z: 1 }])
                .dst_subresource(layer(level))
                .dst_offsets([vk::Offset3D::default(), vk::Offset3D { x: w, y: h, z: 1 }]);
            // SAFETY: уровень `level - 1` уже под чтение, `level` — под запись.
            unsafe {
                d.cmd_blit_image(
                    cmd,
                    dst,
                    L::TRANSFER_SRC_OPTIMAL,
                    dst,
                    L::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }
        }
        // Готовый уровень — источник для следующего.
        barrier(
            image_barrier(
                dst,
                L::TRANSFER_DST_OPTIMAL,
                L::TRANSFER_SRC_OPTIMAL,
                S::COPY | S::BLIT,
                A::TRANSFER_WRITE,
                S::BLIT,
                A::TRANSFER_READ,
            )
            .subresource_range(range(level, 1)),
        );
    }
    barrier(
        image_barrier(
            dst,
            L::TRANSFER_SRC_OPTIMAL,
            L::SHADER_READ_ONLY_OPTIMAL,
            S::BLIT,
            A::NONE,
            readers,
            A::SHADER_SAMPLED_READ,
        )
        .subresource_range(range(0, levels)),
    );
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
/// [`UiPaint::images`] в общем списке.
pub(crate) fn quad_bytes(draw: UiPaint<'_>, atlas: [f32; 2], textures: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(draw.quads.len() * QUAD_BYTES);
    for q in draw.quads {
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
            // Живой фон: место в блоке 0…1 — в `extra`, как у картинки. Настройки (Эф.1):
            // первые четыре — в `grad`, пятая и шестая — в `params.y` и `params.w`
            // (`fx_numbers` в `include/game_ui_fx.slang`).
            QuadKind::Effect {
                radius, numbers, ..
            } => (
                [0.0, 0.0, 1.0, 1.0],
                [radius, numbers[4], 4.0, numbers[5]],
                [numbers[0], numbers[1], numbers[2], numbers[3]],
            ),
            QuadKind::Image { image, uv, radius } => {
                // Номер текстуры — целым числом в битах `w` (шейдер читает `asuint`).
                let Some(&tex) = textures.get(image as usize) else {
                    continue;
                };
                // `y` = 1 — картинка без сглаживания (настройка импорта `filter: pixel`).
                let pixel = draw.images.get(image as usize).is_some_and(|i| i.pixel);
                (
                    uv,
                    [radius, f32::from(u8::from(pixel)), 3.0, f32::from_bits(tex)],
                    [0.0; 4],
                )
            }
            // Обводка и размытие (ТК.2) — в пикселях атласа, шейдер делит на охват поля.
            // Наклон `{i}` (ТК.3) — в `grad`: у буквы градиента нет.
            // Свой эффект букв (ТК.7б): номер буквы — в `w`, программа своя (`runs`).
            QuadKind::Glyph {
                uv,
                grow,
                soft,
                skew,
                index,
                ..
            } => (
                [
                    uv[0] / atlas[0],
                    uv[1] / atlas[1],
                    uv[2] / atlas[0],
                    uv[3] / atlas[1],
                ],
                [grow, soft, 1.0, index as f32],
                [skew[0], skew[1], 0.0, 0.0],
            ),
        };
        // Цвет живого фона (Эф.1) — его `@color`, прозрачность — блока.
        let color = match q.kind {
            QuadKind::Effect { tint, .. } => [tint[0], tint[1], tint[2], q.color[3]],
            _ => q.color,
        };
        for f in q
            .rect
            .iter()
            .chain(&color)
            .chain(&extra)
            .chain(&params)
            .chain(&end)
            .chain(&q.clip)
            .chain(&q.turn)
        {
            out.extend_from_slice(&f.to_ne_bytes());
        }
    }
    out
}

/// Куски слоя по программам: подряд идущие прямоугольники общей программы — один кусок,
/// живой фон или буква со своим эффектом (ТК.7б) со своей собранной программой — свой
/// (`programs` — по номерам [`UiPaint::effects`]). Живой фон без программы остаётся в общем
/// куске: там он пустой; буква без программы — обычная буква.
fn runs(draw: UiPaint<'_>, programs: &[Option<vk::Pipeline>]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, q) in draw.quads.iter().enumerate() {
        let pipeline = match q.kind {
            QuadKind::Effect { effect, .. }
            | QuadKind::Glyph {
                effect: Some(effect),
                ..
            } => programs.get(effect as usize).copied().flatten(),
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
    use reyvec_ui::{UiDraw, UiQuad};

    /// Уровни уменьшения экрана в мире (И.7д): до 1×1 по длинной стороне.
    #[test]
    fn mip_levels_go_down_to_one_pixel() {
        assert_eq!(mip_levels([1, 1]), 1);
        assert_eq!(mip_levels([2, 1]), 2);
        assert_eq!(mip_levels([540, 1170]), 11);
        assert_eq!(mip_levels([1280, 740]), 11);
        assert_eq!(mip_levels([1024, 1024]), 11);
        assert_eq!(mip_levels([2048, 16]), 12);
    }

    #[test]
    fn quads_pack_like_the_shader() {
        let draw = UiDraw {
            covers: Vec::new(),
            modal_layer: None,
            quads: vec![
                UiQuad {
                    clip: reyvec_ui::NO_CLIP,
                    turn: reyvec_ui::NO_TURN,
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
                    clip: reyvec_ui::NO_CLIP,
                    turn: reyvec_ui::NO_TURN,
                    rect: [0.0; 4],
                    color: [0.2; 4],
                    kind: QuadKind::Shadow {
                        radius: 3.0,
                        blur: 9.0,
                    },
                },
                UiQuad {
                    clip: reyvec_ui::NO_CLIP,
                    turn: reyvec_ui::NO_TURN,
                    rect: [0.0; 4],
                    color: [1.0; 4],
                    kind: QuadKind::Glyph {
                        uv: [64.0, 32.0, 128.0, 64.0],
                        grow: 0.0,
                        soft: 0.0,
                        skew: [0.0; 2],
                        effect: None,
                        index: 0,
                    },
                },
            ],
            targets: Vec::new(),
            solid: Vec::new(),
            viewport: [10.0, 10.0],
            blocks: Vec::new(),
            images: Vec::new(),
            effects: Vec::new(),
            scrolls: Vec::new(),
            follows: Vec::new(),
            fields: Vec::new(),
            caret: None,
        };
        let bytes = quad_bytes(draw.paint(), [256.0, 128.0], &[]);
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
        // Что видно (И.8б) — последним: у блоков вне прокрутки всё окно.
        assert_eq!((f(20), f(23)), (-1.0e9, 1.0e9));
        // Поворот (И.11ж) — после него: без поворота 1, 0, 0, 0.
        assert_eq!((f(24), f(25), f(26), f(27)), (1.0, 0.0, 0.0, 0.0));
        assert_eq!((f(28 + 12), f(28 + 13), f(28 + 14)), (3.0, 9.0, 2.0));
        let g = 56;
        assert_eq!(
            (f(g + 8), f(g + 9), f(g + 10), f(g + 11), f(g + 14)),
            (0.25, 0.25, 0.5, 0.5, 1.0)
        );
        // Картинка: номер текстуры — битами в `w`; картинка без текстуры пропускается.
        let mut draw = draw;
        draw.quads = vec![
            UiQuad {
                clip: reyvec_ui::NO_CLIP,
                turn: reyvec_ui::NO_TURN,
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
        let bytes = quad_bytes(draw.paint(), [1.0, 1.0], &[7]);
        assert_eq!(bytes.len(), QUAD_BYTES);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((f(9), f(11), f(12), f(14)), (0.25, 1.0, 2.0, 3.0));
        assert_eq!(f(15).to_bits(), 7);
        // Картинка с настройкой «без сглаживания» говорит это шейдеру в `y`.
        assert_eq!(f(13), 0.0);
        draw.images = vec![reyvec_ui::image::UiImage::new(1, 1, vec![0; 4]).imported(true, None)];
        let bytes = quad_bytes(draw.paint(), [1.0, 1.0], &[7]);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!(f(13), 1.0);
    }

    /// Живой фон со своей программой — свой кусок слоя; без программы (не собрался) —
    /// в общем куске, где общая программа рисует его пустым.
    #[test]
    fn effects_split_the_layer_into_runs() {
        use vk::Handle;
        let quad = |kind| UiQuad {
            clip: reyvec_ui::NO_CLIP,
            turn: reyvec_ui::NO_TURN,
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
            numbers: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            tint: [0.5, 0.25, 0.125],
        };
        let draw = UiDraw {
            covers: Vec::new(),
            modal_layer: None,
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
        let got = runs(draw.paint(), &[Some(p), None]);
        let run = |first, count, pipeline| Run {
            first,
            count,
            pipeline,
        };
        assert_eq!(got, [run(0, 1, None), run(1, 2, Some(p)), run(3, 2, None)]);
        // Живой фон пакуется с местом 0…1 и видом 4.
        let bytes = quad_bytes(draw.paint(), [1.0, 1.0], &[]);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((f(28 + 10), f(28 + 11), f(28 + 14)), (1.0, 1.0, 4.0));
        // Настройки (Эф.1): четыре в `grad`, пятая и шестая — в `params.y`, `params.w`;
        // цвет эффекта — в `color` с прозрачностью блока.
        let numbers = [f(28 + 16), f(28 + 17), f(28 + 18), f(28 + 19)];
        assert_eq!(numbers, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!((f(28 + 13), f(28 + 15)), (5.0, 6.0));
        assert_eq!((f(28 + 4), f(28 + 6), f(28 + 7)), (0.5, 0.125, 1.0));
    }

    /// Буква со своим эффектом (ТК.7б) идёт программой эффекта, номер буквы — в `w`;
    /// без программы — в общем куске как обычная буква.
    #[test]
    fn letter_effects_use_their_program() {
        use vk::Handle;
        let glyph = |effect, index| UiQuad {
            clip: reyvec_ui::NO_CLIP,
            turn: reyvec_ui::NO_TURN,
            rect: [0.0; 4],
            color: [1.0; 4],
            kind: QuadKind::Glyph {
                uv: [0.0; 4],
                grow: 0.0,
                soft: 0.0,
                skew: [0.0; 2],
                effect,
                index,
            },
        };
        let draw = UiDraw {
            covers: Vec::new(),
            modal_layer: None,
            quads: vec![
                glyph(None, 0),
                glyph(Some(0), 1),
                glyph(Some(0), 2),
                glyph(Some(1), 3),
            ],
            ..UiDraw::default()
        };
        let p = vk::Pipeline::from_raw(9);
        let got = runs(draw.paint(), &[Some(p), None]);
        let run = |first, count, pipeline| Run {
            first,
            count,
            pipeline,
        };
        assert_eq!(got, [run(0, 1, None), run(1, 2, Some(p)), run(3, 1, None)]);
        let bytes = quad_bytes(draw.paint(), [1.0, 1.0], &[]);
        let f = |i: usize| f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        // Вторая буква: вид 1 (буква), номер 2 — в `params.w`.
        assert_eq!((f(2 * 28 + 14), f(2 * 28 + 15)), (1.0, 2.0));
    }
}
