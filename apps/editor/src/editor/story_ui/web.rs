//! Паутина отношений (Сю.30): кто к кому как относится.
//!
//! Персонажи — круги с портретами, герой посередине. Отношение — стрелка от того, кто
//! относится, к тому, к кому: зелёная — хорошо, красная — плохо, серая — пока никак;
//! чем сильнее, тем толще. На стрелке — с чего начинается (`relations` в листе
//! персонажа) и куда может дойти, если сработают все события `relation.add`. Щелчок по
//! стрелке показывает справа, где в сюжете это отношение меняется, — щелчок по строке
//! открывает диалог. Щелчок по кругу открывает лист персонажа.

use std::collections::BTreeMap;

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};
use reyvec_story::{Node, Story, Value};

use super::super::theme::*;
use super::character::mix;
use super::{Item, StoryUi, muted, parse_hex, portrait, title_or_id};

/// Размер круга персонажа.
const FACE: f32 = 52.0;
/// Ширина правой колонки «где меняется».
const SIDE: f32 = 300.0;

/// Где меняется отношение.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Change {
    pub dialog: String,
    pub node: String,
    /// `relation.add` — на сколько, `relation.set` — какое станет.
    pub amount: i64,
    pub set: bool,
    /// Меняет модель (`Generate` с разрешённым `relation.*`): на сколько — не знаем.
    pub model: bool,
}

/// Отношение одного к другому.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Rel {
    /// С чего начинается (лист персонажа).
    pub start: i64,
    pub changes: Vec<Change>,
}

impl Rel {
    /// Куда дойдёт, если сработают все известные события по порядку файлов.
    pub(super) fn reach(&self) -> i64 {
        self.changes
            .iter()
            .filter(|c| !c.model)
            .fold(
                self.start,
                |v, c| if c.set { c.amount } else { v + c.amount },
            )
    }
}

fn text(v: Option<&Value>) -> Option<&str> {
    match v? {
        Value::Text(t) => Some(t),
        _ => None,
    }
}

fn num(v: Option<&Value>, or: i64) -> i64 {
    match v {
        Some(Value::Int(n)) => *n,
        Some(Value::Float(f)) => *f as i64,
        _ => or,
    }
}

/// Все отношения сюжета: (кто, к кому) → начало и где меняется.
pub(super) fn relations(s: &Story) -> BTreeMap<(String, String), Rel> {
    let mut out: BTreeMap<(String, String), Rel> = BTreeMap::new();
    for c in s.characters.values() {
        for (whom, n) in &c.relations {
            out.entry((c.id.clone(), whom.clone())).or_default().start = *n;
        }
    }
    let mut model: Vec<(String, Change)> = Vec::new();
    for d in s.dialogs.values() {
        for n in &d.nodes {
            match n {
                Node::Event { id, name, args, .. }
                    if name == "relation.add" || name == "relation.set" =>
                {
                    let (Some(who), Some(whom)) = (text(args.first()), text(args.get(1))) else {
                        continue;
                    };
                    let set = name == "relation.set";
                    out.entry((who.to_string(), whom.to_string()))
                        .or_default()
                        .changes
                        .push(Change {
                            dialog: d.id.clone(),
                            node: id.clone(),
                            amount: num(args.get(2), if set { 0 } else { 1 }),
                            set,
                            model: false,
                        });
                }
                Node::Generate {
                    id, who, allowed, ..
                } if allowed.iter().any(|a| a.starts_with("relation.")) => {
                    model.push((
                        who.clone(),
                        Change {
                            dialog: d.id.clone(),
                            node: id.clone(),
                            amount: 0,
                            set: false,
                            model: true,
                        },
                    ));
                }
                _ => {}
            }
        }
    }
    // Модель может поменять любое отношение того, кто говорит.
    for (who, ch) in model {
        for ((from, _), rel) in out.iter_mut() {
            if *from == who {
                rel.changes.push(ch.clone());
            }
        }
    }
    out
}

/// Цвет и толщина стрелки по силе отношения.
fn look(v: i64) -> (Color32, f32) {
    let color = match v.signum() {
        1 => GOOD,
        -1 => BAD,
        _ => MUTED,
    };
    (color, 1.5 + (v.unsigned_abs() as f32).min(5.0) * 0.8)
}

/// «+2», «−1», «0».
fn signed(v: i64) -> String {
    match v.signum() {
        1 => format!("+{v}"),
        -1 => format!("−{}", -v),
        _ => "0".into(),
    }
}

