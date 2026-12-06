//! Подпапки и метки в дереве «Сюжета» (Сю.18).
//!
//! Заметки, персонажи, диалоги, задания и места можно раскладывать по папкам на диске
//! (`story/dialogs/Глава 1/…`): дерево показывает их вложенными, заметку перетаскивают
//! мышью на папку (или на заголовок раздела — обратно в корень), правая кнопка по папке —
//! создать вложенную, переименовать, удалить пустую. Игра читает подпапки так же
//! (`reyvec_story::files_in`), так что раскладка — только для автора.
//!
//! Метки — слова `#глава1` в тексте заметок: над разделом «Заметки» строка меток, щелчок
//! ставит `#метка` в поиск, и дерево показывает только заметки с этой меткой.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use egui::{Color32, FontId, Pos2, RichText, Sense, Stroke, Ui, vec2};

use super::super::theme::*;
use super::{Folder, Glyph, Item, StoryOut, StoryUi, file_of, muted, paint_glyph, snippet_row};
use crate::editor::story_refs::Hit;

/// Папка раздела на диске.
pub(super) fn section(f: Folder) -> &'static str {
    match f {
        Folder::Pages => reyvec_story::pages::DIR,
        Folder::Characters => "characters",
        Folder::Dialogs => "dialogs",
        Folder::Quests => "quests",
        Folder::Locations => "places",
        Folder::Lang => "lang",
    }
}

/// Раздел, в котором лежит заметка.
pub(super) fn folder_of(item: &Item) -> Option<Folder> {
    Some(match item {
        Item::Page(_) => Folder::Pages,
        Item::Character(_) => Folder::Characters,
        Item::Dialog(_) => Folder::Dialogs,
        Item::Quest(_) => Folder::Quests,
        Item::Location(_) => Folder::Locations,
        Item::Vars | Item::Lang(_) => return None,
    })
}

/// Ключ заметки в `Story::files`.
fn file_key(item: &Item) -> Option<String> {
    Some(match item {
        Item::Page(n) => format!("p:{n}"),
        Item::Character(id) => format!("c:{id}"),
        Item::Dialog(id) => format!("d:{id}"),
        Item::Quest(id) => format!("q:{id}"),
        Item::Location(id) => format!("m:{id}"),
        Item::Vars | Item::Lang(_) => return None,
    })
}

/// Подпапки раздела на диске (пути от папки раздела), до `MAX_DEPTH` уровней. В
/// «Персонажах» папки портретов (`characters/<id>/`) не считаются.
pub(super) fn scan(story: &Path, f: Folder, s: &reyvec_story::Story) -> Vec<String> {
    fn walk(
        at: &Path,
        rel: &str,
        depth: usize,
        skip: &dyn Fn(&str) -> bool,
        out: &mut Vec<String>,
    ) {
        let Ok(rd) = std::fs::read_dir(at) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if !p.is_dir() || name.starts_with('.') {
                continue;
            }
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if skip(&path) {
                continue;
            }
            out.push(path.clone());
            if depth > 1 {
                walk(&p, &path, depth - 1, skip, out);
            }
        }
    }
    if f == Folder::Lang {
        return Vec::new();
    }
    let skip = |path: &str| f == Folder::Characters && s.characters.contains_key(path);
    let mut out = Vec::new();
    walk(
        &story.join(section(f)),
        "",
        reyvec_story::MAX_DEPTH,
        &skip,
        &mut out,
    );
    sort_paths(&mut out);
    out
}

/// Порядок дерева: родитель перед детьми, по алфавиту внутри уровня.
fn sort_paths(v: &mut [String]) {
    v.sort_by(|a, b| {
        let a: Vec<String> = a.split('/').map(str::to_lowercase).collect();
        let b: Vec<String> = b.split('/').map(str::to_lowercase).collect();
        a.cmp(&b)
    });
}

/// Подпапка заметки внутри её раздела (`""` — корень).
pub(super) fn sub_of(s: &reyvec_story::Story, item: &Item) -> String {
    reyvec_story::subfolder(&file_of(s, item)).to_string()
}

