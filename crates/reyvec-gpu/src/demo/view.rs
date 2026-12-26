//! Вид кадра: сглаживание, заливка, лупа, камеры, формат и размер картинок кадра.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Сглаживание, с которым рисуется сцена.
    pub fn msaa(&self) -> Msaa {
        self.msaa
    }

    /// Как рисуются залитые векторные фигуры.
    pub fn fill(&self) -> FillMode {
        self.vector2d.vector.fill()
    }

    /// Способ рисования залитых фигур со следующего кадра.
    pub fn set_fill(&mut self, fill: FillMode) {
        self.vector2d.vector.set_fill(fill);
    }

    /// Камера стоит в положении лупы.
    pub fn zoom(&self) -> bool {
        self.vector2d.camera == lens()
    }

    /// Лупа векторной сцены: камера с увеличением в [`ZOOM`] раз у края сердца, чтобы были
    /// видны изгибы кривых. Выключение возвращает камеру в начало.
    pub fn set_zoom(&mut self, on: bool) {
        self.vector2d.camera = if on {
            lens()
        } else {
            reyvec_vector::Camera2D::default()
        };
    }

    /// Линии фона сцены «свет» по полю из картинки (jump flooding), а не точному.
    pub fn light_field(&self) -> bool {
        self.light2d.light_field
    }

    /// Включает линии фона сцены «свет» по полю из картинки.
    pub fn set_light_field(&mut self, on: bool) {
        self.light2d.light_field = on;
    }

    /// Свечение ярких мест и мягкий переход к белому в сцене «лампы и тени» (4.4).
    pub fn glow(&self) -> bool {
        self.light2d.glow
    }

    /// Включает свечение и мягкий переход к белому со следующего кадра.
    pub fn set_glow(&mut self, on: bool) {
        self.light2d.glow = on;
    }

    /// Лёгкий шум при выводе против полос на плавных переходах (4.4).
    pub fn dither(&self) -> bool {
        self.light2d.dither
    }

    /// Включает шум против полос со следующего кадра.
    pub fn set_dither(&mut self, on: bool) {
        self.light2d.dither = on;
    }

    /// Камера векторных сцен.
    pub fn camera(&self) -> reyvec_vector::Camera2D {
        self.vector2d.camera
    }

    /// Ставит камеру векторных сцен со следующего кадра.
    pub fn set_camera(&mut self, camera: reyvec_vector::Camera2D) {
        self.vector2d.camera = camera;
    }

    /// Камера сцены «3D».
    pub fn space_camera(&self) -> reyvec_sdf::Camera3D {
        // Без сдвига тряски (С.6в): хозяин камеры двигает её настоящее место.
        let mut camera = self.space3d.space_camera;
        camera.eye -= self.space3d.shake_offset;
        camera
    }

    /// Камера сцены «3D» по R: из файла сцены или вид по умолчанию.
    pub fn space_home_camera(&self) -> reyvec_sdf::Camera3D {
        self.space3d.space.home_camera()
    }

    /// Ставит камеру сцены «3D» со следующего кадра.
    pub fn set_space_camera(&mut self, camera: reyvec_sdf::Camera3D) {
        self.space3d.space_camera = camera;
        self.space3d.shake_offset = glam::Vec3::ZERO;
    }

    /// Сколько процессор тратит на подготовку векторного кадра (раскладка фигур, запись
    /// экземпляров и команд), мс, сглажено за последние кадры, сколько в кадре фигур и
    /// сколько из них нарисовано (остальные целиком за краем экрана).
    pub fn vector_cpu(&self) -> VectorCpu {
        VectorCpu {
            shapes: self.vector2d.vector_items,
            drawn: self.vector2d.vector_drawn,
            ..self.vector2d.vector_cpu
        }
    }

    /// Края сводятся «как в редакторах» (`true`) или физически точно.
    pub fn perceptual_edges(&self) -> bool {
        self.vector2d.perceptual_edges
    }

    /// Как сводить края при MSAA, см. `resolve.slang`.
    pub fn set_perceptual_edges(&mut self, on: bool) {
        self.vector2d.perceptual_edges = on;
    }

    /// Что получится, если попросить `wanted`: видеокарта может уметь меньше.
    pub fn msaa_supported(&self, wanted: Msaa) -> Msaa {
        wanted.supported(self.msaa_counts)
    }

    /// Пересобирает конвейеры сцены под сглаживание `wanted` (или ближайшее, которое
    /// умеет видеокарта). Вызывать, когда видеокарта простаивает. Возвращает, что вышло.
    pub fn set_msaa(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        wanted: Msaa,
    ) -> Result<Msaa, GpuError> {
        let msaa = self.msaa_supported(wanted);
        if msaa == self.msaa {
            return Ok(msaa);
        }
        self.set_targets(ctx, res, shaders, msaa, self.scene_format)?;
        if msaa != wanted {
            tracing::warn!(
                "Видеокарта не умеет {}, сглаживание: {}",
                wanted.title(),
                msaa.title()
            );
        }
        tracing::info!("Сглаживание сцены: {}", msaa.title());
        Ok(msaa)
    }

    /// Компактный ли кадр сцены (4 байта на точку, без прозрачности) или точный
    /// (16 бит на канал, как у слоёв).
    pub fn compact_scene(&self) -> bool {
        self.scene_format != LAYER_FORMAT
    }

    /// Умеет ли видеокарта компактный кадр сцены.
    pub fn compact_scene_supported(&self) -> bool {
        self.compact_supported
    }

    /// Компактный или точный кадр сцены (для сравнения скорости и вида). Если видеокарта
    /// компактный не умеет, остаётся точный. Вызывать, когда видеокарта простаивает.
    pub fn set_compact_scene(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        compact: bool,
    ) -> Result<(), GpuError> {
        let format = if compact && self.compact_supported {
            COMPACT_SCENE_FORMAT
        } else {
            LAYER_FORMAT
        };
        if format == self.scene_format {
            return Ok(());
        }
        self.set_targets(ctx, res, shaders, self.msaa, format)?;
        tracing::info!("Кадр сцены: {format:?}");
        Ok(())
    }

    /// Пересобирает конвейеры, которые рисуют в кадр сцены, под сглаживание `msaa` и
    /// формат `format`. Видеокарта простаивает.
    pub(super) fn set_targets(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        msaa: Msaa,
        format: vk::Format,
    ) -> Result<(), GpuError> {
        let stencil = Some(self.vector2d.stencil_format);
        let mut made: Vec<vk::Pipeline> = Vec::new();
        let result = (|| {
            for (name, samples, stencil) in [
                ("triangle", msaa, stencil),
                ("sprite", msaa, stencil),
                ("resolve", Msaa::Off, None),
                ("sdf_demo", msaa, stencil),
                ("sdf_object", msaa, stencil),
                ("particles", msaa, stencil),
                ("raymarch_shade", msaa, stencil),
                ("raymarch_upscale", msaa, stencil),
            ] {
                made.push(build(ctx, res, shaders, name, format, samples, stencil)?);
            }
            self.vector2d
                .vector
                .set_targets(ctx, res, shaders, msaa, format)
        })();
        if let Err(e) = result {
            // SAFETY: конвейеры только что созданы и нигде не используются.
            for p in made {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
            return Err(e);
        }
        // SAFETY: видеокарта простаивает (условие функции).
        unsafe {
            ctx.device.destroy_pipeline(self.basic.triangle, None);
            ctx.device.destroy_pipeline(self.basic.sprites, None);
            ctx.device.destroy_pipeline(self.resolve, None);
            ctx.device.destroy_pipeline(self.basic.sdf, None);
            ctx.device.destroy_pipeline(self.light2d.object, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_draw, None);
            ctx.device.destroy_pipeline(self.space3d.space_shade, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_upscale, None);
        }
        self.basic.triangle = made[0];
        self.basic.sprites = made[1];
        self.resolve = made[2];
        self.basic.sdf = made[3];
        self.light2d.object = made[4];
        self.particles2d.particle_draw = made[5];
        self.space3d.space_shade = made[6];
        self.space3d.space_upscale = made[7];
        self.drop_solid_shade(ctx);
        self.msaa = msaa;
        self.scene_format = format;
        Ok(())
    }

    /// Формат картинки, в которую выводится кадр.
    pub fn output_format(&self) -> vk::Format {
        self.format
    }

    /// Пересобирает конвейер вывода, если поменялся формат окна. Вызывать, когда
    /// видеокарта не использует старый конвейер вывода.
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
        let mut made = Vec::with_capacity(4);
        let result = (|| {
            for name in ["present", "particles", "raymarch_upscale", "raymarch_shade"] {
                made.push(build(ctx, res, shaders, name, format, Msaa::Off, None)?);
            }
            Ok(())
        })();
        if let Err(e) = result {
            // SAFETY: конвейеры только что созданы и нигде не используются.
            for p in made {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
            return Err(e);
        }
        // SAFETY: условие функции; null допустим.
        unsafe {
            ctx.device.destroy_pipeline(self.present, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_glow, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_present, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_present, None);
        }
        self.present = made[0];
        self.particles2d.particle_glow = made[1];
        self.space3d.space_present = made[2];
        self.space3d.space_shade_present = made[3];
        self.drop_solid_shade(ctx);
        self.format = format;
        Ok(())
    }
}
