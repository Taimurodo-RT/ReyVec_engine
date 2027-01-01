//! Шапка файла эффекта (Эф.1) и его настройки — общие у живых фонов интерфейса и
//! эффектов в сценах 2D и 3D. Видеокарта получает уже разобранное ([`look`], Ар.5б).
//!
//! Ползунки живых фонов: шапка файла эффекта и значения из экрана.
//!
//! Файл эффекта (`ui/fx/*.slang` игры или `engine:/fx/*.slang` с полки движка) может
//! объявить в комментариях свои настройки — по строке на каждую:
//!
//! ```text
//! // @param speed "Скорость" 0..3 = 1
//! // @choice shape "Форма" Полосы|Круг|Сетка = Круг
//! // @color tint "Цвет" #FF7A1A
//! ```
//!
//! Имя — латиницей (оно же имя в шейдере и в экране), подпись — для ползунка, дальше
//! диапазон ползунка и значение по умолчанию (у выбора — варианты через `|`, у цвета —
//! цвет). Чисел и выборов вместе не больше [`MAX_NUMBERS`], цвет один.
//!
//! В экране значения пишутся по именам: `shader("engine:/fx/ogon.slang", speed: 2,
//! shape: "Сетка", tint: #3AA0FF)`; не названное берёт значение по умолчанию. Значение
//! может идти из данных игры (`speed: game.hero.hp / 3`): пока пути нет, тоже по
//! умолчанию.
//!
//! В шейдер имена попадают строками `#define` перед кодом файла ([`prelude`]): число —
//! `float`, выбор — `int` (номер варианта с 0), цвет — `float3` (линейный).

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use std::collections::BTreeMap;

use reyvec_frame::{EffectArg, EffectLook};
use reyvec_vector::Color;

/// Сколько чисел и выборов может объявить эффект: столько свободных мест у прямоугольника
/// живого фона в буфере видеокарты.
pub const MAX_NUMBERS: usize = reyvec_frame::paint::EFFECT_NUMBERS;

/// Одна настройка эффекта из шапки файла.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// Имя латиницей: в шейдере и в экране.
    pub name: String,
    /// Подпись ползунка.
    pub label: String,
    pub kind: ParamKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamKind {
    /// Число: диапазон ползунка и значение по умолчанию. Вне диапазона тоже можно.
    Number { min: f32, max: f32, default: f32 },
    /// Выбор из вариантов; по умолчанию — номер варианта.
    Choice {
        options: Vec<String>,
        default: usize,
    },
}

impl Param {
    /// Значение по умолчанию числом (у выбора — номер варианта).
    pub fn default_value(&self) -> f32 {
        match &self.kind {
            ParamKind::Number { default, .. } => *default,
            ParamKind::Choice { default, .. } => *default as f32,
        }
    }
}

/// Цвет эффекта из шапки (`// @color`).
#[derive(Clone, Debug, PartialEq)]
pub struct ColorParam {
    pub name: String,
    pub label: String,
    /// sRGB, как в файле: `#RRGGBB`.
    pub default: [u8; 3],
}

/// Шапка файла эффекта: подпись эффекта и его настройки.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectSpec {
    /// `// @name "Огонь"` — как эффект зовётся в списках; нет — пусто.
    pub title: String,
    /// Первая строка комментария файла: что это за эффект.
    pub about: String,
    /// Числа и выборы по порядку в файле: так же по порядку они лежат в буфере.
    pub params: Vec<Param>,
    pub color: Option<ColorParam>,
}

