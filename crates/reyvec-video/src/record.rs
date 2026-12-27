//! Запись ролика (Рл.1): кадры игры — в файл `.avi` (каждый кадр — картинка JPEG).
//!
//! Так пишет ролики Movie Maker у Godot: сжатие простое и быстрое, такой файл открывают
//! VLC, «Кино и ТВ» Windows, ffmpeg и любой монтажный редактор. Файл большой (минута
//! 1080p при 60 кадрах — около гигабайта), поэтому это ролик для просмотра прогона, а не
//! для выкладки; сжатый `.webm`/`.mp4` — следующий шаг (Рл.3).
//!
//! Кадры сжимаются в несколько потоков, пишет их по порядку один поток записи.
//! [`Recorder::push`] ждёт, если сжатие отстало больше чем на [`QUEUE`] кадров: память
//! не растёт, а при ровном шаге часов (Бп.1) игра просто подождёт.
//!
//! Устройство файла (RIFF AVI 1.0): заголовки `hdrl` (общий `avih`, дорожка `strl` с
//! `strh` и `strf`), кадры `00dc` в списке `movi`, оглавление `idx1`. Размеры и число
//! кадров неизвестны заранее: пишутся нулями и исправляются в [`Recorder::finish`].

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::VideoError;

/// Сколько кадров может ждать сжатия.
pub const QUEUE: usize = 16;
/// Качество JPEG (из 100): на глаз не отличить от кадра, файл ещё не огромный.
const QUALITY: u8 = 88;
/// Больше этого AVI 1.0 не бывает (размер — 32 бита); с запасом на оглавление.
const MAX_FILE: u64 = 0xF000_0000;

/// Что записалось.
#[derive(Clone, Debug, PartialEq)]
pub struct MovieSummary {
    pub path: PathBuf,
    pub frames: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bytes: u64,
    /// Кадров не того размера (окно растягивали) — пропущены.
    pub skipped: u64,
    /// Файл дорос до предела AVI: дальше кадры не писались.
    pub full: bool,
}

struct Job {
    index: u64,
    rgba: Vec<u8>,
}

/// Запись ролика в своих потоках.
pub struct Recorder {
    jobs: Option<SyncSender<Job>>,
    workers: Vec<JoinHandle<()>>,
    writer: Option<JoinHandle<Result<MovieSummary, VideoError>>>,
    width: u32,
    height: u32,
    next: u64,
    skipped: u64,
}

