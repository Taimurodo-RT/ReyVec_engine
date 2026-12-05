//! Панель свойств справа и строка состояния внизу.

use super::*;

impl Explorer {
    pub(super) fn open_kind(&self, path: &Path) -> OpenKind {
        let name = pf::file_name(path).to_lowercase();
        let prefab = path.parent().is_some_and(|p| pf::file_name(p) == PREFABS);
        if is_shape(&name) || name.ends_with(".luau") {
            OpenKind::Editor
        } else if name.ends_with(".ron") && !prefab && (is_scene_2d(path) || is_space_scene(path)) {
            OpenKind::World
        } else {
            OpenKind::System
        }
    }

    /// Свойства выбранного справа.
    pub(super) fn details(&mut self, ui: &mut Ui) {
        let picked: Vec<Item> = self
            .selected
            .iter()
            .filter_map(|p| self.items.iter().find(|i| &i.path == p).cloned())
            .collect();
        match picked.as_slice() {
            [] => {
                let title = self.dir_title();
                let files = self.items.iter().filter(|i| !i.folder).count();
                let dirs = self.items.len() - files;
                heading(ui, &title);
                ui.label(RichText::new("Папка").color(MUTED));
                ui.add_space(GAP_L);
                fact(ui, "Папок", &dirs.to_string());
                fact(ui, "Файлов", &files.to_string());
                let total: u64 = self.items.iter().map(|i| i.size).sum();
                fact(ui, "Размер файлов", &size_text(total));
                if let Some(rel) = self.rel(&self.dir) {
                    fact(ui, "Где", &rel);
                }
                ui.add_space(GAP_XL);
                ui.label(
                    RichText::new(
                        "Двойной щелчок по файлу открывает его редактор. Правая кнопка — меню.\n\
                         Перетащите файлы на папку, чтобы перенести их.",
                    )
                    .small()
                    .color(MUTED),
                );
            }
            [item] => self.one_details(ui, item),
            many => {
                heading(ui, &format!("Выбрано: {}", many.len()));
                let dirs = many.iter().filter(|i| i.folder).count();
                fact(ui, "Папок", &dirs.to_string());
                fact(ui, "Файлов", &(many.len() - dirs).to_string());
                let total: u64 = many.iter().map(|i| i.size).sum();
                fact(ui, "Размер файлов", &size_text(total));
                self.label_picker(ui);
            }
        }
    }

