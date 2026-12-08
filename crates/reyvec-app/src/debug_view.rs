//! Отладочный показ физики и логики поверх кадра (9.19, клавиша F6).
//!
//! Что видит физика, а не что нарисовано: формы столкновений тел и уровня (цвет —
//! движется, уснуло, неподвижное, двигает логика), касания со стрелкой «куда толкает»,
//! сочленения, герой, кнопки и зоны, провода логики от предмета к цели (сработавший
//! только что — светится) и подписи деталей с их состоянием. В углу — легенда цветов
//! и счётчики.
//!
//! Отрезки рисуются поверх всего, без глубины: форму за стеной тоже видно. Это показ
//! для поиска ошибок, а не часть картинки.

use egui::{Align2, Color32, FontId, LayerId, Pos2, Rect, Stroke};
use reyvec_scene::SceneDebug;
use reyvec_scene::game::debug_view::DebugKind;
use reyvec_scene::space_physics::SpaceDebug;

/// Что показать в этом кадре.
pub enum DebugFrame {
    /// Сцена из файла (2D): показ из потока логики и камера.
    Flat {
        view: SceneDebug,
        center: [f64; 2],
        zoom: f64,
    },
    /// Сцена «3D»: показ и камера.
    Space {
        view: SpaceDebug,
        camera: reyvec_sdf::Camera3D,
    },
    /// Показ включён, но здесь его нет: почему.
    Note(String),
}

/// Цвет вида отрезка.
pub fn color(kind: DebugKind) -> Color32 {
    match kind {
        DebugKind::Moving => Color32::from_rgb(255, 120, 60),
        DebugKind::Asleep => Color32::from_rgb(120, 110, 200),
        DebugKind::Fixed => Color32::from_rgb(80, 220, 120),
        DebugKind::Kinematic => Color32::from_rgb(90, 200, 255),
        DebugKind::Sensor => Color32::from_rgb(255, 220, 70),
        DebugKind::Joint => Color32::from_rgb(255, 255, 255),
        DebugKind::Contact => Color32::from_rgb(255, 60, 200),
        DebugKind::Walker => Color32::from_rgb(240, 240, 240),
        DebugKind::Wire => Color32::from_rgba_unmultiplied(200, 200, 200, 110),
        DebugKind::WireLive => Color32::from_rgb(255, 240, 120),
    }
}

fn width(kind: DebugKind) -> f32 {
    match kind {
        DebugKind::WireLive => 3.0,
        DebugKind::Contact | DebugKind::Walker => 2.0,
        _ => 1.3,
    }
}

/// Рисует показ поверх кадра. `rect` — где картинка сцены, в пикселях окна
/// (`None` — всё окно).
pub fn draw(ctx: &egui::Context, frame: &DebugFrame, rect: Option<[u32; 4]>) {
    let ppp = ctx.pixels_per_point();
    let screen = match rect {
        Some([x, y, w, h]) => Rect::from_min_size(
            Pos2::new(x as f32 / ppp, y as f32 / ppp),
            egui::vec2(w as f32 / ppp, h as f32 / ppp),
        ),
        None => ctx.content_rect(),
    };
    let painter = ctx
        .layer_painter(LayerId::background())
        .with_clip_rect(screen);
    let font = FontId::proportional(13.0);
    let mut counts = [0usize; DebugKind::ALL.len()];
    let dropped = match frame {
        DebugFrame::Flat { view, center, zoom } => {
            let h = screen.height();
            let project = |p: [f32; 2]| {
                Pos2::new(
                    screen.center().x + ((f64::from(p[0]) - center[0]) * zoom) as f32 * h * 0.5,
                    screen.center().y - ((f64::from(p[1]) - center[1]) * zoom) as f32 * h * 0.5,
                )
            };
            for l in &view.lines.lines {
                counts[index(l.kind)] += 1;
                line(&painter, project(l.a), project(l.b), l.kind);
            }
            for (at, text) in &view.labels {
                label(&painter, project(*at), text, &font);
            }
            view.lines.dropped
        }
        DebugFrame::Space { view, camera } => {
            let aspect = screen.width() / screen.height().max(1.0);
            let vp = camera.view_proj(aspect);
            let to_screen = |c: glam::Vec4| {
                Pos2::new(
                    screen.center().x + c.x / c.w * screen.width() * 0.5,
                    screen.center().y - c.y / c.w * screen.height() * 0.5,
                )
            };
            for l in &view.lines.lines {
                counts[index(l.kind)] += 1;
                let a = vp * glam::Vec3::from(l.a).extend(1.0);
                let b = vp * glam::Vec3::from(l.b).extend(1.0);
                // Отрезок за спиной камеры обрезаем у самой камеры.
                const NEAR: f32 = 1e-3;
                let (a, b) = match (a.w > NEAR, b.w > NEAR) {
                    (true, true) => (a, b),
                    (false, false) => continue,
                    (true, false) => (a, a.lerp(b, (a.w - NEAR) / (a.w - b.w))),
                    (false, true) => (b.lerp(a, (b.w - NEAR) / (b.w - a.w)), b),
                };
                line(&painter, to_screen(a), to_screen(b), l.kind);
            }
            for (at, text) in &view.labels {
                let c = vp * glam::Vec3::from(*at).extend(1.0);
                if c.w > NEAR_LABEL {
                    label(&painter, to_screen(c), text, &font);
                }
            }
            view.lines.dropped
        }
        DebugFrame::Note(text) => {
            legend_box(&painter, screen, &[], 0, Some(text), &font);
            return;
        }
    };
    legend_box(&painter, screen, &counts, dropped, None, &font);
}

