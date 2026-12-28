//! Точки крепления в окне (Фб.4, вариант «Тяни и прилипай»).
//!
//! В «Формах» у модели точки видны стрелками-осями (X красная, Y зелёная, Z синяя —
//! куда смотрит деталь) с подписью. Точку выбирают щелчком, тянут мышью по поверхности
//! модели (с Shift — свободно, в плоскости экрана), имя и поворот правят в карточке в
//! углу окна; «+ Точка» в верхней полосе ставит новую туда, куда смотрит камера.
//!
//! В уровне 3D, пока из «Ассетов» тянут модель, у предметов сцены видны их точки;
//! ближайшая к мыши подсвечена, и отпущенная деталь встаёт на неё (`on: (…)`).

use egui::{Align2, CursorIcon, FontId, Pos2, Rect, Response, RichText, Stroke, Ui, vec2};
use glam::Vec3;
use reyvec_sdf::shape_model::Socket;

use super::super::assets::AssetFile;
use super::super::shapes;
use super::super::socket_edit::{self, Placed};
use super::super::space_edit;
use super::super::theme::*;
use super::{Action, EditorUi, ShapeInfo};

/// Радиус кружка точки, точки экрана.
const DOT: f32 = 5.0;
/// Как далеко от мыши точка уровня ещё ловит деталь, точки экрана.
const CATCH: f32 = 48.0;

/// Что помнит окно о точках между кадрами.
#[derive(Default)]
pub(crate) struct SocketUi {
    /// Выбранная точка модели.
    pub selected: Option<String>,
    /// Точку тянут: её имя, текст файла до начала и сдвиг мыши от точки.
    drag: Option<SocketDrag>,
    /// Имя в поле правки (точка, текст).
    rename: Option<(String, String)>,
}

struct SocketDrag {
    name: String,
    text: String,
    socket: Socket,
    /// Плоскость экрана через точку (для Shift и мимо модели).
    normal: Vec3,
    grab: Vec3,
}

/// Точка, где луч встречает плоскость через `point` с нормалью `normal`.
fn plane_hit(o: Vec3, d: Vec3, point: Vec3, normal: Vec3) -> Option<Vec3> {
    let den = d.dot(normal);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (point - o).dot(normal) / den;
    (t > 0.0).then(|| o + d * t)
}

fn round3(p: Vec3) -> [f32; 3] {
    space_edit::rounded(p).map(|v| v as f32)
}

impl EditorUi {
    /// Из модели на экран (как у ламп): `None` — за камерой.
    fn socket_screen(&self, ui: &Ui, shape: &ShapeInfo) -> impl Fn(Vec3) -> Option<Pos2> + use<> {
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = Vec3::from(shape.shift);
        let camera = shape.camera;
        move |at: Vec3| {
            let n = camera.project(at + shift, aspect)?;
            (n.z > 0.0 && n.z <= 1.0).then(|| {
                Pos2::new(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                )
            })
        }
    }

    /// Длина стрелок оси у точки `at`: на экране примерно одинаковая.
    fn axis_length(shape: &ShapeInfo, at: Vec3) -> f32 {
        let eye = shape.camera.eye - Vec3::from(shape.shift);
        (eye.distance(at) * 0.07).clamp(0.05, 2.0)
    }

    /// Стрелки-оси точки, кружок и подпись. `strong` — выбранная или подсвеченная.
    fn paint_socket(
        painter: &egui::Painter,
        to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
        at: Vec3,
        rot: glam::Mat3,
        len: f32,
        name: &str,
        strong: bool,
    ) -> Option<Pos2> {
        let p = to_screen(at)?;
        let width = if strong { 2.5 } else { 1.5 };
        for (axis, color) in [(Vec3::X, BAD), (Vec3::Y, GOOD), (Vec3::Z, SELECT)] {
            if let Some(e) = to_screen(at + rot * axis * len) {
                painter.line_segment([p, e], Stroke::new(width, color));
                if axis == Vec3::Z {
                    painter.circle_filled(e, width + 1.0, color);
                }
            }
        }
        let ring = if strong { ACCENT } else { TEXT };
        painter.circle_filled(p, DOT, PANEL.gamma_multiply(0.9));
        painter.circle_stroke(p, DOT, Stroke::new(width, ring));
        painter.text(
            p + vec2(DOT + 4.0, -DOT - 2.0),
            Align2::LEFT_BOTTOM,
            name,
            FontId::proportional(FONT_SMALL),
            ring,
        );
        Some(p)
    }

