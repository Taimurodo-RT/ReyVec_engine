//! ReyVec: видео (Вд.1).
//!
//! Ролики в сжатии AV1 — открытом и бесплатном (в отличие от Bink, за который платят).
//! Файл `.webm` или `.mp4` открывается [`Video::open`], [`Video::info`] говорит размер,
//! частоту кадров и длину, [`Video::next_frame`] отдаёт кадры по порядку,
//! [`Video::seek`] перематывает. Кадр приходит как три плоскости YUV ([`Picture`]) —
//! так его хранит сжатие; [`Picture::to_rgba`] переводит в обычные цвета на процессоре.
//! Этот перевод — эталон для будущего перевода шейдером (Вд.4).
//!
//! Распаковка идёт на процессоре через rav1d в несколько потоков. Для показа в игре —
//! [`Player`] (Вд.2): свой поток распаковывает наперёд, часы ролика выбирают кадр.
//! Звук ролика — следующий шаг (Вд.3).
//!
//! Запись (Рл.1): [`Recorder`] пишет кадры игры в `.avi` (кадр — картинка JPEG);
//! [`compress`] пережимает его в `.mp4` или `.webm` программой ffmpeg (Рл.3).

mod av1;
mod color;
mod compress;
mod demux;
mod player;
mod record;

pub use compress::{COMPRESSED_EXTENSIONS, Compressed, compress, find_ffmpeg, wants_compression};
pub use player::{AHEAD, Frame, Player, PlayerOptions};
pub use record::{MovieSummary, Recorder};

use std::collections::VecDeque;
use std::fmt;
use std::path::Path;

/// Расширения файлов, которые открывает [`Video::open`].
pub const VIDEO_EXTENSIONS: &[&str] = &["webm", "mkv", "mp4", "m4v", "mov"];

/// Похоже ли имя файла на ролик (по расширению; что внутри AV1, узнаёт только `open`).
pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Что пошло не так при открытии или чтении ролика. Тексты — для человека.
#[derive(Debug, Clone, PartialEq)]
pub enum VideoError {
    /// Файл не открылся или не читается.
    Io(String),
    /// Файл не похож на ролик или испорчен.
    Format(String),
    /// Ролик сжат не AV1 (в строке — чем сжат).
    Codec(String),
    /// Сжатые данные AV1 не распаковались.
    Decode(String),
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(s) | Self::Format(s) | Self::Decode(s) => f.write_str(s),
            Self::Codec(c) => write!(
                f,
                "ролик сжат {c}, а движок читает только AV1. Пересожмите, например: \
                 ffmpeg -i ролик -c:v libsvtav1 -crf 35 ролик.webm"
            ),
        }
    }
}

impl std::error::Error for VideoError {}

/// Вид файла-контейнера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Webm,
    Mp4,
}

/// Сведения о ролике.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// Кадров в секунду (по оглавлению файла).
    pub fps: f64,
    /// Длина в секундах.
    pub duration: f64,
    /// Сколько всего кадров.
    pub frames: usize,
    /// Сколько ключевых кадров: с них начинается распаковка после перемотки.
    pub keyframes: usize,
    pub container: Container,
}

/// Как точки хранят цвет относительно яркости.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chroma {
    /// Только яркость (чёрно-белый ролик).
    Gray,
    /// Цвет на каждые 2×2 точки — так сжато почти любое видео.
    Yuv420,
    /// Цвет на каждые 2×1 точки.
    Yuv422,
    /// Цвет у каждой точки.
    Yuv444,
}

impl Chroma {
    /// Размер плоскостей цвета U и V для кадра `width`×`height`.
    pub fn plane_size(self, width: u32, height: u32) -> (u32, u32) {
        match self {
            Self::Gray => (0, 0),
            Self::Yuv420 => (width.div_ceil(2), height.div_ceil(2)),
            Self::Yuv422 => (width.div_ceil(2), height),
            Self::Yuv444 => (width, height),
        }
    }
}

/// По какой формуле из YUV получается RGB (записано в самом ролике).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matrix {
    /// Обычное видео высокой чёткости.
    Bt709,
    /// Старое видео малого размера.
    Bt601,
    /// Плоскости уже RGB (Y = G, U = B, V = R).
    Identity,
    /// Ролик не сказал: берём BT.709 от 720 строк и выше, BT.601 ниже — как плееры.
    Unknown,
}

/// Распакованный кадр: яркость Y и цвет U, V по строкам без промежутков, по байту на точку.
#[derive(Clone, PartialEq)]
pub struct Picture {
    /// Время кадра в секундах от начала ролика.
    pub time: f64,
    /// Время в тиках контейнера (для сверки внутри крейта).
    pub(crate) timestamp: i64,
    pub width: u32,
    pub height: u32,
    pub chroma: Chroma,
    pub matrix: Matrix,
    /// Яркость 0–255 (`true`) или 16–235, как в телевидении (`false`, так почти всегда).
    pub full_range: bool,
    /// Сколько бит на точку было в ролике (8, 10 или 12); в плоскостях всегда 8.
    pub bit_depth: u8,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("time", &self.time)
            .field("size", &(self.width, self.height))
            .field("chroma", &self.chroma)
            .field("matrix", &self.matrix)
            .field("full_range", &self.full_range)
            .finish_non_exhaustive()
    }
}

