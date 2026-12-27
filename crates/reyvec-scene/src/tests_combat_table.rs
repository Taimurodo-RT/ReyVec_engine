//! Бой таблицей (Иг.3): замах, удар, возврат, отброс и стоп-кадр оружия — из строки
//! таблицы предметов; правка таблицы во время игры сразу меняет удар.

use super::*;

fn steps(w: &mut SceneWorld, from: usize, n: usize) -> usize {
    for i in from..from + n {
        w.update_at(i as f64 / 60.0);
    }
    from + n
}

fn attack(w: &mut SceneWorld) -> reyvec_game::combat::AttackTuning {
    let world = w.world_mut();
    let mut q = world.query::<&crate::world::Player>();
    q.iter(world).next().unwrap().attack
}

#[test]
fn weapon_rows_shape_the_strike_and_follow_table_edits() {
    let root = std::env::temp_dir().join(format!("reyvec-boj-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("scenes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let demo = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../games/demo/data"
    ));
    let table = std::fs::read_to_string(demo.join("predmety.rtable")).unwrap();
    let items = root.join("data/predmety.rtable");
    std::fs::write(&items, &table).unwrap();
    let text = r##"(format: "reyvec-scene", version: 1, nodes: [
        (name: "пол", solids: [(at: (0.0, -0.9), size: (6.0, 0.2))]),
        (name: "герой", at: (0.0, 0.0), depth: 2, player: (size: (0.1, 0.2), weapon: "mech"),
            shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.2), color: "#fff")]),
    ])"##;
    let file = SceneFile::parse_in(text, Some(&dir)).unwrap();
    let mut w =
        SceneWorld::new(&file, &mut ShapeLibrary::new(0.001), &mut ShapeCache::new()).unwrap();
    let bare = reyvec_game::combat::AttackTuning::default();
    let t = steps(&mut w, 0, 5);
    let a = attack(&mut w);
    // Меч демо: урон 2, длина 0.34, замах 0.1, отброс 2.2, стоп-кадр 0.1; удар и
    // возврат не заданы — как у героя.
    assert_eq!(a.damage, 2);
    assert!((a.reach[0] - 0.34).abs() < 1e-9);
    assert!((a.windup - 0.1).abs() < 1e-9);
    assert!((a.knockback[0] - 2.2).abs() < 1e-9);
    assert!((a.hit_stop - 0.1).abs() < 1e-9);
    assert_eq!((a.active, a.recover), (bare.active, bare.recover));
    // Правка таблицы во время игры: замах меча длиннее, стоп-кадр убран.
    std::fs::write(
        &items,
        table.replace(
            "\"zamah\": 0.1, \"otbros\": 2.2, \"stop\": 0.1",
            "\"zamah\": 0.3, \"otbros\": 2.2, \"stop\": 0",
        ),
    )
    .unwrap();
    steps(&mut w, t, 40);
    let a = attack(&mut w);
    assert!(
        (a.windup - 0.3).abs() < 1e-9,
        "замах по новой строке: {}",
        a.windup
    );
    assert_eq!(a.hit_stop, 0.0);
    assert_eq!(a.damage, 2);
    let _ = std::fs::remove_dir_all(&root);
}
