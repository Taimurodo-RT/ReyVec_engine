//! Проект игры (Пр.1): папка с файлом `project.ron`, в котором имя игры и первая сцена.
//!
//! Тот же файл создаёт и читает редактор. Игра открывает проект по папке: берёт имя для
//! заголовка окна и сцену, с которой начать. Пути в файле проекта пишутся от папки
//! проекта — так проект переносится на другой диск и компьютер целиком.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Файл проекта в его папке.
pub const FILE: &str = "project.ron";

/// Сцена, с которой начинают, если проект не назвал свою.
pub const DEFAULT_SCENE: &str = "scenes/first-room.rscene";

/// Что записано в `project.ron`. Поля, которых эта версия не знает, пропускаются.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ProjectFile {
    /// Имя игры: заголовок окна.
    pub name: String,
    /// Первая сцена: путь от папки проекта.
    pub first_scene: Option<String>,
    /// Версией какого движка создан.
    pub engine: String,
    /// Правило игры (Дм.8д): пока идёт разговор, мир стоит — враги, снаряды, платформы
    /// и скрипты ждут, пока игрок дочитает. Нет в файле — мир идёт, как раньше.
    pub talk_pauses_world: bool,
}

/// Какой файл открывает игру.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    /// Лист 2D (`.rscene`).
    Sheet,
    /// Объём 3D (`.rspace`).
    Volume,
    /// Уровень: объём и листы (`.rlevel`).
    Level,
}

impl SceneKind {
    /// Вид файла по расширению; незнакомое — не сцена.
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "rscene" => Self::Sheet,
            "rspace" => Self::Volume,
            "rlevel" => Self::Level,
            _ => return None,
        })
    }
}

/// Открытый проект.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// Папка проекта.
    pub dir: PathBuf,
    /// Имя игры; пустое в файле — имя папки.
    pub name: String,
    /// Первая сцена: полный путь и вид.
    pub first: (PathBuf, SceneKind),
    /// Разговор останавливает мир ([`ProjectFile::talk_pauses_world`]).
    pub talk_pauses_world: bool,
}

impl Project {
    /// Открывает проект в папке `dir`. Ошибка — словами для автора: нет папки, файл
    /// проекта не читается, первой сцены нет.
    pub fn open(dir: &Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!("папки проекта нет: {}", dir.display()));
        }
        let path = dir.join(FILE);
        let file = match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text).map_err(|e| format!("{}: {e}", path.display()))?,
            // Папка со сценами без файла проекта — тоже проект (так было до него).
            Err(_) if dir.join("scenes").is_dir() => ProjectFile::default(),
            Err(e) => {
                return Err(format!(
                    "{}: это не проект — нет файла {FILE} и папки scenes ({e})",
                    dir.display()
                ));
            }
        };
        let name = match file.name.trim() {
            "" => dir
                .canonicalize()
                .ok()
                .and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "Игра".into()),
            name => name.to_owned(),
        };
        let first = first_scene(dir, file.first_scene.as_deref())?;
        Ok(Self {
            dir: dir.to_owned(),
            name,
            first,
            talk_pauses_world: file.talk_pauses_world,
        })
    }
}

/// Папка проекта, в котором лежит файл `file`: ближайшая папка выше него с файлом
/// [`FILE`]. От неё считаются пути проекта (например, уровень в выходе, Пр.2).
pub fn root_of(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .find(|dir| dir.join(FILE).is_file())
        .map(Path::to_path_buf)
}

/// Разбирает текст `project.ron`.
pub fn parse(text: &str) -> Result<ProjectFile, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}

