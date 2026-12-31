//! Тени моделей из файлов по их треугольникам через RT-ядра (Тр.1б).
//!
//! Модели из файлов лежат на видеокарте одним буфером (С.9е, `ModelBuffer`), а тени лучами
//! они бросают кирпичами-заменителями (brick3d): у открытых и невыпуклых кусков (стены
//! фасадов, крыши в один слой) заменителя нет, и тени тоже нет. Здесь видеокарте даются
//! сами треугольники: у каждой части каждой модели буфера своё нижнее дерево (BLAS),
//! строится один раз на буфер; верхнее дерево (TLAS) каждый кадр держит места моделей
//! кадра. Луч тени (`include/shadow3d.slang`, `model_rays_blocked`) спрашивает дерево,
//! есть ли на отрезке до света треугольник: есть — точка в тени. Тень резкая (треугольник
//! не знает, насколько луч прошёл рядом), формы SDF дают свою мягкую тень как раньше.
//!
//! Вершины дерево читает прямо из буфера моделей (три числа места в начале каждой
//! вершины, шаг `VERTEX_WORDS` слов), поэтому буфер моделей создаётся с
//! `ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR`, когда видеокарта умеет ray query.

use ash::{khr, vk};

use crate::GpuError;
use crate::context::GpuContext;
use crate::resources::{Buffer, BufferId, BufferMemory, create_buffer, destroy_buffer};

/// Мест частей моделей в верхнем дереве не больше: на кадр в полёте — буфер мест
/// (64 байта на место) и дерево под столько мест.
pub(crate) const MAX_MODEL_RAY_PLACES: u32 = 1 << 16;

/// Память постройки нижних деревьев за один заход: больше — по очереди, с барьером.
const SCRATCH_BATCH: u64 = 64 << 20;

/// Деревья не моложе стольких кадров удаляются: видеокарта их уже не читает.
const RETIRE_FRAMES: usize = 4;

/// Нижнее дерево части модели.
struct Part {
    handle: vk::AccelerationStructureKHR,
    address: vk::DeviceAddress,
    /// Первая вершина в буфере моделей и число вершин (по три на треугольник).
    vertices: (u32, u32),
    /// Где в памяти постройки его заход начинается.
    scratch: u64,
    /// Вырез по прозрачности (листья, решётки): попадание проверяет шейдер, номер
    /// экземпляра — первая вершина части.
    cutout: bool,
}

/// Номер экземпляра Vulkan — 24 бита: первая вершина части с вырезом дальше не влезает,
/// и такая часть заслоняет целиком, как без выреза.
const MAX_CUSTOM_INDEX: u32 = (1 << 24) - 1;

/// Нижние деревья для одного буфера моделей.
struct Bottom {
    model_buffer: BufferId,
    /// Все нижние деревья в одном буфере.
    storage: Buffer,
    /// [модель буфера][часть] → дерево; `None` — у части нет треугольников или она стекло.
    parts: Vec<Vec<Option<Part>>>,
    /// Заходы постройки: части с какой по какую (по порядку `parts`), памяти на заход.
    batches: Vec<(usize, usize)>,
    scratch: Option<Buffer>,
    /// Построены ли (постройку пишет первый кадр, который их читает).
    built: std::cell::Cell<bool>,
    /// Адрес буфера моделей (вершины для постройки).
    vertices: vk::DeviceAddress,
}

/// Верхнее дерево одного кадра в полёте.
struct Top {
    tlas: vk::AccelerationStructureKHR,
    storage: Buffer,
    address: vk::DeviceAddress,
    places: Buffer,
    scratch: Buffer,
    count: u32,
}

/// Деревья треугольников моделей для всех кадров в полёте.
pub(crate) struct ModelRays {
    loader: khr::acceleration_structure::Device,
    bottom: Option<Bottom>,
    retired: Vec<(usize, Bottom)>,
    tops: Vec<Top>,
    scratch_align: u64,
    /// Предупреждение о лишних местах уже было.
    warned: bool,
}

fn align(x: u64, a: u64) -> u64 {
    x.div_ceil(a) * a
}

