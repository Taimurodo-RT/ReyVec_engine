//! Середина проводника: плитки и список, подписи, переименование на месте, миниатюры.

use super::*;
use crate::editor::labels::Stage;

impl Explorer {
    /// Плитки или список файлов открытой папки.
    pub(super) fn files(&mut self, ui: &mut Ui, busy: &Busy, per_row: usize) {
        let full = ui.max_rect();
        let now = ui.input(|i| i.time);
        // Пустое место: щелчок снимает выбор, правая кнопка — меню папки, тянуть мышью —
        // рамка выделения (с Ctrl — добавить к выбранному).
        let bg = ui.interact(
            full,
            egui::Id::unique("explorer-bg"),
            Sense::click_and_drag(),
        );
        if bg.clicked() {
            self.selected.clear();
            self.renaming = None;
        }
        if bg.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = bg.interact_pointer_pos()
        {
            let keep = if ui.input(|i| i.modifiers.command) {
                self.selected.clone()
            } else {
                Vec::new()
            };
            self.band = Some((at, keep));
            self.renaming = None;
        }
        if !bg.dragged() {
            self.band = None;
        }
        let band = self.band.as_ref().and_then(|(from, keep)| {
            let to = ui.input(|i| i.pointer.latest_pos())?;
            Some((Rect::from_two_pos(*from, to), keep.clone()))
        });
        let mut rects: Vec<(PathBuf, Rect)> = Vec::new();
        menu::show(&bg, |m| self.folder_menu(m, busy));
        if self.items.is_empty() {
            let text = if self.waiting_for_refs() {
                "Ищу ссылки по проекту…"
            } else if self.filter.active() {
                "Под фильтр ничего не подходит. «×» рядом с «Фильтр» — снять его"
            } else if self.label_view.is_some() {
                "С этой меткой файлов больше нет"
            } else if self.search.trim().is_empty() {
                "Папка пуста. «Создать» — новая папка или ассет"
            } else {
                "Ничего не нашлось"
            };
            ui.label(RichText::new(text).color(MUTED));
            return;
        }
        if self.label_view.is_some() {
            ui.label(
                RichText::new(format!(
                    "{} — файлы из всех папок проекта: {}",
                    self.dir_title(),
                    self.items.len()
                ))
                .color(MUTED),
            );
            ui.add_space(GAP_M);
        } else if !self.search.trim().is_empty() {
            ui.label(
                RichText::new(format!(
                    "Найдено в «{}» и вложенных папках: {}",
                    self.dir_title(),
                    self.items.len()
                ))
                .color(MUTED),
            );
            ui.add_space(GAP_M);
        }
        let mut clicked: Option<(PathBuf, Modifiers)> = None;
        let mut opened: Option<PathBuf> = None;
        let mut drop: Option<(Vec<PathBuf>, PathBuf)> = None;
        let mut rename_done: Option<(PathBuf, String)> = None;
        let scroll_to = std::mem::take(&mut self.scroll_to);
        let items = self.items.clone();
        let list = self.view == ViewKind::List;
        if list {
            self.list_header(ui);
        }
        egui::ScrollArea::vertical()
            .id_salt(("explorer-files", list))
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut body = |ui: &mut Ui| {
                    for item in &items {
                        let selected = self.selected.contains(&item.path);
                        let pic = item
                            .has_thumb()
                            .then(|| self.thumbs.get(&item.path, now, false))
                            .flatten();
                        let marks = self.marks(&item.path);
                        let stage = self.stage(&item.path);
                        let renaming = self.renaming_text(&item.path);
                        let r = if list {
                            row(ui, item, selected, renaming, pic, &marks, stage)
                        } else {
                            tile(ui, item, selected, renaming, pic, &marks, stage)
                        };
                        let (r, edit) = r;
                        if let Some(edit) = edit {
                            self.rename_field(ui, &edit, &item.path, &mut rename_done);
                        }
                        if scroll_to && selected {
                            r.scroll_to_me(None);
                        }
                        rects.push((item.path.clone(), r.rect));
                        // Тащить: выбранные (или только этот, если он не выбран).
                        if r.dragged() {
                            let pack = if selected {
                                self.selected.clone()
                            } else {
                                vec![item.path.clone()]
                            };
                            r.dnd_set_drag_payload(Dragged(pack));
                        }
                        if item.folder {
                            drop_target(&r, ui);
                            if let Some(d) = r.dnd_release_payload::<Dragged>()
                                && !d.0.contains(&item.path)
                            {
                                drop = Some((d.0.clone(), item.path.clone()));
                            }
                        }
                        if r.double_clicked() {
                            opened = Some(item.path.clone());
                        } else if r.clicked() {
                            clicked = Some((item.path.clone(), ui.input(|i| i.modifiers)));
                        }
                        if menu::right_clicked(&r) && !selected {
                            clicked = Some((item.path.clone(), Modifiers::NONE));
                        }
                        let tip = format!("{}\n{}", item.name, capital(item.kind));
                        let r = r.on_hover_text(tip);
                        menu::show(&r, |m| self.item_menu(m, item, busy));
                    }
                };
                if list {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    body(ui);
                } else {
                    let w = ui.available_width();
                    let n = ((w + GAP_XL) / (TILE.x + GAP_XL)).floor().max(1.0) as usize;
                    if n != per_row {
                        ui.data_mut(|d| d.insert_temp(egui::Id::unique("explorer-per-row"), n));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(GAP_XL, GAP_XL);
                        body(ui);
                    });
                }
            });
        #[cfg(test)]
        {
            self.shown = rects.clone();
        }
        if let Some((rect, keep)) = band {
            let p = ui.painter();
            p.rect_filled(rect, 2, SELECT.gamma_multiply(0.12));
            p.rect_stroke(rect, 2, Stroke::new(LINE, SELECT), egui::StrokeKind::Inside);
            let mut picked = keep;
            for (path, r) in rects {
                if r.intersects(rect) && !picked.contains(&path) {
                    picked.push(path);
                }
            }
            self.anchor = picked.last().cloned();
            self.selected = picked;
        }
        if let Some((path, name)) = rename_done {
            self.rename(path, name, busy);
        }
        if let Some((items, dir)) = drop.or(self.pending_drop.take()) {
            self.move_into(items, &dir, busy);
        }
        if let Some(p) = opened {
            self.selected = vec![p.clone()];
            self.open_item(&p);
        } else if let Some((p, m)) = clicked {
            self.select_click(&p, m);
            self.renaming = None;
        }
    }

    pub(super) fn renaming_text(&self, path: &Path) -> bool {
        matches!(&self.renaming, Some((p, _, _)) if p == path)
    }

    /// Поле нового имени поверх подписи файла.
    pub(super) fn rename_field(
        &mut self,
        ui: &mut Ui,
        rect: &Rect,
        path: &Path,
        done: &mut Option<(PathBuf, String)>,
    ) {
        let Some((_, text, first)) = self.renaming.as_mut() else {
            return;
        };
        let id = egui::Id::unique("explorer-rename");
        // Своя дочерняя область поверх подписи: `ui.put` сдвинул бы раскладку плиток, и
        // плитки после переименуемой съезжали на новый ряд.
        let mut over = ui.new_child(egui::UiBuilder::new().max_rect(*rect));
        let edit = over.put(
            *rect,
            crate::editor::widgets::line(text)
                .id(id)
                .font(FontId::proportional(FONT_SMALL + 1.0))
                .margin(Margin::symmetric(4, 1)),
        );
        if *first {
            // Как в Windows: выделено имя без окончания, его и печатают поверх.
            *first = false;
            edit.request_focus();
            let (stem, _) = pf::split_name(text);
            let n = stem.chars().count();
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(n),
                    )));
                state.store(ui.ctx(), id);
            }
            return;
        }
        if edit.lost_focus() {
            let esc = ui.input(|i| i.key_pressed(Key::Escape));
            if let Some((_, text, _)) = self.renaming.take()
                && !esc
            {
                *done = Some((path.to_path_buf(), text));
            }
        } else if !edit.has_focus() {
            edit.request_focus();
        }
    }

    pub(super) fn list_header(&mut self, ui: &mut Ui) {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
        let cols = columns(rect);
        for (s, col) in SortBy::ALL.into_iter().zip(cols) {
            let r = ui.interact(
                col,
                egui::Id::unique(("explorer-col", s.label())),
                Sense::click(),
            );
            let on = self.sort == s;
            let mut text = s.label().to_owned();
            if on {
                text.push_str(if self.desc { " ↓" } else { " ↑" });
            }
            ui.painter().text(
                pos2(col.left() + GAP_M, col.center().y),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(FONT_SMALL),
                if on || r.hovered() { TEXT } else { MUTED },
            );
            if r.on_hover_text("Сортировать по этому столбцу").clicked() {
                let desc = on && !self.desc;
                self.set_sort(s, desc);
            }
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(LINE, BORDER),
        );
    }
}

