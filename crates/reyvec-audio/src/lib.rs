//! Звук игры (6.7): звуки событий и музыка.
//!
//! Игра просит звук по смыслу ([`Sound`]: шаг, прыжок, удар), с громкостью и
//! положением слева направо. Звуки собираются в фоне (синтез, [`synth`]) под частоту
//! звуковой карты; пока они не готовы, просьбы пропускаются. Смеситель свой
//! ([`mixer`]) поверх `cpal`: библиотека `kira` из плана тянет зависимость под
//! лицензией MPL-2.0, которой нет в `deny.toml`.
//!
//! Нет звуковой карты (сервер проверок, отключённое устройство) — игра идёт без звука,
//! а [`AudioStats::error`] говорит почему.

pub mod acoustics;
pub mod files;
pub mod mixer;
pub mod recipe;
pub mod speech;
pub mod stream;
pub mod synth;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub use crate::acoustics::Acoustics;
pub use crate::mixer::Bus;
use crate::mixer::{Command, Mixer};
use crate::synth::Bank;

/// Звук по смыслу.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Step,
    Jump,
    Land,
    Dash,
    Swing,
    Hit,
    /// Подобрал предмет (6.9).
    Pickup,
    /// Взял контрольную точку (Дм.8).
    Checkpoint,
    /// Героя ранили (6.10б).
    Hurt,
    /// Удар тел (9.6): звук материала.
    Knock(Knock),
    /// Отклик редактора моделей IsoClay (С.2ж): мягкие звуки лепки.
    Clay(Clay),
}

/// Звуки лепки в редакторе моделей.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clay {
    /// Налепили кусок: мягкий шлепок.
    Add,
    /// Вырезали: короткий шорох стеки.
    Cut,
    /// Отмена, выбор, щелчок ручки: тихий щелчок.
    Tick,
}

/// Как звучит удар: материал звонче из двух ударившихся.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knock {
    Wood,
    Metal,
    Stone,
    Rubber,
}

/// Что видно о звуке на панели.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStats {
    /// Звуковая карта: название, частота и каналы.
    pub device: Option<String>,
    /// Почему звука нет.
    pub error: Option<String>,
    /// Сколько собирались звуки в фоне, мс (нет — ещё собираются).
    pub load_ms: Option<f64>,
    /// Сколько звуков сыграно и сколько пропущено (звуки ещё не готовы).
    pub played: u64,
    pub skipped: u64,
    pub music: bool,
    /// Общая громкость от 0 до 1 (И.3в: ползунок в настройках).
    pub volume: f32,
    /// Громкость шин (Зв.2) от 0 до 1 по порядку [`Bus::ALL`]: звуки, музыка, голос.
    pub buses: [f32; 3],
    /// Сколько файлов звука прочитано (Зв.1) и последняя ошибка чтения.
    pub files: usize,
    pub file_error: Option<String>,
    /// Файл музыки, который игра просит играть (Зв.3); нет — музыка встроенная.
    pub music_file: Option<String>,
    /// Файл голоса реплики, который сейчас просят (Зв.5).
    pub voice_file: Option<String>,
    /// Акустика места, которую просит игра (Зф.1): эхо и глухота звуков игры.
    pub acoustics: Acoustics,
}

/// Громкость музыки, дБ: тише звуков игры.
const MUSIC_DB: f32 = -10.0;
const MUSIC_ID: u64 = 1;
/// Сколько секунд одна музыка сменяет другую (Зв.3).
const MUSIC_CROSS: f32 = 1.5;

