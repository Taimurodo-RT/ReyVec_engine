//! Кисть материала (Мт.4а): левой кнопкой по модели — треугольники под кругом берут
//! сплошной материал Matsynth с гарью, влагой и износом. В файле это материал glTF с
//! именем `matter:oak,burn=0.30`: движок по нему рисует сплошной материал сам, без
//! правок сцены.

use egui::Color32;
use glam::Vec3;
use reyvec_tool_theme::widgets;

use crate::mesh::MeshView;
use crate::tools::Tools;

/// Русские имена материалов Matsynth; остальные показываются как в файле.
const NAMES: &[(&str, &str)] = &[
    ("pine", "Сосна"),
    ("oak", "Дуб"),
    ("maple", "Клён"),
    ("painted_wood", "Крашеное дерево"),
    ("floorboard", "Половица"),
    ("osb", "ОСП"),
    ("fibre_cement", "Фиброцемент"),
    ("drywall", "Гипсокартон"),
    ("brick", "Кирпич"),
    ("mortar", "Раствор"),
    ("concrete", "Бетон"),
    ("stone", "Камень"),
    ("granite", "Гранит"),
    ("quartz", "Кварц"),
    ("porcelain", "Фарфор"),
    ("tile", "Плитка"),
    ("shingle", "Черепица мягкая"),
    ("batt", "Утеплитель"),
    ("housewrap", "Плёнка"),
    ("carpet", "Ковёр"),
    ("linen", "Ткань"),
    ("felt", "Войлок"),
    ("leather", "Кожа"),
    ("brushed_steel", "Сталь шлифованная"),
    ("mill_steel", "Сталь прокат"),
    ("chrome", "Хром"),
    ("aluminium", "Алюминий"),
];

/// Имя материала для человека.
pub fn matter_label(name: &str) -> &str {
    NAMES
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(name, |(_, label)| label)
}

/// Карточка «Кисть материала».
pub fn card(ui: &mut egui::Ui, t: &mut Tools) {
    let hint = "Левой кнопкой вести по модели: треугольники под кругом станут выбранным \
                материалом. Мимо модели левая кнопка, как обычно, вращает камеру";
    if ui
        .toggle_value(&mut t.brush.on, "Красить левой кнопкой")
        .on_hover_text(hint)
        .changed()
        && t.brush.on
    {
        t.pull_mode = false;
    }
    ui.horizontal(|ui| {
        widgets::prop(ui, "Материал");
        egui::ComboBox::from_id_salt("brush-matter")
            .selected_text(matter_label(&t.brush.matter))
            .show_ui(ui, |ui| {
                for name in reyvec_sdf::solid_material::matter_names() {
                    ui.selectable_value(&mut t.brush.matter, name.to_string(), matter_label(name));
                }
            });
    });
    for (name, value, hint) in [
        (
            "Гарь",
            &mut t.brush.burn,
            "0 — нет, треть — подпалено, до конца — уголь",
        ),
        (
            "Влага",
            &mut t.brush.wet,
            "0 — сухо, до конца — насквозь мокро",
        ),
        ("Износ", &mut t.brush.wear, "0 — новое, до конца — истёрто"),
    ] {
        ui.horizontal(|ui| {
            widgets::prop(ui, name);
            let slider = egui::Slider::new(value, 0.0..=1.0)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
            ui.add(slider).on_hover_text(hint);
        });
    }
    ui.horizontal(|ui| {
        widgets::prop(ui, "Круг");
        let slider = egui::Slider::new(&mut t.brush.size, 0.01..=0.5)
            .logarithmic(true)
            .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
        ui.add(slider)
            .on_hover_text("Какая доля модели красится за одно касание");
    });
    if !t.edit.paints.is_empty() {
        ui.horizontal(|ui| {
            let used: std::collections::BTreeSet<&str> =
                t.edit.paints.iter().map(|d| d.name.as_str()).collect();
            widgets::prop(ui, &format!("Материалов кистью: {}", used.len()));
            if ui.add(widgets::mini("Стереть всё")).clicked() {
                t.edit.paints.clear();
            }
        });
    }
    ui.label(
        egui::RichText::new(
            "Красятся целые треугольники: у крупных граней сначала «Выровнять сетку». В игре \
             это сплошной материал движка (волокна, гарь, влага); здесь виден его простой \
             цвет. Ctrl+Z отменяет по одному мазку",
        )
        .small()
        .color(reyvec_tool_theme::theme::MUTED),
    );
}

