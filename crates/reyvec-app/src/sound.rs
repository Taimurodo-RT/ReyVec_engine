//! Звук событий игры (6.7): какой звук, насколько громко и с какой стороны.

use reyvec_audio::{Knock, Sound};
use reyvec_scene::GameEvent;

/// Звук события, громкость в децибелах и место в сцене (для положения слева направо).
/// У числа урона своего звука нет: его слышно как попадание.
pub(crate) fn sound_for(event: &GameEvent) -> Option<(Sound, f32, [f32; 2])> {
    Some(match *event {
        GameEvent::Run { at, .. } => (Sound::Step, -12.0, at),
        GameEvent::Pickup { at } => (Sound::Pickup, -8.0, at),
        GameEvent::Jumped { at } => (Sound::Jump, -9.0, at),
        // Чем сильнее упал, тем громче (с 4 единиц в секунду уже в полную силу).
        GameEvent::Landed { at, speed } => (Sound::Land, -18.0 + 4.5 * speed.min(4.0), at),
        GameEvent::Dashed { at, .. } => (Sound::Dash, -8.0, at),
        GameEvent::Swing { at, .. } => (Sound::Swing, -9.0, at),
        GameEvent::Hit { at, .. } => (Sound::Hit, -2.0, at),
        GameEvent::Hurt { at, .. } => (Sound::Hurt, -4.0, at),
        GameEvent::Died { at } => (Sound::Land, 0.0, at),
        GameEvent::Checkpoint { at } => (Sound::Checkpoint, -6.0, at),
        GameEvent::Damage { .. } | GameEvent::Zone { .. } => {
            return None;
        }
        // Звук из файла (Зв.1) играет сама программа: ему нужен путь из снимка сцены.
        GameEvent::Sound { .. } => return None,
        GameEvent::Matter { at, fx, .. } => match fx {
            reyvec_frame::MatterFx::Chips => (Sound::Hit, -6.0, at),
            _ => return None,
        },
        // Отклик скрипта (9.10): звук того же события игры, если он его просит.
        GameEvent::Cue { sound: false, .. } => return None,
        GameEvent::Cue { .. } => return sound_for(&event.plain()),
        // Удар тел (9.6): чем сильнее, тем громче (с 4 единиц в секунду — в полную силу).
        GameEvent::Impact {
            at,
            speed,
            material,
        } => {
            use reyvec_scene::Material as M;
            let knock = match material {
                M::Wood => Knock::Wood,
                M::Metal => Knock::Metal,
                M::Stone => Knock::Stone,
                M::Rubber => Knock::Rubber,
            };
            (Sound::Knock(knock), -22.0 + 5.0 * speed.min(4.0), at)
        }
    })
}

/// Громкость звука из файла, дБ, по силе из скрипта: 1 — как записан, 0,5 — вдвое тише
/// (−6 дБ), 2 — вдвое громче; тише 0,02 не бывает.
pub(crate) fn file_decibels(power: f32) -> f32 {
    20.0 * power.clamp(0.02, 2.0).log10()
}

/// Ближе этого (единицы сцены) звук звучит в полную силу.
const NEAR: f32 = 1.5;
/// Дальше этого звук не играется вовсе.
const FAR: f32 = 14.0;

/// Насколько тише звук из точки `at` для слушателя в точке `listener` (Зв.4), дБ: рядом —
/// 0, дальше — минус 6 дБ на каждое удвоение расстояния, у самой границы слышимости
/// плавно сходит на нет. `None` — слишком далеко, звук не играется.
pub(crate) fn distance_decibels(at: [f32; 2], listener: [f32; 2]) -> Option<f32> {
    let d = (at[0] - listener[0]).hypot(at[1] - listener[1]);
    if !d.is_finite() || d >= FAR {
        return None;
    }
    let fall = -20.0 * (d.max(NEAR) / NEAR).log10();
    // Последняя четверть пути до границы: ещё до −24 дБ сверху, чтобы звук не обрывался.
    let edge = ((d - FAR * 0.75) / (FAR * 0.25)).clamp(0.0, 1.0);
    Some(fall - 24.0 * edge)
}

/// Положение слева направо (-1…1) для точки сцены `x` при камере с серединой
/// `center`, приближением `zoom` и отношением сторон окна `aspect`. Край экрана — 0,8:
/// совсем в одно ухо звучит неестественно.
pub(crate) fn pan_for(x: f32, center: f64, zoom: f64, aspect: f64) -> f32 {
    let screen = (f64::from(x) - center) * zoom / aspect.max(1e-3);
    (screen.clamp(-1.0, 1.0) * 0.8) as f32
}

