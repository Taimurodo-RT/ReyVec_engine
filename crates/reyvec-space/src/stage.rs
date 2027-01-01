//! Сцена «3D» у мира, графике — описание для рисования (Ар.5в).
//!
//! Раньше графика держала свою копию [`SpaceScene`]: сама ставила руку и глаз, повторяла
//! правки земли, блоков и следы из скриптов и собирала кадр. Теперь копией для рисования
//! владеет мир игры ([`SpaceStage`]): графика перед кадром говорит, откуда смотрит
//! ([`StageView`], в `WorldAsk`), мир собирает кадр и отдаёт [`SpaceDraw`]: кадр, где
//! эффекты и значки, и общее на всю сцену ([`SpaceLook`]: материалы, картинки, кирпичи
//! поля, экраны). Графика сцену не правит и файлов не читает.

use std::sync::Arc;

use glam::{Mat3, Vec3};

use crate::effects::SceneEffect;
use crate::space_file::{
    Hand, ModelTop, ScreenFace, ScreenHit, SpaceFrame, SpaceMotion, SpaceScene, WorldScreen,
};
use reyvec_sdf::shape3d::Material3;

/// Откуда рисование смотрит на сцену в этом кадре: это графика говорит миру до кадра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageView {
    /// Глаз камеры без тряски: тряску (`scene.shake`) мир прибавляет сам ([`shake_offset`]).
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// То, что в руке (И.7г): насколько достано и поднесено к лицу, от 0 до 1.
    pub lift: f32,
    pub face: f32,
    /// Ширина кадра, делённая на высоту.
    pub aspect: f32,
    /// Время кадра для тряски (у тряски своё время — время окна, не сцены).
    pub clock: f32,
    /// Трясти ли камеру (только в сцене «3D» без листа).
    pub shake: bool,
    /// Тени плоскостей (переключатель панели).
    pub plane_shadows: bool,
    /// Модели собираются в кадре треугольниками, как до С.9е (сравнение).
    pub models_per_frame: bool,
    /// Значки над моделями (И.9б): только у моделей с именем с этого начала. `None` — не
    /// нужны.
    pub marks: Option<&'static str>,
    /// Нужна ли земля треугольниками (Тр.3б): куски сетки земли для взгляда
    /// ([`SpaceDraw::terrain_pieces`]). Без этого они не строятся.
    pub terrain_triangles: bool,
}

/// Сдвиг глаза тряской камеры (С.6в): размах `shake` метров по осям камеры.
pub fn shake_offset(right: Vec3, up: Vec3, clock: f32, shake: f32) -> Vec3 {
    (right * (clock * 71.0).sin() + up * (clock * 53.0 + 1.3).cos()) * shake
}

/// Общее на всю сцену для рисования: меняется, только когда сцена принята заново или
/// скрипт переложил блоки, поставил след.
#[derive(Clone, Debug, Default)]
pub struct SpaceLook {
    /// Камера из файла (если записана): по её правке графика ставит камеру заново.
    pub camera: Option<crate::space_file::CameraEntry>,
    /// Камера, с которой сцена открывается.
    pub home_camera: reyvec_sdf::Camera3D,
    pub compute: bool,
    pub haze: f32,
    pub culling_off: bool,
    pub view_culling_off: bool,
    pub materials: Vec<Material3>,
    pub textures: Vec<Arc<reyvec_sdf::model3d::ModelTexture>>,
    pub bricks: Vec<reyvec_sdf::brick3d::BrickRef>,
    pub screens: Vec<WorldScreen>,
    pub effects: Vec<SceneEffect>,
    pub moving_count: usize,
    pub object_count: usize,
    /// Шарики ламп, которые светятся и тени не бросают (идут последними среди форм).
    pub bulbs: usize,
    pub has_held_screen: bool,
    /// Формы кадра в начале сцены и какие из них меняются во времени: для сеток
    /// режима «треугольники» (8.20а).
    pub mesh_shapes: Vec<reyvec_sdf::shape3d::Shape3>,
    pub morphing: Vec<bool>,
    /// Файлы, которые сцена прочла (модели, эффекты): за ними следит хозяин.
    pub model_files: Vec<std::path::PathBuf>,
    /// Окна с интерьером (ФИ.2в) и их готовые снимки.
    pub interiors: Vec<reyvec_interior::draw::InteriorDraw>,
}

