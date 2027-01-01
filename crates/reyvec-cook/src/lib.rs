//! Кукер моделей IsoClay (С.3в): файл модели → готовая модель `.rmodel` и отчёт.
//!
//! Кукер читает модель со всеми моделями, на которые она ссылается (`Use`), собирает
//! программы деталей тем же кодом, что и движок (`compile_parts`), строит сетку для режима
//! «треугольники» и проверяет её против точного поля. Один код работает в консольной
//! программе `reyvec-cook`, а позже — в IsoClay в фоне и в CI.
//!
//! Версия 1 — без выбора представления: в готовой модели всегда программы и сетка.
//! Глина (`Clay`) и поля слоя пока не пекутся — кукер говорит об этом словами.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use std::path::{Path, PathBuf};
use std::time::Instant;

use reyvec_sdf::model_live::read_model_text;
use reyvec_sdf::rmodel::{CookedPart, RModel, hash_sources};
use reyvec_sdf::shape_mesh::{MeshSettings, ShapeMesh, mesh_program};
use reyvec_sdf::shape_model::{EXTENSION, OLD_EXTENSION, Resolver, is_model_file};
use reyvec_sdf::shape3d::{MAX_PROGRAM_WORDS, Shape3, compile_parts};

/// Что кукер узнал о модели.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Имя модели в `Use` (`кузница/ведро`).
    pub name: String,
    /// Деталей и слов программы во всех деталях.
    pub parts: usize,
    pub words: usize,
    /// Самая длинная деталь, слов (в одной программе не больше [`MAX_PROGRAM_WORDS`]).
    pub longest: usize,
    pub triangles: usize,
    /// Наибольшее отклонение сетки от поверхности, мм.
    pub mesh_error_mm: f32,
    /// Сколько собиралась, мс, и сколько байт готовая модель.
    pub ms: f64,
    pub bytes: usize,
}

impl Report {
    /// Строка для человека.
    pub fn line(&self) -> String {
        format!(
            "{}: деталей {}, слов {} (самая длинная {} из {MAX_PROGRAM_WORDS}), \
             треугольников {}, сетка отходит до {:.1} мм, {:.0} мс, {} КБ",
            self.name,
            self.parts,
            self.words,
            self.longest,
            self.triangles,
            self.mesh_error_mm,
            self.ms,
            self.bytes.div_ceil(1024)
        )
    }
}

/// Готовая модель и отчёт.
#[derive(Clone, Debug)]
pub struct Cooked {
    pub model: RModel,
    pub report: Report,
}

/// Где искать модель и как её назвать в `Use`: папка, в которой лежит `models`, и путь
/// внутри `models` без окончания (`кузница/ведро`).
pub fn model_name(path: &Path) -> Option<(PathBuf, String)> {
    let file = path.file_name()?.to_str()?;
    let stem = file
        .strip_suffix(EXTENSION)
        .or_else(|| file.strip_suffix(OLD_EXTENSION))?;
    let mut parts = vec![stem.to_owned()];
    let mut dir = path.parent()?;
    loop {
        let name = dir.file_name()?.to_str()?;
        if name == "models" {
            parts.reverse();
            return Some((dir.parent()?.to_owned(), parts.join("/")));
        }
        parts.push(name.to_owned());
        dir = dir.parent()?;
    }
}

/// Куда кладётся готовая модель: рядом с исходником, `ведро.rshape` → `ведро.rmodel`.
pub fn output_path(source: &Path) -> PathBuf {
    let file = source
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or_default();
    let stem = file
        .strip_suffix(EXTENSION)
        .or_else(|| file.strip_suffix(OLD_EXTENSION))
        .unwrap_or(file);
    source.with_file_name(format!("{stem}{}", reyvec_sdf::rmodel::EXTENSION))
}

/// Отпечаток исходника модели по пути: её текст и тексты моделей, на которые она
/// ссылается. Ошибка — модель не читается.
pub fn source_hash(path: &Path) -> Result<u64, String> {
    Ok(resolve(path)?.1)
}

