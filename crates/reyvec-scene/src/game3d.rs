//! Игра сцены «3D» (шаг Д.3б, `docs/engine-modules.md`): физика и логика в своём потоке
//! ([`SpaceLogic`]), ошибка файла, ходьба человечком, кнопки, взрывы и правки земли.
//!
//! Раньше всё это жило в графике (`Demo` в `reyvec-gpu`). Теперь графика держит только
//! то, что рисует, — описание сцены [`SpaceScene`], — и каждый кадр берёт у игры места
//! предметов, правки земли и карту воды ([`SpaceMotion`]).

use reyvec_space::{SpaceMotion, SpaceScene};
use reyvec_terrain::TerrainEdit;

use crate::space_logic::SpaceLogic;
use crate::space_physics::{Event3, SpaceDebug, SpacePhysics, SpacePhysicsStats};

/// Игра сцены «3D»: поток физики и логики, если в сцене есть тела (или человечек
/// попросил мир столкновений), и ошибка последнего файла.
#[derive(Default)]
pub struct Game3d {
    logic: Option<SpaceLogic>,
    error: Option<String>,
    /// Ящик объёма на почте частей мира (шаг С.2): его получает каждая новая физика.
    mail: Option<crate::bridge::Mailbox>,
    /// Лист стоит в объёме (С.3): физике уходит связь, и строится она даже без тел.
    sheet: Option<crate::SheetLink>,
}

impl Game3d {
    pub fn new() -> Self {
        Self::default()
    }

    /// Читает файл сцены «3D» (пути к моделям — от папки `dir`) и принимает его
    /// ([`Self::accept`]): сцена для рисования, если всё прочлось и физика собралась.
    /// Иначе `None` (рисуется прежняя), текст ошибки в [`Self::error`]. Шаг Д.7в: файл
    /// читает мир, графика получает готовую сцену.
    pub fn load(&mut self, text: &str, dir: Option<&std::path::Path>) -> Option<SpaceScene> {
        let space = match SpaceScene::parse_in(text, dir) {
            Ok(space) => space,
            Err(e) => {
                self.reject(e);
                return None;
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
        self.accept(&space).then_some(space)
    }

    /// Новая сцена из файла: физика заново, предметы с телом снова на местах из файла.
    /// Ошибка — старая игра остаётся, текст ошибки в [`Self::error`]; вернёт `false`.
    pub fn accept(&mut self, space: &SpaceScene) -> bool {
        let built = if self.sheet.is_some() {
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
        }
        self.logic = physics.map(SpaceLogic::start);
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

    /// Файл сцены не принят (не прочёлся или физика не собралась): игра прежняя.
    pub fn reject(&mut self, error: String) {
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

    /// Есть ли поток физики.
    pub fn running(&self) -> bool {
        self.logic.is_some()
    }

    /// Время сцены `time` (с): поток шагает, пока не догонит его (стоп-кадр и
    /// замедление — тоже по нему). Без физики — `None`, графика рисует сцену из файла.
    pub fn frame(&self, time: f32) -> Option<SpaceMotion> {
        let logic = self.logic.as_ref()?;
        logic.set_clock(f64::from(time));
        Some(SpaceMotion {
            terrain_edits: logic.take_terrain_edits(),
            places: logic.places(f64::from(time)),
            hidden: logic.hidden(),
            shake: logic.shake(),
            flow: logic.flow(),
        })
    }

    /// Ходит ли человечек (9.17).
    pub fn walking(&self) -> bool {
        self.logic.as_ref().is_some_and(SpaceLogic::walking)
    }

    /// Человечек встаёт в точке `eye` (глаза).
    pub fn start_walk(&self, eye: [f32; 3]) {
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
}