/// Звук игры: звуковая карта, банк звуков и музыка.
pub struct Audio {
    /// Поток звуковой карты: пока он жив, звук идёт.
    stream: Option<cpal::Stream>,
    commands: Option<Sender<Command>>,
    loading: Option<Receiver<(Bank, f64)>>,
    bank: Option<Bank>,
    stats: AudioStats,
    next_id: u64,
    step_variant: usize,
    /// Частота звуковой карты: под неё пересчитываются файлы.
    rate: u32,
    /// Звуки из файлов (Зв.1) по пути файла.
    files: HashMap<PathBuf, FileSound>,
    file_tx: Sender<Loaded>,
    file_rx: Receiver<Loaded>,
    /// Файл музыки, который просит игра (Зв.3), и номер звучащей музыки у смесителя.
    music_file: Option<PathBuf>,
    music_id: Option<u64>,
    music_errors: Sender<String>,
    music_failed: Receiver<String>,
    /// Голос реплики (Зв.5): какой файл просят и номер звучащего голоса у смесителя.
    voice_file: Option<PathBuf>,
    voice_id: Option<u64>,
    /// Когда голос реплики доиграет: по длине файла (смеситель назад ничего не шлёт).
    voice_until: Option<std::time::Instant>,
    /// Настройки импорта файлов (Зв.6), которые назвал хозяин.
    settings: HashMap<PathBuf, FileSettings>,
    /// Звук для ролика (Рл.2): смеситель без звуковой карты, отсчёты забирает хозяин
    /// ([`Audio::render`]) по часам игры.
    offline: Option<Mixer>,
    /// Когда в последний раз менялись файлы рецептов звука (Зф.3).
    recipe_stamps: HashMap<PathBuf, Option<std::time::SystemTime>>,
    /// Гнездо эффектов места (Зф.1): через него служба меняет цепочку у смесителя.
    effects: Option<fundsp::slot::Slot>,
    /// Акустика, под которую собрана цепочка в гнезде (просимая может отличаться на
    /// неслышную долю, тогда цепочка не пересобирается).
    built_acoustics: Acoustics,
}

/// Частота звука ролика (Рл.2), Гц.
pub const OFFLINE_RATE: u32 = 48_000;

/// Откуда идёт звук.
#[derive(Clone, Copy, PartialEq)]
enum Out {
    Device,
    Silent,
    Offline,
}

/// Настройки импорта звука (Зв.6): хозяин читает их из записки `.rset` рядом с файлом и
/// называет службе через [`Audio::set_file_settings`]. Сама служба записок не читает.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FileSettings {
    /// Громкость файла: 1 — как записан, 0,5 — вдвое тише. Не больше [`VOLUME_MAX`].
    pub volume: f32,
    /// По кругу. `None` — как принято: музыка сцены по кругу, остальное один раз.
    /// Действует на музыку сцены; звук по событию всегда звучит один раз.
    pub looped: Option<bool>,
    /// Читать по частям, а не целиком: для длинных звуков (длиннее
    /// [`files::MAX_SECONDS`] с целиком не читаются). Такой звук играет посередине.
    pub stream: bool,
}

impl Default for FileSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            looped: None,
            stream: false,
        }
    }
}

/// Самая большая громкость файла из настроек импорта (вчетверо, +12 дБ): больше — уже
/// хрип, а не громкость.
pub const VOLUME_MAX: f32 = 4.0;

/// За сколько секунд замолкает голос прошлой реплики, когда пришла новая (Зв.5).
const VOICE_OUT: f32 = 0.08;

/// Прочитанный в фоне файл: путь и отсчёты или причина, почему их нет.
type Loaded = (PathBuf, Result<Arc<[f32]>, String>);

/// Звук из файла: читается, готов или не прочитался.
enum FileSound {
    /// Читается в фоне; просьбы сыграть (громкость и положение) ждут его.
    Loading(Vec<([f32; 2], Bus)>),
    Ready(Arc<[f32]>),
    /// Не прочитался: об этом сказано один раз, просьбы пропускаются.
    Failed,
}

/// Сколько просьб ждёт один читающийся файл: остальные пропускаются, чтобы после долгого
/// чтения звук не сыграл десять раз подряд.
const WAITING_MAX: usize = 4;

impl Audio {
    /// Открывает звуковую карту по умолчанию и начинает собирать звуки в фоне. Ошибки не
    /// мешают игре: без звуковой карты звук просто молчит.
    pub fn new(music: bool) -> Self {
        Self::build(music, Out::Device)
    }

    /// Звук для ролика (Рл.2): всё звучит как обычно, но не в звуковую карту, а в
    /// отсчёты, которые хозяин забирает сам ([`Self::render`]) — сколько времени игры
    /// прошло за кадр, столько и звука.
    pub fn offline(music: bool) -> Self {
        Self::build(music, Out::Offline)
    }

