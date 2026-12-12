//! Данные игры для интерфейса (шаг И.3а, `docs/game-ui.md`, «Привязка к движку»).
//!
//! Игра кладёт значения по путям: `game.hero.hp`, `game.hero.coins`. В разметке путь
//! пишется как есть: `Bar(game.hero.hp / game.hero.hp_max)`,
//! `Text("Монеты: \(game.hero.coins)")`, `.when(game.hero.hp < 2) { … }`. Поменялось
//! значение — экран пересчитывает вид и тексты (без разбора файла и без сборки заново).

use std::collections::BTreeMap;

use crate::UiError;
use crate::syntax::{Arg, Pos, Value};

/// С чего начинаются пути к данным игры.
/// `screen` — данные логики экрана (ЛЭ.1): пишет только скрипт экрана, в сохранения
/// они не идут.
pub const ROOTS: &[&str] = &["game", "settings", "story", "screen", "window"];

/// Форма окна (Ад.2): узкое — короче 3:2 (4:3, 5:4, стоя), широкое — шире 2:1 (21:9,
/// телефон лёжа), стоя — выше, чем шире. Обычное — всё между (16:9, 16:10).
pub const NARROW_ASPECT: f32 = 1.5;
pub const WIDE_ASPECT: f32 = 2.0;

/// Значения игры по путям.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiData {
    values: BTreeMap<String, Value>,
}

impl UiData {
    /// Число по пути. `true` — значение поменялось.
    pub fn set_number(&mut self, path: &str, v: f64) -> bool {
        self.put(path, Value::Number(v as f32))
    }

    /// Строка по пути.
    pub fn set_text(&mut self, path: &str, v: &str) -> bool {
        self.put(path, Value::Text(v.to_owned()))
    }

    /// Да или нет по пути: в разметке `true`, `false`.
    pub fn set_flag(&mut self, path: &str, v: bool) -> bool {
        self.put(path, Value::Name(if v { "true" } else { "false" }.into()))
    }

    fn put(&mut self, path: &str, v: Value) -> bool {
        debug_assert!(
            is_path(path),
            "путь данных начинается с game. или settings."
        );
        if self.values.get(path) == Some(&v) {
            return false;
        }
        self.values.insert(path.to_owned(), v);
        true
    }

    /// Стирает путь `prefix` и всё под ним (`screen` → `screen.*`). Возвращает
    /// стёртые пути.
    pub fn remove_under(&mut self, prefix: &str) -> Vec<String> {
        let gone: Vec<String> = self
            .values
            .keys()
            .filter(|k| {
                k.strip_prefix(prefix)
                    .is_some_and(|r| r.is_empty() || r.starts_with('.'))
            })
            .cloned()
            .collect();
        for k in &gone {
            self.values.remove(k);
        }
        gone
    }

    /// Значение по пути.
    pub fn get(&self, path: &str) -> Option<&Value> {
        self.values.get(path)
    }

    /// Пути, которые игра задала, по алфавиту.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.values.keys().map(String::as_str)
    }

    /// Игра не дала ни одного значения. Окно (`window.*`, Ад.2) экран знает сам, оно
    /// не в счёт.
    pub fn is_empty(&self) -> bool {
        self.values.keys().all(|k| k.starts_with("window."))
    }
}

/// Имя — путь к данным игры (`game.…`, `settings.…`).
pub fn is_path(name: &str) -> bool {
    name.split_once('.')
        .is_some_and(|(root, rest)| ROOTS.contains(&root) && !rest.is_empty())
}

/// В значении есть путь к данным игры: оно «живое» и считается заново, когда данные
/// меняются.
pub fn is_live(v: &Value) -> bool {
    match v {
        Value::Name(n) => is_path(n),
        Value::Call(_, args) => args.iter().any(|a| is_live(&a.value)),
        Value::Op(a, _, b) => is_live(a) || is_live(b),
        Value::If(c, a, b) => is_live(c) || is_live(a) || is_live(b),
        _ => false,
    }
}

