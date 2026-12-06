//! Резервные копии проекта (К.5б, `docs/editor-growth.md`).
//!
//! При первом запуске за день редактор копирует папки проекта (`scenes`, `assets`,
//! `data`, `story`, `ui`) и `project.ron` в `.backups/<дата>/`. Файл, который не менялся
//! с прошлой копии (тот же размер и время записи), не копируется заново, а ставится
//! жёсткой ссылкой на прошлую копию — места почти не занимает, а каждая копия полная.
//! Хранятся копии последних 14 дней. «Файл → Резервные копии…» возвращает проект к дню:
//! сначала нынешний вид тоже кладётся в копию, потом файлы дня пишутся поверх.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Папки и файлы проекта, которые копируются.
const PARTS: [&str; 6] = ["scenes", "assets", "data", "story", "ui", "project.ron"];
/// Сколько дней хранить.
const KEEP: usize = 14;
/// Папка копий в проекте.
pub(crate) const DIR: &str = ".backups";

/// Сегодняшняя дата `ГГГГ-ММ-ДД` (по UTC: копия «за день» не зависит от пояса).
pub(crate) fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    date_of_days((secs / 86_400) as i64)
}

/// Дни от 1970-01-01 → `ГГГГ-ММ-ДД` (алгоритм Хиннанта).
fn date_of_days(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Одна копия: имя папки (дата) и путь.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Copy {
    pub name: String,
    pub path: PathBuf,
}

/// Копии проекта, новые первыми.
pub(crate) fn list(project: &Path) -> Vec<Copy> {
    let Ok(rd) = std::fs::read_dir(project.join(DIR)) else {
        return Vec::new();
    };
    let mut out: Vec<Copy> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| Copy {
            name: e.file_name().to_string_lossy().into_owned(),
            path: e.path(),
        })
        .filter(|c| c.name.as_bytes().first().is_some_and(u8::is_ascii_digit))
        .collect();
    out.sort_by(|a, b| b.name.cmp(&a.name));
    out
}

/// Файлы проекта, которые идут в копию: (путь от проекта, полный путь).
fn project_files(project: &Path) -> Vec<(PathBuf, PathBuf)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                if depth < 16 {
                    walk(root, &p, out, depth + 1);
                }
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push((rel.to_path_buf(), p));
            }
        }
    }
    let mut out = Vec::new();
    for part in PARTS {
        let p = project.join(part);
        if p.is_dir() {
            walk(project, &p, &mut out, 0);
        } else if p.is_file() {
            out.push((PathBuf::from(part), p));
        }
    }
    out.sort();
    out
}

/// Тот же файл: размер и время записи совпадают.
fn same(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok().is_some() && a.modified().ok() == b.modified().ok()
}

/// Скопировать проект в `.backups/<name>/`. Неизменённое с копии `prev` — жёсткой ссылкой.
/// Ответ — сколько файлов.
fn make(project: &Path, name: &str, prev: Option<&Path>) -> Result<usize, String> {
    let to = project.join(DIR).join(name);
    let tmp = project.join(DIR).join(format!(".{name}.tmp"));
    let _ = std::fs::remove_dir_all(&tmp);
    let files = project_files(project);
    for (rel, from) in &files {
        let dst = tmp.join(rel);
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let old = prev.map(|p| p.join(rel)).filter(|o| same(o, from));
        let linked = old.is_some_and(|o| std::fs::hard_link(o, &dst).is_ok());
        if !linked {
            // `fs::copy` переносит и время записи — по нему следующая копия узнает файл.
            std::fs::copy(from, &dst).map_err(|e| format!("{}: {e}", rel.display()))?;
            if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
                let _ = std::fs::File::options()
                    .write(true)
                    .open(&dst)
                    .and_then(|f| f.set_modified(t));
            }
        }
    }
    // Копия появляется целиком или никак: недоделанная не выглядит готовой.
    std::fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
    Ok(files.len())
}

/// Старые копии сверх [`KEEP`] — удалить.
fn prune(project: &Path) {
    for old in list(project).into_iter().skip(KEEP) {
        let _ = std::fs::remove_dir_all(old.path);
    }
}

/// Копия за сегодня, если её ещё нет. Ответ — строка для консоли, если копия сделана.
pub(crate) fn daily(project: &Path) -> Result<Option<String>, String> {
    daily_as(project, &today())
}

fn daily_as(project: &Path, day: &str) -> Result<Option<String>, String> {
    if project.join(DIR).join(day).is_dir() {
        return Ok(None);
    }
    std::fs::create_dir_all(project.join(DIR)).map_err(|e| e.to_string())?;
    let prev = list(project).into_iter().next().map(|c| c.path);
    let n = make(project, day, prev.as_deref())?;
    prune(project);
    Ok(Some(format!(
        "Резервная копия проекта за {day}: {n} файлов (.backups, «Файл → Резервные копии…»)"
    )))
}

/// Копия за сегодня — в своём потоке, окно не ждёт. Строку для консоли кладёт в `out`.
pub(crate) fn daily_in_background(project: PathBuf) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let run = move || {
        let line = match daily(&project) {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(e) => format!("Резервная копия проекта не сделана: {e}"),
        };
        tracing::info!("{line}");
        let _ = tx.send(line);
    };
    let _ = std::thread::Builder::new().name("backup".into()).spawn(run);
    rx
}

