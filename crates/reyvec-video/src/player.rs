//! Проигрыватель ролика (Вд.2): поток распаковывает кадры наперёд, часы ролика решают,
//! какой кадр показывать сейчас.
//!
//! Игра каждый кадр зовёт [`Player::advance`] с прошедшим временем и, если кадр сменился,
//! берёт [`Player::frame`] — готовые точки RGBA. Распаковка и перевод цвета идут в своём
//! потоке и не задерживают кадр игры. Поток держит наготове несколько кадров ([`AHEAD`]);
//! если он не успевает, проигрыватель пропускает опоздавшие кадры, а не замедляет ролик.
//!
//! Время. Часы ролика считают секунды «от начала проигрывания»: при повторе по кругу они не
//! сбрасываются, а кадры каждого следующего круга получают время `круг × длина + время`.
//! Так сравнение «кадр уже пора показывать?» одно и то же на стыке кругов.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::{Video, VideoError, VideoInfo};

/// Сколько готовых кадров поток держит наперёд. Кадр 1080p — 8 МБ, восемь — 64 МБ.
pub const AHEAD: usize = 8;

/// Кадр, готовый к показу.
#[derive(Debug)]
pub struct Frame {
    /// Время на часах проигрывателя (с учётом кругов), в секундах.
    pub at: f64,
    /// Время внутри ролика.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    /// Точки RGBA, строки сверху вниз.
    pub rgba: Vec<u8>,
}

/// Как играть ролик.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerOptions {
    /// По кругу: после конца — снова с начала.
    pub looping: bool,
    /// Начать сразу (иначе стоит на первом кадре до [`Player::play`]).
    pub autoplay: bool,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            looping: false,
            autoplay: true,
        }
    }
}

/// Общее у проигрывателя и потока распаковки.
struct Shared {
    state: Mutex<State>,
    /// Будит поток: место в очереди освободилось, перемотка или конец.
    wake: Condvar,
}

struct State {
    queue: VecDeque<Arc<Frame>>,
    /// Растёт при каждой перемотке: кадры старой «эпохи» поток выбрасывает.
    epoch: u64,
    /// Куда перемотать (время в ролике и на часах), если попросили.
    seek: Option<(f64, f64)>,
    /// Поток дошёл до конца ролика (без повтора) и больше кадров не будет.
    done: bool,
    /// Ошибка распаковки: поток остановился.
    error: Option<VideoError>,
    stop: bool,
}

/// Проигрыватель одного ролика. Поток распаковки живёт, пока живёт проигрыватель.
pub struct Player {
    path: PathBuf,
    info: VideoInfo,
    options: PlayerOptions,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    clock: f64,
    playing: bool,
    current: Option<Arc<Frame>>,
    /// Растёт с каждым новым показанным кадром.
    serial: u64,
}

impl Player {
    /// Открывает ролик и запускает поток распаковки. Ошибки файла видны сразу.
    pub fn open(path: impl AsRef<Path>, options: PlayerOptions) -> Result<Self, VideoError> {
        Self::open_with_threads(path, options, 0)
    }

