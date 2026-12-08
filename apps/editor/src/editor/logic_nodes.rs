//! Узлы «Логики» (ЛВ.2): поведение из файла `.rlogic`, собранное на общем холсте
//! (`node_canvas`). Граф — видимая форма Luau: движок переводит его в текст
//! (`reyvec_script::graph::to_luau`), этот же текст показывает «Как код».
//!
//! Узлы — из каталога движка (`graph::kinds`, `graph::spec`): события, функции `scene`,
//! `input`, `story`, `quest`, `npc`, `wait` и свои (`Если`, поля `me`, сравнения).
//! Новый узел — правый щелчок по пустому месту (поиск) или провод, брошенный в пустоту:
//! тогда в списке только узлы, к которым этот провод подходит, и провод сразу
//! подключается. Значение точки без провода пишется прямо в карточке.

use std::collections::BTreeMap;

use egui::emath::TSTransform;
use egui::{Color32, Frame, Pos2, Rect, RichText, Ui, pos2};
use egui_snarl::ui::{AnyPins, NodeLayout, SnarlPin, SnarlViewer, SnarlWidget};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use reyvec_script::catalog::Ty;
use reyvec_script::graph::{
    self, ArgValue, Graph, GraphError, GraphParam, Luau, NodeSpec, PinKind as GPin,
};

use super::node_canvas::{self, Base, Look, PinKind, View};
use super::theme::*;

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
}

impl LNode {
    fn new(id: u32, kind: &str) -> Option<Self> {
        Some(LNode {
            id,
            kind: kind.to_owned(),
            args: BTreeMap::new(),
            spec: graph::spec(kind)?,
        })
    }

    fn base(&self) -> Base {
        if self.spec.event {
            Base::Event
        } else if self.kind == "flow.if" {
            Base::Branch
        } else if self.spec.pure {
            Base::Value
        } else {
            Base::Action
        }
    }
}

/// Цвет группы узла.
fn color(base: Base) -> Color32 {
    match base {
        Base::Event => node_canvas::PURPLE,
        Base::Branch => node_canvas::GREEN,
        Base::Value => node_canvas::BLUE,
        _ => node_canvas::ORANGE,
    }
}

