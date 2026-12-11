//! Режим «Текстовый»: текст файла рядом с экраном, дерево файлов `.rui`.

use super::*;

impl UiScreens {
    /// Текстовый режим: текст и экран рядом в `area`; ответ — где рисовать экран.
    pub(super) fn text_panes(&mut self, ui: &mut Ui, area: Rect) -> Rect {
        let split = if self.split <= 0.0 { 0.5 } else { self.split };
        let x = area.left() + area.width() * split;
        let (left, right) = (
            Rect::from_min_max(area.min, pos2(x - 3.0, area.bottom())),
            Rect::from_min_max(pos2(x + 3.0, area.top()), area.max),
        );
        let (text_rect, screen_rect) = if self.text_right {
            (right, left)
        } else {
            (left, right)
        };
        // Черта между ними: тянуть — менять ширину.
        let bar = Rect::from_min_max(pos2(x - 3.0, area.top()), pos2(x + 3.0, area.bottom()));
        let r = ui.interact(bar, ui.scope_id().with("ui-text-split"), Sense::drag());
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Граница текста и экрана")
        });
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            self.split = ((p.x - area.left()) / area.width().max(1.0)).clamp(0.2, 0.8);
        }
        ui.painter().rect_filled(bar, 0, PANEL);
        ui.painter().vline(
            x,
            area.y_range(),
            Stroke::new(LINE, if r.hovered() { ACCENT } else { BORDER }),
        );
        match self.text.as_mut() {
            Some(t) => {
                let mut text_rect = text_rect;
                if t.disk.other.is_some() {
                    // Файл поменяли в другом месте, а здесь незаписанный текст. Высота —
                    // сколько заняла плашка: в узком окне кнопки уходят на вторую строку.
                    let room = Rect::from_min_size(text_rect.min, vec2(text_rect.width(), 160.0));
                    let used = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                            t.disk_banner(ui);
                        })
                        .response
                        .rect;
                    text_rect.min.y = used.bottom().max(text_rect.min.y);
                }
                t.draw(ui, text_rect);
                if let Some((path, theme)) = t.follow.take() {
                    self.follow_head_file(&path, theme);
                }
            }
            None => {
                ui.painter().rect_filled(text_rect, 0, BG);
                hint(ui, text_rect, "Выберите файл .rui слева");
            }
        }
        self.check_text();
        screen_rect
    }

    /// Набранный текст пора проверить: файл видимой вкладки разбирается в памяти и
    /// записывается, только если разобрался; стили, темы и другие файлы записываются
    /// сразу (ошибку в них покажет экран).
    pub(super) fn check_text(&mut self) {
        let Some(t) = self.text.as_mut() else {
            return;
        };
        if !t.due() {
            return;
        }
        t.checked();
        if !t.dirty() {
            return;
        }
        // Файл поменяли не отсюда: не перезаписывать молча, а спросить плашкой.
        if !t.disk.may_write(&t.path, &t.written) {
            return;
        }
        let text = t.text.clone();
        let path = t.path.clone();
        let active = self
            .open
            .as_ref()
            .filter(|o| Self::path_of(o) == path && !o.table)
            .map(|o| (o.dir.clone(), o.file.clone()));
        if let Some((dir, file)) = active {
            if let Err(e) = UiScreen::load_text(&dir, &file, &text) {
                let line = crate::editor::ui_screens::text::error_line(&e);
                if let Some(t) = self.text.as_mut() {
                    t.error = Some((line, show(&e, &file)));
                }
                return;
            }
            match self.write("правка текста", text.clone()) {
                Ok(()) => {
                    if let Some(t) = self.text.as_mut() {
                        t.written = text;
                        t.error = None;
                        // Запись перечитала вкладку, а та заглянула в файл раньше, чем
                        // здесь отметили «записано», — своя запись не чужая правка.
                        t.mine_on_disk();
                    }
                }
                Err(e) => {
                    if let Some(t) = self.text.as_mut() {
                        t.error = Some((0, e));
                    }
                }
            }
            return;
        }
        let res = crate::editor::disk::write_soon(&path, &text);
        if let Some(t) = self.text.as_mut() {
            match res {
                Ok(()) => {
                    t.written = text;
                    t.error = None;
                }
                Err(e) => t.error = Some((0, format!("Не записать {}: {e}", path.display()))),
            }
        }
    }

    /// Ctrl+щелчок по пути в `head` (раунд 9): открыть файл темы или стилей текстом, а
    /// если его нет — создать по этому пути (с папками) и открыть.
    pub(super) fn follow_head_file(&mut self, path: &str, theme: bool) {
        let Some(dir) = self
            .text
            .as_ref()
            .and_then(|t| t.path.parent())
            .map(Path::to_path_buf)
        else {
            return;
        };
        let note = |s: &mut Self, m: String| {
            if let Some(o) = s.open.as_mut() {
                o.note = Some(m);
            }
        };
        let Some(file) = text::head_target(&dir, path, theme) else {
            return note(
                self,
                format!("«{path}» — с полки движка, своего файла у неё нет"),
            );
        };
        if !file.exists() {
            let made = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| crate::editor::disk::write(&file, text::new_head_file(&file)));
            if let Err(e) = made {
                return note(self, format!("Не создать {}: {e}", file.display()));
            }
            note(self, format!("Создан {}", file.display()));
        }
        match RuiText::open(&file) {
            Ok(t) => {
                if theme_table::is_theme_file(&file)
                    && let (Some(d), Some(f)) = (file.parent(), file.file_name())
                {
                    self.open_at(d, &f.to_string_lossy());
                }
                self.text = Some(t);
            }
            Err(e) => note(self, e),
        }
    }

    /// Слева в текстовом режиме: файлы `.rui` папки `ui/` проекта по папкам (экраны,
    /// стили, темы); щелчок открывает файл текстом, а файл с экранами — и во вкладке.
    pub(super) fn file_tree(&mut self, ui: &mut Ui) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let now = self.text.as_ref().map(|t| t.path.clone());
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt("ui-text-files")
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut folder: Option<PathBuf> = None;
                // Сначала экраны, ниже служебные папки — стили и темы (И.11п).
                let service = |p: &Path| {
                    p.components().count() > 1
                        && p.components().next().is_some_and(|c| {
                            SERVICE_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref())
                        })
                };
                let (screens, rest): (Vec<PathBuf>, Vec<PathBuf>) =
                    all_rui_files(&dir).into_iter().partition(|p| !service(p));
                let first_service = rest.first().cloned();
                for rel in screens.into_iter().chain(rest) {
                    if first_service.as_ref() == Some(&rel) {
                        ui.add_space(GAP_M);
                        ui.separator();
                        ui.label(RichText::new("Стили и темы").small().color(MUTED));
                    }
                    let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                    if folder.as_ref() != Some(&parent) {
                        let name = if parent.as_os_str().is_empty() {
                            "ui/".to_owned()
                        } else {
                            format!("ui/{}/", parent.to_string_lossy().replace('\\', "/"))
                        };
                        ui.add_space(GAP_S);
                        ui.label(RichText::new(name).small().color(TEXT_DIM));
                        folder = Some(parent);
                    }
                    let path = dir.join(&rel);
                    let name = rel
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.add_space(GAP_M);
                        paint_file(ui);
                        if ui
                            .selectable_label(now.as_ref() == Some(&path), name)
                            .clicked()
                        {
                            pick = Some(path.clone());
                        }
                    });
                }
            });
        if let Some(p) = pick {
            if (has_screen(&p) || theme_table::is_theme_file(&p))
                && let (Some(d), Some(f)) = (p.parent(), p.file_name())
            {
                self.open_at(d, &f.to_string_lossy());
            }
            self.text = match RuiText::open(&p) {
                Ok(t) => Some(t),
                Err(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.note = Some(e);
                    }
                    None
                }
            };
        }
    }
}
