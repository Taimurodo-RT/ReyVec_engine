//! Уровень «Мира» (К.2д): дерево сцены, свойства предмета, окно сцены с полосой
//! инструментов. Перенесено из `ui.rs` без изменений.

use super::super::*;

impl EditorUi {
    /// Камера на выбранный предмет (или на всю сцену, если ничего не выбрано).
    pub(in crate::editor::ui) fn focus_selected(&mut self, info: &Info) {
        let (Some(file), Some(view), Some(rect)) = (info.scene, info.view, self.viewport) else {
            return;
        };
        let placed = geom::place_all(file);
        let bounds = match &self.selected {
            Some(path) => geom::find(&placed, path).map(|p| p.all),
            None => placed
                .iter()
                .filter(|p| p.path.len() == 1)
                .map(|p| p.all)
                .reduce(geom::Bounds::union),
        };
        if let Some(b) = bounds {
            let (center, zoom) = view.focus(&b, rect);
            self.actions.push(Action::SetCamera { center, zoom });
        }
    }

    pub(in crate::editor::ui) fn hierarchy(&mut self, ui: &mut Ui, info: &Info) {
        let Some(file) = info.scene else {
            ui.label(
                RichText::new(info.scene_name.to_uppercase())
                    .small()
                    .color(MUTED),
            );
            ui.label(RichText::new("Сцена не прочитана").color(BAD));
            return;
        };
        let editing = info.play == PlayState::Edit;
        Frame::NONE
            .fill(BG)
            .corner_radius(RADIUS_S)
            .inner_margin(PAD_FIELD)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    paint_search(ui);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Поиск")
                            .frame(Frame::NONE)
                            .desired_width(ui.available_width() - 24.0),
                    );
                    if !self.search.is_empty()
                        && ui
                            .small_button("×")
                            .on_hover_text("Сбросить поиск")
                            .clicked()
                    {
                        self.search.clear();
                    }
                });
            });
        ui.add_space(GAP_S);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(info.scene_name.to_uppercase())
                    .small()
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if editing {
                    self.catalog_menu(ui, info);
                }
                ui.label(
                    RichText::new(format!("предметов: {}", outline::count(file)))
                        .small()
                        .color(MUTED),
                );
            });
        });
        ui.spacing_mut().item_spacing.y = 1.0;
        let query = self.search.trim().to_owned();
        let rows = if query.is_empty() {
            outline::rows(file, &self.open)
        } else {
            outline::rows_matching(file, &query)
        };
        if rows.is_empty() && !query.is_empty() {
            ui.label(RichText::new("Ничего не нашлось").color(MUTED));
        }
        let pointer = ui.ctx().pointer_interact_pos();
        let mut drop: Option<(Rect, Drop)> = None;
        for row in &rows {
            let selected =
                self.selected.as_ref() == Some(&row.path) || self.more.contains(&row.path);
            let hidden = covered(&row.path, info.hidden);
            let sense = if editing {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), sense);
            // Имя строки для чтения с экрана (и для теста Л.8, который щёлкает по именам).
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &row.name)
            });
            let painter = ui.painter().clone();
            if selected {
                painter.rect(
                    rect,
                    RADIUS_S,
                    SELECT_BG,
                    Stroke::new(LINE, SELECT),
                    egui::StrokeKind::Inside,
                );
            } else if response.hovered() {
                painter.rect_filled(rect, RADIUS_S, HOVER);
            }
            let indent = rect.left() + GAP_M + row.depth as f32 * INDENT;
            let arrow = Rect::from_min_size(pos2(indent, rect.top()), vec2(14.0, rect.height()));
            if row.has_children {
                let open = !query.is_empty() || self.open.contains(&row.path);
                let icon = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                paint_icon(&painter, arrow.center(), icon, MUTED);
            }
            let dot =
                Rect::from_center_size(pos2(arrow.right() + 8.0, rect.center().y), vec2(8.0, 8.0));
            let round = if row.kind == Kind::Light { 4 } else { 2 };
            let dot_color = if hidden {
                row.kind.color().gamma_multiply(0.35)
            } else {
                row.kind.color()
            };
            painter.rect_filled(dot, round, dot_color);
            // Глаз и замок справа: видны под мышью или когда включены.
            let eye = Rect::from_center_size(
                pos2(rect.right() - 14.0, rect.center().y),
                vec2(20.0, 20.0),
            );
            let lock = eye.translate(vec2(-22.0, 0.0));
            let text_x = dot.right() + 8.0;
            let renaming = matches!(&self.renaming, Some((p, _)) if *p == row.path);
            if renaming {
                let r = Rect::from_min_max(
                    pos2(text_x - 4.0, rect.top() + 2.0),
                    pos2(lock.left() - 4.0, rect.bottom() - 2.0),
                );
                if let Some((_, text)) = self.renaming.as_mut() {
                    let edit = ui.put(
                        r,
                        egui::TextEdit::singleline(text)
                            .font(FontId::proportional(FONT_BODY))
                            .margin(Margin::symmetric(4, 1)),
                    );
                    if !edit.lost_focus() {
                        edit.request_focus();
                    }
                    if edit.lost_focus() {
                        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        if let Some((path, text)) = self.renaming.take()
                            && !esc
                            && outline::node_at(file, &path).is_some_and(|n| n.name != text)
                        {
                            self.actions.push(Action::Edit {
                                edit: Edit {
                                    path,
                                    change: Change::Name(text),
                                },
                                commit: true,
                            });
                        }
                    }
                }
            } else {
                let color = if hidden {
                    MUTED
                } else if selected {
                    Color32::WHITE
                } else {
                    TEXT_DIM
                };
                painter.text(
                    pos2(text_x, rect.center().y),
                    Align2::LEFT_CENTER,
                    &row.name,
                    FontId::proportional(FONT_BODY),
                    color,
                );
            }
            let own_hidden = info.hidden.contains(&row.path);
            let own_locked = self.locked.contains(&row.path);
            let hover_eye = response.hovered() && pointer.is_some_and(|p| eye.contains(p));
            let hover_lock = response.hovered() && pointer.is_some_and(|p| lock.contains(p));
            if editing && (response.hovered() || own_hidden || own_locked) {
                let c = |on: bool, hot: bool| {
                    if hot {
                        Color32::WHITE
                    } else if on {
                        ACCENT
                    } else {
                        MUTED
                    }
                };
                paint_eye(
                    &painter,
                    eye.center(),
                    !own_hidden,
                    c(own_hidden, hover_eye),
                );
                paint_lock(
                    &painter,
                    lock.center(),
                    own_locked,
                    c(own_locked, hover_lock),
                );
            }
            if response.clicked() {
                let p = response.interact_pointer_pos();
                let on = |r: Rect| p.is_some_and(|p| r.contains(p));
                if editing && on(eye) {
                    self.actions.push(Action::ToggleHidden(row.path.clone()));
                } else if editing && on(lock) {
                    if !self.locked.remove(&row.path) {
                        self.locked.insert(row.path.clone());
                    }
                } else if row.has_children && on(arrow.expand2(vec2(4.0, 0.0))) {
                    if !self.open.remove(&row.path) {
                        self.open.insert(row.path.clone());
                    }
                } else if ui.input(|i| i.modifiers.command) {
                    self.toggle_select(row.path.clone());
                } else {
                    self.select(Some(row.path.clone()));
                }
            }
            if response.double_clicked() && row.has_children && !self.open.remove(&row.path) {
                self.open.insert(row.path.clone());
            }
            if response.drag_started() && !renaming {
                self.dragging = Some(row.path.clone());
            }
            if let (Some(from), Some(p)) = (&self.dragging, pointer)
                && rect.contains(p)
                && !row.path.starts_with(from)
            {
                let y = (p.y - rect.top()) / rect.height();
                let open_parent = row.has_children && self.open.contains(&row.path);
                let d = if y < 0.25 {
                    Drop::Before
                } else if y > 0.75 && !open_parent {
                    Drop::After
                } else {
                    Drop::Into
                };
                drop = Some((rect, d));
                self.drop_target = Some((row.path.clone(), d));
            }
            if editing {
                let path = row.path.clone();
                response.context_menu(|ui| {
                    self.selected = Some(path.clone());
                    self.node_menu(ui, &path, file, info);
                });
            }
        }
        if self.dragging.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            match drop {
                Some((r, d)) => {
                    let p = ui.painter();
                    let s = Stroke::new(LINE_FOCUS, ACCENT);
                    match d {
                        Drop::Before => {
                            p.hline(r.x_range(), r.top(), s);
                        }
                        Drop::After => {
                            p.hline(r.x_range(), r.bottom(), s);
                        }
                        Drop::Into => {
                            p.rect_stroke(r, RADIUS_S, s, egui::StrokeKind::Inside);
                        }
                    }
                }
                None => self.drop_target = None,
            }
            if !ui.input(|i| i.pointer.any_down()) {
                if let (Some(from), Some((to, d))) = (self.dragging.take(), self.drop_target.take())
                    && let Some((parent, index)) = drop_place(&to, d)
                {
                    self.actions.push(Action::Move {
                        from,
                        parent,
                        index,
                    });
                }
                self.dragging = None;
            }
        }
    }

    /// Кнопка «+»: новый предмет из каталога там, куда смотрит камера, за выбранным.
    pub(in crate::editor::ui) fn catalog_menu(&mut self, ui: &mut Ui, info: &Info) {
        let at = match (info.view, self.viewport) {
            (Some(v), Some(r)) => v.to_scene(r.center()),
            (Some(v), None) => v.center,
            _ => [0.0, 0.0],
        };
        let at = at.map(|c| (c * 1000.0).round() / 1000.0);
        ui.menu_button(RichText::new("+").strong().color(ACCENT), |ui| {
            ui.set_min_width(260.0);
            ui.label(RichText::new("Новый предмет").small().color(MUTED));
            for (name, hint, template) in parts::CATALOG {
                if ui.button(*name).on_hover_text(*hint).clicked() {
                    self.actions.push(Action::Paste {
                        after: top_of(self.selected.as_deref()),
                        text: Some(parts::catalog_item(template, at)),
                    });
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Добавить предмет");
    }

    /// Пункты меню предмета (правая кнопка в иерархии или в сцене).
    pub(in crate::editor::ui) fn node_menu(
        &mut self,
        ui: &mut Ui,
        path: &[usize],
        file: &SceneFile,
        info: &Info,
    ) {
        ui.set_min_width(230.0);
        let item = |ui: &mut Ui, text: &str, keys: &str| {
            ui.add(egui::Button::new(text).shortcut_text(keys))
                .clicked()
        };
        let p = path.to_vec();
        if item(ui, "Переименовать", "F2") {
            if let Some(n) = outline::node_at(file, path) {
                self.renaming = Some((p.clone(), n.name.clone()));
            }
            ui.close();
        }
        if item(ui, "Дублировать", "Ctrl+D") {
            self.actions.push(Action::Duplicate(p.clone()));
            ui.close();
        }
        if ui
            .button("Сохранить как заготовку")
            .on_hover_text("Файл в assets/prefabs: его можно перетащить из Ассетов в любую сцену")
            .clicked()
        {
            self.actions.push(Action::SavePrefab(p.clone()));
            ui.close();
        }
        ui.separator();
        if item(ui, "Копировать", "Ctrl+C") {
            self.actions.push(Action::Copy {
                path: p.clone(),
                cut: false,
            });
            ui.close();
        }
        if item(ui, "Вырезать", "Ctrl+X") {
            self.actions.push(Action::Copy {
                path: p.clone(),
                cut: true,
            });
            ui.close();
        }
        let paste = egui::Button::new("Вставить после").shortcut_text("Ctrl+V");
        if ui.add_enabled(info.can_paste, paste).clicked() {
            self.actions.push(Action::Paste {
                after: Some(p.clone()),
                text: None,
            });
            ui.close();
        }
        ui.separator();
        if item(ui, "Показать в сцене", "F") {
            self.selected = Some(p.clone());
            self.focus_selected(info);
            ui.close();
        }
        let hidden = info.hidden.contains(path);
        let text = if hidden {
            "Показать в редакторе"
        } else {
            "Скрыть в редакторе"
        };
        if item(ui, text, "") {
            self.actions.push(Action::ToggleHidden(p.clone()));
            ui.close();
        }
        let locked = self.locked.contains(path);
        if item(
            ui,
            if locked {
                "Открепить"
            } else {
                "Закрепить"
            },
            "",
        ) {
            if !self.locked.remove(path) {
                self.locked.insert(p.clone());
            }
            ui.close();
        }
        ui.separator();
        let many = !self.more.is_empty();
        if ui
            .add_enabled(
                many,
                egui::Button::new("Сгруппировать выбранные").shortcut_text("Ctrl+G"),
            )
            .on_disabled_hover_text(
                "Выберите несколько: Ctrl+щелчок в иерархии или Shift+щелчок в сцене",
            )
            .clicked()
        {
            self.actions
                .push(Action::Group(arrange::roots(&self.selection())));
            ui.close();
        }
        let has_children = outline::node_at(file, path).is_some_and(|n| !n.children.is_empty());
        if ui
            .add_enabled(
                has_children,
                egui::Button::new("Разгруппировать").shortcut_text("Ctrl+Shift+G"),
            )
            .clicked()
        {
            self.actions.push(Action::Ungroup(p.clone()));
            ui.close();
        }
        ui.separator();
        if item(ui, "Удалить", "Delete") {
            self.actions.push(Action::Delete(p));
            ui.close();
        }
    }

    pub(in crate::editor::ui) fn inspector(&mut self, ui: &mut Ui, info: &Info) {
        let Some(file) = info.scene else {
            ui.label(RichText::new("Сцена не прочитана").color(BAD));
            if let Some(e) = info.error {
                ui.label(RichText::new(e).color(TEXT_DIM));
            }
            return;
        };
        let editing = info.play == PlayState::Edit;
        if self
            .pinned
            .as_ref()
            .is_some_and(|p| outline::node_at(file, p).is_none())
        {
            self.pinned = None;
        }
        let shown = self.pinned.clone().or_else(|| self.selected.clone());
        let node = shown
            .as_ref()
            .and_then(|p| outline::node_at(file, p).map(|n| (p, n)));
        if let Some((path, _)) = node {
            // Замок: инспектор остаётся на этом предмете, даже если выбрать другой.
            ui.horizontal(|ui| {
                let pinned = self.pinned.is_some();
                let note = if pinned {
                    "Инспектор закреплён"
                } else if !self.more.is_empty() {
                    "Выбрано несколько: здесь главный"
                } else {
                    ""
                };
                ui.label(RichText::new(note).small().color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
                    let color = if resp.hovered() {
                        Color32::WHITE
                    } else if pinned {
                        ACCENT
                    } else {
                        MUTED
                    };
                    paint_lock(ui.painter(), r.center(), pinned, color);
                    let hint = if pinned {
                        "Открепить инспектор: снова показывать выбранный"
                    } else {
                        "Закрепить инспектор на этом предмете"
                    };
                    if resp.on_hover_text(hint).clicked() {
                        self.pinned = if pinned { None } else { Some(path.clone()) };
                    }
                });
            });
        }
        match node {
            Some((path, node)) => node_inspector(
                ui,
                path,
                node,
                editing,
                (WORKSPACES[self.workspace].name == LOGIC_WORKSPACE).then_some(file),
                &mut self.name_edit,
                &mut self.actions,
            ),
            None => parts::scene_settings(ui, file, info.scene_name, editing, &mut self.actions),
        }
        if !editing {
            ui.add_space(GAP_L);
            ui.label(
                RichText::new("Во время игры свойства не меняются: «Стоп» вернёт к правке.")
                    .small()
                    .color(MUTED),
            );
        }
    }

    /// Плашка над сценой: файл уровня поменяли в другом месте, а здесь есть правки.
    pub(in crate::editor::ui) fn level_conflict_banner(
        &mut self,
        ctx: &egui::Context,
        rect: Rect,
        name: &str,
    ) {
        let width = (rect.width() - 2.0 * GAP_M).max(200.0);
        let text = format!(
            "Уровень «{name}» поменяли в другом месте (другая вкладка или программа), \
             а здесь есть несохранённые правки. Пока не выберешь, Ctrl+S его не запишет."
        );
        let choice = egui::Area::new(egui::Id::unique("level-disk-conflict"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min + vec2(GAP_M, GAP_M))
            .show(ctx, |ui| {
                ui.set_max_width(width);
                crate::editor::disk_watch::conflict_banner(ui, &text)
            })
            .inner;
        if let Some(take) = choice {
            self.actions.push(Action::LevelConflict(take));
        }
    }

    pub(in crate::editor::ui) fn scene_view(&mut self, ui: &mut Ui, info: &Info) {
        // «Интерфейс» показывает экран игры, даже когда открыт 3D-уровень или модель:
        // иначе в окне был уровень, а панели писали «Проект не открыт».
        let project = self.explorer.project().map(Path::to_path_buf);
        for name in TOOLS {
            if let Some(tool) = self.tool_mut(name) {
                tool.warm(project.as_deref());
            }
        }
        let name = WORKSPACES[self.workspace].name;
        if let Some(tool) = self.tool_mut(name).filter(|t| t.panels()) {
            tool.sync(project.as_deref());
            let requests = tool.draw(ui);
            self.viewport = tool.viewport();
            self.viewport_hovered = false;
            self.handle_requests(requests);
            return;
        }
        if let Some(shape) = &info.shape {
            return self.shape_view(ui, shape);
        }
        let full = ui.max_rect();
        let editing = info.play == PlayState::Edit;
        let bar = Rect::from_min_size(full.min, vec2(full.width(), TOOLBAR_HEIGHT));
        let rect = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        self.viewport = Some(rect);

        // Полоса инструментов над сценой, как в Unreal 5.
        ui.painter().rect_filled(bar, 0, PANEL);
        ui.painter()
            .hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(LINE, BORDER));
        let mut focus = false;
        let vp = &mut self.vp;
        let actions = &mut self.actions;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(GAP_L, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                vp.toolbar(ui, editing);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP_M;
                    if let Some(v) = info.view {
                        ui.label(
                            RichText::new(format!("{:.0}%", v.zoom * 100.0))
                                .monospace()
                                .size(FONT_SMALL)
                                .color(MUTED),
                        )
                        .on_hover_text("Приближение камеры: колесо мыши над сценой");
                    }
                    let ov = &mut self.ov;
                    let flat = |t: &str| {
                        egui::Button::new(RichText::new(t).size(FONT_CHIP).color(TEXT_DIM))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                    };
                    if editing {
                        if ui
                            .add_enabled(info.scene.is_some(), flat("Фокус"))
                            .on_hover_text("Камера на выбранный предмет или на всю сцену (F)")
                            .clicked()
                        {
                            focus = true;
                        }
                        ui.menu_button(RichText::new("Камера").size(FONT_CHIP), |ui| {
                            camera_menu(ui, ov, info, actions);
                        });
                    } else {
                        play_controls(ui, info, actions);
                    }
                    ui.menu_button(RichText::new("Метки").size(FONT_CHIP), |ui| {
                        for (name, on) in ov.show.items() {
                            ui.checkbox(on, name);
                        }
                    })
                    .response
                    .on_hover_text("Что показывать поверх сцены");
                    let mode = RichText::new(format!("Вид: {}", ov.mode.label())).size(FONT_CHIP);
                    ui.menu_button(mode, |ui| {
                        for m in ViewMode::ALL {
                            if ui
                                .selectable_label(ov.mode == m, m.label())
                                .on_hover_text(m.hint())
                                .clicked()
                            {
                                ov.mode = m;
                                ui.close();
                            }
                        }
                        ui.separator();
                        ui.label(
                            RichText::new(
                                "Режимы «без света», «только свет» и «поле расстояний SDF» \
                                 появятся вместе с отладочными проходами движка.",
                            )
                            .small()
                            .color(MUTED),
                        );
                    });
                });
            },
        );
        if focus {
            self.focus_selected(info);
        }

        let response = ui.interact(
            rect,
            ui.scope_id().with("scene-view"),
            Sense::click_and_drag(),
        );
        self.viewport_hovered = response.hovered() || response.dragged();
        let painter = ui.painter_at(rect);
        // Рисунок тащат из Ассетов: рамка вокруг сцены, отпустили — новый предмет.
        // Модель формы — не для сцены 2D: её бросают в сцену 3D (М.8б).
        let not_shape = |f: &AssetFile| {
            !f.0.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(crate::editor::shapes::is_shape)
        };
        if editing
            && response
                .dnd_hover_payload::<AssetFile>()
                .is_some_and(|f| not_shape(&f))
        {
            painter.rect_stroke(
                rect.shrink(1.0),
                0,
                Stroke::new(LINE_FOCUS, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if editing
            && let Some(f) = response.dnd_release_payload::<AssetFile>()
            && not_shape(&f)
            && let (Some(view), Some(m)) = (info.view, response.hover_pos())
        {
            let at = view.to_scene(m).map(|c| (c * 1000.0).round() / 1000.0);
            self.actions.push(Action::DropAsset {
                file: f.0.clone(),
                at,
                after: top_of(self.selected.as_deref()),
            });
        }
        let mut busy = false;
        if let (Some(file), Some(view)) = (info.scene, info.view) {
            let all = geom::place_all(file);
            self.ov.draw(&overlay::Ctx {
                painter: &painter,
                view,
                rect,
                file,
                placed: &all,
                hidden: info.hidden,
            });
            // Во время игры (Л.7): живые провода, состояния деталей, формы физики — их
            // считает движок; тогда стрелки файла не рисуются.
            if let Some(d) = info.debug {
                let ppp = ui.ctx().pixels_per_point();
                let px = |v: f32| (v * ppp).round().max(0.0) as u32;
                let at = [
                    px(rect.left()),
                    px(rect.top()),
                    px(rect.width()),
                    px(rect.height()),
                ];
                reyvec_app::for_editor::draw_debug_view(ui.ctx(), d, Some(at));
            }
            // Провода (Л.3): в «Логике» все, в остальных — только выбранного предмета.
            let logic = WORKSPACES[self.workspace].name == LOGIC_WORKSPACE;
            if info.debug.is_none() && (logic || self.selected.is_some()) {
                let only = if logic {
                    None
                } else {
                    self.selected.as_deref()
                };
                crate::editor::logic_ui::wires::draw(
                    &painter,
                    view,
                    rect,
                    file,
                    &all,
                    info.hidden,
                    only,
                );
            }
            if self.ov.show.stats {
                let on_screen = all
                    .iter()
                    .filter(|p| {
                        let r = Rect::from_two_pos(view.to_ui(p.own.min), view.to_ui(p.own.max));
                        r.intersects(rect)
                    })
                    .count();
                let selected = self
                    .selected
                    .as_ref()
                    .and_then(|p| outline::node_at(file, p))
                    .map_or_else(|| "—".to_owned(), outline::display_name);
                overlay::stats(
                    &painter,
                    rect,
                    &[
                        format!("{:.0} к/с · кадр {:.1} мс", info.fps, info.frame_ms),
                        format!("предметов {} · на экране {on_screen}", all.len()),
                        format!("выбран: {selected}"),
                        format!(
                            "камера ({:.2}, {:.2}) · {:.0}%",
                            view.center[0],
                            view.center[1],
                            view.zoom * 100.0
                        ),
                    ],
                );
            }
        }
        if editing && let (Some(file), Some(view)) = (info.scene, info.view) {
            let all = geom::place_all(file);
            // Скрытые и закреплённые мышью в сцене не выбираются.
            let placed: Vec<geom::Placed> = all
                .iter()
                .filter(|p| !covered(&p.path, info.hidden) && !covered(&p.path, &self.locked))
                .cloned()
                .collect();
            self.vp.grid(&painter, &view, rect);
            let pointer = response.hover_pos();
            // Предмет под мышью подсвечивается тонкой рамкой.
            if self.vp.drag.is_none()
                && let Some(m) = pointer
                && let Some(path) = geom::pick(&placed, view.to_scene(m), false)
                && Some(&path) != self.selected.as_ref()
                && let Some(p) = geom::find(&placed, &path)
            {
                let r = Rect::from_two_pos(view.to_ui(p.all.min), view.to_ui(p.all.max));
                painter.rect_stroke(
                    r,
                    0,
                    Stroke::new(LINE, SELECT.gamma_multiply(0.5)),
                    egui::StrokeKind::Middle,
                );
            }
            let sel = self
                .selected
                .as_ref()
                .and_then(|path| Some((geom::find(&all, path)?, outline::node_at(file, path)?)));
            if let Some((p, node)) = sel {
                self.vp.selection(&painter, &view, p);
                viewport::label(&painter, &view, p, file);
                let locked = covered(&p.path, &self.locked) || covered(&p.path, info.hidden);
                busy = !locked
                    && ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            ui.set_clip_rect(rect);
                            self.vp.gizmo(ui, &view, p, node, &mut self.actions)
                        })
                        .inner;
            } else if self.vp.drag.take().is_some() {
                // Предмет пропал, пока его тянули.
                self.actions.push(Action::CancelEdit);
            }
            // Остальные выбранные — рамкой; над сценой полоса выравнивания.
            for p in self.more.iter().filter_map(|path| geom::find(&all, path)) {
                self.vp.selection(&painter, &view, p);
            }
            if !self.more.is_empty() {
                let pick = egui::Area::new(ui.scope_id().with("align-bar"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos2(rect.center().x, rect.top() + GAP_M))
                    .pivot(Align2::CENTER_TOP)
                    .show(ui.ctx(), |ui| arrange::bar(ui, self.more.len() + 1))
                    .inner;
                let chosen = arrange::roots(&self.selection());
                match pick {
                    Some(arrange::BarPick::Align(how)) => {
                        let items: Vec<arrange::Item> = chosen
                            .iter()
                            .filter_map(|path| {
                                let p = geom::find(&all, path)?;
                                let n = outline::node_at(file, path)?;
                                Some(arrange::Item {
                                    path: path.clone(),
                                    bounds: p.all,
                                    parent: p.parent,
                                    at: [n.at.0, n.at.1],
                                })
                            })
                            .collect();
                        let moves = arrange::arrange(&items, how);
                        if !moves.is_empty() {
                            self.actions.push(Action::MoveMany(moves));
                        }
                    }
                    Some(arrange::BarPick::Group) => self.actions.push(Action::Group(chosen)),
                    None => {}
                }
            }
            // Линейка: тянут мышью — длина и угол; остаётся, пока выбрана линейка.
            if self.vp.tool == viewport::Tool::Measure {
                busy = true;
                if let Some(m) = response.interact_pointer_pos() {
                    let at = view.to_scene(m);
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(m);
                        self.ruler = Some((view.to_scene(from), at));
                    } else if response.dragged_by(egui::PointerButton::Primary)
                        && let Some((_, end)) = self.ruler.as_mut()
                    {
                        *end = at;
                    }
                }
                if let Some((a, b)) = self.ruler {
                    arrange::draw_ruler(&painter, &view, a, b);
                }
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
            if !busy
                && let Some(m) = response.interact_pointer_pos()
                && (response.clicked() || response.double_clicked())
            {
                let deep = response.double_clicked();
                let picked = geom::pick(&placed, view.to_scene(m), deep);
                if ui.input(|i| i.modifiers.shift) {
                    if let Some(p) = picked {
                        self.toggle_select(p);
                    }
                } else {
                    // Родители выбранного раскрываются в иерархии.
                    self.select(picked);
                }
            }
            // Правая кнопка без перетаскивания: выбрать предмет под мышью и показать меню.
            if response.secondary_clicked()
                && let Some(m) = response.interact_pointer_pos()
                && let Some(path) = geom::pick(&placed, view.to_scene(m), false)
            {
                self.selected = Some(path);
            }
            if let Some(path) = self.selected.clone() {
                response.context_menu(|ui| self.node_menu(ui, &path, file, info));
            }
        }
        if (editing || info.ejected) && !busy && self.vp.drag.is_none() {
            let pan = response.dragged_by(egui::PointerButton::Primary)
                || response.dragged_by(egui::PointerButton::Middle)
                || response.dragged_by(egui::PointerButton::Secondary);
            let d = response.drag_delta();
            if pan && d != Vec2::ZERO {
                self.actions.push(Action::Pan(d));
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
        }
        if self.ov.show.map
            && (editing || info.ejected)
            && let (Some(file), Some(view)) = (info.scene, info.view)
        {
            let all = geom::place_all(file);
            if let Some(center) = overlay::minimap(ui, rect, view, &all, self.selected.as_deref()) {
                // Середина окна сцены — не середина всего окна (панели по бокам).
                let mid = view.to_scene(rect.center());
                self.actions.push(Action::SetCamera {
                    center: [
                        center[0] + view.center[0] - mid[0],
                        center[1] + view.center[1] - mid[1],
                    ],
                    zoom: view.zoom,
                });
            }
        }
        if info.play == PlayState::Playing {
            // Рамка цвета акцента: сразу видно, что идёт игра, а не правка.
            painter.rect_stroke(
                rect.shrink(1.0),
                0,
                Stroke::new(LINE_FOCUS, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        match info.play {
            PlayState::Edit => {}
            PlayState::Playing => chip(
                &painter,
                rect.left_top() + vec2(12.0, 12.0),
                if info.simulating {
                    "Симуляция · герой не управляется · Esc — вернуться к правке"
                } else {
                    "Игра идёт · Esc или «Стоп» — вернуться к правке"
                },
                ACCENT,
            ),
            PlayState::Paused => chip(
                &painter,
                rect.left_top() + vec2(12.0, 12.0),
                "Пауза",
                ACCENT,
            ),
        }
        if let Some(e) = info.error {
            chip(
                &painter,
                pos2(rect.left() + 12.0, rect.bottom() - 40.0),
                &format!("Ошибка: {e}"),
                BAD,
            );
        }
    }
}

/// Меню «Камера»: закладки Ctrl+1…9.
pub(in crate::editor::ui) fn camera_menu(
    ui: &mut Ui,
    ov: &mut Overlay,
    info: &Info,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(240.0);
    ui.label(
        RichText::new("Ctrl+цифра — запомнить, цифра — вернуться")
            .small()
            .color(MUTED),
    );
    for k in 0..ov.bookmarks.len() {
        ui.horizontal(|ui| {
            let text = match ov.bookmarks[k] {
                Some((c, z)) => format!("{} · ({:.2}, {:.2}) {:.0}%", k + 1, c[0], c[1], z * 100.0),
                None => format!("{} · пусто", k + 1),
            };
            let go = ui.add_enabled(ov.bookmarks[k].is_some(), egui::Button::new(text));
            if go.clicked()
                && let Some((center, zoom)) = ov.bookmarks[k]
            {
                actions.push(Action::SetCamera { center, zoom });
                ui.close();
            }
            if ui
                .add_enabled(info.view.is_some(), egui::Button::new("запомнить").small())
                .clicked()
                && let Some(v) = info.view
            {
                ov.bookmarks[k] = Some((v.center, v.zoom));
            }
        });
    }
    ui.separator();
    if ui.button("Камера в начало сцены").clicked() {
        actions.push(Action::ResetCamera);
        ui.close();
    }
}

/// Кнопки игры над сценой: скорость, шаг кадра на паузе, отцепить камеру.
pub(in crate::editor::ui) fn play_controls(ui: &mut Ui, info: &Info, actions: &mut Vec<Action>) {
    let eject = if info.ejected {
        "Камера за героем"
    } else {
        "Отцепить камеру"
    };
    if ui
        .button(RichText::new(eject).size(FONT_CHIP))
        .on_hover_text("F8: камера перестаёт следить за героем, сцену можно двигать мышью")
        .clicked()
    {
        actions.push(Action::Eject);
    }
    let step = egui::Button::new(RichText::new("Шаг кадра").size(FONT_CHIP));
    if ui
        .add_enabled(info.play == PlayState::Paused, step)
        .on_hover_text("На паузе: игра делает один шаг (1/60 секунды)")
        .clicked()
    {
        actions.push(Action::Step);
    }
    let speed = RichText::new(format!("Скорость {}×", fmt_scale(info.time_scale))).size(FONT_CHIP);
    ui.menu_button(speed, |ui| {
        for k in [0.1, 0.25, 0.5, 1.0, 2.0] {
            if ui
                .selectable_label(
                    (info.time_scale - k).abs() < 1e-6,
                    format!("{}×", fmt_scale(k)),
                )
                .clicked()
            {
                actions.push(Action::SetTimeScale(k));
                ui.close();
            }
        }
    });
}

pub(in crate::editor::ui) fn fmt_scale(k: f64) -> String {
    let t = format!("{k}");
    t.replace('.', ",")
}

/// Предмет или один из его родителей есть в наборе (скрытых, закреплённых).
pub(in crate::editor::ui) fn covered(path: &[usize], set: &HashSet<Vec<usize>>) -> bool {
    (1..=path.len()).any(|k| set.contains(&path[..k]))
}

/// Верхний предмет над `path`: новые предметы встают за ним, на верхний уровень, где
/// место `at` — это место в сцене (у вложенного оно было бы от родителя).
pub(in crate::editor::ui) fn top_of(path: Option<&[usize]>) -> Option<Vec<usize>> {
    path.and_then(|p| p.first()).map(|&i| vec![i])
}

/// Список и место в нём для броска на строку `to`.
pub(in crate::editor::ui) fn drop_place(to: &[usize], d: Drop) -> Option<(Vec<usize>, usize)> {
    let (last, parent) = to.split_last()?;
    Some(match d {
        Drop::Before => (parent.to_vec(), *last),
        Drop::After => (parent.to_vec(), last + 1),
        Drop::Into => (to.to_vec(), usize::MAX),
    })
}

pub(in crate::editor::ui) fn node_inspector(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    editing: bool,
    // Вкладка «Логика»: вся сцена нужна проводам (Л.3).
    logic: Option<&SceneFile>,
    name_edit: &mut Option<(Vec<usize>, String)>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().rect_filled(dot, 3, Kind::of(node).color());
        ui.label(
            RichText::new(outline::display_name(node))
                .heading()
                .color(Color32::WHITE),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let id: Vec<String> = path.iter().map(ToString::to_string).collect();
            ui.label(
                RichText::new(format!("#{}", id.join(".")))
                    .monospace()
                    .color(MUTED),
            );
        });
    });
    let parts = outline::parts(node);
    if !parts.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for p in parts {
                Frame::NONE
                    .fill(RAISED)
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| ui.label(RichText::new(p).small().color(TEXT_DIM)));
            }
        });
    }
    ui.add_space(4.0);
    let edit = |change: Change, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change,
        },
        commit,
    };
    card(ui, "Предмет", |ui| {
        ui.horizontal(|ui| {
            prop(ui, "Имя");
            let buf = match name_edit {
                Some((p, text)) if p.as_slice() == path => text,
                _ => &mut name_edit.insert((path.to_vec(), node.name.clone())).1,
            };
            let r = ui.add_enabled(
                editing,
                egui::TextEdit::singleline(buf)
                    .hint_text("без имени")
                    .margin(PAD_FIELD)
                    .desired_width(f32::INFINITY),
            );
            if r.lost_focus() {
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                if !esc && *buf != node.name {
                    actions.push(edit(Change::Name(buf.clone()), true));
                } else {
                    buf.clone_from(&node.name);
                }
            } else if !r.has_focus() && *buf != node.name {
                // Имя поменяли не здесь (отмена, файл): показать новое.
                buf.clone_from(&node.name);
            }
        });
    });
    if let Some(file) = logic {
        // «Логика» (Л.1–Л.3): поведение предмета выше его вида.
        crate::editor::logic_ui::logic_cards(ui, path, node, file, editing, actions);
    }
    card(ui, "Положение", |ui| {
        egui::Grid::new("node-place")
            .num_columns(3)
            .spacing(vec2(6.0, 6.0))
            .show(ui, |ui| {
                let at = [node.at.0, node.at.1];
                prop(ui, "Место");
                let x = num_field(ui, at[0], 0.005, Some(BAD), "", editing);
                let y = num_field(ui, at[1], 0.005, Some(GOOD), "", editing);
                for (k, f) in [x, y].into_iter().enumerate() {
                    if let Some(f) = f {
                        actions.push(f.action(|v| {
                            let mut a = at;
                            a[k] = v;
                            edit(Change::At(a), true)
                        }));
                    }
                }
                ui.end_row();
                // Подпись, значение, шаг мыши, единица, правка, значение «как было».
                let rows: [(Row, f64); 4] = [
                    (("Поворот", node.angle, 0.5, "°", Change::Angle), 0.0),
                    (("Размер", node.scale, 0.005, "", Change::Scale), 1.0),
                    (("Глубина", node.depth, 0.01, "", Change::Depth), 0.0),
                    (
                        (
                            "Прозрачность",
                            f64::from(node.opacity),
                            0.005,
                            "",
                            Change::Opacity,
                        ),
                        1.0,
                    ),
                ];
                for ((name, v, speed, suffix, make), default) in rows {
                    prop(ui, name);
                    if let Some(f) = num_field(ui, v, speed, None, suffix, editing) {
                        actions.push(f.action(|v| edit(make(v), true)));
                    }
                    // Значение поменяли: стрелка-«сброс» возвращает обычное.
                    if editing && (v - default).abs() > 1e-9 {
                        if reset_button(ui).clicked() {
                            actions.push(edit(make(default), true));
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
    });
    parts::parts_card(ui, path, node, editing, actions);
    let mut motion = Vec::new();
    if node.spin != 0.0 {
        motion.push(format!("вращение {:.0}°/с", node.spin));
    }
    if let Some(s) = &node.swing {
        motion.push(format!("качание {:.0}° за {:.1} с", s.angle, s.period));
    }
    if let Some(b) = &node.bob {
        motion.push(format!(
            "покачивание на ({:.2}, {:.2}) за {:.1} с",
            b.by.0, b.by.1, b.period
        ));
    }
    if !motion.is_empty() {
        card(ui, "Движение", |ui| {
            for m in motion {
                ui.label(RichText::new(m).color(TEXT_DIM));
            }
        });
    }
}
