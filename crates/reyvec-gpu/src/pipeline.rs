//! Общие части конвейеров: сборка графического конвейера из SPIR-V, барьеры, начало прохода.
//! Сам SPIR-V берётся из библиотеки шейдеров (`shaders.rs`).

use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use ash::vk;

use crate::{GpuError, VkResultExt};

/// Цвет фона в линейном пространстве (тёмно-синий).
pub const CLEAR_COLOR: [f32; 4] = [0.010, 0.012, 0.024, 1.0];

/// Смешивание цвета с тем, что уже нарисовано.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Blend {
    /// Без смешивания: пиксель просто заменяется.
    Opaque,
    /// Обычная прозрачность по альфе.
    Alpha,
    /// Прозрачность для цвета, уже умноженного на альфу (так рисует egui).
    Premultiplied,
    /// Умножение цвета, уже умноженного на альфу, на то, что под ним. Точно, если под
    /// ним непрозрачно (кадр сцены); внутри прозрачного слоя часть без фона пропадает.
    Multiply,
    /// Экран для цвета, уже умноженного на альфу: `S + D − S·D`.
    Screen,
    /// Сложение цвета, уже умноженного на альфу.
    Add,
}

/// Что конвейер делает с трафаретом прохода.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StencilUse {
    /// Трафарет у прохода есть, но конвейер его не трогает.
    Ignore,
    /// Считает обороты контура для правила NonZero: треугольник в одну сторону +1, в
    /// другую −1. Цвет не пишет.
    CountNonZero,
    /// Считает чётность оборотов (EvenOdd): каждый треугольник переключает младший бит.
    /// Цвет не пишет.
    CountEvenOdd,
    /// Красит пиксели, где трафарет не ноль, и сразу обнуляет трафарет для следующей фигуры.
    Cover,
    /// Не трафарет, а глубина (формат без трафарета, например D32): ближнее закрывает
    /// дальнее. Глубина обратная (решение 0004): ближе — больше.
    Depth,
}

/// Трафарет прохода: формат картинки и что с ним делает конвейер.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stencil {
    pub format: vk::Format,
    pub usage: StencilUse,
}

/// Сборка конвейеров с запуска программы: сколько штук, сколько всего микросекунд и
/// самая долгая. При сборке видеодрайвер переводит шейдеры в код видеокарты; без его
/// кэша (первый запуск после обновления шейдеров) это секунды до появления окна.
static BUILT: AtomicU64 = AtomicU64::new(0);
static BUILD_MICROS: AtomicU64 = AtomicU64::new(0);
static SLOWEST_MICROS: AtomicU64 = AtomicU64::new(0);

/// Учесть сборку одного конвейера, начатую в `start`.
fn note_build(start: Instant) {
    let micros = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
    BUILT.fetch_add(1, Ordering::Relaxed);
    BUILD_MICROS.fetch_add(micros, Ordering::Relaxed);
    SLOWEST_MICROS.fetch_max(micros, Ordering::Relaxed);
}

/// Сборка конвейеров с запуска: штук, всего мс, самая долгая мс.
pub(crate) fn build_stats() -> (u64, f64, f64) {
    (
        BUILT.load(Ordering::Relaxed),
        BUILD_MICROS.load(Ordering::Relaxed) as f64 / 1000.0,
        SLOWEST_MICROS.load(Ordering::Relaxed) as f64 / 1000.0,
    )
}

/// Собирает графический конвейер: вершинный и пиксельный шейдер, вывод в одну картинку `format`.
pub(crate) fn graphics_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    vert_spv: &[u8],
    frag_spv: &[u8],
    format: vk::Format,
    blend: Blend,
    samples: vk::SampleCountFlags,
) -> Result<vk::Pipeline, GpuError> {
    graphics_pipeline_stencil(
        device, layout, vert_spv, frag_spv, format, blend, samples, None,
    )
}

/// Как [`graphics_pipeline`], но для прохода с трафаретом `stencil`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn graphics_pipeline_stencil(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    vert_spv: &[u8],
    frag_spv: &[u8],
    format: vk::Format,
    blend: Blend,
    samples: vk::SampleCountFlags,
    stencil: Option<Stencil>,
) -> Result<vk::Pipeline, GpuError> {
    graphics_pipeline_targets(
        device,
        layout,
        vert_spv,
        frag_spv,
        &[format],
        blend,
        samples,
        stencil,
    )
}

