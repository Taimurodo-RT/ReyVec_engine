//! «Разложить» (ЛВ.4): места узлов «Логики» по ходу и свободное место для нового узла.
//!
//! Провода идут слева направо. Каждое событие начинает свою полосу, в полосе узлы стоят
//! столбцами: узел правее всего, что к нему подключено. Цепочка хода — одна строка,
//! вторая ветвь «Если» — строкой ниже, значения — под строкой, в столбце перед тем, кто их
//! берёт. Место считается по настоящим размерам карточек, поэтому они не перекрываются.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use reyvec_script::graph::{self, Graph, Node, PinKind as GPin};

/// Между столбцами: провода видны целиком.
pub(super) const GAP_X: f32 = 70.0;
/// Между карточками одного столбца.
pub(super) const GAP_Y: f32 = 28.0;
/// Между полосами событий.
pub(super) const LANE: f32 = 90.0;
/// Сколько высоты строки занимает провод хода над столбцом без узла.
const WIRE_ROW: f32 = 90.0;

/// Размер карточки, которую холст ещё не рисовал: с запасом.
pub(super) fn guess(n: &Node, wired: &dyn Fn(&str) -> bool) -> Vec2 {
    let Some(s) = graph::node_spec(n) else {
        return vec2(260.0, 120.0);
    };
    let letters = |t: &str| t.chars().count() as f32 * 8.5;
    let settings = s.settings.len() as f32;
    let ins = s
        .ins
        .iter()
        .map(|p| {
            let field = p.kind != GPin::Flow && !wired(&p.name);
            letters(&p.name) + if field { 190.0 } else { 40.0 }
        })
        .fold(0.0, f32::max);
    let outs = s.outs.iter().map(|p| letters(&p.name)).fold(0.0, f32::max);
    let head = letters(&s.title)
        + if s.pure {
            40.0 + settings * 180.0
        } else {
            100.0
        };
    let rows = s.ins.len().max(s.outs.len()) as f32;
    vec2(
        head.max(ins + outs + 30.0).max(200.0),
        60.0 + rows * 34.0 + if s.pure { 0.0 } else { settings * 38.0 },
    )
}

/// Полоса, которую раскладывают: столбцы узлов и занятая высота каждого столбца.
struct Lane<'a> {
    col: BTreeMap<u32, usize>,
    /// Низ занятого в столбце.
    low: Vec<f32>,
    y: BTreeMap<u32, f32>,
    size: &'a dyn Fn(u32) -> Vec2,
    /// Выходы хода узла по порядку.
    next: &'a BTreeMap<u32, Vec<u32>>,
    /// Значения, которые берёт узел, по порядку входов.
    takes: &'a BTreeMap<u32, Vec<u32>>,
}

impl Lane<'_> {
    fn has(&self, id: u32) -> bool {
        self.col.contains_key(&id) && !self.y.contains_key(&id)
    }

    /// Цепочка хода с узла `first` одной строкой не выше `top`, под ней — её значения,
    /// потом вторые ветви: сначала дальние, чтобы их провода не пересекались.
    fn chain(&mut self, first: u32, from: usize, top: f32) {
        let mut chain = Vec::new();
        let mut at = Some(first);
        while let Some(id) = at.filter(|id| self.has(*id) && !chain.contains(id)) {
            chain.push(id);
            at = self.next.get(&id).and_then(|n| n.first().copied());
        }
        let Some(last) = chain.iter().map(|id| self.col[id]).max() else {
            return;
        };
        let from = from.min(last);
        let y = self.low[from..=last].iter().copied().fold(top, f32::max);
        for low in &mut self.low[from..=last] {
            *low = y + WIRE_ROW;
        }
        for id in &chain {
            let c = self.col[id];
            self.y.insert(*id, y);
            self.low[c] = self.low[c].max(y + (self.size)(*id).y + GAP_Y);
        }
        for id in &chain {
            self.values(*id);
        }
        for id in chain.iter().rev() {
            let branches = self.next.get(id).cloned().unwrap_or_default();
            for to in branches.into_iter().skip(1) {
                if self.has(to) {
                    self.chain(to, self.col[id] + 1, y);
                }
            }
        }
    }

    /// Значения узла `user`: под занятым в своих столбцах, не выше его самого.
    fn values(&mut self, user: u32) {
        let top = self.y[&user];
        for v in self.takes.get(&user).cloned().unwrap_or_default() {
            if !self.has(v) {
                continue;
            }
            let c = self.col[&v];
            let y = self.low[c].max(top);
            self.y.insert(v, y);
            self.low[c] = y + (self.size)(v).y + GAP_Y;
            self.values(v);
        }
    }
}

