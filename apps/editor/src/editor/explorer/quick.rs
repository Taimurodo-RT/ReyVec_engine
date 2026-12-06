//! «Быстрый доступ» над деревом папок (А.6): закреплённые папки и недавно открытые файлы.
//!
//! Закрепить папку — меню по правой кнопке у папки (в дереве или в списке). Недавние —
//! файлы, открытые двойным щелчком или Enter, последние сверху. Всё хранится в скрытом
//! `.dostup.ron` в папке проекта (путями от проекта), переименование и перенос в проводнике
//! ведут записи за файлами; пропавшие файлы просто не показываются.

use serde::{Deserialize, Serialize};

use super::*;

/// Файл быстрого доступа в папке проекта.
pub(super) const FILE: &str = ".dostup.ron";
/// Сколько недавних файлов помнить и показывать.
const RECENT: usize = 10;
const SHOWN: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Quick {
    #[serde(default)]
    pinned: Vec<String>,
    #[serde(default)]
    recent: Vec<String>,
}

impl Quick {
    pub(super) fn load(project: &Path) -> Self {
        std::fs::read_to_string(project.join(FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, project: &Path) {
        let text = match ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()) {
            Ok(t) => t,
            Err(e) => return tracing::warn!("Быстрый доступ не сохранён: {e}"),
        };
        if let Err(e) = crate::editor::disk::write(project.join(FILE), text) {
            tracing::warn!("Быстрый доступ не сохранён: {e}");
        }
    }

    pub(super) fn is_pinned(&self, project: &Path, dir: &Path) -> bool {
        rel(project, dir).is_some_and(|r| self.pinned.contains(&r))
    }

    pub(super) fn set_pinned(&mut self, project: &Path, dir: &Path, on: bool) {
        let Some(r) = rel(project, dir) else {
            return;
        };
        self.pinned.retain(|p| *p != r);
        if on {
            self.pinned.push(r);
        }
        self.save(project);
    }

    pub(super) fn opened(&mut self, project: &Path, file: &Path) {
        let Some(r) = rel(project, file) else {
            return;
        };
        self.recent.retain(|p| *p != r);
        self.recent.insert(0, r);
        self.recent.truncate(RECENT);
        self.save(project);
    }

    /// Файлы и папки переехали: записи едут за ними (и всё внутри перенесённой папки).
    pub(super) fn follow(&mut self, project: &Path, moves: &[(PathBuf, PathBuf)]) {
        let mut changed = false;
        for (from, to) in moves {
            let (Some(f), Some(t)) = (rel(project, from), rel(project, to)) else {
                continue;
            };
            for p in self.pinned.iter_mut().chain(self.recent.iter_mut()) {
                if *p == f {
                    *p = t.clone();
                    changed = true;
                } else if let Some(rest) = p.strip_prefix(&format!("{f}/")) {
                    *p = format!("{t}/{rest}");
                    changed = true;
                }
            }
        }
        if changed {
            self.save(project);
        }
    }

    /// Закреплённые папки, которые есть на диске.
    fn pinned_dirs(&self, project: &Path) -> Vec<PathBuf> {
        self.pinned
            .iter()
            .map(|r| project.join(r))
            .filter(|p| p.is_dir())
            .collect()
    }

    /// Недавние файлы, которые есть на диске.
    fn recent_files(&self, project: &Path) -> Vec<PathBuf> {
        self.recent
            .iter()
            .map(|r| project.join(r))
            .filter(|p| p.is_file())
            .take(SHOWN)
            .collect()
    }
}

/// Путь от папки проекта через «/».
fn rel(project: &Path, p: &Path) -> Option<String> {
    let r = p.strip_prefix(project).ok()?;
    let s = r.to_string_lossy().replace('\\', "/");
    (!s.is_empty()).then_some(s)
}

impl Explorer {
    /// Раздел «Быстрый доступ» в дереве (только если в нём что-то есть).
    pub(super) fn quick_tree(&mut self, ui: &mut Ui) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let pinned = self.quick.pinned_dirs(&project);
        let recent = self.quick.recent_files(&project);
        if pinned.is_empty() && recent.is_empty() {
            return;
        }
        ui.label(RichText::new("Быстрый доступ").small().color(MUTED));
        for dir in pinned {
            let current = dir == self.dir && self.label_view.is_none() && !self.in_bin;
            let r = quick_row(ui, &pf::file_name(&dir), Glyph::Folder, ACCENT, current);
            let r = r.on_hover_text(self.rel(&dir).unwrap_or_default());
            if r.clicked() {
                self.in_bin = false;
                self.label_view = None;
                self.go(dir.clone());
            }
            r.context_menu(|ui| {
                if ui.button("Открыть").clicked() {
                    self.go(dir.clone());
                    ui.close();
                }
                if ui.button("Открепить").clicked() {
                    self.quick.set_pinned(&project, &dir, false);
                    ui.close();
                }
            });
        }
        if !recent.is_empty() {
            ui.add_space(GAP_S);
            ui.label(RichText::new("Недавние").small().color(MUTED));
        }
        for file in recent {
            let name = pf::file_name(&file);
            let (_, color) = kind_of(&name, false, false);
            let selected = self.selected.last() == Some(&file);
            let r = quick_row(ui, &name, Glyph::NewFile, color, selected);
            let r = r.on_hover_text(format!(
                "{} — щелчок показывает файл, двойной открывает",
                self.rel(&file).unwrap_or_default()
            ));
            if r.double_clicked() {
                self.open_item(&file);
            } else if r.clicked()
                && let Some(parent) = file.parent()
            {
                self.in_bin = false;
                self.label_view = None;
                self.search.clear();
                self.go(parent.to_path_buf());
                self.selected = vec![file.clone()];
                self.scroll_to = true;
            }
        }
        ui.add_space(GAP_M);
    }

    /// Пункт меню папки: закрепить или открепить.
    pub(super) fn pin_menu_item(&mut self, ui: &mut Ui, dir: &Path) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.is_root(dir) {
            return;
        }
        let pinned = self.quick.is_pinned(&project, dir);
        let label = if pinned {
            "Открепить из быстрого доступа"
        } else {
            "Закрепить в быстром доступе"
        };
        if ui.button(label).clicked() {
            self.quick.set_pinned(&project, dir, !pinned);
            ui.close();
        }
    }
}

/// Строка раздела: значок и имя.
fn quick_row(ui: &mut Ui, name: &str, g: Glyph, color: Color32, current: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if current {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let at = pos2(rect.left() + GAP_S + 9.0, rect.center().y);
    paint_glyph(ui.painter(), at, g, color);
    ui.painter().text(
        pos2(at.x + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(FONT_BODY),
        if current { TEXT } else { TEXT_DIM },
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_carry_pins_and_recent_including_inside_folders() {
        let project = Path::new("/p");
        let mut q = Quick {
            pinned: vec!["assets/sounds".into(), "scenes".into()],
            recent: vec!["assets/sounds/a.ogg".into(), "assets/soundsX/b.ogg".into()],
        };
        // Сохранение в несуществующую папку только пишет предупреждение.
        q.follow(
            project,
            &[(PathBuf::from("/p/assets/sounds"), PathBuf::from("/p/audio"))],
        );
        assert_eq!(q.pinned, ["audio", "scenes"]);
        assert_eq!(q.recent, ["audio/a.ogg", "assets/soundsX/b.ogg"]);
        assert_eq!(rel(project, Path::new("/p")), None);
        assert_eq!(rel(project, Path::new("/elsewhere/x")), None);
    }
}
