//! Запись игры (Дт.2): что взял каждый шаг логики — нажатия, мышь, команды консоли.
//!
//! Поток логики ([`crate::logic`]) пишет запись всегда, с открытия сцены: хранится только
//! то, что поменялось, поэтому час игры — несколько тысяч строк. Команда консоли «запись»
//! кладёт её в файл `.rreplay`. Запуск `--replay <файл>` проигрывает файл без окна с
//! нуля: тот же мир из файла сцены, те же шаги — и сверяет отпечаток мира в конце
//! ([`crate::repeat::world_fingerprint`]) с записанным. Совпал — ошибку из записи можно
//! повторять сколько угодно.
//!
//! Чего запись пока не держит, и тогда она помечена прерванной: загрузку сохранения (F9),
//! смену мира с переносом героя (правка файла сцены, переход между уровнями) и мир из
//! листов и объёма (С.2): части шагают в своих потоках, их повтор — шаг Дт.4б. Почта
//! фигур земли с потоком кадра на мир не влияет и не пишется.

use crate::logic::STEP;
use crate::{DebugCommand, Pointer, SceneFile, SceneWorld, ShapeCache, ShapeLibrary};
use reyvec_game::InputFrame;
use serde::{Deserialize, Serialize};

/// Отметка формата файла записи.
pub const REPLAY_FORMAT: &str = "reyvec-replay";
/// Версия формата записи.
pub const REPLAY_VERSION: u32 = 1;
/// Окончание файла записи.
pub const REPLAY_EXT: &str = "rreplay";
/// Почему запись не годится в мире из листов и объёма (С.2): части шагают каждая в своём
/// потоке и обмениваются письмами по часам; их повтор — шаг Дт.4б.
pub const PART_OF_WORLD: &str = "мир из листов и объёма пока не повторяется (шаг Дт.4б)";

/// Больше перемен запись не держит (около суток игры): дальше она прерывается.
pub const MAX_CHANGES: usize = 2_000_000;

/// Что случилось перед шагом.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Change {
    /// Ввод с этого шага такой (пока не сменится).
    Input(InputFrame),
    /// Мышь с этого шага такая.
    Pointer(Pointer),
    /// Команда консоли перед шагом.
    Debug(DebugCommand),
}

/// Файл записи игры.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplayFile {
    pub format: String,
    pub version: u32,
    /// Имя файла сцены (как у сохранения).
    pub scene: String,
    /// Время сцены в начале записи, секунды.
    pub start: f64,
    /// Сколько шагов записано.
    pub steps: u64,
    /// Отпечаток мира после последнего шага.
    pub fingerprint: u64,
    /// Перемены: номер шага (с 1) и что поменялось перед ним.
    pub changes: Vec<(u64, Change)>,
}

impl ReplayFile {
    /// Текст файла.
    pub fn to_text(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default().depth_limit(3))
            .expect("запись игры пишется в RON")
    }

    /// Читает файл записи.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let file: Self = ron::from_str(text).map_err(|e| format!("запись игры: {e}"))?;
        if file.format != REPLAY_FORMAT {
            return Err(format!(
                "format: «{}», а нужно \"{REPLAY_FORMAT}\"",
                file.format
            ));
        }
        if file.version != REPLAY_VERSION {
            return Err(format!(
                "version {} — эта версия движка понимает запись версии {REPLAY_VERSION}",
                file.version
            ));
        }
        Ok(file)
    }
}

/// Запись, которую ведёт поток логики.
#[derive(Clone, Debug)]
pub struct Recorder {
    start: f64,
    steps: u64,
    changes: Vec<(u64, Change)>,
    input: InputFrame,
    pointer: Pointer,
    /// Почему запись больше не годится для повтора.
    broken: Option<String>,
}

impl Recorder {
    /// Новая запись: мир только что собран из файла, время сцены `start`.
    pub fn new(start: f64) -> Self {
        Self {
            start,
            steps: 0,
            changes: Vec::new(),
            input: InputFrame::default(),
            pointer: Pointer::default(),
            broken: None,
        }
    }