    /// Следующие `frames` отсчётов звука (два канала подряд: левый, правый) — только
    /// у звука для ролика ([`Self::offline`]); у остальных пусто.
    pub fn render(&mut self, frames: usize) -> Vec<f32> {
        let Some(mixer) = self.offline.as_mut() else {
            return Vec::new();
        };
        let mut out = vec![0.0; frames * 2];
        mixer.fill(&mut out, 2);
        out
    }

    /// Без звуковой карты (Бп.1, прогон быстрее жизни): звуки не звучат, а всё
    /// остальное — громкости, музыка уровня, файлы — работает как обычно.
    pub fn silent(music: bool) -> Self {
        Self::build(music, Out::Silent)
    }

    fn build(music: bool, out: Out) -> Self {
        let (file_tx, file_rx) = channel();
        let (music_errors, music_failed) = channel();
        let mut audio = Self {
            stream: None,
            commands: None,
            loading: None,
            bank: None,
            stats: AudioStats {
                music,
                volume: 1.0,
                buses: [1.0; 3],
                ..AudioStats::default()
            },
            next_id: MUSIC_ID + 1,
            step_variant: 0,
            rate: 0,
            files: HashMap::new(),
            file_tx,
            file_rx,
            music_file: None,
            music_id: None,
            music_errors,
            music_failed,
            voice_file: None,
            voice_id: None,
            voice_until: None,
            settings: HashMap::new(),
            offline: None,
            recipe_stamps: HashMap::new(),
            effects: None,
            built_acoustics: Acoustics::DRY,
        };
        let opened = match out {
            Out::Device => open().map(|(s, c, r, n)| (Some(s), c, r, n)),
            Out::Silent => Err("звук выключен на время прогона".to_owned()),
            Out::Offline => {
                let (tx, rx) = channel();
                audio.offline = Some(Mixer::new(rx));
                Ok((
                    None,
                    tx,
                    OFFLINE_RATE,
                    format!("в ролик, {OFFLINE_RATE} Гц"),
                ))
            }
        };
        let device = out == Out::Device;
        match opened {
            Ok((stream, commands, rate, name)) => {
                tracing::info!("Звук: {name}");
                audio.stats.device = Some(name);
                audio.stream = stream;
                let (front, back) = acoustics::slot(rate);
                let _ = commands.send(Command::Effects(back));
                audio.effects = Some(front);
                audio.commands = Some(commands);
                audio.rate = rate;
                let (tx, rx) = channel();
                let spawned = std::thread::Builder::new()
                    .name("reyvec-sounds".into())
                    .spawn(move || {
                        let started = std::time::Instant::now();
                        let bank = Bank::build(rate);
                        let _ = tx.send((bank, started.elapsed().as_secs_f64() * 1000.0));
                    });
                match spawned {
                    Ok(_) => audio.loading = Some(rx),
                    Err(e) => audio.stats.error = Some(format!("поток сборки звуков: {e}")),
                }
            }
            Err(e) => {
                if device {
                    tracing::warn!("Звука не будет: {e}");
                } else {
                    tracing::info!("Звука не будет: {e}");
                }
                audio.stats.error = Some(e);
            }
        }
        audio
    }

    /// Забирает готовые звуки из фона; вызывать каждый кадр.
    pub fn poll(&mut self) {
        self.poll_files();
        while let Ok(why) = self.music_failed.try_recv() {
            tracing::warn!("Музыка из файла: {why}");
            self.stats.file_error = Some(why);
        }
        let Some(rx) = &self.loading else {
            return;
        };
        if let Ok((bank, ms)) = rx.try_recv() {
            tracing::info!("Звуки собраны в фоне за {ms:.0} мс");
            self.loading = None;
            self.stats.load_ms = Some(ms);
            self.bank = Some(bank);
            // Музыка из файла могла начаться раньше, чем собрались звуки.
            if self.stats.music && self.music_id.is_none() {
                self.start_music();
            }
        }
    }

