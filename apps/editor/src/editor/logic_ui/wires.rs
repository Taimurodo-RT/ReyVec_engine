//! Провода (Л.3): «сигнал этого предмета → что сделать с другим». В сцене — стрелки с
//! подписью, в инспекторе — карточка «Провода» с выбором сигнала, цели и действия.
//!
//! Цель ищется так же, как в движке (`reyvec-scene/src/world/signals.rs`, `resolve`):
//! по имени среди всех предметов сцены, `./имя` — среди своих вложенных, по метке — все
//! предметы с ней. Провод без цели или с действием, которого цель не умеет, красный.

use std::collections::HashSet;

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, RichText, Shape, Stroke, Ui, vec2};
use reyvec_scene::{NodeDesc, SceneFile, Signal, WireAction, WireDesc};

use crate::editor::doc::{Change, Edit};
use crate::editor::geom::Placed;
use crate::editor::ron_edit::{num, string};
use crate::editor::theme::*;
use crate::editor::ui::{Action, FieldEdit, card, num_field};
use crate::editor::viewport::View;

/// Сигнал по-русски.
pub(crate) fn signal_title(s: Signal) -> &'static str {
    match s {
        Signal::Pressed => "нажата",
        Signal::Released => "отпущена",
        Signal::Touched => "коснулись",
        Signal::Entered => "вошёл в зону",
        Signal::Left => "вышел из зоны",
        Signal::Broken => "разбит",
        Signal::Timer => "таймер",
        Signal::Arrived => "доехала",
        Signal::Reached => "точка достигнута",
        Signal::Unlocked => "замок открыт",
        Signal::Locked => "замок закрыт",
        Signal::Opened => "открылась",
        Signal::Closed => "закрылась",
        Signal::Taken => "взяли",
        Signal::Flooded => "залило водой",
        Signal::Drained => "вода ушла",
        Signal::Used => "сделали действие места",
        Signal::Lit => "свет упал",
        Signal::Dark => "в тени",
        Signal::Ignited => "загорелся",
        Signal::Burnt => "сгорел",
        Signal::Melted => "растаял",
        Signal::Frozen => "замёрз",
        Signal::Soaked => "намок",
        Signal::Powered => "пошёл ток",
        Signal::Unpowered => "ток пропал",
    }
}

/// Какие сигналы шлёт предмет с такими деталями (их список идёт первым).
fn own_signals(n: &NodeDesc) -> Vec<Signal> {
    let mut out = Vec::new();
    if n.button.is_some() {
        out.extend([Signal::Pressed, Signal::Released]);
    }
    if n.zone.is_some() {
        out.extend([Signal::Entered, Signal::Left]);
    }
    if n.spot.is_some() {
        out.push(Signal::Used);
    }
    if n.light_sensor.is_some() {
        out.extend([Signal::Lit, Signal::Dark]);
    }
    if n.material.is_some() {
        out.extend([
            Signal::Ignited,
            Signal::Burnt,
            Signal::Melted,
            Signal::Frozen,
            Signal::Soaked,
            Signal::Powered,
            Signal::Unpowered,
        ]);
        if n.dummy.is_none() {
            out.push(Signal::Broken);
        }
    }
    if n.timer.is_some() {
        out.push(Signal::Timer);
    }
    if n.path.is_some() {
        out.push(Signal::Arrived);
    }
    if n.checkpoint.is_some() {
        out.push(Signal::Reached);
    }
    if n.counter.is_some() {
        out.extend([Signal::Unlocked, Signal::Locked]);
    }
    if n.door.is_some() {
        out.extend([Signal::Opened, Signal::Closed]);
    }
    if n.dummy.is_some() {
        out.push(Signal::Broken);
    }
    if n.body.is_some() {
        out.push(Signal::Taken);
    }
    out.push(Signal::Touched);
    out
}

pub(crate) const ACTIONS: [WireAction; 15] = [
    WireAction::Open,
    WireAction::Close,
    WireAction::Toggle,
    WireAction::Show,
    WireAction::Hide,
    WireAction::Signal,
    WireAction::Start,
    WireAction::Stop,
    WireAction::Count,
    WireAction::Uncount,
    WireAction::Reset,
    WireAction::Talk,
    WireAction::Enter,
    WireAction::Travel,
    WireAction::Play,
];

