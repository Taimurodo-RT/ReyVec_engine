//! Вид на 3D-уровень и модель (К.2д): дерево частей, свойства, ручки, карточки
//! моделей и контуров, окно модели. Перенесено из `ui.rs` без изменений.

use super::super::*;

/// Сторона кнопки-значка в карточках (И.14в, `icons::button`).
const ICON_BUTTON: f32 = 22.0;

impl EditorUi {
    /// Дерево частей модели на подставке (М.3): строка на деталь, щелчок выбирает,
    /// двойной щелчок показывает деталь крупно, стрелка сворачивает, правая кнопка —
    /// меню действий.
    pub(in crate::editor::ui) fn shape_tree(&mut self, ui: &mut Ui, info: &Info) {
        let Some(shape) = &info.shape else { return };
        let root = match shape_edit::parse(shape.text) {
            Ok(r) => r,
            Err(e) => {
                ui.label(RichText::new(format!("Не разобрать модель: {e}")).color(BAD));
                return;
            }
        };
        if root.at(&self.world.shape_selected).is_none() {
            self.world.shape_selected.clear();
        }
        let materials = shape_edit::materials(shape.text);
        ui.label(
            RichText::new(format!("Модель {}", shape.name))
                .color(MUTED)
                .size(FONT_SMALL),
        );
        if let Some(program) = shape.live {
            // Мост с IsoClay (С.3а): модель правят там, здесь её черновик вживую.
            ui.label(
                RichText::new(format!(
                    "Открыта в {program}: видны правки до сохранения, менять здесь нельзя"
                ))
                .color(ACCENT)
                .size(FONT_SMALL),
            );
        }
        ui.add_space(GAP_S);
        if shape.scene && shape.live.is_none() {
            self.modules3_button(ui);
            ui.add_space(GAP_S);
        }
        // Поиск по иерархии (Ур.3), как в 2D.
        Frame::NONE
            .fill(BG)
            .corner_radius(RADIUS_S)
            .inner_margin(PAD_FIELD)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    paint_search(ui);
                    ui.add(
                        crate::editor::widgets::line(&mut self.world.shape_search)
                            .hint_text("Поиск")
                            .frame(Frame::NONE)
                            .desired_width(ui.available_width() - 24.0),
                    );
                    if !self.world.shape_search.is_empty()
                        && crate::editor::widgets::cross(ui, true, "Сбросить поиск").clicked()
                    {
                        self.world.shape_search.clear();
                    }
                });
            });
        ui.add_space(GAP_M);
        let query = self.world.shape_search.trim().to_lowercase();
        let mut out = TreeOut::default();
        let mut tree = ShapeTree {
            text: shape.text,
            root: &root,
            selected: &self.world.shape_selected,
            more: &self.world.shape_more,
            closed: &self.world.shape_closed,
            hidden: shape.hidden,
            locked: &self.world.shape_locked,
            materials: &materials,
            can_paste: self.world.shape_clipboard.is_some(),
            query: query.clone(),
            out: &mut out,
        };
        tree.rows(ui, &root, &mut Vec::new());
        if let Some(p) = out.toggle
            && !self.world.shape_closed.remove(&p)
        {
            self.world.shape_closed.insert(p);
        }
        if let Some(p) = out.lock
            && !self.world.shape_locked.remove(&p)
        {
            self.world.shape_locked.insert(p);
        }
        if let Some((p, hide)) = out.hide {
            self.actions.push(Action::ShapeHide(p, hide));
        }
        if let Some(p) = out.pick {
            // Ctrl или Shift + щелчок по предмету уровня — добавить к выбранным (Ур.2).
            let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
            if shape.scene && add {
                self.toggle_more(p);
            } else {
                self.world.shape_more.clear();
                self.world.shape_selected = p;
            }
            self.world.space.mark = None;
        }
        if let Some(cmd) = out.cmd {
            self.shape_command(shape.text, cmd);
        }
        if shape.scene {
            self.lamp_rows(ui, shape.text, &query);
        }
    }

    /// Действие над выбранной деталью модели (меню дерева и клавиши).
    pub(in crate::editor::ui) fn shape_command(&mut self, text: &str, cmd: PartCmd) {
        let Ok(root) = shape_edit::parse(text) else {
            return;
        };
        let path = self.world.shape_selected.clone();
        if cmd == PartCmd::Focus {
            self.actions
                .push(Action::ShapeCamera(ShapeCam::Focus(path)));
            return;
        }
        if cmd == PartCmd::Paste {
            return self.shape_paste(text, &root, &path);
        }
        if let PartCmd::Align(how) = cmd {
            return self.align_many(text, how);
        }
        let Some(part) = root.at(&path) else { return };
        if cmd == PartCmd::Copy {
            if part.removable {
                self.world.shape_clipboard = Some(text[part.outer.clone()].to_owned());
            }
            return;
        }
        if self.part_locked(&path) {
            tracing::info!("Деталь закреплена: сначала снимите замок в иерархии");
            return;
        }
        // Предмет сцены 3D (М.8) — запись в списке предметов: обёртки ему нельзя.
        if shape_edit::is_scene(&root)
            && path.len() <= 1
            && matches!(cmd, PartCmd::Wrap(_) | PartCmd::Unwrap | PartCmd::Split)
        {
            return;
        }
        let sibling = |d: isize| {
            let (&last, up) = path.split_last()?;
            let i = last.checked_add_signed(d)?;
            let mut p = up.to_vec();
            p.push(i);
            root.at(&p).filter(|s| s.removable).map(|s| (s, p))
        };
        let (result, select) = match cmd {
            PartCmd::Focus | PartCmd::Copy | PartCmd::Paste | PartCmd::Align(_) => return,
            PartCmd::Cut => {
                if part.removable {
                    self.world.shape_clipboard = Some(text[part.outer.clone()].to_owned());
                }
                let mut p = path.clone();
                p.pop();
                (shape_edit::remove(text, part), p)
            }
            PartCmd::Duplicate => {
                let mut p = path.clone();
                if let Some(l) = p.last_mut() {
                    *l += 1;
                }
                (shape_edit::duplicate(text, part), p)
            }
            PartCmd::Up | PartCmd::Down => {
                let up = cmd == PartCmd::Up;
                let Some((other, p)) = sibling(if up { -1 } else { 1 }) else {
                    return;
                };
                let r = if up {
                    shape_edit::swap(text, other, part)
                } else {
                    shape_edit::swap(text, part, other)
                };
                (r, p)
            }
            PartCmd::Wrap(how) => (Ok(shape_edit::wrap_in(text, part, how)), path.clone()),
            PartCmd::Unwrap => (shape_edit::unwrap(text, part), path.clone()),
            PartCmd::Split => (shape_edit::split_repeat(text, part), path.clone()),
            PartCmd::Remove => {
                let mut p = path.clone();
                p.pop();
                (shape_edit::remove(text, part), p)
            }
        };
        match result {
            Ok(text) => {
                self.world.shape_selected = select;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Err(e) => tracing::warn!("Модель не правится: {e}"),
        }
    }

    /// Вставить скопированное сразу за выбранным (в тот же список), а если выбрано то,
    /// у чего свой список деталей, или ничего — в конец списка верхней части.
    pub(in crate::editor::ui) fn shape_paste(
        &mut self,
        text: &str,
        root: &shape_edit::Part,
        path: &[usize],
    ) {
        let Some(item) = self.world.shape_clipboard.clone() else {
            return;
        };
        // У сцены 3D список предметов — сама верхняя часть.
        let list_of = |p: &shape_edit::Part| {
            p.list
                .or_else(|| shape_edit::is_scene(p).then_some(p.outer.start))
        };
        let (open, index, mut select) = match path.split_last() {
            Some((&last, up)) if root.at(path).is_some_and(|p| p.removable) => {
                let Some(list) = root.at(up).and_then(list_of) else {
                    return;
                };
                (list, last + 1, up.to_vec())
            }
            _ => {
                let Some(list) = list_of(root) else { return };
                (list, root.children.len(), Vec::new())
            }
        };
        select.push(index);
        match crate::editor::ron_edit::insert_item_at(text, open, index, &item) {
            Ok(text) => {
                self.world.shape_selected = select;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Err(e) => tracing::warn!("Не вставить: {e}"),
        }
    }

    /// Где на экране кадр подставки: окно просмотра или всё окно.
    pub(in crate::editor::ui) fn shape_screen(&self, ui: &Ui, shape: &ShapeInfo) -> Rect {
        match self.viewport {
            Some(r) if shape.in_view => r,
            _ => ui.ctx().content_rect(),
        }
    }

    /// Ручки выбранной детали на экране (М.4, М.4в): рамка детали и, по режиму, стрелки
    /// X, Y, Z (двигать), кольца вокруг осей (повернуть) или ручки размера. Возвращает,
    /// где ручки и какая под мышью.
    pub(in crate::editor::ui) fn shape_gizmo(
        &mut self,
        ui: &mut Ui,
        shape: &ShapeInfo,
    ) -> Option<Gizmo> {
        let path = self.world.shape_selected.clone();
        // У сцены 3D вся сцена ручек не имеет: двигают её предметы.
        if shape.scene && path.is_empty() {
            return None;
        }
        let screen = self.shape_screen(ui, shape);
        let to_screen = |w: glam::Vec3| -> Option<Pos2> {
            let aspect = screen.width() / screen.height().max(1.0);
            let n = shape.camera.project(w, aspect)?;
            (n.z > 0.0 && n.z <= 1.0).then(|| {
                pos2(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                )
            })
        };
        let shift = glam::Vec3::from(shape.shift);
        let painter = ui.painter_at(self.viewport?);
        // Рамки ещё выбранных предметов уровня (Ур.2) — бледнее.
        self.world
            .shape_more
            .retain(|m| m.len() == 1 && *m != path && path.len() == 1);
        for m in &self.world.shape_more {
            if let Some((lo, hi)) = crate::editor::shapes::part_bounds(shape.text, m) {
                frame_box(
                    &painter,
                    &to_screen,
                    lo + shift,
                    hi + shift,
                    ACCENT.gamma_multiply(0.5),
                );
            }
        }
        // Рамка детали.
        let (lo, hi) = crate::editor::shapes::part_bounds(shape.text, &path)?;
        let (lo, hi) = (lo + shift, hi + shift);
        let corner = |k: usize| {
            glam::Vec3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            )
        };
        for (a, b) in [
            (0, 1),
            (2, 3),
            (4, 5),
            (6, 7),
            (0, 2),
            (1, 3),
            (4, 6),
            (5, 7),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ] {
            if let (Some(p), Some(q)) = (to_screen(corner(a)), to_screen(corner(b))) {
                painter.line_segment([p, q], Stroke::new(1.0, ACCENT.gamma_multiply(0.8)));
            }
        }
        if self.part_locked(&path) {
            return None;
        }
        let root = shape_edit::parse(shape.text).ok()?;
        let part = root.at(&path)?;
        let at = shape_edit::read_vec3(shape.text, part.moved, "at", [0.0; 3]);
        let turn = shape_edit::read_vec3(shape.text, part.moved, "turn", [0.0; 3]);
        let scale = shape_edit::read_num(shape.text, part.moved, "scale", 1.0);
        let frame = crate::editor::shapes::parent_frame(shape.text, &path)?;
        let at3 = glam::Vec3::new(at[0] as f32, at[1] as f32, at[2] as f32);
        let origin = shift + frame.transform_point3(at3);
        let extent = (hi - lo).max_element();
        let len = (extent * 0.55).max(0.02);
        let o = to_screen(origin)?;
        let hover = ui.ctx().pointer_hover_pos();
        let active = self.world.gizmo_drag.as_ref().map(|g| g.handle);
        let mode = self.world.gizmo_mode;
        let mut handles: Vec<GizmoHandle> = Vec::new();
        let colors = [BAD, GOOD, SELECT];
        let lit_color = |h: Handle, near: bool, color: Color32| {
            let lit = active == Some(h) || (active.is_none() && near);
            (lit, if lit { Color32::WHITE } else { color })
        };
        // Оси родителя (двигать и повернуть) или самой детали (размер коробки).
        let own = frame.matrix3
            * glam::Mat3A::from(reyvec_sdf::shape3d::rotation(turn.map(|v| v as f32)));
        let mut hot = None;
        // «Свои оси» (Ур.4): стрелки сдвига вдоль осей самой детали.
        let local = mode == GizmoMode::Move && self.world.snap.local;
        let turn_m = reyvec_sdf::shape3d::rotation(turn.map(|v| v as f32));
        for (i, color) in colors.into_iter().enumerate() {
            let axes = if mode == GizmoMode::Size || local {
                own
            } else {
                frame.matrix3
            };
            let v = glam::Vec3::from(axes.col(i));
            let per_local = v.length();
            if per_local < 1e-6 {
                continue;
            }
            let unit = v / per_local;
            match mode {
                GizmoMode::Move | GizmoMode::Size => {
                    let tip = origin + unit * len;
                    let Some(t) = to_screen(tip) else { continue };
                    let screen_len = (t - o).length();
                    if screen_len < 4.0 {
                        continue;
                    }
                    let h = if mode == GizmoMode::Move {
                        Handle::Move(i)
                    } else {
                        Handle::Size(i)
                    };
                    let near = hover.is_some_and(|p| dist_to_segment(p, o, t) < 7.0);
                    if near && hot.is_none() {
                        hot = Some(h);
                    }
                    // Точек экрана на единицу числа: у места — на единицу `at`, у размера
                    // — на всю длину ручки (протянули на её длину — деталь вдвое больше).
                    let px_per_unit = if mode == GizmoMode::Move {
                        screen_len / len * per_local
                    } else {
                        screen_len
                    };
                    let axis = local.then(|| {
                        let a = turn_m.col(i);
                        [f64::from(a.x), f64::from(a.y), f64::from(a.z)]
                    });
                    handles.push(GizmoHandle {
                        handle: h,
                        dir: (t - o) / screen_len,
                        px_per_unit,
                        axis,
                    });
                    let (lit, c) = lit_color(h, near, color);
                    painter.line_segment([o, t], Stroke::new(if lit { 3.0 } else { 2.0 }, c));
                    let dir = (t - o) / screen_len;
                    if mode == GizmoMode::Move {
                        let side = vec2(-dir.y, dir.x);
                        painter.add(egui::Shape::convex_polygon(
                            vec![t + dir * 9.0, t + side * 4.0, t - side * 4.0],
                            c,
                            Stroke::NONE,
                        ));
                    } else {
                        painter.rect_filled(Rect::from_center_size(t, vec2(8.0, 8.0)), 1, c);
                    }
                }
                GizmoMode::Turn => {
                    // Кольцо в плоскости, поперёк оси.
                    let (a, b) = unit.any_orthonormal_pair();
                    let ring: Vec<Pos2> = (0..=48)
                        .filter_map(|k| {
                            let t = k as f32 / 48.0 * std::f32::consts::TAU;
                            to_screen(origin + (a * t.cos() + b * t.sin()) * len)
                        })
                        .collect();
                    if ring.len() < 2 {
                        continue;
                    }
                    let h = Handle::Turn(i);
                    let near = hover.is_some_and(|p| {
                        ring.windows(2)
                            .any(|w| dist_to_segment(p, w[0], w[1]) < 6.0)
                    });
                    if near && hot.is_none() {
                        hot = Some(h);
                    }
                    // Ось к нам — поворот на плюс идёт против часовой стрелки.
                    let toward = unit.dot(origin - shape.camera.eye) < 0.0;
                    handles.push(GizmoHandle {
                        handle: h,
                        dir: vec2(if toward { 1.0 } else { -1.0 }, 0.0),
                        px_per_unit: 1.0,
                        axis: None,
                    });
                    let (lit, c) = lit_color(h, near, color);
                    painter.add(egui::Shape::line(
                        ring,
                        Stroke::new(if lit { 3.0 } else { 2.0 }, c),
                    ));
                }
            }
        }
        // Общий размер детали — квадрат у её середины (в режиме «размер»). У предмета
        // сцены 3D своего масштаба нет: только растяжение по осям.
        if mode == GizmoMode::Size && !(shape.scene && path.len() == 1) {
            let r = Rect::from_center_size(o + vec2(14.0, -14.0), vec2(10.0, 10.0));
            let near = hover.is_some_and(|p| r.expand(3.0).contains(p));
            let h = Handle::Scale;
            if near && hot.is_none() {
                hot = Some(h);
            }
            handles.push(GizmoHandle {
                handle: h,
                dir: vec2(1.0, -1.0).normalized(),
                px_per_unit: 1.0,
                axis: None,
            });
            let (_, c) = lit_color(h, near, TEXT);
            painter.rect_stroke(r, 1, Stroke::new(2.0, c), egui::StrokeKind::Middle);
        }
        painter.circle_filled(o, 3.0, TEXT);
        Some(Gizmo {
            path,
            start: GizmoStart { at, turn, scale },
            origin: o,
            handles,
            hot,
        })
    }

    /// Мышь на подставке (М.4): левый щелчок выбирает деталь (пусто — вся модель), левая
    /// по стрелке тянет деталь вдоль оси, правый щелчок по детали открывает её меню.
    pub(in crate::editor::ui) fn shape_pointer(
        &mut self,
        ui: &mut Ui,
        response: &Response,
        shape: &ShapeInfo,
        gizmo: Option<&Gizmo>,
    ) {
        let screen = self.shape_screen(ui, shape);
        let ray = |pos: Pos2| {
            let aspect = screen.width() / screen.height().max(1.0);
            let x = (pos.x - screen.left()) / screen.width() * 2.0 - 1.0;
            let y = 1.0 - (pos.y - screen.top()) / screen.height() * 2.0;
            let (o, d) = shape.camera.ray([x, y], aspect);
            (o - glam::Vec3::from(shape.shift), d)
        };
        let far = shape.camera.far;
        let pick = |pos: Option<Pos2>| {
            let (o, d) = ray(pos?);
            crate::editor::shapes::pick(shape.text, shape.hidden, o, d, far)
        };
        // Ручки.
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(g) = gizmo
            && let Some(h) = g.hot
            && let Some(a) = g.handles.iter().find(|a| a.handle == h)
        {
            self.world.gizmo_drag = Some(GizmoDrag {
                handle: h,
                path: g.path.clone(),
                text: shape.text.to_owned(),
                start: g.start,
                dir: a.dir,
                px_per_unit: a.px_per_unit,
                origin: g.origin,
                pointer: response.interact_pointer_pos().unwrap_or(g.origin),
                moved: Vec2::ZERO,
                grid: match self.world.snap.grid {
                    g if g > 0.0 => g,
                    _ if shape.scene => 0.25,
                    _ => 0.01,
                },
                others: self.more_starts(shape.text, h),
                angle: self.world.snap.angle,
                size: self.world.snap.size,
                axis: a.axis,
                surface: shape.scene && self.world.snap.surface,
            });
        }
        if let Some(g) = self.world.gizmo_drag.as_mut() {
            if response.dragged_by(egui::PointerButton::Primary) {
                g.moved += response.drag_delta();
                // Поворот идёт по углу курсора вокруг детали: курсор не переносится.
                if !matches!(g.handle, Handle::Turn(_)) {
                    endless_drag(ui.ctx());
                }
                // Привязка с полосы (Ур.4); Ctrl на время протяжки — наоборот.
                let on = match g.handle {
                    Handle::Turn(_) => self.world.snap.angle_on,
                    Handle::Size(_) | Handle::Scale => self.world.snap.size_on,
                    Handle::Move(_) => self.world.snap.grid_on,
                };
                let snap = on != ui.input(|i| i.modifiers.command);
                let edit = shape_edit::parse(&g.text)
                    .ok()
                    .and_then(|r| r.at(&g.path).cloned())
                    .map(|part| {
                        g.edit(&part, snap)
                            .and_then(|t| g.carry(t))
                            .map(|t| g.settle_all(t, shape.hidden))
                    });
                if let Some(Ok(text)) = edit {
                    self.actions.push(Action::ShapeText {
                        text,
                        commit: false,
                    });
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else {
                self.world.gizmo_drag = None;
                self.actions.push(Action::EndEdit);
            }
            return;
        }
        if gizmo.is_some_and(|g| g.hot.is_some()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if shape.scene && self.marquee(ui, response, shape, gizmo) {
            return;
        }
        let deep = response.double_clicked_by(egui::PointerButton::Primary)
            || ui.input(|i| i.modifiers.alt);
        // Ctrl или Shift + щелчок в уровне — добавить предмет к выбранным или убрать (Ур.2).
        let add = shape.scene && ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if response.clicked_by(egui::PointerButton::Primary) || deep {
            self.world.space.mark = None;
            match pick(response.interact_pointer_pos()) {
                Some(p) if !self.part_locked(&p) => {
                    let p = level_pick(shape.scene, p, deep);
                    if add && !deep {
                        self.toggle_more(p);
                    } else {
                        self.world.shape_more.clear();
                        self.world.shape_selected = p;
                    }
                }
                Some(_) => {}
                None if add => {}
                None => {
                    self.world.shape_more.clear();
                    self.world.shape_selected.clear();
                }
            }
        }
        if menu::right_clicked(response) {
            // Правая кнопка, как левая: в уровне — предмет целиком, с Alt — деталь.
            let alt = ui.input(|i| i.modifiers.alt);
            self.world.shape_menu = pick(response.interact_pointer_pos())
                .map(|p| level_pick(shape.scene, p, alt))
                .filter(|p| !self.part_locked(p));
            if let Some(p) = &self.world.shape_menu {
                self.world.shape_selected = p.clone();
            }
        }
        let Some(path) = self.world.shape_menu.clone() else {
            return;
        };
        let Ok(root) = shape_edit::parse(shape.text) else {
            return;
        };
        let Some(part) = root.at(&path) else { return };
        let materials = shape_edit::materials(shape.text);
        let mut out = TreeOut::default();
        let mut tree = ShapeTree {
            text: shape.text,
            root: &root,
            selected: &self.world.shape_selected,
            more: &self.world.shape_more,
            closed: &self.world.shape_closed,
            hidden: shape.hidden,
            locked: &self.world.shape_locked,
            materials: &materials,
            can_paste: self.world.shape_clipboard.is_some(),
            query: String::new(),
            out: &mut out,
        };
        menu::show(response, |m| tree.menu(m, part, &path));
        if let Some(p) = out.lock
            && !self.world.shape_locked.remove(&p)
        {
            self.world.shape_locked.insert(p);
        }
        if let Some((p, hide)) = out.hide {
            self.actions.push(Action::ShapeHide(p, hide));
        }
        if let Some(cmd) = out.cmd {
            self.shape_command(shape.text, cmd);
        }
    }

    /// Закреплена ли деталь (она сама или часть, в которой она лежит).
    pub(in crate::editor::ui) fn part_locked(&self, path: &[usize]) -> bool {
        (0..=path.len()).any(|n| self.world.shape_locked.contains(&path[..n]))
    }

    /// Инспектор «Логики», когда открыт 3D-уровень или модель: проводов мышью для 3D
    /// ещё нет, поэтому не материалы и лампы «Мира», а честная подсказка и список
    /// предметов уровня, у которых в файле есть кнопка, дверь, лента, мотор или провода.
    pub(in crate::editor::ui) fn shape_logic(&mut self, ui: &mut Ui, info: &Info) {
        let Some(shape) = &info.shape else { return };
        ui.label(RichText::new("Логика").size(FONT_TITLE).color(TEXT));
        if !shape.scene {
            ui.label(
                RichText::new(
                    "Открыта модель. У модели нет поведения: логика задаётся у предметов \
                     уровня или сцены. Модель правится в «Мире» или «Ассетах».",
                )
                .color(MUTED),
            );
            return;
        }
        ui.label(
            RichText::new(
                "Это 3D-уровень. Провода и детали мышью пока есть только у 2D-сцен. \
                 У 3D-уровня кнопки, двери, ленты, моторы и провода пишутся в файле \
                 уровня; редактор для них появится позже. Вещи уровня (материалы, \
                 лампы) правятся в «Мире».",
            )
            .color(MUTED),
        );
        ui.add_space(8.0);
        let Ok(root) = shape_edit::parse(shape.text) else {
            ui.label(RichText::new("Уровень не разобрать: правьте файл в блокноте").color(BAD));
            return;
        };
        let mut any = false;
        for (i, part) in root.children.iter().enumerate() {
            let body = shape.text.get(part.outer.clone()).unwrap_or("");
            let kinds: Vec<&str> = LOGIC_3D
                .iter()
                .filter(|(field, _)| body.contains(field))
                .map(|(_, title)| *title)
                .collect();
            if kinds.is_empty() {
                continue;
            }
            any = true;
            let name = part
                .name
                .clone()
                .unwrap_or_else(|| format!("предмет {}", i + 1));
            let selected = self.world.shape_selected == [i];
            let text = format!("{name} · {}", kinds.join(", "));
            if ui.selectable_label(selected, text).clicked() {
                self.world.shape_selected = vec![i];
            }
        }
        if !any {
            ui.label(RichText::new("У предметов этого уровня логики нет.").color(MUTED));
        }
    }

    pub(in crate::editor::ui) fn shape_inspector(&mut self, ui: &mut Ui, info: &Info) {
        let Some(shape) = &info.shape else { return };
        let text = shape.text;
        let Ok(root) = shape_edit::parse(text) else {
            ui.label(RichText::new("Модель не разобрать: правьте файл в блокноте").color(BAD));
            return;
        };
        let path = self.world.shape_selected.clone();
        let Some(part) = root.at(&path) else { return };
        let parent = path.split_last().and_then(|(_, up)| root.at(up));
        let materials = shape_edit::materials(text);
        let scene = shape_edit::is_scene(&root);
        // Предмет сцены 3D (М.8): у него имя, место и материал по имени.
        let object = scene && path.len() == 1;
        // Земля кистью (Ур.10): в инспекторе — её карточка, как панель Landscape.
        if scene && self.terraining(shape) {
            self.terrain_card(ui, shape);
            return;
        }
        // Растительность кистью (Ур.11): её карточка, как панель Foliage.
        if scene && self.foliaging(shape) {
            self.foliage_card(ui, shape);
            return;
        }
        // Стройка (Кб.3): её карточка — блок, этаж, метки набора.
        if scene && self.building(shape) {
            self.build_card(ui, shape);
            return;
        }
        // Сплайны (Ур.12): их карточка.
        if scene && self.splining(shape) {
            self.spline_card(ui, shape);
            return;
        }
        if scene && path.is_empty() {
            self.scene_inspector(ui, shape, &root);
            return;
        }
        if self.part_locked(&path) {
            ui.label(
                RichText::new("Деталь закреплена (замок в иерархии): числа не правятся")
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
            ui.disable();
        }
        // Глина (М.9б): карточка кисти сразу наверху.
        if !scene && part.kind == "Clay" {
            self.clay_card(ui, text, part, &path);
        }
        let actions = &mut self.actions;
        let mut end = false;
        let mut send = |r: Result<String, ron_edit::EditError>, commit: bool| match r {
            Ok(text) => actions.push(Action::ShapeText { text, commit }),
            Err(e) => tracing::warn!("Модель не правится: {e}"),
        };
        ui.label(
            RichText::new(shape_edit::label(&part.kind))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.add_space(GAP_M);
        if object && let Some(o) = part.moved {
            object_card(
                ui,
                &mut self.world.object_name,
                text,
                o,
                &materials,
                &mut send,
            );
            super::role3d::role_card(ui, &mut self.world.object_name, text, o, &mut send);
        }
        if part.kind == "Use" {
            use_card(ui, text, part, shape.root, &mut send, &mut end);
            // Переходы по E у предмета уровня с «Местом» (Сс.4, Пд.13).
            // `moved` — скобка записи предмета в файле сцены.
            if object
                && let Some(o) = part.moved
                && let Some(model) = shape_edit::read_string(text, part.open, "model")
            {
                let file = reyvec_sdf::shape_model::model_path(shape.root, &model)
                    .ok()
                    .and_then(|p| std::fs::read_to_string(p).ok());
                super::super::model_states::states_cycle_card(
                    ui,
                    text,
                    o,
                    file.as_deref(),
                    &mut send,
                );
            }
        }
        // Свои числа части.
        let own = shape_edit::params(&part.kind);
        if !own.is_empty() {
            let title = if part.children.is_empty() {
                "Размеры"
            } else {
                "Настройки"
            };
            card(ui, title, |ui| {
                for &(field, name, param) in own {
                    match param {
                        shape_edit::Param::Num(d) => {
                            let v = shape_edit::read_num(text, part.open, field, d);
                            ui.horizontal(|ui| {
                                prop(ui, name);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    match step_field(ui, v, 0.005, 0.01, 0.0, None) {
                                        Some(FieldEdit::Value(x, commit)) => send(
                                            shape_edit::set(text, part, field, &ron_edit::num(x)),
                                            commit,
                                        ),
                                        Some(FieldEdit::End) => end = true,
                                        None => {}
                                    }
                                });
                            });
                        }
                        shape_edit::Param::Count(d) => {
                            let v = shape_edit::read_num(text, part.open, field, f64::from(d));
                            ui.horizontal(|ui| {
                                prop(ui, name);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(FieldEdit::Value(x, _)) =
                                        step_field(ui, v.round(), 0.1, 1.0, 1.0, None)
                                    {
                                        let n = x.round().clamp(1.0, 64.0) as u32;
                                        send(
                                            shape_edit::set(text, part, field, &n.to_string()),
                                            true,
                                        );
                                    }
                                });
                            });
                        }
                        shape_edit::Param::Axis => {
                            let now = shape_edit::read_word(text, part.open, field)
                                .unwrap_or_else(|| "X".into());
                            ui.horizontal(|ui| {
                                prop(ui, name);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    for a in ["Z", "Y", "X"] {
                                        if ui.selectable_label(now == a, a).clicked() && now != a {
                                            send(shape_edit::set(text, part, field, a), true);
                                        }
                                    }
                                });
                            });
                        }
                        shape_edit::Param::Vec3(d) => {
                            let v = shape_edit::read_vec3(text, part.open, field, d);
                            prop(ui, name);
                            match vec3_fields(ui, v, 0.005, 0.01) {
                                Some((Some((x, commit)), _)) => send(
                                    shape_edit::set(text, part, field, &shape_edit::triple(x)),
                                    commit,
                                ),
                                Some((None, true)) => end = true,
                                _ => {}
                            }
                        }
                    }
                }
            });
        }
        // Контур выдавливания и выточки (М.5).
        if matches!(part.kind.as_str(), "Extrude" | "Revolve") {
            let revolve = part.kind == "Revolve";
            let profile = shape_edit::read_string(text, part.open, "profile").unwrap_or_default();
            let title = if revolve {
                "Контур (вращается вокруг оси Y)"
            } else {
                "Контур (выдавливается по Z)"
            };
            let mut edit = None;
            let st = &mut self.world.contour;
            card(ui, title, |ui| {
                edit = contour_card(ui, st, &profile, revolve)
            });
            match edit {
                Some(ContourEdit::Path(p, commit)) => send(
                    shape_edit::set(text, part, "profile", &shape_edit::quoted(&p)),
                    commit,
                ),
                Some(ContourEdit::End) => end = true,
                None => {}
            }
        }
        // Место и цвет детали (её сдвиг и цвет вокруг).
        if part.kind != "Move" {
            card(ui, "Место", |ui| {
                for (field, name, speed, step) in [
                    ("at", "Положение, м", 0.005, 0.01),
                    ("turn", "Поворот, °", 0.5, 5.0),
                ] {
                    prop(ui, name);
                    let v = shape_edit::read_vec3(text, part.moved, field, [0.0; 3]);
                    match vec3_fields(ui, v, speed, step) {
                        Some((Some((x, commit)), _)) => send(
                            shape_edit::set_moved(text, part, field, &shape_edit::triple(x)),
                            commit,
                        ),
                        Some((None, true)) => end = true,
                        _ => {}
                    }
                }
            });
            if !materials.is_empty() && !object {
                let now = part
                    .painted
                    .map(|o| shape_edit::read_num(text, Some(o), "material", 0.0).round() as usize);
                let name = |m: Option<usize>| {
                    m.map_or("как у предмета", |i| {
                        materials.get(i).map_or("?", String::as_str)
                    })
                };
                card(ui, "Цвет", |ui| {
                    ui.horizontal(|ui| {
                        prop(ui, "Материал");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            crate::editor::widgets::combo("shape-paint")
                                .selected_text(name(now))
                                .show_ui(ui, |ui| {
                                    for m in
                                        std::iter::once(None).chain((0..materials.len()).map(Some))
                                    {
                                        if ui.selectable_label(now == m, name(m)).clicked()
                                            && now != m
                                        {
                                            send(shape_edit::set_paint(text, part, m), true);
                                        }
                                    }
                                });
                        });
                    });
                });
            }
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
        // Пятна и дырки от пуль (Пд.3): у предмета уровня 3D.
        if object && let Some(&o) = path.first() {
            self.stains_card(ui, shape, o);
        }
        // Новая деталь. В предмет сцены 3D — только внутрь его объединения: сам предмет
        // не форма, его не вырезать и не пересечь.
        let mut new = None;
        if object {
            if part.list.is_none() {
                self.object_tail(ui, text, part);
                return;
            }
            self.world.shape_combine = shape_edit::Combine::Add;
        }
        let combine = &mut self.world.shape_combine;
        card(ui, "Новая деталь", |ui| {
            ui.horizontal(|ui| {
                use shape_edit::Combine;
                ui.spacing_mut().item_spacing.x = GAP_XS;
                for c in [Combine::Add, Combine::Cut, Combine::Intersect] {
                    if combine_button(ui, c, *combine == c).clicked() {
                        *combine = c;
                    }
                }
                ui.add_space(GAP_M);
                let name = match *combine {
                    Combine::Add => "добавить",
                    Combine::Cut => "вырезать",
                    Combine::Intersect => "пересечь",
                };
                ui.label(RichText::new(name).color(MUTED).size(FONT_SMALL));
            });
            ui.horizontal_wrapped(|ui| {
                for kind in shape_edit::PALETTE {
                    if ui
                        .button(format!("+ {}", shape_edit::label(kind)))
                        .on_hover_text(
                            "Новая деталь там же, где выбранная; дальше двигайте числами",
                        )
                        .clicked()
                    {
                        new = Some(kind);
                    }
                }
            });
        });
        // Новая деталь там же, где выбранная (в своём списке части — в её середине).
        let at = if shape_edit::goes_inside(part, self.world.shape_combine) {
            [0.0; 3]
        } else {
            shape_edit::read_vec3(text, part.moved, "at", [0.0; 3])
        };
        if let Some(kind) = new {
            let item = shape_edit::new_part(kind, 0.2, at);
            match shape_edit::combine(text, part, parent, self.world.shape_combine, &item) {
                Ok(t) => {
                    // Новая деталь — последняя в списке, куда легла: выбрать её.
                    if let Ok(r) = shape_edit::parse(&t) {
                        self.world.shape_selected = newest(&root, &r, &path);
                    }
                    self.actions.push(Action::ShapeText {
                        text: t,
                        commit: true,
                    });
                }
                Err(e) => tracing::warn!("Деталь не добавилась: {e}"),
            }
        }
        if part.removable
            && ui
                .button(RichText::new("Убрать деталь").color(BAD))
                .on_hover_text("Убрать выбранную деталь из модели (Delete, Ctrl+Z вернёт)")
                .clicked()
        {
            self.shape_command(text, PartCmd::Remove);
        }
        if !scene {
            if part.kind != "Clay" {
                self.clay_card(ui, text, part, &path);
            }
            self.params_card(ui, shape);
            self.states_card(ui, shape);
            self.cost_card(ui, shape);
        }
    }

    /// Конец инспектора у предмета сцены 3D без своего списка деталей: только «Убрать».
    pub(in crate::editor::ui) fn object_tail(
        &mut self,
        ui: &mut Ui,
        text: &str,
        part: &shape_edit::Part,
    ) {
        if part.removable
            && ui
                .button(RichText::new("Убрать предмет").color(BAD))
                .on_hover_text("Убрать предмет из сцены (Delete, Ctrl+Z вернёт)")
                .clicked()
        {
            self.shape_command(text, PartCmd::Remove);
        }
    }

    /// Карточка «Цена модели» (М.7): сколько модель стоит лучу и какая у неё сетка для
    /// режима «Треугольники»; кнопка показать модель так, как её видит слабая видеокарта.
    pub(in crate::editor::ui) fn cost_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        use crate::editor::cost::Weight;
        let mut triangles = None;
        card(ui, "Цена модели", |ui| {
            let line = |ui: &mut Ui, name: &str, value: String, hint: &str| {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(value).color(TEXT))
                            .on_hover_text(hint);
                    });
                });
            };
            match &shape.cost {
                None => {
                    ui.label(RichText::new("Считаю…").color(MUTED));
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(BAD).size(FONT_SMALL));
                }
                Some(Ok(c)) => {
                    let color = match c.weight {
                        Weight::Light => GOOD,
                        Weight::Medium => ACCENT,
                        Weight::Heavy => BAD,
                    };
                    ui.label(
                        RichText::new(format!("● Для лучей модель {}", c.weight.title()))
                            .color(color),
                    )
                    .on_hover_text(
                        "Зелёная — до 8 примитивов на шаг луча, жёлтая — до 24, красная — больше \
                         (или программа почти во весь предел)",
                    );
                    line(
                        ui,
                        "Примитивов",
                        c.prims.to_string(),
                        "Частей в программе для видеокарты: каждая копия повтора и зеркала отдельно",
                    );
                    line(
                        ui,
                        "На шаг луча",
                        format!("{:.1}, до {}", c.mean, c.worst),
                        "Сколько примитивов видеокарта считает за один шаг луча рядом с моделью: \
                         далёкие группы деталей пропускаются целиком",
                    );
                    line(
                        ui,
                        "Слов программы",
                        format!("{} из {}", c.words, reyvec_sdf::shape3d::MAX_PROGRAM_WORDS),
                        "Длина программы формы; больше предела модель не соберётся",
                    );
                    match c.mesh {
                        Some(m) => {
                            line(
                                ui,
                                "Сетка",
                                format!("{} треуг.", m.triangles),
                                "Режим «Треугольники» (для слабых видеокарт) рисует модель этой сеткой",
                            );
                            line(
                                ui,
                                "Клетка сетки",
                                format!("{:.1} см", m.cell * 100.0),
                                "Детали тоньше клетки в сетке могут пропасть, острые кромки чуть скругляются",
                            );
                            line(
                                ui,
                                "Отход сетки",
                                format!("{:.1} мм", m.error * 1000.0),
                                "Насколько сетка отходит от настоящей формы в худшем месте",
                            );
                            line(
                                ui,
                                "Строится",
                                format!("{:.0} мс", m.ms),
                                "Сколько процессор строит сетку при чтении сцены (один раз на модель)",
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new("Сетки нет: модель пустая или бесконечная")
                                    .color(MUTED)
                                    .size(FONT_SMALL),
                            );
                        }
                    }
                }
            }
            ui.add_space(GAP_S);
            let (text, hint) = if shape.triangles {
                (
                    "Снова лучами",
                    "Вернуть обычный вид: модель рисуется лучами",
                )
            } else {
                (
                    "Как на слабой видеокарте",
                    "Режим «Треугольники»: модель рисуется своей сеткой, как на встроенной видеокарте",
                )
            };
            if ui.button(text).on_hover_text(hint).clicked() {
                triangles = Some(!shape.triangles);
            }
        });
        if let Some(t) = triangles {
            self.actions.push(Action::SpaceTriangles(t));
        }
    }

    /// Карточка «Ручки модели» (М.6): ручки, которые сцена задаёт каждой копии модели,
    /// «Посмотреть» на подставке и обучение ручки.
    pub(in crate::editor::ui) fn params_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        use std::collections::BTreeMap;
        let text = shape.text;
        let params = model_params::read(text);
        let st = &mut self.world.params;
        if st.teach.as_ref().is_some_and(|t| t.model != shape.name) {
            st.teach = None;
        }
        let mut write: Option<Vec<reyvec_sdf::shape_param::ModelParam>> = None;
        let mut set_text: Option<String> = None;
        let mut preview: Option<BTreeMap<String, f32>> = None;
        let mut end = false;
        let mut new_text = None;
        card(ui, "Ручки модели", |ui| {
            if let Some(t) = &st.teach {
                ui.label(
                    RichText::new(format!("Учим ручку «{}» = {}", t.name, t.target)).color(ACCENT),
                );
                ui.label(
                    RichText::new(
                        "Двигайте и растягивайте детали, пока модель не станет такой, какой \
                         должна быть при этом значении. Детали не добавляйте и не убирайте.",
                    )
                    .color(MUTED)
                    .size(FONT_SMALL),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button("Запомнить")
                        .on_hover_text("Изменённые числа связываются с ручкой, модель в файле возвращается к прежнему значению")
                        .clicked()
                    {
                        match model_params::learn(&t.before, text, &t.name, t.target) {
                            Ok(l) => {
                                st.note = Some((format!("Ручка «{}»: связано чисел {}", t.name, l.links), false));
                                new_text = Some(l.text);
                            }
                            Err(e) => st.note = Some((e, true)),
                        }
                    }
                    if ui.button("Отмена").on_hover_text("Вернуть модель, как была до обучения").clicked() {
                        set_text = Some(t.before.clone());
                        st.note = None;
                    }
                });
            } else {
                if params.is_empty() {
                    ui.label(
                        RichText::new(
                            "Ручка — число, которое сцена задаёт каждой копии модели по-своему: \
                             длина конвейера, высота стеллажа.",
                        )
                        .color(MUTED)
                        .size(FONT_SMALL),
                    );
                }
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        let mut buf = match &st.naming {
                            Some((j, b)) if *j == i => b.clone(),
                            _ => p.name.clone(),
                        };
                        let r = ui.add(crate::editor::widgets::line(&mut buf).desired_width(140.0));
                        if r.has_focus() {
                            st.naming = Some((i, buf.clone()));
                        }
                        if r.lost_focus() {
                            st.naming = None;
                            let name = buf.trim();
                            if !name.is_empty()
                                && name != p.name
                                && params.iter().all(|q| q.name != name)
                            {
                                let mut ps = params.clone();
                                ps[i].name = name.to_owned();
                                write = Some(ps);
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::editor::icons::button(
                                ui,
                                "x",
                                ICON_BUTTON,
                                "Убрать ручку",
                                "Ручка и её связи уходят из модели",
                                true,
                            )
                            .clicked()
                            {
                                let mut ps = params.clone();
                                ps.remove(i);
                                write = Some(ps);
                            }
                        });
                    });
                    let mut q = p.clone();
                    let mut touched = false;
                    ui.horizontal(|ui| {
                        prop(ui, "В файле");
                        ui.add_enabled_ui(p.links.is_empty(), |ui| {
                            let r = ui.add(egui::DragValue::new(&mut q.value).speed(0.01).range(q.min..=q.max));
                            let r = if p.links.is_empty() {
                                r
                            } else {
                                r.on_disabled_hover_text("Значение, под которое нарисована модель. С обученной ручкой не меняется: сначала «Забыть»")
                            };
                            touched |= r.changed();
                            end |= r.drag_stopped();
                        });
                        ui.label("от");
                        let r = ui.add(egui::DragValue::new(&mut q.min).speed(0.01).range(f32::MIN..=q.value));
                        touched |= r.changed();
                        end |= r.drag_stopped();
                        ui.label("до");
                        let r = ui.add(egui::DragValue::new(&mut q.max).speed(0.01).range(q.value..=f32::MAX));
                        touched |= r.changed();
                        end |= r.drag_stopped();
                    });
                    if touched {
                        let mut ps = params.clone();
                        ps[i] = q;
                        write = Some(ps);
                    }
                    ui.horizontal(|ui| {
                        prop(ui, "Посмотреть");
                        ui.spacing_mut().slider_width = 150.0;
                        let mut v = shape.preview.get(&p.name).copied().unwrap_or(p.value);
                        let r = ui
                            .add(egui::Slider::new(&mut v, p.min..=p.max))
                            .on_hover_text(
                                "Модель на подставке при другом значении (в файл не пишется)",
                            );
                        if r.changed() {
                            let mut m = shape.preview.clone();
                            if v == p.value {
                                m.remove(&p.name);
                            } else {
                                m.insert(p.name.clone(), v);
                            }
                            preview = Some(m);
                        }
                        if shape.preview.contains_key(&p.name)
                            && crate::editor::icons::button(
                                ui,
                                "rotate-ccw",
                                ICON_BUTTON,
                                "Как в файле",
                                "",
                                true,
                            )
                            .clicked()
                        {
                            let mut m = shape.preview.clone();
                            m.remove(&p.name);
                            preview = Some(m);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Связано чисел: {}", p.links.len()))
                                .color(MUTED)
                                .size(FONT_SMALL),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !p.links.is_empty()
                                && ui.button("Забыть").on_hover_text("Убрать связи ручки с деталями").clicked()
                            {
                                let mut ps = params.clone();
                                ps[i].links.clear();
                                write = Some(ps);
                            }
                            if ui
                                .button("Научить")
                                .on_hover_text("Поставить ручку на значение из «Посмотреть» (или на край) и показать мышью, как меняется модель")
                                .clicked()
                            {
                                let seen = shape.preview.get(&p.name).copied().filter(|v| *v != p.value);
                                let target = seen.unwrap_or(if p.max > p.value { p.max } else { p.min });
                                let values = BTreeMap::from([(p.name.clone(), target)]);
                                match model_params::applied(text, &values) {
                                    Ok(t) if target != p.value => {
                                        st.teach = Some(Teach {
                                            model: shape.name.to_owned(),
                                            name: p.name.clone(),
                                            before: text.to_owned(),
                                            target,
                                        });
                                        st.note = None;
                                        set_text = Some(t);
                                        preview = Some(BTreeMap::new());
                                    }
                                    Ok(_) => st.note = Some(("у ручки нет другого значения: раздвиньте «от» и «до»".into(), true)),
                                    Err(e) => st.note = Some((e, true)),
                                }
                            }
                        });
                    });
                }
                if !shape.preview.is_empty() {
                    ui.label(
                        RichText::new(
                            "Ручки не как в файле: стрелки деталей спрятаны, пока не нажмёте «Как в файле»",
                        )
                        .color(MUTED)
                        .size(FONT_SMALL),
                    );
                }
                ui.add_space(GAP_S);
                if ui
                    .button("+ Ручка")
                    .on_hover_text("Новая ручка модели")
                    .clicked()
                {
                    let mut ps = params.clone();
                    ps.push(model_params::new_param(&params));
                    write = Some(ps);
                }
            }
            if let Some((note, bad)) = &st.note {
                ui.label(
                    RichText::new(note)
                        .color(if *bad { BAD } else { MUTED })
                        .size(FONT_SMALL),
                );
            }
        });
        if let Some(t) = new_text {
            st.teach = None;
            set_text = Some(t);
        }
        if set_text.is_some()
            && st
                .teach
                .as_ref()
                .is_some_and(|t| Some(&t.before) == set_text.as_ref())
        {
            st.teach = None;
        }
        if let Some(ps) = write {
            match model_params::write(text, &ps) {
                Ok(t) => {
                    let committed = !ui.ctx().input(|i| i.pointer.primary_down());
                    self.actions.push(Action::ShapeText {
                        text: t,
                        commit: committed,
                    });
                    // Убранные и переименованные ручки уходят из «Посмотреть».
                    let m: BTreeMap<String, f32> = shape
                        .preview
                        .iter()
                        .filter(|(n, _)| ps.iter().any(|p| &p.name == *n))
                        .map(|(n, v)| (n.clone(), *v))
                        .collect();
                    if m.len() != shape.preview.len() {
                        preview = Some(m);
                    }
                }
                Err(e) => tracing::warn!("Ручки не записались: {e}"),
            }
        }
        if let Some(t) = set_text {
            self.actions.push(Action::ShapeText {
                text: t,
                commit: true,
            });
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
        if let Some(m) = preview {
            self.actions.push(Action::ShapePreview(m));
        }
    }

    /// Окно сцены во «Формах» (М.2): движок рисует модель на подставке; сверху полоса с
    /// именем модели и кнопками, мышь поворачивает камеру.
    pub(in crate::editor::ui) fn shape_view(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let full = ui.max_rect();
        let bar = Rect::from_min_size(full.min, vec2(full.width(), TOOLBAR_HEIGHT));
        let rect = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        // Четыре вида (Ур.9): движок рисует камеру в левой верхней четверти, остальные три —
        // плоские чертежи редактора.
        let quad = self
            .four_views(shape, shape.scene && self.play_now != PlayState::Edit)
            .then(|| super::super::ortho::quarters(rect));
        let rect = quad.map_or(rect, |q| q[0]);
        if let Some(q) = quad {
            self.ortho_views(ui, shape, [q[1], q[2], q[3]]);
        }
        self.viewport = Some(rect);
        ui.painter().rect_filled(bar, 0, PANEL);
        ui.painter()
            .hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(LINE, BORDER));
        let mut add_point = false;
        let actions = &mut self.actions;
        let selected = &self.world.shape_selected;
        let snap = &mut self.world.snap;
        let view = &mut self.world.view;
        let four = &mut self.world.ortho;
        let cam = |c| Action::ShapeCamera(c);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(GAP_L, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.label(
                    RichText::new(if shape.scene {
                        format!("Сцена 3D: {}", shape.name)
                    } else {
                        format!("Форма: {}", shape.name)
                    })
                    .size(FONT_CHIP)
                    .color(TEXT),
                );
                ui.add_space(GAP_XL);
                ui.spacing_mut().item_spacing.x = GAP_XS;
                for a in ShapeAngle::ALL {
                    if angle_button(ui, a).clicked() {
                        actions.push(cam(ShapeCam::View(a)));
                    }
                }
                // Четыре вида (Ур.9) — рядом с готовыми углами камеры.
                if shape.scene
                    && icon_toggle(ui, "layout-grid", four.on)
                        .on_hover_text(
                            "Четыре вида, как у Unreal: камера, сверху, спереди и сбоку. В \
                             плоских видах щелчок выбирает предмет, левая по выбранному — \
                             двигать, правая — сдвинуть вид, колесо — ближе",
                        )
                        .clicked()
                {
                    four.on = !four.on;
                }
                ui.add_space(GAP_L);
                if ui
                    .button(RichText::new("Деталь крупно").size(FONT_CHIP))
                    .on_hover_text(
                        "Камера встаёт к выбранной детали и ходит вокруг неё (F). \
                         Двойной щелчок по детали в иерархии — то же самое",
                    )
                    .clicked()
                {
                    actions.push(cam(ShapeCam::Focus(selected.clone())));
                }
                // Фб.4: точка крепления — куда в сцене встанет деталь.
                if !shape.scene
                    && shape.live.is_none()
                    && ui
                        .button(RichText::new("+ Точка").size(FONT_CHIP))
                        .on_hover_text(
                            "Новая точка крепления там, куда смотрит середина окна. На неё \
                             в уровне встаёт деталь, которую тянут из «Ассетов»",
                        )
                        .clicked()
                {
                    add_point = true;
                }
                ui.add_space(GAP_L);
                snap_bar(ui, snap, shape.scene);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP_M;
                    // Уровень «Мира» не закрывают: вместо него открывают другой.
                    if !shape.scene
                        && ui
                            .button(RichText::new("Закрыть").size(FONT_CHIP))
                            .on_hover_text("Вернуться к проводнику (Esc)")
                            .clicked()
                    {
                        actions.push(Action::CloseShape);
                    }
                    let mut spin = shape.spin;
                    if ui
                        .add_enabled(
                            !shape.free,
                            egui::Checkbox::new(
                                &mut spin,
                                RichText::new("Вращать").size(FONT_CHIP),
                            ),
                        )
                        .on_hover_text("Модель медленно поворачивается на подставке")
                        .changed()
                    {
                        actions.push(cam(ShapeCam::Spin(spin)));
                    }
                    quality_menu(ui, shape, actions);
                    ui.separator();
                    ui.spacing_mut().item_spacing.x = GAP_XS;
                    // Плоский вид (Ур.5): чертёж без перспективы, как виды Top/Front в Unreal.
                    let ortho = crate::editor::shapes::is_ortho(&shape.camera);
                    if ui
                        .selectable_label(ortho, RichText::new("Плоско").size(FONT_CHIP))
                        .on_hover_text(
                            "Вид без перспективы, как чертёж: вместе с кнопками видов слева \
                             (сверху, спереди, сбоку) удобно ровнять предметы",
                        )
                        .clicked()
                    {
                        actions.push(cam(ShapeCam::Ortho(!ortho)));
                    }
                    // Режимы показа (Ур.8), как список Lit / Unlit / Lighting Only в Unreal.
                    ui.menu_button(RichText::new(view.title()).size(FONT_CHIP), |ui| {
                        for v in reyvec_gpu::SpaceView::ALL {
                            if ui
                                .selectable_label(*view == v, v.title())
                                .on_hover_text(v.hint())
                                .clicked()
                            {
                                *view = v;
                                actions.push(Action::SpaceView(v));
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Как показать сцену: обычный свет или отладочные виды");
                    for (free, name, hint) in [
                        (
                            true,
                            "Полёт",
                            "Свободная камера: правая кнопка — оглядеться, W A S D — лететь, \
                             Q и E — вниз и вверх, Shift — быстрее, колесо — вперёд-назад",
                        ),
                        (
                            false,
                            "Вокруг",
                            "Камера ходит вокруг модели или показанной детали: правая кнопка — \
                             повернуть, средняя — сдвинуть, колесо — ближе",
                        ),
                    ] {
                        if ui
                            .selectable_label(
                                shape.free == free,
                                RichText::new(name).size(FONT_CHIP),
                            )
                            .on_hover_text(hint)
                            .clicked()
                            && shape.free != free
                        {
                            actions.push(cam(ShapeCam::Free(free)));
                        }
                    }
                });
            },
        );
        if add_point {
            self.add_socket(ui, shape);
        }
        let response = ui.interact(
            rect,
            ui.scope_id().with("shape-view"),
            Sense::click_and_drag(),
        );
        self.viewport_hovered = response.hovered() || response.dragged();
        // Пока лепят глину (М.9б), левая кнопка у кисти: ручек нет.
        let sculpting = self.clay_file(shape).is_some();
        // Игра в уровне 3D (Р.14): только полёт камеры — ни ручек, ни ламп, ни выбора.
        let playing = shape.scene && self.play_now != PlayState::Edit;
        // Земля кистями (Ур.10): левая кнопка у кисти, в столбике — кисти.
        let terraining = !playing && self.terraining(shape);
        // Растительность кистью (Ур.11).
        let foliaging = !playing && !terraining && self.foliaging(shape);
        // Сплайны (Ур.12).
        let splining = !playing && !terraining && !foliaging && self.splining(shape);
        // Стройка по клеткам (Кб.3).
        let building = !playing && !terraining && !foliaging && !splining && self.building(shape);
        let has_ground = shape.scene && shape.terrain.is_some();
        // Режимы ручек детали — столбик значков у левого края окна.
        // Под ручками ещё «оси» и, в уровне, «на поверхность» (Ур.4).
        let extra = if sculpting {
            0.0
        } else if terraining {
            3.0 * 28.0 + GAP_S
        } else if foliaging || splining {
            GAP_S
        } else if building {
            3.0 * 28.0 + GAP_S
        } else {
            GAP_S
                + if shape.scene { 4.0 } else { 1.0 } * 28.0
                + if has_ground { 2.0 * 28.0 } else { 0.0 }
        };
        let tools = Rect::from_min_size(
            rect.left_top() + vec2(12.0, 72.0),
            vec2(36.0, 3.0 * 28.0 + 8.0 + extra),
        );
        if !playing {
            ui.painter()
                .rect_filled(tools, RADIUS_S, PANEL.gamma_multiply(0.9));
        }
        if !playing {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(tools.shrink(4.0))
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    // Пока лепят глину (М.9б), в столбике — кисти, а не ручки.
                    if sculpting {
                        for b in clay::BRUSHES {
                            if clay::brush_button(ui, b, self.world.clay.brush == b)
                                .on_hover_text(clay::brush_hint(b))
                                .clicked()
                            {
                                self.world.clay.brush = b;
                            }
                        }
                        return;
                    }
                    // Кисти земли (Ур.10) вместо ручек; «гора» внизу — назад к ручкам.
                    if terraining {
                        self.terrain_tools(ui);
                        ui.add_space(GAP_S);
                        if icon_toggle(ui, "mountain", true)
                            .on_hover_text("Земля кистью включена. Щелчок — назад к ручкам")
                            .clicked()
                        {
                            self.world.terrain.on = false;
                        }
                        return;
                    }
                    if splining {
                        if icon_toggle(ui, "route", true)
                            .on_hover_text("Сплайны включены. Щелчок — назад к ручкам")
                            .clicked()
                        {
                            self.world.spline.on = false;
                        }
                        return;
                    }
                    if building {
                        self.build_tools(ui);
                        ui.add_space(GAP_S);
                        if icon_toggle(ui, "brick-wall", true)
                            .on_hover_text("Стройка включена. Щелчок — назад к ручкам")
                            .clicked()
                        {
                            self.world.build.on = false;
                        }
                        return;
                    }
                    if foliaging {
                        self.foliage_tools(ui);
                        ui.add_space(GAP_S);
                        if icon_toggle(ui, "trees", true)
                            .on_hover_text(
                                "Растительность кистью включена. Щелчок — назад к ручкам",
                            )
                            .clicked()
                        {
                            self.world.foliage.on = false;
                        }
                        return;
                    }
                    for m in GizmoMode::ALL {
                        if gizmo_button(ui, m, self.world.gizmo_mode == m)
                            .on_hover_text(m.hint())
                            .clicked()
                        {
                            self.world.gizmo_mode = m;
                        }
                    }
                    // Оси стрелок и посадка на поверхность (Ур.4), как у Unreal рядом с
                    // ручками.
                    ui.add_space(GAP_S);
                    let local = self.world.snap.local;
                    if icon_toggle(ui, if local { "box" } else { "globe" }, local)
                        .on_hover_text(if local {
                            "Свои оси: стрелки сдвига вдоль повёрнутой детали. Щелчок — оси мира"
                        } else {
                            "Оси мира: стрелки сдвига вдоль X, Y, Z мира (родителя). Щелчок — \
                             свои оси детали"
                        })
                        .clicked()
                    {
                        self.world.snap.local = !local;
                    }
                    if shape.scene
                        && icon_toggle(ui, "arrow-down-to-line", self.world.snap.surface)
                            .on_hover_text(
                                "На поверхность: предмет, сдвинутый по X или Z, сам садится \
                                 на то, что под ним (землю, ступени, крышу)",
                            )
                            .clicked()
                    {
                        self.world.snap.surface = !self.world.snap.surface;
                    }
                    if has_ground
                        && icon_toggle(ui, "mountain", false)
                            .on_hover_text(
                                "Земля кистью (как Landscape у Unreal): поднять, опустить, \
                                 сгладить, выровнять, раскрасить",
                            )
                            .clicked()
                    {
                        self.world.terrain.on = true;
                        self.world.foliage.on = false;
                        self.world.spline.on = false;
                        self.world.build.on = false;
                    }
                    if has_ground
                        && icon_toggle(ui, "trees", false)
                            .on_hover_text(
                                "Растительность кистью (как Foliage у Unreal): деревья, кусты, \
                                 камни копиями по земле",
                            )
                            .clicked()
                    {
                        self.world.foliage.on = true;
                        self.world.terrain.on = false;
                        self.world.spline.on = false;
                        self.world.build.on = false;
                    }
                    if shape.scene
                        && icon_toggle(ui, "route", false)
                            .on_hover_text(
                                "Сплайны (как у Unreal): забор, дорога, стена или путь вдоль \
                                 кривой по точкам",
                            )
                            .clicked()
                    {
                        self.world.spline.on = true;
                        self.world.terrain.on = false;
                        self.world.foliage.on = false;
                        self.world.build.on = false;
                    }
                    if shape.scene
                        && icon_toggle(ui, "brick-wall", false)
                            .on_hover_text(
                                "Стройка (Кб.3): уровень из блоков по клеткам — стены, пол,                                  лестницы метками, детали ставят правила набора",
                            )
                            .clicked()
                    {
                        self.world.build.on = true;
                        self.world.terrain.on = false;
                        self.world.foliage.on = false;
                        self.world.spline.on = false;
                    }
                },
            );
        }
        // Левая кнопка — выбор и ручки детали (М.4), правая — повернуть, средняя —
        // сдвинуть.
        // Ручки модели не как в файле (М.6, «Посмотреть»): на подставке не то, что в
        // тексте, поэтому стрелки деталей спрятаны.
        let gizmo = if shape.preview.is_empty()
            && !sculpting
            && !terraining
            && !foliaging
            && !splining
            && !building
            && !playing
        {
            self.shape_gizmo(ui, shape)
        } else {
            None
        };
        // Лампы сцены 3D (М.8б) — кружки поверх; мышь сначала им.
        let dots = if shape.scene && !playing {
            // Части уровня (Ур.13) — ромбики с именем файла.
            self.part_marks(ui, shape);
            self.lamp_dots(ui, shape, rect)
        } else {
            Vec::new()
        };
        // Точки крепления модели (Фб.4): стрелки-оси, мышь сначала им.
        let socket_busy = !shape.scene
            && !sculpting
            && shape.live.is_none()
            && shape.preview.is_empty()
            && self.world.gizmo_drag.is_none()
            && self.socket_marks(ui, &response, shape, rect);
        let lamp_busy = socket_busy
            || (shape.scene
                && !playing
                && self.world.gizmo_drag.is_none()
                && (self.stain_pointer(ui, &response, shape)
                    || self.lamp_pointer(ui, &response, shape, &dots)));
        let clay_busy = !lamp_busy && !playing && self.clay_pointer(ui, &response, shape);
        let ground_busy = !lamp_busy && !playing && self.terrain_pointer(ui, &response, shape);
        let plant_busy = !lamp_busy && !playing && self.foliage_pointer(ui, &response, shape);
        let spline_busy = !lamp_busy && !playing && self.spline_pointer(ui, &response, shape);
        let build_busy = !lamp_busy && !playing && self.build_pointer(ui, &response, shape);
        if !lamp_busy
            && !clay_busy
            && !ground_busy
            && !plant_busy
            && !spline_busy
            && !build_busy
            && !playing
        {
            self.shape_pointer(ui, &response, shape, gizmo.as_ref());
        }
        if shape.scene && !playing {
            self.scene_drop(ui, &response, shape, rect);
        }
        if !shape.scene && !sculpting && shape.live.is_none() {
            self.socket_card(ui, shape, rect);
        }
        let d = response.drag_delta();
        // В игре оглядываются и левой кнопкой: выбирать нечего.
        let camera_drag = response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (playing && response.dragged_by(egui::PointerButton::Primary));
        if camera_drag && d != Vec2::ZERO {
            let pan = response.dragged_by(egui::PointerButton::Middle);
            self.actions.push(cam(if pan {
                ShapeCam::Pan(d)
            } else {
                ShapeCam::Orbit(d)
            }));
            endless_drag(ui.ctx());
            ui.ctx().set_cursor_icon(if pan {
                CursorIcon::Move
            } else {
                CursorIcon::Grabbing
            });
        }
        if response.hovered() || response.dragged() {
            let steps = ui.input(wheel_steps);
            // Колесо с Alt у кисти глины — её размер.
            let brush_size =
                (sculpting || terraining || foliaging) && ui.input(|i| i.modifiers.alt);
            // Колесо с зажатой правой кнопкой в полёте — скорость полёта (Ур.5, как в Unreal).
            let speed = shape.free && ui.input(|i| i.pointer.secondary_down());
            if steps != 0.0 && speed {
                let v = (self.world.fly_speed * 1.25_f32.powf(steps)).clamp(0.1, 16.0);
                self.world.fly_speed = v;
                self.world.space.note = Some((
                    format!("Скорость полёта ×{v:.2}"),
                    std::time::Instant::now(),
                ));
            } else if steps != 0.0 && !brush_size {
                self.actions.push(cam(ShapeCam::Zoom(steps)));
            }
            // W A S D, Q E ведут камеру в полёте и, как в других редакторах, пока зажата
            // правая кнопка (без неё W E R — ручки детали).
            let looking = ui.input(|i| i.pointer.secondary_down());
            if (shape.free || looking || playing) && !ui.ctx().egui_wants_keyboard_input() {
                let (dir, dt) = ui.input(|i| {
                    let k = |a: egui::Key, b: egui::Key| {
                        f32::from(u8::from(i.key_down(a))) - f32::from(u8::from(i.key_down(b)))
                    };
                    use egui::Key::*;
                    let fast = if i.modifiers.shift { 3.0 } else { 1.0 };
                    (
                        // В игре пробел — тоже вверх: у героя (Жн.27) это прыжок.
                        [
                            k(D, A) * fast,
                            k(E, Q).max(f32::from(u8::from(playing && i.key_down(Space)))) * fast,
                            k(W, S) * fast,
                        ],
                        i.stable_dt.min(0.1),
                    )
                });
                if dir != [0.0; 3] {
                    let dt = dt * self.world.fly_speed;
                    self.actions.push(cam(ShapeCam::Fly(dir, dt)));
                }
            }
        }
        let painter = ui.painter_at(rect);
        // Подсказка по клавишам — значок «?»: при наведении сразу всплывает список.
        let tools: &[(&str, &str)] = if building {
            &[
                ("Левая по клеткам", "ставить метку кисти"),
                ("Ctrl", "убрать"),
                ("«Комната»", "тянуть: стены по краю, пол внутри"),
                ("Shift с «комнатой»", "весь прямоугольник одной меткой"),
                ("Page Up / Page Down", "этаж выше / ниже"),
                ("Значок «кирпичи»", "назад к ручкам"),
            ]
        } else if splining {
            &[
                ("Щелчок по земле", "точка в конец сплайна"),
                ("Тянуть точку", "сдвинуть её"),
                ("Ctrl + щелчок по точке", "убрать её"),
                ("Значок «путь»", "назад к ручкам"),
            ]
        } else if foliaging {
            &[
                ("Левая по земле", "сажать копии вида"),
                ("Ctrl", "убрать копии в круге"),
                ("Alt + колесо", "радиус кисти"),
                ("Значок «деревья»", "назад к ручкам"),
            ]
        } else if terraining {
            &[
                ("Левая по земле", "кисть"),
                ("Ctrl", "наоборот: поднять ↔ опустить"),
                ("Shift", "сгладить"),
                ("Alt + колесо", "радиус кисти"),
                ("Значок «гора»", "назад к ручкам"),
            ]
        } else if sculpting {
            &[
                ("Левая на глине", "лепить кистью"),
                ("Ctrl", "наоборот: нарастить ↔ вдавить"),
                ("Shift", "сгладить"),
                ("Alt + колесо", "размер кисти"),
                ("Левая мимо глины", "выбрать другую деталь"),
            ]
        } else if shape.scene {
            &[
                ("Левая", "выбрать предмет и тянуть его ручки"),
                ("Двойной щелчок, Alt", "деталь внутри предмета"),
                ("Ctrl / Shift + щелчок", "добавить к выбранным"),
                ("Левая с пустого места", "рамка: выбрать всех внутри"),
                ("W / E / R", "ручки: двигать / повернуть / размер"),
                ("End", "поставить на пол"),
                ("Ctrl+1…9, 1…9", "запомнить вид камеры, вернуться к нему"),
                ("Правая + колесо", "скорость полёта"),
                ("H", "скрыть в редакторе"),
                ("Значки", "лампы, модели, герой: тянуть, с Shift — вверх"),
                ("Из «Ассетов»", "перетащить модель в окно"),
            ]
        } else {
            &[
                ("Левая", "выбрать деталь и тянуть её ручки"),
                ("W / E / R", "ручки: двигать / повернуть / размер"),
            ]
        };
        let camera: &[(&str, &str)] = if shape.free {
            &[
                ("Правая", "оглядеться (щелчок — меню детали)"),
                ("W A S D", "лететь"),
                ("Q / E", "вниз / вверх"),
                ("Shift", "быстрее"),
                ("Колесо", "вперёд / назад"),
                ("Средняя", "сдвинуть"),
            ]
        } else {
            &[
                ("Правая", "повернуть вокруг (щелчок — меню детали)"),
                ("Правая + W A S D", "лететь"),
                ("Q / E", "вниз / вверх"),
                ("Shift", "быстрее"),
                ("Средняя", "сдвинуть"),
                ("Колесо", "ближе / дальше"),
            ]
        };
        let common: &[(&str, &str)] = &[
            ("F", "выбранное крупно"),
            ("Ctrl+Z / Ctrl+Y", "отменить / вернуть"),
            ("Esc", "назад к сцене"),
        ];
        let help = Rect::from_min_size(rect.left_top() + vec2(12.0, 12.0), vec2(26.0, 26.0));
        let r = ui.interact(help, ui.scope_id().with("shape-help"), Sense::hover());
        if r.hovered() {
            egui::Area::new(ui.scope_id().with("shape-help-list"))
                .order(egui::Order::Tooltip)
                .fixed_pos(help.right_top() + vec2(GAP_M, 0.0))
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        for (title, rows) in [
                            (
                                if sculpting {
                                    "Лепка"
                                } else if terraining {
                                    "Земля"
                                } else if building {
                                    "Стройка"
                                } else if foliaging {
                                    "Растительность"
                                } else if splining {
                                    "Сплайны"
                                } else {
                                    "Мышь"
                                },
                                tools,
                            ),
                            ("Камера", camera),
                            ("Ещё", common),
                        ] {
                            ui.label(RichText::new(title).color(TEXT).size(FONT_CHIP).strong());
                            egui::Grid::new(("shape-help", title))
                                .num_columns(2)
                                .spacing(vec2(GAP_L, GAP_XS))
                                .show(ui, |ui| {
                                    for (key, what) in rows {
                                        ui.label(
                                            RichText::new(*key).color(ACCENT).size(FONT_SMALL),
                                        );
                                        ui.label(
                                            RichText::new(*what).color(TEXT_DIM).size(FONT_SMALL),
                                        );
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(GAP_S);
                        }
                    });
                });
        }
        painter.circle(
            help.center(),
            12.0,
            Color32::from_rgba_unmultiplied(21, 24, 30, 220),
            Stroke::new(1.0, if r.hovered() { ACCENT } else { BORDER_STRONG }),
        );
        painter.text(
            help.center(),
            Align2::CENTER_CENTER,
            "?",
            FontId::proportional(FONT_CHIP + 2.0),
            if r.hovered() { ACCENT } else { TEXT_DIM },
        );
        let at = rect.left_top() + vec2(48.0, 12.0);
        if let Some(e) = shape.error {
            chip(&painter, at, &format!("Ошибка в модели: {e}"), BAD);
        } else {
            self.scene_note_chip(&painter, at);
        }
    }
}

