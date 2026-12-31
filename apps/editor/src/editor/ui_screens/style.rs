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
            Edit::StateSet(state, name, args) => {
                reyvec_ui::edit::set_state_modifier(&text, pos.line, pos.column, state, name, args)
            }
            Edit::StateRemove(state, name) => {
                reyvec_ui::edit::remove_state_modifier(&text, pos.line, pos.column, state, name)
            }
            Edit::StateRename(old, new) => {
                reyvec_ui::edit::rename_state(&text, pos.line, pos.column, old, new)
            }
            Edit::StateDrop(state) => {
                reyvec_ui::edit::remove_state(&text, pos.line, pos.column, state)
            }
            Edit::Arg(name, value) => {
                reyvec_ui::edit::set_named_arg(&text, pos.line, pos.column, name, value.as_deref())
            }
            Edit::Head(kind, path) => {
                Ok(super::theme_table::set_head(&text, kind, path.as_deref()))
            }
            Edit::Wrap(head) => reyvec_ui::edit::wrap_block(&text, pos.line, pos.column, head),
            Edit::Unwrap(i) => {
                let w = reyvec_ui::edit::wraps(&text, pos.line, pos.column);
                let w = w.get(*i).ok_or("условия вокруг блока уже нет")?;
                reyvec_ui::edit::unwrap_block(&text, w)
            }
            Edit::WrapHead(i, head) => {
                let w = reyvec_ui::edit::wraps(&text, pos.line, pos.column);
                let w = w.get(*i).ok_or("условия вокруг блока уже нет")?;
                Ok(reyvec_ui::edit::set_wrap_head(&text, w, head))
            }
            Edit::First(value) => {
                reyvec_ui::edit::set_first_arg(&text, pos.line, pos.column, value)
            }
            Edit::Kind(to) => set_kind(&text, pos, to),
            Edit::Actions(list) => {
                crate::editor::ui_screens::actions::set_actions(&text, pos.line, pos.column, list)
            }
        })
}

/// Виды раскладки, которые меняются друг на друга (Ир.7).
pub(super) const LAYOUT_KINDS: [&str; 4] = ["Stack", "Grid", "Column", "Row"];

