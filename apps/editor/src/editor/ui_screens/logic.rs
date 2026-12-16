//! Правая вкладка «Логика»: что делает блок — поведение, действия, мышь, доступ (И1).

use super::style_card::Card;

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
    /// Правая вкладка «Логика»: что делает выбранный блок (И1). Разделы: «Что делает»
    /// (нажимается, переключает, тянется…), «Действия» — что идёт при нажатии (И.11и:
    /// команды движка и функции скриптов `.luau`, по порядку), «Мышь» (тащится, принимает
    /// брошенное) и «Доступ» (выключен). Без выбранного блока — список кнопок экрана.
    pub(crate) fn logic(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let chosen = open
            .selected
            .clone()
            .map(|p| own_block(screen, p))
            .filter(|p| !p.is_empty() && screen.element(p).is_some());
        let Some(path) = chosen else {
            self.button_list(ui);
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let pos = el.pos;
        let from_here = pos.file == 0;
        let src = open.src.clone();
        let block = reyvec_ui::edit::block_at(&src, pos.line, pos.column);
        let own_mods: Vec<(String, String)> = block
            .as_ref()
            .map(|b| {
                b.mods
                    .iter()
                    .filter(|m| !m.inner)
                    .map(|m| {
                        let a = m.args.clone().map(|r| src[r].to_owned());
                        (m.name.clone(), a.unwrap_or_default())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let own: HashSet<String> = own_mods.iter().map(|(n, _)| n.clone()).collect();
        let kind = block
            .as_ref()
            .map_or_else(|| el.type_name.clone(), |b| b.kind.clone());
        let presses = el.type_name == "Button" || own.contains("press");
        let id = el.id.clone();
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
            ui.label(RichText::new("Блок из другого файла: его правят там").color(MUTED));
            return;
        }
        let found = super::args_card::known(&src, &open.dir);
        ui.add_space(GAP_M);
        let mut card = Card::new(&own);
        if let Some(o) = self.open.as_mut() {
            Card::section(ui, "Что делает", |ui| {
                card.does_rows(ui, &mut o.typing_arg, &path, &kind, &own_mods, &found);
            });
        }
        if presses {
            Card::section(ui, "Действия", |ui| {
                self.action_rows(ui, &path, pos)
            });
        }
        if let Some(o) = self.open.as_mut() {
            Card::section(ui, "Клавиша", |ui| {
                card.hotkey_rows(ui, &mut o.typing_arg, &path, &own_mods);
            });
            Card::section(ui, "Подсказка", |ui| {
                card.tip_rows(ui, &mut o.typing_arg, &path, &own_mods);
            });
            Card::section(ui, "Озвучка", |ui| {
                card.speech_rows(ui, &mut o.typing_arg, &path, &own_mods);
            });
        }
        if presses && let Some(o) = self.open.as_mut() {
            Card::section(ui, "Нажатие", |ui| {
                card.press_rows(ui, &mut o.typing_arg, &path, &own_mods);
            });
        }
        let sounds =
            super::behaviour_card::sound_choices(self.open.as_ref().map(|o| o.dir.as_path()));
        Card::section(ui, "Звук", |ui| card.sound_rows(ui, &own_mods, &sounds));
        if let Some(o) = self.open.as_mut() {
            Card::section(ui, "Мышь", |ui| {
                card.mouse_rows(ui, &mut o.typing_arg, &path, &own_mods, id.as_deref());
            });
        }
        // Что блок шлёт скрипту экрана (Вз.7): строки Luau, которые можно скопировать.
        let heard: Vec<&'static str> = id
            .as_deref()
            .and_then(|i| {
                self.open
                    .as_ref()?
                    .screen
                    .as_ref()?
                    .facts()
                    .elements
                    .into_iter()
                    .find(|e| e.id == i)
                    .map(|e| e.events)
            })
            .unwrap_or_default();
        Card::section(ui, "Скрипту слышно", |ui| {
            heard_rows(ui, id.as_deref(), &heard)
        });
        Card::section(ui, "Доступ", |ui| {
            let mut off = disabled;
            if ui
                .checkbox(&mut off, "Выключен")
                .on_hover_text(".disabled(): виден бледным, не нажимается и не берёт фокус")
                .changed()
            {
                card.edits.push((
                    if off {
                        Edit::Set("disabled", String::new())
                    } else {
                        Edit::Remove("disabled")
                    },
                    true,
                ));
            }
        });
        if !problems.is_empty() {
            ui.add_space(GAP_L);
            heading(ui, "ОТЛАДЧИК");
            for p in problems {
                ui.label(RichText::new(p).small().color(WARN));
            }
        }
        for (edit, now) in card.edits {
            if now {
                if let Some(o) = self.open.as_mut() {
                    o.pending = None;
                }
                self.apply(&edit, pos);
            } else if let Some(o) = self.open.as_mut() {
                o.pending = Some((edit, pos, Instant::now()));
            }
        }
    }

    /// Действия при нажатии (И.11и): по порядку (выше, ниже, убрать), «+ Действие» —
    /// команды движка (открыть экран, назад, спрятать, выйти, язык, тема, в консоль),
    /// функции скриптов `.luau` рядом с экраном и новая функция (дописывается в скрипт).
    fn action_rows(&mut self, ui: &mut Ui, path: &[usize], pos: reyvec_ui::Pos) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(el) = open.screen.as_ref().and_then(|s| s.element(path)) else {
            return;
        };
        let actions = crate::editor::ui_screens::actions::action_texts(&open.src, el);
        let names: Vec<String> = open
            .screen
            .as_ref()
            .map(|s| s.names().map(str::to_owned).collect())
            .unwrap_or_default();
        // Другие файлы экранов рядом (витрина UI): `open("kalkulyator.rui")`.
        let others: Vec<String> = super::files::rui_files(&open.dir)
            .into_iter()
            .filter(|f| *f != open.file)
            .collect();
        let functions = open.functions.clone();
        let mut list = actions.clone();
        let mut new_fn = None;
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
                    if named_icon(ui, "x", SMALL_ICON, "Убрать действие", "", true).clicked()
                    {
                        list.remove(i);
                        change = Some(list.clone());
                    }
                    if named_icon(
                        ui,
                        "arrow-down",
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
                    if named_icon(ui, "arrow-up", SMALL_ICON, "Раньше", "", i > 0).clicked() {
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
                if !others.is_empty() {
                    ui.separator();
                    ui.label(RichText::new("Другие файлы").small().color(TEXT_DIM));
                    for f in &others {
                        if ui
                            .button(f.as_str())
                            .on_hover_text(format!(
                                "open(\"{f}\"): первый экран того файла; «Назад» с него вернёт сюда"
                            ))
                            .clicked()
                        {
                            add = Some(format!("open(\"{f}\")"));
                        }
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

/// Строки «Скрипту слышно» (Вз.7): что блок с `.id` шлёт скрипту экрана и как это
/// поймать в Luau; щелчок копирует строку.
fn heard_rows(ui: &mut Ui, id: Option<&str>, events: &[&str]) {
    let Some(id) = id else {
        ui.label(
            RichText::new("Скрипт слышит только блоки с именем: впишите «Имя» в «Что делает».")
                .small()
                .color(MUTED),
        );
        return;
    };
    if events.is_empty() {
        ui.label(
            RichText::new("Блок не ловит мышь: скрипту от него ничего не приходит.")
                .small()
                .color(MUTED),
        );
        return;
    }
    for ev in events {
        let (args, about) = match *ev {
            "click" => ("row", "нажали"),
            "change" => ("value, row", "значение поменялось"),
            "submit" => ("text, row", "в поле нажали Enter"),
            "drop" => ("what, row", "на блок бросили"),
            "hover" => ("row", "мышь пришла на блок"),
            "leave" => ("row", "мышь ушла с блока"),
            "hold" => ("row", "держат нажатым полсекунды"),
            _ => ("row", ""),
        };
        let line = format!("ui.on_{ev}(\"{id}\", function({args}) end)");
        ui.horizontal(|ui| {
            let r = ui
                .add(
                    egui::Button::new(RichText::new(line.as_str()).monospace().small())
                        .frame(false),
                )
                .on_hover_text("Щелчок — скопировать строку для скрипта экрана");
            if r.clicked() {
                ui.ctx().copy_text(line.clone());
            }
            ui.label(RichText::new(about).small().color(MUTED));
        });
    }
}
