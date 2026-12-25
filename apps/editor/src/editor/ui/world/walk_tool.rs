//! Инструмент «Пол» (Жн.21, клавиша Y): пол для ходьбы по щелчку (`walk` сцены) и
//! преграды на нём рисуют мышью прямо в окне сцены.
//!
//! Пола нет — протянуть мышью по пустому месту: прямоугольник становится полом. Пол
//! есть — такой же прямоугольник становится преградой (дырой в полу: стол, бочка).
//! Точки тянут мышью, двойной щелчок по краю добавляет точку, двойной щелчок по точке
//! убирает её (у преграды из трёх точек — всю преграду). Всё ложится в поле `walk`
//! файла сцены одним шагом истории на каждое движение.

use egui::{Color32, CursorIcon, Painter, Pos2, Rect, Response, Stroke, Ui, pos2, vec2};
use reyvec_scene::{SceneFile, WalkDesc};

use super::super::*;
use crate::editor::doc::{Change, Edit};
use crate::editor::ron_edit::num;
use crate::editor::viewport::View;

/// Насколько близко к точке или краю попасть мышью, точек интерфейса.
const GRAB: f32 = 8.0;
/// Меньше этого (единиц сцены) прямоугольник не рисуется: это был щелчок.
const MIN_SIDE: f64 = 0.04;

/// Какой многоугольник: пол или преграда с номером.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Poly {
    Area,
    Hole(usize),
}

/// Что тянут мышью.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Drag {
    /// Точку `index` многоугольника.
    Point(Poly, usize),
    /// Новый прямоугольник от точки сцены.
    Rect([f64; 2]),
}

/// Точки многоугольника `p`.
pub(crate) fn points(w: &WalkDesc, p: Poly) -> Vec<[f64; 2]> {
    let v = match p {
        Poly::Area => &w.area,
        Poly::Hole(i) => match w.holes.get(i) {
            Some(h) => h,
            None => return Vec::new(),
        },
    };
    v.iter().map(|q| [q.0, q.1]).collect()
}

fn set_points(w: &mut WalkDesc, p: Poly, pts: Vec<[f64; 2]>) {
    let v: Vec<(f64, f64)> = pts.into_iter().map(|q| (q[0], q[1])).collect();
    match p {
        Poly::Area => w.area = v,
        Poly::Hole(i) => {
            if let Some(h) = w.holes.get_mut(i) {
                *h = v;
            }
        }
    }
}

/// Все многоугольники: пол, потом преграды.
fn polys(w: &WalkDesc) -> Vec<Poly> {
    let mut out = Vec::new();
    if !w.area.is_empty() {
        out.push(Poly::Area);
    }
    out.extend((0..w.holes.len()).map(Poly::Hole));
    out
}

/// Прямоугольник по двум углам, против часовой.
pub(crate) fn rect(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let r = |v: f64| (v * 1000.0).round() / 1000.0;
    vec![
        [r(x0), r(y0)],
        [r(x1), r(y0)],
        [r(x1), r(y1)],
        [r(x0), r(y1)],
    ]
}

/// Новый прямоугольник: без пола — пол, с полом — преграда.
pub(crate) fn add_rect(w: &mut WalkDesc, a: [f64; 2], b: [f64; 2]) {
    let pts: Vec<(f64, f64)> = rect(a, b).into_iter().map(|q| (q[0], q[1])).collect();
    if w.area.is_empty() {
        w.area = pts;
    } else {
        w.holes.push(pts);
    }
}

/// Убрать точку; у многоугольника из трёх точек: преграда пропадает целиком, пол
/// остаётся (без пола ходить негде).
pub(crate) fn remove_point(w: &mut WalkDesc, p: Poly, i: usize) {
    let mut pts = points(w, p);
    if pts.len() > 3 {
        pts.remove(i);
        set_points(w, p, pts);
    } else if let Poly::Hole(h) = p {
        w.holes.remove(h);
    }
}

/// Добавить точку `at` после точки `i`.
pub(crate) fn insert_point(w: &mut WalkDesc, p: Poly, i: usize, at: [f64; 2]) {
    let mut pts = points(w, p);
    pts.insert(i + 1, at);
    set_points(w, p, pts);
}

