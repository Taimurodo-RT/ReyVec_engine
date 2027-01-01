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
    /// Точки крепления (Фб.4): `sockets: {"дверь": (at: (0.0, 0.0, 1.5), turn: (0.0, 0.0, 0.0))}`.
    /// Предмет сцены с `on: (object: "дом", socket: "дверь")` встаёт на эту точку.
    #[serde(default)]
    pub sockets: BTreeMap<String, Socket>,
    /// Состояния (Сс.1): `states: {"открыт": (params: {"дверца": 95}), "пустой": (hide:
    /// [[2]])}`. Ссылка `Use(model: "шкаф", state: "открыт")` ставит такую модель.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, ModelState>,
    pub shape: Shape3,
}

/// Состояние модели (Сс.1): вариант, который получается правилом, а не новой моделью.
/// Ручки (М.6) двигают детали — дверца поворачивается, ящик выезжает; `hide` убирает
/// детали из объединений — полки пустеют. Сначала ручки, потом убирание.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelState {
    /// Значения ручек модели в этом состоянии.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f32>,
    /// Пути деталей, которых в этом состоянии нет (как `part` у связи ручки).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<Vec<usize>>,
    /// Что ставится на точки крепления модели (Фб.4) в этом состоянии: `put: {"полка 1":
    /// "кузница/слитки"}` — «заполненный». Деталь встаёт ровно на точку, её модель
    /// раскрывается, как `Use`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub put: BTreeMap<String, String>,
}

impl ModelState {
    /// Поставить состояние на дерево модели с ручками `params` и значениями ссылки
    /// `values` (они сильнее ручек состояния).
    pub fn apply(
        &self,
        shape: &mut Shape3,
        params: &[ModelParam],
        values: &BTreeMap<String, f32>,
        sockets: &BTreeMap<String, Socket>,
    ) -> Result<(), String> {
        let mut all = self.params.clone();
        all.extend(values.iter().map(|(k, v)| (k.clone(), *v)));
        crate::shape_param::apply(shape, params, &all)?;
        let mut hide = self.hide.clone();
        // С конца: убранная деталь не сдвигает номера тех, что убираются после.
        hide.sort();
        hide.dedup();
        for path in hide.iter().rev() {
            crate::shape_param::remove_part(shape, path)?;
        }
        if self.put.is_empty() {
            return Ok(());
        }
        let mut shapes = vec![std::mem::replace(shape, Shape3::Sphere { radius: 0.0 })];
        for (socket, model) in &self.put {
            let Some(at) = sockets.get(socket) else {
                let known: Vec<&str> = sockets.keys().map(String::as_str).collect();
                return Err(format!(
                    "нет точки «{socket}» для «{model}», есть: {}",
                    if known.is_empty() {
                        "никаких".to_string()
                    } else {
                        known.join(", ")
                    }
                ));
            };
            shapes.push(Shape3::Move {
                at: at.at,
                turn: at.turn,
                scale: 1.0,
                shape: Box::new(Shape3::Use {
                    model: model.clone(),
                    params: BTreeMap::new(),
                    state: String::new(),
                    wear: 0.0,
                    wear_seed: 0,
                    burnt: 0.0,
                }),
            });
        }
        *shape = Shape3::Union {
            shapes,
            smooth: 0.0,
        };
        Ok(())
    }
}

/// Точка крепления модели (Фб.4): место и поворот (градусы вокруг X, Y, Z, как у
/// предмета) в координатах модели. Деталь, поставленная на точку, смотрит своей осью +Z
/// туда, куда точка повёрнута.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Socket {
    pub at: [f32; 3],
    pub turn: [f32; 3],
}