/// Дерево модели со всеми ссылками, отпечаток исходника и материалы.
fn resolve(
    path: &Path,
) -> Result<(Shape3, u64, Vec<reyvec_sdf::material_file::MaterialEntry>), String> {
    let (root, name) = model_name(path).ok_or_else(|| {
        format!(
            "{}: файл модели (*.rshape) должен лежать в папке models",
            path.display()
        )
    })?;
    let mut shape = Shape3::Use {
        model: name,
        params: Default::default(),
        state: String::new(),
        wear: 0.0,
        wear_seed: 0,
        burnt: 0.0,
    };
    let mut materials = Vec::new();
    let files = {
        let mut resolver = Resolver::new(Some(&root), &mut materials);
        resolver.resolve(&mut shape)?;
        resolver.files
    };
    // Модели — текстом (с черновиком IsoClay, как их читает движок), глина — байтами.
    let read = |f: &PathBuf| {
        let model = f
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_model_file);
        if model {
            read_model_text(f).map(String::into_bytes)
        } else {
            std::fs::read(f)
        }
        .map_err(|e| format!("{}: {e}", f.display()))
    };
    let sources = files.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let hash = hash_sources(sources.iter().map(Vec::as_slice));
    Ok((shape, hash, materials))
}

/// Собрать готовую модель из файла `path`.
pub fn cook(path: &Path) -> Result<Cooked, String> {
    let start = Instant::now();
    let name = model_name(path).map(|(_, n)| n).unwrap_or_default();
    let (shape, source_hash, materials) = resolve(path)?;
    if outside_data(&shape) {
        return Err(format!(
            "{name}: глина и поля слоя в готовую модель пока не попадают"
        ));
    }
    let programs = compile_parts(&shape).map_err(|e| format!("{name}: {e}"))?;
    let parts = programs
        .iter()
        .map(|p| {
            CookedPart::of(p).ok_or_else(|| {
                format!("{name}: глина и поля слоя в готовую модель пока не попадают")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let settings = MeshSettings::default();
    let mut mesh: Option<ShapeMesh> = None;
    let mut mesh_error = 0.0f32;
    for p in &programs {
        let Some(m) = mesh_program(p, &settings) else {
            continue;
        };
        mesh_error = mesh_error.max(m.max_error(p));
        let all = mesh.get_or_insert_with(|| ShapeMesh {
            cell: m.cell,
            ..ShapeMesh::default()
        });
        let base = all.positions.len() as u32;
        all.positions.extend(&m.positions);
        all.normals.extend(&m.normals);
        all.materials.extend(&m.materials);
        all.indices.extend(m.indices.iter().map(|i| i + base));
        all.cell = all.cell.min(m.cell);
    }
    let mut report = Report {
        name,
        parts: parts.len(),
        words: parts.iter().map(|p| p.words.len()).sum(),
        longest: parts.iter().map(|p| p.words.len()).max().unwrap_or(0),
        triangles: mesh.as_ref().map_or(0, ShapeMesh::triangle_count),
        mesh_error_mm: mesh_error * 1000.0,
        ..Report::default()
    };
    let mut model = RModel {
        source_hash,
        materials,
        parts,
        mesh,
        info: String::new(),
    };
    report.ms = start.elapsed().as_secs_f64() * 1000.0;
    model.info = report.line();
    report.bytes = model.to_bytes().len();
    Ok(Cooked { model, report })
}

/// Есть ли в форме данные из других файлов (глина, кирпичи, поле слоя): их программа
/// только ссылается на картинки движка, в готовую модель они пока не попадают.
fn outside_data(shape: &Shape3) -> bool {
    match shape {
        Shape3::Field { .. } | Shape3::Brick { .. } | Shape3::Clay { .. } => true,
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter().any(outside_data)
        }
        Shape3::Subtract { base, cut, .. } => outside_data(base) || cut.iter().any(outside_data),
        Shape3::Move { shape, .. }
        | Shape3::Paint { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => outside_data(shape),
        Shape3::Stack { edits } => edits.iter().any(|e| outside_data(&e.shape)),
        _ => false,
    }
}

/// Свежа ли готовая модель рядом с исходником: есть, читается и собрана из того же
/// исходника.
pub fn is_fresh(source: &Path) -> Result<bool, String> {
    let Ok(bytes) = std::fs::read(output_path(source)) else {
        return Ok(false);
    };
    let Ok(model) = RModel::from_bytes(&bytes) else {
        return Ok(false);
    };
    Ok(model.source_hash == source_hash(source)?)
}

/// Все файлы моделей в папке (и вложенных), по порядку имён.
pub fn models_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_model_file)
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests;