/// Окно «имя папки»: новая (в `parent`) или переименование (`from`).
pub(super) struct FolderAsk {
    pub f: Folder,
    pub parent: String,
    pub from: Option<String>,
    pub name: String,
    pub error: String,
}

/// Можно ли так назвать папку.
fn check_folder_name(name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("пустое имя".into());
    }
    if n.starts_with('.') || n.chars().any(|c| "/\\:*?\"<>|".contains(c)) {
        return Err("в имени папки нельзя / \\ : * ? \" < > | и точку в начале".into());
    }
    Ok(())
}

impl StoryUi {
    /// Перечитать подпапки всех разделов (после чтения сюжета и своих правок).
    pub(super) fn rescan_folders(&mut self) {
        self.subdirs.clear();
        let Some(dir) = self.dir.clone() else { return };
        for (f, _) in super::FOLDERS {
            let subs = scan(&dir, f, &self.story);
            if !subs.is_empty() {
                self.subdirs.insert(section(f), subs);
            }
        }
    }

    /// Ряды открытого раздела: заметки корня, затем папки со своими заметками.
    pub(super) fn section_rows(
        &mut self,
        ui: &mut Ui,
        f: Folder,
        items: Vec<(Item, String)>,
        hits: &[Hit],
        query: &str,
        jump: &mut Option<Hit>,
    ) {
        if f == Folder::Pages {
            self.tag_strip(ui);
        }
        let mut by_sub: BTreeMap<String, Vec<(Item, String)>> = BTreeMap::new();
        for (item, title) in items {
            by_sub
                .entry(sub_of(&self.story, &item))
                .or_default()
                .push((item, title));
        }
        let filtering = !self.filter.trim().is_empty();
        // Папки: с диска и те, где лежат найденные заметки (с их родителями).
        let mut subs: BTreeSet<String> = if filtering {
            BTreeSet::new()
        } else {
            self.subdirs
                .get(section(f))
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect()
        };
        for sub in by_sub.keys().filter(|s| !s.is_empty()) {
            let mut at = sub.as_str();
            loop {
                subs.insert(at.to_string());
                match at.rsplit_once('/') {
                    Some((up, _)) => at = up,
                    None => break,
                }
            }
        }
        let mut subs: Vec<String> = subs.into_iter().collect();
        sort_paths(&mut subs);
        if let Some(root) = by_sub.remove("") {
            for (item, title) in root {
                self.tree_item(ui, &item, &title, INDENT, hits, query, jump);
            }
        }
        let sec = section(f);
        for sub in subs {
            let hidden = sub
                .match_indices('/')
                .any(|(i, _)| self.closed_dirs.contains(&format!("{sec}/{}", &sub[..i])));
            if hidden {
                continue;
            }
            let depth = sub.matches('/').count() as f32;
            let key = format!("{sec}/{sub}");
            let open = filtering || !self.closed_dirs.contains(&key);
            let count: usize = by_sub
                .iter()
                .filter(|(s, _)| *s == &sub || s.starts_with(&format!("{sub}/")))
                .map(|(_, v)| v.len())
                .sum();
            let name = sub.rsplit('/').next().unwrap_or(&sub);
            let r = subfolder_row(ui, name, count, open, INDENT * (depth + 1.0));
            if r.clicked() {
                if open {
                    self.closed_dirs.insert(key.clone());
                } else {
                    self.closed_dirs.remove(&key);
                }
            }
            self.drop_into(ui, &r, f, &sub);
            let empty = count == 0
                && !self
                    .subdirs
                    .get(sec)
                    .is_some_and(|d| d.iter().any(|d| d.starts_with(&format!("{sub}/"))));
            self.subfolder_menu(&r, f, &sub, empty);
            if open && let Some(list) = by_sub.get(&sub).cloned() {
                for (item, title) in list {
                    self.tree_item(ui, &item, &title, INDENT * (depth + 2.0), hits, query, jump);
                }
            }
        }
    }

