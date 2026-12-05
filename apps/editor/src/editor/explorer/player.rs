//! Прослушивание звука в быстром просмотре (А.1): своя маленькая дорожка к звуковой карте.
//!
//! Движок играет только свои звуки из банка, файлы он пока не читает. Поэтому у редактора
//! свой вывод: звуковая карта открывается при первом «▶» и живёт, пока жив проводник. Отсчёты
//! файла (любая частота и число каналов) переводятся на лету в частоту и каналы карты
//! (линейно между соседними отсчётами) в [`Track::fill`] — это проверяется тестами без карты.

use std::sync::{Arc, Mutex};

use crate::editor::convert::Pcm;

/// Что играет: отсчёты файла и где мы в них.
#[derive(Debug, Default)]
pub(super) struct Track {
    pcm: Option<Arc<Pcm>>,
    /// Позиция в кадрах файла (кадр — по отсчёту на каждый канал), дробная.
    pos: f64,
    playing: bool,
}

impl Track {
    /// Заполнить кусок звуковой карты: `out` — отсчёты подряд по `channels` на кадр, карта
    /// играет `rate` кадров в секунду. Кончился файл — тишина и остановка.
    pub(super) fn fill(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        out.fill(0.0);
        let Some(pcm) = self.pcm.clone() else {
            return;
        };
        if !self.playing || channels == 0 || rate == 0 {
            return;
        }
        let src_ch = usize::from(pcm.channels.max(1));
        let frames = pcm.data.len() / src_ch;
        let step = f64::from(pcm.rate) / f64::from(rate);
        for frame in out.chunks_exact_mut(channels) {
            let i = self.pos as usize;
            if i + 1 >= frames {
                self.playing = false;
                self.pos = 0.0;
                return;
            }
            let t = (self.pos - i as f64) as f32;
            for (c, o) in frame.iter_mut().enumerate() {
                // Моно на все каналы карты; стерео — левый и правый, лишние каналы карты
                // получают средний.
                let sc = if src_ch == 1 {
                    0
                } else if c < src_ch {
                    c
                } else {
                    usize::MAX
                };
                let at = |k: usize| -> f32 {
                    if sc == usize::MAX {
                        (0..src_ch).map(|s| pcm.data[k * src_ch + s]).sum::<f32>() / src_ch as f32
                    } else {
                        pcm.data[k * src_ch + sc]
                    }
                };
                *o = at(i) * (1.0 - t) + at(i + 1) * t;
            }
            self.pos += step;
        }
    }

    /// Доля проигранного, от 0 до 1.
    pub(super) fn progress(&self) -> f32 {
        let Some(pcm) = &self.pcm else {
            return 0.0;
        };
        let frames = pcm.data.len() / usize::from(pcm.channels.max(1));
        if frames == 0 {
            0.0
        } else {
            (self.pos / frames as f64).clamp(0.0, 1.0) as f32
        }
    }
}

/// Звуковая карта для просмотра. Без карты (или в тестах) просто молчит.
#[derive(Default)]
pub(super) struct Player {
    track: Arc<Mutex<Track>>,
    stream: Option<cpal::Stream>,
    /// Открыть карту не вышло: почему (второй раз не пытаемся).
    pub(super) error: Option<String>,
}

impl Player {
    /// Поставить файл и начать сначала (или с доли `from`).
    pub(super) fn play(&mut self, pcm: Arc<Pcm>, from: f32) {
        self.ensure_stream();
        if let Ok(mut t) = self.track.lock() {
            let frames = pcm.data.len() / usize::from(pcm.channels.max(1));
            t.pos = f64::from(from.clamp(0.0, 1.0)) * frames as f64;
            t.pcm = Some(pcm);
            t.playing = true;
        }
    }

    pub(super) fn stop(&mut self) {
        if let Ok(mut t) = self.track.lock() {
            t.playing = false;
        }
    }

    /// Играет ли этот файл сейчас.
    pub(super) fn playing(&self, pcm: &Arc<Pcm>) -> bool {
        self.track
            .lock()
            .is_ok_and(|t| t.playing && t.pcm.as_ref().is_some_and(|p| Arc::ptr_eq(p, pcm)))
    }