    pub(super) fn one_details(&mut self, ui: &mut Ui, item: &Item) {
        // Большая плитка-образец вида файла. Миниатюра модели растёт вместе с шириной
        // панели, но не больше, чем позволяет картинка (иначе станет мыльной).
        let pic = item
            .has_thumb()
            .then(|| self.thumbs.get(&item.path, ui.input(|i| i.time), true))
            .flatten();
        let width = ui.available_width();
        let height = match pic {
            Some(_) => {
                let most = thumbs::SIZE as f32 * THUMB_STRETCH / ui.ctx().pixels_per_point();
                (width - 2.0 * GAP_S).min(most).max(120.0 - 2.0 * GAP_S) + 2.0 * GAP_S
            }
            None => 120.0,
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        thumb(ui.painter(), rect, item, false, pic);
        ui.add_space(GAP_L);
        heading(ui, &item.name);
        ui.label(RichText::new(capital(item.kind)).color(item.color));
        ui.add_space(GAP_L);
        if item.folder {
            let n = read_dir(&item.path)
                .iter()
                .filter(|p| !pf::file_name(p).starts_with('.'))
                .count();
            fact(ui, "Внутри", &things_word(n));
        } else {
            fact(ui, "Размер", &size_text(item.size));
        }
        if let Some(m) = item.modified {
            fact(ui, "Изменён", &when_text(m));
        }
        self.media_fact(ui, item);
        if let Some(rel) = self.rel(&item.path) {
            fact(ui, "Где", &rel);
        }
        ui.add_space(GAP_L);
        let convertible = self.convertible().is_some();
        ui.horizontal(|ui| {
            let label = match (item.folder, self.open_kind(&item.path)) {
                (true, _) => "Открыть",
                (_, OpenKind::Editor) => "Открыть в редакторе",
                (_, OpenKind::World) => "Открыть в «Мире»",
                (_, OpenKind::System) => "Открыть",
            };
            let b = egui::Button::new(RichText::new(label).color(ON_ACCENT)).fill(ACCENT);
            if ui.add(b).clicked() {
                self.open_item(&item.path);
            }
            if ui
                .button("В проводнике")
                .on_hover_text("Показать в проводнике Windows")
                .clicked()
            {
                self.out.push(Out::Reveal(item.path.clone()));
            }
        });
        if convertible
            && ui
                .button("Конвертировать…")
                .on_hover_text("Звук — в OGG или WAV, картинку — в PNG или JPEG")
                .clicked()
        {
            self.ask_convert();
        }
        self.label_picker(ui);
        // Где используется (считается раз на выбор: просмотр всех .ron проекта).
        if self.used.as_ref().is_none_or(|(p, _)| p != &item.path)
            && let Some(project) = &self.project
        {
            self.used = Some((item.path.clone(), pf::used_in(project, &item.path)));
        }
        ui.add_space(GAP_XL);
        ui.label(RichText::new("Где используется").color(TEXT).strong());
        ui.add_space(GAP_S);
        let used = self
            .used
            .as_ref()
            .map(|(_, u)| u.clone())
            .unwrap_or_default();
        if used.is_empty() {
            ui.label(
                RichText::new("Ни одна сцена или модель на него не ссылается")
                    .small()
                    .color(MUTED),
            );
        }
        for (file, n) in used {
            let name = self.rel(&file).unwrap_or_else(|| pf::file_name(&file));
            let text = if n > 1 {
                format!("{name}  ×{n}")
            } else {
                name
            };
            let r = ui.add(
                egui::Button::new(RichText::new(text).color(SELECT))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE),
            );
            if r.on_hover_text("Показать этот файл").clicked()
                && let Some(dir) = file.parent()
            {
                self.go(dir.to_path_buf());
                self.selected = vec![file.clone()];
                self.anchor = Some(file.clone());
                self.scroll_to = true;
            }
        }
        if !item.folder {
            ui.add_space(GAP_M);
            ui.label(
                RichText::new("Переименование и перенос сами поправят пути в сценах и моделях.")
                    .small()
                    .color(MUTED),
            );
        }
    }

    /// Путь от папки проекта: «scenes/3d/models».
    pub(super) fn rel(&self, p: &Path) -> Option<String> {
        let r = p.strip_prefix(self.project.as_ref()?).ok()?;
        let s = r.to_string_lossy().replace('\\', "/");
        Some(if s.is_empty() {
            "Проект".into()
        } else {
            s
        })
    }

    pub(super) fn status(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let (n, picked) = if self.in_bin {
                (self.bin.len(), self.bin_picked.len())
            } else {
                (self.items.len(), self.selected.len())
            };
            let mut text = things_word(n);
            if picked > 0 {
                text.push_str(&format!("  ·  выбрано {picked}"));
            }
            if let Some((items, cut)) = &self.clipboard {
                text.push_str(&format!(
                    "  ·  в буфере {} ({})",
                    items.len(),
                    if *cut {
                        "вырезано"
                    } else {
                        "копия"
                    }
                ));
            }
            ui.label(RichText::new(text).small().color(MUTED));
            if let Some((note, error)) = &self.note {
                ui.add_space(GAP_XL);
                ui.label(
                    RichText::new(note)
                        .small()
                        .color(if *error { BAD } else { TEXT_DIM }),
                );
            }
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpenKind {
    Editor,
    World,
    System,
}

pub(super) fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(FONT_HEADING).color(Color32::WHITE));
}

pub(super) fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(110.0, 18.0), Sense::hover());
        ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(FONT_BODY),
            MUTED,
        );
        ui.add(egui::Label::new(RichText::new(value).color(TEXT_DIM)).wrap());
    });
}

pub(super) fn sep(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(GAP_L * 2.0, 22.0), Sense::hover());
    ui.painter()
        .vline(r.center().x, r.y_range(), Stroke::new(LINE, BORDER_STRONG));
}
