//! Список «Открыть» и окна «Создать», «Импорт».

use super::*;

impl UiScreens {
    /// Окна «Создать» и «Импорт» поверх редактора.
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let (Some(mut dialog), Some(project)) = (self.dialog.take(), self.project.clone()) else {
            return;
        };
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::unique("ui-dialog")).show(ctx, |ui| {
            ui.set_width(540.0);
            keep = match &mut dialog {
                Dialog::Create {
                    name,
                    folder,
                    new_folder,
                    note,
                    template,
                } => self.create_dialog(ui, &project, name, folder, new_folder, note, template),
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
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    /// «Открыть» — список под значком: поиск, файлы экранов `ui/` по папкам и экраны
    /// каждого файла строкой имён. Наведение на экран показывает его снимок (файл
    /// разбирается только тогда), на файл — где он упоминается в проекте. Enter открывает
    /// первое найденное. Ответ — выбрали что-то (список закрыть).
    pub(super) fn open_menu(&mut self, ui: &mut Ui, project: &Path) -> bool {
        let Some(mut op) = self.opener.take() else {
            return false;
        };
        let find = ui.add(
            crate::editor::widgets::line(&mut op.find)
                .id(egui::Id::unique("ui-open-find"))
                .hint_text("найти файл или экран")
                .desired_width(f32::INFINITY),
        );
        if !find.has_focus() && op.find.is_empty() && !ui.ctx().memory(|m| m.focused().is_some()) {
            find.request_focus();
        }
        let enter = find.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if let Some(n) = &op.note {
            ui.label(RichText::new(n.as_str()).small().color(TEXT_DIM));
        }
        let needle = op.find.to_lowercase();
        let now = self.open.as_ref().map(|o| {
            let screen = o.screen.as_ref().map(|s| s.current().to_owned());
            (Self::path_of(o), screen)
        });
        let mut chosen: Option<(PathBuf, String, Option<String>)> = None;
        let mut all_tabs: Option<(PathBuf, String, Vec<String>)> = None;
        let mut to_move: Option<PathBuf> = None;
        let Opener {
            files,
            outside,
            shots: cache,
            ..
        } = &mut op;
        egui::ScrollArea::vertical()
            .max_height(460.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut folder: Option<&Path> = None;
                let mut first = true;
                for ScreenFile { rel, screens } in files.iter() {
                    let file_hit = rel.to_string_lossy().to_lowercase().contains(&needle);
                    let hits: Vec<&String> = screens
                        .iter()
                        .filter(|s| file_hit || s.to_lowercase().contains(&needle))
                        .collect();
                    if !file_hit && hits.is_empty() {
                        continue;
                    }
                    let parent = rel.parent().unwrap_or(Path::new(""));
                    let file = rel
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let dir = project.join(parent);
                    if enter && first {
                        let screen = (!file_hit).then(|| hits[0].clone());
                        chosen = Some((dir.clone(), file.clone(), screen));
                    }
                    first = false;
                    if folder != Some(parent) {
                        folder = Some(parent);
                        ui.add_space(GAP_S);
                        let name = format!("{}/", parent.to_string_lossy().replace('\\', "/"));
                        ui.label(RichText::new(name).small().color(MUTED));
                    }
                    let path = project.join(rel);
                    let this = now.as_ref().filter(|(p, _)| *p == path);
                    let text = if self.is_open(&path) {
                        format!("{file} · открыт")
                    } else {
                        file.clone()
                    };
                    ui.horizontal(|ui| {
                        paint_file(ui);
                        let r = ui.selectable_label(false, RichText::new(text).color(TEXT));
                        let r = r.on_hover_ui(|ui| used_hint(ui, project, rel));
                        if r.clicked() {
                            chosen = Some((dir.clone(), file.clone(), None));
                        }
                        // Все экраны файла — каждый в своей вкладке (И.11н).
                        if screens.len() > 1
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
                            all_tabs = Some((dir.clone(), file.clone(), screens.clone()));
                        }
                    });
                    // Экраны файла — строкой имён; снимок — при наведении.
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(22.0);
                        for name in &hits {
                            let on = this.is_some_and(|(_, s)| s.as_deref() == Some(name.as_str()));
                            let r = ui.selectable_label(
                                on,
                                RichText::new(name.as_str()).small().color(TEXT_DIM),
                            );
                            if r.hovered() && !cache.contains_key(&path) {
                                cache.insert(path.clone(), shots(&path));
                            }
                            let shot = cache
                                .get(&path)
                                .and_then(|l| l.iter().find(|s| &s.name == *name));
                            let r = match shot {
                                Some(shot) => r.on_hover_ui(|ui| {
                                    shot_tile(ui, shot, false);
                                }),
                                None => r,
                            };
                            if r.clicked() {
                                chosen = Some((dir.clone(), file.clone(), Some((*name).clone())));
                            }
                        }
                    });
                }
                if first {
                    ui.label(RichText::new("Экранов в ui/ не нашлось").color(MUTED));
                }
                // Экраны вне ui/ игра не найдёт: предупредить и предложить перенести.
                if !outside.is_empty() {
                    ui.add_space(GAP_M);
                    ui.label(
                        RichText::new("Вне папки ui/ — игра эти экраны не видит")
                            .small()
                            .color(BAD),
                    );
                    for rel in outside.iter() {
                        ui.horizontal(|ui| {
                            paint_file(ui);
                            ui.label(
                                RichText::new(rel.to_string_lossy().replace('\\', "/"))
                                    .small()
                                    .color(TEXT_DIM),
                            );
                            if ui
                                .add(crate::editor::widgets::mini("В ui/"))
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
        if let Some(rel) = to_move {
            let done = move_into_ui(project, &rel);
            if let Some(dir) = self.dir.clone() {
                self.files = rui_files(&dir);
            }
            // Файл перенесён в ui/: список — заново.
            op = opener(project, std::mem::take(&mut op.find), Some(done));
        }
        self.opener = Some(op);
        if let Some((dir, file, screen)) = chosen {
            self.open_at(&dir, &file);
            if let Some(name) = screen {
                self.show_screen(&name);
            }
            return true;
        }
        if let Some((dir, file, names)) = all_tabs {
            for n in &names {
                self.open_screen_tab(&dir, &file, n);
            }
            return true;
        }
        false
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

    /// «Новый экран»: название, папка внутри `ui/` и источник — с чего начать (пустой
    /// холст или готовый экран из библиотеки движка).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_dialog(
        &mut self,
        ui: &mut Ui,
        project: &Path,
        name: &mut String,
        folder: &mut String,
        new_folder: &mut bool,
        note: &mut Option<String>,
        template: &mut Option<usize>,
    ) -> bool {
        ui.label(
            RichText::new("Новый экран")
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        ui.label(
            RichText::new("Файл экрана .rui в папке ui/ проекта")
                .size(FONT_SMALL)
                .color(MUTED),
        );
        ui.add_space(GAP_XL);
        let mut go = false;
        let folders = ui_folders(&project.join(UI_FOLDER));
        const LABEL: f32 = 90.0;
        const FIELD: f32 = 400.0;
        let row = |ui: &mut Ui, label: &str, body: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [LABEL, 24.0],
                    egui::Label::new(RichText::new(label).color(TEXT_DIM)),
                );
                body(ui);
            });
            ui.add_space(GAP_M);
        };
        row(ui, "Название", &mut |ui| {
            let r = ui.add(
                crate::editor::widgets::line(name)
                    .id(egui::Id::unique("ui-create-name"))
                    .hint_text("menu")
                    .desired_width(FIELD),
            );
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        row(ui, "Папка", &mut |ui| {
            ui.vertical(|ui| {
                let shown = if *new_folder {
                    "Новая папка…".to_owned()
                } else if folder.trim().is_empty() {
                    "ui/".to_owned()
                } else {
                    format!("ui/{}/", folder.trim().trim_matches(['/', '\\']))
                };
                crate::editor::widgets::combo("ui-create-folder-list")
                    .width(FIELD)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(!*new_folder && folder.trim().is_empty(), "ui/")
                            .on_hover_text("Сама папка ui/")
                            .clicked()
                        {
                            folder.clear();
                            *new_folder = false;
                        }
                        for f in &folders {
                            let on = !*new_folder && folder.trim() == f;
                            if ui.selectable_label(on, format!("ui/{f}/")).clicked() {
                                *folder = f.clone();
                                *new_folder = false;
                            }
                        }
                        ui.separator();
                        if ui
                            .selectable_label(*new_folder, "Новая папка…")
                            .on_hover_text("Своя папка внутри ui/ — группа экранов")
                            .clicked()
                        {
                            folder.clear();
                            *new_folder = true;
                        }
                    });
                if *new_folder {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("ui/").color(TEXT_DIM));
                        ui.add(
                            crate::editor::widgets::line(folder)
                                .id(egui::Id::unique("ui-create-folder"))
                                .hint_text("menu, hud, menu/settings…")
                                .desired_width(FIELD - 30.0),
                        );
                    });
                }
            });
        });
        row(ui, "Источник", &mut |ui| {
            ui.vertical(|ui| {
                Self::template_picker(ui, template, FIELD);
                let about = match template {
                    Some(i) => templates::SCREENS[*i].1,
                    None => "Пустой прозрачный холст размером с окно игры: блоки ставятся мышкой",
                };
                ui.add_space(GAP_S);
                ui.add_sized(
                    [FIELD, 0.0],
                    egui::Label::new(RichText::new(about).size(FONT_SMALL).color(MUTED)).wrap(),
                );
            });
        });
        ui.add_space(GAP_S);
        if let Some(n) = note {
            ui.label(RichText::new(n.as_str()).color(BAD));
            ui.add_space(GAP_S);
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Будет файл {}", ui_path(folder, &rui_name(name))))
                    .size(FONT_SMALL)
                    .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go |= ui
                    .add(
                        egui::Button::new(RichText::new("Создать экран").color(ON_ACCENT))
                            .fill(ACCENT),
                    )
                    .clicked();
                if ui.button("Отмена").clicked() {
                    keep = false;
                }
            });
        });
        // Не новый файл, а ещё один экран в открытом (раньше — плитка в «Открыть»).
        if let Some(o) = self.open.as_ref() {
            ui.add_space(GAP_M);
            ui.separator();
            let file = o.file.clone();
            let label = match template {
                Some(i) => format!("Экран «{}» в открытом файле", templates::SCREENS[*i].0),
                None => "Новый экран в открытом файле".to_owned(),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new("Или").color(MUTED));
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
            });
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
                crate::editor::widgets::line(typed)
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