impl SpaceLook {
    pub fn of(scene: &SpaceScene) -> Self {
        Self::with_meshes(scene, scene.frame(0.0).shapes, scene.morphing(), &[])
    }

    /// Как [`Self::of`], но формы для сеток — уже взятые: после правок скриптов сетки
    /// не строятся заново (так было и до Ар.5в).
    fn with_meshes(
        scene: &SpaceScene,
        mesh_shapes: Vec<reyvec_sdf::shape3d::Shape3>,
        morphing: Vec<bool>,
        bakes: &[Option<Arc<reyvec_interior::pack::RoomBake>>],
    ) -> Self {
        Self {
            camera: scene.camera,
            home_camera: scene.home_camera(),
            compute: scene.compute,
            haze: scene.haze,
            culling_off: scene.culling_off,
            view_culling_off: scene.view_culling_off,
            materials: scene.materials.clone(),
            textures: scene.textures.clone(),
            bricks: scene.bricks.clone(),
            screens: scene.screens.clone(),
            effects: scene.effects.clone(),
            moving_count: scene.moving_count(),
            object_count: scene.object_count(),
            bulbs: scene.bulb_shapes().iter().flatten().count(),
            has_held_screen: scene.has_held_screen(),
            mesh_shapes,
            morphing,
            model_files: scene.model_files.clone(),
            interiors: crate::interiors::draws(&scene.interiors, bakes),
        }
    }
}

/// Где предмет, за которым едет эффект, и его поворот (нет — эффект стоит сам).
pub type FxPose = Option<(Vec3, Mat3)>;

/// Сцена «3D» к кадру: что рисовать ([`SpaceStage::draw`]).
#[derive(Clone, Debug, Default)]
pub struct SpaceDraw {
    pub look: Arc<SpaceLook>,
    /// Номер принятой сцены: новый — графика сбрасывает то, что строила для прежней.
    pub loaded: u64,
    /// Время сцены кадра.
    pub time: f32,
    pub frame: SpaceFrame,
    /// По одному на [`SpaceLook::effects`]: где предмет эффекта и спрятан ли он.
    pub fx_poses: Vec<FxPose>,
    pub fx_hidden: Vec<bool>,
    /// Формы предметов, которых в кадре нет (спрятаны скриптом), по номерам форм файла.
    pub gone: Vec<bool>,
    /// Тряска камеры сейчас, м (графика сдвигает глаз тем же [`shake_offset`]).
    pub shake: f32,
    /// Модели и середины их верха для значков (если просили [`StageView::marks`]).
    pub tops: Vec<ModelTop>,
    /// Земля треугольниками (Тр.3б, если просили [`StageView::terrain_triangles`]): набор
    /// кусков сетки для взгляда. `None` — не просили, земли нет или первый набор ещё
    /// строится.
    pub terrain_pieces: Option<Arc<crate::terrain_chunks::TerrainPieces>>,
}