    /// Точки модели в «Формах»: рисует их и отдаёт мыши. `true` — мышь занята точкой.
    pub(super) fn socket_marks(
        &mut self,
        ui: &mut Ui,
        response: &Response,
        shape: &ShapeInfo,
        rect: Rect,
    ) -> bool {
        let list = socket_edit::sockets(shape.text);
        if let Some(s) = &self.world.sockets.selected
            && !list.contains_key(s)
            && self.world.sockets.drag.is_none()
        {
            self.world.sockets.selected = None;
        }
        let to_screen = self.socket_screen(ui, shape);
        let painter = ui.painter_at(rect);
        let mut dots = Vec::new();
        for (name, s) in &list {
            let at = Vec3::from(s.at);
            let strong = self.world.sockets.selected.as_deref() == Some(name.as_str());
            let len = Self::axis_length(shape, at);
            if let Some(p) = Self::paint_socket(
                &painter,
                &to_screen,
                at,
                socket_edit::rotation(s.turn),
                len,
                name,
                strong,
            ) {
                dots.push((name.clone(), p));
            }
        }
        // Тянут: точка идёт по поверхности модели под мышью, с Shift — в плоскости экрана.
        if let Some(drag) = &self.world.sockets.drag {
            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    let (o, d) = self.scene_ray(ui, shape, pos);
                    let free = ui.input(|i| i.modifiers.shift);
                    let on_model = (!free)
                        .then(|| shapes::hit(shape.text, shape.hidden, o, d, shape.camera.far))
                        .flatten();
                    let at = on_model.or_else(|| {
                        let p = plane_hit(o, d, drag.grab, drag.normal)?;
                        Some(Vec3::from(drag.socket.at) + (p - drag.grab))
                    });
                    if let Some(at) = at {
                        let socket = Socket {
                            at: round3(at),
                            turn: drag.socket.turn,
                        };
                        let r = socket_edit::set_socket(&drag.text, &drag.name, &socket);
                        self.scene_send(r, false);
                    }
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else {
                self.world.sockets.drag = None;
                self.actions.push(Action::EndEdit);
            }
            return true;
        }
        let under = |p: Option<Pos2>| {
            let p = p?;
            dots.iter()
                .filter(|(_, d)| d.distance(p) <= DOT + 5.0)
                .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
                .map(|(n, _)| n.clone())
        };
        if under(response.hover_pos()).is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        let pressed = ui.input(|i| i.pointer.press_origin());
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(name) = under(pressed)
            && let Some(pos) = pressed
            && let Some(s) = list.get(&name)
        {
            let (o, d) = self.scene_ray(ui, shape, pos);
            let at = Vec3::from(s.at);
            let normal = -d;
            self.world.sockets.drag = Some(SocketDrag {
                name: name.clone(),
                text: shape.text.to_owned(),
                socket: *s,
                normal,
                grab: plane_hit(o, d, at, normal).unwrap_or(at),
            });
            self.world.sockets.selected = Some(name);
            return true;
        }
        if response.clicked_by(egui::PointerButton::Primary) {
            if let Some(name) = under(response.interact_pointer_pos()) {
                self.world.sockets.selected = Some(name);
                return true;
            }
            self.world.sockets.selected = None;
        }
        false
    }

