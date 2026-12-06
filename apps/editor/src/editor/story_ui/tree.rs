//! Дерево «Сюжета»: меню правой кнопки, удаление с вопросом и «Избранное» (пожелания
//! Романа). Правая кнопка по разделу — «Создать» элемент этого раздела; по элементу —
//! «Открыть в новой вкладке», «В избранное», «Переименовать…», «Удалить…».
//!
//! Избранное хранится в `story/izbrannoe.txt` (по строке на заметку: `d:имя`, `c:имя`,
//! `q:имя`, `l:код`, `vars`). Это заметка редактора: игра её не читает.

use std::path::Path;

use egui::{Align, CursorIcon, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};

use super::{
    Folder, INDENT, Item, StoryUi, backlinks, exists, file_of, item_title, lang, lang_name, muted,
    tree_row,
};
use crate::editor::story_refs;
use crate::editor::theme::*;

/// Высота строки-заголовка «Избранного».
pub(super) const FAV_HEAD: f32 = 28.0;
/// Высота развёрнутого «Избранного» по умолчанию.
pub(super) const FAV_H: f32 = 180.0;

/// Файл избранного в папке `story/`.
const FAV_FILE: &str = "izbrannoe.txt";

fn item_key(item: &Item) -> String {
    match item {
        Item::Vars => "vars".into(),
        Item::Character(id) => format!("c:{id}"),
        Item::Dialog(id) => format!("d:{id}"),
        Item::Quest(id) => format!("q:{id}"),
        Item::Lang(code) => format!("l:{code}"),
        Item::Page(name) => format!("p:{name}"),
        Item::Location(id) => format!("m:{id}"),
    }
}

fn key_item(key: &str) -> Option<Item> {
    if key == "vars" {
        return Some(Item::Vars);
    }
    let (kind, id) = key.split_once(':')?;
    let id = id.to_string();
    Some(match kind {
        "c" => Item::Character(id),
        "d" => Item::Dialog(id),
        "q" => Item::Quest(id),
        "l" => Item::Lang(id),
        "p" => Item::Page(id),
        "m" => Item::Location(id),
        _ => return None,
    })
}

/// Прочитать избранное из папки `story/`.
pub(super) fn load_favorites(dir: &Path) -> Vec<Item> {
    std::fs::read_to_string(dir.join(FAV_FILE))
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .filter_map(key_item)
                .collect()
        })
        .unwrap_or_default()
}

fn save_favorites(dir: &Path, fav: &[Item]) -> std::io::Result<()> {
    let path = dir.join(FAV_FILE);
    if fav.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut text = String::from("# Избранное редактора «Сюжета» (игра его не читает).\n");
    for it in fav {
        text.push_str(&item_key(it));
        text.push('\n');
    }
    std::fs::create_dir_all(dir)?;
    crate::editor::disk::write(path, text)
}

/// Пятиконечная звезда: залитая (в избранном) или контуром.
fn paint_star(p: &egui::Painter, c: Pos2, r: f32, filled: bool, color: egui::Color32) {
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            c + vec2(a.cos() * rr, a.sin() * rr)
        })
        .collect();
    if filled {
        // Невыпуклую звезду закрашиваем треугольниками от середины.
        for i in 0..10 {
            p.add(egui::Shape::convex_polygon(
                vec![c, pts[i], pts[(i + 1) % 10]],
                color,
                Stroke::NONE,
            ));
        }
    } else {
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.2, color)));
    }
}

/// Что попросили в дереве. Выполняется в конце кадра и только в проходе, который не
/// выбросят: egui иногда рисует кадр дважды с тем же нажатием (например, когда впервые
/// показывает подсказку), и звёздочка переключалась туда и обратно.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TreeAction {
    Favorite(Item),
    OpenNew(Item),
    Rename(reyvec_story::rename::Kind, String),
    Delete(Item),
    Create(Folder),
    AddLang(String),
    /// Открыть заметку и поставить курсор в её заголовок (имя).
    RenamePage(Item),
    /// Развернуть или свернуть «Избранное».
    FavPanel,
}

impl StoryUi {
    /// Выполнить просьбы дерева этого кадра (см. [`TreeAction`]).
    pub(super) fn tree_actions(&mut self, ctx: &egui::Context) {
        let todo = std::mem::take(&mut self.tree_todo);
        if ctx.will_discard() {
            return;
        }
        for a in todo {
            match a {
                TreeAction::Favorite(item) => self.toggle_favorite(&item),
                TreeAction::OpenNew(item) => self.open(item, true),
                TreeAction::Rename(kind, id) => self.ask_rename(kind, &id),
                TreeAction::Delete(item) => self.deleting = Some(item),
                TreeAction::Create(f) => self.create(f),
                TreeAction::AddLang(code) => self.add_lang(&code),
                TreeAction::RenamePage(item) => {
                    self.open(item, false);
                    self.page.focus_title = true;
                }
                TreeAction::FavPanel => self.fav_open = !self.fav_open,
            }
        }
    }

