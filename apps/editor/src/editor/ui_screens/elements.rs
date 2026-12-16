//! Элементы библиотеки в «Добавить блок» (Б.1б): системные с полки движка
//! (`engine:/ui/library.rui`) и свои (`ui/library/*.rui` с `piece`). Щелчок ставит вызов
//! элемента, справа виден снимок, правая кнопка — «Сделать своим»: копия
//! объявления в `ui/library/<Имя>.rui`, которая главнее системного элемента.

use super::shots::picture;
use super::*;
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

/// Снимок блока по его тексту (вставка одна на тёмном экране 480×270, с темой и своей
/// библиотекой проекта, если папка дана): для панели справа в «Добавить блок».
pub(super) fn shot_text(ui_dir: Option<&Path>, text: &str) -> Vec<([f32; 4], Color32, f32)> {
    let src =
        format!("screen Element {{\n    Column {{\n        {text}\n    }}\n    .padding(24)\n}}\n");
    let screen = match ui_dir {
        Some(dir) => UiScreen::load_text(dir, "library-shot.rui", &src),
        None => UiScreen::parse(&src),
    };
    match screen {
        Ok(mut s) => picture(&mut s, [480.0, 270.0]),
        Err(_) => Vec::new(),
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
            !shot_text(Some(&dir), &check.piece.call).is_empty(),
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
