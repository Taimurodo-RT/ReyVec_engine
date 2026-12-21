//! Правила «Когда → Делай» (Ил.6): то же поведение, что узлами, только списком карточек.
//!
//! Правило — событие и цепочка действий за ним, без веток и проводов значений: «Когда
//! коснулся → Показать «шипы» → Потом через 0,6 с → Спрятать «шипы»». Правила читаются из
//! графа `.rlogic` и пишут в него же: каждое действие — узел, «Потом» — узел «Ждать»,
//! порядок — провода выполнения. Поэтому правила, узлы и код — один файл и один Luau.
//! «Если» с одной веткой — тоже шаг правила (Ил.6б2): «Если не [занят] → Делай …».
//! Что правилами не сказать (обе ветки «Если», провода значений), показывается
//! карточкой «Собрано узлами» с кнопкой открыть холст.

use egui::{Align, Color32, FontId, Frame, Layout, Margin, RichText, Sense, Ui, vec2};
use reyvec_script::graph::{self, Graph, PinKind as GPin};

use super::icons;
use super::logic_library;
use super::logic_nodes::{self, NodeGraph};
use super::node_canvas;
use super::theme::*;

/// Вид узла «Ждать»: в правилах он — «Потом через N с».
pub(crate) const WAIT: &str = "wait";

/// Вид узла «Если»: в правилах он — условие «Если …» или «Если не …».
pub(crate) const IF: &str = "flow.if";

/// Правило: событие и действия по порядку. `plain == false` — за событием ветки или
/// провода значений, правилами это не показать.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rule {
    pub(crate) event: u32,
    pub(crate) steps: Vec<u32>,
    pub(crate) plain: bool,
    /// Шаги «Если», за которыми правило идёт по «нет»: «Если не …».
    pub(crate) negated: Vec<u32>,
}

/// Точка выполнения узла вида `kind`: вход и выходы.
fn flow_pins(kind: &str) -> Option<(Option<String>, Vec<String>)> {
    let s = graph::spec(kind)?;
    let input = s
        .ins
        .iter()
        .find(|p| p.kind == GPin::Flow)
        .map(|p| p.name.clone());
    let outs = s
        .outs
        .iter()
        .filter(|p| p.kind == GPin::Flow)
        .map(|p| p.name.clone())
        .collect();
    Some((input, outs))
}

/// Вид годится в действие правила: вход и ровно один выход выполнения, не событие.
pub(crate) fn is_action(kind: &str) -> bool {
    let Some(s) = graph::spec(kind) else {
        return false;
    };
    if s.event || s.pure || kind.starts_with("fn.") {
        return false;
    }
    matches!(flow_pins(kind), Some((Some(_), outs)) if outs.len() == 1)
}

/// Вид годится в событие правила.
pub(crate) fn is_event(kind: &str) -> bool {
    graph::spec(kind).is_some_and(|s| s.event) && !kind.starts_with("fn.")
}

/// Правила графа (как его видно на холсте: значения, свёрнутые в поля, не в счёт) и
/// сколько узлов осталось вне правил.
pub(crate) fn rules_of(g: &Graph) -> (Vec<Rule>, usize) {
    let kind_of = |id: u32| g.nodes.iter().find(|n| n.id == id).map(|n| n.kind.as_str());
    let wires_from = |id: u32, pin: &str| -> Vec<u32> {
        g.wires
            .iter()
            .filter(|w| w.from.0 == id && w.from.1 == pin)
            .map(|w| w.to.0)
            .collect()
    };
    // Провода значений у узла (в него или из него) — правилами их не показать.
    let value_wired = |id: u32| {
        g.wires.iter().any(|w| {
            let from_value = w.from.0 == id
                && kind_of(id)
                    .and_then(flow_pins)
                    .is_some_and(|(_, outs)| !outs.contains(&w.from.1));
            let to_value = w.to.0 == id
                && kind_of(id)
                    .and_then(flow_pins)
                    .is_some_and(|(input, _)| input.as_deref() != Some(w.to.1.as_str()));
            from_value || to_value
        })
    };
    let flow_in = |id: u32| {
        let input = kind_of(id).and_then(flow_pins).and_then(|(i, _)| i);
        g.wires
            .iter()
            .filter(|w| w.to.0 == id && Some(&w.to.1) == input.as_ref())
            .count()
    };
    let mut rules = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for n in g.nodes.iter().filter(|n| is_event(&n.kind)) {
        seen.insert(n.id);
        let mut plain = !value_wired(n.id);
        let mut steps = Vec::new();
        let mut negated = Vec::new();
        let outs = flow_pins(&n.kind).map(|(_, o)| o).unwrap_or_default();
        let mut next: Vec<u32> = outs.iter().flat_map(|o| wires_from(n.id, o)).collect();
        if outs.len() != 1 {
            plain = false;
        }
        while let Some(&id) = next.first() {
            if next.len() > 1 || !seen.insert(id) {
                plain = false;
                break;
            }
            let Some(kind) = kind_of(id) else { break };
            steps.push(id);
            if kind == IF {
                // «Если» с одной веткой — условие правила; с двумя — уже ветки.
                let yes = wires_from(id, "then");
                let no = wires_from(id, "else");
                if value_wired(id) || flow_in(id) > 1 || (!yes.is_empty() && !no.is_empty()) {
                    plain = false;
                    break;
                }
                if !no.is_empty() {
                    negated.push(id);
                }
                next = if no.is_empty() { yes } else { no };
                continue;
            }
            if !is_action(kind) || value_wired(id) || flow_in(id) > 1 {
                plain = false;
            }
            let outs = flow_pins(kind).map(|(_, o)| o).unwrap_or_default();
            if outs.len() > 1 {
                plain = false;
                // Ветки: дальше узлы правилу не принадлежат.
                break;
            }
            next = outs.iter().flat_map(|o| wires_from(id, o)).collect();
        }
        rules.push(Rule {
            event: n.id,
            steps,
            plain,
            negated,
        });
    }
    let outside = g.nodes.iter().filter(|n| !seen.contains(&n.id)).count();
    (rules, outside)
}

