//! Логика сцены в своём потоке (этап 5.3, решение 0010).
//!
//! Поток логики шагает с постоянным шагом [`STEP`] (60 раз в секунду): двигает предметы,
//! считает итоговые места и отдаёт снимок. Рисование не ждёт логику и логика не ждёт
//! рисование: у рисования всегда есть два последних снимка, и между ними оно плавно
//! дорисовывает движение ([`Scene::lerp`]). На мониторе 144 Гц кадров больше, чем шагов
//! логики, но движение всё равно плавное. Цена — задержка в один шаг (16,7 мс).
//!
//! Общие данные между потоками — только снимки под коротким замком (кладём и берём
//! готовое) и очередь команд; сам мир живёт только в потоке логики.
//!
//! Ведомые часы (Бп.1, прогон быстрее жизни): поток не смотрит на настенные часы, а
//! шагает ровно столько, сколько времени игры ему дали ([`SceneLogic::drive`],
//! [`SceneLogic::advance`]), и кадр ждёт, пока он догонит ([`SceneLogic::catch_up`]).
//! Тогда один кадр — ровно 1/N секунды игры, как бы быстро или медленно он ни рисовался.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use reyvec_game::{Action, InputReader, InputShared};

use crate::{DebugCommand, Pointer, SceneDebug, SceneWorld};

/// Шаг логики: 60 раз в секунду (решение 0004).
pub const STEP: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Если логика отстала больше чем на столько шагов (например, окно тянули мышкой и
/// система не давала потоку работать), догонять не пытаемся: время сцены просто идёт
/// дальше с текущего момента.
const MAX_CATCH_UP: u32 = 5;
/// С ведомыми часами (Бп.1): сколько поток спит, когда шагать нечего. Новое время
/// будит его сразу, это только подстраховка.
const DRIVEN_IDLE: Duration = Duration::from_millis(5);

/// Что герои нового мира берут от прежнего.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    /// Тот же файл после правки: герои остаются там, где были.
    Bodies,
    /// Другой файл: герои на местах из файла, с начальным здоровьем.
    Nothing,
    /// Другой уровень, на который герой пришёл (Пр.3): места из файла, а здоровье и кто
    /// управляется — прежние.
    Carry,
}

enum Command {
    /// Новый мир: время сцены продолжается, а что остаётся от героев, говорит [`Keep`].
    /// Имя уровня (путь от папки проекта, Пр.5) — для памяти пройденных уровней.
    Replace(Box<SceneWorld>, Keep, String),
    /// Хозяин назвал нынешний уровень (Пр.5): игра начата с него, пройденное забыто.
    Level(String),
    /// Хозяин показал просьбу о переходе и никуда не пошёл (Пр.6): забыть её.
    ForgetTravel,
    /// Отменить ход задачки (Жн.11); `true` — все ходы, задачка с начала.
    Undo(bool),
    /// Новая игра (Нв.5): сюжет с начала, с главой — сразу её диалог.
    RestartStory(Option<String>),
    /// Сохранить всю игру (Пр.5): путь, монеты, куда ответить.
    SaveGame(std::path::PathBuf, u32, Sender<Result<String, String>>),
    /// Загрузить всю игру (Пр.5): только что построенный мир её уровня и сохранение.
    LoadGame(
        Box<SceneWorld>,
        Box<crate::GameSave>,
        Sender<Result<String, String>>,
    ),
    /// Команда консоли разработчика (6.11); ответ уходит в [`SceneLogic::take_replies`].
    Debug(DebugCommand),
    /// Сохранить мир в файл (9.12): путь, имя файла сцены, куда ответить.
    Save(std::path::PathBuf, String, Sender<Result<String, String>>),
    /// Загрузить мир из файла (9.12): путь, имя файла сцены, которой он должен быть,
    /// куда ответить.
    Load(std::path::PathBuf, String, Sender<Result<String, String>>),
    /// Записать игру с открытия сцены в файл (Дт.2): путь, имя файла сцены, куда ответить.
    Replay(std::path::PathBuf, String, Sender<Result<String, String>>),
}

/// Самое медленное и самое быстрое время из консоли.
pub const TIME_SCALE: (f64, f64) = (0.05, 4.0);

struct Frames {
    prev: crate::WorldFrame,
    cur: crate::WorldFrame,
    /// Когда положен `cur`.
    cur_at: Instant,
}