impl Recorder {
    /// Начать ролик `path` размером `width`×`height`, `fps` кадров в секунду.
    pub fn start(path: &Path, width: u32, height: u32, fps: u32) -> Result<Self, VideoError> {
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(VideoError::Io(format!(
                "размер кадра {width}×{height} не годится"
            )));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| VideoError::Io(format!("{}: {e}", dir.display())))?;
        }
        let file =
            File::create(path).map_err(|e| VideoError::Io(format!("{}: {e}", path.display())))?;
        let avi = Avi::begin(BufWriter::new(file), width, height, fps.max(1))
            .map_err(|e| VideoError::Io(format!("{}: {e}", path.display())))?;
        let (jobs, rx) = sync_channel::<Job>(QUEUE);
        let rx = Arc::new(Mutex::new(rx));
        let (done_tx, done_rx) = sync_channel::<(u64, Vec<u8>)>(QUEUE);
        let threads = std::thread::available_parallelism()
            .map_or(2, std::num::NonZero::get)
            .clamp(2, 9)
            - 1;
        let mut workers = Vec::new();
        for i in 0..threads {
            let rx = Arc::clone(&rx);
            let tx = done_tx.clone();
            let w = std::thread::Builder::new()
                .name(format!("ролик: сжатие {i}"))
                .spawn(move || compress(&rx, &tx, width, height))
                .map_err(|e| VideoError::Io(format!("поток сжатия: {e}")))?;
            workers.push(w);
        }
        drop(done_tx);
        let path = path.to_path_buf();
        let writer = std::thread::Builder::new()
            .name("ролик: запись".into())
            .spawn(move || write_in_order(avi, &done_rx, path))
            .map_err(|e| VideoError::Io(format!("поток записи: {e}")))?;
        Ok(Self {
            jobs: Some(jobs),
            workers,
            writer: Some(writer),
            width,
            height,
            next: 0,
            skipped: 0,
        })
    }

    /// Размер кадров ролика.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Кадр RGBA (строки сверху вниз). Кадр другого размера пропускается.
    pub fn push(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        let size = (width as usize) * (height as usize) * 4;
        if (width, height) != (self.width, self.height) || rgba.len() != size {
            self.skipped += 1;
            return;
        }
        if let Some(jobs) = &self.jobs {
            let job = Job {
                index: self.next,
                rgba,
            };
            if jobs.send(job).is_ok() {
                self.next += 1;
            }
        }
    }

    /// Дописать всё, что в очереди, и закрыть файл.
    pub fn finish(mut self) -> Result<MovieSummary, VideoError> {
        self.close()
    }

    fn close(&mut self) -> Result<MovieSummary, VideoError> {
        self.jobs = None;
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        let writer = self
            .writer
            .take()
            .ok_or_else(|| VideoError::Io("ролик уже закрыт".into()))?;
        let mut summary = writer
            .join()
            .map_err(|_| VideoError::Io("поток записи ролика упал".into()))??;
        summary.skipped = self.skipped;
        Ok(summary)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.writer.is_some()
            && let Err(e) = self.close()
        {
            tracing::warn!("Ролик: {e}");
        }
    }
}

fn compress(
    jobs: &Mutex<Receiver<Job>>,
    done: &SyncSender<(u64, Vec<u8>)>,
    width: u32,
    height: u32,
) {
    let mut rgb = Vec::new();
    loop {
        let job = {
            let Ok(rx) = jobs.lock() else { return };
            match rx.recv() {
                Ok(job) => job,
                Err(_) => return,
            }
        };
        rgb.clear();
        rgb.extend(job.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
        let mut jpeg = Vec::with_capacity(rgb.len() / 8);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITY);
        if let Err(e) = encoder.encode(&rgb, width, height, image::ExtendedColorType::Rgb8) {
            tracing::warn!("Ролик: кадр {} не сжался: {e}", job.index);
            jpeg.clear();
        }
        if done.send((job.index, jpeg)).is_err() {
            return;
        }
    }
}

fn write_in_order(
    mut avi: Avi<BufWriter<File>>,
    done: &Receiver<(u64, Vec<u8>)>,
    path: PathBuf,
) -> Result<MovieSummary, VideoError> {
    let io = |e: std::io::Error| VideoError::Io(format!("{}: {e}", path.display()));
    let mut waiting = BTreeMap::new();
    let mut next = 0u64;
    let mut full = false;
    while let Ok((index, jpeg)) = done.recv() {
        waiting.insert(index, jpeg);
        while let Some(jpeg) = waiting.remove(&next) {
            next += 1;
            if full || jpeg.is_empty() {
                continue;
            }
            if avi.bytes() + jpeg.len() as u64 > MAX_FILE {
                tracing::warn!("Ролик дорос до предела AVI (4 ГБ): дальше кадры не пишутся");
                full = true;
                continue;
            }
            avi.frame(&jpeg).map_err(io)?;
        }
    }
    let (frames, bytes) = (avi.frames(), avi.bytes());
    let (width, height, fps) = (avi.width, avi.height, avi.fps);
    avi.end().map_err(io)?;
    Ok(MovieSummary {
        path,
        frames,
        width,
        height,
        fps,
        bytes,
        skipped: 0,
        full,
    })
}

/// Файл AVI с одной дорожкой MJPEG.
struct Avi<W: Write + Seek> {
    out: W,
    width: u32,
    height: u32,
    fps: u32,
    /// Где в файле слово `movi`: от него считаются места кадров в оглавлении.
    movi: u64,
    /// Место и размер каждого кадра.
    index: Vec<(u32, u32)>,
    pos: u64,
    biggest: u32,
}