impl EffectSpec {
    /// Читает шапку. Ошибка — с номером строки файла.
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut spec = Self::default();
        for (i, line) in source.lines().enumerate() {
            let Some(text) = line.trim().strip_prefix("//") else {
                if !line.trim().is_empty() && spec.about.is_empty() {
                    // Код начался, а описания так и не было.
                    spec.about = " ".into();
                }
                continue;
            };
            let text = text.trim();
            let at = |e: String| format!("строка {}: {e}", i + 1);
            if let Some(rest) = text.strip_prefix('@') {
                spec.read_line(rest).map_err(at)?;
            } else if spec.about.is_empty() && !text.is_empty() {
                spec.about = text.to_owned();
            }
        }
        spec.about = spec.about.trim().to_owned();
        Ok(spec)
    }

    fn read_line(&mut self, line: &str) -> Result<(), String> {
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        if word == "name" {
            self.title = quoted(rest)?.0;
            return Ok(());
        }
        let (name, rest) = rest
            .split_once(char::is_whitespace)
            .ok_or_else(|| format!("@{word}: после слова — имя латиницей и подпись в кавычках"))?;
        if !is_ident(name) {
            return Err(format!(
                "@{word} {name}: имя — латиница, цифры и _, с буквы (оно же имя в шейдере)"
            ));
        }
        let taken = self.params.iter().any(|p| p.name == name)
            || self.color.as_ref().is_some_and(|c| c.name == name);
        if taken {
            return Err(format!("@{word} {name}: такое имя уже есть"));
        }
        let (label, rest) = quoted(rest.trim())?;
        let rest = rest.trim();
        match word {
            "param" => {
                let (range, default) = rest
                    .split_once('=')
                    .ok_or_else(|| format!("@param {name}: ждал «0..3 = 1»"))?;
                let (min, max) = range
                    .trim()
                    .split_once("..")
                    .ok_or_else(|| format!("@param {name}: диапазон пишется «0..3»"))?;
                let num = |s: &str| {
                    s.trim()
                        .parse::<f32>()
                        .map_err(|_| format!("@param {name}: «{}» — не число", s.trim()))
                };
                let (min, max, default) = (num(min)?, num(max)?, num(default)?);
                if min >= max {
                    return Err(format!("@param {name}: начало диапазона меньше конца"));
                }
                self.push(Param {
                    name: name.to_owned(),
                    label,
                    kind: ParamKind::Number { min, max, default },
                })
            }
            "choice" => {
                let (list, default) = rest
                    .split_once('=')
                    .ok_or_else(|| format!("@choice {name}: ждал «А|Б|В = Б»"))?;
                let options: Vec<String> = list.split('|').map(|s| s.trim().to_owned()).collect();
                if options.len() < 2 || options.iter().any(String::is_empty) {
                    return Err(format!(
                        "@choice {name}: вариантов — два или больше, через |"
                    ));
                }
                let default = default.trim();
                let default = options
                    .iter()
                    .position(|o| o == default)
                    .ok_or_else(|| format!("@choice {name}: «{default}» нет среди вариантов"))?;
                self.push(Param {
                    name: name.to_owned(),
                    label,
                    kind: ParamKind::Choice { options, default },
                })
            }
            "color" => {
                if self.color.is_some() {
                    return Err("@color: цвет у эффекта один".into());
                }
                let default = color_from_text(rest)
                    .map(|[r, g, b, _]| [r, g, b])
                    .ok_or_else(|| format!("@color {name}: ждал цвет вида #FF7A1A"))?;
                self.color = Some(ColorParam {
                    name: name.to_owned(),
                    label,
                    default,
                });
                Ok(())
            }
            _ => Err(format!(
                "@{word}: незнакомое слово; бывают @name, @param, @choice, @color"
            )),
        }
    }

    fn push(&mut self, p: Param) -> Result<(), String> {
        if self.params.len() == MAX_NUMBERS {
            return Err(format!("чисел и выборов у эффекта не больше {MAX_NUMBERS}"));
        }
        self.params.push(p);
        Ok(())
    }

    /// Номер числа или выбора по имени.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|p| p.name == name)
    }

    /// Значения по умолчанию для буфера.
    pub fn defaults(&self) -> [f32; MAX_NUMBERS] {
        let mut out = [0.0; MAX_NUMBERS];
        for (o, p) in out.iter_mut().zip(&self.params) {
            *o = p.default_value();
        }
        out
    }

    /// Цвет по умолчанию, линейный; без `@color` — белый.
    pub fn default_tint(&self) -> [f32; 3] {
        self.color.as_ref().map_or([1.0; 3], |c| {
            let l = Color::from_srgb8(c.default[0], c.default[1], c.default[2]);
            [l.r, l.g, l.b]
        })
    }

    /// Значения для буфера: по умолчанию, поверх — названные. Имена, которых у эффекта
    /// нет, и выборы с незнакомым вариантом возвращаются вторым списком.
    pub fn resolve<N: AsRef<str>>(
        &self,
        args: impl IntoIterator<Item = (N, Value)>,
    ) -> ([f32; MAX_NUMBERS], [f32; 3], Vec<String>) {
        let mut values = self.defaults();
        let mut tint = self.default_tint();
        let mut unknown = Vec::new();
        for (name, value) in args {
            let name = name.as_ref();
            if let Some(c) = &self.color
                && c.name == name
            {
                match value {
                    Value::Color(c) => tint = c,
                    _ => unknown.push(format!("{name}: ждал цвет")),
                }
                continue;
            }
            let Some(i) = self.index(name) else {
                unknown.push(name.to_owned());
                continue;
            };
            match (value, &self.params[i].kind) {
                (Value::Number(n), _) => values[i] = n,
                (Value::Word(w), ParamKind::Choice { options, .. }) => {
                    match options.iter().position(|o| *o == w) {
                        Some(k) => values[i] = k as f32,
                        None => unknown.push(format!("{name}: нет варианта «{w}»")),
                    }
                }
                (Value::Word(_), ParamKind::Number { .. }) => {
                    unknown.push(format!("{name}: ждал число"));
                }
                (Value::Color(_), _) => unknown.push(format!("{name}: ждал число")),
            }
        }
        (values, tint, unknown)
    }
}

