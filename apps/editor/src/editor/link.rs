//! Ссылка «файл + место» и «назад / вперёд» (К.4, `docs/editor-growth.md`).
//!
//! Вкладка не открывает соседа сама: она отдаёт каркасу [`Link`] (`Request::Go`), а каркас
//! по виду файла ([`opens`]) решает, какая вкладка его покажет. Так любой инструмент ведёт
//! в любой другой без ручных пар «схема сюжета → уровень», «проводник → таблица».
//!
//! «Назад / вперёд» ([`Nav`]) — как в браузере: каркас каждый кадр сообщает, где сейчас
//! (вкладка и её файл), а смена вкладки или файла — новое место в истории.

use std::path::{Path, PathBuf};

use super::assets::{PREFABS, is_space_scene};
use super::project_files::ROOTS;
use super::shapes::is_shape;

/// Место внутри файла.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum At {
    /// Файл целиком.
    File,
    /// Строка (с 1): скрипт, текст экрана.
    Line(usize),
    /// Что-то по имени: предмет сцены, строка таблицы, карточка диалога, блок экрана.
    Name(String),
}

/// Ссылка «файл + место»: `scripts/door.luau:12`, `data/eda.rtable#yabloko`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    /// Полный путь файла.
    pub file: PathBuf,
    pub at: At,
}

impl Link {
    pub(crate) fn file(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            at: At::File,
        }
    }

    pub(crate) fn line(file: impl Into<PathBuf>, line: usize) -> Self {
        Self {
            file: file.into(),
            at: At::Line(line.max(1)),
        }
    }

    pub(crate) fn named(file: impl Into<PathBuf>, name: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            at: At::Name(name.into()),
        }
    }

    /// Ссылка текстом, путь от папки проекта: `scenes/room.ron#Ящик`, `scripts/a.luau:12`.
    /// Файл полки движка — `engine:/fonts/x.ttf` (Дв.4), как его пишут сцены и экраны.
    pub(crate) fn text(&self, project: Option<&Path>) -> String {
        let shelf = super::project_files::shelf_root()
            .and_then(|s| self.file.strip_prefix(s).ok().map(Path::to_path_buf));
        if let Some(rest) = shelf {
            let rest = rest.to_string_lossy().replace('\\', "/");
            return self.with_at(format!("{}{rest}", reyvec_files::ENGINE_PREFIX));
        }
        let rel = project
            .and_then(|p| self.file.strip_prefix(p).ok())
            .unwrap_or(&self.file);
        self.with_at(rel.to_string_lossy().replace('\\', "/"))
    }

    /// Путь `rel` и место внутри файла: `a.luau:12`, `b.ron#Ящик`.
    fn with_at(&self, rel: String) -> String {
        match &self.at {
            At::File => rel,
            At::Line(n) => format!("{rel}:{n}"),
            At::Name(n) => format!("{rel}#{n}"),
        }
    }

    /// Ссылка из текста [`Self::text`]: путь от папки проекта (или полный). Нужна
    /// указателю ссылок (К.4б); пока — только тестам.
    #[cfg(test)]
    pub(crate) fn parse(text: &str, project: Option<&Path>) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let (path, at) = if let Some((p, name)) = text.split_once('#') {
            (p, At::Name(name.to_owned()))
        } else if let Some((p, n)) = text.rsplit_once(':')
            && let Ok(n) = n.parse::<usize>()
        {
            (p, At::Line(n.max(1)))
        } else {
            (text, At::File)
        };
        if let Some(file) = super::project_files::engine_file(path) {
            return Some(Self { file, at });
        }
        let path = Path::new(path);
        let file = match project {
            Some(p) if path.is_relative() => p.join(path),
            _ => path.to_path_buf(),
        };
        Some(Self { file, at })
    }

    /// Тот же файл (место внутри не считается).
    pub(crate) fn same_file(&self, other: &Link) -> bool {
        self.file == other.file
    }
}

/// Какая вкладка показывает файл.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opens {
    /// Уровень (сцена 2D или 3D) — «Мир».
    Level,
    /// Модель — редактор моделей «Ассетов».
    Shape,
    /// Скрипт — редактор кода «Ассетов».
    Script,
    /// Таблица `data/` — «Данные».
    Table,
    /// Экран игры `.rui` — «Интерфейс».
    Screen,
    /// Заметка `story/` — «Сюжет».
    Story,
    /// Остальное — программой Windows.
    System,
}

/// Кто откроет файл `path` проекта `project`.
pub(crate) fn opens(path: &Path, project: Option<&Path>) -> Opens {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let under = |dir: &str| project.is_some_and(|p| path.starts_with(p.join(dir)));
    let prefab = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|p| p == PREFABS);
    let game = super::ext::is_game_text(path);
    if name.ends_with(".luau") || name.ends_with(".rlogic") {
        Opens::Script
    } else if reyvec_ui::EXTENSIONS
        .iter()
        .any(|e| name.ends_with(&format!(".{e}")))
    {
        // Экраны, темы `.ruit` и стили `.ruis` (И.14г) — «Интерфейс».
        Opens::Screen
    } else if is_shape(&name) {
        Opens::Shape
    } else if game && under(ROOTS[2]) {
        Opens::Table
    } else if (game || name.ends_with(".md")) && under("story") {
        Opens::Story
    } else if game && !prefab && (is_scene_2d(path) || is_space_scene(path)) {
        Opens::Level
    } else {
        Opens::System
    }
}

/// Файл — сцена 2D.
fn is_scene_2d(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| t.contains("\"reyvec-scene\""))
}

/// Где редактор сейчас: вкладка (номер пространства) и её файл с местом.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub workspace: usize,
    pub link: Option<Link>,
}