/// Полоса привязок (Ур.4): сетка сдвига, шаг поворота и шаг размера. Щелчок по названию включает
/// привязку, по числу — следующий шаг.
fn snap_bar(ui: &mut Ui, snap: &mut super::Snap, scene: bool) {
    let grid = match snap.grid {
        g if g > 0.0 => g,
        _ if scene => 0.25,
        _ => 0.01,
    };
    let metres = |v: f64| {
        if v < 1.0 {
            format!("{} см", (v * 100.0).round())
        } else {
            format!("{} м", v)
        }
    };
    // Значок вместо слова «Сетка»: полоса окна узкая (Ур.8).
    if icon_toggle(ui, "grid-3x3", snap.grid_on)
        .on_hover_text("Сетка: привязка сдвига к шагу. Ctrl на время протяжки — наоборот")
        .clicked()
    {
        snap.grid_on = !snap.grid_on;
    }
    if ui
        .button(RichText::new(metres(grid)).size(FONT_CHIP))
        .on_hover_text("Шаг сетки: щелчок — следующий")
        .clicked()
    {
        let i = super::GRID_STEPS
            .iter()
            .position(|&g| (g - grid).abs() < 1e-9);
        snap.grid = super::GRID_STEPS[i.map_or(0, |i| (i + 1) % super::GRID_STEPS.len())];
        snap.grid_on = true;
    }
    // Значок вместо слова «Угол»: полоса окна узкая (Ур.8).
    if icon_toggle(ui, "rotate-cw", snap.angle_on)
        .on_hover_text("Угол: привязка поворота к шагу. Ctrl на время протяжки — наоборот")
        .clicked()
    {
        snap.angle_on = !snap.angle_on;
    }
    if ui
        .button(RichText::new(format!("{}°", snap.angle)).size(FONT_CHIP))
        .on_hover_text("Шаг поворота: щелчок — следующий")
        .clicked()
    {
        let i = super::ANGLE_STEPS
            .iter()
            .position(|&a| (a - snap.angle).abs() < 1e-9);
        snap.angle = super::ANGLE_STEPS[i.map_or(0, |i| (i + 1) % super::ANGLE_STEPS.len())];
        snap.angle_on = true;
    }
    // Значок вместо слова «Размер»: полоса окна узкая (Ур.8).
    if icon_toggle(ui, "scaling", snap.size_on)
        .on_hover_text("Размер: привязка размера к шагу. Ctrl на время протяжки — наоборот")
        .clicked()
    {
        snap.size_on = !snap.size_on;
    }
    if ui
        .button(RichText::new(format!("{}%", (snap.size * 100.0).round())).size(FONT_CHIP))
        .on_hover_text("Шаг размера: щелчок — следующий")
        .clicked()
    {
        let i = super::SIZE_STEPS
            .iter()
            .position(|&a| (a - snap.size).abs() < 1e-9);
        snap.size = super::SIZE_STEPS[i.map_or(0, |i| (i + 1) % super::SIZE_STEPS.len())];
        snap.size_on = true;
    }
}