    /// Команда консоли перед следующим шагом.
    pub fn debug(&mut self, command: DebugCommand) {
        self.change(Change::Debug(command));
    }

    /// Ввод и мышь следующего шага; шаг сделан.
    pub fn step(&mut self, input: InputFrame, pointer: Pointer) {
        let input = input.without_stamp();
        if input != self.input {
            self.input = input;
            self.change(Change::Input(input));
        }
        if pointer != self.pointer {
            self.pointer = pointer;
            self.change(Change::Pointer(pointer));
        }
        self.steps += 1;
    }

    /// Запись больше не повторяет игру (загрузка, перенос героя в новый мир).
    pub fn break_off(&mut self, why: &str) {
        if self.broken.is_none() {
            self.broken = Some(why.to_owned());
        }
    }

    fn change(&mut self, change: Change) {
        if self.changes.len() >= MAX_CHANGES {
            self.break_off("слишком длинная");
            return;
        }
        self.changes.push((self.steps + 1, change));
    }

    /// Сколько шагов записано.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// Файл записи с отпечатком мира `world` сейчас. Прерванная запись — ошибка.
    pub fn finish(&self, scene: &str, world: &mut SceneWorld) -> Result<ReplayFile, String> {
        if let Some(why) = &self.broken {
            if why == PART_OF_WORLD {
                return Err(format!("запись не сделана: {why}"));
            }
            return Err(format!(
                "запись прервана ({why}): откройте сцену заново (N) и повторите"
            ));
        }
        Ok(ReplayFile {
            format: REPLAY_FORMAT.to_owned(),
            version: REPLAY_VERSION,
            scene: scene.to_owned(),
            start: self.start,
            steps: self.steps,
            fingerprint: crate::repeat::world_fingerprint(world),
            changes: self.changes.clone(),
        })
    }
}

/// Итог проигрывания записи.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Played {
    pub steps: u64,
    /// Отпечаток мира в конце.
    pub fingerprint: u64,
    /// Совпал с записанным.
    pub matches: bool,
}

/// Проигрывает запись без окна на мире из `scene`, так же, как шагает поток логики.
pub fn play(file: &ReplayFile, scene: &SceneFile) -> Result<Played, String> {
    let mut world = SceneWorld::new(scene, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new())
        .map_err(|e| e.to_string())?;
    let step = STEP.as_secs_f64();
    world.continue_from(file.start);
    world.update_at(file.start);
    let mut input = InputFrame::default();
    let mut pointer = Pointer::default();
    let mut changes = file.changes.iter().peekable();
    for i in 1..=file.steps {
        while let Some((_, change)) = changes.next_if(|(at, _)| *at == i) {
            match change {
                Change::Input(x) => input = *x,
                Change::Pointer(p) => pointer = *p,
                Change::Debug(c) => {
                    let _ = world.debug(c);
                    world.refresh();
                }
            }
        }
        world.set_input(input);
        world.set_pointer(pointer);
        world.update_at(file.start + i as f64 * step);
    }
    let fingerprint = crate::repeat::world_fingerprint(&mut world);
    Ok(Played {
        steps: file.steps,
        fingerprint,
        matches: fingerprint == file.fingerprint,
    })
}

