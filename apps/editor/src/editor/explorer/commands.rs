//! Полоса команд и меню по правой кнопке (у файла и у пустого места папки).

use super::*;

impl Explorer {
    /// Команды: создать, вырезать, копировать, вставить, переименовать, удалить, отмена,
    /// сортировка, вид.
    pub(super) fn command_bar(&mut self, ui: &mut Ui, busy: &Busy) {
        let any = !self.selected.is_empty();
        let movable = any && self.selected.iter().all(|p| !self.is_fixed(p));
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = GAP_XS;
            let can_make = !self.is_root(&self.dir);
            ui.add_enabled_ui(can_make, |ui| {
                let label = RichText::new("+  Создать").color(ON_ACCENT);
                let b = egui::Button::new(label).fill(ACCENT);
                let r = ui
                    .add(b)
                    .on_hover_text("Новая папка, сцена, модель или скрипт (Ctrl+N)");
                if r.clicked() {
                    self.ask_create(self.dir.clone(), NewKind::Folder);
                }
                r.on_disabled_hover_text(
                    "Откройте scenes или assets: прямо в «Проект» класть нельзя",
                );
            });
            ui.add_space(GAP_L);
            sep(ui);
            if icon(ui, Glyph::Cut, "Вырезать (Ctrl+X)", movable).clicked() {
                self.clipboard = Some((self.selected.clone(), true));
            }
            if icon(ui, Glyph::Copy, "Копировать (Ctrl+C)", any).clicked() {
                self.clipboard = Some((self.selected.clone(), false));
            }
            let can_paste = self.clipboard.is_some() && can_make;
            if icon(ui, Glyph::Paste, "Вставить (Ctrl+V)", can_paste).clicked() {
                self.paste(busy);
            }
            if icon(
                ui,
                Glyph::Rename,
                "Переименовать (F2); несколько выбранных — все сразу",
                movable,
            )
            .clicked()
            {
                if self.selected.len() > 1 {
                    self.ask_many();
                } else if let Some(p) = self.selected.last().cloned() {
                    self.renaming = Some((p.clone(), pf::file_name(&p), true));
                }
            }
            if icon(ui, Glyph::Trash, "Удалить (Delete). Ctrl+Z вернёт", movable).clicked()
            {
                self.delete(busy);
            }
            // «Отменить» и «Вернуть» — общие кнопки в верхней полосе окна.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = GAP_XS;
                let reveal = self.selected.last().cloned().unwrap_or(self.dir.clone());
                if icon(ui, Glyph::Folder, "Показать в проводнике Windows", true).clicked()
                {
                    self.out.push(Out::Reveal(reveal));
                }
                if ui
                    .button("Здоровье")
                    .on_hover_text(
                        "Одинаковые файлы, самые тяжёлые и те, что нигде не используются",
                    )
                    .clicked()
                {
                    self.open_health();
                }
                if ui
                    .button("Проверить проект")
                    .on_hover_text(
                        "Все проверки разом: уровни, модели, скрипты, экраны, сюжет, данные, \
                         проходимость игры и ссылки на файлы",
                    )
                    .clicked()
                {
                    self.run_check();
                }
                sep(ui);
                if toggle(
                    ui,
                    Glyph::List,
                    "Список: имя, вид, дата, размер",
                    self.view == ViewKind::List,
                )
                .clicked()
                {
                    self.view = ViewKind::List;
                }
                if toggle(ui, Glyph::Tiles, "Плитки", self.view == ViewKind::Tiles).clicked()
                {
                    self.view = ViewKind::Tiles;
                }
                sep(ui);
                let arrow = if self.desc { "↓" } else { "↑" };
                self.filter_button(ui);
                ui.menu_button(
                    format!("Сортировка: {} {arrow}", self.sort.label()),
                    |ui| {
                        for s in SortBy::ALL {
                            if ui.radio(self.sort == s, s.label()).clicked() {
                                self.set_sort(s, self.desc);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.radio(!self.desc, "По возрастанию").clicked() {
                            self.set_sort(self.sort, false);
                            ui.close();
                        }
                        if ui.radio(self.desc, "По убыванию").clicked() {
                            self.set_sort(self.sort, true);
                            ui.close();
                        }
                    },
                );
            });
        });
    }

    pub(super) fn set_sort(&mut self, by: SortBy, desc: bool) {
        self.sort = by;
        self.desc = desc;
        sort_items(&mut self.items, by, desc);
    }

    pub(super) fn item_menu(&mut self, m: &mut Menu<'_>, item: &Item, busy: &Busy) {
        let fixed = self.is_fixed(&item.path);
        let (open_icon, open_label) = if item.folder {
            ("folder-open", "Открыть папку")
        } else {
            match self.open_kind(&item.path) {
                OpenKind::Editor => ("square-pen", "Открыть в редакторе"),
                OpenKind::World => ("map", "Открыть в «Мире»"),
                OpenKind::System => ("external-link", "Открыть программой Windows"),
            }
        };
        if m.item(open_icon, open_label).key("Enter").clicked() {
            self.open_item(&item.path);
        }
        if item.folder {
            self.pin_menu_item(m, &item.path);
        }
        if !item.folder
            && self.open_kind(&item.path) != OpenKind::System
            && m.item("file-text", "Открыть как текст (программой Windows)")
                .clicked()
        {
            self.out.push(Out::OpenFile(item.path.clone()));
        }
        self.base_menu_items(m, item);
        if !self.in_shelf(&item.path)
            && !self.is_root(&item.path)
            && m.item("folder-output", "Скопировать в другой проект…")
                .hint("Вместе со всем, что оно использует")
                .clicked()
        {
            if !self.selected.contains(&item.path) {
                self.selected = vec![item.path.clone()];
            }
            self.ask_migrate();
        }
        if item.folder
            && !self.is_root(&item.path)
            && m.item("plus", "Создать здесь…")
                .hint("Новая папка, сцена, модель или скрипт в этой папке")
                .clicked()
        {
            self.ask_create(item.path.clone(), NewKind::Folder);
        }
        m.separator();
        if m.item("scissors", "Вырезать")
            .key("Ctrl+X")
            .enabled(!fixed)
            .clicked()
        {
            self.clipboard = Some((self.selected.clone(), true));
        }
        if m.item("copy", "Копировать").key("Ctrl+C").clicked() {
            self.clipboard = Some((self.selected.clone(), false));
        }
        if item.folder
            && self.clipboard.is_some()
            && !self.is_root(&item.path)
            && m.item("clipboard-paste", "Вставить в эту папку").clicked()
        {
            let dir = item.path.clone();
            if let Some((items, cut)) = self.clipboard.clone()
                && let Some(project) = self.project.clone()
            {
                if cut {
                    self.move_into(items, &dir, busy);
                    self.clipboard = None;
                } else {
                    match pf::copy_into(&project, &dir, &items) {
                        Ok(done) => self.did(done),
                        Err(e) => self.say(e, true),
                    }
                }
            }
        }
        m.separator();
        let many = self.selected.len() > 1 && self.selected.contains(&item.path);
        let label = if many {
            format!("Переименовать {}…", things_word(self.selected.len()))
        } else {
            "Переименовать".to_owned()
        };
        if m.item("pencil", label).key("F2").enabled(!fixed).clicked() {
            if many {
                self.ask_many();
            } else {
                self.renaming = Some((item.path.clone(), item.name.clone(), true));
            }
        }
        if m.item("trash", "Удалить")
            .key("Delete")
            .enabled(!fixed)
            .danger()
            .hint("В корзину проекта: оттуда можно вернуть")
            .clicked()
        {
            self.delete(busy);
        }
        m.separator();
        if self.convertible().is_some()
            && m.item("refresh-cw", "Конвертировать…")
                .hint("Звук — в OGG или WAV, картинку — в PNG или JPEG")
                .clicked()
        {
            self.ask_convert();
        }
        if crate::editor::icon_library::is_icons_place(&item.path)
            && m.item("library", "Библиотека значков")
                .hint("Все значки наборов и свои из ui/icons, крупно, с поиском")
                .clicked()
        {
            crate::editor::icon_library::ask_open(&m.ctx());
        }
        if crate::editor::font_library::is_fonts_place(&item.path)
            && m.item("type", "Шрифты Google Fonts…")
                .hint("Найти открытый шрифт, посмотреть на своём тексте и добавить в проект")
                .clicked()
        {
            crate::editor::font_library::ask_open(&m.ctx());
        }
        m.sub("tag", "Метки", |m| self.label_menu(m));
        m.sub("flag", "Готовность", |m| self.stage_menu(m));
        if m.item("folder-search", "Показать в проводнике Windows")
            .clicked()
        {
            self.out.push(Out::Reveal(item.path.clone()));
        }
    }

    pub(super) fn folder_menu(&mut self, m: &mut Menu<'_>, busy: &Busy) {
        let can_make = !self.is_root(&self.dir);
        if m.item("plus", "Создать…")
            .key("Ctrl+N")
            .enabled(can_make)
            .clicked()
        {
            self.ask_create(self.dir.clone(), NewKind::Folder);
        }
        if m.item("clipboard-paste", "Вставить")
            .key("Ctrl+V")
            .enabled(can_make && self.clipboard.is_some())
            .clicked()
        {
            self.paste(busy);
        }
        if m.item("undo-2", "Отменить")
            .key("Ctrl+Z")
            .enabled(!self.undo.is_empty())
            .clicked()
        {
            self.undo();
        }
        if crate::editor::icon_library::is_icons_place(&self.dir)
            && m.item("library", "Библиотека значков").clicked()
        {
            crate::editor::icon_library::ask_open(&m.ctx());
        }
        if self.project.is_some() {
            self.pack_menu(m);
        }
        m.separator();
        if m.item("refresh-cw", "Перечитать папку").clicked() {
            self.refresh();
        }
        if m.item("folder-search", "Показать в проводнике Windows")
            .clicked()
        {
            self.out.push(Out::Reveal(self.dir.clone()));
        }
    }
}
