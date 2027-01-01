//! Буферы и текстуры в памяти видеокарты, загрузка данных и отложенное удаление.
//!
//! Видеокарта отстаёт от процессора на 1–2 кадра. Поэтому ресурс, который больше
//! не нужен, нельзя уничтожить сразу: прошлый кадр ещё может его читать. Такой ресурс
//! кладётся в очередь удаления и уничтожается, когда все кадры, где он мог быть
//! использован, закончены.

use std::collections::VecDeque;

use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};

use crate::bindless::Bindless;
use crate::context::GpuContext;
use crate::pipeline::{color_range, full_range, image_barrier};
use crate::{GpuError, VkResultExt};

/// Номерок текстуры: место в таблице и поколение этого места (шаг Ар.2, `ARCHITECTURE.md`).
/// Место — это же номер в общем списке текстур, по которому шейдер её читает
/// ([`Self::index`]). Поколение растёт при каждом удалении: старый номерок удалённой
/// текстуры больше ничего не находит, даже когда её место занято новой.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId {
    index: u32,
    generation: u32,
}

impl TextureId {
    /// Номер в общем списке текстур (bindless): его читают шейдеры.
    pub fn index(self) -> u32 {
        self.index
    }
}

/// Номерок буфера: место в таблице и поколение места, как у [`TextureId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BufferId {
    index: u32,
    generation: u32,
}

impl BufferId {
    /// Номерок, которому не соответствует ни один буфер (заготовка до создания).
    pub const NONE: BufferId = BufferId {
        index: u32::MAX,
        generation: u32::MAX,
    };
}

/// Где живёт буфер.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferMemory {
    /// Только видеокарта: самый быстрый вариант, данные загружаются через [`GpuResources::upload_buffer`].
    GpuOnly,
    /// Процессор пишет напрямую, видеокарта читает. Для данных, которые меняются каждый кадр.
    CpuToGpu,
    /// Видеокарта пишет, процессор читает (снимки кадра, результаты замеров).
    GpuToCpu,
}

pub(crate) struct Buffer {
    pub raw: vk::Buffer,
    pub allocation: Option<Allocation>,
    pub size: u64,
    pub address: vk::DeviceAddress,
}

pub(crate) struct Texture {
    pub image: vk::Image,
    pub view: vk::ImageView,
    pub allocation: Option<Allocation>,
}

enum Garbage {
    Buffer(Buffer, u32),
    Texture(Texture, u32),
}

/// Очередь отложенного удаления: элемент, положенный в кадре `n`, отдаётся,
/// когда закончен кадр `n` (видеокарта уже не может его читать).
pub(crate) struct DeletionQueue<T> {
    items: VecDeque<(u64, T)>,
}

