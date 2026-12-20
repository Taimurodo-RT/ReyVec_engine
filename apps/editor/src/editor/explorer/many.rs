//! Переименование нескольких файлов сразу (А.7): F2 при нескольких выбранных.
//!
//! Три способа, имя без окончания меняется, окончание (`.png`, `.shape.ron`) остаётся:
//! «Заменить» — часть имени на другую, «Добавить» — в начало и в конец, «Нумерация» —
//! одна основа и номера по порядку, как файлы стоят в папке. Внизу окна — что было и что
//! станет; занятое или неправильное имя подсвечено, и тогда «Переименовать» не нажать.
//! Переименование — один шаг: ссылки в сценах и моделях правятся, Ctrl+Z возвращает всё.

use super::*;

/// Способ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Replace,
    Affix,
    Number,
}

impl Mode {
    const ALL: [Mode; 3] = [Mode::Replace, Mode::Affix, Mode::Number];

    fn label(self) -> &'static str {
        match self {
            Mode::Replace => "Заменить",
            Mode::Affix => "Добавить",
            Mode::Number => "Нумерация",
        }
    }
}

/// Окно переименования нескольких файлов.
#[derive(Clone, Debug)]
pub(super) struct Many {
    /// Файлы в порядке папки.
    pub(super) files: Vec<PathBuf>,
    pub(super) mode: Mode,
    pub(super) find: String,
    pub(super) with: String,
    pub(super) prefix: String,
    pub(super) suffix: String,
    pub(super) base: String,
    pub(super) start: u32,
}

impl Many {
    pub(super) fn new(files: Vec<PathBuf>) -> Self {
        let base = files
            .first()
            .map(|p| {
                let name = pf::file_name(p);
                pf::split_name(&name)
                    .0
                    .trim_end_matches(|c: char| {
                        c.is_ascii_digit() || c == ' ' || c == '_' || c == '-'
                    })
                    .to_owned()
            })
            .unwrap_or_default();
        Self {
            files,
            mode: Mode::Replace,
            find: String::new(),
            with: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            base,
            start: 1,
        }
    }

    /// Новое имя каждого файла.
    pub(super) fn plan(&self) -> Vec<String> {
        let last = self.start as usize + self.files.len().saturating_sub(1);
        let width = last.to_string().len().max(2);
        self.files
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let name = pf::file_name(p);
                let (stem, ext) = pf::split_name(&name);
                let stem = match self.mode {
                    Mode::Replace if !self.find.is_empty() => stem.replace(&self.find, &self.with),
                    Mode::Replace => stem.to_owned(),
                    Mode::Affix => format!("{}{stem}{}", self.prefix, self.suffix),
                    Mode::Number => {
                        let n = self.start as usize + k;
                        let sep = if self.base.is_empty() { "" } else { " " };
                        format!("{}{sep}{n:0width$}", self.base.trim_end())
                    }
                };
                format!("{}{ext}", stem.trim())
            })
            .collect()
    }

    /// Что не так с каждым новым именем (`None` — можно).
    pub(super) fn problems(&self, names: &[String]) -> Vec<Option<String>> {
        names
            .iter()
            .enumerate()
            .map(|(k, name)| {
                let from = &self.files[k];
                if let Err(e) = pf::check_name(name) {
                    return Some(e);
                }
                if names
                    .iter()
                    .filter(|n| n.to_lowercase() == name.to_lowercase())
                    .count()
                    > 1
                {
                    return Some("имя повторяется".into());
                }
                let to = from.with_file_name(name);
                // Занято чужим файлом (не одним из переименовываемых и не самим собой).
                let own = |p: &PathBuf| pf::file_name(p).to_lowercase() == name.to_lowercase();
                if to.exists() && !own(from) {
                    let taken_by_moving = self.files.iter().any(own);
                    return Some(if taken_by_moving {
                        "имя занято другим из выбранных: переименуйте в два шага".into()
                    } else {
                        "такое имя уже есть в папке".into()
                    });
                }
                None
            })
            .collect()
    }
}

impl Explorer {
    /// F2 при нескольких выбранных: открыть окно.
    pub(super) fn ask_many(&mut self) {
        let order: Vec<PathBuf> = self
            .items
            .iter()
            .filter(|i| self.selected.contains(&i.path))
            .map(|i| i.path.clone())
            .collect();
        if order.len() < 2 {
            return;
        }
        if let Some(p) = order.iter().find(|p| self.is_fixed(p)) {
            return self.say(
                format!("Папку «{}» проекта не переименовать", pf::file_name(p)),
                true,
            );
        }
        self.many = Some(Many::new(order));
    }

