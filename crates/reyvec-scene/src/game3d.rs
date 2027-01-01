//! Игра сцены «3D» (шаг Д.3б, `docs/engine-modules.md`): физика и логика в своём потоке
//! ([`SpaceLogic`]), ошибка файла, ходьба человечком, кнопки, взрывы и правки земли.
//!
//! Раньше всё это жило в графике (`Demo` в `reyvec-gpu`). Теперь графика держит только
//! то, что рисует, — описание сцены [`SpaceScene`], — и каждый кадр берёт у игры места
//! предметов, правки земли и карту воды ([`SpaceMotion`]).

use reyvec_space::{SpaceDraw, SpaceMotion, SpaceScene, SpaceStage, StageView};
use reyvec_terrain::TerrainEdit;

use crate::space_logic::SpaceLogic;
use crate::space_physics::{Event3, SpaceDebug, SpacePhysics, SpacePhysicsStats};

/// Камера за плечом не подходит к стене ближе этого, м.
const BOOM_PAD: f32 = 0.25;
/// И к голове героя ближе этого, м (иначе она в нём).
const BOOM_MIN: f32 = 0.4;

/// Камера за плечом героя (Жн.23): от головы `head` назад по взгляду `forward` на
/// `want` метров; `free` — сколько метров назад свободно (луч к стене): камера встаёт
/// перед стеной, а не за ней.
pub fn shoulder_eye(head: [f32; 3], forward: [f32; 3], want: f32, free: Option<f32>) -> [f32; 3] {
    eye_behind(head, forward, boom_length(want, free))
}

/// Сколько метров от головы до камеры: `want`, но перед стеной и не в голове.
pub fn boom_length(want: f32, free: Option<f32>) -> f32 {
    free.map_or(want, |free| (free - BOOM_PAD).min(want))
        .max(BOOM_MIN.min(want))
}

fn eye_behind(head: [f32; 3], forward: [f32; 3], d: f32) -> [f32; 3] {
    let f = glam::Vec3::from(forward).normalize_or(glam::Vec3::NEG_Z);
    (glam::Vec3::from(head) - f * d).to_array()
}

/// Как быстро камера отъезжает обратно, когда стена ушла, 1/с: за ~0.3 с почти вся
/// дорога.
const BOOM_EASE: f32 = 10.0;

/// Плавная камера (Жн.23): к стене — сразу (иначе она за стеной), от стены и после
/// колеса — плавно, за доли секунды, а не скачком. `prev` — длина прошлого кадра.
pub fn ease_boom(prev: Option<f32>, target: f32, dt: f32) -> f32 {
    match prev {
        Some(p) if p < target => p + (target - p) * (1.0 - (-BOOM_EASE * dt.max(0.0)).exp()),
        _ => target,
    }
}

/// За сколько секунд камера примерно переходит к расстоянию новой зоны.
const ZONE_EASE: f32 = 2.5;

/// Зоны камеры (Жн.15 в 3D): расстояние и высота плавно идут к зоне, где герой, за
/// доли секунды, без скачка на границе.
pub fn ease_zone(prev: Option<(f32, f32)>, target: (f32, f32), dt: f32) -> (f32, f32) {
    let Some(p) = prev else { return target };
    let k = 1.0 - (-ZONE_EASE * dt.max(0.0)).exp();
    (p.0 + (target.0 - p.0) * k, p.1 + (target.1 - p.1) * k)
}