pub(crate) fn action_title(a: WireAction) -> &'static str {
    match a {
        WireAction::Open => "открыть",
        WireAction::Close => "закрыть",
        WireAction::Toggle => "переключить",
        WireAction::Show => "показать",
        WireAction::Hide => "спрятать",
        WireAction::Signal => "сказать скрипту",
        WireAction::Start => "поехать",
        WireAction::Stop => "встать",
        WireAction::Count => "плюс один",
        WireAction::Uncount => "минус один",
        WireAction::Reset => "сбросить",
        WireAction::Talk => "заговорить",
        WireAction::Enter => "войти",
        WireAction::Travel => "перейти",
        WireAction::Play => "сыграть звук",
    }
}

fn action_name(a: WireAction) -> &'static str {
    match a {
        WireAction::Open => "Open",
        WireAction::Close => "Close",
        WireAction::Toggle => "Toggle",
        WireAction::Show => "Show",
        WireAction::Hide => "Hide",
        WireAction::Signal => "Signal",
        WireAction::Start => "Start",
        WireAction::Stop => "Stop",
        WireAction::Count => "Count",
        WireAction::Uncount => "Uncount",
        WireAction::Reset => "Reset",
        WireAction::Talk => "Talk",
        WireAction::Enter => "Enter",
        WireAction::Travel => "Travel",
        WireAction::Play => "Play",
    }
}

/// Умеет ли предмет то, что требует действие.
fn can(n: &NodeDesc, a: WireAction) -> bool {
    match a.needs() {
        Some("door") => n.door.is_some(),
        Some("script") => n.has_script(),
        Some("path") => n.path.is_some() || n.pump.is_some(),
        Some("talk") => n.talk.is_some(),
        Some("exit") => n.exit.is_some(),
        Some("sound") => n.sound.is_some(),
        Some(_) => n.counter.is_some(),
        None => true,
    }
}

/// Что нужно цели для действия — по-русски.
fn need_title(a: WireAction) -> &'static str {
    match a.needs() {
        Some("door") => "дверью",
        Some("script") => "предметом со скриптом",
        Some("path") => "платформой по пути",
        Some("talk") => "предметом с разговором",
        Some("exit") => "выходом",
        Some("sound") => "предметом со звуком",
        Some(_) => "счётчиком-замком",
        None => "",
    }
}

/// Поле `wires` целиком; пусто — поле убрать.
pub(crate) fn wires_text(wires: &[WireDesc]) -> Option<String> {
    if wires.is_empty() {
        return None;
    }
    let items: Vec<String> = wires
        .iter()
        .map(|w| {
            let mut s = format!("(on: {}", w.on.name());
            if let Some(to) = &w.to {
                s += &format!(", to: {}", string(to));
            }
            if let Some(tag) = &w.tag {
                s += &format!(", tag: {}", string(tag));
            }
            s += &format!(", do: {}", action_name(w.action));
            if w.after > 0.0 {
                s += &format!(", after: {}", num(w.after));
            }
            s + ")"
        })
        .collect();
    Some(format!("[{}]", items.join(", ")))
}

/// Все предметы сцены со вложенными: путь и сам предмет.
pub(crate) fn all_nodes(file: &SceneFile) -> Vec<(Vec<usize>, &NodeDesc)> {
    fn walk<'a>(
        nodes: &'a [NodeDesc],
        at: &mut Vec<usize>,
        out: &mut Vec<(Vec<usize>, &'a NodeDesc)>,
    ) {
        for (i, n) in nodes.iter().enumerate() {
            at.push(i);
            out.push((at.clone(), n));
            walk(&n.children, at, out);
            at.pop();
        }
    }
    let mut out = Vec::new();
    walk(&file.nodes, &mut Vec::new(), &mut out);
    out
}