    /// Играет звук `sound` с громкостью `decibels` (0 — как есть, -6 — вдвое тише) в
    /// положении `pan` (-1 — слева, 1 — справа).
    pub fn play(&mut self, sound: Sound, decibels: f32, pan: f32) {
        let (Some(bank), Some(commands)) = (&self.bank, &self.commands) else {
            self.stats.skipped += u64::from(self.commands.is_some());
            return;
        };
        let samples = match sound {
            Sound::Step => {
                self.step_variant = (self.step_variant + 1) % bank.steps.len();
                bank.steps[self.step_variant].clone()
            }
            Sound::Jump => bank.jump.clone(),
            Sound::Land => bank.land.clone(),
            Sound::Dash => bank.dash.clone(),
            Sound::Swing => bank.swing.clone(),
            Sound::Hit => bank.hit.clone(),
            Sound::Pickup => bank.pickup.clone(),
            Sound::Checkpoint => bank.checkpoint.clone(),
            Sound::Hurt => bank.hurt.clone(),
            Sound::Knock(k) => bank.knocks[k as usize].clone(),
            Sound::Clay(c) => bank.clay[c as usize].clone(),
        };
        self.next_id += 1;
        let sent = commands.send(Command::Play {
            id: self.next_id,
            samples,
            gain: mixer::gain(decibels, pan),
            looped: false,
            bus: Bus::Sfx,
        });
        if sent.is_ok() {
            self.stats.played += 1;
        }
    }

    /// Играет звук из файла WAV или OGG (Зв.1) с громкостью `decibels` в положении `pan`.
    /// В первый раз файл читается в фоне и звучит, как только прочитан; дальше — сразу.
    /// Не прочитался — причина в [`AudioStats::file_error`] и журнале, один раз.
    pub fn play_file(&mut self, path: &Path, decibels: f32, pan: f32) {
        self.play_file_on(path, mixer::gain(decibels, pan), Bus::Sfx);
    }

    /// Голос реплики из файла WAV или OGG (Зв.5): звучит на шине «голос», посередине;
    /// голос прошлой реплики замолкает. Пока голос звучит, смеситель сам делает музыку
    /// тише. `None` — реплика без голоса или разговор кончился. Тот же файл подряд
    /// играется заново: каждая просьба — новая реплика.
    pub fn say_file(&mut self, file: Option<&Path>) {
        if let (Some(id), Some(commands)) = (self.voice_id.take(), &self.commands) {
            let _ = commands.send(Command::StopIn {
                id,
                samples: (VOICE_OUT * self.rate as f32) as u32,
            });
        }
        self.voice_until = None;
        self.voice_file = file.map(Path::to_path_buf);
        self.stats.voice_file = file.map(|f| f.display().to_string());
        if let Some(file) = file {
            self.play_file_on(file, mixer::gain(0.0, 0.0), Bus::Voice);
        }
    }

    /// Настройки импорта файла (Зв.6): громкость, круг, чтение по частям. Действуют на
    /// всё, что этот файл сыграет после; назвать нужно до первой просьбы сыграть.
    /// Поменялись у звучащей музыки — она начинается заново с новыми.
    pub fn set_file_settings(&mut self, path: &Path, settings: FileSettings) {
        let settings = FileSettings {
            volume: if settings.volume.is_finite() {
                settings.volume.clamp(0.0, VOLUME_MAX)
            } else {
                1.0
            },
            ..settings
        };
        if settings == self.settings_of(path) {
            return;
        }
        if settings == FileSettings::default() {
            self.settings.remove(path);
        } else {
            self.settings.insert(path.to_owned(), settings);
        }
        if self.stats.music && self.music_file.as_deref() == Some(path) {
            self.stop_music(0.2);
            self.start_music();
        }
    }

    fn settings_of(&self, path: &Path) -> FileSettings {
        self.settings.get(path).copied().unwrap_or_default()
    }

    /// Голос реплики ещё звучит или ещё читается с диска (Зв.5): «Авто» в разговоре ждёт
    /// его конца. Считается по длине файла; файл не прочитался или звука нет — `false`.
    pub fn voice_playing(&self) -> bool {
        match (&self.voice_file, self.voice_until) {
            (_, Some(until)) => std::time::Instant::now() < until,
            (Some(file), None) => matches!(self.files.get(file), Some(FileSound::Loading(_))),
            (None, None) => false,
        }
    }

