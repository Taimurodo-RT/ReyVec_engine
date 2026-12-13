//! Стили и темы (шаг И.2а, `docs/game-ui.md`, раздел «Стили и темы»).
//!
//! - **Тема** — набор переменных; `var(имя)` читает ближайшее `.var(имя: …)` вверх по
//!   дереву, а если его нет — переменную активной темы.
//! - **Стиль** — путь селекторов (`MainMenu > Column > Button` при вложенности; звено
//!   «внутри» значит на любой глубине) и модификаторы.
//! - **Лестница силы** снизу вверх: вид → класс → вложенный → модификатор у блока; на
//!   одной ступени — записанное позже. Подсчёта «веса», как в CSS, нет.
//! - **Базовые стили темы** (И.14г, `theme Имя { style Button { … } }`) лежат под всей
//!   лестницей: действуют, только пока тема включена, и любой стиль из файла стилей или
//!   экрана сильнее их, какой бы ступени он ни был.
//!
//! Сопоставление идёт один раз, когда строится экран, а не каждый кадр.

use std::collections::HashMap;
use std::rc::Rc;

use crate::UiError;
use crate::data::is_live;
use crate::syntax::{AnimationDecl, Arg, Modifier, Pos, Selector, StyleRule, ThemeDecl, Value};

/// Ступень лестницы силы стиля.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rung {
    /// `style Button`
    Kind,
    /// `style danger`, `style Button.big`
    Class,
    /// `style MainMenu { Button { } }`
    Nested,
}

/// Стиль, развёрнутый из вложенных: полный путь селекторов.
#[derive(Clone, Debug)]
pub struct FlatRule {
    pub path: Vec<Selector>,
    pub modifiers: Vec<Modifier>,
    pub rung: Rung,
    /// Порядок записи по всем файлам: при равной ступени побеждает больший.
    pub order: usize,
    /// Откуда: «style Menu Button (styles/menu.rui, строка 4)».
    pub origin: String,
    /// Базовый стиль темы с этим номером в [`StyleSet::themes`] (И.14г); `None` — обычный.
    pub theme: Option<usize>,
    /// Стиль движка (типы текста `Text.h1`…): слабее тем и всех стилей проекта.
    pub system: bool,
}

/// Что известно о блоке для сопоставления со стилями.
#[derive(Clone, Debug)]
pub struct Info {
    pub kind: String,
    pub classes: Vec<String>,
}

fn matches(sel: &Selector, info: &Info) -> bool {
    sel.kind.as_ref().is_none_or(|k| *k == info.kind)
        && sel.classes.iter().all(|c| info.classes.contains(c))
}

/// Все стили и темы экрана.
#[derive(Clone, Debug, Default)]
pub struct StyleSet {
    pub rules: Vec<FlatRule>,
    pub themes: Vec<ThemeDecl>,
    /// Анимации `animation Имя { ... }` (И.6д) из всех файлов; у одинаковых имён
    /// действует записанная позже.
    pub animations: Vec<AnimationDecl>,
    /// Включённая тема: её базовые стили действуют, остальных тем — нет.
    pub active: Option<usize>,
    /// Переменные по умолчанию из `vars { }` всех файлов (раунд 6): слабее темы —
    /// берутся, только если у включённой темы такой нет. У одинаковых имён действует
    /// записанная позже.
    pub defaults: Vec<(String, crate::syntax::Value, Pos)>,
}

impl StyleSet {
    /// Добавляет стили файла `file_name` (для «откуда взялось») в конец порядка.
    pub fn add_rules(&mut self, rules: &[StyleRule], file_name: &str) {
        for r in rules {
            self.flatten(r, &[], file_name, None);
        }
    }

    /// Стили движка (типы текста): действуют при любой теме, но слабее всех остальных.
    pub fn add_system_rules(&mut self, rules: &[StyleRule], file_name: &str) {
        let from = self.rules.len();
        self.add_rules(rules, file_name);
        for r in &mut self.rules[from..] {
            r.system = true;
        }
    }

    /// Добавляет тему и её базовые стили (И.14г). Ответ — номер темы.
    pub fn add_theme(&mut self, theme: ThemeDecl, file_name: &str) -> usize {
        let i = self.themes.len();
        let file = format!("{file_name}, тема {}", theme.name);
        for r in &theme.styles {
            self.flatten(r, &[], &file, Some(i));
        }
        self.themes.push(theme);
        i
    }

    /// Добавляет анимации файла: позже записанная с тем же именем заменяет прежнюю.
    pub fn add_animations(&mut self, list: &[AnimationDecl]) {
        for a in list {
            self.animations.retain(|o| o.name != a.name);
            self.animations.push(a.clone());
        }
    }

