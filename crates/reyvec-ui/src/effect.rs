//! Ползунки живых фонов (Эф.1): значения из экрана поверх шапки файла эффекта.
//!
//! Шапку файла (`// @param`, `// @choice`, `// @color`) разбирает `reyvec-fx`: он же
//! готовит эффекты сцен 2D и 3D для видеокарты (Ар.5б). Здесь — только то, что пишут в
//! экране: `shader("engine:/fx/ogon.slang", speed: 2, shape: "Сетка", tint: #3AA0FF)`.

pub use reyvec_fx::{ColorParam, EffectSpec, MAX_NUMBERS, Param, ParamKind, prelude};

use crate::image::{self, ImageId};
use reyvec_fx::Value;
use reyvec_vector::Color;

/// Значения для буфера: по умолчанию из шапки, поверх — названные в экране. Имена,
/// которых у эффекта нет, и выборы с незнакомым вариантом возвращаются вторым списком.
pub fn resolve(
    spec: &EffectSpec,
    args: &EffectArgs,
) -> ([f32; MAX_NUMBERS], [f32; 3], Vec<String>) {
    spec.resolve(args.iter().map(|(name, value)| {
        let value = match value {
            ArgValue::Number(n) => Value::Number(n),
            ArgValue::Word(w) => Value::Word(image::path(w)),
            ArgValue::Color(c) => Value::Color([c.r, c.g, c.b]),
        };
        (image::path(name), value)
    }))
}

/// Значение настройки, как его написали в экране.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArgValue {
    Number(f32),
    /// Вариант выбора словом (`shape: "Сетка"`), номер в общем списке строк.
    Word(ImageId),
    Color(Color),
}

/// Названные в экране настройки живого фона (Эф.1). Хранится прямо в [`crate::model::Look`],
/// поэтому без кучи: не больше [`MAX_ARGS`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectArgs {
    items: [Option<(ImageId, ArgValue)>; MAX_ARGS],
}

/// Сколько настроек можно назвать в одном `shader(…)`: все числа и цвет.
pub const MAX_ARGS: usize = MAX_NUMBERS + 1;

impl EffectArgs {
    /// Добавляет настройку; места нет — `false`.
    pub fn push(&mut self, name: &str, value: ArgValue) -> bool {
        let id = image::intern(name);
        if let Some(slot) = self
            .items
            .iter_mut()
            .find(|s| s.is_none_or(|(n, _)| n == id))
        {
            *slot = Some((id, value));
            return true;
        }
        false
    }

    pub fn iter(&self) -> impl Iterator<Item = (ImageId, ArgValue)> + '_ {
        self.items.iter().flatten().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.items.iter().all(Option::is_none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"// @param speed "Скорость" 0..3 = 1
// @choice shape "Форма" Полосы|Круг|Сетка = Круг
// @color tint "Цвет" #FF8000
float4 effect(float2 uv, float2 size, float time) { return 1; }
"#;

    #[test]
    fn screen_values_override_defaults() {
        let s = EffectSpec::parse(FILE).unwrap();
        let mut a = EffectArgs::default();
        a.push("speed", ArgValue::Number(2.5));
        a.push("shape", ArgValue::Word(image::intern("Сетка")));
        a.push("tint", ArgValue::Color(Color::from_srgb8(255, 255, 255)));
        a.push("nope", ArgValue::Number(1.0));
        let (v, tint, unknown) = resolve(&s, &a);
        assert_eq!(v[..2], [2.5, 2.0]);
        assert!((tint[0] - 1.0).abs() < 1e-4);
        assert_eq!(unknown, ["nope"]);
    }
}
