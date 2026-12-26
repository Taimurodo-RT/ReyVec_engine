//! Земля кистями в уровне 3D (Ур.10, как режим Landscape у Unreal): значок «гора» под
//! ручками включает кисти «поднять, опустить, сгладить, выровнять, раскрасить». Мазок
//! виден сразу (правка карты высот у рисования), а когда кнопку отпускают — пишется в
//! файл сцены текстом (`terrain.sculpt` или `terrain.paint`) одним шагом истории.

use egui::{Pos2, Response, RichText, Stroke, Ui};
use glam::Vec3;
use reyvec_space::{HeightMap, TerrainEdit};

use super::super::ron_edit::num;
use super::super::shape_edit;
use super::super::theme::*;
use super::{Action, EditorUi, ShapeInfo, card};

/// Кисть земли.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TerrainTool {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Paint,
}

impl TerrainTool {
    pub(super) const ALL: [Self; 5] = [
        Self::Raise,
        Self::Lower,
        Self::Smooth,
        Self::Flatten,
        Self::Paint,
    ];

    fn icon(self) -> &'static str {
        match self {
            Self::Raise => "arrow-big-up",
            Self::Lower => "arrow-big-down",
            Self::Smooth => "spline",
            Self::Flatten => "equal",
            Self::Paint => "paintbrush",
        }
    }

    /// Имя для подсказки и шага истории.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Raise => "поднять",
            Self::Lower => "опустить",
            Self::Smooth => "сгладить",
            Self::Flatten => "выровнять",
            Self::Paint => "раскрасить",
        }
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            Self::Raise => "Поднять: под кистью растёт холм (Ctrl — наоборот)",
            Self::Lower => "Опустить: под кистью ложбина (Ctrl — наоборот)",
            Self::Smooth => "Сгладить: бугры и ямки выравниваются (или Shift с любой кистью)",
            Self::Flatten => {
                "Выровнять: земля тянется к высоте, где начали мазок — площадка под дом"
            }
            Self::Paint => "Раскрасить: материал слоя кладётся пятнами, как дорога",
        }
    }

    /// Имя кисти в файле (`sculpt`): у «раскрасить» его нет.
    fn file_word(self) -> Option<&'static str> {
        match self {
            Self::Raise => Some("Raise"),
            Self::Lower => Some("Lower"),
            Self::Smooth => Some("Smooth"),
            Self::Flatten => Some("Flatten"),
            Self::Paint => None,
        }
    }

    fn brush(self) -> Option<reyvec_space::Brush> {
        use reyvec_space::Brush;
        match self {
            Self::Raise => Some(Brush::Raise),
            Self::Lower => Some(Brush::Lower),
            Self::Smooth => Some(Brush::Smooth),
            Self::Flatten => Some(Brush::Flatten),
            Self::Paint => None,
        }
    }
}

/// Что помнит кисть земли между кадрами.
pub(crate) struct TerrainUi {
    /// Режим «Земля» включён: левая кнопка — кисть, а не выбор и ручки.
    pub on: bool,
    pub tool: TerrainTool,
    /// Радиус кисти, м.
    pub radius: f32,
    /// Сила: метры за мазок у «поднять» и «опустить», доля у «сгладить» и «выровнять».
    pub strength: f32,
    /// Материал «раскрасить» (имя слоя земли).
    pub material: Option<String>,
    /// Мазок идёт: кисть (с учётом Ctrl и Shift), высота «выровнять», точки.
    stroke: Option<(TerrainTool, f32, Vec<[f32; 2]>)>,
}

impl Default for TerrainUi {
    fn default() -> Self {
        Self {
            on: false,
            tool: TerrainTool::Raise,
            radius: 6.0,
            strength: 0.4,
            material: None,
            stroke: None,
        }
    }
}

/// Точка земли под лучом `o + d·t` (t до `far`): шаги по карте и уточнение делением
/// пополам. Мимо карты — `None`.
pub(crate) fn ground_hit(map: &HeightMap, o: Vec3, d: Vec3, far: f32) -> Option<Vec3> {
    let [x0, z0] = map.origin();
    let [sx, sz] = map.size();
    let inside = |p: Vec3| p.x >= x0 && p.x <= x0 + sx && p.z >= z0 && p.z <= z0 + sz;
    let below = |p: Vec3| inside(p) && p.y <= map.height(p.x, p.z);
    let step = map.step().max(0.05);
    let (mut prev, mut t) = (0.0, 0.0);
    if below(o) {
        return None;
    }
    while t < far {
        let p = o + d * t;
        if below(p) {
            let (mut a, mut b) = (prev, t);
            for _ in 0..24 {
                let m = (a + b) * 0.5;
                if below(o + d * m) {
                    b = m;
                } else {
                    a = m;
                }
            }
            return Some(o + d * b);
        }
        prev = t;
        // Вдали шаг крупнее: луч до горизонта не стоит тысяч шагов.
        t += step * (1.0 + t * 0.02);
    }
    None
}