/// Как [`graphics_pipeline_stencil`], но с несколькими целями рисования `formats`
/// (SV_Target0, SV_Target1…, у всех одно смешивание `blend`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn graphics_pipeline_targets(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    vert_spv: &[u8],
    frag_spv: &[u8],
    formats: &[vk::Format],
    blend: Blend,
    samples: vk::SampleCountFlags,
    stencil: Option<Stencil>,
) -> Result<vk::Pipeline, GpuError> {
    let vert = create_shader(device, vert_spv)?;
    let frag = match create_shader(device, frag_spv) {
        Ok(f) => f,
        Err(e) => {
            // SAFETY: модуль создан выше и больше нигде не используется.
            unsafe { device.destroy_shader_module(vert, None) };
            return Err(e);
        }
    };

    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vert)
            .name(c"main"),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(frag)
            .name(c"main"),
    ];
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(samples);
    let usage = stencil.map(|s| s.usage);
    let counts = matches!(
        usage,
        Some(StencilUse::CountNonZero | StencilUse::CountEvenOdd)
    );
    let mut attachment =
        vk::PipelineColorBlendAttachmentState::default().color_write_mask(if counts {
            vk::ColorComponentFlags::empty()
        } else {
            vk::ColorComponentFlags::RGBA
        });
    use vk::BlendFactor as F;
    let factors = match blend {
        Blend::Opaque => None,
        Blend::Alpha => Some((F::SRC_ALPHA, F::ONE_MINUS_SRC_ALPHA)),
        Blend::Premultiplied => Some((F::ONE, F::ONE_MINUS_SRC_ALPHA)),
        Blend::Multiply => Some((F::DST_COLOR, F::ONE_MINUS_SRC_ALPHA)),
        Blend::Screen => Some((F::ONE, F::ONE_MINUS_SRC_COLOR)),
        Blend::Add => Some((F::ONE, F::ONE)),
    };
    if let Some((src, dst)) = factors {
        // Альфа у всех одна: доля покрытия складывается как при обычном наложении.
        attachment = attachment
            .blend_enable(true)
            .src_color_blend_factor(src)
            .dst_color_blend_factor(dst)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(F::ONE)
            .dst_alpha_blend_factor(F::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD);
    }
    let blend_attachment = vec![attachment; formats.len()];
    let blend_state =
        vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachment);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let mut rendering =
        vk::PipelineRenderingCreateInfo::default().color_attachment_formats(formats);
    match stencil {
        Some(s) if s.usage == StencilUse::Depth => {
            rendering = rendering.depth_attachment_format(s.format);
        }
        Some(s) => rendering = rendering.stencil_attachment_format(s.format),
        None => {}
    }
    let op = |pass: vk::StencilOp, compare: vk::CompareOp, write: u32| {
        vk::StencilOpState::default()
            .fail_op(vk::StencilOp::KEEP)
            .pass_op(pass)
            .depth_fail_op(vk::StencilOp::KEEP)
            .compare_op(compare)
            .compare_mask(0xff)
            .write_mask(write)
            .reference(0)
    };
    let (front, back) = match usage {
        Some(StencilUse::CountNonZero) => (
            op(
                vk::StencilOp::INCREMENT_AND_WRAP,
                vk::CompareOp::ALWAYS,
                0xff,
            ),
            op(
                vk::StencilOp::DECREMENT_AND_WRAP,
                vk::CompareOp::ALWAYS,
                0xff,
            ),
        ),
        Some(StencilUse::CountEvenOdd) => {
            let o = op(vk::StencilOp::INVERT, vk::CompareOp::ALWAYS, 0x01);
            (o, o)
        }
        Some(StencilUse::Cover) => {
            let o = op(vk::StencilOp::ZERO, vk::CompareOp::NOT_EQUAL, 0xff);
            (o, o)
        }
        Some(StencilUse::Ignore | StencilUse::Depth) | None => {
            let o = op(vk::StencilOp::KEEP, vk::CompareOp::ALWAYS, 0);
            (o, o)
        }
    };
    let depth = usage == Some(StencilUse::Depth);
    let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
        .stencil_test_enable(!matches!(
            usage,
            Some(StencilUse::Ignore | StencilUse::Depth) | None
        ))
        .depth_test_enable(depth)
        .depth_write_enable(depth)
        .depth_compare_op(vk::CompareOp::GREATER)
        .front(front)
        .back(back);

    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .color_blend_state(&blend_state)
        .depth_stencil_state(&depth_stencil)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);

    // SAFETY: все структуры живут до конца вызова, модули шейдеров валидны.
    let start = Instant::now();
    let result =
        unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) };
    note_build(start);
    // SAFETY: после создания конвейера модули шейдеров не нужны.
    unsafe {
        device.destroy_shader_module(vert, None);
        device.destroy_shader_module(frag, None);
    }
    match result {
        Ok(p) => Ok(p[0]),
        Err((_, result)) => Err(GpuError::Vulkan {
            what: "создание конвейера",
            result,
        }),
    }
}