/// Под мышью с файлами — рамка: сюда можно бросить.
pub(super) fn drop_target(r: &egui::Response, ui: &Ui) {
    if r.dnd_hover_payload::<Dragged>().is_some() {
        ui.painter().rect_stroke(
            r.rect.expand(2.0),
            RADIUS_M,
            Stroke::new(LINE_FOCUS, SELECT),
            egui::StrokeKind::Outside,
        );
    }
}

/// Столбцы списка: имя, вид, изменён, размер.
pub(super) fn columns(rect: Rect) -> [Rect; 4] {
    let w = rect.width();
    let widths = [w - 3.0 * (w * 0.16).clamp(100.0, 180.0), 0.0, 0.0, 0.0];
    let side = (w * 0.16).clamp(100.0, 180.0);
    let mut x = rect.left();
    let mut out = [Rect::NOTHING; 4];
    for (i, o) in out.iter_mut().enumerate() {
        let cw = if i == 0 { widths[0] } else { side };
        *o = Rect::from_min_size(pos2(x, rect.top()), vec2(cw, rect.height()));
        x += cw;
    }
    out
}

/// Строка списка. Второе — где поле имени, если файл переименовывают.
pub(super) fn row(
    ui: &mut Ui,
    item: &Item,
    selected: bool,
    renaming: bool,
    pic: Option<egui::TextureId>,
    marks: &[u8],
    stage: Option<Stage>,
) -> (egui::Response, Option<Rect>) {
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW_HEIGHT),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let cols = columns(rect);
    let dot = Rect::from_center_size(
        pos2(cols[0].left() + 14.0, rect.center().y),
        vec2(14.0, 14.0),
    );
    if item.folder {
        paint_glyph(p, dot.center(), Glyph::Folder, item.color);
    } else if let Some(pic) = pic {
        let r = Rect::from_center_size(dot.center(), vec2(20.0, 20.0));
        p.image(
            pic,
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        p.rect_filled(dot.shrink(2.0), 3, item.color.gamma_multiply(0.85));
    }
    let name_rect = Rect::from_min_max(
        pos2(dot.right() + GAP_L, rect.top() + 2.0),
        pos2(cols[0].right() - GAP_L, rect.bottom() - 2.0),
    );
    if !renaming {
        let r = p.text(
            pos2(name_rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            &item.name,
            FontId::proportional(FONT_BODY),
            if selected { Color32::WHITE } else { TEXT },
        );
        // Метки — сразу за именем.
        let right = r.right() + GAP_M + marks.len() as f32 * 7.0 + 2.0;
        marks::paint_marks(p, pos2(right, rect.center().y), marks, Color32::TRANSPARENT);
        // Ступень готовности — за метками.
        if let Some(s) = stage {
            stages::paint_stage(
                p,
                pos2(right + GAP_M, rect.center().y),
                s,
                Color32::TRANSPARENT,
            );
        }
    }
    let cells = [
        capital(item.kind),
        item.modified.map(when_text).unwrap_or_default(),
        if item.folder {
            String::new()
        } else {
            size_text(item.size)
        },
    ];
    for (text, col) in cells.into_iter().zip(&cols[1..]) {
        p.text(
            pos2(col.left() + GAP_M, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    (r, renaming.then_some(name_rect))
}

/// Плитка: образец вида файла и имя под ним.
pub(super) fn tile(
    ui: &mut Ui,
    item: &Item,
    selected: bool,
    renaming: bool,
    pic: Option<egui::TextureId>,
    marks: &[u8],
    stage: Option<Stage>,
) -> (egui::Response, Option<Rect>) {
    let (rect, r) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect.expand(3.0), RADIUS_M, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect.expand(3.0), RADIUS_M, HOVER);
    }
    let t = Rect::from_min_size(rect.min, vec2(rect.width(), THUMB_H));
    thumb(p, t, item, r.hovered(), pic);
    // Метки — в правом верхнем углу образца.
    marks::paint_marks(p, t.right_top() + vec2(-6.0, 11.0), marks, CARD);
    // Ступень готовности — в левом верхнем.
    if let Some(s) = stage {
        stages::paint_stage(p, t.left_top() + vec2(5.0, 11.0), s, CARD);
    }
    let name_rect = Rect::from_min_max(
        pos2(rect.left() - 2.0, t.bottom() + GAP_S),
        pos2(rect.right() + 2.0, t.bottom() + GAP_S + 22.0),
    );
    if !renaming {
        let galley = p.layout(
            item.name.clone(),
            FontId::proportional(FONT_SMALL),
            if selected { Color32::WHITE } else { TEXT_DIM },
            rect.width(),
        );
        // Не больше двух строк: длинное имя целиком — в подсказке.
        let clip = Rect::from_min_max(
            pos2(rect.left(), t.bottom() + GAP_S),
            pos2(rect.right(), rect.bottom() + 4.0),
        );
        let x = rect.center().x - galley.size().x / 2.0;
        p.with_clip_rect(clip)
            .galley(pos2(x, t.bottom() + GAP_S), galley, TEXT_DIM);
    }
    (r, renaming.then_some(name_rect))
}

/// Образец вида файла: цветная полоса сверху, значок папки или окончание и вид.
pub(super) fn thumb(
    p: &egui::Painter,
    t: Rect,
    item: &Item,
    hovered: bool,
    pic: Option<egui::TextureId>,
) {
    let fill = if hovered { RAISED } else { CARD };
    p.rect(
        t,
        RADIUS_M,
        fill,
        Stroke::new(LINE, BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    p.rect_filled(t.shrink(LINE), RADIUS_M, item.color.gamma_multiply(0.08));
    if item.folder {
        let s = (t.height() / 70.0).clamp(1.0, 2.0);
        paint_folder(p, t.center(), s * 1.9, item.color);
        return;
    }
    if let Some(pic) = pic {
        // Миниатюра модели (Э.3): квадрат по меньшей стороне, посередине.
        let side = t.height().min(t.width()) - 2.0 * GAP_S;
        let r = Rect::from_center_size(t.center(), vec2(side, side));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(pic, r, uv, Color32::WHITE);
        let band = Rect::from_min_size(t.min + vec2(LINE, LINE), vec2(t.width() - 2.0 * LINE, 3.0));
        p.rect_filled(
            band,
            egui::CornerRadius {
                nw: RADIUS_M - 1,
                ne: RADIUS_M - 1,
                sw: 0,
                se: 0,
            },
            item.color,
        );
        return;
    }
    let band = Rect::from_min_size(t.min + vec2(LINE, LINE), vec2(t.width() - 2.0 * LINE, 3.0));
    p.rect_filled(
        band,
        egui::CornerRadius {
            nw: RADIUS_M - 1,
            ne: RADIUS_M - 1,
            sw: 0,
            se: 0,
        },
        item.color,
    );
    let (_, ext) = pf::split_name(&item.name);
    let big = t.height() > 90.0;
    p.text(
        t.center() - vec2(0.0, if big { 10.0 } else { 7.0 }),
        Align2::CENTER_CENTER,
        if ext.is_empty() { "файл" } else { ext },
        FontId::monospace(if big { FONT_HEADING } else { FONT_SMALL }),
        item.color,
    );
    p.text(
        t.center() + vec2(0.0, if big { 14.0 } else { 10.0 }),
        Align2::CENTER_CENTER,
        item.kind,
        FontId::proportional(if big { FONT_BODY } else { FONT_SMALL - 1.5 }),
        MUTED,
    );
}
