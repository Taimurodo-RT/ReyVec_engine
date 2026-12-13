//! Своя коллекция значков (Зн.4): SVG не из наборов, которые хочется брать в
//! любой проект. Лежат рядом с редактором, `settings/icons/<коллекция>/<имя>.svg`
//! (папка — коллекция, по умолчанию «Мои»); в окне выбора и библиотеке это полки
//! «Коллекция «…»», имена `kol:<коллекция>/<имя>`.
//!
//! Игра не видит папку редактора, поэтому выбранный из коллекции значок сначала
//! копируется в `ui/icons` проекта ([`adopt`]) и дальше зовётся по имени, как любой
//! свой значок. SVG с диска в проект кладёт [`import`] (перетащить в окно, пока
//! открыта библиотека).

use std::path::{Path, PathBuf};

/// Приставка имени значка из коллекции.
pub(crate) const PREFIX: &str = "kol:";
/// Коллекция по умолчанию.
pub(crate) const DEFAULT: &str = "Мои";

/// Одна коллекция: имя папки и значки в ней (имена с приставкой, по алфавиту).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Collection {
    pub(crate) name: String,
    pub(crate) icons: Vec<String>,
}

#[cfg(test)]
thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Тест: своя папка коллекций у потока.
#[cfg(test)]
pub(crate) fn set_test_root(dir: Option<PathBuf>) {
    TEST_ROOT.with(|r| *r.borrow_mut() = dir);
}

/// Папка коллекций: `settings/icons` рядом с программой.
pub(crate) fn root() -> Option<PathBuf> {
    #[cfg(test)]
    {
        TEST_ROOT.with(|r| r.borrow().clone())
    }
    #[cfg(not(test))]
    {
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.join("settings").join("icons"))
    }
}

fn svg_stems(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
                .then(|| p.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    out.sort();
    out
}

/// Все коллекции (папки с хотя бы одним SVG), по алфавиту.
pub(crate) fn list() -> Vec<Collection> {
    let Some(Ok(rd)) = root().map(std::fs::read_dir) else {
        return Vec::new();
    };
    let mut out: Vec<Collection> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            let icons: Vec<String> = svg_stems(&e.path())
                .into_iter()
                .map(|s| format!("{PREFIX}{name}/{s}"))
                .collect();
            (!icons.is_empty()).then_some(Collection { name, icons })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Файл значка `kol:<коллекция>/<имя>`.
pub(crate) fn file_of(name: &str) -> Option<PathBuf> {
    let rest = name.strip_prefix(PREFIX)?;
    let (coll, stem) = rest.split_once('/')?;
    let bad = |s: &str| s.is_empty() || s.contains(['/', '\\']) || s == "." || s == "..";
    if bad(coll) || bad(stem) {
        return None;
    }
    Some(root()?.join(coll).join(format!("{stem}.svg")))
}

/// Имя без коллекции: `kol:Мои/sword` → `sword`.
pub(crate) fn stem_of(name: &str) -> Option<&str> {
    name.strip_prefix(PREFIX)?.split_once('/').map(|(_, s)| s)
}

/// Свободное имя `stem` в папке `dir` (занято другим файлом — `stem-2`, `stem-3`…).
/// Тот же файл байт в байт — то же имя.
fn free_name(dir: &Path, stem: &str, bytes: &[u8]) -> String {
    for n in 1.. {
        let name = if n == 1 {
            stem.to_owned()
        } else {
            format!("{stem}-{n}")
        };
        match std::fs::read(dir.join(format!("{name}.svg"))) {
            Err(_) => return name,
            Ok(b) if b == bytes => return name,
            Ok(_) => {}
        }
    }
    unreachable!()
}

/// Положить SVG `file` в коллекцию `coll`. Ответ — имя значка `kol:…`.
pub(crate) fn put(file: &Path, coll: &str) -> Result<String, String> {
    let coll = coll.trim();
    if coll.is_empty() || coll.contains(['/', '\\']) || coll.starts_with('.') {
        return Err(format!("Имя коллекции «{coll}» не годится для папки"));
    }
    let root = root().ok_or("Не найдена папка редактора для коллекции")?;
    let bytes = std::fs::read(file).map_err(|e| format!("Не прочитать {}: {e}", file.display()))?;
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("У файла нет имени")?;
    let dir = root.join(coll);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не создать {}: {e}", dir.display()))?;
    let name = free_name(&dir, stem, &bytes);
    super::disk::write(dir.join(format!("{name}.svg")), &bytes)
        .map_err(|e| format!("Не записать в коллекцию: {e}"))?;
    Ok(format!("{PREFIX}{coll}/{name}"))
}

/// Скопировать SVG `file` в `ui_dir/icons`. Ответ — имя своего значка.
fn copy_in(file: &Path, ui_dir: &Path, stem: &str) -> Result<String, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("Не прочитать {}: {e}", file.display()))?;
    let dir = ui_dir.join("icons");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не создать {}: {e}", dir.display()))?;
    let name = free_name(&dir, stem, &bytes);
    super::disk::write(dir.join(format!("{name}.svg")), &bytes)
        .map_err(|e| format!("Не записать {}: {e}", dir.display()))?;
    Ok(name)
}

