//! «Игра» (Пр.6): запуск всей игры проекта отдельным окном — `reyvec-sandbox` рядом с
//! редактором. С главного меню (`--project`) или сразу с открытой сцены (`--no-menu`).
//! Игра в окне сцены («Играть») остаётся как была.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::ext;

/// Что открыто в «Мире»: с этого игра и начнётся.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Open {
    /// Сцена 2D (`.rscene`).
    Sheet(PathBuf),
    /// Уровень 3D: объём (`.rspace`) или уровень (`.rlevel`).
    Volume(PathBuf),
}

/// Имя программы игры.
fn exe_name() -> String {
    format!("reyvec-sandbox{}", std::env::consts::EXE_SUFFIX)
}

/// Программа игры: рядом с редактором (`dist` у Романа, `target/<профиль>` при сборке).
pub(crate) fn game_exe() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(exe_name());
    exe.is_file().then_some(exe)
}

/// Флаги запуска игры проекта `project`; `open` — сразу с этой сцены, без меню.
pub(crate) fn args(project: &Path, open: Option<&Open>) -> Vec<OsString> {
    let mut out: Vec<OsString> = vec!["--project".into(), project.into()];
    match open {
        None => {}
        Some(Open::Sheet(p)) => out.extend(["--scene-file".into(), p.into()]),
        Some(Open::Volume(p)) => {
            let level = p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext::LEVEL));
            let flag = if level {
                "--world-file"
            } else {
                "--space-file"
            };
            out.extend([flag.into(), p.into()]);
        }
    }
    if open.is_some() {
        out.push("--no-menu".into());
    }
    out
}

/// Запустить игру отдельным процессом. Ответ — строка для «Консоли».
pub(crate) fn start(project: &Path, open: Option<&Open>) -> Result<String, String> {
    let exe = game_exe().ok_or_else(|| {
        format!(
            "Игра не запущена: рядом с редактором нет {} (собери её: update.bat)",
            exe_name()
        )
    })?;
    std::process::Command::new(&exe)
        .args(args(project, open))
        .current_dir(project)
        .spawn()
        .map_err(|e| format!("Игра не запущена: {e}"))?;
    Ok(match open {
        None => "Игра запущена отдельным окном, с главного меню".into(),
        Some(Open::Sheet(p) | Open::Volume(p)) => format!(
            "Игра запущена отдельным окном, со сцены «{}»",
            p.file_name().unwrap_or_default().to_string_lossy()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: Vec<OsString>) -> Vec<String> {
        v.into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }

    /// С меню — только папка проекта; со сцены — её файл своим флагом и без меню.
    #[test]
    fn game_flags_for_menu_and_open_scene() {
        let p = Path::new("игра");
        assert_eq!(strings(args(p, None)), ["--project", "игра"]);
        let sheet = Open::Sheet("игра/scenes/room.rscene".into());
        assert_eq!(
            strings(args(p, Some(&sheet))),
            [
                "--project",
                "игра",
                "--scene-file",
                "игра/scenes/room.rscene",
                "--no-menu"
            ]
        );
        let space = Open::Volume("игра/scenes/hall.rspace".into());
        assert_eq!(strings(args(p, Some(&space)))[2], "--space-file");
        let level = Open::Volume("игра/scenes/worlds/city.rlevel".into());
        assert_eq!(strings(args(p, Some(&level)))[2], "--world-file");
    }
}
