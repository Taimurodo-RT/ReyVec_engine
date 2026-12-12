//! Элементы библиотеки в «Добавить блок» (Б.1б): системные с полки движка
//! (`engine:/ui/library.rui`) и свои (`ui/library/*.rui` с `piece`). Щелчок ставит вызов
//! элемента, наведение показывает снимок, правая кнопка — «Сделать своим»: копия
//! объявления в `ui/library/<Имя>.rui`, которая главнее системного элемента.

use super::shots::{Shot, picture, shot_tile};
use super::*;
use crate::editor::menu;
use reyvec_ui::LibraryPiece;

/// Элемент для библиотеки редактора: объявление и чей он.
#[derive(Clone, Debug)]
pub(crate) struct LibItem {
    pub(crate) piece: LibraryPiece,
    /// Свой файл проекта (свой поверх системного или новый).
    pub(crate) own: bool,
}

/// Системные элементы и свои из `ui_dir/library`: свой с тем же именем заменяет
/// системный на его месте, новые свои — в конце по имени. `read` даёт текст файла.
pub(crate) fn lib_items(
    ui_dir: Option<&Path>,
    read: &mut dyn FnMut(&Path) -> Option<std::rc::Rc<str>>,
) -> Vec<LibItem> {
    let mut out: Vec<LibItem> = reyvec_ui::system_pieces()
        .into_iter()
        .map(|piece| LibItem { piece, own: false })
        .collect();
    let Some(dir) = ui_dir else {
        return out;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join(templates::PIECES))
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "rui"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut added = Vec::new();
    for f in files {
        let Some(text) = read(&f) else { continue };
        for piece in reyvec_ui::library_pieces(&text) {
            match out.iter_mut().find(|i| i.piece.name == piece.name) {
                Some(i) => *i = LibItem { piece, own: true },
                None => added.push(LibItem { piece, own: true }),
            }
        }
    }
    added.sort_by(|a, b| a.piece.name.cmp(&b.piece.name));
    out.extend(added);
    out
}

/// «Сделать своим»: копия объявления в `ui/library/<Имя>.rui`. Файл уже есть — ошибка.
pub(crate) fn make_own(ui_dir: &Path, piece: &LibraryPiece) -> Result<PathBuf, String> {
    let dir = ui_dir.join(templates::PIECES);
    let path = dir.join(format!("{}.rui", piece.name));
    if path.exists() {
        return Err(format!(
            "файл ui/{}/{}.rui уже есть",
            templates::PIECES,
            piece.name
        ));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("папка не создана: {e}"))?;
    let text = format!(
        "// Свой элемент «{}»: копия системного, главнее его во всех экранах проекта.\n\
         // Удалите файл — снова станет системным.\n\n{}\n",
        piece.name,
        piece.text.trim_end()
    );
    crate::editor::disk::write(&path, text).map_err(|e| format!("не записан: {e}"))?;
    Ok(path)
}

/// Снимок элемента: его вставка одна на тёмном экране, с темой и своей библиотекой
/// проекта, если папка дана.
fn shot_of(ui_dir: Option<&Path>, item: &LibItem) -> Shot {
    let src = format!(
        "screen Element {{\n    Column {{\n        {}\n    }}\n    .padding(24)\n}}\n",
        item.piece.call
    );
    let screen = match ui_dir {
        Some(dir) => UiScreen::load_text(dir, "library-shot.rui", &src),
        None => UiScreen::parse(&src),
    };
    let quads = match screen {
        Ok(mut s) => picture(&mut s, [480.0, 270.0]),
        Err(_) => Vec::new(),
    };
    Shot {
        name: item.piece.name.clone(),
        quads,
    }
}

