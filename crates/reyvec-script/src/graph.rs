//! Узлы «Логики» (ЛВ.1, `docs/logic-modes.md`): граф поведения в файле `.rlogic` и его
//! перевод в Luau. Узлы — видимая форма Luau: игра исполняет тот же Luau, что вышел из
//! графа, а ошибка Luau по карте строк возвращается к узлу.
//!
//! Виды узлов берутся из каталога возможностей ([`crate::catalog`]): обработчики событий
//! (`handlers.on_touch`), функции движка (`scene.show`, `wait`), плюс свои узлы графа —
//! ветвление `flow.if`, запись `set.me`, значения `value.*`. Перевод зависит только от
//! графа: обработчики по номеру узла, провода — по именам точек, поэтому пересохранение
//! файла в редакторе не меняет текст Luau (повторы и сохранения не плывут).
//!
//! Имена в `value.me` и `set.me` — те же ключи `me`, что в Luau: замена `trap.luau` на
//! `trap.rlogic` с теми же именами не ломает старые сохранения (9.12б).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::catalog::{self, Cap, Kind, Ty};

/// Заголовок файла.
pub const FORMAT: &str = "reyvec-logic";
pub const VERSION: u32 = 1;

/// Граф поведения: что лежит в `.rlogic`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub format: String,
    pub version: u32,
    /// Настройки поведения, как `params { }` в Luau.
    #[serde(default)]
    pub params: Vec<GraphParam>,
    /// Сигналы поведения, как `emits { }`.
    #[serde(default)]
    pub emits: Vec<String>,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub wires: Vec<Wire>,
    /// Рамки — только для вида в редакторе, перевод их не читает.
    #[serde(default)]
    pub frames: Vec<FrameBox>,
}

/// Настройка поведения: имя (ключ `me.params`), вид, значение по умолчанию, название.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphParam {
    pub name: String,
    /// `seconds`, `number`, `flag`, `text`, `thing`, `sound`.
    pub kind: String,
    pub default: ArgValue,
    #[serde(default)]
    pub title: String,
}

/// Значение в файле: число, да/нет или текст.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ArgValue {
    Flag(bool),
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: u32,
    /// Вид узла: `handlers.on_touch`, `scene.show`, `wait`, `flow.if`, `value.me`…
    pub kind: String,
    /// Место на холсте.
    #[serde(default)]
    pub at: (f32, f32),
    /// Значения точек без провода и настройки узла (`name` у `value.me`).
    #[serde(default)]
    pub args: BTreeMap<String, ArgValue>,
}

/// Провод: из точки `(узел, имя)` в точку `(узел, имя)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub from: (u32, String),
    pub to: (u32, String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameBox {
    #[serde(default)]
    pub title: String,
    pub at: (f32, f32),
    pub size: (f32, f32),
}

/// Точка узла: выполнение («потом») или значение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinKind {
    Flow,
    Value(Ty),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub name: String,
    pub kind: PinKind,
    /// Можно не подключать (необязательный аргумент функции).
    pub optional: bool,
}

/// Что за узел и какие у него точки.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeSpec {
    pub title: String,
    pub ins: Vec<Pin>,
    pub outs: Vec<Pin>,
    /// Узел-событие: с него начинается функция Luau.
    pub event: bool,
    /// Чистое значение: встраивается в выражение, точек выполнения нет.
    pub pure: bool,
    /// Настройки узла в `args`, без точки (`name` у `value.me`, `op` у сравнения).
    pub settings: Vec<&'static str>,
}

fn flow(name: &str) -> Pin {
    Pin {
        name: name.to_owned(),
        kind: PinKind::Flow,
        optional: true,
    }
}

fn value(name: &str, ty: Ty, optional: bool) -> Pin {
    Pin {
        name: name.to_owned(),
        kind: PinKind::Value(ty),
        optional,
    }
}

/// Таблицы каталога, функции которых становятся узлами (скриптам предметов).
const TABLES: [&str; 6] = ["scene", "input", "story", "quest", "npc", ""];
/// Функции, которые узлами не бывают: они объявляют, а не делают.
/// Не узлы: общие `params {}`/`emits {}` и помощники объявлений (`seconds(…)`…) —
/// у графа для этого свои списки `params` и `emits`.
const NOT_NODES: [&str; 8] = [
    "params", "emits", "seconds", "number", "flag", "text", "thing", "sound",
];

fn not_node(table: &str, name: &str) -> bool {
    table.is_empty() && NOT_NODES.contains(&name)
}
/// Сравнения и логика для `value.compare`.
pub const OPS: [&str; 8] = ["==", "~=", "<", "<=", ">", ">=", "and", "or"];
/// Действия `value.math` («Посчитать»): знаки и меньшее / большее из двух.
pub const MATH_OPS: [&str; 6] = ["+", "-", "*", "/", "min", "max"];

/// Аргументы обработчика из каталога: `(me, name, from)` → `name`, `from` (кроме `me`,
/// `hero`).
fn handler_args(cap: &Cap) -> Vec<&'static str> {
    cap.args
        .trim_matches(['(', ')'])
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty() && *a != "me" && *a != "hero")
        .collect()
}

/// Таблицы каталога только для скриптов экранов (Вт.7): `ui.open`, `game.heal`…
const SCREEN_TABLES: [&str; 2] = ["ui", "game"];

fn function_cap(kind: &str) -> Option<&'static Cap> {
    let (table, name) = kind.rsplit_once('.').unwrap_or(("", kind));
    if !(TABLES.contains(&table) || SCREEN_TABLES.contains(&table)) || not_node(table, name) {
        return None;
    }
    catalog::section(table)?
        .caps
        .iter()
        .find(|c| c.name == name && c.kind == Kind::Function)
}

/// Все виды узлов: свои узлы графа, события и функции каталога — для поиска в редакторе.
pub fn kinds() -> Vec<String> {
    let mut out: Vec<String> = [
        "flow.if",
        "flow.page",
        "set.me",
        "clear.me",
        "value.me",
        "value.hero",
        "value.param",
        "value.const",
        "value.compare",
        "value.not",
        "value.math",
        "value.pick",
    ]
    .map(str::to_owned)
    .to_vec();
    out.extend(
        catalog::HANDLERS
            .iter()
            .map(|h| format!("handlers.{}", h.name)),
    );
    out.extend(crate::graph_more::kinds());
    for table in TABLES.into_iter().chain(SCREEN_TABLES) {
        let Some(section) = catalog::section(table) else {
            continue;
        };
        for c in section.caps {
            if c.kind == Kind::Function && !not_node(table, c.name) {
                out.push(if table.is_empty() {
                    c.name.to_owned()
                } else {
                    format!("{table}.{}", c.name)
                });
            }
        }
    }
    out
}

/// Запись каталога для узла-функции или события (подсказка, название): `None` у своих
/// узлов графа.
pub fn cap_of(kind: &str) -> Option<&'static Cap> {
    match kind.strip_prefix("handlers.") {
        Some(name) => catalog::HANDLERS.iter().find(|c| c.name == name),
        None if kind.starts_with("ui.on_") => None,
        None => function_cap(kind),
    }
}

/// Точки узла с его настройками: у «Записать в экран» входы — его строки, у «Выбора по
/// значению» выходы — его варианты (Вт.11). У остальных — как [`spec`].
pub fn node_spec(n: &Node) -> Option<NodeSpec> {
    let mut s = spec(&n.kind)?;
    crate::graph_more::adapt(&mut s, &n.kind, &n.args);
    Some(s)
}