    /// Ряд заметки в дереве с найденными строками под ним; ряд можно тащить на папку.
    #[allow(clippy::too_many_arguments)]
    fn tree_item(
        &mut self,
        ui: &mut Ui,
        item: &Item,
        title: &str,
        indent: f32,
        hits: &[Hit],
        query: &str,
        jump: &mut Option<Hit>,
    ) {
        let r = self.item_row(ui, "tree", item, title, indent);
        let r = r.on_hover_text(
            "Ctrl+щелчок или средняя кнопка — в новой вкладке, правая — меню; тащите на папку, \
             чтобы переложить",
        );
        if folder_of(item).is_some() && r.drag_started() {
            egui::DragAndDrop::set_payload(ui.ctx(), item.clone());
        }
        self.item_clicks(ui, &r, item);
        self.item_menu(&r, item);
        let mine: Vec<_> = hits.iter().filter(|h| h.item == *item).collect();
        for h in mine.iter().take(super::SNIPPETS) {
            if snippet_row(ui, &h.text, query).clicked() {
                *jump = Some((*h).clone());
            }
        }
        if mine.len() > super::SNIPPETS {
            ui.horizontal(|ui| {
                ui.add_space(indent + INDENT + 8.0);
                muted(ui, &format!("и ещё {}", mine.len() - super::SNIPPETS));
            });
        }
    }

