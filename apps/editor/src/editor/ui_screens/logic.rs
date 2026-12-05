//! Правая вкладка «Логика»: что делает кнопка.

use super::*;

/// Подсказка к действию кнопки: что делает команда движка или что это функция скрипта.
pub(super) fn action_hint(action: &str) -> String {
    let name = action.split('(').next().unwrap_or(action).trim();
    reyvec_ui::model::COMMANDS
        .iter()
        .find(|(c, ..)| *c == name)
        .map_or_else(
            || format!("функция {name}() из скрипта .luau (или игры)"),
            |(.., hint)| (*hint).to_owned(),
        )
}

impl UiScreens {
    /// Правая вкладка «Логика» (И.11и): что делает выбранная кнопка. Действия по порядку
    /// (выше, ниже, убрать), «+ Действие» — команды движка (открыть экран, назад,
    /// спрятать, выйти, язык, тема, в консоль), функции скриптов `.luau` рядом с экраном и
    /// новая функция (дописывается в скрипт). Без выбранной кнопки — список кнопок экрана.
    pub(crate) fn logic(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let button = open
            .selected
            .clone()
            .map(|p| own_block(screen, p))
            .filter(|p| screen.element(p).is_some_and(|e| e.type_name == "Button"));
        let Some(path) = button else {
            self.button_list(ui);
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let pos = el.pos;
        let from_here = pos.file == 0;
        let actions = crate::editor::ui_screens::actions::action_texts(&open.src, el);
        let names: Vec<String> = screen.names().map(str::to_owned).collect();
        let functions = open.functions.clone();
        let disabled = el.disabled;
        let problems: Vec<String> = self
            .problems()
            .into_iter()
            .filter(|p| p.path.as_deref() == Some(path.as_slice()))
            .map(|p| p.text)
            .collect();
        ui.label(
            RichText::new(title(el, screen, &path))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        if !from_here {
            ui.label(RichText::new("Кнопка из другого файла: её правят там").color(MUTED));
            return;
        }
        let mut list = actions.clone();
        let mut new_fn = None;
        ui.add_space(GAP_L);
        heading(ui, "ПРИ НАЖАТИИ");
        if list.is_empty() {
            ui.label(RichText::new("Ничего: добавьте действие ниже").color(MUTED));
        }
        let mut change: Option<Vec<String>> = None;
        for (i, a) in actions.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(
                    RichText::new(format!("{}. ", i + 1))
                        .monospace()
                        .color(MUTED),
                );
                ui.label(RichText::new(a).monospace().color(TEXT))
                    .on_hover_text(action_hint(a));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if named_icon(ui, Glyph::Close, SMALL_ICON, "Убрать действие", "", true)
                        .clicked()
                    {
                        list.remove(i);
                        change = Some(list.clone());
                    }
                    if named_icon(
                        ui,
                        Glyph::Down,
                        SMALL_ICON,
                        "Позже",
                        "",
                        i + 1 < actions.len(),
                    )
                    .clicked()
                    {
                        list.swap(i, i + 1);
                        change = Some(list.clone());
                    }
                    if named_icon(ui, Glyph::Up, SMALL_ICON, "Раньше", "", i > 0).clicked() {
                        list.swap(i, i - 1);
                        change = Some(list.clone());
                    }
                });
            });
        }
        ui.add_space(GAP_M);
        let mut add: Option<String> = None;
        ui.menu_button("+ Действие", |ui| {
            ui.label(RichText::new("Команды").small().color(TEXT_DIM));
            ui.menu_button("Открыть экран", |ui| {
                for n in &names {
                    if ui.button(n.as_str()).clicked() {
                        add = Some(format!("open({n})"));
                    }
                }
            });
            for (text, call) in [
                ("Назад", "back()"),
                ("Спрятать интерфейс", "close()"),
                ("Выйти из игры", "quit()"),
                ("Следующий язык", "next_lang()"),
                ("Следующая тема", "next_theme()"),
                ("Написать в консоль", "log(\"нажата\")"),
            ] {
                if ui.button(text).on_hover_text(call).clicked() {
                    add = Some(call.to_owned());
                }
            }
            ui.separator();
            ui.label(RichText::new("Функции скриптов").small().color(TEXT_DIM));
            match &functions {
                Some(f) if !f.is_empty() => {
                    for name in f {
                        if ui.button(format!("{name}()")).clicked() {
                            add = Some(format!("{name}()"));
                        }
                    }
                }
                _ => {
                    ui.label(RichText::new("рядом с экраном нет скриптов .luau").color(MUTED));
                }
            }
            if ui
                .button("Новая функция…")
                .on_hover_text("Пустая функция в скрипте рядом с экраном, кнопка её зовёт")
                .clicked()
            {
                new_fn = Some(String::new());
            }
        });
        if let Some(a) = add {
            list.push(a);
            change = Some(list.clone());
        }
        let fresh = new_fn.is_some();
        if fresh {
            self.new_fn = new_fn;
            self.logic_note = None;
        }
        let mut create = None;
        if let Some(name) = self.new_fn.as_mut() {
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(egui::Id::unique("ui-new-fn"))
                        .hint_text("имя функции: start_game")
                        .desired_width(180.0),
                );
                if fresh {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Создать").clicked() || enter {
                    create = Some(name.trim().to_owned());
                }
            });
        }
        if let Some(name) = create {
            let (dir, file) = (open.dir.clone(), open.file.clone());
            match crate::editor::ui_screens::actions::add_function(&dir, &file, &name) {
                Ok(script) => {
                    self.new_fn = None;
                    let script = script
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.logic_note = Some(format!(
                        "Функция {name}() — в {script}: что она делает, пишется там"
                    ));
                    list.push(format!("{name}()"));
                    change = Some(list.clone());
                    if let Some(o) = self.open.as_mut() {
                        o.functions = folder_functions(&dir);
                    }
                }
                Err(e) => self.logic_note = Some(e),
            }
        }
        if let Some(n) = &self.logic_note {
            ui.label(RichText::new(n.as_str()).small().color(TEXT_DIM));
        }
        ui.add_space(GAP_L);
        heading(ui, "КНОПКА");
        let mut off = disabled;
        if ui
            .checkbox(&mut off, "Выключена")
            .on_hover_text(".disabled(): видна бледной, не нажимается")
            .changed()
        {
            let e = if off {
                Edit::Set("disabled", String::new())
            } else {
                Edit::Remove("disabled")
            };
            self.apply(&e, pos);
        }
        if !problems.is_empty() {
            ui.add_space(GAP_L);
            heading(ui, "ОТЛАДЧИК");
            for p in problems {
                ui.label(RichText::new(p).small().color(WARN));
            }
        }
        if let Some(list) = change {
            self.apply(&Edit::Actions(list), pos);
        }
    }

    /// Кнопки открытого экрана и что они делают: щелчок выбирает кнопку.
    pub(super) fn button_list(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        ui.label(
            RichText::new("Выберите кнопку на экране или в дереве: здесь — что она делает")
                .color(MUTED),
        );
        ui.add_space(GAP_L);
        heading(ui, "КНОПКИ ЭКРАНА");
        let mut buttons = Vec::new();
        fn walk(el: &Element, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if el.type_name == "Button" {
                out.push(path.clone());
                return;
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                walk(c, path, out);
                path.pop();
            }
        }
        if let Some(root) = screen.root() {
            for (i, c) in root.children.iter().enumerate() {
                walk(c, &mut vec![i], &mut buttons);
            }
        }
        if buttons.is_empty() {
            ui.label(RichText::new("На экране нет кнопок").color(MUTED));
        }
        let mut pick = None;
        for p in buttons {
            let Some(el) = screen.element(&p) else {
                continue;
            };
            let does = if el.actions.is_empty() {
                "ничего".to_owned()
            } else {
                el.actions
                    .iter()
                    .map(|a| format!("{}()", a.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let r = ui.selectable_label(false, title(el, screen, &p));
            r.clone().on_hover_text(does.clone());
            ui.label(
                RichText::new(format!("    → {does}"))
                    .small()
                    .color(TEXT_DIM),
            );
            if r.clicked() {
                pick = Some(p);
            }
        }
        if let Some(p) = pick {
            for n in 1..p.len() {
                open.closed.remove(&p[..n]);
            }
            open.selected = Some(p);
        }
    }
}
