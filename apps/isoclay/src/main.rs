//! IsoClay — редактор SDF-моделей для ReyVec (этап С.1, `docs/roadmap/isoclay.md`,
//! решение `docs/decisions/0027-isoclay.md`). Модель — стопка правок на подставке:
//! слои слева, правка выбранного справа, камера мышью. Треугольные модели (`.glb`,
//! `.gltf`, `.fbx`, `.obj`, паки Unity) открываются, правятся целиком (размер, материалы,
//! упрощение) и сохраняются в `.glb` (С.9).

mod app;
mod brush;
mod colors;
mod fields;
mod grab;
mod handles;
mod import;
mod mesh;
mod mesh_ui;
mod model;
mod stand;
mod tools;
mod tools_ui;
mod ui;
mod view;
mod wire;
mod work;

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
IsoClay — редактор моделей ReyVec

isoclay [файл] [параметры]

Открывает .rshape, .glb, .gltf, .fbx, .obj и паки Unity .unitypackage.

  --gpu <номер или имя>   какую видеокарту взять
  --no-vsync              без вертикальной синхронизации
  --validation            слои валидации Vulkan (нужен Vulkan SDK)
  --seconds <с>           закрыть через столько секунд (проверки)
  --wire                  сразу показать сетку треугольной модели
  --play <имя>            сразу играть анимацию треугольной модели
  --snapshot <файл.png>   снимок окна и выход (проверки)
  --snapshot-after <с>    когда делать снимок (по умолчанию 4)
  --version               версия
  --help                  эта справка

Мышь в окне просмотра: левая кнопка — вращать, правая или средняя — сдвигать,
колесо — ближе и дальше. Ctrl+S — сохранить, Ctrl+Z / Ctrl+Y — отменить и повторить,
F — вписать модель, стрелки — соседний слой (с Alt — переставить), H — спрятать слой, Delete — удалить слой; G, R, S — вести
слой мышью (сдвиг, поворот, размер), щелчок — готово, Esc — отмена.
Треугольная модель: W — сетка линиями, пробел — пауза анимации, Ctrl+S — сохранить.";

#[derive(Debug, Default, PartialEq)]
struct Args {
    model: Option<PathBuf>,
    gpu: Option<String>,
    no_vsync: bool,
    validation: bool,
    seconds: Option<f64>,
    wire: bool,
    play: Option<String>,
    snapshot: Option<PathBuf>,
    snapshot_after: Option<f64>,
    version: bool,
    help: bool,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.into_iter();
    let number = |name: &str, v: Option<String>| -> Result<f64, String> {
        v.ok_or_else(|| format!("после {name} нужно число"))?
            .parse()
            .map_err(|_| format!("после {name} нужно число"))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--gpu" => out.gpu = Some(it.next().ok_or("после --gpu нужен номер или имя")?),
            "--no-vsync" => out.no_vsync = true,
            "--wire" => out.wire = true,
            "--play" => out.play = Some(it.next().ok_or("после --play нужно имя анимации")?),
            "--validation" => out.validation = true,
            "--seconds" => out.seconds = Some(number("--seconds", it.next())?),
            "--snapshot" => {
                out.snapshot = Some(PathBuf::from(
                    it.next().ok_or("после --snapshot нужен файл")?,
                ))
            }
            "--snapshot-after" => out.snapshot_after = Some(number("--snapshot-after", it.next())?),
            "--version" => out.version = true,
            "--help" | "-h" => out.help = true,
            s if s.starts_with("--") => return Err(format!("неизвестный параметр {s}")),
            _ if out.model.is_none() => out.model = Some(PathBuf::from(a)),
            _ => return Err(format!("лишний файл {a}")),
        }
    }
    Ok(out)
}

/// Папки с моделями для «Открыть»: `scenes/3d/models` рядом с рабочей папкой и у
/// открытой модели.
fn model_roots(model: Option<&std::path::Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dir) = std::env::current_dir() {
        let here = dir.join("scenes").join("3d").join("models");
        if here.is_dir() {
            out.push(here);
        }
    }
    // Сюда складывает модели из Unreal `tools\unreal.bat` (С.9д).
    if let Ok(dir) = std::env::current_dir() {
        let unreal = dir.join("dist").join("unreal");
        if unreal.is_dir() {
            out.push(unreal);
        }
    }
    if let Some(m) = model {
        let mut dir = m.parent();
        while let Some(d) = dir {
            if d.file_name().is_some_and(|n| n == "models") {
                out.push(d.to_path_buf());
                break;
            }
            dir = d.parent();
        }
    }
    out.dedup();
    out
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Ошибка: {e}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("IsoClay ({})", reyvec_app::engine_title());
        return ExitCode::SUCCESS;
    }
    let log = reyvec_app::init_logging_to("isoclay.log");
    tracing::info!("IsoClay ({}) запущен", reyvec_app::engine_title());
    if let Some(path) = &log.path {
        tracing::info!("Лог пишется в {}", path.display());
    }
    let model = args.model.map(|p| std::path::absolute(&p).unwrap_or(p));
    // В отладочной сборке валидация включена всегда: так ошибки ловятся сразу.
    let validation = args.validation || cfg!(debug_assertions);
    let config = app::Config {
        gpu: reyvec_app::GpuOptions {
            validation,
            gpu: args.gpu,
        },
        vsync: !args.no_vsync,
        roots: model_roots(model.as_deref()),
        model,
        wire: args.wire,
        play: args.play,
        max_seconds: args.seconds,
        snapshot: args.snapshot.map(|p| std::path::absolute(&p).unwrap_or(p)),
        snapshot_after: args.snapshot_after.unwrap_or(4.0),
    };
    let result = app::run(config);
    let errors = reyvec_app::validation_error_count();
    match result {
        Ok(()) => {
            if errors > 0 {
                tracing::error!("Слои валидации нашли ошибок: {errors}. Пришлите isoclay.log");
                return ExitCode::FAILURE;
            }
            if validation {
                tracing::info!("Ошибок валидации Vulkan: 0");
            }
            tracing::info!("IsoClay закрыт");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("IsoClay не запустился: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Args, String> {
        parse_args(s.split_whitespace().map(String::from))
    }

    #[test]
    fn flags_and_model() {
        let a =
            parse("модель.rshape --no-vsync --gpu 1 --snapshot a.png --snapshot-after 2").unwrap();
        assert_eq!(a.model, Some(PathBuf::from("модель.rshape")));
        assert!(a.no_vsync);
        assert_eq!(a.gpu.as_deref(), Some("1"));
        assert_eq!(a.snapshot, Some(PathBuf::from("a.png")));
        assert_eq!(a.snapshot_after, Some(2.0));
        assert!(parse("--seconds").is_err());
        assert!(parse("--что-то").is_err());
        assert!(parse("a.rshape b.rshape").is_err());
        assert_eq!(parse("").unwrap(), Args::default());
    }
}
