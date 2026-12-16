//! Схема данных игры для экранов (стабилизация UI, шаг 5).
//!
//! Экран читает данные по путям: `game.hero.hp`, `story.say.name`. Раньше эти пути
//! нигде не были описаны: опечатка всплывала только в игре. Схема — один файл с путями и
//! их видом, строка на путь:
//!
//! ```text
//! game.hero.hp: число            // здоровье героя
//! game.hero.dead: да/нет
//! game.level.name: текст
//! game.inventory.items: список   // предметы в сумке
//! game.inventory.items[].name: текст
//! game.targets[]: точка          // точка мишени на экране для .follow
//! settings.controls.*: текст     // * — любое имя (действие игрока)
//! ```
//!
//! `[]` после имени — элемент списка (в данных `game.inventory.items.0.name`), у
//! списка сам собой есть `.count`. Схему движка (`engine-content/ui/dannye.ruid`)
//! держит в порядке тест, который смотрит, что игра правда кладёт в экраны; свои пути
//! проект дописывает в `ui/dannye.ruid`. По схеме экран проверяется при загрузке, а
//! редактор подсказывает пути.

use std::collections::BTreeMap;

use crate::data::UiData;
use crate::syntax::{Arg, Modifier, Node, Pos, ScreenDecl, Value};

/// Имя файла схемы в папке `ui` (движка и проекта).
pub const FILE: &str = "dannye.ruid";

/// Корни, которые схема проверяет. `screen.*` — данные самого экрана от его скрипта,
/// `window.*` — окно, их экран знает сам.
const CHECKED: &[&str] = &["game", "settings", "story"];

/// Вид значения по пути.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataKind {
    Number,
    Flag,
    Text,
    List,
    /// Точка предмета мира на экране (`UiScreen::set_point`) для `.follow`.
    Point,
}

impl DataKind {
    /// Слово вида в файле схемы.
    pub fn word(self) -> &'static str {
        match self {
            DataKind::Number => "число",
            DataKind::Flag => "да/нет",
            DataKind::Text => "текст",
            DataKind::List => "список",
            DataKind::Point => "точка",
        }
    }

    fn from_word(w: &str) -> Option<Self> {
        Some(match w {
            "число" => DataKind::Number,
            "да/нет" | "флаг" => DataKind::Flag,
            "текст" => DataKind::Text,
            "список" => DataKind::List,
            "точка" => DataKind::Point,
            _ => return None,
        })
    }
}

/// Путь схемы: его вид и пояснение.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: DataKind,
    pub about: String,
}

/// Пути данных игры с видами.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    entries: BTreeMap<String, Entry>,
}

impl Schema {
    /// Разбирает файл схемы. Ошибка — с номером строки (с 1).
    pub fn parse(src: &str) -> Result<Self, String> {
        let mut entries = BTreeMap::new();
        for (n, raw) in src.lines().enumerate() {
            let (body, about) = match raw.split_once("//") {
                Some((b, a)) => (b, a.trim()),
                None => (raw, ""),
            };
            let body = body.trim();
            if body.is_empty() {
                continue;
            }
            let line = n + 1;
            let Some((path, kind)) = body.split_once(':') else {
                return Err(format!(
                    "строка {line}: ждал «путь: вид», например «game.hero.hp: число»"
                ));
            };
            let path = path.trim();
            let kind = kind.trim();
            let Some(kind) = DataKind::from_word(kind) else {
                return Err(format!(
                    "строка {line}: вид «{kind}» незнаком; бывают число, да/нет, текст, список, точка"
                ));
            };
            if !valid_template(path) {
                return Err(format!(
                    "строка {line}: путь «{path}» — начинается с game., settings. или story., имена через точку, [] после имени списка, * — любое имя"
                ));
            }
            entries.insert(
                path.to_owned(),
                Entry {
                    kind,
                    about: about.to_owned(),
                },
            );
        }
        Ok(Self { entries })
    }

