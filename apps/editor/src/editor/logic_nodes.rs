//! Узлы «Логики» (ЛВ.2): поведение из файла `.rlogic`, собранное на общем холсте
//! (`node_canvas`). Граф — видимая форма Luau: движок переводит его в текст
//! (`reyvec_script::graph::to_luau`), этот же текст показывает «Как код».
//!
//! Узлы — из каталога движка (`graph::kinds`, `graph::spec`): события, функции `scene`,
//! `input`, `story`, `quest`, `npc`, `wait` и свои (`Если`, поля `me`, сравнения).
//! Новый узел — правый щелчок по пустому месту (поиск) или провод, брошенный в пустоту:
//! тогда в списке только узлы, к которым этот провод подходит, и провод сразу
//! подключается. Значение точки без провода пишется прямо в карточке.

use std::collections::{BTreeMap, BTreeSet};

use egui::emath::TSTransform;
use egui::{Color32, Frame, Pos2, Rect, RichText, Ui, pos2, vec2};
use egui_snarl::ui::{AnyPins, NodeLayout, SnarlPin, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use reyvec_script::catalog::Ty;
use reyvec_script::graph::{
    self, ArgValue, Graph, GraphError, GraphParam, Luau, NodeSpec, PinKind as GPin,
};

use super::logic_arrange::{self, GAP_X, LANE, arranged};
use super::node_canvas::{self, Base, Look, PinKind, View};
use super::theme::*;

/// Куда встают в файле значения, свёрнутые в поля: чуть левее и ниже своего узла.
const FOLD_LEFT: f32 = 162.0;
const FOLD_DROP: f32 = 175.0;

/// Текст Luau поведения из файла `path` с текстом `text`: у `.luau` — сам текст, у
/// узлов (`.rlogic`) — перевод графа, как его соберёт движок. Ошибки графа — строками
/// «узел N «Название»: …», как их пишет движок.
pub(crate) fn luau_text(path: &std::path::Path, text: &str) -> Result<String, Vec<String>> {
    if !super::code::is_nodes(path) {
        return Ok(text.to_owned());
    }
    let g = graph::parse(text).map_err(|e| vec![e])?;
    graph::to_luau(&g).map(|l| l.text).map_err(|list| {
        list.into_iter()
            .map(|e| match e.node {
                Some(id) => {
                    let title = g
                        .nodes
                        .iter()
                        .find(|n| n.id == id)
                        .and_then(|n| graph::spec(&n.kind))
                        .map(|s| format!(" «{}»", s.title))
                        .unwrap_or_default();
                    format!("узел {id}{title}: {}", e.text)
                }
                None => e.text,
            })
            .collect()
    })
}

/// Замечания проверки поведения (строка с 1, текст). У узлов строки нет (0), а
/// замечание проверки Luau переносится на узел, из которого строка собрана.
pub(crate) fn remarks_of(path: &std::path::Path, file: &str) -> Vec<(usize, String)> {
    let check = |text: &str| super::luau_check::check(text);
    if !super::code::is_nodes(path) {
        return check(file).into_iter().map(|w| (w.line, w.text)).collect();
    }
    let Ok(g) = graph::parse(file) else {
        return luau_text(path, file)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|e| (0, e))
            .collect();
    };
    match graph::to_luau(&g) {
        Err(_) => luau_text(path, file)
            .err()
            .unwrap_or_default()
            .into_iter()
            .map(|e| (0, e))
            .collect(),
        Ok(l) => check(&l.text)
            .into_iter()
            .map(|w| {
                let node = l.node_of(w.line).map(|id| {
                    let title = g
                        .nodes
                        .iter()
                        .find(|n| n.id == id)
                        .and_then(|n| graph::spec(&n.kind))
                        .map(|s| format!(" «{}»", s.title))
                        .unwrap_or_default();
                    format!("узел {id}{title}: ")
                });
                (0, format!("{}{}", node.unwrap_or_default(), w.text))
            })
            .collect(),
    }
}

/// Новое поведение узлами: одно событие «Когда коснулся».
pub(crate) const STARTER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    nodes: [
        (id: 1, kind: "handlers.on_touch", at: (40, 40)),
    ],
)
"#;

/// Узел на холсте: то, что пишется в файл, и его точки из каталога.
#[derive(Clone, Debug)]
pub(crate) struct LNode {
    pub(crate) id: u32,
    pub(crate) kind: String,
    pub(crate) args: BTreeMap<String, ArgValue>,
    spec: NodeSpec,
    /// Значения, свёрнутые в поля (ЛН.1): имя входа → узел-«пилюля», который в файле
    /// стоит отдельно с одним проводом сюда, а на холсте показан прямо в поле.
    pub(crate) folded: BTreeMap<String, Folded>,
}

/// Узел-значение, свёрнутый в поле входа: в файле он остаётся своим узлом и проводом.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Folded {
    pub(crate) id: u32,
    pub(crate) kind: String,
    pub(crate) args: BTreeMap<String, ArgValue>,
    pub(crate) at: (f32, f32),
}

/// Какие узлы сворачиваются в поле, когда их провод идёт в один вход.
const FOLDABLE: [&str; 5] = [
    "value.param",
    "value.me",
    "value.hero",
    "value.const",
    "value.screen",
];

/// Узел этого вида сворачивается в поле.
fn foldable(kind: &str) -> bool {
    FOLDABLE.contains(&kind)
}

impl LNode {
    fn new(id: u32, kind: &str) -> Option<Self> {
        Some(LNode {
            id,
            kind: kind.to_owned(),
            args: BTreeMap::new(),
            spec: graph::spec(kind)?,
            folded: BTreeMap::new(),
        })
    }

    /// Точки по настройкам (Вт.11): строки «Записать в экран», варианты «Выбора по
    /// значению». `true` — точки поменялись.
    /// Из букв a–d остаются нужные: те, что есть в формуле или шаблоне, в теле своего
    /// узла (`own`), и занятые (`busy` — провод, или значение в поле).
    fn respec(&mut self, own: [bool; 4], busy: &dyn Fn(&str) -> bool) -> bool {
        let node = graph::Node {
            id: self.id,
            kind: self.kind.clone(),
            at: (0.0, 0.0),
            args: self.args.clone(),
        };
        let mut spec = graph::node_spec(&node);
        if let Some(s) = &mut spec
            && self.kind != "fn.start"
            && reyvec_script::graph_more::has_letters(&self.kind)
        {
            let text = match self.kind.as_str() {
                "value.formula" => self.args.get("expr"),
                "value.template" => self.args.get("text"),
                _ => None,
            }
            .map(shown)
            .unwrap_or_default();
            let mut need = own;
            if !self.kind.starts_with("fn.") {
                need = reyvec_script::graph_more::letters_in(&self.kind, &text);
                // Пустая формула показывает один вход: видно, куда вести провод.
                need[0] |= text.trim().is_empty();
            }
            s.ins.retain(|p| {
                let letter = reyvec_script::graph_more::LETTERS
                    .iter()
                    .position(|l| *l == p.name);
                letter.is_none_or(|i| {
                    need[i]
                        || self.args.contains_key(&p.name)
                        || self.folded.contains_key(&p.name)
                        || busy(&p.name)
                })
            });
        }
        match spec {
            Some(s) if s != self.spec => {
                self.spec = s;
                true
            }
            _ => false,
        }
    }

    fn base(&self) -> Base {
        if self.spec.event {
            Base::Event
        } else if matches!(
            self.kind.as_str(),
            "flow.if" | "flow.each" | "flow.repeat" | "flow.switch"
        ) {
            Base::Branch
        } else if self.spec.pure {
            Base::Value
        } else {
            Base::Action
        }
    }
}

/// Цвет узла — цвет его группы в библиотеке: тот же у строки библиотеки и в коде.
fn color(n: &LNode) -> Color32 {
    node_canvas::group_color(super::logic_library::group_of(&n.kind))
}

/// Значок Lucide вида узла.
fn icon(kind: &str) -> &'static str {
    match kind {
        "flow.if" => "git-branch",
        "flow.page" => "book-open",
        "set.me" => "save",
        "clear.me" => "eraser",
        "value.compare" => "equal",
        "value.not" => "circle-slash",
        "value.math" | "value.calc" => "calculator",
        "value.pick" => "split",
        "value.param" => "sliders-horizontal",
        "wait" => "timer",
        "value.formula" => "sigma",
        "value.template" => "text-cursor-input",
        "value.number" => "hash",
        "value.text" => "type",
        "value.screen" => "monitor",
        "set.screen" | "screen.write" => "monitor-up",
        "screen.buttons" => "layout-grid",
        "flow.switch" => "signpost",
        "value.field" | "set.field" => "brackets",
        "flow.each" => "list-ordered",
        "flow.repeat" => "repeat",
        "fn.start" => "puzzle",
        "fn.return" => "corner-down-left",
        "fn.do" | "fn.get" => "box",
        k if k.starts_with("ui.on_") => "mouse-pointer-click",
        k if k.starts_with("list.") => "list",
        k if k.starts_with("ui.") => "app-window",
        k if k.starts_with("game.") => "gamepad",
        k if k.starts_with("handlers.") => "zap",
        k if k.starts_with("value.") => "variable",
        k if k.starts_with("scene.") => "box",
        k if k.starts_with("input.") => "gamepad-2",
        k if k.starts_with("story.") => "book-open",
        k if k.starts_with("quest.") => "flag",
        k if k.starts_with("npc.") => "user-round",
        _ => "play",
    }
}

/// Название узла: из каталога или своё.
fn title(n: &LNode) -> String {
    match n.kind.as_str() {
        // В каталоге движка — слово из кода «me»; на холсте — по-русски.
        "set.me" => "Запомнить своё".to_owned(),
        "clear.me" => "Забыть своё".to_owned(),
        "value.me" => "Своё поле".to_owned(),
        _ => n.spec.title.clone(),
    }
}

/// Как вид узла выглядит в библиотеке: название, значок, цвет группы. `None` — такого
/// вида нет.
pub(crate) fn kind_look(kind: &str) -> Option<(String, &'static str, Color32)> {
    let n = LNode::new(0, kind)?;
    Some((title(&n), icon(kind), color(&n)))
}

/// Пояснение к виду узла: из каталога или своё у узлов графа.
pub(crate) fn about(kind: &str) -> String {
    let own = match kind {
        "flow.if" => "Если условие верно — дальше по «да», иначе по «нет»",
        "flow.page" => {
            "Перейти на страницу правил: со следующего события у предмета работают \
                        правила этой страницы (как состояния: «спит», «гонится»)"
        }
        "set.me" => "Запомнить значение в своём поле предмета (например «занят»)",
        "clear.me" => "Стереть своё поле (nil): например «идти к x» — враг остановится",
        "value.me" => "Прочитать своё поле предмета: место, скорость, что запомнили",
        "value.hero" => "Поле героя: где он, его скорость, здоровье",
        "value.param" => "Настройка поведения: её видно и меняют у предмета в уровне",
        "value.const" => "Число, текст или «да/нет»",
        "value.compare" => "Сравнить два значения: больше, равно, «и», «или»",
        "value.not" => "Наоборот: «да» становится «нет»",
        "value.math" => {
            "Посчитать два числа: + − × ÷, меньшее или большее. Деление на 0 даёт бесконечность — делите на то, что не бывает нулём"
        }
        "value.pick" => "Одно из двух значений: если условие верно — первое, иначе второе",
        "value.formula" => {
            "Посчитать по формуле: a * 2 + b, max(a, 0). Буквы a, b, c, d — входы узла"
        }
        "value.template" => "Текст по шаблону: «{a} из {b}» — вместо {a} встаёт вход a",
        "value.calc" => {
            "Посчитать выражение из текста: «2+3×4» → 14. Знаки + − × ÷ и скобки; ошибка или деление на ноль — текст «Ошибка» или свой"
        }
        "value.number" => "Текст в число: «12» → 12, не число → 0",
        "value.text" => "Число или да/нет в текст",
        "value.screen" => "Прочитать данные экрана: то, что экран показывает через \\(screen.имя)",
        "set.screen" => "Записать данные экрана: экран сразу покажет новое (screen.имя = …)",
        "value.field" => "Поле записи: у строки списка {label = \"7\"} поле label",
        "set.field" => "Поменять поле записи",
        "list.new" => "Пустой список",
        "list.split" => {
            "Список из текста: «7 8 9 +» → четыре элемента (по пробелам или своему разделителю)"
        }
        "list.get" => "Элемент списка по номеру (с 1); нет такого — пусто",
        "list.count" => "Сколько элементов в списке",
        "list.add" => "Тот же список и ещё один элемент в конце (сам список не меняется)",
        "list.remove" => "Тот же список без элемента с этим номером",
        "list.replace" => "Тот же список, где элемент с этим номером заменён",
        "list.find" => "Номер элемента в списке (с 1); нет — 0",
        "flow.each" => "Для каждого элемента списка — ветка «каждый раз», потом дальше",
        "flow.repeat" => "Повторить ветку «каждый раз» N раз, потом дальше",
        "ui.on_pick" => {
            "Нажали кнопку, которая повторяется по списку экрана (for k in screen.keys): сразу значение и текст этой кнопки, искать её в списке не нужно"
        }
        "screen.write" => {
            "Записать в экран сразу несколько данных: строка на каждое имя (shown, acc…). Строки — через пробел в «строки»"
        }
        "screen.buttons" => {
            "Список кнопок для экрана: у каждой кнопки значение (его получает логика) и вид — текст или значок. Строка «значение | текст | значок», или одной строкой «7 8 9 +»"
        }
        "flow.switch" => {
            "Выбор по значению: строка — вариант, слова в ней — значения, при которых он выбран. Не подошёл ни один — «иначе»"
        }
        k if k.starts_with("ui.on_") => {
            "Событие экрана: имя — экран (для открылся/закрылся), .id блока или клавиша"
        }
        _ => "",
    };
    if !own.is_empty() {
        return own.to_owned();
    }
    graph::cap_of(kind).map_or_else(String::new, |c| c.about.to_owned())
}

/// Название поля или настройки по-русски: заголовок настройки, поле из каталога
/// (`x` → «место X») или само имя.
fn field_title(kind: &str, name: &str, params: &[GraphParam]) -> String {
    let caps = match kind {
        "value.param" => {
            return params
                .iter()
                .find(|p| p.name == name && !p.title.is_empty())
                .map_or_else(|| name.to_owned(), |p| p.title.clone());
        }
        "value.me" | "set.me" | "clear.me" => reyvec_script::catalog::ME,
        "value.hero" => reyvec_script::catalog::HERO,
        _ => return name.to_owned(),
    };
    caps.iter()
        .find(|c| c.name == name)
        .map_or_else(|| name.to_owned(), |c| c.title.to_owned())
}

/// Подпись свёрнутого значения в поле: «Задержка», «место X», «да».
fn folded_label(f: &Folded, params: &[GraphParam]) -> String {
    if f.kind == "value.const" {
        return f.args.get("value").map(shown).unwrap_or_default();
    }
    let name = f.args.get("name").map(shown).unwrap_or_default();
    field_title(&f.kind, &name, params)
}

/// Цвет свёрнутого значения: настройка, своё поле, поле героя, число.
fn folded_color(kind: &str) -> Color32 {
    match kind {
        "value.param" => node_canvas::GREEN,
        "value.me" => node_canvas::BLUE,
        "value.hero" => node_canvas::ORANGE,
        "value.screen" => node_canvas::PURPLE,
        _ => TEXT,
    }
}

/// Вид точки на холсте по виду значения.
fn pin_kind(p: GPin) -> PinKind {
    match p {
        GPin::Flow => PinKind::Flow,
        GPin::Value(Ty::Bool) => PinKind::Bool,
        GPin::Value(Ty::Number | Ty::Seconds) => PinKind::Number,
        GPin::Value(Ty::Text) => PinKind::Text,
        GPin::Value(Ty::Thing | Ty::Table | Ty::List) => PinKind::Thing,
        GPin::Value(_) => PinKind::Any,
    }
}

/// Можно ли соединить выход вида `a` со входом вида `b`.
pub(crate) fn fits(a: GPin, b: GPin) -> bool {
    match (a, b) {
        (GPin::Flow, GPin::Flow) => true,
        (GPin::Flow, _) | (_, GPin::Flow) => false,
        (GPin::Value(a), GPin::Value(b)) => {
            let loose = |t| matches!(t, Ty::Value | Ty::Func);
            let num = |t| matches!(t, Ty::Number | Ty::Seconds);
            let name = |t| matches!(t, Ty::Thing | Ty::Text | Ty::Table);
            a == b || loose(a) || loose(b) || (num(a) && num(b)) || (name(a) && name(b))
        }
    }
}

/// Текст значения для поля карточки.
fn shown(v: &ArgValue) -> String {
    match v {
        ArgValue::Flag(b) => if *b { "да" } else { "нет" }.to_owned(),
        ArgValue::Number(n) => format!("{n}"),
        ArgValue::Text(t) => t.clone(),
    }
}

/// Набранное в поле — в значение нужного вида. Пусто — значения нет.
fn typed(text: &str, ty: Ty) -> Option<ArgValue> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let number = t
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite());
    Some(match ty {
        Ty::Number | Ty::Seconds => ArgValue::Number(number?),
        Ty::Bool => ArgValue::Flag(matches!(t, "да" | "true" | "1")),
        Ty::Text | Ty::Thing => ArgValue::Text(text.to_owned()),
        _ => match (t, number) {
            ("да" | "true", _) => ArgValue::Flag(true),
            ("нет" | "false", _) => ArgValue::Flag(false),
            (_, Some(n)) => ArgValue::Number(n),
            _ => ArgValue::Text(text.to_owned()),
        },
    })
}

/// Что граф знает о своём экране (Вт.11): файл `.rui`, где он стоит в `script(…)`,
/// экраны, блоки с именем, данные, которые экран читает, и списки `for`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ScreenSight {
    pub(crate) file: String,
    pub(crate) screens: Vec<String>,
    /// Блоки с `.id`: имя и стоит ли он в строке списка `for`.
    pub(crate) blocks: Vec<(String, bool)>,
    /// Данные `screen.*`, которые экран читает (верхние имена, без `screen.`).
    pub(crate) reads: Vec<String>,
    /// Списки, по которым идут `for … in screen.x` (без `screen.`).
    pub(crate) lists: Vec<String>,
}

