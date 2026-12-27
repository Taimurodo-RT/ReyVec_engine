//! Смеситель: складывает звучащие звуки в поток для звуковой карты.
//!
//! Работает в потоке звука (его зовёт звуковая карта, когда ей нужен следующий кусок).
//! Там нельзя ждать и выделять память: команды приходят через очередь без блокировок,
//! место под звучащие звуки выделено заранее, а сами отсчёты звуков общие с банком.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Сколько звуков может звучать сразу. Лишние не играют (шагов и искр много, а слышно
/// всё равно несколько последних).
pub const VOICES: usize = 32;

/// Шина громкости (Зв.2): у музыки, звуков игры и голоса свои ползунки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bus {
    /// Звуки игры: шаги, удары, звуки из скриптов.
    #[default]
    Sfx,
    Music,
    /// Голос реплик.
    Voice,
}

impl Bus {
    pub const ALL: [Self; 3] = [Self::Sfx, Self::Music, Self::Voice];
}

/// Сколько музык по частям звучит сразу: старая затихает, новая нарастает, и запас.
pub const STREAMS: usize = 4;

/// Что сделать смесителю.
pub enum Command {
    /// Сыграть звук: громкость левого и правого канала; `id` нужен, чтобы остановить.
    Play {
        id: u64,
        samples: Arc<[f32]>,
        gain: [f32; 2],
        looped: bool,
        bus: Bus,
    },
    /// Громкость шины: 0 — тишина, 1 — как есть.
    BusVolume(Bus, f32),
    /// Музыка из файла по частям (Зв.3): блоки двух каналов из потока чтения. Громкость
    /// нарастает от тишины за `fade_in` отсчётов.
    Stream {
        id: u64,
        blocks: crate::stream::Blocks,
        gain: f32,
        bus: Bus,
        fade_in: u32,
    },
    /// Плавно выключить звук `id` (музыку).
    Stop { id: u64 },
    /// Плавно выключить звук `id` за `samples` отсчётов (смена музыки, Зв.3).
    StopIn { id: u64, samples: u32 },
    /// Общая громкость: 0 — тишина, 1 — как есть.
    Volume(f32),
    /// Гнездо эффектов шины звуков (Зф.1): эхо и глухота места. Приходит один раз,
    /// дальше цепочки в нём меняет служба сама.
    Effects(Box<fundsp::slot::SlotBackend>),
}

struct Voice {
    id: u64,
    samples: Arc<[f32]>,
    pos: usize,
    gain: [f32; 2],
    looped: bool,
    bus: Bus,
    /// Плавный выход: сколько отсчётов осталось (0 — не выходит) и сколько он длится.
    fade: u32,
    fade_len: u32,
}

/// Музыка по частям: очередь блоков и блок, который звучит сейчас.
struct StreamVoice {
    id: u64,
    blocks: crate::stream::Blocks,
    now: Vec<f32>,
    pos: usize,
    gain: f32,
    bus: Bus,
    /// Громкость перехода от 0 до 1 и её шаг на отсчёт: плюс — нарастает, минус —
    /// затихает; затихла — музыка убирается.
    level: f32,
    step: f32,
}

/// Сколько отсчётов длится плавный выход при остановке (около 0,2 с при 48 кГц).
const FADE: u32 = 9_600;

/// Музыка под голосом (Зв.5): во сколько раз она тише, пока звучит голос реплики
/// (около −9 дБ), и за сколько отсчётов уходит вниз и возвращается (0,3 с при 48 кГц).
pub const DUCK: f32 = 0.35;
const DUCK_SAMPLES: f32 = 14_400.0;

pub struct Mixer {
    commands: Receiver<Command>,
    voices: Vec<Voice>,
    streams: Vec<StreamVoice>,
    master: f32,
    /// Громкость шин по порядку [`Bus::ALL`].
    buses: [f32; 3],
    /// Множитель музыки под голосом (Зв.5): 1 — голоса нет, [`DUCK`] — голос звучит.
    duck: f32,
    /// Эффекты шины звуков (Зф.1): нет — звуки идут как есть.
    effects: Option<Box<fundsp::slot::SlotBackend>>,
}

