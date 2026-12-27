//! Сеть окна шрифтов: образец и сам шрифт с fonts.googleapis.com, лицензия из
//! репозитория google/fonts. Запросы идут в фоне программой `curl` (есть в Windows 10
//! и новее), как у машинного перевода сюжета, и только по действию человека.
//!
//! Шрифт приходит обычным файлом `.ttf` на каждую толщину (не «переменным»): у движка
//! буквы рисуются из обычного начертания файла.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::catalogue::Entry;

/// С таким заголовком служба отдаёт ссылки на `.ttf` (новым браузерам — `.woff2`).
const AGENT: &str = "Mozilla/4.0";

/// Скачать адрес целиком.
pub(crate) fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-s",
        "-S",
        "-f",
        "-L",
        "--max-time",
        "120",
        "-A",
        AGENT,
        url,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Без чёрного окна консоли.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("не запустить curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("нет ответа: {}", err.trim()));
    }
    Ok(out.stdout)
}

/// Текст для адреса: всё, кроме латинских букв, цифр и `-_.~`, — `%XX` по байтам UTF-8.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Адрес описания шрифта: толщины `weights`; с `text` — урезанный шрифт только с
/// буквами этого текста (для образца: несколько килобайт вместо сотен).
pub(crate) fn css_url(family: &str, weights: &[u16], text: Option<&str>) -> String {
    let list: Vec<String> = weights.iter().map(u16::to_string).collect();
    let mut url = format!(
        "https://fonts.googleapis.com/css2?family={}:wght@{}",
        family.split(' ').map(encode).collect::<Vec<_>>().join("+"),
        list.join(";")
    );
    if let Some(t) = text {
        url.push_str("&text=");
        url.push_str(&encode(t));
    }
    url
}

/// Из описания (CSS) — пары «толщина, адрес файла».
pub(crate) fn parse_css(css: &str) -> Vec<(u16, String)> {
    css.split("@font-face")
        .skip(1)
        .filter_map(|face| {
            let w = face
                .split("font-weight:")
                .nth(1)?
                .trim_start()
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse()
                .ok()?;
            let url = face.split("url(").nth(1)?.split(')').next()?.trim();
            Some((w, url.trim_matches(['\'', '"']).to_owned()))
        })
        .collect()
}

/// Файл похож на шрифт (его читает тот же разбор, что у движка).
fn is_font(bytes: &[u8]) -> bool {
    skrifa::FontRef::new(bytes).is_ok()
}

/// Образец: урезанный шрифт обычной толщины с буквами `text`.
pub(crate) fn preview(
    entry: &Entry,
    text: &str,
    get: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let css = get(&css_url(&entry.family, &[entry.main_weight()], Some(text)))?;
    let css = String::from_utf8_lossy(&css);
    let (_, url) = parse_css(&css)
        .into_iter()
        .next()
        .ok_or("служба не дала образец этого шрифта")?;
    let bytes = get(&url)?;
    if !is_font(&bytes) {
        return Err("пришёл не шрифт".into());
    }
    Ok(bytes)
}

/// Записать службой файлов редактора: недокачанный шрифт не ляжет в проект половиной.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::editor::disk::write(path, bytes)
        .map_err(|e| format!("не записать {}: {e}", path.display()))
}