/// Сколько кадр ведомых часов ждёт физику 3D (Бп.1).
const LOCKSTEP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Имя файла для ошибки: только имя, путь целиком длинный (он виден в панели рядом).
fn file_name(file: &std::path::Path) -> String {
    file.file_name()
        .unwrap_or(file.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Игра сцены «3D»: поток физики и логики, если в сцене есть тела (или человечек
/// попросил мир столкновений), и ошибка последнего файла.
#[derive(Default)]
pub struct Game3d {
    logic: Option<SpaceLogic>,
    /// Хранилище файлов (Ар.4а): модели сцен 3D разбираются один раз, пока не
    /// поменялись на диске. Создаётся при первой загрузке.
    assets: Option<std::sync::Arc<reyvec_assets::Assets>>,
    error: Option<String>,
    /// Файл сцены, если хозяин его знает (Ар.7б): ошибка начинается с его имени.
    file: Option<std::path::PathBuf>,
    /// Ящик объёма на почте частей мира (шаг С.2): его получает каждая новая физика.
    mail: Option<crate::bridge::Mailbox>,
    /// Лист стоит в объёме (С.3): физике уходит связь, и строится она даже без тел.
    sheet: Option<crate::SheetLink>,
    /// Герой от третьего лица последней принятой сцены (Жн.23).
    hero: Option<reyvec_space::Hero3Entry>,
    /// Камеры уровня последней принятой сцены (Кам.1).
    cameras: Vec<reyvec_space::Camera3Entry>,
    /// Название последней принятой сцены для игрока.
    title: Option<String>,
    /// Длина «палки» камеры за плечом прошлого кадра (Жн.23, [`ease_boom`]).
    boom_len: Option<f32>,
    /// Расстояние и высота камеры зон прошлого кадра (Жн.15 в 3D, [`ease_zone`]).
    zone_cam: Option<(f32, f32)>,
    /// Ведомые часы (Бп.1): кадр ждёт, пока физика догонит его время.
    lockstep: bool,
    /// Акустика последней принятой сцены и её зоны (Зф.2).
    acoustics: reyvec_frame::Acoustics,
    sound_zones: Vec<reyvec_space::SoundZone3>,
    /// Вода с волнами сцены (10.19): под ней звуки глухие (Зф.2).
    sea: Option<reyvec_terrain::Sea>,
    /// Копия сцены для рисования (Ар.5в): графика получает от неё готовый кадр
    /// ([`Self::draw`]), сама сцену не держит.
    stage: Option<SpaceStage>,
    /// Сцена, которую подменила проверка кадров ([`Self::draw_other`]): её вернёт
    /// [`Self::draw_back`].
    drawn_before: Option<SpaceScene>,
}

impl Game3d {
    pub fn new() -> Self {
        Self::default()
    }

    /// Читает файл сцены «3D» (пути к моделям — от папки `dir`) и принимает его
    /// ([`Self::accept`]): `true`, если всё прочлось и физика собралась — тогда сцена
    /// рисуется с этого кадра ([`Self::draw`]). Иначе рисуется прежняя, текст ошибки в
    /// [`Self::error`]. Шаг Д.7в: файл читает мир, графика получает готовый кадр.
    pub fn load(&mut self, text: &str, dir: Option<&std::path::Path>) -> bool {
        let assets = self.assets();
        self.loaded(SpaceScene::parse_with(text, dir, Some(&assets)))
    }

    /// Хранилище файлов игры 3D (Ар.4а): его же берёт фоновое чтение сцены хозяина.
    pub fn assets(&mut self) -> std::sync::Arc<reyvec_assets::Assets> {
        self.assets
            .get_or_insert_with(reyvec_assets::Assets::new)
            .clone()
    }

    /// Как [`Self::load`], но файл уже прочитан (в фоновом потоке, пока окно рисует
    /// ход загрузки): принимает ответ [`SpaceScene::parse_with`].
    pub fn loaded(&mut self, parsed: Result<SpaceScene, String>) -> bool {
        let space = match parsed {
            Ok(space) => space,
            Err(e) => {
                self.reject(e);
                return false;
            }
        };
        tracing::info!(
            "Сцена 3D из файла: предметов {}, моделей {}",
            space.object_count(),
            space.mesh_count()
        );
        for note in &space.notes {
            tracing::info!("Сцена 3D: {note}");
        }
        if !self.accept(&space) {
            return false;
        }
        self.set_drawn(space);
        // Модели прежней сцены, которых новая не взяла, хранилищу больше не нужны (Ар.4г).
        if let Some(assets) = &self.assets {
            let gone = reyvec_space::models::forget_unused(assets)
                + assets.forget_unused_files::<reyvec_sdf::shape_model::ModelLoader>();
            if gone > 0 {
                tracing::info!("Сцена 3D: хранилище забыло моделей {gone}");
            }
        }
        true
    }

    /// Сцена для рисования без новой физики: так проверка кадров подменяет её на время
    /// (правка уровня — кадр «до»). Прежняя возвращается.
    pub fn set_drawn(&mut self, space: SpaceScene) -> Option<SpaceScene> {
        let assets = self.assets();
        let had = self.stage.is_some();
        let stage = self.stage.get_or_insert_with(SpaceStage::default);
        // Снимки комнат за окнами (ФИ.2в) — производные хранилища.
        stage.set_assets(assets);
        let old = stage.replace(space);
        had.then_some(old)
    }

    /// Проверка кадров (правка уровня — кадр «до»): рисовать сцену из текста `text` без
    /// новой физики, пока не позовут [`Self::draw_back`]. `false` — текст не прочёлся, рисуется
    /// прежняя. Графика формат сцены не знает (Ар.5д), поэтому просит текстом.
    pub fn draw_other(&mut self, text: &str, dir: Option<&std::path::Path>) -> bool {
        match SpaceScene::parse_in(text, dir) {
            Ok(space) => {
                let old = self.set_drawn(space);
                if self.drawn_before.is_none() {
                    self.drawn_before = old;
                }
                true
            }
            Err(e) => {
                tracing::warn!("Сцена 3D для проверки кадров: {e}");
                false
            }
        }
    }

    /// Вернуть сцену, которую подменил [`Self::draw_other`].
    pub fn draw_back(&mut self) {
        if let Some(space) = self.drawn_before.take() {
            self.set_drawn(space);
        }
    }

    /// Копия сцены для рисования (Ар.5в). `None` — сцену ещё не принимали.
    pub fn stage(&self) -> Option<&SpaceStage> {
        self.stage.as_ref()
    }

    /// Общее сцены для рисования без кадра ([`SpaceStage::look_only`]).
    pub fn look_only(&self) -> Option<SpaceDraw> {
        self.stage.as_ref().map(SpaceStage::look_only)
    }

    pub fn stage_mut(&mut self) -> Option<&mut SpaceStage> {
        self.stage.as_mut()
    }

    /// Кадр сцены для графики в момент `time` при взгляде `view`: физика шагает к нему
    /// ([`Self::frame`]), скрипты правят копию для рисования, и она собирает кадр.
    /// `None` — сцены ещё нет.
    pub fn draw(&mut self, time: f32, view: &StageView) -> Option<SpaceDraw> {
        let motion = self.frame(time);
        Some(self.stage.as_mut()?.draw(time, view, motion))
    }

    /// Как [`Self::ensure`], по сцене, которая рисуется; `time` — время её последнего
    /// кадра.
    pub fn ensure_drawn(&mut self) -> Result<(), String> {
        let stage = self
            .stage
            .take()
            .ok_or_else(|| "сцена не готова".to_string())?;
        let done = self.ensure(stage.scene(), stage.time());
        self.stage = Some(stage);
        done
    }

    /// Новая сцена из файла: физика заново, предметы с телом снова на местах из файла.
    /// Ошибка — старая игра остаётся, текст ошибки в [`Self::error`]; вернёт `false`.
    pub fn accept(&mut self, space: &SpaceScene) -> bool {
        let built = if self.sheet.is_some() || space.hero.is_some() {
            SpacePhysics::build(space).map(Some)
        } else {
            SpacePhysics::new(space)
        };
        let mut physics = match built {
            Ok(p) => p,
            Err(e) => {
                self.reject(e);
                return false;
            }
        };
        if let Some(p) = &physics {
            let st = p.stats();
            tracing::info!(
                "Физика 3D: тел {}, неподвижных частей {} (сеток {})",
                st.bodies,
                st.fixed,
                st.meshes
            );
        }
        if let Some(p) = &mut physics {
            p.set_mailbox(self.mail.clone());
            p.set_sheet(self.sheet.clone());
            // Герой от третьего лица (Жн.23): сцена открывается сразу ходьбой.
            if let Some(h) = &space.hero {
                p.start_walk([h.at[0], h.at[1] + crate::space_physics::EYE_HEIGHT, h.at[2]]);
            }
        }
        self.logic = physics.map(SpaceLogic::start);
        self.hero = space.hero.clone();
        self.cameras = space.cameras.clone();
        self.title = space.title.clone();
        self.acoustics = space.acoustics;
        self.sound_zones = space.sound_zones.clone();
        self.sea = space.terrain_rays().and_then(|r| r.sea());
        self.boom_len = None;
        self.error = None;
        true
    }

    /// Ящик объёма на почте частей мира (шаг С.2): провода к листам и обратно. Действует
    /// для физики, собранной после вызова.
    pub fn set_mailbox(&mut self, mail: crate::bridge::Mailbox) {
        self.mail = Some(mail);
    }

    /// Лист стоит в объёме (С.3): физика объёма отдаёт ему сечение. Действует со
    /// следующей принятой сцены (файл уровня задаётся до загрузки сцен).
    pub fn set_sheet_link(&mut self, link: Option<crate::SheetLink>) {
        self.sheet = link;
    }

    /// Какой файл сейчас читается (Ар.7б): его имя встаёт в начало ошибки. `None` — текст
    /// пришёл не из файла (редактор отдаёт несохранённое) или файл неизвестен.
    pub fn set_file(&mut self, file: Option<std::path::PathBuf>) {
        self.file = file;
    }

    /// Файл сцены не принят (не прочёлся или физика не собралась): игра прежняя.
    pub fn reject(&mut self, error: String) {
        let error = match &self.file {
            Some(file) => format!("{}: {error}", file_name(file)),
            None => error,
        };
        tracing::warn!("Файл сцены 3D не принят: {error}");
        self.error = Some(error);
    }

    /// Ошибка последнего файла сцены «3D».
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Физика есть; сцене без тел она строится тут же (неподвижный мир из форм) — для
    /// ходьбы и отладочного показа. `time` — время сцены, если она сейчас рисуется.
    pub fn ensure(&mut self, space: &SpaceScene, time: Option<f32>) -> Result<(), String> {
        if self.logic.is_none() {
            let started = std::time::Instant::now();
            let mut p = SpacePhysics::build(space)?;
            p.set_mailbox(self.mail.clone());
            p.set_sheet(self.sheet.clone());
            let st = p.stats();
            tracing::info!(
                "Физика 3D по запросу: неподвижных частей {} (сеток {}), {:.0} мс",
                st.fixed,
                st.meshes,
                started.elapsed().as_secs_f64() * 1000.0
            );
            let logic = SpaceLogic::start(p);
            if let Some(time) = time {
                logic.set_clock(f64::from(time));
            }
            self.logic = Some(logic);
        }
        Ok(())
    }

    /// Ведомые часы (Бп.1, прогон быстрее жизни): кадр [`Self::frame`] ждёт, пока поток
    /// прошагает до его времени. Без них поток догоняет часы, когда успеет.
    pub fn set_lockstep(&mut self, on: bool) {
        self.lockstep = on;
    }

    /// Есть ли поток физики.
    pub fn running(&self) -> bool {
        self.logic.is_some()
    }

    /// Время сцены `time` (с): поток шагает, пока не догонит его (стоп-кадр и
    /// замедление — тоже по нему). Без физики — `None`, графика рисует сцену из файла.
    pub fn frame(&self, time: f32) -> Option<SpaceMotion> {
        let logic = self.logic.as_ref()?;
        logic.set_clock(f64::from(time));
        if self.lockstep && !logic.wait_clock(f64::from(time), LOCKSTEP_WAIT) {
            tracing::warn!("Физика 3D не успела за кадром ведомых часов");
        }
        Some(SpaceMotion {
            terrain_edits: logic.take_terrain_edits(),
            block_edits: logic.take_block_edits(),
            marks: logic.take_marks(),
            places: logic.places(f64::from(time)),
            hidden: logic.hidden(),
            hidden_lamps: logic.hidden_lamps(),
            shake: logic.shake(),
            flow: logic.flow(),
            meshes: logic.mesh_places(f64::from(time)),
        })
    }

    /// Ходит ли человечек (9.17).
    pub fn walking(&self) -> bool {
        self.logic.as_ref().is_some_and(SpaceLogic::walking)
    }

    /// Человечек встаёт в точке `eye` (глаза).
    pub fn start_walk(&mut self, eye: [f32; 3]) {
        self.boom_len = None;
        self.zone_cam = None;
        if let Some(l) = &self.logic {
            l.start_walk(eye);
        }
    }

    /// Человечек уходит, камера снова летает.
    pub fn stop_walk(&self) {
        if let Some(l) = &self.logic {
            l.stop_walk();
        }
    }

    /// Куда идёт человечек (м/с вдоль земли) и прыгнуть ли.
    pub fn walk(&self, wish: [f32; 3], jump: bool) {
        if let Some(l) = &self.logic {
            l.walk(wish, jump);
        }
    }

    /// Герой от третьего лица сцены (Жн.23), если он в ней есть.
    pub fn hero(&self) -> Option<&reyvec_space::Hero3Entry> {
        self.hero.as_ref()
    }

    /// Камеры уровня сцены (Кам.1).
    pub fn cameras(&self) -> &[reyvec_space::Camera3Entry] {
        &self.cameras
    }

    /// Камера уровня, которую включил скрипт (Кам.1): имя и время перехода.
    pub fn shot(&self) -> Option<(String, Option<f32>)> {
        self.logic.as_ref()?.shot()
    }

    /// Расстояние и высота камеры за плечом на этот кадр (Жн.15 в 3D): по зоне, где
    /// глаза человечка `eye`, плавно. Героя нет — `None`.
    pub fn hero_camera(&mut self, eye: [f32; 3], dt: f32) -> Option<(f32, f32)> {
        let h = self.hero.as_ref()?;
        let feet = [eye[0], eye[1] - crate::space_physics::EYE_HEIGHT, eye[2]];
        let cam = ease_zone(self.zone_cam, h.camera_at(feet), dt);
        self.zone_cam = Some(cam);
        Some(cam)
    }

    /// Что слышно там, где уши `ear` во время сцены `time` (Зф.2): уши под водой с
    /// волнами — глухо; иначе самая маленькая зона акустики, где они; вне зон —
    /// акустика сцены (выбор скрипта `scene.acoustics` или файл).
    pub fn acoustics(&self, ear: [f32; 3], time: f32) -> reyvec_frame::Acoustics {
        let wet = self
            .sea
            .as_ref()
            .is_some_and(|sea| ear[1] < sea.height(ear[0], ear[2], time, 0.0));
        if wet {
            return reyvec_frame::Acoustics::UNDERWATER;
        }
        let script = self.logic.as_ref().and_then(SpaceLogic::script_acoustics);
        let base = script.unwrap_or(self.acoustics);
        reyvec_space::SoundZone3::pick(&self.sound_zones, ear, base)
    }

    /// Название сцены для игрока (`title` файла).
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Свободные метры от головы героя по `dir` (камера за плечом, Жн.23); `lift` —
    /// насколько голова выше глаз человечка.
    pub fn boom(&self, dir: [f32; 3], max: f32, lift: f32) -> Option<f32> {
        self.logic.as_ref()?.boom(dir, max, lift)
    }

    /// Камера за плечом на этот кадр (Жн.23): как [`shoulder_eye`], но отъезжает от
    /// стены плавно ([`ease_boom`]).
    pub fn shoulder(
        &mut self,
        head: [f32; 3],
        forward: [f32; 3],
        want: f32,
        free: Option<f32>,
        dt: f32,
    ) -> [f32; 3] {
        let d = ease_boom(self.boom_len, boom_length(want, free), dt);
        self.boom_len = Some(d);
        eye_behind(head, forward, d)
    }

    /// Где глаза человечка на время `time`; `None` — не ходим.
    pub fn walker_eye(&self, time: f32) -> Option<[f32; 3]> {
        self.logic.as_ref()?.walker_eye(f64::from(time))
    }

    /// Взрыв: тела в радиусе `radius` разлетаются со скоростью до `speed`. Сколько тел
    /// задело; `None` — физики нет.
    pub fn blast(&self, at: [f32; 3], radius: f32, speed: f32) -> Option<usize> {
        Some(self.logic.as_ref()?.blast(at, radius, speed))
    }

    /// Правка земли в мире физики (графика правит свою копию сама).
    pub fn edit_terrain(&self, edit: TerrainEdit) {
        if let Some(l) = &self.logic {
            l.edit_terrain(edit);
        }
    }

    /// Нажать кнопку на луче взгляда (9.17б): имя нажатой кнопки.
    pub fn press(&self, eye: [f32; 3], dir: [f32; 3]) -> Option<String> {
        self.logic.as_ref()?.press(eye, dir)
    }

    /// Здоровье героя (Жн.16 в 3D): сейчас и полное; `None` — неуязвим.
    pub fn hero_health(&self) -> Option<(u32, u32)> {
        self.logic.as_ref()?.hero_health()
    }

    /// «Место» рядом с героем (Жн.5 в 3D): что там сделать.
    pub fn near_spot(&self) -> Option<String> {
        self.logic.as_ref()?.near_spot()
    }

    /// E у «Места» рядом с героем: имя предмета и надпись.
    pub fn use_spot(&self) -> Option<(String, String)> {
        self.logic.as_ref()?.use_spot()
    }

    /// Удар героя (Жн.16 в 3D): сколько врагов задело.
    pub fn strike(&self) -> usize {
        self.logic.as_ref().map_or(0, SpaceLogic::strike)
    }

    /// Рывок героя (Жн.24): `false` — рывка нет (закрыт или только что был).
    pub fn dash(&self) -> bool {
        self.logic.as_ref().is_some_and(SpaceLogic::dash)
    }

    /// Звуки из скриптов с прошлого вызова (С.6в).
    pub fn take_cues(&self) -> Vec<crate::GameEvent> {
        self.logic
            .as_ref()
            .map(SpaceLogic::take_cues)
            .unwrap_or_default()
    }

    /// Сигналы кнопок и дверей с прошлого вызова (9.17б).
    pub fn take_events(&self) -> Vec<Event3> {
        self.logic
            .as_ref()
            .map(SpaceLogic::take_events)
            .unwrap_or_default()
    }

    /// Отладочный показ (9.19) около `eye`; физика должна быть ([`Self::ensure`]).
    pub fn debug_view(&self, eye: [f32; 3], radius: f32) -> Result<SpaceDebug, String> {
        Ok(self
            .logic
            .as_ref()
            .ok_or("нет физики")?
            .debug_view(eye, radius))
    }

    /// Отладочный показ выключен: поток перестаёт его собирать.
    pub fn debug_off(&self) {
        if let Some(l) = &self.logic {
            l.debug_off();
        }
    }

    /// Числа физики, если она есть.
    pub fn stats(&self) -> Option<SpacePhysicsStats> {
        self.logic.as_ref().map(SpaceLogic::stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(objects: &str) -> SpaceScene {
        let text = format!(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                objects: [
                    (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                    {objects}
                ])"#
        );
        SpaceScene::parse(&text).expect("сцена")
    }

    /// Жн.15 в 3D: камера идёт к расстоянию зоны плавно, а не скачком, и приходит к нему.
    #[test]
    fn zone_camera_moves_smoothly() {
        assert_eq!(ease_zone(None, (3.0, 1.4), 0.016), (3.0, 1.4));
        let one = ease_zone(Some((5.0, 1.5)), (3.0, 1.5), 1.0 / 60.0);
        assert!(one.0 < 5.0 && one.0 > 4.8, "{one:?}");
        let mut cam = Some((5.0, 1.5));
        for _ in 0..180 {
            cam = Some(ease_zone(cam, (3.0, 1.5), 1.0 / 60.0));
        }
        assert!((cam.unwrap().0 - 3.0).abs() < 0.01, "{cam:?}");
    }

    /// Жн.23: сцена с героем открывается ходьбой; тело героя едет за ним и смотрит,
    /// куда он идёт; луч камеры за плечом упирается в стену.
    #[test]
    fn hero_scene_walks_at_once_and_the_camera_stays_before_walls() {
        let space = SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                hero: (at: (0.0, 0.0, 0.0), body: "кукла", distance: 4.0),
                objects: [
                    (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                    (name: "стена", material: "м", at: (0.0, 1.0, -2.0), shape: Box(size: (6.0, 4.0, 0.2))),
                    (name: "кукла", material: "м", shape: Box(size: (0.2, 0.8, 0.2))),
                ])"#,
        )
        .expect("сцена");
        let mut game = Game3d::new();
        assert!(game.accept(&space));
        assert!(game.walking(), "сцена с героем — сразу ходьба");
        assert_eq!(game.hero().map(|h| h.distance), Some(4.0));
        // Идём к +X: тело героя едет за ним и поворачивается на 90°.
        let mut place = None;
        let mut free = None;
        for i in 1..=40 {
            game.walk([2.0, 0.0, 0.0], false);
            std::thread::sleep(std::time::Duration::from_millis(4));
            let t = i as f32 / 60.0;
            if let Some(m) = game.frame(t) {
                place = m.places.into_iter().find(|p| p.object == 2);
            }
            free = game.boom([0.0, 0.0, -1.0], 4.0, -0.1);
        }
        let place = place.expect("тело героя в кадре");
        assert!(place.at[0] > 0.5, "тело героя ушло вслед: {:?}", place.at);
        assert!(
            (place.turn[1] - 90.0).abs() < 1.0,
            "лицом по ходу: {:?}",
            place.turn
        );
        // Стена в 1.9 м за спиной: камера встаёт перед ней.
        let free = free.expect("луч камеры");
        assert!(free < 2.0, "свободно {free} м");
        let eye = shoulder_eye([0.0, 1.5, 0.0], [0.0, 0.0, 1.0], 4.0, Some(free));
        assert!(
            eye[2] > -1.9 && eye[2] < -1.0,
            "камера перед стеной: {eye:?}"
        );
        assert_eq!(
            shoulder_eye([0.0; 3], [0.0, 0.0, 1.0], 4.0, None),
            [0.0, 0.0, -4.0]
        );
    }

    /// Жн.23: к стене камера прыгает сразу, от стены отъезжает за доли секунды.
    #[test]
    fn shoulder_camera_backs_off_smoothly_but_never_through_walls() {
        let dt = 1.0 / 60.0;
        assert_eq!(ease_boom(None, 4.0, dt), 4.0, "первый кадр — сразу");
        assert_eq!(ease_boom(Some(4.0), 1.2, dt), 1.2, "к стене — сразу");
        let mut d = 1.2;
        let mut frames = 0;
        while d < 3.9 {
            d = ease_boom(Some(d), 4.0, dt);
            frames += 1;
        }
        assert!((10..40).contains(&frames), "отъезд за {frames} кадров");
        let mut game = Game3d::new();
        let a = game.shoulder([0.0; 3], [0.0, 0.0, 1.0], 4.0, Some(1.5), dt);
        let b = game.shoulder([0.0; 3], [0.0, 0.0, 1.0], 4.0, None, dt);
        assert!((a[2] + 1.25).abs() < 1e-5, "{a:?}");
        assert!(b[2] < a[2] && b[2] > -2.0, "отъехала немного: {b:?}");
    }

    const BOX: &str = r#"(name: "ящик", material: "м", at: (0.0, 2.0, 0.0), shape: Box(size: (0.5, 0.5, 0.5)), body: (density: 200.0))"#;

    #[test]
    fn a_scene_with_bodies_starts_physics_and_gives_places() {
        let space = scene(BOX);
        let mut game = Game3d::new();
        assert!(game.accept(&space));
        assert!(game.running());
        let start = game.frame(0.0).expect("физика").places;
        let mut later = Vec::new();
        for i in 1..=120 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            later = game.frame(i as f32 / 120.0).expect("физика").places;
        }
        assert_eq!(start.len(), later.len());
        assert!(!later.is_empty());
    }

    #[test]
    fn a_scene_without_bodies_builds_physics_only_on_request() {
        let space = scene(
            r#"(name: "куб", material: "м", at: (0.0, 1.0, 0.0), shape: Box(size: (1.0, 1.0, 1.0)))"#,
        );
        let mut game = Game3d::new();
        assert!(game.accept(&space));
        assert!(!game.running());
        assert!(game.frame(0.0).is_none());
        game.ensure(&space, Some(0.0)).expect("мир столкновений");
        assert!(game.running());
        game.start_walk([0.0, 1.7, 0.0]);
        assert!(game.walking());
        game.stop_walk();
        assert!(!game.walking());
    }

    #[test]
    fn a_rejected_file_keeps_the_old_game() {
        let space = scene(BOX);
        let mut game = Game3d::new();
        assert!(game.accept(&space));
        game.reject("сломано".into());
        assert_eq!(game.error(), Some("сломано"));
        assert!(game.running());
    }

    #[test]
    fn the_error_names_the_scene_file() {
        let mut game = Game3d::new();
        game.set_file(Some("уровни/склад.rspace".into()));
        assert!(!game.load(
            "(format: \"reyvec-space\",\n  version: 1,\n  objects: [,],)",
            None
        ));
        let error = game.error().expect("ошибка");
        assert!(
            error.starts_with("склад.rspace: строка 3, столбец"),
            "{error}"
        );
        game.set_file(None);
        assert!(!game.load("(format: \"нет\", version: 1)", None));
        assert_eq!(
            game.error(),
            Some("format: \"нет\", а нужен \"reyvec-space\"")
        );
    }
}