    pub(super) fn many_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.many.take() else {
            return;
        };
        let mut go = false;
        let mut close = false;
        let names = m.plan();
        let problems = m.problems(&names);
        let changed = names
            .iter()
            .zip(&m.files)
            .filter(|(n, p)| **n != pf::file_name(p))
            .count();
        let ok = changed > 0 && problems.iter().all(Option::is_none);
        let modal = egui::Modal::new(egui::Id::unique("explorer-many")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(
                RichText::new(format!("Переименовать: {}", things_word(m.files.len())))
                    .size(FONT_HEADING)
                    .color(Color32::WHITE),
            );
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                for mode in Mode::ALL {
                    if ui.selectable_label(m.mode == mode, mode.label()).clicked() {
                        m.mode = mode;
                    }
                }
            });
            ui.add_space(GAP_L);
            let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str| {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [110.0, 20.0],
                        egui::Label::new(RichText::new(label).color(TEXT_DIM)),
                    );
                    ui.add(
                        crate::editor::widgets::line(text)
                            .desired_width(400.0)
                            .hint_text(hint),
                    );
                });
            };
            match m.mode {
                Mode::Replace => {
                    field(ui, "Найти", &mut m.find, "часть имени");
                    field(ui, "Заменить на", &mut m.with, "пусто — убрать");
                }
                Mode::Affix => {
                    field(ui, "В начало", &mut m.prefix, "например, ui_");
                    field(ui, "В конец", &mut m.suffix, "например, _old");
                }
                Mode::Number => {
                    field(ui, "Основа", &mut m.base, "например, дерево");
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [110.0, 20.0],
                            egui::Label::new(RichText::new("Начать с").color(TEXT_DIM)),
                        );
                        ui.add(egui::DragValue::new(&mut m.start).range(0..=99_999));
                    });
                }
            }
            ui.add_space(GAP_L);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("explorer-many-plan")
                        .num_columns(3)
                        .spacing(vec2(GAP_L, GAP_S))
                        .show(ui, |ui| {
                            for ((p, new), bad) in m.files.iter().zip(&names).zip(&problems) {
                                ui.label(RichText::new(pf::file_name(p)).color(MUTED));
                                ui.label(RichText::new("→").color(MUTED));
                                let color = if bad.is_some() { BAD } else { TEXT };
                                let r = ui.label(RichText::new(new).color(color));
                                if let Some(why) = bad {
                                    r.on_hover_text(why);
                                }
                                ui.end_row();
                            }
                        });
                });
            if let Some(why) = problems.iter().flatten().next() {
                ui.label(RichText::new(format!("Нельзя: {why}")).color(BAD).small());
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(ok, egui::Button::new("Переименовать").fill(ACCENT))
                    .clicked()
                {
                    go = true;
                }
                if ui.button("Отмена").clicked() {
                    close = true;
                }
            });
            if ok && ui.input(|i| i.key_pressed(Key::Enter)) {
                go = true;
            }
        });
        if modal.should_close() {
            close = true;
        }
        if go {
            let moves: Vec<(PathBuf, PathBuf)> = m
                .files
                .iter()
                .zip(&names)
                .filter(|(p, n)| pf::file_name(p) != **n)
                .map(|(p, n)| (p.clone(), p.with_file_name(n)))
                .collect();
            self.rename_many(moves);
        } else if !close {
            self.many = Some(m);
        }
    }

    fn rename_many(&mut self, moves: Vec<(PathBuf, PathBuf)>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let busy = self.busy_now.clone();
        let busy = Busy {
            scene: busy.0.as_deref(),
            scene_dirty: busy.1,
        };
        let from: Vec<PathBuf> = moves.iter().map(|(f, _)| f.clone()).collect();
        if let Some(why) = self
            .blocked(&from, &busy)
            .or_else(|| self.refs_blocked(&moves, &busy))
        {
            return self.say(why, true);
        }
        let to: Vec<PathBuf> = moves.iter().map(|(_, t)| t.clone()).collect();
        let n = moves.len();
        match pf::move_all(&project, moves) {
            Ok(done) => {
                let refs = match &done {
                    Done::Moved { refs, .. } => refs.len(),
                    _ => 0,
                };
                self.redo.clear();
                self.remember_as(format!("переименование: {}", things_word(n)), done);
                let mut note = format!("Переименовано: {}", things_word(n));
                if refs > 0 {
                    note.push_str(&format!(", ссылки исправлены в {}", files_word(refs)));
                }
                self.say(note, false);
                self.selected = to;
            }
            Err(e) => self.say(e, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn many(names: &[&str]) -> Many {
        Many::new(
            names
                .iter()
                .map(|n| PathBuf::from("/nope/dir").join(n))
                .collect(),
        )
    }

    #[test]
    fn replace_affix_and_number_keep_the_ending() {
        let mut m = many(&["tree 1.png", "tree 2.png", "стеллаж.shape.ron"]);
        assert_eq!(m.base, "tree");
        m.find = "tree".into();
        m.with = "дерево".into();
        assert_eq!(
            m.plan(),
            ["дерево 1.png", "дерево 2.png", "стеллаж.shape.ron"]
        );
        m.mode = Mode::Affix;
        m.prefix = "ui_".into();
        assert_eq!(
            m.plan(),
            ["ui_tree 1.png", "ui_tree 2.png", "ui_стеллаж.shape.ron"]
        );
        m.mode = Mode::Number;
        m.base = "куст".into();
        m.start = 9;
        // Номера до 11 — две цифры у всех.
        assert_eq!(
            m.plan(),
            ["куст 09.png", "куст 10.png", "куст 11.shape.ron"]
        );
    }

    #[test]
    fn repeats_and_bad_names_are_problems() {
        let mut m = many(&["a.png", "b.png"]);
        m.mode = Mode::Number;
        m.base = String::new();
        let names = m.plan();
        assert_eq!(names, ["01.png", "02.png"]);
        assert!(m.problems(&names).iter().all(Option::is_none));
        m.mode = Mode::Replace;
        m.find = "a".into();
        m.with = "b".into();
        let names = m.plan();
        assert_eq!(m.problems(&names)[0].as_deref(), Some("имя повторяется"));
        m.with = "a/".into();
        let names = m.plan();
        assert!(
            m.problems(&names)[0].is_some(),
            "косая черта в имени нельзя"
        );
    }
}