/// Собирает вычислительный конвейер (6.6) из SPIR-V с точкой входа `main`.
pub(crate) fn compute_pipeline(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    spv: &[u8],
) -> Result<vk::Pipeline, GpuError> {
    let module = create_shader(device, spv)?;
    let stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::COMPUTE)
        .module(module)
        .name(c"main");
    let info = vk::ComputePipelineCreateInfo::default()
        .stage(stage)
        .layout(layout);
    // SAFETY: структуры живут до конца вызова, модуль шейдера валиден.
    let start = Instant::now();
    let result =
        unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &[info], None) };
    note_build(start);
    // SAFETY: после создания конвейера модуль не нужен.
    unsafe { device.destroy_shader_module(module, None) };
    match result {
        Ok(p) => Ok(p[0]),
        Err((_, result)) => Err(GpuError::Vulkan {
            what: "создание вычислительного конвейера",
            result,
        }),
    }
}

/// Начинает проход рисования в `view` с очисткой фоном и ставит область вывода на всю картинку.
/// Картинка уже должна быть в раскладке `COLOR_ATTACHMENT_OPTIMAL`.
///
/// # Safety
/// `cmd` в состоянии записи, `view` жив до конца выполнения команд.
pub(crate) unsafe fn begin_color_pass(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    view: vk::ImageView,
    extent: vk::Extent2D,
) {
    // SAFETY: условия те же, что у этой функции.
    unsafe { begin_color_pass_with(device, cmd, view, extent, CLEAR_COLOR) };
}

/// То же, что [`begin_color_pass`], но с очисткой цветом `clear` (например нулём для
/// маски, где фон означает «ничего не закрыто»).
///
/// # Safety
/// `cmd` в состоянии записи, `view` жив до конца выполнения команд.
pub(crate) unsafe fn begin_color_pass_with(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    view: vk::ImageView,
    extent: vk::Extent2D,
    clear: [f32; 4],
) {
    let attachments = [vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .clear_value(vk::ClearValue {
            color: vk::ClearColorValue { float32: clear },
        })];
    // SAFETY: условия описаны в контракте функции.
    unsafe { begin_rendering(device, cmd, &attachments, extent) };
}

/// То же, что [`begin_color_pass`], но без очистки: в картинке остаётся, что в ней было
/// (опыт Р3: тени из прошлого кадра, шейдер пишет только изменившиеся квадраты).
///
/// # Safety
/// `cmd` в состоянии записи, `view` жив до конца выполнения команд.
pub(crate) unsafe fn begin_color_pass_load(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    view: vk::ImageView,
    extent: vk::Extent2D,
) {
    let attachments = [vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .load_op(vk::AttachmentLoadOp::LOAD)
        .store_op(vk::AttachmentStoreOp::STORE)];
    // SAFETY: условия описаны в контракте функции.
    unsafe { begin_rendering(device, cmd, &attachments, extent) };
}

/// Проход рисования с глубиной (полигоны сцены «3D», 7.6ж): цвет в `view` очищается
/// цветом `clear`, глубина в `depth_view` — нулём (обратная глубина: ноль — дальше всего).
/// Обе картинки в раскладках целей рисования.
///
/// # Safety
/// `cmd` в состоянии записи, картинки живы до конца выполнения команд.
pub(crate) unsafe fn begin_depth_pass(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    view: vk::ImageView,
    depth_view: vk::ImageView,
    extent: vk::Extent2D,
    clear: [f32; 4],
) {
    // SAFETY: условие функции.
    unsafe { begin_depth_pass_targets(device, cmd, &[view], depth_view, extent, clear) }
}

