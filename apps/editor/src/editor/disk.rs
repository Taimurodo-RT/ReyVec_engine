//! Служба файлов проекта (К.1, `docs/editor-growth.md`): единственное место, где
//! редактор пишет файлы проекта на диск.
//!
//! Запись идёт во временный файл рядом (`.<имя>.reyvec-tmp`) и потом подменяет старый.
//! Если в этот миг редактор упадёт или пропадёт свет, на диске останется либо старый
//! файл, либо новый целиком, но не половина. Если подменить не вышло (файл держит другая
//! программа), файл пишется прямо поверх, как раньше.
//!
//! Служба помнит, сколько раз редактор записал каждый файл ([`generation`]): вкладка,
//! которая держит текст файла, видит по этому числу, что его записала другая вкладка.
//!
//! Исключения, которые пишут сами (тест [`tests::nobody_writes_past_the_service`]):
//! журнал падений (должен работать, даже когда всё остальное сломано), миниатюры (кэш,
//! пересоздаётся сам) и конвертер (пишет большие новые файлы потоком).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// Сколько раз редактор записал файл (по пути).
static WRITES: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Mutex::default);

/// Временный файл рядом с `path`: с точкой в начале (проводник его не показывает) и
/// своим окончанием (загрузчики движка его не берут).
fn tmp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.reyvec-tmp"))
}

/// Ключ файла в таблице записей: путь как есть, а если файл уже есть — полный путь,
/// чтобы `a/../b.ron` и `b.ron` были одним файлом.
fn key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Записать файл целиком. Как `std::fs::write`, только не оставляет файл записанным
/// наполовину. Папку не создаёт (как и `std::fs::write`).
pub(crate) fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_with(path.as_ref(), contents.as_ref(), true)
}

/// Как [`write`], но без ожидания, пока диск подтвердит запись (`sync_all` на Windows —
/// десятки миллисекунд, кадр проседает). Для мелких служебных заметок, потеря которых
/// при выключении питания ничего не ломает: «откуда удалено» в корзине.
pub(crate) fn write_light(
    path: impl AsRef<Path>,
    contents: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    write_with(path.as_ref(), contents.as_ref(), false)
}

/// Как [`write`], но подтверждения диска ждёт не кадр, а поток рядом: правка мышью
/// (блок экрана, каждые доли секунды) не дёргает кадр на `sync_all` (Роман, 2026-12-06:
/// «при добавлении элементов кадры падают»). Файл подменяется целиком, как в [`write`];
/// без подтверждения он может пропасть, только если свет выключат в те миллисекунды, пока
/// поток ждёт диск.
pub(crate) fn write_soon(
    path: impl AsRef<Path>,
    contents: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    let path = path.as_ref();
    write_with(path, contents.as_ref(), false)?;
    let path = path.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("disk-sync".into())
        .spawn(move || {
            // Открыть на запись нужно для `sync_all` на Windows; файл не обрезается.
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                let _ = f.sync_all();
            }
        });
    Ok(())
}

/// Почему не записать файл на полку движка.
pub(crate) const SHELF_READ_ONLY: &str =
    "файл «Движка» только для чтения: скопируйте его в проект и меняйте копию";

fn write_with(path: &Path, contents: &[u8], sync: bool) -> std::io::Result<()> {
    // Полка движка (Дв.4) общая для всех проектов: редактор её не меняет.
    if super::project_files::in_shelf(path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            SHELF_READ_ONLY,
        ));
    }
    let tmp = tmp_path(path);
    let swapped = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents)?;
        if sync {
            f.sync_all()?;
        }
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if swapped.is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(path, contents)?;
    }
    if let Ok(mut w) = WRITES.lock() {
        *w.entry(key(path)).or_default() += 1;
    }
    super::journal::note(format!(
        "записан {}",
        path.file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    ));
    Ok(())
}

/// Сколько раз редактор записал этот файл с запуска. Вкладка запоминает число, когда
/// читает или пишет файл сама; выросло — файл записала другая вкладка.
#[allow(dead_code)] // К.1б: вкладки начнут сверяться по этому числу
pub(crate) fn generation(path: &Path) -> u64 {
    WRITES
        .lock()
        .ok()
        .and_then(|w| w.get(&key(path)).copied())
        .unwrap_or(0)
}

/// Отпечаток папки: файлы с нужным окончанием (с подпапками), их время изменения и
/// размер. Поменялся отпечаток — в папке что-то поменяли (записали, добавили, удалили).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fingerprint(Vec<(PathBuf, Option<std::time::SystemTime>, u64)>);

