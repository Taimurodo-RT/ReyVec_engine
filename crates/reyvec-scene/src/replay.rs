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
//! правку файла сцены во время игры и мир из листов и объёма (С.2): части шагают в своих
//! потоках, их повтор — шаг Дт.4б. Почта фигур земли с потоком кадра на мир не влияет и не
//! пишется.
//!
//! Тест из записи (Дт.7): запись помнит, чем кончилась игра ([`Outcome`]) — куда герой
//! ушёл (выход уровня или `scene.travel`) и жив ли он. Дошёл до выхода — запись на этом
//! заканчивается сама: уровень пройден, дальше другой мир. Проигрывание сверяет итог, а
//! не каждый бит: Windows и Linux пока считают мир чуть по-разному (Дт.5), а итог «дошёл
//! до выхода живым» от этого не меняется. Записи из папок `tests/replays` проекта (у
//! песочницы — `tests/replays` в корне движка, у игры — `games/<игра>/tests/replays`)
//! проигрывает `cargo test` ([`check_folder`]); сцена ищется рядом с записью и выше.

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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// Чем кончилась игра (Дт.7). У записей до Дт.7 нет: они сверяются только отпечатком.
    #[serde(default)]
    pub outcome: Option<Outcome>,
}

/// Чем кончилась записанная игра (Дт.7): то, что тест из записи проверяет на любом ПК.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// Герой попросил перехода: коснулся выхода или скрипт позвал `scene.travel`.
    #[serde(default)]
    pub travel: Option<Exit>,
    /// Управляемый герой жив в конце.
    pub alive: bool,
}

/// Куда герой ушёл (как [`reyvec_frame::Travel`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    /// Файл уровня; пусто — выход без уровня, конец игры (Дм.5б).
    pub level: String,
    /// Предмет, у которого герой появится.
    pub point: String,
    /// Финиш уровня: «Уровень пройден» перед переходом.
    pub finish: bool,
}

impl Exit {
    fn of(t: &reyvec_frame::Travel) -> Self {
        Self {
            level: t.level.clone(),
            point: t.point.clone(),
            finish: t.finish,
        }
    }

    /// По-человечески: «выход на «scenes/level-cellar.rscene»», «конец игры».
    pub fn title(&self) -> String {
        if self.level.is_empty() {
            "конец игры".to_owned()
        } else {
            format!("выход на «{}»", self.level)
        }
    }
}

impl Outcome {
    /// Итог мира сейчас: просьба о переходе и жив ли управляемый герой.
    pub fn of(world: &mut SceneWorld) -> Self {
        let alive = world
            .carry()
            .heroes
            .iter()
            .find(|h| h.controlled)
            .is_none_or(|h| h.hp > 0);
        Self {
            travel: world.travel().as_deref().map(Exit::of),
            alive,
        }
    }

