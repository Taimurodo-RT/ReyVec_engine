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
    /// Визуальная новелла (Нв.6): имя первого диалога. Тогда «Новая игра» начинает его
    /// сама, без скрипта сцены, а когда сюжет кончился — снова главное меню. Нет в
    /// файле — обычная игра.
    pub novel: Option<String>,
    /// Приложение (витрина UI): вместо уровня и главного меню сразу открывается экран,
    /// окно своего размера. Нет в файле — обычная игра.
    pub app: Option<AppFile>,
    /// Уровень-меню (Кам.3): живой уровень (`.rscene` или `.rspace`) за главным меню,
    /// как в Unreal. Мир в нём идёт, герой стоит; «Новая игра» открывает первую сцену,
    /// выход в главное меню — снова этот уровень. Нет в файле — меню над первой сценой.
    pub menu_scene: Option<String>,
}

/// Запись `app: (…)` в `project.ron`: проект — приложение на одном экране.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct AppFile {
    /// Файл экрана от папки проекта, в папке `ui`: `"ui/kalkulyator.rui"`.
    pub screen: String,
    /// Размер окна при запуске в точках экрана: `(360, 560)`. Нет — как у игры.
    pub size: Option<(u32, u32)>,
    /// Можно ли тянуть окно за край. По умолчанию можно.
    pub resizable: bool,
}

impl Default for AppFile {
    fn default() -> Self {
        Self {
            screen: String::new(),
            size: None,
            resizable: true,
        }
    }
}

/// Приложение открытого проекта.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectApp {
    /// Файл экрана от папки `ui` проекта: `"kalkulyator.rui"`.
    pub screen: String,
    /// Размер окна при запуске; `None` — как у игры.
    pub size: Option<[u32; 2]>,
    /// Можно ли тянуть окно за край.
    pub resizable: bool,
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
    /// Первая сцена: полный путь и вид. `None` — у приложения: оно открывается экраном.
    pub first: Option<(PathBuf, SceneKind)>,
    /// Разговор останавливает мир ([`ProjectFile::talk_pauses_world`]).
    pub talk_pauses_world: bool,
    /// Первый диалог новеллы ([`ProjectFile::novel`]).
    pub novel: Option<String>,
    /// Проект — приложение: открывается сразу экран ([`ProjectFile::app`]).
    pub app: Option<ProjectApp>,
    /// Уровень-меню за главным меню ([`ProjectFile::menu_scene`]): полный путь и вид.
    pub menu: Option<(PathBuf, SceneKind)>,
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
        let app = file.app.as_ref().map(|a| app_of(dir, a)).transpose()?;
        // Приложение открывается экраном: сцена ему не нужна, даже названная.
        let first = match app {
            Some(_) => None,
            None => Some(first_scene(dir, file.first_scene.as_deref())?),
        };
        let menu = match (&app, file.menu_scene.as_deref().map(str::trim)) {
            (None, Some(rel)) if !rel.is_empty() => Some(menu_scene(dir, rel)?),
            _ => None,
        };
        Ok(Self {
            dir: dir.to_owned(),
            name,
            first,
            menu,
            talk_pauses_world: file.talk_pauses_world,
            novel: file
                .novel
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned),
            app,
        })
    }
}

/// Уровень-меню из записи `menu_scene`: лист или объём, который есть в проекте.
fn menu_scene(dir: &Path, rel: &str) -> Result<(PathBuf, SceneKind), String> {
    let path = dir.join(rel);
    match SceneKind::of(&path) {
        Some(kind @ (SceneKind::Sheet | SceneKind::Volume)) if path.is_file() => Ok((path, kind)),
        Some(SceneKind::Sheet | SceneKind::Volume) => {
            Err(format!("уровень-меню «{rel}»: такого файла в проекте нет"))
        }
        _ => Err(format!(
            "уровень-меню «{rel}»: нужен файл .rscene или .rspace"
        )),
    }
}

