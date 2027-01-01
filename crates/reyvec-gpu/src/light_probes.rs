//! Пробы света (Кр.3): отражённый свет и небо, закрытое предметами, для сцены с небом.
//!
//! Сетка проб ([`reyvec_sdf::probes::ProbeGrid`]) накрывает неподвижные предметы с запасом.
//! Проход «пробы света» (`probe_bake.slang`) печёт её по отдельной сцене из неподвижных
//! предметов с небом: из каждой пробы — [`PROBE_RAYS`] лучей, что видит каждый луч (небо
//! или освещённую солнцем поверхность), сворачивается в четыре гармоники на цвет. Печётся
//! всё сразу, в одном кадре, и потом только читается; заново — когда неподвижное или небо
//! поменялись. Освещение (`include/probes.slang`) берёт свет на поверхность из восьми
//! проб вокруг вместо одного неба.
//!
//! Слабые места: лампы и движущееся в пробы не попадают; печь всей сетки в одном кадре —
//! заметная задержка кадра при загрузке и при правке неподвижного.

use ash::vk;
use reyvec_sdf::probes::{PROBE_FLOATS, PROBE_RAYS, ProbeGrid};
use reyvec_sdf::shape3d::Material3;
use reyvec_sdf::sky::Sky;
use reyvec_space_draw::SpaceFrame;

use crate::bindless::Bindless;
use crate::context::GpuContext;
use crate::resources::{BufferId, BufferMemory, GpuResources};

/// Проб за один запуск (ограничение числа групп по x — 65 535).
const PROBES_PER_DISPATCH: u32 = 65_535;

/// Что проходу «пробы света» и освещению нужно знать в этом кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProbeFrame {
    /// Сцена из неподвижных предметов с небом и записью сетки (адрес слов).
    scene: vk::DeviceAddress,
    pub grid: ProbeGrid,
    /// Буфер проб (адрес).
    pub buffer: vk::DeviceAddress,
    /// Печь в этом кадре.
    bake: bool,
}

impl ProbeFrame {
    /// Запись сетки для буфера сцены кадра (пробы готовы: печь идёт раньше освещения).
    pub fn words(&self) -> Vec<u32> {
        self.grid.words(self.buffer, true)
    }
}

/// Пробы света сцены «3D».
pub(crate) struct LightProbes {
    /// Неподвижное и небо, по которым испечены пробы.
    source: Option<(SpaceFrame, Vec<u32>)>,
    grid: Option<ProbeGrid>,
    scene: Option<BufferId>,
    probes: Option<BufferId>,
    /// Пробы ещё не испечены.
    pending: bool,
}

impl LightProbes {
    pub fn new() -> Self {
        LightProbes {
            source: None,
            grid: None,
            scene: None,
            probes: None,
            pending: false,
        }
    }

