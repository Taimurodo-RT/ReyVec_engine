//! Дерево папок слева и его меню.

use super::*;

impl Explorer {
    /// Строка дерева папок и раскрытые под ней.
    pub(super) fn tree_row(&mut self, ui: &mut Ui, dir: &Path, depth: usize, busy: &Busy) {
        let subs = self.subdirs(dir);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
        let current = *dir == self.dir && self.label_view.is_none();
        let hovering = response.dnd_hover_payload::<Dragged>().is_some();
        if current {
            ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
        } else if response.hovered() || hovering {
            ui.painter().rect_filled(rect, RADIUS_S, HOVER);
        }
        if hovering {
            ui.painter().rect_stroke(
                rect,
                RADIUS_S,
                Stroke::new(LINE_FOCUS, SELECT),
                egui::StrokeKind::Inside,
            );
        }
        let is_open = self.open.contains(dir);
        let x = rect.left() + GAP_S + depth as f32 * INDENT;
        let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(INDENT, rect.height()));
        if !subs.is_empty() {
            chevron(ui.painter(), arrow.center(), is_open);
        }
        let folder_at = pos2(arrow.right() + 9.0, rect.center().y);
        // У полки «Движок» — папка с замком: только чтение.
        let folder = if self.is_shelf(dir) {
            "folder-lock"
        } else {
            Glyph::Folder.lucide()
        };
        crate::editor::icons::paint(
            ui.painter(),
            folder_at,
            folder,
            if current { ACCENT } else { MUTED },
        );
        let name = if self.is_root(dir) {
            "Проект".to_owned()
        } else if self.is_shelf(dir) {
            "Движок".to_owned()
        } else {
            pf::file_name(dir)
        };
        ui.painter().text(
            pos2(folder_at.x + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(FONT_BODY),
            if current { Color32::WHITE } else { TEXT },
        );
        if response.clicked() {
            let on_arrow = response
                .interact_pointer_pos()
                .is_some_and(|p| arrow.contains(p));
            if on_arrow {
                if !self.open.remove(dir) {
                    self.open.insert(dir.to_path_buf());
                }
            } else {
                self.go(dir.to_path_buf());
            }
        }
        if response.double_clicked() && !self.open.remove(dir) {
            self.open.insert(dir.to_path_buf());
        }
        if let Some(d) = response.dnd_release_payload::<Dragged>() {
            self.move_into(d.0.clone(), dir, busy);
        }
        response.context_menu(|ui| self.tree_menu(ui, dir, busy));
        if self.open.contains(dir) {
            for s in subs {
                self.tree_row(ui, &s, depth + 1, busy);
            }
        }
    }

    /// Меню папки в дереве: открыть, создать, вставить, переименовать, удалить.
    pub(super) fn tree_menu(&mut self, ui: &mut Ui, dir: &Path, busy: &Busy) {
        let root = self.is_root(dir) || self.in_shelf(dir);
        let fixed = self.is_fixed(dir);
        if ui.button("Открыть").clicked() {
            self.go(dir.to_path_buf());
            ui.close();
        }
        self.pin_menu_item(ui, dir);
        if ui
            .add_enabled(!root, egui::Button::new("Создать здесь…"))
            .clicked()
        {
            self.ask_create(dir.to_path_buf(), NewKind::Folder);
            ui.close();
        }
        if ui
            .add_enabled(
                !root && self.clipboard.is_some(),
                egui::Button::new("Вставить сюда"),
            )
            .clicked()
        {
            self.paste_into(dir.to_path_buf(), busy);
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(
                !fixed,
                egui::Button::new("Переименовать").shortcut_text("F2"),
            )
            .clicked()
            && let Some(parent) = dir.parent()
        {
            // Имя правится в списке папки выше, как в проводнике Windows.
            self.go(parent.to_path_buf());
            self.selected = vec![dir.to_path_buf()];
            self.renaming = Some((dir.to_path_buf(), pf::file_name(dir), true));
            self.scroll_to = true;
            ui.close();
        }
        if ui
            .add_enabled(!fixed, egui::Button::new("Удалить").shortcut_text("Delete"))
            .clicked()
        {
            self.delete_items(vec![dir.to_path_buf()], busy);
            ui.close();
        }
        ui.separator();
        if ui.button("Показать в проводнике Windows").clicked() {
            self.out.push(Out::Reveal(dir.to_path_buf()));
            ui.close();
        }
    }
}