impl ScreenSight {
    /// Экран, у которого граф `script` стоит в `script(…)`: ищется по `.rui` проекта.
    pub(crate) fn find(project: &std::path::Path, script: &std::path::Path) -> Option<Self> {
        let rel = script
            .strip_prefix(project)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let needle = format!("script(\"{rel}\")");
        fn walk(dir: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "target" || name == "dist" {
                    continue;
                }
                if p.is_dir() {
                    if depth < 6 {
                        walk(&p, depth + 1, out);
                    }
                } else if p.extension().is_some_and(|e| e == "rui") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(project, 0, &mut files);
        files.sort();
        files.into_iter().find_map(|f| {
            let text = std::fs::read_to_string(&f).ok()?;
            if !text.contains(&needle) {
                return None;
            }
            let name = f
                .strip_prefix(project)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            Self::of(&name, &text)
        })
    }

    /// Из текста `.rui`: факты экрана и списки `for`.
    pub(crate) fn of(file: &str, rui: &str) -> Option<Self> {
        let ui = reyvec_ui::UiScreen::parse(rui).ok()?;
        let mut lists: Vec<String> = Vec::new();
        for l in rui.lines() {
            let t = l.trim_start();
            if let Some(rest) = t.strip_prefix("for ")
                && let Some((_, after)) = rest.split_once(" in screen.")
            {
                let name: String = after
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
                    .collect();
                if !name.is_empty() && !lists.contains(&name) {
                    lists.push(name);
                }
            }
        }
        let f = ui.facts();
        let mut reads: Vec<String> = Vec::new();
        for r in &f.reads {
            let Some(rest) = r.strip_prefix("screen.") else {
                continue;
            };
            let top = rest.split('.').next().unwrap_or(rest).to_owned();
            if !reads.contains(&top) {
                reads.push(top);
            }
        }
        let mut blocks: Vec<(String, bool)> = Vec::new();
        for e in &f.elements {
            if !blocks.iter().any(|(id, _)| *id == e.id) {
                blocks.push((e.id.clone(), e.in_row));
            }
        }
        Some(Self {
            file: file.to_owned(),
            screens: f.screens,
            blocks,
            reads,
            lists,
        })
    }
}

/// Граф поведения в редакторе.
pub(crate) struct NodeGraph {
    pub(crate) snarl: Snarl<LNode>,
    params: Vec<GraphParam>,
    emits: Vec<String>,
    frames: Vec<graph::FrameBox>,
    next_id: u32,
    pub(crate) view: View,
    /// Перевод в Luau по последнему виду графа: текст или ошибки.
    pub(crate) luau: Result<Luau, Vec<GraphError>>,
    look: Look,
    /// Где на экране в прошлом кадре стояли карточки (номер узла → прямоугольник) и
    /// строки точек (узел, выход?, номер → середина по высоте): для проверок мышью.
    pub(crate) rects: BTreeMap<u32, Rect>,
    rows: BTreeMap<(u32, bool, usize), f32>,
    /// Ошибки из идущей игры по узлам (ЛВ.3): движок пишет «файл, узел N «…»: текст».
    game: BTreeMap<u32, String>,
    /// Предметы уровня для полей «предмет» (имена и «#метки»): с уровня, где поведение
    /// стоит. Пусто — поле пишется рукой.
    things: Vec<String>,
    /// Платформы уровня по имени (Ил.8в): точки пути и паузы — картинка в узлах
    /// «Поехать» и «Встать».
    rides: BTreeMap<String, Ride>,
    /// Нажали «Записать» в узле: путь какого предмета писать мышью.
    pub(crate) record: Option<String>,
    /// Где на экране холст в прошлом кадре: середина — куда встаёт узел без выделения.
    area: Rect,
    /// Последний поставленный из библиотеки узел: следующий двойной щелчок ставит узел
    /// за ним, если ничего не выделено — так цепочку собирают щелчками подряд.
    last_added: Option<NodeId>,
    /// Где нажали левую кнопку на холсте и было ли это над узлом: щелчок по узлу
    /// выделяет его, протяжка по пустому месту — рамка выделения (Роман 2026-12-09).
    press: Option<(Pos2, Option<NodeId>)>,
    /// Выделенные узлы. Своё, а не холста snarl: тот выделяет только с Shift.
    chosen: Vec<NodeId>,
    /// Экран, к которому привязан граф (Вт.11): имена для полей узлов экрана.
    sight: Option<ScreenSight>,
    /// Имена своих узлов прошлого кадра (номер «Свой узел» → имя): переименовали —
    /// вызовы переименовываются следом (Вт.9).
    own_names: BTreeMap<u32, String>,
    /// Почему не вышло «Сделать узлом»: строка в полосе над холстом.
    own_note: Option<String>,
    /// Бегущий сигнал (Ил.3): номер узла → когда вспыхнуть (время `egui`, секунды).
    lit: BTreeMap<u32, f64>,
    /// Последние значения по проводам (Ил.3б): (узел, вход) → значение и когда пришло.
    wire_vals: BTreeMap<(u32, String), (String, f64)>,
    /// Узлы, у которых открыты и лишние точки (Ил.2б): «+ ещё» в подвале.
    more_open: BTreeSet<u32>,
    /// Входы с проводом (номер узла, номер входа) — считаются перед кадром холста.
    wired_in: BTreeSet<(u32, usize)>,
    /// Время текущего кадра `egui`, секунды: от него гаснут вспышки.
    now: f64,
}

/// Узел и текст из ошибки движка `…имя_файла, узел N «Название»: текст`.
pub(crate) fn game_error_node(file: &str, error: &str) -> Option<(u32, String)> {
    let key = format!("{file}, узел ");
    // Имя целиком: «mytrap.rlogic» — не «trap.rlogic».
    let at = error.match_indices(&key).map(|(i, _)| i).find(|&i| {
        error[..i]
            .chars()
            .next_back()
            .is_none_or(|c| matches!(c, '/' | '\\' | ' '))
    })?;
    let rest = &error[at + file.len() + ", узел ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let id = digits.parse().ok()?;
    let text = rest.split_once(": ").map_or(rest, |(_, t)| t);
    Some((id, text.to_owned()))
}

impl NodeGraph {
    /// Граф из текста файла.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let g = graph::parse(text)?;
        let mut snarl = Snarl::new();
        let mut ids = BTreeMap::new();
        let mut unknown = Vec::new();
        // Значения с одним проводом — в поле того, кто их берёт.
        let mut outs: BTreeMap<u32, usize> = BTreeMap::new();
        for w in &g.wires {
            *outs.entry(w.from.0).or_default() += 1;
        }
        let mut into: BTreeMap<u32, Vec<(String, Folded)>> = BTreeMap::new();
        let mut gone = std::collections::BTreeSet::new();
        for n in &g.nodes {
            if !foldable(&n.kind) || outs.get(&n.id) != Some(&1) {
                continue;
            }
            let Some(w) = g.wires.iter().find(|w| w.from.0 == n.id) else {
                continue;
            };
            let target = g.nodes.iter().find(|t| t.id == w.to.0);
            let fits_in = target
                .and_then(|t| graph::spec(&t.kind))
                .is_some_and(|s| s.ins.iter().any(|p| p.name == w.to.1));
            if !fits_in || w.from.1 != "value" {
                continue;
            }
            gone.insert(n.id);
            into.entry(w.to.0).or_default().push((
                w.to.1.clone(),
                Folded {
                    id: n.id,
                    kind: n.kind.clone(),
                    args: n.args.clone(),
                    at: n.at,
                },
            ));
        }
        for n in &g.nodes {
            if gone.contains(&n.id) {
                continue;
            }
            match LNode::new(n.id, &n.kind) {
                Some(mut node) => {
                    node.args = n.args.clone();
                    node.folded = into.remove(&n.id).unwrap_or_default().into_iter().collect();
                    // Здесь — со всеми буквами: лишние уберёт `respec_nodes`, когда
                    // провода уже стоят.
                    node.respec([true; 4], &|_| true);
                    let id = snarl.insert_node(pos2(n.at.0, n.at.1), node);
                    ids.insert(n.id, id);
                }
                None => unknown.push(n.kind.clone()),
            }
        }
        if !unknown.is_empty() {
            return Err(format!("неизвестные узлы: {}", unknown.join(", ")));
        }
        for w in &g.wires {
            let (Some(&a), Some(&b)) = (ids.get(&w.from.0), ids.get(&w.to.0)) else {
                continue;
            };
            let out = snarl[a].spec.outs.iter().position(|p| p.name == w.from.1);
            let inp = snarl[b].spec.ins.iter().position(|p| p.name == w.to.1);
            if let (Some(o), Some(i)) = (out, inp) {
                snarl.connect(
                    OutPinId { node: a, output: o },
                    InPinId { node: b, input: i },
                );
            }
        }
        let next_id = g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let mut me = NodeGraph {
            snarl,
            params: g.params,
            emits: g.emits,
            frames: g.frames,
            next_id,
            view: View::default(),
            luau: Err(Vec::new()),
            look: Look::default(),
            rects: BTreeMap::new(),
            rows: BTreeMap::new(),
            game: BTreeMap::new(),
            things: Vec::new(),
            rides: BTreeMap::new(),
            record: None,
            area: Rect::NOTHING,
            last_added: None,
            press: None,
            chosen: Vec::new(),
            sight: None,
            own_names: BTreeMap::new(),
            own_note: None,
            lit: BTreeMap::new(),
            more_open: BTreeSet::new(),
            wire_vals: BTreeMap::new(),
            wired_in: BTreeSet::new(),
            now: 0.0,
        };
        me.own_names = me.own_starts();
        me.respec_nodes();
        me.retranslate();
        Ok(me)
    }

    /// Граф в виде файла: узлы по номеру, провода по именам точек.
    pub(crate) fn graph(&self) -> Graph {
        self.graph_with(true)
    }

    /// Граф, каким его видно на холсте: без значений, свёрнутых в поля.
    pub(crate) fn visible_graph(&self) -> Graph {
        self.graph_with(false)
    }

    fn graph_with(&self, folded: bool) -> Graph {
        let mut nodes: Vec<graph::Node> = self
            .snarl
            .nodes_pos_ids()
            .map(|(_, at, n)| graph::Node {
                id: n.id,
                kind: n.kind.clone(),
                at: (at.x.round(), at.y.round()),
                args: n.args.clone(),
            })
            .collect();
        let mut wires: Vec<graph::Wire> = Vec::new();
        for n in self.snarl.nodes().filter(|_| folded) {
            for (pin, f) in &n.folded {
                nodes.push(graph::Node {
                    id: f.id,
                    kind: f.kind.clone(),
                    at: (f.at.0.round(), f.at.1.round()),
                    args: f.args.clone(),
                });
                wires.push(graph::Wire {
                    from: (f.id, "value".to_owned()),
                    to: (n.id, pin.clone()),
                });
            }
        }
        nodes.sort_by_key(|n| n.id);
        wires.extend(self.snarl.wires().filter_map(|(o, i)| {
            let a = self.snarl.get_node(o.node)?;
            let b = self.snarl.get_node(i.node)?;
            Some(graph::Wire {
                from: (a.id, a.spec.outs.get(o.output)?.name.clone()),
                to: (b.id, b.spec.ins.get(i.input)?.name.clone()),
            })
        }));
        wires.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
        Graph {
            format: graph::FORMAT.to_owned(),
            version: graph::VERSION,
            params: self.params.clone(),
            emits: self.emits.clone(),
            nodes,
            wires,
            frames: self.frames.clone(),
        }
    }

    /// Текст файла.
    pub(crate) fn text(&self) -> String {
        graph::to_text(&self.graph())
    }

    fn retranslate(&mut self) {
        self.luau = graph::to_luau(&self.graph());
    }

    /// Ошибки у узла с номером `id`: перевода графа и из идущей игры.
    #[cfg(test)]
    fn errors_of(&self, id: u32) -> Vec<String> {
        self.errors_in(&[id])
    }

    /// Ошибки узла вместе со свёрнутыми в его поля значениями.
    fn errors_of_node(&self, n: &LNode) -> Vec<String> {
        let mut ids = vec![n.id];
        ids.extend(n.folded.values().map(|f| f.id));
        self.errors_in(&ids)
    }

    fn errors_in(&self, ids: &[u32]) -> Vec<String> {
        let mut out: Vec<String> = match &self.luau {
            Err(list) => list
                .iter()
                .filter(|e| e.node.is_some_and(|n| ids.contains(&n)))
                .map(|e| e.text.clone())
                .collect(),
            Ok(_) => Vec::new(),
        };
        for id in ids {
            if let Some(e) = self.game.get(id) {
                out.push(format!("в игре: {e}"));
            }
        }
        out
    }

    /// Ошибки скриптов из идущей игры; про файл `file` — на свои узлы.
    /// Узел с номером `id` (сам, не свёрнутый в поле).
    pub(crate) fn node(&self, id: u32) -> Option<&LNode> {
        self.snarl.nodes().find(|n| n.id == id)
    }

    fn card_exact(&self, id: u32) -> Option<NodeId> {
        self.snarl
            .node_ids()
            .find(|(_, n)| n.id == id)
            .map(|(i, _)| i)
    }

    /// Поля узла `id` в строку (правила, Ил.6): входы значений без провода и настройки;
    /// свёрнутое в поле значение — подписью. `true` — значение поменяли.
    pub(crate) fn fields_inline(&mut self, ui: &mut Ui, id: u32) -> bool {
        let Some(at) = self.card_exact(id) else {
            return false;
        };
        let things = self.things.clone();
        let params = self.params.clone();
        let node = &mut self.snarl[at];
        let mut changed = false;
        let ins: Vec<graph::Pin> = node.spec.ins.clone();
        for p in ins.iter().filter(|p| p.kind != GPin::Flow) {
            let GPin::Value(ty) = p.kind else { continue };
            let label = graph::pin_title(&node.kind, &p.name);
            if let Some(f) = node.folded.get(&p.name) {
                ui.label(RichText::new(folded_label(f, &params)).color(folded_color(&f.kind)));
                continue;
            }
            if ins.iter().filter(|p| p.kind != GPin::Flow).count() > 1 {
                ui.label(RichText::new(label).small().color(TEXT_DIM));
            }
            changed |= Viewer::arg_field_with(ui, node, &p.name, ty, &things, "…");
        }
        for key in node.spec.settings.clone() {
            ui.label(
                RichText::new(setting_label(&node.kind, key))
                    .small()
                    .color(TEXT_DIM),
            );
            changed |= Viewer::arg_field(ui, node, key, Ty::Text);
        }
        changed
    }

    /// Добавить узел `kind` в цепочку сразу за узлом `after` (правила, Ил.6): провод
    /// выполнения `after` → новый → тот, что был за `after`. Номер нового узла.
    pub(crate) fn append_after(&mut self, after: u32, kind: &str) -> Option<u32> {
        let prev = self.card_exact(after)?;
        let out = self.flow_out_used(prev)?;
        let old_next: Vec<InPinId> = self
            .snarl
            .out_pin(OutPinId {
                node: prev,
                output: out,
            })
            .remotes
            .clone();
        let at = self.snarl.get_node_info(prev)?.pos + egui::vec2(260.0, 0.0);
        let place = self.free_place(kind, at);
        let new = self.add(kind, place)?;
        let input = self.snarl[new]
            .spec
            .ins
            .iter()
            .position(|p| p.kind == GPin::Flow)?;
        self.connect(
            OutPinId {
                node: prev,
                output: out,
            },
            InPinId { node: new, input },
        );
        if let (Some(&next), Some(o)) = (
            old_next.first(),
            self.snarl[new]
                .spec
                .outs
                .iter()
                .position(|p| p.kind == GPin::Flow),
        ) {
            self.connect(
                OutPinId {
                    node: new,
                    output: o,
                },
                next,
            );
        }
        Some(self.snarl[new].id)
    }

    /// Убрать узел `id` из цепочки (правила, Ил.6): тот, что был до него, соединяется с
    /// тем, что был после.
    /// Выход выполнения, по которому идёт цепочка: занятый проводом (у «Если» с веткой
    /// «нет» — он), иначе первый.
    fn flow_out_used(&self, at: NodeId) -> Option<usize> {
        let flows: Vec<usize> = self.snarl[at]
            .spec
            .outs
            .iter()
            .enumerate()
            .filter(|(_, p)| p.kind == GPin::Flow)
            .map(|(i, _)| i)
            .collect();
        flows
            .iter()
            .copied()
            .find(|&output| {
                !self
                    .snarl
                    .out_pin(OutPinId { node: at, output })
                    .remotes
                    .is_empty()
            })
            .or(flows.first().copied())
    }

    pub(crate) fn remove_step(&mut self, id: u32) -> bool {
        let Some(at) = self.card_exact(id) else {
            return false;
        };
        let flow_in = self.snarl[at]
            .spec
            .ins
            .iter()
            .position(|p| p.kind == GPin::Flow);
        let flow_out = self.flow_out_used(at);
        let before: Vec<OutPinId> = flow_in
            .map(|input| self.snarl.in_pin(InPinId { node: at, input }).remotes)
            .unwrap_or_default();
        let after: Vec<InPinId> = flow_out
            .map(|output| self.snarl.out_pin(OutPinId { node: at, output }).remotes)
            .unwrap_or_default();
        // Свёрнутые в поля значения уходят вместе с узлом: они его часть.
        self.remove_nodes(&[at]);
        if let (Some(&b), Some(&a)) = (before.first(), after.first()) {
            self.connect(b, a);
        }
        true
    }

    /// Новое правило (Ил.6): событие `kind` под всеми узлами холста.
    pub(crate) fn add_event(&mut self, kind: &str) -> Option<u32> {
        let (left, bottom) = self
            .snarl
            .nodes_pos_ids()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, b), (_, p, _)| {
                (l.min(p.x), b.max(p.y))
            });
        let at = if left.is_finite() {
            egui::pos2(left, bottom + 220.0)
        } else {
            egui::pos2(40.0, 60.0)
        };
        let new = self.add(kind, at)?;
        Some(self.snarl[new].id)
    }

    /// Страница события `id` (Ил.7): `None` — события всех страниц.
    pub(crate) fn page_of(&self, id: u32) -> Option<u32> {
        match self.node(id)?.args.get("page") {
            Some(ArgValue::Number(p)) if *p >= 1.0 => Some(*p as u32),
            _ => None,
        }
    }

    /// Поставить событию `id` страницу (`None` — всех страниц).
    pub(crate) fn set_page(&mut self, id: u32, page: Option<u32>) -> bool {
        let Some(at) = self.card_exact(id) else {
            return false;
        };
        let args = &mut self.snarl[at].args;
        match page {
            Some(p) => {
                args.insert("page".into(), ArgValue::Number(f64::from(p)));
            }
            None => {
                args.remove("page");
            }
        }
        true
    }

    /// Граф поменяли не на холсте (правила): пересобрать Luau и точки.
    pub(crate) fn touch(&mut self) {
        self.respec_nodes();
        self.retranslate();
    }

    /// Узлы сработали (Ил.3), по порядку: вспыхивают друг за другом, сигнал «бежит».
    pub(crate) fn light(&mut self, nodes: &[u32], now: f64) {
        for (k, n) in nodes.iter().enumerate() {
            self.lit.insert(*n, node_canvas::lit_at(now, k));
        }
    }

    /// Значение пришло по проводу во вход `pin` узла `node` (Ил.3б): плашка у входа.
    pub(crate) fn wire_value(&mut self, node: u32, pin: &str, value: &str, now: f64) {
        self.wire_vals
            .insert((node, pin.to_owned()), (value.to_owned(), now));
    }

    /// Значение у входа и насколько оно свежее (1 — только что, к 0 — давно).
    fn wire_shown(&self, node: u32, pin: &str) -> Option<(&str, f32)> {
        let (v, at) = self.wire_vals.get(&(node, pin.to_owned()))?;
        let age = (self.now - at).max(0.0) as f32;
        Some((
            v.as_str(),
            (1.0 - age / node_canvas::LIT_SECS as f32).clamp(0.0, 1.0),
        ))
    }

    /// Насколько светится узел сейчас (Ил.3).
    fn lit_amount(&self, node: u32) -> f32 {
        node_canvas::lit_amount(self.lit.get(&node).copied(), self.now)
    }

    pub(crate) fn set_game_errors(&mut self, file: &str, errors: &[String]) {
        self.game = errors
            .iter()
            .filter_map(|e| game_error_node(file, e))
            .collect();
    }

    /// Ошибки графа без узла (настройки поведения).
    pub(crate) fn general_errors(&self) -> Vec<String> {
        match &self.luau {
            Err(list) => list
                .iter()
                .filter(|e| e.node.is_none())
                .map(|e| e.text.clone())
                .collect(),
            Ok(_) => Vec::new(),
        }
    }

    /// Ошибки графа для консоли: узел (если есть) и текст с названием узла.
    pub(crate) fn remarks(&self) -> Vec<(Option<u32>, String)> {
        let Err(list) = &self.luau else {
            return Vec::new();
        };
        list.iter()
            .map(|e| {
                let title = e.node.and_then(|id| self.title_of(id));
                let text = match title {
                    Some(t) => format!("Узел «{t}»: {}", e.text),
                    None => e.text.clone(),
                };
                (e.node, text)
            })
            .collect()
    }

    /// Карточка, на которой стоит узел `id` (сам он или свёрнутое в её поле значение).
    fn card_of(&self, id: u32) -> Option<NodeId> {
        self.snarl
            .node_ids()
            .find(|(_, n)| n.id == id || n.folded.values().any(|f| f.id == id))
            .map(|(i, _)| i)
    }

    fn title_of(&self, id: u32) -> Option<String> {
        let n = &self.snarl[self.card_of(id)?];
        Some(kind_look(&n.kind).map_or_else(|| n.kind.clone(), |l| l.0))
    }

    /// Показать узел `id` посреди холста и выделить его (щелчок в консоли).
    pub(crate) fn show_node(&mut self, id: u32) -> bool {
        let Some(card) = self.card_of(id) else {
            return false;
        };
        let at = match self.rects.get(&self.snarl[card].id) {
            Some(r) => r.center(),
            None => match self.snarl.get_node_info(card) {
                Some(info) => info.pos + egui::vec2(120.0, 40.0),
                None => return false,
            },
        };
        self.view.focus(at);
        self.chosen = vec![card];
        true
    }

    /// Сколько всего ошибок графа.
    pub(crate) fn error_count(&self) -> usize {
        self.luau.as_ref().err().map_or(0, Vec::len)
    }

    /// Предметы уровня для полей «предмет».
    /// Экран графа (Вт.11): имена для полей узлов экрана. Узел «Нажали кнопку из
    /// списка» без списка берёт единственный список экрана.
    pub(crate) fn set_sight(&mut self, sight: Option<ScreenSight>) {
        if let Some(s) = &sight
            && let [one] = s.lists.as_slice()
        {
            for n in self.snarl.nodes_mut() {
                if n.kind == "ui.on_pick" && !n.args.contains_key("list") {
                    n.args.insert("list".into(), ArgValue::Text(one.clone()));
                }
            }
        }
        self.sight = sight;
    }

    pub(crate) fn set_things(&mut self, things: Vec<String>) {
        self.things = things;
    }

    pub(crate) fn set_rides(&mut self, rides: BTreeMap<String, Ride>) {
        self.rides = rides;
    }

    /// Платформа, на которую смотрит узел «Поехать» или «Встать».
    fn ride_of(&self, n: &LNode) -> Option<(String, Option<&Ride>)> {
        if !matches!(n.kind.as_str(), "scene.go" | "scene.halt") {
            return None;
        }
        let name = match n.args.get("платформа") {
            Some(ArgValue::Text(t)) if !t.is_empty() => t.clone(),
            _ => return Some((String::new(), None)),
        };
        let ride = self.rides.get(&name);
        Some((name, ride))
    }

    /// Имена своих полей, которые граф уже пишет или читает, и поля из каталога.
    fn me_names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut add = |kind: &str, args: &BTreeMap<String, ArgValue>| {
            if matches!(kind, "set.me" | "clear.me" | "value.me")
                && let Some(ArgValue::Text(t)) = args.get("name")
                && !t.is_empty()
                && !out.contains(t)
            {
                out.push(t.clone());
            }
        };
        for n in self.snarl.nodes() {
            add(&n.kind, &n.args);
            for f in n.folded.values() {
                add(&f.kind, &f.args);
            }
        }
        out.sort();
        out
    }

    /// Добавить узел `kind` в точку холста `at`; вернуть его.
    pub(crate) fn add(&mut self, kind: &str, at: Pos2) -> Option<NodeId> {
        let node = LNode::new(self.next_id, kind)?;
        self.next_id += 1;
        let id = self.snarl.insert_node(at, node);
        self.retranslate();
        Some(id)
    }

    /// Соединить с проверкой вида: в вход значения и из выхода выполнения — один провод.
    pub(crate) fn connect(&mut self, from: OutPinId, to: InPinId) -> bool {
        let (Some(a), Some(b)) = (
            self.snarl
                .get_node(from.node)
                .and_then(|n| n.spec.outs.get(from.output)),
            self.snarl
                .get_node(to.node)
                .and_then(|n| n.spec.ins.get(to.input)),
        ) else {
            return false;
        };
        if from.node == to.node || !fits(a.kind, b.kind) {
            return false;
        }
        let pin = b.name.clone();
        if a.kind == GPin::Flow {
            self.snarl.drop_outputs(from);
        } else {
            self.snarl.drop_inputs(to);
        }
        if !self.snarl.connect(from, to) {
            return false;
        }
        self.snarl[to.node].folded.remove(&pin);
        self.fold(from.node);
        true
    }

    /// Свернуть узел-значение в поле, если его единственный провод идёт в один вход.
    fn fold(&mut self, node: NodeId) {
        let Some(n) = self.snarl.get_node(node) else {
            return;
        };
        if !foldable(&n.kind) {
            return;
        }
        let wires: Vec<_> = self
            .snarl
            .wires()
            .filter(|(o, _)| o.node == node)
            .map(|(_, i)| i)
            .collect();
        let [to] = wires[..] else {
            return;
        };
        let Some(pin) = self.snarl[to.node]
            .spec
            .ins
            .get(to.input)
            .map(|p| p.name.clone())
        else {
            return;
        };
        let Some(info) = self.snarl.get_node_info(node) else {
            return;
        };
        let f = Folded {
            id: n.id,
            kind: n.kind.clone(),
            args: n.args.clone(),
            at: (info.pos.x, info.pos.y),
        };
        self.snarl.remove_node(node);
        self.snarl[to.node].folded.insert(pin, f);
    }

    /// Вернуть свёрнутое значение входа `pin` узла `node` отдельным узлом с проводом.
    pub(crate) fn unfold(&mut self, node: NodeId, pin: &str) -> Option<NodeId> {
        let f = self.snarl.get_node_mut(node)?.folded.remove(pin)?;
        let input = self.snarl[node]
            .spec
            .ins
            .iter()
            .position(|p| p.name == pin)?;
        let mut v = LNode::new(f.id, &f.kind)?;
        v.args = f.args;
        let id = self.snarl.insert_node(pos2(f.at.0, f.at.1), v);
        self.snarl.connect(
            OutPinId {
                node: id,
                output: 0,
            },
            InPinId { node, input },
        );
        Some(id)
    }

    /// Свернуть в вход `pin` узла `node` новое значение вида `kind` с настройками `args`.
    pub(crate) fn fold_new(
        &mut self,
        node: NodeId,
        pin: &str,
        kind: &str,
        args: BTreeMap<String, ArgValue>,
    ) {
        let Some(info) = self.snarl.get_node_info(node) else {
            return;
        };
        let at = (info.pos.x - FOLD_LEFT, info.pos.y + FOLD_DROP);
        let f = Folded {
            id: self.next_id,
            kind: kind.to_owned(),
            args,
            at,
        };
        self.next_id += 1;
        if let Some(input) = self.snarl[node].spec.ins.iter().position(|p| p.name == pin) {
            self.snarl.drop_inputs(InPinId { node, input });
        }
        let n = &mut self.snarl[node];
        n.args.remove(pin);
        n.folded.insert(pin.to_owned(), f);
    }

    #[cfg(test)]
    /// Где на экране точка узла `id`: выход (`out`) или вход номер `i` (холст
    /// рисует узлы в своих координатах, `View` переводит их на экран).
    pub(crate) fn pin_at(&self, id: u32, out: bool, i: usize) -> Option<Pos2> {
        let r = self.rects.get(&id)?;
        let y = *self.rows.get(&(id, out, i))?;
        self.view
            .to_screen(pos2(if out { r.right() } else { r.left() }, y))
    }

    /// «Разложить»: все узлы по ходу (ЛВ.4).
    pub(crate) fn arrange(&mut self) {
        // Свёрнутые значения места на холсте не занимают; в файле они встают под узлом.
        let g = self.visible_graph();
        let sizes = self.sizes(&g);
        let places = arranged(&g, &|id| sizes[&id]);
        let framed: Vec<Vec<NodeId>> = (0..self.frames.len())
            .map(|i| self.inside_frame(i))
            .collect();
        let ids: Vec<(NodeId, u32)> = self.snarl.node_ids().map(|(i, n)| (i, n.id)).collect();
        for (i, id) in ids {
            if let (Some(info), Some(&(x, y))) = (self.snarl.get_node_info_mut(i), places.get(&id))
            {
                info.pos = pos2(x, y);
                for f in info.value.folded.values_mut() {
                    f.at = ((x - FOLD_LEFT).round(), (y + FOLD_DROP).round());
                }
                self.rects
                    .insert(id, Rect::from_min_size(pos2(x, y), sizes[&id]));
            }
        }
        // Рамки — заново вокруг своих узлов.
        for (i, nodes) in framed.into_iter().enumerate() {
            if let Some(r) = self.frame_for(&nodes) {
                let f = &mut self.frames[i];
                f.at = (r.min.x.round(), r.min.y.round());
                f.size = (r.width().round(), r.height().round());
            }
        }
        if let Some(all) = self.rects.values().copied().reduce(|a, b| a.union(b)) {
            self.view.fit(all);
        }
    }

    /// Размеры карточек: с холста, а пока он узел не рисовал — прикидка.
    fn sizes(&self, g: &Graph) -> BTreeMap<u32, egui::Vec2> {
        g.nodes
            .iter()
            .map(|n| {
                let wired = |pin: &str| g.wires.iter().any(|w| w.to.0 == n.id && w.to.1 == pin);
                let size = self
                    .rects
                    .get(&n.id)
                    .map_or_else(|| logic_arrange::guess(n, &wired), |r| r.size());
                (n.id, size)
            })
            .collect()
    }

    /// Ближайшее к `at` свободное место для нового узла `kind`.
    fn free_place(&self, kind: &str, at: Pos2) -> Pos2 {
        let node = graph::Node {
            id: 0,
            kind: kind.to_owned(),
            at: (0.0, 0.0),
            args: BTreeMap::new(),
        };
        let taken: Vec<Rect> = self.card_rects().map(|(_, r)| r).collect();
        logic_arrange::free_place(at, logic_arrange::guess(&node, &|_| false), &taken)
    }

    /// Карточки на холсте (номера убранных узлов в `rects` остаются).
    fn card_rects(&self) -> impl Iterator<Item = (NodeId, Rect)> + '_ {
        self.snarl
            .node_ids()
            .filter_map(|(i, n)| Some((i, *self.rects.get(&n.id)?)))
    }

    /// Раздвинуть узлы для вставки после `prev`: всё, что связано с ним проводами и стоит
    /// правее `x`, уезжает вправо на `by`. Едут целыми столбцами, поэтому друг на друга
    /// не наезжают.
    fn make_room(&mut self, prev: NodeId, x: f32, by: f32) {
        let wires: Vec<(NodeId, NodeId)> =
            self.snarl.wires().map(|(f, t)| (f.node, t.node)).collect();
        let mut near = vec![prev];
        let mut i = 0;
        while i < near.len() {
            let n = near[i];
            for &(a, b) in &wires {
                let other = if a == n {
                    b
                } else if b == n {
                    a
                } else {
                    continue;
                };
                if !near.contains(&other) {
                    near.push(other);
                }
            }
            i += 1;
        }
        for n in near {
            let id = self.snarl[n].id;
            if let Some(info) = self.snarl.get_node_info_mut(n)
                && info.pos.x >= x
            {
                info.pos.x += by;
                if let Some(r) = self.rects.get_mut(&id) {
                    *r = r.translate(egui::vec2(by, 0.0));
                }
            }
        }
    }

    /// Выровнять узлы `picked`: по левому краю (`Align::Left`) или в строку по верху.
    pub(crate) fn align(&mut self, picked: &[NodeId], how: Align) {
        let pos: Vec<Pos2> = picked
            .iter()
            .filter_map(|&i| self.snarl.get_node_info(i).map(|n| n.pos))
            .collect();
        let (Some(min_x), Some(min_y)) = (
            pos.iter().map(|p| p.x).reduce(f32::min),
            pos.iter().map(|p| p.y).reduce(f32::min),
        ) else {
            return;
        };
        for &i in picked {
            if let Some(n) = self.snarl.get_node_info_mut(i) {
                match how {
                    Align::Left => n.pos.x = min_x,
                    Align::Top => n.pos.y = min_y,
                }
            }
        }
    }

    /// Рамка вокруг узлов `picked` (по прямоугольникам прошлого кадра).
    pub(crate) fn frame_around(&mut self, picked: &[NodeId], title: &str) -> bool {
        let Some(r) = self.frame_for(picked) else {
            return false;
        };
        self.frames.push(graph::FrameBox {
            title: title.to_owned(),
            at: (r.min.x.round(), r.min.y.round()),
            size: (r.width().round(), r.height().round()),
        });
        true
    }

    /// Какой быть рамке вокруг узлов `picked`.
    fn frame_for(&self, picked: &[NodeId]) -> Option<Rect> {
        let r = picked
            .iter()
            .filter_map(|&i| self.rects.get(&self.snarl.get_node(i)?.id))
            .copied()
            .reduce(|a, b| a.union(b))?;
        Some(
            r.expand2(egui::vec2(FRAME_PAD, FRAME_PAD))
                .with_min_y(r.min.y - FRAME_HEAD - FRAME_PAD),
        )
    }

    /// Узлы, которые стоят в рамке `i`.
    fn inside_frame(&self, i: usize) -> Vec<NodeId> {
        let r = self.frame_rect(i);
        self.snarl
            .nodes_pos_ids()
            .filter(|(_, p, _)| r.contains(*p))
            .map(|(id, _, _)| id)
            .collect()
    }

    /// Прямоугольник рамки `i` на холсте.
    fn frame_rect(&self, i: usize) -> Rect {
        let f = &self.frames[i];
        Rect::from_min_size(pos2(f.at.0, f.at.1), egui::vec2(f.size.0, f.size.1))
    }

    /// Сдвинуть рамку `i` вместе с узлами внутри неё.
    pub(crate) fn move_frame(&mut self, i: usize, by: egui::Vec2) {
        for id in self.inside_frame(i) {
            if let Some(n) = self.snarl.get_node_info_mut(id) {
                n.pos += by;
            }
        }
        let f = &mut self.frames[i];
        f.at.0 += by.x;
        f.at.1 += by.y;
    }

    /// Нарисовать холст. `true` — граф поменяли (текст файла другой).
    /// Сколько последних входов узла лишние (Ил.2б): необязательные, без провода, без
    /// значения. Они идут в конце, поэтому прячутся с хвоста — номера входов не сдвигаются.
    fn extra_inputs(&self, n: &LNode) -> usize {
        n.spec
            .ins
            .iter()
            .enumerate()
            .rev()
            .take_while(|(i, p)| {
                // Буквы формулы и шаблона видны всегда: их требует сам текст.
                let letter = reyvec_script::graph_more::has_letters(&n.kind)
                    && reyvec_script::graph_more::LETTERS.contains(&p.name.as_str());
                p.optional
                    && !letter
                    && matches!(p.kind, GPin::Value(_))
                    && !n.args.contains_key(&p.name)
                    && !n.folded.contains_key(&p.name)
                    && !self.wired_in.contains(&(n.id, *i))
            })
            .count()
    }

    /// Сколько входов спрятано сейчас: лишние, если «+ ещё» не открыт.
    fn hidden_inputs(&self, n: &LNode) -> usize {
        if self.more_open.contains(&n.id) {
            0
        } else {
            self.extra_inputs(n)
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui) -> bool {
        let before = self.text();
        let picked = self.picked(ui.ctx());
        Frame::new()
            .fill(PANEL)
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.toolbar(ui, &picked);
            });
        let viewport = ui.available_rect_before_wrap();
        let pass = ui.ctx().cumulative_pass_nr();
        let me_names = self.me_names();
        // Мышь как просил Роман: левая — выделять (щелчок по узлу, рамка по пустому),
        // средняя — двигать холст (это холст snarl умеет сам).
        let real = ui.input(|i| i.modifiers);
        let empty_click = self.mouse_press(ui, viewport, real);
        self.wired_in = self
            .snarl
            .wires()
            .map(|(_, i)| (self.snarl[i.node].id, i.input))
            .collect();
        let mut snarl = std::mem::take(&mut self.snarl);
        self.zoom_keys(ui);
        self.now = ui.input(|i| i.time);
        let now = self.now;
        self.lit.retain(|_, at| *at > now - node_canvas::LIT_SECS);
        if !self.lit.is_empty() {
            ui.ctx().request_repaint();
        }
        let mut v = Viewer {
            g: self,
            viewport,
            pass,
            dirty: false,
            me_names,
            gone: Vec::new(),
        };
        let size = viewport.size();
        if empty_click {
            // Снять и выделение самого холста (оно бывает с Shift).
            ui.ctx()
                .input_mut(|i| i.modifiers = egui::Modifiers::COMMAND);
        }
        let places: Vec<(NodeId, Pos2)> = snarl.nodes_pos_ids().map(|(id, p, _)| (id, p)).collect();
        SnarlWidget::new()
            .id(egui::Id::unique("logic-nodes"))
            .style(node_canvas::style())
            .min_size(size)
            .max_size(size)
            .show(&mut snarl, &mut v, ui);
        if empty_click {
            ui.ctx().input_mut(|i| i.modifiers = real);
        }
        let mut dirty = v.dirty;
        let gone = std::mem::take(&mut v.gone);
        self.snarl = snarl;
        dirty |= self.remove_nodes(&gone);
        dirty |= self.respec_nodes();
        dirty |= self.mouse_after(ui, real, &places);
        dirty |= self.delete_key(ui);
        self.signal_dots(ui, viewport);
        self.minimap(ui, viewport);
        self.area = viewport;
        dirty |= self.take_drop(ui);
        self.frames_ui(ui);
        self.follow_own_names();
        let changed = dirty || self.text() != before;
        if changed {
            self.retranslate();
        }
        changed
    }
}

