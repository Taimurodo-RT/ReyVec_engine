//! Мост между IsoClay и «Формами» редактора (С.3а): замок и живой черновик модели.
//!
//! Обе программы правят один файл модели, а мост не даёт им испортить его параллельной
//! правкой и показывает правки IsoClay вживую:
//!
//! - **Замок** `<файл>.lock` — пока модель открыта в IsoClay. Внутри: кто открыл и когда
//!   обновлял. Хозяин обновляет его каждые [`LOCK_REFRESH`]; замок, который не обновляли
//!   дольше [`LOCK_STALE`], брошен (программа упала), и модель снова свободна.
//! - **Черновик** `<файл>.live` — последний вид документа до сохранения. Пишется через
//!   временный файл и переименование, поэтому читатель никогда не видит половину.
//!   Черновик читается, только пока замок жив: брошенный черновик — не правда.
//!
//! Время замка — часы системы в миллисекундах от 1970 года: замок читают разные программы.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use reyvec_sdf::model_live::{
    Busy, LOCK_REFRESH, LOCK_STALE, LockInfo, check_free, live_at, live_path, lock_at, lock_of,
    lock_path, millis, read_live,
};

/// Записать файл целиком через временный файл и переименование.
fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path).inspect_err(|_| {
        fs::remove_file(&tmp).ok();
    })
}

/// Замок, который держит эта программа. Отпускается в [`Lock::release`] или при
/// уничтожении: замок и черновик удаляются.
#[derive(Debug)]
pub struct Lock {
    model: PathBuf,
    info: LockInfo,
    /// Последний записанный черновик (чтобы не писать одно и то же).
    live: Option<String>,
}

impl Lock {
    /// Взять замок модели для программы `program` (процесс — этот). Чужой живой замок —
    /// [`Busy`]; брошенный или свой — забирается.
    pub fn take(model: &Path, program: &str) -> Result<Self, TakeError> {
        Self::take_as(model, program, std::process::id(), SystemTime::now())
    }

    /// Как [`Lock::take`] с явным процессом и временем (для тестов).
    pub fn take_as(
        model: &Path,
        program: &str,
        pid: u32,
        now: SystemTime,
    ) -> Result<Self, TakeError> {
        if let Some(info) = lock_at(model, now)
            && info.pid != pid
        {
            return Err(TakeError::Busy(Busy(info)));
        }
        let t = millis(now);
        let lock = Self {
            model: model.to_path_buf(),
            info: LockInfo {
                program: program.to_string(),
                pid,
                since: t,
                touched: t,
            },
            live: None,
        };
        lock.write().map_err(TakeError::Io)?;
        // Черновик прошлого хозяина (упал, не убрав за собой) — не правда.
        fs::remove_file(live_path(model)).ok();
        Ok(lock)
    }

    fn write(&self) -> io::Result<()> {
        let text = ron::to_string(&self.info).map_err(io::Error::other)?;
        write_whole(&lock_path(&self.model), &text)
    }

    pub fn info(&self) -> &LockInfo {
        &self.info
    }

    pub fn model(&self) -> &Path {
        &self.model
    }

    /// Обновить замок, если пора (раз в [`LOCK_REFRESH`]). Звать хоть каждый кадр.
    pub fn refresh(&mut self) -> io::Result<()> {
        self.refresh_at(SystemTime::now())
    }

    pub fn refresh_at(&mut self, now: SystemTime) -> io::Result<()> {
        let t = millis(now);
        if t.saturating_sub(self.info.touched) < LOCK_REFRESH.as_millis() as u64 {
            return Ok(());
        }
        self.info.touched = t;
        self.write()
    }

    /// Записать черновик `text` (вид документа до сохранения). Тот же текст второй раз
    /// не пишется.
    pub fn write_live(&mut self, text: &str) -> io::Result<()> {
        if self.live.as_deref() == Some(text) {
            return Ok(());
        }
        write_whole(&live_path(&self.model), text)?;
        self.live = Some(text.to_string());
        Ok(())
    }

    /// Убрать черновик: файл модели снова самый свежий (сохранили или вернули как было).
    pub fn clear_live(&mut self) {
        if self.live.take().is_some() {
            fs::remove_file(live_path(&self.model)).ok();
        }
    }

    /// Отпустить: замок и черновик удаляются.
    pub fn release(self) {}
}

impl Drop for Lock {
    fn drop(&mut self) {
        fs::remove_file(live_path(&self.model)).ok();
        // Чужой замок (наш брошенный забрали) не трогаем.
        let ours = fs::read_to_string(lock_path(&self.model))
            .ok()
            .and_then(|t| ron::from_str::<LockInfo>(&t).ok())
            .is_some_and(|i| i.pid == self.info.pid && i.since == self.info.since);
        if ours {
            fs::remove_file(lock_path(&self.model)).ok();
        }
    }
}