/// Подсказка у файла в «Открыть»: путь и где в проекте его упоминают (указатель ссылок
/// собирается в своём потоке; пока не готов — так и сказано).
fn used_hint(ui: &mut Ui, project: &Path, rel: &Path) {
    ui.label(rel.to_string_lossy().replace('\\', "/"));
    let text = match crate::editor::refs::users_of(project, &project.join(rel)) {
        None => "Где упоминается — ещё ищется".to_owned(),
        Some(u) if u.is_empty() => "В сценах и скриптах проекта не упоминается".to_owned(),
        Some(u) => {
            let files: Vec<String> = crate::editor::refs::by_file(&u)
                .into_iter()
                .filter_map(|(f, ..)| {
                    let r = f.strip_prefix(project).ok()?;
                    Some(r.to_string_lossy().replace('\\', "/"))
                })
                .collect();
            format!("Упоминается в: {}", files.join(", "))
        }
    };
    ui.label(RichText::new(text).small().color(TEXT_DIM));
}

#[cfg(test)]
mod tests {
    use crate::editor::mouse_build::Bot;

    /// «Открыть» (Роман, 2026-12-07: окно провисает и громоздкое) — список под значком:
    /// файлы и имена экранов без сборки экранов, поиск с Enter открывает найденный экран.
    #[test]
    fn open_list_finds_a_screen_and_opens_it_with_enter() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-opener-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/menus")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Text(\"Один\")\n}\nscreen Pause {\n    Text(\"Пауза\")\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("ui/menus/b.rui"), "screen Shop {\n}\n").unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        let op = bot.ui.ui_screens().opener.as_ref().expect("список собран");
        assert!(
            op.shots.is_empty(),
            "экраны не собираются, пока на них не навели"
        );
        assert!(!bot.all("Shop").is_empty());
        assert!(!bot.all("ui/menus/").is_empty());
        bot.type_text("pau");
        let s = bot.ui.ui_screens();
        let open = s.open.as_ref().expect("файл открыт");
        assert_eq!(open.file, "a.rui");
        assert_eq!(open.screen.as_ref().unwrap().current(), "Pause");
        assert!(bot.all("Shop").is_empty(), "список закрылся");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
