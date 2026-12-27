//! Редактор ReyVec: окно на весь экран без рамки системы, живая сцена движка посередине,
//! панели инструментов вокруг (Р.1 — каркас).
//!
//! Флаги:
//! - `--project <папка>`: какой проект открыть (по умолчанию последний открытый, а без
//!   него — пример движка рядом со сборкой); без флагов при запуске видно окно «Проекты»;
//! - `--scene-file <файл.ron>`: какую сцену открыть (по умолчанию первую сцену проекта);
//! - `--shape <файл.shape.ron>`: сразу открыть модель во «Формах» (для проверок);
//! - `--assets`: сразу открыть «Ассеты» с проводником файлов (для проверок);
//! - `--tour`: по очереди открывать все вкладки редактора, по 0,5 с на каждую (проверка,
//!   что замершая и вернувшаяся сцена рисуется без ошибок);
//! - `--window-frame`: обычная рамка окна Windows вместо своей верхней полосы;
//! - `--gpu <номер или часть названия>`: выбрать видеокарту;
//! - `--no-vsync`: без вертикальной синхронизации;
//! - `--fast`: ровный шаг 60 без vsync (Бп.4): «Симуляция» и сценарий идут по кадрам,
//!   так быстро, как рисует видеокарта;
//! - `--validation`: слои валидации Vulkan;
//! - `--seconds <S>`, `--frames <N>`: закрыть окно через S секунд или N кадров;
//! - `--snapshot <файл.png>`: снять окно редактора в файл и закрыть
//!   (`--snapshot-after <S>`: через сколько секунд, по умолчанию 3);
//! - `--scenario <файл>`: выполнить шаги из файла (`editor/scenario.rs`) на временной копии
//!   проекта и закрыться; снимки, осмотры и `result.json` — в папке `--out <папка>`;
//! - `--version`, `--help`.

mod editor;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const GIT_COMMIT: &str = env!("REYVEC_GIT_COMMIT");

const HELP: &str = "\
Редактор ReyVec

Запуск: reyvec-editor [флаги]

  --project <папка>      какой проект открыть (по умолчанию последний)
  --scene-file <файл>      какую сцену открыть (по умолчанию первую сцену проекта)
  --shape <файл>         сразу открыть модель во «Формах»
  --assets               сразу открыть «Ассеты» (проводник файлов проекта)
  --tour                 по очереди открывать все вкладки (для проверок)
  --window-frame         обычная рамка окна Windows вместо своей верхней полосы
  --gpu <номер|имя>      выбрать видеокарту, например --gpu radeon
  --no-vsync             без вертикальной синхронизации
  --fast                 ровный шаг 60 без vsync: «Симуляция» и сценарий идут по кадрам,
                         так быстро, как рисует видеокарта
  --validation           слои валидации Vulkan (нужен Vulkan SDK)
  --seconds <S>          закрыть окно через S секунд
  --frames <N>           закрыть окно после N кадров
  --snapshot <файл.png>  снять окно редактора в файл и закрыть
  --snapshot-after <S>   для --snapshot: через сколько секунд снимать (по умолчанию 3)
  --scenario <файл>      выполнить шаги из файла на копии проекта (нужен --project) и закрыть
  --out <папка>          для --scenario: куда сложить снимки и result.json
  --version, -V          версия
  --help, -h             эта справка

В окне: F5 — играть или остановить, Esc во время игры — остановить,
колесо над сценой — приблизить, перетаскивание сцены — сдвинуть камеру.";

