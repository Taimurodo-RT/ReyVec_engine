//! Заметки на карте уровня в окне сцены (тред «режим бога»): значки на уровне, окошко
//! правки, список «Заметки» над сценой с переходом к месту. Данные — `editor/notes.rs`.

use super::super::*;
use crate::editor::icons;
use crate::editor::notes::Notes;

/// Размер значка заметки на карте, точек.
const PIN: f32 = 22.0;

/// Состояние заметок «Мира».
#[derive(Debug, Default)]
pub(crate) struct NotesUi {
    pub(crate) notes: Notes,
    /// Заметка в окошке правки.
    pub(crate) editing: Option<u64>,
    /// Перейти к заметке: уровень и точка (уровень открывается не сразу).
    pub(crate) jump: Option<(String, [f64; 2])>,
    /// Где щёлкнули правой кнопкой по пустому месту (точка сцены).
    pub(crate) menu_at: Option<[f64; 2]>,
    /// Окошко только что открыто: поле текста берёт ввод.
    pub(crate) fresh: bool,
}

impl NotesUi {
    fn edit(&mut self, id: u64) {
        self.editing = Some(id);
        self.fresh = true;
    }
}

impl EditorUi {
    /// Заметки того проекта, что открыт.
    pub(in crate::editor::ui) fn notes_sync(&mut self) {
        let project = self.explorer.project().map(Path::to_path_buf);
        let n = &mut self.world.notes;
        if n.notes.root() != project.as_deref() {
            n.notes = project.as_deref().map(Notes::load).unwrap_or_default();
            n.editing = None;
            n.jump = None;
        }
    }

    /// Имя открытого уровня для заметок.
    fn notes_level(&self, info: &Info) -> Option<String> {
        self.world.notes.notes.level_key(info.level?)
    }

    /// Пункт меню пустого места: заметка в точке щелчка.
    pub(in crate::editor::ui) fn notes_menu_item(&mut self, m: &mut Menu<'_>, info: &Info) {
        let level = self.notes_level(info);
        let at = self.world.notes.menu_at;
        if m.item("sticky-note", "Заметка здесь")
            .enabled(level.is_some() && at.is_some())
            .hint("Пометка для себя на карте уровня; игра её не видит")
            .clicked()
            && let (Some(level), Some(at)) = (level, at)
        {
            let at = at.map(|c| (c * 1000.0).round() / 1000.0);
            let n = &mut self.world.notes;
            let id = n.notes.add(level, at, String::new());
            n.notes.save();
            n.edit(id);
        }
    }

    /// Перейти к заметке, выбранной в списке «Заметки».
    pub(in crate::editor::ui) fn notes_go(&mut self, pick: Pick, info: &Info) {
        let current = self.notes_level(info);
        let n = &mut self.world.notes;
        n.edit(pick.id);
        if current.as_deref() != Some(pick.level.as_str())
            && let Some(path) = n
                .notes
                .list
                .iter()
                .find(|x| x.id == pick.id)
                .and_then(|x| n.notes.level_path(x))
        {
            self.actions.push(Action::OpenScene(path));
        }
        n.jump = Some((pick.level, pick.at));
    }

    /// Имя открытого уровня для заметок (для списка над сценой).
    pub(in crate::editor::ui) fn notes_current(&self, info: &Info) -> Option<String> {
        self.notes_level(info)
    }

