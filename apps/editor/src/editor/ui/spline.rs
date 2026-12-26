//! Сплайны в уровне 3D (Ур.12, как Spline у Unreal): значок «путь» под ручками. Щелчок по
//! земле добавляет точку в конец выбранного сплайна, точку тянут мышью, Ctrl+щелчок по
//! точке её убирает. Вдоль кривой движок ставит то, что записано в сплайне: столбы и
//! жерди забора, полосу дороги, стену или ничего (путь для врагов и камер).

use egui::{Pos2, Response, RichText, Stroke, Ui};
use glam::Vec3;
use reyvec_space::space_file::SplineEntry;

use super::super::shape_edit::{self, SplineInfo};
use super::super::theme::*;
use super::terrain::ground_hit;
use super::{Action, EditorUi, ShapeInfo, card};

/// Что помнит инструмент сплайнов между кадрами.
#[derive(Default)]
pub(crate) struct SplineUi {
    /// Режим «Сплайны» включён: левая кнопка ставит и тянет точки.
    pub on: bool,
    /// Какой сплайн правится (номер в `splines`).
    pub current: usize,
    drag: Option<PointDrag>,
}

/// Тянут точку сплайна.
struct PointDrag {
    point: usize,
    last: Option<String>,
}

/// Готовый сплайн: имя, подсказка, материал (имя, цвет), по земле и что вдоль.
/// Материал готового сплайна: имя и цвет («» — без материала).
type Mat = (&'static str, [f64; 3]);

const PRESETS: &[(&str, &str, Mat, &str)] = &[
    (
        "Забор",
        "Столбы через 2 м и две жерди",
        ("доска", [0.45, 0.32, 0.20]),
        "[Row(shape: Box(size: (0.15, 1.2, 0.15), round: 0.02), step: 2.0, lift: 0.6), \
         Strip(width: 0.06, height: 0.12, step: 1.0, lift: 0.95), \
         Strip(width: 0.06, height: 0.12, step: 1.0, lift: 0.45)]",
    ),
    (
        "Дорога",
        "Полоса шириной 4 м по земле",
        ("дорога", [0.55, 0.48, 0.38]),
        "[Strip(width: 4.0, height: 0.12, step: 1.0, lift: 0.0)]",
    ),
    (
        "Стена",
        "Каменная стена высотой 2,5 м",
        ("камень стены", [0.50, 0.48, 0.45]),
        "[Strip(width: 0.5, height: 2.5, step: 2.0, lift: 1.2)]",
    ),
    (
        "Путь",
        "Только кривая: путь врага, камеры или поезда",
        ("", [0.0; 3]),
        "[]",
    ),
];

/// Текст сцены с новым сплайном из готовых и его номер.
pub(crate) fn add_preset(text: &str, preset: usize) -> Result<(String, usize), String> {
    let (name, _, (mat, color), along) = PRESETS.get(preset).ok_or("нет такого сплайна")?;
    let mut out = text.to_owned();
    if !mat.is_empty() {
        out = shape_edit::ensure_material(&out, mat, *color)
            .map_err(|e| e.0)?
            .0;
    }
    let have = shape_edit::splines(&out);
    let base = name.to_lowercase();
    let mut unique = base.clone();
    let mut n = 2;
    while have.iter().any(|s| s.name == unique) {
        unique = format!("{base} {n}");
        n += 1;
    }
    let entry = format!(
        "(name: {}, material: {}, ground: true, points: [], along: {along})",
        shape_edit::quoted(&unique),
        shape_edit::quoted(mat)
    );
    let out = shape_edit::spline_add(&out, &entry).map_err(|e| e.0)?;
    Ok((out, have.len()))
}

/// Кривая сплайна точками через `step` м (для рисования в окне и плоских видах).
pub(crate) fn curve(s: &SplineInfo, step: f32) -> Vec<Vec3> {
    SplineEntry {
        name: s.name.clone(),
        material: String::new(),
        points: s.points.clone(),
        closed: s.closed,
        ground: s.ground,
        along: Vec::new(),
    }
    .samples(step)
    .into_iter()
    .map(|(p, _)| p)
    .collect()
}

impl EditorUi {
    /// Инструмент сплайнов включён (в уровне).
    pub(super) fn splining(&self, shape: &ShapeInfo) -> bool {
        self.world.spline.on && shape.scene
    }

    /// Точка уровня под мышью: земля, иначе поверхность предмета или пол.
    fn spline_spot(&self, ui: &Ui, shape: &ShapeInfo, p: Pos2, ground: bool) -> Vec3 {
        let (o, d) = self.scene_ray(ui, shape, p);
        if let Some(map) = shape.terrain
            && let Some(hit) = ground_hit(map, o, d, shape.camera.far)
        {
            return hit;
        }
        let mut at = self.scene_point(ui, shape, p);
        if ground && let Some(map) = shape.terrain {
            at.y = map.height(at.x, at.z);
        }
        at
    }

    /// Мышь в окне уровня, пока включены сплайны. Ответ — мышь занята.
    pub(super) fn spline_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
    ) -> bool {
        if !self.splining(shape) {
            self.world.spline.drag = None;
            return false;
        }
        let all = shape_edit::splines(shape.text);
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = Vec3::from(shape.shift);
        let to_screen = |p: Vec3| {
            let n = shape.camera.project(p + shift, aspect)?;
            Some(Pos2::new(
                screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                screen.top() + (0.5 - n.y * 0.5) * screen.height(),
            ))
        };
        let current = self.world.spline.current.min(all.len().saturating_sub(1));
        let painter = ui.painter_at(screen);
        // Кривые: выбранная ярче, точки — кружками.
        for (k, s) in all.iter().enumerate() {
            let color = if k == current { ACCENT } else { MUTED };
            // По земле — линия идёт по ней, как то, что стоит вдоль.
            let on_ground = |p: Vec3| match shape.terrain.filter(|_| s.ground) {
                Some(map) => Vec3::new(p.x, map.height(p.x, p.z), p.z),
                None => p,
            };
            let line: Vec<Pos2> = curve(s, 0.5)
                .into_iter()
                .filter_map(|p| to_screen(on_ground(p) + Vec3::Y * 0.05))
                .collect();
            painter.add(egui::Shape::line(line, Stroke::new(2.0, color)));
            if k == current {
                for p in &s.points {
                    if let Some(q) = to_screen(Vec3::from(*p)) {
                        painter.circle(q, 5.0, PANEL, Stroke::new(2.0, ACCENT));
                    }
                }
            }
        }
        let Some(s) = all.get(current) else {
            return response.hovered();
        };
        let mouse = response.interact_pointer_pos().or(response.hover_pos());
        let near = mouse.and_then(|m| {
            s.points
                .iter()
                .enumerate()
                .filter_map(|(i, p)| Some((i, to_screen(Vec3::from(*p))?.distance(m))))
                .filter(|(_, d)| *d < 9.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        });
        let ctrl = ui.input(|i| i.modifiers.command);
        // Тянуть точку.
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(i) = near
        {
            self.world.spline.drag = Some(PointDrag {
                point: i,
                last: None,
            });
        }
        if let (true, Some(m)) = (response.dragged_by(egui::PointerButton::Primary), mouse)
            && let Some(d) = &self.world.spline.drag
            && d.point < s.points.len()
        {
            let at = self.spline_spot(ui, shape, m, s.ground);
            let mut pts = s.points.clone();
            pts[d.point] = at.to_array();
            if let Ok(text) = shape_edit::spline_set(
                shape.text,
                current,
                "points",
                &shape_edit::spline_points_text(&pts),
            ) && let Some(d) = self.world.spline.drag.as_mut()
            {
                d.last = Some(text.clone());
                self.actions.push(Action::ShapeText {
                    text,
                    commit: false,
                });
            }
        }
        if response.drag_stopped()
            && let Some(d) = self.world.spline.drag.take()
            && let Some(text) = d.last
        {
            self.actions.push(Action::TerrainStroke {
                text,
                label: format!("сплайн «{}»: точка {}", s.name, d.point + 1),
            });
        }
        // Щелчок: по точке с Ctrl — убрать, по земле — новая точка в конец.
        if response.clicked_by(egui::PointerButton::Primary)
            && let Some(m) = mouse
        {
            let mut pts = s.points.clone();
            let label = match (near, ctrl) {
                (Some(i), true) => {
                    pts.remove(i);
                    format!("сплайн «{}»: убрана точка {}", s.name, i + 1)
                }
                (Some(_), false) => return true,
                (None, _) => {
                    pts.push(self.spline_spot(ui, shape, m, s.ground).to_array());
                    format!("сплайн «{}»: точка {}", s.name, pts.len())
                }
            };
            match shape_edit::spline_set(
                shape.text,
                current,
                "points",
                &shape_edit::spline_points_text(&pts),
            ) {
                Ok(text) => self.actions.push(Action::TerrainStroke { text, label }),
                Err(e) => tracing::warn!("Сплайн не записан: {}", e.0),
            }
        }
        true
    }

    /// Карточка «Сплайны» в инспекторе.
    pub(super) fn spline_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let all = shape_edit::splines(shape.text);
        let current = self.world.spline.current.min(all.len().saturating_sub(1));
        let mut new: Option<Result<(String, usize), String>> = None;
        let mut edit: Option<Result<String, super::super::ron_edit::EditError>> = None;
        let pick = &mut self.world.spline.current;
        card(ui, "Сплайны", |ui| {
            if all.is_empty() {
                ui.label(
                    RichText::new("Сплайнов пока нет: добавьте забор, дорогу, стену или путь")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            }
            for (k, s) in all.iter().enumerate() {
                if ui
                    .selectable_label(
                        k == current,
                        format!("{} · точек {}", s.name, s.points.len()),
                    )
                    .on_hover_text("Этот сплайн правит мышь")
                    .clicked()
                {
                    *pick = k;
                }
            }
            ui.add_space(GAP_S);
            ui.horizontal_wrapped(|ui| {
                for (i, (name, hint, _, _)) in PRESETS.iter().enumerate() {
                    if ui
                        .button(format!("+ {name}"))
                        .on_hover_text(*hint)
                        .clicked()
                    {
                        new = Some(add_preset(shape.text, i));
                    }
                }
            });
            if let Some(s) = all.get(current) {
                ui.add_space(GAP_S);
                let mut ground = s.ground;
                if ui
                    .checkbox(&mut ground, "по земле")
                    .on_hover_text("Всё вдоль стоит на земле, а не на кривой")
                    .changed()
                {
                    edit = Some(shape_edit::spline_set(
                        shape.text,
                        current,
                        "ground",
                        if ground { "true" } else { "false" },
                    ));
                }
                let mut closed = s.closed;
                if ui
                    .checkbox(&mut closed, "замкнуть")
                    .on_hover_text("Последняя точка соединяется с первой: ограда вокруг поля")
                    .changed()
                {
                    edit = Some(shape_edit::spline_set(
                        shape.text,
                        current,
                        "closed",
                        if closed { "true" } else { "false" },
                    ));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!s.points.is_empty(), egui::Button::new("Убрать последнюю"))
                        .clicked()
                    {
                        let pts = &s.points[..s.points.len() - 1];
                        edit = Some(shape_edit::spline_set(
                            shape.text,
                            current,
                            "points",
                            &shape_edit::spline_points_text(pts),
                        ));
                    }
                    if ui.button("Удалить сплайн").clicked() {
                        edit = Some(shape_edit::spline_remove(shape.text, current));
                    }
                });
            }
            ui.label(
                RichText::new(
                    "Щелчок по земле — точка в конец, точку можно тянуть, Ctrl+щелчок — убрать. \
                     Сплайн пишется в файл сцены (splines), что вдоль — в его along",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
        });
        match new {
            Some(Ok((text, k))) => {
                self.world.spline.current = k;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Some(Err(e)) => tracing::warn!("Сплайн не добавлен: {e}"),
            None => {}
        }
        match edit {
            Some(Ok(text)) => self.actions.push(Action::ShapeText { text, commit: true }),
            Some(Err(e)) => tracing::warn!("Сплайн не записан: {}", e.0),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"трава\", color: (0.3, 0.5, 0.2))],\n    terrain: (\n        land: (chunks: (2, 2), shape: Flat(height: 1.0)),\n        layers: [(material: \"трава\")],\n    ),\n    objects: [],\n)\n";

    #[test]
    fn fence_preset_with_points_becomes_posts_and_rails() {
        let (text, k) = add_preset(SCENE, 0).unwrap();
        assert_eq!(k, 0);
        let (text, k2) = add_preset(&text, 0).unwrap();
        assert_eq!(k2, 1);
        let all = shape_edit::splines(&text);
        assert_eq!(all[1].name, "забор 2", "имена не повторяются");
        assert!(all[0].ground && all[0].points.is_empty());
        let pts = [[0.0, 1.0, 0.0], [8.0, 1.0, 0.0], [8.0, 1.0, 8.0]];
        let text =
            shape_edit::spline_set(&text, 0, "points", &shape_edit::spline_points_text(&pts))
                .unwrap();
        assert_eq!(shape_edit::splines(&text)[0].points, pts.to_vec());
        let scene =
            reyvec_space::SpaceScene::parse(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let n = scene.objects().len();
        assert!(n > 20, "столбы и жерди: {n}");
        assert!(scene.objects().iter().all(|o| o.name.starts_with("забор ")));
        let closed = shape_edit::spline_set(&text, 0, "closed", "true").unwrap();
        assert!(shape_edit::splines(&closed)[0].closed);
        let gone = shape_edit::spline_remove(&closed, 0).unwrap();
        let left = shape_edit::splines(&gone);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].name, "забор 2");
        reyvec_space::SpaceScene::parse(&gone).unwrap();
        assert_eq!(
            curve(&shape_edit::splines(&text)[0], 1.0)[0],
            Vec3::new(0.0, 1.0, 0.0)
        );
    }
}
