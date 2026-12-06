//! Схема сюжета (Сх.1): что связано с открытой заметкой. Слева — то, что ведёт сюда
//! (кто начинает диалог, какие переменные он читает), посередине — сама заметка, справа —
//! то, что она меняет (переменные, задания, переходы). «Ещё шаг» раскрывает соседей
//! соседей. Схема видна в правой панели (вкладка «Схема») и крупно посередине.
//!
//! Связи считаются по данным сюжета, скриптам проекта и сценам, которые эти скрипты
//! подключают (уровень → скрипт → диалог). Скрипт виден, только если имя в нём написано
//! прямо в кавычках.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};
use reyvec_story::format::Value;
use reyvec_story::rename::{Kind, rename_in_expr};
use reyvec_story::{Node, Story};

use super::{Item, StoryOut, StoryUi, item_title, muted};
use crate::editor::link::Link;
use crate::editor::story_refs::Script;
use crate::editor::theme::*;

/// Цвет мест (Сю.16) на схеме и карте.
pub(super) const PLACE: Color32 = Color32::from_rgb(217, 130, 43);

/// Узел схемы: заметка сюжета, переменная, скрипт или уровень (сцена).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum SNode {
    Note(Item),
    Var(String),
    Script(PathBuf),
    Level(PathBuf),
    /// Предмет уровня с разговором (Сх.4): сцена и имя предмета.
    Npc(PathBuf, String),
}

/// Предмет сцены с разговором (Сх.4, поле `talk`): сцена, имя предмета, диалог.
pub(super) type Talker = (PathBuf, String, String);

/// Предметы с разговором во всех сценах папки `scenes/` проекта.
pub(super) fn project_talkers(project: &Path) -> Vec<Talker> {
    fn walk_dir(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk_dir(&p, out);
            } else if crate::editor::ext::is_game_text(&p) {
                out.push(p);
            }
        }
    }
    fn walk_nodes(nodes: &[reyvec_scene::NodeDesc], level: &Path, out: &mut Vec<Talker>) {
        for n in nodes {
            if let Some(d) = &n.talk {
                out.push((level.to_path_buf(), n.name.clone(), d.clone()));
            }
            walk_nodes(&n.children, level, out);
        }
    }
    let mut files = Vec::new();
    walk_dir(&project.join("scenes"), &mut files);
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        if !text.contains("talk") {
            continue;
        }
        if let Ok(file) = reyvec_scene::SceneFile::parse_in(&text, f.parent()) {
            walk_nodes(&file.nodes, &f, &mut out);
        }
    }
    out
}

/// Связь: `from` → `to`, чем именно.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edge {
    pub from: SNode,
    pub to: SNode,
    pub what: String,
}

/// Имя целиком встречается в условии Luau (`hero.money`, но не `hero.money2`).
fn reads(expr: &str, name: &str) -> bool {
    if expr.is_empty() || !expr.contains(name) {
        return false;
    }
    let mut e = expr.to_string();
    rename_in_expr(&mut e, name, name) > 0
}