impl Socket {
    /// Место и поворот детали в мире: модель с точкой стоит в `at` с поворотом `turn`,
    /// деталь сдвинута от точки на `offset` и повёрнута ещё на `offset_turn`.
    pub fn place(
        &self,
        at: [f32; 3],
        turn: [f32; 3],
        offset: [f32; 3],
        offset_turn: [f32; 3],
    ) -> ([f32; 3], [f32; 3]) {
        use crate::shape3d::rotation;
        let parent = rotation(turn);
        let socket = rotation(self.turn);
        let r = parent * socket * rotation(offset_turn);
        let world = glam::Vec3::from(at)
            + parent * (glam::Vec3::from(self.at) + socket * glam::Vec3::from(offset));
        // rotation = Rz · Ry · Rx, то есть порядок ZYX.
        let (z, y, x) = glam::Quat::from_mat3(&r).to_euler(glam::EulerRot::ZYX);
        let deg = |a: f32| {
            let d = a.to_degrees();
            // −0 и шум округления не нужны в файлах и подписях.
            if d.abs() < 1e-4 { 0.0 } else { d }
        };
        (world.to_array(), [deg(x), deg(y), deg(z)])
    }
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

/// Читатель `.rshape` для хранилища файлов (Ар.4а): разобранный и проверенный
/// [`ModelFile`]. Хранилище держит его, пока файл не поменялся на диске, так что
/// одна модель на много сцен и перезагрузок разбирается один раз.
#[derive(Default)]
pub struct ModelLoader;

impl reyvec_assets::Loader for ModelLoader {
    type Out = ModelFile;