    /// Заметка в избранном.
    pub(super) fn is_favorite(&self, item: &Item) -> bool {
        self.favorites.contains(item)
    }

    /// Добавить в избранное или убрать оттуда.
    pub(super) fn toggle_favorite(&mut self, item: &Item) {
        if let Some(i) = self.favorites.iter().position(|f| f == item) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(item.clone());
            self.fav_open = true;
        }
        self.store_favorites();
    }

    pub(super) fn store_favorites(&mut self) {
        if let Some(dir) = self.dir.clone()
            && let Err(e) = save_favorites(&dir, &self.favorites)
        {
            self.out
                .push((BAD, format!("Сюжет: не записать избранное: {e}")).into());
        }
    }

    /// Строка заметки в дереве со звёздочкой избранного справа (видна при наведении или
    /// всегда, если заметка в избранном). Возвращает ответ строки; щелчок по звезде
    /// меняет избранное сам.
    /// `place` отличает одну и ту же заметку в дереве и в «Избранном».
    pub(super) fn item_row(
        &mut self,
        ui: &mut Ui,
        place: &str,
        item: &Item,
        title: &str,
        indent: f32,
    ) -> egui::Response {
        let cur = self.current();
        let r = tree_row(
            ui,
            title,
            indent,
            cur.as_ref() == Some(item),
            self.dirty.contains(item),
        );
        let fav = self.is_favorite(item);
        let star = Rect::from_center_size(
            Pos2::new(r.rect.max.x - 26.0, r.rect.center().y),
            vec2(18.0, 18.0),
        );
        let s = ui.interact(
            star,
            Id::unique(("story-star", place, item_key(item))),
            Sense::click(),
        );
        if fav || r.hovered() || s.hovered() {
            let color = if fav {
                ACCENT
            } else if s.hovered() {
                TEXT
            } else {
                MUTED
            };
            paint_star(ui.painter(), star.center(), 6.0, fav, color);
        }
        if s.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let s = s.on_hover_text(if fav {
            "Убрать из избранного"
        } else {
            "В избранное"
        });
        if s.clicked() {
            self.tree_todo.push(TreeAction::Favorite(item.clone()));
        }
        r
    }

    /// Меню правой кнопки по заметке.
    pub(super) fn item_menu(&mut self, r: &egui::Response, item: &Item) {
        r.context_menu(|ui| {
            ui.set_min_width(200.0);
            if ui.button("Открыть в новой вкладке").clicked() {
                self.tree_todo.push(TreeAction::OpenNew(item.clone()));
                ui.close();
            }
            let fav = if self.is_favorite(item) {
                "Убрать из избранного"
            } else {
                "В избранное"
            };
            if ui.button(fav).clicked() {
                self.tree_todo.push(TreeAction::Favorite(item.clone()));
                ui.close();
            }
            if let Some((kind, id)) = story_refs::name_of(item) {
                ui.separator();
                if ui.button("Переименовать…").clicked() {
                    self.tree_todo
                        .push(TreeAction::Rename(kind, id.to_string()));
                    ui.close();
                }
            }
            let page = matches!(item, Item::Page(_));
            if page {
                ui.separator();
                if ui.button("Переименовать…").clicked() {
                    // Имя заметки правится в её заголовке, как в Obsidian.
                    self.tree_todo.push(TreeAction::RenamePage(item.clone()));
                    ui.close();
                }
            }
            if *item != Item::Vars {
                if story_refs::name_of(item).is_none() && !page {
                    ui.separator();
                }
                if ui.button(RichText::new("Удалить…").color(BAD)).clicked() {
                    self.tree_todo.push(TreeAction::Delete(item.clone()));
                    ui.close();
                }
            }
        });
    }

    /// Меню правой кнопки по разделу: создать элемент этого раздела.
    pub(super) fn folder_menu(&mut self, r: &egui::Response, f: Folder) {
        r.context_menu(|ui| {
            ui.set_min_width(200.0);
            match f {
                Folder::Characters | Folder::Dialogs | Folder::Quests | Folder::Locations => {
                    let name = match f {
                        Folder::Characters => "Создать персонажа",
                        Folder::Dialogs => "Создать диалог",
                        Folder::Locations => "Создать место",
                        _ => "Создать задание",
                    };
                    if ui.button(name).clicked() {
                        self.tree_todo.push(TreeAction::Create(f));
                        ui.close();
                    }
                }
                Folder::Pages => {
                    if ui.button("Создать заметку").clicked() {
                        self.tree_todo.push(TreeAction::Create(f));
                        ui.close();
                    }
                }
                Folder::Lang => {
                    ui.menu_button("Создать язык перевода", |ui| {
                        let free: Vec<&str> = lang::LANGS
                            .iter()
                            .copied()
                            .filter(|l| !self.story.lang.contains_key(*l))
                            .collect();
                        if free.is_empty() {
                            muted(ui, "Все языки из списка уже есть");
                        }
                        for l in free {
                            if ui.button(lang_name(l)).clicked() {
                                self.tree_todo.push(TreeAction::AddLang(l.to_string()));
                                ui.close();
                            }
                        }
                    });
                }
            }
            if f != Folder::Lang && ui.button("Новая папка…").clicked() {
                self.ask_new_folder(f);
                ui.close();
            }
        });
    }

    /// Окно «Удалить?»: что удаляется, кто на это ссылается, куда денется файл.
    pub(super) fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(item) = self.deleting.clone() else {
            return;
        };
        let title = item_title(&self.story, &item);
        let file = file_of(&self.story, &item);
        let links = backlinks(&self.story, &item);
        let uses = story_refs::name_of(&item)
            .map(|(k, id)| story_refs::script_uses(&self.scripts, k, id))
            .unwrap_or_default();
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("story-delete")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(
                RichText::new(format!("Удалить «{title}»?"))
                    .size(FONT_HEADING)
                    .color(egui::Color32::WHITE),
            );
            ui.add_space(GAP_S);
            ui.label(
                RichText::new(format!("Файл story/{file} уедет в корзину проекта: вернуть его можно в «Ассетах» → «Корзина»."))
                    .color(TEXT_DIM),
            );
            if !links.is_empty() || !uses.is_empty() {
                ui.add_space(GAP_M);
                ui.label(
                    RichText::new(format!(
                        "На него ссылаются: {} в сюжете, {} в скриптах. Эти ссылки станут ошибками в «Проверке».",
                        links.len(),
                        uses.len()
                    ))
                    .color(ACCENT),
                );
                for (from, why) in links.iter().take(6) {
                    ui.label(
                        RichText::new(format!("{} — {why}", item_title(&self.story, from)))
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                }
                if links.len() > 6 {
                    muted(ui, &format!("и ещё {}", links.len() - 6));
                }
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("Удалить").color(egui::Color32::WHITE)).fill(BAD))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.deleting = None;
                self.delete(&item);
            }
            Some(false) => self.deleting = None,
            None => {}
        }
    }

    /// Удалить заметку: убрать из сюжета, файл — в корзину проекта.
    pub(super) fn delete(&mut self, item: &Item) {
        self.save_dirty();
        let rel = file_of(&self.story, item);
        let s = &mut self.story;
        let removed = match item {
            Item::Vars => false,
            Item::Character(id) => {
                s.files.remove(&format!("c:{id}"));
                s.characters.remove(id).is_some()
            }
            Item::Dialog(id) => {
                s.files.remove(&format!("d:{id}"));
                s.dialogs.remove(id).is_some()
            }
            Item::Quest(id) => {
                s.files.remove(&format!("q:{id}"));
                s.quests.remove(id).is_some()
            }
            Item::Lang(code) => s.lang.remove(code).is_some(),
            Item::Page(name) => {
                s.files.remove(&format!("p:{name}"));
                s.pages.remove(name).is_some()
            }
            Item::Location(id) => {
                s.files.remove(&format!("m:{id}"));
                s.locations.remove(id).is_some()
            }
        };
        if !removed {
            return;
        }
        if let (Some(project), Some(dir)) = (self.loaded_for.clone(), self.dir.clone()) {
            let path = dir.join(&rel);
            if path.exists()
                && let Err(e) = crate::editor::project_files::trash(&project, &[path])
            {
                self.out
                    .push((BAD, format!("Сюжет: не убрать файл {rel}: {e}")).into());
            }
        }
        self.rewatch();
        self.dirty.remove(item);
        let before = self.current();
        self.tabs.retain(|t| t != item);
        self.back.retain(|t| t != item);
        self.forward.retain(|t| t != item);
        self.active = match before.and_then(|b| self.tabs.iter().position(|t| *t == b)) {
            Some(i) => i,
            None => self.active.min(self.tabs.len().saturating_sub(1)),
        };
        if self.favorites.contains(item) {
            self.favorites.retain(|f| f != item);
            self.store_favorites();
        }
        if matches!(item, Item::Dialog(_)) {
            self.player = Default::default();
        }
        self.problems = reyvec_story::check::check(&mut self.story);
        self.out
            .push((GOOD, format!("Удалено: story/{rel} (в корзине проекта)")).into());
    }

    /// «Избранное» внизу левой панели: строка-заголовок, по щелчку разворачивается вверх,
    /// верхний край тянется мышью. `rect` — всё место под ним (заголовок и список).
    pub(super) fn favorites_panel(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter()
            .hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(LINE, BORDER));
        if self.fav_open {
            let edge =
                Rect::from_min_max(rect.min - vec2(0.0, 3.0), rect.right_top() + vec2(0.0, 3.0));
            let r = ui.interact(edge, Id::unique("story-fav-edge"), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if r.dragged() {
                self.fav_h = rect.height() - r.drag_delta().y;
            }
        }
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), FAV_HEAD));
        let r = ui.interact(head, Id::unique("story-fav-head"), Sense::click());
        if r.hovered() {
            ui.painter()
                .rect_filled(head.shrink2(vec2(0.0, 2.0)), RADIUS_S, HOVER);
        }
        super::paint_glyph(
            ui.painter(),
            Pos2::new(head.min.x + 10.0, head.center().y),
            super::Glyph::Chevron(self.fav_open),
            MUTED,
        );
        paint_star(
            ui.painter(),
            Pos2::new(head.min.x + 26.0, head.center().y),
            6.0,
            true,
            ACCENT,
        );
        ui.painter().text(
            Pos2::new(head.min.x + 38.0, head.center().y),
            egui::Align2::LEFT_CENTER,
            "Избранное",
            egui::FontId::proportional(FONT_BODY),
            TEXT_DIM,
        );
        let shown: Vec<Item> = self
            .favorites
            .iter()
            .filter(|f| exists(&self.story, f))
            .cloned()
            .collect();
        ui.painter().text(
            Pos2::new(head.max.x - 8.0, head.center().y),
            egui::Align2::RIGHT_CENTER,
            shown.len().to_string(),
            egui::FontId::proportional(FONT_SMALL),
            MUTED,
        );
        if r.on_hover_text("Избранные заметки: звёздочка в строке дерева или правая кнопка")
            .clicked()
        {
            self.tree_todo.push(TreeAction::FavPanel);
        }
        if !self.fav_open {
            return;
        }
        let body = Rect::from_min_max(head.left_bottom(), rect.max);
        let mut b = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("story-favorites")
            .auto_shrink([false, false])
            .show(&mut b, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if shown.is_empty() {
                    muted(ui, "Пусто. Нажмите ☆ у заметки в дереве.");
                }
                for item in shown {
                    let title = item_title(&self.story, &item);
                    let r = self.item_row(ui, "fav", &item, &title, INDENT);
                    self.item_clicks(ui, &r, &item);
                    self.item_menu(&r, &item);
                }
            });
    }

    /// Щелчок по строке заметки: открыть (с Ctrl или средней кнопкой — в новой вкладке).
    pub(super) fn item_clicks(&mut self, ui: &Ui, r: &egui::Response, item: &Item) {
        if r.clicked() {
            let ctrl = ui.input(|i| i.modifiers.command);
            self.open(item.clone(), ctrl);
        } else if r.middle_clicked() {
            self.open(item.clone(), true);
        }
    }

    /// Высота «Избранного» с учётом места: над ним остаётся хотя бы 120 точек дерева.
    pub(super) fn favorites_height(&self, total: f32) -> f32 {
        if self.fav_open {
            self.fav_h
                .clamp(FAV_HEAD + 60.0, (total - 120.0).max(FAV_HEAD + 60.0))
        } else {
            FAV_HEAD
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_roundtrip() {
        let dir = std::env::temp_dir().join(format!("reyvec-fav-{}", std::process::id()));
        let fav = vec![
            Item::Dialog("kuznec.privet".into()),
            Item::Vars,
            Item::Lang("en".into()),
            Item::Character("kuznec".into()),
            Item::Quest("molot".into()),
        ];
        save_favorites(&dir, &fav).unwrap();
        assert_eq!(load_favorites(&dir), fav);
        save_favorites(&dir, &[]).unwrap();
        assert!(load_favorites(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