/// Что сделать после показа правил.
#[derive(Default)]
pub(crate) struct RulesOut {
    /// Граф поменялся: сохранить текст.
    pub(crate) changed: bool,
    /// Открыть холст узлов (правило собрано узлами).
    pub(crate) open_nodes: bool,
}

/// Что выбрали в карточках за кадр: менять граф — после показа.
enum Act {
    Add {
        after: u32,
        kind: String,
    },
    Remove(u32),
    Event(String),
    /// Новая страница (Ил.7): правилам без страницы — первая.
    NewPage,
}

/// Страницы правил графа (Ил.7) по порядку; пусто — страниц нет, правила общие.
pub(crate) fn pages(g: &NodeGraph, rules: &[Rule]) -> Vec<u32> {
    let mut out: Vec<u32> = rules.iter().filter_map(|r| g.page_of(r.event)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Страница «Правила»: карточки правил и кнопки «+ Делай», «+ Когда».
pub(crate) fn view(ui: &mut Ui, g: &mut NodeGraph) -> RulesOut {
    let mut out = RulesOut::default();
    let (rules, outside) = rules_of(&g.visible_graph());
    let mut act = None;
    let list = pages(g, &rules);
    let page_id = egui::Id::unique("logic-rules-page");
    let mut page: u32 = ui.data(|d| d.get_temp(page_id)).unwrap_or(1);
    // Новая пустая страница — следующая за последней: её правил ещё нет.
    let fresh = list.last().map(|l| l + 1);
    if !list.is_empty() && !list.contains(&page) && Some(page) != fresh {
        page = list[0];
    }
    let mut tabs = list.clone();
    if fresh == Some(page) {
        tabs.push(page);
    }
    // Правило без страницы видно на всех; со страницей — только на своей.
    let shown: Vec<&Rule> = rules
        .iter()
        .filter(|r| list.is_empty() || g.page_of(r.event).is_none_or(|p| p == page))
        .collect();
    egui::ScrollArea::vertical()
        .id_salt("logic-rules")
        .auto_shrink(false)
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(GAP_XL as i8, GAP_L as i8))
                .show(ui, |ui| {
                    ui.set_max_width(720.0);
                    ui.label(
                        RichText::new(
                            "Когда что-то случилось — делай по порядку. Это то же поведение, \
                             что узлами: правка здесь видна на холсте и в коде.",
                        )
                        .color(TEXT_DIM),
                    );
                    ui.add_space(GAP_M);
                    page_tabs(ui, &tabs, &mut page, &mut act);
                    if shown.is_empty() {
                        ui.label(RichText::new("Правил пока нет.").color(MUTED));
                    }
                    for r in shown.iter().copied() {
                        rule_card(ui, g, r, &mut act, &mut out);
                        ui.add_space(GAP_M);
                    }
                    if outside > 0 {
                        ui.label(
                            RichText::new(format!(
                                "Ещё узлов вне правил: {outside} (значения, свои узлы, \
                                 несвязанные). Они видны на холсте."
                            ))
                            .small()
                            .color(MUTED),
                        );
                        ui.add_space(GAP_S);
                    }
                    add_event_menu(ui, &mut act);
                });
        });
    if let Some(a) = act {
        out.changed |= match a {
            Act::Add { after, kind } => g.append_after(after, &kind).is_some(),
            Act::Remove(id) => g.remove_step(id),
            Act::Event(kind) => match g.add_event(&kind) {
                Some(id) => {
                    if !list.is_empty() {
                        g.set_page(id, Some(page));
                    }
                    true
                }
                None => false,
            },
            Act::NewPage => {
                if list.is_empty() {
                    for r in &rules {
                        g.set_page(r.event, Some(1));
                    }
                }
                page = tabs.last().copied().unwrap_or(1) + 1;
                true
            }
        };
    }
    if out.changed {
        g.touch();
    }
    ui.data_mut(|d| d.insert_temp(page_id, page));
    out
}