/// Пути предметов, на которые смотрит провод предмета `from`.
pub(crate) fn targets(file: &SceneFile, from: &[usize], w: &WireDesc) -> Vec<Vec<usize>> {
    let all = all_nodes(file);
    match (&w.to, &w.tag) {
        (Some(to), _) if to.starts_with("./") => all
            .into_iter()
            .filter(|(p, n)| p.len() > from.len() && p.starts_with(from) && n.name == to[2..])
            .map(|(p, _)| p)
            .collect(),
        (Some(to), _) => all
            .into_iter()
            .filter(|(_, n)| &n.name == to)
            .map(|(p, _)| p)
            .collect(),
        (None, Some(tag)) => all
            .into_iter()
            .filter(|(_, n)| n.tags.contains(tag))
            .map(|(p, _)| p)
            .collect(),
        (None, None) => Vec::new(),
    }
}

/// Что не так с проводом; `None` — всё хорошо.
pub(crate) fn problem(file: &SceneFile, from: &[usize], w: &WireDesc) -> Option<String> {
    let found = targets(file, from, w);
    if found.is_empty() {
        return Some(match (&w.to, &w.tag) {
            (Some(to), _) => format!("нет предмета «{to}»"),
            (_, Some(tag)) => format!("нет предметов с меткой «{tag}»"),
            _ => "не выбрана цель".into(),
        });
    }
    let bad = found
        .iter()
        .filter_map(|p| crate::editor::outline::node_at(file, p))
        .find(|n| !can(n, w.action))?;
    Some(format!(
        "«{}» должен быть {}, чтобы «{}»",
        bad.name,
        need_title(w.action),
        action_title(w.action)
    ))
}

/// Подпись провода: «нажата → открыть через 1 с».
fn label(w: &WireDesc) -> String {
    let mut s = format!("{} → {}", signal_title(w.on), action_title(w.action));
    if w.after > 0.0 {
        s += &format!(" через {} с", num(w.after));
    }
    s
}

/// Стрелка «откуда → куда»: подписи её проводов, есть ли среди них плохой, касается ли
/// выбранного.
type Pair = (Vec<usize>, Vec<usize>, Vec<String>, bool, bool);

/// Какие провода рисовать поверх сцены.
#[derive(Clone, Copy)]
pub(crate) struct Show<'a> {
    /// Выбранный предмет: его провода (к нему и от него) — яркие, с подписями.
    pub(crate) focus: Option<&'a [usize]>,
    /// Остальные провода — бледными линиями без подписей («Логика», ЛК.3); `false` — не
    /// рисовать их вовсе (другие вкладки).
    pub(crate) rest: bool,
    /// Мышь над сценой: подпись бледного провода видна, пока мышь рядом с ним.
    pub(crate) pointer: Option<Pos2>,
}

/// Мышь ближе этого (точек экрана) к дуге — провод «под мышью».
const NEAR: f32 = 10.0;

/// Мышь у дуги `a → b`?
fn near(a: Pos2, b: Pos2, m: Pos2) -> bool {
    (0..=24).any(|i| bend(a, b, i as f32 / 24.0).distance(m) < NEAR)
}

