//! Окончания файлов сюжета: движок читает новые (`.rvars`, `.rchar`, `.rdlg`, `.rquest`,
//! `.rplace`, `.rlang`) и старое `.ron`.

use reyvec_story::{EXAMPLE, Story, ext};

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reyvec-story-ext-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Пишет пример сюжета в папку; `rename` даёт имя файла на диске.
fn write(dir: &std::path::Path, rename: impl Fn(&str) -> String) {
    for (name, text) in EXAMPLE {
        let path = dir.join(rename(name));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// Имя файла примера с новым окончанием: `dialogs/a.ron` → `dialogs/a.rdlg`.
fn renamed(name: &str) -> String {
    if name == ext::OLD_VARS_FILE {
        return ext::VARS_FILE.into();
    }
    let dir = name.split('/').next().unwrap();
    match (ext::of_dir(dir), name.strip_suffix(".ron")) {
        (Some(new), Some(stem)) => format!("{stem}.{new}"),
        _ => name.to_string(),
    }
}

#[test]
fn a_story_with_new_extensions_reads_like_the_old_one() {
    let old_dir = temp("old");
    write(&old_dir, |n| n.to_string());
    let (old, old_problems) = Story::load_dir(&old_dir);
    assert_eq!(old.vars_file_name(), "vars.ron");

    let new_dir = temp("new");
    write(&new_dir, renamed);
    let (new, new_problems) = Story::load_dir(&new_dir);
    assert_eq!(new.vars_file_name(), "vars.rvars");
    assert!(!new.vars.is_empty() && !new.dialogs.is_empty() && !new.lang.is_empty());
    assert_eq!(new.vars, old.vars);
    assert_eq!(
        new.dialogs.keys().collect::<Vec<_>>(),
        old.dialogs.keys().collect::<Vec<_>>()
    );
    assert_eq!(new.characters.len(), old.characters.len());
    assert_eq!(new.quests.len(), old.quests.len());
    assert_eq!(new.locations.len(), old.locations.len());
    assert_eq!(
        new.lang.keys().collect::<Vec<_>>(),
        old.lang.keys().collect::<Vec<_>>()
    );
    assert_eq!(new_problems.len(), old_problems.len(), "{new_problems:?}");
    assert!(new.files.values().any(|f| f.ends_with(".rdlg")));
    let _ = std::fs::remove_dir_all(old_dir);
    let _ = std::fs::remove_dir_all(new_dir);
}

/// Оба варианта одного файла рядом: берётся новый, а не «два диалога с одним именем».
#[test]
fn the_new_file_wins_over_the_old_one_beside_it() {
    let dir = temp("both");
    write(&dir, |n| n.to_string());
    write(&dir, renamed);
    let (story, problems) = Story::load_dir(&dir);
    assert_eq!(story.vars_file_name(), "vars.rvars");
    assert!(
        !problems
            .iter()
            .any(|p| format!("{p:?}").contains("уже есть")),
        "{problems:?}"
    );
    assert!(
        story.files.values().all(|f| !f.ends_with(".ron")),
        "{:?}",
        story.files
    );
    let _ = std::fs::remove_dir_all(dir);
}