impl Fingerprint {
    /// Снять отпечаток папки `dir` по файлам с окончанием `ext` (без точки).
    pub(crate) fn of(dir: &Path, ext: &str) -> Self {
        fn walk(
            dir: &Path,
            ext: &str,
            depth: usize,
            out: &mut Vec<(PathBuf, Option<std::time::SystemTime>, u64)>,
        ) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                if p.is_dir() {
                    if depth < 6 {
                        walk(&p, ext, depth + 1, out);
                    }
                } else if p.extension().is_some_and(|e| {
                    // `ron` — любой текст игры: и прежнее `.ron`, и новые окончания.
                    e.eq_ignore_ascii_case(ext)
                        || (ext == "ron" && super::ext::is_game_ext(&e.to_string_lossy()))
                }) && let Ok(m) = e.metadata()
                {
                    out.push((p, m.modified().ok(), m.len()));
                }
            }
        }
        let mut list = Vec::new();
        walk(dir, ext, 0, &mut list);
        list.sort();
        Self(list)
    }
}

/// Следит за папкой: раз в секунду снимает отпечаток и говорит, поменялось ли что-то
/// с прошлого [`FolderWatch::reset`].
#[derive(Default)]
pub(crate) struct FolderWatch {
    at: Option<std::time::Instant>,
    seen: Fingerprint,
}

impl FolderWatch {
    /// Запомнить папку как есть сейчас (после чтения или своей записи).
    pub(crate) fn reset(&mut self, dir: &Path, ext: &str) {
        self.seen = Fingerprint::of(dir, ext);
    }

    /// Поменялось ли что-то в папке (не чаще раза в секунду). Изменение запоминается:
    /// второй раз о нём не скажут.
    pub(crate) fn poll(&mut self, dir: &Path, ext: &str) -> bool {
        if self
            .at
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1))
        {
            return false;
        }
        self.at = Some(std::time::Instant::now());
        let now = Fingerprint::of(dir, ext);
        if now == self.seen {
            return false;
        }
        self.seen = now;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-disk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_replaces_whole_file_and_leaves_no_temp() {
        let dir = temp_dir("write");
        let file = dir.join("room.ron");
        write(&file, "старый текст, длинный-длинный").unwrap();
        let before = generation(&file);
        write(&file, "новый").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "новый");
        assert_eq!(generation(&file), before + 1, "запись посчитана");
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["room.ron"], "временного файла не осталось");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_folder_is_an_error_like_std() {
        let dir = temp_dir("missing");
        let file = dir.join("нет").join("a.ron");
        assert!(write(&file, "x").is_err());
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_file_by_two_spellings_counts_once() {
        let dir = temp_dir("key");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("a.ron");
        write(&file, "1").unwrap();
        let n = generation(&file);
        write(dir.join("sub").join("..").join("a.ron"), "2").unwrap();
        assert_eq!(generation(&file), n + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_watch_sees_new_changed_and_removed_files() {
        let dir = temp_dir("folder");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        write(dir.join("a.ron"), "1").unwrap();
        let mut w = FolderWatch::default();
        w.reset(&dir, "ron");
        assert!(!w.poll(&dir, "ron"), "ничего не менялось");
        write(dir.join("sub").join("b.ron"), "2").unwrap();
        w.at = None;
        assert!(w.poll(&dir, "ron"), "новый файл в подпапке");
        w.at = None;
        assert!(!w.poll(&dir, "ron"), "о том же второй раз не говорят");
        write(dir.join("a.ron"), "длиннее").unwrap();
        w.at = None;
        assert!(w.poll(&dir, "ron"), "файл поменялся");
        std::fs::write(dir.join("c.txt"), "x").unwrap();
        w.at = None;
        assert!(!w.poll(&dir, "ron"), "чужие окончания не считаются");
        std::fs::remove_file(dir.join("a.ron")).unwrap();
        w.at = None;
        assert!(w.poll(&dir, "ron"), "файл удалили");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Файлы проекта пишет только служба. Исключения перечислены в описании модуля.
    #[test]
    fn nobody_writes_past_the_service() {
        const ALLOWED: &[&str] = &[
            "disk.rs",
            "journal.rs",
            "thumbs.rs",
            "convert.rs",
            // Занимает имя пустым файлом до конвертации.
            "explorer/convert_ui.rs",
        ];
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor");
        let mut bad = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let rel = p
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if !rel.ends_with(".rs") || ALLOWED.contains(&rel.as_str()) {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                // Тесты пишут свои временные файлы как хотят.
                let code = text
                    .find("#[cfg(test)]\nmod tests")
                    .map_or(text.as_str(), |i| &text[..i]);
                for (n, line) in code.lines().enumerate() {
                    if line.contains("fs::write(") || line.contains("File::create(") {
                        bad.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                    }
                }
            }
        }
        // `mouse_build.rs` — весь файл тестовый (подключён под cfg(test)), как и любой `tests.rs`.
        bad.retain(|l| {
            !l.starts_with("mouse_build.rs")
                && !l.starts_with("monkey.rs")
                && !l
                    .split(':')
                    .next()
                    .is_some_and(|f| f.ends_with("/tests.rs"))
        });
        assert!(
            bad.is_empty(),
            "файлы пишут в обход службы disk::write:\n{}",
            bad.join("\n")
        );
    }
}