impl<T> DeletionQueue<T> {
    pub fn new() -> Self {
        Self {
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, frame: u64, item: T) {
        self.items.push_back((frame, item));
    }

    /// Забирает всё, что положено в кадрах не позже `completed`.
    pub fn drain_completed(&mut self, completed: u64) -> Vec<T> {
        let mut out = Vec::new();
        while self.items.front().is_some_and(|(f, _)| *f <= completed) {
            out.push(self.items.pop_front().expect("проверено выше").1);
        }
        out
    }

    pub fn drain_all(&mut self) -> Vec<T> {
        self.items.drain(..).map(|(_, t)| t).collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// Таблица с переиспользованием мест и поколениями (шаг Ар.2). Место возвращается в
/// оборот только после настоящего удаления ресурса; поколение места растёт, как только
/// ресурс из него забрали, поэтому старый номерок не найдёт ни уходящий, ни новый ресурс.
struct Slots<T> {
    items: Vec<Option<T>>,
    generations: Vec<u32>,
    free: Vec<u32>,
}

impl<T> Slots<T> {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            generations: Vec::new(),
            free: Vec::new(),
        }
    }

    /// Кладёт ресурс; место и его поколение.
    fn insert(&mut self, value: T) -> (u32, u32) {
        match self.free.pop() {
            Some(i) => {
                self.items[i as usize] = Some(value);
                (i, self.generations[i as usize])
            }
            None => {
                self.items.push(Some(value));
                self.generations.push(0);
                ((self.items.len() - 1) as u32, 0)
            }
        }
    }

    fn live(&self, i: u32, generation: u32) -> bool {
        self.generations.get(i as usize) == Some(&generation)
    }

    fn get(&self, i: u32, generation: u32) -> Option<&T> {
        if !self.live(i, generation) {
            return None;
        }
        self.items.get(i as usize).and_then(Option::as_ref)
    }

    fn get_mut(&mut self, i: u32, generation: u32) -> Option<&mut T> {
        if !self.live(i, generation) {
            return None;
        }
        self.items.get_mut(i as usize).and_then(Option::as_mut)
    }

    /// Забирает ресурс и сразу делает все номерки этого места устаревшими.
    fn take(&mut self, i: u32, generation: u32) -> Option<T> {
        if !self.live(i, generation) {
            return None;
        }
        let value = self.items.get_mut(i as usize).and_then(Option::take)?;
        self.generations[i as usize] = generation.wrapping_add(1);
        Some(value)
    }

    fn release(&mut self, i: u32) {
        self.free.push(i);
    }

    fn drain(&mut self) -> Vec<T> {
        self.free.clear();
        self.generations.clear();
        self.items.drain(..).flatten().collect()
    }
}

/// Все буферы и текстуры движка плюс общий список текстур для шейдеров (bindless).
pub(crate) struct GpuResources {
    pub bindless: Bindless,
    buffers: Slots<Buffer>,
    textures: Slots<Texture>,
    deletion: DeletionQueue<Garbage>,
    /// Номер текущего кадра: всё, что удалено сейчас, ждёт окончания этого кадра.
    frame: u64,
    upload_pool: vk::CommandPool,
    upload_fence: vk::Fence,
    /// Слои запечённого поля (7.10е): живут, пока живут ресурсы.
    field_volumes: Vec<Texture>,
}

impl GpuResources {
    pub fn new(ctx: &GpuContext) -> Result<Self, GpuError> {
        let bindless = Bindless::new(ctx)?;
        let d = &ctx.device;
        // SAFETY: простые объекты устройства; уничтожаются в destroy().
        let (upload_pool, upload_fence) = unsafe {
            let pool = d
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::TRANSIENT)
                        .queue_family_index(ctx.queue_family),
                    None,
                )
                .ctx("пул команд загрузки");
            let pool = match pool {
                Ok(p) => p,
                Err(e) => {
                    bindless.destroy(ctx);
                    return Err(e);
                }
            };
            match d.create_fence(&vk::FenceCreateInfo::default(), None) {
                Ok(f) => (pool, f),
                Err(e) => {
                    d.destroy_command_pool(pool, None);
                    bindless.destroy(ctx);
                    return Err(GpuError::Vulkan {
                        what: "забор загрузки",
                        result: e,
                    });
                }
            }
        };
        Ok(Self {
            bindless,
            buffers: Slots::new(),
            textures: Slots::new(),
            deletion: DeletionQueue::new(),
            frame: 0,
            upload_pool,
            upload_fence,
            field_volumes: Vec::new(),
        })
    }

    /// Начало кадра `frame`. `completed`: последний кадр, который видеокарта точно закончила.
    pub fn begin_frame(&mut self, ctx: &GpuContext, frame: u64, completed: Option<u64>) {
        self.frame = frame;
        if let Some(done) = completed {
            for g in self.deletion.drain_completed(done) {
                self.free_garbage(ctx, g);
            }
        }
    }

    /// Сколько ресурсов ждёт удаления (для счётчиков и тестов).
    #[allow(dead_code)]
    pub fn pending_deletions(&self) -> usize {
        self.deletion.len()
    }

    pub fn create_buffer(
        &mut self,
        ctx: &GpuContext,
        size: u64,
        usage: vk::BufferUsageFlags,
        memory: BufferMemory,
        name: &str,
    ) -> Result<BufferId, GpuError> {
        let buffer = create_buffer(ctx, size, usage, memory, name)?;
        let (index, generation) = self.buffers.insert(buffer);
        Ok(BufferId { index, generation })
    }

    /// Адрес буфера в памяти видеокарты: шейдер читает буфер по этому адресу.
    pub fn buffer_address(&self, id: BufferId) -> vk::DeviceAddress {
        self.buffers
            .get(id.index, id.generation)
            .map_or(0, |b| b.address)
    }

    /// Пишет байты в буфер [`BufferMemory::CpuToGpu`] со смещением `offset`.
    pub fn write_buffer(&mut self, id: BufferId, offset: usize, bytes: &[u8]) {
        let Some(buffer) = self.buffers.get_mut(id.index, id.generation) else {
            return;
        };
        let Some(slice) = buffer
            .allocation
            .as_mut()
            .and_then(Allocation::mapped_slice_mut)
        else {
            tracing::error!("буфер {id:?} не доступен процессору для записи");
            return;
        };
        let end = (offset + bytes.len()).min(slice.len());
        if end > offset {
            slice[offset..end].copy_from_slice(&bytes[..end - offset]);
        }
    }

    /// То же для слов: пишет их прямо в отображённую память, без промежуточного списка
    /// байт (у сцены «3D» на тысячу предметов это пол-миллиона слов каждый кадр, 8.8б).
    pub fn write_words(&mut self, id: BufferId, offset: usize, words: &[u32]) {
        let Some(buffer) = self.buffers.get_mut(id.index, id.generation) else {
            return;
        };
        let Some(slice) = buffer
            .allocation
            .as_mut()
            .and_then(Allocation::mapped_slice_mut)
        else {
            tracing::error!("буфер {id:?} не доступен процессору для записи");
            return;
        };
        let Some(tail) = slice.get_mut(offset..) else {
            return;
        };
        for (out, w) in tail.chunks_exact_mut(4).zip(words) {
            out.copy_from_slice(&w.to_ne_bytes());
        }
    }

    /// Читает первые `len` байт буфера, доступного процессору ([`BufferMemory::GpuToCpu`]).
    /// Видеокарта должна закончить запись в него (кадр с записью закончен).
    pub fn read_buffer(&self, id: BufferId, len: usize) -> Option<Vec<u8>> {
        let buffer = self.buffers.get(id.index, id.generation)?;
        // gpu-allocator всегда даёт такой памяти HOST_COHERENT: записи видеокарты видны
        // процессору после ожидания забора, без vkInvalidateMappedMemoryRanges.
        let slice = buffer.allocation.as_ref()?.mapped_slice()?;
        let bytes = &slice[..len.min(slice.len())];
        Some(bytes.to_vec())
    }

    /// Загружает данные в буфер [`BufferMemory::GpuOnly`] через временный буфер.
    #[allow(dead_code)]
    pub fn upload_buffer(
        &mut self,
        ctx: &GpuContext,
        id: BufferId,
        bytes: &[u8],
    ) -> Result<(), GpuError> {
        self.upload_buffer_at(ctx, id, 0, bytes)
    }

    /// Копирует первые `size` байт буфера `src` в начало `dst` и ждёт окончания.
    /// Для загрузки сцены, а не каждый кадр.
    pub fn copy_buffer(
        &mut self,
        ctx: &GpuContext,
        src: BufferId,
        dst: BufferId,
        size: u64,
    ) -> Result<(), GpuError> {
        let (Some(src), Some(dst)) = (self.buffer_raw(src), self.buffer_raw(dst)) else {
            return Ok(());
        };
        self.immediate(ctx, |d, cmd| {
            let region = [vk::BufferCopy::default().size(size)];
            // SAFETY: оба буфера живы до конца немедленной отправки.
            unsafe { d.cmd_copy_buffer(cmd, src, dst, &region) };
        })
    }

    /// Загружает данные в буфер [`BufferMemory::GpuOnly`] с байта `offset` через
    /// временный буфер и ждёт окончания.
    pub fn upload_buffer_at(
        &mut self,
        ctx: &GpuContext,
        id: BufferId,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), GpuError> {
        let Some((dst, size)) = self
            .buffers
            .get(id.index, id.generation)
            .map(|b| (b.raw, b.size))
        else {
            return Ok(());
        };
        if offset + bytes.len() as u64 > size {
            return Err(GpuError::Memory(format!(
                "в буфер на {size} байт не помещается {} байт с {offset}",
                bytes.len()
            )));
        }
        let staging = self.staging(ctx, bytes)?;
        let size = bytes.len() as u64;
        let result = self.immediate(ctx, |d, cmd| {
            let region = [vk::BufferCopy::default().dst_offset(offset).size(size)];
            // SAFETY: оба буфера живы до конца немедленной отправки.
            unsafe { d.cmd_copy_buffer(cmd, staging.raw, dst, &region) };
        });
        destroy_buffer(ctx, staging);
        result
    }

    /// Создаёт текстуру RGBA8 и загружает в неё пиксели. `srgb`: цвета в пространстве
    /// экрана (обычные картинки), иначе линейные данные (маски, нормали).
    /// Ждёт окончания загрузки, поэтому подходит для загрузки при старте, а не каждый кадр.
    pub fn create_texture_rgba8(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        pixels: &[u8],
        srgb: bool,
        name: &str,
    ) -> Result<TextureId, GpuError> {
        assert_eq!(
            pixels.len(),
            (width * height * 4) as usize,
            "размер пикселей"
        );
        let id = self.create_texture_empty(ctx, width, height, srgb, name)?;
        if let Err(e) = self.upload_texture_bytes(ctx, id, vk::Extent2D { width, height }, pixels) {
            self.destroy_texture(id);
            return Err(e);
        }
        Ok(id)
    }

    /// Создаёт текстуру RGBA8 с уровнями уменьшения (mip, 8.14б2) и загружает их:
    /// `levels[k]` — точки уровня `k` размером `max(width >> k, 1)` × `max(height >> k, 1)`.
    /// Ждёт окончания загрузки (для загрузки сцены, не каждый кадр).
    pub fn create_texture_levels(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        levels: &[Vec<u8>],
        srgb: bool,
        name: &str,
    ) -> Result<TextureId, GpuError> {
        let format = if srgb {
            vk::Format::R8G8B8A8_SRGB
        } else {
            vk::Format::R8G8B8A8_UNORM
        };
        let levels: Vec<&[u8]> = levels.iter().map(Vec::as_slice).collect();
        self.create_texture_levels_format(ctx, [width, height], format, &levels, name)
    }

    /// Текстура формата `format` с уровнями уменьшения, в том числе сжатая блоками 4 × 4
    /// (BC4, BC7): `levels[k]` — плотные байты уровня `k` (у сжатой — блоки строками,
    /// край дополнен до целого блока). Ждёт окончания загрузки.
    pub fn create_texture_levels_format(
        &mut self,
        ctx: &GpuContext,
        [width, height]: [u32; 2],
        format: vk::Format,
        levels: &[&[u8]],
        name: &str,
    ) -> Result<TextureId, GpuError> {
        let mut extents = Vec::with_capacity(levels.len());
        let mut bytes = Vec::new();
        for (k, level) in levels.iter().enumerate() {
            let extent = vk::Extent2D {
                width: (width >> k).max(1),
                height: (height >> k).max(1),
            };
            let want = level_bytes(format, extent).ok_or_else(|| {
                GpuError::Memory(format!("текстура «{name}»: формат {format:?} не знаю"))
            })?;
            if level.len() != want {
                return Err(GpuError::Memory(format!(
                    "текстура «{name}»: у уровня {k} {} байт вместо {want}",
                    level.len()
                )));
            }
            // Начало каждого уровня кратно 16: так требует копирование (4 байта и
            // размер блока сжатой картинки).
            bytes.resize(bytes.len().next_multiple_of(16), 0);
            extents.push((bytes.len() as u64, extent));
            bytes.extend_from_slice(level);
        }
        if extents.is_empty() {
            return Err(GpuError::Memory(format!("текстура «{name}» без точек")));
        }
        let texture = create_image(
            ctx,
            vk::Extent3D {
                width,
                height,
                depth: 1,
            },
            format,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            vk::SampleCountFlags::TYPE_1,
            extents.len() as u32,
            name,
        )?;
        let image = texture.image;
        let staging = match self.staging(ctx, &bytes) {
            Ok(s) => s,
            Err(e) => {
                destroy_texture(ctx, texture);
                return Err(e);
            }
        };
        let result = self.immediate(ctx, |d, cmd| {
            // SAFETY: картинка и временный буфер живы до конца немедленной отправки.
            unsafe { record_texture_levels_upload(d, cmd, image, staging.raw, &extents) };
        });
        destroy_buffer(ctx, staging);
        if let Err(e) = result {
            destroy_texture(ctx, texture);
            return Err(e);
        }
        let view = texture.view;
        let (slot, generation) = self.textures.insert(texture);
        if slot >= crate::graph::FIRST_TRANSIENT_SLOT {
            let t = self
                .textures
                .take(slot, generation)
                .expect("только что вставлена");
            self.textures.release(slot);
            destroy_texture(ctx, t);
            return Err(GpuError::Memory(format!(
                "текстур больше {}",
                crate::graph::FIRST_TRANSIENT_SLOT
            )));
        }
        self.bindless.write_texture(ctx, slot, view);
        Ok(TextureId {
            index: slot,
            generation,
        })
    }

    /// Загружает в только что созданную пустую текстуру `id` (раскладка UNDEFINED)
    /// плотные строки байтов `bytes` любого формата и ждёт окончания. После этого
    /// текстуру читают шейдеры (пиксельные и вычислительные). Для загрузки при старте и
    /// при создании поля слоя (7.18б), не каждый кадр.
    pub fn upload_texture_bytes(
        &mut self,
        ctx: &GpuContext,
        id: TextureId,
        extent: vk::Extent2D,
        bytes: &[u8],
    ) -> Result<(), GpuError> {
        let image = self
            .texture_image(id)
            .ok_or_else(|| GpuError::Memory(format!("текстуры {id:?} нет")))?;
        let staging = self.staging(ctx, bytes)?;
        let result = self.immediate(ctx, |d, cmd| {
            // SAFETY: картинка и временный буфер живы до конца немедленной отправки.
            unsafe { record_texture_upload(d, cmd, image, staging.raw, [0, 0], extent, true) };
        });
        destroy_buffer(ctx, staging);
        result
    }

    /// Создаёт текстуру RGBA8 без содержимого (раскладка UNDEFINED) и сразу кладёт её в
    /// общий список текстур. Содержимое загружается командами кадра
    /// ([`record_texture_upload`]).
    pub fn create_texture_empty(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        srgb: bool,
        name: &str,
    ) -> Result<TextureId, GpuError> {
        let format = if srgb {
            vk::Format::R8G8B8A8_SRGB
        } else {
            vk::Format::R8G8B8A8_UNORM
        };
        self.create_texture_format(
            ctx,
            width,
            height,
            format,
            vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
            name,
        )
    }

    /// Создаёт текстуру формата `format` без содержимого (раскладка UNDEFINED) в
    /// постоянной ячейке общего списка текстур (7.18б: поле слоя R16G16_SFLOAT). Формат
    /// должен уметь то, что от него ждут шейдеры (линейную фильтрацию для поля слоя
    /// Vulkan гарантирует у R16G16_SFLOAT).
    pub fn create_texture_format(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        name: &str,
    ) -> Result<TextureId, GpuError> {
        self.create_texture_format_levels(ctx, [width, height], format, usage, 1, name)
    }

    /// То же, что [`Self::create_texture_format`], но с `levels` уровнями уменьшения
    /// (И.7д: картинка экрана в мире, уровни считает видеокарта). Вид в общем списке
    /// видит все уровни.
    pub fn create_texture_format_levels(
        &mut self,
        ctx: &GpuContext,
        [width, height]: [u32; 2],
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        levels: u32,
        name: &str,
    ) -> Result<TextureId, GpuError> {
        let texture = create_image(
            ctx,
            vk::Extent3D {
                width,
                height,
                depth: 1,
            },
            format,
            usage,
            vk::SampleCountFlags::TYPE_1,
            levels.max(1),
            name,
        )?;
        let view = texture.view;
        let (slot, generation) = self.textures.insert(texture);
        // Ячейки в конце общего списка отданы временным картинкам графа кадра.
        if slot >= crate::graph::FIRST_TRANSIENT_SLOT {
            let t = self
                .textures
                .take(slot, generation)
                .expect("только что вставлена");
            self.textures.release(slot);
            destroy_texture(ctx, t);
            return Err(GpuError::Memory(format!(
                "текстур больше {}",
                crate::graph::FIRST_TRANSIENT_SLOT
            )));
        }
        self.bindless.write_texture(ctx, slot, view);
        Ok(TextureId {
            index: slot,
            generation,
        })
    }

    /// Слои запечённого поля: `levels` объёмных картинок R16F `size`³, положенных в
    /// binding 3 общего списка. Создаются один раз; повторный вызов отдаёт те же. Новые
    /// лежат в раскладке UNDEFINED (перевести в GENERAL до первого копирования).
    pub fn field_volumes(
        &mut self,
        ctx: &GpuContext,
        size: u32,
        levels: u32,
    ) -> Result<Vec<vk::Image>, GpuError> {
        if self.field_volumes.is_empty() {
            for level in 0..levels.min(crate::bindless::FIELD_VOLUMES) {
                let t = create_volume(
                    ctx,
                    size,
                    vk::Format::R16_SFLOAT,
                    vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                    &format!("поле 3D: слой {level}"),
                );
                match t {
                    Ok(t) => {
                        self.bindless.write_field_volume(ctx, level, t.view);
                        self.field_volumes.push(t);
                    }
                    Err(e) => {
                        // Слои ещё ни разу не использовались: убираем сразу.
                        for t in self.field_volumes.drain(..) {
                            destroy_texture(ctx, t);
                        }
                        return Err(e);
                    }
                }
            }
        }
        Ok(self.field_volumes.iter().map(|t| t.image).collect())
    }

    /// Картинка Vulkan текстуры `id` (для записи команд загрузки).
    pub fn texture_image(&self, id: TextureId) -> Option<vk::Image> {
        self.textures.get(id.index, id.generation).map(|t| t.image)
    }

    /// Вид картинки текстуры с номером `id` (для подключения к графу кадра).
    pub fn texture_view(&self, id: TextureId) -> Option<vk::ImageView> {
        self.textures.get(id.index, id.generation).map(|t| t.view)
    }

    /// Буфер Vulkan с номером `id` (для команд копирования).
    pub fn buffer_raw(&self, id: BufferId) -> Option<vk::Buffer> {
        self.buffers.get(id.index, id.generation).map(|b| b.raw)
    }

    /// Убирает текстуру. Настоящее удаление случится, когда видеокарта закончит текущий кадр.
    pub fn destroy_texture(&mut self, id: TextureId) {
        if let Some(t) = self.textures.take(id.index, id.generation) {
            self.deletion
                .push(self.frame, Garbage::Texture(t, id.index));
        }
    }

    /// Убирает буфер. Настоящее удаление случится, когда видеокарта закончит текущий кадр.
    #[allow(dead_code)]
    pub fn destroy_buffer(&mut self, id: BufferId) {
        if let Some(b) = self.buffers.take(id.index, id.generation) {
            self.deletion.push(self.frame, Garbage::Buffer(b, id.index));
        }
    }

    fn free_garbage(&mut self, ctx: &GpuContext, g: Garbage) {
        match g {
            Garbage::Buffer(b, slot) => {
                destroy_buffer(ctx, b);
                self.buffers.release(slot);
            }
            Garbage::Texture(t, slot) => {
                destroy_texture(ctx, t);
                self.textures.release(slot);
            }
        }
    }

    fn staging(&self, ctx: &GpuContext, bytes: &[u8]) -> Result<Buffer, GpuError> {
        let mut staging = create_buffer(
            ctx,
            bytes.len() as u64,
            vk::BufferUsageFlags::TRANSFER_SRC,
            BufferMemory::CpuToGpu,
            "временный буфер загрузки",
        )?;
        match staging
            .allocation
            .as_mut()
            .and_then(Allocation::mapped_slice_mut)
        {
            Some(slice) => {
                slice[..bytes.len()].copy_from_slice(bytes);
                Ok(staging)
            }
            None => {
                destroy_buffer(ctx, staging);
                Err(GpuError::Memory(
                    "временный буфер не доступен процессору".into(),
                ))
            }
        }
    }

    /// Записывает команды и сразу ждёт их выполнения. Только для загрузки при старте.
    pub(crate) fn immediate(
        &self,
        ctx: &GpuContext,
        record: impl FnOnce(&ash::Device, vk::CommandBuffer),
    ) -> Result<(), GpuError> {
        let d = &ctx.device;
        // SAFETY: пул и забор принадлежат этому устройству; ждём выполнения до выхода,
        // поэтому командный буфер и всё, что он трогает, свободны после функции.
        unsafe {
            d.reset_command_pool(self.upload_pool, vk::CommandPoolResetFlags::empty())
                .ctx("сброс пула загрузки")?;
            let cmd = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(self.upload_pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .ctx("командный буфер загрузки")?[0];
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ctx("запись загрузки")?;
            record(d, cmd);
            d.end_command_buffer(cmd).ctx("конец записи загрузки")?;
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
            let submit = vk::SubmitInfo2::default().command_buffer_infos(&cmds);
            d.reset_fences(&[self.upload_fence])
                .ctx("сброс забора загрузки")?;
            d.queue_submit2(ctx.queue, &[submit], self.upload_fence)
                .ctx("отправка загрузки")?;
            d.wait_for_fences(&[self.upload_fence], true, u64::MAX)
                .ctx("ожидание загрузки")?;
            d.free_command_buffers(self.upload_pool, &[cmd]);
        }
        Ok(())
    }

    /// Уничтожает всё сразу. Вызывать, когда видеокарта простаивает.
    pub fn destroy(mut self, ctx: &GpuContext) {
        for g in self.deletion.drain_all() {
            self.free_garbage(ctx, g);
        }
        for b in self.buffers.drain() {
            destroy_buffer(ctx, b);
        }
        for t in self.textures.drain() {
            destroy_texture(ctx, t);
        }
        for t in self.field_volumes.drain(..) {
            destroy_texture(ctx, t);
        }
        // SAFETY: видеокарта простаивает (условие функции).
        unsafe {
            ctx.device.destroy_fence(self.upload_fence, None);
            ctx.device.destroy_command_pool(self.upload_pool, None);
        }
        self.bindless.destroy(ctx);
    }
}