/// Рёбра коробки `lo…hi` на экране (`to_screen` — точка сцены в точку окна).
fn frame_box(
    painter: &egui::Painter,
    to_screen: &dyn Fn(glam::Vec3) -> Option<Pos2>,
    lo: glam::Vec3,
    hi: glam::Vec3,
    color: Color32,
) {
    let corner = |k: usize| {
        glam::Vec3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        )
    };
    for (a, b) in [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        if let (Some(p), Some(q)) = (to_screen(corner(a)), to_screen(corner(b))) {
            painter.line_segment([p, q], Stroke::new(1.0, color));
        }
    }
}

impl EditorUi {
    /// Добавить предмет уровня к выбранным или убрать его оттуда (Ур.2). Выбранных нет —
    /// он становится главным; убрали главного — главным становится следующий.
    pub(in crate::editor::ui) fn toggle_more(&mut self, p: Vec<usize>) {
        let p: Vec<usize> = p.into_iter().take(1).collect();
        if p.is_empty() {
            return;
        }
        let w = &mut self.world;
        if w.shape_selected.len() != 1 {
            w.shape_more.clear();
            w.shape_selected = p;
        } else if w.shape_selected == p {
            w.shape_selected = if w.shape_more.is_empty() {
                Vec::new()
            } else {
                w.shape_more.remove(0)
            };
        } else if let Some(i) = w.shape_more.iter().position(|m| *m == p) {
            w.shape_more.remove(i);
        } else {
            w.shape_more.push(p);
        }
    }