/// Стрелки проводов поверх сцены (`Show`: чьи яркие, рисовать ли остальные).
pub(crate) fn draw(
    painter: &egui::Painter,
    view: View,
    rect: Rect,
    file: &SceneFile,
    placed: &[Placed],
    hidden: &HashSet<Vec<usize>>,
    show: Show,
) {
    let only = show.focus;
    let painter = painter.with_clip_rect(rect);
    let at = |path: &[usize]| -> Option<Pos2> {
        let p = placed.iter().find(|p| p.path == path)?;
        if (1..=path.len()).any(|k| hidden.contains(&path[..k])) {
            return None;
        }
        Some(view.to_ui(p.own.center()))
    };
    let mut pairs: Vec<Pair> = Vec::new();
    for (from, n) in all_nodes(file) {
        if n.wires.is_empty() {
            continue;
        }
        let Some(a) = at(&from) else { continue };
        for w in &n.wires {
            let to = targets(file, &from, w);
            let mine = only.is_some_and(|sel| from == sel || to.iter().any(|t| t == sel));
            if !mine && !show.rest {
                continue;
            }
            let bad = problem(file, &from, w);
            let col = if bad.is_some() { BAD } else { ACCENT };
            if to.is_empty() {
                // Провод в никуда: короткий красный обрубок с подписью (видна всегда —
                // это ошибка).
                let b = a + vec2(40.0, -30.0);
                dashed(&painter, a, b, col);
                tag(
                    &painter,
                    b + vec2(4.0, 0.0),
                    &bad.unwrap_or_default(),
                    col,
                    Align2::LEFT_CENTER,
                );
                continue;
            }
            for t in to {
                let text = match &bad {
                    Some(p) => format!("{} · {p}", label(w)),
                    None => label(w),
                };
                let mine = only.is_some_and(|sel| from == sel || t == sel);
                match pairs
                    .iter_mut()
                    .find(|(f, t2, _, _, _)| *f == from && *t2 == t)
                {
                    Some(pair) => {
                        pair.2.push(text);
                        pair.3 |= bad.is_some();
                    }
                    None => pairs.push((from.clone(), t, vec![text], bad.is_some(), mine)),
                }
            }
        }
    }
    // Одна стрелка на пару «откуда → куда», подписи всех её проводов столбиком. Сначала
    // бледные, сверху — яркие и та, что под мышью, чтобы подписи не прятались под линиями.
    let mut labels: Vec<(Pos2, String, Color32)> = Vec::new();
    for (from, to, lines, bad, mine) in pairs {
        let (Some(a), Some(b)) = (at(&from), at(&to)) else {
            continue;
        };
        let col = if bad { BAD } else { ACCENT };
        let hovered = show.pointer.is_some_and(|m| near(a, b, m));
        if mine || hovered {
            arrow(&painter, a, b, col, 2.0);
            labels.push((bend(a, b, 0.5), lines.join("\n"), col));
        } else {
            arrow(&painter, a, b, col.gamma_multiply(0.35), 1.0);
        }
    }
    // Подписи не налезают друг на друга: занятое место сдвигает следующую ниже.
    let mut taken: Vec<Rect> = Vec::new();
    for (at, text, col) in labels {
        let size = tag_size(&painter, &text);
        let mut r = Align2::CENTER_CENTER.anchor_size(at, size);
        for _ in 0..16 {
            match taken.iter().find(|t| t.intersects(r)) {
                Some(t) => r = r.translate(vec2(0.0, t.bottom() - r.top() + 2.0)),
                None => break,
            }
        }
        taken.push(r);
        tag(&painter, r.center(), &text, col, Align2::CENTER_CENTER);
    }
}

/// Точка на дуге от `a` к `b` (дуга выгнута вверх, чтобы провода не сливались с полом).
fn bend(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    let d = (b - a).length();
    let c = a + (b - a) * 0.5 - vec2(0.0, (d * 0.25).clamp(20.0, 120.0));
    let u = 1.0 - t;
    Pos2::new(
        u * u * a.x + 2.0 * u * t * c.x + t * t * b.x,
        u * u * a.y + 2.0 * u * t * c.y + t * t * b.y,
    )
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, col: Color32, width: f32) {
    let pts: Vec<Pos2> = (0..=24).map(|i| bend(a, b, i as f32 / 24.0)).collect();
    p.add(Shape::line(pts.clone(), Stroke::new(width, col)));
    p.circle_filled(a, 1.5 + width, col);
    let end = pts[24];
    let dir = (end - pts[21]).normalized();
    let side = vec2(-dir.y, dir.x);
    let (len, half) = (4.0 + 3.0 * width, 2.0 + 1.5 * width);
    p.add(Shape::convex_polygon(
        vec![
            end,
            end - dir * len + side * half,
            end - dir * len - side * half,
        ],
        col,
        Stroke::NONE,
    ));
}

fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, col: Color32) {
    p.add(Shape::dashed_line(&[a, b], Stroke::new(2.0, col), 5.0, 4.0));
    p.circle_filled(a, 3.5, col);
}

/// Размер подписи провода с полями.
fn tag_size(p: &egui::Painter, text: &str) -> egui::Vec2 {
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(FONT_SMALL), TEXT);
    galley.size() + vec2(10.0, 4.0)
}