/// Подпись не ближе этого к камере (по глубине), чтобы не лезла в глаза.
const NEAR_LABEL: f32 = 0.2;

fn index(kind: DebugKind) -> usize {
    DebugKind::ALL.iter().position(|k| *k == kind).unwrap_or(0)
}

fn line(painter: &egui::Painter, a: Pos2, b: Pos2, kind: DebugKind) {
    painter.line_segment([a, b], Stroke::new(width(kind), color(kind)));
}

fn label(painter: &egui::Painter, at: Pos2, text: &str, font: &FontId) {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    let r = Align2::CENTER_BOTTOM
        .anchor_size(at, galley.size())
        .expand(3.0);
    painter.rect_filled(r, 3.0, Color32::from_black_alpha(170));
    painter.galley(r.min + egui::vec2(3.0, 3.0), galley, Color32::WHITE);
}

/// Легенда в правом нижнем углу: цвета, сколько отрезков каждого вида, что не влезло.
fn legend_box(
    painter: &egui::Painter,
    screen: Rect,
    counts: &[usize],
    dropped: usize,
    note: Option<&str>,
    font: &FontId,
) {
    let mut rows: Vec<(Option<Color32>, String)> = vec![(None, "Физика и логика (F6)".to_string())];
    if let Some(n) = note {
        rows.push((None, n.to_string()));
    }
    for (k, &n) in DebugKind::ALL.iter().zip(counts) {
        if n > 0 {
            rows.push((Some(color(*k)), format!("{} — {n}", k.label())));
        }
    }
    if dropped > 0 {
        rows.push((None, format!("не показано (далеко или много): {dropped}")));
    }
    let row_h = 17.0;
    let w = 260.0;
    let h = rows.len() as f32 * row_h + 10.0;
    let r = Rect::from_min_size(
        screen.right_bottom() - egui::vec2(w + 12.0, h + 12.0),
        egui::vec2(w, h),
    );
    painter.rect_filled(r, 4.0, Color32::from_black_alpha(190));
    for (i, (c, text)) in rows.iter().enumerate() {
        let y = r.min.y + 5.0 + i as f32 * row_h + row_h * 0.5;
        let mut x = r.min.x + 8.0;
        if let Some(c) = c {
            painter.line_segment(
                [Pos2::new(x, y), Pos2::new(x + 18.0, y)],
                Stroke::new(3.0, *c),
            );
            x += 26.0;
        }
        painter.text(
            Pos2::new(x, y),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_own_color_and_label() {
        let colors: std::collections::HashSet<_> =
            DebugKind::ALL.iter().map(|k| color(*k)).collect();
        assert_eq!(colors.len(), DebugKind::ALL.len());
        let labels: std::collections::HashSet<_> =
            DebugKind::ALL.iter().map(|k| k.label()).collect();
        assert_eq!(labels.len(), DebugKind::ALL.len());
    }

    #[test]
    fn drawing_both_views_does_not_panic() {
        let ctx = egui::Context::default();
        let flat = DebugFrame::Flat {
            view: SceneDebug {
                lines: reyvec_scene::game::debug_view::DebugLines {
                    lines: vec![reyvec_scene::game::debug_view::Line2 {
                        a: [0.0, 0.0],
                        b: [1.0, 0.0],
                        kind: DebugKind::Fixed,
                    }],
                    dropped: 3,
                },
                labels: vec![([0.0, 0.0], "дверь: закрыта".into())],
                ..Default::default()
            },
            center: [0.0, 0.0],
            zoom: 1.0,
        };
        let mut space = SpaceDebug::default();
        space
            .lines
            .lines
            .push(reyvec_scene::game::debug_view::Line3 {
                a: [0.0, 0.0, -2.0],
                b: [0.0, 0.0, 5.0],
                kind: DebugKind::Moving,
            });
        space
            .labels
            .push(([0.0, 1.0, -2.0], "кнопка: нажата".into()));
        let space = DebugFrame::Space {
            view: space,
            camera: reyvec_sdf::Camera3D::default(),
        };
        ctx.set_fonts(crate::panel::fonts());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw(ui.ctx(), &flat, None);
            draw(ui.ctx(), &space, Some([10, 10, 300, 200]));
            draw(ui.ctx(), &DebugFrame::Note("нет".into()), None);
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty(), "что-то нарисовано");
    }
}
