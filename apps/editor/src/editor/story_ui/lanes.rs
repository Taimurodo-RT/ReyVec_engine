//! Дорожки задания (Сх.2): стадии слева направо, под каждой — кто на неё переводит,
//! цели и кто их засчитывает, условие и кто проверяет стадию. Первый столбец — кто даёт
//! задание, последний — чем оно кончается. Тупики (до стадии не дойти, дальше не двинуть)
//! подписаны красным.
//!
//! Скрипты разбираются по строкам: строка с `quest.stage("задание", "стадия")` переводит
//! на стадию, `quest.add("задание", "цель")` засчитывает цель, строка, где имя стадии стоит
//! в кавычках без перевода (`quest.stage("mech") == "otnesti"`), — проверка.

use std::path::PathBuf;

use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use reyvec_story::format::Value;
use reyvec_story::rename::{Kind, luau_lines};
use reyvec_story::{Node, Story};

use super::{Item, StoryOut, StoryUi, item_title};
use crate::editor::link::Link;
use crate::editor::story_refs::Script;
use crate::editor::theme::*;

/// Откуда что-то делается: карточка диалога или строка скрипта.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Src {
    Dialog(String, String),
    Script(PathBuf, usize),
}

/// Стадия на дорожке.
#[derive(Clone, Debug, Default)]
pub(super) struct Lane {
    pub stage: String,
    pub journal: String,
    /// Кто переводит задание на эту стадию.
    pub setters: Vec<Src>,
    /// Цели: текст, сколько, кто засчитывает.
    pub goals: Vec<(String, u32, Vec<Src>)>,
    pub done_when: String,
    /// Кто проверяет, что задание на этой стадии.
    pub checks: Vec<Src>,
    pub problems: Vec<String>,
}

/// Все дорожки задания.
#[derive(Clone, Debug, Default)]
pub(super) struct Lanes {
    pub starters: Vec<Src>,
    pub lanes: Vec<Lane>,
    pub completers: Vec<Src>,
    pub failers: Vec<Src>,
    /// Кто смотрит на задание вообще (`quest.mech.state`), без стадии.
    pub watchers: Vec<Src>,
    pub start_problem: Option<String>,
}