/// Другой вид раскладки блока (Ир.7): слово блока меняется, дети и модификаторы
/// остаются. Уходит то, чего у нового вида нет (столбцы сетки; у стопки — промежуток и
/// `justify`), сетка без столбцов получает `columns: 2`.
pub(super) fn set_kind(src: &str, pos: reyvec_ui::Pos, to: &str) -> Result<String, String> {
    let (l, c) = (pos.line, pos.column);
    let block = reyvec_ui::edit::block_at(src, l, c).ok_or("блок не найден в файле")?;
    let from = block.kind.as_str();
    if from == to {
        return Ok(src.to_owned());
    }
    if !LAYOUT_KINDS.contains(&from) || !LAYOUT_KINDS.contains(&to) {
        return Err(format!("{from} не меняется на {to}"));
    }
    // Место слова: строка `l`, столбец `c` (буквы, с 1).
    let line_at = src
        .split_inclusive('\n')
        .take(l.saturating_sub(1) as usize)
        .map(str::len)
        .sum::<usize>();
    let at = line_at
        + src[line_at..]
            .char_indices()
            .nth(c.saturating_sub(1) as usize)
            .map_or(0, |(i, _)| i);
    if !src[at..].starts_with(from) {
        return Err("блок не найден в файле".into());
    }
    let mut t = src.to_owned();
    t.replace_range(at..at + from.len(), to);
    let arg = reyvec_ui::edit::set_named_arg;
    if from == "Grid" {
        t = arg(&t, l, c, "columns", None)?;
        t = arg(&t, l, c, "cell", None)?;
    }
    if to == "Grid" {
        t = arg(&t, l, c, "columns", Some("2"))?;
    }
    if to == "Stack" {
        t = reyvec_ui::edit::remove_modifier(&t, l, c, "spacing")?;
        t = arg(&t, l, c, "spacing", None)?;
        t = arg(&t, l, c, "justify", None)?;
    }
    // `Row()` без значений — просто `Row`.
    let word_end = at + to.len();
    if t[word_end..].starts_with("()") {
        t.replace_range(word_end..word_end + 2, "");
    }
    Ok(t)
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
                if self.mode == Mode::Motion {
                    self.motion_props(ui);
                } else if table {
                    self.theme_props(ui);
                } else {
                    self.block_props(ui);
                }
            });
    }

    /// Свойства выбранного блока.
    pub(super) fn block_props(&mut self, ui: &mut Ui) {
        let canvas = self
            .open
            .as_ref()
            .is_some_and(|o| o.selected.as_deref() == Some(&[][..]));
        let shown = self.about(ui);
        // Строка значков правки блока («Отменить» — общая кнопка в верхней полосе окна).
        // Холст: копии, переноса, стиля и детали у корня нет.
        if shown && !canvas {
            ui.horizontal(|ui| self.block_buttons(ui));
        }
        if shown {
            ui.add_space(GAP_M);
            // Вкладки «Вид» и «Откуда» (СП.1) вместо одного длинного списка.
            let tabs: &[(StyleTab, &str)] = if canvas {
                &[(StyleTab::Look, "Вид"), (StyleTab::Origins, "Откуда")]
            } else {
                &[
                    (StyleTab::Look, "Вид"),
                    (StyleTab::States, "Состояния"),
                    (StyleTab::Origins, "Откуда"),
                ]
            };
            segmented(ui, &mut self.style_tab, tabs);
            // Выбрано несколько (раунд 10): правка вида идёт всем того же вида.
            if let Some(o) = self.open.as_ref()
                && let Some(s) = o.screen.as_ref()
                && let Some(main) = o.selected.as_ref().and_then(|p| s.element(p))
            {
                let same = o
                    .also
                    .iter()
                    .filter_map(|p| s.element(p))
                    .filter(|e| e.type_name == main.type_name)
                    .count();
                if same > 0 {
                    ui.label(
                        RichText::new(format!(
                            "Выбрано блоков {}: {} — оформление правится у всех сразу",
                            same + 1,
                            main.type_name
                        ))
                        .small()
                        .color(ACCENT),
                    );
                }
            }
            match self.style_tab {
                StyleTab::Look => {
                    self.edit_card(ui);
                    if !canvas {
                        self.translations(ui);
                        ui.add_space(GAP_M);
                        // Обе кнопки в одну строку, пока ни одна не спрашивает имя.
                        if self.style_name.is_none() && self.piece_name.is_none() {
                            ui.horizontal_wrapped(|ui| {
                                self.style_from_block(ui);
                                self.piece_from_block(ui);
                            });
                        } else {
                            self.style_from_block(ui);
                            self.piece_from_block(ui);
                        }
                    }
                }
                StyleTab::States if !canvas => self.states_card(ui),
                StyleTab::States => self.edit_card(ui),
                StyleTab::Origins => {
                    self.origins(ui);
                    self.block_styles(ui);
                }
            }
        }
        // Холст показывает блок в правимом состоянии (СП.3), только пока вкладка открыта.
        self.sync_shown_state();
    }

    /// «Настройки»: в каком окне, теме и языке смотреть экран и что позади.
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        heading(ui, "НАСТРОЙКИ ПРОСМОТРА");
        let now_size = self.frame_size();
        let (frame, custom, level, sizes_open) = (
            &mut self.frame,
            &mut self.custom_frame,
            &mut self.level_behind,
            &mut self.sizes_open,
        );
        let screen = self.open.as_mut().and_then(|o| o.screen.as_mut());
        const FIELD: f32 = 200.0;
        egui::Grid::new("ui-settings")
            .num_columns(2)
            .spacing([GAP_L, GAP_M])
            .show(ui, |ui| {
                ui.label("Окно игры").on_hover_text(
                    "Как экран выглядит в окне такого размера. Раскладка та же, что в игре",
                );
                // Первая строка — свой размер числами, вторая — готовые размеры.
                ui.horizontal(|ui| {
                    let [mut w, mut h] = now_size.unwrap_or([1920.0, 1080.0]);
                    let auto = now_size.is_none();
                    let field = |ui: &mut Ui, v: &mut f32, hint: &str| {
                        ui.add(
                            egui::DragValue::new(v)
                                .range(320.0..=7680.0)
                                .speed(4.0)
                                .max_decimals(0)
                                .custom_formatter(move |n, _| {
                                    if auto {
                                        "авто".into()
                                    } else {
                                        format!("{n:.0}")
                                    }
                                }),
                        )
                        .on_hover_text(hint)
                    };
                    let a = field(ui, &mut w, "Ширина окна игры, пиксели");
                    ui.label(RichText::new("×").color(MUTED));
                    let b = field(ui, &mut h, "Высота окна игры, пиксели");
                    if (a.changed() || b.changed()) && w >= 320.0 && h >= 320.0 {
                        let size = [w.round(), h.round()];
                        match FRAMES.iter().position(|(_, s)| *s == Some(size)) {
                            Some(i) => {
                                *frame = i;
                                *custom = None;
                            }
                            None => *custom = Some(size),
                        }
                    }
                });
                ui.end_row();
                ui.label("");
                let shown = match custom {
                    Some([w, h]) => format!("Своё — {w:.0}×{h:.0}"),
                    None => FRAMES[*frame].0.to_owned(),
                };
                crate::editor::widgets::combo("ui-settings-frame")
                    .width(FIELD)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in FRAMES.iter().enumerate() {
                            if ui
                                .selectable_label(custom.is_none() && *frame == i, *name)
                                .clicked()
                            {
                                *frame = i;
                                *custom = None;
                            }
                        }
                    });
                ui.end_row();
                ui.label("");
                ui.toggle_value(sizes_open, "Все размеры…")
                    .on_hover_text("Экран сразу во всех размерах окна: где что не влезло");
                ui.end_row();
                if let Some(screen) = screen {
                    // Тема и язык: как экран выглядит в других темах и как помещаются слова.
                    let themes: Vec<String> =
                        screen.themes().iter().map(|t| (*t).to_owned()).collect();
                    if themes.len() > 1 {
                        let now = screen.theme().unwrap_or("—").to_owned();
                        ui.label("Тема");
                        let mut pick = None;
                        crate::editor::widgets::combo("ui-settings-theme")
                            .width(FIELD)
                            .selected_text(now.as_str())
                            .show_ui(ui, |ui| {
                                for t in &themes {
                                    if ui.selectable_label(*t == now, t.as_str()).clicked() {
                                        pick = Some(t.clone());
                                    }
                                }
                            });
                        if let Some(t) = pick {
                            let _ = screen.set_theme(&t);
                        }
                        ui.end_row();
                    }
                    let langs: Vec<(String, String)> = screen
                        .languages()
                        .map(|(c, n)| (c.to_owned(), n.to_owned()))
                        .collect();
                    if langs.len() > 1 {
                        let now = screen.lang().to_owned();
                        let now_name = langs
                            .iter()
                            .find(|(c, _)| *c == now)
                            .map_or(now.clone(), |(_, n)| n.clone());
                        ui.label("Язык");
                        let mut pick = None;
                        crate::editor::widgets::combo("ui-settings-lang")
                            .width(FIELD)
                            .selected_text(now_name)
                            .show_ui(ui, |ui| {
                                for (code, name) in &langs {
                                    if ui.selectable_label(*code == now, name.as_str()).clicked() {
                                        pick = Some(code.clone());
                                    }
                                }
                            });
                        if let Some(code) = pick {
                            let _ = screen.set_lang(&code);
                        }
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

    /// Размер окна игры для просмотра: свой или из списка; `None` — по окну редактора.
    pub(super) fn frame_size(&self) -> Option<[f32; 2]> {
        self.custom_frame.or(FRAMES[self.frame].1)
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
        let name = if path.is_empty() {
            format!("Холст «{}»", el.type_name)
        } else {
            title(el, screen, path)
        };
        ui.label(RichText::new(name).size(FONT_HEADING).color(Color32::WHITE));
        // Всё остальное о блоке — одной бледной строкой (СП.1): файл, место и размер,
        // нажатие, связь. Имя, классы и текст уже в заголовке.
        let file = screen.file_name(usize::from(el.pos.file)).unwrap_or("?");
        let mut parts = vec![format!("{file}, строка {}", el.pos.line)];
        match screen.block_rect(path) {
            Some(r) => {
                let k = points_per_px(screen);
                parts.push(format!(
                    "{:.0}, {:.0} · {:.0} × {:.0}",
                    r[0] * k,
                    r[1] * k,
                    (r[2] - r[0]) * k,
                    (r[3] - r[1]) * k
                ));
            }
            None => parts.push("не виден".into()),
        }
        if !el.actions.is_empty() {
            let acts: Vec<String> = el
                .actions
                .iter()
                .map(|a| format!("{}({})", a.name, a.args.len()))
                .collect();
            parts.push(format!("нажатие: {}", acts.join(", ")));
        }
        if let Some(b) = &el.bind {
            parts.push(format!("связь: ${}", b.path));
        }
        ui.label(RichText::new(parts.join(" · ")).small().color(MUTED));
        ui.add_space(GAP_M);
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

/// Переключатель из нескольких кнопок в одной плашке (СП.1), как «Вид / Откуда».
pub(super) fn segmented<T: Copy + PartialEq>(ui: &mut Ui, now: &mut T, items: &[(T, &str)]) {
    egui::Frame::new()
        .fill(RAISED)
        .corner_radius(RADIUS_M)
        .inner_margin(3.0)
        .show(ui, |ui| {
            let w = (ui.available_width() - 4.0 * (items.len() as f32 - 1.0)) / items.len() as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (value, label) in items {
                    let on = *now == *value;
                    let text = RichText::new(*label).color(if on { Color32::WHITE } else { MUTED });
                    let b = egui::Button::new(text)
                        .fill(if on { HOVER } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(RADIUS_S)
                        .min_size(vec2(w, 24.0));
                    if ui.add(b).clicked() {
                        *now = *value;
                    }
                }
            });
        });
}
