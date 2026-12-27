//! Модели форм (М.0, `docs/models-3d.md`): дерево [`Shape3`] в своём файле, которое сцена
//! ставит сколько угодно раз ссылкой `Use(model: "имя")`.
//!
//! Файл модели лежит в папке `models` рядом с файлом сцены и называется
//! `имя.shape.ron`; имя может идти через подпапки (`"станки/конвейер"` →
//! `models/станки/конвейер.shape.ron`). Внутри — формат `reyvec-shape`, версия 1:
//!
//! ```text
//! (
//!     format: "reyvec-shape",
//!     version: 1,
//!     materials: [(name: "железо", color: "#3a3d42")],
//!     shape: Union(smooth: 0.03, shapes: [
//!         Paint(material: 0, shape: Box(size: (0.4, 0.2, 0.15), round: 0.01)),
//!         Sphere(radius: 0.08),
//!     ]),
//! )
//! ```
//!
//! Ссылка раскрывается при чтении сцены в обычное дерево, поэтому шейдер, сборка
//! программы и сетки для слабых видеокарт про модели не знают: одинаковые ссылки дают
//! одинаковые деревья, а их кэши уже сливают одинаковые формы.
//!
//! Материалы: `Paint(material: N)` внутри модели — номер в списке `materials` самой
//! модели. При чтении сцены материалы модели дописываются в конец списка сцены под
//! именами `«модель/материал»` (один раз на модель), а номера в `Paint` сдвигаются.
//! Части модели без `Paint` красятся материалом предмета сцены, как обычно. Модель может
//! ссылаться на другие модели (вложенность не глубже [`MAX_NESTING`], без кругов).
//!
//! Ручки (М.6, [`crate::shape_param`]): `Use(model: "имя", params: {"длина": 2.4})`
//! берёт копию дерева модели и сдвигает связанные с ручками числа. Копии с одинаковыми
//! ручками раскрываются один раз.
//!
//! Рецепт (Фб.1, [`crate::recipe`]): если файла модели `имя.rshape` нет, а есть
//! `имя.rrecipe`, ссылка строит форму генератором по рецепту; `params` у ссылки тогда
//! заменяют ручки рецепта.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::material_file::MaterialEntry;
use crate::shape_param::ModelParam;
use crate::shape3d::Shape3;

/// Формат файла модели.
pub const FORMAT: &str = "reyvec-shape";
/// Окончание имени файла модели (внутри — RON).
pub const EXTENSION: &str = ".rshape";
/// Прежнее окончание: такие файлы движок тоже читает.
pub const OLD_EXTENSION: &str = ".shape.ron";

/// Файл с таким именем — модель (новое окончание или старое).
pub fn is_model_file(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(EXTENSION) || name.ends_with(OLD_EXTENSION)
}
/// Глубже модели в модели не ссылаются.
pub const MAX_NESTING: usize = 8;

/// Файл модели как он записан.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub materials: Vec<MaterialEntry>,
    /// Ручки модели (М.6, [`crate::shape_param`]).
    #[serde(default)]
    pub params: Vec<ModelParam>,
    /// Стиль модели (IsoClay, С.1): гладкий или гранёный — подсказка редактору и кукеру.
    #[serde(default)]
    pub style: ModelStyle,
    /// Следующий свободный номер правки стопки ([`crate::shape3d::Edit::id`]).
    #[serde(default)]
    pub next_id: u32,
    pub shape: Shape3,
}

/// Стиль модели: от него зависят умолчания редактора (шов новой правки) и то, где кукер
/// может заменить программу полем (у гранёной рёбра должны остаться острыми).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStyle {
    #[default]
    Smooth,
    Faceted,
}

/// Версии формата модели, которые знает движок: 1 — дерево форм, 2 — то же плюс стопка
/// правок с номерами (IsoClay, С.1). Читаются обе.
pub const VERSIONS: std::ops::RangeInclusive<u32> = 1..=2;