/// Значок `kol:…` в проект: копия в `ui_dir/icons`. Ответ — его имя там.
pub(crate) fn adopt(name: &str, ui_dir: Option<&Path>) -> Result<String, String> {
    let ui_dir = ui_dir.ok_or("Экран не в папке ui проекта: некуда положить значок")?;
    let file = file_of(name).ok_or_else(|| format!("Нет значка «{name}» в коллекции"))?;
    let stem = stem_of(name).unwrap_or("icon");
    copy_in(&file, ui_dir, stem)
}

/// SVG с диска в проект (`ui_dir/icons`). Ответ на каждый файл — имя или ошибка.
pub(crate) fn import(files: &[PathBuf], ui_dir: &Path) -> Vec<Result<String, String>> {
    files
        .iter()
        .map(|f| {
            let stem = f
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("У файла нет имени")?;
            copy_in(f, ui_dir, stem)
        })
        .collect()
}

/// Сколько разных цветов в SVG (`fill`, `stroke`, `stop-color`, в атрибутах и
/// `style`); `none`, `currentColor`, `transparent` и ссылки `url(#…)` не считаются.
pub(crate) fn colours(svg: &str) -> usize {
    let mut seen: Vec<String> = Vec::new();
    let text = svg.to_lowercase();
    for key in ["fill", "stroke", "stop-color"] {
        for (at, _) in text.match_indices(key) {
            let rest = &text[at + key.len()..];
            // Не «fill-opacity» и не «stroke-width».
            let rest = rest.trim_start();
            let value = if let Some(r) = rest.strip_prefix('=') {
                let r = r.trim_start();
                let q = r.chars().next().unwrap_or(' ');
                if q != '"' && q != '\'' {
                    continue;
                }
                r[1..].split(q).next().unwrap_or("")
            } else if let Some(r) = rest.strip_prefix(':') {
                r.split([';', '"', '\'']).next().unwrap_or("")
            } else {
                continue;
            };
            let v = value.trim();
            if v.is_empty()
                || matches!(v, "none" | "currentcolor" | "transparent" | "inherit")
                || v.starts_with("url(")
            {
                continue;
            }
            if !seen.iter().any(|s| s == v) {
                seen.push(v.to_owned());
            }
        }
    }
    seen.len()
}

/// Многоцветный значок: цвет текста (`.color`) перекрасит его целиком, свои цвета
/// смешаются с ним.
pub(crate) fn is_multicolour(svg: &str) -> bool {
    colours(svg) > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_counted() {
        assert_eq!(
            colours(r#"<svg><path stroke="currentColor" fill="none"/></svg>"#),
            0
        );
        assert_eq!(
            colours(r##"<svg><path fill="#000"/><path fill="#000"/></svg>"##),
            1
        );
        assert_eq!(
            colours(r##"<svg><path fill="#F00"/><path style="fill:#0F0;stroke-width:2"/></svg>"##),
            2
        );
        assert!(!is_multicolour(
            r##"<svg stroke-width="2"><path fill="#fff"/></svg>"##
        ));
    }

    #[test]
    fn collection_keeps_svgs_and_projects_get_copies() {
        let base = std::env::temp_dir().join(format!("reyvec-kol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("settings/icons");
        let ui = base.join("game/ui");
        std::fs::create_dir_all(&ui).unwrap();
        set_test_root(Some(root.clone()));
        let src = base.join("rune.svg");
        std::fs::write(&src, b"<svg><path d='M0 0'/></svg>").unwrap();
        let name = put(&src, "Руны").unwrap();
        assert_eq!(name, "kol:Руны/rune");
        // Тот же файл ещё раз — то же имя, другой с тем же именем — rune-2.
        assert_eq!(put(&src, "Руны").unwrap(), "kol:Руны/rune");
        std::fs::write(&src, b"<svg/>").unwrap();
        assert_eq!(put(&src, "Руны").unwrap(), "kol:Руны/rune-2");
        let all = list();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].icons, ["kol:Руны/rune", "kol:Руны/rune-2"]);
        assert!(put(&src, "../x").is_err());
        assert!(file_of("kol:../x/y").is_none());
        // В проект — копия в ui/icons.
        assert_eq!(adopt("kol:Руны/rune", Some(&ui)).unwrap(), "rune");
        assert!(ui.join("icons/rune.svg").exists());
        let got = import(std::slice::from_ref(&src), &ui);
        assert_eq!(got, [Ok("rune-2".to_owned())]);
        set_test_root(None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