/// Сцена «3D» для рисования у мира: её копию правят скрипты, кадр собирается здесь.
#[derive(Default)]
pub struct SpaceStage {
    scene: SpaceScene,
    look: Arc<SpaceLook>,
    loaded: u64,
    /// Время сцены последнего кадра: для мыши по экранам.
    time: Option<f32>,
    /// Какая сцена и с какой камерой файла рисовалась в прошлом кадре: графика ставит
    /// камеру из файла, когда запись камеры у новой сцены другая ([`Self::draw`]).
    drawn: (u64, Option<crate::space_file::CameraEntry>),
    /// Хранилище файлов игры: снимки комнат за окнами — его производные (ФИ.2в).
    assets: Option<Arc<reyvec_assets::Assets>>,
    /// По одному на окно сцены: ключ заказанных снимков и готовые снимки.
    rooms: Vec<(Option<u64>, Option<Arc<reyvec_interior::pack::RoomBake>>)>,
    /// Снимки комнат прошлой сцены по ключу: правка уровня в редакторе принимает сцену
    /// заново, и те же комнаты не снимаются второй раз.
    kept: std::collections::HashMap<u64, Arc<reyvec_interior::pack::RoomBake>>,
    /// Земля треугольниками (Тр.3б): куски земли этой сцены, пока их просят.
    terrain: Option<crate::terrain_chunks::TerrainChunker>,
}

impl SpaceStage {
    pub fn new(scene: SpaceScene) -> Self {
        let mut s = Self::default();
        s.replace(scene);
        s
    }

    /// Новая сцена вместо прежней (прежняя возвращается).
    pub fn replace(&mut self, scene: SpaceScene) -> SpaceScene {
        // Номер на всю программу: графика отличает новую сцену и от сцены другой игры.
        static LOADED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.look = Arc::new(SpaceLook::of(&scene));
        self.terrain = None;
        self.loaded = LOADED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.kept = std::mem::take(&mut self.rooms)
            .into_iter()
            .filter_map(|(key, bake)| Some((key?, bake?)))
            .collect();
        self.rooms = vec![(None, None); scene.interiors.len()];
        std::mem::replace(&mut self.scene, scene)
    }

    /// Хранилище, в котором снимаются комнаты за окнами. Без него окна не рисуются.
    pub fn set_assets(&mut self, assets: Arc<reyvec_assets::Assets>) {
        self.assets = Some(assets);
    }

    /// Заказывает снимки комнат за окнами и забирает готовые (ключи проверяются по
    /// одному, общий список готового у хранилища не трогается: его читают сетки). Пришло
    /// новое — `true`.
    fn poll_rooms(&mut self) -> bool {
        let Some(assets) = &self.assets else {
            return false;
        };
        let mut changed = false;
        for (i, w) in self.scene.interiors.iter().enumerate() {
            let Some(slot) = self.rooms.get_mut(i) else {
                break;
            };
            if slot.1.is_some() {
                continue;
            }
            let Ok(room) = &w.room else { continue };
            let key = *slot.0.get_or_insert_with(|| {
                assets.request_derived(
                    Arc::new(crate::interiors::RoomBakeDerive),
                    crate::interiors::RoomInput {
                        room: room.clone(),
                        photo: crate::interiors::BOX_PHOTO,
                    },
                    0,
                )
            });
            let ready = self
                .kept
                .get(&key)
                .cloned()
                .or_else(|| assets.derived_by_key::<crate::interiors::RoomBakeDerive>(key));
            if let Some(bake) = ready {
                slot.1 = Some(bake);
                changed = true;
            }
        }
        changed
    }

    pub fn scene(&self) -> &SpaceScene {
        &self.scene
    }

    pub fn look(&self) -> &Arc<SpaceLook> {
        &self.look
    }

    /// Общее сцены без кадра: так графика без окна узнаёт сцену до первого кадра (ей
    /// надо построить сетки форм заранее).
    pub fn look_only(&self) -> SpaceDraw {
        SpaceDraw {
            look: self.look.clone(),
            loaded: self.loaded,
            ..SpaceDraw::default()
        }
    }

    /// Время сцены последнего кадра; `None` — кадров ещё не было.
    pub fn time(&self) -> Option<f32> {
        self.time
    }