    fn play_file_on(&mut self, path: &Path, gain: [f32; 2], bus: Bus) {
        let Some(commands) = self.commands.clone() else {
            return;
        };
        let how = self.settings_of(path);
        let gain = [gain[0] * how.volume, gain[1] * how.volume];
        // Чтение по частям (Зв.6): длинный звук идёт тем же путём, что музыка, один раз.
        // Голосу реплики нужна длина файла («Авто» ждёт его конца) — он читается целиком.
        if how.stream && bus != Bus::Voice {
            if self.files.contains_key(path) {
                self.stats.skipped += 1;
                return;
            }
            match stream::start(path, self.rate, false, self.music_errors.clone()) {
                Ok(blocks) => {
                    self.next_id += 1;
                    let sent = commands.send(Command::Stream {
                        id: self.next_id,
                        blocks,
                        gain: 0.5 * (gain[0] + gain[1]),
                        bus,
                        fade_in: 0,
                    });
                    if sent.is_ok() {
                        self.stats.played += 1;
                    }
                }
                Err(why) => {
                    self.file_failed(path, why);
                    self.files.insert(path.to_owned(), FileSound::Failed);
                }
            }
            return;
        }
        // Рецепт звука (Зф.3) правят, пока игра идёт: изменился файл — собрать заново.
        if recipe::is_recipe(path) {
            let stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
            if self.recipe_stamps.get(path) != Some(&stamp) {
                self.recipe_stamps.insert(path.to_owned(), stamp);
                if matches!(
                    self.files.get(path),
                    Some(FileSound::Ready(_) | FileSound::Failed)
                ) {
                    self.files.remove(path);
                }
            }
        }
        match self.files.get_mut(path) {
            Some(FileSound::Ready(samples)) => {
                let samples = Arc::clone(samples);
                self.send_file(samples, gain, bus);
            }
            Some(FileSound::Loading(waiting)) => {
                if waiting.len() < WAITING_MAX {
                    waiting.push((gain, bus));
                } else {
                    self.stats.skipped += 1;
                }
            }
            Some(FileSound::Failed) => self.stats.skipped += 1,
            None => {
                let (tx, rate, file) = (self.file_tx.clone(), self.rate, path.to_owned());
                let spawned = std::thread::Builder::new()
                    .name("reyvec-sound-file".into())
                    .spawn(move || {
                        let got = files::load(&file, rate);
                        let _ = tx.send((file, got));
                    });
                let state = match spawned {
                    Ok(_) => FileSound::Loading(vec![(gain, bus)]),
                    Err(e) => {
                        self.file_failed(path, format!("поток чтения звука: {e}"));
                        FileSound::Failed
                    }
                };
                self.files.insert(path.to_owned(), state);
            }
        }
    }

    /// Забыть прочитанные файлы звука: после правки файла он прочитается заново.
    pub fn forget_files(&mut self) {
        self.files.retain(|_, f| matches!(f, FileSound::Loading(_)));
        self.stats.files = 0;
        self.stats.file_error = None;
    }

