//! Сохранения переживают правку уровня и обновление движка (Сб.1).

use crate::*;
use std::path::Path;

fn file(name: &str) -> SceneFile {
    let text = std::fs::read_to_string(Path::new(EXAMPLE_DIR).join(name)).unwrap();
    SceneFile::parse_in(&text, Some(Path::new(EXAMPLE_DIR))).unwrap()
}

fn world(file: &SceneFile) -> SceneWorld {
    SceneWorld::new(file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn play(w: &mut SceneWorld, steps: u64) {
    let dt = crate::logic::STEP.as_secs_f64();
    for step in 1..=steps {
        let (input, pointer) = crate::repeat::repeat_input(step);
        w.set_input(input);
        w.set_pointer(pointer);
        w.update_at(step as f64 * dt);
    }
}

/// Сохранения прошлых версий движка из `tests/saves` загружаются в свои сцены
/// (сцена из `scenes/` могла с тех пор поменяться — пропуски допустимы). Новая версия формата — новый файл-образец рядом, старые не трогать.
#[test]
fn old_saves_still_load() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/saves");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let save = SaveState::parse(&text).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let mut w = world(&file(&save.scene));
        // Сцены примера правятся; заметки о пропущенном допустимы, отказ — нет.
        w.load(&save).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        // Сохранённое снова — уже новой версии и с ключами.
        let again = SaveState::parse(&w.save().to_text()).unwrap();
        assert_eq!(again.version, SAVE_VERSION);
        assert!(again.items.iter().all(|i| !i.key.is_empty()), "{path:?}");
        seen += 1;
    }
    assert!(seen >= 4, "образцов {seen}");
}

/// Уровень поправили после сохранения: добавили предмет в начало (порядок сборки
/// сдвинулся) и убрали последний. Сохранение всё равно ложится, о пропущенном — заметка.
#[test]
fn edited_level_keeps_the_save() {
    let before = file("logic-room.rscene");
    let mut w = world(&before);
    play(&mut w, 300);
    let hero = w.player_body().unwrap().pos;
    let saved = SaveState::parse(&w.save().to_text()).unwrap();

    let mut after = before.clone();
    let mut extra = after.nodes[0].clone();
    extra.name = "новый камень".into();
    extra.children.clear();
    after.nodes.insert(0, extra);
    let gone = after.nodes.pop().unwrap().name;

    let mut fresh = world(&after);
    let notes = fresh.load(&saved).unwrap();
    assert!(
        notes.iter().any(|n| n.contains(&gone)),
        "нет заметки про «{gone}»: {notes:?}"
    );
    let now = fresh.player_body().unwrap().pos;
    assert!(
        (now[0] - hero[0]).abs() < 1e-9 && (now[1] - hero[1]).abs() < 1e-9,
        "герой на месте: {now:?} против {hero:?}"
    );
}

/// Номер предмета из файла держит его ключ: переименованный предмет узнаётся.
#[test]
fn item_with_id_survives_rename() {
    let mut before = file("logic-room.rscene");
    let last = before.nodes.len() - 1;
    before.nodes[last].id = Some(7);
    let mut w = world(&before);
    play(&mut w, 60);
    let saved = SaveState::parse(&w.save().to_text()).unwrap();
    assert!(saved.items.iter().any(|i| i.key == "#7"), "ключ по номеру");
    let mut after = before.clone();
    after.nodes[last].name = "переименован".into();
    let notes = world(&after).load(&saved).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
}
