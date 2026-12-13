//! dlg-build: собрать пакет из слоёв.
//!
//! `dlg-build <папка content> [выходной файл] [--watch]` — порядок слоёв берётся из
//! `content/layers.ron`. С `--watch` следит за файлами и пересобирает пакет при
//! каждом изменении (игра или консоль подхватывают его горячей подменой).

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let watch = all.iter().any(|a| a == "--watch");
    let args: Vec<String> = all.into_iter().filter(|a| a != "--watch").collect();
    let content = PathBuf::from(
        args.first()
            .map_or("engine-content/dialog/ru", String::as_str),
    );
    let out = PathBuf::from(args.get(1).map_or("game.dlgpack", String::as_str));
    if !watch {
        return build_once(&content, &out);
    }
    let mut last = None;
    loop {
        let stamp = newest(&content);
        if stamp != last {
            last = stamp;
            println!("— сборка —");
            let _ = build_once(&content, &out);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Самое позднее время изменения файлов содержимого.
fn newest(dir: &std::path::Path) -> Option<std::time::SystemTime> {
    let mut best = None;
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        let t = if p.is_dir() {
            newest(&p)
        } else {
            e.metadata().ok().and_then(|m| m.modified().ok())
        };
        if t > best {
            best = t;
        }
    }
    best
}

fn build_once(content: &std::path::Path, out: &std::path::Path) -> ExitCode {
    let (content, out) = (content.to_path_buf(), out.to_path_buf());
    let dirs = match dlg_build::layer_dirs(&content) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("ошибка: {e}");
            return ExitCode::FAILURE;
        }
    };
    let b = dlg_build::build_from_dirs(&dirs);
    print!("{}", b.report.print());
    if !b.report.errors.is_empty() {
        eprintln!("сборка не удалась: ошибок {}", b.report.errors.len());
        return ExitCode::FAILURE;
    }
    let bytes = dlg_build::encode(&b.pack);
    if let Err(e) = std::fs::write(&out, &bytes) {
        eprintln!("ошибка записи {}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    println!("пакет записан: {} ({} байт)", out.display(), bytes.len());
    ExitCode::SUCCESS
}