/// Настройки игрока из «Настроек» в файле `settings/player.ron` рядом с программой
/// (Пр.4): громкости — общая и три шины, размер интерфейса и скорость печати реплик
/// (ТК.6). Игра читает их при запуске и пишет после перемены. Старый файл
/// `settings/sound.ron` (только громкости) читается, если нового ещё нет.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct SoundFile {
    pub volume: f32,
    pub sfx: f32,
    pub music: f32,
    pub voice: f32,
    /// Размер интерфейса (И.10а): 1 — как задумано.
    pub ui_scale: f32,
    /// Скорость печати реплик, букв в секунду; 0 — сразу.
    pub text_speed: f32,
    /// Озвучка текста для незрячих (ТК.10).
    pub speech: bool,
    /// «Пропуск» листает и непрочитанное (Нв.3г).
    pub skip_all: bool,
    /// Сколько секунд «Авто» держит реплику, кроме времени на буквы (Нв.3г).
    pub auto_delay: f32,
}

impl Default for SoundFile {
    fn default() -> Self {
        Self {
            volume: 1.0,
            sfx: 1.0,
            music: 1.0,
            voice: 1.0,
            ui_scale: 1.0,
            text_speed: crate::story_screen::TYPE_SPEED,
            speech: false,
            skip_all: false,
            auto_delay: crate::story_screen::AUTO_BASE.as_secs_f32(),
        }
    }
}

impl SoundFile {
    /// Что сейчас: громкости из звука, размер и скорость — из интерфейса.
    pub(crate) fn of(
        stats: &reyvec_audio::AudioStats,
        ui_scale: f32,
        text_speed: f32,
        speech: bool,
        (skip_all, auto_delay): (bool, f32),
    ) -> Self {
        Self {
            volume: stats.volume,
            sfx: stats.buses[reyvec_audio::Bus::Sfx as usize],
            music: stats.buses[reyvec_audio::Bus::Music as usize],
            voice: stats.buses[reyvec_audio::Bus::Voice as usize],
            ui_scale,
            text_speed,
            speech,
            skip_all,
            auto_delay,
        }
    }

    pub(crate) fn apply(&self, audio: &mut reyvec_audio::Audio) {
        audio.set_volume(self.volume);
        audio.set_bus_volume(reyvec_audio::Bus::Sfx, self.sfx);
        audio.set_bus_volume(reyvec_audio::Bus::Music, self.music);
        audio.set_bus_volume(reyvec_audio::Bus::Voice, self.voice);
    }
}

/// Сколько громкость должна постоять на месте, чтобы её записали: ползунок тянут
/// десятки кадров подряд, файл пишется один раз в конце.
const SAVE_AFTER: std::time::Duration = std::time::Duration::from_millis(600);

/// Как часто перечитывается записка настроек импорта звука (Зв.6): правка в редакторе
/// слышна в запущенной игре через секунду.
const NOTE_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// Настройки импорта звуков (Зв.6): записки `<файл>.rset` рядом с файлами. Хозяин читает
/// их и называет звуковой службе — сама служба о записках не знает.
#[derive(Default)]
pub(crate) struct SoundNotes {
    /// Когда записку файла смотрели в последний раз.
    seen: std::collections::HashMap<std::path::PathBuf, std::time::Instant>,
}

impl SoundNotes {
    /// Перед тем как играть `file`: его настройки импорта — звуковой службе. Записка
    /// не читается — об этом в журнале, звук играет как без неё.
    pub(crate) fn tell(&mut self, audio: &mut reyvec_audio::Audio, file: &std::path::Path) {
        let now = std::time::Instant::now();
        if self
            .seen
            .get(file)
            .is_some_and(|t| now.duration_since(*t) < NOTE_EVERY)
        {
            return;
        }
        self.seen.insert(file.to_owned(), now);
        audio.set_file_settings(file, file_settings(file));
    }
}

