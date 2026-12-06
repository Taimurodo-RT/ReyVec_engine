//! Значки проводника, нарисованные линиями (их берут и другие вкладки).

use super::*;

pub(super) fn paint_folder(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let body = Rect::from_center_size(c + vec2(0.0, 1.0 * s), vec2(16.0 * s, 11.0 * s));
    let tab = Rect::from_min_size(body.min - vec2(0.0, 2.5 * s), vec2(7.0 * s, 3.5 * s));
    p.rect_filled(tab, (1.5 * s) as u8, color.gamma_multiply(0.75));
    p.rect_filled(body, (2.0 * s) as u8, color);
}

pub(crate) fn chevron(p: &egui::Painter, c: Pos2, open: bool) {
    let s = Stroke::new(1.3, MUTED);
    let pts = if open {
        [
            c + vec2(-4.0, -2.0),
            c + vec2(0.0, 2.0),
            c + vec2(4.0, -2.0),
        ]
    } else {
        [
            c + vec2(-2.0, -4.0),
            c + vec2(2.0, 0.0),
            c + vec2(-2.0, 4.0),
        ]
    };
    p.line(pts.to_vec(), s);
}

/// Значки кнопок проводника (рисуются линиями, без картинок).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Glyph {
    Back,
    Forward,
    Up,
    Refresh,
    Search,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    Undo,
    Redo,
    Folder,
    Tiles,
    List,
    /// Новый файл: лист с плюсом.
    NewFile,
    /// Перенести сюда: стрелка вниз в лоток.
    Import,
    #[allow(dead_code)] // «Интерфейс» перешёл на значки Lucide (И.14в, `icons.rs`)
    Down,
    #[allow(dead_code)] // «Интерфейс» перешёл на значки Lucide (И.14в, `icons.rs`)
    Plus,
    Close,
    /// Настройки: шестерёнка.
    #[allow(dead_code)] // «Интерфейс» перешёл на значки Lucide (И.14в, `icons.rs`)
    Gear,
}

