//! Проверка типов Luau (ЛБ.2, `docs/logic-modes.md`): тот же разбор, что у `luau-analyze`,
//! только на чистом Rust (крейт `luau-analysis`), без запуска скрипта.
//!
//! Что движок кладёт скрипту (`me`, `hero`, `scene`, `story`, `ui`…), берётся из каталога
//! `reyvec_script::catalog` и превращается в файл объявлений Luau (`declare …`). Скрипт
//! проверяется в строгом режиме (`--!strict`), но показываются только ошибки, в которых
//! проверка уверена: неизвестное имя, нет такого поля или функции, не столько значений в
//! вызове, явный не тот вид (текст вместо числа). Догадки строгого режима про `unknown`
//! (у скрипта нет пометок типов) отбрасываются — их было бы десятки на файл.
//!
//! `me` — открытая таблица: свои поля (`me.counter`) можно заводить, поля движка проверяются.

use std::ops::Range;

use luau_analysis::diagnostics::error::types::{CountMismatchContext, TypeError, TypeErrorData};
use luau_analysis::{
    DefinitionEnvironment, FileResolver, Frontend, FrontendOptions, ModuleName, NullConfigResolver,
    SourceCode, SourceCodeType,
};
use luau_common::BString;
use reyvec_script::catalog::{self, Cap, Kind, Ty};

use super::luau_text::{Warning, distance};

/// Глобальные имена, которые движок кладёт скрипту помимо каталога.
const EXTRA: &str = "declare data: any\ndeclare screen: { [string]: any }\n";

/// Что у `ui` есть в скрипте экрана сверх каталога (ЛЭ.2, `reyvec-script/src/screen.rs`):
/// обработчики событий экрана и чтение данных игры. В справочник их добавит ЛЭ.5.
const SCREEN_UI: &[(&str, &str)] = &[
    ("on_open", "(string, any) -> ()"),
    ("on_close", "(string, any) -> ()"),
    ("on_click", "(string, any) -> ()"),
    ("on_change", "(string, any) -> ()"),
    ("on_submit", "(string, any) -> ()"),
    ("on_drop", "(string, any) -> ()"),
    ("on_hover", "(string, any) -> ()"),
    ("on_leave", "(string, any) -> ()"),
    ("on_hold", "(string, any) -> ()"),
    ("on_key", "(string, any) -> ()"),
    ("get", "(string) -> any"),
];

/// Стандартные имена Luau: для подсказки «может, …?» у неизвестного имени.
const LUAU_GLOBALS: &[&str] = &[
    "print",
    "pairs",
    "ipairs",
    "next",
    "type",
    "typeof",
    "tostring",
    "tonumber",
    "select",
    "error",
    "assert",
    "pcall",
    "xpcall",
    "rawget",
    "rawset",
    "rawequal",
    "rawlen",
    "setmetatable",
    "getmetatable",
    "unpack",
    "math",
    "string",
    "table",
    "utf8",
    "bit32",
    "coroutine",
    "buffer",
    "vector",
    "os",
    "debug",
    "true",
    "false",
    "nil",
];

/// Функции стандартных таблиц Luau: для подсказки «может, …?» у опечатки.
const LUAU_TABLES: &[(&str, &[&str])] = &[
    (
        "math",
        &[
            "abs",
            "ceil",
            "floor",
            "round",
            "sqrt",
            "min",
            "max",
            "clamp",
            "sign",
            "random",
            "randomseed",
            "sin",
            "cos",
            "tan",
            "asin",
            "acos",
            "atan",
            "atan2",
            "exp",
            "log",
            "pow",
            "fmod",
            "modf",
            "noise",
            "lerp",
            "pi",
            "huge",
        ],
    ),
    (
        "string",
        &[
            "len", "sub", "upper", "lower", "rep", "reverse", "find", "match", "gmatch", "gsub",
            "format", "byte", "char", "split",
        ],
    ),
    (
        "table",
        &[
            "insert", "remove", "sort", "concat", "find", "clear", "clone", "freeze", "unpack",
            "pack", "create", "move",
        ],
    ),
];

