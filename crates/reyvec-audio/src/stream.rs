//! Музыка из файла по частям (Зв.3).
//!
//! Длинный файл целиком в память не читается: свой поток разбирает его кусками, сводит
//! в два канала под частоту звуковой карты и кладёт блоки в короткую очередь. Смеситель
//! берёт блоки из очереди, а отыгранные возвращает обратно — в потоке звука память не
//! выделяется. Файл кончился — читается с начала: музыка идёт по кругу (а звук «один раз»,
//! Зв.6, на этом кончается). Смеситель
//! перестал слушать (музыку сменили) — поток чтения заканчивается сам.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

/// Сколько кадров (пар отсчётов) в одном блоке: около 85 мс при 48 кГц.
pub const BLOCK: usize = 4096;
/// Сколько блоков ждёт в очереди: запас около трети секунды.
pub const QUEUE: usize = 4;

/// Конец очереди блоков у смесителя: блоки музыки и путь назад для отыгранных.
pub struct Blocks {
    /// Блоки: левый и правый отсчёты вперемешку.
    pub ready: Receiver<Vec<f32>>,
    /// Отыгранные блоки возвращаются потоку чтения.
    pub spent: SyncSender<Vec<f32>>,
}

/// Файл музыки, открытый для чтения по частям.
enum Source {
    Wav {
        reader: hound::WavReader<BufReader<File>>,
        channels: usize,
        float: bool,
        scale: f32,
    },
    Ogg {
        decoder: vorbis_rs::VorbisDecoder<BufReader<File>>,
    },
}

fn bad(path: &Path, e: &dyn std::fmt::Display) -> String {
    format!("не прочитать {}: {e}", path.display())
}

impl Source {
    /// Открывает файл; отдаёт его частоту.
    fn open(path: &Path) -> Result<(Self, u32), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "wav" => {
                let reader = hound::WavReader::open(path).map_err(|e| bad(path, &e))?;
                let spec = reader.spec();
                let source = Self::Wav {
                    reader,
                    channels: usize::from(spec.channels.max(1)),
                    float: spec.sample_format == hound::SampleFormat::Float,
                    scale: 1.0 / (1u64 << (spec.bits_per_sample.max(1) - 1)) as f32,
                };
                Ok((source, spec.sample_rate))
            }
            "ogg" => {
                let file = BufReader::new(File::open(path).map_err(|e| bad(path, &e))?);
                let decoder = vorbis_rs::VorbisDecoder::new(file).map_err(|e| bad(path, &e))?;
                let rate = decoder.sampling_frequency().get();
                Ok((Self::Ogg { decoder }, rate))
            }
            _ => Err(format!(
                "{}: игра играет файлы {}",
                path.display(),
                crate::files::EXTENSIONS.join(", ")
            )),
        }
    }

    /// Следующий кусок файла в `out` (кадры из двух каналов; один канал идёт в оба,
    /// лишние каналы пропускаются). `false` — файл кончился.
    fn read(&mut self, out: &mut Vec<[f32; 2]>, path: &Path) -> Result<bool, String> {
        out.clear();
        match self {
            Self::Wav {
                reader,
                channels,
                float,
                scale,
            } => {
                let mut frame = [0.0f32; 2];
                let mut at = 0;
                let want = BLOCK * *channels;
                let mut take = |v: f32| {
                    if at < 2 {
                        frame[at] = v;
                    }
                    at += 1;
                    if at == *channels {
                        if *channels == 1 {
                            frame[1] = frame[0];
                        }
                        out.push(frame);
                        at = 0;
                    }
                };
                let mut got = 0;
                if *float {
                    for v in reader.samples::<f32>().take(want) {
                        take(v.map_err(|e| bad(path, &e))?);
                        got += 1;
                    }
                } else {
                    for v in reader.samples::<i32>().take(want) {
                        take(v.map_err(|e| bad(path, &e))? as f32 * *scale);
                        got += 1;
                    }
                }
                Ok(got > 0)
            }
            Self::Ogg { decoder } => {
                let Some(block) = decoder.decode_audio_block().map_err(|e| bad(path, &e))? else {
                    return Ok(false);
                };
                let planes = block.samples();
                let Some(left) = planes.first() else {
                    return Ok(true);
                };
                let right = planes.get(1).unwrap_or(left);
                out.extend(left.iter().zip(right.iter()).map(|(l, r)| [*l, *r]));
                Ok(true)
            }
        }
    }
}

