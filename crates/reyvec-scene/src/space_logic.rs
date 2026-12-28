//! Физика и логика сцены «3D» в своём потоке (10.2, как 2D-логика в решении 0010).
//!
//! До 10.2 физика 3D шагала в потоке рисования: каждое тело отнимало время у кадра.
//! Теперь мир [`SpacePhysics`] живёт только в потоке «логика 3D». Поток шагает ровно
//! [`STEP`] за шагом, догоняя часы, которые выставляет рисование ([`SpaceLogic::set_clock`]):
//! стоп-кадр и замедление времени сцены работают как раньше. После каждого шага поток
//! кладёт снимок (места тел и деталей, глаза человечка, числа). Рисование берёт два
//! последних снимка и дорисовывает движение между ними ([`SpaceLogic::places`]): на
//! мониторе 144 Гц коробки едут плавно, хотя физика шагает 60 раз в секунду. Цена —
//! задержка в один шаг (16,7 мс), как у 2D-логики.
//!
//! Редкие команды (взрыв, нажать кнопку, встать человечком) ждут ответа потока, но не
//! дольше [`REPLY_WAIT`]. Частые (куда идти, отладочный показ) кладутся в общие данные.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use glam::{EulerRot, Quat, Vec3};
use reyvec_game::physics3d::STEP;
use reyvec_space::ObjectPlace;

use crate::space_physics::{Event3, SpaceDebug, SpacePhysics, SpacePhysicsStats};

/// Сколько рисование ждёт ответа на редкую команду.
pub const REPLY_WAIT: Duration = Duration::from_millis(250);

/// Если часы ушли вперёд больше чем на столько шагов (окно тянули, отладчик), догонять
/// не пытаемся: физика продолжает с нынешнего времени.
const MAX_CATCH_UP: u32 = 5;

/// Сколько поток спит, если его не будят (часы стоят: пауза или стоп-кадр).
const IDLE: Duration = Duration::from_millis(20);

enum Command {
    Blast([f32; 3], f32, f32, Sender<usize>),
    Press([f32; 3], [f32; 3], Sender<Option<String>>),
    Strike(Sender<usize>),
    Dash(Sender<bool>),
    UseSpot(Sender<Option<(String, String)>>),
    StartWalk([f32; 3], Sender<()>),
    StopWalk(Sender<()>),
    /// Правка земли от рисования (10.17); ответа не ждёт.
    Terrain(reyvec_terrain::TerrainEdit),
}

/// Снимок мира после шага.
#[derive(Clone, Debug, Default)]
struct Snapshot {
    /// Время сцены этого снимка, с.
    time: f64,
    places: Vec<ObjectPlace>,
    /// Спрятанные скриптом предметы (С.6) и предметы дальних частей уровня (Ур.13б).
    hidden: Vec<usize>,
    /// Лампы дальних частей уровня (Ур.13б).
    hidden_lamps: Vec<usize>,
    /// Тряска камеры (С.6в), м.
    shake: f32,
    /// Камера уровня от скрипта (Кам.1).
    shot: Option<(String, Option<f32>)>,
    eye: Option<[f32; 3]>,
    /// Акустика от скрипта (Зф.2).
    acoustics: Option<reyvec_frame::Acoustics>,
    stats: SpacePhysicsStats,
    /// Карта верха текущей воды (10.20) для лучей.
    flow: Option<Arc<reyvec_terrain::TerrainRays>>,
    /// Модели, которые ведёт мир (Жн.25).
    meshes: Vec<reyvec_space::MeshPlace>,
}