impl ModelFile {
    /// Читает текст файла модели. Ошибка — строка для человека.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if file.format != FORMAT {
            return Err(format!("format: \"{}\", а нужен \"{FORMAT}\"", file.format));
        }
        if !VERSIONS.contains(&file.version) {
            return Err(format!(
                "version: {}, а движок знает {} и {}",
                file.version,
                VERSIONS.start(),
                VERSIONS.end()
            ));
        }
        let mut worst = None;
        max_paint(&file.shape, &mut worst);
        if let Some(n) = worst
            && n as usize >= file.materials.len()
        {
            return Err(format!(
                "Paint(material: {n}), а материалов в модели {} (номера с 0)",
                file.materials.len()
            ));
        }
        crate::shape_param::check(&file.shape, &file.params)?;
        Ok(file)
    }
}

/// Путь к файлу модели `name` для сцены из папки `dir`.
pub fn model_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    let plain = !name.is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain {
        return Err(format!(
            "модель «{name}»: имя без «..» и без начала с корня, например \"станки/конвейер\""
        ));
    }
    // Файл с новым окончанием, а если его нет — со старым.
    let new = dir.join("models").join(format!("{name}{EXTENSION}"));
    let old = dir.join("models").join(format!("{name}{OLD_EXTENSION}"));
    Ok(if !new.is_file() && old.is_file() {
        old
    } else {
        new
    })
}

/// Путь к файлу глины `name` (`"кузница/заготовка.clay"`) для сцены из папки `dir`.
pub fn clay_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    let plain = name.ends_with(crate::clay::EXTENSION)
        && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain {
        return Err(format!(
            "глина «{name}»: имя файла *.clay без «..» и без начала с корня, например \
             \"кузница/заготовка.clay\""
        ));
    }
    Ok(dir.join("models").join(name))
}

/// Подставляет модели в формы одной сцены: читает каждый файл один раз и дописывает
/// материалы моделей в список сцены.
pub struct Resolver<'a> {
    dir: PathBuf,
    materials: &'a mut Vec<MaterialEntry>,
    /// Модель → её дерево из файла (номера материалов уже сдвинуты, ссылки внутри не
    /// раскрыты) и её ручки, или рецепт с номером первого своего материала в сцене.
    read: HashMap<String, Source>,
    /// Модель с ручками → готовое дерево.
    done: HashMap<(String, Vec<(String, u32)>), Shape3>,
    /// Глина (М.9) по имени файла: один кирпич на файл, сколько бы копий ни было.
    clay: HashMap<String, crate::brick3d::BrickRef>,
    /// Файлы прочитанных моделей и глины (для слежки за сохранением).
    pub files: Vec<PathBuf>,
    /// Сетки и формы для тени, которые построили рецепты (Фб.2в), по той же паре
    /// «имя, ручки», что и готовые деревья; номера материалов — уже в списке сцены.
    extras: HashMap<(String, Vec<(String, u32)>), RecipeExtras>,
}

/// Что рецепт построил кроме формы (Фб.2в): сетки (материал — номер в списке сцены) и
/// невидимые формы для тени, в координатах рецепта.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecipeExtras {
    pub meshes: Vec<crate::recipe::RecipeMesh>,
    pub shadows: Vec<Shape3>,
}

fn values_key(name: &str, values: &BTreeMap<String, f32>) -> (String, Vec<(String, u32)>) {
    (
        name.to_string(),
        values
            .iter()
            .map(|(k, v)| (k.clone(), v.to_bits()))
            .collect(),
    )
}

impl<'a> Resolver<'a> {
    /// `dir` — папка файла сцены (`None` — рабочая папка), `materials` — список
    /// материалов сцены, в конец которого лягут материалы моделей.
    pub fn new(dir: Option<&Path>, materials: &'a mut Vec<MaterialEntry>) -> Self {
        Self {
            dir: dir.map_or_else(|| PathBuf::from("."), Path::to_path_buf),
            materials,
            read: HashMap::new(),
            done: HashMap::new(),
            clay: HashMap::new(),
            files: Vec::new(),
            extras: HashMap::new(),
        }
    }

    /// Сетки и формы для тени рецепта `model` с ручками `params` (после [`Self::resolve`]
    /// формы, где была эта ссылка). `None` — это не рецепт или он их не строит.
    pub fn extras(&self, model: &str, params: &BTreeMap<String, f32>) -> Option<&RecipeExtras> {
        self.extras
            .get(&values_key(model, params))
            .filter(|e| !e.meshes.is_empty() || !e.shadows.is_empty())
    }