/// Проигрывает файл записи `path`; сцена ищется в папке `dir` по имени из записи.
pub fn play_file(path: &std::path::Path, dir: &std::path::Path) -> Result<Played, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("не прочитать {}: {e}", path.display()))?;
    let file = ReplayFile::parse(&text)?;
    let scene_path = dir.join(&file.scene);
    let scene_text = std::fs::read_to_string(&scene_path)
        .map_err(|e| format!("не прочитать сцену {}: {e}", scene_path.display()))?;
    let scene = SceneFile::parse_in(&scene_text, Some(dir)).map_err(|e| e.to_string())?;
    play(&file, &scene)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn logic_room() -> SceneFile {
        let text = std::fs::read_to_string(Path::new(crate::EXAMPLE_DIR).join("logic-room.rscene"))
            .unwrap();
        SceneFile::parse_in(&text, Some(Path::new(crate::EXAMPLE_DIR))).unwrap()
    }

    /// Мир шагает, как поток логики, запись ведётся рядом; проигрывание даёт тот же мир.
    #[test]
    fn recorded_game_plays_back_bit_for_bit() {
        let scene = logic_room();
        let start = 2.5;
        let mut world = SceneWorld::new(
            &scene,
            &mut ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        world.continue_from(start);
        world.update_at(start);
        let mut rec = Recorder::new(start);
        let step = STEP.as_secs_f64();
        for i in 1..=400u64 {
            if i == 200 {
                let c = DebugCommand::Teleport([0.5, 0.0]);
                rec.debug(c);
                world.debug(&c).unwrap();
                world.refresh();
            }
            let (input, pointer) = crate::repeat::repeat_input(i);
            rec.step(input, pointer);
            world.set_input(input);
            world.set_pointer(pointer);
            world.update_at(start + i as f64 * step);
        }
        let file = rec.finish("logic-room.rscene", &mut world).unwrap();
        assert!(
            file.changes.len() < 100,
            "только перемены: {}",
            file.changes.len()
        );
        let back = ReplayFile::parse(&file.to_text()).unwrap();
        assert_eq!(back, file);
        let played = play(&back, &scene).unwrap();
        assert!(played.matches, "мир разошёлся: {played:?}");
        // Без команды консоли мир другой: сверка что-то значит.
        let mut cut = back.clone();
        cut.changes.retain(|(_, c)| !matches!(c, Change::Debug(_)));
        assert!(!play(&cut, &scene).unwrap().matches);
    }

    /// Настоящий поток логики с часами: что он взял по шагам, то и проигрывается.
    #[test]
    fn logic_thread_recording_plays_back() {
        use reyvec_game::Action;
        use std::time::{Duration, Instant};
        let scene = logic_room();
        let world = SceneWorld::new(
            &scene,
            &mut ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        let logic = crate::SceneLogic::start(world, 0.0);
        let wait = |n: u64| {
            let deadline = Instant::now() + Duration::from_secs(10);
            let until = logic.steps() + n;
            while logic.steps() < until {
                assert!(Instant::now() < deadline, "поток логики не шагает");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        logic.set_action(Action::Right, true);
        wait(40);
        logic.set_action(Action::Jump, true);
        wait(5);
        logic.set_action(Action::Jump, false);
        logic.set_action(Action::Right, false);
        logic.set_action(Action::Left, true);
        wait(30);
        logic.set_action(Action::Left, false);
        let path =
            std::env::temp_dir().join(format!("reyvec-replay-{}.rreplay", std::process::id()));
        let reply = logic
            .save_replay(&path, "logic-room.rscene")
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        assert!(reply.is_ok(), "{reply:?}");
        let played = play_file(&path, Path::new(crate::EXAMPLE_DIR)).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(played.steps >= 75, "{played:?}");
        assert!(played.matches, "мир из записи разошёлся: {played:?}");
    }

    /// Лист мира из частей не пишется: честный отказ, а не запись, которая разойдётся.
    #[test]
    fn sheet_of_a_world_is_not_recorded() {
        let scene = logic_room();
        let mut world = SceneWorld::new(
            &scene,
            &mut ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        let post = std::sync::Arc::new(crate::bridge::Post::default());
        world.set_mailbox(Some(crate::bridge::Mailbox::new("цех", post)));
        assert!(world.is_part());
        let logic = crate::SceneLogic::start(world, 0.0);
        let path = std::env::temp_dir().join("reyvec-replay-part.rreplay");
        let e = logic
            .save_replay(&path, "logic-room.rscene")
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap_err();
        assert!(e.contains("Дт.4б"), "{e}");
        assert!(!path.exists());
    }

    #[test]
    fn broken_recording_is_refused() {
        let scene = logic_room();
        let mut world = SceneWorld::new(
            &scene,
            &mut ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        let mut rec = Recorder::new(0.0);
        rec.break_off("загрузка сохранения");
        let e = rec.finish("x", &mut world).unwrap_err();
        assert!(e.contains("загрузка сохранения"), "{e}");
    }
}