    /// Значки заметок открытого уровня и окошко правки (в режиме правки).
    pub(in crate::editor::ui) fn notes_view(&mut self, ui: &mut Ui, rect: Rect, info: &Info) {
        let (Some(view), Some(level)) = (info.view, self.notes_level(info)) else {
            return;
        };
        // Переход из списка: камера на заметку, когда её уровень открылся.
        if let Some((want, at)) = self.world.notes.jump.clone()
            && want == level
        {
            let mid = view.to_scene(rect.center());
            self.actions.push(Action::SetCamera {
                center: [
                    at[0] + view.center[0] - mid[0],
                    at[1] + view.center[1] - mid[1],
                ],
                zoom: view.zoom,
            });
            self.world.notes.jump = None;
        }
        let painter = ui.painter_at(rect);
        let mut clicked = None;
        let pins: Vec<(u64, [f64; 2], bool, String)> = self
            .world
            .notes
            .notes
            .on_level(&level)
            .map(|n| (n.id, n.at, n.done, n.text.clone()))
            .collect();
        for (id, at, done, text) in &pins {
            let c = view.to_ui(*at);
            if !rect.contains(c) {
                continue;
            }
            let hit = Rect::from_center_size(c, vec2(PIN, PIN));
            let r = ui
                .interact(hit, ui.scope_id().with(("note-pin", id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let color = if *done { MUTED } else { WARN };
            painter.circle_filled(c, PIN * 0.62, PANEL.gamma_multiply(0.9));
            let icon = if *done { "circle-check" } else { "sticky-note" };
            icons::paint_sized(&painter, c, PIN * 0.8, icon, color);
            if r.clicked() {
                clicked = Some(*id);
            }
            if !text.is_empty() {
                r.on_hover_text(text.as_str());
            }
        }
        if let Some(id) = clicked {
            self.world.notes.edit(id);
        }
        self.note_window(ui, rect, view);
    }

    /// Окошко правки заметки рядом с её значком.
    fn note_window(&mut self, ui: &mut Ui, rect: Rect, view: View) {
        let n = &mut self.world.notes;
        let Some(id) = n.editing else {
            return;
        };
        let Some(note) = n.notes.get_mut(id) else {
            n.editing = None;
            return;
        };
        let at = view.to_ui(note.at) + vec2(PIN, -PIN);
        let at = pos2(
            at.x.clamp(rect.left(), (rect.right() - 260.0).max(rect.left())),
            at.y.clamp(rect.top(), (rect.bottom() - 160.0).max(rect.top())),
        );
        let mut changed = false;
        let mut close = false;
        let mut delete = false;
        egui::Area::new(ui.scope_id().with(("note-edit", id)))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(240.0);
                    let edit = ui.add(
                        egui::TextEdit::multiline(&mut note.text)
                            .hint_text("Что здесь сделать")
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut n.fresh) {
                        edit.request_focus();
                    }
                    changed |= edit.changed();
                    ui.horizontal(|ui| {
                        changed |= ui.checkbox(&mut note.done, "Сделано").changed();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = ui.button("Готово").clicked();
                            if icons::button(ui, "trash", 18.0, "Удалить заметку", "", true)
                                .clicked()
                            {
                                delete = true;
                            }
                        });
                    });
                });
            });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if delete {
            n.notes.remove(id);
            changed = true;
            close = true;
        }
        if changed {
            n.notes.save();
        }
        if close {
            n.editing = None;
        }
    }
}

/// Заметка, выбранная в списке.
pub(crate) struct Pick {
    level: String,
    at: [f64; 2],
    id: u64,
}

#[cfg(test)]
impl Pick {
    pub(crate) fn for_test(level: &str, at: [f64; 2], id: u64) -> Self {
        Self {
            level: level.into(),
            at,
            id,
        }
    }
}

/// Кнопка «Заметки» над сценой: все заметки проекта по уровням; щелчок — перейти.
pub(in crate::editor::ui) fn list_button(
    ui: &mut Ui,
    notes: &Notes,
    current: Option<&str>,
) -> Option<Pick> {
    notes.root()?;
    let open = notes.open_count();
    let title = if open > 0 {
        format!("Заметки {open}")
    } else {
        "Заметки".to_owned()
    };
    let mut go = None;
    ui.menu_button(RichText::new(title).size(FONT_CHIP), |ui| {
        if let Some(p) = &notes.problem {
            ui.colored_label(BAD, p);
        }
        if notes.list.is_empty() {
            ui.label(
                RichText::new("Заметок нет. Правая кнопка по сцене → «Заметка здесь».")
                    .small()
                    .color(MUTED),
            );
        }
        let mut levels: Vec<&str> = notes.list.iter().map(|n| n.level.as_str()).collect();
        levels.sort_unstable();
        levels.dedup();
        for level in levels {
            let head = if current == Some(level) {
                format!("{level} (открыт)")
            } else {
                level.to_owned()
            };
            ui.label(RichText::new(head).small().strong().color(TEXT_DIM));
            for note in notes.on_level(level) {
                let first = note.text.lines().next().unwrap_or("").trim();
                let text = if first.is_empty() {
                    "(пусто)"
                } else {
                    first
                };
                let mut label = RichText::new(text);
                if note.done {
                    label = label.strikethrough().color(MUTED);
                }
                if ui
                    .button(label)
                    .on_hover_text(format!("({:.2}, {:.2})", note.at[0], note.at[1]))
                    .clicked()
                {
                    go = Some(Pick {
                        level: note.level.clone(),
                        at: note.at,
                        id: note.id,
                    });
                    ui.close();
                }
            }
        }
    })
    .response
    .on_hover_text("Заметки проекта: щелчок — открыть уровень на этом месте");
    go
}