fn ty(t: Ty) -> &'static str {
    match t {
        Ty::Nothing => "()",
        Ty::Bool => "boolean",
        Ty::Number | Ty::Seconds => "number",
        Ty::Text => "string",
        Ty::Thing | Ty::Table | Ty::List | Ty::Value | Ty::Func => "any",
    }
}

fn member(c: &Cap) -> Option<String> {
    match c.kind {
        Kind::Field => Some(format!("{}: {}", c.name, ty(c.returns))),
        Kind::Function => {
            let args: Vec<String> = c
                .params
                .iter()
                .map(|a| format!("{}{}", ty(a.ty), if a.optional { "?" } else { "" }))
                .collect();
            Some(format!(
                "{}: ({}) -> {}",
                c.name,
                args.join(", "),
                ty(c.returns)
            ))
        }
        Kind::Handler | Kind::Signal | Kind::Action => None,
    }
}

/// Файл объявлений Luau по каталогу.
pub(crate) fn definitions() -> String {
    let mut s = String::from(EXTRA);
    for sec in catalog::SECTIONS {
        let mut members: Vec<String> = sec.caps.iter().filter_map(member).collect();
        if sec.table == "ui" {
            members.extend(SCREEN_UI.iter().map(|(name, ty)| format!("{name}: {ty}")));
        }
        if sec.table.is_empty() {
            for m in members {
                s += &format!("declare {m}\n");
            }
        } else if sec.table.contains('.') || sec.table == "handlers" {
            continue;
        } else if sec.table == "me" {
            s += &format!("declare me: {{ {}, [string]: any }}\n", members.join(", "));
        } else {
            let name = format!("Reyvec_{}", sec.table);
            s += &format!("declare extern type {name} with\n");
            for m in members {
                s += &format!("    {m}\n");
            }
            s += &format!("end\ndeclare {}: {name}\n", sec.table);
        }
    }
    s
}

struct Source(BString);

impl FileResolver for Source {
    fn read_source(&mut self, name: &ModuleName) -> Option<SourceCode> {
        (name == "main").then(|| SourceCode {
            source: self.0.clone(),
            kind: SourceCodeType::Module,
        })
    }
}

/// Проверить текст скрипта. Ответ — замечания в том же виде, что у остальных подсказок
/// редактора (жёлтая волна под словом).
pub(crate) fn check(text: &str) -> Vec<Warning> {
    let (source, shift) = if text.starts_with("--!") {
        (text.to_owned(), 0)
    } else {
        (format!("--!strict\n{text}"), 1)
    };
    let name = BString::from("main");
    let mut front = Frontend::new(
        Source(BString::from(source)),
        NullConfigResolver::default(),
        FrontendOptions {
            retain_full_type_graphs: true,
            ..Default::default()
        },
    );
    if front
        .register_builtin_globals(DefinitionEnvironment::Globals)
        .is_err()
    {
        return Vec::new();
    }
    let scope = front.global_scope(DefinitionEnvironment::Globals);
    front
        .global_types_mut(DefinitionEnvironment::Globals)
        .arena_mut()
        .unfreeze();
    let loaded = front.load_definition_file(scope, definitions().as_bytes(), "@reyvec", false);
    front
        .global_types_mut(DefinitionEnvironment::Globals)
        .arena_mut()
        .freeze();
    if !loaded.is_ok_and(|r| r.success) {
        return Vec::new();
    }
    let Ok(result) = front.check(&name, None) else {
        return Vec::new();
    };
    let Some(model) = front.semantic_model(&name) else {
        return Vec::new();
    };
    let starts = line_starts(text);
    let mut out: Vec<Warning> = Vec::new();
    for e in &result.errors {
        let Some(range) = range_of(text, &starts, e, shift) else {
            continue;
        };
        let english = model.error_message(e).to_string();
        let Some(say) = russian(text, &range, e, &english) else {
            continue;
        };
        let line = text[..range.start].matches('\n').count() + 1;
        if !out.iter().any(|w| w.range == range) {
            out.push(Warning {
                range,
                line,
                text: say,
            });
        }
    }
    out
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

/// Место ошибки в байтах текста (колонки Luau считаются в байтах).
fn range_of(text: &str, starts: &[usize], e: &TypeError, shift: u32) -> Option<Range<usize>> {
    let at = |line: u32, col: u32| -> Option<usize> {
        let line = line.checked_sub(shift)? as usize;
        let start = *starts.get(line)?;
        let end = starts.get(line + 1).map_or(text.len(), |n| n - 1);
        let at = (start + col as usize).min(end);
        text.is_char_boundary(at).then_some(at)
    };
    let a = at(e.location.begin.line, e.location.begin.column)?;
    let b = at(e.location.end.line, e.location.end.column).unwrap_or(a);
    Some(if b > a {
        a..b
    } else {
        a..(a + 1).min(text.len())
    })
}

/// Подсказка «Может, …?» из списка имён.
fn near<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> String {
    known
        .into_iter()
        .filter(|n| *n != name)
        .map(|n| (distance(n, name), n))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| format!(" Может, {n}?"))
        .unwrap_or_default()
}