/// Настройки импорта файла звука словами службы. Записки нет или она не читается —
/// умолчания.
fn file_settings(file: &std::path::Path) -> reyvec_audio::FileSettings {
    use reyvec_files::import::{ImportSettings, settings_of};
    match settings_of(file) {
        Ok(Some(ImportSettings::Sound(s))) => reyvec_audio::FileSettings {
            volume: s.volume,
            looped: s.looped,
            stream: s.stream,
        },
        Ok(_) => reyvec_audio::FileSettings::default(),
        Err(e) => {
            tracing::warn!("Настройки импорта звука: {e}");
            reyvec_audio::FileSettings::default()
        }
    }
}

/// Следит за громкостями и пишет их в файл, когда они перестали меняться.
pub(crate) struct SoundKeeper {
    path: std::path::PathBuf,
    saved: SoundFile,
    seen: SoundFile,
    since: std::time::Instant,
}

impl SoundKeeper {
    /// Читает файл `path`; `None` — файла нет или он не читается (тогда громкости как
    /// у программы по умолчанию, а файл появится после первой перемены).
    pub(crate) fn open(path: std::path::PathBuf, now: SoundFile) -> (Self, Option<SoundFile>) {
        // До ТК.6 файл звался sound.ron и хранил только громкости.
        let old = path.with_file_name("sound.ron");
        let text = std::fs::read_to_string(&path)
            .or_else(|_| std::fs::read_to_string(&old))
            .ok();
        let file = text.and_then(|text| match ron::from_str::<SoundFile>(&text) {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!("Настройки игрока {}: {e}", path.display());
                None
            }
        });
        let start = file.unwrap_or(now);
        let keeper = Self {
            path,
            saved: start,
            seen: start,
            since: std::time::Instant::now(),
        };
        (keeper, file)
    }

    /// Громкости этого кадра. `true` — записал файл.
    pub(crate) fn watch(&mut self, now: SoundFile, at: std::time::Instant) -> bool {
        if now != self.seen {
            self.seen = now;
            self.since = at;
            return false;
        }
        if now == self.saved || at.duration_since(self.since) < SAVE_AFTER {
            return false;
        }
        self.saved = now;
        let text =
            ron::ser::to_string_pretty(&now, ron::ser::PrettyConfig::default()).unwrap_or_default();
        let written = self
            .path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&self.path, text));
        match written {
            Ok(()) => tracing::info!("Настройки игрока сохранены: {}", self.path.display()),
            Err(e) => tracing::warn!(
                "Настройки игрока не сохранены ({}): {e}",
                self.path.display()
            ),
        }
        true
    }
}