/// Места всех узлов графа; `size` — размер карточки узла по номеру.
pub(crate) fn arranged(g: &Graph, size: &dyn Fn(u32) -> Vec2) -> BTreeMap<u32, (f32, f32)> {
    let specs: BTreeMap<u32, graph::NodeSpec> = g
        .nodes
        .iter()
        .filter_map(|n| Some((n.id, graph::node_spec(n)?)))
        .collect();
    // Провода с номером точки: порядок веток и входов — как на карточке.
    let mut flow: Vec<(u32, usize, u32)> = Vec::new();
    let mut data: Vec<(u32, usize, u32)> = Vec::new();
    for w in &g.wires {
        let out = specs
            .get(&w.from.0)
            .and_then(|s| s.outs.iter().position(|p| p.name == w.from.1));
        let is_flow = out.is_some_and(|i| specs[&w.from.0].outs[i].kind == GPin::Flow);
        if is_flow {
            flow.push((w.from.0, out.unwrap_or(0), w.to.0));
        } else {
            let pin = specs
                .get(&w.to.0)
                .and_then(|s| s.ins.iter().position(|p| p.name == w.to.1));
            data.push((w.to.0, pin.unwrap_or(usize::MAX), w.from.0));
        }
    }
    let table = |mut v: Vec<(u32, usize, u32)>| {
        v.sort();
        let mut out: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (a, _, b) in v {
            out.entry(a).or_default().push(b);
        }
        out
    };
    let (next, takes) = (table(flow), table(data));

    // С чего начинаются полосы: события, потом ход без события, потом значения,
    // которые никто не берёт.
    let led: BTreeSet<u32> = next.values().flatten().copied().collect();
    let used: BTreeSet<u32> = takes.values().flatten().copied().collect();
    let mut ids: Vec<u32> = g.nodes.iter().map(|n| n.id).collect();
    let rank = |id: u32| match specs.get(&id) {
        Some(s) if s.event => 0,
        Some(s) if !s.pure && !led.contains(&id) => 1,
        _ if !led.contains(&id) && !used.contains(&id) => 2,
        _ => 3,
    };
    ids.sort_by_key(|&id| (rank(id), id));

    let mut at: BTreeMap<u32, (f32, f32)> = BTreeMap::new();
    let mut top = 0.0;
    let mut alone = Vec::new();
    for root in ids {
        if at.contains_key(&root) {
            continue;
        }
        // Узлы полосы: всё, куда ведёт ход, и значения, которые они берут.
        let mut nodes = BTreeSet::new();
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            if at.contains_key(&id) || !nodes.insert(id) {
                continue;
            }
            for t in [&next, &takes] {
                todo.extend(t.get(&id).into_iter().flatten());
            }
        }
        if nodes.len() == 1 && rank(root) != 0 {
            alone.push(root);
            continue;
        }
        let col = columns(&nodes, &next, &takes, &specs);
        let count = col.values().max().map_or(1, |c| c + 1);
        let mut lane = Lane {
            col,
            low: vec![top; count],
            y: BTreeMap::new(),
            size,
            next: &next,
            takes: &takes,
        };
        lane.chain(root, 0, top);
        // Петля или странный провод: оставшиеся — каждый своей строкой.
        for &id in &nodes {
            if lane.has(id) {
                let c = lane.col[&id];
                lane.chain(id, c, top);
            }
        }
        let mut wide = vec![0.0f32; count];
        for (id, &c) in &lane.col {
            wide[c] = wide[c].max(size(*id).x);
        }
        let x: Vec<f32> = wide
            .iter()
            .scan(0.0, |x, w| {
                let here = *x;
                *x += w + GAP_X;
                Some(here)
            })
            .collect();
        for (id, &y) in &lane.y {
            at.insert(*id, (x[lane.col[id]].round(), y.round()));
        }
        top = lane.low.iter().copied().fold(top, f32::max) + LANE;
    }
    let mut x = 0.0;
    for id in alone {
        at.insert(id, (x, top.round()));
        x += (size(id).x + GAP_X).round();
    }
    at
}

/// Столбец каждого узла полосы: правее всего, что в него входит; значение — сразу перед
/// первым, кто его берёт.
fn columns(
    nodes: &BTreeSet<u32>,
    next: &BTreeMap<u32, Vec<u32>>,
    takes: &BTreeMap<u32, Vec<u32>>,
    specs: &BTreeMap<u32, graph::NodeSpec>,
) -> BTreeMap<u32, usize> {
    let mut before: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (a, list) in next {
        for b in list {
            before.entry(*b).or_default().push(*a);
        }
    }
    for (user, list) in takes {
        before.entry(*user).or_default().extend(list);
    }
    fn depth(
        id: u32,
        nodes: &BTreeSet<u32>,
        before: &BTreeMap<u32, Vec<u32>>,
        open: &mut BTreeSet<u32>,
        col: &mut BTreeMap<u32, usize>,
    ) -> usize {
        if let Some(&c) = col.get(&id) {
            return c;
        }
        open.insert(id);
        let mut c = 0;
        for &b in before.get(&id).into_iter().flatten() {
            // Петля: провод назад столбца не сдвигает.
            if nodes.contains(&b) && !open.contains(&b) {
                c = c.max(depth(b, nodes, before, open, col) + 1);
            }
        }
        open.remove(&id);
        col.insert(id, c);
        c
    }
    let mut col = BTreeMap::new();
    for &id in nodes {
        depth(id, nodes, &before, &mut BTreeSet::new(), &mut col);
    }
    // Значения — вплотную к тому, кто берёт; с дальних столбцов к ближним.
    let mut order: Vec<u32> = nodes.iter().copied().collect();
    order.sort_by_key(|id| std::cmp::Reverse(col[id]));
    for id in order {
        if !specs.get(&id).is_some_and(|s| s.pure) {
            continue;
        }
        let first = nodes
            .iter()
            .filter(|u| takes.get(u).is_some_and(|l| l.contains(&id)))
            .map(|u| col[u])
            .min();
        if let Some(c) = first {
            col.insert(id, c.saturating_sub(1).max(col[&id]));
        }
    }
    col
}

