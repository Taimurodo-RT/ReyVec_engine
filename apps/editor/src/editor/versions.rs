//! Версии форматов файлов редактора (К.5а, `docs/editor-growth.md`).
//!
//! У каждого своего формата редактора (таблицы «Данных», файлы «Сюжета», модели форм) в
//! начале файла есть `format` и `version`. Здесь — какую версию каждого формата знает этот
//! редактор и переводчики «из N в N+1». При открытии проекта ([`upgrade_project`]) старый
//! файл проходит цепочку до нынешней версии и записывается заново (прежний текст ложится
//! в `.backups/versions/`), в консоли строка «обновлён до версии N». Файл из более нового
//! редактора не трогается: о нём строка в консоли и в «Проверить проект» ([`newer`]).
//!
//! Форматы сцен 2D и 3D (`reyvec-scene`, `reyvec-space`, `reyvec-world`) принадлежат
//! движку: их старые версии читает сам движок (`docs/editor-and-engine.md`).
//!
//! Новая версия формата = поднять номер в его службе, дописать сюда переводчик и положить
//! пример файла прежней версии в `testdata/formats/v<N>/` — тест
//! `every_version_sample_opens` проверит, что он открывается.

use std::path::{Path, PathBuf};

/// Переводчик текста файла из версии N в N+1. Номер версии в тексте правит цепочка.
pub(crate) type Step = fn(&str) -> Result<String, String>;

/// Формат файла, который пишет редактор.
pub(crate) struct Format {
    /// Значение поля `format`.
    pub name: &'static str,
    /// Версия, которую знает этот редактор.
    pub current: u32,
    /// `steps[i]` переводит из версии `i + 1` в `i + 2`; длина = `current - 1`.
    pub steps: &'static [Step],
}

/// Форматы редактора. Пока у всех версия 1, переводчиков нет.
pub(crate) const FORMATS: &[Format] = &[
    Format {
        name: reyvec_data::FORMAT,
        current: reyvec_data::VERSION,
        steps: &[],
    },
    Format {
        name: "reyvec-story-vars",
        current: reyvec_story::format::VERSION,
        steps: &[],
    },
    Format {
        name: "reyvec-character",
        current: reyvec_story::format::VERSION,
        steps: &[],
    },
    Format {
        name: "reyvec-dialog",
        current: reyvec_story::format::VERSION,
        steps: &[],
    },
    Format {
        name: "reyvec-quest",
        current: reyvec_story::format::VERSION,
        steps: &[],
    },
    Format {
        name: reyvec_sdf::shape_model::FORMAT,
        current: 1,
        steps: &[],
    },
];

/// Папки проекта с файлами этих форматов.
const DIRS: [&str; 4] = ["data", "story", "scenes", "assets"];

/// `format` и `version` из начала текста RON (`version` нет — 1).
pub(crate) fn head(text: &str) -> Option<(String, u32)> {
    let name = field(text, "format")?;
    let name = name.strip_prefix('"')?;
    let name = &name[..name.find('"')?];
    let version = field(text, "version")
        .map(|v| {
            v.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    Some((name.to_owned(), version))
}

/// Текст сразу после `имя:` (первое вхождение вне комментария строки).
fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default();
        let mut rest = line;
        while let Some(i) = rest.find(name) {
            let before = rest[..i].chars().next_back();
            let after = rest[i + name.len()..].trim_start();
            if !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                && let Some(value) = after.strip_prefix(':')
            {
                return Some(value.trim_start());
            }
            rest = &rest[i + name.len()..];
        }
    }
    None
}

/// Что вышло с файлом.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    /// Не формат редактора или уже нынешней версии.
    Same,
    /// Переведён: новый текст, из какой и в какую версию.
    Upgraded { text: String, from: u32, to: u32 },
    /// Из более нового редактора: не трогать.
    Newer { version: u32, known: u32 },
}

/// Провести текст через переводчики до нынешней версии своего формата.
pub(crate) fn upgrade(text: &str, formats: &[Format]) -> Result<Outcome, String> {
    let Some((name, version)) = head(text) else {
        return Ok(Outcome::Same);
    };
    let Some(format) = formats.iter().find(|f| f.name == name) else {
        return Ok(Outcome::Same);
    };
    if version == format.current {
        return Ok(Outcome::Same);
    }
    if version > format.current {
        return Ok(Outcome::Newer {
            version,
            known: format.current,
        });
    }
    let mut text = text.to_owned();
    for v in version.max(1)..format.current {
        let step = format
            .steps
            .get(v as usize - 1)
            .ok_or_else(|| format!("нет переводчика «{name}» из версии {v} в {}", v + 1))?;
        text = step(&text).map_err(|e| format!("версия {v} → {}: {e}", v + 1))?;
        text = set_version(&text, v + 1);
    }
    Ok(Outcome::Upgraded {
        text,
        from: version,
        to: format.current,
    })
}