    /// «+ Точка»: новая точка там, куда смотрит середина окна (на поверхности модели).
    pub(super) fn add_socket(&mut self, ui: &Ui, shape: &ShapeInfo) {
        let list = socket_edit::sockets(shape.text);
        let name = socket_edit::new_name(&list);
        let screen = self.shape_screen(ui, shape);
        let (o, d) = self.scene_ray(ui, shape, screen.center());
        let at =
            shapes::hit(shape.text, shape.hidden, o, d, shape.camera.far).unwrap_or(Vec3::ZERO);
        let socket = Socket {
            at: round3(at),
            turn: [0.0; 3],
        };
        match socket_edit::set_socket(shape.text, &name, &socket) {
            Ok(text) => {
                self.world.sockets.selected = Some(name.clone());
                self.world.sockets.rename = Some((name.clone(), name.clone()));
                self.scene_note(format!(
                    "Точка «{name}»: тяните её кружок мышью, имя и поворот — в карточке"
                ));
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Err(e) => self.scene_note(format!("Точка не встала: {}", e.0)),
        }
    }

    /// Карточка выбранной точки в правом нижнем углу окна: имя, поворот, «Убрать».
    pub(super) fn socket_card(&mut self, ui: &mut Ui, shape: &ShapeInfo, rect: Rect) {
        let Some(name) = self.world.sockets.selected.clone() else {
            return;
        };
        let list = socket_edit::sockets(shape.text);
        let Some(socket) = list.get(&name).copied() else {
            return;
        };
        let size = vec2(260.0, 118.0);
        let area = Rect::from_min_size(rect.right_bottom() - size - vec2(12.0, 12.0), size);
        ui.painter()
            .rect_filled(area, RADIUS_S, PANEL.gamma_multiply(0.95));
        ui.painter().rect_stroke(
            area,
            RADIUS_S,
            Stroke::new(LINE, BORDER),
            egui::StrokeKind::Inside,
        );
        let mut send = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area.shrink(GAP_M))
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.label(
                    RichText::new("Точка крепления")
                        .size(FONT_CHIP)
                        .color(TEXT_DIM),
                );
                let edit = self
                    .world
                    .sockets
                    .rename
                    .get_or_insert_with(|| (name.clone(), name.clone()));
                if edit.0 != name {
                    *edit = (name.clone(), name.clone());
                }
                let r = ui.add(
                    super::super::widgets::line(&mut edit.1)
                        .desired_width(f32::INFINITY)
                        .hint_text("имя точки"),
                );
                let done = r.lost_focus() && edit.1.trim() != name;
                if done {
                    send = Some(
                        socket_edit::rename_socket(shape.text, &name, &edit.1)
                            .map(|t| (t, Some(edit.1.trim().to_owned()))),
                    );
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Поворот").size(FONT_SMALL).color(TEXT_DIM))
                        .on_hover_text(
                            "Градусы вокруг X, Y, Z модели. Синяя стрелка — куда смотрит \
                             деталь, поставленная на точку",
                        );
                    let mut turn = socket.turn;
                    let mut changed = false;
                    for v in &mut turn {
                        changed |= ui
                            .add(egui::DragValue::new(v).speed(1.0).suffix("°"))
                            .changed();
                    }
                    if changed {
                        let s = Socket { turn, ..socket };
                        send =
                            Some(socket_edit::set_socket(shape.text, &name, &s).map(|t| (t, None)));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "({}, {}, {})",
                            socket_edit::label(socket.at[0]),
                            socket_edit::label(socket.at[1]),
                            socket_edit::label(socket.at[2])
                        ))
                        .size(FONT_SMALL)
                        .color(MUTED),
                    );
                    if ui
                        .button(RichText::new("Убрать").size(FONT_CHIP))
                        .on_hover_text("Убрать точку из модели")
                        .clicked()
                    {
                        send =
                            Some(socket_edit::remove_socket(shape.text, &name).map(|t| (t, None)));
                    }
                });
            },
        );
        match send {
            Some(Ok((text, renamed))) => {
                if let Some(n) = renamed {
                    self.world.sockets.selected = Some(n.clone());
                    self.world.sockets.rename = Some((n.clone(), n));
                }
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Some(Err(e)) => self.scene_note(e.0),
            None => {}
        }
    }

    /// Пд.2: у выбранного предмета уровня (модели, рецепта вроде дома, глины или модели
    /// glTF с узлами `SOCKET_`) его точки крепления видны всегда, с подписью: сразу ясно,
    /// куда можно поставить деталь.
    fn selected_sockets(&self, ui: &Ui, shape: &ShapeInfo, rect: Rect) {
        let name = match (self.world.shape_selected.as_slice(), self.world.space.mark) {
            ([i], _) => space_edit::objects(shape.text)
                .get(*i)
                .cloned()
                .flatten()
                .map(|o| o.name),
            ([], Some(super::space::Mark::Mesh(i))) => space_edit::meshes(shape.text)
                .get(i)
                .cloned()
                .flatten()
                .map(|m| m.name),
            _ => None,
        };
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            return;
        };
        let all: Vec<Placed> = socket_edit::scene_sockets(shape.text, shape.root)
            .into_iter()
            .filter(|p| p.object == name)
            .collect();
        if all.is_empty() {
            return;
        }
        let to_screen = self.socket_screen(ui, shape);
        let painter = ui.painter_at(rect);
        for p in &all {
            let len = Self::axis_length(shape, p.at);
            Self::paint_socket(&painter, &to_screen, p.at, p.rot, len, &p.socket, false);
        }
    }

    /// Деталь из «Ассетов» тянут над уровнем: видны точки предметов, ближайшая к мыши
    /// подсвечена. Ответ — она (если мышь рядом).
    pub(super) fn socket_targets(
        &self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
        rect: Rect,
    ) -> Option<Placed> {
        let dragging_model = response.dnd_hover_payload::<AssetFile>().is_some_and(|f| {
            f.0.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(shapes::is_shape)
        });
        if !dragging_model {
            self.selected_sockets(ui, shape, rect);
            return None;
        }
        let all = socket_edit::scene_sockets(shape.text, shape.root);
        if all.is_empty() {
            return None;
        }
        let to_screen = self.socket_screen(ui, shape);
        let mouse = response.hover_pos()?;
        let near = all
            .iter()
            .filter_map(|p| Some((p, to_screen(p.at)?)))
            .map(|(p, s)| (p, s.distance(mouse)))
            .filter(|(_, d)| *d <= CATCH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| p.clone());
        let painter = ui.painter_at(rect);
        for p in &all {
            let strong = near.as_ref() == Some(p);
            let len = Self::axis_length(shape, p.at);
            let name = if strong {
                format!("{} · {}", p.object, p.socket)
            } else {
                p.socket.clone()
            };
            Self::paint_socket(&painter, &to_screen, p.at, p.rot, len, &name, strong);
        }
        if let Some(p) = &near
            && let Some(s) = to_screen(p.at)
        {
            painter.line_segment([mouse, s], Stroke::new(1.5, ACCENT));
            painter.circle_stroke(s, DOT + 4.0, Stroke::new(2.0, ACCENT));
        }
        near
    }
}
