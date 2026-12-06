//! Указатель ссылок проекта (К.4б, `docs/editor-growth.md`): кто на что ссылается.
//!
//! Один проход по текстам проекта (сцены, модели, таблицы, заметки сюжета, скрипты,
//! экраны) помнит каждую ссылку на файл: из какого файла, с какой строки и куда. Из него
//! берутся «Где используется» во вкладках и переходы «к месту» (`link.rs`).
//!
//! Указатель — служба, как запись файлов (`disk.rs`): вкладки спрашивают
//! [`users_of`], каркас раз в кадр зовёт [`tick`]. Пересборка идёт в своём потоке и
//! начинается, только когда в папках проекта что-то поменялось (отпечаток папок или
//! записи редактора), так что окно не ждёт.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::disk::Fingerprint;
use super::link::Link;
use super::project_files::{file_name, path_key, refs_in};

/// Папки проекта, где бывают ссылки на файлы.
const DIRS: [&str; 5] = ["scenes", "assets", "data", "story", "ui"];
/// Тексты, в которых ищутся ссылки.
const EXTS: [&str; 18] = [
    "ron", "luau", "rui", "ruit", "ruis", "rscene", "rlevel", "rspace", "rshape", "rpart", "ranim",
    "rtable", "rvars", "rchar", "rdlg", "rquest", "rplace", "rlang",
];
/// Как часто сверять отпечаток папок (пересборка — только если он поменялся).
const EVERY: Duration = Duration::from_secs(2);

/// Одна ссылка: из какого файла и с какой строки.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Use {
    pub file: PathBuf,
    pub line: usize,
}

/// Указатель: файл (ключ пути) → кто на него ссылается.
#[derive(Debug, Default)]
pub(crate) struct Index {
    pub project: PathBuf,
    users: BTreeMap<String, Vec<Use>>,
}

impl Index {
    /// Пройти весь проект.
    pub(crate) fn build(project: &Path) -> Self {
        let mut users: BTreeMap<String, Vec<Use>> = BTreeMap::new();
        for file in texts(project) {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for (line, target) in refs_in(project, &file, &text) {
                if path_key(&target) == path_key(&file) {
                    continue;
                }
                users.entry(path_key(&target)).or_default().push(Use {
                    file: file.clone(),
                    line,
                });
            }
        }
        Self {
            project: project.to_path_buf(),
            users,
        }
    }

    /// Кто ссылается на файл `target` или (для папки) на что-то внутри неё.
    pub(crate) fn users_of(&self, target: &Path) -> Vec<Use> {
        let key = path_key(target);
        let dir = format!("{key}/");
        let mut out: Vec<Use> = self
            .users
            .range(key.clone()..)
            .take_while(|(k, _)| **k == key || k.starts_with(&dir))
            .flat_map(|(_, u)| u.iter().cloned())
            .collect();
        out.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
        out.dedup();
        out
    }
}