/// Как [`begin_depth_pass`], но с несколькими целями рисования `views` (все очищаются
/// одним `clear`).
///
/// # Safety
/// Как у [`begin_depth_pass`].
pub(crate) unsafe fn begin_depth_pass_targets(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    views: &[vk::ImageView],
    depth_view: vk::ImageView,
    extent: vk::Extent2D,
    clear: [f32; 4],
) {
    // SAFETY: условие функции.
    unsafe { begin_depth_rendering(device, cmd, views, depth_view, extent, Some(clear), false) }
}

/// Проход рисования с глубиной в несколько целей (Кл.2). `clear` — очистить цели этим
/// цветом, а глубину нулём; `None` — продолжить рисовать поверх того, что в них уже есть.
/// `keep_depth` — сохранить глубину после прохода (её прочитает следующий проход).
///
/// # Safety
/// Как у [`begin_depth_pass`].
pub(crate) unsafe fn begin_depth_rendering(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    views: &[vk::ImageView],
    depth_view: vk::ImageView,
    extent: vk::Extent2D,
    clear: Option<[f32; 4]>,
    keep_depth: bool,
) {
    let load = if clear.is_some() {
        vk::AttachmentLoadOp::CLEAR
    } else {
        vk::AttachmentLoadOp::LOAD
    };
    let colors: Vec<vk::RenderingAttachmentInfo> = views
        .iter()
        .map(|&view| {
            vk::RenderingAttachmentInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(load)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: clear.unwrap_or_default(),
                    },
                })
        })
        .collect();
    let depth = vk::RenderingAttachmentInfo::default()
        .image_view(depth_view)
        .image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
        .load_op(load)
        .store_op(if keep_depth {
            vk::AttachmentStoreOp::STORE
        } else {
            vk::AttachmentStoreOp::DONT_CARE
        })
        .clear_value(vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 0.0,
                stencil: 0,
            },
        });
    let rendering = vk::RenderingInfo::default()
        .render_area(vk::Rect2D::default().extent(extent))
        .layer_count(1)
        .color_attachments(&colors)
        .depth_attachment(&depth);
    let viewport = vk::Viewport::default()
        .width(extent.width as f32)
        .height(extent.height as f32)
        .max_depth(1.0);
    // SAFETY: условия описаны в контракте функции.
    unsafe {
        device.cmd_begin_rendering(cmd, &rendering);
        device.cmd_set_viewport(cmd, 0, &[viewport]);
        device.cmd_set_scissor(cmd, 0, &[vk::Rect2D::default().extent(extent)]);
    }
}

/// Начинает проход сцены: цвет в `color_view` (очистка цветом `clear`). Если задан `resolve_view`,
/// в конце прохода точки MSAA усредняются в него, а `color_view` не сохраняется. Если задан
/// `stencil_view`, трафарет очищается нулём и после прохода не нужен. Все картинки в
/// раскладках целей рисования. Очистка, рисование (ножницы) и сведение MSAA только в
/// `area` (в пикселях картинки, по умолчанию `extent` от угла). Область вывода — кадр
/// размером `extent`; если картинка — кусочек кадра, начинающийся в пикселе `origin`, кадр
/// сдвигается на `-origin`.
///
/// # Safety
/// `cmd` в состоянии записи, картинки живы до конца выполнения команд.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn begin_scene_pass(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    color_view: vk::ImageView,
    resolve_view: Option<vk::ImageView>,
    stencil_view: Option<vk::ImageView>,
    extent: vk::Extent2D,
    origin: vk::Offset2D,
    area: Option<vk::Rect2D>,
    clear: [f32; 4],
) {
    let mut color = vk::RenderingAttachmentInfo::default()
        .image_view(color_view)
        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .clear_value(vk::ClearValue {
            color: vk::ClearColorValue { float32: clear },
        });
    if let Some(r) = resolve_view {
        color = color
            .resolve_mode(vk::ResolveModeFlags::AVERAGE)
            .resolve_image_view(r)
            .resolve_image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .store_op(vk::AttachmentStoreOp::DONT_CARE);
    }
    let colors = [color];
    let stencil = stencil_view.map(|v| {
        vk::RenderingAttachmentInfo::default()
            .image_view(v)
            .image_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .clear_value(vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 0.0,
                    stencil: 0,
                },
            })
    });
    let area = area.unwrap_or(vk::Rect2D::default().extent(extent));
    let mut rendering = vk::RenderingInfo::default()
        .render_area(area)
        .layer_count(1)
        .color_attachments(&colors);
    if let Some(s) = stencil.as_ref() {
        rendering = rendering.stencil_attachment(s);
    }
    // Картинка может быть кусочком кадра, начинающимся в пикселе кадра `origin`:
    // область вывода сдвигается так, чтобы фигуры легли в неё на свои места.
    let viewport = vk::Viewport::default()
        .x(-origin.x as f32)
        .y(-origin.y as f32)
        .width(extent.width as f32)
        .height(extent.height as f32)
        .max_depth(1.0);
    // SAFETY: условия описаны в контракте функции.
    unsafe {
        device.cmd_begin_rendering(cmd, &rendering);
        device.cmd_set_viewport(cmd, 0, &[viewport]);
        device.cmd_set_scissor(cmd, 0, &[area]);
    }
}