struct Shared {
    /// Прошлый и последний снимки.
    snaps: Mutex<(Snapshot, Snapshot)>,
    /// Часы сцены от рисования (биты `f64`); `NaN` — ещё не выставлены.
    clock: AtomicU64,
    stop: AtomicBool,
    walking: AtomicBool,
    /// Куда идти человечку (м/с вдоль земли) и прыгнуть ли; прыжок гасится шагом.
    walk: Mutex<([f32; 3], bool)>,
    events: Mutex<Vec<Event3>>,
    /// Звуки из скриптов (С.6в), ещё не взятые программой.
    cues: Mutex<Vec<crate::GameEvent>>,
    /// Правки земли из скриптов (10.17), ещё не взятые рисованием.
    terrain_edits: Mutex<Vec<reyvec_terrain::TerrainEdit>>,
    block_edits: Mutex<Vec<reyvec_space::block_world::BlockEdit>>,
    /// Следы на предметах из скриптов (Мт.8/9), ещё не взятые рисованием.
    marks: Mutex<Vec<reyvec_space::SpaceMark>>,
    /// Отладочный показ (9.19): откуда смотреть и как далеко; `None` — выключен.
    debug_from: Mutex<Option<([f32; 3], f32)>>,
    debug: Mutex<Option<SpaceDebug>>,
    /// Камера за плечом (Жн.23): куда от глаз человечка смотреть лучом, как далеко и
    /// на сколько метров поднять начало луча от глаз; ответ — свободные метры.
    boom_ask: Mutex<Option<([f32; 3], f32, f32)>>,
    boom: Mutex<Option<f32>>,
    /// Здоровье героя (Жн.16 в 3D) после последнего шага: сейчас и полное.
    hero_health: Mutex<Option<(u32, u32)>>,
    /// «Место» рядом с героем (Жн.5 в 3D): что там сделать.
    near_spot: Mutex<Option<String>>,
    steps: AtomicU64,
    /// Последние часы, которые поток уже взял в расчёт (биты `f64`; `NaN` — ещё ни одних).
    seen: AtomicU64,
}