/// Точки и смысл узла вида `kind`. `None` — такого вида нет.
pub fn spec(kind: &str) -> Option<NodeSpec> {
    if let Some(s) = crate::graph_more::spec(kind) {
        return Some(s);
    }
    let simple = |title: &str, ins, outs, pure, settings| NodeSpec {
        title: title.to_owned(),
        ins,
        outs,
        event: false,
        pure,
        settings,
    };
    match kind {
        "flow.if" => {
            return Some(simple(
                "Если",
                vec![flow("in"), value("condition", Ty::Bool, false)],
                vec![flow("then"), flow("else")],
                false,
                vec![],
            ));
        }
        // Страницы-состояния (Ил.7): «Перейти на страницу N» — дальше у предмета
        // работают правила страницы N (события с `page`).
        "flow.page" => {
            return Some(simple(
                "На страницу",
                vec![flow("in"), value("page", Ty::Number, false)],
                vec![flow("next")],
                false,
                vec![],
            ));
        }
        "set.me" => {
            return Some(simple(
                "Запомнить в me",
                vec![flow("in"), value("value", Ty::Value, false)],
                vec![flow("next")],
                false,
                vec!["name"],
            ));
        }
        "clear.me" => {
            return Some(simple(
                "Забыть в me",
                vec![flow("in")],
                vec![flow("next")],
                false,
                vec!["name"],
            ));
        }
        "value.me" | "value.hero" | "value.param" => {
            let title = match kind {
                "value.me" => "Поле me",
                "value.hero" => "Поле героя",
                _ => "Настройка",
            };
            return Some(simple(
                title,
                vec![],
                vec![value("value", Ty::Value, false)],
                true,
                vec!["name"],
            ));
        }
        "value.const" => {
            return Some(simple(
                "Значение",
                vec![],
                vec![value("value", Ty::Value, false)],
                true,
                vec!["value"],
            ));
        }
        "value.compare" => {
            return Some(simple(
                "Сравнить",
                vec![value("a", Ty::Value, false), value("b", Ty::Value, false)],
                vec![value("value", Ty::Bool, false)],
                true,
                vec!["op"],
            ));
        }
        "value.math" => {
            return Some(simple(
                "Посчитать",
                vec![value("a", Ty::Number, false), value("b", Ty::Number, false)],
                vec![value("value", Ty::Number, false)],
                true,
                vec!["op"],
            ));
        }
        "value.pick" => {
            return Some(simple(
                "Одно из",
                vec![
                    value("condition", Ty::Bool, false),
                    value("yes", Ty::Value, false),
                    value("no", Ty::Value, false),
                ],
                vec![value("value", Ty::Value, false)],
                true,
                vec![],
            ));
        }
        "value.not" => {
            return Some(simple(
                "Не",
                vec![value("a", Ty::Bool, false)],
                vec![value("value", Ty::Bool, false)],
                true,
                vec![],
            ));
        }
        _ => {}
    }
    if let Some(name) = kind.strip_prefix("handlers.") {
        let cap = catalog::HANDLERS.iter().find(|c| c.name == name)?;
        let mut outs = vec![flow("next")];
        outs.extend(
            handler_args(cap)
                .into_iter()
                .map(|a| value(a, Ty::Value, false)),
        );
        return Some(NodeSpec {
            title: cap.title.to_owned(),
            ins: vec![],
            outs,
            event: true,
            pure: false,
            settings: vec![],
        });
    }
    let cap = function_cap(kind)?;
    let args: Vec<Pin> = cap
        .params
        .iter()
        .map(|a| value(a.name, a.ty, a.optional))
        .collect();
    if cap.returns == Ty::Nothing {
        let mut ins = vec![flow("in")];
        ins.extend(args);
        Some(simple(cap.title, ins, vec![flow("next")], false, vec![]))
    } else {
        Some(simple(
            cap.title,
            args,
            vec![value("value", cap.returns, false)],
            true,
            vec![],
        ))
    }
}

/// Подпись точки `name` узла вида `kind` по-русски: на холсте и в ошибках одна и та же.
pub fn pin_title<'a>(kind: &str, name: &'a str) -> &'a str {
    if crate::graph_more::has_letters(kind) && crate::graph_more::LETTERS.contains(&name) {
        return name;
    }
    match name {
        "condition" => "условие",
        "page" => "страница",
        "value" => "значение",
        "a" => "что",
        "b" => "с чем",
        "name" => "имя",
        "from" => "от кого",
        "dt" => "шаг, с",
        "yes" => "если да",
        "no" => "если нет",
        "item" => "элемент",
        "index" => "номер",
        "list" => "список",
        "count" => "сколько раз",
        "body" => "каждый раз",
        "row" => "строка",
        "text" => "текст",
        "by" => "разделитель",
        "bad" => "если ошибка",
        "of" => "запись",
        "key" => "клавиша",
        "what" => "что",
        other => other,
    }
}

/// Название настройки `key` узла вида `kind` для ошибок.
fn setting_title<'a>(kind: &str, key: &'a str) -> &'a str {
    match (kind, key) {
        ("ui.on_open" | "ui.on_close", "name") => "экран",
        ("ui.on_key", "name") => "клавиша",
        (k, "name") if k.starts_with("ui.on_") => "блок",
        ("value.screen" | "set.screen", "name") => "имя данных экрана",
        ("value.param", "name") => "настройка",
        ("value.me" | "set.me" | "clear.me" | "value.hero", "name")
        | ("value.field" | "set.field", "name") => "поле",
        (k, "name") if k.starts_with("fn.") => "имя своего узла",
        (_, "name") => "имя",
        (_, "expr") => "формула",
        (_, "text") => "шаблон",
        (_, "op") => "действие",
        (_, "list") => "список",
        (_, other) => other,
    }
}

/// Ошибка графа: на каком узле (если на узле) и что не так.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphError {
    pub node: Option<u32>,
    pub text: String,
}

/// Перевод в Luau: текст и для каждой строки (с 0; Luau сообщает строки с 1, то есть
/// `lines[n - 1]`) — узел, из которого она вышла, или `None` (шапка, `end`).
#[derive(Clone, Debug, PartialEq)]
pub struct Luau {
    pub text: String,
    pub lines: Vec<Option<u32>>,
}

impl Luau {
    /// Узел строки Luau `line` (с 1, как в ошибках Luau).
    pub fn node_of(&self, line: usize) -> Option<u32> {
        self.lines.get(line.checked_sub(1)?).copied().flatten()
    }
}

/// Прочитать граф из текста `.rlogic`.
pub fn parse(text: &str) -> Result<Graph, String> {
    let g: Graph = ron::from_str(text).map_err(|e| format!("файл узлов: {e}"))?;
    if g.format != FORMAT {
        return Err(format!(
            "файл узлов: формат «{}», нужен «{FORMAT}»",
            g.format
        ));
    }
    if g.version > VERSION {
        return Err(format!(
            "файл узлов версии {}, движок знает до {VERSION}: обновите движок",
            g.version
        ));
    }
    Ok(g)
}

/// Текст `.rlogic` (для записи редактором).
pub fn to_text(g: &Graph) -> String {
    let cfg = ron::ser::PrettyConfig::new().struct_names(false);
    ron::ser::to_string_pretty(g, cfg).unwrap_or_default()
}

fn literal(v: &ArgValue) -> String {
    match v {
        ArgValue::Flag(b) => b.to_string(),
        ArgValue::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{n:.1}")
            } else {
                format!("{n}")
            }
        }
        ArgValue::Text(t) => {
            let mut s = String::from("\"");
            for c in t.chars() {
                match c {
                    '"' => s.push_str("\\\""),
                    '\\' => s.push_str("\\\\"),
                    '\n' => s.push_str("\\n"),
                    c if c.is_control() => s.push_str(&format!("\\u{{{:x}}}", c as u32)),
                    _ => s.push(c),
                }
            }
            s.push('"');
            s
        }
    }
}

/// Имя Luau: буквы латиницей, цифры, `_`, не с цифры.
fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

struct Out {
    text: String,
    lines: Vec<Option<u32>>,
}

impl Out {
    fn line(&mut self, depth: usize, text: &str, node: Option<u32>) {
        for _ in 0..depth {
            self.text.push_str("    ");
        }
        self.text.push_str(text);
        self.text.push('\n');
        self.lines.push(node);
    }
}