fn allocate(
    ctx: &GpuContext,
    name: &str,
    requirements: vk::MemoryRequirements,
    location: MemoryLocation,
    linear: bool,
) -> Result<Allocation, GpuError> {
    ctx.allocator
        .lock()
        .map_err(|_| GpuError::Memory("распределитель памяти сломан другим потоком".into()))?
        .allocate(&AllocationCreateDesc {
            name,
            requirements,
            location,
            linear,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })
        .map_err(|e| GpuError::Memory(format!("{name}: {e}")))
}

fn free(ctx: &GpuContext, allocation: Option<Allocation>) {
    if let Some(a) = allocation
        && let Ok(mut alloc) = ctx.allocator.lock()
        && let Err(e) = alloc.free(a)
    {
        tracing::error!("не удалось освободить память: {e}");
    }
}

pub(crate) fn create_buffer(
    ctx: &GpuContext,
    size: u64,
    usage: vk::BufferUsageFlags,
    memory: BufferMemory,
    name: &str,
) -> Result<Buffer, GpuError> {
    let d = &ctx.device;
    let usage = usage | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS;
    let info = vk::BufferCreateInfo::default()
        .size(size.max(4))
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    // SAFETY: корректное описание буфера.
    let raw = unsafe { d.create_buffer(&info, None) }.ctx("создание буфера")?;
    // SAFETY: буфер только что создан на этом устройстве.
    let requirements = unsafe { d.get_buffer_memory_requirements(raw) };
    let location = match memory {
        BufferMemory::GpuOnly => MemoryLocation::GpuOnly,
        BufferMemory::CpuToGpu => MemoryLocation::CpuToGpu,
        BufferMemory::GpuToCpu => MemoryLocation::GpuToCpu,
    };
    let allocation = match allocate(ctx, name, requirements, location, true) {
        Ok(a) => a,
        Err(e) => {
            // SAFETY: буфер нигде не используется.
            unsafe { d.destroy_buffer(raw, None) };
            return Err(e);
        }
    };
    // SAFETY: память выделена под требования этого буфера.
    if let Err(e) = unsafe { d.bind_buffer_memory(raw, allocation.memory(), allocation.offset()) } {
        // SAFETY: буфер нигде не используется.
        unsafe { d.destroy_buffer(raw, None) };
        free(ctx, Some(allocation));
        return Err(GpuError::Vulkan {
            what: "привязка памяти буфера",
            result: e,
        });
    }
    // SAFETY: буфер создан с SHADER_DEVICE_ADDRESS, память привязана.
    let address =
        unsafe { d.get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(raw)) };
    Ok(Buffer {
        raw,
        allocation: Some(allocation),
        size,
        address,
    })
}