    /// Доля проигранного у этого файла (0, если играет другой).
    pub(super) fn progress(&self, pcm: &Arc<Pcm>) -> f32 {
        self.track.lock().map_or(0.0, |t| {
            if t.pcm.as_ref().is_some_and(|p| Arc::ptr_eq(p, pcm)) {
                t.progress()
            } else {
                0.0
            }
        })
    }

    fn ensure_stream(&mut self) {
        if self.stream.is_some() || self.error.is_some() || cfg!(test) {
            return;
        }
        match open(self.track.clone()) {
            Ok(s) => self.stream = Some(s),
            Err(e) => {
                tracing::warn!("Просмотр звука: {e}");
                self.error = Some(e);
            }
        }
    }
}

fn open(track: Arc<Mutex<Track>>) -> Result<cpal::Stream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("нет звуковой карты по умолчанию")?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("настройки звуковой карты: {e}"))?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config.config(), track, channels, rate),
        cpal::SampleFormat::I16 => build::<i16>(&device, config.config(), track, channels, rate),
        cpal::SampleFormat::U16 => build::<u16>(&device, config.config(), track, channels, rate),
        cpal::SampleFormat::I32 => build::<i32>(&device, config.config(), track, channels, rate),
        other => return Err(format!("формат звука {other:?} не поддержан")),
    }?;
    stream.play().map_err(|e| format!("запуск звука: {e}"))?;
    Ok(stream)
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    track: Arc<Mutex<Track>>,
    channels: usize,
    rate: u32,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let mut buffer = vec![0.0f32; 8192];
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out: &mut [T], _| {
                if buffer.len() < out.len() {
                    buffer.resize(out.len(), 0.0);
                }
                let buf = &mut buffer[..out.len()];
                match track.try_lock() {
                    Ok(mut t) => t.fill(buf, channels, rate),
                    // Окно как раз ставит новый файл: один кусок тишины.
                    Err(_) => buf.fill(0.0),
                }
                for (o, s) in out.iter_mut().zip(buf.iter()) {
                    *o = T::from_sample(*s);
                }
            },
            |e| tracing::warn!("звук просмотра: {e}"),
            None,
        )
        .map_err(|e| format!("поток звука: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(rate: u32, channels: u16, data: Vec<f32>) -> Track {
        Track {
            pcm: Some(Arc::new(Pcm {
                rate,
                channels,
                data,
            })),
            pos: 0.0,
            playing: true,
        }
    }

    #[test]
    fn mono_goes_to_both_ears_and_stops_at_the_end() {
        let mut t = track(48_000, 1, vec![0.0, 0.5, 1.0, 0.5]);
        let mut out = [9.0; 8];
        t.fill(&mut out, 2, 48_000);
        // Три кадра файла сыграны, на четвёртом файл кончился: тишина и стоп.
        assert_eq!(out, [0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 0.0, 0.0]);
        assert!(!t.playing);
        assert_eq!(t.progress(), 0.0);
    }

    #[test]
    fn half_rate_file_is_stretched_between_samples() {
        // Файл 24 кГц на карте 48 кГц: между отсчётами — середина.
        let mut t = track(24_000, 1, vec![0.0, 1.0, 0.0]);
        let mut out = [0.0; 4];
        t.fill(&mut out, 1, 48_000);
        assert_eq!(out, [0.0, 0.5, 1.0, 0.5]);
        assert!(t.progress() > 0.6);
    }

    #[test]
    fn stereo_keeps_sides_and_extra_channels_get_the_middle() {
        let mut t = track(48_000, 2, vec![1.0, -1.0, 1.0, -1.0, 0.0, 0.0]);
        let mut out = [9.0; 3];
        t.fill(&mut out, 3, 48_000);
        assert_eq!(out, [1.0, -1.0, 0.0]);
    }

    #[test]
    fn stopped_track_is_silent() {
        let mut t = track(48_000, 1, vec![1.0; 10]);
        t.playing = false;
        let mut out = [9.0; 4];
        t.fill(&mut out, 1, 48_000);
        assert_eq!(out, [0.0; 4]);
    }
}