    /// Delete при нескольких выбранных предметах уровня: убрать все одной правкой (Ур.2).
    /// `true` — клавиша ушла им.
    pub(in crate::editor::ui) fn remove_many(&mut self, text: &str) -> bool {
        if self.world.shape_more.is_empty() || self.world.shape_selected.len() != 1 {
            return false;
        }
        let mut all: Vec<Vec<usize>> = std::iter::once(self.world.shape_selected.clone())
            .chain(self.world.shape_more.iter().cloned())
            .filter(|p| !self.part_locked(p))
            .collect();
        // С конца списка: номера ещё не убранных не сдвигаются.
        all.sort_by(|a, b| b.cmp(a));
        let mut text = text.to_owned();
        for p in &all {
            let Ok(root) = shape_edit::parse(&text) else {
                return true;
            };
            let Some(part) = root.at(p).filter(|x| x.removable) else {
                continue;
            };
            match shape_edit::remove(&text, part) {
                Ok(t) => text = t,
                Err(e) => {
                    tracing::warn!("Не убрать: {e}");
                    return true;
                }
            }
        }
        self.world.shape_selected.clear();
        self.world.shape_more.clear();
        self.actions.push(Action::ShapeText { text, commit: true });
        true
    }

    /// End: выбранные предметы уровня опускаются (или поднимаются) низом на первую
    /// поверхность под ними, как End в Unreal (Ур.4).
    pub(in crate::editor::ui) fn drop_to_floor(&mut self, shape: &ShapeInfo) {
        let all: Vec<Vec<usize>> = std::iter::once(self.world.shape_selected.clone())
            .chain(self.world.shape_more.iter().cloned())
            .filter(|p| p.len() == 1 && !self.part_locked(p))
            .collect();
        let mut text = shape.text.to_owned();
        let mut moved = false;
        for p in &all {
            if let Some(t) = settle(&text, shape.hidden, p) {
                text = t;
                moved = true;
            }
        }
        if moved {
            self.actions.push(Action::ShapeText { text, commit: true });
        } else {
            tracing::info!("Под выбранным нет поверхности: ставить некуда");
        }
    }

