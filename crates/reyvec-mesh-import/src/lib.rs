//! Чужие форматы моделей — в `.glb` (IsoClay, С.9в–г). Движок читает только glTF, поэтому
//! `.fbx`, `.obj` и модели из паков Unity переводятся в него: тот же `.glb`, что
//! показывает просмотр, потом кладётся в проект — вид до и после перевода один.
//!
//! - [`convert_file`] — файл с диска; картинки ищутся рядом с ним;
//! - [`Pack`] — пак Unity `.unitypackage`: список моделей и перевод любой из них;
//! - [`edit`] — правка готового `.glb`: размер, материалы, меньше треугольников;
//! - [`folder`] — рабочая папка пака: все его модели готовыми `.glb`;
//! - [`picture`] — картинки, которых нет в glTF (TGA, TIFF, PSD…), в PNG.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

mod convert;
pub mod edit;
pub mod folder;
mod glb;
pub mod pack;
pub mod picture;

use std::path::{Path, PathBuf};

pub use pack::Pack;

/// Файлы, которые переводит [`convert_file`] (маленькими буквами).
pub const EXTS: &[&str] = &["fbx", "obj"];

/// Готовая модель.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Converted {
    pub glb: Vec<u8>,
    /// Что не перенеслось, словами для человека.
    pub notes: Vec<String>,
}

/// Вид материала, который нашёлся вне самой модели.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Цвет, линейный. `None` — взять из модели.
    pub color: Option<[f32; 3]>,
    /// Файл картинки цвета как есть.
    pub texture: Option<Vec<u8>>,
}

/// Где искать картинки материалов: `material` — имя материала, `slot` — его номер в
/// сетке, `files` — пути картинки,
/// записанные в модели (часто с чужого компьютера).
pub trait Looks {
    fn look(&self, material: &str, slot: usize, files: &[String]) -> Look;
}

pub(crate) fn ext_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Имя файла без папок и окончания, маленькими буквами. Путь мог записать и Windows, и
/// Linux.
pub(crate) fn stem_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |n| n.0).to_lowercase()
}

/// Картинки рядом с файлом модели: в его папке и в соседних папках с текстурами.
struct Beside {
    files: Vec<PathBuf>,
}

impl Beside {
    fn new(model: &Path) -> Self {
        let dir = match model.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut dirs = vec![dir.clone()];
        for base in [Some(dir.as_path()), dir.parent()].into_iter().flatten() {
            for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if ["tex", "map", "image", "material"]
                    .iter()
                    .any(|w| name.contains(w))
                    && entry.path().is_dir()
                {
                    dirs.push(entry.path());
                }
            }
        }
        let files = dirs
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|l| l.flatten().map(|e| e.path()))
            .filter(|p| picture::EXTS.contains(&ext_of(&p.to_string_lossy()).as_str()))
            .collect();
        Self { files }
    }
}

impl Looks for Beside {
    fn look(&self, _material: &str, _slot: usize, files: &[String]) -> Look {
        // Имя без окончания: в модели часто записан .psd, а рядом лежит .png.
        let texture = files
            .iter()
            .map(|f| stem_of(f))
            .find_map(|s| {
                self.files
                    .iter()
                    .find(|p| stem_of(&p.to_string_lossy()) == s)
            })
            .and_then(|p| std::fs::read(p).ok());
        Look {
            color: None,
            texture,
        }
    }
}

/// Файл `.fbx` или `.obj` — в `.glb`.
pub fn convert_file(path: &Path) -> Result<Converted, String> {
    let name = path
        .to_str()
        .ok_or_else(|| format!("«{}»: путь не читается", path.display()))?;
    let scene = ufbx::load_file(name, convert::options(true))
        .map_err(|e| format!("«{}»: не прочитать: {}", path.display(), e.description))?;
    convert::convert(&scene, &Beside::new(path)).map_err(|e| format!("«{}»: {e}", path.display()))
}

/// Содержимое файла `.fbx` или `.obj` — в `.glb`; вид материалов даёт `looks`.
pub fn convert_bytes(data: &[u8], looks: &dyn Looks) -> Result<Converted, String> {
    let scene = ufbx::load_memory(data, convert::options(false))
        .map_err(|e| format!("не прочитать: {}", e.description))?;
    convert::convert(&scene, looks)
}