    /// Ряд принимает перетащенную заметку своего раздела: она переезжает в папку `sub`.
    pub(super) fn drop_into(&mut self, ui: &Ui, r: &egui::Response, f: Folder, sub: &str) {
        let fits = |i: &Item| folder_of(i) == Some(f);
        if let Some(p) = r.dnd_hover_payload::<Item>()
            && fits(&p)
        {
            ui.painter().rect_stroke(
                r.rect,
                RADIUS_S,
                Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(p) = r.dnd_release_payload::<Item>()
            && fits(&p)
        {
            self.move_item(&p, sub);
        }
    }

    /// Переложить заметку в подпапку `sub` её раздела (`""` — в корень).
    pub(super) fn move_item(&mut self, item: &Item, sub: &str) {
        let (Some(dir), Some(f), Some(key)) = (self.dir.clone(), folder_of(item), file_key(item))
        else {
            return;
        };
        let from = file_of(&self.story, item);
        let file = from.rsplit('/').next().unwrap_or(&from).to_string();
        let to = if sub.is_empty() {
            format!("{}/{file}", section(f))
        } else {
            format!("{}/{sub}/{file}", section(f))
        };
        if to == from {
            return;
        }
        if dir.join(&to).exists() {
            self.out.push(StoryOut::Log(
                BAD,
                format!("Сюжет: в папке уже есть файл {file}"),
            ));
            return;
        }
        // Сначала записать несохранённое: переносим файл с правками.
        self.save_dirty();
        let moved = dir
            .join(&to)
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(dir.join(&from), dir.join(&to)));
        match moved {
            Ok(()) => {
                self.story.files.insert(key, to);
                self.after_disk_change(&dir);
            }
            Err(e) => self.out.push(StoryOut::Log(
                BAD,
                format!("Сюжет: не переложить {from}: {e}"),
            )),
        }
    }

    /// Свои правки папок на диске: перечитать список папок, не принимать их за чужие.
    fn after_disk_change(&mut self, dir: &Path) {
        self.watch.reset(dir, "ron");
        self.watch_md.reset(dir, reyvec_story::pages::EXT);
        self.rescan_folders();
        self.out.push(StoryOut::FilesChanged);
    }

    fn subfolder_menu(&mut self, r: &egui::Response, f: Folder, sub: &str, empty: bool) {
        r.context_menu(|ui| {
            let what = match f {
                Folder::Pages => "Создать заметку здесь",
                Folder::Characters => "Создать персонажа здесь",
                Folder::Dialogs => "Создать диалог здесь",
                Folder::Quests => "Создать задание здесь",
                Folder::Locations => "Создать место здесь",
                Folder::Lang => "",
            };
            if !what.is_empty() && ui.button(what).clicked() {
                self.create(f);
                if let Some(item) = self.current()
                    && folder_of(&item) == Some(f)
                {
                    self.move_item(&item, sub);
                }
                ui.close();
            }
            if ui.button("Новая папка внутри…").clicked() {
                self.folder_ask = Some(FolderAsk {
                    f,
                    parent: sub.into(),
                    from: None,
                    name: String::new(),
                    error: String::new(),
                });
                ui.close();
            }
            if ui.button("Переименовать папку…").clicked() {
                self.folder_ask = Some(FolderAsk {
                    f,
                    parent: sub.rsplit_once('/').map_or("", |(p, _)| p).into(),
                    from: Some(sub.into()),
                    name: sub.rsplit('/').next().unwrap_or(sub).into(),
                    error: String::new(),
                });
                ui.close();
            }
            let del = ui
                .add_enabled(empty, egui::Button::new("Удалить пустую папку"))
                .on_disabled_hover_text("В папке что-то лежит: сначала переложите заметки");
            if del.clicked() {
                self.remove_folder(f, sub);
                ui.close();
            }
        });
    }

    fn remove_folder(&mut self, f: Folder, sub: &str) {
        let Some(dir) = self.dir.clone() else { return };
        let path = dir.join(section(f)).join(sub);
        match std::fs::remove_dir(&path) {
            Ok(()) => self.after_disk_change(&dir),
            Err(e) => self.out.push(StoryOut::Log(
                BAD,
                format!("Сюжет: папка не удалилась (в ней есть файлы?): {e}"),
            )),
        }
    }

    /// Создать или переименовать папку по окну «имя папки». `Err` — что не так с именем.
    pub(super) fn apply_folder(&mut self, ask: &FolderAsk) -> Result<(), String> {
        check_folder_name(&ask.name)?;
        let Some(dir) = self.dir.clone() else {
            return Err("нет папки сюжета".into());
        };
        let name = ask.name.trim();
        let sec = section(ask.f);
        let new = if ask.parent.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", ask.parent)
        };
        if ask.parent.matches('/').count() + 1 >= reyvec_story::MAX_DEPTH && ask.from.is_none() {
            return Err(format!(
                "глубже {} уровней игра папки не читает",
                reyvec_story::MAX_DEPTH
            ));
        }
        let to = dir.join(sec).join(&new);
        if to.exists() {
            return Err("такая папка уже есть".into());
        }
        if ask.f == super::Folder::Characters
            && ask.parent.is_empty()
            && self.story.characters.contains_key(name)
        {
            return Err("так называется папка портретов персонажа".into());
        }
        match &ask.from {
            None => std::fs::create_dir_all(&to).map_err(|e| e.to_string())?,
            Some(old) => {
                self.save_dirty();
                std::fs::rename(dir.join(sec).join(old), &to).map_err(|e| e.to_string())?;
                // Пути заметок внутри — на новое имя, свёрнутость папки — тоже.
                let (from_prefix, to_prefix) = (format!("{sec}/{old}/"), format!("{sec}/{new}/"));
                for path in self.story.files.values_mut() {
                    if let Some(rest) = path.strip_prefix(&from_prefix) {
                        *path = format!("{to_prefix}{rest}");
                    }
                }
                let closed: Vec<String> = self.closed_dirs.iter().cloned().collect();
                for c in closed {
                    let k = format!("{sec}/{old}");
                    if c == k || c.starts_with(&format!("{k}/")) {
                        self.closed_dirs.remove(&c);
                        self.closed_dirs
                            .insert(format!("{sec}/{new}{}", &c[k.len()..]));
                    }
                }
            }
        }
        self.after_disk_change(&dir);
        Ok(())
    }