impl Mixer {
    pub fn new(commands: Receiver<Command>) -> Self {
        Self {
            commands,
            voices: Vec::with_capacity(VOICES),
            streams: Vec::with_capacity(STREAMS),
            master: 1.0,
            buses: [1.0; 3],
            duck: 1.0,
            effects: None,
        }
    }

    /// Звучащих сейчас.
    #[cfg(test)]
    pub fn playing(&self) -> usize {
        self.voices.len()
    }

    fn take_commands(&mut self) {
        while let Ok(c) = self.commands.try_recv() {
            match c {
                Command::Play {
                    id,
                    samples,
                    gain,
                    looped,
                    bus,
                } => {
                    if self.voices.len() < VOICES {
                        self.voices.push(Voice {
                            id,
                            samples,
                            pos: 0,
                            gain,
                            looped,
                            bus,
                            fade: 0,
                            fade_len: FADE,
                        });
                    }
                }
                Command::Stream {
                    id,
                    blocks,
                    gain,
                    bus,
                    fade_in,
                } => {
                    if self.streams.len() < STREAMS {
                        self.streams.push(StreamVoice {
                            id,
                            blocks,
                            now: Vec::new(),
                            pos: 0,
                            gain,
                            bus,
                            level: if fade_in == 0 { 1.0 } else { 0.0 },
                            step: 1.0 / fade_in.max(1) as f32,
                        });
                    }
                }
                Command::Stop { id } => self.stop(id, FADE),
                Command::StopIn { id, samples } => self.stop(id, samples.max(1)),
                Command::Volume(v) => self.master = v.clamp(0.0, 1.0),
                Command::BusVolume(bus, v) => self.buses[bus as usize] = v.clamp(0.0, 1.0),
                Command::Effects(fx) => self.effects = Some(fx),
            }
        }
    }