impl StoryUi {
    /// Паутина на всё место посередине.
    pub(super) fn web_view(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Паутина отношений")
                    .size(super::FONT_H2)
                    .color(TEXT),
            );
            ui.add_space(GAP_L);
            muted(
                ui,
                "Зелёная стрелка — хорошо, красная — плохо. Щелчок по стрелке — где меняется.",
            );
        });
        ui.add_space(GAP_M);
        let area = ui.available_rect_before_wrap();
        let map = Rect::from_min_max(area.min, Pos2::new(area.max.x - SIDE - GAP_L, area.max.y));
        let side = Rect::from_min_max(Pos2::new(map.max.x + GAP_L, area.min.y), area.max);
        let painter = ui.painter_at(map);
        painter.rect_filled(map, RADIUS_M, mix(CARD, BG, 0.5));

        let people: Vec<String> = self
            .story
            .characters
            .keys()
            .filter(|id| self.in_lens(&Item::Character((*id).clone())))
            .cloned()
            .collect();
        let rels = relations(&self.story);
        // Герой посередине, остальные по кругу.
        let center = map.center();
        let half = vec2(
            (map.width() / 2.0 - FACE).max(1.0),
            (map.height() / 2.0 - FACE).max(1.0),
        );
        let others: Vec<&String> = people.iter().filter(|p| *p != "hero").collect();
        let mut at: BTreeMap<String, Pos2> = BTreeMap::new();
        if people.iter().any(|p| p == "hero") {
            at.insert("hero".into(), center);
        }
        for (i, p) in others.iter().enumerate() {
            // Со сдвигом на полшага: двое встают слева и справа от героя, а не над ним.
            let t = std::f32::consts::TAU * (i as f32 + 0.5) / others.len().max(1) as f32
                - std::f32::consts::FRAC_PI_2;
            let pos = if others.len() == 1 && at.is_empty() {
                center
            } else {
                center + vec2(t.cos() * half.x, t.sin() * half.y) * 0.8
            };
            at.insert((*p).clone(), pos);
        }

        let pointer = ui.ctx().pointer_hover_pos();
        let clicked = ui.input(|i| i.pointer.primary_clicked());
        let mut hit: Option<(String, String)> = None;
        for ((from, to), rel) in &rels {
            let (Some(&a), Some(&b)) = (at.get(from), at.get(to)) else {
                continue;
            };
            let dir = (b - a).normalized();
            // Стрелки туда и обратно идут рядом, не друг по другу.
            let side_off = vec2(-dir.y, dir.x) * 7.0;
            let r = FACE / 2.0 + 6.0;
            let (p0, p1) = (a + dir * r + side_off, b - dir * r + side_off);
            let (color, width) = look(rel.start);
            let sel = self.web_sel.as_ref() == Some(&(from.clone(), to.clone()));
            let near = pointer.is_some_and(|p| dist_to_segment(p, p0, p1) < 8.0);
            let stroke = Stroke::new(
                width + if sel || near { 1.5 } else { 0.0 },
                if sel { ACCENT } else { color },
            );
            painter.line_segment([p0, p1], stroke);
            let n = vec2(-dir.y, dir.x);
            painter.add(egui::Shape::convex_polygon(
                vec![p1, p1 - dir * 11.0 + n * 5.5, p1 - dir * 11.0 - n * 5.5],
                stroke.color,
                Stroke::NONE,
            ));
            let label = if rel.changes.iter().any(|c| !c.model) {
                format!("{} → {}", signed(rel.start), signed(rel.reach()))
            } else {
                signed(rel.start)
            };
            let mid = p0 + (p1 - p0) * 0.55 + side_off * 1.6;
            let galley = painter.layout_no_wrap(label, FontId::proportional(FONT_SMALL), TEXT);
            let lr = Rect::from_center_size(mid, galley.size() + vec2(8.0, 4.0));
            painter.rect_filled(lr, RADIUS_S, BG);
            painter.galley(lr.center() - galley.size() / 2.0, galley, TEXT);
            if near || pointer.is_some_and(|p| lr.contains(p)) {
                hit = Some((from.clone(), to.clone()));
            }
        }
        let mut open = None;
        for (id, &c) in &at {
            let person = self.story.characters.get(id);
            let name = person.map_or_else(|| id.clone(), |p| title_or_id(&p.name, &p.id));
            let color = person.and_then(|p| parse_hex(&p.color)).unwrap_or(TEXT_DIM);
            let rect = Rect::from_center_size(c, Vec2::splat(FACE));
            let face = self.portraits.face(ui.ctx(), id, None);
            portrait::medallion(ui, rect, face, &name, color);
            painter.text(
                c + vec2(0.0, FACE / 2.0 + 10.0),
                Align2::CENTER_CENTER,
                &name,
                FontId::proportional(FONT_BODY),
                TEXT,
            );
            let r = ui.interact(
                rect,
                egui::Id::unique(("story-web-face", id.as_str())),
                Sense::click(),
            );
            if r.clicked() {
                open = Some(Item::Character(id.clone()));
            }
        }
        if at.is_empty() {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "Персонажей пока нет",
                FontId::proportional(FONT_BODY),
                MUTED,
            );
        } else if rels.is_empty() {
            painter.text(
                map.center_bottom() - vec2(0.0, GAP_XL),
                Align2::CENTER_CENTER,
                "Отношений пока нет: задайте их в листе персонажа или событием relation.add",
                FontId::proportional(FONT_SMALL),
                MUTED,
            );
        }
        if clicked && pointer.is_some_and(|p| map.contains(p)) && open.is_none() {
            self.web_sel = hit;
        }
        if open.is_none() {
            open = self.web_side(ui, side, &rels);
        }
        if let Some(item) = open {
            self.open(item, false);
        }
    }

    /// Правая колонка: где меняется выбранное отношение.
    fn web_side(
        &self,
        ui: &mut Ui,
        side: Rect,
        rels: &BTreeMap<(String, String), Rel>,
    ) -> Option<Item> {
        let mut s = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(side)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let name = |id: &str| {
            self.story
                .characters
                .get(id)
                .map_or_else(|| id.to_string(), |c| title_or_id(&c.name, &c.id))
        };
        let Some((from, to)) = &self.web_sel else {
            muted(
                &mut s,
                "Щёлкните по стрелке: здесь появится, где в сюжете это отношение меняется.",
            );
            return None;
        };
        let rel = rels.get(&(from.clone(), to.clone()))?;
        s.label(
            RichText::new(format!("{} → {}", name(from), name(to)))
                .color(TEXT)
                .size(FONT_BODY + 2.0),
        );
        muted(&mut s, &format!("В начале: {}", signed(rel.start)));
        s.add_space(GAP_M);
        if rel.changes.is_empty() {
            muted(&mut s, "Нигде в сюжете не меняется.");
        }
        let mut open = None;
        for c in &rel.changes {
            let what = if c.model {
                "может поменять модель".to_string()
            } else if c.set {
                format!("станет {}", signed(c.amount))
            } else {
                signed(c.amount)
            };
            let title = self
                .story
                .dialogs
                .get(&c.dialog)
                .map_or_else(|| c.dialog.clone(), |d| title_or_id(&d.title, &d.id));
            let r = s
                .add(
                    egui::Button::new(
                        RichText::new(format!("{what} · {title} #{}", c.node)).color(TEXT),
                    )
                    .frame(false),
                )
                .on_hover_text("Открыть диалог");
            if r.clicked() {
                open = Some(Item::Dialog(c.dialog.clone()));
            }
        }
        if rel.changes.iter().any(|c| !c.model) {
            s.add_space(GAP_M);
            muted(
                &mut s,
                &format!("Если сработает всё: {}", signed(rel.reach())),
            );
        }
        open
    }
}

/// Расстояние от точки до отрезка.
fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relations_of_example_start_and_change() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let rels = relations(&s);
        let k = &rels[&("kuznec".to_string(), "hero".to_string())];
        assert_eq!(k.start, -1);
        // Руда принесена: +3 (событие #dobree); модель в приветствии может поменять.
        assert!(
            k.changes
                .iter()
                .any(|c| c.dialog == "kuznec.ruda" && c.node == "dobree" && c.amount == 3)
        );
        assert!(
            k.changes
                .iter()
                .any(|c| c.model && c.dialog == "kuznec.privet")
        );
        assert_eq!(k.reach(), 2);
        assert_eq!(signed(-1), "−1");
        assert_eq!(signed(2), "+2");
        assert!(
            dist_to_segment(Pos2::new(5.0, 3.0), Pos2::ZERO, Pos2::new(10.0, 0.0)) - 3.0 < 1e-4
        );
    }
}