impl NodeGraph {
    /// Точки, бегущие по проводам «дальше» (Ил.3в): от узла, который сработал, к
    /// следующему, пока тот не вспыхнет. Рисуются поверх холста по прошлым местам узлов.
    fn signal_dots(&self, ui: &Ui, viewport: Rect) {
        let Some(t) = self.view.transform else { return };
        let painter = ui.painter().with_clip_rect(viewport);
        let mut running = false;
        for (out, inp) in self.snarl.wires() {
            let (a, b) = (&self.snarl[out.node], &self.snarl[inp.node]);
            if !matches!(
                a.spec.outs.get(out.output).map(|p| &p.kind),
                Some(GPin::Flow)
            ) {
                continue;
            }
            let (Some(la), Some(lb)) = (self.lit.get(&a.id), self.lit.get(&b.id)) else {
                continue;
            };
            let Some(k) = node_canvas::dot_along(*la, *lb, self.now) else {
                continue;
            };
            let (Some(ra), Some(rb)) = (self.rects.get(&a.id), self.rects.get(&b.id)) else {
                continue;
            };
            let ya = self.rows.get(&(a.id, true, out.output)).copied();
            let yb = self.rows.get(&(b.id, false, inp.input)).copied();
            let (Some(ya), Some(yb)) = (ya, yb) else {
                continue;
            };
            let curve = node_canvas::wire_curve(pos2(ra.right(), ya), pos2(rb.left(), yb));
            node_canvas::signal_dot(
                &painter,
                |s| t * node_canvas::curve_at(&curve, s),
                k,
                t.scaling,
            );
            running = true;
        }
        if running {
            ui.ctx().request_repaint();
        }
    }