    /// Заменяет все `Use` в форме деревьями моделей.
    pub fn resolve(&mut self, shape: &mut Shape3) -> Result<(), String> {
        self.walk(shape, &mut Vec::new())
    }

    fn walk(&mut self, shape: &mut Shape3, chain: &mut Vec<String>) -> Result<(), String> {
        match shape {
            Shape3::Use { model, params } => {
                let (model, params) = (model.clone(), params.clone());
                *shape = self.load(&model, &params, chain)?;
                Ok(())
            }
            Shape3::Clay { file } => {
                let brick = self.clay(&file.clone())?;
                *shape = Shape3::Brick { brick };
                Ok(())
            }
            Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
                shapes.iter_mut().try_for_each(|s| self.walk(s, chain))
            }
            Shape3::Subtract { base, cut, .. } => {
                self.walk(base, chain)?;
                cut.iter_mut().try_for_each(|s| self.walk(s, chain))
            }
            Shape3::Move { shape, .. }
            | Shape3::Paint { shape, .. }
            | Shape3::Animate { shape, .. }
            | Shape3::Mirror { shape, .. }
            | Shape3::Repeat { shape, .. } => self.walk(shape, chain),
            Shape3::Stack { edits } => edits
                .iter_mut()
                .try_for_each(|e| self.walk(&mut e.shape, chain)),
            _ => Ok(()),
        }
    }

    fn load(
        &mut self,
        name: &str,
        values: &BTreeMap<String, f32>,
        chain: &mut Vec<String>,
    ) -> Result<Shape3, String> {
        let key = values_key(name, values);
        if let Some(done) = self.done.get(&key) {
            return Ok(done.clone());
        }
        if chain.iter().any(|n| n == name) {
            return Err(format!(
                "модели ссылаются по кругу: {} → {name}",
                chain.join(" → ")
            ));
        }
        if chain.len() >= MAX_NESTING {
            return Err(format!(
                "модели вложены глубже {MAX_NESTING}: {} → {name}",
                chain.join(" → ")
            ));
        }
        let mut shape = match self.read(name)?.clone() {
            Source::Model(mut shape, params) => {
                crate::shape_param::apply(&mut shape, &params, values)
                    .map_err(|e| format!("модель «{name}»: {e}"))?;
                shape
            }
            Source::Recipe(recipe, base) => {
                let built = recipe
                    .build_with(values)
                    .map_err(|e| format!("рецепт «{name}»: {e}"))?;
                let mut shape = built.shape;
                shift_paint(&mut shape, base);
                let meshes = built
                    .meshes
                    .into_iter()
                    .map(|mut m| {
                        m.material += base;
                        m
                    })
                    .collect();
                self.extras.insert(
                    key.clone(),
                    RecipeExtras {
                        meshes,
                        shadows: built.shadows,
                    },
                );
                shape
            }
        };
        chain.push(name.to_string());
        let walked = self.walk(&mut shape, chain);
        chain.pop();
        walked.map_err(|e| format!("модель «{name}»: {e}"))?;
        self.done.insert(key, shape.clone());
        Ok(shape)
    }

    /// Глина из файла `models/<name>`: читается один раз.
    fn clay(&mut self, name: &str) -> Result<crate::brick3d::BrickRef, String> {
        if let Some(b) = self.clay.get(name) {
            return Ok(b.clone());
        }
        let path = clay_path(&self.dir, name)?;
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("глина «{name}»: не прочитать {}: {e}", path.display()))?;
        let brick = crate::brick3d::Brick::from_clay_bytes(&bytes)
            .map_err(|e| format!("глина «{name}»: {e}"))?;
        let b = crate::brick3d::BrickRef(std::sync::Arc::new(brick));
        self.files.push(path);
        self.clay.insert(name.to_string(), b.clone());
        Ok(b)
    }

    /// Файл модели: читается один раз, его материалы дописываются в список сцены. Пока
    /// модель правят в IsoClay, читается её живой черновик (С.3а, [`crate::model_live`]).
    fn read(&mut self, name: &str) -> Result<&Source, String> {
        if !self.read.contains_key(name) {
            let path = model_path(&self.dir, name)?;
            let recipe = recipe_path(&self.dir, name)?;
            if !path.is_file() && recipe.is_file() {
                let source = self.read_recipe(name, recipe)?;
                self.read.insert(name.to_string(), source);
                return Ok(&self.read[name]);
            }
            let text = crate::model_live::read_model_text(&path)
                .map_err(|e| format!("модель «{name}»: не прочитать {}: {e}", path.display()))?;
            let file = ModelFile::parse(&text).map_err(|e| format!("модель «{name}»: {e}"))?;
            self.files.push(path);
            let base = self.materials.len() as u32;
            for m in &file.materials {
                let mut m = m.clone();
                m.name = format!("{name}/{}", m.name);
                self.materials.push(m);
            }
            let mut shape = file.shape;
            shift_paint(&mut shape, base);
            self.read
                .insert(name.to_string(), Source::Model(shape, file.params));
        }
        Ok(&self.read[name])
    }

    /// Рецепт: читается и проверяется один раз, материалы его генератора (по ручкам из
    /// файла) дописываются в список сцены.
    fn read_recipe(&mut self, name: &str, path: PathBuf) -> Result<Source, String> {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("рецепт «{name}»: не прочитать {}: {e}", path.display()))?;
        let recipe =
            crate::recipe::RecipeFile::parse(&text).map_err(|e| format!("рецепт «{name}»: {e}"))?;
        let built = recipe
            .build()
            .map_err(|e| format!("рецепт «{name}»: {e}"))?;
        self.files.push(path);
        let base = self.materials.len() as u32;
        for m in built.materials {
            let mut m = m;
            m.name = format!("{name}/{}", m.name);
            self.materials.push(m);
        }
        Ok(Source::Recipe(recipe, base))
    }
}

