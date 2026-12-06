//! Подпапки разделов сюжета (Сю.18): главы и деревни лежат в своих папках.

use reyvec_story::{EXAMPLE, Story, subfolder};

#[test]
fn files_in_subfolders_are_read() {
    let dir = std::env::temp_dir().join(format!("reyvec-story-folders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, text) in EXAMPLE {
        // Диалоги кузнеца — в «Глава 1/Кузня», заметки — в «Мир».
        let rel = rel
            .replace("dialogs/kuznec.", "dialogs/Глава 1/Кузня/kuznec.")
            .replace("notes/", "notes/Мир/");
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
    }
    // Слишком глубоко — не читается; переводы без подпапок.
    let deep = dir.join("notes/1/2/3/4/5");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("Глубоко.md"), "текст").unwrap();
    std::fs::create_dir_all(dir.join("lang/old")).unwrap();
    std::fs::write(dir.join("lang/old/xx.ron"), "{}").unwrap();

    let (mut story, problems) = Story::load_dir(&dir);
    assert!(problems.is_empty(), "{problems:#?}");
    let (whole, _) = Story::from_texts(EXAMPLE);
    assert_eq!(story.dialogs.len(), whole.dialogs.len());
    assert_eq!(story.pages.len(), whole.pages.len());
    assert!(!story.lang.contains_key("xx"));
    let file = &story.files["d:kuznec.privet"];
    assert_eq!(file, "dialogs/Глава 1/Кузня/kuznec.privet.rdlg");
    assert_eq!(subfolder(file), "Глава 1/Кузня");
    assert_eq!(subfolder("dialogs/a.ron"), "");
    assert_eq!(subfolder(&story.files["p:Кузня"]), "Мир");

    // Переименование оставляет файл в его папке.
    let r = story
        .rename(
            reyvec_story::rename::Kind::Dialog,
            "kuznec.privet",
            "kuznec.zdravstvui",
        )
        .unwrap();
    assert_eq!(
        r.moved,
        Some((
            "dialogs/Глава 1/Кузня/kuznec.privet.rdlg".into(),
            "dialogs/Глава 1/Кузня/kuznec.zdravstvui.rdlg".into()
        ))
    );
    let (_, (_, to)) = story.rename_page("Кузня", "Кузница").unwrap();
    assert_eq!(to, "notes/Мир/Кузница.md");

    // Одна заметка в двух папках — ошибка, а не тихая замена.
    std::fs::create_dir_all(dir.join("notes/Другое")).unwrap();
    std::fs::write(dir.join("notes/Другое/Кузня.md"), "вторая").unwrap();
    let (_, problems) = Story::load_dir(&dir);
    assert!(
        problems.iter().any(|p| p.text.contains("другой папке")),
        "{problems:#?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