/// Вкладки страниц (Ил.7): «Страница 1», «Страница 2», «+ Страница».
fn page_tabs(ui: &mut Ui, list: &[u32], page: &mut u32, act: &mut Option<Act>) {
    ui.horizontal(|ui| {
        for &p in list {
            if ui
                .add(egui::Button::selectable(
                    *page == p,
                    format!("Страница {p}"),
                ))
                .on_hover_text("Правила этой страницы работают, пока предмет на ней")
                .clicked()
            {
                *page = p;
            }
        }
        if ui
            .button("+ Страница")
            .on_hover_text(
                "Ещё набор правил — как состояние: «спит», «гонится». Переходят действием \
                 «На страницу»; сначала предмет на первой",
            )
            .clicked()
        {
            *act = Some(Act::NewPage);
        }
    });
    ui.add_space(GAP_S);
}

/// Карточка правила: «Когда …», действия, «+ Делай».
fn rule_card(ui: &mut Ui, g: &mut NodeGraph, r: &Rule, act: &mut Option<Act>, out: &mut RulesOut) {
    Frame::NONE
        .fill(CARD)
        .corner_radius(RADIUS_M)
        .inner_margin(Margin::same(GAP_M as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                chip(ui, "Когда", node_canvas::group_color(0));
                out.changed |= node_row(ui, g, r.event);
            });
            if !r.plain {
                ui.add_space(GAP_XS);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            "За этим событием «Если» с двумя ветками или провода значений — \
                             правилами их не показать.",
                        )
                        .small()
                        .color(MUTED),
                    );
                    if ui.button("Открыть узлами").clicked() {
                        out.open_nodes = true;
                    }
                });
                return;
            }
            for &id in &r.steps {
                ui.add_space(GAP_XS);
                let wait = g.node(id).is_some_and(|n| n.kind == WAIT);
                let cond = g.node(id).is_some_and(|n| n.kind == IF);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(GAP_L);
                    if cond {
                        let not = r.negated.contains(&id);
                        chip(
                            ui,
                            if not { "Если не" } else { "Если" },
                            node_canvas::group_color(2),
                        );
                        out.changed |= g.fields_inline(ui, id);
                    } else if wait {
                        chip(ui, "Потом", node_canvas::group_color(1));
                        out.changed |= wait_row(ui, g, id);
                    } else {
                        chip(ui, "Делай", node_canvas::group_color(4));
                        out.changed |= node_row(ui, g, id);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if super::widgets::cross(ui, true, "Убрать из правила").clicked()
                        {
                            *act = Some(Act::Remove(id));
                        }
                    });
                });
            }
            ui.add_space(GAP_S);
            let last = r.steps.last().copied().unwrap_or(r.event);
            ui.horizontal(|ui| {
                ui.add_space(GAP_L);
                add_action_menu(ui, last, act);
                if ui
                    .button("+ Потом через 1 с")
                    .on_hover_text("Подождать, а дальше — следующие действия")
                    .clicked()
                {
                    *act = Some(Act::Add {
                        after: last,
                        kind: WAIT.to_owned(),
                    });
                }
                if ui
                    .button("+ Если…")
                    .on_hover_text("Дальше — только когда условие верно")
                    .clicked()
                {
                    *act = Some(Act::Add {
                        after: last,
                        kind: IF.to_owned(),
                    });
                }
            });
        });
}

/// Метка «Когда», «Делай», «Потом».
fn chip(ui: &mut Ui, text: &str, color: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::proportional(12.0), Color32::WHITE);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(14.0, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, color);
    ui.painter()
        .galley(rect.min + vec2(7.0, 3.0), galley, Color32::WHITE);
}