/// Откуда ссылка берёт форму.
#[derive(Clone)]
enum Source {
    /// Файл модели: дерево и ручки.
    Model(Shape3, Vec<ModelParam>),
    /// Рецепт и номер его первого материала в списке сцены.
    Recipe(crate::recipe::RecipeFile, u32),
}

/// Путь к файлу рецепта `name` (`models/<name>.rrecipe`) для сцены из папки `dir`.
pub fn recipe_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    // Та же проверка имени, что у модели (без «..» и корня).
    model_path(dir, name)?;
    Ok(dir
        .join("models")
        .join(format!("{name}{}", crate::recipe::EXTENSION)))
}

/// Сдвигает номера материалов всех `Paint` на `base`. Ссылки `Use` не трогает: их
/// материалы сдвигаются, когда модель читается.
pub fn shift_paint(shape: &mut Shape3, base: u32) {
    match shape {
        Shape3::Paint { material, shape } => {
            *material += base;
            shift_paint(shape, base);
        }
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter_mut().for_each(|s| shift_paint(s, base));
        }
        Shape3::Subtract { base: b, cut, .. } => {
            shift_paint(b, base);
            cut.iter_mut().for_each(|s| shift_paint(s, base));
        }
        Shape3::Move { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => shift_paint(shape, base),
        Shape3::Stack { edits } => edits
            .iter_mut()
            .for_each(|e| shift_paint(&mut e.shape, base)),
        _ => {}
    }
}

/// Самый большой номер материала в `Paint` формы.
fn max_paint(shape: &Shape3, worst: &mut Option<u32>) {
    match shape {
        Shape3::Paint { material, shape } => {
            *worst = Some(worst.map_or(*material, |w| w.max(*material)));
            max_paint(shape, worst);
        }
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter().for_each(|s| max_paint(s, worst));
        }
        Shape3::Subtract { base, cut, .. } => {
            max_paint(base, worst);
            cut.iter().for_each(|s| max_paint(s, worst));
        }
        Shape3::Move { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => max_paint(shape, worst),
        Shape3::Stack { edits } => edits.iter().for_each(|e| max_paint(&e.shape, worst)),
        _ => {}
    }
}
