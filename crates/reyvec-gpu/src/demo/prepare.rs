//! Подготовка кадра: данные сцены к кадру (фигуры, спрайты, кадр «3D», загрузки на видеокарту).
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Обновляет сцену перед записью кадра. Каждые 2 секунды загружает новую шахматку
    /// (другой размер клеток), а старую отдаёт в очередь отложенного удаления: так в
    /// песочнице всё время работают загрузка текстур и безопасное удаление.
    ///
    /// Только в сцене `Gpu`, где шахматку видно: загрузка ждёт, пока видеокарта дорисует
    /// прошлый кадр, и в больших сценах давала рывок раз в 2 с (Bistro: кадр 12 → 25 мс).
    /// При возврате в сцену `Gpu` нужная шахматка грузится в первом же кадре.
    pub fn update(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        time: f32,
        scene: DemoScene,
    ) -> Result<(), GpuError> {
        if scene != DemoScene::Gpu {
            return Ok(());
        }
        let phase = (time / 2.0) as u32 % CHECKER_CELLS.len() as u32;
        if phase == self.basic.checker_phase {
            return Ok(());
        }
        let cell = CHECKER_CELLS[phase as usize];
        let new =
            res.create_texture_rgba8(ctx, 128, 128, &checker_pixels(128, cell), true, "шахматка")?;
        res.destroy_texture(self.basic.checker);
        self.basic.checker = new;
        self.basic.checker_phase = phase;
        Ok(())
    }

    /// Спрайты сцены в момент `time` (секунды). `shader_error`: обвести окно красной рамкой.
    /// В векторной сцене спрайты нужны только для рамки.
    pub fn sprites_at(
        &self,
        scene: DemoScene,
        time: f32,
        aspect: f32,
        shader_error: bool,
    ) -> Vec<Sprite> {
        let mut out = Vec::with_capacity(6 + ORBITERS);
        if scene == DemoScene::Gpu {
            self.stage2_sprites(time, &mut out);
        }
        if shader_error {
            error_frame(aspect, self.basic.white, &mut out);
        }
        out
    }

    pub(super) fn stage2_sprites(&self, time: f32, out: &mut Vec<Sprite>) {
        out.push(Sprite {
            pos: [-1.15, 0.0],
            size: [0.7, 0.7],
            tint: [1.0, 1.0, 1.0, 1.0],
            rotation: -time * 0.3,
            texture: self.basic.checker.index(),
            sampler: SamplerKind::Nearest as u32,
            pad: 0,
        });
        let pulse = 0.85 + 0.15 * (time * 2.0).sin();
        out.push(Sprite {
            pos: [1.15, 0.0],
            size: [0.7 * pulse, 0.7 * pulse],
            tint: [1.0, 0.75, 0.2, 1.0],
            rotation: 0.0,
            texture: self.basic.disk.index(),
            sampler: SamplerKind::Linear as u32,
            pad: 0,
        });
        for i in 0..ORBITERS {
            let a = time * 0.8 + i as f32 * std::f32::consts::TAU / ORBITERS as f32;
            let hue = i as f32 / ORBITERS as f32;
            let [r, g, b] = hue_to_rgb(hue);
            out.push(Sprite {
                pos: [a.cos() * 0.8, a.sin() * 0.8],
                size: [0.12, 0.12],
                tint: [r, g, b, 0.9],
                rotation: 0.0,
                texture: self.basic.disk.index(),
                sampler: SamplerKind::Linear as u32,
                pad: 0,
            });
        }
    }

    /// Список векторных фигур кадра сцены `scene` в момент `time`.
    pub(super) fn scene_items(
        &mut self,
        scene: DemoScene,
        time: f32,
        aspect: f32,
    ) -> Vec<reyvec_vector::SceneItem> {
        match scene {
            DemoScene::Morph => self
                .vector2d
                .vector_demo
                .morph_instances(time)
                .into_iter()
                .map(Into::into)
                .collect(),
            DemoScene::Layers => self.vector2d.vector_demo.layer_items(time),
            DemoScene::Masks => self.vector2d.vector_demo.mask_items(time),
            DemoScene::Svg => self.vector2d.vector_demo.svg_items(aspect),
            DemoScene::Motif => self.vector2d.vector_demo.motif_items(time, aspect),
            DemoScene::Stream => self.vector2d.vector_demo.stream_items(time, aspect),
            DemoScene::Text => self.vector2d.vector_demo.text_items(time, aspect),
            DemoScene::Light | DemoScene::Lamps | DemoScene::Blobs => {
                self.vector2d.vector_demo.light_items(time)
            }
            DemoScene::Lab => self.vector2d.vector_demo.lab.items(time),
            DemoScene::File => {
                let mut items = self.scene.items.clone();
                items.extend(self.loading.picture_items());
                items
            }
            DemoScene::Stress | DemoScene::StressMorph => self
                .vector2d
                .vector_demo
                .stress_instances(time, aspect, scene == DemoScene::StressMorph)
                .into_iter()
                .map(Into::into)
                .collect(),
            _ => self
                .vector2d
                .vector_demo
                .instances(time)
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }

    /// Строит уровни детализации, которых не хватило последнему кадру, пока не потрачено
    /// `budget_ms` (хотя бы один). Построенные уровни загрузит следующий кадр; до тех пор
    /// фигура рисуется ближайшим готовым уровнем.
    pub(super) fn build_details(&mut self, budget_ms: f64) {
        let requests = self.vector2d.vector.detail_requests().to_vec();
        if requests.is_empty()
            || self
                .loading
                .submit_details(&self.vector2d.vector_demo.library, &requests)
        {
            return;
        }
        let _zone = crate::cpu_zone!("уровни детализации");
        let started = std::time::Instant::now();
        for (id, level) in requests {
            if let Err(e) = self.vector2d.vector_demo.library.build_detail(id, level) {
                tracing::warn!("уровень детализации {level} фигуры {}: {e}", id.0);
            }
            if started.elapsed().as_secs_f64() * 1000.0 > budget_ms {
                break;
            }
        }
    }

    /// Для картинок тестов: строит и загружает все уровни детализации, нужные кадру
    /// сцены `scene` в момент `time`, до первого кадра (в окне они строятся по ходу).
    pub fn settle_details(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        extent: vk::Extent2D,
        time: f32,
        scene: DemoScene,
        world: crate::WorldFeed,
    ) -> Result<(), GpuError> {
        let aspect = extent.width as f32 / extent.height.max(1) as f32;
        if scene == DemoScene::File
            && world.playing
            && let Some(flat) = world.scene
        {
            // По сценарию: детали нужны там, где герой будет в момент кадра.
            self.take_flat(flat, world.steps, true);
            self.follow_player(time, aspect);
        }
        let items = self.scene_items(scene, time, aspect);
        self.vector2d
            .vector
            .upload(ctx, res, &self.vector2d.vector_demo.library)?;
        let requests =
            self.vector2d
                .vector
                .plan_details(&items, extent, self.vector2d.camera.view());
        for (id, level) in requests {
            if let Err(e) = self.vector2d.vector_demo.library.build_detail(id, level) {
                tracing::warn!("уровень детализации {level} фигуры {}: {e}", id.0);
            }
        }
        self.vector2d
            .vector
            .upload(ctx, res, &self.vector2d.vector_demo.library)
    }

    /// Картина или уровни детализации ещё грузятся в фоне (кадр нужен, чтобы забирать
    /// готовое). Мир сцены грузит игра: её [`crate::WorldFeed::loading`].
    pub fn loading_busy(&self) -> bool {
        self.loading.busy()
    }

    /// Что кадру сцены `scene` в момент `time` нужно от игры (шаг Д.7г): хозяин берёт
    /// это у игры ([`crate::GamePort::world`]) и отдаёт в [`Self::prepare`].
    pub fn world_ask(&mut self, scene: DemoScene, time: f32) -> crate::WorldAsk {
        // Мир с объёмом (С.4): в кадре и лист, и объём — шагают оба.
        let world = self.world_sheet(scene).is_some();
        let level = scene == DemoScene::File && self.level25d.level_view && !world;
        crate::WorldAsk {
            time,
            poll: self.loading.is_background(),
            flat: scene == DemoScene::File || world,
            // Пока копит эталон 3D, сцена стоит (то же время берёт и кадр).
            space_time: ((scene == DemoScene::Space && !level) || world)
                .then(|| self.space3d.path_ref.time(time)),
            freeze_if_idle: false,
        }
    }

    /// Набор фигур: в него игра кладёт формы мира, когда грузит файл или шагает.
    pub fn shapes_mut(&mut self) -> &mut reyvec_vector::ShapeLibrary {
        &mut self.vector2d.vector_demo.library
    }

    /// Готовит данные кадра: пишет спрайты в буфер `slot` (номер кадра в работе).
    /// Буфер `slot` видеокарта в этот момент читать не должна.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
        time: f32,
        shader_error: bool,
        scene: DemoScene,
        world: crate::WorldFeed,
    ) -> FrameData {
        let aspect = extent.width as f32 / extent.height.max(1) as f32;
        // Буфер кусков прошлого кадра уже отдан на удаление.
        self.level25d.level_patch = None;
        // Новый мир уже принят до кадра (`accept_world`); здесь — шаги и места тел.
        self.accept_world(world.accepted, world.last_load);
        let crate::WorldFeed {
            scene: flat,
            steps,
            playing,
            space: mut space_motion,
            ..
        } = world;
        if self.loading.is_background() {
            let _zone = crate::cpu_zone!("готовое из загрузки");
            self.poll_loading();
        }
        // Мир с объёмом (С.4): лист рисуется в кадре объёма.
        let world_sheet = self.world_sheet(scene).cloned();
        if (scene == DemoScene::File || world_sheet.is_some())
            && let Some(flat) = flat
        {
            self.take_flat(flat, steps, playing);
        }
        if scene == DemoScene::File {
            self.follow_player(time, aspect);
        }
        // Камера мира в сцене «из файла» — у листа; в сцене «3D» — своя, облётом.
        let world_view = scene == DemoScene::File && world_sheet.is_some();
        // 2.5D-вид (7.9): мир уровня обновлён как обычно, а рисуется он объёмом — дальше
        // кадр готовится как кадр сцены «3D». Мир с объёмом рисуется так же.
        let level = scene == DemoScene::File && self.level25d.level_view && world_sheet.is_none();
        let scene = if level || world_sheet.is_some() {
            DemoScene::Space
        } else {
            scene
        };
        self.prepare_particles(res, slot, time, scene, aspect);
        // Загрузки прошлого кадра уже выполнены, а их временные буферы могут быть удалены
        // или переписаны: без своей загрузки в этом кадре проход «загрузка фигур» пуст.
        // Иначе кадр «3D» после кадра 2D повторял копирование из удалённого буфера
        // (ERROR_DEVICE_LOST в редакторе при переходе между уровнем 3D и сценой 2D).
        self.uploads = Uploads::default();
        let vector = match scene {
            DemoScene::Gpu | DemoScene::Space => {
                self.vector2d.vector_items = 0;
                None
            }
            _ => {
                let _zone = crate::cpu_zone!("векторные фигуры");
                let started = std::time::Instant::now();
                let items = self.scene_items(scene, time, aspect);
                let built = std::time::Instant::now();
                // Фигуры, добавленные с прошлого кадра, едут на видеокарту в этом же
                // кадре (копирование в начале кадра, без ожидания).
                self.uploads = match self.vector2d.vector.stream(
                    ctx,
                    res,
                    slot,
                    &self.vector2d.vector_demo.library,
                ) {
                    Ok(u) => u,
                    Err(e) => {
                        tracing::error!("загрузка новых векторных фигур: {e}");
                        Uploads::default()
                    }
                };
                if !self.uploads.is_empty() {
                    tracing::debug!(
                        "внутри кадра загружено фигур: {} ({} КБ), всего на видеокарте {}",
                        self.uploads.shapes,
                        self.uploads.bytes / 1024,
                        self.vector2d.vector.uploaded_shapes()
                    );
                }
                // Листы кадров героев (Дм.1в): новые едут на видеокарту.
                let images = if scene == DemoScene::File {
                    &self.scene.images[..]
                } else {
                    &[]
                };
                self.vector2d.vector.upload_images(ctx, res, images);
                let data = self.vector2d.vector.prepare(
                    res,
                    slot,
                    &items,
                    extent,
                    self.vector2d.camera.view(),
                );
                self.build_details(DETAIL_BUDGET_MS);
                let scene_ms = (built - started).as_secs_f64() * 1000.0;
                let engine_ms = built.elapsed().as_secs_f64() * 1000.0;
                // Сглаживание: число на панели не прыгает от кадра к кадру.
                let smooth = |old: f64, new: f64| {
                    if self.vector2d.vector_items == 0 {
                        new
                    } else {
                        old * 0.9 + new * 0.1
                    }
                };
                self.vector2d.vector_cpu.scene_ms =
                    smooth(self.vector2d.vector_cpu.scene_ms, scene_ms);
                self.vector2d.vector_cpu.engine_ms =
                    smooth(self.vector2d.vector_cpu.engine_ms, engine_ms);
                self.vector2d.vector_items = items.len();
                self.vector2d.vector_drawn = self.vector2d.vector.drawn() as usize;
                data
            }
        };
        let sprites = self.sprites_at(scene, time, aspect, shader_error);
        let count = sprites.len().min(MAX_SPRITES);
        let bytes: Vec<u8> = sprites[..count].iter().flat_map(|s| s.to_bytes()).collect();
        let buffer = self.basic.instance_buffers[slot];
        res.write_buffer(buffer, 0, &bytes);
        let lights = match scene {
            DemoScene::Lamps => crate::lights::demo_lights(time),
            DemoScene::Blobs => crate::blobs::demo_lights(time),
            DemoScene::Lab => crate::lab::lights(time),
            DemoScene::File => self.scene.lights.iter().map(Into::into).collect(),
            _ => Vec::new(),
        };
        // Отсечение (5.5в): в кадр только свет и объекты, которые что-то меняют на экране.
        let view = crate::cull::ViewRect::new(
            [
                self.vector2d.camera.center.x as f32,
                self.vector2d.camera.center.y as f32,
            ],
            self.vector2d.camera.zoom as f32,
            aspect,
        );
        let mut cull = crate::cull::CullStats::default();
        let lights = crate::cull::lights(lights, &view, &mut cull);
        let light_count = lights.len().min(MAX_LIGHTS);
        let light_bytes: Vec<u8> = lights[..light_count]
            .iter()
            .flat_map(|l| l.to_bytes())
            .collect();
        let light_buffer = self.light2d.light_buffers[slot];
        res.write_buffer(light_buffer, 0, &light_bytes);
        let objects = match scene {
            DemoScene::Blobs => crate::blobs::demo_objects(time),
            DemoScene::Lab => crate::lab::objects(time),
            DemoScene::File => self.scene.objects.iter().map(Into::into).collect(),
            _ => Vec::new(),
        };
        let objects = crate::cull::objects(objects, &view, &mut cull);
        self.cull = cull;
        let (object_bytes, blob_bytes, object_count) = crate::blobs::pack(&objects);
        let (object_buffer, blob_buffer) =
            (self.light2d.object_buffers[slot], self.blob_buffers[slot]);
        res.write_buffer(object_buffer, 0, &object_bytes);
        res.write_buffer(blob_buffer, 0, &blob_bytes);
        let space_buffer = self.space3d.space_buffers[slot];
        let mut space_vertices = 0;
        let mut space_textured = false;
        let mut space_solid = false;
        let mut space_reflect = false;
        let mut space_rough = false;
        let mut space_path = None;
        let mut space_shadow_maps = 0;
        let mut space_counters = None;
        let mut space_ray = None;
        let mut space_model_rays = None;
        let mut space_sun = None;
        let mut space_fx = None;
        let mut space_reuse = None;
        let mut space_clusters = None;
        let space_bench = if scene == DemoScene::Space {
            self.space3d.tensor_bench.prepare(ctx, res)
        } else {
            None
        };
        let space_compute = (level || self.space3d.space.compute)
            && self.space3d.space_march_compute != vk::Pipeline::null();
        if scene == DemoScene::Space {
            self.space3d.space_compute_running = space_compute;
        }
        // Со сглаживанием по картинке (8.12а) лучей краёв нет.
        let mut space_edges = if scene == DemoScene::Space
            && self.space3d.space_smooth
            && !self.post_aa_on()
            && self.space3d.space_edges != vk::Pipeline::null()
        {
            self.edge_list(
                ctx,
                res,
                slot,
                self.space3d.space_scale.apply(extent),
                false,
            )
        } else {
            None
        };
        let mut space_field = None;
        // Тряска камеры 3D из скрипта (С.6в): как у листа — прошлый сдвиг снять, новый
        // прибавить, чтобы камера не уплывала.
        let shake = space_motion.as_ref().map_or(0.0, |m| m.shake);
        self.space3d.space_camera.eye -= self.space3d.shake_offset;
        self.space3d.shake_offset = if scene == DemoScene::Space && shake > 0.0 {
            let c = &self.space3d.space_camera;
            (c.right() * (time * 71.0).sin() + c.up() * (time * 53.0 + 1.3).cos()) * shake
        } else {
            glam::Vec3::ZERO
        };
        self.space3d.space_camera.eye += self.space3d.shake_offset;
        let mut space_camera = self.space3d.space_camera;
        if scene == DemoScene::Space {
            // Счётчики для панели (7.18б): число краёв — из прошлого кадра этой ячейки
            // (он закончен: его забор дождались перед подготовкой), времена — отсюда.
            let edge_pixels = space_edges.and_then(|_| self.edge_pixels(res, slot));
            let edge_unreliable = space_edges.and_then(|_| self.edge_unreliable(res, slot));
            let edge_pairs = space_edges.and_then(|_| self.edge_pairs(res, slot));
            let (rays, edge_kinds) = match self.ray_counts(res, slot) {
                Some((rays, edges)) => (Some(rays), space_edges.map(|_| edges)),
                None => (None, None),
            };
            let started = std::time::Instant::now();
            let mut baked_inline = std::time::Duration::ZERO;
            // Какие формы объёма убраны из кадра: спрятанное скриптом (С.6).
            let mut space_gone: Vec<bool> = Vec::new();
            // Где предметы, за которыми едут эффекты (Эф.3б), и спрятан ли такой предмет.
            let mut fx_poses: Vec<Option<(glam::Vec3, glam::Mat3)>> = Vec::new();
            let mut fx_hidden: Vec<bool> = Vec::new();
            let (mut frame, level_materials) = if level {
                let _zone = crate::cpu_zone!("уровень в объёме");
                let center = [self.vector2d.camera.center.x, self.vector2d.camera.center.y];
                space_camera = crate::level3d::camera(
                    center,
                    self.vector2d.camera.zoom,
                    self.level25d.level_orbit,
                );
                #[cfg(test)]
                if let Some(edit) = self.level25d.level_edit {
                    edit(std::sync::Arc::make_mut(&mut self.scene));
                }
                self.space3d.space_time = None;
                self.level25d.level.set_world(None);
                let (made, inline) = self.level_frame(ctx, res);
                baked_inline = inline;
                let mut frame = made.frame;
                frame.lamps =
                    crate::level3d::lamps(&self.scene, [center[0] as f32, center[1] as f32]);
                (frame, Some(made.materials))
            } else {
                // Кирпичи поля (8.15) — до сборки кадра: их программы берут номера картинок.
                self.sync_space_bricks(ctx, res);
                self.poll_space_meshes();
                self.sync_shape_buffer(ctx, res);
                self.space3d.space.plane_shadows = self.space3d.space_plane_shadows;
                self.space3d.space.models_per_frame = self.space3d.space_models_per_frame;
                // Пока копит эталон 3D, сцена стоит: иначе сумма сбрасывалась бы каждый кадр.
                let time = self.space3d.path_ref.time(time);
                self.space3d.space_time = Some(time);
                let c = &self.space3d.space_camera;
                self.space3d.space.set_view(c.eye);
                self.space3d.space.set_hand(reyvec_space::Hand {
                    eye: c.eye,
                    turn: glam::Mat3::from_cols(c.right(), c.up(), -c.forward()),
                    lift: self.space3d.space_hand[0],
                    face: self.space3d.space_hand[1],
                    aspect: extent.width as f32 / extent.height.max(1) as f32,
                });
                // Физика шагает в своём потоке (10.2) по времени сцены: стоп-кадр и
                // замедление — тоже. Здесь только места между двумя шагами.
                let frame = match space_motion.take() {
                    Some(game) => {
                        // Правки земли из скриптов (10.17): поток уже перестроил свою
                        // физику, рисование повторяет их у себя.
                        for edit in &game.terrain_edits {
                            self.space3d.space.edit_terrain(edit);
                        }
                        // Правки сеток блоков (Кб.8): поток уже перестроил свои твёрдые
                        // тела, рисование раскладывает детали у себя так же.
                        for edit in &game.block_edits {
                            if let Err(e) = self.space3d.space.edit_blocks(edit) {
                                tracing::warn!("Блоки не перестроились: {e}");
                            }
                        }
                        // Следы из скриптов (Мт.8/9): дырки и пятна на предметах.
                        for m in &game.marks {
                            if let Err(e) = self.space3d.space.mark(m, time, &game.places) {
                                tracing::warn!("Скрипт 3D: {e}");
                            }
                        }
                        // Модели, которые ведёт мир (Жн.25: герой-модель).
                        self.space3d.space.set_mesh_places(&game.meshes);
                        let mut frame = self.space3d.space.frame_with(time, &game.places);
                        if !self.space3d.space.effects.is_empty() {
                            fx_poses = self.space3d.space.effect_poses(time, &game.places);
                            fx_hidden = self
                                .space3d
                                .space
                                .effects
                                .iter()
                                .map(|e| e.object.is_some_and(|o| game.hidden.contains(&o)))
                                .collect();
                        }
                        // Спрятанное скриптом (С.6) в кадр не идёт.
                        space_gone = frame.remove_objects(&game.hidden);
                        // Свет ламп дальних частей уровня (Ур.13б) — тоже.
                        frame.remove_lamps(&game.hidden_lamps);
                        // Текущая вода (10.20): последняя карта верха воды от потока.
                        frame.flow = game.flow;
                        frame
                    }
                    None => {
                        if !self.space3d.space.effects.is_empty() {
                            fx_poses = self.space3d.space.effect_poses(time, &[]);
                        }
                        let mut frame = self.space3d.space.frame(time);
                        // Без логики игры копии состояний (Сс.4) не видны.
                        space_gone = frame.remove_objects(&self.space3d.space.start_hidden());
                        frame
                    }
                };
                self.space3d.space_marks = if self.space3d.space_marks_on && !world_view {
                    let _zone = crate::cpu_zone!("значки над моделями");
                    let aspect = extent.width as f32 / extent.height.max(1) as f32;
                    self.space3d.space_mark_turn = self.space3d.space_mark_turn.wrapping_add(1);
                    space_marks(
                        &self.space3d.space,
                        &frame,
                        &self.space3d.space_camera,
                        time,
                        aspect,
                        (&self.space3d.space_marks, self.space3d.space_mark_turn),
                        self.space3d.space_marks_prefix,
                    )
                } else {
                    Vec::new()
                };
                (frame, None)
            };
            if level {
                self.space3d.field_shapes = (0, 0);
            } else {
                self.swap_extrudes(ctx, res, &mut frame);
            }
            // Режим «треугольники» (8.20б): формы с сетками глаз не видит, их места —
            // для прохода «полигоны 3D».
            let mut shape_places = Vec::new();
            let gone_count = space_gone.iter().filter(|&&g| g).count();
            if !level
                && self.triangles_on()
                && let Some(meshes) = self.space3d.space_meshes.as_ref()
                && meshes.instances.len() == frame.shapes.len() + gone_count
            {
                // Сетки спрятанных скриптом предметов (С.6) не рисуются тоже.
                let instances: Vec<_> = meshes
                    .instances
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !space_gone.get(*i).copied().unwrap_or(false))
                    .map(|(_, instance)| instance)
                    .collect();
                let hide: Vec<bool> = instances.iter().map(|i| i.is_some()).collect();
                for (shape, instance) in frame.shapes.iter().zip(instances) {
                    if let Some(instance) = instance {
                        let (place, _) = reyvec_sdf::shape_mesh::split_rigid(shape);
                        shape_places.push((instance.index, place));
                    }
                }
                frame.hide_from_eye(&hide);
            }
            // Тени моделей картами (Тр.1): в сцене только из моделей файлов (и бесконечных
            // плоскостей, которые ничего не заслоняют) солнце и лампы берут тени из карт по
            // треугольникам моделей, а не лучами по их кирпичам. Формы SDF в картах не
            // видны, поэтому с ними — как раньше. Шарики ламп (идут последними) светятся
            // и тени не бросают: они не в счёт.
            let bulbs = self.space3d.space.bulb_shapes().iter().flatten().count();
            let solid = frame.shapes.len().saturating_sub(bulbs);
            let model_maps = self.space3d.model_shadow_maps
                && !level
                && shape_places.is_empty()
                && !frame.models.is_empty()
                && frame.shapes[..solid].iter().all(|s| s.bounds().is_none());
            // Тени моделей по треугольникам через RT-ядра (Тр.1б): кирпичи-заменители
            // моделей не нужны, тени даёт дерево треугольников (строится ниже, у буфера
            // моделей; пока его нет, нет и самих моделей в кадре). Модели, собранные в кадре
            // (`meshes`), и тени крон в дереве не лежат: их заменители остаются.
            let model_rays_on = self.space3d.model_rt_shadows
                && !level
                && self.space3d.space_shadow_rt != vk::Pipeline::null()
                && !frame.models.is_empty()
                && frame.proxy_on_gpu.len() == frame.proxies.len();
            if model_rays_on {
                let shapes = frame.shapes.len();
                let with_still = frame.still.len() == shapes + frame.proxies.len();
                let on_gpu = std::mem::take(&mut frame.proxy_on_gpu);
                let mut k = 0;
                frame.proxies.retain(|_| {
                    k += 1;
                    !on_gpu[k - 1]
                });
                if with_still {
                    let mut k = 0;
                    frame.still.retain(|_| {
                        k += 1;
                        k <= shapes || !on_gpu[k - 1 - shapes]
                    });
                }
            }
            // Лист мира с объёмом (С.4) — в кадр объёма, после замен объёма (выдавливания,
            // сетки «треугольников»): кадр листа собирается как у 2.5D-вида, без своей
            // стены и земли, и ставится на место листа. Его материалы — после материалов
            // объёма.
            let mut world_materials = None;
            if let Some(sheet) = &world_sheet {
                let _zone = crate::cpu_zone!("лист в объёме");
                let center = [self.vector2d.camera.center.x, self.vector2d.camera.center.y];
                #[cfg(test)]
                if let Some(edit) = self.level25d.level_edit {
                    edit(std::sync::Arc::make_mut(&mut self.scene));
                }
                self.level25d
                    .level
                    .set_world(Some(&self.space3d.space.materials));
                let (made, inline) = self.level_frame(ctx, res);
                baked_inline = inline;
                let lamps =
                    crate::level3d::lamps(&self.scene, [center[0] as f32, center[1] as f32]);
                crate::level3d::merge_sheet(&mut frame, made.frame, lamps, sheet);
                world_materials = Some(made.materials);
                if world_view {
                    space_camera = self.world_camera(sheet);
                }
            }
            let world = world_sheet.is_some();
            // Кэш солнца (опыт Р2) — по всему неподвижному, до отсева по взгляду. В режиме
            // «треугольники» у солнца свои карты.
            if !level
                && shape_places.is_empty()
                && !model_maps
                && self.space3d.space_sun_bake != vk::Pipeline::null()
            {
                space_sun = self.space3d.sun_cache.prepare(
                    ctx,
                    res,
                    &frame,
                    world_materials
                        .as_deref()
                        .unwrap_or(&self.space3d.space.materials),
                );
            }
            // Тени из прошлого кадра (опыт Р3): неподвижное сверяется до отсева.
            // Опыты эталона и теней из прошлого кадра — без листа: он движется весь.
            let path_on = self.space3d.path_ref.enabled && !level && !world;
            let reuse_on = self.space3d.shadow_reuse.enabled
                && !level
                && !world
                && shape_places.is_empty()
                && !model_maps
                && !path_on;
            let reuse_still = reuse_on && self.space3d.shadow_reuse.same_still(&frame);
            if !reuse_on {
                self.space3d.shadow_reuse.forget(res);
            }
            let built = std::time::Instant::now();
            let frame_counts = FrameCounts {
                shapes: frame.shapes.len() + frame.glows.len(),
                proxies: frame.proxies.len(),
                mesh_parts: frame.meshes.len(),
                triangles: frame.meshes.iter().map(|m| m.triangles.len()).sum(),
            };
            // Поле расстояний — только у сцены «3D»: у уровня почти всё движется вместе
            // с камерой и героем, пересчёт стоил бы дороже, чем экономит (7.12).
            // У мира с листом поля тоже нет: лист в нём — формы, которые движутся с
            // героем, а поле, не знающее о них, пропускало бы их лучом.
            if level || world {
                self.space3d.space_field.skip();
            } else if self.space3d.space_field_bake != vk::Pipeline::null() {
                // Поле — по всем предметам, до отсева по взгляду.
                // Выключенному полю (7.12) формы не нужны: раньше они всё равно собирались
                // каждый кадр (в городе — 2–3 мс процессора впустую).
                let programs = if self.space3d.space_field.enabled {
                    let materials = world_materials
                        .as_deref()
                        .unwrap_or(&self.space3d.space.materials);
                    crate::space::field_programs(&frame, materials)
                } else {
                    Vec::new()
                };
                space_field =
                    self.space3d
                        .space_field
                        .prepare(ctx, res, slot, space_camera.eye, programs);
            }
            // Соотношение сторон — картинки лучей 3D, а не окна: при уменьшенном
            // разрешении 3D с нечётным размером окна (div_ceil) они чуть расходятся, и
            // образцы картинки полигонов сдвинулись бы от лучей края к бокам экрана (7.18е2).
            let ray_extent = self.space3d.space_scale.apply(extent);
            let ray_aspect = ray_extent.width as f32 / ray_extent.height.max(1) as f32;
            let view_proj = space_camera.view_proj(ray_aspect);
            let materials = world_materials
                .as_deref()
                .or(level_materials.as_deref())
                .unwrap_or(&self.space3d.space.materials);
            // Материалы с вырезом по прозрачности (Мк.1): их части кусочки не отсеивают
            // «спиной к камере».
            let cut_materials: Vec<bool> = materials.iter().map(|m| m.maps.cutout > 0.0).collect();
            // Стекло (Мк.3) рисует свой проход после освещения.
            let glass_materials: Vec<bool> =
                materials.iter().map(|m| m.maps.glass.is_some()).collect();
            // Большой мир (в прошлом кадре у сетки отсева была мелкая сетка, 8.10б) по
            // взгляду не отсеивается: сетке всё равно, сколько предметов за кадром, а
            // готовое с прошлого кадра (программы форм, списки клеток) годится, только
            // пока набор предметов тот же. С отсевом каждый поворот камеры пересобирал
            // сетку города — 6–12 мс процессора вместо 2.
            let big_world = !level && self.space3d.space_grid.is_some_and(|g| g.fine.is_some());
            self.space3d.space_view_culled =
                level || !(self.space3d.space.view_culling_off || big_world);
            if self.space3d.space_view_culled {
                // У уровня солнца нет: его заслонки не держим, иначе в кадр комнаты
                // тянулся бы коридор (разбор 2026-11-07).
                // Без прохода отражений зеркал нет: блеск материалов отсеву не важен.
                let mirrors: &[_] = if self.space3d.reflections {
                    materials
                } else {
                    &[]
                };
                self.space3d.space_view =
                    reyvec_space::view3d::cull_frame(&mut frame, view_proj, !level, mirrors);
            }
            space_reflect = self.space3d.reflections
                && self.space3d.space_reflect != vk::Pipeline::null()
                && materials.iter().any(|m| m.shine > 0.0);
            space_rough = space_reflect
                && self.space3d.glossy
                && self.space3d.space_reflect_blur != vk::Pipeline::null()
                && materials.iter().any(|m| m.shine > 0.0 && m.rough > 0.0);
            let culling = level || !self.space3d.space.culling_off;
            self.space3d.space_culled = culling;
            let mut packed = crate::space::pack_cached(
                &frame,
                materials,
                culling,
                self.level25d.level_field_apart,
                reyvec_sdf::grid3d::GridOptions {
                    free: self.space3d.space_free,
                    boxes: self.space3d.space_boxes,
                    object_boxes: self.space3d.space_object_boxes,
                },
                &mut self.space3d.space_pack_cache,
            );
            self.space3d.space_grid = packed.grid;
            space_solid = crate::space::has_solids(&packed.words);
            // Первый кадр со сплошными материалами: месту лучей краёв (Мт.5) нужен буфер
            // побольше уже в этом кадре.
            if space_solid && space_edges.is_some_and(|e| e.3 == 0) {
                space_edges =
                    self.edge_list(ctx, res, slot, self.space3d.space_scale.apply(extent), true);
            }
            // Эталон 3D сверяет сцену по словам до адресов кадра (они у ячеек кадров разные).
            let mut restir_prev = None;
            if path_on {
                self.space3d.path_ref.forget_live(res);
                space_path =
                    self.space3d
                        .path_ref
                        .prepare(ctx, res, view_proj, ray_extent, &packed.words);
            } else {
                self.space3d.path_ref.forget(res);
                if self.space3d.path_ref.live
                    && !level
                    && !world
                    && self.space3d.space_restir != vk::Pipeline::null()
                    && self.space3d.space_denoise != vk::Pipeline::null()
                {
                    let (frame, prev) = self
                        .space3d
                        .path_ref
                        .live_frame(ctx, res, view_proj, ray_extent);
                    space_path = Some(frame);
                    restir_prev = prev;
                } else {
                    self.space3d.path_ref.forget_live(res);
                }
            }
            crate::space::set_prev_view_proj(&mut packed.words, restir_prev);
            crate::space::set_view_proj(&mut packed.words, view_proj);
            if !level {
                crate::space::set_haze(&mut packed.words, self.space3d.space.haze);
            }
            crate::space::set_field(
                &mut packed.words,
                space_field.map(|f| (f.field, &self.space3d.space_field.window)),
                self.space3d.space_field.ao_from_field,
            );
            // Режим показа (Ур.8) — после set_field: она пишет слово 11 заново.
            crate::space::set_view(&mut packed.words, self.space3d.view_mode.word());
            crate::space::set_terrain(
                &mut packed.words,
                frame.terrain.as_deref(),
                frame.flow.as_deref(),
            );
            space_vertices = packed.vertices;
            self.space3d.shape_draws.clear();
            self.space3d.sun_draws.clear();
            self.space3d.lamp_draws.clear();
            // Карта теней солнца (8.20в): в режиме «треугольники» тени солнца вблизи — по
            // сеткам, растеризацией.
            #[cfg(not(test))]
            let sun_on = true;
            #[cfg(test)]
            let sun_on = !self.space3d.no_shadow_maps;
            // Карты по кускам взгляда: ближняя подробная, дальняя грубая.
            let sun_maps: Vec<glam::Mat4> = if !level
                && sun_on
                && (!shape_places.is_empty() || model_maps)
                && self.space3d.space_mesh_shadow != vk::Pipeline::null()
            {
                crate::space::SUN_SPLITS
                    .windows(2)
                    .map(|w| {
                        crate::space::sun_view_proj(
                            &space_camera,
                            ray_aspect,
                            w[0],
                            w[1],
                            SHADOW_MAP_SIZE,
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };
            // Карты двух первых ламп (8.20в2): лампы смотрят вниз.
            let lamp_maps: Vec<glam::Mat4> = if sun_maps.is_empty() {
                Vec::new()
            } else {
                frame
                    .lamps
                    .iter()
                    .take(crate::space::MAX_SHADOW_MAPS)
                    .map(crate::space::lamp_down_view_proj)
                    .collect()
            };
            if let Some(buffer) = self
                .space3d
                .shape_buffer
                .as_ref()
                .filter(|_| !shape_places.is_empty())
            {
                // Места сеток: сначала видимые глазу, за ними — видимые солнцу и лампам.
                let mut words = Vec::new();
                let mut lists = |view: glam::Mat4| {
                    let frustum = reyvec_space::view3d::Frustum::new(view);
                    let mut by_mesh = vec![Vec::new(); buffer.ranges.len()];
                    for (index, place) in &shape_places {
                        let Some(&(c, r)) = buffer.bounds.get(*index) else {
                            continue;
                        };
                        if frustum.sphere(place.apply(c), r * place.scale.abs()) {
                            by_mesh[*index].push(crate::space::shape_instance(place));
                        }
                    }
                    let mut draws = Vec::new();
                    for (k, list) in by_mesh.iter().enumerate() {
                        if list.is_empty() {
                            continue;
                        }
                        let (first, count) = buffer.ranges[k];
                        let at = (words.len() / crate::space::SHAPE_INSTANCE_WORDS) as u32;
                        draws.push([first, count, list.len() as u32, 1 + at]);
                        words.extend(list.iter().flatten());
                    }
                    draws
                };
                let draws = lists(view_proj);
                let sun_draws: Vec<Vec<[u32; 4]>> = sun_maps.iter().map(|&m| lists(m)).collect();
                let lamp_draws: Vec<Vec<[u32; 4]>> = lamp_maps.iter().map(|&m| lists(m)).collect();
                if crate::space::set_shape_meshes(
                    &mut packed.words,
                    res.buffer_address(buffer.id),
                    &words,
                ) {
                    self.space3d.shape_draws = draws;
                    // Затенение в углах без расчёта форм (8.20г): формы видны сетками, и
                    // ближняя проба тоже берётся из поля.
                    #[cfg(not(test))]
                    let field_ao = true;
                    #[cfg(test)]
                    let field_ao = !self.space3d.exact_near_ao;
                    if field_ao {
                        crate::space::set_ao_field_only(&mut packed.words);
                    }
                    if sun_draws.iter().any(|d| !d.is_empty()) {
                        crate::space::set_sun_maps(&mut packed.words, &sun_maps);
                        self.space3d.sun_draws = sun_draws;
                        if !lamp_maps.is_empty() {
                            crate::space::set_shadow_maps(&mut packed.words, &lamp_maps);
                            crate::space::set_lamp_maps_down(&mut packed.words);
                            space_shadow_maps = lamp_maps.len() as u32;
                            self.space3d.lamp_draws = lamp_draws;
                        }
                    }
                }
            }
            // Модели из файлов на видеокарте (С.9е): их треугольники грузятся один раз,
            // кадр пишет только места — видимые глазу, потом видимые картам теней.
            // Счётчики кусочков моделей (Кл.1) прошлого кадра этой ячейки — для панели.
            self.space3d.cluster_seen = self.take_cluster_counts(res, slot);
            self.space3d.model_draws.clear();
            self.space3d.model_map_draws.clear();
            self.space3d.glass_draws.clear();
            if !level {
                let index = self.sync_model_buffer(ctx, res, &frame.models);
                // Кусочки моделей (Кл.1): какие куски рисовать, решает видеокарта. Процессор
                // проверяет по взгляду только шар всей модели (Кл.3): перебор каждой части
                // каждой модели стоил в Bistro больше всего остального кадра.
                let fast = match self.space3d.model_buffer.as_mut() {
                    Some(buffer)
                        if self.space3d.model_clusters
                            && self.space3d.space_model_cull != vk::Pipeline::null()
                            && !index.is_empty()
                            && (!self.space3d.model_clusters_auto
                                || super::clusters_pay(frame.models.len(), || {
                                    model_triangles(buffer, &frame.models, &index)
                                })) =>
                    {
                        Some(model_jobs(
                            buffer,
                            &frame.models,
                            &index,
                            view_proj,
                            space_camera.eye,
                            &cut_materials,
                            &glass_materials,
                        ))
                    }
                    _ => None,
                };
                if let Some(buffer) = self.space3d.model_buffer.as_ref()
                    && !index.is_empty()
                {
                    // Вызовы по частям: у каждого вызова места моделей кадра, чья часть видна.
                    // Так рисуются модели без кусочков и карты теней; стекло (Мк.3) — вторым
                    // списком и только глазу (`for_eye`).
                    let lists = |words: &mut Vec<u32>, view: glam::Mat4, for_eye: bool| {
                        let frustum = reyvec_space::view3d::Frustum::new(view);
                        // Места по частям: (модель буфера, часть) → номера моделей кадра.
                        let mut by_part: Vec<Vec<Vec<usize>>> = buffer
                            .ranges
                            .iter()
                            .map(|r| vec![Vec::new(); r.len()])
                            .collect();
                        for (n, (m, &b)) in frame.models.iter().zip(&index).enumerate() {
                            for (k, list) in by_part[b].iter_mut().enumerate() {
                                if m.part_sphere(k).is_some_and(|(c, r)| frustum.sphere(c, r)) {
                                    list.push(n);
                                }
                            }
                        }
                        let mut draws = Vec::new();
                        let mut glass = Vec::new();
                        for (b, parts) in by_part.into_iter().enumerate() {
                            for (k, list) in parts.into_iter().enumerate() {
                                let (first, count) = buffer.ranges[b][k];
                                if list.is_empty() || count == 0 {
                                    continue;
                                }
                                let at = (words.len() / crate::space::SHAPE_INSTANCE_WORDS) as u32;
                                // Часть со стеклом — только проходу «стекло 3D» (глазу).
                                let is_glass =
                                    frame.models[list[0]].parts.get(k).is_some_and(|p| {
                                        glass_materials.get(p.material as usize) == Some(&true)
                                    });
                                if is_glass {
                                    if !for_eye {
                                        continue;
                                    }
                                    glass.push([
                                        first,
                                        count,
                                        list.len() as u32,
                                        crate::space::MODEL_INSTANCE | (1 + at),
                                    ]);
                                    for &n in &list {
                                        words
                                            .extend(crate::space::model_instance(&frame.models[n]));
                                    }
                                    continue;
                                }
                                draws.push([
                                    first,
                                    count,
                                    list.len() as u32,
                                    crate::space::MODEL_INSTANCE | (1 + at),
                                ]);
                                for &n in &list {
                                    words.extend(crate::space::model_instance(&frame.models[n]));
                                }
                            }
                        }
                        (draws, glass)
                    };
                    let mut words = Vec::new();
                    let (draws, glass) = match &fast {
                        // Свои вызовы при кусочках — только запасные (список кусочков не
                        // вышел): по месту на модель, вызов на каждую её часть. Стекло —
                        // вызовом на каждую стеклянную часть видимой модели.
                        Some(f) => {
                            words.extend_from_slice(&f.places);
                            (f.fallback(buffer), f.glass.clone())
                        }
                        None => lists(&mut words, view_proj, true),
                    };
                    // Квадраты карт теней — как у сеток из форм: лампы, потом солнце.
                    // Без сеток из форм (Тр.1) квадраты карт — только для моделей.
                    let lamp_views: &[glam::Mat4] =
                        if self.space3d.lamp_draws.is_empty() && !model_maps {
                            &[]
                        } else {
                            &lamp_maps
                        };
                    let sun_views: &[glam::Mat4] =
                        if self.space3d.sun_draws.is_empty() && !model_maps {
                            &[]
                        } else {
                            &sun_maps
                        };
                    let map_draws: Vec<Vec<[u32; 4]>> = lamp_views
                        .iter()
                        .chain(sun_views)
                        .map(|&m| lists(&mut words, m, false).0)
                        .collect();
                    let id = buffer.id;
                    let cluster_at = buffer.cluster_at;
                    if crate::space::set_model_meshes(
                        &mut packed.words,
                        res.buffer_address(id),
                        &words,
                    ) {
                        if model_maps && map_draws.iter().any(|d| !d.is_empty()) {
                            // Квадраты карт без сеток из форм: пустые списки держат счёт
                            // квадратов (лампы, потом солнце), рисуют в них только модели.
                            crate::space::set_sun_maps(&mut packed.words, &sun_maps);
                            self.space3d.sun_draws = vec![Vec::new(); sun_maps.len()];
                            if !lamp_maps.is_empty() {
                                crate::space::set_shadow_maps(&mut packed.words, &lamp_maps);
                                crate::space::set_lamp_maps_down(&mut packed.words);
                                space_shadow_maps = lamp_maps.len() as u32;
                                self.space3d.lamp_draws = vec![Vec::new(); lamp_maps.len()];
                            }
                        }
                        if model_rays_on {
                            space_model_rays = self.model_rays(
                                ctx,
                                res,
                                &mut packed.words,
                                slot,
                                &frame.models,
                                &index,
                                &glass_materials,
                            );
                        }
                        self.space3d.model_draws = draws;
                        self.space3d.model_map_draws = map_draws;
                        self.space3d.glass_draws = glass;
                        if let Some(f) = fast.filter(|f| f.slots > 0)
                            && crate::space::set_model_clusters(
                                &mut packed.words,
                                &f.jobs,
                                f.slots,
                                cluster_at,
                            )
                        {
                            space_clusters = self.cluster_list(ctx, res, slot, f.slots, ray_extent);
                        }
                    }
                }
            }
            if space_model_rays.is_none() {
                self.forget_model_rays(ctx);
            }
            // Текстуры моделей (8.14б2): номера их картинок — в записи материалов.
            if !level {
                let mut slots = self.sync_space_textures(ctx, res);
                // Экраны в мире (И.7): вместо заглушки — картинка экрана, если она есть.
                for screen in &self.space3d.space.screens {
                    if let Some((_, slot)) = self
                        .space3d
                        .world_screens
                        .iter()
                        .find(|(n, _)| *n == screen.key)
                        && let Some(at) = slots.get_mut(screen.texture as usize - 1)
                    {
                        *at = Some(*slot);
                    }
                }
                crate::space::set_texture_slots(&mut packed.words, &slots);
                space_textured = (space_vertices > 0 || !self.space3d.model_draws.is_empty())
                    && crate::space::has_textures(&packed.words)
                    && self.space3d.space_mesh_color[0] != vk::Pipeline::null();
            }
            if level {
                crate::space::set_no_sun(&mut packed.words);
                // Треугольники (7.9б): карты теней двух первых ламп, если есть чем рисовать.
                #[cfg(not(test))]
                let maps_on = true;
                #[cfg(test)]
                let maps_on = !self.space3d.no_shadow_maps;
                if maps_on
                    && space_vertices > 0
                    && self.space3d.space_mesh_shadow != vk::Pipeline::null()
                {
                    let maps: Vec<glam::Mat4> = frame
                        .lamps
                        .iter()
                        .take(crate::space::MAX_SHADOW_MAPS)
                        .map(crate::level3d::lamp_view_proj)
                        .collect();
                    crate::space::set_shadow_maps(&mut packed.words, &maps);
                    space_shadow_maps = maps.len() as u32;
                }
            }
            #[cfg(test)]
            if self.space3d.full_normal {
                crate::space::set_full_normal(&mut packed.words);
            }
            // Счётчики лучей (7.18д2): адрес их буфера — в слова сцены, иначе 0 (не считать).
            space_counters = match self.space3d.space_counted {
                Some(pipelines) if self.space3d.space_counters_on => self
                    .counter_buffers(ctx, res, slot)
                    .map(|(address, gpu, host)| (pipelines, address, gpu, host)),
                _ => None,
            }
            .filter(|&(_, address, _, _)| crate::space::set_counters(&mut packed.words, address))
            .map(|(pipelines, _, gpu, host)| (pipelines, gpu, host));
            // Тени через RT-ядра (опыт Р1): коробки предметов в конец слов сцены, деревья
            // строятся из них в начале кадра. Без коробок (поле уровня, слова не влезли) —
            // тени по сетке отсева.
            if self.space3d.space_rt
                && let Some(rt) = self.space3d.ray_boxes.as_ref()
                && let Some(boxes) = packed.ray_boxes.as_ref()
                && boxes.len() <= rt.max_boxes() as usize
                && let Some(at) =
                    crate::space::set_ray_boxes(&mut packed.words, rt.tlas_address(slot), boxes)
            {
                let address = res.buffer_address(space_buffer) + (at * 4) as u64;
                space_ray = Some((slot, address, boxes.len() as u32));
            }
            if let Some(sun) = space_sun.filter(|s| s.ready) {
                crate::space::set_sun_maps(&mut packed.words, &[sun.matrix]);
                crate::space::set_sun_static(&mut packed.words);
            }
            if reuse_on {
                let full = (ray_extent.width, ray_extent.height);
                // Всё, кроме камеры, ламп и неподвижного, от чего зависят тени.
                let bits = [
                    self.space3d.space_free,
                    self.space3d.space_boxes,
                    self.space3d.space_plane_shadows,
                    space_ray.is_some(),
                    space_sun.is_some_and(|s| s.ready),
                    space_counters.is_some(),
                    space_field.is_some(),
                    culling,
                    self.space3d.space_view_culled,
                ];
                let settings = bits
                    .iter()
                    .enumerate()
                    .fold(0u64, |a, (i, &b)| a | (u64::from(b) << i));
                let key = crate::shadow_reuse::Key {
                    view_proj,
                    full,
                    lamps: frame.lamps.len(),
                    settings,
                };
                let lamps_moved = self.space3d.shadow_reuse.moved_lamps(&frame.lamps);
                let dirty = packed.movers.as_deref().and_then(|m| {
                    crate::space::dirty_tiles(
                        m,
                        &frame.lamps,
                        &lamps_moved,
                        view_proj,
                        full,
                        // Тень движущегося может упасть и на землю ниже форм (10.14).
                        frame
                            .terrain
                            .as_ref()
                            .map_or(packed.floor, |t| packed.floor.min(t.lowest())),
                    )
                });
                let half = vk::Extent2D {
                    width: full.0.div_ceil(2),
                    height: full.1.div_ceil(2),
                };
                space_reuse = self.space3d.shadow_reuse.prepare(
                    ctx,
                    res,
                    key,
                    reuse_still,
                    dirty,
                    half,
                    SHADOW3D_FORMAT,
                    &mut packed.words,
                );
            }
            // Эффекты прямо в мире (Эф.3): слова — в конец слов сцены, если влезают.
            self.space3d.fx_draws.clear();
            if !level && world_sheet.is_none() && !self.space3d.space.effects.is_empty() {
                let _zone = crate::cpu_zone!("эффекты в мире");
                let items = crate::world_fx::space_items(
                    &self.space3d.space.effects,
                    (&fx_poses, &fx_hidden),
                    space_camera.eye,
                );
                let fx =
                    self.space3d
                        .world_fx
                        .prepare(ctx, res, &items, view_proj, SPACE_COLOR_FORMAT);
                let start = packed.words.len().next_multiple_of(2);
                if !fx.pipelines.is_empty() && start + fx.words.len() <= crate::space::MAX_WORDS {
                    packed.words.resize(start, 0);
                    packed.words.extend(&fx.words);
                    space_fx = Some(res.buffer_address(space_buffer) + (start * 4) as u64);
                    self.space3d.fx_draws = fx.pipelines;
                }
            }
            res.write_words(space_buffer, 0, &packed.words);
            // Запекание поля уровня прямо в кадре (снимки, тесты) — не сборка кадра.
            let build_ms = (built - started).saturating_sub(baked_inline).as_secs_f64() * 1000.0;
            let pack_ms = built.elapsed().as_secs_f64() * 1000.0;
            // Сглаживание, как у векторного кадра: числа на панели не прыгают.
            let smooth = |old: Option<f64>, new: f64| old.map_or(new, |o| o * 0.9 + new * 0.1);
            let prev = self.space3d.space_stats;
            let space_extent = self.space3d.space_scale.apply(extent);
            self.space3d.space_stats = Some(SpaceStats {
                build_ms: smooth(prev.map(|p| p.build_ms), build_ms),
                pack_ms: smooth(prev.map(|p| p.pack_ms), pack_ms),
                objects: packed.objects,
                words: packed.words.len(),
                dropped: packed.dropped,
                overflow: packed.overflow,
                edge_pixels,
                edge_unreliable,
                edge_pairs,
                pixels: space_extent.width * space_extent.height,
                rays,
                edge_kinds,
                frame: frame_counts,
                moving: if level {
                    0
                } else {
                    self.space3d.space.moving_count()
                },
                shape_meshes: self.space_meshes().map(|m| (m.unique, m.triangles)),
                shadow_tiles: space_reuse
                    .filter(|r| r.reuse)
                    .and(self.space3d.shadow_reuse.last_counts),
                model_clusters: self
                    .space3d
                    .cluster_seen
                    .map(|c| self.model_cluster_stats(c)),
            });
            self.space3d.space_pack_cache.recycle(packed.words);
        } else {
            // Эффекты в сцене 2D (Эф.3б): слова — в буфер сцены «3D», он здесь свободен.
            // Рисует их проход «вывод» поверх освещённого кадра.
            self.space3d.fx_draws.clear();
            if scene == DemoScene::File && !self.scene.effects.is_empty() {
                let _zone = crate::cpu_zone!("эффекты 2D");
                let items = crate::world_fx::flat_items(&self.scene.effects);
                let cam = self.vector2d.camera;
                let view =
                    crate::world_fx::flat_view([cam.center.x, cam.center.y], cam.zoom, aspect);
                let fx = self
                    .space3d
                    .world_fx
                    .prepare(ctx, res, &items, view, self.format);
                if !fx.pipelines.is_empty() && fx.words.len() <= crate::space::MAX_WORDS {
                    res.write_words(space_buffer, 0, &fx.words);
                    space_fx = Some(res.buffer_address(space_buffer));
                    self.space3d.fx_draws = fx.pipelines;
                }
            }
            self.space3d.space_field.skip();
            self.space3d.space_stats = None;
            self.space3d.path_ref.forget(res);
            self.space3d.path_ref.forget_live(res);
        }
        if let Some(counted) = self.space3d.space_counted_slots.get_mut(slot) {
            *counted = space_counters.is_some();
        }
        FrameData {
            scene,
            msaa: self.msaa,
            perceptual_edges: self.vector2d.perceptual_edges,
            vector,
            sprites_address: res.buffer_address(buffer),
            sprite_count: count as u32,
            space_address: res.buffer_address(space_buffer),
            space_vertices,
            space_textured,
            space_solid,
            space_shapes: scene == DemoScene::Space && !self.space3d.shape_draws.is_empty(),
            space_models: scene == DemoScene::Space && !self.space3d.model_draws.is_empty(),
            space_shadow_maps,
            space_sun_maps: if scene == DemoScene::Space {
                self.space3d.sun_draws.len() as u32
            } else {
                0
            },
            space_compute,
            space_reflect,
            space_rough,
            space_path,
            space_edges,
            space_counters,
            space_ray,
            space_model_rays,
            space_sun,
            space_clusters,
            space_fx,
            space_reuse,
            space_bench,
            space_field,
            lights_address: res.buffer_address(light_buffer),
            light_count: light_count as u32,
            objects_address: res.buffer_address(object_buffer),
            blobs_address: res.buffer_address(blob_buffer),
            object_count,
            ambient: if scene == DemoScene::File {
                self.scene.ambient
            } else {
                crate::lights::AMBIENT
            },
            lab_backdrop: scene == DemoScene::Lab
                || (scene == DemoScene::File
                    && self.scene.background == reyvec_frame::Background::Lab),
            time,
            aspect,
            extent,
            space_extent: if scene == DemoScene::Space {
                self.space3d.space_scale.apply(extent)
            } else {
                extent
            },
            space_camera,
        }
    }

    /// Есть ли в этом кадре копирования новых фигур (для тестов).
    #[cfg(test)]
    pub(crate) fn has_uploads(&self) -> bool {
        !self.uploads.is_empty()
    }
}

/// Задания кусочков моделей кадра (Кл.3): место на каждую модель в кадре и одно задание
/// на все её куски.
pub(super) struct ModelJobs {
    /// Вызовы проходу «стекло 3D» (Мк.3): каждая стеклянная часть видимой модели со своим
    /// местом. В задания и запасные вызовы стекло не входит.
    pub glass: Vec<[u32; 4]>,
    /// Места моделей, видимых глазу, по [`crate::space::SHAPE_INSTANCE_WORDS`] слов.
    pub places: Vec<u32>,
    /// Задания по [`crate::clusters::JOB_WORDS`] слов.
    pub jobs: Vec<u32>,
    /// Окон в списке рисования.
    pub slots: u32,
    /// У каждого места: модель буфера и её части (с какой по какую).
    owners: Vec<(usize, usize, usize)>,
    /// Какие части набора `owners` стеклянные (по части с первой набора).
    glass_parts: std::collections::HashMap<(usize, usize, usize), Vec<bool>>,
}

impl ModelJobs {
    /// Запасные вызовы (список кусочков не вышел): каждая часть каждой видимой модели
    /// своим вызовом с одним местом.
    pub fn fallback(&self, buffer: &ModelBuffer) -> Vec<[u32; 4]> {
        let mut draws = Vec::new();
        for (place, &(b, a, e)) in self.owners.iter().enumerate() {
            let glass = self.glass_parts.get(&(b, a, e));
            for (k, &(first, count)) in buffer.ranges[b][a..e].iter().enumerate() {
                if count > 0 && !glass.is_some_and(|g| g[k]) {
                    draws.push([
                        first,
                        count,
                        1,
                        crate::space::MODEL_INSTANCE | (1 + place as u32),
                    ]);
                }
            }
        }
        draws
    }
}

/// Задания кусочков моделей кадра: модели `models` (номера в буфере — `index`), видимые
/// матрице `view_proj` целиком шаром своих частей. Отсев по частям и кускам — на
/// видеокарте (`model_cull.slang`): в кадре те же куски, что при переборе частей здесь.
pub(super) fn model_jobs(
    buffer: &mut ModelBuffer,
    models: &[reyvec_space::space_file::ModelPlace],
    index: &[usize],
    view_proj: glam::Mat4,
    eye: glam::Vec3,
    cut_materials: &[bool],
    glass_materials: &[bool],
) -> ModelJobs {
    let frustum = reyvec_space::view3d::Frustum::new(view_proj);
    // Есть ли у частей модели с какой по какую материал с вырезом (Мк.1): сквозь дыры
    // видна изнанка, конусом такую модель не отбрасывать. Раз на кадр на набор частей.
    let mut cut: std::collections::HashMap<(usize, usize, usize), bool> = Default::default();
    let mut out = ModelJobs {
        places: Vec::new(),
        jobs: Vec::new(),
        slots: 0,
        owners: Vec::new(),
        glass: Vec::new(),
        glass_parts: Default::default(),
    };
    for (m, &b) in models.iter().zip(index) {
        let parts = buffer.ranges[b].len();
        let (a, e) = m
            .only
            .map_or((0, parts), |(a, e)| (a.min(parts), e.min(parts)));
        if a >= e {
            continue;
        }
        let Some((c, r)) = *buffer.spheres.entry((b, a, e)).or_insert_with(|| {
            crate::clusters::union_sphere(m.bounds.get(a..e.min(m.bounds.len())).unwrap_or(&[]))
        }) else {
            continue;
        };
        let c = m.at + m.rot * c;
        if !frustum.sphere(c, r) {
            continue;
        }
        let glass = out.glass_parts.entry((b, a, e)).or_insert_with(|| {
            (a..e)
                .map(|k| {
                    m.parts
                        .get(k)
                        .is_some_and(|p| glass_materials.get(p.material as usize) == Some(&true))
                })
                .collect()
        });
        let any_glass = glass.iter().any(|&g| g);
        if !any_glass && buffer.clusters[b][a..e].iter().all(|p| p.1 == 0) {
            continue;
        }
        let place = (out.places.len() / crate::space::SHAPE_INSTANCE_WORDS) as u32;
        out.places.extend(crate::space::model_instance(m));
        out.owners.push((b, a, e));
        // Спиной не отбрасывать, если глаз может быть внутри модели, поворот с зеркалом
        // или у части вырез.
        let has_cut = *cut.entry((b, a, e)).or_insert_with(|| {
            m.parts
                .get(a..e)
                .unwrap_or(&[])
                .iter()
                .any(|p| cut_materials.get(p.material as usize) == Some(&true))
        });
        let flag = if has_cut || c.distance(eye) <= r || m.rot.determinant() <= 0.0 {
            crate::clusters::NO_CONE
        } else {
            0
        };
        // Непрозрачные части подряд — одно задание (их куски в буфере стоят подряд);
        // стеклянная часть разрывает ряд и идёт своим вызовом проходу «стекло 3D».
        let glass = &out.glass_parts[&(b, a, e)];
        let mut run: Option<(u32, u32)> = None;
        for k in a..e {
            if glass[k - a] {
                if let Some((first, count)) = run.take() {
                    out.jobs
                        .extend([(1 + place) | flag, first, count, out.slots]);
                    out.slots += count;
                }
                let (first, count) = buffer.ranges[b][k];
                if count > 0 {
                    out.glass
                        .push([first, count, 1, crate::space::MODEL_INSTANCE | (1 + place)]);
                }
                continue;
            }
            let (first, count) = buffer.clusters[b][k];
            run = Some(match run {
                Some((f, c)) => (f, c + count),
                None => (first, count),
            });
        }
        if let Some((first, count)) = run.filter(|r| r.1 > 0) {
            out.jobs
                .extend([(1 + place) | flag, first, count, out.slots]);
            out.slots += count;
        }
    }
    out
}

/// Треугольников во всех местах моделей кадра (до отсева): по частям `only` каждой.
fn model_triangles(
    buffer: &ModelBuffer,
    models: &[reyvec_space::space_file::ModelPlace],
    index: &[usize],
) -> u64 {
    models
        .iter()
        .zip(index)
        .map(|(m, &b)| {
            let parts = &buffer.ranges[b];
            let (a, e) = m.only.map_or((0, parts.len()), |(a, e)| {
                (a.min(parts.len()), e.min(parts.len()))
            });
            parts[a..e.max(a)]
                .iter()
                .map(|p| u64::from(p.1) / 3)
                .sum::<u64>()
        })
        .sum()
}
