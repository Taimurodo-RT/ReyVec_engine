//! Прокачка (Иг.6): враги со свойством `opyt` дают опыт, таблица `urovni` — уровни.

use super::*;

fn trenirovka() -> SceneWorld {
    let dir = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/scenes/vitrina"
    ));
    let text = std::fs::read_to_string(dir.join("trenirovka-1.rscene")).unwrap();
    let file = SceneFile::parse_in(&text, Some(dir)).unwrap();
    SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap()
}

fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
    let mut t = from;
    for _ in 0..(seconds * 60.0).round() as usize {
        t += 1.0 / 60.0;
        w.update_at(t);
    }
    t
}

/// Разбить чучело `name` (как удар героя: здоровье в ноль, «разбито»).
fn smash(w: &mut SceneWorld, name: &str) {
    let e = w.find(name).unwrap();
    let mut t = w.world_mut().get_mut::<crate::world::Target>(e).unwrap();
    t.dummy.hp = 0;
    t.dummy.broken = 3.0;
}

fn memory(w: &SceneWorld, key: &str) -> f64 {
    let p = w.progress();
    let m = reyvec_script::lock_progress(&p);
    m.number(key)
}

fn hero_max(w: &mut SceneWorld) -> u32 {
    let world = w.world_mut();
    let mut q = world.query::<&crate::world::Player>();
    q.iter(world).next().unwrap().health.max
}

/// Тренировка витрины: два малых чучела — 10 опыта, второй уровень и +1 сердце;
/// большое — 20, ещё одно малое — 25: третий уровень, рывок открыт. Чучело,
/// вставшее снова, даёт опыт ещё раз.
#[test]
fn smashed_dummies_give_experience_and_levels() {
    let mut w = trenirovka();
    let mut t = run(&mut w, 0.0, 0.2);
    assert_eq!(hero_max(&mut w), 3);
    smash(&mut w, "чучело 1");
    t = run(&mut w, t, 0.1);
    assert_eq!(memory(&w, "xp"), 5.0);
    smash(&mut w, "чучело 2");
    t = run(&mut w, t, 0.1);
    assert_eq!(memory(&w, "level"), 2.0);
    assert_eq!(hero_max(&mut w), 4);
    smash(&mut w, "чучело 3");
    t = run(&mut w, t, 3.5);
    assert_eq!(memory(&w, "xp"), 20.0);
    assert_eq!(memory(&w, "level"), 2.0);
    // Чучело 1 встало — бьём ещё раз.
    smash(&mut w, "чучело 1");
    run(&mut w, t, 0.1);
    assert_eq!(memory(&w, "xp"), 25.0);
    assert_eq!(memory(&w, "level"), 3.0);
    assert_eq!(hero_max(&mut w), 5);
    assert!(memory(&w, "ability.dash") >= 1.0, "рывок открыт");
}

/// Уровень лежит в памяти игры — после загрузки сохранения в новом мире сердец
/// столько же, сколько было (здоровье из файла сцены + прибавки уровней).
#[test]
fn the_level_survives_save_and_load() {
    let mut w = trenirovka();
    let mut t = run(&mut w, 0.0, 0.2);
    smash(&mut w, "чучело 3");
    t = run(&mut w, t, 0.1);
    assert_eq!(memory(&w, "level"), 2.0);
    run(&mut w, t, 0.1);
    let text = ron::to_string(&w.save()).unwrap();
    let mut again = trenirovka();
    again.load(&ron::from_str(&text).unwrap()).unwrap();
    assert_eq!(hero_max(&mut again), 4);
    assert_eq!(memory(&again, "xp"), 10.0);
}