    /// Готовит кадр: `frame` — кадр сцены до отсева по взгляду. `None` — проб в кадре нет
    /// (у сцены нет неба, нет неподвижного с границей, не вышло создать буфер).
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        frame: &SpaceFrame,
        materials: &[Material3],
        sky: Option<&Sky>,
    ) -> Option<ProbeFrame> {
        let Some(sky) = sky else {
            if self.source.is_some() {
                self.release(res);
            }
            return None;
        };
        let sky_words = sky.words();
        let changed = self
            .source
            .as_ref()
            .is_none_or(|(s, w)| !crate::space::same_still(frame, s) || *w != sky_words);
        if changed {
            let still = crate::space::still_frame(frame);
            self.rebuild(ctx, res, &still, materials, sky);
            self.source = Some((still, sky_words));
        }
        let (grid, scene, probes) = (self.grid?, self.scene?, self.probes?);
        let bake = std::mem::take(&mut self.pending);
        Some(ProbeFrame {
            scene: res.buffer_address(scene),
            grid,
            buffer: res.buffer_address(probes),
            bake,
        })
    }

    fn rebuild(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        still: &SpaceFrame,
        materials: &[Material3],
        sky: &Sky,
    ) {
        self.release_buffers(res);
        let programs = crate::space::programs(still);
        let Some(grid) = probe_box(&programs).and_then(|(lo, hi)| ProbeGrid::around(lo, hi)) else {
            return;
        };
        let bytes = u64::from(grid.count()) * PROBE_FLOATS as u64 * 4;
        let probes = match res.create_buffer(
            ctx,
            bytes,
            vk::BufferUsageFlags::STORAGE_BUFFER,
            BufferMemory::GpuOnly,
            "пробы света",
        ) {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!("буфер проб света: {e}");
                return;
            }
        };
        let mut packed = crate::space::pack_cached(
            still,
            materials,
            true,
            true,
            reyvec_sdf::grid3d::GridOptions::default(),
            &mut crate::space::PackCache::default(),
        );
        if packed.overflow.is_some() {
            res.destroy_buffer(probes);
            return;
        }
        crate::space::set_sky(&mut packed.words, Some(sky));
        // Запись сетки ещё не готова: свет неба в точках попадания — по небу.
        crate::space::set_probes(
            &mut packed.words,
            Some(&grid.words(res.buffer_address(probes), false)),
        );
        let scene = match res.create_buffer(
            ctx,
            (packed.words.len() * 4) as u64,
            vk::BufferUsageFlags::STORAGE_BUFFER,
            BufferMemory::CpuToGpu,
            "пробы света: неподвижная сцена",
        ) {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!("сцена проб света: {e}");
                res.destroy_buffer(probes);
                return;
            }
        };
        res.write_words(scene, 0, &packed.words);
        tracing::info!(
            "пробы света: {}×{}×{} через {:.2} м, пекутся заново",
            grid.dims[0],
            grid.dims[1],
            grid.dims[2],
            grid.spacing
        );
        self.grid = Some(grid);
        self.scene = Some(scene);
        self.probes = Some(probes);
        self.pending = true;
    }

    fn release_buffers(&mut self, res: &mut GpuResources) {
        for id in self.scene.take().into_iter().chain(self.probes.take()) {
            res.destroy_buffer(id);
        }
        self.grid = None;
        self.pending = false;
    }

    /// Освобождает буферы (сцена без неба, смена устройства).
    pub fn release(&mut self, res: &mut GpuResources) {
        self.release_buffers(res);
        self.source = None;
    }

    /// Записывает проход «пробы света» (если в этом кадре печь): группы по пробе, потом
    /// барьер — освещение этого кадра читает пробы.
    ///
    /// # Safety
    /// `cmd` записывается; `pipeline` (`probe_bake.slang`) и `layout` живы; буферы `frame`
    /// живы, пока кадр выполняется.
    pub unsafe fn record(
        d: &ash::Device,
        cmd: vk::CommandBuffer,
        bindless: &Bindless,
        layout: vk::PipelineLayout,
        pipeline: vk::Pipeline,
        frame: &ProbeFrame,
    ) {
        if !frame.bake {
            return;
        }
        let total = frame.grid.count();
        let after = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
            .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
            .dst_stage_mask(
                vk::PipelineStageFlags2::FRAGMENT_SHADER | vk::PipelineStageFlags2::COMPUTE_SHADER,
            )
            .dst_access_mask(vk::AccessFlags2::SHADER_STORAGE_READ)];
        // SAFETY: условия функции; буфер проб только что создан (его никто не читал), барьер
        // после упорядочивает запись с чтением в этом кадре.
        unsafe {
            bindless.bind_compute(d, cmd);
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
            let mut first = 0;
            while first < total {
                let count = (total - first).min(PROBES_PER_DISPATCH);
                let push = bake_push(frame.scene, first, count);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_dispatch(cmd, count, 1, 1);
                first += count;
            }
            d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&after));
        }
    }
}

/// Коробка, которую накрывают пробы: все неподвижные предметы с границей (плоскости — нет).
/// `None` — таких нет.
fn probe_box(programs: &[reyvec_sdf::shape3d::Program]) -> Option<(glam::Vec3, glam::Vec3)> {
    let planes = reyvec_sdf::shape3d::plane_objects(programs);
    let (mut lo, mut hi) = (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN));
    for (i, p) in programs.iter().enumerate() {
        if p.shadow_only || planes.contains(&(i as u32)) {
            continue;
        }
        let sphere = p
            .bounds
            .map(|(c, r)| (c - glam::Vec3::splat(r), c + glam::Vec3::splat(r)));
        if let Some((a, b)) = p.bounds_box.or(sphere) {
            lo = lo.min(a);
            hi = hi.max(b);
        }
    }
    (lo.x <= hi.x).then_some((lo, hi))
}

/// Константы `probe_bake.slang` в раскладке Push из `include/space.slang`: адрес сцены,
/// первая проба (flags) и сколько (gbuffer).
fn bake_push(scene: vk::DeviceAddress, first: u32, count: u32) -> [u8; 128] {
    let mut push = [0u8; 128];
    push[80..88].copy_from_slice(&scene.to_ne_bytes());
    push[96..100].copy_from_slice(&first.to_ne_bytes());
    push[100..104].copy_from_slice(&count.to_ne_bytes());
    push
}

const _: () = assert!(PROBE_RAYS == 64, "numthreads в probe_bake.slang");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_layout_matches_space_push() {
        let push = bake_push(0x1234, 7, 9);
        assert_eq!(u64::from_ne_bytes(push[80..88].try_into().unwrap()), 0x1234);
        assert_eq!(u32::from_ne_bytes(push[96..100].try_into().unwrap()), 7);
        assert_eq!(u32::from_ne_bytes(push[100..104].try_into().unwrap()), 9);
    }
}