    /// Чем `got` расходится с записанным итогом (пусто — тест прошёл).
    pub fn differences(&self, got: &Outcome) -> Vec<String> {
        let mut out = Vec::new();
        match (&self.travel, &got.travel) {
            (Some(want), None) => out.push(format!("герой не дошёл: {}", want.title())),
            (Some(want), Some(have)) if want != have => out.push(format!(
                "герой ушёл не туда: {} вместо «{}»",
                have.title(),
                want.title()
            )),
            (None, Some(have)) => out.push(format!(
                "герой ушёл ({}), а в записи остался на уровне",
                have.title()
            )),
            _ => {}
        }
        if self.alive && !got.alive {
            out.push("герой погиб, а в записи жив".to_owned());
        }
        out
    }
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
    /// Герой попросил перехода (Дт.7): запись кончилась на этом шаге — итог и отпечаток
    /// мира в тот момент. Дальше шаги не пишутся.
    ended: Option<(Outcome, u64)>,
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
            ended: None,
        }
    }

    /// Команда консоли перед следующим шагом.
    pub fn debug(&mut self, command: DebugCommand) {
        if self.ended.is_none() {
            self.change(Change::Debug(command));
        }
    }

    /// Ввод и мышь следующего шага; шаг сделан.
    pub fn step(&mut self, input: InputFrame, pointer: Pointer) {
        if self.ended.is_some() {
            return;
        }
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

    /// Мир после шага (Дт.7): попросил герой перехода — запись кончается на этом шаге.
    /// Зовётся после каждого шага мира.
    pub fn observe(&mut self, world: &mut SceneWorld) {
        if self.ended.is_none() && self.broken.is_none() && world.travel().is_some() {
            let outcome = Outcome::of(world);
            self.ended = Some((outcome, crate::repeat::world_fingerprint(world)));
        }
    }

    /// Кончилась ли запись на выходе с уровня (Дт.7).
    pub fn ended(&self) -> Option<&Outcome> {
        self.ended.as_ref().map(|(o, _)| o)
    }

    /// Запись больше не повторяет игру (загрузка, перенос героя в новый мир). Запись,
    /// которая уже кончилась на выходе, остаётся целой: переход случился после неё.
    pub fn break_off(&mut self, why: &str) {
        if self.broken.is_none() && self.ended.is_none() {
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

    /// Запись прервана и не повторит игру.
    pub fn is_broken(&self) -> bool {
        self.broken.is_some()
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
        let (outcome, fingerprint) = match &self.ended {
            Some((o, f)) => (o.clone(), *f),
            None => (Outcome::of(world), crate::repeat::world_fingerprint(world)),
        };
        Ok(ReplayFile {
            format: REPLAY_FORMAT.to_owned(),
            version: REPLAY_VERSION,
            scene: scene.to_owned(),
            start: self.start,
            steps: self.steps,
            fingerprint,
            changes: self.changes.clone(),
            outcome: Some(outcome),
        })
    }
}

/// Сколько шагов (2 с) проигрывание ждёт выхода сверх записанных: на другом ПК мир может
/// разойтись на доли миллиметра, и герой коснётся двери чуть позже (Дт.7).
pub const GRACE_STEPS: u64 = 120;

/// Итог проигрывания записи.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    pub steps: u64,
    /// Отпечаток мира в конце.
    pub fingerprint: u64,
    /// Совпал с записанным до бита (на том же ПК, где записали).
    pub matches: bool,
    /// Чем кончилась игра при проигрывании (Дт.7).
    pub outcome: Outcome,
    /// Чем итог разошёлся с записанным; у записи без итога — расхождение отпечатка.
    pub problems: Vec<String>,
}

impl Played {
    /// Тест из записи прошёл: итог тот же (у старой записи без итога — мир до бита).
    pub fn passed(&self) -> bool {
        self.problems.is_empty()
    }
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
    let wants_exit = file.outcome.as_ref().is_some_and(|o| o.travel.is_some());
    let mut done = 0;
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
        done = i;
        // Герой ушёл раньше записанного (мир чуть разошёлся): итог уже есть.
        if wants_exit && i < file.steps && world.travel().is_some() {
            break;
        }
    }
    let fingerprint = crate::repeat::world_fingerprint(&mut world);
    let matches = done == file.steps && fingerprint == file.fingerprint;
    // Выхода ещё нет: ещё немного с последним вводом.
    if wants_exit && world.travel().is_none() {
        for i in 1..=GRACE_STEPS {
            world.set_input(input);
            world.set_pointer(pointer);
            world.update_at(file.start + (file.steps + i) as f64 * step);
            if world.travel().is_some() {
                break;
            }
        }
    }
    let outcome = Outcome::of(&mut world);
    let problems = match &file.outcome {
        Some(want) => want.differences(&outcome),
        None if matches => Vec::new(),
        None => vec![format!(
            "мир в конце разошёлся с записанным (отпечаток {fingerprint:016x}), а итога в записи нет"
        )],
    };
    Ok(Played {
        steps: file.steps,
        fingerprint,
        matches,
        outcome,
        problems,
    })
}

/// Файл сцены записи `replay`: рядом с записью, в соседней папке `scenes` и так до трёх
/// папок выше (`games/demo/tests/replays` → `games/demo/scenes`), потом в `fallback`.
pub fn find_scene(
    replay: &std::path::Path,
    name: &str,
    fallback: Option<&std::path::Path>,
) -> Option<std::path::PathBuf> {
    let near = replay
        .parent()
        .into_iter()
        .flat_map(|d| d.ancestors().take(4))
        .flat_map(|d| [d.join(name), d.join("scenes").join(name)]);
    // Имя может быть путём от папки проекта (`scenes/les-1.rscene`), а `fallback` — папкой
    // сцен: пробуем и её, и папку над ней.
    let far = fallback
        .into_iter()
        .flat_map(|d| d.ancestors().take(2))
        .map(|d| d.join(name));
    near.chain(far).find(|p| p.is_file())
}