    fn stop(&mut self, id: u64, samples: u32) {
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.fade = samples;
            v.fade_len = samples;
        }
        for s in self.streams.iter_mut().filter(|s| s.id == id) {
            s.step = -1.0 / samples as f32;
        }
    }

    /// Музыка по частям: её вклад в кадр. Блок кончился — берётся следующий из очереди,
    /// отыгранный уходит назад потоку чтения; очередь пуста (чтение не успело) — тишина.
    fn stream_frame(s: &mut StreamVoice, bus: f32) -> [f32; 2] {
        if s.pos + 1 >= s.now.len() {
            let next = match s.blocks.ready.try_recv() {
                Ok(next) => next,
                Err(std::sync::mpsc::TryRecvError::Empty) => return [0.0; 2],
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    // Файл «один раз» доигран (Зв.6) или чтение сломалось: звук уходит.
                    s.now.clear();
                    s.level = 0.0;
                    s.step = -1.0;
                    return [0.0; 2];
                }
            };
            let spent = std::mem::replace(&mut s.now, next);
            if spent.capacity() > 0 {
                let _ = s.blocks.spent.try_send(spent);
            }
            s.pos = 0;
            if s.now.len() < 2 {
                return [0.0; 2];
            }
        }
        let k = s.gain * bus * s.level;
        let frame = [s.now[s.pos] * k, s.now[s.pos + 1] * k];
        s.pos += 2;
        s.level = (s.level + s.step).clamp(0.0, 1.0);
        frame
    }

    /// Звучащих музык по частям.
    #[cfg(test)]
    pub fn streaming(&self) -> usize {
        self.streams.len()
    }

    /// Заполняет `out` (каналы подряд, `channels` на кадр) сводом всех звуков.
    pub fn fill(&mut self, out: &mut [f32], channels: usize) {
        self.take_commands();
        let channels = channels.max(1);
        // Голос реплики звучит — музыка плавно уходит вниз, замолчал — возвращается.
        let speaking = self
            .voices
            .iter()
            .any(|v| v.bus == Bus::Voice && v.pos < v.samples.len());
        let duck_to = if speaking { DUCK } else { 1.0 };
        let duck_step = (1.0 - DUCK) / DUCK_SAMPLES;
        for frame in out.chunks_mut(channels) {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            // Звуки игры отдельно: через эффекты места (Зф.1).
            let mut sfx = [0.0f32; 2];
            self.duck += (duck_to - self.duck).clamp(-duck_step, duck_step);
            let mut buses = self.buses;
            buses[Bus::Music as usize] *= self.duck;
            for v in &mut self.voices {
                if v.pos >= v.samples.len() {
                    continue;
                }
                let mut s = v.samples[v.pos];
                if v.fade > 0 {
                    s *= v.fade as f32 / v.fade_len.max(1) as f32;
                    v.fade -= 1;
                    if v.fade == 0 {
                        // Затих полностью: дальше не звучит.
                        v.pos = v.samples.len();
                        v.looped = false;
                        continue;
                    }
                }
                s *= buses[v.bus as usize];
                if v.bus == Bus::Sfx {
                    sfx[0] += s * v.gain[0];
                    sfx[1] += s * v.gain[1];
                } else {
                    l += s * v.gain[0];
                    r += s * v.gain[1];
                }
                v.pos += 1;
                if v.pos >= v.samples.len() && v.looped {
                    v.pos = 0;
                }
            }
            for s in &mut self.streams {
                let f = Self::stream_frame(s, buses[s.bus as usize]);
                if s.bus == Bus::Sfx {
                    sfx[0] += f[0];
                    sfx[1] += f[1];
                } else {
                    l += f[0];
                    r += f[1];
                }
            }
            if let Some(fx) = self.effects.as_deref_mut() {
                let mut wet = [0.0f32; 2];
                fundsp::audiounit::AudioUnit::tick(fx, &sfx, &mut wet);
                sfx = wet;
            }
            l += sfx[0];
            r += sfx[1];
            // Мягкое ограничение: много звуков разом не хрипят, а чуть сжимаются.
            let (l, r) = (soft_clip(l * self.master), soft_clip(r * self.master));
            match frame.len() {
                1 => frame[0] = 0.5 * (l + r),
                _ => {
                    frame[0] = l;
                    frame[1] = r;
                    for c in &mut frame[2..] {
                        *c = 0.0;
                    }
                }
            }
        }
        // Доигравшие уходят (порядок не важен; память не освобождается: отсчёты общие).
        self.voices.retain(|v| v.pos < v.samples.len());
        // Затихшая музыка уходит: поток чтения увидит это и закончится.
        self.streams.retain(|s| !(s.step < 0.0 && s.level <= 0.0));
    }
}

fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.8 {
        x
    } else {
        // Выше 0,8 плавно подходит к 1 и не переходит её.
        let over = x.abs() - 0.8;
        (0.8 + 0.2 * (over / (over + 0.2))).copysign(x)
    }
}

