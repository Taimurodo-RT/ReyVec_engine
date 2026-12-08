//! Контейнер ролика: достаёт из файла сжатые кадры дорожки AV1 по порядку.
//!
//! Два вида файлов: WebM (он же Matroska, `.webm`/`.mkv`) и MP4 (`.mp4`). При открытии
//! строится оглавление: время каждого кадра и какие кадры ключевые — с них можно
//! начинать распаковку после перемотки.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use matroska_demuxer::{Frame as MkvFrame, MatroskaFile, TrackType};

use crate::{Container, VideoError};

/// Сжатый кадр из файла.
pub(crate) struct Packet {
    pub data: Vec<u8>,
    /// Время в «тиках» контейнера (см. [`Demuxer::seconds`]).
    pub ticks: i64,
}

/// Строка оглавления: время кадра и ключевой ли он.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub ticks: i64,
    pub key: bool,
}

pub(crate) struct Demuxer {
    pub container: Container,
    pub width: u32,
    pub height: u32,
    /// Сколько секунд в одном тике.
    pub tick: f64,
    /// Все кадры дорожки по порядку распаковки.
    pub index: Vec<Entry>,
    source: Source,
    /// Номер следующего кадра в оглавлении.
    next: usize,
}

enum Source {
    Webm {
        file: Box<MatroskaFile<BufReader<File>>>,
        track: u64,
        frame: MkvFrame,
    },
    Mp4 {
        file: BufReader<File>,
        samples: Vec<re_mp4::Sample>,
    },
}