    /// Узлы, у которых точки зависят от настроек (Вт.11), получают новые точки; провода
    /// переподключаются по именам точек, пропавшие точки теряют свои провода.
    fn respec_nodes(&mut self) -> bool {
        let ids: Vec<NodeId> = self
            .snarl
            .nodes_ids_data()
            .filter(|(_, n)| {
                let k = n.value.kind.as_str();
                matches!(k, "screen.write" | "flow.switch")
                    || reyvec_script::graph_more::has_letters(k)
            })
            .map(|(id, _)| id)
            .collect();
        let mut changed = false;
        for id in ids {
            let old = self.snarl[id].spec.clone();
            let mut probe = self.snarl[id].clone();
            let own = self.letters_of_own(&probe);
            let busy = |pin: &str| {
                old.ins.iter().position(|p| p.name == pin).is_some_and(|i| {
                    self.snarl
                        .wires()
                        .any(|(_, to)| to.node == id && to.input == i)
                })
            };
            if !probe.respec(own, &busy) {
                continue;
            }
            // Провода узла по именам точек: (выход?, своя точка, другой конец).
            let mut wires: Vec<(bool, String, OutPinId, InPinId)> = Vec::new();
            for (from, to) in self.snarl.wires() {
                if to.node == id {
                    if let Some(p) = old.ins.get(to.input) {
                        wires.push((false, p.name.clone(), from, to));
                    }
                } else if from.node == id
                    && let Some(p) = old.outs.get(from.output)
                {
                    wires.push((true, p.name.clone(), from, to));
                }
            }
            for (_, _, from, to) in &wires {
                self.snarl.disconnect(*from, *to);
            }
            self.snarl[id] = probe;
            let new = self.snarl[id].spec.clone();
            for (out, name, from, to) in wires {
                if out {
                    if let Some(o) = new.outs.iter().position(|p| p.name == name) {
                        self.snarl.connect(
                            OutPinId {
                                node: id,
                                output: o,
                            },
                            to,
                        );
                    }
                } else if let Some(i) = new.ins.iter().position(|p| p.name == name) {
                    self.snarl.connect(from, InPinId { node: id, input: i });
                }
            }
            changed = true;
        }
        changed
    }

    /// Граф — скрипт экрана: в нём есть события экрана.
    fn is_screen(&self) -> bool {
        self.snarl.nodes().any(|n| n.kind.starts_with("ui.on_"))
    }

    /// Имена данных экрана: что экран читает и что граф пишет.
    fn screen_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .sight
            .as_ref()
            .map(|s| s.reads.to_vec())
            .unwrap_or_default();
        for n in self.snarl.nodes().filter(|n| n.kind == "screen.write") {
            let rows = n.args.get("rows").map(shown).unwrap_or_default();
            out.extend(reyvec_script::graph_more::rows_of(&rows));
        }
        out.sort();
        out.dedup();
        out
    }

    /// Какие буквы берёт тело своего узла, который зовёт `call`. Имя не выбрано — никаких.
    fn letters_of_own(&self, call: &LNode) -> [bool; 4] {
        let mut out = [false; 4];
        if !matches!(call.kind.as_str(), "fn.do" | "fn.get") {
            return out;
        }
        let name = call.args.get("name").map(shown).unwrap_or_default();
        for (from, _) in self.snarl.wires() {
            let n = &self.snarl[from.node];
            if n.kind != "fn.start" || n.args.get("name").map(shown).unwrap_or_default() != name {
                continue;
            }
            if let Some(i) = n.spec.outs.get(from.output).and_then(|p| {
                reyvec_script::graph_more::LETTERS
                    .iter()
                    .position(|l| *l == p.name)
            }) {
                out[i] = true;
            }
        }
        out
    }

    /// Свои узлы графа: номер «Свой узел» → имя.
    fn own_starts(&self) -> BTreeMap<u32, String> {
        self.snarl
            .nodes()
            .filter(|n| n.kind == "fn.start")
            .map(|n| (n.id, n.args.get("name").map(shown).unwrap_or_default()))
            .collect()
    }

    /// Имена своих узлов для списка у вызова.
    pub(crate) fn own_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .own_starts()
            .into_values()
            .filter(|n| !n.is_empty())
            .collect();
        v.sort();
        v
    }

    /// «Свой узел» переименовали — вызовы со старым именем берут новое.
    fn follow_own_names(&mut self) {
        let now = self.own_starts();
        for (id, new) in &now {
            let Some(old) = self.own_names.get(id) else {
                continue;
            };
            if old == new || old.is_empty() {
                continue;
            }
            for n in self.snarl.nodes_mut() {
                if matches!(n.kind.as_str(), "fn.do" | "fn.get")
                    && n.args.get("name").map(shown).as_deref() == Some(old.as_str())
                {
                    n.args
                        .insert("name".to_owned(), ArgValue::Text(new.clone()));
                }
            }
        }
        self.own_names = now;
    }

    /// «Сделать узлом» (Вт.9): выделенные узлы — в тело нового своего узла, на их
    /// месте вызов. Граф собирается заново из файла, вид холста остаётся.
    pub(crate) fn make_own(&mut self, picked: &[NodeId]) -> Result<(), String> {
        let mut ids = Vec::new();
        for &p in picked {
            let Some(n) = self.snarl.get_node(p) else {
                continue;
            };
            ids.push(n.id);
            ids.extend(n.folded.values().map(|f| f.id));
        }
        let mut g = self.graph();
        let taken = self.own_names();
        let name = (1..)
            .map(|i| format!("Свой узел {i}"))
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        reyvec_script::graph_more::make_own(&mut g, &ids, &name)?;
        let mut fresh = NodeGraph::parse(&graph::to_text(&g))?;
        fresh.view = self.view;
        fresh.things = std::mem::take(&mut self.things);
        fresh.rides = std::mem::take(&mut self.rides);
        fresh.game = std::mem::take(&mut self.game);
        fresh.area = self.area;
        *self = fresh;
        Ok(())
    }

    /// Узел, брошенный из библиотеки на холст, встаёт под мышью. `true` — поставили.
    fn take_drop(&mut self, ui: &Ui) -> bool {
        let Some(at) = ui.input(|i| {
            i.pointer
                .any_released()
                .then(|| i.pointer.interact_pos())
                .flatten()
        }) else {
            return false;
        };
        if !self.area.contains(at) {
            return false;
        }
        let Some(drag) =
            egui::DragAndDrop::take_payload::<super::logic_library::NodeDrag>(ui.ctx())
        else {
            return false;
        };
        let Some(at) = self.view.to_canvas(at) else {
            return false;
        };
        let id = self.add(&drag.0, self.free_place(&drag.0, at));
        self.last_added = id;
        id.is_some()
    }

    /// Единственное событие графа, если из него ещё не идёт ни одного провода: новый
    /// файл начинается с него, первый узел из библиотеки встаёт следом.
    fn lone_event(&self) -> Option<NodeId> {
        let events: Vec<NodeId> = self
            .snarl
            .node_ids()
            .filter(|(_, n)| n.spec.event)
            .map(|(id, _)| id)
            .collect();
        let [one] = events[..] else {
            return None;
        };
        let free = !self.snarl.wires().any(|(o, _)| o.node == one);
        free.then_some(one)
    }

    /// Двойной щелчок в библиотеке: узел `kind` встаёт справа от выделенного (или от
    /// поставленного прошлым щелчком, или от единственного события нового файла) и
    /// подключается проводом хода. Если у того выход
    /// уже занят, новый встаёт в середину: старый провод идёт дальше из нового.
    /// Ничего нет — в середину видимой части. Событие всегда встаёт отдельно, ниже всех.
    pub(crate) fn add_next(&mut self, ctx: &egui::Context, kind: &str) -> Option<NodeId> {
        let spec = graph::spec(kind)?;
        let picked = self.picked(ctx);
        let after = match picked[..] {
            [one] => Some(one),
            [] => self
                .last_added
                .filter(|n| self.snarl.get_node(*n).is_some())
                .or_else(|| self.lone_event()),
            _ => None,
        };
        let at = if spec.event {
            let all = self.card_rects().map(|(_, r)| r).reduce(|a, b| a.union(b));
            match all {
                Some(all) => pos2(all.min.x, all.max.y + LANE),
                // Холст ещё не рисовал узлов, а они есть: ниже самого нижнего.
                None => self
                    .snarl
                    .nodes_pos()
                    .map(|(p, _)| p)
                    .reduce(|a, b| pos2(a.x.min(b.x), a.y.max(b.y)))
                    .map_or_else(
                        || self.view.middle(self.area),
                        |p| pos2(p.x, p.y + 2.0 * FOLD_DROP),
                    ),
            }
        } else if let Some(prev) = after {
            let at = self.snarl.get_node_info(prev)?.pos;
            let wide = self
                .rects
                .get(&self.snarl[prev].id)
                .map_or(200.0, |r| r.width());
            let at = pos2(at.x + wide + GAP_X, at.y);
            // Встаёт в середину цепочки — следующие узлы отъезжают.
            let taken = self.snarl.wires().any(|(f, _)| {
                f.node == prev
                    && self.snarl[prev]
                        .spec
                        .outs
                        .iter()
                        .position(|p| p.kind == GPin::Flow)
                        == Some(f.output)
            });
            let flows = spec.ins.iter().any(|p| p.kind == GPin::Flow);
            if flows && taken && self.free_place(kind, at) != at {
                let node = graph::Node {
                    id: 0,
                    kind: kind.to_owned(),
                    at: (0.0, 0.0),
                    args: BTreeMap::new(),
                };
                let size = logic_arrange::guess(&node, &|_| false);
                // Полшага запаса: столбцы, расставленные рукой, стоят неровно.
                self.make_room(prev, at.x - GAP_X * 0.5, size.x + GAP_X);
            }
            self.free_place(kind, at)
        } else {
            self.free_place(kind, self.view.middle(self.area))
        };
        let new = self.add(kind, at)?;
        self.last_added = Some(new);
        let (Some(prev), false) = (after, spec.event) else {
            return Some(new);
        };
        let flow_in = spec.ins.iter().position(|p| p.kind == GPin::Flow);
        let flow_out = self.snarl[prev]
            .spec
            .outs
            .iter()
            .position(|p| p.kind == GPin::Flow);
        if let (Some(i), Some(o)) = (flow_in, flow_out) {
            let from = OutPinId {
                node: prev,
                output: o,
            };
            let was: Vec<InPinId> = self
                .snarl
                .wires()
                .filter(|(f, _)| *f == from)
                .map(|(_, to)| to)
                .collect();
            self.connect(
                from,
                InPinId {
                    node: new,
                    input: i,
                },
            );
            if let Some(o2) = spec.outs.iter().position(|p| p.kind == GPin::Flow) {
                for to in was {
                    self.connect(
                        OutPinId {
                            node: new,
                            output: o2,
                        },
                        to,
                    );
                }
            }
        }
        self.retranslate();
        Some(new)
    }
}

impl NodeGraph {
    /// Узел под точкой экрана `at` (по карточкам прошлого кадра).
    fn node_at(&self, at: Pos2) -> Option<NodeId> {
        self.snarl.node_ids().find_map(|(id, n)| {
            let r = self.rects.get(&n.id)?;
            let a = self.view.to_screen(r.min)?;
            let b = self.view.to_screen(r.max)?;
            Rect::from_min_max(a, b).contains(at).then_some(id)
        })
    }

    /// До показа холста: где нажали левую кнопку; пока её тянут с пустого места, вид
    /// держится (тянется рамка, а не холст). `true` — щелчок по пустому месту.
    fn mouse_press(&mut self, ui: &Ui, viewport: Rect, real: egui::Modifiers) -> bool {
        let (pressed, down, released, at) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        let Some(at) = at else {
            self.view.hold = false;
            return false;
        };
        if pressed {
            self.press = (viewport.contains(at) && !real.shift).then(|| (at, self.node_at(at)));
        }
        let Some((from, on)) = self.press else {
            self.view.hold = false;
            return false;
        };
        self.view.hold = on.is_none() && (down || released);
        released && on.is_none() && from.distance(at) < 6.0
    }

    /// После показа холста: щелчок по узлу выделяет его (Ctrl — добавить или убрать),
    /// щелчок мимо снимает выделение, рамка выделяет всё, что задела; узел из выделенных
    /// тянет за собой остальные. `true` — узлы сдвинулись.
    fn mouse_after(&mut self, ui: &Ui, real: egui::Modifiers, before: &[(NodeId, Pos2)]) -> bool {
        self.chosen.retain(|n| self.snarl.get_node(*n).is_some());
        let mut moved = false;
        // Утащили выделенный узел — остальные выделенные едут с ним.
        if let Some((dragged, by)) = before.iter().find_map(|(id, was)| {
            let now = self.snarl.get_node_info(*id)?.pos;
            (now != *was).then_some((*id, now - *was))
        }) && self.chosen.contains(&dragged)
        {
            for n in self.chosen.clone() {
                if n != dragged
                    && let Some(info) = self.snarl.get_node_info_mut(n)
                {
                    info.pos += by;
                    moved = true;
                }
            }
        }
        let (released, at) = ui.input(|i| (i.pointer.primary_released(), i.pointer.interact_pos()));
        let (Some((from, on)), Some(at)) = (self.press, at) else {
            return moved;
        };
        let click = from.distance(at) < 6.0;
        if !released {
            if on.is_none() && !click {
                // Рамка выделения поверх холста.
                let r = Rect::from_two_pos(from, at);
                let p = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("logic-nodes-select"),
                ));
                p.rect(
                    r,
                    2.0,
                    SELECT.gamma_multiply(0.12),
                    egui::Stroke::new(1.0, SELECT),
                    egui::StrokeKind::Inside,
                );
            }
            return moved;
        }
        self.press = None;
        self.view.hold = false;
        let add = real.command;
        match (on, click) {
            (Some(n), true) => {
                if add {
                    if let Some(i) = self.chosen.iter().position(|c| *c == n) {
                        self.chosen.remove(i);
                    } else {
                        self.chosen.push(n);
                    }
                } else {
                    self.chosen = vec![n];
                }
            }
            (Some(_), false) => {}
            (None, true) => {
                if !add {
                    self.chosen.clear();
                }
            }
            (None, false) => {
                let r = Rect::from_two_pos(from, at);
                let hit: Vec<NodeId> = self
                    .snarl
                    .node_ids()
                    .filter_map(|(id, n)| {
                        let c = self.rects.get(&n.id)?;
                        let a = self.view.to_screen(c.min)?;
                        let b = self.view.to_screen(c.max)?;
                        r.intersects(Rect::from_min_max(a, b)).then_some(id)
                    })
                    .collect();
                if !add {
                    self.chosen.clear();
                }
                for n in hit {
                    if !self.chosen.contains(&n) {
                        self.chosen.push(n);
                    }
                }
            }
        }
        moved
    }

    /// «-» отдалить холст, «=» (он же «+») приблизить — если не пишут в поле.
    fn zoom_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (out, inn) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Minus),
                i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus),
            )
        });
        if out {
            self.view.zoom(0.8);
        }
        if inn {
            self.view.zoom(1.25);
        }
    }

    /// Delete — убрать выделенные узлы (если не пишут в поле). `true` — убрали.
    fn delete_key(&mut self, ui: &Ui) -> bool {
        let pressed = ui.input(|i| i.key_pressed(egui::Key::Delete));
        if !pressed || ui.ctx().egui_wants_keyboard_input() {
            return false;
        }
        let picked = self.picked(ui.ctx());
        self.remove_nodes(&picked)
    }

    /// Убрать узлы `list` (Delete или крестик в шапке). `true` — что-то убрали.
    fn remove_nodes(&mut self, list: &[NodeId]) -> bool {
        let mut any = false;
        for &n in list {
            if self.snarl.get_node(n).is_some() {
                self.snarl.remove_node(n);
                self.chosen.retain(|c| *c != n);
                any = true;
            }
        }
        if any {
            self.last_added = None;
        }
        any
    }

    /// Мини-карта в правом нижнем углу холста, как у «Сюжета»: все узлы цветами групп и
    /// рамка видимой части; щелчок или протяжка — показать это место.
    fn minimap(&mut self, ui: &Ui, viewport: Rect) {
        const MINI_W: f32 = 200.0;
        const MINI_H: f32 = 130.0;
        let Some(t) = self.view.transform else {
            return;
        };
        if self.rects.is_empty() || viewport.height() < 260.0 || viewport.width() < 420.0 {
            return;
        }
        let shown = t.inverse() * viewport;
        let world = self
            .snarl
            .node_ids()
            .filter_map(|(_, n)| self.rects.get(&n.id))
            .fold(shown, |a, r| a.union(*r))
            .expand(40.0);
        let frame = Rect::from_min_max(
            viewport.max - egui::vec2(MINI_W + GAP_L, MINI_H + GAP_L),
            viewport.max - egui::vec2(GAP_L, GAP_L),
        );
        let inner = frame.shrink(6.0);
        let scale = (inner.width() / world.width()).min(inner.height() / world.height());
        let to_map = |p: Pos2| inner.center() + (p - world.center()) * scale;
        // Своим слоем поверх: холст рисуется в своём слое и закрыл бы карту.
        let area = egui::Area::new(egui::Id::unique("logic-nodes-minimap"))
            .order(egui::Order::Middle)
            .fixed_pos(frame.min)
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |m| {
                let (_, r) = m.allocate_exact_size(frame.size(), egui::Sense::click_and_drag());
                r
            });
        let p = egui::Painter::new(ui.ctx().clone(), area.response.layer_id, frame);
        p.rect(
            frame,
            RADIUS_M,
            BAR,
            egui::Stroke::new(LINE, BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        for (_, n) in self.snarl.node_ids() {
            if let Some(r) = self.rects.get(&n.id) {
                let r = Rect::from_min_max(to_map(r.min), to_map(r.max));
                p.rect_filled(r, 2, color(n).gamma_multiply(0.85));
            }
        }
        let v = Rect::from_min_max(to_map(shown.min), to_map(shown.max)).intersect(inner);
        p.rect(
            v,
            2,
            Color32::from_white_alpha(10),
            egui::Stroke::new(1.5, TEXT_DIM),
            egui::StrokeKind::Inside,
        );
        let r = area
            .inner
            .on_hover_text("Мини-карта: щелчок или протяжка — показать это место");
        if (r.clicked() || r.dragged())
            && let Some(at) = r.interact_pointer_pos()
        {
            self.view
                .focus(world.center() + (at - inner.center()) / scale);
        }
    }
}