/// Акустика места из снимка мира (Зф.1) — в числа службы звука.
pub(crate) fn acoustics(a: reyvec_frame::Acoustics) -> reyvec_audio::Acoustics {
    reyvec_audio::Acoustics {
        echo: a.echo,
        room: a.room,
        time: a.time,
        muffle: a.muffle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Скрипту разрешены ровно те файлы звука, которые умеет читать служба звука.
    /// Зв.6: записка `.rset` рядом со звуком становится настройками службы.
    #[test]
    fn import_note_becomes_file_settings() {
        let dir = std::env::temp_dir().join(format!("reyvec-sound-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("wind.ogg");
        assert_eq!(file_settings(&file), reyvec_audio::FileSettings::default());
        std::fs::write(
            dir.join("wind.ogg.rset"),
            "(format: \"reyvec-import\", version: 1, loop: false, volume: 0.5, stream: true)",
        )
        .unwrap();
        assert_eq!(
            file_settings(&file),
            reyvec_audio::FileSettings {
                volume: 0.5,
                looped: Some(false),
                stream: true,
            }
        );
        // Битая записка не мешает играть.
        std::fs::write(dir.join("wind.ogg.rset"), "(volume: -1)").unwrap();
        assert_eq!(file_settings(&file), reyvec_audio::FileSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn script_sound_files_are_the_ones_audio_reads() {
        assert_eq!(
            reyvec_frame::SOUND_EXTENSIONS,
            reyvec_audio::files::EXTENSIONS
        );
        assert_eq!(file_decibels(1.0), 0.0);
        assert!((file_decibels(0.5) + 6.02).abs() < 0.01);
        assert!(file_decibels(0.0) < -30.0 && file_decibels(9.0) < 6.1);
    }

    #[test]
    fn harder_landing_is_louder_and_hit_is_loudest() {
        let soft = sound_for(&GameEvent::Landed {
            at: [0.0, 0.0],
            speed: 0.5,
        })
        .unwrap();
        let hard = sound_for(&GameEvent::Landed {
            at: [0.0, 0.0],
            speed: 6.0,
        })
        .unwrap();
        assert!(hard.1 > soft.1 && hard.1 <= 0.0);
        let hit = sound_for(&GameEvent::Hit {
            at: [0.0, 0.0],
            dir: 1.0,
        })
        .unwrap();
        assert_eq!(hit.0, Sound::Hit);
        let step = sound_for(&GameEvent::Run {
            at: [0.0, 0.0],
            dir: 1.0,
        })
        .unwrap();
        assert!(hit.1 > step.1, "удар громче шага");
        let knock = |speed| {
            sound_for(&GameEvent::Impact {
                at: [0.0, 0.0],
                speed,
                material: reyvec_scene::Material::Metal,
            })
            .unwrap()
        };
        assert_eq!(knock(1.0).0, Sound::Knock(Knock::Metal));
        assert!(knock(4.0).1 > knock(1.0).1 && knock(9.0).1 <= 0.0);
    }

    #[test]
    fn far_sounds_are_quieter_and_very_far_are_silent() {
        let me = [1.0, 0.0];
        assert_eq!(distance_decibels([1.0, 0.0], me), Some(0.0));
        assert_eq!(
            distance_decibels([2.0, 0.5], me),
            Some(0.0),
            "рядом — в полную силу"
        );
        let near = distance_decibels([4.0, 0.0], me).unwrap();
        let far = distance_decibels([7.0, 0.0], me).unwrap();
        assert!((near + 6.02).abs() < 0.01, "{near}");
        assert!(
            (far - near + 6.02).abs() < 0.01,
            "вдвое дальше — на 6 дБ тише"
        );
        let edge = distance_decibels([14.9, 0.0], me).unwrap();
        assert!(edge < -40.0, "{edge}");
        assert_eq!(distance_decibels([15.0, 0.0], me), None);
        assert_eq!(distance_decibels([f32::NAN, 0.0], me), None);
    }

    #[test]
    fn pan_follows_the_screen_side() {
        assert_eq!(pan_for(0.0, 0.0, 1.0, 16.0 / 9.0), 0.0);
        assert!(pan_for(1.0, 0.0, 1.0, 16.0 / 9.0) > 0.4);
        assert!(pan_for(-5.0, 0.0, 1.0, 16.0 / 9.0) == -0.8);
    }

    /// Пр.4: громкость пишется в файл, когда ползунок отпустили, и читается при запуске.
    #[test]
    fn volumes_are_saved_once_settled_and_read_back() {
        let dir = std::env::temp_dir().join(format!("reyvec-sound-{}", std::process::id()));
        let path = dir.join("settings").join("player.ron");
        let _ = std::fs::remove_dir_all(&dir);
        let (mut keeper, file) = SoundKeeper::open(path.clone(), SoundFile::default());
        assert_eq!(file, None);
        let t = std::time::Instant::now();
        let quiet = SoundFile {
            music: 0.25,
            ..SoundFile::default()
        };
        // Пока значение меняется и только что поменялось — не пишем.
        assert!(!keeper.watch(quiet, t));
        assert!(!keeper.watch(quiet, t + SAVE_AFTER / 2));
        assert!(!path.exists());
        assert!(keeper.watch(quiet, t + SAVE_AFTER));
        // Записано один раз.
        assert!(!keeper.watch(quiet, t + SAVE_AFTER * 3));
        let (_, file) = SoundKeeper::open(path.clone(), SoundFile::default());
        assert_eq!(file, Some(quiet));
        // ТК.6: размер интерфейса и скорость текста — в том же файле.
        let slow = SoundFile {
            ui_scale: 1.25,
            text_speed: 0.0,
            speech: true,
            // Нв.3г: настройки новеллы — там же.
            skip_all: true,
            auto_delay: 2.5,
            ..quiet
        };
        assert!(!keeper.watch(slow, t + SAVE_AFTER * 4));
        assert!(keeper.watch(slow, t + SAVE_AFTER * 6));
        let (_, file) = SoundKeeper::open(path.clone(), SoundFile::default());
        assert_eq!(file, Some(slow));
        // Старый файл только с громкостями читается, остальное — по умолчанию.
        std::fs::remove_file(&path).unwrap();
        std::fs::write(path.with_file_name("sound.ron"), "(volume: 0.5)").unwrap();
        let (_, file) = SoundKeeper::open(path, SoundFile::default());
        assert_eq!(
            file,
            Some(SoundFile {
                volume: 0.5,
                ..SoundFile::default()
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