/// Ведомые часы (Бп.1): сколько времени игры дано и ещё не прошагано.
#[derive(Default)]
struct Driven {
    on: bool,
    /// Секунды игры, которые поток ещё должен прошагать.
    owed: f64,
    /// Поток сейчас делает шаг (`owed` уже уменьшен, а снимка ещё нет).
    busy: bool,
}

struct Shared {
    frames: Mutex<Frames>,
    driven: Mutex<Driven>,
    /// Будит того, кто ждёт, пока поток догонит ведомые часы.
    driven_done: Condvar,
    stop: AtomicBool,
    /// Пауза (6.10б, открыто меню): мир не шагает, время сцены стоит.
    paused: AtomicBool,
    /// Пауза из консоли разработчика (6.11): отдельно от меню, чтобы меню её не снимало.
    debug_paused: AtomicBool,
    /// Сколько шагов сделать на паузе из консоли («шаг»).
    step_requests: AtomicU32,
    /// Скорость времени (биты `f64`): 1 — обычная, 0,25 — в четыре раза медленнее.
    /// Шаг логики остаётся 1/60 с времени сцены, реже или чаще делаются сами шаги.
    time_scale: AtomicU64,
    steps: AtomicU64,
    /// Время одного шага логики (среднее, микросекунды).
    step_us: AtomicU64,
    /// Ввод игрока: пишет окно, читает поток логики в начале шага (6.1).
    input: InputShared,
    /// Среднее время от нажатия до шага логики, который его взял (микросекунды; 0 —
    /// нажатий ещё не было).
    input_us: AtomicU64,
    /// Мышь для физики (6.13): пишет окно, читает поток логики в начале шага.
    pointer: Mutex<Pointer>,
    /// Сюжет текущего мира (Сю.7): окно диалога читает реплику и пишет ответ.
    story: Mutex<Option<reyvec_script::SharedStory>>,
    /// Отладочный показ включён (9.19, F6): после каждого шага поток кладёт его сюда.
    debug_on: AtomicBool,
    debug_view: Mutex<Option<SceneDebug>>,
    /// Почта фигур (10.7): нарезанное потоком логики ждёт набора в потоке кадра, номера
    /// положенных в набор фигур идут обратно.
    mail: Mutex<crate::ShapeMail>,
    delivered: Mutex<Vec<(u64, reyvec_vector::ShapeId)>>,
    /// Память игры (Жн.1): одна на все миры этого потока, каждый новый берёт её.
    progress: reyvec_script::SharedProgress,
}

/// Поток логики сцены.
pub struct SceneLogic {
    commands: Sender<Command>,
    replies: Receiver<Result<String, String>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SceneLogic {
    /// Запускает поток логики с миром `world`; время сцены начинается с `start` секунд.
    pub fn start(mut world: SceneWorld, start: f64) -> Self {
        world.continue_from(start);
        world.update_at(start);
        let first = world.snapshot();
        let shared = Arc::new(Shared {
            frames: Mutex::new(Frames {
                prev: first.clone(),
                cur: first,
                cur_at: Instant::now(),
            }),
            driven: Mutex::new(Driven::default()),
            driven_done: Condvar::new(),
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            debug_paused: AtomicBool::new(false),
            step_requests: AtomicU32::new(0),
            time_scale: AtomicU64::new(1.0f64.to_bits()),
            steps: AtomicU64::new(0),
            step_us: AtomicU64::new(0),
            input: InputShared::new(),
            input_us: AtomicU64::new(0),
            pointer: Mutex::new(Pointer::default()),
            story: Mutex::new(world.story()),
            debug_on: AtomicBool::new(false),
            debug_view: Mutex::new(None),
            mail: Mutex::new(crate::ShapeMail::default()),
            delivered: Mutex::new(Vec::new()),
            progress: world.progress(),
        });
        let (tx, rx) = channel();
        let (reply_tx, reply_rx) = channel();
        let inner = shared.clone();
        let thread = std::thread::Builder::new()
            .name("логика сцены".into())
            .spawn(move || run(world, start, rx, &reply_tx, &inner))
            .expect("поток логики сцены");
        Self {
            commands: tx,
            replies: reply_rx,
            shared,
            thread: Some(thread),
        }
    }

    /// Заменяет мир (после сохранения файла сцены). Время сцены не сбрасывается.
    pub fn replace(&self, world: SceneWorld) {
        let _ = self.commands.send(Command::Replace(
            Box::new(world),
            Keep::Bodies,
            String::new(),
        ));
    }

    /// Другая сцена (другой файл): время идёт дальше, персонаж — на месте из файла.
    /// `level` — имя уровня для памяти пройденных (Пр.5): она начинается заново.
    pub fn switch(&self, world: SceneWorld, level: &str) {
        let _ = self.commands.send(Command::Replace(
            Box::new(world),
            Keep::Nothing,
            level.to_owned(),
        ));
    }

    /// Забыть просьбу о переходе на другой уровень (Пр.6): см. [`SceneWorld::forget_travel`].
    pub fn forget_travel(&self) {
        let _ = self.commands.send(Command::ForgetTravel);
    }

    /// Отменить ход задачки (Жн.11): см. [`SceneWorld::undo`].
    pub fn undo(&self, all: bool) {
        let _ = self.commands.send(Command::Undo(all));
    }

    /// Новая игра (Нв.5): сюжет мира с начала (прочитанное игрок помнит), с `chapter` —
    /// сразу этот диалог. Идёт по очереди с другими просьбами: новый мир, открытый
    /// перед этим, получит уже начатый заново сюжет.
    pub fn restart_story(&self, chapter: Option<&str>) {
        let _ = self
            .commands
            .send(Command::RestartStory(chapter.map(str::to_owned)));
    }

    /// Имя нынешнего уровня (путь от папки проекта, Пр.5): игра начата с него.
    pub fn set_level(&self, level: &str) {
        let _ = self.commands.send(Command::Level(level.to_owned()));
    }

    /// Сохранить всю игру в файл `path` (Пр.5): нынешний уровень, пройденные и монеты
    /// `coins`. Ответ придёт в возвращённый приёмник.
    pub fn save_game(
        &self,
        path: &std::path::Path,
        coins: u32,
    ) -> Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .commands
            .send(Command::SaveGame(path.to_path_buf(), coins, tx));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx
    }