/// Как выровнять выделенные узлы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    /// По левому краю (столбцом).
    Left,
    /// По верху (строкой).
    Top,
}

/// Отступ рамки от узлов и высота её шапки.
const FRAME_PAD: f32 = 16.0;
const FRAME_HEAD: f32 = 26.0;

impl NodeGraph {
    /// Выделенные узлы холста.
    pub(crate) fn picked(&self, ctx: &egui::Context) -> Vec<NodeId> {
        let mut out = self.chosen.clone();
        for n in egui_snarl::ui::get_selected_nodes(egui::Id::unique("logic-nodes"), ctx) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
        out.retain(|n| self.snarl.get_node(*n).is_some());
        out
    }

    /// Полоса над холстом: «Разложить», выровнять и рамка для выделенных.
    fn toolbar(&mut self, ui: &mut Ui, picked: &[NodeId]) {
        ui.horizontal(|ui| {
                            if ui
                                .button("Разложить")
                                .on_hover_text("Расставить все узлы по ходу: слева направо, у каждого события своя полоса")
                                .clicked()
                            {
                                self.arrange();
                            }
                            let some = picked.len() > 1;
                            if ui
                                .add_enabled(some, egui::Button::new("Столбцом"))
                                .on_hover_text("Выделенные узлы — по левому краю (выделить: рамка левой кнопкой по пустому месту)")
                                .clicked()
                            {
                                self.align(picked, Align::Left);
                            }
                            if ui
                                .add_enabled(some, egui::Button::new("Строкой"))
                                .on_hover_text("Выделенные узлы — по верху")
                                .clicked()
                            {
                                self.align(picked, Align::Top);
                            }
                            if ui
                                .add_enabled(!picked.is_empty(), egui::Button::new("Рамка"))
                                .on_hover_text("Рамка с названием вокруг выделенных узлов; её шапку можно тянуть вместе с узлами")
                                .clicked()
                            {
                                self.frame_around(picked, "Группа");
                            }
                            if ui
                                .add_enabled(!picked.is_empty(), egui::Button::new("Сделать узлом"))
                                .on_hover_text("Выделенные узлы станут одним своим узлом: тело уходит вниз под «Свой узел», на их месте — вызов. Провода, что входили снаружи, — его входы a–d")
                                .clicked()
                            {
                                self.own_note = self.make_own(picked).err();
                            }
                            if let Some(note) = &self.own_note {
                                ui.label(RichText::new(note).small().color(BAD));
                            }
        });
    }

    /// Шапки рамок поверх холста: тянуть (вместе с узлами внутри), двойной щелчок —
    /// переименовать, правый щелчок — убрать рамку.
    fn frames_ui(&mut self, ui: &mut Ui) {
        let Some(t) = self.view.transform else { return };
        let mut remove = None;
        for i in 0..self.frames.len() {
            let r = self.frame_rect(i);
            let head = Rect::from_min_size(r.min, egui::vec2(r.width(), FRAME_HEAD));
            let screen = Rect::from_min_max(t * head.min, t * head.max);
            let id = egui::Id::unique(("logic-frame", i));
            let resp = ui.interact(screen, id, egui::Sense::click_and_drag());
            if resp.dragged() {
                self.move_frame(i, resp.drag_delta() / t.scaling);
            }
            let edit_id = id.with("edit");
            let editing = ui.data(|d| d.get_temp::<bool>(edit_id)).unwrap_or(false);
            if resp.double_clicked() {
                ui.data_mut(|d| d.insert_temp(edit_id, true));
            }
            if editing {
                let mut title = self.frames[i].title.clone();
                let r = ui.put(
                    screen.shrink2(egui::vec2(6.0, 2.0)),
                    crate::editor::widgets::line(&mut title),
                );
                r.request_focus();
                self.frames[i].title = title;
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<bool>(edit_id));
                }
            }
            super::menu::show(&resp, |m| {
                if m.item("pencil", "Переименовать рамку")
                    .hint("Или двойной щелчок по шапке")
                    .clicked()
                {
                    m.ui().data_mut(|d| d.insert_temp(edit_id, true));
                }
                m.separator();
                if m.item("trash", "Убрать рамку")
                    .hint("Узлы внутри остаются на холсте")
                    .danger()
                    .clicked()
                {
                    remove = Some(i);
                }
            });
            let _ = resp.on_hover_text("Тянуть — вместе с узлами; двойной щелчок — название");
        }
        if let Some(i) = remove {
            self.frames.remove(i);
        }
    }
}

/// Холст рисуется, пока граф (`g.snarl`) вынут: `Viewer` видит остальное.
struct Viewer<'a> {
    g: &'a mut NodeGraph,
    viewport: Rect,
    pass: u64,
    dirty: bool,
    /// Свои поля, которые граф уже пишет или читает: для выбора в поле.
    me_names: Vec<String>,
    /// Узлы, убранные крестиком в шапке: удаляются после показа холста.
    gone: Vec<NodeId>,
}

/// Что выбрали в меню поля значения.
enum FieldPick {
    /// Свернуть в поле значение вида `kind` с именем `name`.
    Fold(&'static str, String),
    /// Убрать свёрнутое значение: поле снова пустое.
    Clear,
    /// Показать свёрнутое значение отдельным узлом с проводом.
    Unfold,
    /// «Сделать ручкой» (Ил.9б): новая настройка поведения с нынешним значением поля,
    /// свёрнутая в это поле; у предмета и детали её видно в инспекторе.
    Knob(&'static str),
}

/// Путь платформы для картинки в узле (Ил.8в).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ride {
    pub(crate) points: Vec<(f64, f64)>,
    pub(crate) stops: Vec<f64>,
}

/// Картинка пути в узле: линия по точкам, начало и конец, кольца пауз.
fn ride_picture(ui: &mut Ui, ride: &Ride) {
    let (rect, _) = ui.allocate_exact_size(vec2(200.0, 64.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 6.0, Color32::from_black_alpha(90));
    if ride.points.len() < 2 {
        return;
    }
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(x, y) in &ride.points {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    let inner = rect.shrink(10.0);
    let span = (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-6);
    let k = f64::from(inner.width().min(inner.height() * 3.0)) / span;
    let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let to = |(x, y): (f64, f64)| {
        inner.center() + vec2(((x - mid.0) * k) as f32, (-(y - mid.1) * k) as f32)
    };
    let pts: Vec<Pos2> = ride.points.iter().map(|&q| to(q)).collect();
    p.add(egui::Shape::line(
        pts.clone(),
        egui::Stroke::new(2.5, ACCENT),
    ));
    for (i, &at) in pts.iter().enumerate() {
        let pause = ride.stops.get(i).copied().unwrap_or(0.0);
        if pause > 0.0 {
            p.circle_stroke(at, 6.0, egui::Stroke::new(2.0, GOOD));
            p.circle_filled(at, 2.5, GOOD);
        }
    }
    p.circle_filled(pts[0], 3.5, TEXT);
    p.circle_filled(pts[pts.len() - 1], 3.5, TEXT);
}

/// Имя для Luau из русского: «секунды» — `sekundy` (в Luau имена только латиницей).
fn latin(s: &str) -> String {
    const RU: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
    const EN: [&str; 33] = [
        "a", "b", "v", "g", "d", "e", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r",
        "s", "t", "u", "f", "h", "ts", "ch", "sh", "sch", "", "y", "", "e", "yu", "ya",
    ];
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if let Some(i) = RU.chars().position(|r| r == c) {
            out.push_str(EN[i]);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_owned()
}

/// Вид настройки поведения для поля этого типа; `None` — ручкой не сделать.
fn knob_kind(ty: Ty) -> Option<&'static str> {
    match ty {
        Ty::Seconds => Some("seconds"),
        Ty::Number => Some("number"),
        Ty::Bool => Some("flag"),
        Ty::Text => Some("text"),
        Ty::Thing => Some("thing"),
        _ => None,
    }
}

impl NodeGraph {
    /// Новая настройка поведения из поля `pin` узла `at` (Ил.9б): имя по полю, без
    /// повторов, значение по умолчанию — что сейчас в поле; поле берёт её.
    fn make_knob(&mut self, at: NodeId, pin: &str, kind: &'static str) {
        let node = &self.snarl[at];
        let base = latin(pin);
        let base = if base.is_empty() || base.starts_with(|c: char| c.is_ascii_digit()) {
            format!("knob_{base}")
        } else {
            base
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.params.iter().any(|p| p.name == name) {
            name = format!("{base}{n}");
            n += 1;
        }
        let default = node.args.get(pin).cloned().unwrap_or(match kind {
            "seconds" | "number" => ArgValue::Number(0.0),
            "flag" => ArgValue::Flag(false),
            _ => ArgValue::Text(String::new()),
        });
        let title = graph::pin_title(&node.kind, pin).to_owned();
        self.params.push(GraphParam {
            name: name.clone(),
            kind: kind.to_owned(),
            default,
            title,
        });
        self.snarl[at].args.remove(pin);
        let args = BTreeMap::from([("name".to_owned(), ArgValue::Text(name))]);
        self.fold_new(at, pin, "value.param", args);
    }
}

impl Viewer<'_> {
    /// Поле значения точки без провода.
    fn arg_field(ui: &mut Ui, node: &mut LNode, name: &str, ty: Ty) -> bool {
        Self::arg_field_with(ui, node, name, ty, &[], "…")
    }

    /// Поле значения; у «предмета» — список предметов уровня `things`, если он есть.
    fn arg_field_with(
        ui: &mut Ui,
        node: &mut LNode,
        name: &str,
        ty: Ty,
        things: &[String],
        empty: &str,
    ) -> bool {
        let id = ui.scope_id().with(("arg", node.id, name));
        let now = node.args.get(name).map(shown).unwrap_or_default();
        // «Да/нет» — переключатель (Ил.2б): щелчок вместо набора слова. У входа любого
        // значения — тоже, когда в нём уже «да» или «нет»; правый щелчок стирает, и
        // вход снова ждёт число или текст.
        let flag = matches!(node.args.get(name), Some(ArgValue::Flag(_)));
        if ty == Ty::Bool || (ty == Ty::Value && flag) {
            let on = matches!(node.args.get(name), Some(ArgValue::Flag(true)));
            let set = node.args.contains_key(name);
            let r = node_canvas::switch(ui, on, set, name)
                .on_hover_text("Щелчок — да или нет. Правый щелчок — стереть");
            if r.clicked() {
                node.args.insert(name.to_owned(), ArgValue::Flag(!on));
                return true;
            }
            if r.secondary_clicked() {
                return node.args.remove(name).is_some();
            }
            return false;
        }
        if ty == Ty::Thing && !things.is_empty() {
            let mut pick = now.clone();
            crate::editor::widgets::combo(("thing", node.id, name))
                .width(130.0)
                .height(320.0)
                .selected_text(if pick.is_empty() {
                    "выбрать…"
                } else {
                    &pick
                })
                .show_ui(ui, |ui| {
                    for t in things {
                        ui.selectable_value(&mut pick, t.clone(), t);
                    }
                });
            return set_text(node, name, &pick, &now);
        }
        let mut text = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| now.clone());
        // Поле по длине текста: пустое и короткое не растягивает карточку.
        let letters = if text.is_empty() { empty } else { &text };
        let width = (letters.chars().count() as f32 * 8.5 + 24.0).clamp(36.0, 190.0);
        let r = ui.add(
            crate::editor::widgets::line(&mut text)
                .desired_width(width)
                .hint_text(empty),
        );
        let mut changed = false;
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(id, text.clone()));
            match typed(&text, ty) {
                Some(v) => {
                    changed = node.args.get(name) != Some(&v);
                    node.args.insert(name.to_owned(), v);
                }
                None => changed = node.args.remove(name).is_some(),
            }
        }
        if !r.has_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
        }
        changed
    }
}

/// Значение без входов: вся карточка — одна строка с названием, настройкой и выходом.
fn one_line(n: &LNode) -> bool {
    n.base() == Base::Value && n.spec.ins.is_empty()
}

impl Viewer<'_> {
    /// Название значения и его настройка рядом.
    fn value_line(&mut self, ui: &mut Ui, n: &mut LNode) {
        let params = self.g.params.clone();
        let own = self.g.own_names();
        let sight = self.g.sight.clone();
        let mut dirty = false;
        // Строка выхода кладётся справа налево: название — последним, чтобы стояло слева.
        let name = RichText::new(title(n)).size(13.0).color(TEXT);
        let back = ui.layout().prefer_right_to_left();
        ui.horizontal(|ui| {
            if !back {
                ui.label(name.clone());
            }
            for key in n.spec.settings.clone() {
                dirty |= setting(ui, n, key, &params, &own, sight.as_ref(), false);
            }
            if back {
                ui.label(name);
            }
        });
        self.dirty |= dirty;
    }

    /// Свёрнутое значение в поле: цветная плашка «Задержка»; щелчок — меню.
    fn folded_chip(
        ui: &mut Ui,
        node: u32,
        pin: &str,
        f: &Folded,
        params: &[GraphParam],
    ) -> Option<FieldPick> {
        let text = folded_label(f, params);
        let hint = match f.kind.as_str() {
            "value.param" => "настройка поведения",
            "value.me" => "своё поле",
            "value.hero" => "поле героя",
            "value.screen" => "данные экрана",
            _ => "значение",
        };
        let mut pick = None;
        let r = ui
            .menu_button(
                crate::editor::widgets::with_arrow(
                    ui,
                    RichText::new(text.as_str()).color(folded_color(&f.kind)),
                ),
                |ui| {
                    if ui.button("Убрать").clicked() {
                        pick = Some(FieldPick::Clear);
                    }
                    if ui.button("Отдельным узлом").clicked() {
                        pick = Some(FieldPick::Unfold);
                    }
                },
            )
            .response;
        r.on_hover_text(hint).widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{pin}: {text} ({node})"))
        });
        pick
    }

    /// Меню «▾» у пустого поля: взять настройку поведения, своё поле или поле героя.
    fn source_menu(&self, ui: &mut Ui, node: u32, pin: &str, ty: Ty) -> Option<FieldPick> {
        let mut pick = None;
        ui.spacing_mut().button_padding.x = 3.0;
        let r = ui
            .menu_button(
                crate::editor::widgets::arrow(ui, "Откуда взять значение"),
                |ui| {
                    // У скрипта экрана нет ни предмета, ни героя: только данные экрана.
                    if self.g.is_screen() {
                        let names = self.g.screen_names();
                        if names.is_empty() {
                            ui.label(RichText::new("экран ничего не читает").color(TEXT_DIM));
                        }
                        for n in names {
                            if ui.button(&n).clicked() {
                                pick = Some(FieldPick::Fold("value.screen", n));
                            }
                        }
                        return;
                    }
                    if let Some(kind) = knob_kind(ty)
                        && ui
                            .button("Сделать ручкой")
                            .on_hover_text(
                                "Новая настройка поведения с этим значением: её меняют у \
                                 предмета в инспекторе, у каждой копии детали своя",
                            )
                            .clicked()
                    {
                        pick = Some(FieldPick::Knob(kind));
                    }
                    ui.menu_button("Настройка поведения", |ui| {
                        if self.g.params.is_empty() {
                            ui.label(RichText::new("у поведения нет настроек").color(TEXT_DIM));
                        }
                        for p in &self.g.params {
                            let t = field_title("value.param", &p.name, &self.g.params);
                            if ui.button(t).clicked() {
                                pick = Some(FieldPick::Fold("value.param", p.name.clone()));
                            }
                        }
                    });
                    ui.menu_button("Своё поле", |ui| {
                        let mut names: Vec<String> = self.me_names.clone();
                        for c in reyvec_script::catalog::ME {
                            if !names.iter().any(|n| n == c.name) {
                                names.push(c.name.to_owned());
                            }
                        }
                        for n in names {
                            let t = field_title("value.me", &n, &[]);
                            if ui.button(t).clicked() {
                                pick = Some(FieldPick::Fold("value.me", n));
                            }
                        }
                    });
                    ui.menu_button("Поле героя", |ui| {
                        for c in reyvec_script::catalog::HERO {
                            if ui.button(c.title).clicked() {
                                pick = Some(FieldPick::Fold("value.hero", c.name.to_owned()));
                            }
                        }
                    });
                },
            )
            .response;
        r.on_hover_text(if self.g.is_screen() {
            "взять данные экрана"
        } else {
            "взять настройку, своё поле или поле героя"
        })
        .widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{pin}: откуда ({node})"))
        });
        pick
    }
}