/// Положить шрифт в проект `project`: файлы толщин `weights` в `ui/fonts`, рядом
/// лицензия, запись в `credits.txt` проекта. Отдаёт пути новых файлов от корня проекта.
pub(crate) fn install(
    entry: &Entry,
    weights: &[u16],
    project: &Path,
    get: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<Vec<String>, String> {
    if weights.is_empty() {
        return Err("не выбрано ни одной толщины".into());
    }
    let css = get(&css_url(&entry.family, weights, None))?;
    let faces = parse_css(&String::from_utf8_lossy(&css));
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for &w in weights {
        let (_, url) = faces
            .iter()
            .find(|(fw, _)| *fw == w)
            .ok_or_else(|| format!("служба не дала толщину {w}"))?;
        let bytes = get(url)?;
        if !is_font(&bytes) {
            return Err(format!("пришёл не шрифт (толщина {w})"));
        }
        files.push((entry.font_file(w), bytes));
    }
    let license = get(&entry.license_url())?;
    if license.len() < 100 {
        return Err("не скачалась лицензия шрифта".into());
    }
    let dir = project.join("ui/fonts");
    std::fs::create_dir_all(&dir).map_err(|e| format!("не создать ui/fonts: {e}"))?;
    let mut made = Vec::new();
    for (name, bytes) in &files {
        write(&dir.join(name), bytes)?;
        made.push(format!("ui/fonts/{name}"));
    }
    write(&dir.join(entry.license_copy()), &license)?;
    made.push(format!("ui/fonts/{}", entry.license_copy()));
    add_credit(project, entry)?;
    Ok(made)
}

/// Файл авторов проекта: его сборка игры дописывает в `CREDITS.txt` рядом с игрой.
pub(crate) fn credits_path(project: &Path) -> PathBuf {
    project.join("credits.txt")
}

/// Заголовок записи шрифта в `credits.txt`.
fn credit_title(entry: &Entry) -> String {
    format!("== Шрифт «{}» (Google Fonts)", entry.family)
}

/// Дописать шрифт в `credits.txt` проекта, если его там ещё нет.
pub(crate) fn add_credit(project: &Path, entry: &Entry) -> Result<(), String> {
    let path = credits_path(project);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let title = credit_title(entry);
    if old.lines().any(|l| l.trim() == title) {
        return Ok(());
    }
    let mut text = old.trim_end().to_owned();
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    text.push_str(&format!(
        "{title}\nАвторы: {}\nЛицензия: {}\nСсылка: {}\nФайл лицензии: ui/fonts/{}\n",
        entry.designer,
        entry.license_name(),
        entry.page(),
        entry.license_copy()
    ));
    write(&path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn rubik() -> Entry {
        super::super::catalogue::parse(
            "Rubik\tofl/rubik\tOFL-1.1\tOFL.txt\tSANS_SERIF\tHubert and Fischer\tcyrillic,latin\t300,400,700\n",
        )
        .remove(0)
    }

    #[test]
    fn addresses_and_css() {
        assert_eq!(
            css_url("PT Sans", &[400, 700], None),
            "https://fonts.googleapis.com/css2?family=PT+Sans:wght@400;700"
        );
        assert_eq!(
            css_url("Rubik", &[400], Some("Мы ok")),
            "https://fonts.googleapis.com/css2?family=Rubik:wght@400&text=%D0%9C%D1%8B%20ok"
        );
        // Так отвечает служба с простым заголовком браузера.
        let css = "@font-face {\n  font-family: 'Rubik';\n  font-style: normal;\n  font-weight: 400;\n  src: url(https://fonts.gstatic.com/s/rubik/a.ttf) format('truetype');\n}\n\
                   @font-face {\n  font-family: 'Rubik';\n  font-weight: 700;\n  src: url(https://fonts.gstatic.com/s/rubik/b.ttf) format('truetype');\n}\n";
        assert_eq!(
            parse_css(css),
            vec![
                (400, "https://fonts.gstatic.com/s/rubik/a.ttf".to_owned()),
                (700, "https://fonts.gstatic.com/s/rubik/b.ttf".to_owned())
            ]
        );
    }

    /// «Сеть» для проверки: описание с двумя толщинами, вместо шрифтов — Inter движка,
    /// лицензия — длинный текст. Запоминает, куда ходили.
    fn fake_net(asked: &RefCell<Vec<String>>) -> impl Fn(&str) -> Result<Vec<u8>, String> + '_ {
        move |url: &str| {
            asked.borrow_mut().push(url.to_owned());
            if url.contains("css2") {
                Ok(b"@font-face { font-weight: 400; src: url(https://f/a.ttf) }\n@font-face { font-weight: 700; src: url(https://f/b.ttf) }".to_vec())
            } else if url.ends_with(".ttf") {
                Ok(reyvec_app::for_editor::fonts()
                    .font_data
                    .values()
                    .next()
                    .unwrap()
                    .font
                    .as_ref()
                    .as_ref()
                    .to_vec())
            } else if url.ends_with("OFL.txt") {
                Ok("SIL OPEN FONT LICENSE Version 1.1 ".repeat(10).into_bytes())
            } else {
                Err("нет такого".into())
            }
        }
    }

    #[test]
    fn install_puts_fonts_license_and_credit_into_the_project() {
        let dir = std::env::temp_dir().join(format!("reyvec-gf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let asked = RefCell::new(Vec::new());
        let net = fake_net(&asked);
        let made = install(&rubik(), &[400, 700], &dir, &net).unwrap();
        assert_eq!(
            made,
            [
                "ui/fonts/Rubik.ttf",
                "ui/fonts/Rubik-Bold.ttf",
                "ui/fonts/Rubik-OFL.txt"
            ]
        );
        for f in &made {
            assert!(dir.join(f).is_file(), "{f}");
        }
        assert!(
            asked
                .borrow()
                .iter()
                .any(|u| u
                    == "https://raw.githubusercontent.com/google/fonts/main/ofl/rubik/OFL.txt")
        );
        // Движок видит шрифт по имени файла.
        let fonts = reyvec_ui::fonts::read_dir(&dir.join("ui"));
        assert!(fonts.iter().any(|f| f.name == "Rubik"));
        // Запись авторов одна, даже если добавить второй раз.
        install(&rubik(), &[400], &dir, &net).unwrap();
        let credits = std::fs::read_to_string(dir.join("credits.txt")).unwrap();
        assert_eq!(credits.matches("== Шрифт «Rubik»").count(), 1, "{credits}");
        assert!(credits.contains("Лицензия: SIL Open Font License 1.1"));
        assert!(credits.contains("Файл лицензии: ui/fonts/Rubik-OFL.txt"));
        // Чужие записи в файле остаются, новая — через пустую строку.
        let mut lobster = rubik();
        lobster.family = "Lobster".into();
        add_credit(&dir, &lobster).unwrap();
        let credits = std::fs::read_to_string(dir.join("credits.txt")).unwrap();
        assert!(credits.contains("ui/fonts/Rubik-OFL.txt\n\n== Шрифт «Lobster»"));
        // Толщины, которой служба не дала, — понятная ошибка, файлы не трогаются.
        let err = install(&rubik(), &[300], &dir, &net).unwrap_err();
        assert!(err.contains("300"), "{err}");
        assert!(!dir.join("ui/fonts/Rubik-Light.ttf").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_takes_a_small_font_for_the_text() {
        let asked = RefCell::new(Vec::new());
        let net = fake_net(&asked);
        let bytes = preview(&rubik(), "Привет", &net).unwrap();
        assert!(is_font(&bytes));
        assert!(asked.borrow()[0].contains("&text=%D0%9F"));
        let broken = |_: &str| -> Result<Vec<u8>, String> { Ok(b"<html>".to_vec()) };
        assert!(preview(&rubik(), "x", &broken).is_err());
    }

    /// Настоящая сеть (запуск руками: `cargo test -p reyvec-editor real_google_fonts --
    /// --ignored`): образец и шрифт с кириллицей, у обеих толщин одно семейство.
    #[test]
    #[ignore = "ходит в интернет"]
    fn real_google_fonts() {
        let pt = super::super::catalogue::all()
            .iter()
            .find(|e| e.family == "PT Sans")
            .unwrap();
        let sample = preview(pt, "Привет", &fetch).unwrap();
        assert!(sample.len() < 20_000, "образец {} байт", sample.len());
        let dir = std::env::temp_dir().join(format!("reyvec-gf-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        install(pt, &[400, 700], &dir, &fetch).unwrap();
        let fonts = reyvec_ui::fonts::read_dir(&dir.join("ui"));
        assert_eq!(fonts.len(), 2);
        for f in &fonts {
            assert_eq!(f.families, ["PT Sans"], "{}", f.name);
        }
        let license = std::fs::read_to_string(dir.join("ui/fonts/PTSans-OFL.txt")).unwrap();
        assert!(license.contains("SIL Open Font License"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