fn tag(p: &egui::Painter, at: Pos2, text: &str, col: Color32, align: Align2) {
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(FONT_SMALL), col);
    let r = align.anchor_size(at, galley.size()).expand2(vec2(5.0, 2.0));
    p.rect_filled(r, 4, Color32::from_black_alpha(190));
    p.galley(r.min + vec2(5.0, 2.0), galley, col);
}

/// Карточка «Провода» выбранного предмета: свои провода с правкой и входящие.
pub(crate) fn wires_card(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    file: &SceneFile,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let field = |value: Option<String>, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: Change::Field {
                field: "wires",
                value,
            },
        },
        commit,
    };
    let incoming: Vec<(String, &WireDesc)> = all_nodes(file)
        .into_iter()
        .filter(|(p, _)| p.as_slice() != path)
        .flat_map(|(p, n)| {
            n.wires
                .iter()
                .filter(move |w| targets(file, &p, w).iter().any(|t| t == path))
                .map(move |w| (n.name.clone(), w))
        })
        .collect();
    // Имена для выбора цели: все предметы сцены, свои вложенные — как «./имя».
    let mut names: Vec<String> = all_nodes(file)
        .into_iter()
        .filter(|(p, n)| p.as_slice() != path && !n.name.is_empty())
        .map(|(p, n)| {
            if p.len() > path.len() && p.starts_with(path) {
                format!("./{}", n.name)
            } else {
                n.name.clone()
            }
        })
        .collect();
    names.sort();
    names.dedup();
    let mut tags: Vec<String> = all_nodes(file)
        .into_iter()
        .flat_map(|(_, n)| n.tags.clone())
        .collect();
    tags.sort();
    tags.dedup();

    card(ui, "Провода", |ui| {
        let mut next: Option<(Vec<WireDesc>, bool)> = None;
        if node.wires.is_empty() {
            ui.label(
                RichText::new(
                    "Нет проводов. Провод: сигнал этого предмета → что сделать с другим.",
                )
                .small()
                .color(MUTED),
            );
        }
        let signals = own_signals(node);
        for (i, w) in node.wires.iter().enumerate() {
            let set = |w2: WireDesc| {
                let mut all = node.wires.clone();
                all[i] = w2;
                all
            };
            egui::Frame::NONE
                .fill(RAISED)
                .corner_radius(RADIUS_S)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    // Провод — фраза в две строки (панель узкая): «когда <сигнал> → <кому>»,
                    // ниже «<что> через N с».
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("когда").color(TEXT_DIM));
                        chip(ui, editing, KIND_SCRIPT, |ui| {
                            crate::editor::widgets::combo(("wire-on", path, i))
                                .selected_text(signal_title(w.on))
                                .width(96.0)
                                .height(520.0)
                                .show_ui(ui, |ui| {
                                    let rest =
                                        Signal::ALL.into_iter().filter(|s| !signals.contains(s));
                                    for (k, s) in signals.iter().copied().chain(rest).enumerate() {
                                        if k == signals.len() {
                                            ui.separator();
                                        }
                                        if ui.selectable_label(s == w.on, signal_title(s)).clicked()
                                            && s != w.on
                                        {
                                            next =
                                                Some((set(WireDesc { on: s, ..w.clone() }), true));
                                        }
                                    }
                                });
                        });
                        ui.label(RichText::new("→").color(TEXT_DIM));
                        let shown = match (&w.to, &w.tag) {
                            (Some(to), _) => to.clone(),
                            (None, Some(t)) => format!("все с меткой «{t}»"),
                            _ => "—".into(),
                        };
                        chip(ui, editing, SELECT, |ui| {
                            crate::editor::widgets::combo(("wire-to", path, i))
                                .selected_text(shown)
                                .width(100.0)
                                .show_ui(ui, |ui| {
                                    for n in &names {
                                        let on = w.to.as_deref() == Some(n.as_str());
                                        if ui.selectable_label(on, n).clicked() && !on {
                                            next = Some((
                                                set(WireDesc {
                                                    to: Some(n.clone()),
                                                    tag: None,
                                                    ..w.clone()
                                                }),
                                                true,
                                            ));
                                        }
                                    }
                                    if !tags.is_empty() {
                                        ui.separator();
                                    }
                                    for t in &tags {
                                        let on =
                                            w.to.is_none() && w.tag.as_deref() == Some(t.as_str());
                                        if ui
                                            .selectable_label(on, format!("все с меткой «{t}»"))
                                            .clicked()
                                            && !on
                                        {
                                            next = Some((
                                                set(WireDesc {
                                                    to: None,
                                                    tag: Some(t.clone()),
                                                    ..w.clone()
                                                }),
                                                true,
                                            ));
                                        }
                                    }
                                });
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(10.0);
                        ui.label(RichText::new("↳").color(TEXT_DIM));
                        let found = targets(file, path, w);
                        let fits = |a: WireAction| {
                            !found.is_empty()
                                && found
                                    .iter()
                                    .filter_map(|p| crate::editor::outline::node_at(file, p))
                                    .all(|n| can(n, a))
                        };
                        chip(ui, editing, ACCENT, |ui| {
                            crate::editor::widgets::combo(("wire-do", path, i))
                                .selected_text(action_title(w.action))
                                .width(96.0)
                                .height(440.0)
                                .show_ui(ui, |ui| {
                                    for a in ACTIONS {
                                        let ok = fits(a);
                                        let r = ui.add_enabled(
                                            ok || a == w.action,
                                            egui::Button::selectable(
                                                a == w.action,
                                                action_title(a),
                                            ),
                                        );
                                        let r = if ok {
                                            r
                                        } else {
                                            r.on_disabled_hover_text(format!(
                                                "Цель должна быть {}",
                                                need_title(a)
                                            ))
                                        };
                                        if r.clicked() && a != w.action {
                                            next = Some((
                                                set(WireDesc {
                                                    action: a,
                                                    ..w.clone()
                                                }),
                                                true,
                                            ));
                                        }
                                    }
                                });
                        });
                        ui.label(RichText::new("через").color(TEXT_DIM));
                        match num_field(ui, w.after, 0.01, None, " с", editing) {
                            Some(FieldEdit::Value(v, commit)) => {
                                next = Some((
                                    set(WireDesc {
                                        after: v.clamp(0.0, 600.0),
                                        ..w.clone()
                                    }),
                                    commit,
                                ));
                            }
                            Some(FieldEdit::End) => actions.push(Action::EndEdit),
                            None => {}
                        }
                        if crate::editor::widgets::cross(ui, editing, "Убрать провод").clicked()
                        {
                            let mut all = node.wires.clone();
                            all.remove(i);
                            next = Some((all, true));
                        }
                    });
                    if let Some(p) = problem(file, path, w) {
                        ui.label(RichText::new(p).small().color(BAD));
                    }
                });
            ui.add_space(GAP_S);
        }
        ui.add_enabled_ui(editing, |ui| {
            ui.menu_button("+ Провод", |ui| {
                ui.label(RichText::new("Кому:").small().color(MUTED));
                // Поиск по имени: в большой сцене предметов много, список длинный.
                let find = Id::unique(("wire-find", path));
                let mut query: String = ui.data(|d| d.get_temp(find)).unwrap_or_default();
                let r = ui.add(
                    crate::editor::widgets::line(&mut query)
                        .hint_text("найти")
                        .desired_width(180.0),
                );
                if !r.has_focus() && query.is_empty() {
                    r.request_focus();
                }
                ui.data_mut(|d| d.insert_temp(find, query.clone()));
                let query = query.to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for n in names.iter().filter(|n| n.to_lowercase().contains(&query)) {
                            if ui.button(n).clicked() {
                                ui.data_mut(|d| d.remove_temp::<String>(find));
                                let target = targets(
                                    file,
                                    path,
                                    &WireDesc {
                                        on: Signal::Touched,
                                        to: Some(n.clone()),
                                        tag: None,
                                        action: WireAction::Show,
                                        after: 0.0,
                                    },
                                );
                                let t = target
                                    .first()
                                    .and_then(|p| crate::editor::outline::node_at(file, p));
                                let w = WireDesc {
                                    on: signals[0],
                                    to: Some(n.clone()),
                                    tag: None,
                                    action: t.map_or(WireAction::Show, guess_action),
                                    after: 0.0,
                                };
                                let mut all = node.wires.clone();
                                all.push(w);
                                next = Some((all, true));
                            }
                        }
                    });
            });
        });
        if !incoming.is_empty() {
            ui.add_space(GAP_S);
            ui.label(RichText::new("Что на него действует").small().color(MUTED));
            for (from, w) in &incoming {
                ui.label(
                    RichText::new(format!("«{from}»: {}", label(w)))
                        .small()
                        .color(TEXT_DIM),
                );
            }
        }
        if let Some((w, commit)) = next
            && !ui.ctx().will_discard()
        {
            actions.push(field(wires_text(&w), commit));
        }
    });
}