impl UiScreens {
    /// Группа «Элементы» в библиотеке «Добавить блок».
    pub(super) fn lib_elements(&mut self, ui: &mut Ui, ops: &mut Vec<Op>, target: Option<Place>) {
        let dir = self.dir.clone();
        let shelf = &self.shelf;
        let items = lib_items(dir.as_deref(), &mut |p| shelf.text(p));
        ui.add_space(GAP_M);
        ui.label(RichText::new("Элементы").small().color(TEXT_DIM));
        let mut made = None;
        ui.horizontal_wrapped(|ui| {
            for item in &items {
                let label = if item.own {
                    format!("{} · свой", item.piece.name)
                } else {
                    item.piece.name.clone()
                };
                let r = ui.add(
                    egui::Button::new(label)
                        .small()
                        .sense(Sense::click_and_drag()),
                );
                let r = r.on_hover_ui(|ui| {
                    let id = egui::Id::unique(("ui-piece-shot", &item.piece.text));
                    let quads = ui.ctx().data_mut(|d| {
                        d.get_temp::<std::sync::Arc<Vec<([f32; 4], Color32, f32)>>>(id)
                    });
                    let quads = quads.unwrap_or_else(|| {
                        let q = std::sync::Arc::new(shot_of(dir.as_deref(), item).quads);
                        ui.ctx().data_mut(|d| d.insert_temp(id, q.clone()));
                        q
                    });
                    let shot = Shot {
                        name: item.piece.name.clone(),
                        quads: (*quads).clone(),
                    };
                    shot_tile(ui, &shot, false);
                    if !item.piece.hint.is_empty() {
                        ui.label(RichText::new(&item.piece.hint).small());
                    }
                    ui.label(
                        RichText::new(&item.piece.call)
                            .small()
                            .monospace()
                            .color(MUTED),
                    );
                    ui.label(
                        RichText::new(if item.own {
                            format!("Свой: ui/{}/ — главнее системного", templates::PIECES)
                        } else {
                            "Системный: правая кнопка — «Сделать своим»".to_owned()
                        })
                        .small()
                        .color(MUTED),
                    );
                });
                r.dnd_set_drag_payload(Dragged::New(item.piece.call.clone()));
                if r.clicked()
                    && let Some(place) = target
                {
                    ops.push(Op::Insert(place, item.piece.call.clone()));
                }
                menu::show(&r, |m| {
                    if m.item("copy-plus", "Сделать своим")
                        .enabled(!item.own)
                        .hint(if item.own {
                            "Уже свой. Удалите файл в ui/library — станет системным"
                        } else {
                            "Копия в ui/library: её можно менять, она главнее системной"
                        })
                        .clicked()
                    {
                        made = Some(item.piece.clone());
                    }
                });
            }
        });
        if let (Some(piece), Some(dir)) = (made, dir.as_deref()) {
            let note = match make_own(dir, &piece) {
                Ok(_) => format!(
                    "«{}» теперь свой: ui/{}/{}.rui",
                    piece.name,
                    templates::PIECES,
                    piece.name
                ),
                Err(e) => e,
            };
            if let Some(o) = self.open.as_mut() {
                o.note = Some(note);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_copy_replaces_the_system_element() {
        let dir = std::env::temp_dir().join(format!("reyvec-ed-elements-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let read = &mut |p: &Path| std::fs::read_to_string(p).ok().map(std::rc::Rc::from);
        let items = lib_items(Some(&dir), read);
        let check = items.iter().find(|i| i.piece.name == "Checkbox").unwrap();
        assert!(!check.own);
        assert!(
            !shot_of(Some(&dir), check).quads.is_empty(),
            "снимок флажка"
        );
        make_own(&dir, &check.piece).unwrap();
        assert!(
            make_own(&dir, &check.piece).is_err(),
            "второй раз не затирает"
        );
        // Старый «кусок» без piece элементом не считается.
        std::fs::write(dir.join("library/kusok.rui"), "Text(\"Кусок\")\n").unwrap();
        let items = lib_items(Some(&dir), read);
        let mine: Vec<_> = items.iter().filter(|i| i.own).collect();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].piece.name, "Checkbox");
        assert_eq!(
            items.iter().filter(|i| i.piece.name == "Checkbox").count(),
            1,
            "свой на месте системного"
        );
        // Экран проекта со вставкой собирается и берёт свою копию.
        std::fs::write(
            dir.join("a.rui"),
            format!("screen A {{\n    {}\n}}\n", check.piece.call),
        )
        .unwrap();
        let ui = UiScreen::load(&dir, "a.rui").unwrap();
        assert_ne!(ui.element(&[0]).unwrap().children[0].pos.file, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