/// Ближайшее к `at` место вниз, где карточка `size` ни на кого не ложится.
pub(super) fn free_place(at: Pos2, size: Vec2, taken: &[Rect]) -> Pos2 {
    let mut y = at.y;
    // Каждый шаг проходит хотя бы одну карточку, поэтому их не больше, чем карточек.
    for _ in 0..=taken.len() {
        let here = Rect::from_min_size(pos2(at.x, y), size).expand(GAP_Y * 0.5);
        match taken
            .iter()
            .filter(|r| r.intersects(here))
            .map(|r| r.max.y)
            .reduce(f32::max)
        {
            Some(bottom) => y = bottom + GAP_Y,
            None => break,
        }
    }
    pos2(at.x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Узлы, которые легли друг на друга.
    fn overlaps(
        g: &Graph,
        at: &BTreeMap<u32, (f32, f32)>,
        size: &dyn Fn(u32) -> Vec2,
    ) -> Vec<(u32, u32)> {
        let rect = |id: u32| Rect::from_min_size(pos2(at[&id].0, at[&id].1), size(id));
        let mut out = Vec::new();
        for (i, a) in g.nodes.iter().enumerate() {
            for b in &g.nodes[i + 1..] {
                if rect(a.id).intersects(rect(b.id)) {
                    out.push((a.id, b.id));
                }
            }
        }
        out
    }

    /// Все графы репозитория: карточки разного размера не перекрываются, а провода идут
    /// слева направо.
    #[test]
    fn nothing_overlaps_and_wires_go_right() {
        for (name, text) in [
            (
                "калькулятор",
                include_str!("../../../../crates/reyvec-script/tests/data/calculator.rlogic"),
            ),
            (
                "калькулятор экрана",
                include_str!(
                    "../../../../crates/reyvec-script/tests/data/calculator-screen.rlogic"
                ),
            ),
            (
                "ловушка",
                include_str!("../../../../scenes/scripts/trap-nodes.rlogic"),
            ),
        ] {
            let g = graph::parse(text).unwrap();
            let size = |id: u32| {
                vec2(
                    120.0 + (id * 37 % 300) as f32,
                    80.0 + (id * 53 % 200) as f32,
                )
            };
            let at = arranged(&g, &size);
            assert_eq!(at.len(), g.nodes.len(), "{name}");
            assert_eq!(overlaps(&g, &at, &size), [], "{name}");
            for w in &g.wires {
                let (a, b) = (w.from.0, w.to.0);
                assert!(
                    at[&a].0 + size(a).x < at[&b].0,
                    "{name}: провод {a} → {b} идёт назад"
                );
            }
        }
    }

    /// Петля хода и узлы без проводов раскладку не вешают и не теряются.
    #[test]
    fn loops_and_loners_are_placed() {
        let g = graph::parse(
            r#"(format: "reyvec-logic", version: 1,
    nodes: [(id: 1, kind: "wait"), (id: 2, kind: "wait"), (id: 3, kind: "value.me"),
        (id: 4, kind: "value.me")],
    wires: [(from: (1, "next"), to: (2, "in")), (from: (2, "next"), to: (1, "in"))])"#,
        )
        .unwrap();
        let size = |_: u32| vec2(200.0, 100.0);
        let at = arranged(&g, &size);
        assert_eq!(at.len(), 4);
        assert_eq!(overlaps(&g, &at, &size), []);
    }

    #[test]
    fn a_new_node_goes_below_the_taken_place() {
        let taken = [
            Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0)),
            Rect::from_min_size(pos2(50.0, 120.0), vec2(200.0, 100.0)),
        ];
        let size = vec2(150.0, 80.0);
        assert_eq!(
            free_place(pos2(500.0, 10.0), size, &taken),
            pos2(500.0, 10.0)
        );
        let at = free_place(pos2(20.0, 10.0), size, &taken);
        assert_eq!(at, pos2(20.0, 220.0 + GAP_Y));
    }
}
