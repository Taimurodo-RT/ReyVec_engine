//! Карта сюжета (Сх.3): весь сюжет одним видом. Столбцы-группы слева направо — уровни,
//! скрипты, персонажи, диалоги, задания, переменные; стрелки — те же связи, что на схеме
//! вокруг заметки (Сх.1). Сверху — фильтры групп и поиск: найденное видно вместе с
//! соседями. Наведи на карточку — её связи подсвечены и подписаны; щелчок закрепляет
//! подсветку, двойной щелчок открывает заметку, скрипт или уровень.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, TextEdit, Ui, vec2};

use super::schema::{Edge, SNode, edges, kind_of};
use super::{Item, StoryOut, StoryUi, Wide, muted};
use crate::editor::link::Link;
use crate::editor::theme::*;

/// Группы карты по порядку столбцов (имя группы — как у карточки схемы).
const GROUPS: [(&str, &str); 9] = [
    ("заметка", "Заметки"),
    ("уровень", "Уровни"),
    ("предмет", "Предметы"),
    ("скрипт", "Скрипты"),
    ("персонаж", "Персонажи"),
    ("диалог", "Диалоги"),
    ("задание", "Задания"),
    ("место", "Места"),
    ("переменная", "Переменные"),
];
const NODE_W: f32 = 190.0;
const NODE_H: f32 = 40.0;
const COL_GAP: f32 = 80.0;
const ROW_GAP: f32 = 10.0;
const HEAD: f32 = 28.0;

/// Все узлы сюжета: и связанные, и одиночные.
pub(super) fn all_nodes(ui: &StoryUi, all: &[Edge]) -> BTreeSet<SNode> {
    let s = &ui.story;
    let mut out: BTreeSet<SNode> = BTreeSet::new();
    out.extend(
        s.characters
            .keys()
            .map(|k| SNode::Note(Item::Character(k.clone()))),
    );
    out.extend(
        s.dialogs
            .keys()
            .map(|k| SNode::Note(Item::Dialog(k.clone()))),
    );
    out.extend(s.quests.keys().map(|k| SNode::Note(Item::Quest(k.clone()))));
    out.extend(s.pages.keys().map(|k| SNode::Note(Item::Page(k.clone()))));
    out.extend(
        s.locations
            .keys()
            .map(|k| SNode::Note(Item::Location(k.clone()))),
    );
    out.extend(s.vars.keys().map(|k| SNode::Var(k.clone())));
    for e in all {
        out.insert(e.from.clone());
        out.insert(e.to.clone());
    }
    // «Мир» целиком и переводы на карте не нужны: переменные видны по одной.
    out.retain(|n| GROUPS.iter().any(|(g, _)| *g == kind_of(n).0));
    // Линза (Сю.28): заметки из её набора и то, что с ними соединено ребром (переменные).
    if ui.lens_set.is_some() {
        let seen = |n: &SNode| matches!(n, SNode::Note(i) if ui.in_lens(i));
        let near: BTreeSet<SNode> = all
            .iter()
            .filter_map(|e| match (seen(&e.from), seen(&e.to)) {
                (true, false) => Some(e.to.clone()),
                (false, true) => Some(e.from.clone()),
                _ => None,
            })
            .filter(|n| !matches!(n, SNode::Note(_)))
            .collect();
        out.retain(|n| seen(n) || near.contains(n));
    }
    out
}

/// Что видно: группы не скрыты; при поиске — найденное и его соседи.
pub(super) fn visible(
    nodes: &BTreeSet<SNode>,
    all: &[Edge],
    hidden: &BTreeSet<&'static str>,
    find: &str,
    title: impl Fn(&SNode) -> String,
) -> BTreeSet<SNode> {
    let shown: BTreeSet<SNode> = nodes
        .iter()
        .filter(|n| !hidden.contains(kind_of(n).0))
        .cloned()
        .collect();
    let q = find.trim().to_lowercase();
    if q.is_empty() {
        return shown;
    }
    let hit: BTreeSet<SNode> = shown
        .iter()
        .filter(|n| {
            title(n).to_lowercase().contains(&q) || format!("{n:?}").to_lowercase().contains(&q)
        })
        .cloned()
        .collect();
    let mut out = hit.clone();
    for e in all {
        if hit.contains(&e.from) && shown.contains(&e.to) {
            out.insert(e.to.clone());
        }
        if hit.contains(&e.to) && shown.contains(&e.from) {
            out.insert(e.from.clone());
        }
    }
    out
}

