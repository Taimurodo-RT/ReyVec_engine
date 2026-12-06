//! Файлы экранов проекта: поиск, создание, импорт, перенос в `ui/`.

use super::*;

/// Скрипт `.luau` в папке, где есть функция `name`.
pub(super) fn script_with(dir: &Path, name: &str) -> Option<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "luau"))
        .collect();
    found.sort();
    let has = |p: &PathBuf| {
        std::fs::read_to_string(p).is_ok_and(|src| {
            crate::editor::ui_screens::debug::luau_functions(&src)
                .iter()
                .any(|f| f == name)
        })
    };
    let file = found.into_iter().find(has)?;
    Some(file.file_name()?.to_string_lossy().into_owned())
}

/// Функции всех скриптов `.luau` папки; `None` — скриптов нет.
pub(super) fn folder_functions(dir: &Path) -> Option<Vec<String>> {
    let mut found = None;
    for e in std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "luau")
            && let Ok(src) = std::fs::read_to_string(&p)
        {
            found
                .get_or_insert_with(Vec::new)
                .extend(crate::editor::ui_screens::debug::luau_functions(&src));
        }
    }
    found
}

/// Все файлы `.rui` папки `dir` и её подпапок (экраны, стили, темы), пути от `dir`:
/// сначала файлы самой папки, потом подпапки по имени.
pub(super) fn all_rui_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 6 && !name.starts_with('.') {
                    walk(root, &path, depth + 1, out);
                }
            } else if reyvec_ui::EXTENSIONS
                .iter()
                .any(|x| name.ends_with(&format!(".{x}")))
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort_by_key(|p| (p.parent().map(Path::to_path_buf), p.clone()));
    out
}

/// Файлы экранов проекта, пути от папки проекта: в `ui/` (кроме служебных папок) и вне
/// неё — их игра не видит. Файлы только со стилями и темами — не экраны. Скрытые папки и
/// папки сборки пропускаются.
pub(crate) fn screen_files(project: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 8 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    walk(root, &path, depth + 1, out);
                }
            } else if name.ends_with(".rui")
                && has_screen(&path)
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_path_buf());
            }
        }
    }
    let mut all = Vec::new();
    walk(project, project, 0, &mut all);
    let service = |p: &Path| {
        p.strip_prefix(UI_FOLDER).is_ok_and(|r| {
            r.components().count() > 1
                && r.components().next().is_some_and(|c| {
                    SERVICE_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref())
                })
        })
    };
    let (mut inside, mut outside): (Vec<PathBuf>, Vec<PathBuf>) =
        all.into_iter().partition(|p| p.starts_with(UI_FOLDER));
    inside.retain(|p| !service(p));
    inside.sort_by_key(|p| (p.parent().map(Path::to_path_buf), p.clone()));
    outside.sort();
    (inside, outside)
}

/// Файл экрана в «Открыть»: путь от папки проекта, снимки его экранов и где в проекте он
/// упоминается.
pub(super) struct ScreenFile {
    pub(super) rel: PathBuf,
    pub(super) shots: Vec<Shot>,
    pub(super) used: Vec<String>,
}

/// Окно «Открыть» с поиском `find` и строкой итога `note`.
pub(super) fn open_list(project: &Path, find: String, note: Option<String>) -> Dialog {
    let (inside, outside) = screen_files(project);
    let used = used_by(project, &inside);
    let files = inside
        .into_iter()
        .zip(used)
        .map(|(rel, used)| ScreenFile {
            shots: shots(&project.join(&rel)),
            rel,
            used,
        })
        .collect();
    Dialog::Open {
        find,
        files,
        outside,
        note,
    }
}