/// Громкость в децибелах и положение слева направо (-1…1) в громкости каналов: при
/// положении 0 оба канала одинаковы, по краям звук почти целиком в одном канале.
pub fn gain(decibels: f32, pan: f32) -> [f32; 2] {
    let amp = 10f32.powf(decibels / 20.0);
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [amp * a.cos(), amp * a.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn plays_mixes_and_drops_finished_sounds() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        let one: Arc<[f32]> = vec![0.5; 4].into();
        tx.send(Command::Play {
            id: 1,
            samples: one.clone(),
            gain: [1.0, 0.0],
            looped: false,
            bus: Bus::Sfx,
        })
        .unwrap();
        tx.send(Command::Play {
            id: 2,
            samples: one,
            gain: [0.0, 0.5],
            looped: false,
            bus: Bus::Sfx,
        })
        .unwrap();
        let mut out = [9.0f32; 2 * 6];
        m.fill(&mut out, 2);
        assert_eq!(&out[..2], &[0.5, 0.25]);
        assert_eq!(&out[8..], &[0.0, 0.0, 0.0, 0.0], "доиграли — тишина");
        assert_eq!(m.playing(), 0);
    }

    #[test]
    fn master_volume_scales_the_whole_mix() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        tx.send(Command::Volume(0.5)).unwrap();
        tx.send(Command::Play {
            id: 1,
            samples: vec![0.5; 2].into(),
            gain: [1.0, 1.0],
            looped: false,
            bus: Bus::Sfx,
        })
        .unwrap();
        let mut out = [0.0f32; 2];
        m.fill(&mut out, 2);
        assert_eq!(out, [0.25, 0.25]);
        tx.send(Command::Volume(0.0)).unwrap();
        m.fill(&mut out, 2);
        assert_eq!(out, [0.0, 0.0], "тишина");
    }

    #[test]
    fn bus_volume_touches_only_its_sounds() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        tx.send(Command::BusVolume(Bus::Music, 0.5)).unwrap();
        for (id, bus, gain) in [(1, Bus::Music, [1.0, 0.0]), (2, Bus::Sfx, [0.0, 1.0])] {
            tx.send(Command::Play {
                id,
                samples: vec![0.5; 4].into(),
                gain,
                looped: false,
                bus,
            })
            .unwrap();
        }
        let mut out = [0.0f32; 2];
        m.fill(&mut out, 2);
        assert_eq!(out, [0.25, 0.5], "музыка вдвое тише, звук игры как был");
        // Ползунок слышен сразу, на уже звучащем.
        tx.send(Command::BusVolume(Bus::Sfx, 0.0)).unwrap();
        m.fill(&mut out, 2);
        assert_eq!(out, [0.25, 0.0]);
    }

    /// Зв.5: пока звучит голос, музыка плавно становится тише и потом возвращается;
    /// звуки игры не трогаются.
    #[test]
    fn music_ducks_under_a_voice_and_comes_back() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        let play = |id, bus, gain, len: usize, looped| Command::Play {
            id,
            samples: vec![0.5; len].into(),
            gain,
            looped,
            bus,
        };
        tx.send(play(1, Bus::Music, [1.0, 0.0], 8, true)).unwrap();
        tx.send(play(2, Bus::Sfx, [0.0, 1.0], 8, true)).unwrap();
        let mut out = vec![0.0f32; 2 * 100];
        m.fill(&mut out, 2);
        assert_eq!(out[198..], [0.5, 0.5], "без голоса музыка как есть");
        // Голос на 0,6 с: к концу музыка на уровне DUCK, звук игры прежний.
        tx.send(play(3, Bus::Voice, [0.0, 0.0], 28_800, false))
            .unwrap();
        let mut out = vec![0.0f32; 2 * 28_800];
        m.fill(&mut out, 2);
        assert!(out[2] > 0.49, "уходит плавно, не щелчком: {}", out[2]);
        let (l, r) = (out[out.len() - 2], out[out.len() - 1]);
        assert!((l - 0.5 * DUCK).abs() < 1e-3, "{l}");
        assert_eq!(r, 0.5);
        // Голос кончился: музыка возвращается.
        m.fill(&mut out, 2);
        assert!((out[out.len() - 2] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn music_loops_until_stopped_then_fades() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        tx.send(Command::Play {
            id: 7,
            samples: vec![0.1; 100].into(),
            gain: [1.0, 1.0],
            looped: true,
            bus: Bus::Music,
        })
        .unwrap();
        let mut out = vec![0.0f32; 2 * 1000];
        m.fill(&mut out, 2);
        assert!(
            out.iter().all(|&s| (s - 0.1).abs() < 1e-6),
            "играет по кругу"
        );
        tx.send(Command::Stop { id: 7 }).unwrap();
        let mut out = vec![0.0f32; 2 * (FADE as usize + 10)];
        m.fill(&mut out, 2);
        assert!(out[0] > out[2 * 5000], "затихает");
        assert_eq!(out[out.len() - 1], 0.0, "затих");
        assert_eq!(m.playing(), 0);
    }

    /// Зв.6: звук по частям «один раз» доигрывает свои блоки и уходит сам, когда поток
    /// чтения закрыл очередь.
    #[test]
    fn one_shot_stream_leaves_when_its_file_ends() {
        use std::sync::mpsc::sync_channel;
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        let (ready_tx, ready) = sync_channel(8);
        let (spent, _spent_rx) = sync_channel(8);
        ready_tx.send(vec![0.4f32; 2 * 100]).unwrap();
        drop(ready_tx);
        tx.send(Command::Stream {
            id: 3,
            blocks: crate::stream::Blocks { ready, spent },
            gain: 1.0,
            bus: Bus::Sfx,
            fade_in: 0,
        })
        .unwrap();
        let mut out = vec![0.0f32; 2 * 150];
        m.fill(&mut out, 2);
        assert!((out[2 * 50] - 0.4).abs() < 1e-5, "звучит: {}", out[2 * 50]);
        assert_eq!(out[2 * 120], 0.0);
        assert_eq!(m.streaming(), 0, "доиграл и ушёл");
    }

    /// Зв.3: музыка по частям нарастает от тишины, идёт в оба канала через шину музыки,
    /// а после остановки плавно затихает и уходит.
    #[test]
    fn stream_fades_in_plays_stereo_and_fades_out() {
        use std::sync::mpsc::sync_channel;
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        let (ready_tx, ready) = sync_channel(8);
        let (spent, spent_rx) = sync_channel(8);
        for _ in 0..4 {
            let block: Vec<f32> = (0..200).flat_map(|_| [0.4f32, -0.2]).collect();
            ready_tx.send(block).unwrap();
        }
        tx.send(Command::BusVolume(Bus::Music, 0.5)).unwrap();
        tx.send(Command::Stream {
            id: 9,
            blocks: crate::stream::Blocks { ready, spent },
            gain: 1.0,
            bus: Bus::Music,
            fade_in: 100,
        })
        .unwrap();
        let mut out = vec![0.0f32; 2 * 300];
        m.fill(&mut out, 2);
        assert_eq!(&out[..2], &[0.0, 0.0], "начинает с тишины");
        assert!(out[2 * 50] > 0.05 && out[2 * 50] < 0.15, "нарастает");
        assert!((out[2 * 250] - 0.2).abs() < 1e-5 && (out[2 * 250 + 1] + 0.1).abs() < 1e-5);
        assert!(spent_rx.try_recv().is_ok(), "отыгранный блок вернулся");
        tx.send(Command::StopIn {
            id: 9,
            samples: 100,
        })
        .unwrap();
        let mut out = vec![0.0f32; 2 * 200];
        m.fill(&mut out, 2);
        assert!(out[2 * 50] > 0.0 && out[2 * 50] < 0.2, "затихает");
        assert_eq!(out[2 * 150], 0.0);
        assert_eq!(m.streaming(), 0);
        // Очередь пуста — тишина, а не ошибка.
        assert!(
            ready_tx.send(Vec::new()).is_err(),
            "смеситель больше не слушает"
        );
    }

    #[test]
    fn too_many_sounds_are_dropped_and_loud_mix_stays_below_one() {
        let (tx, rx) = channel();
        let mut m = Mixer::new(rx);
        for id in 0..(VOICES as u64 + 10) {
            tx.send(Command::Play {
                id,
                samples: vec![1.0; 10].into(),
                gain: [1.0, 1.0],
                looped: false,
                bus: Bus::Sfx,
            })
            .unwrap();
        }
        let mut out = [0.0f32; 2];
        m.fill(&mut out, 2);
        assert_eq!(m.playing(), VOICES);
        assert!(out[0] < 1.0 && out[0] > 0.95, "{}", out[0]);
    }

    #[test]
    fn pan_moves_sound_between_channels() {
        let c = gain(0.0, 0.0);
        assert!((c[0] - c[1]).abs() < 1e-6);
        let r = gain(0.0, 1.0);
        assert!(r[0] < 1e-6 && r[1] > 0.99);
        let quiet = gain(-20.0, 0.0);
        assert!((quiet[0] - 0.1 * c[0]).abs() < 1e-4);
    }
}