impl Spot {
    /// Другое место для истории: другая вкладка или другой файл (строка внутри — нет).
    fn moved_from(&self, other: &Spot) -> bool {
        self.workspace != other.workspace
            || match (&self.link, &other.link) {
                (Some(a), Some(b)) => !a.same_file(b),
                (None, None) => false,
                _ => true,
            }
    }
}

/// Сколько мест помнит «назад».
const DEPTH: usize = 50;
/// Сколько кадров ждать, пока вкладка дойдёт до места, куда вернулись (уровень грузится).
const SETTLE: u32 = 30;

/// «Назад / вперёд» по местам, где был, через все вкладки.
#[derive(Default)]
pub(crate) struct Nav {
    back: Vec<Spot>,
    forward: Vec<Spot>,
    now: Option<Spot>,
    /// Куда вернулись и сколько кадров ещё ждать, пока там окажемся.
    going: Option<(Spot, u32)>,
}

impl Nav {
    /// Каркас каждый кадр сообщает, где сейчас. Ушли в другую вкладку или файл — прежнее
    /// место уходит в «назад».
    pub(crate) fn observe(&mut self, here: Spot) {
        if let Some((target, frames)) = self.going.take() {
            if here.moved_from(&target) && frames > 0 {
                self.going = Some((target, frames - 1));
                return;
            }
            self.now = Some(here);
            return;
        }
        match self.now.as_mut() {
            Some(now) if !here.moved_from(now) => *now = here,
            Some(now) => {
                let prev = std::mem::replace(now, here);
                self.back.push(prev);
                if self.back.len() > DEPTH {
                    self.back.remove(0);
                }
                self.forward.clear();
            }
            None => self.now = Some(here),
        }
    }

    pub(crate) fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(crate) fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Назад: куда вернуться (каркас открывает это место).
    pub(crate) fn back(&mut self) -> Option<Spot> {
        let to = self.back.pop()?;
        if let Some(now) = self.now.take() {
            self.forward.push(now);
        }
        Some(self.go(to))
    }

    /// Вперёд: обратно туда, откуда ушли «назад».
    pub(crate) fn forward(&mut self) -> Option<Spot> {
        let to = self.forward.pop()?;
        if let Some(now) = self.now.take() {
            self.back.push(now);
        }
        Some(self.go(to))
    }

    fn go(&mut self, to: Spot) -> Spot {
        self.now = Some(to.clone());
        self.going = Some((to.clone(), SETTLE));
        to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_text_roundtrip() {
        let p = Path::new("/proj");
        for text in [
            "scripts/door.luau:12",
            "data/eda.rtable#yabloko",
            "scenes/room.ron#Ящик",
            "ui/main.rui",
        ] {
            let l = Link::parse(text, Some(p)).unwrap();
            assert!(l.file.starts_with(p));
            assert_eq!(l.text(Some(p)), text);
        }
        assert_eq!(
            Link::parse("a.luau:7", None).unwrap(),
            Link::line("a.luau", 7)
        );
        assert!(Link::parse("  ", None).is_none());
    }

    #[test]
    fn files_go_to_their_tabs() {
        let dir = std::env::temp_dir().join(format!("reyvec-link-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let level = dir.join("scenes/room.ron");
        std::fs::write(&level, "(format: \"reyvec-scene\")").unwrap();
        let p = Some(dir.as_path());
        assert_eq!(opens(&level, p), Opens::Level);
        assert_eq!(opens(&dir.join("data/eda.rtable"), p), Opens::Table);
        assert_eq!(opens(&dir.join("story/dialogs/a.ron"), p), Opens::Story);
        assert_eq!(opens(&dir.join("story/notes/Кузня.md"), p), Opens::Story);
        assert_eq!(opens(&dir.join("scripts/a.luau"), p), Opens::Script);
        assert_eq!(opens(&dir.join("scripts/a.rlogic"), p), Opens::Script);
        assert_eq!(opens(&dir.join("ui/main.rui"), p), Opens::Screen);
        assert_eq!(opens(&dir.join("assets/m.shape.ron"), p), Opens::Shape);
        assert_eq!(opens(&dir.join("assets/a.png"), p), Opens::System);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn spot(ws: usize, file: Option<&str>, line: usize) -> Spot {
        Spot {
            workspace: ws,
            link: file.map(|f| Link::line(f, line)),
        }
    }

    /// Смена вкладки или файла — новое место; строка внутри файла — нет. Назад, вперёд,
    /// новое место стирает «вперёд»; пока вкладка идёт к месту, промежуточные кадры не
    /// пишутся в историю.
    #[test]
    fn back_and_forward_like_a_browser() {
        let mut n = Nav::default();
        n.observe(spot(0, Some("a.ron"), 1));
        n.observe(spot(0, Some("a.ron"), 5));
        assert!(!n.can_back(), "строка внутри файла — не новое место");
        n.observe(spot(1, None, 1));
        n.observe(spot(2, Some("b.luau"), 3));
        assert_eq!(n.back(), Some(spot(1, None, 1)));
        // Вкладка ещё не дошла: кадр со старым местом не считается.
        n.observe(spot(2, Some("b.luau"), 3));
        n.observe(spot(1, None, 1));
        assert_eq!(
            n.back(),
            Some(spot(0, Some("a.ron"), 5)),
            "с последней строкой"
        );
        n.observe(spot(0, Some("a.ron"), 5));
        assert!(!n.can_back());
        assert_eq!(n.forward(), Some(spot(1, None, 1)));
        n.observe(spot(1, None, 1));
        n.observe(spot(3, Some("c.rui"), 1));
        assert!(!n.can_forward(), "новое место стирает «вперёд»");
        assert!(n.can_back());
    }
}