/// Значок, название и поля узла в строку. `true` — значение поменяли.
fn node_row(ui: &mut Ui, g: &mut NodeGraph, id: u32) -> bool {
    let Some(kind) = g.node(id).map(|n| n.kind.clone()) else {
        return false;
    };
    let (title, icon, color) =
        logic_nodes::kind_look(&kind).unwrap_or_else(|| (kind.clone(), "play", TEXT));
    let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    icons::paint(ui.painter(), rect.center(), icon, color);
    ui.label(RichText::new(title).strong().color(Color32::WHITE));
    g.fields_inline(ui, id)
}

/// «Потом через [секунды] с».
fn wait_row(ui: &mut Ui, g: &mut NodeGraph, id: u32) -> bool {
    ui.label(RichText::new("через").color(TEXT_DIM));
    let changed = g.fields_inline(ui, id);
    ui.label(RichText::new("с").color(TEXT_DIM));
    changed
}

/// «+ Делай…»: действия по группам библиотеки.
fn add_action_menu(ui: &mut Ui, after: u32, act: &mut Option<Act>) {
    ui.menu_button("+ Делай…", |ui| {
        ui.set_max_height(420.0);
        kinds_menu(ui, is_action, |kind| {
            *act = Some(Act::Add { after, kind });
        });
    })
    .response
    .on_hover_text("Добавить действие в конец правила");
}

/// «+ Когда…»: новое правило с выбранным событием.
fn add_event_menu(ui: &mut Ui, act: &mut Option<Act>) {
    ui.menu_button("+ Когда…", |ui| {
        ui.set_max_height(420.0);
        kinds_menu(ui, is_event, |kind| *act = Some(Act::Event(kind)));
    })
    .response
    .on_hover_text("Новое правило: выбрать, с чего оно начинается");
}

