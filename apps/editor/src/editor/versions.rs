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
            super::ext::is_game_text(p) && DIRS.iter().any(|d| p.starts_with(project.join(d)))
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
    let mut out = rename_old_endings(project);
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

/// Новое имя файла со старым окончанием `.ron` (решение 2026-12-06: свои окончания):
/// по `format` в начале файла, по папке (`parts`, `story/lang`) или по двойному
/// окончанию (`.shape.ron`, `.anim.ron`). `None` — не файл игры или уже с новым именем.
pub(crate) fn new_name(project: &Path, p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    let lower = name.to_lowercase();
    let stem = |cut: usize| name[..name.len() - cut].to_owned();
    let to = |stem: String, ext: &str| Some(p.with_file_name(format!("{stem}.{ext}")));
    if lower.ends_with(super::ext::OLD_MODEL) {
        return to(stem(super::ext::OLD_MODEL.len()), "rshape");
    }
    if lower.ends_with(super::ext::OLD_ANIM) {
        return to(stem(super::ext::OLD_ANIM.len()), super::ext::ANIM);
    }
    if !lower.ends_with(".ron") || lower.ends_with(".clay.ron") {
        return None;
    }
    let stem = stem(4);
    let mut buf = String::new();
    {
        use std::io::Read;
        let mut bytes = Vec::with_capacity(4096);
        let f = std::fs::File::open(p).ok()?;
        f.take(4096).read_to_end(&mut bytes).ok()?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
    }
    if let Some(ext) = head(&buf).and_then(|(f, _)| super::ext::of_format(&f)) {
        return to(stem, ext);
    }
    let parent = p.parent()?;
    if parent.file_name().is_some_and(|n| n == "parts") && p.starts_with(project.join("scenes")) {
        return to(stem, super::ext::PART);
    }
    if parent == project.join("story/lang") {
        return to(stem, super::ext::LANG);
    }
    None
}

/// Файлы со старым окончанием `.ron` — переименовать в свои окончания и поправить ссылки
/// на них: в сценах, моделях и таблицах (как перенос в «Ассетах»), в скриптах, экранах и
/// `project.ron` (путь в кавычках, который ведёт к старому файлу). Перед этим — копия
/// проекта в `.backups`.
fn rename_old_endings(project: &Path) -> Vec<Note> {
    let mut out = Vec::new();
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for p in ron_files(project) {
        let Some(to) = new_name(project, &p) else {
            continue;
        };
        if to.exists() {
            out.push((
                true,
                format!(
                    "«{}» и «{}» лежат рядом: читается новый, старый не тронут",
                    rel(project, &p),
                    rel(project, &to)
                ),
            ));
            continue;
        }
        moves.push((p, to));
    }
    if moves.is_empty() {
        return out;
    }
    let copy = match super::backup::snapshot(project) {
        Ok(name) => name,
        Err(e) => {
            out.push((
                true,
                format!(
                    "Файлы не переименованы под новые окончания: не сделать копию проекта: {e}"
                ),
            ));
            return out;
        }
    };
    let n = moves.len();
    let fixed: Vec<(PathBuf, PathBuf)> = moves.clone();
    if let Err(e) = super::project_files::move_all(project, moves) {
        out.push((
            true,
            format!("Файлы не переименованы под новые окончания: {e}"),
        ));
        return out;
    }
    let scripts = fix_quoted_paths(project, &fixed);
    let mut line = format!(
        "Файлы переименованы под новые окончания (.rscene, .rtable, .rdlg…): {n}, ссылки поправлены"
    );
    if scripts > 0 {
        line.push_str(&format!(", в скриптах и экранах — в {scripts} файлах"));
    }
    line.push_str(&format!(
        ". Прежний вид — копия {copy} («Файл → Резервные копии…»)"
    ));
    out.push((false, line));
    out
}

