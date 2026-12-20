//! Окна проводника: «Создать» и «Проверить проект».

use super::*;

impl Explorer {
    /// Окно «Создать»: вид значками и имя; Enter — создать, Esc — закрыть.
    pub(super) fn create_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.creating.take() else {
            return;
        };
        let mut make = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("explorer-create")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new(format!("Создать в «{}»", pf::file_name(&c.dir)))
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_L);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP_M, GAP_M);
                for kind in NewKind::ALL {
                    let on = c.kind == kind;
                    let (_, color) = kind_of(kind.file_name(), kind == NewKind::Folder, false);
                    let (rect, r) = ui.allocate_exact_size(vec2(84.0, 64.0), Sense::click());
                    let p = ui.painter();
                    p.rect(
                        rect,
                        RADIUS_M,
                        if on {
                            SELECT_BG
                        } else if r.hovered() {
                            HOVER
                        } else {
                            CARD
                        },
                        Stroke::new(LINE, if on { SELECT } else { BORDER_STRONG }),
                        egui::StrokeKind::Inside,
                    );
                    let top = rect.center() - vec2(0.0, 10.0);
                    if kind == NewKind::Folder {
                        paint_folder(p, top, 1.1, color);
                    } else {
                        p.rect_filled(Rect::from_center_size(top, vec2(16.0, 16.0)), 3, color);
                    }
                    p.text(
                        rect.center() + vec2(0.0, 16.0),
                        Align2::CENTER_CENTER,
                        kind.label(),
                        FontId::proportional(FONT_SMALL),
                        if on { Color32::WHITE } else { TEXT_DIM },
                    );
                    if r.clicked() {
                        c.kind = kind;
                        if !c.touched {
                            c.name = kind.stem().to_owned();
                        }
                        c.first = true;
                    }
                }
            });
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                let ext = c.kind.ext();
                let id = egui::Id::unique("explorer-create-name");
                let edit = ui.add(
                    crate::editor::widgets::line(&mut c.name)
                        .id(id)
                        .desired_width(460.0 - 90.0)
                        .hint_text("Имя"),
                );
                ui.label(RichText::new(ext).monospace().color(MUTED));
                if edit.changed() {
                    c.touched = true;
                    c.error = None;
                }
                if c.first {
                    // Имя выделено целиком: печать сразу заменяет его.
                    c.first = false;
                    edit.request_focus();
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                        let n = c.name.chars().count();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(n),
                            )));
                        state.store(ui.ctx(), id);
                    }
                }
                if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    make = true;
                }
            });
            if let Some(e) = &c.error {
                ui.label(RichText::new(e).small().color(BAD));
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                let b = egui::Button::new(RichText::new("Создать").color(ON_ACCENT)).fill(ACCENT);
                if ui.add(b).clicked() {
                    make = true;
                }
                if ui.button("Отмена").clicked() {
                    close = true;
                }
                ui.label(
                    RichText::new("Enter — создать, Esc — закрыть")
                        .small()
                        .color(MUTED),
                );
            });
        });
        if modal.should_close() {
            close = true;
        }
        // Поле имени отдаёт клавиатуру, как только окно закрылось: иначе первый Ctrl+Z
        // после окна достался бы пустому полю.
        let unfocus = |ctx: &egui::Context| {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique("explorer-create-name")));
        };
        if make {
            let dir = c.dir.clone();
            match self.create_named(&dir, &c.name, c.kind) {
                Ok(()) => return unfocus(ctx),
                Err(e) => {
                    c.error = Some(e);
                    c.first = true;
                }
            }
        }
        if close {
            unfocus(ctx);
        } else {
            self.creating = Some(c);
        }
    }

    /// Окно «Проверка проекта»: ошибки сверху, потом предупреждения; щелчок открывает файл.
    pub(super) fn check_dialog(&mut self, ctx: &egui::Context) {
        let Some(found) = self.check.clone() else {
            return;
        };
        let mut close = false;
        let mut again = false;
        let mut open = None;
        egui::Modal::new(egui::Id::unique("project-check")).show(ctx, |ui| {
            ui.set_width(820.0);
            ui.label(
                RichText::new("Проверка проекта")
                    .size(FONT_TITLE)
                    .color(TEXT),
            );
            let errors = found.iter().filter(|f| !f.warning).count();
            let warns = found.len() - errors;
            ui.label(
                RichText::new(if found.is_empty() {
                    "Всё в порядке: уровни, модели, скрипты, экраны, сюжет, данные и ссылки на \
                     файлы проверены."
                        .to_owned()
                } else {
                    format!(
                        "Ошибок: {errors}, предупреждений: {warns}. Щелчок по строке открывает \
                         файл."
                    )
                })
                .color(TEXT_DIM),
            );
            ui.add_space(GAP_M);
            egui::ScrollArea::vertical()
                .max_height(480.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for f in &found {
                        ui.horizontal_wrapped(|ui| {
                            let color = if f.warning { WARN } else { BAD };
                            ui.label(RichText::new(f.area).color(color));
                            let r = ui.selectable_label(false, RichText::new(&f.file).color(TEXT));
                            if r.clicked() {
                                open = f.link.clone();
                            }
                            ui.label(RichText::new(&f.text).color(TEXT_DIM));
                        });
                    }
                });
            ui.add_space(GAP_M);
            ui.horizontal(|ui| {
                again = ui.button("Проверить заново").clicked();
                close = ui.button("Закрыть").clicked();
            });
        });
        if again {
            self.run_check();
        }
        if close {
            self.check = None;
        }
        // Прямо к месту: скрипт — на строке ошибки, сцена — на битой ссылке (К.4б).
        if let Some(link) = open {
            self.check = None;
            self.out.push(Out::Go(link));
        }
    }

    /// «Проверить проект».
    pub(super) fn run_check(&mut self) {
        if let Some(p) = self.project.clone() {
            let found = super::super::project_check::check(&p);
            let errors = found.iter().filter(|f| !f.warning).count();
            self.out.push(Out::Log(
                if errors > 0 { BAD } else { TEXT_DIM },
                format!(
                    "Проверка проекта: ошибок {errors}, предупреждений {}",
                    found.len() - errors
                ),
            ));
            self.check = Some(found);
        }
    }
}