/// Значок Lucide вида узла.
fn icon(kind: &str) -> &'static str {
    match kind {
        "flow.if" => "git-branch",
        "set.me" => "save",
        "value.compare" => "equal",
        "value.not" => "circle-slash",
        "value.param" => "sliders-horizontal",
        "wait" => "timer",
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

/// Подпись точки по-русски: свои точки графа названы латиницей.
fn pin_title(name: &str) -> &str {
    match name {
        "condition" => "условие",
        "value" => "значение",
        "a" => "что",
        "b" => "с чем",
        "name" => "имя",
        "from" => "от кого",
        "dt" => "шаг, с",
        other => other,
    }
}

/// Название узла: из каталога или своё.
fn title(n: &LNode) -> String {
    n.spec.title.clone()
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
        for n in &g.nodes {
            match LNode::new(n.id, &n.kind) {
                Some(mut node) => {
                    node.args = n.args.clone();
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
        };
        me.retranslate();
        Ok(me)
    }

    /// Граф в виде файла: узлы по номеру, провода по именам точек.
    pub(crate) fn graph(&self) -> Graph {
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
        nodes.sort_by_key(|n| n.id);
        let mut wires: Vec<graph::Wire> = self
            .snarl
            .wires()
            .filter_map(|(o, i)| {
                let a = self.snarl.get_node(o.node)?;
                let b = self.snarl.get_node(i.node)?;
                Some(graph::Wire {
                    from: (a.id, a.spec.outs.get(o.output)?.name.clone()),
                    to: (b.id, b.spec.ins.get(i.input)?.name.clone()),
                })
            })
            .collect();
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
    fn errors_of(&self, id: u32) -> Vec<String> {
        let mut out: Vec<String> = match &self.luau {
            Err(list) => list
                .iter()
                .filter(|e| e.node == Some(id))
                .map(|e| e.text.clone())
                .collect(),
            Ok(_) => Vec::new(),
        };
        if let Some(e) = self.game.get(&id) {
            out.push(format!("в игре: {e}"));
        }
        out
    }

    /// Ошибки скриптов из идущей игры; про файл `file` — на свои узлы.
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

    /// Сколько всего ошибок графа.
    pub(crate) fn error_count(&self) -> usize {
        self.luau.as_ref().err().map_or(0, Vec::len)
    }

    /// Имена настроек поведения (для узла «Настройка»).
    pub(crate) fn param_names(&self) -> Vec<String> {
        self.params.iter().map(|p| p.name.clone()).collect()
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
        if a.kind == GPin::Flow {
            self.snarl.drop_outputs(from);
        } else {
            self.snarl.drop_inputs(to);
        }
        self.snarl.connect(from, to)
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

    /// Нарисовать холст. `true` — граф поменяли (текст файла другой).
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> bool {
        let before = self.text();
        let viewport = ui.max_rect();
        let pass = ui.ctx().cumulative_pass_nr();
        let mut snarl = std::mem::take(&mut self.snarl);
        let mut v = Viewer {
            g: self,
            viewport,
            pass,
            dirty: false,
        };
        let size = viewport.size();
        SnarlWidget::new()
            .id(egui::Id::unique("logic-nodes"))
            .style(node_canvas::style())
            .min_size(size)
            .max_size(size)
            .show(&mut snarl, &mut v, ui);
        let dirty = v.dirty;
        self.snarl = snarl;
        let changed = dirty || self.text() != before;
        if changed {
            self.retranslate();
        }
        changed
    }
}

/// Холст рисуется, пока граф (`g.snarl`) вынут: `Viewer` видит остальное.
struct Viewer<'a> {
    g: &'a mut NodeGraph,
    viewport: Rect,
    pass: u64,
    dirty: bool,
}

impl Viewer<'_> {
    /// Поле значения точки без провода.
    fn arg_field(ui: &mut Ui, node: &mut LNode, name: &str, ty: Ty) -> bool {
        let id = ui.scope_id().with(("arg", node.id, name));
        let now = node.args.get(name).map(shown).unwrap_or_default();
        let mut text = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| now.clone());
        let width = if matches!(ty, Ty::Number | Ty::Seconds | Ty::Bool) {
            48.0
        } else {
            110.0
        };
        let r = ui.add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(width)
                .hint_text("…"),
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
        let mark = (!self.g.errors_of(n.id).is_empty()).then_some(BAD);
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
        self.g.look.header_frame(f, base, color(base))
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
            node_canvas::header(ui, icon(&n.kind), &title(n), color(base));
            return;
        }
        // Значение — «пилюля» в одну строку: название и его настройка рядом.
        let params = self.g.param_names();
        let n = &mut snarl[node];
        let mut dirty = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title(n)).size(13.0).color(TEXT));
            for key in n.spec.settings.clone() {
                dirty |= setting(ui, n, key, &params, false);
            }
        });
        self.dirty |= dirty;
    }

    fn inputs(&mut self, n: &LNode) -> usize {
        n.spec.ins.len()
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
        match p.kind {
            GPin::Flow => {}
            GPin::Value(ty) => {
                ui.horizontal(|ui| {
                    let label = if p.optional {
                        format!("{} (можно пусто)", pin_title(&p.name))
                    } else {
                        pin_title(&p.name).to_owned()
                    };
                    node_canvas::pin_label(ui, &label);
                    if pin.remotes.is_empty() && Self::arg_field(ui, node, &p.name, ty) {
                        self.dirty = true;
                    }
                });
            }
        }
        node_canvas::pin(pin_kind(p.kind))
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) -> impl SnarlPin + 'static {
        let node = &snarl[pin.id.node];
        self.g
            .rows
            .insert((node.id, true, pin.id.output), ui.max_rect().center().y);
        let p = &node.spec.outs[pin.id.output];
        let label = match (node.kind.as_str(), p.name.as_str()) {
            ("flow.if", "then") => "да",
            ("flow.if", "else") => "нет",
            (_, "next") | (_, "value") => "",
            (_, other) => pin_title(other),
        };
        if !label.is_empty() {
            node_canvas::pin_label(ui, label);
        }
        node_canvas::pin(pin_kind(p.kind))
    }

    fn has_footer(&mut self, n: &LNode) -> bool {
        let settings = n.base().has_header() && !n.spec.settings.is_empty();
        settings || !self.g.errors_of(n.id).is_empty()
    }

    fn show_footer(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<LNode>,
    ) {
        let params = self.g.param_names();
        let errors = self.g.errors_of(snarl[node].id);
        let n = &mut snarl[node];
        let mut dirty = false;
        ui.vertical(|ui| {
            let settings = if n.base().has_header() {
                n.spec.settings.clone()
            } else {
                Vec::new()
            };
            let id = ui.scope_id().with(("settings", n.id));
            node_canvas::settings(ui, id, settings.len(), &[], !errors.is_empty(), |ui| {
                for key in &settings {
                    dirty |= setting(ui, n, key, &params, true);
                }
            });
            for e in &errors {
                ui.label(RichText::new(e).size(12.0).color(BAD));
            }
        });
        self.dirty |= dirty;
    }

    fn final_node_rect(&mut self, node: NodeId, rect: Rect, ui: &mut Ui, snarl: &mut Snarl<LNode>) {
        let base = snarl[node].base();
        self.g.rects.insert(snarl[node].id, rect);
        self.g
            .look
            .paint_over(ui.painter(), base, rect, color(base));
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
        if node_canvas::menu_item(ui, "trash-2", "Удалить").clicked() {
            snarl.remove_node(node);
            self.dirty = true;
            ui.close();
        }
    }
}

/// Настройка узла: имя поля, сравнение, значение.
fn setting(ui: &mut Ui, n: &mut LNode, key: &str, params: &[String], labeled: bool) -> bool {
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
                egui::ComboBox::from_id_salt(("op", n.id))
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
        ("value.param", "name") => {
            let mut pick = now.clone();
            row(ui, "настройка", &mut |ui| {
                egui::ComboBox::from_id_salt(("param", n.id))
                    .width(110.0)
                    .selected_text(if pick.is_empty() { "…" } else { &pick })
                    .show_ui(ui, |ui| {
                        for p in params {
                            ui.selectable_value(&mut pick, p.clone(), p);
                        }
                    })
                    .response
            });
            set_text(n, key, &pick, &now)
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
            let label = if key == "name" { "имя" } else { key };
            row(ui, label, &mut |ui| {
                ui.add_sized(
                    [90.0, 20.0],
                    egui::TextEdit::singleline(&mut text).hint_text("имя"),
                )
            });
            set_text(n, key, &text, &now)
        }
    }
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
        egui::TextEdit::singleline(&mut find)
            .hint_text("Найти узел…")
            .desired_width(230.0),
    );
    r.request_focus();
    ui.data_mut(|d| d.insert_temp(id, find.clone()));
    let list = matching(&find, want);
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

/// Группа узла в списке поиска.
fn group_of(kind: &str) -> &'static str {
    match kind.split_once('.').map_or("", |(t, _)| t) {
        "handlers" => "События",
        "flow" | "set" => "Ход",
        "value" => "Значения",
        "scene" => "Мир",
        "input" => "Ввод",
        "story" => "Сюжет",
        "quest" => "Задания",
        "npc" => "Персонажи",
        _ => "Общее",
    }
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