struct Ctx<'a> {
    nodes: BTreeMap<u32, (&'a Node, NodeSpec)>,
    /// Вход `(узел, точка)` → откуда провод.
    into: BTreeMap<(u32, &'a str), (u32, &'a str)>,
    /// Выход выполнения `(узел, точка)` → куда.
    next: BTreeMap<(u32, &'a str), u32>,
    errors: Vec<GraphError>,
    /// Имена аргументов обработчика, который сейчас пишется (`name`, `from`).
    handler: Option<u32>,
    /// Есть ли у текущего обработчика аргумент `hero`.
    handler_hero: bool,
    /// Циклы «Для каждого» / «Повторить», внутри которых сейчас пишется текст.
    loops: Vec<u32>,
    /// Помощники Luau, которые понадобились (виды узлов из `graph_more::HELPERS`).
    helpers: BTreeSet<&'static str>,
    /// Свои узлы графа (Вт.9): имя → имя функции Luau.
    functions: BTreeMap<String, String>,
    /// Граф — скрипт экрана: формула и шаблон читают данные экрана по имени (Вт.11).
    screen: bool,
    /// След значений (Ил.3б): значение по проводу идёт через `__w(узел, вход, значение)`.
    wires: bool,
}

/// Путь данных экрана: слова латиницей через точку (`shown`, `player.hp`).
fn is_path(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(is_ident)
}

/// Число, которое Luau умеет записать: NaN и бесконечность — ошибка графа.
fn finite(v: &ArgValue) -> bool {
    !matches!(v, ArgValue::Number(n) if !n.is_finite())
}

impl Ctx<'_> {
    /// Значение из файла в текст Luau; плохое число — ошибка на узле.
    fn lit(&mut self, node: Option<u32>, v: &ArgValue) -> String {
        if !finite(v) {
            self.err(node, "число должно быть обычным: не NaN и не бесконечность");
            return "nil".to_owned();
        }
        literal(v)
    }

    fn err(&mut self, node: Option<u32>, text: impl Into<String>) {
        let e = GraphError {
            node,
            text: text.into(),
        };
        // Значение могут спросить дважды — ошибка одна.
        if !self.errors.contains(&e) {
            self.errors.push(e);
        }
    }

    fn setting(&mut self, id: u32, key: &str) -> Option<String> {
        let v = self
            .nodes
            .get(&id)
            .and_then(|(n, _)| n.args.get(key).cloned());
        match v {
            // Пустой шаблон — это пустой текст, остальное пустым не бывает.
            Some(ArgValue::Text(t)) if key == "text" || !t.trim().is_empty() => Some(t),
            Some(other) if !matches!(other, ArgValue::Text(_)) => Some(self.lit(Some(id), &other)),
            _ => {
                let kind = self.nodes.get(&id).map_or("", |(n, _)| n.kind.as_str());
                let what = setting_title(kind, key);
                self.err(Some(id), format!("не задано: {what}"));
                None
            }
        }
    }

    /// Выражение Luau для входа `pin` узла `id`: провод или значение в `args`.
    fn input(&mut self, id: u32, pin: &Pin, seen: &mut BTreeSet<u32>) -> Option<String> {
        if let Some(&(from, out)) = self.into.get(&(id, pin.name.as_str())) {
            let e = self.expr(from, out, seen)?;
            if self.wires {
                return Some(format!(
                    "__w({id}, {}, {e})",
                    literal(&ArgValue::Text(pin.name.clone()))
                ));
            }
            return Some(e);
        }
        let given = self
            .nodes
            .get(&id)
            .and_then(|(n, _)| n.args.get(&pin.name).cloned());
        match given {
            Some(v) => Some(self.lit(Some(id), &v)),
            None if pin.optional => None,
            None => {
                let kind = self.nodes.get(&id).map_or("", |(n, _)| n.kind.as_str());
                let what = pin_title(kind, &pin.name);
                self.err(Some(id), format!("нет значения «{what}»"));
                Some("nil".to_owned())
            }
        }
    }

    /// Выражение выхода `out` узла-значения `id`.
    fn expr(&mut self, id: u32, out: &str, seen: &mut BTreeSet<u32>) -> Option<String> {
        if !seen.insert(id) {
            self.err(Some(id), "значения замкнуты в круг");
            return Some("nil".to_owned());
        }
        let Some((node, spec)) = self.nodes.get(&id).map(|(n, s)| ((*n).clone(), s.clone())) else {
            return Some("nil".to_owned());
        };
        let text = if spec.event {
            // Аргумент обработчика: только внутри своего обработчика.
            if self.handler != Some(id) {
                self.err(
                    Some(id),
                    format!("«{out}» этого события нельзя брать в другом событии"),
                );
            }
            Some(out.to_owned())
        } else if matches!(node.kind.as_str(), "flow.each" | "flow.repeat") {
            if !self.loops.contains(&id) {
                self.err(
                    Some(id),
                    format!("«{out}» цикла можно брать только внутри него (по «каждый раз»)"),
                );
            }
            Some(format!("{out}{id}"))
        } else if !spec.pure {
            self.err(
                Some(id),
                "у узла с выполнением нет значения: соедините его точки «потом»",
            );
            Some("nil".to_owned())
        } else {
            match node.kind.as_str() {
                "value.me" | "value.hero" | "value.param" => {
                    let name = self.setting(id, "name").unwrap_or_default();
                    if !name.is_empty() && !is_ident(&name) {
                        self.err(Some(id), format!("имя «{name}»: только латиница и _"));
                    }
                    if node.kind == "value.hero" && !self.handler_hero {
                        self.err(Some(id), "у этого события нет героя");
                    }
                    let base = match node.kind.as_str() {
                        "value.me" => "me",
                        "value.hero" => "hero",
                        _ => "me.params",
                    };
                    Some(format!("{base}.{name}"))
                }
                "value.const" => {
                    let v = node.args.get("value").cloned();
                    match v {
                        Some(v) => Some(self.lit(Some(id), &v)),
                        None => {
                            self.err(Some(id), "не задано значение");
                            Some("nil".to_owned())
                        }
                    }
                }
                "value.compare" => {
                    let op = self.setting(id, "op").unwrap_or_default();
                    if !OPS.contains(&op.as_str()) {
                        self.err(Some(id), format!("сравнение «{op}» не знаю"));
                    }
                    let a = self.input(id, &spec.ins[0], seen).unwrap_or_default();
                    let b = self.input(id, &spec.ins[1], seen).unwrap_or_default();
                    Some(format!("({a} {op} {b})"))
                }
                "value.not" => {
                    let a = self.input(id, &spec.ins[0], seen).unwrap_or_default();
                    Some(format!("(not {a})"))
                }
                "value.math" => {
                    let op = self.setting(id, "op").unwrap_or_default();
                    let a = self.input(id, &spec.ins[0], seen).unwrap_or_default();
                    let b = self.input(id, &spec.ins[1], seen).unwrap_or_default();
                    Some(match op.as_str() {
                        "min" | "max" => format!("math.{op}({a}, {b})"),
                        "+" | "-" | "*" | "/" => format!("({a} {op} {b})"),
                        _ => {
                            self.err(Some(id), format!("действие «{op}» не знаю"));
                            "nil".to_owned()
                        }
                    })
                }
                "value.pick" => {
                    let c = self.input(id, &spec.ins[0], seen).unwrap_or_default();
                    let a = self.input(id, &spec.ins[1], seen).unwrap_or_default();
                    let b = self.input(id, &spec.ins[2], seen).unwrap_or_default();
                    Some(format!("(if {c} then {a} else {b})"))
                }
                kind if crate::graph_more::spec(kind).is_some() => {
                    Some(self.more_value(id, &node, &spec, seen))
                }
                kind => Some(self.call(id, kind, &spec, seen)),
            }
        };
        seen.remove(&id);
        text
    }

    /// Вызов своего узла: `__fn1(a, b, c, d)`; лишние пустые входы в конце не пишутся.
    fn own_call(&mut self, id: u32, spec: &NodeSpec, seen: &mut BTreeSet<u32>) -> String {
        let name = self.setting(id, "name").unwrap_or_default();
        let Some(f) = self.functions.get(&name).cloned() else {
            self.err(Some(id), format!("своего узла «{name}» в графе нет"));
            return "nil".to_owned();
        };
        let args: Vec<Option<String>> = spec
            .ins
            .iter()
            .filter(|p| p.kind != PinKind::Flow)
            .map(|p| self.input(id, p, seen))
            .collect();
        let last = args.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        let list: Vec<String> = args[..last]
            .iter()
            .map(|a| a.clone().unwrap_or_else(|| "nil".to_owned()))
            .collect();
        format!("{f}({})", list.join(", "))
    }

    /// Узлы-значения экранов, списков, формулы и шаблона (Вт.7).
    fn more_value(
        &mut self,
        id: u32,
        node: &Node,
        spec: &NodeSpec,
        seen: &mut BTreeSet<u32>,
    ) -> String {
        let mut arg = |ctx: &mut Self, n: usize| {
            ctx.input(id, &spec.ins[n], seen)
                .unwrap_or_else(|| "nil".to_owned())
        };
        let kind = node.kind.as_str();
        if let Some(helper) = crate::graph_more::HELPERS.iter().find(|(k, _)| *k == kind) {
            self.helpers.insert(helper.0);
        }
        match kind {
            "fn.get" => self.own_call(id, spec, seen),
            "value.screen" => {
                let name = self.setting(id, "name").unwrap_or_default();
                if !name.is_empty() && !is_path(&name) {
                    self.err(
                        Some(id),
                        format!("имя «{name}»: слова латиницей через точку"),
                    );
                }
                format!("screen.{name}")
            }
            "value.formula" | "value.template" => {
                let ins: Vec<Option<String>> =
                    spec.ins.iter().map(|p| self.input(id, p, seen)).collect();
                let ins: [Option<String>; 4] = [
                    ins[0].clone(),
                    ins[1].clone(),
                    ins[2].clone(),
                    ins[3].clone(),
                ];
                let made = if kind == "value.formula" {
                    let e = self.setting(id, "expr").unwrap_or_default();
                    crate::graph_more::formula(&e, &ins, self.screen)
                } else {
                    let t = self.setting(id, "text").unwrap_or_default();
                    crate::graph_more::template(&t, &ins, self.screen, |p| {
                        literal(&ArgValue::Text(p.to_owned()))
                    })
                };
                if made.as_ref().is_ok_and(|m| m.contains("__choose(")) {
                    self.helpers.insert("choose");
                }
                if made.as_ref().is_ok_and(|m| m.contains("__join(")) {
                    self.helpers.insert("join");
                }
                if made.as_ref().is_ok_and(|m| m.contains("__pick(")) {
                    self.helpers.insert("pick");
                }
                made.unwrap_or_else(|e| {
                    self.err(Some(id), e);
                    "nil".to_owned()
                })
            }
            "value.calc" => {
                let t = arg(self, 0);
                match self.input(id, &spec.ins[1], seen) {
                    Some(bad) => format!("__calc({t}, {bad})"),
                    None => format!("__calc({t})"),
                }
            }
            "value.number" => format!("(tonumber({}) or 0)", arg(self, 0)),
            "value.text" => format!("tostring({})", arg(self, 0)),
            "value.field" => {
                let name = self.setting(id, "name").unwrap_or_default();
                if !name.is_empty() && !is_ident(&name) {
                    self.err(Some(id), format!("поле «{name}»: только латиница и _"));
                }
                format!("__field({}, \"{name}\")", arg(self, 0))
            }
            "screen.buttons" => {
                let t = match node.args.get("items") {
                    Some(ArgValue::Text(t)) => t.clone(),
                    _ => String::new(),
                };
                let items: Vec<String> = crate::graph_more::items_of(&t)
                    .into_iter()
                    .map(|b| {
                        let value = match b.value.parse::<f64>() {
                            Ok(n) if n.is_finite() => literal(&ArgValue::Number(n)),
                            _ => literal(&ArgValue::Text(b.value.clone())),
                        };
                        let mut row = format!(
                            "{{value = {value}, text = {}",
                            literal(&ArgValue::Text(b.text))
                        );
                        if !b.icon.is_empty() {
                            row.push_str(&format!(", icon = {}", literal(&ArgValue::Text(b.icon))));
                        }
                        row.push('}');
                        row
                    })
                    .collect();
                if items.is_empty() {
                    self.err(Some(id), "в списке нет ни одной кнопки");
                }
                format!("{{{}}}", items.join(", "))
            }
            "list.new" => "{}".to_owned(),
            "list.count" => format!("#({} or {{}})", arg(self, 0)),
            "list.split" => {
                let t = arg(self, 0);
                let by = self.input(id, &spec.ins[1], seen);
                match by {
                    Some(b) => format!("__list_split({t}, {b})"),
                    None => format!("__list_split({t})"),
                }
            }
            "list.get" | "list.add" | "list.remove" | "list.find" => {
                let a = arg(self, 0);
                let b = arg(self, 1);
                let f = kind.replace('.', "_");
                format!("__{f}({a}, {b})")
            }
            "list.replace" => {
                let a = arg(self, 0);
                let b = arg(self, 1);
                let c = arg(self, 2);
                format!("__list_replace({a}, {b}, {c})")
            }
            _ => "nil".to_owned(),
        }
    }

    /// Вызов функции движка: `scene.show("шипы")`. Необязательные в конце без значения
    /// не пишутся.
    fn call(&mut self, id: u32, kind: &str, spec: &NodeSpec, seen: &mut BTreeSet<u32>) -> String {
        let args: Vec<Option<String>> = spec
            .ins
            .iter()
            .filter(|p| p.kind != PinKind::Flow)
            .map(|p| self.input(id, p, seen))
            .collect();
        let last = args.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        let list: Vec<String> = args[..last]
            .iter()
            .map(|a| a.clone().unwrap_or_else(|| "nil".to_owned()))
            .collect();
        let name = kind.strip_prefix('.').unwrap_or(kind);
        format!("{name}({})", list.join(", "))
    }

    /// Цепочка выполнения с узла `id`.
    fn chain(
        &mut self,
        mut id: Option<u32>,
        depth: usize,
        out: &mut Out,
        path: &mut BTreeSet<u32>,
    ) {
        while let Some(cur) = id {
            if !path.insert(cur) {
                self.err(Some(cur), "провода выполнения замкнуты в круг");
                return;
            }
            let Some((node, spec)) = self.nodes.get(&cur).map(|(n, s)| ((*n).clone(), s.clone()))
            else {
                return;
            };
            if spec.event || spec.pure {
                self.err(Some(cur), "сюда нельзя прийти по проводу выполнения");
                return;
            }
            let mut seen = BTreeSet::new();
            match node.kind.as_str() {
                "flow.if" => {
                    let cond = self.input(cur, &spec.ins[1], &mut seen).unwrap_or_default();
                    out.line(depth, &format!("if {cond} then"), Some(cur));
                    let then = self.next.get(&(cur, "then")).copied();
                    self.chain(then, depth + 1, out, &mut path.clone());
                    if let Some(other) = self.next.get(&(cur, "else")).copied() {
                        out.line(depth, "else", Some(cur));
                        self.chain(Some(other), depth + 1, out, &mut path.clone());
                    }
                    out.line(depth, "end", Some(cur));
                    return;
                }
                "flow.page" => {
                    let v = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "1".to_owned());
                    out.line(depth, &format!("me.page = {v}"), Some(cur));
                }
                "set.me" => {
                    let name = self.setting(cur, "name").unwrap_or_default();
                    if !name.is_empty() && !is_ident(&name) {
                        self.err(Some(cur), format!("имя «{name}»: только латиница и _"));
                    }
                    let v = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    out.line(depth, &format!("me.{name} = {v}"), Some(cur));
                }
                "clear.me" => {
                    let name = self.setting(cur, "name").unwrap_or_default();
                    if !name.is_empty() && !is_ident(&name) {
                        self.err(Some(cur), format!("имя «{name}»: только латиница и _"));
                    }
                    out.line(depth, &format!("me.{name} = nil"), Some(cur));
                }
                "fn.do" => {
                    let call = self.own_call(cur, &spec, &mut seen);
                    out.line(depth, &call, Some(cur));
                }
                "fn.return" => {
                    let inside = self
                        .handler
                        .and_then(|h| self.nodes.get(&h))
                        .is_some_and(|(n, _)| n.kind == "fn.start");
                    if !inside {
                        self.err(Some(cur), "«Вернуть» — только в теле своего узла");
                    }
                    match self.input(cur, &spec.ins[1], &mut seen) {
                        Some(v) => out.line(depth, &format!("return {v}"), Some(cur)),
                        None => out.line(depth, "return", Some(cur)),
                    }
                    return;
                }
                "set.screen" => {
                    let name = self.setting(cur, "name").unwrap_or_default();
                    if !name.is_empty() && !is_path(&name) {
                        self.err(
                            Some(cur),
                            format!("имя «{name}»: слова латиницей через точку"),
                        );
                    }
                    let v = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    out.line(depth, &format!("screen.{name} = {v}"), Some(cur));
                }
                "screen.write" => {
                    let rows: Vec<Pin> = spec.ins.iter().skip(1).cloned().collect();
                    if rows.is_empty() {
                        self.err(Some(cur), "в «Записать в экран» нет ни одной строки");
                    }
                    for pin in rows {
                        if !is_path(&pin.name) {
                            self.err(
                                Some(cur),
                                format!("имя «{}»: слова латиницей через точку", pin.name),
                            );
                        }
                        let v = self
                            .input(cur, &pin, &mut seen)
                            .unwrap_or_else(|| "nil".to_owned());
                        out.line(depth, &format!("screen.{} = {v}", pin.name), Some(cur));
                    }
                }
                "flow.switch" => {
                    let v = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    let cases = match node.args.get("cases") {
                        Some(ArgValue::Text(t)) => crate::graph_more::cases_of(t),
                        _ => Vec::new(),
                    };
                    if cases.is_empty() {
                        self.err(Some(cur), "у «Выбора по значению» нет вариантов");
                        return;
                    }
                    let var = format!("__v{cur}");
                    out.line(depth, &format!("local {var} = tostring({v})"), Some(cur));
                    for (i, case) in cases.iter().enumerate() {
                        let test: Vec<String> = case
                            .iter()
                            .map(|w| format!("{var} == {}", literal(&ArgValue::Text(w.clone()))))
                            .collect();
                        let head = if i == 0 { "if" } else { "elseif" };
                        out.line(
                            depth,
                            &format!("{head} {} then", test.join(" or ")),
                            Some(cur),
                        );
                        let to = self
                            .next
                            .get(&(cur, format!("case{}", i + 1).as_str()))
                            .copied();
                        self.chain(to, depth + 1, out, &mut path.clone());
                    }
                    if let Some(other) = self.next.get(&(cur, "else")).copied() {
                        out.line(depth, "else", Some(cur));
                        self.chain(Some(other), depth + 1, out, &mut path.clone());
                    }
                    out.line(depth, "end", Some(cur));
                    return;
                }
                "set.field" => {
                    let name = self.setting(cur, "name").unwrap_or_default();
                    if !name.is_empty() && !is_ident(&name) {
                        self.err(Some(cur), format!("поле «{name}»: только латиница и _"));
                    }
                    let of = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    let v = self
                        .input(cur, &spec.ins[2], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    out.line(depth, &format!("({of}).{name} = {v}"), Some(cur));
                }
                "flow.each" | "flow.repeat" => {
                    let what = self
                        .input(cur, &spec.ins[1], &mut seen)
                        .unwrap_or_else(|| "nil".to_owned());
                    let head = if node.kind == "flow.each" {
                        format!("for index{cur}, item{cur} in ipairs({what} or {{}}) do")
                    } else {
                        format!("for index{cur} = 1, {what} do")
                    };
                    out.line(depth, &head, Some(cur));
                    self.loops.push(cur);
                    let body = self.next.get(&(cur, "body")).copied();
                    self.chain(body, depth + 1, out, &mut path.clone());
                    self.loops.pop();
                    out.line(depth, "end", Some(cur));
                }
                kind => {
                    let call = self.call(cur, kind, &spec, &mut seen);
                    out.line(depth, &call, Some(cur));
                }
            }
            id = self.next.get(&(cur, "next")).copied();
        }
    }
}

