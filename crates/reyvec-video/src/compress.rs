//! Сжатый ролик (Рл.3): готовый `.avi` из [`crate::Recorder`] пережимается в `.mp4` или
//! `.webm` программой ffmpeg, если она стоит на компьютере.
//!
//! Так делает Movie Maker у Godot: сам движок пишет простой и быстрый файл, а сжатие для
//! выкладки отдаёт ffmpeg. Свой кодировщик AV1 в движке — тяжёлая зависимость ради одной
//! кнопки, ffmpeg сжимает лучше и быстрее.
//!
//! - `.mp4` — H.264 и звук AAC: открывается везде (телефон, браузер, мессенджеры).
//! - `.webm` — AV1 (SVT-AV1, иначе libaom) и звук Opus: такой ролик умеет показывать сам
//!   движок ([`crate::Video`]), его можно положить в интерфейс игры. Если в ffmpeg нет
//!   AV1, берётся VP9 (тогда в движке ролик не откроется, только в браузере и плеере).
//!
//! Где искать ffmpeg: переменная окружения `REYVEC_FFMPEG` (путь к программе), иначе
//! `ffmpeg` из `PATH`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::VideoError;

/// В какие сжатые ролики умеем пережимать (расширение файла).
pub const COMPRESSED_EXTENSIONS: &[&str] = &["mp4", "webm"];

/// Чем сжат готовый ролик.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compressed {
    pub path: PathBuf,
    /// Сжатие картинки, как его называет ffmpeg (`libx264`, `libsvtav1`…).
    pub video_codec: &'static str,
    pub bytes: u64,
}

/// Нужно ли пережимать ролик с таким именем (`.mp4` или `.webm`).
pub fn wants_compression(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        COMPRESSED_EXTENSIONS
            .iter()
            .any(|x| x.eq_ignore_ascii_case(e))
    })
}