/// Значение настройки эффекта, как его назвали: число, вариант выбора словом или
/// цвет (линейный).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Word(String),
    Color([f32; 3]),
}

/// Цвет «#RRGGBB» или «#RRGGBBAA» в sRGB-байтах; другое — `None`.
pub fn color_from_text(text: &str) -> Option<[u8; 4]> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.is_ascii() || (hex.len() != 6 && hex.len() != 8) {
        return None;
    }
    let byte = |k: usize| u8::from_str_radix(&hex[k..k + 2], 16).ok();
    Some([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if hex.len() == 8 { byte(6)? } else { 255 },
    ])
}

/// Эффект из файла, готовый для видеокарты (Ар.5б): шапка `source` разобрана, строки
/// `#define` собраны, настройки `args` из сцены легли поверх значений по умолчанию.
/// Что не легло (ошибка шапки, незнакомое имя, цвет с ошибкой) — в `notes`.
pub fn look(source: &str, args: &BTreeMap<String, EffectArg>) -> EffectLook {
    let mut notes = Vec::new();
    let spec = match EffectSpec::parse(source) {
        Ok(s) => s,
        Err(e) => {
            notes.push(format!("шапка: {e}"));
            EffectSpec::default()
        }
    };
    let mut values = Vec::new();
    for (name, v) in args {
        let v = match v {
            EffectArg::Number(n) => Value::Number(*n),
            EffectArg::Text(t) if t.starts_with('#') => match color_from_text(t) {
                Some([r, g, b, _]) => {
                    let l = Color::from_srgb8(r, g, b);
                    Value::Color([l.r, l.g, l.b])
                }
                None => {
                    notes.push(format!("{name}: ждал цвет вида #F5A54A, а здесь «{t}»"));
                    continue;
                }
            },
            EffectArg::Text(t) => Value::Word(t.clone()),
        };
        values.push((name, v));
    }
    let (numbers, tint, unknown) = spec.resolve(values);
    notes.extend(unknown.into_iter().map(|u| format!("нет настройки «{u}»")));
    EffectLook {
        prelude: prelude(&spec).into(),
        numbers,
        tint,
        notes,
    }
}

/// Строки `#define` для шейдера: имена из шапки — места в буфере
/// (`fx_numbers`, `fx_tint` из `shaders/include/game_ui_fx_lib.slang`).
pub fn prelude(spec: &EffectSpec) -> String {
    let mut out = String::new();
    for (i, p) in spec.params.iter().enumerate() {
        let at = format!("fx_numbers[{i}]");
        match p.kind {
            ParamKind::Number { .. } => out.push_str(&format!("#define {} ({at})\n", p.name)),
            ParamKind::Choice { .. } => {
                out.push_str(&format!("#define {} (int({at} + 0.5))\n", p.name));
            }
        }
    }
    if let Some(c) = &spec.color {
        out.push_str(&format!("#define {} (fx_tint)\n", c.name));
    }
    out
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !s.starts_with("fx_")
}

