//! Рецепты (Фб.1, `docs/roadmap/fabrika.md`): ассет, который хранит не форму, а то, как
//! её построить. Рецепт называет генератор, его версию, число случайности и ручки; форму
//! по ним строит код генератора в движке.
//!
//! Файл рецепта лежит в папке `models` рядом со сценой, как файл модели, и называется
//! `имя.rrecipe`. Сцена ставит его той же ссылкой `Use(model: "имя")`, что и модель:
//!
//! ```text
//! (
//!     format: "reyvec-recipe",
//!     version: 1,
//!     generator: "забор",
//!     generator_version: 1,
//!     seed: 7,
//!     params: {"длина": 4.0, "калитка": true, "краска": "зелёная"},
//! )
//! ```
//!
//! Ручки, которых нет в `params`, берут значение по умолчанию генератора. У ссылки
//! `Use(model: "имя", params: {...})` числа заменяют ручки рецепта: `"seed"` — число
//! случайности, ручка «да/нет» — 0 или 1, ручка-выбор — номер варианта с 0. Так одна
//! запись рецепта даёт в сцене десяток разных копий. Материалы при этом берутся по ручкам
//! из файла рецепта: замена у ссылки меняет только форму.
//!
//! Версия генератора записана в рецепте, чтобы улучшение генератора не меняло старые
//! рецепты: генератор держит прежние версии, пока рецепт не переведут на новую.
//!
//! Генератор строит обычное дерево [`Shape3`], поэтому шейдер, сборка программы, сетки
//! для слабых видеокарт и кукер про рецепты не знают.

pub mod cliff;
pub mod fence;
pub mod house;
pub mod land;
pub mod rng;
pub mod stone;
pub mod tree;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::material_file::MaterialEntry;
use crate::shape3d::Shape3;

pub use rng::Rng;

/// Формат файла рецепта.
pub const FORMAT: &str = "reyvec-recipe";
/// Окончание имени файла рецепта (внутри — RON).
pub const EXTENSION: &str = ".rrecipe";
/// Версия формата файла рецепта.
pub const VERSION: u32 = 1;

/// Файл с таким именем — рецепт.
pub fn is_recipe_file(name: &str) -> bool {
    name.to_lowercase().ends_with(EXTENSION)
}

/// Значение ручки в файле: число, «да/нет» или имя варианта.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Flag(bool),
    Number(f32),
    Text(String),
}

/// Файл рецепта как он записан.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeFile {
    pub format: String,
    pub version: u32,
    /// Имя генератора ([`generators`]).
    pub generator: String,
    /// Версия генератора, под которую записан рецепт.
    pub generator_version: u32,
    /// Число случайности: другое число — соседний вариант того же рецепта.
    #[serde(default)]
    pub seed: u64,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

/// Какой бывает ручка генератора (для проверки рецепта и для ползунков редактора).
#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    /// Число от `min` до `max`; `unit` — подпись («м», «%»), может быть пустой.
    Number {
        default: f32,
        min: f32,
        max: f32,
        unit: &'static str,
    },
    /// Да или нет.
    Flag { default: bool },
    /// Один вариант из списка, по умолчанию — первый.
    Choice { options: &'static [&'static str] },
}

/// Ручка генератора.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamSpec {
    pub name: &'static str,
    /// Подсказка для человека: что ручка меняет.
    pub hint: &'static str,
    pub kind: ParamKind,
}

/// Значения всех ручек после проверки: каждая ручка генератора есть, в пределах.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values(BTreeMap<String, Value>);

impl Values {
    pub fn number(&self, name: &str) -> f32 {
        match self.0.get(name) {
            Some(Value::Number(n)) => *n,
            _ => panic!("ручки-числа «{name}» нет у генератора"),
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.0.get(name) {
            Some(Value::Flag(b)) => *b,
            _ => panic!("ручки «да/нет» «{name}» нет у генератора"),
        }
    }

    pub fn choice(&self, name: &str) -> &str {
        match self.0.get(name) {
            Some(Value::Text(t)) => t,
            _ => panic!("ручки-выбора «{name}» нет у генератора"),
        }
    }
}

/// Что построил генератор: форма и её материалы (номера в `Paint` — по этому списку),
/// а ещё сетки и формы только для тени (Фб.2в: листва деревьев треугольниками).
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub shape: Shape3,
    pub materials: Vec<MaterialEntry>,
    /// Сетки в координатах рецепта; материал — номер по [`Built::materials`]. Сцена
    /// ставит их моделями рядом с предметом, если рецепт — вся форма предмета.
    pub meshes: Vec<RecipeMesh>,
    /// Невидимые формы, которые дают только тень (координаты рецепта).
    pub shadows: Vec<Shape3>,
    /// Точки крепления (Фб.5) в координатах рецепта: на них встают детали сцены
    /// (`on: (object, socket)`), как на точки модели `.rshape`.
    pub sockets: BTreeMap<String, crate::shape_model::Socket>,
}

/// Сетка рецепта: материал (номер по [`Built::materials`]) и многогранник.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeMesh {
    pub material: u32,
    pub mesh: crate::mesh3d::Mesh3,
}

/// Генератор форм.
pub trait Generator: Sync {
    /// Имя, которым рецепт называет генератор.
    fn name(&self) -> &'static str;
    /// Новейшая версия; старые рецепты просят версии с 1 по эту.
    fn version(&self) -> u32;
    /// Ручки (для новейшей версии).
    fn params(&self) -> &'static [ParamSpec];
    /// Строит форму. `version` уже проверена: от 1 до [`Generator::version`].
    fn build(&self, version: u32, seed: u64, values: &Values) -> Result<Built, String>;
}