/// Фишка фразы провода: выпадающий список, подкрашенный по смыслу (сигнал — лиловый,
/// предмет — синий, действие — оранжевый).
fn chip(ui: &mut Ui, editing: bool, color: Color32, add: impl FnOnce(&mut Ui)) {
    ui.add_enabled_ui(editing, |ui| {
        let v = ui.visuals_mut();
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.weak_bg_fill = color.gamma_multiply(0.18);
            w.bg_stroke = Stroke::new(1.0, color.gamma_multiply(0.5));
            w.fg_stroke.color = color;
        }
        add(ui);
    });
}

/// Самое вероятное действие для цели: дверь — открыть, платформа — поехать…
fn guess_action(n: &NodeDesc) -> WireAction {
    if n.talk.is_some() {
        WireAction::Talk
    } else if n.exit.is_some() {
        WireAction::Travel
    } else if n.door.is_some() {
        WireAction::Open
    } else if n.counter.is_some() {
        WireAction::Count
    } else if n.path.is_some() {
        WireAction::Start
    } else if n.has_script() {
        WireAction::Signal
    } else {
        WireAction::Show
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(nodes: &str) -> SceneFile {
        SceneFile::parse(&format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [{nodes}])"
        ))
        .expect("сцена читается")
    }

    #[test]
    fn wires_round_trip_and_targets_resolve() {
        let wires = vec![
            WireDesc {
                on: Signal::Pressed,
                to: Some("дверь".into()),
                tag: None,
                action: WireAction::Open,
                after: 0.0,
            },
            WireDesc {
                on: Signal::Released,
                to: Some("дверь".into()),
                tag: None,
                action: WireAction::Close,
                after: 1.5,
            },
            WireDesc {
                on: Signal::Pressed,
                to: None,
                tag: Some("лампы".into()),
                action: WireAction::Show,
                after: 0.0,
            },
        ];
        let text = wires_text(&wires).unwrap();
        let file = scene(&format!(
            "(name: \"плита\", button: (), wires: {text}), (name: \"дверь\", door: ()), \
             (name: \"л1\", tags: [\"лампы\"]), (name: \"л2\", tags: [\"лампы\"])"
        ));
        assert_eq!(file.nodes[0].wires, wires);
        assert_eq!(targets(&file, &[0], &wires[0]), vec![vec![1]]);
        assert_eq!(targets(&file, &[0], &wires[2]), vec![vec![2], vec![3]]);
        assert!(wires.iter().all(|w| problem(&file, &[0], w).is_none()));
        assert_eq!(wires_text(&[]), None);
    }

    #[test]
    fn bad_wires_are_explained() {
        let file = scene("(name: \"плита\", button: ()), (name: \"ящик\")");
        let w = |to: &str, action| WireDesc {
            on: Signal::Pressed,
            to: Some(to.into()),
            tag: None,
            action,
            after: 0.0,
        };
        assert_eq!(
            problem(&file, &[0], &w("нет", WireAction::Show)).unwrap(),
            "нет предмета «нет»"
        );
        let p = problem(&file, &[0], &w("ящик", WireAction::Open)).unwrap();
        assert!(p.contains("дверью"), "{p}");
        assert!(problem(&file, &[0], &w("ящик", WireAction::Hide)).is_none());
        // «./имя» — свой вложенный.
        let file = scene(
            "(name: \"щит\", wires: [(on: Touched, to: \"./свет\", do: Show)], children: [(name: \"свет\")])",
        );
        assert_eq!(
            targets(&file, &[0], &file.nodes[0].wires[0]),
            vec![vec![0, 0]]
        );
    }
}
