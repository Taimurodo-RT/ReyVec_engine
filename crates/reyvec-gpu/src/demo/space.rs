//! Сцена «3D»: сама сцена, сетки форм, края, поле расстояний, лучи, счётчики и их переключатели.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

/// Сколько времени кадра в фоновой загрузке ([`Demo::set_background_uploads`]) уходит
/// на текстуры моделей.
const TEXTURE_BUDGET: std::time::Duration = std::time::Duration::from_millis(6);

impl Demo {
    /// Хранилище файлов игры (Ар.4в): сетки форм сцены «3D» берутся из него.
    pub fn set_assets(&mut self, assets: std::sync::Arc<reyvec_assets::Assets>) {
        self.space3d.space_assets = Some(assets);
    }

    /// Общее сцены «3D» из кадра мира (Ар.5в). Сцена принята заново — камера из файла
    /// ставится, когда её запись поменялась (или появилась): правка остального файла не
    /// сбивает полёт; сетки форм строятся заново, когда понадобятся.
    pub(crate) fn take_space_look(&mut self, draw: &reyvec_space_draw::SpaceDraw) {
        if draw.loaded != self.space3d.space_loaded {
            self.space3d.space_loaded = draw.loaded;
            if draw.look.camera != self.space3d.look.camera {
                self.space3d.space_camera = draw.look.home_camera;
                self.space3d.shake_offset = glam::Vec3::ZERO;
            }
            self.space3d.space_meshes = None;
            self.space3d.space_meshes_job = None;
            self.space3d.space_meshes_stale = true;
        }
        if !std::sync::Arc::ptr_eq(&draw.look, &self.space3d.look) {
            self.space3d.look = draw.look.clone();
        }
    }

    /// Общее сцены «3D», которая рисуется: материалы, картинки, экраны, эффекты.
    pub fn space_look(&self) -> &reyvec_space_draw::SpaceLook {
        &self.space3d.look
    }

    /// Время сцены «3D» в последнем кадре; `None` — «3D» не рисовалась.
    pub fn space_time(&self) -> Option<f32> {
        self.space3d.space_time
    }