/// Поток физики и логики сцены «3D».
pub struct SpaceLogic {
    commands: Sender<Command>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl SpaceLogic {
    /// Запускает поток с миром `physics`.
    pub fn start(physics: SpacePhysics) -> Self {
        let first = snapshot(&physics, f64::NAN);
        let shared = Arc::new(Shared {
            snaps: Mutex::new((first.clone(), first)),
            clock: AtomicU64::new(f64::NAN.to_bits()),
            stop: AtomicBool::new(false),
            walking: AtomicBool::new(physics.walking()),
            walk: Mutex::new(([0.0; 3], false)),
            events: Mutex::new(Vec::new()),
            cues: Mutex::new(Vec::new()),
            terrain_edits: Mutex::new(Vec::new()),
            block_edits: Mutex::new(Vec::new()),
            marks: Mutex::new(Vec::new()),
            debug_from: Mutex::new(None),
            debug: Mutex::new(None),
            boom_ask: Mutex::new(None),
            boom: Mutex::new(None),
            hero_health: Mutex::new(None),
            near_spot: Mutex::new(None),
            steps: AtomicU64::new(0),
            seen: AtomicU64::new(f64::NAN.to_bits()),
        });
        let (tx, rx) = channel();
        let inner = shared.clone();
        let thread = std::thread::Builder::new()
            .name("логика 3D".into())
            .spawn(move || run(physics, &rx, &inner))
            .expect("поток логики 3D");
        Self {
            commands: tx,
            shared,
            thread: Some(thread),
        }
    }

    /// Время сцены сейчас, с. Поток делает шаги, пока не догонит его.
    pub fn set_clock(&self, time: f64) {
        self.shared.clock.store(time.to_bits(), Ordering::Release);
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    /// Места тел и деталей на время `time`: между двумя последними снимками. Рисование
    /// отстаёт от физики на шаг, поэтому почти всегда есть оба конца отрезка.
    pub fn places(&self, time: f64) -> Vec<ObjectPlace> {
        let snaps = lock(&self.shared.snaps);
        let (prev, cur) = (&snaps.0, &snaps.1);
        let t = blend(prev.time, cur.time, time);
        if t >= 1.0 || prev.places.len() != cur.places.len() {
            return cur.places.clone();
        }
        prev.places
            .iter()
            .zip(&cur.places)
            .map(|(a, b)| lerp_place(a, b, t))
            .collect()
    }

    /// Модели, которые ведёт мир (Жн.25), на время `time`: место и поворот между двумя
    /// снимками, анимация — по последнему (её момент сдвинут на прошедшее время).
    pub fn mesh_places(&self, time: f64) -> Vec<reyvec_space::MeshPlace> {
        let snaps = lock(&self.shared.snaps);
        let (prev, cur) = (&snaps.0, &snaps.1);
        let t = blend(prev.time, cur.time, time);
        cur.meshes
            .iter()
            .map(|b| {
                let Some(a) = prev
                    .meshes
                    .iter()
                    .find(|a| a.mesh == b.mesh)
                    .filter(|_| t < 1.0)
                else {
                    return *b;
                };
                let at = Vec3::from(a.at).lerp(Vec3::from(b.at), t).to_array();
                let q = quat(a.turn).slerp(quat(b.turn), t);
                let (z, y, x) = q.to_euler(EulerRot::ZYX);
                let time = if a.clip == b.clip && b.time >= a.time {
                    a.time + (b.time - a.time) * t
                } else {
                    b.time
                };
                reyvec_space::MeshPlace {
                    at,
                    turn: [x.to_degrees(), y.to_degrees(), z.to_degrees()],
                    time,
                    ..*b
                }
            })
            .collect()
    }

    /// Спрятанные скриптом предметы по последнему снимку (С.6).
    pub fn hidden(&self) -> Vec<usize> {
        let snaps = self.shared.snaps.lock().unwrap_or_else(|e| e.into_inner());
        snaps.1.hidden.clone()
    }

    /// Лампы дальних частей уровня по последнему снимку (Ур.13б).
    pub fn hidden_lamps(&self) -> Vec<usize> {
        let snaps = self.shared.snaps.lock().unwrap_or_else(|e| e.into_inner());
        snaps.1.hidden_lamps.clone()
    }

    /// Камера уровня, которую включил скрипт, по последнему снимку (Кам.1).
    pub fn shot(&self) -> Option<(String, Option<f32>)> {
        let snaps = self.shared.snaps.lock().unwrap_or_else(|e| e.into_inner());
        snaps.1.shot.clone()
    }

    /// Тряска камеры по последнему снимку (С.6в), м.
    pub fn shake(&self) -> f32 {
        let snaps = self.shared.snaps.lock().unwrap_or_else(|e| e.into_inner());
        snaps.1.shake
    }

    /// Звуки из скриптов с прошлого вызова (С.6в).
    pub fn take_cues(&self) -> Vec<crate::GameEvent> {
        std::mem::take(&mut *lock(&self.shared.cues))
    }

    /// Глаза человечка на время `time` (между снимками, как [`Self::places`]).
    pub fn walker_eye(&self, time: f64) -> Option<[f32; 3]> {
        if !self.walking() {
            return None;
        }
        let snaps = lock(&self.shared.snaps);
        let b = snaps.1.eye?;
        let Some(a) = snaps.0.eye else {
            return Some(b);
        };
        let t = blend(snaps.0.time, snaps.1.time, time).min(1.0);
        Some(Vec3::from(a).lerp(Vec3::from(b), t).to_array())
    }

    /// Акустика, которую выбрал скрипт на последнем шаге (Зф.2); `None` — как в файле.
    pub fn script_acoustics(&self) -> Option<reyvec_frame::Acoustics> {
        lock(&self.shared.snaps).1.acoustics
    }

    /// Ходит ли человечек.
    pub fn walking(&self) -> bool {
        self.shared.walking.load(Ordering::Acquire)
    }

    /// Камера за плечом (Жн.23): после каждого шага поток пускает луч от глаз
    /// человечка (поднятых на `lift` м) по `dir` не дальше `max` м. Возвращает
    /// свободные метры прошлого шага (`None`, пока поток не успел).
    pub fn boom(&self, dir: [f32; 3], max: f32, lift: f32) -> Option<f32> {
        *lock(&self.shared.boom_ask) = Some((dir, max, lift));
        *lock(&self.shared.boom)
    }

    /// Куда идти (м/с вдоль земли) и прыгнуть ли. Прыжок держится до шага, который его взял.
    pub fn walk(&self, wish: [f32; 3], jump: bool) {
        let mut w = lock(&self.shared.walk);
        w.0 = wish;
        w.1 |= jump;
    }

    /// Встать человечком так, чтобы глаза были в `eye`.
    pub fn start_walk(&self, eye: [f32; 3]) {
        self.call(|tx| Command::StartWalk(eye, tx));
    }

    /// Убрать человечка.
    pub fn stop_walk(&self) {
        self.call(Command::StopWalk);
    }

    /// Взрыв: сколько тел задело (0, если поток не ответил вовремя).
    pub fn blast(&self, at: [f32; 3], radius: f32, speed: f32) -> usize {
        self.call(|tx| Command::Blast(at, radius, speed, tx))
            .unwrap_or(0)
    }

    /// Правка земли (10.17), уже сделанная рисованием у себя: поток повторяет её на своей
    /// карте и перестраивает задетые куски физики. Ответа не ждёт.
    pub fn edit_terrain(&self, edit: reyvec_terrain::TerrainEdit) {
        if self.commands.send(Command::Terrain(edit)).is_ok()
            && let Some(t) = &self.thread
        {
            t.thread().unpark();
        }
    }

    /// Правки земли из скриптов с прошлого вызова: рисование повторяет их у себя.
    pub fn take_terrain_edits(&self) -> Vec<reyvec_terrain::TerrainEdit> {
        std::mem::take(&mut *lock(&self.shared.terrain_edits))
    }

    /// Правки сеток блоков из скриптов (Кб.8) с прошлого вызова: рисование повторяет их.
    pub fn take_block_edits(&self) -> Vec<reyvec_space::block_world::BlockEdit> {
        std::mem::take(&mut *lock(&self.shared.block_edits))
    }

    /// Следы на предметах из скриптов (Мт.8/9) с прошлого вызова.
    pub fn take_marks(&self) -> Vec<reyvec_space::SpaceMark> {
        std::mem::take(&mut *lock(&self.shared.marks))
    }

    /// E: нажать кнопку, на которую смотрят глаза. Имя нажатой кнопки.
    pub fn press(&self, eye: [f32; 3], dir: [f32; 3]) -> Option<String> {
        self.call(|tx| Command::Press(eye, dir, tx)).flatten()
    }

    /// Здоровье героя (Жн.16 в 3D): сейчас и полное; `None` — неуязвим или поток ещё
    /// не шагал.
    pub fn hero_health(&self) -> Option<(u32, u32)> {
        *lock(&self.shared.hero_health)
    }

    /// «Место» рядом с героем (Жн.5 в 3D): что там сделать; `None` — рядом нет.
    pub fn near_spot(&self) -> Option<String> {
        lock(&self.shared.near_spot).clone()
    }

    /// E у «Места» рядом с героем: имя предмета и надпись.
    pub fn use_spot(&self) -> Option<(String, String)> {
        self.call(Command::UseSpot).flatten()
    }

    /// Удар героя (Жн.16 в 3D): сколько врагов задело.
    pub fn strike(&self) -> usize {
        self.call(Command::Strike).unwrap_or(0)
    }

    /// Рывок героя (Жн.24): `false` — рывка нет.
    pub fn dash(&self) -> bool {
        self.call(Command::Dash).unwrap_or(false)
    }

    /// Сигналы деталей с прошлого вызова.
    pub fn take_events(&self) -> Vec<Event3> {
        std::mem::take(&mut *lock(&self.shared.events))
    }

    /// Отладочный показ (9.19): после каждого шага поток собирает его вокруг `eye`.
    /// Возвращает показ последнего шага (пустой, пока поток не успел).
    pub fn debug_view(&self, eye: [f32; 3], radius: f32) -> SpaceDebug {
        *lock(&self.shared.debug_from) = Some((eye, radius));
        let ready = lock(&self.shared.debug).clone();
        if ready.is_none() {
            // Первый кадр показа: собрать сразу, не дожидаясь шага (часы могут стоять).
            if let Some(t) = &self.thread {
                t.thread().unpark();
            }
        }
        ready.unwrap_or_default()
    }

    /// Выключить отладочный показ: поток перестаёт его собирать.
    pub fn debug_off(&self) {
        *lock(&self.shared.debug_from) = None;
        *lock(&self.shared.debug) = None;
    }

    /// Числа для панели (последний шаг).
    pub fn stats(&self) -> SpacePhysicsStats {
        lock(&self.shared.snaps).1.stats
    }

    /// Сколько шагов сделано.
    pub fn steps(&self) -> u64 {
        self.shared.steps.load(Ordering::Acquire)
    }

    /// Время сцены последнего снимка (`NaN` — шагов ещё не было).
    /// Последняя карта верха текущей воды (10.20) для лучей.
    pub fn flow(&self) -> Option<Arc<reyvec_terrain::TerrainRays>> {
        lock(&self.shared.snaps).1.flow.clone()
    }

    /// Последние часы, которые поток уже взял в расчёт ([`Self::set_clock`]); `NaN` — ещё
    /// ни одних. Первые часы — только точка отсчёта, поэтому проверкам, которые шагают
    /// по одному шагу, нужно дождаться, пока поток их увидит: иначе он может взять за
    /// отсчёт уже следующие часы, и шаг, которого ждёт проверка, не случится никогда.
    pub fn seen_clock(&self) -> f64 {
        f64::from_bits(self.shared.seen.load(Ordering::Acquire))
    }

    pub fn time(&self) -> f64 {
        lock(&self.shared.snaps).1.time
    }

    /// Ждать, пока поток возьмёт в расчёт часы `time` (ведомые часы, Бп.1), но не
    /// дольше `timeout`. `false` — не дождались.
    pub fn wait_clock(&self, time: f64, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let seen = self.seen_clock();
            if seen.is_finite() && seen >= time - 1e-9 {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            if let Some(t) = &self.thread {
                t.thread().unpark();
            }
            std::thread::sleep(Duration::from_micros(200));
        }
    }

    fn call<T>(&self, make: impl FnOnce(Sender<T>) -> Command) -> Option<T> {
        let (tx, rx) = channel();
        self.commands.send(make(tx)).ok()?;
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
        rx.recv_timeout(REPLY_WAIT).ok()
    }
}

impl Drop for SpaceLogic {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Доля пути от снимка `a` к снимку `b` для времени рисования `time`. Рисование
/// показывает мир на шаг позже часов: тогда между снимками почти всегда есть отрезок.
fn blend(a: f64, b: f64, time: f64) -> f32 {
    let show = time - f64::from(STEP);
    if !a.is_finite() || !show.is_finite() || b <= a {
        return 1.0;
    }
    ((show - a) / (b - a)).clamp(0.0, 1.0) as f32
}

/// Место между двумя местами одного предмета: путь по прямой, поворот по дуге.
fn lerp_place(a: &ObjectPlace, b: &ObjectPlace, t: f32) -> ObjectPlace {
    if a.object != b.object {
        return *b;
    }
    let at = Vec3::from(a.at).lerp(Vec3::from(b.at), t).to_array();
    let q = quat(a.turn).slerp(quat(b.turn), t);
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    ObjectPlace {
        object: b.object,
        at,
        turn: [x.to_degrees(), y.to_degrees(), z.to_degrees()],
        // Неподвижность — по последнему снимку: решение уже принято физикой.
        still: b.still,
    }
}

fn quat(turn: [f32; 3]) -> Quat {
    let [x, y, z] = turn.map(f32::to_radians);
    Quat::from_euler(EulerRot::ZYX, z, y, x)
}

fn snapshot(p: &SpacePhysics, time: f64) -> Snapshot {
    Snapshot {
        time,
        places: p.places(),
        hidden: p.hidden(),
        hidden_lamps: p.hidden_lamps(),
        shake: p.shake(),
        shot: p.shot(),
        eye: p.walker_eye().map(|(eye, _)| eye),
        acoustics: p.script_acoustics(),
        stats: p.stats(),
        flow: p.flow_surface(),
        meshes: p.mesh_places(),
    }
}

fn run(mut physics: SpacePhysics, commands: &Receiver<Command>, shared: &Shared) {
    // Время сцены последнего шага; `None` — часы ещё не видели.
    let mut sim: Option<f64> = None;
    let step = f64::from(STEP);
    while !shared.stop.load(Ordering::Acquire) {
        let mut changed = false;
        // Ответы уходят после снимка: ответивший поток уже показывает их итог (глаза
        // человечка, сдвинутые взрывом тела).
        let mut replies: Vec<Box<dyn FnOnce()>> = Vec::new();
        while let Ok(c) = commands.try_recv() {
            changed = true;
            match c {
                Command::Blast(at, r, s, tx) => {
                    let hit = physics.blast(at, r, s);
                    replies.push(Box::new(move || {
                        let _ = tx.send(hit);
                    }));
                }
                Command::Press(eye, dir, tx) => {
                    let name = physics.press(eye, dir);
                    replies.push(Box::new(move || {
                        let _ = tx.send(name);
                    }));
                }
                Command::UseSpot(tx) => {
                    let used = physics.use_spot();
                    replies.push(Box::new(move || {
                        let _ = tx.send(used);
                    }));
                }
                Command::Dash(tx) => {
                    let ok = physics.dash();
                    replies.push(Box::new(move || {
                        let _ = tx.send(ok);
                    }));
                }
                Command::Strike(tx) => {
                    let hit = physics.strike();
                    replies.push(Box::new(move || {
                        let _ = tx.send(hit);
                    }));
                }
                Command::StartWalk(eye, tx) => {
                    physics.start_walk(eye);
                    replies.push(Box::new(move || {
                        let _ = tx.send(());
                    }));
                }
                Command::Terrain(edit) => {
                    if let Err(e) = physics.edit_terrain(&edit) {
                        tracing::warn!("Физика 3D: земля не перестроилась: {e}");
                    }
                }
                Command::StopWalk(tx) => {
                    physics.stop_walk();
                    replies.push(Box::new(move || {
                        let _ = tx.send(());
                    }));
                }
            }
        }
        // Почта листа (С.2г): ответ на сохранение, загруженное сохранение объёма.
        changed |= physics.serve_post();
        // Герой листа ушёл на другой лист (С.7г): сечение — по нему.
        physics.follow_sheet();
        // Части уровня рядом с героем — в игре, дальние — нет (Ур.13б).
        changed |= physics.stream_parts();
        let clock = f64::from_bits(shared.clock.load(Ordering::Acquire));
        let mut stepped = false;
        if clock.is_finite() {
            let mut now = match sim {
                Some(s) if clock >= s - step && clock - s <= step * f64::from(MAX_CATCH_UP) => s,
                // Первые часы, часы пошли назад (сцену перезапустили) или далеко вперёд:
                // отсчёт с них, шаги — когда они пойдут дальше.
                _ => clock,
            };
            while now + step <= clock + 1e-9 {
                let (wish, jump) = {
                    let mut w = lock(&shared.walk);
                    let out = *w;
                    w.1 = false;
                    out
                };
                physics.walk(wish, jump);
                physics.advance(STEP);
                now += step;
                stepped = true;
                if let Some((dir, max, lift)) = *lock(&shared.boom_ask)
                    && let Some((eye, _)) = physics.walker_eye()
                {
                    let from = [eye[0], eye[1] + lift, eye[2]];
                    *lock(&shared.boom) = Some(physics.boom(from, dir, max));
                }
                *lock(&shared.hero_health) = physics.hero_health();
                *lock(&shared.near_spot) = physics.near_spot();
                let snap = snapshot(&physics, now);
                {
                    let mut snaps = lock(&shared.snaps);
                    snaps.0 = std::mem::replace(&mut snaps.1, snap);
                }
                // Счёт шагов — после снимка: кто увидел шаг, тот видит и его снимок
                // (иначе проверка, дождавшись шага, читала прошлый снимок).
                shared.steps.fetch_add(1, Ordering::AcqRel);
            }
            sim = Some(now);
            shared.seen.store(clock.to_bits(), Ordering::Release);
        }
        if changed && !stepped {
            // Команда без шага (стоп-кадр): снимок сразу, иначе человечек и сдвинутые
            // взрывом тела ждали бы, пока пойдут часы.
            let snap = snapshot(&physics, sim.unwrap_or(f64::NAN));
            let mut snaps = lock(&shared.snaps);
            snaps.0 = snap.clone();
            snaps.1 = snap;
        }
        shared.walking.store(physics.walking(), Ordering::Release);
        for reply in replies {
            reply();
        }
        let events = physics.take_events();
        if !events.is_empty() {
            lock(&shared.events).extend(events);
        }
        let cues = physics.take_cues();
        if !cues.is_empty() {
            lock(&shared.cues).extend(cues);
        }
        let edits = physics.take_terrain_edits();
        if !edits.is_empty() {
            lock(&shared.terrain_edits).extend(edits);
        }
        let edits = physics.take_block_edits();
        if !edits.is_empty() {
            lock(&shared.block_edits).extend(edits);
        }
        let marks = physics.take_marks();
        if !marks.is_empty() {
            lock(&shared.marks).extend(marks);
        }
        let from = *lock(&shared.debug_from);
        if let Some((eye, radius)) = from
            && (stepped || changed || lock(&shared.debug).is_none())
        {
            let view = physics.debug_view(eye, radius);
            *lock(&shared.debug) = Some(view);
        }
        if !stepped {
            std::thread::park_timeout(IDLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_space::SpaceScene;
    use std::time::Instant;

    fn scene() -> SpaceScene {
        SpaceScene::parse(
            r#"(format: "reyvec-space", version: 1,
                materials: [(name: "м", color: (0.5, 0.5, 0.5))],
                objects: [
                    (name: "пол", material: "м", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
                    (name: "ящик", material: "м", at: (0.0, 3.0, 0.0),
                     shape: Box(size: (0.5, 0.5, 0.5)), body: ()),
                ])"#,
        )
        .unwrap()
    }

    /// Выставляет часы и ждёт, пока поток их увидит.
    fn set_clock_seen(logic: &SpaceLogic, time: f64) {
        logic.set_clock(time);
        let start = Instant::now();
        while logic.seen_clock().to_bits() != time.to_bits() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "поток не видит часы"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Ждёт, пока поток сделает `n` шагов.
    fn wait_steps(logic: &SpaceLogic, n: u64) {
        let start = Instant::now();
        while logic.steps() < n {
            assert!(start.elapsed() < Duration::from_secs(20), "поток не шагает");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn thread_steps_like_direct_advance() {
        let s = scene();
        let mut direct = SpacePhysics::new(&s).unwrap().unwrap();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        // Первые часы — точка отсчёта, шагов нет.
        set_clock_seen(&logic, 10.0);
        assert_eq!(logic.steps(), 0);
        // По шагу: часы на шаг вперёд, ждём шаг. Ровно как кадры 60 Гц.
        for k in 1..=90u32 {
            logic.set_clock(10.0 + f64::from(k) * f64::from(STEP));
            wait_steps(&logic, u64::from(k));
            direct.advance(STEP);
        }
        assert_eq!(logic.steps(), 90);
        let a = direct.places();
        let b = logic.places(f64::INFINITY);
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(&b) {
            assert_eq!(a.at, b.at, "тот же шаг — то же место");
        }
        assert!(b[0].at[1] < 1.0, "ящик упал: {:?}", b[0].at);
    }

    /// Ведомые часы (Бп.1): после `wait_clock` шаги этого кадра уже сделаны, без
    /// отдельного ожидания шагов; полтора шага на кадр — остаток копится.
    #[test]
    fn wait_clock_returns_after_the_frame_steps() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        set_clock_seen(&logic, 0.0);
        let step = f64::from(STEP);
        for k in 1..=10u32 {
            let t = f64::from(k) * step * 1.5;
            logic.set_clock(t);
            assert!(
                logic.wait_clock(t, Duration::from_secs(20)),
                "поток не догнал"
            );
            assert_eq!(logic.steps(), (f64::from(k) * 1.5 + 1e-6).floor() as u64);
        }
    }

    #[test]
    fn places_between_snapshots_are_blended() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        set_clock_seen(&logic, 0.0);
        for k in 1..=20u32 {
            logic.set_clock(f64::from(k) * f64::from(STEP));
            wait_steps(&logic, u64::from(k));
        }
        let t = logic.time();
        let step = f64::from(STEP);
        let prev = logic.places(t)[0].at[1];
        let next = logic.places(t + step)[0].at[1];
        let mid = logic.places(t + step / 2.0)[0].at[1];
        assert!(prev > mid && mid > next, "{prev} {mid} {next}");
    }

    #[test]
    fn walker_starts_and_commands_answer_on_still_clock() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::build(&s).unwrap());
        // Часы стоят (стоп-кадр): команды всё равно отвечают.
        logic.start_walk([2.0, 1.7, 0.0]);
        assert!(logic.walking());
        let eye = logic.walker_eye(0.0).expect("глаза есть сразу");
        assert!((eye[0] - 2.0).abs() < 1e-4);
        assert!(logic.blast([0.0, 3.0, 0.0], 2.0, 8.0) >= 1, "ящик задет");
        logic.stop_walk();
        assert!(!logic.walking());
        assert_eq!(logic.walker_eye(0.0), None);
    }

    /// Первые часы и следующие выставлены сразу друг за другом, пока поток ещё
    /// запускается (так бывает на загруженной машине CI): дождавшись первых, проверка
    /// всё равно получает свой шаг. Без ожидания поток мог взять за отсчёт вторые часы
    /// и не шагнуть вовсе — так падали проверки «поток не шагает» на Windows.
    #[test]
    fn first_clock_is_seen_before_stepping() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        set_clock_seen(&logic, 0.0);
        logic.set_clock(f64::from(STEP));
        wait_steps(&logic, 1);
        assert_eq!(logic.steps(), 1);
    }

    /// Дождавшись шага, видишь и его снимок: счёт шагов растёт после снимка. Раньше
    /// счёт рос до снимка, и проверка, дождавшаяся шага, изредка читала прошлый
    /// (так падал places_between_snapshots_are_blended на Windows).
    #[test]
    fn a_seen_step_has_its_snapshot() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        set_clock_seen(&logic, 0.0);
        let step = f64::from(STEP);
        for k in 1..=300u32 {
            logic.set_clock(f64::from(k) * step);
            while logic.steps() < u64::from(k) {
                std::hint::spin_loop();
            }
            let t = logic.time();
            assert!(
                (t - f64::from(k) * step).abs() < 1e-9,
                "шаг {k} виден, а снимок от {t}"
            );
        }
    }

    #[test]
    fn clock_jump_does_not_catch_up_forever() {
        let s = scene();
        let logic = SpaceLogic::start(SpacePhysics::new(&s).unwrap().unwrap());
        set_clock_seen(&logic, 0.0);
        set_clock_seen(&logic, 1000.0);
        assert_eq!(logic.steps(), 0, "скачок часов не догоняется шагами");
        logic.set_clock(1000.0 + f64::from(STEP));
        wait_steps(&logic, 1);
        assert_eq!(logic.steps(), 1);
        assert!((logic.time() - 1000.0).abs() < 0.1, "{}", logic.time());
    }
}
