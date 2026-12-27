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
//! Звук (Рл.2), если он есть, — вторая дорожка: 16 бит, два канала, куски `01wb` после
//! кадров. Хозяин отдаёт его [`Recorder::push_audio`] по часам игры, с первого кадра.
//!
//! Устройство файла (RIFF AVI 1.0): заголовки `hdrl` (общий `avih`, по `strl` с `strh`
//! и `strf` на дорожку), кадры `00dc` и звук `01wb` в списке `movi`, оглавление `idx1`.
//! Размеры и число кадров неизвестны заранее: пишутся нулями и исправляются в
//! [`Recorder::finish`].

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
    /// Секунд звука в ролике (0 — без звука).
    pub audio_seconds: f64,
}

/// Что приходит потоку записи.
enum Done {
    Frame(u64, Vec<u8>),
    /// Отсчёты звука, два канала подряд.
    Audio(Vec<i16>),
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
    /// Звук идёт мимо сжатия прямо потоку записи.
    audio: Option<SyncSender<Done>>,
}

impl Recorder {
    /// Начать ролик `path` размером `width`×`height`, `fps` кадров в секунду; со звуком
    /// частоты `audio_rate` Гц (два канала), если он задан.
    pub fn start(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        audio_rate: Option<u32>,
    ) -> Result<Self, VideoError> {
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
        let avi = Avi::begin(BufWriter::new(file), width, height, fps.max(1), audio_rate)
            .map_err(|e| VideoError::Io(format!("{}: {e}", path.display())))?;
        let (jobs, rx) = sync_channel::<Job>(QUEUE);
        let rx = Arc::new(Mutex::new(rx));
        let (done_tx, done_rx) = sync_channel::<Done>(QUEUE);
        let audio = audio_rate.map(|_| done_tx.clone());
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
            audio,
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

    /// Звук (два канала подряд, −1…1), который прозвучал с прошлого раза. Без звуковой
    /// дорожки — ничего.
    pub fn push_audio(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        if let Some(tx) = &self.audio {
            let pcm = samples
                .iter()
                .map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
                .collect();
            let _ = tx.send(Done::Audio(pcm));
        }
    }

    /// Дописать всё, что в очереди, и закрыть файл.
    pub fn finish(mut self) -> Result<MovieSummary, VideoError> {
        self.close()
    }

    fn close(&mut self) -> Result<MovieSummary, VideoError> {
        self.jobs = None;
        self.audio = None;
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

fn compress(jobs: &Mutex<Receiver<Job>>, done: &SyncSender<Done>, width: u32, height: u32) {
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
        if done.send(Done::Frame(job.index, jpeg)).is_err() {
            return;
        }
    }
}

fn write_in_order(
    mut avi: Avi<BufWriter<File>>,
    done: &Receiver<Done>,
    path: PathBuf,
) -> Result<MovieSummary, VideoError> {
    let io = |e: std::io::Error| VideoError::Io(format!("{}: {e}", path.display()));
    let mut waiting = BTreeMap::new();
    let mut next = 0u64;
    let mut full = false;
    // Звук ждёт ближайшего кадра: куски звука идут после кадров, по порядку.
    let mut sound: Vec<i16> = Vec::new();
    while let Ok(done) = done.recv() {
        let (index, jpeg) = match done {
            Done::Frame(index, jpeg) => (index, jpeg),
            Done::Audio(pcm) => {
                if !full {
                    sound.extend(pcm);
                }
                continue;
            }
        };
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
            if !sound.is_empty() {
                avi.sound(&sound).map_err(io)?;
                sound.clear();
            }
        }
    }
    if !full && !sound.is_empty() {
        avi.sound(&sound).map_err(io)?;
    }
    let audio_seconds = avi.audio_seconds();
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
        audio_seconds,
    })
}