fn triangle_geometry<'a>(
    vertices: vk::DeviceAddress,
    count: u32,
    cutout: bool,
) -> vk::AccelerationStructureGeometryKHR<'a> {
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::TRIANGLES)
        .geometry(vk::AccelerationStructureGeometryDataKHR {
            triangles: vk::AccelerationStructureGeometryTrianglesDataKHR::default()
                .vertex_format(vk::Format::R32G32B32_SFLOAT)
                .vertex_data(vk::DeviceOrHostAddressConstKHR {
                    device_address: vertices,
                })
                .vertex_stride((crate::space::VERTEX_WORDS * 4) as u64)
                .max_vertex(count.saturating_sub(1))
                .index_type(vk::IndexType::NONE_KHR),
        })
        // Непрозрачные: первый же треугольник на луче — тень, шейдер его не проверяет. С
        // вырезом — проверяет прозрачность текстуры (`model_ray_cutout_keeps`).
        .flags(if cutout {
            vk::GeometryFlagsKHR::empty()
        } else {
            vk::GeometryFlagsKHR::OPAQUE
        })
}

fn instance_geometry<'a>(data: vk::DeviceAddress) -> vk::AccelerationStructureGeometryKHR<'a> {
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::INSTANCES)
        .geometry(vk::AccelerationStructureGeometryDataKHR {
            instances: vk::AccelerationStructureGeometryInstancesDataKHR::default()
                .array_of_pointers(false)
                .data(vk::DeviceOrHostAddressConstKHR {
                    device_address: data,
                }),
        })
        .flags(vk::GeometryFlagsKHR::OPAQUE)
}

/// Матрица места модели для Vulkan (3 строки по 4 числа): поворот и сдвиг.
pub(crate) fn place_matrix(rot: glam::Mat3, at: glam::Vec3) -> [f32; 12] {
    let mut m = [0.0; 12];
    for r in 0..3 {
        m[r * 4] = rot.x_axis[r];
        m[r * 4 + 1] = rot.y_axis[r];
        m[r * 4 + 2] = rot.z_axis[r];
        m[r * 4 + 3] = at[r];
    }
    m
}