/// Все связи сюжета. `levels` — какие сцены подключают скрипт.
pub(super) fn edges(
    s: &Story,
    scripts: &[Script],
    levels: &BTreeMap<PathBuf, Vec<PathBuf>>,
    talkers: &[Talker],
) -> Vec<Edge> {
    let mut out = Vec::new();
    let mut add = |from: SNode, to: SNode, what: &str| {
        if from != to {
            out.push(Edge {
                from,
                to,
                what: what.to_string(),
            });
        }
    };
    let vars: Vec<&String> = s.vars.keys().collect();
    let quest_of = |args: &[Value]| match args.first() {
        Some(Value::Text(q)) if s.quests.contains_key(q) => Some(q.clone()),
        _ => None,
    };
    let char_of = |args: &[Value]| match args.first() {
        Some(Value::Text(c)) if s.characters.contains_key(c) => Some(c.clone()),
        _ => None,
    };
    for d in s.dialogs.values() {
        let me = SNode::Note(Item::Dialog(d.id.clone()));
        let mut speakers = BTreeSet::new();
        for n in &d.nodes {
            match n {
                Node::Line { who, choices, .. } => {
                    speakers.insert(who.clone());
                    for c in choices {
                        for v in &vars {
                            if reads(&c.when, v) {
                                add(SNode::Var((*v).clone()), me.clone(), "читает");
                            }
                        }
                    }
                }
                Node::Generate { who, .. } => {
                    speakers.insert(who.clone());
                }
                Node::Check { when, .. } => {
                    for v in &vars {
                        if reads(when, v) {
                            add(SNode::Var((*v).clone()), me.clone(), "читает");
                        }
                    }
                    for q in s.quests.keys() {
                        if reads(when, &format!("quest.{q}")) {
                            add(SNode::Note(Item::Quest(q.clone())), me.clone(), "проверяет");
                        }
                    }
                }
                Node::Set { changes, .. } => {
                    for c in changes {
                        add(me.clone(), SNode::Var(c.var.clone()), "пишет");
                    }
                }
                Node::Event { name, args, .. } => {
                    if name.starts_with("quest.") {
                        if let Some(q) = quest_of(args) {
                            let what = match name.trim_start_matches("quest.") {
                                "start" => "даёт",
                                "add" => "цель",
                                "stage" => "стадия",
                                "complete" => "завершает",
                                "fail" => "проваливает",
                                other => other,
                            };
                            add(me.clone(), SNode::Note(Item::Quest(q)), what);
                        }
                    } else if let Some(c) = char_of(args) {
                        if name.starts_with("memory.") {
                            add(me.clone(), SNode::Note(Item::Character(c)), "память");
                        } else if name.starts_with("relation.") {
                            add(me.clone(), SNode::Note(Item::Character(c)), "отношение");
                        }
                    }
                }
                Node::Jump { dialog, .. } if s.dialogs.contains_key(dialog) => {
                    add(
                        me.clone(),
                        SNode::Note(Item::Dialog(dialog.clone())),
                        "переход",
                    );
                }
                _ => {}
            }
        }
        for who in speakers {
            if s.characters.contains_key(&who) {
                add(SNode::Note(Item::Character(who)), me.clone(), "говорит");
            }
        }
    }
    for q in s.quests.values() {
        let me = SNode::Note(Item::Quest(q.id.clone()));
        for v in &vars {
            let used = reads(&q.fail_when, v) || q.stages.iter().any(|st| reads(&st.done_when, v));
            if used {
                add(SNode::Var((*v).clone()), me.clone(), "читает");
            }
        }
        for r in &q.rewards {
            add(me.clone(), SNode::Var(r.var.clone()), "награда");
        }
    }
    for c in s.characters.values() {
        for to in c.relations.keys() {
            if s.characters.contains_key(to) && *to != c.id {
                add(
                    SNode::Note(Item::Character(c.id.clone())),
                    SNode::Note(Item::Character(to.clone())),
                    "отношение",
                );
            }
        }
    }
    for (path, text) in scripts {
        let me = SNode::Script(path.clone());
        let used = |kind: Kind, id: &str| {
            text.contains(id)
                && reyvec_story::rename::luau_lines(text, kind, id)
                    .iter()
                    .any(|(_, line)| !line.starts_with("--"))
        };
        let mut any = false;
        for id in s.dialogs.keys() {
            if used(Kind::Dialog, id) {
                add(
                    me.clone(),
                    SNode::Note(Item::Dialog(id.clone())),
                    "начинает",
                );
                any = true;
            }
        }
        for id in s.quests.keys() {
            if used(Kind::Quest, id) {
                add(me.clone(), SNode::Note(Item::Quest(id.clone())), "двигает");
                any = true;
            }
        }
        for v in &vars {
            if used(Kind::Var, v) {
                add(me.clone(), SNode::Var((*v).clone()), "использует");
                any = true;
            }
        }
        if any {
            for lvl in levels.get(path).into_iter().flatten() {
                add(SNode::Level(lvl.clone()), me.clone(), "скрипт");
            }
        }
    }
    // Распорядок дня: персонаж бывает в месте (Сю.16).
    for c in s.characters.values() {
        let places: BTreeSet<&String> = c.day.iter().map(|r| &r.place).collect();
        for p in places {
            if s.locations.contains_key(p) {
                add(
                    SNode::Note(Item::Character(c.id.clone())),
                    SNode::Note(Item::Location(p.clone())),
                    "бывает",
                );
            }
        }
    }
    // Ссылки `[[…]]` свободных заметок (Сю.14).
    for name in s.pages.keys() {
        let me = SNode::Note(Item::Page(name.clone()));
        for t in s.page_links(name) {
            add(
                me.clone(),
                SNode::Note(super::page::item_of_target(t)),
                "ссылка",
            );
        }
    }
    // Сх.4: уровень → предмет → диалог без чтения кода.
    for (level, name, dialog) in talkers {
        if !s.dialogs.contains_key(dialog) {
            continue;
        }
        let npc = SNode::Npc(level.clone(), name.clone());
        add(SNode::Level(level.clone()), npc.clone(), "предмет");
        add(
            npc,
            SNode::Note(Item::Dialog(dialog.clone())),
            "заговаривает",
        );
    }
    out
}