    /// Дописывает пути `other` (проект поверх движка): совпавшие заменяются.
    pub fn merge(&mut self, other: Schema) {
        self.entries.extend(other.entries);
    }

    /// Путь схемы с видом, как он записан (`game.inventory.items[].name`).
    pub fn entries(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Пусто: схемы нет, проверять не по чему.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Вид значения по пути: точный путь, путь с номером элемента списка
    /// (`game.inventory.items.0.name`) или имя под `*`. `None` — схема такого не знает.
    pub fn kind(&self, path: &str) -> Option<DataKind> {
        let t = template(path);
        if let Some(e) = self.entries.get(&t) {
            return Some(e.kind);
        }
        if let Some(e) = self
            .entries
            .iter()
            .filter(|(k, _)| k.contains('*') && matches(k, &t))
            // Точнее — длиннее: `*_count` раньше `*`.
            .max_by_key(|(k, _)| k.len())
        {
            return Some(e.1.kind);
        }
        // Число элементов списка: `game.inventory.items.count`.
        if let Some(list) = t.strip_suffix(".count")
            && self.kind(list) == Some(DataKind::List)
        {
            return Some(DataKind::Number);
        }
        None
    }

    /// Можно ли экрану читать путь: он есть в схеме, это число элементов списка или
    /// «ветка», под которой есть пути (`story.say` для `.follow`). Пути `screen.*` и
    /// `window.*` не проверяются. Ошибка — что сказать автору экрана.
    pub fn check(&self, path: &str) -> Result<(), String> {
        let root = path.split('.').next().unwrap_or("");
        if !CHECKED.contains(&root) || self.is_empty() || self.kind(path).is_some() {
            return Ok(());
        }
        let t = template(path);
        let branch = self.entries.keys().any(|k| {
            k.strip_prefix(&t)
                .is_some_and(|r| r.starts_with('.') || r.starts_with("[]"))
                || (k.contains('*') && {
                    let n = t.split('.').count();
                    let head: Vec<&str> = k.split('.').take(n).collect();
                    head.len() == n && k.split('.').count() > n && matches(&head.join("."), &t)
                })
        });
        if branch {
            return Ok(());
        }
        let known: Vec<String> = self.entries.keys().map(|k| k.replace("[]", ".0")).collect();
        let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
        let hint = match crate::model::suggest(path, &known_refs) {
            Some(s) => format!(" Может, {s}?"),
            None => String::new(),
        };
        Err(format!(
            "путь {path}: игра такого не даёт.{hint} Свои данные проекта — строкой в ui/{FILE}"
        ))
    }

    /// Схема из того, что игра правда положила в экран: числа, тексты, да/нет и точки.
    /// Номера элементов становятся `[]`, `путь.count` при элементах — списком.
    pub fn learn<'a>(data: &UiData, points: impl IntoIterator<Item = &'a str>) -> Schema {
        let mut entries = BTreeMap::new();
        let mut put = |path: String, kind: DataKind| {
            entries.entry(path).or_insert(Entry {
                kind,
                about: String::new(),
            });
        };
        for p in data.paths() {
            if !CHECKED.contains(&p.split('.').next().unwrap_or("")) {
                continue;
            }
            let kind = match data.get(p) {
                Some(Value::Number(_)) => DataKind::Number,
                Some(Value::Text(_)) => DataKind::Text,
                _ => DataKind::Flag,
            };
            put(template(p), kind);
        }
        for p in points {
            if CHECKED.contains(&p.split('.').next().unwrap_or("")) {
                put(template(p), DataKind::Point);
            }
        }
        // Списки: у кого есть элементы `x[]…`, тот `x: список`, а `x.count` — его число.
        let lists: Vec<String> = entries
            .keys()
            .flat_map(|k| {
                let mut out = Vec::new();
                let mut at = 0;
                while let Some(i) = k[at..].find("[]") {
                    out.push(k[..at + i].to_owned());
                    at += i + 2;
                }
                out
            })
            .collect();
        for l in lists {
            entries.remove(&format!("{l}.count"));
            entries.insert(
                l,
                Entry {
                    kind: DataKind::List,
                    about: String::new(),
                },
            );
        }
        Schema { entries }
    }