    /// Окно «имя папки».
    pub(super) fn folder_window(&mut self, ctx: &egui::Context) {
        let Some(mut ask) = self.folder_ask.take() else {
            return;
        };
        let mut keep = true;
        let mut done = false;
        let title = if ask.from.is_some() {
            "Переименовать папку"
        } else {
            "Новая папка"
        };
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -80.0))
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut ask.name)
                        .hint_text("Глава 1")
                        .desired_width(260.0),
                );
                r.request_focus();
                if !ask.error.is_empty() {
                    ui.label(RichText::new(&ask.error).color(BAD));
                }
                ui.horizontal(|ui| {
                    if ui.button("Готово").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        done = true;
                    }
                    if ui.button("Отмена").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        keep = false;
                    }
                });
            });
        if done {
            match self.apply_folder(&ask) {
                Ok(()) => keep = false,
                Err(e) => ask.error = e,
            }
        }
        if keep {
            self.folder_ask = Some(ask);
        }
    }

    /// Новая папка в корне раздела (из меню раздела).
    pub(super) fn ask_new_folder(&mut self, f: Folder) {
        self.folder_ask = Some(FolderAsk {
            f,
            parent: String::new(),
            from: None,
            name: String::new(),
            error: String::new(),
        });
    }

    /// Метки всех заметок со счётом, по алфавиту.
    pub(super) fn all_tags(&self) -> Vec<(String, usize)> {
        let mut n: BTreeMap<String, usize> = BTreeMap::new();
        for text in self.story.pages.values() {
            for t in reyvec_story::pages::tags(text) {
                *n.entry(t).or_default() += 1;
            }
        }
        n.into_iter().collect()
    }

    /// Строка меток над заметками: щелчок — `#метка` в поиск (ещё щелчок — снять).
    fn tag_strip(&mut self, ui: &mut Ui) {
        let tags = self.all_tags();
        if tags.is_empty() {
            return;
        }
        let on = self.filter.trim().to_lowercase();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(INDENT);
            ui.spacing_mut().item_spacing = vec2(GAP_XS, GAP_XS);
            for (t, n) in tags {
                let me = on == format!("#{t}");
                let text = RichText::new(format!("#{t}"))
                    .size(FONT_SMALL)
                    .color(if me { Color32::WHITE } else { ACCENT });
                let b = egui::Button::new(text)
                    .fill(if me { SELECT_BG } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(LINE, BORDER))
                    .corner_radius(RADIUS_M);
                if ui
                    .add(b)
                    .on_hover_text(format!(
                        "Заметок с меткой: {n}. Щелчок — показать только их"
                    ))
                    .clicked()
                {
                    self.filter = if me { String::new() } else { format!("#{t}") };
                }
            }
        });
        ui.add_space(GAP_XS);
    }
}

/// Поиск `#метка`: у заметки есть такая метка (или вложенная: `#деревня` находит
/// `#деревня/кузня`). `None` — в поиске не метка.
pub(super) fn tag_match(filter: &str, item: &Item, s: &reyvec_story::Story) -> Option<bool> {
    let q = filter.trim().strip_prefix('#')?.to_lowercase();
    if q.is_empty() || q.contains(char::is_whitespace) {
        return None;
    }
    let Item::Page(name) = item else {
        return Some(false);
    };
    let text = s.pages.get(name)?;
    Some(
        reyvec_story::pages::tags(text)
            .iter()
            .any(|t| *t == q || t.starts_with(&format!("{q}/"))),
    )
}