pub(crate) fn destroy_buffer(ctx: &GpuContext, b: Buffer) {
    // SAFETY: вызывающий гарантирует, что видеокарта буфер больше не читает.
    unsafe { ctx.device.destroy_buffer(b.raw, None) };
    free(ctx, b.allocation);
}

/// Байт в плотном уровне размера `extent` формата `format` (сжатые — целыми блоками
/// 4 × 4). `None` — формат здесь не описан.
pub(crate) fn level_bytes(format: vk::Format, extent: vk::Extent2D) -> Option<usize> {
    let (w, h) = (extent.width as usize, extent.height as usize);
    let blocks = w.div_ceil(4) * h.div_ceil(4);
    Some(match format {
        vk::Format::R8G8B8A8_SRGB | vk::Format::R8G8B8A8_UNORM => w * h * 4,
        vk::Format::R8_UNORM => w * h,
        vk::Format::R16_SFLOAT => w * h * 2,
        vk::Format::BC4_UNORM_BLOCK => blocks * 8,
        vk::Format::BC7_SRGB_BLOCK | vk::Format::BC7_UNORM_BLOCK => blocks * 16,
        _ => return None,
    })
}

pub(crate) fn create_texture(
    ctx: &GpuContext,
    extent: vk::Extent2D,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
    samples: vk::SampleCountFlags,
    name: &str,
) -> Result<Texture, GpuError> {
    create_image(
        ctx,
        vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        },
        format,
        usage,
        samples,
        1,
        name,
    )
}