/// Первая сцена: названная в проекте, иначе [`DEFAULT_SCENE`], иначе первый по имени лист
/// в папке `scenes`.
fn first_scene(dir: &Path, named: Option<&str>) -> Result<(PathBuf, SceneKind), String> {
    if let Some(rel) = named.map(str::trim).filter(|r| !r.is_empty()) {
        let path = dir.join(rel);
        let Some(kind) = SceneKind::of(&path) else {
            return Err(format!(
                "первая сцена «{rel}»: нужен файл .rscene, .rspace или .rlevel"
            ));
        };
        if !path.is_file() {
            return Err(format!("первая сцена «{rel}»: такого файла в проекте нет"));
        }
        return Ok((path, kind));
    }
    let usual = dir.join(DEFAULT_SCENE);
    if usual.is_file() {
        return Ok((usual, SceneKind::Sheet));
    }
    let mut sheets: Vec<PathBuf> = std::fs::read_dir(dir.join("scenes"))
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && SceneKind::of(p) == Some(SceneKind::Sheet))
                .collect()
        })
        .unwrap_or_default();
    sheets.sort();
    sheets
        .into_iter()
        .next()
        .map(|p| (p, SceneKind::Sheet))
        .ok_or_else(|| {
            format!(
                "в проекте нет сцен: назовите первую в {FILE} (first_scene) или положите лист в папку scenes"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("reyvec-project-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes/3d")).unwrap();
        dir
    }

    /// Дм.8д: демо просит останавливать мир на время разговора.
    #[test]
    fn demo_project_pauses_world_in_talk() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo"));
        let p = Project::open(dir).unwrap();
        assert!(p.talk_pauses_world);
    }

    #[test]
    fn project_names_the_game_and_its_first_scene() {
        let dir = temp("named");
        std::fs::write(dir.join("scenes/3d/hall.rspace"), "").unwrap();
        // Запись редактора (`Some(…)`) и запись от руки без него читаются одинаково.
        for scene in [
            r#"Some("scenes/3d/hall.rspace")"#,
            r#""scenes/3d/hall.rspace""#,
        ] {
            let text = format!(r#"(name: "Кузнец", first_scene: {scene}, engine: "0.1.0")"#);
            std::fs::write(dir.join(FILE), text).unwrap();
            let p = Project::open(&dir).unwrap();
            assert_eq!(p.name, "Кузнец");
            assert!(!p.talk_pauses_world, "без правила мир в разговоре идёт");
            assert_eq!(
                p.first,
                (dir.join("scenes/3d/hall.rspace"), SceneKind::Volume)
            );
        }
    }

    #[test]
    fn folder_with_scenes_is_a_project_too() {
        let dir = temp("plain");
        std::fs::write(dir.join("scenes/b.rscene"), "").unwrap();
        std::fs::write(dir.join("scenes/a.rscene"), "").unwrap();
        let p = Project::open(&dir).unwrap();
        assert!(p.name.starts_with("reyvec-project-plain"), "{}", p.name);
        assert_eq!(p.first, (dir.join("scenes/a.rscene"), SceneKind::Sheet));
        std::fs::write(dir.join(DEFAULT_SCENE), "").unwrap();
        assert_eq!(
            Project::open(&dir).unwrap().first.0,
            dir.join(DEFAULT_SCENE)
        );
    }

    #[test]
    fn problems_are_said_in_words() {
        let dir = temp("bad");
        let no_scenes = Project::open(&dir).unwrap_err();
        assert!(no_scenes.contains("нет сцен"), "{no_scenes}");
        std::fs::write(
            dir.join(FILE),
            r#"(name: "Игра", first_scene: "scenes/x.rscene")"#,
        )
        .unwrap();
        let missing = Project::open(&dir).unwrap_err();
        assert!(missing.contains("такого файла"), "{missing}");
        std::fs::write(
            dir.join(FILE),
            r#"(name: "Игра", first_scene: "ui/hud.rui")"#,
        )
        .unwrap();
        assert!(Project::open(&dir).unwrap_err().contains(".rscene"));
        std::fs::write(dir.join(FILE), "(name: ").unwrap();
        assert!(Project::open(&dir).unwrap_err().contains(FILE));
        assert!(
            Project::open(&dir.join("нет"))
                .unwrap_err()
                .contains("папки проекта нет")
        );
    }

    /// Пример движка в корне репозитория — проект: его открывает `--project`.
    #[test]
    fn engine_example_is_a_project() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let p = Project::open(&root).unwrap();
        assert_eq!(p.name, "Пример движка");
        assert_eq!(p.first.1, SceneKind::Sheet);
    }

    #[test]
    fn root_is_the_nearest_folder_with_a_project_file() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scene = repo.join("scenes/first-room.rscene");
        let root = root_of(&scene).expect("пример — проект");
        assert!(root.join(FILE).is_file());
        assert!(root.join("scenes/first-room.rscene").is_file());
        assert_eq!(root_of(Path::new("/нет/такого/файла.rscene")), None);
    }
}