/// Ряд подпапки: шеврон, значок папки, имя, сколько внутри.
fn subfolder_row(ui: &mut Ui, name: &str, count: usize, open: bool, indent: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    // Как у раздела (шеврон и имя), только сдвинуто на `indent`.
    let x = rect.min.x + indent;
    paint_glyph(
        ui.painter(),
        Pos2::new(x + 10.0, rect.center().y),
        Glyph::Chevron(open),
        MUTED,
    );
    ui.painter().text(
        Pos2::new(x + 22.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        FontId::proportional(FONT_BODY),
        TEXT_DIM,
    );
    ui.painter().text(
        Pos2::new(rect.max.x - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        FontId::proportional(FONT_SMALL),
        MUTED,
    );
    r
}

#[cfg(test)]
mod tests {
    use super::super::file_of;
    use super::*;

    #[test]
    fn folder_names_and_order() {
        assert!(check_folder_name("Глава 1").is_ok());
        assert!(check_folder_name(" ").is_err());
        assert!(check_folder_name("a/b").is_err());
        assert!(check_folder_name(".скрытая").is_err());
        let mut v: Vec<String> = ["B", "A B", "A/B", "A", "a/c"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        sort_paths(&mut v);
        assert_eq!(v, ["A", "A/B", "a/c", "A B", "B"]);
    }

    #[test]
    fn folders_are_made_filled_renamed_and_tags_filter() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-dirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let story = tmp.join("story");
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        let ask = |parent: &str, from: Option<&str>, name: &str| FolderAsk {
            f: Folder::Dialogs,
            parent: parent.into(),
            from: from.map(Into::into),
            name: name.into(),
            error: String::new(),
        };
        // Новая папка, вложенная, и плохие имена.
        ui.apply_folder(&ask("", None, "Глава 1")).unwrap();
        ui.apply_folder(&ask("Глава 1", None, "Кузня")).unwrap();
        assert!(ui.apply_folder(&ask("", None, "Глава 1")).is_err());
        assert!(ui.apply_folder(&ask("", None, "a/b")).is_err());
        assert_eq!(ui.subdirs["dialogs"], ["Глава 1", "Глава 1/Кузня"]);
        // Папка портретов не путается с папкой персонажей.
        std::fs::create_dir_all(story.join("characters/kuznec")).unwrap();
        ui.rescan_folders();
        assert!(!ui.subdirs.contains_key("characters"));

        // Диалог переложили в папку — файл переехал, сюжет его видит после перечитывания.
        let item = Item::Dialog("kuznec.privet".into());
        ui.move_item(&item, "Глава 1/Кузня");
        let moved = story.join("dialogs/Глава 1/Кузня/kuznec.privet.rdlg");
        assert!(moved.exists());
        assert_eq!(sub_of(&ui.story, &item), "Глава 1/Кузня");
        ui.reload();
        assert!(ui.story.dialogs.contains_key("kuznec.privet"));
        assert_eq!(sub_of(&ui.story, &item), "Глава 1/Кузня");
        // Правка сохраняется в новый файл.
        ui.edited(&item, 0.0);
        ui.save_dirty();
        assert!(!story.join("dialogs/kuznec.privet.rdlg").exists());

        // Дерево рисует папки (и раскрытые, и свёрнутые).
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        frame(&mut ui);
        ui.closed_dirs.insert("dialogs/Глава 1".into());
        frame(&mut ui);

        // Переименование папки: пути заметок внутри поправлены.
        ui.apply_folder(&ask("", Some("Глава 1"), "Начало"))
            .unwrap();
        assert_eq!(
            file_of(&ui.story, &item),
            "dialogs/Начало/Кузня/kuznec.privet.rdlg"
        );
        assert!(ui.closed_dirs.contains("dialogs/Начало"));
        // Непустую папку не удалить, пустую — можно; обратно в корень — тоже.
        ui.remove_folder(Folder::Dialogs, "Начало/Кузня");
        assert!(story.join("dialogs/Начало/Кузня").exists());
        ui.move_item(&item, "");
        assert!(story.join("dialogs/kuznec.privet.rdlg").exists());
        ui.remove_folder(Folder::Dialogs, "Начало/Кузня");
        assert!(!story.join("dialogs/Начало/Кузня").exists());

        // Метки: «#кузня» в поиске оставляет заметки с этой меткой.
        ui.story
            .pages
            .get_mut("Кузня")
            .unwrap()
            .push_str("\n#глава1 #деревня/кузня\n");
        assert_eq!(
            ui.all_tags(),
            [("глава1".to_string(), 1), ("деревня/кузня".to_string(), 1)]
        );
        ui.filter = "#деревня".into();
        assert!(ui.matches(&Item::Page("Кузня".into()), "Кузня"));
        assert!(!ui.matches(&Item::Dialog("kuznec.ruda".into()), "Кузнец"));
        ui.filter = "#нет".into();
        assert!(!ui.matches(&Item::Page("Кузня".into()), "Кузня"));
        frame(&mut ui);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