    /// Запускает в фоне постройку сеток форм сцены (8.20а), если они нужны (включён режим
    /// «треугольники») и ещё не строились для этой сцены. Без режима не строятся: это
    /// секунды работы всех ядер процессора. Прежняя постройка, если не закончилась, просто
    /// досчитает и будет забыта.
    pub(super) fn start_space_meshes(&mut self) {
        if !self.space3d.space_triangles || !self.space3d.space_meshes_stale {
            return;
        }
        self.space3d.space_meshes_stale = false;
        let shapes = self.space3d.look.mesh_shapes.clone();
        // Меняющиеся во времени формы (8.20е) остаются лучам: сетка строится один раз.
        // «По предметам» (Тр.4): лучам и формы с `draw: Rays`.
        let look = &self.space3d.look;
        let skip = rays_mask(
            &look.rays_only,
            &look.draw_wishes,
            self.space3d.space_by_object,
        );
        // Тр.4б: «авто» у тех, кто не просил ни лучи, ни сетку, — только в «По предметам».
        let auto: Vec<bool> = if self.space3d.space_by_object {
            (0..shapes.len())
                .map(|i| look.draw_wishes.get(i).copied().flatten().is_none())
                .collect()
        } else {
            Vec::new()
        };
        self.space3d.space_meshes = None;
        let assets = self.space3d.space_assets.clone();
        self.space3d.space_meshes_job = std::thread::Builder::new()
            .name("сетки 3D".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let settings = reyvec_sdf::shape_mesh::MeshSettings::default();
                let mut meshes = reyvec_sdf::shape_mesh::mesh_shapes_in(
                    &shapes,
                    &settings,
                    &skip,
                    assets.as_deref(),
                );
                let to_rays = auto_to_rays(&mut meshes, &shapes, &auto, &settings);
                if to_rays > 0 {
                    tracing::info!(
                        "Сетки 3D: «авто» оставило лучам {to_rays} форм (сетка теряет детали)"
                    );
                }
                tracing::info!(
                    "Сетки 3D: форм {}, с сеткой {}, разных сеток {}, треугольников {} ({:.0} мс)",
                    shapes.len(),
                    meshes.instances.iter().flatten().count(),
                    meshes.unique,
                    meshes.triangles,
                    started.elapsed().as_secs_f64() * 1000.0
                );
                meshes
            })
            .map_err(|e| tracing::warn!("Сетки 3D: поток не запустился: {e}"))
            .ok();
    }

    /// Забирает готовые сетки форм сцены, если фоновая постройка закончилась.
    pub(super) fn poll_space_meshes(&mut self) {
        self.start_space_meshes();
        if self
            .space3d
            .space_meshes_job
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
            && let Some(job) = self.space3d.space_meshes_job.take()
        {
            match job.join() {
                Ok(meshes) => {
                    self.space3d.space_meshes = Some(meshes);
                    self.space3d.space_meshes_generation += 1;
                }
                Err(_) => tracing::warn!("Сетки 3D: постройка упала"),
            }
        }
    }

    /// Режим «треугольники» для 3D (8.20б). По умолчанию — по видеокарте
    /// ([`space_triangles_for_adapter`], 8.20д).
    pub fn space_triangles(&self) -> bool {
        self.space3d.space_triangles
    }

    /// Сетки форм построены, новая постройка не идёт и не ждёт запуска.
    pub fn space_meshes_ready(&self) -> bool {
        self.space3d.space_meshes.is_some()
            && self.space3d.space_meshes_job.is_none()
            && !self.space3d.space_meshes_stale
    }

    /// Снимки всех комнат за окнами пришли в описании сцены (или окон нет).
    pub fn space_rooms_ready(&self) -> bool {
        self.space3d.look.interiors.iter().all(|w| w.bake.is_some())
    }

    /// Включает и выключает режим «треугольники» со следующего кадра.
    pub fn set_space_triangles(&mut self, on: bool) {
        self.space3d.space_triangles = on;
    }

    /// Сколько форм сцены рисуют треугольники и сколько остались лучам (Тр.4): по
    /// построенным сеткам; `None` — сеток нет (режим «лучи» или ещё строятся).
    pub fn space_draw_split(&self) -> Option<(usize, usize)> {
        let meshes = self.space3d.space_meshes.as_ref()?;
        let triangles = meshes.instances.iter().flatten().count();
        Some((triangles, meshes.instances.len() - triangles))
    }

    /// Слушает ли режим «треугольники» поле `draw` предметов (Тр.4, «По предметам»).
    pub fn space_by_object(&self) -> bool {
        self.space3d.space_by_object
    }

    /// Включает и выключает «По предметам» (Тр.4): сетки строятся заново.
    pub fn set_space_by_object(&mut self, on: bool) {
        if self.space3d.space_by_object != on {
            self.space3d.space_by_object = on;
            self.space3d.space_meshes_stale = true;
        }
    }

    /// Буфер сеток из форм на видеокарте: убирает прежний, если сетки сменились, и
    /// грузит новые, когда они построены. За сетками форм в том же буфере — куски земли
    /// (Тр.3б), если землю рисуют треугольники.
    pub(super) fn sync_shape_buffer(&mut self, ctx: &GpuContext, res: &mut GpuResources) {
        let terrain = self.terrain_drawn().cloned();
        let current = (
            self.space3d
                .space_meshes
                .as_ref()
                .map(|_| self.space3d.space_meshes_generation),
            terrain.as_ref().map(|t| t.generation),
        );
        if self.space3d.shape_buffer.as_ref().map(|b| b.source) != Some(current)
            && let Some(old) = self.space3d.shape_buffer.take()
        {
            res.destroy_buffer(old.id);
        }
        if self.space3d.shape_buffer.is_some()
            || current == (None, None)
            || self.space3d.shape_buffer_failed == Some(current)
        {
            return;
        }
        let mut meshes: Vec<std::sync::Arc<reyvec_sdf::shape_mesh::ShapeMesh>> = self
            .space3d
            .space_meshes
            .as_ref()
            .map(|m| m.meshes.clone())
            .unwrap_or_default();
        let shape_count = meshes.len();
        if let Some(t) = &terrain {
            meshes.extend(
                t.pieces
                    .iter()
                    .map(|p| super::space_terrain::piece_mesh(&p.mesh)),
            );
        }
        if meshes.is_empty() {
            return;
        }
        let (words, ranges) = crate::space::shape_mesh_words(&meshes);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let made = res
            .create_buffer(
                ctx,
                bytes.len() as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                    | vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuOnly,
                "сетки из форм 3D",
            )
            .and_then(|id| match res.upload_buffer(ctx, id, &bytes) {
                Ok(()) => Ok(id),
                Err(e) => {
                    res.destroy_buffer(id);
                    Err(e)
                }
            });
        match made {
            Ok(id) => {
                let bounds = meshes
                    .iter()
                    .map(|m| {
                        let (lo, hi) = m.positions.iter().fold(
                            (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN)),
                            |(lo, hi), &p| (lo.min(p), hi.max(p)),
                        );
                        let c = (lo + hi) * 0.5;
                        (c, (hi - c).length())
                    })
                    .collect();
                self.space3d.shape_buffer = Some(ShapeBuffer {
                    id,
                    ranges,
                    bounds,
                    source: current,
                    shape_count,
                });
            }
            Err(e) => {
                // Не пытаться каждый кадр: до новых сеток или нового набора кусков.
                tracing::warn!("Сетки 3D: буфер не создан: {e}");
                self.space3d.shape_buffer_failed = Some(current);
            }
        }
    }

    /// Буфер моделей из файлов (С.9е) для частей моделей кадра `models`: тот же, если
    /// части те же, иначе прежний убирается и собирается новый. Ответ — номер буфера
    /// каждой модели кадра (по порядку `models`), пусто — буфера нет.
    pub(super) fn sync_model_buffer(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        models: &[reyvec_space_draw::ModelPlace],
    ) -> Vec<usize> {
        // Разные части по порядку первого появления; у каждой модели кадра — номер в них.
        let mut keys: Vec<usize> = Vec::new();
        let mut parts: Vec<&[reyvec_space_draw::MeshFrame]> = Vec::new();
        let index: Vec<usize> = models
            .iter()
            .map(|m| {
                let key = std::sync::Arc::as_ptr(&m.parts) as usize;
                match keys.iter().position(|k| *k == key) {
                    Some(i) => i,
                    None => {
                        keys.push(key);
                        parts.push(m.parts.as_slice());
                        keys.len() - 1
                    }
                }
            })
            .collect();
        if self.space3d.model_buffer.as_ref().map(|b| &b.keys) != Some(&keys)
            && let Some(old) = self.space3d.model_buffer.take()
        {
            res.destroy_buffer(old.id);
        }
        if keys.is_empty() {
            return Vec::new();
        }
        if self.space3d.model_buffer.is_some() {
            return index;
        }
        // Для этих частей буфер уже не вышел: не пробовать каждый кадр.
        if self.space3d.model_buffer_failed.as_ref() == Some(&keys) {
            return Vec::new();
        }
        let model_words = if self.space3d.background_uploads {
            // Слова тысяч моделей (куски, вершины) — секунды на процессоре: в фоне, а
            // кадры тем временем идут без моделей из файлов.
            if self.space3d.model_words_job.as_ref().map(|j| &j.0) != Some(&keys) {
                let owned: Vec<std::sync::Arc<Vec<reyvec_space_draw::MeshFrame>>> = {
                    let mut seen: Vec<usize> = Vec::new();
                    models
                        .iter()
                        .filter(|m| {
                            let key = std::sync::Arc::as_ptr(&m.parts) as usize;
                            !seen.contains(&key) && {
                                seen.push(key);
                                true
                            }
                        })
                        .map(|m| m.parts.clone())
                        .collect()
                };
                let job = std::thread::Builder::new()
                    .name("модели 3D на видеокарту".into())
                    .spawn(move || {
                        let parts: Vec<&[reyvec_space_draw::MeshFrame]> =
                            owned.iter().map(|p| p.as_slice()).collect();
                        crate::space::model_mesh_words(&parts)
                    });
                match job {
                    Ok(job) => self.space3d.model_words_job = Some((keys, job)),
                    Err(e) => tracing::warn!("Модели 3D: поток не запустился: {e}"),
                }
                return Vec::new();
            }
            if !self
                .space3d
                .model_words_job
                .as_ref()
                .is_some_and(|j| j.1.is_finished())
            {
                return Vec::new();
            }
            let (_, job) = self.space3d.model_words_job.take().expect("проверено выше");
            match job.join() {
                Ok(w) => w,
                Err(_) => {
                    tracing::warn!("Модели 3D: поток слов упал, модели из файлов не рисуются");
                    self.space3d.model_buffer_failed = Some(keys);
                    return Vec::new();
                }
            }
        } else {
            self.space3d.model_words_job = None;
            crate::space::model_mesh_words(&parts)
        };
        let crate::space::ModelWords {
            words,
            ranges,
            clusters,
            cluster_at,
            cluster_count,
        } = model_words;
        if words.is_empty() {
            return Vec::new();
        }
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let made = res
            .create_buffer(
                ctx,
                bytes.len() as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                    | vk::BufferUsageFlags::TRANSFER_DST
                    // Тени моделей через RT-ядра (Тр.1б): деревья строятся из этих вершин.
                    | if ctx.ray_query {
                        vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR
                    } else {
                        vk::BufferUsageFlags::empty()
                    },
                BufferMemory::GpuOnly,
                "модели из файлов 3D",
            )
            .and_then(|id| match res.upload_buffer(ctx, id, &bytes) {
                Ok(()) => Ok(id),
                Err(e) => {
                    res.destroy_buffer(id);
                    Err(e)
                }
            });
        match made {
            Ok(id) => {
                self.space3d.model_buffer = Some(ModelBuffer {
                    id,
                    keys,
                    ranges,
                    clusters,
                    cluster_at,
                    cluster_count,
                    spheres: Default::default(),
                });
                index
            }
            Err(e) => {
                tracing::warn!("Модели 3D: буфер не создан, модели из файлов не рисуются: {e}");
                self.space3d.model_buffer_failed = Some(keys);
                Vec::new()
            }
        }
    }

    /// Идёт ли режим «треугольники»: включён и сетки сцены на видеокарте.
    pub(super) fn triangles_on(&self) -> bool {
        self.space3d.space_triangles && self.space3d.shape_buffer.is_some()
    }

    /// Ждёт фоновую постройку сеток (тесты: кадр снимается сразу после чтения файла).
    pub(crate) fn wait_space_meshes(&mut self) {
        self.start_space_meshes();
        if let Some(job) = self.space3d.space_meshes_job.take()
            && let Ok(meshes) = job.join()
        {
            self.space3d.space_meshes = Some(meshes);
            self.space3d.space_meshes_generation += 1;
        }
    }

    /// Сетки форм сцены «3D», если уже построены.
    pub fn space_meshes(&self) -> Option<&reyvec_sdf::shape_mesh::SceneMeshes> {
        self.space3d.space_meshes.as_ref()
    }

    /// Загружает текстуры моделей сцены «3D» (8.14б2), если сцена сменилась, и убирает
    /// прежние. Ответ — номер картинки каждой текстуры сцены в общем списке (None — не
    /// загрузилась: материал рисуется своим цветом, причина в журнале).
    pub(super) fn sync_space_textures(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
    ) -> Vec<Option<u32>> {
        // Уже загруженные — начало списка сцены (в фоне грузится понемногу за кадр).
        let same = self.space3d.space_textures.len() <= self.space3d.look.textures.len()
            && self
                .space3d
                .space_textures
                .iter()
                .zip(&self.space3d.look.textures)
                .all(|((old, _), new)| std::sync::Arc::ptr_eq(old, new));
        if !same {
            for (_, id) in self.space3d.space_textures.drain(..) {
                if let Some(id) = id {
                    res.destroy_texture(id);
                }
            }
        }
        let started = std::time::Instant::now();
        let from = self.space3d.space_textures.len();
        {
            for (k, t) in self.space3d.look.textures.iter().enumerate().skip(from) {
                // Сотни картинок большой сцены — секунды: в фоне не больше
                // [`TEXTURE_BUDGET`] за кадр, остальные — в следующих кадрах (пока
                // материал рисуется своим цветом).
                if self.space3d.background_uploads && k > from && started.elapsed() > TEXTURE_BUDGET
                {
                    break;
                }
                let name = format!("текстура модели {}", k + 1);
                let id = match res
                    .create_texture_levels(ctx, t.width, t.height, &t.levels, !t.linear, &name)
                {
                    Ok(id) => Some(id),
                    Err(e) => {
                        tracing::warn!("Сцена 3D: {name} не загрузилась: {e}");
                        None
                    }
                };
                self.space3d.space_textures.push((t.clone(), id));
            }
        }
        let mut slots: Vec<Option<u32>> = self
            .space3d
            .space_textures
            .iter()
            .map(|(_, id)| id.map(|id| id.index()))
            .collect();
        slots.resize(self.space3d.look.textures.len(), None);
        slots
    }

    /// Большая сцена грузится на видеокарту в фоне (окно, где сидит человек): модели из
    /// файлов появляются через несколько кадров, текстуры — понемногу за кадр, зато
    /// кадры не стоят. Выключено (по умолчанию: снимки, замеры, тесты) — всё сразу.
    pub fn set_background_uploads(&mut self, on: bool) {
        self.space3d.background_uploads = on;
    }

    /// Загружает картинки кирпичей поля сцены «3D» (8.15), если сцена сменилась, и
    /// убирает прежние. Номер картинки кирпич узнаёт сам (`Brick::set_texture`): его
    /// программа читает номер при сборке кадра. Не загрузился — модель без тени, причина
    /// в журнале.
    pub(super) fn sync_space_bricks(&mut self, ctx: &GpuContext, res: &mut GpuResources) {
        let same = self.space3d.space_bricks.len() == self.space3d.look.bricks.len()
            && self
                .space3d
                .space_bricks
                .iter()
                .zip(&self.space3d.look.bricks)
                .all(|((old, _), new)| old == new);
        if same {
            return;
        }
        for (_, id) in self.space3d.space_bricks.drain(..) {
            if let Some(id) = id {
                res.destroy_texture(id);
            }
        }
        for (k, brick) in self.space3d.look.bricks.iter().enumerate() {
            let b = &brick.0;
            let (width, height) = b.image_size();
            let [nx, ny, nz] = b.size();
            let name = format!("кирпич поля {} ({nx}×{ny}×{nz})", k + 1);
            let made = res
                .create_texture_format(
                    ctx,
                    width,
                    height,
                    vk::Format::R16_SFLOAT,
                    vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                    &name,
                )
                .and_then(|id| {
                    let extent = vk::Extent2D { width, height };
                    match res.upload_texture_bytes(ctx, id, extent, &b.bytes()) {
                        Ok(()) => Ok(id),
                        Err(e) => {
                            res.destroy_texture(id);
                            Err(e)
                        }
                    }
                });
            let id = match made {
                Ok(id) => {
                    b.set_texture(id.index());
                    Some(id)
                }
                Err(e) => {
                    tracing::warn!("Сцена 3D: {name} не загрузился, модель без тени: {e}");
                    None
                }
            };
            self.space3d.space_bricks.push((brick.clone(), id));
        }
    }

    /// Тени моделей от плоскостей граней, как до 8.15 (для сравнения с кирпичами поля).
    pub fn plane_shadows(&self) -> bool {
        self.space3d.space_plane_shadows
    }

    /// Включает тени моделей от плоскостей граней (выключено — от кирпичей поля).
    pub fn set_plane_shadows(&mut self, on: bool) {
        self.space3d.space_plane_shadows = on;
    }

    /// Тени моделей картами (Тр.1): включены ли.
    pub fn model_shadow_maps(&self) -> bool {
        self.space3d.model_shadow_maps
    }

    /// Фейковые интерьеры (проба): режим и снимки на видеокарте.
    pub fn interiors(&self) -> (Option<crate::InteriorMode>, Option<(usize, usize)>) {
        let i = &self.space3d.interiors;
        (i.mode(), i.stats())
    }

    /// Включает фейковые интерьеры (проба) со следующего кадра.
    pub fn set_interiors(&mut self, mode: Option<crate::InteriorMode>) {
        self.space3d.interiors.set_mode(mode);
    }

    /// Включает тени моделей картами (Тр.1) со следующего кадра.
    pub fn set_model_shadow_maps(&mut self, on: bool) {
        self.space3d.model_shadow_maps = on;
    }

    /// Снимает деревья треугольников моделей (Тр.1б), если тени через них в кадре не
    /// нужны: память отдаётся через несколько кадров.
    pub(super) fn forget_model_rays(&mut self, ctx: &GpuContext) {
        if let Some(rays) = self.space3d.model_rays.as_mut() {
            rays.forget(ctx);
        }
    }

    /// Модели из файлов собираются в кадре треугольниками, как до С.9е (сравнение).
    pub fn set_models_per_frame(&mut self, on: bool) {
        self.space3d.space_models_per_frame = on;
    }

    /// Экраны интерфейса в мире сцены «3D» (И.7): имя экрана и размер картинки.
    pub fn space_screens(&self) -> Vec<(String, [u32; 2])> {
        self.space3d
            .look
            .screens
            .iter()
            .map(|s| (s.key.clone(), s.pixels))
            .collect()
    }

    /// Луч из глаза камеры сцены «3D» через точку её картинки `screen` (x, y от −1 до 1,
    /// y вверх): откуда и куда. `aspect` — ширина картинки, делённая на высоту. По нему
    /// мир ищет экран под мышью (И.7б, Ар.5в).
    pub fn space_ray(&self, screen: [f32; 2], aspect: f32) -> (glam::Vec3, glam::Vec3) {
        self.space3d.space_camera.ray(screen, aspect)
    }

    /// Считать ли значки над моделями сцены «3D» (И.9б) со следующего кадра.
    pub fn set_space_marks(&mut self, on: bool) {
        self.space3d.space_marks_on = on;
        if !on {
            self.space3d.space_marks.clear();
        }
    }

    /// Значки только над моделями, чьё имя начинается с `prefix` (пусто — над всеми):
    /// остальным ни точек, ни лучей стен. В Bistro (1296 моделей, ни одного станка)
    /// значки всех моделей стоили 4 мс процессора на 5080.
    pub fn set_space_marks_prefix(&mut self, prefix: &'static str) {
        self.space3d.space_marks_prefix = prefix;
        self.space3d.space_marks.clear();
    }

    /// Значки над моделями сцены «3D» в последнем кадре (И.9б), по одному на модель в
    /// порядке файла. Пусто — не просили или кадр был не сценой «3D».
    pub fn space_marks(&self) -> &[SpaceMark] {
        if self.space3d.space_time.is_some() {
            &self.space3d.space_marks
        } else {
            &[]
        }
    }

    /// То, что в руке, в сцене «3D» (И.7г): `lift` — насколько достано (0 — убрано),
    /// `face` — насколько поднесено к лицу; оба от 0 до 1, со следующего кадра.
    pub fn set_space_hand(&mut self, lift: f32, face: f32) {
        self.space3d.space_hand = [lift, face];
    }

    /// Есть ли в сцене «3D» экран в руке (И.7г).
    pub fn space_has_held_screen(&self) -> bool {
        self.space3d.look.has_held_screen
    }

    /// Сколько предметов в сцене «3D».
    pub fn space_objects(&self) -> usize {
        self.space3d.look.object_count
    }

    /// Включена ли сетка отсева в последнем объёмном кадре: в сцене «3D» её выключает
    /// `culling: false` в файле, у 2.5D-вида она есть всегда.
    pub fn space_culling(&self) -> bool {
        self.space3d.space_culled
    }

    /// Список пикселей краёв (7.6о) кадра `slot` для кадра размера `extent`: создаётся
    /// при первой надобности и пересоздаётся, когда кадр стал больше. Вместе с ним —
    /// буфер на заголовок списка, куда проход «края 3D: поиск» копирует начало списка со счётчиками
    /// пикселей для панели (7.18б, 7.19а). `None` — не вышло (тогда края не сглаживаются).
    pub(super) fn edge_list(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
        solid: bool,
    ) -> Option<(vk::DeviceAddress, vk::Buffer, vk::Buffer, u32)> {
        // Заголовок, две половины по пикселю кадра (include/edges.slang, 8.11б), доли
        // света ненадёжных пикселей и список работ их лучей (по 4 слова на пиксель края,
        // 8.25). Когда в кадре (`solid`) или в прошлых сценах были сплошные материалы, дальше — место лучей краёв
        // (edge_rays_at): по 4 слова на луч, лучей — половина пикселей кадра. Лучи сверх
        // места шагает сам вариант со сплошными материалами.
        let wh = extent.width * extent.height;
        let rays = if solid || self.space3d.space_shade_solid.is_some() {
            wh / 2
        } else {
            0
        };
        let size = EDGE_HEADER as u64 * 4
            + 2 * u64::from(wh) * 4
            + 8 * u64::from(MAX_EDGE_PIXELS) * 4
            + u64::from(rays) * 16;
        let entry = self.space3d.space_edge_lists.get_mut(slot)?;
        if entry.is_some_and(|(_, have)| have < size)
            && let Some((id, _)) = entry.take()
        {
            res.destroy_buffer(id);
        }
        if entry.is_none() {
            match res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::INDIRECT_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::GpuOnly,
                &format!("края 3D, кадр {slot}"),
            ) {
                Ok(id) => *entry = Some((id, size)),
                Err(e) => {
                    tracing::warn!("буфер краёв 3D: {e}");
                    return None;
                }
            }
        }
        let (id, _) = (*entry)?;
        let count = self.space3d.space_edge_counts.get_mut(slot)?;
        if count.is_none() {
            match res.create_buffer(
                ctx,
                EDGE_HEADER as u64 * 4,
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                &format!("число краёв 3D, кадр {slot}"),
            ) {
                Ok(id) => {
                    // Панель читает буфер до первого кадра ячейки: пусть там будет 0, а не
                    // старая память (память видна процессору сразу, HOST_COHERENT).
                    res.write_buffer(id, 0, &[0; EDGE_HEADER * 4]);
                    *count = Some(id);
                }
                Err(e) => {
                    tracing::warn!("буфер числа краёв 3D: {e}");
                    return None;
                }
            }
        }
        let count = (*count)?;
        Some((
            res.buffer_address(id),
            res.buffer_raw(id)?,
            res.buffer_raw(count)?,
            rays,
        ))
    }

    /// Список рисования кусочков моделей (Кл.1) кадра `slot` на `slots` команд: создаётся
    /// при первой надобности и пересоздаётся, когда стал мал. Вместе с ним — буфер, куда
    /// копируется его заголовок (видно кусков и треугольников) для панели. `None` — не
    /// вышло (тогда модели рисуются, как до Кл.1).
    pub(super) fn cluster_list(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        slots: u32,
        extent: vk::Extent2D,
    ) -> Option<super::ClusterFrame> {
        // Заголовок, команды первого и второго прохода, метки окон (Кл.2).
        let size = (u64::from(super::CLUSTER_HEADER_WORDS) + 9 * u64::from(slots)) * 4;
        let entry = self.space3d.cluster_lists.get_mut(slot)?;
        if entry.is_some_and(|(_, have)| have < size)
            && let Some((id, _)) = entry.take()
        {
            res.destroy_buffer(id);
        }
        if entry.is_none() {
            // С запасом: список растёт вместе с видимыми местами, не пересоздавать каждый
            // кадр.
            let size = size.next_power_of_two().max(4096);
            match res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::INDIRECT_BUFFER
                    | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::GpuOnly,
                &format!("кусочки моделей, кадр {slot}"),
            ) {
                Ok(id) => *entry = Some((id, size)),
                Err(e) => {
                    tracing::warn!("список кусочков моделей: {e}");
                    return None;
                }
            }
        }
        let (id, _) = (*entry)?;
        let count = self.space3d.cluster_counts.get_mut(slot)?;
        if count.is_none() {
            match res.create_buffer(
                ctx,
                4 * u64::from(super::CLUSTER_HEADER_WORDS),
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                &format!("число кусочков моделей, кадр {slot}"),
            ) {
                Ok(id) => {
                    res.write_buffer(id, 0, &[0; 4 * super::CLUSTER_HEADER_WORDS as usize]);
                    *count = Some(id);
                }
                Err(e) => {
                    tracing::warn!("буфер числа кусочков моделей: {e}");
                    return None;
                }
            }
        }
        let count = (*count)?;
        let hiz = self.hiz_frame(ctx, res, extent);
        let frame = super::ClusterFrame {
            list: res.buffer_raw(id)?,
            address: res.buffer_address(id),
            counts: res.buffer_raw(count)?,
            slots,
            hiz,
        };
        if let Some(n) = self.space3d.cluster_slots.get_mut(slot) {
            *n = slots;
        }
        if let Some(o) = self.space3d.cluster_occlusion.get_mut(slot) {
            *o = hiz.is_some();
        }
        Some(frame)
    }

    /// Пирамида глубины (Кл.2) для кадра `extent`, если отсев закрытых включён: одна на
    /// все кадры, пересоздаётся, когда стала мала (новая — «не построена»). `None` — отсев
    /// выключен или буфер не вышел.
    fn hiz_frame(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        extent: vk::Extent2D,
    ) -> Option<super::HizFrame> {
        if !self.space3d.model_occlusion || self.space3d.space_hiz_build == vk::Pipeline::null() {
            return None;
        }
        let words = crate::hiz::words(extent.width, extent.height);
        if self.space3d.hiz.is_some_and(|(_, have)| have < words)
            && let Some((id, _)) = self.space3d.hiz.take()
        {
            res.destroy_buffer(id);
        }
        let mut reset = false;
        if self.space3d.hiz.is_none() {
            match res.create_buffer(
                ctx,
                4 * words as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                    | vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuOnly,
                "пирамида глубины",
            ) {
                Ok(id) => {
                    self.space3d.hiz = Some((id, words));
                    reset = true;
                }
                Err(e) => {
                    tracing::warn!("пирамида глубины: {e}");
                    return None;
                }
            }
        }
        let (id, _) = self.space3d.hiz?;
        Some(super::HizFrame {
            buffer: res.buffer_raw(id)?,
            address: res.buffer_address(id),
            reset,
        })
    }

    /// Счётчики кусочков моделей (Кл.1) последнего законченного кадра ячейки `slot` (его
    /// забор дождались): видно кусков, видно треугольников и кусков проверено; `None` —
    /// тот кадр шёл без кусков.
    pub(super) fn cluster_counts(&self, res: &GpuResources, slot: usize) -> Option<ModelClusters> {
        let slots = *self.space3d.cluster_slots.get(slot)?;
        if slots == 0 {
            return None;
        }
        let id = (*self.space3d.cluster_counts.get(slot)?)?;
        let bytes = res.read_buffer(id, 4 * super::CLUSTER_HEADER_WORDS as usize)?;
        let word =
            |k: usize| u32::from_ne_bytes(bytes[4 * k..4 * k + 4].try_into().unwrap_or_default());
        let occlusion = self
            .space3d
            .cluster_occlusion
            .get(slot)
            .copied()
            .unwrap_or(false);
        Some(ModelClusters {
            seen: word(0) + word(2),
            triangles: word(1) + word(3),
            checked: slots,
            total: 0,
            // Отложено первым проходом и не открылось во втором.
            hidden: word(4).saturating_sub(word(2)),
            occlusion,
        })
    }

    /// То же, что [`Self::cluster_counts`], но ячейка забывается: следующий кадр без кусков
    /// ответит `None`.
    pub(super) fn take_cluster_counts(
        &mut self,
        res: &GpuResources,
        slot: usize,
    ) -> Option<ModelClusters> {
        let counts = self.cluster_counts(res, slot);
        if let Some(n) = self.space3d.cluster_slots.get_mut(slot) {
            *n = 0;
        }
        counts
    }

    /// Счётчики кусочков моделей (Кл.1) для панели из счётчиков кадра.
    pub(super) fn model_cluster_stats(&self, counts: ModelClusters) -> ModelClusters {
        ModelClusters {
            total: self
                .space3d
                .model_buffer
                .as_ref()
                .map_or(0, |b| b.cluster_count),
            ..counts
        }
    }

    /// Кусочки моделей последнего законченного кадра ячейки `slot` (для снимков без окна).
    pub fn model_clusters_of(&self, res: &GpuResources, slot: usize) -> Option<ModelClusters> {
        self.cluster_counts(res, slot)
            .map(|c| self.model_cluster_stats(c))
    }

    /// Растяжение уменьшенной «3D» через FSR 1 (EASU): включено ли (панель).
    pub fn space_fsr1(&self) -> bool {
        self.space3d.space_fsr1
    }

    /// Растяжение FSR 1: выключено — кривая Катмулла — Рома (7.14), как раньше.
    pub fn set_space_fsr1(&mut self, on: bool) {
        self.space3d.space_fsr1 = on;
    }

    /// Флаги шейдера растяжения (`raymarch_upscale.slang`) от настроек.
    pub(super) fn upscale_flags(&self) -> u32 {
        if !self.space3d.space_fsr1 {
            return 0;
        }
        super::UPSCALE_FLAG_FSR1 | (u32::from(self.space3d.space_rcas) * super::UPSCALE_FLAG_RCAS)
    }

    /// Резкость RCAS после растяжения FSR 1 (Гр.2): включена ли (панель).
    pub fn space_rcas(&self) -> bool {
        self.space3d.space_rcas
    }

    /// Резкость RCAS: работает только вместе с растяжением FSR 1.
    pub fn set_space_rcas(&mut self, on: bool) {
        self.space3d.space_rcas = on;
    }

    /// Отсев кусочков, закрытых другими (Кл.2): включён ли (панель).
    pub fn model_occlusion(&self) -> bool {
        self.space3d.model_occlusion
    }

    /// Отсев кусочков, закрытых другими (Кл.2): выключено — куски отсеиваются только по
    /// кадру и спиной, как в Кл.1 (сравнение времени «полигонов 3D»).
    pub fn set_model_occlusion(&mut self, on: bool) {
        self.space3d.model_occlusion = on;
    }

    /// Кусочки моделей (Кл.1): включены ли (панель).
    pub fn model_clusters(&self) -> bool {
        self.space3d.model_clusters
    }

    /// Кусочки моделей (Кл.1): выключено — модели из файлов рисуются целыми частями, как
    /// раньше (сравнение времени «полигонов 3D»).
    pub fn set_model_clusters(&mut self, on: bool) {
        self.space3d.model_clusters = on;
    }

    /// Кусочки моделей сами (по умолчанию): только когда они окупаются
    /// ([`clusters_pay`]: много моделей или треугольников в кадре). На 5080 в небольших
    /// сценах (деревья, дома) кусочки стоили видеокарте на 0,25–0,3 мс больше, их выигрыш —
    /// процессор больших сцен (Bistro). Выключено — кусочки всегда, если включены.
    pub fn set_model_clusters_auto(&mut self, on: bool) {
        self.space3d.model_clusters_auto = on;
    }

    /// Кусочки моделей сами решают, нужны ли они (панель).
    pub fn model_clusters_auto(&self) -> bool {
        self.space3d.model_clusters_auto
    }

    /// Число пикселей края в последнем законченном кадре ячейки `slot` (счётчик списка
    /// краёв, скопированный проходом «края 3D: поиск»). Кадр ячейки должен быть закончен
    /// (его забор дождались). `None` — списка краёв у ячейки нет.
    pub fn edge_pixels(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        self.edge_word(res, slot, 3)
    }

    /// Сколько из них «ненадёжных» (7.19а, проход «края 3D» считает им свои лучи тени);
    /// условия — как у [`Self::edge_pixels`].
    pub fn edge_unreliable(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        // С четырьмя и с двумя лучами (8.11б).
        Some(self.edge_word(res, slot, 4)? + self.edge_word(res, slot, 7)?)
    }

    /// Сколько пикселей края получили два луча вместо четырёх (8.11б: уменьшенное
    /// разрешение или «края: два луча вдали»); условия — как у [`Self::edge_pixels`].
    pub fn edge_pairs(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        Some(self.edge_word(res, slot, 7)? + self.edge_word(res, slot, 8)?)
    }

    /// Слово `index` начала списка краёв, скопированного для процессора.
    pub(super) fn edge_word(&self, res: &GpuResources, slot: usize, index: usize) -> Option<u32> {
        let id = (*self.space3d.space_edge_counts.get(slot)?)?;
        let bytes = res.read_buffer(id, EDGE_HEADER * 4)?;
        Some(u32::from_ne_bytes(
            bytes.get(index * 4..index * 4 + 4)?.try_into().ok()?,
        ))
    }

    /// Счётчики последнего кадра сцены «3D» или 2.5D-вида для панели (7.18б); `None` —
    /// последний кадр был не объёмный.
    pub fn space_stats(&self) -> Option<SpaceStats> {
        self.space3d.space_stats
    }

    /// Запечённое поле расстояний сцены «3D» (7.10б): включено ли и умеет ли видеокарта.
    pub fn space_field(&self) -> (bool, bool) {
        (
            self.space3d.space_field.enabled,
            self.space3d.space_field_bake != vk::Pipeline::null(),
        )
    }

    /// Включает или выключает запечённое поле со следующего кадра (включённое
    /// считается заново целиком).
    pub fn set_space_field(&mut self, on: bool) {
        self.space3d.space_field.enabled = on;
        self.space3d.space_field.window.reset();
        self.space3d.space_field.skip();
    }

    /// Замер пересчёта поля (IsoClay, С.0г): кубики у шара пересчитываются каждый кадр.
    pub fn set_space_field_stress(&mut self, sphere: Option<(glam::Vec3, f32)>) {
        self.space3d.space_field.stress = sphere;
    }

    /// Кубиков поля в последнем кадре: всего и с формами рядом (второе — только при
    /// замере пересчёта).
    pub fn space_field_bricks(&self) -> (usize, usize) {
        (
            self.space3d.space_field.last_bricks,
            self.space3d.space_field.last_busy,
        )
    }

    /// Затенение в углах из поля (7.10г): включено ли и можно ли (поле включено).
    pub fn space_ao_field(&self) -> (bool, bool) {
        let (on, can) = self.space_field();
        (self.space3d.space_field.ao_from_field, on && can)
    }

    /// Дальние пробы затенения в углах берут число поля вместо расчёта форм.
    pub fn set_space_ao_field(&mut self, on: bool) {
        self.space3d.space_field.ao_from_field = on;
    }

    /// Буфер запечённого поля (для проверки в тестах: читается после кадра).
    pub(crate) fn space_field_buffer(
        &self,
    ) -> Option<(BufferId, reyvec_sdf::field3d::FieldWindow)> {
        Some((
            self.space3d.space_field.buffer()?,
            self.space3d.space_field.window.clone(),
        ))
    }

    /// Сглаживание краёв форм сцены «3D» (7.6о): включено ли и умеет ли видеокарта.
    pub fn space_smooth(&self) -> (bool, bool) {
        (
            self.space3d.space_smooth,
            self.space3d.space_edges != vk::Pipeline::null(),
        )
    }

    /// Включает или выключает сглаживание краёв форм сцены «3D».
    pub fn set_space_smooth(&mut self, on: bool) {
        self.space3d.space_smooth = on;
    }

    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub fn post_aa(&self) -> bool {
        self.space3d.post_aa
    }

    /// Включает и выключает 8.12а.
    pub fn set_post_aa(&mut self, on: bool) {
        self.space3d.post_aa = on;
    }

    /// Отражения у блестящих материалов (Л1).
    pub fn reflections(&self) -> bool {
        self.space3d.reflections
    }

    /// Включает и выключает отражения (Л1).
    pub fn set_reflections(&mut self, on: bool) {
        self.space3d.reflections = on;
    }

    /// Размытые отражения шероховатых материалов (Л2).
    pub fn glossy(&self) -> bool {
        self.space3d.glossy
    }

    /// Включает и выключает размытые отражения (Л2): выключенные — везде резкие.
    pub fn set_glossy(&mut self, on: bool) {
        self.space3d.glossy = on;
    }

    /// Эталон 3D (трассировка путей с накоплением) включён.
    pub fn path_ref(&self) -> bool {
        self.space3d.path_ref.enabled
    }

    /// Включает и выключает эталон 3D.
    pub fn set_path_ref(&mut self, on: bool) {
        self.space3d.path_ref.enabled = on && self.space3d.space_path != vk::Pipeline::null();
    }

    /// Сколько отскоков у путей эталона (тесты: 0 — только прямой свет).
    pub fn set_path_bounces(&mut self, bounces: u32) {
        self.space3d.path_ref.bounces = bounces;
    }

    /// Сколько кадров эталон 3D уже накопил; `None` — он выключен.
    pub fn path_samples(&self) -> Option<u32> {
        self.space3d.path_ref.samples()
    }

    /// Идёт ли в кадре сглаживание по картинке: включено и шейдер собран.
    pub(super) fn post_aa_on(&self) -> bool {
        self.space3d.space_smooth
            && self.space3d.post_aa
            && self.space3d.space_post_aa != vk::Pipeline::null()
    }

    /// Поле уровня до перебора объектов (7.18д3) или, для сравнения, в общем переборе.
    pub(crate) fn set_level_field_apart(&mut self, on: bool) {
        self.level25d.level_field_apart = on;
    }

    /// Длинный шаг в пустоте (7.18д4): у клеток сетки отсева своё свободное расстояние.
    pub fn space_free(&self) -> bool {
        self.space3d.space_free
    }

    /// Включает или выключает длинный шаг в пустоте (выключенный — как до 7.18д4, для
    /// сравнения картинки и времени).
    pub fn set_space_free(&mut self, on: bool) {
        self.space3d.space_free = on;
    }

    /// Сетка отсева по плотным коробкам предметов (8.8а).
    pub fn space_boxes(&self) -> bool {
        self.space3d.space_boxes
    }

    /// Сетка по коробкам или по шарам, как до 8.8а (для сравнения времени).
    pub fn set_space_boxes(&mut self, on: bool) {
        self.space3d.space_boxes = on;
    }

    /// Шаг луча отсеивает предметы и по коробке (М.1в).
    pub fn space_object_boxes(&self) -> bool {
        self.space3d.space_object_boxes
    }

    /// Коробки предметов в шаге луча или только шары, как до М.1в (для сравнения).
    pub fn set_space_object_boxes(&mut self, on: bool) {
        self.space3d.space_object_boxes = on;
    }

    /// Тени через RT-ядра (опыт Р1): `None` — видеокарта не умеет, иначе включены ли.
    pub fn space_rt(&self) -> Option<bool> {
        self.rt_ready().then_some(self.space3d.space_rt)
    }

    /// Включает или выключает тени через RT-ядра со следующего кадра (без RT-ядер — ничего).
    pub fn set_space_rt(&mut self, on: bool) {
        self.space3d.space_rt = on && self.rt_ready();
    }

    /// Тени моделей по треугольникам через RT-ядра (Тр.1б): `None` — видеокарта не умеет,
    /// иначе включены ли.
    pub fn model_rt_shadows(&self) -> Option<bool> {
        (self.space3d.space_shadow_rt != vk::Pipeline::null())
            .then_some(self.space3d.model_rt_shadows)
    }

    /// Включает тени моделей через RT-ядра (Тр.1б) со следующего кадра (без RT-ядер —
    /// ничего).
    pub fn set_model_rt_shadows(&mut self, on: bool) {
        self.space3d.model_rt_shadows = on && self.space3d.space_shadow_rt != vk::Pipeline::null();
    }

    /// Дерево треугольников моделей кадра (Тр.1б): готовит нижние деревья для буфера
    /// моделей, пишет места частей моделей кадра в ячейку `slot` и адрес дерева в слова
    /// сцены. Возвращает ячейку, чьё дерево построить в кадре, или `None` (не вышло).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn model_rays(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        words: &mut [u32],
        slot: usize,
        models: &[reyvec_space_draw::ModelPlace],
        index: &[usize],
        (glass, cutout): (&[bool], &[bool]),
    ) -> Option<usize> {
        let _zone = crate::cpu_zone!("тени моделей RT");
        let buffer = self.space3d.model_buffer.as_ref()?;
        if self.space3d.model_rays.is_none() {
            let frames = self.space3d.space_edge_lists.len().max(1);
            match crate::rt_models::ModelRays::new(ctx, frames) {
                Ok(rays) => self.space3d.model_rays = rays,
                Err(e) => {
                    tracing::warn!("Тени моделей через RT-ядра: деревья не созданы: {e}");
                    self.space3d.model_rt_shadows = false;
                    return None;
                }
            }
        }
        let rays = self.space3d.model_rays.as_mut()?;
        // У каждой модели буфера части берутся с первой её копии.
        let mut first = vec![usize::MAX; buffer.ranges.len()];
        for (n, &b) in index.iter().enumerate() {
            if let Some(f) = first.get_mut(b)
                && *f == usize::MAX
            {
                *f = n;
            }
        }
        // Тень части: стекло — нет; вырез по прозрачности — по текстуре (`Some(true)`).
        let kind = |b: usize, k: usize| {
            let part = first.get(b).and_then(|&n| models.get(n))?.parts.get(k)?;
            let m = part.material as usize;
            (glass.get(m) != Some(&true)).then(|| cutout.get(m) == Some(&true))
        };
        if let Err(e) = rays.prepare(
            ctx,
            buffer.id,
            res.buffer_address(buffer.id),
            &buffer.ranges,
            kind,
        ) {
            tracing::warn!("Тени моделей через RT-ядра: деревья частей не созданы: {e}");
            rays.forget(ctx);
            self.space3d.model_rt_shadows = false;
            return None;
        }
        let places = models.iter().zip(index).flat_map(|(m, &b)| {
            let parts = buffer.ranges.get(b).map_or(0, Vec::len);
            let (from, to) = m.only.unwrap_or((0, parts));
            let matrix = crate::rt_models::place_matrix(m.rot, m.at);
            (from..to.min(parts)).map(move |k| (b, k, matrix))
        });
        let tlas = rays.write_places(slot, places)?;
        crate::space::set_model_rays(words, tlas).then_some(slot)
    }

    pub(super) fn rt_ready(&self) -> bool {
        self.space3d.ray_boxes.is_some() && self.space3d.space_shadow_rt != vk::Pipeline::null()
    }

    /// Тени из прошлого кадра, пока камера стоит (опыт Р3): включены ли.
    pub fn shadow_reuse(&self) -> bool {
        self.space3d.shadow_reuse.enabled
    }

    /// Включает или выключает тени из прошлого кадра со следующего кадра.
    pub fn set_shadow_reuse(&mut self, on: bool) {
        self.space3d.shadow_reuse.enabled = on;
    }

    /// Кэш солнца (опыт Р2): `None` — конвейера печи нет, иначе включён ли.
    pub fn sun_cache(&self) -> Option<bool> {
        (self.space3d.space_sun_bake != vk::Pipeline::null())
            .then_some(self.space3d.sun_cache.enabled)
    }

    /// Включает или выключает кэш солнца со следующего кадра (включённый печётся заново,
    /// у выключенного картинка и буферы освобождаются).
    pub fn set_sun_cache(&mut self, on: bool) {
        self.space3d.sun_cache.enabled = on && self.space3d.space_sun_bake != vk::Pipeline::null();
    }

    /// Проверки рисуют один кадр (Ар.5а): карта кэша солнца меньше и печётся в нём
    /// целиком.
    pub(crate) fn set_sun_cache_one_frame(&mut self) {
        self.space3d.sun_cache.side = 2048;
        self.space3d.sun_cache.per_frame = 16;
    }

    /// Замер «краёв 3D» по частям (8.1).
    pub fn edge_probe(&self) -> EdgeProbe {
        self.space3d.edge_probe
    }

    /// Картинки экранов интерфейса в мире (И.7) для следующих кадров: имя экрана (`ui`
    /// у `Screen` в файле сцены) и номер картинки в общем списке текстур.
    pub fn set_world_screens(&mut self, screens: Vec<(String, u32)>) {
        self.space3d.world_screens = screens;
    }

    /// Режим показа 3D (Ур.8) со следующего кадра.
    pub fn set_space_view(&mut self, view: crate::demo::SpaceView) {
        self.space3d.view_mode = view;
    }

    /// Выбирает, что проход «края 3D» пропускает для замера (со следующего кадра).
    pub fn set_edge_probe(&mut self, probe: EdgeProbe) {
        self.space3d.edge_probe = probe;
    }

    /// Складки без доп. лучей в «краях 3D» (8.2).
    pub fn edge_creases(&self) -> bool {
        self.space3d.edge_creases
    }

    /// Включает и выключает складки без доп. лучей (выключено — как до 8.2).
    pub fn set_edge_creases(&mut self, on: bool) {
        self.space3d.edge_creases = on;
    }

    /// Точные тени краёв только у границы тени (8.2б).
    pub fn edge_shadow_reuse(&self) -> bool {
        self.space3d.edge_shadow_reuse
    }

    /// Включает и выключает 8.2б (выключено — точные тени у всех ненадёжных краёв).
    pub fn set_edge_shadow_reuse(&mut self, on: bool) {
        self.space3d.edge_shadow_reuse = on;
    }

    /// Края: два луча вдали (8.11б).
    pub fn edge_far(&self) -> bool {
        self.space3d.edge_far > 0.0
    }

    /// 8.11б с другим порогом (метров; 0 — выключено), для подбора порога в тестах.
    pub fn set_edge_far_meters(&mut self, meters: f32) {
        self.space3d.edge_far = meters;
    }

    /// Нормаль всегда по всей сцене (7.18д5) — для сравнения с обычной.
    pub(crate) fn set_full_normal(&mut self, on: bool) {
        self.space3d.full_normal = on;
    }

    /// Кадр треугольниками без карт теней ламп (7.18е) — где они дают тень.
    pub(crate) fn set_no_shadow_maps(&mut self, on: bool) {
        self.space3d.no_shadow_maps = on;
    }

    /// Ближняя проба затенения в углах по формам и треугольниками (8.20г) — для сравнения.
    pub(crate) fn set_exact_near_ao(&mut self, on: bool) {
        self.space3d.exact_near_ao = on;
    }

    /// Картинка полигонов без образцов MSAA (7.18е2) — для сравнения.
    pub(crate) fn set_no_mesh_msaa(&mut self, on: bool) {
        self.space3d.no_mesh_msaa = on;
    }

    /// Кадр «3D» через картинку сцены, как до 7.20а, — для сравнения.
    pub(crate) fn set_no_direct(&mut self, on: bool) {
        self.space3d.no_direct = on;
    }

    /// Образцы картинки полигонов, которые видеокарта умеет (7.18е2).
    pub(crate) fn mesh_counts(&self) -> vk::SampleCountFlags {
        self.space3d.mesh_counts
    }

    /// Счётчики лучей 3D (7.18д2): включены ли и умеет ли видеокарта.
    pub fn space_counters(&self, ctx: &GpuContext) -> (bool, bool) {
        (self.space3d.space_counters_on, ctx.ray_counters)
    }

    /// Включает или выключает счётчики лучей 3D со следующего кадра. Конвейеры со
    /// счётчиками собираются при первом включении (короткая пауза); если не собрались,
    /// счётчики остаются выключенными.
    pub fn set_space_counters(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        on: bool,
    ) -> Result<(), GpuError> {
        if on && ctx.ray_counters && self.space3d.space_counted.is_none() {
            self.space3d.space_counted = Some(CountedPipelines::build(ctx, res, shaders)?);
        }
        self.space3d.space_counters_on = on && ctx.ray_counters;
        Ok(())
    }

    /// Конвейер освещения «3D»: `which` 0 — в «сцену», 1 — в картинку «цвет 3D», 2 —
    /// прямо в окно, 3 — «края 3D», 4 — «отражения 3D». Со сплошными материалами (0028),
    /// если они в кадре и собраны; иначе при тенях моделей через RT-ядра (`rt`) —
    /// с краем тени в полном разрешении (Тр.1в), если собран.
    pub(super) fn space_shade_for(&self, solid: bool, rt: bool, which: usize) -> vk::Pipeline {
        match (self.space3d.space_shade_solid, self.space3d.space_shade_rt) {
            (Some(set), _) if solid => set[which],
            (_, Some(set)) if rt && which < 3 => set[which],
            _ => [
                self.space3d.space_shade,
                self.space3d.space_shade_small,
                self.space3d.space_shade_present,
                self.space3d.space_edges,
                self.space3d.space_reflect,
            ][which],
        }
    }

    /// Конвейер прохода «детали 3D» (raymarch_parts.slang): есть, когда освещение берёт
    /// конвейеры со сплошными материалами (оно читает его ответ вместо поиска по сцене).
    pub(super) fn space_parts_for(&self, solid: bool) -> Option<vk::Pipeline> {
        self.space3d
            .space_shade_solid
            .filter(|_| solid)
            .map(|set| set[5])
            .filter(|p| *p != vk::Pipeline::null())
    }

    /// Собирает конвейеры освещения со сплошными материалами (0028), если в кадре
    /// `frame` такой материал есть, а конвейеров ещё нет. Сборка — короткая пауза при
    /// первой сцене с ними; не собрались — кадр рисуется без них, ошибка в журнале.
    pub(crate) fn ensure_solid_shade(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        frame: &FrameData,
    ) {
        self.ensure_rt_shade(ctx, res, shaders, frame);
        if !frame.space_solid
            || self.space3d.space_shade_solid.is_some()
            || self.space3d.space_shade_solid_failed
        {
            return;
        }
        let stencil = Some(self.vector2d.stencil_format);
        let wanted = [
            (self.scene_format, self.msaa, stencil),
            (SPACE_COLOR_FORMAT, Msaa::Off, None),
            (self.format, Msaa::Off, None),
        ];
        let mut made = Vec::with_capacity(5);
        for (format, msaa, stencil) in wanted {
            match build(
                ctx,
                res,
                shaders,
                "raymarch_shade_solid",
                format,
                msaa,
                stencil,
            ) {
                Ok(p) => made.push(p),
                Err(e) => {
                    tracing::error!("освещение со сплошными материалами не собралось: {e}");
                    // SAFETY: конвейеры только что созданы и нигде не используются.
                    for p in made {
                        unsafe { ctx.device.destroy_pipeline(p, None) };
                    }
                    self.space3d.space_shade_solid_failed = true;
                    return;
                }
            }
        }
        // Края и отражения (вычислительные шейдеры) — только если есть обычные.
        for (normal, name) in [
            (self.space3d.space_edges, "raymarch_edges_solid"),
            (self.space3d.space_reflect, "raymarch_reflect_solid"),
            // Детали точек пикселей (raymarch_parts.slang) — освещению без поиска по сцене.
            (self.space3d.space_march_compute, "raymarch_parts"),
        ] {
            if normal == vk::Pipeline::null() {
                made.push(vk::Pipeline::null());
                continue;
            }
            match crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute(name),
            ) {
                Ok(p) => made.push(p),
                Err(e) => {
                    tracing::error!("{name} не собрался: {e}");
                    // SAFETY: конвейеры только что созданы и нигде не используются;
                    // null допустим.
                    for p in made {
                        unsafe { ctx.device.destroy_pipeline(p, None) };
                    }
                    self.space3d.space_shade_solid_failed = true;
                    return;
                }
            }
        }
        self.space3d.space_shade_solid =
            Some([made[0], made[1], made[2], made[3], made[4], made[5]]);
    }

    /// Собирает конвейеры освещения с краем тени моделей в полном разрешении (Тр.1в),
    /// если тени моделей в кадре `frame` идут через RT-ядра, а конвейеров ещё нет. Не
    /// собрались — освещение обычное (край из половинного размера), ошибка в журнале.
    fn ensure_rt_shade(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        frame: &FrameData,
    ) {
        if frame.space_model_rays.is_none()
            || !ctx.ray_query
            || self.space3d.space_shade_rt.is_some()
            || self.space3d.space_shade_rt_failed
        {
            return;
        }
        let stencil = Some(self.vector2d.stencil_format);
        let wanted = [
            (self.scene_format, self.msaa, stencil),
            (SPACE_COLOR_FORMAT, Msaa::Off, None),
            (self.format, Msaa::Off, None),
        ];
        let mut made = Vec::with_capacity(3);
        for (format, msaa, stencil) in wanted {
            match build(
                ctx,
                res,
                shaders,
                "raymarch_shade_rt",
                format,
                msaa,
                stencil,
            ) {
                Ok(p) => made.push(p),
                Err(e) => {
                    tracing::error!("освещение с краем тени моделей не собралось: {e}");
                    // SAFETY: конвейеры только что созданы и нигде не используются.
                    for p in made {
                        unsafe { ctx.device.destroy_pipeline(p, None) };
                    }
                    self.space3d.space_shade_rt_failed = true;
                    return;
                }
            }
        }
        self.space3d.space_shade_rt = Some([made[0], made[1], made[2]]);
    }

    /// Убирает конвейеры освещения со сплошными материалами и с краем тени моделей: при
    /// следующем кадре с ними они соберутся заново (после смены шейдера, MSAA или
    /// формата). Вызывать, когда видеокарта их не использует.
    pub(super) fn drop_solid_shade(&mut self, ctx: &GpuContext) {
        if let Some(set) = self.space3d.space_shade_rt.take() {
            // SAFETY: условие функции; кадры с этими конвейерами дождались.
            for p in set {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
        }
        self.space3d.space_shade_rt_failed = false;
        if let Some(set) = self.space3d.space_shade_solid.take() {
            // SAFETY: условие функции; кадры с этими конвейерами дождались.
            for p in set {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
        }
        self.space3d.space_shade_solid_failed = false;
    }

    /// Буфер счётчиков лучей кадра `slot` и его копия для процессора: создаются при
    /// первой надобности. `None` — не вышло (кадр тогда не считает).
    pub(super) fn counter_buffers(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
    ) -> Option<(vk::DeviceAddress, vk::Buffer, vk::Buffer)> {
        let entry = self.space3d.space_counter_buffers.get_mut(slot)?;
        if entry.is_none() {
            let size = crate::counters::COUNTER_BYTES;
            let gpu = res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::GpuOnly,
                &format!("счётчики лучей 3D, кадр {slot}"),
            );
            let gpu = match gpu {
                Ok(id) => id,
                Err(e) => {
                    tracing::warn!("буфер счётчиков лучей 3D: {e}");
                    return None;
                }
            };
            match res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                &format!("счётчики лучей 3D для процессора, кадр {slot}"),
            ) {
                Ok(host) => *entry = Some((gpu, host)),
                Err(e) => {
                    res.destroy_buffer(gpu);
                    tracing::warn!("буфер счётчиков лучей 3D для процессора: {e}");
                    return None;
                }
            }
        }
        let (gpu, host) = (*entry)?;
        Some((
            res.buffer_address(gpu),
            res.buffer_raw(gpu)?,
            res.buffer_raw(host)?,
        ))
    }

    /// Счётчики лучей последнего законченного кадра ячейки `slot` (его забор дождались);
    /// `None` — тот кадр не считал.
    pub(crate) fn ray_counts(
        &self,
        res: &GpuResources,
        slot: usize,
    ) -> Option<(
        [crate::counters::RayCounts; crate::counters::RAY_PASSES],
        crate::counters::EdgeCounts,
    )> {
        if !self
            .space3d
            .space_counted_slots
            .get(slot)
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let (_, host) = (*self.space3d.space_counter_buffers.get(slot)?)?;
        let bytes = res.read_buffer(host, crate::counters::COUNTER_BYTES as usize)?;
        Some(crate::counters::sum_bytes(&bytes))
    }

    /// Разрешение сцены «3D» (7.14).
    pub fn space_scale(&self) -> SpaceScale {
        self.space3d.space_scale
    }

    /// Меняет разрешение сцены «3D» со следующего кадра.
    pub fn set_space_scale(&mut self, scale: SpaceScale) {
        self.space3d.space_scale = scale;
    }

    /// Отсев по взгляду в последнем кадре сцены «3D»: сколько объектов осталось из
    /// скольких (`None` — выключен, `view_culling: false`).
    pub fn space_in_view(&self) -> Option<reyvec_space_draw::view3d::ViewCullStats> {
        self.space3d
            .space_view_culled
            .then_some(self.space3d.space_view)
    }

    /// Сетка отсева последнего кадра сцены «3D»: клетка, размеры, длины списков
    /// (`None` — сетки не было).
    pub fn space_grid(&self) -> Option<crate::space::GridStats> {
        self.space3d.space_grid
    }

    /// Лучи сцены «3D» вычислительным шейдером (опыт 7.6м): попросил ли файл
    /// (нет `compute: false`) и шли ли так лучи последнего кадра.
    pub fn space_compute(&self) -> (bool, bool) {
        (
            self.space3d.look.compute,
            self.space3d.space_compute_running,
        )
    }
}