/// Текст мазка лепки для `terrain.sculpt`.
fn sculpt_item(
    tool: TerrainTool,
    radius: f32,
    strength: f32,
    height: f32,
    points: &[[f32; 2]],
) -> Option<String> {
    let word = tool.file_word()?;
    let pts: Vec<String> = points
        .iter()
        .map(|p| format!("({}, {})", round(p[0]), round(p[1])))
        .collect();
    let height = if tool == TerrainTool::Flatten {
        format!("height: {}, ", round(height))
    } else {
        String::new()
    };
    Some(format!(
        "(brush: {word}, radius: {}, strength: {}, {height}points: [{}])",
        round(radius),
        round(strength),
        pts.join(", ")
    ))
}

/// Число для файла с точностью до сантиметра.
fn round(v: f32) -> String {
    num((f64::from(v) * 100.0).round() / 100.0)
}

/// Новый текст сцены с мазком: лепка — одним элементом `sculpt`, краска — пятнами
/// `paint` по точкам.
pub(crate) fn stroke_text(
    text: &str,
    tool: TerrainTool,
    radius: f32,
    strength: f32,
    height: f32,
    points: &[[f32; 2]],
    material: Option<&str>,
) -> Result<String, super::super::ron_edit::EditError> {
    if let Some(item) = sculpt_item(tool, radius, strength, height, points) {
        return shape_edit::terrain_add(text, "sculpt", &[item]);
    }
    let m = material.ok_or_else(|| super::super::ron_edit::EditError("нет материала".into()))?;
    let items: Vec<String> = points
        .iter()
        .map(|p| {
            format!(
                "(at: ({}, {}), radius: {}, material: {})",
                round(p[0]),
                round(p[1]),
                round(radius),
                shape_edit::quoted(m)
            )
        })
        .collect();
    shape_edit::terrain_add(text, "paint", &items)
}

/// Кнопка-значок кисти в столбике у края окна.
pub(super) fn tool_button(ui: &mut Ui, name: &str, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 24.0), egui::Sense::click());
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, RADIUS_S, ACCENT.gamma_multiply(0.25));
    } else if resp.hovered() {
        painter.rect_filled(rect, RADIUS_S, HOVER);
    }
    let col = if on || resp.hovered() { TEXT } else { MUTED };
    crate::editor::icons::paint(painter, rect.center(), name, col);
    resp
}

impl EditorUi {
    /// Кисть земли включена и есть по чему водить.
    pub(super) fn terraining(&self, shape: &ShapeInfo) -> bool {
        self.world.terrain.on && shape.scene && shape.terrain.is_some()
    }

    /// Кнопки кистей в столбике у левого края окна (вместо ручек).
    pub(super) fn terrain_tools(&mut self, ui: &mut Ui) {
        for t in TerrainTool::ALL {
            if tool_button(ui, t.icon(), self.world.terrain.tool == t)
                .on_hover_text(t.hint())
                .clicked()
            {
                self.world.terrain.tool = t;
            }
        }
    }