/// Объёмная картинка `size`³ (слой запечённого поля, 7.10е), раскладка UNDEFINED.
pub(crate) fn create_volume(
    ctx: &GpuContext,
    size: u32,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
    name: &str,
) -> Result<Texture, GpuError> {
    create_image(
        ctx,
        vk::Extent3D {
            width: size,
            height: size,
            depth: size,
        },
        format,
        usage,
        vk::SampleCountFlags::TYPE_1,
        1,
        name,
    )
}

/// Картинка с видом: плоская при `extent.depth == 1`, иначе объёмная; `levels` уровней
/// уменьшения (mip, у плоских текстур моделей 8.14б2, иначе 1).
fn create_image(
    ctx: &GpuContext,
    extent: vk::Extent3D,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
    samples: vk::SampleCountFlags,
    levels: u32,
    name: &str,
) -> Result<Texture, GpuError> {
    let d = &ctx.device;
    let volume = extent.depth > 1;
    let info = vk::ImageCreateInfo::default()
        .image_type(if volume {
            vk::ImageType::TYPE_3D
        } else {
            vk::ImageType::TYPE_2D
        })
        .format(format)
        .extent(extent)
        .mip_levels(levels)
        .array_layers(1)
        .samples(samples)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    // SAFETY: корректное описание картинки.
    let image = unsafe { d.create_image(&info, None) }.ctx("создание текстуры")?;
    // SAFETY: картинка только что создана на этом устройстве.
    let requirements = unsafe { d.get_image_memory_requirements(image) };
    let allocation = match allocate(ctx, name, requirements, MemoryLocation::GpuOnly, false) {
        Ok(a) => a,
        Err(e) => {
            // SAFETY: картинка нигде не используется.
            unsafe { d.destroy_image(image, None) };
            return Err(e);
        }
    };
    let mut texture = Texture {
        image,
        view: vk::ImageView::null(),
        allocation: Some(allocation),
    };
    let a = texture.allocation.as_ref().expect("только что выделена");
    // SAFETY: память выделена под требования этой картинки.
    if let Err(e) = unsafe { d.bind_image_memory(image, a.memory(), a.offset()) } {
        destroy_texture(ctx, texture);
        return Err(GpuError::Vulkan {
            what: "привязка памяти текстуры",
            result: e,
        });
    }
    let view_info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(if volume {
            vk::ImageViewType::TYPE_3D
        } else {
            vk::ImageViewType::TYPE_2D
        })
        .format(format)
        .subresource_range(full_range(format).level_count(levels));
    // SAFETY: картинка с привязанной памятью.
    match unsafe { d.create_image_view(&view_info, None) } {
        Ok(v) => texture.view = v,
        Err(e) => {
            destroy_texture(ctx, texture);
            return Err(GpuError::Vulkan {
                what: "вид текстуры",
                result: e,
            });
        }
    }
    Ok(texture)
}