/// Проигрывает файл записи `path`; сцена ищется рядом с записью ([`find_scene`]), потом в
/// папке `dir`.
pub fn play_file(path: &std::path::Path, dir: &std::path::Path) -> Result<Played, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("не прочитать {}: {e}", path.display()))?;
    let file = ReplayFile::parse(&text)?;
    let scene_path = find_scene(path, &file.scene, Some(dir))
        .ok_or_else(|| format!("не нашлась сцена «{}» для записи", file.scene))?;
    let scene_text = std::fs::read_to_string(&scene_path)
        .map_err(|e| format!("не прочитать сцену {}: {e}", scene_path.display()))?;
    let scene_dir = scene_path.parent().unwrap_or(dir);
    let scene = SceneFile::parse_in(&scene_text, Some(scene_dir)).map_err(|e| e.to_string())?;
    play(&file, &scene)
}

/// Все записи `.rreplay` папки `folder` (без вложенных), по имени.
pub fn replays_in(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut all: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == REPLAY_EXT))
        .collect();
    all.sort();
    all
}

/// Проигрывает все записи папки (Дт.7): файл и итог каждой.
pub fn check_folder(
    folder: &std::path::Path,
    dir: &std::path::Path,
) -> Vec<(std::path::PathBuf, Result<Played, String>)> {
    replays_in(folder)
        .into_iter()
        .map(|p| {
            let played = play_file(&p, dir);
            (p, played)
        })
        .collect()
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
                rec.debug(c.clone());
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

    /// Дт.7 в настоящем потоке логики: герой дошёл до двери, хозяин перевёл его на
    /// следующий уровень, а «запись» после этого кладёт пройденный уровень до выхода.
    #[test]
    fn logic_thread_keeps_the_passed_level_after_travel() {
        use reyvec_game::Action;
        use std::time::{Duration, Instant};
        let dir = Path::new(crate::EXAMPLE_DIR);
        let open = |name: &str| {
            let text = std::fs::read_to_string(dir.join(name)).unwrap();
            let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
            SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
        };
        let logic = crate::SceneLogic::start(open("level-yard.rscene"), 0.0);
        logic.set_level("scenes/level-yard.rscene");
        logic.set_action(Action::Right, true);
        let deadline = Instant::now() + Duration::from_secs(20);
        while logic.frame(Instant::now()).game.travel.is_none() {
            assert!(Instant::now() < deadline, "герой не дошёл до двери");
            std::thread::sleep(Duration::from_millis(5));
        }
        logic.set_action(Action::Right, false);
        logic.travel(open("level-cellar.rscene"), "scenes/level-cellar.rscene");
        let until = logic.steps() + 20;
        while logic.steps() < until {
            assert!(Instant::now() < deadline, "поток логики не шагает");
            std::thread::sleep(Duration::from_millis(2));
        }
        let path =
            std::env::temp_dir().join(format!("reyvec-replay-pass-{}.rreplay", std::process::id()));
        let reply = logic
            .save_replay(&path, "level-cellar.rscene")
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        let text = reply.unwrap();
        assert!(
            text.contains("level-yard") && text.contains("level-cellar"),
            "{text}"
        );
        let file = ReplayFile::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(file.scene, "scenes/level-yard.rscene");
        let played = play_file(&path, dir).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(played.passed(), "{played:?}");
        assert!(played.matches, "{played:?}");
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

    fn yard() -> SceneFile {
        let dir = Path::new(crate::EXAMPLE_DIR);
        let text = std::fs::read_to_string(dir.join("level-yard.rscene")).unwrap();
        SceneFile::parse_in(&text, Some(dir)).unwrap()
    }

    /// Двор (Пр.2): герой идёт вправо до двери в погреб. Запись ведётся, как в потоке
    /// логики; `extra` шагов после выхода (мир ждёт перехода) в запись не попадают.
    fn walk_to_the_cellar(extra: u64) -> ReplayFile {
        use reyvec_game::Action;
        let scene = yard();
        let mut world = SceneWorld::new(
            &scene,
            &mut ShapeLibrary::new(0.001),
            &mut ShapeCache::new(),
        )
        .unwrap();
        world.continue_from(0.0);
        world.update_at(0.0);
        let mut rec = Recorder::new(0.0);
        let step = STEP.as_secs_f64();
        let mut after = 0;
        for i in 1..=900u64 {
            let input = if i > 20 {
                InputFrame::new(&[Action::Right], &[])
            } else {
                InputFrame::default()
            };
            rec.step(input, Pointer::default());
            world.set_input(input);
            world.set_pointer(Pointer::default());
            world.update_at(i as f64 * step);
            rec.observe(&mut world);
            if rec.ended().is_some() {
                after += 1;
                if after > extra {
                    break;
                }
            }
        }
        assert!(rec.ended().is_some(), "герой не дошёл до двери");
        rec.finish("level-yard.rscene", &mut world).unwrap()
    }

    /// Дт.7: дошёл до выхода — запись кончилась там; проигрывание приходит к тому же
    /// выходу живым, а без нажатий тест падает и говорит, почему.
    #[test]
    fn exit_ends_the_recording_and_the_recording_is_a_test() {
        let file = walk_to_the_cellar(90);
        let again = walk_to_the_cellar(0);
        assert_eq!(file.steps, again.steps, "шаги после выхода не пишутся");
        assert_eq!(file.fingerprint, again.fingerprint);
        let outcome = file.outcome.clone().unwrap();
        let exit = outcome.travel.clone().unwrap();
        assert_eq!(exit.level, "scenes/level-cellar.rscene");
        assert_eq!(exit.point, "дверь во двор");
        assert!(outcome.alive);
        let back = ReplayFile::parse(&file.to_text()).unwrap();
        assert_eq!(back, file);
        let played = play(&back, &yard()).unwrap();
        assert!(played.passed(), "{played:?}");
        assert!(played.matches, "на этом же ПК — до бита: {played:?}");
        // Без нажатий герой стоит: тест называет, чего не случилось.
        let mut idle = back.clone();
        idle.changes.clear();
        let played = play(&idle, &yard()).unwrap();
        assert!(!played.passed());
        assert!(
            played.problems[0].contains("не дошёл") && played.problems[0].contains("level-cellar"),
            "{:?}",
            played.problems
        );
    }

    /// Мир чуть разошёлся (на другом ПК): герой коснулся двери позже записанного шага —
    /// проигрывание ждёт до [`GRACE_STEPS`] и тест проходит, хотя отпечаток другой.
    #[test]
    fn late_exit_still_passes_but_is_not_bit_for_bit() {
        let mut file = walk_to_the_cellar(0);
        // Нажатие «вправо» позже на 10 шагов — герой у двери позже.
        for (at, _) in &mut file.changes {
            *at += 10;
        }
        let played = play(&file, &yard()).unwrap();
        assert!(played.passed(), "{played:?}");
        assert!(!played.matches);
    }

    /// Старая запись (до Дт.7) без итога читается и сверяется отпечатком.
    #[test]
    fn recording_without_outcome_is_checked_by_fingerprint() {
        let mut file = walk_to_the_cellar(0);
        file.outcome = None;
        let text = file.to_text().replace("outcome: None,", "");
        let back = ReplayFile::parse(&text).unwrap();
        assert_eq!(back.outcome, None);
        assert!(play(&back, &yard()).unwrap().passed());
        let mut bad = back;
        bad.fingerprint ^= 1;
        let played = play(&bad, &yard()).unwrap();
        assert!(!played.passed());
    }

    /// Папки `tests/replays`, которые проигрывает `cargo test`: в корне движка (сцены
    /// песочницы) и у каждой игры.
    fn replay_folders() -> Vec<std::path::PathBuf> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut out = vec![root.join("tests/replays")];
        let games = root.join("games");
        let mut more: Vec<_> = std::fs::read_dir(&games)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok().map(|e| e.path().join("tests/replays")))
            .filter(|p| p.is_dir())
            .collect();
        more.sort();
        out.extend(more);
        out
    }

    /// Дт.7: каждая запись из папок `tests/replays` по-прежнему проходится. Упала —
    /// поменялся уровень или поведение героя: либо это ошибка, либо запись пора
    /// переписать (сыграть заново и «запись тест»).
    #[test]
    fn recorded_games_still_play() {
        let dir = Path::new(crate::EXAMPLE_DIR);
        let mut total = 0;
        let mut failed = Vec::new();
        for folder in replay_folders() {
            for (path, played) in check_folder(&folder, dir) {
                total += 1;
                match played {
                    Ok(p) if p.passed() => {
                        if !p.matches {
                            eprintln!(
                                "{}: итог тот же, мир не до бита (другой ПК или поменялась сцена)",
                                path.display()
                            );
                        }
                    }
                    Ok(p) => failed.push(format!("{}: {}", path.display(), p.problems.join("; "))),
                    Err(e) => failed.push(format!("{}: {e}", path.display())),
                }
            }
        }
        assert!(total > 0, "в tests/replays нет ни одной записи");
        assert!(
            failed.is_empty(),
            "записи не проходятся:\n{}",
            failed.join("\n")
        );
    }

    /// Пишет образец `tests/replays/dvor-do-pogreba.rreplay` в корне движка (запустить вручную после
    /// правки двора): `cargo test -p reyvec-scene write_yard_sample -- --ignored`.
    #[test]
    #[ignore]
    fn write_yard_sample() {
        let file = walk_to_the_cellar(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/replays/dvor-do-pogreba.rreplay");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file.to_text()).unwrap();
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
