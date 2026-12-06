//! Окончание файлов таблиц: движок читает новое `.rtable` и старое `.ron`.

use reyvec_data::{Data, EXAMPLE, table_id};

#[test]
fn tables_with_the_new_extension_read_like_the_old_ones() {
    assert_eq!(table_id("predmety/eda.rtable"), "eda");
    assert_eq!(table_id("predmety/eda.ron"), "eda");
    let dir = std::env::temp_dir().join(format!("reyvec-data-ext-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (name, text) in EXAMPLE {
        // Новый файл, а рядом у первого ещё и старый: он не читается второй раз.
        let new = dir.join(name);
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::write(&new, text).unwrap();
    }
    std::fs::write(
        dir.join(EXAMPLE[0].0.replace(".rtable", ".ron")),
        EXAMPLE[0].1,
    )
    .unwrap();
    let (new, problems) = Data::load_dir(&dir);
    let (old, old_problems) = Data::from_texts(EXAMPLE);
    assert_eq!(problems.len(), old_problems.len(), "{problems:?}");
    assert_eq!(new.tables.len(), old.tables.len());
    assert!(
        new.file(table_id(EXAMPLE[0].0).as_str())
            .ends_with(".rtable")
    );
    assert_eq!(new.file("нет такой"), "нет такой.rtable");
    let _ = std::fs::remove_dir_all(dir);
}