impl Picture {
    /// Кадр в цветах RGBA (по 4 байта на точку, строки сверху вниз). Считает процессор.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = vec![0; self.width as usize * self.height as usize * 4];
        self.write_rgba(&mut out);
        out
    }

    /// То же, что [`Self::to_rgba`], в готовый массив длиной `width * height * 4`.
    pub fn write_rgba(&self, out: &mut [u8]) {
        color::yuv_to_rgba(self, out);
    }
}

/// Открытый ролик.
pub struct Video {
    demux: demux::Demuxer,
    decoder: av1::Decoder,
    info: VideoInfo,
    /// Кадры, которые декодер уже отдал, а мы ещё нет.
    ready: VecDeque<Picture>,
    /// Файл кончился, декодер опустошён.
    ended: bool,
    /// После перемотки: кадры раньше этого времени распаковываются, но не отдаются.
    skip_before: Option<f64>,
    scratch: Vec<Picture>,
}

impl Video {
    /// Открывает ролик и строит его оглавление. Распаковка — во столько потоков, сколько
    /// ядер у процессора.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, VideoError> {
        Self::open_with_threads(path, 0)
    }

    /// То же, что [`Self::open`], с числом потоков распаковки (0 — по числу ядер).
    pub fn open_with_threads(path: impl AsRef<Path>, threads: u32) -> Result<Self, VideoError> {
        let demux = demux::Demuxer::open(path.as_ref())?;
        if demux.index.is_empty() {
            return Err(VideoError::Format(
                "в видеодорожке нет ни одного кадра".into(),
            ));
        }
        let info = make_info(&demux);
        Ok(Self {
            demux,
            decoder: av1::Decoder::new(threads)?,
            info,
            ready: VecDeque::new(),
            ended: false,
            skip_before: None,
            scratch: Vec::new(),
        })
    }

    pub fn info(&self) -> &VideoInfo {
        &self.info
    }

    /// Следующий кадр по порядку показа или `None`, когда ролик кончился.
    pub fn next_frame(&mut self) -> Result<Option<Picture>, VideoError> {
        let half_frame = 0.5 / self.info.fps.max(1.0);
        loop {
            while let Some(mut p) = self.ready.pop_front() {
                p.time = self.demux.seconds(p.timestamp);
                if let Some(t) = self.skip_before {
                    if p.time < t - half_frame {
                        continue;
                    }
                    self.skip_before = None;
                }
                return Ok(Some(p));
            }
            if self.ended {
                return Ok(None);
            }
            self.scratch.clear();
            match self.demux.next()? {
                Some(packet) => self
                    .decoder
                    .push(&packet.data, packet.ticks, &mut self.scratch)?,
                None => {
                    self.decoder.finish(&mut self.scratch)?;
                    self.ended = true;
                }
            }
            self.ready.extend(self.scratch.drain(..));
        }
    }

    /// Перематывает на `seconds`: следующий [`Self::next_frame`] отдаст кадр, который
    /// показывается в это время. Распаковка начинается с ближайшего ключевого кадра до него,
    /// поэтому перемотка далеко от ключевого кадра дольше.
    pub fn seek(&mut self, seconds: f64) -> Result<(), VideoError> {
        let target = seconds.clamp(0.0, self.info.duration);
        let half_frame = 0.5 / self.info.fps.max(1.0);
        let index = &self.demux.index;
        let mut key = 0;
        for (i, e) in index.iter().enumerate() {
            if e.key && self.demux.seconds(e.ticks) <= target + half_frame {
                key = i;
            }
        }
        self.demux.rewind_to(key)?;
        self.decoder.flush();
        self.ready.clear();
        self.ended = false;
        self.skip_before = Some(target);
        Ok(())
    }
}

/// Сведения о ролике по оглавлению.
fn make_info(demux: &demux::Demuxer) -> VideoInfo {
    let mut times: Vec<i64> = demux.index.iter().map(|e| e.ticks).collect();
    times.sort_unstable();
    // Частота — по среднему шагу между кадрами: в WebM время записано с точностью до
    // миллисекунды, и шаги у 30 кадров в секунду идут вперемешку 33 и 34 мс.
    let span = match (times.first(), times.last()) {
        (Some(&a), Some(&b)) => demux.seconds(b - a),
        _ => 0.0,
    };
    let step = if times.len() > 1 {
        span / (times.len() - 1) as f64
    } else {
        0.0
    };
    let fps = if step > 0.0 { 1.0 / step } else { 0.0 };
    VideoInfo {
        width: demux.width,
        height: demux.height,
        fps,
        duration: span + step,
        frames: demux.index.len(),
        keyframes: demux.index.iter().filter(|e| e.key).count(),
        container: demux.container,
    }
}