impl Demuxer {
    pub(crate) fn open(path: &Path) -> Result<Self, VideoError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file =
            File::open(path).map_err(|e| VideoError::Io(format!("{}: {e}", path.display())))?;
        match ext.as_str() {
            "webm" | "mkv" => Self::open_webm(file),
            "mp4" | "m4v" | "mov" => Self::open_mp4(file),
            _ => Err(VideoError::Format(format!(
                "не знаю, как читать «.{ext}»: ролики бывают .webm или .mp4"
            ))),
        }
    }

    fn open_webm(file: File) -> Result<Self, VideoError> {
        let bad = |e: matroska_demuxer::DemuxError| {
            VideoError::Format(format!("файл WebM испорчен: {e}"))
        };
        let mut mkv = MatroskaFile::open(BufReader::new(file)).map_err(bad)?;
        let track = mkv
            .tracks()
            .iter()
            .find(|t| t.track_type() == TrackType::Video)
            .ok_or_else(|| VideoError::Format("в файле нет видеодорожки".into()))?;
        if track.codec_id() != "V_AV1" {
            return Err(VideoError::Codec(codec_name(track.codec_id())));
        }
        let video = track
            .video()
            .ok_or_else(|| VideoError::Format("у видеодорожки нет размера".into()))?;
        let (width, height) = (
            video.pixel_width().get() as u32,
            video.pixel_height().get() as u32,
        );
        let number = track.track_number().get();
        let tick = mkv.info().timestamp_scale().get() as f64 * 1e-9;
        // Оглавление: один проход по файлу. Данные кадров читаются и сразу забываются.
        let mut index = Vec::new();
        let mut frame = MkvFrame::default();
        while mkv.next_frame(&mut frame).map_err(bad)? {
            if frame.track == number {
                let key = frame.is_keyframe.unwrap_or(index.is_empty());
                index.push(Entry {
                    ticks: frame.timestamp as i64,
                    key,
                });
            }
        }
        if let Some(first) = index.first_mut() {
            first.key = true;
        }
        mkv.seek(0).map_err(bad)?;
        Ok(Self {
            container: Container::Webm,
            width,
            height,
            tick,
            index,
            source: Source::Webm {
                file: Box::new(mkv),
                track: number,
                frame,
            },
            next: 0,
        })
    }

    fn open_mp4(file: File) -> Result<Self, VideoError> {
        let size = file
            .metadata()
            .map_err(|e| VideoError::Io(e.to_string()))?
            .len();
        let mut reader = BufReader::new(file);
        let mp4 = re_mp4::Mp4::read(&mut reader, size)
            .map_err(|e| VideoError::Format(format!("файл MP4 испорчен: {e}")))?;
        let track = mp4
            .tracks()
            .values()
            .find(|t| t.kind == Some(re_mp4::TrackKind::Video))
            .ok_or_else(|| VideoError::Format("в файле нет видеодорожки".into()))?;
        let codec = track.codec_string(&mp4).unwrap_or_default();
        if !codec.starts_with("av01") {
            return Err(VideoError::Codec(codec_name(&codec)));
        }
        let index = track
            .samples
            .iter()
            .enumerate()
            .map(|(i, s)| Entry {
                ticks: s.composition_timestamp,
                key: s.is_sync || i == 0,
            })
            .collect();
        Ok(Self {
            container: Container::Mp4,
            width: track.width as u32,
            height: track.height as u32,
            tick: 1.0 / track.timescale.max(1) as f64,
            index,
            source: Source::Mp4 {
                file: reader,
                samples: track.samples.clone(),
            },
            next: 0,
        })
    }

    pub(crate) fn seconds(&self, ticks: i64) -> f64 {
        ticks as f64 * self.tick
    }

    /// Следующий сжатый кадр дорожки или `None` в конце файла.
    pub(crate) fn next(&mut self) -> Result<Option<Packet>, VideoError> {
        if self.next >= self.index.len() {
            return Ok(None);
        }
        let packet = match &mut self.source {
            Source::Webm { file, track, frame } => loop {
                let more = file
                    .next_frame(frame)
                    .map_err(|e| VideoError::Format(format!("файл WebM испорчен: {e}")))?;
                if !more {
                    break None;
                }
                if frame.track == *track {
                    break Some(Packet {
                        data: std::mem::take(&mut frame.data),
                        ticks: frame.timestamp as i64,
                    });
                }
            },
            Source::Mp4 { file, samples } => match samples.get(self.next) {
                None => None,
                Some(s) => {
                    let mut data = vec![0; s.size as usize];
                    file.seek(SeekFrom::Start(s.offset))
                        .and_then(|_| file.read_exact(&mut data))
                        .map_err(|e| VideoError::Io(format!("кадр {} не читается: {e}", s.id)))?;
                    Some(Packet {
                        data,
                        ticks: s.composition_timestamp,
                    })
                }
            },
        };
        if packet.is_some() {
            self.next += 1;
        }
        Ok(packet)
    }

    /// Ставит чтение на кадр оглавления номер `entry` (он должен быть ключевым).
    pub(crate) fn rewind_to(&mut self, entry: usize) -> Result<(), VideoError> {
        let entry = entry.min(self.index.len());
        match &mut self.source {
            Source::Webm { file, track, frame } => {
                // Своя перемотка matroska-demuxer 0.8 ошибается, когда в оглавлении файла
                // (Cues) указано место внутри кластера, а так пишет ffmpeg: перемотка в любой
                // кластер, кроме первого, попадает мимо и отвечает «конец файла». Поэтому
                // встаём в начало (это место она находит верно) и пропускаем кадры подряд.
                // Цена: чтение файла до нужного места; для игровых роликов это доли секунды.
                let bad = |e: matroska_demuxer::DemuxError| {
                    VideoError::Format(format!("перемотка WebM: {e}"))
                };
                file.seek(0).map_err(bad)?;
                let mut skipped = 0;
                while skipped < entry {
                    if !file.next_frame(frame).map_err(bad)? {
                        break;
                    }
                    if frame.track == *track {
                        skipped += 1;
                    }
                }
            }
            Source::Mp4 { .. } => {}
        }
        self.next = entry;
        Ok(())
    }
}

/// Понятное имя чужого сжатия для сообщения об ошибке.
fn codec_name(id: &str) -> String {
    let id_low = id.to_ascii_lowercase();
    let name = if id_low.contains("avc") || id_low.contains("h264") {
        "H.264"
    } else if id_low.contains("hev") || id_low.contains("hvc") || id_low.contains("hevc") {
        "H.265"
    } else if id_low.contains("vp9") || id_low.contains("vp09") {
        "VP9"
    } else if id_low.contains("vp8") || id_low.contains("vp08") {
        "VP8"
    } else {
        id
    };
    name.to_string()
}