/// Копия нынешнего вида проекта «<дата>-до-<время>» — перед большой правкой (возврат к
/// копии, переименование файлов под новые окончания). Ответ — имя копии.
pub(crate) fn snapshot(project: &Path) -> Result<String, String> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let before = format!(
        "{}-до-{:02}{:02}{:02}",
        today(),
        secs / 3600 % 24,
        secs / 60 % 60,
        secs % 60
    );
    std::fs::create_dir_all(project.join(DIR)).map_err(|e| e.to_string())?;
    let prev = list(project).into_iter().next().map(|c| c.path);
    make(project, &before, prev.as_deref())?;
    Ok(before)
}

/// Вернуть проект к копии `day`: нынешний вид — в копию «<дата>-до-<время>», потом файлы
/// копии поверх. Файлы, которых в копии нет, остаются. Ответ — строка для консоли.
pub(crate) fn restore(project: &Path, day: &Path) -> Result<String, String> {
    let name = day
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !day.is_dir() || !day.starts_with(project.join(DIR)) {
        return Err(format!("нет копии «{name}»"));
    }
    let before = snapshot(project)?;
    let mut n = 0;
    for (rel, from) in project_files(day) {
        let to = project.join(&rel);
        if same(&from, &to) {
            continue;
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let bytes = std::fs::read(&from).map_err(|e| format!("{}: {e}", rel.display()))?;
        super::disk::write(&to, bytes).map_err(|e| format!("{}: {e}", rel.display()))?;
        n += 1;
    }
    prune(project);
    Ok(format!(
        "Проект возвращён к копии {name}: файлов вернулось {n}. Прежний вид — в копии {before}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-backup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("assets/art")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("project.ron"), "(name: \"Игра\")").unwrap();
        std::fs::write(dir.join("scenes/a.ron"), "(nodes: [])").unwrap();
        std::fs::write(dir.join("assets/art/big.png"), vec![7u8; 4096]).unwrap();
        std::fs::write(dir.join("target/junk"), "не проект").unwrap();
        dir
    }

    #[test]
    fn dates_from_days() {
        assert_eq!(date_of_days(0), "1970-01-01");
        assert_eq!(date_of_days(20_427), "2025-12-05");
        assert_eq!(date_of_days(11_016), "2000-02-29");
        assert_eq!(today().len(), 10);
    }

    /// Копия за день — одна; только папки проекта; неизменённое — тот же файл.
    #[test]
    fn daily_copy_once_and_only_project() {
        let dir = project("daily");
        let line = daily_as(&dir, "2026-12-01").unwrap();
        assert!(line.is_some_and(|l| l.contains("3 файлов")));
        assert!(
            daily_as(&dir, "2026-12-01").unwrap().is_none(),
            "второй раз за день"
        );
        let first = dir.join(".backups/2026-12-01");
        assert!(first.join("scenes/a.ron").is_file());
        assert!(first.join("project.ron").is_file());
        assert!(!first.join("target").exists(), "чужие папки не копируются");
        // Назавтра: сцена поменялась, картинка нет.
        std::fs::write(dir.join("scenes/a.ron"), "(nodes: [(name: \"ящик\")])").unwrap();
        daily_as(&dir, "2026-12-02").unwrap();
        let second = dir.join(".backups/2026-12-02");
        assert_eq!(
            std::fs::read_to_string(second.join("scenes/a.ron")).unwrap(),
            "(nodes: [(name: \"ящик\")])"
        );
        assert_eq!(
            std::fs::read_to_string(first.join("scenes/a.ron")).unwrap(),
            "(nodes: [])",
            "прошлая копия не меняется"
        );
        assert_eq!(
            std::fs::read(second.join("assets/art/big.png"))
                .unwrap()
                .len(),
            4096
        );
        assert_eq!(
            list(&dir)
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["2026-12-02", "2026-12-01"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_two_weeks() {
        let dir = project("prune");
        for d in 1..=16 {
            daily_as(&dir, &format!("2026-11-{d:02}")).unwrap();
        }
        let names: Vec<String> = list(&dir).into_iter().map(|c| c.name).collect();
        assert_eq!(names.len(), KEEP);
        assert_eq!(names.last().map(String::as_str), Some("2026-11-03"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Возврат к копии: файлы дня на месте, нынешний вид сохранён копией «до».
    #[test]
    fn restore_brings_day_back_and_keeps_now() {
        let dir = project("restore");
        daily_as(&dir, "2026-12-01").unwrap();
        std::fs::write(dir.join("scenes/a.ron"), "(nodes: [(name: \"новое\")])").unwrap();
        std::fs::write(dir.join("scenes/b.ron"), "(nodes: [])").unwrap();
        let line = restore(&dir, &dir.join(".backups/2026-12-01")).unwrap();
        assert!(line.contains("вернулось 1"), "{line}");
        assert_eq!(
            std::fs::read_to_string(dir.join("scenes/a.ron")).unwrap(),
            "(nodes: [])"
        );
        assert!(dir.join("scenes/b.ron").is_file(), "новые файлы остаются");
        let before = list(&dir)
            .into_iter()
            .find(|c| c.name.contains("-до-"))
            .expect("копия «до»");
        assert_eq!(
            std::fs::read_to_string(before.path.join("scenes/a.ron")).unwrap(),
            "(nodes: [(name: \"новое\")])"
        );
        assert!(restore(&dir, &dir.join("scenes")).is_err(), "только копии");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
