//! Звуки из файлов (Зв.1): WAV (`hound`) и OGG Vorbis (`vorbis_rs`); звуки по рецепту
//! `.rsound` (Зф.3) собираются `fundsp` ([`crate::recipe`]).
//!
//! Файл читается целиком, сводится в один канал и пересчитывается под частоту звуковой
//! карты — смеситель играет его так же, как звуки синтеза. Чтение идёт в своём потоке
//! ([`crate::Audio::play_file`]): кадр игры файл не ждёт.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

/// Расширения файлов, которые игра умеет играть.
pub const EXTENSIONS: &[&str] = &["wav", "ogg", crate::recipe::EXTENSION];

/// Самый длинный звук, который читается целиком, секунды. Длиннее — музыка: ей нужно
/// чтение по частям (Зв.3), а целиком она заняла бы сотни мегабайт.
pub const MAX_SECONDS: u64 = 120;

/// Похоже ли имя на файл звука (`sounds/clack.wav`): по расширению.
pub fn is_sound_file(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Отсчёты файла как есть: частота, число каналов, каналы вперемешку.
struct Pcm {
    rate: u32,
    channels: usize,
    data: Vec<f32>,
}

/// Читает файл в отсчёты одного канала с частотой `rate`.
pub fn load(path: &Path, rate: u32) -> Result<Arc<[f32]>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let pcm = match ext.as_str() {
        crate::recipe::EXTENSION => {
            let text = std::fs::read_to_string(path).map_err(|e| bad(path, &e))?;
            let recipe = crate::recipe::Recipe::parse(&text)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            // Рецепт собирается сразу под частоту звуковой карты.
            return Ok(recipe.render(rate).into());
        }
        "wav" => wav(path)?,
        "ogg" => ogg(path)?,
        _ => {
            return Err(format!(
                "{}: игра играет файлы {}",
                path.display(),
                EXTENSIONS.join(", ")
            ));
        }
    };
    if pcm.rate == 0 || pcm.channels == 0 {
        return Err(format!("{}: в файле нет звука", path.display()));
    }
    Ok(resample(&mono(&pcm), pcm.rate, rate).into())
}

fn bad(path: &Path, e: &dyn std::fmt::Display) -> String {
    format!("не прочитать {}: {e}", path.display())
}

fn too_long(path: &Path) -> String {
    format!(
        "{}: звук длиннее {MAX_SECONDS} с — такие файлы (музыка) пока не играются",
        path.display()
    )
}

fn wav(path: &Path) -> Result<Pcm, String> {
    let r = hound::WavReader::open(path).map_err(|e| bad(path, &e))?;
    let spec = r.spec();
    if u64::from(r.duration()) > MAX_SECONDS * u64::from(spec.sample_rate.max(1)) {
        return Err(too_long(path));
    }
    let data: Result<Vec<f32>, _> = match spec.sample_format {
        hound::SampleFormat::Float => r.into_samples::<f32>().collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample.max(1) - 1)) as f32;
            r.into_samples::<i32>()
                .map(|v| v.map(|v| v as f32 * scale))
                .collect()
        }
    };
    Ok(Pcm {
        rate: spec.sample_rate,
        channels: usize::from(spec.channels),
        data: data.map_err(|e| bad(path, &e))?,
    })
}

fn ogg(path: &Path) -> Result<Pcm, String> {
    let file = BufReader::new(File::open(path).map_err(|e| bad(path, &e))?);
    let mut d = vorbis_rs::VorbisDecoder::new(file).map_err(|e| bad(path, &e))?;
    let rate = d.sampling_frequency().get();
    let channels = usize::from(d.channels().get());
    let limit = MAX_SECONDS as usize * rate as usize * channels;
    let mut data = Vec::new();
    while let Some(block) = d.decode_audio_block().map_err(|e| bad(path, &e))? {
        let planes = block.samples();
        let n = planes.first().map_or(0, |p| p.len());
        for i in 0..n {
            data.extend(planes.iter().map(|p| p[i]));
        }
        if data.len() > limit {
            return Err(too_long(path));
        }
    }
    Ok(Pcm {
        rate,
        channels,
        data,
    })
}