    /// Пути `learned`, которых эта схема не знает, строками файла схемы: что дописать.
    pub fn missing(&self, learned: &Schema) -> Vec<String> {
        learned
            .entries
            .iter()
            .filter(|(k, e)| {
                let probe = k.replace("[]", ".0");
                match self.kind(&probe) {
                    None => true,
                    // `x.count` — у пустого списка игра даёт только число элементов.
                    Some(kind) => {
                        kind != e.kind && !(e.kind == DataKind::Number && k.ends_with(".count"))
                    }
                }
            })
            .map(|(k, e)| format!("{k}: {}", e.kind.word()))
            .collect()
    }

    /// Ошибки путей экранов `decls` по схеме: место и что сказать.
    pub fn check_screens(&self, decls: &[ScreenDecl]) -> Vec<(Pos, String)> {
        let mut out = Vec::new();
        if self.is_empty() {
            return out;
        }
        for (path, pos) in read_paths(decls) {
            if let Err(e) = self.check(&path)
                && !out.iter().any(|(_, m)| m == &e)
            {
                out.push((pos, e));
            }
        }
        out
    }
}

/// Путь с номерами элементов → путь схемы: `a.items.0.name` → `a.items[].name`.
pub fn template(path: &str) -> String {
    let mut out = String::new();
    for seg in path.split('.') {
        if !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()) {
            out.push_str("[]");
        } else {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(seg);
        }
    }
    out
}

/// Путь схемы `k` (с `*`) подходит к пути `t`.
fn matches(k: &str, t: &str) -> bool {
    let a: Vec<&str> = k.split('.').collect();
    let b: Vec<&str> = t.split('.').collect();
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| {
            x == y
                || x.strip_prefix('*').is_some_and(|rest| {
                    y.strip_suffix(rest).is_some_and(|name| {
                        !name.is_empty() && !name.contains('[') && !name.contains('*')
                    })
                })
        })
}