impl SnarlViewer<LNode> for Viewer<'_> {
    fn title(&mut self, n: &LNode) -> String {
        title(n)
    }

    fn current_transform(&mut self, t: &mut TSTransform, _: &mut Snarl<LNode>) {
        self.g.view.apply(t, self.viewport, self.pass);
    }

    fn node_frame(
        &mut self,
        f: Frame,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<LNode>,
    ) -> Frame {
        let n = &snarl[node];
        let mark = (!self.g.errors_of_node(n).is_empty()).then_some(BAD);
        self.g.look.node_frame(f, n.base(), mark)
    }

    fn header_frame(
        &mut self,
        f: Frame,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<LNode>,
    ) -> Frame {
        let base = snarl[node].base();
        let frame = self.g.look.header_frame(f, base, color(&snarl[node]));
        if one_line(&snarl[node]) {
            return frame.inner_margin(0).outer_margin(0);
        }
        frame
    }

    fn node_layout(
        &mut self,
        default: NodeLayout,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<LNode>,
    ) -> NodeLayout {
        snarl[node].base().layout(default)
    }

    fn show_header(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) {
        let base = snarl[node].base();
        if base.has_header() {
            let n = &snarl[node];
            let closed = ui
                .vertical(|ui| {
                    let closed =
                        node_canvas::header_closable(ui, icon(&n.kind), &title(n), color(n));
                    if let Some(sub) = subtitle(n) {
                        node_canvas::header_subtitle(ui, &sub);
                    }
                    closed
                })
                .inner;
            if closed {
                self.gone.push(node);
            }
            return;
        }
        // Без входов название встаёт в строку выхода ([`Self::value_line`]).
        if !one_line(&snarl[node]) {
            self.value_line(ui, &mut snarl[node]);
        }
    }

    fn inputs(&mut self, n: &LNode) -> usize {
        n.spec.ins.len() - self.g.hidden_inputs(n)
    }

    fn outputs(&mut self, n: &LNode) -> usize {
        n.spec.outs.len()
    }

    fn show_input(
        &mut self,
        pin: &InPin,
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) -> impl SnarlPin + 'static {
        let node = &mut snarl[pin.id.node];
        self.g
            .rows
            .insert((node.id, false, pin.id.input), ui.max_rect().center().y);
        let p = node.spec.ins[pin.id.input].clone();
        let mut pick = None;
        match p.kind {
            GPin::Flow => {}
            GPin::Value(ty) => {
                ui.horizontal(|ui| {
                    let memory = node.kind == "screen.write"
                        && self
                            .g
                            .sight
                            .as_ref()
                            .is_some_and(|s| !s.reads.contains(&p.name));
                    let label = if memory {
                        format!("{} · память", p.name)
                    } else if node.kind == "screen.write" {
                        p.name.clone()
                    } else {
                        graph::pin_title(&node.kind, &p.name).to_owned()
                    };
                    node_canvas::pin_label(ui, &label);
                    if !pin.remotes.is_empty() {
                        return;
                    }
                    if let Some(f) = node.folded.get(&p.name) {
                        pick = Self::folded_chip(ui, node.id, &p.name, f, &self.g.params);
                    } else {
                        let empty = match (node.kind.as_str(), p.name.as_str()) {
                            ("value.calc", "bad") => "Ошибка",
                            ("list.split", "by") => "пробел",
                            ("value.formula" | "value.template", _) => "…",
                            _ if p.optional => "можно пусто",
                            _ => "…",
                        };
                        if Self::arg_field_with(ui, node, &p.name, ty, &self.g.things, empty) {
                            self.dirty = true;
                        }
                        pick = self.source_menu(ui, node.id, &p.name, ty);
                    }
                });
            }
        }
        if let Some(pick) = pick {
            let at = pin.id.node;
            std::mem::swap(&mut self.g.snarl, snarl);
            match pick {
                FieldPick::Fold(kind, name) => {
                    let args = BTreeMap::from([("name".to_owned(), ArgValue::Text(name))]);
                    self.g.fold_new(at, &p.name, kind, args);
                }
                FieldPick::Clear => {
                    self.g.snarl[at].folded.remove(&p.name);
                }
                FieldPick::Unfold => {
                    self.g.unfold(at, &p.name);
                }
                FieldPick::Knob(kind) => {
                    self.g.make_knob(at, &p.name, kind);
                }
            }
            std::mem::swap(&mut self.g.snarl, snarl);
            self.dirty = true;
        }
        let node = &snarl[pin.id.node];
        let wired = !pin.remotes.is_empty() || node.folded.contains_key(&p.name);
        if wired && let Some((value, fresh)) = self.g.wire_shown(node.id, &p.name) {
            // Плашка значения у провода, слева от входа (Ил.3б): что пришло последним.
            let row = ui.max_rect();
            let at = egui::pos2(row.left() - 16.0, row.center().y - 11.0);
            let painter = ui.ctx().layer_painter(ui.layer_id());
            node_canvas::value_plate(&painter, at, value, fresh);
        }
        let lit = self.g.lit_amount(node.id);
        node_canvas::pin(pin_kind(p.kind)).lit(lit)
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) -> impl SnarlPin + 'static {
        if one_line(&snarl[pin.id.node]) {
            self.value_line(ui, &mut snarl[pin.id.node]);
        }
        let node = &snarl[pin.id.node];
        self.g
            .rows
            .insert((node.id, true, pin.id.output), ui.max_rect().center().y);
        let p = &node.spec.outs[pin.id.output];
        let case = p
            .name
            .strip_prefix("case")
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|_| node.kind == "flow.switch")
            .and_then(|n| {
                let cases = match node.args.get("cases") {
                    Some(ArgValue::Text(t)) => reyvec_script::graph_more::cases_of(t),
                    _ => Vec::new(),
                };
                cases.get(n - 1).map(|c| {
                    let t = c.join(" ");
                    if t.chars().count() > 18 {
                        format!("{}…", t.chars().take(17).collect::<String>())
                    } else {
                        t
                    }
                })
            });
        let label = match (node.kind.as_str(), p.name.as_str()) {
            ("flow.if", "then") => "да",
            ("flow.if", "else") => "нет",
            ("flow.switch", "else") => "иначе",
            (k, "value") if k.starts_with("ui.on_") => "значение",
            (_, "next") | (_, "value") => "",
            (k, other) => graph::pin_title(k, other),
        };
        if let Some(case) = case {
            node_canvas::pin_label(ui, &case);
        } else if !label.is_empty() {
            node_canvas::pin_label(ui, label);
        }
        let lit = self.g.lit_amount(node.id);
        node_canvas::pin(pin_kind(p.kind)).lit(lit)
    }

    fn has_footer(&mut self, n: &LNode) -> bool {
        if self.g.ride_of(n).is_some() {
            return true;
        }
        let settings = n.base().has_header() && !n.spec.settings.is_empty();
        settings || !self.g.errors_of_node(n).is_empty() || self.g.extra_inputs(n) > 0
    }

    fn show_footer(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) {
        let params = self.g.params.clone();
        let own = self.g.own_names();
        let sight = self.g.sight.clone();
        let errors = self.g.errors_of_node(&snarl[node]);
        let hidden = self.g.hidden_inputs(&snarl[node]);
        let extra = self.g.extra_inputs(&snarl[node]);
        let ride = self
            .g
            .ride_of(&snarl[node])
            .map(|(name, r)| (name, r.cloned()));
        let n = &mut snarl[node];
        let mut dirty = false;
        let mut flip = false;
        let mut record = None;
        ui.vertical(|ui| {
            // Путь платформы прямо в узле и запись мышью (Ил.8в).
            if let Some((name, ride)) = &ride {
                match ride {
                    Some(r) => {
                        ride_picture(ui, r);
                        let pauses = r.stops.iter().filter(|s| **s > 0.0).count();
                        ui.label(
                            RichText::new(format!("точек {}, пауз {pauses}", r.points.len()))
                                .size(12.0)
                                .color(TEXT_DIM),
                        );
                    }
                    None if name.is_empty() => {
                        ui.label(
                            RichText::new("выбери платформу — здесь будет её путь")
                                .size(12.0)
                                .color(TEXT_DIM),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new(format!("у «{name}» пока нет пути"))
                                .size(12.0)
                                .color(TEXT_DIM),
                        );
                    }
                }
                if !name.is_empty()
                    && ui
                        .add(crate::editor::widgets::mini("● Записать"))
                        .on_hover_text(
                            "Открыть сцену и провести платформу мышью: где постоишь — там пауза",
                        )
                        .clicked()
                {
                    record = Some(name.clone());
                }
            }
            if extra > 0 {
                let names: Vec<String> = n.spec.ins[n.spec.ins.len() - hidden..]
                    .iter()
                    .map(|p| graph::pin_title(&n.kind, &p.name).to_owned())
                    .collect();
                let text = if hidden > 0 {
                    format!("+ ещё: {}", names.join(", "))
                } else {
                    "− спрятать лишнее".to_owned()
                };
                flip = ui
                    .add(
                        egui::Label::new(RichText::new(text).size(12.0).color(TEXT_DIM))
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text("Необязательные точки: можно оставить пустыми")
                    .clicked();
            }
            let settings = if n.base().has_header() {
                n.spec.settings.clone()
            } else {
                Vec::new()
            };
            let id = ui.scope_id().with(("settings", n.id));
            node_canvas::settings(ui, id, settings.len(), &[], !errors.is_empty(), |ui| {
                for key in &settings {
                    dirty |= setting(ui, n, key, &params, &own, sight.as_ref(), true);
                }
            });
            for e in &errors {
                ui.label(RichText::new(e).size(12.0).color(BAD));
            }
        });
        if flip && !self.g.more_open.remove(&n.id) {
            self.g.more_open.insert(n.id);
        }
        if record.is_some() {
            self.g.record = record;
        }
        self.dirty |= dirty;
    }

    fn final_node_rect(&mut self, node: NodeId, rect: Rect, ui: &mut Ui, snarl: &mut Snarl<LNode>) {
        let base = snarl[node].base();
        self.g.rects.insert(snarl[node].id, rect);
        self.g
            .look
            .paint_over(ui.painter(), base, rect, color(&snarl[node]));
        // Холст отдалили: вместо мелких полей — плитка цвета группы с названием крупно.
        let scale = self.g.view.transform.map_or(1.0, |t| t.scaling);
        if scale < node_canvas::FAR {
            let n = &snarl[node];
            node_canvas::far_tile(ui.painter(), rect, color(n), &title(n), scale);
        }
        node_canvas::lit_glow(ui.painter(), rect, self.g.lit_amount(snarl[node].id));
        if self.g.chosen.contains(&node) {
            ui.painter().rect_stroke(
                rect.expand(3.0),
                10.0,
                egui::Stroke::new(2.0, SELECT),
                egui::StrokeKind::Outside,
            );
        }
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<LNode>) {
        std::mem::swap(&mut self.g.snarl, snarl);
        self.dirty |= self.g.connect(from.id, to.id);
        std::mem::swap(&mut self.g.snarl, snarl);
    }

    fn disconnect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<LNode>) {
        self.dirty |= snarl.disconnect(from.id, to.id);
    }

    fn drop_outputs(&mut self, pin: &OutPin, snarl: &mut Snarl<LNode>) {
        self.dirty |= snarl.drop_outputs(pin.id) > 0;
    }

    fn drop_inputs(&mut self, pin: &InPin, snarl: &mut Snarl<LNode>) {
        self.dirty |= snarl.drop_inputs(pin.id) > 0;
    }

    fn draw_background(
        &mut self,
        background: Option<&egui_snarl::ui::BackgroundPattern>,
        viewport: &Rect,
        snarl_style: &egui_snarl::ui::SnarlStyle,
        style: &egui::Style,
        painter: &egui::Painter,
        _: &Snarl<LNode>,
    ) {
        if let Some(b) = background {
            b.draw(viewport, snarl_style, style, painter);
        }
        // Рамки — под узлами: полупрозрачная заливка и шапка с названием.
        for i in 0..self.g.frames.len() {
            let r = self.g.frame_rect(i);
            painter.rect(
                r,
                10,
                Color32::from_white_alpha(8),
                egui::Stroke::new(1.0, BORDER_STRONG),
                egui::StrokeKind::Inside,
            );
            let head = Rect::from_min_size(r.min, egui::vec2(r.width(), FRAME_HEAD));
            painter.rect_filled(
                head,
                egui::CornerRadius {
                    nw: 10,
                    ne: 10,
                    sw: 0,
                    se: 0,
                },
                Color32::from_white_alpha(14),
            );
            painter.text(
                head.left_center() + egui::vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &self.g.frames[i].title,
                egui::FontId::proportional(13.0),
                TEXT_DIM,
            );
        }
    }

    fn has_graph_menu(&mut self, _: Pos2, _: &mut Snarl<LNode>) -> bool {
        true
    }

    fn show_graph_menu(&mut self, pos: Pos2, ui: &mut Ui, snarl: &mut Snarl<LNode>) {
        if let Some(kind) = node_search(ui, None) {
            std::mem::swap(&mut self.g.snarl, snarl);
            self.dirty |= self.g.add(&kind, pos).is_some();
            std::mem::swap(&mut self.g.snarl, snarl);
            ui.close();
        }
    }

    fn has_dropped_wire_menu(&mut self, _: AnyPins, _: &mut Snarl<LNode>) -> bool {
        true
    }

    fn show_dropped_wire_menu(
        &mut self,
        pos: Pos2,
        ui: &mut Ui,
        src: AnyPins,
        snarl: &mut Snarl<LNode>,
    ) {
        let want = match src {
            AnyPins::Out(pins) => pins.first().and_then(|p| {
                Some(Want::In(
                    snarl.get_node(p.node)?.spec.outs.get(p.output)?.kind,
                ))
            }),
            AnyPins::In(pins) => pins.first().and_then(|p| {
                Some(Want::Out(
                    snarl.get_node(p.node)?.spec.ins.get(p.input)?.kind,
                ))
            }),
        };
        let Some(kind) = node_search(ui, want) else {
            return;
        };
        std::mem::swap(&mut self.g.snarl, snarl);
        if let Some(new) = self.g.add(&kind, pos) {
            self.dirty = true;
            let spec = self.g.snarl[new].spec.clone();
            match src {
                AnyPins::Out(pins) => {
                    for p in pins {
                        let Some(k) = self
                            .g
                            .snarl
                            .get_node(p.node)
                            .and_then(|n| n.spec.outs.get(p.output))
                            .map(|p| p.kind)
                        else {
                            continue;
                        };
                        if let Some(i) = spec.ins.iter().position(|q| fits(k, q.kind)) {
                            self.g.connect(
                                *p,
                                InPinId {
                                    node: new,
                                    input: i,
                                },
                            );
                        }
                    }
                }
                AnyPins::In(pins) => {
                    for p in pins {
                        let Some(k) = self
                            .g
                            .snarl
                            .get_node(p.node)
                            .and_then(|n| n.spec.ins.get(p.input))
                            .map(|p| p.kind)
                        else {
                            continue;
                        };
                        if let Some(o) = spec.outs.iter().position(|q| fits(q.kind, k)) {
                            self.g.connect(
                                OutPinId {
                                    node: new,
                                    output: o,
                                },
                                *p,
                            );
                        }
                    }
                }
            }
        }
        std::mem::swap(&mut self.g.snarl, snarl);
        ui.close();
    }

    fn has_node_menu(&mut self, _: &LNode) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) {
        if node_canvas::menu_item(ui, "trash", "Удалить").clicked() {
            snarl.remove_node(node);
            self.dirty = true;
            ui.close();
        }
    }
}

/// Настройка узла: имя поля, сравнение, значение.
#[allow(clippy::too_many_arguments)]
/// Подпись настройки `key` узла вида `kind`: «поле», «экран», «формула»…
fn setting_label<'a>(kind: &str, key: &'a str) -> &'a str {
    match (kind, key) {
        (
            "set.me" | "clear.me" | "value.me" | "value.hero" | "value.field" | "set.field",
            "name",
        ) => "поле",
        ("ui.on_open" | "ui.on_close", "name") => "экран",
        ("fn.start", "name") => "имя узла",
        ("fn.do" | "fn.get", "name") => "свой узел",
        ("value.param", "name") => "настройка",
        ("ui.on_key", "name") => "клавиша",
        (k, "name") if k.starts_with("ui.on_") => "блок",
        ("value.screen" | "set.screen", "name") => "данные",
        ("screen.write", "rows") => "строки",
        ("ui.on_pick", "list") => "список",
        ("flow.switch", "cases") => "варианты",
        ("screen.buttons", "items") => "кнопки",
        (_, "op") => "как",
        (_, "name") => "имя",
        (_, "expr") => "формула",
        (_, "text") => "шаблон",
        (_, "value") => "значение",
        _ => key,
    }
}

/// Длина подписи под названием узла, дальше — многоточие.
const SUBTITLE: usize = 30;

/// Подпись под названием узла: первая заполненная настройка, «экран «Main»». Видна,
/// даже когда настройки свёрнуты, и говорит, чем этот узел отличается от соседних
/// того же вида. `None` — настроек нет или все пустые.
fn subtitle(n: &LNode) -> Option<String> {
    // Страница события (Ил.7б): видно и на холсте, на какой странице правило.
    if n.kind.starts_with("handlers.")
        && let Some(ArgValue::Number(p)) = n.args.get("page")
    {
        return Some(format!("на странице {p}"));
    }
    n.spec.settings.iter().find_map(|&key| {
        let v = n.args.get(key).map(shown)?;
        let v = v.split_whitespace().collect::<Vec<_>>().join(" ");
        if v.is_empty() {
            return None;
        }
        let short: String = if v.chars().count() > SUBTITLE {
            v.chars().take(SUBTITLE - 1).chain(['…']).collect()
        } else {
            v
        };
        Some(format!("{} «{short}»", setting_label(&n.kind, key)))
    })
}

