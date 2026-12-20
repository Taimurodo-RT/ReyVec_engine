//! Переходы по папкам: назад, вперёд, вверх, список открытой папки, строка адреса и «крошки».

use super::*;

impl Explorer {
    /// Открыть папку (запомнив прошлую для «назад»).
    pub(crate) fn go(&mut self, dir: PathBuf) {
        self.close_bin();
        let from_label = self.label_view.take().is_some();
        if dir == self.dir {
            if from_label {
                self.after_go();
            }
            return;
        }
        let prev = std::mem::replace(&mut self.dir, dir);
        self.back.push(prev);
        self.forward.clear();
        self.after_go();
    }

    pub(super) fn after_go(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.renaming = None;
        self.search.clear();
        // Путь до открытой папки раскрыт в дереве. Главная папка, где она лежит
        // («Проект» или «Движок»), раскрыта, другая — свёрнута.
        let in_shelf = self.in_shelf(&self.dir);
        let (here, other) = if in_shelf {
            (self.shelf.clone(), self.project.clone())
        } else {
            (self.project.clone(), self.shelf.clone())
        };
        if let Some(other) = other {
            self.open.remove(&other);
        }
        if let Some(here) = here {
            let mut p = self.dir.clone();
            while p != here {
                let Some(parent) = p.parent().map(Path::to_path_buf) else {
                    break;
                };
                self.open.insert(parent.clone());
                p = parent;
            }
            self.open.insert(here);
        }
        self.refresh();
    }

    pub(super) fn go_back(&mut self) {
        if self.in_bin {
            return self.close_bin();
        }
        if self.label_view.is_some() {
            return self.close_label();
        }
        if let Some(d) = self.back.pop() {
            let cur = std::mem::replace(&mut self.dir, d);
            self.forward.push(cur);
            self.after_go();
        }
    }

    pub(super) fn go_forward(&mut self) {
        if let Some(d) = self.forward.pop() {
            let cur = std::mem::replace(&mut self.dir, d);
            self.back.push(cur);
            self.after_go();
        }
    }

    pub(super) fn up_dir(&self) -> Option<PathBuf> {
        if self.is_root(&self.dir) {
            return None;
        }
        self.dir.parent().map(Path::to_path_buf)
    }

    /// Перечитать открытую папку (или найти по поиску).
    pub(super) fn list(&mut self, now: f64) {
        self.listed_at = Some(now);
        self.subdirs.clear();
        // Открытую папку удалили в другой программе — подняться до живой.
        while !self.dir.is_dir() && !self.is_root(&self.dir) {
            match self.dir.parent() {
                Some(p) => self.dir = p.to_path_buf(),
                None => break,
            }
        }
        self.reload_labels();
        let mut items: Vec<Item> =
            if let (Some(i), Some(project)) = (self.label_view, &self.project) {
                let mut found = self.labels.with(project, i);
                if !self.search.trim().is_empty() {
                    let q = self.search.trim().to_lowercase();
                    found.retain(|p| pf::file_name(p).to_lowercase().contains(&q));
                }
                found.into_iter().filter_map(Item::read).collect()
            } else if !self.search.trim().is_empty() {
                let q = self.search.trim().to_lowercase();
                let mut found = Vec::new();
                find(&self.dir, &q, &mut found, 0);
                found.into_iter().filter_map(Item::read).collect()
            } else if self.is_root(&self.dir) {
                super::super::project::top_folders()
                    .filter_map(|r| Item::read(self.dir.join(r)))
                    .collect()
            } else {
                read_dir(&self.dir)
                    .into_iter()
                    .filter_map(Item::read)
                    .collect()
            };
        if self.filter.active() {
            // Фильтр ищет и во вложенных папках (А.5), как поиск.
            if self.label_view.is_none() && self.search.trim().is_empty() {
                items = self.filtered_walk();
            } else {
                self.apply_filter(&mut items);
            }
        }
        sort_items(&mut items, self.sort, self.desc);
        self.items = items;
        // Выбранные, которых больше нет, снимаются.
        let alive: HashSet<&Path> = self.items.iter().map(|i| i.path.as_path()).collect();
        self.selected.retain(|p| alive.contains(p.as_path()));
    }

    pub(super) fn subdirs(&mut self, dir: &Path) -> Vec<PathBuf> {
        if let Some(v) = self.subdirs.get(dir) {
            return v.clone();
        }
        let v: Vec<PathBuf> = if self.is_root(dir) {
            super::super::project::top_folders()
                .map(|r| dir.join(r))
                .filter(|p| p.is_dir())
                .collect()
        } else {
            let mut v: Vec<PathBuf> = read_dir(dir)
                .into_iter()
                .filter(|p| p.is_dir() && !pf::file_name(p).starts_with('.'))
                .collect();
            v.sort_by_key(|p| pf::file_name(p).to_lowercase());
            v
        };
        self.subdirs.insert(dir.to_path_buf(), v.clone());
        v
    }