/// Сцены проекта, которые подключают скрипт (по пути в кавычках).
pub(super) fn script_levels(project: &Path, scripts: &[Script]) -> BTreeMap<PathBuf, Vec<PathBuf>> {
    // Один проход по сценам на все скрипты: раньше каждый скрипт заново обходил все
    // сцены и проверял на диске каждую строку в кавычках — на больших сценах редактор
    // замирал на карте сюжета.
    use crate::editor::project_files::{path_key, users_by_ext};
    let users = users_by_ext(project, "luau");
    scripts
        .iter()
        .map(|(p, _)| {
            let scenes = users
                .get(&path_key(p))
                .map(|l| {
                    l.iter()
                        .filter(|f| crate::editor::ext::is_game_text(f))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            (p.clone(), scenes)
        })
        .collect()
}

/// Раскладка схемы вокруг `center`: столбцы (номер — шаг влево или вправо) и связи между
/// попавшими на схему узлами.
#[derive(Debug, Default)]
pub(super) struct Layout {
    pub columns: BTreeMap<i32, Vec<SNode>>,
    pub edges: Vec<(SNode, SNode, String)>,
}

pub(super) fn layout(all: &[Edge], center: &SNode, hops: i32) -> Layout {
    let mut col: BTreeMap<SNode, i32> = BTreeMap::new();
    col.insert(center.clone(), 0);
    let mut left = vec![center.clone()];
    let mut right = vec![center.clone()];
    for step in 1..=hops {
        let mut next_left = Vec::new();
        for n in &left {
            for e in all.iter().filter(|e| e.to == *n) {
                if !col.contains_key(&e.from) {
                    col.insert(e.from.clone(), -step);
                    next_left.push(e.from.clone());
                }
            }
        }
        let mut next_right = Vec::new();
        for n in &right {
            for e in all.iter().filter(|e| e.from == *n) {
                if !col.contains_key(&e.to) {
                    col.insert(e.to.clone(), step);
                    next_right.push(e.to.clone());
                }
            }
        }
        left = next_left;
        right = next_right;
    }
    let mut out = Layout::default();
    for (n, c) in &col {
        out.columns.entry(*c).or_default().push(n.clone());
    }
    // Одинаковые связи (два раза «читает») — одной стрелкой, разные — через запятую.
    let mut merged: BTreeMap<(SNode, SNode), BTreeSet<String>> = BTreeMap::new();
    for e in all {
        if col.contains_key(&e.from) && col.contains_key(&e.to) {
            // Только соседние столбцы и связи с серединой: иначе стрелки путаются.
            let (a, b) = (col[&e.from], col[&e.to]);
            if (a - b).abs() == 1 || a == 0 || b == 0 {
                merged
                    .entry((e.from.clone(), e.to.clone()))
                    .or_default()
                    .insert(e.what.clone());
            }
        }
    }
    out.edges = merged
        .into_iter()
        .map(|((a, b), w)| (a, b, w.into_iter().collect::<Vec<_>>().join(", ")))
        .collect();
    out
}

/// Ширина и высота карточки узла на схеме (до масштаба).
const NODE_W: f32 = 190.0;
const NODE_H: f32 = 40.0;
/// Расстояние между столбцами и строками.
const COL_GAP: f32 = 90.0;
const ROW_GAP: f32 = 12.0;

pub(super) fn kind_of(n: &SNode) -> (&'static str, Color32) {
    match n {
        SNode::Note(Item::Dialog(_)) => ("диалог", Color32::from_rgb(201, 74, 74)),
        SNode::Note(Item::Quest(_)) => ("задание", Color32::from_rgb(63, 166, 107)),
        SNode::Note(Item::Character(_)) => ("персонаж", ACCENT),
        SNode::Note(Item::Vars) => ("мир", SELECT),
        SNode::Note(Item::Lang(_)) => ("перевод", MUTED),
        SNode::Note(Item::Page(_)) => ("заметка", TEXT_DIM),
        SNode::Note(Item::Location(_)) => ("место", PLACE),
        SNode::Var(_) => ("переменная", SELECT),
        SNode::Script(_) => ("скрипт", KIND_SCRIPT),
        SNode::Level(_) => ("уровень", KIND_PLAYER),
        SNode::Npc(..) => ("предмет", FILE_SHAPE),
    }
}

impl StoryUi {
    pub(super) fn node_title(&self, n: &SNode) -> String {
        let file = |p: &Path| {
            self.loaded_for
                .as_deref()
                .and_then(|root| p.strip_prefix(root).ok())
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        match n {
            SNode::Note(it) => item_title(&self.story, it),
            SNode::Var(v) => v.clone(),
            SNode::Script(p) | SNode::Level(p) => file(p),
            SNode::Npc(_, name) => name.clone(),
        }
    }

    /// Середина схемы: выбранный на схеме узел или открытая заметка.
    fn schema_center(&mut self) -> Option<SNode> {
        let cur = self.current().map(SNode::Note);
        if self.schema_for != cur {
            self.schema_for = cur.clone();
            self.schema_focus = None;
        }
        self.schema_focus.clone().or(cur)
    }

    /// Пересчитать уровни скриптов (вместе со скриптами, раз в пару секунд).
    pub(super) fn refresh_levels(&mut self) {
        self.levels = self
            .loaded_for
            .as_deref()
            .map(|p| script_levels(p, &self.scripts))
            .unwrap_or_default();
        self.talkers = self
            .loaded_for
            .as_deref()
            .map(project_talkers)
            .unwrap_or_default();
    }

    /// Строка над схемой: «ещё шаг», крупно. `big` — схема посередине.
    fn schema_bar(&mut self, ui: &mut Ui, big: bool) {
        ui.horizontal(|ui| {
            let more = self.schema_hops > 1;
            if ui
                .selectable_label(more, "Ещё шаг")
                .on_hover_text("Показать и соседей соседей")
                .clicked()
            {
                self.schema_hops = if more { 1 } else { 2 };
            }
            if self.schema_focus.is_some() && ui.button("К заметке").clicked() {
                self.schema_focus = None;
            }
            let text = if big {
                "Свернуть"
            } else {
                "Крупно"
            };
            let hint = if big {
                "Вернуть заметку посередине"
            } else {
                "Схема посередине, на всё место"
            };
            if ui.button(text).on_hover_text(hint).clicked() {
                self.schema_big = !big;
            }
        });
    }

    /// Схема вокруг открытой заметки на месте `ui`. Узко (правая панель) — списком сверху
    /// вниз: что ведёт сюда, заметка, что она меняет. Широко — столбцами слева направо.
    pub(super) fn schema_view(&mut self, ui: &mut Ui, big: bool) {
        self.schema_bar(ui, big);
        let Some(center) = self.schema_center() else {
            muted(ui, "Откройте заметку");
            return;
        };
        let all = edges(&self.story, &self.scripts, &self.levels, &self.talkers);
        let lay = layout(&all, &center, self.schema_hops);
        if lay.columns.len() == 1 {
            muted(ui, "Ни с чем не связано");
        }
        let avail = ui.available_rect_before_wrap();
        if avail.width() < 460.0 {
            egui::ScrollArea::vertical()
                .id_salt("story-schema-list")
                .auto_shrink([false, false])
                .show(ui, |ui| self.schema_list(ui, &lay, &center, big));
        } else {
            self.schema_columns(ui, &lay, &center, big);
        }
    }

    /// Подпись узла: чем он связан с соседом ближе к середине.
    fn schema_labels(lay: &Layout) -> BTreeMap<SNode, String> {
        let col: BTreeMap<&SNode, i32> = lay
            .columns
            .iter()
            .flat_map(|(c, ns)| ns.iter().map(move |n| (n, *c)))
            .collect();
        let mut out: BTreeMap<SNode, Vec<String>> = BTreeMap::new();
        for (a, b, what) in &lay.edges {
            let (ca, cb) = (col[a], col[b]);
            // Подпись получает тот, кто дальше от середины.
            let far = if ca.abs() > cb.abs() { a } else { b };
            out.entry(far.clone()).or_default().push(what.clone());
        }
        out.into_iter().map(|(k, v)| (k, v.join(", "))).collect()
    }

    /// Узко: списком. Стрелки идут по краям: слева — к середине, справа — от неё.
    fn schema_list(&mut self, ui: &mut Ui, lay: &Layout, center: &SNode, big: bool) {
        const H: f32 = 38.0;
        const GAP: f32 = 6.0;
        const SIDE: f32 = 14.0;
        let labels = Self::schema_labels(lay);
        let mut rows: Vec<(i32, SNode)> = Vec::new();
        for (c, nodes) in &lay.columns {
            let mut nodes = nodes.clone();
            nodes.sort_by_key(|n| (kind_of(n).0, self.node_title(n)));
            rows.extend(nodes.into_iter().map(|n| (*c, n)));
        }
        let width = ui.available_width();
        let mut total = 0.0;
        let mut last = None;
        for (c, _) in &rows {
            if last.is_some_and(|l| l != *c) {
                total += 18.0;
            }
            total += H + GAP;
            last = Some(*c);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(width, total.max(H)), Sense::hover());
        let mut place: BTreeMap<SNode, Rect> = BTreeMap::new();
        let mut y = rect.min.y;
        let mut last = None;
        for (c, n) in &rows {
            if last.is_some_and(|l| l != *c) {
                y += 18.0;
            }
            last = Some(*c);
            let r =
                Rect::from_min_size(Pos2::new(rect.min.x + SIDE, y), vec2(width - 2.0 * SIDE, H));
            place.insert(n.clone(), r);
            y += H + GAP;
        }
        let painter = ui.painter().clone();
        let col: BTreeMap<&SNode, i32> = rows.iter().map(|(c, n)| (n, *c)).collect();
        for (a, b, _) in &lay.edges {
            let (Some(ra), Some(rb)) = (place.get(a), place.get(b)) else {
                continue;
            };
            let left = col[a] < 0 || col[b] < 0;
            let (x0, x1, gut) = if left {
                (ra.min.x, rb.min.x, rect.min.x + 3.0)
            } else {
                (ra.max.x, rb.max.x, rect.max.x - 3.0)
            };
            let p0 = Pos2::new(x0, ra.center().y);
            let p1 = Pos2::new(x1, rb.center().y);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, Pos2::new(gut, p0.y), Pos2::new(gut, p1.y), p1],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.2, BORDER_STRONG),
            ));
            let dir = if left { 1.0 } else { -1.0 };
            painter.add(egui::Shape::convex_polygon(
                vec![p1, p1 + vec2(-5.0 * dir, -3.5), p1 + vec2(-5.0 * dir, 3.5)],
                BORDER_STRONG,
                Stroke::NONE,
            ));
        }
        self.schema_nodes(ui, &place, center, &labels, 1.0, big);
    }

    /// Широко: столбцами слева направо, масштаб — чтобы всё поместилось.
    fn schema_columns(&mut self, ui: &mut Ui, lay: &Layout, center: &SNode, big: bool) {
        let rect = ui.available_rect_before_wrap();
        let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        let min_col = *lay.columns.keys().next().unwrap_or(&0);
        let max_col = *lay.columns.keys().next_back().unwrap_or(&0);
        let tallest = lay.columns.values().map(Vec::len).max().unwrap_or(1) as f32;
        let world_h = tallest * (NODE_H + ROW_GAP) - ROW_GAP;
        let world_w = (max_col - min_col + 1) as f32 * (NODE_W + COL_GAP) - COL_GAP;
        let scale = (rect.width() / (world_w + 20.0))
            .min(rect.height() / (world_h + 20.0))
            .clamp(0.35, 1.0);
        let origin = rect.center() - vec2(world_w, world_h) * scale * 0.5;
        let mut place: BTreeMap<SNode, Rect> = BTreeMap::new();
        for (c, nodes) in &lay.columns {
            let mut nodes = nodes.clone();
            nodes.sort_by_key(|n| (kind_of(n).0, self.node_title(n)));
            let h = nodes.len() as f32 * (NODE_H + ROW_GAP) - ROW_GAP;
            let x = (c - min_col) as f32 * (NODE_W + COL_GAP);
            let y0 = (world_h - h) * 0.5;
            for (i, n) in nodes.into_iter().enumerate() {
                let y = y0 + i as f32 * (NODE_H + ROW_GAP);
                let r =
                    Rect::from_min_size(origin + vec2(x, y) * scale, vec2(NODE_W, NODE_H) * scale);
                place.insert(n, r);
            }
        }
        let painter = ui.painter_at(rect);
        let label_font = FontId::proportional((FONT_SMALL * scale).max(8.5));
        for (a, b, what) in &lay.edges {
            let (Some(ra), Some(rb)) = (place.get(a), place.get(b)) else {
                continue;
            };
            let (p0, p1) = if ra.center().x <= rb.center().x {
                (ra.right_center(), rb.left_center())
            } else {
                (ra.left_center(), rb.right_center())
            };
            let dx = ((p1.x - p0.x) * 0.5).abs().max(20.0);
            let sign = if p1.x >= p0.x { 1.0 } else { -1.0 };
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, p0 + vec2(dx * sign, 0.0), p1 - vec2(dx * sign, 0.0), p1],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.2, BORDER_STRONG),
            ));
            let back = vec2(-6.0 * sign, 0.0);
            painter.add(egui::Shape::convex_polygon(
                vec![p1, p1 + back + vec2(0.0, -3.5), p1 + back + vec2(0.0, 3.5)],
                BORDER_STRONG,
                Stroke::NONE,
            ));
            if scale >= 0.6 {
                let mid = Pos2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
                let g = painter.layout_no_wrap(what.clone(), label_font.clone(), MUTED);
                let bg = Rect::from_center_size(mid, g.size() + vec2(6.0, 2.0));
                painter.rect_filled(bg, RADIUS_S, BG);
                painter.galley(bg.min + vec2(3.0, 1.0), g, MUTED);
            }
        }
        self.schema_nodes(ui, &place, center, &BTreeMap::new(), scale, big);
    }

    /// Карточки узлов; щелчок — схема вокруг узла, двойной — открыть.
    fn schema_nodes(
        &mut self,
        ui: &mut Ui,
        place: &BTreeMap<SNode, Rect>,
        center: &SNode,
        labels: &BTreeMap<SNode, String>,
        scale: f32,
        big: bool,
    ) {
        let clip_all = ui.clip_rect();
        let painter = ui.painter().clone();
        let mut clicked = None;
        let mut opened = None;
        for (n, r) in place {
            let (kind, color) = kind_of(n);
            let is_center = n == center;
            let resp = ui.interact(
                *r,
                egui::Id::unique(("story-schema", big, format!("{n:?}"))),
                Sense::click(),
            );
            let fill = if resp.hovered() { HOVER } else { CARD };
            painter.rect_filled(*r, RADIUS_S, fill);
            painter.rect_stroke(
                *r,
                RADIUS_S,
                Stroke::new(
                    if is_center { LINE_FOCUS } else { LINE },
                    if is_center { color } else { BORDER_STRONG },
                ),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(
                Rect::from_min_size(r.min, vec2(3.0 * scale.max(0.7), r.height())),
                RADIUS_S,
                color,
            );
            let pad = 8.0 * scale;
            let clip = painter.with_clip_rect(r.shrink(2.0).intersect(clip_all));
            let small = FontId::proportional((10.5 * scale).max(7.5));
            clip.text(
                r.min + vec2(pad, 4.0 * scale),
                egui::Align2::LEFT_TOP,
                kind,
                small.clone(),
                color,
            );
            if let Some(l) = labels.get(n) {
                clip.text(
                    Pos2::new(r.max.x - pad, r.min.y + 4.0 * scale),
                    egui::Align2::RIGHT_TOP,
                    l,
                    small,
                    MUTED,
                );
            }
            clip.text(
                Pos2::new(r.min.x + pad, r.max.y - 5.0 * scale),
                egui::Align2::LEFT_BOTTOM,
                self.node_title(n),
                FontId::proportional((FONT_BODY * scale).max(8.5)),
                TEXT,
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let resp = resp.on_hover_text("Щелчок — схема вокруг этого, двойной — открыть");
            if resp.double_clicked() {
                opened = Some(n.clone());
            } else if resp.clicked() {
                clicked = Some(n.clone());
            }
        }
        if ui.ctx().will_discard() {
            return;
        }
        if let Some(n) = clicked {
            self.schema_focus = Some(n);
        }
        if let Some(n) = opened {
            match n {
                SNode::Note(it) => {
                    self.open(it, false);
                    self.schema_focus = None;
                }
                SNode::Var(_) => self.open(Item::Vars, false),
                SNode::Script(p) => self.out.push(StoryOut::Go(Link::file(p))),
                SNode::Level(p) => self.out.push(StoryOut::Go(Link::file(p))),
                SNode::Npc(p, who) => self.out.push(StoryOut::Go(Link::named(p, who))),
            }
        }
    }

    /// Подсказка под пустой схемой в правой панели.
    pub(super) fn schema_hint(ui: &mut Ui) {
        ui.label(
            RichText::new("Слева — что ведёт сюда, справа — что заметка меняет.")
                .color(MUTED)
                .size(FONT_SMALL),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Story {
        let (s, problems) = Story::from_texts(reyvec_story::EXAMPLE);
        let _ = problems;
        s
    }

    #[test]
    fn edges_of_example() {
        let s = example();
        let script = PathBuf::from("scenes/scripts/kuznec.luau");
        let scripts = vec![(
            script.clone(),
            include_str!("../../../../../scenes/scripts/kuznec.luau").to_string(),
        )];
        let mut levels = BTreeMap::new();
        levels.insert(
            script.clone(),
            vec![PathBuf::from("scenes/first-room.rscene")],
        );
        let talkers = vec![(
            PathBuf::from("scenes/logic-room.rscene"),
            "Петька".to_string(),
            "uchenik.privet".to_string(),
        )];
        let all = edges(&s, &scripts, &levels, &talkers);
        let ruda = SNode::Note(Item::Dialog("kuznec.ruda".into()));
        let has = |a: &SNode, b: &SNode, w: &str| {
            all.iter()
                .any(|e| e.from == *a && e.to == *b && e.what == w)
        };
        assert!(has(&ruda, &SNode::Var("hero.ruda".into()), "пишет"));
        assert!(has(
            &ruda,
            &SNode::Note(Item::Quest("mech".into())),
            "стадия"
        ));
        assert!(has(
            &SNode::Note(Item::Character("kuznec".into())),
            &ruda,
            "говорит"
        ));
        assert!(has(&SNode::Script(script.clone()), &ruda, "начинает"));
        // Сх.4: предмет с разговором — без скрипта.
        let petka = SNode::Npc("scenes/logic-room.rscene".into(), "Петька".into());
        assert!(has(
            &SNode::Level("scenes/logic-room.rscene".into()),
            &petka,
            "предмет"
        ));
        assert!(has(
            &petka,
            &SNode::Note(Item::Dialog("uchenik.privet".into())),
            "заговаривает"
        ));
        assert!(has(
            &SNode::Level("scenes/first-room.rscene".into()),
            &SNode::Script(script),
            "скрипт"
        ));
        // Раскладка: скрипт слева от диалога, переменная справа; уровень — ещё шагом левее.
        let lay = layout(&all, &ruda, 1);
        assert!(
            lay.columns[&-1]
                .iter()
                .any(|n| matches!(n, SNode::Script(_)))
        );
        assert!(lay.columns[&1].contains(&SNode::Var("hero.ruda".into())));
        assert!(!lay.columns.contains_key(&-2));
        let lay = layout(&all, &ruda, 2);
        assert!(
            lay.columns[&-2]
                .iter()
                .any(|n| matches!(n, SNode::Level(_)))
        );
    }

    #[test]
    fn reads_whole_names_only() {
        assert!(reads("hero.money >= 10", "hero.money"));
        assert!(!reads("hero.money2 >= 10", "hero.money"));
        assert!(!reads("superhero.money", "hero.money"));
    }
}