    /// Загрузить всю игру (Пр.5): `world` — мир уровня `save.level`, построенный из его
    /// файла; сохранение кладётся поверх. При ошибке остаётся прежний мир.
    pub fn load_game(
        &self,
        world: SceneWorld,
        save: crate::GameSave,
    ) -> Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .commands
            .send(Command::LoadGame(Box::new(world), Box::new(save), tx));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx
    }

    /// Другой уровень, на который герой пришёл через выход (Пр.3): как [`Self::switch`],
    /// но герои несут с собой здоровье ([`SceneWorld::carry`]). Уровень, с которого
    /// ушли, запоминается, а `level`, если в нём уже были, становится таким, каким его
    /// оставили (Пр.5).
    pub fn travel(&self, world: SceneWorld, level: &str) {
        let _ = self.commands.send(Command::Replace(
            Box::new(world),
            Keep::Carry,
            level.to_owned(),
        ));
    }

    /// Мышь для физики: где она в координатах сцены и держат ли кнопку захвата.
    pub fn set_pointer(&self, at: [f64; 2], held: bool) {
        let mut p = self.shared.pointer.lock().expect("мышь");
        p.at = at;
        p.held = held;
    }

    /// Взрыв в точке `at` на ближайшем шаге логики.
    pub fn blast(&self, at: [f64; 2]) {
        let mut p = self.shared.pointer.lock().expect("мышь");
        p.at = at;
        p.blast = true;
    }

    /// Почта фигур (10.7, выкопанная земля): нарезанное — в набор, ненужное — из набора.
    /// Зовётся в потоке кадра, где живёт набор.
    pub fn exchange_shapes(&self, library: &mut reyvec_vector::ShapeLibrary) {
        let mail = std::mem::take(&mut *self.shared.mail.lock().expect("почта фигур"));
        if mail.is_empty() {
            return;
        }
        let delivered = mail.post(library);
        self.shared
            .delivered
            .lock()
            .expect("почта фигур")
            .extend(delivered);
    }

    /// Снимок для кадра в момент `now`: между двумя последними шагами логики. С
    /// ведомыми часами — по ним, а не по `now`: доля шага, которую поток ещё не прошагал.
    pub fn frame(&self, now: Instant) -> crate::WorldFrame {
        let interval = STEP.as_secs_f64() / self.time_scale();
        let driven = {
            let d = self.shared.driven.lock().expect("ведомые часы");
            d.on.then_some(d.owed)
        };
        let frames = self.shared.frames.lock().expect("снимки логики");
        let since =
            driven.unwrap_or_else(|| now.saturating_duration_since(frames.cur_at).as_secs_f64());
        let alpha = (since / interval).clamp(0.0, 1.0);
        crate::WorldFrame::lerp(&frames.prev, &frames.cur, alpha as f32)
    }

    /// Ведомые часы (Бп.1): `true` — поток шагает только по [`Self::advance`], настенные
    /// часы ему не указ. `false` — снова как в жизни.
    pub fn drive(&self, on: bool) {
        let mut d = self.shared.driven.lock().expect("ведомые часы");
        d.on = on;
        d.owed = 0.0;
        drop(d);
        self.wake();
    }

    /// С ведомыми часами: прошло ещё `seconds` времени игры (кадр). Пауза и скорость
    /// времени работают как в жизни: на паузе время уходит без шагов.
    pub fn advance(&self, seconds: f64) {
        if !(seconds.is_finite() && seconds > 0.0) {
            return;
        }
        let mut d = self.shared.driven.lock().expect("ведомые часы");
        if d.on {
            d.owed += seconds;
        }
        drop(d);
        self.wake();
    }

    /// С ведомыми часами: ждать, пока поток прошагает всё данное время, но не дольше
    /// `timeout`. `false` — не успел (мир тяжёлый или поток встал).
    pub fn catch_up(&self, timeout: Duration) -> bool {
        let interval = STEP.as_secs_f64() / self.time_scale();
        let d = self.shared.driven.lock().expect("ведомые часы");
        let (d, wait) = self
            .shared
            .driven_done
            .wait_timeout_while(d, timeout, |d| {
                d.on && (d.busy || d.owed >= interval - 1e-9)
            })
            .expect("ведомые часы");
        drop(d);
        !wait.timed_out()
    }

    fn wake(&self) {
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    /// Действие игрока нажато или отпущено. Поток логики возьмёт его в ближайший шаг.
    pub fn set_action(&self, action: Action, down: bool) {
        self.shared.input.set(action, down);
    }

    /// Своё действие игры номер `i` (9.13в, по порядку `actions` файла сцены) нажато
    /// или отпущено.
    pub fn set_game_action(&self, i: usize, down: bool) {
        self.shared.input.set_game(i, down);
    }

    /// Точка прицела: курсор в координатах сцены (`None` — курсор вне окна, 6.12).
    pub fn set_aim(&self, at: Option<[f64; 2]>) {
        self.shared.input.set_aim(at);
    }

    /// Правый стик геймпада (Жн.14): направление прицела героя сверху.
    pub fn set_stick(&self, dir: Option<[f32; 2]>) {
        self.shared.input.set_stick(dir);
    }

    /// Нажатие, направленное в точку прицела (удар мышью в сторону курсора).
    pub fn press_aimed(&self, action: Action) {
        self.shared.input.press_aimed(action);
    }

    /// Всё отпущено (окно потеряло фокус).
    pub fn release_all(&self) {
        self.shared.input.release_all();
    }

    /// Ставит мир на паузу или снимает с неё. На паузе время сцены стоит, нажатия
    /// не копятся: всё отпускается.
    pub fn set_paused(&self, on: bool) {
        if on {
            self.shared.input.release_all();
        }
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    /// Мир на паузе.
    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    /// Команда консоли разработчика: выполнится в начале ближайшего шага (и на паузе),
    /// ответ — в [`Self::take_replies`].
    pub fn debug(&self, command: DebugCommand) {
        let _ = self.commands.send(Command::Debug(command));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    /// Сохранить мир сцены `scene` в файл `path` (9.12). Ответ придёт в возвращённый
    /// приёмник после ближайшего шага.
    pub fn save(&self, path: &std::path::Path, scene: &str) -> Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .commands
            .send(Command::Save(path.to_path_buf(), scene.to_owned(), tx));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx
    }

    /// Загрузить мир из файла `path` (9.12): сохранение должно быть от сцены `scene`.
    pub fn load(&self, path: &std::path::Path, scene: &str) -> Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .commands
            .send(Command::Load(path.to_path_buf(), scene.to_owned(), tx));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx
    }

    /// Записать игру с открытия сцены в файл `path` (Дт.2, [`crate::replay`]). Ответ
    /// придёт в возвращённый приёмник.
    pub fn save_replay(
        &self,
        path: &std::path::Path,
        scene: &str,
    ) -> Receiver<Result<String, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .commands
            .send(Command::Replay(path.to_path_buf(), scene.to_owned(), tx));
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx
    }

    /// Ответы на команды консоли, пришедшие с прошлого вызова.
    pub fn take_replies(&self) -> Vec<Result<String, String>> {
        self.replies.try_iter().collect()
    }

    /// Пауза из консоли разработчика.
    pub fn set_debug_paused(&self, on: bool) {
        if on {
            self.shared.input.release_all();
        }
        self.shared.debug_paused.store(on, Ordering::Relaxed);
    }

    pub fn debug_paused(&self) -> bool {
        self.shared.debug_paused.load(Ordering::Relaxed)
    }

    /// На паузе из консоли сделать ещё `n` шагов.
    pub fn step(&self, n: u32) {
        self.shared.step_requests.fetch_add(n, Ordering::Relaxed);
    }

    /// Скорость времени (замедление из консоли), в пределах [`TIME_SCALE`].
    pub fn set_time_scale(&self, scale: f64) -> f64 {
        let scale = if scale.is_finite() { scale } else { 1.0 };
        let scale = scale.clamp(TIME_SCALE.0, TIME_SCALE.1);
        self.shared
            .time_scale
            .store(scale.to_bits(), Ordering::Relaxed);
        scale
    }

    pub fn time_scale(&self) -> f64 {
        f64::from_bits(self.shared.time_scale.load(Ordering::Relaxed))
    }

    /// Сколько в среднем нажатие ждёт шага логики, мс (`None`, пока нажатий не было).
    pub fn input_ms(&self) -> Option<f64> {
        match self.shared.input_us.load(Ordering::Relaxed) {
            0 => None,
            us => Some(us as f64 / 1000.0),
        }
    }

    /// Сколько прошло с нажатия с отметкой `stamp` ([`Scene::input_stamp`]), мс.
    pub fn press_age_ms(&self, stamp: u64) -> f64 {
        self.shared.input.age_ms(stamp)
    }

    /// Память игры (Жн.1): программа пишет и читает профиль игрока.
    pub fn progress(&self) -> &reyvec_script::SharedProgress {
        &self.shared.progress
    }

    /// Сюжет текущего мира (папка `story/` проекта), если он есть: окно диалога и журнал
    /// игры читают его, ответы игрока пишут в [`reyvec_script::StoryHost::answer`].
    pub fn story(&self) -> Option<reyvec_script::SharedStory> {
        self.shared.story.lock().expect("сюжет").clone()
    }

    /// Включить или выключить отладочный показ (9.19): формы физики, касания, провода.
    /// Пока включён, поток логики после каждого шага собирает его и пишет сигналы
    /// предметов в журнал.
    pub fn set_debug_view(&self, on: bool) {
        self.shared.debug_on.store(on, Ordering::Relaxed);
        if !on {
            *self.shared.debug_view.lock().expect("отладочный показ") = None;
        }
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    pub fn debug_view_on(&self) -> bool {
        self.shared.debug_on.load(Ordering::Relaxed)
    }

    /// Последний отладочный показ (`None` — выключен или ещё не собран).
    pub fn debug_view(&self) -> Option<SceneDebug> {
        self.shared
            .debug_view
            .lock()
            .expect("отладочный показ")
            .clone()
    }

    /// Сколько шагов логики сделано.
    pub fn steps(&self) -> u64 {
        self.shared.steps.load(Ordering::Relaxed)
    }

    /// Среднее время одного шага логики, мс.
    pub fn step_ms(&self) -> f64 {
        self.shared.step_us.load(Ordering::Relaxed) as f64 / 1000.0
    }
}