/// Начинает рисование в `attachments` и ставит область вывода на всю картинку.
///
/// # Safety
/// `cmd` в состоянии записи, картинки живы до конца выполнения команд.
unsafe fn begin_rendering(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    attachments: &[vk::RenderingAttachmentInfo],
    extent: vk::Extent2D,
) {
    let area = vk::Rect2D::default().extent(extent);
    let rendering = vk::RenderingInfo::default()
        .render_area(area)
        .layer_count(1)
        .color_attachments(attachments);
    let viewport = vk::Viewport::default()
        .width(extent.width as f32)
        .height(extent.height as f32)
        .max_depth(1.0);
    // SAFETY: условия описаны в контракте функции.
    unsafe {
        device.cmd_begin_rendering(cmd, &rendering);
        device.cmd_set_viewport(cmd, 0, &[viewport]);
        device.cmd_set_scissor(cmd, 0, &[area]);
    }
}

fn create_shader(device: &ash::Device, spv: &[u8]) -> Result<vk::ShaderModule, GpuError> {
    let code = ash::util::read_spv(&mut Cursor::new(spv)).map_err(|_| GpuError::Vulkan {
        what: "чтение SPIR-V",
        result: vk::Result::ERROR_INITIALIZATION_FAILED,
    })?;
    let info = vk::ShaderModuleCreateInfo::default().code(&code);
    // SAFETY: code — корректный SPIR-V, собранный glslangValidator.
    unsafe { device.create_shader_module(&info, None) }.ctx("модуль шейдера")
}

/// Барьер смены раскладки изображения цвета (synchronization2).
#[allow(clippy::too_many_arguments)]
pub(crate) fn image_barrier(
    image: vk::Image,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags2,
    src_access: vk::AccessFlags2,
    dst_stage: vk::PipelineStageFlags2,
    dst_access: vk::AccessFlags2,
) -> vk::ImageMemoryBarrier2<'static> {
    vk::ImageMemoryBarrier2::default()
        .image(image)
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_stage_mask(src_stage)
        .src_access_mask(src_access)
        .dst_stage_mask(dst_stage)
        .dst_access_mask(dst_access)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .subresource_range(color_range())
}

/// Вся картинка формата `format`: цвет, или глубина и трафарет у таких форматов.
pub(crate) fn full_range(format: vk::Format) -> vk::ImageSubresourceRange {
    let aspect = match format {
        vk::Format::S8_UINT => vk::ImageAspectFlags::STENCIL,
        vk::Format::D16_UNORM_S8_UINT
        | vk::Format::D24_UNORM_S8_UINT
        | vk::Format::D32_SFLOAT_S8_UINT => {
            vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL
        }
        vk::Format::D16_UNORM | vk::Format::D32_SFLOAT | vk::Format::X8_D24_UNORM_PACK32 => {
            vk::ImageAspectFlags::DEPTH
        }
        _ => vk::ImageAspectFlags::COLOR,
    };
    vk::ImageSubresourceRange::default()
        .aspect_mask(aspect)
        .level_count(1)
        .layer_count(1)
}

pub(crate) fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1)
}
