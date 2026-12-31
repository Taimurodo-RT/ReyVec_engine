//! 2.5D-вид уровня: поле слоя, его запекание и правка кусками.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// 2.5D-вид уровня из файла (7.9): включён ли.
    pub fn level_view(&self) -> bool {
        self.level25d.level_view
    }

    /// Облёт 2.5D-вида для осмотра: повернуть ещё на `yaw` градусов влево-вправо и
    /// `pitch` вверх-вниз. Наклон держится между видом прямо сбоку снизу и почти сверху.
    pub fn orbit_level(&mut self, yaw: f32, pitch: f32) {
        let [y, p] = self.level25d.level_orbit;
        self.level25d.level_orbit = [
            (y + yaw).clamp(-LEVEL_ORBIT_YAW, LEVEL_ORBIT_YAW),
            (p + pitch).clamp(-LEVEL_ORBIT_DOWN, LEVEL_ORBIT_UP),
        ];
    }

    /// Как рисуется 2.5D-вид (7.9б).
    pub fn level_render(&self) -> crate::level3d::LevelRender {
        self.level25d.level_render
    }

    /// Меняет способ рисования 2.5D-вида со следующего кадра.
    pub fn set_level_render(&mut self, render: crate::level3d::LevelRender) {
        self.level25d.level_render = render;
    }

    /// Каким способом кадр уровня строится сейчас. Лист в мире с объёмом (С.4) не
    /// рисуется треугольниками: их карты теней ламп смотрят вдоль −Z уровня и не знают
    /// ни места листа, ни солнца объёма. Вместо них — поле.
    fn level_render_now(&self) -> crate::level3d::LevelRender {
        match self.level25d.level_render {
            crate::level3d::LevelRender::Triangles if self.level25d.world_sheet.is_some() => {
                crate::level3d::LevelRender::Field
            }
            render => render,
        }
    }

    /// Мир с объёмом и листом (С.4): хозяин говорит, где лист стоит в объёме, когда
    /// открывает файл уровня (`None` — обычные сцены). Сцена «из файла» тогда рисует лист
    /// в кадре объёма: F2 меняет плоский вид на объёмный и обратно, мир не
    /// перезагружается. Сцена «3D» — тот же мир облётом.
    pub fn set_world_sheet(&mut self, sheet: Option<reyvec_frame::Sheet>) {
        if self.level25d.world_sheet != sheet {
            self.level25d.world_sheet = sheet;
            self.level25d.level.clear();
        }
    }

    /// Где лист стоит в объёме, если кадр сцены `scene` — мир с объёмом (С.4).
    pub(crate) fn world_sheet(&self, scene: DemoScene) -> Option<&reyvec_frame::Sheet> {
        self.level25d
            .world_sheet
            .as_ref()
            .filter(|_| matches!(scene, DemoScene::File | DemoScene::Space))
    }

    /// Камера мира с объёмом в сцене «из файла» (С.4): плоская или объёмная по F2.
    pub(super) fn world_camera(&self, sheet: &reyvec_frame::Sheet) -> reyvec_sdf::Camera3D {
        crate::level3d::sheet_camera(
            sheet,
            [self.vector2d.camera.center.x, self.vector2d.camera.center.y],
            self.vector2d.camera.zoom,
            self.level25d.level_orbit,
            self.level25d.level_view,
        )
    }

    /// Возвращает 2.5D-вид из облёта к обычному.
    pub fn reset_level_orbit(&mut self) {
        self.level25d.level_orbit = [0.0, 0.0];
    }

    /// Поле уровня 2.5D-вида для панели (7.18в).
    pub fn level_field_status(&self) -> crate::level3d::LevelFieldStatus {
        self.level25d.level.field_status()
    }

    /// Готовое поле уровня — на видеокарту и в 2.5D-вид (7.18в). Если запрос устарел
    /// или картинки не создались, поле не нужно.
    pub(super) fn install_level_field(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        ticket: u64,
        result: crate::demo_load::LevelFieldResult,
        took: std::time::Duration,
    ) {
        let Some(baked) = result else {
            self.level25d.level.field_failed(ticket, None);
            return;
        };
        // Устаревшее поле (мир сменился, вид выключен, набор уже другой) не грузится.
        if !self.level25d.level.field_pending(ticket) {
            return;
        }
        let (mut field, stats) = *baked;
        let (nx, ny) = field.size();
        let extent = vk::Extent2D {
            width: nx,
            height: ny,
        };
        let mut made = Vec::with_capacity(2);
        let mut upload = |format: vk::Format, bytes: &[u8], name: &str| {
            let id = res.create_texture_format(
                ctx,
                nx,
                ny,
                format,
                vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                &format!("{name} {nx}×{ny}"),
            )?;
            made.push(id);
            res.upload_texture_bytes(ctx, id, extent, bytes)?;
            Ok::<_, crate::GpuError>(id)
        };
        let ids = upload(vk::Format::R16G16_SFLOAT, field.bytes(), "поле уровня").and_then(|a| {
            let m = upload(
                vk::Format::R16_UNORM,
                field.material_bytes().unwrap_or(&[]),
                "материалы поля уровня",
            )?;
            Ok([a, m])
        });
        match ids {
            Ok([a, m]) => {
                field.set_texture(a.index());
                field.set_material_texture(m.index());
                let field = reyvec_sdf::shape3d::FieldRef(std::sync::Arc::new(field));
                let ms = took.as_secs_f64() * 1000.0;
                if self.level25d.level.install_field(ticket, field, stats, ms) {
                    self.level25d.level_field_textures.push((ticket, [a, m]));
                } else {
                    res.destroy_texture(a);
                    res.destroy_texture(m);
                }
            }
            Err(e) => {
                tracing::warn!("картинки поля уровня не созданы: {e}");
                for id in made {
                    res.destroy_texture(id);
                }
                self.level25d
                    .level
                    .field_failed(ticket, Some("видеокарта не дала картинку поля"));
            }
        }
    }

    /// Кадр 2.5D-вида: в режиме «поле» — с запеканием поля уровня, в фоне или (без потока
    /// загрузки: снимки, тесты) прямо здесь, тогда кадр собирается заново уже с полем.
    /// Возвращает кадр и сколько пеклось прямо здесь.
    pub(super) fn level_frame(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
    ) -> (crate::level3d::LevelFrame, std::time::Duration) {
        if let Some(old) = self.level25d.level_clear_from
            && self.scene.generation != old
        {
            self.level25d.level_clear_from = None;
            self.level25d.level.clear();
        }
        for (ticket, result, took) in self.loading.take_level_fields() {
            self.install_level_field(ctx, res, ticket, result, took);
        }
        let render = self.level_render_now();
        let mut made =
            self.level25d
                .level
                .frame(&self.scene, &self.vector2d.vector_demo.library, render);
        let mut inline = std::time::Duration::ZERO;
        if let Some((ticket, bake)) = self.level25d.level.take_field_request()
            && let Err(bake) = self.loading.submit_level_field(ticket, bake)
        {
            // Первый кадр больше не нужен; поле в нём держало бы готовое поле, и следующий
            // кадр не смог бы перепечь его на месте.
            drop(made);
            let _zone = crate::cpu_zone!("поле уровня в кадре");
            let started = std::time::Instant::now();
            let result = bake.run().map(Box::new);
            let took = started.elapsed();
            self.install_level_field(ctx, res, ticket, result, took);
            inline = started.elapsed();
            made =
                self.level25d
                    .level
                    .frame(&self.scene, &self.vector2d.vector_demo.library, render);
        }
        // Картинки полей, которые больше не готовы (новый мир, новое поле), — удалить.
        let keep = self.level25d.level.baked_ticket();
        self.level25d.level_field_textures.retain(|(ticket, ids)| {
            let kept = Some(*ticket) == keep;
            if !kept {
                for id in ids {
                    res.destroy_texture(*id);
                }
            }
            kept
        });
        // Куски, перепечённые на месте (7.18г), — в картинки готового поля до проходов 3D.
        let patches = self.level25d.level.take_field_patches();
        if !patches.is_empty() && !self.patch_level_field(ctx, res, &patches) {
            // Картинка разошлась бы с полем: кадр без поля, оно печётся заново.
            tracing::warn!("куски поля уровня не загружены, поле печётся заново");
            self.level25d.level.drop_field();
            made =
                self.level25d
                    .level
                    .frame(&self.scene, &self.vector2d.vector_demo.library, render);
        }
        (made, inline)
    }

    /// Готовит загрузку кусков поля уровня `patches` в его картинки: буфер-источник и
    /// области копий (сама копия — проход «правка поля уровня»). `false` — не вышло.
    pub(super) fn patch_level_field(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        patches: &[crate::level3d::FieldPatch],
    ) -> bool {
        let Some(ticket) = self.level25d.level.baked_ticket() else {
            return true;
        };
        let areas: Vec<[u32; 4]> = patches
            .iter()
            .filter(|p| p.ticket == ticket)
            .map(|p| p.area)
            .collect();
        if areas.is_empty() {
            return true;
        }
        let (Some(field), Some((_, [a, m]))) = (
            self.level25d.level.baked_field(),
            self.level25d
                .level_field_textures
                .iter()
                .find(|(t, _)| *t == ticket),
        ) else {
            return false;
        };
        let (Some(field_image), Some(material_image)) =
            (res.texture_image(*a), res.texture_image(*m))
        else {
            return false;
        };
        let (field_regions, end) = crate::resources::patch_regions(&areas, 4, 0);
        let (material_regions, size) = crate::resources::patch_regions(&areas, 2, end);
        let mut bytes = vec![0u8; size as usize];
        for ((area, f), mr) in areas.iter().zip(&field_regions).zip(&material_regions) {
            let (texels, materials) = field.area_bytes(*area);
            let at = f.buffer_offset as usize;
            bytes[at..at + texels.len()].copy_from_slice(&texels);
            let at = mr.buffer_offset as usize;
            bytes[at..at + materials.len()].copy_from_slice(&materials);
        }
        let staging = match res.create_buffer(
            ctx,
            size.max(16),
            vk::BufferUsageFlags::TRANSFER_SRC,
            BufferMemory::CpuToGpu,
            "куски поля уровня",
        ) {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!("буфер кусков поля уровня не создан: {e}");
                return false;
            }
        };
        res.write_buffer(staging, 0, &bytes);
        let Some(src) = res.buffer_raw(staging) else {
            return false;
        };
        // Удаляется, когда видеокарта закончит этот кадр.
        res.destroy_buffer(staging);
        self.level25d.level_patch = Some(LevelPatch {
            src,
            images: vec![
                (field_image, field_regions),
                (material_image, material_regions),
            ],
        });
        true
    }

    /// Правка снимка мира перед каждым кадром 2.5D-вида (тесты перепекания поля).
    #[cfg(test)]
    pub(crate) fn set_level_edit(&mut self, edit: Option<fn(&mut reyvec_frame::Scene)>) {
        self.level25d.level_edit = edit;
    }

    /// Включает или выключает 2.5D-вид уровня со следующего кадра. Игра не меняется.
    pub fn set_level_view(&mut self, on: bool) {
        // В мире с объёмом (С.4) это только смена камеры: кадр листа тот же, поле не
        // печётся заново.
        if on && !self.level25d.level_view && self.level25d.world_sheet.is_none() {
            self.level25d.level.clear();
            self.level25d.level_clear_from = None;
        }
        self.level25d.level_view = on;
    }
}