    fn send_file(&mut self, samples: Arc<[f32]>, gain: [f32; 2], bus: Bus) {
        let Some(commands) = &self.commands else {
            return;
        };
        let length = samples.len();
        self.next_id += 1;
        let sent = commands.send(Command::Play {
            id: self.next_id,
            samples,
            gain,
            looped: false,
            bus,
        });
        if sent.is_ok() {
            self.stats.played += 1;
            if bus == Bus::Voice {
                self.voice_id = Some(self.next_id);
                let seconds = length as f32 / self.rate.max(1) as f32;
                self.voice_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs_f32(seconds));
            }
        }
    }

    fn file_failed(&mut self, path: &Path, why: String) {
        tracing::warn!("Звук из файла {}: {why}", path.display());
        self.stats.file_error = Some(why);
    }

    /// Забирает прочитанные в фоне файлы и играет то, что их ждало.
    fn poll_files(&mut self) {
        while let Ok((path, got)) = self.file_rx.try_recv() {
            let waiting = match self.files.remove(&path) {
                Some(FileSound::Loading(w)) => w,
                _ => Vec::new(),
            };
            match got {
                Ok(samples) => {
                    for (gain, bus) in waiting {
                        // Голос, пока читался, мог стать не нужен: реплику пролистали.
                        let stale = bus == Bus::Voice
                            && (self.voice_file.as_deref() != Some(path.as_path())
                                || self.voice_id.is_some());
                        if !stale {
                            self.send_file(Arc::clone(&samples), gain, bus);
                        }
                    }
                    self.files.insert(path, FileSound::Ready(samples));
                    self.stats.files += 1;
                }
                Err(why) => {
                    self.file_failed(&path, why);
                    self.files.insert(path, FileSound::Failed);
                }
            }
        }
    }

    /// Начинает музыку, которую сейчас просят: файл игры ([`Self::set_music_file`]) или
    /// встроенную. Файл читается по частям в своём потоке и нарастает от тишины.
    fn start_music(&mut self) {
        let how = self
            .music_file
            .as_deref()
            .map(|f| self.settings_of(f))
            .unwrap_or_default();
        let Some(commands) = &self.commands else {
            return;
        };
        match &self.music_file {
            Some(file) => match stream::start(
                file,
                self.rate,
                how.looped.unwrap_or(true),
                self.music_errors.clone(),
            ) {
                Ok(blocks) => {
                    self.next_id += 1;
                    let _ = commands.send(Command::Stream {
                        id: self.next_id,
                        blocks,
                        gain: 10f32.powf(MUSIC_DB / 20.0) * how.volume,
                        bus: Bus::Music,
                        fade_in: (MUSIC_CROSS * self.rate as f32) as u32,
                    });
                    self.music_id = Some(self.next_id);
                }
                Err(why) => {
                    tracing::warn!("Музыка из файла: {why}");
                    self.stats.file_error = Some(why);
                }
            },
            None => {
                if let Some(bank) = &self.bank {
                    let _ = commands.send(Command::Play {
                        id: MUSIC_ID,
                        samples: Arc::clone(&bank.music),
                        gain: mixer::gain(MUSIC_DB, 0.0),
                        looped: true,
                        bus: Bus::Music,
                    });
                    self.music_id = Some(MUSIC_ID);
                }
            }
        }
    }

    /// Плавно выключает звучащую музыку за `seconds`.
    fn stop_music(&mut self, seconds: f32) {
        if let (Some(id), Some(commands)) = (self.music_id.take(), &self.commands) {
            let _ = commands.send(Command::StopIn {
                id,
                samples: (seconds * self.rate as f32) as u32,
            });
        }
    }

    /// Включает или выключает музыку (выключается плавно).
    pub fn set_music(&mut self, on: bool) {
        if on == self.stats.music {
            return;
        }
        self.stats.music = on;
        if on {
            self.start_music();
        } else {
            self.stop_music(0.2);
        }
    }

    /// Музыка из файла WAV или OGG (Зв.3): играет по кругу, читается по частям, прежняя
    /// музыка плавно сменяется новой. `None` — снова встроенная музыка. Тот же файл —
    /// ничего не меняется. Пока музыка выключена, файл только запоминается.
    pub fn set_music_file(&mut self, file: Option<&Path>) {
        if self.music_file.as_deref() == file {
            return;
        }
        self.music_file = file.map(Path::to_path_buf);
        self.stats.music_file = file.map(|f| f.display().to_string());
        if self.stats.music {
            self.stop_music(MUSIC_CROSS);
            self.start_music();
        }
    }

    /// Общая громкость: 0 — тишина, 1 — как есть. Громкость слышится по квадрату
    /// ползунка, поэтому середина ползунка — заметно тише, как привычно уху.
    pub fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        if volume == self.stats.volume {
            return;
        }
        self.stats.volume = volume;
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Volume(volume * volume));
        }
    }

    /// Громкость шины (Зв.2): 0 — тишина, 1 — как есть; слышится по квадрату ползунка,
    /// как общая. Меняет и то, что уже звучит.
    pub fn set_bus_volume(&mut self, bus: Bus, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        if volume == self.stats.buses[bus as usize] {
            return;
        }
        self.stats.buses[bus as usize] = volume;
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::BusVolume(bus, volume * volume));
        }
    }

    /// Акустика места (Зф.1): эхо и глухота звуков игры. Звать можно каждый кадр:
    /// цепочка эффектов пересобирается, только когда разница слышна, и сменяется
    /// плавно ([`acoustics::FADE_SECONDS`]).
    pub fn set_acoustics(&mut self, to: Acoustics) {
        let to = to.clamped();
        self.stats.acoustics = to;
        if to.near(&self.built_acoustics) && to.is_dry() == self.built_acoustics.is_dry() {
            return;
        }
        if let Some(front) = self.effects.as_mut() {
            acoustics::set(front, to, self.rate);
            self.built_acoustics = to;
        }
    }

    pub fn stats(&self) -> AudioStats {
        self.stats.clone()
    }

    /// Есть ли звуковая карта.
    pub fn has_device(&self) -> bool {
        self.stream.is_some()
    }
}