    /// Правка земли (10.17; лучи — только задетые куски). Изменилась ли земля.
    pub fn edit_terrain(&mut self, edit: &reyvec_terrain::TerrainEdit) -> bool {
        let changed = self.scene.edit_terrain(edit);
        if changed
            && let (Some(chunks), Some(map)) = (self.terrain.as_mut(), self.scene.terrain_map())
        {
            chunks.edit(edit, map);
        }
        changed
    }

    /// Кадр сцены в момент `time` при взгляде `view`. `motion` — что сделали физика и
    /// скрипты (места тел, правки, следы); без него сцена рисуется как в файле.
    pub fn draw(&mut self, time: f32, view: &StageView, motion: Option<SpaceMotion>) -> SpaceDraw {
        // Новая сцена с другой камерой файла: графика в этом кадре поставит её камеру
        // (и снимет тряску), значит и смотреть надо оттуда.
        let mut view = *view;
        if self.drawn.0 != self.loaded {
            if self.look.camera != self.drawn.1 {
                let c = self.look.home_camera;
                view.eye = c.eye;
                view.right = c.right();
                view.up = c.up();
                view.forward = c.forward();
            }
            self.drawn = (self.loaded, self.look.camera);
        }
        let view = &view;
        let scene = &mut self.scene;
        scene.plane_shadows = view.plane_shadows;
        scene.models_per_frame = view.models_per_frame;
        let shake = motion.as_ref().map_or(0.0, |m| m.shake);
        let eye = if view.shake && shake > 0.0 {
            view.eye + shake_offset(view.right, view.up, view.clock, shake)
        } else {
            view.eye
        };
        scene.set_view(eye);
        scene.set_hand(Hand {
            eye,
            turn: Mat3::from_cols(view.right, view.up, -view.forward),
            lift: view.lift,
            face: view.face,
            aspect: view.aspect,
        });
        let mut fx_poses = Vec::new();
        let mut fx_hidden = Vec::new();
        let mut look_changed = self.poll_rooms();
        let scene = &mut self.scene;
        let (frame, gone) = match motion {
            Some(game) => {
                // Правки земли из скриптов (10.17): поток уже перестроил свою физику,
                // рисование повторяет их у себя.
                for edit in &game.terrain_edits {
                    if scene.edit_terrain(edit)
                        && let (Some(chunks), Some(map)) =
                            (self.terrain.as_mut(), scene.terrain_map())
                    {
                        chunks.edit(edit, map);
                    }
                }
                // Правки сеток блоков (Кб.8): детали раскладываются так же, как у физики.
                for edit in &game.block_edits {
                    match scene.edit_blocks(edit) {
                        Ok(changed) => look_changed |= changed,
                        Err(e) => tracing::warn!("Блоки не перестроились: {e}"),
                    }
                }
                // Следы из скриптов (Мт.8/9): дырки и пятна на предметах.
                for m in &game.marks {
                    match scene.mark(m, time, &game.places) {
                        Ok(()) => look_changed = true,
                        Err(e) => tracing::warn!("Скрипт 3D: {e}"),
                    }
                }
                // Модели, которые ведёт мир (Жн.25: герой-модель).
                scene.set_mesh_places(&game.meshes);
                let mut frame = scene.frame_with(time, &game.places);
                if !scene.effects.is_empty() {
                    fx_poses = scene.effect_poses(time, &game.places);
                    fx_hidden = scene
                        .effects
                        .iter()
                        .map(|e| e.object.is_some_and(|o| game.hidden.contains(&o)))
                        .collect();
                }
                // Спрятанное скриптом (С.6) в кадр не идёт.
                let gone = frame.remove_objects(&game.hidden);
                // Свет ламп дальних частей уровня (Ур.13б) — тоже.
                frame.remove_lamps(&game.hidden_lamps);
                // Текущая вода (10.20): последняя карта верха воды от потока.
                frame.flow = game.flow;
                (frame, gone)
            }
            None => {
                if !scene.effects.is_empty() {
                    fx_poses = scene.effect_poses(time, &[]);
                }
                let mut frame = scene.frame(time);
                // Без логики игры копии состояний (Сс.4) не видны.
                let gone = frame.remove_objects(&scene.start_hidden());
                (frame, gone)
            }
        };
        let tops = view
            .marks
            .map(|prefix| scene.model_tops_named(time, prefix))
            .unwrap_or_default();
        if look_changed {
            let old = &self.look;
            let bakes: Vec<_> = self.rooms.iter().map(|r| r.1.clone()).collect();
            self.look = Arc::new(SpaceLook::with_meshes(
                &self.scene,
                old.mesh_shapes.clone(),
                old.morphing.clone(),
                &bakes,
            ));
        }
        self.time = Some(time);
        // Земля треугольниками (Тр.3б): куски строятся, пока их просят; без просьбы память
        // кусков отдаётся.
        let terrain_pieces = match (view.terrain_triangles, self.scene.terrain_map()) {
            (true, Some(map)) => self
                .terrain
                .get_or_insert_with(|| crate::terrain_chunks::TerrainChunker::new(map))
                .update(view.eye, frame.terrain.as_ref()),
            _ => {
                self.terrain = None;
                None
            }
        };
        SpaceDraw {
            look: self.look.clone(),
            loaded: self.loaded,
            time,
            frame,
            fx_poses,
            fx_hidden,
            gone,
            shake,
            tops,
            terrain_pieces,
        }
    }

