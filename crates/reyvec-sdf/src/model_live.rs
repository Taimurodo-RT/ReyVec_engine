//! Живой черновик модели (С.3а): модель, которую сейчас правят в редакторе IsoClay.
//!
//! Пока модель открыта в IsoClay, рядом с её файлом лежат **замок** `<файл>.lock` (кто
//! открыл и когда последний раз обновлял) и **черновик** `<файл>.live` (вид модели до
//! сохранения). Движок, «Формы» и песочница читают черновик вместо файла, пока замок жив:
//! правка в IsoClay видна везде ещё до Ctrl+S. Замок, который не обновляли дольше
//! [`LOCK_STALE`], брошен (редактор упал): тогда черновик не правда, читается файл.
//!
//! Здесь только чтение. Замок берёт и черновик пишет `reyvec_shape_doc::bridge::Lock`.
//! Время замка — часы системы в миллисекундах от 1970 года: замок читают разные
//! программы.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Как часто хозяин обновляет замок.
pub const LOCK_REFRESH: Duration = Duration::from_secs(3);
/// Замок старше этого брошен.
pub const LOCK_STALE: Duration = Duration::from_secs(10);

/// Что написано в замке.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockInfo {
    /// Кто держит: название программы («IsoClay»).
    pub program: String,
    /// Номер процесса хозяина (две копии одной программы различаются по нему).
    pub pid: u32,
    /// Когда открыл и когда последний раз обновлял, мс от 1970 года.
    pub since: u64,
    pub touched: u64,
}

impl LockInfo {
    /// Жив ли замок в момент `now`.
    pub fn fresh_at(&self, now: SystemTime) -> bool {
        millis(now).saturating_sub(self.touched) < LOCK_STALE.as_millis() as u64
    }
}

/// Модель занята другим хозяином.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Busy(pub LockInfo);

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "модель открыта в {} (процесс {})",
            self.0.program, self.0.pid
        )
    }
}

impl std::error::Error for Busy {}

/// Миллисекунды от 1970 года.
pub fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Путь рядом с файлом модели: `<имя файла>.<ext>`.
fn beside(model: &Path, ext: &str) -> PathBuf {
    let mut name = model.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ext);
    model.with_file_name(name)
}

/// Файл замка модели.
pub fn lock_path(model: &Path) -> PathBuf {
    beside(model, "lock")
}

/// Файл черновика модели.
pub fn live_path(model: &Path) -> PathBuf {
    beside(model, "live")
}

/// Живой замок модели в момент `now`; нет замка, он не читается или брошен — `None`.
pub fn lock_at(model: &Path, now: SystemTime) -> Option<LockInfo> {
    let text = fs::read_to_string(lock_path(model)).ok()?;
    let info: LockInfo = ron::from_str(&text).ok()?;
    info.fresh_at(now).then_some(info)
}

/// Живой замок модели сейчас.
pub fn lock_of(model: &Path) -> Option<LockInfo> {
    lock_at(model, SystemTime::now())
}

/// Черновик модели, если её держит живой замок в момент `now`.
pub fn live_at(model: &Path, now: SystemTime) -> Option<String> {
    lock_at(model, now)?;
    fs::read_to_string(live_path(model)).ok()
}

/// Черновик модели сейчас (её открыли в IsoClay и правят).
pub fn read_live(model: &Path) -> Option<String> {
    live_at(model, SystemTime::now())
}

/// Можно ли записать файл модели программе с процессом `pid`: нет живого замка или он
/// свой. Так «Формы» не перепишут модель, которую правят в IsoClay.
pub fn check_free(model: &Path, pid: u32) -> Result<(), Busy> {
    match lock_of(model) {
        Some(info) if info.pid != pid => Err(Busy(info)),
        _ => Ok(()),
    }
}

/// Файл черновика модели (`стеллаж.rshape.live`): его появление, правка и удаление —
/// правка модели для тех, кто следит за папкой (сцена перечитывается).
pub fn is_live_file(name: &str) -> bool {
    name.strip_suffix(".live")
        .is_some_and(crate::shape_model::is_model_file)
}

/// Файл модели для чтения: черновик, если модель правят в IsoClay, иначе сам файл.
pub fn read_model_text(model: &Path) -> std::io::Result<String> {
    match read_live(model) {
        Some(text) => Ok(text),
        None => fs::read_to_string(model),
    }
}

/// Время записи файла, за которым надо следить, чтобы заметить правку модели: черновика,
/// пока замок жив, иначе самого файла. Вместе с признаком «правят в IsoClay».
pub fn watch_stamp(model: &Path) -> (Option<SystemTime>, bool) {
    let modified = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    if lock_of(model).is_some() {
        let live = live_path(model);
        if live.exists() {
            return (modified(&live), true);
        }
        return (modified(model), true);
    }
    (modified(model), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_files_are_recognised() {
        assert!(is_live_file("стеллаж.rshape.live"));
        assert!(is_live_file("старая.shape.ron.live"));
        assert!(!is_live_file("стеллаж.rshape.lock"));
        assert!(!is_live_file("заметки.live"));
    }

    #[test]
    fn paths_sit_beside_the_model() {
        let p = Path::new("models/склад/стеллаж.rshape");
        assert_eq!(lock_path(p), Path::new("models/склад/стеллаж.rshape.lock"));
        assert_eq!(live_path(p), Path::new("models/склад/стеллаж.rshape.live"));
    }

    /// Черновик читается вместо файла, только пока замок жив.
    #[test]
    fn live_wins_only_under_a_fresh_lock() {
        let d = std::env::temp_dir().join(format!("reyvec-live-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let model = d.join("бочка.rshape");
        fs::write(&model, "файл").unwrap();
        fs::write(live_path(&model), "черновик").unwrap();
        assert_eq!(read_model_text(&model).unwrap(), "файл", "без замка — файл");
        let now = millis(SystemTime::now());
        let lock = |touched: u64| {
            let info = LockInfo {
                program: "IsoClay".into(),
                pid: 1,
                since: touched,
                touched,
            };
            fs::write(lock_path(&model), ron::to_string(&info).unwrap()).unwrap();
        };
        lock(now);
        assert_eq!(read_model_text(&model).unwrap(), "черновик");
        assert!(watch_stamp(&model).1);
        lock(now - LOCK_STALE.as_millis() as u64 - 1000);
        assert_eq!(read_model_text(&model).unwrap(), "файл", "брошенный замок");
        assert!(!watch_stamp(&model).1);
        fs::remove_dir_all(&d).ok();
    }
}