/// Файл AVI: дорожка MJPEG и, если есть, звук PCM.
struct Avi<W: Write + Seek> {
    out: W,
    width: u32,
    height: u32,
    fps: u32,
    audio_rate: Option<u32>,
    /// Где в файле слово `movi`: от него считаются места кусков в оглавлении.
    movi: u64,
    /// Кусок, место и размер: кадры и звук по порядку.
    index: Vec<(&'static [u8; 4], u32, u32)>,
    pos: u64,
    biggest: u32,
    frames: u32,
    /// Отсчётов звука (на канал).
    sound_frames: u64,
    /// Места полей, которые исправляются в конце.
    at: Patches,
}

#[derive(Default)]
struct Patches {
    riff: u64,
    max_bytes: u64,
    total_frames: u64,
    buffer: u64,
    video_length: u64,
    video_buffer: u64,
    audio_length: u64,
    movi_size: u64,
}

fn put(h: &mut Vec<u8>, v: u32) -> u64 {
    let at = h.len() as u64;
    h.extend(v.to_le_bytes());
    at
}

/// Кусок `LIST`: тип, содержимое собирает `fill`; размер ставится сам.
fn list(h: &mut Vec<u8>, kind: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    h.extend(b"LIST");
    let size_at = h.len();
    h.extend([0; 4]);
    h.extend(kind);
    fill(h);
    let size = (h.len() - size_at - 4) as u32;
    h[size_at..size_at + 4].copy_from_slice(&size.to_le_bytes());
}

impl<W: Write + Seek> Avi<W> {
    fn begin(
        mut out: W,
        width: u32,
        height: u32,
        fps: u32,
        audio_rate: Option<u32>,
    ) -> std::io::Result<Self> {
        let mut at = Patches::default();
        let mut h = Vec::with_capacity(400);
        h.extend(b"RIFF");
        at.riff = put(&mut h, 0);
        h.extend(b"AVI ");
        list(&mut h, b"hdrl", |h| {
            h.extend(b"avih");
            put(h, 56);
            put(h, 1_000_000 / fps); // мкс на кадр
            at.max_bytes = put(h, 0);
            put(h, 0); // выравнивание
            put(h, 0x10); // есть оглавление
            at.total_frames = put(h, 0);
            put(h, 0);
            put(h, 1 + u32::from(audio_rate.is_some())); // дорожек
            at.buffer = put(h, 0);
            put(h, width);
            put(h, height);
            h.extend([0; 16]);
            list(h, b"strl", |h| {
                h.extend(b"strh");
                put(h, 56);
                h.extend(b"vidsMJPG");
                for v in [0, 0, 0, 1, fps, 0] {
                    // флаги, приоритет+язык, начальные, масштаб, частота, начало
                    put(h, v);
                }
                at.video_length = put(h, 0);
                at.video_buffer = put(h, 0);
                put(h, u32::MAX); // качество
                put(h, 0); // размер отсчёта
                for v in [0i16, 0, width as i16, height as i16] {
                    h.extend(v.to_le_bytes());
                }
                h.extend(b"strf");
                put(h, 40);
                put(h, 40);
                put(h, width);
                put(h, height);
                h.extend(1u16.to_le_bytes());
                h.extend(24u16.to_le_bytes());
                h.extend(b"MJPG");
                put(h, width * height * 3);
                h.extend([0; 16]);
            });
            if let Some(rate) = audio_rate {
                list(h, b"strl", |h| {
                    h.extend(b"strh");
                    put(h, 56);
                    h.extend(b"auds");
                    put(h, 0); // обработчик
                    for v in [0, 0, 0, 1, rate, 0] {
                        put(h, v);
                    }
                    at.audio_length = put(h, 0);
                    put(h, rate * 4); // буфер
                    put(h, u32::MAX);
                    put(h, 4); // размер отсчёта: два канала по 16 бит
                    h.extend([0; 8]);
                    h.extend(b"strf");
                    put(h, 16);
                    h.extend(1u16.to_le_bytes()); // PCM
                    h.extend(2u16.to_le_bytes()); // каналов
                    put(h, rate);
                    put(h, rate * 4); // байт в секунду
                    h.extend(4u16.to_le_bytes()); // выравнивание
                    h.extend(16u16.to_le_bytes()); // бит
                });
            }
        });
        let mut movi_at = 0;
        list(&mut h, b"movi", |h| {
            movi_at = h.len() as u64 - 4;
        });
        at.movi_size = movi_at - 4;
        out.write_all(&h)?;
        Ok(Self {
            out,
            width,
            height,
            fps,
            audio_rate,
            movi: movi_at,
            index: Vec::new(),
            pos: h.len() as u64,
            biggest: 0,
            frames: 0,
            sound_frames: 0,
            at,
        })
    }

    fn frames(&self) -> u64 {
        u64::from(self.frames)
    }

    fn bytes(&self) -> u64 {
        self.pos
    }

    fn audio_seconds(&self) -> f64 {
        self.audio_rate
            .map_or(0.0, |r| self.sound_frames as f64 / f64::from(r.max(1)))
    }