    fn load(
        &self,
        bytes: &[u8],
        cx: &mut reyvec_assets::LoadCx<'_>,
    ) -> Result<ModelFile, reyvec_assets::LoadError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| reyvec_assets::LoadError::new(cx.path(), e.to_string()))?;
        ModelFile::parse(text).map_err(|e| reyvec_assets::LoadError::new(cx.path(), e))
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
    /// Точки крепления моделей (Фб.4) по имени модели.
    sockets: HashMap<String, BTreeMap<String, Socket>>,
    /// Точки крепления рецептов (Фб.5) по паре «имя, ручки»: у дома с другим числом окон
    /// другие точки.
    recipe_sockets: HashMap<ValuesKey, BTreeMap<String, Socket>>,
    /// Обугленные копии материалов (Сс.3): (материал, десятые доли) → номер копии.
    charred: HashMap<(u32, u8), u32>,
    /// Файлы прочитанных моделей и глины (для слежки за сохранением).
    pub files: Vec<PathBuf>,
    /// Хранилище файлов (Ар.4а): модели берутся из него, а не читаются заново.
    assets: Option<&'a reyvec_assets::Assets>,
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

/// Модель и её ручки как ключ: числа — по битам.
type ValuesKey = (String, Vec<(String, u32)>);

fn values_key(name: &str, values: &BTreeMap<String, f32>) -> ValuesKey {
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
            sockets: HashMap::new(),
            recipe_sockets: HashMap::new(),
            charred: HashMap::new(),
            assets: None,
        }
    }

    /// Брать файлы моделей из хранилища (Ар.4а): модель, которая не менялась на
    /// диске, не разбирается заново ни в этой сцене, ни в следующей.
    pub fn with_assets(mut self, assets: &'a reyvec_assets::Assets) -> Self {
        self.assets = Some(assets);
        self
    }

    /// Точки крепления модели `model` (Фб.4), если она уже прочитана ([`Self::resolve`]
    /// формы со ссылкой на неё) и они у неё есть.
    pub fn sockets(&self, model: &str) -> Option<&BTreeMap<String, Socket>> {
        self.sockets.get(model).filter(|s| !s.is_empty())
    }

    /// Точки крепления ссылки `Use(model, params)`: у рецепта они зависят от ручок
    /// (Фб.5), у модели из файла — нет.
    pub fn sockets_with(
        &self,
        model: &str,
        params: &BTreeMap<String, f32>,
    ) -> Option<&BTreeMap<String, Socket>> {
        self.recipe_sockets
            .get(&values_key(model, params))
            .filter(|s| !s.is_empty())
            .or_else(|| self.sockets(model))
    }

    /// Сетки и формы для тени рецепта `model` с ручками `params` (после [`Self::resolve`]
    /// формы, где была эта ссылка). `None` — это не рецепт или он их не строит.
    pub fn extras(&self, model: &str, params: &BTreeMap<String, f32>) -> Option<&RecipeExtras> {
        self.extras
            .get(&values_key(model, params))
            .filter(|e| !e.meshes.is_empty() || !e.shadows.is_empty())
    }

    /// Обгорелость `burnt` (Сс.3): цвета модели заменяются обугленными копиями её
    /// материалов (одна копия на материал и десятую долю обгорелости).
    fn char(&mut self, shape: &mut Shape3, burnt: f32) {
        let level = (burnt.clamp(0.0, 1.0) * 10.0).round() as u8;
        if level == 0 {
            return;
        }
        let mut map = |m: u32| -> u32 {
            if let Some(&c) = self.charred.get(&(m, level)) {
                return c;
            }
            let Some(base) = self.materials.get(m as usize) else {
                return m;
            };
            let charred = char_material(base, f32::from(level) / 10.0);
            let c = self.materials.len() as u32;
            self.materials.push(charred);
            self.charred.insert((m, level), c);
            c
        };
        map_paint(shape, &mut map);
    }

    /// Заменяет все `Use` в форме деревьями моделей.
    pub fn resolve(&mut self, shape: &mut Shape3) -> Result<(), String> {
        self.walk(shape, &mut Vec::new())
    }

    fn walk(&mut self, shape: &mut Shape3, chain: &mut Vec<String>) -> Result<(), String> {
        match shape {
            Shape3::Use {
                model,
                params,
                state,
                wear,
                wear_seed,
                burnt,
            } => {
                let (model, params, state) = (model.clone(), params.clone(), state.clone());
                let (wear, seed, burnt) = (*wear, *wear_seed, *burnt);
                let mut whole = self.load(&model, &params, &state, chain)?;
                self.char(&mut whole, burnt);
                *shape = crate::wear::apply(whole, wear, seed);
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
        state: &str,
        chain: &mut Vec<String>,
    ) -> Result<Shape3, String> {
        let mut key = values_key(name, values);
        if !state.is_empty() {
            key.0 = format!("{}#{state}", key.0);
        }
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
            Source::Model(mut shape, params, states) => {
                if state.is_empty() {
                    crate::shape_param::apply(&mut shape, &params, values)
                } else {
                    let Some(s) = states.get(state) else {
                        let known: Vec<&str> = states.keys().map(String::as_str).collect();
                        return Err(if known.is_empty() {
                            format!("у модели «{name}» нет состояний, а в сцене «{state}»")
                        } else {
                            format!(
                                "у модели «{name}» нет состояния «{state}», есть: {}",
                                known.join(", ")
                            )
                        });
                    };
                    let sockets = self.sockets.get(name).cloned().unwrap_or_default();
                    s.apply(&mut shape, &params, values, &sockets)
                }
                .map_err(|e| format!("модель «{name}»: {e}"))?;
                shape
            }
            Source::Recipe(recipe, base) => {
                if !state.is_empty() {
                    return Err(format!(
                        "рецепт «{name}»: у рецептов состояний нет (Сс.1 — только у моделей)"
                    ));
                }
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
                self.recipe_sockets.insert(key.clone(), built.sockets);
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
            // Модель, которую правят в IsoClay, — живой черновик мимо хранилища (С.3а).
            let live = crate::model_live::read_live(&path);
            let file = match (self.assets, live) {
                (Some(assets), None) => assets
                    .load_now::<ModelLoader>(&path)
                    .map_err(|e| {
                        if path.is_file() {
                            format!("модель «{name}»: {}", e.message)
                        } else {
                            format!(
                                "модель «{name}»: не прочитать {}: {}",
                                path.display(),
                                e.message
                            )
                        }
                    })?
                    .as_ref()
                    .clone(),
                (_, live) => {
                    let text = match live {
                        Some(text) => text,
                        None => std::fs::read_to_string(&path).map_err(|e| {
                            format!("модель «{name}»: не прочитать {}: {e}", path.display())
                        })?,
                    };
                    ModelFile::parse(&text).map_err(|e| format!("модель «{name}»: {e}"))?
                }
            };
            self.files.push(path);
            let base = self.materials.len() as u32;
            for m in &file.materials {
                let mut m = m.clone();
                m.name = format!("{name}/{}", m.name);
                self.materials.push(m);
            }
            let mut shape = file.shape;
            shift_paint(&mut shape, base);
            self.sockets.insert(name.to_string(), file.sockets);
            self.read.insert(
                name.to_string(),
                Source::Model(shape, file.params, file.states),
            );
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
    /// Файл модели: дерево, ручки и состояния (Сс.1).
    Model(Shape3, Vec<ModelParam>, BTreeMap<String, ModelState>),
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
/// Цвет угля (линейный): тёмно-бурый, не чисто чёрный — так видна форма.
const CHAR: [f32; 3] = [0.018, 0.013, 0.010];

/// Обугленная копия материала (Сс.3): цвет к углю на долю `burnt` (до 90 %, чтобы
/// дерево и металл всё же различались), блеск пропадает, формулы Matsynth выключаются
/// (их цвет не знает про огонь). Имя — «<материал> (обгорел N%)».
pub fn char_material(base: &MaterialEntry, burnt: f32) -> MaterialEntry {
    let t = burnt.clamp(0.0, 1.0) * 0.9;
    let c = base.color.linear().unwrap_or([0.5; 3]);
    let mix = |i: usize| c[i] + (CHAR[i] - c[i]) * t;
    MaterialEntry {
        name: format!("{} (обгорел {}%)", base.name, (burnt * 100.0).round()),
        color: crate::material_file::Color3::Linear([mix(0), mix(1), mix(2)]),
        glow: base.glow * (1.0 - t),
        grid: base.grid,
        shine: base.shine * (1.0 - t),
        rough: base.rough + (1.0 - base.rough) * t,
        solid: if t > 0.3 { None } else { base.solid.clone() },
        relief: base.relief.clone(),
    }
}

/// Заменяет номера материалов во всех `Paint` формы.
fn map_paint(shape: &mut Shape3, f: &mut impl FnMut(u32) -> u32) {
    match shape {
        Shape3::Paint { material, shape } => {
            *material = f(*material);
            map_paint(shape, f);
        }
        Shape3::Union { shapes, .. } | Shape3::Intersect { shapes, .. } => {
            shapes.iter_mut().for_each(|s| map_paint(s, f));
        }
        Shape3::Subtract { base: b, cut, .. } => {
            map_paint(b, f);
            cut.iter_mut().for_each(|s| map_paint(s, f));
        }
        Shape3::Move { shape, .. }
        | Shape3::Animate { shape, .. }
        | Shape3::Mirror { shape, .. }
        | Shape3::Repeat { shape, .. } => map_paint(shape, f),
        Shape3::Stack { edits } => edits.iter_mut().for_each(|e| map_paint(&mut e.shape, f)),
        _ => {}
    }
}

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

#[cfg(test)]
mod socket_tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn socket_place_follows_the_turn_of_the_model() {
        // Модель повёрнута на 90° вокруг Y: точка (1, 0, 0) уходит в (0, 0, −1).
        let s = Socket {
            at: [1.0, 0.0, 0.0],
            turn: [0.0, 0.0, 0.0],
        };
        let (at, turn) = s.place([5.0, 0.0, 0.0], [0.0, 90.0, 0.0], [0.0; 3], [0.0; 3]);
        assert!(
            (Vec3::from(at) - Vec3::new(5.0, 0.0, -1.0)).length() < 1e-5,
            "{at:?}"
        );
        assert!((turn[1] - 90.0).abs() < 1e-3, "{turn:?}");
        // Сдвиг детали — в осях точки: точка повёрнута на 90° вокруг X, сдвиг по Y
        // уходит в +Z.
        let s = Socket {
            at: [0.0, 1.0, 0.0],
            turn: [90.0, 0.0, 0.0],
        };
        let (at, turn) = s.place([0.0; 3], [0.0; 3], [0.0, 0.5, 0.0], [0.0, 0.0, 0.0]);
        assert!(
            (Vec3::from(at) - Vec3::new(0.0, 1.0, 0.5)).length() < 1e-5,
            "{at:?}"
        );
        assert!((turn[0] - 90.0).abs() < 1e-3, "{turn:?}");
        // Повороты складываются в один, которым поворачивается деталь.
        let s = Socket {
            at: [0.0; 3],
            turn: [0.0, 30.0, 0.0],
        };
        let (_, turn) = s.place([0.0; 3], [20.0, 0.0, 0.0], [0.0; 3], [0.0, 0.0, 15.0]);
        let r = crate::shape3d::rotation(turn);
        let expect = crate::shape3d::rotation([20.0, 0.0, 0.0])
            * crate::shape3d::rotation([0.0, 30.0, 0.0])
            * crate::shape3d::rotation([0.0, 0.0, 15.0]);
        for k in 0..3 {
            assert!((r.col(k) - expect.col(k)).length() < 1e-4);
        }
    }

    #[test]
    fn sockets_are_read_from_the_model_file() {
        let text = "(format: \"reyvec-shape\", version: 1, \
                    sockets: {\"дверь\": (at: (0.0, 0.0, 1.5))}, shape: Sphere(radius: 1.0))";
        let file = ModelFile::parse(text).unwrap();
        assert_eq!(file.sockets["дверь"].at, [0.0, 0.0, 1.5]);
        assert_eq!(file.sockets["дверь"].turn, [0.0; 3]);
    }
}