impl ModelRays {
    /// Верхние деревья для `frames` кадров в полёте. `None` — видеокарта не умеет ray query.
    pub fn new(ctx: &GpuContext, frames: usize) -> Result<Option<Self>, GpuError> {
        if !ctx.ray_query {
            return Ok(None);
        }
        let loader = khr::acceleration_structure::Device::new(ctx.instance(), &ctx.device);
        let geometry = [instance_geometry(0)];
        let info = vk::AccelerationStructureBuildGeometryInfoKHR::default()
            .ty(vk::AccelerationStructureTypeKHR::TOP_LEVEL)
            .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_BUILD)
            .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
            .geometries(&geometry);
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        // SAFETY: описание постройки корректно, расширение включено (ctx.ray_query).
        unsafe {
            loader.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &info,
                &[MAX_MODEL_RAY_PLACES],
                &mut sizes,
            );
        }
        let mut this = Self {
            loader,
            bottom: None,
            retired: Vec::new(),
            tops: Vec::new(),
            scratch_align: ctx.accel_scratch_align.max(256),
            warned: false,
        };
        for f in 0..frames {
            match this.make_top(ctx, f, &sizes) {
                Ok(top) => this.tops.push(top),
                Err(e) => {
                    this.destroy(ctx);
                    return Err(e);
                }
            }
        }
        Ok(Some(this))
    }

    fn make_top(
        &self,
        ctx: &GpuContext,
        frame: usize,
        sizes: &vk::AccelerationStructureBuildSizesInfoKHR,
    ) -> Result<Top, GpuError> {
        let storage = create_buffer(
            ctx,
            sizes.acceleration_structure_size,
            vk::BufferUsageFlags::ACCELERATION_STRUCTURE_STORAGE_KHR,
            BufferMemory::GpuOnly,
            &format!("дерево моделей RT кадра {frame}"),
        )?;
        let info = vk::AccelerationStructureCreateInfoKHR::default()
            .buffer(storage.raw)
            .size(sizes.acceleration_structure_size)
            .ty(vk::AccelerationStructureTypeKHR::TOP_LEVEL);
        // SAFETY: буфер создан под дерево этого размера; расширение включено.
        let tlas = match unsafe { self.loader.create_acceleration_structure(&info, None) } {
            Ok(h) => h,
            Err(e) => {
                destroy_buffer(ctx, storage);
                return Err(GpuError::Vulkan {
                    what: "создание дерева моделей",
                    result: e,
                });
            }
        };
        // SAFETY: дерево только что создано на этом устройстве.
        let address = unsafe {
            self.loader.get_acceleration_structure_device_address(
                &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                    .acceleration_structure(tlas),
            )
        };
        let bytes = std::mem::size_of::<vk::AccelerationStructureInstanceKHR>() as u64;
        let made = create_buffer(
            ctx,
            bytes * MAX_MODEL_RAY_PLACES as u64,
            vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR,
            BufferMemory::CpuToGpu,
            &format!("места моделей RT кадра {frame}"),
        )
        .and_then(|places| {
            match create_buffer(
                ctx,
                sizes.build_scratch_size.max(1),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::GpuOnly,
                &format!("постройка моделей RT кадра {frame}"),
            ) {
                Ok(scratch) => Ok((places, scratch)),
                Err(e) => {
                    destroy_buffer(ctx, places);
                    Err(e)
                }
            }
        });
        match made {
            Ok((places, scratch)) => Ok(Top {
                tlas,
                storage,
                address,
                places,
                scratch,
                count: 0,
            }),
            Err(e) => {
                // SAFETY: дерево ещё нигде не использовалось.
                unsafe { self.loader.destroy_acceleration_structure(tlas, None) };
                destroy_buffer(ctx, storage);
                Err(e)
            }
        }
    }

    /// Готовит нижние деревья для буфера моделей `model_buffer` (адрес `vertices`, у каждой
    /// модели у каждой части первая вершина и число вершин — `ranges`); `kind(модель,
    /// часть)` — бросает ли часть тень (стекло — нет, `None`) и есть ли у неё вырез по
    /// прозрачности (`Some(true)`). Для того же буфера ничего не делает.
    /// Строятся деревья в первом кадре, который их читает ([`Self::record`]). Ещё стареют
    /// снятые деревья: вызывать каждый кадр.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        model_buffer: BufferId,
        vertices: vk::DeviceAddress,
        ranges: &[Vec<(u32, u32)>],
        kind: impl Fn(usize, usize) -> Option<bool>,
    ) -> Result<(), GpuError> {
        self.age(ctx);
        if self.bottom.as_ref().map(|b| b.model_buffer) == Some(model_buffer) {
            return Ok(());
        }
        if let Some(old) = self.bottom.take() {
            self.retired.push((RETIRE_FRAMES, old));
        }
        self.bottom = Some(self.make_bottom(ctx, model_buffer, vertices, ranges, kind)?);
        Ok(())
    }

    /// Снимает нижние деревья (моделей в кадре нет).
    pub fn forget(&mut self, ctx: &GpuContext) {
        self.age(ctx);
        if let Some(old) = self.bottom.take() {
            self.retired.push((RETIRE_FRAMES, old));
        }
    }

    fn age(&mut self, ctx: &GpuContext) {
        let mut kept = Vec::new();
        for (left, b) in std::mem::take(&mut self.retired) {
            if left <= 1 {
                self.destroy_bottom(ctx, b);
            } else {
                kept.push((left - 1, b));
            }
        }
        self.retired = kept;
    }

    fn make_bottom(
        &self,
        ctx: &GpuContext,
        model_buffer: BufferId,
        vertices: vk::DeviceAddress,
        ranges: &[Vec<(u32, u32)>],
        kind: impl Fn(usize, usize) -> Option<bool>,
    ) -> Result<Bottom, GpuError> {
        // Размеры каждого дерева, место в общем буфере и в памяти постройки заходов.
        // Место в общем буфере, размер, начало в памяти постройки и вырез.
        type Plan = Option<(u64, u64, u64, bool)>;
        let mut sizes: Vec<Vec<Plan>> = Vec::with_capacity(ranges.len());
        let mut total = 0u64;
        let mut batches = Vec::new();
        let (mut batch_start, mut batch_used, mut scratch_max) = (0usize, 0u64, 0u64);
        let mut flat = 0usize;
        for (b, parts) in ranges.iter().enumerate() {
            let mut row = Vec::with_capacity(parts.len());
            for (k, &(first, count)) in parts.iter().enumerate() {
                let triangles = count / 3;
                let Some(cutout) = kind(b, k).filter(|_| triangles > 0) else {
                    row.push(None);
                    continue;
                };
                let cutout = cutout && first <= MAX_CUSTOM_INDEX;
                let geometry = [triangle_geometry(0, count, cutout)];
                let info = vk::AccelerationStructureBuildGeometryInfoKHR::default()
                    .ty(vk::AccelerationStructureTypeKHR::BOTTOM_LEVEL)
                    .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_TRACE)
                    .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
                    .geometries(&geometry);
                let mut s = vk::AccelerationStructureBuildSizesInfoKHR::default();
                // SAFETY: описание постройки корректно, расширение включено.
                unsafe {
                    self.loader.get_acceleration_structure_build_sizes(
                        vk::AccelerationStructureBuildTypeKHR::DEVICE,
                        &info,
                        &[triangles],
                        &mut s,
                    );
                }
                let scratch = align(s.build_scratch_size, self.scratch_align);
                if batch_used > 0 && batch_used + scratch > SCRATCH_BATCH {
                    batches.push((batch_start, flat));
                    scratch_max = scratch_max.max(batch_used);
                    batch_start = flat;
                    batch_used = 0;
                }
                row.push(Some((
                    total,
                    s.acceleration_structure_size,
                    batch_used,
                    cutout,
                )));
                total += align(s.acceleration_structure_size, 256);
                batch_used += scratch;
                flat += 1;
            }
            sizes.push(row);
        }
        if flat > batch_start {
            batches.push((batch_start, flat));
            scratch_max = scratch_max.max(batch_used);
        }
        let storage = create_buffer(
            ctx,
            total.max(256),
            vk::BufferUsageFlags::ACCELERATION_STRUCTURE_STORAGE_KHR,
            BufferMemory::GpuOnly,
            "деревья частей моделей RT",
        )?;
        let scratch = if scratch_max > 0 {
            match create_buffer(
                ctx,
                scratch_max,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::GpuOnly,
                "постройка частей моделей RT",
            ) {
                Ok(s) => Some(s),
                Err(e) => {
                    destroy_buffer(ctx, storage);
                    return Err(e);
                }
            }
        } else {
            None
        };
        let mut bottom = Bottom {
            model_buffer,
            storage,
            parts: Vec::with_capacity(sizes.len()),
            batches,
            scratch,
            built: std::cell::Cell::new(false),
            vertices,
        };
        for (b, row) in sizes.into_iter().enumerate() {
            let mut parts = Vec::with_capacity(row.len());
            for (k, size) in row.into_iter().enumerate() {
                let Some((offset, size, scratch, cutout)) = size else {
                    parts.push(None);
                    continue;
                };
                let info = vk::AccelerationStructureCreateInfoKHR::default()
                    .buffer(bottom.storage.raw)
                    .offset(offset)
                    .size(size)
                    .ty(vk::AccelerationStructureTypeKHR::BOTTOM_LEVEL);
                // SAFETY: место в общем буфере выровнено на 256 и вмещает дерево.
                let handle = match unsafe { self.loader.create_acceleration_structure(&info, None) }
                {
                    Ok(h) => h,
                    Err(e) => {
                        bottom.parts.push(parts);
                        self.destroy_bottom(ctx, bottom);
                        return Err(GpuError::Vulkan {
                            what: "создание дерева части модели",
                            result: e,
                        });
                    }
                };
                // SAFETY: дерево только что создано на этом устройстве.
                let address = unsafe {
                    self.loader.get_acceleration_structure_device_address(
                        &vk::AccelerationStructureDeviceAddressInfoKHR::default()
                            .acceleration_structure(handle),
                    )
                };
                parts.push(Some(Part {
                    handle,
                    address,
                    vertices: ranges[b][k],
                    scratch,
                    cutout,
                }));
            }
            bottom.parts.push(parts);
        }
        let count = bottom.parts.iter().flatten().flatten().count();
        tracing::info!(
            "Тени моделей через RT-ядра: {count} деревьев частей, {} МБ",
            total / (1 << 20)
        );
        Ok(bottom)
    }

    fn destroy_bottom(&self, ctx: &GpuContext, b: Bottom) {
        for p in b.parts.into_iter().flatten().flatten() {
            // SAFETY: вызывающий гарантирует, что видеокарта дерево больше не читает.
            unsafe { self.loader.destroy_acceleration_structure(p.handle, None) };
        }
        destroy_buffer(ctx, b.storage);
        if let Some(s) = b.scratch {
            destroy_buffer(ctx, s);
        }
    }

    /// Пишет места частей моделей кадра в полёте `slot`: у каждого места модель буфера,
    /// часть и матрица ([`place_matrix`]). Возвращает адрес верхнего дерева для слов сцены
    /// или `None`, если нижних деревьев нет или ни одной части с тенью нет.
    pub fn write_places(
        &mut self,
        slot: usize,
        places: impl Iterator<Item = (usize, usize, [f32; 12])>,
    ) -> Option<vk::DeviceAddress> {
        let bottom = self.bottom.as_ref()?;
        let top = self.tops.get_mut(slot)?;
        let mut records: Vec<vk::AccelerationStructureInstanceKHR> = Vec::new();
        let mut dropped = 0usize;
        for (b, k, matrix) in places {
            let Some(Some(part)) = bottom.parts.get(b).and_then(|p| p.get(k)) else {
                continue;
            };
            if records.len() >= MAX_MODEL_RAY_PLACES as usize {
                dropped += 1;
                continue;
            }
            records.push(vk::AccelerationStructureInstanceKHR {
                transform: vk::TransformMatrixKHR { matrix },
                // Части с вырезом: шейдер по номеру находит вершины попадания.
                instance_custom_index_and_mask: vk::Packed24_8::new(
                    if part.cutout { part.vertices.0 } else { 0 },
                    0xff,
                ),
                instance_shader_binding_table_record_offset_and_flags: vk::Packed24_8::new(
                    0,
                    vk::GeometryInstanceFlagsKHR::TRIANGLE_FACING_CULL_DISABLE.as_raw() as u8,
                ),
                acceleration_structure_reference: vk::AccelerationStructureReferenceKHR {
                    device_handle: part.address,
                },
            });
        }
        if dropped > 0 && !self.warned {
            self.warned = true;
            tracing::warn!(
                "Тени моделей через RT-ядра: мест частей больше {MAX_MODEL_RAY_PLACES}, \
                 {dropped} без тени"
            );
        }
        top.count = 0;
        if records.is_empty() {
            return None;
        }
        let slice = top
            .places
            .allocation
            .as_mut()
            .and_then(gpu_allocator::vulkan::Allocation::mapped_slice_mut)?;
        let size = std::mem::size_of::<vk::AccelerationStructureInstanceKHR>() * records.len();
        // SAFETY: записи — простые структуры Vulkan без указателей; байты копируются в
        // отображённую память буфера, который вмещает MAX_MODEL_RAY_PLACES записей.
        let bytes = unsafe { std::slice::from_raw_parts(records.as_ptr().cast::<u8>(), size) };
        slice[..size].copy_from_slice(bytes);
        top.count = records.len() as u32;
        Some(top.address)
    }

    /// Записывает постройку нижних деревьев (если их ещё не строили) и верхнего дерева
    /// кадра `slot` из мест [`Self::write_places`], потом барьер перед шейдерами.
    ///
    /// # Safety
    /// `cmd` записывается и не внутри прохода рисования; буфер моделей, для которого
    /// готовились нижние деревья, жив и записан; прошлый кадр этой ячейки закончен.
    pub unsafe fn record(&self, device: &ash::Device, cmd: vk::CommandBuffer, slot: usize) {
        let (Some(bottom), Some(top)) = (self.bottom.as_ref(), self.tops.get(slot)) else {
            return;
        };
        if top.count == 0 {
            return;
        }
        let build = vk::PipelineStageFlags2::ACCELERATION_STRUCTURE_BUILD_KHR;
        let between = [vk::MemoryBarrier2::default()
            .src_stage_mask(build)
            .src_access_mask(vk::AccessFlags2::ACCELERATION_STRUCTURE_WRITE_KHR)
            .dst_stage_mask(build)
            .dst_access_mask(
                vk::AccessFlags2::ACCELERATION_STRUCTURE_READ_KHR
                    | vk::AccessFlags2::ACCELERATION_STRUCTURE_WRITE_KHR,
            )];
        if !bottom.built.get()
            && let Some(scratch) = bottom.scratch.as_ref()
        {
            let all: Vec<&Part> = bottom.parts.iter().flatten().flatten().collect();
            for &(from, to) in &bottom.batches {
                let parts = &all[from..to];
                let geometries: Vec<[vk::AccelerationStructureGeometryKHR; 1]> = parts
                    .iter()
                    .map(|p| {
                        [triangle_geometry(
                            bottom.vertices
                                + p.vertices.0 as u64 * (crate::space::VERTEX_WORDS * 4) as u64,
                            p.vertices.1,
                            p.cutout,
                        )]
                    })
                    .collect();
                let infos: Vec<vk::AccelerationStructureBuildGeometryInfoKHR> = parts
                    .iter()
                    .zip(&geometries)
                    .map(|(p, g)| {
                        vk::AccelerationStructureBuildGeometryInfoKHR::default()
                            .ty(vk::AccelerationStructureTypeKHR::BOTTOM_LEVEL)
                            .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_TRACE)
                            .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
                            .dst_acceleration_structure(p.handle)
                            .geometries(g)
                            .scratch_data(vk::DeviceOrHostAddressKHR {
                                device_address: scratch.address + p.scratch,
                            })
                    })
                    .collect();
                let ranges: Vec<[vk::AccelerationStructureBuildRangeInfoKHR; 1]> = parts
                    .iter()
                    .map(|p| {
                        [vk::AccelerationStructureBuildRangeInfoKHR::default()
                            .primitive_count(p.vertices.1 / 3)]
                    })
                    .collect();
                let range_refs: Vec<&[vk::AccelerationStructureBuildRangeInfoKHR]> =
                    ranges.iter().map(|r| &r[..]).collect();
                // SAFETY: условия функции; заходы делят память постройки, поэтому между
                // ними барьер; описания живут до конца вызова.
                unsafe {
                    self.loader
                        .cmd_build_acceleration_structures(cmd, &infos, &range_refs);
                    device.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&between),
                    );
                }
            }
            bottom.built.set(true);
        }
        let geometry = [instance_geometry(top.places.address)];
        let info = [vk::AccelerationStructureBuildGeometryInfoKHR::default()
            .ty(vk::AccelerationStructureTypeKHR::TOP_LEVEL)
            .flags(vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_BUILD)
            .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
            .dst_acceleration_structure(top.tlas)
            .geometries(&geometry)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: top.scratch.address,
            })];
        let range =
            [vk::AccelerationStructureBuildRangeInfoKHR::default().primitive_count(top.count)];
        // Барьер и для построек следующих кадров: нижние деревья они читают тоже.
        let after = [vk::MemoryBarrier2::default()
            .src_stage_mask(build)
            .src_access_mask(vk::AccessFlags2::ACCELERATION_STRUCTURE_WRITE_KHR)
            .dst_stage_mask(
                build
                    | vk::PipelineStageFlags2::FRAGMENT_SHADER
                    | vk::PipelineStageFlags2::COMPUTE_SHADER,
            )
            .dst_access_mask(vk::AccessFlags2::ACCELERATION_STRUCTURE_READ_KHR)];
        // SAFETY: условия функции; места записаны процессором до отправки кадра.
        unsafe {
            self.loader
                .cmd_build_acceleration_structures(cmd, &info, &[&range]);
            device
                .cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&after));
        }
    }

    /// Удаляет все деревья. Видеокарта должна простаивать.
    pub fn destroy(&mut self, ctx: &GpuContext) {
        if let Some(b) = self.bottom.take() {
            self.destroy_bottom(ctx, b);
        }
        for (_, b) in std::mem::take(&mut self.retired) {
            self.destroy_bottom(ctx, b);
        }
        for t in std::mem::take(&mut self.tops) {
            // SAFETY: видеокарта простаивает (условие функции).
            unsafe { self.loader.destroy_acceleration_structure(t.tlas, None) };
            destroy_buffer(ctx, t.storage);
            destroy_buffer(ctx, t.places);
            destroy_buffer(ctx, t.scratch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_matrix_is_rows_of_rotation_and_shift() {
        let rot = glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let at = glam::vec3(1.0, 2.0, 3.0);
        let m = place_matrix(rot, at);
        // Точка (1, 0, 0) модели после поворота на 90° вокруг вверх — (0, 0, −1) и сдвиг.
        let p = glam::vec3(1.0, 0.0, 0.0);
        let row =
            |r: usize| m[r * 4] * p.x + m[r * 4 + 1] * p.y + m[r * 4 + 2] * p.z + m[r * 4 + 3];
        let moved = glam::vec3(row(0), row(1), row(2));
        assert!((moved - (rot * p + at)).length() < 1e-6, "{moved}");
    }
}