impl Drop for SceneLogic {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

fn run(
    mut world: SceneWorld,
    start: f64,
    commands: Receiver<Command>,
    replies: &Sender<Result<String, String>>,
    shared: &Shared,
) {
    let step = STEP.as_secs_f64();
    let mut step_index: u64 = 0;
    let mut next = Instant::now() + STEP;
    let mut average_us = 0.0f64;
    let mut input = InputReader::default();
    // Память пройденных уровней (Пр.5).
    let mut levels = crate::Levels::default();
    // Запись игры (Дт.2): с открытия сцены, шаг за шагом.
    let mut recorder = crate::replay::Recorder::new(start);
    if world.is_part() {
        recorder.break_off(crate::replay::PART_OF_WORLD);
    }
    // Запись пройденного уровня (Дт.7): герой дошёл до выхода, запись кончилась там, а мир
    // сменился следующим уровнем. «запись» после перехода кладёт её.
    let mut passed: Option<crate::replay::ReplayFile> = None;
    // Последний шаг, сигналы которого уже в журнале (отладочный показ).
    let mut logged = 0u64;
    while !shared.stop.load(Ordering::Relaxed) {
        // Скорость времени: реже или чаще шаги, сам шаг тот же.
        let scale = f64::from_bits(shared.time_scale.load(Ordering::Relaxed));
        let interval = STEP.div_f64(scale);
        let now = Instant::now();
        // След узлов (Ил.3) — пока нужен отладочный показ: он несёт сработавшие узлы.
        world.set_node_trace(shared.debug_on.load(Ordering::Relaxed));
        // Команды выполняются сразу, даже на паузе и между шагами.
        let mut changed = false;
        while let Ok(command) = commands.try_recv() {
            match command {
                // Файл сцены сохранили: персонаж остаётся там, где был.
                // Другой файл (`keep_player` — нет): герой на месте из файла.
                Command::Replace(mut new, keep, level) => {
                    let heroes = world.heroes();
                    let carry = world.carry();
                    if matches!(keep, Keep::Carry) && recorder.ended().is_some() {
                        // Без имени уровня (сцена открыта не из проекта) запись не найдёт
                        // свою сцену — не храним.
                        passed = (!levels.level().is_empty())
                            .then(|| recorder.finish(levels.level(), &mut world).ok())
                            .flatten();
                    } else if matches!(keep, Keep::Nothing) {
                        passed = None;
                    }
                    match keep {
                        Keep::Bodies => {}
                        Keep::Nothing => levels.fresh(&level),
                        Keep::Carry => {
                            for note in levels.travel(&mut world, &level, &mut new) {
                                tracing::warn!("Уровень «{level}»: {note}");
                            }
                        }
                    }
                    let old = world.take_all_shape_mail();
                    shared.mail.lock().expect("почта фигур").append(old);
                    new.keep_progress_from(&world);
                    new.keep_story_from(&world);
                    *shared.story.lock().expect("сюжет") = new.story();
                    world = *new;
                    world.continue_from(start + step_index as f64 * step);
                    match keep {
                        Keep::Bodies => {
                            world.set_heroes(&heroes);
                            recorder.break_off("файл сцены поменялся во время игры");
                        }
                        Keep::Carry => {
                            world.set_carry(&carry);
                            // Этот уровень начался не с файла (герой принёс здоровье и
                            // пришёл к двери): его запись не повторится. Прошлый уровень,
                            // если запись дошла до выхода, лежит в `passed`.
                            recorder =
                                crate::replay::Recorder::new(start + step_index as f64 * step);
                            recorder.break_off(
                                "герой пришёл с другого уровня; запись этого уровня — открыть его заново (N)",
                            );
                        }
                        Keep::Nothing => {
                            recorder =
                                crate::replay::Recorder::new(start + step_index as f64 * step);
                            if world.is_part() {
                                recorder.break_off(crate::replay::PART_OF_WORLD);
                            }
                        }
                    }
                    // На паузе (правка в редакторе) шагов нет: без нового снимка кадр
                    // рисовал бы прежний мир, пока не запустят игру.
                    changed = true;
                }
                Command::Debug(c) => {
                    let reply = world.debug(&c);
                    recorder.debug(c);
                    let _ = replies.send(reply);
                    changed = true;
                }
                Command::Level(level) => levels.fresh(&level),
                Command::ForgetTravel => {
                    world.forget_travel();
                    changed = true;
                }
                Command::Undo(all) => changed |= world.undo(all),
                Command::RestartStory(chapter) => {
                    // Новая игра (Жн.1): память игры и забега с нуля, профиль остаётся.
                    reyvec_script::lock_progress(&world.progress()).new_game();
                    if let Some(story) = world.story() {
                        let mut h = reyvec_script::lock_story(&story);
                        if let Err(e) = h.restart(chapter.as_deref()) {
                            tracing::warn!("Новая игра: глава: {e}");
                        }
                    }
                    changed = true;
                }
                Command::SaveGame(path, coins, reply) => {
                    let saved = levels
                        .save(&mut world, coins)
                        .and_then(|save| write_game(&path, &save));
                    let _ = reply.send(saved);
                }
                Command::LoadGame(mut new, save, reply) => {
                    match levels.restore(&save, &mut new) {
                        Ok(notes) => {
                            // Память игры из сохранения — в общую память (профиль остаётся).
                            let loaded = reyvec_script::lock_progress(&new.progress()).saved();
                            {
                                let host = world.progress();
                                let mut p = reyvec_script::lock_progress(&host);
                                p.game = loaded.game;
                                p.run = loaded.run;
                            }
                            new.keep_progress_from(&world);
                            let old = world.take_all_shape_mail();
                            shared.mail.lock().expect("почта фигур").append(old);
                            *shared.story.lock().expect("сюжет") = new.story();
                            world = *new;
                            world.continue_from(start + step_index as f64 * step);
                            recorder =
                                crate::replay::Recorder::new(start + step_index as f64 * step);
                            passed = None;
                            for note in &notes {
                                tracing::warn!("Загрузка игры: {note}");
                            }
                            let _ = reply.send(Ok(format!("игра загружена: {}", save.level)));
                        }
                        Err(e) => {
                            let _ = reply.send(Err(e));
                        }
                    }
                    changed = true;
                }
                Command::Save(path, scene, reply) => {
                    let _ = reply.send(save_to(&mut world, &path, &scene));
                }
                Command::Load(path, scene, reply) => {
                    let loaded = load_from(&mut world, &path, &scene);
                    if loaded.is_ok() {
                        recorder.break_off("загрузка сохранения");
                    }
                    let _ = reply.send(loaded);
                    changed = true;
                }
                Command::Replay(path, scene, reply) => {
                    let file = match &passed {
                        Some(file) if recorder.is_broken() => Ok(file.clone()),
                        _ => recorder.finish(&scene, &mut world),
                    };
                    let _ = reply.send(file.and_then(|f| replay_to(&f, &path)));
                }
            }
        }
        if changed {
            // Чтобы на паузе было видно, что сделала команда (герой переставлен).
            world.refresh();
            let snapshot = world.snapshot();
            let mut frames = shared.frames.lock().expect("снимки логики");
            frames.prev = snapshot.clone();
            frames.cur = snapshot;
        }
        if shared.debug_on.load(Ordering::Relaxed)
            && (changed
                || shared
                    .debug_view
                    .lock()
                    .expect("отладочный показ")
                    .is_none())
        {
            publish_debug(&mut world, shared, &mut logged);
        }
        // Ведомые часы (Бп.1): шаг — когда дали время игры на целый шаг.
        let driven = {
            let mut d = shared.driven.lock().expect("ведомые часы");
            let owe = interval.as_secs_f64();
            if !d.on {
                None
            } else if d.owed + 1e-9 >= owe {
                d.owed = (d.owed - owe).max(0.0);
                d.busy = true;
                Some(true)
            } else {
                d.busy = false;
                shared.driven_done.notify_all();
                Some(false)
            }
        };
        match driven {
            Some(true) => {}
            Some(false) => {
                std::thread::park_timeout(DRIVEN_IDLE);
                next = Instant::now() + interval;
                continue;
            }
            None => {
                if now < next {
                    std::thread::park_timeout(next - now);
                    continue;
                }
                // Отстали сильно — не догоняем, а продолжаем с текущего момента.
                let behind = ((now - next).as_secs_f64() / interval.as_secs_f64()) as u32;
                if behind > MAX_CATCH_UP {
                    next = now;
                }
            }
        }
        let stepping = shared.debug_paused.load(Ordering::Relaxed)
            && !shared.paused.load(Ordering::Relaxed)
            && shared
                .step_requests
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                .is_ok();
        if !stepping
            && (shared.paused.load(Ordering::Relaxed)
                || shared.debug_paused.load(Ordering::Relaxed))
        {
            // Время сцены стоит: шаг не делается. Нажатия, пришедшие на паузе, читаются
            // и выбрасываются, чтобы после неё герой не прыгнул сам.
            input.read(&shared.input);
            next += interval;
            continue;
        }
        let started = Instant::now();
        let frame = input.read(&shared.input);
        world.set_input(frame);
        {
            // Взрыв срабатывает один раз: забираем его, место и кнопка остаются.
            let mut p = shared.pointer.lock().expect("мышь");
            world.set_pointer(*p);
            recorder.step(frame, *p);
            p.blast = false;
        }
        if let Some(ms) = input.latency_ms() {
            shared
                .input_us
                .store(((ms * 1000.0) as u64).max(1), Ordering::Relaxed);
        }
        let delivered = std::mem::take(&mut *shared.delivered.lock().expect("почта фигур"));
        if !delivered.is_empty() {
            world.deliver_shapes(&delivered);
        }
        step_index += 1;
        world.update_at(start + step_index as f64 * step);
        recorder.observe(&mut world);
        let mail = world.take_shape_mail();
        if !mail.is_empty() {
            shared.mail.lock().expect("почта фигур").append(mail);
        }
        let snapshot = world.snapshot();
        let took = started.elapsed().as_secs_f64() * 1e6;
        average_us = if step_index == 1 {
            took
        } else {
            average_us * 0.95 + took * 0.05
        };
        {
            let mut frames = shared.frames.lock().expect("снимки логики");
            frames.prev = std::mem::replace(&mut frames.cur, snapshot);
            frames.cur_at = Instant::now();
        }
        if shared.debug_on.load(Ordering::Relaxed) {
            publish_debug(&mut world, shared, &mut logged);
        }
        shared.steps.store(step_index, Ordering::Relaxed);
        shared.step_us.store(average_us as u64, Ordering::Relaxed);
        next += interval;
    }
}

/// Отладочный показ (9.19): собрать и положить для окна, новые сигналы — в журнал.
fn publish_debug(world: &mut SceneWorld, shared: &Shared, logged: &mut u64) {
    let view = world.debug_view();
    *shared.debug_view.lock().expect("отладочный показ") = Some(view);
    let recent = world.recent_signals();
    let last = recent.last().map_or(0, |r| r.0);
    if last < *logged {
        // Новый мир (файл сохранили): шаги считаются заново.
        *logged = 0;
    }
    for (step, name, signal) in recent {
        if step > *logged {
            let who = if name.is_empty() {
                "без имени"
            } else {
                &name
            };
            tracing::info!("Сигнал: «{who}» — {}", signal.name());
        }
    }
    *logged = (*logged).max(last);
}

/// Пишет сохранение игры в файл (Пр.5).
pub(crate) fn write_game(path: &std::path::Path, save: &crate::GameSave) -> Result<String, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не создать {}: {e}", dir.display()))?;
    }
    std::fs::write(path, save.to_text())
        .map_err(|e| format!("не записать {}: {e}", path.display()))?;
    Ok(format!("игра сохранена: {}", path.display()))
}

