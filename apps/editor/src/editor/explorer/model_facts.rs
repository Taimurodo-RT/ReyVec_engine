//! Что движок возьмёт из файла модели `.glb` / `.gltf`: треугольники, дальние версии
//! (`…_LOD1`…`_LOD3`), формы столкновений (`UCX_…`) и точки крепления (`SOCKET_…`) —
//! строками в свойствах «Ассетов».
//! Их делают в IsoClay (карточка «Дальние версии и столкновения») или в Blender по тем
//! же именам, что у Unreal и Unity.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::Ui;

use super::details::fact;
use super::*;

/// Сводка модели из файла.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ModelFacts {
    pub triangles: usize,
    /// Треугольников в каждой дальней версии, по порядку.
    pub lods: Vec<usize>,
    /// Сколько выпуклых оболочек для столкновений.
    pub hulls: usize,
    /// Имена точек крепления.
    pub sockets: Vec<String>,
}

/// Последняя прочитанная сводка: файл, его время, ответ.
pub(super) type FactsCache = Option<(PathBuf, Option<SystemTime>, Result<ModelFacts, String>)>;

pub(super) fn is_model_file(path: &Path) -> bool {
    let name = pf::file_name(path).to_lowercase();
    name.ends_with(".glb") || name.ends_with(".gltf")
}

/// Прочитать сводку (ось «вверх» и размер из записки импорта не важны: только счёт).
pub(super) fn read(path: &Path) -> Result<ModelFacts, String> {
    let model = reyvec_sdf::model3d::load_turned(path, 1.0, false)?;
    let count = |parts: &[reyvec_sdf::model3d::ModelPart]| -> usize {
        parts.iter().map(|p| p.triangles.len()).sum()
    };
    Ok(ModelFacts {
        triangles: model.triangle_count(),
        lods: model.lods.iter().map(|l| count(l)).collect(),
        hulls: model.hulls.len(),
        sockets: model.sockets.keys().cloned().collect(),
    })
}

/// Строки свойств: «Дальние версии», «Столкновения».
pub(super) fn lines(f: &ModelFacts) -> Vec<(&'static str, String)> {
    let mut out = vec![("Треугольников", spaced(f.triangles))];
    let lods = match f.lods.as_slice() {
        [] => "нет: вдали та же модель".to_string(),
        l => {
            let list: Vec<String> = l.iter().map(|n| spaced(*n)).collect();
            format!("{}: {} треуг.", l.len(), list.join(", "))
        }
    };
    out.push(("Дальние версии", lods));
    let hulls = match f.hulls {
        0 => "нет: твёрдость задаёт сцена".to_string(),
        1 => "1 выпуклая оболочка".to_string(),
        n => format!("{n} выпуклых оболочек"),
    };
    out.push(("Столкновения", hulls));
    let sockets = match f.sockets.as_slice() {
        [] => "нет".to_string(),
        s if s.len() <= 4 => format!("{}: {}", s.len(), s.join(", ")),
        s => format!("{}: {}, …", s.len(), s[..3].join(", ")),
    };
    out.push(("Точки крепления", sockets));
    out
}

/// 12345 → «12 345».
fn spaced(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

impl Explorer {
    pub(super) fn model_facts(&mut self, ui: &mut Ui, item: &Item) {
        if item.folder || !is_model_file(&item.path) {
            return;
        }
        let fresh = self
            .model_facts
            .as_ref()
            .is_some_and(|(p, t, _)| p == &item.path && *t == item.modified);
        if !fresh {
            self.model_facts = Some((item.path.clone(), item.modified, read(&item.path)));
        }
        match &self.model_facts {
            Some((_, _, Ok(f))) => {
                for (name, value) in lines(f) {
                    fact(ui, name, &value);
                }
            }
            Some((_, _, Err(e))) => fact(ui, "Модель", &format!("не читается: {e}")),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel)
    }

    #[test]
    fn far_versions_and_collisions_are_counted() {
        let f = read(&repo("scenes/3d/models/machine-lod.glb")).unwrap();
        assert_eq!(f.triangles, 212);
        assert_eq!(f.lods, vec![106, 56]);
        assert_eq!(f.hulls, 6);
        let l = lines(&f);
        assert_eq!(l[1].1, "2: 106, 56 треуг.");
        assert_eq!(l[2].1, "6 выпуклых оболочек");
        let plain = read(&repo("scenes/3d/models/crate.glb")).unwrap();
        assert!(plain.lods.is_empty() && plain.hulls == 0);
        assert_eq!(lines(&plain)[1].1, "нет: вдали та же модель");
        assert_eq!(lines(&plain)[3].1, "нет");
        let with = read(&repo("scenes/3d/models/ящик-с-точками.glb")).unwrap();
        assert!(!with.sockets.is_empty());
        assert!(
            lines(&with)[3]
                .1
                .starts_with(&with.sockets.len().to_string())
        );
    }

    #[test]
    fn big_numbers_are_spaced() {
        assert_eq!(spaced(212), "212");
        assert_eq!(spaced(12345), "12\u{a0}345");
        assert_eq!(spaced(1234567), "1\u{a0}234\u{a0}567");
    }
}