    /// Выровнять или расставить выбранные предметы уровня одной правкой (Ур.6).
    fn align_many(&mut self, text: &str, how: Align3) {
        let all: Vec<Vec<usize>> = std::iter::once(self.world.shape_selected.clone())
            .chain(self.world.shape_more.iter().cloned())
            .filter(|p| p.len() == 1 && !self.part_locked(p))
            .collect();
        let Ok(root) = shape_edit::parse(text) else {
            return;
        };
        let items: Vec<_> = all
            .iter()
            .filter_map(|p| {
                let (lo, hi) = crate::editor::shapes::part_bounds(text, p)?;
                let part = root.at(p)?;
                Some((
                    p.clone(),
                    lo,
                    hi,
                    shape_edit::read_vec3(text, part.moved, "at", [0.0; 3]),
                ))
            })
            .collect();
        let mut out = text.to_owned();
        for (p, at) in arrange3(&items, how) {
            let Ok(r) = shape_edit::parse(&out) else {
                return;
            };
            let Some(part) = r.at(&p) else { continue };
            match shape_edit::set_moved(&out, part, "at", &shape_edit::triple(at)) {
                Ok(t) => out = t,
                Err(e) => return tracing::warn!("Не выровнять: {e}"),
            }
        }
        if out != text {
            self.actions.push(Action::ShapeText {
                text: out,
                commit: true,
            });
        }
    }

