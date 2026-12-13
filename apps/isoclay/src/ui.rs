//! Панели IsoClay: полоса команд сверху, слои слева, правка справа, цена внизу. Середина
//! пустая: там движок рисует подставку, а мышь крутит камеру.

use std::path::PathBuf;

use egui::{Color32, Frame, Key, KeyboardShortcut, Margin, Modifiers, PointerButton, Sense};
use reyvec_sdf::shape_model::ModelStyle;
use reyvec_sdf::shape3d::Axis;
use reyvec_sdf::{Edit, EditOp, Shape3};
use reyvec_shape_doc::{Command, kind_name, pick};

use crate::colors;
use crate::fields;
use crate::grab::{self, Grab, Kind};
use crate::model::Model;
use crate::view::Orbit;

const PANEL: Color32 = Color32::from_rgb(30, 31, 34);
const DIM: Color32 = Color32::from_rgb(130, 132, 138);
const BAD: Color32 = Color32::from_rgb(235, 110, 100);
const ROW_HEIGHT: f32 = 22.0;

/// Что просит интерфейс у программы.
#[derive(Debug, PartialEq)]
pub enum Action {
    Open(PathBuf),
    /// Новая модель: файл с одним шаром рядом с другими моделями.
    New,
    Save,
    /// Вписать модель в окно (новое место на подставке и камера).
    Fit,
    /// Сделать без вопроса (после ответа о несохранённом).
    Then(After),
}

/// Что сделать после вопроса «Сохранить?».
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    Quit,
    Open(PathBuf),
    New,
}

/// Что интерфейс знает о кадре.
pub struct Info<'a> {
    pub gpu_ms: Option<f32>,
    pub space_error: Option<&'a str>,
    pub message: Option<&'a (bool, String)>,
}

#[derive(Default)]
pub struct Ui {
    pub selected: Option<u32>,
    /// Окно «Открыть»: список моделей.
    pub open_list: Option<Vec<(PathBuf, String)>>,
    /// Где искать модели для «Открыть».
    pub roots: Vec<PathBuf>,
    /// Спросить, сохранить ли, а потом сделать это.
    pub ask: Option<After>,
    /// Текст имени правки, пока его печатают.
    name_edit: Option<(u32, String)>,
    /// Прямоугольник окна просмотра (точки интерфейса).
    pub viewport: Option<egui::Rect>,
    /// Заготовка с полки: щелчок по модели добавляет её (Alt — вырезает). `None` — щелчок
    /// выбирает слой.
    pub tool: Option<usize>,
    /// Шов меняют колесом с Shift: когда колесо крутили в последний раз (все щелчки
    /// колеса подряд — одна отмена).
    wheel_group: Option<std::time::Instant>,
    /// Слой ведут мышью (G / R / S).
    pub grab: Option<Grab>,
}

/// Знак операции в списке слоёв.
fn op_sign(op: EditOp) -> &'static str {
    match op {
        EditOp::Add => "+",
        EditOp::Cut => "−",
        EditOp::Keep => "∩",
    }
}

fn op_name(op: EditOp) -> &'static str {
    match op {
        EditOp::Add => "Добавить",
        EditOp::Cut => "Вырезать",
        EditOp::Keep => "Оставить общее",
    }
}

/// Положение формы правки (её верхний `Move`, можно под `Paint`).
pub fn position(shape: &Shape3) -> Option<[f32; 3]> {
    match shape {
        Shape3::Move { at, .. } => Some(*at),
        Shape3::Paint { shape, .. } | Shape3::Mirror { shape, .. } => position(shape),
        _ => None,
    }
}

/// Форма, поставленная в `at`: у верхнего `Move` меняется место, без него — новый.
pub fn with_position(shape: &Shape3, at: [f32; 3]) -> Shape3 {
    match shape {
        Shape3::Move {
            turn, scale, shape, ..
        } => Shape3::Move {
            at,
            turn: *turn,
            scale: *scale,
            shape: shape.clone(),
        },
        Shape3::Paint { material, shape } => Shape3::Paint {
            material: *material,
            shape: Box::new(with_position(shape, at)),
        },
        Shape3::Mirror {
            axis,
            smooth,
            shape,
        } => Shape3::Mirror {
            axis: *axis,
            smooth: *smooth,
            shape: Box::new(with_position(shape, at)),
        },
        other => other.clone().placed(at, [0.0; 3]),
    }
}

/// Отражена ли форма зеркалом по X (снаружи, можно под `Paint`).
pub fn mirrored_x(shape: &Shape3) -> bool {
    match shape {
        Shape3::Mirror { axis: Axis::X, .. } => true,
        Shape3::Paint { shape, .. } => mirrored_x(shape),
        _ => false,
    }
}

/// Включить или снять зеркало по X (плоскость x = 0 модели). Цвет остаётся снаружи.
pub fn toggle_mirror_x(shape: &Shape3) -> Shape3 {
    match shape {
        Shape3::Mirror {
            axis: Axis::X,
            shape,
            ..
        } => shape.as_ref().clone(),
        Shape3::Paint { material, shape } => Shape3::Paint {
            material: *material,
            shape: Box::new(toggle_mirror_x(shape)),
        },
        other => Shape3::Mirror {
            axis: Axis::X,
            smooth: 0.0,
            shape: Box::new(other.clone()),
        },
    }
}