impl StoryUi {
    /// Карта сюжета посередине.
    pub(super) fn map_view(&mut self, ui: &mut Ui) {
        let all = edges(&self.story, &self.scripts, &self.levels, &self.talkers);
        let nodes = all_nodes(self, &all);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Карта сюжета")
                    .size(FONT_HEADING + 4.0)
                    .color(TEXT),
            );
            ui.add_space(GAP_XL);
            for (g, name) in GROUPS {
                let n = nodes.iter().filter(|n| kind_of(n).0 == g).count();
                let on = !self.map_hidden.contains(g);
                let color = kind_of_group(g);
                let text =
                    RichText::new(format!("{name} {n}")).color(if on { color } else { MUTED });
                if ui
                    .selectable_label(on, text)
                    .on_hover_text("Показать или скрыть группу")
                    .clicked()
                {
                    if on {
                        self.map_hidden.insert(g);
                    } else {
                        self.map_hidden.remove(g);
                    }
                }
            }
            ui.add_space(GAP_XL);
            ui.add(
                TextEdit::singleline(&mut self.map_find)
                    .hint_text("Найти на карте")
                    .desired_width(180.0),
            );
            if ui.button("Закрыть").clicked() {
                self.wide = Wide::Off;
            }
        });
        ui.label(
            RichText::new(
                "Наведи на карточку — видно её связи. Щелчок закрепляет подсветку, двойной щелчок открывает.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let titles: BTreeMap<SNode, String> = nodes
            .iter()
            .map(|n| (n.clone(), self.node_title(n)))
            .collect();
        let shown = visible(&nodes, &all, &self.map_hidden, &self.map_find, |n| {
            titles.get(n).cloned().unwrap_or_default()
        });
        if shown.is_empty() {
            muted(ui, "Ничего не видно: включите группы или измените поиск.");
            return;
        }
        // Столбцы: только непустые группы.
        let mut columns: Vec<(&str, Vec<SNode>)> = Vec::new();
        for (g, name) in GROUPS {
            let mut list: Vec<SNode> = shown
                .iter()
                .filter(|n| kind_of(n).0 == g)
                .cloned()
                .collect();
            list.sort_by_key(|n| titles.get(n).cloned().unwrap_or_default().to_lowercase());
            if !list.is_empty() {
                columns.push((name, list));
            }
        }
        let tallest = columns.iter().map(|(_, l)| l.len()).max().unwrap_or(1) as f32;
        // Всё по ширине: мельче, но не меньше 0.6 (дальше — прокрутка).
        let full_w = columns.len() as f32 * (NODE_W + COL_GAP) - COL_GAP + 20.0;
        let k = (ui.available_width() / full_w).clamp(0.6, 1.0);
        let (node_w, node_h, col_gap, row_gap, head) =
            (NODE_W * k, NODE_H * k, COL_GAP * k, ROW_GAP * k, HEAD * k);
        let world = vec2(
            columns.len() as f32 * (node_w + col_gap) - col_gap + 20.0,
            head + tallest * (node_h + row_gap) + 20.0,
        );
        let selected = self.map_hover.clone();
        let mut hovered = None;
        let mut clicked = None;
        let mut opened = None;
        egui::ScrollArea::both()
            .id_salt("story-map")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(world, Sense::hover());
                let painter = ui.painter_at(rect.expand(2.0));
                let mut place: BTreeMap<SNode, Rect> = BTreeMap::new();
                for (ci, (name, list)) in columns.iter().enumerate() {
                    let x = rect.min.x + 10.0 + ci as f32 * (node_w + col_gap);
                    painter.text(
                        Pos2::new(x, rect.min.y + 4.0),
                        egui::Align2::LEFT_TOP,
                        format!("{name} · {}", list.len()),
                        FontId::proportional(FONT_BODY * k.max(0.8)),
                        TEXT_DIM,
                    );
                    for (i, n) in list.iter().enumerate() {
                        let y = rect.min.y + head + i as f32 * (node_h + row_gap);
                        place.insert(
                            n.clone(),
                            Rect::from_min_size(Pos2::new(x, y), vec2(node_w, node_h)),
                        );
                    }
                }
                // Сначала нажатия: подсветку видно в том же кадре.
                let mut resp = Vec::new();
                for (n, r) in &place {
                    let rr = ui.interact(
                        *r,
                        egui::Id::unique(("story-map-node", format!("{n:?}"))),
                        Sense::click(),
                    );
                    if rr.hovered() {
                        hovered = Some(n.clone());
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if rr.double_clicked() {
                        opened = Some(n.clone());
                    } else if rr.clicked() {
                        clicked = Some(n.clone());
                    }
                    resp.push((n.clone(), *r));
                }
                let focus = hovered.clone().or(selected.clone());
                let near: BTreeSet<SNode> = match &focus {
                    Some(f) => all
                        .iter()
                        .filter_map(|e| {
                            if e.from == *f {
                                Some(e.to.clone())
                            } else if e.to == *f {
                                Some(e.from.clone())
                            } else {
                                None
                            }
                        })
                        .chain(std::iter::once(f.clone()))
                        .collect(),
                    None => BTreeSet::new(),
                };
                // Одинаковые связи — одной стрелкой.
                let mut merged: BTreeMap<(SNode, SNode), BTreeSet<String>> = BTreeMap::new();
                for e in &all {
                    if place.contains_key(&e.from) && place.contains_key(&e.to) {
                        merged
                            .entry((e.from.clone(), e.to.clone()))
                            .or_default()
                            .insert(e.what.clone());
                    }
                }
                let mut labels = Vec::new();
                for ((a, b), what) in &merged {
                    let (ra, rb) = (place[a], place[b]);
                    let lit = focus.as_ref().is_some_and(|f| f == a || f == b);
                    let color = if lit {
                        ACCENT
                    } else if focus.is_some() {
                        Color32::from_rgba_unmultiplied(70, 76, 92, 70)
                    } else {
                        BORDER_STRONG
                    };
                    let (p0, p1) = if (ra.center().x - rb.center().x).abs() < 1.0 {
                        // Внутри одного столбца — дугой справа.
                        (ra.right_center(), rb.right_center())
                    } else if ra.center().x < rb.center().x {
                        (ra.right_center(), rb.left_center())
                    } else {
                        (ra.left_center(), rb.right_center())
                    };
                    let same = (ra.center().x - rb.center().x).abs() < 1.0;
                    let dx = if same {
                        40.0
                    } else {
                        ((p1.x - p0.x) * 0.5).abs().max(20.0)
                    };
                    let sign = if same || p1.x >= p0.x { 1.0 } else { -1.0 };
                    let c1 = p0 + vec2(dx * sign, 0.0);
                    let c2 = if same {
                        p1 + vec2(dx, 0.0)
                    } else {
                        p1 - vec2(dx * sign, 0.0)
                    };
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        [p0, c1, c2, p1],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(if lit { 1.8 } else { 1.0 }, color),
                    ));
                    let back = if same {
                        vec2(6.0, 0.0)
                    } else {
                        vec2(-6.0 * sign, 0.0)
                    };
                    painter.add(egui::Shape::convex_polygon(
                        vec![p1, p1 + back + vec2(0.0, -3.5), p1 + back + vec2(0.0, 3.5)],
                        color,
                        Stroke::NONE,
                    ));
                    if lit {
                        let mid = Pos2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
                        labels.push((mid, what.iter().cloned().collect::<Vec<_>>().join(", ")));
                    }
                }
                for (n, r) in &resp {
                    let (kind, color) = kind_of(n);
                    let dim = focus.is_some() && !near.contains(n);
                    let on = focus.as_ref() == Some(n);
                    painter.rect_filled(*r, RADIUS_S, if on { HOVER } else { CARD });
                    painter.rect_stroke(
                        *r,
                        RADIUS_S,
                        Stroke::new(
                            if on { LINE_FOCUS } else { LINE },
                            if on { color } else { BORDER_STRONG },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.rect_filled(
                        Rect::from_min_size(r.min, vec2(3.0, r.height())),
                        RADIUS_S,
                        color,
                    );
                    let clip = painter.with_clip_rect(r.shrink(2.0));
                    let fade = |c: Color32| if dim { c.gamma_multiply(0.35) } else { c };
                    clip.text(
                        r.min + vec2(8.0, 4.0) * k,
                        egui::Align2::LEFT_TOP,
                        kind,
                        FontId::proportional((10.5 * k).max(8.0)),
                        fade(color),
                    );
                    clip.text(
                        Pos2::new(r.min.x + 8.0 * k, r.max.y - 5.0 * k),
                        egui::Align2::LEFT_BOTTOM,
                        titles.get(n).map_or("", String::as_str),
                        FontId::proportional((FONT_BODY * k).max(9.0)),
                        fade(TEXT),
                    );
                }
                for (mid, text) in labels {
                    let g = painter.layout_no_wrap(text, FontId::proportional(FONT_SMALL), TEXT);
                    let bg = Rect::from_center_size(mid, g.size() + vec2(8.0, 3.0));
                    painter.rect_filled(bg, RADIUS_S, BG);
                    painter.rect_stroke(
                        bg,
                        RADIUS_S,
                        Stroke::new(LINE, ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(bg.min + vec2(4.0, 1.5), g, TEXT);
                }
            });
        if ui.ctx().will_discard() {
            return;
        }
        if let Some(n) = clicked {
            self.map_hover = if selected.as_ref() == Some(&n) {
                None
            } else {
                Some(n)
            };
        }
        if let Some(n) = opened {
            self.wide = Wide::Off;
            match n {
                SNode::Note(it) => self.open(it, false),
                SNode::Var(_) => self.open(Item::Vars, false),
                SNode::Script(p) => self.out.push(StoryOut::Go(Link::file(p))),
                SNode::Level(p) => self.out.push(StoryOut::Go(Link::file(p))),
                SNode::Npc(p, who) => self.out.push(StoryOut::Go(Link::named(p, who))),
            }
        }
    }
}

fn kind_of_group(g: &str) -> Color32 {
    match g {
        "уровень" => KIND_PLAYER,
        "скрипт" => KIND_SCRIPT,
        "предмет" => FILE_SHAPE,
        "персонаж" => ACCENT,
        "диалог" => Color32::from_rgb(201, 74, 74),
        "задание" => Color32::from_rgb(63, 166, 107),
        "заметка" => TEXT_DIM,
        "место" => super::schema::PLACE,
        _ => SELECT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_story::Story;

    #[test]
    fn map_has_every_note_and_search_keeps_neighbours() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let mut ui = StoryUi::default();
        ui.story = s;
        let all = edges(&ui.story, &[], &BTreeMap::new(), &[]);
        let nodes = all_nodes(&ui, &all);
        for k in ui.story.dialogs.keys() {
            assert!(nodes.contains(&SNode::Note(Item::Dialog(k.clone()))), "{k}");
        }
        assert!(nodes.iter().any(|n| matches!(n, SNode::Var(_))));
        let title = |n: &SNode| format!("{n:?}");
        // Поиск по заданию: видны задание и его соседи, но не всё.
        let found = visible(&nodes, &all, &BTreeSet::new(), "mech", title);
        assert!(found.contains(&SNode::Note(Item::Quest("mech".into()))));
        assert!(found.len() < nodes.len());
        // Скрытая группа не видна.
        let hidden: BTreeSet<&str> = ["переменная"].into();
        let no_vars = visible(&nodes, &all, &hidden, "", title);
        assert!(!no_vars.iter().any(|n| matches!(n, SNode::Var(_))));
    }
}