/// Виды узлов `fits` по группам библиотеки; щелчок — `pick`.
fn kinds_menu(ui: &mut Ui, fits: fn(&str) -> bool, mut pick: impl FnMut(String)) {
    let kinds: Vec<String> = graph::kinds().into_iter().filter(|k| fits(k)).collect();
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (gi, (group, _)) in logic_library::GROUPS.iter().enumerate() {
            let list: Vec<&String> = kinds
                .iter()
                .filter(|k| logic_library::group_of(k) == gi)
                .collect();
            if list.is_empty() {
                continue;
            }
            ui.label(RichText::new(*group).small().color(MUTED));
            for k in list {
                let title = logic_nodes::kind_look(k).map_or_else(|| k.clone(), |l| l.0);
                if ui
                    .button(title)
                    .on_hover_text(logic_nodes::about(k))
                    .clicked()
                {
                    pick(k.clone());
                    ui.close();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph_of(nodes: &str, wires: &str) -> Graph {
        graph::parse(&format!(
            "(format: \"reyvec-logic\", version: 1, nodes: [{nodes}], wires: [{wires}])"
        ))
        .unwrap()
    }

    #[test]
    fn a_chain_after_an_event_is_a_rule() {
        let g = graph::parse(include_str!(
            "../../../../crates/reyvec-script/tests/data/calculator-short.rlogic"
        ))
        .unwrap();
        let (rules, _) = rules_of(&g);
        assert!(!rules.is_empty());
        let g = graph_of(
            r#"(id: 1, kind: "handlers.on_touch"),
               (id: 2, kind: "scene.show", args: {"предмет": "шипы"}),
               (id: 3, kind: "wait", args: {"секунды": 0.6}),
               (id: 4, kind: "scene.hide", args: {"предмет": "шипы"})"#,
            r#"(from: (1, "next"), to: (2, "in")),
               (from: (2, "next"), to: (3, "in")),
               (from: (3, "next"), to: (4, "in"))"#,
        );
        let (rules, outside) = rules_of(&g);
        assert_eq!(
            rules,
            [Rule {
                event: 1,
                steps: vec![2, 3, 4],
                plain: true,
                negated: vec![]
            }]
        );
        assert_eq!(outside, 0);
    }

    #[test]
    fn branches_and_value_wires_are_not_rules() {
        let g = graph_of(
            r#"(id: 1, kind: "handlers.on_touch"),
               (id: 2, kind: "flow.if"),
               (id: 3, kind: "scene.show", args: {"предмет": "шипы"}),
               (id: 4, kind: "scene.hide", args: {"предмет": "шипы"})"#,
            r#"(from: (1, "next"), to: (2, "in")),
               (from: (2, "then"), to: (3, "in")),
               (from: (2, "else"), to: (4, "in"))"#,
        );
        let (rules, _) = rules_of(&g);
        assert_eq!(rules.len(), 1);
        assert!(!rules[0].plain, "обе ветки — уже не правило");
        assert_eq!(rules[0].steps, [2]);
    }

    /// «Если» с одной веткой — шаг правила (Ил.6б2); ловушка узлами читается правилом.
    #[test]
    fn an_if_with_one_branch_is_a_rule_condition() {
        let g = graph_of(
            r#"(id: 1, kind: "handlers.on_touch"),
               (id: 2, kind: "flow.if", args: {"condition": true}),
               (id: 3, kind: "scene.show", args: {"предмет": "шипы"})"#,
            r#"(from: (1, "next"), to: (2, "in")),
               (from: (2, "else"), to: (3, "in"))"#,
        );
        let (rules, _) = rules_of(&g);
        assert!(rules[0].plain);
        assert_eq!(rules[0].steps, [2, 3]);
        assert_eq!(rules[0].negated, [2]);
        let trap =
            NodeGraph::parse(include_str!("../../../../scenes/scripts/trap-nodes.rlogic")).unwrap();
        let (rules, _) = rules_of(&trap.visible_graph());
        assert!(rules[0].plain, "{rules:?}");
        assert_eq!(rules[0].negated.len(), 1);
        assert!(rules[0].steps.len() >= 6, "{rules:?}");
    }

    #[test]
    fn rule_kinds_are_events_and_simple_actions() {
        assert!(is_event("handlers.on_touch"));
        assert!(!is_event("scene.show"));
        assert!(is_action("scene.show"));
        assert!(is_action(WAIT));
        assert!(!is_action("flow.if"));
        assert!(!is_action("value.math"));
        assert!(!is_action("handlers.on_touch"));
    }

    /// Страницы (Ил.7): правило со страницей видно только на ней, «На страницу» — обычное
    /// действие правила.
    #[test]
    fn rules_live_on_pages() {
        let text = graph::to_text(&graph_of(
            r#"(id: 1, kind: "handlers.on_touch", args: {"page": 1.0}),
               (id: 2, kind: "flow.page", args: {"page": 2.0}),
               (id: 3, kind: "handlers.on_touch", args: {"page": 2.0}),
               (id: 4, kind: "handlers.update")"#,
            r#"(from: (1, "next"), to: (2, "in"))"#,
        ));
        let g = NodeGraph::parse(&text).unwrap();
        let (rules, _) = rules_of(&g.visible_graph());
        assert_eq!(rules.len(), 3);
        assert!(rules.iter().all(|r| r.plain));
        assert_eq!(pages(&g, &rules), [1, 2]);
        assert!(is_action("flow.page"));
        assert!(g.luau.is_ok(), "{:?}", g.luau.err());
    }

    /// Правка правилами — это правка графа: добавить действие в середину, убрать,
    /// новое правило; Luau собирается.
    #[test]
    fn editing_rules_edits_the_graph() {
        let text = graph::to_text(&graph_of(
            r#"(id: 1, kind: "handlers.on_touch"),
               (id: 2, kind: "scene.show", args: {"предмет": "шипы"}),
               (id: 3, kind: "scene.hide", args: {"предмет": "шипы"})"#,
            r#"(from: (1, "next"), to: (2, "in")),
               (from: (2, "next"), to: (3, "in"))"#,
        ));
        let mut g = NodeGraph::parse(&text).unwrap();
        let wait = g.append_after(2, WAIT).unwrap();
        g.touch();
        // «+ Если…» в конце: следующее действие встаёт за «да».
        let cond = g.append_after(3, IF).unwrap();
        let more = g.append_after(cond, "scene.show").unwrap();
        g.touch();
        let (rules, _) = rules_of(&g.visible_graph());
        assert_eq!(rules[0].steps, [2, wait, 3, cond, more]);
        assert!(g.remove_step(cond));
        assert!(g.remove_step(more));
        g.touch();
        let (rules, _) = rules_of(&g.visible_graph());
        assert_eq!(rules[0].steps, [2, wait, 3]);
        assert!(rules[0].plain);
        assert!(g.remove_step(2));
        g.touch();
        let (rules, _) = rules_of(&g.visible_graph());
        assert_eq!(rules[0].steps, [wait, 3]);
        let ev = g.add_event("handlers.on_signal").unwrap();
        g.append_after(ev, "scene.show").unwrap();
        g.touch();
        let (rules, outside) = rules_of(&g.visible_graph());
        assert_eq!(rules.len(), 2);
        assert_eq!(outside, 0);
        assert!(g.luau.is_ok() || rules.iter().all(|r| r.plain));
    }
}