/// Пересчёт частоты по ходу чтения: прямая между соседними кадрами, хвост прошлого
/// куска помнится, чтобы на стыке кусков не щёлкало.
pub(crate) struct Resampler {
    step: f64,
    /// Место следующего кадра выхода между `last` (−1) и кадрами нового куска (0…).
    at: f64,
    last: [f32; 2],
}

impl Resampler {
    pub(crate) fn new(from: u32, to: u32) -> Self {
        Self {
            step: f64::from(from.max(1)) / f64::from(to.max(1)),
            at: 0.0,
            last: [0.0; 2],
        }
    }

    /// Кусок `input` в частоте файла — в `out` в частоте звуковой карты.
    pub(crate) fn feed(&mut self, input: &[[f32; 2]], mut out: impl FnMut([f32; 2])) {
        let Some(&tail) = input.last() else {
            return;
        };
        let n = input.len() as f64;
        while self.at < n - 1.0 {
            let i = self.at.floor();
            let t = (self.at - i) as f32;
            let a = if i < 0.0 {
                self.last
            } else {
                input[i as usize]
            };
            let b = input[(i + 1.0) as usize];
            out([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            self.at += self.step;
        }
        self.at -= n;
        self.last = tail;
    }
}

/// Запускает поток чтения музыки из файла `path` под частоту `rate`. Отдаёт очередь
/// блоков для смесителя; ошибка чтения (словами для автора) уходит в `errors`, музыка
/// при этом молчит.
pub fn start(
    path: &Path,
    rate: u32,
    looped: bool,
    errors: std::sync::mpsc::Sender<String>,
) -> Result<Blocks, String> {
    let (ready_tx, ready) = sync_channel::<Vec<f32>>(QUEUE);
    let (spent, spent_rx) = sync_channel::<Vec<f32>>(QUEUE + 2);
    let file = path.to_owned();
    std::thread::Builder::new()
        .name("reyvec-music".into())
        .spawn(move || {
            if let Err(e) = pump(&file, rate, looped, &ready_tx, &spent_rx) {
                let _ = errors.send(e);
            }
        })
        .map_err(|e| format!("поток чтения музыки: {e}"))?;
    Ok(Blocks { ready, spent })
}

/// Читает файл (по кругу, если `looped`) и шлёт блоки, пока их слушают. Файл «один раз»
/// кончился — хвост досылается, очередь закрывается: смеситель доиграет и уберёт звук.
fn pump(
    path: &Path,
    rate: u32,
    looped: bool,
    ready: &SyncSender<Vec<f32>>,
    spent: &Receiver<Vec<f32>>,
) -> Result<(), String> {
    let mut chunk = Vec::with_capacity(BLOCK);
    let mut block = Vec::with_capacity(BLOCK * 2);
    loop {
        let (mut source, file_rate) = Source::open(path)?;
        if file_rate == 0 {
            return Err(format!("{}: в файле нет звука", path.display()));
        }
        let mut resampler = Resampler::new(file_rate, rate);
        let mut frames = 0usize;
        while source.read(&mut chunk, path)? {
            frames += chunk.len();
            let mut full = Vec::new();
            resampler.feed(&chunk, |f| {
                block.extend_from_slice(&f);
                if block.len() >= BLOCK * 2 {
                    // Отыгранный блок идёт в дело снова; нет такого — новый.
                    let mut next = spent.try_recv().unwrap_or_default();
                    next.clear();
                    next.reserve(BLOCK * 2);
                    full.push(std::mem::replace(&mut block, next));
                }
            });
            for done in full {
                if ready.send(done).is_err() {
                    // Музыку сменили или звук закрыли: читать больше незачем.
                    return Ok(());
                }
            }
        }
        if frames == 0 {
            return Err(format!("{}: в файле нет звука", path.display()));
        }
        if !looped {
            if !block.is_empty() {
                let _ = ready.send(std::mem::take(&mut block));
            }
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-music-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// Короткий файл (0,1 с, один канал) читается по кругу: блоков больше, чем в файле
    /// звука, оба канала одинаковы, на стыке круга нет тишины.
    #[test]
    fn a_short_file_loops_into_stereo_blocks() {
        let path = temp("loop.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 24_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..2_400 {
            w.write_sample(16_384i16).unwrap();
        }
        w.finalize().unwrap();
        let (errors, got_errors) = std::sync::mpsc::channel();
        let blocks = start(&path, 48_000, true, errors).unwrap();
        let mut heard = 0;
        for _ in 0..6 {
            let block = blocks
                .ready
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("блок музыки");
            assert_eq!(block.len(), BLOCK * 2);
            // Файл — ровный уровень 0,5: по кругу и после пересчёта частоты он тот же.
            assert!(
                block.iter().all(|s| (s - 0.5).abs() < 0.01),
                "блок {heard}: {:?}",
                &block[..4]
            );
            heard += block.len() / 2;
            let _ = blocks.spent.try_send(block);
        }
        // Шесть блоков — полсекунды, файл — 0,1 с: прошёл по кругу несколько раз.
        assert!(heard > 4_800 * 4);
        assert!(got_errors.try_recv().is_err());
    }

    /// Зв.6: файл «один раз» отдаёт весь звук с хвостом и закрывает очередь.
    #[test]
    fn a_one_shot_file_ends_and_closes_the_queue() {
        let path = temp("once.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..6_000 {
            w.write_sample(16_384i16).unwrap();
        }
        w.finalize().unwrap();
        let (errors, got_errors) = std::sync::mpsc::channel();
        let blocks = start(&path, 48_000, false, errors).unwrap();
        let mut heard = 0;
        while let Ok(block) = blocks.ready.recv_timeout(std::time::Duration::from_secs(5)) {
            heard += block.len() / 2;
        }
        // 6000 кадров файла: один полный блок и хвост (пересчёт держит последний кадр).
        assert!((5_990..=6_000).contains(&heard), "{heard}");
        assert!(got_errors.try_recv().is_err());
    }

    /// Музыка примера (`scenes/sounds`) читается по частям и не молчит.
    #[test]
    fn example_music_streams() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/sounds");
        for name in ["yard.ogg", "cellar.ogg"] {
            let (errors, got_errors) = std::sync::mpsc::channel();
            let blocks = start(&dir.join(name), 48_000, true, errors).unwrap();
            let mut peak = 0.0f32;
            for _ in 0..8 {
                let block = blocks
                    .ready
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap_or_else(|_| panic!("{name}: {:?}", got_errors.try_recv()));
                peak = block.iter().fold(peak, |m, s| m.max(s.abs()));
            }
            assert!(peak > 0.1 && peak <= 1.0, "{name}: {peak}");
        }
    }

    #[test]
    fn a_missing_file_says_why() {
        let (errors, got) = std::sync::mpsc::channel();
        let _blocks = start(Path::new("нет-такой-музыки.ogg"), 48_000, true, errors).unwrap();
        let why = got
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("причина");
        assert!(why.contains("не прочитать"), "{why}");
    }

    #[test]
    fn resampler_keeps_the_level_across_chunks() {
        let mut r = Resampler::new(44_100, 48_000);
        let chunk = vec![[0.25f32, -0.25]; 441];
        let mut out = Vec::new();
        for _ in 0..100 {
            r.feed(&chunk, |f| out.push(f));
        }
        // Секунда входа — секунда выхода; первый кадр тянется от тишины.
        assert!((out.len() as i64 - 48_000).abs() < 4, "{}", out.len());
        assert!(
            out[2..]
                .iter()
                .all(|f| (f[0] - 0.25).abs() < 1e-4 && (f[1] + 0.25).abs() < 1e-4)
        );
    }
}