/// Считает живое значение по данным `data`: пути — в значения, формулы — в числа,
/// сравнения — в `true`/`false`, выбор — в один из вариантов. Пока игра не дала ни
/// одного значения, путь считается нулём: экран можно смотреть и без игры.
pub fn compute(v: &Value, pos: Pos, data: &UiData) -> Result<Value, UiError> {
    // Формат числа во вставке (ТК.3б): число — строкой по формату.
    if let Value::Call(f, args) = v
        && f == FORMAT
        && let [
            value,
            Arg {
                value: Value::Text(spec),
                ..
            },
        ] = &args[..]
    {
        let n = compute(&value.value, value.pos, data)?;
        return Ok(match (n, NumberFormat::parse(spec)) {
            (Value::Number(n), Ok(fmt)) => Value::Text(fmt.show(f64::from(n))),
            (other, _) => Value::Text(show(&other)),
        });
    }
    if !is_live(v) {
        return Ok(v.clone());
    }
    match v {
        Value::Name(n) => match data.get(n) {
            Some(v) => Ok(v.clone()),
            None if data.is_empty() => Ok(Value::Number(0.0)),
            None => Err(missing(n, pos, data)),
        },
        // Форма числа (И.10а): число, код языка, формы — в одну форму.
        Value::Call(f, args) if f == "plural" && args.len() >= 3 => {
            let forms: Vec<&str> = args[2..]
                .iter()
                .filter_map(|a| match &a.value {
                    Value::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            let lang = match &args[1].value {
                Value::Text(t) => t.as_str(),
                _ => "",
            };
            let i = match compute(&args[0].value, args[0].pos, data)? {
                Value::Number(n) => crate::lang::plural_form(lang, f64::from(n)),
                _ => forms.len().saturating_sub(1),
            };
            Ok(Value::Text(
                forms.get(i).copied().unwrap_or_default().to_owned(),
            ))
        }
        Value::Call(f, args) => Ok(Value::Call(
            f.clone(),
            args.iter()
                .map(|a| {
                    Ok(Arg {
                        name: a.name.clone(),
                        value: compute(&a.value, a.pos, data)?,
                        pos: a.pos,
                    })
                })
                .collect::<Result<_, UiError>>()?,
        )),
        Value::If(c, yes, no) => {
            if truth(&compute(c, pos, data)?, pos)? {
                compute(yes, pos, data)
            } else {
                compute(no, pos, data)
            }
        }
        Value::Op(a, op, b) => {
            let a = compute(a, pos, data)?;
            let b = compute(b, pos, data)?;
            operate(&a, *op, &b, pos)
        }
        other => Ok(other.clone()),
    }
}

/// Да или нет: `true`/`false`, число не ноль.
pub fn truth(v: &Value, pos: Pos) -> Result<bool, UiError> {
    match v {
        Value::Name(n) if n == "true" => Ok(true),
        Value::Name(n) if n == "false" => Ok(false),
        Value::Number(n) => Ok(*n != 0.0),
        other => Err(UiError::Meaning {
            pos,
            message: format!(
                "здесь нужно «да или нет» (сравнение, true, false), а получилось: {}",
                other.kind()
            ),
        }),
    }
}

fn flag(b: bool) -> Value {
    Value::Name(if b { "true" } else { "false" }.into())
}

fn operate(a: &Value, op: char, b: &Value, pos: Pos) -> Result<Value, UiError> {
    let cmp = |o: std::cmp::Ordering| -> bool {
        use std::cmp::Ordering::*;
        match op {
            '<' => o == Less,
            '>' => o == Greater,
            '≤' => o != Greater,
            '≥' => o != Less,
            '=' => o == Equal,
            _ => o != Equal,
        }
    };
    let out = match (a, b) {
        (Value::Number(x), Value::Number(y)) => match op {
            '+' => Some(Value::Number(x + y)),
            '-' => Some(Value::Number(x - y)),
            '*' => Some(Value::Number(x * y)),
            '/' => Some(Value::Number(if *y == 0.0 { 0.0 } else { x / y })),
            _ => x.partial_cmp(y).map(|o| flag(cmp(o))),
        },
        (Value::Percent(x), Value::Number(y)) if matches!(op, '*' | '/') => {
            Some(Value::Percent(if op == '*' {
                x * y
            } else if *y == 0.0 {
                0.0
            } else {
                x / y
            }))
        }
        (Value::Number(x), Value::Percent(y)) if op == '*' => Some(Value::Percent(x * y)),
        (Value::Text(x), Value::Text(y)) if op == '+' => Some(Value::Text(format!("{x}{y}"))),
        (x, y) if matches!(op, '=' | '≠') => Some(flag((x == y) == (op == '='))),
        _ => None,
    };
    out.ok_or_else(|| UiError::Meaning {
        pos,
        message: format!(
            "формула {} {op} {} не считается: числа складываются и сравниваются с числами",
            a.kind(),
            b.kind()
        ),
    })
}

/// Значение как текст для вставки в строку: целые без точки.
/// Имя вызова «формат числа» во вставке `\(значение, формат)` (ТК.3б).
pub const FORMAT: &str = "format";

/// Формат числа во вставке (ТК.3б): `000` — не меньше трёх цифр (007), `0.00` — два
/// знака после точки, `+0` — всегда со знаком, `0 000` — тысячи через пробел, `0%` —
/// доля как проценты (0.25 → 25%), `m:ss` и `h:mm:ss` — секунды как часы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberFormat {
    pub digits: u8,
    pub decimals: u8,
    pub sign: bool,
    pub groups: bool,
    pub percent: bool,
    /// Часы: 0 — нет; 2 — `m:ss`, 3 — `h:mm:ss`.
    pub clock: u8,
}

impl NumberFormat {
    pub const HELP: &'static str = "000 (не меньше трёх цифр), 0.00 (два знака после точки), +0 (со знаком), 0 000 (тысячи через пробел), 0% (проценты), m:ss или h:mm:ss (секунды как часы)";

    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut f = Self {
            digits: 1,
            decimals: 0,
            sign: false,
            groups: false,
            percent: false,
            clock: 0,
        };
        match spec {
            "m:ss" | "mm:ss" => {
                f.clock = 2;
                f.digits = if spec.starts_with("mm") { 2 } else { 1 };
                return Ok(f);
            }
            "h:mm:ss" | "hh:mm:ss" => {
                f.clock = 3;
                f.digits = if spec.starts_with("hh") { 2 } else { 1 };
                return Ok(f);
            }
            _ => {}
        }
        let mut rest = spec;
        if let Some(r) = rest.strip_prefix('+') {
            f.sign = true;
            rest = r;
        }
        if let Some(r) = rest.strip_suffix('%') {
            f.percent = true;
            rest = r;
        }
        let (int, frac) = rest.split_once('.').unwrap_or((rest, ""));
        let ok = |s: &str| s.chars().all(|c| c == '0' || c == ' ');
        if int.is_empty() || !ok(int) || !frac.chars().all(|c| c == '0') {
            return Err(format!("непонятный формат «{spec}»; бывает {}", Self::HELP));
        }
        f.groups = int.contains(' ');
        if !f.groups {
            f.digits = int.len().min(20) as u8;
        }
        f.decimals = frac.len().min(6) as u8;
        Ok(f)
    }

    /// Число строкой по формату.
    pub fn show(self, n: f64) -> String {
        if self.clock > 0 {
            let neg = n < 0.0;
            let s = n.abs().floor() as u64;
            let body = if self.clock == 3 {
                format!(
                    "{:0w$}:{:02}:{:02}",
                    s / 3600,
                    s / 60 % 60,
                    s % 60,
                    w = self.digits as usize
                )
            } else {
                format!("{:0w$}:{:02}", s / 60, s % 60, w = self.digits as usize)
            };
            return if neg { format!("-{body}") } else { body };
        }
        let v = if self.percent { n * 100.0 } else { n };
        let text = format!("{:.*}", self.decimals as usize, v.abs());
        let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
        let mut int = format!("{int:0>w$}", w = self.digits as usize);
        if self.groups {
            let digits: Vec<char> = int.chars().collect();
            // Группы по три цифры справа, через неразрывный пробел.
            let n = digits.len();
            let head = n % 3;
            let mut parts = Vec::new();
            if head > 0 {
                parts.push(digits[..head].iter().collect::<String>());
            }
            for c in digits[head..].chunks(3) {
                parts.push(c.iter().collect());
            }
            int = parts.join("\u{a0}");
        }
        let zero = v.abs() < 0.5 * 10f64.powi(-i32::from(self.decimals));
        let sign = if v < 0.0 && !zero {
            "-"
        } else if self.sign && !zero {
            "+"
        } else {
            ""
        };
        let mut out = format!("{sign}{int}");
        if !frac.is_empty() {
            out.push('.');
            out.push_str(frac);
        }
        if self.percent {
            out.push('%');
        }
        out
    }
}