fn setting(
    ui: &mut Ui,
    n: &mut LNode,
    key: &str,
    params: &[GraphParam],
    own: &[String],
    sight: Option<&ScreenSight>,
    labeled: bool,
) -> bool {
    let now = n.args.get(key).map(shown).unwrap_or_default();
    let row = |ui: &mut Ui, label: &str, field: &mut dyn FnMut(&mut Ui) -> egui::Response| {
        if labeled {
            node_canvas::setting_row(ui, label, false, |ui| field(ui))
        } else {
            field(ui)
        }
    };
    match (n.kind.as_str(), key) {
        ("value.compare", "op") => {
            let mut pick = now.clone();
            row(ui, "как", &mut |ui| {
                crate::editor::widgets::combo(("op", n.id))
                    .width(60.0)
                    .selected_text(if pick.is_empty() { "…" } else { &pick })
                    .show_ui(ui, |ui| {
                        for op in graph::OPS {
                            ui.selectable_value(&mut pick, op.to_owned(), op);
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
        }
        ("value.math", "op") => {
            let mut pick = now.clone();
            let word = |op: &str| {
                match op {
                    "*" => "×",
                    "/" => "÷",
                    "-" => "−",
                    "min" => "меньшее",
                    "max" => "большее",
                    other => other,
                }
                .to_owned()
            };
            row(ui, "как", &mut |ui| {
                crate::editor::widgets::combo(("math", n.id))
                    .width(70.0)
                    .selected_text(if pick.is_empty() {
                        "…".to_owned()
                    } else {
                        word(&pick)
                    })
                    .show_ui(ui, |ui| {
                        for op in graph::MATH_OPS {
                            ui.selectable_value(&mut pick, op.to_owned(), word(op));
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
        }
        ("fn.do" | "fn.get", "name") => {
            let mut pick = now.clone();
            row(ui, "свой узел", &mut |ui| {
                crate::editor::widgets::combo(("own", n.id))
                    .width(130.0)
                    .selected_text(if pick.is_empty() { "…" } else { &pick })
                    .show_ui(ui, |ui| {
                        for o in own {
                            ui.selectable_value(&mut pick, o.clone(), o);
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
        }
        ("value.param", "name") => {
            let mut pick = now.clone();
            row(ui, "настройка", &mut |ui| {
                crate::editor::widgets::combo(("param", n.id))
                    .width(110.0)
                    .selected_text(if pick.is_empty() {
                        "…".to_owned()
                    } else {
                        field_title("value.param", &pick, params)
                    })
                    .show_ui(ui, |ui| {
                        for p in params {
                            let t = field_title("value.param", &p.name, params);
                            ui.selectable_value(&mut pick, p.name.clone(), t);
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
        }
        ("screen.write", "rows") => {
            let mut text = now.clone();
            let have = reyvec_script::graph_more::rows_of(&now);
            // Строки — бирки (Ил.2б): «×» убирает, в поле рядом — новая, Enter или пробел.
            let mut gone: Option<usize> = None;
            let add_id = ui.scope_id().with(("rows-add", n.id));
            let mut adding: String = ui.data(|d| d.get_temp(add_id)).unwrap_or_default();
            row(ui, "строки", &mut |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for (i, w) in have.iter().enumerate() {
                        if node_canvas::tag(ui, w).clicked() {
                            gone = Some(i);
                        }
                    }
                    let r =
                        ui.add_sized(
                            [64.0, 20.0],
                            crate::editor::widgets::line(&mut adding)
                                .hint_text(if have.is_empty() { "shown" } else { "+" }),
                        );
                    let done = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if adding.ends_with(' ') || done {
                        let w = adding.trim().to_owned();
                        if !w.is_empty() && !have.contains(&w) {
                            if !text.trim().is_empty() {
                                text.push(' ');
                            }
                            text.push_str(&w);
                        }
                        adding.clear();
                    }
                    if let Some(sight) = sight {
                        let left: Vec<&String> =
                            sight.reads.iter().filter(|r| !have.contains(r)).collect();
                        crate::editor::widgets::combo(("rows", n.id))
                            .width(24.0)
                            .selected_text("+")
                            .show_ui(ui, |ui| {
                                if left.is_empty() {
                                    ui.label("экран больше ничего не читает");
                                }
                                for r in left {
                                    if ui.selectable_label(false, r.as_str()).clicked() {
                                        if !text.trim().is_empty() {
                                            text.push(' ');
                                        }
                                        text.push_str(r);
                                    }
                                }
                            });
                    }
                })
                .response
            });
            ui.data_mut(|d| d.insert_temp(add_id, adding));
            if let Some(i) = gone {
                let mut left = have.clone();
                left.remove(i);
                text = left.join(" ");
            }
            set_text(n, key, &text, &now)
        }
        ("ui.on_pick", "list") if sight.is_some_and(|s| !s.lists.is_empty()) => {
            let lists = sight.map(|s| s.lists.clone()).unwrap_or_default();
            let mut pick = now.clone();
            row(ui, "список", &mut |ui| {
                crate::editor::widgets::combo(("list", n.id))
                    .width(100.0)
                    .selected_text(if pick.is_empty() { "…" } else { &pick })
                    .show_ui(ui, |ui| {
                        for l in &lists {
                            ui.selectable_value(&mut pick, l.clone(), l);
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
        }
        (k, "name")
            if k.starts_with("ui.on_")
                && k != "ui.on_key"
                && sight.is_some_and(|s| !s.blocks.is_empty() || !s.screens.is_empty()) =>
        {
            let Some(sight) = sight else {
                return false;
            };
            let screens = matches!(k, "ui.on_open" | "ui.on_close");
            let names: Vec<String> = if screens {
                sight.screens.clone()
            } else {
                sight
                    .blocks
                    .iter()
                    .filter(|(_, in_row)| k != "ui.on_pick" || *in_row)
                    .map(|(id, _)| id.clone())
                    .collect()
            };
            let mut pick = now.clone();
            row(
                ui,
                if screens { "экран" } else { "блок" },
                &mut |ui| {
                    crate::editor::widgets::combo(("name", n.id))
                        .width(100.0)
                        .selected_text(if pick.is_empty() { "…" } else { &pick })
                        .show_ui(ui, |ui| {
                            for b in &names {
                                ui.selectable_value(&mut pick, b.clone(), b);
                            }
                        })
                        .response
                },
            );
            set_text(n, key, &pick, &now)
        }
        ("flow.switch", "cases") | ("screen.buttons", "items") => {
            let mut text = now.clone();
            let (label, hint) = if key == "cases" {
                ("варианты", "0 1 2 3\nC\n=")
            } else {
                ("кнопки", "7 8 9\nplus | + | plus")
            };
            row(ui, label, &mut |ui| {
                ui.add_sized(
                    [180.0, 60.0],
                    egui::TextEdit::multiline(&mut text).hint_text(hint),
                )
            });
            if key == "items" && !labeled {
                return set_text(n, key, &text, &now);
            }
            if key == "items" {
                ui.label(
                    RichText::new("строка: значение | текст | значок")
                        .size(11.0)
                        .color(TEXT_DIM),
                );
            } else {
                ui.label(
                    RichText::new("строка — вариант, слова — значения")
                        .size(11.0)
                        .color(TEXT_DIM),
                );
            }
            set_text(n, key, &text, &now)
        }
        // Формула с выбором или условием — плашками (Ил.4): щелчок по плашке — меню
        // правки (Ил.4б), «✎» — править текстом.
        ("value.formula", "expr") if !formula_editing(ui, n.id) && plates_of(&now).is_some() => {
            let f = plates_of(&now).expect("проверено выше");
            let mut picked = None;
            let id = ui.scope_id().with(("plates", n.id));
            row(ui, setting_label(&n.kind, key), &mut |ui| {
                ui.scope(|ui| picked = super::formula_plates::show(ui, id, &f))
                    .response
                    .on_hover_text(super::formula_plates::words(&f))
            });
            match picked {
                Some(super::formula_plates::Picked::Edit) => {
                    ui.data_mut(|d| d.insert_temp(formula_edit_id(n.id), true));
                    false
                }
                Some(super::formula_plates::Picked::Text(t)) => set_text(n, key, &t, &now),
                None => false,
            }
        }
        (_, "value") => {
            let mut changed = false;
            row(ui, "значение", &mut |ui| {
                ui.horizontal(|ui| {
                    changed = Viewer::arg_field(ui, n, "value", Ty::Value);
                })
                .response
            });
            changed
        }
        _ => {
            let mut text = now.clone();
            let kind = n.kind.as_str();
            let label = setting_label(kind, key);
            // Формула и шаблон видны целиком, пока не длиннее строки в 40 букв.
            let long = (now.chars().count() as f32 * 7.5 + 20.0).clamp(160.0, 320.0);
            let (width, hint) = match key {
                "rows" => (160.0, "shown acc fresh"),
                "list" => (90.0, "keys"),
                "expr" => (long, "a * 2 + b"),
                "text" => (long, "{a} из {b}"),
                _ => (90.0, "имя"),
            };
            let editing = key == "expr" && formula_editing(ui, n.id);
            let r = row(ui, label, &mut |ui| {
                ui.add_sized(
                    [width, 20.0],
                    crate::editor::widgets::line(&mut text).hint_text(hint),
                )
            });
            if editing {
                // Открыли щелчком по плашкам: сразу печатать; ушли из поля — снова плашки.
                if !r.has_focus()
                    && !r.lost_focus()
                    && ui.data(|d| d.get_temp::<bool>(formula_edit_id(n.id))) == Some(true)
                {
                    r.request_focus();
                    ui.data_mut(|d| d.insert_temp(formula_edit_id(n.id), false));
                } else if r.lost_focus() || !r.has_focus() {
                    ui.data_mut(|d| d.remove::<bool>(formula_edit_id(n.id)));
                }
            }
            set_text(n, key, &text, &now)
        }
    }
}

/// Формула плашками, если в ней есть что показывать (выбор, функция, условие).
fn plates_of(text: &str) -> Option<super::formula_plates::F> {
    super::formula_plates::parse(text).filter(super::formula_plates::worth)
}

fn formula_edit_id(node: u32) -> egui::Id {
    egui::Id::unique(("formula-edit", node))
}

/// Формулу узла сейчас правят текстом (щёлкнули по плашкам).
fn formula_editing(ui: &Ui, node: u32) -> bool {
    ui.data(|d| d.get_temp::<bool>(formula_edit_id(node)))
        .is_some()
}

fn set_text(n: &mut LNode, key: &str, new: &str, old: &str) -> bool {
    if new == old {
        return false;
    }
    if new.is_empty() {
        n.args.remove(key);
    } else {
        n.args
            .insert(key.to_owned(), ArgValue::Text(new.to_owned()));
    }
    true
}

/// Какой узел нужен к брошенному проводу: с подходящим входом или выходом.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Want {
    /// Нужен вход, принимающий этот вид.
    In(GPin),
    /// Нужен выход этого вида.
    Out(GPin),
}

/// Виды узлов под поиск `find` и провод `want`, по группам каталога.
pub(crate) fn matching(find: &str, want: Option<Want>) -> Vec<(String, String)> {
    let find = find.trim().to_lowercase();
    graph::kinds()
        .into_iter()
        .filter_map(|k| {
            let spec = graph::spec(&k)?;
            let ok = match want {
                None => true,
                Some(Want::In(p)) => spec.ins.iter().any(|q| fits(p, q.kind)),
                Some(Want::Out(p)) => spec.outs.iter().any(|q| fits(q.kind, p)),
            };
            let words = format!("{} {k}", spec.title).to_lowercase();
            (ok && (find.is_empty() || words.contains(&find))).then_some((k, spec.title))
        })
        .collect()
}

/// Список узлов с поиском (меню холста). Вернёт выбранный вид.
fn node_search(ui: &mut Ui, want: Option<Want>) -> Option<String> {
    let id = egui::Id::unique("logic-node-search");
    let mut find = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.set_min_width(240.0);
    let r = ui.add(
        crate::editor::widgets::line(&mut find)
            .hint_text("Найти узел…")
            .desired_width(230.0),
    );
    r.request_focus();
    ui.data_mut(|d| d.insert_temp(id, find.clone()));
    let mut list = matching(&find, want);
    list.sort_by_key(|(k, _)| super::logic_library::group_of(k));
    let mut picked = None;
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            let mut group = "";
            for (kind, title) in &list {
                let g = group_of(kind);
                if g != group {
                    group = g;
                    ui.label(RichText::new(g).size(11.5).color(MUTED));
                }
                if node_canvas::menu_item(ui, icon(kind), title)
                    .on_hover_text(kind)
                    .clicked()
                {
                    picked = Some(kind.clone());
                }
            }
            if list.is_empty() {
                ui.label(RichText::new("Нет подходящих узлов").color(MUTED));
            }
        });
    if picked.is_some() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        ui.data_mut(|d| d.remove::<String>(id));
        return picked.or_else(|| list.first().map(|(k, _)| k.clone()));
    }
    None
}

/// Группа узла в списке поиска: те же, что в библиотеке справа.
fn group_of(kind: &str) -> &'static str {
    super::logic_library::GROUPS[super::logic_library::group_of(kind)].0
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRAP: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [(name: "delay", kind: "seconds", default: 0.5, title: "Задержка")],
    nodes: [
        (id: 1, kind: "handlers.on_touch", at: (0, 0)),
        (id: 2, kind: "wait", at: (240, 0)),
        (id: 3, kind: "value.param", at: (0, 140), args: {"name": "delay"}),
        (id: 4, kind: "scene.show", at: (480, 0), args: {"предмет": "шипы"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (3, "value"), to: (2, "секунды")),
        (from: (2, "next"), to: (4, "in")),
    ],
)"#;

    #[test]
    fn file_comes_back_the_same() {
        let g = NodeGraph::parse(TRAP).unwrap();
        let again = graph::parse(&g.text()).unwrap();
        let mut was = graph::parse(TRAP).unwrap();
        was.wires
            .sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
        assert_eq!(again, was);
        assert!(g.luau.is_ok(), "{:?}", g.luau.err());
    }

    /// Вт.8: калькулятор витрины узлами открывается на холсте и сохраняется тем же
    /// графом (свёрнутые значения разворачиваются обратно).
    #[test]
    fn the_calculator_in_nodes_opens_and_comes_back() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text =
            std::fs::read_to_string(root.join("crates/reyvec-script/tests/data/calculator.rlogic"))
                .unwrap();
        let g = NodeGraph::parse(&text).unwrap();
        let again = graph::parse(&g.text()).unwrap();
        let first = graph::parse(&text).unwrap();
        assert_eq!(
            graph::to_luau(&again).unwrap().text,
            graph::to_luau(&first).unwrap().text
        );
    }

    /// Вт.11: калькулятор на узлах, которые видят экран, открывается на холсте и
    /// сохраняется тем же. Новая строка «Записать в экран» и новый вариант «Выбора по
    /// значению» дают новые точки, провода к прежним точкам остаются.
    #[test]
    fn screen_nodes_open_and_grow_pins_from_settings() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text = std::fs::read_to_string(
            root.join("crates/reyvec-script/tests/data/calculator-screen.rlogic"),
        )
        .unwrap();
        let mut g = NodeGraph::parse(&text).unwrap();
        let first = graph::parse(&text).unwrap();
        let again = graph::parse(&g.text()).unwrap();
        assert_eq!(
            graph::to_luau(&again).unwrap().text,
            graph::to_luau(&first).unwrap().text
        );
        let find = |g: &NodeGraph, id: u32| {
            g.snarl
                .nodes_ids_data()
                .find(|(_, n)| n.value.id == id)
                .map(|(i, _)| i)
                .unwrap()
        };
        let write = find(&g, 2);
        assert_eq!(g.snarl[write].spec.ins.len(), 6, "in + 5 строк");
        g.snarl[write].args.insert(
            "rows".into(),
            ArgValue::Text("keys shown acc op fresh title".into()),
        );
        let switch = find(&g, 11);
        g.snarl[switch].args.insert(
            "cases".into(),
            ArgValue::Text("0 1 2 3 4 5 6 7 8 9\nC\n=\n+ − × ÷\n%".into()),
        );
        assert!(g.respec_nodes());
        assert_eq!(g.snarl[write].spec.ins.len(), 7);
        assert_eq!(g.snarl[switch].spec.outs.len(), 6, "5 вариантов и «иначе»");
        let out = g.graph();
        assert!(
            out.wires
                .iter()
                .any(|w| w.from == (3, "value".into()) && w.to == (2, "keys".into())),
            "провод к прежней строке остался"
        );
        assert!(
            out.wires
                .iter()
                .any(|w| w.from == (11, "case4".into()) && w.to == (20, "in".into()))
        );
        let errors = graph::to_luau(&out).unwrap_err();
        assert!(
            errors.iter().any(|e| e.text.contains("«title»")),
            "новая строка без значения названа: {errors:?}"
        );
    }

    /// Вт.11: граф находит свой экран по `script(…)` в `.rui` проекта и берёт оттуда
    /// имена: что экран читает, списки `for`, блоки в строках списка.
    #[test]
    fn a_graph_sees_its_screen() {
        let dir = std::env::temp_dir().join(format!("reyvec-sight-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(
            dir.join("ui/calc.rui"),
            "head { script(\"ui/calc.rlogic\") }\nscreen Main {\n    Text(\"\\(screen.shown)\")\n    for k in screen.keys {\n        Button(\"\\(k.text)\").id(key)\n    }\n    Button(\"Выход\").id(quit)\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("ui/other.rui"), "screen A { }\n").unwrap();
        let sight = ScreenSight::find(&dir, &dir.join("ui/calc.rlogic")).expect("экран найден");
        assert_eq!(sight.file, "ui/calc.rui");
        assert_eq!(sight.screens, ["Main"]);
        assert_eq!(sight.lists, ["keys"]);
        assert!(
            sight.reads.contains(&"shown".to_owned()),
            "{:?}",
            sight.reads
        );
        assert!(
            sight.reads.contains(&"keys".to_owned()),
            "{:?}",
            sight.reads
        );
        assert!(
            sight.blocks.contains(&("key".to_owned(), true)),
            "{:?}",
            sight.blocks
        );
        assert!(sight.blocks.contains(&("quit".to_owned(), false)));
        assert!(ScreenSight::find(&dir, &dir.join("ui/none.rlogic")).is_none());
        let mut g = NodeGraph::parse(
            "(format: \"reyvec-logic\", version: 1, nodes: [(id: 1, kind: \"ui.on_pick\", args: {\"name\": \"key\"})])",
        )
        .unwrap();
        g.set_sight(Some(sight));
        assert!(g.text().contains("\"list\": \"keys\""), "{}", g.text());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вт.9: «Сделать узлом» на холсте — выделенная ветка «=» калькулятора становится
    /// своим узлом, граф собирается; переименование «Своего узла» тянет за собой вызов.
    #[test]
    fn a_selection_becomes_an_own_node_on_the_canvas() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text =
            std::fs::read_to_string(root.join("crates/reyvec-script/tests/data/calculator.rlogic"))
                .unwrap();
        let mut g = NodeGraph::parse(&text).unwrap();
        let picked: Vec<NodeId> = g
            .snarl
            .nodes_ids_data()
            .filter(|(_, n)| [34, 35, 36, 41].contains(&n.value.id))
            .map(|(id, _)| id)
            .collect();
        assert_eq!(picked.len(), 4);
        g.make_own(&picked).unwrap();
        assert!(g.luau.is_ok(), "{:?}", g.luau.as_ref().err());
        assert_eq!(g.own_names(), ["Свой узел 1"]);
        for n in g.snarl.nodes_mut() {
            if n.kind == "fn.start" {
                n.args
                    .insert("name".into(), ArgValue::Text("Посчитать".into()));
            }
        }
        g.follow_own_names();
        let calls: Vec<String> = g
            .snarl
            .nodes()
            .filter(|n| n.kind == "fn.do")
            .map(|n| shown(&n.args["name"]))
            .collect();
        assert_eq!(calls, ["Посчитать"]);
        assert!(graph::to_luau(&g.graph()).is_ok());
        // Событие в своё не кладётся: понятная причина.
        let ev: Vec<NodeId> = g
            .snarl
            .nodes_ids_data()
            .filter(|(_, n)| n.value.kind == "ui.on_open")
            .map(|(id, _)| id)
            .collect();
        assert!(g.make_own(&ev).unwrap_err().contains("событие"));
    }

    #[test]
    fn values_fold_into_fields() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text = std::fs::read_to_string(root.join("scenes/scripts/trap-nodes.rlogic")).unwrap();
        let g = NodeGraph::parse(&text).unwrap();
        // 11 узлов в файле: «Поле me busy» и две настройки ушли в поля, на холсте 8.
        assert_eq!(g.snarl.nodes().count(), 8);
        let wait: Vec<&LNode> = g.snarl.nodes().filter(|n| n.kind == "wait").collect();
        assert!(wait.iter().all(|n| n.folded.contains_key("секунды")));
        let params = graph::parse(&text).unwrap().params;
        let shown: Vec<String> = wait
            .iter()
            .map(|n| folded_label(&n.folded["секунды"], &params))
            .collect();
        assert!(shown.contains(&"Задержка".to_owned()), "{shown:?}");
        // В файле всё как было.
        let mut was = graph::parse(&text).unwrap();
        was.wires
            .sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
        assert_eq!(graph::parse(&g.text()).unwrap(), was);
    }

    #[test]
    fn value_wired_alone_folds_and_comes_back() {
        let mut g = NodeGraph::parse(STARTER).unwrap();
        let wait = g.add("wait", pos2(300.0, 40.0)).unwrap();
        let v = g.add("value.me", pos2(100.0, 200.0)).unwrap();
        g.snarl[v]
            .args
            .insert("name".into(), ArgValue::Text("x".into()));
        assert!(g.connect(
            OutPinId { node: v, output: 0 },
            InPinId {
                node: wait,
                input: 1
            },
        ));
        assert!(g.snarl.get_node(v).is_none(), "значение свернулось");
        let f = &g.snarl[wait].folded["секунды"];
        assert_eq!(folded_label(f, &[]), "место X");
        assert!(g.text().contains("value.me"));
        // «Отдельным узлом» — снова узел с проводом.
        let back = g.unfold(wait, "секунды").unwrap();
        assert_eq!(g.snarl[back].kind, "value.me");
        assert_eq!(g.snarl.wires().filter(|(o, _)| o.node == back).count(), 1);
        // Выбор в меню поля: настройка — без узла на холсте.
        g.fold_new(
            wait,
            "секунды",
            "value.param",
            BTreeMap::from([("name".to_owned(), ArgValue::Text("delay".into()))]),
        );
        assert!(g.text().contains("value.param"));
    }

    #[test]
    fn the_go_node_shows_its_platform_path() {
        let mut g = NodeGraph::parse(STARTER).unwrap();
        let go = g.add("scene.go", pos2(300.0, 40.0)).unwrap();
        assert_eq!(g.ride_of(&g.snarl[go]), Some((String::new(), None)));
        g.snarl[go]
            .args
            .insert("платформа".into(), ArgValue::Text("плот".into()));
        let ride = Ride {
            points: vec![(0.0, 0.0), (1.0, 0.0)],
            stops: vec![0.0, 1.0],
        };
        g.set_rides(BTreeMap::from([("плот".to_owned(), ride.clone())]));
        assert_eq!(
            g.ride_of(&g.snarl[go]),
            Some(("плот".to_owned(), Some(&ride)))
        );
        let wait = g.add("wait", pos2(300.0, 200.0)).unwrap();
        assert_eq!(g.ride_of(&g.snarl[wait]), None, "у других узлов пути нет");
        assert!(g.text().contains("scene.go"));
    }

    #[test]
    fn a_field_becomes_a_knob() {
        let mut g = NodeGraph::parse(STARTER).unwrap();
        let wait = g.add("wait", pos2(300.0, 40.0)).unwrap();
        g.snarl[wait]
            .args
            .insert("секунды".into(), ArgValue::Number(0.7));
        g.make_knob(wait, "секунды", "seconds");
        g.make_knob(wait, "секунды", "seconds");
        let names: Vec<&str> = g.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["sekundy", "sekundy2"]);
        assert_eq!(g.params[0].default, ArgValue::Number(0.7));
        assert_eq!(g.params[0].kind, "seconds");
        assert!(g.snarl[wait].folded.contains_key("секунды"));
        let text = g.text();
        assert!(
            text.contains("value.param") && text.contains("sekundy"),
            "{text}"
        );
        assert_eq!(latin("Скорость лифта!"), "skorost_lifta");
    }

    #[test]
    fn wires_only_join_fitting_pins() {
        let mut g = NodeGraph::parse(TRAP).unwrap();
        let ids: BTreeMap<u32, NodeId> = g.snarl.node_ids().map(|(i, n)| (n.id, i)).collect();
        // Выход выполнения события в вход значения «секунды» — нельзя.
        assert!(!g.connect(
            OutPinId {
                node: ids[&1],
                output: 0
            },
            InPinId {
                node: ids[&2],
                input: 1
            },
        ));
        // Новый провод из «next» события заменяет старый (один провод из выхода порядка).
        assert!(g.connect(
            OutPinId {
                node: ids[&1],
                output: 0
            },
            InPinId {
                node: ids[&4],
                input: 0
            },
        ));
        assert_eq!(
            g.snarl.wires().filter(|(o, _)| o.node == ids[&1]).count(),
            1
        );
    }

    #[test]
    fn dropped_wire_lists_fitting_nodes() {
        let num = matching("", Some(Want::In(GPin::Value(Ty::Seconds))));
        assert!(num.iter().any(|(k, _)| k == "wait"));
        assert!(!num.iter().any(|(k, _)| k == "handlers.on_touch"));
        let flow = matching("", Some(Want::In(GPin::Flow)));
        assert!(flow.iter().any(|(k, _)| k == "scene.show"));
        assert!(!flow.iter().any(|(k, _)| k == "value.me"));
        let found = matching("шаг", None);
        assert!(
            found.iter().any(|(k, _)| k == "handlers.update"),
            "{found:?}"
        );
    }

    #[test]
    fn sample_trap_builds() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text = std::fs::read_to_string(root.join("scenes/scripts/trap-nodes.rlogic")).unwrap();
        let g = NodeGraph::parse(&text).unwrap();
        let l = g.luau.as_ref().unwrap_or_else(|e| panic!("{e:?}"));
        assert!(
            l.text.contains("scene.show(\"шипы ловушки\")"),
            "{}",
            l.text
        );
    }

    #[test]
    fn behaviour_text_of_nodes_is_luau() {
        let p = std::path::Path::new("a.rlogic");
        let l = luau_text(p, TRAP).unwrap();
        assert!(l.contains("function on_touch(me, hero)"), "{l}");
        let bad = TRAP.replace(r#"args: {"предмет": "шипы"}"#, "");
        let e = luau_text(p, &bad).unwrap_err();
        assert!(e[0].starts_with("узел 4 «Показать»: "), "{e:?}");
        assert_eq!(luau_text(std::path::Path::new("a.luau"), "x").unwrap(), "x");
    }

    #[test]
    fn console_names_the_node_and_shows_it() {
        let bad = TRAP.replace(r#"args: {"предмет": "шипы"}"#, "");
        let mut g = NodeGraph::parse(&bad).unwrap();
        let remarks = g.remarks();
        assert_eq!(remarks.len(), 1, "{remarks:?}");
        assert_eq!(remarks[0].0, Some(4));
        assert!(remarks[0].1.starts_with("Узел «Показать»: "), "{remarks:?}");
        assert!(g.show_node(4));
        let card = g.chosen[0];
        assert_eq!(g.snarl[card].id, 4);
        assert!(!g.show_node(99), "нет такого узла");
    }

    #[test]
    fn game_errors_land_on_their_node() {
        let mut g = NodeGraph::parse(TRAP).unwrap();
        g.set_game_errors(
            "trap.rlogic",
            &[
                "scripts/trap.rlogic, узел 2 «Ждать»: attempt to compare nil < number".into(),
                "other.rlogic, узел 4 «Показать»: чужая".into(),
                "mytrap.rlogic, узел 4 «Показать»: чужая".into(),
            ],
        );
        assert_eq!(
            g.errors_of(2),
            vec!["в игре: attempt to compare nil < number".to_owned()]
        );
        assert!(g.errors_of(4).is_empty());
    }

    /// Под названием узла — его главная настройка; длинная обрезается многоточием,
    /// пустая не показывается.
    #[test]
    fn fired_nodes_light_one_after_another() {
        let mut g = NodeGraph::parse(TRAP).unwrap();
        g.now = 10.0;
        g.light(&[1, 2], 10.0);
        assert_eq!(g.lit_amount(1), 1.0);
        // Второй вспыхнет чуть позже: сигнал бежит от первого к нему.
        assert_eq!(g.lit_amount(2), 0.0);
        g.now = 10.0 + node_canvas::LIT_STEP;
        assert_eq!(g.lit_amount(2), 1.0);
        assert!(g.lit_amount(1) < 1.0);
        assert_eq!(g.lit_amount(3), 0.0);
        g.now = 10.0 + node_canvas::LIT_SECS + 1.0;
        assert_eq!(g.lit_amount(1), 0.0);
    }

    /// Необязательный «урон» выстрела прячется в «+ ещё», пока он пуст и без провода.
    #[test]
    fn empty_optional_inputs_hide_until_asked() {
        let mut g = NodeGraph::parse(TRAP).unwrap();
        let mut n = LNode::new(77, "scene.shoot").expect("узел «Выстрелить»");
        let all = n.spec.ins.len();
        assert_eq!(g.extra_inputs(&n), 1);
        assert_eq!(g.hidden_inputs(&n), 1);
        g.more_open.insert(77);
        assert_eq!(g.hidden_inputs(&n), 0, "«+ ещё» открыт — видно всё");
        g.more_open.clear();
        g.wired_in.insert((77, all - 1));
        assert_eq!(g.extra_inputs(&n), 0, "с проводом — не лишний");
        g.wired_in.clear();
        n.args.insert("урон".into(), ArgValue::Number(2.0));
        assert_eq!(g.extra_inputs(&n), 0, "со значением — не лишний");
        // Страница события — подписью под названием (Ил.7б).
        let mut ev = LNode::new(79, "handlers.on_touch").unwrap();
        ev.args.insert("page".into(), ArgValue::Number(2.0));
        assert_eq!(subtitle(&ev).as_deref(), Some("на странице 2"));
        // Вход b, который просит формула, не прячется.
        let mut f = LNode::new(78, "value.formula").unwrap();
        f.args.insert("expr".into(), ArgValue::Text("a + b".into()));
        f.respec([false; 4], &|_| false);
        assert_eq!(g.extra_inputs(&f), 0, "{:?}", f.spec.ins);
    }

    #[test]
    fn subtitle_shows_the_main_setting() {
        let mut open = LNode::new(0, "ui.on_open").unwrap();
        assert_eq!(subtitle(&open), None);
        open.args
            .insert("name".into(), ArgValue::Text("Калькулятор".into()));
        assert_eq!(subtitle(&open).as_deref(), Some("экран «Калькулятор»"));
        let mut f = LNode::new(1, "value.formula").unwrap();
        f.args.insert(
            "expr".into(),
            ArgValue::Text("pick(done, true, a,\n join(shown, a)) + 1000000".into()),
        );
        let sub = subtitle(&f).unwrap();
        assert!(
            sub.starts_with("формула «pick(done, true, a, join("),
            "{sub}"
        );
        assert!(sub.ends_with("…»"), "{sub}");
    }

    #[test]
    fn arrange_follows_the_flow() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let text = std::fs::read_to_string(root.join("scenes/scripts/trap-nodes.rlogic")).unwrap();
        let g = graph::parse(&text).unwrap();
        let size = |_: u32| egui::vec2(200.0, 100.0);
        let at = arranged(&g, &size);
        assert_eq!(at.len(), g.nodes.len());
        // Событие — левее всех; «Если» правее события; у «Если» подключена одна ветка
        // («нет») — она идёт той же строкой.
        assert!(at[&1].0 < at[&2].0);
        assert_eq!(at[&4].1, at[&2].1, "{at:?}");
        // Цепочка порядка идёт вправо.
        assert!(at[&4].0 < at[&5].0 && at[&5].0 < at[&7].0);
        // Значение — под узлом, который его берёт.
        assert!(at[&6].1 > at[&5].1);
        // Никто не стоит на чужом месте.
        // Две ветки «Если»: «нет» — строкой ниже «да».
        let two = graph::parse(
            r#"(format: "reyvec-logic", version: 1,
    nodes: [(id: 1, kind: "handlers.on_touch"), (id: 2, kind: "flow.if"),
        (id: 3, kind: "wait"), (id: 4, kind: "wait")],
    wires: [(from: (1, "next"), to: (2, "in")), (from: (2, "then"), to: (3, "in")),
        (from: (2, "else"), to: (4, "in"))])"#,
        )
        .unwrap();
        let b = arranged(&two, &size);
        assert_eq!(b[&3].0, b[&4].0);
        assert!(b[&4].1 > b[&3].1, "{b:?}");
        let mut seen: Vec<(i32, i32)> = at.values().map(|p| (p.0 as i32, p.1 as i32)).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), at.len());
    }

    /// Формула, шаблон и вызов своего узла показывают только нужные входы; вход с
    /// проводом не пропадает, даже если буквы в формуле пока нет.
    #[test]
    fn only_needed_letters_are_shown() {
        let mut g = NodeGraph::parse(
            r#"(format: "reyvec-logic", version: 1, nodes: [
                (id: 1, kind: "value.formula", args: {"expr": "a + c"}),
                (id: 2, kind: "value.formula"),
                (id: 3, kind: "value.template", args: {"text": "{b} шт."}),
                (id: 4, kind: "list.count", args: {"list": "x"}),
                (id: 5, kind: "value.formula", args: {"expr": "2"}),
                (id: 6, kind: "fn.start", args: {"name": "Сложить"}),
                (id: 7, kind: "fn.return"),
                (id: 8, kind: "fn.get", args: {"name": "Сложить"}),
            ], wires: [
                (from: (4, "value"), to: (5, "d")),
                (from: (6, "next"), to: (7, "in")),
                (from: (6, "b"), to: (7, "value")),
            ])"#,
        )
        .unwrap();
        let pins = |g: &NodeGraph, id: u32| -> String {
            let n = g.snarl.nodes().find(|n| n.id == id).unwrap();
            n.spec.ins.iter().map(|p| p.name.as_str()).collect()
        };
        assert_eq!(pins(&g, 1), "ac");
        assert_eq!(pins(&g, 2), "a", "пустая формула ждёт провод");
        assert_eq!(pins(&g, 3), "b");
        assert_eq!(pins(&g, 5), "d", "провод держит вход");
        assert_eq!(pins(&g, 8), "b", "тело берёт только b");
        assert_eq!(g.graph().wires.len(), 3, "провода на месте");
        let (id, _) = g.snarl.node_ids().find(|(_, n)| n.id == 1).unwrap();
        g.snarl[id]
            .args
            .insert("expr".to_owned(), ArgValue::Text("b * 2".to_owned()));
        assert!(g.respec_nodes());
        assert_eq!(pins(&g, 1), "b");
    }

    /// Узел, вставленный в середину цепочки, встаёт на её строку, а остальные отъезжают и
    /// не наезжают друг на друга.
    #[test]
    fn a_node_in_the_middle_gets_its_place() {
        let mut g = NodeGraph::parse(include_str!(
            "../../../../crates/reyvec-script/tests/data/calculator.rlogic"
        ))
        .unwrap();
        // Так же прикидывает размеры и «Разложить», пока холст узлы не рисовал.
        g.arrange();
        let (prev, _) = g.snarl.node_ids().find(|(_, n)| n.id == 16).unwrap();
        let row = g.snarl.get_node_info(prev).unwrap().pos.y;
        g.chosen = vec![prev];
        let new = g.add_next(&egui::Context::default(), "wait").unwrap();
        let at = g.snarl.get_node_info(new).unwrap().pos;
        assert_eq!(at.y, row, "на строке цепочки");
        let size = g.sizes(&g.visible_graph())[&g.snarl[new].id];
        let mut cards: Vec<Rect> = g.card_rects().map(|(_, r)| r).collect();
        assert!(cards.len() > 30, "{}", cards.len());
        cards.push(Rect::from_min_size(at, size));
        for (i, a) in cards.iter().enumerate() {
            for b in &cards[i + 1..] {
                assert!(!a.intersect(*b).is_positive(), "{a:?} и {b:?}");
            }
        }
    }

    #[test]
    fn frame_moves_with_its_nodes() {
        let mut g = NodeGraph::parse(TRAP).unwrap();
        let ids: Vec<NodeId> = g.snarl.node_ids().map(|(i, _)| i).collect();
        for (i, n) in g.snarl.node_ids() {
            let p = g.snarl.get_node_info(i).unwrap().pos;
            g.rects
                .insert(n.id, Rect::from_min_size(p, egui::vec2(180.0, 80.0)));
        }
        assert!(g.frame_around(&ids[..2], "Начало"));
        let before: Vec<Pos2> = ids
            .iter()
            .map(|&i| g.snarl.get_node_info(i).unwrap().pos)
            .collect();
        g.move_frame(0, egui::vec2(50.0, 20.0));
        let after: Vec<Pos2> = ids
            .iter()
            .map(|&i| g.snarl.get_node_info(i).unwrap().pos)
            .collect();
        assert_eq!(after[0], before[0] + egui::vec2(50.0, 20.0));
        assert_eq!(after[1], before[1] + egui::vec2(50.0, 20.0));
        assert_eq!(g.graph().frames[0].title, "Начало");
        g.align(&ids, Align::Left);
        let xs: Vec<f32> = ids
            .iter()
            .map(|&i| g.snarl.get_node_info(i).unwrap().pos.x)
            .collect();
        assert!(xs.iter().all(|&x| x == xs[0]));
    }

    #[test]
    fn starter_is_a_good_graph() {
        let g = NodeGraph::parse(STARTER).unwrap();
        assert!(g.luau.is_ok(), "{:?}", g.luau.err());
    }

    #[test]
    fn values_are_typed_by_pin() {
        assert_eq!(typed("0,5", Ty::Seconds), Some(ArgValue::Number(0.5)));
        assert_eq!(typed("abc", Ty::Number), None);
        assert_eq!(
            typed("шипы", Ty::Thing),
            Some(ArgValue::Text("шипы".into()))
        );
        assert_eq!(typed("да", Ty::Value), Some(ArgValue::Flag(true)));
        assert_eq!(typed("", Ty::Text), None);
    }

    #[test]
    fn every_node_has_an_icon() {
        for k in graph::kinds() {
            assert!(reyvec_icons::has(icon(&k)), "{k}: {}", icon(&k));
        }
    }

    #[test]
    fn errors_mark_their_node() {
        let text = TRAP
            .replace(r#"args: {"name": "delay"}"#, r#"args: {"name": "nope"}"#)
            .replace(r#"args: {"предмет": "шипы"}"#, "");
        let g = NodeGraph::parse(&text).unwrap();
        assert!(!g.errors_of(4).is_empty(), "{:?}", g.luau.as_ref().err());
        assert!(g.errors_of(1).is_empty());
    }
}