/// Почему замок не взялся.
#[derive(Debug)]
pub enum TakeError {
    Busy(Busy),
    Io(io::Error),
}

impl std::fmt::Display for TakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy(b) => b.fmt(f),
            Self::Io(e) => write!(f, "замок модели не записать: {e}"),
        }
    }
}

impl std::error::Error for TakeError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::{Command, ShapeDoc};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("isoclay-bridge-{name}-{}", std::process::id()));
        fs::remove_dir_all(&d).ok();
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn model(d: &Path) -> PathBuf {
        let p = d.join("бочка.rshape");
        let doc = ShapeDoc::parse(include_str!(
            "../../../scenes/3d/models/кузница/ведро.rshape"
        ))
        .unwrap();
        fs::write(&p, doc.text()).unwrap();
        p
    }

    /// Два «клиента» на одном файле: IsoClay держит замок и пишет черновик, «Формы»
    /// видят правку через черновик, а взять замок или записать файл не могут.
    #[test]
    fn two_clients_share_one_model() {
        let d = dir("two");
        let path = model(&d);
        let saved = fs::read_to_string(&path).unwrap();
        let now = SystemTime::now();
        let mut iso = Lock::take_as(&path, "IsoClay", 1, now).unwrap();
        assert!(lock_path(&path).exists());

        // Правка в IsoClay: черновик, файл модели прежний.
        let mut doc = ShapeDoc::parse(&saved).unwrap();
        let id = doc.edits()[0].id;
        doc.apply(Command::Rename {
            id,
            name: "обод".into(),
        })
        .unwrap();
        iso.write_live(&doc.text()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);

        // «Формы» (процесс 2) видят замок и черновик.
        let info = lock_at(&path, now).expect("замок жив");
        assert_eq!((info.program.as_str(), info.pid), ("IsoClay", 1));
        let live = ShapeDoc::parse(&live_at(&path, now).unwrap()).unwrap();
        assert_eq!(live.edits()[0].name, "обод");
        assert!(matches!(
            Lock::take_as(&path, "Формы", 2, now),
            Err(TakeError::Busy(_))
        ));
        assert!(check_free(&path, 2).is_err());

        // Закрыли IsoClay: ни замка, ни черновика, модель свободна.
        iso.release();
        assert!(!lock_path(&path).exists() && !live_path(&path).exists());
        assert!(lock_at(&path, now).is_none());
        assert!(check_free(&path, 2).is_ok());
        assert!(Lock::take_as(&path, "Формы", 2, now).is_ok());
        fs::remove_dir_all(&d).ok();
    }

    /// Хозяин упал: через 10 секунд без обновления замок брошен, черновик не читается,
    /// новый хозяин забирает модель и стирает старый черновик.
    #[test]
    fn stale_lock_frees_the_model() {
        let d = dir("stale");
        let path = model(&d);
        let t0 = SystemTime::now();
        let mut old = Lock::take_as(&path, "IsoClay", 1, t0).unwrap();
        old.write_live("старый черновик").unwrap();
        // Обновление раз в 3 секунды держит замок живым сколько угодно.
        for k in 1..=5 {
            old.refresh_at(t0 + LOCK_REFRESH * k).unwrap();
        }
        let t1 = t0 + LOCK_REFRESH * 5;
        assert!(lock_at(&path, t1 + Duration::from_secs(9)).is_some());
        // «Упал»: замок и черновик остались на диске.
        std::mem::forget(old);
        let late = t1 + LOCK_STALE + Duration::from_secs(1);
        assert!(lock_at(&path, late).is_none());
        assert!(
            live_at(&path, late).is_none(),
            "брошенный черновик не правда"
        );
        let new = Lock::take_as(&path, "IsoClay", 7, late).unwrap();
        assert!(!live_path(&path).exists());
        assert_eq!(lock_at(&path, late).unwrap().pid, 7);
        drop(new);
        fs::remove_dir_all(&d).ok();
    }

    /// Черновик пишется целиком: временного файла не остаётся, повтор не пишет.
    #[test]
    fn live_is_whole_and_cleared() {
        let d = dir("live");
        let path = model(&d);
        let mut lock = Lock::take_as(&path, "IsoClay", 1, SystemTime::now()).unwrap();
        lock.write_live("раз").unwrap();
        lock.write_live("два").unwrap();
        assert_eq!(fs::read_to_string(live_path(&path)).unwrap(), "два");
        let names: Vec<String> = fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
        lock.clear_live();
        assert!(!live_path(&path).exists());
        assert!(lock_path(&path).exists(), "замок остаётся до закрытия");
        drop(lock);
        assert!(!lock_path(&path).exists());
        fs::remove_dir_all(&d).ok();
    }
}