pub fn show(v: &Value) -> String {
    match v {
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e9 => format!("{}", *n as i64),
        Value::Number(n) => format!("{n:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned(),
        Value::Percent(n) => format!("{n}%"),
        Value::Text(t) | Value::Name(t) => t.clone(),
        other => other.kind().to_owned(),
    }
}

fn missing(name: &str, pos: Pos, data: &UiData) -> UiError {
    let known: Vec<&str> = data.paths().collect();
    let hint = match crate::model::suggest(name, &known) {
        Some(s) => format!(" Может, {s}?"),
        None => format!(" Есть: {}.", known.join(", ")),
    };
    UiError::Meaning {
        pos,
        message: format!("игра не даёт «{name}».{hint}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    fn expr(src: &str) -> Value {
        let doc = parse(&format!("screen S {{ Rect().x({src}) }}")).unwrap();
        doc.screens[0].children[0].modifiers[0].args[0]
            .value
            .clone()
    }

    /// Формат числа во вставке (ТК.3б).
    #[test]
    fn numbers_are_shown_by_format() {
        let f = |spec: &str, n: f64| NumberFormat::parse(spec).unwrap().show(n);
        assert_eq!(f("000", 7.0), "007");
        assert_eq!(f("0.00", 1.236), "1.24");
        assert_eq!(f("+0", 5.0), "+5");
        assert_eq!(f("+0", -5.0), "-5");
        assert_eq!(f("+0", 0.0), "0");
        assert_eq!(f("0 000", 1234567.0), "1\u{a0}234\u{a0}567");
        assert_eq!(f("0 000", 12.0), "12");
        assert_eq!(f("0%", 0.256), "26%");
        assert_eq!(f("m:ss", 125.9), "2:05");
        assert_eq!(f("h:mm:ss", 3725.0), "1:02:05");
        assert!(NumberFormat::parse("abc").unwrap_err().contains("000"));
        let doc = parse(r#"screen S { Text("Счёт: \(game.score, 00000) за \(game.time, m:ss)") }"#)
            .unwrap();
        let mut data = UiData::default();
        data.set_number("game.score", 42.0);
        data.set_number("game.time", 61.0);
        let text = &doc.screens[0].children[0].args[0].value;
        let Value::Call(_, parts) = text else {
            panic!("{text:?}")
        };
        let shown: String = parts
            .iter()
            .map(|p| show(&compute(&p.value, p.pos, &data).unwrap()))
            .collect();
        assert_eq!(shown, "Счёт: 00042 за 1:01");
        assert!(parse(r#"screen S { Text("\(game.x, abc)") }"#).is_err());
    }

    #[test]
    fn live_values_follow_the_data() {
        let mut d = UiData::default();
        let p = Pos::default();
        // Без данных путь — ноль.
        assert_eq!(
            compute(&expr("game.hero.hp + 1"), p, &d).unwrap(),
            Value::Number(1.0)
        );
        assert!(d.set_number("game.hero.hp", 3.0));
        assert!(!d.set_number("game.hero.hp", 3.0));
        d.set_number("game.hero.hp_max", 4.0);
        assert_eq!(
            compute(&expr("game.hero.hp / game.hero.hp_max"), p, &d).unwrap(),
            Value::Number(0.75)
        );
        assert_eq!(
            compute(&expr("game.hero.hp < 2 ? 10 : 20"), p, &d).unwrap(),
            Value::Number(20.0)
        );
        assert_eq!(
            compute(&expr("game.hero.hp == 3"), p, &d).unwrap(),
            Value::Name("true".into())
        );
        let e = compute(&expr("game.hero.hpp"), p, &d)
            .unwrap_err()
            .to_string();
        assert!(e.contains("Может, game.hero.hp?"), "{e}");
        assert!(!is_live(&expr("width < 1280")));
    }

    #[test]
    fn numbers_are_shown_without_extra_zeros() {
        assert_eq!(show(&Value::Number(12.0)), "12");
        assert_eq!(show(&Value::Number(0.5)), "0.5");
        assert_eq!(show(&Value::Number(1.0 / 3.0)), "0.33");
    }
}
