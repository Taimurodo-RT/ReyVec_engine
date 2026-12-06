//! Окна «Открыть», «Создать», «Импорт».

use super::*;

impl UiScreens {
    /// Окна «Открыть», «Создать», «Импорт» поверх редактора.
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let (Some(mut dialog), Some(project)) = (self.dialog.take(), self.project.clone()) else {
            return;
        };
        let mut keep = true;
        let mut reopen = None;
        let modal = egui::Modal::new(egui::Id::unique("ui-dialog")).show(ctx, |ui| {
            // «Открыть» шире: в строку встают четыре снимка экранов.
            ui.set_width(if matches!(dialog, Dialog::Open { .. }) {
                1000.0
            } else {
                560.0
            });
            keep = match &mut dialog {
                Dialog::Open {
                    find,
                    files,
                    outside,
                    note,
                } => {
                    let (keep, moved) = self.open_dialog(ui, &project, find, files, outside, note);
                    if let Some(moved) = moved {
                        // Файл перенесён в ui/: списки — заново.
                        reopen = Some(open_list(&project, std::mem::take(find), Some(moved)));
                    }
                    keep
                }
                Dialog::Create {
                    name,
                    folder,
                    note,
                    template,
                } => self.create_dialog(ui, &project, name, folder, note, template),
                Dialog::Import {
                    at,
                    typed,
                    picked,
                    note,
                } => self.import_dialog(ui, at, typed, picked, note),
            };
        });
        if modal.should_close() {
            keep = false;
        }
        if let Some(d) = reopen {
            dialog = d;
        }
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// «Открыть»: все файлы `.rui` проекта по папкам, `ui/` первой, и экраны в каждом.
    /// Щелчок по экрану открывает файл и показывает этот экран.
    pub(super) fn open_dialog(
        &mut self,
        ui: &mut Ui,
        project: &Path,
        find: &mut String,
        files: &[ScreenFile],
        outside: &[PathBuf],
        note: &Option<String>,
    ) -> (bool, Option<String>) {
        ui.label(RichText::new("Открыть экран").size(FONT_TITLE).color(TEXT));
        ui.label(
            RichText::new(
                "Все экраны игры лежат в папке ui/ проекта, свои папки внутри неё — группы. \
                 Стили, темы, шрифты и языки — в служебных папках ui/, здесь их нет.",
            )
            .small()
            .color(MUTED),
        );
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(TEXT_DIM));
        }
        ui.add(
            egui::TextEdit::singleline(find)
                .id(egui::Id::unique("ui-open-find"))
                .hint_text("найти файл или экран")
                .desired_width(f32::INFINITY),
        );
        let needle = find.to_lowercase();
        let now = self.open.as_ref().map(|o| {
            let screen = o.screen.as_ref().map(|s| s.current().to_owned());
            (Self::path_of(o), screen)
        });
        let mut keep = true;
        let mut chosen: Option<(PathBuf, String, Option<String>)> = None;
        let mut all_tabs: Option<(PathBuf, String, Vec<String>)> = None;
        let mut to_move: Option<PathBuf> = None;
        let tall = (ui.ctx().content_rect().height() - 260.0).clamp(300.0, 820.0);
        egui::ScrollArea::vertical()
            .max_height(tall)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut folder: Option<&Path> = None;
                let shown: Vec<&ScreenFile> = files
                    .iter()
                    .filter(|f| {
                        f.rel.to_string_lossy().to_lowercase().contains(&needle)
                            || f.shots
                                .iter()
                                .any(|s| s.name.to_lowercase().contains(&needle))
                    })
                    .collect();
                if shown.is_empty() {
                    ui.label(RichText::new("Экранов в ui/ не нашлось").color(MUTED));
                }
                for ScreenFile { rel, shots, used } in shown {
                    let parent = rel.parent().unwrap_or(Path::new(""));
                    if folder != Some(parent) {
                        folder = Some(parent);
                        ui.add_space(GAP_M);
                        let name = format!("{}/", parent.to_string_lossy().replace('\\', "/"));
                        ui.label(RichText::new(name).small().color(TEXT_DIM));
                    }
                    let file = rel
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let path = project.join(rel);
                    let this = now.as_ref().filter(|(p, _)| *p == path);
                    let text = if self.is_open(&path) {
                        format!("{file} · открыт")
                    } else {
                        file.clone()
                    };
                    ui.horizontal(|ui| {
                        paint_file(ui);
                        // Связь с игрой — в коде; здесь только справка, откуда файл зовут.
                        let hint = if used.is_empty() {
                            format!(
                                "{}\nВ сценах и скриптах проекта этот файл не упоминается",
                                rel.display()
                            )
                        } else {
                            format!("{}\nУпоминается в: {}", rel.display(), used.join(", "))
                        };
                        if ui
                            .selectable_label(false, RichText::new(text).color(TEXT))
                            .on_hover_text(hint)
                            .clicked()
                        {
                            chosen = Some((project.join(parent), file.clone(), None));
                        }
                        // Все экраны файла — каждый в своей вкладке (И.11н).
                        if shots.len() > 1
                            && named_icon(
                                ui,
                                "layout-grid",
                                SMALL_ICON,
                                "Открыть все экраны во вкладках",
                                "Каждый экран этого файла — в своей вкладке",
                                true,
                            )
                            .clicked()
                        {
                            all_tabs = Some((
                                project.join(parent),
                                file.clone(),
                                shots.iter().map(|s| s.name.clone()).collect(),
                            ));
                        }
                    });
                    // Экраны файла плитками со снимком, как модели в «Ассетах».
                    ui.horizontal_wrapped(|ui| {
                        for shot in shots {
                            let on = this.is_some_and(|(_, s)| s.as_deref() == Some(&shot.name));
                            if shot_tile(ui, shot, on)
                                .on_hover_text(format!("Экран {} из {file}", shot.name))
                                .clicked()
                            {
                                chosen = Some((
                                    project.join(parent),
                                    file.clone(),
                                    Some(shot.name.clone()),
                                ));
                            }
                        }
                    });
                }
                // Экраны вне ui/ игра не найдёт: предупредить и предложить перенести.
                if !outside.is_empty() {
                    ui.add_space(GAP_L);
                    ui.label(
                        RichText::new("Вне папки ui/ — игра эти экраны не видит")
                            .small()
                            .color(BAD),
                    );
                    for rel in outside {
                        ui.horizontal(|ui| {
                            paint_file(ui);
                            ui.label(
                                RichText::new(rel.to_string_lossy().replace('\\', "/"))
                                    .color(TEXT_DIM),
                            );
                            if ui
                                .button("Перенести в ui/")
                                .on_hover_text(
                                    "Файл и его стили и темы переедут в ui/ \
                                     (занятые имена получат номер)",
                                )
                                .clicked()
                            {
                                to_move = Some(rel.clone());
                            }
                        });
                    }
                }
            });
        if let Some((dir, file, screen)) = chosen {
            self.open_at(&dir, &file);
            if let Some(name) = screen {
                self.show_screen(&name);
            }
            keep = false;
        }
        if let Some((dir, file, names)) = all_tabs {
            for n in &names {
                self.open_screen_tab(&dir, &file, n);
            }
            keep = false;
        }
        let moved = to_move.map(|rel| {
            let done = move_into_ui(project, &rel);
            if let Some(dir) = self.dir.clone() {
                self.files = rui_files(&dir);
            }
            done
        });
        ui.add_space(GAP_M);
        if ui.button("Закрыть").clicked() {
            keep = false;
        }
        (keep, moved)
    }

    /// Показать экран `name` открытого файла: выбор и свёрнутые ветки — с нуля.
    pub(super) fn show_screen(&mut self, name: &str) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        if screen.current() == name || !screen.names().any(|n| n == name) {
            return;
        }
        screen.show(name);
        screen.restart_enter();
        open.selected = None;
        open.closed.clear();
        open.hidden.clear();
        open.locked.clear();
        open.renaming = None;
    }

    /// «Создать»: имя и папка нового файла (стандартная — `ui/`).
    pub(super) fn create_dialog(
        &mut self,
        ui: &mut Ui,
        project: &Path,
        name: &mut String,
        folder: &mut String,
        note: &mut Option<String>,
        template: &mut Option<usize>,
    ) -> bool {
        ui.label(
            RichText::new("Новый файл экрана")
                .size(FONT_TITLE)
                .color(TEXT),
        );
        let mut go = false;
        egui::Grid::new("ui-create")
            .num_columns(2)
            .spacing([GAP_L, GAP_M])
            .show(ui, |ui| {
                ui.label("Имя");
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(egui::Id::unique("ui-create-name"))
                        .hint_text("menu")
                        .desired_width(300.0),
                );
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.end_row();
                ui.label("Папка");
                // Экраны живут только в ui/ (И.11п): вписывают лишь папку внутри неё.
                ui.horizontal(|ui| {
                    ui.label(RichText::new("ui/").color(TEXT_DIM));
                    ui.add(
                        egui::TextEdit::singleline(folder)
                            .id(egui::Id::unique("ui-create-folder"))
                            .hint_text("пусто — сама ui/, или menu, hud…")
                            .desired_width(260.0),
                    )
                    .on_hover_text("Своя папка внутри ui/ — группа экранов. Пусто — сама ui/");
                });
                ui.end_row();
            });
        Self::template_picker(ui, template);
        ui.add_space(GAP_S);
        ui.label(
            RichText::new(format!("Будет файл {}", ui_path(folder, &rui_name(name))))
                .small()
                .color(MUTED),
        );
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(BAD));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            go |= ui.button("Создать файл").clicked();
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        // Не новый файл, а ещё один экран в открытом (раньше — плитка в «Открыть»).
        if let Some(o) = self.open.as_ref() {
            ui.separator();
            let file = o.file.clone();
            let label = match template {
                Some(i) => format!("Экран «{}» в открытом файле", templates::SCREENS[*i].0),
                None => "Новый экран в открытом файле".to_owned(),
            };
            if ui
                .button(label)
                .on_hover_text(format!("Экраны дописываются в конец {file}"))
                .clicked()
            {
                match *template {
                    Some(i) => self.add_template_screens(i),
                    None => self.run(vec![Op::NewScreen]),
                }
                keep = false;
            }
        }
        if go {
            let text = template.map_or(NEW_FILE, |i| templates::SCREENS[i].3);
            match new_file(project, folder, name, text) {
                Ok((dir, file)) => {
                    if Some(&dir) == self.dir.as_ref() {
                        self.files = rui_files(&dir);
                    }
                    self.open_at(&dir, &file);
                    keep = false;
                }
                Err(e) => *note = Some(e),
            }
        }
        keep
    }

    /// «Импорт»: выбрать файлы `.rui` в другой папке; они и их стили и темы копируются в
    /// `ui/` проекта.
    pub(super) fn import_dialog(
        &mut self,
        ui: &mut Ui,
        at: &mut PathBuf,
        typed: &mut String,
        picked: &mut Vec<PathBuf>,
        note: &mut Option<String>,
    ) -> bool {
        ui.label(
            RichText::new("Перенести экраны из другого проекта")
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new(
                "Отметьте файлы .rui: они вместе со своими стилями и темами скопируются в ui/ \
                 этого проекта. Что там уже есть, не перезаписывается.",
            )
            .small()
            .color(MUTED),
        );
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(typed)
                    .id(egui::Id::unique("ui-import-path"))
                    .desired_width(400.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Перейти").clicked() || enter) && Path::new(typed.trim()).is_dir()
            {
                *at = PathBuf::from(typed.trim());
            }
        });
        let up = at.parent().map(Path::to_path_buf);
        if ui
            .add_enabled(up.is_some(), egui::Button::new("Папка выше"))
            .clicked()
            && let Some(up) = up
        {
            *at = up;
            *typed = at.display().to_string();
        }
        let (dirs, files) = folder_entries(at);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for d in &dirs {
                    let name = d
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if ui.selectable_label(false, format!("{name}/")).clicked() {
                        *at = d.clone();
                        *typed = at.display().to_string();
                    }
                }
                for f in &files {
                    let name = f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut on = picked.contains(f);
                    if ui.checkbox(&mut on, name).changed() {
                        if on {
                            picked.push(f.clone());
                        } else {
                            picked.retain(|p| p != f);
                        }
                    }
                }
                if dirs.is_empty() && files.is_empty() {
                    ui.label(RichText::new("Здесь нет папок и файлов .rui").color(MUTED));
                }
            });
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(TEXT_DIM));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            let go = ui
                .add_enabled(
                    !picked.is_empty() && self.dir.is_some(),
                    egui::Button::new(format!("Перенести ({})", picked.len())),
                )
                .clicked();
            if go && let Some(dir) = self.dir.clone() {
                let done = import(&dir, picked);
                for f in &done.opened {
                    self.open_at(&dir, f);
                }
                self.files = rui_files(&dir);
                *note = Some(done.report());
                picked.clear();
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}
