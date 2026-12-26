//! Открытая модель: документ, файл, место на подставке и цена программы.

use std::path::{Path, PathBuf};

use reyvec_sdf::Shape3;
use reyvec_sdf::shape3d::{MAX_PROGRAM_WORDS, compile_parts};
use reyvec_shape_doc::{Command, DocError, ShapeDoc};

use crate::stand::Placement;

/// Сколько стоит модель для видеокарты.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cost {
    /// Слов программы во всех деталях.
    pub words: usize,
    /// Деталей-предметов (модель делится на них, если объединение длинное).
    pub parts: usize,
    /// Не собирается в программу — почему.
    pub error: Option<String>,
}

impl Cost {
    pub fn of(shape: &Shape3) -> Self {
        match compile_parts(shape) {
            Ok(parts) => Self {
                words: parts.iter().map(|p| p.words.len()).sum(),
                parts: parts.len(),
                error: None,
            },
            Err(e) => Self {
                error: Some(e.to_string()),
                ..Self::default()
            },
        }
    }

    /// Строка для полосы внизу.
    pub fn text(&self) -> String {
        match &self.error {
            Some(e) => format!("программа не собирается: {e}"),
            None if self.parts > 1 => format!(
                "программа {} слов в {} деталях (в одной не больше {MAX_PROGRAM_WORDS})",
                self.words, self.parts
            ),
            None => format!("программа {} слов из {MAX_PROGRAM_WORDS}", self.words),
        }
    }
}

pub struct Model {
    pub path: PathBuf,
    pub doc: ShapeDoc,
    /// Где стоит на подставке (считается при открытии и по «Вписать»).
    pub at: Placement,
    pub cost: Cost,
    /// Документ поменялся, подставке нужна новая сцена.
    pub changed: bool,
    /// Копия файла до первой записи уже сделана.
    backup_done: bool,
    /// «Соло»: на подставке только этот слой (в файл не пишется).
    pub solo: Option<u32>,
}