fn text_arg(args: &[Value], i: usize) -> Option<&str> {
    match args.get(i) {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

/// Вызов `name(` в строке и есть ли у него второй аргумент.
fn call_has_two_args(line: &str, name: &str) -> bool {
    let Some(at) = line.find(name) else {
        return false;
    };
    let rest = &line[at + name.len()..];
    let inner = rest.split(')').next().unwrap_or("");
    inner.contains(',')
}

pub(super) fn lanes(s: &Story, scripts: &[Script], qid: &str) -> Lanes {
    let Some(q) = s.quests.get(qid) else {
        return Lanes::default();
    };
    let mut out = Lanes {
        lanes: q
            .stages
            .iter()
            .map(|st| Lane {
                stage: st.id.clone(),
                journal: st.journal.clone(),
                goals: st
                    .goals
                    .iter()
                    .map(|g| (g.text.clone(), g.count, Vec::new()))
                    .collect(),
                done_when: st.done_when.clone(),
                ..Lane::default()
            })
            .collect(),
        ..Lanes::default()
    };
    let goal_at = |goal: &str| {
        q.stages
            .iter()
            .enumerate()
            .find_map(|(i, st)| st.goals.iter().position(|g| g.id == goal).map(|j| (i, j)))
    };
    let stage_at = |id: &str| q.stages.iter().position(|st| st.id == id);
    let quote = |id: &str| format!("\"{id}\"");
    // Диалоги.
    for d in s.dialogs.values() {
        for n in &d.nodes {
            let src = || Src::Dialog(d.id.clone(), n.id().to_string());
            match n {
                Node::Event { name, args, .. } if text_arg(args, 0) == Some(qid) => {
                    let second = text_arg(args, 1).unwrap_or("");
                    match name.as_str() {
                        "quest.start" => out.starters.push(src()),
                        "quest.complete" => out.completers.push(src()),
                        "quest.fail" => out.failers.push(src()),
                        "quest.stage" => {
                            if let Some(i) = stage_at(second) {
                                out.lanes[i].setters.push(src());
                            }
                        }
                        "quest.add" => {
                            if let Some((i, j)) = goal_at(second) {
                                out.lanes[i].goals[j].2.push(src());
                            }
                        }
                        _ => {}
                    }
                }
                Node::Check { when, .. } => classify_read(&mut out, q, qid, when, src()),
                Node::Line { choices, .. } => {
                    for c in choices {
                        classify_read(&mut out, q, qid, &c.when, src());
                    }
                }
                _ => {}
            }
        }
    }
    // Скрипты.
    for (path, text) in scripts {
        if !text.contains(qid) {
            continue;
        }
        let mut seen = std::collections::BTreeSet::new();
        for (line, code) in luau_lines(text, Kind::Quest, qid) {
            // Два имени в одной строке — одна строка.
            if !seen.insert(line) {
                continue;
            }
            // Комментарий — не действие.
            if code.starts_with("--") {
                continue;
            }
            let src = Src::Script(path.clone(), line);
            if code.contains("quest.start(") {
                out.starters.push(src);
            } else if code.contains("quest.complete(") {
                out.completers.push(src);
            } else if code.contains("quest.fail(") {
                out.failers.push(src);
            } else if code.contains("quest.add(") {
                let goal = q
                    .stages
                    .iter()
                    .flat_map(|st| &st.goals)
                    .find(|g| code.contains(&quote(&g.id)));
                if let Some((i, j)) = goal.and_then(|g| goal_at(&g.id)) {
                    out.lanes[i].goals[j].2.push(src);
                }
            } else {
                let stage = q.stages.iter().position(|st| code.contains(&quote(&st.id)));
                match stage {
                    Some(i) if call_has_two_args(&code, "quest.stage(") => {
                        out.lanes[i].setters.push(src);
                    }
                    Some(i) => out.lanes[i].checks.push(src),
                    None => out.watchers.push(src),
                }
            }
        }
    }
    // Тупики.
    // Задание с `start_on` начинает сам движок по событию сцены.
    if out.starters.is_empty() && q.start_on.is_none() {
        out.start_problem = Some("Задание никто не даёт (нет quest.start)".into());
    }
    for (i, st) in q.stages.iter().enumerate() {
        let reachable =
            i == 0 || q.stages.iter().any(|o| o.next == st.id) || !out.lanes[i].setters.is_empty();
        if !reachable {
            out.lanes[i]
                .problems
                .push("Сюда не дойти: ни одна стадия не ведёт сюда".into());
        }
        // Цель с `on` засчитывает сама сцена по сигналу предмета (9.14).
        let unclaimed: Vec<String> = out.lanes[i]
            .goals
            .iter()
            .zip(&st.goals)
            .filter(|((_, _, srcs), g)| srcs.is_empty() && g.on.is_none())
            .map(|(goal, _)| goal)
            .map(|(text, _, _)| format!("Цель «{text}» никто не засчитывает"))
            .collect();
        out.lanes[i].problems.extend(unclaimed);
        let has_goals = !st.goals.is_empty() || !st.done_when.trim().is_empty();
        let moves = if st.next.is_empty() {
            has_goals || !out.completers.is_empty() || !out.failers.is_empty()
        } else {
            has_goals || stage_at(&st.next).is_some_and(|n| !out.lanes[n].setters.is_empty())
        };
        if !moves {
            let what = if st.next.is_empty() {
                "Задание не завершить: нет целей, условия и quest.complete"
            } else {
                "Дальше не двинуть: нет целей, условия и перевода на следующую стадию"
            };
            out.lanes[i].problems.push(what.into());
        }
    }
    out
}

/// Условие читает задание: со стадией — проверка стадии, без — просто смотрит.
fn classify_read(out: &mut Lanes, q: &reyvec_story::Quest, qid: &str, when: &str, src: Src) {
    if !when.contains(&format!("quest.{qid}.")) {
        return;
    }
    match q
        .stages
        .iter()
        .position(|st| when.contains(&format!("\"{}\"", st.id)))
    {
        Some(i) => out.lanes[i].checks.push(src),
        None => out.watchers.push(src),
    }
}

/// Ширина столбца дорожки.
const LANE_W: f32 = 250.0;

impl StoryUi {
    fn src_label(&self, src: &Src) -> String {
        match src {
            Src::Dialog(d, n) => {
                format!("{} #{n}", item_title(&self.story, &Item::Dialog(d.clone())))
            }
            Src::Script(p, line) => {
                let rel = self
                    .loaded_for
                    .as_deref()
                    .and_then(|r| p.strip_prefix(r).ok())
                    .unwrap_or(p);
                format!("{}:{line}", rel.to_string_lossy().replace('\\', "/"))
            }
        }
    }

    /// Строки «откуда»: щелчок открывает диалог на карточке или скрипт на строке.
    fn src_rows(&mut self, ui: &mut Ui, caption: &str, srcs: &[Src], open: &mut Option<Src>) {
        if srcs.is_empty() {
            return;
        }
        ui.label(RichText::new(caption).color(MUTED).size(FONT_SMALL));
        for s in srcs {
            let color = match s {
                Src::Dialog(..) => TEXT,
                Src::Script(..) => KIND_SCRIPT,
            };
            let r = ui.add(
                egui::Button::new(
                    RichText::new(self.src_label(s))
                        .color(color)
                        .size(FONT_CHIP),
                )
                .frame(false)
                .wrap(),
            );
            if r.clicked() {
                *open = Some(s.clone());
            }
        }
    }

    fn lane_card(&mut self, ui: &mut Ui, add: impl FnOnce(&mut Self, &mut Ui)) {
        egui::Frame::NONE
            .fill(CARD)
            .stroke(egui::Stroke::new(LINE, BORDER))
            .corner_radius(RADIUS_M)
            .inner_margin(PAD_CARD)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(LANE_W - 2.0 * PAD_CARD.left as f32);
                    ui.spacing_mut().item_spacing.y = GAP_XS;
                    add(self, ui);
                });
            });
    }

    /// Дорожки задания `qid` на месте `ui`.
    pub(super) fn lanes_view(&mut self, ui: &mut Ui, qid: &str) {
        let l = lanes(&self.story, &self.scripts, qid);
        let Some(q) = self.story.quests.get(qid).cloned() else {
            return;
        };
        let mut open = None;
        egui::ScrollArea::both()
            .id_salt(("story-lanes", qid))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP_L;
                    // Начало.
                    self.lane_card(ui, |me, ui| {
                        ui.label(RichText::new("НАЧАЛО").color(MUTED).size(FONT_SMALL));
                        ui.label(RichText::new("Кто даёт задание").color(TEXT).strong());
                        if let Some(p) = &l.start_problem {
                            ui.label(RichText::new(p).color(BAD).size(FONT_SMALL));
                        }
                        me.src_rows(ui, "даёт", &l.starters, &mut open);
                        me.src_rows(ui, "смотрят на задание", &l.watchers, &mut open);
                    });
                    for (i, lane) in l.lanes.iter().enumerate() {
                        arrow(ui);
                        self.lane_card(ui, |me, ui| {
                            ui.label(
                                RichText::new(format!("СТАДИЯ {}  ·  {}", i + 1, lane.stage))
                                    .color(MUTED)
                                    .size(FONT_SMALL)
                                    .monospace(),
                            );
                            ui.add(
                                egui::Label::new(RichText::new(&lane.journal).color(TEXT)).wrap(),
                            );
                            for p in &lane.problems {
                                ui.horizontal(|ui| {
                                    super::mark(ui, "circle-exclamation-point", BAD);
                                    ui.label(RichText::new(p).color(BAD).size(FONT_SMALL));
                                });
                            }
                            ui.add_space(GAP_S);
                            me.src_rows(ui, "переводят сюда", &lane.setters, &mut open);
                            for (text, count, srcs) in &lane.goals {
                                ui.label(
                                    RichText::new(format!("цель: {text} × {count}"))
                                        .color(GOOD)
                                        .size(FONT_CHIP),
                                );
                                me.src_rows(ui, "засчитывают", srcs, &mut open);
                            }
                            if !lane.done_when.trim().is_empty() {
                                ui.label(
                                    RichText::new("готово, если").color(MUTED).size(FONT_SMALL),
                                );
                                ui.label(
                                    RichText::new(&lane.done_when)
                                        .monospace()
                                        .color(TEXT_DIM)
                                        .size(FONT_CHIP),
                                );
                            }
                            me.src_rows(ui, "проверяют стадию", &lane.checks, &mut open);
                        });
                    }
                    arrow(ui);
                    // Итог.
                    self.lane_card(ui, |me, ui| {
                        ui.label(RichText::new("ИТОГ").color(MUTED).size(FONT_SMALL));
                        ui.label(RichText::new("Чем кончается").color(TEXT).strong());
                        me.src_rows(ui, "завершают", &l.completers, &mut open);
                        me.src_rows(ui, "проваливают", &l.failers, &mut open);
                        if !q.fail_when.trim().is_empty() {
                            ui.label(RichText::new("провал, если").color(MUTED).size(FONT_SMALL));
                            ui.label(
                                RichText::new(&q.fail_when)
                                    .monospace()
                                    .color(TEXT_DIM)
                                    .size(FONT_CHIP),
                            );
                        }
                        if !q.rewards.is_empty() {
                            ui.label(RichText::new("награда").color(MUTED).size(FONT_SMALL));
                            for r in &q.rewards {
                                let what = match (&r.to, r.add) {
                                    (Some(v), _) => format!("{} = {}", r.var, value_text(v)),
                                    (None, Some(a)) => format!("{} += {a}", r.var),
                                    _ => r.var.clone(),
                                };
                                ui.label(
                                    RichText::new(what)
                                        .monospace()
                                        .color(TEXT_DIM)
                                        .size(FONT_CHIP),
                                );
                            }
                        }
                    });
                });
            });
        if ui.ctx().will_discard() {
            return;
        }
        match open {
            Some(Src::Dialog(d, n)) => {
                self.open(Item::Dialog(d), false);
                self.scroll_to = Some(n);
            }
            Some(Src::Script(p, line)) => self.out.push(StoryOut::Go(Link::line(p, line))),
            None => {}
        }
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Text(t) => format!("\"{t}\""),
        other => format!("{other:?}")
            .trim_start_matches("Number(")
            .trim_start_matches("Bool(")
            .trim_end_matches(')')
            .to_string(),
    }
}