/// Имена раздела каталога (`scene` → open, close…).
fn names_of(table: &str) -> Vec<&'static str> {
    if let Some((_, names)) = LUAU_TABLES.iter().find(|(t, _)| *t == table) {
        return names.to_vec();
    }
    let mut names: Vec<&'static str> =
        catalog::section(table).map_or(Vec::new(), |s| s.caps.iter().map(|c| c.name).collect());
    if table == "ui" {
        names.extend(SCREEN_UI.iter().map(|(name, _)| *name));
    }
    names
}

/// Простые виды Luau по-русски; сложные (`unknown`, объединения) — `None`.
fn kind_word(t: &str) -> Option<&'static str> {
    Some(match t {
        "number" => "число",
        "string" => "текст",
        "boolean" => "да/нет",
        "nil" => "nil (ничего)",
        _ => return None,
    })
}

/// Перевести уверенную ошибку на русский; догадки — `None`.
fn russian(text: &str, range: &Range<usize>, e: &TypeError, english: &str) -> Option<String> {
    let slice = text.get(range.clone()).unwrap_or("").trim();
    let table = |key: &str| -> String {
        let head = slice.strip_suffix(key).unwrap_or(slice);
        head.trim_end_matches(['.', ':']).trim().to_owned()
    };
    match &e.data {
        TypeErrorData::UnknownSymbol(u) => {
            let name = u.name.to_string();
            let words: Vec<&str> = text
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty() && *w != name)
                .collect();
            let globals = catalog::SECTIONS
                .iter()
                .flat_map(|s| {
                    if s.table.is_empty() {
                        s.caps.iter().map(|c| c.name).collect::<Vec<_>>()
                    } else {
                        vec![s.table]
                    }
                })
                .chain(LUAU_GLOBALS.iter().copied())
                .chain(words);
            Some(format!(
                "{name}: такого имени нет — его нигде не задали.{}",
                near(&name, globals)
            ))
        }
        TypeErrorData::UnknownProperty(p) => {
            let key = p.key.to_string();
            let owner = table(&key);
            Some(format!(
                "У {owner} нет {key}.{}",
                near(&key, names_of(&owner))
            ))
        }
        TypeErrorData::UnknownPropButFoundLikeProp(p) => {
            let key = p.key.to_string();
            let owner = table(&key);
            let like: Vec<String> = p.candidates.iter().map(|c| c.to_string()).collect();
            Some(format!(
                "У {owner} нет {key}. Может, {}?",
                like.join(" или ")
            ))
        }
        TypeErrorData::PropertyAccessViolation(p) => {
            let key = p.key.to_string();
            let owner = table(&key);
            Some(format!(
                "{owner}.{key}: такого поля нет, записать в него нельзя.{}",
                near(&key, names_of(&owner))
            ))
        }
        TypeErrorData::CountMismatch(c) if c.context == CountMismatchContext::Arg => {
            let want = match c.maximum {
                Some(max) if max != c.expected => format!("от {} до {max}", c.expected),
                _ => c.expected.to_string(),
            };
            let func = c.function.to_string();
            let func = if func.is_empty() {
                slice.split('(').next().unwrap_or("").to_owned()
            } else {
                func
            };
            Some(format!(
                "{func} ждёт значений: {want}, а дали {}.",
                c.actual
            ))
        }
        TypeErrorData::TypeMismatch(_) => {
            // «Expected this to be 'number', but got 'string'» — только для простых видов.
            let rest = english.strip_prefix("Expected this to be '")?;
            let (want, rest) = rest.split_once("', but got '")?;
            let got = rest.strip_suffix('\'')?;
            Some(format!(
                "Здесь нужно {}, а стоит {}.",
                kind_word(want)?,
                kind_word(got)?
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(code: &str) -> Vec<String> {
        check(code).into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn definitions_load() {
        let d = definitions();
        assert!(d.contains("declare scene: Reyvec_scene"), "{d}");
        assert!(d.contains("[string]: any"), "{d}");
        // Пустой скрипт — ни одного замечания, значит объявления разобрались.
        assert!(says("function update(dt)\nend\n").is_empty());
    }

    #[test]
    fn finds_sure_mistakes() {
        let code = "function update(dt)\n\
                    \x20   local speed = 3\n\
                    \x20   me.x = sped * 2\n\
                    \x20   scene.shwo(\"door\")\n\
                    \x20   hero.foo = 1\n\
                    \x20   story.set(\"a\", 1, 2, 3)\n\
                    \x20   math.flor(2.5)\n\
                    \x20   local s: number = \"x\"\n\
                    \x20   wiat(1)\n\
                    end\n";
        let w = check(code);
        let all: Vec<&str> = w.iter().map(|w| w.text.as_str()).collect();
        let has = |part: &str| all.iter().any(|t| t.contains(part));
        assert!(
            has("sped: такого имени нет") && has("Может, speed?"),
            "{all:?}"
        );
        assert!(has("У scene нет shwo. Может, show?"), "{all:?}");
        assert!(has("hero.foo: такого поля нет"), "{all:?}");
        assert!(has("ждёт значений: от 1 до 2, а дали 4"), "{all:?}");
        assert!(has("У math нет flor. Может, floor?"), "{all:?}");
        assert!(has("Здесь нужно число, а стоит текст"), "{all:?}");
        assert!(
            has("wiat: такого имени нет") && has("Может, wait?"),
            "{all:?}"
        );
        let sped = w.iter().find(|w| w.text.starts_with("sped")).unwrap();
        assert_eq!(&code[sped.range.clone()], "sped");
        assert_eq!(sped.line, 3);
    }

    #[test]
    fn own_me_fields_and_russian_text_are_fine() {
        let code = "-- Жук: ходит туда-сюда\nfunction update(dt)\n    me.counter = (me.counter or 0) + 1\n    print(\"Подобран: \" .. me.name)\n    wiat(1)\nend\n";
        let w = check(code);
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(&code[w[0].range.clone()], "wiat");
    }

    #[test]
    fn project_scripts_have_no_remarks() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut seen = 0;
        for dir in ["scenes/scripts", "scenes/3d/scripts", "ui"] {
            let Ok(list) = std::fs::read_dir(root.join(dir)) else {
                continue;
            };
            for f in list.flatten() {
                let p = f.path();
                if p.extension().is_some_and(|e| e == "luau") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    let w = check(&text);
                    assert!(w.is_empty(), "{}: {w:?}", p.display());
                    seen += 1;
                }
            }
        }
        assert!(seen >= 10, "скриптов проекта: {seen}");
    }
}
