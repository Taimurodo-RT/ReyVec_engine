//! Правая вкладка «Стиль»: свойства блока, «откуда взялось», настройки просмотра.

use super::*;

/// Блок файла под мышью: надпись кнопки — это сама кнопка.
/// Текст файла после правок `edits` блока на месте `pos`.
pub(super) fn edit_text(src: &str, edits: &[Edit], pos: reyvec_ui::Pos) -> Result<String, String> {
    edits
        .iter()
        .try_fold(src.to_owned(), |text, edit| match edit {
            Edit::Set(name, args) => {
                reyvec_ui::edit::set_modifier(&text, pos.line, pos.column, name, args)
            }
            Edit::Remove(name) => {
                reyvec_ui::edit::remove_modifier(&text, pos.line, pos.column, name)
            }
            Edit::Text(t) => reyvec_ui::edit::set_text(&text, pos.line, pos.column, t),
            Edit::Size(w, h) => set_size(&text, pos, *w, *h),
            Edit::Actions(list) => {
                crate::editor::ui_screens::actions::set_actions(&text, pos.line, pos.column, list)
            }
        })
}

/// Новый размер блока в тексте файла: свой `.size(ш, в)` правится (и свои `.width` /
/// `.height` той же стороны, которые перебили бы его, убираются), без него — `.width`
/// и `.height`.
pub(super) fn set_size(
    src: &str,
    pos: reyvec_ui::Pos,
    w: Option<f32>,
    h: Option<f32>,
) -> Result<String, String> {
    let (l, c) = (pos.line, pos.column);
    let block = reyvec_ui::edit::block_at(src, l, c).ok_or("блок не найден в файле")?;
    let size = block
        .mods
        .iter()
        .rev()
        .find(|m| m.name == "size" && !m.inner)
        .and_then(|m| m.args.clone())
        .map(|r| src[r].to_owned());
    let num = reyvec_ui::edit::number;
    let Some(old) = size else {
        let mut t = src.to_owned();
        if let Some(w) = w {
            t = reyvec_ui::edit::set_modifier(&t, l, c, "width", &num(w))?;
        }
        if let Some(h) = h {
            t = reyvec_ui::edit::set_modifier(&t, l, c, "height", &num(h))?;
        }
        return Ok(t);
    };
    let mut parts = old.split(',').map(|p| p.trim().to_owned());
    let ow = parts.next().unwrap_or_default();
    let oh = parts.next().unwrap_or_else(|| ow.clone());
    let args = format!("{}, {}", w.map_or(ow, num), h.map_or(oh, num));
    let mut t = reyvec_ui::edit::set_modifier(src, l, c, "size", &args)?;
    if w.is_some() {
        t = reyvec_ui::edit::remove_modifier(&t, l, c, "width")?;
    }
    if h.is_some() {
        t = reyvec_ui::edit::remove_modifier(&t, l, c, "height")?;
    }
    Ok(t)
}

impl UiScreens {
    /// Правая панель «Стиль»: свойства выбранного блока (настройки просмотра — под
    /// шестерёнкой в строке вкладок, И.11н).
    pub(crate) fn props(&mut self, ui: &mut Ui) {
        let table = self.theme_table();
        egui::ScrollArea::vertical()
            .id_salt("ui-props")
            .auto_shrink(false)
            .show(ui, |ui| {
                if table {
                    self.theme_props(ui);
                } else {
                    self.block_props(ui);
                }
            });
    }

    /// Свойства выбранного блока.
    pub(super) fn block_props(&mut self, ui: &mut Ui) {
        // «Отменить» видно и без выбранного блока: после «Убрать» выбора уже нет.
        if let Some(open) = self.open.as_ref() {
            let can = open.steps.can_undo();
            if named_icon(
                ui,
                "undo-2",
                ICON,
                "Отменить",
                "Вернуть файл, каким он был до последней правки отсюда",
                can,
            )
            .clicked()
            {
                self.undo();
            }
            ui.add_space(GAP_M);
        }
        if self.about(ui) {
            self.block_buttons(ui);
            self.edit_card(ui);
            self.translations(ui);
            self.style_from_block(ui);
            self.piece_from_block(ui);
            self.origins(ui);
        }
        self.theme_and_styles(ui);
    }