/// Стрелка между столбцами.
fn arrow(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(18.0, 40.0), Sense::hover());
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        "→",
        egui::FontId::proportional(FONT_HEADING),
        MUTED,
    );
}

/// Для проверки: сколько чего нашлось у задания.
#[cfg(test)]
pub(super) fn counts(l: &Lanes) -> std::collections::BTreeMap<&'static str, usize> {
    let mut m = std::collections::BTreeMap::new();
    m.insert("starters", l.starters.len());
    m.insert("completers", l.completers.len());
    m.insert("watchers", l.watchers.len());
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_of_example_quest() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let kuznec = PathBuf::from("scenes/scripts/kuznec.luau");
        let ruda = PathBuf::from("scenes/scripts/ruda.luau");
        let scripts = vec![
            (
                kuznec.clone(),
                include_str!("../../../../../scenes/scripts/kuznec.luau").to_string(),
            ),
            (
                ruda.clone(),
                include_str!("../../../../../scenes/scripts/ruda.luau").to_string(),
            ),
        ];
        let l = lanes(&s, &scripts, "mech");
        assert_eq!(l.lanes.len(), 3);
        // Стадия «руда»: цель засчитывает скрипт куска руды.
        let goal = &l.lanes[0].goals[0];
        assert!(
            goal.2
                .iter()
                .any(|g| matches!(g, Src::Script(p, _) if *p == ruda)),
            "{goal:?}"
        );
        // Стадию «отнести» проверяют кузнец (скрипт) и выбор в приветствии.
        let checks = &l.lanes[1].checks;
        assert!(
            checks
                .iter()
                .any(|c| matches!(c, Src::Script(p, _) if *p == kuznec)),
            "{checks:?}"
        );
        assert!(
            checks
                .iter()
                .any(|c| matches!(c, Src::Dialog(d, _) if d == "kuznec.privet"))
        );
        // На «ждать» переводит диалог о руде.
        assert!(
            l.lanes[2]
                .setters
                .iter()
                .any(|c| matches!(c, Src::Dialog(d, n) if d == "kuznec.ruda" && n == "etap"))
        );
        // Задание даёт приветствие кузнеца.
        assert!(
            l.starters
                .iter()
                .any(|c| matches!(c, Src::Dialog(d, _) if d == "kuznec.privet")),
            "{l:?}"
        );
        assert!(l.start_problem.is_none());
        // «Ждать» — последняя стадия без целей; её закрывает ответ «Меч готов?» кузнецу.
        assert!(
            l.completers
                .iter()
                .any(|c| matches!(c, Src::Dialog(d, n) if d == "kuznec.privet" && n == "otdal")),
            "{l:?}"
        );
        assert!(l.lanes[2].problems.is_empty(), "{:?}", l.lanes[2].problems);
        assert!(l.lanes[0].problems.is_empty(), "{:?}", l.lanes[0].problems);
        assert!(l.lanes[1].problems.is_empty(), "{:?}", l.lanes[1].problems);
        assert!(counts(&l)["watchers"] > 0);
    }

    #[test]
    fn two_arg_call() {
        assert!(call_has_two_args(
            "quest.stage(\"mech\", \"zhdat\")",
            "quest.stage("
        ));
        assert!(!call_has_two_args(
            "if quest.stage(\"mech\") == \"otnesti\" then",
            "quest.stage("
        ));
    }
}