fn valid_template(path: &str) -> bool {
    let root = path.split('.').next().unwrap_or("");
    CHECKED.contains(&root)
        && path.split('.').count() > 1
        && path.split('.').all(|seg| {
            let name = seg.strip_suffix("[]").unwrap_or(seg);
            let name = name.strip_suffix("[]").unwrap_or(name);
            let name = name.strip_prefix('*').unwrap_or(name);
            name.is_empty() && seg.starts_with('*')
                || (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        })
}

/// Пути данных, которые читают экраны, с местом в файле. Имя элемента `for item in
/// список` становится путём элемента списка: `item.name` → `список.0.name`.
pub fn read_paths(decls: &[ScreenDecl]) -> Vec<(String, Pos)> {
    let mut out = Vec::new();
    let vars = Vec::new();
    for d in decls {
        mods_paths(&d.modifiers, &vars, &mut out);
        for n in &d.children {
            node_paths(n, &vars, &mut out);
        }
    }
    out
}

fn node_paths(n: &Node, vars: &[(String, String)], out: &mut Vec<(String, Pos)>) {
    let mut inner = vars.to_vec();
    if n.kind == "for"
        && let [
            Arg {
                value: Value::Name(name),
                ..
            },
            list,
        ] = n.args.as_slice()
    {
        value_paths(&list.value, list.pos, vars, out);
        if let Value::Name(l) = &list.value
            && let Some(path) = resolve(l, vars)
        {
            inner.push((name.clone(), format!("{path}.0")));
        }
    } else {
        args_paths(&n.args, vars, out);
    }
    mods_paths(&n.modifiers, &inner, out);
    for c in n.children.iter().flatten() {
        node_paths(c, &inner, out);
    }
}

fn mods_paths(mods: &[Modifier], vars: &[(String, String)], out: &mut Vec<(String, Pos)>) {
    for m in mods {
        if m.name == "follow"
            && let Some(Arg {
                value: Value::Name(n),
                pos,
                ..
            }) = m.args.first()
            && let Some((_, path)) = vars.iter().rev().find(|(v, _)| v == n)
        {
            out.push((path.clone(), *pos));
        }
        args_paths(&m.args, vars, out);
        if let Some(inner) = &m.inner {
            mods_paths(inner, vars, out);
        }
    }
}

fn args_paths(args: &[Arg], vars: &[(String, String)], out: &mut Vec<(String, Pos)>) {
    for a in args {
        value_paths(&a.value, a.pos, vars, out);
    }
}

/// Имя → путь данных: путь как есть или поле элемента `for`. `item.index`/`item.number`
/// — номер, не данные.
fn resolve(name: &str, vars: &[(String, String)]) -> Option<String> {
    for (var, path) in vars.iter().rev() {
        // Само имя элемента — не данные (`.class(heart)`); точку элемента берёт
        // `.follow(item)` в [`mods_paths`].
        if name == var {
            return None;
        }
        if let Some(rest) = name
            .strip_prefix(var.as_str())
            .and_then(|r| r.strip_prefix('.'))
        {
            if rest == "index" || rest == "number" {
                return None;
            }
            return Some(format!("{path}.{rest}"));
        }
    }
    crate::data::is_path(name).then(|| name.to_owned())
}

fn value_paths(v: &Value, pos: Pos, vars: &[(String, String)], out: &mut Vec<(String, Pos)>) {
    match v {
        Value::Name(n) | Value::Bind(n) => {
            if let Some(p) = resolve(n, vars) {
                out.push((p, pos));
            }
        }
        Value::Call(_, args) => {
            for a in args {
                value_paths(&a.value, a.pos, vars, out);
            }
        }
        Value::Op(a, _, b) => {
            value_paths(a, pos, vars, out);
            value_paths(b, pos, vars, out);
        }
        Value::If(c, a, b) => {
            value_paths(c, pos, vars, out);
            value_paths(a, pos, vars, out);
            value_paths(b, pos, vars, out);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
// схема
game.hero.hp: число   // здоровье
game.hero.dead: да/нет
game.inventory.items: список
game.inventory.items[].name: текст
game.targets[]: точка
settings.controls.*: текст
settings.controls.*_count: число
story.say.name: текст
";

    #[test]
    fn parses_and_knows_kinds() {
        let s = Schema::parse(SAMPLE).unwrap();
        assert_eq!(s.kind("game.hero.hp"), Some(DataKind::Number));
        assert_eq!(
            s.kind("game.inventory.items.3.name"),
            Some(DataKind::Text),
            "номер элемента — []"
        );
        assert_eq!(s.kind("game.inventory.items.count"), Some(DataKind::Number));
        assert_eq!(s.kind("settings.controls.jump"), Some(DataKind::Text));
        assert_eq!(
            s.kind("settings.controls.jump_count"),
            Some(DataKind::Number)
        );
        assert_eq!(s.kind("game.targets.2"), Some(DataKind::Point));
        assert_eq!(s.kind("game.hero.hpp"), None);
        let e = Schema::parse("game.hero.hp: цифра").unwrap_err();
        assert!(e.contains("строка 1") && e.contains("цифра"), "{e}");
        assert!(
            Schema::parse("hero.hp: число").is_err(),
            "корень game/settings/story"
        );
    }

    #[test]
    fn check_says_what_is_wrong_and_suggests() {
        let s = Schema::parse(SAMPLE).unwrap();
        assert!(s.check("game.hero.hp").is_ok());
        assert!(s.check("story.say").is_ok(), "ветка: под ней есть пути");
        assert!(
            s.check("screen.anything").is_ok(),
            "screen.* не проверяется"
        );
        let e = s.check("game.hero.hpp").unwrap_err();
        assert!(
            e.contains("game.hero.hpp") && e.contains("Может, game.hero.hp?"),
            "{e}"
        );
        assert!(
            Schema::default().check("game.x").is_ok(),
            "нет схемы — нет проверки"
        );
    }

    #[test]
    fn learns_lists_and_points_from_data() {
        let mut d = UiData::default();
        d.set_number("game.hero.hp", 3.0);
        d.set_flag("game.hero.dead", false);
        d.set_number("game.inventory.items.count", 2.0);
        d.set_text("game.inventory.items.0.name", "меч");
        d.set_text("game.inventory.items.1.name", "щит");
        d.set_number("game.bag.count", 0.0);
        d.set_text("screen.note", "своё");
        let s = Schema::learn(&d, ["game.targets.0"]);
        let lines: Vec<String> = s
            .entries()
            .map(|(k, e)| format!("{k}: {}", e.kind.word()))
            .collect();
        assert_eq!(
            lines,
            [
                "game.bag.count: число",
                "game.hero.dead: да/нет",
                "game.hero.hp: число",
                "game.inventory.items: список",
                "game.inventory.items[].name: текст",
                "game.targets: список",
                "game.targets[]: точка",
            ]
        );
        let known = Schema::parse(SAMPLE).unwrap();
        assert_eq!(
            known.missing(&s),
            ["game.bag.count: число", "game.targets: список"]
        );
    }

    #[test]
    fn screen_paths_with_for_items_are_checked() {
        let doc = crate::syntax::parse_file(
            "screen Main {\n    Text(\"\\(game.hero.hpp)\")\n    for item in game.inventory.items {\n        Text(item.name)\n        Text(item.nme)\n        Text(\"\\(item.number)\")\n    }\n    Bar(screen.x)\n}\n",
            0,
        )
        .unwrap();
        let s = Schema::parse(SAMPLE).unwrap();
        let problems = s.check_screens(&doc.screens);
        let texts: Vec<&str> = problems.iter().map(|(_, m)| m.as_str()).collect();
        assert_eq!(problems.len(), 2, "{texts:?}");
        assert!(texts[0].contains("game.hero.hpp"), "{texts:?}");
        assert!(texts[1].contains("game.inventory.items.0.nme"), "{texts:?}");
        assert!(
            texts[1].contains("Может, game.inventory.items.0.name?"),
            "{texts:?}"
        );
        assert_eq!(problems[0].0.line, 2);
    }
}

#[cfg(test)]
mod engine_files {
    use super::*;
    use std::path::{Path, PathBuf};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn rui_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.flatten() {
            let p = e.path();
            if p.is_dir() {
                rui_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rui") {
                out.push(p);
            }
        }
    }

    /// Схема движка разбирается, и экраны движка, примера и демо читают только пути из
    /// неё (плюс свои пути демо из `games/demo/ui/dannye.ruid`, если он есть).
    #[test]
    fn engine_and_demo_screens_read_only_known_paths() {
        let engine = std::fs::read_to_string(root().join("engine-content/ui").join(FILE)).unwrap();
        let schema = Schema::parse(&engine).unwrap();
        let mut files = Vec::new();
        for d in [
            "engine-content/ui",
            "games",
            "crates/reyvec-ui/themes",
            "crates/reyvec-app",
        ] {
            rui_files(&root().join(d), &mut files);
        }
        let mut bad = Vec::new();
        let mut paths = 0;
        for f in &files {
            let mut s = schema.clone();
            let mut dir = f.parent();
            while let Some(d) = dir {
                if let Ok(own) = std::fs::read_to_string(d.join(FILE)) {
                    s.merge(Schema::parse(&own).unwrap());
                    break;
                }
                dir = d
                    .parent()
                    .filter(|p| p.ends_with("ui") || p.join("ui").is_dir());
            }
            let Ok(src) = std::fs::read_to_string(f) else {
                continue;
            };
            let Ok(doc) = crate::syntax::parse_file(&src, 0) else {
                continue;
            };
            paths += read_paths(&doc.screens).len();
            for (pos, m) in s.check_screens(&doc.screens) {
                bad.push(format!("{}:{}: {m}", f.display(), pos.line));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        assert!(paths > 150, "проверено путей: {paths}");
    }
}