#[derive(Debug, Default, PartialEq)]
struct Args {
    help: bool,
    version: bool,
    window_frame: bool,
    no_vsync: bool,
    fast: bool,
    validation: bool,
    gpu: Option<String>,
    scene_file: Option<String>,
    project: Option<String>,
    shape: Option<String>,
    assets: bool,
    tour: bool,
    seconds: Option<f64>,
    frames: Option<u64>,
    snapshot: Option<String>,
    snapshot_after: Option<f64>,
    scenario: Option<String>,
    out: Option<String>,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.into_iter();
    let seconds = |flag: &str, n: Option<String>| -> Result<f64, String> {
        let n = n.ok_or(format!("после {flag} нужно число"))?;
        n.parse()
            .ok()
            .filter(|s: &f64| s.is_finite() && *s >= 0.0)
            .ok_or_else(|| format!("{flag}: «{n}» не число"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--version" | "-V" => out.version = true,
            "--window-frame" => out.window_frame = true,
            "--no-vsync" => out.no_vsync = true,
            "--fast" => out.fast = true,
            "--validation" => out.validation = true,
            "--assets" => out.assets = true,
            "--tour" => out.tour = true,
            "--project" => {
                out.project = Some(it.next().ok_or("после --project нужна папка проекта")?);
            }
            "--gpu" => out.gpu = Some(it.next().ok_or("после --gpu нужен номер или название")?),
            "--scene-file" => {
                out.scene_file = Some(
                    it.next()
                        .ok_or("после --scene-file нужен путь к файлу сцены .rscene")?,
                );
            }
            "--shape" => {
                out.shape = Some(
                    it.next()
                        .ok_or("после --shape нужен файл модели .rshape или сцены 3D .rspace")?,
                );
            }
            "--seconds" => out.seconds = Some(seconds("--seconds", it.next())?),
            "--snapshot-after" => {
                out.snapshot_after = Some(seconds("--snapshot-after", it.next())?);
            }
            "--frames" => {
                let n = it.next().ok_or("после --frames нужно число")?;
                out.frames = Some(n.parse().map_err(|_| format!("--frames: «{n}» не число"))?);
            }
            "--snapshot" => {
                out.snapshot = Some(it.next().ok_or("после --snapshot нужно имя файла")?);
            }
            "--scenario" => {
                out.scenario = Some(it.next().ok_or("после --scenario нужен файл сценария")?);
            }
            "--out" => out.out = Some(it.next().ok_or("после --out нужна папка")?),
            other => return Err(format!("неизвестный флаг «{other}». Справка: --help")),
        }
    }
    if out.scenario.is_some() {
        if out.project.is_none() || out.out.is_none() {
            return Err("для --scenario нужны --project и --out".into());
        }
        // Эти файлы открылись бы мимо копии проекта, и сценарий правил бы настоящие.
        if out.scene_file.is_some() || out.shape.is_some() {
            return Err("--scenario не дружит с --scene-file и --shape: открой их шагами".into());
        }
    }
    Ok(out)
}

/// Временная копия проекта для сценария; убирается за собой.
struct ProjectCopy(PathBuf);

impl ProjectCopy {
    fn new(project: &Path) -> std::io::Result<Self> {
        let name = format!("reyvec-scenario-{}", std::process::id());
        let copy = Self(std::env::temp_dir().join(name));
        editor::scenario::copy_project(project, &copy.0)?;
        Ok(copy)
    }
}

impl Drop for ProjectCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!("Копия проекта «{}» не убрана: {e}", self.0.display());
        }
    }
}

/// Папка проекта: в ней `scenes` и `assets`. Рядом с `dist` (где лежит собранный
/// редактор) или там, где проект собирали.
fn project_dir() -> Option<PathBuf> {
    let near_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()));
    let built_here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    near_exe
        .into_iter()
        .chain([built_here])
        .find(|p| p.join("scenes").is_dir())
        .map(|p| std::path::absolute(&p).unwrap_or(p))
}

/// Флаги, с которыми перезапустить редактор на другом проекте.
struct Relaunch {
    window_frame: bool,
    no_vsync: bool,
    validation: bool,
    gpu: Option<String>,
}

impl Relaunch {
    fn args(&self, project: &Path) -> Vec<std::ffi::OsString> {
        let mut out: Vec<std::ffi::OsString> = vec!["--project".into(), project.into()];
        for (on, flag) in [
            (self.window_frame, "--window-frame"),
            (self.no_vsync, "--no-vsync"),
            (self.validation, "--validation"),
        ] {
            if on {
                out.push(flag.into());
            }
        }
        if let Some(g) = &self.gpu {
            out.push("--gpu".into());
            out.push(g.into());
        }
        out
    }