    fn flatten(
        &mut self,
        rule: &StyleRule,
        prefix: &[Selector],
        file_name: &str,
        theme: Option<usize>,
    ) {
        let mut path = prefix.to_vec();
        path.push(rule.selector.clone());
        if !rule.modifiers.is_empty() {
            let rung = if path.len() > 1 {
                Rung::Nested
            } else if rule.selector.classes.is_empty() {
                Rung::Kind
            } else {
                Rung::Class
            };
            let name = path
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            self.rules.push(FlatRule {
                path: path.clone(),
                modifiers: rule.modifiers.clone(),
                rung,
                order: self.rules.len(),
                origin: format!("style {name} ({file_name}, строка {})", rule.pos.line),
                theme,
                system: false,
            });
        }
        for n in &rule.nested {
            self.flatten(n, &path, file_name, theme);
        }
    }

    /// Стили, которые действуют на блок `me` внутри `ancestors` (от корня к родителю), в
    /// порядке применения: слабые первыми.
    pub fn matching(&self, me: &Info, ancestors: &[Info]) -> Vec<&FlatRule> {
        let mut found: Vec<&FlatRule> = self
            .rules
            .iter()
            .filter(|r| r.theme.is_none() || r.theme == self.active)
            .filter(|r| {
                let (last, before) = r.path.split_last().expect("путь не пустой");
                if !matches(last, me) {
                    return false;
                }
                // Звенья «внутри»: ближайший подходящий предок для каждого, снизу вверх.
                let mut up = ancestors.iter().rev();
                before
                    .iter()
                    .rev()
                    .all(|sel| up.by_ref().any(|a| matches(sel, a)))
            })
            .collect();
        // Стили движка — ниже всех, базовые стили темы — под всей лестницей проекта.
        found.sort_by_key(|r| (!r.system, r.theme.is_none(), r.rung, r.order));
        found
    }

    /// Имена тем по порядку подключения.
    pub fn theme_names(&self) -> impl Iterator<Item = &str> {
        self.themes.iter().map(|t| t.name.as_str())
    }

    /// Добавляет переменные по умолчанию файла (`vars { }`).
    pub fn add_defaults(&mut self, vars: &[(String, crate::syntax::Value, Pos)]) {
        for v in vars {
            self.defaults.retain(|(n, ..)| *n != v.0);
            self.defaults.push(v.clone());
        }
    }

    /// Переменные темы `theme` (номер в [`Self::themes`]), посчитанные до значений;
    /// чего у темы нет — из `vars { }` файлов.
    pub fn theme_vars(&self, theme: Option<usize>) -> Result<Vars, UiError> {
        let t = theme.and_then(|i| self.themes.get(i));
        // Одна тема из своих переменных и недостающих из vars { }: переменные
        // по умолчанию могут ссылаться на переменные темы и наоборот.
        let mut all = ThemeDecl {
            name: t.map_or_else(|| "по умолчанию".to_owned(), |t| t.name.clone()),
            vars: t.map(|t| t.vars.clone()).unwrap_or_default(),
            styles: Vec::new(),
            pos: t.map_or(Pos::default(), |t| t.pos),
        };
        for d in &self.defaults {
            if !all.vars.iter().any(|(n, ..)| *n == d.0) {
                all.vars.push(d.clone());
            }
        }
        // Ниже темы — цвета (МЭ.3): палитра Material и шкалы (МЭ.4) всегда, роли — если
        // у темы есть seed.
        let mut system: HashMap<String, Value> = crate::colors::palette_vars()
            .iter()
            .chain(crate::scales::scale_vars())
            .cloned()
            .collect();
        let mut done: HashMap<String, Value> = HashMap::new();
        if all.vars.iter().any(|(n, ..)| n == "seed") {
            for key in ["seed", "scheme", "variant", "contrast"] {
                theme_var(&all, key, &mut done, &mut Vec::new(), &system)?;
            }
            system.extend(
                scheme_of(&all, &done)?
                    .map(crate::colors::scheme_vars)
                    .into_iter()
                    .flatten(),
            );
        }
        for (name, ..) in &all.vars {
            let mut stack = Vec::new();
            theme_var(&all, name, &mut done, &mut stack, &system)?;
        }
        for (k, v) in system {
            done.entry(k).or_insert(v);
        }
        Ok(Vars(Rc::new(done)))
    }
}