/// Файл — текст, в котором бывают ссылки на другие файлы (сцена, экран, скрипт…).
pub(crate) fn is_ref_text(p: &Path) -> bool {
    p.extension()
        .is_some_and(|x| EXTS.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Тексты проекта, где ищутся ссылки.
pub(crate) fn texts(project: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = e.path();
            if path.is_dir() {
                if depth < 10 {
                    walk(&path, out, depth + 1);
                }
            } else if path
                .extension()
                .is_some_and(|x| EXTS.iter().any(|e| x.eq_ignore_ascii_case(e)))
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    for d in DIRS {
        walk(&project.join(d), &mut out, 0);
    }
    out.sort();
    out
}

/// Отпечаток всех папок указателя.
fn fingerprint(project: &Path) -> Vec<Fingerprint> {
    DIRS.iter()
        .flat_map(|d| {
            EXTS.iter()
                .map(move |e| Fingerprint::of(&project.join(d), e))
        })
        .collect()
}

/// Служба: готовый указатель и что сейчас пересобирается.
#[derive(Default)]
struct Service {
    ready: Option<Arc<Index>>,
    /// Для какого проекта и по какому отпечатку собран (или собирается) указатель.
    built_for: Option<(PathBuf, Vec<Fingerprint>)>,
    building: bool,
    checked: Option<Instant>,
}

static SERVICE: LazyLock<Mutex<Service>> = LazyLock::new(Mutex::default);

/// Раз в кадр (каркас): папки проекта поменялись — пересобрать указатель в своём потоке.
pub(crate) fn tick(project: Option<&Path>) {
    let Some(project) = project else {
        return;
    };
    let Ok(mut s) = SERVICE.lock() else {
        return;
    };
    let same_project = s.built_for.as_ref().is_some_and(|(p, _)| p == project);
    if s.building || (same_project && s.checked.is_some_and(|t| t.elapsed() < EVERY)) {
        return;
    }
    s.checked = Some(Instant::now());
    drop(s);
    // Отпечаток — только время и размер файлов, без чтения: дёшево и в окне.
    let print = fingerprint(project);
    let Ok(mut s) = SERVICE.lock() else {
        return;
    };
    if s.built_for.as_ref() == Some(&(project.to_path_buf(), print.clone())) {
        return;
    }
    if !same_project {
        s.ready = None;
    }
    s.built_for = Some((project.to_path_buf(), print));
    s.building = true;
    drop(s);
    let project = project.to_path_buf();
    let run = move || {
        let index = Arc::new(Index::build(&project));
        if let Ok(mut s) = SERVICE.lock() {
            if s.built_for.as_ref().is_some_and(|(p, _)| *p == project) {
                s.ready = Some(index);
            }
            s.building = false;
        }
    };
    if std::thread::Builder::new()
        .name("refs".into())
        .spawn(run.clone())
        .is_err()
    {
        run();
    }
}

/// Файлы поменял сам редактор (перенос, удаление): пересобрать на следующем [`tick`],
/// не дожидаясь срока сверки.
pub(crate) fn invalidate() {
    if let Ok(mut s) = SERVICE.lock() {
        s.checked = None;
    }
}

/// Пересобрать сразу, в этом потоке.
#[cfg(test)]
pub(crate) fn rebuild_now(project: &Path) {
    let index = Arc::new(Index::build(project));
    if let Ok(mut s) = SERVICE.lock() {
        s.ready = Some(index);
        s.built_for = Some((project.to_path_buf(), fingerprint(project)));
        s.checked = Some(Instant::now());
    }
}

/// Готовый указатель проекта `project` (`None` — ещё собирается).
pub(crate) fn current(project: &Path) -> Option<Arc<Index>> {
    let s = SERVICE.lock().ok()?;
    s.ready.clone().filter(|i| i.project == project)
}

/// Кто ссылается на `target` (`None` — указатель ещё собирается).
pub(crate) fn users_of(project: &Path, target: &Path) -> Option<Vec<Use>> {
    current(project).map(|i| i.users_of(target))
}

/// Ссылки, собранные по файлам: (файл, сколько раз, ссылка на первое место).
pub(crate) fn by_file(uses: &[Use]) -> Vec<(PathBuf, usize, Link)> {
    let mut out: Vec<(PathBuf, usize, Link)> = Vec::new();
    for u in uses {
        match out.last_mut() {
            Some((f, n, _)) if *f == u.file => *n += 1,
            _ => out.push((u.file.clone(), 1, Link::line(u.file.clone(), u.line))),
        }
    }
    out
}

/// Список «Где используется» для вкладок: строка на файл, щелчок — ссылка на место.
/// `None` в ответе — ничего не выбрали.
pub(crate) fn used_list(ui: &mut egui::Ui, project: &Path, target: &Path) -> Option<Link> {
    use super::theme::*;
    use egui::RichText;
    let Some(uses) = users_of(project, target) else {
        ui.label(RichText::new("Ищу ссылки…").small().color(MUTED));
        return None;
    };
    let files = by_file(&uses);
    if files.is_empty() {
        ui.label(
            RichText::new("Ни один файл проекта на него не ссылается")
                .small()
                .color(MUTED),
        );
        return None;
    }
    let mut picked = None;
    for (file, n, link) in files {
        let rel = file
            .strip_prefix(project)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file_name(&file));
        let text = if n > 1 { format!("{rel}  ×{n}") } else { rel };
        let r = ui.add(
            egui::Button::new(RichText::new(text).color(SELECT))
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE),
        );
        if r.on_hover_text("Открыть это место").clicked() {
            picked = Some(link);
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Указатель видит ссылки из сцены, скрипта и экрана, со строками; папка собирает
    /// ссылки на всё внутри.
    #[test]
    fn index_finds_users_with_lines() {
        let dir = std::env::temp_dir().join(format!("reyvec-refs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["scenes/scripts", "assets/art", "ui"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("assets/art/box.svg"), "<svg/>").unwrap();
        std::fs::write(dir.join("scenes/scripts/door.luau"), "-- дверь\n").unwrap();
        std::fs::write(
            dir.join("scenes/room.ron"),
            "(\n  nodes: [\n    (image: \"../assets/art/box.svg\"),\n    (script: \"scripts/door.luau\"),\n  ],\n)",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/main.rui"),
            "screen Main {\n  Image(\"../assets/art/box.svg\")\n}\n",
        )
        .unwrap();
        let index = Index::build(&dir);
        let svg = index.users_of(&dir.join("assets/art/box.svg"));
        assert_eq!(svg.len(), 2, "{svg:?}");
        assert!(svg.contains(&Use {
            file: dir.join("scenes/room.ron"),
            line: 3
        }));
        assert!(svg.contains(&Use {
            file: dir.join("ui/main.rui"),
            line: 2
        }));
        let script = index.users_of(&dir.join("scenes/scripts/door.luau"));
        assert_eq!(script.len(), 1);
        assert_eq!(script[0].line, 4);
        assert_eq!(index.users_of(&dir.join("assets")).len(), 2, "папка");
        let files = by_file(&index.users_of(&dir.join("assets/art")));
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].2, Link::line(dir.join("scenes/room.ron"), 3));
        // Служба: после пересборки отвечает сразу.
        rebuild_now(&dir);
        assert_eq!(
            users_of(&dir, &dir.join("assets/art/box.svg")).map(|u| u.len()),
            Some(2)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Дв.4: ссылки `engine:/…` ведут на полку движка — их видно в «Где используется»,
    /// пропавший файл полки — битая ссылка, перенос в проекте их не трогает, а записать
    /// файл полки редактор не может.
    #[test]
    fn engine_paths_point_to_the_read_only_shelf() {
        use super::super::project_files as pf;
        let base = std::env::temp_dir().join(format!("reyvec-refs-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (dir, shelf) = (base.join("game"), base.join("engine-content"));
        std::fs::create_dir_all(dir.join("scenes/worlds")).unwrap();
        std::fs::create_dir_all(shelf.join("fonts")).unwrap();
        std::fs::write(shelf.join("fonts/a.ttf"), "шрифт").unwrap();
        let room = dir.join("scenes/room.ron");
        let text = "(\n  font: \"engine:/fonts/a.ttf\",\n  lost: \"engine:/fonts/gone.ttf\",\n)";
        std::fs::write(&room, text).unwrap();
        pf::set_test_shelf(Some(shelf.clone()));
        let font = pf::normalize(&shelf.join("fonts/a.ttf"));

        let index = Index::build(&dir);
        assert_eq!(
            index.users_of(&font),
            vec![Use {
                file: room.clone(),
                line: 2
            }]
        );
        let broken: Vec<_> = pf::broken_refs(&dir).into_iter().map(|b| b.2).collect();
        assert_eq!(broken, vec!["engine:/fonts/gone.ttf".to_owned()]);
        let moved = (room.clone(), dir.join("scenes/worlds/room.ron"));
        assert!(
            pf::plan_refs(&dir, &[moved]).is_empty(),
            "engine:/ не переписывается"
        );

        let link = Link::line(font.clone(), 3);
        assert_eq!(link.text(Some(&dir)), "engine:/fonts/a.ttf:3");
        assert_eq!(Link::parse("engine:/fonts/a.ttf:3", Some(&dir)), Some(link));
        assert!(super::super::disk::write(&font, "чужое").is_err());
        assert_eq!(std::fs::read_to_string(&font).unwrap(), "шрифт");
        assert!(
            super::super::disk::write(&room, text).is_ok(),
            "проект пишется"
        );

        pf::set_test_shelf(None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