    /// Запустить редактор заново на проекте `project` (этот процесс сейчас закончится).
    fn spawn(&self, project: &Path) {
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(self.args(project))
                .spawn()
        });
        match started {
            Ok(_) => tracing::info!("Редактор перезапущен на «{}»", project.display()),
            Err(e) => tracing::error!("Не перезапустить редактор: {e}"),
        }
    }
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Ошибка: {e}");
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!(
            "Редактор {} (коммит {GIT_COMMIT})",
            reyvec_app::engine_title()
        );
        return ExitCode::SUCCESS;
    }
    let log = reyvec_app::init_logging_to("reyvec-editor.log");
    tracing::info!(
        "Редактор {} запущен, коммит {GIT_COMMIT}",
        reyvec_app::engine_title()
    );
    if let Some(path) = &log.path {
        tracing::info!("Лог пишется в {}", path.display());
    }
    editor::journal::install();
    // Проект: из --project, иначе последний открытый, иначе пример движка рядом со сборкой.
    let recent_path = editor::project::recent_path();
    let mut recent = editor::project::Recent::load(&recent_path);
    let project = match &args.project {
        Some(p) => {
            let p = std::path::absolute(p).unwrap_or_else(|_| PathBuf::from(p));
            if !editor::project::is_project(&p) {
                tracing::error!(
                    "В «{}» нет проекта ReyVec: нужна папка scenes или файл project.ron",
                    p.display()
                );
                return ExitCode::FAILURE;
            }
            Some(p)
        }
        None if args.scene_file.is_none() => {
            recent.last().map(Path::to_path_buf).or_else(project_dir)
        }
        None => project_dir(),
    };
    let copy = match (&args.scenario, &project) {
        (Some(_), Some(dir)) => match ProjectCopy::new(dir) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::error!("Не скопировать проект для сценария: {e}");
                return ExitCode::FAILURE;
            }
        },
        _ => None,
    };
    let project = copy.as_ref().map(|c| c.0.clone()).or(project);
    // Окно «Проекты» — при обычном запуске, не в проверках и не с явным проектом.
    let start_screen = args.project.is_none()
        && args.scene_file.is_none()
        && args.shape.is_none()
        && !args.assets
        && args.snapshot.is_none()
        && args.seconds.is_none()
        && args.frames.is_none()
        && !recent.skip_start;
    if let (Some(dir), None) = (&project, &copy) {
        recent.touch(dir);
        recent.save(&recent_path);
    }
    let project_name = project.as_deref().map(|d| editor::project::read(d).name);
    // Уровень, на котором остановились в прошлый раз (2D или 3D), если файл ещё есть.
    let mut level_3d = None;
    let mut last_level = match (&args.scene_file, &args.shape, &project) {
        (None, None, Some(dir)) => recent.level(dir),
        (Some(p), _, _) => Some(PathBuf::from(p)),
        _ => None,
    };
    if let Some(p) = &last_level
        && editor::files::level_kind(p) == Some(true)
    {
        // Сцена 3D открывается во «Мире» поверх ничего: сцена 2D проекта ждёт за ней.
        level_3d = Some(std::path::absolute(p).unwrap_or_else(|_| p.clone()));
        last_level = None;
    }
    // Первая сцена проекта — сцена 3D (заготовка «3D-приключение», Жн.22): она во «Мире».
    if level_3d.is_none()
        && last_level.is_none()
        && args.shape.is_none()
        && let Some(dir) = &project
        && let Some(p) = editor::project::first_scene(dir)
        && editor::files::level_kind(&p) == Some(true)
    {
        level_3d = Some(p);
    }
    let scene_file = match (last_level, &project) {
        (Some(p), _) => Some(p),
        (None, Some(dir)) => {
            editor::project::first_scene(dir).filter(|p| editor::files::level_kind(p) != Some(true))
        }
        (None, None) => {
            tracing::warn!("Папка проекта не найдена, открываю встроенный пример сцены");
            None
        }
    };
    if let Some(p) = &scene_file
        && !p.is_file()
    {
        tracing::error!("Нет файла сцены «{}»", p.display());
        return ExitCode::FAILURE;
    }
    // В отладочной сборке валидация включена всегда: так ошибки ловятся сразу.
    let validation = args.validation || cfg!(debug_assertions);
    let config = editor::EditorConfig {
        title: match &project_name {
            Some(name) => format!("{name} — {} — редактор", reyvec_app::engine_title()),
            None => format!("{} — редактор", reyvec_app::engine_title()),
        },
        gpu: reyvec_app::GpuOptions {
            validation,
            gpu: args.gpu.clone(),
        },
        vsync: !args.no_vsync && !args.fast,
        frameless: !args.window_frame,
        scene_file,
        shape: args
            .shape
            .map(|p| {
                let p = PathBuf::from(p);
                std::path::absolute(&p).unwrap_or(p)
            })
            .or(level_3d),
        assets: args.assets,
        tour: args.tour,
        project,
        start_screen,
        max_seconds: args.seconds,
        max_frames: args.frames,
        snapshot: args.snapshot.map(|p| {
            let p = PathBuf::from(p);
            std::path::absolute(&p).unwrap_or(p)
        }),
        snapshot_after: args.snapshot_after.unwrap_or(3.0),
        scenario: args.scenario.zip(args.out).map(|(file, out)| {
            let full = |p: String| std::path::absolute(&p).unwrap_or_else(|_| p.into());
            (full(file), full(out))
        }),
        fast: args.fast,
    };
    let relaunch = Relaunch {
        window_frame: args.window_frame,
        no_vsync: args.no_vsync,
        validation: args.validation,
        gpu: args.gpu.clone(),
    };
    let result = editor::run_editor(config);
    let errors = reyvec_app::validation_error_count();
    match result {
        Ok(exit) => {
            let summary = exit.summary;
            if let Some(dir) = exit.reopen {
                relaunch.spawn(&dir);
            }
            tracing::info!(
                "Редактор закрыт: {} кадров на «{}», в среднем {:.0} к/с",
                summary.frames,
                summary.adapter,
                summary.average_fps
            );
            if errors > 0 {
                tracing::error!(
                    "Слои валидации нашли ошибок: {errors}. Пришлите reyvec-editor.log"
                );
                return ExitCode::FAILURE;
            }
            if validation {
                tracing::info!("Ошибок валидации Vulkan: 0");
            }
            if exit.scenario_ok == Some(false) {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("Редактор не запустился: {e}");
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
    fn flags() {
        assert_eq!(parse("").unwrap(), Args::default());
        let a = parse("--window-frame --seconds 2.5 --snapshot a.png --snapshot-after 4").unwrap();
        assert!(a.window_frame);
        assert_eq!(a.seconds, Some(2.5));
        assert_eq!(a.snapshot.as_deref(), Some("a.png"));
        assert_eq!(a.snapshot_after, Some(4.0));
        assert!(parse("--seconds").is_err());
        assert!(parse("--seconds -1").is_err());
        assert!(parse("--frames x").is_err());
        assert!(parse("--что-то").is_err());
        assert!(parse("--project a --scenario b --out c").is_ok());
        assert!(parse("--scenario b --out c").is_err());
        assert!(parse("--project a --scenario b --out c --scene-file d").is_err());
    }

    #[test]
    fn relaunch_keeps_flags() {
        let r = Relaunch {
            window_frame: true,
            no_vsync: false,
            validation: false,
            gpu: Some("radeon".into()),
        };
        let a: Vec<String> = r
            .args(Path::new("D:/игры/Моя игра"))
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            a,
            [
                "--project",
                "D:/игры/Моя игра",
                "--window-frame",
                "--gpu",
                "radeon"
            ]
        );
        assert_eq!(parse("--project x").unwrap().project.as_deref(), Some("x"));
        assert!(parse("--project").is_err());
    }

    #[test]
    fn project_is_found() {
        let dir = project_dir().expect("папка проекта рядом со сборкой");
        assert!(dir.join("scenes/first-room.rscene").is_file());
    }
}