/// Строка в кавычках в начале `s` и что после неё.
fn quoted(s: &str) -> Result<(String, &str), String> {
    let rest = s
        .strip_prefix('"')
        .ok_or_else(|| "подпись пишется в кавычках: \"Скорость\"".to_owned())?;
    let end = rest
        .find('"')
        .ok_or_else(|| "нет закрывающей кавычки у подписи".to_owned())?;
    Ok((rest[..end].to_owned(), &rest[end + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"// Огонь снизу вверх.
// @name "Огонь"
// @param speed "Скорость" 0..3 = 1
// @choice shape "Форма" Полосы|Круг|Сетка = Круг
// @color tint "Цвет" #FF8000

float4 effect(float2 uv, float2 size, float time) { return 1; }
"#;

    #[test]
    fn header_is_read() {
        let s = EffectSpec::parse(FILE).unwrap();
        assert_eq!(s.title, "Огонь");
        assert_eq!(s.about, "Огонь снизу вверх.");
        assert_eq!(s.params.len(), 2);
        assert_eq!(s.params[0].label, "Скорость");
        assert_eq!(
            s.params[0].kind,
            ParamKind::Number {
                min: 0.0,
                max: 3.0,
                default: 1.0
            }
        );
        assert_eq!(s.defaults()[..2], [1.0, 1.0]);
        assert_eq!(s.color.as_ref().unwrap().default, [255, 128, 0]);
    }

    #[test]
    fn prelude_names_buffer_places() {
        let s = EffectSpec::parse(FILE).unwrap();
        let p = prelude(&s);
        assert!(p.contains("#define speed (fx_numbers[0])"));
        assert!(p.contains("#define shape (int(fx_numbers[1] + 0.5))"));
        assert!(p.contains("#define tint (fx_tint)"));
    }

    #[test]
    fn named_values_override_defaults() {
        let s = EffectSpec::parse(FILE).unwrap();
        let (v, tint, unknown) = s.resolve([
            ("speed", Value::Number(2.5)),
            ("shape", Value::Word("Сетка".into())),
            ("tint", Value::Color([1.0; 3])),
            ("nope", Value::Number(1.0)),
        ]);
        assert_eq!(v[..2], [2.5, 2.0]);
        assert!((tint[0] - 1.0).abs() < 1e-4);
        assert_eq!(unknown, ["nope"]);
    }

    /// Настройки из сцены ложатся поверх шапки, слово выбора — номером варианта, цвет —
    /// линейным; строки `#define` готовы.
    #[test]
    fn scene_args_become_a_look() {
        let args = |a: &[(&str, EffectArg)]| {
            a.iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect::<BTreeMap<_, _>>()
        };
        let l = look(
            FILE,
            &args(&[
                ("speed", EffectArg::Number(2.5)),
                ("shape", EffectArg::Text("Полосы".into())),
                ("tint", EffectArg::Text("#FFFFFF".into())),
                ("nope", EffectArg::Number(1.0)),
            ]),
        );
        assert_eq!(l.numbers[..2], [2.5, 0.0]);
        assert!(
            l.tint.iter().all(|&c| (c - 1.0).abs() < 1e-4),
            "{:?}",
            l.tint
        );
        assert_eq!(l.notes, ["нет настройки «nope»"]);
        assert!(l.prelude.contains("#define speed (fx_numbers[0])"));
        let l = look(FILE, &args(&[("tint", EffectArg::Text("#XYZ".into()))]));
        assert_eq!(l.numbers[..2], [1.0, 1.0]);
        assert!(l.tint[0] > 0.99 && l.tint[1] < 0.6, "{:?}", l.tint);
        assert_eq!(l.notes.len(), 1, "{:?}", l.notes);
        let l = look(
            "// @param x \"X\" 3..1 = 0\nfloat4 effect()",
            &BTreeMap::new(),
        );
        assert!(l.notes[0].starts_with("шапка: строка 1"), "{:?}", l.notes);
        assert!(l.prelude.is_empty());
    }

    #[test]
    fn bad_headers_say_where() {
        let e = EffectSpec::parse("// @param Скорость \"С\" 0..1 = 0").unwrap_err();
        assert!(e.starts_with("строка 1"), "{e}");
        let e = EffectSpec::parse("// @param s \"С\" 3..1 = 0").unwrap_err();
        assert!(e.contains("меньше"), "{e}");
        let e = EffectSpec::parse("// @choice c \"В\" А|Б = Г").unwrap_err();
        assert!(e.contains("нет среди"), "{e}");
        let many: String = (0..=MAX_NUMBERS)
            .map(|i| format!("// @param p{i} \"П\" 0..1 = 0\n"))
            .collect();
        assert!(EffectSpec::parse(&many).is_err());
    }

    #[test]
    fn file_without_header_has_no_params() {
        let s = EffectSpec::parse("float4 effect(float2 uv, float2 s, float t) { }").unwrap();
        assert!(s.params.is_empty() && s.color.is_none());
    }
}