/// Настройки схемы цветов темы: `seed`, `scheme`, `variant`, `contrast` (МЭ.3).
fn scheme_of(
    t: &ThemeDecl,
    done: &HashMap<String, Value>,
) -> Result<Option<crate::colors::SchemeOf>, UiError> {
    let pos = |n: &str| {
        t.vars
            .iter()
            .find(|(k, ..)| k == n)
            .map_or(t.pos, |(_, _, p)| *p)
    };
    let bad = |n: &str, message: String| UiError::Meaning {
        pos: pos(n),
        message,
    };
    let seed = match done.get("seed") {
        Some(Value::Color(c)) => *c,
        Some(_) => {
            return Err(bad(
                "seed",
                "seed: один цвет, из которого считаются роли темы, seed = #F5A54A".into(),
            ));
        }
        None => return Ok(None),
    };
    let dark = match done.get("scheme") {
        None => true,
        Some(Value::Name(n)) if n == "dark" => true,
        Some(Value::Name(n)) if n == "light" => false,
        Some(_) => return Err(bad("scheme", "scheme: dark или light".into())),
    };
    let variant = match done.get("variant") {
        None => material_colors::dynamic_color::Variant::TonalSpot,
        Some(Value::Name(n)) => crate::colors::variant_of(n).ok_or_else(|| {
            bad(
                "variant",
                format!(
                    "variant: {}",
                    crate::colors::VARIANTS
                        .iter()
                        .map(|(n, _)| *n)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        })?,
        Some(_) => return Err(bad("variant", "variant: слово, variant = vibrant".into())),
    };
    let contrast = match done.get("contrast") {
        None => 0.0,
        Some(Value::Number(k)) if (-1.0..=1.0).contains(k) => *k,
        Some(_) => {
            return Err(bad(
                "contrast",
                "contrast: число от -1 (мягче) до 1 (резче), 0 — как в Material".into(),
            ));
        }
    };
    Ok(Some(crate::colors::SchemeOf {
        seed,
        dark,
        variant,
        contrast: f64::from(contrast),
    }))
}

/// Считает переменную темы, следя, чтобы переменные не ссылались друг на друга по кругу.
fn theme_var(
    t: &ThemeDecl,
    name: &str,
    done: &mut HashMap<String, Value>,
    stack: &mut Vec<String>,
    system: &HashMap<String, Value>,
) -> Result<Option<Value>, UiError> {
    if let Some(v) = done.get(name) {
        return Ok(Some(v.clone()));
    }
    let Some((_, raw, pos)) = t.vars.iter().find(|(n, ..)| n == name) else {
        return Ok(system.get(name).cloned());
    };
    if stack.iter().any(|s| s == name) {
        stack.push(name.to_owned());
        return Err(UiError::Meaning {
            pos: *pos,
            message: format!(
                "переменные темы {} ссылаются друг на друга по кругу: {}",
                t.name,
                stack.join(" → ")
            ),
        });
    }
    stack.push(name.to_owned());
    let mut lookup = |n: &str, at: Pos| -> Result<Value, UiError> {
        match theme_var(t, n, done, stack, system)? {
            Some(v) => Ok(v),
            None => Err(missing(n, at, t.vars.iter().map(|(n, ..)| n.as_str()))),
        }
    };
    let v = eval(raw, *pos, &mut lookup)?;
    stack.pop();
    done.insert(name.to_owned(), v.clone());
    Ok(Some(v))
}

fn missing<'a>(name: &str, pos: Pos, known: impl Iterator<Item = &'a str>) -> UiError {
    let known: Vec<&str> = known.collect();
    let hint = match crate::model::suggest(name, &known) {
        Some(s) => format!(" Может, var({s})?"),
        None if known.is_empty() => " В теме нет переменных: подключите тему в head.".into(),
        // Палитра и роли (МЭ.3) — сотни имён: списком не помогут.
        None if known.len() > 40 => String::new(),
        None => format!(" Есть: {}.", known.join(", ")),
    };
    UiError::Meaning {
        pos,
        message: format!("нет переменной «{name}».{hint}"),
    }
}

/// Переменные, видимые блоку: тема и `.var` предков. Делятся между блоками без копий,
/// пока никто не переопределяет.
#[derive(Clone, Debug, Default)]
pub struct Vars(Rc<HashMap<String, Value>>);

impl Vars {
    /// Значение переменной, уже посчитанное.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// Копия с переменными `set` поверх.
    pub fn with(&self, set: Vec<(String, Value)>) -> Self {
        if set.is_empty() {
            return self.clone();
        }
        let mut map = (*self.0).clone();
        map.extend(set);
        Self(Rc::new(map))
    }

    /// Подставляет переменные и считает формулы в значении.
    pub fn resolve(&self, v: &Value, pos: Pos) -> Result<Value, UiError> {
        let map = &self.0;
        eval(v, pos, &mut |n, at| {
            map.get(n)
                .cloned()
                .ok_or_else(|| missing(n, at, map.keys().map(String::as_str)))
        })
    }

    /// Модификатор с подставленными переменными, вместе с вложенными (состояния).
    pub fn resolve_modifier(&self, m: &Modifier) -> Result<Modifier, UiError> {
        Ok(Modifier {
            name: m.name.clone(),
            args: self.resolve_args(&m.args)?,
            inner: match &m.inner {
                Some(inner) => Some(
                    inner
                        .iter()
                        .map(|i| self.resolve_modifier(i))
                        .collect::<Result<_, _>>()?,
                ),
                None => None,
            },
            pos: m.pos,
        })
    }

    pub fn resolve_args(&self, args: &[Arg]) -> Result<Vec<Arg>, UiError> {
        args.iter()
            .map(|a| {
                Ok(Arg {
                    name: a.name.clone(),
                    value: self.resolve(&a.value, a.pos)?,
                    pos: a.pos,
                })
            })
            .collect()
    }
}

/// `var(…)` → значение, формулы → число.
fn eval(
    v: &Value,
    pos: Pos,
    lookup: &mut dyn FnMut(&str, Pos) -> Result<Value, UiError>,
) -> Result<Value, UiError> {
    match v {
        Value::Call(f, args) if f == "var" => match &args[..] {
            [
                Arg {
                    name: None,
                    value: Value::Name(n),
                    pos,
                },
            ] => lookup(n, *pos),
            _ => Err(UiError::Meaning {
                pos,
                message: "var: одно имя без кавычек, var(accent)".into(),
            }),
        },
        Value::Call(f, args) => {
            let args = args
                .iter()
                .map(|a| {
                    Ok(Arg {
                        name: a.name.clone(),
                        value: eval(&a.value, a.pos, lookup)?,
                        pos: a.pos,
                    })
                })
                .collect::<Result<_, UiError>>()?;
            Ok(Value::Call(f.clone(), args))
        }
        Value::Op(a, op, b) if matches!(op, '<' | '>' | '≤' | '≥' | '=' | '≠') => {
            // Сравнение `.when(width < var(narrow))`: слева имя окна или данные игры,
            // посчитает его `.when` или [`crate::data::compute`].
            let a = match a.as_ref() {
                Value::Name(_) => a.as_ref().clone(),
                other => eval(other, pos, lookup)?,
            };
            Ok(Value::Op(Box::new(a), *op, Box::new(eval(b, pos, lookup)?)))
        }
        Value::If(c, yes, no) => {
            let c = eval(c, pos, lookup)?;
            if is_live(&c) {
                return Ok(Value::If(
                    Box::new(c),
                    Box::new(eval(yes, pos, lookup)?),
                    Box::new(eval(no, pos, lookup)?),
                ));
            }
            if crate::data::truth(&c, pos)? {
                eval(yes, pos, lookup)
            } else {
                eval(no, pos, lookup)
            }
        }
        Value::Op(a, op, b) => {
            let a = eval(a, pos, lookup)?;
            let b = eval(b, pos, lookup)?;
            if is_live(&a) || is_live(&b) {
                // Данные игры: досчитается, когда они придут.
                return Ok(Value::Op(Box::new(a), *op, Box::new(b)));
            }
            arith(&a, *op, &b).ok_or_else(|| UiError::Meaning {
                pos,
                message: format!(
                    "формула {} {op} {}: считаются числа с числами и проценты с процентами или числами (умножение и деление)",
                    a.kind(),
                    b.kind()
                ),
            })
        }
        other => Ok(other.clone()),
    }
}

fn arith(a: &Value, op: char, b: &Value) -> Option<Value> {
    let f = |x: f32, y: f32| match op {
        '+' => x + y,
        '-' => x - y,
        '*' => x * y,
        _ => {
            if y == 0.0 {
                0.0
            } else {
                x / y
            }
        }
    };
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => Some(Value::Number(f(*x, *y))),
        (Value::Percent(x), Value::Percent(y)) if matches!(op, '+' | '-') => {
            Some(Value::Percent(f(*x, *y)))
        }
        (Value::Percent(x), Value::Number(y)) if matches!(op, '*' | '/') => {
            Some(Value::Percent(f(*x, *y)))
        }
        (Value::Number(x), Value::Percent(y)) if op == '*' => Some(Value::Percent(f(*x, *y))),
        _ => None,
    }
}
