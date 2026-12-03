//! Машинный перевод строк сюжета через Google Cloud Translation (выбор Романа).
//!
//! Ключ службы лежит рядом с программой, в `settings/translate-key.txt`: он у каждого ПК
//! свой и в проект не попадает. Запрос идёт в фоне программой `curl` (есть в Windows 10 и
//! новее), ключ и текст передаются ей через стдин, не в командной строке. Подстановки
//! `{…}` перед отправкой оборачиваются в `<span translate="no">`, чтобы служба их не
//! трогала.
//!
//! Переведённые машиной строки помечаются «машинный» (список ключей —
//! `story/perevod/<язык>.machine`, это заметка редактора, игра её не читает). Пометка
//! снимается, когда строку поправили руками или нажали «проверено».

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use reyvec_story::translate;

/// Сколько строк в одном запросе (у службы предел 128).
const BATCH: usize = 64;
/// Адрес службы.
const URL: &str = "https://translation.googleapis.com/language/translate/v2";

/// Где лежит ключ: `settings/translate-key.txt` рядом с программой.
pub(super) fn key_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_default()
        .join("settings")
        .join("translate-key.txt")
}

pub(super) fn load_key() -> String {
    std::fs::read_to_string(key_path())
        .map(|k| k.trim().to_string())
        .unwrap_or_default()
}

pub(super) fn save_key(key: &str) -> Result<(), String> {
    let p = key_path();
    p.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::editor::disk::write(&p, key.trim()))
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// Пометки «машинный»: ключи строк языка.
pub(super) fn load_marks(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn save_marks(path: &Path, marks: &BTreeSet<String>) -> Result<(), String> {
    let res = if marks.is_empty() {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        let mut text = String::from(
            "# Строки, переведённые машиной и ещё не проверенные (редактор «Сюжета»).\n",
        );
        for k in marks {
            text.push_str(k);
            text.push('\n');
        }
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| crate::editor::disk::write(path, text))
    };
    res.map_err(|e| format!("{}: {e}", path.display()))
}

/// Перевод, который идёт в фоне.
pub(super) struct Job {
    /// На какой язык.
    pub(super) lang: String,
    /// Ключи строк по порядку запроса.
    pub(super) keys: Vec<String>,
    rx: Receiver<Result<Vec<String>, String>>,
}

impl Job {
    /// Запустить перевод `texts` (ключ, текст) с языка `src` (пусто — русский) на `dst`.
    pub(super) fn start(key: String, src: &str, dst: &str, texts: Vec<(String, String)>) -> Self {
        let (tx, rx) = channel();
        let src = if src.is_empty() { "ru" } else { src }.to_string();
        let target = dst.to_string();
        let (keys, texts): (Vec<_>, Vec<_>) = texts.into_iter().unzip();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            for chunk in texts.chunks(BATCH) {
                match request(&key, &src, &target, chunk) {
                    Ok(mut t) => out.append(&mut t),
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
            let _ = tx.send(Ok(out));
        });
        Self {
            lang: dst.to_string(),
            keys,
            rx,
        }
    }

    /// Готов ли ответ: `None` — ещё идёт.
    pub(super) fn poll(&self) -> Option<Result<Vec<String>, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Some(Err("перевод прервался".into()))
            }
        }
    }
}

/// Тело запроса к службе.
fn body(src: &str, dst: &str, texts: &[String]) -> String {
    let q: Vec<String> = texts.iter().map(|t| translate::protect(t)).collect();
    serde_json::json!({ "q": q, "source": src, "target": dst, "format": "html" }).to_string()
}

/// Разобрать ответ службы: переводы по порядку или текст ошибки.
fn parse(reply: &str, want: usize) -> Result<Vec<String>, String> {
    let v: serde_json::Value =
        serde_json::from_str(reply).map_err(|_| format!("служба ответила не JSON: {reply}"))?;
    if let Some(e) = v.get("error") {
        let msg = e.get("message").and_then(|m| m.as_str()).unwrap_or("");
        return Err(format!("служба перевода: {msg}"));
    }
    let list = v["data"]["translations"]
        .as_array()
        .ok_or("в ответе нет переводов")?;
    let out: Vec<String> = list
        .iter()
        .map(|t| translate::unprotect(t["translatedText"].as_str().unwrap_or("")))
        .collect();
    if out.len() != want {
        return Err(format!("пришло {} переводов вместо {want}", out.len()));
    }
    Ok(out)
}

/// Строка в настройках `curl -K`: значение в кавычках, `\` и `"` экранированы.
fn conf(name: &str, value: &str) -> String {
    let v = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("{name} = \"{v}\"\n")
}

fn request(key: &str, src: &str, dst: &str, texts: &[String]) -> Result<Vec<String>, String> {
    let mut cfg = String::new();
    cfg.push_str(&conf("url", URL));
    cfg.push_str(&conf(
        "header",
        "Content-Type: application/json; charset=utf-8",
    ));
    cfg.push_str(&conf("header", &format!("X-Goog-Api-Key: {key}")));
    cfg.push_str(&conf("data-binary", &body(src, dst, texts)));
    cfg.push_str("silent\nshow-error\n");
    let mut cmd = Command::new("curl");
    cmd.args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Без чёрного окна консоли.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("не запустить curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .map_err(|e| format!("curl: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    let reply = String::from_utf8_lossy(&out.stdout).to_string();
    if reply.trim().is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("нет ответа от службы: {}", err.trim()));
    }
    parse(&reply, texts.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_body_and_reply() {
        let b = body("ru", "en", &["А, {hero.name}!".to_string()]);
        let v: serde_json::Value = serde_json::from_str(&b).unwrap();
        assert_eq!(v["format"], "html");
        assert_eq!(v["q"][0], "А, <span translate=\"no\">{hero.name}</span>!");
        let reply = r#"{"data":{"translations":[{"translatedText":"Ah, <span translate=\"no\">{hero.name}</span>!"}]}}"#;
        assert_eq!(
            parse(reply, 1).unwrap(),
            vec!["Ah, {hero.name}!".to_string()]
        );
        let err = r#"{"error":{"code":400,"message":"API key not valid."}}"#;
        assert!(parse(err, 1).unwrap_err().contains("API key not valid"));
        assert!(parse(reply, 2).is_err());
        assert_eq!(conf("header", "a\"b\\c"), "header = \"a\\\"b\\\\c\"\n");
    }

    #[test]
    fn marks_roundtrip() {
        let p = std::env::temp_dir().join(format!("reyvec-marks-{}.machine", std::process::id()));
        let marks: BTreeSet<String> = ["a.b".to_string(), "a.c.1".to_string()].into();
        save_marks(&p, &marks).unwrap();
        assert_eq!(load_marks(&p), marks);
        save_marks(&p, &BTreeSet::new()).unwrap();
        assert!(!p.exists());
    }
}