impl Model {
    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("не прочитать «{}»: {e}", path.display()))?;
        let doc = ShapeDoc::parse(&text).map_err(|e| format!("«{}»: {e}", path.display()))?;
        let shape = doc.shape();
        Ok(Self {
            path: path.to_path_buf(),
            at: Placement::of(&shape),
            cost: Cost::of(&shape),
            doc,
            changed: true,
            backup_done: false,
            solo: None,
        })
    }

    /// Имя модели для заголовка.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Папка, от которой ищутся `models/` (для `Use` внутри модели): над папкой
    /// `models`, иначе папка файла.
    pub fn root(&self) -> PathBuf {
        let mut dir = self.path.parent();
        while let Some(d) = dir {
            if d.file_name().is_some_and(|n| n == "models") {
                return d.parent().unwrap_or(d).to_path_buf();
            }
            dir = d.parent();
        }
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }

    pub fn set_solo(&mut self, solo: Option<u32>) {
        if self.solo != solo {
            self.solo = solo;
            self.changed = true;
        }
    }

    /// Форма для подставки: вся модель или один слой «соло» (видимый, как добавление).
    pub fn shown(&self) -> reyvec_sdf::Shape3 {
        let one = self
            .solo
            .and_then(|id| self.doc.index_of(id))
            .map(|i| self.doc.edits()[i].clone());
        match one {
            Some(mut e) => {
                e.op = reyvec_sdf::EditOp::Add;
                e.hidden = false;
                reyvec_sdf::Shape3::Stack { edits: vec![e] }
            }
            None => self.doc.shape(),
        }
    }

    pub fn apply(&mut self, cmd: Command) -> Result<u32, DocError> {
        let r = self.doc.apply(cmd);
        self.changed |= r.is_ok();
        r
    }

    /// Отменить; ответ — было ли что отменять.
    pub fn undo(&mut self) -> bool {
        let done = self.doc.undo();
        self.changed |= done;
        done
    }

    /// Повторить отменённое; ответ — было ли что повторять.
    pub fn redo(&mut self) -> bool {
        let done = self.doc.redo();
        self.changed |= done;
        done
    }

    /// Пересчитать цену и место (место — только по просьбе, чтобы модель не прыгала).
    pub fn refresh(&mut self, refit: bool) {
        let shape = self.doc.shape();
        self.cost = Cost::of(&shape);
        if refit {
            self.at = Placement::of(&shape);
        }
    }

    /// Записать файл: сначала во временный рядом, потом на место. Перед первой записью —
    /// копия прежнего файла `.bak` рядом.
    pub fn save(&mut self) -> Result<(), String> {
        if !self.backup_done && self.path.is_file() {
            let bak = backup_path(&self.path);
            std::fs::copy(&self.path, &bak)
                .map_err(|e| format!("не сделать копию «{}»: {e}", bak.display()))?;
            self.backup_done = true;
        }
        write_file(&self.path, &self.doc.text())?;
        self.doc.mark_saved();
        Ok(())
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Записать текст надёжно: временный файл и замена.
pub fn write_file(path: &Path, text: &str) -> Result<(), String> {
    let mut tmp = path.file_name().unwrap_or_default().to_os_string();
    tmp.push(".tmp");
    let tmp = path.with_file_name(tmp);
    std::fs::write(&tmp, text).map_err(|e| format!("не записать «{}»: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("не записать «{}»: {e}", path.display()))
}

/// Текст новой модели: один шар на подставке.
pub const NEW_MODEL: &str = r#"// Модель IsoClay.
(
    format: "reyvec-shape",
    version: 2,
    style: Smooth,
    next_id: 2,
    shape: Stack(edits: [
        (id: 1, name: "Шар", shape: Move(at: (0.0, 0.3, 0.0), shape: Sphere(radius: 0.3))),
    ]),
)
"#;

/// Записать новую модель в папку `dir` под первым свободным именем «модель-N».
pub fn create_new(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("не создать папку «{}»: {e}", dir.display()))?;
    let path = (1..10_000)
        .map(|n| dir.join(format!("модель-{n}{}", reyvec_sdf::shape_model::EXTENSION)))
        .find(|p| !p.exists())
        .ok_or("нет свободного имени")?;
    write_file(&path, NEW_MODEL)?;
    Ok(path)
}

/// Модели в папках `models` (для окна «Открыть»): путь и имя от папки `models`.
pub fn list_models(roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for root in roots {
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            let Ok(list) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in list.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if is_model(&p)
                    || crate::mesh::is_mesh(&p)
                    || crate::import::is_import(&p)
                    || crate::import::is_pack(&p)
                {
                    let name = p
                        .strip_prefix(root)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push((p, name));
                }
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

pub fn is_model(path: &Path) -> bool {
    let name = path.to_string_lossy();
    name.ends_with(reyvec_sdf::shape_model::EXTENSION)
        || name.ends_with(reyvec_sdf::shape_model::OLD_EXTENSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/models")
    }

    #[test]
    fn save_keeps_a_backup_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("isoclay-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        let src = models_dir().join("кузница/ведро.rshape");
        let path = dir.join("models/ведро.rshape");
        std::fs::copy(&src, &path).unwrap();
        let mut m = Model::open(&path).unwrap();
        assert_eq!(m.root(), dir);
        let id = m.doc.edits()[0].id;
        m.apply(Command::Rename {
            id,
            name: "дно".into(),
        })
        .unwrap();
        assert!(m.doc.dirty);
        m.save().unwrap();
        assert!(!m.doc.dirty);
        let bak = std::fs::read_to_string(dir.join("models/ведро.rshape.bak")).unwrap();
        assert_eq!(bak, std::fs::read_to_string(&src).unwrap());
        let again = Model::open(&path).unwrap();
        assert_eq!(again.doc.edits()[0].name, "дно");
        assert_eq!(again.doc.state(), m.doc.state());
        // Вторая запись копию не трогает.
        m.apply(Command::Rename {
            id,
            name: "донце".into(),
        })
        .unwrap();
        m.save().unwrap();
        let bak2 = std::fs::read_to_string(dir.join("models/ведро.rshape.bak")).unwrap();
        assert_eq!(bak2, bak);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn new_model_gets_a_free_name_and_opens() {
        let dir = std::env::temp_dir().join(format!("isoclay-new-{}", std::process::id()));
        let a = create_new(&dir).unwrap();
        let b = create_new(&dir).unwrap();
        assert_ne!(a, b);
        assert!(a.ends_with("модель-1.rshape"));
        let m = Model::open(&b).unwrap();
        assert_eq!(m.doc.edits().len(), 1);
        assert_eq!(m.doc.state().next_id, 2);
        assert!(m.cost.error.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn solo_shows_one_layer_and_is_not_saved() {
        let mut m = Model::open(&models_dir().join("кузница/ведро.rshape")).unwrap();
        m.changed = false;
        let cut = m.doc.edits()[1].clone();
        assert_eq!(cut.op, reyvec_sdf::EditOp::Cut);
        m.set_solo(Some(cut.id));
        assert!(m.changed);
        let reyvec_sdf::Shape3::Stack { edits } = m.shown() else {
            panic!("стопка");
        };
        assert_eq!(edits.len(), 1);
        assert_eq!(
            edits[0].op,
            reyvec_sdf::EditOp::Add,
            "вырез соло виден формой"
        );
        assert!(!m.doc.dirty);
        m.set_solo(None);
        assert_eq!(m.shown(), m.doc.shape());
    }

    #[test]
    fn models_are_listed_by_name() {
        let list = list_models(&[models_dir()]);
        assert!(list.iter().any(|(_, n)| n == "кузница/ведро.rshape"));
        assert!(list.windows(2).all(|w| w[0].1 <= w[1].1));
    }

    #[test]
    fn cost_counts_words_and_reports_long_programs() {
        let m = Model::open(&models_dir().join("кузница/ведро.rshape")).unwrap();
        assert!(m.cost.error.is_none());
        assert!(m.cost.words > 0 && m.cost.parts >= 1);
        assert!(m.cost.text().contains("слов"));
    }
}
