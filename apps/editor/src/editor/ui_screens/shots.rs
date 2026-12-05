//! Снимки экранов для окна «Открыть».

use super::*;

/// Экран файла для окна «Открыть»: имя и снимок — прямоугольники и буквы экрана,
/// разложенного под 1920×1080, в долях окна (левый, верхний, правый, нижний), цвет и
/// скругление в долях ширины. Пустой снимок — файл не разобрать.
pub(super) struct Shot {
    pub(super) name: String,
    pub(super) quads: Vec<([f32; 4], Color32, f32)>,
}

/// Размер снимка в окне «Открыть».
pub(super) const SHOT: egui::Vec2 = egui::Vec2::new(224.0, 126.0);

/// Снимки экранов файла: файл разбирается один раз, каждый экран показывается, его
/// появление доигрывается до конца, и прямоугольники списка рисования запоминаются.
pub(super) fn shots(path: &Path) -> Vec<Shot> {
    let names = screen_names(path);
    let loaded = match (path.parent(), path.file_name()) {
        (Some(dir), Some(file)) => load(dir, &file.to_string_lossy()).ok(),
        _ => None,
    };
    let Some((mut screen, ..)) = loaded else {
        return names
            .into_iter()
            .map(|name| Shot {
                name,
                quads: Vec::new(),
            })
            .collect();
    };
    const SIZE: [f32; 2] = [1920.0, 1080.0];
    names
        .into_iter()
        .map(|name| {
            screen.show(&name);
            screen.draw(SIZE);
            for _ in 0..100 {
                if !screen.advance(0.1) {
                    break;
                }
            }
            let quads = screen
                .draw(SIZE)
                .quads
                .iter()
                .filter_map(|q| {
                    let radius = match q.kind {
                        QuadKind::Block { radius, .. } => radius,
                        QuadKind::Image { radius, .. } => radius,
                        QuadKind::Glyph { .. } => 0.0,
                        QuadKind::Shadow { .. } | QuadKind::Effect { .. } => return None,
                    };
                    let color = match q.kind {
                        QuadKind::Image { .. } => [0.25, 0.27, 0.32, q.color[3]],
                        _ => q.color,
                    };
                    let [l, t, r, b] = q.rect;
                    let [cl, ct, cr, cb] = q.clip;
                    let rect = [l.max(cl), t.max(ct), r.min(cr), b.min(cb)];
                    (rect[2] > rect[0] && rect[3] > rect[1] && color[3] > 0.01).then(|| {
                        let c = egui::Rgba::from_rgba_unmultiplied(
                            color[0], color[1], color[2], color[3],
                        );
                        (
                            [
                                rect[0] / SIZE[0],
                                rect[1] / SIZE[1],
                                rect[2] / SIZE[0],
                                rect[3] / SIZE[1],
                            ],
                            Color32::from(c),
                            radius / SIZE[0],
                        )
                    })
                })
                .collect();
            Shot { name, quads }
        })
        .collect()
}

/// Плитка экрана: снимок и имя под ним. Выбранная (открытый экран) обведена.
pub(super) fn shot_tile(ui: &mut Ui, shot: &Shot, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(SHOT + vec2(8.0, 30.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &shot.name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let pic = Rect::from_min_size(rect.min + vec2(4.0, 4.0), SHOT);
    p.rect_filled(pic, 3, Color32::from_rgb(14, 16, 21));
    let clip = p.with_clip_rect(pic);
    for (q, color, radius) in &shot.quads {
        let r = Rect::from_min_max(
            pos2(pic.left() + q[0] * SHOT.x, pic.top() + q[1] * SHOT.y),
            pos2(pic.left() + q[2] * SHOT.x, pic.top() + q[3] * SHOT.y),
        );
        clip.rect_filled(r, radius * SHOT.x, *color);
    }
    if shot.quads.is_empty() {
        p.text(
            pic.center(),
            egui::Align2::CENTER_CENTER,
            "нет снимка",
            egui::FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    p.rect_stroke(
        pic,
        3,
        Stroke::new(1.0, if on { ACCENT } else { BORDER }),
        StrokeKind::Outside,
    );
    p.text(
        pos2(rect.center().x, pic.bottom() + 13.0),
        egui::Align2::CENTER_CENTER,
        &shot.name,
        egui::FontId::proportional(FONT_BODY),
        if on { Color32::WHITE } else { TEXT },
    );
    r
}

/// Значок файла в окне «Открыть».
pub(super) fn paint_file(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
    let p = ui.painter();
    let page = Rect::from_center_size(r.center(), vec2(10.0, 13.0));
    p.rect_stroke(page, 2, Stroke::new(1.3, TEXT_DIM), StrokeKind::Middle);
    for y in [-2.0, 1.0, 4.0] {
        p.line_segment(
            [page.center() + vec2(-2.5, y), page.center() + vec2(2.5, y)],
            Stroke::new(1.0, TEXT_DIM),
        );
    }
}