/// Записывает загрузку пикселей из `src` (плотные строки RGBA8) в область текстуры
/// `image`, начиная с `offset`. После команд текстура готова к чтению шейдером.
/// `first`: текстура ещё ни разу не заполнялась (раскладка UNDEFINED), иначе она в
/// раскладке чтения и её могли читать прошлые команды.
///
/// # Safety
/// `cmd` в состоянии записи, `image` и `src` живы, пока видеокарта выполняет команды.
pub(crate) unsafe fn record_texture_upload(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    src: vk::Buffer,
    offset: [u32; 2],
    extent: vk::Extent2D,
    first: bool,
) {
    let (old_layout, src_stage) = if first {
        (vk::ImageLayout::UNDEFINED, vk::PipelineStageFlags2::NONE)
    } else {
        // Прошлые кадры могли читать текстуру в пиксельном или вычислительном шейдере
        // (лучи сцены «3D»): ждём их чтения.
        (
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER,
        )
    };
    let to_dst = [image_barrier(
        image,
        old_layout,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        src_stage,
        vk::AccessFlags2::NONE,
        vk::PipelineStageFlags2::COPY,
        vk::AccessFlags2::TRANSFER_WRITE,
    )];
    let region = [vk::BufferImageCopy::default()
        .image_subresource(
            vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1),
        )
        .image_offset(vk::Offset3D {
            x: offset[0] as i32,
            y: offset[1] as i32,
            z: 0,
        })
        .image_extent(vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        })];
    // Читают и пиксельные, и вычислительные шейдеры (лучи сцены «3D» идут вычислительным,
    // а поле слоя 7.18б читается прямо в расчёте форм).
    let to_read = [image_barrier(
        image,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        vk::PipelineStageFlags2::COPY,
        vk::AccessFlags2::TRANSFER_WRITE,
        vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER,
        vk::AccessFlags2::SHADER_SAMPLED_READ,
    )];
    // SAFETY: условие функции.
    unsafe {
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_dst),
        );
        d.cmd_copy_buffer_to_image(
            cmd,
            src,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &region,
        );
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_read),
        );
    }
}