/// Поставить номер версии: заменить первое `version: N` или дописать после `format: "…",`.
fn set_version(text: &str, version: u32) -> String {
    if let Some(value) = field(text, "version") {
        let at = value.as_ptr() as usize - text.as_ptr() as usize;
        let digits = value.chars().take_while(char::is_ascii_digit).count();
        return format!("{}{version}{}", &text[..at], &text[at + digits..]);
    }
    let Some(value) = field(text, "format") else {
        return text.to_owned();
    };
    let at = value.as_ptr() as usize - text.as_ptr() as usize;
    let end = value[1..].find('"').map(|i| at + i + 2).unwrap_or(at);
    let comma = text[end..].starts_with(',') as usize;
    format!(
        "{}{} version: {version},{}",
        &text[..end + comma],
        if comma == 1 { "" } else { "," },
        &text[end + comma..]
    )
}

/// Файлы `.ron` в папках проекта, где бывают форматы редактора.
fn ron_files(project: &Path) -> Vec<PathBuf> {
    super::refs::texts(project)
        .into_iter()
        .filter(|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ron"))
                && DIRS.iter().any(|d| p.starts_with(project.join(d)))
        })
        .collect()
}

/// Нужен ли файлу перевод или он из новой версии — по началу файла, без чтения целиком
/// (сцены бывают большими).
fn needs_look(p: &Path, formats: &[Format]) -> bool {
    use std::io::Read;
    let mut buf = Vec::with_capacity(4096);
    let read = std::fs::File::open(p).and_then(|f| f.take(4096).read_to_end(&mut buf));
    if read.is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&buf);
    head(&text).is_some_and(|(name, version)| {
        formats
            .iter()
            .any(|f| f.name == name && f.current != version)
    })
}

