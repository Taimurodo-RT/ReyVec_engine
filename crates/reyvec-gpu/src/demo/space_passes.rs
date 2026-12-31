//! Проходы кадра сцены «3D» (и 2.5D-вида): лучи, края, тени, свет, вывод.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Кадр, где нет ничего, кроме сцены «3D» (2.5D-вид уровня, 7.20а): ни векторов, ни
    /// SDF-предметов, ни спрайтов, ни частиц. Тогда картинка сцены с MSAA, её сведение и
    /// копирование в окно не нужны: при уменьшенном разрешении 3D «вывод» растягивает
    /// освещённую картинку «3D» прямо в окно, при 100 % «освещение 3D» красит окно само.
    /// Сглаживать MSAA в таком кадре нечего — один треугольник на весь экран.
    pub(super) fn direct_space(&self, frame: FrameData) -> bool {
        #[cfg(test)]
        if self.space3d.no_direct {
            return false;
        }
        frame.scene == DemoScene::Space
            && frame.vector.is_none()
            && frame.object_count == 0
            && frame.sprite_count == 0
            && self
                .particles2d
                .particle_steps
                .iter()
                .all(|f| f.span.count == 0)
            && self.space3d.space_present != vk::Pipeline::null()
            && self.space3d.space_shade_present != vk::Pipeline::null()
    }

    /// Проход «вывод» прямого вывода «3D» (7.20а, только при уменьшенном разрешении 3D):
    /// растяжение картинки «цвет 3D» с шумом против полос прямо в окно, одним треугольником.
    pub(super) fn add_direct_output<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        color: ImageHandle,
        bloom: Option<ImageHandle>,
        target: ImageHandle,
    ) {
        let layout = bindless.pipeline_layout;
        let flags = (u32::from(self.light2d.dither) * SPACE_FLAG_DITHER)
            | (u32::from(bloom.is_some()) * UPSCALE_FLAG_GLOW)
            | self.upscale_flags();
        let mut uses = vec![(color, Access::Sampled), (target, Access::ColorAttachment)];
        if let Some(b) = bloom {
            uses.push((b, Access::Sampled));
        }
        graph.add_pass("вывод", &uses, move |p| {
            let push = space_push(
                &frame.space_camera,
                frame.extent,
                frame.time,
                frame.space_address,
                SpaceSlots {
                    target: p.texture(color),
                    cone: bloom.map_or(0, |b| p.texture(b)),
                    ..SpaceSlots::default()
                },
                flags,
            );
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл картинку «цвет 3D» в чтение, а окно в цель рисования;
            // конвейер и буфер сцены этого кадра живы, пока кадр рисуется.
            unsafe {
                begin_color_pass(d, cmd, p.view(target), p.extent(target));
                bindless.bind(d, cmd);
                d.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.space3d.space_present,
                );
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        });
    }

    /// Шумодав режима «качество» (путь ReSTIR, шаг 5, raymarch_denoise.slang): свет `light`
    /// копится по времени (память — буфер `path.history`), потом размывается с оглядкой на
    /// края (SVGF, DENOISE_PASSES проходов с шагом 1, 2, 4…) и умножается на цвет первой
    /// точки `albedo` с дымкой в картинку `out`. Без памяти (шумодав выключен, свет разделён
    /// ради ReSTIR GI) — только сборка.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_denoise_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        path: crate::path_ref::PathFrame,
        gbuffer: ImageHandle,
        light: ImageHandle,
        albedo: ImageHandle,
        out: ImageHandle,
    ) {
        let layout = bindless.pipeline_layout;
        let camera = frame.space_camera;
        let ext = frame.space_extent;
        let pipeline = self.space3d.space_denoise;
        // (имя, вход, выход, вид прохода и шаг)
        let mut steps = Vec::new();
        let mut from = light;
        // Без шумодава (path.history == 0, а свет разделён ради ReSTIR GI) — только сборка.
        let passes = if path.history != 0 {
            let timed = graph.create("свет 3D: время", ext, SPACE_COLOR_FORMAT);
            steps.push(("шумодав: время", light, timed, DENOISE_TEMPORAL));
            from = timed;
            DENOISE_PASSES
        } else {
            0
        };
        for k in 0..passes {
            let to = graph.create("свет 3D: размытый", ext, SPACE_COLOR_FORMAT);
            steps.push((
                "шумодав: размытие",
                from,
                to,
                DENOISE_ATROUS | (1 << k) << 8,
            ));
            from = to;
        }
        steps.push(("шумодав: сборка", from, out, DENOISE_COMPOSE));
        for (name, src, dst, flags) in steps {
            let compose = flags == DENOISE_COMPOSE;
            let mut uses = vec![
                (gbuffer, Access::ComputeSampled),
                (src, Access::ComputeSampled),
                (dst, Access::ComputeWrite),
            ];
            if compose {
                uses.push((albedo, Access::ComputeSampled));
            }
            let temporal = flags == DENOISE_TEMPORAL;
            graph.add_pass(name, &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: if compose { p.texture(albedo) } else { 0 },
                        target: p.storage(dst),
                        cone: p.texture(src),
                        meshes: path.count,
                        edges: path.history,
                    },
                    flags,
                );
                // Память читал и писал этот же проход прошлого кадра.
                let order = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл входы в чтение, а выход в запись; буфер памяти
                // удаляется только отложенно, барьер упорядочивает его с прошлым кадром;
                // буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    if temporal {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&order),
                        );
                    }
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
        }
    }

    /// Проходы сцены «3D» до освещения: лучи, тени, края и (при уменьшенном разрешении или
    /// прямом выводе в окно `direct`, 7.20а) освещение. Оно красит свою картинку «цвет 3D»,
    /// а при прямом выводе и разрешении 100 % — сразу окно (с шумом против полос).
    /// Возвращает буфер геометрии, тени, края и картинку «цвет 3D», если она есть.
    pub(super) fn add_space_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        direct: Option<ImageHandle>,
    ) -> SpacePasses {
        let layout = bindless.pipeline_layout;
        let camera = frame.space_camera;
        let ext = frame.space_extent;
        // Куски поля уровня, перепечённые в этом кадре (7.18г), — до всех лучей кадра.
        if let Some(patch) = &self.level25d.level_patch {
            graph.add_pass("правка поля уровня", &[], move |p| {
                // SAFETY: проход вне рисования; картинки поля живы, пока поле готово
                // (удаляются отложенно), буфер-источник — до конца кадра.
                unsafe {
                    crate::resources::record_texture_patches(
                        p.device,
                        p.cmd,
                        patch.src,
                        &patch.images,
                    );
                }
            });
        }
        // Запечённое поле расстояний (7.10б): кубики у сдвинутых предметов и вошедшие
        // в слои при полёте камеры — до всех лучей кадра.
        if let Some(field) = frame.space_field {
            let bake = self.space3d.space_field_bake;
            let copies = self.space3d.space_field.copies.clone();
            graph.add_pass("поле", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер жив, пока жива сцена; буферы
                // поля и задания кадра живы, пока кадр выполняется.
                unsafe {
                    crate::field::SpaceField::record_bake(
                        p.device, p.cmd, bindless, layout, bake, &field,
                    );
                }
            });
            // Отдельным проходом, чтобы замер видеокарты делил расчёт и копирование (С.0е).
            graph.add_pass("поле: в слои", &[], move |p| {
                // SAFETY: проход вне рисования, сразу после «поле»; буфер и слои поля
                // живы, пока кадр выполняется.
                unsafe {
                    crate::field::SpaceField::record_copy(p.device, p.cmd, &field, &copies);
                }
            });
        }
        // Замер фильтра (опыт Р4): одна и та же работа обычными и тензорными ядрами.
        if let Some(bench) = frame.space_bench {
            let plain = self.space3d.bench_plain;
            graph.add_pass("фильтр: обычные ядра", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер и буферы замера живы (удаляются
                // отложенно).
                unsafe {
                    crate::tensor_bench::TensorBench::record(
                        p.device, p.cmd, layout, plain, &bench, false,
                    );
                }
            });
            let tensor = self.space3d.bench_tensor;
            if tensor != vk::Pipeline::null() {
                graph.add_pass("фильтр: тензорные ядра", &[], move |p| {
                    // SAFETY: как у прохода выше.
                    unsafe {
                        crate::tensor_bench::TensorBench::record(
                            p.device, p.cmd, layout, tensor, &bench, true,
                        );
                    }
                });
            }
        }
        // Кэш солнца (опыт Р2): квадраты карты неподвижного — до теней и краёв.
        if let Some(sun) = frame.space_sun {
            let bake = self.space3d.space_sun_bake;
            let envelope = self.space3d.space_sun_envelope;
            graph.add_pass("кэш солнца", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер жив, пока жива сцена; картинка и
                // буферы кэша удаляются отложенно, после конца кадра.
                unsafe {
                    crate::sun_cache::SunCache::record(
                        p.device, p.cmd, bindless, layout, bake, envelope, &sun,
                    );
                }
            });
        }
        // Эталон 3D: вместо всех проходов — трассировка путей, сумма копится в буфере.
        if let Some(path) = frame.space_path.filter(|p| !p.live) {
            let out = graph.create("эталон 3D", ext, SPACE_COLOR_FORMAT);
            let pipeline = self.space3d.space_path;
            graph.add_pass(
                "эталон 3D",
                &[(out, Access::ComputeWrite)],
                move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            target: p.storage(out),
                            meshes: path.count,
                            edges: path.sums,
                            ..SpaceSlots::default()
                        },
                        path.bounces,
                    );
                    // Сумму читал и писал этот же проход прошлого кадра.
                    let order = [vk::MemoryBarrier2::default()
                        .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                        .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                        .dst_access_mask(
                            vk::AccessFlags2::SHADER_STORAGE_READ
                                | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                        )];
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинку в запись; буфер суммы удаляется только
                    // отложенно, буфер сцены этого кадра жив, пока кадр рисуется; барьер
                    // упорядочивает сумму с прошлым кадром.
                    unsafe {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&order),
                        );
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                },
            );
            return (out, out, None, Some(out), None, None, None);
        }
        // Предварительное шагание конусами (7.8): точка на квадрат 8×8 пикселей.
        let tiles = vk::Extent2D {
            width: ext.width.div_ceil(CONE_TILE),
            height: ext.height.div_ceil(CONE_TILE),
        };
        let cone = graph.create("конусы 3D", tiles, CONE_FORMAT);
        graph.add_pass(
            "лучи 3D грубо",
            &[(cone, Access::ColorAttachment)],
            move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots::default(),
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинку конусов в цель рисования; буфер сцены
                // и буфер счётчиков этого кадра живы, пока кадр рисуется.
                unsafe {
                    // Первый проход лучей кадра: счётчики (7.18д2) — с нуля.
                    if let Some((_, buffer, _)) = frame.space_counters {
                        crate::counters::record_reset(d, cmd, buffer);
                    }
                    begin_color_pass(d, cmd, p.view(cone), tiles);
                    bindless.bind(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_cone, |c| c.0.cone);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            },
        );
        // Полигональные модели (7.6ж): растеризация с глубиной в свой буфер геометрии
        // той же раскладки. «Реймарчинг» не шагает дальше них и берёт их точку, если
        // луч ни во что не попал раньше.
        //
        // С образцами MSAA (7.18е2) по числу лучей краёв: каждый луч края берёт свой
        // образец, и край призмы получает столько же ступеней, сколько край формы SDF.
        let pairs = ext != frame.extent;
        #[cfg(not(test))]
        let mesh_counts = self.space3d.mesh_counts;
        #[cfg(test)]
        let mesh_counts = if self.space3d.no_mesh_msaa {
            vk::SampleCountFlags::empty()
        } else {
            self.space3d.mesh_counts
        };
        let (mesh_msaa, mesh_flags) = if frame.space_edges.is_some() {
            mesh_samples(mesh_counts, pairs)
        } else {
            (Msaa::Off, 0)
        };
        let mesh_pipeline = match mesh_msaa {
            Msaa::X2 => self.space3d.space_mesh_ms[0],
            Msaa::X4 => self.space3d.space_mesh_ms[1],
            _ => self.space3d.space_mesh,
        };
        let (mesh_msaa, mesh_flags, mesh_pipeline) = if mesh_pipeline == vk::Pipeline::null() {
            (Msaa::Off, 0, self.space3d.space_mesh)
        } else {
            (mesh_msaa, mesh_flags, mesh_pipeline)
        };
        // Текстуры цвета (8.14б2): тот же проход с второй целью «цвет полигонов 3D».
        let color_pipeline = match mesh_msaa {
            Msaa::X2 => self.space3d.space_mesh_color[1],
            Msaa::X4 => self.space3d.space_mesh_color[2],
            _ => self.space3d.space_mesh_color[0],
        };
        let textured = frame.space_textured && color_pipeline != vk::Pipeline::null();
        let shape_draws = if frame.scene == DemoScene::Space {
            self.space3d.shape_draws.clone()
        } else {
            Vec::new()
        };
        // Модели из файлов на видеокарте (С.9е): своими вызовами, места с битом
        // MODEL_INSTANCE.
        let model_draws = if frame.space_models {
            self.space3d.model_draws.clone()
        } else {
            Vec::new()
        };
        // Кусочки моделей (Кл.1): видеокарта сама пишет список рисования моделей из
        // файлов — какие куски видны. Тогда «полигоны 3D» рисуют модели по нему.
        let clusters = frame.space_clusters.filter(|_| frame.space_models);
        if let Some(c) = clusters {
            let pipeline = self.space3d.space_model_cull;
            graph.add_pass("кусочки моделей", &[], move |p| {
                // Пирамида глубины прошлого кадра (Кл.2): адрес половинками в двух словах.
                let hiz = c.hiz.map_or(0, |h| h.address);
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        edges: c.address,
                        gbuffer: hiz as u32,
                        shadows: (hiz >> 32) as u32,
                        ..SpaceSlots::default()
                    },
                    0,
                );
                // Список этой ячейки в прошлый раз читали рисование и копия заголовка;
                // пирамиду (Кл.2) в прошлом кадре строил вычислительный шейдер.
                let before_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(
                        vk::PipelineStageFlags2::DRAW_INDIRECT
                            | vk::PipelineStageFlags2::COPY
                            | vk::PipelineStageFlags2::COMPUTE_SHADER,
                    )
                    .src_access_mask(
                        vk::AccessFlags2::INDIRECT_COMMAND_READ
                            | vk::AccessFlags2::TRANSFER_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::CLEAR | vk::PipelineStageFlags2::COMPUTE_SHADER,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::TRANSFER_WRITE | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let after_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::CLEAR)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let after = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::DRAW_INDIRECT | vk::PipelineStageFlags2::COPY,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::INDIRECT_COMMAND_READ | vk::AccessFlags2::TRANSFER_READ,
                    )];
                let copy = [vk::BufferCopy::default().size(4 * u64::from(CLUSTER_HEADER_WORDS))];
                let to_host = [vk::BufferMemoryBarrier2::default()
                    .buffer(c.counts)
                    .size(vk::WHOLE_SIZE)
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                    .dst_access_mask(vk::AccessFlags2::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: проход вне рисования; список и буфер его заголовка удаляются
                // только отложенно, буфер сцены этого кадра жив, пока кадр рисуется;
                // барьеры упорядочивают список с прошлым кадром ячейки и с рисованием.
                unsafe {
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&before_reset),
                    );
                    d.cmd_fill_buffer(cmd, c.list, 0, 4 * u64::from(CLUSTER_HEADER_WORDS), 0);
                    if let Some(h) = c.hiz.filter(|h| h.reset) {
                        // Новый буфер пирамиды: «не построена», пока её не построят.
                        d.cmd_fill_buffer(cmd, h.buffer, 0, 4 * crate::hiz::HEADER_WORDS as u64, 0);
                    }
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after_reset),
                    );
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, c.slots.div_ceil(64), 1, 1);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after),
                    );
                    // С отсевом закрытых заголовок копирует второй проход.
                    if c.hiz.is_none() {
                        d.cmd_copy_buffer(cmd, c.list, c.counts, &copy);
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
                        );
                    }
                }
            });
        }
        let meshes =
            (frame.space_vertices > 0 || frame.space_shapes || frame.space_models).then(|| {
                let samples = mesh_msaa.samples();
                let meshes = graph.create_multisampled("полигоны 3D", ext, MESH_FORMAT, samples);
                let colors = textured.then(|| {
                    graph.create_multisampled("цвет полигонов 3D", ext, MESH_COLOR_FORMAT, samples)
                });
                let depth = graph.create_multisampled(
                    "глубина полигонов 3D",
                    ext,
                    MESH_DEPTH_FORMAT,
                    samples,
                );
                let mut uses = vec![
                    (meshes, Access::ColorAttachment),
                    (depth, Access::StencilAttachment),
                ];
                if let Some(c) = colors {
                    uses.push((c, Access::ColorAttachment));
                }
                let mesh_pipeline = if colors.is_some() {
                    color_pipeline
                } else {
                    mesh_pipeline
                };
                graph.add_pass("полигоны 3D", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots::default(),
                        0,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинки в цели рисования; буфер сцены
                    // этого кадра жив, пока кадр рисуется.
                    unsafe {
                        // Нули: бит попадания упакованной точки — 0 (pack_mesh). Цвет
                        // полигонов читается только там, где полигоны есть.
                        let views: &[vk::ImageView] = match colors {
                            Some(c) => &[p.view(meshes), p.view(c)],
                            None => &[p.view(meshes)],
                        };
                        // С отсевом закрытых (Кл.2) глубину прочитает «пирамида глубины».
                        let keep = clusters.is_some_and(|c| c.hiz.is_some());
                        crate::pipeline::begin_depth_rendering(
                            d,
                            cmd,
                            views,
                            p.view(depth),
                            ext,
                            Some([0.0, 0.0, 0.0, 0.0]),
                            keep,
                        );
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, mesh_pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        if frame.space_vertices > 0 {
                            d.cmd_draw(cmd, frame.space_vertices, 1, 0, 0);
                        }
                        // Сетки из форм (8.20б): место 0 — модели, у сеток места с 1.
                        for &[first, count, instances, first_instance] in &shape_draws {
                            d.cmd_draw(cmd, count, instances, first, first_instance);
                        }
                        match clusters {
                            // Список кусков: окно на кусок, у отброшенных — ноль вершин.
                            // Порциями: Vulkan обещает не меньше 65 535 команд за вызов.
                            Some(c) => {
                                let mut done = 0u32;
                                while done < c.slots {
                                    let n = (c.slots - done).min(65_535);
                                    let offset =
                                        4 * u64::from(CLUSTER_HEADER_WORDS) + 16 * u64::from(done);
                                    d.cmd_draw_indirect(cmd, c.list, offset, n, 16);
                                    done += n;
                                }
                            }
                            None => {
                                for &[first, count, instances, first_instance] in &model_draws {
                                    d.cmd_draw(cmd, count, instances, first, first_instance);
                                }
                            }
                        }
                        d.cmd_end_rendering(cmd);
                    }
                });
                if let Some((c, hiz)) = clusters.and_then(|c| c.hiz.map(|h| (c, h))) {
                    self.add_model_late_passes(
                        graph,
                        bindless,
                        frame,
                        &camera,
                        ext,
                        c,
                        hiz,
                        depth,
                        meshes,
                        colors,
                        mesh_pipeline,
                        mesh_msaa.samples(),
                    );
                }
                (meshes, colors)
            });
        // Полигоны и их цвет (8.14б2), если в кадре есть текстуры.
        let tint = meshes.and_then(|(m, c)| c.map(|c| (m, c)));
        let meshes = meshes.map(|(m, _)| m);
        // Флаги чтения полигонов для «реймарчинга» и «краёв 3D».
        let mesh_bits = if meshes.is_some() {
            SPACE_FLAG_MESHES | mesh_flags
        } else {
            0
        };
        // Для освещения с текстурами (8.14б2): какие образцы полигонов есть, и что их цвет
        // — в старших 16 битах номера полигонов (tint_slot).
        let tint_bits = if tint.is_some() {
            SPACE_FLAG_MESHES | mesh_flags | SPACE_FLAG_MESH_COLOR
        } else {
            0
        };
        let gbuffer = graph.create("буфер геометрии 3D", ext, GBUFFER_FORMAT);
        if frame.space_compute {
            // Опыт 7.6м: те же лучи вычислительным шейдером, прямо в картинку буфера
            // геометрии (её читают тени и освещение как обычно).
            let mut uses = vec![
                (cone, Access::ComputeSampled),
                (gbuffer, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("реймарчинг", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        target: p.storage(gbuffer),
                        cone: p.texture(cone),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        ..SpaceSlots::default()
                    },
                    mesh_bits,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл конусы (и полигоны) в чтение, буфер геометрии в
                // запись; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_march_compute, |c| c.0.march_compute);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
        } else {
            let mut march_uses = vec![(cone, Access::Sampled), (gbuffer, Access::ColorAttachment)];
            if let Some(m) = meshes {
                march_uses.push((m, Access::Sampled));
            }
            graph.add_pass("реймарчинг", &march_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        cone: p.texture(cone),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        ..SpaceSlots::default()
                    },
                    mesh_bits,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в цель рисования; буфер сцены
                // этого кадра жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(gbuffer), ext);
                    bindless.bind(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_march, |c| c.0.march);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            });
        }
        // Режим «качество» (путь ReSTIR, шаг 2): от точки буфера геометрии — путь света,
        // по одному на пиксель; тени, отражения и освещение быстрого режима не нужны.
        if let Some(path) = frame.space_path.filter(|p| p.live) {
            let out = graph.create("путь 3D", ext, SPACE_COLOR_FORMAT);
            let pipeline = self.space3d.space_path;
            let uses = [
                (gbuffer, Access::ComputeSampled),
                (out, Access::ComputeWrite),
            ];
            // Запасы читают и пишут оба прохода, этот кадр и прошлый: барьер перед каждым.
            let order = || {
                [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )]
            };
            if let Some(clear) = path.cache {
                // Кэш света (шаг 5б): добавленное прошлым кадром — в среднее, старое —
                // освободить; картинка — только для размера (от него зависит, где таблица).
                let restir = self.space3d.space_restir;
                let flags = CACHE_RESOLVE | if clear { CACHE_CLEAR } else { 0 };
                graph.add_pass(
                    "кэш света: сводка",
                    &[(out, Access::ComputeWrite)],
                    move |p| {
                        let push = space_push(
                            &camera,
                            ext,
                            frame.time,
                            frame.space_address,
                            SpaceSlots {
                                target: p.storage(out),
                                meshes: path.count,
                                edges: path.sums,
                                ..SpaceSlots::default()
                            },
                            flags,
                        );
                        let barrier = order();
                        let (d, cmd) = (p.device, p.cmd);
                        // SAFETY: буфер запасов удаляется только отложенно, барьер упорядочивает
                        // таблицу с «путём 3D» прошлого кадра; буфер сцены этого кадра жив.
                        unsafe {
                            d.cmd_pipeline_barrier2(
                                cmd,
                                &vk::DependencyInfo::default().memory_barriers(&barrier),
                            );
                            bindless.bind_compute(d, cmd);
                            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                            d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                            d.cmd_dispatch(cmd, CACHE_ROW / 8, CACHE_ENTRIES / CACHE_ROW / 8, 1);
                        }
                    },
                );
            }
            if path.restir {
                let restir = self.space3d.space_restir;
                graph.add_pass("ReSTIR: кандидаты", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: p.texture(gbuffer),
                            target: p.storage(out),
                            meshes: path.count,
                            edges: path.sums,
                            ..SpaceSlots::default()
                        },
                        0,
                    );
                    let barrier = order();
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл буфер геометрии в чтение; буфер запасов удаляется
                    // только отложенно, буфер сцены этого кадра жив, пока кадр рисуется;
                    // барьер упорядочивает запасы с прошлым кадром.
                    unsafe {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&barrier),
                        );
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                });
            }
            // С шумодавом (шаг 5) и с ReSTIR GI (шаг 4) путь пишет свет без цвета первой
            // точки и отдельно цвет с дымкой; картинку собирает «шумодав: сборка».
            let denoise = path.history != 0;
            let split = (denoise || path.gi).then(|| {
                (
                    graph.create("свет 3D", ext, SPACE_COLOR_FORMAT),
                    graph.create("цвет первой точки 3D", ext, SPACE_COLOR_FORMAT),
                )
            });
            let mut path_uses = vec![(gbuffer, Access::ComputeSampled)];
            match split {
                Some((light, albedo)) => {
                    path_uses.push((light, Access::ComputeWrite));
                    path_uses.push((albedo, Access::ComputeWrite));
                }
                None => path_uses.push((out, Access::ComputeWrite)),
            }
            let flags = path.bounces
                | PATH_LIVE
                | if path.restir { PATH_RESTIR } else { 0 }
                | if path.gi { PATH_GI } else { 0 }
                | if path.cache.is_some() { PATH_CACHE } else { 0 }
                | if path.gi_quarter { PATH_GI_QUARTER } else { 0 }
                | if split.is_some() { PATH_SPLIT } else { 0 }
                // Кэш солнца (R5е): та же карта, что у «теней 3D», картинка вне графа.
                | frame
                    .space_sun
                    .filter(|s| s.ready)
                    .map_or(0, |s| PATH_SUN_STATIC | (s.slot << 16));
            graph.add_pass("путь 3D", &path_uses, move |p| {
                let (target, aux) = match split {
                    Some((light, albedo)) => (p.storage(light), p.storage(albedo)),
                    None => (p.storage(out), 0),
                };
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        target,
                        cone: aux,
                        meshes: path.count,
                        edges: path.sums,
                        ..SpaceSlots::default()
                    },
                    flags,
                );
                let barrier = order();
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в чтение, а картинку в запись; буфер
                // сцены этого кадра жив, пока кадр рисуется; буфер запасов (если есть)
                // удаляется только отложенно, барьер упорядочивает его с «кандидатами».
                unsafe {
                    if path.restir || path.gi || path.cache.is_some() {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&barrier),
                        );
                    }
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(
                        cmd,
                        ext.width.div_ceil(16) * 2,
                        ext.height.div_ceil(16) * 2,
                        1,
                    );
                }
            });
            if let Some((mut light, albedo)) = split {
                if path.gi {
                    // ReSTIR GI: запасы соседей, луч видимости, свет — к свету пути.
                    let gathered = graph.create("свет 3D: с отражённым", ext, SPACE_COLOR_FORMAT);
                    let uses = [
                        (gbuffer, Access::ComputeSampled),
                        (light, Access::ComputeSampled),
                        (gathered, Access::ComputeWrite),
                    ];
                    let restir = self.space3d.space_restir;
                    graph.add_pass("ReSTIR GI: соседи", &uses, move |p| {
                        let push = space_push(
                            &camera,
                            ext,
                            frame.time,
                            frame.space_address,
                            SpaceSlots {
                                gbuffer: p.texture(gbuffer),
                                target: p.storage(gathered),
                                cone: p.texture(light),
                                meshes: path.count,
                                edges: path.sums,
                                ..SpaceSlots::default()
                            },
                            RESTIR_GI_NEIGHBORS,
                        );
                        let barrier = order();
                        let (d, cmd) = (p.device, p.cmd);
                        // SAFETY: граф перевёл буфер геометрии и свет пути в чтение, а выход
                        // в запись; буфер запасов удаляется только отложенно, барьер
                        // упорядочивает его с «путём 3D»; буфер сцены этого кадра жив.
                        unsafe {
                            d.cmd_pipeline_barrier2(
                                cmd,
                                &vk::DependencyInfo::default().memory_barriers(&barrier),
                            );
                            bindless.bind_compute(d, cmd);
                            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                            d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                            d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                        }
                    });
                    light = gathered;
                }
                self.add_denoise_passes(graph, bindless, frame, path, gbuffer, light, albedo, out);
            }
            return (gbuffer, out, None, Some(out), None, None, None);
        }
        // Детали точек со сплошным материалом on: Part (0028): свой короткий проход, чтобы
        // освещение и края не искали деталь по сцене в каждом пикселе (на 5080 это
        // втрое удорожало освещение сцены «материалы»).
        let parts = self.space_parts_for(frame.space_solid).map(|pipeline| {
            let parts = graph.create("детали 3D", ext, GBUFFER_FORMAT);
            let uses = [
                (gbuffer, Access::ComputeSampled),
                (parts, Access::ComputeWrite),
            ];
            graph.add_pass("детали 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        target: p.storage(parts),
                        ..SpaceSlots::default()
                    },
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в чтение, картинку деталей в
                // запись; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
            parts
        });
        // Тени и затенение в углах (7.4): мягкие, поэтому в половинном разрешении —
        // точка на квадрат 2×2 пикселя, вчетверо меньше лучей (7.6б). «Сцена»
        // растягивает их обратно с оглядкой на глубину и нормаль.
        let half = vk::Extent2D {
            width: ext.width.div_ceil(2),
            height: ext.height.div_ceil(2),
        };
        // Карты теней ламп от треугольников (7.9б): квадраты рядом в одной картинке.
        let (sun_draws, lamp_draws) = if frame.space_sun_maps > 0 {
            (
                self.space3d.sun_draws.clone(),
                self.space3d.lamp_draws.clone(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        // Модели из файлов (С.9е) по квадратам карт: лампы, потом солнце.
        let model_map_draws = if frame.space_models {
            self.space3d.model_map_draws.clone()
        } else {
            Vec::new()
        };
        let shadow_maps = (frame.space_shadow_maps > 0 || frame.space_sun_maps > 0).then(|| {
            let lamps = frame.space_shadow_maps;
            let count = lamps + frame.space_sun_maps;
            let size = vk::Extent2D {
                width: SHADOW_MAP_SIZE * count,
                height: SHADOW_MAP_SIZE,
            };
            let maps = graph.create("карты теней ламп", size, SHADOW_MAP_FORMAT);
            let depth = graph.create("глубина карт теней", size, MESH_DEPTH_FORMAT);
            graph.add_pass(
                "карты теней ламп",
                &[
                    (maps, Access::ColorAttachment),
                    (depth, Access::StencilAttachment),
                ],
                move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots::default(),
                        0,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинки в цели рисования; буфер сцены
                    // этого кадра жив, пока кадр рисуется.
                    unsafe {
                        begin_depth_pass(
                            d,
                            cmd,
                            p.view(maps),
                            p.view(depth),
                            size,
                            [1e9, 0.0, 0.0, 0.0],
                        );
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.space3d.space_mesh_shadow,
                        );
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        // Экземпляр: квадрат карты — с 20-го бита, место сетки — ниже
                        // (mesh_shadow.slang).
                        for k in 0..count {
                            let viewport = vk::Viewport::default()
                                .x((k * SHADOW_MAP_SIZE) as f32)
                                .width(SHADOW_MAP_SIZE as f32)
                                .height(SHADOW_MAP_SIZE as f32)
                                .max_depth(1.0);
                            d.cmd_set_viewport(cmd, 0, &[viewport]);
                            if frame.space_vertices > 0 {
                                d.cmd_draw(cmd, frame.space_vertices, 1, 0, k << 20);
                            }
                            // Сетки из форм: в квадраты ламп сцены «3D» и солнца.
                            let draws = match k.checked_sub(lamps) {
                                Some(c) => sun_draws.get(c as usize),
                                None => lamp_draws.get(k as usize),
                            };
                            let models = model_map_draws.get(k as usize);
                            for draws in draws.into_iter().chain(models) {
                                for &[first, count, instances, first_instance] in draws {
                                    d.cmd_draw(
                                        cmd,
                                        count,
                                        instances,
                                        first,
                                        (k << 20) | first_instance,
                                    );
                                }
                            }
                        }
                        d.cmd_end_rendering(cmd);
                    }
                },
            );
            maps
        });
        // Флаг и номер картинки карт теней для «теней 3D» и «краёв 3D».
        // Кэш солнца (опыт Р2) — та же карта солнца, только своя картинка вне графа.
        let sun_static = frame.space_sun.filter(|s| s.ready).map(|s| s.slot);
        let map_flags = move |p: &PassContext| match (shadow_maps, sun_static) {
            (Some(m), _) => SPACE_FLAG_SHADOW_MAP | (p.texture(m) << 16),
            (None, Some(slot)) => SPACE_FLAG_SHADOW_MAP | (slot << 16),
            (None, None) => 0,
        };
        // Деревья коробок для теней через RT-ядра (опыт Р1) — до «теней 3D».
        if let (Some((slot, boxes, count)), Some(rt)) =
            (frame.space_ray, self.space3d.ray_boxes.as_ref())
        {
            graph.add_pass("коробки RT", &[], move |p| {
                // SAFETY: проход вне рисования; буфер сцены кадра жив, пока кадр рисуется, и
                // создан с ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR; ячейка `slot`
                // принадлежит этому кадру, прошлый её кадр закончен.
                unsafe { rt.record_build(p.device, p.cmd, slot, boxes, count) };
            });
        }
        // Дерево треугольников моделей (Тр.1б) — тоже до «теней 3D».
        if let (Some(slot), Some(rays)) = (frame.space_model_rays, self.space3d.model_rays.as_ref())
        {
            graph.add_pass("модели RT", &[], move |p| {
                // SAFETY: проход вне рисования; буфер моделей жив (снимается через очередь
                // удаления), создан с ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR и
                // записан при создании; ячейка `slot` принадлежит этому кадру.
                unsafe { rays.record(p.device, p.cmd, slot) };
            });
        }
        let shadows = graph.create("тени 3D", half, SHADOW3D_FORMAT);
        // Тени из прошлого кадра (опыт Р3): прошлая картинка — вне графа; кадр начинается
        // с её копии, если камера стоит, и в конце копирует в неё свои тени.
        let reuse = frame.space_reuse.filter(|r| r.extent == half);
        let history = reuse.map(|r| {
            let initial = if r.written {
                Access::TransferDst.state()
            } else {
                crate::graph::ImageState::UNDEFINED
            };
            graph.import(
                "тени 3D: прошлый кадр",
                r.image,
                r.view,
                r.extent,
                SHADOW3D_FORMAT,
                initial,
                None,
            )
        });
        let load = reuse.is_some_and(|r| r.reuse);
        if let Some(h) = history.filter(|_| load) {
            graph.add_pass(
                "тени 3D: прошлый кадр",
                &[(h, Access::TransferSrc), (shadows, Access::TransferDst)],
                move |p| {
                    // SAFETY: граф перевёл картинки в раскладки копирования; размеры равны.
                    unsafe { copy_whole(p.device, p.cmd, p.image(h), p.image(shadows), half) };
                },
            );
        }
        let mut uses = vec![
            (gbuffer, Access::Sampled),
            (shadows, Access::ColorAttachment),
        ];
        if let Some(m) = shadow_maps {
            uses.push((m, Access::Sampled));
        }
        graph.add_pass("тени 3D", &uses, move |p| {
            let push = space_push(
                &camera,
                ext,
                frame.time,
                frame.space_address,
                SpaceSlots {
                    gbuffer: p.texture(gbuffer),
                    ..SpaceSlots::default()
                },
                map_flags(p),
            );
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл буфер геометрии в чтение, а тени в цель
            // рисования; буфер сцены этого кадра жив, пока кадр рисуется.
            unsafe {
                if load {
                    crate::pipeline::begin_color_pass_load(d, cmd, p.view(shadows), half);
                } else {
                    begin_color_pass(d, cmd, p.view(shadows), half);
                }
                bindless.bind(d, cmd);
                // RT-вариант — и для коробок (опыт Р1), и для треугольников моделей (Тр.1б).
                let rt = frame.space_ray.is_some() || frame.space_model_rays.is_some();
                let pipeline = match (frame.space_counters, rt) {
                    (Some(c), true) => c.0.shadow_rt,
                    (Some(c), false) => c.0.shadow,
                    (None, true) => self.space3d.space_shadow_rt,
                    (None, false) => self.space3d.space_shadow,
                };
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        });
        if let Some(h) = history {
            graph.add_pass(
                "тени 3D: запомнить",
                &[(shadows, Access::TransferSrc), (h, Access::TransferDst)],
                move |p| {
                    // SAFETY: граф перевёл картинки в раскладки копирования; размеры равны.
                    unsafe { copy_whole(p.device, p.cmd, p.image(shadows), p.image(h), half) };
                },
            );
        }
        // Отражения (Л1): из каждой блестящей точки буфера геометрии — луч по зеркальному
        // направлению; цвет того, что он встретил, смешивают с поверхностью «края 3D» и
        // «освещение 3D».
        let rough = frame.space_rough;
        let reflect = frame.space_reflect.then(|| {
            let image = graph.create("отражения 3D", ext, REFLECT_FORMAT);
            let mut uses = vec![
                (gbuffer, Access::ComputeSampled),
                (image, Access::ComputeWrite),
            ];
            if let Some(m) = shadow_maps {
                uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("отражения 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        target: p.storage(image),
                        ..SpaceSlots::default()
                    },
                    map_flags(p) | (u32::from(rough) * REFLECT_FLAG_ROUGH),
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии (и карты теней) в чтение, а картинку
                // отражений в запись; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.space_shade_for(frame.space_solid, 4),
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
            if !rough {
                return image;
            }
            // Размытые отражения (Л2): по строке, потом по столбцу, с оглядкой на края.
            let along = graph.create("отражения 3D: по строке", ext, REFLECT_FORMAT);
            let blurred = graph.create("отражения 3D: размытые", ext, REFLECT_FORMAT);
            for (src, dst, vertical) in [(image, along, false), (along, blurred, true)] {
                let mut uses = vec![
                    (gbuffer, Access::ComputeSampled),
                    (src, Access::ComputeSampled),
                    (dst, Access::ComputeWrite),
                ];
                if vertical {
                    uses.push((image, Access::ComputeSampled));
                }
                graph.add_pass("отражения 3D: размытие", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: p.texture(gbuffer),
                            target: p.storage(dst),
                            cone: p.texture(src),
                            meshes: p.texture(image),
                            ..SpaceSlots::default()
                        },
                        u32::from(vertical) * REFLECT_BLUR_VERTICAL,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл буфер геометрии и резкие отражения в чтение, а
                    // цель в запись; буфер сцены этого кадра жив, пока кадр рисуется.
                    unsafe {
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::COMPUTE,
                            self.space3d.space_reflect_blur,
                        );
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                });
            }
            blurred
        });
        // Сглаживание краёв форм (7.6о): поиск пикселей краёв, потом по четыре луча
        // внутри каждого. «Сцена» берёт готовый цвет краёв из картинки краёв.
        let edges = frame.space_edges.map(|edge_list| {
            let (list, list_buffer, count_buffer, rays) = edge_list;
            let pairs = if ext == frame.extent {
                0
            } else {
                SPACE_FLAG_EDGE_PAIRS
            };
            let edges = graph.create("края 3D", ext, EDGE_FORMAT);
            // Слово 6 заголовка: замер (8.1), бит складок (8.2а, EDGE_CREASES) и бит
            // теней у границы (8.2б, EDGE_SHADOW_REUSE).
            let probe = self.space3d.edge_probe.word()
                | if self.space3d.edge_creases { 0x100 } else { 0 }
                | if self.space3d.edge_shadow_reuse {
                    0x200
                } else {
                    0
                };
            let far = self.space3d.edge_far;
            // Лучи краёв со сплошными материалами (Мт.5): доп. лучи шагает простой
            // вариант первым запуском, вариант с материалами только красит
            // (EDGE_RAYS_WORD в include/edges.slang). Со счётчиками — одним запуском.
            let rays_room = if frame.space_solid
                && frame.space_counters.is_none()
                && self.space3d.space_shade_solid.is_some()
            {
                rays
            } else {
                0
            };
            // Поиск краёв читает и образцы полигонов (7.18е2): пиксель, где они
            // расходятся, — край, даже если буфер геометрии у соседей одинаков.
            // Тени — для счётчиков краёв (8.11а): вариант со счётчиками освещает пиксель
            // и соседа за краем, чтобы узнать, виден ли край глазом.
            let mut find_uses = vec![
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                find_uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("края 3D: поиск", &find_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: p.texture(shadows),
                        target: p.storage(edges),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        edges: list,
                        ..SpaceSlots::default()
                    },
                    mesh_bits | pairs,
                );
                // Начало списка: 0 групп, размеры запуска 1 и 1, 0 пикселей всего, 0
                // ненадёжных и 0 надёжных (7.19а), замер краёв по частям (8.1), одно слово
                // не занято.
                let mut header = [0u32; EDGE_HEADER];
                header[1] = 1;
                header[2] = 1;
                header[6] = probe;
                header[EDGE_RAYS_WORD] = rays_room;
                // Размеры запуска «края 3D: тени» (8.22): групп ненадёжных, 1, 1.
                header[11] = 1;
                header[12] = 1;
                // Размеры запуска «лучей теней краёв» (8.25): групп по 64 работы, 1, 1.
                header[EDGE_TASK_GROUPS_WORD as usize + 1] = 1;
                header[EDGE_TASK_GROUPS_WORD as usize + 2] = 1;
                // Порог «края: два луча вдали» (8.11б), 0 — выключено. Порог задан для
                // высоты 1080: при меньшей пиксель накрывает больше, порог растёт так же.
                header[9] = (far * 1080.0 / ext.height.max(1) as f32).to_bits();
                let start: Vec<u8> = header.iter().flat_map(|w| w.to_ne_bytes()).collect();
                // Список этого кадра в прошлый раз читали проход «края 3D» и копия
                // счётчика для процессора.
                let before_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT
                            | vk::PipelineStageFlags2::COPY,
                    )
                    .src_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ
                            | vk::AccessFlags2::TRANSFER_READ,
                    )
                    .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];
                let after_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let after = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT
                            | vk::PipelineStageFlags2::COPY,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ
                            | vk::AccessFlags2::TRANSFER_READ,
                    )];
                // Начало списка (со счётчиками пикселей) — процессору, для панели
                // (7.18б); читается, когда кадр закончен.
                let count_copy = [vk::BufferCopy::default().size(EDGE_HEADER as u64 * 4)];
                let to_host = [vk::BufferMemoryBarrier2::default()
                    .buffer(count_buffer)
                    .size(vk::WHOLE_SIZE)
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                    .dst_access_mask(vk::AccessFlags2::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии (и полигоны) в чтение, а
                // картинку краёв в запись; список краёв и буфер сцены этого кадра
                // живы, пока кадр рисуется; барьеры выше упорядочивают список с
                // прошлым кадром и со следующим проходом.
                unsafe {
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&before_reset),
                    );
                    d.cmd_update_buffer(cmd, list_buffer, 0, &start);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after_reset),
                    );
                    bindless.bind_compute(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_edge_find, |c| c.0.edge_find);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after),
                    );
                    d.cmd_copy_buffer(cmd, list_buffer, count_buffer, &count_copy);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
                    );
                }
            });
            // Точные тени ненадёжных пикселей края (8.22, 8.25): отдельный проход перед
            // «краями 3D» из двух запусков. Первый решает, какие доли света можно взять из
            // картинки теней, и собирает остальные в общий список работ; второй пускает
            // лучи по списку, поток на работу. Доли света — в списке краёв, «края 3D»
            // читают их оттуда.
            let mut shadow_uses = vec![
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                shadow_uses.push((m, Access::ComputeSampled));
            }
            if let Some((_, c)) = tint {
                shadow_uses.push((c, Access::ComputeSampled));
            }
            if let Some(m) = shadow_maps {
                shadow_uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("края 3D: тени", &shadow_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: p.texture(shadows),
                        target: p.storage(edges),
                        meshes: tint.map_or_else(
                            || meshes.map_or(0, |m| p.texture(m)),
                            |t| tint_slot(p, t),
                        ),
                        edges: list,
                        ..SpaceSlots::default()
                    },
                    mesh_bits | tint_bits | pairs | map_flags(p),
                );
                // Список работ записан первым запуском — второй читает его и размеры
                // запуска; доли света — дальше, «краям 3D».
                let written = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ,
                    )];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки в чтение, а картинку краёв в запись;
                // список краёв записан (барьер в проходе поиска) и жив весь кадр; барьеры
                // выше упорядочивают запуски между собой и с «краями 3D».
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.space3d.space_edge_shadows,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch_indirect(cmd, list_buffer, EDGE_SHADOW_GROUPS_WORD * 4);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&written),
                    );
                    // Треугольники моделей (Тр.1б) видит только RT-вариант лучей.
                    let rays = match (frame.space_counters, frame.space_model_rays.is_some()) {
                        (Some(c), true) if c.0.edge_shadow_rays_rt != vk::Pipeline::null() => {
                            c.0.edge_shadow_rays_rt
                        }
                        (Some(c), _) => c.0.edge_shadow_rays,
                        (None, true)
                            if self.space3d.space_edge_shadow_rays_rt != vk::Pipeline::null() =>
                        {
                            self.space3d.space_edge_shadow_rays_rt
                        }
                        (None, _) => self.space3d.space_edge_shadow_rays,
                    };
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, rays);
                    d.cmd_dispatch_indirect(cmd, list_buffer, EDGE_TASK_GROUPS_WORD * 4);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&written),
                    );
                }
            });
            let mut uses = vec![
                (cone, Access::ComputeSampled),
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(x) = parts {
                uses.push((x, Access::ComputeSampled));
            }
            if let Some(m) = meshes {
                uses.push((m, Access::ComputeSampled));
            }
            if let Some((_, c)) = tint {
                uses.push((c, Access::ComputeSampled));
            }
            if let Some(m) = shadow_maps {
                uses.push((m, Access::ComputeSampled));
            }
            if let Some(r) = reflect {
                uses.push((r, Access::ComputeSampled));
            }
            graph.add_pass("края 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: gbuffer_slot(p, gbuffer, parts),
                        shadows: shadow_slot(p, shadows, reflect),
                        target: p.storage(edges),
                        cone: p.texture(cone),
                        meshes: tint.map_or_else(
                            || meshes.map_or(0, |m| p.texture(m)),
                            |t| tint_slot(p, t),
                        ),
                        edges: list,
                    },
                    mesh_bits | tint_bits | pairs | map_flags(p),
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки в чтение, а картинку краёв в запись;
                // список краёв записан (барьер в прошлом проходе) и жив весь кадр.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    if rays_room != 0 {
                        // Первый запуск: простой вариант шагает доп. лучи в место лучей;
                        // второй читает их ответ.
                        d.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::COMPUTE,
                            self.space3d.space_edges,
                        );
                        d.cmd_dispatch_indirect(cmd, list_buffer, 0);
                        let marched = [vk::MemoryBarrier2::default()
                            .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                            .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                            .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                            .dst_access_mask(vk::AccessFlags2::SHADER_STORAGE_READ)];
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&marched),
                        );
                    }
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space_shade_for(frame.space_solid, 3), |c| c.0.edges);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_dispatch_indirect(cmd, list_buffer, 0);
                }
            });
            edges
        });
        // Счётчики лучей (7.18д2) — процессору, после последнего прохода лучей.
        if let Some((_, gpu, host)) = frame.space_counters {
            graph.add_pass("счётчики 3D", &[], move |p| {
                // SAFETY: проход вне рисования; оба буфера этого кадра живы, пока он
                // рисуется, и созданы с нужными флагами (counter_buffers).
                unsafe { crate::counters::record_copy(p.device, p.cmd, gpu, host) };
            });
        }
        // Уменьшенное разрешение (7.14): освещение здесь же, в своей картинке того же
        // размера; «сцена» растянет её на весь кадр. При прямом выводе (7.20а) — всегда:
        // при разрешении 100 % освещение красит само окно, иначе «вывод» растянет картинку
        // прямо в окно.
        // Сглаживание по картинке (8.12а) читает освещённую картинку, поэтому освещение
        // тогда всегда красит «цвет 3D», а не окно.
        let post_aa = frame.scene == DemoScene::Space && self.post_aa_on();
        // Свечение 3D (8.16) тоже читает освещённую картинку.
        let glow = frame.scene == DemoScene::Space && self.light2d.glow;
        // Эффекты прямо в мире (Эф.3) рисуются поверх освещённой картинки.
        let fx = frame
            .space_fx
            .filter(|_| frame.scene == DemoScene::Space && !self.space3d.fx_draws.is_empty());
        // Стекло (Мк.3) рисуется поверх освещённой картинки: освещение тогда красит «цвет
        // 3D», а не окно.
        let glass_draws = if frame.scene == DemoScene::Space
            && self
                .space3d
                .space_glass
                .iter()
                .all(|p| *p != vk::Pipeline::null())
        {
            self.space3d.glass_draws.clone()
        } else {
            Vec::new()
        };
        let glass = !glass_draws.is_empty();
        let window =
            direct.filter(|_| ext == frame.extent && !post_aa && !glow && !glass && fx.is_none());
        let lit = (direct.is_some() || ext != frame.extent || post_aa || glass || fx.is_some())
            .then(|| {
                let color =
                    window.unwrap_or_else(|| graph.create("цвет 3D", ext, SPACE_COLOR_FORMAT));
                let mut uses = vec![
                    (gbuffer, Access::Sampled),
                    (shadows, Access::Sampled),
                    (color, Access::ColorAttachment),
                ];
                if let Some(e) = edges {
                    uses.push((e, Access::Sampled));
                }
                if let Some((m, c)) = tint {
                    uses.push((m, Access::Sampled));
                    uses.push((c, Access::Sampled));
                }
                if let Some(r) = reflect {
                    uses.push((r, Access::Sampled));
                }
                if let Some(x) = parts {
                    uses.push((x, Access::Sampled));
                }
                let (pipeline, dither) = match window {
                    Some(_) => (
                        self.space_shade_for(frame.space_solid, 2),
                        u32::from(self.light2d.dither) * SPACE_FLAG_DITHER,
                    ),
                    None => (self.space_shade_for(frame.space_solid, 1), 0),
                };
                graph.add_pass("освещение 3D", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: gbuffer_slot(p, gbuffer, parts),
                            shadows: shadow_slot(p, shadows, reflect),
                            target: edges.map_or(0, |e| p.texture(e)),
                            meshes: tint.map_or(0, |t| tint_slot(p, t)),
                            ..SpaceSlots::default()
                        },
                        (u32::from(edges.is_some()) * SPACE_FLAG_EDGES) | dither | tint_bits,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинки 3D в чтение, а цвет (или окно) в цель
                    // рисования; буфер сцены этого кадра жив, пока кадр рисуется.
                    unsafe {
                        begin_color_pass(d, cmd, p.view(color), ext);
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_draw(cmd, 3, 1, 0, 0);
                        d.cmd_end_rendering(cmd);
                    }
                });
                color
            });
        if let Some(color) = lit.filter(|_| glass) {
            let uses = [(gbuffer, Access::Sampled), (color, Access::ColorAttachment)];
            let pipelines = self.space3d.space_glass;
            graph.add_pass("стекло 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        ..SpaceSlots::default()
                    },
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в чтение, а освещённую картинку в
                // цель рисования (без очистки); буфер сцены и моделей этого кадра живы,
                // пока кадр рисуется.
                unsafe {
                    crate::pipeline::begin_color_pass_load(d, cmd, p.view(color), ext);
                    bindless.bind(d, cmd);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    // Сначала пропускание всех стёкол, потом их свой свет.
                    for pipeline in pipelines {
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        for &[first, count, instances, first_instance] in &glass_draws {
                            d.cmd_draw(cmd, count, instances, first, first_instance);
                        }
                    }
                    d.cmd_end_rendering(cmd);
                }
            });
        }
        let lit = match lit {
            Some(lit) if post_aa => {
                let smooth = graph.create("цвет 3D сглаженный", ext, SPACE_COLOR_FORMAT);
                let uses = [
                    (lit, Access::Sampled),
                    (gbuffer, Access::Sampled),
                    (smooth, Access::ColorAttachment),
                ];
                let pipeline = self.space3d.space_post_aa;
                graph.add_pass("сглаживание 3D", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            target: p.texture(lit),
                            gbuffer: p.texture(gbuffer),
                            ..SpaceSlots::default()
                        },
                        0,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл освещённую картинку в чтение, а сглаженную в
                    // цель рисования; конвейер жив, пока кадр рисуется.
                    unsafe {
                        begin_color_pass(d, cmd, p.view(smooth), ext);
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_draw(cmd, 3, 1, 0, 0);
                        d.cmd_end_rendering(cmd);
                    }
                });
                Some(smooth)
            }
            other => other,
        };
        if let (Some(lit), Some(words)) = (lit, fx) {
            let draws = self.space3d.fx_draws.clone();
            let uses = [(gbuffer, Access::Sampled), (lit, Access::ColorAttachment)];
            graph.add_pass("эффекты 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    words,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        ..SpaceSlots::default()
                    },
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в чтение, а освещённую картинку в
                // цель рисования; слова эффектов лежат в буфере сцены этого кадра, их
                // программы живут до пересборки шейдеров (после ожидания видеокарты).
                unsafe {
                    crate::pipeline::begin_color_pass_load(d, cmd, p.view(lit), ext);
                    bindless.bind(d, cmd);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    for (i, &pipeline) in draws.iter().enumerate() {
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        d.cmd_draw(cmd, 6, 1, 0, i as u32);
                    }
                    d.cmd_end_rendering(cmd);
                }
            });
        }
        let color = lit.filter(|_| window.is_none());
        (
            gbuffer,
            shadows,
            edges,
            color,
            tint.map(|t| (t, tint_bits)),
            reflect,
            parts,
        )
    }
}