/// Все каналы — в один: среднее.
fn mono(pcm: &Pcm) -> Vec<f32> {
    if pcm.channels == 1 {
        return pcm.data.clone();
    }
    let k = 1.0 / pcm.channels as f32;
    pcm.data
        .chunks_exact(pcm.channels)
        .map(|frame| frame.iter().sum::<f32>() * k)
        .collect()
}

/// Пересчёт частоты прямой между соседними отсчётами: коротким звукам игры хватает.
fn resample(data: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || data.is_empty() {
        return data.to_vec();
    }
    let step = f64::from(from) / f64::from(to);
    let n = (data.len() as f64 / step).floor() as usize;
    (0..n)
        .map(|i| {
            let at = i as f64 * step;
            let a = at.floor() as usize;
            let b = (a + 1).min(data.len() - 1);
            let t = (at - a as f64) as f32;
            data[a] + (data[b] - data[a]) * t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::{NonZeroU8, NonZeroU32};

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// Полсекунды тона 440 Гц в двух каналах: слева громче.
    fn tone(rate: u32) -> Vec<[f32; 2]> {
        (0..rate / 2)
            .map(|i| {
                let s = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
                [0.8 * s, 0.4 * s]
            })
            .collect()
    }

    fn peak(data: &[f32]) -> f32 {
        data.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    #[test]
    fn wav_becomes_mono_at_the_card_rate() {
        let path = temp("tone.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for [l, r] in tone(22_050) {
            w.write_sample((l * 32_767.0) as i16).unwrap();
            w.write_sample((r * 32_767.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        let got = load(&path, 48_000).unwrap();
        // Полсекунды при 48 кГц; громкость — среднее каналов (0,6).
        assert!((got.len() as i64 - 24_000).abs() < 8, "{}", got.len());
        assert!((peak(&got) - 0.6).abs() < 0.02, "{}", peak(&got));
    }

    #[test]
    fn ogg_is_read_too() {
        let path = temp("tone.ogg");
        let rate = 44_100;
        let file = File::create(&path).unwrap();
        let mut enc = vorbis_rs::VorbisEncoderBuilder::new_with_serial(
            NonZeroU32::new(rate).unwrap(),
            NonZeroU8::new(2).unwrap(),
            file,
            7,
        )
        .build()
        .unwrap();
        let frames = tone(rate);
        let left: Vec<f32> = frames.iter().map(|f| f[0]).collect();
        let right: Vec<f32> = frames.iter().map(|f| f[1]).collect();
        enc.encode_audio_block([&left, &right]).unwrap();
        enc.finish().unwrap();
        let got = load(&path, rate).unwrap();
        assert!(
            (got.len() as i64 - i64::from(rate / 2)).abs() < 64,
            "{}",
            got.len()
        );
        assert!((peak(&got) - 0.6).abs() < 0.1, "{}", peak(&got));
    }

    /// Звуки примера (`scenes/sounds`) читаются: ими щёлкает ловушка «Комнаты логики».
    #[test]
    fn example_sounds_are_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/sounds");
        for name in ["clack.wav", "tick.ogg"] {
            let got = load(&dir.join(name), 48_000).unwrap();
            assert!(
                got.len() > 2_000 && peak(&got) > 0.2,
                "{name}: {}",
                got.len()
            );
        }
    }

    #[test]
    fn problems_are_said_in_words() {
        assert!(is_sound_file("sounds/clack.WAV") && is_sound_file("a.ogg"));
        assert!(!is_sound_file("metal") && !is_sound_file("a.mp3"));
        let missing = load(Path::new("нет-такого.wav"), 48_000).unwrap_err();
        assert!(missing.contains("не прочитать"), "{missing}");
        let other = load(Path::new("song.mp3"), 48_000).unwrap_err();
        assert!(other.contains("wav, ogg"), "{other}");
    }
}