/// Заготовки новых правок размером `r`.
fn new_shapes(r: f32) -> [(&'static str, Shape3); 6] {
    [
        ("Шар", Shape3::Sphere { radius: r }),
        (
            "Коробка",
            Shape3::Box {
                size: [r * 2.0; 3],
                round: 0.0,
            },
        ),
        (
            "Капсула",
            Shape3::Capsule {
                height: r * 2.0,
                radius: r * 0.5,
            },
        ),
        (
            "Цилиндр",
            Shape3::Cylinder {
                height: r * 2.0,
                radius: r,
                round: 0.0,
            },
        ),
        (
            "Тор",
            Shape3::Torus {
                radius: r,
                thickness: r * 0.3,
            },
        ),
        (
            "Конус",
            Shape3::Cone {
                height: r * 2.0,
                bottom: r,
                top: 0.0,
                round: 0.0,
            },
        ),
    ]
}

impl Ui {
    /// Весь интерфейс кадра. Камера крутится здесь же, мышью в окне просмотра.
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        model: Option<&mut Model>,
        orbit: &mut Orbit,
        info: &Info,
    ) -> Vec<Action> {
        let mut out = Vec::new();
        let mut model = model;
        self.shortcuts(ui.ctx(), model.as_deref_mut(), &mut out);
        egui::Panel::top("isoclay-bar")
            .frame(
                Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(8, 6)),
            )
            .show(ui, |ui| self.bar(ui, model.as_deref_mut(), &mut out));
        egui::Panel::bottom("isoclay-status")
            .frame(
                Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(8, 4)),
            )
            .show(ui, |ui| status(ui, model.as_deref(), info));
        if let Some(m) = model.as_deref_mut() {
            egui::Panel::left("isoclay-layers")
                .default_size(260.0)
                .resizable(true)
                .frame(Frame::NONE.fill(PANEL).inner_margin(Margin::same(8)))
                .show(ui, |ui| self.layers(ui, m));
            egui::Panel::right("isoclay-edit")
                .default_size(280.0)
                .resizable(true)
                .frame(Frame::NONE.fill(PANEL).inner_margin(Margin::same(8)))
                .show(ui, |ui| self.edit_panel(ui, m));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            self.viewport = Some(rect);
            if model.is_none() {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Откройте модель: «Открыть» вверху или перетащите файл .rshape в окно",
                    egui::FontId::proportional(18.0),
                    DIM,
                );
            }
            if let (Some(m), true) = (model.as_deref_mut(), self.grab.is_some()) {
                self.lead_grab(ui, m, orbit, rect, &resp);
                return;
            }
            if self.tool.is_some()
                && let (Some(m), Some(pos)) = (model.as_deref(), resp.hover_pos())
            {
                self.ghost(ui, m, orbit, rect, pos);
            }
            if resp.clicked()
                && let (Some(m), Some(pos)) = (model.as_deref_mut(), resp.interact_pointer_pos())
            {
                let alt = ui.input(|i| i.modifiers.alt);
                self.click(m, orbit, rect, pos, alt);
            }
            let d = resp.drag_delta();
            if resp.dragged_by(PointerButton::Primary) {
                orbit.orbit(d.x, d.y);
            } else if resp.dragged_by(PointerButton::Secondary)
                || resp.dragged_by(PointerButton::Middle)
            {
                orbit.pan(d.x, d.y);
            }
            if resp.hovered() {
                let (wheel, shift) = ui.input(|i| {
                    // С Shift egui отдаёт колесо по горизонтали.
                    let d = i.smooth_scroll_delta;
                    (d.y + d.x, i.modifiers.shift)
                });
                if wheel != 0.0 {
                    match (shift, model.as_deref_mut()) {
                        (true, Some(m)) => self.wheel_smooth(m, wheel),
                        _ => orbit.zoom(wheel / 50.0),
                    }
                }
            }
            self.end_wheel(model.as_deref_mut());
        });
        self.open_window(ui.ctx(), &mut out);
        self.close_window(ui.ctx(), model.as_deref(), &mut out);
        out
    }

    fn shortcuts(&mut self, ctx: &egui::Context, model: Option<&mut Model>, out: &mut Vec<Action>) {
        let typing = ctx.egui_wants_keyboard_input();
        let key = |m: Modifiers, k: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)))
        };
        if key(Modifiers::COMMAND, Key::O) {
            self.show_open();
        }
        if key(Modifiers::COMMAND, Key::N) {
            out.push(Action::New);
        }
        let Some(m) = model else {
            return;
        };
        if key(Modifiers::COMMAND, Key::S) {
            out.push(Action::Save);
        }
        if typing {
            return;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
            m.redo();
        } else if key(Modifiers::COMMAND, Key::Z) {
            m.undo();
        }
        if key(Modifiers::NONE, Key::F) {
            out.push(Action::Fit);
        }
        if self.grab.is_some() {
            if key(Modifiers::NONE, Key::Escape) {
                self.cancel_grab(m);
            } else if key(Modifiers::NONE, Key::Enter) {
                self.finish_grab(m);
            }
            return;
        }
        if key(Modifiers::NONE, Key::Escape) {
            self.tool = None;
        }
        if let Some(i) = self.selected.and_then(|id| m.doc.index_of(id)) {
            for (k, kind) in [
                (Key::G, Kind::Move),
                (Key::R, Kind::Turn),
                (Key::S, Kind::Scale),
            ] {
                if key(Modifiers::NONE, k) {
                    let e = &m.doc.edits()[i];
                    self.grab = Some(Grab::new(kind, e.id, e.shape.clone()));
                    m.doc.begin_group();
                }
            }
        }
        // Стрелки — соседний слой, с Alt — переставить слой.
        let up = key(Modifiers::NONE, Key::ArrowUp);
        let down = key(Modifiers::NONE, Key::ArrowDown);
        let move_up = key(Modifiers::ALT, Key::ArrowUp);
        let move_down = key(Modifiers::ALT, Key::ArrowDown);
        let n = m.doc.edits().len();
        if let Some(i) = self.selected.and_then(|id| m.doc.index_of(id)) {
            let id = m.doc.edits()[i].id;
            if up && i > 0 {
                self.selected = Some(m.doc.edits()[i - 1].id);
            } else if down && i + 1 < n {
                self.selected = Some(m.doc.edits()[i + 1].id);
            } else if move_up && i > 0 {
                m.apply(Command::Move { id, to: i - 1 }).ok();
            } else if move_down && i + 1 < n {
                m.apply(Command::Move { id, to: i + 1 }).ok();
            }
            self.name_edit = None;
        } else if (up || down) && n > 0 {
            self.selected = Some(m.doc.edits()[0].id);
        }
        if let Some(id) = self.selected {
            if key(Modifiers::NONE, Key::Delete) {
                self.remove(m, id);
            }
            if key(Modifiers::NONE, Key::H)
                && let Some(i) = m.doc.index_of(id)
            {
                let hidden = !m.doc.edits()[i].hidden;
                m.apply(Command::SetHidden { id, hidden }).ok();
            }
        }
    }

    pub fn show_open(&mut self) {
        self.open_list = Some(crate::model::list_models(&self.roots));
    }

    fn bar(&mut self, ui: &mut egui::Ui, model: Option<&mut Model>, out: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            if ui
                .button("Новая")
                .on_hover_text("Ctrl+N: модель с одним шаром")
                .clicked()
            {
                out.push(Action::New);
            }
            if ui.button("Открыть…").on_hover_text("Ctrl+O").clicked() {
                self.show_open();
            }
            let Some(m) = model else {
                return;
            };
            if ui
                .add_enabled(m.doc.dirty, egui::Button::new("Сохранить"))
                .on_hover_text("Ctrl+S")
                .clicked()
            {
                out.push(Action::Save);
            }
            ui.separator();
            if ui
                .add_enabled(m.doc.can_undo(), egui::Button::new("Отменить"))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                m.undo();
            }
            if ui
                .add_enabled(m.doc.can_redo(), egui::Button::new("Повторить"))
                .on_hover_text("Ctrl+Y")
                .clicked()
            {
                m.redo();
            }
            ui.separator();
            let style = m.doc.state().style;
            let mut pick = style;
            egui::ComboBox::from_id_salt("isoclay-style")
                .selected_text(style_name(style))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut pick,
                        ModelStyle::Smooth,
                        style_name(ModelStyle::Smooth),
                    );
                    ui.selectable_value(
                        &mut pick,
                        ModelStyle::Faceted,
                        style_name(ModelStyle::Faceted),
                    );
                })
                .response
                .on_hover_text("Стиль модели: от него шов новой правки");
            if pick != style {
                m.apply(Command::SetStyle(pick)).ok();
            }
            if ui
                .button("Вписать")
                .on_hover_text("F: модель в середину окна")
                .clicked()
            {
                out.push(Action::Fit);
            }
            ui.separator();
            if ui
                .selectable_label(self.tool.is_none(), "Выбор")
                .on_hover_text("Щелчок по модели выбирает слой (Esc)")
                .clicked()
            {
                self.tool = None;
            }
            for (k, (name, _)) in new_shapes(1.0).iter().enumerate() {
                if ui
                    .selectable_label(self.tool == Some(k), *name)
                    .on_hover_text("Щелчок по модели добавляет, с Alt — вырезает")
                    .clicked()
                {
                    self.tool = Some(k);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dirty = if m.doc.dirty { " •" } else { "" };
                ui.label(format!("{}{dirty}", m.name()))
                    .on_hover_text(m.path.display().to_string());
            });
        });
    }

    fn layers(&mut self, ui: &mut egui::Ui, m: &mut Model) {
        ui.horizontal(|ui| {
            ui.strong(format!("Слои ({})", m.doc.edits().len()));
            ui.menu_button("+ Правка", |ui| {
                let r = (m.at.radius * 0.25).max(0.02);
                for (name, shape) in new_shapes(r) {
                    if ui.button(name).clicked() {
                        self.insert(m, shape);
                        ui.close();
                    }
                }
            });
        });
        ui.label(
            egui::RichText::new("по порядку: верхняя правка первая")
                .color(DIM)
                .small(),
        );
        ui.separator();
        let count = m.doc.edits().len();
        let mut select = None;
        let mut hide = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, count, |ui, rows| {
                for i in rows {
                    let e = &m.doc.edits()[i];
                    ui.horizontal(|ui| {
                        let mut visible = !e.hidden;
                        if ui
                            .checkbox(&mut visible, "")
                            .on_hover_text("Видно (H)")
                            .changed()
                        {
                            hide = Some((e.id, !visible));
                        }
                        let text = format!("{}  {}", op_sign(e.op), layer_name(e));
                        let text = if e.hidden {
                            egui::RichText::new(text).color(DIM)
                        } else {
                            egui::RichText::new(text)
                        };
                        // Строка во всю ширину, текст слева (пустое место растёт справа).
                        let row = ui.add(
                            egui::Button::selectable(
                                self.selected == Some(e.id),
                                (text, egui::Atom::grow()),
                            )
                            .min_size(egui::vec2(ui.available_width(), 0.0)),
                        );
                        if row.clicked() {
                            select = Some(e.id);
                        }
                    });
                }
            });
        if let Some(id) = select {
            self.selected = Some(id);
            self.name_edit = None;
        }
        if let Some((id, hidden)) = hide {
            m.apply(Command::SetHidden { id, hidden }).ok();
        }
    }

    /// Ведение слоя мышью: каждый кадр форма из начальной и пройденного мышью.
    fn lead_grab(
        &mut self,
        ui: &egui::Ui,
        m: &mut Model,
        orbit: &Orbit,
        rect: egui::Rect,
        resp: &egui::Response,
    ) {
        let Some(g) = self.grab.as_mut() else {
            return;
        };
        if m.doc.index_of(g.id).is_none() {
            self.grab = None;
            m.doc.end_group();
            return;
        }
        let d = ui.input(|i| i.pointer.delta());
        ui.painter().text(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            format!(
                "{}: двигайте мышь, щелчок — готово, Esc — отмена",
                g.kind.label()
            ),
            egui::FontId::proportional(16.0),
            Color32::WHITE,
        );
        if d != egui::Vec2::ZERO {
            g.moved += glam::Vec2::new(d.x, d.y);
            let camera = orbit.camera();
            let at = glam::Vec3::from(position(&g.start).unwrap_or([0.0; 3])) + m.at.shift;
            let shape = g.shape(&camera, grab::per_point(&camera, at, rect.height()));
            let id = g.id;
            m.apply(Command::SetShape { id, shape }).ok();
        }
        if resp.clicked_by(PointerButton::Secondary) {
            self.cancel_grab(m);
        } else if resp.clicked() {
            self.finish_grab(m);
        }
    }

    fn finish_grab(&mut self, m: &mut Model) {
        if self.grab.take().is_some() {
            m.doc.end_group();
        }
    }

    /// Отмена ведения: слой как был, в отмене ничего не остаётся.
    fn cancel_grab(&mut self, m: &mut Model) {
        if let Some(g) = self.grab.take() {
            m.apply(Command::SetShape {
                id: g.id,
                shape: g.start,
            })
            .ok();
            m.doc.end_group();
        }
    }

    /// Колесо с Shift: шов выбранного слоя шире или уже.
    fn wheel_smooth(&mut self, m: &mut Model, wheel: f32) {
        let Some(i) = self.selected.and_then(|id| m.doc.index_of(id)) else {
            return;
        };
        let e = &m.doc.edits()[i];
        let id = e.id;
        let step = (m.at.radius * 0.002).max(0.0005);
        let smooth = (e.smooth + wheel.signum() * step * (wheel.abs() / 10.0).max(1.0)).max(0.0);
        if self.wheel_group.is_none() {
            m.doc.begin_group();
        }
        self.wheel_group = Some(std::time::Instant::now());
        m.apply(Command::SetSmooth { id, smooth }).ok();
    }

    /// Колесо стоит дольше полсекунды — шов колесом закончен (одна отмена).
    fn end_wheel(&mut self, m: Option<&mut Model>) {
        let done = self
            .wheel_group
            .is_some_and(|t| t.elapsed() > std::time::Duration::from_millis(500));
        if let (true, Some(m)) = (done, m) {
            m.doc.end_group();
            self.wheel_group = None;
        }
    }

    /// Куда встанет заготовка из точки окна `pos`: точка на модели (в координатах модели) и
    /// попал ли луч в модель; мимо — на плоскости низа модели. Плюс слой под мышью.
    fn aim(
        m: &Model,
        orbit: &Orbit,
        rect: egui::Rect,
        pos: egui::Pos2,
    ) -> (Option<glam::Vec3>, Option<u32>) {
        let screen = [
            (pos.x - rect.left()) / rect.width() * 2.0 - 1.0,
            1.0 - (pos.y - rect.top()) / rect.height() * 2.0,
        ];
        let camera = orbit.camera();
        let (origin, dir) = camera.ray(screen, rect.width() / rect.height().max(1.0));
        // Модель стоит на подставке со сдвигом: луч — в её собственные координаты.
        let origin = origin - m.at.shift;
        if let Some(h) = pick::ray(m.doc.edits(), origin, dir, camera.far) {
            return (Some(h.point), Some(h.id));
        }
        // Плоскость низа модели (верх подставки).
        let floor = -m.at.shift.y;
        let t = (floor - origin.y) / dir.y;
        let at = (dir.y.abs() > 1e-4 && t > 0.0).then(|| origin + dir * t);
        (at, None)
    }

    /// Размер новой заготовки: по размеру модели.
    fn tool_size(m: &Model) -> f32 {
        (m.at.radius * 0.15).max(0.02)
    }

    /// Щелчок в окне просмотра: с заготовкой — новая правка там, куда попал луч (мимо
    /// модели — на уровне её низа), без неё — выбор слоя под мышью.
    fn click(
        &mut self,
        m: &mut Model,
        orbit: &Orbit,
        rect: egui::Rect,
        pos: egui::Pos2,
        alt: bool,
    ) {
        let (at, id) = Self::aim(m, orbit, rect, pos);
        let Some(tool) = self.tool else {
            self.selected = id;
            self.name_edit = None;
            return;
        };
        let Some(at) = at else {
            return;
        };
        let r = Self::tool_size(m);
        let shape = new_shapes(r)
            .into_iter()
            .nth(tool)
            .map_or(Shape3::Sphere { radius: r }, |(_, s)| s);
        let op = if alt { EditOp::Cut } else { EditOp::Add };
        let place = m.doc.edits().len();
        self.add_edit(m, op, shape.placed(at.to_array(), [0.0; 3]), place);
    }

    /// Призрак заготовки под мышью: круг её размера там, куда она встанет (зелёный —
    /// добавить, красный — вырезать с Alt).
    fn ghost(&self, ui: &egui::Ui, m: &Model, orbit: &Orbit, rect: egui::Rect, pos: egui::Pos2) {
        let (Some(at), _) = Self::aim(m, orbit, rect, pos) else {
            return;
        };
        let camera = orbit.camera();
        let aspect = rect.width() / rect.height().max(1.0);
        let world = at + m.at.shift;
        let to_screen = |p: glam::Vec3| {
            camera.project(p, aspect).map(|c| {
                egui::pos2(
                    rect.left() + (c.x + 1.0) * 0.5 * rect.width(),
                    rect.top() + (1.0 - c.y) * 0.5 * rect.height(),
                )
            })
        };
        let (Some(c), Some(edge)) = (
            to_screen(world),
            to_screen(world + camera.right() * Self::tool_size(m)),
        ) else {
            return;
        };
        let cut = ui.input(|i| i.modifiers.alt);
        let color = if cut {
            Color32::from_rgb(235, 90, 80)
        } else {
            Color32::from_rgb(110, 220, 140)
        };
        let r = (edge - c).length().max(3.0);
        let p = ui.painter_at(rect);
        p.circle(
            c,
            r,
            color.gamma_multiply(0.18),
            egui::Stroke::new(2.0, color),
        );
        p.circle_filled(c, 2.5, color);
    }

    /// Новая правка на место `place` с умолчанием шва по стилю модели; она же выбрана.
    fn add_edit(&mut self, m: &mut Model, op: EditOp, shape: Shape3, place: usize) {
        let smooth = match m.doc.state().style {
            ModelStyle::Smooth => (m.at.radius * 0.05).max(0.005),
            ModelStyle::Faceted => 0.0,
        };
        let mut edit = Edit::with(op, smooth, shape);
        edit.name = kind_name(&edit.shape).to_string();
        if let Ok(id) = m.apply(Command::Insert { at: place, edit }) {
            self.selected = Some(id);
            self.name_edit = None;
        }
    }

    fn insert(&mut self, m: &mut Model, shape: Shape3) {
        let at = m.at.center - m.at.shift;
        let place = self
            .selected
            .and_then(|id| m.doc.index_of(id))
            .map_or(m.doc.edits().len(), |i| i + 1);
        self.add_edit(m, EditOp::Add, shape.placed(at.to_array(), [0.0; 3]), place);
    }

    fn remove(&mut self, m: &mut Model, id: u32) {
        let i = m.doc.index_of(id);
        if m.apply(Command::Remove { id }).is_ok() {
            // Выбор переходит на соседа.
            let edits = m.doc.edits();
            self.selected = i
                .and_then(|i| edits.get(i).or_else(|| edits.last()))
                .map(|e| e.id);
            self.name_edit = None;
        }
    }

    fn edit_panel(&mut self, ui: &mut egui::Ui, m: &mut Model) {
        ui.strong("Правка");
        ui.separator();
        let Some(id) = self.selected.filter(|&id| m.doc.index_of(id).is_some()) else {
            ui.label(egui::RichText::new("Выберите слой слева").color(DIM));
            return;
        };
        let i = m.doc.index_of(id).unwrap_or(0);
        let e = m.doc.edits()[i].clone();

        ui.label("Имя");
        let (_, text) = self.name_edit.get_or_insert_with(|| (id, e.name.clone()));
        let resp = ui.text_edit_singleline(text);
        if resp.lost_focus() && *text != e.name {
            let name = text.clone();
            m.apply(Command::Rename { id, name }).ok();
        }
        if !resp.has_focus()
            && self.name_edit.as_ref().is_some_and(|(_, t)| *t != e.name)
            && !resp.lost_focus()
        {
            self.name_edit = Some((id, e.name.clone()));
        }
        ui.label(
            egui::RichText::new(format!("Форма: {} · №{}", kind_name(&e.shape), e.id))
                .color(DIM)
                .small(),
        );
        ui.add_space(6.0);

        ui.label("Действие");
        let mut op = e.op;
        for o in [EditOp::Add, EditOp::Cut, EditOp::Keep] {
            ui.radio_value(&mut op, o, op_name(o));
        }
        if op != e.op {
            m.apply(Command::SetOp { id, op }).ok();
        }
        ui.add_space(6.0);

        ui.label("Шов");
        let mut smooth = e.smooth;
        let max = (m.at.radius * 0.5).max(0.05);
        let resp = ui.add(egui::Slider::new(&mut smooth, 0.0..=max).max_decimals(3));
        drag_group(
            m,
            &resp,
            Command::SetSmooth { id, smooth },
            smooth != e.smooth,
        );
        ui.add_space(6.0);

        ui.label("Место");
        let mut at = position(&e.shape).unwrap_or([0.0; 3]);
        let before = at;
        let speed = (m.at.radius * 0.005).max(0.001);
        let mut drag = None;
        ui.horizontal(|ui| {
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                ui.label(*axis);
                let r = ui.add(
                    egui::DragValue::new(&mut at[k])
                        .speed(speed)
                        .max_decimals(3),
                );
                if r.drag_started() || r.drag_stopped() || r.changed() {
                    drag = Some(r);
                }
            }
        });
        if let Some(r) = drag {
            let changed = at != before;
            let cmd = Command::SetShape {
                id,
                shape: with_position(&e.shape, at),
            };
            drag_group(m, &r, cmd, changed);
        }
        ui.add_space(6.0);

        ui.label("Поворот, °");
        let mut t = fields::turn(&e.shape).unwrap_or([0.0; 3]);
        if let Some((r, changed)) = number_row(ui, &["x", "y", "z"], &mut t, 1.0) {
            let shape = fields::with_turn(&e.shape, t);
            drag_group(m, &r, Command::SetShape { id, shape }, changed);
        }
        ui.add_space(6.0);

        let sizes = fields::sizes(&e.shape);
        if !sizes.is_empty() {
            ui.label("Размер");
            egui::Grid::new("isoclay-sizes")
                .num_columns(2)
                .show(ui, |ui| {
                    for (k, (name, value)) in sizes.iter().enumerate() {
                        ui.label(*name);
                        let mut v = [*value];
                        if let Some((r, changed)) = number_row(ui, &[""], &mut v, speed) {
                            let shape = fields::with_size(&e.shape, k, v[0]);
                            drag_group(m, &r, Command::SetShape { id, shape }, changed);
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(6.0);
        }

        ui.label("Цвет");
        let now = fields::paint(&e.shape);
        let names: Vec<String> = m.doc.materials().iter().map(|x| x.name.clone()).collect();
        let label = |p: Option<u32>| match p.and_then(|i| names.get(i as usize)) {
            Some(n) => n.clone(),
            None if p.is_some() => format!("№{}", p.unwrap_or(0)),
            None => "как у модели".to_string(),
        };
        let mut pick = now;
        let mut add = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("isoclay-paint")
                .selected_text(label(now))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, "как у модели");
                    for (k, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut pick, Some(k as u32), n);
                    }
                });
            add = ui
                .button("Новый цвет")
                .on_hover_text("Добавить цвет в модель и покрасить слой")
                .clicked();
            // Оттенок выбранного цвета: квадрат, по щелчку — выбор.
            if let Some(i) = now
                && let Some(mat) = m.doc.materials().get(i as usize).cloned()
            {
                let mut rgb = colors::srgb(&mat.color);
                let r = egui::color_picker::color_edit_button_srgb(ui, &mut rgb);
                if r.changed() {
                    let mut material = mat;
                    material.color = colors::hex(rgb);
                    m.apply(Command::SetMaterial { index: i, material }).ok();
                }
            }
        });
        if add {
            let k = m.doc.materials().len();
            let material = colors::fresh(k);
            if let Ok(index) = m.apply(Command::AddMaterial(material)) {
                pick = Some(index);
            }
        }
        if pick != now {
            let shape = fields::with_paint(&e.shape, pick);
            m.apply(Command::SetShape { id, shape }).ok();
        }
        let mut solo = m.solo == Some(id);
        if ui
            .checkbox(&mut solo, "Соло")
            .on_hover_text("Показать только этот слой (в файл не пишется)")
            .changed()
        {
            m.set_solo(solo.then_some(id));
        }
        ui.add_space(6.0);
        let mut mirror = mirrored_x(&e.shape);
        if ui
            .checkbox(&mut mirror, "Зеркало по X")
            .on_hover_text("Вторая половина отражена через середину модели (x = 0)")
            .changed()
        {
            let shape = toggle_mirror_x(&e.shape);
            m.apply(Command::SetShape { id, shape }).ok();
        }
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            let n = m.doc.edits().len();
            if ui.add_enabled(i > 0, egui::Button::new("Выше")).clicked() {
                m.apply(Command::Move { id, to: i - 1 }).ok();
            }
            if ui
                .add_enabled(i + 1 < n, egui::Button::new("Ниже"))
                .clicked()
            {
                m.apply(Command::Move { id, to: i + 1 }).ok();
            }
            if ui.button("Копия").clicked() {
                let mut copy = e.clone();
                copy.name = format!("{} (копия)", e.name);
                if let Ok(new) = m.apply(Command::Insert {
                    at: i + 1,
                    edit: copy,
                }) {
                    self.selected = Some(new);
                    self.name_edit = None;
                }
            }
            if ui.button("Удалить").on_hover_text("Delete").clicked() {
                self.remove(m, id);
            }
        });
    }

    fn open_window(&mut self, ctx: &egui::Context, out: &mut Vec<Action>) {
        let Some(list) = &self.open_list else {
            return;
        };
        let mut open = true;
        let mut pick = None;
        egui::Window::new("Открыть модель")
            .open(&mut open)
            .collapsible(false)
            .default_size([420.0, 520.0])
            .show(ctx, |ui| {
                if list.is_empty() {
                    ui.label("Моделей не нашлось. Перетащите файл .rshape в окно.");
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (path, name) in list {
                        if ui.selectable_label(false, name).clicked() {
                            pick = Some(path.clone());
                        }
                    }
                });
            });
        if let Some(p) = pick {
            out.push(Action::Open(p));
            open = false;
        }
        if !open {
            self.open_list = None;
        }
    }

    fn close_window(&mut self, ctx: &egui::Context, model: Option<&Model>, out: &mut Vec<Action>) {
        let Some(after) = self.ask.clone() else {
            return;
        };
        let name = model.map(Model::name).unwrap_or_default();
        egui::Modal::new(egui::Id::unique("isoclay-ask")).show(ctx, |ui| {
            ui.label(format!("В «{name}» есть несохранённые правки. Сохранить?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Сохранить").clicked() {
                    out.push(Action::Save);
                    out.push(Action::Then(after.clone()));
                    self.ask = None;
                }
                if ui.button("Не сохранять").clicked() {
                    out.push(Action::Then(after.clone()));
                    self.ask = None;
                }
                if ui.button("Отмена").clicked() {
                    self.ask = None;
                }
            });
        });
    }
}