/// Записывает загрузку всех уровней новой текстуры (раскладка UNDEFINED) из буфера
/// `src`: уровень `k` лежит с байта `levels[k].0` размером `levels[k].1`. После неё
/// текстуру читают пиксельные и вычислительные шейдеры.
///
/// # Safety
/// `cmd` в записи, `image` и `src` живы до окончания команд; у картинки столько уровней,
/// сколько в `levels`, а буфер вмещает их все.
pub(crate) unsafe fn record_texture_levels_upload(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    src: vk::Buffer,
    levels: &[(u64, vk::Extent2D)],
) {
    let range = color_range().level_count(levels.len() as u32);
    let to_dst = [image_barrier(
        image,
        vk::ImageLayout::UNDEFINED,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::PipelineStageFlags2::NONE,
        vk::AccessFlags2::NONE,
        vk::PipelineStageFlags2::COPY,
        vk::AccessFlags2::TRANSFER_WRITE,
    )
    .subresource_range(range)];
    let regions: Vec<vk::BufferImageCopy> = levels
        .iter()
        .enumerate()
        .map(|(k, &(offset, extent))| {
            vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(k as u32)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: extent.width,
                    height: extent.height,
                    depth: 1,
                })
        })
        .collect();
    let to_read = [image_barrier(
        image,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        vk::PipelineStageFlags2::COPY,
        vk::AccessFlags2::TRANSFER_WRITE,
        vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER,
        vk::AccessFlags2::SHADER_SAMPLED_READ,
    )
    .subresource_range(range)];
    // SAFETY: условие функции.
    unsafe {
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_dst),
        );
        d.cmd_copy_buffer_to_image(
            cmd,
            src,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &regions,
        );
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_read),
        );
    }
}

/// Куски `areas` (`[x, y, w, h]`, плотные строки по `texel` байт на точку) подряд в
/// буфере-источнике начиная с `start`, каждый с границы 16 байт: области копирования и
/// конец последнего куска.
pub(crate) fn patch_regions(
    areas: &[[u32; 4]],
    texel: u64,
    start: u64,
) -> (Vec<vk::BufferImageCopy>, u64) {
    let mut at = start;
    let regions = areas
        .iter()
        .map(|&[x, y, w, h]| {
            at = at.next_multiple_of(16);
            let region = vk::BufferImageCopy::default()
                .buffer_offset(at)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_offset(vk::Offset3D {
                    x: x as i32,
                    y: y as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: w,
                    height: h,
                    depth: 1,
                });
            at += u64::from(w) * u64::from(h) * texel;
            region
        })
        .collect();
    (regions, at)
}

/// Записывает копии кусков из `src` в уже заполненные текстуры (`patches`: картинка и
/// её области): одна смена раскладки на картинку до копий и одна после. Прошлые кадры
/// могли читать картинки в пиксельном и вычислительном шейдерах — копия ждёт их чтения,
/// а читающие после неё проходы видят новые данные.
///
/// # Safety
/// `cmd` в состоянии записи, картинки в раскладке чтения, `src` и картинки живы, пока
/// видеокарта выполняет команды.
pub(crate) unsafe fn record_texture_patches(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    src: vk::Buffer,
    patches: &[(vk::Image, Vec<vk::BufferImageCopy>)],
) {
    let readers =
        vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER;
    let to_dst: Vec<_> = patches
        .iter()
        .filter(|(_, regions)| !regions.is_empty())
        .map(|(image, _)| {
            image_barrier(
                *image,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                readers,
                vk::AccessFlags2::NONE,
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::TRANSFER_WRITE,
            )
        })
        .collect();
    if to_dst.is_empty() {
        return;
    }
    let to_read: Vec<_> = patches
        .iter()
        .filter(|(_, regions)| !regions.is_empty())
        .map(|(image, _)| {
            image_barrier(
                *image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::PipelineStageFlags2::COPY,
                vk::AccessFlags2::TRANSFER_WRITE,
                readers,
                vk::AccessFlags2::SHADER_SAMPLED_READ,
            )
        })
        .collect();
    // SAFETY: условие функции.
    unsafe {
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_dst),
        );
        for (image, regions) in patches {
            if !regions.is_empty() {
                d.cmd_copy_buffer_to_image(
                    cmd,
                    src,
                    *image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    regions,
                );
            }
        }
        d.cmd_pipeline_barrier2(
            cmd,
            &vk::DependencyInfo::default().image_memory_barriers(&to_read),
        );
    }
}

