//! Заметки на карте уровня (тред «режим бога»): «тут поправить прыжок», «сюда сундук».
//!
//! Заметка — точка уровня и текст. Все заметки проекта лежат одним файлом
//! [`FILE`] в корне проекта, чтобы их видели все уровни и чтобы список заметок
//! («Заметки» над сценой) открывал нужный уровень на нужном месте. Игра этот файл
//! не читает: заметки — только для того, кто строит уровень.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Файл заметок в корне проекта.
pub(crate) const FILE: &str = "zametki.ron";
const FORMAT: &str = "reyvec-notes";
const VERSION: u32 = 1;

/// Одна заметка.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Note {
    /// Номер заметки в проекте (не меняется, когда другие удаляют).
    pub id: u64,
    /// Уровень: путь от корня проекта через «/».
    pub level: String,
    /// Точка уровня (координаты сцены).
    pub at: [f64; 2],
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Serialize, Deserialize)]
struct NotesFile {
    format: String,
    version: u32,
    notes: Vec<Note>,
}

/// Заметки открытого проекта.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    root: Option<PathBuf>,
    pub list: Vec<Note>,
    /// Ошибка чтения или записи файла: её видно в списке заметок.
    pub problem: Option<String>,
}

impl Notes {
    /// Заметки проекта `root` (файла нет — пустой список).
    pub(crate) fn load(root: &Path) -> Self {
        let mut notes = Self {
            root: Some(root.to_path_buf()),
            ..Self::default()
        };
        let path = root.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => match parse(&text) {
                Ok(list) => notes.list = list,
                Err(e) => notes.problem = Some(format!("{FILE}: {e}")),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => notes.problem = Some(format!("{FILE}: {e}")),
        }
        notes
    }

    /// Проект этих заметок.
    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Имя уровня для заметки: путь файла от корня проекта через «/».
    pub(crate) fn level_key(&self, level: &Path) -> Option<String> {
        let rel = level.strip_prefix(self.root.as_deref()?).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        Some(parts.join("/"))
    }

    /// Файл уровня заметки.
    pub(crate) fn level_path(&self, note: &Note) -> Option<PathBuf> {
        Some(self.root.as_deref()?.join(&note.level))
    }

    /// Новая заметка; её номер.
    pub(crate) fn add(&mut self, level: String, at: [f64; 2], text: String) -> u64 {
        let id = self.list.iter().map(|n| n.id).max().map_or(1, |m| m + 1);
        self.list.push(Note {
            id,
            level,
            at,
            text,
            done: false,
        });
        id
    }

    pub(crate) fn get_mut(&mut self, id: u64) -> Option<&mut Note> {
        self.list.iter_mut().find(|n| n.id == id)
    }

    pub(crate) fn remove(&mut self, id: u64) {
        self.list.retain(|n| n.id != id);
    }

    /// Заметки уровня.
    pub(crate) fn on_level<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Note> + 'a {
        self.list.iter().filter(move |n| n.level == key)
    }

    /// Сколько заметок ещё не сделано.
    pub(crate) fn open_count(&self) -> usize {
        self.list.iter().filter(|n| !n.done).count()
    }

    /// Записать файл. Заметок не осталось — файл удаляется, чтобы не лежал пустой.
    pub(crate) fn save(&mut self) {
        let Some(root) = &self.root else {
            return;
        };
        let path = root.join(FILE);
        let result = if self.list.is_empty() {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        } else {
            super::disk::write_soon(&path, to_text(&self.list)).map_err(|e| e.to_string())
        };
        self.problem = result.err().map(|e| format!("{FILE}: {e}"));
    }
}

fn parse(text: &str) -> Result<Vec<Note>, String> {
    let file: NotesFile = ron::from_str(text).map_err(|e| e.to_string())?;
    if file.format != FORMAT {
        return Err(format!("не файл заметок (format «{}»)", file.format));
    }
    if file.version > VERSION {
        return Err(format!(
            "версия {} новее редактора ({VERSION})",
            file.version
        ));
    }
    Ok(file.notes)
}

fn to_text(list: &[Note]) -> String {
    let file = NotesFile {
        format: FORMAT.into(),
        version: VERSION,
        notes: list.to_vec(),
    };
    let pretty = ron::ser::PrettyConfig::new().struct_names(false);
    let body = ron::ser::to_string_pretty(&file, pretty).unwrap_or_default();
    format!(
        "// Заметки на карте уровней (редактор: правая кнопка по сцене → «Заметка здесь»).\n\
         // Игра этот файл не читает.\n{body}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-notes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        dir
    }

    #[test]
    fn notes_live_in_one_file_of_the_project() {
        let root = folder("file");
        let mut notes = Notes::load(&root);
        assert!(notes.list.is_empty() && notes.problem.is_none());
        let level = notes
            .level_key(&root.join("scenes").join("les-1.rscene"))
            .unwrap();
        assert_eq!(level, "scenes/les-1.rscene");
        let a = notes.add(level.clone(), [1.5, -0.25], "прыжок длинный".into());
        let b = notes.add("scenes/les-2.rscene".into(), [0.0, 0.0], "сундук".into());
        assert_ne!(a, b);
        notes.get_mut(a).unwrap().done = true;
        notes.save();
        assert!(notes.problem.is_none(), "{:?}", notes.problem);

        let again = Notes::load(&root);
        assert_eq!(again.list, notes.list);
        assert_eq!(again.on_level(&level).count(), 1);
        assert_eq!(again.open_count(), 1);
        assert_eq!(
            again.level_path(&again.list[1]).unwrap(),
            root.join("scenes/les-2.rscene")
        );

        // Новый номер больше всех прежних, даже после удаления.
        notes.remove(a);
        let c = notes.add(level, [0.0, 0.0], String::new());
        assert!(c > b);
        notes.remove(b);
        notes.remove(c);
        notes.save();
        assert!(!root.join(FILE).exists(), "пустой файл не остаётся");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn broken_file_is_a_problem_not_a_crash() {
        let root = folder("broken");
        std::fs::write(
            root.join(FILE),
            "(format: \"чужое\", version: 1, notes: [])",
        )
        .unwrap();
        let notes = Notes::load(&root);
        assert!(notes.list.is_empty());
        assert!(notes.problem.unwrap().contains("чужое"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
