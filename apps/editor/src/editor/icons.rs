//! Значки редактора из библиотеки `reyvec-icons` (И.14в): Lucide по имени, а не рисунки
//! кодом. Имена — как на lucide.dev (`settings`, `trash`, `code-xml`).
//!
//! Значок рисуется белым один раз на размер в пикселях и толщину (SVG → картинка через
//! `reyvec_ui::image::UiVector`, как картинки экранов игры) и кладётся текстурой egui;
//! цвет — подкраской при рисовании, поэтому наведение и выбор не перерисовывают значок.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Sense, TextureHandle, Ui, pos2, vec2};

use super::theme::*;

/// Сторона значка в точках интерфейса.
pub(crate) const SIZE: f32 = 16.0;
/// Толщина линий значков редактора (у Lucide по умолчанию 2 в клетках 24×24).
pub(crate) const WEIGHT: f32 = 2.0;

type Cache = Arc<Mutex<HashMap<(String, u32, u32), TextureHandle>>>;

fn texture(ctx: &egui::Context, name: &str, px: u32, weight: f32) -> Option<TextureHandle> {
    let cache: Cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Cache>(egui::Id::unique("reyvec-icons"))
            .clone()
    });
    let key = (name.to_owned(), px, (weight * 100.0).round() as u32);
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = map.get(&key) {
        return Some(t.clone());
    }
    // `ph:имя` — Phosphor с полки движка (И.14в2б): для поиска значков игры.
    let svg = match reyvec_icons::phosphor::bare(name) {
        Some(bare) => reyvec_icons::phosphor::svg(
            reyvec_files::engine_root(),
            bare,
            reyvec_icons::phosphor::weight_name(weight),
            "#FFFFFF",
        )?,
        None => reyvec_icons::svg(name, weight, "#FFFFFF")?,
    };
    let vector = reyvec_ui::image::UiVector::parse(svg.as_bytes()).ok()?;
    let img = vector.raster(px, px);
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [img.size[0] as usize, img.size[1] as usize],
        &img.pixels,
    );
    let t = ctx.load_texture(
        format!("icon-{name}-{px}"),
        color,
        egui::TextureOptions::LINEAR,
    );
    map.insert(key, t.clone());
    Some(t)
}

/// Значок `name` стороной `size` и толщиной `weight` (у Phosphor — вес по толщине:
/// 1 тонкий … 2.5 жирный, 10 залитый, 11 двухцветный) для просмотра в библиотеке.
pub(crate) fn image_sized(
    ctx: &egui::Context,
    name: &str,
    size: f32,
    weight: f32,
    color: Color32,
) -> Option<egui::Image<'static>> {
    let px = (size * ctx.pixels_per_point()).round().max(1.0) as u32;
    let t = texture(ctx, name, px, weight)?;
    Some(egui::Image::new((t.id(), vec2(size, size))).tint(color))
}

/// Значок `name` стороной `size` с серединой в `c`, цветом `color`.
pub(crate) fn paint_sized(p: &egui::Painter, c: Pos2, size: f32, name: &str, color: Color32) {
    debug_assert!(
        reyvec_icons::has(name) || name.starts_with(reyvec_icons::phosphor::PREFIX),
        "нет значка «{name}» в Lucide"
    );
    let ctx = p.ctx();
    let ppp = ctx.pixels_per_point();
    let px = (size * ppp).round().max(1.0) as u32;
    let Some(t) = texture(ctx, name, px, WEIGHT) else {
        return;
    };
    // Ровно по пикселям: значок не мылится между ними.
    let side = px as f32 / ppp;
    let min = ((c - vec2(side, side) * 0.5) * ppp).round() / ppp;
    let rect = Rect::from_min_size(min, vec2(side, side));
    p.image(
        t.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        color,
    );
}

/// Значок `name` картинкой egui стороной [`SIZE`] с подкраской `color` — для кнопок с
/// надписью (`egui::Button::image_and_text`), например пунктов меню ([`super::menu`]).
pub(crate) fn image(
    ctx: &egui::Context,
    name: &str,
    color: Color32,
) -> Option<egui::Image<'static>> {
    debug_assert!(
        reyvec_icons::has(name) || name.starts_with(reyvec_icons::phosphor::PREFIX),
        "нет значка «{name}» в Lucide"
    );
    let px = (SIZE * ctx.pixels_per_point()).round().max(1.0) as u32;
    let t = texture(ctx, name, px, WEIGHT)?;
    Some(egui::Image::new((t.id(), vec2(SIZE, SIZE))).tint(color))
}

/// Значок `name` обычного размера [`SIZE`].
pub(crate) fn paint(p: &egui::Painter, c: Pos2, name: &str, color: Color32) {
    paint_sized(p, c, SIZE, name, color);
}

/// Кнопка-значок с названием при наведении (и пояснением строкой ниже, если есть).
pub(crate) fn button(
    ui: &mut Ui,
    name: &str,
    size: f32,
    label: &str,
    hint: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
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
    paint_sized(
        ui.painter(),
        rect.center(),
        SIZE.min(size - 4.0),
        name,
        color,
    );
    if hint.is_empty() {
        r.on_hover_text(label)
    } else {
        r.on_hover_text(format!("{label}\n{hint}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_drawn_once_per_size() {
        let ctx = egui::Context::default();
        let a = texture(&ctx, "settings", 32, WEIGHT).unwrap();
        let b = texture(&ctx, "settings", 32, WEIGHT).unwrap();
        assert_eq!(a.id(), b.id());
        assert_ne!(texture(&ctx, "settings", 16, WEIGHT).unwrap().id(), a.id());
        assert!(texture(&ctx, "no-such-icon", 16, WEIGHT).is_none());
        // Белые линии на прозрачном: середина шестерёнки пустая, обод виден.
        let svg = reyvec_icons::svg("settings", WEIGHT, "#FFFFFF").unwrap();
        let img = reyvec_ui::image::UiVector::parse(svg.as_bytes())
            .unwrap()
            .raster(48, 48);
        let at = |x: usize, y: usize| img.pixels[(y * 48 + x) * 4 + 3];
        assert_eq!(at(24, 24), 0);
        assert!(img.pixels.chunks(4).filter(|p| p[3] > 200).count() > 100);
    }
}