/// Пути в кавычках в скриптах, экранах и `project.ron`, которые вели к переименованным
/// файлам: последний кусок пути меняется на новое имя. Ответ — сколько файлов правлено.
fn fix_quoted_paths(project: &Path, moves: &[(PathBuf, PathBuf)]) -> usize {
    use super::project_files::normalize;
    let moved: Vec<(PathBuf, String, String)> = moves
        .iter()
        .map(|(f, t)| {
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            (normalize(f), name(f), name(t))
        })
        .collect();
    let mut files: Vec<PathBuf> = super::refs::texts(project)
        .into_iter()
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("luau") || e.eq_ignore_ascii_case("rui"))
        })
        .collect();
    files.push(project.join(super::project::FILE));
    let mut n = 0;
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let bases = [
            file.parent().map(Path::to_path_buf).unwrap_or_default(),
            project.to_path_buf(),
            project.join("scenes"),
        ];
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        let mut changed = false;
        while let Some(a) = rest.find('"') {
            out.push_str(&rest[..=a]);
            rest = &rest[a + 1..];
            let Some(b) = rest.find(['"', '\n']) else {
                break;
            };
            let s = &rest[..b];
            let hit = moved.iter().find(|(full, old, _)| {
                s.ends_with(old.as_str())
                    && bases.iter().any(|base| normalize(&base.join(s)) == *full)
            });
            match hit {
                Some((_, old, new)) => {
                    out.push_str(&s[..s.len() - old.len()]);
                    out.push_str(new);
                    changed = true;
                }
                None => out.push_str(s),
            }
            rest = &rest[b..];
            if rest.starts_with('"') {
                out.push('"');
                rest = &rest[1..];
            }
        }
        out.push_str(rest);
        if changed && super::disk::write(&file, &out).is_ok() {
            n += 1;
        }
    }
    n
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

    /// Старые окончания `.ron` переименовываются в свои, ссылки в сцене, скрипте и
    /// `project.ron` правятся, перед этим — копия проекта.
    #[test]
    fn old_endings_get_new_names_and_links_follow() {
        let dir = std::env::temp_dir().join(format!("reyvec-endings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in [
            "scenes/parts",
            "scenes/scripts",
            "scenes/3d/models/склад",
            "data",
            "story/dialogs",
            "story/lang",
        ] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let w = |rel: &str, t: &str| std::fs::write(dir.join(rel), t).unwrap();
        w(
            "project.ron",
            "(name: \"x\", first_scene: Some(\"scenes/room.ron\"))",
        );
        w(
            "scenes/room.ron",
            "(format: \"reyvec-scene\", nodes: [(part: \"parts/box.ron\"), (script: \"scripts/a.luau\")])",
        );
        w("scenes/parts/box.ron", "(name: \"ящик\")");
        w(
            "scenes/scripts/a.luau",
            "spawn(\"parts/box.ron\")\nlocal s = \"не путь\"\n",
        );
        w(
            "scenes/3d/zal.ron",
            "(format: \"reyvec-space\", objects: [(model: \"склад/стеллаж\")])",
        );
        w(
            "scenes/3d/models/склад/стеллаж.shape.ron",
            "(format: \"reyvec-shape\", version: 1)",
        );
        w("data/eda.ron", "(format: \"reyvec-table\", version: 1)");
        w(
            "story/dialogs/a.b.ron",
            "(format: \"reyvec-dialog\", version: 1)",
        );
        w("story/lang/en.ron", "{}");
        w("scenes/prochee.ron", "(просто: 1)");
        let notes = rename_old_endings(&dir);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(!notes[0].0 && notes[0].1.contains(": 7"), "{notes:?}");
        for f in [
            "scenes/room.rscene",
            "scenes/parts/box.rpart",
            "scenes/3d/zal.rspace",
            "scenes/3d/models/склад/стеллаж.rshape",
            "data/eda.rtable",
            "story/dialogs/a.b.rdlg",
            "story/lang/en.rlang",
            "scenes/prochee.ron",
        ] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        let room = std::fs::read_to_string(dir.join("scenes/room.rscene")).unwrap();
        assert!(room.contains("parts/box.rpart"), "{room}");
        let zal = std::fs::read_to_string(dir.join("scenes/3d/zal.rspace")).unwrap();
        assert!(zal.contains("(model: \"склад/стеллаж\")"), "{zal}");
        let script = std::fs::read_to_string(dir.join("scenes/scripts/a.luau")).unwrap();
        assert!(
            script.contains("\"parts/box.rpart\"") && script.contains("\"не путь\""),
            "{script}"
        );
        let proj = std::fs::read_to_string(dir.join("project.ron")).unwrap();
        assert!(proj.contains("scenes/room.rscene"), "{proj}");
        assert!(
            super::super::backup::list(&dir)
                .iter()
                .any(|c| c.name.contains("-до-"))
        );
        // Второй раз делать нечего.
        assert!(rename_old_endings(&dir).is_empty());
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