    /// Где стоят ещё выбранные предметы уровня: им ехать вместе со стрелкой (Ур.2).
    fn more_starts(&self, text: &str, h: Handle) -> Vec<(Vec<usize>, [f64; 3])> {
        if !matches!(h, Handle::Move(_)) {
            return Vec::new();
        }
        let Ok(root) = shape_edit::parse(text) else {
            return Vec::new();
        };
        self.world
            .shape_more
            .iter()
            .filter(|m| !self.part_locked(m))
            .filter_map(|m| {
                let part = root.at(m)?;
                Some((
                    m.clone(),
                    shape_edit::read_vec3(text, part.moved, "at", [0.0; 3]),
                ))
            })
            .collect()
    }

    /// Рамка выбора в окне уровня (Ур.2): левую кнопку тянут с пустого места — выбраны
    /// предметы, чьи середины внутри рамки (с Ctrl или Shift — добавить к выбранным).
    /// `true` — мышь занята рамкой.
    fn marquee(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
        gizmo: Option<&Gizmo>,
    ) -> bool {
        let screen = self.shape_screen(ui, shape);
        if response.drag_started_by(egui::PointerButton::Primary)
            && !gizmo.is_some_and(|g| g.hot.is_some())
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            let aspect = screen.width() / screen.height().max(1.0);
            let x = (from.x - screen.left()) / screen.width() * 2.0 - 1.0;
            let y = 1.0 - (from.y - screen.top()) / screen.height() * 2.0;
            let (o, d) = shape.camera.ray([x, y], aspect);
            let o = o - glam::Vec3::from(shape.shift);
            let empty =
                crate::editor::shapes::pick(shape.text, shape.hidden, o, d, shape.camera.far)
                    .is_none();
            if empty {
                self.world.shape_marquee = Some(from);
            }
        }
        let Some(from) = self.world.shape_marquee else {
            return false;
        };
        let to = response
            .interact_pointer_pos()
            .or(response.hover_pos())
            .unwrap_or(from);
        let rect = Rect::from_two_pos(from, to);
        if response.dragged_by(egui::PointerButton::Primary) {
            let painter = ui.painter_at(screen);
            painter.rect_filled(rect, 0, ACCENT.gamma_multiply(0.12));
            painter.rect_stroke(rect, 0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Middle);
            return true;
        }
        self.world.shape_marquee = None;
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = glam::Vec3::from(shape.shift);
        let count = shape_edit::parse(shape.text).map_or(0, |r| r.children.len());
        let inside: Vec<Vec<usize>> = (0..count)
            .map(|i| vec![i])
            .filter(|p| !self.part_locked(p) && !shape.hidden.contains(p))
            .filter(|p| {
                let Some((lo, hi)) = crate::editor::shapes::part_bounds(shape.text, p) else {
                    return false;
                };
                let Some(n) = shape.camera.project((lo + hi) * 0.5 + shift, aspect) else {
                    return false;
                };
                let at = pos2(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                );
                n.z > 0.0 && n.z <= 1.0 && rect.contains(at)
            })
            .collect();
        let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if !add {
            self.world.shape_selected.clear();
            self.world.shape_more.clear();
        }
        self.world.space.mark = None;
        for p in inside {
            let have = self.world.shape_selected == p || self.world.shape_more.contains(&p);
            if !have {
                self.toggle_more(p);
            }
        }
        true
    }
}

/// Что выбирает щелчок (Ур.2, как в Unreal): в уровне 3D — предмет целиком (башню, а не
/// цилиндр внутри неё), двойной щелчок или Alt — саму деталь. В модели — всегда деталь.
pub(in crate::editor::ui) fn level_pick(scene: bool, part: Vec<usize>, deep: bool) -> Vec<usize> {
    if scene && !deep {
        part.into_iter().take(1).collect()
    } else {
        part
    }
}

/// Кнопка-переключатель значком в столбце ручек (подсвечена, когда включена).
fn icon_toggle(ui: &mut Ui, name: &str, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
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

/// Кнопка режима ручек значком: крест стрелок — двигать, дуга со стрелкой — повернуть,
/// квадрат со стрелкой из угла — размер.
pub(in crate::editor::ui) fn gizmo_button(ui: &mut Ui, mode: GizmoMode, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, RADIUS_S, ACCENT.gamma_multiply(0.25));
    } else if resp.hovered() {
        painter.rect_filled(rect, RADIUS_S, HOVER);
    }
    let c = rect.center();
    let col = if on || resp.hovered() { TEXT } else { MUTED };
    let name = match mode {
        GizmoMode::Move => "move",
        GizmoMode::Turn => "rotate-cw",
        GizmoMode::Size => "scaling",
    };
    crate::editor::icons::paint(painter, c, name, col);
    resp
}

/// Кнопка готового вида: кубик, у которого выделена грань, на которую смотрит камера
/// (у невидимых граней — пунктир); название при наведении.
pub(in crate::editor::ui) fn angle_button(ui: &mut Ui, angle: ShapeAngle) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(rect, RADIUS_S, HOVER);
    }
    let c = rect.center() + vec2(0.0, 0.5);
    let k = 5.2;
    let at = |x: f32, y: f32, z: f32| c + vec2((x - z) * 0.866 * k, ((x + z) * 0.5 - y) * k);
    let face = |axis: usize, sign: f32| -> Vec<Pos2> {
        let quad = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        quad.iter()
            .map(|&(a, b)| match axis {
                0 => at(sign, a, b),
                1 => at(a, sign, b),
                _ => at(a, b, sign),
            })
            .collect()
    };
    let line = if resp.hovered() { TEXT } else { MUTED };
    let hot = if resp.hovered() {
        Color32::WHITE
    } else {
        ACCENT
    };
    let fill = hot.gamma_multiply(0.45);
    let lit = match angle {
        ShapeAngle::Front => vec![(2, 1.0)],
        ShapeAngle::Back => vec![(2, -1.0)],
        ShapeAngle::Left => vec![(0, -1.0)],
        ShapeAngle::Right => vec![(0, 1.0)],
        ShapeAngle::Top => vec![(1, 1.0)],
        ShapeAngle::Overview => vec![(0, 1.0), (1, 1.0), (2, 1.0)],
    };
    for &(axis, sign) in &lit {
        if sign < 0.0 {
            let pts = face(axis, sign);
            painter.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
            let mut ring = pts;
            ring.push(ring[0]);
            painter.extend(egui::Shape::dashed_line(
                &ring,
                Stroke::new(1.0, hot),
                2.0,
                1.5,
            ));
        }
    }
    for (axis, sign) in [(0, 1.0), (1, 1.0), (2, 1.0)] {
        let on = lit.contains(&(axis, sign));
        painter.add(egui::Shape::convex_polygon(
            face(axis, sign),
            if on { fill } else { Color32::TRANSPARENT },
            Stroke::new(1.0, if on { hot } else { line }),
        ));
    }
    resp.on_hover_text(angle.label())
}

/// Меню «Качество» подставки: время кадра на видеокарте и самые долгие проходы,
/// разрешение 3D-кадра, режим «треугольники».
pub(in crate::editor::ui) fn quality_menu(
    ui: &mut Ui,
    shape: &ShapeInfo,
    actions: &mut Vec<Action>,
) {
    let total = shape
        .passes
        .first()
        .map_or(String::new(), |(_, ms)| format!(" · {ms:.1} мс"));
    // Меню не закрывается после каждой галочки (находка проверки на 5080): только щелчком
    // мимо него или повторно по кнопке.
    let button = ui
        .button(RichText::new(format!("Качество{total}")).size(FONT_CHIP))
        .on_hover_text("Сколько стоит кадр и как его удешевить");
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(260.0);
            ui.label(RichText::new("Видеокарта на кадр, среднее за секунду").color(TEXT_DIM));
            if shape.passes.is_empty() {
                ui.label(RichText::new("замеров нет").color(MUTED));
            }
            for (i, (name, ms)) in shape.passes.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = if i == 0 { "весь кадр" } else { name };
                    ui.label(RichText::new(name).color(if i == 0 { TEXT } else { TEXT_DIM }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{ms:.2} мс")).monospace().color(TEXT));
                    });
                });
            }
            ui.separator();
            ui.label(RichText::new("Разрешение 3D").color(TEXT_DIM));
            ui.horizontal(|ui| {
                for s in reyvec_gpu::SpaceScale::ALL {
                    if ui.selectable_label(shape.scale == s, s.title()).clicked() {
                        actions.push(Action::SpaceScale(s));
                    }
                }
            });
            let mut tri = shape.triangles;
            if ui
                .checkbox(&mut tri, "Треугольники")
                .on_hover_text(
                    "Формы рисуются сетками, тени — картами: быстро на слабых видеокартах, \
                     но края чуть грубее",
                )
                .changed()
            {
                actions.push(Action::SpaceTriangles(tri));
            }
            let mut aa = shape.post_aa;
            if ui
                .checkbox(&mut aa, "Сглаживание по картинке")
                .on_hover_text(
                    "Края сглаживаются по готовой картинке, а не лучами: кадр заметно \
                     дешевле, тонкие края чуть мягче",
                )
                .changed()
            {
                actions.push(Action::PostAa(aa));
            }
            // Пд.7: то же, что в панели песочницы (Гр.1, Кл.2).
            let mut fsr = shape.fsr1;
            if ui
                .add_enabled(
                    shape.scale != reyvec_gpu::SpaceScale::Full,
                    egui::Checkbox::new(&mut fsr, "Растяжение FSR 1"),
                )
                .on_hover_text(
                    "Уменьшенная картинка 3D растягивается способом AMD FSR 1: края резче и \
                     без лесенки. Работает, когда разрешение 3D меньше 100 %",
                )
                .changed()
            {
                actions.push(Action::SpaceFsr1(fsr));
            }
            let mut occ = shape.occlusion;
            if ui
                .checkbox(&mut occ, "Отсев закрытых моделей")
                .on_hover_text(
                    "Кусочки моделей, закрытые другими моделями, не рисуются: вид тот же, \
                     кадр дешевле. Выключите, чтобы сравнить время",
                )
                .changed()
            {
                actions.push(Action::ModelOcclusion(occ));
            }
        });
}

/// Кнопка режима новой детали значком: два круга — объединение, круг с вырезом —
/// вырезание, общая часть кругов — пересечение. Название и пояснение при наведении.
pub(in crate::editor::ui) fn combine_button(
    ui: &mut Ui,
    how: shape_edit::Combine,
    on: bool,
) -> Response {
    use shape_edit::Combine;
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 24.0), Sense::click());
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if resp.hovered() {
        painter.rect_filled(rect, RADIUS_S, HOVER);
    }
    let hot = if on {
        SELECT
    } else if resp.hovered() {
        TEXT
    } else {
        MUTED
    };
    let name = match how {
        Combine::Add => "squares-unite",
        Combine::Cut => "squares-subtract",
        Combine::Intersect => "squares-intersect",
    };
    crate::editor::icons::paint(painter, rect.center(), name, hot);
    let hint = match how {
        Combine::Add => "Добавить: новая деталь прибавляется к модели",
        Combine::Cut => "Вырезать: новая деталь вырезается из выбранной части",
        Combine::Intersect => "Пересечь: от выбранной части остаётся общее с новой деталью",
    };
    resp.on_hover_text(hint)
}

/// Карточка «Предмет» у предмета сцены 3D (М.8): имя и материал по имени. `o` — скобка
/// предмета.
pub(in crate::editor::ui) fn object_card(
    ui: &mut Ui,
    naming: &mut Option<(usize, String)>,
    text: &str,
    o: usize,
    materials: &[String],
    send: &mut impl FnMut(Result<String, ron_edit::EditError>, bool),
) {
    let name = shape_edit::read_string(text, Some(o), "name").unwrap_or_default();
    let now = shape_edit::read_string(text, Some(o), "material").unwrap_or_default();
    card(ui, "Предмет", |ui| {
        ui.horizontal(|ui| {
            prop(ui, "Имя");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut buf = match naming {
                    Some((at, b)) if *at == o => b.clone(),
                    _ => name.clone(),
                };
                let r = ui.add(crate::editor::widgets::line(&mut buf).desired_width(170.0));
                if r.has_focus() {
                    *naming = Some((o, buf.clone()));
                }
                if r.lost_focus() {
                    *naming = None;
                    if buf != name {
                        send(
                            ron_edit::set_field_at(text, o, "name", &shape_edit::quoted(&buf)),
                            true,
                        );
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            prop(ui, "Материал");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                crate::editor::widgets::combo("object-material")
                    .selected_text(&now)
                    .show_ui(ui, |ui| {
                        for m in materials {
                            if ui.selectable_label(*m == now, m).clicked() && *m != now {
                                send(
                                    ron_edit::set_field_at(
                                        text,
                                        o,
                                        "material",
                                        &shape_edit::quoted(m),
                                    ),
                                    true,
                                );
                            }
                        }
                    });
            });
        });
    });
}

/// Карточка «Модель» у ссылки `Use` (М.8): какая модель и её ручки (М.6) у этой копии.
pub(in crate::editor::ui) fn use_card(
    ui: &mut Ui,
    text: &str,
    part: &shape_edit::Part,
    root: &Path,
    send: &mut impl FnMut(Result<String, ron_edit::EditError>, bool),
    end: &mut bool,
) {
    let Some(model) = shape_edit::read_string(text, part.open, "model") else {
        return;
    };
    let file = reyvec_sdf::shape_model::model_path(root, &model)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok());
    let params = file.as_deref().map(model_params::read).unwrap_or_default();
    let values: std::collections::BTreeMap<String, f32> = part
        .open
        .and_then(|o| {
            let s = text.as_bytes();
            let f = ron_edit::fields(s, o)?
                .into_iter()
                .find(|f| f.name == "params")?;
            ron::from_str(&text[f.value]).ok()
        })
        .unwrap_or_default();
    card(ui, "Модель", |ui| {
        ui.label(RichText::new(&model).color(TEXT));
        // Модель по рецепту (`models/<имя>.rrecipe`): своего файла формы нет, ручки
        // рецепта — в свойствах файла в «Ассетах».
        let recipe = file.is_none()
            && reyvec_sdf::shape_model::recipe_path(root, &model).is_ok_and(|p| p.is_file());
        if recipe {
            ui.label(
                RichText::new("Модель по рецепту: ручки рецепта — в «Ассетах», у файла .rrecipe")
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        } else if file.is_none() {
            ui.label(
                RichText::new("Файл модели не прочитать")
                    .color(BAD)
                    .size(FONT_SMALL),
            );
        }
        // Состояние модели (Сс.1, Пд.6): «открыт», «пустой»…
        super::super::model_states::use_state_row(ui, text, part, file.as_deref(), send);
        // Износ и обгорелость (Сс.2, Пд.12).
        super::super::model_states::use_wear_rows(ui, text, part, send, end);
        for p in &params {
            ui.horizontal(|ui| {
                prop(ui, &p.name);
                let mut v = values.get(&p.name).copied().unwrap_or(p.value);
                ui.spacing_mut().slider_width = 130.0;
                let r = ui
                    .add(egui::Slider::new(&mut v, p.min..=p.max))
                    .on_hover_text(format!("Ручка модели; в её файле {}", p.value));
                if r.changed() {
                    let mut m = values.clone();
                    if v == p.value {
                        m.remove(&p.name);
                    } else {
                        m.insert(p.name.clone(), v);
                    }
                    let commit = !r.dragged();
                    send(write_use_params(text, part, &m), commit);
                }
                *end |= r.drag_stopped();
                if values.contains_key(&p.name)
                    && crate::editor::icons::button(
                        ui,
                        "rotate-ccw",
                        ICON_BUTTON,
                        "Как в файле модели",
                        "",
                        true,
                    )
                    .clicked()
                {
                    let mut m = values.clone();
                    m.remove(&p.name);
                    send(write_use_params(text, part, &m), true);
                }
            });
        }
    });
}