/// Открывает звуковую карту по умолчанию: поток, очередь команд смесителю, частота и
/// название для панели.
fn open() -> Result<(cpal::Stream, Sender<Command>, u32, String), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("нет звуковой карты по умолчанию")?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("настройки звуковой карты: {e}"))?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "звуковая карта".into());
    let rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let (tx, rx) = channel();
    let mixer = Mixer::new(rx);
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config.config(), mixer, channels),
        cpal::SampleFormat::I16 => build::<i16>(&device, config.config(), mixer, channels),
        cpal::SampleFormat::U16 => build::<u16>(&device, config.config(), mixer, channels),
        cpal::SampleFormat::I32 => build::<i32>(&device, config.config(), mixer, channels),
        other => return Err(format!("формат звука {other:?} не поддержан")),
    }?;
    stream.play().map_err(|e| format!("запуск звука: {e}"))?;
    Ok((
        stream,
        tx,
        rate,
        format!("{name}, {rate} Гц, каналов {channels}"),
    ))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut mixer: Mixer,
    channels: usize,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    // Свой буфер отсчётов с запасом: в потоке звука память не выделяется (кроме редкого
    // случая, когда звуковая карта просит кусок больше обычного).
    let mut buffer = vec![0.0f32; 8192];
    device
        .build_output_stream::<T, _, _>(
            config,
            move |out: &mut [T], _| {
                if buffer.len() < out.len() {
                    buffer.resize(out.len(), 0.0);
                }
                let buf = &mut buffer[..out.len()];
                mixer.fill(buf, channels);
                for (o, s) in out.iter_mut().zip(buf.iter()) {
                    *o = T::from_sample(*s);
                }
            },
            |e| tracing::warn!("звук: {e}"),
            None,
        )
        .map_err(|e| format!("поток звука: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Без звуковой карты (как на сервере проверок) игра не падает: звуки молчат, а
    /// причина видна на панели. Со звуковой картой звуки собираются в фоне.
    /// Звук для ролика (Рл.2): сыгранный звук приходит в отсчёты, сколько попросили.
    #[test]
    fn offline_audio_renders_what_plays() {
        let mut audio = Audio::offline(false);
        for _ in 0..500 {
            audio.poll();
            if audio.stats().load_ms.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(audio.stats().load_ms.is_some(), "звуки не собрались");
        let quiet = audio.render(800);
        assert_eq!(quiet.len(), 1600);
        assert!(quiet.iter().all(|s| *s == 0.0), "без звуков — тишина");
        audio.play(Sound::Hit, 0.0, 0.0);
        let loud: f32 = (0..6).flat_map(|_| audio.render(800)).map(f32::abs).sum();
        assert!(loud > 1.0, "удара не слышно: {loud}");
        assert!(Audio::silent(false).render(800).is_empty());
    }

    #[test]
    fn works_with_or_without_a_sound_card() {
        let mut audio = Audio::new(false);
        for _ in 0..200 {
            audio.poll();
            if audio.stats().load_ms.is_some() || !audio.has_device() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        audio.play(Sound::Hit, 0.0, 0.0);
        audio.set_music(true);
        audio.set_music(false);
        let s = audio.stats();
        if audio.has_device() {
            assert!(s.device.is_some() && s.error.is_none(), "{s:?}");
        } else {
            assert!(s.error.is_some() && s.played == 0, "{s:?}");
        }
    }
}