/// Все генераторы движка.
pub fn generators() -> &'static [&'static dyn Generator] {
    &[
        &fence::Fence,
        &tree::Tree,
        &stone::Stone,
        &cliff::Cliff,
        &land::LandGen,
        &house::House,
    ]
}

/// Генератор по имени.
pub fn generator(name: &str) -> Option<&'static dyn Generator> {
    generators().iter().copied().find(|g| g.name() == name)
}

impl RecipeFile {
    /// Читает текст файла рецепта и проверяет генератор, версии и ручки.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        if file.format != FORMAT {
            return Err(format!("format: \"{}\", а нужен \"{FORMAT}\"", file.format));
        }
        if file.version != VERSION {
            return Err(format!(
                "version: {}, а движок знает {VERSION}",
                file.version
            ));
        }
        file.values()?;
        Ok(file)
    }

    fn generator(&self) -> Result<&'static dyn Generator, String> {
        let g = generator(&self.generator).ok_or_else(|| {
            let names: Vec<_> = generators().iter().map(|g| g.name()).collect();
            format!(
                "генератора «{}» нет, есть: {}",
                self.generator,
                names.join(", ")
            )
        })?;
        if self.generator_version == 0 || self.generator_version > g.version() {
            return Err(format!(
                "генератор «{}» знает версии 1…{}, а рецепт просит {}",
                g.name(),
                g.version(),
                self.generator_version
            ));
        }
        Ok(g)
    }

    /// Значения всех ручек: из файла, остальные — по умолчанию.
    pub fn values(&self) -> Result<Values, String> {
        let g = self.generator()?;
        check_values(g.params(), &self.params)
    }

    /// Строит форму по рецепту.
    pub fn build(&self) -> Result<Built, String> {
        self.build_with(&BTreeMap::new())
    }

    /// Строит форму с заменой ручек числами из ссылки `Use` (см. описание модуля).
    pub fn build_with(&self, overrides: &BTreeMap<String, f32>) -> Result<Built, String> {
        let g = self.generator()?;
        let mut params = self.params.clone();
        let mut seed = self.seed;
        for (name, &n) in overrides {
            if name == "seed" {
                if !(n.is_finite() && n >= 0.0) {
                    return Err(format!("seed: {n}, а нужно целое число от 0"));
                }
                seed = n.round() as u64;
                continue;
            }
            let spec = g
                .params()
                .iter()
                .find(|p| p.name == name)
                .ok_or_else(|| unknown(g, name))?;
            let value = match spec.kind {
                ParamKind::Number { .. } => Value::Number(n),
                ParamKind::Flag { .. } => Value::Flag(n != 0.0),
                ParamKind::Choice { options } => {
                    let i = n.round();
                    if !(i >= 0.0 && (i as usize) < options.len()) {
                        return Err(format!(
                            "«{name}»: вариант номер {n}, а их {} (номера с 0)",
                            options.len()
                        ));
                    }
                    Value::Text(options[i as usize].to_string())
                }
            };
            params.insert(name.clone(), value);
        }
        let values = check_values(g.params(), &params)?;
        let mut built = g.build(self.generator_version, seed, &values)?;
        if !overrides.is_empty() {
            // Материалы — по ручкам самого рецепта (см. описание модуля).
            built.materials = g
                .build(self.generator_version, self.seed, &self.values()?)?
                .materials;
        }
        Ok(built)
    }
}

fn unknown(g: &dyn Generator, name: &str) -> String {
    let names: Vec<_> = g.params().iter().map(|p| p.name).collect();
    format!(
        "у генератора «{}» нет ручки «{name}», есть: {}",
        g.name(),
        names.join(", ")
    )
}

/// Проверяет ручки рецепта против ручек генератора и дополняет недостающие.
fn check_values(specs: &[ParamSpec], given: &BTreeMap<String, Value>) -> Result<Values, String> {
    for name in given.keys() {
        if !specs.iter().any(|p| p.name == name) {
            let names: Vec<_> = specs.iter().map(|p| p.name).collect();
            return Err(format!("ручки «{name}» нет, есть: {}", names.join(", ")));
        }
    }
    let mut out = BTreeMap::new();
    for spec in specs {
        let given = given.get(spec.name);
        let value = match (&spec.kind, given) {
            (ParamKind::Number { default, .. }, None) => Value::Number(*default),
            (ParamKind::Number { min, max, unit, .. }, Some(Value::Number(n))) => {
                if !(n.is_finite() && *n >= *min && *n <= *max) {
                    return Err(format!(
                        "«{}»: {n}, а можно от {min} до {max}{}",
                        spec.name,
                        if unit.is_empty() {
                            String::new()
                        } else {
                            format!(" {unit}")
                        }
                    ));
                }
                Value::Number(*n)
            }
            (ParamKind::Flag { default }, None) => Value::Flag(*default),
            (ParamKind::Flag { .. }, Some(Value::Flag(b))) => Value::Flag(*b),
            (ParamKind::Choice { options }, None) => Value::Text(options[0].to_string()),
            (ParamKind::Choice { options }, Some(Value::Text(t))) => {
                if !options.contains(&t.as_str()) {
                    return Err(format!(
                        "«{}»: «{t}», а можно: {}",
                        spec.name,
                        options.join(", ")
                    ));
                }
                Value::Text(t.clone())
            }
            (kind, Some(v)) => {
                let want = match kind {
                    ParamKind::Number { .. } => "число",
                    ParamKind::Flag { .. } => "true или false",
                    ParamKind::Choice { .. } => "имя варианта в кавычках",
                };
                return Err(format!("«{}»: {v:?}, а нужно {want}", spec.name));
            }
        };
        out.insert(spec.name.to_string(), value);
    }
    Ok(Values(out))
}

#[cfg(test)]
mod tests;
