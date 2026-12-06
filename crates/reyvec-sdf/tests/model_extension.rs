//! Окончание файла модели: движок ищет новое `.rshape`, а если его нет — старое
//! `.shape.ron`.

use reyvec_sdf::shape_model::{is_model_file, model_path};

#[test]
fn a_model_is_found_by_the_new_extension_then_by_the_old_one() {
    assert!(is_model_file("Станок.rshape") && is_model_file("станок.shape.ron"));
    assert!(!is_model_file("станок.ron"));
    let dir = std::env::temp_dir().join(format!("reyvec-model-ext-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).unwrap();
    // Нет ни одного файла: в ошибке будет новое имя.
    let path = |d: &std::path::Path| model_path(d, "станок").unwrap();
    assert!(path(&dir).ends_with("models/станок.rshape"));
    std::fs::write(dir.join("models/станок.shape.ron"), "()").unwrap();
    assert!(path(&dir).ends_with("models/станок.shape.ron"));
    std::fs::write(dir.join("models/станок.rshape"), "()").unwrap();
    assert!(path(&dir).ends_with("models/станок.rshape"));
    let _ = std::fs::remove_dir_all(dir);
}