    /// То же с числом потоков распаковки внутри декодера (0 — по числу ядер).
    pub fn open_with_threads(
        path: impl AsRef<Path>,
        options: PlayerOptions,
        threads: u32,
    ) -> Result<Self, VideoError> {
        let path = path.as_ref().to_path_buf();
        let video = Video::open_with_threads(&path, threads)?;
        let info = video.info().clone();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                queue: VecDeque::new(),
                epoch: 0,
                seek: None,
                done: false,
                error: None,
                stop: false,
            }),
            wake: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        let looping = options.looping;
        let thread = std::thread::Builder::new()
            .name("reyvec-video".into())
            .spawn(move || decode_loop(video, &worker, looping))
            .map_err(|e| VideoError::Io(format!("поток распаковки не запустился: {e}")))?;
        let mut player = Self {
            path,
            info,
            options,
            shared,
            thread: Some(thread),
            clock: 0.0,
            playing: options.autoplay,
            current: None,
            serial: 0,
        };
        // Первый кадр показывается сразу, даже на паузе.
        player.advance(0.0);
        Ok(player)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn info(&self) -> &VideoInfo {
        &self.info
    }

    pub fn options(&self) -> PlayerOptions {
        self.options
    }

    /// Двигает часы на `dt` секунд (если ролик играет) и берёт кадр, которому пора.
    /// `true` — показанный кадр сменился. Первый кадр после открытия или перемотки может
    /// прийти на несколько вызовов позже: поток его ещё распаковывает.
    pub fn advance(&mut self, dt: f64) -> bool {
        if self.playing {
            self.clock += dt.max(0.0);
        }
        let mut changed = false;
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        // Без текущего кадра (сразу после открытия или перемотки) берём первый готовый.
        while let Some(front) = state.queue.front() {
            if self.current.is_some() && front.at > self.clock + 1e-9 {
                break;
            }
            self.current = state.queue.pop_front();
            changed = true;
        }
        let finished = state.done && state.queue.is_empty();
        drop(state);
        if changed {
            self.serial += 1;
            self.shared.wake.notify_all();
        }
        // Конец без повтора: часы встают на длине ролика.
        if finished && !self.options.looping && self.clock >= self.info.duration {
            self.clock = self.info.duration;
            self.playing = false;
        }
        changed
    }

    /// Кадр, который сейчас на экране.
    pub fn frame(&self) -> Option<&Arc<Frame>> {
        self.current.as_ref()
    }

    /// Растёт с каждой сменой кадра: по нему видно, что картинку пора обновить.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Время внутри ролика сейчас, в секундах.
    pub fn time(&self) -> f64 {
        let d = self.info.duration;
        if self.options.looping && d > 0.0 {
            self.clock.rem_euclid(d)
        } else {
            self.clock.min(d)
        }
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Ролик доиграл до конца (без повтора) и стоит на последнем кадре.
    pub fn ended(&self) -> bool {
        !self.options.looping && !self.playing && self.clock >= self.info.duration
    }

    pub fn play(&mut self) {
        if self.ended() {
            self.seek(0.0);
        }
        self.playing = true;
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Перематывает на `seconds` от начала ролика. Кадр с нового места придёт, когда поток
    /// его распакует (от ближайшего ключевого кадра).
    pub fn seek(&mut self, seconds: f64) {
        let target = seconds.clamp(0.0, self.info.duration);
        self.clock = target;
        self.current = None;
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.epoch += 1;
        state.queue.clear();
        state.done = false;
        state.seek = Some((target, target));
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Ошибка распаковки, если поток на ней остановился.
    pub fn error(&self) -> Option<VideoError> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .error
            .clone()
    }

    /// Ждёт, пока поток положит хотя бы один кадр (или кончит ролик). Для проверок и для
    /// миниатюр; в игре не нужно — там кадр просто придёт позже.
    pub fn wait_ready(&mut self) {
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        while state.queue.is_empty() && !state.done && state.error.is_none() {
            state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        drop(state);
        self.advance(0.0);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop = true;
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Поток распаковки: кладёт кадры в очередь, пока в ней есть место.
fn decode_loop(mut video: Video, shared: &Shared, looping: bool) {
    let duration = video.info().duration;
    // Сдвиг часов текущего круга: 0, длина, 2 × длина…
    let mut base = 0.0;
    let mut epoch = 0;
    loop {
        // Ждём места в очереди, перемотки или остановки.
        {
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if state.stop {
                    return;
                }
                if let Some((time, at)) = state.seek.take() {
                    epoch = state.epoch;
                    base = at - time;
                    if let Err(e) = video.seek(time) {
                        state.error = Some(e);
                        state.done = true;
                    }
                }
                if state.queue.len() < AHEAD && !state.done {
                    break;
                }
                state = shared.wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        }
        // Распаковка — без замка: проигрыватель в это время свободно берёт кадры.
        let next = video.next_frame();
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.epoch != epoch || state.seek.is_some() {
            // Пока распаковывали, попросили перемотку: этот кадр уже не нужен.
            continue;
        }
        match next {
            Ok(Some(p)) => {
                let frame = Frame {
                    at: base + p.time,
                    time: p.time,
                    width: p.width,
                    height: p.height,
                    rgba: p.to_rgba(),
                };
                state.queue.push_back(Arc::new(frame));
            }
            Ok(None) if looping && duration > 0.0 => {
                base += duration;
                if let Err(e) = video.seek(0.0) {
                    state.error = Some(e);
                    state.done = true;
                }
            }
            Ok(None) => state.done = true,
            Err(e) => {
                tracing::warn!("видео: {e}");
                state.error = Some(e);
                state.done = true;
            }
        }
        drop(state);
        shared.wake.notify_all();
    }
}