/// Приложение из записи `app`: экран — файл `.rui` в папке `ui` проекта.
fn app_of(dir: &Path, app: &AppFile) -> Result<ProjectApp, String> {
    let rel = app.screen.trim().replace('\\', "/");
    let Some(screen) = rel.strip_prefix("ui/").filter(|s| s.ends_with(".rui")) else {
        return Err(format!(
            "приложение: экран «{rel}» — нужен файл .rui в папке ui, например \"ui/glavnyj.rui\""
        ));
    };
    if !dir.join(&rel).is_file() {
        return Err(format!(
            "приложение: экрана «{rel}» в проекте нет — положите его в папку ui"
        ));
    }
    if let Some((w, h)) = app.size
        && (w < 100 || h < 100 || w > 8192 || h > 8192)
    {
        return Err(format!(
            "приложение: размер окна ({w}, {h}) — нужно от 100 до 8192 точек"
        ));
    }
    Ok(ProjectApp {
        screen: screen.to_owned(),
        size: app.size.map(|(w, h)| [w, h]),
        resizable: app.resizable,
    })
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

    /// Нв.10: демо-новелла начинает главу сама и лежит на пустой сцене.
    #[test]
    fn novella_project_starts_its_chapter() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/novella"));
        let p = Project::open(dir).unwrap();
        assert_eq!(p.novel.as_deref(), Some("glava1"));
        assert!(dir.join("scenes/novella.rscene").is_file());
    }

    /// Кам.3: уровень-меню читается, если файл есть и это лист или объём.
    #[test]
    fn menu_scene_is_read_and_checked() {
        let dir = temp("menu");
        std::fs::write(dir.join("scenes/a.rscene"), "()").unwrap();
        std::fs::write(dir.join("scenes/3d/menyu.rspace"), "()").unwrap();
        let open = |menu: &str| {
            std::fs::write(
                dir.join(FILE),
                format!(r#"(name: "И", first_scene: "scenes/a.rscene", menu_scene: {menu})"#),
            )
            .unwrap();
            Project::open(&dir)
        };
        let p = open(r#""scenes/3d/menyu.rspace""#).unwrap();
        assert_eq!(p.menu.as_ref().map(|m| m.1), Some(SceneKind::Volume));
        assert!(open("\"scenes/net.rspace\"").unwrap_err().contains("нет"));
        assert!(open("\"ui/menu.rui\"").unwrap_err().contains(".rscene"));
        assert!(open("\"\"").unwrap().menu.is_none());
        let _ = std::fs::remove_dir_all(&dir);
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
                Some((dir.join("scenes/3d/hall.rspace"), SceneKind::Volume))
            );
            assert_eq!(p.app, None);
        }
    }

    #[test]
    fn folder_with_scenes_is_a_project_too() {
        let dir = temp("plain");
        std::fs::write(dir.join("scenes/b.rscene"), "").unwrap();
        std::fs::write(dir.join("scenes/a.rscene"), "").unwrap();
        let p = Project::open(&dir).unwrap();
        assert!(p.name.starts_with("reyvec-project-plain"), "{}", p.name);
        assert_eq!(
            p.first,
            Some((dir.join("scenes/a.rscene"), SceneKind::Sheet))
        );
        std::fs::write(dir.join(DEFAULT_SCENE), "").unwrap();
        assert_eq!(
            Project::open(&dir).unwrap().first.unwrap().0,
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

    /// Витрина UI: проект-приложение открывается без сцен, сразу экраном.
    #[test]
    fn app_project_needs_no_scenes() {
        let dir = temp("app");
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(
            dir.join(FILE),
            r#"(name: "Калькулятор", app: (screen: "ui/kalk.rui", size: (360, 560)))"#,
        )
        .unwrap();
        let err = Project::open(&dir).unwrap_err();
        assert!(err.contains("экрана «ui/kalk.rui» в проекте нет"), "{err}");
        std::fs::write(dir.join("ui/kalk.rui"), "screen Main {}").unwrap();
        let p = Project::open(&dir).unwrap();
        assert_eq!(p.first, None);
        assert_eq!(
            p.app,
            Some(ProjectApp {
                screen: "kalk.rui".into(),
                size: Some([360, 560]),
                resizable: true,
            })
        );
        std::fs::write(dir.join(FILE), r#"(app: (screen: "scenes/kalk.rui"))"#).unwrap();
        assert!(Project::open(&dir).unwrap_err().contains("папке ui"));
        std::fs::write(
            dir.join(FILE),
            r#"(app: (screen: "ui/kalk.rui", size: (10, 560)))"#,
        )
        .unwrap();
        assert!(Project::open(&dir).unwrap_err().contains("от 100"));
    }

    /// Пример движка в корне репозитория — проект: его открывает `--project`.
    #[test]
    fn engine_example_is_a_project() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let p = Project::open(&root).unwrap();
        assert_eq!(p.name, "Пример движка");
        assert_eq!(p.first.unwrap().1, SceneKind::Sheet);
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