/// Поле `walk` для файла сцены.
pub(crate) fn to_text(w: &WalkDesc) -> String {
    let list = |v: &[(f64, f64)]| {
        v.iter()
            .map(|q| format!("({}, {})", num(q.0), num(q.1)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut s = format!("(area: [{}]", list(&w.area));
    if !w.holes.is_empty() {
        let holes: Vec<String> = w.holes.iter().map(|h| format!("[{}]", list(h))).collect();
        s.push_str(&format!(", holes: [{}]", holes.join(", ")));
    }
    if (w.margin - WalkDesc::default().margin).abs() > 1e-9 {
        s.push_str(&format!(", margin: {}", num(w.margin)));
    }
    for (name, v) in [("near", w.near), ("far", w.far)] {
        if let Some(v) = v {
            s.push_str(&format!(", {name}: ({}, {})", num(v.0), num(v.1)));
        }
    }
    s.push(')');
    s
}

/// Точка под мышью.
fn hit_point(w: &WalkDesc, view: &View, m: Pos2) -> Option<(Poly, usize)> {
    polys(w).into_iter().find_map(|p| {
        points(w, p)
            .iter()
            .position(|q| view.to_ui(*q).distance(m) <= GRAB)
            .map(|i| (p, i))
    })
}

/// Край под мышью: многоугольник, номер точки, после которой край, и место на нём.
fn hit_edge(w: &WalkDesc, view: &View, m: Pos2) -> Option<(Poly, usize, [f64; 2])> {
    polys(w).into_iter().find_map(|p| {
        let pts = points(w, p);
        (0..pts.len()).find_map(|i| {
            let (a, b) = (view.to_ui(pts[i]), view.to_ui(pts[(i + 1) % pts.len()]));
            let ab = b - a;
            let t = ((m - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            let q = a + ab * t;
            (q.distance(m) <= GRAB).then(|| {
                let s = view.to_scene(q);
                (
                    p,
                    i,
                    [
                        (s[0] * 1000.0).round() / 1000.0,
                        (s[1] * 1000.0).round() / 1000.0,
                    ],
                )
            })
        })
    })
}

impl EditorUi {
    /// Инструмент «Пол» поверх сцены: рисунок пола и преград, ручки точек, правки мышью.
    pub(in crate::editor::ui) fn walk_view(
        &mut self,
        ui: &mut Ui,
        painter: &Painter,
        response: &Response,
        view: View,
        rect_ui: Rect,
        file: &SceneFile,
    ) {
        let base = file.walk.clone().unwrap_or_default();
        let mut w = base.clone();
        let pointer = response.hover_pos();
        let snap = |p: [f64; 2]| {
            [
                (p[0] * 1000.0).round() / 1000.0,
                (p[1] * 1000.0).round() / 1000.0,
            ]
        };

        // Правки мышью.
        let mut changed = false;
        let mut commit = false;
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            self.world.walk_drag = Some(match hit_point(&w, &view, from) {
                Some((p, i)) => Drag::Point(p, i),
                None => Drag::Rect(view.to_scene(from)),
            });
        }
        let released = response.drag_stopped_by(egui::PointerButton::Primary);
        if let (Some(drag), Some(m)) = (
            self.world.walk_drag.clone(),
            response.interact_pointer_pos(),
        ) {
            let at = snap(view.to_scene(m));
            match drag {
                Drag::Point(p, i) => {
                    let mut pts = points(&w, p);
                    if let Some(q) = pts.get_mut(i) {
                        *q = at;
                        set_points(&mut w, p, pts);
                        changed = true;
                    }
                    commit = released;
                }
                Drag::Rect(a) => {
                    let r = rect(a, at);
                    let poly: Vec<Pos2> = r.iter().map(|q| view.to_ui(*q)).collect();
                    painter.add(egui::Shape::closed_line(
                        poly,
                        Stroke::new(LINE_FOCUS, SELECT),
                    ));
                    if released
                        && (a[0] - at[0]).abs() > MIN_SIDE
                        && (a[1] - at[1]).abs() > MIN_SIDE
                    {
                        add_rect(&mut w, a, at);
                        changed = true;
                        commit = true;
                    }
                }
            }
        }
        if released {
            self.world.walk_drag = None;
        }
        if response.double_clicked()
            && let Some(m) = response.interact_pointer_pos()
        {
            if let Some((p, i)) = hit_point(&w, &view, m) {
                remove_point(&mut w, p, i);
                changed = true;
                commit = true;
            } else if let Some((p, i, at)) = hit_edge(&w, &view, m) {
                insert_point(&mut w, p, i, at);
                changed = true;
                commit = true;
            }
        }
        if changed && w != base {
            self.actions.push(Action::Edit {
                edit: Edit {
                    path: Vec::new(),
                    change: Change::Scene {
                        field: "walk",
                        value: to_text(&w),
                    },
                },
                commit,
            });
        } else if commit && self.world.walk_drag.is_none() {
            // Точку отпустили на прежнем месте: правка, которую уже видно, — в историю.
            self.actions.push(Action::EndEdit);
        }

        // Рисунок.
        let floor = Color32::from_rgb(90, 200, 120);
        let block = Color32::from_rgb(230, 90, 80);
        let hot = pointer.and_then(|m| hit_point(&w, &view, m));
        for p in polys(&w) {
            let pts: Vec<Pos2> = points(&w, p).iter().map(|q| view.to_ui(*q)).collect();
            let col = if p == Poly::Area { floor } else { block };
            painter.add(egui::Shape::convex_polygon(
                pts.clone(),
                col.gamma_multiply(0.12),
                Stroke::NONE,
            ));
            painter.add(egui::Shape::closed_line(
                pts.clone(),
                Stroke::new(LINE_FOCUS, col),
            ));
            for (i, q) in pts.iter().enumerate() {
                let r = if hot == Some((p, i)) { 6.0 } else { 4.0 };
                painter.circle(*q, r, Color32::WHITE, Stroke::new(LINE, col));
            }
        }
        let hint = if w.area.is_empty() {
            "Пол: протяни мышью прямоугольник — здесь можно ходить по щелчку"
        } else {
            "Пол: тяни точки · двойной щелчок по краю — точка, по точке — убрать · протяни по пустому — преграда"
        };
        let galley = painter.layout_no_wrap(
            hint.to_owned(),
            egui::FontId::proportional(FONT_SMALL),
            TEXT,
        );
        let at = pos2(rect_ui.left() + 12.0, rect_ui.bottom() - 34.0);
        painter.rect_filled(
            Rect::from_min_size(at - vec2(6.0, 4.0), galley.size() + vec2(12.0, 8.0)),
            RADIUS_M,
            Color32::from_black_alpha(170),
        );
        painter.galley(at, galley, TEXT);
        ui.ctx().set_cursor_icon(if hot.is_some() {
            CursorIcon::Grab
        } else {
            CursorIcon::Crosshair
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Жн.21: прямоугольник — сначала пол, потом преграда; точки добавляются и
    /// убираются; текст поля читается обратно тем же полом.
    #[test]
    fn floor_and_obstacles_are_drawn_by_rectangles() {
        let mut w = WalkDesc::default();
        add_rect(&mut w, [-1.0, -0.5], [1.0, 0.2]);
        add_rect(&mut w, [0.4, -0.2], [0.1, -0.4]);
        assert_eq!(w.area.len(), 4);
        assert_eq!(w.holes.len(), 1);
        assert_eq!(points(&w, Poly::Hole(0))[0], [0.1, -0.4]);
        insert_point(&mut w, Poly::Area, 1, [1.2, -0.1]);
        assert_eq!(points(&w, Poly::Area)[2], [1.2, -0.1]);
        remove_point(&mut w, Poly::Area, 2);
        assert_eq!(w.area.len(), 4);
        w.near = Some((-0.5, 1.2));
        let text = format!(
            "(format: \"reyvec-scene\", version: 1, walk: {}, nodes: [])",
            to_text(&w)
        );
        let back = SceneFile::parse(&text).unwrap().walk.unwrap();
        assert_eq!(back, w);
        // Преграда из трёх точек пропадает целиком; у пола последние три точки остаются.
        remove_point(&mut w, Poly::Hole(0), 0);
        assert_eq!(w.holes[0].len(), 3);
        remove_point(&mut w, Poly::Hole(0), 0);
        assert!(w.holes.is_empty());
        remove_point(&mut w, Poly::Area, 0);
        remove_point(&mut w, Poly::Area, 0);
        assert_eq!(w.area.len(), 3);
    }
}