fn param_line(p: &GraphParam) -> String {
    let title = literal(&ArgValue::Text(p.title.clone()));
    format!("{} = {}({}, {title}),", p.name, p.kind, literal(&p.default))
}

/// Перевести граф в Luau. Ошибки — все сразу списком.
pub fn to_luau(g: &Graph) -> Result<Luau, Vec<GraphError>> {
    luau_of(g, false)
}

/// Как [`to_luau`], но значения по проводам идут через `__w(узел, вход, значение)` —
/// для следа значений (Ил.3б). Помощника `__w` ставит [`crate::trace`].
pub fn to_luau_traced(g: &Graph) -> Result<Luau, Vec<GraphError>> {
    luau_of(g, true)
}

/// Страница события (Ил.7): `page` в `args` — целое от 1; нет — событие всех страниц.
fn page_of(ctx: &Ctx, id: u32) -> Result<Option<u32>, String> {
    match ctx.nodes.get(&id).and_then(|(n, _)| n.args.get("page")) {
        None => Ok(None),
        Some(ArgValue::Number(p)) if *p >= 1.0 && p.fract() == 0.0 => Ok(Some(*p as u32)),
        Some(_) => Err("страница — целое число от 1".to_owned()),
    }
}

fn luau_of(g: &Graph, wires: bool) -> Result<Luau, Vec<GraphError>> {
    let mut ctx = Ctx {
        nodes: BTreeMap::new(),
        into: BTreeMap::new(),
        next: BTreeMap::new(),
        errors: Vec::new(),
        handler: None,
        handler_hero: false,
        loops: Vec::new(),
        helpers: BTreeSet::new(),
        functions: BTreeMap::new(),
        screen: false,
        wires,
    };
    for n in &g.nodes {
        match node_spec(n) {
            Some(s) => {
                if ctx.nodes.insert(n.id, (n, s)).is_some() {
                    ctx.err(Some(n.id), format!("номер узла {} повторяется", n.id));
                }
            }
            None => ctx.err(Some(n.id), format!("неизвестный узел «{}»", n.kind)),
        }
    }
    for n in &g.nodes {
        let Some(s) = node_spec(n) else { continue };
        for key in n.args.keys() {
            // Страница события (Ил.7): у событий предмета.
            let page = key == "page" && n.kind.starts_with("handlers.");
            let known = page
                || s.settings.contains(&key.as_str())
                || s.ins
                    .iter()
                    .any(|p| p.name == *key && p.kind != PinKind::Flow);
            if !known {
                ctx.err(Some(n.id), format!("у узла нет точки «{key}»"));
            }
        }
    }
    let mut wires: Vec<&Wire> = g.wires.iter().collect();
    wires.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
    for w in wires {
        let pin_of = |id: u32, name: &str, outs: bool| {
            ctx.nodes.get(&id).and_then(|(_, s)| {
                let list = if outs { &s.outs } else { &s.ins };
                list.iter().find(|p| p.name == name).map(|p| p.kind)
            })
        };
        let (Some(a), Some(b)) = (
            pin_of(w.from.0, &w.from.1, true),
            pin_of(w.to.0, &w.to.1, false),
        ) else {
            let node = Some(w.from.0);
            ctx.err(
                node,
                format!(
                    "провод {}.{} → {}.{}: нет такой точки",
                    w.from.0, w.from.1, w.to.0, w.to.1
                ),
            );
            continue;
        };
        match (a, b) {
            (PinKind::Flow, PinKind::Flow) => {
                if ctx
                    .next
                    .insert((w.from.0, w.from.1.as_str()), w.to.0)
                    .is_some()
                {
                    ctx.err(Some(w.from.0), format!("из «{}» два провода", w.from.1));
                }
            }
            (PinKind::Value(_), PinKind::Value(_)) => {
                if ctx
                    .into
                    .insert((w.to.0, w.to.1.as_str()), (w.from.0, w.from.1.as_str()))
                    .is_some()
                {
                    ctx.err(Some(w.to.0), format!("в «{}» два провода", w.to.1));
                }
            }
            _ => ctx.err(
                Some(w.to.0),
                "провод выполнения и провод значения нельзя соединять",
            ),
        }
    }
    let mut out = Out {
        text: String::new(),
        lines: Vec::new(),
    };
    out.line(
        0,
        "-- Собрано из узлов (.rlogic): правьте граф, а не этот текст.",
        None,
    );
    if !g.params.is_empty() {
        out.line(0, "params {", None);
        for p in &g.params {
            if !is_ident(&p.name) {
                ctx.err(None, format!("настройка «{}»: только латиница и _", p.name));
            }
            if crate::params::ParamKind::of_word(&p.kind).is_none() {
                ctx.err(
                    None,
                    format!(
                        "настройка «{}»: вид «{}» не знаю (seconds, number, flag, text, thing, sound)",
                        p.name, p.kind
                    ),
                );
            }
            if !finite(&p.default) {
                ctx.err(
                    None,
                    format!("настройка «{}»: число не NaN и не бесконечность", p.name),
                );
            }
            out.line(1, &param_line(p), None);
        }
        out.line(0, "}", None);
    }
    if !g.emits.is_empty() {
        let list: Vec<String> = g
            .emits
            .iter()
            .map(|e| literal(&ArgValue::Text(e.clone())))
            .collect();
        out.line(0, &format!("emits {{ {} }}", list.join(", ")), None);
    }
    let mut events: Vec<(u32, String)> = ctx
        .nodes
        .iter()
        .filter(|(_, (_, s))| s.event)
        .map(|(id, (n, _))| (*id, n.kind.clone()))
        .collect();
    // Свои узлы — первыми: обработчики ниже их зовут.
    events.sort_by_key(|(_, k)| k != "fn.start");
    for (id, kind) in &events {
        if kind == "fn.start" {
            let name = ctx.setting(*id, "name").unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let n = ctx.functions.len() + 1;
            if ctx.functions.insert(name, format!("__fn{n}")).is_some() {
                ctx.err(Some(*id), "свой узел с таким именем уже есть");
            }
        }
    }
    let mut names = BTreeSet::new();
    let screen = events.iter().any(|(_, k)| k.starts_with("ui.on_"));
    ctx.screen = screen;
    for (id, kind) in &events {
        let key = if kind == "fn.start" {
            format!("{kind}:{id}")
        } else if kind == "ui.on_pick" {
            let name = ctx
                .nodes
                .get(id)
                .and_then(|(n, _)| n.args.get("name").cloned());
            format!(
                "ui.on_click:{}",
                name.map(|n| literal(&n)).unwrap_or_default()
            )
        } else if kind.starts_with("ui.on_") {
            let name = ctx
                .nodes
                .get(id)
                .and_then(|(n, _)| n.args.get("name").cloned());
            format!("{kind}:{}", name.map(|n| literal(&n)).unwrap_or_default())
        } else if kind.starts_with("handlers.") {
            // Одно событие на страницу (Ил.7): без страницы — одно на граф.
            match page_of(&ctx, *id) {
                Ok(p) => format!("{kind}:{}", p.map(|p| p.to_string()).unwrap_or_default()),
                Err(e) => {
                    ctx.err(Some(*id), e);
                    kind.clone()
                }
            }
        } else {
            kind.clone()
        };
        // Без имени — уже «не задано»: двойником не считается.
        let nameless = kind.starts_with("ui.on_")
            && !matches!(
                ctx.nodes.get(id).and_then(|(n, _)| n.args.get("name")),
                Some(ArgValue::Text(t)) if !t.trim().is_empty()
            );
        if !names.insert(key) && !nameless {
            ctx.err(Some(*id), "такое событие в графе уже есть");
        }
        if screen && kind.starts_with("handlers.") {
            ctx.err(
                Some(*id),
                "события предмета и события экрана в одном графе не живут: граф — либо поведение, либо скрипт экрана",
            );
        }
    }
    // Движок требует update у поведения: без узла «Каждый шаг» — пустой. У скрипта
    // экрана его нет.
    if !screen && !events.iter().any(|(_, k)| k == "handlers.update") {
        out.line(0, "function update(me, hero, dt)", None);
        out.line(0, "end", None);
    }
    let mut done = BTreeSet::new();
    for (id, kind) in events.clone() {
        if kind == "fn.start" {
            let name = ctx.setting(id, "name").unwrap_or_default();
            let f = ctx.functions.get(&name).cloned().unwrap_or_default();
            out.line(0, "", None);
            out.line(
                0,
                &format!("-- свой узел «{}»", name.replace('\n', " ")),
                Some(id),
            );
            out.line(0, &format!("local function {f}(a, b, c, d)"), Some(id));
            ctx.handler = Some(id);
            ctx.handler_hero = false;
            let first = ctx.next.get(&(id, "next")).copied();
            ctx.chain(first, 1, &mut out, &mut BTreeSet::new());
            ctx.handler = None;
            out.line(0, "end", Some(id));
            continue;
        }
        if kind == "ui.on_pick" {
            // Кнопка из списка: строка списка `screen.<list>` по номеру нажатой.
            let name = ctx.setting(id, "name").unwrap_or_default();
            let list = ctx.setting(id, "list").unwrap_or_default();
            if !list.is_empty() && !is_path(&list) {
                ctx.err(
                    Some(id),
                    format!("список «{list}»: слова латиницей через точку"),
                );
            }
            let name = literal(&ArgValue::Text(name));
            out.line(0, "", None);
            out.line(0, &format!("ui.on_click({name}, function(row)"), Some(id));
            out.line(
                1,
                &format!("local __it = (screen.{list} or {{}})[row]"),
                Some(id),
            );
            out.line(
                1,
                "local value = if type(__it) == \"table\" then __it.value else __it",
                Some(id),
            );
            out.line(
                1,
                "local text = if type(__it) == \"table\" then (__it.text or __it.value) else __it",
                Some(id),
            );
            ctx.handler = Some(id);
            ctx.handler_hero = false;
            let first = ctx.next.get(&(id, "next")).copied();
            ctx.chain(first, 1, &mut out, &mut BTreeSet::new());
            ctx.handler = None;
            out.line(0, "end)", Some(id));
            continue;
        }
        if let Some(event) = kind.strip_prefix("ui.on_") {
            let args = crate::graph_more::SCREEN_EVENTS
                .iter()
                .find(|(e, ..)| *e == event)
                .map(|(.., a)| a.join(", "))
                .unwrap_or_default();
            let name = ctx.setting(id, "name").unwrap_or_default();
            let name = literal(&ArgValue::Text(name));
            out.line(0, "", None);
            out.line(
                0,
                &format!("ui.on_{event}({name}, function({args})"),
                Some(id),
            );
            ctx.handler = Some(id);
            ctx.handler_hero = false;
            let first = ctx.next.get(&(id, "next")).copied();
            ctx.chain(first, 1, &mut out, &mut BTreeSet::new());
            ctx.handler = None;
            out.line(0, "end)", Some(id));
            continue;
        }
        if !done.insert(kind.clone()) {
            continue;
        }
        let name = kind.trim_start_matches("handlers.");
        let args = catalog::HANDLERS
            .iter()
            .find(|c| c.name == name)
            .map_or("(me)", |c| c.args);
        // Все события этого вида: без страницы — первыми, дальше по страницам (Ил.7).
        let mut same: Vec<(Option<u32>, u32)> = events
            .iter()
            .filter(|(_, k)| *k == kind)
            .map(|(i, _)| (page_of(&ctx, *i).ok().flatten(), *i))
            .collect();
        same.sort();
        out.line(0, "", None);
        out.line(0, &format!("function {name}{args}"), Some(id));
        let me = args
            .trim_matches(['(', ')'])
            .split(',')
            .next()
            .map_or("me", str::trim)
            .to_owned();
        // Страница — как была в начале события: «На страницу» внутри не запускает
        // сразу правила новой страницы.
        if same.iter().any(|(p, _)| p.is_some()) {
            out.line(1, &format!("local __page = {me}.page or 1"), Some(id));
        }
        for (page, id) in same {
            ctx.handler = Some(id);
            ctx.handler_hero = args
                .trim_matches(['(', ')'])
                .split(',')
                .any(|a| a.trim() == "hero");
            let first = ctx.next.get(&(id, "next")).copied();
            match page {
                None => ctx.chain(first, 1, &mut out, &mut BTreeSet::new()),
                Some(p) => {
                    out.line(1, &format!("if __page == {p} then"), Some(id));
                    ctx.chain(first, 2, &mut out, &mut BTreeSet::new());
                    out.line(1, "end", Some(id));
                }
            }
        }
        ctx.handler = None;
        out.line(0, "end", Some(id));
    }
    // Помощники списков — сразу после первой строки, до всего, что ими пользуется.
    if !ctx.helpers.is_empty() {
        let first = out.text.find('\n').map_or(0, |i| i + 1);
        let mut add = String::new();
        let mut n = 0;
        for (kind, text) in crate::graph_more::HELPERS {
            if ctx.helpers.contains(kind) {
                add.push_str(text);
                add.push('\n');
                n += 1;
            }
        }
        out.text.insert_str(first, &add);
        let at = out.lines.len().min(1);
        out.lines.splice(at..at, std::iter::repeat_n(None, n));
    }
    if ctx.errors.is_empty() {
        Ok(Luau {
            text: out.text,
            lines: out.lines,
        })
    } else {
        Err(ctx.errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ловушка узлами — то же, что `scenes/scripts/trap.luau` без звуков.
    pub(crate) const TRAP: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [
        (name: "delay", kind: "seconds", default: 0.5, title: "Задержка"),
        (name: "hold", kind: "seconds", default: 1.0, title: "Держать"),
    ],
    nodes: [
        (id: 1, kind: "handlers.on_touch", at: (0, 0)),
        (id: 2, kind: "flow.if", at: (200, 0)),
        (id: 3, kind: "value.me", args: {"name": "busy"}),
        (id: 4, kind: "set.me", args: {"name": "busy", "value": true}),
        (id: 5, kind: "wait"),
        (id: 6, kind: "value.param", args: {"name": "delay"}),
        (id: 7, kind: "scene.show", args: {"предмет": "шипы ловушки"}),
        (id: 8, kind: "wait"),
        (id: 9, kind: "value.param", args: {"name": "hold"}),
        (id: 10, kind: "scene.hide", args: {"предмет": "шипы ловушки"}),
        (id: 11, kind: "set.me", args: {"name": "busy", "value": false}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "value"), to: (2, "condition")),
        (from: (2, "else"), to: (4, "in")),
        (from: (4, "next"), to: (5, "in")),
        (from: (6, "value"), to: (5, "секунды")),
        (from: (5, "next"), to: (7, "in")),
        (from: (7, "next"), to: (8, "in")),
        (from: (9, "value"), to: (8, "секунды")),
        (from: (8, "next"), to: (10, "in")),
        (from: (10, "next"), to: (11, "in")),
    ],
)"#;

    #[test]
    fn trap_graph_becomes_luau() {
        let g = parse(TRAP).unwrap();
        let l = to_luau(&g).unwrap_or_else(|e| panic!("{e:?}"));
        let want = "\
-- Собрано из узлов (.rlogic): правьте граф, а не этот текст.
params {
    delay = seconds(0.5, \"Задержка\"),
    hold = seconds(1.0, \"Держать\"),
}
function update(me, hero, dt)
end

function on_touch(me, hero)
    if me.busy then
    else
        me.busy = true
        wait(me.params.delay)
        scene.show(\"шипы ловушки\")
        wait(me.params.hold)
        scene.hide(\"шипы ловушки\")
        me.busy = false
    end
end
";
        assert_eq!(l.text, want);
        assert_eq!(l.lines.len(), l.text.lines().count());
        // Строка `scene.show` (с 1) — узел 7.
        let n = l
            .text
            .lines()
            .position(|s| s.contains("scene.show"))
            .unwrap()
            + 1;
        assert_eq!(l.node_of(n), Some(7));
        assert_eq!(l.node_of(1), None);
    }

    /// Граф ловушки в Luau ведёт себя как `trap.luau`: коснулся — через «Задержку» шипы
    /// показались, через «Держать» спрятались.
    #[test]
    fn trap_graph_runs_like_the_script() {
        use crate::{ActorIn, HeroIn, SceneCommand, ScriptEvent, Scripts, ViewItem, scene};
        let l = to_luau(&parse(TRAP).unwrap()).unwrap();
        let mut s = Scripts::new();
        scene::lock(s.view()).set_items(vec![ViewItem {
            id: 5,
            name: "шипы ловушки".into(),
            ..ViewItem::default()
        }]);
        let id = s.load_text("trap.rlogic", &l.text);
        let a = s.actor(id).unwrap();
        let input = |time| ActorIn {
            time,
            alive: true,
            ..ActorIn::default()
        };
        let hero = HeroIn::default();
        s.run(&a, &input(0.0), &hero, 0.0);
        s.event(&a, &ScriptEvent::Touch, &hero, 0.0);
        let mut shown = Vec::new();
        for step in 1..=120 {
            let t = f64::from(step) / 60.0;
            s.run(&a, &input(t), &hero, 1.0 / 60.0);
            for c in scene::lock(s.view()).take_commands() {
                if let SceneCommand::Show { id: 5, shown: v } = c {
                    shown.push((step, v));
                }
            }
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(shown.len(), 2, "{shown:?}");
        assert!(shown[0].1 && !shown[1].1);
        // Показались через 0.5 с, спрятались ещё через 1 с.
        assert!((29..=31).contains(&shown[0].0), "{shown:?}");
        assert!((89..=91).contains(&shown[1].0), "{shown:?}");
    }

    /// Страницы-состояния (Ил.7): на первой странице касание показывает лампу и
    /// переводит на вторую, на второй — прячет и возвращает на первую.
    const PAGES: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    nodes: [
        (id: 1, kind: "handlers.on_touch", args: {"page": 1.0}),
        (id: 2, kind: "scene.show", args: {"предмет": "лампа"}),
        (id: 3, kind: "flow.page", args: {"page": 2.0}),
        (id: 4, kind: "handlers.on_touch", args: {"page": 2.0}),
        (id: 5, kind: "scene.hide", args: {"предмет": "лампа"}),
        (id: 6, kind: "flow.page", args: {"page": 1.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (2, "next"), to: (3, "in")),
        (from: (4, "next"), to: (5, "in")),
        (from: (5, "next"), to: (6, "in")),
    ],
)"#;

    #[test]
    fn pages_take_turns() {
        use crate::{ActorIn, HeroIn, SceneCommand, ScriptEvent, Scripts, ViewItem, scene};
        let l = to_luau(&parse(PAGES).unwrap()).unwrap();
        assert_eq!(l.text.matches("function on_touch").count(), 1, "{}", l.text);
        assert!(l.text.contains("if __page == 2 then"), "{}", l.text);
        let mut s = Scripts::new();
        scene::lock(s.view()).set_items(vec![ViewItem {
            id: 7,
            name: "лампа".into(),
            ..ViewItem::default()
        }]);
        let id = s.load_text("pages.rlogic", &l.text);
        let a = s.actor(id).unwrap();
        let input = ActorIn {
            alive: true,
            ..ActorIn::default()
        };
        let hero = HeroIn::default();
        s.run(&a, &input, &hero, 0.0);
        let mut shown = Vec::new();
        for _ in 0..3 {
            s.event(&a, &ScriptEvent::Touch, &hero, 0.0);
            s.run(&a, &input, &hero, 1.0 / 60.0);
            for c in scene::lock(s.view()).take_commands() {
                if let SceneCommand::Show { id: 7, shown: v } = c {
                    shown.push(v);
                }
            }
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(shown, [true, false, true]);
        // Одно событие на страницу; страница — целое от 1.
        let twice = PAGES.replace(
            r#"(id: 4, kind: "handlers.on_touch", args: {"page": 2.0})"#,
            r#"(id: 4, kind: "handlers.on_touch", args: {"page": 1.0})"#,
        );
        let e = to_luau(&parse(&twice).unwrap()).unwrap_err();
        assert!(e.iter().any(|e| e.text.contains("уже есть")), "{e:?}");
        let bad = PAGES.replace(r#"{"page": 2.0})"#, r#"{"page": 0.5})"#);
        let e = to_luau(&parse(&bad).unwrap()).unwrap_err();
        assert!(e.iter().any(|e| e.text.contains("целое")), "{e:?}");
    }

    /// Враг ходит туда-сюда: у стены разворачивается (`value.math`), бежит с
    /// «Скоростью»; «Одно из» выбирает знак (пока направления нет — влево).
    const WALKER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [(name: "speed", kind: "number", default: 0.3, title: "Скорость")],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "flow.if"),
        (id: 3, kind: "value.compare", args: {"op": "~=", "b": 0.0}),
        (id: 4, kind: "value.me", args: {"name": "wall"}),
        (id: 5, kind: "set.me", args: {"name": "dir"}),
        (id: 6, kind: "value.math", args: {"op": "-", "a": 0.0}),
        (id: 7, kind: "value.me", args: {"name": "wall"}),
        (id: 8, kind: "set.me", args: {"name": "move"}),
        (id: 9, kind: "value.math", args: {"op": "*"}),
        (id: 10, kind: "value.pick"),
        (id: 11, kind: "value.compare", args: {"op": "==", "b": 1.0}),
        (id: 12, kind: "value.me", args: {"name": "dir"}),
        (id: 13, kind: "value.const", args: {"value": 1.0}),
        (id: 14, kind: "value.param", args: {"name": "speed"}),
        (id: 15, kind: "value.const", args: {"value": -1.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (4, "value"), to: (3, "a")),
        (from: (3, "value"), to: (2, "condition")),
        (from: (2, "then"), to: (5, "in")),
        (from: (7, "value"), to: (6, "b")),
        (from: (6, "value"), to: (5, "value")),
        (from: (5, "next"), to: (8, "in")),
        (from: (2, "else"), to: (8, "in")),
        (from: (12, "value"), to: (11, "a")),
        (from: (11, "value"), to: (10, "condition")),
        (from: (13, "value"), to: (10, "yes")),
        (from: (15, "value"), to: (10, "no")),
        (from: (10, "value"), to: (9, "a")),
        (from: (14, "value"), to: (9, "b")),
        (from: (9, "value"), to: (8, "value")),
    ],
)"#;

    #[test]
    fn math_and_pick_nodes_steer_a_walker() {
        use crate::{ActorIn, HeroIn, Scripts};
        let l = to_luau(&parse(WALKER).unwrap()).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(l.text.contains("me.dir = (0.0 - me.wall)"), "{}", l.text);
        assert!(
            l.text
                .contains("me.move = ((if (me.dir == 1.0) then 1.0 else -1.0) * me.params.speed)"),
            "{}",
            l.text
        );
        let mut s = Scripts::new();
        let id = s.load_text("walker.rlogic", &l.text);
        let a = s.actor(id).unwrap();
        let hero = HeroIn::default();
        let step = |s: &mut Scripts, wall: f64| {
            let input = ActorIn {
                wall,
                alive: true,
                ..ActorIn::default()
            };
            s.run(&a, &input, &hero, 1.0 / 60.0).move_x
        };
        // Без стены и без направления — влево; стена справа — тоже влево; стена слева —
        // вправо, и так дальше, пока не упрётся снова.
        assert!((step(&mut s, 0.0) + 0.3).abs() < 1e-9);
        assert!((step(&mut s, 1.0) + 0.3).abs() < 1e-9);
        assert!((step(&mut s, -1.0) - 0.3).abs() < 1e-9);
        assert!((step(&mut s, 0.0) - 0.3).abs() < 1e-9);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    #[test]
    fn clear_me_writes_nil() {
        let text = r#"(
    format: "reyvec-logic",
    version: 1,
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "clear.me", args: {"name": "go_x"}),
    ],
    wires: [(from: (1, "next"), to: (2, "in"))],
)"#;
        let l = to_luau(&parse(text).unwrap()).unwrap();
        assert!(l.text.contains("    me.go_x = nil\n"), "{}", l.text);
    }

    #[test]
    fn unknown_math_is_an_error() {
        let text = r#"(
    format: "reyvec-logic",
    version: 1,
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "set.me", args: {"name": "x"}),
        (id: 3, kind: "value.math", args: {"op": "%", "a": 1.0, "b": 2.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "value"), to: (2, "value")),
    ],
)"#;
        assert_eq!(errors_of(text), vec!["действие «%» не знаю".to_owned()]);
    }

    #[test]
    fn order_in_file_does_not_change_text() {
        let mut g = parse(TRAP).unwrap();
        let a = to_luau(&g).unwrap().text;
        g.nodes.reverse();
        g.wires.reverse();
        assert_eq!(to_luau(&g).unwrap().text, a);
        // Запись и чтение без потерь.
        assert_eq!(parse(&to_text(&g)).unwrap(), g);
    }

    #[test]
    fn errors_are_listed_together() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    nodes: [
        (id: 1, kind: "handlers.on_touch"),
        (id: 2, kind: "scene.show"),
        (id: 3, kind: "scene.nope"),
        (id: 4, kind: "wait", args: {"секунды": 1.0}),
        (id: 5, kind: "value.const", args: {"value": 1.0}),
        (id: 6, kind: "value.const", args: {"value": 2.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (2, "next"), to: (4, "in")),
        (from: (4, "next"), to: (2, "in")),
        (from: (5, "value"), to: (4, "секунды")),
        (from: (6, "value"), to: (4, "секунды")),
        (from: (1, "next"), to: (4, "секунды")),
    ],
)"#;
        let errs = to_luau(&parse(text).unwrap()).unwrap_err();
        let has = |node: u32, part: &str| {
            errs.iter()
                .any(|e| e.node == Some(node) && e.text.contains(part))
        };
        assert!(has(3, "неизвестный узел"), "{errs:?}");
        assert!(has(2, "нет значения «предмет»"), "{errs:?}");
        assert!(has(4, "два провода"), "{errs:?}");
        assert!(has(4, "нельзя соединять"), "{errs:?}");
        assert!(errs.iter().any(|e| e.text.contains("в круг")), "{errs:?}");
    }

    #[test]
    fn every_catalog_function_has_a_node() {
        for table in TABLES {
            for c in catalog::section(table).unwrap().caps {
                if c.kind == Kind::Function && !not_node(table, c.name) {
                    let kind = if table.is_empty() {
                        c.name.to_owned()
                    } else {
                        format!("{table}.{}", c.name)
                    };
                    let s = spec(&kind).unwrap_or_else(|| panic!("нет узла {kind}"));
                    assert_eq!(s.pure, c.returns != Ty::Nothing, "{kind}");
                }
            }
        }
        for h in catalog::HANDLERS {
            assert!(spec(&format!("handlers.{}", h.name)).unwrap().event);
        }
        assert!(spec("ui.show").is_none(), "экраны — не для предметов");
        for k in kinds() {
            assert!(spec(&k).is_some(), "{k}");
        }
    }

    #[test]
    fn signal_args_and_compare() {
        let text = r#"(
    format: "reyvec-logic", version: 1,
    emits: ["сработала"],
    nodes: [
        (id: 1, kind: "handlers.on_signal"),
        (id: 2, kind: "flow.if"),
        (id: 3, kind: "value.compare", args: {"op": "=="}),
        (id: 4, kind: "value.const", args: {"value": "Pressed"}),
        (id: 5, kind: "scene.signal", args: {"предмет": "дверь", "имя": "сработала"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (1, "name"), to: (3, "a")),
        (from: (4, "value"), to: (3, "b")),
        (from: (3, "value"), to: (2, "condition")),
        (from: (2, "then"), to: (5, "in")),
    ],
)"#;
        let g = parse(text).unwrap();
        let l = to_luau(&g).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(l.text.contains("emits { \"сработала\" }"), "{}", l.text);
        assert!(l.text.contains("function on_signal(me, name, from)"));
        assert!(
            l.text.contains("if (name == \"Pressed\") then"),
            "{}",
            l.text
        );
    }

    /// Имена точек узлов-функций и событий — часть формата `.rlogic`: переименуете
    /// в каталоге — сломаются чужие файлы. Если поменяли нарочно, поднимите `version` и
    /// добавьте переименование в `parse`, потом обновите `graph_pins.txt` (текст из
    /// сообщения теста).
    #[test]
    fn pin_names_are_frozen() {
        let mut lines = Vec::new();
        let mut kinds: Vec<String> = catalog::HANDLERS
            .iter()
            .map(|h| format!("handlers.{}", h.name))
            .collect();
        for table in TABLES {
            for c in catalog::section(table).unwrap().caps {
                if c.kind == Kind::Function && !not_node(table, c.name) {
                    kinds.push(if table.is_empty() {
                        c.name.to_owned()
                    } else {
                        format!("{table}.{}", c.name)
                    });
                }
            }
        }
        kinds.sort();
        for kind in kinds {
            let s = spec(&kind).unwrap();
            let pins = |list: &[Pin]| {
                list.iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            lines.push(format!("{kind}: ({}) -> ({})", pins(&s.ins), pins(&s.outs)));
        }
        let now = lines.join("\n") + "\n";
        let frozen = include_str!("graph_pins.txt");
        // Добавлять новые узлы можно; старые строки должны остаться как были.
        for old in frozen.lines() {
            assert!(
                now.lines().any(|l| l == old),
                "точки узла поменялись: «{old}». Сейчас:\n{now}"
            );
        }
    }

    fn errors_of(text: &str) -> Vec<String> {
        let g = parse(text).unwrap();
        match to_luau(&g) {
            Ok(l) => panic!("ждали ошибку, вышло:\n{}", l.text),
            Err(e) => e.into_iter().map(|e| e.text).collect(),
        }
    }

    #[test]
    fn hero_param_kind_numbers_and_stray_args_are_errors() {
        let e = errors_of(
            r#"(format: "reyvec-logic", version: 1,
    params: [(name: "d", kind: "secunds", default: 1.0, title: "Д")],
    nodes: [
        (id: 1, kind: "handlers.on_signal"),
        (id: 2, kind: "set.me", args: {"name": "x"}),
        (id: 3, kind: "value.hero", args: {"name": "hp"}),
        (id: 4, kind: "wait", args: {"секунды": inf, "сукунды": 1.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "value"), to: (2, "value")),
        (from: (2, "next"), to: (4, "in")),
    ],
)"#,
        );
        let has = |part: &str| e.iter().any(|t| t.contains(part));
        assert!(has("нет героя"), "{e:?}");
        assert!(has("«secunds» не знаю"), "{e:?}");
        assert!(has("не NaN"), "{e:?}");
        assert!(has("нет точки «сукунды»"), "{e:?}");
    }

    #[test]
    fn control_chars_are_escaped() {
        let t = literal(&ArgValue::Text("a\rb\u{1}\"".into()));
        assert_eq!(t, "\"a\\u{d}b\\u{1}\\\"\"");
    }
}