/// Ряд чисел с подписями. Ответ — ответ поля, которое трогали, и поменялось ли значение.
fn number_row(
    ui: &mut egui::Ui,
    labels: &[&str],
    values: &mut [f32],
    speed: f32,
) -> Option<(egui::Response, bool)> {
    let before = values.to_vec();
    let mut touched = None;
    ui.horizontal(|ui| {
        for (k, label) in labels.iter().enumerate() {
            if !label.is_empty() {
                ui.label(*label);
            }
            let r = ui.add(
                egui::DragValue::new(&mut values[k])
                    .speed(speed)
                    .max_decimals(3),
            );
            if r.drag_started() || r.drag_stopped() || r.changed() {
                touched = Some(r);
            }
        }
    });
    touched.map(|r| (r, values != before.as_slice()))
}

/// Правка ползунком или числом: перетаскивание — одна отмена.
fn drag_group(m: &mut Model, resp: &egui::Response, cmd: Command, changed: bool) {
    if resp.drag_started() {
        m.doc.begin_group();
    }
    if changed {
        m.apply(cmd).ok();
    }
    if resp.drag_stopped() {
        m.doc.end_group();
    }
}

fn layer_name(e: &Edit) -> String {
    if e.name.is_empty() {
        kind_name(&e.shape).to_string()
    } else {
        e.name.clone()
    }
}

