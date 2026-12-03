//! Журнал последних действий и запись падений.
//!
//! Редактор помнит 30 последних действий (вкладка, кнопка, клавиша, файл). Если он падает,
//! в файл `reyvec-editor-crash.log` рядом с программой пишется, что случилось, где в коде
//! и эти действия, — при следующем запуске редактор показывает это окном. Ошибку внутри
//! вкладки ловит [`guard`]: вкладка останавливается с плашкой, остальное работает.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

/// Сколько последних действий помнить.
const KEEP: usize = 30;
/// Свежее падение (ещё не показанное) и уже показанное.
const CRASH_NEW: &str = "reyvec-editor-crash-new.log";
const CRASH_SEEN: &str = "reyvec-editor-crash.log";

static ACTIONS: LazyLock<Mutex<VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(KEEP)));

thread_local! {
    /// Ошибку на этом потоке сейчас ловят ([`guard`]): это не падение редактора.
    static GUARDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Что сказала последняя пойманная ошибка (текст и место).
    static CAUGHT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Запомнить действие. Одинаковые подряд не повторяются.
pub(crate) fn note(what: impl Into<String>) {
    let what = what.into();
    let Ok(mut list) = ACTIONS.lock() else {
        return;
    };
    if list
        .back()
        .is_some_and(|last| last.ends_with(what.as_str()))
    {
        return;
    }
    if list.len() == KEEP {
        list.pop_front();
    }
    list.push_back(format!("{} {what}", clock()));
}

/// Последние действия, старые первыми.
pub(crate) fn actions() -> Vec<String> {
    ACTIONS
        .lock()
        .map(|l| l.iter().cloned().collect())
        .unwrap_or_default()
}

/// Время суток (UTC) для журнала: `чч:мм:сс`.
fn clock() -> String {
    let s = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

fn crash_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

/// Поставить запись падений. Зовётся один раз при запуске, после логов.
pub(crate) fn install() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "место неизвестно".into());
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "без текста".into());
        let thread = std::thread::current()
            .name()
            .unwrap_or("без имени")
            .to_owned();
        if GUARDED.with(std::cell::Cell::get) {
            // Ошибку ловят: вкладка остановится с плашкой, редактор работает дальше.
            tracing::error!("Ошибка во вкладке: {message} ({place})");
            CAUGHT.with(|c| *c.borrow_mut() = Some(format!("{message}\n{place}")));
            return;
        }
        if thread != "main" {
            // Упал вспомогательный поток (подготовка экранов, снимки): редактор живёт.
            tracing::error!("Поток «{thread}» упал: {message} ({place})");
            before(info);
            return;
        }
        let trace = std::backtrace::Backtrace::force_capture();
        let report = crash_report(&message, &place, &actions(), &trace.to_string());
        tracing::error!("Редактор упал: {message} ({place})");
        if let Some(dir) = crash_dir() {
            let _ = std::fs::write(dir.join(CRASH_NEW), &report);
        }
        before(info);
    }));
}

/// Текст отчёта о падении.
fn crash_report(message: &str, place: &str, actions: &[String], trace: &str) -> String {
    let mut out = format!(
        "Редактор ReyVec упал.\n\nЧто случилось: {message}\nГде в коде: {place}\n\n\
         Последние действия (время UTC, старые первыми):\n"
    );
    for a in actions {
        out.push_str("  ");
        out.push_str(a);
        out.push('\n');
    }
    out.push_str("\nПуть вызовов:\n");
    out.push_str(trace);
    out
}

/// Отчёт о падении в прошлый раз, если его ещё не показывали. Отчёт остаётся в
/// `reyvec-editor-crash.log` рядом с программой.
pub(crate) fn take_last_crash() -> Option<(String, PathBuf)> {
    let dir = crash_dir()?;
    let new = dir.join(CRASH_NEW);
    let text = std::fs::read_to_string(&new).ok()?;
    let seen = dir.join(CRASH_SEEN);
    let _ = std::fs::rename(&new, &seen);
    Some((text, seen))
}

/// Выполнить `f`, поймав ошибку: `Err` — текст ошибки и место в коде.
pub(crate) fn guard<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    let was = GUARDED.with(|g| g.replace(true));
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    GUARDED.with(|g| g.set(was));
    out.map_err(|_| {
        CAUGHT
            .with(|c| c.borrow_mut().take())
            .unwrap_or_else(|| "без текста".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_keeps_last_actions_and_guard_catches() {
        for i in 0..40 {
            note(format!("действие {i}"));
        }
        note("действие 39");
        let list = actions();
        assert!(list.len() <= KEEP);
        assert!(list.last().unwrap().ends_with("действие 39"));
        assert_eq!(
            list.iter().filter(|a| a.ends_with("действие 39")).count(),
            1,
            "повтор подряд не пишется"
        );
        install();
        let caught = guard(|| -> u32 { panic!("сломалось нарочно") });
        let text = caught.unwrap_err();
        assert!(text.contains("сломалось нарочно"), "{text}");
        assert!(text.contains("journal.rs"), "{text}");
        assert_eq!(guard(|| 5), Ok(5));
        let report = crash_report("x", "a.rs:1", &list, "trace");
        assert!(report.contains("действие 39") && report.contains("a.rs:1"));
    }
}
