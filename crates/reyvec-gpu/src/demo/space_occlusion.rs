//! Отсев кусочков моделей, закрытых другими (Кл.2): проходы после первых «полигонов 3D».
//!
//! Как в Nanite, в два прохода (`docs/roadmap/kusochki.md`). Первый проход «кусочков
//! моделей» отложил куски, закрытые по пирамиде глубины прошлого кадра. Здесь:
//! «пирамида глубины» строится по тому, что уже нарисовано в этом кадре
//! (`hiz_build.slang`, эталон — `crate::hiz::build`), «кусочки моделей: второй проход»
//! проверяет отложенные по ней, и «полигоны 3D: открывшиеся» дорисовывают открытые
//! поверх. Пирамида остаётся следующему кадру.

use super::*;

impl Demo {
    /// Проходы второй половины отсева закрытых (см. описание файла). `depth`, `meshes` и
    /// `colors` — картинки первых «полигонов 3D», `samples` — их образцов MSAA.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_model_late_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        camera: &reyvec_sdf::Camera3D,
        ext: vk::Extent2D,
        c: ClusterFrame,
        hiz: HizFrame,
        depth: ImageHandle,
        meshes: ImageHandle,
        colors: Option<ImageHandle>,
        mesh_pipeline: vk::Pipeline,
        samples: vk::SampleCountFlags,
    ) {
        let layout = bindless.pipeline_layout;
        let camera = *camera;
        let build = self.space3d.space_hiz_build;
        let cull = self.space3d.space_model_cull;
        let levels = crate::hiz::levels(ext.width, ext.height);
        // Запись и чтение буферов вычислительными шейдерами одна за другой.
        let compute = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
            .src_access_mask(
                vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
            )
            .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
            .dst_access_mask(
                vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
            )];
        graph.add_pass(
            "пирамида глубины",
            &[(depth, Access::ComputeSampled)],
            move |p| {
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл глубину в чтение; буфер пирамиды удаляется только
                // отложенно, буфер сцены этого кадра жив, пока кадр рисуется; барьеры
                // упорядочивают уровни друг с другом и с первым проходом отсева.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, build);
                    for (k, &(_, lw, lh)) in levels.iter().enumerate() {
                        let push = space_push(
                            &camera,
                            ext,
                            frame.time,
                            frame.space_address,
                            SpaceSlots {
                                cone: p.texture(depth),
                                meshes: samples.as_raw(),
                                target: k as u32,
                                edges: hiz.address,
                                ..SpaceSlots::default()
                            },
                            0,
                        );
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&compute),
                        );
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, lw.div_ceil(8), lh.div_ceil(8), 1);
                    }
                }
            },
        );
        graph.add_pass(
            "кусочки моделей: второй проход",
            &[],
            move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        edges: c.address,
                        gbuffer: hiz.address as u32,
                        shadows: (hiz.address >> 32) as u32,
                        target: 1,
                        ..SpaceSlots::default()
                    },
                    0,
                );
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
                // SAFETY: проход вне рисования; список, его заголовок и пирамида удаляются
                // только отложенно; барьеры упорядочивают их с пирамидой и с рисованием.
                unsafe {
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&compute),
                    );
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, cull);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, c.slots.div_ceil(64), 1, 1);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after),
                    );
                    d.cmd_copy_buffer(cmd, c.list, c.counts, &copy);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
                    );
                }
            },
        );
        let mut uses = vec![
            (meshes, Access::ColorAttachment),
            (depth, Access::StencilAttachment),
        ];
        if let Some(t) = colors {
            uses.push((t, Access::ColorAttachment));
        }
        graph.add_pass(
            "полигоны 3D: открывшиеся",
            &uses,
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
                // SAFETY: граф перевёл картинки обратно в цели рисования; список второго
                // прохода записан и виден рисованию (барьер прошлого прохода).
                unsafe {
                    let views: &[vk::ImageView] = match colors {
                        Some(t) => &[p.view(meshes), p.view(t)],
                        None => &[p.view(meshes)],
                    };
                    crate::pipeline::begin_depth_rendering(
                        d,
                        cmd,
                        views,
                        p.view(depth),
                        ext,
                        None,
                        false,
                    );
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, mesh_pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    let base = 4 * u64::from(CLUSTER_HEADER_WORDS) + 16 * u64::from(c.slots);
                    let mut done = 0u32;
                    while done < c.slots {
                        let n = (c.slots - done).min(65_535);
                        d.cmd_draw_indirect(cmd, c.list, base + 16 * u64::from(done), n, 16);
                        done += n;
                    }
                    d.cmd_end_rendering(cmd);
                }
            },
        );
    }
}