    fn chunk(&mut self, id: &'static [u8; 4], data: &[u8]) -> std::io::Result<()> {
        let size = data.len() as u32;
        self.index.push((id, (self.pos - self.movi) as u32, size));
        self.out.write_all(id)?;
        self.out.write_all(&size.to_le_bytes())?;
        self.out.write_all(data)?;
        self.pos += 8 + u64::from(size);
        if size % 2 == 1 {
            self.out.write_all(&[0])?;
            self.pos += 1;
        }
        Ok(())
    }

    fn frame(&mut self, jpeg: &[u8]) -> std::io::Result<()> {
        self.chunk(b"00dc", jpeg)?;
        self.frames += 1;
        self.biggest = self.biggest.max(jpeg.len() as u32);
        Ok(())
    }

    fn sound(&mut self, pcm: &[i16]) -> std::io::Result<()> {
        if self.audio_rate.is_none() {
            return Ok(());
        }
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        self.chunk(b"01wb", &bytes)?;
        self.sound_frames += (pcm.len() / 2) as u64;
        Ok(())
    }

    fn end(mut self) -> std::io::Result<()> {
        let movi_size = (self.pos - self.movi) as u32;
        self.out.write_all(b"idx1")?;
        self.out
            .write_all(&((self.index.len() * 16) as u32).to_le_bytes())?;
        for (id, offset, size) in &self.index {
            self.out.write_all(*id)?;
            let key = if *id == b"00dc" { 0x10u32 } else { 0 };
            self.out.write_all(&key.to_le_bytes())?;
            self.out.write_all(&offset.to_le_bytes())?;
            self.out.write_all(&size.to_le_bytes())?;
        }
        let end = self.pos + 8 + self.index.len() as u64 * 16;
        let seconds = f64::from(self.frames.max(1)) / f64::from(self.fps);
        let per_second = ((self.pos - self.movi) as f64 / seconds) as u32;
        let buffer = self.biggest + 8;
        let at = &self.at;
        let mut fix = vec![
            (at.riff, (end - 8) as u32),
            (at.max_bytes, per_second),
            (at.total_frames, self.frames),
            (at.buffer, buffer),
            (at.video_length, self.frames),
            (at.video_buffer, buffer),
            (at.movi_size, movi_size),
        ];
        if self.audio_rate.is_some() {
            fix.push((at.audio_length, self.sound_frames as u32));
        }
        for (pos, v) in fix {
            self.out.seek(SeekFrom::Start(pos))?;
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
        let mut r = Recorder::start(&path, 64, 48, 30, None).unwrap();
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
        assert_eq!(u32_at(&b, 48), 40);
        assert_eq!(u32_at(&b, 140), 40);
        assert_eq!(&b[108..116], b"vidsMJPG");
        // Оглавление ведёт к кадрам по порядку; каждый кадр — JPEG того цвета.
        let movi_end = 220 + u32_at(&b, 216) as usize;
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

    /// Со звуком (Рл.2): вторая дорожка, весь отданный звук — в кусках `01wb` после кадров.
    #[test]
    fn writes_sound_after_frames() {
        let dir = std::env::temp_dir().join(format!("reyvec-movie-a-{}", std::process::id()));
        let path = dir.join("звук.avi");
        let mut r = Recorder::start(&path, 32, 32, 60, Some(48_000)).unwrap();
        for k in 0..60u8 {
            r.push(32, 32, picture(32, 32, k));
            let tone: Vec<f32> = (0..800 * 2)
                .map(|i| ((i / 2) as f32 * 0.05).sin() * 0.5)
                .collect();
            r.push_audio(&tone);
        }
        let s = r.finish().unwrap();
        assert_eq!(s.frames, 60);
        assert!((s.audio_seconds - 1.0).abs() < 1e-9, "{}", s.audio_seconds);
        let b = std::fs::read(&path).unwrap();
        assert_eq!(u32_at(&b, 56), 2, "две дорожки");
        let auds = b.windows(4).position(|w| w == b"auds").unwrap();
        // Длина звуковой дорожки в отсчётах — в strh, через 7 полей после типа.
        assert_eq!(u32_at(&b, auds + 32), 48_000);
        let idx = b.windows(4).rposition(|w| w == b"idx1").unwrap();
        let n = u32_at(&b, idx + 4) as usize / 16;
        let sound: usize = (0..n)
            .filter(|i| &b[idx + 8 + i * 16..idx + 12 + i * 16] == b"01wb")
            .map(|i| u32_at(&b, idx + 20 + i * 16) as usize)
            .sum();
        assert_eq!(sound, 48_000 * 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