fn style_name(s: ModelStyle) -> &'static str {
    match s {
        ModelStyle::Smooth => "Гладкая",
        ModelStyle::Faceted => "Гранёная",
    }
}

fn status(ui: &mut egui::Ui, model: Option<&Model>, info: &Info) {
    ui.horizontal(|ui| {
        if let Some(m) = model {
            ui.label(format!("Правок {}", m.doc.edits().len()));
            ui.separator();
            let color = if m.cost.error.is_some() { BAD } else { DIM };
            ui.label(egui::RichText::new(m.cost.text()).color(color));
        }
        if let Some(e) = info.space_error {
            ui.separator();
            ui.label(egui::RichText::new(format!("сцена: {e}")).color(BAD));
        }
        if let Some((bad, text)) = info.message {
            ui.separator();
            ui.label(egui::RichText::new(text).color(if *bad { BAD } else { DIM }));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(ms) = info.gpu_ms {
                ui.label(egui::RichText::new(format!("кадр {ms:.2} мс")).color(DIM));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_reads_and_moves_through_paint() {
        let s = Shape3::Paint {
            material: 2,
            shape: Box::new(
                Shape3::Sphere { radius: 0.1 }.placed([1.0, 2.0, 3.0], [0.0, 45.0, 0.0]),
            ),
        };
        assert_eq!(position(&s), Some([1.0, 2.0, 3.0]));
        let moved = with_position(&s, [0.0, 1.0, 0.0]);
        assert_eq!(position(&moved), Some([0.0, 1.0, 0.0]));
        let Shape3::Paint { shape, .. } = &moved else {
            panic!("цвет потерялся");
        };
        let Shape3::Move { turn, .. } = shape.as_ref() else {
            panic!("поворот потерялся");
        };
        assert_eq!(*turn, [0.0, 45.0, 0.0]);
        let bare = with_position(&Shape3::Sphere { radius: 0.1 }, [1.0, 0.0, 0.0]);
        assert_eq!(position(&bare), Some([1.0, 0.0, 0.0]));
    }

    /// Интерфейс рисуется без модели и с моделью, кадр за кадром (egui без окна).
    #[test]
    fn panels_draw_with_and_without_model() {
        let ctx = egui::Context::default();
        let mut state = Ui::default();
        let mut orbit = Orbit::fit(glam::Vec3::ZERO, 1.0);
        let info = Info {
            gpu_ms: Some(1.5),
            space_error: None,
            message: None,
        };
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/models/кузница/наковальня.rshape");
        let mut model = Model::open(&path).unwrap();
        state.selected = Some(model.doc.edits()[0].id);
        for with in [false, true, true] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let m = with.then_some(&mut model);
                let actions = state.draw(ui, m, &mut orbit, &info);
                assert!(actions.is_empty());
            });
            out.textures_delta.clear();
        }
        let view = state.viewport.expect("окно просмотра есть");
        assert!(view.width() > 400.0 && view.height() > 400.0);
        assert!(!model.doc.dirty);
    }

    /// Щелчок в середину окна: без заготовки выбирает слой под мышью, с заготовкой —
    /// добавляет правку на поверхность, с Alt — вырезание. Мимо модели — на пол подставки.
    #[test]
    fn click_selects_and_adds() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/models/кузница/наковальня.rshape");
        let mut m = Model::open(&path).unwrap();
        let orbit = Orbit::fit(m.at.center, m.at.radius);
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0));
        let mut state = Ui::default();
        state.click(&mut m, &orbit, rect, rect.center(), false);
        let picked = state.selected.expect("в середине окна — модель");
        assert!(m.doc.index_of(picked).is_some());
        assert!(!m.doc.dirty);

        let n = m.doc.edits().len();
        state.tool = Some(0);
        state.click(&mut m, &orbit, rect, rect.center(), false);
        assert_eq!(m.doc.edits().len(), n + 1);
        let added = m.doc.edits().last().unwrap();
        assert_eq!(added.op, EditOp::Add);
        assert_eq!(state.selected, Some(added.id));
        // Новая правка стоит на поверхности модели.
        let at = glam::Vec3::from(position(&added.shape).unwrap());
        let before = Shape3::Stack {
            edits: m.doc.edits()[..n].to_vec(),
        };
        assert!(before.distance(at).abs() < 1e-3);

        state.click(&mut m, &orbit, rect, rect.center(), true);
        assert_eq!(m.doc.edits().last().unwrap().op, EditOp::Cut);

        // Угол окна смотрит мимо модели вниз, на пол: правка встаёт на уровень низа.
        state.click(
            &mut m,
            &orbit,
            rect,
            rect.left_bottom() + egui::vec2(5.0, -5.0),
            false,
        );
        let last = m.doc.edits().last().unwrap();
        let y = position(&last.shape).unwrap()[1];
        assert!((y + m.at.shift.y).abs() < 1e-3, "y = {y}");
        assert_eq!(m.doc.edits().len(), n + 3);
    }

    #[test]
    fn mirror_toggles_and_keeps_colour_and_place() {
        let s = Shape3::Paint {
            material: 1,
            shape: Box::new(Shape3::Sphere { radius: 0.1 }.placed([0.4, 0.2, 0.0], [0.0; 3])),
        };
        assert!(!mirrored_x(&s));
        let m = toggle_mirror_x(&s);
        assert!(mirrored_x(&m));
        assert!(matches!(m, Shape3::Paint { material: 1, .. }));
        // Отражённая половина — на другой стороне.
        assert!(m.distance(glam::Vec3::new(-0.4, 0.2, 0.0)) < -0.09);
        assert_eq!(position(&m), Some([0.4, 0.2, 0.0]));
        let moved = with_position(&m, [0.5, 0.2, 0.0]);
        assert!(mirrored_x(&moved), "сдвиг не снимает зеркало");
        assert_eq!(toggle_mirror_x(&m), s);
    }

    #[test]
    fn shift_wheel_widens_the_seam_in_one_undo() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/models/кузница/ведро.rshape");
        let mut m = Model::open(&path).unwrap();
        let mut state = Ui::default();
        let id = m.doc.edits()[1].id;
        state.selected = Some(id);
        let before = m.doc.edits()[1].smooth;
        for _ in 0..5 {
            state.wheel_smooth(&mut m, 10.0);
        }
        assert!(m.doc.edits()[1].smooth > before);
        state.wheel_group = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        state.end_wheel(Some(&mut m));
        assert!(m.doc.undo());
        assert_eq!(m.doc.edits()[1].smooth, before);
        assert!(!m.doc.can_undo(), "пять щелчков колеса — одна отмена");
    }

    #[test]
    fn grab_is_one_undo_and_cancel_leaves_nothing() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/models/кузница/ведро.rshape");
        let mut m = Model::open(&path).unwrap();
        let start = m.doc.state().clone();
        let mut state = Ui::default();
        let e = m.doc.edits()[0].clone();
        let camera = Orbit::fit(m.at.center, m.at.radius).camera();
        for finish in [false, true] {
            state.grab = Some(Grab::new(Kind::Move, e.id, e.shape.clone()));
            m.doc.begin_group();
            for k in 1..=10 {
                let g = state.grab.as_mut().unwrap();
                g.moved = glam::Vec2::new(k as f32 * 5.0, 0.0);
                let shape = g.shape(&camera, 0.01);
                m.apply(Command::SetShape { id: e.id, shape }).unwrap();
            }
            if finish {
                state.finish_grab(&mut m);
                assert_ne!(m.doc.state(), &start);
                assert!(m.doc.undo());
                assert_eq!(m.doc.state(), &start);
            } else {
                state.cancel_grab(&mut m);
                assert_eq!(m.doc.state(), &start);
                assert!(!m.doc.can_undo(), "отменённое ведение не оставляет отмены");
            }
            assert!(state.grab.is_none());
        }
    }
}