    /// Экран интерфейса в мире под лучом из `origin` по `dir` в последнем кадре (И.7б):
    /// имя экрана и точка на его картинке в пикселях.
    pub fn screen_at(&self, origin: Vec3, dir: Vec3) -> Option<(String, [f32; 2])> {
        let hit = self.hit(origin, dir)?;
        let s = &self.scene.screens[hit.screen];
        let px = [
            hit.uv[0] * s.pixels[0] as f32,
            hit.uv[1] * s.pixels[1] as f32,
        ];
        Some((s.key.clone(), px))
    }

    /// Где экран под лучом в последнем кадре: для «поднести к лицу» (И.7в).
    pub fn screen_face_at(&self, origin: Vec3, dir: Vec3) -> Option<ScreenFace> {
        let hit = self.hit(origin, dir)?;
        self.scene.screen_face(hit.screen, self.time?)
    }

    fn hit(&self, origin: Vec3, dir: Vec3) -> Option<ScreenHit> {
        self.scene.screen_at(self.time?, origin, dir)
    }

    /// Взрыв (9.15, клавиша Y) из глаза `eye` по взгляду `dir`: в двух метрах перед
    /// камерой; если взгляд встречает землю картой высот не дальше [`BLAST_REACH`]
    /// (10.17) — там и с воронкой.
    pub fn blast_spot(&self, eye: Vec3, dir: Vec3) -> BlastSpot {
        let ground = self
            .scene
            .terrain_rays()
            .and_then(|t| t.ray(eye.to_array(), dir.to_array(), BLAST_REACH).0);
        let Some(t) = ground else {
            let at = eye + dir * 2.0;
            return BlastSpot {
                at: at.to_array(),
                radius: 2.0,
                speed: 8.0,
                crater: None,
            };
        };
        let at = eye + dir * t;
        // Тела раскидывает из точки чуть над землёй: снизу их подбрасывает.
        let from = at + Vec3::Y * 0.5;
        BlastSpot {
            at: from.to_array(),
            radius: CRATER_RADIUS * 1.6,
            speed: 8.0,
            crater: Some(reyvec_terrain::TerrainEdit::Crater {
                at: [at.x, at.z],
                radius: CRATER_RADIUS,
                depth: CRATER_DEPTH,
            }),
        }
    }
}

/// Как далеко взгляд ищет землю для взрыва (10.17), м.
pub const BLAST_REACH: f32 = 120.0;
/// Радиус и глубина воронки, м.
pub const CRATER_RADIUS: f32 = 2.5;
pub const CRATER_DEPTH: f32 = 1.2;