    /// Мышь в окне уровня, пока включена кисть земли. Ответ — мышь занята кистью.
    pub(super) fn terrain_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
    ) -> bool {
        let Some(map) = shape.terrain.filter(|_| self.terraining(shape)) else {
            if self.world.terrain.stroke.is_some() {
                self.finish_stroke(shape);
            }
            return false;
        };
        // Размер кисти колесом с Alt.
        if response.hovered() && ui.input(|i| i.modifiers.alt) {
            let steps = ui.input(super::wheel_steps);
            if steps != 0.0 {
                let r = &mut self.world.terrain.radius;
                *r = (*r * 1.15f32.powf(steps)).clamp(0.5, 64.0);
            }
        }
        let held = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let spot = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
            .and_then(|p| {
                let (o, d) = self.scene_ray(ui, shape, p);
                ground_hit(map, o, d, shape.camera.far)
            });
        if let Some(s) = spot {
            let color = match self.world.terrain.tool {
                TerrainTool::Raise => GOOD,
                TerrainTool::Lower => BAD,
                TerrainTool::Paint => WARN,
                _ => ACCENT,
            };
            self.ground_ring(ui, shape, map, s, self.world.terrain.radius, color);
        }
        if !held {
            if self.world.terrain.stroke.is_some() {
                self.finish_stroke(shape);
            }
            return spot.is_some() || response.hovered();
        }
        let Some(s) = spot else {
            return true;
        };
        let radius = self.world.terrain.radius;
        if self.world.terrain.stroke.is_none() {
            let tool = ui.input(|i| {
                let t = self.world.terrain.tool;
                if i.modifiers.shift && t != TerrainTool::Paint {
                    TerrainTool::Smooth
                } else if i.modifiers.command {
                    match t {
                        TerrainTool::Raise => TerrainTool::Lower,
                        TerrainTool::Lower => TerrainTool::Raise,
                        other => other,
                    }
                } else {
                    t
                }
            });
            self.world.terrain.stroke = Some((tool, s.y, Vec::new()));
        }
        let strength = self.world.terrain.strength;
        let Some((tool, height, points)) = self.world.terrain.stroke.as_mut() else {
            return true;
        };
        let far = points
            .last()
            .is_none_or(|l| ((l[0] - s.x).powi(2) + (l[1] - s.z).powi(2)).sqrt() > radius * 0.25);
        if far {
            points.push([s.x, s.z]);
            if let Some(brush) = tool.brush() {
                self.actions.push(Action::TerrainDab(TerrainEdit::Brush {
                    brush,
                    at: [s.x, *height, s.z],
                    radius,
                    strength,
                }));
            }
        }
        true
    }

    /// Кнопку отпустили: мазок — в файл одним шагом.
    fn finish_stroke(&mut self, shape: &ShapeInfo) {
        let Some((tool, height, points)) = self.world.terrain.stroke.take() else {
            return;
        };
        if points.is_empty() {
            return;
        }
        let t = &self.world.terrain;
        let material = t
            .material
            .clone()
            .or_else(|| shape_edit::terrain_layers(shape.text).into_iter().next());
        match stroke_text(
            shape.text,
            tool,
            t.radius,
            t.strength,
            height,
            &points,
            material.as_deref(),
        ) {
            Ok(text) => self.actions.push(Action::TerrainStroke {
                text,
                label: format!("земля: {}", tool.name()),
            }),
            Err(e) => tracing::warn!("Мазок земли не записан: {e}"),
        }
    }

    /// Кружок кисти радиуса `r` по земле вокруг точки `s`.
    pub(super) fn ground_ring(
        &self,
        ui: &Ui,
        shape: &ShapeInfo,
        map: &HeightMap,
        s: Vec3,
        r: f32,
        color: egui::Color32,
    ) {
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = Vec3::from(shape.shift);
        let to_screen = |p: Vec3| {
            let n = shape.camera.project(p + shift, aspect)?;
            (n.z > 0.0 && n.z <= 1.0).then(|| {
                Pos2::new(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                )
            })
        };
        let ring: Vec<Pos2> = (0..=40)
            .filter_map(|i| {
                let a = i as f32 / 40.0 * std::f32::consts::TAU;
                let (x, z) = (s.x + r * a.cos(), s.z + r * a.sin());
                to_screen(Vec3::new(x, map.height(x, z) + 0.05, z))
            })
            .collect();
        let painter = ui.painter_at(screen);
        painter.add(egui::Shape::line(ring, Stroke::new(2.0, color)));
        if let Some(c) = to_screen(s) {
            painter.circle_filled(c, 2.5, color);
        }
    }

    /// Карточка «Земля» в инспекторе, пока включена кисть.
    pub(super) fn terrain_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let layers = shape_edit::terrain_layers(shape.text);
        let water = shape_edit::terrain_water(shape.text);
        let t = &mut self.world.terrain;
        let mut level = None;
        card(ui, "Земля", |ui| {
            ui.label(
                RichText::new(format!("Кисть: {}", t.tool.name()))
                    .color(TEXT)
                    .size(FONT_CHIP),
            );
            ui.add(
                egui::Slider::new(&mut t.radius, 0.5..=64.0)
                    .logarithmic(true)
                    .text("радиус, м"),
            )
            .on_hover_text("Alt + колесо в окне — тоже радиус");
            let (range, hint) = match t.tool {
                TerrainTool::Raise | TerrainTool::Lower => {
                    (0.05..=3.0, "На сколько метров за мазок в середине кисти")
                }
                _ => (0.05..=1.0, "Какую долю пути к цели проходит земля за мазок"),
            };
            if t.tool != TerrainTool::Paint {
                t.strength = t.strength.clamp(*range.start(), *range.end());
                ui.add(egui::Slider::new(&mut t.strength, range).text("сила"))
                    .on_hover_text(hint);
            }
            if t.tool == TerrainTool::Paint {
                let current = t
                    .material
                    .clone()
                    .filter(|m| layers.contains(m))
                    .or_else(|| layers.first().cloned());
                ui.label(RichText::new("материал").color(MUTED).size(FONT_SMALL));
                crate::editor::widgets::combo("terrain-paint-material")
                    .selected_text(current.clone().unwrap_or_else(|| "—".into()))
                    .show_ui(ui, |ui| {
                        for m in &layers {
                            if ui
                                .selectable_label(current.as_ref() == Some(m), m)
                                .clicked()
                            {
                                t.material = Some(m.clone());
                            }
                        }
                    });
            }
            if let Some(w) = water {
                ui.add_space(GAP_S);
                let mut v = w;
                let r = ui
                    .add(
                        egui::DragValue::new(&mut v)
                            .speed(0.05)
                            .suffix(" м")
                            .prefix("уровень воды "),
                    )
                    .on_hover_text("Вода заливает всё, что ниже: озёра в низинах и море за краем");
                if r.changed() || r.drag_stopped() {
                    level = Some((v, !r.dragged()));
                }
            }
            ui.label(
                RichText::new(
                    "Левая — кисть, Ctrl — наоборот, Shift — сгладить. Мазок пишется в файл \
                     сцены (terrain.sculpt, terrain.paint), Ctrl+Z отменяет его целиком",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
        });
        if let Some((v, commit)) = level {
            match shape_edit::set_terrain_water(shape.text, v) {
                Ok(text) => self.actions.push(Action::ShapeText { text, commit }),
                Err(e) => tracing::warn!("Уровень воды не записан: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"трава\", color: (0.3, 0.5, 0.2)), (name: \"дорога\", color: (0.4, 0.3, 0.2)), (name: \"вода\", color: (0.1, 0.3, 0.4))],\n    terrain: (\n        land: (chunks: (2, 2), shape: Flat(height: 1.0)),\n        layers: [(material: \"трава\"), (material: \"дорога\")],\n        water: (level: 0.5, material: \"вода\"),\n    ),\n    objects: [],\n)\n";

    #[test]
    fn strokes_go_to_the_file_and_read_back_as_the_same_ground() {
        let raised = stroke_text(
            SCENE,
            TerrainTool::Raise,
            4.0,
            1.0,
            0.0,
            &[[0.0, 0.0], [1.0, 0.0]],
            None,
        )
        .unwrap();
        assert!(
            raised.contains(
                "sculpt: [(brush: Raise, radius: 4.0, strength: 1.0, points: [(0.0, 0.0), (1.0, 0.0)])]"
            ),
            "{raised}"
        );
        let flat = stroke_text(
            &raised,
            TerrainTool::Flatten,
            3.0,
            1.0,
            2.5,
            &[[10.0, 10.0]],
            None,
        )
        .unwrap();
        assert!(flat.contains("height: 2.5"), "{flat}");
        let painted = stroke_text(
            &flat,
            TerrainTool::Paint,
            2.0,
            1.0,
            0.0,
            &[[5.0, 5.0], [6.0, 5.0]],
            Some("дорога"),
        )
        .unwrap();
        assert_eq!(
            painted.matches("material: \"дорога\")").count(),
            3,
            "{painted}"
        );
        let scene = reyvec_space::SpaceScene::parse(&painted).unwrap();
        let map = scene.terrain().unwrap();
        assert!(
            map.height(0.5, 0.0) > 1.5,
            "холм поднялся: {}",
            map.height(0.5, 0.0)
        );
        assert!((map.height(10.0, 10.0) - 2.5).abs() < 1e-3);
        assert_eq!(map.layer(5.0, 5.0), 1, "дорога");
        assert_eq!(shape_edit::terrain_layers(SCENE), vec!["трава", "дорога"]);
        assert_eq!(shape_edit::terrain_water(SCENE), Some(0.5));
        let deeper = shape_edit::set_terrain_water(SCENE, 1.25).unwrap();
        assert_eq!(shape_edit::terrain_water(&deeper), Some(1.25));
    }

    #[test]
    fn ray_finds_the_ground() {
        let scene = reyvec_space::SpaceScene::parse(SCENE).unwrap();
        let map = scene.terrain().unwrap();
        let hit = ground_hit(
            map,
            Vec3::new(0.0, 20.0, 0.0),
            Vec3::new(0.3, -1.0, 0.1).normalize(),
            200.0,
        )
        .expect("попал в землю");
        assert!((hit.y - 1.0).abs() < 1e-3, "{hit}");
        assert!(
            ground_hit(map, Vec3::new(0.0, 20.0, 0.0), Vec3::Y, 200.0).is_none(),
            "вверх — мимо"
        );
    }
}
