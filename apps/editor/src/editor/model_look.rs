//! Что движок взял из материалов файла glTF (Пд.9, после Мк.1): прозрачность-вырез,
//! карта рельефа, металл, шероховатость и свечение по каждому материалу, и чего не взял.
//! Только показ: правят это в программе, где модель сделана.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Материал модели, как его видит движок.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub name: String,
    /// Цвет (линейный).
    pub color: [f32; 3],
    pub texture: bool,
    /// Порог выреза по прозрачности (листья, решётки).
    pub cutout: Option<f32>,
    pub normal_map: bool,
    pub rough: f32,
    pub metal: f32,
    pub emissive: [f32; 3],
}

/// Материалы модели и записи о том, что движок не взял.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Looks {
    pub materials: Vec<Look>,
    pub notes: Vec<String>,
    /// Ошибка чтения файла.
    pub error: Option<String>,
}

type Cache = HashMap<PathBuf, (Option<SystemTime>, Looks)>;

thread_local! {
    static LOOKS: RefCell<Cache> = RefCell::new(HashMap::new());
}

/// Материалы модели `file` (путь как в сцене) из папки проекта `dir`; читается один раз,
/// пока файл не поменялся.
pub(crate) fn gltf_looks(dir: &Path, file: &str) -> Looks {
    let path = reyvec_files::path_of(Some(dir), file);
    let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    LOOKS.with(|c| {
        if let Some((t, l)) = c.borrow().get(&path)
            && *t == time
        {
            return l.clone();
        }
        let l = read(&path);
        c.borrow_mut().insert(path, (time, l.clone()));
        l
    })
}

fn read(path: &Path) -> Looks {
    let model = match reyvec_sdf::model3d::load(path, 1.0) {
        Ok(m) => m,
        Err(e) => {
            return Looks {
                error: Some(e),
                ..Default::default()
            };
        }
    };
    let mut materials: Vec<Look> = Vec::new();
    for p in &model.parts {
        if materials.iter().any(|m| m.name == p.material) {
            continue;
        }
        materials.push(Look {
            name: p.material.clone(),
            color: p.color,
            texture: p.texture.is_some(),
            cutout: p.cutout,
            normal_map: p.normal_map.is_some(),
            rough: p.rough,
            metal: p.metal,
            emissive: p.emissive,
        });
    }
    Looks {
        materials,
        notes: model.notes,
        error: None,
    }
}

impl Look {
    /// Коротко по-русски: «текстура, вырез 0.5, рельеф, металл 100 %, светится».
    pub(crate) fn summary(&self) -> String {
        let mut out = Vec::new();
        if self.texture {
            out.push("текстура".to_owned());
        }
        if let Some(c) = self.cutout {
            out.push(format!("вырез по прозрачности {c:.2}"));
        }
        if self.normal_map {
            out.push("рельеф".to_owned());
        }
        if self.metal > 0.0 {
            out.push(format!("металл {:.0} %", self.metal * 100.0));
        }
        out.push(format!("шероховатость {:.0} %", self.rough * 100.0));
        if self.emissive.iter().any(|&e| e > 0.0) {
            out.push("светится".to_owned());
        }
        out.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пд.9: листва из примера движка — вырез по прозрачности виден в свойствах модели.
    #[test]
    fn foliage_shows_cutout() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let l = gltf_looks(&root, "scenes/3d/models/foliage.glb");
        assert!(l.error.is_none(), "{:?}", l.error);
        assert!(!l.materials.is_empty());
        assert!(
            l.materials.iter().any(|m| m.cutout.is_some()),
            "{:?}",
            l.materials
        );
        assert!(l.materials.iter().any(|m| m.summary().contains("вырез")));
        let bad = gltf_looks(&root, "scenes/3d/models/нет.glb");
        assert!(bad.error.is_some());
    }
}
