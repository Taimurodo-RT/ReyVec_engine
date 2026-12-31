//! Конвейеры кадра: пересборка после правки шейдеров и удаление.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Пересобирает конвейеры шейдеров `names` после их перезагрузки. Если драйвер не
    /// принял новый шейдер, остаётся прошлый конвейер, а ошибка записывается в библиотеку.
    /// Вызывать, когда видеокарта простаивает.
    pub fn reload(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &mut ShaderLibrary,
        names: &[String],
    ) {
        self.vector2d.vector.reload(ctx, res, shaders, names);
        // Освещение со сплошными материалами (0028) соберётся заново при следующем кадре
        // с ними.
        if names.iter().any(|n| {
            n.starts_with("raymarch_shade")
                || n.starts_with("raymarch_edges")
                || n.starts_with("raymarch_reflect")
        }) {
            self.drop_solid_shade(ctx);
        }
        // Счётчики лучей (7.18д2): собранный набор — заново целиком.
        if let Some(old) = self.space3d.space_counted
            && names.iter().any(|n| n.ends_with("_counted"))
        {
            match CountedPipelines::build(ctx, res, shaders) {
                Ok(new) => {
                    old.destroy(ctx);
                    self.space3d.space_counted = Some(new);
                }
                Err(e) => shaders.set_error("raymarch_counted", e.to_string()),
            }
        }
        for name in names {
            let stencil = Some(self.vector2d.stencil_format);
            let (slot, format, msaa, stencil) = match name.as_str() {
                "triangle" => (
                    &mut self.basic.triangle,
                    self.scene_format,
                    self.msaa,
                    stencil,
                ),
                "sprite" => (
                    &mut self.basic.sprites,
                    self.scene_format,
                    self.msaa,
                    stencil,
                ),
                "present" => (&mut self.present, self.format, Msaa::Off, None),
                "resolve" => (&mut self.resolve, self.scene_format, Msaa::Off, None),
                "sdf_demo" => (&mut self.basic.sdf, self.scene_format, self.msaa, stencil),
                "raymarch_shade" => {
                    for (slot, format) in [
                        (&mut self.space3d.space_shade_small, SPACE_COLOR_FORMAT),
                        (&mut self.space3d.space_shade_present, self.format),
                    ] {
                        match build(ctx, res, shaders, name, format, Msaa::Off, None) {
                            Ok(new) => {
                                let old = std::mem::replace(slot, new);
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    (
                        &mut self.space3d.space_shade,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "raymarch_upscale" => {
                    match build(ctx, res, shaders, name, self.format, Msaa::Off, None) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.space3d.space_present, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.space3d.space_upscale,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "raymarch" => (
                    &mut self.space3d.space_march,
                    GBUFFER_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_post_aa" => (
                    &mut self.space3d.space_post_aa,
                    SPACE_COLOR_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_cone" => (&mut self.space3d.space_cone, CONE_FORMAT, Msaa::Off, None),
                "mesh3d" => {
                    // Варианты с образцами MSAA (7.18е2) — те же шейдеры.
                    for (slot, msaa) in [Msaa::X2, Msaa::X4].into_iter().enumerate() {
                        if !self.space3d.mesh_counts.contains(msaa.samples()) {
                            continue;
                        }
                        let built = build(
                            ctx,
                            res,
                            shaders,
                            name,
                            MESH_FORMAT,
                            msaa,
                            Some(MESH_DEPTH_FORMAT),
                        );
                        match built {
                            Ok(new) => {
                                let old =
                                    std::mem::replace(&mut self.space3d.space_mesh_ms[slot], new);
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    (
                        &mut self.space3d.space_mesh,
                        MESH_FORMAT,
                        Msaa::Off,
                        Some(MESH_DEPTH_FORMAT),
                    )
                }
                "mesh3d_color" => {
                    for (slot, msaa) in [Msaa::Off, Msaa::X2, Msaa::X4].into_iter().enumerate() {
                        if msaa != Msaa::Off && !self.space3d.mesh_counts.contains(msaa.samples()) {
                            continue;
                        }
                        match build_mesh_color(ctx, res, shaders, msaa) {
                            Ok(new) => {
                                let old = std::mem::replace(
                                    &mut self.space3d.space_mesh_color[slot],
                                    new,
                                );
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    continue;
                }
                "glass3d_tint" => (
                    &mut self.space3d.space_glass[0],
                    SPACE_COLOR_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "glass3d" => (
                    &mut self.space3d.space_glass[1],
                    SPACE_COLOR_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "mesh_shadow" => (
                    &mut self.space3d.space_mesh_shadow,
                    SHADOW_MAP_FORMAT,
                    Msaa::Off,
                    Some(MESH_DEPTH_FORMAT),
                ),
                "raymarch_shadow" => (
                    &mut self.space3d.space_shadow,
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_shadow_rt" if ctx.ray_query => (
                    &mut self.space3d.space_shadow_rt,
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "particles" => {
                    match build(ctx, res, shaders, name, self.format, Msaa::Off, None) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.particles2d.particle_glow, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.particles2d.particle_draw,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "light" => (&mut self.light2d.light, LIGHT_FORMAT, Msaa::Off, None),
                "sdf_object" => {
                    match build_object_mask(ctx, res, shaders) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.light2d.object_mask, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.light2d.object,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "bloom_down" => (&mut self.light2d.bloom_down, BLOOM_FORMAT, Msaa::Off, None),
                "bloom_up" => (&mut self.light2d.bloom_up, BLOOM_FORMAT, Msaa::Off, None),
                n if FIELD_SHADERS.contains(&n) => {
                    (self.light2d.field.slot(n), field_format(n), Msaa::Off, None)
                }
                _ => continue,
            };
            match build(ctx, res, shaders, name, format, msaa, stencil) {
                Ok(new) => {
                    let old = std::mem::replace(slot, new);
                    // SAFETY: видеокарта простаивает (условие функции).
                    unsafe { ctx.device.destroy_pipeline(old, None) };
                }
                Err(e) => shaders.set_error(name, e.to_string()),
            }
        }
    }

    pub(super) fn destroy_pipelines(&mut self, ctx: &GpuContext) {
        self.drop_solid_shade(ctx);
        // SAFETY: вызывается, когда видеокарта не использует конвейеры; null допустим.
        unsafe {
            ctx.device.destroy_pipeline(self.basic.triangle, None);
            ctx.device.destroy_pipeline(self.basic.sprites, None);
            ctx.device.destroy_pipeline(self.present, None);
            ctx.device.destroy_pipeline(self.resolve, None);
            ctx.device.destroy_pipeline(self.basic.sdf, None);
            ctx.device.destroy_pipeline(self.space3d.space_march, None);
            ctx.device.destroy_pipeline(self.space3d.space_mesh, None);
            for p in self.space3d.space_mesh_ms {
                ctx.device.destroy_pipeline(p, None);
            }
            for p in self.space3d.space_mesh_color {
                ctx.device.destroy_pipeline(p, None);
            }
            for p in self.space3d.space_glass {
                ctx.device.destroy_pipeline(p, None);
            }
            ctx.device
                .destroy_pipeline(self.space3d.space_mesh_shadow, None);
            ctx.device.destroy_pipeline(self.space3d.space_cone, None);
            ctx.device.destroy_pipeline(self.space3d.space_shadow, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shadow_rt, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_march_compute, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_find, None);
            ctx.device.destroy_pipeline(self.space3d.space_edges, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_shadows, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_shadow_rays, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_shadow_rays_rt, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_field_bake, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_sun_bake, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_model_cull, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_hiz_build, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_sun_envelope, None);
            ctx.device.destroy_pipeline(self.space3d.bench_plain, None);
            ctx.device.destroy_pipeline(self.space3d.bench_tensor, None);
            ctx.device.destroy_pipeline(self.space3d.space_shade, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_small, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_post_aa, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_reflect, None);
            self.space3d.world_fx.destroy(ctx);
            self.space3d.fx_draws.clear();
            ctx.device
                .destroy_pipeline(self.space3d.space_reflect_blur, None);
            ctx.device.destroy_pipeline(self.space3d.space_path, None);
            ctx.device.destroy_pipeline(self.space3d.space_restir, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_denoise, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_upscale, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_present, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_present, None);
            ctx.device.destroy_pipeline(self.light2d.light, None);
            ctx.device.destroy_pipeline(self.light2d.object, None);
            ctx.device.destroy_pipeline(self.light2d.object_mask, None);
            ctx.device.destroy_pipeline(self.light2d.bloom_down, None);
            ctx.device.destroy_pipeline(self.light2d.bloom_up, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_update, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_draw, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_glow, None);
            for name in FIELD_SHADERS {
                ctx.device
                    .destroy_pipeline(*self.light2d.field.slot(name), None);
            }
        }
        if let Some(counted) = self.space3d.space_counted.take() {
            counted.destroy(ctx);
        }
        self.basic.triangle = vk::Pipeline::null();
        self.basic.sdf = vk::Pipeline::null();
        self.space3d.space_march = vk::Pipeline::null();
        self.space3d.space_mesh = vk::Pipeline::null();
        self.space3d.space_mesh_ms = [vk::Pipeline::null(); 2];
        self.space3d.space_mesh_color = [vk::Pipeline::null(); 3];
        self.space3d.space_glass = [vk::Pipeline::null(); 2];
        self.space3d.space_mesh_shadow = vk::Pipeline::null();
        self.space3d.space_cone = vk::Pipeline::null();
        self.space3d.space_shadow = vk::Pipeline::null();
        self.space3d.space_shadow_rt = vk::Pipeline::null();
        self.space3d.space_march_compute = vk::Pipeline::null();
        self.space3d.space_edge_find = vk::Pipeline::null();
        self.space3d.space_edges = vk::Pipeline::null();
        self.space3d.space_edge_shadows = vk::Pipeline::null();
        self.space3d.space_edge_shadow_rays = vk::Pipeline::null();
        self.space3d.space_edge_shadow_rays_rt = vk::Pipeline::null();
        self.space3d.space_field_bake = vk::Pipeline::null();
        self.space3d.space_sun_bake = vk::Pipeline::null();
        self.space3d.space_model_cull = vk::Pipeline::null();
        self.space3d.space_hiz_build = vk::Pipeline::null();
        self.space3d.space_sun_envelope = vk::Pipeline::null();
        self.space3d.bench_plain = vk::Pipeline::null();
        self.space3d.bench_tensor = vk::Pipeline::null();
        self.space3d.space_shade = vk::Pipeline::null();
        self.space3d.space_shade_small = vk::Pipeline::null();
        self.space3d.space_post_aa = vk::Pipeline::null();
        self.space3d.space_reflect = vk::Pipeline::null();
        self.space3d.space_reflect_blur = vk::Pipeline::null();
        self.space3d.space_path = vk::Pipeline::null();
        self.space3d.space_restir = vk::Pipeline::null();
        self.space3d.space_denoise = vk::Pipeline::null();
        self.space3d.space_upscale = vk::Pipeline::null();
        self.space3d.space_present = vk::Pipeline::null();
        self.space3d.space_shade_present = vk::Pipeline::null();
        self.light2d.light = vk::Pipeline::null();
        self.light2d.object = vk::Pipeline::null();
        self.light2d.object_mask = vk::Pipeline::null();
        self.light2d.bloom_down = vk::Pipeline::null();
        self.light2d.bloom_up = vk::Pipeline::null();
        self.particles2d.particle_update = vk::Pipeline::null();
        self.particles2d.particle_draw = vk::Pipeline::null();
        self.particles2d.particle_glow = vk::Pipeline::null();
        self.light2d.field = FieldPipelines::default();
        self.basic.sprites = vk::Pipeline::null();
        self.present = vk::Pipeline::null();
        self.resolve = vk::Pipeline::null();
        self.vector2d.vector.destroy(ctx);
    }
}