pub(crate) fn destroy_texture(ctx: &GpuContext, t: Texture) {
    // SAFETY: вызывающий гарантирует, что видеокарта текстуру больше не читает;
    // null-вид допустим.
    unsafe {
        ctx.device.destroy_image_view(t.view, None);
        ctx.device.destroy_image(t.image, None);
    }
    free(ctx, t.allocation);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletion_waits_for_frame_completion() {
        let mut q = DeletionQueue::new();
        q.push(5, "a");
        q.push(6, "b");
        q.push(6, "c");
        assert!(q.drain_completed(4).is_empty());
        assert_eq!(q.drain_completed(5), vec!["a"]);
        assert_eq!(q.len(), 2);
        assert_eq!(q.drain_completed(10), vec!["b", "c"]);
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn slots_reuse_only_released_numbers() {
        let mut s = Slots::new();
        let a = s.insert('a');
        let b = s.insert('b');
        assert_eq!((a.0, b.0), (0, 1));
        assert_eq!(s.take(a.0, a.1), Some('a'));
        // Место ещё не отпущено (ресурс ждёт удаления): новый получает следующее место.
        assert_eq!(s.insert('c').0, 2);
        s.release(a.0);
        let d = s.insert('d');
        assert_eq!(d.0, 0);
        assert_eq!(s.get(d.0, d.1), Some(&'d'));
    }

    /// Ар.2: старый номерок удалённого ресурса ничего не находит — ни пока ресурс ждёт
    /// удаления, ни когда его место занял новый.
    #[test]
    fn stale_handle_finds_nothing() {
        let mut s = Slots::new();
        let (i, old) = s.insert('a');
        assert_eq!(s.take(i, old), Some('a'));
        assert_eq!(s.get(i, old), None);
        assert_eq!(s.take(i, old), None);
        s.release(i);
        let (j, new) = s.insert('b');
        assert_eq!(j, i);
        assert_ne!(new, old);
        assert_eq!(s.get(i, old), None);
        assert_eq!(s.get_mut(i, old), None);
        assert_eq!(s.take(i, old), None);
        assert_eq!(s.get(j, new), Some(&'b'));
    }

    /// Области кусков идут подряд с границы 16 байт, плотными строками.
    #[test]
    fn patch_regions_are_packed_and_aligned() {
        let (regions, end) = patch_regions(&[[1, 2, 3, 1], [0, 0, 2, 2]], 4, 0);
        assert_eq!(regions[0].buffer_offset, 0);
        assert_eq!(regions[1].buffer_offset, 16);
        assert_eq!(end, 16 + 16);
        assert_eq!(regions[0].image_offset.x, 1);
        assert_eq!(regions[0].image_offset.y, 2);
        assert_eq!(regions[1].image_extent.width, 2);
        let (regions, end) = patch_regions(&[[0, 0, 3, 1]], 2, 33);
        assert_eq!((regions[0].buffer_offset, end), (48, 54));
    }

    /// Куски поля уровня (7.18г) на настоящей видеокарте: в уже заполненную и прочитанную
    /// картинку записываются два куска, остальное не меняется; без ошибок проверки Vulkan.
    #[test]
    #[ignore = "нужен драйвер Vulkan"]
    fn texture_patches_change_only_their_areas() {
        use crate::context::{Core, GpuOptions};
        let options = GpuOptions {
            validation: true,
            gpu: None,
        };
        let core = Core::new(true, None).expect("Vulkan");
        let ctx = GpuContext::new(core, &options, None)
            .map_err(|f| f.0)
            .expect("устройство");
        let errors = crate::context::validation_error_count();
        let mut res = GpuResources::new(&ctx).expect("ресурсы");
        let (w, h) = (37u32, 21u32);
        let id = res
            .create_texture_format(
                &ctx,
                w,
                h,
                vk::Format::R16G16_SFLOAT,
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC,
                "куски",
            )
            .expect("картинка");
        let extent = vk::Extent2D {
            width: w,
            height: h,
        };
        let mut want: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
        res.upload_texture_bytes(&ctx, id, extent, &want)
            .expect("загрузка");
        let areas = [[3u32, 4, 10, 5], [30, 15, 7, 6]];
        let (regions, size) = patch_regions(&areas, 4, 0);
        let mut bytes = vec![0u8; size as usize];
        for (area, region) in areas.iter().zip(&regions) {
            let [x, y, aw, ah] = *area;
            for row in 0..ah {
                for col in 0..aw {
                    let value = [(x + col) as u8, (y + row) as u8, 200, 7];
                    let at = region.buffer_offset as usize + ((row * aw + col) * 4) as usize;
                    bytes[at..at + 4].copy_from_slice(&value);
                    let k = (((y + row) * w + x + col) * 4) as usize;
                    want[k..k + 4].copy_from_slice(&value);
                }
            }
        }
        let src = res
            .create_buffer(
                &ctx,
                size,
                vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::CpuToGpu,
                "куски: источник",
            )
            .expect("буфер");
        res.write_buffer(src, 0, &bytes);
        let read = res
            .create_buffer(
                &ctx,
                u64::from(w * h * 4),
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                "куски: чтение",
            )
            .expect("буфер");
        let image = res.texture_image(id).unwrap();
        let (src_raw, read_raw) = (res.buffer_raw(src).unwrap(), res.buffer_raw(read).unwrap());
        res.immediate(&ctx, |d, cmd| {
            // SAFETY: картинка и буферы живы до конца немедленной отправки; картинка в
            // раскладке чтения после загрузки.
            unsafe {
                record_texture_patches(d, cmd, src_raw, &[(image, regions.clone())]);
                let to_src = [image_barrier(
                    image,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::PipelineStageFlags2::FRAGMENT_SHADER
                        | vk::PipelineStageFlags2::COMPUTE_SHADER,
                    vk::AccessFlags2::SHADER_SAMPLED_READ,
                    vk::PipelineStageFlags2::COPY,
                    vk::AccessFlags2::TRANSFER_READ,
                )];
                d.cmd_pipeline_barrier2(
                    cmd,
                    &vk::DependencyInfo::default().image_memory_barriers(&to_src),
                );
                let region = vk::BufferImageCopy::default()
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: w,
                        height: h,
                        depth: 1,
                    });
                d.cmd_copy_image_to_buffer(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    read_raw,
                    &[region],
                );
                let to_host = [vk::BufferMemoryBarrier2::default()
                    .buffer(read_raw)
                    .size(vk::WHOLE_SIZE)
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                    .dst_access_mask(vk::AccessFlags2::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
                d.cmd_pipeline_barrier2(
                    cmd,
                    &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
                );
            }
        })
        .expect("отправка");
        let got = res.read_buffer(read, (w * h * 4) as usize).expect("чтение");
        assert!(got == want, "куски и всё остальное");
        res.destroy(&ctx);
        assert_eq!(
            crate::context::validation_error_count(),
            errors,
            "ошибки проверки Vulkan"
        );
    }
}
