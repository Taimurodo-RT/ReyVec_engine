//! Логи: в консоль, в файл `reyvec.log` (у редактора `reyvec-editor.log`) рядом с программой и в консоль разработчика.

use std::fs::File;
use std::path::PathBuf;

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// Держит запись лога в файл. Пока он жив, строки дописываются в файл;
/// при завершении программы остаток сбрасывается на диск.
pub struct LogGuard {
    _file: Option<tracing_appender::non_blocking::WorkerGuard>,
    /// Куда пишется лог, если файл удалось создать.
    pub path: Option<PathBuf>,
}

/// Включает логи в консоль и в файл `reyvec.log` рядом с программой.
///
/// Уровень по умолчанию `info`. Его можно поменять переменной окружения
/// `RUST_LOG`, например `RUST_LOG=debug`. Файл перезаписывается при каждом запуске,
/// его удобно прислать, если что-то пошло не так. Повторный вызов ничего не ломает.
pub fn init_logging() -> LogGuard {
    init_logging_to("reyvec.log")
}

/// Как [`init_logging`], но в файл с другим именем рядом с программой (у редактора свой
/// лог `reyvec-editor.log`, чтобы не затирать лог песочницы).
pub fn init_logging_to(file_name: &str) -> LogGuard {
    // Программа запускается: кэш готовых моделей на диске включается здесь же (его
    // берут и песочница, и редактор).
    reyvec_sdf::bake_cache::use_default();
    let filter = || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let console = tracing_subscriber::fmt::layer()
        .with_target(false)
        .with_filter(filter());

    let path = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(file_name)));
    let file = path.as_ref().and_then(|p| File::create(p).ok());
    if file.is_some()
        && let Some(path) = &path
    {
        // Один обработчик на программу, даже если логи включают дважды.
        static HOOK: std::sync::Once = std::sync::Once::new();
        HOOK.call_once(|| log_panics_to(path.clone()));
    }

    match file {
        Some(file) => {
            let (writer, guard) = tracing_appender::non_blocking(file);
            let file_layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter());
            let _ = tracing_subscriber::registry()
                .with(console)
                .with(file_layer)
                .with(crate::console::ConsoleLog)
                .try_init();
            LogGuard {
                _file: Some(guard),
                path,
            }
        }
        None => {
            let _ = tracing_subscriber::registry()
                .with(console)
                .with(crate::console::ConsoleLog)
                .try_init();
            LogGuard {
                _file: None,
                path: None,
            }
        }
    }
}

/// Падение программы (паника) — в конец файла лога, сразу и мимо очереди записи:
/// иначе причина остаётся только в окне консоли, а строки из очереди могут не успеть
/// на диск. Прежний обработчик (печать в консоль) тоже вызывается.
fn log_panics_to(path: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write as _;
        let thread = std::thread::current();
        let text = panic_text(thread.name(), info);
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&path) {
            let _ = writeln!(file, "{text}");
        }
        previous(info);
    }));
}

/// Строка о падении для лога: поток, место и сообщение, затем стек вызовов.
fn panic_text(thread: Option<&str>, info: &std::panic::PanicHookInfo<'_>) -> String {
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(без сообщения)".into());
    let place = info
        .location()
        .map(|l| format!("{}:{}", l.file(), l.line()))
        .unwrap_or_default();
    format!(
        "ПРОГРАММА УПАЛА (поток «{}», {place}): {message}\nСтек вызовов:\n{}",
        thread.unwrap_or("без имени"),
        std::backtrace::Backtrace::force_capture()
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn init_logging_twice_is_safe() {
        let _a = super::init_logging();
        let _b = super::init_logging();
    }

    #[test]
    fn panic_is_written_to_the_log_file() {
        let dir = std::env::temp_dir().join(format!("reyvec-panic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.log");
        std::fs::write(&path, "начало\n").unwrap();
        let previous = std::panic::take_hook();
        super::log_panics_to(path.clone());
        let caught = std::thread::Builder::new()
            .name("замер".into())
            .spawn(|| panic!("проверка падения"))
            .unwrap()
            .join();
        std::panic::set_hook(previous);
        assert!(caught.is_err());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("начало\n"), "{text}");
        assert!(text.contains("ПРОГРАММА УПАЛА (поток «замер»"), "{text}");
        assert!(text.contains("проверка падения"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
