//! Сцена «из файла»: мир игры к кадру, загрузка, частицы, камера за героем.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Новый мир сцены из файла принят: поле 2.5D-вида перепекается целиком (другой
    /// уровень) или считает выходы плит заново (правка того же файла).
    pub(super) fn on_accepted(&mut self, accepted: reyvec_frame::Accepted) {
        if accepted.fresh {
            // Другой уровень: поле прежнего не правится по кускам, а печётся заново — с
            // первого снимка нового мира.
            self.level25d.level_clear_from = Some(accepted.old_generation);
        } else {
            // Правка файла: прежние выходы плит из поля — не мигание, счёт заново.
            self.level25d.level.scene_edited();
        }
    }

    /// Новый мир сцены из файла, который хозяин забрал у игры из потока загрузки
    /// ([`crate::WorldFeed::accepted`]). Зовётся до кадра, даже если кадр не рисуется:
    /// иначе поле 2.5D-вида не узнало бы о другом уровне.
    pub fn accept_world(
        &mut self,
        accepted: Option<reyvec_frame::Accepted>,
        last_load: Option<reyvec_frame::SceneLoadTime>,
    ) {
        if let Some(accepted) = accepted {
            self.on_accepted(accepted);
            if let Some(load) = last_load {
                self.loading.note_scene(load);
            }
        }
    }

    /// Забирает готовое из потоков загрузки: фигуры картины и уровней детализации.
    pub(super) fn poll_loading(&mut self) {
        self.loading.poll(&mut self.vector2d.vector_demo.library);
        // Память удалённых фигур (старая картина, ненужные формы сцены) освобождается
        // в потоке загрузки.
        self.loading.discard(&mut self.vector2d.vector_demo.library);
    }

    /// Окно: логика сцены из файла шагает в своём потоке 60 раз в секунду, а кадр
    /// сглаживает движение между шагами; файл сцены, картина и уровни детализации
    /// режутся в потоках загрузки. Без этого (снимки, тесты) всё делается прямо в кадре,
    /// чтобы кадр был повторяемым.
    /// Мир игры хозяин переводит на потоки сам (`Game2d::use_threads`).
    pub fn use_threads(&mut self) {
        self.loading.start(&mut self.vector2d.vector_demo.library);
    }

    /// Проверка загрузки (5.4): новая тяжёлая картина на стене сцены «из файла». В фоне
    /// (`background`) или, для сравнения, прямо в кадре.
    pub fn load_picture(&mut self, background: bool) {
        self.loading
            .load_picture(&mut self.vector2d.vector_demo.library, background);
    }

    /// Свет и SDF-объекты прошлого кадра: сколько в сцене и сколько ушло в кадр (5.5в).
    pub fn cull_stats(&self) -> crate::CullStats {
        self.cull
    }

    /// Что показывает строка «Загрузка» на панели.
    pub fn load_stats(&self) -> crate::demo_load::LoadStats {
        let library = &self.vector2d.vector_demo.library;
        crate::demo_load::LoadStats {
            memory: crate::demo_load::ShapeMemory {
                live: library.live(),
                removed: library.removed_count(),
                gpu: self.vector2d.vector.mesh_memory(),
            },
            ..self.loading.stats()
        }
    }

    /// Свои действия игры сцены из файла, которая рисуется сейчас (9.13в).
    pub fn file_actions(&self) -> std::sync::Arc<Vec<reyvec_frame::GameActionDesc>> {
        self.scene.actions.clone()
    }

    /// Физика сцены из файла для панели (6.13), если в сцене есть тела.
    pub fn physics_stats(&self) -> Option<reyvec_frame::PhysicsStats> {
        self.scene.physics
    }

    /// Земля сцены из файла для панели (10.7), если в сцене есть земля.
    pub fn earth_stats(&self) -> Option<reyvec_frame::EarthInfo> {
        self.scene.earth
    }

    /// Вода сцены из файла для панели (10.5), если в сцене есть водоёмы.
    pub fn water_stats(&self) -> Option<reyvec_frame::WaterInfo> {
        self.scene.water
    }

    /// Камера идёт за персонажем игрока.
    pub fn follow(&self) -> bool {
        self.follow
    }

    /// Включает или выключает камеру за персонажем.
    pub fn set_follow(&mut self, on: bool) {
        self.follow = on;
        self.follow_time = None;
    }

    /// Мир сцены из файла к моменту `time`; шаги по сценарию дают частицы: каждый шаг —
    /// свой шаг расчёта на видеокарте, иначе в кадре через секунду не было бы ни полёта,
    /// ни отскока.
    pub(super) fn take_flat(
        &mut self,
        scene: std::sync::Arc<reyvec_frame::Scene>,
        steps: Vec<reyvec_frame::PlayStep>,
        playing: bool,
    ) {
        self.scene = scene;
        self.playing = playing;
        for step in steps {
            let mut emitted = event_particles(&step.events, &mut self.event_cursor);
            if self.particles2d.fountain {
                let at = fountain_at(step.player, self.vector2d.camera);
                let seed = (step.time * 1000.0) as u64;
                emitted.extend(crate::particles::fountain(at, step.dt, seed));
            }
            self.particles2d
                .particle_queue
                .push((step.time, step.dt, emitted));
        }
    }

    /// Шаги расчёта частиц этого кадра (6.6): новые частицы из событий игры и фонтана,
    /// твёрдое уровня на экране. Частицы есть только в сцене «из файла».
    pub(super) fn prepare_particles(
        &mut self,
        res: &mut GpuResources,
        slot: usize,
        time: f32,
        scene: DemoScene,
        aspect: f32,
    ) {
        if scene != DemoScene::File {
            self.particles2d.particle_steps.clear();
            self.particles2d.particle_queue.clear();
            self.particles2d.particle_time = None;
            return;
        }
        let now = f64::from(time);
        let steps = if self.playing {
            std::mem::take(&mut self.particles2d.particle_queue)
        } else {
            // В окне: один шаг на кадр длиной в время между кадрами.
            let dt = self
                .particles2d
                .particle_time
                .map_or(0.0, |t| (now - t).clamp(0.0, 0.1)) as f32;
            let mut emitted = event_particles(&self.scene.events, &mut self.event_cursor);
            if self.particles2d.fountain {
                let at = fountain_at(
                    self.scene
                        .player
                        .map(|p| [f64::from(p.at[0]), f64::from(p.at[1])]),
                    self.vector2d.camera,
                );
                emitted.extend(crate::particles::fountain(at, dt, (now * 1000.0) as u64));
            }
            vec![(now, dt, emitted)]
        };
        self.particles2d.particle_time = Some(now);
        // Препятствия для частиц (9.5): только то, что рядом с экраном (с запасом на
        // полёт), по клеткам сетки.
        let view = crate::cull::ViewRect::new(
            [
                self.vector2d.camera.center.x as f32,
                self.vector2d.camera.center.y as f32,
            ],
            self.vector2d.camera.zoom as f32,
            aspect,
        );
        let margin = 0.5;
        let world = crate::particle_world::ParticleWorld::build(
            &self.scene.obstacles,
            [view.lo[0] - margin, view.lo[1] - margin],
            [view.hi[0] + margin, view.hi[1] + margin],
        );
        self.particles2d.particle_obstacles = (world.len() as u32, world.dropped as u32);
        self.particles2d.particle_steps =
            self.particles2d
                .particles
                .prepare(res, slot, steps, &world, crate::particles::GRAVITY);
    }

    /// Частицы в работе (для панели и проверок).
    pub fn particle_stats(&self) -> crate::ParticleStats {
        crate::ParticleStats {
            live: self
                .particles2d
                .particle_steps
                .last()
                .map_or(0, |f| f.span.count),
            dropped: self.particles2d.particles.dropped,
            fountain: self.particles2d.fountain,
            obstacles: self.particles2d.particle_obstacles.0,
            obstacles_dropped: self.particles2d.particle_obstacles.1,
        }
    }

    /// Включает фонтан частиц со следующего кадра.
    pub fn set_fountain(&mut self, on: bool) {
        self.particles2d.fountain = on;
    }

    /// Где камера: середина и приближение (для проверок кадров без окна).
    pub fn camera_view(&self) -> ([f64; 2], f64) {
        (
            [self.vector2d.camera.center.x, self.vector2d.camera.center.y],
            self.vector2d.camera.zoom,
        )
    }

    /// Скрипты сцены из файла (6.9), если они есть.
    pub fn script_info(&self) -> Option<reyvec_frame::ScriptInfo> {
        let s = &self.scene.scripts;
        (s.files > 0).then(|| s.clone())
    }

    /// Твёрдое сцены из файла в рисуемом кадре (показ столкновений в консоли).
    pub fn file_solids(&self) -> &[reyvec_frame::Collider] {
        &self.scene.solids
    }

    /// Точка уровня `at` (единицы сцены) на экране (И.9): x, y от -1 до 1, y вверх, при
    /// соотношении сторон `aspect` — в плоском виде через камеру, в 2.5D-виде (7.9) через
    /// его камеру на передней плоскости твёрдого. `None` — позади камеры.
    pub fn level_point(&self, at: [f32; 2], aspect: f32) -> Option<[f32; 2]> {
        let center = [self.vector2d.camera.center.x, self.vector2d.camera.center.y];
        // Мир с объёмом (С.4): точка листа в объёме через камеру мира.
        if let Some(sheet) = self.world_sheet(DemoScene::File) {
            let cam = self.world_camera(sheet);
            let p = cam.project(crate::level3d::sheet_point(sheet, at), aspect)?;
            return Some([p.x, p.y]);
        }
        if self.level25d.level_view {
            let s = crate::level3d::LEVEL_SCALE;
            let cam = crate::level3d::camera(
                center,
                self.vector2d.camera.zoom,
                self.level25d.level_orbit,
            );
            let p = cam.project(
                glam::Vec3::new(at[0] * s, at[1] * s, crate::level3d::SOLID_FRONT),
                aspect,
            )?;
            return Some([p.x, p.y]);
        }
        let zoom = self.vector2d.camera.zoom;
        let sx = ((f64::from(at[0]) - center[0]) * zoom) as f32;
        let sy = ((f64::from(at[1]) - center[1]) * zoom) as f32;
        Some([sx / aspect.max(1e-6), sy])
    }

    /// Цели и враги сцены из файла в рисуемом кадре (И.9): плашки над ними.
    pub fn file_targets(&self) -> &[reyvec_frame::TargetView] {
        &self.scene.targets
    }

    /// Хозяин уровня сцены из файла (Дм.8), если он цел.
    pub fn file_boss(&self) -> Option<&reyvec_frame::BossView> {
        self.scene.boss.as_ref()
    }

    /// Подсказка сцены из файла (Дм.8с): текст у предмета, рядом с которым герой.
    pub fn file_hint(&self) -> Option<&str> {
        self.scene.hint.as_deref()
    }

    /// Монеты уровня сцены из файла (Дм.8): взято и всего.
    pub fn file_coins(&self) -> [u32; 2] {
        self.scene.coins
    }

    /// Файлы звука сцены из файла (Зв.1): на них ссылаются события `Sound`.
    pub fn file_sounds(&self) -> std::sync::Arc<Vec<String>> {
        self.scene.sounds.clone()
    }

    /// Предметы с разговором в рисуемом кадре (МС.4): пузырь реплики над ними.
    pub fn file_talkers(&self) -> &[reyvec_frame::TalkerView] {
        &self.scene.talkers
    }

    /// «Места» с подписями в рисуемом кадре (Жн.5).
    pub fn file_spots(&self) -> &[reyvec_frame::SpotView] {
        &self.scene.spots
    }

    /// Курсор над «Местом» (Жн.14).
    pub fn cursor_on_spot(&self) -> bool {
        self.scene.cursor_on_spot
    }

    /// Снимок сцены из файла, который рисуется сейчас.
    pub fn file_player(&self) -> Option<reyvec_frame::PlayerView> {
        self.scene.player
    }

    /// Камера за персонажем: пока он в рамке посередине экрана, камера стоит; вышел —
    /// камера плавно догоняет, чтобы он снова был у края рамки.
    /// У сцены есть камера (Жн.15, `camera`) — окно плавно идёт к её цели: упреждение,
    /// рамки, точки и рельсы зон считает [`reyvec_frame::CameraRig::aim`].
    pub(super) fn follow_player(&mut self, time: f32, aspect: f32) {
        // Тряска прошлого кадра снимается: камера догоняет героя от своего места.
        self.vector2d.camera.center.x -= self.shake_offset[0];
        self.vector2d.camera.center.y -= self.shake_offset[1];
        self.shake_offset = [0.0, 0.0];
        let Some(p) = self.scene.player.filter(|_| self.follow) else {
            self.follow_time = None;
            return;
        };
        // В первом кадре камера сразу встаёт на место.
        let dt = self
            .follow_time
            .map_or(1.0, |t| f64::from((time - t).clamp(0.0, 0.1)));
        self.follow_time = Some(time);
        if let Some(rig) = self.scene.camera.clone() {
            self.camera_look.update(p.vel, dt as f32);
            let (to, zoom) = rig.aim(p.at, self.camera_look, aspect);
            let k = 1.0 - (-f64::from(rig.rate.max(0.1)) * dt).exp();
            let cam = &mut self.vector2d.camera;
            cam.center.x += (f64::from(to[0]) - cam.center.x) * k;
            cam.center.y += (f64::from(to[1]) - cam.center.y) * k;
            cam.zoom += (f64::from(zoom) - cam.zoom) * k;
            self.add_shake(time);
            return;
        }
        let z = self.vector2d.camera.zoom;
        let c = self.vector2d.camera.center;
        let (px, py) = (f64::from(p.at[0]), f64::from(p.at[1]));
        let target = |c: f64, p: f64, below: f64, above: f64| {
            if p < c - below / z {
                p + below / z
            } else if p > c + above / z {
                p - above / z
            } else {
                c
            }
        };
        let tx = target(c.x, px, FOLLOW_X, FOLLOW_X);
        let ty = target(c.y, py, FOLLOW_BELOW, FOLLOW_ABOVE);
        let k = 1.0 - (-FOLLOW_RATE * dt).exp();
        self.vector2d.camera.center.x += (tx - c.x) * k;
        self.vector2d.camera.center.y += (ty - c.y) * k;
        self.add_shake(time);
    }

    /// Тряска от попадания (6.5): быстрые колебания с затухающим размахом.
    fn add_shake(&mut self, time: f32) {
        let amp = f64::from(self.scene.shake);
        if amp > 0.0 {
            let t = f64::from(time);
            self.shake_offset = [amp * (t * 71.0).sin(), amp * (t * 53.0 + 1.3).cos()];
            self.vector2d.camera.center.x += self.shake_offset[0];
            self.vector2d.camera.center.y += self.shake_offset[1];
        }
    }
}