    /// «Настройки»: в каком окне, теме и языке смотреть экран и что позади.
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        heading(ui, "НАСТРОЙКИ ПРОСМОТРА");
        let (frame, level, sizes_open) = (
            &mut self.frame,
            &mut self.level_behind,
            &mut self.sizes_open,
        );
        let screen = self.open.as_mut().and_then(|o| o.screen.as_mut());
        egui::Grid::new("ui-settings")
            .num_columns(2)
            .spacing([GAP_L, GAP_M])
            .show(ui, |ui| {
                ui.label("Окно игры");
                egui::ComboBox::from_id_salt("ui_frame")
                    .selected_text(FRAMES[*frame].0)
                    .width(200.0)
                    .height(400.0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in FRAMES.iter().enumerate() {
                            ui.selectable_value(frame, i, *name);
                        }
                    })
                    .response
                    .on_hover_text(
                        "Как экран выглядит в окне такого размера. Раскладка та же, что в игре",
                    );
                ui.end_row();
                ui.label("");
                ui.toggle_value(sizes_open, "Все размеры…")
                    .on_hover_text("Экран сразу во всех размерах окна: где что не влезло");
                ui.end_row();
                if let Some(screen) = screen {
                    // Тема и язык: как экран выглядит в других темах и как помещаются слова.
                    let themes: Vec<String> =
                        screen.themes().iter().map(|t| (*t).to_owned()).collect();
                    if !themes.is_empty() {
                        let now = screen.theme().unwrap_or("—").to_owned();
                        ui.label("Тема");
                        egui::ComboBox::from_id_salt("ui-theme")
                            .selected_text(now.as_str())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for t in &themes {
                                    if ui.selectable_label(*t == now, t.as_str()).clicked() {
                                        let _ = screen.set_theme(t);
                                    }
                                }
                            });
                        ui.end_row();
                    }
                    let langs: Vec<(String, String)> = screen
                        .languages()
                        .map(|(c, n)| (c.to_owned(), n.to_owned()))
                        .collect();
                    if langs.len() > 1 {
                        let now = screen.lang().to_owned();
                        let label = langs
                            .iter()
                            .find(|(c, _)| *c == now)
                            .map_or(now.clone(), |(_, n)| n.clone());
                        ui.label("Язык");
                        egui::ComboBox::from_id_salt("ui-lang")
                            .selected_text(label)
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for (code, name) in &langs {
                                    if ui.selectable_label(*code == now, name.as_str()).clicked() {
                                        let _ = screen.set_lang(code);
                                    }
                                }
                            });
                        ui.end_row();
                    }
                }
                ui.label("Позади");
                ui.checkbox(level, "Уровень").on_hover_text(
                    "Показать экран поверх открытого уровня, как в игре. Без галочки — \
                     ровный фон",
                );
                ui.end_row();
                ui.label("Данные игры");
                ui.toggle_value(&mut self.sample_open, "Пример…")
                    .on_hover_text(
                        "Здоровье, монеты, предметы сумки и другие значения, которые в игре даёт \
                     игра: здесь их пример, чтобы экран выглядел как в игре",
                    );
                ui.end_row();
            });
        self.screen_head_settings(ui);
    }

    /// Что за блок: имя, файл, место, классы. `false` — блок не выбран.
    pub(super) fn about(&self, ui: &mut Ui) -> bool {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return false;
        };
        let Some(screen) = open.screen.as_ref() else {
            return false;
        };
        let Some(path) = &open.selected else {
            ui.label(RichText::new("Щёлкните блок на экране или в дереве слева.").color(TEXT_DIM));
            return false;
        };
        let Some(el) = screen.element(path) else {
            return false;
        };
        ui.label(
            RichText::new(title(el, screen, path))
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        let file = screen.file_name(usize::from(el.pos.file)).unwrap_or("?");
        ui.label(
            RichText::new(format!("{file}, строка {}", el.pos.line))
                .small()
                .color(MUTED),
        );
        ui.add_space(GAP_L);
        let row = |ui: &mut Ui, name: &str, value: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).color(MUTED));
                ui.label(RichText::new(value).color(TEXT));
            });
        };
        if let Some(r) = screen.block_rect(path) {
            let scale = 1080.0 / screen_height(screen);
            row(
                ui,
                "Место и размер:",
                format!(
                    "{:.0}, {:.0} — {:.0} × {:.0}",
                    r[0] * scale,
                    r[1] * scale,
                    (r[2] - r[0]) * scale,
                    (r[3] - r[1]) * scale
                ),
            );
        } else {
            row(ui, "На экране:", "не виден".into());
        }
        if !el.classes.is_empty() {
            row(ui, "Классы:", el.classes.join(", "));
        }
        if let Some(id) = &el.id {
            row(ui, "Имя (.id):", id.clone());
        }
        if let Kind::Text(_) = &el.kind
            && let Some(t) = screen.text_inside(path)
        {
            row(ui, "Текст:", format!("«{t}»"));
        }
        if !el.actions.is_empty() {
            let acts: Vec<String> = el
                .actions
                .iter()
                .map(|a| format!("{}({})", a.name, a.args.len()))
                .collect();
            row(ui, "Нажатие:", acts.join(", "));
        }
        if let Some(b) = &el.bind {
            row(ui, "Связь:", format!("${}", b.path));
        }
        true
    }

    /// «Откуда взялось»: каждое свойство и его источник, перебитые зачёркнуты.
    pub(super) fn origins(&self, ui: &mut Ui) {
        let Some(el) = self
            .open
            .as_ref()
            .and_then(|o| o.screen.as_ref()?.element(o.selected.as_ref()?))
        else {
            return;
        };
        ui.add_space(GAP_L);
        heading(ui, "ОТКУДА ВЗЯЛОСЬ");
        ui.ctx().request_repaint_after(SETTLE);
        if el.origins.is_empty() {
            ui.label(RichText::new("Свойств нет: всё как у блока по умолчанию.").color(MUTED));
        }
        // Последний источник победил: он сверху.
        let mut seen = HashSet::new();
        for (name, from) in el.origins.iter().rev() {
            let won = seen.insert(name.clone());
            let color = if won { TEXT } else { MUTED };
            ui.horizontal_wrapped(|ui| {
                let mut n = RichText::new(format!(".{name}")).monospace().color(color);
                if !won {
                    n = n.strikethrough();
                }
                ui.label(n);
                ui.label(RichText::new(from).small().color(MUTED));
            });
        }
    }

    /// «Копия», «Выше», «Ниже», «Убрать» у выбранного блока.
    pub(super) fn block_buttons(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.clone()) else {
            return;
        };
        if inside_button(screen, &path) {
            return;
        }
        let sibling = |d: isize| {
            let (last, parent) = path.split_last()?;
            let i = last.checked_add_signed(d)?;
            let mut p = parent.to_vec();
            p.push(i);
            screen.element(&p).map(|e| (e.pos.line, e.pos.column))
        };
        let (up, down) = (sibling(-1), sibling(1));
        let mut ops = Vec::new();
        ui.horizontal_wrapped(|ui| {
            if named_icon(
                ui,
                "copy",
                ICON,
                "Копия",
                "Такой же блок сразу после этого",
                true,
            )
            .clicked()
            {
                ops.push(Op::Duplicate(path.clone()));
            }
            if named_icon(
                ui,
                "arrow-up",
                ICON,
                "Выше",
                "Поменять местами с блоком перед ним",
                up.is_some(),
            )
            .clicked()
                && let Some((l, c)) = up
            {
                ops.push(Op::Move(path.clone(), Place::Before(l, c)));
            }
            if named_icon(
                ui,
                "arrow-down",
                ICON,
                "Ниже",
                "Поменять местами с блоком после него",
                down.is_some(),
            )
            .clicked()
                && let Some((l, c)) = down
            {
                ops.push(Op::Move(path.clone(), Place::After(l, c)));
            }
            if named_icon(
                ui,
                "trash",
                ICON,
                "Убрать",
                "Убрать блок со всем, что внутри (можно отменить)",
                true,
            )
            .clicked()
            {
                ops.push(Op::Remove(path.clone()));
            }
        });
        ui.add_space(GAP_M);
        self.run(ops);
    }
}
