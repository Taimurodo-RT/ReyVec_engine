//! Значки инструментов (редактор, IsoClay) из библиотеки `reyvec-icons` (И.14в): Lucide по
//! имени, а не рисунки кодом. Имена — как на lucide.dev (`settings`, `trash`, `code-xml`).
//!
//! Значок рисуется белым один раз на размер в пикселях и толщину (SVG → картинка через
//! `reyvec_ui::image::UiVector`, как картинки экранов игры) и кладётся текстурой egui;
//! цвет — подкраской при рисовании, поэтому наведение и выбор не перерисовывают значок.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Sense, TextureHandle, Ui, pos2, vec2};

use crate::theme::*;

/// Сторона значка в точках интерфейса.
pub const SIZE: f32 = 16.0;
/// Маленький значок: стрелка списка и раздела, крестик в строке.
pub const SMALL: f32 = 14.0;
/// Толщина линий значков редактора (у Lucide по умолчанию 2 в клетках 24×24).
pub const WEIGHT: f32 = 2.0;

/// Сколько картинок значков держать сразу. Библиотека значков листает тысячи значков
/// разных размеров; без предела картинки копились до потолка видеокарты (3840 текстур) и
/// редактор падал. Сверх предела выбрасываются те, что дольше всех не рисовались.
const MAX_TEXTURES: usize = 1200;
/// Сколько последних кадров значок считается видимым: такие не выбрасываются.
const KEEP_PASSES: u64 = 2;

/// Картинка значка и номер кадра, когда её рисовали последний раз.
type Cache = Arc<Mutex<HashMap<(String, u32, u32), (TextureHandle, u64)>>>;

fn texture(ctx: &egui::Context, name: &str, px: u32, weight: f32) -> Option<TextureHandle> {
    let cache: Cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Cache>(egui::Id::unique("reyvec-icons"))
            .clone()
    });
    let key = (name.to_owned(), px, (weight * 100.0).round() as u32);
    let pass = ctx.cumulative_pass_nr();
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, seen)) = map.get_mut(&key) {
        *seen = pass;
        return Some(t.clone());
    }
    if map.len() >= MAX_TEXTURES {
        forget_oldest(&mut map, pass);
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
    map.insert(key, (t.clone(), pass));
    Some(t)
}

/// Выбрасывает четверть картинок, которые дольше всех не рисовались (кроме видимых в
/// последних кадрах): egui освобождает их текстуры в видеокарте.
fn forget_oldest(map: &mut HashMap<(String, u32, u32), (TextureHandle, u64)>, pass: u64) {
    let mut old: Vec<((String, u32, u32), u64)> = map
        .iter()
        .filter(|(_, (_, seen))| seen + KEEP_PASSES < pass)
        .map(|(k, (_, seen))| (k.clone(), *seen))
        .collect();
    old.sort_by_key(|(_, seen)| *seen);
    for (k, _) in old.into_iter().take(MAX_TEXTURES / 4) {
        map.remove(&k);
    }
}

/// Сколько картинок значков сейчас держит редактор (для теста предела).
#[cfg(test)]
pub fn texture_count(ctx: &egui::Context) -> usize {
    let cache: Cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Cache>(egui::Id::unique("reyvec-icons"))
            .clone()
    });
    cache.lock().map_or(0, |m| m.len())
}

/// Значок `name` стороной `size` и толщиной `weight` (у Phosphor — вес по толщине:
/// 1 тонкий … 2.5 жирный, 10 залитый, 11 двухцветный) для просмотра в библиотеке.
pub fn image_sized(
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
pub fn paint_sized(p: &egui::Painter, c: Pos2, size: f32, name: &str, color: Color32) {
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
/// надписью (`egui::Button::image_and_text`), например пунктов меню (меню редактора).
pub fn image(ctx: &egui::Context, name: &str, color: Color32) -> Option<egui::Image<'static>> {
    debug_assert!(
        reyvec_icons::has(name) || name.starts_with(reyvec_icons::phosphor::PREFIX),
        "нет значка «{name}» в Lucide"
    );
    let px = (SIZE * ctx.pixels_per_point()).round().max(1.0) as u32;
    let t = texture(ctx, name, px, WEIGHT)?;
    Some(egui::Image::new((t.id(), vec2(SIZE, SIZE))).tint(color))
}

/// Значок `name` обычного размера [`SIZE`].
pub fn paint(p: &egui::Painter, c: Pos2, name: &str, color: Color32) {
    paint_sized(p, c, SIZE, name, color);
}

/// Кнопка-значок с названием при наведении (и пояснением строкой ниже, если есть).
pub fn button(
    ui: &mut Ui,
    name: &str,
    size: f32,
    label: &str,
    hint: &str,
    enabled: bool,
) -> egui::Response {
    button_drawn(ui, name, size, SIZE.min(size - 4.0), label, hint, enabled)
}

/// Как [`button`], но значок рисуется размером `icon` (клетки библиотеки значков: крупнее
/// клетка — крупнее и значок).
pub fn button_drawn(
    ui: &mut Ui,
    name: &str,
    size: f32,
    icon: f32,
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
    paint_sized(ui.painter(), rect.center(), icon, name, color);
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

    /// Листание тысяч значков разных размеров не копит картинки сверх предела: старые
    /// выбрасываются, видимые остаются (раньше редактор падал на 3840 текстурах).
    #[test]
    fn icon_textures_stay_under_the_limit() {
        let ctx = egui::Context::default();
        let names: Vec<&str> = reyvec_icons::search("", 5000)
            .into_iter()
            .take(1500)
            .collect();
        assert!(names.len() > 1000, "значков мало: {}", names.len());
        for size in [24.0, 32.0, 48.0] {
            for chunk in names.chunks(300) {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    for n in chunk {
                        let _ = super::image_sized(ui.ctx(), n, size, 2.0, egui::Color32::WHITE);
                    }
                });
                out.textures_delta.clear();
                assert!(super::texture_count(&ctx) <= super::MAX_TEXTURES);
            }
        }
        // Значки последнего кадра на месте.
        let last = names.chunks(300).last().unwrap();
        let before = super::texture_count(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for n in last {
                let _ = super::image_sized(ui.ctx(), n, 48.0, 2.0, egui::Color32::WHITE);
            }
        });
        out.textures_delta.clear();
        assert_eq!(
            super::texture_count(&ctx),
            before,
            "видимые не перерисованы заново"
        );
    }
}