/// Пишет сохранение мира в файл.
fn save_to(world: &mut SceneWorld, path: &std::path::Path, scene: &str) -> Result<String, String> {
    let mut state = world.save();
    state.scene = scene.to_owned();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не создать {}: {e}", dir.display()))?;
    }
    std::fs::write(path, state.to_text())
        .map_err(|e| format!("не записать {}: {e}", path.display()))?;
    Ok(format!("сохранено: {}", path.display()))
}

/// Пишет запись игры в файл (Дт.2).
fn replay_to(file: &crate::replay::ReplayFile, path: &std::path::Path) -> Result<String, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не создать {}: {e}", dir.display()))?;
    }
    std::fs::write(path, file.to_text())
        .map_err(|e| format!("не записать {}: {e}", path.display()))?;
    let end = file
        .outcome
        .as_ref()
        .and_then(|o| o.travel.as_ref())
        .map(|t| format!(", «{}» до: {}", file.scene, t.title()))
        .unwrap_or_default();
    Ok(format!(
        "запись: {} шагов ({:.0} с){end} — {}",
        file.steps,
        file.steps as f64 * STEP.as_secs_f64(),
        path.display()
    ))
}

/// Читает сохранение из файла и кладёт поверх мира.
fn load_from(
    world: &mut SceneWorld,
    path: &std::path::Path,
    scene: &str,
) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| format!("сохранения нет: {} (сначала F5)", path.display()))?;
    let state = crate::SaveState::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if !state.scene.is_empty() && state.scene != scene {
        return Err(format!(
            "это сохранение сцены «{}», а открыта «{scene}»",
            state.scene
        ));
    }
    let notes = world.load(&state)?;
    if notes.is_empty() {
        Ok(format!("загружено: {}", path.display()))
    } else {
        // Уровень поменяли после сохранения (Сб.1): чего нет — пропущено.
        let shown: Vec<&str> = notes.iter().take(3).map(String::as_str).collect();
        Ok(format!(
            "загружено: {}; пропущено {}: {}{}",
            path.display(),
            notes.len(),
            shown.join("; "),
            if notes.len() > 3 { "…" } else { "" }
        ))
    }
}