/// Где в проекте (сцены, скрипты, другие экраны, код) упоминается каждый файл экрана
/// `files`: ищется его путь от `ui/`, например `menu/pause.rui`. Сам файл не в счёт.
pub(super) fn used_by(project: &Path, files: &[PathBuf]) -> Vec<Vec<String>> {
    const TEXT: [&str; 5] = ["ron", "luau", "rui", "rs", "toml"];
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if depth < 8 && !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                    walk(&path, depth + 1, out);
                }
            } else if path
                .extension()
                .is_some_and(|x| TEXT.contains(&x.to_string_lossy().as_ref()))
                && e.metadata().is_ok_and(|m| m.len() < 2_000_000)
            {
                out.push(path);
            }
        }
    }
    let mut texts = Vec::new();
    walk(project, 0, &mut texts);
    texts.sort();
    let texts: Vec<(PathBuf, String)> = texts
        .into_iter()
        .filter_map(|p| Some((p.clone(), std::fs::read_to_string(&p).ok()?)))
        .collect();
    files
        .iter()
        .map(|rel| {
            let me = project.join(rel);
            let key = rel
                .strip_prefix(UI_FOLDER)
                .unwrap_or(rel)
                .to_string_lossy()
                .replace('\\', "/");
            texts
                .iter()
                .filter(|(p, t)| *p != me && t.contains(&key))
                .filter_map(|(p, _)| {
                    let r = p.strip_prefix(project).ok()?;
                    Some(r.to_string_lossy().replace('\\', "/"))
                })
                .collect()
        })
        .collect()
}

/// Перенести файл экрана `rel` (путь от папки проекта, вне `ui/`) в `ui/` вместе с его
/// стилями и темами; старый файл экрана удаляется (стили остаются: их может звать кто-то
/// ещё). Ответ — строка итога для окна.
pub(super) fn move_into_ui(project: &Path, rel: &Path) -> String {
    let from = project.join(rel);
    let done = import(&project.join(UI_FOLDER), std::slice::from_ref(&from));
    if !done.opened.is_empty()
        && let Err(e) = std::fs::remove_file(&from)
    {
        return format!("{} Старый файл не удалён: {e}", done.report());
    }
    done.report()
}

/// В файле есть экран или слой (`screen Имя {`, `layer Имя {`), а не только стили или
/// тема.
pub(super) fn has_screen(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| {
        t.lines().any(|l| {
            let l = l.trim_start();
            l.starts_with("screen ") || l.starts_with("layer ")
        })
    })
}

/// Свободное имя нового файла в папке: `new_screen`, `new_screen2`…
pub(super) fn free_name(dir: &Path) -> String {
    (1..)
        .map(|i| match i {
            1 => "new_screen".to_owned(),
            i => format!("new_screen{i}"),
        })
        .find(|n| !dir.join(format!("{n}.rui")).exists())
        .unwrap_or_default()
}

/// Имя файла экрана из набранного: без пробелов по краям, с `.rui` на конце.
pub(super) fn rui_name(name: &str) -> String {
    let n = name.trim();
    if n.ends_with(".rui") {
        n.to_owned()
    } else {
        format!("{n}.rui")
    }
}

/// Путь файла `file` в папке `folder` внутри `ui/`, как его показывают: `ui/menu/a.rui`.
pub(super) fn ui_path(folder: &str, file: &str) -> String {
    let folder = folder.trim().trim_matches(['/', '\\']);
    if folder.is_empty() {
        format!("{UI_FOLDER}/{file}")
    } else {
        format!("{UI_FOLDER}/{folder}/{file}")
    }
}

/// Новый файл экрана с пустым экраном Main в папке `folder` внутри `ui/` проекта (пусто —
/// сама `ui/`): папка и имя файла. Служебные папки (`styles`, `themes`…) не для экранов.
pub(super) fn new_file(
    project: &Path,
    folder: &str,
    name: &str,
    text: &str,
) -> Result<(PathBuf, String), String> {
    let base = name.trim().trim_end_matches(".rui");
    if base.is_empty() {
        return Err("Впишите имя файла".into());
    }
    if base.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err("В имени файла не бывает / \\ : * ? \" < > |".into());
    }
    let folder = folder.trim().trim_matches(['/', '\\']);
    let rel = Path::new(folder);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Папка — внутри ui/, например menu или menu/settings".into());
    }
    if let Some(first) = rel.components().next()
        && SERVICE_DIRS.contains(&first.as_os_str().to_string_lossy().as_ref())
    {
        return Err(format!(
            "Папка ui/{folder} служебная (стили, темы, шрифты…), экран положите в другую"
        ));
    }
    let dir = project.join(UI_FOLDER).join(rel);
    let file = rui_name(base);
    if dir.join(&file).exists() {
        return Err(format!("Файл {} уже есть", ui_path(folder, &file)));
    }
    std::fs::create_dir_all(&dir)
        .and_then(|()| crate::editor::disk::write(dir.join(&file), text))
        .map_err(|e| format!("Файл не создан: {e}"))?;
    Ok((dir, file))
}