pub(crate) fn paint_glyph(p: &egui::Painter, c: Pos2, g: Glyph, color: Color32) {
    let s = Stroke::new(1.4, color);
    let v = |x: f32, y: f32| c + vec2(x, y);
    match g {
        Glyph::Back | Glyph::Forward | Glyph::Up | Glyph::Down => {
            let (tip, a, b, tail) = match g {
                Glyph::Back => (v(-6.0, 0.0), v(-1.0, -5.0), v(-1.0, 5.0), v(6.0, 0.0)),
                Glyph::Forward => (v(6.0, 0.0), v(1.0, -5.0), v(1.0, 5.0), v(-6.0, 0.0)),
                Glyph::Down => (v(0.0, 6.0), v(-5.0, 1.0), v(5.0, 1.0), v(0.0, -6.0)),
                _ => (v(0.0, -6.0), v(-5.0, -1.0), v(5.0, -1.0), v(0.0, 6.0)),
            };
            p.line_segment([tail, tip], s);
            p.line(vec![a, tip, b], s);
        }
        Glyph::Refresh => {
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let t = 0.5 + i as f32 / 20.0 * 5.0;
                    c + vec2(t.cos(), t.sin()) * 5.5
                })
                .collect();
            let end = *pts.last().unwrap_or(&c);
            p.line(pts, s);
            p.line(vec![end + vec2(-3.5, -1.0), end, end + vec2(0.5, -3.8)], s);
        }
        Glyph::Search => {
            p.circle_stroke(v(-1.5, -1.5), 4.5, s);
            p.line_segment([v(2.0, 2.0), v(6.0, 6.0)], s);
        }
        Glyph::Cut => {
            p.circle_stroke(v(-3.5, 4.0), 2.3, s);
            p.circle_stroke(v(3.5, 4.0), 2.3, s);
            p.line_segment([v(-2.2, 2.0), v(4.0, -6.0)], s);
            p.line_segment([v(2.2, 2.0), v(-4.0, -6.0)], s);
        }
        Glyph::Copy => {
            p.rect_stroke(
                Rect::from_min_size(v(-6.0, -6.0), vec2(8.5, 9.5)),
                2,
                s,
                egui::StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_size(v(-2.5, -2.5), vec2(8.5, 9.5)),
                2,
                s,
                egui::StrokeKind::Middle,
            );
        }
        Glyph::Paste => {
            p.rect_stroke(
                Rect::from_min_size(v(-5.5, -5.0), vec2(11.0, 12.0)),
                2,
                s,
                egui::StrokeKind::Middle,
            );
            p.rect_filled(Rect::from_min_size(v(-2.5, -7.0), vec2(5.0, 3.0)), 1, color);
        }
        Glyph::Rename => {
            p.line_segment([v(-5.0, 5.0), v(4.0, -4.0)], Stroke::new(2.2, color));
            p.line_segment([v(-6.0, 6.5), v(6.0, 6.5)], s);
        }
        Glyph::Trash => {
            p.line_segment([v(-6.0, -4.0), v(6.0, -4.0)], s);
            p.line_segment([v(-2.0, -6.0), v(2.0, -6.0)], s);
            p.line(
                vec![v(-4.5, -4.0), v(-3.5, 6.0), v(3.5, 6.0), v(4.5, -4.0)],
                s,
            );
        }
        Glyph::Undo => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = -1.6 + i as f32 / 16.0 * 3.2;
                    c + vec2(t.sin() * 5.0 + 1.0, -t.cos() * 4.5 + 1.0)
                })
                .collect();
            p.line(pts, s);
            p.line(vec![v(-6.0, -6.0), v(-3.0, -3.5), v(-6.5, -1.5)], s);
        }
        Glyph::Redo => {
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = -1.6 + i as f32 / 16.0 * 3.2;
                    c + vec2(-(t.sin() * 5.0 + 1.0), -t.cos() * 4.5 + 1.0)
                })
                .collect();
            p.line(pts, s);
            p.line(vec![v(6.0, -6.0), v(3.0, -3.5), v(6.5, -1.5)], s);
        }
        Glyph::Folder => paint_folder(p, c, 0.85, color),
        Glyph::NewFile => {
            p.line(
                vec![
                    v(2.0, -7.0),
                    v(-5.5, -7.0),
                    v(-5.5, 7.0),
                    v(5.5, 7.0),
                    v(5.5, -3.5),
                    v(2.0, -7.0),
                    v(2.0, -3.5),
                    v(5.5, -3.5),
                ],
                s,
            );
            p.line_segment([v(-3.0, 2.5), v(3.0, 2.5)], s);
            p.line_segment([v(0.0, -0.5), v(0.0, 5.5)], s);
        }
        Glyph::Import => {
            p.line_segment([v(0.0, -7.0), v(0.0, 2.5)], s);
            p.line(vec![v(-3.5, -1.0), v(0.0, 2.5), v(3.5, -1.0)], s);
            p.line(
                vec![v(-6.5, 1.5), v(-6.5, 6.5), v(6.5, 6.5), v(6.5, 1.5)],
                s,
            );
        }
        Glyph::Plus => {
            p.line_segment([v(-5.5, 0.0), v(5.5, 0.0)], s);
            p.line_segment([v(0.0, -5.5), v(0.0, 5.5)], s);
        }
        Glyph::Close => {
            p.line_segment([v(-4.0, -4.0), v(4.0, 4.0)], s);
            p.line_segment([v(-4.0, 4.0), v(4.0, -4.0)], s);
        }
        Glyph::Gear => {
            p.circle_stroke(c, 2.6, s);
            p.circle_stroke(c, 5.2, s);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 5.2, c + d * 7.4], Stroke::new(2.2, color));
            }
        }
        Glyph::Tiles => {
            for (x, y) in [(-5.5, -5.5), (0.5, -5.5), (-5.5, 0.5), (0.5, 0.5)] {
                p.rect_filled(Rect::from_min_size(v(x, y), vec2(5.0, 5.0)), 1, color);
            }
        }
        Glyph::List => {
            for y in [-4.5, 0.0, 4.5] {
                p.rect_filled(
                    Rect::from_min_size(v(-6.0, y - 1.0), vec2(2.0, 2.0)),
                    0,
                    color,
                );
                p.line_segment([v(-2.5, y), v(6.0, y)], s);
            }
        }
    }
}

/// Кнопка-значок с подсказкой.
pub(super) fn icon(ui: &mut Ui, g: Glyph, hint: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    r.on_hover_text(hint)
}

/// Кнопка-значок `size` точек с названием `name` (его видят подсказка и читалка экрана)
/// и пояснением `hint` под ним.
pub(crate) fn named_icon(
    ui: &mut Ui,
    g: Glyph,
    size: f32,
    name: &str,
    hint: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    if hint.is_empty() {
        r.on_hover_text(name)
    } else {
        r.on_hover_text(format!("{name}\n{hint}"))
    }
}

/// Кнопка-значок, которая бывает включена (вид плиток или списка).
pub(super) fn toggle(ui: &mut Ui, g: Glyph, hint: &str, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    paint_glyph(
        ui.painter(),
        rect.center(),
        g,
        if on { Color32::WHITE } else { TEXT_DIM },
    );
    r.on_hover_text(hint)
}