/// Ручки копии модели в `Use`: пустые — поле `params` убирается.
pub(in crate::editor::ui) fn write_use_params(
    text: &str,
    part: &shape_edit::Part,
    values: &std::collections::BTreeMap<String, f32>,
) -> Result<String, ron_edit::EditError> {
    let open = part
        .open
        .ok_or_else(|| ron_edit::EditError("у ссылки нет скобок".into()))?;
    if values.is_empty() {
        let s = text.as_bytes();
        let f = ron_edit::fields(s, open).ok_or_else(|| ron_edit::EditError("поля".into()))?;
        let Some(k) = f.iter().position(|f| f.name == "params") else {
            return Ok(text.to_owned());
        };
        // Вместе с запятой перед полем: `Use(model: "…")`.
        return Ok(match k.checked_sub(1) {
            Some(prev) => format!("{}{}", &text[..f[prev].value.end], &text[f[k].value.end..]),
            None => ron_edit::remove_span(text, f[k].name_start, f[k].value.end),
        });
    }
    let list: Vec<String> = values
        .iter()
        .map(|(k, v)| {
            format!(
                "{}: {}",
                shape_edit::quoted(k),
                ron_edit::num(f64::from(*v))
            )
        })
        .collect();
    let value = format!("{{{}}}", list.join(", "));
    let s = text.as_bytes();
    let f = ron_edit::fields(s, open).ok_or_else(|| ron_edit::EditError("поля".into()))?;
    Ok(match f.iter().find(|f| f.name == "params") {
        Some(found) => format!(
            "{}{value}{}",
            &text[..found.value.start],
            &text[found.value.end..]
        ),
        None => {
            // После `model`: `Use(model: "…", params: {…})`.
            let m = f
                .iter()
                .find(|f| f.name == "model")
                .ok_or_else(|| ron_edit::EditError("у ссылки нет model".into()))?;
            format!(
                "{}, params: {value}{}",
                &text[..m.value.end],
                &text[m.value.end..]
            )
        }
    })
}

/// Шаг сетки: 1, 2 или 5 на степень десяти, не меньше `min` метров.
pub(in crate::editor::ui) fn grid_step(min: f64) -> f64 {
    let p = 10f64.powf(min.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|s| *s >= min)
        .unwrap_or(10.0 * p)
}

/// Окно контура: сетка в метрах, контур, точки (квадраты) и ручки изгибов (круги).
/// Точки тянут левой кнопкой (Ctrl — по сантиметру), двойной щелчок по линии ставит
/// новую точку, правый щелчок по точке — меню: убрать, изгиб или прямой отрезок.
/// `revolve` — контур выточки: ось вращения — линия X = 0, левее неё контура нет.
pub(in crate::editor::ui) fn contour_card(
    ui: &mut Ui,
    st: &mut ContourUi,
    path: &str,
    revolve: bool,
) -> Option<ContourEdit> {
    let Some(contours) = contour::parse(path) else {
        ui.label(
            RichText::new("Контур не разобрать: правьте его в блокноте")
                .color(BAD)
                .size(FONT_SMALL),
        );
        return None;
    };
    let width = ui.available_width();
    let (rect, resp) =
        ui.allocate_exact_size(vec2(width, width.min(320.0)), Sense::click_and_drag());
    let view = match &st.drag {
        Some(d) => ContourView { rect, ..d.view },
        None => {
            let (mut lo, mut hi) = contour::bounds(&contours)?;
            // Начало координат (и ось выточки) всегда в окне.
            for i in 0..2 {
                lo[i] = lo[i].min(0.0);
                hi[i] = hi[i].max(0.0);
            }
            ContourView::fit(rect, lo, hi)
        }
    };
    st.view = Some(view);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, RADIUS_S, BG);
    // Сетка.
    let step = grid_step(24.0 / view.k);
    let (lo, hi) = (
        view.to_model(rect.left_bottom()),
        view.to_model(rect.right_top()),
    );
    let grid = Stroke::new(1.0, BORDER);
    let mut x = (lo[0] / step).floor() * step;
    while x <= hi[0] {
        let sx = view.to_screen([x, 0.0]).x;
        painter.vline(sx, rect.y_range(), grid);
        x += step;
    }
    let mut y = (lo[1] / step).floor() * step;
    while y <= hi[1] {
        let sy = view.to_screen([0.0, y]).y;
        painter.hline(rect.x_range(), sy, grid);
        y += step;
    }
    let o = view.to_screen([0.0, 0.0]);
    painter.hline(
        rect.x_range(),
        o.y,
        Stroke::new(1.0, MUTED.gamma_multiply(0.6)),
    );
    if revolve {
        // Левее оси контура не бывает: там тень, ось — пунктир.
        let left = Rect::from_min_max(rect.min, pos2(o.x.max(rect.left()), rect.bottom()));
        painter.rect_filled(left, 0, BAD.gamma_multiply(0.06));
        painter.extend(egui::Shape::dashed_line(
            &[pos2(o.x, rect.top()), pos2(o.x, rect.bottom())],
            Stroke::new(1.5, ACCENT),
            6.0,
            4.0,
        ));
        painter.text(
            pos2(o.x + 4.0, rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            "ось вращения",
            egui::FontId::proportional(FONT_SMALL),
            ACCENT,
        );
    } else {
        painter.vline(
            o.x,
            rect.y_range(),
            Stroke::new(1.0, MUTED.gamma_multiply(0.6)),
        );
    }
    painter.text(
        rect.right_bottom() - vec2(4.0, 4.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("клетка {} см", ron_edit::num(step * 100.0)),
        egui::FontId::proportional(FONT_SMALL),
        MUTED,
    );
    // Контур и линии ручек.
    for c in &contours {
        for (ni, n) in c.nodes.iter().enumerate() {
            let Some(seg) = contour::segment(c, ni) else {
                continue;
            };
            let steps = if n.seg == contour::Seg::Line { 1 } else { 24 };
            let pts: Vec<Pos2> = contour::sample(seg, steps)
                .into_iter()
                .map(|p| view.to_screen(p))
                .collect();
            painter.add(egui::Shape::line(pts, Stroke::new(2.0, TEXT)));
            let prev = if ni > 0 {
                c.nodes[ni - 1].p
            } else {
                c.nodes[c.nodes.len() - 1].p
            };
            let thin = Stroke::new(1.0, MUTED);
            match n.seg {
                contour::Seg::Line => {}
                contour::Seg::Quad(q) => {
                    painter.line_segment([view.to_screen(prev), view.to_screen(q)], thin);
                    painter.line_segment([view.to_screen(q), view.to_screen(n.p)], thin);
                }
                contour::Seg::Cubic(a, b) => {
                    painter.line_segment([view.to_screen(prev), view.to_screen(a)], thin);
                    painter.line_segment([view.to_screen(b), view.to_screen(n.p)], thin);
                }
            }
        }
    }
    // Точки и ручки.
    let grips = contour::grips(&contours);
    let hover = resp.hover_pos().and_then(|h| {
        grips
            .iter()
            .map(|(g, p)| (*g, view.to_screen(*p).distance(h)))
            .filter(|(_, d)| *d < 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| g)
    });
    let active = st.drag.as_ref().map(|d| d.grip).or(hover);
    for (g, p) in &grips {
        let s = view.to_screen(*p);
        let lit = active == Some(*g);
        if g.kind == 0 {
            let c = if lit { Color32::WHITE } else { ACCENT };
            painter.rect_filled(Rect::from_center_size(s, vec2(8.0, 8.0)), 1, c);
        } else {
            let c = if lit { Color32::WHITE } else { SELECT };
            painter.circle_filled(s, 4.0, c);
        }
    }
    if hover.is_some() || st.drag.is_some() {
        ui.ctx().set_cursor_icon(if st.drag.is_some() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
    }
    let mut out = None;
    if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
        st.pressed = hover;
    }
    // Тянут точку или ручку.
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(g) = st.pressed.take()
        && let Some(start) = contour::grip_at(&contours, g)
    {
        st.drag = Some(ContourDrag {
            grip: g,
            contours: contours.clone(),
            start,
            view,
            moved: Vec2::ZERO,
        });
    }
    if let Some(d) = st.drag.as_mut() {
        if resp.dragged_by(egui::PointerButton::Primary) {
            d.moved += resp.drag_delta();
            let mut p = [
                d.start[0] + f64::from(d.moved.x) / d.view.k,
                d.start[1] - f64::from(d.moved.y) / d.view.k,
            ];
            if ui.input(|i| i.modifiers.command) {
                p = p.map(|v| (v * 100.0).round() / 100.0);
            }
            if revolve && d.grip.kind == 0 {
                p[0] = p[0].max(0.0);
            }
            let mut c = d.contours.clone();
            contour::set_grip(&mut c, d.grip, p);
            out = Some(ContourEdit::Path(contour::to_path(&c), false));
        } else {
            st.drag = None;
            out = Some(ContourEdit::End);
        }
    }
    // Двойной щелчок по линии — новая точка.
    if resp.double_clicked()
        && hover.is_none()
        && let Some(h) = resp.interact_pointer_pos()
        && let Some((ci, ni, t, dist)) = contour::nearest_segment(&contours, view.to_model(h))
        && dist * view.k < 10.0
    {
        let mut c = contours.clone();
        if contour::insert(&mut c, ci, ni, t).is_some() {
            out = Some(ContourEdit::Path(contour::to_path(&c), true));
        }
    }
    // Правый щелчок по точке — её меню.
    if menu::right_clicked(&resp) {
        st.menu = hover.filter(|g| g.kind == 0);
    }
    if st.menu.is_none() {
        menu::show(&resp, |_| {});
    }
    if let Some(g) = st.menu {
        let seg = contours
            .get(g.contour)
            .and_then(|c| c.nodes.get(g.node))
            .map(|n| n.seg);
        let has_seg = contours
            .get(g.contour)
            .and_then(|c| contour::segment(c, g.node))
            .is_some();
        let mut pick = None;
        menu::show(&resp, |m| {
            let curve = seg.is_some_and(|s| s != contour::Seg::Line);
            if has_seg {
                let (icon, name) = if curve {
                    ("minus", "Прямой отрезок к точке")
                } else {
                    ("spline", "Изгиб к точке")
                };
                if m.item(icon, name).clicked() {
                    pick = Some(if curve { 2 } else { 1 });
                }
            }
            if m.item("trash", "Убрать точку").danger().clicked() {
                pick = Some(0);
            }
        });
        if let Some(what) = pick {
            let mut c = contours.clone();
            let changed = match what {
                0 => contour::remove(&mut c, g.contour, g.node),
                1 => {
                    contour::make_curve(&mut c, g.contour, g.node);
                    true
                }
                _ => {
                    contour::make_line(&mut c, g.contour, g.node);
                    true
                }
            };
            if changed {
                out = Some(ContourEdit::Path(contour::to_path(&c), true));
            }
            st.menu = None;
        }
    }
    ui.label(
        RichText::new(
            "Тяните точки (Ctrl — по сантиметру); двойной щелчок по линии — новая точка; \
             правый щелчок по точке — убрать или изогнуть",
        )
        .color(MUTED)
        .size(FONT_SMALL),
    );
    out
}

/// Поворот детали `turn` (градусы, как в файле), повёрнутый ещё на `degrees` вокруг оси
/// `axis` её родителя.
pub(in crate::editor::ui) fn turned(turn: [f64; 3], axis: usize, degrees: f64) -> [f64; 3] {
    let old = reyvec_sdf::shape3d::rotation(turn.map(|v| v as f32));
    let mut e = glam::Vec3::ZERO;
    e[axis] = 1.0;
    let new = glam::Mat3::from_axis_angle(e, (degrees as f32).to_radians()) * old;
    // rotation() — Rz · Ry · Rx.
    let (z, y, x) = glam::Quat::from_mat3(&new).to_euler(glam::EulerRot::ZYX);
    let clean = |r: f32| {
        let d = (f64::from(r.to_degrees()) * 1000.0).round() / 1000.0;
        if d == 0.0 { 0.0 } else { d }
    };
    [clean(x), clean(y), clean(z)]
}

/// Расстояние от точки до отрезка, точки экрана.
pub(in crate::editor::ui) fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// Три числа в строку (x, y, z) с кнопками шага `step`. Возвращает новое значение (и
/// отпустили ли его) или конец перетаскивания.
pub(in crate::editor::ui) fn vec3_fields(
    ui: &mut Ui,
    v: [f64; 3],
    speed: f64,
    step: f64,
) -> Option<(Vec3Edit, bool)> {
    let marks = [BAD, GOOD, SELECT];
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_S;
        for i in 0..3 {
            match step_field(ui, v[i], speed, step, f64::NEG_INFINITY, Some(marks[i])) {
                Some(FieldEdit::Value(x, commit)) => {
                    let mut n = v;
                    n[i] = x;
                    out = Some((Some((n, commit)), false));
                }
                Some(FieldEdit::End) => out = out.or(Some((None, true))),
                None => {}
            }
        }
    });
    out
}

/// Путь новой детали: первая часть нового дерева, которой не было в старом (по порядку
/// обхода), иначе прежний путь.
pub(in crate::editor::ui) fn newest(
    old: &shape_edit::Part,
    new: &shape_edit::Part,
    fallback: &[usize],
) -> Vec<usize> {
    fn walk(p: &shape_edit::Part, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, usize)>) {
        out.push((path.clone(), p.children.len()));
        for (i, c) in p.children.iter().enumerate() {
            path.push(i);
            walk(c, path, out);
            path.pop();
        }
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    walk(old, &mut Vec::new(), &mut a);
    walk(new, &mut Vec::new(), &mut b);
    // Деталь легла последней в чей-то список: у этой части детей стало больше.
    for (path, n) in &b {
        let before = a.iter().find(|(p, _)| p == path).map(|x| x.1);
        if before.is_some_and(|m| *n > m) && *n > 0 {
            let mut p = path.clone();
            p.push(n - 1);
            return p;
        }
    }
    fallback.to_vec()
}

impl ContourView {
    pub(in crate::editor::ui) fn fit(rect: Rect, lo: [f64; 2], hi: [f64; 2]) -> Self {
        let size = [(hi[0] - lo[0]).max(0.05), (hi[1] - lo[1]).max(0.05)];
        let k = (f64::from(rect.width()) / size[0]).min(f64::from(rect.height()) / size[1]) * 0.8;
        Self {
            rect,
            center: [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5],
            k,
        }
    }