/// Программа ffmpeg, если она нашлась и запускается.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let program = std::env::var_os("REYVEC_FFMPEG")
        .filter(|p| !p.is_empty())
        .map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
    let ok = Command::new(&program)
        .args(["-hide_banner", "-version"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then_some(program)
}

/// Какие кодировщики есть в этой сборке ffmpeg (список `ffmpeg -encoders`).
fn encoders(ffmpeg: &Path) -> String {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

fn has(list: &str, name: &str) -> bool {
    list.lines()
        .any(|l| l.split_whitespace().nth(1) == Some(name))
}

/// Параметры ffmpeg для картинки и звука под расширение `out`.
fn codec_args(out: &Path, list: &str) -> Result<(&'static str, Vec<&'static str>), VideoError> {
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let pick = |names: &[&'static str]| names.iter().copied().find(|n| has(list, n));
    match ext.as_str() {
        "mp4" => {
            let v = pick(&["libx264", "h264_nvenc", "h264_mf"])
                .ok_or_else(|| VideoError::Codec("в этой сборке ffmpeg нет сжатия H.264".into()))?;
            let mut a = vec!["-c:v", v];
            if v == "libx264" {
                a.extend(["-preset", "medium", "-crf", "20"]);
            }
            a.extend(["-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
            a.extend(["-c:a", "aac", "-b:a", "192k"]);
            Ok((v, a))
        }
        "webm" => {
            let v = pick(&["libsvtav1", "libaom-av1", "libvpx-vp9"]).ok_or_else(|| {
                VideoError::Codec("в этой сборке ffmpeg нет сжатия AV1 или VP9".into())
            })?;
            let mut a = vec!["-c:v", v];
            match v {
                "libsvtav1" => a.extend(["-preset", "8", "-crf", "32"]),
                "libaom-av1" => {
                    a.extend(["-cpu-used", "8", "-row-mt", "1", "-crf", "32", "-b:v", "0"])
                }
                _ => a.extend(["-row-mt", "1", "-crf", "32", "-b:v", "0"]),
            }
            a.extend(["-pix_fmt", "yuv420p"]);
            let audio = if has(list, "libopus") {
                "libopus"
            } else {
                "libvorbis"
            };
            a.extend(["-c:a", audio, "-b:a", "160k"]);
            Ok((v, a))
        }
        _ => Err(VideoError::Format(format!(
            "{}: сжатый ролик бывает только .mp4 или .webm",
            out.display()
        ))),
    }
}

/// Пережать `avi` в `out` (`.mp4` или `.webm`) программой `ffmpeg`. Исходный `.avi`
/// остаётся: удалять его — решение вызывающего.
pub fn compress(ffmpeg: &Path, avi: &Path, out: &Path) -> Result<Compressed, VideoError> {
    let list = encoders(ffmpeg);
    let (video_codec, args) = codec_args(out, &list)?;
    let result = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(avi)
        .args(&args)
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| VideoError::Io(format!("{}: {e}", ffmpeg.display())))?;
    if !result.status.success() {
        let text = String::from_utf8_lossy(&result.stderr);
        let last = text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(VideoError::Io(format!(
            "ffmpeg не сжал ролик ({}): {last}",
            result.status
        )));
    }
    let bytes = std::fs::metadata(out)
        .map_err(|e| VideoError::Io(format!("{}: {e}", out.display())))?
        .len();
    Ok(Compressed {
        path: out.to_path_buf(),
        video_codec,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Recorder;

    const LIST: &str = " V....D libx264  H.264\n V..... libsvtav1  SVT-AV1\n A....D aac  AAC\n";

    #[test]
    fn picks_codecs_by_extension() {
        assert!(wants_compression(Path::new("a/прогон.MP4")));
        assert!(wants_compression(Path::new("прогон.webm")));
        assert!(!wants_compression(Path::new("прогон.avi")));
        let (v, a) = codec_args(Path::new("x.mp4"), LIST).unwrap();
        assert_eq!(v, "libx264");
        assert!(a.windows(2).any(|w| w == ["-c:a", "aac"]));
        let (v, a) = codec_args(Path::new("x.webm"), LIST).unwrap();
        assert_eq!(v, "libsvtav1");
        assert!(
            a.windows(2).any(|w| w == ["-c:a", "libvorbis"]),
            "без opus — vorbis"
        );
        assert!(codec_args(Path::new("x.webm"), " A....D aac  AAC\n").is_err());
        assert!(codec_args(Path::new("x.mkv"), LIST).is_err());
    }

    /// С настоящим ffmpeg (если он есть на машине; SVT-AV1 не берёт кадры меньше 64×64): `.avi` → `.webm` с AV1, и движок
    /// сам открывает получившийся ролик.
    #[test]
    fn compresses_with_ffmpeg_when_present() {
        let Some(ffmpeg) = find_ffmpeg() else {
            eprintln!("ffmpeg не найден — проверка пропущена");
            return;
        };
        let dir = std::env::temp_dir().join(format!("reyvec-movie-c-{}", std::process::id()));
        let avi = dir.join("прогон.avi");
        let mut r = Recorder::start(&avi, 128, 96, 30, Some(48_000)).unwrap();
        for k in 0..30u32 {
            let rgba: Vec<u8> = (0..128 * 96)
                .flat_map(|i| [((i % 128) * 2) as u8, (k * 8) as u8, 128, 255])
                .collect();
            r.push(128, 96, rgba);
            r.push_audio(&vec![0.1; 1600 * 2]);
        }
        r.finish().unwrap();
        let list = encoders(&ffmpeg);
        if has(&list, "libsvtav1") || has(&list, "libaom-av1") {
            let out = dir.join("прогон.webm");
            let c = compress(&ffmpeg, &avi, &out).unwrap();
            assert!(c.bytes > 0);
            let mut v = crate::Video::open(&out).unwrap();
            assert_eq!((v.info().width, v.info().height), (128, 96));
            assert!(v.next_frame().unwrap().is_some());
        }
        if has(&list, "libx264") {
            let c = compress(&ffmpeg, &avi, &dir.join("прогон.mp4")).unwrap();
            assert!(c.bytes > 0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