/// Левая кнопка в режиме кисти. `true` — мышь занята кистью, камеру не двигать.
pub fn drag(
    m: &mut MeshView,
    resp: &egui::Response,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> bool {
    let (view_scale, shift) = (m.view_scale, m.at.shift);
    let aspect = rect.width() / rect.height().max(1.0);
    let (lo, hi) = m.real_bounds();
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let hit = pointer.and_then(|pos| {
        let x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
        let (o, d) = camera.ray([x, y], aspect);
        m.pick(o, d)
    });
    let Ok(t) = &mut m.tools else {
        return false;
    };
    if !t.brush.on {
        t.brush.painting = false;
        return false;
    }
    let started = resp.drag_started_by(egui::PointerButton::Primary)
        || resp.clicked_by(egui::PointerButton::Primary);
    if started && hit.is_some() {
        t.brush.painting = true;
    }
    if !t.brush.painting {
        return false;
    }
    let radius = (hi - lo).max_element() * t.brush.size;
    if let Some(at) = hit {
        let at = (at - shift) / view_scale;
        // Новое касание — когда кисть ушла на треть круга: мазок ровный, правок мало.
        let far = t
            .edit
            .paints
            .last()
            .is_none_or(|d| d.at.distance(at) > radius * 0.35 || d.radius != radius || started);
        if far {
            let dab = t.brush.dab(at, radius);
            t.edit.paints.push(dab);
        }
    }
    if resp.drag_stopped() || !(resp.dragged() || started) {
        t.brush.painting = false;
    }
    true
}

/// Круг кисти под мышью.
pub fn marks(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
    hover: Option<egui::Pos2>,
) -> Vec<egui::Shape> {
    let Ok(t) = &m.tools else {
        return Vec::new();
    };
    let Some(pos) = hover.filter(|p| t.brush.on && rect.contains(*p)) else {
        return Vec::new();
    };
    let aspect = rect.width() / rect.height().max(1.0);
    let x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
    let y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
    let (o, d) = camera.ray([x, y], aspect);
    let Some(c) = m.pick(o, d) else {
        return Vec::new();
    };
    let matrix = camera.view_proj(aspect);
    let screen = |p: Vec3| {
        let c = matrix * p.extend(1.0);
        (c.w > camera.near).then(|| {
            let at = egui::vec2((c.x / c.w + 1.0) * 0.5, (1.0 - c.y / c.w) * 0.5);
            rect.min + at * rect.size()
        })
    };
    let (lo, hi) = m.real_bounds();
    let radius = (hi - lo).max_element() * t.brush.size * m.view_scale;
    let (_, facing) = camera.ray([0.0, 0.0], aspect);
    let side = facing.any_orthonormal_vector();
    let up = facing.cross(side);
    let ring: Vec<egui::Pos2> = (0..=32)
        .filter_map(|k| {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            screen(c + (side * a.cos() + up * a.sin()) * radius)
        })
        .collect();
    let colour = t.brush.dab(Vec3::ZERO, 0.0).color;
    let srgb = colour.map(|v| (v.max(0.0).powf(1.0 / 2.2) * 255.0).min(255.0) as u8);
    vec![
        egui::Shape::line(ring.clone(), (3.0, Color32::from_black_alpha(140))),
        egui::Shape::line(ring, (1.5, Color32::from_rgb(srgb[0], srgb[1], srgb[2]))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_matter_has_a_russian_name() {
        for name in reyvec_sdf::solid_material::matter_names() {
            assert_ne!(matter_label(name), name, "нет русского имени у «{name}»");
        }
    }

    #[test]
    fn a_dab_names_the_matter_and_its_knobs() {
        let brush = crate::tools::Brush {
            matter: "pine".into(),
            burn: 0.3,
            ..Default::default()
        };
        let d = brush.dab(Vec3::ONE, 0.1);
        assert_eq!(d.name, "matter:pine,burn=0.30");
        let fresh = crate::tools::Brush {
            matter: "pine".into(),
            ..Default::default()
        }
        .dab(Vec3::ONE, 0.1);
        let sum = |c: [f32; 3]| c[0] + c[1] + c[2];
        assert!(sum(d.color) < sum(fresh.color), "подпалённое темнее");
    }
}