/// Правило «авто» (Тр.4б): форма с `draw: Auto`, чья сетка теряет детали (большая форма с
/// клеткой крупнее обычной, тонкие части проходят между узлами —
/// [`reyvec_sdf::shape_mesh::loses_detail`]), остаётся лучам: её сетка выбрасывается, а
/// ненужные разные сетки убираются из списка. Ответ — сколько форм ушло к лучам. По
/// скорости сетка на 5080 выигрывает почти везде (замер Тр.0), поэтому остальное «авто»
/// рисуют треугольники.
pub(crate) fn auto_to_rays(
    meshes: &mut reyvec_sdf::shape_mesh::SceneMeshes,
    shapes: &[reyvec_sdf::shape3d::Shape3],
    auto: &[bool],
    settings: &reyvec_sdf::shape_mesh::MeshSettings,
) -> usize {
    use reyvec_sdf::shape_mesh::{loses_detail, split_rigid};
    let mut verdict: std::collections::HashMap<usize, bool> = Default::default();
    let mut dropped = 0;
    for (i, slot) in meshes.instances.iter_mut().enumerate() {
        let Some(instance) = slot else { continue };
        if !auto.get(i).copied().unwrap_or(false) || instance.mesh.cell <= settings.max_cell * 1.01
        {
            continue;
        }
        let lose = *verdict.entry(instance.index).or_insert_with(|| {
            shapes.get(i).is_some_and(|shape| {
                reyvec_sdf::shape3d::compile(&split_rigid(shape).1)
                    .is_ok_and(|program| loses_detail(&program, settings))
            })
        });
        if lose {
            *slot = None;
            dropped += 1;
        }
    }
    if dropped > 0 {
        // Номера оставшихся разных сеток — подряд.
        let mut renumber = vec![None; meshes.meshes.len()];
        let mut kept = Vec::new();
        for instance in meshes.instances.iter_mut().flatten() {
            let new = *renumber[instance.index].get_or_insert_with(|| {
                kept.push(meshes.meshes[instance.index].clone());
                kept.len() - 1
            });
            instance.index = new;
        }
        meshes.triangles = kept.iter().map(|m| m.triangle_count()).sum();
        meshes.unique = kept.len();
        meshes.meshes = kept;
    }
    dropped
}

/// Какие формы остаются лучам в режиме «треугольники» (Тр.4): меняющиеся во времени
/// всегда, а с `by_object` — ещё те, чей предмет просит лучи (`draw: Rays`). `Auto`
/// пока рисуют треугольники.
pub(crate) fn rays_mask(rays_only: &[bool], wishes: &[Option<bool>], by_object: bool) -> Vec<bool> {
    rays_only
        .iter()
        .enumerate()
        .map(|(i, &only)| only || (by_object && wishes.get(i) == Some(&Some(false))))
        .collect()
}

#[cfg(test)]
mod rays_mask_tests {
    use super::rays_mask;

    /// «По предметам» слушает `draw: Rays`, без него лучам — только меняющиеся формы.
    #[test]
    fn rays_mask_follows_objects_only_by_object() {
        let only = [true, false, false, false];
        let wishes = [None, Some(false), Some(true), None];
        assert_eq!(rays_mask(&only, &wishes, true), [true, true, false, false]);
        assert_eq!(
            rays_mask(&only, &wishes, false),
            [true, false, false, false]
        );
    }
}