fn rel(project: &Path, p: &Path) -> String {
    p.strip_prefix(project)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Строка для консоли: ошибка ли и текст.
pub(crate) type Note = (bool, String);

/// При открытии проекта: старые файлы перевести в нынешнюю версию, о новых сказать.
pub(crate) fn upgrade_project(project: &Path) -> Vec<Note> {
    upgrade_project_with(project, FORMATS)
}

fn upgrade_project_with(project: &Path, formats: &[Format]) -> Vec<Note> {
    let mut out = Vec::new();
    for p in ron_files(project) {
        if !needs_look(&p, formats) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        let name = rel(project, &p);
        match upgrade(&text, formats) {
            Ok(Outcome::Same) => {}
            Ok(Outcome::Upgraded {
                text: new,
                from,
                to,
            }) => {
                let keep = project
                    .join(".backups/versions")
                    .join(format!("{name}.v{from}"));
                let kept = keep
                    .parent()
                    .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
                    && super::disk::write(&keep, &text).is_ok();
                if !kept {
                    out.push((
                        true,
                        format!("«{name}»: не сохранить прежний вид, файл не обновлён"),
                    ));
                    continue;
                }
                match super::disk::write(&p, &new) {
                    Ok(()) => out.push((
                        false,
                        format!("«{name}» обновлён до версии {to} (прежний — в .backups/versions)"),
                    )),
                    Err(e) => out.push((true, format!("«{name}»: не записать: {e}"))),
                }
            }
            Ok(Outcome::Newer { version, known }) => {
                out.push((true, newer_text(&name, version, known)))
            }
            Err(e) => out.push((true, format!("«{name}» не обновить: {e}"))),
        }
    }
    out
}

fn newer_text(name: &str, version: u32, known: u32) -> String {
    format!(
        "«{name}» из более нового редактора (версия {version}, этот знает {known}): обновите редактор, иначе правки в нём могут потерять новое"
    )
}

/// Файлы из более нового редактора — для «Проверить проект»: (файл, текст).
pub(crate) fn newer(project: &Path) -> Vec<(PathBuf, String)> {
    ron_files(project)
        .into_iter()
        .filter(|p| needs_look(p, FORMATS))
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            match upgrade(&text, FORMATS) {
                Ok(Outcome::Newer { version, known }) => {
                    let t = newer_text(&rel(project, &p), version, known);
                    Some((p, t))
                }
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_reads_format_and_version() {
        let t = "// format: \"нет\"\n(\n    format: \"reyvec-table\",\n    version: 3,\n)";
        assert_eq!(head(t), Some(("reyvec-table".into(), 3)));
        assert_eq!(
            head("(format: \"reyvec-quest\", id: \"a\")"),
            Some(("reyvec-quest".into(), 1))
        );
        assert_eq!(head("(nodes: [])"), None);
    }

    fn add_x(t: &str) -> Result<String, String> {
        Ok(t.replacen("id:", "x: 1, id:", 1))
    }
    fn add_y(t: &str) -> Result<String, String> {
        Ok(t.replacen("id:", "y: 2, id:", 1))
    }
    const TEST: &[Format] = &[Format {
        name: "test-format",
        current: 3,
        steps: &[add_x, add_y],
    }];

    /// Старый файл проходит всю цепочку, номер версии правится; новый не трогается.
    #[test]
    fn chain_upgrades_and_keeps_newer() {
        let v1 = "(\n    format: \"test-format\",\n    version: 1,\n    id: \"a\",\n)";
        let Outcome::Upgraded { text, from, to } = upgrade(v1, TEST).unwrap() else {
            panic!("должен обновиться");
        };
        assert_eq!((from, to), (1, 3));
        assert_eq!(head(&text), Some(("test-format".into(), 3)));
        assert!(text.contains("x: 1, y: 2, id:"), "{text}");
        // Без поля version — это версия 1, поле дописывается.
        let bare = "(format: \"test-format\", id: \"a\")";
        let Outcome::Upgraded { text, .. } = upgrade(bare, TEST).unwrap() else {
            panic!("должен обновиться");
        };
        assert_eq!(head(&text), Some(("test-format".into(), 3)), "{text}");
        let v9 = "(format: \"test-format\", version: 9, id: \"a\")";
        assert_eq!(
            upgrade(v9, TEST).unwrap(),
            Outcome::Newer {
                version: 9,
                known: 3
            }
        );
        assert_eq!(
            upgrade("(format: \"другой\")", TEST).unwrap(),
            Outcome::Same
        );
    }

    /// Проект: старый файл переписан, прежний вид лежит в `.backups/versions`.
    #[test]
    fn project_upgrade_writes_and_keeps_old() {
        let dir = std::env::temp_dir().join(format!("reyvec-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let old = "(format: \"test-format\", version: 2, id: \"a\")";
        std::fs::write(dir.join("data/t.ron"), old).unwrap();
        let notes = upgrade_project_with(&dir, TEST);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(!notes[0].0 && notes[0].1.contains("версии 3"), "{notes:?}");
        let now = std::fs::read_to_string(dir.join("data/t.ron")).unwrap();
        assert_eq!(head(&now), Some(("test-format".into(), 3)));
        assert!(now.contains("y: 2"));
        assert_eq!(
            std::fs::read_to_string(dir.join(".backups/versions/data/t.ron.v2")).unwrap(),
            old
        );
        // Второй раз делать нечего.
        assert!(upgrade_project_with(&dir, TEST).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Перевод сохраняет версию формата, номер которой у службы, и у каждого формата
    /// переводчиков ровно на шаги до нынешней версии.
    #[test]
    fn formats_have_all_steps() {
        for f in FORMATS {
            assert_eq!(f.steps.len() as u32 + 1, f.current, "{}", f.name);
        }
    }

    /// Примеры файлов каждой версии (`testdata/formats/v<N>`) после перевода открываются
    /// службами нынешней версии: таблица, сюжет без ошибок, модель форм.
    #[test]
    fn every_version_sample_opens() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/formats");
        let newest = FORMATS.iter().map(|f| f.current).max().unwrap_or(1);
        for v in 1..=newest {
            let src = root.join(format!("v{v}"));
            assert!(src.is_dir(), "нет примеров версии {v}: {}", src.display());
            // Работаем на копии: перевод пишет файлы.
            let dir = std::env::temp_dir()
                .join(format!("reyvec-versions-sample-{v}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            copy_dir(&src, &dir);
            let notes = upgrade_project(&dir);
            assert!(notes.iter().all(|(bad, _)| !bad), "{notes:?}");
            let mut seen: Vec<String> = Vec::new();
            for p in ron_files(&dir) {
                let text = std::fs::read_to_string(&p).unwrap();
                let Some((name, version)) = head(&text) else {
                    continue;
                };
                let known = FORMATS.iter().find(|f| f.name == name).map(|f| f.current);
                assert_eq!(Some(version), known, "{}", p.display());
                seen.push(name.clone());
                if name == reyvec_data::FORMAT {
                    reyvec_data::parse_table(&text)
                        .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                } else if name == reyvec_sdf::shape_model::FORMAT {
                    reyvec_sdf::shape_model::ModelFile::parse(&text)
                        .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                }
            }
            let (_, problems) = reyvec_story::Story::load_dir(&dir.join("story"));
            let errors: Vec<_> = problems.iter().filter(|p| !p.warning).collect();
            assert!(errors.is_empty(), "сюжет v{v}: {errors:?}");
            // В примерах есть каждый формат, который существовал в этой версии.
            for f in FORMATS.iter().filter(|f| f.current >= v) {
                assert!(
                    seen.iter().any(|s| s == f.name),
                    "нет примера «{}» v{v}",
                    f.name
                );
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                copy_dir(&p, &to.join(e.file_name()));
            } else {
                std::fs::copy(&p, to.join(e.file_name())).unwrap();
            }
        }
    }
}