/// Места полей, которые исправляются в конце.
const RIFF_SIZE: u64 = 4;
const AVIH_TOTAL_FRAMES: u64 = 48;
const AVIH_MAX_BYTES: u64 = 36;
const AVIH_BUFFER: u64 = 60;
const STRH_LENGTH: u64 = 140;
const STRH_BUFFER: u64 = 144;
const MOVI_SIZE: u64 = 216;

impl<W: Write + Seek> Avi<W> {
    fn begin(mut out: W, width: u32, height: u32, fps: u32) -> std::io::Result<Self> {
        let mut h = Vec::with_capacity(224);
        h.extend(b"RIFF");
        h.extend(0u32.to_le_bytes()); // размер файла, исправится
        h.extend(b"AVI ");
        // hdrl: avih (8 + 56) и strl (12 + 8 + 56 + 8 + 40).
        h.extend(b"LIST");
        h.extend((4u32 + 64 + 124).to_le_bytes());
        h.extend(b"hdrl");
        h.extend(b"avih");
        h.extend(56u32.to_le_bytes());
        for v in [
            1_000_000 / fps, // мкс на кадр
            0,               // байт в секунду, исправится
            0,               // выравнивание
            0x10,            // есть оглавление
            0,               // кадров, исправится
            0,
            1, // дорожек
            0, // буфер, исправится
            width,
            height,
            0,
            0,
            0,
            0,
        ] {
            h.extend(v.to_le_bytes());
        }
        h.extend(b"LIST");
        h.extend(116u32.to_le_bytes());
        h.extend(b"strl");
        h.extend(b"strh");
        h.extend(56u32.to_le_bytes());
        h.extend(b"vids");
        h.extend(b"MJPG");
        for v in [0u32, 0, 0, 1, fps, 0, 0, 0, u32::MAX, 0] {
            // флаги, приоритет+язык, начальные, масштаб, частота, начало,
            // длина (исправится), буфер (исправится), качество, размер отсчёта
            h.extend(v.to_le_bytes());
        }
        for v in [0i16, 0, width as i16, height as i16] {
            h.extend(v.to_le_bytes());
        }
        h.extend(b"strf");
        h.extend(40u32.to_le_bytes());
        h.extend(40u32.to_le_bytes());
        h.extend((width as i32).to_le_bytes());
        h.extend((height as i32).to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(24u16.to_le_bytes());
        h.extend(b"MJPG");
        h.extend((width * height * 3).to_le_bytes());
        h.extend([0u8; 16]);
        h.extend(b"LIST");
        h.extend(0u32.to_le_bytes()); // размер кадров, исправится
        h.extend(b"movi");
        debug_assert_eq!(h.len(), 224);
        out.write_all(&h)?;
        Ok(Self {
            out,
            width,
            height,
            fps,
            movi: 220,
            index: Vec::new(),
            pos: h.len() as u64,
            biggest: 0,
        })
    }

    fn frames(&self) -> u64 {
        self.index.len() as u64
    }

    fn bytes(&self) -> u64 {
        self.pos
    }

    fn frame(&mut self, jpeg: &[u8]) -> std::io::Result<()> {
        let size = jpeg.len() as u32;
        self.index.push(((self.pos - self.movi) as u32, size));
        self.out.write_all(b"00dc")?;
        self.out.write_all(&size.to_le_bytes())?;
        self.out.write_all(jpeg)?;
        self.pos += 8 + u64::from(size);
        if size % 2 == 1 {
            self.out.write_all(&[0])?;
            self.pos += 1;
        }
        self.biggest = self.biggest.max(size);
        Ok(())
    }

    fn end(mut self) -> std::io::Result<()> {
        let movi_size = (self.pos - self.movi) as u32;
        self.out.write_all(b"idx1")?;
        self.out
            .write_all(&((self.index.len() * 16) as u32).to_le_bytes())?;
        for (offset, size) in &self.index {
            self.out.write_all(b"00dc")?;
            self.out.write_all(&0x10u32.to_le_bytes())?;
            self.out.write_all(&offset.to_le_bytes())?;
            self.out.write_all(&size.to_le_bytes())?;
        }
        let end = self.pos + 8 + self.index.len() as u64 * 16;
        let frames = self.index.len() as u32;
        let total: u64 = self.index.iter().map(|(_, s)| u64::from(*s)).sum();
        let per_second = if frames == 0 {
            0
        } else {
            (total * u64::from(self.fps) / u64::from(frames)) as u32
        };
        let buffer = self.biggest + 8;
        for (at, v) in [
            (RIFF_SIZE, (end - 8) as u32),
            (AVIH_MAX_BYTES, per_second),
            (AVIH_TOTAL_FRAMES, frames),
            (AVIH_BUFFER, buffer),
            (STRH_LENGTH, frames),
            (STRH_BUFFER, buffer),
            (MOVI_SIZE, movi_size),
        ] {
            self.out.seek(SeekFrom::Start(at))?;
            self.out.write_all(&v.to_le_bytes())?;
        }
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }

    /// Кадр: полоса цвета `k` на сером.
    fn picture(w: u32, h: u32, k: u8) -> Vec<u8> {
        let mut v = vec![128u8; (w * h * 4) as usize];
        for y in 0..h / 4 {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                v[i..i + 4].copy_from_slice(&[k, 255 - k, 40, 255]);
            }
        }
        v
    }