    pub(in crate::editor::ui) fn to_screen(self, p: [f64; 2]) -> Pos2 {
        let c = self.rect.center();
        pos2(
            c.x + ((p[0] - self.center[0]) * self.k) as f32,
            c.y - ((p[1] - self.center[1]) * self.k) as f32,
        )
    }

    pub(in crate::editor::ui) fn to_model(self, p: Pos2) -> [f64; 2] {
        let c = self.rect.center();
        [
            self.center[0] + f64::from(p.x - c.x) / self.k,
            self.center[1] - f64::from(p.y - c.y) / self.k,
        ]
    }
}

impl GizmoMode {
    pub(crate) const ALL: [GizmoMode; 3] = [GizmoMode::Move, GizmoMode::Turn, GizmoMode::Size];

    pub(in crate::editor::ui) fn hint(self) -> &'static str {
        match self {
            GizmoMode::Move => "Двигать деталь стрелками X, Y, Z (W). Ctrl — по сантиметру",
            GizmoMode::Turn => "Поворачивать деталь кольцами вокруг осей (E). Ctrl — по 15°",
            GizmoMode::Size => {
                "Менять размер (R): ручки на осях растягивают деталь по одной оси, квадрат \
                 — всю сразу. Ctrl — ровные шаги"
            }
        }
    }
}

/// Поставить предмет уровня `p` низом на то, что под ним (End, Ур.4). `None` — под ним
/// пусто.
pub(in crate::editor::ui) fn settle(
    text: &str,
    hidden: &[Vec<usize>],
    p: &[usize],
) -> Option<String> {
    let (lo, hi) = crate::editor::shapes::part_bounds(text, p)?;
    let mut hidden = hidden.to_vec();
    hidden.push(p.to_vec());
    let top = glam::Vec3::new((lo.x + hi.x) * 0.5, hi.y, (lo.z + hi.z) * 0.5);
    let floor = crate::editor::shapes::floor_below(text, &hidden, top, 1000.0)?;
    let root = shape_edit::parse(text).ok()?;
    let part = root.at(p)?;
    let mut at = shape_edit::read_vec3(text, part.moved, "at", [0.0; 3]);
    at[1] = ((at[1] + f64::from(floor - lo.y)) * 1000.0).round() / 1000.0;
    shape_edit::set_moved(text, part, "at", &shape_edit::triple(at)).ok()
}

impl GizmoDrag {
    /// С привязкой к поверхности (Ур.4) сдвинутые по X или Z предметы садятся на то, что под
    /// ними.
    pub(in crate::editor::ui) fn settle_all(&self, text: String, hidden: &[Vec<usize>]) -> String {
        if !self.surface || !matches!(self.handle, Handle::Move(_)) || self.path.len() != 1 {
            return text;
        }
        if self.axis.is_none() && self.handle == Handle::Move(1) {
            return text;
        }
        let mut text = text;
        for p in std::iter::once(&self.path).chain(self.others.iter().map(|(p, _)| p)) {
            if let Some(t) = settle(&text, hidden, p) {
                text = t;
            }
        }
        text
    }

    /// Ещё выбранные предметы уровня едут на столько же, на сколько уехал главный (Ур.2).
    pub(in crate::editor::ui) fn carry(&self, text: String) -> Result<String, ron_edit::EditError> {
        if self.others.is_empty() {
            return Ok(text);
        }
        let read_at = |t: &str, p: &[usize]| {
            let root = shape_edit::parse(t).ok()?;
            let part = root.at(p)?;
            Some(shape_edit::read_vec3(t, part.moved, "at", [0.0; 3]))
        };
        let Some(now) = read_at(&text, &self.path) else {
            return Ok(text);
        };
        let delta = [0, 1, 2].map(|i| now[i] - self.start.at[i]);
        let mut text = text;
        for (p, at) in &self.others {
            let Ok(root) = shape_edit::parse(&text) else {
                break;
            };
            let Some(part) = root.at(p) else { continue };
            let to = [0, 1, 2].map(|i| at[i] + delta[i]);
            text = shape_edit::set_moved(&text, part, "at", &shape_edit::triple(to))?;
        }
        Ok(text)
    }

    /// Текст модели после того, как ручку протянули на `moved` (`snap` — ровные шаги).
    pub(in crate::editor::ui) fn edit(
        &self,
        part: &shape_edit::Part,
        snap: bool,
    ) -> Result<String, ron_edit::EditError> {
        let s = self.start;
        let along = self.moved.dot(self.dir) / self.px_per_unit;
        let round = |v: f64, step: f64| if snap { (v / step).round() * step } else { v };
        match self.handle {
            Handle::Move(i) => {
                let mut at = s.at;
                match self.axis {
                    // Вдоль своей оси: шаг сетки — по длине сдвига.
                    Some(a) => {
                        let d = round(f64::from(along), self.grid);
                        for k in 0..3 {
                            at[k] = s.at[k] + a[k] * d;
                        }
                    }
                    None => at[i] = round(at[i] + f64::from(along), self.grid),
                }
                shape_edit::set_moved(&self.text, part, "at", &shape_edit::triple(at))
            }
            Handle::Turn(i) => {
                let a = self.pointer - self.origin;
                let b = a + self.moved;
                // Экран смотрит вниз по y: угол по часовой — минус.
                let delta = -(b.y.atan2(b.x) - a.y.atan2(a.x)) * self.dir.x;
                let delta = round(f64::from(delta).to_degrees(), self.angle);
                let turn = turned(s.turn, i, delta);
                shape_edit::set_moved(&self.text, part, "turn", &shape_edit::triple(turn))
            }
            Handle::Size(i) => {
                // Конец ручки идёт за курсором, деталь растягивается по оси в обе стороны.
                let mut f = [1.0; 3];
                f[i] = round(1.0 + f64::from(along), self.size).max(self.size.max(0.01));
                shape_edit::stretch(&self.text, part, f)
            }
            Handle::Scale => {
                let k = f64::from(self.moved.dot(self.dir) / 120.0).exp();
                let scale = round(s.scale * k, self.size).max(0.01);
                shape_edit::set_moved(&self.text, part, "scale", &ron_edit::num(scale))
            }
        }
    }
}

impl ShapeTree<'_> {
    pub(in crate::editor::ui) fn rows(
        &mut self,
        ui: &mut Ui,
        part: &shape_edit::Part,
        path: &mut Vec<usize>,
    ) {
        // Поиск (Ур.3): строка видна, если подходит она или что-то внутри неё; найденное
        // внутри свёрнутого показывается развёрнутым.
        let searching = !self.query.is_empty();
        if searching && !self.found(part) {
            return;
        }
        let title = self.title(part);
        let closed = !searching && self.closed.contains(path.as_slice());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_XS;
            ui.add_space(path.len() as f32 * 14.0);
            let (arrow, resp) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::click());
            if !part.children.is_empty() {
                paint_icon(
                    ui.painter(),
                    arrow.center(),
                    if closed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    if resp.hovered() { TEXT } else { MUTED },
                );
                if resp
                    .on_hover_text(if closed {
                        "Развернуть"
                    } else {
                        "Свернуть"
                    })
                    .clicked()
                {
                    self.out.toggle = Some(path.clone());
                }
            }
            let on = path.as_slice() == self.selected || self.more.iter().any(|m| m == path);
            let row = ui.selectable_label(on, title);
            if row.clicked() {
                self.out.pick = Some(path.clone());
            }
            if row.double_clicked() {
                self.out.pick = Some(path.clone());
                self.out.cmd = Some(PartCmd::Focus);
            }
            if menu::right_clicked(&row) {
                self.out.pick = Some(path.clone());
            }
            menu::show(&row, |m| self.menu(m, part, path));
            // Глаз и замок справа: видны всегда, включённые — ярче.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hidden = self.hidden.iter().any(|p| p == path);
                let locked = self.locked.contains(path.as_slice());
                let icon = |ui: &mut Ui, on: bool, can: bool| {
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(16.0, 18.0),
                        if can { Sense::click() } else { Sense::hover() },
                    );
                    let color = if !can {
                        Color32::TRANSPARENT
                    } else if resp.hovered() {
                        Color32::WHITE
                    } else if on {
                        ACCENT
                    } else {
                        MUTED.gamma_multiply(0.6)
                    };
                    (r, resp, color)
                };
                let (r, resp, color) = icon(ui, locked, true);
                paint_lock(ui.painter(), r.center(), locked, color);
                if resp
                    .on_hover_text(if locked {
                        "Закреплена: числа не правятся. Щёлкните, чтобы открепить"
                    } else {
                        "Закрепить: числа детали не будут правиться"
                    })
                    .clicked()
                {
                    self.out.lock = Some(path.clone());
                }
                let can_hide = part.removable;
                let (r, resp, color) = icon(ui, hidden, can_hide);
                paint_eye(ui.painter(), r.center(), !hidden, color);
                if can_hide
                    && resp
                        .on_hover_text(if hidden {
                            "Спрятана на подставке (в файле есть). Щёлкните, чтобы показать"
                        } else {
                            "Спрятать на подставке (в файле останется)"
                        })
                        .clicked()
                {
                    self.out.hide = Some((path.clone(), !hidden));
                }
            });
        });
        if closed {
            return;
        }
        for (i, c) in part.children.iter().enumerate() {
            path.push(i);
            self.rows(ui, c, path);
            path.pop();
        }
    }

    /// Название строки: что за деталь, имя предмета сцены, материал.
    fn title(&self, part: &shape_edit::Part) -> String {
        let mut title = shape_edit::label(&part.kind).to_owned();
        // Предмет сцены 3D (М.8) — по имени.
        if let Some(name) = part.name.as_deref().filter(|n| !n.is_empty()) {
            title = format!("{name} · {title}");
        }
        if let Some(o) = part.painted {
            let m = shape_edit::read_num(self.text, Some(o), "material", 0.0).round() as usize;
            if let Some(name) = self.materials.get(m) {
                title = format!("{title} · {name}");
            }
        }
        title
    }

    /// Подходит ли под поиск деталь или что-то внутри неё.
    fn found(&self, part: &shape_edit::Part) -> bool {
        self.title(part).to_lowercase().contains(&self.query)
            || part.children.iter().any(|c| self.found(c))
    }

    /// Меню детали по правой кнопке.
    pub(in crate::editor::ui) fn menu(
        &mut self,
        m: &mut Menu<'_>,
        part: &shape_edit::Part,
        path: &[usize],
    ) {
        let sibling = |d: isize| {
            let (&last, up) = path.split_last()?;
            let mut p = up.to_vec();
            p.push(last.checked_add_signed(d)?);
            self.root.at(&p).map(|s| s.removable)
        };
        let mut pick = None;
        if m.item("scan-search", "Показать крупно").key("F").clicked() {
            pick = Some(PartCmd::Focus);
        }
        m.separator();
        if m.item("copy", "Копировать")
            .key("Ctrl+C")
            .enabled(part.removable)
            .clicked()
        {
            pick = Some(PartCmd::Copy);
        }
        if m.item("scissors", "Вырезать")
            .key("Ctrl+X")
            .enabled(part.removable)
            .clicked()
        {
            pick = Some(PartCmd::Cut);
        }
        if m.item("clipboard-paste", "Вставить после")
            .key("Ctrl+V")
            .enabled(self.can_paste)
            .clicked()
        {
            pick = Some(PartCmd::Paste);
        }
        if m.item("copy-plus", "Повторить рядом")
            .key("Ctrl+D")
            .enabled(part.removable)
            .clicked()
        {
            pick = Some(PartCmd::Duplicate);
        }
        let up = part.removable && sibling(-1) == Some(true);
        let down = part.removable && sibling(1) == Some(true);
        if m.item("arrow-up", "Выше в списке").enabled(up).clicked() {
            pick = Some(PartCmd::Up);
        }
        if m.item("arrow-down", "Ниже в списке")
            .enabled(down)
            .clicked()
        {
            pick = Some(PartCmd::Down);
        }
        // Предмет сцены 3D (М.8) — запись списка предметов, а не форма: его не обернуть.
        let object = shape_edit::is_scene(self.root) && path.len() <= 1;
        if !object {
            let step = crate::editor::shapes::part_bounds(self.text, path)
                .map_or(0.3, |(lo, hi)| f64::from((hi.x - lo.x) * 1.25).max(0.05));
            let step = (step * 100.0).round() / 100.0;
            m.sub("package", "Обернуть", |m| {
                if m.item("combine", "В объединение").clicked() {
                    pick = Some(PartCmd::Wrap(shape_edit::Wrap::Union));
                }
                if m.item("mirror-rectangular", "В зеркало (две половины)")
                    .clicked()
                {
                    pick = Some(PartCmd::Wrap(shape_edit::Wrap::Mirror));
                }
                if m.item("columns-3", "В повтор (ряд копий)").clicked() {
                    pick = Some(PartCmd::Wrap(shape_edit::Wrap::Repeat(step)));
                }
            });
        }
        if m.item("package-open", "Снять обёртку")
            .enabled(!object && shape_edit::can_unwrap(part))
            .clicked()
        {
            pick = Some(PartCmd::Unwrap);
        }
        if m.item("ungroup", "Разделить повтор")
            .enabled(!object && shape_edit::can_split(part))
            .clicked()
        {
            pick = Some(PartCmd::Split);
        }
        // Несколько предметов уровня (Ур.6): выровнять и расставить.
        if object && !self.more.is_empty() {
            m.sub(
                "align-center-vertical",
                "Выровнять выбранные",
                |m| {
                    for (a, axis, lo, hi) in [
                        (0, "X", "левый край", "правый край"),
                        (1, "Y", "низ", "верх"),
                        (2, "Z", "дальний край", "ближний край"),
                    ] {
                        if m.item("align-start-vertical", format!("{axis}: {lo}"))
                            .clicked()
                        {
                            pick = Some(PartCmd::Align(Align3::Min(a)));
                        }
                        if m.item("align-center-vertical", format!("{axis}: середина"))
                            .clicked()
                        {
                            pick = Some(PartCmd::Align(Align3::Mid(a)));
                        }
                        if m.item("align-end-vertical", format!("{axis}: {hi}"))
                            .clicked()
                        {
                            pick = Some(PartCmd::Align(Align3::Max(a)));
                        }
                        if a != 1 {
                            m.separator();
                        }
                    }
                    m.separator();
                    if m.item("align-horizontal-space-between", "Ровные промежутки по X")
                        .clicked()
                    {
                        pick = Some(PartCmd::Align(Align3::Spread(0)));
                    }
                    if m.item("align-vertical-space-between", "Ровные промежутки по Z")
                        .clicked()
                    {
                        pick = Some(PartCmd::Align(Align3::Spread(2)));
                    }
                },
            );
        }
        m.separator();
        let hidden = self.hidden.iter().any(|h| h.as_slice() == path);
        if m.item(
            if hidden { "eye" } else { "eye-off" },
            if hidden {
                "Показать в редакторе"
            } else {
                "Скрыть в редакторе"
            },
        )
        .key("H")
        .enabled(part.removable)
        .clicked()
        {
            self.out.hide = Some((path.to_vec(), !hidden));
        }
        let locked = self.locked.contains(path);
        if m.item(
            if locked { "lock-open" } else { "lock" },
            if locked {
                "Открепить"
            } else {
                "Закрепить"
            },
        )
        .clicked()
        {
            self.out.lock = Some(path.to_vec());
        }
        m.separator();
        if m.item("trash", "Удалить")
            .key("Delete")
            .enabled(part.removable)
            .danger()
            .clicked()
        {
            pick = Some(PartCmd::Remove);
        }
        if let Some(cmd) = pick {
            self.out.pick = Some(path.to_vec());
            self.out.cmd = Some(cmd);
        }
    }
}