/// Папки и файлы `.rui` в папке, по алфавиту, без скрытых.
pub(super) fn folder_entries(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    if let Ok(read) = std::fs::read_dir(dir) {
        for e in read.filter_map(|e| e.ok()) {
            let path = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "rui") {
                files.push(path);
            }
        }
    }
    dirs.sort();
    files.sort();
    (dirs, files)
}

/// Итог «Импорта».
#[derive(Debug, Default)]
pub(super) struct Imported {
    /// Файлы экранов, как они названы в `ui/` (их открывают во вкладках).
    pub(super) opened: Vec<String>,
    /// Скопированные стили и темы (пути от `ui/`).
    pub(super) copied: Vec<String>,
    /// Что уже было в `ui/` и осталось как было.
    pub(super) kept: Vec<String>,
    /// Что не вышло.
    pub(super) failed: Vec<String>,
}

impl Imported {
    pub(super) fn report(&self) -> String {
        let mut out = Vec::new();
        if !self.opened.is_empty() {
            out.push(format!("Перенесены экраны: {}.", self.opened.join(", ")));
        }
        if !self.copied.is_empty() {
            out.push(format!("Стили и темы: {}.", self.copied.join(", ")));
        }
        if !self.kept.is_empty() {
            out.push(format!(
                "Уже были, оставлены как есть: {}.",
                self.kept.join(", ")
            ));
        }
        if !self.failed.is_empty() {
            out.push(format!("Не вышло: {}.", self.failed.join("; ")));
        }
        out.join(" ")
    }
}

/// Скопировать файлы экранов `files` в папку `ui` вместе с подключёнными стилями и
/// темами (пути от папки файла сохраняются). Экран с занятым именем получает номер
/// (`menu2.rui`), занятые стили и темы не перезаписываются.
pub(super) fn import(ui: &Path, files: &[PathBuf]) -> Imported {
    let mut done = Imported::default();
    for f in files {
        let (Some(src_dir), Some(name)) = (f.parent(), f.file_name()) else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        let deps = match UiScreen::load(src_dir, &name) {
            Ok(s) => s.files().to_vec(),
            Err(_) => Vec::new(),
        };
        let stem = name.trim_end_matches(".rui");
        let target = (1..)
            .map(|i| match i {
                1 => name.clone(),
                i => format!("{stem}{i}.rui"),
            })
            .find(|n| !ui.join(n).exists())
            .unwrap_or_default();
        let copied = std::fs::create_dir_all(ui).and_then(|()| std::fs::copy(f, ui.join(&target)));
        match copied {
            Ok(_) => done.opened.push(target),
            Err(e) => {
                done.failed.push(format!("{name}: {e}"));
                continue;
            }
        }
        for dep in deps {
            if dep == *f {
                continue;
            }
            let Ok(rel) = dep.strip_prefix(src_dir) else {
                continue;
            };
            let shown = rel.to_string_lossy().replace('\\', "/");
            let to = ui.join(rel);
            if to.exists() {
                if !done.kept.contains(&shown) {
                    done.kept.push(shown);
                }
                continue;
            }
            let copied = to
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::copy(&dep, &to));
            match copied {
                Ok(_) => done.copied.push(shown),
                Err(e) => done.failed.push(format!("{shown}: {e}")),
            }
        }
    }
    done
}

/// Файлы `.rui` папки по алфавиту.
/// Имена экранов и слоёв в файле: строки `screen Имя {` и `layer Имя {`.
pub(super) fn screen_names(path: &Path) -> Vec<String> {
    let src = std::fs::read_to_string(path).unwrap_or_default();
    src.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = l
                .strip_prefix("screen ")
                .or_else(|| l.strip_prefix("layer "))?;
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// Имя блока для `.id(…)`: простое — как есть, с пробелами и знаками — в кавычках.
pub(super) fn id_arg(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if plain {
        name.to_owned()
    } else {
        format!("{:?}", name)
    }
}

pub(super) fn rui_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".rui"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub(super) fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
