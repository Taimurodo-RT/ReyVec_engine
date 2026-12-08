//! Проверка ролика без окна (Вд.1): `--video <файл>`. Открывает ролик AV1, распаковывает
//! все кадры и говорит, успевает ли этот процессор показывать его вживую. Кадр из середины
//! сохраняется в PNG рядом со снимками — по нему видно, что цвета верные.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use reyvec_app::FrameImage;
use reyvec_app::snapshot::{save_png, snapshot_dir};
use reyvec_app::video::{Container, Video};

pub fn run(path: &Path) -> ExitCode {
    match check(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            println!("Ошибка: {e}");
            ExitCode::FAILURE
        }
    }
}

fn check(path: &Path) -> Result<(), String> {
    let opened = Instant::now();
    let mut video = Video::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let open_ms = opened.elapsed().as_secs_f64() * 1000.0;
    let info = video.info().clone();
    let container = match info.container {
        Container::Webm => "WebM",
        Container::Mp4 => "MP4",
    };
    println!("Ролик {}", path.display());
    println!(
        "  {}×{}, {:.2} кадров в секунду, {:.2} с, кадров {}, ключевых {}, файл {container}, сжатие AV1",
        info.width, info.height, info.fps, info.duration, info.frames, info.keyframes
    );
    println!("  Открытие и оглавление: {open_ms:.1} мс");

    // Распаковка всех кадров подряд — главный замер.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let started = Instant::now();
    let mut frames = 0usize;
    let mut middle = None;
    let mut worst_ms = 0.0f64;
    let mut last = Instant::now();
    while let Some(p) = video.next_frame().map_err(|e| e.to_string())? {
        let ms = last.elapsed().as_secs_f64() * 1000.0;
        // Первый кадр ждёт разгона потоков: в худший не считаем.
        if frames > 0 {
            worst_ms = worst_ms.max(ms);
        }
        if middle.is_none() && p.time >= info.duration / 2.0 {
            middle = Some(p);
        }
        frames += 1;
        last = Instant::now();
    }
    let seconds = started.elapsed().as_secs_f64();
    let speed = frames as f64 / seconds.max(1e-9);
    println!(
        "  Распаковка процессором (потоков: {threads}): {frames} кадров за {seconds:.2} с — {speed:.1} кадров в секунду, \
         самый долгий кадр {worst_ms:.1} мс"
    );
    let need = info.fps.max(1.0);
    if speed >= need * 1.2 {
        println!(
            "  Итог: успевает показывать вживую (нужно {need:.0} кадров в секунду, запас ×{:.1}).",
            speed / need
        );
    } else if speed >= need {
        println!(
            "  Итог: успевает впритык (нужно {need:.0} кадров в секунду): в игре с нагрузкой может не хватить."
        );
    } else {
        println!(
            "  Итог: НЕ успевает вживую (нужно {need:.0} кадров в секунду, выходит {speed:.1}). Ролик меньше по размеру \
             или распаковка видеокартой (Вд.6) это исправят."
        );
    }

    // Перевод цвета процессором — эталон, на видеокарте он будет почти бесплатным (Вд.4).
    let Some(middle) = middle else {
        return Ok(());
    };
    let started = Instant::now();
    let rgba = middle.to_rgba();
    println!(
        "  Перевод цвета одного кадра процессором: {:.1} мс (позже это сделает видеокарта)",
        started.elapsed().as_secs_f64() * 1000.0
    );

    // Перемотка на середину: распаковка с ближайшего ключевого кадра.
    let started = Instant::now();
    video.seek(info.duration / 2.0).map_err(|e| e.to_string())?;
    let found = video.next_frame().map_err(|e| e.to_string())?;
    println!(
        "  Перемотка на {:.2} с: {:.1} мс, пришёл кадр {:.2} с",
        info.duration / 2.0,
        started.elapsed().as_secs_f64() * 1000.0,
        found.map_or(-1.0, |p| p.time)
    );

    let out = png_path(path);
    let image = FrameImage {
        width: middle.width,
        height: middle.height,
        rgba,
    };
    save_png(&out, &image).map_err(|e| e.to_string())?;
    println!("  Кадр {:.2} с сохранён: {}", middle.time, out.display());
    Ok(())
}

fn png_path(video: &Path) -> PathBuf {
    let stem = video
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ролик");
    snapshot_dir().join(format!("видео-{stem}.png"))
}