    /// «Назад, вперёд, вверх», адрес и поиск.
    pub(super) fn nav_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_XS;
            if icon(
                ui,
                Glyph::Back,
                "Назад (Alt+←, Backspace)",
                self.in_bin || !self.back.is_empty(),
            )
            .clicked()
            {
                self.go_back();
            }
            if icon(
                ui,
                Glyph::Forward,
                "Вперёд (Alt+→)",
                !self.forward.is_empty(),
            )
            .clicked()
            {
                self.go_forward();
            }
            let up = self.up_dir();
            if icon(ui, Glyph::Up, "На папку выше (Alt+↑)", up.is_some()).clicked()
                && let Some(up) = up
            {
                self.go(up);
            }
            if icon(ui, Glyph::Refresh, "Перечитать папку с диска", true).clicked()
            {
                self.refresh();
            }
            ui.add_space(GAP_L);
            let search_w = 260.0_f32.min(ui.available_width() * 0.35);
            let addr_w = (ui.available_width() - search_w - GAP_L).max(120.0);
            Frame::NONE
                .fill(BG)
                .stroke(Stroke::new(LINE, BORDER))
                .corner_radius(RADIUS_S)
                .inner_margin(Margin::symmetric(GAP_M as i8, 3))
                .show(ui, |ui| {
                    ui.set_width(addr_w - 2.0 * GAP_M);
                    self.crumbs(ui);
                });
            ui.add_space(GAP_L);
            Frame::NONE
                .fill(BG)
                .stroke(Stroke::new(LINE, BORDER))
                .corner_radius(RADIUS_S)
                .inner_margin(Margin::symmetric(GAP_M as i8, 3))
                .show(ui, |ui| {
                    ui.set_width(search_w - 2.0 * GAP_M);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                        paint_glyph(ui.painter(), r.center(), Glyph::Search, MUTED);
                        let hint = format!("Поиск в «{}»", self.dir_title());
                        let edit = ui.add_enabled(
                            !self.in_bin,
                            crate::editor::widgets::line(&mut self.search)
                                .id(egui::Id::unique("explorer-search"))
                                .hint_text(hint)
                                .frame(egui::Frame::NONE)
                                .align(egui::Align2::LEFT_CENTER)
                                .desired_width(f32::INFINITY),
                        );
                        if edit.changed() {
                            self.listed_at = None;
                        }
                    });
                });
        });
    }

    pub(super) fn dir_title(&self) -> String {
        if let Some(i) = self.label_view {
            self.label_title(i)
        } else if self.is_root(&self.dir) {
            "Проект".into()
        } else if self.is_shelf(&self.dir) {
            "Движок".into()
        } else {
            pf::file_name(&self.dir)
        }
    }

    /// Адрес: Проект › assets › svg; щелчок по звену открывает его.
    pub(super) fn crumbs(&mut self, ui: &mut Ui) {
        let Some(root) = self.project.clone() else {
            return;
        };
        if self.in_bin {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Проект").color(TEXT_DIM));
                ui.label(RichText::new("›").color(MUTED));
                ui.label(RichText::new("Корзина").color(TEXT));
            });
            return;
        }
        if let Some(i) = self.label_view {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Проект").color(TEXT_DIM));
                ui.label(RichText::new("›").color(MUTED));
                ui.label(RichText::new(self.label_title(i)).color(TEXT));
            });
            return;
        }
        let mut chain = vec![self.dir.clone()];
        let mut p = self.dir.clone();
        while p != root && !self.is_shelf(&p) {
            match p.parent() {
                Some(parent) => {
                    chain.push(parent.to_path_buf());
                    p = parent.to_path_buf();
                }
                None => break,
            }
        }
        chain.reverse();
        let mut go = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_XS;
            let last = chain.len() - 1;
            for (n, dir) in chain.iter().enumerate() {
                if n > 0 {
                    ui.label(RichText::new("›").color(MUTED));
                }
                let name = if *dir == root {
                    "Проект".to_owned()
                } else if self.is_shelf(dir) {
                    "Движок".to_owned()
                } else {
                    pf::file_name(dir)
                };
                let text = RichText::new(name).color(if n == last { TEXT } else { TEXT_DIM });
                let b = egui::Button::new(text)
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(RADIUS_S);
                let r = ui.add(b);
                if r.clicked() && n != last {
                    go = Some(dir.clone());
                }
                drop_target(&r, ui);
                if let Some(d) = r.dnd_release_payload::<Dragged>() {
                    self.pending_drop = Some((d.0.clone(), dir.clone()));
                }
            }
        });
        if let Some(d) = go {
            self.go(d);
        }
    }
}