    #[test]
    fn writes_a_readable_avi_in_frame_order() {
        let dir = std::env::temp_dir().join(format!("reyvec-movie-{}", std::process::id()));
        let path = dir.join("проба.avi");
        let mut r = Recorder::start(&path, 64, 48, 30).unwrap();
        for k in 0..40u8 {
            r.push(64, 48, picture(64, 48, k * 6));
        }
        r.push(10, 10, vec![0; 400]);
        let s = r.finish().unwrap();
        assert_eq!(
            (s.frames, s.skipped, s.width, s.height, s.fps),
            (40, 1, 64, 48, 30)
        );
        let b = std::fs::read(&path).unwrap();
        assert_eq!(b.len() as u64, s.bytes + 8 + 40 * 16);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u32_at(&b, 4) as usize, b.len() - 8);
        assert_eq!(&b[8..12], b"AVI ");
        assert_eq!(&b[224 - 4..224], b"movi");
        assert_eq!(u32_at(&b, AVIH_TOTAL_FRAMES as usize), 40);
        assert_eq!(u32_at(&b, STRH_LENGTH as usize), 40);
        assert_eq!(&b[108..116], b"vidsMJPG");
        // Оглавление ведёт к кадрам по порядку; каждый кадр — JPEG того цвета.
        let movi_end = 220 + u32_at(&b, MOVI_SIZE as usize) as usize;
        assert_eq!(&b[movi_end..movi_end + 4], b"idx1");
        let mut prev_red = None;
        for i in 0..40usize {
            let e = movi_end + 8 + i * 16;
            assert_eq!(&b[e..e + 4], b"00dc");
            let at = 220 + u32_at(&b, e + 8) as usize;
            let size = u32_at(&b, e + 12) as usize;
            assert_eq!(&b[at..at + 4], b"00dc");
            let jpeg = &b[at + 8..at + 8 + size];
            let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
                .unwrap()
                .to_rgb8();
            assert_eq!(img.dimensions(), (64, 48));
            let red = img.get_pixel(32, 2)[0];
            assert!(
                (i32::from(red) - i as i32 * 6).abs() <= 6,
                "кадр {i}: {red}"
            );
            if let Some(p) = prev_red {
                assert!(red >= p, "кадры не по порядку");
            }
            prev_red = Some(red);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