/// Взрыв в сцене «3D» (Y): где и какой ([`SpaceStage::blast_spot`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlastSpot {
    /// Откуда раскидывает тела.
    pub at: [f32; 3],
    /// Радиус, м.
    pub radius: f32,
    /// Скорость, которую получают тела, м/с.
    pub speed: f32,
    /// Воронка в земле, если взгляд встретил землю.
    pub crater: Option<reyvec_terrain::TerrainEdit>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(eye: Vec3) -> StageView {
        StageView {
            eye,
            right: Vec3::X,
            up: Vec3::Y,
            forward: -Vec3::Z,
            lift: 0.0,
            face: 0.0,
            aspect: 16.0 / 9.0,
            clock: 0.0,
            shake: true,
            plane_shadows: false,
            models_per_frame: false,
            marks: None,
            terrain_triangles: false,
        }
    }

    /// Окна с интерьером (ФИ.2в): сцена заказывает снимки комнаты у хранилища, и когда
    /// они готовы, описание сцены для графики приходит заново — уже со снимками у окон.
    #[test]
    fn room_pictures_arrive_in_the_look() {
        let dir = std::env::temp_dir().join(format!("reyvec-stage-room-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("komnata.rspace"),
            r#"(format: "reyvec-space", version: 1,
                room: (size: (1, 1, 1), window: (min: (0.25, 0.25), size: (0.5, 0.5))),
                materials: [(name: "стены", color: (0.6, 0.5, 0.4))],
                lamps: [(at: (0.5, 0.8, -0.5), color: (1, 1, 1), power: 3, range: 4)],
                objects: [(name: "стол", material: "стены", at: (0.5, 0.2, -0.6),
                           shape: Box(size: (0.4, 0.4, 0.4)))])"#,
        )
        .unwrap();
        let level = r#"(format: "reyvec-space", version: 1,
            interiors: [(room: "komnata.rspace", at: (0, 1, 0)),
                        (room: "komnata.rspace", at: (2, 1, 0), mirror: true)])"#;
        let scene = SpaceScene::parse_in(level, Some(&dir)).unwrap();
        let mut stage = SpaceStage::default();
        stage.set_assets(reyvec_assets::Assets::new());
        stage.replace(scene);
        assert_eq!(stage.look().interiors.len(), 2);
        assert!(stage.look().interiors.iter().all(|w| w.bake.is_none()));
        let started = std::time::Instant::now();
        let look = loop {
            let d = stage.draw(0.0, &view(Vec3::new(0.0, 1.0, 5.0)), None);
            if d.look.interiors.iter().all(|w| w.bake.is_some()) {
                break d.look;
            }
            assert!(
                started.elapsed().as_secs() < 120,
                "снимки комнаты не пришли"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        // Одна комната — одни снимки на оба окна.
        let (a, b) = (&look.interiors[0], &look.interiors[1]);
        assert!(Arc::ptr_eq(
            a.bake.as_ref().unwrap(),
            b.bake.as_ref().unwrap()
        ));
        assert!(b.mirror && !a.mirror);
        assert_eq!(a.bake.as_ref().unwrap().size, Vec3::ONE);
        // Уровень приняли заново (правка в редакторе): снимки те же, сразу в первом кадре.
        stage.replace(SpaceScene::parse_in(level, Some(&dir)).unwrap());
        let d = stage.draw(0.0, &view(Vec3::new(0.0, 1.0, 5.0)), None);
        let again = d.look.interiors[0].bake.as_ref().expect("снимки сразу");
        assert!(Arc::ptr_eq(again, a.bake.as_ref().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Без физики кадр — как у самой сцены; номер сцены новый при каждом приёме.
    #[test]
    fn draw_without_motion_is_the_scene_frame() {
        let scene = SpaceScene::parse(crate::space_file::EXAMPLE).unwrap();
        let expected = scene.frame(1.5);
        let mut stage = SpaceStage::new(scene.clone());
        let d = stage.draw(1.5, &view(Vec3::new(0.0, 2.0, 6.0)), None);
        assert_eq!(d.frame.shapes, expected.shapes);
        assert_eq!(d.time, 1.5);
        assert_eq!(stage.time(), Some(1.5));
        assert_eq!(d.look.object_count, scene.object_count());
        let first = d.loaded;
        stage.replace(scene);
        let d = stage.draw(1.5, &view(Vec3::ZERO), None);
        assert_ne!(d.loaded, first);
    }

    /// Новая сцена с камерой в файле: первый кадр смотрит уже из неё (графика в этом
    /// кадре ставит камеру файла), дальше — откуда говорит графика.
    #[test]
    fn new_scene_camera_is_used_in_its_first_frame() {
        let text = r#"(format: "reyvec-space", version: 1,
            camera: Some((eye: (1.0, 2.0, 3.0), look_at: (0.0, 0.0, 0.0))),
            materials: [(name: "м", color: (0.5, 0.5, 0.5))],
            objects: [(name: "шар", material: "м", at: (0.0, 0.0, 0.0),
                shape: Sphere(radius: 1.0))])"#;
        let mut stage = SpaceStage::new(SpaceScene::parse(text).unwrap());
        let far = Vec3::new(50.0, 0.0, 0.0);
        stage.draw(0.0, &view(far), None);
        assert_eq!(stage.scene().hand.eye, Vec3::new(1.0, 2.0, 3.0));
        stage.draw(0.0, &view(far), None);
        assert_eq!(stage.scene().hand.eye, far);
    }

    /// Земля треугольниками (Тр.3б): куски строятся в фоне, только пока их просят;
    /// правка земли даёт новый набор.
    #[test]
    fn terrain_pieces_come_only_when_asked() {
        let text = r#"(format: "reyvec-space", version: 1,
            materials: [(name: "трава", color: (0.3, 0.6, 0.2))],
            terrain: (land: (chunks: (1, 1), step: 2.0, shape: Flat(height: 1.5)),
                layers: [(material: "трава")]),
            objects: [])"#;
        let mut stage = SpaceStage::new(SpaceScene::parse(text).unwrap());
        let eye = Vec3::new(0.0, 4.0, 0.0);
        assert!(stage.draw(0.0, &view(eye), None).terrain_pieces.is_none());
        let asked = StageView {
            terrain_triangles: true,
            ..view(eye)
        };
        let wait = |stage: &mut SpaceStage, after: u64| {
            for _ in 0..18000 {
                if let Some(p) = stage.draw(0.0, &asked, None).terrain_pieces
                    && p.generation > after
                {
                    return p;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("куски земли не построились за 3 минуты");
        };
        let first = wait(&mut stage, 0);
        assert!(first.triangles > 0);
        let crater = reyvec_terrain::TerrainEdit::Crater {
            at: [0.0, 0.0],
            radius: 4.0,
            depth: 2.0,
        };
        assert!(stage.edit_terrain(&crater));
        let dug = wait(&mut stage, first.generation);
        let deep = dug
            .pieces
            .iter()
            .flat_map(|p| &p.mesh.positions)
            .any(|v| v.y < 0.5);
        assert!(deep, "воронка в сетке земли");
        assert!(stage.draw(0.0, &view(eye), None).terrain_pieces.is_none());
    }

    /// Тряска сдвигает глаз по осям камеры.
    #[test]
    fn shake_moves_the_eye_along_camera_axes() {
        let o = shake_offset(Vec3::X, Vec3::Y, 0.0, 2.0);
        assert!((o - Vec3::new(0.0, 1.3f32.cos() * 2.0, 0.0)).length() < 1e-6);
    }
}
